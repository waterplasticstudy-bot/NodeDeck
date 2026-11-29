/**
 * 官方流量快照优先的共享视图。
 * NAT 总览的 resolveNatTrafficView 从页面模块原样抽出，输出保持不变。
 * 主 VPS 总览只有一面：官方已用 + 自上次官方锚点以来的本机计费周期增量。
 */

import {
  BYTES_PER_GB,
  DAILY_AVG_MIN_ELAPSED_SEC,
  DEFAULT_MONTHLY_QUOTA_GB,
  HEALTH_THRESHOLDS,
  PROVIDER_CATEGORY_VPS,
  TRAFFIC_CARD_ACTION,
  TRAFFIC_CARD_COPY,
  TRAFFIC_SOURCE_LABELS,
} from '../constants/ui-constants.js';
import { fmtBytes, fmtSyncedTime } from './format.js';

export function hasBillableSnapshot(snap) {
  return Boolean(snap) && Number(snap.totalBytes) > 0;
}

/**
 * @param {string} source
 * @param {{ subscriptionDistinct?: boolean }} [options]
 * NAT 旧逻辑把订阅来源也显示成「仪表盘识别」，传 subscriptionDistinct: false 保持该输出。
 */
export function trafficSourceLabel(source, options = {}) {
  const distinct = options.subscriptionDistinct !== false;
  if (source === 'host-billing') return TRAFFIC_SOURCE_LABELS['host-billing'];
  if (distinct && source === 'subscription') return TRAFFIC_SOURCE_LABELS.subscription;
  return TRAFFIC_SOURCE_LABELS.dashboard;
}

export function formatQuotaCompact(quotaGb) {
  const q = Math.max(0, Math.round(Number(quotaGb) || 0));
  if (q >= 1000) {
    return q % 1000 === 0 ? `${q / 1000}TB` : `${(q / 1000).toFixed(1)}TB`;
  }
  return `${q}GB`;
}

export function formatTrafficCardTitle(quotaGb) {
  return `${TRAFFIC_CARD_COPY.officialTitle} · ${formatQuotaCompact(quotaGb)}${TRAFFIC_CARD_COPY.quotaSuffix}`;
}

/**
 * 本机周期账本一步，与 remote_agent.apply_cycle_sample 同一规则。
 * 只累加正增量；计数回绕或 uptime 变小视为重启，跳过这次跳跃，不把周期清零。
 */
export function applyCycleSample(prev, sample) {
  const rxNow = Math.max(0, Math.round(Number(sample?.rxBytes) || 0));
  const txNow = Math.max(0, Math.round(Number(sample?.txBytes) || 0));
  const upNow = Math.max(0, Math.round(Number(sample?.uptimeSec) || 0));
  const month = String(sample?.month || '');
  const base = { rxBytes: rxNow, txBytes: txNow, uptimeSec: upNow, month };
  if (!prev || prev.month !== month) {
    return { ...base, cycleTotalBytes: 0 };
  }
  const prevTotal = Math.max(0, Number(prev.rxBytes) || 0) + Math.max(0, Number(prev.txBytes) || 0);
  const prevUp = Math.max(0, Number(prev.uptimeSec) || 0);
  let cycle = Math.max(0, Number(prev.cycleTotalBytes) || 0);
  const delta = (rxNow + txNow) - prevTotal;
  if (delta > 0 && upNow >= prevUp) cycle += delta;
  return { ...base, cycleTotalBytes: cycle };
}

/** 官方已用 +（当前本机周期 − 上次同步时的本机周期）。来源不一致或尚未锚定时不加算，避免重复计算。 */
export function shownBillingBytes({
  hasOfficial,
  officialUsedBytes = 0,
  machineCycleBytes = 0,
  anchorBytes = null,
  anchorSource = '',
  machineSource = '',
} = {}) {
  const machine = Math.max(0, Number(machineCycleBytes) || 0);
  if (!hasOfficial) return machine;
  const official = Math.max(0, Number(officialUsedBytes) || 0);
  if (anchorBytes == null || anchorBytes === '') return official;
  const sourcesDiffer = anchorSource && machineSource && anchorSource !== machineSource;
  if (sourcesDiffer) return official;
  const anchor = Math.max(0, Number(anchorBytes) || 0);
  return official + Math.max(0, machine - anchor);
}

/** 一次成功的官方同步：换成新的官方数字，并把当前本机周期记成新锚点。 */
export function anchorOfficialSnapshot(snap, machineCycleBytes, source = '') {
  return {
    ...(snap || {}),
    cycleAnchorBytes: Math.max(0, Math.round(Number(machineCycleBytes) || 0)),
    cycleAnchorSource: String(source || ''),
  };
}

