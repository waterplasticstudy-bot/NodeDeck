//! NodeDeck 全仓唯一集中常量与领域注册表（铁律 #2 单一真源，零散落硬编码）

/// 主 VPS 节点固定标识（兼容旧版 config.json 顶级主 VPS 映射）
pub const MAIN_VPS_NODE_ID: &str = "vps_main";

/// 配置文件与隔离目录名（位于程序同目录，已列入 .gitignore 绝不上传）
pub const CONFIG_FILE_NAME: &str = "config.json";
pub const PROFILES_SUBDIR: &str = "profiles";
pub const EXPORTS_SUBDIR: &str = "exports";
/// 环境变量覆盖数据目录（用于隔离测试、演示与基准压测，绝不触碰用户真实配置）
pub const ENV_DATA_DIR: &str = "NODEDECK_DATA_DIR";

/// 系统托盘标识与菜单 ID
pub const TRAY_TOOLTIP: &str = "NodeDeck · 节点运维工作台";
pub const TRAY_MENU_SHOW: &str = "tray_show";
pub const TRAY_MENU_MODE_RULE: &str = "tray_mode_rule";
pub const TRAY_MENU_MODE_GLOBAL: &str = "tray_mode_global";
pub const TRAY_MENU_MODE_DIRECT: &str = "tray_mode_direct";
pub const TRAY_MENU_QUIT: &str = "tray_quit";

/// 默认主 VPS 与本机代理兜底参数（零个人预设）
pub const DEFAULT_SERVER_NAME: &str = "My Primary VPS";
pub const DEFAULT_HOST: &str = "";
pub const DEFAULT_SSH_PORT: u16 = 22;
pub const DEFAULT_SSH_USER: &str = "root";
#[cfg(target_os = "windows")]
pub const DEFAULT_KEY_PATH: &str = "%USERPROFILE%\\.ssh\\id_ed25519";
#[cfg(not(target_os = "windows"))]
pub const DEFAULT_KEY_PATH: &str = "~/.ssh/id_ed25519";
pub const DEFAULT_MONTHLY_QUOTA_GB: u64 = 2000;
pub const DEFAULT_PORT_BANDWIDTH_MBPS: u64 = 300;
pub const DEFAULT_CLASH_API_PORT: u16 = 19090;
pub const DEFAULT_MIHOMO_API_URL: &str = "http://127.0.0.1:9090";
pub const DEFAULT_MIHOMO_MIXED_PORT: u16 = 7890;
pub const DEFAULT_DIALER_PROXY: &str = "Proxy";
pub const DEFAULT_SERVICE_PORT: u16 = 8443;
pub const DEFAULT_POLL_INTERVAL_SEC: u64 = 10;
/// 持久化模型与 UI 共用的终端初始字号，影响缺少字号字段的配置及字号重置。
pub const DEFAULT_TERM_FONT: f32 = 13.5;

/// VLESS + Reality / WireGuard 默认参数
pub const DEFAULT_SNI: &str = "www.microsoft.com";
pub const DEFAULT_VLESS_FLOW: &str = "xtls-rprx-vision";
pub const DEFAULT_VLESS_FP: &str = "chrome";
pub const DEFAULT_WG_CLIENT_ADDRESS: &str = "10.0.0.2/32";
pub const DEFAULT_WG_CLIENT_IP: &str = "10.0.0.2";

/// Windows OpenSSH 路径与无黑窗标志
#[cfg(target_os = "windows")]
pub const WIN_OPENSSH_BIN: &str = r"C:\Windows\System32\OpenSSH\ssh.exe";
#[cfg(target_os = "windows")]
pub const WIN_OPENSSH_KEYGEN_BIN: &str = r"C:\Windows\System32\OpenSSH\ssh-keygen.exe";
#[cfg(target_os = "windows")]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(target_os = "macos")]
pub const MAC_APP_DATA_DIR_NAME: &str = "com.nodedeck.desktop";

/// SSH 长连接、轻量 Alpine、隧道与终端超时参数（毫秒/秒）
pub const SSH_HANDSHAKE_TIMEOUT_MS: u64 = 14_000;
pub const SSH_DEFAULT_CALL_TIMEOUT_MS: u64 = 15_000;
pub const SSH_MUTATE_CALL_TIMEOUT_MS: u64 = 20_000;
pub const SSH_QUICK_FILL_TIMEOUT_MS: u64 = 8_000;
pub const SSH_CONNECT_TIMEOUT_SECS: &str = "8";
pub const SSH_SERVER_ALIVE_INTERVAL: &str = "15";
pub const SSH_SERVER_ALIVE_COUNT_MAX: &str = "3";
pub const SSH_STDERR_MAX_LEN: usize = 2000;
pub const SSH_KEY_COMMENT: &str = "nodedeck-desktop";

pub const ALPINE_SSH_TIMEOUT_MS: u64 = 12_000;
pub const ALPINE_LATENCY_TIMEOUT_MS: u64 = 25_000;
pub const ALPINE_LONG_TIMEOUT_MS: u64 = 135_000;
pub const DEFAULT_NAT_SINGBOX_CONFIG: &str = "/usr/local/etc/sing-box/config.json";
pub const DEFAULT_VPS_SINGBOX_CONFIG: &str = "/etc/sing-box/config.json";
pub const DEFAULT_NAT_CLASH_API_PORT: u16 = 19091;
pub const DEFAULT_HOST_EXIT_API_URL: &str = "http://10.10.0.1:19090/v1";
pub const SKIP_HOST_EXIT_API_SENTINEL: &str = "__NONE__";

pub const TUNNEL_READY_TIMEOUT_MS: u64 = 9_000;
pub const TUNNEL_HTTP_TIMEOUT_MS: u64 = 4_000;
pub const TCP_PING_TIMEOUT_MS: u64 = 4_000;
pub const SUBSCRIPTION_FETCH_TIMEOUT_MS: u64 = 12_000;
pub const SUBSCRIPTION_USER_AGENT: &str = "clash-verge/v2.0.0";
pub const HOP_PROBE_SAMPLE_COUNT: u8 = 3;
pub const HOP_PROBE_TIMEOUT_MS: u64 = 12_000;
/// Interactive diagnostics only. Remote trace runs at most two queries per hop.
pub const TRACE_HOPS: usize = 24;
pub const TRACE_WAIT_MS: u64 = 1_000;
pub const TRACE_RPC_TIMEOUT_MS: u64 = 58_000;
/// Windows route selection and outbound trace lifetimes. Network changes invalidate both.
pub const LOCAL_ROUTE_TTL_SEC: u64 = 60;
pub const OUTBOUND_TRACE_TTL_SEC: u64 = 300;
pub const LINK_SAMPLE_STAGGER_MS: u64 = 35;
pub const MESH_RPC_TIMEOUT_MS: u64 = 25_000;
/// Each relay request gets four seconds. The SSH deadline includes connection and child cleanup.
pub const RELAY_REQUEST_TIMEOUT_SEC: u64 = 4;
pub const RELAY_SSH_TIMEOUT_MS: u64 = 25_000;
pub const WG_EXPECTED_MTU: u32 = 1320;
pub const WG_DF_PAYLOAD: u32 = WG_EXPECTED_MTU - 28;
/// 手动 ICMP 压测的公网 payload 档位，按小、中、大顺序发送。
pub const PACKET_LOSS_PUBLIC_SIZES: &[u16] = &[56, 512, 1400];
/// WG 的 IPv4 + ICMP 头占 28 B，大包适配 1320 B 隧道 MTU。
pub const PACKET_LOSS_WG_SIZES: &[u16] = &[56, 512, 1292];
/// 桌面只支持快速和精准两档，数量按每条链路的每个包长计算。
pub const PACKET_LOSS_ALLOWED_COUNTS: &[u8] = &[10, 20];
/// 默认使用快速档。
pub const PACKET_LOSS_DEFAULT_COUNT: u8 = 10;
/// 公网 IPv4 MTU 1500 扣除 IP 和 ICMP 头后的上限。
pub const PACKET_LOSS_MAX_PUBLIC_SIZE: u16 = 1472;
/// WG 强制上限，不能沿用公网大包。
pub const PACKET_LOSS_MAX_WG_SIZE: u16 = 1292;
/// 同目标大包丢包达到此百分比时，结合小包判断目标限速。
pub const PACKET_LOSS_RATE_LIMIT_LARGE_PCT: f64 = 80.0;
/// 小包丢包必须严格低于此百分比。
pub const PACKET_LOSS_RATE_LIMIT_SMALL_PCT: f64 = 20.0;
/// 需要至少两台不同线路机的同目标证据。
pub const PACKET_LOSS_RATE_LIMIT_MIN_NODES: usize = 2;
/// 本机 ICMP 发包间隔、单包超时和 IPv4 TTL。
pub const PACKET_LOSS_INTERVAL_MS: u64 = 100;
pub const PACKET_LOSS_TIMEOUT_MS: u32 = 1_000;
pub const PACKET_LOSS_TTL: u8 = 128;
/// 远端采样总预算 25 秒，另留 5 秒供 SSH 传输回执。
pub const PACKET_LOSS_RPC_TIMEOUT_MS: u64 = 30_000;
/// Local sanitized telemetry limits, included in the shared 4 MiB budget.
pub const HEALTH_EVENT_LIMIT: usize = 180;
pub const DIRECT_HISTORY_LIMIT: usize = 60;

