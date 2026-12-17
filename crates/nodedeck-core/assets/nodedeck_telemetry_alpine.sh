#!/bin/sh
# NODEDECK_TELEMETRY_SCHEMA=3
# NodeDeck v3 Zero-Python POSIX/BusyBox Telemetry & Lightweight Probe Helper
set -u
export LC_ALL=C

ROOT_DIR="${NODEDECK_DATA_DIR:-/var/lib/nodedeck}"
V3_DIR="${ROOT_DIR}/v3"
METRICS_V3="${V3_DIR}/metrics_history.jsonl"
PROBE_V3="${V3_DIR}/probe_history.jsonl"
LEGACY_METRICS="${ROOT_DIR}/metrics_history.jsonl"
MANIFEST="${V3_DIR}/manifest.json"
TARGETS_PROJECTION="${V3_DIR}/targets.tsv"
MAX_BYTES=4194304
SAMPLE_SEC=30
CONTROL="${V3_DIR}/control.json"
ACK="${V3_DIR}/ack.json"
RETENTION_DAYS=30
EPOCH=$(date +%s)
SESSION_EPOCH="${EPOCH}-$$"

mkdir -p "$V3_DIR" 2>/dev/null || true
chmod 700 "$ROOT_DIR" "$V3_DIR" 2>/dev/null || true

read_snmp_tcp() {
  awk '
    /^Tcp:/ {
      if (!seen_hdr) {
        seen_hdr = 1
        for (i = 2; i <= NF; i++) idx[$i] = i
      } else {
        o = (idx["OutSegs"] ? $(idx["OutSegs"]) : "")
        r = (idx["RetransSegs"] ? $(idx["RetransSegs"]) : "")
        if (o != "" && r != "") printf "%s %s\n", o, r
        exit
      }
    }
  ' /proc/net/snmp 2>/dev/null
}

read_net_dev() {
  DEF_IF=$(awk 'NR>1 && $2=="00000000" {print $1; exit}' /proc/net/route 2>/dev/null)
  awk -v def_if="$DEF_IF" '
    NR > 2 {
      split($0, a, ":")
      iface = a[1]
      gsub(/^[ \t]+|[ \t]+$/, "", iface)
      if (iface == "" || iface ~ /^(lo|wg|tun|tap|docker|veth|br-|virbr|tailscale|zt|utun|cni|flannel)/) next
      n = split(a[2], f, /[ \t]+/)
      if (f[1] == "") {
        for (i = 1; i < n; i++) f[i] = f[i+1]
        n--
      }
      if (n < 12) next
      tot = f[1] + f[9]
      if (iface == def_if || (!found_def && tot >= best_tot)) {
        best = sprintf("%s %s %s %s %s %s %s %s %s", iface, f[1], f[2], f[3], f[4], f[9], f[10], f[11], f[12])
        best_tot = tot
        if (iface == def_if) found_def = 1
      }
    }
    END { if (best != "") print best }
  ' /proc/net/dev 2>/dev/null
}

# The portable guard is also held by Python writers and remote cleanup.
history_lock() {
  mkdir "${V3_DIR}/.history.guard" 2>/dev/null || return 1
  printf '%s\n' "$$" > "${V3_DIR}/.history.guard/pid"
}
history_unlock() {
  rm -f "${V3_DIR}/.history.guard/pid"
  rmdir "${V3_DIR}/.history.guard"
}

reload_policy_unlocked() {
  POLICY="${ROOT_DIR}/storage_policy.json"
  if [ -f "$POLICY" ]; then
    DAYS=$(sed -n 's/.*"retentionDays"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$POLICY")
    case "$DAYS" in 1|3|7|14|30) RETENTION_DAYS="$DAYS" ;; esac
  fi
  CUTOFF=$(($(date +%s) - RETENTION_DAYS * 86400))
  for HISTORY in "$METRICS_V3" "$PROBE_V3"; do
    [ -f "$HISTORY" ] || continue
    [ ! -L "$HISTORY" ] || return 1
    awk -v cutoff="$CUTOFF" 'match($0,/"t":[0-9]+/) { if (substr($0,RSTART+4,RLENGTH-4)+0 >= cutoff) print }' "$HISTORY" > "${HISTORY}.tmp" && mv -f "${HISTORY}.tmp" "$HISTORY"
  done
}
reload_policy() {
  history_lock || return 0
  reload_policy_unlocked
  history_unlock
}

