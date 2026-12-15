//! 零 WebView 多账号隔离浏览器沙箱（Edge/Chrome --user-data-dir --app）、订阅头单次查询与 TCP 延迟测速

use crate::config_store::profiles_root_dir;
use nodedeck_domain::constants::{
    PROFILE_ID_PATTERN, SUBSCRIPTION_FETCH_TIMEOUT_MS, SUBSCRIPTION_USER_AGENT,
    TCP_PING_TIMEOUT_MS,
};
use nodedeck_domain::format::{fmt_bytes, unix_to_ymd};
use nodedeck_domain::model::{CoreError, TrafficSnapshot};
use regex::Regex;
use reqwest::Client;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::TcpStream;
use tokio::time::timeout;
use url::Url;

static PROFILE_ID_RE: OnceLock<Regex> = OnceLock::new();
static DIRECT_SUB_CLIENT: OnceLock<Client> = OnceLock::new();

pub fn validate_profile_id(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    let re = PROFILE_ID_RE.get_or_init(|| Regex::new(PROFILE_ID_PATTERN).expect("profile re"));
    if !re.is_match(trimmed) {
        return Err(CoreError::validation("隔离档标识仅支持 1-36 位字母、数字、下划线或短横线"));
    }
    Ok(trimmed.to_string())
}

pub fn validate_http_url(raw: &str) -> Result<Url, CoreError> {
    let parsed = Url::parse(raw.trim())
        .map_err(|_| CoreError::validation("网址格式无效，请以 http:// 或 https:// 开头"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(CoreError::validation("仅允许打开 http:// 或 https:// 网址"));
    }
    Ok(parsed)
}

pub fn profile_dir_for(profile_id: &str) -> Result<PathBuf, CoreError> {
    let safe = validate_profile_id(profile_id)?;
    Ok(profiles_root_dir().join(safe))
}

pub fn has_isolated_session(profile_id: &str) -> bool {
    let Ok(dir) = profile_dir_for(profile_id) else {
        return false;
    };
    fs::read_dir(dir).map(|mut it| it.next().is_some()).unwrap_or(false)
}

fn find_chromium_browser() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let candidates = [
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        ];
        for c in candidates {
            let p = Path::new(c);
            if p.is_file() {
                return Some(p.to_path_buf());
            }
        }
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            for rel in [r"Microsoft\Edge\Application\msedge.exe", r"Google\Chrome\Application\chrome.exe"] {
                let p = PathBuf::from(&local_app).join(rel);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// 用系统原生 Edge/Chrome 独立 `--user-data-dir` 沙箱打开账号控制台（零内嵌 WebView2 内存占用）
pub fn open_isolated_browser(profile_id: &str, url_str: &str) -> Result<Value, CoreError> {
    let safe_id = validate_profile_id(profile_id)?;
    let parsed = validate_http_url(url_str)?;
    let profile_dir = profile_dir_for(&safe_id)?;
    fs::create_dir_all(&profile_dir)
        .map_err(|e| CoreError::new("IO_ERR", format!("创建隔离目录失败: {e}"), None))?;

    if let Some(browser) = find_chromium_browser() {
        Command::new(&browser)
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg(format!("--app={parsed}"))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .spawn()
            .map_err(|e| CoreError::new("BROWSER_ERR", format!("启动独立浏览器沙箱失败: {e}"), None))?;
        return Ok(json!({
            "ok": true,
            "mode": "isolated_chromium",
            "browser": browser.to_string_lossy(),
            "profileDir": profile_dir.to_string_lossy()
        }));
    }

    open::that(parsed.as_str())
        .map_err(|e| CoreError::new("BROWSER_ERR", format!("打开系统默认浏览器失败: {e}"), None))?;
    Ok(json!({ "ok": true, "mode": "system_default", "profileDir": profile_dir.to_string_lossy() }))
}

pub fn clear_isolated_session(profile_id: &str) -> Result<Value, CoreError> {
    let safe_id = validate_profile_id(profile_id)?;
    let dir = profile_dir_for(&safe_id)?;
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| {
            CoreError::new("IO_ERR", format!("清除隔离目录失败（请先关闭该账号浏览器窗口）: {e}"), None)
        })?;
    }
    Ok(json!({ "ok": true, "profileId": safe_id }))
}

