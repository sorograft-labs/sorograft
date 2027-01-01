//! End-to-end: the binary on the committed example fixtures.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_sorograft"))
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn sorograft(args: &[&str]) -> (i32, String) {
    let (code, out, _) = run(args);
    (code, out)
}

#[test]
fn safe_upgrade_exits_0() {
    let (code, out) = sorograft(&[
        "check",
        "fixtures/vault-v1.wasm",
        "fixtures/vault-v2-safe.wasm",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.lines().any(|l| l.starts_with("compatible")), "{out}");
}

#[test]
fn breaking_upgrade_exits_1_and_names_the_field() {
    let (code, out) = sorograft(&[
        "check",
        "fixtures/vault-v1.wasm",
        "fixtures/vault-v2-breaking.wasm",
        "-f",
        "json",
    ]);
    assert_eq!(code, 1);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["verdict"], "breaking");
    assert_eq!(v["old"]["path"], "fixtures/vault-v1.wasm");
    assert_eq!(v["new"]["path"], "fixtures/vault-v2-breaking.wasm");
    assert!(v["new"]["sdk_version"]
        .as_str()
        .unwrap()
        .starts_with("30.1.0"));
    assert!(v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["rule"] == "SG102" && f["subject"] == "Config.cap"));
}

#[test]
fn missing_file_exits_2() {
    let (code, _) = sorograft(&["check", "nope.wasm", "fixtures/vault-v1.wasm"]);
    assert_eq!(code, 2);
}

#[test]
fn both_bad_paths_are_reported() {
    let (code, _, err) = run(&["check", "a.wasm", "b.wasm"]);
    assert_eq!(code, 2);
    assert!(err.contains("a.wasm") && err.contains("b.wasm"), "{err}");
}

#[test]
fn identical_builds_warn() {
    let (code, _, err) = run(&["check", "fixtures/vault-v1.wasm", "fixtures/vault-v1.wasm"]);
    assert_eq!(code, 0);
    assert!(err.contains("old and new are identical"), "{err}");
}

#[test]
fn inspect_headings_have_counts() {
    let (_, out) = sorograft(&["inspect", "fixtures/vault-v1.wasm"]);
    assert!(out.contains("functions (6)"), "{out}");
    assert!(out.contains("errors (1)"), "{out}");
}

#[test]
fn old_build_can_come_from_stdin() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sorograft"))
        .args(["check", "-", "fixtures/vault-v2-breaking.wasm"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("runs");
    let wasm = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/vault-v1.wasm"
    ))
    .unwrap();
    child.stdin.take().unwrap().write_all(&wasm).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Config.cap"));
}

#[test]
fn both_builds_from_stdin_is_rejected() {
    let (code, _, err) = run(&["check", "-", "-"]);
    assert_eq!(code, 2);
    assert!(err.contains("only one of old and new"), "{err}");
}

#[test]
fn contract_id_as_path_gets_a_fetch_hint() {
    let id = "CCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF";
    let (code, _, err) = run(&["check", id, "fixtures/vault-v1.wasm"]);
    assert_eq!(code, 2);
    assert!(err.contains("stellar contract fetch --id"), "{err}");
}

#[test]
fn completions_for_every_shell() {
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        let (code, out) = sorograft(&["completions", shell]);
        assert_eq!(code, 0, "{shell}");
        assert!(out.contains("sorograft"), "{shell}: {out}");
    }
}

#[test]
fn reports_name_both_sdk_versions() {
    let (_, out) = sorograft(&[
        "check",
        "fixtures/vault-v1.wasm",
        "fixtures/vault-v2-safe.wasm",
    ]);
    assert!(
        out.starts_with("deployed build: soroban-sdk 30.1.0, new build: soroban-sdk 30.1.0\n"),
        "{out}"
    );
    let (_, md) = sorograft(&[
        "check",
        "fixtures/vault-v1.wasm",
        "fixtures/vault-v2-safe.wasm",
        "-f",
        "markdown",
    ]);
    assert!(
        md.contains("\n\ndeployed build: soroban-sdk 30.1.0"),
        "{md}"
    );
}

