//! 三网探针目标校验、IANA 公网安全边界、策略解析、预算估算与零依赖 SHA-256（纯粹领域层）

use crate::constants::{
    PROBE_ALLOWED_TIMEOUTS_MS, PROBE_DEFAULT_ALLOWED_PORTS, PROBE_HIGH_FREQ_TCP_INTERVAL_MS,
    PROBE_ICMP_DEFAULT_INTERVAL_MS, PROBE_ICMP_EST_BYTES, PROBE_INTERFACE_MAX_BYTES, PROBE_MAX_BASELINE_RTT_MS,
    PROBE_MAX_CATALOG_ENTRIES, PROBE_MIN_BASELINE_RTT_MS, PROBE_TCP_V4_DEFAULT_INTERVAL_MS,
    PROBE_TCP_V4_EST_BYTES, PROBE_TCP_V6_DEFAULT_INTERVAL_MS, PROBE_TCP_V6_EST_BYTES,
};
use crate::model::{
    ApprovedEndpoint, Carrier, CatalogTarget, CoreError, ProbeCadenceMode, ProbePolicy, ProbeProto,
    ProbeSlot, ProbeTarget, Tri,
};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// 零外部依赖纯 Rust RFC 6234 SHA-256，返回 64 位小写十六进制摘要。
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

fn is_rfc5737_doc_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    (o[0] == 192 && o[1] == 0 && o[2] == 2)
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
}

fn is_rfc3849_doc_v6(ip: Ipv6Addr) -> bool {
    let seg = ip.segments();
    seg[0] == 0x2001 && seg[1] == 0x0db8
}

/// 按 IANA 特殊用途地址表保守判断是否为全球可路由公网地址（防御内网/元数据/隧道 SSRF）。
/// `allow_demo_doc_ips` 仅在离线 Demo 沙箱为 `true`，生产环境恒为 `false`。
pub fn is_globally_routable_ip(ip: IpAddr, allow_demo_doc_ips: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            if allow_demo_doc_ips && is_rfc5737_doc_v4(v4) {
                return true;
            }
            let o = v4.octets();
            let forbidden = o[0] == 0                                      // 0.0.0.0/8
                || o[0] == 10                                              // 10.0.0.0/8 RFC1918
                || (o[0] == 100 && (o[1] & 0xc0) == 64)                    // 100.64.0.0/10 CGNAT
                || o[0] == 127                                             // 127.0.0.0/8 loopback
                || (o[0] == 169 && o[1] == 254)                            // 169.254.0.0/16 link-local & cloud metadata
                || (o[0] == 172 && (16..=31).contains(&o[1]))              // 172.16.0.0/12 RFC1918
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)                 // 192.0.0.0/24 IETF protocol
                || is_rfc5737_doc_v4(v4)                                   // RFC 5737 documentation
                || (o[0] == 192 && o[1] == 88 && o[2] == 99)               // 6to4 relay anycast
                || (o[0] == 192 && o[1] == 168)                            // 192.168.0.0/16 RFC1918
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))             // 198.18.0.0/15 benchmarking
                || o[0] >= 224; // 224.0.0.0/4 multicast + 240.0.0.0/4 reserved + broadcast
            !forbidden
        }
        IpAddr::V6(v6) => {
            if allow_demo_doc_ips && is_rfc3849_doc_v6(v6) {
                return true;
            }
            if v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                || v6.to_ipv4_mapped().is_some()
            {
                return false;
            }
            let s = v6.segments();
            // 仅放行 2000::/3 全球单播区间，并排除已知特殊保留前缀
            if (s[0] & 0xe000) != 0x2000 {
                return false;
            }
            if s[0] == 0x2001 && (s[1] == 0x0000 || s[1] == 0x0002 || s[1] == 0x0db8) {
                return false;
            }
            if s[0] == 0x2002 {
                return false;
            }
            true
        }
    }
}

const FORBIDDEN_LOCAL_SUFFIXES: &[&str] = &[
    ".local",
    ".localhost",
    ".internal",
    ".localdomain",
    ".lan",
    ".home",
    ".arpa",
    ".corp",
    ".intranet",
];