/// PTY 终端背压与帧合并参数（防止高吞吐输出阻塞 UI 或内存膨胀）
pub const PTY_CHANNEL_CAPACITY: usize = 128;
pub const PTY_COALESCE_MAX_BYTES: usize = 65_536;
pub const PTY_PASTE_LONG_CHARS: usize = 512;
pub const PTY_PASTE_PREVIEW_CHARS: usize = 160;
pub const PTY_SCROLLBACK_LINES: usize = 3_000;

/// 审计连接留存窗口与上限、历史曲线点数
pub const AUDIT_RECENT_TTL_MS: u64 = 60_000;
pub const AUDIT_RECENT_LIMIT: usize = 200;
pub const MAX_HISTORY_POINTS: usize = 28;
pub const NAT_ALPINE_MIN_POLL_MS: u64 = 30_000;

/// Mihomo API 与连通性探测参数
pub const MIHOMO_TIMEOUT_MS: u64 = 3_000;
/// 外层 HTTP 最短等待毫秒数，给 Mihomo 内部测速留出请求开销。
pub const MIHOMO_DELAY_TIMEOUT_MS: u64 = 7_000;
/// 节点与策略组测速默认毫秒数，供内核缺省参数及 UI 初始化共用。
pub const DEFAULT_MIHOMO_DELAY_MS: u64 = 5_000;
/// 节点及策略组测速最短毫秒数，约束 UI 输入和内核校验。
pub const MIHOMO_DELAY_MIN_MS: u64 = 1_000;
/// 节点及策略组测速最长毫秒数，约束 UI 输入和内核校验。
pub const MIHOMO_DELAY_MAX_MS: u64 = 15_000;
pub const MIHOMO_DELAY_TEST_URL: &str = "https://www.gstatic.com/generate_204";
pub const MAX_MIHOMO_CONNECTIONS: usize = 150;
pub const MAX_MIHOMO_RULES: usize = 400;
pub const PROBE_TIMEOUT_MS: u64 = 6_000;
pub const PROBE_USER_AGENT: &str = "Mozilla/5.0";

/// Fixed HTTPS trace endpoints distinguish an IPv4 probe from one requiring DNS.
pub const RELAY_TRACE_IP_URL: &str = "https://1.1.1.1/cdn-cgi/trace";
pub const RELAY_TRACE_DOMAIN_URL: &str = "https://www.cloudflare.com/cdn-cgi/trace";
pub const CONNECTIVITY_PROBES: &[(&str, &str, &str)] = &[
    ("gemini", "Gemini API", "https://generativelanguage.googleapis.com/"),
    ("claude", "Claude", "https://claude.ai/"),
    ("chatgpt", "ChatGPT", "https://chatgpt.com/"),
    ("cloudflare", "Cloudflare", RELAY_TRACE_IP_URL),
    ("google", "Google 204", "https://www.gstatic.com/generate_204"),
];

pub const MIHOMO_GROUP_TYPES: &[&str] = &["Selector", "URLTest", "Fallback", "LoadBalance"];
pub const MIHOMO_PRIORITY_GROUPS: &[&str] = &[
    "PROXY", "Proxy", GROUP_FRONT, "节点选择", "自动选择", "Auto", "Fallback", "漏网之鱼", "GLOBAL",
];

/// 安全校验正则（防命令注入、路径穿越与非法配置）
pub const ALPINE_CONFIG_PATH_PATTERN: &str = r"^/[a-zA-Z0-9._/-]{1,180}$";
pub const NAT_BACKUP_NAME_PATTERN: &str = r"^config\.json\.bak\.[0-9_]{8,24}$";
pub const EXIT_CODE_PATTERN: &str = r"^[a-zA-Z0-9_-]{1,32}$";
pub const PROFILE_ID_PATTERN: &str = r"^[a-zA-Z0-9_-]{1,36}$";
pub const MEMBER_NAME_PATTERN: &str = r"^[a-zA-Z0-9_\u4e00-\u9fa5-]{1,24}$";
pub const NODE_USERNAME_PATTERN: &str = r"^[^\r\n\t:;'\\/\x22]{1,32}$";
pub const INBOUND_TAG_PATTERN: &str = r"^[a-zA-Z0-9_-]{2,32}$";
pub const SSH_USER_PATTERN: &str = r"^[a-zA-Z0-9._-]{1,32}$";
pub const DOMAIN_NAME_PATTERN: &str =
    r"^(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+[A-Za-z](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])$";
pub const EMAIL_PATTERN: &str = r"^[A-Za-z0-9_+%-]+(?:\.[A-Za-z0-9_+%-]+)*@(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+[A-Za-z]{2,63}$";
pub const CERT_PATH_PATTERN: &str = r"^(/[A-Za-z0-9._-]+)+$";

/// 端口、协议、拓扑与计费白名单
pub const STANDARD_TLS_PORT: u16 = 443;
/// ACME HTTP-01 校验的标准入口，供向导生成端口检查列表。
pub const ACME_HTTP_PORT: u16 = 80;
pub const MIN_HIGH_LISTEN_PORT: u16 = 1024;
pub const SUPPORTED_INBOUND_PROTOS: &[&str] = &[
    "vless", "vmess", "trojan", "shadowsocks", "hysteria2", "tuic", "anytls", "socks", "http",
    "mixed", "wireguard",
];
pub const TLS_INBOUND_PROTOS: &[&str] = &["hysteria2", "tuic", "anytls", "trojan", "vmess"];
pub const SS2022_DEFAULT_METHOD: &str = "2022-blake3-aes-128-gcm";
pub const TOPOLOGY_ROLES: &[&str] = &["", "front", "landing", "standalone"];
pub const TRAFFIC_BILLING_MODES: &[&str] = &["", "bidirectional", "unidirectional", "max_direction"];
/// 账单月流量重置日边界（1–31）与默认统计时区偏移（UTC+8 = 480 分钟）
pub const TRAFFIC_RESET_DAY_MIN: u8 = 1;
pub const TRAFFIC_RESET_DAY_MAX: u8 = 31;
pub const TRAFFIC_CYCLE_DEFAULT_TZ_OFFSET_MIN: i16 = 480;
pub const TRAFFIC_CYCLE_TZ_MIN: i16 = -720;
pub const TRAFFIC_CYCLE_TZ_MAX: i16 = 840;
/// 人工校准单向流量字节上限（10 PB，防溢出与畸形输入）
pub const TRAFFIC_CALIBRATION_MAX_BYTES: u64 = 10_000_000_000_000_000;
/// 舰队卡片默认尺寸档位（compact / comfortable / wide）
pub const DEFAULT_FLEET_CARD_SCALE: &str = "comfortable";
/// Non-sensitive provider inventory kept in flattened configuration extras.
pub const ASSET_DETAILS_KEY: &str = "assetDetails";

/// 从零搭建向导与官方安装源常量
pub const ACME_DATA_DIR: &str = "/var/lib/sing-box/acme";
pub const CERT_DIR: &str = "/etc/sing-box/certs";
pub const DEFAULT_WS_PATH: &str = "/nodedeck";
pub const SINGBOX_MIN_VER_ANYTLS: &str = "1.12.0";
pub const SINGBOX_BLOCK_REMOVED_VER: &str = "1.13.0";
pub const INBOUND_APPLY_TIMEOUT_MS: u64 = 120_000;
pub const PROVISION_PREFLIGHT_TIMEOUT_MS: u64 = 20_000;
pub const PROVISION_INSTALL_TIMEOUT_MS: u64 = 300_000;
pub const SINGBOX_RELEASE_API: &str =
    "https://api.github.com/repos/SagerNet/sing-box/releases/latest";
pub const SINGBOX_RELEASE_DOWNLOAD: &str =
    "https://github.com/SagerNet/sing-box/releases/download";
