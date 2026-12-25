//! Alpine NAT SSH 传输层与基础运维采集（总览、日志、校验/重启/端口、备份恢复）

use crate::ssh_client::validate_ssh_fields;
use crate::config_store::{get_ssh_bin, resolve_key_path};
use nodedeck_domain::model::{AppConfig, NatNodeConfig};
#[cfg(target_os = "windows")]
use nodedeck_domain::constants::CREATE_NO_WINDOW;
use nodedeck_domain::constants::{
    DEFAULT_SSH_USER,
    ALPINE_CONFIG_PATH_PATTERN, ALPINE_SSH_TIMEOUT_MS, DEFAULT_NAT_SINGBOX_CONFIG,
    NAT_BACKUP_NAME_PATTERN, SKIP_HOST_EXIT_API_SENTINEL, SSH_CONNECT_TIMEOUT_SECS,
};
use crate::ssh_client::SshError;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::timeout;

/// 编译期静态内嵌 POSIX /bin/sh 采集与运维脚本（兼容 Alpine 3.21 / OpenRC，无需 Python）
const ALPINE_AGENT_SH: &str = include_str!("../../assets/remote_agent_alpine.sh");

static ALPINE_AGENT_SH_LF: OnceLock<String> = OnceLock::new();
static ALPINE_CFG_PATH_RE: OnceLock<Regex> = OnceLock::new();
static NAT_BACKUP_RE: OnceLock<Regex> = OnceLock::new();

fn alpine_agent_sh_lf() -> &'static str {
    ALPINE_AGENT_SH_LF.get_or_init(|| ALPINE_AGENT_SH.replace('\r', ""))
}

fn validate_alpine_cfg_path(raw: &str) -> Result<String, SshError> {
    let trimmed = raw.trim();
    let candidate = if trimmed.is_empty() {
        DEFAULT_NAT_SINGBOX_CONFIG
    } else {
        trimmed
    };
    let re = ALPINE_CFG_PATH_RE
        .get_or_init(|| Regex::new(ALPINE_CONFIG_PATH_PATTERN).expect("valid alpine path regex"));
    if candidate.contains("..") || !re.is_match(candidate) {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "Alpine sing-box 配置文件路径格式无效（仅允许以 / 开头的安全路径字符）",
            None,
        ));
    }
    Ok(candidate.to_string())
}

fn validate_safe_extra(raw: &str) -> Result<(), SshError> {
    if raw.contains('\'') || raw.contains('\n') || raw.contains('\r') {
        return Err(SshError::new("VALIDATION_ERROR", "远端参数包含非法控制字符", None));
    }
    Ok(())
}

fn validate_safe_api_url(raw: &str) -> Result<Option<String>, SshError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed == SKIP_HOST_EXIT_API_SENTINEL {
        return Ok(Some(trimmed.to_string()));
    }
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "自定义出口 API 地址必须以 http:// 或 https:// 开头",
            None,
        ));
    }
    if trimmed.chars().any(|c| c.is_whitespace() || matches!(c, '\'' | '"' | ';' | '|' | '&' | '$' | '`')) {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "自定义出口 API 地址包含非法字符",
            None,
        ));
    }
    Ok(Some(trimmed.to_string()))
}

fn is_idempotent_alpine_action(action: &str) -> bool {
    matches!(
        action,
        "overview"
            | "probe_capabilities"
            | "config"
            | "config_snapshot"
            | "config_bundle"
            | "audit"
            | "audit_bundle"
            | "metrics_history"
            | "telemetry_caps"
            | "telemetry_page"
            | "clash_info"
            | "backups"
            | "logs"
            | "check"
            | "ports"
            | "exit_status"
            | "exit_latency"
    )
}