/// 校验并规范化探针目标主机（IPv4 / IPv6 / ASCII LDH 多标签域名），拒绝歧义和内网地址。
pub fn validate_probe_host(raw: &str, allow_demo_doc_ips: bool) -> Result<(String, &'static str), CoreError> {
    let host = raw.trim();
    if host.is_empty() || host.len() > 253 {
        return Err(CoreError::validation("探针目标主机不能为空且长度不得超过 253 字符"));
    }
    if host.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(
                c,
                '/' | '\\' | '[' | ']' | '%' | '@' | '?' | '#' | ';' | '|' | '&' | '$' | '`' | '\'' | '"' | '*'
            )
    }) {
        return Err(CoreError::validation("探针目标主机包含非法字符（禁止 URL、CIDR、通配符与控制字符）"));
    }

    // 检查是否看起来像 IPv4（纯数字和点）—— 严格拒绝前导零、八/十六进制或简写段数
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        let parts: Vec<&str> = host.split('.').collect();
        if parts.len() != 4 || parts.iter().any(|p| p.is_empty() || (p.len() > 1 && p.starts_with('0'))) {
            return Err(CoreError::validation("IPv4 地址格式无效（禁止简写与前导零）"));
        }
        let v4: Ipv4Addr = host
            .parse()
            .map_err(|_| CoreError::validation("IPv4 地址解析失败"))?;
        if !is_globally_routable_ip(IpAddr::V4(v4), allow_demo_doc_ips) {
            return Err(CoreError::new(
                "TARGET_NOT_ALLOWED",
                "目标 IP 属于非公网或保留地址段，已拦截",
                None,
            ));
        }
        return Ok((v4.to_string(), "v4"));
    }

    // 含冒号时只允许合法裸 IPv6 地址（拒绝 host:port 与 zone id）
    if host.contains(':') {
        let v6: Ipv6Addr = host
            .parse()
            .map_err(|_| CoreError::validation("IPv6 地址格式无效（请勿在主机栏附带端口或 zone id）"))?;
        if !is_globally_routable_ip(IpAddr::V6(v6), allow_demo_doc_ips) {
            return Err(CoreError::new(
                "TARGET_NOT_ALLOWED",
                "目标 IPv6 属于非公网或保留地址段，已拦截",
                None,
            ));
        }
        return Ok((v6.to_string(), "v6"));
    }

    // 拒绝 0x... 十六进制伪 IP
    if host.starts_with("0x") || host.starts_with("0X") {
        return Err(CoreError::validation("禁止十六进制数字地址"));
    }

    // 严格 ASCII LDH 多标签域名校验
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    if lower != host.to_ascii_lowercase() || lower.is_empty() || lower == "localhost" {
        return Err(CoreError::validation("探针目标域名无效或指向本机"));
    }
    if FORBIDDEN_LOCAL_SUFFIXES.iter().any(|suf| lower.ends_with(suf)) {
        return Err(CoreError::new(
            "TARGET_NOT_ALLOWED",
            "禁止将本地域名后缀作为公网探针目标",
            None,
        ));
    }
    let labels: Vec<&str> = lower.split('.').collect();
    if labels.len() < 2 {
        return Err(CoreError::validation("探针目标必须为公网 IP 或完整多级域名"));
    }
    if labels.last().is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit())) {
        return Err(CoreError::validation("域名顶级标签不能为纯数字"));
    }
    for label in &labels {
        if label.is_empty() || label.len() > 63 {
            return Err(CoreError::validation("域名分段长度必须在 1–63 之间"));
        }
        let bytes = label.as_bytes();
        if !bytes[0].is_ascii_alphanumeric() || !bytes[bytes.len() - 1].is_ascii_alphanumeric() {
            return Err(CoreError::validation("域名分段首尾必须为字母或数字"));
        }
        if !bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-') {
            return Err(CoreError::validation("域名仅允许 ASCII 字母、数字与连字符"));
        }
    }
    Ok((lower, "domain"))
}

