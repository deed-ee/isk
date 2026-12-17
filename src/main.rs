use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use serde_json::json;
use sha2::{Digest, Sha256};

mod incremental;
mod service;

fn usage() -> &'static str {
    concat!(
        "Usage: isk new <directory> [--service]\n",
        "       isk serve <project-dir> [--bind IP:PORT]\n",
        "       isk service-spec <project-dir> [operation]\n",
        "       isk service-test <project-dir> [cases.json]\n",
        "       isk build-service <project-dir> <new-bundle-dir>\n",
        "       isk serve-built <bundle-dir> [--bind IP:PORT]\n",
        "       isk check <file.isk|project-dir> [--diagnostics=tsv|--json]\n",
        "       isk diagnose <file.isk|project-dir>\n",
        "       isk context [project-dir] <function>\n",
        "       isk verify [project-dir] [--changed]\n",
        "       isk plan-rules <project-dir> <name.rules.json> [--apply <snapshot>]\n",
        "       isk interface <file.isk|project-dir> <module>\n",
        "       isk build <file.isk|project-dir>\n",
        "       isk run <file.isk|project-dir>\n",
        "       isk inspect <file.isk|project-dir> <function> [--callers|--json]\n",
        "       isk rename <file.isk|project-dir> <old-name> <new-name> [--plan | --apply <snapshot>]\n",
        "       isk affected-tests <file.isk|project-dir> <changed-function> [<test-root> ...] [--json]\n",
        "       isk test <file.isk|project-dir> <test-root> ... [--incremental]"
    )
}

fn new_project(root: &Path, service: bool) -> Result<(), String> {
    let io_error = |path: &Path, error| format!("cannot create {}: {error}", path.display());
    fs::create_dir(root).map_err(|error| io_error(root, error))?;
    let src = root.join("src");
    fs::create_dir(&src).map_err(|error| io_error(&src, error))?;
    let entry = src.join("main.isk");
    let mut file = fs::File::create_new(&entry).map_err(|error| io_error(&entry, error))?;
    let source = if service {
        let config = root.join("service.toml");
        fs::File::create_new(&config)
            .and_then(|mut f| f.write_all(include_bytes!("starter/service.toml")))
            .map_err(|error| io_error(&config, error))?;
        let cases = root.join("cases.json");
        fs::File::create_new(&cases)
            .and_then(|mut f| f.write_all(include_bytes!("starter/cases.json")))
            .map_err(|error| io_error(&cases, error))?;
        include_str!("starter/main.isk")
    } else {
        "fn main() {\n    print(42)\n}\n"
    };
    file.write_all(source.as_bytes())
        .map_err(|error| io_error(&entry, error))?;
    println!("{}", entry.display());
    Ok(())
}

