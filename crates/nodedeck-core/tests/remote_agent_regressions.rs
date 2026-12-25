//! Exercise actual Python handler functions without SSH or external side effects.
#![deny(dead_code, unused_imports)]

use std::path::Path;
use std::process::Command;

#[test]
fn remote_agent_python_regressions() {
    run_python_regressions("remote_agent_regressions.py");
}

#[test]
fn relay_health_python_regressions() {
    run_python_regressions("relay_health.py");
}

fn run_python_regressions(name: &str) {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(name);
    let configured = std::env::var("NODEDECK_TEST_PYTHON").ok();
    let interpreters = configured
        .iter()
        .map(String::as_str)
        .chain(["python3", "python"]);
    for interpreter in interpreters {
        let version = Command::new(interpreter).arg("--version").output();
        if !version.is_ok_and(|output| output.status.success()) {
            continue;
        }
        let output = Command::new(interpreter)
            .arg("-B")
            .arg(&script)
            .output()
            .expect("start Python regression suite");
        assert!(
            output.status.success(),
            "Python regression failure:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    panic!("Python 3 is required for remote-agent regressions; set NODEDECK_TEST_PYTHON to its executable");
}

#[test]
fn python_and_rust_use_the_same_anti_location_domains() {
    let python = include_str!("../assets/remote_agent.py");
    let (_, tail) = python.split_once("ANTI_CHINA_DOMAINS = [").unwrap();
    let (body, _) = tail.split_once(']').unwrap();
    let domains = body
        .lines()
        .map(|line| line.trim().trim_end_matches(',').trim_matches('"'))
        .filter(|domain| !domain.is_empty())
        .collect::<Vec<_>>();
    assert_eq!(
        domains,
        nodedeck_domain::constants::EXPORT_ANTI_LOCATION_DOMAINS
    );
}
