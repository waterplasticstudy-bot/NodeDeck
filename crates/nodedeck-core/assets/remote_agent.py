"""NodeDeck 远端 VPS 采集与配置守护脚本（经持久加密 SSH 管道按行 JSON-RPC 运行，零远端落盘）。"""

import base64
import calendar
import datetime
import glob
import contextlib
import functools
import gzip
import json
import ipaddress
import os
import re
import secrets
import shlex
import shutil
import socket
import struct
import subprocess
import sys
import time
import tempfile
import urllib.request
import uuid
import threading

# ---------- 集中常量定义（铁律 #2） ----------
SINGBOX_BIN = "/usr/local/bin/sing-box"          # VPS sing-box 默认可执行文件路径
SINGBOX_BIN_CANDIDATES = (
    "/usr/local/bin/sing-box",
    "/usr/bin/sing-box",
)                                                # sing-box 二进制回退路径（兼容官方 APT 与手装）
PROTO_UFW_TRANSPORTS = {
    "hysteria2": ("udp",),
    "tuic": ("udp",),
    "wireguard": ("udp",),
    "shadowsocks": ("tcp", "udp"),
}                                                # 协议对应 UFW 放行传输层映射（未命中默认 tcp）
SINGBOX_DIR = "/etc/sing-box"
if not os.path.isfile(f"{SINGBOX_DIR}/config.json") and os.path.isfile("/usr/local/etc/sing-box/config.json"):
    SINGBOX_DIR = "/usr/local/etc/sing-box"
CONFIG_PATH = f"{SINGBOX_DIR}/config.json"        # sing-box 主配置文件
# sing-box -C 会把目录中的每个 .json 当配置合并。新归档使用非配置后缀。
DISABLED_USERS_PATH = f"{SINGBOX_DIR}/disabled_users.archive"
LEGACY_DISABLED_USERS_FILE = "disabled_users.json"
BACKUP_PREFIX = "config.json.bak."               # 自动备份文件前缀
WG_LATENCY_MAX_AGE_SEC = 300                 # Low-frequency private tunnel sample freshness.
ROUTE_MAX_HOPS = 24                           # One interactive trace, two packets per hop.
ROUTE_TIMEOUT_SEC = 54
HISTORY_READ_BLOCK_BYTES = 64 * 1024
HISTORY_BOUNDARY_SAMPLE_BYTES = 4096
HISTORY_PAGE_MAX_ROWS = 4096
HISTORY_PAGE_MAX_BYTES = 2 * 1024 * 1024
HISTORY_GZIP_MAX_BYTES = 90 * 1024  # Base64 remains below 120 KiB.
WG_DF_PAYLOAD = 1292
# Manual packet-loss RPC mirrors the domain payload limits; no daemon scheduling.
PACKET_LOSS_PUBLIC_SIZES = (56, 512, 1400)
PACKET_LOSS_WG_SIZES = (56, 512, WG_DF_PAYLOAD)
PACKET_LOSS_MAX_PUBLIC_SIZE = 1472
PACKET_LOSS_MAX_WG_SIZE = 1292
PACKET_LOSS_MIN_SIZE = 32
PACKET_LOSS_COUNT_RANGE = range(5, 21)
PACKET_LOSS_TIMEOUT_SEC = 25
PACKET_LOSS_DISCOVERY_TIMEOUT_SEC = 5
WG_PRIVATE_CIDRS = tuple(ipaddress.ip_network(cidr) for cidr in ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"))
MAX_BACKUP_KEEP = 10                             # 自动滚动保留的备份份数
MAX_BACKUP_VIEW = 12                             # 前端界面展示的最近备份条数
SECURITY_CACHE_TTL_SEC = 300                      # 安全体检（UFW/fail2ban/last）缓存秒数
# TCP/UDP 累计计数来自内核 SNMP，窗口仅比较同一探针进程内连续有效采样；重启或计数回退不推算窗口。
TCP_SNMP_PATH = "/proc/net/snmp"                 # 只读 TCP/UDP 协议栈计数，不触发网络请求
TCP_PROC_PATHS = ("/proc/net/tcp", "/proc/net/tcp6")  # 只读 TCP 连接状态表（ESTABLISHED/SYN_RECV/TIME_WAIT）
VIRTUAL_IFACE_PREFIXES = (
    "lo",
    "wg",
    "usvpswg",
    "tun",
    "tap",
    "docker",
    "veth",
    "br-",
    "virbr",
    "tailscale", "zt", "utun", "cni", "flannel",
)                                                # 识别物理主网卡时排除的虚拟/隧道接口前缀
SSH_CONFIG_PATH = "/etc/ssh/sshd_config"          # sshd -T 不可用时的只读鉴权策略来源
SSH_CONFIG_DROPIN_GLOB = "/etc/ssh/sshd_config.d/*.conf"  # 兼容发行版拆分的 SSH 配置
MAX_AUDIT_CONNECTIONS = 200                      # 审计接口返回的最大实时连接条数
HOP_CONNECT_TIMEOUT_SEC = 3                     # 每次 TCP 握手连接超时
HOP_MAX_SAMPLE_COUNT = 5                        # 每次诊断允许的最多握手次数
DEFAULT_LISTEN_PORT = 8443                       # 默认主入站端口
STANDARD_TLS_PORT = 443                          # 允许的标准 HTTPS/TLS 入站端口
MIN_HIGH_LISTEN_PORT = 1024                      # 常规高位监听端口下限
DEFAULT_SNI = "www.microsoft.com"                # 默认 Reality 伪装域名
DEFAULT_VLESS_FLOW = "xtls-rprx-vision"          # 默认 VLESS 流控
SS2022_METHOD = "2022-blake3-aes-128-gcm"        # 新增 Shadowsocks-2022 加密套件
# TLS 入站允许值与证书存储位置，保持与桌面常量注册表一致。
TLS_INBOUND_PROTOS = ("hysteria2", "tuic", "anytls", "trojan", "vmess")
CERT_DIR = "/etc/sing-box/certs"
ACME_DATA_DIR = "/var/lib/sing-box/acme"
DEFAULT_WS_PATH = "/nodedeck"
DOMAIN_PATTERN = r"(?=.{1,253}\Z)(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+[A-Za-z](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?"
PROBE_INTERFACE_PATTERN = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,14}\Z")
_CONFIG_LOCK = threading.RLock()               # 串行化同一个 RPC 进程中的配置事务
_CONFIG_TRANSACTION = threading.local()        # 仅持锁线程的嵌套调用可复用跨进程目录锁
# 与 describe_singbox_rule 的展示字段对齐。只允许指定字段承载同类型扁平数组。
_RULE_LIST_FIELDS = ("protocol", "network", "port", "domain_suffix", "auth_user")
_RULE_VIEW_FIELDS = ("action", "outbound", "ip_is_private", "strategy") + _RULE_LIST_FIELDS
_CONFIG_FIELD_TYPES = {"port": int, "listen_port": int, "ip_is_private": bool}
_MEMBER_FIELDS = ("name", "username", "uuid", "flow")
LEDGER_DIR = "/var/lib/nodedeck"                 # 持久化成员流量账本目录
LEDGER_JSON_PATH = "/var/lib/nodedeck/traffic_ledger.json"  # 持久化流量账本文件
LEDGER_FALLBACK_JSON_PATH = "/etc/sing-box/traffic_ledger.json"  # POSIX 账本兼容路径
METRICS_HISTORY_PATH = "/var/lib/nodedeck/metrics_history.jsonl"  # 持久化系统时序环形历史（1 分钟粒度）
STORAGE_POLICY_PATH = "/var/lib/nodedeck/storage_policy.json"     # 历史保留与自动清理策略
LEDGER_BIN_PATH = "/usr/local/bin/nodedeck-ledger.py"       # Python 账本后台守护脚本
LEDGER_SH_BIN_PATH = "/usr/local/bin/nodedeck-ledger.sh"    # POSIX sh 账本后台守护脚本
LEDGER_SERVICE_PATH = "/etc/systemd/system/nodedeck-ledger.service"  # systemd 服务单元
LEDGER_SCHEMA_VERSION = 2                        # 支持 24h 时序与成员 IP 并发轨迹的守护版本
HISTORY_DEFAULT_RETENTION_DAYS = 7               # 默认保留天数（1–30）
HISTORY_ALLOWED_RETENTION_DAYS = (1, 3, 7, 14, 30)  # 允许设置的保留天数白名单
HISTORY_MAX_BYTES = 2 * 1024 * 1024              # 历史存储目录硬上限（2 MB）
HISTORY_MAX_SAMPLES = 10080                      # 最大保留采样点数（7 天 × 1440 分钟）
HISTORY_MAX_RESPONSE_POINTS = 360                # 单次返回给桌面端的最大降采样点数
LOW_DISK_FREE_BYTES = 512 * 1024 * 1024          # 根分区剩余空间低于 512 MB 触发低盘保护
HIGH_DISK_USED_PCT = 92.0                        # 根分区占用 >= 92% 触发低盘保护
LEDGER_STALE_SEC = 180                           # 守护进程超过 180 秒未落盘触发异常告警
MAX_RECENT_IPS_PER_USER = 24                     # 单成员最多保留的最近来源 IP 条数
MAX_CONCURRENT_EVENTS = 50                       # 远端最多保留的并发共用事件条数
IPINFO_URL = "https://ipinfo.io/json"            # 出口 IP 主查询接口
IPAPI_URL = (
    "http://ip-api.com/json/?fields=status,country,countryCode,regionName,city,"
    "isp,org,as,timezone,lat,lon,mobile,proxy,hosting,query"
)                                                # 出口 IP 风险属性交叉校验接口

# 位置历史上报与 A-GPS/设备定位域名过滤规则（VPS 侧防送中规则，与客户端导出常量严格对齐）
ANTI_CHINA_DOMAINS = [
    "locationhistory-pa.googleapis.com",
    "footprints-pa.googleapis.com",
    "timeline.google.com",
    "locationreporting-pa.googleapis.com",
    "geomobileservices-pa.googleapis.com",
    "gls.android.com",
    "supl.google.com",
    "gllto.glpals.com",
    "gllto1.glpals.com",
    "gllto2.glpals.com",
    "location.services.mozilla.com",
    "gs-loc.apple.com",
    "gs-loc-cn.apple.com",
]
SUSPICIOUS_LOCATION_RE = re.compile(
    r"(locationhistory|geolocation|geomobileservices|footprints-pa|timeline\.google|locationreporting"
    r"|gls\.android\.com|supl\.google\.com|glpals\.com|location\.services\.mozilla\.com|gs-loc(?:-cn)?\.apple\.com)",
    re.I,
)

_CPU_LOCK = threading.Lock()
_VNSTAT_LOCK = threading.Lock()
_MAINTENANCE_LOCK = threading.Lock()
AGENT_EPOCH = uuid.uuid4().hex
CPU_HISTORY_TTL_SEC = 90
STORAGE_CACHE_TTL_SEC = 30
VNSTAT_CACHE_TTL_SEC = 120
CONTROL_TIMEOUT_SEC = 1.2
V3_MAX_BYTES = 4 * 1024 * 1024
CYCLE_V3_BIN = "/usr/local/bin/nodedeck-telemetry.py"
CYCLE_DEFAULT_TZ_OFFSET_MIN = 480
CYCLE_MAX_BYTES = 10_000_000_000_000_000
CYCLE_APPLY_WAIT_SEC = 2.0
CYCLE_WRAP32_FLOOR = (1 << 32) - (1 << 29)
CYCLE_WRAP32_CEIL = 1 << 29

# 服务端性能与双栈安全基线常量（与 Rust constants.rs 严格对齐）
SERVER_TUNING_SSRF_CIDRS = ("100.64.0.0/10", "::ffff:0:0/96")
SERVER_TUNING_DOH_PRIMARY_HOST = "8.8.8.8"
SERVER_TUNING_DOH_FALLBACK_HOST = "1.1.1.1"
SERVER_TUNING_DOH_PATH = "/dns-query"
SERVER_TUNING_DNS_CACHE_CAPACITY = 8192
SERVER_TUNING_GOGC = 200
SERVER_TUNING_NICE = -5
SERVER_TUNING_TCP_BASE_MSS = 1280
SERVER_TUNING_TCP_MTU_PROBE_FLOOR = 1280
SERVER_TUNING_TCP_REORDERING = 10
SERVER_TUNING_NETDEV_BUDGET_USECS = 8000
SERVER_TUNING_NETDEV_BUDGET = 600
SERVER_TUNING_SMALL_MEM_MIB = 1024
SERVER_TUNING_SYSCTL_PATH = "/etc/sysctl.d/99-nodedeck-tuning.conf"
SERVER_TUNING_NIC_SERVICE_PATH = "/etc/systemd/system/nodedeck-nic-tuning.service"
SERVER_TUNING_SINGBOX_DROPIN_PATH = "/etc/systemd/system/sing-box.service.d/99-nodedeck-perf.conf"
SERVER_TUNING_JOURNALD_DROPIN_PATH = "/etc/systemd/journald.conf.d/99-nodedeck.conf"
SERVER_TUNING_DISABLE_V6_SYSCTL_PATH = "/etc/sysctl.d/99-nodedeck-no-linklocal-v6.conf"
SERVER_TUNING_BACKUP_ROOT = "/var/lib/nodedeck/tuning-backups"
SERVER_TUNING_ROLES = ("front", "landing", "standalone")

STATE = {
    "cpu_last_pct": None,
    "cpu_last_ts": None,
    "cpu_source": "jiffies",
    "storage_cache": None,
    "cpu_prev": None,
    "tcp_prev": None,
    "sec_cache": None,
    "sec_ts": 0.0,
    "vnstat_ts": 0.0,
    "vnstat_data": None,
    "os_name": None,
    "sb_ver": None,
    "vnstat_iface": None,
}


def run_cmd(cmd, timeout=8):
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
        return proc.stdout.strip(), proc.stderr.strip(), proc.returncode
    except Exception as exc:
        return "", str(exc), 1


def read_cpu_stat():
    with open("/proc/stat", "r", encoding="utf-8") as f:
        parts = [int(x) for x in f.readline().split()[1:9]]
    return parts[3] + parts[4], sum(parts)


def _recent_cpu():
    # B1: v3 compact x[0] is measured in tenths of a percent.
    try:
        with open(os.path.join(LEDGER_DIR, "v3", "metrics_history.jsonl"), "rb") as f:
            f.seek(max(0, os.fstat(f.fileno()).st_size - 8192))
            lines = f.readlines()
    except OSError:
        return None
    for line in reversed(lines):
        try:
            row = json.loads(line)
            if row.get("v", 3) != 3 or not 0 <= time.time() - row["t"] <= CPU_HISTORY_TTL_SEC:
                continue
            value = float(row["x"][0]) / 10 if "x" in row else float(row["cpu"])
            if 0 <= value <= 100:
                return value
        except (KeyError, ValueError, TypeError, IndexError, AttributeError):
            continue
    return None


def get_cpu_pct():
    with _CPU_LOCK:
        last = STATE["cpu_last_ts"]
        if last is not None and time.monotonic() - last < 1:
            return STATE["cpu_last_pct"], STATE["cpu_source"]
        prev = STATE["cpu_prev"]
        now = read_cpu_stat()
        source = "jiffies"
        if prev is None:
            initial = _recent_cpu()
            if initial is not None:
                STATE["cpu_last_pct"] = initial
                source = "history"
            else:
                prev = now
                time.sleep(0.20)
                now = read_cpu_stat()
        if prev is not None:
            total = now[1] - prev[1]
            idle = now[0] - prev[0]
            if total > 0 and 0 <= idle <= total:
                STATE["cpu_last_pct"] = round(100.0 * (1 - idle / total), 1)
        STATE.update(cpu_prev=now, cpu_last_ts=time.monotonic(), cpu_source=source)
        return STATE["cpu_last_pct"], source


def get_os_name():
    if STATE["os_name"]:
        return STATE["os_name"]
    name = "Ubuntu"
    if os.path.exists("/etc/os-release"):
        with open("/etc/os-release", "r", encoding="utf-8") as f:
            for line in f:
                if line.startswith("PRETTY_NAME="):
                    name = line.split("=", 1)[1].strip().strip('"')
                    break
    STATE["os_name"] = name
    return name


def resolve_singbox_bin():
    found = shutil.which("sing-box")
    if found:
        return found
    for candidate in SINGBOX_BIN_CANDIDATES:
        if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate
    return SINGBOX_BIN


def get_sb_ver():
    if STATE["sb_ver"]:
        return STATE["sb_ver"]
    out, _, _ = run_cmd([resolve_singbox_bin(), "version"])
    if not out:
        return "unknown"
    STATE["sb_ver"] = out.splitlines()[0]
    return STATE["sb_ver"]


def get_wg_tunnel_info(light=False):
    """Read one WG snapshot and project only public fields from the dump."""
    if not shutil.which("wg"):
        return None
    output, _, rc = run_cmd(["wg", "show", "all", "dump"], timeout=3)
    if rc:
        return None
    now_sec = int(time.time())
    by_name = {}
    for line in output.splitlines():
        columns = line.split("\t")
        if not columns or not PROBE_INTERFACE_PATTERN.fullmatch(columns[0]):
            continue
        name = columns[0]
        # Interface: name/private/public/port/fwmark. Never retain private or PSK columns.
        if len(columns) == 5:
            by_name[name] = {"name": name, "publicKeyPrefix": columns[2][:8],
                             "listenPort": int(columns[3]) if columns[3].isdigit() else 0, "peers": []}
        elif len(columns) == 9 and name in by_name:
            handshake = int(columns[5]) if columns[5].isdigit() else 0
            peer = {"latestHandshake": handshake,
                    "handshakeAgeSec": max(0, now_sec - handshake) if handshake else None}
            if not light:
                endpoint = "" if columns[3] == "(none)" else columns[3]
                match = re.fullmatch(r"(?:\[([0-9a-fA-F:.]+)\]|([0-9.]+)):(\d{1,5})", endpoint)
                host, port = "", 0
                if match and 0 < int(match[3]) <= 65535:
                    try:
                        host, port = str(ipaddress.ip_address(match[1] or match[2])), int(match[3])
                    except ValueError:
                        pass
                allowed = []
                for raw in columns[4].split(","):
                    try:
                        allowed.append(str(ipaddress.ip_network(raw, strict=False)))
                    except ValueError:
                        pass
                peer.update(publicKeyPrefix=columns[1][:8], endpoint=endpoint if host else "",
                            endpointHost=host, endpointPort=port, allowedIps=allowed,
                            rxBytes=int(columns[6]) if columns[6].isdigit() else 0,
                            txBytes=int(columns[7]) if columns[7].isdigit() else 0)
            by_name[name]["peers"].append(peer)
    interfaces = list(by_name.values())
    if not interfaces:
        return None
    peers = [peer for interface in interfaces for peer in interface["peers"]]
    primary = interfaces[0]
    first = primary["peers"][0] if primary["peers"] else {}
    if light:
        return {"active": True, "interface": primary["name"], "interfaces": interfaces,
                "handshakeAgeSec": first.get("handshakeAgeSec"), "peerCount": len(peers)}
    full = any("0.0.0.0/0" in peer["allowedIps"] or "::/0" in peer["allowedIps"] for peer in peers)
    return {"active": True, "role": "client_full_tunnel" if full else "server" if any(i["listenPort"] for i in interfaces) else "peer",
        "interface": primary["name"], "listenPort": primary["listenPort"], "endpoint": first.get("endpoint", ""),
        "endpointHost": first.get("endpointHost", ""), "endpointPort": first.get("endpointPort", 0),
        "handshakeAgeSec": first.get("handshakeAgeSec"), "rxBytes": sum(p["rxBytes"] for p in peers),
        "txBytes": sum(p["txBytes"] for p in peers), "peerCount": len(peers), "interfaces": interfaces}


def recent_wg_latency():
    try:
        with open(os.path.join(LEDGER_DIR, "v3", "metrics_history.jsonl"), "rb") as stream:
            stream.seek(max(0, os.fstat(stream.fileno()).st_size - 8192))
            lines = stream.readlines()
        for line in reversed(lines):
            try:
                row = json.loads(line)
                age = time.time() - row["t"]
                if age > WG_LATENCY_MAX_AGE_SEC:
                    return None
                if age < 0:
                    continue
                measurement = row.get("wireguard")
                value = measurement.get("rttMs") if isinstance(measurement, dict) else None
                if isinstance(value, (int, float)) and not isinstance(value, bool) and 0 <= value < float("inf"):
                    return value
                continue
            except (ValueError, TypeError, KeyError, AttributeError):
                continue
    except OSError:
        pass
    return None


def get_conntrack_info():
    """只读采集 Linux NAT conntrack 当前活跃条目数与表上限，无模块时静默返回 None。"""
    try:
        with open("/proc/sys/net/netfilter/nf_conntrack_count", "r", encoding="utf-8") as f:
            count = int(f.read().strip())
        with open("/proc/sys/net/netfilter/nf_conntrack_max", "r", encoding="utf-8") as f:
            max_cnt = int(f.read().strip())
        if max_cnt <= 0:
            return None
        return {
            "count": count,
            "max": max_cnt,
            "percent": round(100.0 * count / max_cnt, 1),
        }
    except Exception:
        return None


def _compute_cycle_key(now_sec, reset_day=1, tz_offset_min=CYCLE_DEFAULT_TZ_OFFSET_MIN):
    day = max(1, min(31, int(reset_day or 1)))
    mins = max(-720, min(840, int(tz_offset_min if tz_offset_min is not None else CYCLE_DEFAULT_TZ_OFFSET_MIN)))
    tz = datetime.timezone(datetime.timedelta(minutes=mins))
    dt = datetime.datetime.fromtimestamp(max(0, int(now_sec)), tz)
    eff_day = min(day, calendar.monthrange(dt.year, dt.month)[1])
    if dt.day >= eff_day:
        sy, sm, sd = dt.year, dt.month, eff_day
    else:
        sy, sm = (dt.year - 1, 12) if dt.month == 1 else (dt.year, dt.month - 1)
        sd = min(day, calendar.monthrange(sy, sm)[1])
    return f"{sy:04d}-{sm:02d}-{sd:02d}"


def _calc_cycle_delta(prev_raw, cur_raw):
    if prev_raw is None or cur_raw is None or prev_raw < 0 or cur_raw < 0:
        return 0
    if cur_raw >= prev_raw:
        return cur_raw - prev_raw
    if CYCLE_WRAP32_FLOOR <= prev_raw < (1 << 32) and cur_raw < CYCLE_WRAP32_CEIL:
        return ((1 << 32) - prev_raw) + cur_raw
    return cur_raw


def get_cycle_traffic_monthly(iface, cur_rx=None, cur_tx=None):
    """优先读取 v3 守护按账单日维护的抗重启账期累计，并叠加实时未落盘网卡增量。"""
    path = os.path.join(LEDGER_DIR, "v3", "cycle_traffic.json")
    if not os.path.isfile(path) or os.path.islink(path):
        return None
    try:
        if os.path.getsize(path) > 8192:
            return None
        with open(path, "r", encoding="utf-8") as f:
            raw = json.load(f)
        if not isinstance(raw, dict) or raw.get("version") != 1:
            return None
        cycle_key = raw.get("cycleKey")
        rx = raw.get("rxBytes")
        tx = raw.get("txBytes")
        if (
            not isinstance(cycle_key, str) or not re.fullmatch(r"\d{4}-\d{2}-\d{2}", cycle_key)
            or not isinstance(rx, int) or isinstance(rx, bool) or rx < 0
            or not isinstance(tx, int) or isinstance(tx, bool) or tx < 0
        ):
            return None
        configured = bool(raw.get("configured", False))
        seeded_from = raw.get("seededFrom")
        # 若既未配置自定义账单日、又未继承 vnstat 历史且机器装有 vnstat，则让位给 vnstat，绝不把已有月流量覆盖归零
        if not configured and seeded_from not in ("vnstat", "calibration") and shutil.which("vnstat"):
            return None
        reset_day = max(1, min(31, int(raw.get("resetDay", 1) or 1)))
        tz_offset = max(-720, min(840, int(raw.get("tzOffsetMin", CYCLE_DEFAULT_TZ_OFFSET_MIN) if raw.get("tzOffsetMin") is not None else CYCLE_DEFAULT_TZ_OFFSET_MIN)))
        expected = _compute_cycle_key(time.time(), reset_day, tz_offset)
        calibrated_at = raw.get("calibratedAt") if isinstance(raw.get("calibratedAt"), int) and not isinstance(raw.get("calibratedAt"), bool) else None
        if expected > cycle_key:
            live_rx, live_tx, cycle_key, calibrated_at = 0, 0, expected, None
        else:
            live_rx, live_tx = rx, tx
            saved_iface = raw.get("iface")
            last_rx = raw.get("lastRawRx")
            last_tx = raw.get("lastRawTx")
            if (
                iface and saved_iface == iface
                and isinstance(cur_rx, int) and not isinstance(cur_rx, bool) and cur_rx >= 0
                and isinstance(cur_tx, int) and not isinstance(cur_tx, bool) and cur_tx >= 0
                and isinstance(last_rx, int) and not isinstance(last_rx, bool) and last_rx >= 0
                and isinstance(last_tx, int) and not isinstance(last_tx, bool) and last_tx >= 0
            ):
                live_rx += _calc_cycle_delta(last_rx, cur_rx)
                live_tx += _calc_cycle_delta(last_tx, cur_tx)
        return {
            "rxBytes": live_rx,
            "txBytes": live_tx,
            "cycleStart": cycle_key,
            "resetDay": reset_day,
            "tzOffsetMin": tz_offset,
            "calibratedAt": calibrated_at,
            "source": "v3_cycle",
        }
    except (OSError, ValueError, TypeError, OverflowError):
        return None


def get_vnstat_monthly(iface):
    """轻采与完整采集共享同一份网卡月统计，月初立即失效。"""
    if not iface or not shutil.which("vnstat"):
        return None
    with _VNSTAT_LOCK:
        now = time.time()
        month = time.localtime(now)[:2]
        cached_at = STATE["vnstat_ts"]
        if (iface == STATE["vnstat_iface"] and 0 <= now - cached_at < VNSTAT_CACHE_TTL_SEC
                and time.localtime(cached_at)[:2] == month):
            return STATE["vnstat_data"]
        result = _read_vnstat_monthly(iface, month)
        STATE.update(vnstat_iface=iface, vnstat_ts=now, vnstat_data=result)
        return result


def _read_vnstat_monthly(iface, month):
    out, _, rc = run_cmd(["vnstat", "-i", iface, "--json", "m", "1"], timeout=3)
    if rc != 0 or not out:
        return None
    try:
        entry = json.loads(out)["interfaces"][0]["traffic"]["month"][-1]
        date = entry["date"]
        if (int(date["year"]), int(date["month"])) != month:
            return None
        rx, tx = int(entry["rx"]), int(entry["tx"])
        if rx < 0 or tx < 0:
            return None
        return {"rxBytes": rx, "txBytes": tx, "year": month[0], "month": month[1], "source": "vnstat"}
    except (KeyError, IndexError, TypeError, ValueError, OverflowError):
        return None


def _is_virtual_iface(name):
    return (not name or any(name.startswith(prefix) for prefix in VIRTUAL_IFACE_PREFIXES)
            or os.path.exists(os.path.join("/sys/devices/virtual/net", name)))


def physical_interfaces(dev_path="/proc/net/dev"):
    available = {}
    try:
        with open(dev_path, encoding="utf-8") as f:
            for line in f:
                name, _, raw = line.partition(":")
                name, cols = name.strip(), raw.split()
                if not _is_virtual_iface(name) and PROBE_INTERFACE_PATTERN.fullmatch(name) and len(cols) >= 12:
                    available[name] = int(cols[0]) + int(cols[8])
    except (OSError, ValueError):
        pass
    return available


def get_iface(route_path="/proc/net/route", dev_path="/proc/net/dev"):
    # Prefer a physical default route, then the busiest physical interface.
    available = physical_interfaces(dev_path)
    try:
        with open(route_path, encoding="utf-8") as f:
            for line in f:
                cols = line.split()
                if len(cols) >= 2 and cols[1] == "00000000" and cols[0] in available:
                    return cols[0]
    except OSError:
        pass
    return max(available, key=available.get, default="")


def _is_antichina_rule(rule):
    if not isinstance(rule, dict) or "auth_user" in rule:
        return False
    if rule.get("action") != "reject" and rule.get("outbound") != "block":
        return False
    domains = rule.get("domain_suffix", [])
    if isinstance(domains, str):
        domains = [domains]
    if not isinstance(domains, list):
        return False
    matched = set(d for d in domains if isinstance(d, str)) & set(ANTI_CHINA_DOMAINS)
    return ANTI_CHINA_DOMAINS[0] in matched or len(matched) >= 3


def is_antichina_enabled(sc):
    return any(_is_antichina_rule(rule) for rule in sc.get("route", {}).get("rules", []))


def _disabled_users_path():
    legacy = os.path.join(SINGBOX_DIR, LEGACY_DISABLED_USERS_FILE)
    if not os.path.lexists(DISABLED_USERS_PATH) and os.path.lexists(legacy):
        return legacy
    return DISABLED_USERS_PATH


def load_disabled_users(strict=False):
    try:
        with open(_disabled_users_path(), "r", encoding="utf-8") as f:
            users = json.load(f)
        if not isinstance(users, list) or not all(isinstance(item, dict) for item in users):
            raise ValueError("暂停成员归档格式无效")
        return users
    except FileNotFoundError:
        return []
    except (OSError, ValueError) as exc:
        if strict:
            raise RuntimeError("无法读取暂停成员归档，已取消修改") from exc
        return []


def _ufw_transports_for(proto):
    return PROTO_UFW_TRANSPORTS.get(str(proto or "").strip().lower(), ("tcp",))


