//! The HTTP host and offline fixtures use exactly the same request and worker path.
use super::{Contract, Operation, Scalar};
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::timeout;

#[derive(Clone)]
pub(super) struct Fields(BTreeMap<String, Value>);

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        struct Unique;
        impl<'de> Visitor<'de> for Unique {
            type Value = Fields;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
                let mut fields = BTreeMap::new();
                while let Some((name, value)) = map.next_entry()? {
                    if fields.insert(name, value).is_some() {
                        return Err(A::Error::custom("duplicate field"));
                    }
                }
                Ok(Fields(fields))
            }
        }
        decoder.deserialize_map(Unique)
    }
}

pub(super) enum Failure {
    Invalid(Vec<Value>),
    Worker,
    Timeout,
}

impl Failure {
    pub(super) fn detail(self) -> Value {
        match self {
            Self::Invalid(issues) => json!({"error":"invalid input","issues":issues}),
            Self::Worker => json!({"error":"ISK handler failed"}),
            Self::Timeout => json!({"error":"ISK handler timed out"}),
        }
    }
}

fn arguments(op: &Operation, Fields(fields): Fields) -> Result<Vec<u8>, Failure> {
    let mut issues = Vec::new();
    for (name, p) in &op.parameters {
        let code = match (p.kind, fields.get(name)) {
            (_, None) => "missing",
            (Scalar::Bool, Some(Value::Bool(_))) => continue,
            (Scalar::Text, Some(Value::String(s))) => {
                if p.choices.as_ref().is_none_or(|values| values.contains(s)) {
                    continue;
                }
                "choice"
            }
            (Scalar::U64, Some(v)) => match v.as_u64() {
                None => "type",
                Some(n) if p.bounds.is_some_and(|[min, max]| !(min..=max).contains(&n)) => "range",
                Some(_) => continue,
            },
            _ => "type",
        };
        issues.push(json!({"field":name, "code":code, "expected":p.schema()}));
    }
    for name in fields
        .keys()
        .filter(|name| !op.parameters.contains_key(*name))
    {
        issues.push(json!({"field":name, "code":"unknown"}));
    }
    if !issues.is_empty() {
        return Err(Failure::Invalid(issues));
    }
    let mut bytes = Vec::new();
    for name in op.calls().flat_map(|out| &out.args) {
        let value = fields.get(name).ok_or(Failure::Worker)?;
        let text = match value {
            Value::String(s) => s.clone(),
            _ => value.to_string(),
        };
        let len = u32::try_from(text.len()).map_err(|_| Failure::Worker)?;
        bytes.extend(len.to_be_bytes());
        bytes.extend(text.as_bytes());
    }
    Ok(bytes)
}

fn response(op: &Operation, bytes: &mut &[u8]) -> Option<Value> {
    let mut result = json!({});
    for (key, out) in &op.outputs {
        let size = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
        let (frame, remaining) = bytes[4..].split_at_checked(size)?;
        *bytes = remaining;
        let text = std::str::from_utf8(frame).ok()?;
        result[key] = match out.kind {
            Scalar::Text => json!(text),
            Scalar::U64 => json!(text.parse::<u64>().ok()?),
            Scalar::Bool => json!(text.parse::<bool>().ok()?),
        };
    }
    Some(result)
}

pub(super) async fn invoke(
    worker: &Path,
    op: &Operation,
    rows: Vec<Fields>,
    batch: bool,
) -> Result<Value, Failure> {
    let count = rows.len();
    let max = op.batch_max.unwrap_or(1).min(64);
    if !(1..=max).contains(&count) {
        return Err(Failure::Invalid(vec![
            json!({"code":"length","min":1,"max":max}),
        ]));
    }
    let mut input = Vec::new();
    let mut issues = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        match arguments(op, row) {
            Ok(bytes) => input.extend(bytes),
            Err(Failure::Invalid(errors)) if batch => {
                issues.push(json!({"index":index,"issues":errors}));
            }
            Err(e) => return Err(e),
        }
    }
    if !issues.is_empty() {
        return Err(Failure::Invalid(issues));
    }
    let run = async {
        let mut child = Command::new(worker)
            .args((0..count).flat_map(|_| op.calls().map(|out| &out.function)))
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Failure::Worker)?;
        let mut stdin = child.stdin.take().ok_or(Failure::Worker)?;
        stdin.write_all(&input).await.map_err(|_| Failure::Worker)?;
        drop(stdin);
        let output = child
            .wait_with_output()
            .await
            .map_err(|_| Failure::Worker)?;
        if !output.status.success() {
            return Err(Failure::Worker);
        }
        let mut bytes = output.stdout.as_slice();
        let mut results = (0..count)
            .map(|_| response(op, &mut bytes).ok_or(Failure::Worker))
            .collect::<Result<Vec<_>, _>>()?;
        if !bytes.is_empty() {
            return Err(Failure::Worker);
        }
        Ok(if batch {
            Value::Array(results)
        } else {
            results.remove(0)
        })
    };
    timeout(Duration::from_secs(2), run)
        .await
        .map_err(|_| Failure::Timeout)?
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Case {
    #[serde(skip)]
    rule: Option<usize>,
    pub(super) operation: String,
    input: Fields,
    expect: Fields,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    operation: String,
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    when: Fields,
    expect: Fields,
}

