//! 多路复用持久 SSH JSON-RPC 客户端（消除单连接队头阻塞）与免密向导

use crate::config_store::{get_ssh_bin, get_ssh_keygen_bin, load_config, resolve_key_path};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
#[cfg(target_os = "windows")]
use nodedeck_domain::constants::CREATE_NO_WINDOW;
use nodedeck_domain::constants::{
    MAIN_VPS_NODE_ID, SSH_BACKOFF_BASE_MS, SSH_BACKOFF_MAX_MS, SSH_CONNECT_TIMEOUT_SECS,
    SSH_HANDSHAKE_TIMEOUT_MS, SSH_IDLE_SESSION_TTL_SECS, SSH_KEY_COMMENT,
    SSH_QUICK_FILL_TIMEOUT_MS, SSH_SERVER_ALIVE_COUNT_MAX, SSH_SERVER_ALIVE_INTERVAL,
    SSH_STDERR_MAX_LEN, SSH_USER_PATTERN,
};
use nodedeck_domain::model::CoreError;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{oneshot, Mutex};
use tokio::time::timeout;

/// 编译期静态内嵌并发远端 Python RPC 守护脚本（零远端落盘）
const REMOTE_AGENT_PY: &str = include_str!("../assets/remote_agent.py");

pub type SshError = CoreError;
static SSH_USER_RE: OnceLock<Regex> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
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
            node_id: MAIN_VPS_NODE_ID.to_string(),
            host: cfg.host,
            ssh_port: cfg.ssh_port,
            user: cfg.user,
            key_path: cfg.key_path,
        }
    }
}

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, SshError>>>>>;
type SessionSlot = Arc<Mutex<Option<Arc<MultiplexedSession>>>>;

/// 并发多路复用会话：写锁仅在写入 JSON 行微秒级持有，响应由后台读任务按 id 异步分发，彻底消除队头阻塞
struct MultiplexedSession {
    child: Mutex<Child>,
    stdin: Mutex<ChildStdin>,
    pending: PendingMap,
    stderr_buf: Arc<StdMutex<String>>,
    alive: Arc<AtomicBool>,
    seq: AtomicU64,
    last_used_ms: AtomicU64,
    target: SshTarget,
}

#[derive(Debug, Clone, Default)]
struct BackoffState {
    consecutive_failures: u32,
    next_allowed_ms: u64,
    terminal_code: Option<String>,
}

fn monotonic_now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

impl MultiplexedSession {
    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    fn stderr_snapshot(&self) -> String {
        self.stderr_buf.lock().map(|s| s.clone()).unwrap_or_default()
    }

    async fn kill(&self) {
        self.alive.store(false, Ordering::Release);
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
        let mut pend = self.pending.lock().await;
        for (_, tx) in pend.drain() {
            let _ = tx.send(Err(SshError::new("SSH_CLOSED", "SSH 连接已重置", None)));
        }
    }
}

/// SSH 目标白名单校验
pub fn validate_ssh_target(target: &SshTarget) -> Result<(), SshError> {
    validate_ssh_fields(&target.host, target.ssh_port, &target.user, &target.key_path)
}

pub(crate) fn validate_ssh_fields(host: &str, port: u16, user: &str, key_path: &str) -> Result<(), SshError> {
    let valid_ip = host.parse::<std::net::IpAddr>().is_ok();
    let numeric_dotted = host.contains('.') && host.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let valid_dns = !numeric_dotted
        && !host.is_empty()
        && host.len() <= 253
        && host.is_ascii()
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    if !valid_ip && !valid_dns {
        return Err(SshError::validation("服务器地址必须是合法 IP 或主机名，不能包含空白或命令字符"));
    }
    let user_re = SSH_USER_RE.get_or_init(|| Regex::new(SSH_USER_PATTERN).expect("ssh user re"));
    if user.starts_with('-') || !user_re.is_match(user) {
        return Err(SshError::validation("SSH 用户名仅允许 1–32 位字母、数字、点、下划线和短横线"));
    }
    if port == 0 {
        return Err(SshError::validation("SSH 端口必须在 1–65535 之间"));
    }
    if key_path.trim().is_empty() || key_path.chars().any(|c| c.is_control()) {
        return Err(SshError::validation("SSH 私钥路径为空或包含控制字符"));
    }
    Ok(())
}

