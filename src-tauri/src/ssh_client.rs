//! 持久加密 SSH 长连接 JSON-RPC 客户端与免密向导

use crate::config::{get_ssh_bin, get_ssh_keygen_bin, load_config, resolve_key_path};
#[cfg(target_os = "windows")]
use crate::constants::CREATE_NO_WINDOW;
use crate::constants::{
    SSHD_PUBKEY_CONF_NAME, SSH_CONNECT_TIMEOUT_SECS, SSH_HANDSHAKE_TIMEOUT_MS,
    SSH_KEY_COMMENT, SSH_SERVER_ALIVE_COUNT_MAX, SSH_SERVER_ALIVE_INTERVAL, SSH_STDERR_MAX_LEN,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::Serialize;
use serde_json::{json, Value};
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
}

impl ActiveSession {
    fn stderr_snapshot(&self) -> String {
        self.stderr_buf
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }
}

pub struct PersistentSshClient {
    session: Mutex<Option<ActiveSession>>,
}

impl PersistentSshClient {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
        }
    }

    /// 主动重置并终止现有 SSH 通道（配置变更或应用退出时调用）
    pub async fn reset(&self) {
        let mut guard = self.session.lock().await;
        if let Some(mut sess) = guard.take() {
            let _ = sess.child.kill().await;
        }
    }

    fn classify_error(raw_msg: &str) -> SshError {
        let msg = raw_msg.trim();
        let lower = msg.to_ascii_lowercase();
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

    async fn connect_fresh() -> Result<ActiveSession, SshError> {
        let cfg = load_config();
        if cfg.host.trim().is_empty() {
            return Err(SshError::new(
                "NO_HOST",
                "尚未填写服务器公网 IP，请先在「本机配置」中保存目标主机",
                None,
            ));
        }

        let key_file = resolve_key_path(&cfg.key_path);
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

        let mut cmd = Command::new(get_ssh_bin());
        cmd.args([
            "-T",
            "-i",
            &key_file.to_string_lossy(),
            "-p",
            &cfg.ssh_port.to_string(),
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
            &format!("{}@{}", cfg.user, cfg.host),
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
            }),
            Ok(Ok(false)) => {
                let _ = child.kill().await;
                tokio::time::sleep(Duration::from_millis(60)).await;
                let err_text = stderr_buf.lock().map(|s| s.clone()).unwrap_or_default();
                Err(Self::classify_error(&err_text))
            }
            Ok(Err(e)) => {
                let _ = child.kill().await;
                Err(SshError::new("SSH_ERROR", format!("读取 SSH 握手失败: {e}"), None))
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
            "ping" | "overview" | "users" | "audit" | "logs" | "ipcheck" | "sb_config" | "clash_info"
        )
    }

    /// 串行执行一次远端 JSON-RPC 调用；切代理/网络抖动导致断链时自动静默重建（写操作仅在未发出前重建，绝不盲重试）
    pub async fn call(
        &self,
        op: &str,
        params: Value,
        timeout_ms: u64,
    ) -> Result<(Value, u64), SshError> {
        enum CallIoErr {
            WriteFailed(std::io::Error),
            ReadFailed(std::io::Error),
        }

        let mut guard = self.session.lock().await;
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
                *guard = Some(Self::connect_fresh().await?);
            }

            let sess = guard.as_mut().expect("session initialized");
            sess.seq += 1;
            let req_id = sess.seq;
            let req_line = format!(
                "{}\n",
                json!({ "id": req_id, "op": op, "params": params })
            );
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
                        return Ok((msg.get("result").cloned().unwrap_or(Value::Null), elapsed_ms));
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
                    if attempt == 0 && is_read && classified.code != "AUTH_FAILED" {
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
pub fn launch_ssh_key_wizard() -> Result<String, SshError> {
    let cfg = load_config();
    let host = cfg.host.trim();
    let user = cfg.user.trim();
    if host.is_empty() {
        return Err(SshError::new("NO_HOST", "请先填写并保存服务器公网 IP", None));
    }
    if !host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'-' | b'_'))
    {
        return Err(SshError::new("VALIDATION_ERROR", "服务器主机地址包含非法字符", None));
    }
    if user.is_empty()
        || !user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(SshError::new("VALIDATION_ERROR", "SSH 用户名包含非法字符", None));
    }
    let key_path = resolve_key_path(&cfg.key_path);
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
        let status = kg
            .status()
            .map_err(|e| SshError::new("SSH_KEYGEN_ERR", format!("执行 ssh-keygen 失败: {e}"), None))?;
        if !status.success() {
            return Err(SshError::new("SSH_KEYGEN_ERR", "生成 Ed25519 密钥失败", None));
        }
    }

    let pub_path = format!("{}.pub", key_path.to_string_lossy());
    let pub_key = fs::read_to_string(&pub_path)
        .map_err(|e| SshError::new("NO_SSH_KEY", format!("读取公钥文件失败: {e}"), None))?;
    let pub_b64 = B64.encode(pub_key.trim().as_bytes());

    let root_login_line = if user == "root" {
        "PermitRootLogin yes\\n"
    } else {
        ""
    };
    // 远端指令：写入 authorized_keys 并确保 sshd 开启公钥认证
    let remote_cmd = format!(
        "set -e && mkdir -p ~/.ssh && chmod 700 ~/.ssh && touch ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys && PUBKEY=$(echo '{pub_b64}' | base64 -d) && (grep -qxF \"$PUBKEY\" ~/.ssh/authorized_keys || echo \"$PUBKEY\" >> ~/.ssh/authorized_keys) && if [ \"$(id -u)\" = \"0\" ]; then mkdir -p /etc/ssh/sshd_config.d && printf 'PubkeyAuthentication yes\\n{root_login_line}AuthorizedKeysFile .ssh/authorized_keys\\n' > /etc/ssh/sshd_config.d/{SSHD_PUBKEY_CONF_NAME} && sed -i -E 's/^[[:space:]]*PubkeyAuthentication[[:space:]]+no/#PubkeyAuthentication no/Ig' /etc/ssh/sshd_config /etc/ssh/sshd_config.d/*.conf 2>/dev/null || true && sshd -t && (systemctl reload ssh 2>/dev/null || systemctl reload sshd 2>/dev/null || systemctl restart ssh 2>/dev/null || systemctl restart sshd); fi && echo '=== SSH_KEY_UPLOAD_SUCCESS ==='"
    );

    #[cfg(target_os = "windows")]
    {
        let ssh_bin = get_ssh_bin().replace('\'', "''");
        let ps_script = format!(
            "$Host.UI.RawUI.WindowTitle = 'NodeDeck SSH 免密配置向导'; \
             Write-Host '======================================================' -ForegroundColor Cyan; \
             Write-Host '  正在上传本机公钥至 {user}@{host}:{}' -ForegroundColor Cyan; \
             Write-Host '  请按提示输入 1 次服务器密码（输入不显示星号，输完回车）' -ForegroundColor Yellow; \
             Write-Host '======================================================' -ForegroundColor Cyan; \
             & '{ssh_bin}' -p {} -o StrictHostKeyChecking=accept-new '{user}@{host}' \"{}\"; \
             Write-Host ''; Read-Host '配置完成！按回车关闭此窗口并回到面板点刷新'",
            cfg.ssh_port,
            cfg.ssh_port,
            remote_cmd.replace('"', "`\"")
        );

        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps_script])
            .spawn()
            .map_err(|e| SshError::new("LAUNCH_ERR", format!("拉起配置窗口失败: {e}"), None))?;

        Ok("已弹出 SSH 免密配置终端，按提示输入 1 次密码后回到面板点击「测试免密连接」即可".to_string())
    }

    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        let sh_escape = |s: &str| s.replace('\'', "'\\''");
        let ssh_bin = sh_escape(&get_ssh_bin());
        let target = sh_escape(&format!("{user}@{host}"));
        let remote_escaped = sh_escape(&remote_cmd);
        let script_body = format!(
            "#!/bin/sh\n\
             clear\n\
             printf '\\n======================================================\\n'\n\
             printf '  NodeDeck SSH 免密配置向导\\n'\n\
             printf '  正在上传本机公钥至 {user}@{host}:{}\\n'\n\
             printf '  请按提示输入 1 次服务器密码（输入不显示星号，输完回车）\\n'\n\
             printf '======================================================\\n\\n'\n\
             '{ssh_bin}' -p {} -o StrictHostKeyChecking=accept-new '{target}' '{remote_escaped}'\n\
             printf '\\n配置完成！按回车关闭此窗口并回到 NodeDeck 点刷新...'\n\
             read -r _\n\
             rm -f \"$0\"\n",
            cfg.ssh_port, cfg.ssh_port
        );
        let wizard_path = key_path
            .parent()
            .map(|p| p.join(".nodedeck-ssh-wizard.command"))
            .unwrap_or_else(|| std::env::temp_dir().join("nodedeck-ssh-wizard.command"));
        fs::write(&wizard_path, script_body.as_bytes())
            .map_err(|e| SshError::new("IO_ERROR", format!("写入 macOS 向导脚本失败: {e}"), None))?;
        fs::set_permissions(&wizard_path, fs::Permissions::from_mode(0o700))
            .map_err(|e| SshError::new("IO_ERROR", format!("设置向导脚本权限失败: {e}"), None))?;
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
                cfg.ssh_port
            ),
            None,
        ))
    }
}