pub const ORIGIN_PEM_MAX_BYTES: usize = 65_536;
pub const RELEASE_CONNECT_TIMEOUT_SECS: u64 = 15;
pub const RELEASE_DOWNLOAD_TIMEOUT_SECS: u64 = 180;
pub const SINGBOX_APT_KEY_URL: &str = "https://sing-box.app/gpg.key";
pub const SINGBOX_APT_URI: &str = "https://deb.sagernet.org/";

/// DoH 解析与 Cloudflare 橙云检测常量
pub const DOH_ENDPOINTS: &[&str] = &[
    "https://dns.alidns.com/resolve",
    "https://cloudflare-dns.com/dns-query",
];
pub const DOH_TIMEOUT_MS: u64 = 5_000;
pub const SETUP_MAX_CHECK_PORTS: usize = 8;
pub const CF_PROXY_WARNING: &str =
    "解析结果疑似 Cloudflare 橙云代理。请切换到「仅 DNS」（灰云），等待解析生效后重新检测。";

pub const CF_IPV4_PREFIXES: &[([u8; 4], u32)] = &[
    ([173, 245, 48, 0], 20), ([103, 21, 244, 0], 22), ([103, 22, 200, 0], 22),
    ([103, 31, 4, 0], 22), ([141, 101, 64, 0], 18), ([108, 162, 192, 0], 18),
    ([190, 93, 240, 0], 20), ([188, 114, 96, 0], 20), ([197, 234, 240, 0], 22),
    ([198, 41, 128, 0], 17), ([162, 158, 0, 0], 15), ([104, 16, 0, 0], 13),
    ([104, 24, 0, 0], 14), ([172, 64, 0, 0], 13), ([131, 0, 72, 0], 22),
];

pub const CF_IPV6_PREFIXES: &[(u32, u32)] = &[
    (0x2400_cb00, 32), (0x2606_4700, 32), (0x2803_f800, 32), (0x2405_b500, 32),
    (0x2405_8100, 32), (0x2a06_98c0, 29), (0x2c0f_f248, 32),
];

/// 健康评估与预警阈值（总览/审计/资产统一引用）
pub const CPU_WARN_PCT: f64 = 55.0;
pub const CPU_DANGER_PCT: f64 = 80.0;
pub const MEM_WARN_PCT: f64 = 70.0;
pub const MEM_DANGER_PCT: f64 = 85.0;
pub const DISK_DANGER_PCT: f64 = 85.0;
pub const TRAFFIC_WARN_PCT: f64 = 80.0;
pub const TCP_RETRANS_WARN_PCT: f64 = 1.0;
pub const EXPIRY_DANGER_DAYS: i64 = 3;
pub const EXPIRY_WARN_DAYS: i64 = 7;
pub const SUSPICIOUS_SUBNET_COUNT: usize = 3;
pub const WG_HANDSHAKE_WARN_SEC: u64 = 180;
pub const CONNTRACK_WARN_PCT: f64 = 70.0;
pub const CONNTRACK_DANGER_PCT: f64 = 85.0;
pub const NIC_DROP_WARN_DELTA: u64 = 5;
pub const NIC_DROP_DANGER_DELTA: u64 = 50;
pub const NIC_DROP_WARN_PCT: f64 = 0.2;
pub const SYN_RECV_WARN_COUNT: u64 = 30;
pub const FLOOD_MIN_RX_BPS: u64 = 200_000;
pub const FLOOD_RATIO_WARN: u64 = 3;
pub const MIHOMO_DELAY_GOOD_MS: u64 = 120;
pub const MIHOMO_DELAY_WARN_MS: u64 = 300;
pub const PROBE_GOOD_MS: u64 = 600;
pub const PROBE_WARN_MS: u64 = 1400;

/// Apple 定位域也在国内子集中，单列供顺序门禁复用。
pub const EXPORT_APPLE_LOCATION_DOMAIN: &str = "gs-loc.apple.com";

/// 13 域防送中/防定位上报清单（与远端探针严格对齐）
pub const EXPORT_ANTI_LOCATION_DOMAINS: &[&str] = &[
    "locationhistory-pa.googleapis.com",
    "footprints-pa.googleapis.com",
    "timeline.google.com",
    "locationreporting-pa.googleapis.com",
    "geomobileservices-pa.googleapis.com",
    "gls.android.com",
    "supl.google.com",
    "gllto.glpals.com",
    "gllto1.glpals.com",
    "gllto2.glpals.com",
    "location.services.mozilla.com",
    EXPORT_APPLE_LOCATION_DOMAIN,
    "gs-loc-cn.apple.com",
];

/// 高风险定位上报前 5 域（供审计标红）
pub const SUSPICIOUS_LOCATION_DOMAINS: &[&str] = &[
    "locationhistory-pa.googleapis.com",
    "footprints-pa.googleapis.com",
    "timeline.google.com",
    "locationreporting-pa.googleapis.com",
    "geomobileservices-pa.googleapis.com",
];

/// 三形态离线导出共享 AI 规则集清单
pub const EXPORT_AI_RULE_PROVIDERS: &[(&str, &str)] = &[
    ("openai_domain", "geosite/openai.mrs"),
    ("anthropic_domain", "geosite/anthropic.mrs"),
    ("gemini_domain", "geosite/google-gemini.mrs"),
    ("ai_domain", "geosite/category-ai-!cn.mrs"),
];

/// 共享 MRS 注册表（键、镜像相对路径、行为）。键决定磁盘文件名，厂商子集必须独立缓存。
pub const EXPORT_SHARED_RULE_PROVIDERS: &[(&str, &str, &str)] = &[
    ("private_domain", "geosite/private.mrs", "domain"),
    ("private_ip", "geoip/private.mrs", "ipcidr"),
    ("github_domain", "geosite/github.mrs", "domain"),
    ("apple_cn_domain", "geosite/apple@cn.mrs", "domain"),
    ("microsoft_cn_domain", "geosite/microsoft@cn.mrs", "domain"),
    ("proxy_domain", "geosite/geolocation-!cn.mrs", "domain"),
    ("cn_domain", "geosite/cn.mrs", "domain"),
    ("cn_ip", "geoip/cn.mrs", "ipcidr"),
];
/// 非极简布局的专用分组，增删必须同步其路由目标。
pub const EXPORT_SERVICE_RULE_PROVIDERS: &[(&str, &str, &str)] = &[
    ("youtube_domain", "geosite/youtube.mrs", "domain"),
    ("netflix_domain", "geosite/netflix.mrs", "domain"),
    ("google_domain", "geosite/google.mrs", "domain"),
    ("telegram_domain", "geosite/telegram.mrs", "domain"),
    ("telegram_ip", "geoip/telegram.mrs", "ipcidr"),
];
/// MRS 本地缓存目录和更新周期（秒），影响离线复用与刷新频率。
pub const EXPORT_RULE_CACHE_DIR: &str = "./ruleset";
pub const EXPORT_RULE_INTERVAL_SEC: u64 = 86_400;
/// 禁用旧版全量厂商库和同名缓存，防止离线回退误直连。
pub const EXPORT_CN_ONLY_VENDORS: &[&str] = &["apple", "microsoft"];
/// Mihomo 内置目标，无需定义节点或策略组，导出校验和 Bettbox 消歧共用。
pub const EXPORT_BUILTIN_TARGETS: &[&str] = &["DIRECT", "REJECT", "REJECT-DROP", "PASS", "COMPATIBLE"];
/// 两种 YAML 配置的 TCP 保活探测间隔（秒）。
pub const EXPORT_KEEP_ALIVE_INTERVAL_SEC: u64 = 30;
/// 两种 YAML 配置的 TCP 连接空闲到首次保活探测的时间（秒）。
pub const EXPORT_KEEP_ALIVE_IDLE_SEC: u64 = 15;

