#!/usr/bin/env python3
# NODEDECK_TELEMETRY_SCHEMA=3
"""NodeDeck v3 Independent Telemetry & Tri-Carrier Probe Daemon (Python 3 stdlib only)."""
import calendar
import concurrent.futures
import copy
from contextlib import contextmanager
import datetime
import errno
import hashlib
import ipaddress
import json
import os
import math
import struct
import threading
import re
import select
import shutil
import signal
import socket
import subprocess
import sys
import time
import uuid

try:
    import fcntl
except ImportError:  # Windows offline regression harness; deployed daemons use POSIX flock.
    fcntl = None

SCHEMA_VERSION = 3
ROOT_DIR = os.environ.get("NODEDECK_DATA_DIR", "/var/lib/nodedeck")
V3_DIR = os.path.join(ROOT_DIR, "v3")
METRICS_V3_PATH = os.path.join(V3_DIR, "metrics_history.jsonl")
PROBE_V3_PATH = os.path.join(V3_DIR, "probe_history.jsonl")
MANIFEST_PATH = os.path.join(V3_DIR, "manifest.json")
CONTROL_PATH = os.path.join(V3_DIR, "control.json")
ACK_PATH = os.path.join(V3_DIR, "ack.json")
CYCLE_POLICY_PATH = os.path.join(V3_DIR, "cycle_policy.json")
CYCLE_TRAFFIC_PATH = os.path.join(V3_DIR, "cycle_traffic.json")
TARGETS_PATH = os.path.join(ROOT_DIR, "probe_targets.json")
POLICY_PATH = os.path.join(ROOT_DIR, "storage_policy.json")
LEGACY_METRICS_PATH = os.path.join(ROOT_DIR, "metrics_history.jsonl")
LEDGER_JSON_PATH = os.path.join(ROOT_DIR, "traffic_ledger.json")

SAMPLE_INTERVAL_SEC = 30
PRUNE_INTERVAL_SEC = 600
CYCLE_FLUSH_INTERVAL_SEC = 600
CYCLE_DEFAULT_RESET_DAY = 1
CYCLE_DEFAULT_TZ_OFFSET_MIN = 480
CYCLE_MAX_BYTES = 10_000_000_000_000_000
CYCLE_WRAP32_FLOOR = (1 << 32) - (1 << 29)
CYCLE_WRAP32_CEIL = 1 << 29
DEFAULT_RETENTION_DAYS = 7
ALLOWED_RETENTION_DAYS = (1, 3, 7, 14, 30)
MAX_DIR_BYTES = 4 * 1024 * 1024
LOW_DISK_FREE_BYTES = 512 * 1024 * 1024
LOW_DISK_USED_PCT = 92.0
RECOVER_DISK_FREE_BYTES = 768 * 1024 * 1024
RECOVER_DISK_USED_PCT = 90.0
MONTHLY_BUDGET_BYTES = 20_000_000
ACTIVE_BUDGET_CAP_BYTES = 18_900_000
TCP_V4_INTERVAL_SEC = 240
TCP_V6_INTERVAL_SEC = 300
ICMP_INTERVAL_SEC = 60
HIGH_FREQ_INTERVAL_SEC = 60
DNS_CACHE_TTL_SEC = 300
DNS_CACHE_MAX_ENTRIES = 128
DNS_MAX_CANDIDATES = 16
_ENDPOINT_SALT = os.urandom(16)  # Local to this daemon session, never written to disk.
_DNS_CACHE = {}
_DNS_CACHE_LOCK = threading.Lock()
DNS_TIMEOUT_SEC = 2.0
DNS_POLL_SEC = 0.05
DNS_MAX_WORKERS = 6
PROBE_DRAIN_TIMEOUT_SEC = 4.0
_DNS_SLOTS = threading.BoundedSemaphore(DNS_MAX_WORKERS)
_PROBE_CONTEXT = threading.local()
TCP_V4_EST_BYTES = 512
TCP_V6_EST_BYTES = 640
ICMP_EST_BYTES = 128
WG_PROBE_INTERVAL_SEC = 240
WG_PRIVATE_NETWORKS = tuple(ipaddress.ip_network(cidr) for cidr in ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"))
MAX_PAGE_ROWS = 512
MAX_PAGE_BYTES = 128 * 1024
PROBE_INTERFACE_PATTERN = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,14}\Z")
VIRTUAL_IFACE_PREFIXES = (
    "lo", "wg", "usvpswg", "tun", "tap", "docker", "veth", "br-", "virbr", "tailscale", "zt", "utun", "cni", "flannel",
)

CODE_OK = 0
CODE_TIMEOUT = 1
CODE_REFUSED = 2
CODE_UNREACHABLE = 3
CODE_DNS_ERROR = 4
CODE_DENIED = 5
CODE_UNSUPPORTED = 6
CODE_BUDGET_PAUSED = 7
CODE_SKIPPED = 8
CODE_PARSE_ERROR = 9
CODE_OK_SUB_MS = 10
CODE_LOCAL_ERROR = 11

RUNNING = True
RELOAD_DUE = False
CONTROL_DUE = False


def _stop_handler(_signum, _frame):
    global RUNNING
    RUNNING = False


def _reload_handler(_signum, _frame):
    global RELOAD_DUE
    RELOAD_DUE = True


def _control_handler(_signum, _frame):
    global CONTROL_DUE
    CONTROL_DUE = True


def atomic_write_json(path, obj, mode=0o600):
    os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
    tmp = f"{path}.tmp.{os.getpid()}"
    data = json.dumps(obj, ensure_ascii=False, separators=(",", ":")) + "\n"
    with open(tmp, "w", encoding="utf-8") as f:
        f.write(data)
        f.flush()
        try:
            os.fsync(f.fileno())
        except OSError:
            pass
    try:
        os.chmod(tmp, mode)
    except OSError:
        pass
    os.replace(tmp, path)


def is_globally_routable_ip(raw_ip, allow_demo=False):
    try:
        ip = ipaddress.ip_address(raw_ip)
    except ValueError:
        return False
    if isinstance(ip, ipaddress.IPv6Address):
        if ip.ipv4_mapped is not None:
            return False
        if allow_demo and ip in ipaddress.ip_network("2001:db8::/32"):
            return True
        if ip.is_unspecified or ip.is_loopback or ip.is_multicast or ip.is_link_local or ip.is_private:
            return False
        if ip not in ipaddress.ip_network("2000::/3"):
            return False
        for blocked in ("2001:0::/32", "2001:2::/48", "2001:db8::/32", "2002::/16"):
            if ip in ipaddress.ip_network(blocked):
                return False
        return True
    # IPv4
    if allow_demo:
        for doc_net in ("192.0.2.0/24", "198.51.100.0/24", "203.0.113.0/24"):
            if ip in ipaddress.ip_network(doc_net):
                return True
    o = ip.packed
    if (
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
    ):
        return False
    return True


def _probe_cancelled():
    event = getattr(_PROBE_CONTEXT, "cancel", None)
    return event is not None and event.is_set()


def _resolve_addresses(host):
    """Bound libc DNS without leaving non-daemon threads at process shutdown."""
    if not _DNS_SLOTS.acquire(blocking=False):
        return None
    done = threading.Event()
    answer = []

    def resolve():
        try:
            answer.extend(socket.getaddrinfo(host, None, proto=socket.IPPROTO_TCP))
        except OSError:
            pass
        finally:
            _DNS_SLOTS.release()
            done.set()

    threading.Thread(target=resolve, name="nodedeck-dns", daemon=True).start()
    # Event.wait is independent of the wall clock and supports cancelling a stale policy.
    for _ in range(int(math.ceil(DNS_TIMEOUT_SEC / DNS_POLL_SEC))):
        if _probe_cancelled():
            return None
        if done.wait(DNS_POLL_SEC):
            return answer
    return None


class _DnsPool:
    """Hold the current address until a network failure or the next validated DNS refresh."""
    def __init__(self, candidates):
        self.expires = time.monotonic() + DNS_CACHE_TTL_SEC
        self.candidates = candidates
        self.cursor = 0

    def select(self):
        ip, family = self.candidates[self.cursor % len(self.candidates)]
        return ip, family, CODE_OK, (self, self.cursor)


