//! 零公网暴露远端 sing-box 面板加密 SSH 回环隧道管理与实时轮询（零 Tauri 依赖）

use crate::ssh_client::validate_ssh_fields;
use crate::config_store::{get_ssh_bin, resolve_key_path};
#[cfg(target_os = "windows")]
use nodedeck_domain::constants::CREATE_NO_WINDOW;
use nodedeck_domain::constants::{
    DEFAULT_SSH_USER,
    SSH_CONNECT_TIMEOUT_SECS, SSH_SERVER_ALIVE_COUNT_MAX, SSH_SERVER_ALIVE_INTERVAL,
    TUNNEL_HTTP_TIMEOUT_MS, TUNNEL_READY_TIMEOUT_MS,
};
use nodedeck_domain::model::CoreError;
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::TcpListener;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;

pub struct TunnelTarget {
    pub node_id: String,
    pub node_name: String,
    pub ssh_host: String,
    pub ssh_port: u16,
    pub ssh_user: String,
    pub ssh_key_path: String,
    pub remote_controller: String,
    pub secret: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelInfo {
    pub node_id: String,
    pub node_name: String,
    pub local_port: u16,
    pub remote_port: u16,
}

struct ActiveTunnel {
    child: Child,
    node_name: String,
    local_port: u16,
    remote_port: u16,
    secret: String,
}

pub struct TunnelManager {
    tunnels: Mutex<HashMap<String, ActiveTunnel>>,
    http: Client,
}

impl Default for TunnelManager {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_loopback_controller(raw: &str) -> Result<u16, CoreError> {
    let trimmed = raw
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    let Some((host, port_str)) = trimmed.rsplit_once(':') else {
        return Err(CoreError::new("TUNNEL_ERR", format!("远端 clash_api 地址格式无效: {raw}"), None));
    };
    let host_clean = host.trim_matches(|c| c == '[' || c == ']');
    if !matches!(host_clean, "127.0.0.1" | "localhost" | "::1" | "0.0.0.0" | "") {
        return Err(CoreError::new("TUNNEL_ERR", format!("安全护栏：仅允许转发远端本机回环地址，拒绝 {host_clean}"), None));
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| CoreError::new("TUNNEL_ERR", format!("远端端口无效: {port_str}"), None))?;
    if port < 1024 {
        return Err(CoreError::new("TUNNEL_ERR", format!("远端控制端口必须 >= 1024（当前 {port}）"), None));
    }
    Ok(port)
}

fn pick_free_local_port() -> Result<u16, CoreError> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| CoreError::new("TUNNEL_ERR", format!("无法分配本机临时端口: {e}"), None))?;
    listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| CoreError::new("TUNNEL_ERR", format!("无法读取临时端口: {e}"), None))
}

impl TunnelManager {
    pub fn new() -> Self {
        let http = Client::builder()
            .timeout(Duration::from_millis(TUNNEL_HTTP_TIMEOUT_MS))
            .no_proxy()
            .build()
            .expect("loopback http client");
        Self {
            tunnels: Mutex::new(HashMap::new()),
            http,
        }
    }

