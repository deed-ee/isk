//! Project CLI adapter for checked change context and offline verification.
use super::{compile, load_contract, runtime, worker, Contract};
use crate::incremental::Evidence;
use isk::{project::Sources, CheckedProgram};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

struct Suite {
    name: String,
    data: Value,
    cases: Vec<runtime::Case>,
}

fn suites(root: &Path, contract: &Contract) -> Result<Vec<Suite>, String> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name == "cases.json" || name.ends_with(".rules.json") {
            if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                return Err(format!("expected a regular fixture: {name}"));
            }
            files.push((name.to_owned(), entry.path()));
        }
    }
    files.sort();
    let mut result = Vec::new();
    for (name, file) in files {
        let text = crate::read_source(&file)?;
        let cases = runtime::parse_cases(&file, contract, &text)?;
        for case in &cases {
            if !contract.contains_key(&case.operation) {
                return Err(format!("{name}: unknown operation `{}`", case.operation));
            }
        }
        let data = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        result.push(Suite { name, data, cases });
    }
    Ok(result)
}

fn context(
    program: &CheckedProgram<'_>,
    source: &Sources,
    name: &str,
    roots: &[&str],
    contract: &Contract,
    suites: &[Suite],
) -> Result<Value, String> {
    let change = program.change_context(name)?;
    let (path, start) = source.span(change.definition.start);
    let tests = roots
        .iter()
        .copied()
        .filter(|n| change.impacted.contains(n))
        .collect::<Vec<_>>();
    let operations = contract
        .iter()
        .filter(|(_, op)| {
            op.calls()
                .any(|out| change.impacted.contains(out.function.as_str()))
        })
        .map(|(name, op)| {
            let outputs = op
                .outputs
                .iter()
                .map(|(field, out)| (field, out.kind))
                .collect::<BTreeMap<_, _>>();
            let handlers = op
                .calls()
                .map(|out| (&out.function, &out.args))
                .collect::<BTreeMap<_, _>>();
            (
                name.as_str(),
                json!({"inputs":op.parameters,"outputs":outputs,"handlers":handlers,"batch_max":op.batch_max}),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut fixtures = json!({});
    for suite in suites {
        if let Some(array) = suite.data.as_array() {
            let cases = array
                .iter()
                .filter(|item| {
                    item["operation"]
                        .as_str()
                        .is_some_and(|op| operations.contains_key(op))
                })
                .collect::<Vec<_>>();
            if !cases.is_empty() {
                fixtures[&suite.name] = json!(cases);
            }
        } else if operations.contains_key(suite.cases[0].operation.as_str()) {
            fixtures[&suite.name] = suite.data.clone();
        }
    }
    Ok(json!({"schema_version":1,"ok":true,"target":name,
        "definition":{"path":path,"start":start,"end":start+change.definition.len(),
            "source":&source[change.definition]},
        "callers":change.callers,"dependencies":change.dependencies,
        "tests":tests,"operations":operations,"fixtures":fixtures}))
}

fn fingerprint(
    program: &CheckedProgram<'_>,
    contract: &Contract,
    suite: &Suite,
) -> Result<String, String> {
    let functions = suite
        .cases
        .iter()
        .flat_map(|case| contract[&case.operation].calls())
        .map(|out| out.function.as_str())
        .collect::<BTreeSet<_>>();
    let mut hash = Sha256::new();
    hash.update(serde_json::to_vec(&(contract, &suite.data)).map_err(|e| e.to_string())?);
    for function in functions {
        hash.update(program.test_fingerprint(function)?);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn verify(
    path: &Path,
    program: &CheckedProgram<'_>,
    roots: &[&str],
    contract: &Contract,
    suites: Vec<Suite>,
    changed: bool,
) -> Result<Value, String> {
    if roots.is_empty() && suites.is_empty() {
        return Err("no verify_ tests or service fixtures found".into());
    }
    let mut evidence = Evidence::open(path, changed, "verify")?;
    let mut report = evidence.tests(path, program, roots)?;
    report["advisory"] = json!(changed);
    let mut results = json!({});
    let mut temp = None;
    for suite in suites {
        let key = format!("fixture:{}", suite.name);
        let hash = fingerprint(program, contract, &suite)?;
        let count = suite.cases.len();
        if evidence.matches(&key, hash.clone()) {
            results[&suite.name] = json!({"ok":true,"reused":true,"count":count});
            continue;
        }
        if temp.is_none() {
            let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
            compile(program, contract, dir.path())?;
            temp = Some(dir);
        }
        let run = runtime::test(contract, worker(temp.as_ref().unwrap().path()), suite.cases)?;
        let failures = run["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| case["ok"] != true)
            .collect::<Vec<_>>();
        if failures.is_empty() {
            evidence.passed(&key, hash);
        } else {
            report["ok"] = json!(false);
        }
        results[&suite.name] =
            json!({"ok":failures.is_empty(),"count":count,"reused":false,"failures":failures});
    }
    evidence.save()?;
    report["fixtures"] = results;
    Ok(report)
}

fn policy_snapshot(
    source: &Sources,
    contract: &Contract,
    suites: &[Suite],
    name: &str,
    edit: &Value,
) -> Result<String, String> {
    let data = suites
        .iter()
        .map(|s| (&s.name, &s.data))
        .collect::<Vec<_>>();
    let bytes = serde_json::to_vec(&(source.span(0).0, &**source, contract, data, name, edit))
        .map_err(|e| e.to_string())?;
    Ok(format!("sha256:{:x}", Sha256::digest(bytes)))
}

fn policy(
    root: &Path,
    program: &CheckedProgram<'_>,
    source: &Sources,
    contract: &Contract,
    suites: Vec<Suite>,
    args: &[PathBuf],
) -> Result<Value, String> {
    let (name, apply) = match args {
        [name] => (name, None),
        [name, flag, hash] if flag == Path::new("--apply") => (name, Some(hash)),
        _ => return Err(crate::usage().into()),
    };
    let name = name.to_str().ok_or_else(crate::usage)?;
    let suite = suites
        .iter()
        .find(|s| s.name == name && name.ends_with(".rules.json"))
        .ok_or("expected a project *.rules.json file name")?;
    let edit = runtime::plan_policy(program, contract, suite.data.clone())?;
    let (file, original) = source.file_at(edit.range.start);
    let (_, start) = source.span(edit.range.start);
    let end = start + edit.range.len();
    let change = json!({"path":file,"start":start,"end":end,"replacement":edit.replacement});
    let snapshot = policy_snapshot(source, contract, &suites, name, &change)?;
    let stale = "ISK-EDIT-005: project does not match the planned snapshot";
    if apply.is_some_and(|s| s.to_str() != Some(&snapshot)) {
        return Err(stale.into());
    }
    let mut result = json!({"schema_version":1,"ok":true,"snapshot":snapshot,"target":edit.target,
        "edit":change,"applied":false});
    if apply.is_some() {
        crate::editable_file(file)?;
        let mut candidate = source.to_string();
        candidate.replace_range(edit.range, &edit.replacement);
        let checked = CheckedProgram::new(&candidate)?;
        let roots = checked.verification_roots()?;
        let report = verify(source.span(0).0, &checked, &roots, contract, suites, false)?;
        result["ok"] = report["ok"].clone();
        result["verification"] = report;
        if result["ok"] == true {
            let current = isk::project::load(&isk::project::application_entry(root)?)?;
            let rechecked = CheckedProgram::new(&current)?;
            let (contract, suites) = inputs(root, &rechecked)?;
            if policy_snapshot(&current, &contract, &suites, name, &change)? != snapshot {
                return Err(stale.into());
            }
            let mut updated = original.to_owned();
            updated.replace_range(start..end, &edit.replacement);
            crate::write_rename(file, original, &updated)?;
            result["applied"] = json!(true);
        }
    }
    Ok(result)
}

fn inputs(root: &Path, program: &CheckedProgram<'_>) -> Result<(Contract, Vec<Suite>), String> {
    let contract = match fs::symlink_metadata(root.join("service.toml")) {
        Ok(_) => load_contract(root, program)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Contract::new(),
        Err(e) => return Err(e.to_string()),
    };
    let cases = suites(root, &contract)?;
    Ok((contract, cases))
}

pub fn execute(cmd: &str, args: Vec<PathBuf>) -> Result<Value, String> {
    let (root, target, changed) = match (cmd, args.as_slice()) {
        ("context", [name]) => (Path::new("."), Some(name), false),
        ("context", [root, name]) => (root.as_path(), Some(name), false),
        ("verify", []) => (Path::new("."), None, false),
        ("verify", [flag]) if flag == Path::new("--changed") => (Path::new("."), None, true),
        ("verify", [root]) => (root.as_path(), None, false),
        ("verify", [root, flag]) if flag == Path::new("--changed") => (root.as_path(), None, true),
        ("plan-rules", [root, ..]) => (root.as_path(), None, false),
        _ => return Err(crate::usage().into()),
    };
    let path = isk::project::application_entry(root)?;
    let source = isk::project::load(&path)?;
    let program =
        CheckedProgram::validate(&source).map_err(|e| crate::invalid_source_json(&source, e))?;
    let roots = program.verification_roots()?;
    let (contract, suites) = inputs(root, &program)?;
    if cmd == "plan-rules" {
        return policy(root, &program, &source, &contract, suites, &args[1..]);
    }
    match target {
        Some(name) => context(
            &program,
            &source,
            name.to_str().ok_or_else(crate::usage)?,
            &roots,
            &contract,
            &suites,
        ),
        None => verify(&path, &program, &roots, &contract, suites, changed),
    }
}
