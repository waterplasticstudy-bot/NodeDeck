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

pub const CONNECTIVITY_PROBES: &[(&str, &str, &str)] = &[
    ("gemini", "Gemini API", "https://generativelanguage.googleapis.com/"),
    ("claude", "Claude", "https://claude.ai/"),
    ("chatgpt", "ChatGPT", "https://chatgpt.com/"),
    ("cloudflare", "Cloudflare", "https://1.1.1.1/cdn-cgi/trace"),
    ("google", "Google 204", "https://www.gstatic.com/generate_204"),
];

pub const MIHOMO_GROUP_TYPES: &[&str] = &["Selector", "URLTest", "Fallback", "LoadBalance"];
pub const MIHOMO_PRIORITY_GROUPS: &[&str] = &[
    "PROXY", "Proxy", "前置代理", "节点选择", "自动选择", "Auto", "Fallback", "漏网之鱼", "GLOBAL",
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
pub const TRAFFIC_BILLING_MODES: &[&str] = &["", "bidirectional", "unidirectional"];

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
    "gs-loc.apple.com",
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

/// 亚太低延迟前置优选正则（Go RE2 兼容）
pub const EXPORT_APAC_FILTER_RE2: &str = r"(?i)(?:香港|台湾|日本|东京|大阪|新加坡|韩国|澳门|Hong\s*Kong|Taiwan|Japan|Tokyo|Osaka|Singapore|Korea|Macau|(?:^|[^a-zA-Z])(?:HK|TW|JP|SG|KR|MO)(?:$|[^a-zA-Z]))";

/// 离线配置故障转移组参数与公共 DoH/直连/嗅探例外
pub const EXPORT_FALLBACK_INTERVAL_SEC: u64 = 120;
pub const EXPORT_FALLBACK_TIMEOUT_MS: u64 = 3000;
pub const EXPORT_CN_EXTRA_DIRECT_DOMAINS: &[&str] = &[
    "fenbi.com", "fbcontent.cn", "fbstatic.cn", "yuanfudao.com",
];
pub const CORE_CN_FALLBACK_DOMAINS: &[&str] = &[
    "fenbi.com", "fbcontent.cn", "fbstatic.cn", "yuanfudao.com",
    "qq.com", "wechat.com", "weixin.qq.com", "alipay.com", "taobao.com", "tmall.com",
    "jd.com", "baidu.com", "bilibili.com", "douyin.com", "163.com", "126.com",
    "weibo.com", "zhihu.com", "aliyun.com", "aliyuncs.com",
];
pub const EXPORT_QUIC_BLOCK_RULE: &str = "AND,((NETWORK,UDP),(DST-PORT,443),(NOT,((OR,((RULE-SET,private_domain),(RULE-SET,private_ip,no-resolve),(RULE-SET,cn_domain),(RULE-SET,cn_ip,no-resolve),(RULE-SET,apple_domain),(RULE-SET,microsoft_domain)))))),REJECT";
pub const EXPORT_SNIFFER_SKIP_CIDRS: &[&str] = &[
    "91.105.192.0/23", "91.108.4.0/22", "91.108.8.0/21", "91.108.16.0/21",
    "91.108.56.0/22", "95.161.64.0/20", "149.154.160.0/20", "185.76.151.0/24",
    "2001:67c:4e0::/44", "2001:b28:f230::/44", "2a0a:f280::/29",
];
pub const EXPORT_DNS_BOOTSTRAP: &[&str] = &["223.5.5.5", "119.29.29.29"];
pub const EXPORT_DNS_DOMESTIC: &[&str] = &[
    "https://223.5.5.5/dns-query",
    "https://1.12.12.12/dns-query",
];
pub const EXPORT_DNS_OVERSEAS: &[&str] = &[
    "https://1.1.1.1/dns-query",
    "https://8.8.8.8/dns-query",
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
pub const PROBE_MONTHLY_BUDGET_BYTES: u64 = 20_000_000;
pub const PROBE_ACTIVE_BUDGET_CAP_BYTES: u64 = 18_900_000;
pub const PROBE_STEADY_BUDGET_BYTES: u64 = 17_200_000;
/// 预算优先档（< 20 MB / 31 天）各协议单路周期（毫秒）与单次双向预扣字节。
pub const PROBE_TCP_V4_DEFAULT_INTERVAL_MS: u64 = 240_000;
pub const PROBE_TCP_V6_DEFAULT_INTERVAL_MS: u64 = 300_000;
pub const PROBE_ICMP_DEFAULT_INTERVAL_MS: u64 = 60_000;
/// 高频档（TCPing 60s，约 43 MB / 31 天，由用户显式勾选开启）。
pub const PROBE_HIGH_FREQ_TCP_INTERVAL_MS: u64 = 60_000;
pub const PROBE_TCP_V4_EST_BYTES: u64 = 512;
pub const PROBE_TCP_V6_EST_BYTES: u64 = 640;
pub const PROBE_ICMP_EST_BYTES: u64 = 128;

/// 三网探针目标校验、评分基准、阈值与试测/部署硬限。
pub const PROBE_DEFAULT_BASELINE_RTT_MS: u16 = 80;
pub const PROBE_MIN_BASELINE_RTT_MS: u16 = 20;
pub const PROBE_MAX_BASELINE_RTT_MS: u16 = 500;
pub const PROBE_ALLOWED_TIMEOUTS_MS: &[u16] = &[500, 800, 1000];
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
pub const TELEMETRY_REMOTE_PROBE_CAP: usize = 32_000;
pub const TELEMETRY_FRAME_CACHE_CAP: usize = 80;
/// UTC slot stitching accepts a small server-clock lead and consecutive local samples.
pub const TELEMETRY_REMOTE_FUTURE_MS: u64 = 5_000;
pub const TELEMETRY_LOCAL_STITCH_GAP_MS: u64 = 12_000;
/// Legacy probe continuity is bounded independently of global sequence numbers.
pub const PROBE_JITTER_MIN_WINDOW_MS: u64 = 120_000;
pub const PROBE_JITTER_MAX_WINDOW_MS: u64 = 300_000;
