//! 脱敏手机探针契约与状态判定。
//!
//! 该模块只描述可公开到手机只读页面的摘要。它不包含地址、凭据、成员明细、
//! 原始日志或命令执行能力。仅供桌面端使用，外推格式由核心层显式投影。

use crate::model::Tri;
use serde::{Deserialize, Serialize};

pub const MOBILE_PROBE_SCHEMA_VERSION: u16 = 1;
pub const MOBILE_PROBE_STALE_AFTER_MS: u64 = 5 * 60 * 1_000;
pub const MOBILE_PROBE_MAX_SNAPSHOT_BYTES: usize = 32 * 1024;
pub const MOBILE_PROBE_FUTURE_SKEW_MS: u64 = 5 * 60 * 1_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum MobileProbeSource {
    EntryA,
    EntryB,
    Exit,
}

impl MobileProbeSource {
    pub const ALL: [Self; 3] = [Self::EntryA, Self::EntryB, Self::Exit];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::EntryA => "entry_a",
            Self::EntryB => "entry_b",
            Self::Exit => "exit",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum MobileProbeRole {
    Internet,
    DownloadBot,
    HomeExit,
}

impl MobileProbeRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Internet => "internet",
            Self::DownloadBot => "downloadBot",
            Self::HomeExit => "homeExit",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub enum MobileProbeState {
    Ok,
    Degraded,
    Stale,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub enum MobileProbeCheckState {
    Ok,
    Failed,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub enum MobileProbeEgressState {
    Match,
    Mismatch,
    #[default]
    Unverified,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub enum MobileProbeBotProcessState {
    Running,
    Stopped,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MobileProbeCheck {
    pub state: MobileProbeCheckState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MobileProbeHost {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rx_mbps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tx_mbps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tcp_retrans_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MobileProbePath {
    pub tcp443: MobileProbeCheck,
    pub proxy204: MobileProbeCheck,
    pub egress: MobileProbeEgressState,
    pub ipv4: MobileProbeCheck,
    pub ipv6: MobileProbeCheck,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MobileProbeCarrier {
    pub success: u32,
    pub tested: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_success_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtt_avg_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p95_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jitter_ms: Option<f64>,
}

impl MobileProbeCarrier {
    pub fn success_pct(&self) -> Option<f64> {
        (self.tested > 0).then(|| f64::from(self.success) * 100.0 / f64::from(self.tested))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MobileProbeDns {
    pub dot: MobileProbeCheckState,
    pub doh: MobileProbeCheckState,
    pub failover: MobileProbeCheckState,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MobileProbeBot {
    pub process: MobileProbeBotProcessState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_poll_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_poll_ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart_count: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MobileProbeOutlet {
    pub state: MobileProbeState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_verified_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv4_only: Option<bool>,
    pub dns: MobileProbeDns,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MobileProbeSnapshot {
    pub schema_version: u16,
    pub source: MobileProbeSource,
    pub role: MobileProbeRole,
    pub observed_at_ms: u64,
    pub health: MobileProbeState,
    pub host: MobileProbeHost,
    pub path: MobileProbePath,
    pub carriers: Tri<MobileProbeCarrier>,
    pub dns: MobileProbeDns,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot: Option<MobileProbeBot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outlet: Option<MobileProbeOutlet>,
}

impl MobileProbeSnapshot {
    pub fn effective_health(&self, now_ms: u64) -> MobileProbeState {
        if self.is_stale(now_ms) {
            MobileProbeState::Stale
        } else {
            self.health
        }
    }

    pub fn is_stale(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.observed_at_ms) > MOBILE_PROBE_STALE_AFTER_MS
    }

    pub fn validate(&self, now_ms: u64) -> Result<(), String> {
        if self.schema_version != MOBILE_PROBE_SCHEMA_VERSION {
            return Err(format!(
                "unsupported schema version: {}",
                self.schema_version
            ));
        }
        if self.observed_at_ms == 0 {
            return Err("observed_at_ms is required".into());
        }
        if self.observed_at_ms > now_ms.saturating_add(MOBILE_PROBE_FUTURE_SKEW_MS) {
            return Err("observed_at_ms is too far in the future".into());
        }
        let role_ok = matches!(
            (self.source, self.role),
            (MobileProbeSource::EntryA, MobileProbeRole::Internet)
                | (MobileProbeSource::EntryB, MobileProbeRole::DownloadBot)
                | (MobileProbeSource::Exit, MobileProbeRole::HomeExit)
        );
        if !role_ok {
            return Err("source and role do not match".into());
        }
        if self.bot.is_some() && self.source != MobileProbeSource::EntryB
            || self.outlet.is_some() && self.source != MobileProbeSource::Exit
        {
            return Err("summary does not belong to this source".into());
        }
        if self
            .host
            .measured_at_ms
            .is_some_and(|t| t > self.observed_at_ms)
            || self.bot.as_ref().is_some_and(|bot| {
                bot.restart_count.is_some_and(|n| n > 1_000_000)
                    || bot.last_poll_at_ms.is_some_and(|t| t > self.observed_at_ms)
            })
            || self
                .outlet
                .as_ref()
                .and_then(|o| o.last_verified_at_ms)
                .is_some_and(|t| t > self.observed_at_ms)
        {
            return Err("invalid service evidence".into());
        }
        for (name, carrier) in [
            ("ct", &self.carriers.ct),
            ("cu", &self.carriers.cu),
            ("cm", &self.carriers.cm),
        ] {
            if carrier.success > carrier.tested {
                return Err(format!("{name} success exceeds tested"));
            }
            if carrier.tested > 100_000 {
                return Err(format!("{name} tested exceeds limit"));
            }
            let last = carrier.last_at_ms.unwrap_or(self.observed_at_ms);
            if last > self.observed_at_ms || carrier.last_success_at_ms.is_some_and(|t| t > last) {
                return Err("invalid carrier evidence".into());
            }
            for value in [carrier.rtt_avg_ms, carrier.p95_ms, carrier.jitter_ms]
                .into_iter()
                .flatten()
            {
                if !value.is_finite() || !(0.0..=120_000.0).contains(&value) {
                    return Err(format!("{name} latency is out of range"));
                }
            }
        }
        for value in [
            self.host.cpu_pct,
            self.host.memory_pct,
            self.host.disk_pct,
            self.host.tcp_retrans_pct,
        ]
        .into_iter()
        .flatten()
        {
            if !value.is_finite() || !(0.0..=100.0).contains(&value) {
                return Err("host percentage is out of range".into());
            }
        }
        for value in [self.host.rx_mbps, self.host.tx_mbps].into_iter().flatten() {
            if !value.is_finite() || !(0.0..=100_000.0).contains(&value) {
                return Err("host throughput is out of range".into());
            }
        }
        for value in [
            self.path.tcp443.latency_ms,
            self.path.proxy204.latency_ms,
            self.path.ipv4.latency_ms,
            self.path.ipv6.latency_ms,
        ]
        .into_iter()
        .flatten()
        {
            if !value.is_finite() || !(0.0..=120_000.0).contains(&value) {
                return Err("path latency is out of range".into());
            }
        }
        Ok(())
    }

    pub fn serialized_len(&self) -> Result<usize, serde_json::Error> {
        serde_json::to_vec(self).map(|bytes| bytes.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> MobileProbeSnapshot {
        MobileProbeSnapshot {
            schema_version: MOBILE_PROBE_SCHEMA_VERSION,
            source: MobileProbeSource::EntryA,
            role: MobileProbeRole::Internet,
            observed_at_ms: 1_000,
            health: MobileProbeState::Ok,
            host: MobileProbeHost::default(),
            path: MobileProbePath::default(),
            carriers: Tri::default(),
            dns: MobileProbeDns::default(),
            bot: None,
            outlet: None,
        }
    }

    #[test]
    fn stale_is_derived_without_mutating_the_uploaded_state() {
        let snapshot = sample();
        assert_eq!(snapshot.effective_health(1_000), MobileProbeState::Ok);
        assert_eq!(
            snapshot.effective_health(1_000 + MOBILE_PROBE_STALE_AFTER_MS + 1),
            MobileProbeState::Stale
        );
        assert_eq!(snapshot.health, MobileProbeState::Ok);
    }

    #[test]
    fn validation_rejects_role_spoofing_and_bad_counts() {
        let mut snapshot = sample();
        snapshot.role = MobileProbeRole::DownloadBot;
        assert!(snapshot.validate(1_000).is_err());
        let mut snapshot = sample();
        snapshot.carriers.ct.success = 2;
        snapshot.carriers.ct.tested = 1;
        assert!(snapshot.validate(1_000).is_err());
    }
}