process_control() {
  [ -f "$CONTROL" ] && [ ! -L "$CONTROL" ] || return 0
  history_lock || return 0
  apply_control
  history_unlock
}

apply_control() {
  REQUEST=$(cat "$CONTROL" 2>/dev/null)
  REQ_ID=$(printf '%s' "$REQUEST" | sed -n 's/.*"reqId"[[:space:]]*:[[:space:]]*"\([a-zA-Z0-9_-]*\)".*/\1/p')
  OP=$(printf '%s' "$REQUEST" | sed -n 's/.*"action"[[:space:]]*:[[:space:]]*"\([a-z_]*\)".*/\1/p')
  EXPIRES=$(printf '%s' "$REQUEST" | sed -n 's/.*"expiresAt"[[:space:]]*:[[:space:]]*\([0-9][0-9.]*\).*/\1/p')
  [ -n "$REQ_ID" ] && [ -n "$EXPIRES" ] || return 0
  NOW_FLOAT=$(date +%s.%N)
  case "$NOW_FLOAT" in *N*) NOW_FLOAT=$(date +%s) ;; esac
  awk -v now="$NOW_FLOAT" -v expires="$EXPIRES" 'BEGIN { exit !(now < expires) }' || return 0
  OLD_REQ=$(sed -n 's/.*"reqId"[[:space:]]*:[[:space:]]*"\([a-zA-Z0-9_-]*\)".*/\1/p' "$ACK" 2>/dev/null)
  [ "$OLD_REQ" != "$REQ_ID" ] || return 0
  case "$OP" in
    rotate_metrics|rotate_probes|rotate_all)
      for HISTORY in "$METRICS_V3" "$PROBE_V3"; do
        [ "$OP" = rotate_metrics ] && [ "$HISTORY" = "$PROBE_V3" ] && continue
        [ "$OP" = rotate_probes ] && [ "$HISTORY" = "$METRICS_V3" ] && continue
        [ ! -L "$HISTORY" ] && [ ! -L "${HISTORY}.bak" ] || return 1
        [ ! -f "$HISTORY" ] || mv -f "$HISTORY" "${HISTORY}.bak" || return 1
        : > "$HISTORY" || return 1
        chmod 600 "$HISTORY"
      done
      ;;
    reload_policy) reload_policy_unlocked || return 1 ;;
    *) return 1 ;;
  esac
  printf '{"reqId":"%s","ts":%s,"applied":true}\n' "$REQ_ID" "$(date +%s)" > "${ACK}.tmp" && mv -f "${ACK}.tmp" "$ACK"
  rm -f "$CONTROL"
}

wait_for_slot() {
  NEXT_SLOT=$((($(date +%s) / SAMPLE_SEC + 1) * SAMPLE_SEC))
  while [ "$(date +%s)" -lt "$NEXT_SLOT" ]; do
    process_control
    if [ "${RELOAD_DUE:-0}" = 1 ]; then reload_policy; RELOAD_DUE=0; fi
    sleep 0.1
  done
}

read_cpu_pair() {
  awk 'NR==1 && $1=="cpu" {
    tot = $2+$3+$4+$5+$6+$7+$8+$9
    idle = $5+$6
    printf "%.0f %.0f\n", tot, idle
    exit
  }' /proc/stat 2>/dev/null
}

read_mem_10() {
  awk '
    /^MemTotal:/ { t = $2 }
    /^MemAvailable:/ { a = $2; has_a = 1 }
    /^MemFree:/ { f = $2 }
    END {
      if (t > 0) {
        av = has_a ? a : f
        p = (t - av) * 1000.0 / t
        if (p < 0) p = 0
        if (p > 1000) p = 1000
        printf "%.0f\n", p
      } else {
        print "null"
      }
    }
  ' /proc/meminfo 2>/dev/null
}

read_disk_free_and_pct() {
  df -Pk "$ROOT_DIR" 2>/dev/null | awk 'NR==2 {
    tot = $2 * 1024
    used = $3 * 1024
    free = $4 * 1024
    pct = (tot > 0) ? (used * 1000.0 / tot) : 0
    printf "%.0f %.0f\n", free, pct
  }'
}

