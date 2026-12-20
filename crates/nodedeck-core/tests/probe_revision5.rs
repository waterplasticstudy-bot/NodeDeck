//! Execute production daemon scheduling under fully mocked network operations.
#![deny(dead_code, unused_imports)]
#[test]
fn dual_protocol_python_regressions() {
    let interpreter = std::env::var("NODEDECK_TEST_PYTHON").unwrap_or_else(|_| "python".into());
    let result = std::process::Command::new(interpreter)
        .arg("-B")
        .arg(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/probe_revision5.py"))
        .output()
        .expect("Python 3 is required for probe regressions");
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}
