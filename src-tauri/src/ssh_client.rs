//! 持久加密 SSH 长连接 JSON-RPC 客户端与免密向导

use crate::config::{get_ssh_bin, get_ssh_keygen_bin, load_config, resolve_key_path};
#[cfg(target_os = "windows")]
use crate::constants::CREATE_NO_WINDOW;
use crate::constants::{
    SSH_CONNECT_TIMEOUT_SECS, SSH_HANDSHAKE_TIMEOUT_MS, SSH_KEY_COMMENT, SSH_QUICK_FILL_TIMEOUT_MS,
    SSH_SERVER_ALIVE_COUNT_MAX, SSH_SERVER_ALIVE_INTERVAL, SSH_STDERR_MAX_LEN, SSH_USER_PATTERN,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;

/// 编译期静态内嵌独立远端 Python RPC 守护脚本（零远端落盘）
const REMOTE_AGENT_PY: &str = include_str!("../assets/remote_agent.py");

#[derive(Debug, Clone, Serialize)]
pub struct SshError {
    pub code: String,
    pub error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

impl SshError {
    pub fn new(code: &str, error: impl Into<String>, raw: Option<String>) -> Self {
        Self {
            code: code.to_string(),
            error: error.into(),
            raw,
        }
    }
}

struct ActiveSession {
    child: Child,
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
    stderr_buf: Arc<StdMutex<String>>,
    seq: u64,
    target: SshTarget,
}

impl ActiveSession {
    fn stderr_snapshot(&self) -> String {
        self.stderr_buf
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshTarget {
    pub node_id: String,
    pub host: String,
    pub ssh_port: u16,
    pub user: String,
    pub key_path: String,
}

impl SshTarget {
    pub fn primary_from_config() -> Self {
        let cfg = load_config();
        Self {
            node_id: "vps_main".to_string(),
            host: cfg.host,
            ssh_port: cfg.ssh_port,
            user: cfg.user,
            key_path: cfg.key_path,
        }
    }
}

/// SSH 目标只允许 IP 或 DNS 主机名，禁止空白、选项与 shell 元字符。
pub fn validate_ssh_target(target: &SshTarget) -> Result<(), SshError> {
    let host = target.host.as_str();
    let valid_ip = host.parse::<std::net::IpAddr>().is_ok();
    let numeric_dotted = host.contains('.')
        && host
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.');
    let valid_dns = !numeric_dotted
        && !host.is_empty()
        && host.len() <= 253
        && host.is_ascii()
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    if !valid_ip && !valid_dns {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "服务器地址必须是合法 IP 或主机名，不能包含空白或命令字符",
            None,
        ));
    }
    if !regex::Regex::new(SSH_USER_PATTERN)
        .expect("static SSH user regex")
        .is_match(&target.user)
    {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "SSH 用户名仅允许 1–32 位字母、数字、点、下划线和短横线",
            None,
        ));
    }
    if target.ssh_port == 0 {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "SSH 端口必须在 1–65535 之间",
            None,
        ));
    }
    if target.key_path.trim().is_empty() || target.key_path.chars().any(|ch| ch.is_control()) {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "SSH 私钥路径为空或包含控制字符",
            None,
        ));
    }
    Ok(())
}