fn read_source(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn compile_file(path: &Path) -> Result<String, String> {
    let source = isk::project::load(path)?;
    isk::compile(&source).map_err(|error| format!("{}: {error}", path.display()))
}

fn tsv_field(text: &str) -> String {
    let mut escaped = String::new();
    for ch in text.chars() {
        if ch == '\\' || ch.is_control() {
            escaped.extend(ch.escape_default());
        } else {
            escaped.push(ch);
        }
    }
    escaped
}

fn check_file(path: &Path, tsv: bool) -> Result<(), String> {
    let source = isk::project::load(path)?;
    isk::check_source(&source).map_err(|mut diagnostic| {
        let (path, line) = source.location(diagnostic.line);
        diagnostic.line = line;
        if tsv {
            format!(
                "error\t{}\t{}\t{}\t{}\t{}",
                diagnostic.code,
                diagnostic.line,
                diagnostic.column,
                tsv_field(&path.to_string_lossy()),
                tsv_field(&diagnostic.message)
            )
        } else {
            format!("{}: {diagnostic}", path.display())
        }
    })?;
    if !tsv {
        println!("{}: ok", path.display());
    }
    Ok(())
}

fn invalid_source_json(source: &isk::project::Sources, diagnostic: isk::Diagnostic) -> String {
    let (path, line) = source.location(diagnostic.line);
    json!({
        "schema_version": 1, "ok": false,
        "error": {
            "code": diagnostic.code, "message": diagnostic.message,
            "path": path.to_string_lossy(), "line": line,
            "column": diagnostic.column
        }
    })
    .to_string()
}

fn inspect_json(path: &Path, source: &isk::project::Sources, name: &str) -> Result<(), String> {
    let program = isk::CheckedProgram::validate(source)
        .map_err(|error| invalid_source_json(source, error))?;
    let function = program.inspect_function(name).map_err(|error| {
        json!({
            "schema_version": 1, "ok": false,
            "error": {
                "code": isk::UnknownFunction::CODE, "message": error.message(),
                "path": path.to_string_lossy()
            }
        })
        .to_string()
    })?;
    let parameters: Vec<_> = function
        .parameters
        .iter()
        .map(|(name, ty)| json!({"name": name, "type": ty}))
        .collect();
    let calls: Vec<_> = program
        .call_sites(name)
        .expect("inspected function belongs to this snapshot")
        .map(|call| {
            json!({
                "start": call.callee_range.start, "end": call.callee_range.end,
                "caller_id": call.caller_id, "caller_name": call.caller_name
            })
        })
        .collect();
    let mut report = json!({
        "schema_version": 1, "ok": true,
        "function": {
            "id": function.id, "name": function.name, "parameters": parameters,
            "result": function.result,
            "declaration": {"start": function.declaration.start, "end": function.declaration.end}
        },
        "calls": calls
    });
    if !function.result_fields.is_empty() {
        report["function"]["result_fields"] = json!(function.result_fields);
    }
    if source.multiple() {
        let local = |span: &mut serde_json::Value| {
            let start = span["start"].as_u64().unwrap() as usize;
            let len = span["end"].as_u64().unwrap() as usize - start;
            let (path, offset) = source.span(start);
            span["path"] = json!(path);
            span["start"] = json!(offset);
            span["end"] = json!(offset + len);
        };
        local(&mut report["function"]["declaration"]);
        for call in report["calls"].as_array_mut().unwrap() {
            local(call);
        }
    }
    println!("{report}");
    Ok(())
}

fn build_file(path: &Path) -> Result<PathBuf, String> {
    let rust = compile_file(path)?;
    let input = fs::canonicalize(path)
        .map_err(|error| format!("cannot resolve {}: {error}", path.display()))?;
    let key = Sha256::digest(input.as_os_str().as_encoded_bytes());
    let output_dir = PathBuf::from(".isk-build").join(format!("{key:x}"));
    fs::create_dir_all(&output_dir).map_err(|error| error.to_string())?;
    let stem = path
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "input path must have a valid file name".to_owned())?;
    let rust_path = output_dir.join(format!("{stem}.rs"));
    let binary_path = output_dir.join(if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_owned()
    });
    compile_native(&rust, &rust_path, &binary_path)?;
    Ok(binary_path)
}

fn compile_native(rust: &str, rust_path: &Path, binary_path: &Path) -> Result<(), String> {
    fs::write(rust_path, rust).map_err(|error| error.to_string())?;
    let result = Command::new("rustc")
        .arg("--edition=2021")
        .args(["--crate-name", "isk_program"])
        .arg(rust_path)
        .arg("-o")
        .arg(binary_path)
        .output()
        .map_err(|error| format!("cannot run rustc: {error}"))?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned());
    }
    Ok(())
}

fn run_tests(path: &Path, roots: &[&str], incremental: bool) -> Result<bool, String> {
    let source = isk::project::load(path)?;
    let program = isk::CheckedProgram::validate(&source)
        .map_err(|error| invalid_source_json(&source, error))?;
    if incremental {
        return incremental::run(path, &program, roots);
    }
    let (ok, results) = execute_tests(path, &program, roots)?;
    println!(
        "{}",
        json!({"schema_version": 1, "ok": ok, "tests": results})
    );
    Ok(ok)
}

