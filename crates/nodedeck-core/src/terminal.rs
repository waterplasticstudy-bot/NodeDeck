//! 零 Tauri 跨平台原生 PTY 交互终端管理（带 64KB 有界帧合并背压，防止高吞吐洪峰冻结界面）

use crate::ssh_client::validate_ssh_fields;
use crate::config_store::{get_ssh_bin, resolve_key_path};
use nodedeck_domain::constants::{
    DEFAULT_SSH_USER,
    PTY_CHANNEL_CAPACITY, PTY_COALESCE_MAX_BYTES, SSH_CONNECT_TIMEOUT_SECS,
    SSH_SERVER_ALIVE_COUNT_MAX, SSH_SERVER_ALIVE_INTERVAL,
};
use nodedeck_domain::model::CoreError;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase", tag = "type", rename_all_fields = "camelCase")]
pub enum PtyEvent {
    Data { session_id: String, bytes: Vec<u8> },
    Exit { session_id: String },
}

pub struct PtyTarget {
    pub node_id: String,
    pub node_name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub key_path: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PtySessionInfo {
    pub session_id: String,
    pub node_id: String,
    pub node_name: String,
    pub host: String,
    pub port: u16,
}

struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn portable_pty::ChildKiller + Send + Sync>,
}

pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, PtySession>>>,
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn open_session(
        &self,
        target: PtyTarget,
        cols: u16,
        rows: u16,
    ) -> Result<(PtySessionInfo, mpsc::Receiver<PtyEvent>), CoreError> {
        let host = target.host.trim();
        if host.is_empty() || target.port == 0 {
            return Err(CoreError::validation("目标节点尚未配置公网 IP 或 SSH 端口"));
        }
        let user = if target.user.trim().is_empty() { DEFAULT_SSH_USER } else { target.user.trim() };
        validate_ssh_fields(host, target.port, user, &target.key_path)?;
        let key_file = resolve_key_path(&target.key_path);
        if key_file.as_os_str().is_empty() || !key_file.exists() {
            return Err(CoreError::new(
                "NO_SSH_KEY",
                format!("未找到 SSH 私钥文件: {}", key_file.display()),
                None,
            ));
        }

        let mut cmd = CommandBuilder::new(get_ssh_bin());
        cmd.args([
            "-tt", "-i", &key_file.to_string_lossy(), "-p", &target.port.to_string(),
            "-o", "BatchMode=yes",
            "-o", &format!("ConnectTimeout={SSH_CONNECT_TIMEOUT_SECS}"),
            "-o", &format!("ServerAliveInterval={SSH_SERVER_ALIVE_INTERVAL}"),
            "-o", &format!("ServerAliveCountMax={SSH_SERVER_ALIVE_COUNT_MAX}"),
            "-o", "StrictHostKeyChecking=accept-new",
            "-o", "LogLevel=ERROR",
            &format!("{user}@{host}"),
        ]);
        cmd.env("TERM", "xterm-256color");

        let (session_id, rx) = self.spawn_command(cmd, cols, rows)?;
        Ok((
            PtySessionInfo {
                session_id,
                node_id: target.node_id,
                node_name: target.node_name,
                host: host.to_string(),
                port: target.port,
            },
            rx,
        ))
    }

    /// 通用伪终端启动器（同时供 SSH 与本地高吞吐压测复用）
    pub fn spawn_command(
        &self,
        cmd: CommandBuilder,
        cols: u16,
        rows: u16,
    ) -> Result<(String, mpsc::Receiver<PtyEvent>), CoreError> {
        let pty_system = native_pty_system();
        let size = PtySize {
            rows: rows.clamp(10, 200),
            cols: cols.clamp(40, 400),
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = pty_system
            .openpty(size)
            .map_err(|e| CoreError::new("PTY_ERR", format!("创建本地伪终端失败: {e}"), None))?;
        let mut child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| CoreError::new("PTY_ERR", format!("启动伪终端进程失败: {e}"), None))?;
        drop(pair.slave);
        let killer = child.clone_killer();

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| CoreError::new("PTY_ERR", format!("无法读取伪终端输出流: {e}"), None))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| CoreError::new("PTY_ERR", format!("无法获取伪终端输入流: {e}"), None))?;

        let session_id = format!("pty_{}", &Uuid::new_v4().simple().to_string()[..12]);
        {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            map.insert(
                session_id.clone(),
                PtySession {
                    master: pair.master,
                    writer,
                    killer,
                },
            );
        }

        // Windows ConPTY 在子进程退出后若仍持有 master/writer 句柄不会自动 EOF，需独立等待子进程退出后回收句柄
        let wait_sid = session_id.clone();
        let wait_map = Arc::clone(&self.sessions);
        std::thread::spawn(move || {
            let _ = child.wait();
            std::thread::sleep(Duration::from_millis(30));
            if let Ok(mut map) = wait_map.lock() {
                map.remove(&wait_sid);
            }
        });

        let (tx, rx) = mpsc::channel(PTY_CHANNEL_CAPACITY);
        let sid = session_id.clone();
        let map_clone = Arc::clone(&self.sessions);
        std::thread::spawn(move || {
            let mut raw = [0u8; 8192];
            let mut batch = Vec::with_capacity(16_384);
            let mut last_flush = Instant::now();
            loop {
                match reader.read(&mut raw) {
                    Ok(0) => break,
                    Ok(n) => {
                        batch.extend_from_slice(&raw[..n]);
                        if batch.len() >= PTY_COALESCE_MAX_BYTES
                            || last_flush.elapsed() >= Duration::from_millis(8)
                            || n < raw.len()
                        {
                            let chunk = std::mem::take(&mut batch);
                            last_flush = Instant::now();
                            if tx.blocking_send(PtyEvent::Data { session_id: sid.clone(), bytes: chunk }).is_err() {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            if !batch.is_empty() {
                let _ = tx.blocking_send(PtyEvent::Data { session_id: sid.clone(), bytes: batch });
            }
            if let Ok(mut map) = map_clone.lock() {
                if let Some(mut sess) = map.remove(&sid) {
                    let _ = sess.killer.kill();
                }
            }
            let _ = tx.blocking_send(PtyEvent::Exit { session_id: sid });
        });

        Ok((session_id, rx))
    }

    pub fn write(&self, session_id: &str, data: &[u8]) -> Result<(), CoreError> {
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let Some(sess) = map.get_mut(session_id) else {
            return Err(CoreError::new("PTY_CLOSED", "终端会话已关闭", None));
        };
        sess.writer
            .write_all(data)
            .map_err(|e| CoreError::new("PTY_WRITE_ERR", format!("写入终端失败: {e}"), None))?;
        let _ = sess.writer.flush();
        Ok(())
    }

    pub fn resize(&self, session_id: &str, cols: u16, rows: u16) {
        let map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(sess) = map.get(session_id) {
            let _ = sess.master.resize(PtySize {
                rows: rows.clamp(10, 200),
                cols: cols.clamp(40, 400),
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }

    pub fn close(&self, session_id: &str) {
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut sess) = map.remove(session_id) {
            let _ = sess.killer.kill();
        }
    }

    pub fn close_all(&self) {
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        for (_, mut sess) in map.drain() {
            let _ = sess.killer.kill();
        }
    }
}
