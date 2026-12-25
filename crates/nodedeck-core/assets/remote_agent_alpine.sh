#!/bin/sh
# NodeDeck Alpine / 轻量 NAT 零依赖 POSIX 采集、配置原子变更与宿主机多出口运维脚本（零远端落盘）
ACTION="${1:-overview}"
SB_CFG="${2:-/usr/local/etc/sing-box/config.json}"
EXTRA="${3:-}"
API_OVERRIDE="${4:-}"
HOST_EXIT_API="${API_OVERRIDE:-http://10.10.0.1:19090/v1}"
ROOT_DIR="${NODEDECK_DATA_DIR:-/var/lib/nodedeck}"
V3_DIR="${ROOT_DIR}/v3"

# v2.2 health is computed without invoking sing-box or a heavy journal query.
storage_health() {
  NOW=$(date +%s)
  V3_ACTIVE=false
  if [ -f "${V3_DIR}/daemon.pid" ] && kill -0 "$(cat "${V3_DIR}/daemon.pid")" 2>/dev/null; then
    V3_ACTIVE=true
  elif command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] && systemctl is-active --quiet nodedeck-telemetry 2>/dev/null; then
    V3_ACTIVE=true
  elif command -v rc-service >/dev/null 2>&1 && rc-service nodedeck-telemetry status >/dev/null 2>&1; then
    V3_ACTIVE=true
  fi
  V2_ACTIVE=false
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] && systemctl is-active --quiet nodedeck-ledger 2>/dev/null; then
    V2_ACTIVE=true
  elif command -v rc-service >/dev/null 2>&1 && rc-service nodedeck-ledger status >/dev/null 2>&1; then
    V2_ACTIVE=true
  fi
  V3_METRICS=0; V3_PROBES=0; V2_LEDGER=0; V2_METRICS=0; LAST_WRITE=0
  for FILE in "${V3_DIR}/metrics_history.jsonl" "${V3_DIR}/probe_history.jsonl"; do
    [ -f "$FILE" ] || continue
    BYTES=$(wc -c < "$FILE" | tr -d ' ')
    [ "$FILE" = "${V3_DIR}/metrics_history.jsonl" ] && V3_METRICS="$BYTES" || V3_PROBES="$BYTES"
    [ "$BYTES" -gt 0 ] || continue
    MTIME=$(stat -c %Y "$FILE" 2>/dev/null || echo 0)
    [ "$MTIME" -le "$LAST_WRITE" ] || LAST_WRITE="$MTIME"
  done
  for FILE in "${ROOT_DIR}/traffic_ledger.json" "${SB_DIR}/traffic_ledger.json"; do
    [ -f "$FILE" ] || continue
    V2_LEDGER=$(wc -c < "$FILE" | tr -d ' ')
    break
  done
  for FILE in "${ROOT_DIR}/metrics_history.jsonl" "${SB_DIR}/metrics_history.jsonl"; do
    [ -f "$FILE" ] || continue
    V2_METRICS=$(wc -c < "$FILE" | tr -d ' ')
    break
  done
  AGE=null; GUARD=none; STATUS=inactive; MESSAGE='未开历史'
  [ "$LAST_WRITE" -le 0 ] || AGE=$((NOW - LAST_WRITE))
  INTERVAL=$(sed -n 's/.*"intervalSec"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$V3_DIR/manifest.json" 2>/dev/null)
  [ "$INTERVAL" -gt 0 ] 2>/dev/null || INTERVAL=60
  if [ "$V3_ACTIVE" = true ]; then
    GUARD=v3_zombie; STATUS=stale; MESSAGE='v3 守护 · 写入异常'
    if [ "$AGE" != null ] && [ "$AGE" -le $((3 * INTERVAL)) ]; then
      GUARD=v3_healthy; STATUS=ok; MESSAGE='v3 守护 · 历史正常'
    fi
  elif [ "$V2_ACTIVE" = true ]; then
    GUARD=v2_only; STATUS=ok; MESSAGE='v2 历史 · 可升级 v3'
  fi
  RETENTION=30
  [ ! -f "${ROOT_DIR}/storage_policy.json" ] || RETENTION=$(sed -n 's/.*"retentionDays"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' "${ROOT_DIR}/storage_policy.json")
  [ -n "$RETENTION" ] || RETENTION=30
  DAEMON_ACK=null
  if [ -f "$V3_DIR/ack.json" ]; then
    DAEMON_ACK=$(sed -n 's/.*"applied"[[:space:]]*:[[:space:]]*\(true\|false\).*/\1/p' "$V3_DIR/ack.json")
    [ -n "$DAEMON_ACK" ] || DAEMON_ACK=null
  fi
  TOTAL=$((V3_METRICS + V3_PROBES + V2_LEDGER + V2_METRICS))
  printf '{"guard":"%s","guardStatus":"%s","guardMessage":"%s","totalBytes":%s,"usedBytes":%s,"maxBytes":4194304,"v3MetricsBytes":%s,"v3ProbeBytes":%s,"v2LedgerBytes":%s,"metricsBytes":%s,"ledgerBytes":%s,"lastWriteAgeSec":%s,"retentionDays":%s,"v3Active":%s,"ledgerActive":%s,"v2LedgerInstalled":%s,"daemonAck":%s,"dbBytes":%s,"v2MetricsBytes":%s}' \
    "$GUARD" "$STATUS" "$MESSAGE" "$TOTAL" "$TOTAL" "$V3_METRICS" "$V3_PROBES" "$V2_LEDGER" "$((V2_METRICS + V3_METRICS))" "$V2_LEDGER" "$AGE" "$RETENTION" "$V3_ACTIVE" "$V2_ACTIVE" "$V2_ACTIVE" "$DAEMON_ACK" "$V2_LEDGER" "$V2_METRICS"
}

# Shared by both daemon implementations and the RPC fallback.
history_lock() {
  mkdir "${V3_DIR}/.history.guard" 2>/dev/null || return 1
  printf '%s\n' "$$" > "${V3_DIR}/.history.guard/pid"
}
history_unlock() {
  rm -f "${V3_DIR}/.history.guard/pid"
  rmdir "${V3_DIR}/.history.guard"
}

rotate_v3_history() {
  OP="$1"
  if [ ! -f "$V3_DIR/manifest.json" ] && [ ! -f "$V3_DIR/daemon.pid" ] &&
      [ ! -f "$V3_DIR/metrics_history.jsonl" ] && [ ! -f "$V3_DIR/probe_history.jsonl" ]; then
    return 0
  fi
  REQUEST_ID="$(date +%s)-$$"
  # Use sub-second time where supported by the remote date implementation.
  NOW_FLOAT=$(date +%s.%N)
  case "$NOW_FLOAT" in *N*) NOW_FLOAT=$(date +%s) ;; esac
  EXPIRES=$(awk -v now="$NOW_FLOAT" 'BEGIN {printf "%.3f",now+1.2}')
  printf '{"reqId":"%s","action":"%s","expiresAt":%s}\n' "$REQUEST_ID" "$OP" "$EXPIRES" > "${V3_DIR}/control.json.tmp" && mv -f "${V3_DIR}/control.json.tmp" "${V3_DIR}/control.json"
  # Legacy Python processes have no SIGUSR1 handler. Polling is sufficient
  # until a manifest explicitly advertises the shared control protocol.
  if grep -q '"controlVersion"[[:space:]]*:[[:space:]]*1' "${V3_DIR}/manifest.json" 2>/dev/null; then
    if [ -f "${V3_DIR}/daemon.pid" ]; then
      kill -USR1 "$(cat "${V3_DIR}/daemon.pid")" 2>/dev/null || true
    elif command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
      systemctl kill --kill-who=main -s USR1 nodedeck-telemetry 2>/dev/null || true
    fi
  fi
  APPLIED=false; TRY=0; FREED=0
  while [ "$TRY" -lt 12 ]; do
    ACK_ID=$(sed -n 's/.*"reqId"[[:space:]]*:[[:space:]]*"\([a-zA-Z0-9_-]*\)".*/\1/p' "${V3_DIR}/ack.json" 2>/dev/null)
    if [ "$ACK_ID" = "$REQUEST_ID" ] && grep -q '"applied"[[:space:]]*:[[:space:]]*true' "${V3_DIR}/ack.json"; then
      APPLIED=true
      break
    fi
    sleep 0.1
    TRY=$((TRY + 1))
  done
  # Lock before withdrawing a request or touching a history inode. A busy
  # writer remains pending; the expiry prevents later reapplication.
  LOCKED=false; LOCK_TRY=0
  while [ "$LOCK_TRY" -lt 12 ]; do
    if history_lock; then LOCKED=true; break; fi
    sleep 0.025
    LOCK_TRY=$((LOCK_TRY + 1))
  done
  if [ "$LOCKED" = true ]; then
    rm -f "${V3_DIR}/control.json"
    ACK_ID=$(sed -n 's/.*"reqId"[[:space:]]*:[[:space:]]*"\([a-zA-Z0-9_-]*\)".*/\1/p' "${V3_DIR}/ack.json" 2>/dev/null)
    if [ "$ACK_ID" = "$REQUEST_ID" ] && grep -q '"applied"[[:space:]]*:[[:space:]]*true' "$V3_DIR/ack.json"; then APPLIED=true; fi
    for FILE in "${V3_DIR}/metrics_history.jsonl" "${V3_DIR}/probe_history.jsonl"; do
      [ "$OP" = rotate_metrics ] && [ "$FILE" = "${V3_DIR}/probe_history.jsonl" ] && continue
      [ "$OP" = rotate_probes ] && [ "$FILE" = "${V3_DIR}/metrics_history.jsonl" ] && continue
      [ "$OP" = reload_policy ] && continue
      [ ! -L "$FILE" ] && [ ! -L "${FILE}.bak" ] || { history_unlock; return 1; }
      if [ "$APPLIED" = true ]; then
        if [ -f "${FILE}.bak" ]; then
          FREED=$((FREED + $(wc -c < "${FILE}.bak" | tr -d ' ')))
          rm -f "${FILE}.bak"
        fi
      elif [ -f "$FILE" ] && [ "$(stat -c %h "$FILE")" = 1 ]; then
        : > "$FILE"
      fi
    done
    history_unlock
  else
    APPLIED=false
  fi
}

find_sb_bin() {
  for p in /usr/local/bin/sing-box /usr/bin/sing-box /root/sing-box; do
    if [ -x "$p" ]; then echo "$p"; return 0; fi
  done
  command -v sing-box 2>/dev/null || echo ""
}

resolve_sb_cfg() {
  if [ -f "$1" ]; then echo "$1"; return 0; fi
  for p in /usr/local/etc/sing-box/config.json /etc/sing-box/config.json; do
    if [ -f "$p" ]; then echo "$p"; return 0; fi
  done
  echo "$1"
}

http_get() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsS --max-time "${2:-20}" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO- -T "${2:-20}" "$1"
  else
    echo "ERROR: 容器缺少 curl/wget" >&2
    return 1
  fi
}

