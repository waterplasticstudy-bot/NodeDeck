//! 后端集中常量配置（严禁在业务代码中散落硬编码字面量）

/// 应用主窗口标签
pub const MAIN_WINDOW_LABEL: &str = "main";
/// 系统托盘标识与悬停提示
pub const TRAY_ID: &str = "nodedeck-tray";
pub const TRAY_TOOLTIP: &str = "NodeDeck";

/// 配置文件名（位于程序同目录，已列入 .gitignore 绝不上传）
pub const CONFIG_FILE_NAME: &str = "config.json";

/// 默认主 VPS 兜底参数（零个人预设，首次启动由用户自行填写）
pub const DEFAULT_SERVER_NAME: &str = "My Primary VPS";
pub const DEFAULT_HOST: &str = "";
pub const DEFAULT_SSH_PORT: u16 = 22;
pub const DEFAULT_SSH_USER: &str = "root";
#[cfg(target_os = "windows")]
pub const DEFAULT_KEY_PATH: &str = "%USERPROFILE%\\.ssh\\id_ed25519";
#[cfg(not(target_os = "windows"))]
pub const DEFAULT_KEY_PATH: &str = "~/.ssh/id_ed25519";
pub const DEFAULT_MONTHLY_QUOTA_GB: u64 = 2000;
pub const DEFAULT_CLASH_API_PORT: u16 = 19090;
pub const DEFAULT_MIHOMO_API_URL: &str = "http://127.0.0.1:9090";
pub const DEFAULT_DIALER_PROXY: &str = "Proxy";

/// VLESS + Reality 链接拼接默认参数
pub const DEFAULT_SNI: &str = "www.microsoft.com";
pub const DEFAULT_VLESS_FLOW: &str = "xtls-rprx-vision";
pub const DEFAULT_VLESS_FP: &str = "chrome";

/// Windows OpenSSH 默认路径与无黑窗子进程标志
#[cfg(target_os = "windows")]
pub const WIN_OPENSSH_BIN: &str = r"C:\Windows\System32\OpenSSH\ssh.exe";
#[cfg(target_os = "windows")]
pub const WIN_OPENSSH_KEYGEN_BIN: &str = r"C:\Windows\System32\OpenSSH\ssh-keygen.exe";
#[cfg(target_os = "windows")]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// macOS Application Support 数据目录标识（.app 包内部通常只读时自动落盘至此）
#[cfg(target_os = "macos")]
pub const MAC_APP_DATA_DIR_NAME: &str = "com.nodedeck.desktop";

/// SSH 长连接超时与保活参数
pub const SSH_HANDSHAKE_TIMEOUT_MS: u64 = 14_000;
pub const SSH_DEFAULT_CALL_TIMEOUT_MS: u64 = 15_000;
pub const SSH_MUTATE_CALL_TIMEOUT_MS: u64 = 20_000;
pub const SSH_CONNECT_TIMEOUT_SECS: &str = "8";
pub const SSH_SERVER_ALIVE_INTERVAL: &str = "15";
pub const SSH_SERVER_ALIVE_COUNT_MAX: &str = "3";
pub const SSH_STDERR_MAX_LEN: usize = 2000;

/// Alpine NAT 轻量 SSH 与可选宿主机多出口接口超时/安全参数
pub const ALPINE_SSH_TIMEOUT_MS: u64 = 12_000;
pub const ALPINE_LATENCY_TIMEOUT_MS: u64 = 25_000;
pub const ALPINE_LONG_TIMEOUT_MS: u64 = 135_000;
pub const DEFAULT_NAT_SINGBOX_CONFIG: &str = "/usr/local/etc/sing-box/config.json";
pub const ALPINE_CONFIG_PATH_PATTERN: &str = r"^/[a-zA-Z0-9._/-]{1,180}$";
pub const NAT_BACKUP_NAME_PATTERN: &str = r"^config\.json\.bak\.[0-9_]{8,24}$";
pub const DEFAULT_NAT_CLASH_API_PORT: u16 = 19091;

