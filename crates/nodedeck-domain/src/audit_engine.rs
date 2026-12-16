//! 零分配抖动的连接审计引擎：增量速率计算、60 秒有界连接留存、国内绕流与定位风险检测

use crate::constants::{AUDIT_MIN_SAMPLE_MS, AUDIT_RECENT_LIMIT, AUDIT_RECENT_TTL_MS, SUSPICIOUS_LOCATION_DOMAINS};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
