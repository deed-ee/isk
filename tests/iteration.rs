use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_isk"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn report(output: Output, ok: bool) -> Value {
    assert_eq!(output.status.success(), ok, "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"))
}

#[test]
fn repairs_are_jointly_checked_and_ambiguous_names_are_not_guessed() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = dir.join("input.isk");
    let source = r#"record Invoice { total: u64 }
fn cost(price: u64) -> u64 { price }
fn read(item: Invoice) -> u64 { item.totla }
fn amount(units: u64) -> u64 { untis }
fn main() { let label = "🎁"; print(cots(2)) }"#;
    fs::write(&path, source).unwrap();
    let result = report(run(dir, &["diagnose", "input.isk"]), false);
    assert_eq!(result["diagnostics"].as_array().unwrap().len(), 3);
    let edits = result["validated_edits"].as_array().unwrap();
    assert_eq!(edits.len(), 3);
    let mut repaired = source.to_owned();
    for edit in edits.iter().rev() {
        repaired.replace_range(
            edit["start"].as_u64().unwrap() as usize..edit["end"].as_u64().unwrap() as usize,
            edit["replacement"].as_str().unwrap(),
        );
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    isk::check_source(&repaired).unwrap();
    for broken in [
        "fn main() { let cost = 1; let cast = 2; print(cist) }",
        "fn main() { let price = 1; if prcie {} else {} }",
    ] {
        let diagnosis = isk::diagnose(broken);
        assert_eq!(diagnosis.errors.len(), 1);
        assert!(diagnosis.repairs.is_empty());
    }
}

#[test]
fn records_have_nominal_identity_required_fields_and_copyable_text() {
    let defs = "record A { name: text, count: u64 } record B { name: text, count: u64 }";
    let source = format!(
        "{defs} fn identity(item: A) -> A {{ item }}
        fn main() {{ let a: A = A {{ count: 2, name: \"Zürich\" }};
        let _first = print(identity(a).name); print(a.count) }}"
    );
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.isk"), source).unwrap();
    let output = run(dir.path(), &["run", "app.isk"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "Zürich\n2\n");
    let bad = isk::check_source(&format!(
        "{defs} fn bad() -> A {{ A {{ name: 7, name: 3, total: true }} }} fn main() {{}}"
    ))
    .unwrap_err();
    for expected in ["expects text", "duplicate", "total", "missing `count`"] {
        assert!(bad.message.contains(expected), "{bad}");
    }
    assert!(isk::check_source(&format!("{defs} fn bad(a:A) -> B {{ a }} fn main() {{}}")).is_err());
}

#[test]
fn module_privacy_locations_and_incremental_transitive_invalidation() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let entry = dir.join("main.isk");
    let lib = dir.join("rates.isk");
    let app="use rates;\nfn cost() -> u64 { 7 }\nfn check_fee() -> bool { rates::fee() == 5 }\nfn other() -> bool { cost() == 7 }\nfn main() {}";
    let rates = "module rates;\nfn cost() -> u64 { 5 }\npub fn fee() -> u64 { cost() }";
    fs::write(&entry, app).unwrap();
    fs::write(&lib, rates).unwrap();
    let api = report(run(dir, &["interface", "main.isk", "rates"]), true);
    assert_eq!(api["exports"].as_array().unwrap().len(), 1);
    assert_eq!(api["exports"][0]["name"], "rates::fee");
    let symbol = report(
        run(dir, &["inspect", "main.isk", "rates::fee", "--json"]),
        true,
    );
    assert_eq!(symbol["function"]["declaration"]["path"], "rates.isk");
    assert_eq!(symbol["calls"][0]["path"], "main.isk");
    let preview = run(dir, &["rename", "main.isk", "cost", "local_price"]);
    assert_eq!(
        String::from_utf8(preview.stdout).unwrap(),
        app.replace("cost", "local_price")
    );
    let test = |pass| {
        report(
            run(
                dir,
                &["test", "main.isk", "check_fee", "other", "--incremental"],
            ),
            pass,
        )
    };
    assert_eq!(test(true)["tests"].as_array().unwrap().len(), 2);
    assert_eq!(test(true)["reused"], json!(["check_fee", "other"]));
    fs::write(&lib, rates.replace("{ 5 }", "{ 6 }")).unwrap();
    for _ in 0..2 {
        let result = test(false);
        assert_eq!(result["reused"], json!(["other"]));
        assert_eq!(result["tests"][0]["symbol"]["name"], "check_fee");
        assert_eq!(result["tests"][0]["status"], "returned_false");
    }
    let full = report(run(dir, &["test", "main.isk", "check_fee", "other"]), false);
    assert_eq!(full["tests"].as_array().unwrap().len(), 2);
    fs::write(&lib, rates.replace("{ 5 }", "{ missing }")).unwrap();
    let bad = report(run(dir, &["diagnose", "main.isk"]), false);
    assert_eq!(bad["diagnostics"][0]["path"], "rates.isk");
    assert_eq!(bad["diagnostics"][0]["line"], 2);
    fs::write(&lib, format!("{rates}\nfn hidden() -> bool {{ true }}")).unwrap();
    assert!(!run(dir, &["test", "main.isk", "rates::hidden"])
        .status
        .success());
    fs::write(&lib, rates).unwrap();
    fs::write(&entry, app.replace("rates::fee", "rates::cost")).unwrap();
    assert!(String::from_utf8_lossy(&run(dir, &["check", "main.isk"]).stderr).contains("private"));
    fs::write(&entry, app).unwrap();
    for invalid in [
        "module rates;\nuse rates;",
        "module wrong;",
        "module rates;\nfn main() {}",
    ] {
        fs::write(&lib, invalid).unwrap();
        assert!(!run(dir, &["check", "main.isk"]).status.success());
    }
    // The imported module exists, so do not report it as missing.
    fs::write(&lib, rates).unwrap();
    fs::write(&entry, format!("{app}\nrecord Late {{ id: u64 }}")).unwrap();
    let late = report(run(dir, &["diagnose", "main.isk"]), false);
    assert_eq!(late["diagnostics"][0]["code"], "ISK-RECORD-005");
    assert_eq!(late["diagnostics"][0]["path"], "main.isk");
}