restart_sb() {
  if command -v rc-service >/dev/null 2>&1 && (rc-service -e sing-box >/dev/null 2>&1 || [ -x /etc/init.d/sing-box ]); then
    rc-service sing-box restart
  elif command -v systemctl >/dev/null 2>&1; then
    systemctl restart sing-box
  else
    echo "未检测到 OpenRC/systemd sing-box 服务，请通过官方 Web 终端手动重启" >&2
    return 1
  fi
}

check_sb_cfg() {
  SB_BIN=$(find_sb_bin)
  [ -z "$SB_BIN" ] && echo "ERROR: 未找到 sing-box 可执行文件" >&2 && return 1
  RELAY_CFG="$(dirname "$SB_CFG")/relay.json"
  set -- check -c "$1"
  if [ -f "$RELAY_CFG" ]; then set -- "$@" -c "$RELAY_CFG"; fi
  # 解析失败时核心可能输出原始字段，诊断和恢复都只返回明确的校验状态。
  "$SB_BIN" "$@" >/dev/null 2>&1 || { echo "ERROR: sing-box 配置校验失败" >&2; return 1; }
}

SB_CFG=$(resolve_sb_cfg "$SB_CFG")
SB_DIR=$(dirname "$SB_CFG")

if [ "$ACTION" = "overview" ]; then
  OS_NAME=$(grep -m1 '^PRETTY_NAME=' /etc/os-release 2>/dev/null | cut -d= -f2- | tr -d '"')
  [ -z "$OS_NAME" ] && OS_NAME="Alpine Linux"
  KERNEL=$(uname -r 2>/dev/null || echo "unknown")
  UPTIME_SEC=$(awk '{print int($1)}' /proc/uptime 2>/dev/null || echo 0)
  LOAD=$(awk '{print $1" "$2" "$3}' /proc/loadavg 2>/dev/null || echo "0 0 0")

  CPU_SOURCE=jiffies
  if [ -f "${V3_DIR}/metrics_history.jsonl" ]; then
    HISTORY_CPU=$(tail -n 1 "${V3_DIR}/metrics_history.jsonl" | awk -v now="$(date +%s)" '
      match($0,/"t":[0-9]+/) {
        timestamp=substr($0,RSTART+4,RLENGTH-4)+0
        if (timestamp < now-90 || timestamp > now+5) exit
        if (match($0,/"x":\[[0-9]+/)) {
          value=substr($0,RSTART+5,RLENGTH-5)/10
          if (value >= 0 && value <= 100) printf "%.1f", value
        }
      }')
    if [ -n "$HISTORY_CPU" ]; then CPU_PCT="$HISTORY_CPU"; CPU_SOURCE=history; fi
  fi
  if [ "$CPU_SOURCE" != history ]; then
    CPU1=$(awk '/^cpu / {print $5+$6, $2+$3+$4+$5+$6+$7+$8+$9}' /proc/stat)
    sleep 0.20
    CPU2=$(awk '/^cpu / {print $5+$6, $2+$3+$4+$5+$6+$7+$8+$9}' /proc/stat)
    CPU_PCT=$(awk -v c1="$CPU1" -v c2="$CPU2" 'BEGIN {
      split(c1,a," "); split(c2,b," ");
      dt = b[2] - a[2]; if (dt <= 0) { print "null"; exit }
      di = b[1] - a[1];
      value=100.0 * (1.0 - di / dt)
      if (value < 0) value=0
      if (value > 100) value=100
      printf "%.1f", value
    }')
  fi

  MEM_LINE=$(awk '
    /^MemTotal:/ {t=$2}
    /^MemAvailable:/ {a=$2}
    /^MemFree:/ {f=$2}
    END { if (!a) a=f; u=t-a; if (u<0) u=0; printf "%d %d", t*1024, u*1024 }
  ' /proc/meminfo)
  MEM_TOTAL=$(echo "$MEM_LINE" | awk '{print $1}')
  MEM_USED=$(echo "$MEM_LINE" | awk '{print $2}')

  DISK_LINE=$(df -k / 2>/dev/null | awk 'NR==2 {printf "%d %d %d", $2*1024, $3*1024, $4*1024}')
  DISK_TOTAL=$(echo "$DISK_LINE" | awk '{print $1}')
  DISK_USED=$(echo "$DISK_LINE" | awk '{print $2}')
  DISK_FREE=$(echo "$DISK_LINE" | awk '{print $3}')

  DEFAULT_IFACE=$(awk 'NR>1 && $2=="00000000" {print $1; exit}' /proc/net/route)
  NET_LINE=$(awk -v default_iface="$DEFAULT_IFACE" 'NR>2 {
    gsub(/:/,"",$1)
    if ($1 ~ /^(lo|wg|tun|tap|docker|veth|br-|virbr|tailscale|zt|utun|cni|flannel)/) next
    total=$2+$10
    if ($1 == default_iface || (!found_default && total >= best)) {
      result=sprintf("%s %s %s",$1,$2,$10); best=total
      if ($1 == default_iface) found_default=1
    }
  } END {print result}' /proc/net/dev)
  IFACE=$(echo "$NET_LINE" | awk '{print $1}')
  RX_BYTES=$(echo "$NET_LINE" | awk '{print $2}')
  TX_BYTES=$(echo "$NET_LINE" | awk '{print $3}')

  SB_BIN=$(find_sb_bin)
  SB_PID=$(pidof sing-box 2>/dev/null | awk '{print $1}')
  SB_ACTIVE="false"
  SB_RSS=0
  if [ -n "$SB_PID" ]; then
    SB_ACTIVE="true"
    SB_RSS=$(awk '/^VmRSS:/ {print $2*1024}' "/proc/$SB_PID/status" 2>/dev/null || echo 0)
  fi
  SB_VER="未检测到"
  if [ -n "$SB_BIN" ]; then
    SB_VER=$("$SB_BIN" version 2>/dev/null | head -n 1)
  fi
  CFG_EXISTS="false"
  [ -f "$SB_CFG" ] && CFG_EXISTS="true"

  echo "OS=$OS_NAME"
  echo "KERNEL=$KERNEL"
  echo "UPTIME=$UPTIME_SEC"
  echo "LOAD=$LOAD"
  echo "CPU_PCT=$CPU_PCT"
  echo "MEM_TOTAL=${MEM_TOTAL:-0}"
  echo "MEM_USED=${MEM_USED:-0}"
  echo "DISK_TOTAL=${DISK_TOTAL:-0}"
  echo "DISK_USED=${DISK_USED:-0}"
  echo "DISK_FREE=${DISK_FREE:-0}"
  echo "IFACE=${IFACE:-eth0}"
  echo "RX_BYTES=${RX_BYTES:-0}"
  echo "TX_BYTES=${TX_BYTES:-0}"
  echo "SB_ACTIVE=$SB_ACTIVE"
  echo "SB_PID=${SB_PID:-}"
  echo "SB_RSS=${SB_RSS:-0}"
  echo "SB_VER=$SB_VER"
  echo "CFG_EXISTS=$CFG_EXISTS"
  echo "CFG_PATH=$SB_CFG"
  echo "MONOTONIC_SEC=$(awk '{print $1}' /proc/uptime)"
  echo "SERVER_TIME_SEC=$(date +%s)"
  echo "AGENT_EPOCH=$(cat /proc/sys/kernel/random/boot_id 2>/dev/null || echo unknown)"
  echo "CPU_SOURCE=$CPU_SOURCE"
  echo "LIGHT=${EXTRA:-false}"
  printf 'STORAGE_HEALTH=%s\n' "$(storage_health)"
  exit 0
fi

if [ "$ACTION" = "config" ] || [ "$ACTION" = "config_snapshot" ]; then
  if [ ! -f "$SB_CFG" ]; then
    echo "ERROR: 配置文件不存在 ($SB_CFG)" >&2
    exit 1
  fi
  if [ "$ACTION" = "config_snapshot" ]; then
    digest=$(sha256sum "$SB_CFG") || exit 1
    printf '%s\n' "${digest%% *}"
  fi
  cat "$SB_CFG" || exit 1
  if [ "$ACTION" = "config_snapshot" ]; then
    after=$(sha256sum "$SB_CFG") || exit 1
    [ "$after" = "$digest" ] || { echo '读取期间配置已变化，请重试' >&2; exit 1; }
  fi
  exit 0
fi

if [ "$ACTION" = "config_bundle" ]; then
  CONFIG_INSTALLED=false
  if [ -f "$SB_CFG" ]; then
    cat "$SB_CFG" || exit 1
    CONFIG_INSTALLED=true
  else
    printf '{}'
  fi
  printf '\n===NODEDECK_BACKUPS===\n'
  ls -1r "$SB_DIR"/config.json.bak.* 2>/dev/null | head -n 12 | while read -r f; do
    basename "$f"
  done
  SB_BIN=$(find_sb_bin)
  SB_VER=""
  [ -n "$SB_BIN" ] && SB_VER=$("$SB_BIN" version 2>/dev/null | head -n 1)
  printf '\n===NODEDECK_META===\n%s\n%s\n%s\n' "$SB_VER" "$SB_CFG" "$CONFIG_INSTALLED"
  exit 0
fi

extract_clash_field() {
  # 从 sing-box config.json 的 clash_api 段提取 external_controller / secret（纯 POSIX awk）
  awk -v key="$1" '
    /"clash_api"/ { in_ca=1 }
    in_ca && $0 ~ ("\"" key "\"") {
      line=$0
      sub(".*\"" key "\"[ \t]*:[ \t]*\"", "", line)
      sub("\".*", "", line)
      print line
      exit
    }
    in_ca && /}/ { in_ca=0 }
  ' "$SB_CFG" 2>/dev/null
}

if [ "$ACTION" = "clash_info" ]; then
  if [ ! -f "$SB_CFG" ]; then
    echo "ERROR: 配置文件不存在 ($SB_CFG)" >&2
    exit 1
  fi
  echo "ADDR=$(extract_clash_field "external_controller")"
  echo "SECRET=$(extract_clash_field "secret")"
  exit 0
fi

if [ "$ACTION" = "audit_bundle" ]; then
  if [ ! -f "$SB_CFG" ]; then
    echo "ERROR: 配置文件不存在 ($SB_CFG)" >&2
    exit 1
  fi
  cat "$SB_CFG"
  printf '\n===NODEDECK_AUDIT===\n'
  ADDR=$(extract_clash_field "external_controller")
  SEC=$(extract_clash_field "secret")
  if [ -n "$ADDR" ] && command -v curl >/dev/null 2>&1; then
    if [ -n "$SEC" ]; then
      curl -fsS --max-time 4 -H "Authorization: Bearer $SEC" "http://${ADDR}/connections" 2>/dev/null || echo "{}"
    else
      curl -fsS --max-time 4 "http://${ADDR}/connections" 2>/dev/null || echo "{}"
    fi
  fi
  printf '\n===NODEDECK_LEDGER===\n'
  L_INST="false"
  L_ACT="false"
  if [ -x /usr/local/bin/nodedeck-ledger.sh ] && { [ -x /etc/init.d/nodedeck-ledger ] || [ -f /etc/systemd/system/nodedeck-ledger.service ]; }; then
    L_INST="true"
  elif [ -x /usr/local/bin/nodedeck-ledger.py ] && [ -f /etc/systemd/system/nodedeck-ledger.service ]; then
    L_INST="true"
  fi
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] && systemctl is-active --quiet nodedeck-ledger 2>/dev/null; then
    L_ACT="true"
  elif command -v rc-service >/dev/null 2>&1 && rc-service nodedeck-ledger status >/dev/null 2>&1; then
    L_ACT="true"
  elif [ -f /run/nodedeck-ledger.pid ] && kill -0 "$(cat /run/nodedeck-ledger.pid 2>/dev/null)" 2>/dev/null; then
    L_ACT="true"
  fi
  echo "INSTALLED=$L_INST"
  echo "ACTIVE=$L_ACT"
  printf '\n===NODEDECK_LEDGER_JSON===\n'
  LEDGER_JSON="${SB_DIR}/traffic_ledger.json"
  if [ -f "$LEDGER_JSON" ]; then
    cat "$LEDGER_JSON"
  elif [ -f /var/lib/nodedeck/traffic_ledger.json ]; then
    cat /var/lib/nodedeck/traffic_ledger.json
  else
    echo "{}"
  fi
  printf '\n===NODEDECK_STORAGE===\n'
  SCHEMA_VER=0
  for lbin in /usr/local/bin/nodedeck-ledger.sh /usr/local/bin/nodedeck-ledger.py; do
    if [ -f "$lbin" ]; then
      if grep -q "NODEDECK_LEDGER_SCHEMA=2" "$lbin" 2>/dev/null; then
        SCHEMA_VER=2
      elif [ "$SCHEMA_VER" -lt 1 ]; then
        SCHEMA_VER=1
      fi
    fi
  done
  METRICS_F="${SB_DIR}/metrics_history.jsonl"
  [ ! -f "$METRICS_F" ] && [ -f /var/lib/nodedeck/metrics_history.jsonl ] && METRICS_F="/var/lib/nodedeck/metrics_history.jsonl"
  POLICY_F="${SB_DIR}/.nodedeck_policy"
  RET_DAYS=7
  LAST_PRUNE=0
  LOW_DISK_GUARD=0
  if [ -f "$POLICY_F" ]; then
    RET_DAYS=$(awk -F'=' '$1=="RETENTION_DAYS"{print $2+0}' "$POLICY_F" 2>/dev/null)
    LAST_PRUNE=$(awk -F'=' '$1=="LAST_PRUNE_AT"{print $2+0}' "$POLICY_F" 2>/dev/null)
    LOW_DISK_GUARD=$(awk -F'=' '$1=="LOW_DISK_GUARD"{print $2+0}' "$POLICY_F" 2>/dev/null)
  fi
  [ -z "$RET_DAYS" ] || [ "$RET_DAYS" -le 0 ] && RET_DAYS=7
  L_BYTES=0
  [ -f "$LEDGER_JSON" ] && L_BYTES=$(wc -c < "$LEDGER_JSON" 2>/dev/null | tr -d ' ')
  M_BYTES=0
  S_CNT=0
  OLD_TS=0
  NEW_TS=0
  if [ -f "$METRICS_F" ]; then
    M_BYTES=$(wc -c < "$METRICS_F" 2>/dev/null | tr -d ' ')
    S_CNT=$(wc -l < "$METRICS_F" 2>/dev/null | tr -d ' ')
    FIRST_L=$(head -n 1 "$METRICS_F" 2>/dev/null)
    LAST_L=$(tail -n 1 "$METRICS_F" 2>/dev/null)
    OLD_TS=$(printf '%s' "$FIRST_L" | awk '{if(match($0,/"t":[0-9]+/)){s=substr($0,RSTART+4,RLENGTH-4);print s+0}}')
    NEW_TS=$(printf '%s' "$LAST_L" | awk '{if(match($0,/"t":[0-9]+/)){s=substr($0,RSTART+4,RLENGTH-4);print s+0}}')
  fi
  DISK_LINE=$(df -k / 2>/dev/null | awk 'NR==2 {printf "%d %d %d", $2*1024, $3*1024, $4*1024}')
  DISK_T=$(echo "$DISK_LINE" | awk '{print $1+0}')
  DISK_U=$(echo "$DISK_LINE" | awk '{print $2+0}')
  DISK_F=$(echo "$DISK_LINE" | awk '{print $3+0}')
  echo "SCHEMA_VER=${SCHEMA_VER:-0}"
  echo "LEDGER_BYTES=${L_BYTES:-0}"
  echo "METRICS_BYTES=${M_BYTES:-0}"
  echo "SAMPLE_COUNT=${S_CNT:-0}"
  echo "OLDEST_TS=${OLD_TS:-0}"
  echo "NEWEST_TS=${NEW_TS:-0}"
  echo "RETENTION_DAYS=${RET_DAYS:-7}"
  echo "LAST_PRUNE_AT=${LAST_PRUNE:-0}"
  echo "LOW_DISK_GUARD=${LOW_DISK_GUARD:-0}"
  echo "DISK_TOTAL=${DISK_T:-0}"
  echo "DISK_USED=${DISK_U:-0}"
  echo "DISK_FREE=${DISK_F:-0}"
  printf 'STORAGE_HEALTH=%s\n' "$(storage_health)"
  exit 0
fi

if [ "$ACTION" = "metrics_history" ]; then
  HOURS="${EXTRA:-24}"
  case "$HOURS" in ''|*[!0-9]*) HOURS=24 ;; esac
  [ "$HOURS" -lt 1 ] && HOURS=1
  [ "$HOURS" -gt 168 ] && HOURS=168
  METRICS_F="${SB_DIR}/metrics_history.jsonl"
  [ ! -f "$METRICS_F" ] && [ -f /var/lib/nodedeck/metrics_history.jsonl ] && METRICS_F="/var/lib/nodedeck/metrics_history.jsonl"
  NOW_TS=$(date +%s)
  CUTOFF=$((NOW_TS - HOURS * 3600))
  if [ -f "$METRICS_F" ]; then
    awk -v cut="$CUTOFF" '
      /"t":/ {
        if (match($0, /"t":[0-9]+/)) {
          ts = substr($0, RSTART + 4, RLENGTH - 4) + 0
          if (ts >= cut) lines[++n] = $0
        }
      }
      END {
        if (n <= 360) {
          for (i = 1; i <= n; i++) print lines[i]
        } else {
          step = n / 360.0
          idx = 1.0
          cnt = 0
          while (int(idx) <= n && cnt < 359) {
            print lines[int(idx)]
            idx += step
            cnt++
          }
          print lines[n]
        }
      }
    ' "$METRICS_F"
  fi
  exit 0
