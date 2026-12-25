"""Read a bounded tail of local v3 data. No new probes, logs or bot API calls."""
from __future__ import annotations

import json
import math
import os
import stat
import subprocess
from pathlib import Path

if __package__:
    from .report_snapshot import SCHEMA_VERSION, SnapshotError, iso_time
else:
    from report_snapshot import SCHEMA_VERSION, SnapshotError, iso_time

ROOT = Path("/var/lib/nodedeck/v3")
TAIL_BYTES = 128 * 1024
WINDOW_MS = 15 * 60_000
STALE_MS = 5 * 60_000
CARRIERS = (("ct", "telecom"), ("cu", "unicom"), ("cm", "mobile"))
# NodeDeck v3: success / sub-ms success, timeout, refused, unreachable.
SUCCESS = {0, 10}
ATTEMPT = SUCCESS | {1, 2, 3}
UNITS = {"gateway": "sing-box.service", "bot": "companion-bot.service"}


def history(path: Path, now: int) -> list[dict]:
    """Skip incomplete writes and the first partial line after seeking."""
    try:
        flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
        with os.fdopen(os.open(path, flags), "rb") as stream:
            meta = os.fstat(stream.fileno())
            if not stat.S_ISREG(meta.st_mode):
                return []
            offset = max(0, meta.st_size - TAIL_BYTES)
            stream.seek(offset)
            lines = stream.read(TAIL_BYTES).split(b"\n")[int(offset > 0):-1]
    except OSError:
        return []
    rows = []
    for line in lines:
        try:
            row = json.loads(line)
        except (ValueError, RecursionError):
            continue
        if (isinstance(row, dict) and row.get("v") == 3 and type(row.get("t")) is int
                and 0 < row["t"] * 1000 <= now and isinstance(row.get("x"), list)):
            rows.append(row)
    return sorted(rows, key=lambda r: r["t"])


def bounded(value, upper):
    return type(value) is int and 0 <= value <= upper


def host_metrics(row: dict) -> dict:
    values, dt = row["x"], row.get("d")
    host = {}
    for name, value in zip(("cpuPct", "memoryPct", "diskPct"), values[:3]):
        if bounded(value, 1000):
            host[name] = value / 10
    if bounded(dt, 120_000) and dt >= 800:
        for name, delta in zip(("rxMbps", "txMbps"), values[3:5]):
            if bounded(delta, dt * 12_500_000):
                host[name] = round(delta * 8 / (dt * 1000), 3)
        kernel = row.get("k")
        if isinstance(kernel, list) and len(kernel) >= 2:
            sent, retrans = kernel[:2]
            if bounded(sent, 2**64) and sent >= 50 and bounded(retrans, sent):
                host["tcpRetransmitPct"] = round(100 * retrans / sent, 2)
    return host


