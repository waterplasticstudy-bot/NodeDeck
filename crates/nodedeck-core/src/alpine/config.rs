//! Alpine / 无 Python VPS 配置读取、十协议入站变更与事务回滚。

use super::ssh::{exec_alpine_script, exec_alpine_stdin_script};
use nodedeck_domain::model::NatNodeConfig;
use nodedeck_domain::constants::{
    ACME_DATA_DIR, CERT_DIR, CERT_PATH_PATTERN, DEFAULT_SNI, DEFAULT_VLESS_FLOW, DEFAULT_WS_PATH,
    EMAIL_PATTERN, INBOUND_TAG_PATTERN, MIN_HIGH_LISTEN_PORT, NODE_USERNAME_PATTERN,
    SS2022_DEFAULT_METHOD, STANDARD_TLS_PORT, SUPPORTED_INBOUND_PROTOS, TLS_INBOUND_PROTOS,
};
use crate::ssh_client::SshError;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

static INBOUND_TAG_RE: OnceLock<Regex> = OnceLock::new();
static NODE_USER_RE: OnceLock<Regex> = OnceLock::new();
static NODE_MUTATE_LOCKS: OnceLock<StdMutex<HashMap<String, Arc<AsyncMutex<()>>>>> =
    OnceLock::new();

fn node_mutate_lock(node_id: &str) -> Arc<AsyncMutex<()>> {
    let map = NODE_MUTATE_LOCKS.get_or_init(|| StdMutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(node_id.to_string())
        .or_insert_with(|| Arc::new(AsyncMutex::new(())))
        .clone()
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboundMutateInput {
    pub op: String,
    pub orig_tag: Option<String>,
    pub tag: Option<String>,
    pub proto: Option<String>,
    pub port: Option<u16>,
    pub sni: Option<String>,
    pub method: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub orig_name: Option<String>,
    #[serde(default)]
    pub skip_ufw: Option<bool>,
    pub cert_mode: Option<String>,
    pub domain: Option<String>,
    pub email: Option<String>,
    pub provider: Option<String>,
    pub certificate_path: Option<String>,
    pub key_path: Option<String>,
    pub certificate_pem: Option<String>,
    pub key_pem: Option<String>,
    pub ws_path: Option<String>,
    pub ws_host: Option<String>,
    #[serde(default)]
    pub setup: bool,
    /// 远端已完成、本机回写失败时，仅用于恢复向导的公钥登记。
    #[serde(skip_serializing)]
    pub public_key: Option<String>,
}

fn validation_error(message: &str) -> SshError {
    SshError::new("VALIDATION_ERROR", message, None)
}

fn validate_cert_path(path: &str) -> Result<(), SshError> {
    if path.len() > 240
        || !Regex::new(CERT_PATH_PATTERN)
            .expect("certificate path regex")
            .is_match(path)
        || path.split('/').any(|part| part == ".." || part == ".")
    {
        return Err(validation_error("证书路径必须是无目录穿越的绝对路径"));
    }
    Ok(())
}

fn validate_pem(pem: &str, labels: &[&str]) -> Result<(), SshError> {
    if pem.len() > nodedeck_domain::constants::ORIGIN_PEM_MAX_BYTES
        || pem.contains('\r')
        || pem.contains('\0')
    {
        return Err(validation_error("PEM 须为 LF 换行且大小不超过 64 KiB"));
    }
    let lines: Vec<&str> = pem.trim().lines().collect();
    let label = labels.iter().find(|label| {
        lines.first().copied() == Some(format!("-----BEGIN {label}-----").as_str())
            && lines.last().copied() == Some(format!("-----END {label}-----").as_str())
    });
    if label.is_none() || lines.len() < 3 {
        return Err(validation_error("PEM 首尾边界不匹配"));
    }
    let body = lines[1..lines.len() - 1].join("");
    if body.is_empty() || B64.decode(body).is_err() {
        return Err(validation_error("PEM 正文必须为有效 Base64"));
    }
    Ok(())
}

/// 命令层与 POSIX 适配器共用的 TLS 输入校验，编辑未带证书参数时保留旧配置。
pub(crate) fn validate_inbound_tls(req: &InboundMutateInput) -> Result<(), SshError> {
    let is_tls = req
        .proto
        .as_deref()
        .is_some_and(|proto| TLS_INBOUND_PROTOS.contains(&proto));
    if req.op == "add" && is_tls && req.cert_mode.is_none() {
        return Err(validation_error("新建 TLS 入站必须选择证书模式"));
    }
    if req.cert_mode.is_some()
        && (!matches!(req.op.as_str(), "add" | "edit") || (req.proto.is_some() && !is_tls))
    {
        return Err(validation_error("仅 TLS 入站可设置证书"));
    }
    if req.proto.as_deref() == Some("vless") {
        if let Some(sni) = req.sni.as_deref().filter(|sni| !sni.is_empty()) {
            crate::dns_check::validate_domain(sni)?;
        }
    }
    if let Some(domain) = &req.domain {
        crate::dns_check::validate_domain(domain)?;
    }
    if let Some(host) = &req.ws_host {
        crate::dns_check::validate_domain(host)?;
    }
    if let Some(path) = &req.ws_path {
        if !path.starts_with('/') || path.len() > 1024 || path.chars().any(char::is_control) {
            return Err(validation_error(
                "WebSocket 路径必须以 / 开头且不含控制字符",
            ));
        }
    }
    if let Some(email) = &req.email {
        if !Regex::new(EMAIL_PATTERN)
            .expect("email regex")
            .is_match(email)
        {
            return Err(validation_error("ACME 邮箱格式无效"));
        }
    }
    if let Some(provider) = &req.provider {
        if !matches!(provider.as_str(), "letsencrypt" | "zerossl") {
            return Err(validation_error("ACME 提供商仅支持 letsencrypt 或 zerossl"));
        }
    }
    for path in [&req.certificate_path, &req.key_path].into_iter().flatten() {
        validate_cert_path(path)?;
    }
    if let Some(pem) = &req.certificate_pem {
        validate_pem(pem, &["CERTIFICATE"])?;
    }
    if let Some(pem) = &req.key_pem {
        validate_pem(pem, &["PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"])?;
    }
    let Some(mode) = req.cert_mode.as_deref() else {
        return Ok(());
    };
    if req.domain.as_deref().unwrap_or("").is_empty() {
        return Err(validation_error("TLS 模式需要域名"));
    }
    match mode {
        "acme_native" if req.email.as_deref().unwrap_or("").is_empty() => {
            Err(validation_error("ACME 模式需要邮箱"))
        }
        "acme_native" => Ok(()),
        "existing_files" if req.certificate_path.is_none() || req.key_path.is_none() => {
            Err(validation_error("请填写远端证书和私钥路径"))
        }
        "existing_files" => Ok(()),
        "origin_pem" if req.certificate_pem.is_none() || req.key_pem.is_none() => {
            Err(validation_error("请填写证书与私钥 PEM"))
        }
        "origin_pem" => Ok(()),
        _ => Err(validation_error("未知证书模式")),
    }
}

fn tls_config(req: &InboundMutateInput, existing: Option<&Value>) -> Result<Value, SshError> {
    validate_inbound_tls(req)?;
    let Some(mode) = req.cert_mode.as_deref() else {
        return existing
            .and_then(|value| value.get("tls"))
            .cloned()
            .ok_or_else(|| validation_error("新建 TLS 入站必须选择证书模式"));
    };
    let domain = req.domain.as_deref().unwrap_or("");
    let mut tls = json!({"enabled": true, "server_name": domain});
    match mode {
        "acme_native" => {
            tls["acme"] = json!({"domain": [domain], "data_directory": ACME_DATA_DIR,
            "email": req.email, "provider": req.provider.as_deref().unwrap_or("letsencrypt")})
        }
        "existing_files" => {
            tls["certificate_path"] = json!(req.certificate_path);
            tls["key_path"] = json!(req.key_path);
        }
        "origin_pem" => {
            tls["certificate_path"] = json!(format!("{CERT_DIR}/{domain}.crt"));
            tls["key_path"] = json!(format!("{CERT_DIR}/{domain}.key"));
        }
        _ => return Err(validation_error("未知证书模式")),
    }
    Ok(tls)
}

fn build_tls_inbound(
    proto: &str,
    tag: &str,
    port: u16,
    req: &InboundMutateInput,
    existing: Option<&Value>,
) -> Result<Value, SshError> {
    let mut result = existing
        .filter(|value| value["type"] == proto)
        .cloned()
        .unwrap_or_else(|| json!({}));
    result["type"] = json!(proto);
    result["tag"] = json!(tag);
    result["listen"] = existing
        .and_then(|value| value.get("listen"))
        .cloned()
        .unwrap_or_else(|| json!("::"));
    result["listen_port"] = json!(port);
    result["tls"] = tls_config(req, existing.filter(|value| value["type"] == proto))?;
    if result
        .get("users")
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty)
    {
        let name = req.username.as_deref().unwrap_or("user");
        let password = req
            .password
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(gen_hex_password);
        let user = match proto {
            "vmess" => {
                json!({"name": name, "uuid": req.password.as_deref().filter(|s| Uuid::parse_str(s).is_ok()).map(str::to_owned).unwrap_or_else(|| Uuid::new_v4().to_string())})
            }
            "tuic" => {
                json!({"name": name, "uuid": Uuid::new_v4().to_string(), "password": password})
            }
            _ => json!({"name": name, "password": password}),
        };
        result["users"] = json!([user]);
    }
    if let Some(user) = result["users"]
        .as_array_mut()
        .and_then(|users| users.first_mut())
    {
        if let Some(name) = req.username.as_deref().filter(|name| !name.is_empty()) {
            user["name"] = json!(name);
        }
        if let Some(password) = req
            .password
            .as_deref()
            .filter(|password| !password.is_empty())
        {
            if proto == "vmess" {
                Uuid::parse_str(password).map_err(|_| validation_error("VMess 密码必须为 UUID"))?;
                user["uuid"] = json!(password);
            } else {
                user["password"] = json!(password);
            }
        }
    }
    if proto == "vmess" {
        let path = req
            .ws_path
            .as_deref()
            .or_else(|| existing.and_then(|v| v["transport"]["path"].as_str()))
            .unwrap_or(DEFAULT_WS_PATH);
        if result["transport"]["type"] != "ws" {
            result["transport"] = json!({"type": "ws"});
        }
        result["transport"]["path"] = json!(path);
        if let Some(host) = &req.ws_host {
            result["transport"]["headers"]["Host"] = json!(host);
        }
    }
    if proto == "tuic" {
        result["congestion_control"] = json!("bbr");
        result["tls"]["alpn"] = json!(["h3"]);
    }
    Ok(result)
}

/// 与 Python 适配器保持同一份展示契约。未知扩展、嵌套对象和凭据均不进入预览。
fn preview_fields(source: &Value, keys: &[&str]) -> Value {
    let mut fields = serde_json::Map::new();
    for &key in keys {
        let Some(value) = source.get(key) else {
            continue;
        };
        let valid = match key {
            "ip_is_private" => value.is_boolean(),
            "listen_port" => value.is_u64(),
            "port" => value.is_u64() || value.as_array().is_some_and(|a| a.iter().all(Value::is_u64)),
            "auth_user" | "domain_suffix" | "network" | "protocol" => {
                value.is_string() || value.as_array().is_some_and(|a| a.iter().all(Value::is_string))
            }
            _ => value.is_string(),
        };
        if valid {
            fields.insert(key.to_string(), value.clone());
        }
    }
    Value::Object(fields)
}

fn config_preview(config: &Value) -> Value {
    let project_list = |source: &Value, keys: &[&str]| {
        Value::Array(
            source.as_array().into_iter().flatten()
                .filter(|item| item.is_object())
                .map(|item| preview_fields(item, keys))
                .collect(),
        )
    };
    let mut route = preview_fields(&config["route"], &["final"]);
    route["rules"] = project_list(
        &config["route"]["rules"],
        &[
            "action", "outbound", "protocol", "network", "port", "domain_suffix",
            "ip_is_private", "strategy", "auth_user",
        ],
    );
    json!({
        "inbounds": project_list(&config["inbounds"], &["type", "tag", "listen_port"]),
        "outbounds": project_list(&config["outbounds"], &["type", "tag"]),
        "route": route,
        "dns": preview_fields(&config["dns"], &["final", "strategy"]),
        "log": preview_fields(&config["log"], &["level"]),
    })
}

pub(super) fn parse_singbox_config(raw: &str) -> Result<Value, SshError> {
    let config: Value = serde_json::from_str(raw).map_err(|error| {
        SshError::new(
            "JSON_ERR",
            format!("解析 sing-box 配置失败（第 {} 行，第 {} 列）", error.line(), error.column()),
            None,
        )
    })?;
    if !config.is_object() {
        return Err(SshError::new("JSON_ERR", "sing-box 配置根节点异常", None));
    }
    Ok(config)
}

pub(crate) fn extract_users_detail(raw_inb: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let itype = raw_inb.get("type").and_then(Value::as_str).unwrap_or("");
    let server_pwd = raw_inb
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or("");
    if let Some(users) = raw_inb.get("users").and_then(Value::as_array) {
        if !users.is_empty() {
            for u in users {
                let name = u
                    .get("name")
                    .or_else(|| u.get("username"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let username = u
                    .get("username")
                    .or_else(|| u.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let uuid = u.get("uuid").and_then(Value::as_str).unwrap_or("");
                let raw_user_pwd = u.get("password").and_then(Value::as_str).unwrap_or("");
                // SS-2022 EIH 单端口多用户：对外导出自动拼装 <server_psk>:<user_psk>，保留 userPassword 供单独编辑
                let client_pwd = if itype == "shadowsocks"
                    && !server_pwd.is_empty()
                    && !raw_user_pwd.is_empty()
                    && !raw_user_pwd.contains(':')
                {
                    format!("{server_pwd}:{raw_user_pwd}")
                } else {
                    raw_user_pwd.to_string()
                };
                let flow = u.get("flow").and_then(Value::as_str).unwrap_or("");
                out.push(json!({
                    "name": name,
                    "username": username,
                    "uuid": uuid,
                    "password": client_pwd,
                    "userPassword": raw_user_pwd,
                    "flow": flow
                }));
            }
            return out;
        }
    }
    if itype == "shadowsocks" && !server_pwd.is_empty() {
        let tag = raw_inb
            .get("tag")
            .and_then(Value::as_str)
            .unwrap_or("ss-user");
        out.push(json!({
            "name": tag,
            "username": tag,
            "uuid": "",
            "password": server_pwd,
            "userPassword": server_pwd,
            "flow": ""
        }));
    }
    out
}

fn build_inbounds_view(parsed: &Value) -> Vec<Value> {
    let Some(arr) = parsed.get("inbounds").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .enumerate()
        .map(|(idx, inb)| {
            let itype = inb.get("type").and_then(Value::as_str).unwrap_or("");
            let tag = inb
                .get("tag")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("inbound-{idx}"));
            let listen_port = inb.get("listen_port").and_then(Value::as_u64).unwrap_or(0);
            let sni = inb
                .get("tls")
                .and_then(|t| t.get("server_name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let sid = inb
                .get("tls")
                .and_then(|t| t.get("reality"))
                .and_then(|r| r.get("short_id"))
                .and_then(|s| match s {
                    Value::Array(a) => a.first().and_then(Value::as_str),
                    Value::String(st) => Some(st.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            let method = inb.get("method").and_then(Value::as_str).unwrap_or("");
            let password = inb.get("password").and_then(Value::as_str).unwrap_or("");
            let users_detail = extract_users_detail(inb);
            let users_names: Vec<String> = users_detail
                .iter()
                .filter_map(|u| {
                    let n = u["name"].as_str().unwrap_or("");
                    let un = u["username"].as_str().unwrap_or("");
                    let uid = u["uuid"].as_str().unwrap_or("");
                    if !n.is_empty() {
                        Some(n.to_string())
                    } else if !un.is_empty() {
                        Some(un.to_string())
                    } else if !uid.is_empty() {
                        Some(uid.to_string())
                    } else {
                        None
                    }
                })
                .collect();
            json!({
                "index": idx,
                "tag": tag,
                "type": itype,
                "listenPort": listen_port,
                "sni": sni,
                "shortId": sid,
                "transport": inb.pointer("/transport/type").and_then(Value::as_str).unwrap_or(""),
                "wsPath": inb.pointer("/transport/path").and_then(Value::as_str).unwrap_or(""),
                "wsHost": inb.pointer("/transport/headers/Host").and_then(Value::as_str).unwrap_or(""),
                "method": method,
                "password": password,
                "userCount": users_detail.len(),
                "users": users_names,
                "usersDetail": users_detail,
                "isPrimary": idx == 0
            })
        })
        .collect()
}

fn assemble_config_response(
    node: &NatNodeConfig,
    parsed: &Value,
    backups: Vec<String>,
    version: &str,
    config_path: &str,
    installed: bool,
) -> Value {
    // 分享与编辑仅使用结构化入站字段，预览不含用户或密钥。
    let inbounds_view = build_inbounds_view(parsed);
    let clash_addr = parsed
        .get("experimental")
        .and_then(|e| e.get("clash_api"))
        .and_then(|c| c.get("external_controller"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let preview = config_preview(parsed);
    let pretty = serde_json::to_string_pretty(&preview).unwrap_or_default();

    json!({
        "ok": true,
        "installed": installed,
        "version": version,
        "configPath": config_path,
        "host": node.public_ip,
        "publicKey": node.reality_public_key,
        "inbounds": inbounds_view,
        "outbounds": preview["outbounds"],
        "rules": preview["route"]["rules"],
        "dns": preview["dns"],
        "log": preview["log"],
        "backups": backups,
        "clashApiEnabled": !clash_addr.is_empty(),
        "clashApiAddr": clash_addr,
        "rawJson": pretty
    })
}

/// 单次 SSH 读取 Alpine NAT sing-box 配置与备份清单（告别二次握手）
pub async fn fetch_alpine_config(
    node: &NatNodeConfig,
    fallback_key_path: &str,
) -> Result<Value, SshError> {
    let (bundle, _) = exec_alpine_script(node, fallback_key_path, "config_bundle", None).await?;
    parse_config_bundle(node, &bundle)
}

fn parse_config_bundle(node: &NatNodeConfig, bundle: &str) -> Result<Value, SshError> {
    let (config_bundle, metadata) = bundle
        .split_once("\n===NODEDECK_META===\n")
        .ok_or_else(|| SshError::new("JSON_ERR", "NAT 配置响应缺少版本与路径元信息", None))?;
    let mut metadata = metadata.lines();
    let version = metadata.next().unwrap_or("");
    let config_path = metadata.next().unwrap_or("");
    let installed = metadata.next() == Some("true");
    let (raw_cfg, raw_baks) = config_bundle
        .split_once("\n===NODEDECK_BACKUPS===")
        .map(|(a, b)| (a.trim(), b))
        .unwrap_or((config_bundle.trim(), ""));

    let parsed = parse_singbox_config(raw_cfg)?;

    let backups: Vec<String> = raw_baks
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();

    Ok(assemble_config_response(
        node,
        &parsed,
        backups,
        version,
        config_path,
        installed,
    ))
}

fn ss2022_key_len(method: &str) -> Option<usize> {
    match method.trim() {
        "2022-blake3-aes-128-gcm" => Some(16),
        "2022-blake3-aes-256-gcm" | "2022-blake3-chacha20-poly1305" => Some(32),
        _ => None,
    }
}

fn gen_ss2022_psk(byte_len: usize) -> String {
    if byte_len == 32 {
        let mut buf = [0u8; 32];
        buf[..16].copy_from_slice(Uuid::new_v4().as_bytes());
        buf[16..].copy_from_slice(Uuid::new_v4().as_bytes());
        B64.encode(buf)
    } else {
        B64.encode(Uuid::new_v4().as_bytes())
    }
}

fn gen_ss2022_password() -> String {
    gen_ss2022_psk(16)
}

fn normalize_ss2022_user_psk(raw: &str, key_len: usize) -> Result<String, SshError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(gen_ss2022_psk(key_len));
    }
    let part = trimmed.rsplit(':').next().unwrap_or(trimmed).trim();
    let decoded = B64.decode(part).map_err(|_| {
        SshError::new(
            "VALIDATION_ERROR",
            format!("SS-2022 用户密钥必须为 {key_len} 字节标准 Base64（可留空自动生成）"),
            None,
        )
    })?;
    if decoded.len() != key_len {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            format!(
                "SS-2022 用户密钥长度应为 {key_len} 字节，当前为 {} 字节",
                decoded.len()
            ),
            None,
        ));
    }
    Ok(part.to_string())
}

fn gen_hex_password() -> String {
    Uuid::new_v4().simple().to_string()[..24].to_string()
}

/// 读写分两次 SSH 完成，提交时在远端锁内校验快照，避免覆盖其他客户端刚提交的配置。
pub(crate) async fn read_for_update(
    node: &NatNodeConfig,
    fallback_key_path: &str,
) -> Result<(Value, String), SshError> {
    let (snapshot, _) =
        exec_alpine_script(node, fallback_key_path, "config_snapshot", None).await?;
    let (digest, raw) = snapshot
        .split_once('\n')
        .ok_or_else(|| validation_error("缺少远端配置摘要"))?;
    let config = parse_singbox_config(raw)?;
    Ok((config, digest.to_owned()))
}

pub(crate) async fn apply_alpine_json(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    sc: &Value,
    digest: &str,
) -> Result<String, SshError> {
    apply_alpine_transaction(node, fallback_key_path, sc, digest, None, &[]).await
}

fn transaction_script(
    config_path: &str,
    sc: &Value,
    digest: &str,
    req: Option<&InboundMutateInput>,
    ports: &[(u16, &str)],
) -> Result<String, SshError> {
    validate_cert_path(config_path)?;
    if !sc.is_object() {
        return Err(validation_error("sing-box 配置根节点异常"));
    }
    if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(validation_error("远端配置摘要无效"));
    }
    let encoded =
        B64.encode(serde_json::to_vec_pretty(sc).map_err(|_| validation_error("配置序列化失败"))?);
    let mut script = format!("set -eu\numask 077\nSB_CFG='{config_path}'\nBASELINE='{digest}'\n");
    script.push_str(r#"
[ "$(id -u)" = 0 ] || { echo '配置变更需要 root 权限' >&2; exit 1; }
if [ ! -f "$SB_CFG" ]; then
  for p in /usr/local/etc/sing-box/config.json /etc/sing-box/config.json; do
    if [ -f "$p" ]; then SB_CFG="$p"; break; fi
  done
fi
SB_DIR=$(dirname "$SB_CFG")
OWNER=$(stat -c '%u:%g' "$SB_CFG")
LOCK="$SB_CFG.nodedeck-lock"
mkdir "$LOCK" 2>/dev/null || { echo '配置正在被其他操作修改' >&2; exit 1; }
TX=$(mktemp -d "$SB_DIR/.nodedeck.XXXXXX") || { rmdir "$LOCK"; exit 1; }
CONFIG_REPLACED=0
CERT_COUNT=0
COMMITTED=0
restart_service() {
  if command -v systemctl >/dev/null 2>&1; then
    systemctl reload-or-restart sing-box && systemctl is-active --quiet sing-box
  elif command -v rc-service >/dev/null 2>&1; then
    rc-service sing-box restart && rc-service sing-box status >/dev/null
  else return 1; fi
}
cleanup() {
  status=$?
  trap - EXIT
  trap '' HUP INT TERM
  set +e
  restored=1
  if [ "$COMMITTED" = 0 ]; then
    status=1
    if [ -s "$TX/ufw.added" ]; then
      if protect_ssh; then
        while IFS= read -r rule; do
          if ! printf '%s\n' "$SSH_PORTS" | grep -qx "${rule%/*}"; then
            ufw delete allow "$rule" >/dev/null || restored=0
          fi
        done < "$TX/ufw.added"
      else restored=0; fi
    fi
    if [ "$CONFIG_REPLACED" = 1 ]; then
      cp -p "$BAK" "$TX/config.restore" && mv -f "$TX/config.restore" "$SB_CFG" || restored=0
    fi
    idx=1
    while [ "$idx" -le "$CERT_COUNT" ]; do
      cert_path=$(cat "$TX/cert.$idx.path") || { restored=0; break; }
      if [ -f "$TX/cert.$idx.old" ]; then
        restore_cert=$(mktemp "${cert_path}.restore.XXXXXX") &&
          cp -p "$TX/cert.$idx.old" "$restore_cert" && mv -f "$restore_cert" "$cert_path" || restored=0
      else rm -f "$cert_path" || restored=0; fi
      idx=$((idx + 1))
    done
    if [ "$CONFIG_REPLACED" = 1 ]; then restart_service >/dev/null 2>&1 || restored=0; fi
  fi
  if [ "$restored" = 1 ]; then
    rm -rf "$TX"
  else
    printf '自动回滚未完全成功，请检查服务和备份，已保留恢复目录 %s\n' "$TX" >&2
  fi
  if [ -n "${CERT_TMP:-}" ]; then rm -f "$CERT_TMP"; fi
  rmdir "$LOCK"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
check_baseline() {
  current=$(sha256sum "$SB_CFG")
  [ "${current%% *}" = "$BASELINE" ] || { echo '配置刚被其他会话修改，请刷新后重试' >&2; exit 1; }
}
check_baseline
BAK="$SB_CFG.bak.$(date +%Y%m%d_%H%M%S)_$$"
[ ! -e "$BAK" ] && [ ! -L "$BAK" ] || { echo '备份文件已存在，请重试' >&2; exit 1; }
cp -p "$SB_CFG" "$BAK"
SB_BIN=$(command -v sing-box || true)
if [ -z "$SB_BIN" ] && [ -x /usr/local/bin/sing-box ]; then SB_BIN=/usr/local/bin/sing-box; fi
[ -n "$SB_BIN" ] || { echo '未找到 sing-box' >&2; exit 1; }
install_cert() {
  cert_path="$1"
  [ ! -L "$cert_path" ] || { echo '拒绝覆盖证书符号链接' >&2; exit 1; }
  next_cert=$((CERT_COUNT + 1))
  printf '%s' "$cert_path" > "$TX/cert.$next_cert.path"
  if [ -e "$cert_path" ]; then cp -p "$cert_path" "$TX/cert.$next_cert.old"; fi
  CERT_COUNT=$next_cert
  cat > "$TX/cert.b64"
  CERT_TMP=$(mktemp "${cert_path}.tmp.XXXXXX")
  base64 -d < "$TX/cert.b64" > "$CERT_TMP"
  chmod 600 "$CERT_TMP"
  chown "$OWNER" "$CERT_TMP"
  mv -f "$CERT_TMP" "$cert_path"
  CERT_TMP=''
}
SSH_PORTS=''
protect_ssh() {
  SSH_PORTS=$({
    sshd -T 2>/dev/null | awk '$1 == "port" {print $2}'
    printf '%s\n' "${SSH_CONNECTION:-}" | awk 'NF == 4 {print $4}'
    if command -v ss >/dev/null 2>&1; then ss -ltnp 2>/dev/null | awk '/sshd/ {n=split($4,a,":"); print a[n]}'; fi
  } | awk '/^[0-9]+$/ && $1 > 0 && $1 <= 65535' | sort -un)
  [ -n "$SSH_PORTS" ] || { echo '无法确认活跃 SSH 端口，已阻断 UFW 变更' >&2; return 1; }
  for ssh_port in $SSH_PORTS; do ufw allow "$ssh_port/tcp" >/dev/null || return 1; done
}
allow_service() {
  for ssh_port in $SSH_PORTS; do [ "$1" != "$ssh_port/tcp" ] || return 0; done
  output=$(LC_ALL=C ufw allow "$1")
  case "$output" in
    *Skipping*) ;;
    *"Rule added"*|*"Rules updated"*) printf '%s\n' "$1" >> "$TX/ufw.added";;
  esac
}
"#);
    if let Some(req) = req {
        validate_inbound_tls(req)?;
        match req.cert_mode.as_deref() {
            Some("origin_pem") => {
                let domain = req.domain.as_deref().unwrap_or("");
                script.push_str(&format!("[ ! -L '{CERT_DIR}' ] || exit 1\nmkdir -p '{CERT_DIR}'\nchmod 700 '{CERT_DIR}'\nchown \"$OWNER\" '{CERT_DIR}'\n"));
                for (extension, pem) in [("crt", &req.certificate_pem), ("key", &req.key_pem)] {
                    let payload = B64.encode(pem.as_deref().unwrap_or(""));
                    script.push_str(&format!("install_cert '{CERT_DIR}/{domain}.{extension}' <<'NODEDECK_CERT'\n{payload}\nNODEDECK_CERT\n"));
                }
            }
            Some("acme_native") => {
                script.push_str(&format!("[ ! -L '{ACME_DATA_DIR}' ] || exit 1\nmkdir -p '{ACME_DATA_DIR}'\nchmod 700 '{ACME_DATA_DIR}'\nchown \"$OWNER\" '{ACME_DATA_DIR}'\n"));
            }
            Some("existing_files") => {
                for path in [&req.certificate_path, &req.key_path].into_iter().flatten() {
                    script.push_str(&format!(
                        "[ -r '{path}' ] || {{ echo '证书文件不可读' >&2; exit 1; }}\n"
                    ));
                }
            }
            _ => {}
        }
    }
    script.push_str(&format!("base64 -d > \"$TX/config.new\" <<'NODEDECK_CONFIG'\n{encoded}\nNODEDECK_CONFIG\nchmod 600 \"$TX/config.new\"\n"));
    script.push_str(
        r#"
set -- check -c "$TX/config.new"
if [ -f "$SB_DIR/relay.json" ]; then set -- "$@" -c "$SB_DIR/relay.json"; fi
"$SB_BIN" "$@" >/dev/null 2>&1 || { echo 'sing-box 配置校验失败，未替换现有配置' >&2; exit 1; }
"#,
    );
    if !ports.is_empty() {
        script.push_str("if command -v ufw >/dev/null 2>&1; then\nprotect_ssh\n");
        for (port, proto) in ports {
            let transports: &[&str] = match *proto {
                "hysteria2" | "tuic" => &["udp"],
                "shadowsocks" => &["tcp", "udp"],
                _ => &["tcp"],
            };
            for transport in transports {
                script.push_str(&format!("allow_service '{port}/{transport}'\n"));
            }
        }
        if req.is_some_and(|req| req.cert_mode.as_deref() == Some("acme_native")) {
            script.push_str("allow_service '80/tcp'\nallow_service '443/tcp'\n");
        }
        script.push_str("fi\n");
    }
    script.push_str(
        r#"
chown "$OWNER" "$TX/config.new"
check_baseline
CONFIG_REPLACED=1
mv -f "$TX/config.new" "$SB_CFG" || { CONFIG_REPLACED=0; exit 1; }
restart_service >/dev/null 2>&1 || { echo '服务重载失败，正在回滚配置与证书' >&2; exit 1; }
COMMITTED=1
count=0
for backup in $(ls -1r "$SB_CFG".bak.* 2>/dev/null); do
  count=$((count + 1))
  if [ "$count" -gt 10 ]; then rm -f "$backup"; fi
done
printf 'BACKUP=%s\n' "$(basename "$BAK")"
"#,
    );
    Ok(script)
}

async fn apply_alpine_transaction(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    sc: &Value,
    digest: &str,
    req: Option<&InboundMutateInput>,
    ports: &[(u16, &str)],
) -> Result<String, SshError> {
    let path = if node.singbox_config_path.is_empty() {
        nodedeck_domain::constants::DEFAULT_NAT_SINGBOX_CONFIG
    } else {
        &node.singbox_config_path
    };
    let script = transaction_script(path, sc, digest, req, ports)?;
    exec_alpine_stdin_script(node, fallback_key_path, &script).await
}

async fn generate_alpine_reality_keypair(
    node: &NatNodeConfig,
    fallback_key_path: &str,
) -> Result<(String, String), SshError> {
    let (out, _) = exec_alpine_script(node, fallback_key_path, "gen_reality", None).await?;
    let mut priv_k = String::new();
    let mut pub_k = String::new();
    for line in out.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key.contains("private") {
                priv_k = val;
            } else if key.contains("public") {
                pub_k = val;
            }
        }
    }
    if priv_k.is_empty() || pub_k.is_empty() {
        return Err(SshError::new(
            "REALITY_KEY_ERR",
            "无法生成 Reality 密钥对，远端返回格式无效",
            None,
        ));
    }
    Ok((priv_k, pub_k))
}

async fn build_alpine_inbound(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    proto: &str,
    tag: &str,
    port: u16,
    req: &InboundMutateInput,
    existing: Option<&Value>,
) -> Result<(Value, Option<String>), SshError> {
    let mut derived_pub_key: Option<String> = None;
    let built = match proto {
        proto if TLS_INBOUND_PROTOS.contains(&proto) => {
            build_tls_inbound(proto, tag, port, req, existing)?
        }
        "socks" | "http" | "mixed" => {
            let uname = req
                .username
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("user");
            let pwd = req
                .password
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(gen_hex_password);

            let mut users_arr: Vec<Value> = existing
                .filter(|e| {
                    matches!(
                        e.get("type").and_then(Value::as_str),
                        Some("socks" | "http" | "mixed")
                    )
                })
                .and_then(|e| e.get("users").and_then(Value::as_array))
                .cloned()
                .unwrap_or_default();

            if users_arr.is_empty() {
                users_arr.push(json!({ "username": uname, "password": pwd }));
            } else if req.username.is_some() || req.password.is_some() {
                let first_name = req
                    .username
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .or_else(|| users_arr[0].get("username").and_then(Value::as_str))
                    .unwrap_or("user")
                    .to_string();
                let first_pwd = req
                    .password
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| {
                        users_arr[0]
                            .get("password")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .unwrap_or_else(gen_hex_password);
                users_arr[0] = json!({ "username": first_name, "password": first_pwd });
            }

            json!({
                "type": proto,
                "tag": tag,
                "listen": "::",
                "listen_port": port,
                "users": users_arr
            })
        }
        "shadowsocks" => {
            let method = req
                .method
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    existing
                        .filter(|e| e.get("type").and_then(Value::as_str) == Some("shadowsocks"))
                        .and_then(|e| e.get("method").and_then(Value::as_str))
                })
                .unwrap_or(SS2022_DEFAULT_METHOD);
            let req_key_len = ss2022_key_len(method);
            let raw_pwd = req
                .password
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let existing_pwd = existing
                .filter(|e| e.get("type").and_then(Value::as_str) == Some("shadowsocks"))
                .and_then(|e| e.get("password").and_then(Value::as_str))
                .filter(|s| !s.is_empty());
            let chosen = raw_pwd.or(existing_pwd);
            let final_pwd = match (chosen, req_key_len) {
                (Some(p), Some(klen)) => match B64.decode(p) {
                    Ok(bytes) if bytes.len() == klen => p.to_string(),
                    _ => gen_ss2022_psk(klen),
                },
                (Some(p), None) => p.to_string(),
                (None, Some(klen)) => gen_ss2022_psk(klen),
                (None, None) => gen_ss2022_password(),
            };
            let mut obj = json!({
                "type": "shadowsocks",
                "tag": tag,
                "listen": "::",
                "listen_port": port,
                "method": method,
                "password": final_pwd
            });
            // 编辑现有 SS-2022 节点时完整保留 EIH 多用户列表
            if let Some(prev_users) = existing
                .filter(|e| e.get("type").and_then(Value::as_str) == Some("shadowsocks"))
                .and_then(|e| e.get("users").and_then(Value::as_array))
                .filter(|a| !a.is_empty())
            {
                if req_key_len.is_some() {
                    obj["users"] = Value::Array(prev_users.clone());
                }
            }
            obj
        }
        "vless" => {
            let sni = req
                .sni
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    existing
                        .and_then(|e| e.get("tls"))
                        .and_then(|t| t.get("server_name"))
                        .and_then(Value::as_str)
                })
                .unwrap_or(DEFAULT_SNI);

            let existing_priv = existing
                .and_then(|e| e.get("tls"))
                .and_then(|t| t.get("reality"))
                .and_then(|r| r.get("private_key"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            let priv_key = match existing_priv {
                Some(pk) => pk,
                None => {
                    let (sk, pk) = generate_alpine_reality_keypair(node, fallback_key_path).await?;
                    derived_pub_key = Some(pk);
                    sk
                }
            };
            let sid = existing
                .and_then(|e| e.get("tls"))
                .and_then(|t| t.get("reality"))
                .and_then(|r| r.get("short_id"))
                .and_then(|s| s.as_array())
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| Uuid::new_v4().simple().to_string()[..16].to_string());

            let users_arr: Vec<Value> = existing
                .filter(|_| !(req.setup && req.op == "add"))
                .filter(|e| e.get("type").and_then(Value::as_str) == Some("vless"))
                .and_then(|e| e.get("users").and_then(Value::as_array))
                .filter(|a| !a.is_empty())
                .cloned()
                .unwrap_or_else(|| {
                    let uname = req
                        .username
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("nat-user");
                    let uid = req
                        .password
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| Uuid::parse_str(s).is_ok())
                        .map(str::to_string)
                        .unwrap_or_else(|| Uuid::new_v4().to_string());
                    vec![json!({ "name": uname, "uuid": uid, "flow": DEFAULT_VLESS_FLOW })]
                });

            json!({
                "type": "vless",
                "tag": tag,
                "listen": "::",
                "listen_port": port,
                "users": users_arr,
                "tls": {
                    "enabled": true,
                    "server_name": sni,
                    "reality": {
                        "enabled": true,
                        "handshake": { "server": sni, "server_port": 443 },
                        "private_key": priv_key,
                        "short_id": [sid]
                    }
                }
            })
        }
        _ => {
            return Err(SshError::new(
                "VALIDATION_ERROR",
                format!("不支持的协议类型: {proto}"),
                None,
            ))
        }
    };
    Ok((built, derived_pub_key))
}