fi

if [ "$ACTION" = "ledger_install" ]; then
  [ ! -f "$SB_CFG" ] && echo "ERROR: 配置文件不存在 ($SB_CFG)" >&2 && exit 1
  ADDR=$(extract_clash_field "external_controller")
  [ -z "$ADDR" ] && echo "ERROR: 请先开启该节点的 127.0.0.1 本地统计接口" >&2 && exit 1
  mkdir -p /usr/local/bin /run /var/lib/nodedeck 2>/dev/null || true
  chmod 700 /var/lib/nodedeck 2>/dev/null || true

  cat <<'NODEDECK_LEDGER_EOF' > /usr/local/bin/nodedeck-ledger.sh
#!/bin/sh
# NODEDECK_LEDGER_SCHEMA=2
SB_CFG="${1:-/usr/local/etc/sing-box/config.json}"
SB_DIR=$(dirname "$SB_CFG")
TSV="${SB_DIR}/.nodedeck_ledger.tsv"
IP_TSV="${SB_DIR}/.nodedeck_ip_history.tsv"
CONC_TSV="${SB_DIR}/.nodedeck_concurrent.tsv"
META="${SB_DIR}/.nodedeck_ledger.meta"
POLICY_FILE="${SB_DIR}/.nodedeck_policy"
JSON="${SB_DIR}/traffic_ledger.json"
METRICS="${SB_DIR}/metrics_history.jsonl"
PREV="/run/nodedeck-ledger.prev"
CUR_FILE="/run/nodedeck-ledger.cur"
POLL_SEC=10
FLUSH_TICKS=3
METRICS_TICKS=6
PRUNE_TICKS=60
DEFAULT_RETENTION_DAYS=7
MAX_METRICS_LINES=10080

mkdir -p /run 2>/dev/null || true

read_retention_days() {
  rd=$DEFAULT_RETENTION_DAYS
  if [ -f "$POLICY_FILE" ]; then
    v=$(awk -F'=' '$1=="RETENTION_DAYS"{print $2+0}' "$POLICY_FILE" 2>/dev/null)
    case "$v" in 1|3|7|14|30) rd=$v ;; esac
  fi
  echo "$rd"
}

save_policy() {
  printf 'RETENTION_DAYS=%s\nLAST_PRUNE_AT=%s\nLOW_DISK_GUARD=%s\n' "$1" "$2" "$3" > "${POLICY_FILE}.tmp" \
    && chmod 600 "${POLICY_FILE}.tmp" 2>/dev/null && mv -f "${POLICY_FILE}.tmp" "$POLICY_FILE"
}

extract_clash_field() {
  awk -v key="$1" '
    /"clash_api"/ { in_ca=1 }
    in_ca && $0 ~ ("\"" key "\"") {
      line=$0
      sub(".*\"" key "\"[ \t]*:[ \t]*\"", "", line)
      sub("\".*", "", line)
      print line
      exit
    }
    in_ca && /}/ { in_ca=0 }
  ' "$SB_CFG" 2>/dev/null
}