/// 校验并规范化单个探针目标（含协议、超时白名单与端口授权）。
pub fn validate_probe_target(
    target: &ProbeTarget,
    approved: &[ApprovedEndpoint],
    allow_demo_doc_ips: bool,
) -> Result<ProbeTarget, CoreError> {
    if !PROBE_ALLOWED_TIMEOUTS_MS.contains(&target.timeout_ms) {
        return Err(CoreError::validation("探测超时仅允许 500 / 800 / 1000 / 2000 ms"));
    }
    let (norm_host, _) = validate_probe_host(&target.host, allow_demo_doc_ips)?;
    match target.proto {
        ProbeProto::Icmp => {
            if target.port.is_some() {
                return Err(CoreError::validation("ICMP 协议不得指定端口"));
            }
            Ok(ProbeTarget {
                host: norm_host,
                proto: ProbeProto::Icmp,
                port: None,
                timeout_ms: target.timeout_ms,
            })
        }
        ProbeProto::Tcping => {
            let port = target
                .port
                .ok_or_else(|| CoreError::validation("TCPing 目标必须指定 1–65535 端口"))?;
            if port == 0 {
                return Err(CoreError::validation("目标端口必须在 1–65535 之间"));
            }
            let allowed_default = PROBE_DEFAULT_ALLOWED_PORTS.contains(&port);
            let allowed_custom = approved.iter().any(|e| {
                e.proto == ProbeProto::Tcping
                    && e.port == Some(port)
                    && e.host.eq_ignore_ascii_case(&norm_host)
            });
            if !allowed_default && !allowed_custom {
                return Err(CoreError::new(
                    "TARGET_NOT_ALLOWED",
                    format!("非 80/443 端口（{norm_host}:{port}）须在批准清单中显式授权"),
                    None,
                ));
            }
            Ok(ProbeTarget {
                host: norm_host,
                proto: ProbeProto::Tcping,
                port: Some(port),
                timeout_ms: target.timeout_ms,
            })
        }
    }
}

