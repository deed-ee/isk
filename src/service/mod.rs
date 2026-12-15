//! Experimental HTTP host. Only `service.toml` exports are callable.
mod http;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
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
    result: String,
    #[serde(default)]
    bounds: BTreeMap<String, [u64; 2]>,
}

#[derive(Serialize, Deserialize)]
struct Parameter {
    name: String,
    boolean: bool,
    bounds: Option<[u64; 2]>,
}

#[derive(Serialize, Deserialize)]
struct Operation {
    parameters: Vec<Parameter>,
    result: String,
    boolean: bool,
}

type Contract = BTreeMap<String, Operation>;

fn resolve(program: &isk::CheckedProgram<'_>, config: Config) -> Result<Contract, String> {
    let mut contract = Contract::new();
    for (name, mut export) in config.post {
        if name == "health" {
            return Err("`health` is reserved for the host".into());
        }
        let function = program.inspect_function(&name).map_err(|e| e.message())?;
        if !matches!(function.result, "bool" | "u64") {
            return Err(format!("`{name}` must return u64 or bool"));
        }
        if export.result.trim().is_empty() || export.result.chars().any(char::is_control) {
            return Err(format!("invalid result field for `{name}`"));
        }
        let mut parameters = Vec::new();
        for (field, ty) in function.parameters {
            let bounds = export.bounds.remove(&field);
            if let Some([min, max]) = bounds {
                if ty != "u64" || min > max {
                    return Err(format!("invalid bounds for `{name}.{field}`"));
                }
            }
            parameters.push(Parameter {
                name: field,
                boolean: ty == "bool",
                bounds,
            });
        }
        if let Some(field) = export.bounds.keys().next() {
            return Err(format!("unknown parameter `{name}.{field}`"));
        }
        contract.insert(
            name,
            Operation {
                parameters,
                result: export.result,
                boolean: function.result == "bool",
            },
        );
    }
    if contract.is_empty() {
        return Err("at least one [post.function] export is required".into());
    }
    Ok(contract)
}

fn scalar(boolean: bool, bounds: Option<[u64; 2]>) -> Value {
    if boolean {
        json!({"type":"boolean"})
    } else {
        let [min, max] = bounds.unwrap_or([0, u64::MAX]);
        json!({"type":"integer","minimum":min,"maximum":max})
    }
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
                .map(|p| (p.name.as_str(), scalar(p.boolean, p.bounds)))
                .collect(),
        );
        let output = object(BTreeMap::from([(
            op.result.as_str(),
            scalar(op.boolean, None),
        )]));
        paths[format!("/{name}")] = json!({"post": {
            "operationId": name,
            "requestBody":{"required":true,"content":input},
            "responses":{
                "200":{"description":"ISK result","content":output},
                "4XX":{"description":"Invalid request"},
                "5XX":{"description":"Handler failure, overload or timeout"}
            }
        }});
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
    let exports = contract.keys().map(String::as_str).collect::<Vec<_>>();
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
    let source = super::read_source(&path)?;
    let program =
        isk::CheckedProgram::new(&source).map_err(|e| format!("{}: {e}", path.display()))?;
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
    let contract = resolve(&program, settings).map_err(fail)?;
    match (cmd, args.as_slice()) {
        ("service-spec", []) => println!("{}", openapi(&contract)),
        ("build-service", [out]) => {
            let out = Path::new(out);
            let io = |e| format!("{}: {e}", out.display());
            fs::create_dir(out).map_err(io)?;
            let stage = tempfile::tempdir_in(out).map_err(io)?;
            let host = format!("isk{}", std::env::consts::EXE_SUFFIX);
            compile(&program, &contract, stage.path())?;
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
            compile(&program, &contract, temp.path())?;
            http::serve(address, contract, worker(temp.path()))?;
        }
        _ => return Err(super::usage().into()),
    }
    Ok(())
}