write_json() {
  NOW_TS=$(date +%s)
  CUR_DAY=$(date +%Y-%m-%d)
  CUR_MON=$(date +%Y-%m)
  TMP="${JSON}.tmp"
  [ -f "$IP_TSV" ] || : > "$IP_TSV"
  [ -f "$CONC_TSV" ] || : > "$CONC_TSV"
  awk -F'\t' -v now="$NOW_TS" -v day="$CUR_DAY" -v mon="$CUR_MON" '
    function jesc(s) {
      gsub(/\\/, "\\\\", s)
      gsub(/"/, "\\\"", s)
      return s
    }
    FILENAME == ARGV[1] {
      if (NF >= 7 && $1 != "") {
        u = $1
        uk[u] = 1
        tu[u]=$2+0; td[u]=$3+0; mu[u]=$4+0; md[u]=$5+0; au[u]=$6+0; ad[u]=$7+0
      }
      next
    }
    FILENAME == ARGV[2] {
      if (NF >= 6 && $1 != "" && $2 != "") {
        u = $1; uk[u] = 1
        ic[u]++
        k = u SUBSEP ic[u]
        i_ip[k] = $2; i_sub[k] = $3; i_v6[k] = ($4 == "1" ? "true" : "false")
        i_fs[k] = $5 + 0; i_ls[k] = $6 + 0; i_hits[k] = (NF >= 7 ? $7 + 0 : 1)
      }
      next
    }
    FILENAME == ARGV[3] {
      if (NF >= 4 && $1 != "") {
        u = $1; uk[u] = 1
        c_peak[u] = $2 + 0; c_at[u] = $3 + 0; c_ips[u] = $4
      }
      next
    }
    END {
      printf "{\"version\":2,\"updatedAt\":%s,\"day\":\"%s\",\"month\":\"%s\",\"users\":{", now, day, mon
      first = 1
      for (u in uk) {
        if (!first) printf ","
        first = 0
        printf "\"%s\":{\"todayUp\":%.0f,\"todayDown\":%.0f,\"monthUp\":%.0f,\"monthDown\":%.0f,\"totalUp\":%.0f,\"totalDown\":%.0f,\"peakConcurrentSubnets24h\":%d,\"lastConcurrentAt\":%.0f,\"lastConcurrentIps\":[",
          jesc(u), tu[u]+0, td[u]+0, mu[u]+0, md[u]+0, au[u]+0, ad[u]+0, c_peak[u]+0, c_at[u]+0
        if (c_ips[u] != "") {
          nc = split(c_ips[u], carr, ",")
          cf = 1
          for (ci = 1; ci <= nc; ci++) {
            if (carr[ci] == "") continue
            if (!cf) printf ","
            cf = 0
            printf "\"%s\"", jesc(carr[ci])
          }
        }
        printf "],\"recentIps\":["
        ipf = 1
        for (ii = 1; ii <= ic[u] + 0; ii++) {
          k = u SUBSEP ii
          if (!ipf) printf ","
          ipf = 0
          printf "{\"ip\":\"%s\",\"subnet\":\"%s\",\"isIpv6\":%s,\"firstSeen\":%.0f,\"lastSeen\":%.0f,\"hits\":%.0f}",
            jesc(i_ip[k]), jesc(i_sub[k]), i_v6[k], i_fs[k], i_ls[k], i_hits[k]
        }
        printf "]}"
      }
      printf "}}\n"
    }
  ' "$TSV" "$IP_TSV" "$CONC_TSV" > "$TMP" 2>/dev/null && chmod 600 "$TMP" 2>/dev/null && mv -f "$TMP" "$JSON"
  printf '%s\t%s\t%s\n' "$CUR_DAY" "$CUR_MON" "$NOW_TS" > "${META}.tmp" && mv -f "${META}.tmp" "$META"
}

prune_storage() {
  RET_D=$(read_retention_days)
  NOW_P=$(date +%s)
  CUTOFF=$((NOW_P - RET_D * 86400))
  DAY_CUTOFF=$((NOW_P - 86400))
  if [ -f "$METRICS" ]; then
    awk -v cut="$CUTOFF" '
      /"t":/ {
        if (match($0, /"t":[0-9]+/)) {
          ts = substr($0, RSTART + 4, RLENGTH - 4) + 0
          if (ts >= cut) print $0
        }
      }
    ' "$METRICS" | tail -n "$MAX_METRICS_LINES" > "${METRICS}.tmp" 2>/dev/null && chmod 600 "${METRICS}.tmp" 2>/dev/null && mv -f "${METRICS}.tmp" "$METRICS"
  fi
  if [ -f "$IP_TSV" ]; then
    awk -F'\t' -v cut="$CUTOFF" 'NF>=6 && ($6+0)>=cut { print $0 }' "$IP_TSV" > "${IP_TSV}.tmp" 2>/dev/null && mv -f "${IP_TSV}.tmp" "$IP_TSV"
  fi
  if [ -f "$CONC_TSV" ]; then
    awk -F'\t' -v cut="$DAY_CUTOFF" 'NF>=4 && ($3+0)>=cut { print $0 }' "$CONC_TSV" > "${CONC_TSV}.tmp" 2>/dev/null && mv -f "${CONC_TSV}.tmp" "$CONC_TSV"
  fi
  save_policy "$RET_D" "$NOW_P" "${LOW_DISK_FLAG:-0}"
}

append_metric() {
  DISK_K=$(df -k / 2>/dev/null | awk 'NR==2 {printf "%d %d %d", $2, $3, $4}')
  DK_T=$(echo "$DISK_K" | awk '{print $1+0}')
  DK_U=$(echo "$DISK_K" | awk '{print $2+0}')
  DK_F=$(echo "$DISK_K" | awk '{print $3+0}')
  DISK_PCT=$(awk -v u="$DK_U" -v t="$DK_T" 'BEGIN{if(t<=0) print "0.0"; else printf "%.1f", 100.0*u/t}')
  LOW_DISK_FLAG=0
  if [ "$DK_T" -gt 0 ] && { [ "$DK_F" -lt 524288 ] || awk -v p="$DISK_PCT" 'BEGIN{exit !(p >= 92.0)}'; }; then
    LOW_DISK_FLAG=1
    if [ -f "$METRICS" ]; then
      tail -n 720 "$METRICS" > "${METRICS}.tmp" 2>/dev/null && mv -f "${METRICS}.tmp" "$METRICS"
    fi
    save_policy "$(read_retention_days)" "$(date +%s)" "1"
    return
  fi

  C_NOW=$(awk '/^cpu / {print $5+$6, $2+$3+$4+$5+$6+$7+$8+$9}' /proc/stat 2>/dev/null)
  CPU_PCT="0.0"
  if [ -n "$PREV_CPU" ] && [ -n "$C_NOW" ]; then
    CPU_PCT=$(awk -v c1="$PREV_CPU" -v c2="$C_NOW" 'BEGIN{split(c1,a," ");split(c2,b," ");dt=b[2]-a[2];if(dt<=0){print "null";exit};printf "%.1f",100.0*(1.0-(b[1]-a[1])/dt)}')
  fi
  PREV_CPU="$C_NOW"

  MEM_PCT=$(awk '/^MemTotal:/{t=$2}/^MemAvailable:/{a=$2}/^MemFree:/{f=$2}END{if(!a)a=f;if(t<=0)print "0.0";else{u=t-a;if(u<0)u=0;printf "%.1f",100.0*u/t}}' /proc/meminfo 2>/dev/null)
  NET_NOW=$(awk 'NR>2 && $1 !~ /^(lo|wg|tun|tap|docker|veth|br-|virbr):/ {gsub(/:/,"",$1); printf "%s %s %s", $1, $2, $10; exit}' /proc/net/dev 2>/dev/null)
  N_TS=$(date +%s)
  RX_BPS_PART=""
  TX_BPS_PART=""
  if [ -n "$PREV_NET" ] && [ -n "$NET_NOW" ]; then
    DT_N=$((N_TS - PREV_NET_TS))
    if [ "$DT_N" -ge 1 ] && [ "$DT_N" -le 300 ]; then
      RATES=$(awk -v p="$PREV_NET" -v c="$NET_NOW" -v dt="$DT_N" 'BEGIN{split(p,a," ");split(c,b," ");if(a[1]==b[1] && b[2]>=a[2] && b[3]>=a[3]) printf "%.0f %.0f", (b[2]-a[2])/dt, (b[3]-a[3])/dt}')
      if [ -n "$RATES" ]; then
        RX_V=$(echo "$RATES" | awk '{print $1}')
        TX_V=$(echo "$RATES" | awk '{print $2}')
        RX_BPS_PART=",\"rx\":${RX_V}"
        TX_BPS_PART=",\"tx\":${TX_V}"
      fi
    fi
  fi
  PREV_NET="$NET_NOW"
  PREV_NET_TS="$N_TS"
  printf '{"t":%s,"c":%s,"m":%s,"d":%s%s%s}\n' "$N_TS" "${CPU_PCT:-0}" "${MEM_PCT:-0}" "${DISK_PCT:-0}" "$RX_BPS_PART" "$TX_BPS_PART" >> "$METRICS"
  chmod 600 "$METRICS" 2>/dev/null || true
}

trap 'write_json; exit 0' TERM INT

[ -f "$TSV" ] || : > "$TSV"
[ -f "$IP_TSV" ] || : > "$IP_TSV"
[ -f "$CONC_TSV" ] || : > "$CONC_TSV"
chmod 600 "$TSV" "$IP_TSV" "$CONC_TSV" 2>/dev/null || true

SEED_ONLY=0
if [ -f "$META" ]; then
  LAST_TS=$(awk -F'\t' 'NR==1{print $3+0}' "$META" 2>/dev/null)
  NOW_BOOT=$(date +%s)
  if [ -n "$LAST_TS" ] && [ $((NOW_BOOT - LAST_TS)) -lt 120 ] && [ $((NOW_BOOT - LAST_TS)) -ge 0 ]; then
    SEED_ONLY=1
  fi
fi
: > "$PREV"
PREV_CPU=$(awk '/^cpu / {print $5+$6, $2+$3+$4+$5+$6+$7+$8+$9}' /proc/stat 2>/dev/null)
PREV_NET=$(awk 'NR>2 && $1 !~ /^(lo|wg|tun|tap|docker|veth|br-|virbr):/ {gsub(/:/,"",$1); printf "%s %s %s", $1, $2, $10; exit}' /proc/net/dev 2>/dev/null)
PREV_NET_TS=$(date +%s)
prune_storage
write_json

