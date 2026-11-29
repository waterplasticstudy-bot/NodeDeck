/**
 * 流量展示共享视图。
 * 主 VPS 总览只读开机后的网卡 rx+tx。
 * NAT 总览的 resolveNatTrafficView 仍优先官方 / 宿主机快照，输出保持不变。
 */

import {
  BYTES_PER_GB,
  DAILY_AVG_MIN_ELAPSED_SEC,
  DEFAULT_MONTHLY_QUOTA_GB,
  HEALTH_THRESHOLDS,
  TRAFFIC_CARD_COPY,
  TRAFFIC_FINE_UNIT_GB,
  TRAFFIC_SOURCE_LABELS,
} from '../constants/ui-constants.js';
import { fmtBytes, fmtSyncedTime } from './format.js';

const BYTES_PER_MB = 1024 ** 2;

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

/** 小数位逐级加长，避免非零数字被收成 0.0。 */
function formatNonZero(value, minDigits = 1) {
  const start = Math.max(0, minDigits);
  for (let digits = start; digits <= 4; digits += 1) {
    const text = value.toFixed(digits);
    if (Number(text) > 0) return text;
  }
  return value.toPrecision(2);
}

/** 不足 0.1 GB 时用 MB；0 显示为 0 MB。 */
export function formatBootTrafficAmount(bytes) {
  const amount = Math.max(0, Number(bytes) || 0);
  if (amount <= 0) return { text: '0', unit: 'MB' };
  if (amount < TRAFFIC_FINE_UNIT_GB * BYTES_PER_GB) {
    return { text: formatNonZero(amount / BYTES_PER_MB), unit: 'MB' };
  }
  return { text: formatNonZero(amount / BYTES_PER_GB, 1), unit: 'GB' };
}

function bootPercent(bytes, quotaGb) {
  const quota = Number(quotaGb) > 0 ? Number(quotaGb) : DEFAULT_MONTHLY_QUOTA_GB;
  const pct = (Math.max(0, Number(bytes) || 0) / (quota * BYTES_PER_GB)) * 100;
  const clamped = Math.min(100, Math.max(0, pct));
  if (bytes > 0 && pct.toFixed(1) === '0.0') {
    return {
      percentText: TRAFFIC_CARD_COPY.belowTenthPercent,
      ringPct: 0,
      ringColor: 'transparent',
      pillTone: 'green',
    };
  }
  const warn = clamped >= HEALTH_THRESHOLDS.trafficWarnPct;
  const roundedZero = clamped.toFixed(1) === '0.0';
  return {
    percentText: `${TRAFFIC_CARD_COPY.usedPrefix} ${clamped.toFixed(1)}%`,
    ringPct: roundedZero ? 0 : clamped,
    ringColor: roundedZero ? 'transparent' : (warn ? 'var(--orange)' : 'var(--green)'),
    pillTone: warn ? 'orange' : 'green',
  };
}

function bootSubline(totalBytes, uptimeSec) {
  const uni = formatBootTrafficAmount(totalBytes / 2);
  let sub = `${TRAFFIC_CARD_COPY.uniAbout} ${uni.text} ${uni.unit}`;
  let dailyText = null;
  if (uptimeSec >= DAILY_AVG_MIN_ELAPSED_SEC) {
    const days = uptimeSec / 86400;
    if (days > 0) {
      const daily = formatBootTrafficAmount((totalBytes / 2) / days);
      dailyText = `${daily.text} ${daily.unit}`;
      sub += ` · ${TRAFFIC_CARD_COPY.dailyAvg} ${dailyText}`;
    }
  }
  return { sub, dailyText };
}

/**
 * 主 VPS 流量卡只有开机这一面。
 * 数值是本次开机后的 rx+tx。月配额只用来画环和百分比。
 * 官方快照、周期账本、vnstat 与锚点即使传进来也不参与计算。
 */
export function buildVpsTrafficCard(input = {}) {
  const rx = Math.max(0, Number(input.rxBytes) || 0);
  const tx = Math.max(0, Number(input.txBytes) || 0);
  const bytes = rx + tx;
  const uptimeSec = Math.max(0, Number(input.uptimeSec) || 0);
  const amount = formatBootTrafficAmount(bytes);
  const percent = bootPercent(bytes, input.monthlyQuotaGB);
  const sub = bootSubline(bytes, uptimeSec);
  return {
    label: TRAFFIC_CARD_COPY.bootTitle,
    valueText: amount.text,
    unit: amount.unit,
    showUnit: true,
    percentText: percent.percentText,
    pillTone: percent.pillTone,
    ringPct: percent.ringPct,
    ringColor: percent.ringColor,
    meta: '',
    sub: sub.sub,
    dailyText: sub.dailyText,
    bytes,
    uptimeSec,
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
