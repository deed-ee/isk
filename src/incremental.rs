//! Advisory, opt-in evidence for deterministic local tests. Never cache executables.
use super::{execute_tests, fs, json, Command, Digest, Path, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub struct Evidence {
    file: PathBuf,
    previous: BTreeMap<String, String>,
    current: BTreeMap<String, String>,
}

impl Evidence {
    pub fn open(path: &Path, reuse: bool, scope: &str) -> Result<Self, String> {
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
        digest.update(include_str!("context.rs"));
        digest.update(include_str!("decision.rs"));
        digest.update(include_str!("policy.rs"));
        digest.update(include_str!("service/mod.rs"));
        digest.update(include_str!("service/runtime.rs"));
        digest.update(include_str!("service/workflow.rs"));
        digest.update(include_str!("worker.rs.in"));
        digest.update(include_str!("../Cargo.lock"));
        digest.update(
            fs::canonicalize(path)
                .map_err(|e| e.to_string())?
                .as_os_str()
                .as_encoded_bytes(),
        );
        let dir = Path::new(".isk-build").join("test-evidence");
        let file = dir.join(format!("{scope}-{:x}.json", digest.finalize()));
        let previous = reuse
            .then(|| fs::read(&file).ok())
            .flatten()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Ok(Self {
            file,
            previous,
            current: BTreeMap::new(),
        })
    }

    pub fn matches(&mut self, key: &str, hash: String) -> bool {
        let same = self.previous.get(key) == Some(&hash);
        if same {
            self.current.insert(key.into(), hash);
        }
        same
    }

    pub fn passed(&mut self, key: &str, hash: String) {
        self.current.insert(key.into(), hash);
    }

    pub fn tests(
        &mut self,
        path: &Path,
        program: &isk::CheckedProgram<'_>,
        roots: &[&str],
    ) -> Result<serde_json::Value, String> {
        let mut run = Vec::new();
        let mut reused = Vec::new();
        let mut pending = BTreeMap::new();
        for name in roots.iter().copied() {
            let hash = program.test_fingerprint(name)?;
            if self.matches(name, hash.clone()) {
                reused.push(name);
            } else {
                run.push(name);
                pending.insert(name, hash);
            }
        }
        let (ok, results) = execute_tests(path, program, &run)?;
        for result in &results {
            if result["status"] == "passed" {
                let name = result["symbol"]["name"].as_str().unwrap();
                self.passed(name, pending.remove(name).unwrap());
            }
        }
        Ok(json!({"schema_version":1,"ok":ok,"tests":results,"reused":reused,"advisory":true}))
    }

    pub fn save(self) -> Result<(), String> {
        let dir = self.file.parent().unwrap();
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut temp, &self.current).map_err(|e| e.to_string())?;
        temp.persist(self.file).map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub fn run(path: &Path, program: &isk::CheckedProgram<'_>, roots: &[&str]) -> Result<bool, String> {
    let names = program
        .test_roots(roots)?
        .into_iter()
        .map(|test| test.name)
        .collect::<Vec<_>>();
    let mut evidence = Evidence::open(path, true, "test")?;
    let report = evidence.tests(path, program, &names)?;
    evidence.save()?;
    println!("{report}");
    Ok(report["ok"] == true)
}