/**
 * 计费周期已经过的秒数。能从 cycleText 读到起始日就用起始日，否则按周期对齐到本月 / 本季 / 本年。
 * 返回 0 表示还不能拿来算日均（调用方不得再套 0.1 天保底）。
 */
export function billingCycleElapsedSec(nowMs, cycleText, billingCycle) {
  const start = resolveCycleStartMs(nowMs, cycleText, billingCycle);
  if (start == null) return 0;
  const sec = (nowMs - start) / 1000;
  return sec > 0 ? sec : 0;
}

function resolveCycleStartMs(nowMs, cycleText, billingCycle) {
  const text = String(cycleText || '');
  const full = text.match(/(20\d{2})-(\d{2})-(\d{2})/);
  if (full) {
    const parsed = new Date(Number(full[1]), Number(full[2]) - 1, Number(full[3]));
    if (!Number.isNaN(parsed.getTime())) return parsed.getTime();
  }
  const monthDay = text.match(/(?:^|[^\d])(\d{2})-(\d{2})\s*[~→-]/);
  if (monthDay) {
    const now = new Date(nowMs);
    const month = Number(monthDay[1]) - 1;
    const day = Number(monthDay[2]);
    let parsed = new Date(now.getFullYear(), month, day);
    if (parsed.getTime() > nowMs + 86400000) {
      parsed = new Date(now.getFullYear() - 1, month, day);
    }
    if (!Number.isNaN(parsed.getTime())) return parsed.getTime();
  }
  const cycle = billingCycle || 'monthly';
  if (cycle === 'onetime') return null;
  const now = new Date(nowMs);
  if (cycle === 'yearly') return new Date(now.getFullYear(), 0, 1).getTime();
  if (cycle === 'quarterly') {
    const quarterMonth = Math.floor(now.getMonth() / 3) * 3;
    return new Date(now.getFullYear(), quarterMonth, 1).getTime();
  }
  return new Date(now.getFullYear(), now.getMonth(), 1).getTime();
}

/**
 * 主 VPS 官方流量账号。
 * 手选优先；未手选时优先唯一的 VPS 类快照，避免把机场订阅流量当成这台机器的月度用量。
 * 与 src-tauri/src/config.rs resolve_official_traffic_link 保持同一规则。
 */
export function resolveOfficialTrafficLink(config) {
  const accounts = Array.isArray(config?.providerAccounts) ? config.providerAccounts : [];
  const explicit = String(config?.officialTrafficAccountId || '').trim();
  if (explicit) {
    const acc = accounts.find((item) => item.id === explicit) || null;
    if (acc) return { status: 'resolved', account: acc };
    return { status: accounts.length ? 'ambiguous' : 'missing', account: null };
  }

  const vpsWithSnap = accounts.filter((item) => (
    item.category === PROVIDER_CATEGORY_VPS && hasBillableSnapshot(item.trafficSnapshot)
  ));
  if (vpsWithSnap.length === 1) return { status: 'resolved', account: vpsWithSnap[0] };

  const vpsCount = accounts.filter((item) => item.category === PROVIDER_CATEGORY_VPS).length;
  if (vpsCount === 0) {
    const withSnap = accounts.filter((item) => hasBillableSnapshot(item.trafficSnapshot));
    if (withSnap.length === 1) return { status: 'resolved', account: withSnap[0] };
  }

  const vpsAccounts = accounts.filter((item) => item.category === PROVIDER_CATEGORY_VPS);
  if (vpsAccounts.length === 1) return { status: 'resolved', account: vpsAccounts[0] };
  if (accounts.length === 1) return { status: 'resolved', account: accounts[0] };
  if (accounts.length > 1) return { status: 'ambiguous', account: null };
  return { status: 'missing', account: null };
}

/** get_overview 附加字段。无可用快照时 trafficSnapshot 为 null，绝不回填开机计数。 */
export function officialTrafficFields(config) {
  const link = resolveOfficialTrafficLink(config);
  const acc = link.account;
  const snap = hasBillableSnapshot(acc?.trafficSnapshot) ? structuredClone(acc.trafficSnapshot) : null;
  const cycle = String(acc?.billingCycle || '').trim() || 'monthly';
  return {
    trafficSnapshot: snap,
    officialTrafficAccountId: acc?.id || '',
    officialTrafficBillingCycle: acc ? cycle : 'monthly',
    officialTrafficPortalReady: Boolean(acc && String(acc.portalUrl || '').trim()),
    officialTrafficAmbiguous: link.status === 'ambiguous',
  };
}

function gbNumberFromText(text) {
  const matched = String(text || '').trim().match(/^([\d.]+)\s*GB$/i);
  if (!matched) return null;
  const raw = matched[1];
  const value = Number(raw);
  if (!Number.isFinite(value)) return null;
  const decimals = raw.includes('.') ? raw.split('.')[1].length : 0;
  return decimals >= 2 ? value.toFixed(2) : value.toFixed(1);
}