/// 国内 STUN 拦截，海外 STUN 固定走落地，调整会改变 WebRTC 暴露的出口。
pub const EXPORT_CN_STUN_DOMAINS: &[&str] = &[
    "stun.miwifi.com", "stun.qq.com", "stun.chat.bilibili.com", "stun.hitv.com", "stun.cdnbye.com",
];
pub const EXPORT_OVERSEAS_STUN_DOMAINS: &[&str] = &[
    "stun.l.google.com", "stun.cloudflare.com", "global.stun.twilio.com",
    "stun.stunprotocol.org", "stun.nextcloud.com", "stun.sipgate.net",
];
/// Play 服务同时用于海外路由和 DoH 特例，必须优先于国内后缀。
pub const EXPORT_GOOGLE_CN_DOMAIN: &str = "googleapis.cn";
/// 出口体检、登录与挑战域固定走落地，删减可能导致认证与业务出口不同。
pub const EXPORT_PROXY_EXIT_DOMAINS: &[&str] = &[
    "ipinfo.io", "ippure.com", "ipure.dev", "scamalytics.com", "ipqualityscore.com",
    "browserleaks.com", "ipleak.net", "whoer.net", "ip.net.coffee", "ip.sb", "ip.skk.moe",
    "ping0.cc", "iplark.com", "accounts.google.com", "apis.google.com", "oauth2.googleapis.com",
    EXPORT_GOOGLE_CN_DOMAIN, "challenges.cloudflare.com",
];
/// AI 核心接口优先于通用 Google 与国内规则集，调整会影响登录和模型请求。
pub const EXPORT_AI_CORE_DOMAINS: &[&str] = &[
    "aicode.googleapis.com", "generativelanguage.googleapis.com", "aistudio.google.com",
    "makersuite.google.com", "alkalimakersuite-pa.clients6.google.com", "ai.google.dev",
    "deepmind.com", "deepmind.google", "notebooklm.google.com", "labs.google",
    "jules.google.com", "antigravity.google", "gemini.google.com",
    "cloudcode-pa.googleapis.com", "daily-cloudcode-pa.googleapis.com", "aiplatform.googleapis.com",
    "proactivebackend-pa.googleapis.com", "robinfrontend-pa.googleapis.com",
    "openai.com", "chatgpt.com", "oaistatic.com", "oaiusercontent.com", "sora.com",
    "livekit.cloud", "ai.com", "anthropic.com", "claude.ai", "claude.com",
    "claudeusercontent.com", "clau.de", "x.ai", "grok.com", "perplexity.ai",
    "cursor.sh", "cursor.com",
];
/// 流媒体精确域先于 Google 大集，避免视频流错组。
pub const EXPORT_MEDIA_DOMAINS: &[&str] = &[
    "googlevideo.com", "youtube.com", "youtu.be", "ytimg.com", "ggpht.com",
];
/// 只放行厂商的国内后缀，扩大范围会覆盖海外业务。
pub const EXPORT_VENDOR_DIRECT_DOMAINS: &[&str] = &["zoom.com.cn", "amazon.cn", "amazonaws.com.cn"];

/// 国内解析策略排在 Play 特例之后，扩大集合会改变真实地址解析出口。
pub const EXPORT_DOMESTIC_DNS_POLICIES: &[&str] = &[
    "rule-set:private_domain,apple_cn_domain,microsoft_cn_domain,cn_domain", "+.cn",
];
/// Fake-IP 黑名单仅豁免指定规则集、支付银行、连通性探测、校时与局域网服务。
/// 禁止通配整个 cn 后缀，额外国内域由 EXPORT_CN_EXTRA_DIRECT_DOMAINS 补入。
pub const EXPORT_FAKE_IP_FILTER_ENTRIES: &[&str] = &[
    "rule-set:private_domain", "rule-set:cn_domain", "+.alipay.com", "+.alipayobjects.com",
    "+.tenpay.com", "+.unionpay.com", "+.weixin.qq.com", "+.wechat.com", "localhost.ptlogin2.qq.com",
    "+.icbc.com.cn", "+.ccb.com", "+.boc.cn", "+.abchina.com", "+.cmbchina.com",
    "connectivitycheck.gstatic.com", "connectivitycheck.android.com", "captive.apple.com",
    "+.msftconnecttest.com", "+.msftncsi.com", "+.ntp.org", "time.*.com", "ntp.*.com",
    "time.windows.com", "+.lan", "+.local", "+.localhost", "+.home.arpa",
];
/// 虚拟地址池影响本机路由，改动前应检查地址段冲突。
pub const EXPORT_FAKE_IP_RANGE: &str = "198.18.0.1/16";
/// 双栈 TUN 实验模式 IPv6 Fake-IP 虚拟池（与 TUN ULA 段 fdfe:dcba:9877::1/126 隔离，避免网段冲突）。
pub const EXPORT_FAKE_IP_RANGE6: &str = "fdfe:dcba:9876::/64";
/// 强制识别关键服务，跳过局域网与证书敏感业务，避免错误改写目标。
pub const EXPORT_SNIFFER_FORCE_DOMAINS: &[&str] = &["+.google.com", "+.youtube.com", "+.github.com"];
pub const EXPORT_SNIFFER_SKIP_DOMAINS: &[&str] = &[
    "Mijia Cloud", "+.lan", "+.local", "+.push.apple.com", "+.wechat.com", "+.weixin.qq.com",
];
/// 仅 HTTP 端口允许重写目标，TLS 和 QUIC 只识别域名。
pub const EXPORT_SNIFFER_HTTP_PORTS: (u16, &str) = (80, "8080-8880");
pub const EXPORT_SNIFFER_TLS_PORTS: &[u16] = &[443, 8443];

/// 订阅公告和高倍率节点的排除表达式，调整会改变前置候选池。
pub const INFO_FILTER_RE2: &str = "剩余|到期|重置|官网|套餐|流量|订阅|续费|更新|公告|网址|群组|客服|故障|说明|过期|邀请|返利|工单|Expire|Traffic|Reset|Website";
pub const HIGH_MULT_RE2: &str = r"(?:^|[^0-9.])(?:1\.0*[1-9]\d*|(?:[2-9]|[1-9]\d+)(?:\.\d+)?)\s*(?:[xX×]|倍)|(?:倍率\s*[:：=]?\s*|×\s*)(?:1\.0*[1-9]\d*|(?:[2-9]|[1-9]\d+)(?:\.\d+)?)(?:$|[^a-zA-Z0-9.])|(?:^|[^a-zA-Z0-9.])[xX](?:1\.0*[1-9]\d*|(?:[2-9]|[1-579]\d|6[0-35-9]|8[0-57-9]|[1-9]\d{2,})(?:\.\d+)?)(?:$|[^a-zA-Z0-9.])";

/// 亚太低延迟前置优选正则（Go RE2 兼容）
pub const EXPORT_APAC_FILTER_RE2: &str = r"(?i)(?:香港|台湾|日本|东京|大阪|新加坡|韩国|澳门|Hong\s*Kong|Taiwan|Japan|Tokyo|Osaka|Singapore|Korea|Macau|(?:^|[^a-zA-Z])(?:HK|TW|JP|SG|KR|MO)(?:$|[^a-zA-Z]))";

/// 全平台 YAML 引用机场订阅的 provider 键，须与各组 use 一致。
pub const EXPORT_FRONT_PROVIDER: &str = "front_airport";
/// 机场订阅下载后的本地缓存文件，相对于客户端配置目录。
pub const EXPORT_FRONT_CACHE_PATH: &str = "./proxies/front_airport.yaml";
/// 机场订阅刷新间隔（秒），独立于规则集更新周期。
pub const EXPORT_FRONT_REFRESH_SEC: u64 = 86_400;
/// 机场订阅请求使用的客户端标识，影响服务商返回的配置格式。
pub const EXPORT_FRONT_USER_AGENT: &str = "clash.meta/v1.19.34";
/// 订阅节点健康检查间隔（秒）。
pub const EXPORT_FRONT_HEALTH_SEC: u64 = 600;
/// 前置测速组重新测速的间隔（秒）。
pub const EXPORT_URL_TEST_INTERVAL_SEC: u64 = 300;
/// 前置测速组切换节点所需的延迟差（毫秒）。
pub const EXPORT_URL_TEST_TOLERANCE_MS: u64 = 80;
/// 故障转移组的可用性检查间隔（秒）。
pub const EXPORT_FALLBACK_INTERVAL_SEC: u64 = 120;
/// 故障转移组单次检查超时（毫秒）。
pub const EXPORT_FALLBACK_TIMEOUT_MS: u64 = 3000;
/// 纯自建双直连的故障转移和自动测速间隔（秒），决定主线恢复后的复查频率。
pub const EXPORT_DIRECT_PAIR_INTERVAL_SEC: u64 = 60;
/// 双直连单次探测超时（毫秒），超时的线路在本轮视为不可用。
pub const EXPORT_DIRECT_PAIR_TIMEOUT_MS: u64 = 2000;
/// 双直连仅在自动测速模式下按延迟差切换（毫秒），故障转移始终按顺序选线。
pub const EXPORT_DIRECT_PAIR_TOLERANCE_MS: u64 = 250;

