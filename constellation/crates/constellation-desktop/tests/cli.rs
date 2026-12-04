use std::{
    path::Path,
    process::{Command, Output},
};
fn invoke(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_constellation"))
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn headless_exit_codes_and_atomic_conversion() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let good = root.join("architecture.graphjson");
    let bad = root.join("malformed/dangling.graphjson");
    let temp = tempfile::tempdir().unwrap();
    let dst = temp.path().join("exchange.graphml");
    let (src, out) = (good.to_str().unwrap(), dst.to_str().unwrap());
    let report = invoke(&["validate", src, "--json"]);
    assert!(report.status.success());
    let json: serde_json::Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(json["nodes"], 20);
    assert_eq!(json["version"], 1);
    let invalid = invoke(&["validate", bad.to_str().unwrap(), "--json"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&invalid.stdout).unwrap()["valid"],
        false
    );
    assert_eq!(invoke(&["validate", out]).status.code(), Some(3));
    assert_eq!(
        invoke(&["convert", src, out, "--graphml-mode", "portable"])
            .status
            .code(),
        Some(2)
    );
    assert!(!dst.exists());
    assert!(invoke(&["convert", src, out]).status.success());
    let original = std::fs::read(&dst).unwrap();
    assert_eq!(invoke(&["convert", src, out]).status.code(), Some(3));
    assert_eq!(std::fs::read(&dst).unwrap(), original);
    assert!(invoke(&["convert", src, out, "--force"]).status.success());
    assert!(invoke(&["validate", out]).status.success());
}