/// 宿主机多出口合法代号正则与默认接口基址（支持动态发现任意新增出口，严防命令注入）
pub const EXIT_CODE_PATTERN: &str = r"^[a-zA-Z0-9_-]{1,32}$";
pub const DEFAULT_HOST_EXIT_API_URL: &str = "http://10.10.0.1:19090/v1";
/// 独立 VPS 或无多出口适配器时传递给远端探针的哨兵值，跳过宿主机 HTTP API 探测超时
pub const SKIP_HOST_EXIT_API_SENTINEL: &str = "__NONE__";
/// 扩展机入站允许的标准 HTTPS/TLS 端口与常规高位端口下限
pub const STANDARD_TLS_PORT: u16 = 443;
pub const MIN_HIGH_LISTEN_PORT: u16 = 1024;

/// 全引擎通用入站协议白名单与 SS-2022 默认套件（与前端 PROTOCOL_REGISTRY 强对齐）
pub const SUPPORTED_INBOUND_PROTOS: &[&str] = &[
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
    "wireguard",
];
pub const SS2022_DEFAULT_METHOD: &str = "2022-blake3-aes-128-gcm";

/// SSH 免密向导生成的本机公钥注释
pub const SSH_KEY_COMMENT: &str = "nodedeck-desktop";

/// 多账号隔离 WebView2 沙箱窗口、仪表盘识别与可选单次订阅查询参数
pub const PROFILES_SUBDIR: &str = "profiles";
pub const ACCOUNT_WINDOW_PREFIX: &str = "account-";
pub const ACCOUNT_WINDOW_WIDTH: f64 = 1240.0;
pub const ACCOUNT_WINDOW_HEIGHT: f64 = 820.0;
pub const SESSION_CLOSE_SETTLE_MS: u64 = 350;
pub const DASHBOARD_SCRAPE_TIMEOUT_MS: u64 = 6_000;
pub const SUBSCRIPTION_FETCH_TIMEOUT_MS: u64 = 12_000;
pub const SUBSCRIPTION_USER_AGENT: &str = "clash-verge/v2.0.0";
pub const PROFILE_ID_PATTERN: &str = r"^[a-zA-Z0-9_-]{1,36}$";

/// 零公网暴露远端 sing-box 面板加密隧道窗口参数
pub const SINGBOX_PANEL_WINDOW_PREFIX: &str = "singbox-panel-";
pub const SINGBOX_PANEL_WINDOW_WIDTH: f64 = 1120.0;
pub const SINGBOX_PANEL_WINDOW_HEIGHT: f64 = 760.0;
pub const TUNNEL_READY_TIMEOUT_MS: u64 = 9_000;
pub const TUNNEL_HTTP_TIMEOUT_MS: u64 = 4_000;

/// NAT 原生 TCP 端口探针参数
pub const TCP_PING_TIMEOUT_MS: u64 = 4_000;

/// 本机 Mihomo / Clash API 超时与测速参数
pub const MIHOMO_TIMEOUT_MS: u64 = 3_000;
pub const MIHOMO_DELAY_TIMEOUT_MS: u64 = 7_000;
pub const MIHOMO_DELAY_TEST_URL: &str = "https://www.gstatic.com/generate_204";
pub const DEFAULT_MIHOMO_MIXED_PORT: u16 = 7890;
pub const MAX_MIHOMO_CONNECTIONS: usize = 150;

/// 外网与 AI 真实连通性并发测速参数
pub const PROBE_TIMEOUT_MS: u64 = 6_000;
pub const PROBE_USER_AGENT: &str = "Mozilla/5.0";

/// 连通性并发探针清单：(唯一ID, 显示名称, 目标地址)
pub const CONNECTIVITY_PROBES: &[(&str, &str, &str)] = &[
    (
        "gemini",
        "Gemini API",
        "https://generativelanguage.googleapis.com/",
    ),
    ("claude", "Claude", "https://claude.ai/"),
    ("chatgpt", "ChatGPT", "https://chatgpt.com/"),
    ("cloudflare", "Cloudflare", "https://1.1.1.1/cdn-cgi/trace"),
    (
        "google",
        "Google 204",
        "https://www.gstatic.com/generate_204",
    ),
];

/// Mihomo / Clash 策略组类型白名单与通用置顶排序
pub const MIHOMO_GROUP_TYPES: &[&str] = &["Selector", "URLTest", "Fallback", "LoadBalance"];
pub const MIHOMO_PRIORITY_GROUPS: &[&str] = &[
    "PROXY",
    "Proxy",
    "前置代理",
    "节点选择",
    "自动选择",
    "Auto",
    "Fallback",
    "漏网之鱼",
    "GLOBAL",
];