/// 独立实验导出布局标识。默认导出不使用此布局。
pub const EXPORT_DUAL_STACK_TUN_LAYOUT: &str = "dual_stack_tun";
/// 实验配置标记供成品 lint 选择双栈 TUN 护栏，不改变旧 YAML 护栏。
pub const EXPORT_DUAL_STACK_TUN_MARKER: &str = "# NodeDeck experiment: dual-stack-tun-leakproof-v1";
/// 固定入口名称，按优先顺序同时用于测速、故障转移和成品校验。
pub const EXPORT_DUAL_STACK_ENTRIES: [&str; 3] = ["Entry-A-v4", "Entry-B-v4", "Entry-A-v6"];
/// 两个地址族的全部本机 DNS 查询均由 TUN 接管。
pub const EXPORT_DUAL_STACK_DNS_HIJACK: [&str; 2] = ["0.0.0.0:53", "[::]:53"];
/// Mihomo v1.19.35 的 TUN IPv6 ULA 地址必须以数组形式输出。
pub const EXPORT_DUAL_STACK_TUN_INET6_ADDRESS: &str = "fdfe:dcba:9877::1/126";
/// 实验模式直连的 IPv4 私网、回环、链路本地与多播段。
pub const EXPORT_DUAL_STACK_PRIVATE_CIDRS4: &[&str] = &[
    "0.0.0.0/8",
    "10.0.0.0/8",
    "100.64.0.0/10",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.0.0.0/24",
    "192.168.0.0/16",
    "224.0.0.0/4",
    "240.0.0.0/4",
];
/// 实验模式直连的 IPv6 回环、ULA、链路本地与多播段。
pub const EXPORT_DUAL_STACK_PRIVATE_CIDRS6: &[&str] =
    &["::/128", "::1/128", "fc00::/7", "fe80::/10", "ff00::/8"];
/// 国内即时通讯域名必须先于境外 STUN 阻断，保留国内语音通话。
pub const EXPORT_DUAL_STACK_CN_IM_DOMAINS: &[&str] = &[
    "qq.com",
    "wechat.com",
    "weixin.com",
    "weixin.qq.com",
    "qpic.cn",
    "qlogo.cn",
    "gtimg.cn",
    "tenpay.com",
];
/// 境外 STUN 常用 UDP 端口，范围项按 Mihomo DST-PORT 语法输出。
pub const EXPORT_DUAL_STACK_OVERSEAS_STUN_PORTS: &[&str] = &["3478", "3479", "5349", "19302-19309"];
/// 仅实验模式补充的 STUN 域名，避免更改默认模板的路由。
pub const EXPORT_DUAL_STACK_EXTRA_STUN_DOMAINS: &[&str] = &[
    "stun1.l.google.com",
    "stun2.l.google.com",
    "stun3.l.google.com",
    "stun4.l.google.com",
];

/// 链式落地节点拨号和机场分流共用的入口。
pub const GROUP_FRONT: &str = "前置代理";
/// 自建落地选择及指定域名出口。
pub const GROUP_LANDING: &str = "落地出口";
/// 托管地址的运维分流目标。
pub const GROUP_OPS: &str = "🔧 运维通道";
/// 全平台订阅直出选择组。
pub const GROUP_AIRPORT: &str = "🚀 机场直出";
/// 非极简布局的人工智能服务出口。
pub const GROUP_AI: &str = "🤖 AI 服务";
/// 非极简布局的谷歌服务出口。
pub const GROUP_GOOGLE: &str = "🔍 Google 服务";
/// 视频与流媒体服务出口。
pub const GROUP_MEDIA: &str = "🎬 YouTube & 流媒体";
/// 社交服务出口。
pub const GROUP_SOCIAL: &str = "💬 Telegram & 社交";
/// 开发服务出口。
pub const GROUP_GITHUB: &str = "💻 GitHub & 开发";
/// 非极简布局的最终兜底组。
pub const GROUP_DEFAULT: &str = "🐟 漏网之鱼";
/// 纯自建布局的通用代理组。
pub const GROUP_DAILY: &str = "🌐 日常代理";
/// 机场前置故障转移组。
pub const GROUP_STABLE: &str = "🛡️ 前置稳定";
/// 机场自动测速选择组。
pub const GROUP_FAST: &str = "⚡ 前置测速";
/// 多条直连落地的故障转移组。
pub const GROUP_HOME_FALLBACK: &str = "🛡️ 家宽自动切换";
/// 多条自建前置的故障转移组。
pub const GROUP_FRONT_FALLBACK: &str = "🛡️ 自建前置自动切换";

/// 始终使用国内 DoH 并豁免 Fake-IP 的教育域名，独立于国内兜底路由开关。
pub const EXPORT_CN_EXTRA_DIRECT_DOMAINS: &[&str] = &[
    "fenbi.com", "fbcontent.cn", "fbstatic.cn", "yuanfudao.com",
];
/// 仅在启用国内兜底时于通用海外集之前直连，包含教育域名及常用国内服务。
pub const CORE_CN_FALLBACK_DOMAINS: &[&str] = &[
    "fenbi.com", "fbcontent.cn", "fbstatic.cn", "yuanfudao.com",
    "qq.com", "wechat.com", "weixin.qq.com", "alipay.com", "taobao.com", "tmall.com",
    "jd.com", "baidu.com", "bilibili.com", "douyin.com", "163.com", "126.com",
    "weibo.com", "zhihu.com", "aliyun.com", "aliyuncs.com",
];
/// UDP/443 仅豁免内网与国内规则集，改名必须同步嵌套引用。
pub const EXPORT_QUIC_BLOCK_RULE: &str = "AND,((NETWORK,UDP),(DST-PORT,443),(NOT,((OR,((RULE-SET,private_domain),(RULE-SET,private_ip,no-resolve),(RULE-SET,cn_domain),(RULE-SET,cn_ip,no-resolve),(RULE-SET,apple_cn_domain),(RULE-SET,microsoft_cn_domain)))))),REJECT";
/// 静态嗅探例外和动态节点地址合并，避免 Telegram 等连接被改写。
pub const EXPORT_SNIFFER_SKIP_CIDRS: &[&str] = &[
    "91.105.192.0/23", "91.108.4.0/22", "91.108.8.0/21", "91.108.16.0/21",
    "91.108.56.0/22", "95.161.64.0/20", "149.154.160.0/20", "185.76.151.0/24",
    "2001:67c:4e0::/44", "2001:b28:f230::/44", "2a0a:f280::/29",
];
/// 启动解析器与分区 DoH 端点，改变后会影响节点解析和业务 DNS 出口。
pub const EXPORT_DNS_BOOTSTRAP: &[&str] = &["223.5.5.5", "119.29.29.29"];
pub const EXPORT_DNS_DOMESTIC: &[&str] = &[
    "https://223.5.5.5/dns-query",
    "https://1.12.12.12/dns-query",
];
pub const EXPORT_DNS_OVERSEAS: &[&str] = &[
    "https://1.1.1.1/dns-query",
    "https://8.8.8.8/dns-query",
];
/// Bettbox 覆写仅保留宿主的监听、Hosts 与缓存设置。扩展白名单可能引入旧订阅分流策略，造成与 YAML 的 DNS 行为差异。
pub const EXPORT_BETTBOX_PRESERVED_DNS_KEYS: &[&str] = &[
    "listen", "listen-routing-mark", "use-hosts", "use-system-hosts", "cache-algorithm", "cache-max-size",
];

/// MRS 规则集镜像目录：(id, label, base_url)
pub const MRS_MIRRORS: &[(&str, &str, &str)] = &[
    ("testingcf", "TestingCF CDN（默认）", "https://testingcf.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@meta/geo"),
    ("fastly", "Fastly CDN", "https://fastly.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@meta/geo"),
    ("jsdelivr", "jsDelivr CDN", "https://cdn.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@meta/geo"),
];

/// 协议元数据注册表
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub short_label: &'static str,
    pub desc: &'static str,
    pub default_tag: &'static str,
    pub default_port: u16,
    pub default_sni: &'static str,
    pub needs_tls: bool,
    pub transport: &'static str,
    pub wizard_category: &'static str,
}

