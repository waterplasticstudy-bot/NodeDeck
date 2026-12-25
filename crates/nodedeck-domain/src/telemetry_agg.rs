//! 纯 Rust 遥测缝合、时间桶聚合、LTTB 保形抽稀、三网探针统计、评分与内核计数引擎（零 I/O 唯一真源）

use crate::constants::{
    PROBE_DEFAULT_BASELINE_RTT_MS, PROBE_JITTER_MIN_WINDOW_MS, PROBE_JITTER_MAX_WINDOW_MS, PROBE_LOSS_ALARM_PCT, PROBE_LOSS_BREAK_PCT,
    PROBE_LOSS_ON_LINE_PCT, PROBE_RETRANS_DANGER_PCT, PROBE_RETRANS_WARN_PCT,
    PROBE_SUMMARY_MAX_AGE_MS, TELEMETRY_SLOT_MS,
    PROBE_SCORE_GRADE_A, PROBE_SCORE_GRADE_B, TELEMETRY_MAX_RATE_DELTA_SEC,
    TELEMETRY_PLOT_MAX_POINTS, TELEMETRY_PLOT_MIN_POINTS, TELEMETRY_REMOTE_FUTURE_MS, TELEMETRY_LOCAL_STITCH_GAP_MS,
};
use crate::model::{Carrier, ProbePolicy, ProbeProto, ProbeTarget, Tri};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// 严格 5 档时间窗标识（前后端统一字面量）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
pub enum WindowId {
    #[serde(rename = "15m")]
    #[default]
    M15,
    #[serde(rename = "1h")]
    H1,
    #[serde(rename = "6h")]
    H6,
    #[serde(rename = "1d")]
    D1,
    #[serde(rename = "7d")]
    D7,
}

impl WindowId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::M15 => "15m",
            Self::H1 => "1h",
            Self::H6 => "6h",
            Self::D1 => "1d",
            Self::D7 => "7d",
        }
    }

    pub fn window_ms(self) -> u64 {
        match self {
            Self::M15 => 900_000,
            Self::H1 => 3_600_000,
            Self::H6 => 21_600_000,
            Self::D1 => 86_400_000,
            Self::D7 => 604_800_000,
        }
    }

    pub fn bucket_ms(self) -> u64 {
        match self {
            Self::M15 => 30_000,
            Self::H1 => 60_000,
            Self::H6 => 300_000,
            Self::D1 => 900_000,
            Self::D7 => 3_600_000,
        }
    }

    pub fn bucket_count(self) -> usize {
        (self.window_ms() / self.bucket_ms()) as usize
    }

    pub fn fetch_hours(self) -> u32 {
        match self {
            Self::M15 | Self::H1 => 1,
            Self::H6 => 6,
            Self::D1 => 24,
            Self::D7 => 168,
        }
    }
}

/// 确定性 UTC 对齐时间桶网格规范
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BucketSpec {
    pub window: WindowId,
    pub as_of_ms: u64,
    pub start_ms: u64,
    pub end_ms: u64,
    pub window_ms: u64,
    pub bucket_ms: u64,
    pub bucket_count: usize,
}

