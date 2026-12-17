//! Experimental HTTP host. Only `service.toml` exports are callable.
mod http;
mod runtime;
pub(crate) mod workflow;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::net::SocketAddr;
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    post: BTreeMap<String, Export>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Export {
    batch_max: Option<usize>,
    result: Option<String>,
    fields: Option<BTreeMap<String, String>>,
    #[serde(default)]
    bounds: BTreeMap<String, [u64; 2]>,
    #[serde(default)]
    choices: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scalar {
    U64,
    Bool,
    Text,
}

impl Scalar {
    fn checked(ty: &str) -> Option<Self> {
        match ty {
            "u64" => Some(Self::U64),
            "bool" => Some(Self::Bool),
            "text" => Some(Self::Text),
            _ => None,
        }
    }

    fn schema(self) -> Value {
        match self {
            Self::Bool => json!({"type":"boolean"}),
            Self::U64 => json!({"type":"integer","minimum":0,"maximum":u64::MAX}),
            Self::Text => json!({"type":"string"}),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Parameter {
    kind: Scalar,
    #[serde(skip_serializing_if = "Option::is_none")]
    bounds: Option<[u64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    choices: Option<Vec<String>>,
}

impl Parameter {
    fn schema(&self) -> Value {
        let mut schema = self.kind.schema();
        if let Some([min, max]) = self.bounds {
            schema["minimum"] = json!(min);
            schema["maximum"] = json!(max);
        }
        if let Some(choices) = &self.choices {
            schema["enum"] = json!(choices);
        }
        schema
    }
}

#[derive(Serialize, Deserialize)]
struct Output {
    function: String,
    args: Vec<String>,
    kind: Scalar,
}

#[derive(Serialize, Deserialize)]
struct Operation {
    #[serde(skip_serializing_if = "Option::is_none")]
    batch_max: Option<usize>,
    #[serde(default)]
    record: bool,
    parameters: BTreeMap<String, Parameter>,
    outputs: BTreeMap<String, Output>,
}

impl Operation {
    fn calls(&self) -> impl Iterator<Item = &Output> {
        self.outputs
            .values()
            .take(if self.record { 1 } else { self.outputs.len() })
    }
}

type Contract = BTreeMap<String, Operation>;

fn resolve(program: &isk::CheckedProgram<'_>, config: Config) -> Result<Contract, String> {
    let mut contract = Contract::new();
    for (name, mut export) in config.post {
        if export.batch_max.is_some_and(|n| !(1..=64).contains(&n)) {
            return Err(format!("`{name}.batch_max` must be 1..64"));
        }
        if name == "health"
            || name.is_empty()
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Err(format!("invalid or reserved route `{name}`"));
        }
        let record = export.fields.is_none() && export.result.is_none();
        let fields = match (export.result, export.fields) {
            (None, None) => BTreeMap::from([(name.clone(), name.clone())]),
            (Some(field), None) => BTreeMap::from([(field, name.clone())]),
            (None, Some(fields)) if (1..=16).contains(&fields.len()) => fields,
            _ => return Err(format!("`{name}` requires either result or 1..16 fields")),
        };
        let mut parameters = BTreeMap::<String, Parameter>::new();
        let mut outputs = BTreeMap::new();
        for (key, function) in fields {
            if key.trim().is_empty() || key.chars().any(char::is_control) {
                return Err(format!("invalid result field for `{name}`"));
            }
            let info = program
                .inspect_function(&function)
                .map_err(|e| e.message())?;
            let result_fields = if record {
                if !(1..=16).contains(&info.result_fields.len()) {
                    return Err(format!(
                        "`{function}` must return a record with 1..16 fields or declare result"
                    ));
                }
                info.result_fields
            } else {
                BTreeMap::from([(key, info.result)])
            };
            let mut args = Vec::new();
            for (field, ty) in info.parameters {
                let ty =
                    Scalar::checked(&ty).ok_or_else(|| format!("invalid parameter `{field}`"))?;
                if let Some(previous) = parameters.get(&field) {
                    if previous.kind != ty {
                        return Err(format!(
                            "conflicting types for shared input `{name}.{field}`"
                        ));
                    }
                } else {
                    let bounds = export.bounds.remove(&field);
                    if bounds.is_some_and(|[min, max]| ty != Scalar::U64 || min > max) {
                        return Err(format!("invalid bounds for `{name}.{field}`"));
                    }
                    let choices = export.choices.remove(&field);
                    if choices.as_ref().is_some_and(|values| {
                        ty != Scalar::Text
                            || values.is_empty()
                            || values.iter().collect::<BTreeSet<_>>().len() != values.len()
                    }) {
                        return Err(format!("invalid choices for `{name}.{field}`"));
                    }
                    parameters.insert(
                        field.clone(),
                        Parameter {
                            kind: ty,
                            bounds,
                            choices,
                        },
                    );
                }
                args.push(field);
            }
            for (field, ty) in result_fields {
                let kind = Scalar::checked(&ty)
                    .ok_or_else(|| format!("`{function}` must return u64, bool or text"))?;
                outputs.insert(
                    field,
                    Output {
                        function: function.clone(),
                        args: args.clone(),
                        kind,
                    },
                );
            }
        }
        if let Some(field) = export.bounds.keys().chain(export.choices.keys()).next() {
            return Err(format!("unknown parameter `{name}.{field}`"));
        }
        contract.insert(
            name,
            Operation {
                batch_max: export.batch_max,
                record,
                parameters,
                outputs,
            },
        );
    }
    if contract.is_empty() {
        return Err("at least one [post.function] export is required".into());
    }
    Ok(contract)
}

fn object(properties: BTreeMap<&str, Value>) -> Value {
    let mut schema = json!({"type":"object","properties":properties,"additionalProperties":false});
    if !properties.is_empty() {
        schema["required"] = json!(properties.keys().collect::<Vec<_>>());
    }
    json!({"application/json":{"schema":schema}})
}

fn openapi(contract: &Contract) -> Value {
    let mut paths = json!({});
    for (name, op) in contract {
        let input = object(
            op.parameters
                .iter()
                .map(|(field, p)| (field.as_str(), p.schema()))
                .collect(),
        );
        let output = object(
            op.outputs
                .iter()
                .map(|(field, out)| (field.as_str(), out.kind.schema()))
                .collect(),
        );
        paths[format!("/{name}")] = json!({"post": {
            "operationId": name,
            "requestBody":{"required":true,"content":input},
            "responses":{
                "200":{"description":"ISK result","content":output},
                "4XX":{"description":"Invalid request"},
                "5XX":{"description":"Handler failure, overload or timeout"}
            }
        }});
        if let Some(max) = op.batch_max {
            let mut batch = paths[format!("/{name}")].clone();
            let post = &mut batch["post"];
            post["operationId"] = json!(format!("batch.{name}"));
            for pointer in [
                "/requestBody/content/application~1json/schema",
                "/responses/200/content/application~1json/schema",
            ] {
                let schema = post.pointer_mut(pointer).unwrap();
                *schema = json!({"type":"array","minItems":1,"maxItems":max,"items":schema});
            }
            paths[format!("/batch/{name}")] = batch;
        }
    }
    json!({"openapi":"3.1.0","info":{"title":"ISK service","version":"1"},"paths":paths})
}

fn worker(dir: &Path) -> std::path::PathBuf {
    dir.join(format!("worker{}", std::env::consts::EXE_SUFFIX))
}

fn compile(
    program: &isk::CheckedProgram<'_>,
    contract: &Contract,
    dir: &Path,
) -> Result<(), String> {
    let exports = contract
        .values()
        .flat_map(|op| op.outputs.values())
        .map(|output| output.function.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let rust = isk::compile_scalar_worker(program, &exports)?;
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    super::compile_native(&rust, &temp.path().join("worker.rs"), &worker(dir))
}

fn bind(args: &[OsString]) -> Result<SocketAddr, String> {
    match args {
        [] => Ok(([127, 0, 0, 1], 8080).into()),
        [flag, address] if flag == "--bind" => address
            .to_string_lossy()
            .parse()
            .map_err(|_| "expected --bind IP:PORT".into()),
        _ => Err(super::usage().into()),
    }
}

pub fn execute(cmd: &str, root: &Path, args: Vec<OsString>) -> Result<(), String> {
    if cmd == "serve-built" {
        let address = bind(&args)?;
        let data = super::read_source(&root.join("contract.json"))?;
        let contract = serde_json::from_str(&data).map_err(|e| format!("invalid bundle: {e}"))?;
        return http::serve(address, contract, worker(root));
    }
    let path = isk::project::application_entry(root)?;
    let source = isk::project::load(&path)?;
    let program = isk::CheckedProgram::validate(&source).map_err(|e| {
        if matches!(cmd, "service-spec" | "service-test") {
            super::invalid_source_json(&source, e)
        } else {
            format!("{}: {e}", path.display())
        }
    })?;
    let contract = load_contract(root, &program)?;
    dispatch(cmd, root, args, &program, contract)
}

fn load_contract(root: &Path, program: &isk::CheckedProgram<'_>) -> Result<Contract, String> {
    let config = root.join("service.toml");
    let fail = |msg: String| format!("{}: ISK-SERVICE-001: {msg}", config.display());
    if !fs::symlink_metadata(&config)
        .map_err(|e| fail(e.to_string()))?
        .is_file()
    {
        return Err(fail("expected a regular file".into()));
    }
    let settings =
        toml::from_str(&super::read_source(&config)?).map_err(|e| fail(e.to_string()))?;
    resolve(program, settings).map_err(fail)
}

fn dispatch(
    cmd: &str,
    root: &Path,
    args: Vec<OsString>,
    program: &isk::CheckedProgram<'_>,
    contract: Contract,
) -> Result<(), String> {
    match (cmd, args.as_slice()) {
        ("service-spec", []) => println!("{}", openapi(&contract)),
        ("service-spec", [name]) => {
            let name = name.to_str().ok_or_else(super::usage)?;
            let operation = contract.get(name).ok_or_else(|| {
                json!({
                    "schema_version":1,"ok":false,"error":"unknown operation",
                    "available":contract.keys().collect::<Vec<_>>()
                })
                .to_string()
            })?;
            println!(
                "{}",
                json!({"schema_version":1,"ok":true,"post":format!("/{name}"),
                "inputs":operation.parameters, "outputs":operation.outputs,"batch_max":operation.batch_max})
            );
        }
        ("service-test", [] | [_]) => {
            let default = root.join("cases.json");
            let cases =
                runtime::read_cases(args.first().map(Path::new).unwrap_or(&default), &contract)?;
            let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
            compile(program, &contract, temp.path())?;
            let report = runtime::test(&contract, worker(temp.path()), cases)?;
            println!("{report}");
            drop(temp);
            if report["ok"] != true {
                std::process::exit(1);
            }
        }
        ("build-service", [out]) => {
            let out = Path::new(out);
            let io = |e| format!("{}: {e}", out.display());
            fs::create_dir(out).map_err(io)?;
            let stage = tempfile::tempdir_in(out).map_err(io)?;
            let host = format!("isk{}", std::env::consts::EXE_SUFFIX);
            compile(program, &contract, stage.path())?;
            fs::write(
                stage.path().join("contract.json"),
                serde_json::to_vec(&contract).map_err(|e| e.to_string())?,
            )
            .map_err(io)?;
            fs::copy(
                std::env::current_exe().map_err(io)?,
                stage.path().join(&host),
            )
            .map_err(io)?;
            for file in [
                worker(stage.path()),
                stage.path().join("contract.json"),
                stage.path().join(host),
            ] {
                fs::rename(&file, out.join(file.file_name().unwrap())).map_err(io)?;
            }
            println!("{}", out.display());
        }
        ("serve", _) => {
            let address = bind(&args)?;
            let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
            compile(program, &contract, temp.path())?;
            http::serve(address, contract, worker(temp.path()))?;
        }
        _ => return Err(super::usage().into()),
    }
    Ok(())
}