pub const PROTOCOL_SPECS: &[ProtocolSpec] = &[
    ProtocolSpec { id: "vless", label: "VLESS + Reality", short_label: "VLESS", desc: "TLS/Reality 伪装 · 支持 XTLS-Vision 与多成员 UUID", default_tag: "vless-reality-in", default_port: 443, default_sni: DEFAULT_SNI, needs_tls: false, transport: "tcp", wizard_category: "no_domain" },
    ProtocolSpec { id: "shadowsocks", label: "Shadowsocks-2022", short_label: "SS-2022", desc: "AEAD-2022 高性能无 SNI · 支持 EIH 多用户", default_tag: "ss2022-in", default_port: 9444, default_sni: "", needs_tls: false, transport: "tcp_udp", wizard_category: "no_domain" },
    ProtocolSpec { id: "hysteria2", label: "Hysteria 2 (QUIC)", short_label: "HY2", desc: "QUIC Brutal 拥塞控制 · 弱网高丢包线路提速", default_tag: "hy2-in", default_port: 443, default_sni: "", needs_tls: true, transport: "udp", wizard_category: "gray_cloud" },
    ProtocolSpec { id: "anytls", label: "AnyTLS", short_label: "ANYTLS", desc: "新一代轻量 TLS 填充协议 (sing-box 1.12+)", default_tag: "anytls-in", default_port: 443, default_sni: "", needs_tls: true, transport: "tcp", wizard_category: "gray_cloud" },
    ProtocolSpec { id: "trojan", label: "Trojan (TLS)", short_label: "TROJAN", desc: "伪装标准 HTTPS 流量 · 多密码用户", default_tag: "trojan-in", default_port: 443, default_sni: "", needs_tls: true, transport: "tcp", wizard_category: "gray_cloud" },
    ProtocolSpec { id: "tuic", label: "TUIC v5 (QUIC)", short_label: "TUIC", desc: "0-RTT QUIC 多路复用 · UUID + 密码双因子", default_tag: "tuic-in", default_port: 443, default_sni: "", needs_tls: true, transport: "udp", wizard_category: "gray_cloud" },
    ProtocolSpec { id: "vmess", label: "VMess (WS / TLS)", short_label: "VMESS", desc: "WebSocket + TLS · 可套 Cloudflare 橙云 CDN", default_tag: "vmess-ws-in", default_port: 443, default_sni: "", needs_tls: true, transport: "tcp", wizard_category: "cdn" },
    ProtocolSpec { id: "socks", label: "SOCKS5", short_label: "SOCKS5", desc: "家宽 NAT 链式落地主力 · 低内存零加密开销", default_tag: "socks-in-25000", default_port: 25000, default_sni: "", needs_tls: false, transport: "tcp_udp", wizard_category: "extra" },
    ProtocolSpec { id: "http", label: "HTTP 代理", short_label: "HTTP", desc: "标准 HTTP/CONNECT 代理 · 账号密码鉴权", default_tag: "http-in", default_port: 25001, default_sni: "", needs_tls: false, transport: "tcp", wizard_category: "extra" },
    ProtocolSpec { id: "mixed", label: "Mixed 混合代理", short_label: "MIXED", desc: "单端口同时兼容 SOCKS5 + HTTP", default_tag: "mixed-in", default_port: 25002, default_sni: "", needs_tls: false, transport: "tcp_udp", wizard_category: "extra" },
    ProtocolSpec { id: "wireguard", label: "WireGuard", short_label: "WG", desc: "三层内核加密隧道 · 适合双机内网互联", default_tag: "wg-in", default_port: 51820, default_sni: "", needs_tls: false, transport: "udp", wizard_category: "extra" },
];

pub fn protocol_spec(id: &str) -> Option<&'static ProtocolSpec> {
    let lower = id.trim().to_ascii_lowercase();
    PROTOCOL_SPECS.iter().find(|p| p.id == lower)
}

/// 终端内置快捷命令
pub const DEFAULT_TERMINAL_SNIPPETS: &[(&str, &str, &str)] = &[
    ("builtin_sb", "sing-box 脚本面板 (sb)", "sb"),
    ("builtin_mem", "内存与系统负载", "free -m && uptime"),
    ("builtin_ports", "查看监听端口", "ss -tulnp 2>/dev/null || netstat -tulnp"),
    ("builtin_status", "sing-box 服务状态", "systemctl status sing-box --no-pager 2>/dev/null || rc-service sing-box status"),
    ("builtin_ledger", "查看成员流量账本", "cat /var/lib/nodedeck/traffic_ledger.json 2>/dev/null || cat /etc/sing-box/traffic_ledger.json"),
    ("builtin_tcp", "查看 TCP 重传与连接状态", "ss -tin '( sport = :443 or sport = :8443 )' 2>/dev/null | head -n 60"),
];

/// 向导与体检外部官方链接（统一交由系统默认浏览器打开）
pub const EXTERNAL_DNS_LINKS: &[(&str, &str)] = &[
    ("Cloudflare DNS", "https://dash.cloudflare.com/"),
    ("阿里云 DNS", "https://dns.console.aliyun.com/"),
    ("腾讯云 DNSPod", "https://console.dnspod.cn/dns/list"),
    ("Namecheap DNS", "https://ap.www.namecheap.com/domains/list/"),
];
pub const EXTERNAL_FIREWALL_LINKS: &[(&str, &str)] = &[
    ("阿里云安全组", "https://ecs.console.aliyun.com/"),
    ("腾讯云安全组", "https://console.cloud.tencent.com/cvm/securitygroup"),
];
pub const EXTERNAL_CLIENT_LINKS: &[(&str, &str)] = &[
    ("Clash Verge Rev", "https://github.com/clash-verge-rev/clash-verge-rev/releases"),
    ("FlClash", "https://github.com/chen08209/FlClash/releases"),
    ("sing-box", "https://github.com/SagerNet/sing-box/releases"),
];
pub const EXTERNAL_IP_CHECKERS: &[(&str, &str)] = &[
    ("IPPure", "https://ippure.com/"),
    ("ipure.dev", "https://ipure.dev/ip/"),
    ("Scamalytics", "https://scamalytics.com/ip/"),
];

/// 全节点扫描并发上限，避免同时建立过多 SSH 连接。
pub const NODE_SCAN_CONCURRENCY: usize = 8;
/// 路由语义识别使用的迅雷/P2P 域名后缀。
pub const P2P_DOMAIN_SUFFIXES: &[&str] = &["xunlei.com", "sandai.net", "xycdn.com"];

/// 仅供内存演示后端使用，延迟以毫秒计，流量增量以字节计。
pub const DEMO_VERSION: &str = "1.12.14";
pub const DEMO_LATENCY_MS: u64 = 36;
pub const DEMO_TRAFFIC_INCREMENT_BYTES: u64 = 65_536;
pub const DEMO_EXPORT_ROOT: &str = "memory://exports";
pub const DEMO_TERMINAL_GREETING: &str = "NodeDeck Demo · offline terminal\r\n$ ";
pub const DEMO_TERMINAL_UNSUPPORTED: &str = "Demo: command unavailable";

/// 桌面命令、窗口和事件共用标识。
pub const DEMO_ARG: &str = "--demo";
pub const DEMO_DATA_DIR: &str = "memory://";
pub const MAIN_WINDOW: &str = "main";
pub const PTY_EVENT: &str = "pty-event";
/// 窗口显隐/托盘最小化状态变更事件（前端用于自动暂停/恢复后台轮询）
pub const WINDOW_VISIBILITY_EVENT: &str = "window-visibility-changed";
/// 避免短于 400 毫秒的重复轮询覆盖速率基准。
pub const AUDIT_MIN_SAMPLE_MS: u64 = 400;
/// 审计速率计算允许的最大有效采样间隔（毫秒），超过后判为断档并重建基线。
pub const AUDIT_MAX_RATE_GAP_MS: u64 = 120_000;
/// 审计批量断开预检计划有效期（毫秒），防止过期快照误断新连接。
pub const AUDIT_DISCONNECT_PLAN_TTL_MS: u64 = 15_000;
/// 成员作用域严禁接受的全局通配哨兵与未归属展示名。
pub const AUDIT_GLOBAL_SENTINEL: &str = "__ALL__";
pub const UNATTRIBUTED_MEMBER_LABEL: &str = "未标注";
/// SSH 指数退避基数、上限与空闲连接回收时长（毫秒/秒）。
pub const SSH_BACKOFF_BASE_MS: u64 = 1_000;
pub const SSH_BACKOFF_MAX_MS: u64 = 60_000;
pub const SSH_IDLE_SESSION_TTL_SECS: u64 = 120;