/// 根据窗口与明确查询时刻 `as_of_ms` 生成固定 UTC 对齐网格。
pub fn bucket_spec(window: WindowId, as_of_ms: u64) -> BucketSpec {
    let bucket_ms = window.bucket_ms();
    let window_ms = window.window_ms();
    let bucket_count = window.bucket_count();
    let end_ms = ((as_of_ms / bucket_ms) + 1).saturating_mul(bucket_ms);
    let start_ms = end_ms.saturating_sub(window_ms);
    BucketSpec {
        window,
        as_of_ms,
        start_ms,
        end_ms,
        window_ms,
        bucket_ms,
        bucket_count,
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DataSource {
    Local,
    Remote,
    Merged,
    Demo,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum MetricId {
    Cpu,
    Mem,
    Disk,
    Rx,
    Tx,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum GapReason {
    Unknown,
    DaemonOffline,
    Reboot,
    CollectionFailed,
    ClockJump,
    Retention,
    BudgetPaused,
    DiskGuard,
    CorruptRecord,
    DnsError,
    Unsupported,
    NotInstalled,
    ReadFailed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GapEvidence {
    Confirmed,
    Inferred,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GapSpan {
    pub from: u64,
    pub to: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<GapReason>,
    pub tracks: Vec<String>,
    pub evidence: GapEvidence,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceSpan {
    pub from: u64,
    pub to: u64,
    pub tracks: Vec<String>,
    pub source: DataSource,
    pub resolution_ms: u64,
    pub coarse: bool,
    pub epoch: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum QueryMode {
    CacheOnly,
    Sync,
    Reproject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TelemetryQuery {
    pub node_id: String,
    pub window: WindowId,
    pub plot_width_px: u16,
    pub mode: QueryMode,
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StorageStreamRange {
    pub stream: String,
    pub oldest_ms: Option<u64>,
    pub newest_ms: Option<u64>,
    pub effective_coverage_ms: u64,
    pub evicted_before_ms: Option<u64>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StorageBudget {
    pub used_bytes: u64,
    pub reserved_bytes: u64,
    pub limit_bytes: u64,
    pub metering: String,
    pub reset_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StorageProblem {
    pub code: String,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StorageV3 {
    pub requested_days: u32,
    pub used_bytes: u64,
    pub max_bytes: u64,
    pub ledger_bytes: u64,
    pub metrics_bytes: u64,
    pub probe_bytes: u64,
    pub reserved_bytes: u64,
    pub other_bytes: u64,
    pub allocated_bytes: u64,
    pub disk_free_bytes: u64,
    pub disk_used_pct: Option<f64>,
    pub guard: String,
    pub ranges: Vec<StorageStreamRange>,
    pub budget: StorageBudget,
    pub problems: Vec<StorageProblem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameMeta {
    pub schema_version: u32,
    pub node_id: String,
    pub request_id: String,
    pub frame_id: String,
    pub binding_id: String,
    pub window: WindowId,
    pub as_of_ms: u64,
    pub start_ms: u64,
    pub end_ms: u64,
    pub window_ms: u64,
    pub bucket_ms: u64,
    pub source: DataSource,
    pub sources: Vec<SourceSpan>,
    pub gaps: Vec<GapSpan>,
    pub stale: bool,
    pub partial: bool,
    pub coverage_pct: Option<f64>,
    pub last_sync_at_ms: Option<u64>,
    pub clock_uncertainty_ms: Option<u64>,
    pub warnings: Vec<String>,
    pub storage: Option<StorageV3>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryPoint {
    pub t: u64,
    pub v: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v_max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_at_ms: Option<u64>,
    pub n: u32,
    pub covered_ms: u64,
    pub coarse: bool,
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySeries {
    pub id: MetricId,
    pub label: String,
    pub color_var: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub points: Vec<TelemetryPoint>,
    pub draw_indices: Vec<usize>,
    pub peak_indices: Vec<usize>,
    pub unit: String,
    pub current: Option<f64>,
    pub mean: Option<f64>,
    pub p95: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_down: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_up: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p95_down: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p95_up: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryFrame {
    #[serde(flatten)]
    pub meta: FrameMeta,
    pub series: Vec<TelemetrySeries>,
    pub summary: TelemetrySummary,
}

/// 聚合器输入：单条系统指标事实帧（支持本机 5/10/30s、远端 v2 分钟、远端 v3 热/冷分层、Demo）
#[derive(Debug, Clone)]
pub struct MetricFrame {
    pub t_ms: u64,
    pub width_ms: u64,
    pub covered_ms: u64,
    pub source: DataSource,
    pub epoch: String,
    pub seq: u64,
    pub iface: Option<String>,
    pub coarse: bool,
    pub cpu: Option<f64>,
    pub cpu_min: Option<f64>,
    pub cpu_max: Option<f64>,
    pub cpu_peak_at_ms: Option<u64>,
    pub mem: Option<f64>,
    pub mem_min: Option<f64>,
    pub mem_max: Option<f64>,
    pub mem_peak_at_ms: Option<u64>,
    pub disk: Option<f64>,
    pub rx_bps: Option<f64>,
    pub rx_min_bps: Option<f64>,
    pub rx_max_bps: Option<f64>,
    pub rx_peak_at_ms: Option<u64>,
    pub tx_bps: Option<f64>,
    pub tx_min_bps: Option<f64>,
    pub tx_max_bps: Option<f64>,
    pub tx_peak_at_ms: Option<u64>,
}

impl MetricFrame {
    /// 从既有瞬时点快速构造标准帧（兼容本机 5/10/30s 缓存与远端 v2 样本）
    #[allow(clippy::too_many_arguments)]
    pub fn from_point(
        t_ms: u64,
        width_ms: u64,
        source: DataSource,
        coarse: bool,
        cpu: Option<f64>,
        mem: Option<f64>,
        disk: Option<f64>,
        rx_bps: Option<f64>,
        tx_bps: Option<f64>,
    ) -> Self {
        Self {
            t_ms,
            width_ms: width_ms.max(1_000),
            covered_ms: width_ms.max(1_000),
            source,
            epoch: "e0".to_string(),
            seq: t_ms,
            iface: None,
            coarse,
            cpu,
            cpu_min: cpu,
            cpu_max: cpu,
            cpu_peak_at_ms: cpu.map(|_| t_ms),
            mem,
            mem_min: mem,
            mem_max: mem,
            mem_peak_at_ms: mem.map(|_| t_ms),
            disk,
            rx_bps,
            rx_min_bps: rx_bps,
            rx_max_bps: rx_bps,
            rx_peak_at_ms: rx_bps.map(|_| t_ms),
            tx_bps,
            tx_min_bps: tx_bps,
            tx_max_bps: tx_bps,
            tx_peak_at_ms: tx_bps.map(|_| t_ms),
        }
    }
}

/// 计数器回绕安全差分输入与上下文
#[derive(Debug, Clone, Copy)]
pub struct CounterReading {
    pub value: u64,
    pub timestamp_ms: u64,
    pub boot_id: u64,
    pub epoch: u64,
    pub ifindex: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct CounterContext {
    /// 已知计数器位宽（32 或 64）；未知传 None 则任何回退均视为 reset。
    pub bit_width: Option<u8>,
    /// 单调物理上界（每秒最大合理增量，用于证明仅发生一次回绕而非多次回绕/复位）。
    pub max_rate_per_sec: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterDelta {
    Valid { delta: u128, dt_ms: u64, wrapped: bool },
    Reset,
    InvalidInterval,
}

/// 精确计数器差分：支持已证实单次回绕、拒绝乱序/跨 boot/跨 ifindex/>120s 断档。
pub fn counter_delta(
    prev: CounterReading,
    curr: CounterReading,
    ctx: CounterContext,
) -> CounterDelta {
    if prev.boot_id != curr.boot_id || prev.epoch != curr.epoch || prev.ifindex != curr.ifindex {
        return CounterDelta::Reset;
    }
    if curr.timestamp_ms <= prev.timestamp_ms {
        return CounterDelta::InvalidInterval;
    }
    let dt_ms = curr.timestamp_ms - prev.timestamp_ms;
    let max_dt_ms = (TELEMETRY_MAX_RATE_DELTA_SEC * 1000.0) as u64;
    if dt_ms == 0 || dt_ms > max_dt_ms {
        return CounterDelta::InvalidInterval;
    }
    if let Some(d) = curr.value.checked_sub(prev.value) {
        return CounterDelta::Valid {
            delta: u128::from(d),
            dt_ms,
            wrapped: false,
        };
    }
    // 处理已知位宽且有物理速率上界证明的严格单次回绕
    let (Some(bits), Some(max_rate)) = (ctx.bit_width, ctx.max_rate_per_sec) else {
        return CounterDelta::Reset;
    };
    let modulus: u128 = match bits {
        32 => 1u128 << 32,
        64 => 1u128 << 64,
        _ => return CounterDelta::Reset,
    };
    let p = u128::from(prev.value);
    let c = u128::from(curr.value);
    if p >= modulus || c >= modulus {
        return CounterDelta::Reset;
    }
    let candidate = (modulus - p) + c;
    let physical_bound = (u128::from(max_rate).saturating_mul(u128::from(dt_ms)) / 1000).max(1);
    if candidate <= physical_bound && (modulus - p) <= physical_bound {
        CounterDelta::Valid {
            delta: candidate,
            dt_ms,
            wrapped: true,
        }
    } else {
        CounterDelta::Reset
    }
}

/// 按最近秩定义计算 `ceil(0.95 * n)` 分位数（输入不要求有序，非空返回精确样本值）。
pub fn nearest_rank_p95(values: &[f64]) -> Option<f64> {
    let mut finite: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    let n = finite.len();
    if n == 0 {
        return None;
    }
    finite.sort_by(|a, b| a.total_cmp(b));
    let rank_1based = ((0.95 * n as f64).ceil() as usize).clamp(1, n);
    Some(finite[rank_1based - 1])
}

/// 计算单图水平像素预算点数上限：`clamp(floor(plotW / 2), 48, 240)`（极窄迷你图按 `plotW/2` 降级）。
pub fn max_render_points(plot_width_px: u16) -> usize {
    let w = plot_width_px as usize;
    if w < 96 {
        (w / 2).max(2)
    } else {
        (w / 2).clamp(TELEMETRY_PLOT_MIN_POINTS, TELEMETRY_PLOT_MAX_POINTS)
    }
}

/// 缺口感知的分段 LTTB 绘图索引选择器（保证不跨缺口连线、每段首尾保留、相等面积取最早点）。
pub fn select_render_indices(
    points: &[TelemetryPoint],
    gaps: &[GapSpan],
    plot_width_px: u16,
) -> Vec<usize> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    let budget = max_render_points(plot_width_px);
    if n <= budget {
        return (0..n).collect();
    }

    // 切分被 gap 隔开的连续段
    let mut segments: Vec<(usize, usize)> = Vec::new();
    let mut seg_start = 0usize;
    for i in 1..n {
        let prev_t = points[i - 1].t;
        let curr_t = points[i].t;
        let broken = gaps.iter().any(|g| g.from >= prev_t && g.to <= curr_t && g.to > g.from)
            || gaps.iter().any(|g| g.from < curr_t && g.to > prev_t && (g.to - g.from) > 0 && g.from > prev_t);
        if broken {
            segments.push((seg_start, i));
            seg_start = i;
        }
    }
    segments.push((seg_start, n));

    let seg_count = segments.len();
    let mut out = Vec::with_capacity(budget.min(n));
    let mut remaining_budget = budget;
    let mut remaining_points = n;

    for (seg_idx, &(start, end)) in segments.iter().enumerate() {
        let len = end - start;
        let segments_left = seg_count - seg_idx - 1;
        let min_reserve_for_rest = segments_left.saturating_mul(2);
        let max_for_this = remaining_budget.saturating_sub(min_reserve_for_rest).max(1);
        let share = if remaining_points > 0 {
            ((len as f64 / remaining_points as f64) * remaining_budget as f64).round() as usize
        } else {
            len
        };
        let alloc = share.clamp(len.min(2), len).min(max_for_this);
        let picked = lttb_segment(points, start, end, alloc);
        remaining_budget = remaining_budget.saturating_sub(picked.len());
        remaining_points = remaining_points.saturating_sub(len);
        out.extend(picked);
    }

    out.sort_unstable();
    out.dedup();
    out
}

fn lttb_segment(points: &[TelemetryPoint], start: usize, end: usize, threshold: usize) -> Vec<usize> {
    let len = end - start;
    if len == 0 {
        return Vec::new();
    }
    if len <= threshold || threshold <= 2 {
        if threshold == 1 {
            return vec![start];
        }
        if threshold == 2 && len > 2 {
            return vec![start, end - 1];
        }
        return (start..end).collect();
    }

    let t0 = points[start].t as f64;
    let mut out = Vec::with_capacity(threshold);
    out.push(start);
    let bucket_size = (len - 2) as f64 / (threshold - 2) as f64;
    let mut a = start;

    for i in 0..(threshold - 2) {
        let avg_start = start + ((i + 1) as f64 * bucket_size).floor() as usize + 1;
        let avg_end = (start + ((i + 2) as f64 * bucket_size).floor() as usize + 1).min(end);
        let (avg_t, avg_v) = if avg_start < avg_end {
            let count = (avg_end - avg_start) as f64;
            let mut st = 0.0;
            let mut sv = 0.0;
            for p in &points[avg_start..avg_end] {
                st += p.t as f64 - t0;
                sv += p.v;
            }
            (st / count, sv / count)
        } else {
            let last = &points[end - 1];
            (last.t as f64 - t0, last.v)
        };

        let range_start = start + (i as f64 * bucket_size).floor() as usize + 1;
        let range_end = (start + ((i + 1) as f64 * bucket_size).floor() as usize + 1).min(end - 1);
        let ax = points[a].t as f64 - t0;
        let ay = points[a].v;

        let mut max_area = -1.0f64;
        let mut max_idx = range_start;
        for (idx, pt) in points.iter().enumerate().take(range_end).skip(range_start) {
            let px = pt.t as f64 - t0;
            let py = pt.v;
            let area = ((ax - avg_t) * (py - ay) - (ax - px) * (avg_v - ay)).abs();
            // 严格 `>` 实现平局取最早点
            if area > max_area {
                max_area = area;
                max_idx = idx;
            }
        }
        out.push(max_idx);
        a = max_idx;
    }
    out.push(end - 1);
    out
}

#[derive(Default)]
struct ColumnAccum {
    weighted_sum: f64,
    weight_ms: u64,
    min_v: f64,
    max_v: f64,
    peak_at_ms: Option<u64>,
    n: u32,
    coarse_only: bool,
    has_fine: bool,
    best_priority: u8,
}

impl ColumnAccum {
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        v: f64,
        v_min: f64,
        v_max: f64,
        peak_at: u64,
        weight_ms: u64,
        coarse: bool,
        priority: u8,
    ) {
        if !v.is_finite() {
            return;
        }
        let w = weight_ms.max(1);
        // 若桶内此前仅有低优先粗源而新来高优先细源，重置为细源避免双计
        if self.n > 0 && priority > self.best_priority && self.coarse_only && !coarse {
            *self = Self::default();
        } else if self.n > 0 && priority < self.best_priority && self.has_fine && coarse {
            // 细源已覆盖时，粗源仅补充真实峰值不破坏细源均值
            if v_max > self.max_v {
                self.max_v = v_max;
                self.peak_at_ms = Some(peak_at);
            }
            if v_min < self.min_v {
                self.min_v = v_min;
            }
            return;
        }
        if self.n == 0 {
            self.min_v = v_min;
            self.max_v = v_max;
            self.peak_at_ms = Some(peak_at);
            self.coarse_only = coarse;
            self.has_fine = !coarse;
            self.best_priority = priority;
        } else {
            if v_min < self.min_v {
                self.min_v = v_min;
            }
            if v_max > self.max_v {
                self.max_v = v_max;
                self.peak_at_ms = Some(peak_at);
            }
            if !coarse {
                self.coarse_only = false;
                self.has_fine = true;
            }
            self.best_priority = self.best_priority.max(priority);
        }
        self.weighted_sum += v * w as f64;
        self.weight_ms = self.weight_ms.saturating_add(w);
        self.n = self.n.saturating_add(1);
    }

    fn finish(&self, bucket_t: u64, bucket_ms: u64, partial: bool) -> Option<TelemetryPoint> {
        if self.n == 0 || self.weight_ms == 0 {
            return None;
        }
        let mean = self.weighted_sum / self.weight_ms as f64;
        let round1 = (mean * 100.0).round() / 100.0;
        Some(TelemetryPoint {
            t: bucket_t,
            v: round1,
            v_max: Some((self.max_v * 100.0).round() / 100.0),
            v_min: Some((self.min_v * 100.0).round() / 100.0),
            peak_at_ms: self.peak_at_ms,
            n: self.n,
            covered_ms: self.weight_ms.min(bucket_ms),
            coarse: self.coarse_only,
            partial,
        })
    }
}

fn source_priority(source: DataSource, coarse: bool) -> u8 {
    match (source, coarse) {
        (DataSource::Remote, false) => 4,
        (DataSource::Demo, false) => 4,
        (DataSource::Local, false) => 3,
        (DataSource::Merged, false) => 3,
        (DataSource::Remote, true) => 2,
        _ => 1,
    }
}

/// The 15m view chooses one source for each UTC slot. Local samples only
/// replace a remote slot when two consecutive samples share its interface.
fn stitched_slots(input: &[MetricFrame], spec: &BucketSpec) -> Vec<MetricFrame> {
    if spec.window != WindowId::M15 {
        return input.to_vec();
    }
    let remote_iface = input.iter().rev().find_map(|f| {
        (f.source == DataSource::Remote)
            .then_some(f.iface.as_ref())
            .flatten()
    });
    let mut slots: BTreeMap<u64, (Vec<MetricFrame>, Vec<MetricFrame>)> = BTreeMap::new();
    for frame in input.iter().filter(|f| f.t_ms <= spec.as_of_ms.saturating_add(TELEMETRY_REMOTE_FUTURE_MS)) {
        if frame.source == DataSource::Local {
            slots.entry(frame.t_ms / spec.bucket_ms).or_default().0.push(frame.clone());
            continue;
        }
        // Legacy one-minute intervals are split before choosing whole 30s slots.
        let end = frame.t_ms.saturating_add(frame.width_ms).min(spec.end_ms);
        let mut start = frame.t_ms.max(spec.start_ms);
        while start < end {
            let slot = start / spec.bucket_ms;
            let next = (slot + 1).saturating_mul(spec.bucket_ms).min(end);
            let mut part = frame.clone();
            part.t_ms = start;
            part.width_ms = next - start;
            part.covered_ms = frame.covered_ms.saturating_mul(part.width_ms) / frame.width_ms.max(1);
            slots.entry(slot).or_default().1.push(part);
            start = next;
        }
    }
    let mut result = Vec::new();
    for (_, (mut local, remote)) in slots {
        local.sort_by_key(|f| f.t_ms);
        local.dedup_by_key(|f| f.t_ms);
        let expected_iface = remote
            .iter()
            .find_map(|f| f.iface.as_ref())
            .or(remote_iface);
        let continuous = local.len() >= 2
            && (remote.is_empty() || expected_iface.is_some())
            && local.windows(2).all(|p| {
                p[1].t_ms - p[0].t_ms <= TELEMETRY_LOCAL_STITCH_GAP_MS
                    && p[0].epoch == p[1].epoch
                    && p[0].iface == p[1].iface
            })
            && local[0].iface.as_ref().is_some_and(|iface| {
                !iface.is_empty() && expected_iface.is_none_or(|expected| expected == iface)
            });
        if continuous {
            let disagrees = |value: fn(&MetricFrame) -> Option<f64>| {
                let mean = |frames: &[MetricFrame]| {
                    let (sum, count) = frames.iter().filter_map(value)
                        .fold((0.0, 0), |(sum, count), v| (sum + v, count + 1));
                    (count > 0).then(|| sum / f64::from(count))
                };
                matches!((mean(&local), mean(&remote)), (Some(l), Some(r)) if (l - r).abs() > r.abs() * 0.6)
            };
            if disagrees(|f| f.rx_bps) || disagrees(|f| f.tx_bps) {
                for frame in &mut local {
                    frame.source = DataSource::Merged;
                }
            }
            result.extend(local);
        } else {
            result.extend(remote);
        }
    }
    result
}

/// 将任意来源的系统指标帧缝合、分桶、生成缺口与 LTTB 绘图索引。
#[allow(clippy::too_many_arguments)]
pub fn aggregate_telemetry(
    input: &[MetricFrame],
    spec: &BucketSpec,
    node_id: &str,
    binding_id: &str,
    request_id: &str,
    frame_id: &str,
    plot_width_px: u16,
    confirmed_gaps: &[GapSpan],
    last_sync_at_ms: Option<u64>,
    clock_uncertainty_ms: Option<u64>,
    stale: bool,
    warnings: Vec<String>,
    storage: Option<StorageV3>,
) -> TelemetryFrame {
    let input = stitched_slots(input, spec);
    let bcount = spec.bucket_count;
    let mut cpu_b: Vec<ColumnAccum> = (0..bcount).map(|_| ColumnAccum::default()).collect();
    let mut mem_b: Vec<ColumnAccum> = (0..bcount).map(|_| ColumnAccum::default()).collect();
    let mut disk_b: Vec<ColumnAccum> = (0..bcount).map(|_| ColumnAccum::default()).collect();
    let mut rx_b: Vec<ColumnAccum> = (0..bcount).map(|_| ColumnAccum::default()).collect();
    let mut tx_b: Vec<ColumnAccum> = (0..bcount).map(|_| ColumnAccum::default()).collect();

    // 按 (source, epoch, seq, t_ms) 稳定去重
    let mut sorted: Vec<&MetricFrame> = input
        .iter()
        .filter(|f| f.t_ms + f.width_ms > spec.start_ms && f.t_ms < spec.end_ms && f.t_ms <= spec.as_of_ms)
        .collect();
    sorted.sort_by(|a, b| a.t_ms.cmp(&b.t_ms).then_with(|| a.seq.cmp(&b.seq)));

    let mut has_local = false;
    let mut has_remote = false;
    let mut has_demo = false;
    let mut source_spans: Vec<SourceSpan> = Vec::new();
    let mut dedup_seen: HashMap<(u8, String, u64, u64), ()> = HashMap::new();

    for frame in sorted {
        let src_tag = match frame.source {
            DataSource::Local => 1u8,
            DataSource::Remote => 2u8,
            DataSource::Merged => 3u8,
            DataSource::Demo => 4u8,
        };
        // 对同来源近重复（1s 桶内）只采一次，防止多次拉取重复加权
        let dedup_key = (src_tag, frame.epoch.clone(), frame.seq, frame.t_ms / spec.bucket_ms);
        if dedup_seen.insert(dedup_key, ()).is_some() {
            continue;
        }
        match frame.source {
            DataSource::Local => has_local = true,
            DataSource::Remote => has_remote = true,
            DataSource::Merged => {
                has_local = true;
                has_remote = true;
            }
            DataSource::Demo => has_demo = true,
        }

        let prio = source_priority(frame.source, frame.coarse);
        // 归入对应的固定 UTC 桶：单桶内样本保留完整 covered_ms 权重，跨多桶的粗区间按交集时长分摊
        let frame_start = frame.t_ms;
        let frame_end = frame.t_ms.saturating_add(frame.width_ms.max(1));
        let first_idx = frame_start.saturating_sub(spec.start_ms) / spec.bucket_ms;
        let last_idx = if frame.width_ms <= spec.bucket_ms {
            first_idx
        } else {
            frame_end
                .saturating_sub(1)
                .min(spec.as_of_ms)
                .saturating_sub(spec.start_ms)
                / spec.bucket_ms
        };

        for idx in (first_idx as usize)..=(last_idx as usize).min(bcount.saturating_sub(1)) {
            let b_start = spec.start_ms + idx as u64 * spec.bucket_ms;
            let b_end = b_start + spec.bucket_ms;
            let weight = if first_idx == last_idx {
                frame.covered_ms.min(spec.bucket_ms).max(1)
            } else {
                let ov_start = frame_start.max(b_start);
                let ov_end = frame_end.min(b_end);
                if ov_end > ov_start {
                    ov_end - ov_start
                } else {
                    continue;
                }
            };
            if let Some(v) = frame.cpu {
                cpu_b[idx].add(
                    v,
                    frame.cpu_min.unwrap_or(v),
                    frame.cpu_max.unwrap_or(v),
                    frame.cpu_peak_at_ms.unwrap_or(frame.t_ms),
                    weight,
                    frame.coarse,
                    prio,
                );
            }
            if let Some(v) = frame.mem {
                mem_b[idx].add(
                    v,
                    frame.mem_min.unwrap_or(v),
                    frame.mem_max.unwrap_or(v),
                    frame.mem_peak_at_ms.unwrap_or(frame.t_ms),
                    weight,
                    frame.coarse,
                    prio,
                );
            }
            if let Some(v) = frame.disk {
                disk_b[idx].add(v, v, v, frame.t_ms, weight, frame.coarse, prio);
            }
            if let Some(v) = frame.rx_bps {
                rx_b[idx].add(
                    v,
                    frame.rx_min_bps.unwrap_or(v),
                    frame.rx_max_bps.unwrap_or(v),
                    frame.rx_peak_at_ms.unwrap_or(frame.t_ms),
                    weight,
                    frame.coarse,
                    prio,
                );
            }
            if let Some(v) = frame.tx_bps {
                tx_b[idx].add(
                    v,
                    frame.tx_min_bps.unwrap_or(v),
                    frame.tx_max_bps.unwrap_or(v),
                    frame.tx_peak_at_ms.unwrap_or(frame.t_ms),
                    weight,
                    frame.coarse,
                    prio,
                );
            }
        }

        // 记录 source span 摘要（合并连续同源区间）
        if let Some(last) = source_spans.last_mut() {
            if last.source == frame.source
                && last.coarse == frame.coarse
                && last.epoch == frame.epoch
                && frame.t_ms <= last.to.saturating_add(spec.bucket_ms * 2)
            {
                last.to = last.to.max(frame_end);
                continue;
            }
        }
        source_spans.push(SourceSpan {
            from: frame_start.max(spec.start_ms),
            to: frame_end.min(spec.end_ms),
            tracks: vec![
                "cpu".into(),
                "mem".into(),
                "disk".into(),
                "rx".into(),
                "tx".into(),
            ],
            source: frame.source,
            resolution_ms: frame.width_ms,
            coarse: frame.coarse,
            epoch: frame.epoch.clone(),
        });
    }

    // 推断未被任何有效系统样本覆盖的真实空缺区间（不含未到期的尾部末桶）
    let mut gaps: Vec<GapSpan> = confirmed_gaps
        .iter()
        .filter(|g| g.to > spec.start_ms && g.from < spec.end_ms)
        .map(|g| GapSpan {
            from: g.from.max(spec.start_ms),
            to: g.to.min(spec.as_of_ms.min(spec.end_ms)),
            reason: g.reason,
            tracks: g.tracks.clone(),
            evidence: g.evidence,
        })
        .filter(|g| g.to > g.from)
        .collect();

    let mut missing_run_start: Option<usize> = None;
    let mut covered_buckets = 0usize;
    let mut eligible_buckets = 0usize;

    // 检查各桶是否有数据（优先 CPU/MEM/RX 任意非空）
    let mut bucket_has_any = vec![false; bcount];
    for idx in 0..bcount {
        let b_start = spec.start_ms + idx as u64 * spec.bucket_ms;
        let b_end = b_start + spec.bucket_ms;
        let is_future_partial = b_end > spec.as_of_ms;
        let has_any = cpu_b[idx].n > 0
            || mem_b[idx].n > 0
            || rx_b[idx].n > 0
            || tx_b[idx].n > 0;
        bucket_has_any[idx] = has_any;
        if !is_future_partial {
            eligible_buckets += 1;
            if has_any {
                covered_buckets += 1;
            }
        }
    }

    // 仅在首末有效观测之间或完整空窗上推断缺失段（单桶粗采样 60s 落进 30s 网格时若相邻都有点，不误判为断档）
    let first_present = bucket_has_any.iter().position(|&b| b);
    let last_present = bucket_has_any.iter().rposition(|&b| b);
    let coarse_only_window = !has_local && has_remote && spec.bucket_ms < 60_000;
    let min_gap_buckets = if coarse_only_window { 3 } else { 2 };

    if let (Some(first_i), Some(last_i)) = (first_present, last_present) {
        for (idx, &has_any) in bucket_has_any.iter().enumerate().take(last_i + 1).skip(first_i) {
            if !has_any {
                if missing_run_start.is_none() {
                    missing_run_start = Some(idx);
                }
            } else if let Some(rs) = missing_run_start.take() {
                if idx - rs >= min_gap_buckets {
                    let from = spec.start_ms + rs as u64 * spec.bucket_ms;
                    let to = spec.start_ms + idx as u64 * spec.bucket_ms;
                    if !gaps.iter().any(|g| g.from <= from && g.to >= to) {
                        gaps.push(GapSpan {
                            from,
                            to,
                            reason: Some(GapReason::Unknown),
                            tracks: vec![
                                "cpu".into(),
                                "mem".into(),
                                "disk".into(),
                                "rx".into(),
                                "tx".into(),
                            ],
                            evidence: GapEvidence::Inferred,
                        });
                    }
                }
            }
        }
    }
    gaps.sort_by_key(|g| g.from);

    let build_series = |id: MetricId,
                        label: &str,
                        color_var: &str,
                        role: &str,
                        unit: &str,
                        accums: &[ColumnAccum]|
     -> TelemetrySeries {
        let mut points = Vec::new();
        for (idx, acc) in accums.iter().enumerate() {
            let b_start = spec.start_ms + idx as u64 * spec.bucket_ms;
            let partial = b_start + spec.bucket_ms > spec.as_of_ms;
            if let Some(pt) = acc.finish(b_start, spec.bucket_ms, partial) {
                points.push(pt);
            }
        }
        let vals: Vec<f64> = points.iter().map(|p| p.v).collect();
        let current = points.last().map(|p| p.v);
        let mean = if !vals.is_empty() {
            let s: f64 = vals.iter().sum();
            Some(((s / vals.len() as f64) * 100.0).round() / 100.0)
        } else {
            None
        };
        let p95 = nearest_rank_p95(&vals);
        let draw_indices = select_render_indices(&points, &gaps, plot_width_px);
        let peak_indices: Vec<usize> = draw_indices
            .iter()
            .copied()
            .filter(|&i| {
                points
                    .get(i)
                    .and_then(|p| p.v_max.map(|mx| mx > p.v * 1.15))
                    .unwrap_or(false)
            })
            .collect();
        TelemetrySeries {
            id,
            label: label.to_string(),
            color_var: color_var.to_string(),
            role: Some(role.to_string()),
            points,
            draw_indices,
            peak_indices,
            unit: unit.to_string(),
            current,
            mean,
            p95,
        }
    };

    let s_cpu = build_series(MetricId::Cpu, "CPU", "--accent", "primary", "pct", &cpu_b);
    let s_mem = build_series(MetricId::Mem, "内存", "--series-2", "secondary", "pct", &mem_b);
    let s_disk = build_series(MetricId::Disk, "磁盘", "--muted", "secondary", "pct", &disk_b);
    let s_rx = build_series(MetricId::Rx, "下行", "--chart-net-down", "primary", "Bps", &rx_b);
    let s_tx = build_series(MetricId::Tx, "上行", "--chart-net-up", "primary", "Bps", &tx_b);

    let summary = TelemetrySummary {
        avg_down: s_rx.mean,
        avg_up: s_tx.mean,
        p95_down: s_rx.p95,
        p95_up: s_tx.p95,
    };

    let overall_source = if has_demo {
        DataSource::Demo
    } else if has_local && has_remote {
        DataSource::Merged
    } else if has_remote {
        DataSource::Remote
    } else {
        DataSource::Local
    };

    let coverage_pct = if eligible_buckets > 0 {
        Some(((covered_buckets as f64 * 100.0 / eligible_buckets as f64).min(100.0) * 10.0).round() / 10.0)
    } else {
        None
    };

    let meta = FrameMeta {
        schema_version: 3,
        node_id: node_id.to_string(),
        request_id: request_id.to_string(),
        frame_id: frame_id.to_string(),
        binding_id: binding_id.to_string(),
        window: spec.window,
        as_of_ms: spec.as_of_ms,
        start_ms: spec.start_ms,
        end_ms: spec.end_ms,
        window_ms: spec.window_ms,
        bucket_ms: spec.bucket_ms,
        source: overall_source,
        sources: source_spans,
        gaps,
        stale,
        partial: spec.as_of_ms < spec.end_ms,
        coverage_pct,
        last_sync_at_ms,
        clock_uncertainty_ms,
        warnings,
        storage,
    };

    TelemetryFrame {
        meta,
        series: vec![s_cpu, s_mem, s_disk, s_rx, s_tx],
        summary,
    }
}

// ============================================================================
// 三网主动探测 + Linux 内核重传/丢包聚合、评分与试测对比
// ============================================================================

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProbeState {
    Ok,
    Partial,
    Timeout,
    Refused,
    Unreachable,
    DnsError,
    Denied,
    Unsupported,
    BudgetPaused,
    Skipped,
    Disabled,
    Warming,
    Stale,
    ParseError,
    LocalError,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttemptOutcome {
    Ok,
    /// `time<1ms` 等低分辨率成功：计成功与 recv，不伪造 0ms RTT
    OkSubMs,
    Timeout,
    Refused,
    Unreachable,
    DnsError,
    Denied,
    Unsupported,
    BudgetPaused,
    Skipped,
    ParseError,
    LocalError,
    Cancelled,
}

/// 单次三网主动探测试次事实输入
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeAttempt {
    pub carrier: Carrier,
    pub t_ms: u64,
    pub seq: u64,
    pub carrier_seq: Option<u64>,
    pub session_epoch: Option<String>,
    pub outcome: AttemptOutcome,
    pub rtt_us: Option<u64>,
    pub target_version: String,
    pub endpoint_epoch: String,
    pub effective_proto: ProbeProto,
    pub family: String,
    pub interval_ms: u64,
    pub precision_ms: Option<f64>,
    pub is_trial: bool,
}

/// 单段 Linux 内核 SNMP TCP 重传 + `/proc/net/dev` 网卡丢弃有效区间
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KernelInterval {
    pub t_ms: u64,
    pub width_ms: u64,
    pub covered_ms: u64,
    pub out_segs: Option<u64>,
    pub retrans_segs: Option<u64>,
    pub rx_packets: Option<u64>,
    pub rx_drops: Option<u64>,
    pub tx_packets: Option<u64>,
    pub tx_drops: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CarrierSample {
    pub rtt_avg: Option<f64>,
    pub rtt_min: Option<f64>,
    pub rtt_p95: Option<f64>,
    pub rtt_max: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub loss_pct: Option<f64>,
    pub sent: u32,
    pub recv: u32,
    pub timed: u32,
    pub lost: u32,
    pub attempted: u32,
    pub refused: u32,
    pub unreachable: u32,
    pub unknown_attempts: u32,
    pub pair_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_source: Option<String>,
    pub connect_fail_pct: Option<f64>,
    pub state: ProbeState,
    pub target_version: String,
    pub endpoint_epoch: String,
    pub effective_proto: ProbeProto,
    pub family: String,
    pub interval_ms: u64,
    pub last_at_ms: Option<u64>,
    pub last_success_at_ms: Option<u64>,
    pub loss_peak_pct: Option<f64>,
    pub loss_events: u32,
    pub delta_prev_ms: Option<f64>,
    pub precision_ms: Option<f64>,
    pub low_n: bool,
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelRatio {
    pub num: String,
    pub den: String,
    pub pct: Option<f64>,
    pub peak_pct: Option<f64>,
    pub peak_at_ms: Option<u64>,
    pub count: u32,
    pub covered_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KernelBucket {
    pub tcp: Option<KernelRatio>,
    pub rx: Option<KernelRatio>,
    pub tx: Option<KernelRatio>,
    pub nic: Option<KernelRatio>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeBucketPart {
    pub carrier: Carrier,
    pub from: u64,
    pub to: u64,
    pub sample: CarrierSample,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeBucket {
    pub t: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ct: Option<CarrierSample>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cu: Option<CarrierSample>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cm: Option<CarrierSample>,
    pub tcp_retrans_pct: Option<f64>,
    pub nic_drop_pct: Option<f64>,
    pub rx_drop_pct: Option<f64>,
    pub tx_drop_pct: Option<f64>,
    pub tcp_retrans_peak_pct: Option<f64>,
    pub nic_drop_peak_pct: Option<f64>,
    pub kernel: KernelBucket,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<ProbeBucketPart>>,
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeEvent {
    pub from: u64,
    pub to: u64,
    pub track: String,
    pub kind: String,
    pub pct: Option<f64>,
    pub num: String,
    pub den: String,
    pub count: u32,
    pub severity: String,
    pub break_line: bool,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CarrierSummary {
    pub sample: Option<CarrierSample>,
    pub score: Option<u8>,
    pub grade: Option<String>,
    pub provisional: bool,
    pub reason: Option<String>,
    pub coverage_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeThresholds {
    pub loss_on_line: f64,
    pub loss_alarm: f64,
    pub loss_break: f64,
    pub retrans_warn: f64,
    pub retrans_danger: f64,
}

impl Default for ProbeThresholds {
    fn default() -> Self {
        Self {
            loss_on_line: PROBE_LOSS_ON_LINE_PCT,
            loss_alarm: PROBE_LOSS_ALARM_PCT,
            loss_break: PROBE_LOSS_BREAK_PCT,
            retrans_warn: PROBE_RETRANS_WARN_PCT,
            retrans_danger: PROBE_RETRANS_DANGER_PCT,
        }
    }
}

/// A bounded, equally spaced visual summary. Empty slots retain a timestamp.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeHeatSlot {
    pub t: u64,
    pub rtt_ms: Option<f64>,
    pub loss_pct: Option<f64>,
    pub sent: u32,
    pub recv: u32,
}

/// Protocol-isolated data keeps ICMP and TCP RTT and loss from being mixed.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeProtocolFrame {
    #[serde(default)]
    pub gaps: Vec<GapSpan>,
    pub buckets: Vec<ProbeBucket>,
    pub events: Vec<ProbeEvent>,
    pub carriers: Tri<CarrierSummary>,
    pub draw_indices: Tri<Vec<usize>>,
    pub heat_slots: Tri<Vec<ProbeHeatSlot>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeFrame {
    #[serde(flatten)]
    pub meta: FrameMeta,
    pub buckets: Vec<ProbeBucket>,
    #[serde(default)]
    pub protocols: BTreeMap<String, ProbeProtocolFrame>,
    #[serde(default)]
    pub heat_slots: Tri<Vec<ProbeHeatSlot>>,
    pub events: Vec<ProbeEvent>,
    pub scores: Tri<Option<u8>>,
    pub carriers: Tri<CarrierSummary>,
    pub draw_indices: Tri<Vec<usize>>,
    pub tcp_p95_pct: Option<f64>,
    pub tcp_current_pct: Option<f64>,
    pub thresholds: ProbeThresholds,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// 唯一评分公式（严格遵循对齐契约：142ms / 抖动 4.1ms / 丢包 1.2% / 基准 80ms → 81 分 · B 级）。
pub fn compute_probe_score(
    rtt_avg: f64,
    jitter_ms: f64,
    loss_pct: f64,
    baseline_ms: u16,
) -> (u8, String) {
    let b = f64::from(baseline_ms.clamp(20, 500));
    let loss_pen = (loss_pct.max(0.0) * 9.0).min(55.0);
    let jitter_pen = ((jitter_ms - 5.0).max(0.0) / 2.0).min(20.0);
    let rtt_pen = ((rtt_avg - b).max(0.0) / 8.0).min(25.0);
    let raw = (100.0 - loss_pen - jitter_pen - rtt_pen).clamp(0.0, 100.0);
    let score = raw.round() as u8;
    let grade = if score >= PROBE_SCORE_GRADE_A {
        "A"
    } else if score >= PROBE_SCORE_GRADE_B {
        "B"
    } else {
        "C"
    };
    (score, grade.to_string())
}

// Count absent rounds on the probe schedule, independent of display buckets.
// A 30 s wake-up delay on a 60 s legacy schedule is still a single round.
fn missed_probe_rounds(previous: &ProbeAttempt, current: &ProbeAttempt) -> u64 {
    let step = previous.interval_ms.max(current.interval_ms).max(1_000);
    let elapsed = current.t_ms.saturating_sub(previous.t_ms);
    let skipped = match (previous.carrier_seq, current.carrier_seq) {
        (Some(a), Some(b)) if previous.session_epoch == current.session_epoch => {
            b.saturating_sub(a).saturating_sub(1)
        }
        _ => 0,
    };
    if elapsed <= step {
        return 0;
    }
    // Only count missing sequence numbers that can fit in the measured time span.
    let elapsed_rounds = elapsed.saturating_add(step / 2).saturating_sub(1) / step;
    skipped.min(elapsed / step).max(elapsed_rounds.saturating_sub(1))
}

fn jitter_pair_source(previous: &ProbeAttempt, current: &ProbeAttempt) -> Option<&'static str> {
    if previous.outcome != AttemptOutcome::Ok
        || current.outcome != AttemptOutcome::Ok
        || previous.rtt_us.is_none()
        || current.rtt_us.is_none()
        || previous.carrier != current.carrier
        || previous.target_version != current.target_version
        || previous.endpoint_epoch != current.endpoint_epoch
        || previous.session_epoch != current.session_epoch
        || previous.effective_proto != current.effective_proto
        || previous.family != current.family
        || current.t_ms <= previous.t_ms
        || missed_probe_rounds(previous, current) > 0
    {
        return None;
    }
    match (previous.carrier_seq, current.carrier_seq) {
        (Some(before), Some(after)) => (previous.session_epoch.is_some()
            && previous.session_epoch == current.session_epoch
            && after == before.saturating_add(1))
        .then_some("carrier_seq"),
        (None, None) => {
            let max_gap = current
                .interval_ms
                .saturating_mul(2)
                .clamp(PROBE_JITTER_MIN_WINDOW_MS, PROBE_JITTER_MAX_WINDOW_MS);
            (current.t_ms - previous.t_ms <= max_gap).then_some("time_fallback")
        }
        _ => None,
    }
}

/// 将同运营商的一组试次归约为 `CarrierSample`（严格保留分子/分母、有效相邻抖动对、精确实测 P95）。
pub fn summarize_attempts(
    attempts: &[&ProbeAttempt],
    prev_ok_for_jitter: Option<&ProbeAttempt>,
) -> Option<CarrierSample> {
    if attempts.is_empty() {
        return None;
    }
    let last = attempts[attempts.len() - 1];
    let mut rtts: Vec<f64> = Vec::new();
    let mut sent = 0u32;
    let mut recv = 0u32;
    let mut timed = 0u32;
    let mut lost = 0u32;
    let mut attempted = 0u32;
    let mut refused = 0u32;
    let mut unreachable = 0u32;
    let mut unknown_attempts = 0u32;
    let mut last_at_ms: Option<u64> = None;
    let mut last_success_at_ms: Option<u64> = None;
    let mut jitter_sum = 0.0f64;
    let mut pair_count = 0u32;
    let mut flags: Vec<String> = Vec::new();

    let mut prev_seq_rtt = prev_ok_for_jitter;
    let mut pair_source = None;

    // 5 分钟原生统计小窗追踪丢包峰
    let mut subwin: BTreeMap<u64, (u32, u32)> = BTreeMap::new();
    let mut last_non_ok_state: Option<ProbeState> = None;

    for a in attempts {
        last_at_ms = Some(last_at_ms.map_or(a.t_ms, |m| m.max(a.t_ms)));
        let sw_key = a.t_ms / 300_000;
        match a.outcome {
            AttemptOutcome::Ok => {
                attempted += 1;
                sent += 1;
                recv += 1;
                last_success_at_ms = Some(last_success_at_ms.map_or(a.t_ms, |m| m.max(a.t_ms)));
                subwin.entry(sw_key).or_insert((0, 0)).0 += 1;
                if let Some(us) = a.rtt_us {
                    let ms = us as f64 / 1000.0;
                    timed += 1;
                    rtts.push(ms);
                    if let Some(previous) = prev_seq_rtt {
                        if let Some(source) = jitter_pair_source(previous, a) {
                            let p_ms = previous.rtt_us.unwrap_or(0) as f64 / 1000.0;
                            jitter_sum += (ms - p_ms).abs();
                            pair_count += 1;
                            pair_source = Some(source.to_string());
                        }
                    }
                    prev_seq_rtt = Some(a);
                } else {
                    prev_seq_rtt = None;
                }
            }
            AttemptOutcome::OkSubMs => {
                attempted += 1;
                sent += 1;
                recv += 1;
                last_success_at_ms = Some(last_success_at_ms.map_or(a.t_ms, |m| m.max(a.t_ms)));
                subwin.entry(sw_key).or_insert((0, 0)).0 += 1;
                if !flags.iter().any(|f| f == "censoredSubMs") {
                    flags.push("censoredSubMs".into());
                }
                prev_seq_rtt = None;
            }
            AttemptOutcome::Timeout => {
                attempted += 1;
                sent += 1;
                lost += 1;
                let entry = subwin.entry(sw_key).or_insert((0, 0));
                entry.0 += 1;
                entry.1 += 1;
                last_non_ok_state = Some(ProbeState::Timeout);
                prev_seq_rtt = None;
            }
            AttemptOutcome::Refused => {
                attempted += 1;
                refused += 1;
                last_non_ok_state = Some(ProbeState::Refused);
                prev_seq_rtt = None;
            }
            AttemptOutcome::Unreachable => {
                attempted += 1;
                unreachable += 1;
                last_non_ok_state = Some(ProbeState::Unreachable);
                prev_seq_rtt = None;
            }
            AttemptOutcome::DnsError => {
                last_non_ok_state = Some(ProbeState::DnsError);
                prev_seq_rtt = None;
            }
            AttemptOutcome::Denied => {
                last_non_ok_state = Some(ProbeState::Denied);
                prev_seq_rtt = None;
            }
            AttemptOutcome::Unsupported => {
                last_non_ok_state = Some(ProbeState::Unsupported);
                prev_seq_rtt = None;
            }
            AttemptOutcome::BudgetPaused => {
                last_non_ok_state = Some(ProbeState::BudgetPaused);
                prev_seq_rtt = None;
            }
            AttemptOutcome::Skipped => {
                last_non_ok_state = Some(ProbeState::Skipped);
                prev_seq_rtt = None;
            }
            AttemptOutcome::ParseError => {
                unknown_attempts += 1;
                last_non_ok_state = Some(ProbeState::ParseError);
                prev_seq_rtt = None;
            }
            AttemptOutcome::LocalError => {
                last_non_ok_state = Some(ProbeState::LocalError);
                prev_seq_rtt = None;
            }
            AttemptOutcome::Cancelled => {
                last_non_ok_state = Some(ProbeState::Cancelled);
                prev_seq_rtt = None;
            }
        }
    }

    let rtt_avg = if !rtts.is_empty() {
        Some(round2(rtts.iter().sum::<f64>() / rtts.len() as f64))
    } else {
        None
    };
    let rtt_min = rtts.iter().copied().reduce(f64::min).map(round2);
    let rtt_max = rtts.iter().copied().reduce(f64::max).map(round2);
    let rtt_p95 = nearest_rank_p95(&rtts).map(round2);
    let jitter_ms = if pair_count > 0 {
        Some(round2(jitter_sum / f64::from(pair_count)))
    } else {
        None
    };
    let loss_pct = if sent > 0 {
        Some(round2(f64::from(lost) * 100.0 / f64::from(sent)))
    } else {
        None
    };
    let conn_den = sent + refused + unreachable;
    let connect_fail_pct = if conn_den > 0 {
        Some(round2(
            f64::from(lost + refused + unreachable) * 100.0 / f64::from(conn_den),
        ))
    } else {
        None
    };

    let mut loss_peak_pct: Option<f64> = None;
    let mut loss_events = 0u32;
    for &(sw_sent, sw_lost) in subwin.values() {
        if sw_sent > 0 && sw_lost > 0 {
            loss_events += 1;
            let pct = round2(f64::from(sw_lost) * 100.0 / f64::from(sw_sent));
            loss_peak_pct = Some(loss_peak_pct.map_or(pct, |cur| cur.max(pct)));
        }
    }

    let state = if recv > 0 && lost == 0 && refused == 0 && unreachable == 0 {
        ProbeState::Ok
    } else if recv > 0 {
        ProbeState::Partial
    } else if sent > 0 && lost == sent {
        ProbeState::Timeout
    } else {
        last_non_ok_state.unwrap_or(ProbeState::Warming)
    };

    let low_n = sent < 20;
    if low_n {
        flags.push("lowN".into());
    }

    Some(CarrierSample {
        rtt_avg,
        rtt_min,
        rtt_p95,
        rtt_max,
        jitter_ms,
        loss_pct,
        sent,
        recv,
        timed,
        lost,
        attempted,
        refused,
        unreachable,
        unknown_attempts,
        pair_count,
        pair_source,
        connect_fail_pct,
        state,
        target_version: last.target_version.clone(),
        endpoint_epoch: last.endpoint_epoch.clone(),
        effective_proto: last.effective_proto,
        family: last.family.clone(),
        interval_ms: last.interval_ms,
        last_at_ms,
        last_success_at_ms,
        loss_peak_pct,
        loss_events,
        delta_prev_ms: None,
        precision_ms: last.precision_ms,
        low_n,
        flags,
    })
}

/// 汇总单运营商窗口质量评分与健康结论（只在 Rust 算一次）。
pub fn summarize_carrier(
    samples: &[&ProbeAttempt],
    baseline_ms: u16,
    expected_rounds: u32,
) -> CarrierSummary {
    let Some(summary) = summarize_attempts(samples, None) else {
        return CarrierSummary {
            sample: None,
            score: None,
            grade: None,
            provisional: false,
            reason: Some("noSamples".into()),
            coverage_pct: None,
        };
    };

    let coverage_pct = if expected_rounds > 0 {
        Some(round1(
            (f64::from(summary.sent) * 100.0 / f64::from(expected_rounds)).min(100.0),
        ))
    } else {
        None
    };

    // 满 3 次且全超时：明确返回 0 分 / C 级 / unreachable
    if summary.sent >= 3 && summary.recv == 0 && summary.lost == summary.sent {
        return CarrierSummary {
            sample: Some(summary),
            score: Some(0),
            grade: Some("C".into()),
            provisional: false,
            reason: Some("unreachable".into()),
            coverage_pct,
        };
    }

    if summary.sent >= 2
        && summary.timed >= 2
        && summary.pair_count >= 1
    {
        if let (Some(rtt), Some(jit), Some(loss)) =
            (summary.rtt_avg, summary.jitter_ms, summary.loss_pct)
        {
            let (score, grade) = compute_probe_score(rtt, jit, loss, baseline_ms);
            let provisional = summary.low_n;
            return CarrierSummary {
                sample: Some(summary),
                score: Some(score),
                grade: Some(grade),
                provisional,
                reason: if provisional {
                    Some("lowSample".into())
                } else {
                    None
                },
                coverage_pct,
            };
        }
    }

    let reason = match summary.state {
        ProbeState::Refused => "refused",
        ProbeState::DnsError => "dnsError",
        ProbeState::Denied => "denied",
        ProbeState::Unsupported => "unsupported",
        ProbeState::BudgetPaused => "budgetPaused",
        ProbeState::Disabled => "disabled",
        _ => "insufficientSamples",
    };

    CarrierSummary {
        sample: Some(summary),
        score: None,
        grade: None,
        provisional: false,
        reason: Some(reason.into()),
        coverage_pct,
    }
}

/// 聚合三网主动探测 + Linux 内核 TCP 重传 & NIC 丢弃为完整 `ProbeFrame`（含正交事件层）。
#[allow(clippy::too_many_arguments)]
pub fn aggregate_probes(
    attempts: &[ProbeAttempt],
    kernel: &[KernelInterval],
    spec: &BucketSpec,
    policy: &ProbePolicy,
    node_id: &str,
    binding_id: &str,
    request_id: &str,
    frame_id: &str,
    plot_width_px: u16,
    source: DataSource,
    confirmed_gaps: &[GapSpan],
    last_sync_at_ms: Option<u64>,
    stale: bool,
    warnings: Vec<String>,
    storage: Option<StorageV3>,
) -> ProbeFrame {
    let targets = crate::probe_policy::resolve_effective_targets(policy, node_id);
    let primary_protocols = targets.map_ref(|carrier, target| {
        target.as_ref().map(|t| t.proto).or_else(|| {
            // Historical data from a disabled slot may have no current policy.
            attempts.iter().filter(|a| !a.is_trial && a.carrier == carrier && a.t_ms <= spec.as_of_ms)
                .max_by_key(|a| (a.t_ms, a.seq)).map(|a| a.effective_proto)
        })
    });
    let aggregate = |rows: &[&ProbeAttempt]| {
        aggregate_single_protocol(rows, kernel, spec, policy.baseline_rtt_ms, node_id,
            binding_id, request_id, frame_id, plot_width_px, source, confirmed_gaps,
            last_sync_at_ms, stale, warnings.clone(), storage.clone())
    };
    let primary_rows: Vec<_> = attempts.iter()
        .filter(|a| *primary_protocols.get(a.carrier) == Some(a.effective_proto))
        .collect();
    let mut frame = aggregate(&primary_rows);
    if policy.dual_protocol {
        for (proto, name) in [(ProbeProto::Icmp, "icmp"), (ProbeProto::Tcping, "tcping")] {
            let rows: Vec<_> = attempts.iter().filter(|a| a.effective_proto == proto).collect();
            if rows.is_empty() {
                continue;
            }
            let layer = aggregate(&rows);
            frame.protocols.insert(name.into(), ProbeProtocolFrame {
                gaps: layer.meta.gaps,
                buckets: layer.buckets,
                events: layer.events,
                carriers: layer.carriers,
                draw_indices: layer.draw_indices,
                heat_slots: layer.heat_slots,
            });
        }
    }
    frame
}

#[allow(clippy::too_many_arguments)]
fn aggregate_single_protocol(
    attempts: &[&ProbeAttempt],
    kernel: &[KernelInterval],
    spec: &BucketSpec,
    baseline_ms: u16,
    node_id: &str,
    binding_id: &str,
    request_id: &str,
    frame_id: &str,
    plot_width_px: u16,
    source: DataSource,
    confirmed_gaps: &[GapSpan],
    last_sync_at_ms: Option<u64>,
    stale: bool,
    warnings: Vec<String>,
    storage: Option<StorageV3>,
) -> ProbeFrame {
    let bcount = spec.bucket_count;
    let thresholds = ProbeThresholds::default();
    let mut events: Vec<ProbeEvent> = Vec::new();

    // 过滤非试测的正式试次并按时间与序号排序
    let mut scheduled: Vec<&ProbeAttempt> = attempts
        .iter().copied()
        .filter(|a| !a.is_trial && a.t_ms >= spec.start_ms && a.t_ms < spec.end_ms && a.t_ms <= spec.as_of_ms)
        .collect();
    scheduled.sort_by(|a, b| a.t_ms.cmp(&b.t_ms).then_with(|| a.seq.cmp(&b.seq)));

    // Preserve the latest predecessor, including failures, so gaps never bridge errors.
    let mut pre_ok: Tri<Option<&ProbeAttempt>> = Tri::default();
    for a in attempts.iter().copied().filter(|a| !a.is_trial && a.t_ms < spec.start_ms) {
        let slot = pre_ok.get_mut(a.carrier);
        if slot.is_none_or(|cur| a.t_ms > cur.t_ms || (a.t_ms == cur.t_ms && a.seq > cur.seq)) {
            *slot = Some(a);
        }
    }
    for carrier in Carrier::ALL {
        if pre_ok.get(carrier).is_some_and(|a| a.outcome != AttemptOutcome::Ok || a.rtt_us.is_none()) {
            *pre_ok.get_mut(carrier) = None;
        }
    }

    let mut per_bucket: Vec<Tri<Vec<&ProbeAttempt>>> = (0..bcount).map(|_| Tri::default()).collect();
    let mut per_window: Tri<Vec<&ProbeAttempt>> = Tri::default();

    for a in &scheduled {
        let idx = ((a.t_ms - spec.start_ms) / spec.bucket_ms) as usize;
        if idx < bcount {
            per_bucket[idx].get_mut(a.carrier).push(*a);
        }
        per_window.get_mut(a.carrier).push(*a);
    }

    // 原生统计小窗（min(5min, bucket_ms)）保留每个有损子窗事件（永不被 LTTB 吞掉）
    let subwin_ms = spec.bucket_ms.clamp(30_000, 300_000);
    for carrier in Carrier::ALL {
        let mut sw_map: BTreeMap<u64, (u32, u32, String)> = BTreeMap::new();
        for a in per_window.get(carrier) {
            let key = (a.t_ms / subwin_ms) * subwin_ms;
            match a.outcome {
                AttemptOutcome::Ok | AttemptOutcome::OkSubMs => {
                    sw_map
                        .entry(key)
                        .or_insert_with(|| (0, 0, a.target_version.clone()))
                        .0 += 1;
                }
                AttemptOutcome::Timeout => {
                    let e = sw_map
                        .entry(key)
                        .or_insert_with(|| (0, 0, a.target_version.clone()));
                    e.0 += 1;
                    e.1 += 1;
                }
                _ => {}
            }
        }
        for (sw_t, (sw_sent, sw_lost, ver)) in sw_map {
            if sw_sent > 0 && sw_lost > 0 {
                let pct = round2(f64::from(sw_lost) * 100.0 / f64::from(sw_sent));
                let severity = if pct >= thresholds.loss_alarm {
                    "danger"
                } else {
                    "info"
                };
                events.push(ProbeEvent {
                    from: sw_t.max(spec.start_ms),
                    to: (sw_t + subwin_ms).min(spec.end_ms),
                    track: carrier.as_str().to_string(),
                    kind: "loss".into(),
                    pct: Some(pct),
                    num: sw_lost.to_string(),
                    den: sw_sent.to_string(),
                    count: sw_lost,
                    severity: severity.into(),
                    break_line: pct >= thresholds.loss_break,
                    version: ver,
                });
            }
        }
    }

    // 聚合内核 TCP 重传与 NIC 丢弃到每桶及独立异常事件
    let mut k_by_bucket: Vec<Vec<&KernelInterval>> = (0..bcount).map(|_| Vec::new()).collect();
    for ki in kernel {
        if ki.t_ms >= spec.start_ms && ki.t_ms < spec.end_ms && ki.t_ms <= spec.as_of_ms {
            let idx = ((ki.t_ms - spec.start_ms) / spec.bucket_ms) as usize;
            if idx < bcount {
                k_by_bucket[idx].push(ki);
            }
            // 原生区间异常事件（正交于桶均值与 LTTB）
            if let (Some(out_s), Some(ret_s)) = (ki.out_segs, ki.retrans_segs) {
                if out_s >= crate::constants::PROBE_RETRANS_MIN_OUT_SEGS && ret_s > 0 {
                    let pct = round2(ret_s as f64 * 100.0 / out_s as f64);
                    if pct > thresholds.retrans_warn {
                        let sev = if pct > thresholds.retrans_danger {
                            "danger"
                        } else {
                            "warn"
                        };
                        events.push(ProbeEvent {
                            from: ki.t_ms,
                            to: ki.t_ms + ki.width_ms,
                            track: "tcp".into(),
                            kind: "retrans".into(),
                            pct: Some(pct),
                            num: ret_s.to_string(),
                            den: out_s.to_string(),
                            count: 1,
                            severity: sev.into(),
                            break_line: false,
                            version: "kernel".into(),
                        });
                    }
                }
            }
            if let (Some(rx_p), Some(rx_d)) = (ki.rx_packets, ki.rx_drops) {
                let den = u128::from(rx_p) + u128::from(rx_d);
                if rx_d > 0 && den > 0 {
                    let pct = round2(rx_d as f64 * 100.0 / den as f64);
                    events.push(ProbeEvent {
                        from: ki.t_ms,
                        to: ki.t_ms + ki.width_ms,
                        track: "nic".into(),
                        kind: "rxDrop".into(),
                        pct: Some(pct),
                        num: rx_d.to_string(),
                        den: den.to_string(),
                        count: 1,
                        severity: if pct >= 1.0 { "danger" } else { "warn" }.into(),
                        break_line: false,
                        version: "kernel".into(),
                    });
                }
            }
            if let (Some(tx_p), Some(tx_d)) = (ki.tx_packets, ki.tx_drops) {
                let den = u128::from(tx_p) + u128::from(tx_d);
                if tx_d > 0 && den > 0 {
                    let pct = round2(tx_d as f64 * 100.0 / den as f64);
                    events.push(ProbeEvent {
                        from: ki.t_ms,
                        to: ki.t_ms + ki.width_ms,
                        track: "nic".into(),
                        kind: "txDrop".into(),
                        pct: Some(pct),
                        num: tx_d.to_string(),
                        den: den.to_string(),
                        count: 1,
                        severity: if pct >= 1.0 { "danger" } else { "warn" }.into(),
                        break_line: false,
                        version: "kernel".into(),
                    });
                }
            }
        }
    }

    // 逐桶构建 ProbeBucket，并计算同序列相邻桶 `deltaPrevMs`
    let mut prev_bucket_avg: Tri<Option<(f64, String, ProbeProto)>> = Tri::default();
    let mut prev_ok_for_bucket = pre_ok;

    let mut buckets = Vec::with_capacity(bcount);
    let mut tcp_bucket_vals: Vec<f64> = Vec::new();
    let mut tcp_current_pct: Option<f64> = None;

    for idx in 0..bcount {
        let b_t = spec.start_ms + idx as u64 * spec.bucket_ms;
        let partial = b_t + spec.bucket_ms > spec.as_of_ms;
        let mut parts: Vec<ProbeBucketPart> = Vec::new();
        let mut samples_tri: Tri<Option<CarrierSample>> = Tri::default();

        for carrier in Carrier::ALL {
            let list = per_bucket[idx].get(carrier);
            if list.is_empty() {
                continue;
            }
            // 若同桶跨 targetVersion，主槽取最新版本，旧版本保留在 parts
            let latest_ver = list[list.len() - 1].target_version.clone();
            let latest_start = list.iter().rposition(|a| a.target_version != latest_ver).map_or(0, |i| i + 1);
            let latest_items = &list[latest_start..];
            let mut part_start = 0;
            while part_start < latest_start {
                let version = &list[part_start].target_version;
                let part_end = list[part_start..latest_start].iter()
                    .position(|a| &a.target_version != version).map_or(latest_start, |i| part_start + i);
                let old_list = &list[part_start..part_end];
                if let Some(old_sample) = summarize_attempts(old_list, None) {
                    parts.push(ProbeBucketPart {
                        carrier,
                        from: old_list[0].t_ms,
                        to: old_list[old_list.len() - 1].t_ms,
                        sample: old_sample,
                    });
                }
                part_start = part_end;
            }
            // Earlier target changes in this bucket break continuity with the preceding bucket.
            let prev_ctx = if latest_start == 0 { *prev_ok_for_bucket.get(carrier) } else { None };
            if let Some(mut cs) = summarize_attempts(latest_items, prev_ctx) {
                if let Some(avg) = cs.rtt_avg {
                    if let Some((prev_avg, ref prev_ver, prev_proto)) = prev_bucket_avg.get(carrier) {
                        if *prev_ver == cs.target_version && *prev_proto == cs.effective_proto {
                            cs.delta_prev_ms = Some(round2(avg - prev_avg));
                        }
                    }
                    *prev_bucket_avg.get_mut(carrier) =
                        Some((avg, cs.target_version.clone(), cs.effective_proto));
                } else {
                    *prev_bucket_avg.get_mut(carrier) = None;
                }
                // Only the last attempt can carry continuity into the next bucket.
                *prev_ok_for_bucket.get_mut(carrier) = list.last().copied().filter(|a| {
                    a.outcome == AttemptOutcome::Ok && a.rtt_us.is_some()
                });
                *samples_tri.get_mut(carrier) = Some(cs);
            }
        }

        let kb = aggregate_kernel_bucket(&k_by_bucket[idx]);
        let tcp_pct = kb.tcp.as_ref().and_then(|r| r.pct);
        let tcp_peak = kb.tcp.as_ref().and_then(|r| r.peak_pct);
        let nic_pct = kb.nic.as_ref().and_then(|r| r.pct);
        let nic_peak = kb.nic.as_ref().and_then(|r| r.peak_pct);
        let rx_pct = kb.rx.as_ref().and_then(|r| r.pct);
        let tx_pct = kb.tx.as_ref().and_then(|r| r.pct);

        if let Some(v) = tcp_pct {
            tcp_bucket_vals.push(v);
            tcp_current_pct = Some(v);
        }

        buckets.push(ProbeBucket {
            t: b_t,
            ct: samples_tri.ct,
            cu: samples_tri.cu,
            cm: samples_tri.cm,
            tcp_retrans_pct: tcp_pct,
            nic_drop_pct: nic_pct,
            rx_drop_pct: rx_pct,
            tx_drop_pct: tx_pct,
            tcp_retrans_peak_pct: tcp_peak,
            nic_drop_peak_pct: nic_peak,
            kernel: kb,
            parts: if parts.is_empty() { None } else { Some(parts) },
            partial,
        });
    }

    // 窗口级运营商摘要与唯一评分
    let carriers = Tri {
        ct: summarize_carrier_window(&per_window.ct, spec, baseline_ms),
        cu: summarize_carrier_window(&per_window.cu, spec, baseline_ms),
        cm: summarize_carrier_window(&per_window.cm, spec, baseline_ms),
    };
    let scores = Tri {
        ct: carriers.ct.score,
        cu: carriers.cu.score,
        cm: carriers.cm.score,
    };

    // 按运营商计算 LTTB 绘图索引（原始 buckets 完整保留供 tooltip/键盘/事件使用）
    let draw_indices = Tri {
        ct: carrier_draw_indices(&buckets, Carrier::Ct, confirmed_gaps, plot_width_px),
        cu: carrier_draw_indices(&buckets, Carrier::Cu, confirmed_gaps, plot_width_px),
        cm: carrier_draw_indices(&buckets, Carrier::Cm, confirmed_gaps, plot_width_px),
    };

    let min_cov = [
        carriers.ct.coverage_pct,
        carriers.cu.coverage_pct,
        carriers.cm.coverage_pct,
    ]
    .into_iter()
    .flatten()
    .reduce(f64::min);

    let mut probe_gaps = confirmed_gaps.to_vec();
    for carrier in Carrier::ALL {
        for pair in per_window.get(carrier).windows(2) {
            let step = pair[0].interval_ms.max(pair[1].interval_ms).max(1_000);
            if pair[0].target_version == pair[1].target_version
                && missed_probe_rounds(pair[0], pair[1]) > 0
            {
                probe_gaps.push(GapSpan {
                    from: pair[0].t_ms.saturating_add(step), to: pair[1].t_ms,
                    reason: Some(GapReason::CollectionFailed), tracks: vec![carrier.as_str().into()],
                    evidence: GapEvidence::Inferred,
                });
            }
        }
    }
    let meta = FrameMeta {
        schema_version: 3,
        node_id: node_id.to_string(),
        request_id: request_id.to_string(),
        frame_id: frame_id.to_string(),
        binding_id: binding_id.to_string(),
        window: spec.window,
        as_of_ms: spec.as_of_ms,
        start_ms: spec.start_ms,
        end_ms: spec.end_ms,
        window_ms: spec.window_ms,
        bucket_ms: spec.bucket_ms,
        source,
        sources: Vec::new(),
        gaps: probe_gaps,
        stale,
        partial: spec.as_of_ms < spec.end_ms,
        coverage_pct: min_cov,
        last_sync_at_ms,
        clock_uncertainty_ms: None,
        warnings,
        storage,
    };

    let heat_slots = build_probe_heat_slots(&per_window, spec);
    ProbeFrame {
        meta,
        protocols: BTreeMap::new(),
        heat_slots,
        buckets,
        events,
        scores,
        carriers,
        draw_indices,
        tcp_p95_pct: nearest_rank_p95(&tcp_bucket_vals).map(round2),
        tcp_current_pct,
        thresholds,
    }
}

fn build_probe_heat_slots(attempts: &Tri<Vec<&ProbeAttempt>>, spec: &BucketSpec) -> Tri<Vec<ProbeHeatSlot>> {
    let slots = crate::constants::PROBE_HEAT_SLOT_COUNT;
    let width = spec.window_ms.div_ceil(slots as u64);
    attempts.map_ref(|_, rows| (0..slots).map(|index| {
        let from = spec.start_ms + index as u64 * width;
        let until = from.saturating_add(width).min(spec.end_ms);
        let items: Vec<&ProbeAttempt> = rows.iter().copied().filter(|a| a.t_ms >= from && a.t_ms < until).collect();
        let sample = summarize_attempts(&items, None);
        ProbeHeatSlot { t: from, rtt_ms: sample.as_ref().and_then(|s| s.rtt_avg),
            loss_pct: sample.as_ref().and_then(|s| s.loss_pct),
            sent: sample.as_ref().map_or(0, |s| s.sent), recv: sample.as_ref().map_or(0, |s| s.recv) }
    }).collect())
}

fn summarize_carrier_window(
    attempts: &[&ProbeAttempt],
    spec: &BucketSpec,
    baseline_ms: u16,
) -> CarrierSummary {
    if attempts.is_empty() {
        return summarize_carrier(&[], baseline_ms, 0);
    }
    // 整窗统计只选当前生效版本（最新 targetVersion），避免换目标后跨版本混算
    let active_ver = attempts[attempts.len() - 1].target_version.as_str();
    let active_attempts: Vec<&ProbeAttempt> = attempts
        .iter()
        .copied()
        .filter(|a| a.target_version == active_ver)
        .collect();
    // Account for each cadence segment and the two incomplete window edges.
    let first = active_attempts[0];
    let last = active_attempts[active_attempts.len() - 1];
    let before = first.t_ms.saturating_sub(spec.start_ms) / first.interval_ms.max(1_000);
    let after = spec.as_of_ms.saturating_sub(last.t_ms).saturating_sub(1) / last.interval_ms.max(1_000);
    let missed: u64 = active_attempts.windows(2).map(|pair| missed_probe_rounds(pair[0], pair[1])).sum();
    let expected = (active_attempts.len() as u64 + before + after + missed) as u32;
    summarize_carrier(&active_attempts, baseline_ms, expected)
}

fn carrier_draw_indices(
    buckets: &[ProbeBucket],
    carrier: Carrier,
    gaps: &[GapSpan],
    plot_width_px: u16,
) -> Vec<usize> {
    let mut mapped_indices = Vec::new();
    let mut pts = Vec::new();
    for (idx, b) in buckets.iter().enumerate() {
        let sample = match carrier {
            Carrier::Ct => b.ct.as_ref(),
            Carrier::Cu => b.cu.as_ref(),
            Carrier::Cm => b.cm.as_ref(),
        };
        if let Some(s) = sample {
            if let Some(v) = s.rtt_avg {
                mapped_indices.push(idx);
                pts.push(TelemetryPoint {
                    t: b.t,
                    v,
                    v_max: s.rtt_max,
                    v_min: s.rtt_min,
                    peak_at_ms: s.last_at_ms,
                    n: s.timed,
                    covered_ms: s.interval_ms,
                    coarse: false,
                    partial: b.partial,
                });
            }
        }
    }
    let selected = select_render_indices(&pts, gaps, plot_width_px);
    selected.into_iter().map(|i| mapped_indices[i]).collect()
}

fn aggregate_kernel_bucket(list: &[&KernelInterval]) -> KernelBucket {
    if list.is_empty() {
        return KernelBucket::default();
    }
    let mut tcp_num = 0u128;
    let mut tcp_den = 0u128;
    let mut tcp_cov = 0u64;
    let mut tcp_peak: Option<(f64, u64)> = None;
    let mut tcp_events = 0u32;
    let mut has_tcp = false;

    let mut rx_num = 0u128;
    let mut rx_den = 0u128;
    let mut rx_cov = 0u64;
    let mut rx_peak: Option<(f64, u64)> = None;
    let mut rx_events = 0u32;
    let mut has_rx = false;

    let mut tx_num = 0u128;
    let mut tx_den = 0u128;
    let mut tx_cov = 0u64;
    let mut tx_peak: Option<(f64, u64)> = None;
    let mut tx_events = 0u32;
    let mut has_tx = false;

    let mut nic_num = 0u128;
    let mut nic_den = 0u128;
    let mut nic_cov = 0u64;
    let mut nic_peak: Option<(f64, u64)> = None;
    let mut nic_events = 0u32;
    let mut has_nic = false;

    for ki in list {
        if let (Some(o), Some(r)) = (ki.out_segs.filter(|&o| o >= crate::constants::PROBE_RETRANS_MIN_OUT_SEGS), ki.retrans_segs) {
            has_tcp = true;
            tcp_num += u128::from(r);
            tcp_den += u128::from(o);
            tcp_cov = tcp_cov.saturating_add(ki.covered_ms);
            if r > 0 {
                tcp_events += 1;
            }
            let pct = round2(r as f64 * 100.0 / o as f64);
            if tcp_peak.is_none_or(|(cur, _)| pct > cur) {
                tcp_peak = Some((pct, ki.t_ms));
            }
        }
        if let (Some(p), Some(d)) = (ki.rx_packets, ki.rx_drops) {
            has_rx = true;
            let den = u128::from(p) + u128::from(d);
            rx_num += u128::from(d);
            rx_den += den;
            rx_cov = rx_cov.saturating_add(ki.covered_ms);
            if d > 0 {
                rx_events += 1;
            }
            if den > 0 {
                let pct = round2(d as f64 * 100.0 / den as f64);
                if rx_peak.is_none_or(|(cur, _)| pct > cur) {
                    rx_peak = Some((pct, ki.t_ms));
                }
            }
        }
        if let (Some(p), Some(d)) = (ki.tx_packets, ki.tx_drops) {
            has_tx = true;
            let den = u128::from(p) + u128::from(d);
            tx_num += u128::from(d);
            tx_den += den;
            tx_cov = tx_cov.saturating_add(ki.covered_ms);
            if d > 0 {
                tx_events += 1;
            }
            if den > 0 {
                let pct = round2(d as f64 * 100.0 / den as f64);
                if tx_peak.is_none_or(|(cur, _)| pct > cur) {
                    tx_peak = Some((pct, ki.t_ms));
                }
            }
        }
        if let (Some(rp), Some(rd), Some(tp), Some(td)) =
            (ki.rx_packets, ki.rx_drops, ki.tx_packets, ki.tx_drops)
        {
            has_nic = true;
            let n = u128::from(rd) + u128::from(td);
            let den = u128::from(rp) + u128::from(tp) + n;
            nic_num += n;
            nic_den += den;
            nic_cov = nic_cov.saturating_add(ki.covered_ms);
            if n > 0 {
                nic_events += 1;
            }
            if den > 0 {
                let pct = round2(n as f64 * 100.0 / den as f64);
                if nic_peak.is_none_or(|(cur, _)| pct > cur) {
                    nic_peak = Some((pct, ki.t_ms));
                }
            }
        }
    }

    let make_ratio = |present: bool, num: u128, den: u128, peak: Option<(f64, u64)>, count: u32, cov: u64| {
        if !present {
            return None;
        }
        let pct = if den > 0 {
            Some(round2(num as f64 * 100.0 / den as f64))
        } else {
            None
        };
        Some(KernelRatio {
            num: num.to_string(),
            den: den.to_string(),
            pct,
            peak_pct: peak.map(|p| p.0),
            peak_at_ms: peak.map(|p| p.1),
            count,
            covered_ms: cov,
        })
    };

    KernelBucket {
        tcp: make_ratio(has_tcp, tcp_num, tcp_den, tcp_peak, tcp_events, tcp_cov),
        rx: make_ratio(has_rx, rx_num, rx_den, rx_peak, rx_events, rx_cov),
        tx: make_ratio(has_tx, tx_num, tx_den, tx_peak, tx_events, tx_cov),
        nic: make_ratio(has_nic, nic_num, nic_den, nic_peak, nic_events, nic_cov),
    }
}

// ============================================================================
// 能力、Fleet、试测对比与批量部署公共 DTO（对齐前后端唯一契约）
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub code: String,
    pub error: String,
    pub retryable: bool,
    pub retry_after_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCaps {
    pub node_id: String,
    pub binding_id: String,
    pub installation_id: Option<String>,
    pub status: String,
    #[serde(default)]
    pub update_available: bool,
    pub agent_schema: Option<u32>,
    pub history_schema: Option<u32>,
    pub ledger_format: Option<u32>,
    pub transport: String,
    pub supervisor: String,
    pub methods: Vec<ProbeProto>,
    #[serde(default)]
    pub physical_interfaces: Vec<String>,
    pub features: Vec<String>,
    pub limitations: Vec<String>,
    pub last_heartbeat_at_ms: Option<u64>,
    pub effective_interval_ms: Tri<Option<u64>>,
    pub next_due_at_ms: Tri<Option<u64>>,
    pub desired_revision: String,
    pub applied_revision: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetSnapshot {
    pub estimated_monthly_bytes: u64,
    pub node_id: String,
    pub policy: ProbePolicy,
    pub effective: Tri<Option<ProbeTarget>>,
    pub applied: Option<Tri<Option<ProbeTarget>>>,
    pub caps: AgentCaps,
    pub sync_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveTargetsInput {
    pub node_id: String,
    pub expected_revision: String,
    pub client_request_id: String,
    pub scope: String,
    pub policy: ProbePolicy,
    pub apply_node_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveTargetRow {
    pub node_id: String,
    pub state: String,
    pub operation_id: String,
    pub applied_revision: Option<String>,
    pub next_due_at_ms: Tri<Option<u64>>,
    pub error: Option<Failure>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveTargetsResult {
    pub saved_revision: String,
    pub snapshot: TargetSnapshot,
    pub rows: Vec<SaveTargetRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkPoint {
    pub t: u64,
    pub v: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetCarrierPill {
    pub state: ProbeState,
    pub rtt_avg: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub loss_pct: Option<f64>,
    pub sent: u32,
    pub recv: u32,
    pub last_at_ms: Option<u64>,
    pub last_success_at_ms: Option<u64>,
    pub score: Option<u8>,
    pub stale: bool,
    pub spark5m: Vec<SparkPoint>,
    #[serde(default)]
    pub heat_slots: Vec<ProbeHeatSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetPill {
    pub node_id: String,
    pub binding_id: String,
    pub as_of_ms: u64,
    pub stale: bool,
    pub carriers: Tri<FleetCarrierPill>,
    pub max_loss_pct: Option<f64>,
    pub worst_carrier: Option<Carrier>,
    pub tcp_retrans_pct: Option<f64>,
    pub tcp_retrans_peak_pct: Option<f64>,
    pub nic_drop_pct: Option<f64>,
    pub caps: AgentCaps,
    pub error: Option<Failure>,
}

impl FleetPill {
    /// Reading a cached aggregate must never advance its observation time or revive an alert.
    pub fn refresh_freshness(&mut self, now: u64) {
        self.stale |= self.as_of_ms == 0 || self.as_of_ms > now
            || now.saturating_sub(self.as_of_ms) >= PROBE_SUMMARY_MAX_AGE_MS
            || self.caps.status != "ready" || self.error.is_some();
        self.max_loss_pct = None;
        self.worst_carrier = None;
        for carrier in Carrier::ALL {
            let sample = self.carriers.get_mut(carrier);
            sample.stale |= self.stale || sample.last_at_ms.is_none_or(|last| {
                last > now.saturating_add(TELEMETRY_SLOT_MS)
                    || self.caps.effective_interval_ms.get(carrier).is_some_and(|interval| {
                        now.saturating_sub(last) > interval.saturating_mul(2).saturating_add(TELEMETRY_SLOT_MS)
                    })
            });
            if !sample.stale {
                if let Some(loss) = sample.loss_pct {
                    if self.max_loss_pct.is_none_or(|current| loss > current) {
                        self.max_loss_pct = Some(loss);
                        self.worst_carrier = Some(carrier);
                    }
                }
            }
        }
        if self.stale {
            self.tcp_retrans_pct = None;
            self.tcp_retrans_peak_pct = None;
            self.nic_drop_pct = None;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrialInput {
    pub node_id: String,
    pub binding_id: String,
    pub expected_revision: String,
    pub client_request_id: String,
    pub candidates: Tri<Option<ProbeTarget>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialRow {
    pub carrier: Carrier,
    pub candidate: CarrierSample,
    pub baseline: Option<CarrierSample>,
    pub baseline_from_ms: u64,
    pub baseline_to_ms: u64,
    pub baseline_coverage_pct: Option<f64>,
    pub different_target: bool,
    pub comparable: bool,
    pub reason: Option<String>,
    pub delta_rtt_ms: Option<f64>,
    pub delta_jitter_ms: Option<f64>,
    pub delta_loss_pp: Option<f64>,
    pub completed: u8,
    pub pending: u8,
    pub partial: bool,
    pub recommendation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialResult {
    pub trial_id: String,
    pub node_id: String,
    pub client_request_id: String,
    pub started_at_ms: u64,
    pub deadline_ms: u64,
    pub rounds: u8,
    pub rows: Vec<TrialRow>,
    pub partial: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployPlanRow {
    pub node_id: String,
    pub binding_id: String,
    pub caps: AgentCaps,
    pub eligible: bool,
    pub action: String,
    pub required_bytes: u64,
    pub impact: Vec<String>,
    pub error: Option<Failure>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployPlan {
    pub plan_id: String,
    pub plan_hash: String,
    pub expires_at_ms: u64,
    pub concurrency: u8,
    pub asset_sha256: String,
    pub rows: Vec<DeployPlanRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeployInput {
    pub plan_id: String,
    pub plan_hash: String,
    pub client_request_id: String,
    pub node_ids: Vec<String>,
    pub expected_revision: String,
    pub telemetry_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployRow {
    pub node_id: String,
    pub operation_id: String,
    pub phase: String,
    pub retryable: bool,
    pub previous_version: Option<u32>,
    pub running_version: Option<u32>,
    pub started_at_ms: Option<u64>,
    pub ended_at_ms: Option<u64>,
    pub first_sample_at_ms: Option<u64>,
    pub error: Option<Failure>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployJob {
    pub job_id: String,
    pub revision: u32,
    pub concurrency: u8,
    pub started_at_ms: u64,
    pub ended_at_ms: Option<u64>,
    pub total: usize,
    pub completed: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub cancelled: usize,
    pub rows: Vec<DeployRow>,
}

/// 评估 5 轮 3 秒即时试测候选目标 vs 旧目标 24h 基线的差值与统计显著性结论。
#[allow(clippy::too_many_arguments)]
pub fn evaluate_trial_comparison(
    carrier: Carrier,
    candidate: CarrierSample,
    baseline: Option<CarrierSample>,
    baseline_from_ms: u64,
    baseline_to_ms: u64,
    baseline_coverage_pct: Option<f64>,
    different_target: bool,
    completed: u8,
    pending: u8,
    partial: bool,
) -> TrialRow {
    let comparable = baseline.as_ref().is_some_and(|b| {
        b.sent >= 20
            && baseline_coverage_pct.unwrap_or(0.0) >= 60.0
            && b.effective_proto == candidate.effective_proto
            && b.family == candidate.family
    });

    let (delta_rtt_ms, delta_jitter_ms, delta_loss_pp) = if comparable {
        let b = baseline.as_ref().expect("checked");
        (
            match (candidate.rtt_avg, b.rtt_avg) {
                (Some(c), Some(o)) => Some(round2(c - o)),
                _ => None,
            },
            match (candidate.jitter_ms, b.jitter_ms) {
                (Some(c), Some(o)) => Some(round2(c - o)),
                _ => None,
            },
            match (candidate.loss_pct, b.loss_pct) {
                (Some(c), Some(o)) => Some(round2(c - o)),
                _ => None,
            },
        )
    } else {
        (None, None, None)
    };

    let (recommendation, reason) = if candidate.refused > 0 || candidate.unreachable > 0 {
        ("keepCurrent".to_string(), Some("targetRejectedOrUnreachable".to_string()))
    } else if !comparable {
        ("insufficient".to_string(), Some("baselineInsufficient".to_string()))
    } else if completed < 5 || candidate.recv < 4 || candidate.unknown_attempts > 0 {
        ("inconclusive".to_string(), Some("trialIncomplete".to_string()))
    } else {
        let b = baseline.as_ref().expect("checked");
        let rtt_thresh = b.rtt_avg.map(|o| (o * 0.10).max(5.0)).unwrap_or(5.0);
        let rtt_better = delta_rtt_ms.is_some_and(|d| d <= -rtt_thresh);
        let rtt_worse = delta_rtt_ms.is_some_and(|d| d >= rtt_thresh);
        let loss_not_worse = delta_loss_pp.is_none_or(|d| d <= 0.0);
        let loss_worse = delta_loss_pp.is_some_and(|d| d >= 1.0);
        let jit_not_worse = delta_jitter_ms.is_none_or(|d| d <= 2.0);
        let jit_worse = delta_jitter_ms.is_some_and(|d| d > 2.0);

        if rtt_worse || loss_worse || jit_worse {
            ("keepCurrent".to_string(), Some("candidateWorse".to_string()))
        } else if rtt_better && loss_not_worse && jit_not_worse {
            ("candidateBetter".to_string(), None)
        } else {
            ("inconclusive".to_string(), Some("withinNoiseBand".to_string()))
        }
    };

    TrialRow {
        carrier,
        candidate,
        baseline,
        baseline_from_ms,
        baseline_to_ms,
        baseline_coverage_pct,
        different_target,
        comparable,
        reason,
        delta_rtt_ms,
        delta_jitter_ms,
        delta_loss_pp,
        completed,
        pending,
        partial,
        recommendation,
    }
}

/// 从 `ProbeFrame` 构建 Fleet 列表行用 `FleetPill`（取近 15m 窗口摘要 + 近 5 分钟稀疏点）。
pub fn build_fleet_pill(
    node_id: &str,
    binding_id: &str,
    frame: &ProbeFrame,
    caps: AgentCaps,
    error: Option<Failure>,
) -> FleetPill {
    let five_min_cutoff = frame.meta.as_of_ms.saturating_sub(300_000);
    let make_carrier = |carrier: Carrier| -> FleetCarrierPill {
        let summary = frame.carriers.get(carrier);
        let s = summary.sample.as_ref();
        let spark5m: Vec<SparkPoint> = frame
            .buckets
            .iter()
            .filter(|b| b.t >= five_min_cutoff)
            .filter_map(|b| {
                let cs = match carrier {
                    Carrier::Ct => b.ct.as_ref(),
                    Carrier::Cu => b.cu.as_ref(),
                    Carrier::Cm => b.cm.as_ref(),
                }?;
                Some(SparkPoint { t: b.t, v: cs.rtt_avg })
            })
            .collect();
        let interval = s.map(|x| x.interval_ms).unwrap_or(240_000);
        let stale_limit = interval.saturating_mul(2).saturating_add(TELEMETRY_SLOT_MS);
        let carrier_stale = s
            .and_then(|x| x.last_at_ms)
            .is_none_or(|last| frame.meta.as_of_ms.saturating_sub(last) > stale_limit);
        FleetCarrierPill {
            state: s.map(|x| x.state).unwrap_or(ProbeState::Disabled),
            rtt_avg: s.and_then(|x| x.rtt_avg),
            jitter_ms: s.and_then(|x| x.jitter_ms),
            loss_pct: s.and_then(|x| x.loss_pct),
            sent: s.map(|x| x.sent).unwrap_or(0),
            recv: s.map(|x| x.recv).unwrap_or(0),
            last_at_ms: s.and_then(|x| x.last_at_ms),
            last_success_at_ms: s.and_then(|x| x.last_success_at_ms),
            score: summary.score,
            stale: frame.meta.stale || carrier_stale,
            spark5m,
            heat_slots: frame.heat_slots.get(carrier).clone(),
        }
    };

    let carriers = Tri {
        ct: make_carrier(Carrier::Ct),
        cu: make_carrier(Carrier::Cu),
        cm: make_carrier(Carrier::Cm),
    };

    let tcp_peak = frame
        .buckets
        .iter()
        .filter_map(|b| b.tcp_retrans_peak_pct)
        .reduce(f64::max);
    let nic_pct = frame
        .buckets
        .iter()
        .rev()
        .find_map(|b| b.nic_drop_pct);

    let mut pill = FleetPill {
        node_id: node_id.to_string(),
        binding_id: binding_id.to_string(),
        as_of_ms: frame.meta.as_of_ms,
        stale: frame.meta.stale,
        carriers,
        max_loss_pct: None,
        worst_carrier: None,
        tcp_retrans_pct: frame.tcp_current_pct,
        tcp_retrans_peak_pct: tcp_peak,
        nic_drop_pct: nic_pct,
        caps,
        error,
    };
    pill.refresh_freshness(frame.meta.as_of_ms);
    pill
}

pub fn default_baseline_rtt_ms() -> u16 {
    PROBE_DEFAULT_BASELINE_RTT_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_specs_match_fixed_utc_grid() {
        let as_of = 1_800_000_015_000u64;
        for (w, exp_cnt, exp_bms) in [
            (WindowId::M15, 30, 30_000),
            (WindowId::H1, 60, 60_000),
            (WindowId::H6, 72, 300_000),
            (WindowId::D1, 96, 900_000),
            (WindowId::D7, 168, 3_600_000),
        ] {
            let s = bucket_spec(w, as_of);
            assert_eq!(s.bucket_count, exp_cnt);
            assert_eq!(s.bucket_ms, exp_bms);
            assert_eq!(s.end_ms - s.start_ms, w.window_ms());
            assert!(s.end_ms > as_of);
            assert_eq!(s.end_ms % exp_bms, 0);
        }
    }

    #[test]
    fn counter_delta_handles_wraparound_reset_and_bounds() {
        let prev = CounterReading {
            value: 4_294_967_290,
            timestamp_ms: 1_000_000,
            boot_id: 1,
            epoch: 1,
            ifindex: 2,
        };
        let curr = CounterReading {
            value: 5,
            timestamp_ms: 1_010_000,
            boot_id: 1,
            epoch: 1,
            ifindex: 2,
        };
        let ctx = CounterContext {
            bit_width: Some(32),
            max_rate_per_sec: Some(1_000_000),
        };
        assert_eq!(
            counter_delta(prev, curr, ctx),
            CounterDelta::Valid {
                delta: 11,
                dt_ms: 10_000,
                wrapped: true
            }
        );

        // dt > 120s must reject
        let stale = CounterReading {
            timestamp_ms: 1_121_000,
            ..curr
        };
        assert_eq!(counter_delta(prev, stale, ctx), CounterDelta::InvalidInterval);

        // different ifindex must reset
        let other_nic = CounterReading { ifindex: 3, ..curr };
        assert_eq!(counter_delta(prev, other_nic, ctx), CounterDelta::Reset);
    }

    #[test]
    fn score_and_probe_math_match_exact_audit_vectors() {
        // Verified audit vector: RTT=142, jitter=4.1, loss=1.2, B=80 -> 81.45 -> 81 / B
        let (score, grade) = compute_probe_score(142.0, 4.1, 1.2, 80);
        assert_eq!(score, 81);
        assert_eq!(grade, "B");

        // RTT sequence: 10, 20, timeout, 40, 60 -> avg=32.5, P95=60, jitter=15, loss=20%
        let make = |seq: u64, out: AttemptOutcome, rtt_ms: Option<u64>| ProbeAttempt {
            carrier: Carrier::Ct,
            t_ms: 1_800_000_000_000 + seq * 60_000,
            seq,
            carrier_seq: None,
            session_epoch: None,
            outcome: out,
            rtt_us: rtt_ms.map(|m| m * 1000),
            target_version: "tv-1".into(),
            endpoint_epoch: "ep-1".into(),
            effective_proto: ProbeProto::Tcping,
            family: "v4".into(),
            interval_ms: 60_000,
            precision_ms: Some(0.1),
            is_trial: false,
        };
        let attempts = [
            make(1, AttemptOutcome::Ok, Some(10)),
            make(2, AttemptOutcome::Ok, Some(20)),
            make(3, AttemptOutcome::Timeout, None),
            make(4, AttemptOutcome::Ok, Some(40)),
            make(5, AttemptOutcome::Ok, Some(60)),
        ];
        let refs: Vec<&ProbeAttempt> = attempts.iter().collect();
        let cs = summarize_attempts(&refs, None).unwrap();
        assert_eq!(cs.rtt_avg, Some(32.5));
        assert_eq!(cs.rtt_p95, Some(60.0));
        assert_eq!(cs.jitter_ms, Some(15.0)); // |20-10|=10, timeout breaks chain, |60-40|=20 => (10+20)/2=15
        assert_eq!(cs.pair_count, 2);
        assert_eq!(cs.loss_pct, Some(20.0));

        // 5% loss over 20 valid attempts drops CT score to C
        let mut twenty = Vec::new();
        for seq in 1..=20u64 {
            twenty.push(make(
                seq,
                if seq == 10 {
                    AttemptOutcome::Timeout
                } else {
                    AttemptOutcome::Ok
                },
                if seq == 10 { None } else { Some(140) },
            ));
        }
        let twenty_refs: Vec<&ProbeAttempt> = twenty.iter().collect();
        let sum20 = summarize_carrier(&twenty_refs, 80, 20);
        assert_eq!(sum20.sample.as_ref().unwrap().loss_pct, Some(5.0));
        // 100 - 45 - 0 - 7.5 = 47.5 -> 48 -> Grade C
        assert_eq!(sum20.score, Some(48));
        assert_eq!(sum20.grade.as_deref(), Some("C"));
    }

    #[test]
    fn t6_carrier_sequence_and_legacy_time_pairing_reject_discontinuities() {
        let make = |index: u64| ProbeAttempt {
            carrier: Carrier::Ct, t_ms: 1_800_000_000_000 + index * 60_000,
            seq: index * 3 + 1, carrier_seq: None, session_epoch: None,
            outcome: AttemptOutcome::Ok, rtt_us: Some((10 + index * 5) * 1000),
            target_version: "target1".into(), endpoint_epoch: "endpoint1".into(),
            effective_proto: ProbeProto::Tcping, family: "v4".into(), interval_ms: 60_000,
            precision_ms: Some(0.1), is_trial: false,
        };
        let mut rows: Vec<_> = (0..3).map(make).collect();
        let summarize = |rows: &[ProbeAttempt]| summarize_attempts(&rows.iter().collect::<Vec<_>>(), None).unwrap();
        let old = summarize(&rows);
        assert_eq!((old.pair_count, old.jitter_ms, old.pair_source.as_deref()), (2, Some(5.0), Some("time_fallback")));
        assert!(summarize_carrier(&rows[..2].iter().collect::<Vec<_>>(), 80, 15).score.is_some());
        for (i, row) in rows.iter_mut().enumerate() {
            row.carrier_seq = Some(i as u64 + 1);
            row.session_epoch = Some("session1".into());
        }
        assert_eq!(summarize(&rows).pair_source.as_deref(), Some("carrier_seq"));
        rows[1].outcome = AttemptOutcome::Timeout;
        rows[1].rtt_us = None;
        assert_eq!(summarize(&rows).pair_count, 0);
        rows[1] = make(1);
        rows[1].carrier_seq = Some(2);
        rows[1].session_epoch = Some("session2".into());
        assert_eq!(summarize(&rows).pair_count, 0);
        rows[1].session_epoch = Some("session1".into());
        rows[1].target_version = "target2".into();
        assert_eq!(summarize(&rows).pair_count, 0);
        let mut far = make(6);
        far.t_ms += 1;
        assert_eq!(summarize(&[make(0), far]).pair_count, 0);
        let spec = bucket_spec(WindowId::M15, 1_800_000_180_000);
        let mut before = make(0);
        let mut failure = make(1);
        let mut current = make(2);
        before.t_ms = spec.start_ms - 60_000;
        failure.t_ms = spec.start_ms - 30_000;
        failure.outcome = AttemptOutcome::Timeout;
        failure.rtt_us = None;
        current.t_ms = spec.start_ms + 1_000;
        let aggregate = |rows: &[ProbeAttempt]| aggregate_probes(rows, &[], &spec, &ProbePolicy::default(), "demo", "binding", "req", "frame", 500,
            DataSource::Remote, &[], None, false, Vec::new(), None);
        assert_eq!(aggregate(&[before.clone(), failure.clone(), current.clone()]).buckets[0].ct.as_ref().unwrap().pair_count, 0);
        before.t_ms = spec.start_ms + 1_000;
        failure.t_ms = spec.start_ms + 2_000;
        current.t_ms = spec.start_ms + 31_000;
        assert_eq!(aggregate(&[before, failure, current]).buckets[1].ct.as_ref().unwrap().pair_count, 0);
    }

    #[test]
    fn stitching_requires_two_same_interface_samples_and_keeps_whole_slots() {
        let spec = bucket_spec(WindowId::M15, 1_800_000_029_000);
        let t = spec.end_ms - 30_000;
        let make = |time, source, value| {
            let mut f = MetricFrame::from_point(time, 10_000, source, false,
                Some(value), None, None, Some(value), None);
            f.iface = Some("eth0".into()); f
        };
        let remote = make(t, DataSource::Remote, 20.0);
        let first = make(t + 1_000, DataSource::Local, 40.0);
        let second = make(t + 11_000, DataSource::Local, 60.0);
        assert_eq!(stitched_slots(&[remote.clone(), first.clone()], &spec)[0].cpu, Some(20.0));
        let both = stitched_slots(&[remote.clone(), first.clone(), second.clone()], &spec);
        assert_eq!(both.len(), 2);
        assert!(both.iter().all(|f| f.source == DataSource::Merged));
        let mut mismatch = second;
        mismatch.iface = Some("eth1".into());
        assert_eq!(stitched_slots(&[remote, first, mismatch], &spec)[0].cpu, Some(20.0));
        let mut legacy = make(t - 30_000, DataSource::Remote, 20.0);
        legacy.width_ms = 60_000;
        legacy.covered_ms = 60_000;
        let chosen = stitched_slots(&[legacy, make(t + 1000, DataSource::Local, 40.0), make(t + 11000, DataSource::Local, 60.0)], &spec);
        assert_eq!(chosen.iter().filter(|f| f.t_ms >= t).count(), 2);
        assert!(chosen.iter().filter(|f| f.t_ms >= t).all(|f| f.source == DataSource::Merged));
    }

    #[test]
    fn aggregate_telemetry_preserves_true_peaks_without_synthesizing_fake_timestamps() {
        let spec = bucket_spec(WindowId::M15, 1_800_000_029_000);
        let b_start = spec.end_ms - 30_000;
        // Three equal-weight 10s samples: 0, 900, 0 B/s -> mean 300, max 900 at middle timestamp
        let mut frames = vec![
            MetricFrame::from_point(b_start + 1_000, 10_000, DataSource::Local, false, Some(10.0), Some(30.0), None, Some(0.0), Some(100.0)),
            MetricFrame::from_point(b_start + 11_000, 10_000, DataSource::Local, false, Some(50.0), Some(30.0), None, Some(900.0), Some(200.0)),
            MetricFrame::from_point(b_start + 21_000, 10_000, DataSource::Local, false, Some(10.0), Some(30.0), None, Some(0.0), Some(800.0)),
        ];
        for frame in &mut frames { frame.iface = Some("eth0".into()); }
        let tf = aggregate_telemetry(
            &frames, &spec, "vps_main", "b1", "req1", "f1", 506, &[], None, None, false, vec![], None,
        );
        let rx = tf.series.iter().find(|s| s.id == MetricId::Rx).unwrap();
        let tx = tf.series.iter().find(|s| s.id == MetricId::Tx).unwrap();
        assert_eq!(rx.points.len(), 1);
        assert_eq!(rx.points[0].v, 300.0);
        assert_eq!(rx.points[0].v_max, Some(900.0));
        assert_eq!(rx.points[0].peak_at_ms, Some(b_start + 11_000));
        assert_eq!(tx.points[0].peak_at_ms, Some(b_start + 21_000));
    }

    #[test]
    fn kernel_ratios_and_events_preserve_spikes_despite_quiet_average() {
        let spec = bucket_spec(WindowId::H1, 1_800_003_599_000);
        let b0 = spec.start_ms;
        // 35/1000 retrans burst followed by 0/9000 quiet -> bucket avg 0.35%, peak 3.5%, danger event emitted
        let kernels = vec![
            KernelInterval {
                t_ms: b0 + 1_000,
                width_ms: 30_000,
                covered_ms: 30_000,
                out_segs: Some(1_000),
                retrans_segs: Some(35),
                rx_packets: Some(990),
                rx_drops: Some(10),
                tx_packets: Some(1_000),
                tx_drops: Some(0),
            },
            KernelInterval {
                t_ms: b0 + 31_000,
                width_ms: 29_000,
                covered_ms: 29_000,
                out_segs: Some(9_000),
                retrans_segs: Some(0),
                rx_packets: None,
                rx_drops: None,
                tx_packets: None,
                tx_drops: None,
            },
        ];
        let pf = aggregate_probes(
            &[], &kernels, &spec, &ProbePolicy::default(), "vps_main", "b1", "r1", "f1", 506,
            DataSource::Remote, &[], None, false, vec![], None,
        );
        assert_eq!(pf.buckets[0].tcp_retrans_pct, Some(0.35));
        assert_eq!(pf.buckets[0].tcp_retrans_peak_pct, Some(3.5));
        assert_eq!(pf.buckets[0].rx_drop_pct, Some(1.0));
        assert_eq!(pf.buckets[0].tx_drop_pct, Some(0.0));
        assert_eq!(pf.buckets[0].nic_drop_pct, Some(0.5));
        assert!(pf.events.iter().any(|e| e.kind == "retrans" && e.severity == "danger" && e.pct == Some(3.5)));
    }    #[test]
    fn retransmission_alert_requires_fifty_sent_segments() {
        let spec = bucket_spec(WindowId::M15, 1_800_000_900_000);
        for (sent, expected) in [(0, false), (1, false), (49, false), (50, true)] {
            let kernel = KernelInterval {
                t_ms: spec.start_ms,
                width_ms: 30_000,
                covered_ms: 30_000,
                out_segs: Some(sent),
                retrans_segs: Some(5),
                rx_packets: None,
                rx_drops: None,
                tx_packets: None,
                tx_drops: None,
            };
            let frame = aggregate_probes(
                &[],
                &[kernel],
                &spec,
                &ProbePolicy::default(),
                "demo",
                "binding",
                "request",
                "frame",
                500,
                DataSource::Remote,
                &[],
                None,
                false,
                vec![],
                None,
            );
            assert_eq!(
                frame.events.iter().any(|event| event.track == "tcp"),
                expected
            );
            assert_eq!(frame.tcp_current_pct.is_some(), expected);
            let caps = crate::demo_data::demo_agent_caps("demo", true, "rev-0", spec.start_ms);
            let pill = build_fleet_pill("demo", "binding", &frame, caps, None);
            assert_eq!(pill.tcp_retrans_pct.is_some(), expected);
        }
    }
}