/// 策略保存、按需压测和远端回执共用同一 Linux 网卡名称白名单。
pub fn valid_probe_interface(interface: &str) -> bool {
    interface.len() <= PROBE_INTERFACE_MAX_BYTES
        && interface.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && interface.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// 校验整份 ProbePolicy（含目录大小、ID 唯一、跨运营商防错绑、节点覆盖有效性与基准延迟区间）。
pub fn validate_probe_policy(
    policy: &ProbePolicy,
    valid_node_ids: &[String],
    allow_demo_doc_ips: bool,
) -> Result<ProbePolicy, CoreError> {
    if !(PROBE_MIN_BASELINE_RTT_MS..=PROBE_MAX_BASELINE_RTT_MS).contains(&policy.baseline_rtt_ms) {
        return Err(CoreError::validation(format!(
            "评分基准延迟必须在 {PROBE_MIN_BASELINE_RTT_MS}–{PROBE_MAX_BASELINE_RTT_MS} ms 之间"
        )));
    }
    let regional_preset = policy.preset.strip_prefix("preset:").is_some_and(|suffix| {
        suffix.split_once(':').is_some_and(|(region, proto)| {
            matches!(region, "js" | "jx" | "gd" | "sh" | "bj" | "sc") && matches!(proto, "icmp" | "tcping")
        })
    });
    if !regional_preset && !matches!(policy.preset.as_str(), "triDefault" | "custom" | "primaryOnly") {
        return Err(CoreError::validation("探针预设无效，请重新选择大区或自定义目标"));
    }
    if policy.preset == "primaryOnly" && policy.primary.is_none() {
        return Err(CoreError::validation("仅主线路预设必须指定主运营商"));
    }
    if policy.catalog.len() > PROBE_MAX_CATALOG_ENTRIES {
        return Err(CoreError::validation(format!(
            "目标目录最多保存 {PROBE_MAX_CATALOG_ENTRIES} 条"
        )));
    }

    let mut clean_approved = Vec::with_capacity(policy.approved_endpoints.len());
    for ep in &policy.approved_endpoints {
        let (norm_host, _) = validate_probe_host(&ep.host, allow_demo_doc_ips)?;
        if ep.proto == ProbeProto::Tcping && ep.port.unwrap_or(0) == 0 {
            return Err(CoreError::validation("授权 TCPing 端点必须含有效端口"));
        }
        clean_approved.push(ApprovedEndpoint {
            host: norm_host,
            proto: ep.proto,
            port: if ep.proto == ProbeProto::Icmp { None } else { ep.port },
        });
    }

    let mut seen_ids = HashSet::new();
    let mut carrier_by_id = std::collections::HashMap::new();
    let mut clean_catalog = Vec::with_capacity(policy.catalog.len());
    for item in &policy.catalog {
        let id = item.id.trim().to_string();
        if id.is_empty() || id.len() > 64 || !seen_ids.insert(id.clone()) {
            return Err(CoreError::validation("目标目录条目 ID 必须非空、唯一且 ≤ 64 字符"));
        }
        let target = validate_probe_target(&item.target, &clean_approved, allow_demo_doc_ips)?;
        let fallback = match &item.fallback {
            Some(fb) => Some(validate_probe_target(fb, &clean_approved, allow_demo_doc_ips)?),
            None => None,
        };
        carrier_by_id.insert(id.clone(), item.carrier);
        clean_catalog.push(CatalogTarget {
            id,
            carrier: item.carrier,
            name: item.name.trim().chars().take(48).collect(),
            region: item.region.trim().chars().take(24).collect(),
            provenance: if item.provenance == "preset" {
                "preset".to_string()
            } else {
                "user".to_string()
            },
            verified_at_ms: item.verified_at_ms,
            target,
            fallback,
        });
    }

    for carrier in Carrier::ALL {
        if let Some(ref id) = policy.defaults.get(carrier) {
            match carrier_by_id.get(id) {
                Some(c) if *c == carrier => {}
                Some(_) => {
                    return Err(CoreError::validation("默认槽位禁止跨运营商引用目录目标"));
                }
                None => {
                    return Err(CoreError::validation(format!("默认槽位引用了不存在的目标 ID: {id}")));
                }
            }
        }
    }

    let valid_nodes: HashSet<&str> = valid_node_ids.iter().map(String::as_str).collect();
    for (nid, interface) in &policy.egress_interfaces {
        if !valid_nodes.is_empty() && !valid_nodes.contains(nid.as_str()) {
            return Err(CoreError::validation(format!("探针出口引用了未知节点 ID: {nid}")));
        }
        if !valid_probe_interface(interface) {
            return Err(CoreError::validation("探针出口网卡名称无效"));
        }
    }
    for (nid, slots) in &policy.overrides {
        if !valid_nodes.is_empty() && !valid_nodes.contains(nid.as_str()) {
            return Err(CoreError::validation(format!("节点覆盖引用了未知节点 ID: {nid}")));
        }
        for carrier in Carrier::ALL {
            if let ProbeSlot::Use { id } = slots.get(carrier) {
                match carrier_by_id.get(id) {
                    Some(c) if *c == carrier => {}
                    Some(_) => return Err(CoreError::validation("节点覆盖禁止跨运营商引用目标")),
                    None => {
                        return Err(CoreError::validation(format!(
                            "节点 {nid} 引用了不存在的目标 ID: {id}"
                        )));
                    }
                }
            }
        }
    }

    let mut clean = policy.clone();
    clean.version = 1;
    clean.catalog = clean_catalog;
    clean.approved_endpoints = clean_approved;
    for carrier in Carrier::ALL {
        if let Some(target) = policy.comparison_targets.get(carrier) {
            *clean.comparison_targets.get_mut(carrier) = Some(validate_probe_target(
                target, &clean.approved_endpoints, allow_demo_doc_ips,
            )?);
        }
    }
    if clean.dual_protocol {
        for node_id in valid_node_ids {
            let primary = resolve_effective_targets(&clean, node_id);
            for carrier in Carrier::ALL {
                if let Some(target) = primary.get(carrier) {
                    let comparison = clean.comparison_targets.get(carrier).as_ref()
                        .ok_or_else(|| CoreError::validation("双协议模式需要三网的对照目标"))?;
                    if comparison.proto == target.proto {
                        return Err(CoreError::validation("对照目标必须使用另一种探针协议"));
                    }
                }
            }
        }
    }
    Ok(clean)
}

impl ProbePolicy {
    pub fn includes_node(&self, node_id: &str) -> bool {
        self.probe_node_ids.as_ref().is_none_or(|ids| ids.iter().any(|id| id == node_id))
    }
}

/// 按全局模板 + 单机继承/关闭/覆盖解析指定节点的最终三网生效目标。
pub fn resolve_effective_targets(policy: &ProbePolicy, node_id: &str) -> Tri<Option<ProbeTarget>> {
    if !policy.enabled || !policy.includes_node(node_id) {
        return Tri::default();
    }
    let find_target = |id: &str| {
        policy
            .catalog
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.target.clone())
    };
    let node_ov = policy.overrides.get(node_id);
    Tri {
        ct: resolve_slot(policy, node_ov.map(|o| &o.ct), Carrier::Ct, &find_target),
        cu: resolve_slot(policy, node_ov.map(|o| &o.cu), Carrier::Cu, &find_target),
        cm: resolve_slot(policy, node_ov.map(|o| &o.cm), Carrier::Cm, &find_target),
    }
}