fn execute_tests(
    path: &Path,
    program: &isk::CheckedProgram<'_>,
    roots: &[&str],
) -> Result<(bool, Vec<serde_json::Value>), String> {
    if roots.is_empty() {
        return Ok((true, vec![]));
    }
    let (tests, rust) = isk::compile_test_harness(program, roots)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let temp =
        tempfile::tempdir().map_err(|error| format!("cannot stage test harness: {error}"))?;
    let binary = temp.path().join(if cfg!(windows) {
        "isk-tests.exe"
    } else {
        "isk-tests"
    });
    compile_native(&rust, &temp.path().join("tests.rs"), &binary)?;

    let mut results = Vec::with_capacity(tests.len());
    let mut passed = true;
    for (index, test) in tests.iter().enumerate() {
        let output = Command::new(&binary)
            .arg(index.to_string())
            .output()
            .map_err(|error| format!("cannot run test `{}`: {error}", test.name))?;
        let status = match output.status.code() {
            Some(0) => "passed",
            Some(2) => "returned_false",
            _ => "runtime_error",
        };
        passed &= status == "passed";
        results.push(json!({
            "symbol": {
                "id": test.id, "name": test.name,
                "declaration": {"start": test.declaration.start, "end": test.declaration.end}
            },
            "status": status,
            "exit_code": output.status.code(),
            "stdout": String::from_utf8_lossy(&output.stdout),
            "stderr": String::from_utf8_lossy(&output.stderr),
        }));
    }
    Ok((passed, results))
}

enum RenameMode {
    Preview,
    Plan,
    Apply(String),
}

fn editable_file(path: &Path) -> Result<fs::Metadata, String> {
    let io_error = |error| format!("cannot update {}: {error}", path.display());
    let metadata = fs::symlink_metadata(path).map_err(io_error)?;
    if !metadata.is_file() || metadata.permissions().readonly() {
        return Err("ISK-EDIT-006: rename apply requires a writable regular file".to_owned());
    }
    Ok(metadata)
}

fn write_rename(path: &Path, source: &str, edited: &str) -> Result<(), String> {
    let io_error = |error| format!("cannot update {}: {error}", path.display());
    let metadata = editable_file(path)?;
    if edited == source {
        return Ok(());
    }
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
    staged.write_all(edited.as_bytes()).map_err(io_error)?;
    staged
        .as_file()
        .set_permissions(metadata.permissions())
        .map_err(io_error)?;
    staged.as_file().sync_all().map_err(io_error)?;
    editable_file(path)?;
    if read_source(path)? != source {
        return Err("ISK-EDIT-005: source changed since the rename was planned".to_owned());
    }
    staged
        .persist(path)
        .map_err(|error| io_error(error.error))?;
    Ok(())
}

fn rename_file(path: &Path, from: &str, to: &str, mode: RenameMode) -> Result<(), String> {
    if matches!(mode, RenameMode::Apply(_)) {
        editable_file(path)?;
    }
    let source = isk::project::load(path)?;
    let (entry, libraries) = source.split_at(source.entry_len());
    let fingerprint = || format!("sha256:{:x}", Sha256::digest(source.as_bytes()));
    if let RenameMode::Apply(expected) = &mode {
        if *expected != fingerprint() {
            return Err(format!(
                "{}: ISK-EDIT-005: source does not match the planned snapshot",
                path.display()
            ));
        }
    }
    let with_path = |error| format!("{}: {error}", path.display());
    let program = isk::CheckedProgram::new(&source).map_err(with_path)?;
    let plan = program.plan_rename(from, to).map_err(with_path)?;
    match mode {
        RenameMode::Preview | RenameMode::Apply(_) => {
            let edited = plan.apply(&source).map_err(with_path)?;
            let edited = edited
                .strip_suffix(libraries)
                .ok_or("rename would modify a library")?;
            if matches!(mode, RenameMode::Preview) {
                print!("{edited}");
            } else {
                if *isk::project::load(path)? != *source {
                    return Err("ISK-EDIT-005: project changed after validation".into());
                }
                write_rename(path, entry, edited)?;
            }
        }
        RenameMode::Plan => {
            println!("snapshot\t{}", fingerprint());
            for range in plan.edits() {
                println!(
                    "replace\t{}\t{}\t{}",
                    range.start,
                    range.end,
                    plan.replacement()
                );
            }
        }
    }
    Ok(())
}

