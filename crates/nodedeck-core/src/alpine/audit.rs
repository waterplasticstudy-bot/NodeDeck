//! Alpine NAT 127.0.0.1 零公网暴露实时连接统计与防外泄/定位域审计（单次 SSH 合并提速）

use super::config::{apply_alpine_json, extract_users_detail, parse_singbox_config, read_for_update};
use super::ssh::exec_alpine_script;
use nodedeck_domain::model::NatNodeConfig;
use nodedeck_domain::constants::{
    AUDIT_GLOBAL_SENTINEL, DEFAULT_NAT_CLASH_API_PORT, REMOTE_HISTORY_ALLOWED_RETENTION_DAYS,
    REMOTE_HISTORY_DEFAULT_RETENTION_DAYS, REMOTE_HISTORY_MAX_BYTES, REMOTE_LEDGER_SCHEMA_VERSION,
    REMOTE_LEDGER_STALE_SEC, STORAGE_LOW_DISK_FREE_BYTES, STORAGE_LOW_DISK_USED_PCT,
    STORAGE_NEAR_LIMIT_PCT, UNATTRIBUTED_MEMBER_LABEL,
};
use nodedeck_domain::audit_engine::is_suspicious_location_domain;
use crate::ssh_client::SshError;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Default)]
struct UserAuditAcc {
    active_conns: u64,
    upload: u64,
    download: u64,
    source_ips: BTreeSet<String>,
    suspicious_hosts: BTreeSet<String>,
}

pub async fn configure_alpine_audit(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    enable: bool,
) -> Result<Value, SshError> {
    let (mut sc, digest) = read_for_update(node, fallback_key_path).await?;

    set_audit_enabled(&mut sc, enable)?;
    apply_alpine_json(node, fallback_key_path, &sc, &digest).await?;
    let msg = if enable {
        format!(
            "已为 {} 开启本机统计（仅监听 127.0.0.1:{DEFAULT_NAT_CLASH_API_PORT}，公网零暴露）",
            node.name
        )
    } else {
        format!("已关闭 {} 本机统计接口", node.name)
    };
    Ok(json!({ "ok": true, "message": msg }))
}

/// 审计归属从连接元数据与既有规则读取，开关只管理本地 Clash API。
fn set_audit_enabled(sc: &mut Value, enable: bool) -> Result<(), SshError> {
    let root = sc
        .as_object_mut()
        .ok_or_else(|| SshError::new("JSON_ERR", "sing-box 配置根节点异常", None))?;
    if enable {
        let exp = root
            .entry("experimental")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| SshError::new("JSON_ERR", "experimental 字段异常", None))?;
        let ca = exp
            .entry("clash_api")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| SshError::new("JSON_ERR", "clash_api 字段异常", None))?;
        let addr = format!("127.0.0.1:{DEFAULT_NAT_CLASH_API_PORT}");
        ca.insert("external_controller".to_string(), json!(addr));
        if ca.get("secret").and_then(Value::as_str).unwrap_or("").is_empty() {
            ca.insert("secret".to_string(), json!(Uuid::new_v4().simple().to_string()));
        }
    } else if let Some(exp) = root.get_mut("experimental").and_then(Value::as_object_mut) {
        if exp.remove("clash_api").is_some() && exp.is_empty() {
            root.remove("experimental");
        }
    }
    Ok(())
}