probe_icmp_posix() {
  HOST="$1"
  TO_SEC="${2:-1}"
  OUT=$(ping -n -c 1 -s 16 -W "$TO_SEC" "$HOST" 2>&1)
  RC=$?
  if printf '%s' "$OUT" | grep -qiE 'operation not permitted|permission denied'; then
    echo "5 null"
    return
  fi
  if [ "$RC" -eq 0 ]; then
    if printf '%s' "$OUT" | grep -qi 'time<'; then
      echo "10 null"
      return
    fi
    RTT_US=$(printf '%s\n' "$OUT" | awk '{
      if (match($0, /time=[0-9]+(\.[0-9]+)?/)) {
        s = substr($0, RSTART+5, RLENGTH-5)
        printf "%.0f", (s + 0) * 1000
        exit
      }
    }')
    if [ -n "$RTT_US" ]; then
      echo "0 $RTT_US"
    else
      echo "9 null"
    fi
  else
    echo "1 null"
  fi
}

cmd_caps() {
  SUP="none"
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
    SUP="systemd"
  elif command -v rc-service >/dev/null 2>&1; then
    SUP="openrc"
  fi
  METHODS='[]'
  if command -v ping >/dev/null 2>&1; then
    METHODS='["icmp"]'
  fi
  USED=0
  [ -f "$METRICS_V3" ] && USED=$((USED + $(wc -c < "$METRICS_V3" 2>/dev/null | tr -d ' ')))
  [ -f "$PROBE_V3" ] && USED=$((USED + $(wc -c < "$PROBE_V3" 2>/dev/null | tr -d ' ')))
  DF_PAIR=$(read_disk_free_and_pct)
  DF_FREE=$(echo "$DF_PAIR" | awk '{print $1+0}')
  DF_PCT10=$(echo "$DF_PAIR" | awk '{print $2+0}')
  DF_PCT=$(awk -v p="$DF_PCT10" 'BEGIN{printf "%.1f", p/10.0}')
  HB=$(date +%s)
  printf '{"schema":3,"transport":"posix","supervisor":"%s","methods":%s,"features":["telemetry30s","kernelSnmp","pagedHistory","quota4MiB"],"lastHeartbeatAtMs":%s000,"usedBytes":%s,"maxBytes":%s,"diskFreeBytes":%s,"diskUsedPct":%s,"lowDiskGuard":false}\n' \
    "$SUP" "$METHODS" "$HB" "$USED" "$MAX_BYTES" "$DF_FREE" "$DF_PCT"
}

cmd_page() {
  STREAM="$1"
  FROM_S="$2"
  TO_S="$3"
  CURSOR="${4:-0}"
  MAX_R="${5:-512}"
  LOOKBACK="${6:-0}"
  case "$STREAM" in metrics|probe) ;; *) return 2 ;; esac
  for NUMBER in "$FROM_S" "$TO_S" "$CURSOR" "$MAX_R" "$LOOKBACK"; do
    case "$NUMBER" in ''|*[!0-9]*) return 2 ;; esac
  done
  [ "$MAX_R" -gt 0 ] && [ "$MAX_R" -le 512 ] || MAX_R=512
  SRC="$METRICS_V3"
  [ "$STREAM" = "metrics" ] && [ ! -f "$SRC" ] && [ -f "$LEGACY_METRICS" ] && SRC="$LEGACY_METRICS"
  [ "$STREAM" = "probe" ] && SRC="$PROBE_V3"
  NOW_S=$(date +%s)
  if [ "$LOOKBACK" -gt 0 ]; then
    FROM_S=$((NOW_S - LOOKBACK))
    TO_S=$((NOW_S + 5))
  fi
  printf '{"schema":3,"serverNowMs":%s000,"rows":[' "$NOW_S"
  if [ -f "$SRC" ]; then
    awk -v from="$FROM_S" -v to="$TO_S" -v cur="$CURSOR" -v lim="$MAX_R" '
      NR > cur {
        if (match($0, /"t":[0-9]+/)) {
          ts = substr($0, RSTART+4, RLENGTH-4) + 0
          if (ts >= from && ts <= to) {
            if (cnt >= lim) { more = 1; exit }
            if (cnt > 0) printf ","
            printf "%s", $0
            cnt++
            last = NR
          }
        }
      }
      END {
        if (more) printf "],\"nextCursor\":%d,\"complete\":false}\n", last
        else printf "],\"nextCursor\":null,\"complete\":true}\n"
      }
    ' "$SRC"
  else
    printf '],"nextCursor":null,"complete":true}\n'
  fi
}