def _protect_ssh_before_ufw():
    ports = set()
    out, _, _ = run_cmd(["sshd", "-T"], timeout=5)
    for line in out.splitlines():
        parts = line.split()
        if len(parts) == 2 and parts[0] == "port" and parts[1].isdigit():
            ports.add(int(parts[1]))
    connection = os.environ.get("SSH_CONNECTION", "").split()
    if len(connection) == 4 and connection[-1].isdigit():
        ports.add(int(connection[-1]))
    out, _, _ = run_cmd(["ss", "-ltnp"], timeout=5)
    for line in out.splitlines():
        parts = line.split()
        if "sshd" in line and len(parts) >= 4:
            value = parts[3].rsplit(":", 1)[-1]
            if value.isdigit():
                ports.add(int(value))
    ports = {port for port in ports if 1 <= port <= 65535}
    if not ports:
        raise RuntimeError("无法确认活跃 SSH 端口，已阻断 UFW 变更")
    for port in sorted(ports):
        _, _, rc = run_cmd(["ufw", "allow", f"{port}/tcp"], timeout=10)
        if rc:
            raise RuntimeError(f"SSH 端口 {port}/tcp 放行失败（退出码 {rc}）")
    return ports


def _check_singbox_config(path, timeout):
    check = [resolve_singbox_bin(), "check", "-c", path]
    relay = os.path.join(SINGBOX_DIR, "relay.json")
    included = "主配置"
    if os.path.lexists(relay):
        if not os.path.isfile(relay):
            raise RuntimeError("relay.json 文件不可用，已取消操作")
        check.extend(["-c", relay])
        included += "和 relay.json"
    # 校验器的标准错误可能含原始配置值。RPC 只报告失败阶段和退出码。
    _, _, rc = run_cmd(check, timeout=timeout)
    if rc:
        raise RuntimeError(f"sing-box {included}校验未通过（退出码 {rc}），已取消操作")


def _restart_singbox():
    if shutil.which("systemctl"):
        _, _, rc = run_cmd(["systemctl", "reload-or-restart", "sing-box"], timeout=30)
        if not rc:
            _, _, rc = run_cmd(["systemctl", "is-active", "--quiet", "sing-box"], timeout=5)
    elif shutil.which("rc-service"):
        _, _, rc = run_cmd(["rc-service", "sing-box", "restart"], timeout=30)
        if not rc:
            _, _, rc = run_cmd(["rc-service", "sing-box", "status"], timeout=5)
    else:
        raise RuntimeError("未找到 systemd 或 OpenRC 服务")
    if rc:
        raise RuntimeError(f"sing-box 重载或状态检查失败（退出码 {rc}）")


def _apply_ufw(ssh_ports, add, remove, acme, undo):
    """只记录本事务实际新增或删除的业务规则，保留 SSH 与原有规则。"""
    additions = {(add[0], tr) for tr in _ufw_transports_for(add[1])} if add[0] else set()
    if acme:
        additions.update({(80, "tcp"), (443, "tcp")})
    removals = {(remove[0], tr) for tr in _ufw_transports_for(remove[1])} if remove[0] else set()
    for port, transport in sorted(additions | removals):
        if transport == "tcp" and port in ssh_ports:
            continue
        adding = (port, transport) in additions
        rule = f"{port}/{transport}"
        allow = ["ufw", "allow", rule]
        delete = ["ufw", "delete", "allow", rule]
        out, _, rc = run_cmd(allow if adding else delete, timeout=10)
        if rc:
            raise RuntimeError(f"UFW {rule} 变更失败（退出码 {rc}）")
        if "Skipping" not in out and ("Rule added" in out or "Rules updated" in out or "Rule deleted" in out):
            undo.append(delete if adding else allow)


def _serialized_config(function):
    @functools.wraps(function)
    def wrapped(*args, **kwargs):
        with _CONFIG_LOCK:
            if getattr(_CONFIG_TRANSACTION, "active", False):
                return function(*args, **kwargs)
            lock_path = CONFIG_PATH + ".nodedeck-lock"
            try:
                os.mkdir(lock_path, 0o700)
            except FileExistsError as exc:
                raise RuntimeError("配置正在被其他操作修改，请稍后重试") from exc
            _CONFIG_TRANSACTION.active = True
            try:
                return function(*args, **kwargs)
            finally:
                _CONFIG_TRANSACTION.active = False
                os.rmdir(lock_path)
    return wrapped


@contextlib.contextmanager
def _rollback_step(failures, step):
    """独立尝试各项恢复，汇总失败阶段，避免把证书或命令输出复制到 RPC 错误。"""
    try:
        yield
    except Exception as exc:
        failures.append(f"{step}（{type(exc).__name__}）")


def _rollback_ufw(undo, failures):
    with _rollback_step(failures, "UFW SSH 端口保护"):
        active_ssh = _protect_ssh_before_ufw()
        for command in reversed(undo):
            rule = command[-1]
            with _rollback_step(failures, f"UFW {rule}"):
                port, transport = rule.split("/")
                if command[1] == "delete" and transport == "tcp" and int(port) in active_ssh:
                    failures.append(f"UFW {rule}（保留活跃 SSH 端口）")
                    continue
                _, _, rc = run_cmd(command, timeout=10)
                if rc:
                    failures.append(f"UFW {rule}（退出码 {rc}）")


@_serialized_config
def atomic_apply_config(
    sc,
    disabled_users=None,
    ufw_port_add=None,
    ufw_port_del=None,
    ufw_proto_add="tcp",
    ufw_proto_del="tcp",
    skip_ufw=False,
    certificate_args=None,
):
    """备份、临时写入、校验、原子替换、同步重载；失败恢复证书及配置。"""
    ts = datetime.datetime.now().strftime("%Y%m%d_%H%M%S_%f")
    bak_path = f"{CONFIG_PATH}.bak.{ts}"
    shutil.copy2(CONFIG_PATH, bak_path)
    replaced = False
    config_owner = os.stat(CONFIG_PATH)
    temp_path = None
    undo_ufw = []
    rollback_failures = []
    try:
        with _certificate_transaction(certificate_args or {}, rollback_failures):
            fd, temp_path = tempfile.mkstemp(prefix=".config-", dir=SINGBOX_DIR)
            with os.fdopen(fd, "w", encoding="utf-8") as f:
                json.dump(sc, f, indent=2, ensure_ascii=False)
                f.write("\n")
                f.flush()
                os.fsync(f.fileno())
            os.chmod(temp_path, 0o600)
            os.chown(temp_path, config_owner.st_uid, config_owner.st_gid)
            _check_singbox_config(temp_path, timeout=30)
            acme = (certificate_args or {}).get("certMode") == "acme_native"
            if not skip_ufw and (ufw_port_add or ufw_port_del or acme) and shutil.which("ufw"):
                ssh_ports = _protect_ssh_before_ufw()
                _apply_ufw(ssh_ports, (ufw_port_add, ufw_proto_add), (ufw_port_del, ufw_proto_del), acme, undo_ufw)
            os.replace(temp_path, CONFIG_PATH)
            replaced = True
            _restart_singbox()
            if disabled_users is not None:
                # 最后才用同目录 0600 临时文件原子提交，任何前置失败均保留原归档。
                try:
                    _put_control(_disabled_users_path(), disabled_users)
                except OSError as exc:
                    raise RuntimeError("暂停成员归档写入失败") from exc
    except Exception as exc:
        if undo_ufw:
            _rollback_ufw(undo_ufw, rollback_failures)
        if replaced:
            with _rollback_step(rollback_failures, "主配置恢复"):
                fd, restore_path = tempfile.mkstemp(prefix=".restore-", dir=SINGBOX_DIR)
                try:
                    os.close(fd)
                    shutil.copy2(bak_path, restore_path)
                    os.chown(restore_path, config_owner.st_uid, config_owner.st_gid)
                    os.replace(restore_path, CONFIG_PATH)
                finally:
                    with contextlib.suppress(FileNotFoundError):
                        os.unlink(restore_path)
                with _rollback_step(rollback_failures, "恢复后重载 sing-box"):
                    _restart_singbox()
        if rollback_failures:
            raise RuntimeError(
                f"{exc}。回滚失败：{'、'.join(rollback_failures)}。请检查服务及备份 {bak_path}"
            ) from exc
        raise
    finally:
        if temp_path:
            with contextlib.suppress(FileNotFoundError):
                os.unlink(temp_path)

    # 保留期清理失败不改变已提交的事务结果。
    with contextlib.suppress(OSError):
        backups = sorted(f for f in os.listdir(SINGBOX_DIR) if f.startswith(BACKUP_PREFIX))
        for old in backups[:-MAX_BACKUP_KEEP]:
            with contextlib.suppress(OSError):
                os.remove(os.path.join(SINGBOX_DIR, old))

    return bak_path


def get_ssh_password_auth():
    try:
        output, _, status = run_cmd(["sshd", "-T"])
        if status == 0:
            match = re.search(r"^passwordauthentication\s+(yes|no)\s*$", output, re.I | re.M)
            if match:
                return match.group(1).lower()

        # sshd 采用首个全局值，并在 Include 出现处展开配置。无法求值的 Match 块保持未知。
        seen = set()
        values = []
        conditional = False
        has_match_auth = False

        def read_config(filename):
            nonlocal conditional, has_match_auth
            filename = os.path.realpath(filename)
            if filename in seen:
                raise ValueError("SSH Include cycle or repeated source")
            seen.add(filename)
            with open(filename, "r", encoding="utf-8") as config_file:
                for line in config_file:
                    tokens = shlex.split(line, comments=True)
                    if not tokens:
                        continue
                    # Both keyword=value and keyword value are valid in sshd_config.
                    keyword, separator, inline = tokens[0].partition("=")
                    args = ([inline] if separator else []) + tokens[1:]
                    if args and args[0] == "=":
                        args = args[1:]
                    keyword = keyword.lower()
                    if keyword == "match":
                        conditional = True
                    elif keyword == "include":
                        for pattern in args:
                            if not os.path.isabs(pattern):
                                pattern = os.path.join(os.path.dirname(SSH_CONFIG_PATH), pattern)
                            for included in sorted(glob.glob(pattern)):
                                read_config(included)
                    elif keyword == "passwordauthentication":
                        if len(args) != 1 or args[0].lower() not in ("yes", "no"):
                            raise ValueError("Invalid PasswordAuthentication value")
                        if conditional:
                            has_match_auth = True
                        elif not values:
                            values.append(args[0].lower())

        if os.path.isfile(SSH_CONFIG_PATH):
            read_config(SSH_CONFIG_PATH)
        else:
            for filename in sorted(glob.glob(SSH_CONFIG_DROPIN_GLOB)):
                read_config(filename)
        return values[0] if values and not has_match_auth else "unknown"
    except Exception:
        return "unknown"


def get_tcp_retrans():
    try:
        with open(TCP_SNMP_PATH, "r", encoding="utf-8") as snmp_file:
            tcp_lines = [line.split()[1:] for line in snmp_file if line.startswith("Tcp:")]
        if len(tcp_lines) != 2 or len(tcp_lines[0]) != len(tcp_lines[1]):
            raise ValueError("Incomplete TCP SNMP counters")
        counters = dict(zip(tcp_lines[0], tcp_lines[1]))
        now = (int(counters["OutSegs"]), int(counters["RetransSegs"]))
        if min(now) < 0:
            raise ValueError("Negative TCP SNMP counters")
        prev = STATE["tcp_prev"]
        STATE["tcp_prev"] = now
        delta_pct = None
        if prev is not None:
            out_delta, retrans_delta = now[0] - prev[0], now[1] - prev[1]
            if out_delta > 0 and retrans_delta >= 0:
                delta_pct = round(100.0 * retrans_delta / out_delta, 2)
        return {
            "totalPct": round(100.0 * now[1] / now[0], 2) if now[0] > 0 else None,
            "deltaPct": delta_pct,
        }
    except Exception:
        STATE["tcp_prev"] = None
        return None


def get_udp_stats():
    """只读采集内核 UDP 统计（接收/无端口/错误/缓冲溢出丢包），零额外进程开销。"""
    try:
        with open(TCP_SNMP_PATH, "r", encoding="utf-8") as snmp_file:
            udp_lines = [line.split()[1:] for line in snmp_file if line.startswith("Udp:")]
        if len(udp_lines) != 2 or len(udp_lines[0]) != len(udp_lines[1]):
            return None
        counters = dict(zip(udp_lines[0], udp_lines[1]))
        return {
            "inDatagrams": max(0, int(counters.get("InDatagrams", 0))),
            "noPorts": max(0, int(counters.get("NoPorts", 0))),
            "inErrors": max(0, int(counters.get("InErrors", 0))),
            "rcvbufErrors": max(0, int(counters.get("RcvbufErrors", 0))),
        }
    except Exception:
        return None


def get_tcp_states():
    """只读汇总 /proc/net/tcp(6) 的核心连接状态（ESTABLISHED / SYN_RECV / TIME_WAIT）。"""
    established = 0
    syn_recv = 0
    time_wait = 0
    total = 0
    found_any = False
    for proc_path in TCP_PROC_PATHS:
        if not os.path.isfile(proc_path):
            continue
        try:
            with open(proc_path, "r", encoding="utf-8") as f:
                lines = f.readlines()[1:]
            found_any = True
            for line in lines:
                cols = line.split()
                if len(cols) < 4:
                    continue
                total += 1
                st = cols[3].upper()
                if st == "01":
                    established += 1
                elif st == "03":
                    syn_recv += 1
                elif st == "06":
                    time_wait += 1
        except Exception:
            continue
    if not found_any:
        return None
    return {
        "established": established,
        "synRecv": syn_recv,
        "timeWait": time_wait,
        "total": total,
    }


def get_security_info(force=False):
    now = time.time()
    if not force and STATE["sec_cache"] and (now - STATE["sec_ts"] < SECURITY_CACHE_TTL_SEC):
        return STATE["sec_cache"]

    ufw_out, _, _ = run_cmd(["ufw", "status"], timeout=3)
    ufw_active = "Status: active" in ufw_out
    ufw_rules = [
        re.sub(r"\s+", " ", line.strip())
        for line in ufw_out.splitlines()
        if ("ALLOW" in line or "LIMIT" in line)
    ]

    f2b_out, _, f2b_rc = run_cmd(["fail2ban-client", "status", "sshd"], timeout=3)
    f2b_curr, f2b_total = 0, 0
    if f2b_rc == 0:
        mc = re.search(r"Currently banned:\s*(\d+)", f2b_out)
        mt = re.search(r"Total banned:\s*(\d+)", f2b_out)
        if mc:
            f2b_curr = int(mc.group(1))
        if mt:
            f2b_total = int(mt.group(1))

    last_out, _, _ = run_cmd(["last", "-n", "6", "-F", "-w"], timeout=3)
    recent_logins = [
        line.strip()
        for line in last_out.splitlines()
        if line.strip() and not line.startswith("wtmp")
    ]

    fail_out, _, _ = run_cmd(
        [
            "bash",
            "-c",
            "journalctl -u ssh -u sshd --since '24 hours ago' --no-pager 2>/dev/null "
            "| grep -Ec 'Failed password|Invalid user|authentication failure' || true",
        ], timeout=3
    )
    failed_24h = int(fail_out) if fail_out.isdigit() else 0

    sec = {
        "ufwActive": ufw_active,
        "ufwRules": ufw_rules,
        "fail2banActive": f2b_rc == 0,
        "fail2banCurrent": f2b_curr,
        "fail2banTotal": f2b_total,
        "failedSsh24h": failed_24h,
        "recentLogins": recent_logins,
        "sshPasswordAuth": get_ssh_password_auth(),
        "checkedAt": datetime.datetime.now().strftime("%H:%M:%S"),
    }
    STATE["sec_cache"] = sec
    STATE["sec_ts"] = now
    return sec


def handle_overview(params):
    light = bool(params.get("light"))
    cpu_pct, cpu_source = get_cpu_pct()
    mem = {}
    with open("/proc/meminfo", "r", encoding="utf-8") as f:
        for line in f:
            key, val = line.split(":", 1)
            mem[key] = int(val.strip().split()[0]) * 1024
    mem_total = mem.get("MemTotal", 0)
    mem_avail = mem.get("MemAvailable", mem.get("MemFree", 0))
    mem_used = max(0, mem_total - mem_avail)
    swap_total = mem.get("SwapTotal", 0)
    swap_used = max(0, swap_total - mem.get("SwapFree", 0))

    du = shutil.disk_usage("/")
    with open("/proc/uptime", "r", encoding="utf-8") as f:
        uptime_sec = int(float(f.read().split()[0]))
    load1, load5, load15 = os.getloadavg()

    iface = get_iface()
    rx_bytes, tx_bytes = 0, 0
    rx_packets, tx_packets = 0, 0
    rx_errs, rx_drops, tx_errs, tx_drops = 0, 0, 0, 0
    with open("/proc/net/dev", "r", encoding="utf-8") as f:
        for line in f.readlines()[2:]:
            if ":" not in line:
                continue
            name, rest = line.split(":", 1)
            name = name.strip()
            if name == iface:
                cols = rest.split()
                if len(cols) >= 12:
                    rx_bytes = int(cols[0])
                    rx_packets = int(cols[1])
                    rx_errs = int(cols[2])
                    rx_drops = int(cols[3])
                    tx_bytes = int(cols[8])
                    tx_packets = int(cols[9])
                    tx_errs = int(cols[10])
                    tx_drops = int(cols[11])
                break

    sampled_at, monotonic = time.time(), time.monotonic()
    sb_show, _, _ = run_cmd(
        [
            "systemctl",
            "show",
            "sing-box",
            "-p",
            "ActiveState",
            "-p",
            "MainPID",
            "-p",
            "MemoryCurrent",
            "-p",
            "ActiveEnterTimestamp",
        ]
    )
    sb_meta = {}
    for line in sb_show.splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            sb_meta[k] = v
    sb_active = sb_meta.get("ActiveState", "unknown")

    cfg_summary = {
        "listenPort": None,
        "sni": "",
        "userCount": 0,
        "disabledCount": len(load_disabled_users()),
        "clashApiEnabled": False,
        "clashApiAddr": "",
        "antiChinaEnabled": False,
        "logLevel": "warn",
    }
    try:
        with open(CONFIG_PATH, "r", encoding="utf-8") as f:
            sc = json.load(f)
        cfg_summary["logLevel"] = sc.get("log", {}).get("level", "warn")
        inbs = sc.get("inbounds", [])
        if inbs:
            cfg_summary["listenPort"] = inbs[0].get("listen_port")
            cfg_summary["userCount"] = len(inbs[0].get("users", []))
            cfg_summary["sni"] = inbs[0].get("tls", {}).get("server_name", "")
        ca = sc.get("experimental", {}).get("clash_api", {})
        if ca and ca.get("external_controller"):
            cfg_summary["clashApiEnabled"] = True
            cfg_summary["clashApiAddr"] = ca.get("external_controller")
        cfg_summary["antiChinaEnabled"] = is_antichina_enabled(sc)
    except Exception as exc:
        cfg_summary["error"] = str(exc)

    member_live = None
    audit = None
    if not light and cfg_summary["clashApiEnabled"]:
        try:
            audit = handle_audit({})
            if "apiError" in audit or not audit.get("enabled"):
                raise ValueError("Member connections unavailable")
            member_live = {
                "uploadTotal": audit.get("uploadTotal", 0),
                "downloadTotal": audit.get("downloadTotal", 0),
                "totalConnections": len(audit.get("connections", [])),
                "members": audit.get("userSummary", {}),
            }
        except Exception:
            member_live = None

    wg_tunnel = get_wg_tunnel_info(light=light)
    config_exists = os.path.isfile(CONFIG_PATH)
    return {
        "light": light,
        "cpuSource": cpu_source,
        "agentEpoch": AGENT_EPOCH,
        "serverTimeSec": sampled_at,
        "monotonicSec": monotonic,
        "iface": iface,
        "hostname": socket.gethostname(),
        "os": get_os_name(),
        "kernel": os.uname().release,
        "uptimeSec": uptime_sec,
        "cpu": {
            "percent": cpu_pct,
            "cores": os.cpu_count() or 1,
            "load": [round(load1, 2), round(load5, 2), round(load15, 2)],
        },
        "memory": {
            "total": mem_total,
            "used": mem_used,
            "percent": round(100.0 * mem_used / max(1, mem_total), 1),
            "swapTotal": swap_total,
            "swapUsed": swap_used,
        },
        "disk": {
            "total": du.total,
            "used": du.used,
            "free": du.free,
            "percent": round(100.0 * du.used / max(1, du.total), 1),
        },
        "network": {
            "iface": iface,
            "rxBytes": rx_bytes,
            "txBytes": tx_bytes,
            "timestamp": sampled_at,
            "monotonicSec": monotonic,
            "serverTimeSec": sampled_at,
            "agentEpoch": AGENT_EPOCH,
            "tcpRetrans": get_tcp_retrans(),
            "nicDrops": {
                "rxPackets": rx_packets,
                "txPackets": tx_packets,
                "rxDrops": rx_drops,
                "txDrops": tx_drops,
                "rxErrs": rx_errs,
                "txErrs": tx_errs,
            },
            "udpStats": get_udp_stats(),
            "tcpStates": None if light else get_tcp_states(),
            "conntrack": get_conntrack_info(),
            "monthlyBilled": get_cycle_traffic_monthly(iface, rx_bytes, tx_bytes) or get_vnstat_monthly(iface),
        },
        "singbox": {
            "installed": config_exists,
            "active": sb_active == "active",
            "status": sb_active if config_exists else "not_installed",
            "version": (STATE["sb_ver"] if light else get_sb_ver()) if config_exists else "none",
            "pid": sb_meta.get("MainPID", ""),
            "memoryBytes": int(sb_meta["MemoryCurrent"])
            if sb_meta.get("MemoryCurrent", "").isdigit()
            else 0,
            "startedAt": sb_meta.get("ActiveEnterTimestamp", ""),
            "config": cfg_summary,
        },
        "wgTunnel": wg_tunnel,
        "wgRttMs": recent_wg_latency(),
        "memberLive": member_live,
        "auditSnapshot": audit,
        "storageHealth": audit.get("storageHealth") if audit else _overview_storage_health(light),
        "security": None if light else get_security_info(force=bool(params.get("forceSecurity"))),
    }


def _member_config_snapshot():
    # 同进程并发扫描不能在主配置已替换、归档尚未提交或回滚时读到半份状态。
    with _CONFIG_LOCK:
        with open(CONFIG_PATH, "r", encoding="utf-8") as f:
            return json.load(f), load_disabled_users()


def handle_users(_params):
    sc, disabled = _member_config_snapshot()
    inb = sc["inbounds"][0]
    return {
        "listenPort": _config_display_fields(inb, ("listen_port",)).get("listen_port", DEFAULT_LISTEN_PORT),
        "sni": _inbound_text(inb, "tls", "server_name") or DEFAULT_SNI,
        "shortId": _inbound_text(inb, "tls", "reality", "short_id"),
        "activeUsers": [_config_display_fields(user, _MEMBER_FIELDS + ("password",)) for user in inb.get("users", [])],
        "disabledUsers": [_config_display_fields(user, _MEMBER_FIELDS + ("disabledAt",)) for user in disabled],
        "antiChinaEnabled": is_antichina_enabled(sc),
    }


# 审计只读取连接 metadata 和既有 auth_user。旧规则没有归属标记，无法与手工
# 规则区分；成员、入站及审计操作均不得按标签或规则形状增删、重排路由。
@_serialized_config
def handle_mutate(args):
    action = args["action"]
    with open(CONFIG_PATH, "r", encoding="utf-8") as f:
        sc = json.load(f)
    disabled_changed = False
    if action.endswith("_user"):
        if not sc.get("inbounds"):
            raise ValueError("配置中没有可管理的入站")
        disabled = load_disabled_users(strict=True)
        users = sc["inbounds"][0].setdefault("users", [])
    result_msg = "操作成功"
    extra = {}

    if action == "add_user":
        name = args["name"].strip()
        uid = (args.get("uuid") or "").strip() or str(uuid.uuid4())
        if any(u.get("name") == name for u in users) or any(
            u.get("name") == name for u in disabled
        ):
            raise ValueError(f"成员名 {name} 已存在")
        if any(u.get("uuid") == uid for u in users) or any(
            u.get("uuid") == uid for u in disabled
        ):
            raise ValueError("成员 UUID 已存在")
        users.append({"name": name, "uuid": uid, "flow": args.get("flow") or DEFAULT_VLESS_FLOW})
        result_msg = f"已新增成员 {name}"
        extra = {"name": name, "uuid": uid}
    elif action == "pause_user":
        uid = args["uuid"]
        idx = next((i for i, u in enumerate(users) if u.get("uuid") == uid), -1)
        if idx < 0:
            raise ValueError("未找到该活跃成员")
        if len(users) <= 1:
            raise ValueError("至少需要保留 1 个活跃成员")
        removed = users.pop(idx)
        removed["disabledAt"] = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
        disabled.append(removed)
        disabled_changed = True
        result_msg = f"已暂停成员 {removed.get('name', uid)}"
    elif action == "resume_user":
        uid = args["uuid"]
        idx = next((i for i, u in enumerate(disabled) if u.get("uuid") == uid), -1)
        if idx < 0:
            raise ValueError("未找到该已暂停成员")
        restored = disabled.pop(idx)
        disabled_changed = True
        restored.pop("disabledAt", None)
        restored.setdefault("flow", DEFAULT_VLESS_FLOW)
        users.append(restored)
        result_msg = f"已恢复成员 {restored.get('name', uid)}"
    elif action == "delete_user":
        uid = args["uuid"]
        idx = next((i for i, u in enumerate(users) if u.get("uuid") == uid), -1)
        if idx >= 0:
            if len(users) <= 1:
                raise ValueError("至少需要保留 1 个活跃成员")
            removed = users.pop(idx)
            result_msg = f"已彻底删除成员 {removed.get('name', uid)}"
        else:
            idx2 = next((i for i, u in enumerate(disabled) if u.get("uuid") == uid), -1)
            if idx2 < 0:
                raise ValueError("未找到该成员")
            removed = disabled.pop(idx2)
            disabled_changed = True
            result_msg = f"已彻底删除已暂停成员 {removed.get('name', uid)}"
    elif action == "edit_user":
        uid = args["uuid"]
        new_name = (args.get("newName") or args.get("name") or "").strip()
        new_uid = (args.get("newUuid") or "").strip()
        target = next((u for u in users if u.get("uuid") == uid), None)
        if target is None:
            raise ValueError("未找到该活跃成员")
        if new_name and new_name != target.get("name"):
            if any(u.get("name") == new_name for u in users) or any(
                u.get("name") == new_name for u in disabled
            ):
                raise ValueError(f"成员名 {new_name} 已存在")
            target["name"] = new_name
        if new_uid and new_uid != uid:
            if any(u.get("uuid") == new_uid for u in users) or any(
                u.get("uuid") == new_uid for u in disabled
            ):
                raise ValueError("成员 UUID 已存在")
            target["uuid"] = new_uid
        result_msg = f"已更新成员「{target.get('name', uid)}」"
    elif action == "toggle_antichina":
        enable = bool(args["enable"])
        rules = sc.setdefault("route", {}).setdefault("rules", [])
        retained = []
        for rule in rules:
            if not _is_antichina_rule(rule):
                retained.append(rule)
                continue
            domains = rule.get("domain_suffix", [])
            if isinstance(domains, str):
                domains = [domains]
            remaining = [domain for domain in domains if domain not in ANTI_CHINA_DOMAINS]
            if remaining:
                retained.append(dict(rule, domain_suffix=remaining))
        rules[:] = retained
        if enable:
            insert_pos = 1 if (rules and rules[0].get("action") == "sniff") else 0
            rules.insert(
                insert_pos, {"domain_suffix": list(ANTI_CHINA_DOMAINS), "action": "reject"}
            )
            result_msg = f"已开启 VPS 侧防定位拦截规则（共 {len(ANTI_CHINA_DOMAINS)} 个定位域名）"
        else:
            result_msg = "已关闭 VPS 侧定位上报拦截规则"
        extra["antichina"] = is_antichina_enabled(sc)
    elif action == "configure_audit":
        enable = bool(args["enable"])
        port = int(args.get("port", 19090))
        log_level = args.get("logLevel")
        if enable:
            exp = sc.setdefault("experimental", {})
            ca = exp.setdefault("clash_api", {})
            ca["external_controller"] = f"127.0.0.1:{port}"
            if not ca.get("secret"):
                ca["secret"] = secrets.token_hex(16)
            result_msg = f"已安全开启本地统计接口（仅监听 127.0.0.1:{port}，公网零暴露）"
        else:
            if "experimental" in sc and "clash_api" in sc["experimental"]:
                del sc["experimental"]["clash_api"]
                if not sc["experimental"]:
                    del sc["experimental"]
            result_msg = "已关闭本地统计接口"
        if log_level in ("warn", "info", "error"):
            sc.setdefault("log", {})["level"] = log_level
    else:
        raise ValueError(f"未知操作: {action}")

    bak_path = atomic_apply_config(sc, disabled_users=disabled if disabled_changed else None)
    return {
        "ok": True,
        "message": result_msg,
        "backup": bak_path,
        "restarting": True,
        **extra,
    }


def _load_storage_policy():
    policy = {
        "retentionDays": HISTORY_DEFAULT_RETENTION_DAYS,
        "maxBytes": HISTORY_MAX_BYTES,
        "lastPruneAt": 0,
        "lowDiskGuard": False,
    }
    if os.path.exists(STORAGE_POLICY_PATH):
        try:
            with open(STORAGE_POLICY_PATH, "r", encoding="utf-8") as pf:
                loaded = json.load(pf)
            if isinstance(loaded, dict):
                rd = int(loaded.get("retentionDays", HISTORY_DEFAULT_RETENTION_DAYS) or HISTORY_DEFAULT_RETENTION_DAYS)
                if rd in HISTORY_ALLOWED_RETENTION_DAYS:
                    policy["retentionDays"] = rd
                mb = int(loaded.get("maxBytes", HISTORY_MAX_BYTES) or HISTORY_MAX_BYTES)
                if 262144 <= mb <= 8 * 1024 * 1024:
                    policy["maxBytes"] = mb
                policy["lastPruneAt"] = int(loaded.get("lastPruneAt", 0) or 0)
                policy["lowDiskGuard"] = bool(loaded.get("lowDiskGuard", False))
        except Exception:
            pass
    return policy


def _save_storage_policy(policy):
    os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
    tmp = STORAGE_POLICY_PATH + ".tmp"
    with open(tmp, "w", encoding="utf-8") as pf:
        json.dump(policy, pf, ensure_ascii=False, separators=(",", ":"))
        pf.write("\n")
    os.chmod(tmp, 0o600)
    os.replace(tmp, STORAGE_POLICY_PATH)