fn execute() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let command = args.next().and_then(|arg| arg.into_string().ok());
    if let Some(cmd @ ("context" | "verify" | "plan-rules")) = command.as_deref() {
        let report =
            service::workflow::execute(cmd, args.map(PathBuf::from).collect()).map_err(|e| {
                if serde_json::from_str::<serde_json::Value>(&e).is_ok() {
                    e
                } else {
                    json!({"schema_version":1,"ok":false,"error":e}).to_string()
                }
            })?;
        println!("{report}");
        if report["ok"] != true {
            process::exit(1);
        }
        return Ok(());
    }
    let path = args.next().map(PathBuf::from).ok_or_else(usage)?;
    let path = if matches!(
        command.as_deref(),
        Some(
            "check"
                | "build"
                | "run"
                | "inspect"
                | "test"
                | "affected-tests"
                | "rename"
                | "diagnose"
                | "interface"
        )
    ) && path.is_dir()
    {
        isk::project::application_entry(&path)?
    } else {
        path
    };
    if command.as_deref() == Some("new") {
        return match args.next() {
            None => new_project(&path, false),
            Some(flag) if flag == "--service" && args.next().is_none() => new_project(&path, true),
            _ => Err(usage().to_owned()),
        };
    }
    if let Some(
        cmd @ ("serve" | "serve-built" | "service-spec" | "service-test" | "build-service"),
    ) = command.as_deref()
    {
        return service::execute(cmd, &path, args.collect());
    }
    if command.as_deref() == Some("interface") {
        let module = args
            .next()
            .and_then(|v| v.into_string().ok())
            .ok_or_else(usage)?;
        if args.next().is_some() {
            return Err(usage().into());
        }
        let source = isk::project::load(&path)?;
        let program = isk::CheckedProgram::new(&source)?;
        let exports = program.module_exports(&module);
        if exports.is_empty() {
            return Err(format!("module `{module}` has no visible exports"));
        }
        let items=exports.iter().map(|f|json!({"name":f.name,"parameters":f.parameters,"result":f.result,"result_fields":f.result_fields})).collect::<Vec<_>>();
        println!(
            "{}",
            json!({"schema_version":1,"module":module,"exports":items})
        );
        return Ok(());
    }
    if command.as_deref() == Some("diagnose") {
        if args.next().is_some() {
            return Err(usage().into());
        }
        let source = isk::project::load(&path)?;
        let diagnosis = isk::diagnose(&source);
        let errors = diagnosis
            .errors
            .iter()
            .map(|d| {
                let (file, line) = source.location(d.line);
                json!({"code":d.code,"message":d.message,"path":file,"line":line,"column":d.column})
            })
            .collect::<Vec<_>>();
        let edits = diagnosis.repairs.iter().map(|e|{
            let (file,start)=source.span(e.range.start);
            json!({"path":file,"start":start,"end":start+e.range.len(),"replacement":e.replacement})
        }).collect::<Vec<_>>();
        println!(
            "{}",
            json!({"schema_version":1,"ok":errors.is_empty(),"path":path,
            "snapshot":format!("sha256:{:x}",Sha256::digest(source.as_bytes())),
            "diagnostics":errors,"validated_edits":edits})
        );
        if !errors.is_empty() {
            process::exit(1);
        }
        return Ok(());
    }
    if command.as_deref() == Some("test") {
        let mut roots = args
            .map(|name| name.into_string())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| usage())?;
        let incremental = roots.last().is_some_and(|s| s == "--incremental");
        if incremental {
            roots.pop();
        }
        if roots.is_empty() {
            return Err(usage().to_owned());
        }
        let roots: Vec<_> = roots.iter().map(String::as_str).collect();
        if !run_tests(&path, &roots, incremental)? {
            process::exit(1);
        }
        return Ok(());
    }
    if command.as_deref() == Some("affected-tests") {
        let changed = args
            .next()
            .and_then(|name| name.into_string().ok())
            .ok_or_else(usage)?;
        let mut roots = args
            .map(|name| name.into_string())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| usage())?;
        let json_output = roots.last().is_some_and(|arg| arg == "--json");
        if json_output {
            roots.pop();
        }
        if changed == "--json" || roots.iter().any(|root| root == "--json") {
            return Err(usage().to_owned());
        }
        let roots: Vec<_> = roots.iter().map(String::as_str).collect();
        let source = isk::project::load(&path)?;
        let program = isk::CheckedProgram::validate(&source).map_err(|error| {
            if json_output {
                invalid_source_json(&source, error)
            } else {
                format!("{}: {error}", path.display())
            }
        })?;
        match (program.affected_tests(&changed, &roots), json_output) {
            (isk::TestSelection::Focused(roots), true) => println!(
                "{}",
                json!({"schema_version": 1, "ok": true, "scope": "focused", "tests": roots})
            ),
            (isk::TestSelection::Full(reason), true) => println!(
                "{}",
                json!({"schema_version": 1, "ok": true, "scope": "full", "reason": reason.code()})
            ),
            (isk::TestSelection::Focused(roots), false) => {
                println!("scope\tfocused");
                for root in roots {
                    println!("test\t{root}");
                }
            }
            (isk::TestSelection::Full(reason), false) => println!("scope\tfull\t{}", reason.code()),
        }
        return Ok(());
    }
    if command.as_deref() == Some("inspect") {
        let name = args.next().and_then(|arg| arg.into_string().ok());
        let Some(name) = name else {
            return Err(usage().to_owned());
        };
        let include_callers = match args.next() {
            None => false,
            Some(flag) if flag == "--callers" && args.next().is_none() => true,
            Some(flag) if flag == "--json" && args.next().is_none() => {
                return inspect_json(&path, &isk::project::load(&path)?, &name);
            }
            Some(_) => return Err(usage().to_owned()),
        };
        let source = isk::project::load(&path)?;
        let with_path = |error| format!("{}: {error}", path.display());
        let program = isk::CheckedProgram::new(&source).map_err(with_path)?;
        let function = program
            .inspect_function(&name)
            .map_err(|error| with_path(error.to_string()))?;
        let call_sites = if include_callers {
            Some(program.call_sites(&name).map_err(with_path)?)
        } else {
            None
        };
        let params = function
            .parameters
            .iter()
            .map(|(name, ty)| format!("{name}: {ty}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "function\t{}\t{}\t{}\t{}({params}) -> {}",
            function.id,
            function.declaration.start,
            function.declaration.end,
            function.name,
            function.result
        );
        if let Some(sites) = call_sites {
            for site in sites {
                println!(
                    "call\t{}\t{}\t{}\t{}",
                    site.callee_range.start,
                    site.callee_range.end,
                    site.caller_id,
                    site.caller_name
                );
            }
        } else {
            for range in function.calls {
                println!("call\t{}\t{}", range.start, range.end);
            }
        }
        return Ok(());
    }
    if command.as_deref() == Some("rename") {
        let from = args.next().and_then(|arg| arg.into_string().ok());
        let to = args.next().and_then(|arg| arg.into_string().ok());
        let (Some(from), Some(to)) = (from, to) else {
            return Err(usage().to_owned());
        };
        let mode = match args.next() {
            None => RenameMode::Preview,
            Some(flag) if flag == "--plan" && args.next().is_none() => RenameMode::Plan,
            Some(flag) if flag == "--apply" => {
                let expected = args.next().and_then(|arg| arg.into_string().ok());
                let (Some(expected), None) = (expected, args.next()) else {
                    return Err(usage().to_owned());
                };
                RenameMode::Apply(expected)
            }
            Some(_) => return Err(usage().to_owned()),
        };
        return rename_file(&path, &from, &to, mode);
    }
    let extra = args.next();
    if command.as_deref() == Some("check") {
        return match extra {
            None => check_file(&path, false),
            Some(flag) if flag == "--diagnostics=tsv" && args.next().is_none() => {
                check_file(&path, true)
            }
            Some(flag) if flag == "--json" && args.next().is_none() => {
                let source = isk::project::load(&path)?;
                isk::check_source(&source).map_err(|error| invalid_source_json(&source, error))?;
                println!("{}", json!({"schema_version": 1, "ok": true}));
                Ok(())
            }
            Some(_) => Err(usage().to_owned()),
        };
    }
    if extra.is_some() {
        return Err(usage().to_owned());
    }
    match command.as_deref() {
        Some("build") => {
            let binary = build_file(&path)?;
            println!("{}", binary.display());
            Ok(())
        }
        Some("run") => {
            let binary = build_file(&path)?;
            let status = Command::new(binary)
                .status()
                .map_err(|error| format!("cannot run compiled program: {error}"))?;
            if !status.success() {
                process::exit(status.code().unwrap_or(1));
            }
            Ok(())
        }
        _ => Err(usage().to_owned()),
    }
}

fn main() {
    if let Err(error) = execute() {
        eprintln!("{error}");
        process::exit(1);
    }
}