/// Resolve independently configured comparison targets only for enabled primary slots.
pub fn resolve_comparison_targets(policy: &ProbePolicy, node_id: &str) -> Tri<Option<ProbeTarget>> {
    if !policy.dual_protocol {
        return Tri::default();
    }
    resolve_effective_targets(policy, node_id).map(|carrier, primary| {
        primary.and_then(|_| policy.comparison_targets.get(carrier).clone())
    })
}

/// Use the same conservative family and byte model as the remote scheduler.
fn target_probe_cost(target: &ProbeTarget) -> u64 {
    match target.proto {
        ProbeProto::Icmp => PROBE_ICMP_EST_BYTES,
        ProbeProto::Tcping if target.host.parse::<std::net::Ipv4Addr>().is_ok() => {
            PROBE_TCP_V4_EST_BYTES
        }
        ProbeProto::Tcping => PROBE_TCP_V6_EST_BYTES,
    }
}

fn conservative_interval_ms(target: &ProbeTarget, cadence: ProbeCadenceMode) -> u64 {
    if cadence == ProbeCadenceMode::HighFreq60s {
        return PROBE_HIGH_FREQ_TCP_INTERVAL_MS;
    }
    match target.proto {
        ProbeProto::Icmp => PROBE_ICMP_DEFAULT_INTERVAL_MS,
        ProbeProto::Tcping if target.host.parse::<std::net::Ipv4Addr>().is_ok() => {
            PROBE_TCP_V4_DEFAULT_INTERVAL_MS
        }
        ProbeProto::Tcping => PROBE_TCP_V6_DEFAULT_INTERVAL_MS,
    }
}

fn policy_interval_scale(policy: &ProbePolicy, node_id: &str) -> f64 {
    if policy.cadence_mode != ProbeCadenceMode::Budget20m {
        return 1.0;
    }
    let planned = [
        resolve_effective_targets(policy, node_id),
        resolve_comparison_targets(policy, node_id),
    ]
    .iter()
    .flat_map(|targets| {
        Carrier::ALL
            .iter()
            .filter_map(|carrier| targets.get(*carrier).as_ref())
    })
    .map(|target| {
        31.0 * 86_400_000.0 * target_probe_cost(target) as f64
            / conservative_interval_ms(target, policy.cadence_mode) as f64
    })
    .sum::<f64>();
    (planned / crate::constants::PROBE_ACTIVE_BUDGET_CAP_BYTES as f64).max(1.0)
}

/// The policy-wide schedule rounds up to UTC sample slots to stay within the active budget.
pub fn effective_policy_interval_ms(
    policy: &ProbePolicy,
    node_id: &str,
    target: &ProbeTarget,
) -> u64 {
    let interval = conservative_interval_ms(target, policy.cadence_mode) as f64
        * policy_interval_scale(policy, node_id);
    let slot_ms = crate::constants::TELEMETRY_SLOT_MS;
    (interval / slot_ms as f64).ceil() as u64 * slot_ms
}