function formatMeasuredGb(bytes) {
  const gb = Math.max(0, Number(bytes) || 0) / BYTES_PER_GB;
  return gb.toFixed(1);
}

function clampPercent(value) {
  const num = Number(value);
  if (!Number.isFinite(num)) return 0;
  return Math.min(100, Math.max(0, num));
}

function usedPill(pct) {
  return `${TRAFFIC_CARD_COPY.usedPrefix} ${pct.toFixed(1)}%`;
}

function ringFor(pct) {
  // 四舍五入后仍是 0.0% 时不画圆头，避免空环上留一个绿点
  if (pct.toFixed(1) === '0.0') return { ringPct: 0, ringColor: 'transparent' };
  const warn = pct >= HEALTH_THRESHOLDS.trafficWarnPct;
  return {
    ringPct: pct,
    ringColor: warn ? 'var(--orange)' : 'var(--green)',
  };
}

function pillTone(pct) {
  return pct >= HEALTH_THRESHOLDS.trafficWarnPct ? 'orange' : 'green';
}

function officialMeta(snap) {
  const label = trafficSourceLabel(snap.source);
  const time = fmtSyncedTime(snap.syncedAt);
  return time ? `${label} · ${time}` : label;
}

/** 日均只用真实经过的秒数。窗口短于 DAILY_AVG_MIN_ELAPSED_SEC 时不估算。 */
function usageSubline(shownGbText, elapsedSec) {
  const gb = Number(shownGbText);
  if (!Number.isFinite(gb)) return { sub: '', dailyGb: null };
  const uni = gb / 2;
  let sub = `${TRAFFIC_CARD_COPY.uniAbout} ${uni.toFixed(1)} GB`;
  let dailyGb = null;
  if (elapsedSec >= DAILY_AVG_MIN_ELAPSED_SEC) {
    const days = elapsedSec / 86400;
    if (days > 0) {
      dailyGb = uni / days;
      sub += ` · ${TRAFFIC_CARD_COPY.dailyAvg} ${dailyGb.toFixed(1)} GB`;
    }
  }
  return { sub, dailyGb };
}

function pendingAction(input) {
  const accountId = String(input.accountId || '').trim();
  const portalReady = Boolean(input.portalReady);
  const ambiguous = Boolean(input.ambiguous);
  if (accountId && !portalReady) {
    return {
      meta: TRAFFIC_CARD_COPY.pendingNoPortal,
      action: TRAFFIC_CARD_ACTION.portal,
      actionLabel: TRAFFIC_CARD_COPY.portalButton,
    };
  }
  if (accountId) {
    return {
      meta: TRAFFIC_CARD_COPY.pendingMeta,
      action: TRAFFIC_CARD_ACTION.sync,
      actionLabel: TRAFFIC_CARD_COPY.syncButton,
    };
  }
  if (ambiguous) {
    return {
      meta: TRAFFIC_CARD_COPY.pendingChoose,
      action: TRAFFIC_CARD_ACTION.choose,
      actionLabel: TRAFFIC_CARD_COPY.chooseButton,
    };
  }
  return {
    meta: TRAFFIC_CARD_COPY.pendingNoAccount,
    action: TRAFFIC_CARD_ACTION.add,
    actionLabel: TRAFFIC_CARD_COPY.addButton,
  };
}

function readMachineCycle(input) {
  if (input.machineCycleBytes != null && input.machineCycleBytes !== '' && Number.isFinite(Number(input.machineCycleBytes))) {
    return {
      bytes: Math.max(0, Number(input.machineCycleBytes)),
      source: String(input.machineCycleSource || ''),
    };
  }
  const nested = input.machineCycle;
  if (nested && Number.isFinite(Number(nested.totalBytes))) {
    return {
      bytes: Math.max(0, Number(nested.totalBytes)),
      source: String(nested.source || ''),
    };
  }
  return { bytes: 0, source: '' };
}

/**
 * 主 VPS 流量卡只有计费周期这一面。
 * 有官方快照时显示「官方已用 + 自锚点以来的本机周期增量」。
 * 没有快照时显示本机周期累计，并标「待同步」；不读取开机网卡。
 */