fn is_transient_alpine_ssh_err(err: &SshError) -> bool {
    if err.code == "SSH_TIMEOUT" {
        return true;
    }
    let lower = err.error.to_ascii_lowercase();
    lower.contains("connection reset")
        || lower.contains("broken pipe")
        || lower.contains("connection closed")
        || lower.contains("closed by remote host")
        || lower.contains("timed out")
        || lower.contains("kex_exchange_identification")
        || lower.contains("unexpected eof")
        || lower.contains("network is unreachable")
}

async fn exec_alpine_script_once(
    key_file: &std::path::Path,
    ssh_port: u16,
    user: &str,
    public_ip: &str,
    remote_sh: &str,
    timeout_ms: u64,
) -> Result<(String, u64), SshError> {
    let mut cmd = Command::new(get_ssh_bin());
    cmd.args([
        "-T",
        "-i",
        &key_file.to_string_lossy(),
        "-p",
        &ssh_port.to_string(),
        "-o",
        "BatchMode=yes",
        "-o",
        &format!("ConnectTimeout={SSH_CONNECT_TIMEOUT_SECS}"),
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        "LogLevel=ERROR",
        "-l",
        user,
        "--",
        public_ip,
        remote_sh,
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let started = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| SshError::new("SSH_ERROR", format!("无法启动 ssh 进程: {e}"), None))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(alpine_agent_sh_lf().as_bytes()).await;
        let _ = stdin.shutdown().await;
    }

    let output = timeout(Duration::from_millis(timeout_ms), child.wait_with_output())
        .await
        .map_err(|_| SshError::new("SSH_TIMEOUT", "连接 NAT SSH 超时，请检查端口映射或远端响应", None))?
        .map_err(|e| SshError::new("SSH_ERROR", format!("读取 NAT SSH 输出失败: {e}"), None))?;

    let elapsed_ms = started.elapsed().as_millis() as u64;
    Ok((checked_agent_output(output)?, elapsed_ms))
}