fn ensure_users_array(inb: &mut Value) -> Result<&mut Vec<Value>, SshError> {
    let obj = inb
        .as_object_mut()
        .ok_or_else(|| SshError::new("JSON_ERR", "入站节点结构异常", None))?;
    if !obj.get("users").is_some_and(Value::is_array) {
        obj.insert("users".to_string(), json!([]));
    }
    obj.get_mut("users")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| SshError::new("JSON_ERR", "入站 users 数组结构异常", None))
}

/// 在 Alpine NAT 执行入站节点或用户的增/删/改（按节点加锁防竞态 + 自动备份 + sing-box check + 失败回滚）
pub async fn mutate_alpine_inbound(
    node: &NatNodeConfig,
    fallback_key_path: &str,
    req: &InboundMutateInput,
) -> Result<(Value, Option<String>), SshError> {
    validate_inbound_tls(req)?;
    let lock = node_mutate_lock(&node.id);
    let _guard = lock.lock().await;

    let (mut sc, digest) = read_for_update(node, fallback_key_path).await?;
    let (msg, derived_pub_key) =
        edit_inbounds(&mut sc, node, fallback_key_path, req).await?;
    let ports: Vec<(u16, &str)> =
        if matches!(req.op.as_str(), "add" | "edit") && req.skip_ufw != Some(true) {
            sc["inbounds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|inb| inb["tag"].as_str() == req.tag.as_deref().or(req.orig_tag.as_deref()))
                .filter_map(|inb| {
                    Some((
                        u16::try_from(inb["listen_port"].as_u64()?).ok()?,
                        inb["type"].as_str()?,
                    ))
                })
                .collect()
        } else {
            Vec::new()
        };
    let apply_out =
        apply_alpine_transaction(node, fallback_key_path, &sc, &digest, Some(req), &ports).await?;

    Ok((
        json!({
            "ok": true,
            "message": msg,
            "backup": apply_out,
            "realityPublicKey": derived_pub_key,
            "publicKey": derived_pub_key
        }),
        derived_pub_key,
    ))
}

/// 成员与入站变更只编辑 inbounds。已有 auth_user 规则无法区分来源，须原样保留。
async fn edit_inbounds(
    sc: &mut Value,
    node: &NatNodeConfig,
    fallback_key_path: &str,
    req: &InboundMutateInput,
) -> Result<(String, Option<String>), SshError> {

    let tag_re =
        INBOUND_TAG_RE.get_or_init(|| Regex::new(INBOUND_TAG_PATTERN).expect("valid tag regex"));
    let user_re =
        NODE_USER_RE.get_or_init(|| Regex::new(NODE_USERNAME_PATTERN).expect("valid user regex"));
    let mut derived_pub_key: Option<String> = None;

    let inbs_len = sc
        .get("inbounds")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);

    let msg: String;

    match req.op.as_str() {
        "add" => {
            let proto = req.proto.as_deref().unwrap_or("socks").trim();
            if !SUPPORTED_INBOUND_PROTOS.contains(&proto) {
                return Err(SshError::new("VALIDATION_ERROR", "不支持的入站协议", None));
            }
            let tag = req.tag.as_deref().unwrap_or("").trim();
            if !tag_re.is_match(tag) {
                return Err(SshError::new(
                    "VALIDATION_ERROR",
                    "节点标识仅支持 2-32 位英文字母、数字、下划线或短横线",
                    None,
                ));
            }
            let port = req.port.unwrap_or(0);
            if port != STANDARD_TLS_PORT && port < MIN_HIGH_LISTEN_PORT {
                return Err(SshError::new(
                    "VALIDATION_ERROR",
                    "监听端口必须为 443 或 1024-65535 之间",
                    None,
                ));
            }
            if let Some(inbs) = sc.get("inbounds").and_then(Value::as_array) {
                if inbs
                    .iter()
                    .any(|x| x.get("listen_port").and_then(Value::as_u64) == Some(u64::from(port)))
                {
                    return Err(SshError::new(
                        "VALIDATION_ERROR",
                        format!("端口 {port} 已被占用"),
                        None,
                    ));
                }
                if inbs
                    .iter()
                    .any(|x| x.get("tag").and_then(Value::as_str) == Some(tag))
                {
                    return Err(SshError::new(
                        "VALIDATION_ERROR",
                        format!("节点标识「{tag}」已存在"),
                        None,
                    ));
                }
            }
            let (new_inb, pk) = build_alpine_inbound(
                node,
                fallback_key_path,
                proto,
                tag,
                port,
                req,
                if proto == "vless" {
                    sc["inbounds"].as_array().and_then(|inbounds| {
                        inbounds.iter().find(|inbound| {
                            inbound["type"] == "vless"
                                && inbound
                                    .pointer("/tls/reality/private_key")
                                    .and_then(Value::as_str)
                                    .is_some_and(|key| !key.is_empty())
                        })
                    })
                } else {
                    None
                },
            )
            .await?;
            if pk.is_some() {
                derived_pub_key = pk;
            }
            let root = sc
                .as_object_mut()
                .ok_or_else(|| SshError::new("JSON_ERR", "sing-box 配置根节点异常", None))?;
            if !root.get("inbounds").is_some_and(Value::is_array) {
                root.insert("inbounds".to_string(), json!([]));
            }
            let inbs_arr = root
                .get_mut("inbounds")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| SshError::new("JSON_ERR", "inbounds 字段异常", None))?;
            inbs_arr.push(new_inb);

            let port_tip = if port != node.service_port {
                format!("（若公网端口未映射 {port}，请在 NAT 控制面板 → 端口映射补充）")
            } else {
                String::new()
            };
            msg = format!(
                "已在 {} 新增 {} 节点「{}」(:{}){}",
                node.name,
                proto.to_uppercase(),
                tag,
                port,
                port_tip
            );
        }
        "edit" => {
            let orig_tag = req.orig_tag.as_deref().unwrap_or("").trim();
            let existing = sc
                .get("inbounds")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter()
                        .position(|x| x.get("tag").and_then(Value::as_str) == Some(orig_tag))
                })
                .ok_or_else(|| {
                    SshError::new("NOT_FOUND", format!("未找到节点「{orig_tag}」"), None)
                })?;
            let cur_clone = sc["inbounds"][existing].clone();
            let proto = req
                .proto
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    cur_clone
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("socks")
                });
            if !SUPPORTED_INBOUND_PROTOS.contains(&proto) {
                return Err(SshError::new("VALIDATION_ERROR", "不支持的入站协议", None));
            }
            let tag = req
                .tag
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(orig_tag);
            if !tag_re.is_match(tag) {
                return Err(SshError::new(
                    "VALIDATION_ERROR",
                    "节点标识仅支持 2-32 位英文字母、数字、下划线或短横线",
                    None,
                ));
            }
            let port = req
                .port
                .filter(|&p| p == STANDARD_TLS_PORT || p >= MIN_HIGH_LISTEN_PORT)
                .unwrap_or_else(|| {
                    cur_clone
                        .get("listen_port")
                        .and_then(Value::as_u64)
                        .unwrap_or(25000) as u16
                });

            if let Some(inbs) = sc.get("inbounds").and_then(Value::as_array) {
                for (i, x) in inbs.iter().enumerate() {
                    if i == existing {
                        continue;
                    }
                    if x.get("listen_port").and_then(Value::as_u64) == Some(u64::from(port)) {
                        return Err(SshError::new(
                            "VALIDATION_ERROR",
                            format!("端口 {port} 已被其他节点占用"),
                            None,
                        ));
                    }
                    if x.get("tag").and_then(Value::as_str) == Some(tag) {
                        return Err(SshError::new(
                            "VALIDATION_ERROR",
                            format!("节点标识「{tag}」已存在"),
                            None,
                        ));
                    }
                }
            }
            let (updated, pk) = build_alpine_inbound(
                node,
                fallback_key_path,
                proto,
                tag,
                port,
                req,
                Some(&cur_clone),
            )
            .await?;
            if pk.is_some() {
                derived_pub_key = pk;
            }
            sc["inbounds"][existing] = updated;
            msg = format!(
                "已更新 {} 节点「{}」({} :{})",
                node.name,
                tag,
                proto.to_uppercase(),
                port
            );
        }
        "delete" => {
            let tag = req.tag.as_deref().unwrap_or("").trim();
            if inbs_len <= 1 {
                return Err(SshError::new(
                    "VALIDATION_ERROR",
                    "至少保留 1 个有效入站节点（如需更换协议请直接点击「编辑」）",
                    None,
                ));
            }
            let arr = sc
                .get_mut("inbounds")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| SshError::new("NOT_FOUND", "配置中无入站节点", None))?;
            let before = arr.len();
            arr.retain(|x| x.get("tag").and_then(Value::as_str) != Some(tag));
            if arr.len() == before {
                return Err(SshError::new(
                    "NOT_FOUND",
                    format!("未找到节点「{tag}」"),
                    None,
                ));
            }
            msg = format!("已从 {} 删除节点「{}」", node.name, tag);
        }
        "upsert_user" => {
            let tag = req.tag.as_deref().unwrap_or("").trim();
            let uname = req.username.as_deref().unwrap_or("").trim();
            let orig_name = req.orig_name.as_deref().unwrap_or("").trim();
            let pwd = req.password.as_deref().unwrap_or("").trim();
            if !user_re.is_match(uname) {
                return Err(SshError::new(
                    "VALIDATION_ERROR",
                    "用户名需为 1-32 位有效字符（不可含冒号/引号/斜杠）",
                    None,
                ));
            }
            let arr = sc
                .get_mut("inbounds")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| SshError::new("NOT_FOUND", "配置中无入站节点", None))?;
            let inb = arr
                .iter_mut()
                .find(|x| x.get("tag").and_then(Value::as_str) == Some(tag))
                .ok_or_else(|| SshError::new("NOT_FOUND", format!("未找到节点「{tag}」"), None))?;
            let itype = inb
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            match itype.as_str() {
                "socks" | "http" | "mixed" => {
                    let users = ensure_users_array(inb)?;
                    if !orig_name.is_empty() {
                        let target = users
                            .iter_mut()
                            .find(|u| u.get("username").and_then(Value::as_str) == Some(orig_name))
                            .ok_or_else(|| {
                                SshError::new("NOT_FOUND", format!("未找到用户 {orig_name}"), None)
                            })?;
                        target["username"] = json!(uname);
                        if !pwd.is_empty() {
                            target["password"] = json!(pwd);
                        }
                    } else {
                        if users
                            .iter()
                            .any(|u| u.get("username").and_then(Value::as_str) == Some(uname))
                        {
                            return Err(SshError::new(
                                "VALIDATION_ERROR",
                                format!("用户「{uname}」已存在"),
                                None,
                            ));
                        }
                        let final_pwd = if pwd.is_empty() {
                            gen_hex_password()
                        } else {
                            pwd.to_string()
                        };
                        users.push(json!({ "username": uname, "password": final_pwd }));
                    }
                    msg = format!("已更新 {} [{}] 用户「{}」", node.name, tag, uname);
                }
                "vless" | "vmess" => {
                    let users = ensure_users_array(inb)?;
                    let next_uid = if pwd.is_empty() {
                        Uuid::new_v4().to_string()
                    } else {
                        Uuid::parse_str(pwd).map_err(|_| {
                            SshError::new(
                                "VALIDATION_ERROR",
                                "VLESS 密码必须为标准 UUID 格式",
                                None,
                            )
                        })?;
                        pwd.to_string()
                    };
                    if !orig_name.is_empty() {
                        let target = users
                            .iter_mut()
                            .find(|u| u.get("name").and_then(Value::as_str) == Some(orig_name))
                            .ok_or_else(|| {
                                SshError::new("NOT_FOUND", format!("未找到用户 {orig_name}"), None)
                            })?;
                        target["name"] = json!(uname);
                        if !pwd.is_empty() {
                            target["uuid"] = json!(next_uid);
                        }
                    } else {
                        if users
                            .iter()
                            .any(|u| u.get("name").and_then(Value::as_str) == Some(uname))
                        {
                            return Err(SshError::new(
                                "VALIDATION_ERROR",
                                format!("用户「{uname}」已存在"),
                                None,
                            ));
                        }
                        let mut user = json!({ "name": uname, "uuid": next_uid });
                        if itype == "vless" {
                            user["flow"] = json!(DEFAULT_VLESS_FLOW);
                        }
                        users.push(user);
                    }
                    msg = format!("已更新 {} [{}] VLESS 用户「{}」", node.name, tag, uname);
                }
                "hysteria2" | "tuic" | "anytls" | "trojan" => {
                    let users = ensure_users_array(inb)?;
                    let mut target = if orig_name.is_empty() {
                        if users.iter().any(|user| user["name"] == uname) {
                            return Err(validation_error("用户名已存在"));
                        }
                        let mut user = json!({"name": uname, "password": if pwd.is_empty() { gen_hex_password() } else { pwd.to_string() }});
                        if itype == "tuic" {
                            user["uuid"] = json!(Uuid::new_v4().to_string());
                        }
                        users.push(user);
                        None
                    } else {
                        users.iter_mut().find(|user| user["name"] == orig_name)
                    };
                    if !orig_name.is_empty() && target.is_none() {
                        return Err(validation_error("未找到指定用户"));
                    }
                    if let Some(user) = target.as_mut() {
                        user["name"] = json!(uname);
                        if !pwd.is_empty() {
                            user["password"] = json!(pwd);
                        }
                    }
                    msg = format!("已更新 {} [{}] 用户「{}」", node.name, tag, uname);
                }
                "shadowsocks" => {
                    let method = inb
                        .get("method")
                        .and_then(Value::as_str)
                        .unwrap_or(SS2022_DEFAULT_METHOD)
                        .to_string();
                    if let Some(key_len) = ss2022_key_len(&method) {
                        // 确保服务端主 PSK 有效
                        let srv_valid = inb
                            .get("password")
                            .and_then(Value::as_str)
                            .and_then(|p| B64.decode(p).ok())
                            .is_some_and(|b| b.len() == key_len);
                        if !srv_valid {
                            inb["password"] = json!(gen_ss2022_psk(key_len));
                        }
                        let users = ensure_users_array(inb)?;
                        if !orig_name.is_empty() && !users.is_empty() {
                            if uname != orig_name
                                && users
                                    .iter()
                                    .any(|u| u.get("name").and_then(Value::as_str) == Some(uname))
                            {
                                return Err(SshError::new(
                                    "VALIDATION_ERROR",
                                    format!("用户「{uname}」已存在"),
                                    None,
                                ));
                            }
                            let target = users
                                .iter_mut()
                                .find(|u| u.get("name").and_then(Value::as_str) == Some(orig_name))
                                .ok_or_else(|| {
                                    SshError::new(
                                        "NOT_FOUND",
                                        format!("未找到用户 {orig_name}"),
                                        None,
                                    )
                                })?;
                            target["name"] = json!(uname);
                            if !pwd.is_empty() {
                                let next_user_psk = normalize_ss2022_user_psk(pwd, key_len)?;
                                target["password"] = json!(next_user_psk);
                            }
                        } else {
                            if users
                                .iter()
                                .any(|u| u.get("name").and_then(Value::as_str) == Some(uname))
                            {
                                return Err(SshError::new(
                                    "VALIDATION_ERROR",
                                    format!("用户「{uname}」已存在"),
                                    None,
                                ));
                            }
                            let next_user_psk = normalize_ss2022_user_psk(pwd, key_len)?;
                            users.push(json!({ "name": uname, "password": next_user_psk }));
                        }
                        msg = format!(
                            "已更新 {} [{}] SS-2022 EIH 用户「{}」",
                            node.name, tag, uname
                        );
                    } else {
                        let next_pwd = if pwd.is_empty() {
                            gen_ss2022_password()
                        } else {
                            pwd.to_string()
                        };
                        inb["password"] = json!(next_pwd);
                        msg = format!("已更新 {} [{}] Shadowsocks 密码", node.name, tag);
                    }
                }
                _ => {
                    return Err(SshError::new(
                        "VALIDATION_ERROR",
                        format!("协议 {itype} 不支持独立用户编辑"),
                        None,
                    ));
                }
            }
        }
        "delete_user" => {
            let tag = req.tag.as_deref().unwrap_or("").trim();
            let uname = req.username.as_deref().unwrap_or("").trim();
            let arr = sc
                .get_mut("inbounds")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| SshError::new("NOT_FOUND", "配置中无入站节点", None))?;
            let inb = arr
                .iter_mut()
                .find(|x| x.get("tag").and_then(Value::as_str) == Some(tag))
                .ok_or_else(|| SshError::new("NOT_FOUND", format!("未找到节点「{tag}」"), None))?;
            let users = inb
                .get_mut("users")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| SshError::new("VALIDATION_ERROR", "该协议不支持按用户移除", None))?;
            if users.len() <= 1 {
                return Err(SshError::new(
                    "VALIDATION_ERROR",
                    "每个节点至少保留 1 个有效用户",
                    None,
                ));
            }
            let before = users.len();
            users.retain(|u| {
                u.get("username")
                    .or_else(|| u.get("name"))
                    .and_then(Value::as_str)
                    != Some(uname)
            });
            if users.len() == before {
                return Err(SshError::new(
                    "NOT_FOUND",
                    format!("未找到用户「{uname}」"),
                    None,
                ));
            }
            msg = format!("已从 {} [{}] 移除用户「{}」", node.name, tag, uname);
        }
        _ => return Err(SshError::new("VALIDATION_ERROR", "未知的节点操作", None)),
    }

    Ok((msg, derived_pub_key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn inbound_and_member_changes_never_rewrite_routing() {
        let node = NatNodeConfig::default();
        let custom = json!({
            "final": "egress",
            "rules": [
                {"auth_user":["manual"], "outbound":"direct"},
                {"auth_user":["member"], "outbound":"egress", "future_option":true},
                {"type":"logical", "rules":[{"future_condition":{"value":7}}]}
            ],
            "future_default": {"mode": 3}
        });
        for route in [None, Some(Value::Null), Some(custom), Some(json!({"rules":"future"}))] {
            let mut sc = json!({
                "inbounds":[{"type":"socks", "tag":"entry", "listen_port":8443,
                             "users":[{"username":"member", "password":"fixture"}]}],
                "outbounds":[{"tag":"egress", "type":"socks", "future_field":[1,2]}],
                "experimental":{"clash_api":{"external_controller":"127.0.0.1:9090"}}
            });
            if let Some(route) = &route {
                sc["route"] = route.clone();
            }
            let original = sc.clone();
            for edit in [
                json!({"op":"upsert_user","tag":"entry","username":"new"}),
                json!({"op":"upsert_user","tag":"entry","origName":"new","username":"renamed"}),
                json!({"op":"delete_user","tag":"entry","username":"renamed"}),
                json!({"op":"add","tag":"other","proto":"socks","port":9443}),
                json!({"op":"edit","origTag":"other","tag":"updated","port":10443}),
                json!({"op":"delete","tag":"updated"}),
            ] {
                let req = serde_json::from_value(edit).unwrap();
                edit_inbounds(&mut sc, &node, "", &req).await.unwrap();
                assert_eq!(sc.get("route"), route.as_ref());
                assert_eq!(sc["outbounds"], original["outbounds"]);
            }
            assert_eq!(sc, original);
        }
    }

    #[test]
    fn config_preview_only_shows_typed_fields_and_keeps_inbound_exports_separate() {
        let config = json!({
            "inbounds":[{
                "type":"vless", "tag":"entry", "listen_port":8443,
                "users":[{"name":"member","uuid":"fixture-inbound-uuid"}],
                "tls":{"reality":{"short_id":["fixture-sid"],"private_key":"hidden-private"}}
            }],
            "outbounds":[
                {"type":"vless","tag":"egress","server":"hidden-server","uuid":"hidden-uuid",
                 "password":"hidden-password","headers":{"Authorization":"hidden-bearer"},
                 "tls":{"key":["hidden-pem"]}, "future_token":"hidden-token"},
                {"type":"wireguard","tag":{"unexpected":"hidden-object"},"peers":[{"pre_shared_key":"hidden-psk"}]}
            ],
            "route":{"final":"egress","rules":[
                {"auth_user":["member"],"outbound":"egress","future_option":"hidden-rule"},
                {"action":"reject","network":"udp","port":[443],"ip_is_private":true},
                {"protocol":["tcp",{"key":"hidden-nested"}],"port":["hidden-port"]}
            ]},
            "dns":{"final":"resolver","strategy":"prefer_ipv4","servers":[{"address":"https://example.com/hidden-url"}]},
            "log":{"level":"warn","output":"hidden-path"},
            "experimental":{"clash_api":{"external_controller":"127.0.0.1:9090","secret":"hidden-secret"}},
            "future_extension":{"api_key":"hidden-extension"}
        });
        let bundle = format!("{config}\n===NODEDECK_BACKUPS===\n\n===NODEDECK_META===\nversion\n/etc/sing-box/config.json\ntrue\n");
        let response = parse_config_bundle(&NatNodeConfig::default(), &bundle).unwrap();
        let raw = response["rawJson"].as_str().unwrap();
        let preview: Value = serde_json::from_str(raw).unwrap();
        assert!(!response.to_string().contains("hidden-"));
        assert!(!raw.contains("fixture-"));
        assert_eq!(response["inbounds"][0]["usersDetail"][0]["uuid"], "fixture-inbound-uuid");
        assert_eq!(response["inbounds"][0]["shortId"], "fixture-sid");
        assert_eq!(preview["inbounds"], json!([{"tag":"entry","type":"vless","listen_port":8443}]));
        assert_eq!(preview["route"]["final"], "egress");
        assert_eq!(preview["route"]["rules"], response["rules"]);
        assert_eq!(response["rules"][0], json!({"auth_user":["member"],"outbound":"egress"}));
        assert_eq!(response["rules"][1], config["route"]["rules"][1]);
        assert_eq!(response["rules"][2], json!({}));
        assert_eq!(preview["outbounds"], response["outbounds"]);
        assert_eq!(response["outbounds"], json!([{"type":"vless","tag":"egress"},{"type":"wireguard"}]));
        assert_eq!(response["dns"], json!({"strategy":"prefer_ipv4","final":"resolver"}));
        assert_eq!(response["log"], json!({"level":"warn"}));
    }

    #[test]
    fn malformed_config_is_rejected_without_echoing_input() {
        for raw in [r#"{"password":"hidden-value""#, r#"["hidden-value"]"#, "null"] {
            let bundle = format!("{raw}\n===NODEDECK_BACKUPS===\n\n===NODEDECK_META===\nversion\n/etc/sing-box/config.json\ntrue\n");
            let error = parse_config_bundle(&NatNodeConfig::default(), &bundle).unwrap_err();
            assert_eq!(error.code, "JSON_ERR");
            assert!(!format!("{error:?}").contains("hidden-value"));
        }
    }

    #[test]
    fn extract_users_detail_composes_ss2022_eih_and_keeps_legacy() {
        let srv_psk = gen_ss2022_psk(16);
        let u1_psk = gen_ss2022_psk(16);
        let u2_psk = gen_ss2022_psk(16);
        let multi = json!({
            "type": "shadowsocks",
            "tag": "ss2022-demo",
            "method": "2022-blake3-aes-128-gcm",
            "password": srv_psk,
            "users": [
                { "name": "DemoUserA", "password": u1_psk },
                { "name": "DemoUserB", "password": u2_psk }
            ]
        });
        let detail = extract_users_detail(&multi);
        assert_eq!(detail.len(), 2);
        assert_eq!(detail[0]["name"].as_str(), Some("DemoUserA"));
        assert_eq!(
            detail[0]["password"].as_str().unwrap(),
            format!("{srv_psk}:{u1_psk}")
        );
        assert_eq!(detail[0]["userPassword"].as_str(), Some(u1_psk.as_str()));

        let legacy = json!({
            "type": "shadowsocks",
            "tag": "ss-old",
            "method": "2022-blake3-aes-128-gcm",
            "password": srv_psk
        });
        let leg_detail = extract_users_detail(&legacy);
        assert_eq!(leg_detail.len(), 1);
        assert_eq!(leg_detail[0]["password"].as_str(), Some(srv_psk.as_str()));
    }

    #[test]
    fn normalize_ss2022_user_psk_validates_length_and_strips_server_prefix() {
        let srv = gen_ss2022_psk(16);
        let usr = gen_ss2022_psk(16);
        let combined = format!("{srv}:{usr}");
        assert_eq!(normalize_ss2022_user_psk(&combined, 16).unwrap(), usr);
        assert!(normalize_ss2022_user_psk("too-short", 16).is_err());
        let auto = normalize_ss2022_user_psk("", 16).unwrap();
        assert_eq!(B64.decode(auto).unwrap().len(), 16);
    }

    fn tls_request(mode: &str) -> InboundMutateInput {
        let pem = |label: &str| format!("-----BEGIN {label}-----\nMAA=\n-----END {label}-----\n");
        InboundMutateInput {
            op: "add".to_string(),
            cert_mode: Some(mode.to_string()),
            domain: Some("example.com".to_string()),
            email: Some("admin@example.com".to_string()),
            certificate_path: Some("/etc/sing-box/certs/example.com.crt".to_string()),
            key_path: Some("/etc/sing-box/certs/example.com.key".to_string()),
            certificate_pem: Some(pem("CERTIFICATE")),
            key_pem: Some(pem("PRIVATE KEY")),
            ..Default::default()
        }
    }

    #[test]
    fn tls_modes_validate_and_reject_shell_injection_and_bad_pem() {
        for mode in ["acme_native", "existing_files", "origin_pem"] {
            assert!(validate_inbound_tls(&tls_request(mode)).is_ok());
        }
        let mut req = tls_request("acme_native");
        for email in ["a@example.com;id", "a\n@example.com", "$(id)@example.com"] {
            req.email = Some(email.to_string());
            assert!(validate_inbound_tls(&req).is_err());
        }
        for path in ["/etc/../key", "/etc/key';id", "/etc/key\n", "relative/key"] {
            assert!(validate_cert_path(path).is_err());
        }
        req = tls_request("origin_pem");
        req.key_pem = Some("invalid".to_string());
        assert!(validate_inbound_tls(&req).is_err());
        req = tls_request("origin_pem");
        req.domain = Some("example.com;id".to_string());
        assert!(validate_inbound_tls(&req).is_err());
    }

    #[tokio::test]
    async fn all_ten_protocols_build_json_and_preserve_tls_modes() {
        let node: NatNodeConfig =
            serde_json::from_value(json!({"id":"demo", "name":"Demo", "publicIp":"192.0.2.1"}))
                .unwrap();
        let existing = json!({"type":"vless", "tls":{"reality":{"private_key":"fixture-only", "short_id":["0123456789abcdef"]}}});
        for proto in [
            "vless",
            "shadowsocks",
            "socks",
            "http",
            "mixed",
            "hysteria2",
            "tuic",
            "anytls",
            "trojan",
            "vmess",
        ] {
            let req = tls_request("acme_native");
            let (built, _) =
                build_alpine_inbound(&node, "", proto, "demo", 8443, &req, Some(&existing))
                    .await
                    .unwrap();
            assert_eq!(built["type"], proto);
            assert_eq!(built["listen_port"], 8443);
            if TLS_INBOUND_PROTOS.contains(&proto) {
                assert_eq!(built["tls"]["acme"]["domain"][0], "example.com");
                assert!(!built["users"].as_array().unwrap().is_empty());
            }
            if proto == "vmess" {
                assert_eq!(built["transport"]["type"], "ws");
            }
        }
        for mode in ["existing_files", "origin_pem"] {
            let tls = tls_config(&tls_request(mode), None).unwrap();
            assert!(tls["certificate_path"]
                .as_str()
                .unwrap()
                .ends_with("example.com.crt"));
        }
    }

    #[test]
    fn origin_transaction_is_stdin_only_permissions_and_rollback() {
        let req = tls_request("origin_pem");
        let script = transaction_script(
            "/etc/sing-box/config.json",
            &json!({}),
            &"a".repeat(64),
            Some(&req),
            &[(8443, "trojan")],
        )
        .unwrap();
        assert!(script.contains("chmod 600 \"$CERT_TMP\""));
        assert!(script.contains("install_cert '/etc/sing-box/certs/example.com.key'"));
        assert!(script.contains("cp -p \"$TX/cert.$idx.old\""));
        assert!(
            script.find("protect_ssh\n").unwrap()
                < script.find("allow_service '8443/tcp'").unwrap()
        );
        assert!(script.contains("已阻断 UFW 变更"));
        assert!(!script.contains(req.key_pem.as_deref().unwrap()));
    }

    fn posix_shell() -> std::path::PathBuf {
        #[cfg(target_os = "windows")]
        let shell = {
            let output = std::process::Command::new("git")
                .arg("--exec-path")
                .output()
                .unwrap();
            let exec_path =
                std::path::PathBuf::from(String::from_utf8(output.stdout).unwrap().trim());
            exec_path.ancestors().nth(3).unwrap().join("usr/bin/sh.exe")
        };
        #[cfg(not(target_os = "windows"))]
        let shell = std::path::PathBuf::from("sh");
        shell
    }

    #[test]
    fn posix_configuration_check_hides_both_output_streams() {
        let agent = include_str!("../../assets/remote_agent_alpine.sh");
        let check = agent.split_once("check_sb_cfg() {").unwrap().1.split_once("\n}").unwrap().0;
        let script = format!(
            r#"set -eu
PATH=/usr/bin:$PATH
SB_CFG=/fixture/config.json
find_sb_bin() {{ echo check_fixture; }}
check_fixture() {{
  echo hidden-output
  echo hidden-error >&2
  return 1
}}
check_sb_cfg() {{{check}
}}
check_sb_cfg "$SB_CFG"
"#
        );
        let result = std::process::Command::new(posix_shell()).arg("-c").arg(script).output().unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert_eq!(String::from_utf8_lossy(&result.stderr).trim(), "ERROR: sing-box 配置校验失败");
    }

    #[test]
    fn posix_transaction_rechecks_snapshot_and_reports_rollback_failures() {
        let original = r#"{"state":"original"}"#;
        let digest = nodedeck_domain::probe_policy::sha256_hex(original.as_bytes());
        let candidate = json!({"state":"candidate"});
        let script = transaction_script("/fixture/config.json", &candidate, &digest, None, &[])
            .unwrap()
            .replace("SB_CFG='/fixture/config.json'", "SB_CFG=\"$PWD/config.json\"\n[ -f \"$SB_CFG\" ] || exit 91")
            .replace("SB_BIN=$(command -v sing-box || true)", "SB_BIN=check_fixture");
        // 只在独立临时目录中执行生成的事务脚本，核心校验和服务管理均为本地替身。
        let fixture = r#"set -eu
PATH=/usr/bin:$PATH
id() { echo 0; }
chown() { :; }
check_fixture() {
  echo hidden-validation-output
  echo hidden-validation-error >&2
  [ "$#" = 5 ] && [ "$1" = check ] && [ "$2" = -c ] && [ "$4" = -c ] &&
    grep -q candidate "$3" && [ "$5" = "$PWD/relay.json" ] || return 1
  case "$MODE" in
    invalid) return 1 ;;
    concurrent) printf '{"state":"concurrent"}' > "$SB_CFG" ;;
  esac
}
systemctl() {
  echo hidden-service-output
  echo hidden-service-error >&2
  [ "$1" = reload-or-restart ] || return 0
  echo reload >> reloads
  if [ "$MODE" = broken ]; then return 1; fi
  if [ "$MODE" = rollback ]; then grep -q original "$SB_CFG"; fi
}
"#;
        let shell = posix_shell();
        for (mode, expected, reloads, message) in [
            ("success", "candidate", 1, ""),
            ("invalid", "original", 0, "配置校验失败"),
            ("concurrent", "concurrent", 0, "配置刚被其他会话修改"),
            ("rollback", "original", 2, "正在回滚配置"),
            ("broken", "original", 2, "自动回滚未完全成功"),
        ] {
            let dir = std::env::temp_dir().join(format!("nodedeck-transaction-{}", Uuid::new_v4()));
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("config.json"), original).unwrap();
            std::fs::write(dir.join("relay.json"), "{}").unwrap();
            let output = std::process::Command::new(&shell)
                .current_dir(&dir)
                .env("MODE", mode)
                .arg("-c")
                .arg(format!("{fixture}\n{script}"))
                .output()
                .unwrap();
            let actual = std::fs::read_to_string(dir.join("config.json")).unwrap();
            let restarts = std::fs::read_to_string(dir.join("reloads")).unwrap_or_default();
            let lock = dir.join("config.json.nodedeck-lock").exists();
            let recovery = std::fs::read_dir(&dir).unwrap().flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with(".nodedeck."));
            assert_eq!(dir.canonicalize().unwrap().parent(), Some(std::env::temp_dir().canonicalize().unwrap().as_path()));
            std::fs::remove_dir_all(&dir).unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.success(), mode == "success", "{mode}: {stderr}");
            assert_eq!(serde_json::from_str::<Value>(&actual).unwrap()["state"], expected, "{mode}: {stderr}");
            assert_eq!(restarts.lines().count(), reloads, "{mode}: {stderr}");
            assert!(stderr.contains(message), "{mode}: {stderr}");
            assert!(!stdout.contains("hidden-") && !stderr.contains("hidden-"));
            assert_eq!(stdout.starts_with("BACKUP=config.json.bak."), mode == "success");
            assert!(!lock);
            assert_eq!(recovery, mode == "broken");
        }
    }

    #[test]
    fn actual_posix_ufw_guard_blocks_without_ssh_ports() {
        let script = transaction_script(
            "/etc/sing-box/config.json",
            &json!({}),
            &"a".repeat(64),
            None,
            &[(8443, "trojan")],
        )
        .unwrap();
        let guard = script
            .split("SSH_PORTS=''\n")
            .nth(1)
            .unwrap()
            .split("\nbase64 -d >")
            .next()
            .unwrap();
        let test_script = format!("set -eu\nPATH=/usr/bin:$PATH\nSSH_CONNECTION=''\nsshd() {{ return 1; }}\nss() {{ return 1; }}\nufw() {{ echo UNEXPECTED_UFW >&2; exit 99; }}\n{guard}\nprotect_ssh\n");
        let shell = posix_shell();
        let output = std::process::Command::new(&shell)
            .arg("-c")
            .arg(test_script)
            .output()
            .unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("已阻断 UFW 变更"), "{stderr}");
        assert!(!stderr.contains("UNEXPECTED_UFW"));
        let protected = format!(
            r#"set -eu
PATH=/usr/bin:$PATH
SSH_CONNECTION='192.0.2.10 1025 198.51.100.21 2022'
sshd() {{ printf 'port 2222\nport 2022\n'; }}
ss() {{ printf 'LISTEN 0 128 *:2200 *:* sshd\n'; }}
ufw() {{ echo "$*" >&2; }}
{guard}
protect_ssh
allow_service '8443/tcp'
"#
        );
        let output = std::process::Command::new(shell)
            .arg("-c")
            .arg(protected)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stderr)
                .lines()
                .collect::<Vec<_>>(),
            [
                "allow 2022/tcp",
                "allow 2200/tcp",
                "allow 2222/tcp",
                "allow 8443/tcp"
            ]
        );
    }
}