/// 单次 SSH 读取 NAT 配置、实时连接与持久化流量账本，并补齐疑似定位域名标注（与主 VPS 审计能力齐平）
pub async fn fetch_alpine_audit(
    node: &NatNodeConfig,
    fallback_key_path: &str,
) -> Result<Value, SshError> {
    let (bundle, _) = exec_alpine_script(node, fallback_key_path, "audit_bundle", None).await?;
    let (before_ledger, raw_ledger_part) = bundle
        .split_once("\n===NODEDECK_LEDGER===")
        .unwrap_or((bundle.as_str(), ""));
    let (raw_cfg, raw_conn) = before_ledger
        .split_once("\n===NODEDECK_AUDIT===")
        .map(|(a, b)| (a.trim(), b.trim()))
        .unwrap_or((before_ledger.trim(), ""));

    let (ledger_meta_str, ledger_tail_str) = raw_ledger_part
        .split_once("\n===NODEDECK_LEDGER_JSON===")
        .map(|(a, b)| (a.trim(), b.trim()))
        .unwrap_or((raw_ledger_part.trim(), ""));
    let (ledger_json_str, storage_meta_str) = ledger_tail_str
        .split_once("\n===NODEDECK_STORAGE===")
        .map(|(a, b)| (a.trim(), b.trim()))
        .unwrap_or((ledger_tail_str, ""));
    let mut ledger_installed = false;
    let mut ledger_active = false;
    for line in ledger_meta_str.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "INSTALLED" => ledger_installed = v.trim() == "true",
                "ACTIVE" => ledger_active = v.trim() == "true",
                _ => {}
            }
        }
    }
    let mut storage_kv: HashMap<&str, &str> = HashMap::new();
    for line in storage_meta_str.lines() {
        if let Some((k, v)) = line.split_once('=') {
            storage_kv.insert(k.trim(), v.trim());
        }
    }
    let parse_u64 = |k: &str| storage_kv.get(k).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let ledger_parsed: Value = serde_json::from_str(ledger_json_str).unwrap_or_else(|_| json!({}));
    let ledger_updated_at = ledger_parsed.get("updatedAt").and_then(Value::as_u64).unwrap_or(0);
    let ledger_version = ledger_parsed
        .get("version")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(parse_u64("SCHEMA_VER"));
    let ledger_obj = json!({
        "version": ledger_version,
        "installed": ledger_installed,
        "active": ledger_active,
        "day": ledger_parsed.get("day").and_then(Value::as_str).unwrap_or(""),
        "month": ledger_parsed.get("month").and_then(Value::as_str).unwrap_or(""),
        "updatedAt": ledger_updated_at,
        "users": ledger_parsed.get("users").cloned().unwrap_or_else(|| json!({}))
    });
    let now_sec = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stale_sec = if ledger_updated_at > 0 {
        now_sec.saturating_sub(ledger_updated_at)
    } else {
        0
    };
    let ledger_bytes = parse_u64("LEDGER_BYTES");
    let metrics_bytes = parse_u64("METRICS_BYTES");
    let used_bytes = ledger_bytes.saturating_add(metrics_bytes);
    let disk_total = parse_u64("DISK_TOTAL");
    let disk_used = parse_u64("DISK_USED");
    let disk_free = parse_u64("DISK_FREE");
    let disk_pct = if disk_total > 0 {
        ((disk_used as f64 * 100.0 / disk_total as f64) * 10.0).round() / 10.0
    } else {
        0.0
    };
    let low_disk_guard = parse_u64("LOW_DISK_GUARD") > 0
        || (disk_total > 0
            && (disk_free < STORAGE_LOW_DISK_FREE_BYTES || disk_pct >= STORAGE_LOW_DISK_USED_PCT));
    let near_limit = used_bytes.saturating_mul(100)
        >= REMOTE_HISTORY_MAX_BYTES.saturating_mul(STORAGE_NEAR_LIMIT_PCT);
    let retention_days = {
        let rd = parse_u64("RETENTION_DAYS") as u32;
        if REMOTE_HISTORY_ALLOWED_RETENTION_DAYS.contains(&rd) {
            rd
        } else {
            REMOTE_HISTORY_DEFAULT_RETENTION_DAYS
        }
    };
    let mut problems: Vec<Value> = Vec::new();
    if !ledger_installed || !ledger_active {
        problems.push(json!({
            "code": "inactive",
            "severity": "warn",
            "message": "远端持久化采集守护未运行"
        }));
    }
    if ledger_installed && (ledger_version as u32) < REMOTE_LEDGER_SCHEMA_VERSION {
        problems.push(json!({
            "code": "legacy_v1",
            "severity": "warn",
            "message": "当前为旧版 v1 守护，建议一键升级 v2"
        }));
    }
    if low_disk_guard {
        problems.push(json!({
            "code": "low_disk_guard",
            "severity": "danger",
            "message": format!("磁盘空间偏紧（已用 {disk_pct}%），已触发低盘自动裁剪")
        }));
    }
    if ledger_active && ledger_updated_at > 0 && stale_sec > REMOTE_LEDGER_STALE_SEC {
        problems.push(json!({
            "code": "stale",
            "severity": "danger",
            "message": format!("守护进程已 {stale_sec} 秒未写入，建议重启采集守护")
        }));
    }
    if near_limit {
        problems.push(json!({
            "code": "near_limit",
            "severity": "warn",
            "message": "历史文件接近配额上限，将自动滚动清理"
        }));
    }
    let (guard_status, guard_message) = if !ledger_installed || !ledger_active {
        (
            "inactive",
            "远端持久化采集守护未运行，关闭软件后无法记录历史曲线与离线共用".to_string(),
        )
    } else if (ledger_version as u32) < REMOTE_LEDGER_SCHEMA_VERSION {
        (
            "legacy_v1",
            "当前为旧版 v1 账本，一键升级 v2 后可开启 24h 时序与离线防共用".to_string(),
        )
    } else if low_disk_guard {
        (
            "low_disk_guard",
            format!("节点磁盘空间偏紧（已用 {disk_pct}%），已触发低盘自动裁剪保护"),
        )
    } else if ledger_updated_at > 0 && stale_sec > REMOTE_LEDGER_STALE_SEC {
        (
            "stale",
            format!("守护进程已 {stale_sec} 秒未写入，建议重启或重新安装采集守护"),
        )
    } else if near_limit {
        (
            "near_limit",
            "历史文件接近配额上限，守护进程将按保留策略自动滚动清理".to_string(),
        )
    } else {
        ("ok", "节点硬盘时序与防共用守护运行正常".to_string())
    };
    let mut storage_health = json!({
        "schemaVersion": ledger_version,
        "ledgerInstalled": ledger_installed,
        "ledgerActive": ledger_active,
        "updatedAt": ledger_updated_at,
        "staleSec": stale_sec,
        "usedBytes": used_bytes,
        "metricsBytes": metrics_bytes,
        "ledgerBytes": ledger_bytes,
        "maxBytes": REMOTE_HISTORY_MAX_BYTES,
        "retentionDays": retention_days,
        "sampleCount": parse_u64("SAMPLE_COUNT"),
        "oldestTs": parse_u64("OLDEST_TS"),
        "newestTs": parse_u64("NEWEST_TS"),
        "diskFreeBytes": disk_free,
        "diskTotalBytes": disk_total,
        "diskUsedPct": disk_pct,
        "guardStatus": guard_status,
        "guardMessage": guard_message,
        "problems": problems,
        "lastPruneAt": parse_u64("LAST_PRUNE_AT")
    });
    if let Some(extra) = storage_kv
        .get("STORAGE_HEALTH")
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|value| value.as_object().cloned())
    {
        if let Some(health) = storage_health.as_object_mut() {
            health.extend(extra);
            if health.get("guard").and_then(Value::as_str) == Some("v3_healthy") {
                health.insert("problems".to_string(), json!([]));
            }
        }
    }

    let sc = parse_singbox_config(raw_cfg)?;

    let mut configured_users: Vec<String> = Vec::new();
    if let Some(inbs) = sc.get("inbounds").and_then(Value::as_array) {
        for inb in inbs {
            for u in extract_users_detail(inb) {
                let name = u["name"].as_str().unwrap_or("");
                if !name.is_empty() && !configured_users.iter().any(|x| x == name) {
                    configured_users.push(name.to_string());
                }
            }
        }
    }

    let controller = sc
        .get("experimental")
        .and_then(|e| e.get("clash_api"))
        .and_then(|c| c.get("external_controller"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    if controller.is_empty() {
        // 与 Python 探针保持同一顶层结构，避免 wire::AuditView 拆包失配
        return Ok(json!({
            "installed": true,
            "enabled": false,
            "controller": "",
            "configuredUsers": configured_users,
            "uploadTotal": 0,
            "downloadTotal": 0,
            "totalActiveConnections": 0,
            "truncated": false,
            "connections": [],
            "userSummary": {},
            "recentLogSummary": {},
            "ledger": ledger_obj,
            "storageHealth": storage_health
        }));
    }

    let data: Value = serde_json::from_str(raw_conn).unwrap_or_else(|_| json!({}));
    let unavailable = !matches!(data.get("connections"), Some(Value::Array(_) | Value::Null));

    let mut user_summary: HashMap<String, UserAuditAcc> = HashMap::new();
    for u in &configured_users {
        user_summary.insert(u.clone(), UserAuditAcc::default());
    }

    let mut norm_conns: Vec<Value> = Vec::new();
    if let Some(arr) = data.get("connections").and_then(Value::as_array) {
        for c in arr {
            let meta = c.get("metadata").cloned().unwrap_or(Value::Null);
            let rule_str = c.get("rule").and_then(Value::as_str).unwrap_or("");
            let rule_payload = c.get("rulePayload").and_then(Value::as_str).unwrap_or("");
            let mut uname = meta
                .get("user")
                .or_else(|| meta.get("inboundUser"))
                .or_else(|| meta.get("authUser"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if uname.is_empty()
                && !rule_payload.is_empty()
                && configured_users.iter().any(|x| x == rule_payload)
            {
                uname = rule_payload.to_string();
            }
            if uname.is_empty() {
                if let Some(pos) = rule_str.find("auth_user=") {
                    let rest = &rule_str[pos + 10..];
                    let cleaned = rest
                        .trim_start_matches('[')
                        .split([']', ',', ' '])
                        .next()
                        .unwrap_or("");
                    if !cleaned.is_empty() {
                        uname = cleaned.to_string();
                    }
                }
            }
            if uname.is_empty() {
                // 不再错误回落到首个配置成员，避免污染首个成员的统计与防共用评分
                uname = UNATTRIBUTED_MEMBER_LABEL.to_string();
            }

            let inbound_tag = meta
                .get("inboundTag")
                .or_else(|| meta.get("inbound"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let src_ip = meta
                .get("sourceIP")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let host = meta
                .get("host")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| meta.get("destinationIP").and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            let port = meta
                .get("destinationPort")
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                })
                .unwrap_or_default();
            let up = c.get("upload").and_then(Value::as_u64).unwrap_or(0);
            let down = c.get("download").and_then(Value::as_u64).unwrap_or(0);
            let suspicious = is_suspicious_location_domain(&host);

            let entry = user_summary.entry(uname.clone()).or_default();
            entry.active_conns += 1;
            entry.upload = entry.upload.saturating_add(up);
            entry.download = entry.download.saturating_add(down);
            if !src_ip.is_empty() {
                entry.source_ips.insert(src_ip.clone());
            }
            if suspicious {
                entry.suspicious_hosts.insert(host.clone());
            }

            norm_conns.push(json!({
                "id": c.get("id").and_then(Value::as_str).unwrap_or(""),
                "user": uname,
                "inboundTag": inbound_tag,
                "start": c.get("start").and_then(Value::as_str).unwrap_or(""),
                "sourceIP": src_ip,
                "destIP": meta.get("destinationIP").and_then(Value::as_str).unwrap_or(""),
                "host": host,
                "port": port,
                "network": meta.get("network").and_then(Value::as_str).unwrap_or(""),
                "upload": up,
                "download": down,
                "suspicious": suspicious
            }));
        }
    }

    let total_active = norm_conns.len();
    let truncated = total_active > 150;
    norm_conns.sort_by(|a, b| {
        let ta = a["upload"].as_u64().unwrap_or(0) + a["download"].as_u64().unwrap_or(0);
        let tb = b["upload"].as_u64().unwrap_or(0) + b["download"].as_u64().unwrap_or(0);
        tb.cmp(&ta)
    });
    norm_conns.truncate(150);

    let mut summary_obj = serde_json::Map::new();
    for (u, acc) in user_summary {
        summary_obj.insert(
            u,
            json!({
                "activeConnections": acc.active_conns,
                "upload": acc.upload,
                "download": acc.download,
                "sourceIPs": acc.source_ips.into_iter().collect::<Vec<_>>(),
                "suspiciousHosts": acc.suspicious_hosts.into_iter().collect::<Vec<_>>()
            }),
        );
    }

    Ok(json!({
        "installed": true,
        "enabled": true,
        "apiError": unavailable.then_some("无法读取节点连接列表"),
        "controller": controller,
        "logLevel": "warn",
        "configuredUsers": configured_users,
        "uploadTotal": data.get("uploadTotal").and_then(Value::as_u64).unwrap_or(0),
        "downloadTotal": data.get("downloadTotal").and_then(Value::as_u64).unwrap_or(0),
        "totalActiveConnections": total_active,
        "truncated": truncated,
        "connections": norm_conns,
        "userSummary": Value::Object(summary_obj),
        "recentLogSummary": {},
        "ledger": ledger_obj,
        "storageHealth": storage_health
    }))
}

/// 读取 Alpine / 无 Python 节点磁盘持久化的历史资源曲线
pub async fn fetch_alpine_metrics_history(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    hours: u32,
) -> Result<Vec<Value>, SshError> {
    let clamped = hours.clamp(1, 168).to_string();
    let (stdout, _) =
        exec_alpine_script(node, fallback_key_path, "metrics_history", Some(&clamped)).await?;
    let mut samples = Vec::new();
    for line in stdout.lines() {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        let Ok(rec) = serde_json::from_str::<Value>(s) else {
            continue;
        };
        let Some(ts) = rec.get("t").and_then(Value::as_u64) else {
            continue;
        };
        let mut obj = serde_json::Map::new();
        obj.insert("time".into(), json!(ts * 1000));
        if let Some(c) = rec.get("c").and_then(Value::as_f64) {
            obj.insert("cpu".into(), json!(c));
        }
        if let Some(m) = rec.get("m").and_then(Value::as_f64) {
            obj.insert("mem".into(), json!(m));
        }
        if let Some(d) = rec.get("d").and_then(Value::as_f64) {
            obj.insert("disk".into(), json!(d));
        }
        if let Some(rx) = rec.get("rx").and_then(Value::as_u64) {
            obj.insert("rx".into(), json!(rx));
        }
        if let Some(tx) = rec.get("tx").and_then(Value::as_u64) {
            obj.insert("tx".into(), json!(tx));
        }
        samples.push(Value::Object(obj));
    }
    Ok(samples)
}

/// 读取 Alpine NAT 的 clash_api 地址与密钥（仅供本机加密 SSH 隧道使用，不暴露前端）
pub async fn fetch_alpine_clash_info(
    node: &NatNodeConfig,
    fallback_key_path: &str,
) -> Result<(String, String), SshError> {
    let (out, _) = exec_alpine_script(node, fallback_key_path, "clash_info", None).await?;
    let mut addr = String::new();
    let mut secret = String::new();
    for line in out.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "ADDR" => addr = v.trim().to_string(),
                "SECRET" => secret = v.trim().to_string(),
                _ => {}
            }
        }
    }
    Ok((addr, secret))
}