fn checked_agent_output(output: std::process::Output) -> Result<String, SshError> {
    if !output.status.success() {
        // 失败前 stdout 可能已包含部分配置、密钥对或审计数据。
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = if stderr.trim().is_empty() {
            format!("远端命令返回非零状态 ({})", output.status)
        } else {
            stderr.trim().to_string()
        };
        return Err(SshError::new("ALPINE_SSH_ERR", msg, None));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// 私密配置与证书内容仅从 SSH stdin 传输，固定远端命令不含参数内容。
pub(crate) async fn exec_alpine_stdin_script(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    script: &str,
) -> Result<String, SshError> {
    let target = crate::ssh_client::SshTarget {
        node_id: node.id.clone(),
        host: node.public_ip.clone(),
        ssh_port: node.ssh_port,
        user: if node.ssh_user.is_empty() {
            "root".to_string()
        } else {
            node.ssh_user.clone()
        },
        key_path: if node.ssh_key_path.is_empty() {
            fallback_key_path.to_string()
        } else {
            node.ssh_key_path.clone()
        },
    };
    crate::ssh_client::exec_ssh_script(&target, script, nodedeck_domain::constants::ALPINE_LONG_TIMEOUT_MS).await
}

pub(crate) async fn exec_alpine_script_with_api(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    action: &str,
    extra_arg: Option<&str>,
    api_override: Option<&str>,
    timeout_ms: u64,
) -> Result<(String, u64), SshError> {
    if node.public_ip.trim().is_empty() || node.ssh_port == 0 {
        return Err(SshError::new(
            "NAT_SSH_UNCONFIGURED",
            "该节点尚未配置公网 SSH 映射端口（可在机器编辑中补充，或直接使用 Web 终端）",
            None,
        ));
    }

    let raw_key = if node.ssh_key_path.trim().is_empty() {
        fallback_key_path
    } else {
        node.ssh_key_path.as_str()
    };
    let user = if node.ssh_user.trim().is_empty() {
        DEFAULT_SSH_USER
    } else {
        node.ssh_user.trim()
    };
    validate_ssh_fields(node.public_ip.trim(), node.ssh_port, user, raw_key)?;
    let key_file = resolve_key_path(raw_key);
    if key_file.as_os_str().is_empty() || !key_file.exists() {
        return Err(SshError::new(
            "NO_SSH_KEY",
            format!("未找到 SSH 私钥文件: {}", key_file.display()),
            None,
        ));
    }

    let cfg_path = validate_alpine_cfg_path(&node.singbox_config_path)?;
    if let Some(arg) = extra_arg {
        validate_safe_extra(arg)?;
    }
    let safe_api = match api_override {
        Some(raw) => validate_safe_api_url(raw)?,
        None => None,
    };

    let extra_str = extra_arg.unwrap_or("");
    let remote_sh = match safe_api {
        Some(api) => format!("sh -s -- {action} '{cfg_path}' '{extra_str}' '{api}'"),
        None => match extra_arg {
            Some(arg) => format!("sh -s -- {action} '{cfg_path}' '{arg}'"),
            None => format!("sh -s -- {action} '{cfg_path}'"),
        },
    };
    let public_ip = node.public_ip.trim();

    match exec_alpine_script_once(&key_file, node.ssh_port, user, public_ip, &remote_sh, timeout_ms).await {
        Ok(res) => Ok(res),
        Err(err) if is_idempotent_alpine_action(action) && is_transient_alpine_ssh_err(&err) => {
            tokio::time::sleep(Duration::from_millis(250)).await;
            exec_alpine_script_once(&key_file, node.ssh_port, user, public_ip, &remote_sh, timeout_ms).await
        }
        Err(err) => Err(err),
    }
}

pub(crate) async fn exec_alpine_script(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    action: &str,
    extra_arg: Option<&str>,
) -> Result<(String, u64), SshError> {
    exec_alpine_script_with_api(
        node,
        fallback_key_path,
        action,
        extra_arg,
        None,
        ALPINE_SSH_TIMEOUT_MS,
    )
    .await
}

/// 采集 Alpine NAT 实时系统指标与 sing-box 进程状态
pub async fn fetch_alpine_overview(
    node: &NatNodeConfig,
    fallback_key_path: &str,
) -> Result<Value, SshError> {
    let (stdout, elapsed_ms) = exec_alpine_script(node, fallback_key_path, "overview", None).await?;
    let mut kv = HashMap::new();
    for line in stdout.lines() {
        if let Some((k, v)) = line.split_once('=') {
            kv.insert(k.trim().to_string(), v.trim().to_string());
        }
    }

    let parse_u64 = |k: &str| kv.get(k).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let parse_f64 = |k: &str| kv.get(k).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);

    let mem_total = parse_u64("MEM_TOTAL");
    let mem_used = parse_u64("MEM_USED");
    let mem_pct = if mem_total > 0 {
        (mem_used as f64 * 100.0 / mem_total as f64 * 10.0).round() / 10.0
    } else {
        0.0
    };
    let disk_total = parse_u64("DISK_TOTAL");
    let disk_used = parse_u64("DISK_USED");
    let disk_free = parse_u64("DISK_FREE");
    let disk_pct = if disk_total > 0 {
        (disk_used as f64 * 100.0 / disk_total as f64 * 10.0).round() / 10.0
    } else {
        0.0
    };

    Ok(json!({
        "ok": true,
        "sshLatencyMs": elapsed_ms,
        "os": kv.get("OS").cloned().unwrap_or_else(|| "Alpine Linux".to_string()),
        "kernel": kv.get("KERNEL").cloned().unwrap_or_default(),
        "uptimeSec": parse_u64("UPTIME"),
        "load": kv.get("LOAD").cloned().unwrap_or_else(|| "0 0 0".to_string()),
        "cpuPercent": kv.get("CPU_PCT").and_then(|value| value.parse::<f64>().ok()),
        "iface": kv.get("IFACE").cloned().unwrap_or_default(),
        "monotonicSec": parse_f64("MONOTONIC_SEC"),
        "serverTimeSec": parse_u64("SERVER_TIME_SEC"),
        "agentEpoch": kv.get("AGENT_EPOCH").cloned(),
        "cpuSource": kv.get("CPU_SOURCE").cloned(),
        "rpcMs": elapsed_ms,
        "light": true,
        "storageHealth": kv.get("STORAGE_HEALTH").and_then(|value| serde_json::from_str::<Value>(value).ok()),
        "memory": { "total": mem_total, "used": mem_used, "percent": mem_pct },
        "disk": { "total": disk_total, "used": disk_used, "free": disk_free, "percent": disk_pct },
        "network": {
            "iface": kv.get("IFACE").cloned().unwrap_or_default(),
            "monotonicSec": parse_f64("MONOTONIC_SEC"),
            "serverTimeSec": parse_u64("SERVER_TIME_SEC"),
            "agentEpoch": kv.get("AGENT_EPOCH").cloned(),
            "rxBytes": parse_u64("RX_BYTES"),
            "txBytes": parse_u64("TX_BYTES")
        },
        "singbox": {
            "active": kv.get("SB_ACTIVE").map(|s| s == "true").unwrap_or(false),
            "pid": kv.get("SB_PID").cloned().unwrap_or_default(),
            "memoryBytes": parse_u64("SB_RSS"),
            "version": kv.get("SB_VER").cloned().unwrap_or_default(),
            "configExists": kv.get("CFG_EXISTS").map(|s| s == "true").unwrap_or(false),
            "configPath": kv.get("CFG_PATH").cloned().unwrap_or_default()
        }
    }))
}

/// 恢复 Alpine NAT 历史配置备份
pub async fn restore_alpine_backup(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    backup: &str,
) -> Result<Value, SshError> {
    let trimmed = backup.trim();
    let re = NAT_BACKUP_RE
        .get_or_init(|| Regex::new(NAT_BACKUP_NAME_PATTERN).expect("valid backup regex"));
    if !re.is_match(trimmed) {
        return Err(SshError::new("VALIDATION_ERROR", "非法备份文件名", None));
    }
    let (out, _) =
        exec_alpine_script(node, fallback_key_path, "restore_backup", Some(trimmed)).await?;
    Ok(json!({ "ok": true, "message": out }))
}

/// 读取 Alpine NAT 的 sing-box 运行日志（/var/log/sing-box.log）
pub async fn fetch_alpine_logs(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    lines: u64,
) -> Result<Value, SshError> {
    let clamped = lines.clamp(20, 400).to_string();
    let (out, _) = exec_alpine_script(node, fallback_key_path, "logs", Some(&clamped)).await?;
    Ok(json!({ "ok": true, "logs": out }))
}

/// 在 Alpine NAT 执行只读诊断或重启（check / restart / ports）
pub async fn run_alpine_service_action(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    action: &str,
) -> Result<Value, SshError> {
    if !matches!(action, "check" | "restart" | "ports") {
        return Err(SshError::new("VALIDATION_ERROR", "不支持的 Alpine NAT 运维动作", None));
    }
    let (out, _) = exec_alpine_script(node, fallback_key_path, action, None).await?;
    Ok(json!({ "ok": true, "output": out }))
}

fn engine_supported_protocols(engine_type: &str) -> &'static [&'static str] {
    match engine_type {
        "s-ui" => &[
            "vless",
            "vmess",
            "trojan",
            "shadowsocks",
            "hysteria2",
            "tuic",
            "anytls",
            "socks",
            "http",
            "mixed",
        ],
        "3x-ui" => &["vless", "vmess", "trojan", "shadowsocks", "socks", "http", "wireguard"],
        "xray-raw" => &["vless", "vmess", "trojan", "shadowsocks", "socks", "http", "wireguard"],
        "sb-script" | "sing-box" => &[
            "vless",
            "vmess",
            "trojan",
            "shadowsocks",
            "hysteria2",
            "tuic",
            "anytls",
            "socks",
            "http",
            "mixed",
        ],
        _ => &["vless", "shadowsocks", "socks", "http", "mixed"],
    }
}