SINCE_FLUSH=3
SINCE_METRIC=5
SINCE_PRUNE=0
DIRTY=0
while true; do
  ADDR=$(extract_clash_field "external_controller")
  SEC=$(extract_clash_field "secret")
  CUR_DAY=$(date +%Y-%m-%d)
  CUR_MON=$(date +%Y-%m)
  NOW_SEC=$(date +%s)
  PREV_DAY=$(awk -F'\t' 'NR==1{print $1}' "$META" 2>/dev/null)
  PREV_MON=$(awk -F'\t' 'NR==1{print $2}' "$META" 2>/dev/null)

  if [ -n "$PREV_DAY" ] && [ "$PREV_DAY" != "$CUR_DAY" ]; then
    RESET_MON=0
    [ "$PREV_MON" != "$CUR_MON" ] && RESET_MON=1
    awk -F'\t' -v OFS='\t' -v reset_mon="$RESET_MON" '
      NF >= 7 {
        $2=0; $3=0
        if (reset_mon == 1) { $4=0; $5=0 }
        print $1,$2,$3,$4,$5,$6,$7
      }
    ' "$TSV" > "${TSV}.tmp" && mv -f "${TSV}.tmp" "$TSV"
    write_json
    DIRTY=0
    SINCE_FLUSH=0
  fi

  if [ -n "$ADDR" ] && command -v curl >/dev/null 2>&1; then
    if [ -n "$SEC" ]; then
      BODY=$(curl -fsS --max-time 4 -H "Authorization: Bearer $SEC" "http://${ADDR}/connections" 2>/dev/null)
    else
      BODY=$(curl -fsS --max-time 4 "http://${ADDR}/connections" 2>/dev/null)
    fi
    if [ -n "$BODY" ]; then
      printf '%s\n' "$BODY" | awk '
        function jstr(src, key,   p, r, q) {
          p = index(src, "\"" key "\":\"")
          if (p == 0) return ""
          r = substr(src, p + length(key) + 4)
          q = index(r, "\"")
          if (q <= 1) return ""
          return substr(r, 1, q - 1)
        }
        function jnum(src, key,   p, r) {
          p = index(src, "\"" key "\":")
          if (p == 0) return 0
          r = substr(src, p + length(key) + 3)
          if (match(r, /^[0-9]+/)) return substr(r, 1, RLENGTH) + 0
          return 0
        }
        {
          s = $0
          pos = index(s, "\"connections\":[")
          if (pos == 0) exit
          s = substr(s, pos + 15)
          depth = 0; in_str = 0; esc_ch = 0; obj_start = 0; slen = length(s)
          for (k = 1; k <= slen; k++) {
            ch = substr(s, k, 1)
            if (in_str) {
              if (esc_ch) { esc_ch = 0 }
              else if (ch == "\\") { esc_ch = 1 }
              else if (ch == "\"") { in_str = 0 }
              continue
            }
            if (ch == "\"") { in_str = 1; continue }
            if (ch == "]" && depth == 0) break
            if (ch == "{") {
              if (depth == 0) obj_start = k
              depth++
            } else if (ch == "}") {
              depth--
              if (depth == 0 && obj_start > 0) {
                c = substr(s, obj_start, k - obj_start + 1)
                obj_start = 0
                cid = jstr(c, "id")
                if (cid == "") continue
                up = jnum(c, "upload")
                dn = jnum(c, "download")
                sip = jstr(c, "sourceIP")
                u = jstr(c, "user")
                if (u == "") u = jstr(c, "inboundUser")
                if (u == "") u = jstr(c, "authUser")
                if (u == "") {
                  ap = index(c, "auth_user=")
                  if (ap > 0) {
                    rest = substr(c, ap + 10)
                    if (substr(rest, 1, 1) == "[") rest = substr(rest, 2)
                    split(rest, utmp, "\""); rest = utmp[1]
                    split(rest, utmp, "]"); rest = utmp[1]
                    split(rest, utmp, ","); rest = utmp[1]
                    split(rest, utmp, " "); u = utmp[1]
                  }
                }
                if (u == "") {
                  rp = jstr(c, "rulePayload")
                  if (rp != "" && index(rp, "/") == 0 && rp !~ /^[0-9.:]+$/) u = rp
                }
                if (u == "") u = "默认用户"
                printf "%s\t%s\t%.0f\t%.0f\t%s\n", cid, u, up, dn, sip
              }
            }
          }
        }
      ' > "$CUR_FILE"

      # 更新成员最近来源 IP 与同刻并发网段轨迹
      awk -F'\t' -v OFS='\t' -v now="$NOW_SEC" -v out_ip="${IP_TSV}.tmp" -v out_conc="${CONC_TSV}.tmp" '
        function norm_subnet(ip,   n, a) {
          gsub(/^\[|\].*$/, "", ip)
          sub(/^::ffff:/, "", ip)
          if (ip == "" || ip == "127.0.0.1" || ip == "::1" || ip == "0.0.0.0" || ip == "::") return ""
          if (index(ip, ":") > 0) {
            n = split(ip, a, ":")
            return a[1] ":" a[2] ":" a[3] ":" a[4] "::/64|1|" ip
          }
          n = split(ip, a, ".")
          if (n == 4) return a[1] "." a[2] "." a[3] ".0/24|0|" ip
          return ""
        }
        FILENAME == ARGV[1] {
          if (NF >= 6 && $1 != "" && $2 != "") {
            k = $1 SUBSEP $2
            e_u[k]=$1; e_ip[k]=$2; e_sub[k]=$3; e_v6[k]=$4; e_fs[k]=$5+0; e_ls[k]=$6+0; e_h[k]=(NF>=7?$7+0:1)
            ek[k] = 1
          }
          next
        }
        FILENAME == ARGV[2] {
          if (NF >= 4 && $1 != "") {
            cp[$1] = $2 + 0; ca[$1] = $3 + 0; ci[$1] = $4; ck[$1] = 1
          }
          next
        }
        {
          u = $2; raw_ip = $5
          res = norm_subnet(raw_ip)
          if (res == "") next
          split(res, parts, "|")
          sub_key = parts[1]; is_v6 = parts[2]; ip = parts[3]
          k = u SUBSEP ip
          if (ek[k]) {
            e_ls[k] = now
            e_h[k] = e_h[k] + 1
          } else {
            ek[k] = 1; e_u[k] = u; e_ip[k] = ip; e_sub[k] = sub_key; e_v6[k] = is_v6; e_fs[k] = now; e_ls[k] = now; e_h[k] = 1
          }
          if (!tick_ip_seen[u, ip]) {
            tick_ip_seen[u, ip] = 1
            tick_ips[u] = (tick_ips[u] == "" ? ip : tick_ips[u] "," ip)
            tick_u[u] = 1
          }
          if (!tick_sub_seen[u, sub_key]) {
            tick_sub_seen[u, sub_key] = 1
            if (is_v6 == "1") tick_v6[u]++
            else tick_v4[u]++
          }
        }
        END {
          for (u in tick_u) {
            v4 = tick_v4[u] + 0; v6 = tick_v6[u] + 0; tot = v4 + v6
            if (v4 >= 2 || v6 >= 2 || tot >= 3) {
              if (tot > cp[u] + 0) cp[u] = tot
              ca[u] = now
              ci[u] = tick_ips[u]
              ck[u] = 1
            } else if (tot > 0 && cp[u] + 0 < 1) {
              cp[u] = 1; ck[u] = 1
            }
          }
          for (k in ek) {
            print e_u[k], e_ip[k], e_sub[k], e_v6[k], e_fs[k], e_ls[k], e_h[k] > out_ip
          }
          for (u in ck) {
            print u, cp[u]+0, ca[u]+0, ci[u] > out_conc
          }
        }
      ' "$IP_TSV" "$CONC_TSV" "$CUR_FILE" 2>/dev/null
      [ -f "${IP_TSV}.tmp" ] && mv -f "${IP_TSV}.tmp" "$IP_TSV"
      [ -f "${CONC_TSV}.tmp" ] && mv -f "${CONC_TSV}.tmp" "$CONC_TSV"

      if [ "$SEED_ONLY" = "1" ]; then
        awk -F'\t' -v OFS='\t' '{print $1,$3,$4}' "$CUR_FILE" > "$PREV"
        SEED_ONLY=0
      else
        CHANGED=$(awk -F'\t' -v OFS='\t' -v out_tsv="${TSV}.tmp" '
          FILENAME == ARGV[1] {
            if (NF >= 3) { pu[$1] = $2 + 0; pd[$1] = $3 + 0; seen[$1] = 1 }
            next
          }
          FILENAME == ARGV[2] {
            if (NF >= 7 && $1 != "") {
              tu[$1]=$2+0; td[$1]=$3+0; mu[$1]=$4+0; md[$1]=$5+0; au[$1]=$6+0; ad[$1]=$7+0; uk[$1]=1
            }
            next
          }
          {
            cid=$1; u=$2; cu=$3+0; cd=$4+0
            if (seen[cid]) {
              du = (cu >= pu[cid]) ? (cu - pu[cid]) : cu
              dd = (cd >= pd[cid]) ? (cd - pd[cid]) : cd
            } else {
              du = cu; dd = cd
            }
            if (du > 0 || dd > 0) {
              tu[u] += du; td[u] += dd
              mu[u] += du; md[u] += dd
              au[u] += du; ad[u] += dd
              uk[u] = 1
              chg = 1
            }
          }
          END {
            for (u in uk) {
              printf "%s\t%.0f\t%.0f\t%.0f\t%.0f\t%.0f\t%.0f\n", u, tu[u], td[u], mu[u], md[u], au[u], ad[u] > out_tsv
            }
            print (chg ? "1" : "0")
          }
        ' "$PREV" "$TSV" "$CUR_FILE" 2>/dev/null)
        if [ -f "${TSV}.tmp" ]; then
          mv -f "${TSV}.tmp" "$TSV"
          chmod 600 "$TSV" 2>/dev/null || true
        fi
        awk -F'\t' -v OFS='\t' '{print $1,$3,$4}' "$CUR_FILE" > "$PREV"
        [ "$CHANGED" = "1" ] && DIRTY=1
      fi
    fi
  fi

  SINCE_METRIC=$((SINCE_METRIC + 1))
  if [ "$SINCE_METRIC" -ge "$METRICS_TICKS" ]; then
    append_metric
    SINCE_METRIC=0
  fi

  SINCE_PRUNE=$((SINCE_PRUNE + 1))
  if [ "$SINCE_PRUNE" -ge "$PRUNE_TICKS" ]; then
    prune_storage
    SINCE_PRUNE=0
  fi

  SINCE_FLUSH=$((SINCE_FLUSH + 1))
  if [ "$DIRTY" = "1" ] && [ "$SINCE_FLUSH" -ge "$FLUSH_TICKS" ]; then
    write_json
    DIRTY=0
    SINCE_FLUSH=0
  elif [ "$SINCE_FLUSH" -ge 6 ]; then
    write_json
    SINCE_FLUSH=0
  fi
  sleep "$POLL_SEC"
done
NODEDECK_LEDGER_EOF
  chmod 700 /usr/local/bin/nodedeck-ledger.sh
  # 同步软链至 /var/lib/nodedeck/traffic_ledger.json，保证 sb 交互脚本与面板读取同一账本
  ln -sf "${SB_DIR}/traffic_ledger.json" /var/lib/nodedeck/traffic_ledger.json 2>/dev/null || true

  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
    cat <<NODEDECK_SYSTEMD_EOF > /etc/systemd/system/nodedeck-ledger.service
[Unit]
Description=NodeDeck Per-Member Persistent Traffic Ledger
After=network.target sing-box.service

[Service]
Type=simple
ExecStart=/bin/sh /usr/local/bin/nodedeck-ledger.sh ${SB_CFG}
Restart=always
RestartSec=5
Nice=10
MemoryMax=32M

[Install]
WantedBy=multi-user.target
NODEDECK_SYSTEMD_EOF
    systemctl daemon-reload
    systemctl enable --now nodedeck-ledger >/dev/null 2>&1 || systemctl restart nodedeck-ledger
    systemctl is-active --quiet nodedeck-ledger || { echo "ERROR: systemd 启动 nodedeck-ledger 失败" >&2; exit 1; }
    echo "已安装并启动持久化流量账本（systemd POSIX sh+awk，常驻内存 <2 MB）"
    exit 0
  fi

  mkdir -p /etc/init.d 2>/dev/null || true
  cat <<NODEDECK_INIT_EOF > /etc/init.d/nodedeck-ledger
#!/sbin/openrc-run
description="NodeDeck Per-Member Persistent Traffic Ledger"
command="/bin/sh"
command_args="/usr/local/bin/nodedeck-ledger.sh ${SB_CFG}"
supervisor="supervise-daemon"
respawn_delay=5
respawn_max=0
pidfile="/run/nodedeck-ledger.pid"

depend() {
    need net
    after sing-box
}
NODEDECK_INIT_EOF
  chmod 755 /etc/init.d/nodedeck-ledger

  if command -v rc-update >/dev/null 2>&1; then
    rc-update add nodedeck-ledger default >/dev/null 2>&1 || true
  fi
  if command -v rc-service >/dev/null 2>&1; then
    rc-service nodedeck-ledger restart >/dev/null 2>&1 || rc-service nodedeck-ledger start
  else
    echo "ERROR: 未检测到 systemd 或 OpenRC 服务管理器" >&2
    exit 1
  fi
  echo "已安装并启动 Alpine 超轻持久化流量账本（BusyBox sh+awk，常驻内存 <1.5 MB）"
  exit 0
fi

if [ "$ACTION" = "ledger_disable" ]; then
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] && [ -f /etc/systemd/system/nodedeck-ledger.service ]; then
    systemctl disable --now nodedeck-ledger >/dev/null 2>&1 || true
    echo "已停用 systemd 持久化流量账本（历史统计文件已保留）"
    exit 0
  fi
  if command -v rc-service >/dev/null 2>&1 && [ -x /etc/init.d/nodedeck-ledger ]; then
    rc-service nodedeck-ledger stop >/dev/null 2>&1 || true
  fi
  if command -v rc-update >/dev/null 2>&1; then
    rc-update del nodedeck-ledger default >/dev/null 2>&1 || true
  fi
  echo "已停用持久化流量账本（历史统计文件已保留）"
  exit 0