/// 单次只读探测，固定脚本经 stdin 传入，所有 SSH 参数使用独立 argv。
pub async fn probe_ssh_target_quick_fill(target: &SshTarget) -> Result<Value, SshError> {
    let script = r#"set -eu
printf 'os\t%s\narch\t%s\n' "$(uname -s)" "$(uname -m)"
if [ -r /etc/os-release ]; then . /etc/os-release; printf 'os\t%s\n' "${PRETTY_NAME:-${ID:-Linux}}"; fi
if command -v sing-box >/dev/null 2>&1; then printf 'singboxVersion\t%s\n' "$(sing-box version 2>/dev/null | head -n 1)"; fi
for path in /etc/sing-box/config.json /usr/local/etc/sing-box/config.json; do
  if [ -r "$path" ]; then
    printf 'singboxConfigPath\t%s\n' "$path"
    if command -v python3 >/dev/null 2>&1; then
      python3 - "$path" <<'PYPROBE'
import json,sys
try:
    with open(sys.argv[1], encoding='utf-8') as handle:
        config=json.load(handle)
    inbound=next((item for item in config.get('inbounds', []) if item.get('type') not in ('direct','tun') and item.get('listen_port')), {})
    print('servicePort\t'+str(inbound.get('listen_port',0)))
    tls=inbound.get('tls') or {}
    print('sni\t'+str(tls.get('server_name','')))
except (ValueError,OSError):
    pass
PYPROBE
    else
      port=$(sed -n 's/.*"listen_port"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$path" | head -n 1)
      printf 'servicePort\t%s\n' "$port"
      sni=$(sed -n 's/.*"server_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$path" | head -n 1)
      printf 'sni\t%s\n' "$sni"
    fi
    break
  fi
done
if [ -r /etc/sing-box/reality_public_key ]; then printf 'realityPublicKey\t%s\n' "$(head -n 1 /etc/sing-box/reality_public_key)"; fi
"#;
    let stdout = exec_ssh_script(target, script, SSH_QUICK_FILL_TIMEOUT_MS).await?;
    let mut data = serde_json::Map::new();
    for line in stdout.lines() {
        if let Some((key, value)) = line.split_once('\t') {
            if key == "servicePort" {
                if let Ok(port) = value.parse::<u16>() {
                    if port > 0 {
                        data.insert(key.to_string(), json!(port));
                    }
                }
            } else if matches!(
                key,
                "os" | "arch" | "singboxVersion" | "singboxConfigPath" | "sni" | "realityPublicKey"
            ) {
                data.insert(key.to_string(), json!(value));
            }
        }
    }
    Ok(Value::Object(data))
}

/// 固定 POSIX 脚本通过标准输入发送，参数使用独立 argv；不记录脚本内容。
pub(crate) async fn exec_ssh_script(
    target: &SshTarget,
    script: &str,
    timeout_ms: u64,
) -> Result<String, SshError> {
    validate_ssh_target(target)?;
    let key_path = resolve_key_path(&target.key_path);
    if !key_path.is_file() {
        return Err(SshError::new(
            "NO_SSH_KEY",
            "未找到 SSH 私钥，请先配置 SSH 免密",
            None,
        ));
    }
    let mut command = Command::new(get_ssh_bin());
    command
        .args(["-T", "-i"])
        .arg(key_path)
        .args([
            "-p",
            &target.ssh_port.to_string(),
            "-l",
            &target.user,
            "-o",
            "BatchMode=yes",
            "-o",
            &format!("ConnectTimeout={SSH_CONNECT_TIMEOUT_SECS}"),
            "-o",
            "StrictHostKeyChecking=accept-new",
            "--",
            &target.host,
            "sh -s",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(target_os = "windows")]
    command.creation_flags(CREATE_NO_WINDOW);
    let output = timeout(Duration::from_millis(timeout_ms), async {
        let mut child = command.spawn().map_err(|error| {
            SshError::new("SSH_ERROR", format!("启动 SSH 探测失败：{error}"), None)
        })?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| SshError::new("SSH_ERROR", "无法打开 SSH 探测输入", None))?;
        // 大配置和 PEM 可能超过管道容量。并发排空 stdout/stderr，避免远端提前退出时互锁。
        let write = async move {
            stdin.write_all(script.as_bytes()).await?;
            stdin.shutdown().await
        };
        let (sent, output) = tokio::join!(write, child.wait_with_output());
        let output = output
            .map_err(|err| SshError::new("SSH_ERROR", format!("读取 SSH 输出失败：{err}"), None))?;
        if output.status.success() && sent.is_err() {
            return Err(SshError::new("SSH_ERROR", "SSH 标准输入发送不完整", None));
        }
        Ok(output)
    })
    .await
    .map_err(|_| {
        SshError::new(
            "SSH_TIMEOUT",
            "SSH 操作超时，请检查连接与远端服务状态",
            None,
        )
    })??;
    if !output.status.success() {
        return Err(PersistentSshClient::classify_error(
            &String::from_utf8_lossy(&output.stderr),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub struct PersistentSshClient {
    sessions: Mutex<HashMap<String, Arc<Mutex<Option<ActiveSession>>>>>,
}

impl PersistentSshClient {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    async fn slot_for(&self, node_id: &str) -> Arc<Mutex<Option<ActiveSession>>> {
        let mut map = self.sessions.lock().await;
        map.entry(node_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(None)))
            .clone()
    }

    /// 主动重置并终止全部 SSH 长连接通道（应用退出时调用）
    pub async fn reset(&self) {
        let slots: Vec<Arc<Mutex<Option<ActiveSession>>>> = {
            let mut map = self.sessions.lock().await;
            map.drain().map(|(_, v)| v).collect()
        };
        for slot in slots {
            let mut guard = slot.lock().await;
            if let Some(mut sess) = guard.take() {
                let _ = sess.child.kill().await;
            }
        }
    }

    /// 仅重置指定 VPS 节点的 SSH 长连接（节点配置变更时调用）
    pub async fn reset_node(&self, node_id: &str) {
        let slot = {
            let mut map = self.sessions.lock().await;
            map.remove(node_id)
        };
        if let Some(slot) = slot {
            let mut guard = slot.lock().await;
            if let Some(mut sess) = guard.take() {
                let _ = sess.child.kill().await;
            }
        }
    }

    /// 重置全部扩展独立 VPS（非 vps_main）的 SSH 长连接
    pub async fn reset_non_main(&self) {
        let slots: Vec<Arc<Mutex<Option<ActiveSession>>>> = {
            let mut map = self.sessions.lock().await;
            let keys: Vec<String> = map
                .keys()
                .filter(|k| k.as_str() != "vps_main")
                .cloned()
                .collect();
            keys.into_iter().filter_map(|k| map.remove(&k)).collect()
        };
        for slot in slots {
            let mut guard = slot.lock().await;
            if let Some(mut sess) = guard.take() {
                let _ = sess.child.kill().await;
            }
        }
    }

    fn classify_error(raw_msg: &str) -> SshError {
        let msg = raw_msg.trim();
        let lower = msg.to_ascii_lowercase();
        if lower.contains("python3: not found") || lower.contains("python3: command not found") {
            return SshError::new(
                "NO_PYTHON3",
                "远端 VPS 未安装 python3，将自动切换至轻量 POSIX 视图",
                Some(msg.to_string()),
            );
        }
        if lower.contains("permission denied") {
            return SshError::new(
                "AUTH_FAILED",
                "SSH 免密认证失败，请在「本机配置」中点击「一键配置 SSH 免密向导」上传公钥",
                Some(msg.to_string()),
            );
        }
        if lower.contains("timed out") || lower.contains("etimedout") {
            return SshError::new(
                "SSH_TIMEOUT",
                "连接目标 VPS 超时，请检查本机网络或代理状态",
                Some(msg.to_string()),
            );
        }
        if lower.contains("connection refused") {
            return SshError::new(
                "SSH_REFUSED",
                "SSH 连接被拒绝，请检查服务器 IP 与 SSH 端口是否正确",
                Some(msg.to_string()),
            );
        }
        SshError::new(
            "SSH_ERROR",
            if msg.is_empty() {
                "SSH 长连接已断开"
            } else {
                msg
            },
            if msg.is_empty() {
                None
            } else {
                Some(msg.to_string())
            },
        )
    }

    async fn connect_fresh(target: &SshTarget) -> Result<ActiveSession, SshError> {
        let host = &target.host;
        let key_file = resolve_key_path(&target.key_path);
        if key_file.as_os_str().is_empty() || !key_file.exists() {
            return Err(SshError::new(
                "NO_SSH_KEY",
                format!(
                    "未找到 SSH 私钥文件（{}），请在「本机配置」中点击「一键配置 SSH 免密向导」",
                    key_file.display()
                ),
                None,
            ));
        }

        let user = &target.user;

        let mut cmd = Command::new(get_ssh_bin());
        cmd.args([
            "-T",
            "-i",
            &key_file.to_string_lossy(),
            "-p",
            &target.ssh_port.to_string(),
            "-o",
            "BatchMode=yes",
            "-o",
            &format!("ConnectTimeout={SSH_CONNECT_TIMEOUT_SECS}"),
            "-o",
            &format!("ServerAliveInterval={SSH_SERVER_ALIVE_INTERVAL}"),
            "-o",
            &format!("ServerAliveCountMax={SSH_SERVER_ALIVE_COUNT_MAX}"),
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            "LogLevel=ERROR",
            "--",
            &format!("{user}@{host}"),
            r#"python3 -u -c "import base64,sys;exec(base64.b64decode(sys.stdin.readline().strip()))""#,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| SshError::new("SSH_ERROR", format!("无法启动 ssh 进程: {e}"), None))?;

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| SshError::new("SSH_ERROR", "无法获取 SSH stdin 管道", None))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| SshError::new("SSH_ERROR", "无法获取 SSH stdout 管道", None))?;
        let mut stderr = child
            .stderr
            .take()
            .ok_or_else(|| SshError::new("SSH_ERROR", "无法获取 SSH stderr 管道", None))?;

        let stderr_buf = Arc::new(StdMutex::new(String::new()));
        let stderr_clone = Arc::clone(&stderr_buf);
        tokio::spawn(async move {
            let mut chunk = [0u8; 1024];
            while let Ok(n) = stderr.read(&mut chunk).await {
                if n == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&chunk[..n]);
                if let Ok(mut buf) = stderr_clone.lock() {
                    buf.push_str(&text);
                    if buf.len() > SSH_STDERR_MAX_LEN {
                        let excess = buf.len() - SSH_STDERR_MAX_LEN;
                        let cut_byte = buf
                            .char_indices()
                            .find(|&(idx, _)| idx >= excess)
                            .map(|(idx, _)| idx)
                            .unwrap_or(buf.len());
                        buf.drain(..cut_byte);
                    }
                }
            }
        });

        let script_lf = REMOTE_AGENT_PY.replace('\r', "");
        let payload = format!("{}\n", B64.encode(script_lf.as_bytes()));
        if let Err(e) = stdin.write_all(payload.as_bytes()).await {
            let _ = child.kill().await;
            return Err(SshError::new(
                "SSH_ERROR",
                format!("向远端推送守护脚本失败: {e}"),
                None,
            ));
        }
        let _ = stdin.flush().await;

        let mut reader = BufReader::new(stdout);
        let handshake = timeout(Duration::from_millis(SSH_HANDSHAKE_TIMEOUT_MS), async {
            let mut line = String::new();
            loop {
                line.clear();
                let n = reader.read_line(&mut line).await?;
                if n == 0 {
                    return Ok::<bool, std::io::Error>(false);
                }
                if let Ok(val) = serde_json::from_str::<Value>(line.trim()) {
                    if val.get("ready").and_then(Value::as_bool) == Some(true) {
                        return Ok(true);
                    }
                }
            }
        })
        .await;

        match handshake {
            Ok(Ok(true)) => Ok(ActiveSession {
                child,
                stdin,
                reader,
                stderr_buf,
                seq: 0,
                target: target.clone(),
            }),
            Ok(Ok(false)) => {
                let _ = child.kill().await;
                tokio::time::sleep(Duration::from_millis(60)).await;
                let err_text = stderr_buf.lock().map(|s| s.clone()).unwrap_or_default();
                Err(Self::classify_error(&err_text))
            }
            Ok(Err(e)) => {
                let _ = child.kill().await;
                Err(SshError::new(
                    "SSH_ERROR",
                    format!("读取 SSH 握手失败: {e}"),
                    None,
                ))
            }
            Err(_) => {
                let _ = child.kill().await;
                Err(SshError::new(
                    "SSH_TIMEOUT",
                    "SSH 长连接握手超时，请检查网络或代理状态",
                    None,
                ))
            }
        }
    }

    fn is_idempotent_read_op(op: &str) -> bool {
        matches!(
            op,
            "ping"
                | "overview"
                | "users"
                | "audit"
                | "logs"
                | "ipcheck"
                | "sb_config"
                | "clash_info"
        )
    }

    /// 向主 VPS 执行远端 JSON-RPC 调用（兼容既有调用点）
    pub async fn call(
        &self,
        op: &str,
        params: Value,
        timeout_ms: u64,
    ) -> Result<(Value, u64), SshError> {
        let target = SshTarget::primary_from_config();
        self.call_target(&target, op, params, timeout_ms).await
    }

    /// 按目标 VPS（主 VPS 或任意扩展独立 VPS）串行执行远端 JSON-RPC 调用，独立维持持久长连接
    pub async fn call_target(
        &self,
        target: &SshTarget,
        op: &str,
        params: Value,
        timeout_ms: u64,
    ) -> Result<(Value, u64), SshError> {
        enum CallIoErr {
            WriteFailed(std::io::Error),
            ReadFailed(std::io::Error),
        }

        validate_ssh_target(target)?;
        let slot = self.slot_for(&target.node_id).await;
        let mut guard = slot.lock().await;
        // 保存配置与异步 reset 之间也必须按完整目标匹配，防止新目标复用旧主机连接。
        if guard
            .as_ref()
            .is_some_and(|session| session.target != *target)
        {
            if let Some(mut stale) = guard.take() {
                let _ = stale.child.kill().await;
            }
        }
        let is_read = Self::is_idempotent_read_op(op);

        for attempt in 0..2u8 {
            // 若旧长连接子进程已退出（如切代理被踢断），发送前直接清理重建，读写操作均受益
            if let Some(sess) = guard.as_mut() {
                if matches!(sess.child.try_wait(), Ok(Some(_))) {
                    if let Some(mut dead) = guard.take() {
                        let _ = dead.child.kill().await;
                    }
                }
            }

            let reused = guard.is_some();
            if guard.is_none() {
                *guard = Some(Self::connect_fresh(target).await?);
            }

            let sess = guard.as_mut().expect("session initialized");
            sess.seq += 1;
            let req_id = sess.seq;
            let req_line = format!("{}\n", json!({ "id": req_id, "op": op, "params": params }));
            let started = Instant::now();

            let io_result = timeout(Duration::from_millis(timeout_ms), async {
                sess.stdin
                    .write_all(req_line.as_bytes())
                    .await
                    .map_err(CallIoErr::WriteFailed)?;
                sess.stdin.flush().await.map_err(CallIoErr::WriteFailed)?;
                let mut line = String::new();
                loop {
                    line.clear();
                    let n = sess
                        .reader
                        .read_line(&mut line)
                        .await
                        .map_err(CallIoErr::ReadFailed)?;
                    if n == 0 {
                        return Ok::<Option<Value>, CallIoErr>(None);
                    }
                    if let Ok(val) = serde_json::from_str::<Value>(line.trim()) {
                        if val.get("id").and_then(Value::as_u64) == Some(req_id) {
                            return Ok(Some(val));
                        }
                    }
                }
            })
            .await;

            let elapsed_ms = started.elapsed().as_millis() as u64;
            match io_result {
                Ok(Ok(Some(msg))) => {
                    if msg.get("ok").and_then(Value::as_bool) == Some(true) {
                        return Ok((
                            msg.get("result").cloned().unwrap_or(Value::Null),
                            elapsed_ms,
                        ));
                    } else {
                        let err_str = msg
                            .get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("远端执行失败");
                        return Err(SshError::new("REMOTE_ERROR", err_str, None));
                    }
                }
                Ok(Ok(None)) => {
                    let stderr_text = sess.stderr_snapshot();
                    if let Some(mut dead) = guard.take() {
                        let _ = dead.child.kill().await;
                    }
                    let classified = Self::classify_error(&stderr_text);
                    if attempt == 0
                        && is_read
                        && classified.code != "AUTH_FAILED"
                        && classified.code != "NO_PYTHON3"
                    {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                    return Err(classified);
                }
                Ok(Err(CallIoErr::WriteFailed(e))) => {
                    if let Some(mut dead) = guard.take() {
                        let _ = dead.child.kill().await;
                    }
                    if attempt == 0 && reused {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                    return Err(SshError::new(
                        "SSH_ERROR",
                        format!("SSH 发送异常，已重置连接: {e}"),
                        None,
                    ));
                }
                Ok(Err(CallIoErr::ReadFailed(e))) => {
                    if let Some(mut dead) = guard.take() {
                        let _ = dead.child.kill().await;
                    }
                    if attempt == 0 && is_read {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                    return Err(SshError::new(
                        "SSH_ERROR",
                        format!("SSH 通信异常，已重置连接: {e}"),
                        None,
                    ));
                }
                Err(_) => {
                    if let Some(mut dead) = guard.take() {
                        let _ = dead.child.kill().await;
                    }
                    // 旧复用连接遇到半开僵尸 TCP（切代理常见），对只读操作自动静默重建重试 1 次
                    if attempt == 0 && reused && is_read {
                        tokio::time::sleep(Duration::from_millis(180)).await;
                        continue;
                    }
                    return Err(SshError::new(
                        "SSH_TIMEOUT",
                        "远端响应超时，已自动重置长连接，请重试",
                        None,
                    ));
                }
            }
        }

        Err(SshError::new("SSH_ERROR", "SSH 长连接重连失败", None))
    }
}

/// 一键启动交互式 SSH 免密配置向导（自动生成 Ed25519 密钥并打开交互终端输入 1 次 root 密码上传公钥）
pub fn launch_ssh_key_wizard(target: SshTarget) -> Result<String, SshError> {
    validate_ssh_target(&target)?;
    let host = target.host.as_str();
    let user = target.user.as_str();
    let key_path = resolve_key_path(&target.key_path);
    if key_path.is_dir() {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "私钥路径不能是目录",
            None,
        ));
    }
    if let Some(parent) = key_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| SshError::new("IO_ERROR", format!("创建 .ssh 目录失败: {e}"), None))?;
    }

    // 若本机尚未生成专用私钥，先静默生成 Ed25519 密钥
    if !key_path.exists() {
        let mut kg = std::process::Command::new(get_ssh_keygen_bin());
        kg.args([
            "-t",
            "ed25519",
            "-f",
            &key_path.to_string_lossy(),
            "-N",
            "",
            "-C",
            SSH_KEY_COMMENT,
        ]);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            kg.creation_flags(CREATE_NO_WINDOW);
        }
        let status = kg.status().map_err(|e| {
            SshError::new("SSH_KEYGEN_ERR", format!("执行 ssh-keygen 失败: {e}"), None)
        })?;
        if !status.success() {
            return Err(SshError::new(
                "SSH_KEYGEN_ERR",
                "生成 Ed25519 密钥失败",
                None,
            ));
        }
    }

    let pub_path = format!("{}.pub", key_path.to_string_lossy());
    let pub_key = fs::read_to_string(&pub_path)
        .map_err(|e| SshError::new("NO_SSH_KEY", format!("读取公钥文件失败: {e}"), None))?;
    let pub_b64 = B64.encode(pub_key.trim().as_bytes());

    // 仅幂等安装当前账户公钥，保留管理员现有 sshd 策略。
    let install_script = format!(
        "set -eu\numask 077\nmkdir -p ~/.ssh\nchmod 700 ~/.ssh\ntouch ~/.ssh/authorized_keys\nchmod 600 ~/.ssh/authorized_keys\nPUBKEY=$(printf %s {pub_b64} | base64 -d)\ngrep -qxF \"$PUBKEY\" ~/.ssh/authorized_keys || printf '%s\\n' \"$PUBKEY\" >> ~/.ssh/authorized_keys\n"
    );
    // 固定命令仅含 Base64 字母，避免 Windows PowerShell 5 原生参数引号重写。
    let remote_cmd = format!(
        "printf %s {} | base64 -d | sh",
        B64.encode(install_script.as_bytes())
    );

    #[cfg(target_os = "windows")]
    {
        let ssh_bin = get_ssh_bin().replace('\'', "''");
        let ps_script = format!(
            "$Host.UI.RawUI.WindowTitle = 'NodeDeck SSH 免密配置向导'; \
             Write-Host '正在上传公钥至 {user}@{host}:{}' -ForegroundColor Cyan; \
             Write-Host '请按提示输入服务器密码，完成后将显示执行结果' -ForegroundColor Yellow; \
             & '{ssh_bin}' -p {} -o StrictHostKeyChecking=accept-new -- '{user}@{host}' '{remote_cmd}'; \
             $resultCode = $LASTEXITCODE; \
             if ($resultCode -eq 0) {{ Write-Host 'SSH 公钥安装成功，可返回面板测试免密连接' -ForegroundColor Green }} \
             else {{ Write-Host ('SSH 公钥安装失败，退出码 ' + $resultCode + '，请检查上方错误并重试') -ForegroundColor Red }}; \
             Read-Host '按回车关闭此窗口'; exit $resultCode",
            target.ssh_port, target.ssh_port
        );
        let encoded_script = B64.encode(
            ps_script
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        );

        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-EncodedCommand", &encoded_script])
            .spawn()
            .map_err(|e| SshError::new("LAUNCH_ERR", format!("拉起配置窗口失败: {e}"), None))?;

        Ok(
            "已弹出 SSH 免密配置终端，按提示输入 1 次密码后回到面板点击「测试免密连接」即可"
                .to_string(),
        )
    }

    #[cfg(target_os = "macos")]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let script_body = build_macos_wizard_script(&target, &get_ssh_bin(), &remote_cmd);
        let wizard_path = std::env::temp_dir().join(format!(
            "nodedeck-ssh-wizard-{}.command",
            uuid::Uuid::new_v4()
        ));
        let mut script_file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(&wizard_path)
            .map_err(|error| {
                SshError::new(
                    "IO_ERROR",
                    format!("创建 macOS 向导脚本失败：{error}"),
                    None,
                )
            })?;
        script_file
            .write_all(script_body.as_bytes())
            .map_err(|error| {
                SshError::new(
                    "IO_ERROR",
                    format!("写入 macOS 向导脚本失败：{error}"),
                    None,
                )
            })?;
        drop(script_file);
        std::process::Command::new("open")
            .args(["-a", "Terminal"])
            .arg(&wizard_path)
            .spawn()
            .map_err(|e| SshError::new("LAUNCH_ERR", format!("拉起 macOS 终端失败: {e}"), None))?;

        Ok("已打开 macOS 终端，按提示输入 1 次密码后回到面板点击「测试免密连接」即可".to_string())
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = remote_cmd;
        Err(SshError::new(
            "UNSUPPORTED_OS",
            format!(
                "当前系统请手动在终端执行一次：ssh-copy-id -i \"{pub_path}\" -p {} {user}@{host}",
                target.ssh_port
            ),
            None,
        ))
    }
}

/// macOS 脚本生成在宿主单测中也编译，避免平台分支字段遮蔽。
#[cfg(any(target_os = "macos", test))]
fn build_macos_wizard_script(target: &SshTarget, ssh_bin: &str, remote_cmd: &str) -> String {
    let escape = |value: &str| value.replace('\'', "'\\''");
    let escaped_bin = escape(ssh_bin);
    let escaped_target = escape(&format!("{}@{}", target.user, target.host));
    let escaped_command = escape(remote_cmd);
    format!(
        "#!/bin/sh\n\
         printf 'NodeDeck SSH 免密配置向导\\n请按提示输入服务器密码\\n'\n\
         '{escaped_bin}' -p {} -o StrictHostKeyChecking=accept-new -- '{escaped_target}' '{escaped_command}'\n\
         result_code=$?\n\
         if [ \"$result_code\" -eq 0 ]; then printf 'SSH 公钥安装成功，可返回面板测试免密连接\\n'; else printf 'SSH 公钥安装失败，退出码 %s，请检查上方错误并重试\\n' \"$result_code\"; fi\n\
         printf '按回车关闭此窗口...'\nread -r _\nrm -f \"$0\"\nexit \"$result_code\"\n", target.ssh_port
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> SshTarget {
        SshTarget {
            node_id: "example".to_string(),
            host: "203.0.113.10".to_string(),
            ssh_port: 22,
            user: "root".to_string(),
            key_path: "example-key".to_string(),
        }
    }

    #[test]
    fn macos_script_preserves_target_port_and_reports_exit_status() {
        let mut value = target();
        value.ssh_port = 2222;
        let script = build_macos_wizard_script(
            &value,
            "/example path/ssh",
            "printf %s ZXhhbXBsZQ== | base64 -d | sh",
        );
        assert!(script.contains("-p 2222"));
        assert!(script.contains("result_code=$?"));
        assert!(script.contains("exit \"$result_code\""));
        assert!(!script.contains("PermitRootLogin"));
    }

    #[test]
    fn session_signature_changes_for_every_ssh_target_field() {
        let original = target();
        let variants = [
            SshTarget {
                host: "198.51.100.20".to_string(),
                ..original.clone()
            },
            SshTarget {
                ssh_port: 2222,
                ..original.clone()
            },
            SshTarget {
                user: "operator".to_string(),
                ..original.clone()
            },
            SshTarget {
                key_path: "other-example-key".to_string(),
                ..original.clone()
            },
        ];
        for changed in variants {
            assert_ne!(original, changed);
        }
        assert_eq!(original, original.clone());
    }

    #[test]
    fn ssh_target_accepts_safe_ip_hostname_and_port_boundaries() {
        let mut value = target();
        for host in [
            "203.0.113.10",
            "example.com",
            "vps-1.example.com",
            "::ffff:203.0.113.10",
        ] {
            value.host = host.to_string();
            for port in [1, 22, 65535] {
                value.ssh_port = port;
                assert!(validate_ssh_target(&value).is_ok());
            }
        }
    }

    #[test]
    fn ssh_target_rejects_shell_and_option_injection() {
        let mut value = target();
        for host in [
            "",
            "-oProxyCommand=bad",
            "example.com;id",
            "$(id)",
            "`id`",
            "a b",
            "a\nwhoami",
            "a'",
            "x/../y",
            "a..com",
            "999.1.1.1",
            "203.0.113.999",
            "203.0.113",
        ] {
            value.host = host.to_string();
            assert!(
                validate_ssh_target(&value).is_err(),
                "accepted host: {host}"
            );
        }
        value = target();
        for user in [
            "",
            "a b",
            "root;id",
            "$(id)",
            "root\nwhoami",
            "123456789012345678901234567890123",
        ] {
            value.user = user.to_string();
            assert!(
                validate_ssh_target(&value).is_err(),
                "accepted user: {user}"
            );
        }
        value = target();
        value.ssh_port = 0;
        assert!(validate_ssh_target(&value).is_err());
        value = target();
        value.key_path = "key\ncommand".to_string();
        assert!(validate_ssh_target(&value).is_err());
    }
}
