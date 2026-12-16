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
      if (iface == "" || iface == "lo") next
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
  SRC="$METRICS_V3"
  [ "$STREAM" = "metrics" ] && [ ! -f "$SRC" ] && [ -f "$LEGACY_METRICS" ] && SRC="$LEGACY_METRICS"
  [ "$STREAM" = "probe" ] && SRC="$PROBE_V3"
  NOW_S=$(date +%s)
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
          }
        }
      }
    ' "$SRC"
  fi
  printf '],"nextCursor":null,"complete":true}\n'
}

cmd_daemon() {
  PREV_CPU=$(read_cpu_pair)
  PREV_NET=$(read_net_dev)
  PREV_SNMP=$(read_snmp_tcp)
  SEQ=0
  while :; do
    sleep "$SAMPLE_SEC"
    NOW_S=$(date +%s)
    CUR_CPU=$(read_cpu_pair)
    CUR_NET=$(read_net_dev)
    CUR_SNMP=$(read_snmp_tcp)
    MEM10=$(read_mem_10)
    DF_PAIR=$(read_disk_free_and_pct)
    DF_FREE=$(echo "$DF_PAIR" | awk '{print $1+0}')
    DISK10=$(echo "$DF_PAIR" | awk '{print $2+0}')

    if [ "$DF_FREE" -lt 536870912 ] || [ "$DISK10" -ge 920 ]; then
      PREV_CPU="$CUR_CPU"
      PREV_NET="$CUR_NET"
      PREV_SNMP="$CUR_SNMP"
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
    printf '{"v":3,"t":%s,"w":30,"e":1,"q":%s,"i":0,"d":30000,"x":[%s,%s,%s,%s,%s],"k":[%s,%s,%s,%s,%s,%s,%s,%s]}\n' \
      "$NOW_S" "$SEQ" "$CPU10" "$MEM10" "$DISK10" "$RX_B" "$TX_B" \
      "$OUT_S" "$RET_S" "$RX_P" "$RX_DR" "$RX_ER" "$TX_P" "$TX_DR" "$TX_ER" >> "$METRICS_V3"

    # 若存在已验证投影目标文件，按 60s 偶周期执行轻量 ICMP 探测
    if [ -f "$TARGETS_PROJECTION" ] && [ $((SEQ % 2)) -eq 0 ] && command -v ping >/dev/null 2>&1; then
      CT_R="null"; CU_R="null"; CM_R="null"
      while IFS='	' read -r CAR HOST PROTO TO_S; do
        [ -z "$HOST" ] && continue
        [ "$PROTO" != "icmp" ] && continue
        RES=$(probe_icmp_posix "$HOST" "${TO_S:-1}")
        C_CODE=$(echo "$RES" | awk '{print $1}')
        C_US=$(echo "$RES" | awk '{print $2}')
        CELL="[${C_CODE},${C_US}]"
        case "$CAR" in
          ct) CT_R="$CELL" ;;
          cu) CU_R="$CELL" ;;
          cm) CM_R="$CELL" ;;
        esac
      done < "$TARGETS_PROJECTION"
      if [ "$CT_R" != "null" ] || [ "$CU_R" != "null" ] || [ "$CM_R" != "null" ]; then
        printf '{"v":3,"t":%s,"e":1,"q":%s,"r":"posix","x":[%s,%s,%s]}\n' "$NOW_S" "$SEQ" "$CT_R" "$CU_R" "$CM_R" >> "$PROBE_V3"
      fi
    fi

    # 超 3.5 MiB 自动裁剪保留最近 20000 行
    if [ -f "$METRICS_V3" ] && [ "$(wc -c < "$METRICS_V3" 2>/dev/null | tr -d ' ')" -gt 2400000 ]; then
      tail -n 12000 "$METRICS_V3" > "${METRICS_V3}.tmp" && mv -f "${METRICS_V3}.tmp" "$METRICS_V3"
    fi
    if [ -f "$PROBE_V3" ] && [ "$(wc -c < "$PROBE_V3" 2>/dev/null | tr -d ' ')" -gt 1000000 ]; then
      tail -n 8000 "$PROBE_V3" > "${PROBE_V3}.tmp" && mv -f "${PROBE_V3}.tmp" "$PROBE_V3"
    fi

    printf '{"schema":3,"heartbeatAt":%s,"epoch":1,"metricsSeq":%s}\n' "$NOW_S" "$SEQ" > "${MANIFEST}.tmp" && mv -f "${MANIFEST}.tmp" "$MANIFEST"
    PREV_CPU="$CUR_CPU"
    PREV_NET="$CUR_NET"
    PREV_SNMP="$CUR_SNMP"
  done
}

case "${1:---daemon}" in
  --daemon) cmd_daemon ;;
  --caps) cmd_caps ;;
  --page) cmd_page "${2:-metrics}" "${3:-0}" "${4:-9999999999}" "${5:-0}" "${6:-512}" ;;
  *) echo "Unsupported telemetry alpine command" >&2; exit 2 ;;
esac