#[cfg(test)]
mod config_metadata_tests {
    use super::*;

    #[test]
    fn config_bundle_preserves_version_actual_path_and_install_state() {
        let node = NatNodeConfig::default();
        let bundle = "{\"inbounds\":[{\"tag\":\"demo\",\"type\":\"socks\"}]}\n===NODEDECK_BACKUPS===\nconfig.json.bak.demo\n\n===NODEDECK_META===\nsing-box version 1.12.14\n/etc/sing-box/config.json\ntrue\n";
        let response = parse_config_bundle(&node, bundle).unwrap();
        assert_eq!(response["version"], "sing-box version 1.12.14");
        assert_eq!(response["configPath"], "/etc/sing-box/config.json");
        assert_eq!(response["installed"], true);
        assert_eq!(response["backups"][0], "config.json.bak.demo");
        assert_eq!(response["inbounds"][0]["tag"], "demo");
        let missing = "{}\n===NODEDECK_BACKUPS===\n\n===NODEDECK_META===\n\n/etc/sing-box/config.json\nfalse\n";
        let response = parse_config_bundle(&node, missing).unwrap();
        assert_eq!(response["installed"], false);
        assert_eq!(response["version"], "");
        assert_eq!(response["configPath"], "/etc/sing-box/config.json");
        assert_eq!(response["inbounds"], json!([]));
        assert!(parse_config_bundle(&node, "{}").is_err());
    }
}