/// Return the actual planned traffic after schedule scaling, without masking an overspend.
pub fn estimate_policy_monthly_probe_bytes(policy: &ProbePolicy, node_id: &str) -> u64 {
    [
        resolve_effective_targets(policy, node_id),
        resolve_comparison_targets(policy, node_id),
    ]
    .iter()
    .flat_map(|targets| {
        Carrier::ALL
            .iter()
            .filter_map(|carrier| targets.get(*carrier).as_ref())
    })
    .map(|target| {
        let interval = effective_policy_interval_ms(policy, node_id, target);
        (31 * 86_400_000 / interval).saturating_mul(target_probe_cost(target))
    })
    .sum()
}

/// Compare the effective endpoints for the complete node pool. Presentation,
/// cadence, baseline and timeout edits do not create a new history revision.
pub fn effective_probe_targets_equal(
    previous: &ProbePolicy,
    next: &ProbePolicy,
    node_ids: &[String],
) -> bool {
    node_ids.iter().all(|node_id| {
        if previous.egress_interfaces.get(node_id) != next.egress_interfaces.get(node_id) {
            return false;
        }
        [resolve_effective_targets, resolve_comparison_targets].into_iter().all(|resolve| {
            let before = resolve(previous, node_id);
            let after = resolve(next, node_id);
            Carrier::ALL.into_iter().all(|carrier| {
                match (before.get(carrier), after.get(carrier)) {
                    (Some(a), Some(b)) => a.host == b.host && a.proto == b.proto && a.port == b.port,
                    (None, None) => true,
                    _ => false,
                }
            })
        })
    })
}

fn resolve_slot(
    policy: &ProbePolicy,
    slot: Option<&ProbeSlot>,
    carrier: Carrier,
    find_target: &impl Fn(&str) -> Option<ProbeTarget>,
) -> Option<ProbeTarget> {
    if policy.preset == "primaryOnly" && policy.primary != Some(carrier) {
        return None;
    }
    match slot.unwrap_or(&ProbeSlot::Inherit) {
        ProbeSlot::Off => None,
        ProbeSlot::Use { id } => find_target(id),
        ProbeSlot::Inherit => policy.defaults.get(carrier).as_deref().and_then(find_target),
    }
}

/// 生成单个生效目标的稳定内容版本摘要（修改地址/协议/端口/超时即确定换代，互不污染旧基线）。
pub fn compute_target_version(target: &ProbeTarget) -> String {
    let port_str = target.port.map(|p| p.to_string()).unwrap_or_default();
    let proto_str = match target.proto {
        ProbeProto::Tcping => "tcping",
        ProbeProto::Icmp => "icmp",
    };
    let canonical = format!(
        "{}|{}|{}|{}",
        target.host.to_ascii_lowercase(),
        proto_str,
        port_str,
        target.timeout_ms
    );
    format!("tv-{}", &sha256_hex(canonical.as_bytes())[..12])
}

/// 计算指定目标在当前频率档位下的实际探测周期（毫秒）。
pub fn effective_interval_ms(target: &ProbeTarget, cadence_mode: ProbeCadenceMode) -> u64 {
    match target.proto {
        ProbeProto::Icmp => PROBE_ICMP_DEFAULT_INTERVAL_MS,
        ProbeProto::Tcping => match cadence_mode {
            ProbeCadenceMode::HighFreq60s => PROBE_HIGH_FREQ_TCP_INTERVAL_MS,
            ProbeCadenceMode::Budget20m => {
                if target.host.contains(':') {
                    PROBE_TCP_V6_DEFAULT_INTERVAL_MS
                } else {
                    PROBE_TCP_V4_DEFAULT_INTERVAL_MS
                }
            }
        },
    }
}