/// 固定 POSIX 脚本通过 stdin 发送，并发排空 stdout/stderr 防死锁
pub async fn exec_ssh_script(
    target: &SshTarget,
    script: &str,
    timeout_ms: u64,
) -> Result<String, SshError> {
    validate_ssh_target(target)?;
    let key_path = resolve_key_path(&target.key_path);
    if !key_path.is_file() {
        return Err(SshError::new("NO_SSH_KEY", "未找到 SSH 私钥，请先配置 SSH 免密", None));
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

    let script_lf = script.replace('\r', "");
    let output = timeout(Duration::from_millis(timeout_ms), async {
        let mut child = command
            .spawn()
            .map_err(|e| SshError::new("SSH_ERROR", format!("启动 SSH 探测失败：{e}"), None))?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| SshError::new("SSH_ERROR", "无法打开 SSH 输入管道", None))?;
        let write = async move {
            stdin.write_all(script_lf.as_bytes()).await?;
            stdin.shutdown().await
        };
        let (sent, output) = tokio::join!(write, child.wait_with_output());
        let output = output
            .map_err(|e| SshError::new("SSH_ERROR", format!("读取 SSH 输出失败：{e}"), None))?;
        if output.status.success() && sent.is_err() {
            return Err(SshError::new("SSH_ERROR", "SSH 标准输入发送不完整", None));
        }
        Ok(output)
    })
    .await
    .map_err(|_| SshError::new("SSH_TIMEOUT", "SSH 操作超时，请检查连接与远端服务状态", None))??;

    if !output.status.success() {
        return Err(PersistentSshClient::classify_error(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub async fn probe_ssh_target_quick_fill(target: &SshTarget) -> Result<Value, SshError> {
    let script = r#"set -eu
printf 'os\t%s\narch\t%s\n' "$(uname -s)" "$(uname -m)"
if [ -r /etc/os-release ]; then . /etc/os-release; printf 'os\t%s\n' "${PRETTY_NAME:-${ID:-Linux}}"; fi
if command -v sing-box >/dev/null 2>&1; then printf 'singboxVersion\t%s\n' "$(sing-box version 2>/dev/null | head -n 1)"; fi
for path in /etc/sing-box/config.json /usr/local/etc/sing-box/config.json; do
  if [ -r "$path" ]; then
    printf 'singboxConfigPath\t%s\n' "$path"
    port=$(sed -n 's/.*"listen_port"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$path" | head -n 1)
    printf 'servicePort\t%s\n' "$port"
    sni=$(sed -n 's/.*"server_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$path" | head -n 1)
    printf 'sni\t%s\n' "$sni"
    break
  fi
done
if [ -r /etc/sing-box/reality_public_key ]; then printf 'realityPublicKey\t%s\n' "$(head -n 1 /etc/sing-box/reality_public_key)"; fi
"#;
    let stdout = exec_ssh_script(target, script, SSH_QUICK_FILL_TIMEOUT_MS).await?;
    let mut data = serde_json::Map::new();
    for line in stdout.lines() {
        if let Some((k, v)) = line.split_once('\t') {
            if k == "servicePort" {
                if let Ok(port) = v.parse::<u16>() {
                    if port > 0 {
                        data.insert(k.into(), json!(port));
                    }
                }
            } else if matches!(k, "os" | "arch" | "singboxVersion" | "singboxConfigPath" | "sni" | "realityPublicKey") && !v.is_empty() {
                data.insert(k.into(), json!(v));
            }
        }
    }
    Ok(Value::Object(data))
}

pub struct PersistentSshClient {
    sessions: Mutex<HashMap<String, SessionSlot>>,
    backoff: Mutex<HashMap<String, BackoffState>>,
}

impl Default for PersistentSshClient {
    fn default() -> Self {
        Self::new()
    }
}

impl PersistentSshClient {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            backoff: Mutex::new(HashMap::new()),
        }
    }

    async fn slot_for(&self, node_id: &str) -> Arc<Mutex<Option<Arc<MultiplexedSession>>>> {
        let mut map = self.sessions.lock().await;
        map.entry(node_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(None)))
            .clone()
    }

    pub async fn reset(&self) {
        self.backoff.lock().await.clear();
        let slots: Vec<_> = {
            let mut map = self.sessions.lock().await;
            map.drain().map(|(_, v)| v).collect()
        };
        for slot in slots {
            let mut guard = slot.lock().await;
            if let Some(sess) = guard.take() {
                sess.kill().await;
            }
        }
    }

    pub async fn reset_node(&self, node_id: &str) {
        self.backoff.lock().await.remove(node_id);
        let slot = {
            let mut map = self.sessions.lock().await;
            map.remove(node_id)
        };
        if let Some(slot) = slot {
            let mut guard = slot.lock().await;
            if let Some(sess) = guard.take() {
                sess.kill().await;
            }
        }
    }

    pub async fn reset_non_main(&self) {
        self.backoff
            .lock()
            .await
            .retain(|k, _| k.as_str() == MAIN_VPS_NODE_ID);
        let slots: Vec<_> = {
            let mut map = self.sessions.lock().await;
            let keys: Vec<String> = map.keys().filter(|k| k.as_str() != MAIN_VPS_NODE_ID).cloned().collect();
            keys.into_iter().filter_map(|k| map.remove(&k)).collect()
        };
        for slot in slots {
            let mut guard = slot.lock().await;
            if let Some(sess) = guard.take() {
                sess.kill().await;
            }
        }
    }

    /// 回收长时间空闲且无在途请求的 SSH 子进程，避免全节点巡检后长期驻留多余子进程。
    pub async fn reap_idle_sessions(&self, keep_node_ids: &HashSet<String>) {
        let now = monotonic_now_ms();
        let ttl_ms = SSH_IDLE_SESSION_TTL_SECS.saturating_mul(1000);
        let candidates: Vec<(String, SessionSlot)> = {
            let map = self.sessions.lock().await;
            map.iter()
                .filter(|(k, _)| !keep_node_ids.contains(k.as_str()))
                .map(|(k, v)| (k.clone(), Arc::clone(v)))
                .collect()
        };
        for (nid, slot) in candidates {
            if let Ok(mut guard) = slot.try_lock() {
                let should_drop = if let Some(sess) = guard.as_ref() {
                    let idle = now.saturating_sub(sess.last_used_ms.load(Ordering::Relaxed));
                    let no_pending = sess.pending.try_lock().is_ok_and(|p| p.is_empty());
                    !sess.is_alive() || (idle >= ttl_ms && no_pending)
                } else {
                    false
                };
                if should_drop {
                    if let Some(old) = guard.take() {
                        old.kill().await;
                    }
                    self.sessions.lock().await.remove(&nid);
                }
            }
        }
    }

    pub fn classify_error(raw_msg: &str) -> SshError {
        let msg = raw_msg.trim();
        let lower = msg.to_ascii_lowercase();
        if lower.contains("python3: not found") || lower.contains("python3: command not found") {
            return SshError::new("NO_PYTHON3", "远端 VPS 未安装 python3，将自动切换至轻量 POSIX 视图", Some(msg.into()));
        }
        if lower.contains("permission denied") {
            return SshError::new("AUTH_FAILED", "SSH 免密认证失败，请先配置 SSH 公钥免密登录", Some(msg.into()));
        }
        if lower.contains("timed out") || lower.contains("etimedout") {
            return SshError::new("SSH_TIMEOUT", "连接目标 VPS 超时，请检查本机网络或代理状态", Some(msg.into()));
        }
        if lower.contains("connection refused") {
            return SshError::new("SSH_REFUSED", "SSH 连接被拒绝，请检查服务器 IP 与端口", Some(msg.into()));
        }
        SshError::new(
            "SSH_ERROR",
            if msg.is_empty() { "SSH 长连接已断开" } else { msg },
            if msg.is_empty() { None } else { Some(msg.into()) },
        )
    }

    async fn connect_fresh(target: &SshTarget) -> Result<Arc<MultiplexedSession>, SshError> {
        let key_file = resolve_key_path(&target.key_path);
        if key_file.as_os_str().is_empty() || !key_file.exists() {
            return Err(SshError::new(
                "NO_SSH_KEY",
                format!("未找到 SSH 私钥文件（{}），请先配置 SSH 免密向导", key_file.display()),
                None,
            ));
        }

        let mut cmd = Command::new(get_ssh_bin());
        cmd.args([
            "-T", "-i", &key_file.to_string_lossy(), "-p", &target.ssh_port.to_string(),
            "-o", "BatchMode=yes",
            "-o", &format!("ConnectTimeout={SSH_CONNECT_TIMEOUT_SECS}"),
            "-o", &format!("ServerAliveInterval={SSH_SERVER_ALIVE_INTERVAL}"),
            "-o", &format!("ServerAliveCountMax={SSH_SERVER_ALIVE_COUNT_MAX}"),
            "-o", "StrictHostKeyChecking=accept-new",
            "-o", "LogLevel=ERROR",
            "--",
            &format!("{}@{}", target.user, target.host),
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
        let mut stdin = child.stdin.take().ok_or_else(|| SshError::new("SSH_ERROR", "无法获取 SSH stdin", None))?;
        let stdout = child.stdout.take().ok_or_else(|| SshError::new("SSH_ERROR", "无法获取 SSH stdout", None))?;
        let mut stderr = child.stderr.take().ok_or_else(|| SshError::new("SSH_ERROR", "无法获取 SSH stderr", None))?;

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
                        let cut = buf.char_indices().find(|&(i, _)| i >= excess).map(|(i, _)| i).unwrap_or(buf.len());
                        buf.drain(..cut);
                    }
                }
            }
        });

        let script_lf = REMOTE_AGENT_PY.replace('\r', "");
        let payload = format!("{}\n", B64.encode(script_lf.as_bytes()));
        if let Err(e) = stdin.write_all(payload.as_bytes()).await {
            let _ = child.kill().await;
            return Err(SshError::new("SSH_ERROR", format!("向远端推送守护脚本失败: {e}"), None));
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
            Ok(Ok(true)) => {}
            Ok(Ok(false)) => {
                let _ = child.kill().await;
                tokio::time::sleep(Duration::from_millis(60)).await;
                let err_text = stderr_buf.lock().map(|s| s.clone()).unwrap_or_default();
                return Err(Self::classify_error(&err_text));
            }
            Ok(Err(e)) => {
                let _ = child.kill().await;
                return Err(SshError::new("SSH_ERROR", format!("读取 SSH 握手失败: {e}"), None));
            }
            Err(_) => {
                let _ = child.kill().await;
                return Err(SshError::new("SSH_TIMEOUT", "SSH 长连接握手超时，请检查网络或代理状态", None));
            }
        }

        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));

        let pend_bg = Arc::clone(&pending);
        let alive_bg = Arc::clone(&alive);
        let stderr_bg = Arc::clone(&stderr_buf);
        tokio::spawn(async move {
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if let Ok(msg) = serde_json::from_str::<Value>(line.trim()) {
                            if let Some(id) = msg.get("id").and_then(Value::as_u64) {
                                let tx = pend_bg.lock().await.remove(&id);
                                if let Some(tx) = tx {
                                    let res = if msg.get("ok").and_then(Value::as_bool) == Some(true) {
                                        Ok(msg.get("result").cloned().unwrap_or(Value::Null))
                                    } else {
                                        let err = msg.get("error").and_then(Value::as_str).unwrap_or("远端执行失败");
                                        Err(SshError::new("REMOTE_ERROR", err, None))
                                    };
                                    let _ = tx.send(res);
                                }
                            }
                        }
                    }
                }
            }
            alive_bg.store(false, Ordering::Release);
            let err_text = stderr_bg.lock().map(|s| s.clone()).unwrap_or_default();
            let err = Self::classify_error(&err_text);
            let mut map = pend_bg.lock().await;
            for (_, tx) in map.drain() {
                let _ = tx.send(Err(err.clone()));
            }
        });

        Ok(Arc::new(MultiplexedSession {
            child: Mutex::new(child),
            stdin: Mutex::new(stdin),
            pending,
            stderr_buf,
            alive,
            seq: AtomicU64::new(1),
            last_used_ms: AtomicU64::new(monotonic_now_ms()),
            target: target.clone(),
        }))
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
                | "history"
                | "member_connections"
                | "telemetry_caps"
                | "telemetry_page"
                | "probe_targets_get"
        )
    }

    async fn check_backoff(&self, node_id: &str) -> Result<(), SshError> {
        let now = monotonic_now_ms();
        let mut map = self.backoff.lock().await;
        if let Some(st) = map.get_mut(node_id) {
            if now < st.next_allowed_ms {
                let wait_ms = st.next_allowed_ms - now;
                let code = st.terminal_code.as_deref().unwrap_or("SSH_BACKOFF");
                let msg = if st.terminal_code.is_some() {
                    format!("SSH 通道处于退避保护期（剩余 {} 秒），请先修复认证或环境配置后重试", wait_ms.div_ceil(1000))
                } else {
                    format!("节点连接退避中（剩余 {} 秒），已避免重复重连风暴", wait_ms.div_ceil(1000))
                };
                return Err(SshError::new(code, msg, None));
            }
            // 半开窗口：推后下一次截止以防并发雪崩，请求成功后由 clear_backoff 彻底清除
            st.next_allowed_ms = now.saturating_add(SSH_BACKOFF_BASE_MS);
        }
        Ok(())
    }

    fn is_terminal_auth_or_env_error(code: &str) -> bool {
        matches!(code, "AUTH_FAILED" | "NO_SSH_KEY" | "NO_PYTHON3" | "VALIDATION_ERROR")
    }

    async fn record_failure(&self, node_id: &str, code: &str) {
        let now = monotonic_now_ms();
        let mut map = self.backoff.lock().await;
        let st = map.entry(node_id.to_string()).or_default();
        st.consecutive_failures = st.consecutive_failures.saturating_add(1).min(8);
        if Self::is_terminal_auth_or_env_error(code) {
            st.terminal_code = Some(code.to_string());
            st.next_allowed_ms = now.saturating_add(SSH_BACKOFF_MAX_MS);
        } else {
            let shift = st.consecutive_failures.saturating_sub(1).min(6);
            let delay = (SSH_BACKOFF_BASE_MS.saturating_mul(1u64 << shift)).min(SSH_BACKOFF_MAX_MS);
            st.next_allowed_ms = now.saturating_add(delay);
        }
    }

    async fn clear_backoff(&self, node_id: &str) {
        self.backoff.lock().await.remove(node_id);
    }

    pub async fn call(&self, op: &str, params: Value, timeout_ms: u64) -> Result<(Value, u64), SshError> {
        let target = SshTarget::primary_from_config();
        self.call_target(&target, op, params, timeout_ms).await
    }

    /// 真正并发多路复用的远端 JSON-RPC 调用（写请求绝不盲目重放，单次慢读超时不误杀整条会话）
    pub async fn call_target(
        &self,
        target: &SshTarget,
        op: &str,
        params: Value,
        timeout_ms: u64,
    ) -> Result<(Value, u64), SshError> {
        self.call_session(target, op, params, timeout_ms, false).await
    }

    /// Link measurements must never start a session or include a reconnect.
    pub async fn ping_active(&self, target: &SshTarget, timeout_ms: u64) -> Option<u64> {
        let (reply, ms) = self.call_session(target, "ping", json!({}), timeout_ms, true).await.ok()?;
        (reply.get("pong") == Some(&Value::Bool(true))).then_some(ms)
    }

    async fn call_session(
        &self,
        target: &SshTarget,
        op: &str,
        params: Value,
        timeout_ms: u64,
        active_only: bool,
    ) -> Result<(Value, u64), SshError> {
        validate_ssh_target(target)?;
        let slot = self.slot_for(&target.node_id).await;
        let is_read = Self::is_idempotent_read_op(op);
        let max_attempts = if is_read { 2u8 } else { 1u8 };

        for attempt in 0..max_attempts {
            let (sess, reused) = {
                let mut guard = slot.lock().await;
                let stale = guard
                    .as_ref()
                    .is_some_and(|s| !s.is_alive() || s.target != *target);
                if active_only && (stale || guard.is_none()) {
                    return Err(SshError::new("NO_SESSION", "无活跃采集会话", None));
                }
                if stale {
                    if let Some(old) = guard.take() {
                        old.kill().await;
                    }
                }
                if let Some(existing) = guard.as_ref() {
                    (Arc::clone(existing), true)
                } else {
                    // 仅在需要重新建连时检查退避表，已健康复用连接不拦截
                    self.check_backoff(&target.node_id).await?;
                    match Self::connect_fresh(target).await {
                        Ok(fresh) => {
                            *guard = Some(Arc::clone(&fresh));
                            (fresh, false)
                        }
                        Err(err) => {
                            self.record_failure(&target.node_id, &err.code).await;
                            return Err(err);
                        }
                    }
                }
            };

            sess.last_used_ms.store(monotonic_now_ms(), Ordering::Relaxed);
            let req_id = sess.seq.fetch_add(1, Ordering::Relaxed);
            let (tx, rx) = oneshot::channel();
            sess.pending.lock().await.insert(req_id, tx);

            let req_line = format!("{}\n", json!({ "id": req_id, "op": op, "params": params }));
            let started = Instant::now();
            let write_res = {
                let mut stdin = sess.stdin.lock().await;
                let r1 = stdin.write_all(req_line.as_bytes()).await;
                if r1.is_ok() {
                    stdin.flush().await
                } else {
                    r1
                }
            };
            if let Err(e) = write_res {
                sess.pending.lock().await.remove(&req_id);
                sess.kill().await;
                // 严格禁止对写操作重放，防止半包或已送达的变更重复执行
                if attempt == 0 && reused && is_read {
                    tokio::time::sleep(Duration::from_millis(180)).await;
                    continue;
                }
                self.record_failure(&target.node_id, "SSH_ERROR").await;
                let msg = if is_read {
                    format!("SSH 发送异常: {e}")
                } else {
                    format!("写操作传输中断（已阻止自动重放，请刷新确认远端状态）: {e}")
                };
                return Err(SshError::new("SSH_ERROR", msg, None));
            }

            match timeout(Duration::from_millis(timeout_ms), rx).await {
                Ok(Ok(Ok(val))) => {
                    sess.last_used_ms.store(monotonic_now_ms(), Ordering::Relaxed);
                    self.clear_backoff(&target.node_id).await;
                    return Ok((val, started.elapsed().as_millis() as u64));
                }
                Ok(Ok(Err(err))) => {
                    if attempt == 0
                        && is_read
                        && !matches!(err.code.as_str(), "REMOTE_ERROR")
                        && !Self::is_terminal_auth_or_env_error(&err.code)
                    {
                        tokio::time::sleep(Duration::from_millis(180)).await;
                        continue;
                    }
                    if !matches!(err.code.as_str(), "REMOTE_ERROR") {
                        self.record_failure(&target.node_id, &err.code).await;
                    }
                    return Err(err);
                }
                Ok(Err(_)) => {
                    let err = Self::classify_error(&sess.stderr_snapshot());
                    if attempt == 0 && is_read && !Self::is_terminal_auth_or_env_error(&err.code) {
                        tokio::time::sleep(Duration::from_millis(180)).await;
                        continue;
                    }
                    self.record_failure(&target.node_id, &err.code).await;
                    return Err(err);
                }
                Err(_) => {
                    // 仅摘除当前超时请求，不误杀同通道上其他健康在途请求；仅当连接已失活时才重建
                    sess.pending.lock().await.remove(&req_id);
                    if attempt == 0 && reused && is_read && !sess.is_alive() {
                        tokio::time::sleep(Duration::from_millis(180)).await;
                        continue;
                    }
                    self.record_failure(&target.node_id, "SSH_TIMEOUT").await;
                    let msg = if is_read {
                        format!("远端读取 {op} 超时（{timeout_ms}ms）")
                    } else {
                        format!("远端写操作 {op} 超时（{timeout_ms}ms，结果未知，请先刷新核对）")
                    };
                    return Err(SshError::new("SSH_TIMEOUT", msg, None));
                }
            }
        }
        Err(SshError::new("SSH_ERROR", "SSH 调用重试失败", None))
    }
}