pub(super) fn plan_policy(
    program: &isk::CheckedProgram<'_>,
    contract: &Contract,
    data: Value,
) -> Result<isk::policy::PolicyEdit, String> {
    use isk::policy::Outcome;
    let table: Table = serde_json::from_value(data).map_err(|e| e.to_string())?;
    let op = contract.get(&table.operation).ok_or("unknown operation")?;
    if op.record || op.parameters.len() != 1 || op.outputs.len() != 1 {
        return Err("expected one scalar input and one scalar result".into());
    }
    let (field, input) = op.parameters.first_key_value().unwrap();
    let (key, output) = op.outputs.first_key_value().unwrap();
    let bounds = input.bounds.unwrap_or([0, u64::MAX]);
    let mut rules = Vec::new();
    for rule in table.rules {
        let range = match rule.when.0.get(field) {
            None => bounds,
            Some(condition) => {
                let (lo, hi) =
                    isk::decision::interval(condition).ok_or("expected an integer range")?;
                [lo, hi]
            }
        };
        let value = rule.expect.0.get(key).ok_or("missing output")?;
        let result = if let Some(n) = value.as_u64() {
            Outcome::Number(n)
        } else {
            Outcome::Flag(value.as_bool().ok_or("expected bool or u64")?)
        };
        rules.push((range, result));
    }
    program.plan_policy(&output.function, bounds, rules)
}

fn expand(table: Table, contract: &Contract) -> Result<Vec<Case>, String> {
    use isk::decision::{plan, Domain};
    let op = contract.get(&table.operation).ok_or("unknown operation")?;
    let mut domains = BTreeMap::new();
    for (name, p) in &op.parameters {
        let domain = match p.kind {
            Scalar::Bool => Domain::Boolean,
            Scalar::Text => Domain::Choices(
                p.choices
                    .clone()
                    .ok_or_else(|| format!("`{name}` needs finite choices"))?,
            ),
            Scalar::U64 => {
                let [min, max] = p.bounds.unwrap_or([0, u64::MAX]);
                Domain::Integer(min, max)
            }
        };
        domains.insert(name.clone(), domain);
    }
    for (index, rule) in table.rules.iter().enumerate() {
        let expected = &rule.expect.0;
        if expected.keys().ne(op.outputs.keys()) {
            return Err(format!(
                "rule {index}: expected exactly the output fields {:?}",
                op.outputs.keys()
            ));
        }
        for (name, out) in &op.outputs {
            let value = &expected[name];
            let valid = match out.kind {
                Scalar::Bool => value.is_boolean(),
                Scalar::Text => value.is_string(),
                Scalar::U64 => value.is_u64(),
            };
            if !valid {
                return Err(format!("rule {index}: wrong type for `{name}`"));
            }
        }
    }
    let rows = table
        .rules
        .iter()
        .map(|rule| &rule.when.0)
        .collect::<Vec<_>>();
    let mut cases = Vec::new();
    let mut issues = Vec::new();
    for probe in plan(&domains, &rows)? {
        if let [index] = probe.matches.as_slice() {
            cases.push(Case {
                rule: Some(*index),
                operation: table.operation.clone(),
                input: Fields(probe.input),
                expect: table.rules[*index].expect.clone(),
            });
        } else {
            issues.push(
                json!({"code":if probe.matches.is_empty() {"gap"} else {"overlap"},
                "input":probe.input,"rules":probe.matches}),
            );
        }
    }
    if !issues.is_empty() {
        return Err(
            json!({"schema_version":1,"ok":false,"operation":table.operation,
            "error":"invalid decision table","issues":issues})
            .to_string(),
        );
    }
    Ok(cases)
}

pub(super) fn read_cases(file: &Path, contract: &Contract) -> Result<Vec<Case>, String> {
    let source = crate::read_source(file)?;
    parse_cases(file, contract, &source)
}

pub(super) fn parse_cases(
    file: &Path,
    contract: &Contract,
    source: &str,
) -> Result<Vec<Case>, String> {
    if source.trim_start().starts_with('{') {
        let table = serde_json::from_str(source).map_err(|e| format!("{}: {e}", file.display()))?;
        return expand(table, contract);
    }
    let cases: Vec<Case> =
        serde_json::from_str(source).map_err(|e| format!("{}: {e}", file.display()))?;
    if cases.is_empty() {
        return Err("at least one service case is required".into());
    }
    Ok(cases)
}

pub(super) fn test(
    contract: &Contract,
    worker: PathBuf,
    cases: Vec<Case>,
) -> Result<Value, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let mut reports = Vec::new();
    let mut passed = true;
    for (index, case) in cases.into_iter().enumerate() {
        let mut report = json!({"index":index,"operation":case.operation});
        if let Some(rule) = case.rule {
            report["rule"] = json!(rule);
            report["input"] = json!(case.input.0);
        }
        let issue = match contract.get(&case.operation) {
            None => Some(
                json!({"error":"unknown operation","available":contract.keys().collect::<Vec<_>>()}),
            ),
            Some(op) => match runtime.block_on(invoke(&worker, op, vec![case.input], false)) {
                Err(e) => Some(e.detail()),
                Ok(actual) => {
                    let expected = case.expect.0;
                    let names = expected
                        .keys()
                        .chain(op.outputs.keys())
                        .collect::<BTreeSet<_>>();
                    let mut differences = Vec::new();
                    for field in names {
                        if expected.get(field) != actual.get(field) {
                            differences.push(json!({"field":field,"expected":expected.get(field),"actual":actual.get(field)}));
                        }
                    }
                    (!differences.is_empty())
                        .then(|| json!({"error":"output mismatch","issues":differences}))
                }
            },
        };
        report["ok"] = json!(issue.is_none());
        if let Some(detail) = issue {
            passed = false;
            report["detail"] = detail;
        }
        reports.push(report);
    }
    Ok(json!({"schema_version":1,"ok":passed,"cases":reports}))
}