/// 估算三网生效目标在 31 天内的模型主动双向流量字节数（不含 DNS/重试余量）。
pub fn estimate_monthly_probe_bytes(
    effective: &Tri<Option<ProbeTarget>>,
    cadence_mode: ProbeCadenceMode,
) -> u64 {
    const MONTH_MS: u64 = 31 * 86_400 * 1000;
    let mut total = 0u64;
    for carrier in Carrier::ALL {
        if let Some(t) = effective.get(carrier) {
            let interval = effective_interval_ms(t, cadence_mode).max(1_000);
            let per_probe = match t.proto {
                ProbeProto::Icmp => PROBE_ICMP_EST_BYTES,
                ProbeProto::Tcping => {
                    if t.host.contains(':') {
                        PROBE_TCP_V6_EST_BYTES
                    } else {
                        PROBE_TCP_V4_EST_BYTES
                    }
                }
            };
            total = total.saturating_add((MONTH_MS / interval).saturating_mul(per_probe));
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::PROBE_MONTHLY_BUDGET_BYTES;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn probe_host_validation_blocks_ssrf_and_malformed_inputs() {
        for bad in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "192.168.1.1",
            "172.16.0.1",
            "198.18.0.1",
            "224.0.0.1",
            "192.0.2.10", // RFC 5737 blocked in live mode
            "::1",
            "fe80::1",
            "fc00::1",
            "::ffff:127.0.0.1",
            "0177.0.0.1",
            "0x7f000001",
            "1.2.3",
            "localhost",
            "router.local",
            "https://example.com",
            "example.com:443",
            "bad;rm -rf /",
        ] {
            assert!(
                validate_probe_host(bad, false).is_err(),
                "live mode must reject {bad}"
            );
        }
        // Demo mode allows RFC 5737 doc IPs
        assert!(validate_probe_host("192.0.2.10", true).is_ok());
        assert!(validate_probe_host("2001:db8::1", true).is_ok());
        assert_eq!(
            validate_probe_host("Probe.Example.COM", false).unwrap(),
            ("probe.example.com".to_string(), "domain")
        );
        assert_eq!(
            validate_probe_host("192.0.2.11", true).unwrap(),
            ("192.0.2.11".to_string(), "v4")
        );
    }

    #[test]
    fn probe_pool_excludes_gateways_even_with_old_overrides() {
        let mut policy = crate::demo_data::demo_probe_policy();
        assert!(resolve_effective_targets(&policy, "gateway").ct.is_some());
        policy.overrides.insert("gateway".into(), Tri {
            ct: ProbeSlot::Use { id: "demo_ct".into() },
            cu: ProbeSlot::Inherit,
            cm: ProbeSlot::Inherit,
        });
        policy.probe_node_ids = Some(vec!["line".into()]);
        assert!(resolve_effective_targets(&policy, "line").ct.is_some());
        assert_eq!(resolve_effective_targets(&policy, "gateway"), Tri::default());
        policy.probe_node_ids = Some(Vec::new());
        assert!(!policy.includes_node("line"));
    }

    #[test]
    fn probe_interface_is_node_scoped_and_changes_history_revision() {
        let original = crate::demo_data::demo_probe_policy();
        let ids: Vec<String> = vec!["first".into(), "second".into()];
        let mut edited = original.clone();
        edited.egress_interfaces.insert(ids[0].clone(), "eth0".into());
        assert!(validate_probe_policy(&edited, &ids, true).is_ok());
        assert!(!effective_probe_targets_equal(&original, &edited, &ids));
        assert!(effective_probe_targets_equal(&original, &edited, &ids[1..]));
        assert!(validate_probe_policy(&edited, &ids[1..], true).is_err());
        for invalid in ["", "-I", "eth 0", "eth0\n", "eth0;pwd", "longinterface123"] {
            edited.egress_interfaces.insert(ids[0].clone(), invalid.into());
            assert!(validate_probe_policy(&edited, &ids, true).is_err());
        }
    }

    #[test]
    fn regional_presets_and_effective_endpoint_comparison() {
        let original = crate::demo_data::demo_probe_policy();
        let ids = vec!["first".into(), "second".into()];
        let mut edited = original.clone();
        edited.preset = "preset:sh:icmp".into();
        edited.cadence_mode = ProbeCadenceMode::HighFreq60s;
        edited.baseline_rtt_ms += 1;
        edited.catalog[0].target.timeout_ms = 800;
        assert!(validate_probe_policy(&edited, &ids, true).is_ok());
        assert!(effective_probe_targets_equal(&original, &edited, &ids));
        for invalid in ["preset:sh", "preset:sh:icmp:extra", "preset:unknown:tcping"] {
            edited.preset = invalid.into();
            assert!(validate_probe_policy(&edited, &ids, true).is_err());
        }
        edited.preset = "custom".into();
        edited.overrides.insert("second".into(), Tri {
            ct: ProbeSlot::Off, cu: ProbeSlot::Inherit, cm: ProbeSlot::Inherit,
        });
        assert!(!effective_probe_targets_equal(&original, &edited, &ids));
        edited.overrides.clear();
        // Changing only a masked global default leaves every node's endpoint intact.
        let mut masked = original.clone();
        for id in &ids {
            masked.overrides.insert(id.clone(), Tri {
                ct: ProbeSlot::Off, cu: ProbeSlot::Inherit, cm: ProbeSlot::Inherit,
            });
        }
        let mut changed_default = masked.clone();
        changed_default.defaults.ct = None;
        assert!(effective_probe_targets_equal(&masked, &changed_default, &ids));
        edited.catalog[0].target.host = "192.0.2.111".into();
        assert!(!effective_probe_targets_equal(&original, &edited, &ids));
        edited.catalog[0].target.host = original.catalog[0].target.host.clone();
        edited.catalog[0].target.port = Some(80);
        assert!(!effective_probe_targets_equal(&original, &edited, &ids));
        edited.catalog[0].target = original.catalog[0].target.clone();
        edited.catalog[0].target.proto = ProbeProto::Icmp;
        edited.catalog[0].target.port = None;
        assert!(!effective_probe_targets_equal(&original, &edited, &ids));
    }

    #[test]
    fn monthly_budget_model_stays_under_20mb_in_budget_mode() {
        let make = |host: &str, proto: ProbeProto| {
            Some(ProbeTarget {
                host: host.into(),
                proto,
                port: if proto == ProbeProto::Tcping { Some(443) } else { None },
                timeout_ms: 1000,
            })
        };
        let tcp_v4 = Tri {
            ct: make("192.0.2.11", ProbeProto::Tcping),
            cu: make("198.51.100.12", ProbeProto::Tcping),
            cm: make("203.0.113.13", ProbeProto::Tcping),
        };
        let est_v4 = estimate_monthly_probe_bytes(&tcp_v4, ProbeCadenceMode::Budget20m);
        assert_eq!(est_v4, 17_141_760);
        assert!(est_v4 < PROBE_MONTHLY_BUDGET_BYTES);

        let icmp = Tri {
            ct: make("192.0.2.11", ProbeProto::Icmp),
            cu: make("198.51.100.12", ProbeProto::Icmp),
            cm: make("203.0.113.13", ProbeProto::Icmp),
        };
        assert_eq!(
            estimate_monthly_probe_bytes(&icmp, ProbeCadenceMode::Budget20m),
            17_141_760
        );
    }

    #[test]
    fn dual_protocol_budget_uses_real_scaled_intervals() {
        let mut policy = crate::demo_data::demo_probe_policy();
        policy.dual_protocol = true;
        for carrier in Carrier::ALL {
            *policy.comparison_targets.get_mut(carrier) = Some(ProbeTarget {
                host: "192.0.2.2".into(),
                proto: ProbeProto::Icmp,
                port: None,
                timeout_ms: 2000,
            });
        }
        let primary = resolve_effective_targets(&policy, "demo").ct.unwrap();
        let secondary = policy.comparison_targets.ct.as_ref().unwrap();
        assert_eq!(
            effective_policy_interval_ms(&policy, "demo", &primary),
            450_000
        );
        assert_eq!(
            effective_policy_interval_ms(&policy, "demo", secondary),
            120_000
        );
        let estimate = estimate_policy_monthly_probe_bytes(&policy, "demo");
        assert_eq!(estimate, 17_713_152);
        assert!(estimate < crate::constants::PROBE_ACTIVE_BUDGET_CAP_BYTES);
        policy.cadence_mode = ProbeCadenceMode::HighFreq60s;
        assert_eq!(
            effective_policy_interval_ms(&policy, "demo", &primary),
            60_000
        );
        assert!(estimate_policy_monthly_probe_bytes(&policy, "demo") > estimate);
    }
}