fi

if [ "$ACTION" = "ledger_restart" ]; then
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] && [ -f /etc/systemd/system/nodedeck-ledger.service ]; then
    systemctl restart nodedeck-ledger
  elif command -v rc-service >/dev/null 2>&1 && [ -x /etc/init.d/nodedeck-ledger ]; then
    rc-service nodedeck-ledger restart
  else
    echo "ERROR: 未安装持久化采集守护服务" >&2
    exit 1
  fi
  echo "已重启持久化采集守护"
  exit 0
fi

if [ "$ACTION" = "ledger_reset_month" ]; then
  UNAME="$EXTRA"
  if [ -z "$UNAME" ] || [ "$UNAME" = "__ALL__" ]; then
    echo "ERROR: 精确月度清零必须指定单个有效成员名" >&2
    exit 1
  fi
  TSV="${SB_DIR}/.nodedeck_ledger.tsv"
  JSON="${SB_DIR}/traffic_ledger.json"
  META="${SB_DIR}/.nodedeck_ledger.meta"
  WAS_ACTIVE=0
  USE_SYSTEMD=0
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] && systemctl is-active --quiet nodedeck-ledger 2>/dev/null; then
    WAS_ACTIVE=1
    USE_SYSTEMD=1
    systemctl stop nodedeck-ledger >/dev/null 2>&1 || true
  elif command -v rc-service >/dev/null 2>&1 && rc-service nodedeck-ledger status >/dev/null 2>&1; then
    WAS_ACTIVE=1
    rc-service nodedeck-ledger stop >/dev/null 2>&1 || true
  fi
  if [ -f "$TSV" ]; then
    awk -F'\t' -v OFS='\t' -v target="$UNAME" '
      NF >= 7 {
        if ($1 == target) {
          $4=0; $5=0
        }
        print $1,$2,$3,$4,$5,$6,$7
      }
    ' "$TSV" > "${TSV}.tmp" && mv -f "${TSV}.tmp" "$TSV"
  fi
  NOW_TS=$(date +%s)
  CUR_DAY=$(date +%Y-%m-%d)
  CUR_MON=$(date +%Y-%m)
  if [ -f "$TSV" ]; then
    awk -F'\t' -v now="$NOW_TS" -v day="$CUR_DAY" -v mon="$CUR_MON" '
      function jesc(s) { gsub(/\\/, "\\\\", s); gsub(/"/, "\\\"", s); return s }
      BEGIN { printf "{\"version\":2,\"updatedAt\":%s,\"day\":\"%s\",\"month\":\"%s\",\"users\":{", now, day, mon; first=1 }
      NF >= 7 && $1 != "" {
        if (!first) printf ","; first=0
        printf "\"%s\":{\"todayUp\":%.0f,\"todayDown\":%.0f,\"monthUp\":%.0f,\"monthDown\":%.0f,\"totalUp\":%.0f,\"totalDown\":%.0f}",
          jesc($1), $2+0, $3+0, $4+0, $5+0, $6+0, $7+0
      }
      END { printf "}}\n" }
    ' "$TSV" > "${JSON}.tmp" && mv -f "${JSON}.tmp" "$JSON"
  fi
  printf '%s\t%s\t%s\n' "$CUR_DAY" "$CUR_MON" "$NOW_TS" > "${META}.tmp" && mv -f "${META}.tmp" "$META"
  if [ "$WAS_ACTIVE" = "1" ]; then
    if [ "$USE_SYSTEMD" = "1" ]; then
      systemctl start nodedeck-ledger >/dev/null 2>&1 || true
    else
      rc-service nodedeck-ledger start >/dev/null 2>&1 || true
    fi
  fi
  echo "已清零成员「${UNAME}」本月流量（今日与历史已保留）"
  exit 0
fi

if [ "$ACTION" = "ledger_reset" ]; then
  SCOPE=$(printf '%s' "$EXTRA" | cut -d'|' -f1)
  UNAME=$(printf '%s' "$EXTRA" | cut -d'|' -f2-)
  if [ -z "$UNAME" ] || [ "$UNAME" = "__ALL__" ]; then
    echo "ERROR: 必须指定单个有效成员名" >&2
    exit 1
  fi
  TSV="${SB_DIR}/.nodedeck_ledger.tsv"
  JSON="${SB_DIR}/traffic_ledger.json"
  META="${SB_DIR}/.nodedeck_ledger.meta"
  WAS_ACTIVE=0
  USE_SYSTEMD=0
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] && systemctl is-active --quiet nodedeck-ledger 2>/dev/null; then
    WAS_ACTIVE=1
    USE_SYSTEMD=1
    systemctl stop nodedeck-ledger >/dev/null 2>&1 || true
  elif command -v rc-service >/dev/null 2>&1 && rc-service nodedeck-ledger status >/dev/null 2>&1; then
    WAS_ACTIVE=1
    rc-service nodedeck-ledger stop >/dev/null 2>&1 || true
  fi
  if [ -f "$TSV" ]; then
    awk -F'\t' -v OFS='\t' -v target="$UNAME" -v scope="$SCOPE" '
      NF >= 7 {
        if (target == "__ALL__" || $1 == target) {
          $2=0; $3=0; $4=0; $5=0
          if (scope == "all") { $6=0; $7=0 }
        }
        print $1,$2,$3,$4,$5,$6,$7
      }
    ' "$TSV" > "${TSV}.tmp" && mv -f "${TSV}.tmp" "$TSV"
  else
    : > "$TSV"
  fi
  NOW_TS=$(date +%s)
  CUR_DAY=$(date +%Y-%m-%d)
  CUR_MON=$(date +%Y-%m)
  awk -F'\t' -v now="$NOW_TS" -v day="$CUR_DAY" -v mon="$CUR_MON" '
    function jesc(s) { gsub(/\\/, "\\\\", s); gsub(/"/, "\\\"", s); return s }
    BEGIN { printf "{\"version\":1,\"updatedAt\":%s,\"day\":\"%s\",\"month\":\"%s\",\"users\":{", now, day, mon; first=1 }
    NF >= 7 && $1 != "" {
      if (!first) printf ","; first=0
      printf "\"%s\":{\"todayUp\":%.0f,\"todayDown\":%.0f,\"monthUp\":%.0f,\"monthDown\":%.0f,\"totalUp\":%.0f,\"totalDown\":%.0f}",
        jesc($1), $2+0, $3+0, $4+0, $5+0, $6+0, $7+0
    }
    END { printf "}}\n" }
  ' "$TSV" > "${JSON}.tmp" && mv -f "${JSON}.tmp" "$JSON"
  printf '%s\t%s\t%s\n' "$CUR_DAY" "$CUR_MON" "$NOW_TS" > "${META}.tmp" && mv -f "${META}.tmp" "$META"
  if [ "$WAS_ACTIVE" = "1" ]; then
    if [ "$USE_SYSTEMD" = "1" ]; then
      systemctl start nodedeck-ledger >/dev/null 2>&1 || true
    else
      rc-service nodedeck-ledger start >/dev/null 2>&1 || true
    fi
  fi
  if [ "$UNAME" = "__ALL__" ]; then
    echo "已清零全部成员的账本统计"
  else
    echo "已清零成员「${UNAME}」的账本统计"
  fi
  exit 0
fi

if [ "$ACTION" = "ledger_prune_metrics" ] || [ "$ACTION" = "ledger_prune_probes" ] || [ "$ACTION" = "ledger_clear_ip" ] || [ "$ACTION" = "ledger_purge_history" ] || [ "$ACTION" = "ledger_set_policy" ]; then
  METRICS="${SB_DIR}/metrics_history.jsonl"
  IP_TSV="${SB_DIR}/.nodedeck_ip_history.tsv"
  CONC_TSV="${SB_DIR}/.nodedeck_concurrent.tsv"
  POLICY_F="${SB_DIR}/.nodedeck_policy"
  NOW_TS=$(date +%s)
  RET_D=7
  if [ -f "$POLICY_F" ]; then
    V=$(awk -F'=' '$1=="RETENTION_DAYS"{print $2+0}' "$POLICY_F" 2>/dev/null)
    case "$V" in 1|3|7|14|30) RET_D=$V ;; esac
  fi
  if [ "$ACTION" = "ledger_set_policy" ]; then
    case "$EXTRA" in
      1|3|7|14|30) RET_D="$EXTRA" ;;
      *) echo "ERROR: 保留天数仅支持 1/3/7/14/30" >&2; exit 1 ;;
    esac
  fi
  # Serialize the complete maintenance transaction, including the v2 stop/restart.
  [ ! -L "$V3_DIR" ] && mkdir -p "$V3_DIR" || exit 1
  mkdir "$V3_DIR/control.lock" 2>/dev/null || { echo 'ERROR: 历史清理正在执行' >&2; exit 1; }
  release_control() {
    if [ "$(cat "$V3_DIR/.history.guard/pid" 2>/dev/null)" = "$$" ]; then history_unlock; fi
    rm -f "$V3_DIR/control.lock/pid"
    rmdir "$V3_DIR/control.lock"
  }
  trap 'release_control' EXIT
  trap 'exit 1' INT TERM
  printf '%s\n' "$$" > "$V3_DIR/control.lock/pid" || exit 1
  for HISTORY_PATH in "$METRICS" "$ROOT_DIR/metrics_history.jsonl" "$IP_TSV" "$CONC_TSV"; do
    [ ! -L "$HISTORY_PATH" ] || exit 1
    [ ! -e "$HISTORY_PATH" ] || [ "$(stat -c %h "$HISTORY_PATH")" = 1 ] || exit 1
  done
  V2_MANAGER=""
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] && systemctl is-active --quiet nodedeck-ledger 2>/dev/null; then
    systemctl stop nodedeck-ledger || exit 1
    systemctl is-active --quiet nodedeck-ledger 2>/dev/null && { echo 'ERROR: v2 守护未停止' >&2; exit 1; }
    V2_MANAGER=systemd
  elif command -v rc-service >/dev/null 2>&1 && rc-service nodedeck-ledger status >/dev/null 2>&1; then
    rc-service nodedeck-ledger stop || exit 1
    rc-service nodedeck-ledger status >/dev/null 2>&1 && { echo 'ERROR: v2 守护未停止' >&2; exit 1; }
    V2_MANAGER=openrc
  fi
  restore_v2() {
    if [ "$V2_MANAGER" = systemd ]; then systemctl start nodedeck-ledger
    elif [ "$V2_MANAGER" = openrc ]; then rc-service nodedeck-ledger start
    fi
  }
  trap 'restore_v2; release_control' EXIT
  APPLIED=true; FREED=0
  case "$ACTION" in
    ledger_prune_metrics) rotate_v3_history rotate_metrics || exit 1 ;;
    ledger_prune_probes) rotate_v3_history rotate_probes || exit 1 ;;
    ledger_purge_history) rotate_v3_history rotate_all || exit 1 ;;
    ledger_set_policy)
      mkdir -p "$ROOT_DIR" || exit 1
      printf '{"retentionDays":%s}\n' "$RET_D" > "${ROOT_DIR}/storage_policy.json.tmp" && mv -f "${ROOT_DIR}/storage_policy.json.tmp" "${ROOT_DIR}/storage_policy.json" || exit 1
      rotate_v3_history reload_policy || exit 1
      ;;
  esac
  if [ "$ACTION" = "ledger_prune_metrics" ] || [ "$ACTION" = "ledger_purge_history" ]; then
    : > "$METRICS" 2>/dev/null || true
    chmod 600 "$METRICS" 2>/dev/null || true
    if [ "$METRICS" != "${ROOT_DIR}/metrics_history.jsonl" ] && [ -f "${ROOT_DIR}/metrics_history.jsonl" ]; then
      : > "${ROOT_DIR}/metrics_history.jsonl"
    fi
  fi
  if [ "$ACTION" = "ledger_clear_ip" ] || [ "$ACTION" = "ledger_purge_history" ]; then
    : > "$IP_TSV" 2>/dev/null || true
    : > "$CONC_TSV" 2>/dev/null || true
  fi
  if [ "$ACTION" = "ledger_set_policy" ] && [ -f "$METRICS" ]; then
    CUTOFF=$((NOW_TS - RET_D * 86400))
    awk -v cut="$CUTOFF" '/"t":/{if(match($0,/"t":[0-9]+/)){if(substr($0,RSTART+4,RLENGTH-4)+0>=cut)print $0}}' "$METRICS" > "${METRICS}.tmp" 2>/dev/null && mv -f "${METRICS}.tmp" "$METRICS"
  fi
  printf 'RETENTION_DAYS=%s\nLAST_PRUNE_AT=%s\nLOW_DISK_GUARD=0\n' "$RET_D" "$NOW_TS" > "${POLICY_F}.tmp" && chmod 600 "${POLICY_F}.tmp" 2>/dev/null && mv -f "${POLICY_F}.tmp" "$POLICY_F"
  restore_v2 || { echo 'ERROR: v2 守护恢复失败' >&2; exit 1; }
  trap 'release_control' EXIT
  REASON=null; MESSAGE='守护已确认，历史维护已完成'
  if [ "$APPLIED" != true ]; then
    REASON='"daemon_no_ack"'; MESSAGE='已下发待确认'
  fi
  printf '{"ok":true,"applied":%s,"bytesFreed":%s,"reason":%s,"message":"%s","storageHealth":%s}\n' "$APPLIED" "$FREED" "$REASON" "$MESSAGE" "$(storage_health)"
  exit 0