/// 本机监控快照与历史曲线持久化缓存（与 config.json 物理隔离，重启与断网仍可查看上次记录）
pub const TELEMETRY_CACHE_FILE_NAME: &str = "telemetry_cache.json";
/// 本机缓存单节点最多保留的采样点数，控制内存与文件体积上限。
pub const TELEMETRY_LOCAL_MAX_SAMPLES: usize = 720;
/// v2 本机缓存保留原始 FIFO 样本及单调序号。
pub const TELEMETRY_CACHE_VERSION: u32 = 2;
/// v1 迁移容忍最多五分钟的快钟，剔除不足半秒的重复派生速率。
pub const TELEMETRY_FUTURE_TOLERANCE_MS: u64 = 300_000;
pub const TELEMETRY_MIN_LEGACY_RATE_DELTA_MS: u64 = 500;
/// v3 UTC 时间槽（毫秒）。
pub const TELEMETRY_SLOT_MS: u64 = TELEMETRY_V3_SAMPLE_INTERVAL_SECS * 1_000;
/// 仅清理 24 小时未写入且已脱离配置、内存帧的节点，每 6 小时复查。
pub const ORPHAN_CACHE_TTL_MS: u64 = 24 * 60 * 60 * 1_000;
pub const ORPHAN_RECHECK_SECS: u64 = 6 * 60 * 60;
/// 防止并发采样过近造成虚高的网速（秒）。
pub const TELEMETRY_MIN_RATE_DELTA_SEC: f64 = 0.8;
/// 桌面轻采最大并发、默认节点数、上限及间隔范围（秒）。
pub const MONITOR_CONCURRENCY: usize = 4;
pub const MONITOR_DEFAULT_NODES: usize = 8;
pub const MONITOR_MAX_NODES: usize = 16;
pub const MONITOR_IDLE_DEFAULT_SEC: u64 = 30;
pub const MONITOR_IDLE_MIN_SEC: u64 = 15;
pub const MONITOR_IDLE_MAX_SEC: u64 = 120;
/// 本机缓存单文件体积硬上限（4 MB），超限时自动按时间裁剪最旧采样点。
pub const TELEMETRY_LOCAL_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Coalesce simultaneous overview, probe, and audit updates before writing.
pub const TELEMETRY_FLUSH_MS: u64 = 350;
/// Compressed, credential-free v3 mirrors share a process-wide disk budget.
pub const V3_MIRROR_DIR: &str = "v3_mirror";
pub const V3_MIRROR_MAX_BYTES: u64 = 16 * 1024 * 1024;
pub const V3_MIRROR_OVERLAP_SEC: u64 = 60;
pub const V3_PAGE_MAX_ROWS: usize = 4096;
pub const V3_PAGE_MAX_BYTES: usize = 2 * 1024 * 1024;
pub const V3_PAGE_GZIP_BYTES: usize = 120 * 1024;
pub const LEGACY_PAGE_MAX_ROWS: usize = 512;
pub const LEGACY_PAGE_MAX_BYTES: usize = 128 * 1024;
/// 网卡相邻计数推算速率的最大有效时间差（秒）；跨长断档不推算失真平均速率。
pub const TELEMETRY_MAX_RATE_DELTA_SEC: f64 = 120.0;
/// 趋势曲线断档切段阈值（毫秒）；超过该间隔自动断线不画假直线，前后端共用。
pub const TELEMETRY_GAP_BREAK_MS: u64 = 120_000;
/// 本机与远端样本合并时的同桶去重窗口（毫秒）；采用固定起始锚点防止连续 5 秒点折叠。
pub const TELEMETRY_MERGE_BUCKET_MS: u64 = 4_000;

/// VPS 硬盘持久化历史存储、自动清理与健康监测统一阈值（前后端与远端探针同源）。
pub const REMOTE_HISTORY_ALLOWED_RETENTION_DAYS: &[u32] = &[1, 3, 7, 14, 30];
pub const REMOTE_HISTORY_DEFAULT_RETENTION_DAYS: u32 = 7;
pub const REMOTE_HISTORY_MAX_BYTES: u64 = 2 * 1024 * 1024;
pub const REMOTE_LEDGER_SCHEMA_VERSION: u32 = 2;
/// 远端守护进程超过该秒数未落盘时判定为疑似卡死告警。
pub const REMOTE_LEDGER_STALE_SEC: u64 = 180;
/// 远端单次历史曲线查询允许的时间跨度（小时）白名单。
pub const REMOTE_HISTORY_ALLOWED_HOURS: &[u32] = &[1, 6, 24, 168];
/// 远端存储接近配额比例（%）与低盘保护触发/迟滞恢复阈值。
pub const STORAGE_NEAR_LIMIT_PCT: u64 = 85;
pub const STORAGE_LOW_DISK_FREE_BYTES: u64 = 512 * 1024 * 1024;
pub const STORAGE_LOW_DISK_USED_PCT: f64 = 92.0;
pub const STORAGE_RECOVER_DISK_FREE_BYTES: u64 = 768 * 1024 * 1024;
pub const STORAGE_RECOVER_DISK_USED_PCT: f64 = 90.0;

/// 成员多人共用风险判定阈值（IPv4 细段 /24 + 运营商同池 /16，IPv6 细段 /64 + 委派池 /48）。
pub const MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD: usize = 2;
pub const MEMBER_SHARING_ROAMING_SUBNET_THRESHOLD: usize = 2;
pub const MEMBER_SHARING_CARRIER_PREFIX_V4: u8 = 16;
pub const MEMBER_SHARING_CARRIER_PREFIX_V6: u8 = 48;
/// 跨段并发确认为高风险的最短持续时长（秒）及相邻采样最大间隔（秒），降低切网残留误报。
pub const MEMBER_SHARING_SUSTAIN_MIN_SECS: u64 = 10;
pub const MEMBER_SHARING_SUSTAIN_MAX_GAP_SECS: u64 = 45;
pub const MEMBER_SHARING_WINDOW_SEC: u64 = 86_400;
pub const MEMBER_IP_HISTORY_MAX_ENTRIES: usize = 24;
pub const MEMBER_SHARING_MAX_TRUSTED_CIDRS: usize = 32;

/// v3 独立遥测守护与三网探针协议版本、存储上限及窗口网格（全仓与远端同源）。
pub const REMOTE_TELEMETRY_SCHEMA_VERSION: u32 = 3;
/// Linux IFNAMSIZ excludes one terminating NUL byte from usable names.
pub const PROBE_INTERFACE_MAX_BYTES: usize = 15;
/// v3 受管目录 `/var/lib/nodedeck/` 总字节硬上限（4 MiB，包含账本、热/温/冷时序与元数据预留）。
pub const REMOTE_V3_MAX_BYTES: u64 = 4 * 1024 * 1024;
/// v3 独立系统采样守护默认周期（秒），对齐 15 分钟 30 秒实时桶。
pub const TELEMETRY_V3_SAMPLE_INTERVAL_SECS: u64 = 30;
/// 前端与 Rust 共享的标准时间窗标识白名单（严格 5 档）。
pub const TELEMETRY_WINDOWS: &[&str] = &["15m", "1h", "6h", "1d", "7d"];
/// 单图水平像素预算点数下限与硬上限（每点至少 2px，避免锯齿草坪）。
pub const TELEMETRY_PLOT_MIN_POINTS: usize = 48;
pub const TELEMETRY_PLOT_MAX_POINTS: usize = 240;

/// 三网主动探针月流量预算与默认发包周期（十进制 20,000,000 B / 31 天硬上限）。
/// Equal-width recent-history cells used by probe and fleet heat strips.
pub const PROBE_HEAT_SLOT_COUNT: usize = 20;
pub const PROBE_MONTHLY_BUDGET_BYTES: u64 = 20_000_000;
pub const PROBE_ACTIVE_BUDGET_CAP_BYTES: u64 = 18_900_000;
pub const PROBE_STEADY_BUDGET_BYTES: u64 = 17_200_000;
/// 预算优先档（< 20 MB / 31 天）各协议单路周期（毫秒）与单次双向预扣字节。
pub const PROBE_TCP_V4_DEFAULT_INTERVAL_MS: u64 = 240_000;
pub const PROBE_TCP_V6_DEFAULT_INTERVAL_MS: u64 = 300_000;
pub const PROBE_ICMP_DEFAULT_INTERVAL_MS: u64 = 60_000;
/// 高频档（TCPing 60s，约 43 MB / 31 天，由用户显式勾选开启）。
pub const PROBE_HIGH_FREQ_TCP_INTERVAL_MS: u64 = 60_000;
/// 15 分钟摘要允许错过两次 60 秒同步和一个遥测槽，超时后仅作历史展示。
pub const PROBE_SUMMARY_MAX_AGE_MS: u64 = 2 * PROBE_HIGH_FREQ_TCP_INTERVAL_MS + TELEMETRY_SLOT_MS;
pub const PROBE_TCP_V4_EST_BYTES: u64 = 512;
pub const PROBE_TCP_V6_EST_BYTES: u64 = 640;
pub const PROBE_ICMP_EST_BYTES: u64 = 128;

