//! 零分配抖动的连接审计引擎：增量速率计算、60 秒有界连接留存、国内绕流/定位风险检测与 5 级防共用判定

use crate::constants::{
    AUDIT_MAX_RATE_GAP_MS, AUDIT_MIN_SAMPLE_MS, AUDIT_RECENT_LIMIT, AUDIT_RECENT_TTL_MS,
    MEMBER_IP_HISTORY_MAX_ENTRIES, MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD,
    MEMBER_SHARING_MAX_TRUSTED_CIDRS, MEMBER_SHARING_ROAMING_SUBNET_THRESHOLD,
    MEMBER_SHARING_SUSTAIN_MAX_GAP_SECS, MEMBER_SHARING_SUSTAIN_MIN_SECS,
    MEMBER_SHARING_WINDOW_SEC, SUSPICIOUS_LOCATION_DOMAINS, UNATTRIBUTED_MEMBER_LABEL,
};
use crate::model::{AppConfig, MemberPolicy};
use crate::node_pool::{normalize_node_pool, valid_import_host};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AuditConnRow {
    pub id: String,
    pub user: String,
    pub host: String,
    pub source_ip: String,
    pub dest_ip: String,
    pub port: u16,
    pub network: String,
    pub upload: u64,
    pub download: u64,
    pub inbound_tag: String,
    pub start: String,
    pub last_seen_ms: u64,
    pub ended: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRate {
    pub up_bps: u64,
    pub down_bps: u64,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRates {
    pub has_sample: bool,
    /// "warming" | "ok" | "idle" | "reset" | "gap"
    pub rate_state: String,
    pub total_up_bps: u64,
    pub total_down_bps: u64,
    pub users: HashMap<String, UserRate>,
}

impl Default for AuditRates {
    fn default() -> Self {
        Self {
            has_sample: false,
            rate_state: "warming".to_string(),
            total_up_bps: 0,
            total_down_bps: 0,
            users: HashMap::new(),
        }
    }
}

struct PrevSnapshot {
    ts_ms: u64,
    upload_total: u64,
    download_total: u64,
    conns: HashMap<String, (u64, u64)>,
}

#[derive(Debug, Clone, Default)]
struct ConcurrentWindow {
    pair_key: String,
    first_seen_sec: u64,
    last_seen_sec: u64,
    frames: u32,
}

/// 跨帧持续并发确认状态机：防止单帧切网残留 TCP 瞬间触发高风险红标。
#[derive(Debug, Default)]
pub struct ConcurrentConfirmState {
    windows: HashMap<(String, String), ConcurrentWindow>,
}

impl ConcurrentConfirmState {
    pub fn clear_node(&mut self, node_id: &str) {
        self.windows.retain(|(nid, _), _| nid != node_id);
    }

    /// 评估某成员当前跨池并发是否已达到持续确认门槛（≥2 有效帧且持续 ≥10 秒，间隔 ≤45 秒）。
    pub fn observe(&mut self, node_id: &str, user: &str, pair_key: &str, now_sec: u64) -> bool {
        let key = (node_id.to_string(), user.to_string());
        if pair_key.is_empty() {
            self.windows.remove(&key);
            return false;
        }
        match self.windows.get_mut(&key) {
            Some(win)
                if win.pair_key == pair_key
                    && now_sec >= win.last_seen_sec
                    && now_sec.saturating_sub(win.last_seen_sec)
                        <= MEMBER_SHARING_SUSTAIN_MAX_GAP_SECS =>
            {
                if now_sec > win.last_seen_sec {
                    win.frames = win.frames.saturating_add(1);
                    win.last_seen_sec = now_sec;
                }
                win.frames >= 2
                    && win.last_seen_sec.saturating_sub(win.first_seen_sec)
                        >= MEMBER_SHARING_SUSTAIN_MIN_SECS
            }
            _ => {
                self.windows.insert(
                    key,
                    ConcurrentWindow {
                        pair_key: pair_key.to_string(),
                        first_seen_sec: now_sec,
                        last_seen_sec: now_sec,
                        frames: 1,
                    },
                );
                false
            }
        }
    }
}

/// 按节点隔离的有界审计状态机（消除 JS 端每帧展开排序的 GC 抖动，同时承载持续并发确认）
#[derive(Default)]
pub struct AuditTracker {
    prev_rates: HashMap<String, PrevSnapshot>,
    recent_by_node: HashMap<String, HashMap<String, AuditConnRow>>,
    pub concurrent_state: ConcurrentConfirmState,
}

impl AuditTracker {
    pub fn clear_node(&mut self, node_id: &str) {
        self.prev_rates.remove(node_id);
        self.recent_by_node.remove(node_id);
        self.concurrent_state.clear_node(node_id);
    }

    pub fn compute_rates(
        &mut self,
        node_id: &str,
        upload_total: u64,
        download_total: u64,
        conns: &[AuditConnRow],
        now_ms: u64,
    ) -> AuditRates {
        let mut out = AuditRates::default();
        let mut curr_map = HashMap::with_capacity(conns.len());
        for c in conns {
            if !c.id.is_empty() {
                curr_map.insert(c.id.clone(), (c.upload, c.download));
            }
        }
        if let Some(prev) = self.prev_rates.get(node_id) {
            let elapsed_ms = now_ms.saturating_sub(prev.ts_ms);
            // Frequent IPC polling must not keep replacing the baseline before a sample matures.
            if elapsed_ms < AUDIT_MIN_SAMPLE_MS {
                return out;
            }
            if elapsed_ms > AUDIT_MAX_RATE_GAP_MS {
                out.rate_state = "gap".to_string();
                self.prev_rates.insert(
                    node_id.to_string(),
                    PrevSnapshot {
                        ts_ms: now_ms,
                        upload_total,
                        download_total,
                        conns: curr_map,
                    },
                );
                return out;
            }
            if upload_total < prev.upload_total || download_total < prev.download_total {
                out.rate_state = "reset".to_string();
                self.prev_rates.insert(
                    node_id.to_string(),
                    PrevSnapshot {
                        ts_ms: now_ms,
                        upload_total,
                        download_total,
                        conns: curr_map,
                    },
                );
                return out;
            }

            let dt = elapsed_ms as f64 / 1000.0;
            let total_up_delta = upload_total - prev.upload_total;
            let total_dn_delta = download_total - prev.download_total;
            out.has_sample = true;
            out.total_up_bps = (total_up_delta as f64 / dt).round() as u64;
            out.total_down_bps = (total_dn_delta as f64 / dt).round() as u64;
            out.rate_state = if out.total_up_bps == 0 && out.total_down_bps == 0 {
                "idle".to_string()
            } else {
                "ok".to_string()
            };

            let mut acc: HashMap<&str, (f64, f64)> = HashMap::new();
            for c in conns {
                if c.id.is_empty() {
                    continue;
                }
                let (du, dd) = match prev.conns.get(&c.id) {
                    Some(&(pu, pd)) => (
                        c.upload.saturating_sub(pu),
                        c.download.saturating_sub(pd),
                    ),
                    // Newly visible connection: avoid treating huge pre-existing top-200 entry bytes as instant spike
                    None => (
                        if c.upload <= total_up_delta.saturating_mul(2) {
                            c.upload
                        } else {
                            0
                        },
                        if c.download <= total_dn_delta.saturating_mul(2) {
                            c.download
                        } else {
                            0
                        },
                    ),
                };
                let user = if c.user.is_empty() {
                    UNATTRIBUTED_MEMBER_LABEL
                } else {
                    &c.user
                };
                let slot = acc.entry(user).or_insert((0.0, 0.0));
                slot.0 += du as f64 / dt;
                slot.1 += dd as f64 / dt;
            }
            for (u, (up, dn)) in acc {
                out.users.insert(
                    u.to_string(),
                    UserRate {
                        up_bps: up.round() as u64,
                        down_bps: dn.round() as u64,
                    },
                );
            }
        }
        self.prev_rates.insert(
            node_id.to_string(),
            PrevSnapshot {
                ts_ms: now_ms,
                upload_total,
                download_total,
                conns: curr_map,
            },
        );
        out
    }

    pub fn merge_recent(
        &mut self,
        node_id: &str,
        conns: &[AuditConnRow],
        now_ms: u64,
    ) -> Vec<AuditConnRow> {
        let entry = self.recent_by_node.entry(node_id.to_string()).or_default();
        entry.retain(|_, row| now_ms.saturating_sub(row.last_seen_ms) <= AUDIT_RECENT_TTL_MS);
        for row in entry.values_mut() {
            row.ended = true;
        }
        for c in conns {
            let mut next = c.clone();
            next.last_seen_ms = now_ms;
            next.ended = false;
            entry.insert(connection_key(c), next);
        }
        let mut rows: Vec<AuditConnRow> = entry.values().cloned().collect();
        if rows.len() > AUDIT_RECENT_LIMIT {
            rows.select_nth_unstable_by(AUDIT_RECENT_LIMIT, |a, b| {
                b.last_seen_ms.cmp(&a.last_seen_ms)
            });
            rows.truncate(AUDIT_RECENT_LIMIT);
            entry.clear();
            for row in &rows {
                entry.insert(connection_key(row), row.clone());
            }
        }
        rows.sort_unstable_by_key(|a| std::cmp::Reverse(a.last_seen_ms));
        rows
    }
}

fn connection_key(row: &AuditConnRow) -> String {
    if !row.id.is_empty() {
        return row.id.clone();
    }
    format!(
        "{}|{}|{}|{}|{}|{}",
        row.user, row.source_ip, row.dest_ip, row.host, row.port, row.network
    )
}

pub fn is_suspicious_location_domain(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    SUSPICIOUS_LOCATION_DOMAINS
        .iter()
        .any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

pub fn is_domestic_leak_domain(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() || h == "google.cn" || h.ends_with(".google.cn") {
        return false;
    }
    if h.ends_with(".cn") {
        return true;
    }
    const DOMESTIC_COM: &[&str] = &[
        "qq.com",
        "wechat.com",
        "alipay.com",
        "taobao.com",
        "tmall.com",
        "jd.com",
        "baidu.com",
        "bilibili.com",
        "douyin.com",
        "163.com",
        "126.com",
        "weibo.com",
        "zhihu.com",
        "aliyun.com",
        "aliyuncs.com",
    ];
    DOMESTIC_COM
        .iter()
        .any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

pub fn parse_conn_rows(val: &Value) -> Vec<AuditConnRow> {
    let Some(arr) = val.get("connections").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .map(|c| AuditConnRow {
            id: c
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            user: c
                .get("user")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            host: c
                .get("host")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            source_ip: c
                .get("sourceIP")
                .or_else(|| c.get("srcIp"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            dest_ip: c
                .get("destIP")
                .or_else(|| c.get("dstIp"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            port: c
                .get("port")
                .or_else(|| c.get("dstPort"))
                .and_then(|v| {
                    if let Some(port) = v.as_str() {
                        port.parse().ok()
                    } else {
                        u16::try_from(v.as_u64()?).ok()
                    }
                })
                .unwrap_or_default(),
            network: c
                .get("network")
                .and_then(Value::as_str)
                .unwrap_or("tcp")
                .to_string(),
            upload: c.get("upload").and_then(Value::as_u64).unwrap_or(0),
            download: c.get("download").and_then(Value::as_u64).unwrap_or(0),
            inbound_tag: c
                .get("inboundTag")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            start: c
                .get("start")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            last_seen_ms: 0,
            ended: false,
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct MemberIpEntry {
    pub ip: String,
    pub subnet: String,
    /// IPv4 `/16` 或 IPv6 `/48` 运营商聚合网段，用于前端按池分组展示与一键信任
    pub pool_prefix: String,
    pub is_ipv6: bool,
    pub first_seen: u64,
    pub last_seen: u64,
    pub hits: u64,
    pub active: bool,
    /// "" | "relay" | "trusted"
    pub excluded_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct MemberSharingAssessment {
    /// A connection may lack a usable public source IP, especially behind a relay.
    pub has_active_connections: bool,
    pub user: String,
    /// "high" | "observing" | "recent_shared" | "same_pool" | "roaming" | "dual_stack" | "trusted" | "relay_only" | "normal" | "offline"
    pub risk_level: String,
    pub risk_label: String,
    pub active_ips: Vec<String>,
    pub active_subnets: Vec<String>,
    pub active_pool_prefixes: Vec<String>,
    pub active_v4_subnets: usize,
    pub active_v6_subnets: usize,
    pub active_v4_pools: usize,
    pub active_v6_pools: usize,
    pub distinct_ips_24h: usize,
    pub distinct_subnets_24h: usize,
    pub peak_concurrent_subnets_24h: usize,
    pub last_concurrent_at: u64,
    pub last_concurrent_ips: Vec<String>,
    pub trust_multi_exit: bool,
    pub trusted_cidrs: Vec<String>,
    pub excluded_relay_ips: Vec<String>,
    pub reason_codes: Vec<String>,
    pub recent_ips: Vec<MemberIpEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct NodeSharingSummary {
    pub online_members: usize,
    pub high_risk_members: usize,
    pub observing_members: usize,
    pub same_pool_members: usize,
    pub recent_shared_members: usize,
    pub roaming_members: usize,
    pub flagged_users: Vec<String>,
}

fn canonical_ip(raw: &str) -> Option<IpAddr> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned = if let Some(inner) = trimmed.strip_prefix('[') {
        inner.split(']').next().unwrap_or(inner)
    } else if trimmed.matches(':').count() == 1 {
        trimmed.split(':').next().unwrap_or(trimmed)
    } else {
        trimmed
    };
    let parsed: IpAddr = cleaned.parse().ok()?;
    let ip = match parsed {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
        IpAddr::V4(v4) => IpAddr::V4(v4),
    };
    Some(ip)
}

fn is_ignored_source_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_link_local()
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// 归一化来源 IP，同时返回细网段（IPv4 `/24`、IPv6 `/64`）与聚合运营商池（IPv4 `/16`、IPv6 `/48`）。
pub fn normalize_source_ip_with_pool(raw: &str) -> Option<(String, String, String, bool)> {
    let canonical = canonical_ip(raw)?;
    if is_ignored_source_ip(canonical) {
        return None;
    }
    match canonical {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            Some((
                v4.to_string(),
                format!("{a}.{b}.{c}.0/24"),
                format!("{a}.{b}.0.0/16"),
                false,
            ))
        }
        IpAddr::V6(v6) => {
            let seg = v6.segments();
            Some((
                v6.to_string(),
                format!("{:x}:{:x}:{:x}:{:x}::/64", seg[0], seg[1], seg[2], seg[3]),
                format!("{:x}:{:x}:{:x}::/48", seg[0], seg[1], seg[2]),
                true,
            ))
        }
    }
}

/// 归一化来源 IP 并计算其公网归属网段（IPv4 `/24`、IPv6 `/64`）；过滤回环与未指定地址。
pub fn normalize_source_ip(raw: &str) -> Option<(String, String, bool)> {
    normalize_source_ip_with_pool(raw).map(|(ip, subnet, _, is_v6)| (ip, subnet, is_v6))
}

/// 校验并归一化 CIDR（单 IP 自动补 /32 或 /128，截断主机位，拒绝 /0 与非法格式）。
pub fn normalize_cidr(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("网段不能为空".into());
    }
    let (addr_part, prefix_opt) = match s.split_once('/') {
        Some((a, p)) => (a.trim(), Some(p.trim())),
        None => (s, None),
    };
    let ip = canonical_ip(addr_part).ok_or_else(|| format!("无效的 IP 或网段格式：{s}"))?;
    match ip {
        IpAddr::V4(v4) => {
            let prefix: u8 = match prefix_opt {
                Some(p) => p
                    .parse::<u8>()
                    .map_err(|_| format!("无效的 IPv4 前缀长度：{p}"))?,
                None => 32,
            };
            if prefix == 0 || prefix > 32 {
                return Err("IPv4 前缀长度必须在 1–32 之间（禁止 /0）".into());
            }
            let mask = if prefix == 32 {
                u32::MAX
            } else {
                u32::MAX << (32 - prefix)
            };
            let masked = Ipv4Addr::from(u32::from(v4) & mask);
            Ok(format!("{masked}/{prefix}"))
        }
        IpAddr::V6(v6) => {
            let prefix: u8 = match prefix_opt {
                Some(p) => p
                    .parse::<u8>()
                    .map_err(|_| format!("无效的 IPv6 前缀长度：{p}"))?,
                None => 128,
            };
            if prefix == 0 || prefix > 128 {
                return Err("IPv6 前缀长度必须在 1–128 之间（禁止 /0）".into());
            }
            let mask = if prefix == 128 {
                u128::MAX
            } else {
                u128::MAX << (128 - prefix)
            };
            let masked = Ipv6Addr::from(u128::from(v6) & mask);
            Ok(format!("{masked}/{prefix}"))
        }
    }
}

/// 判断给定规范 IP 是否落入指定 CIDR 内。
pub fn ip_matches_cidr(ip_str: &str, cidr: &str) -> bool {
    let Some(ip) = canonical_ip(ip_str) else {
        return false;
    };
    let Ok(norm) = normalize_cidr(cidr) else {
        return false;
    };
    let Some((net_str, prefix_str)) = norm.split_once('/') else {
        return false;
    };
    let Ok(prefix) = prefix_str.parse::<u8>() else {
        return false;
    };
    let Some(net_ip) = canonical_ip(net_str) else {
        return false;
    };
    match (ip, net_ip) {
        (IpAddr::V4(a), IpAddr::V4(b)) => {
            let mask = if prefix == 32 {
                u32::MAX
            } else {
                u32::MAX << (32 - prefix)
            };
            (u32::from(a) & mask) == (u32::from(b) & mask)
        }
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            let mask = if prefix == 128 {
                u128::MAX
            } else {
                u128::MAX << (128 - prefix)
            };
            (u128::from(a) & mask) == (u128::from(b) & mask)
        }
        _ => false,
    }
}

/// 从托管节点池提取已知前置/中转节点 IP（用于排除落地机来源里的受控中转地址）。
pub fn extract_relay_ips(config: &AppConfig, current_node_id: &str) -> BTreeSet<String> {
    let mut relays = BTreeSet::new();
    for node in normalize_node_pool(config) {
        let front = node.topology_role == "front";
        if node.id == current_node_id || !(front || node.is_primary) {
            continue;
        }
        // 域名前置机沿用资产中登记的 IPv4，避免在每次审计时做网络解析。
        let host = node.host.trim();
        let address = canonical_ip(host).or_else(|| {
            if !front || !valid_import_host(host) {
                return None;
            }
            let raw = node.asset_details.as_ref()?.get("ipv4")?.as_str()?;
            raw.trim().parse::<Ipv4Addr>().ok().map(IpAddr::V4)
        });
        if let Some(ip) = address.filter(|ip| !is_ignored_source_ip(*ip)) {
            relays.insert(ip.to_string());
        }
    }
    relays
}

/// 判断一组并发 IP 的跨池/同池形态：返回 `(v4_detail, v6_detail, v4_pool, v6_pool, is_cross_pool_high, is_same_pool)`。
fn classify_pool_concurrency(ips: &[String]) -> (usize, usize, usize, usize, bool, bool) {
    let mut v4_details = BTreeSet::new();
    let mut v4_pools = BTreeSet::new();
    let mut v6_details = BTreeSet::new();
    let mut v6_pools = BTreeSet::new();
    for raw in ips {
        if let Some((_, detail, pool, is_v6)) = normalize_source_ip_with_pool(raw) {
            if is_v6 {
                v6_details.insert(detail);
                v6_pools.insert(pool);
            } else {
                v4_details.insert(detail);
                v4_pools.insert(pool);
            }
        }
    }
    let d4 = v4_details.len();
    let d6 = v6_details.len();
    let p4 = v4_pools.len();
    let p6 = v6_pools.len();
    let is_cross_pool = p4 >= MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD
        || p6 >= MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD;
    let is_same_pool = !is_cross_pool
        && ((d4 >= MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD && p4 == 1)
            || (d6 >= MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD && p6 == 1));
    (d4, d6, p4, p6, is_cross_pool, is_same_pool)
}

/// 兼容接口：判断给定一组并发 IP 是否构成跨池高风险并发共用。
pub fn classify_concurrent_ips(ips: &[String]) -> (usize, usize, usize, bool) {
    let (d4, d6, _, _, is_cross_pool, _) = classify_pool_concurrency(ips);
    (d4, d6, d4 + d6, is_cross_pool)
}

fn find_member_policy<'a>(
    policies: &'a [MemberPolicy],
    node_id: &str,
    user: &str,
) -> Option<&'a MemberPolicy> {
    policies
        .iter()
        .find(|p| p.node_id == node_id && p.name == user)
        .or_else(|| policies.iter().find(|p| p.node_id.is_empty() && p.name == user))
}

/// 综合实时连接、userSummary、持久化账本 24h IP 轨迹、已知中转排除与本机信任策略，输出统一 5 级成员防共用评估。
#[allow(clippy::too_many_arguments)]
pub fn assess_all_members_sharing_with_context(
    node_id: &str,
    configured_users: &[String],
    conns: &[AuditConnRow],
    user_summary: Option<&Value>,
    ledger: Option<&Value>,
    now_sec: u64,
    relay_ips: &BTreeSet<String>,
    policies: &[MemberPolicy],
    mut confirm: Option<&mut ConcurrentConfirmState>,
) -> BTreeMap<String, MemberSharingAssessment> {
    let mut names: BTreeSet<String> = configured_users
        .iter()
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .collect();
    for c in conns {
        if !c.user.trim().is_empty() {
            names.insert(c.user.clone());
        }
    }
    if let Some(obj) = user_summary.and_then(Value::as_object) {
        for key in obj.keys() {
            if !key.trim().is_empty() {
                names.insert(key.clone());
            }
        }
    }
    if let Some(users_obj) = ledger
        .and_then(|l| l.get("users"))
        .and_then(Value::as_object)
    {
        for key in users_obj.keys() {
            if !key.trim().is_empty() {
                names.insert(key.clone());
            }
        }
    }

    // 预索引连接，避免每成员重复全量扫描
    let mut conns_by_user: HashMap<&str, Vec<&AuditConnRow>> = HashMap::new();
    for c in conns {
        if !c.ended && !c.user.trim().is_empty() {
            conns_by_user.entry(&c.user).or_default().push(c);
        }
    }

    let cutoff = now_sec.saturating_sub(MEMBER_SHARING_WINDOW_SEC);
    let max_future = now_sec.saturating_add(300);
    let mut out = BTreeMap::new();

    for user in names {
        let policy = find_member_policy(policies, node_id, &user);
        let trust_multi_exit = policy.is_some_and(|p| p.trust_multi_exit);
        let trusted_cidrs: Vec<String> = policy
            .map(|p| {
                p.trusted_cidrs
                    .iter()
                    .take(MEMBER_SHARING_MAX_TRUSTED_CIDRS)
                    .filter_map(|entry| normalize_cidr(&entry.network).ok())
                    .collect()
            })
            .unwrap_or_default();

        let classify_exclusion = |ip: &str| -> &'static str {
            if relay_ips.contains(ip) {
                "relay"
            } else if trusted_cidrs.iter().any(|cidr| ip_matches_cidr(ip, cidr)) {
                "trusted"
            } else {
                ""
            }
        };

        let mut active_ips_set: BTreeSet<String> = BTreeSet::new();
        let mut evaluated_active_ips: BTreeSet<String> = BTreeSet::new();
        let mut excluded_relay_set: BTreeSet<String> = BTreeSet::new();
        let mut entries: BTreeMap<String, MemberIpEntry> = BTreeMap::new();

        // 1. 载入远端持久化账本中最近 24h IP 轨迹并按当前规则重放并发事件（彻底去除旧 /24 峰值污染）
        let mut peak_concurrent_subnets_24h = 0usize;
        let mut last_concurrent_at = 0u64;
        let mut last_concurrent_ips: Vec<String> = Vec::new();
        let mut history_cross_pool = false;

        if let Some(u_ledger) = ledger
            .and_then(|l| l.get("users"))
            .and_then(|u| u.get(&user))
            .and_then(Value::as_object)
        {
            if let Some(arr) = u_ledger.get("recentIps").and_then(Value::as_array) {
                for item in arr {
                    let raw_ip = item.get("ip").and_then(Value::as_str).unwrap_or("");
                    let Some((ip, subnet, pool_prefix, is_ipv6)) =
                        normalize_source_ip_with_pool(raw_ip)
                    else {
                        continue;
                    };
                    let last_seen = item.get("lastSeen").and_then(Value::as_u64).unwrap_or(0);
                    if last_seen > 0 && (last_seen < cutoff || last_seen > max_future) {
                        continue;
                    }
                    let first_seen = item
                        .get("firstSeen")
                        .and_then(Value::as_u64)
                        .unwrap_or(last_seen);
                    let hits = item.get("hits").and_then(Value::as_u64).unwrap_or(1);
                    let excluded = classify_exclusion(&ip).to_string();
                    entries
                        .entry(ip.clone())
                        .and_modify(|existing| {
                            if first_seen > 0 {
                                existing.first_seen = if existing.first_seen == 0 {
                                    first_seen
                                } else {
                                    existing.first_seen.min(first_seen)
                                };
                            }
                            existing.last_seen = existing.last_seen.max(last_seen);
                            existing.hits = existing.hits.max(hits);
                        })
                        .or_insert(MemberIpEntry {
                            ip,
                            subnet,
                            pool_prefix,
                            is_ipv6,
                            first_seen,
                            last_seen,
                            hits,
                            active: false,
                            excluded_reason: excluded,
                        });
                }
            }

            let ledger_concurrent_at = u_ledger
                .get("lastConcurrentAt")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if ledger_concurrent_at >= cutoff && ledger_concurrent_at <= max_future {
                let raw_event_ips: Vec<String> = u_ledger
                    .get("lastConcurrentIps")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .filter_map(|raw| {
                                normalize_source_ip_with_pool(raw).map(|(ip, _, _, _)| ip)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let filtered_event_ips: Vec<String> = raw_event_ips
                    .iter()
                    .filter(|ip| classify_exclusion(ip).is_empty())
                    .cloned()
                    .collect();
                let (ed4, ed6, _, _, e_cross, _) = classify_pool_concurrency(&filtered_event_ips);
                if e_cross {
                    history_cross_pool = true;
                    last_concurrent_at = ledger_concurrent_at;
                    last_concurrent_ips = filtered_event_ips;
                    peak_concurrent_subnets_24h = (ed4 + ed6).max(2);
                }
            }
        }

        // 重放顶层 concurrentEvents（如 v2 Python 守护写入），仅采信通过当前跨池与排除规则的事件
        if let Some(events) = ledger
            .and_then(|l| l.get("concurrentEvents"))
            .and_then(Value::as_array)
        {
            for ev in events {
                if ev.get("user").and_then(Value::as_str) != Some(user.as_str()) {
                    continue;
                }
                let ts = ev.get("ts").and_then(Value::as_u64).unwrap_or(0);
                if ts < cutoff || ts > max_future {
                    continue;
                }
                let ev_ips: Vec<String> = ev
                    .get("ips")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .filter_map(|raw| {
                                normalize_source_ip_with_pool(raw).map(|(ip, _, _, _)| ip)
                            })
                            .filter(|ip| classify_exclusion(ip).is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                let (ed4, ed6, _, _, e_cross, _) = classify_pool_concurrency(&ev_ips);
                if e_cross {
                    history_cross_pool = true;
                    peak_concurrent_subnets_24h = peak_concurrent_subnets_24h.max(ed4 + ed6);
                    if ts >= last_concurrent_at {
                        last_concurrent_at = ts;
                        last_concurrent_ips = ev_ips;
                    }
                }
            }
        }

        // 2. 合并当前有效帧连接与 userSummary 中的实时来源 IP
        let mut record_active = |raw_ip: &str| {
            let Some((ip, subnet, pool_prefix, is_ipv6)) = normalize_source_ip_with_pool(raw_ip)
            else {
                return;
            };
            let excluded = classify_exclusion(&ip);
            active_ips_set.insert(ip.clone());
            if excluded == "relay" {
                excluded_relay_set.insert(ip.clone());
            } else if excluded.is_empty() {
                evaluated_active_ips.insert(ip.clone());
            }
            entries
                .entry(ip.clone())
                .and_modify(|existing| {
                    existing.active = true;
                    existing.last_seen = existing.last_seen.max(now_sec);
                    if existing.first_seen == 0 {
                        existing.first_seen = now_sec;
                    }
                    existing.hits = existing.hits.max(1);
                    existing.excluded_reason = excluded.to_string();
                })
                .or_insert(MemberIpEntry {
                    ip,
                    subnet,
                    pool_prefix,
                    is_ipv6,
                    first_seen: now_sec,
                    last_seen: now_sec,
                    hits: 1,
                    active: true,
                    excluded_reason: excluded.to_string(),
                });
        };

        if let Some(user_conns) = conns_by_user.get(user.as_str()) {
            for c in user_conns {
                record_active(&c.source_ip);
            }
        }
        if let Some(arr) = user_summary
            .and_then(|s| s.get(&user))
            .and_then(|u| u.get("sourceIPs"))
            .and_then(Value::as_array)
        {
            for ip_val in arr {
                if let Some(raw_ip) = ip_val.as_str() {
                    record_active(raw_ip);
                }
            }
        }

        let has_active_connections = conns_by_user.contains_key(user.as_str())
            || user_summary
                .and_then(|summary| summary.get(&user))
                .and_then(|row| row.get("activeConnections"))
                .and_then(Value::as_u64)
                .is_some_and(|count| count > 0);
        let active_ips: Vec<String> = active_ips_set.into_iter().collect();
        let evaluated_vec: Vec<String> = evaluated_active_ips.into_iter().collect();
        let excluded_relay_ips: Vec<String> = excluded_relay_set.into_iter().collect();

        let (active_v4, active_v6, active_v4_pools, active_v6_pools, is_cross_pool, is_same_pool) =
            classify_pool_concurrency(&evaluated_vec);
        let active_subnets: Vec<String> = evaluated_vec
            .iter()
            .filter_map(|ip| normalize_source_ip_with_pool(ip).map(|(_, s, _, _)| s))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let active_pool_prefixes: Vec<String> = evaluated_vec
            .iter()
            .filter_map(|ip| normalize_source_ip_with_pool(ip).map(|(_, _, p, _)| p))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let active_subnet_total = active_subnets.len();
        let is_dual_stack = active_v4 == 1 && active_v6 == 1;

        let pair_key = if is_cross_pool {
            active_pool_prefixes.join("|")
        } else {
            String::new()
        };
        let confirmed_high = if is_cross_pool {
            match confirm.as_deref_mut() {
                Some(state) => state.observe(node_id, &user, &pair_key, now_sec),
                None => true,
            }
        } else {
            if let Some(state) = confirm.as_deref_mut() {
                state.observe(node_id, &user, "", now_sec);
            }
            false
        };

        if is_cross_pool && confirmed_high && !trust_multi_exit {
            peak_concurrent_subnets_24h = peak_concurrent_subnets_24h.max(active_subnet_total);
            last_concurrent_at = now_sec;
            last_concurrent_ips = evaluated_vec.clone();
        } else if active_subnet_total > 0 {
            peak_concurrent_subnets_24h = peak_concurrent_subnets_24h.max(1);
        }

        let mut distinct_v4_24h: BTreeSet<&str> = BTreeSet::new();
        let mut distinct_v6_24h: BTreeSet<&str> = BTreeSet::new();
        for entry in entries.values() {
            if !entry.excluded_reason.is_empty() {
                continue;
            }
            if entry.is_ipv6 {
                distinct_v6_24h.insert(&entry.subnet);
            } else {
                distinct_v4_24h.insert(&entry.subnet);
            }
        }
        let distinct_ips_24h = entries.len();
        let distinct_subnets_24h = distinct_v4_24h.len() + distinct_v6_24h.len();
        let is_roaming = distinct_v4_24h.len() >= MEMBER_SHARING_ROAMING_SUBNET_THRESHOLD
            || distinct_v6_24h.len() >= MEMBER_SHARING_ROAMING_SUBNET_THRESHOLD;

        let mut reason_codes: Vec<String> = Vec::new();
        if !excluded_relay_ips.is_empty() {
            reason_codes.push("relay_excluded".into());
        }
        if !trusted_cidrs.is_empty() {
            reason_codes.push("cidr_allowlist".into());
        }
        if trust_multi_exit {
            reason_codes.push("trust_multi_exit".into());
        }

        let (risk_level, risk_label) = if !active_ips.is_empty()
            && evaluated_vec.is_empty()
            && !excluded_relay_ips.is_empty()
            && excluded_relay_ips.len() == active_ips.len()
        {
            reason_codes.push("relay_only".into());
            ("relay_only".to_string(), "仅见中转 · 终端未知".to_string())
        } else if !active_ips.is_empty() && evaluated_vec.is_empty() {
            reason_codes.push("trusted_cidrs_only".into());
            (
                "trusted".to_string(),
                format!("已信任来源 · {} IP", active_ips.len()),
            )
        } else if is_cross_pool {
            if trust_multi_exit {
                reason_codes.push("cross_pool_trusted".into());
                (
                    "trusted".to_string(),
                    format!("已信任多出口 · {active_subnet_total} 网段"),
                )
            } else if confirmed_high {
                reason_codes.push("cross_pool_concurrent".into());
                let pool_cnt = active_v4_pools.max(active_v6_pools).max(2);
                (
                    "high".to_string(),
                    format!("跨网段并发 · {pool_cnt} 段"),
                )
            } else {
                reason_codes.push("cross_pool_observing".into());
                ("observing".to_string(), "跨段核对中".to_string())
            }
        } else if is_same_pool {
            if trust_multi_exit {
                reason_codes.push("same_pool_trusted".into());
                (
                    "trusted".to_string(),
                    format!("已信任多出口 · {} IP", evaluated_vec.len()),
                )
            } else {
                reason_codes.push("same_carrier_pool".into());
                (
                    "same_pool".to_string(),
                    format!("同段多出口 · {} 出口", evaluated_vec.len()),
                )
            }
        } else if history_cross_pool && !trust_multi_exit {
            reason_codes.push("recent_cross_pool".into());
            (
                "recent_shared".to_string(),
                format!("24h 内曾并发 · {peak_concurrent_subnets_24h} 网段"),
            )
        } else if is_dual_stack {
            reason_codes.push("dual_stack_exempt".into());
            ("dual_stack".to_string(), "双栈在线".to_string())
        } else if is_roaming && active_ips.is_empty() {
            reason_codes.push("roaming_24h".into());
            (
                "roaming".to_string(),
                format!("多出口切换 · 24h {distinct_subnets_24h} 段"),
            )
        } else if is_roaming {
            reason_codes.push("roaming_active".into());
            (
                "roaming".to_string(),
                format!("在线 · 24h {distinct_subnets_24h} 段"),
            )
        } else if !active_ips.is_empty() {
            (
                "normal".to_string(),
                format!("在线 · {} IP", active_ips.len()),
            )
        } else {
            ("offline".to_string(), "离线".to_string())
        };

        let mut recent_ips: Vec<MemberIpEntry> = entries.into_values().collect();
        recent_ips.sort_by(|a, b| {
            b.active
                .cmp(&a.active)
                .then_with(|| b.last_seen.cmp(&a.last_seen))
                .then_with(|| a.ip.cmp(&b.ip))
        });
        recent_ips.truncate(MEMBER_IP_HISTORY_MAX_ENTRIES);

        out.insert(
            user.clone(),
            MemberSharingAssessment {
                has_active_connections,
                user,
                risk_level,
                risk_label,
                active_ips,
                active_subnets,
                active_pool_prefixes,
                active_v4_subnets: active_v4,
                active_v6_subnets: active_v6,
                active_v4_pools,
                active_v6_pools,
                distinct_ips_24h,
                distinct_subnets_24h,
                peak_concurrent_subnets_24h,
                last_concurrent_at,
                last_concurrent_ips,
                trust_multi_exit,
                trusted_cidrs,
                excluded_relay_ips,
                reason_codes,
                recent_ips,
            },
        );
    }

    out
}

/// 兼容默认无策略入口（用于无上下文单元测试、演示初始帧等场景）。
pub fn assess_all_members_sharing(
    configured_users: &[String],
    conns: &[AuditConnRow],
    user_summary: Option<&Value>,
    ledger: Option<&Value>,
    now_sec: u64,
) -> BTreeMap<String, MemberSharingAssessment> {
    let empty_relays = BTreeSet::new();
    assess_all_members_sharing_with_context(
        "",
        configured_users,
        conns,
        user_summary,
        ledger,
        now_sec,
        &empty_relays,
        &[],
        None,
    )
}

/// 汇总整机成员防共用告警概览（供总览页与全节点巡检表共用；`flagged_users` 严格仅含实时跨段高风险 `high`）。
pub fn summarize_node_sharing(
    assessments: &BTreeMap<String, MemberSharingAssessment>,
) -> NodeSharingSummary {
    let mut summary = NodeSharingSummary::default();
    for item in assessments.values() {
        if item.user != crate::constants::UNATTRIBUTED_MEMBER_LABEL
            && (item.has_active_connections || !item.active_ips.is_empty())
        {
            summary.online_members += 1;
        }
        match item.risk_level.as_str() {
            "high" => {
                summary.high_risk_members += 1;
                summary.flagged_users.push(item.user.clone());
            }
            "observing" => {
                summary.observing_members += 1;
            }
            "same_pool" => {
                summary.same_pool_members += 1;
            }
            "recent_shared" => {
                summary.recent_shared_members += 1;
            }
            "roaming" => {
                summary.roaming_members += 1;
            }
            _ => {}
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrustedCidrEntry;
    use serde_json::json;

    #[test]
    fn relay_ips_prefer_connection_ip_and_only_fall_back_for_domain_fronts() {
        let cfg: AppConfig = serde_json::from_value(json!({
            "natNodes": [
                {"id":"a", "topologyRole":"front", "publicIp":"192.0.2.1", "assetDetails":{"ipv4":"192.0.2.99"}},
                {"id":"b", "topologyRole":"front", "publicIp":"198.51.100.2"},
                {"id":"c", "topologyRole":"front", "publicIp":"relay.example.com", "assetDetails":{"ipv4":"203.0.113.3"}},
                {"id":"d", "topologyRole":"standalone", "publicIp":"example.com", "assetDetails":{"ipv4":"192.0.2.4"}},
                {"id":"e", "topologyRole":"front", "publicIp":"example.com", "assetDetails":{"ipv4":"192.0.2.5:22"}},
                {"id":"f", "topologyRole":"front", "publicIp":"example.com"},
                {"id":"g", "topologyRole":"front", "publicIp":"bad host", "assetDetails":{"ipv4":"192.0.2.7"}}
            ]
        })).unwrap();
        let mut expected = BTreeSet::from([
            "192.0.2.1".to_owned(),
            "198.51.100.2".to_owned(),
            "203.0.113.3".to_owned(),
        ]);
        assert_eq!(extract_relay_ips(&cfg, "landing"), expected);
        expected.remove("203.0.113.3");
        assert_eq!(extract_relay_ips(&cfg, "c"), expected);
    }

    #[test]
    fn pruning_idless_connections_preserves_distinct_ports() {
        let mut tracker = AuditTracker::default();
        let conns = (0..=AUDIT_RECENT_LIMIT)
            .map(|index| AuditConnRow {
                host: "example.com".into(),
                port: (index + 1) as u16,
                ..Default::default()
            })
            .collect::<Vec<_>>();
        tracker.merge_recent("demo", &conns, 1000);
        let retained = tracker.merge_recent("demo", &[], 1100);
        assert_eq!(retained.len(), AUDIT_RECENT_LIMIT);
        assert!(retained.iter().all(|row| row.ended));
    }

    #[test]
    fn online_count_includes_missing_ip_but_excludes_unattributed_connections() {
        let summary = json!({
            "Alice": {"activeConnections": 2},
            "Bob": {"activeConnections": 0},
            "未标注": {"activeConnections": 4, "sourceIPs": ["192.0.2.7"]}
        });
        let assessed = assess_all_members_sharing(&[], &[], Some(&summary), None, 1_765_900_000);
        assert!(assessed["Alice"].has_active_connections);
        assert_eq!(summarize_node_sharing(&assessed).online_members, 1);
    }

    #[test]
    fn sharing_assessment_separates_same_pool_cgnat_from_cross_pool_high_risk() {
        let now = 1_765_900_000u64;
        let users = vec![
            "Alice".into(),
            "Me".into(),
            "Bob".into(),
            "Carol".into(),
            "Dave".into(),
        ];
        let conns = vec![
            // Alice: two different /16 pools -> true cross-pool high risk
            AuditConnRow {
                id: "1".into(),
                user: "Alice".into(),
                source_ip: "192.0.2.15".into(),
                ..Default::default()
            },
            AuditConnRow {
                id: "2".into(),
                user: "Alice".into(),
                source_ip: "::ffff:198.51.100.22".into(),
                ..Default::default()
            },
            // Me: two documentation /64 networks in the same /48 carrier pool.
            AuditConnRow {
                id: "3".into(),
                user: "Me".into(),
                source_ip: "2001:db8:abcd:12::99".into(),
                ..Default::default()
            },
            AuditConnRow {
                id: "4".into(),
                user: "Me".into(),
                source_ip: "2001:db8:abcd:99::1".into(),
                ..Default::default()
            },
            // Bob: 1v4 + 1v6 dual-stack -> dual_stack (good, not roaming!)
            AuditConnRow {
                id: "5".into(),
                user: "Bob".into(),
                source_ip: "192.0.2.30".into(),
                ..Default::default()
            },
            AuditConnRow {
                id: "6".into(),
                user: "Bob".into(),
                source_ip: "2001:db8:1:2::9".into(),
                ..Default::default()
            },
        ];
        let ledger = json!({
            "users": {
                "Carol": {
                    "recentIps": [
                        { "ip": "192.0.2.40", "firstSeen": now - 7200, "lastSeen": now - 3600, "hits": 4 },
                        { "ip": "203.0.113.88", "firstSeen": now - 1800, "lastSeen": now - 600, "hits": 3 }
                    ],
                    "peakConcurrentSubnets24h": 1
                },
                "Dave": {
                    "recentIps": [
                        { "ip": "192.0.2.50", "firstSeen": now - 5400, "lastSeen": now - 1200, "hits": 5 },
                        { "ip": "203.0.113.99", "firstSeen": now - 5300, "lastSeen": now - 1200, "hits": 5 }
                    ],
                    "peakConcurrentSubnets24h": 2,
                    "lastConcurrentAt": now - 1200,
                    "lastConcurrentIps": ["192.0.2.50", "203.0.113.99"]
                },
                // Historical old /64 same-/48 peak on Me must NOT turn Me into recent_shared or high
                "Me": {
                    "peakConcurrentSubnets24h": 3,
                    "lastConcurrentAt": now - 300,
                    "lastConcurrentIps": ["2001:db8:abcd:12::99", "2001:db8:abcd:99::1"]
                }
            }
        });
        let assessed = assess_all_members_sharing(&users, &conns, None, Some(&ledger), now);
        assert_eq!(assessed["Alice"].risk_level, "high");
        assert_eq!(assessed["Alice"].active_v4_pools, 2);
        assert_eq!(assessed["Me"].risk_level, "same_pool");
        assert_eq!(assessed["Me"].active_v6_subnets, 2);
        assert_eq!(assessed["Me"].active_v6_pools, 1);
        assert_eq!(assessed["Bob"].risk_level, "dual_stack");
        assert_eq!(assessed["Carol"].risk_level, "roaming");
        assert_eq!(assessed["Dave"].risk_level, "recent_shared");

        let summary = summarize_node_sharing(&assessed);
        assert_eq!(summary.online_members, 3);
        assert_eq!(summary.high_risk_members, 1);
        assert_eq!(summary.same_pool_members, 1);
        assert_eq!(summary.recent_shared_members, 1);
        assert_eq!(summary.roaming_members, 1); // Bob dual_stack is NOT counted as roaming
        assert_eq!(summary.flagged_users, vec!["Alice"]);
    }

    #[test]
    fn stateful_confirm_requires_sustained_cross_pool_frames_and_respects_policy_and_relays() {
        let now = 1_765_900_000u64;
        let users = vec!["Alice".into(), "RelayUser".into()];
        let conns = vec![
            AuditConnRow {
                id: "1".into(),
                user: "Alice".into(),
                source_ip: "192.0.2.15".into(),
                ..Default::default()
            },
            AuditConnRow {
                id: "2".into(),
                user: "Alice".into(),
                source_ip: "198.51.100.22".into(),
                ..Default::default()
            },
            AuditConnRow {
                id: "3".into(),
                user: "RelayUser".into(),
                source_ip: "203.0.113.10".into(),
                ..Default::default()
            },
        ];
        let mut relays = BTreeSet::new();
        relays.insert("203.0.113.10".to_string());
        let mut confirm = ConcurrentConfirmState::default();

        // Frame 1 -> observing (not immediately red)
        let r1 = assess_all_members_sharing_with_context(
            "vps_main",
            &users,
            &conns,
            None,
            None,
            now,
            &relays,
            &[],
            Some(&mut confirm),
        );
        assert_eq!(r1["Alice"].risk_level, "observing");
        assert_eq!(r1["RelayUser"].risk_level, "relay_only");

        // Frame 2 at +12s -> confirmed high
        let r2 = assess_all_members_sharing_with_context(
            "vps_main",
            &users,
            &conns,
            None,
            None,
            now + 12,
            &relays,
            &[],
            Some(&mut confirm),
        );
        assert_eq!(r2["Alice"].risk_level, "high");

        // Adding trusted CIDR for 198.51.100.0/24 leaves only 1 active pool -> normal
        let policies = vec![MemberPolicy {
            node_id: "vps_main".into(),
            name: "Alice".into(),
            trust_multi_exit: false,
            trusted_cidrs: vec![TrustedCidrEntry {
                network: "198.51.100.0/24".into(),
                note: "home".into(),
            }],
            updated_at: now,
        }];
        let r3 = assess_all_members_sharing_with_context(
            "vps_main",
            &users,
            &conns,
            None,
            None,
            now + 22,
            &relays,
            &policies,
            Some(&mut confirm),
        );
        assert_eq!(r3["Alice"].risk_level, "normal");
    }

    #[test]
    fn rate_tracker_handles_idle_gap_and_counter_reset() {
        let mut tracker = AuditTracker::default();
        let r0 = tracker.compute_rates("n1", 1000, 2000, &[], 10_000);
        assert_eq!(r0.rate_state, "warming");
        assert!(!r0.has_sample);

        let r1 = tracker.compute_rates("n1", 1000, 2000, &[], 20_000);
        assert_eq!(r1.rate_state, "idle");
        assert!(r1.has_sample);
        assert_eq!(r1.total_down_bps, 0);

        let r2 = tracker.compute_rates("n1", 1000, 12_240, &[], 30_000);
        assert_eq!(r2.rate_state, "ok");
        assert_eq!(r2.total_down_bps, 1024);

        // Counter rollback (engine restart)
        let r3 = tracker.compute_rates("n1", 500, 500, &[], 40_000);
        assert_eq!(r3.rate_state, "reset");
        assert!(!r3.has_sample);

        // Long gap (>120s)
        let r4 = tracker.compute_rates("n1", 5000, 5000, &[], 200_000);
        assert_eq!(r4.rate_state, "gap");
        assert!(!r4.has_sample);
    }

    #[test]
    fn cidr_normalization_and_matching_works_for_v4_and_v6() {
        assert_eq!(normalize_cidr("203.0.113.42").unwrap(), "203.0.113.42/32");
        assert_eq!(normalize_cidr("198.51.100.245/24").unwrap(), "198.51.100.0/24");
        assert!(normalize_cidr("0.0.0.0/0").is_err());
        assert!(ip_matches_cidr("198.51.100.233", "198.51.100.0/24"));
        assert!(!ip_matches_cidr("203.0.113.233", "198.51.100.0/24"));
        assert_eq!(
            normalize_cidr("2001:db8:abcd:12::99/48").unwrap(),
            "2001:db8:abcd::/48"
        );
        assert!(ip_matches_cidr("2001:db8:abcd:99::1", "2001:db8:abcd::/48"));
    }

    #[test]
    fn normalize_ip_filters_loopback_and_maps_ipv4() {
        assert_eq!(normalize_source_ip("127.0.0.1"), None);
        assert_eq!(normalize_source_ip("::1"), None);
        assert_eq!(
            normalize_source_ip("::ffff:203.0.113.42"),
            Some(("203.0.113.42".into(), "203.0.113.0/24".into(), false))
        );
        assert_eq!(
            normalize_source_ip("[2001:db8:abcd:12::99]"),
            Some((
                "2001:db8:abcd:12::99".into(),
                "2001:db8:abcd:12::/64".into(),
                true
            ))
        );
    }
}