fi

if [ "$ACTION" = "close_conn_auto" ]; then
  if [ ! -f "$SB_CFG" ]; then
    echo "ERROR: 配置文件不存在 ($SB_CFG)" >&2
    exit 1
  fi
  ADDR=$(extract_clash_field "external_controller")
  SEC=$(extract_clash_field "secret")
  CID="$EXTRA"
  [ -z "$ADDR" ] && echo "ERROR: 本机统计接口未开启" >&2 && exit 1
  if [ -z "$CID" ] || [ "$CID" = "__ALL__" ]; then
    echo "ERROR: 连接 ID 无效或不允许通配断开" >&2
    exit 1
  fi
  TARGET_URL="http://${ADDR}/connections/${CID}"
  if command -v curl >/dev/null 2>&1; then
    if [ -n "$SEC" ]; then
      curl -fsS --max-time 4 -X DELETE -H "Authorization: Bearer $SEC" "$TARGET_URL"
    else
      curl -fsS --max-time 4 -X DELETE "$TARGET_URL"
    fi
  else
    echo "ERROR: 容器缺少 curl" >&2
    exit 1
  fi
  exit $?
fi

if [ "$ACTION" = "close_conn_batch" ]; then
  if [ ! -f "$SB_CFG" ]; then
    echo "ERROR: 配置文件不存在 ($SB_CFG)" >&2
    exit 1
  fi
  ADDR=$(extract_clash_field "external_controller")
  SEC=$(extract_clash_field "secret")
  [ -z "$ADDR" ] && echo "ERROR: 本机统计接口未开启" >&2 && exit 1
  if ! command -v curl >/dev/null 2>&1; then
    echo "ERROR: 容器缺少 curl" >&2
    exit 1
  fi
  CLOSED=0
  FAILED=0
  OLD_IFS="$IFS"
  IFS=','
  for CID in $EXTRA; do
    IFS="$OLD_IFS"
    [ -z "$CID" ] && continue
    [ "$CID" = "__ALL__" ] && continue
    TARGET_URL="http://${ADDR}/connections/${CID}"
    if [ -n "$SEC" ]; then
      if curl -fsS --max-time 4 -X DELETE -H "Authorization: Bearer $SEC" "$TARGET_URL" >/dev/null 2>&1; then
        CLOSED=$((CLOSED + 1))
      else
        FAILED=$((FAILED + 1))
      fi
    else
      if curl -fsS --max-time 4 -X DELETE "$TARGET_URL" >/dev/null 2>&1; then
        CLOSED=$((CLOSED + 1))
      else
        FAILED=$((FAILED + 1))
      fi
    fi
    IFS=','
  done
  IFS="$OLD_IFS"
  printf 'CLOSED=%s\nFAILED=%s\n' "$CLOSED" "$FAILED"
  exit 0
fi

if [ "$ACTION" = "backups" ]; then
  ls -1r "$SB_DIR"/config.json.bak.* 2>/dev/null | head -n 12 | while read -r f; do
    basename "$f"
  done
  exit 0
fi

if [ "$ACTION" = "gen_reality" ]; then
  SB_BIN=$(find_sb_bin)
  [ -z "$SB_BIN" ] && echo "ERROR: 未找到 sing-box 可执行文件" >&2 && exit 1
  "$SB_BIN" generate reality-keypair
  exit $?
fi

if [ "$ACTION" = "restore_backup" ]; then
  mkdir "$SB_CFG.nodedeck-lock" 2>/dev/null || { echo '配置正在变更，请稍后重试' >&2; exit 1; }
  trap 'rmdir "$SB_CFG.nodedeck-lock"' EXIT
  trap 'exit 1' HUP INT TERM
  BAK_NAME=$(basename "$EXTRA")
  case "$BAK_NAME" in
    config.json.bak.*) ;;
    *) echo "ERROR: 非法备份文件名" >&2; exit 1 ;;
  esac
  BAK_FULL="${SB_DIR}/${BAK_NAME}"
  [ ! -f "$BAK_FULL" ] && echo "ERROR: 备份文件不存在 ($BAK_NAME)" >&2 && exit 1
  if ! check_sb_cfg "$BAK_FULL"; then
    echo "ERROR: 该备份语法校验失败，已取消回滚" >&2
    exit 1
  fi
  BEFORE_RESTORE="${SB_CFG}.bak.$(date +%Y%m%d_%H%M%S)_$$"
  RESTORE_TMP=$(mktemp "$SB_DIR/.restore.XXXXXX") || exit 1
  cp -p "$SB_CFG" "$BEFORE_RESTORE" || { rm -f "$RESTORE_TMP"; exit 1; }
  cp -p "$BAK_FULL" "$RESTORE_TMP" || { rm -f "$RESTORE_TMP"; exit 1; }
  chmod 600 "$RESTORE_TMP" || { rm -f "$RESTORE_TMP"; exit 1; }
  mv -f "$RESTORE_TMP" "$SB_CFG" || exit 1
  if ! restart_sb; then
    RESTORE_TMP=$(mktemp "$SB_DIR/.restore.XXXXXX") || exit 1
    cp -p "$BEFORE_RESTORE" "$RESTORE_TMP" && mv -f "$RESTORE_TMP" "$SB_CFG"
    restart_sb >/dev/null 2>&1 || true
    echo "ERROR: 历史配置重载失败，已恢复本次变更前配置" >&2
    exit 1
  fi
  echo "已恢复历史备份 $BAK_NAME 并重启 sing-box"
  exit 0
fi

if [ "$ACTION" = "check" ]; then
  RELAY_CFG="${SB_DIR}/relay.json"
  if check_sb_cfg "$SB_CFG"; then
    if [ -f "$RELAY_CFG" ]; then
      echo "Alpine sing-box 配置语法 100% 校验通过（含 relay.json）"
    else
      echo "Alpine sing-box 配置语法 100% 校验通过"
    fi
    exit 0
  fi
  exit 1
fi

if [ "$ACTION" = "restart" ]; then
  restart_sb
  exit $?
fi

if [ "$ACTION" = "ports" ]; then
  (ss -tulnp 2>/dev/null || netstat -tulnp 2>/dev/null)
  exit 0
fi

if [ "$ACTION" = "logs" ]; then
  LINES="${EXTRA:-150}"
  case "$LINES" in ''|*[!0-9]*) LINES=150 ;; esac
  for lf in /var/log/sing-box.log /var/log/sing-box/sing-box.log; do
    if [ -f "$lf" ]; then
      tail -n "$LINES" "$lf"
      exit 0
    fi
  done
  if command -v journalctl >/dev/null 2>&1; then
    journalctl -u sing-box -n "$LINES" --no-pager 2>/dev/null && exit 0
  fi
  echo "(未找到 /var/log/sing-box.log，可点击上方按钮打开官方 Web 终端查看实时输出)"
  exit 0
fi

if [ "$ACTION" = "audit" ]; then
  ADDR=$(printf '%s' "$EXTRA" | cut -d'|' -f1)
  SEC=$(printf '%s' "$EXTRA" | cut -d'|' -f2)
  [ -z "$ADDR" ] && echo "ERROR: 缺少本地统计地址" >&2 && exit 1
  if command -v curl >/dev/null 2>&1; then
    if [ -n "$SEC" ]; then
      curl -fsS --max-time 4 -H "Authorization: Bearer $SEC" "http://${ADDR}/connections"
    else
      curl -fsS --max-time 4 "http://${ADDR}/connections"
    fi
  else
    echo "ERROR: 容器缺少 curl，无法查询本地统计接口" >&2
    exit 1
  fi
  exit $?
fi

if [ "$ACTION" = "close_conn" ]; then
  ADDR=$(printf '%s' "$EXTRA" | cut -d'|' -f1)
  SEC=$(printf '%s' "$EXTRA" | cut -d'|' -f2)
  CID=$(printf '%s' "$EXTRA" | cut -d'|' -f3)
  [ -z "$ADDR" ] && echo "ERROR: 缺少本地统计地址" >&2 && exit 1
  if [ "$CID" = "__ALL__" ]; then
    TARGET_URL="http://${ADDR}/connections"
  else
    TARGET_URL="http://${ADDR}/connections/${CID}"
  fi
  if command -v curl >/dev/null 2>&1; then
    if [ -n "$SEC" ]; then
      curl -fsS --max-time 4 -X DELETE -H "Authorization: Bearer $SEC" "$TARGET_URL"
    else
      curl -fsS --max-time 4 -X DELETE "$TARGET_URL"
    fi
  else
    echo "ERROR: 容器缺少 curl" >&2
    exit 1
  fi
  exit $?
