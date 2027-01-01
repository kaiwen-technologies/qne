#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, process::Command};

use qne_module_cli::{Report, check, create};
use serde_json::{Value, json};

/// A new module, changed by `change`, and what is found then.
fn after(change: impl FnOnce(&Path)) -> Report {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("module");
    create("example.timer", &folder).unwrap();
    change(&folder);
    check(&folder)
}

fn manifest(folder: &Path, change: impl FnOnce(&mut Value)) {
    let path = folder.join("manifest.json");
    let mut value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut value);
    fs::write(path, value.to_string()).unwrap();
}

fn one(found: &[String], parts: &[&str]) {
    let fits = found.len() == 1 && parts.iter().all(|part| found[0].contains(part));
    assert!(fits, "{parts:?} expected, found {found:?}");
}

#[test]
fn a_new_module_has_no_problems() {
    let report = after(|_| ());
    assert_eq!(report.problems, [""; 0]);
    one(&report.notes, &["store/icon.png"]);
}

#[test]
fn problems_of_the_manifest_are_those_of_qne() {
    let report = after(|folder| {
        manifest(folder, |value| {
            value["runtime"]["entrypoint"] = json!("../index.html");
            value["contributes"] = json!({"widgets": [{"id": "other.module.w", "titleKey": "t"}]});
        });
    });
    assert_eq!(report.problems.len(), 2, "{report:?}");
    let report = after(|folder| manifest(folder, |value| value["colour"] = json!("red")));
    one(&report.problems, &["manifest.json", "colour"]);
    let report = after(|folder| fs::remove_file(folder.join("manifest.json")).unwrap());
    one(&report.problems, &["manifest.json"]);
}

#[test]
fn what_would_not_start_is_a_problem() {
    let report = after(|folder| fs::remove_file(folder.join("ui/index.html")).unwrap());
    one(&report.problems, &["entrypoint", "ui/index.html"]);
    let report = after(|folder| {
        manifest(folder, |value| value["runtime"]["tier"] = json!("trusted"));
    });
    one(&report.problems, &["isolated"]);
    let report = after(|folder| {
        fs::rename(folder.join("ui/index.html"), folder.join("ui/index.htm")).unwrap();
        manifest(folder, |value| {
            value["runtime"]["entrypoint"] = json!("ui/index.htm")
        });
    });
    one(&report.problems, &["entrypoint", ".html"]);
    let report = after(|folder| {
        manifest(folder, |value| {
            value["platforms"] = json!(["windows-arm64"])
        });
    });
    one(&report.problems, &["platforms"]);
    let report = after(|folder| {
        let file = fs::File::create(folder.join("ui/large.png")).unwrap();
        file.set_len((64 << 20) + 1).unwrap();
    });
    one(&report.problems, &["ui/large.png", "64 MiB"]);
    let report = after(|folder| manifest(folder, |value| value["sdkRange"] = json!("^7")));
    one(&report.problems, &["sdkRange", "^7"]);
    let report = after(|folder| {
        fs::write(folder.join("locales/tr.json"), "{\"module.name\": 1}").unwrap();
    });
    one(&report.problems, &["locales/tr.json"]);
    let report = after(|folder| {
        fs::write(folder.join("ui/index.html"), "<script>go()</script>").unwrap();
    });
    one(
        &report.problems,
        &["ui/index.html", "scripts inside a page"],
    );
    let report = after(|folder| fs::write(folder.join("ui/my page.html"), "").unwrap());
    one(&report.problems, &["ui/my page.html"]);
}

#[test]
fn what_is_only_strange_is_a_note() {
    let notes = |change: &dyn Fn(&Path)| {
        let report = after(|folder| {
            fs::create_dir(folder.join("store")).unwrap();
            fs::write(folder.join("store/icon.png"), "").unwrap();
            change(folder);
        });
        assert_eq!(report.problems, [""; 0]);
        report.notes
    };
    assert_eq!(notes(&|_| ()), [""; 0]);
    let call = |folder: &Path| {
        fs::write(
            folder.join("ui/main.js"),
            "qne.fetch('https://api.example.com')",
        )
        .unwrap();
    };
    one(&notes(&call), &["ui/main.js", "network.fetch"]);
    let hosts = json!([
        {"capability": "network.fetch", "reasonKey": "module.name", "hosts": ["api.example.com"]}
    ]);
    let allowed = notes(&|folder| {
        call(folder);
        manifest(folder, |value| value["permissions"] = hosts.clone());
    });
    assert_eq!(allowed, [""; 0]);
    let none = json!([{"capability": "clipboard.read", "reasonKey": "module.name"}]);
    let early = notes(&|folder| manifest(folder, |value| value["permissions"] = none.clone()));
    one(&early, &["clipboard.read"]);
    let unserved = notes(&|folder| fs::write(folder.join("ui/a.wasm"), "").unwrap());
    one(&unserved, &["ui/a.wasm"]);
    let untranslated = notes(&|folder| fs::remove_file(folder.join("locales/tr.json")).unwrap());
    one(&untranslated, &["locales/tr.json"]);
}

#[test]
fn the_modules_of_qne_pass() {
    for name in [
        "board", "calendar", "finance", "fitness", "focus", "goals", "habits", "journal", "notes",
        "prompts", "tasks",
    ] {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../modules")
            .join(name);
        let report = check(&folder);
        assert_eq!(report.problems, [""; 0], "{name}");
        assert_eq!(report.notes, [""; 0], "{name}");
    }
}

#[test]
fn nothing_is_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("mine"), "x").unwrap();
    assert!(create("example.timer", dir.path()).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let folder = dir.path().join("new");
    for id in ["timer", "Example.Timer", "../a.b", ""] {
        assert!(create(id, &folder).is_err(), "{id}");
        assert!(!folder.exists());
    }
}

#[test]
fn the_exit_code_tells_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("module");
    let run = |arguments: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_qne-module"));
        let output = command.args(arguments).output().unwrap();
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
        )
    };
    let path = folder.to_str().unwrap();
    assert_eq!(run(&["create", "example.timer", path]).0, Some(0));
    assert_eq!(run(&["create", "example.timer", path]).0, Some(1));
    let (code, text) = run(&["check", path]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("no problems found"), "{text}");
    fs::remove_dir_all(folder.join("ui")).unwrap();
    let (code, text) = run(&["check", path]);
    assert_eq!(code, Some(1));
    assert!(text.starts_with("problem: "), "{text}");
    assert_eq!(run(&[]).0, Some(2));
}