def _installed_ledger_schema_version():
    for bin_path in (LEDGER_BIN_PATH, LEDGER_SH_BIN_PATH):
        if os.path.exists(bin_path):
            try:
                with open(bin_path, "r", encoding="utf-8", errors="ignore") as f:
                    head = f.read(512)
                if "NODEDECK_LEDGER_SCHEMA=2" in head:
                    return 2
                return 1
            except Exception:
                return 1
    return 0


def _read_vps_ledger_status():
    installed = (
        os.path.exists(LEDGER_BIN_PATH) or os.path.exists(LEDGER_SH_BIN_PATH)
    ) and os.path.exists(LEDGER_SERVICE_PATH)
    act_out, _, act_rc = run_cmd(["systemctl", "is-active", "nodedeck-ledger"], timeout=3)
    active = act_rc == 0 and act_out.strip() == "active"
    data = {}
    ledger_file = (
        LEDGER_JSON_PATH
        if os.path.exists(LEDGER_JSON_PATH)
        else (LEDGER_FALLBACK_JSON_PATH if os.path.exists(LEDGER_FALLBACK_JSON_PATH) else "")
    )
    if ledger_file:
        try:
            with open(ledger_file, "r", encoding="utf-8") as lf:
                data = json.load(lf)
        except Exception:
            data = {}
    # IP history lives inside the protected ledger. A cutoff removes it from
    # reads immediately; only the ledger writer expires those rows on disk.
    cutoff = _read_json_object(os.path.join(LEDGER_DIR, "ip_cutoff.json")).get("through", 0)
    if cutoff:
        for user in (data.get("users") or {}).values():
            user["recentIps"] = [ip for ip in user.get("recentIps", []) if ip.get("lastSeen", 0) > cutoff]
            if user.get("lastConcurrentAt", 0) <= cutoff:
                user.update(peakConcurrentSubnets24h=0, lastConcurrentAt=0, lastConcurrentIps=[])
        data["concurrentEvents"] = [e for e in data.get("concurrentEvents", []) if e.get("ts", 0) > cutoff]
    return {
        "version": int(data.get("version", 1) or 1),
        "installed": installed,
        "active": active,
        "day": data.get("day", ""),
        "month": data.get("month", ""),
        "updatedAt": int(data.get("updatedAt", 0) or 0),
        "users": data.get("users") if isinstance(data.get("users"), dict) else {},
        "concurrentEvents": data.get("concurrentEvents") if isinstance(data.get("concurrentEvents"), list) else [],
    }


_METRICS_STAT_CACHE = {}


def _read_json_object(path):
    try:
        with open(path, encoding="utf-8") as f:
            value = json.load(f)
            return value if isinstance(value, dict) else {}
    except (ValueError, OSError):
        return {}


def _history_stats(path):
    try:
        stat = os.stat(path)
        key = (stat.st_mtime_ns, stat.st_size, stat.st_ino)
        cached = _METRICS_STAT_CACHE.get(path)
        if cached and cached[0] == key:
            return cached[1]
        def boundary(lines):
            for line in lines:
                try:
                    return int(json.loads(line)["t"])
                except (ValueError, KeyError, TypeError, OverflowError):
                    continue
            return 0

        # Only decode the two boundaries, tolerating an incomplete final append.
        with open(path, "rb") as f:
            head = f.read(HISTORY_BOUNDARY_SAMPLE_BYTES).splitlines()
            tail_offset = max(0, stat.st_size - HISTORY_BOUNDARY_SAMPLE_BYTES)
            f.seek(tail_offset)
            tail = f.read(HISTORY_BOUNDARY_SAMPLE_BYTES).splitlines()
        if tail_offset and tail:
            tail = tail[1:]
        first, last = boundary(head), boundary(reversed(tail))
        # Counts are an estimate from boundary density, avoiding full-history I/O.
        sample_bytes = min(stat.st_size, HISTORY_BOUNDARY_SAMPLE_BYTES)
        count = round(stat.st_size * len(head) / sample_bytes) if sample_bytes else 0
        result = (stat.st_size, count, first, last, int(stat.st_mtime) if last else 0)
        _METRICS_STAT_CACHE[path] = (key, result)
        return result
    except (OSError, KeyError, ValueError, TypeError):
        return (0, 0, 0, 0, 0)


def _overview_storage_health(light):
    cached = STATE["storage_cache"]
    if light and cached and time.monotonic() - cached[0] < STORAGE_CACHE_TTL_SEC:
        return cached[1]
    health = _read_vps_storage_health()
    STATE["storage_cache"] = (time.monotonic(), health)
    return health


def _telemetry_page_storage_health():
    cached = STATE["storage_cache"]
    if cached and time.monotonic() - cached[0] < STORAGE_CACHE_TTL_SEC:
        return cached[1]
    return _read_vps_storage_health({}, metadata_only=True)


def _read_vps_storage_health(ledger_status=None, metadata_only=False):
    st = ledger_status if isinstance(ledger_status, dict) else _read_vps_ledger_status()
    policy = _load_storage_policy()
    now_sec = int(time.time())
    installed = bool(st.get("installed"))
    active = bool(st.get("active"))
    updated_at = int(st.get("updatedAt", 0) or 0)
    stale_sec = max(0, now_sec - updated_at) if updated_at > 0 else 0
    schema_ver = int(st.get("version", 0) or 0)
    if not metadata_only:
        schema_ver = max(schema_ver, _installed_ledger_schema_version())

    ledger_bytes = os.path.getsize(LEDGER_JSON_PATH) if os.path.isfile(LEDGER_JSON_PATH) else (
        os.path.getsize(LEDGER_FALLBACK_JSON_PATH) if os.path.isfile(LEDGER_FALLBACK_JSON_PATH) else 0
    )
    # B6/C8: distinguish a live process from a fresh, non-empty stream.
    root = os.path.join(LEDGER_DIR, "v3")
    manifest = _read_json_object(os.path.join(root, "manifest.json"))
    v2 = _history_stats(METRICS_HISTORY_PATH)
    metrics = _history_stats(os.path.join(root, "metrics_history.jsonl"))
    probes = _history_stats(os.path.join(root, "probe_history.jsonl"))
    if metadata_only:
        v3_active = 0 <= now_sec - int(manifest.get("heartbeatAt", 0) or 0) <= 3 * int(manifest.get("intervalSec", 30) or 30)
        schema_ver = max(schema_ver, int(manifest.get("schema", 0) or 0))
    else:
        out, _, rc = run_cmd(["systemctl", "is-active", "nodedeck-telemetry"], timeout=3)
        v3_active = rc == 0 and out.strip() == "active"
    last_write = max(metrics[4], probes[4])
    age = max(0, now_sec - last_write) if last_write else None
    interval = manifest.get("intervalSec")
    interval = interval if isinstance(interval, int) and interval > 0 else 60
    if v3_active:
        guard = "v3_healthy" if age is not None and age <= 3 * interval else "v3_zombie"
    else:
        guard = "v2_only" if installed and active and stale_sec <= LEDGER_STALE_SEC else "none"
    metrics_bytes = v2[0] + metrics[0]
    sample_count = v2[1] + metrics[1]
    oldest_ts = min((t for t in (v2[2], metrics[2]) if t), default=0)
    newest_ts = max(v2[3], metrics[3])
    used_bytes = ledger_bytes + metrics_bytes + probes[0]
    for path in (STORAGE_POLICY_PATH, os.path.join(root, "manifest.json")):
        try:
            used_bytes += os.path.getsize(path)
        except OSError:
            pass

    disk_free = 0
    disk_total = 0
    disk_pct = 0.0
    try:
        du = shutil.disk_usage("/")
        disk_free = int(du.free)
        disk_total = int(du.total)
        disk_pct = round(100.0 * du.used / max(1, du.total), 1)
    except Exception:
        pass

    max_bytes = V3_MAX_BYTES if v3_active or metrics[0] or probes[0] else int(policy["maxBytes"])
    low_disk = (disk_total > 0 and (disk_free < LOW_DISK_FREE_BYTES or disk_pct >= HIGH_DISK_USED_PCT)) or bool(policy.get("lowDiskGuard"))
    near_limit = max_bytes > 0 and (used_bytes * 100 >= max_bytes * 85)

    problems = []
    if guard == "v3_zombie":
        problems.append({"code": "v3_zombie", "severity": "warn", "message": "v3 守护 · 写入异常"})
    elif not v3_active and (not installed or not active):
        problems.append({"code": "inactive", "severity": "warn", "message": "远端持久化采集守护未运行"})
    if installed and schema_ver < LEDGER_SCHEMA_VERSION:
        problems.append({"code": "legacy_v1", "severity": "warn", "message": "当前为旧版 v1 守护，建议一键升级 v2"})
    if low_disk:
        problems.append({"code": "low_disk_guard", "severity": "danger", "message": f"磁盘空间偏紧（已用 {disk_pct}%），已触发低盘自动裁剪"})
    if active and updated_at > 0 and stale_sec > LEDGER_STALE_SEC:
        problems.append({"code": "stale", "severity": "danger", "message": f"守护进程已 {stale_sec} 秒未写入，建议重启采集守护"})
    if near_limit:
        problems.append({"code": "near_limit", "severity": "warn", "message": "历史文件接近配额上限，将自动滚动清理"})

    if v3_active:
        guard_status = "ok" if guard == "v3_healthy" else "stale"
        guard_msg = "v3 守护 · 历史正常" if guard == "v3_healthy" else "v3 守护 · 写入异常"
    elif not installed or not active:
        guard_status = "inactive"
        guard_msg = "远端持久化采集守护未运行，关闭软件后无法记录历史曲线与离线共用"
    elif schema_ver < LEDGER_SCHEMA_VERSION:
        guard_status = "legacy_v1"
        guard_msg = "当前为旧版 v1 账本，一键升级 v2 后可开启 24h 时序与离线防共用"
    elif low_disk:
        guard_status = "low_disk_guard"
        guard_msg = f"VPS 磁盘空间偏紧（已用 {disk_pct}%），已自动触发低盘裁剪保护"
    elif updated_at > 0 and stale_sec > LEDGER_STALE_SEC:
        guard_status = "stale"
        guard_msg = f"守护进程已 {stale_sec} 秒未写入，建议重启或重新安装采集守护"
    elif near_limit:
        guard_status = "near_limit"
        guard_msg = "历史文件接近配额上限，守护进程将按保留策略自动滚动清理"
    else:
        guard_status = "ok"
        guard_msg = "VPS 硬盘时序与防共用守护运行正常"

    return {
        "guard": guard,
        "totalBytes": used_bytes,
        "v3Active": v3_active,
        "v3MetricsBytes": metrics[0],
        "v3ProbeBytes": probes[0],
        "v3ProbeCount": probes[1],
        "budgetUsedBytes": manifest.get("budgetUsedBytes", 0),
        "v3ProbeLastWriteSec": probes[4] or None,
        "v2LedgerInstalled": installed,
        "v2LedgerBytes": ledger_bytes,
        "v2MetricsBytes": v2[0],
        "dbBytes": ledger_bytes,
        "lastWriteAgeSec": age,
        "daemonAck": _read_json_object(os.path.join(root, "ack.json")).get("applied"),
        "schemaVersion": schema_ver,
        "ledgerInstalled": installed,
        "ledgerActive": active,
        "updatedAt": updated_at,
        "staleSec": stale_sec,
        "usedBytes": used_bytes,
        "metricsBytes": metrics_bytes,
        "ledgerBytes": ledger_bytes,
        "maxBytes": max_bytes,
        "retentionDays": int(policy["retentionDays"]),
        "sampleCount": sample_count,
        "oldestTs": oldest_ts,
        "newestTs": newest_ts,
        "diskFreeBytes": disk_free,
        "diskTotalBytes": disk_total,
        "diskUsedPct": disk_pct,
        "guardStatus": guard_status,
        "guardMessage": guard_msg,
        "problems": problems,
        "lastPruneAt": int(policy.get("lastPruneAt", 0) or 0),
    }


def _prune_vps_metrics_file(retention_days, max_bytes, keep_hours=None):
    now_sec = int(time.time())
    if keep_hours == 0:
        if os.path.isfile(METRICS_HISTORY_PATH):
            os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
            tmp = METRICS_HISTORY_PATH + ".tmp"
            with open(tmp, "w", encoding="utf-8"):
                pass
            os.chmod(tmp, 0o600)
            os.replace(tmp, METRICS_HISTORY_PATH)
        return 0
    if not os.path.isfile(METRICS_HISTORY_PATH):
        return 0
    cutoff = now_sec - (int(keep_hours) * 3600 if keep_hours is not None else int(retention_days) * 86400)
    kept = []
    try:
        with open(METRICS_HISTORY_PATH, "r", encoding="utf-8", errors="ignore") as mf:
            for line in mf:
                s = line.strip()
                if not s:
                    continue
                try:
                    ts = int(json.loads(s).get("t", 0) or 0)
                except Exception:
                    continue
                if ts >= cutoff:
                    kept.append(s)
    except Exception:
        return 0
    if len(kept) > HISTORY_MAX_SAMPLES:
        kept = kept[-HISTORY_MAX_SAMPLES:]
    # 按字节上限倒序保留最新记录，防止撑爆硬盘
    budget = max(65536, int(max_bytes) - 131072)
    trimmed = []
    acc = 0
    for s in reversed(kept):
        ln = len(s.encode("utf-8")) + 1
        if acc + ln > budget and trimmed:
            break
        trimmed.append(s)
        acc += ln
    trimmed.reverse()
    os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
    tmp = METRICS_HISTORY_PATH + ".tmp"
    with open(tmp, "w", encoding="utf-8") as tf:
        for s in trimmed:
            tf.write(s + "\n")
    os.chmod(tmp, 0o600)
    os.replace(tmp, METRICS_HISTORY_PATH)
    return len(trimmed)


def handle_history(params):
    hours = int(params.get("hours", 24) or 24)
    if hours < 1:
        hours = 1
    if hours > 168:
        hours = 168
    now_sec = int(time.time())
    cutoff = now_sec - hours * 3600
    rows = []
    if os.path.isfile(METRICS_HISTORY_PATH):
        try:
            with open(METRICS_HISTORY_PATH, "r", encoding="utf-8", errors="ignore") as mf:
                for line in mf:
                    s = line.strip()
                    if not s:
                        continue
                    try:
                        rec = json.loads(s)
                    except Exception:
                        continue
                    ts = int(rec.get("t", 0) or 0)
                    if ts >= cutoff:
                        rows.append(rec)
        except Exception:
            rows = []
    rows.sort(key=lambda r: int(r.get("t", 0) or 0))
    if len(rows) > HISTORY_MAX_RESPONSE_POINTS:
        step = len(rows) / float(HISTORY_MAX_RESPONSE_POINTS)
        sampled = []
        idx = 0.0
        while int(idx) < len(rows) and len(sampled) < HISTORY_MAX_RESPONSE_POINTS - 1:
            sampled.append(rows[int(idx)])
            idx += step
        if rows and (not sampled or sampled[-1] is not rows[-1]):
            sampled.append(rows[-1])
        rows = sampled
    samples = []
    for r in rows:
        item = {
            "time": int(r.get("t", 0) or 0) * 1000,
            "cpu": r.get("c"),
            "mem": r.get("m"),
            "disk": r.get("d"),
        }
        if r.get("rx") is not None:
            item["rx"] = int(r["rx"])
        if r.get("tx") is not None:
            item["tx"] = int(r["tx"])
        samples.append(item)
    return {
        "samples": samples,
        "storageHealth": _read_vps_storage_health(),
    }


def handle_audit(_params):
    wg_tunnel = None
    if not os.path.isfile(CONFIG_PATH):
        ledger_st = _read_vps_ledger_status()
        return {
            "installed": False,
            "enabled": False,
            "controller": "",
            "logLevel": "warn",
            "configuredUsers": [],
            "uploadTotal": 0,
            "downloadTotal": 0,
            "connections": [],
            "userSummary": {},
            "recentLogSummary": {},
            "ledger": ledger_st,
            "storageHealth": _read_vps_storage_health(ledger_st),
            "wgTunnel": wg_tunnel,
        }
    with open(CONFIG_PATH, "r", encoding="utf-8") as f:
        sc = json.load(f)
    log_level = sc.get("log", {}).get("level", "warn")
    users_list = []
    for inb in sc.get("inbounds", []):
        for u in inb.get("users", []):
            uname = u.get("name") or u.get("username") or u.get("uuid") or ""
            if uname and uname not in users_list:
                users_list.append(uname)
    ca = sc.get("experimental", {}).get("clash_api", {})
    controller = ca.get("external_controller", "")
    secret = ca.get("secret", "")
    out = {
        "installed": True,
        "enabled": bool(controller),
        "controller": controller,
        "logLevel": log_level,
        "configuredUsers": users_list,
        "uploadTotal": 0,
        "downloadTotal": 0,
        "connections": [],
        "userSummary": {},
        "recentLogSummary": {},
        "ledger": _read_vps_ledger_status(),
        "wgTunnel": wg_tunnel,
    }
    out["storageHealth"] = _read_vps_storage_health(out["ledger"])
    for uname in users_list:
        out["userSummary"][uname] = {
            "activeConnections": 0,
            "upload": 0,
            "download": 0,
            "sourceIPs": [],
            "suspiciousHosts": [],
        }

    if controller:
        try:
            req = urllib.request.Request(f"http://{controller}/connections")
            if secret:
                req.add_header("Authorization", f"Bearer {secret}")
            with urllib.request.urlopen(req, timeout=4) as resp:
                data = json.loads(resp.read().decode("utf-8"))
            if "connections" not in data or not isinstance(data["connections"], (list, type(None))):
                raise ValueError("Invalid connection list")
            out["uploadTotal"] = data.get("uploadTotal", 0)
            out["downloadTotal"] = data.get("downloadTotal", 0)
            norm_conns, ip_sets, susp_sets = [], {}, {}
            for conn in data.get("connections") or []:
                meta = conn.get("metadata") or {}
                rule_str = str(conn.get("rule") or "")
                rule_payload = str(conn.get("rulePayload") or "")
                uname = (
                    meta.get("user")
                    or meta.get("inboundUser")
                    or meta.get("authUser")
                    or meta.get("auth_user")
                    or ""
                )
                if not uname:
                    rm = re.search(r"auth_user=\[?([^\]\s,]+)\]?", rule_str)
                    if rm:
                        uname = rm.group(1)
                    elif rule_payload in users_list:
                        uname = rule_payload
                if not uname:
                    uname = "未标注"
                src_ip = meta.get("sourceIP") or ""
                host = meta.get("host") or meta.get("destinationIP") or ""
                dport = str(meta.get("destinationPort") or "")
                up = int(conn.get("upload") or 0)
                down = int(conn.get("download") or 0)
                is_susp = bool(SUSPICIOUS_LOCATION_RE.search(host))
                norm_conns.append(
                    {
                        "id": conn.get("id", ""),
                        "user": uname,
                        "inboundTag": meta.get("inboundTag") or meta.get("inbound") or "",
                        "sourceIP": src_ip,
                        "destIP": meta.get("destinationIP") or "",
                        "host": host,
                        "port": dport,
                        "network": meta.get("network", ""),
                        "upload": up,
                        "download": down,
                        "start": conn.get("start", ""),
                        "rule": conn.get("rule", ""),
                        "suspicious": is_susp,
                    }
                )
                summary = out["userSummary"].setdefault(
                    uname,
                    {
                        "activeConnections": 0,
                        "upload": 0,
                        "download": 0,
                        "sourceIPs": [],
                        "suspiciousHosts": [],
                    },
                )
                summary["activeConnections"] += 1
                summary["upload"] += up
                summary["download"] += down
                if src_ip:
                    ip_sets.setdefault(uname, set()).add(src_ip)
                if is_susp:
                    susp_sets.setdefault(uname, set()).add(host)
            for u, ips in ip_sets.items():
                out["userSummary"][u]["sourceIPs"] = sorted(ips)
            for u, hosts in susp_sets.items():
                out["userSummary"][u]["suspiciousHosts"] = sorted(hosts)
            out["totalActiveConnections"] = len(norm_conns)
            out["truncated"] = len(norm_conns) > MAX_AUDIT_CONNECTIONS
            norm_conns.sort(key=lambda x: x["upload"] + x["download"], reverse=True)
            out["connections"] = norm_conns[:MAX_AUDIT_CONNECTIONS]
        except Exception as exc:
            out["apiError"] = str(exc)

    if log_level == "info":
        stdout, _, _ = run_cmd(
            ["journalctl", "-u", "sing-box", "-n", "400", "--no-pager"], timeout=5
        )
        log_stats = {}
        re_from = re.compile(
            r"inbound/vless\[[^\]]+\]:\s+\[([^\]]+)\]\s+inbound connection from\s+([0-9a-fA-F.:]+):\d+"
        )
        re_to = re.compile(
            r"inbound/vless\[[^\]]+\]:\s+\[([^\]]+)\]\s+inbound connection to\s+(\S+)"
        )
        for line in stdout.splitlines():
            mf = re_from.search(line)
            if mf:
                u, ip = mf.group(1), mf.group(2)
                st = log_stats.setdefault(
                    u, {"count": 0, "sourceIPs": set(), "suspiciousHosts": set()}
                )
                st["count"] += 1
                st["sourceIPs"].add(ip)
            mt = re_to.search(line)
            if mt:
                u, target = mt.group(1), mt.group(2)
                st = log_stats.setdefault(
                    u, {"count": 0, "sourceIPs": set(), "suspiciousHosts": set()}
                )
                if SUSPICIOUS_LOCATION_RE.search(target):
                    st["suspiciousHosts"].add(target)
        for u, st in log_stats.items():
            out["recentLogSummary"][u] = {
                "count": st["count"],
                "sourceIPs": sorted(st["sourceIPs"]),
                "suspiciousHosts": sorted(st["suspiciousHosts"]),
            }
    return out


def handle_close_conn(params):
    conn_id = str(params.get("id") or "").strip()
    if not conn_id or conn_id == "__ALL__" or any(ch in conn_id for ch in ("/", "\\", "?", "#", " ")):
        raise ValueError("连接 ID 无效或不允许通配全断")
    with open(CONFIG_PATH, "r", encoding="utf-8") as f:
        sc = json.load(f)
    ca = sc.get("experimental", {}).get("clash_api", {})
    controller, secret = ca.get("external_controller", ""), ca.get("secret", "")
    if not controller:
        raise RuntimeError("clash_api 未开启")
    url = f"http://{controller}/connections/{conn_id}"
    req = urllib.request.Request(url, method="DELETE")
    if secret:
        req.add_header("Authorization", f"Bearer {secret}")
    with urllib.request.urlopen(req, timeout=4):
        pass
    return {"ok": True}


def handle_kill_member_connections(params):
    """服务端在 top-200 截断前全量筛选并逐 ID 断开单个成员连接，严禁触发整机 DELETE /connections。"""
    target_user = str(params.get("username") or "").strip()
    if not target_user or target_user == "__ALL__":
        raise ValueError("必须指定单个有效成员名")
    allowed_ids = params.get("connIds")
    allowed_set = set(str(x).strip() for x in allowed_ids if str(x).strip()) if isinstance(allowed_ids, list) and allowed_ids else None
    with open(CONFIG_PATH, "r", encoding="utf-8") as f:
        sc = json.load(f)
    users_list = []
    for inb in sc.get("inbounds", []):
        for u in inb.get("users", []):
            uname = u.get("name") or u.get("username") or u.get("uuid") or ""
            if uname and uname not in users_list:
                users_list.append(uname)
    ca = sc.get("experimental", {}).get("clash_api", {})
    controller, secret = ca.get("external_controller", ""), ca.get("secret", "")
    if not controller:
        raise RuntimeError("clash_api 未开启")
    req = urllib.request.Request(f"http://{controller}/connections")
    if secret:
        req.add_header("Authorization", f"Bearer {secret}")
    with urllib.request.urlopen(req, timeout=4) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    matched_ids = []
    for conn in data.get("connections") or []:
        meta = conn.get("metadata") or {}
        rule_str = str(conn.get("rule") or "")
        rule_payload = str(conn.get("rulePayload") or "")
        uname = (
            meta.get("user")
            or meta.get("inboundUser")
            or meta.get("authUser")
            or meta.get("auth_user")
            or ""
        )
        if not uname:
            rm = re.search(r"auth_user=\[?([^\]\s,]+)\]?", rule_str)
            if rm:
                uname = rm.group(1)
            elif rule_payload in users_list:
                uname = rule_payload
        if not uname:
            uname = "未标注"
        if uname != target_user:
            continue
        cid = str(conn.get("id") or "").strip()
        if not cid or cid == "__ALL__" or any(ch in cid for ch in ("/", "\\", "?", "#", " ")):
            continue
        if allowed_set is not None and cid not in allowed_set:
            continue
        matched_ids.append(cid)
    closed = 0
    already_gone = 0
    failed = 0
    for cid in matched_ids:
        del_req = urllib.request.Request(f"http://{controller}/connections/{cid}", method="DELETE")
        if secret:
            del_req.add_header("Authorization", f"Bearer {secret}")
        try:
            with urllib.request.urlopen(del_req, timeout=4):
                closed += 1
        except urllib.error.HTTPError as he:
            if he.code == 404:
                already_gone += 1
            else:
                failed += 1
        except Exception:
            failed += 1
    return {
        "ok": failed == 0,
        "matched": len(matched_ids),
        "closed": closed,
        "alreadyGone": already_gone,
        "failed": failed,
        "message": f"已断开成员「{target_user}」{closed}/{len(matched_ids)} 条活动连接",
    }


def handle_logs(params):
    lines = min(400, max(20, int(params.get("lines", 100))))
    if not os.path.isfile(CONFIG_PATH):
        wg = get_wg_tunnel_info()
        if wg and wg.get("interface"):
            unit = f"wg-quick@{wg['interface']}"
            out, _, _ = run_cmd(
                ["journalctl", "-u", unit, "-n", str(lines), "--no-pager", "-o", "short-iso"],
                timeout=6,
            )
            return {
                "logs": out or f"(当前为 WireGuard 隧道节点 {unit}，暂无异常日志)",
                "source": unit,
                "installed": False,
            }
        out, _, _ = run_cmd(
            ["journalctl", "-u", "ssh", "-n", str(lines), "--no-pager", "-o", "short-iso"],
            timeout=6,
        )
        return {
            "logs": out or "(当前为纯系统监控节点，未安装 sing-box)",
            "source": "ssh",
            "installed": False,
        }
    out, _, _ = run_cmd(
        ["journalctl", "-u", "sing-box", "-n", str(lines), "--no-pager", "-o", "short-iso"],
        timeout=6,
    )
    return {"logs": out, "source": "sing-box", "installed": True}


def handle_ipcheck(_params):
    info = {}
    ipapi = {}
    try:
        out, _, rc = run_cmd(["curl", "-4", "-s", "--max-time", "8", IPINFO_URL], timeout=10)
        if rc == 0 and out:
            info = json.loads(out)
    except Exception:
        pass
    try:
        out2, _, rc2 = run_cmd(["curl", "-4", "-s", "--max-time", "8", IPAPI_URL], timeout=10)
        if rc2 == 0 and out2:
            ipapi = json.loads(out2)
    except Exception:
        pass
    return {
        "ip": info.get("ip") or ipapi.get("query") or "",
        "country": ipapi.get("country") or info.get("country") or "",
        "countryCode": info.get("country") or ipapi.get("countryCode") or "",
        "region": info.get("region") or ipapi.get("regionName") or "",
        "city": info.get("city") or ipapi.get("city") or "",
        "org": info.get("org") or ipapi.get("as") or "",
        "isp": ipapi.get("isp") or "",
        "timezone": info.get("timezone") or ipapi.get("timezone") or "",
        "postal": info.get("postal") or "",
        "loc": info.get("loc")
        or (f"{ipapi.get('lat')},{ipapi.get('lon')}" if ipapi.get("lat") else ""),
        "hosting": ipapi.get("hosting"),
        "proxy": ipapi.get("proxy"),
        "mobile": ipapi.get("mobile"),
    }


def _ss2022_key_len(method):
    m = (method or "").strip()
    if m == "2022-blake3-aes-128-gcm":
        return 16
    if m in ("2022-blake3-aes-256-gcm", "2022-blake3-chacha20-poly1305"):
        return 32
    return None


def _normalize_ss2022_user_psk(raw, key_len):
    s = (raw or "").strip()
    if not s:
        return base64.b64encode(os.urandom(key_len)).decode("ascii")
    part = s.rsplit(":", 1)[-1].strip()
    try:
        dec = base64.b64decode(part, validate=True)
    except Exception:
        raise ValueError(f"SS-2022 用户密钥必须为 {key_len} 字节标准 Base64")
    if len(dec) != key_len:
        raise ValueError(f"SS-2022 用户密钥长度应为 {key_len} 字节，当前为 {len(dec)} 字节")
    return part


def _config_display_fields(source, fields):
    """只投影已知展示字段。不能将嵌套对象、未知扩展或任意请求头透传给客户端。"""
    result = {}
    if isinstance(source, dict):
        for key in fields:
            value = source.get(key)
            kind = _CONFIG_FIELD_TYPES.get(key, str)
            if type(value) is kind or (
                key in _RULE_LIST_FIELDS and isinstance(value, list) and all(type(item) is kind for item in value)
            ):
                result[key] = value
    return result


def _config_display_view(sc):
    # rawJson、出站、路由说明和 DNS 共用同一份投影，不回退到原文。
    route = sc.get("route") or {}
    route_view = _config_display_fields(route, ("final",))
    route_view["rules"] = [_config_display_fields(rule, _RULE_VIEW_FIELDS) for rule in route.get("rules", [])]
    return {
        "inbounds": [_config_display_fields(item, ("type", "tag", "listen_port")) for item in sc.get("inbounds", [])],
        "outbounds": [_config_display_fields(item, ("type", "tag")) for item in sc.get("outbounds", [])],
        "route": route_view,
        "dns": _config_display_fields(sc.get("dns"), ("final", "strategy")),
        "log": _config_display_fields(sc.get("log"), ("level",)),
    }