fi

if [ "$ACTION" = "probe_capabilities" ]; then
  OS_NAME=$(grep -m1 '^PRETTY_NAME=' /etc/os-release 2>/dev/null | cut -d= -f2- | tr -d '"')
  OS_ID=$(grep -m1 '^ID=' /etc/os-release 2>/dev/null | cut -d= -f2- | tr -d '"')
  OS_VER=$(grep -m1 '^VERSION_ID=' /etc/os-release 2>/dev/null | cut -d= -f2- | tr -d '"')
  [ -z "$OS_NAME" ] && OS_NAME="$(uname -s 2>/dev/null || echo Linux)"
  KERNEL=$(uname -r 2>/dev/null || echo "unknown")
  ARCH=$(uname -m 2>/dev/null || echo "unknown")

  INIT_SYS="unknown"
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
    INIT_SYS="systemd"
  elif command -v rc-service >/dev/null 2>&1 || [ -d /etc/init.d ]; then
    if command -v rc-service >/dev/null 2>&1; then
      INIT_SYS="openrc"
    else
      INIT_SYS="sysvinit"
    fi
  fi

  FIREWALL="none"
  if command -v ufw >/dev/null 2>&1; then
    FIREWALL="ufw"
  elif command -v nft >/dev/null 2>&1; then
    FIREWALL="nftables"
  elif command -v iptables >/dev/null 2>&1; then
    FIREWALL="iptables"
  fi

  SB_BIN=$(find_sb_bin)
  SB_VER=""
  [ -n "$SB_BIN" ] && SB_VER=$("$SB_BIN" version 2>/dev/null | head -n 1)

  SB_SCRIPT="false"
  if command -v sb >/dev/null 2>&1 || [ -x /usr/local/bin/sb ] || [ -d /etc/sing-box/conf ]; then
    SB_SCRIPT="true"
  fi

  SUI_INSTALLED="false"
  SUI_VER=""
  if [ -x /usr/local/s-ui/sui ] || [ -f /etc/systemd/system/s-ui.service ] || [ -x /etc/init.d/s-ui ] || command -v s-ui >/dev/null 2>&1; then
    SUI_INSTALLED="true"
    [ -x /usr/local/s-ui/sui ] && SUI_VER=$(/usr/local/s-ui/sui -v 2>/dev/null | head -n 1)
  fi

  XUI_INSTALLED="false"
  XUI_VER=""
  if [ -x /usr/local/x-ui/x-ui ] || [ -f /etc/systemd/system/x-ui.service ] || [ -x /etc/init.d/x-ui ] || command -v x-ui >/dev/null 2>&1; then
    XUI_INSTALLED="true"
    [ -x /usr/local/x-ui/x-ui ] && XUI_VER=$(/usr/local/x-ui/x-ui -v 2>/dev/null | head -n 1)
  fi

  XRAY_BIN=""
  for xp in /usr/local/x-ui/bin/xray-linux-amd64 /usr/local/x-ui/bin/xray-linux-arm64 /usr/local/bin/xray /usr/bin/xray; do
    if [ -x "$xp" ]; then XRAY_BIN="$xp"; break; fi
  done
  [ -z "$XRAY_BIN" ] && XRAY_BIN=$(command -v xray 2>/dev/null || echo "")
  XRAY_VER=""
  [ -n "$XRAY_BIN" ] && XRAY_VER=$("$XRAY_BIN" version 2>/dev/null | head -n 1)

  HOST_API_OK="false"
  if [ "$API_OVERRIDE" != "__NONE__" ]; then
    PROBE_API=$(http_get "${HOST_EXIT_API}/usage" 3 2>/dev/null || http_get "${HOST_EXIT_API}/status" 3 2>/dev/null || http_get "${HOST_EXIT_API}/exits" 3 2>/dev/null || true)
    [ -n "$PROBE_API" ] && HOST_API_OK="true"
  fi

  echo "OS_NAME=$OS_NAME"
  echo "OS_ID=$OS_ID"
  echo "OS_VER=$OS_VER"
  echo "KERNEL=$KERNEL"
  echo "ARCH=$ARCH"
  echo "INIT_SYS=$INIT_SYS"
  echo "FIREWALL=$FIREWALL"
  echo "SB_BIN=$SB_BIN"
  echo "SB_VER=$SB_VER"
  echo "SB_SCRIPT=$SB_SCRIPT"
  echo "SUI_INSTALLED=$SUI_INSTALLED"
  echo "SUI_VER=$SUI_VER"
  echo "XUI_INSTALLED=$XUI_INSTALLED"
  echo "XUI_VER=$XUI_VER"
  echo "XRAY_BIN=$XRAY_BIN"
  echo "XRAY_VER=$XRAY_VER"
  echo "CFG_PATH=$SB_CFG"
  echo "HOST_API_OK=$HOST_API_OK"
  exit 0
fi

if [ "$ACTION" = "exit_status" ]; then
  EXITS_JSON=$(http_get "${HOST_EXIT_API}/exits" 6 2>/dev/null || true)
  OUT=$(http_get "${HOST_EXIT_API}/usage" 10 2>/dev/null || true)
  if [ -n "$OUT" ] && printf '%s' "$OUT" | grep -q '当前出口'; then
    echo "KIND=global"
    printf '%s\n' "$OUT"
    if [ -n "$EXITS_JSON" ]; then
      printf '\n===NODEDECK_EXITS_JSON===\n%s\n' "$EXITS_JSON"
    fi
    exit 0
  fi
  OUT2=$(http_get "${HOST_EXIT_API}/status" 10 2>/dev/null || true)
  if [ -n "$OUT2" ] && (printf '%s' "$OUT2" | grep -q '"mode"' || printf '%s' "$OUT2" | grep -q '"currentExit"' || printf '%s' "$OUT2" | grep -q '"exits"'); then
    if printf '%s' "$OUT2" | grep -q '"exits"'; then
      echo "KIND=custom"
    else
      echo "KIND=jp"
    fi
    printf '%s\n' "$OUT2"
    if [ -n "$EXITS_JSON" ]; then
      printf '\n===NODEDECK_EXITS_JSON===\n%s\n' "$EXITS_JSON"
    fi
    exit 0
  fi
  if [ -n "$EXITS_JSON" ]; then
    echo "KIND=custom"
    printf '%s\n' "$EXITS_JSON"
    exit 0
  fi
  echo "KIND=none"
  exit 0
fi

if [ "$ACTION" = "exit_latency" ]; then
  http_get "${HOST_EXIT_API}/latency" 20
  exit $?
fi

if [ "$ACTION" = "exit_switch" ]; then
  case "$EXTRA" in
    ''|*[!a-zA-Z0-9_-]*) echo "ERROR: 非法出口代号 $EXTRA" >&2; exit 2 ;;
  esac
  if [ "${#EXTRA}" -gt 32 ]; then
    echo "ERROR: 出口代号超长 $EXTRA" >&2
    exit 2
  fi
  RES=$(http_get "${HOST_EXIT_API}/switch/${EXTRA}" 20)
  printf '%s' "$RES" | grep -q '"ok"[ ]*:[ ]*true' || { echo "ERROR: 宿主机返回切换失败: $RES" >&2; exit 1; }
  echo "$RES"
  exit 0
fi

if [ "$ACTION" = "exit_diag" ]; then
  OUT=$(http_get "${HOST_EXIT_API}/diagnostics" 120 2>/dev/null || true)
  if [ -n "$OUT" ]; then
    printf '%s\n' "$OUT"
    exit 0
  fi
  http_get "${HOST_EXIT_API}/test" 120
  exit $?
fi

if [ "$ACTION" = "telemetry_caps" ]; then
  if [ -x /usr/local/bin/nodedeck-telemetry.sh ]; then
    /usr/local/bin/nodedeck-telemetry.sh --caps
    exit $?
  fi
  SUP="none"
  if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
    SUP="systemd"
  elif command -v rc-service >/dev/null 2>&1; then
    SUP="openrc"
  fi
  SCHEMA=0
  [ -f /usr/local/bin/nodedeck-ledger.sh ] && SCHEMA=2
  printf '{"schema":%s,"transport":"posix","supervisor":"%s","methods":["icmp"],"features":["ledgerV2"],"lastHeartbeatAtMs":0}\n' "$SCHEMA" "$SUP"
  exit 0
fi

if [ "$ACTION" = "telemetry_page" ]; then
  STREAM=$(printf '%s' "$EXTRA" | cut -d'|' -f1)
  FROM_S=$(printf '%s' "$EXTRA" | cut -d'|' -f2)
  TO_S=$(printf '%s' "$EXTRA" | cut -d'|' -f3)
  CUR=$(printf '%s' "$EXTRA" | cut -d'|' -f4)
  LOOKBACK=$(printf '%s' "$EXTRA" | cut -d'|' -f5)
  case "$LOOKBACK" in ''|*[!0-9]*) LOOKBACK=0 ;; esac
  if [ "$LOOKBACK" -gt 0 ]; then
    FROM_S=$(($(date +%s) - LOOKBACK))
    TO_S=$(($(date +%s) + 5))
  fi
  if [ -x /usr/local/bin/nodedeck-telemetry.sh ]; then
    /usr/local/bin/nodedeck-telemetry.sh --page "${STREAM:-metrics}" "${FROM_S:-0}" "${TO_S:-9999999999}" "${CUR:-0}" 512 "$LOOKBACK"
    exit $?
  fi
  METRICS_F="${SB_DIR}/metrics_history.jsonl"
  [ ! -f "$METRICS_F" ] && [ -f /var/lib/nodedeck/metrics_history.jsonl ] && METRICS_F="/var/lib/nodedeck/metrics_history.jsonl"
  NOW_S=$(date +%s)
  printf '{"schema":2,"format":"v2","serverNowMs":%s000,"rows":[' "$NOW_S"
  if [ "$STREAM" = "metrics" ] && [ -f "$METRICS_F" ]; then
    awk -v from="${FROM_S:-0}" -v to="${TO_S:-9999999999}" -v cur="${CUR:-0}" '
      NR > cur {
        if (match($0, /"t":[0-9]+/)) {
          ts = substr($0, RSTART+4, RLENGTH-4) + 0
          if (ts >= from && ts <= to) {
            if (cnt >= 512) { more=1; exit }
            if (cnt > 0) printf ","
            printf "%s", $0
            cnt++
            last=NR
          }
        }
      }
      END {
        if (more) printf "],\"nextCursor\":%d,\"complete\":false}\n", last
        else printf "],\"nextCursor\":null,\"complete\":true}\n"
      }
    ' "$METRICS_F"
  else
    printf '],"nextCursor":null,"complete":true}\n'
  fi
  exit 0
fi

echo "ERROR: 未知动作 $ACTION" >&2
exit 1
