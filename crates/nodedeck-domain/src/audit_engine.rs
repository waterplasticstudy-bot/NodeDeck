//! 零分配抖动的连接审计引擎：增量速率计算、60 秒有界连接留存、国内绕流/定位风险检测与成员多人共用判定

use crate::constants::{
    AUDIT_MIN_SAMPLE_MS, AUDIT_RECENT_LIMIT, AUDIT_RECENT_TTL_MS, MEMBER_IP_HISTORY_MAX_ENTRIES,
    MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD, MEMBER_SHARING_ROAMING_SUBNET_THRESHOLD,
    MEMBER_SHARING_WINDOW_SEC, SUSPICIOUS_LOCATION_DOMAINS,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::IpAddr;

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
    pub last_seen_ms: u64,
    pub ended: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRate {
    pub up_bps: u64,
    pub down_bps: u64,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRates {
    pub has_sample: bool,
    pub total_up_bps: u64,
    pub total_down_bps: u64,
    pub users: HashMap<String, UserRate>,
}

struct PrevSnapshot {
    ts_ms: u64,
    upload_total: u64,
    download_total: u64,
    conns: HashMap<String, (u64, u64)>,
}

/// 按节点隔离的有界审计状态机（消除 JS 端每帧展开排序的 42MB GC 抖动）
#[derive(Default)]
pub struct AuditTracker {
    prev_rates: HashMap<String, PrevSnapshot>,
    recent_by_node: HashMap<String, HashMap<String, AuditConnRow>>,
}

impl AuditTracker {
    pub fn clear_node(&mut self, node_id: &str) {
        self.prev_rates.remove(node_id);
        self.recent_by_node.remove(node_id);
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
            // Frequent IPC polling must not keep replacing the baseline before a sample matures.
            if now_ms.saturating_sub(prev.ts_ms) < AUDIT_MIN_SAMPLE_MS {
                return out;
            }
            let dt = (now_ms - prev.ts_ms) as f64 / 1000.0;
            out.has_sample = true;
            if upload_total >= prev.upload_total {
                out.total_up_bps = ((upload_total - prev.upload_total) as f64 / dt).round() as u64;
            }
            if download_total >= prev.download_total {
                out.total_down_bps = ((download_total - prev.download_total) as f64 / dt).round() as u64;
            }
            let mut acc: HashMap<&str, (f64, f64)> = HashMap::new();
            for c in conns {
                if c.id.is_empty() {
                    continue;
                }
                let (du, dd) = match prev.conns.get(&c.id) {
                    Some(&(pu, pd)) => (
                        if c.upload >= pu { c.upload - pu } else { c.upload },
                        if c.download >= pd { c.download - pd } else { c.download },
                    ),
                    None => (c.upload, c.download),
                };
                let user = if c.user.is_empty() { "未标注" } else { &c.user };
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
            rows.select_nth_unstable_by(AUDIT_RECENT_LIMIT, |a, b| b.last_seen_ms.cmp(&a.last_seen_ms));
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
    format!("{}|{}|{}|{}|{}|{}", row.user, row.source_ip, row.dest_ip, row.host, row.port, row.network)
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
        "qq.com", "wechat.com", "alipay.com", "taobao.com", "tmall.com", "jd.com",
        "baidu.com", "bilibili.com", "douyin.com", "163.com", "126.com", "weibo.com",
        "zhihu.com", "aliyun.com", "aliyuncs.com",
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
            id: c.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            user: c.get("user").and_then(Value::as_str).unwrap_or("").to_string(),
            host: c.get("host").and_then(Value::as_str).unwrap_or("").to_string(),
            source_ip: c.get("sourceIP").or_else(|| c.get("srcIp")).and_then(Value::as_str).unwrap_or("").to_string(),
            dest_ip: c.get("destIP").or_else(|| c.get("dstIp")).and_then(Value::as_str).unwrap_or("").to_string(),
            port: c.get("port").or_else(|| c.get("dstPort")).and_then(|v| {
                if let Some(port) = v.as_str() {
                    port.parse().ok()
                } else {
                    u16::try_from(v.as_u64()?).ok()
                }
            }).unwrap_or_default(),
            network: c.get("network").and_then(Value::as_str).unwrap_or("tcp").to_string(),
            upload: c.get("upload").and_then(Value::as_u64).unwrap_or(0),
            download: c.get("download").and_then(Value::as_u64).unwrap_or(0),
            inbound_tag: c.get("inboundTag").and_then(Value::as_str).unwrap_or("").to_string(),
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
    pub is_ipv6: bool,
    pub first_seen: u64,
    pub last_seen: u64,
    pub hits: u64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct MemberSharingAssessment {
    pub user: String,
    /// "high" | "recent_shared" | "dual_stack" | "roaming" | "normal" | "offline"
    pub risk_level: String,
    pub risk_label: String,
    pub active_ips: Vec<String>,
    pub active_subnets: Vec<String>,
    pub active_v4_subnets: usize,
    pub active_v6_subnets: usize,
    pub distinct_ips_24h: usize,
    pub distinct_subnets_24h: usize,
    pub peak_concurrent_subnets_24h: usize,
    pub last_concurrent_at: u64,
    pub last_concurrent_ips: Vec<String>,
    pub recent_ips: Vec<MemberIpEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct NodeSharingSummary {
    pub online_members: usize,
    pub high_risk_members: usize,
    pub recent_shared_members: usize,
    pub roaming_members: usize,
    pub flagged_users: Vec<String>,
}

/// 归一化来源 IP 并计算其公网归属网段（IPv4 `/24`、IPv6 `/64`）；过滤回环与未指定地址。
pub fn normalize_source_ip(raw: &str) -> Option<(String, String, bool)> {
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
    let canonical = match parsed {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
        IpAddr::V4(v4) => IpAddr::V4(v4),
    };
    if canonical.is_loopback() || canonical.is_unspecified() {
        return None;
    }
    match canonical {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            Some((v4.to_string(), format!("{a}.{b}.{c}.0/24"), false))
        }
        IpAddr::V6(v6) => {
            let seg = v6.segments();
            Some((
                v6.to_string(),
                format!("{:x}:{:x}:{:x}:{:x}::/64", seg[0], seg[1], seg[2], seg[3]),
                true,
            ))
        }
    }
}

/// 判断给定一组并发 IP 是否构成真正的多地并发共用（排除单人纯 1×IPv4 + 1×IPv6 双栈场景）。
pub fn classify_concurrent_ips(ips: &[String]) -> (usize, usize, usize, bool) {
    let mut v4_subnets = BTreeSet::new();
    let mut v6_subnets = BTreeSet::new();
    for raw in ips {
        if let Some((_, subnet, is_v6)) = normalize_source_ip(raw) {
            if is_v6 {
                v6_subnets.insert(subnet);
            } else {
                v4_subnets.insert(subnet);
            }
        }
    }
    let v4 = v4_subnets.len();
    let v6 = v6_subnets.len();
    let total = v4 + v6;
    let is_high_risk = v4 >= MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD
        || v6 >= MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD
        || total > MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD;
    (v4, v6, total, is_high_risk)
}

/// 综合实时连接、userSummary、recentLogSummary 与远端持久化账本 24h IP 轨迹，输出每个成员的防共用风险评估。
pub fn assess_all_members_sharing(
    configured_users: &[String],
    conns: &[AuditConnRow],
    user_summary: Option<&Value>,
    ledger: Option<&Value>,
    now_sec: u64,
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

    let cutoff = now_sec.saturating_sub(MEMBER_SHARING_WINDOW_SEC);
    let mut out = BTreeMap::new();

    for user in names {
        let mut active_ips_set: BTreeSet<String> = BTreeSet::new();
        let mut active_v4_subnets: BTreeSet<String> = BTreeSet::new();
        let mut active_v6_subnets: BTreeSet<String> = BTreeSet::new();
        let mut entries: BTreeMap<String, MemberIpEntry> = BTreeMap::new();

        // 1. 载入远端持久化账本中最近 24h IP 轨迹与并发峰值
        let mut peak_concurrent_subnets_24h = 0usize;
        let mut last_concurrent_at = 0u64;
        let mut last_concurrent_ips: Vec<String> = Vec::new();

        if let Some(u_ledger) = ledger
            .and_then(|l| l.get("users"))
            .and_then(|u| u.get(&user))
            .and_then(Value::as_object)
        {
            if let Some(arr) = u_ledger.get("recentIps").and_then(Value::as_array) {
                for item in arr {
                    let raw_ip = item.get("ip").and_then(Value::as_str).unwrap_or("");
                    let Some((ip, subnet, is_ipv6)) = normalize_source_ip(raw_ip) else {
                        continue;
                    };
                    let last_seen = item.get("lastSeen").and_then(Value::as_u64).unwrap_or(0);
                    if last_seen > 0 && last_seen < cutoff {
                        continue;
                    }
                    let first_seen = item
                        .get("firstSeen")
                        .and_then(Value::as_u64)
                        .unwrap_or(last_seen);
                    let hits = item.get("hits").and_then(Value::as_u64).unwrap_or(1);
                    entries
                        .entry(ip.clone())
                        .and_modify(|existing| {
                            existing.first_seen = existing.first_seen.min(first_seen);
                            existing.last_seen = existing.last_seen.max(last_seen);
                            existing.hits = existing.hits.max(hits);
                        })
                        .or_insert(MemberIpEntry {
                            ip,
                            subnet,
                            is_ipv6,
                            first_seen,
                            last_seen,
                            hits,
                            active: false,
                        });
                }
            }
            let ledger_concurrent_at = u_ledger
                .get("lastConcurrentAt")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if ledger_concurrent_at >= cutoff {
                last_concurrent_at = ledger_concurrent_at;
                last_concurrent_ips = u_ledger
                    .get("lastConcurrentIps")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .filter_map(|raw| normalize_source_ip(raw).map(|(ip, _, _)| ip))
                            .collect()
                    })
                    .unwrap_or_default();
                let (_, _, c_total, c_high) = classify_concurrent_ips(&last_concurrent_ips);
                let raw_peak = u_ledger
                    .get("peakConcurrentSubnets24h")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                peak_concurrent_subnets_24h = if c_high {
                    raw_peak.max(c_total)
                } else if last_concurrent_ips.is_empty() {
                    raw_peak
                } else {
                    1
                };
            }
        }

        // 2. 合并实时连接与 userSummary 中的当前来源 IP
        let mut record_active = |raw_ip: &str| {
            let Some((ip, subnet, is_ipv6)) = normalize_source_ip(raw_ip) else {
                return;
            };
            active_ips_set.insert(ip.clone());
            if is_ipv6 {
                active_v6_subnets.insert(subnet.clone());
            } else {
                active_v4_subnets.insert(subnet.clone());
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
                })
                .or_insert(MemberIpEntry {
                    ip,
                    subnet,
                    is_ipv6,
                    first_seen: now_sec,
                    last_seen: now_sec,
                    hits: 1,
                    active: true,
                });
        };

        for c in conns {
            if c.user == user && !c.ended {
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

        let active_ips: Vec<String> = active_ips_set.into_iter().collect();
        let active_v4 = active_v4_subnets.len();
        let active_v6 = active_v6_subnets.len();
        let mut active_subnets: Vec<String> = active_v4_subnets
            .into_iter()
            .chain(active_v6_subnets)
            .collect();
        active_subnets.sort();
        let active_subnet_total = active_subnets.len();
        let is_live_high = active_v4 >= MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD
            || active_v6 >= MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD
            || active_subnet_total > MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD;
        let is_dual_stack = active_v4 == 1 && active_v6 == 1;

        if is_live_high {
            peak_concurrent_subnets_24h = peak_concurrent_subnets_24h.max(active_subnet_total);
            last_concurrent_at = now_sec;
            last_concurrent_ips = active_ips.clone();
        } else if active_subnet_total > 0 {
            peak_concurrent_subnets_24h = peak_concurrent_subnets_24h.max(1);
        }

        let mut distinct_v4_24h: BTreeSet<&str> = BTreeSet::new();
        let mut distinct_v6_24h: BTreeSet<&str> = BTreeSet::new();
        for entry in entries.values() {
            if entry.is_ipv6 {
                distinct_v6_24h.insert(&entry.subnet);
            } else {
                distinct_v4_24h.insert(&entry.subnet);
            }
        }
        let distinct_ips_24h = entries.len();
        let distinct_subnets_24h = distinct_v4_24h.len() + distinct_v6_24h.len();
        let is_roaming = distinct_v4_24h.len() >= MEMBER_SHARING_ROAMING_SUBNET_THRESHOLD
            || distinct_v6_24h.len() >= MEMBER_SHARING_ROAMING_SUBNET_THRESHOLD
            || distinct_subnets_24h > MEMBER_SHARING_ROAMING_SUBNET_THRESHOLD;

        let (risk_level, risk_label) = if is_live_high {
            (
                "high".to_string(),
                format!("疑似共用 · {active_subnet_total} 网段并发"),
            )
        } else if peak_concurrent_subnets_24h >= MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD {
            (
                "recent_shared".to_string(),
                format!("24h 曾并发 · 峰值 {peak_concurrent_subnets_24h} 网段"),
            )
        } else if is_dual_stack {
            ("dual_stack".to_string(), "双栈在线 · 1v4+1v6".to_string())
        } else if is_roaming {
            (
                "roaming".to_string(),
                format!("多网段切换 · 24h {distinct_subnets_24h} 网段"),
            )
        } else if !active_ips.is_empty() {
            ("normal".to_string(), format!("单点在线 · {} IP", active_ips.len()))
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
                user,
                risk_level,
                risk_label,
                active_ips,
                active_subnets,
                active_v4_subnets: active_v4,
                active_v6_subnets: active_v6,
                distinct_ips_24h,
                distinct_subnets_24h,
                peak_concurrent_subnets_24h,
                last_concurrent_at,
                last_concurrent_ips,
                recent_ips,
            },
        );
    }

    out
}

/// 汇总整机成员防共用告警概览（供总览页与全节点巡检表共用，零重复计算）。
pub fn summarize_node_sharing(
    assessments: &BTreeMap<String, MemberSharingAssessment>,
) -> NodeSharingSummary {
    let mut summary = NodeSharingSummary::default();
    for item in assessments.values() {
        if !item.active_ips.is_empty() {
            summary.online_members += 1;
        }
        match item.risk_level.as_str() {
            "high" => {
                summary.high_risk_members += 1;
                summary.flagged_users.push(item.user.clone());
            }
            "recent_shared" => {
                summary.recent_shared_members += 1;
                summary.flagged_users.push(item.user.clone());
            }
            "roaming" | "dual_stack" => {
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
    use serde_json::json;

    #[test]
    fn pruning_idless_connections_preserves_distinct_ports() {
        let mut tracker = AuditTracker::default();
        let conns = (0..=AUDIT_RECENT_LIMIT).map(|index| AuditConnRow {
            host: "example.com".into(),
            port: (index + 1) as u16,
            ..Default::default()
        }).collect::<Vec<_>>();
        tracker.merge_recent("demo", &conns, 1000);
        let retained = tracker.merge_recent("demo", &[], 1100);
        assert_eq!(retained.len(), AUDIT_RECENT_LIMIT);
        assert!(retained.iter().all(|row| row.ended));
    }

    #[test]
    fn sharing_assessment_distinguishes_concurrent_dual_stack_and_roaming() {
        let now = 1_765_900_000u64;
        let users = vec!["Alice".into(), "Bob".into(), "Carol".into(), "Dave".into()];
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
                source_ip: "::ffff:198.51.100.22".into(),
                ..Default::default()
            },
            AuditConnRow {
                id: "3".into(),
                user: "Bob".into(),
                source_ip: "192.0.2.30".into(),
                ..Default::default()
            },
            AuditConnRow {
                id: "4".into(),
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
                }
            }
        });
        let assessed = assess_all_members_sharing(&users, &conns, None, Some(&ledger), now);
        assert_eq!(assessed["Alice"].risk_level, "high");
        assert_eq!(assessed["Alice"].active_v4_subnets, 2);
        assert_eq!(assessed["Bob"].risk_level, "dual_stack");
        assert_eq!(assessed["Carol"].risk_level, "roaming");
        assert_eq!(assessed["Dave"].risk_level, "recent_shared");
        let summary = summarize_node_sharing(&assessed);
        assert_eq!(summary.online_members, 2);
        assert_eq!(summary.high_risk_members, 1);
        assert_eq!(summary.recent_shared_members, 1);
        assert_eq!(summary.roaming_members, 2);
        assert_eq!(summary.flagged_users, vec!["Alice", "Dave"]);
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
            Some(("2001:db8:abcd:12::99".into(), "2001:db8:abcd:12::/64".into(), true))
        );
    }
}