/// 安装、停用、清理或调整策略的 Alpine NAT 超轻 OpenRC/systemd 持久化流量与时序守护
pub async fn manage_alpine_ledger(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    action: &str,
    username: Option<&str>,
    scope: Option<&str>,
    retention_days: Option<u32>,
) -> Result<Value, SshError> {
    if matches!(action, "prune_metrics" | "prune_probes" | "purge_history" | "clear_ip_history" | "set_policy") {
        let command = match action {
            "prune_metrics" => "ledger_prune_metrics",
            "prune_probes" => "ledger_prune_probes",
            "purge_history" => "ledger_purge_history",
            "clear_ip_history" => "ledger_clear_ip",
            _ => "ledger_set_policy",
        };
        let days = retention_days.unwrap_or(REMOTE_HISTORY_DEFAULT_RETENTION_DAYS);
        if action == "set_policy" && !REMOTE_HISTORY_ALLOWED_RETENTION_DAYS.contains(&days) {
            return Err(SshError::new("VALIDATION_ERROR", "保留天数仅支持 1/3/7/14/30 天", None));
        }
        let argument = (action == "set_policy").then(|| days.to_string());
        let (out, _) = exec_alpine_script(node, fallback_key_path, command, argument.as_deref()).await?;
        return serde_json::from_str(out.trim()).map_err(|error| {
            SshError::new("RESPONSE_FORMAT", format!("解析 Alpine 历史维护结果失败: {error}"), None)
        });
    }
    match action {
        "install" => {
            let (out, _) = exec_alpine_script(node, fallback_key_path, "ledger_install", None).await?;
            Ok(json!({
                "ok": true,
                "message": if out.is_empty() { format!("已为 {} 开启 v2 持久化监控与防共用守护（<2 MB 内存）", node.name) } else { out }
            }))
        }
        "disable" => {
            let (out, _) = exec_alpine_script(node, fallback_key_path, "ledger_disable", None).await?;
            Ok(json!({
                "ok": true,
                "message": if out.is_empty() { format!("已停用 {} 持久化守护（历史数据保留）", node.name) } else { out }
            }))
        }
        "restart" => {
            let (out, _) = exec_alpine_script(node, fallback_key_path, "ledger_restart", None).await?;
            Ok(json!({
                "ok": true,
                "message": if out.is_empty() { format!("已重启 {} 的持久化采集守护", node.name) } else { out }
            }))
        }
        "reset_member_month" => {
            let uname = username.unwrap_or("").trim();
            if uname.is_empty() || uname == AUDIT_GLOBAL_SENTINEL || uname.contains('|') {
                return Err(SshError::new("VALIDATION_ERROR", "精确月度清零必须指定单个有效成员名", None));
            }
            let (out, _) =
                exec_alpine_script(node, fallback_key_path, "ledger_reset_month", Some(uname)).await?;
            Ok(json!({
                "ok": true,
                "message": if out.is_empty() { format!("已清零成员「{uname}」本月流量（今日与历史已保留）") } else { out }
            }))
        }
        "reset_user" => {
            let sc = match scope.unwrap_or("month") {
                "all" => "all",
                _ => "month",
            };
            let uname = username.unwrap_or("").trim();
            if uname.is_empty() || uname == AUDIT_GLOBAL_SENTINEL || uname.contains('|') {
                return Err(SshError::new("VALIDATION_ERROR", "清零必须指定单个有效成员名（禁止整机通配）", None));
            }
            let arg = format!("{sc}|{uname}");
            let (out, _) =
                exec_alpine_script(node, fallback_key_path, "ledger_reset", Some(&arg)).await?;
            Ok(json!({
                "ok": true,
                "message": if out.is_empty() { format!("已清零 {} 的账本计数", uname) } else { out }
            }))
        }
        _ => Err(SshError::new("VALIDATION_ERROR", "不支持的账本管理操作", None)),
    }
}