def _resolve_endpoint(host, allow_demo, egress_interface, route):
    h = str(host or "").strip()
    if not h or len(h) > 253:
        return None, None, CODE_DNS_ERROR, None
    try:
        ip = ipaddress.ip_address(h)
        if not is_globally_routable_ip(str(ip), allow_demo=allow_demo):
            return None, None, CODE_DENIED, None
        fam = socket.AF_INET6 if isinstance(ip, ipaddress.IPv6Address) else socket.AF_INET
        return str(ip), fam, CODE_OK, None
    except ValueError:
        pass
    key = (h.lower(), egress_interface, allow_demo, route)
    with _DNS_CACHE_LOCK:
        cached = _DNS_CACHE.get(key)
        if cached and time.monotonic() < cached.expires:
            return cached.select()
    infos = _resolve_addresses(h)
    if not infos:
        return None, None, CODE_DNS_ERROR, None
    v4, v6 = [], []
    for fam, _stype, _proto, _canon, sockaddr in infos:
        cand = sockaddr[0]
        # Check every answer, including duplicates and addresses beyond the pool limit.
        if not is_globally_routable_ip(cand, allow_demo=allow_demo):
            return None, None, CODE_DENIED, None
        group = v4 if fam == socket.AF_INET else v6
        if len(group) < DNS_MAX_CANDIDATES and (cand, fam) not in group:
            group.append((cand, fam))
    if not (v4 or v6) or _probe_cancelled():
        return None, None, CODE_DNS_ERROR, None
    with _DNS_CACHE_LOCK:
        # A concurrent lookup may have populated (and already advanced) this pool.
        cached = _DNS_CACHE.get(key)
        if cached and time.monotonic() < cached.expires:
            return cached.select()
        if key not in _DNS_CACHE and len(_DNS_CACHE) >= DNS_CACHE_MAX_ENTRIES:
            _DNS_CACHE.pop(min(_DNS_CACHE, key=lambda item: _DNS_CACHE[item].expires))
        pool = _DnsPool(v4 or v6)
        _DNS_CACHE[key] = pool
        return pool.select()


def resolve_safe_ip(host, allow_demo=False, egress_interface=None):
    return _resolve_endpoint(host, allow_demo, egress_interface, None)[:3]


def probe_interface_error(interface):
    """An explicit interface must exist; failures must never use the default route."""
    if interface is None or interface == "":
        return CODE_OK
    if not isinstance(interface, str) or not PROBE_INTERFACE_PATTERN.fullmatch(interface):
        return CODE_LOCAL_ERROR
    try:
        socket.if_nametoindex(interface)
    except PermissionError:
        return CODE_DENIED
    except (OSError, AttributeError):
        return CODE_LOCAL_ERROR
    return CODE_OK