def carrier_summary(rows: list[dict], now: int) -> list[dict]:
    """Use the most recent comparable scheduled TCPing series for each carrier.

    Revision and session remain local. A new target, address family or interval
    starts a separate series. Never mix in ICMP, trials or another session.
    """
    if not rows:
        return []
    latest = rows[-1]
    identity = (latest.get("e"), latest.get("sessionEpoch"), latest.get("r"))
    if not all(isinstance(x, (str, int)) and x != "" for x in identity):
        return []
    output = []
    for index, (key, name) in enumerate(CARRIERS):
        series, sequences = {}, set()
        group = None
        start = now - WINDOW_MS
        for row in reversed(rows):
            ms = row["t"] * 1000
            if (row.get("e"), row.get("sessionEpoch"), row.get("r")) != identity:
                start = max(start, ms)
                break
            if not all(isinstance(row.get(field), dict) for field in ("proto", "family", "intervalMs", "carrierSeq")):
                continue
            if row["proto"].get(key) != "tcping":
                continue
            family, interval = row["family"].get(key), row["intervalMs"].get(key)
            seq = row["carrierSeq"].get(key)
            if (family not in ("v4", "v6", "unknown") or not bounded(interval, 86_400_000)
                    or interval < 1000 or not bounded(seq, 2**63)):
                continue
            if group is not None and group != (family, interval):
                start = max(start, ms)
                break
            if ms <= start:
                break
            group = family, interval
            cell = row["x"][index] if index < len(row["x"]) else None
            if not isinstance(cell, list) or len(cell) != 2 or not bounded(cell[0], 11):
                continue
            code, rtt = cell
            if code in SUCCESS and not bounded(rtt, 120_000_000):
                continue
            if ms not in series and seq not in sequences:
                sequences.add(seq)
                series[ms] = (seq, code, rtt)
        if not series:
            continue
        family, interval = group
        last = max(series)
        # Project the current schedule in the half-open (start, now] window.
        planned = (last - start - 1) // interval + 1 + (now - last) // interval
        rtts, jitter, tested = [], [], 0
        previous = None
        for stamp, (seq, code, rtt) in sorted(series.items()):
            if code in ATTEMPT:
                tested += 1
            if code not in SUCCESS:
                previous = None
                continue
            if previous and seq == previous[0] + 1 and stamp - previous[1] <= interval * 1.5:
                jitter.append(abs(rtt - previous[2]))
            rtts.append(rtt)
            previous = (seq, stamp, rtt)
            last_ok = stamp
        item = {"id": name, "tested": tested, "success": len(rtts), "planned": max(planned, len(series)),
                "family": family, "intervalMs": interval, "lastAt": iso_time(last)}
        if rtts:
            item.update(lastSuccessAt=iso_time(last_ok), rttAvgMs=round(sum(rtts) / len(rtts) / 1000, 2),
                        p95Ms=sorted(rtts)[math.ceil(len(rtts) * .95) - 1] / 1000)
        if jitter:
            item["jitterMs"] = round(sum(jitter) / len(jitter) / 1000, 2)
        output.append(item)
    return output


def unit_state(kind: str) -> dict:
    """Only fixed, nonsecret systemd properties. Never inherit upload credentials."""
    try:
        result = subprocess.run(
            ["/usr/bin/systemctl", "show", "--no-pager", "--property=LoadState,ActiveState,SubState,NRestarts", UNITS[kind]],
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            timeout=3, check=True, env={"LC_ALL": "C", "PATH": "/usr/bin:/bin"},
        )
        fields = dict(pair.split("=", 1) for pair in result.stdout.decode("ascii").splitlines() if "=" in pair)
    except (OSError, subprocess.SubprocessError, UnicodeError):
        return {}
    if fields.get("LoadState") != "loaded":
        return {}
    if fields.get("ActiveState") == "active" and fields.get("SubState") == "running":
        state = "running"
    elif fields.get("ActiveState") in ("inactive", "failed"):
        state = "stopped"
    else:
        state = "unknown"
    value = {"process": state}
    count = fields.get("NRestarts", "")
    if count.isdigit() and len(count) <= 7 and int(count) <= 1_000_000:
        value["restartCount"] = int(count)
    return value


def collect(source: str, now: int, root: Path = ROOT, inspect=unit_state) -> dict:
    result = {"schemaVersion": SCHEMA_VERSION, "health": "unknown"}
    times = {}
    stamps = []
    metrics = history(root / "metrics_history.jsonl", now)
    observed = 0
    if metrics:
        observed = metrics[-1]["t"] * 1000
        host = host_metrics(metrics[-1])
        if host:
            result["host"] = host
            stamps.append(observed)
            times["host"] = iso_time(observed)
    if source != "exit":
        carriers = carrier_summary(history(root / "probe_history.jsonl", now), now)
        if carriers:
            result["carriers"] = carriers
    gateway = inspect("gateway")
    if gateway:
        result["service"] = {"running": "ok", "stopped": "failed"}.get(gateway["process"], "unknown")
        times["service"] = iso_time(now)
        stamps.append(now)
        if result["service"] == "failed":
            result["health"] = "error"
        elif result["service"] == "ok" and "host" in result and now - observed <= STALE_MS:
            result["health"] = "ok"
    if source == "entry_b":
        bot = inspect("bot")
        if bot:
            result["bot"] = bot
            times["bot"] = iso_time(now)
            stamps.append(now)
    if not stamps and "carriers" not in result:
        raise SnapshotError("no readable local measurements")
    result["observedAt"] = max([iso_time(t) for t in stamps] + [c["lastAt"] for c in result.get("carriers", [])])
    result["measuredAt"] = times
    return result