cmd_daemon() {
  if ! mkdir "${V3_DIR}/daemon.lock" 2>/dev/null; then
    OWNER=$(cat "${V3_DIR}/daemon.lock/pid" 2>/dev/null || echo 0)
    if [ "$OWNER" -gt 0 ] && kill -0 "$OWNER" 2>/dev/null; then
      echo 'Telemetry daemon already running' >&2
      return 1
    fi
    rm -f "${V3_DIR}/daemon.lock/pid"
    rmdir "${V3_DIR}/daemon.lock" 2>/dev/null && mkdir "${V3_DIR}/daemon.lock" || return 1
  fi
  printf '%s\n' "$$" > "${V3_DIR}/daemon.lock/pid"
  for GUARD in "${V3_DIR}/.history.guard" "${V3_DIR}/control.lock"; do
    [ -d "$GUARD" ] && [ ! -L "$GUARD" ] || continue
    OWNER=$(cat "$GUARD/pid" 2>/dev/null)
    case "$OWNER" in ''|*[!0-9]*) continue ;; esac
    if ! kill -0 "$OWNER" 2>/dev/null; then
      rm -f "$GUARD/pid"
      rmdir "$GUARD" 2>/dev/null || true
    fi
  done
  PREV_CPU=$(read_cpu_pair)
  PREV_NET=$(read_net_dev)
  PREV_SNMP=$(read_snmp_tcp)
  PREV_MONO=$(awk '{print $1}' /proc/uptime)
  SEQ=0
  CT_SEQ=0; CU_SEQ=0; CM_SEQ=0
  printf '%s\n' "$$" > "${V3_DIR}/daemon.pid"
  trap 'exit 0' INT TERM
  trap ':' USR1
  RELOAD_DUE=0
  trap 'RELOAD_DUE=1' HUP
  trap '[ "$(cat "${V3_DIR}/.history.guard/pid" 2>/dev/null)" != "$$" ] || history_unlock; rm -f "${V3_DIR}/daemon.pid" "${V3_DIR}/daemon.lock/pid"; rmdir "${V3_DIR}/daemon.lock"' EXIT
  printf '{"schema":3,"controlVersion":1,"intervalSec":30}\n' > "${MANIFEST}.tmp" && mv -f "${MANIFEST}.tmp" "$MANIFEST"
  reload_policy
  while :; do
    wait_for_slot
    process_control
    NOW_S=$(($(date +%s) / SAMPLE_SEC * SAMPLE_SEC))
    CUR_CPU=$(read_cpu_pair)
    CUR_NET=$(read_net_dev)
    CUR_SNMP=$(read_snmp_tcp)
    MONOTONIC=$(awk '{print $1}' /proc/uptime)
    DELTA_MS=$(awk -v p="$PREV_MONO" -v c="$MONOTONIC" 'BEGIN {printf "%.0f", (c-p)*1000}')
    MEM10=$(read_mem_10)
    DF_PAIR=$(read_disk_free_and_pct)
    DF_FREE=$(echo "$DF_PAIR" | awk '{print $1+0}')
    DISK10=$(echo "$DF_PAIR" | awk '{print $2+0}')

    if [ "$DF_FREE" -lt 536870912 ] || [ "$DISK10" -ge 920 ]; then
      PREV_CPU="$CUR_CPU"
      PREV_NET="$CUR_NET"
      PREV_SNMP="$CUR_SNMP"
      PREV_MONO="$MONOTONIC"
      continue
    fi

    CPU10=$(awk -v p="$PREV_CPU" -v c="$CUR_CPU" 'BEGIN{
      split(p, pa, " "); split(c, ca, " ");
      dt = (ca[1]+0) - (pa[1]+0); di = (ca[2]+0) - (pa[2]+0);
      if (dt > 0) { v = (dt - di) * 1000.0 / dt; if (v < 0) v = 0; if (v > 1000) v = 1000; printf "%.0f", v }
      else print "null"
    }')
    NET_D=$(awk -v p="$PREV_NET" -v c="$CUR_NET" 'BEGIN{
      split(p, pa, " "); split(c, ca, " ");
      if (pa[1] != "" && pa[1] == ca[1]) {
        rxb = (ca[2]+0 >= pa[2]+0) ? sprintf("%.0f", (ca[2]+0)-(pa[2]+0)) : "null"
        txb = (ca[6]+0 >= pa[6]+0) ? sprintf("%.0f", (ca[6]+0)-(pa[6]+0)) : "null"
        rxp = (ca[3]+0 >= pa[3]+0) ? sprintf("%.0f", (ca[3]+0)-(pa[3]+0)) : "null"
        rxd = (ca[5]+0 >= pa[5]+0) ? sprintf("%.0f", (ca[5]+0)-(pa[5]+0)) : "null"
        rxe = (ca[4]+0 >= pa[4]+0) ? sprintf("%.0f", (ca[4]+0)-(pa[4]+0)) : "null"
        txp = (ca[7]+0 >= pa[7]+0) ? sprintf("%.0f", (ca[7]+0)-(pa[7]+0)) : "null"
        txd = (ca[9]+0 >= pa[9]+0) ? sprintf("%.0f", (ca[9]+0)-(pa[9]+0)) : "null"
        txe = (ca[8]+0 >= pa[8]+0) ? sprintf("%.0f", (ca[8]+0)-(pa[8]+0)) : "null"
        printf "%s %s %s %s %s %s %s %s", rxb, txb, rxp, rxd, rxe, txp, txd, txe
      } else {
        print "null null null null null null null null"
      }
    }')
    SNMP_D=$(awk -v p="$PREV_SNMP" -v c="$CUR_SNMP" 'BEGIN{
      split(p, pa, " "); split(c, ca, " ");
      if (pa[1] != "" && ca[1] != "") {
        os = (ca[1]+0 >= pa[1]+0) ? sprintf("%.0f", (ca[1]+0)-(pa[1]+0)) : "null"
        rs = (ca[2]+0 >= pa[2]+0) ? sprintf("%.0f", (ca[2]+0)-(pa[2]+0)) : "null"
        printf "%s %s", os, rs
      } else print "null null"
    }')

    RX_B=$(echo "$NET_D" | awk '{print $1}')
    TX_B=$(echo "$NET_D" | awk '{print $2}')
    RX_P=$(echo "$NET_D" | awk '{print $3}')
    RX_DR=$(echo "$NET_D" | awk '{print $4}')
    RX_ER=$(echo "$NET_D" | awk '{print $5}')
    TX_P=$(echo "$NET_D" | awk '{print $6}')
    TX_DR=$(echo "$NET_D" | awk '{print $7}')
    TX_ER=$(echo "$NET_D" | awk '{print $8}')
    OUT_S=$(echo "$SNMP_D" | awk '{print $1}')
    RET_S=$(echo "$SNMP_D" | awk '{print $2}')

    SEQ=$((SEQ + 1))
    IFACE=$(printf '%s' "$CUR_NET" | awk '{print $1}')
    process_control
    if ! history_lock; then continue; fi
    printf '{"v":3,"t":%s,"w":30,"e":%s,"q":%s,"i":0,"d":%s,"iface":"%s","agentEpoch":"%s","monotonicSec":%s,"serverTimeSec":%s,"x":[%s,%s,%s,%s,%s],"k":[%s,%s,%s,%s,%s,%s,%s,%s]}\n' \
      "$NOW_S" "$EPOCH" "$SEQ" "$DELTA_MS" "$IFACE" "$SESSION_EPOCH" "$MONOTONIC" "$NOW_S" "$CPU10" "$MEM10" "$DISK10" "$RX_B" "$TX_B" \
      "$OUT_S" "$RET_S" "$RX_P" "$RX_DR" "$RX_ER" "$TX_P" "$TX_DR" "$TX_ER" >> "$METRICS_V3"

    history_unlock
    # Never hold the writer lock across a network timeout.
    CT_R="null"; CU_R="null"; CM_R="null"
    # 若存在已验证投影目标文件，按 60s 偶周期执行轻量 ICMP 探测
    if [ -f "$TARGETS_PROJECTION" ] && [ $((SEQ % 2)) -eq 0 ] && command -v ping >/dev/null 2>&1; then
      PROJECTION=$(cat "$TARGETS_PROJECTION")
      TARGET_REV=$(printf '%s' "$PROJECTION" | cksum | awk '{print "posix-"$1"-"$2}')
      CT_Q="null"; CU_Q="null"; CM_Q="null"
      while IFS='	' read -r CAR HOST PROTO TO_S; do
        [ -z "$HOST" ] && continue
        [ "$PROTO" != "icmp" ] && continue
        process_control
        RES=$(probe_icmp_posix "$HOST" "${TO_S:-1}")
        C_CODE=$(echo "$RES" | awk '{print $1}')
        C_US=$(echo "$RES" | awk '{print $2}')
        CELL="[${C_CODE},${C_US}]"
        case "$CAR" in
          ct) CT_R="$CELL"; CT_SEQ=$((CT_SEQ + 1)); CT_Q="$CT_SEQ" ;;
          cu) CU_R="$CELL"; CU_SEQ=$((CU_SEQ + 1)); CU_Q="$CU_SEQ" ;;
          cm) CM_R="$CELL"; CM_SEQ=$((CM_SEQ + 1)); CM_Q="$CM_SEQ" ;;
        esac
      done <<NODEDECK_TARGETS
