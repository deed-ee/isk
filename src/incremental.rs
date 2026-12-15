//! Advisory, opt-in evidence for deterministic local tests. Never cache executables.
use super::{execute_tests, fs, json, Command, Digest, Path, Sha256};
use std::collections::BTreeMap;

pub fn run(path: &Path, program: &isk::CheckedProgram<'_>, roots: &[&str]) -> Result<bool, String> {
    let tests = program.test_roots(roots)?;
    let toolchain = Command::new("rustc")
        .arg("-vV")
        .output()
        .map_err(|e| e.to_string())?;
    if !toolchain.status.success() {
        return Err("cannot identify rustc".into());
    }
    let mut digest = Sha256::new();
    digest.update(toolchain.stdout);
    digest.update(include_str!("lib.rs"));
    digest.update(include_str!("feedback.rs"));
    digest.update(include_str!("project.rs"));
    digest.update(include_str!("../Cargo.toml"));
    digest.update(include_str!("main.rs"));
    digest.update(include_str!("incremental.rs"));
    digest.update(include_str!("../Cargo.lock"));
    digest.update(
        fs::canonicalize(path)
            .map_err(|e| e.to_string())?
            .as_os_str()
            .as_encoded_bytes(),
    );
    let dir = Path::new(".isk-build").join("test-evidence");
    let file = dir.join(format!("{:x}.json", digest.finalize()));
    let previous: BTreeMap<String, String> = fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut current = BTreeMap::new();
    let mut run = Vec::new();
    let mut reused = Vec::new();
    for test in tests {
        let hash = program.test_fingerprint(test.name)?;
        if previous.get(test.name) == Some(&hash) {
            reused.push(test.name);
        } else {
            run.push(test.name);
        }
        current.insert(test.name, hash);
    }
    let (ok, results) = execute_tests(path, program, &run)?;
    for result in &results {
        if result["status"] != "passed" {
            current.remove(result["symbol"]["name"].as_str().unwrap());
        }
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut temp, &current).map_err(|e| e.to_string())?;
    temp.persist(&file).map_err(|e| e.to_string())?;
    println!(
        "{}",
        json!({"schema_version":1,"ok":ok,"tests":results,"reused":reused,"advisory":true})
    );
    Ok(ok)
}