/// 可选单次查询标准 subscription-userinfo 响应头（仅读响应头不落盘节点内容）
pub async fn fetch_subscription_snapshot(
    sub_url: &str,
    proxy_url: Option<&str>,
) -> Result<(TrafficSnapshot, bool), CoreError> {
    let parsed = validate_http_url(sub_url)?;
    let client = if let Some(p) = proxy_url {
        let proxy = reqwest::Proxy::all(p)
            .map_err(|e| CoreError::new("HTTP_ERR", format!("初始化本机代理失败: {e}"), None))?;
        Client::builder()
            .user_agent(SUBSCRIPTION_USER_AGENT)
            .timeout(Duration::from_millis(SUBSCRIPTION_FETCH_TIMEOUT_MS))
            .proxy(proxy)
            .build()
            .map_err(|e| CoreError::new("HTTP_ERR", format!("初始化请求失败: {e}"), None))?
    } else {
        DIRECT_SUB_CLIENT
            .get_or_init(|| {
                Client::builder()
                    .user_agent(SUBSCRIPTION_USER_AGENT)
                    .timeout(Duration::from_millis(SUBSCRIPTION_FETCH_TIMEOUT_MS))
                    .build()
                    .expect("shared sub client")
            })
            .clone()
    };

    let resp = client
        .get(parsed)
        .send()
        .await
        .map_err(|e| CoreError::new("SUB_ERR", format!("拉取订阅头失败: {e}"), None))?;
    if !resp.status().is_success() {
        return Err(CoreError::new("SUB_ERR", format!("订阅接口返回 HTTP {}", resp.status().as_u16()), None));
    }
    let raw = resp
        .headers()
        .get("subscription-userinfo")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .ok_or_else(|| CoreError::new("NO_HEADER", "该订阅地址未返回 subscription-userinfo 响应头", None))?;

    let (mut upload, mut download, mut total, mut expire) = (0u64, 0u64, 0u64, None);
    for part in raw.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            if let Ok(num) = v.trim().parse::<u64>() {
                match k.trim().to_ascii_lowercase().as_str() {
                    "upload" => upload = num,
                    "download" => download = num,
                    "total" => total = num,
                    "expire" if num > 0 => expire = Some(num),
                    _ => {}
                }
            }
        }
    }
    let used = upload.saturating_add(download);
    let pct = if total > 0 { (((used as f64 * 100.0) / total as f64) * 10.0).round() / 10.0 } else { 0.0 };
    let now_ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs().to_string()).unwrap_or_default();
    Ok((
        TrafficSnapshot {
            used_bytes: used,
            total_bytes: total,
            used_text: fmt_bytes(used),
            total_text: fmt_bytes(total),
            percent: pct.min(100.0),
            cycle_text: String::new(),
            expires_at: expire.map(unix_to_ymd).unwrap_or_default(),
            synced_at: now_ts,
            source: "subscription".into(),
        },
        proxy_url.is_some(),
    ))
}

/// 原生异步 TCP 握手测速
pub async fn tcp_ping(host: &str, port: u16) -> Result<Value, CoreError> {
    let trimmed = host.trim();
    if trimmed.is_empty() || port == 0 {
        return Err(CoreError::validation("请先补全公网 IP 与映射端口后再测速"));
    }
    let started = Instant::now();
    let res = timeout(Duration::from_millis(TCP_PING_TIMEOUT_MS), TcpStream::connect((trimmed, port))).await;
    let ms = ((started.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0).max(0.1);
    match res {
        Ok(Ok(_)) => Ok(json!({ "ok": true, "reachable": true, "host": trimmed, "port": port, "ms": ms })),
        Ok(Err(e)) => Ok(json!({ "ok": true, "reachable": false, "host": trimmed, "port": port, "ms": ms, "error": format!("连接失败: {e}") })),
        Err(_) => Ok(json!({ "ok": true, "reachable": false, "host": trimmed, "port": port, "ms": ms, "error": "TCP 连接超时" })),
    }
}