    async fn spawn_tunnel(target: &TunnelTarget) -> Result<ActiveTunnel, CoreError> {
        let remote_port = parse_loopback_controller(&target.remote_controller)?;
        let ssh_user = if target.ssh_user.trim().is_empty() { DEFAULT_SSH_USER } else { target.ssh_user.trim() };
        validate_ssh_fields(target.ssh_host.trim(), target.ssh_port, ssh_user, &target.ssh_key_path)?;
        let key_file = resolve_key_path(&target.ssh_key_path);
        if key_file.as_os_str().is_empty() || !key_file.exists() {
            return Err(CoreError::new("NO_SSH_KEY", format!("未找到 SSH 私钥: {}", key_file.display()), None));
        }
        let local_port = pick_free_local_port()?;
        let forward_spec = format!("127.0.0.1:{local_port}:127.0.0.1:{remote_port}");

        let mut cmd = Command::new(get_ssh_bin());
        cmd.args([
            "-N", "-T", "-i", &key_file.to_string_lossy(), "-p", &target.ssh_port.to_string(),
            "-o", "BatchMode=yes", "-o", "ExitOnForwardFailure=yes",
            "-o", &format!("ConnectTimeout={SSH_CONNECT_TIMEOUT_SECS}"),
            "-o", &format!("ServerAliveInterval={SSH_SERVER_ALIVE_INTERVAL}"),
            "-o", &format!("ServerAliveCountMax={SSH_SERVER_ALIVE_COUNT_MAX}"),
            "-o", "StrictHostKeyChecking=accept-new", "-o", "LogLevel=ERROR",
            "-L", &forward_spec,
            &format!("{ssh_user}@{}", target.ssh_host.trim()),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| CoreError::new("TUNNEL_ERR", format!("无法启动 SSH 隧道进程: {e}"), None))?;

        let deadline = Instant::now() + Duration::from_millis(TUNNEL_READY_TIMEOUT_MS);
        let mut ready = false;
        while Instant::now() < deadline {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(CoreError::new("TUNNEL_ERR", format!("SSH 加密隧道异常退出 ({status})"), None));
            }
            if timeout(Duration::from_millis(250), TcpStream::connect(("127.0.0.1", local_port)))
                .await
                .is_ok_and(|r| r.is_ok())
            {
                ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
        if !ready {
            let _ = child.kill().await;
            return Err(CoreError::new("TUNNEL_TIMEOUT", "等待 SSH 加密隧道就绪超时", None));
        }

        Ok(ActiveTunnel {
            child,
            node_name: target.node_name.clone(),
            local_port,
            remote_port,
            secret: target.secret.clone(),
        })
    }

    pub async fn ensure_tunnel(&self, target: TunnelTarget) -> Result<TunnelInfo, CoreError> {
        let mut guard = self.tunnels.lock().await;
        let alive = match guard.get_mut(&target.node_id) {
            Some(t) => !matches!(t.child.try_wait(), Ok(Some(_))),
            None => false,
        };
        if !alive {
            if let Some(mut dead) = guard.remove(&target.node_id) {
                let _ = dead.child.kill().await;
            }
            let fresh = Self::spawn_tunnel(&target).await?;
            let info = TunnelInfo {
                node_id: target.node_id.clone(),
                node_name: fresh.node_name.clone(),
                local_port: fresh.local_port,
                remote_port: fresh.remote_port,
            };
            guard.insert(target.node_id, fresh);
            Ok(info)
        } else {
            let t = guard.get(&target.node_id).expect("alive tunnel");
            Ok(TunnelInfo {
                node_id: target.node_id,
                node_name: t.node_name.clone(),
                local_port: t.local_port,
                remote_port: t.remote_port,
            })
        }
    }

    pub async fn poll_panel(&self, node_id: &str, include_rules: bool) -> Result<Value, CoreError> {
        let (local_port, remote_port, secret, node_name) = {
            let guard = self.tunnels.lock().await;
            let Some(t) = guard.get(node_id) else {
                return Err(CoreError::new("TUNNEL_CLOSED", "远端面板隧道未启动或已关闭", None));
            };
            (t.local_port, t.remote_port, t.secret.clone(), t.node_name.clone())
        };
        let base = format!("http://127.0.0.1:{local_port}");
        let get_json = |path: &str| {
            let mut req = self.http.get(format!("{base}{path}"));
            if !secret.is_empty() {
                req = req.header("Authorization", format!("Bearer {secret}"));
            }
            async move {
                req.send()
                    .await
                    .ok()
                    .filter(|r| r.status().is_success())
                    .map(|r| async move { r.json::<Value>().await.ok() })
            }
        };

        let ver = match get_json("/version").await {
            Some(fut) => fut.await.unwrap_or(Value::Null),
            None => Value::Null,
        };
        let conns = match get_json("/connections").await {
            Some(fut) => fut.await.unwrap_or(Value::Null),
            None => Value::Null,
        };
        let rules = if include_rules {
            match get_json("/rules").await {
                Some(fut) => fut.await.unwrap_or(Value::Null),
                None => Value::Null,
            }
        } else {
            Value::Null
        };

        Ok(json!({
            "ok": true,
            "nodeId": node_id,
            "nodeName": node_name,
            "localPort": local_port,
            "remotePort": remote_port,
            "version": ver,
            "connections": conns,
            "rules": rules,
        }))
    }

    pub async fn close_panel_conn(&self, node_id: &str, conn_id: &str) -> Result<Value, CoreError> {
        let (local_port, secret) = {
            let guard = self.tunnels.lock().await;
            let Some(t) = guard.get(node_id) else {
                return Err(CoreError::new("TUNNEL_CLOSED", "隧道未启动", None));
            };
            (t.local_port, t.secret.clone())
        };
        let url = format!("http://127.0.0.1:{local_port}/connections/{conn_id}");
        let mut req = self.http.delete(url);
        if !secret.is_empty() {
            req = req.header("Authorization", format!("Bearer {secret}"));
        }
        let resp = req
            .send()
            .await
            .map_err(|e| CoreError::new("TUNNEL_ERR", format!("断开连接失败: {e}"), None))?;
        Ok(json!({ "ok": resp.status().is_success() }))
    }

    pub async fn close_node(&self, node_id: &str) {
        let mut guard = self.tunnels.lock().await;
        if let Some(mut t) = guard.remove(node_id) {
            let _ = t.child.kill().await;
        }
    }

    pub async fn close_all(&self) {
        let mut guard = self.tunnels.lock().await;
        for (_, mut t) in guard.drain() {
            let _ = t.child.kill().await;
        }
    }
}