export function buildVpsTrafficCard(input = {}) {
  const snapshot = hasBillableSnapshot(input.snapshot) ? input.snapshot : null;
  const monthlyQuotaGB = Number(input.monthlyQuotaGB) || DEFAULT_MONTHLY_QUOTA_GB;
  const planBytes = snapshot ? Number(snapshot.totalBytes) : monthlyQuotaGB * BYTES_PER_GB;
  const planGb = planBytes > 0 ? planBytes / BYTES_PER_GB : monthlyQuotaGB;
  const nowMs = Number.isFinite(Number(input.nowMs)) ? Number(input.nowMs) : Date.now();
  const billingCycle = input.billingCycle || 'monthly';
  const machine = readMachineCycle(input);
  const hasAnchor = snapshot && snapshot.cycleAnchorBytes != null && snapshot.cycleAnchorBytes !== '';
  const shownBytes = shownBillingBytes({
    hasOfficial: Boolean(snapshot),
    officialUsedBytes: snapshot ? snapshot.usedBytes : 0,
    machineCycleBytes: machine.bytes,
    anchorBytes: hasAnchor ? snapshot.cycleAnchorBytes : null,
    anchorSource: snapshot?.cycleAnchorSource || '',
    machineSource: machine.source,
  });
  const increment = snapshot ? Math.max(0, shownBytes - Math.max(0, Number(snapshot.usedBytes) || 0)) : shownBytes;
  const valueText = snapshot && increment === 0
    ? (gbNumberFromText(snapshot.usedText) || formatMeasuredGb(shownBytes))
    : formatMeasuredGb(shownBytes);
  const elapsed = billingCycleElapsedSec(nowMs, snapshot?.cycleText || '', billingCycle);
  const sub = usageSubline(valueText, elapsed);
  const label = formatTrafficCardTitle(planGb);

  if (!snapshot) {
    const pending = pendingAction(input);
    return {
      pending: true,
      label,
      valueText,
      showUnit: true,
      percentText: TRAFFIC_CARD_COPY.pending,
      pillTone: 'gray',
      ringPct: 0,
      ringColor: 'transparent',
      meta: pending.meta,
      sub: sub.sub,
      dailyGb: sub.dailyGb,
      shownBytes,
      action: pending.action,
      actionLabel: pending.actionLabel,
    };
  }

  const pct = planBytes > 0 ? clampPercent((shownBytes / planBytes) * 100) : 0;
  return {
    pending: false,
    label,
    valueText,
    showUnit: true,
    percentText: usedPill(pct),
    pillTone: pillTone(pct),
    ...ringFor(pct),
    meta: officialMeta(snapshot),
    sub: sub.sub,
    dailyGb: sub.dailyGb,
    shownBytes,
    action: null,
    actionLabel: '',
  };
}

/** NAT 节点总览流量条。优先宿主机计费 / 官方快照，其次容器网卡，最后待同步。 */
export function resolveNatTrafficView(node, exitInfo, alpine) {
  if (exitInfo?.kind === 'global' && exitInfo.totalBytes > 0) {
    return {
      hasOfficial: true,
      usedText: exitInfo.billedText || fmtBytes(exitInfo.usedBytes),
      totalText: exitInfo.totalText || fmtBytes(exitInfo.totalBytes),
      remainText: exitInfo.remainText || '',
      percent: Math.min(100, Number(exitInfo.percent || 0)),
      sourceLabel: '宿主机原生计费',
      subNote: exitInfo.cycle ? `周期 ${exitInfo.cycle}` : `剩余 ${exitInfo.remainText || '--'}`,
    };
  }
  const snap = node.trafficSnapshot;
  if (snap && snap.totalBytes > 0) {
    const t = fmtSyncedTime(snap.syncedAt);
    return {
      hasOfficial: true,
      usedText: snap.usedText || fmtBytes(snap.usedBytes),
      totalText: snap.totalText || fmtBytes(snap.totalBytes),
      remainText: '',
      percent: Math.min(100, Number(snap.percent || 0)),
      sourceLabel: trafficSourceLabel(snap.source, { subscriptionDistinct: false }),
      subNote: `${snap.cycleText || `${node.monthlyQuotaGB || '--'} GB 配额`}${t ? ` · ${t}` : ''}`,
    };
  }
  const net = alpine?.data?.network;
  if (net && (net.rxBytes > 0 || net.txBytes > 0)) {
    const totalBi = (net.rxBytes || 0) + (net.txBytes || 0);
    const quotaBytes = (node.monthlyQuotaGB || 100) * BYTES_PER_GB;
    const pct = Math.min(100, (totalBi / quotaBytes) * 100);
    return {
      hasOfficial: false,
      usedText: fmtBytes(totalBi),
      totalText: `${node.monthlyQuotaGB || 100} GB`,
      remainText: '',
      percent: Number(pct.toFixed(1)),
      sourceLabel: '容器网卡累计',
      subNote: '点下方「🪞 一键同步官方流量」可静默同步官方账单',
    };
  }
  return {
    hasOfficial: false,
    usedText: '--',
    totalText: `${node.monthlyQuotaGB || '--'} GB`,
    remainText: '',
    percent: 0,
    sourceLabel: '待同步',
    subNote: '点「🪞 一键同步官方流量」静默同步面板官方已用流量',
  };
}