fn parse_probe_capabilities_output(
    stdout: &str,
    elapsed_ms: u64,
    engine_hint: &str,
    has_panel_url: bool,
) -> Value {
    let mut kv = HashMap::new();
    for line in stdout.lines() {
        if let Some((k, v)) = line.split_once('=') {
            kv.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let get = |k: &str| kv.get(k).cloned().unwrap_or_default();
    let is_true = |k: &str| kv.get(k).map(|s| s == "true").unwrap_or(false);

    let sb_bin = get("SB_BIN");
    let sb_ver = get("SB_VER");
    let sb_script = is_true("SB_SCRIPT");
    let sui_installed = is_true("SUI_INSTALLED");
    let sui_ver = get("SUI_VER");
    let xui_installed = is_true("XUI_INSTALLED");
    let xui_ver = get("XUI_VER");
    let xray_bin = get("XRAY_BIN");
    let xray_ver = get("XRAY_VER");

    let mut detected_engines: Vec<Value> = Vec::new();
    if sui_installed {
        detected_engines.push(json!({ "id": "s-ui", "version": sui_ver }));
    }
    if xui_installed {
        detected_engines.push(json!({ "id": "3x-ui", "version": xui_ver }));
    }
    if sb_script {
        detected_engines.push(json!({ "id": "sb-script", "version": sb_ver }));
    }
    if !sb_bin.is_empty() {
        detected_engines.push(json!({ "id": "sing-box", "version": sb_ver }));
    }
    if !xray_bin.is_empty() {
        detected_engines.push(json!({ "id": "xray-raw", "version": xray_ver }));
    }

    let hint = engine_hint.trim();
    let engine_type = if !hint.is_empty() && hint != "auto" {
        hint
    } else if sui_installed {
        "s-ui"
    } else if xui_installed {
        "3x-ui"
    } else if sb_script {
        "sb-script"
    } else if !sb_bin.is_empty() {
        "sing-box"
    } else if !xray_bin.is_empty() {
        "xray-raw"
    } else {
        "unknown"
    };

    let (engine_label, engine_version, write_mode) = match engine_type {
        "s-ui" => (
            "s-ui 面板 (sing-box)",
            if !sui_ver.is_empty() { sui_ver } else { sb_ver.clone() },
            if has_panel_url { "panel-api" } else { "read-only-panel" },
        ),
        "3x-ui" => (
            "3x-ui 面板 (Xray)",
            if !xui_ver.is_empty() { xui_ver } else { xray_ver.clone() },
            if has_panel_url { "panel-api" } else { "read-only-panel" },
        ),
        "sb-script" => ("233boy sb 脚本 (sing-box)", sb_ver.clone(), "direct-json"),
        "sing-box" => ("sing-box 原生核心", sb_ver.clone(), "direct-json"),
        "xray-raw" => ("Xray-core 原生", xray_ver.clone(), "read-only-panel"),
        _ => ("未识别代理引擎", String::new(), "read-only"),
    };

    let now_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    json!({
        "ok": true,
        "sshLatencyMs": elapsed_ms,
        "os": if get("OS_NAME").is_empty() { "Linux".to_string() } else { get("OS_NAME") },
        "osId": get("OS_ID"),
        "osVersion": get("OS_VER"),
        "kernel": get("KERNEL"),
        "arch": get("ARCH"),
        "initSystem": if get("INIT_SYS").is_empty() { "unknown".to_string() } else { get("INIT_SYS") },
        "firewall": if get("FIREWALL").is_empty() { "none".to_string() } else { get("FIREWALL") },
        "engineType": engine_type,
        "engineLabel": engine_label,
        "engineVersion": engine_version,
        "writeMode": write_mode,
        "detectedEngines": detected_engines,
        "supportedProtocols": engine_supported_protocols(engine_type),
        "configPath": get("CFG_PATH"),
        "hostExitApiReachable": is_true("HOST_API_OK"),
        "probedAt": now_ts
    })
}

/// 探测任意 NAT / 扩展 VPS 的操作系统、Init 服务、防火墙与已安装代理核心/面板能力
pub async fn probe_node_capabilities_ssh(
    node: &NatNodeConfig,
    fallback_key_path: &str,
) -> Result<Value, SshError> {
    let skip_host_api = node.node_role == "vps" || node.exit_adapter.adapter_type == "none";
    let api_opt = if skip_host_api {
        Some(SKIP_HOST_EXIT_API_SENTINEL)
    } else if node.exit_adapter.api_base_url.trim().is_empty() {
        None
    } else {
        Some(node.exit_adapter.api_base_url.as_str())
    };
    let (stdout, elapsed_ms) = exec_alpine_script_with_api(
        node,
        fallback_key_path,
        "probe_capabilities",
        None,
        api_opt,
        ALPINE_SSH_TIMEOUT_MS,
    )
    .await?;
    Ok(parse_probe_capabilities_output(
        &stdout,
        elapsed_ms,
        &node.engine_profile.engine_hint,
        !node.engine_profile.panel_url.trim().is_empty(),
    ))
}

/// 探测主 VPS 的操作系统、Init 服务、防火墙与已安装代理核心/面板能力（零 Python 依赖）
pub async fn probe_vps_capabilities_ssh(cfg: &AppConfig) -> Result<Value, SshError> {
    if cfg.host.trim().is_empty() {
        return Err(SshError::new("NO_HOST", "主 VPS 尚未配置公网 IP", None));
    }
    let key_file = resolve_key_path(&cfg.key_path);
    if key_file.as_os_str().is_empty() || !key_file.exists() {
        return Err(SshError::new(
            "NO_SSH_KEY",
            format!("未找到 SSH 私钥文件: {}", key_file.display()),
            None,
        ));
    }
    let cfg_path = if cfg.engine_profile.config_path.trim().is_empty() {
        "/etc/sing-box/config.json"
    } else {
        cfg.engine_profile.config_path.trim()
    };
    let safe_cfg = validate_alpine_cfg_path(cfg_path)?;
    let user = if cfg.user.trim().is_empty() {
        "root"
    } else {
        cfg.user.trim()
    };
    let remote_sh = format!(
        "sh -s -- probe_capabilities '{safe_cfg}' '' '{SKIP_HOST_EXIT_API_SENTINEL}'"
    );
    let (stdout, elapsed_ms) = exec_alpine_script_once(
        &key_file,
        cfg.ssh_port,
        user,
        cfg.host.trim(),
        &remote_sh,
        ALPINE_SSH_TIMEOUT_MS,
    )
    .await?;
    Ok(parse_probe_capabilities_output(
        &stdout,
        elapsed_ms,
        &cfg.engine_profile.engine_hint,
        !cfg.engine_profile.panel_url.trim().is_empty(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};

    #[test]
    fn ssh_failure_never_echoes_partial_configuration() {
        let failed = |stderr: &[u8]| {
            checked_agent_output(Output {
                status: ExitStatus::from_raw(256),
                stdout: br#"{"password":"hidden-fixture"}"#.to_vec(),
                stderr: stderr.to_vec(),
            })
            .unwrap_err()
        };
        let error = failed(b"  ");
        assert_eq!(error.code, "ALPINE_SSH_ERR");
        assert!(error.error.contains("非零状态"));
        assert!(!format!("{error:?}").contains("hidden-fixture"));
        let transient = failed(b"connection reset\n");
        assert_eq!(transient.error, "connection reset");
        assert!(is_transient_alpine_ssh_err(&transient));
        let ok = checked_agent_output(Output {
            status: ExitStatus::default(),
            stdout: b"ok\n".to_vec(),
            stderr: Vec::new(),
        });
        assert_eq!(ok.unwrap(), "ok");
    }
}