/// 单次 SSH 直接掐断 NAT 指定单条连接（严禁走整机通配哨兵）
pub async fn close_alpine_conn(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    conn_id: &str,
) -> Result<Value, SshError> {
    let cid = conn_id.trim();
    if cid.is_empty()
        || cid == AUDIT_GLOBAL_SENTINEL
        || cid.contains(['/', '\\', '?', '#', ' '])
    {
        return Err(SshError::new("VALIDATION_ERROR", "连接 ID 无效或不允许通配断开", None));
    }
    exec_alpine_script(node, fallback_key_path, "close_conn_auto", Some(cid)).await?;
    Ok(json!({ "ok": true }))
}

/// 单次 SSH 按完整实时连接精准断开指定成员全部活动连接（避免 150 条截断漏踢，绝不调用全机删除）
pub async fn close_alpine_member_conns(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    member: &str,
) -> Result<Value, SshError> {
    let target_member = member.trim();
    if target_member.is_empty()
        || target_member == AUDIT_GLOBAL_SENTINEL
        || target_member.contains(['|', '\n', '\r'])
    {
        return Err(SshError::new("VALIDATION_ERROR", "成员名无效，无法执行批量断开", None));
    }
    let (bundle, _) = exec_alpine_script(node, fallback_key_path, "audit_bundle", None).await?;
    let (before_ledger, _) = bundle
        .split_once("\n===NODEDECK_LEDGER===")
        .unwrap_or((bundle.as_str(), ""));
    let (_, raw_conn) = before_ledger
        .split_once("\n===NODEDECK_AUDIT===")
        .map(|(a, b)| (a.trim(), b.trim()))
        .unwrap_or((before_ledger.trim(), ""));
    let data: Value = serde_json::from_str(raw_conn).unwrap_or_else(|_| json!({}));
    let mut ids: Vec<String> = Vec::new();
    if let Some(arr) = data.get("connections").and_then(Value::as_array) {
        for c in arr {
            let meta = c.get("metadata").cloned().unwrap_or(Value::Null);
            let rule_str = c.get("rule").and_then(Value::as_str).unwrap_or("");
            let rule_payload = c.get("rulePayload").and_then(Value::as_str).unwrap_or("");
            let mut uname = meta
                .get("user")
                .or_else(|| meta.get("inboundUser"))
                .or_else(|| meta.get("authUser"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if uname.is_empty() && rule_payload == target_member {
                uname = rule_payload.to_string();
            }
            if uname.is_empty() {
                if let Some(pos) = rule_str.find("auth_user=") {
                    let cleaned = rule_str[pos + 10..]
                        .trim_start_matches('[')
                        .split([']', ',', ' '])
                        .next()
                        .unwrap_or("");
                    if !cleaned.is_empty() {
                        uname = cleaned.to_string();
                    }
                }
            }
            if uname != target_member {
                continue;
            }
            let cid = c.get("id").and_then(Value::as_str).unwrap_or("").trim();
            if !cid.is_empty()
                && cid != AUDIT_GLOBAL_SENTINEL
                && !cid.contains(['/', '\\', '?', '#', ' ', ',', '\n'])
            {
                ids.push(cid.to_string());
            }
        }
    }
    let matched = ids.len();
    if matched == 0 {
        return Ok(json!({
            "ok": true,
            "matched": 0,
            "closed": 0,
            "failed": 0,
            "message": format!("成员「{target_member}」当前无活动连接")
        }));
    }
    let joined = ids.join(",");
    let (out, _) =
        exec_alpine_script(node, fallback_key_path, "close_conn_batch", Some(&joined)).await?;
    let mut closed = 0u64;
    let mut failed = 0u64;
    for line in out.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "CLOSED" => closed = v.trim().parse().unwrap_or(0),
                "FAILED" => failed = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    Ok(json!({
        "ok": failed == 0,
        "matched": matched,
        "closed": closed,
        "failed": failed,
        "message": format!("已断开成员「{target_member}」{closed}/{matched} 条连接")
    }))
}

/// 读取 Alpine / 无 Python 节点 v3 遥测与探针能力快照
pub async fn fetch_alpine_telemetry_caps(
    node: &NatNodeConfig,
    fallback_key_path: &str,
) -> Result<Value, SshError> {
    let (stdout, _) = exec_alpine_script(node, fallback_key_path, "telemetry_caps", None).await?;
    serde_json::from_str::<Value>(stdout.trim())
        .map_err(|e| SshError::new("RESPONSE_FORMAT", format!("解析 Alpine 能力快照失败: {e}"), None))
}

/// 分页读取 Alpine / 无 Python 节点 v3 或兼容 v2 时序记录（绕过旧 360 点预抽样）
pub async fn fetch_alpine_telemetry_page(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    stream: &str,
    from_sec: u64,
    to_sec: u64,
    cursor: u64,
) -> Result<Value, SshError> {
    if !matches!(stream, "metrics" | "probe") {
        return Err(SshError::new("VALIDATION_ERROR", "不支持的时序流类型", None));
    }
    let lookback_sec = to_sec.saturating_sub(from_sec);
    let extra = format!("{stream}|{from_sec}|{to_sec}|{cursor}|{lookback_sec}");
    let (stdout, _) =
        exec_alpine_script(node, fallback_key_path, "telemetry_page", Some(&extra)).await?;
    serde_json::from_str::<Value>(stdout.trim())
        .map_err(|e| SshError::new("RESPONSE_FORMAT", format!("解析 Alpine 分页历史失败: {e}"), None))
}

/// 经 SSH stdin 原子安装/升级 Alpine v3 独立遥测守护（携带 SHA-256 摘要校验，零公网下载）
pub async fn deploy_alpine_telemetry_v3(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    script_b64: &str,
    expected_sha256: &str,
) -> Result<Value, SshError> {
    if script_b64.is_empty()
        || !script_b64.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        || expected_sha256.len() != 64
        || !expected_sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(SshError::new("VALIDATION_ERROR", "嵌入式脚本载荷或 SHA-256 摘要无效", None));
    }
    let installer = format!(
        r#"#!/bin/sh
set -eu
mkdir -p /usr/local/bin /var/lib/nodedeck/v3
chmod 700 /var/lib/nodedeck /var/lib/nodedeck/v3
TMP=/usr/local/bin/nodedeck-telemetry.sh.tmp.$$
cat <<'NODEDECK_B64_EOF' | base64 -d > "$TMP"
{script_b64}
NODEDECK_B64_EOF
if command -v sha256sum >/dev/null 2>&1; then
  GOT=$(sha256sum "$TMP" | awk '{{print $1}}')
  if [ "$GOT" != "{expected_sha256}" ]; then
    rm -f "$TMP"
    echo "ERROR: SHA-256 mismatch" >&2
    exit 1
  fi
fi
chmod 700 "$TMP"
mv -f "$TMP" /usr/local/bin/nodedeck-telemetry.sh
if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
  cat <<'UNIT_EOF' > /etc/systemd/system/nodedeck-telemetry.service
[Unit]
Description=NodeDeck v3 Independent Telemetry Daemon (POSIX)
After=network.target

[Service]
Type=simple
ExecStart=/bin/sh /usr/local/bin/nodedeck-telemetry.sh --daemon
Restart=always
RestartSec=5
Nice=10
MemoryMax=32M

[Install]
WantedBy=multi-user.target
UNIT_EOF
  systemctl daemon-reload
  systemctl enable --now nodedeck-telemetry >/dev/null 2>&1 || systemctl restart nodedeck-telemetry
  systemctl is-active --quiet nodedeck-telemetry
elif command -v rc-service >/dev/null 2>&1; then
  mkdir -p /etc/init.d
  cat <<'INIT_EOF' > /etc/init.d/nodedeck-telemetry
#!/sbin/openrc-run
description="NodeDeck v3 Independent Telemetry Daemon (POSIX)"
command="/bin/sh"
command_args="/usr/local/bin/nodedeck-telemetry.sh --daemon"
supervisor="supervise-daemon"
respawn_delay=5
respawn_max=0
pidfile="/run/nodedeck-telemetry.pid"

depend() {{
    need net
}}
INIT_EOF
  chmod 755 /etc/init.d/nodedeck-telemetry
  command -v rc-update >/dev/null 2>&1 && rc-update add nodedeck-telemetry default >/dev/null 2>&1 || true
  rc-service nodedeck-telemetry restart >/dev/null 2>&1 || rc-service nodedeck-telemetry start
else
  echo "ERROR: 未检测到 systemd 或 OpenRC 服务管理器" >&2
  exit 1
fi
/usr/local/bin/nodedeck-telemetry.sh --caps
"#
    );
    let out = crate::alpine::ssh::exec_alpine_stdin_script(node, fallback_key_path, &installer).await?;
    let caps = serde_json::from_str::<Value>(out.trim()).unwrap_or_else(|_| json!({ "schema": 3 }));
    Ok(json!({ "ok": true, "runningVersion": 3, "caps": caps }))
}

/// 经 SSH stdin 原子下发已验证的 Alpine 探针受限目标投影表（仅允许已验证字符）
pub async fn apply_alpine_probe_targets(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    tsv_projection: &str,
) -> Result<Value, SshError> {
    if tsv_projection.contains('\'') || tsv_projection.len() > 4096 {
        return Err(SshError::new("VALIDATION_ERROR", "探针投影载荷无效", None));
    }
    let script = format!(
        r#"#!/bin/sh
set -eu
mkdir -p /var/lib/nodedeck/v3
chmod 700 /var/lib/nodedeck /var/lib/nodedeck/v3
TMP=/var/lib/nodedeck/v3/targets.tsv.tmp.$$
cat <<'NODEDECK_TSV_EOF' > "$TMP"
{tsv_projection}
NODEDECK_TSV_EOF
chmod 600 "$TMP"
mv -f "$TMP" /var/lib/nodedeck/v3/targets.tsv
echo ok
"#
    );
    crate::alpine::ssh::exec_alpine_stdin_script(node, fallback_key_path, &script).await?;
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_audit_leaves_manual_routes_and_unknown_extensions_intact() {
        let mut sc = json!({
            "inbounds":[{"users":[{"name":"member"}]}],
            "outbounds":[{"tag":"egress","type":"socks"}],
            "route":{"final":"egress","rules":[
                {"auth_user":["manual"],"outbound":"direct"},
                {"outbound":"egress","auth_user":["member"],"custom":{"rules":[42]}}
            ]},
            "experimental":{"future_setting":{"enabled":true}}
        });
        let original = sc.clone();
        set_audit_enabled(&mut sc, true).unwrap();
        assert_eq!(sc["route"], original["route"]);
        let api = sc["experimental"]["clash_api"].clone();
        assert_eq!(api["external_controller"], format!("127.0.0.1:{DEFAULT_NAT_CLASH_API_PORT}"));
        assert!(!api["secret"].as_str().unwrap().is_empty());
        set_audit_enabled(&mut sc, true).unwrap();
        assert_eq!(sc["experimental"]["clash_api"], api);
        set_audit_enabled(&mut sc, false).unwrap();
        assert_eq!(sc, original);

        for mut sc in [json!({}), json!({"route":null}), json!({"route":{"rules":"future"}})] {
            let original = sc.clone();
            set_audit_enabled(&mut sc, true).unwrap();
            assert_eq!(sc.get("route"), original.get("route"));
            set_audit_enabled(&mut sc, false).unwrap();
            assert_eq!(sc, original);
        }
    }
}