/// 系统托盘右键菜单项 ID 与事件名
pub const TRAY_MENU_SHOW: &str = "tray_show";
pub const TRAY_MENU_MODE_RULE: &str = "tray_mode_rule";
pub const TRAY_MENU_MODE_GLOBAL: &str = "tray_mode_global";
pub const TRAY_MENU_MODE_DIRECT: &str = "tray_mode_direct";
pub const TRAY_MENU_REFRESH: &str = "tray_refresh";
pub const TRAY_MENU_QUIT: &str = "tray_quit";
pub const EVENT_TRAY_REFRESH: &str = "nodedeck://tray-refresh";

/// 成员名、多协议用户名与入站标识校验正则
pub const MEMBER_NAME_PATTERN: &str = r"^[a-zA-Z0-9_\u4e00-\u9fa5-]{1,24}$";
pub const NODE_USERNAME_PATTERN: &str = r"^[^\r\n\t:;'\\/\x22]{1,32}$";
pub const INBOUND_TAG_PATTERN: &str = r"^[a-zA-Z0-9_-]{2,32}$";

/// 疑似定位上报高风险域名关键字（与主 VPS 防定位拦截清单对齐，供 NAT 实时审计标红）
pub const SUSPICIOUS_LOCATION_DOMAINS: &[&str] = &[
    "locationhistory-pa.googleapis.com",
    "footprints-pa.googleapis.com",
    "timeline.google.com",
    "locationreporting-pa.googleapis.com",
    "geomobileservices-pa.googleapis.com",
];

/// 机器向导只读 SSH 快填的整体时间上限（毫秒）与用户名白名单。
pub const SSH_QUICK_FILL_TIMEOUT_MS: u64 = 8_000;
pub const SSH_USER_PATTERN: &str = r"^[a-zA-Z0-9._-]{1,32}$";
/// 拓扑字段合法值，空字符串兼容尚未分类的旧配置。
pub const TOPOLOGY_ROLES: &[&str] = &["", "front", "landing", "standalone"];
/// 节点流量计费口径合法值（空字符串兼容旧配置，默认为双向计费）。
pub const TRAFFIC_BILLING_MODES: &[&str] = &["", "bidirectional", "unidirectional"];
/// 双跳诊断仅执行三次 TCP 连接，RPC 超时涵盖各次连接的三秒超时。
pub const HOP_PROBE_SAMPLE_COUNT: u8 = 3;
pub const HOP_PROBE_TIMEOUT_MS: u64 = 12_000;
/// 未配置主服务端口时与机器池展示一致的兼容值。
pub const DEFAULT_SERVICE_PORT: u16 = 8443;

/// 域名白名单。只接受 ASCII DNS 标签（国际化域名先转 Punycode），禁止裸 IP 和末尾点。
pub const DOMAIN_NAME_PATTERN: &str = r"^(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+[A-Za-z](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])$";
/// ACME 联系邮箱白名单，禁用空白、引号和 shell 元字符。
pub const EMAIL_PATTERN: &str = r"^[A-Za-z0-9_+%-]+(?:\.[A-Za-z0-9_+%-]+)*@(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+[A-Za-z]{2,63}$";
/// 远端证书只允许非空的绝对路径段，校验时另拒绝点段和目录穿越。
pub const CERT_PATH_PATTERN: &str = r"^(/[A-Za-z0-9._-]+)+$";
/// 五种需要服务端证书的入站类型，与向导协议表一致。
pub const TLS_INBOUND_PROTOS: &[&str] = &["hysteria2", "tuic", "anytls", "trojan", "vmess"];
/// sing-box 原生 ACME 账户、证书和续期状态目录。
pub const ACME_DATA_DIR: &str = "/var/lib/sing-box/acme";
/// 按已校验域名落盘的 Origin 证书与密钥目录。
pub const CERT_DIR: &str = "/etc/sing-box/certs";
/// VMess WebSocket 的默认路径，须与客户端导出一致。
pub const DEFAULT_WS_PATH: &str = "/nodedeck";
/// 安装后独立 VPS 的标准配置位置，供无 Python 路径使用。
pub const DEFAULT_VPS_SINGBOX_CONFIG: &str = "/etc/sing-box/config.json";
/// AnyTLS 所需的最低稳定版，兼作安装跳过判断的版本下限。
pub const SINGBOX_MIN_VER_ANYTLS: &str = "1.12.0";
/// 自此版本起拒绝流量必须使用路由动作，旧版 block 出站已被移除。
pub const SINGBOX_BLOCK_REMOVED_VER: &str = "1.13.0";
/// 含证书校验、重载、运行状态检查与回滚的入站事务期限，毫秒。
pub const INBOUND_APPLY_TIMEOUT_MS: u64 = 120_000;
/// 单次体检 SSH 总期限，毫秒。
pub const PROVISION_PREFLIGHT_TIMEOUT_MS: u64 = 20_000;
/// 安装、包管理器及服务就绪的总期限，毫秒。
pub const PROVISION_INSTALL_TIMEOUT_MS: u64 = 300_000;
/// 官方稳定版资产清单及 GitHub 提供的 SHA-256 摘要。
pub const SINGBOX_RELEASE_API: &str =
    "https://api.github.com/repos/SagerNet/sing-box/releases/latest";