/// 三网探针目标校验、评分基准、阈值与试测/部署硬限。
pub const PROBE_DEFAULT_BASELINE_RTT_MS: u16 = 80;
pub const PROBE_MIN_BASELINE_RTT_MS: u16 = 20;
pub const PROBE_MAX_BASELINE_RTT_MS: u16 = 500;
pub const PROBE_ALLOWED_TIMEOUTS_MS: &[u16] = &[500, 800, 1000, 2000];
pub const PROBE_DEFAULT_ALLOWED_PORTS: &[u16] = &[80, 443];
pub const PROBE_MAX_CATALOG_ENTRIES: usize = 32;
pub const PROBE_TRIAL_ROUNDS: u8 = 5;
pub const PROBE_TRIAL_DEADLINE_MS: u64 = 3_000;
pub const PROBE_TRIAL_COOLDOWN_SECS: u64 = 30;
pub const PROBE_DEPLOY_MAX_CONCURRENCY: usize = 4;
pub const PROBE_DEPLOY_PLAN_TTL_MS: u64 = 600_000;
pub const TELEMETRY_READ_MAX_CONCURRENCY: usize = 8;
pub const TELEMETRY_BG_MAX_CONCURRENCY: usize = 4;
pub const TELEMETRY_BG_SHORT_MAX_CONCURRENCY: usize = 2;

/// 探针视觉与告警阈值（百分点刻度，前后端同源）。
pub const PROBE_LOSS_ON_LINE_PCT: f64 = 1.0;
pub const PROBE_LOSS_ALARM_PCT: f64 = 1.0;
pub const PROBE_LOSS_BREAK_PCT: f64 = 50.0;
pub const PROBE_RETRANS_WARN_PCT: f64 = 1.0;
pub const PROBE_RETRANS_DANGER_PCT: f64 = 3.0;
pub const PROBE_SCORE_GRADE_A: u8 = 85;
pub const PROBE_SCORE_GRADE_B: u8 = 70;

/// Tauri v2 探针部署、试测进度与遥测就绪事件名（前后端统一订阅）。
pub const AGENT_DEPLOY_EVENT: &str = "nodedeck-agent-deploy";
pub const PROBE_TRIAL_EVENT: &str = "nodedeck-probe-trial";
pub const TELEMETRY_READY_EVENT: &str = "nodedeck-telemetry-ready";

/// v2.2 remote page cache bounds cover the complete seven-day 30-second stream.
pub const TELEMETRY_REMOTE_MAX_PAGES: usize = 128;
pub const TELEMETRY_REMOTE_METRIC_CAP: usize = 24_000;
/// Three carriers with two 60s protocols over the complete seven-day window.
pub const TELEMETRY_REMOTE_PROBE_CAP: usize = 7 * 24 * 60 * 3 * 2;
pub const TELEMETRY_FRAME_CACHE_CAP: usize = 80;
/// UTC slot stitching accepts a small server-clock lead and consecutive local samples.
pub const TELEMETRY_REMOTE_FUTURE_MS: u64 = 5_000;
pub const TELEMETRY_LOCAL_STITCH_GAP_MS: u64 = 12_000;
/// Legacy probe continuity is bounded independently of global sequence numbers.
pub const PROBE_JITTER_MIN_WINDOW_MS: u64 = 120_000;
pub const PROBE_JITTER_MAX_WINDOW_MS: u64 = 300_000;

/// Automatic overwrite backup bound and supported device presets.
pub const EXPORT_BACKUP_MAX_FILES: usize = 24;
pub const EXPORT_DEVICE_PRESETS: &[&str] = &["universal", "desktop_ops", "desktop_daily", "mobile_cn"];
/// Mobile captive portal checks and domestic push services bypass proxy DNS.
pub const EXPORT_MOBILE_DIRECT_DOMAINS: &[&str] = &["captive.apple.com", "connectivitycheck.gstatic.com", "connectivitycheck.android.com", "connectivitycheck.platform.hicloud.com", "wifi.vivo.com.cn", "connect.rom.miui.com", "push.apple.com", "push.hicloud.com", "push.vivo.com.cn", "push.xiaomi.com", "push.oppo.com", "push.heytapmobi.com"];

/// Standalone automatic selection and ordered failover group names.
pub const GROUP_SELF_FAST: &str = "⚡ 自动测速";
pub const GROUP_SELF_FALLBACK: &str = "🔄 故障转移";
/// 双栈实验模式可选影音与大流量分流组，默认指向备入口（Entry-B-v4）。
pub const GROUP_DUAL_STACK_MEDIA: &str = "🎬 影音与大流量";

/// 服务端性能与双栈安全基线常量（新机安装、远端体检/应用与单测共享唯一真源）。
/// SSRF 补强拦截网段：覆盖 CGNAT (RFC 6598) 与 IPv4-mapped IPv6，配合 sing-box ip_is_private 使用。
pub const SERVER_TUNING_SSRF_CIDRS: &[&str] = &["100.64.0.0/10", "::ffff:0:0/96"];
/// 落地机与新机默认主备加密 DoH 上游（HTTP/2 多路复用降低突发并发回落，零明文 UDP/53 泄漏）。
pub const SERVER_TUNING_DOH_PRIMARY_HOST: &str = "8.8.8.8";
pub const SERVER_TUNING_DOH_FALLBACK_HOST: &str = "1.1.1.1";
pub const SERVER_TUNING_DOH_PATH: &str = "/dns-query";
/// sing-box DNS 乐观缓存容量（条），提升重复域名命中速度并减少上游突发并发。
pub const SERVER_TUNING_DNS_CACHE_CAPACITY: u32 = 8192;
/// sing-box 进程 Go GC 百分比与调度优先级，降低高吞吐转发时的 GC 停顿与抖动。
pub const SERVER_TUNING_GOGC: u32 = 200;
pub const SERVER_TUNING_NICE: i8 = -5;
/// TCP 黑洞/乱序与软中断预算基线：杜绝 MSS 崩塌、吸收跨商 ECMP 乱序并提升单核收包吞吐。
pub const SERVER_TUNING_TCP_BASE_MSS: u32 = 1280;
pub const SERVER_TUNING_TCP_MTU_PROBE_FLOOR: u32 = 1280;
pub const SERVER_TUNING_TCP_REORDERING: u32 = 10;
pub const SERVER_TUNING_NETDEV_BUDGET_USECS: u32 = 8000;
pub const SERVER_TUNING_NETDEV_BUDGET: u32 = 600;
/// 宿主机小内存分档阈值（MiB）：<= 1024 MiB 启用保守 tcp_mem 与服务内存软硬限防 OOM。
pub const SERVER_TUNING_SMALL_MEM_MIB: u64 = 1024;
/// 远端基线受管文件路径与备份根目录（Drop-in 隔离，回滚不污染系统原始单元）。
pub const SERVER_TUNING_SYSCTL_PATH: &str = "/etc/sysctl.d/99-nodedeck-tuning.conf";
pub const SERVER_TUNING_NIC_SERVICE_PATH: &str = "/etc/systemd/system/nodedeck-nic-tuning.service";
pub const SERVER_TUNING_SINGBOX_DROPIN_PATH: &str =
    "/etc/systemd/system/sing-box.service.d/99-nodedeck-perf.conf";
pub const SERVER_TUNING_JOURNALD_DROPIN_PATH: &str = "/etc/systemd/journald.conf.d/99-nodedeck.conf";
pub const SERVER_TUNING_BACKUP_ROOT: &str = "/var/lib/nodedeck/tuning-backups";
/// 服务端基线体检与应用 RPC 超时（毫秒），含备份、sysctl 与 sing-box check/重载开销。
pub const SERVER_TUNING_RPC_TIMEOUT_MS: u64 = 45_000;
/// 服务端基线支持的角色白名单（不写死任何具体商家或节点名）。
pub const SERVER_TUNING_ROLES: &[&str] = &["front", "landing", "standalone"];

/// Minimum outgoing TCP sample count before computing host retransmission alerts.
pub const PROBE_RETRANS_MIN_OUT_SEGS: u64 = 50;

/// Inline private-network safety rules work before rule-provider files are fetched.
pub const EXPORT_PRIVATE_CIDRS: &[&str] = &["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"];
/// UI-to-generator marker for the configured front group.
pub const EXPORT_CHAIN_FRONT_MARKER: &str = "__front__";