/// 一键启动本机系统终端完成 SSH 公钥生成与上传（零密码落盘）
pub fn launch_ssh_key_wizard(target: &SshTarget) -> Result<Value, SshError> {
    validate_ssh_target(target)?;
    let key_file = resolve_key_path(&target.key_path);
    if key_file.as_os_str().is_empty() {
        return Err(SshError::validation("SSH 私钥路径不能为空"));
    }
    if !key_file.exists() {
        if let Some(parent) = key_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let status = std::process::Command::new(get_ssh_keygen_bin())
            .args(["-t", "ed25519", "-f"])
            .arg(&key_file)
            .args(["-N", "", "-C", SSH_KEY_COMMENT])
            .status()
            .map_err(|e| SshError::new("KEYGEN_ERR", format!("执行 ssh-keygen 失败: {e}"), None))?;
        if !status.success() {
            return Err(SshError::new("KEYGEN_ERR", "生成 SSH ed25519 密钥对失败", None));
        }
    }
    let pub_path = format!("{}.pub", key_file.display());
    let pub_key = fs::read_to_string(&pub_path)
        .map_err(|e| SshError::new("NO_PUBKEY", format!("读取公钥 {pub_path} 失败: {e}"), None))?;
    let pub_trimmed = pub_key.trim();
    if pub_trimmed.is_empty() {
        return Err(SshError::new("NO_PUBKEY", "公钥文件为空", None));
    }

    #[cfg(target_os = "windows")]
    {
        let pub_b64 = B64.encode(pub_trimmed.as_bytes());
        let remote_cmd = format!(
            "mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo {pub_b64} | base64 -d >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys && echo OK"
        );
        let ps_script = format!(
            "$Host.UI.RawUI.WindowTitle = 'NodeDeck SSH 免密配置向导'; \
             Write-Host '正在连接 {}@{} (端口 {})，请按提示输入一次 VPS 登录密码...' -ForegroundColor Cyan; \
             & '{}' -p {} -o StrictHostKeyChecking=accept-new '{}@{}' '{}'; \
             Write-Host '完成，可关闭此窗口返回 NodeDeck。' -ForegroundColor Green; Read-Host '按回车退出'",
            target.user, target.host, target.ssh_port, get_ssh_bin(), target.ssh_port, target.user, target.host, remote_cmd
        );
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &ps_script])
            .spawn()
            .map_err(|e| SshError::new("LAUNCH_ERR", format!("启动免密配置窗口失败: {e}"), None))?;
    }

    Ok(json!({ "ok": true, "keyPath": key_file.to_string_lossy(), "pubKey": pub_trimmed }))
}

#[cfg(test)]
mod validation_tests {
    use super::*;

    #[test]
    fn shared_ssh_validation_rejects_options_and_control_characters() {
        assert!(validate_ssh_fields("192.0.2.1", 22, "demo", "demo-key").is_ok());
        assert!(validate_ssh_fields("node.example.com", 22, "-option", "demo-key").is_err());
        assert!(validate_ssh_fields("bad host", 22, "demo", "demo-key").is_err());
        assert!(validate_ssh_fields("192.0.2.1", 22, "demo", "demo\nkey").is_err());
    }
}