def _inbound_text(source, *path):
    """仅复制分享字段的字符串值，兼容 Reality 短 ID 和 WebSocket Host 列表。"""
    for key in path:
        if not isinstance(source, dict):
            return ""
        source = source.get(key)
    if path[-1] in ("short_id", "Host") and isinstance(source, list) and source:
        source = source[0]
    return source if isinstance(source, str) else ""


def _extract_users_detail(raw_inb):
    detail = []
    itype = raw_inb.get("type", "")
    server_pwd = _inbound_text(raw_inb, "password")
    if isinstance(raw_inb.get("users"), list) and raw_inb["users"]:
        for user in raw_inb["users"]:
            u = _config_display_fields(user, _MEMBER_FIELDS + ("password",))
            raw_upwd = u.get("password") or ""
            client_pwd = (
                f"{server_pwd}:{raw_upwd}"
                if (itype == "shadowsocks" and server_pwd and raw_upwd and ":" not in raw_upwd)
                else raw_upwd
            )
            detail.append(
                {
                    "name": u.get("name") or u.get("username") or "",
                    "username": u.get("username") or u.get("name") or "",
                    "uuid": u.get("uuid") or "",
                    "password": client_pwd,
                    "userPassword": raw_upwd,
                    "flow": u.get("flow") or "",
                }
            )
    elif itype == "shadowsocks" and server_pwd:
        username = _inbound_text(raw_inb, "tag") or "ss-user"
        detail.append(
            {
                "name": username,
                "username": username,
                "uuid": "",
                "password": server_pwd,
                "userPassword": server_pwd,
                "flow": "",
            }
        )
    return detail


def handle_sb_config(_params):
    wg_tunnel = None
    if not os.path.isfile(CONFIG_PATH):
        return {
            "installed": False,
            "version": get_sb_ver(),
            "configPath": CONFIG_PATH,
            "antichina": False,
            "inbounds": [],
            "outbounds": [],
            "rules": [],
            "dns": {},
            "log": {},
            "backups": [],
            "rawJson": "",
            "wgTunnel": wg_tunnel,
        }
    sc, disabled = _member_config_snapshot()
    sanitized = _config_display_view(sc)
    inbounds_view = []
    # 单节点分享与导出只从结构化入站读取所需凭据，与上面的展示投影隔离。
    for idx, raw_inb in enumerate(sc.get("inbounds", [])):
        inb = sanitized["inbounds"][idx]
        users_detail = _extract_users_detail(raw_inb)
        # 暂停列表由主入站维护，保留 UUID 供界面恢复，导出器跳过停用项。
        if idx == 0 and raw_inb.get("type") == "vless":
            users_detail.extend(
                dict(_config_display_fields(user, _MEMBER_FIELDS), enabled=False)
                for user in disabled
            )
        inbounds_view.append(
            {
                "index": idx,
                "tag": inb.get("tag", f"inbound-{idx}"),
                "type": inb.get("type", ""),
                "listenPort": inb.get("listen_port"),
                "sni": _inbound_text(raw_inb, "tls", "server_name"),
                "shortId": _inbound_text(raw_inb, "tls", "reality", "short_id"),
                "transport": _inbound_text(raw_inb, "transport", "type"),
                "wsPath": _inbound_text(raw_inb, "transport", "path"),
                "wsHost": _inbound_text(raw_inb, "transport", "headers", "Host"),
                "handshakeBindInterface": _inbound_text(raw_inb, "tls", "reality", "handshake", "bind_interface"),
                "handshakeInet4Bind": _inbound_text(raw_inb, "tls", "reality", "handshake", "inet4_bind_address"),
                "maxTimeDifference": _inbound_text(raw_inb, "tls", "reality", "max_time_difference"),
                "method": _inbound_text(raw_inb, "method"),
                "password": _inbound_text(raw_inb, "password"),
                "userCount": len(users_detail),
                "users": [u.get("name") or u.get("username") or u.get("uuid", "") for u in users_detail],
                "usersDetail": users_detail,
                "isPrimary": idx == 0,
            }
        )
    backups = sorted(
        (f for f in os.listdir(SINGBOX_DIR) if f.startswith(BACKUP_PREFIX)),
        reverse=True,
    )
    return {
        "installed": True,
        "version": get_sb_ver(),
        "configPath": CONFIG_PATH,
        "inbounds": inbounds_view,
        "antichina": is_antichina_enabled(sc),
        "outbounds": sanitized["outbounds"],
        "rules": sanitized["route"]["rules"],
        "dns": sanitized["dns"],
        "log": sanitized["log"],
        "backups": backups[:MAX_BACKUP_VIEW],
        "rawJson": json.dumps(sanitized, indent=2, ensure_ascii=False) if _params.get("includeRaw", True) else "",
        "wgTunnel": wg_tunnel,
    }


def _validate_domain(domain):
    if not isinstance(domain, str) or not re.fullmatch(DOMAIN_PATTERN, domain):
        raise ValueError("域名格式无效")
    return domain


def _validate_cert_path(path):
    if not isinstance(path, str) or not re.fullmatch(r"/[A-Za-z0-9._/-]{1,240}", path) or any(part in (".", "..") for part in path.split("/")):
        raise ValueError("证书路径格式无效")
    return path


def _validate_pem(value, labels):
    if not isinstance(value, str) or len(value) > 65536 or "\r" in value or "\0" in value:
        raise ValueError("PEM 必须使用 LF 换行且不超过 64 KiB")
    lines = value.strip().splitlines()
    if len(lines) < 3 or not any(lines[0] == f"-----BEGIN {label}-----" and lines[-1] == f"-----END {label}-----" for label in labels):
        raise ValueError("PEM 首尾边界不匹配")
    try:
        base64.b64decode("".join(lines[1:-1]), validate=True)
    except ValueError as exc:
        raise ValueError("PEM 正文无效") from exc


def _tls_config(args, existing=None):
    mode = args.get("certMode")
    if not mode:
        if existing and existing.get("tls"):
            return json.loads(json.dumps(existing["tls"]))
        raise ValueError("新建 TLS 入站必须选择证书模式")
    domain = _validate_domain(args.get("domain"))
    result = {"enabled": True, "server_name": domain}
    if mode == "acme_native":
        email = args.get("email") or ""
        provider = args.get("provider") or "letsencrypt"
        if not re.fullmatch(r"[A-Za-z0-9_+%-]+(?:\.[A-Za-z0-9_+%-]+)*@(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+[A-Za-z]{2,63}", email) or provider not in ("letsencrypt", "zerossl"):
            raise ValueError("ACME 邮箱或提供商格式无效")
        result["acme"] = {"domain": [domain], "data_directory": ACME_DATA_DIR, "email": email, "provider": provider}
    elif mode == "existing_files":
        result.update(certificate_path=_validate_cert_path(args.get("certificatePath")), key_path=_validate_cert_path(args.get("keyPath")))
    elif mode == "origin_pem":
        _validate_pem(args.get("certificatePem"), ("CERTIFICATE",))
        _validate_pem(args.get("keyPem"), ("PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"))
        result.update(certificate_path=f"{CERT_DIR}/{domain}.crt", key_path=f"{CERT_DIR}/{domain}.key")
    else:
        raise ValueError("未知证书模式")
    return result


@contextlib.contextmanager
def _certificate_transaction(args, rollback_failures):
    previous = []
    try:
        if args.get("certMode") == "acme_native":
            if os.path.islink(ACME_DATA_DIR):
                raise ValueError("拒绝使用 ACME 目录符号链接")
            os.makedirs(ACME_DATA_DIR, mode=0o700, exist_ok=True)
            owner = os.stat(CONFIG_PATH)
            os.chown(ACME_DATA_DIR, owner.st_uid, owner.st_gid)
        if args.get("certMode") == "existing_files":
            for field in ("certificatePath", "keyPath"):
                path = _validate_cert_path(args.get(field))
                with open(path, "rb") as handle:
                    handle.read(1)
        if args.get("certMode") == "origin_pem":
            domain = _validate_domain(args.get("domain"))
            if os.path.islink(CERT_DIR):
                raise ValueError("拒绝使用证书目录符号链接")
            os.makedirs(CERT_DIR, mode=0o700, exist_ok=True)
            owner = os.stat(CONFIG_PATH)
            os.chown(CERT_DIR, owner.st_uid, owner.st_gid)
            for suffix, field, labels in (("crt", "certificatePem", ("CERTIFICATE",)), ("key", "keyPem", ("PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"))):
                pem = args.get(field)
                _validate_pem(pem, labels)
                path = f"{CERT_DIR}/{domain}.{suffix}"
                if os.path.islink(path):
                    raise ValueError("拒绝覆盖证书符号链接")
                old = None
                stat = None
                if os.path.exists(path):
                    stat = os.stat(path)
                    with open(path, "rb") as handle:
                        old = handle.read()
                fd, temp = tempfile.mkstemp(prefix=".cert-", dir=CERT_DIR)
                try:
                    with os.fdopen(fd, "w", encoding="ascii", newline="\n") as handle:
                        handle.write(pem)
                        handle.flush()
                        os.fsync(handle.fileno())
                    os.chmod(temp, 0o600)
                    os.chown(temp, owner.st_uid, owner.st_gid)
                    os.replace(temp, path)
                    previous.append((path, old, stat))
                finally:
                    with contextlib.suppress(FileNotFoundError):
                        os.unlink(temp)
        yield
    except Exception:
        for path, old, stat in reversed(previous):
            with _rollback_step(rollback_failures, "证书恢复 " + os.path.basename(path)):
                if old is None:
                    with contextlib.suppress(FileNotFoundError):
                        os.unlink(path)
                    continue
                fd, temp = tempfile.mkstemp(prefix=".restore-", dir=CERT_DIR)
                try:
                    with os.fdopen(fd, "wb") as handle:
                        handle.write(old)
                    os.chmod(temp, stat.st_mode & 0o777)
                    os.chown(temp, stat.st_uid, stat.st_gid)
                    os.replace(temp, path)
                finally:
                    with contextlib.suppress(FileNotFoundError):
                        os.unlink(temp)
        raise


def _find_local_dns_tag(sc):
    for srv in (sc.get("dns") or {}).get("servers", []):
        if isinstance(srv, dict) and srv.get("tag") == "local-dns" and not srv.get("detour"):
            return "local-dns"
    return None


def _build_vps_inbound(proto, tag, port, args, existing=None, base_vless=None, local_dns_tag=None):
    if proto in TLS_INBOUND_PROTOS:
        result = json.loads(json.dumps(existing)) if existing and existing.get("type") == proto else {}
        tls_existing = existing if existing and existing.get("type") == proto else None
        result.update(type=proto, tag=tag, listen=result.get("listen") or "::", listen_port=port, tls=_tls_config(args, tls_existing))
        if not result.get("users"):
            user = {"name": args.get("username") or "user"}
            if proto == "vmess":
                user["uuid"] = str(uuid.UUID(args["password"])) if args.get("password") else str(uuid.uuid4())
            elif proto == "tuic":
                user.update(uuid=str(uuid.uuid4()), password=args.get("password") or secrets.token_hex(16))
            else:
                user["password"] = args.get("password") or secrets.token_hex(16)
            result["users"] = [user]
        if args.get("username"):
            result["users"][0]["name"] = args["username"]
        if args.get("password"):
            if proto == "vmess":
                result["users"][0]["uuid"] = str(uuid.UUID(args["password"]))
            else:
                result["users"][0]["password"] = args["password"]
        if proto == "vmess":
            path = args.get("wsPath") or (existing or {}).get("transport", {}).get("path") or DEFAULT_WS_PATH
            if not path.startswith("/") or len(path) > 1024 or any(ord(char) < 32 for char in path):
                raise ValueError("WebSocket 路径格式无效")
            if (result.get("transport") or {}).get("type") != "ws":
                result["transport"] = {"type": "ws"}
            result["transport"]["path"] = path
            if args.get("wsHost"):
                result["transport"].setdefault("headers", {})["Host"] = _validate_domain(args["wsHost"])
        if proto == "tuic":
            result["congestion_control"] = "bbr"
            result["tls"]["alpn"] = ["h3"]
        return result
    if proto == "vless":
        sni = (args.get("sni") or (existing or {}).get("tls", {}).get("server_name") or DEFAULT_SNI).strip()
        ref = existing if (existing and existing.get("type") == "vless") else (base_vless or {})
        ref_tls = ref.get("tls", {}) if isinstance(ref.get("tls"), dict) else {}
        ref_reality = ref_tls.get("reality", {}) if isinstance(ref_tls.get("reality"), dict) else {}
        ref_handshake = ref_reality.get("handshake", {}) if isinstance(ref_reality.get("handshake"), dict) else {}
        priv_key = ref_reality.get("private_key", "")
        if not priv_key:
            out, _, rc = run_cmd([resolve_singbox_bin(), "generate", "reality-keypair"], timeout=10)
            keys = dict(line.split(":", 1) for line in out.splitlines() if ":" in line)
            priv_key = keys.get("PrivateKey", "").strip()
            public_key = keys.get("PublicKey", "").strip()
            if rc or not priv_key or not public_key:
                raise RuntimeError("Reality 密钥生成失败或输出格式无效")
            args["_generatedPublicKey"] = public_key
        sids = ref_reality.get("short_id", [])
        if isinstance(sids, list) and sids:
            short_ids = list(sids)
        elif isinstance(sids, str) and sids:
            short_ids = [sids]
        else:
            short_ids = [secrets.token_hex(8)]
        if existing and existing.get("type") == "vless" and existing.get("users"):
            users_copy = json.loads(json.dumps(existing["users"]))
        elif not args.get("setup") and base_vless and base_vless.get("users"):
            users_copy = json.loads(json.dumps(base_vless["users"]))
        else:
            uname = (args.get("username") or "me").strip()
            uid = (args.get("password") or "").strip() or str(uuid.uuid4())
            users_copy = [{"name": uname, "uuid": uid, "flow": DEFAULT_VLESS_FLOW}]
        # 深拷贝已有 Reality/TLS 配置以无损保留 bind_interface、inet4_bind_address、max_time_difference 等高级字段
        handshake_cfg = json.loads(json.dumps(ref_handshake)) if ref_handshake else {}
        handshake_cfg["server"] = sni
        handshake_cfg.setdefault("server_port", 443)
        if local_dns_tag and not handshake_cfg.get("domain_resolver"):
            handshake_cfg["domain_resolver"] = local_dns_tag
        reality_cfg = json.loads(json.dumps(ref_reality)) if ref_reality else {}
        reality_cfg["enabled"] = True
        reality_cfg["handshake"] = handshake_cfg
        reality_cfg["private_key"] = priv_key
        reality_cfg["short_id"] = short_ids
        tls_cfg = json.loads(json.dumps(ref_tls)) if ref_tls else {}
        tls_cfg["enabled"] = True
        tls_cfg["server_name"] = sni
        tls_cfg["reality"] = reality_cfg
        inb_base = (
            json.loads(json.dumps(existing))
            if (existing and existing.get("type") == "vless")
            else {}
        )
        inb_base.update(
            {
                "type": "vless",
                "tag": tag,
                "listen": inb_base.get("listen") or ("::" if args.get("setup") else "0.0.0.0"),
                "listen_port": port,
                "users": users_copy,
                "tls": tls_cfg,
            }
        )
        if existing is None or "tcp_fast_open" not in inb_base:
            inb_base.setdefault("tcp_fast_open", True)
        return inb_base
    if proto == "shadowsocks":
        method = (
            args.get("method")
            or ((existing or {}).get("method") if (existing and existing.get("type") == "shadowsocks") else "")
            or SS2022_METHOD
        ).strip()
        klen = _ss2022_key_len(method)
        raw_pwd = (args.get("password") or "").strip()
        if not raw_pwd and existing and existing.get("type") == "shadowsocks":
            raw_pwd = (existing.get("password") or "").strip()
        if klen is not None:
            try:
                if not raw_pwd or len(base64.b64decode(raw_pwd)) != klen:
                    raw_pwd = base64.b64encode(os.urandom(klen)).decode("ascii")
            except Exception:
                raw_pwd = base64.b64encode(os.urandom(klen)).decode("ascii")
        elif not raw_pwd:
            raw_pwd = base64.b64encode(os.urandom(16)).decode("ascii")
        res = {
            "type": "shadowsocks",
            "tag": tag,
            "listen": (existing or {}).get("listen") or ("::" if args.get("setup") else "0.0.0.0"),
            "listen_port": port,
            "method": method,
            "password": raw_pwd,
        }
        if existing and existing.get("type") == "shadowsocks" and "tcp_fast_open" in existing:
            res["tcp_fast_open"] = bool(existing["tcp_fast_open"])
        else:
            res["tcp_fast_open"] = True
        if (
            klen is not None
            and existing
            and existing.get("type") == "shadowsocks"
            and isinstance(existing.get("users"), list)
            and existing["users"]
        ):
            res["users"] = json.loads(json.dumps(existing["users"]))
        return res
    if proto in ("socks", "http", "mixed"):
        uname = (args.get("username") or "user").strip()
        pwd = (args.get("password") or "").strip() or secrets.token_hex(12)
        existing_users = (
            existing.get("users", [])
            if (existing and existing.get("type") in ("socks", "http", "mixed") and isinstance(existing.get("users"), list))
            else []
        )
        if existing_users and not args.get("username") and not args.get("password"):
            users_arr = json.loads(json.dumps(existing_users))
        elif existing_users and args.get("replaceFirstUser"):
            users_arr = json.loads(json.dumps(existing_users))
            users_arr[0] = {"username": uname, "password": pwd}
        else:
            users_arr = [{"username": uname, "password": pwd}]
        return {
            "type": proto,
            "tag": tag,
            "listen": "0.0.0.0",
            "listen_port": port,
            "users": users_arr,
        }
    raise ValueError(f"不支持的协议类型: {proto}")


@_serialized_config
def handle_sb_inbound_mutate(args):
    with open(CONFIG_PATH, "r", encoding="utf-8") as f:
        sc = json.load(f)
    op = args["op"]
    inbs = sc.setdefault("inbounds", [])
    ufw_port_add = None
    ufw_port_del = None
    ufw_proto_add = "tcp"
    ufw_proto_del = "tcp"
    skip_ufw = bool(args.get("skipUfw"))
    extra = {}
    base_vless = next((i for i in inbs if i.get("type") == "vless" and
                       (i.get("tls") or {}).get("reality", {}).get("private_key")), None)
    local_dns_tag = _find_local_dns_tag(sc)

    if op == "add":
        proto = args.get("proto") or "vless"
        port = int(args["port"])
        tag = args["tag"].strip()
        if (port != STANDARD_TLS_PORT and port < MIN_HIGH_LISTEN_PORT) or port > 65535:
            raise ValueError("端口必须为 443 或 1024-65535 之间")
        if any(i.get("listen_port") == port for i in inbs):
            raise ValueError(f"端口 {port} 已被现有节点占用")
        if any(i.get("tag") == tag for i in inbs):
            raise ValueError(f"节点标识 {tag} 已存在")

        new_inb = _build_vps_inbound(proto, tag, port, args, existing=None, base_vless=base_vless, local_dns_tag=local_dns_tag)
        inbs.append(new_inb)
        ufw_port_add = port
        ufw_proto_add = proto
        if proto == "shadowsocks":
            extra = {"method": new_inb["method"], "password": new_inb["password"], "port": port}
        tr_label = "/".join(t.upper() for t in _ufw_transports_for(proto))
        msg = f"已新增 {proto.upper()} 节点「{tag}」(端口 {port})，请同步核查安全组放行 {tr_label} {port}"
    elif op == "edit":
        orig_tag = (args.get("origTag") or "").strip()
        idx = next((i for i, x in enumerate(inbs) if x.get("tag") == orig_tag), -1)
        if idx < 0:
            raise ValueError(f"未找到入站节点「{orig_tag}」")
        cur = inbs[idx]
        proto = (args.get("proto") or cur.get("type") or "vless").strip()
        port = int(args.get("port") or cur.get("listen_port"))
        tag = (args.get("tag") or orig_tag).strip()
        if (port != STANDARD_TLS_PORT and port < MIN_HIGH_LISTEN_PORT) or port > 65535:
            raise ValueError("端口必须为 443 或 1024-65535 之间")
        if any(i != idx and x.get("listen_port") == port for i, x in enumerate(inbs)):
            raise ValueError(f"端口 {port} 已被其他节点占用")
        if any(i != idx and x.get("tag") == tag for i, x in enumerate(inbs)):
            raise ValueError(f"节点标识「{tag}」已存在")
        if idx == 0 and proto != cur.get("type"):
            raise ValueError("主 VPS 首个主力入站受保护，请勿更改其协议类型（可新增独立端口节点）")

        old_port = cur.get("listen_port")
        args_edit = dict(args)
        args_edit["replaceFirstUser"] = True
        inbs[idx] = _build_vps_inbound(proto, tag, port, args_edit, existing=cur, base_vless=base_vless, local_dns_tag=local_dns_tag)
        if old_port != port or cur.get("type") != proto or args.get("certMode") == "acme_native":
            ufw_port_add = port
            ufw_proto_add = proto
        if old_port != port or cur.get("type") != proto:
            ufw_port_del = old_port
            ufw_proto_del = cur.get("type") or "tcp"
        msg = f"已更新节点「{tag}」({proto.upper()} :{port})"
    elif op == "upsert_user":
        tag = (args.get("tag") or "").strip()
        idx = next((i for i, x in enumerate(inbs) if x.get("tag") == tag), -1)
        if idx < 0:
            raise ValueError(f"未找到入站节点「{tag}」")
        inb = inbs[idx]
        itype = inb.get("type", "")
        orig_name = (args.get("origName") or "").strip()
        uname = (args.get("username") or "").strip()
        pwd = (args.get("password") or "").strip()
        if not uname:
            raise ValueError("用户名不能为空")
        if itype == "vless":
            users = inb.setdefault("users", [])
            uid = pwd or str(uuid.uuid4())
            if orig_name:
                target = next((u for u in users if u.get("name") == orig_name), None)
                if not target:
                    raise ValueError(f"未找到用户 {orig_name}")
                target["name"] = uname
                if pwd:
                    target["uuid"] = pwd
            else:
                if any(u.get("name") == uname for u in users):
                    raise ValueError(f"用户 {uname} 已存在")
                users.append({"name": uname, "uuid": uid, "flow": DEFAULT_VLESS_FLOW})
            msg = f"已更新 VLESS 节点「{tag}」用户「{uname}」"
        elif itype in TLS_INBOUND_PROTOS:
            users = inb.setdefault("users", [])
            target = next((u for u in users if u.get("name") == orig_name), None) if orig_name else None
            if orig_name and target is None:
                raise ValueError(f"未找到用户 {orig_name}")
            if any(u is not target and u.get("name") == uname for u in users):
                raise ValueError(f"用户 {uname} 已存在")
            creating = target is None
            target = target if target is not None else {}
            target["name"] = uname
            if itype == "vmess":
                if pwd or creating:
                    target["uuid"] = str(uuid.UUID(pwd)) if pwd else str(uuid.uuid4())
            else:
                if itype == "tuic" and creating:
                    target["uuid"] = str(uuid.uuid4())
                if pwd or creating:
                    target["password"] = pwd or secrets.token_hex(16)
            if creating:
                users.append(target)
            msg = f"已更新 {itype.upper()} 节点「{tag}」用户「{uname}」"
        elif itype in ("socks", "http", "mixed"):
            users = inb.setdefault("users", [])
            final_pwd = pwd or secrets.token_hex(12)
            if orig_name:
                target = next((u for u in users if u.get("username") == orig_name), None)
                if not target:
                    raise ValueError(f"未找到用户 {orig_name}")
                target["username"] = uname
                if pwd:
                    target["password"] = pwd
            else:
                if any(u.get("username") == uname for u in users):
                    raise ValueError(f"用户 {uname} 已存在")
                users.append({"username": uname, "password": final_pwd})
            msg = f"已更新 {itype.upper()} 节点「{tag}」用户「{uname}」"
        elif itype == "shadowsocks":
            method = inb.get("method") or SS2022_METHOD
            klen = _ss2022_key_len(method)
            if klen is not None:
                try:
                    if not inb.get("password") or len(base64.b64decode(inb["password"])) != klen:
                        inb["password"] = base64.b64encode(os.urandom(klen)).decode("ascii")
                except Exception:
                    inb["password"] = base64.b64encode(os.urandom(klen)).decode("ascii")
                users = inb.setdefault("users", [])
                if orig_name and users:
                    if uname != orig_name and any(u.get("name") == uname for u in users):
                        raise ValueError(f"用户 {uname} 已存在")
                    target = next((u for u in users if u.get("name") == orig_name), None)
                    if not target:
                        raise ValueError(f"未找到用户 {orig_name}")
                    target["name"] = uname
                    if pwd:
                        target["password"] = _normalize_ss2022_user_psk(pwd, klen)
                else:
                    if any(u.get("name") == uname for u in users):
                        raise ValueError(f"用户 {uname} 已存在")
                    users.append({"name": uname, "password": _normalize_ss2022_user_psk(pwd, klen)})
                msg = f"已更新 SS-2022 EIH 节点「{tag}」用户「{uname}」"
            else:
                if pwd:
                    inb["password"] = pwd
                else:
                    inb["password"] = base64.b64encode(os.urandom(16)).decode("ascii")
                msg = f"已更新 Shadowsocks 节点「{tag}」密码"
        else:
            raise ValueError(f"节点协议 {itype} 暂不支持独立用户编辑")
    elif op == "delete_user":
        tag = (args.get("tag") or "").strip()
        uname = (args.get("username") or "").strip()
        idx = next((i for i, x in enumerate(inbs) if x.get("tag") == tag), -1)
        if idx < 0:
            raise ValueError(f"未找到入站节点「{tag}」")
        inb = inbs[idx]
        users = inb.get("users", [])
        if len(users) <= 1:
            raise ValueError("每个节点至少保留 1 个有效用户")
        new_users = [u for u in users if (u.get("name") or u.get("username")) != uname]
        if len(new_users) == len(users):
            raise ValueError(f"未找到用户 {uname}")
        inb["users"] = new_users
        msg = f"已从节点「{tag}」移除用户「{uname}」"
    elif op == "delete":
        tag = args["tag"]
        idx = next((i for i, x in enumerate(inbs) if x.get("tag") == tag), -1)
        if idx < 0:
            raise ValueError("未找到该入站节点")
        if idx == 0:
            raise ValueError("主节点受保护，禁止直接删除（避免所有成员断连）")
        removed = inbs.pop(idx)
        ufw_port_del = removed.get("listen_port")
        ufw_proto_del = removed.get("type") or "tcp"
        msg = f"已删除入站节点「{tag}」(端口 {ufw_port_del})"
    elif op == "restore":
        bak_name = os.path.basename(args["backup"])
        if not bak_name.startswith(BACKUP_PREFIX):
            raise ValueError("非法备份文件名")
        bak_full = os.path.join(SINGBOX_DIR, bak_name)
        if not os.path.exists(bak_full):
            raise ValueError("备份文件不存在")
        with open(bak_full, "r", encoding="utf-8") as bf:
            sc = json.load(bf)
        msg = f"已恢复历史备份 {bak_name}"
    else:
        raise ValueError("未知操作")

    atomic_apply_config(
        sc,
        ufw_port_add=ufw_port_add,
        ufw_port_del=ufw_port_del,
        ufw_proto_add=ufw_proto_add,
        ufw_proto_del=ufw_proto_del,
        skip_ufw=skip_ufw,
        certificate_args=args if op in ("add", "edit") else None,
    )
    generated = args.get("_generatedPublicKey") or locals().get("args_edit", {}).get("_generatedPublicKey")
    if generated:
        extra.update(publicKey=generated, realityPublicKey=generated)
    return {"ok": True, "message": msg, "restarting": True, **extra}