def probe_tcping_ip(ip_str, family, port, timeout_ms, egress_interface=None):
    interface_error = probe_interface_error(egress_interface)
    if interface_error:
        return interface_error, None
    timeout_sec = max(0.2, min(2.0, float(timeout_ms) / 1000.0))
    sock = None
    try:
        sock = socket.socket(family, socket.SOCK_STREAM)
        if egress_interface:
            if not hasattr(socket, "SO_BINDTODEVICE"):
                return CODE_LOCAL_ERROR, None
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, egress_interface.encode("ascii") + b"\0")
        sock.setblocking(False)
        addr = (ip_str, int(port), 0, 0) if family == socket.AF_INET6 else (ip_str, int(port))
        t0 = time.monotonic_ns()
        rc = sock.connect_ex(addr)
        if rc == 0:
            elapsed_us = max(1, (time.monotonic_ns() - t0) // 1000)
            return CODE_OK, int(elapsed_us)
        if rc not in (errno.EINPROGRESS, errno.EWOULDBLOCK, 10035, 115):
            if rc in (errno.ECONNREFUSED, 10061, 111):
                return CODE_REFUSED, None
            if rc in (errno.ENETUNREACH, errno.EHOSTUNREACH, 10051, 10065):
                return CODE_UNREACHABLE, None
            return CODE_LOCAL_ERROR, None
        _, writable, _ = select.select([], [sock], [], timeout_sec)
        if not writable:
            return CODE_TIMEOUT, None
        so_err = sock.getsockopt(socket.SOL_SOCKET, socket.SO_ERROR)
        elapsed_us = max(1, (time.monotonic_ns() - t0) // 1000)
        if so_err == 0:
            return CODE_OK, int(elapsed_us)
        if so_err in (errno.ECONNREFUSED, 10061, 111):
            return CODE_REFUSED, None
        if so_err in (errno.ETIMEDOUT, 10060, 110):
            return CODE_TIMEOUT, None
        if so_err in (errno.ENETUNREACH, errno.EHOSTUNREACH, 10051, 10065):
            return CODE_UNREACHABLE, None
        return CODE_LOCAL_ERROR, None
    except PermissionError:
        return CODE_DENIED, None
    except OSError:
        return CODE_LOCAL_ERROR, None
    finally:
        if sock is not None:
            try:
                sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            except (OSError, AttributeError):
                pass
            try:
                sock.close()
            except OSError:
                pass


def probe_icmp_ip(ip_str, family, timeout_ms, egress_interface=None):
    interface_error = probe_interface_error(egress_interface)
    if interface_error:
        return interface_error, None
    ping_bin = shutil.which("ping")
    if not ping_bin:
        return CODE_UNSUPPORTED, None
    timeout_sec = max(1, int((int(timeout_ms) + 999) // 1000))
    cmd = [ping_bin, "-n", "-c", "1", "-s", "16", "-W", str(timeout_sec)]
    if family == socket.AF_INET6:
        cmd.append("-6")
    else:
        cmd.append("-4")
    if egress_interface:
        cmd.extend(["-I", egress_interface])
    cmd.append(ip_str)
    env = dict(os.environ)
    env["LC_ALL"] = "C"
    try:
        proc = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            timeout=timeout_sec + 1.5,
            env=env,
        )
    except subprocess.TimeoutExpired:
        return CODE_TIMEOUT, None
    except PermissionError:
        return CODE_DENIED, None
    except OSError:
        return CODE_UNSUPPORTED, None
    out = (proc.stdout or "") + "\n" + (proc.stderr or "")
    low = out.lower()
    if "operation not permitted" in low or "permission denied" in low:
        return CODE_DENIED, None
    if "network is unreachable" in low or "host unreachable" in low:
        return CODE_UNREACHABLE, None
    if egress_interface and proc.returncode > 1:
        return CODE_LOCAL_ERROR, None
    m = re.search(r"time[=<]\s*([0-9]+(?:\.[0-9]+)?)\s*ms", out)
    if proc.returncode == 0:
        if "time<" in low:
            return CODE_OK_SUB_MS, 500
        if m:
            return CODE_OK, max(1, int(round(float(m.group(1)) * 1000.0)))
        return CODE_PARSE_ERROR, None
    return CODE_TIMEOUT, None


def execute_single_probe(target, allow_demo=False, egress_interface=None):
    if _probe_cancelled():
        return CODE_LOCAL_ERROR, None, "unknown"
    interface_error = probe_interface_error(egress_interface)
    if interface_error:
        return interface_error, None, "unknown"
    host = target.get("host", "")
    proto = target.get("proto", "tcping")
    port = target.get("port")
    timeout_ms = int(target.get("timeoutMs", 1000) or 1000)
    if proto != "icmp" and (not isinstance(port, int) or isinstance(port, bool) or not 1 <= port <= 65535):
        return CODE_LOCAL_ERROR, None, "unknown"
    route = ("icmp", None) if proto == "icmp" else ("tcping", port)
    ip_str, fam, rc, selection = _resolve_endpoint(host, allow_demo, egress_interface, route)
    if rc != CODE_OK or ip_str is None:
        return rc, None, "unknown"
    fam_str = "v6" if fam == socket.AF_INET6 else "v4"
    if _probe_cancelled():
        return CODE_LOCAL_ERROR, None, fam_str
    if selection is not None:
        _PROBE_CONTEXT.endpoint = hashlib.blake2s(ip_str.encode(), key=_ENDPOINT_SALT, digest_size=6).hexdigest()
    if proto == "icmp":
        code, rtt_us = probe_icmp_ip(ip_str, fam, timeout_ms, egress_interface)
    else:
        code, rtt_us = probe_tcping_ip(ip_str, fam, port, timeout_ms, egress_interface)
    # Preserve the attempted result and cost. Only the next scheduled round can switch.
    if selection is not None and code in (CODE_TIMEOUT, CODE_UNREACHABLE, CODE_REFUSED):
        pool, cursor = selection
        with _DNS_CACHE_LOCK:
            if not _probe_cancelled() and pool.cursor == cursor and len(pool.candidates) > 1:
                pool.cursor += 1
    return code, rtt_us, fam_str


def read_snmp_tcp(path="/proc/net/snmp"):
    """按列名映射读取 /proc/net/snmp 的 Tcp OutSegs / RetransSegs，抵抗内核列重排。"""
    try:
        with open(path, "r", encoding="utf-8", errors="ignore") as f:
            lines = f.read().splitlines()
    except OSError:
        return None
    header = None
    for line in lines:
        if not line.startswith("Tcp:"):
            continue
        parts = line.split()
        if header is None:
            header = parts[1:]
        else:
            vals = parts[1:]
            if len(vals) != len(header):
                return None
            mapping = {}
            for k, v in zip(header, vals):
                if k in mapping:
                    return None
                try:
                    mapping[k] = int(v)
                except ValueError:
                    return None
            if "OutSegs" in mapping and "RetransSegs" in mapping:
                return {"outSegs": mapping["OutSegs"], "retransSegs": mapping["RetransSegs"]}
            return None
    return None


def read_default_iface(route_path="/proc/net/route"):
    try:
        with open(route_path, "r", encoding="utf-8", errors="ignore") as f:
            for idx, line in enumerate(f):
                if idx == 0:
                    continue
                cols = line.strip().split()
                if (len(cols) >= 3 and cols[1] == "00000000"
                        and not cols[0].startswith(VIRTUAL_IFACE_PREFIXES)):
                    return cols[0]
    except OSError:
        pass
    return None


def read_net_dev(dev_path="/proc/net/dev", preferred_iface=None):
    """按冒号分割并严格索引读取 /proc/net/dev，区分单向包与丢弃计数。"""
    if not isinstance(dev_path, str):
        dev_path = "/proc/net/dev"
    try:
        with open(dev_path, "r", encoding="utf-8", errors="ignore") as f:
            lines = f.read().splitlines()
    except OSError:
        return None
    parsed = {}
    for line in lines[2:]:
        if ":" not in line:
            continue
        name, rest = line.split(":", 1)
        iface = name.strip()
        cols = rest.split()
        if len(cols) < 12:
            continue
        try:
            nums = [int(cols[i]) for i in range(12)]
        except ValueError:
            continue
        parsed[iface] = {
            "iface": iface,
            "rxBytes": nums[0],
            "rxPackets": nums[1],
            "rxErrs": nums[2],
            "rxDrops": nums[3],
            "txBytes": nums[8],
            "txPackets": nums[9],
            "txErrs": nums[10],
            "txDrops": nums[11],
        }
    if (preferred_iface and preferred_iface in parsed
            and not preferred_iface.startswith(VIRTUAL_IFACE_PREFIXES)):
        chosen = parsed[preferred_iface]
    else:
        def_if = read_default_iface()
        if def_if and def_if in parsed and not def_if.startswith(VIRTUAL_IFACE_PREFIXES):
            chosen = parsed[def_if]
        else:
            candidates = [
                v for k, v in parsed.items()
                if not any(k.startswith(p) for p in VIRTUAL_IFACE_PREFIXES)
            ]
            if not candidates:
                return None
            candidates.sort(key=lambda x: x["rxBytes"] + x["txBytes"], reverse=True)
            chosen = candidates[0]
    ifindex = 0
    try:
        with open(f"/sys/class/net/{chosen['iface']}/ifindex", "r", encoding="utf-8") as f:
            ifindex = int(f.read().strip())
    except (OSError, ValueError):
        pass
    chosen["ifindex"] = ifindex
    return chosen


def read_cpu_jiffies(stat_path="/proc/stat"):
    try:
        with open(stat_path, "r", encoding="utf-8") as f:
            first = f.readline().split()
        if len(first) >= 5 and first[0] == "cpu":
            nums = [int(x) for x in first[1:9]]
            idle = nums[3] + (nums[4] if len(nums) > 4 else 0)
            total = sum(nums)
            return total, idle
    except (OSError, ValueError):
        pass
    return None


def read_mem_pct(meminfo_path="/proc/meminfo"):
    try:
        vals = {}
        with open(meminfo_path, "r", encoding="utf-8") as f:
            for line in f:
                if ":" in line:
                    k, v = line.split(":", 1)
                    parts = v.strip().split()
                    if parts:
                        vals[k.strip()] = int(parts[0])
        total = vals.get("MemTotal", 0)
        avail = vals.get("MemAvailable", vals.get("MemFree", 0))
        if total > 0:
            return round(max(0.0, min(100.0, (total - avail) * 100.0 / total)), 1)
    except (OSError, ValueError):
        pass
    return None


def read_disk_stats(path=None):
    target = path or ROOT_DIR
    try:
        os.makedirs(target, mode=0o700, exist_ok=True)
        st = os.statvfs(target)
        total = st.f_blocks * st.f_frsize
        free = st.f_bavail * st.f_frsize
        used = max(0, total - st.f_bfree * st.f_frsize)
        used_pct = round(used * 100.0 / total, 1) if total > 0 else None
        readonly = bool(st.f_flag & getattr(os, "ST_RDONLY", 1))
        return {
            "total": total,
            "used": used,
            "free": free,
            "usedPct": used_pct,
            "readonly": readonly,
        }
    except OSError:
        return None


def compute_dir_bytes(root_dir):
    seen_inodes = set()
    total = 0
    for base, _dirs, files in os.walk(root_dir):
        for name in files:
            p = os.path.join(base, name)
            try:
                st = os.lstat(p)
                if not os.path.isfile(p) or os.path.islink(p):
                    continue
                key = (st.st_dev, st.st_ino)
                if key in seen_inodes:
                    continue
                seen_inodes.add(key)
                total += st.st_size
            except OSError:
                continue
    return total


def load_policy():
    policy = {
        "retentionDays": DEFAULT_RETENTION_DAYS,
        "maxBytes": MAX_DIR_BYTES,
        "lastPruneAt": 0,
        "lowDiskGuard": False,
    }
    if os.path.isfile(POLICY_PATH):
        try:
            with open(POLICY_PATH, "r", encoding="utf-8") as f:
                raw = json.load(f)
            if isinstance(raw, dict):
                rd = int(raw.get("retentionDays", DEFAULT_RETENTION_DAYS) or DEFAULT_RETENTION_DAYS)
                if rd in ALLOWED_RETENTION_DAYS:
                    policy["retentionDays"] = rd
                mb = int(raw.get("maxBytes", MAX_DIR_BYTES) or MAX_DIR_BYTES)
                if 262144 <= mb <= 8 * 1024 * 1024:
                    policy["maxBytes"] = min(mb, MAX_DIR_BYTES)
                policy["lastPruneAt"] = int(raw.get("lastPruneAt", 0) or 0)
                policy["lowDiskGuard"] = bool(raw.get("lowDiskGuard", False))
        except Exception:
            pass
    return policy


def load_targets():
    if not os.path.isfile(TARGETS_PATH):
        return None
    try:
        if os.path.islink(TARGETS_PATH) or os.path.getsize(TARGETS_PATH) > 16 * 1024:
            return None
        with open(TARGETS_PATH, "r", encoding="utf-8") as f:
            raw = json.load(f)
        if isinstance(raw, dict):
            return raw
    except Exception:
        pass
    return None


def _clamp_reset_day(value):
    if isinstance(value, bool):
        return CYCLE_DEFAULT_RESET_DAY
    try:
        day = int(value)
    except (TypeError, ValueError):
        return CYCLE_DEFAULT_RESET_DAY
    return max(1, min(31, day))


def _clamp_tz_offset(value):
    if isinstance(value, bool):
        return CYCLE_DEFAULT_TZ_OFFSET_MIN
    try:
        mins = int(value)
    except (TypeError, ValueError):
        return CYCLE_DEFAULT_TZ_OFFSET_MIN
    return max(-720, min(840, mins))


def compute_cycle_key(now_sec, reset_day=CYCLE_DEFAULT_RESET_DAY, tz_offset_min=CYCLE_DEFAULT_TZ_OFFSET_MIN):
    """按固定时区与短月截断计算当前账期起始日 YYYY-MM-DD（如 31 号在 2 月按 28/29 日重置）。"""
    day = _clamp_reset_day(reset_day)
    tz = datetime.timezone(datetime.timedelta(minutes=_clamp_tz_offset(tz_offset_min)))
    dt = datetime.datetime.fromtimestamp(max(0, int(now_sec)), tz)
    eff_day = min(day, calendar.monthrange(dt.year, dt.month)[1])
    if dt.day >= eff_day:
        sy, sm, sd = dt.year, dt.month, eff_day
    else:
        sy, sm = (dt.year - 1, 12) if dt.month == 1 else (dt.year, dt.month - 1)
        sd = min(day, calendar.monthrange(sy, sm)[1])
    return f"{sy:04d}-{sm:02d}-{sd:02d}"


def calc_cycle_delta(prev_raw, cur_raw):
    """网卡累计字节差值：兼容正常递增、32 位计数回绕与重启归零续算。"""
    if prev_raw is None or cur_raw is None or prev_raw < 0 or cur_raw < 0:
        return 0
    if cur_raw >= prev_raw:
        return cur_raw - prev_raw
    if CYCLE_WRAP32_FLOOR <= prev_raw < (1 << 32) and cur_raw < CYCLE_WRAP32_CEIL:
        return ((1 << 32) - prev_raw) + cur_raw
    return cur_raw


def load_cycle_policy(path=None):
    policy = {
        "resetDay": CYCLE_DEFAULT_RESET_DAY,
        "tzOffsetMin": CYCLE_DEFAULT_TZ_OFFSET_MIN,
        "calibration": None,
        "configured": False,
    }
    target = path or CYCLE_POLICY_PATH
    if not os.path.isfile(target) or os.path.islink(target):
        return policy
    try:
        if os.path.getsize(target) > 4096:
            return policy
        with open(target, "r", encoding="utf-8") as f:
            raw = json.load(f)
        if not isinstance(raw, dict):
            return policy
        policy["configured"] = True
        if raw.get("resetDay") is not None:
            policy["resetDay"] = _clamp_reset_day(raw.get("resetDay"))
        if raw.get("tzOffsetMin") is not None:
            policy["tzOffsetMin"] = _clamp_tz_offset(raw.get("tzOffsetMin"))
        cal = raw.get("calibration")
        if isinstance(cal, dict):
            cal_id = cal.get("id")
            rx = cal.get("rxBytes")
            tx = cal.get("txBytes")
            if (
                isinstance(cal_id, str)
                and re.fullmatch(r"[A-Za-z0-9_-]{1,64}", cal_id)
                and isinstance(rx, int) and not isinstance(rx, bool) and 0 <= rx <= CYCLE_MAX_BYTES
                and isinstance(tx, int) and not isinstance(tx, bool) and 0 <= tx <= CYCLE_MAX_BYTES
            ):
                policy["calibration"] = {"id": cal_id, "rxBytes": rx, "txBytes": tx}
    except Exception:
        pass
    return policy


def seed_cycle_from_vnstat(iface, cycle_key):
    """若机器已安装 vnstat，按日累加 cycle_key 起至今的历史流量，避免冷启或切账单日丢历史。"""
    if not iface or not PROBE_INTERFACE_PATTERN.fullmatch(str(iface)) or not shutil.which("vnstat"):
        return None
    if not isinstance(cycle_key, str) or not re.fullmatch(r"\d{4}-\d{2}-\d{2}", cycle_key):
        return None
    try:
        proc = subprocess.run(
            ["vnstat", "-i", str(iface), "--json", "d"],
            capture_output=True,
            text=True,
            timeout=3,
        )
        if proc.returncode != 0 or not proc.stdout:
            return None
        data = json.loads(proc.stdout)
        days = data["interfaces"][0]["traffic"]["day"]
        if not isinstance(days, list) or not days:
            return None
        sum_rx = 0
        sum_tx = 0
        matched = False
        for entry in days:
            d = entry.get("date") or {}
            ymd = f"{int(d['year']):04d}-{int(d['month']):02d}-{int(d['day']):02d}"
            if ymd >= cycle_key:
                rx = int(entry.get("rx", 0) or 0)
                tx = int(entry.get("tx", 0) or 0)
                if rx >= 0 and tx >= 0:
                    sum_rx += rx
                    sum_tx += tx
                    matched = True
        if matched:
            return sum_rx, sum_tx
        return 0, 0
    except Exception:
        return None


def load_cycle_traffic(path=None):
    target = path or CYCLE_TRAFFIC_PATH
    if not os.path.isfile(target) or os.path.islink(target):
        return None
    try:
        if os.path.getsize(target) > 8192:
            return None
        with open(target, "r", encoding="utf-8") as f:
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
        return {
            "version": 1,
            "cycleKey": cycle_key,
            "resetDay": _clamp_reset_day(raw.get("resetDay")),
            "tzOffsetMin": _clamp_tz_offset(raw.get("tzOffsetMin")),
            "configured": bool(raw.get("configured", False)),
            "seededFrom": raw.get("seededFrom") if raw.get("seededFrom") in ("vnstat", "calibration", "zero") else "zero",
            "iface": raw.get("iface") if isinstance(raw.get("iface"), str) else None,
            "ifindex": int(raw.get("ifindex", 0) or 0),
            "rxBytes": rx,
            "txBytes": tx,
            "lastRawRx": raw.get("lastRawRx") if isinstance(raw.get("lastRawRx"), int) and not isinstance(raw.get("lastRawRx"), bool) and raw.get("lastRawRx") >= 0 else None,
            "lastRawTx": raw.get("lastRawTx") if isinstance(raw.get("lastRawTx"), int) and not isinstance(raw.get("lastRawTx"), bool) and raw.get("lastRawTx") >= 0 else None,
            "lastCalibrationId": raw.get("lastCalibrationId") if isinstance(raw.get("lastCalibrationId"), str) else None,
            "calibratedAt": raw.get("calibratedAt") if isinstance(raw.get("calibratedAt"), int) and not isinstance(raw.get("calibratedAt"), bool) else None,
            "updatedAt": int(raw.get("updatedAt", 0) or 0),
        }
    except Exception:
        return None


def advance_cycle_traffic(state, cur_net, now_sec, policy=None, vnstat_seeder=None):
    """纯状态推进函数：返回 (next_state, dirty, must_flush)。"""
    pol = policy if isinstance(policy, dict) else {
        "resetDay": CYCLE_DEFAULT_RESET_DAY,
        "tzOffsetMin": CYCLE_DEFAULT_TZ_OFFSET_MIN,
        "calibration": None,
        "configured": False,
    }
    reset_day = _clamp_reset_day(pol.get("resetDay"))
    tz_offset = _clamp_tz_offset(pol.get("tzOffsetMin"))
    configured = bool(pol.get("configured", False))
    now_i = max(0, int(now_sec))
    cycle_key = compute_cycle_key(now_i, reset_day, tz_offset)

    cur_iface = cur_net.get("iface") if isinstance(cur_net, dict) else None
    cur_ifindex = int(cur_net.get("ifindex", 0) or 0) if isinstance(cur_net, dict) else 0
    cur_rx = int(cur_net["rxBytes"]) if isinstance(cur_net, dict) and isinstance(cur_net.get("rxBytes"), int) and cur_net["rxBytes"] >= 0 else None
    cur_tx = int(cur_net["txBytes"]) if isinstance(cur_net, dict) and isinstance(cur_net.get("txBytes"), int) and cur_net["txBytes"] >= 0 else None

    def _try_seed(target_cycle):
        if vnstat_seeder is None or not cur_iface:
            return None
        try:
            res = vnstat_seeder(cur_iface, target_cycle)
            if isinstance(res, tuple) and len(res) == 2 and res[0] >= 0 and res[1] >= 0:
                return int(res[0]), int(res[1])
        except Exception:
            pass
        return None

    must_flush = False
    dirty = False
    fresh_init = state is None
    if fresh_init:
        seeded = _try_seed(cycle_key)
        nxt = {
            "version": 1,
            "cycleKey": cycle_key,
            "resetDay": reset_day,
            "tzOffsetMin": tz_offset,
            "configured": configured,
            "seededFrom": "vnstat" if seeded is not None else "zero",
            "iface": cur_iface,
            "ifindex": cur_ifindex,
            "rxBytes": seeded[0] if seeded is not None else 0,
            "txBytes": seeded[1] if seeded is not None else 0,
            "lastRawRx": cur_rx,
            "lastRawTx": cur_tx,
            "lastCalibrationId": None,
            "calibratedAt": None,
            "updatedAt": now_i,
        }
        must_flush = True
        dirty = True
    else:
        nxt = dict(state)
        nxt.setdefault("configured", False)
        nxt.setdefault("seededFrom", "zero")

    cal = pol.get("calibration")
    if (
        isinstance(cal, dict)
        and isinstance(cal.get("id"), str)
        and cal["id"]
        and cal["id"] != nxt.get("lastCalibrationId")
    ):
        nxt["cycleKey"] = cycle_key
        nxt["resetDay"] = reset_day
        nxt["tzOffsetMin"] = tz_offset
        nxt["configured"] = configured
        nxt["seededFrom"] = "calibration"
        nxt["rxBytes"] = int(cal["rxBytes"])
        nxt["txBytes"] = int(cal["txBytes"])
        nxt["lastCalibrationId"] = cal["id"]
        nxt["calibratedAt"] = now_i
        if cur_iface is not None and cur_rx is not None and cur_tx is not None:
            nxt["iface"] = cur_iface
            nxt["ifindex"] = cur_ifindex
            nxt["lastRawRx"] = cur_rx
            nxt["lastRawTx"] = cur_tx
        nxt["updatedAt"] = now_i
        return nxt, True, True

    reset_changed = (
        nxt.get("resetDay") != reset_day
        or nxt.get("tzOffsetMin") != tz_offset
        or bool(nxt.get("configured", False)) != configured
    )
    if reset_changed:
        nxt["resetDay"] = reset_day
        nxt["tzOffsetMin"] = tz_offset
        nxt["configured"] = configured
        must_flush = True
        dirty = True

    rolled = False
    reseeded = False
    if reset_changed and nxt.get("calibratedAt") is None:
        # 首次下发或调整账单日时，若未经过人工校准，优先按新账期起点从 vnstat 无损回填历史流量
        seeded = _try_seed(cycle_key)
        if seeded is not None:
            nxt["cycleKey"] = cycle_key
            nxt["rxBytes"] = seeded[0]
            nxt["txBytes"] = seeded[1]
            nxt["seededFrom"] = "vnstat"
            reseeded = True
            must_flush = True
            dirty = True
    elif not fresh_init and nxt.get("seededFrom") == "zero" and nxt.get("calibratedAt") is None and not nxt.get("configured"):
        # 自动修复升级前遗留的未配置零起步文件
        seeded = _try_seed(cycle_key)
        if seeded is not None and (seeded[0] > nxt.get("rxBytes", 0) or seeded[1] > nxt.get("txBytes", 0)):
            nxt["cycleKey"] = cycle_key
            nxt["rxBytes"] = seeded[0]
            nxt["txBytes"] = seeded[1]
            nxt["seededFrom"] = "vnstat"
            reseeded = True
            must_flush = True
            dirty = True

    if not reseeded and cycle_key > str(nxt.get("cycleKey") or ""):
        nxt["cycleKey"] = cycle_key
        nxt["rxBytes"] = 0
        nxt["txBytes"] = 0
        nxt["calibratedAt"] = None
        nxt["seededFrom"] = "zero"
        rolled = True
        must_flush = True
        dirty = True
    elif not reseeded and reset_changed and cycle_key != str(nxt.get("cycleKey") or ""):
        nxt["cycleKey"] = cycle_key
        must_flush = True
        dirty = True

    if cur_iface is not None and cur_rx is not None and cur_tx is not None:
        same_iface = nxt.get("iface") == cur_iface and nxt.get("ifindex") == cur_ifindex
        if same_iface and nxt.get("lastRawRx") is not None and nxt.get("lastRawTx") is not None:
            drx = calc_cycle_delta(nxt["lastRawRx"], cur_rx)
            dtx = calc_cycle_delta(nxt["lastRawTx"], cur_tx)
            if not rolled and not reseeded:
                nxt["rxBytes"] = int(nxt["rxBytes"]) + drx
                nxt["txBytes"] = int(nxt["txBytes"]) + dtx
            if drx > 0 or dtx > 0 or cur_rx != nxt["lastRawRx"] or cur_tx != nxt["lastRawTx"]:
                dirty = True
            if cur_rx < nxt["lastRawRx"] or cur_tx < nxt["lastRawTx"]:
                must_flush = True
        else:
            if nxt.get("iface") != cur_iface or nxt.get("ifindex") != cur_ifindex:
                must_flush = True
            nxt["iface"] = cur_iface
            nxt["ifindex"] = cur_ifindex
            dirty = True
        nxt["lastRawRx"] = cur_rx
        nxt["lastRawTx"] = cur_tx

    if dirty or must_flush:
        nxt["updatedAt"] = now_i
    return nxt, dirty, must_flush


def load_or_init_manifest():
    if os.path.isfile(MANIFEST_PATH):
        try:
            with open(MANIFEST_PATH, "r", encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict) and data.get("schema") == SCHEMA_VERSION:
                return data
        except Exception:
            pass
    now = int(time.time())
    return {
        "schema": SCHEMA_VERSION,
        "installationId": f"inst-{uuid.uuid4().hex[:12]}",
        "epoch": 1,
        "metricsSeq": 0,
        "probeSeq": 0,
        "heartbeatAt": now,
        "appliedRevision": None,
        "budgetUsedBytes": 0,
        "budgetResetAt": now + 31 * 86400,
        "lowDiskGuard": False,
        "recoverOkCount": 0,
        "effectiveIntervalMs": {"ct": None, "cu": None, "cm": None},
        "nextDueAtMs": {"ct": None, "cu": None, "cm": None},
    }


def prune_jsonl_file(path, cutoff_sec, max_bytes_for_file):
    if not os.path.isfile(path):
        return
    kept = []
    try:
        with open(path, "r", encoding="utf-8", errors="ignore") as f:
            for line in f:
                s = line.strip()
                if not s:
                    continue
                try:
                    rec = json.loads(s)
                    ts = int(rec.get("t", 0) or 0)
                except Exception:
                    continue
                if ts >= cutoff_sec:
                    kept.append(s)
    except OSError:
        return
    # 若超出本流配额，从最旧完整记录开始裁剪，绝不删账本
    total_b = sum(len(x.encode("utf-8")) + 1 for x in kept)
    start_idx = 0
    while total_b > max_bytes_for_file and start_idx < len(kept):
        total_b -= len(kept[start_idx].encode("utf-8")) + 1
        start_idx += 1
    kept = kept[start_idx:]
    tmp = f"{path}.tmp.{os.getpid()}"
    with open(tmp, "w", encoding="utf-8") as f:
        if kept:
            f.write("\n".join(kept) + "\n")
        f.flush()
        try:
            os.fsync(f.fileno())
        except OSError:
            pass
    try:
        os.chmod(tmp, 0o600)
    except OSError:
        pass
    os.replace(tmp, path)


@contextmanager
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


@contextmanager
def history_lock(blocking=True):
    # Shared with remote_agent.py's fallback so truncation cannot split an appended JSON row.
    lock_path = os.path.join(V3_DIR, ".history.lock")
    if os.path.islink(lock_path):
        raise OSError("history lock must be a regular file")
    with directory_guard(os.path.join(V3_DIR, ".history.guard"), 1.2 if blocking else 0), \
            open(lock_path, "a+b") as lock_file:
        if fcntl is not None:
            operation = fcntl.LOCK_EX | (0 if blocking else fcntl.LOCK_NB)
            fcntl.flock(lock_file.fileno(), operation)
        yield


def append_history(path, record):
    with history_lock():
        with open(path, "a", encoding="utf-8") as history:
            history.write(json.dumps(record, separators=(",", ":")) + "\n")


def enforce_quota_and_retention(policy):
    with history_lock():
        _enforce_quota_and_retention(policy)


def _enforce_quota_and_retention(policy):
    now_sec = int(time.time())
    cutoff = now_sec - max(1, int(policy["retentionDays"])) * 86400
    ledger_bytes = os.path.getsize(LEDGER_JSON_PATH) if os.path.isfile(LEDGER_JSON_PATH) else 0
    reserve = 256 * 1024 + ledger_bytes
    avail = max(128 * 1024, int(policy["maxBytes"]) - reserve)
    metrics_budget = int(avail * 0.62)
    probe_budget = max(64 * 1024, avail - metrics_budget)
    prune_jsonl_file(METRICS_V3_PATH, cutoff, metrics_budget)
    prune_jsonl_file(PROBE_V3_PATH, cutoff, probe_budget)


def process_control(manifest):
    """C7: serialize rotation against the RPC caller's no-ack fallback."""
    if not os.path.isfile(CONTROL_PATH) or os.path.islink(CONTROL_PATH):
        return False
    try:
        with history_lock(blocking=False):
            return _apply_control(manifest)
    except OSError:
        return False


def _apply_control(manifest):
    """Only called by the daemon's single writer while the history lock is held."""
    try:
        if os.path.getsize(CONTROL_PATH) > 4096:
            return False
        with open(CONTROL_PATH, "r", encoding="utf-8") as control_file:
            request = json.load(control_file)
        req_id = request.get("reqId")
        action = request.get("action")
        expires_at = request.get("expiresAt")
        if (not isinstance(req_id, str) or not re.fullmatch(r"[A-Za-z0-9_-]{1,128}", req_id)
                or action not in ("rotate_metrics", "rotate_probes", "rotate_all", "reload_policy")
                or not isinstance(expires_at, (int, float)) or isinstance(expires_at, bool)):
            return False
        # Never consume a request after the caller's no-ack fallback has started.
        if not time.time() < expires_at:
            return False
        if manifest.get("lastControlReqId") == req_id:
            return True
        paths = {
            "rotate_metrics": (METRICS_V3_PATH,),
            "rotate_probes": (PROBE_V3_PATH,),
            "rotate_all": (METRICS_V3_PATH, PROBE_V3_PATH),
            "reload_policy": (),
        }[action]
        if any(os.path.islink(path) or os.path.islink(path + ".bak") for path in paths):
            raise OSError("history path must be a regular file")
        for path in paths:
            if os.path.isfile(path):
                os.replace(path, path + ".bak")
            # No persistent handle survives this block; later appends open the new inode.
            with open(path, "w", encoding="utf-8") as history:
                history.flush()
                os.fsync(history.fileno())
            os.chmod(path, 0o600)
        if action == "reload_policy":
            _enforce_quota_and_retention(load_policy())
        manifest["lastControlReqId"] = req_id
        atomic_write_json(MANIFEST_PATH, manifest)
        atomic_write_json(ACK_PATH, {"reqId": req_id, "ts": time.time(), "applied": True})
        return True
    except (OSError, ValueError, TypeError, AttributeError):
        return False


def next_sample_slot(now_sec):
    """B10: use wall-clock UTC boundaries instead of accumulating monotonic drift."""
    return (int(now_sec // SAMPLE_INTERVAL_SEC) + 1) * SAMPLE_INTERVAL_SEC


_ON_IDLE_WAIT = None


def wait_for_sample_slot(manifest, slot_sec):
    global RELOAD_DUE, CONTROL_DUE
    while RUNNING and time.time() < slot_sec:
        if RELOAD_DUE:
            RELOAD_DUE = False
            return True
        # Also poll the control file so control remains usable without a supervisor signal.
        if CONTROL_DUE or os.path.isfile(CONTROL_PATH):
            process_control(manifest)
        CONTROL_DUE = False
        if _ON_IDLE_WAIT is not None:
            _ON_IDLE_WAIT()
        time.sleep(min(0.1, max(0.001, slot_sec - time.time())))
    return False


def read_paged_stream(stream, from_sec, to_sec, cursor_offset=0, max_rows=MAX_PAGE_ROWS):
    """有界分页读取 v3 或兼容 v2 JSONL（不作 360 点预抽样，保留全部峰值与事件）。"""
    max_rows = max(1, min(MAX_PAGE_ROWS, int(max_rows)))
    files = []
    if stream == "metrics":
        if os.path.isfile(METRICS_V3_PATH):
            files.append(("v3", METRICS_V3_PATH))
        elif os.path.isfile(LEGACY_METRICS_PATH):
            files.append(("v2", LEGACY_METRICS_PATH))
    elif stream == "probe":
        if os.path.isfile(PROBE_V3_PATH):
            files.append(("v3", PROBE_V3_PATH))
    rows = []
    used_bytes = 0
    next_cursor = None
    complete = True
    line_idx = 0
    for fmt, path in files:
        try:
            with open(path, "r", encoding="utf-8", errors="ignore") as f:
                for raw in f:
                    if line_idx < cursor_offset:
                        line_idx += 1
                        continue
                    s = raw.strip()
                    line_idx += 1
                    if not s:
                        continue
                    try:
                        rec = json.loads(s)
                    except Exception:
                        continue
                    ts = int(rec.get("t", 0) or 0)
                    if ts < from_sec or ts > to_sec:
                        continue
                    if fmt == "v2":
                        rec["_fmt"] = "v2"
                    row_b = len(s.encode("utf-8"))
                    if len(rows) >= max_rows or (used_bytes + row_b > MAX_PAGE_BYTES and rows):
                        next_cursor = str(line_idx - 1)
                        complete = False
                        break
                    rows.append(rec)
                    used_bytes += row_b
        except OSError:
            pass
    return {
        "schema": SCHEMA_VERSION,
        "serverNowMs": int(time.time() * 1000),
        "rows": rows,
        "nextCursor": next_cursor,
        "complete": complete,
    }


def run_trial_batch(payload):
    """3.5 秒硬截止 5 轮并发即时试测（三网并行互不拖累），不写入持久化历史。"""
    candidates = payload.get("candidates") or {}
    allow_demo = bool(payload.get("allowDemo", False))
    egress_interface = payload.get("egressInterface")
    rounds = 5
    deadline_ms = int(payload.get("deadlineMs", 3500) or 3500)
    t_start = time.monotonic()
    deadline = t_start + max(0.8, min(4.0, deadline_ms / 1000.0))

    def _run_one(carrier, target):
        attempts = []
        completed = 0
        for r in range(rounds):
            remain = deadline - time.monotonic()
            if remain < 0.2:
                break
            t_req = dict(target)
            t_req["timeoutMs"] = min(int(target.get("timeoutMs", 850) or 850), max(200, int(remain * 1000)))
            code, rtt_us, fam = execute_single_probe(t_req, allow_demo=allow_demo, egress_interface=egress_interface)
            completed += 1
            attempts.append({
                "seq": r + 1,
                "tMs": int(time.time() * 1000),
                "code": code,
                "rttUs": rtt_us,
                "family": fam,
            })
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
            futs = [pool.submit(_run_one, c, t) for c, t in tasks]
            for fut in futs:
                c, res = fut.result()
                results[c] = res
    return {
        "startedAtMs": int(time.time() * 1000),
        "rounds": rounds,
        "results": results,
        "partial": any(v["partial"] for v in results.values()),
    }


def build_caps_snapshot():
    manifest = load_or_init_manifest()
    disk = read_disk_stats()
    methods = ["tcping"]
    if shutil.which("ping"):
        methods.append("icmp")
    sup = "none"
    if os.path.isdir("/run/systemd/system") and shutil.which("systemctl"):
        sup = "systemd"
    elif shutil.which("rc-service"):
        sup = "openrc"
    used_bytes = compute_dir_bytes(ROOT_DIR) if os.path.isdir(ROOT_DIR) else 0
    return {
        "schema": SCHEMA_VERSION,
        "installationId": manifest.get("installationId"),
        "transport": "pythonRpc",
        "supervisor": sup,
        "methods": methods,
        "features": ["telemetry30s", "triProbe", "kernelSnmp", "pagedHistory", "quota4MiB", "controlRotate", "carrierSeq", "dualProtocol"],
        "lastHeartbeatAtMs": int(manifest.get("heartbeatAt", 0) or 0) * 1000,
        "appliedRevision": manifest.get("appliedRevision"),
        "effectiveIntervalMs": manifest.get("effectiveIntervalMs", {"ct": None, "cu": None, "cm": None}),
        "nextDueAtMs": manifest.get("nextDueAtMs", {"ct": None, "cu": None, "cm": None}),
        "usedBytes": used_bytes,
        "maxBytes": MAX_DIR_BYTES,
        "diskFreeBytes": disk["free"] if disk else 0,
        "diskUsedPct": disk["usedPct"] if disk else None,
        "lowDiskGuard": bool(manifest.get("lowDiskGuard", False)),
        "budgetUsedBytes": int(manifest.get("budgetUsedBytes", 0) or 0),
        "budgetLimitBytes": MONTHLY_BUDGET_BYTES,
    }


def recover_abandoned_guards():
    # Only the starting single writer may recover a guard left by SIGKILL.
    if os.name != "posix":
        return
    for name in (".history.guard", "control.lock"):
        path = os.path.join(V3_DIR, name)
        pid_path = os.path.join(path, "pid")
        if os.path.islink(path) or not os.path.isdir(path):
            continue
        try:
            with open(pid_path, encoding="ascii") as owner:
                pid = int(owner.read())
            if pid > 0:
                os.kill(pid, 0)
        except ProcessLookupError:
            os.unlink(pid_path)
            os.rmdir(path)
        except (OSError, ValueError):
            continue


def _infer_full_tunnel_wg_gateway(interface):
    """For full-tunnel WG clients (0.0.0.0/0, local 10.x.y.z/32), infer private .1 gateway."""
    if not shutil.which("ip"):
        return None
    reply = subprocess.run(["ip", "-4", "-o", "addr", "show", "dev", interface], capture_output=True,
                           text=True, timeout=3, check=False)
    if reply.returncode != 0:
        return None
    m = re.search(r"\binet\s+(\d+\.\d+\.\d+\.\d+)/(\d+)", reply.stdout)
    if not m:
        return None
    try:
        addr = ipaddress.IPv4Address(m.group(1))
    except ValueError:
        return None
    if not any(addr in private for private in WG_PRIVATE_NETWORKS):
        return None
    octets = addr.packed
    if octets[3] <= 1:
        return None
    return f"{octets[0]}.{octets[1]}.{octets[2]}.1"


def read_wireguard_latency():
    """Probe one private peer address through its WG device without reading keys."""
    if not shutil.which("wg") or not shutil.which("ping"):
        return None
    try:
        interfaces = subprocess.run(["wg", "show", "interfaces"], capture_output=True,
                                    text=True, timeout=3, check=False)
        full_tunnel_ifaces = []
        samples = []
        for interface in interfaces.stdout.split():
            if not PROBE_INTERFACE_PATTERN.fullmatch(interface):
                continue
            allowed = subprocess.run(["wg", "show", interface, "allowed-ips"], capture_output=True,
                                     text=True, timeout=3, check=False)
            for line in allowed.stdout.splitlines():
                fields = line.split(maxsplit=1)
                if len(fields) != 2:
                    continue
                for item in fields[1].replace(",", " ").split():
                    if item == "0.0.0.0/0":
                        if interface not in full_tunnel_ifaces:
                            full_tunnel_ifaces.append(interface)
                        continue
                    try:
                        network = ipaddress.ip_network(item, strict=False)
                    except ValueError:
                        continue
                    # Only a single private peer address is safe to infer as a ping target.
                    address = network.network_address
                    if network.num_addresses != 1 or not any(address in private for private in WG_PRIVATE_NETWORKS):
                        continue
                    reply = subprocess.run(["ping", "-n", "-c", "1", "-W", "1", "-I", interface, str(address)],
                                           capture_output=True, text=True, timeout=3, check=False,
                                           env={**os.environ, "LC_ALL": "C"})
                    match = re.search(r"time[=<]([0-9.]+)", reply.stdout)
                    if reply.returncode == 0 and match:
                        samples.append({"interface": interface, "rttMs": 0.5 if "time<" in reply.stdout else float(match.group(1))})
        for interface in full_tunnel_ifaces:
            gateway = _infer_full_tunnel_wg_gateway(interface)
            if not gateway:
                continue
            reply = subprocess.run(["ping", "-n", "-c", "1", "-W", "1", "-I", interface, gateway],
                                   capture_output=True, text=True, timeout=3, check=False,
                                   env={**os.environ, "LC_ALL": "C"})
            match = re.search(r"time[=<]([0-9.]+)", reply.stdout)
            if reply.returncode == 0 and match:
                samples.append({"interface": interface, "rttMs": 0.5 if "time<" in reply.stdout else float(match.group(1))})
        if samples:
            return sorted(samples, key=lambda sample: sample["rttMs"])[len(samples) // 2]
    except (OSError, subprocess.SubprocessError, ValueError):
        return None
    return None


def probe_schedule_interval(proto, family, cadence, scale=1.0):
    if cadence == "highFreq60s":
        return HIGH_FREQ_INTERVAL_SEC
    base = ICMP_INTERVAL_SEC if proto == "icmp" else TCP_V4_INTERVAL_SEC if family == "v4" else TCP_V6_INTERVAL_SEC
    return int(math.ceil(base * scale / SAMPLE_INTERVAL_SEC)) * SAMPLE_INTERVAL_SEC


def probe_budget_scale(groups, cadence):
    if cadence != "budget20m":
        return 1.0
    monthly = 0.0
    for slots in groups:
        for target in slots.values():
            if not isinstance(target, dict) or not target.get("host"):
                continue
            proto = target.get("proto", "tcping")
            try:
                family = "v6" if ipaddress.ip_address(target["host"]).version == 6 else "v4"
            except ValueError:
                family = "unknown"
            cost = ICMP_EST_BYTES if proto == "icmp" else TCP_V4_EST_BYTES if family == "v4" else TCP_V6_EST_BYTES
            monthly += 31 * 86400 * cost / probe_schedule_interval(proto, family, cadence)
    return max(1.0, monthly / ACTIVE_BUDGET_CAP_BYTES)


def _execute_scheduled_probe(target, interface, cancel):
    _PROBE_CONTEXT.cancel = cancel
    _PROBE_CONTEXT.endpoint = None
    try:
        return execute_single_probe(target, False, interface), _PROBE_CONTEXT.endpoint
    finally:
        _PROBE_CONTEXT.endpoint = None
        _PROBE_CONTEXT.cancel = None


def run_scheduled_probes(targets_cfg, manifest, next_due, now_sec, cancel=None):
    if not isinstance(targets_cfg, dict) or not targets_cfg.get("enabled"):
        return []
    revision = str(targets_cfg.get("revision") or "rev-0")
    manifest.setdefault("effectiveIntervalMs", {})
    manifest.setdefault("nextDueAtMs", {})
    manifest["appliedRevision"] = revision
    cadence = str(targets_cfg.get("cadenceMode") or "budget20m")
    if now_sec >= int(manifest.get("budgetResetAt", 0) or 0):
        manifest["budgetUsedBytes"] = 0
        manifest["highFrequencyUsedBytes"] = 0
        manifest["budgetResetAt"] = now_sec + 31 * 86400
    groups = [targets_cfg.get("targets") or {}]
    if targets_cfg.get("dualProtocol"):
        groups.append(targets_cfg.get("comparisonTargets") or {})
    scale = probe_budget_scale(groups, cadence)
    counter = "highFrequencyUsedBytes" if cadence == "highFreq60s" else "budgetUsedBytes"
    records = []
    jobs = []
    sequences = manifest.setdefault("protocolSeq", {})
    reserved = int(manifest.get(counter, 0))
    for group_index, slots in enumerate(groups):
        record = {"v": SCHEMA_VERSION, "t": now_sec, "e": manifest["epoch"], "r": revision,
                  "x": [None, None, None], "carrierSeq": {}, "proto": {}, "intervalMs": {},
                  "family": {}, "sessionEpoch": manifest["sessionEpoch"]}
        for index, carrier in enumerate(("ct", "cu", "cm")):
            target = slots.get(carrier)
            if not isinstance(target, dict) or not target.get("host"):
                if group_index == 0:
                    manifest["effectiveIntervalMs"][carrier] = None
                    manifest["nextDueAtMs"][carrier] = None
                continue
            proto = target.get("proto", "tcping")
            # Reserve the larger IPv6 cost until DNS has selected a validated address.
            host = target["host"]
            try:
                family = "v6" if ipaddress.ip_address(host).version == 6 else "v4"
            except ValueError:
                family = "unknown"
            interval = probe_schedule_interval(proto, family, cadence, scale)
            cost = ICMP_EST_BYTES if proto == "icmp" else TCP_V4_EST_BYTES if family == "v4" else TCP_V6_EST_BYTES
            key = carrier + ":" + proto
            # Schedule on aligned sample slots. A few ms of wake-up jitter must not skip a round.
            if now_sec >= next_due.get(key, 0):
                next_due[key] = now_sec + interval
                record["proto"][carrier] = proto
                record["intervalMs"][carrier] = interval * 1000
                record["family"][carrier] = family
                sequences[key] = int(sequences.get(key, 0)) + 1
                record["carrierSeq"][carrier] = sequences[key]
                if cadence == "budget20m" and reserved + cost > ACTIVE_BUDGET_CAP_BYTES:
                    record["x"][index] = [CODE_BUDGET_PAUSED, None]
                else:
                    reserved += cost
                    jobs.append((record, index, carrier, target, cost))
            if group_index == 0:
                if carrier in record["proto"]:
                    manifest["effectiveIntervalMs"][carrier] = interval * 1000
                manifest["nextDueAtMs"][carrier] = next_due[key] * 1000
        records.append(record)
    # Reserve before starting concurrent handshakes so the shared hard cap cannot overshoot.
    manifest[counter] = reserved
    if jobs:
        with concurrent.futures.ThreadPoolExecutor(max_workers=len(jobs)) as pool:
            futures = [(record, index, carrier, cost, pool.submit(_execute_scheduled_probe, target,
                        targets_cfg.get("egressInterface"), cancel)) for record, index, carrier, target, cost in jobs]
            for record, index, carrier, cost, future in futures:
                try:
                    (code, rtt_us, family), endpoint = future.result()
                    if endpoint is not None:
                        record.setdefault("ep", {})[carrier] = endpoint
                except Exception:
                    code, rtt_us, family = CODE_LOCAL_ERROR, None, "unknown"
                record["x"][index] = [code, rtt_us]
                record["family"][carrier] = family
                if code in (CODE_DNS_ERROR, CODE_DENIED, CODE_LOCAL_ERROR, CODE_UNSUPPORTED):
                    manifest[counter] -= cost
                elif record["proto"][carrier] == "tcping" and family == "v4":
                    manifest[counter] -= cost - TCP_V4_EST_BYTES
                interval = probe_schedule_interval(record["proto"][carrier], family, cadence, scale)
                record["intervalMs"][carrier] = interval * 1000
                next_due[carrier + ":" + record["proto"][carrier]] = now_sec + interval
                if record is records[0]:
                    manifest["effectiveIntervalMs"][carrier] = interval * 1000
                    manifest["nextDueAtMs"][carrier] = (now_sec + interval) * 1000
    output = []
    for record in records:
        if any(cell is not None for cell in record["x"]):
            manifest["probeSeq"] = int(manifest.get("probeSeq", 0)) + 1
            record["q"] = manifest["probeSeq"]
            output.append(record)
    return output


def _scheduled_probe_tick(targets, manifest, next_due, now_sec, cancel=None):
    rows = run_scheduled_probes(targets, manifest, next_due, now_sec, cancel)
    return manifest, next_due, rows


def _merge_probe_tick(future, manifest, next_due, current_revision):
    snapshot, scheduled, rows = future.result()
    for key in ("budgetUsedBytes", "budgetResetAt", "highFrequencyUsedBytes", "protocolSeq", "probeSeq"):
        if key in snapshot:
            manifest[key] = snapshot[key]
    if snapshot.get("appliedRevision") == current_revision:
        for key in ("appliedRevision", "effectiveIntervalMs", "nextDueAtMs"):
            if key in snapshot:
                manifest[key] = snapshot[key]
        next_due.clear()
        next_due.update(scheduled)
    for row in rows:
        try:
            append_history(PROBE_V3_PATH, row)
        except OSError:
            pass


def daemon_loop():
    global RELOAD_DUE
    signal.signal(signal.SIGTERM, _stop_handler)
    signal.signal(signal.SIGINT, _stop_handler)
    if hasattr(signal, "SIGHUP"):
        signal.signal(signal.SIGHUP, _reload_handler)
    if hasattr(signal, "SIGUSR1"):
        signal.signal(signal.SIGUSR1, _control_handler)
    os.makedirs(V3_DIR, mode=0o700, exist_ok=True)
    recover_abandoned_guards()
    manifest = load_or_init_manifest()
    manifest["epoch"] = int(manifest.get("epoch", 0) or 0) + 1
    manifest["controlVersion"] = 1
    manifest["intervalSec"] = SAMPLE_INTERVAL_SEC
    manifest["sessionEpoch"] = uuid.uuid4().hex
    manifest.pop("carrierSeq", None)
    manifest["protocolSeq"] = {}
    atomic_write_json(MANIFEST_PATH, manifest)

    prev_cpu = read_cpu_jiffies()
    prev_net = read_net_dev()
    prev_snmp = read_snmp_tcp()
    prev_mono = time.monotonic()
    last_prune = time.monotonic()
    cycle_state = load_cycle_traffic()
    cycle_state, cycle_dirty, cycle_must_flush = advance_cycle_traffic(
        cycle_state, prev_net, int(time.time()), load_cycle_policy(), vnstat_seeder=seed_cycle_from_vnstat
    )
    last_cycle_flush = time.monotonic()
    if cycle_must_flush and not bool(manifest.get("lowDiskGuard", False)):
        try:
            atomic_write_json(CYCLE_TRAFFIC_PATH, cycle_state)
            cycle_dirty = False
        except OSError:
            pass
    next_wg_probe = 0.0
    wg_latency = None
    next_due = {}
    probe_pool = concurrent.futures.ThreadPoolExecutor(max_workers=1, thread_name_prefix="nodedeck-probe")
    probe_future = None
    probe_cancel = threading.Event()
    probe_generation = 0
    future_generation = 0

    global _ON_IDLE_WAIT

    def _flush_completed_probe():
        nonlocal probe_future
        if probe_future is not None and probe_future.done():
            completed, probe_future = probe_future, None
            rev = str((load_targets() or {}).get("revision") or "rev-0") if future_generation == probe_generation else None
            _merge_probe_tick(completed, manifest, next_due, rev)
            manifest["heartbeatAt"] = int(time.time() // SAMPLE_INTERVAL_SEC) * SAMPLE_INTERVAL_SEC
            try:
                atomic_write_json(MANIFEST_PATH, manifest)
            except OSError:
                pass

    slot_sec = next_sample_slot(time.time())
    _ON_IDLE_WAIT = _flush_completed_probe
    while RUNNING:
        try:
            if wait_for_sample_slot(manifest, slot_sec):
                next_due.clear()
                probe_generation += 1
                if probe_future is not None:
                    # DNS cancellation wakes in 50 ms. Already sent packets finish within
                    # the existing bounded probe timeout before the replacement is queued.
                    probe_cancel.set()
                    try:
                        probe_future.result(timeout=PROBE_DRAIN_TIMEOUT_SEC)
                    except concurrent.futures.TimeoutError:
                        pass
            if not RUNNING:
                break
            process_control(manifest)
            tick_start = time.monotonic()
            server_time_sec = time.time()
            now_sec = int(server_time_sec // SAMPLE_INTERVAL_SEC) * SAMPLE_INTERVAL_SEC
            policy = load_policy()
            disk = read_disk_stats()

            # 低盘滞回保护（<512MiB OR >=92% 进入；>=768MiB AND <=90% 连续 3 次退出）
            low_disk = bool(manifest.get("lowDiskGuard", False))
            if disk is None or disk["readonly"] or disk["free"] < LOW_DISK_FREE_BYTES or (disk["usedPct"] or 0.0) >= LOW_DISK_USED_PCT:
                low_disk = True
                manifest["recoverOkCount"] = 0
            elif low_disk:
                if disk["free"] >= RECOVER_DISK_FREE_BYTES and (disk["usedPct"] or 100.0) <= RECOVER_DISK_USED_PCT:
                    manifest["recoverOkCount"] = int(manifest.get("recoverOkCount", 0)) + 1
                    if manifest["recoverOkCount"] >= 3:
                        low_disk = False
                        manifest["recoverOkCount"] = 0
                else:
                    manifest["recoverOkCount"] = 0
            manifest["lowDiskGuard"] = low_disk

            cur_cpu = read_cpu_jiffies()
            cur_net = read_net_dev(preferred_iface=prev_net["iface"] if prev_net else None)
            cur_snmp = read_snmp_tcp()
            dt_ms = int(round((tick_start - prev_mono) * 1000.0))
            valid_dt = 800 <= dt_ms <= 120_000

            cpu_10 = None
            if valid_dt and prev_cpu and cur_cpu:
                dtot = cur_cpu[0] - prev_cpu[0]
                didle = cur_cpu[1] - prev_cpu[1]
                if dtot > 0:
                    cpu_10 = int(round(max(0.0, min(100.0, (dtot - didle) * 100.0 / dtot)) * 10.0))
            mem_pct = read_mem_pct()
            mem_10 = int(round(mem_pct * 10.0)) if mem_pct is not None else None
            disk_10 = int(round(disk["usedPct"] * 10.0)) if (disk and disk["usedPct"] is not None) else None

            rx_d = tx_d = None
            k_arr = [None] * 8
            ifindex = cur_net["ifindex"] if cur_net else 0
            if valid_dt and prev_net and cur_net and prev_net["iface"] == cur_net["iface"] and prev_net["ifindex"] == cur_net["ifindex"]:
                if cur_net["rxBytes"] >= prev_net["rxBytes"]:
                    rx_d = cur_net["rxBytes"] - prev_net["rxBytes"]
                if cur_net["txBytes"] >= prev_net["txBytes"]:
                    tx_d = cur_net["txBytes"] - prev_net["txBytes"]
                for idx_k, key in ((2, "rxPackets"), (3, "rxDrops"), (4, "rxErrs"), (5, "txPackets"), (6, "txDrops"), (7, "txErrs")):
                    if cur_net[key] >= prev_net[key]:
                        k_arr[idx_k] = cur_net[key] - prev_net[key]
            if valid_dt and prev_snmp and cur_snmp:
                if cur_snmp["outSegs"] >= prev_snmp["outSegs"]:
                    k_arr[0] = cur_snmp["outSegs"] - prev_snmp["outSegs"]
                if cur_snmp["retransSegs"] >= prev_snmp["retransSegs"]:
                    k_arr[1] = cur_snmp["retransSegs"] - prev_snmp["retransSegs"]

            prev_cpu = cur_cpu
            prev_net = cur_net
            prev_snmp = cur_snmp
            prev_mono = tick_start

            cycle_state, tick_cycle_dirty, tick_cycle_flush = advance_cycle_traffic(
                cycle_state, cur_net, now_sec, load_cycle_policy(), vnstat_seeder=seed_cycle_from_vnstat
            )
            cycle_dirty = cycle_dirty or tick_cycle_dirty
            if not low_disk and (
                tick_cycle_flush
                or (cycle_dirty and tick_start - last_cycle_flush >= CYCLE_FLUSH_INTERVAL_SEC)
            ):
                try:
                    atomic_write_json(CYCLE_TRAFFIC_PATH, cycle_state)
                    cycle_dirty = False
                    last_cycle_flush = tick_start
                except OSError:
                    pass

            if tick_start >= next_wg_probe:
                wg_latency = read_wireguard_latency()
                next_wg_probe = tick_start + WG_PROBE_INTERVAL_SEC

            if not low_disk:
                manifest["metricsSeq"] = int(manifest.get("metricsSeq", 0)) + 1
                rec = {
                    "v": SCHEMA_VERSION,
                    "t": now_sec,
                    "w": SAMPLE_INTERVAL_SEC,
                    "e": manifest["epoch"],
                    "q": manifest["metricsSeq"],
                    "i": ifindex,
                    "d": max(1, dt_ms),
                    "x": [cpu_10, mem_10, disk_10, rx_d, tx_d],
                    "k": k_arr,
                    "iface": cur_net["iface"] if cur_net else None,
                    "agentEpoch": manifest["sessionEpoch"],
                    "monotonicSec": tick_start,
                    "serverTimeSec": server_time_sec,
                    "cpuSource": "jiffies",
                    "wireguard": wg_latency,
                }
                try:
                    append_history(METRICS_V3_PATH, rec)
                except OSError:
                    pass

                # DNS and probes run independently from the 30s metrics collector.
                targets_cfg = load_targets() or {}
                if probe_future is not None and probe_future.done():
                    completed, probe_future = probe_future, None
                    _merge_probe_tick(completed, manifest, next_due,
                                      str(targets_cfg.get("revision") or "rev-0") if future_generation == probe_generation else None)
                if probe_future is None:
                    future_generation = probe_generation
                    probe_cancel = threading.Event()
                    probe_future = probe_pool.submit(_scheduled_probe_tick, targets_cfg,
                                                     copy.deepcopy(manifest), next_due.copy(), now_sec, probe_cancel)

            if tick_start - last_prune >= PRUNE_INTERVAL_SEC or compute_dir_bytes(ROOT_DIR) > int(MAX_DIR_BYTES * 0.85):
                enforce_quota_and_retention(policy)
                last_prune = tick_start

            manifest["heartbeatAt"] = now_sec
            try:
                atomic_write_json(MANIFEST_PATH, manifest)
            except OSError:
                pass
        except Exception as exc:
            detail = " ".join(str(exc).splitlines())
            print(f"nodedeck-telemetry sample error: {type(exc).__name__}: {detail}", file=sys.stderr, flush=True)

        slot_sec = next_sample_slot(time.time())
    _ON_IDLE_WAIT = None
    if cycle_state is not None and cycle_dirty and not bool(manifest.get("lowDiskGuard", False)):
        try:
            atomic_write_json(CYCLE_TRAFFIC_PATH, cycle_state)
        except OSError:
            pass
    probe_cancel.set()
    if probe_future is not None and probe_future.done():
        _merge_probe_tick(probe_future, manifest, next_due, str((load_targets() or {}).get("revision") or "rev-0"))
    probe_pool.shutdown(wait=False, cancel_futures=True)


def main():
    args = sys.argv[1:]
    if not args or args[0] == "--daemon":
        daemon_loop()
        return
    if args[0] == "--caps":
        sys.stdout.write(json.dumps(build_caps_snapshot(), ensure_ascii=False) + "\n")
        return
    if args[0] == "--page" and len(args) >= 6:
        res = read_paged_stream(args[1], int(args[2]), int(args[3]), int(args[4]), int(args[5]))
        sys.stdout.write(json.dumps(res, ensure_ascii=False) + "\n")
        return
    if args[0] == "--once-trial":
        raw = sys.stdin.read()
        payload = json.loads(raw) if raw.strip() else {}
        res = run_trial_batch(payload)
        sys.stdout.write(json.dumps(res, ensure_ascii=False) + "\n")
        return
    sys.stderr.write("Unsupported telemetry v3 command\n")
    sys.exit(2)


if __name__ == "__main__":
    main()
