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

#[test]
fn python_and_rust_use_the_same_server_tuning_constants() {
    use nodedeck_domain::constants::*;
    let python = include_str!("../assets/remote_agent.py");
    for expected in [
        format!(
            "SERVER_TUNING_SSRF_CIDRS = (\"{}\", \"{}\")",
            SERVER_TUNING_SSRF_CIDRS[0], SERVER_TUNING_SSRF_CIDRS[1]
        ),
        format!("SERVER_TUNING_DOH_PRIMARY_HOST = \"{SERVER_TUNING_DOH_PRIMARY_HOST}\""),
        format!("SERVER_TUNING_DOH_FALLBACK_HOST = \"{SERVER_TUNING_DOH_FALLBACK_HOST}\""),
        format!("SERVER_TUNING_DOH_PATH = \"{SERVER_TUNING_DOH_PATH}\""),
        format!("SERVER_TUNING_DNS_CACHE_CAPACITY = {SERVER_TUNING_DNS_CACHE_CAPACITY}"),
        format!("SERVER_TUNING_GOGC = {SERVER_TUNING_GOGC}"),
        format!("SERVER_TUNING_NICE = {SERVER_TUNING_NICE}"),
        format!("SERVER_TUNING_TCP_BASE_MSS = {SERVER_TUNING_TCP_BASE_MSS}"),
        format!("SERVER_TUNING_TCP_MTU_PROBE_FLOOR = {SERVER_TUNING_TCP_MTU_PROBE_FLOOR}"),
        format!("SERVER_TUNING_TCP_REORDERING = {SERVER_TUNING_TCP_REORDERING}"),
        format!("SERVER_TUNING_NETDEV_BUDGET_USECS = {SERVER_TUNING_NETDEV_BUDGET_USECS}"),
        format!("SERVER_TUNING_NETDEV_BUDGET = {SERVER_TUNING_NETDEV_BUDGET}"),
        format!("SERVER_TUNING_SMALL_MEM_MIB = {SERVER_TUNING_SMALL_MEM_MIB}"),
        format!("SERVER_TUNING_SYSCTL_PATH = \"{SERVER_TUNING_SYSCTL_PATH}\""),
        format!("SERVER_TUNING_NIC_SERVICE_PATH = \"{SERVER_TUNING_NIC_SERVICE_PATH}\""),
        format!("SERVER_TUNING_SINGBOX_DROPIN_PATH = \"{SERVER_TUNING_SINGBOX_DROPIN_PATH}\""),
        format!("SERVER_TUNING_JOURNALD_DROPIN_PATH = \"{SERVER_TUNING_JOURNALD_DROPIN_PATH}\""),
        format!("SERVER_TUNING_BACKUP_ROOT = \"{SERVER_TUNING_BACKUP_ROOT}\""),
    ] {
        assert!(
            python.contains(&expected),
            "remote_agent.py missing aligned constant: {expected}"
        );
    }
}