/// Release 资产地址必须精确匹配官方仓库、标签和文件名。
pub const SINGBOX_RELEASE_DOWNLOAD: &str = "https://github.com/SagerNet/sing-box/releases/download";
/// 单个证书或私钥允许的最大字节数，限制 SSH 消息体积。
pub const ORIGIN_PEM_MAX_BYTES: usize = 65_536;
/// 下载官方文件的建连和总超时，单位为秒。
pub const RELEASE_CONNECT_TIMEOUT_SECS: u64 = 15;
/// 单个发布资产下载的最大秒数。
pub const RELEASE_DOWNLOAD_TIMEOUT_SECS: u64 = 180;
/// Debian 与 Ubuntu 独立 APT keyring 使用的官方公钥。
pub const SINGBOX_APT_KEY_URL: &str = "https://sing-box.app/gpg.key";
/// 仅信任绑定上述公钥的 SagerNet 软件源。
pub const SINGBOX_APT_URI: &str = "https://deb.sagernet.org/";
/// 按主备顺序请求的 DNS JSON 解析端点。
pub const DOH_ENDPOINTS: &[&str] = &[
    "https://dns.alidns.com/resolve",
    "https://cloudflare-dns.com/dns-query",
];
/// 每个解析器的单次请求期限，毫秒。
pub const DOH_TIMEOUT_MS: u64 = 5_000;
/// 一次体检允许的 TCP 端口数量上限，限制并发连接数。
pub const SETUP_MAX_CHECK_PORTS: usize = 8;
/// 灰云协议遇到 Cloudflare 代理地址时的提示。
pub const CF_PROXY_WARNING: &str =
    "解析结果疑似 Cloudflare 橙云代理。请切换到「仅 DNS」（灰云），等待解析生效后重新检测。";
/// Cloudflare 官方 IPv4 前缀及位数，来自 https://www.cloudflare.com/ips-v4，仅作代理提示。
pub const CF_IPV4_PREFIXES: &[([u8; 4], u32)] = &[
    ([173, 245, 48, 0], 20),
    ([103, 21, 244, 0], 22),
    ([103, 22, 200, 0], 22),
    ([103, 31, 4, 0], 22),
    ([141, 101, 64, 0], 18),
    ([108, 162, 192, 0], 18),
    ([190, 93, 240, 0], 20),
    ([188, 114, 96, 0], 20),
    ([197, 234, 240, 0], 22),
    ([198, 41, 128, 0], 17),
    ([162, 158, 0, 0], 15),
    ([104, 16, 0, 0], 13),
    ([104, 24, 0, 0], 14),
    ([172, 64, 0, 0], 13),
    ([131, 0, 72, 0], 22),
];
/// Cloudflare 官方 IPv6 高 32 位及前缀长度，来自 https://www.cloudflare.com/ips-v6。
pub const CF_IPV6_PREFIXES: &[(u32, u32)] = &[
    (0x2400_cb00, 32),
    (0x2606_4700, 32),
    (0x2803_f800, 32),
    (0x2405_b500, 32),
    (0x2405_8100, 32),
    (0x2a06_98c0, 29),
    (0x2c0f_f248, 32),
];