def handle_service(params):
    act = params.get("action", "")
    if act == "restart":
        subprocess.Popen(
            ["bash", "-c", "sleep 0.3 && systemctl restart sing-box"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        return {"output": "sing-box 正在平滑重启，2 秒后自动恢复连接", "restarting": True}
    if act in ("check", "reload"):
        _check_singbox_config(CONFIG_PATH, timeout=8)
        if act == "check":
            return {"output": "配置语法 100% 校验通过"}
        subprocess.Popen(
            ["bash", "-c", "sleep 0.3 && systemctl reload-or-restart sing-box"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        return {"output": "配置语法校验通过，sing-box 正在重新加载", "restarting": True}
    if act == "ports":
        out, _, _ = run_cmd(["ss", "-tulnp"], timeout=5)
        return {"output": out}
    raise ValueError("不支持的操作")


VPS_LEDGER_SCRIPT = r'''#!/usr/bin/env python3
# NODEDECK_LEDGER_SCHEMA=2
"""NodeDeck VPS Persistent Traffic Ledger + 24/7 Metrics History + Multi-IP Sharing Daemon (stdlib only, ~10MB RAM)."""
import datetime
import ipaddress
import json
import os
import re
import shutil
import signal
import subprocess
import time
import urllib.request

CONFIG_PATH = "/etc/sing-box/config.json"
LEDGER_DIR = "/var/lib/nodedeck"
LEDGER_PATH = "/var/lib/nodedeck/traffic_ledger.json"
METRICS_PATH = "/var/lib/nodedeck/metrics_history.jsonl"
POLICY_PATH = "/var/lib/nodedeck/storage_policy.json"
POLL_SEC = 10
FLUSH_SEC = 30
METRICS_INTERVAL_SEC = 60
PRUNE_INTERVAL_SEC = 600
DEFAULT_RETENTION_DAYS = 7
ALLOWED_RETENTION_DAYS = (1, 3, 7, 14, 30)
DEFAULT_MAX_BYTES = 2 * 1024 * 1024
MAX_METRICS_SAMPLES = 10080
LOW_DISK_FREE_BYTES = 512 * 1024 * 1024
HIGH_DISK_USED_PCT = 92.0
MAX_RECENT_IPS = 24
MAX_CONCURRENT_EVENTS = 50
CONCURRENT_EVENT_COOLDOWN_SEC = 300
VIRTUAL_IFACE_PREFIXES = ("lo", "wg", "usvpswg", "tun", "tap", "docker", "veth", "br-", "virbr", "tailscale")

RUNNING = True


def _stop_handler(_signum, _frame):
    global RUNNING
    RUNNING = False


signal.signal(signal.SIGTERM, _stop_handler)
signal.signal(signal.SIGINT, _stop_handler)


def load_policy():
    policy = {
        "retentionDays": DEFAULT_RETENTION_DAYS,
        "maxBytes": DEFAULT_MAX_BYTES,
        "lastPruneAt": 0,
        "lowDiskGuard": False,
    }
    if os.path.exists(POLICY_PATH):
        try:
            with open(POLICY_PATH, "r", encoding="utf-8") as f:
                raw = json.load(f)
            if isinstance(raw, dict):
                rd = int(raw.get("retentionDays", DEFAULT_RETENTION_DAYS) or DEFAULT_RETENTION_DAYS)
                if rd in ALLOWED_RETENTION_DAYS:
                    policy["retentionDays"] = rd
                mb = int(raw.get("maxBytes", DEFAULT_MAX_BYTES) or DEFAULT_MAX_BYTES)
                if 262144 <= mb <= 8 * 1024 * 1024:
                    policy["maxBytes"] = mb
                policy["lastPruneAt"] = int(raw.get("lastPruneAt", 0) or 0)
                policy["lowDiskGuard"] = bool(raw.get("lowDiskGuard", False))
        except Exception:
            pass
    return policy


def save_policy(policy):
    os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
    tmp = POLICY_PATH + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(policy, f, ensure_ascii=False, separators=(",", ":"))
        f.write("\n")
    os.chmod(tmp, 0o600)
    os.replace(tmp, POLICY_PATH)


def normalize_ip(raw):
    s = str(raw or "").strip()
    if not s:
        return None
    if s.startswith("["):
        s = s[1:].split("]", 1)[0]
    elif s.count(":") == 1:
        s = s.split(":", 1)[0]
    try:
        addr = ipaddress.ip_address(s)
    except ValueError:
        return None
    if isinstance(addr, ipaddress.IPv6Address) and addr.ipv4_mapped:
        addr = addr.ipv4_mapped
    if addr.is_loopback or addr.is_unspecified:
        return None
    if isinstance(addr, ipaddress.IPv4Address):
        parts = str(addr).split(".")
        return str(addr), f"{parts[0]}.{parts[1]}.{parts[2]}.0/24", False
    segs = addr.exploded.split(":")
    short_prefix = ":".join(str(int(x, 16)) if False else f"{int(x, 16):x}" for x in segs[:4])
    return str(addr), f"{short_prefix}::/64", True


def load_clash_conf():
    try:
        with open(CONFIG_PATH, "r", encoding="utf-8") as f:
            sc = json.load(f)
        ca = sc.get("experimental", {}).get("clash_api", {})
        users = []
        for inb in sc.get("inbounds", []):
            for u in inb.get("users", []):
                n = u.get("name") or u.get("username")
                if n and n not in users:
                    users.append(n)
        return ca.get("external_controller", ""), ca.get("secret", ""), users
    except Exception:
        return "", "", []


def load_ledger():
    now = datetime.datetime.now()
    day = now.strftime("%Y-%m-%d")
    mon = now.strftime("%Y-%m")
    if os.path.exists(LEDGER_PATH):
        try:
            with open(LEDGER_PATH, "r", encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict) and isinstance(data.get("users"), dict):
                data["version"] = 2
                data.setdefault("day", day)
                data.setdefault("month", mon)
                data.setdefault("concurrentEvents", [])
                return data
        except Exception:
            pass
    return {"version": 2, "updatedAt": int(time.time()), "day": day, "month": mon, "users": {}, "concurrentEvents": []}


def save_ledger(data):
    os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
    data["version"] = 2
    data["updatedAt"] = int(time.time())
    tmp = LEDGER_PATH + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, separators=(",", ":"))
        f.write("\n")
    os.chmod(tmp, 0o600)
    os.replace(tmp, LEDGER_PATH)


def rollover(data):
    now = datetime.datetime.now()
    day = now.strftime("%Y-%m-%d")
    mon = now.strftime("%Y-%m")
    changed = False
    if data.get("day") != day:
        reset_mon = data.get("month") != mon
        for st in data.get("users", {}).values():
            st["todayUp"] = 0
            st["todayDown"] = 0
            if reset_mon:
                st["monthUp"] = 0
                st["monthDown"] = 0
        data["day"] = day
        data["month"] = mon
        changed = True
    return changed


def prune_ledger_ips(data, retention_days):
    now_sec = int(time.time())
    cutoff = now_sec - max(1, int(retention_days)) * 86400
    day_cutoff = now_sec - 86400
    try:
        with open(os.path.join(LEDGER_DIR, "ip_cutoff.json"), encoding="utf-8") as f:
            through = int(json.load(f)["through"]) + 1
        cutoff = max(cutoff, through)
        day_cutoff = max(day_cutoff, through)
    except (OSError, TypeError, KeyError, ValueError):
        pass
    changed = False
    for st in data.get("users", {}).values():
        if not isinstance(st, dict):
            continue
        raw_ips = st.get("recentIps")
        if isinstance(raw_ips, list):
            kept = [item for item in raw_ips if isinstance(item, dict) and int(item.get("lastSeen", 0) or 0) >= cutoff]
            kept.sort(key=lambda x: int(x.get("lastSeen", 0) or 0), reverse=True)
            kept = kept[:MAX_RECENT_IPS]
            if len(kept) != len(raw_ips):
                st["recentIps"] = kept
                changed = True
        last_conc = int(st.get("lastConcurrentAt", 0) or 0)
        if last_conc > 0 and last_conc < day_cutoff:
            st["peakConcurrentSubnets24h"] = 0
            st["lastConcurrentAt"] = 0
            st["lastConcurrentIps"] = []
            changed = True
    events = data.get("concurrentEvents")
    if isinstance(events, list):
        kept_ev = [e for e in events if isinstance(e, dict) and int(e.get("ts", 0) or 0) >= cutoff][-MAX_CONCURRENT_EVENTS:]
        if len(kept_ev) != len(events):
            data["concurrentEvents"] = kept_ev
            changed = True
    return changed


def prune_metrics_history(retention_days, max_bytes, trim_to_hours=None):
    if not os.path.isfile(METRICS_PATH):
        return
    now_sec = int(time.time())
    window_sec = int(trim_to_hours) * 3600 if trim_to_hours is not None else max(1, int(retention_days)) * 86400
    cutoff = now_sec - window_sec
    kept = []
    try:
        with open(METRICS_PATH, "r", encoding="utf-8", errors="ignore") as f:
            for line in f:
                s = line.strip()
                if not s:
                    continue
                try:
                    ts = int(json.loads(s).get("t", 0) or 0)
                except Exception:
                    continue
                if ts >= cutoff:
                    kept.append(s)
    except Exception:
        return
    if len(kept) > MAX_METRICS_SAMPLES:
        kept = kept[-MAX_METRICS_SAMPLES:]
    budget = max(65536, int(max_bytes) - 131072)
    trimmed = []
    acc = 0
    for s in reversed(kept):
        ln = len(s.encode("utf-8")) + 1
        if acc + ln > budget and trimmed:
            break
        trimmed.append(s)
        acc += ln
    trimmed.reverse()
    os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
    tmp = METRICS_PATH + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        for s in trimmed:
            f.write(s + "\n")
    os.chmod(tmp, 0o600)
    os.replace(tmp, METRICS_PATH)


def detect_physical_iface():
    try:
        proc = subprocess.run(["ip", "-4", "route", "show", "table", "main", "default"], capture_output=True, text=True, timeout=3)
        if proc.returncode == 0:
            for line in proc.stdout.splitlines():
                m = re.search(r"\bdev\s+(\S+)", line)
                if m and not any(m.group(1).startswith(p) for p in VIRTUAL_IFACE_PREFIXES):
                    return m.group(1)
    except Exception:
        pass
    try:
        with open("/proc/net/dev", "r", encoding="utf-8") as f:
            for line in f.readlines()[2:]:
                if ":" in line:
                    cand = line.split(":", 1)[0].strip()
                    if cand and not any(cand.startswith(p) for p in VIRTUAL_IFACE_PREFIXES):
                        return cand
    except Exception:
        pass
    return ""


def read_cpu_raw():
    with open("/proc/stat", "r", encoding="utf-8") as f:
        parts = [int(x) for x in f.readline().split()[1:9]]
    return parts[3] + parts[4], sum(parts)


def read_net_raw(iface):
    with open("/proc/net/dev", "r", encoding="utf-8") as f:
        for line in f.readlines()[2:]:
            if ":" not in line:
                continue
            name, rest = line.split(":", 1)
            name = name.strip()
            if (iface and name == iface) or (not iface and name != "lo"):
                cols = rest.split()
                if len(cols) >= 10:
                    return name, int(cols[0]), int(cols[8])
    return iface, 0, 0


def append_metric_sample(sys_state, active_conns, online_members, policy):
    try:
        du = shutil.disk_usage("/")
        disk_pct = round(100.0 * du.used / max(1, du.total), 1)
        low_disk = du.free < LOW_DISK_FREE_BYTES or disk_pct >= HIGH_DISK_USED_PCT
        if low_disk:
            if not policy.get("lowDiskGuard"):
                policy["lowDiskGuard"] = True
                policy["lastPruneAt"] = int(time.time())
                save_policy(policy)
            prune_metrics_history(1, min(policy["maxBytes"], 262144), trim_to_hours=12)
            return
        elif policy.get("lowDiskGuard"):
            policy["lowDiskGuard"] = False
            save_policy(policy)

        cpu_now = read_cpu_raw()
        cpu_prev = sys_state.get("cpu")
        sys_state["cpu"] = cpu_now
        cpu_pct = 0.0
        if cpu_prev is not None:
            dt = cpu_now[1] - cpu_prev[1]
            cpu_pct = round(100.0 * (1.0 - (cpu_now[0] - cpu_prev[0]) / dt), 1) if dt > 0 else None

        mem = {}
        with open("/proc/meminfo", "r", encoding="utf-8") as f:
            for line in f:
                k, v = line.split(":", 1)
                mem[k] = int(v.strip().split()[0]) * 1024
        mem_total = max(1, mem.get("MemTotal", 0))
        mem_used = max(0, mem_total - mem.get("MemAvailable", mem.get("MemFree", 0)))
        mem_pct = round(100.0 * mem_used / mem_total, 1)

        iface = sys_state.get("iface") or detect_physical_iface()
        iface, rx_b, tx_b = read_net_raw(iface)
        sys_state["iface"] = iface
        now_t = time.time()
        net_prev = sys_state.get("net")
        sys_state["net"] = (now_t, iface, rx_b, tx_b)
        rec = {
            "t": int(now_t),
            "c": cpu_pct,
            "m": mem_pct,
            "d": disk_pct,
            "conns": int(active_conns),
            "online": int(online_members),
        }
        if net_prev is not None and net_prev[1] == iface and 1.0 <= (now_t - net_prev[0]) <= 300.0:
            dt_net = now_t - net_prev[0]
            if rx_b >= net_prev[2]:
                rec["rx"] = int(round((rx_b - net_prev[2]) / dt_net))
            if tx_b >= net_prev[3]:
                rec["tx"] = int(round((tx_b - net_prev[3]) / dt_net))

        os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
        with open(METRICS_PATH, "a", encoding="utf-8") as mf:
            mf.write(json.dumps(rec, separators=(",", ":")) + "\n")
        os.chmod(METRICS_PATH, 0o600)
    except Exception:
        pass


def extract_user(conn, users_list):
    meta = conn.get("metadata") or {}
    u = (
        meta.get("user")
        or meta.get("inboundUser")
        or meta.get("authUser")
        or meta.get("auth_user")
        or ""
    )
    if not u:
        rule_str = str(conn.get("rule") or "")
        m = re.search(r"auth_user=\[?([^\]\s,]+)\]?", rule_str)
        if m:
            u = m.group(1)
        elif str(conn.get("rulePayload") or "") in users_list:
            u = str(conn.get("rulePayload"))
    return u or "未标注"


def main():
    policy = load_policy()
    ledger = load_ledger()
    seed_only = bool(ledger.get("users")) and (0 <= int(time.time()) - int(ledger.get("updatedAt") or 0) < 120)
    rollover(ledger)
    prune_ledger_ips(ledger, policy["retentionDays"])
    prune_metrics_history(policy["retentionDays"], policy["maxBytes"])
    policy["lastPruneAt"] = int(time.time())
    save_policy(policy)
    save_ledger(ledger)

    prev = {}
    dirty = False
    last_flush = time.time()
    last_metric = 0.0
    last_prune = time.time()
    last_conc_event_by_user = {}
    sys_state = {"cpu": read_cpu_raw(), "iface": detect_physical_iface()}
    iface0, rx0, tx0 = read_net_raw(sys_state["iface"])
    sys_state["iface"] = iface0
    sys_state["net"] = (time.time(), iface0, rx0, tx0)
    ticks = 0

    while RUNNING:
        now_ts = time.time()
        now_sec = int(now_ts)
        if rollover(ledger):
            save_ledger(ledger)
            last_flush = now_ts
            dirty = False

        active_conns_count = 0
        online_users_now = set()
        ctrl, sec, users_list = load_clash_conf()
        if ctrl:
            try:
                req = urllib.request.Request(f"http://{ctrl}/connections")
                if sec:
                    req.add_header("Authorization", f"Bearer {sec}")
                with urllib.request.urlopen(req, timeout=4) as resp:
                    payload = json.loads(resp.read().decode("utf-8"))
                next_prev = {}
                tick_user_ips = {}
                conns = payload.get("connections") or []
                active_conns_count = len(conns)
                for conn in conns:
                    cid = conn.get("id") or ""
                    if not cid:
                        continue
                    cu = int(conn.get("upload") or 0)
                    cd = int(conn.get("download") or 0)
                    next_prev[cid] = (cu, cd)
                    uname = extract_user(conn, users_list)
                    online_users_now.add(uname)
                    meta = conn.get("metadata") or {}
                    norm = normalize_ip(meta.get("sourceIP") or "")
                    if norm:
                        tick_user_ips.setdefault(uname, {})[norm[0]] = norm

                    if seed_only:
                        continue
                    if cid in prev:
                        pu, pd = prev[cid]
                        du = (cu - pu) if cu >= pu else cu
                        dd = (cd - pd) if cd >= pd else cd
                    else:
                        du, dd = cu, cd
                    if du > 0 or dd > 0:
                        st = ledger["users"].setdefault(
                            uname,
                            {
                                "todayUp": 0,
                                "todayDown": 0,
                                "monthUp": 0,
                                "monthDown": 0,
                                "totalUp": 0,
                                "totalDown": 0,
                                "recentIps": [],
                                "peakConcurrentSubnets24h": 0,
                                "lastConcurrentAt": 0,
                                "lastConcurrentIps": [],
                            },
                        )
                        st["todayUp"] = int(st.get("todayUp", 0) or 0) + du
                        st["todayDown"] = int(st.get("todayDown", 0) or 0) + dd
                        st["monthUp"] = int(st.get("monthUp", 0) or 0) + du
                        st["monthDown"] = int(st.get("monthDown", 0) or 0) + dd
                        st["totalUp"] = int(st.get("totalUp", 0) or 0) + du
                        st["totalDown"] = int(st.get("totalDown", 0) or 0) + dd
                        dirty = True

                for uname, ip_map in tick_user_ips.items():
                    st = ledger["users"].setdefault(
                        uname,
                        {
                            "todayUp": 0,
                            "todayDown": 0,
                            "monthUp": 0,
                            "monthDown": 0,
                            "totalUp": 0,
                            "totalDown": 0,
                            "recentIps": [],
                            "peakConcurrentSubnets24h": 0,
                            "lastConcurrentAt": 0,
                            "lastConcurrentIps": [],
                        },
                    )
                    existing = {
                        item.get("ip"): item
                        for item in (st.get("recentIps") or [])
                        if isinstance(item, dict) and item.get("ip")
                    }
                    v4_subnets = set()
                    v6_subnets = set()
                    for ip_str, (_, subnet, is_v6) in ip_map.items():
                        if is_v6:
                            v6_subnets.add(subnet)
                        else:
                            v4_subnets.add(subnet)
                        rec = existing.get(ip_str)
                        if rec is None:
                            existing[ip_str] = {
                                "ip": ip_str,
                                "subnet": subnet,
                                "isIpv6": is_v6,
                                "firstSeen": now_sec,
                                "lastSeen": now_sec,
                                "hits": 1,
                            }
                        else:
                            rec["lastSeen"] = now_sec
                            rec["hits"] = int(rec.get("hits", 0) or 0) + 1
                    sorted_ips = sorted(existing.values(), key=lambda x: int(x.get("lastSeen", 0) or 0), reverse=True)[:MAX_RECENT_IPS]
                    st["recentIps"] = sorted_ips
                    all_subnets = sorted(v4_subnets | v6_subnets)
                    total_sub = len(all_subnets)
                    is_multi_concurrent = len(v4_subnets) >= 2 or len(v6_subnets) >= 2 or total_sub >= 3
                    if is_multi_concurrent:
                        st["peakConcurrentSubnets24h"] = max(int(st.get("peakConcurrentSubnets24h", 0) or 0), total_sub)
                        st["lastConcurrentAt"] = now_sec
                        st["lastConcurrentIps"] = sorted(ip_map.keys())
                        if now_sec - last_conc_event_by_user.get(uname, 0) >= CONCURRENT_EVENT_COOLDOWN_SEC:
                            last_conc_event_by_user[uname] = now_sec
                            ev_list = ledger.setdefault("concurrentEvents", [])
                            ev_list.append({
                                "ts": now_sec,
                                "user": uname,
                                "ips": sorted(ip_map.keys()),
                                "subnets": all_subnets,
                            })
                            if len(ev_list) > MAX_CONCURRENT_EVENTS:
                                ledger["concurrentEvents"] = ev_list[-MAX_CONCURRENT_EVENTS:]
                    elif total_sub > 0:
                        st["peakConcurrentSubnets24h"] = max(int(st.get("peakConcurrentSubnets24h", 0) or 0), 1)
                    dirty = True

                prev = next_prev
                seed_only = False
            except Exception:
                pass

        if now_ts - last_metric >= METRICS_INTERVAL_SEC:
            policy = load_policy()
            append_metric_sample(sys_state, active_conns_count, len(online_users_now), policy)
            last_metric = now_ts

        if now_ts - last_prune >= PRUNE_INTERVAL_SEC:
            policy = load_policy()
            if prune_ledger_ips(ledger, policy["retentionDays"]):
                dirty = True
            prune_metrics_history(policy["retentionDays"], policy["maxBytes"])
            policy["lastPruneAt"] = int(now_ts)
            save_policy(policy)
            last_prune = now_ts

        ticks += 1
        if (dirty and (ticks <= 2 or (now_ts - last_flush) >= FLUSH_SEC)) or (now_ts - last_flush) >= 60:
            save_ledger(ledger)
            last_flush = now_ts
            dirty = False

        for _ in range(POLL_SEC):
            if not RUNNING:
                break
            time.sleep(1)

    save_ledger(ledger)


if __name__ == "__main__":
    main()
'''


def handle_clash_info(_params):
    with open(CONFIG_PATH, "r", encoding="utf-8") as f:
        sc = json.load(f)
    ca = sc.get("experimental", {}).get("clash_api", {})
    return {
        "controller": ca.get("external_controller", ""),
        "secret": ca.get("secret", ""),
    }


def _put_control(path, body):
    fd, tmp = tempfile.mkstemp(dir=os.path.dirname(path))
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(body, f)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, path)
    except Exception:
        with contextlib.suppress(FileNotFoundError):
            os.unlink(tmp)
        raise


@contextlib.contextmanager
def directory_guard(path, timeout=0):
    """Atomic mkdir also coordinates with the BusyBox writer (no flock required)."""
    pid_file = os.path.join(path, "pid")
    deadline = time.monotonic() + timeout
    while True:
        try:
            os.mkdir(path, 0o700)
            break
        except FileExistsError:
            if time.monotonic() >= deadline:
                raise BlockingIOError("history operation in progress")
            time.sleep(0.025)
    try:
        with open(pid_file, "x", encoding="ascii") as owner:
            owner.write(str(os.getpid()) + "\n")
        yield
    finally:
        try:
            os.unlink(pid_file)
        finally:
            os.rmdir(path)


def _rotate_v3(action):
    # C7: the writer owns rename/reopen. Never signal old agents without
    # SIGUSR1 support (the default disposition would terminate the daemon).
    root = os.path.join(LEDGER_DIR, "v3")
    if not os.path.isdir(root):
        return True
    if os.path.islink(root):
        raise ValueError("不支持符号链接历史目录")
    names = {"rotate_metrics": ("metrics",), "rotate_probes": ("probe",),
             "rotate_all": ("metrics", "probe"), "reload_policy": ()}[action]
    paths = [os.path.join(root, name + "_history.jsonl") for name in names]
    if any(os.path.islink(path) for path in paths):
        raise ValueError("不支持符号链接历史文件")
    control = os.path.join(root, "control.json")
    ack = os.path.join(root, "ack.json")
    req = uuid.uuid4().hex
    deadline = time.monotonic() + CONTROL_TIMEOUT_SEC
    _put_control(control, {"reqId": req, "action": action, "expiresAt": time.time() + CONTROL_TIMEOUT_SEC})
    try:
        manifest = _read_json_object(os.path.join(root, "manifest.json"))
        if manifest.get("controlVersion") == 1 or action == "reload_policy":
            signal_name = "USR1" if manifest.get("controlVersion") == 1 else "HUP"
            run_cmd(["systemctl", "kill", "--kill-who=main", "-s", signal_name, "nodedeck-telemetry"],
                    timeout=CONTROL_TIMEOUT_SEC)
        while True:
            reply = _read_json_object(ack)
            if reply.get("reqId") == req and reply.get("applied") is True:
                for path in paths:
                    with contextlib.suppress(FileNotFoundError):
                        os.unlink(path + ".bak")
                return True
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                break
            time.sleep(min(0.025, remaining))
    finally:
        if _read_json_object(control).get("reqId") == req:
            with contextlib.suppress(FileNotFoundError):
                os.unlink(control)
    try:
        with directory_guard(os.path.join(root, ".history.guard")):
            lock_path = os.path.join(root, ".history.lock")
            if os.path.islink(lock_path):
                raise ValueError("不支持符号链接历史锁")
            with open(lock_path, "a+b") as lock:
                if os.name == "posix":
                    import fcntl
                    fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                if _read_json_object(ack).get("reqId") != req:
                    _truncate_history(paths)
    except BlockingIOError:
        pass
    return False


def _truncate_history(paths):
    for path in paths:
        with contextlib.suppress(FileNotFoundError):
            with open(path, "r+b", opener=lambda p, flags: os.open(p, flags | getattr(os, "O_NOFOLLOW", 0))) as f:
                if os.fstat(f.fileno()).st_nlink != 1:
                    raise ValueError("不支持硬链接历史文件")
                f.truncate(0)


def _maintain_history(action, params):
    root = os.path.join(LEDGER_DIR, "v3")
    if not os.path.isdir(root):
        return _maintain_history_locked(action, params)
    if os.path.islink(root):
        raise ValueError("不支持符号链接历史目录")
    with directory_guard(os.path.join(root, "control.lock")):
        return _maintain_history_locked(action, params)


def _maintain_history_locked(action, params):
    policy = _load_storage_policy()
    if action == "set_policy":
        days = int(params.get("retentionDays") or HISTORY_DEFAULT_RETENTION_DAYS)
        if days not in HISTORY_ALLOWED_RETENTION_DAYS:
            raise ValueError(f"保留天数仅支持 {list(HISTORY_ALLOWED_RETENTION_DAYS)}")
        policy["retentionDays"] = days
    before = _read_vps_storage_health()
    stop_ledger = before["ledgerActive"] and action != "prune_probes"
    if stop_ledger and run_cmd(["systemctl", "stop", "nodedeck-ledger"], timeout=8)[2]:
        raise RuntimeError("无法暂停 v2 账本守护")
    try:
        os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
        if action in ("prune_metrics", "purge_history", "set_policy"):
            keep = None if action == "set_policy" else 0
            _prune_vps_metrics_file(policy["retentionDays"], policy["maxBytes"], keep_hours=keep)
        if action in ("clear_ip_history", "purge_history"):
            _put_control(os.path.join(LEDGER_DIR, "ip_cutoff.json"), {"through": int(time.time())})
        if action != "prune_probes":
            policy["lastPruneAt"] = int(time.time())
            _save_storage_policy(policy)
        control = {"prune_metrics": "rotate_metrics", "prune_probes": "rotate_probes",
                   "purge_history": "rotate_all", "set_policy": "reload_policy"}.get(action)
        applied = _rotate_v3(control) if control else True
    finally:
        STATE["storage_cache"] = None
        if stop_ledger and run_cmd(["systemctl", "start", "nodedeck-ledger"], timeout=8)[2]:
            raise RuntimeError("无法恢复 v2 账本守护")
    health = _read_vps_storage_health()
    health["daemonAck"] = applied
    released = sum(before[key] - health[key] for key in ("metricsBytes", "v3ProbeBytes"))
    return {"ok": True, "applied": applied, "bytesFreed": max(0, released),
            "reason": None if applied else "daemon_no_ack",
            "message": "已完成存储维护" if applied else "已下发待确认",
            "storageHealth": health}


def handle_ledger_manage(params):
    action = params.get("action", "")
    if action == "install":
        with open(CONFIG_PATH, "r", encoding="utf-8") as f:
            sc = json.load(f)
        if not sc.get("experimental", {}).get("clash_api", {}).get("external_controller"):
            raise RuntimeError("请先开启当前 VPS 的 127.0.0.1 本地统计接口")
        os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
        with open(LEDGER_BIN_PATH, "w", encoding="utf-8") as f:
            f.write(VPS_LEDGER_SCRIPT)
        os.chmod(LEDGER_BIN_PATH, 0o700)
        unit = (
            "[Unit]\n"
            "Description=NodeDeck Per-Member Persistent Traffic Ledger\n"
            "After=network.target sing-box.service\n\n"
            "[Service]\n"
            "Type=simple\n"
            f"ExecStart=/usr/bin/python3 -u {LEDGER_BIN_PATH}\n"
            "Restart=always\n"
            "RestartSec=5\n"
            "Nice=10\n"
            "MemoryMax=48M\n\n"
            "[Install]\n"
            "WantedBy=multi-user.target\n"
        )
        with open(LEDGER_SERVICE_PATH, "w", encoding="utf-8") as f:
            f.write(unit)
        os.chmod(LEDGER_SERVICE_PATH, 0o644)
        run_cmd(["systemctl", "daemon-reload"], timeout=8)
        out, err, rc = run_cmd(["systemctl", "enable", "--now", "nodedeck-ledger"], timeout=10)
        if rc != 0:
            raise RuntimeError(f"启动 nodedeck-ledger 失败: {err or out}")
        run_cmd(["systemctl", "restart", "nodedeck-ledger"], timeout=8)
        return {
            "ok": True,
            "message": "已安装/升级 v2 持久化监控与防共用守护（1 分钟时序 + 24h 来源 IP 并发追踪，默认 7 天自动清理，上限 2 MB）",
            "storageHealth": _read_vps_storage_health(),
        }

    if action == "disable":
        run_cmd(["systemctl", "disable", "--now", "nodedeck-ledger"], timeout=10)
        return {
            "ok": True,
            "message": "已停用当前 VPS 持久化守护（历史统计与曲线文件已保留）",
            "storageHealth": _read_vps_storage_health(),
        }

    if action in ("prune_metrics", "prune_probes", "clear_ip_history", "purge_history", "set_policy"):
        with _MAINTENANCE_LOCK:
            return _maintain_history(action, params)

    if action == "restart":
        _, stderr, rc = run_cmd(["systemctl", "restart", "nodedeck-ledger"], timeout=10)
        if rc != 0:
            raise RuntimeError(f"重启持久化采集守护失败: {stderr.strip() or rc}")
        return {
            "ok": True,
            "message": "已重启 VPS 持久化采集守护并恢复心跳监测",
            "storageHealth": _read_vps_storage_health(),
        }

    if action in ("reset_member_month", "reset_user"):
        uname = str(params.get("username") or "").strip()
        if not uname or uname == "__ALL__":
            raise ValueError("成员流量清零必须指定单个有效成员名（禁止通配整机）")
        month_only = action == "reset_member_month"
        scope = "all" if (not month_only and params.get("scope") == "all") else "month"
        act_out, _, act_rc = run_cmd(["systemctl", "is-active", "nodedeck-ledger"], timeout=3)
        was_active = act_rc == 0 and act_out.strip() == "active"
        if was_active:
            run_cmd(["systemctl", "stop", "nodedeck-ledger"], timeout=8)
        try:
            now = datetime.datetime.now()
            if os.path.exists(LEDGER_JSON_PATH):
                with open(LEDGER_JSON_PATH, "r", encoding="utf-8") as f:
                    data = json.load(f)
                if not isinstance(data, dict) or not isinstance(data.get("users"), dict):
                    raise RuntimeError("账本 JSON 结构异常，已拒绝覆盖写入")
            else:
                data = {
                    "version": LEDGER_SCHEMA_VERSION,
                    "day": now.strftime("%Y-%m-%d"),
                    "month": now.strftime("%Y-%m"),
                    "users": {},
                    "concurrentEvents": [],
                }
            data["updatedAt"] = int(time.time())
            if uname in data["users"] and isinstance(data["users"][uname], dict):
                st = data["users"][uname]
                st["monthUp"] = 0
                st["monthDown"] = 0
                if not month_only:
                    st["todayUp"] = 0
                    st["todayDown"] = 0
                    if scope == "all":
                        st["totalUp"] = 0
                        st["totalDown"] = 0
            os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
            tmp = LEDGER_JSON_PATH + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                json.dump(data, f, ensure_ascii=False, separators=(",", ":"))
                f.write("\n")
            os.chmod(tmp, 0o600)
            os.replace(tmp, LEDGER_JSON_PATH)
        finally:
            if was_active:
                run_cmd(["systemctl", "start", "nodedeck-ledger"], timeout=8)
        desc = "本月（今日与历史轨迹已保留）" if month_only else ("全部历史" if scope == "all" else "今日与本月")
        return {
            "ok": True,
            "message": f"已清零成员「{uname}」的{desc}流量计数",
            "storageHealth": _read_vps_storage_health(),
        }

    raise ValueError(f"不支持的账本操作: {action}")


def handle_probe_tcp_hop(params):
    """对已由桌面端校验的受管目标做有限 TCP 连接，不发送应用层内容。"""
    host = params.get("host")
    port = params.get("port")
    count = params.get("count", 3)
    if not isinstance(host, str) or not host or len(host) > 253:
        raise ValueError("目标主机地址无效")
    try:
        ipaddress.ip_address(host)
    except ValueError:
        labels = host.split(".")
        if (re.fullmatch(r"[0-9.]+", host)
                or not all(re.fullmatch(r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?", label)
                           for label in labels)):
            raise ValueError("目标必须是合法 IP 或主机名")
    if isinstance(port, bool) or not isinstance(port, int) or not 1 <= port <= 65535:
        raise ValueError("目标端口必须在 1–65535 之间")
    if isinstance(count, bool) or not isinstance(count, int) or not 1 <= count <= HOP_MAX_SAMPLE_COUNT:
        raise ValueError("TCP 诊断次数必须在 1–5 之间")
    samples, errors = [], []
    for _ in range(count):
        started = time.monotonic()
        try:
            with socket.create_connection((host, port), timeout=HOP_CONNECT_TIMEOUT_SEC):
                samples.append(round((time.monotonic() - started) * 1000, 2))
        except OSError as exc:
            samples.append(None)
            errors.append(str(exc))
    successful = [sample for sample in samples if sample is not None]
    return {
        "ok": bool(successful),
        "host": host,
        "port": port,
        "samplesMs": samples,
        "avgMs": round(sum(successful) / len(successful), 2) if successful else None,
        "lossPct": round((count - len(successful)) * 100 / count, 2),
        "error": "；".join(dict.fromkeys(errors)),
    }


def _v3_is_globally_routable(raw_ip):
    try:
        ip = ipaddress.ip_address(raw_ip)
    except ValueError:
        return False
    if isinstance(ip, ipaddress.IPv6Address):
        if ip.ipv4_mapped is not None:
            return False
        if ip.is_unspecified or ip.is_loopback or ip.is_multicast or ip.is_link_local or ip.is_private:
            return False
        return ip in ipaddress.ip_network("2000::/3") and not any(
            ip in ipaddress.ip_network(b) for b in ("2001:0::/32", "2001:2::/48", "2001:db8::/32", "2002::/16")
        )
    o = ip.packed
    return not (
        o[0] in (0, 10, 127)
        or (o[0] == 100 and (o[1] & 0xC0) == 64)
        or (o[0] == 169 and o[1] == 254)
        or (o[0] == 172 and 16 <= o[1] <= 31)
        or (o[0] == 192 and o[1] == 0 and o[2] in (0, 2))
        or (o[0] == 192 and o[1] == 88 and o[2] == 99)
        or (o[0] == 192 and o[1] == 168)
        or (o[0] == 198 and o[1] in (18, 19))
        or (o[0] == 198 and o[1] == 51 and o[2] == 100)
        or (o[0] == 203 and o[1] == 0 and o[2] == 113)
        or o[0] >= 224
    )


def handle_telemetry_caps(_params):
    import hashlib

    v3_bin = "/usr/local/bin/nodedeck-telemetry.py"
    v3_manifest = os.path.join(LEDGER_DIR, "v3", "manifest.json")
    v3_installed = os.path.isfile(v3_bin)
    v3_sha_tag = None
    v3_has_cycle = False
    if v3_installed:
        try:
            with open(v3_bin, "rb") as bf:
                raw_daemon = bf.read()
                v3_sha_tag = "v3sha:" + hashlib.sha256(raw_daemon).hexdigest()[:16]
                v3_has_cycle = b"CYCLE_TRAFFIC_PATH" in raw_daemon
        except OSError:
            v3_sha_tag = None
    act_out, _, act_rc = run_cmd(["systemctl", "is-active", "nodedeck-telemetry"], timeout=3)
    v3_active = act_rc == 0 and act_out.strip() == "active"
    manifest = {}
    if os.path.isfile(v3_manifest):
        try:
            with open(v3_manifest, "r", encoding="utf-8") as f:
                manifest = json.load(f) or {}
        except Exception:
            manifest = {}
    ledger_schema = _installed_ledger_schema_version()
    methods = ["tcping"]
    if shutil.which("ping"):
        methods.append("icmp")
    sup = "systemd" if (os.path.isdir("/run/systemd/system") and shutil.which("systemctl")) else "none"
    sh_info = _read_vps_storage_health()
    feats = (
        ["telemetry30s", "triProbe", "kernelSnmp", "pagedHistory", "quota4MiB"]
        if (v3_installed and v3_active)
        else (["ledgerV2", "pagedHistory"] if ledger_schema >= 2 else ["pagedHistory"])
    )
    if v3_installed and v3_active and v3_has_cycle:
        feats.append("cycleTraffic")
    if v3_sha_tag:
        feats.append(v3_sha_tag)
    return {
        "schema": 3 if (v3_installed and v3_active) else ledger_schema,
        "v3Installed": v3_installed,
        "v3Active": v3_active,
        "ledgerFormat": ledger_schema if ledger_schema > 0 else None,
        "installationId": manifest.get("installationId"),
        "transport": "pythonRpc",
        "supervisor": sup,
        "methods": methods,
        "physicalInterfaces": sorted(physical_interfaces()),
        "features": feats,
        "lastHeartbeatAtMs": int(manifest.get("heartbeatAt", 0) or 0) * 1000 if manifest else int(sh_info.get("updatedAt", 0) or 0) * 1000,
        "appliedRevision": manifest.get("appliedRevision"),
        "effectiveIntervalMs": manifest.get("effectiveIntervalMs", {"ct": None, "cu": None, "cm": None}),
        "nextDueAtMs": manifest.get("nextDueAtMs", {"ct": None, "cu": None, "cm": None}),
        "budgetUsedBytes": int(manifest.get("budgetUsedBytes", 0) or 0),
        "storageHealth": sh_info,
    }


def _history_tail_start(stream, from_sec):
    """Seek backwards to the window boundary, never decoding older history."""
    position = stream.seek(0, os.SEEK_END)
    carry = b""
    while position:
        start = max(0, position - HISTORY_READ_BLOCK_BYTES)
        stream.seek(start)
        data = stream.read(position - start) + carry
        lines = data.splitlines(keepends=True)
        carry = lines.pop(0) if start else b""
        offset = start + (len(carry) if start else 0)
        boundaries = []
        for raw in lines:
            boundaries.append((offset, raw))
            offset += len(raw)
        for offset, raw in reversed(boundaries):
            try:
                if int(json.loads(raw).get("t", 0)) < from_sec:
                    return offset + len(raw)
            except (ValueError, TypeError, AttributeError):
                continue
        position = start
    return 0


def handle_telemetry_page(params):
    """Read chronological pages with incremental byte cursors and optional gzip."""
    stream = str(params.get("stream") or "metrics")
    if stream not in ("metrics", "probe"):
        raise ValueError("不支持的时序流类型")
    from_sec = int(params.get("fromSec") or 0)
    to_sec = int(params.get("toSec") or int(time.time()) + 60)
    if params.get("lookbackSec") is not None:
        now = int(time.time())
        from_sec, to_sec = now - max(0, int(params["lookbackSec"])), now + 5
    from_sec = max(from_sec, int(params.get("sinceSec") or 0))
    cursor_offset = max(0, int(params.get("cursor") or 0))
    byte_cursor = params.get("byteCursor")
    compressed = params.get("gzip") is True
    max_rows = max(1, min(HISTORY_PAGE_MAX_ROWS if compressed else 512,
                          int(params.get("maxRows") or (HISTORY_PAGE_MAX_ROWS if compressed else 512))))
    max_bytes = max(4096, min(HISTORY_PAGE_MAX_BYTES if compressed else 131072,
                             int(params.get("maxBytes") or (HISTORY_PAGE_MAX_BYTES if compressed else 131072))))
    v3_path = os.path.join(LEDGER_DIR, "v3", stream + "_history.jsonl")
    if os.path.isfile(v3_path):
        src_path, fmt = v3_path, "v3"
    elif stream == "metrics" and os.path.isfile(METRICS_HISTORY_PATH):
        src_path, fmt = METRICS_HISTORY_PATH, "v2"
    else:
        src_path, fmt = None, "none"
    rows, offsets = [], []
    used_bytes, file_size = 2, 0
    next_cursor = next_byte_cursor = None
    complete = True
    if src_path:
        try:
            with open(src_path, "rb") as f:
                file_size = f.seek(0, os.SEEK_END)
                if byte_cursor is not None:
                    start = max(0, int(byte_cursor))
                    start = start if start <= file_size else 0
                elif cursor_offset:
                    start = 0
                elif from_sec:
                    start = _history_tail_start(f, from_sec)
                else:
                    start = 0
                f.seek(start)
                line_idx = 0
                while True:
                    offset = f.tell()
                    raw = f.readline()
                    if not raw:
                        break
                    line_idx += 1
                    if cursor_offset and byte_cursor is None and line_idx <= cursor_offset:
                        continue
                    try:
                        rec = json.loads(raw)
                        ts = int(rec.get("t", 0) or 0)
                    except (ValueError, TypeError, AttributeError):
                        continue
                    if ts < from_sec or ts > to_sec:
                        continue
                    if fmt == "v2":
                        rec["_fmt"] = "v2"
                    size = len(json.dumps(rec, separators=(",", ":"), ensure_ascii=False).encode("utf-8")) + 1
                    if size + 2 > max_bytes or (compressed and size > HISTORY_GZIP_MAX_BYTES - 100):
                        # A corrupt oversized row must not trap every continuation at the same offset.
                        continue
                    if len(rows) >= max_rows or used_bytes + size > max_bytes:
                        next_byte_cursor, complete = str(offset), False
                        next_cursor = str(line_idx - 1)
                        break
                    offsets.append(offset)
                    rows.append(rec)
                    used_bytes += size
                if not complete and not compressed and byte_cursor is None and start:
                    # Preserve absolute legacy line cursors without decoding old JSON.
                    f.seek(0)
                    prefix_lines, remaining = 0, start
                    while remaining:
                        block = f.read(min(HISTORY_READ_BLOCK_BYTES, remaining))
                        prefix_lines += block.count(b"\n")
                        remaining -= len(block)
                    next_cursor = str(prefix_lines + int(next_cursor))
        except OSError:
            pass
    result = {"schema": 3 if fmt == "v3" else 2, "format": fmt,
              "serverNowMs": int(time.time() * 1000), "rows": rows,
              "nextCursor": next_cursor, "nextByteCursor": next_byte_cursor,
              "fileSize": file_size, "complete": complete}
    if compressed:
        def packed(count):
            return gzip.compress(json.dumps(rows[:count], ensure_ascii=False, separators=(",", ":")).encode("utf-8"), mtime=0)
        blob = packed(len(rows))
        if len(blob) > HISTORY_GZIP_MAX_BYTES:
            low, high = 0, len(rows)
            while low < high:
                middle = (low + high + 1) // 2
                if len(packed(middle)) <= HISTORY_GZIP_MAX_BYTES:
                    low = middle
                else:
                    high = middle - 1
            result["nextByteCursor"] = str(offsets[low])
            result["nextCursor"] = None
            result["complete"] = False
            blob = packed(low)
        result["rows"] = []
        result["nextCursor"] = None
        result["rowsGzipB64"] = base64.b64encode(blob).decode("ascii")
    if cursor_offset == 0 and byte_cursor is None:
        result["storageHealth"] = _telemetry_page_storage_health()
    return result


def _trace_destination(host, *, prefer_ipv4=False):
    if not isinstance(host, str) or len(host) > 253 or not re.fullmatch(r"[A-Za-z0-9:.\-]+", host):
        raise ValueError("路由目标无效")
    try:
        address = ipaddress.ip_address(host)
        addresses = [str(address)]
    except ValueError:
        if not re.fullmatch(DOMAIN_PATTERN, host):
            raise ValueError("路由目标主机名无效")
        records = socket.getaddrinfo(host, None, proto=socket.IPPROTO_TCP)
        if prefer_ipv4:
            records = sorted(records, key=lambda info: info[0] != socket.AF_INET)
        addresses = list(dict.fromkeys(info[4][0] for info in records))
    if not addresses or any(not _v3_is_globally_routable(address) for address in addresses):
        raise ValueError("路由目标解析为非公网地址，已拒绝")
    return addresses[0]


def _parse_route_output(output, mtr=False):
    hops = []
    for line in output.splitlines():
        fields = line.split()
        if not fields:
            continue
        match = re.fullmatch(r"(\d+)(?:\.\|--)?", fields[0])
        if not match or not 1 <= int(match[1]) <= ROUTE_MAX_HOPS:
            continue
        address = None
        for field in fields[1:]:
            try:
                address = str(ipaddress.ip_address(field))
                break
            except ValueError:
                continue
        samples = []
        if mtr and len(fields) >= 6:
            try:
                samples = [float(fields[5])]
            except ValueError:
                pass
        else:
            for index, field in enumerate(fields[:-1]):
                if fields[index + 1] == "ms":
                    try:
                        samples.append(float(field))
                    except ValueError:
                        pass
        samples = sorted(value for value in samples if 0 <= value < float("inf"))
        hops.append({"hop": int(match[1]), "ip": address,
                     "rttMs": samples[len(samples) // 2] if samples and address else None})
    return hops


def handle_route_trace(params):
    interface = params.get("egressInterface") or get_iface()
    if not interface or probe_interface_error(interface):
        return {"hops": [], "egressInterface": interface, "note": "回程出口网卡无效、无权限或不存在"}
    target = _trace_destination(params.get("host"))
    has_mtr = bool(shutil.which("mtr"))
    has_tr = bool(shutil.which("traceroute"))
    if not has_mtr and not has_tr:
        return {"hops": [], "egressInterface": interface, "note": "未安装 mtr 或 traceroute，可在远端自行安装后重试"}
    tcping = params.get("proto") == "tcping"
    port = None
    if tcping:
        port = params.get("port") or STANDARD_TLS_PORT
        if not isinstance(port, int) or isinstance(port, bool) or not 1 <= port <= 65535:
            raise ValueError("路由目标端口无效")

    def _tr_cmd(icmp=False):
        cmd = ["traceroute"]
        if icmp:
            cmd.append("-I")
        elif tcping:
            cmd.extend(["-T", "-p", str(port)])
        cmd.extend(["-n", "-q", "2", "-w", "1", "-m", str(ROUTE_MAX_HOPS), "-i", interface, target])
        return cmd

    attempts = []
    if has_mtr:
        mtr_cmd = ["mtr", "-n", "-c", "2", "-r", "-m", str(ROUTE_MAX_HOPS), "-I", interface, target]
        if tcping:
            mtr_cmd[1:1] = ["--tcp", "-P", str(port)]
        attempts.append((mtr_cmd, True))
    if has_tr:
        attempts.append((_tr_cmd(icmp=False), False))
        attempts.append((_tr_cmd(icmp=True), False))

    deadline = time.monotonic() + ROUTE_TIMEOUT_SEC
    hops, code = [], 1
    for idx, (command, is_mtr) in enumerate(attempts):
        remaining = deadline - time.monotonic()
        if remaining < 4:
            break
        has_more = idx + 1 < len(attempts)
        step_timeout = min(24, remaining) if has_more else remaining
        output, _, code = run_cmd(command, timeout=max(4, int(step_timeout)))
        hops = _parse_route_output(output, is_mtr)
        if any(hop["ip"] for hop in hops):
            break
    return {"hops": hops, "egressInterface": interface, "note": None if code == 0 and any(hop["ip"] for hop in hops) else "路由追踪超时、被过滤或权限不足，已保留可用跳点"}


def _project_mesh_bindings_python(cfg):
    """Pure Python fallback when jq is absent; emits ONLY interface names and detour booleans."""
    all_out = [o for o in (cfg.get("outbounds") or []) if isinstance(o, dict)]
    by_tag = {o.get("tag"): o for o in all_out if isinstance(o.get("tag"), str) and o.get("tag")}

    def resolve_binding(obj, seen):
        detour = obj.get("detour")
        if isinstance(detour, str) and detour:
            if detour in seen:
                return {"interface": None, "detour": True}
            nxt = by_tag.get(detour)
            if nxt is not None:
                inner = resolve_binding(nxt, seen | {detour})
                return {"interface": inner["interface"], "detour": True}
            return {"interface": None, "detour": True}
        iface = obj.get("bind_interface")
        return {"interface": iface if isinstance(iface, str) else None, "detour": False}

    def collect_business(obj, seen):
        otype = obj.get("type")
        if otype in ("selector", "urltest"):
            rows = []
            for tag in (obj.get("outbounds") or []):
                if not isinstance(tag, str):
                    continue
                if tag in seen:
                    rows.append({"interface": None, "detour": True})
                elif tag in by_tag:
                    rows.extend(collect_business(by_tag[tag], seen | {tag}))
            return rows
        if otype not in ("block", "dns"):
            return [resolve_binding(obj, set())]
        return []

    route = cfg.get("route") if isinstance(cfg.get("route"), dict) else {}
    final_tag = route.get("final") if isinstance(route.get("final"), str) else ""
    routed = set()

    def scan_routed(node):
        if isinstance(node, dict):
            ob = node.get("outbound")
            if isinstance(ob, str):
                routed.add(ob)
            for v in node.values():
                scan_routed(v)
        elif isinstance(node, list):
            for v in node:
                scan_routed(v)

    scan_routed(route.get("rules") or [])
    outbound_rows = []
    for idx, ob in enumerate(all_out):
        tag = ob.get("tag")
        if (not final_tag and idx == 0) or (final_tag and tag == final_tag) or (tag in routed):
            outbound_rows.extend(collect_business(ob, set()))

    dns_cfg = cfg.get("dns") if isinstance(cfg.get("dns"), dict) else {}
    dns_rows = [resolve_binding(s, set()) for s in (dns_cfg.get("servers") or []) if isinstance(s, dict)]

    reality_rows = []
    for item in [x for x in (cfg.get("inbounds") or []) if isinstance(x, dict)] + all_out:
        tls = item.get("tls") if isinstance(item.get("tls"), dict) else {}
        rel = tls.get("reality") if isinstance(tls.get("reality"), dict) else {}
        hs = rel.get("handshake")
        if isinstance(hs, dict):
            iface = hs.get("bind_interface")
            reality_rows.append({"interface": iface if isinstance(iface, str) else None, "detour": False})

    return {"outbound": outbound_rows, "dns": dns_rows, "reality": reality_rows}


def _read_mesh_bindings():
    if not os.path.isfile(CONFIG_PATH):
        return None
    source = None
    if shutil.which("jq"):
        # jq emits only interface names and a boolean. Tags, UUIDs and key material
        # never enter the Python process or the SSH response.
        projection = r"""
    def binding($all; $seen):
      if (.detour? // "") != "" then
        .detour as $tag |
        if ($seen | index($tag)) != null then {interface:null,detour:true}
        else [$all[] | select(.tag? == $tag)] as $next |
          if ($next|length) == 1 then ($next[0] | binding($all; $seen + [$tag]) | .detour = true)
          else {interface:null,detour:true} end end
      else {interface:(.bind_interface? // null),detour:false} end;
    def business($all; $seen):
      if .type == "selector" or .type == "urltest" then
        (.outbounds // [])[] as $tag |
        if ($seen | index($tag)) != null then {interface:null,detour:true}
        else $all[] | select(.tag? == $tag) | business($all; $seen + [$tag]) end
      elif .type != "block" and .type != "dns" then binding($all; [])
      else empty end;
    (.outbounds // []) as $all |
    (.route.final? // "") as $final |
    [(.route.rules // []) | .. | objects | .outbound? | strings] as $routed |
    {outbound: [($all | to_entries[]) | .key as $idx | .value |
       .tag as $tag |
       select(($final == "" and $idx == 0) or ($final != "" and $tag == $final) or
              ($routed | index($tag)) != null) | business($all; [])],
     dns: [(.dns.servers // [])[] | binding($all; [])],
     reality: [((.inbounds // []) + $all)[] | .tls.reality.handshake? | select(type == "object") | {interface:(.bind_interface? // null),detour:false}]}
    """
        output, _, code = run_cmd(["jq", "-c", projection, CONFIG_PATH], timeout=3)
        if code == 0:
            try:
                source = json.loads(output)
            except (ValueError, TypeError):
                source = None
    if source is None:
        try:
            with open(CONFIG_PATH, "r", encoding="utf-8") as f:
                raw_cfg = json.load(f)
            if isinstance(raw_cfg, dict):
                source = _project_mesh_bindings_python(raw_cfg)
        except (OSError, ValueError, TypeError):
            return None
    try:
        clean = {}
        for group in ("outbound", "dns", "reality"):
            clean[group] = []
            for row in source[group]:
                interface = row.get("interface")
                if not isinstance(interface, str) or not PROBE_INTERFACE_PATTERN.fullmatch(interface):
                    interface = None
                clean[group].append({"interface": interface, "detour": row.get("detour") is True})
        return clean
    except (ValueError, TypeError, KeyError, AttributeError):
        return None


def _infer_full_tunnel_wg_gateway(iface_name):
    """For full-tunnel WG clients (0.0.0.0/0, local 10.x.y.z/32), infer private .1 gateway."""
    if not shutil.which("ip"):
        return None
    out, _, code = run_cmd(["ip", "-4", "-o", "addr", "show", "dev", iface_name], timeout=3)
    if code != 0:
        return None
    m = re.search(r"\binet\s+(\d+\.\d+\.\d+\.\d+)/(\d+)", out)
    if not m:
        return None
    try:
        addr = ipaddress.IPv4Address(m.group(1))
    except ValueError:
        return None
    if not any(addr in private for private in WG_PRIVATE_CIDRS):
        return None
    octets = addr.packed
    if octets[3] <= 1:
        return None
    return f"{octets[0]}.{octets[1]}.{octets[2]}.1"


def _private_wg_host(interfaces):
    for interface in interfaces:
        for peer in interface["peers"]:
            for cidr in peer["allowedIps"]:
                try:
                    network = ipaddress.ip_network(cidr, strict=False)
                except ValueError:
                    continue
                if network.version == 4 and network.num_addresses == 1 and any(network.network_address in private for private in WG_PRIVATE_CIDRS):
                    return interface["name"], str(network.network_address)
    for interface in interfaces:
        for peer in interface["peers"]:
            if "0.0.0.0/0" in peer.get("allowedIps", []):
                gw = _infer_full_tunnel_wg_gateway(interface["name"])
                if gw:
                    return interface["name"], gw
    return None


def _has_tcp_mss(rules, name, direction, mtu):
    for line in rules.splitlines():
        fields = line.split()
        if fields[:2] != ["-A", "FORWARD"] or "!" in fields:
            continue
        pairs = set(zip(fields, fields[1:]))
        if ("-j", "TCPMSS") not in pairs or (direction, name) not in pairs:
            continue
        if "--clamp-mss-to-pmtu" in fields:
            return True
        values = [value for flag, value in pairs if flag == "--set-mss" and value.isdigit()]
        if values and mtu is None:
            return None
        if any(0 < int(value) <= mtu - 40 for value in values):
            return True
    return False


def _effective_wg_mtu(name, link_mtu, peers):
    """Honor per-peer route MTU clamping when all active /32 peers clamp to 1320."""
    if not shutil.which("ip") or link_mtu == 1320:
        return link_mtu
    peer_hosts = set()
    for peer in peers:
        for cidr in peer.get("allowedIps", []):
            if cidr.endswith("/32"):
                peer_hosts.add(cidr[:-3])
    if not peer_hosts:
        return link_mtu
    out, _, code = run_cmd(["ip", "-j", "route", "show", "dev", name], timeout=3)
    if code != 0:
        return link_mtu
    try:
        routes = json.loads(out)
        clamped = {}
        for r in routes:
            dst = r.get("dst", "")
            metrics = r.get("metrics") or []
            mtu_val = next((m.get("mtu") for m in metrics if isinstance(m, dict) and "mtu" in m), None)
            if dst in peer_hosts and isinstance(mtu_val, int):
                clamped[dst] = mtu_val
        if len(clamped) == len(peer_hosts) and len(set(clamped.values())) == 1:
            return next(iter(clamped.values()))
    except (ValueError, TypeError, KeyError):
        pass
    return link_mtu


def handle_wg_inspect(params):
    tunnel = get_wg_tunnel_info()
    interfaces = tunnel["interfaces"] if tunnel else []
    route, _, route_code = run_cmd(["ip", "-j", "route", "show", "default"], timeout=3)
    try:
        routes = json.loads(route) if route_code == 0 else []
        default_interface = next((row["dev"] for row in routes if PROBE_INTERFACE_PATTERN.fullmatch(row.get("dev", ""))), None)
    except (ValueError, TypeError, KeyError):
        default_interface = None
    probing, _, code = run_cmd(["sysctl", "-n", "net.ipv4.tcp_mtu_probing"], timeout=3)
    mtu_probing = int(probing) if code == 0 and probing in ("0", "1", "2") else None
    fwd_raw, _, fwd_code = run_cmd(["sysctl", "-n", "net.ipv4.ip_forward"], timeout=3)
    ip_forward = (fwd_raw.strip() == "1") if fwd_code == 0 else None
    mss, _, mss_code = run_cmd(["iptables", "-t", "mangle", "-S"], timeout=3) if shutil.which("iptables") else ("", "", 1)
    for interface in interfaces:
        name = interface["name"]
        link, _, lcode = run_cmd(["ip", "-j", "link", "show", "dev", name], timeout=3)
        try:
            link_mtu = int(json.loads(link)[0]["mtu"]) if lcode == 0 else None
        except (ValueError, TypeError, KeyError, IndexError):
            link_mtu = None
        eff_mtu = _effective_wg_mtu(name, link_mtu, interface.get("peers", []))
        interface["mtu"] = eff_mtu
        has_full_tunnel_peer = any("0.0.0.0/0" in p.get("allowedIps", []) for p in interface.get("peers", []))
        if mss_code:
            mss_in = mss_out = None
        else:
            mss_out = _has_tcp_mss(mss, name, "-o", eff_mtu)
            mss_in = _has_tcp_mss(mss, name, "-i", eff_mtu)
            if mss_in is False and default_interface:
                # Standard NAT gateway clamps outbound LAN/WG -> WAN via -o <default_interface>.
                mss_in = _has_tcp_mss(mss, default_interface, "-o", eff_mtu)
            # Non-forwarding full-tunnel endpoints originate sockets directly on mtu 1320 + PMTU probing.
            if (mss_in is False or mss_out is False) and ip_forward is False and has_full_tunnel_peer and eff_mtu == 1320 and (mtu_probing or 0) >= 1:
                mss_in = True
                mss_out = True
        interface["mssIn"] = mss_in
        interface["mssOut"] = mss_out
    singbox_present = os.path.isfile(CONFIG_PATH)
    bindings = _read_mesh_bindings() if singbox_present else None
    note = None
    if not interfaces:
        note = "WireGuard 接口不可用，部分检查证据缺失"
    elif singbox_present and bindings is None:
        note = "引擎配置读取失败，部分检查证据缺失"
    result = {"interfaces": interfaces, "defaultInterface": default_interface, "mtuProbing": mtu_probing,
              "singboxPresent": singbox_present, "bindings": bindings, "dfResult": None, "note": note}
    if params.get("testDf") is True:
        target = _private_wg_host(interfaces)
        result["dfResult"] = "unavailable"
        if not target or not shutil.which("ping"):
            result["note"] = "DF 自检需要单主机 IPv4 私网对端与 ping 工具"
        if target and shutil.which("ping"):
            interface, address = target
            command = ["ping", "-n", "-c", "1", "-W", "2", "-I", interface, "-M", "do", "-s", str(WG_DF_PAYLOAD), address]
            _, _, code = run_cmd(command, timeout=3)
            result["dfResult"] = "passed" if code == 0 else "failed"
    return result


def _packet_loss_discover(public_target, include_wireguard):
    address = _trace_destination(public_target, prefer_ipv4=True) if public_target else None
    tunnel = get_wg_tunnel_info() if include_wireguard else None
    wireguard = _private_wg_host(tunnel["interfaces"]) if tunnel else None
    if wireguard and probe_interface_error(wireguard[0]):
        raise ValueError("WireGuard 出口网卡无效或不存在")
    return address, wireguard


def _packet_loss_ping(address, interface, size, count, deadline):
    bucket = {"sizeBytes": size, "sent": 0, "received": 0, "samplesMs": [],
              "mtuBlocked": False, "error": None}
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        bucket["error"] = "大小包测试总预算已用尽，此档未发包"
        return bucket
    command = ["ping", "-n", "-c", str(count), "-i", "0.2", "-W", "1", "-M", "do", "-s", str(size)]
    if interface:
        command.extend(["-I", interface])
    command.append(address)
    timed_out = False
    try:
        process = subprocess.run(command, capture_output=True, text=True, timeout=remaining,
                                 env=dict(os.environ, LC_ALL="C", LANG="C"))
        output = process.stdout + "\n" + process.stderr
        code = process.returncode
    except subprocess.TimeoutExpired as exc:
        def decode(value):
            return value.decode("utf-8", errors="replace") if isinstance(value, bytes) else (value or "")
        output = decode(exc.stdout) + "\n" + decode(exc.stderr)
        code = 1
        timed_out = True
    except OSError:
        bucket["error"] = "ping 工具不可用或无法执行"
        return bucket
    replies = []
    sequences = set()
    for line in output.splitlines():
        sequence = re.search(r"\bicmp_seq[= ](\d+)\b", line)
        if sequence:
            sequences.add(int(sequence[1]))
        rtt = re.search(r"\btime\s*([=<])\s*(\d+(?:\.\d+)?)\s*ms\b", line)
        if rtt and "(DUP!)" not in line:
            replies.append(0.5 if rtt[1] == "<" else float(rtt[2]))
    summary = re.search(r"(\d+)\s+packets transmitted,\s*(\d+)\s+(?:packets\s+)?received", output)
    bucket["mtuBlocked"] = bool(re.search(r"message too long|frag needed|mtu\s*=", output, re.I))
    if summary:
        bucket["sent"] = min(count, int(summary[1]))
        bucket["received"] = min(bucket["sent"], int(summary[2]))
    elif timed_out or replies:
        # Without a summary, retain only the transmissions evidenced in the output.
        bucket["sent"] = min(count, max(sequences, default=len(replies)))
        bucket["received"] = min(bucket["sent"], len(replies))
    bucket["samplesMs"] = replies[:bucket["received"]]
    if timed_out:
        bucket["error"] = "大小包测试达到总时间预算，已保留可确认的部分结果"
    elif bucket["mtuBlocked"]:
        bucket["error"] = None
    elif not summary:
        bucket["error"] = "ping 未返回有效收发统计，请检查工具和出口权限"
    elif code not in (0, 1) or bucket["sent"] != count:
        bucket["error"] = "ping 执行失败，请检查工具和出口权限"
    return bucket


def handle_packet_loss_test(params):
    deadline = time.monotonic() + PACKET_LOSS_TIMEOUT_SEC
    count = params.get("count")
    if type(count) is not int or count not in PACKET_LOSS_COUNT_RANGE:
        raise ValueError("大小包发包数必须为 5 至 20 的整数")
    public_target = params.get("publicTarget")
    if public_target is not None and (not isinstance(public_target, str) or len(public_target) > 253):
        raise ValueError("大小包公网目标无效")
    interface = params.get("egressInterface")
    if probe_interface_error(interface):
        raise ValueError("大小包出口网卡无效或不存在")
    sizes = params.get("publicSizes", list(PACKET_LOSS_PUBLIC_SIZES))
    if (not isinstance(sizes, list) or not 1 <= len(sizes) <= len(PACKET_LOSS_PUBLIC_SIZES)
            or any(type(size) is not int or not PACKET_LOSS_MIN_SIZE <= size <= PACKET_LOSS_MAX_PUBLIC_SIZE for size in sizes)):
        raise ValueError("公网包长必须为 32 至 1472 的整数，最多三档")
    include_wireguard = params.get("includeWireguard", True)
    if type(include_wireguard) is not bool:
        raise ValueError("includeWireguard 必须为布尔值")
    if max(PACKET_LOSS_WG_SIZES) > PACKET_LOSS_MAX_WG_SIZE:
        raise ValueError("WireGuard 包长超出隧道上限")
    discovered = []
    errors = []

    def discover():
        try:
            discovered.append(_packet_loss_discover(public_target, include_wireguard))
        except Exception as exc:
            errors.append(exc)

    # DNS and WG tools can block. No packets are sent by this bounded discovery worker.
    worker = threading.Thread(target=discover, daemon=True)
    worker.start()
    worker.join(min(PACKET_LOSS_DISCOVERY_TIMEOUT_SEC, max(0, deadline - time.monotonic())))
    if worker.is_alive():
        raise ValueError("大小包目标解析或 WireGuard 发现超时")
    if errors:
        if isinstance(errors[0], ValueError):
            raise errors[0]
        raise ValueError("大小包目标解析或 WireGuard 发现失败") from errors[0]
    address, wireguard = discovered[0]

    def measure(target, bound_interface, payloads):
        return {"target": target, "interface": bound_interface or None,
                "buckets": [_packet_loss_ping(target, bound_interface, size, count, deadline)
                            for size in sorted(payloads)]}

    if address and wireguard:
        results = {}
        leg_errors = []

        def run_leg(key, target, bound_interface, payloads):
            try:
                results[key] = measure(target, bound_interface, payloads)
            except Exception as exc:
                leg_errors.append(exc)

        # Public eth0 and WG tunnel legs run concurrently so 20-packet tests fit inside the 25s budget;
        # within each leg payloads still run strictly small -> medium -> large sequentially.
        t_in = threading.Thread(target=run_leg, args=("inbound", address, interface, sizes), daemon=True)
        t_wg = threading.Thread(target=run_leg, args=("wireguard", wireguard[1], wireguard[0], PACKET_LOSS_WG_SIZES), daemon=True)
        t_in.start()
        t_wg.start()
        t_in.join()
        t_wg.join()
        if leg_errors:
            raise leg_errors[0]
        return {"inbound": results.get("inbound"), "wireguard": results.get("wireguard")}

    return {"inbound": measure(address, interface, sizes) if address else None,
            "wireguard": measure(wireguard[1], wireguard[0], PACKET_LOSS_WG_SIZES)
                         if wireguard else None}


def handle_probe_targets_get(_params):
    tpath = os.path.join(LEDGER_DIR, "probe_targets.json")
    if not os.path.isfile(tpath) or os.path.islink(tpath):
        return {"exists": False, "targets": None}
    if os.path.getsize(tpath) > 16384:
        raise ValueError("probe_targets.json 体积超过 16 KiB 限制")
    with open(tpath, "r", encoding="utf-8") as f:
        data = json.load(f)
    return {"exists": True, "targets": data}


def probe_interface_error(interface):
    """Return probe status 5/11 when an explicit interface cannot be used."""
    if interface is None or interface == "":
        return 0
    if not isinstance(interface, str) or not PROBE_INTERFACE_PATTERN.fullmatch(interface):
        return 11
    try:
        socket.if_nametoindex(interface)
    except PermissionError:
        return 5
    except (OSError, AttributeError):
        return 11
    return 0


def handle_targets_apply(params):
    payload = params.get("payload")
    if not isinstance(payload, dict):
        raise ValueError("缺少有效探针目标配置")
    egress_interface = payload.get("egressInterface")
    if probe_interface_error(egress_interface):
        raise ValueError("探针出口网卡无效或不存在")
    if egress_interface or payload.get("dualProtocol") is True:
        # Older daemons silently ignore the binding and probe over the default route.
        import hashlib
        with open("/usr/local/bin/nodedeck-telemetry.py", "rb") as daemon:
            if hashlib.sha256(daemon.read()).hexdigest() != params.get("requiredDaemonSha"):
                raise ValueError("请先更新 v3 探针守护，再应用指定出口网卡或双协议策略")
    encoded = json.dumps(payload, ensure_ascii=False, separators=(",", ":")) + "\n"
    if len(encoded.encode("utf-8")) > 16384:
        raise ValueError("探针目标配置超过 16 KiB 上限")
    if not isinstance(payload.get("dualProtocol", False), bool):
        raise ValueError("双协议开关格式无效")
    primary = payload.get("targets") or {}
    comparison = payload.get("comparisonTargets") or {}
    for targets in (primary, comparison):
        if not isinstance(targets, dict):
            raise ValueError("探针目标映射格式无效")
        for carrier in ("ct", "cu", "cm"):
            target = targets.get(carrier)
            if target is None:
                continue
            if not isinstance(target, dict):
                raise ValueError(f"{carrier} 目标格式无效")
            host = target.get("host")
            if not isinstance(host, str) or not host or len(host) > 253 or not re.fullmatch(r"[A-Za-z0-9:.\-]+", host):
                raise ValueError(f"{carrier} 目标主机无效")
            try:
                ipaddress.ip_address(host)
            except ValueError:
                pass
            else:
                if not _v3_is_globally_routable(host):
                    raise ValueError(f"{carrier} 目标为非公网保留地址，已拒绝")
            proto = target.get("proto")
            port = target.get("port")
            if proto not in ("icmp", "tcping") or (proto == "icmp" and port is not None) or (proto == "tcping" and (type(port) is not int or not 1 <= port <= 65535)):
                raise ValueError(f"{carrier} 目标协议或端口无效")
            timeout = target.get("timeoutMs", 1000)
            if type(timeout) is not int or timeout not in (500, 800, 1000, 2000):
                raise ValueError(f"{carrier} 探针超时范围无效")
    if payload.get("dualProtocol"):
        for carrier in ("ct", "cu", "cm"):
            main = primary.get(carrier)
            second = comparison.get(carrier)
            if (main is None) != (second is None) or (main and main["proto"] == second["proto"]):
                raise ValueError(f"{carrier} 双协议目标必须成对且协议不同")
    os.makedirs(LEDGER_DIR, mode=0o700, exist_ok=True)
    tpath = os.path.join(LEDGER_DIR, "probe_targets.json")
    if os.path.islink(tpath):
        raise RuntimeError("目标文件为符号链接，已拒绝覆盖")
    tmp = tpath + f".tmp.{os.getpid()}"
    with open(tmp, "w", encoding="utf-8") as f:
        f.write(encoded)
        f.flush()
        try:
            os.fsync(f.fileno())
        except OSError:
            pass
    os.chmod(tmp, 0o600)
    os.replace(tmp, tpath)
    # 立即向正在运行的 v3 守护发送 SIGHUP，打破 30s 休眠并在 ~1s 内完成首轮三网探测
    if shutil.which("systemctl"):
        run_cmd(["systemctl", "kill", "-s", "HUP", "nodedeck-telemetry"], timeout=3)
    return {"ok": True, "appliedRevision": payload.get("revision")}


def handle_cycle_traffic_apply(params):
    reset_day = params.get("resetDay")
    if type(reset_day) is not int or not 1 <= reset_day <= 31:
        raise ValueError("账单重置日必须为 1–31 的整数")
    tz_offset = params.get("tzOffsetMin", CYCLE_DEFAULT_TZ_OFFSET_MIN)
    if tz_offset is None:
        tz_offset = CYCLE_DEFAULT_TZ_OFFSET_MIN
    if type(tz_offset) is not int or not -720 <= tz_offset <= 840:
        raise ValueError("时区偏移必须为 -720 至 840 分钟")
    rx_bytes = params.get("rxBytes")
    tx_bytes = params.get("txBytes")
    has_cal = rx_bytes is not None or tx_bytes is not None
    if has_cal:
        if (
            type(rx_bytes) is not int or type(tx_bytes) is not int
            or rx_bytes < 0 or tx_bytes < 0
            or rx_bytes > CYCLE_MAX_BYTES or tx_bytes > CYCLE_MAX_BYTES
        ):
            raise ValueError("校准流量必须为成对的有效非负字节数")

    if not os.path.isfile(CYCLE_V3_BIN) or os.path.islink(CYCLE_V3_BIN):
        raise ValueError("请先在 v3 探针守护管理中部署并升级该节点的探针守护，再启用账单日统计与流量校准")
    try:
        with open(CYCLE_V3_BIN, "rb") as daemon:
            if b"CYCLE_TRAFFIC_PATH" not in daemon.read():
                raise ValueError("请先在 v3 探针守护管理中升级该节点的探针守护，再启用账单日统计与流量校准")
    except OSError as exc:
        raise RuntimeError(f"无法读取远端 v3 探针守护: {exc}")

    root = os.path.join(LEDGER_DIR, "v3")
    if os.path.islink(LEDGER_DIR) or os.path.islink(root):
        raise ValueError("不支持符号链接历史目录")
    os.makedirs(root, mode=0o700, exist_ok=True)
    policy_path = os.path.join(root, "cycle_policy.json")
    traffic_path = os.path.join(root, "cycle_traffic.json")
    if os.path.islink(policy_path) or os.path.islink(traffic_path):
        raise ValueError("账期流量文件为符号链接，已拒绝覆盖")

    req_id = uuid.uuid4().hex if has_cal else None
    with directory_guard(os.path.join(root, "control.lock")):
        existing = _read_json_object(policy_path)
        next_policy = {
            "resetDay": reset_day,
            "tzOffsetMin": tz_offset,
            "updatedAt": int(time.time()),
        }
        if has_cal:
            next_policy["calibration"] = {
                "id": req_id,
                "rxBytes": rx_bytes,
                "txBytes": tx_bytes,
                "requestedAt": int(time.time()),
            }
        elif isinstance(existing.get("calibration"), dict):
            next_policy["calibration"] = existing["calibration"]
        _put_control(policy_path, next_policy)

    if shutil.which("systemctl"):
        run_cmd(["systemctl", "kill", "--kill-who=main", "-s", "HUP", "nodedeck-telemetry"], timeout=3)

    applied = False
    deadline = time.monotonic() + CYCLE_APPLY_WAIT_SEC
    snapshot = {}
    while True:
        snapshot = _read_json_object(traffic_path)
        if snapshot.get("version") == 1:
            if has_cal:
                if snapshot.get("lastCalibrationId") == req_id:
                    applied = True
                    break
            elif (
                snapshot.get("configured") is True
                and snapshot.get("resetDay") == reset_day
                and snapshot.get("tzOffsetMin") == tz_offset
            ):
                applied = True
                break
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        time.sleep(min(0.05, remaining))

    iface = get_iface()
    cur_rx, cur_tx = read_net_bytes(iface)[:2] if iface else (None, None)
    live = get_cycle_traffic_monthly(iface, cur_rx, cur_tx)
    cycle_start = (live or {}).get("cycleStart") or snapshot.get("cycleKey") or _compute_cycle_key(time.time(), reset_day, tz_offset)
    final_rx = int((live or {}).get("rxBytes", rx_bytes if has_cal else snapshot.get("rxBytes", 0)) or 0)
    final_tx = int((live or {}).get("txBytes", tx_bytes if has_cal else snapshot.get("txBytes", 0)) or 0)
    calibrated_at = (live or {}).get("calibratedAt") if live else snapshot.get("calibratedAt")
    return {
        "ok": True,
        "applied": applied,
        "cycleStart": cycle_start,
        "resetDay": reset_day,
        "rxBytes": final_rx,
        "txBytes": final_tx,
        "calibratedAt": calibrated_at,
        "message": ("已同步远端账期流量基线" if has_cal else "已同步远端账单重置日") if applied else "已下发配置，等待 v3 守护下一拍生效",
    }


def handle_probe_once(params):
    import concurrent.futures
    import errno
    import select

    candidates = params.get("candidates") or {}
    egress_interface = params.get("egressInterface")
    interface_error = probe_interface_error(egress_interface)
    deadline_ms = max(800, min(4000, int(params.get("deadlineMs") or 3500)))
    rounds = 5
    deadline = time.monotonic() + deadline_ms / 1000.0

    def _run_carrier(carrier, t):
        host = str(t.get("host")).strip()
        proto = str(t.get("proto") or "tcping")
        port = t.get("port")
        tmo_ms = max(200, min(2000, int(t.get("timeoutMs") or 1000)))
        attempts = []
        completed = 0
        # 解析并检查所有返回 IP 均为全球可路由公网地址（防 DNS Rebinding）
        resolved_ip, fam, dns_code = None, None, interface_error
        if interface_error:
            return carrier, {
                "completed": 1, "pending": rounds - 1, "partial": True,
                "attempts": [{"seq": 1, "tMs": int(time.time() * 1000), "code": interface_error, "rttUs": None, "family": "unknown"}],
            }
        try:
            ip = ipaddress.ip_address(host)
            if not _v3_is_globally_routable(str(ip)):
                dns_code = 5
            else:
                resolved_ip = str(ip)
                fam = socket.AF_INET6 if isinstance(ip, ipaddress.IPv6Address) else socket.AF_INET
        except ValueError:
            try:
                infos = socket.getaddrinfo(host, None, proto=socket.IPPROTO_TCP)
                if not infos:
                    dns_code = 4
                else:
                    for af, _, _, _, sa in infos:
                        if not _v3_is_globally_routable(sa[0]):
                            dns_code = 5
                            resolved_ip = None
                            break
                        if resolved_ip is None or (af == socket.AF_INET and fam != socket.AF_INET):
                            resolved_ip, fam = sa[0], af
            except OSError:
                dns_code = 4

        for r in range(rounds):
            remain = deadline - time.monotonic()
            if remain < 0.2:
                break
            if dns_code != 0 or resolved_ip is None:
                completed += 1
                attempts.append({"seq": r + 1, "tMs": int(time.time() * 1000), "code": dns_code, "rttUs": None, "family": "unknown"})
                break
            fam_str = "v6" if fam == socket.AF_INET6 else "v4"
            code, rtt_us = 11, None
            if proto == "icmp":
                ping_bin = shutil.which("ping")
                if not ping_bin:
                    code = 6
                else:
                    t_s = max(1, int((min(tmo_ms, int(remain * 1000)) + 999) // 1000))
                    cmd = [ping_bin, "-n", "-c", "1", "-s", "16", "-W", str(t_s), "-6" if fam == socket.AF_INET6 else "-4"]
                    if egress_interface:
                        cmd.extend(["-I", egress_interface])
                    cmd.append(resolved_ip)
                    env = dict(os.environ)
                    env["LC_ALL"] = "C"
                    try:
                        pr = subprocess.run(cmd, capture_output=True, text=True, timeout=min(remain, t_s + 0.6), env=env)
                        out = (pr.stdout or "") + "\n" + (pr.stderr or "")
                        if pr.returncode == 0:
                            m = re.search(r"time[=<]\s*([0-9]+(?:\.[0-9]+)?)\s*ms", out)
                            if "time<" in out.lower():
                                code, rtt_us = 10, 500
                            elif m:
                                code, rtt_us = 0, max(1, int(round(float(m.group(1)) * 1000.0)))
                            else:
                                code = 9
                        elif "permission" in out.lower() or "not permitted" in out.lower():
                            code = 5
                        elif egress_interface and pr.returncode > 1:
                            code = 11
                        else:
                            code = 1
                    except subprocess.TimeoutExpired:
                        code = 1
                    except OSError:
                        code = 6
            else:
                if isinstance(port, bool) or not isinstance(port, int) or not (1 <= port <= 65535):
                    code = 11
                else:
                    sock = None
                    try:
                        sock = socket.socket(fam, socket.SOCK_STREAM)
                        if egress_interface:
                            if not hasattr(socket, "SO_BINDTODEVICE"):
                                raise OSError("SO_BINDTODEVICE unavailable")
                            sock.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, egress_interface.encode("ascii") + b"\0")
                        sock.setblocking(False)
                        addr = (resolved_ip, port, 0, 0) if fam == socket.AF_INET6 else (resolved_ip, port)
                        t0 = time.monotonic_ns()
                        rc = sock.connect_ex(addr)
                        if rc == 0:
                            code, rtt_us = 0, max(1, int((time.monotonic_ns() - t0) // 1000))
                        elif rc in (errno.EINPROGRESS, errno.EWOULDBLOCK, 115):
                            _, w, _ = select.select([], [sock], [], min(remain, tmo_ms / 1000.0))
                            if not w:
                                code = 1
                            else:
                                se = sock.getsockopt(socket.SOL_SOCKET, socket.SO_ERROR)
                                if se == 0:
                                    code, rtt_us = 0, max(1, int((time.monotonic_ns() - t0) // 1000))
                                elif se in (errno.ECONNREFUSED, 111):
                                    code = 2
                                elif se in (errno.ETIMEDOUT, 110):
                                    code = 1
                                elif se in (errno.ENETUNREACH, errno.EHOSTUNREACH):
                                    code = 3
                                else:
                                    code = 11
                        elif rc in (errno.ECONNREFUSED, 111):
                            code = 2
                        elif rc in (errno.ENETUNREACH, errno.EHOSTUNREACH):
                            code = 3
                        else:
                            code = 11
                    except PermissionError:
                        code = 5
                    except OSError:
                        code = 11
                    finally:
                        if sock is not None:
                            try:
                                sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
                            except OSError:
                                pass
                            try:
                                sock.close()
                            except OSError:
                                pass
            completed += 1
            attempts.append({"seq": r + 1, "tMs": int(time.time() * 1000), "code": code, "rttUs": rtt_us, "family": fam_str})
            if r + 1 < rounds and (deadline - time.monotonic()) > 0.25:
                time.sleep(0.05)
        return carrier, {
            "completed": completed,
            "pending": max(0, rounds - completed),
            "partial": completed < rounds,
            "attempts": attempts,
        }

    tasks = [
        (c, candidates.get(c))
        for c in ("ct", "cu", "cm")
        if isinstance(candidates.get(c), dict) and candidates.get(c).get("host")
    ]
    results = {}
    if tasks:
        with concurrent.futures.ThreadPoolExecutor(max_workers=len(tasks)) as pool:
            futs = [pool.submit(_run_carrier, c, t) for c, t in tasks]
            for fut in futs:
                c, res = fut.result()
                results[c] = res
    return {
        "startedAtMs": int(time.time() * 1000),
        "rounds": rounds,
        "results": results,
        "partial": any(v["partial"] for v in results.values()),
    }


def handle_deploy_v3(params):
    import base64
    import hashlib

    script_b64 = str(params.get("scriptB64") or "")
    expected_sha = str(params.get("sha256") or "").strip().lower()
    if not script_b64 or len(expected_sha) != 64:
        raise ValueError("部署载荷或 SHA-256 摘要无效")
    raw = base64.b64decode(script_b64.encode("ascii"))
    if b"\r" in raw:
        raise ValueError("远端脚本必须为严格 LF 换行")
    actual_sha = hashlib.sha256(raw).hexdigest().lower()
    if actual_sha != expected_sha:
        raise ValueError(f"内嵌脚本 SHA-256 校验失败: {actual_sha} != {expected_sha}")
    os.makedirs(os.path.join(LEDGER_DIR, "v3"), mode=0o700, exist_ok=True)
    bin_path = "/usr/local/bin/nodedeck-telemetry.py"
    tmp_bin = bin_path + f".tmp.{os.getpid()}"
    with open(tmp_bin, "wb") as f:
        f.write(raw)
        f.flush()
        os.fsync(f.fileno())
    os.chmod(tmp_bin, 0o700)
    os.replace(tmp_bin, bin_path)

    unit_path = "/etc/systemd/system/nodedeck-telemetry.service"
    unit = (
        "[Unit]\n"
        "Description=NodeDeck v3 Independent Telemetry & Tri-Carrier Probe Daemon\n"
        "After=network.target\n\n"
        "[Service]\n"
        "Type=simple\n"
        f"ExecStart=/usr/bin/python3 -u {bin_path} --daemon\n"
        "Restart=always\n"
        "RestartSec=5\n"
        "Nice=10\n"
        "MemoryMax=64M\n\n"
        "[Install]\n"
        "WantedBy=multi-user.target\n"
    )
    tmp_unit = unit_path + f".tmp.{os.getpid()}"
    with open(tmp_unit, "w", encoding="utf-8") as f:
        f.write(unit)
        f.flush()
        os.fsync(f.fileno())
    os.chmod(tmp_unit, 0o644)
    os.replace(tmp_unit, unit_path)

    run_cmd(["systemctl", "daemon-reload"], timeout=8)
    out, err, rc = run_cmd(["systemctl", "enable", "--now", "nodedeck-telemetry"], timeout=10)
    if rc != 0:
        raise RuntimeError(f"启动 nodedeck-telemetry 失败: {err or out}")
    run_cmd(["systemctl", "restart", "nodedeck-telemetry"], timeout=8)
    act_out, _, act_rc = run_cmd(["systemctl", "is-active", "nodedeck-telemetry"], timeout=5)
    if act_rc != 0 or act_out.strip() != "active":
        raise RuntimeError("nodedeck-telemetry 启动后未能进入 active 状态")
    return {
        "ok": True,
        "runningVersion": 3,
        "sha256": actual_sha,
        "caps": handle_telemetry_caps({}),
    }


def _parse_singbox_version_tuple(raw):
    text = str(raw or "")
    match = re.search(r"\b(\d+)\.(\d+)\.(\d+)\b", text)
    if not match:
        return None
    return int(match.group(1)), int(match.group(2)), int(match.group(3))


def _read_total_memory_mib(meminfo_path="/proc/meminfo"):
    try:
        with open(meminfo_path, "r", encoding="utf-8") as f:
            for line in f:
                if line.startswith("MemTotal:"):
                    kb = int(line.split()[1])
                    return max(1, kb // 1024)
    except (OSError, ValueError, IndexError):
        pass
    return 1024


def _tuning_memory_profile(mem_mib, role):
    is_front = role == "front"
    if mem_mib <= SERVER_TUNING_SMALL_MEM_MIB:
        return {
            "tier": "small",
            "tcpMemPages": "20480 28672 40960",
            "tcpRmem": "4096 262144 12582912",
            "tcpWmem": "4096 131072 12582912",
            "conntrackMax": 65536,
            "conntrackBuckets": 16384,
            "memoryHigh": "192M",
            "memoryMax": "288M",
            "initcwnd": 32 if is_front else 24,
            "initrwnd": 32,
        }
    if mem_mib <= 2048:
        return {
            "tier": "medium",
            "tcpMemPages": "24576 32768 49152",
            "tcpRmem": "4096 262144 16777216",
            "tcpWmem": "4096 131072 16777216",
            "conntrackMax": 131072,
            "conntrackBuckets": 32768,
            "memoryHigh": "384M",
            "memoryMax": "512M",
            "initcwnd": 32 if is_front else 24,
            "initrwnd": 32,
        }
    return {
        "tier": "large",
        "tcpMemPages": "32768 49152 65536",
        "tcpRmem": "4096 262144 16777216",
        "tcpWmem": "4096 262144 16777216",
        "conntrackMax": 262144,
        "conntrackBuckets": 65536,
        "memoryHigh": "768M",
        "memoryMax": "1024M",
        "initcwnd": 32,
        "initrwnd": 32,
    }


def _render_sysctl_conf(profile, role):
    lines = [
        "# Managed by NodeDeck server tuning baseline",
        f"# role={role} memTier={profile['tier']}",
        "net.core.default_qdisc = fq",
        "net.ipv4.tcp_congestion_control = bbr",
        f"net.core.netdev_budget_usecs = {SERVER_TUNING_NETDEV_BUDGET_USECS}",
        f"net.core.netdev_budget = {SERVER_TUNING_NETDEV_BUDGET}",
        "net.ipv4.tcp_no_metrics_save = 1",
        "net.ipv4.tcp_mtu_probing = 1",
        f"net.ipv4.tcp_base_mss = {SERVER_TUNING_TCP_BASE_MSS}",
        f"net.ipv4.tcp_mtu_probe_floor = {SERVER_TUNING_TCP_MTU_PROBE_FLOOR}",
        f"net.ipv4.tcp_reordering = {SERVER_TUNING_TCP_REORDERING}",
        f"net.ipv4.tcp_mem = {profile['tcpMemPages']}",
        f"net.ipv4.tcp_rmem = {profile['tcpRmem']}",
        f"net.ipv4.tcp_wmem = {profile['tcpWmem']}",
        "net.ipv4.tcp_fastopen = 3",
    ]
    if os.path.exists("/proc/sys/net/netfilter/nf_conntrack_max"):
        lines.append(f"net.netfilter.nf_conntrack_max = {profile['conntrackMax']}")
    if os.path.exists("/proc/sys/net/netfilter/nf_conntrack_buckets"):
        lines.append(f"net.netfilter.nf_conntrack_buckets = {profile['conntrackBuckets']}")
    return "\n".join(lines) + "\n"


def _render_nic_tuning_service(iface, profile):
    if not PROBE_INTERFACE_PATTERN.fullmatch(iface):
        raise ValueError("物理网卡名称无效")
    cwnd = int(profile["initcwnd"])
    rwnd = int(profile["initrwnd"])
    cmd = (
        f"IFACE={shlex.quote(iface)}; "
        "if tc qdisc show dev \"$IFACE\" 2>/dev/null | grep -q '^qdisc mq '; then "
        "  for h in $(tc qdisc show dev \"$IFACE\" | awk '/parent [0-9a-f]+:/ {print $5}'); do "
        "    tc qdisc replace dev \"$IFACE\" parent \"$h\" fq limit 20000 flow_limit 1500 buckets 2048 2>/dev/null || true; "
        "  done; "
        "else "
        "  tc qdisc replace dev \"$IFACE\" root fq limit 20000 flow_limit 1500 buckets 2048 2>/dev/null || true; "
        "fi; "
        f"R4=$(ip -4 route show default dev \"$IFACE\" | head -n 1 | sed -E 's/ initcwnd [0-9]+//g; s/ initrwnd [0-9]+//g'); "
        f"[ -n \"$R4\" ] && ip -4 route change $R4 initcwnd {cwnd} initrwnd {rwnd} 2>/dev/null || true; "
        f"R6=$(ip -6 route show default dev \"$IFACE\" | head -n 1 | sed -E 's/ initcwnd [0-9]+//g; s/ initrwnd [0-9]+//g'); "
        f"[ -n \"$R6\" ] && ip -6 route change $R6 initcwnd {cwnd} initrwnd {rwnd} 2>/dev/null || true"
    )
    return (
        "[Unit]\n"
        "Description=NodeDeck NIC Queue and Initial Window Tuning\n"
        "After=network-online.target\n"
        "Wants=network-online.target\n\n"
        "[Service]\n"
        "Type=oneshot\n"
        "RemainAfterExit=yes\n"
        f"ExecStart=/bin/sh -c {shlex.quote(cmd)}\n\n"
        "[Install]\n"
        "WantedBy=multi-user.target\n"
    )


def _render_singbox_dropin(profile):
    return (
        "# Managed by NodeDeck server tuning baseline\n"
        "[Service]\n"
        f'Environment="GOGC={SERVER_TUNING_GOGC}"\n'
        f"Nice={SERVER_TUNING_NICE}\n"
        f"MemoryHigh={profile['memoryHigh']}\n"
        f"MemoryMax={profile['memoryMax']}\n"
    )


def _render_journald_dropin():
    return (
        "# Managed by NodeDeck server tuning baseline\n"
        "[Journal]\n"
        "SystemMaxUse=64M\n"
        "RuntimeMaxUse=32M\n"
        "MaxRetentionSec=7day\n"
    )


def _doh_server_def(tag, host, sni, bind_interface=None, detour=None):
    srv = {
        "tag": tag,
        "type": "https",
        "server": host,
        "server_port": 443,
        "path": SERVER_TUNING_DOH_PATH,
        "tls": {"enabled": True, "server_name": sni},
    }
    if bind_interface:
        srv["bind_interface"] = bind_interface
    if detour:
        srv["detour"] = detour
    return srv


def _find_unique_ss2022_relay_tag(sc):
    final_tag = (sc.get("route") or {}).get("final")
    if not final_tag:
        return None
    matches = [
        item for item in sc.get("outbounds", [])
        if isinstance(item, dict)
        and item.get("tag") == final_tag
        and item.get("type") == "shadowsocks"
        and str(item.get("method", "")).startswith("2022-")
        and not item.get("detour")
        and not item.get("plugin")
    ]
    return final_tag if len(matches) == 1 else None


def _patch_singbox_for_role(sc, role, iface, sb_ver_tuple):
    patched = json.loads(json.dumps(sc))
    notes = []
    has_114 = bool(sb_ver_tuple and sb_ver_tuple >= (1, 14, 0))
    dns = patched.setdefault("dns", {})
    servers = dns.setdefault("servers", [])
    route = patched.setdefault("route", {})
    rules = route.setdefault("rules", [])
    inbounds = patched.setdefault("inbounds", [])

    def upsert_dns(defn):
        tag = defn["tag"]
        for i, item in enumerate(servers):
            if isinstance(item, dict) and item.get("tag") == tag:
                servers[i] = defn
                return
        servers.append(defn)

    if role == "front":
        relay_tag = _find_unique_ss2022_relay_tag(patched)
        if relay_tag:
            cur_default = route.get("default_domain_resolver")
            cur_tag = cur_default.get("server") if isinstance(cur_default, dict) else cur_default
            existing_relay_dns = next(
                (s for s in servers if isinstance(s, dict) and s.get("tag") == cur_tag and s.get("detour") == relay_tag),
                None,
            )
            relay_dns_tag = existing_relay_dns["tag"] if existing_relay_dns else "relay-dns"
            if not existing_relay_dns:
                upsert_dns(_doh_server_def(relay_dns_tag, SERVER_TUNING_DOH_PRIMARY_HOST, "dns.google", detour=relay_tag))
            route["default_domain_resolver"] = relay_dns_tag
            upsert_dns(_doh_server_def("local-dns", SERVER_TUNING_DOH_FALLBACK_HOST, "cloudflare-dns.com", bind_interface=iface))
            upsert_dns(_doh_server_def("local-dns-backup", SERVER_TUNING_DOH_PRIMARY_HOST, "dns.google", bind_interface=iface))
            dns["independent_cache"] = True
            dns["cache_capacity"] = max(int(dns.get("cache_capacity") or 0), 2048)
            if has_114:
                dns["optimistic"] = True
            for inb in inbounds:
                if not isinstance(inb, dict):
                    continue
                if inb.get("type") == "vless":
                    inb["tcp_fast_open"] = True
                    reality = (inb.get("tls") or {}).get("reality")
                    if isinstance(reality, dict) and reality.get("enabled"):
                        hs = reality.setdefault("handshake", {})
                        hs["domain_resolver"] = "local-dns"
                elif inb.get("type") == "shadowsocks":
                    inb["tcp_fast_open"] = True
        else:
            notes.append("未检测到唯一 SS-2022 中转出站，已保留原 DNS 拓扑并仅启用入站 TFO")
            for inb in inbounds:
                if isinstance(inb, dict) and inb.get("type") in ("vless", "shadowsocks"):
                    inb["tcp_fast_open"] = True
    else:
        upsert_dns(_doh_server_def("doh-primary", SERVER_TUNING_DOH_PRIMARY_HOST, "dns.google"))
        upsert_dns(_doh_server_def("doh-fallback", SERVER_TUNING_DOH_FALLBACK_HOST, "cloudflare-dns.com"))
        dns["strategy"] = "prefer_ipv4"
        dns["independent_cache"] = True
        dns["cache_capacity"] = max(int(dns.get("cache_capacity") or 0), SERVER_TUNING_DNS_CACHE_CAPACITY)
        if has_114:
            dns["optimistic"] = True
            dns["rules"] = [
                {"action": "evaluate", "server": "doh-primary"},
                {"match_response": True, "response_rcode": "NOERROR", "action": "respond"},
                {"match_response": True, "response_rcode": "NXDOMAIN", "action": "respond"},
            ]
            dns["final"] = "doh-fallback"
        else:
            dns.pop("optimistic", None)
            dns["final"] = "doh-primary"
        route["default_domain_resolver"] = {"server": "doh-primary", "strategy": "prefer_ipv4"}
        # 移除旧 ::/0 阻断规则以启用真双栈落地，同时补强私网与 CGNAT/IPv4-mapped SSRF 拦截
        filtered = []
        has_private_reject = False
        existing_ssrf = set()
        for rule in rules:
            if not isinstance(rule, dict):
                filtered.append(rule)
                continue
            if rule.get("action") == "reject" and rule.get("ip_cidr") in ("::/0", ["::/0"]):
                continue
            if rule.get("action") == "reject" and rule.get("ip_is_private") is True and "port" not in rule:
                has_private_reject = True
            if rule.get("action") == "reject" and isinstance(rule.get("ip_cidr"), list):
                existing_ssrf.update(str(c) for c in rule["ip_cidr"])
            elif rule.get("action") == "reject" and isinstance(rule.get("ip_cidr"), str):
                existing_ssrf.add(rule["ip_cidr"])
            filtered.append(rule)
        missing_ssrf = [c for c in SERVER_TUNING_SSRF_CIDRS if c not in existing_ssrf]
        prefix = []
        if not has_private_reject:
            prefix.append({"ip_is_private": True, "action": "reject"})
        if missing_ssrf:
            prefix.append({"ip_cidr": missing_ssrf, "action": "reject"})
        route["rules"] = prefix + filtered
        for inb in inbounds:
            if isinstance(inb, dict) and inb.get("type") in ("vless", "shadowsocks"):
                inb["tcp_fast_open"] = True

    return patched, notes


def _detect_global_ipv6(iface):
    out, _, rc = run_cmd(["ip", "-6", "-o", "addr", "show", "dev", iface, "scope", "global"], timeout=3)
    if rc != 0 or not out:
        return [], False
    addrs = []
    mac_leak = False
    for line in out.splitlines():
        parts = line.split()
        if "inet6" in parts:
            idx = parts.index("inet6")
            if idx + 1 < len(parts):
                raw = parts[idx + 1].split("/", 1)[0]
                try:
                    ip = ipaddress.IPv6Address(raw)
                    if ip.is_global:
                        addrs.append(str(ip))
                        packed = ip.packed
                        if packed[11] == 0xFF and packed[12] == 0xFE:
                            mac_leak = True
                except ValueError:
                    pass
    return addrs, mac_leak


def _detect_networkd_version():
    if not shutil.which("networkctl"):
        return 0
    out, _, rc = run_cmd(["networkctl", "--version"], timeout=3)
    if rc != 0 or not out:
        return 0
    match = re.search(r"systemd\s+(\d+)", out)
    return int(match.group(1)) if match else 0


def _read_sysctl_value(path):
    try:
        with open(path, "r", encoding="utf-8") as f:
            return f.read().strip()
    except OSError:
        return ""


def _latest_tuning_backup():
    try:
        entries = sorted(
            d for d in os.listdir(SERVER_TUNING_BACKUP_ROOT)
            if os.path.isdir(os.path.join(SERVER_TUNING_BACKUP_ROOT, d))
        )
        return os.path.join(SERVER_TUNING_BACKUP_ROOT, entries[-1]) if entries else ""
    except OSError:
        return ""


def _has_systemd():
    return os.path.isdir("/run/systemd/system") and bool(shutil.which("systemctl"))


def _is_root():
    return (not hasattr(os, "geteuid")) or os.geteuid() == 0


def _inspect_server_tuning(role):
    if role not in SERVER_TUNING_ROLES:
        raise ValueError("不支持的节点角色类型")
    has_systemd = _has_systemd()
    iface = get_iface()
    mem_mib = _read_total_memory_mib()
    profile = _tuning_memory_profile(mem_mib, role)
    sb_ver = get_sb_ver()
    if not has_systemd:
        return {
            "supported": False,
            "unsupportedReason": "仅支持 systemd Linux 节点，非 systemd / Alpine 节点保持零侵入",
            "role": role,
            "iface": iface,
            "memTotalMib": mem_mib,
            "memTier": profile["tier"],
            "singboxVersion": sb_ver,
            "hasGlobalIpv6": False,
            "ipv6MacLeak": False,
            "networkdVersion": 0,
            "canApplyIpv6PrivacyToken": False,
            "canDisableLinkLocalIpv6": False,
            "items": [],
            "latestBackupDir": _latest_tuning_backup(),
        }
    if not iface:
        return {
            "supported": False,
            "unsupportedReason": "未能识别默认物理公网网卡",
            "role": role,
            "iface": "",
            "memTotalMib": mem_mib,
            "memTier": profile["tier"],
            "singboxVersion": sb_ver,
            "hasGlobalIpv6": False,
            "ipv6MacLeak": False,
            "networkdVersion": 0,
            "canApplyIpv6PrivacyToken": False,
            "canDisableLinkLocalIpv6": False,
            "items": [],
            "latestBackupDir": _latest_tuning_backup(),
        }

    items = []
    # 1. sysctl
    no_metrics = _read_sysctl_value("/proc/sys/net/ipv4/tcp_no_metrics_save")
    base_mss = _read_sysctl_value("/proc/sys/net/ipv4/tcp_base_mss")
    floor_mss = _read_sysctl_value("/proc/sys/net/ipv4/tcp_mtu_probe_floor")
    reordering = _read_sysctl_value("/proc/sys/net/ipv4/tcp_reordering")
    budget = _read_sysctl_value("/proc/sys/net/core/netdev_budget_usecs")
    sysctl_ok = (
        no_metrics == "1"
        and base_mss.isdigit() and int(base_mss) >= SERVER_TUNING_TCP_BASE_MSS
        and floor_mss.isdigit() and int(floor_mss) >= SERVER_TUNING_TCP_MTU_PROBE_FLOOR
        and reordering.isdigit() and int(reordering) >= SERVER_TUNING_TCP_REORDERING
        and budget.isdigit() and int(budget) >= SERVER_TUNING_NETDEV_BUDGET_USECS
    )
    items.append({
        "id": "sysctl",
        "label": "内核网络参数",
        "status": "ok" if sysctl_ok else ("drifted" if os.path.isfile(SERVER_TUNING_SYSCTL_PATH) else "missing"),
        "detail": f"metrics_save={no_metrics or '?'} mss_floor={floor_mss or '?'} reorder={reordering or '?'} budget={budget or '?'}",
    })

    # 2. NIC queue & initcwnd
    qdisc_out, _, _ = run_cmd(["tc", "qdisc", "show", "dev", iface], timeout=3)
    route_out, _, _ = run_cmd(["ip", "-4", "route", "show", "default", "dev", iface], timeout=3)
    has_fq = "fq" in qdisc_out
    has_cwnd = "initcwnd" in route_out
    items.append({
        "id": "nic_queue",
        "label": "网卡队列与初始窗口",
        "status": "ok" if (has_fq and has_cwnd) else ("drifted" if (has_fq or has_cwnd) else "missing"),
        "detail": f"{iface}: {'fq 已启用' if has_fq else '未用 fq'} / {'initcwnd 已生效' if has_cwnd else '默认窗口'}",
    })

    # 3. sing-box service perf drop-in
    sb_env, _, _ = run_cmd(["systemctl", "show", "sing-box", "-p", "Environment", "-p", "Nice"], timeout=3)
    perf_ok = f"GOGC={SERVER_TUNING_GOGC}" in sb_env and f"Nice={SERVER_TUNING_NICE}" in sb_env
    items.append({
        "id": "service_perf",
        "label": "sing-box 性能与内存限额",
        "status": "ok" if perf_ok else ("drifted" if os.path.isfile(SERVER_TUNING_SINGBOX_DROPIN_PATH) else "missing"),
        "detail": f"目标 GOGC={SERVER_TUNING_GOGC} / Nice={SERVER_TUNING_NICE} / 内存档 {profile['tier']} ({profile['memoryHigh']}/{profile['memoryMax']})",
    })

    # 4. journald cap
    j_capped = os.path.isfile(SERVER_TUNING_JOURNALD_DROPIN_PATH)
    if not j_capped:
        for jpath in glob.glob("/etc/systemd/journald.conf.d/*.conf") + ["/etc/systemd/journald.conf"]:
            try:
                with open(jpath, "r", encoding="utf-8") as jf:
                    if re.search(r"^\s*SystemMaxUse\s*=", jf.read(), re.M):
                        j_capped = True
                        break
            except OSError:
                pass
    items.append({
        "id": "journald",
        "label": "系统日志体积限额",
        "status": "ok" if j_capped else "missing",
        "detail": "已配置 SystemMaxUse 限额" if j_capped else "未配置 journald 体积上限",
    })

    # 5. sing-box baseline (DNS / dual-stack / SSRF / TFO)
    sb_status = "missing"
    sb_detail = "未读取到 sing-box 主配置"
    if os.path.isfile(CONFIG_PATH):
        try:
            with open(CONFIG_PATH, "r", encoding="utf-8") as sf:
                sc = json.load(sf)
            inbs = [i for i in sc.get("inbounds", []) if isinstance(i, dict) and i.get("type") in ("vless", "shadowsocks")]
            tfo_ok = all(bool(i.get("tcp_fast_open")) for i in inbs) if inbs else True
            dns_servers = [s for s in (sc.get("dns") or {}).get("servers", []) if isinstance(s, dict)]
            if role == "front":
                relay_tag = _find_unique_ss2022_relay_tag(sc)
                cur_def = (sc.get("route") or {}).get("default_domain_resolver")
                cur_tag = cur_def.get("server") if isinstance(cur_def, dict) else cur_def
                def_ok = (not relay_tag) or any(s.get("tag") == cur_tag and s.get("detour") == relay_tag for s in dns_servers)
                local_tags = {s.get("tag") for s in dns_servers if not s.get("detour") and s.get("type") in ("tls", "https", "quic", "h3")}
                reality_inbs = [i for i in inbs if i.get("type") == "vless" and (i.get("tls") or {}).get("reality", {}).get("enabled")]
                reality_ok = all((i.get("tls", {}).get("reality", {}).get("handshake") or {}).get("domain_resolver") in local_tags for i in reality_inbs)
                if def_ok and reality_ok and tfo_ok:
                    sb_status = "ok"
                    sb_detail = "中转默认解析、Reality 本地加密 DNS 与入站 TFO 均已达标"
                else:
                    sb_status = "drifted"
                    sb_detail = "存在未对齐项（" + " / ".join(
                        part for ok, part in ((def_ok, "默认解析"), (reality_ok, "Reality 本地解析"), (tfo_ok, "入站 TFO")) if not ok
                    ) + "）"
            else:
                has_enc_dns = any(s.get("type") in ("tls", "https", "quic", "h3") for s in dns_servers)
                cur_def = (sc.get("route") or {}).get("default_domain_resolver")
                strat = (sc.get("dns") or {}).get("strategy") or (cur_def.get("strategy") if isinstance(cur_def, dict) else "")
                pref_v4 = strat == "prefer_ipv4"
                rules = (sc.get("route") or {}).get("rules", [])
                no_v6_block = not any(isinstance(r, dict) and r.get("action") == "reject" and r.get("ip_cidr") in ("::/0", ["::/0"]) for r in rules)
                ssrf_cidrs = set()
                has_priv = False
                for r in rules:
                    if isinstance(r, dict) and r.get("action") == "reject":
                        if r.get("ip_is_private") is True and "port" not in r:
                            has_priv = True
                        if isinstance(r.get("ip_cidr"), list):
                            ssrf_cidrs.update(str(c) for c in r["ip_cidr"])
                        elif isinstance(r.get("ip_cidr"), str):
                            ssrf_cidrs.add(r["ip_cidr"])
                ssrf_ok = has_priv and all(c in ssrf_cidrs for c in SERVER_TUNING_SSRF_CIDRS)
                if has_enc_dns and pref_v4 and no_v6_block and ssrf_ok and tfo_ok:
                    sb_status = "ok"
                    sb_detail = "prefer_ipv4 双栈、加密 DNS、SSRF 拦截与入站 TFO 均已达标"
                else:
                    sb_status = "drifted"
                    sb_detail = "存在未对齐项（" + " / ".join(
                        part for ok, part in (
                            (has_enc_dns, "加密 DNS"),
                            (pref_v4, "prefer_ipv4 双栈"),
                            (no_v6_block, "残留 ::/0 阻断"),
                            (ssrf_ok, "SSRF 拦截"),
                            (tfo_ok, "入站 TFO"),
                        ) if not ok
                    ) + "）"
        except (OSError, ValueError):
            sb_status = "missing"
            sb_detail = "sing-box 配置文件无法解析"
    items.append({
        "id": "singbox_baseline",
        "label": "sing-box 双栈 / DNS / SSRF / TFO",
        "status": sb_status,
        "detail": sb_detail,
    })

    # 6. IPv6 privacy / link-local hygiene
    v6_addrs, v6_mac_leak = _detect_global_ipv6(iface)
    has_v6 = bool(v6_addrs)
    netd_ver = _detect_networkd_version()
    disable_v6_val = _read_sysctl_value(f"/proc/sys/net/ipv6/conf/{iface}/disable_ipv6")
    if has_v6:
        v6_status = "drifted" if v6_mac_leak else "ok"
        v6_detail = "检测到 SLAAC EUI-64 虚拟 MAC 特征（ff:fe）" if v6_mac_leak else "公网 IPv6 无虚拟 MAC 泄露特征"
    elif role == "front":
        v6_status = "ok" if disable_v6_val == "1" else "drifted"
        v6_detail = "纯 IPv4 网卡已关闭链路本地 IPv6（无 fe80:: 刷屏）" if disable_v6_val == "1" else "纯 IPv4 网卡仍残留 fe80:: 链路本地地址"
    else:
        v6_status = "na"
        v6_detail = "当前网卡未分配全局公网 IPv6"
    items.append({
        "id": "ipv6_privacy",
        "label": "IPv6 隐私与链路卫生",
        "status": v6_status,
        "detail": v6_detail,
    })

    return {
        "supported": True,
        "unsupportedReason": "",
        "role": role,
        "iface": iface,
        "memTotalMib": mem_mib,
        "memTier": profile["tier"],
        "singboxVersion": sb_ver,
        "hasGlobalIpv6": has_v6,
        "ipv6MacLeak": v6_mac_leak,
        "networkdVersion": netd_ver,
        "canApplyIpv6PrivacyToken": has_v6 and netd_ver >= 252,
        "canDisableLinkLocalIpv6": (not has_v6) and role == "front",
        "items": items,
        "latestBackupDir": _latest_tuning_backup(),
    }


def handle_server_tuning_inspect(params):
    role = str((params or {}).get("role") or "standalone").strip().lower()
    if role not in SERVER_TUNING_ROLES:
        role = "standalone"
    return _inspect_server_tuning(role)


def _atomic_write_text(path, content, mode=0o644):
    if os.path.islink(path):
        raise ValueError(f"拒绝写入符号链接: {path}")
    parent = os.path.dirname(path)
    if parent:
        os.makedirs(parent, mode=0o755, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=".nodedeck-tune-", dir=parent or "/tmp")
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as f:
            f.write(content)
            f.flush()
            os.fsync(f.fileno())
        os.chmod(tmp, mode)
        os.replace(tmp, path)
    finally:
        with contextlib.suppress(FileNotFoundError):
            os.unlink(tmp)


def _find_networkd_unit_path(iface):
    out, _, rc = run_cmd(["networkctl", "status", iface], timeout=3)
    if rc != 0 or not out:
        return None
    for line in out.splitlines():
        if "Network File:" in line:
            path = line.split("Network File:", 1)[1].strip()
            if path.startswith("/") and os.path.isfile(path) and not os.path.islink(path):
                return path
    return None


def _random_non_eui64_ipv6_token():
    while True:
        raw = bytearray(os.urandom(8))
        raw[0] &= 0xFC  # 清零 U/L 与多播位，避免伪造 IEEE 厂商 MAC 特征
        if raw[3] == 0xFF and raw[4] == 0xFE:
            continue
        if all(b == 0 for b in raw):
            continue
        groups = [f"{raw[i]:02x}{raw[i+1]:02x}" for i in range(0, 8, 2)]
        return "static:::" + ":".join(groups)


@_serialized_config
def handle_server_tuning_apply(params):
    params = params or {}
    role = str(params.get("role") or "standalone").strip().lower()
    if role not in SERVER_TUNING_ROLES:
        raise ValueError("不支持的节点角色类型")
    enable_v6_token = bool(params.get("enableIpv6PrivacyToken", False))
    disable_ll_v6 = bool(params.get("disableLinkLocalIpv6", False))

    if not _is_root():
        raise RuntimeError("应用服务端基线需要 root SSH 权限")
    if not _has_systemd():
        raise RuntimeError("仅支持 systemd Linux 节点")
    iface = get_iface()
    if not iface or not PROBE_INTERFACE_PATTERN.fullmatch(iface):
        raise RuntimeError("未能识别有效的物理公网网卡")
    if not os.path.isfile(CONFIG_PATH):
        raise RuntimeError("未找到 sing-box 主配置文件，请先完成引擎安装")

    v6_addrs, _ = _detect_global_ipv6(iface)
    if disable_ll_v6 and v6_addrs:
        raise ValueError("检测到公网 IPv6 地址，禁止对双栈网卡禁用 IPv6")

    networkd_dropin_path = None
    networkd_dropin_content = None
    if enable_v6_token:
        netd_ver = _detect_networkd_version()
        if not v6_addrs or netd_ver < 252:
            raise ValueError("启用 IPv6 隐私令牌需要存在公网 IPv6 且 systemd-networkd >= 252")
        unit_file = _find_networkd_unit_path(iface)
        if not unit_file:
            raise RuntimeError("未定位到当前网卡的 systemd-networkd 配置文件")
        networkd_dropin_path = f"{unit_file}.d/99-nodedeck-ipv6-privacy.conf"
        existing_token = None
        for candidate in glob.glob(f"{unit_file}.d/*.conf") + [unit_file]:
            try:
                with open(candidate, "r", encoding="utf-8") as cf:
                    m = re.search(r"^\s*Token\s*=\s*(static:::[0-9a-fA-F:]+)\s*$", cf.read(), re.M)
                    if m:
                        existing_token = m.group(1)
                        break
            except OSError:
                pass
        token = existing_token or _random_non_eui64_ipv6_token()
        networkd_dropin_content = (
            "# Managed by NodeDeck server tuning baseline\n"
            "[IPv6AcceptRA]\n"
            f"Token={token}\n"
            "UseDNS=no\n"
        )

    mem_mib = _read_total_memory_mib()
    profile = _tuning_memory_profile(mem_mib, role)
    sb_ver_tuple = _parse_singbox_version_tuple(get_sb_ver())
    with open(CONFIG_PATH, "r", encoding="utf-8") as sf:
        orig_sc = json.load(sf)
    patched_sc, notes = _patch_singbox_for_role(orig_sc, role, iface, sb_ver_tuple)

    # 先在临时文件通过 sing-box check，未通过绝不写盘任何系统调优文件
    fd, sb_tmp = tempfile.mkstemp(prefix=".config-tune-", dir=SINGBOX_DIR)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as tf:
            json.dump(patched_sc, tf, indent=2, ensure_ascii=False)
            tf.write("\n")
            tf.flush()
            os.fsync(tf.fileno())
        os.chmod(sb_tmp, 0o600)
        _check_singbox_config(sb_tmp, timeout=30)
    except Exception:
        with contextlib.suppress(FileNotFoundError):
            os.unlink(sb_tmp)
        raise

    ts = datetime.datetime.now().strftime("%Y%m%d_%H%M%S_%f")
    backup_dir = os.path.join(SERVER_TUNING_BACKUP_ROOT, ts)
    os.makedirs(backup_dir, mode=0o700, exist_ok=True)
    targets = [
        CONFIG_PATH,
        SERVER_TUNING_SYSCTL_PATH,
        SERVER_TUNING_NIC_SERVICE_PATH,
        SERVER_TUNING_SINGBOX_DROPIN_PATH,
        SERVER_TUNING_JOURNALD_DROPIN_PATH,
    ]
    if disable_ll_v6:
        targets.append(SERVER_TUNING_DISABLE_V6_SYSCTL_PATH)
    if networkd_dropin_path:
        targets.append(networkd_dropin_path)

    snapshots = []
    restore_lines = ["#!/bin/sh", "set -eu"]
    for idx, target in enumerate(targets):
        if os.path.exists(target):
            snap = os.path.join(backup_dir, f"file_{idx}.bak")
            shutil.copy2(target, snap)
            snapshots.append((target, snap))
            restore_lines.append(f"cp -p {shlex.quote(snap)} {shlex.quote(target)}")
        else:
            snapshots.append((target, None))
            restore_lines.append(f"rm -f {shlex.quote(target)}")
    restore_lines.extend([
        "sysctl --system >/dev/null 2>&1 || true",
        "systemctl daemon-reload >/dev/null 2>&1 || true",
        "systemctl restart systemd-journald >/dev/null 2>&1 || true",
        "systemctl restart sing-box >/dev/null 2>&1 || true",
    ])
    restore_script = os.path.join(backup_dir, "RESTORE.sh")
    _atomic_write_text(restore_script, "\n".join(restore_lines) + "\n", mode=0o700)

    applied = []
    try:
        _atomic_write_text(SERVER_TUNING_SYSCTL_PATH, _render_sysctl_conf(profile, role), mode=0o644)
        applied.append("sysctl")
        if disable_ll_v6:
            _atomic_write_text(
                SERVER_TUNING_DISABLE_V6_SYSCTL_PATH,
                f"# Managed by NodeDeck server tuning baseline\nnet.ipv6.conf.{iface}.disable_ipv6 = 1\n",
                mode=0o644,
            )
            applied.append("disable_link_local_v6")
        _, err, rc = run_cmd(["sysctl", "--system"], timeout=15)
        if rc != 0:
            raise RuntimeError(f"sysctl 应用失败（退出码 {rc}）")
        run_cmd(["ip", "tcp_metrics", "flush"], timeout=5)

        _atomic_write_text(SERVER_TUNING_NIC_SERVICE_PATH, _render_nic_tuning_service(iface, profile), mode=0o644)
        _atomic_write_text(SERVER_TUNING_SINGBOX_DROPIN_PATH, _render_singbox_dropin(profile), mode=0o644)
        _atomic_write_text(SERVER_TUNING_JOURNALD_DROPIN_PATH, _render_journald_dropin(), mode=0o644)
        applied.extend(["nic_queue", "service_perf", "journald"])

        if networkd_dropin_path and networkd_dropin_content:
            _atomic_write_text(networkd_dropin_path, networkd_dropin_content, mode=0o644)
            applied.append("ipv6_privacy_token")

        owner = os.stat(CONFIG_PATH)
        if hasattr(os, "chown"):
            os.chown(sb_tmp, owner.st_uid, owner.st_gid)
        os.replace(sb_tmp, CONFIG_PATH)
        sb_tmp = None
        applied.append("singbox_baseline")

        _, _, rc = run_cmd(["systemctl", "daemon-reload"], timeout=15)
        if rc != 0:
            raise RuntimeError(f"systemctl daemon-reload 失败（退出码 {rc}）")
        run_cmd(["systemctl", "enable", "--now", "nodedeck-nic-tuning.service"], timeout=15)
        run_cmd(["systemctl", "restart", "systemd-journald"], timeout=15)
        if networkd_dropin_path:
            run_cmd(["networkctl", "reload"], timeout=10)
            run_cmd(["networkctl", "reconfigure", iface], timeout=10)
        _restart_singbox()
    except Exception as exc:
        if sb_tmp:
            with contextlib.suppress(FileNotFoundError):
                os.unlink(sb_tmp)
        rb_failures = []
        for target, snap in reversed(snapshots):
            with _rollback_step(rb_failures, os.path.basename(target)):
                if snap is None:
                    with contextlib.suppress(FileNotFoundError):
                        os.unlink(target)
                else:
                    shutil.copy2(snap, target)
        with _rollback_step(rb_failures, "回滚重载"):
            run_cmd(["sysctl", "--system"], timeout=15)
            run_cmd(["systemctl", "daemon-reload"], timeout=15)
            _restart_singbox()
        if rb_failures:
            raise RuntimeError(f"{exc}。回滚失败：{'、'.join(rb_failures)}。备份位于 {backup_dir}") from exc
        raise RuntimeError(f"{exc}（已自动回滚，备份位于 {backup_dir}）") from exc

    return {
        "ok": True,
        "backupDir": backup_dir,
        "restoreScript": restore_script,
        "applied": applied,
        "notes": notes,
        "inspection": _inspect_server_tuning(role),
    }


HANDLERS = {
    "ping": lambda _: {"pong": True},
    "overview": handle_overview,
    "users": handle_users,
    "mutate": handle_mutate,
    "audit": handle_audit,
    "close_conn": handle_close_conn,
    "kill_member_connections": handle_kill_member_connections,
    "logs": handle_logs,
    "ipcheck": handle_ipcheck,
    "sb_config": handle_sb_config,
    "sb_inbound": handle_sb_inbound_mutate,
    "service": handle_service,
    "clash_info": handle_clash_info,
    "ledger_manage": handle_ledger_manage,
    "history": handle_history,
    "probe_tcp_hop": handle_probe_tcp_hop,
    "route_trace": handle_route_trace,
    "packet_loss_test": handle_packet_loss_test,
    "wg_inspect": handle_wg_inspect,
    "telemetry_caps": handle_telemetry_caps,
    "telemetry_page": handle_telemetry_page,
    "probe_targets_get": handle_probe_targets_get,
    "targets_apply": handle_targets_apply,
    "cycle_traffic_apply": handle_cycle_traffic_apply,
    "probe_once": handle_probe_once,
    "deploy_v3": handle_deploy_v3,
    "server_tuning_inspect": handle_server_tuning_inspect,
    "server_tuning_apply": handle_server_tuning_apply,
}

import concurrent.futures

_STDOUT_LOCK = threading.Lock()
_POOL = concurrent.futures.ThreadPoolExecutor(max_workers=4)


def _emit_json(payload):
    line = json.dumps(payload, ensure_ascii=False) + "\n"
    with _STDOUT_LOCK:
        sys.stdout.write(line)
        sys.stdout.flush()


def _dispatch_rpc(raw_line):
    req_id = None
    try:
        msg = json.loads(raw_line)
        req_id = msg.get("id")
        op = msg.get("op")
        params = msg.get("params") or {}
        if op not in HANDLERS:
            raise ValueError(f"Unknown op: {op}")
        res = HANDLERS[op](params)
        _emit_json({"id": req_id, "ok": True, "result": res})
    except Exception as exc:
        _emit_json({"id": req_id, "ok": False, "error": str(exc)})


_emit_json({"ready": True})

_PENDING = []
for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    _PENDING = [f for f in _PENDING if not f.done()]
    _PENDING.append(_POOL.submit(_dispatch_rpc, raw))
for fut in _PENDING:
    fut.result()
_POOL.shutdown(wait=True)