$PROJECTION
NODEDECK_TARGETS
    fi

    process_control
    if ! history_lock; then continue; fi
    if [ "$CT_R" != "null" ] || [ "$CU_R" != "null" ] || [ "$CM_R" != "null" ]; then
      printf '{"v":3,"t":%s,"e":%s,"q":%s,"r":"%s","carrierSeq":[%s,%s,%s],"sessionEpoch":"%s","x":[%s,%s,%s]}\n' "$NOW_S" "$EPOCH" "$SEQ" "$TARGET_REV" "$CT_Q" "$CU_Q" "$CM_Q" "$SESSION_EPOCH" "$CT_R" "$CU_R" "$CM_R" >> "$PROBE_V3"
    fi

    # Bound by bytes as metadata grows, discarding the possibly partial first line.
    if [ -f "$METRICS_V3" ] && [ "$(wc -c < "$METRICS_V3" 2>/dev/null | tr -d ' ')" -gt 2400000 ]; then
      tail -c 2400000 "$METRICS_V3" | sed '1d' > "${METRICS_V3}.tmp" && mv -f "${METRICS_V3}.tmp" "$METRICS_V3"
    fi
    if [ -f "$PROBE_V3" ] && [ "$(wc -c < "$PROBE_V3" 2>/dev/null | tr -d ' ')" -gt 1000000 ]; then
      tail -c 1000000 "$PROBE_V3" | sed '1d' > "${PROBE_V3}.tmp" && mv -f "${PROBE_V3}.tmp" "$PROBE_V3"
    fi

    printf '{"schema":3,"controlVersion":1,"intervalSec":30,"heartbeatAt":%s,"epoch":%s,"sessionEpoch":"%s","metricsSeq":%s}\n' "$NOW_S" "$EPOCH" "$SESSION_EPOCH" "$SEQ" > "${MANIFEST}.tmp" && mv -f "${MANIFEST}.tmp" "$MANIFEST"
    history_unlock
    PREV_CPU="$CUR_CPU"
    PREV_NET="$CUR_NET"
    PREV_SNMP="$CUR_SNMP"
    PREV_MONO="$MONOTONIC"
  done
}

case "${1:---daemon}" in
  --daemon) cmd_daemon ;;
  --caps) cmd_caps ;;
  --page) cmd_page "${2:-metrics}" "${3:-0}" "${4:-9999999999}" "${5:-0}" "${6:-512}" "${7:-0}" ;;
  *) echo "Unsupported telemetry alpine command" >&2; exit 2 ;;
esac