#[test]
fn inspect_cli_matches_the_library() {
    let (_, out) = sorograft(&["inspect", "fixtures/vault-v1.wasm"]);
    let iface = sorograft::spec::load("fixtures/vault-v1.wasm".as_ref()).unwrap();
    assert_eq!(out, sorograft::inspect::text(&iface));
    assert!(out.starts_with("built with soroban-sdk 30.1.0"), "{out}");
}

#[test]
fn allowed_rules_do_not_fail_the_check() {
    let pair = [
        "check",
        "fixtures/vault-v1.wasm",
        "fixtures/vault-v2-breaking.wasm",
    ];
    // Allowing only the warning leaves the breaking findings failing.
    let (code, out) = sorograft(&[&pair[..], &["--allow", "SG004"]].concat());
    assert_eq!(code, 1);
    assert!(out.contains("(allowed)"), "{out}");
    // Allowing every rule that fires makes it pass.
    let all = "SG102,SG122,SG001,SG003,SG202,SG303,SG004";
    let (code, out) = sorograft(&[&pair[..], &["--allow", all]].concat());
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("8 allowed"), "{out}");
}

#[test]
fn unknown_rule_id_is_bad_input() {
    let (code, _, err) = run(&[
        "check",
        "fixtures/vault-v1.wasm",
        "fixtures/vault-v2-safe.wasm",
        "--allow",
        "SG999",
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("not a sorograft rule id"), "{err}");
}

#[test]
fn allow_one_subject_from_the_cli() {
    let (code, out) = sorograft(&[
        "check",
        "fixtures/vault-v1.wasm",
        "fixtures/vault-v2-breaking.wasm",
        "--allow",
        "SG001:balance",
    ]);
    assert_eq!(code, 1);
    assert!(out.contains("(allowed) function removed"), "{out}");
}

#[test]
fn explain_prints_the_rule_section() {
    let (code, out) = sorograft(&["explain", "sg102"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("## SG102:"), "{out}");
    assert!(!out.contains("## SG103"), "{out}");
    let (code, _, err) = run(&["explain", "SG999"]);
    assert_eq!(code, 2);
    assert!(err.contains("SG001"), "{err}");
}

#[test]
fn sarif_output_is_valid_shape() {
    let (code, out) = sorograft(&[
        "check",
        "fixtures/vault-v1.wasm",
        "fixtures/vault-v2-breaking.wasm",
        "-f",
        "sarif",
        "--allow",
        "SG004",
    ]);
    assert_eq!(code, 1);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["version"], "2.1.0");
    let run = &v["runs"][0];
    assert_eq!(run["tool"]["driver"]["name"], "sorograft");
    let results = run["results"].as_array().unwrap();
    assert_eq!(results.len(), 8);
    for r in results {
        // Every result references a rule declared by the driver.
        let id = r["ruleId"].as_str().unwrap();
        assert!(run["tool"]["driver"]["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["id"] == id));
        assert_eq!(
            r["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
            "fixtures/vault-v2-breaking.wasm"
        );
    }
    let allowed = results.iter().find(|r| r["ruleId"] == "SG004").unwrap();
    assert_eq!(allowed["suppressions"][0]["kind"], "external");
}

#[test]
fn long_version_names_the_pinned_soroban_spec() {
    let (code, out) = sorograft(&["--version"]);
    assert_eq!(code, 0);
    let spec = out
        .split("(soroban-spec ")
        .nth(1)
        .and_then(|s| s.split(')').next())
        .expect("--version names soroban-spec");
    let manifest =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    assert!(
        manifest.contains(&format!("soroban-spec = \"={spec}\"")),
        "--version says soroban-spec {spec}, Cargo.toml pins something else"
    );
}

#[test]
fn quiet_prints_only_the_verdict() {
    let (code, out) = sorograft(&[
        "check",
        "-q",
        "fixtures/vault-v1.wasm",
        "fixtures/vault-v2-breaking.wasm",
    ]);
    assert_eq!(code, 1);
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(out.starts_with("breaking"), "{out}");
}
