#!/usr/bin/env python3
"""Validate and upload one redacted phone-probe snapshot.

This is a oneshot adapter for a systemd timer or an existing telemetry wrapper.
It never opens a listener, never reads logs or credentials from disk, and only
uses environment variables for the source token and optional Access credentials.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
from typing import Any


MAX_BODY_BYTES = 32 * 1024
SCHEMA_VERSION = 1
MAX_FUTURE_MS = 5 * 60 * 1000
MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000
SOURCE_TOKENS = {
    "entry_a": "ENTRY_A_INGEST_TOKEN",
    "entry_b": "ENTRY_B_INGEST_TOKEN",
    "exit": "EXIT_INGEST_TOKEN",
}
TIME_KEYS = {"host", "service", "path", "dns", "bot", "outlet"}
TOP_KEYS = {"schemaVersion", "observedAt", "health", "carriers", "measuredAt"} | TIME_KEYS
HOST_KEYS = {"cpuPct", "memoryPct", "diskPct", "rxMbps", "txMbps", "tcpRetransmitPct"}
PATH_KEYS = {"tcp443", "proxy204", "egress", "ipv4", "ipv6"}
CHECK_KEYS = {"ok", "latencyMs"}
CARRIER_KEYS = {"id", "success", "tested", "rttAvgMs", "p95Ms", "jitterMs",
                "lastAt", "lastSuccessAt", "planned", "intervalMs", "family"}
DNS_KEYS = {"dot", "doh", "failover"}
BOT_KEYS = {"process", "lastPollAt", "lastPollOk", "restartCount"}
OUTLET_CHECKS = {"tcp", "udp", "sourcePolicy"}
OUTLET_KEYS = {"state", "lastVerifiedAt", "ipv4Only", "dns"} | OUTLET_CHECKS
CHECK_STATES = {"ok", "failed", "unknown"}
SENSITIVE_TEXT = ("http://", "https://", "<", ">")
SENSITIVE_UUID = re.compile(
    r"\b[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\b",
    re.IGNORECASE,
)
SENSITIVE_IPV4 = re.compile(r"\b(?:\d{1,3}\.){3}\d{1,3}\b")


class SnapshotError(ValueError):
    """Input is not safe to send."""


def now_ms() -> int:
    return int(dt.datetime.now(dt.timezone.utc).timestamp() * 1000)


def iso_time(ms: int) -> str:
    return (dt.datetime(1970, 1, 1, tzinfo=dt.timezone.utc) + dt.timedelta(milliseconds=ms)
            ).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def timestamp_ms(value: Any, label: str) -> int:
    if not isinstance(value, str) or not re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,3})?Z", value):
        raise SnapshotError(f"{label} must be an ISO timestamp")
    try:
        parsed = dt.datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise SnapshotError(f"{label} must be an ISO timestamp") from exc
    if parsed.tzinfo is None:
        raise SnapshotError(f"{label} must include a timezone")
    return (parsed - dt.datetime(1970, 1, 1, tzinfo=dt.timezone.utc)) // dt.timedelta(milliseconds=1)


def number(value: Any, label: str, minimum: float, maximum: float) -> float | None:
    if value is None:
        return None
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise SnapshotError(f"{label} must be a number")
    value = float(value)
    if not minimum <= value <= maximum:
        raise SnapshotError(f"{label} is out of range")
    return value


def integer(value: Any, label: str, minimum: int, maximum: int) -> int | None:
    if value is None:
        return None
    if isinstance(value, bool) or not isinstance(value, int) or not minimum <= value <= maximum:
        raise SnapshotError(f"{label} is out of range")
    return value


def object_value(value: Any, label: str) -> dict[str, Any] | None:
    if value is None:
        return None
    if not isinstance(value, dict):
        raise SnapshotError(f"{label} must be an object")
    return value


def check(value: Any, label: str) -> dict[str, Any] | None:
    value = object_value(value, label)
    if value is None:
        return None
    if set(value) - CHECK_KEYS:
        raise SnapshotError(f"{label} contains an unknown field")
    result: dict[str, Any] = {}
    if "ok" in value:
        if not isinstance(value["ok"], bool):
            raise SnapshotError(f"{label}.ok must be boolean")
        result["ok"] = value["ok"]
    latency = number(value.get("latencyMs"), f"{label}.latencyMs", 0, 120000)
    if latency is not None:
        result["latencyMs"] = latency
    if not result:
        raise SnapshotError(f"{label} is empty")
    return result


def normalize(value: Any, source: str, current_ms: int | None = None) -> dict[str, Any]:
    try:
        return _normalize(value, source, current_ms)
    except SnapshotError:
        raise
    except (TypeError, ValueError, OverflowError, RecursionError, OSError) as exc:
        raise SnapshotError("invalid snapshot") from exc


def _normalize(value: Any, source: str, current_ms: int | None) -> dict[str, Any]:
    if source not in SOURCE_TOKENS:
        raise SnapshotError("unknown source")
    payload = object_value(value, "payload")
    if payload is None or set(payload) - TOP_KEYS:
        raise SnapshotError("payload contains an unknown field")
    reject_sensitive(payload, "payload")
    if type(payload.get("schemaVersion")) is not int or payload["schemaVersion"] != SCHEMA_VERSION:
        raise SnapshotError("unsupported schemaVersion")
    observed_ms = timestamp_ms(payload.get("observedAt"), "observedAt")
    current_ms = now_ms() if current_ms is None else current_ms
    if observed_ms > current_ms + MAX_FUTURE_MS or observed_ms < current_ms - MAX_AGE_MS:
        raise SnapshotError("observedAt is outside the accepted window")
    health = payload.get("health", "unknown")
    if health not in {"ok", "degraded", "error", "unknown"}:
        raise SnapshotError("health has an invalid value")
    result: dict[str, Any] = {
        "schemaVersion": SCHEMA_VERSION,
        "observedAt": iso_time(observed_ms),
        "health": health,
    }
    if "service" in payload:
        if payload["service"] not in CHECK_STATES:
            raise SnapshotError("invalid service")
        result["service"] = payload["service"]
    host = object_value(payload.get("host"), "host")
    if host is not None:
        if set(host) - HOST_KEYS:
            raise SnapshotError("host contains an unknown field")
        limits = {
            "cpuPct": (0, 100),
            "memoryPct": (0, 100),
            "diskPct": (0, 100),
            "rxMbps": (0, 100000),
            "txMbps": (0, 100000),
            "tcpRetransmitPct": (0, 100),
        }
        result["host"] = {
            key: value
            for key, bounds in limits.items()
            if (value := number(host.get(key), f"host.{key}", *bounds)) is not None
        }
    path = object_value(payload.get("path"), "path")
    if path is not None:
        if set(path) - PATH_KEYS:
            raise SnapshotError("path contains an unknown field")
        path_result = {}
        for key in ("tcp443", "proxy204", "ipv4", "ipv6"):
            checked = check(path.get(key), f"path.{key}")
            if checked is not None:
                path_result[key] = checked
        if "egress" in path:
            if path["egress"] not in {"match", "mismatch", "unverified"}:
                raise SnapshotError("path.egress has an invalid value")
            path_result["egress"] = path["egress"]
        result["path"] = path_result
    carriers = payload.get("carriers")
    if carriers is not None:
        if not isinstance(carriers, list) or len(carriers) > 3:
            raise SnapshotError("carriers must have at most three items")
        carrier_result = []
        seen: set[str] = set()
        for index, item in enumerate(carriers):
            item = object_value(item, f"carriers[{index}]")
            if item is None or set(item) - CARRIER_KEYS or item.get("id") not in {"telecom", "unicom", "mobile"}:
                raise SnapshotError(f"carriers[{index}] has an invalid field")
            if item["id"] in seen:
                raise SnapshotError("duplicate carrier")
            seen.add(item["id"])
            success = integer(item.get("success"), f"carriers[{index}].success", 0, 100000)
            tested = integer(item.get("tested"), f"carriers[{index}].tested", 0, 100000)
            if success is None or tested is None or success > tested:
                raise SnapshotError(f"carriers[{index}] counts are invalid")
            output = {"id": item["id"], "success": success, "tested": tested}
            if "planned" in item:
                output["planned"] = integer(item["planned"], "planned", tested, 100000)
            if "intervalMs" in item:
                output["intervalMs"] = integer(item["intervalMs"], "intervalMs", 1000, 86400000)
            if "family" in item:
                if item["family"] not in {"v4", "v6", "unknown"}:
                    raise SnapshotError("invalid family")
                output["family"] = item["family"]
            limit = observed_ms
            for key in ("lastAt", "lastSuccessAt"):
                if key in item:
                    at = timestamp_ms(item[key], key)
                    if at > limit:
                        raise SnapshotError("future carrier sample")
                    output[key] = iso_time(at)
                    limit = at
            for key in ("rttAvgMs", "p95Ms", "jitterMs"):
                metric = number(item.get(key), f"carriers[{index}].{key}", 0, 120000)
                if metric is not None:
                    output[key] = metric
            carrier_result.append(output)
        result["carriers"] = carrier_result
    dns = object_value(payload.get("dns"), "dns")
    if dns is not None:
        if set(dns) - DNS_KEYS:
            raise SnapshotError("dns contains an unknown field")
        result["dns"] = {key: dns[key] for key in DNS_KEYS if dns.get(key) in {"ok", "failed", "unknown"}}
        if set(result["dns"]) != set(dns):
            raise SnapshotError("dns has an invalid value")
    bot = object_value(payload.get("bot"), "bot")
    if bot is not None:
        if source != "entry_b":
            raise SnapshotError("bot is only accepted from entry_b")
        if set(bot) - BOT_KEYS or bot.get("process") not in {"running", "stopped", "unknown"}:
            raise SnapshotError("bot contains an invalid field")
        bot_result: dict[str, Any] = {"process": bot["process"]}
        if "lastPollAt" in bot:
            poll_ms = timestamp_ms(bot["lastPollAt"], "bot.lastPollAt")
            bot_result["lastPollAt"] = iso_time(poll_ms)
        if "lastPollOk" in bot:
            if not isinstance(bot["lastPollOk"], bool):
                raise SnapshotError("bot.lastPollOk must be boolean")
            bot_result["lastPollOk"] = bot["lastPollOk"]
        restart = integer(bot.get("restartCount"), "bot.restartCount", 0, 1000000)
        if restart is not None:
            bot_result["restartCount"] = restart
        result["bot"] = bot_result
    outlet = object_value(payload.get("outlet"), "outlet")
    if outlet is not None:
        if source != "exit" or set(outlet) - OUTLET_KEYS:
            raise SnapshotError("outlet contains an unknown field")
        outlet_result: dict[str, Any] = {}
        for key in OUTLET_CHECKS.intersection(outlet):
            if outlet[key] not in CHECK_STATES:
                raise SnapshotError("invalid outlet check")
            outlet_result[key] = outlet[key]
        if "state" in outlet:
            if outlet["state"] not in {"ok", "degraded", "error", "unknown"}:
                raise SnapshotError("outlet.state has an invalid value")
            outlet_result["state"] = outlet["state"]
        if "lastVerifiedAt" in outlet:
            verified_ms = timestamp_ms(outlet["lastVerifiedAt"], "outlet.lastVerifiedAt")
            outlet_result["lastVerifiedAt"] = iso_time(verified_ms)
        if "ipv4Only" in outlet:
            if not isinstance(outlet["ipv4Only"], bool):
                raise SnapshotError("outlet.ipv4Only must be boolean")
            outlet_result["ipv4Only"] = outlet["ipv4Only"]
        if "dns" in outlet:
            dns_value = object_value(outlet["dns"], "outlet.dns")
            if not dns_value or set(dns_value) - DNS_KEYS or any(value not in CHECK_STATES for value in dns_value.values()):
                raise SnapshotError("outlet.dns has an invalid value")
            outlet_result["dns"] = dict(dns_value)
        if not outlet_result:
            raise SnapshotError("outlet is empty")
        result["outlet"] = outlet_result
    if not any(result.get(key) for key in TIME_KEYS | {"carriers"}):
        raise SnapshotError("snapshot has no metrics")
    if "measuredAt" in payload:
        stamps = object_value(payload["measuredAt"], "measuredAt")
        if stamps is None or set(stamps) - TIME_KEYS:
            raise SnapshotError("invalid measurement group")
        result["measuredAt"] = {}
        for group, stamp in stamps.items():
            ms = timestamp_ms(stamp, group)
            if group not in result or ms > observed_ms:
                raise SnapshotError("invalid measurement time")
            result["measuredAt"][group] = iso_time(ms)
    for group, name in (("bot", "lastPollAt"), ("outlet", "lastVerifiedAt")):
        if name in result.get(group, {}) and result[group][name] > result.get("measuredAt", {}).get(group, result["observedAt"]):
            raise SnapshotError("future evidence")
    body = json.dumps(result, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    if len(body) > MAX_BODY_BYTES:
        raise SnapshotError("snapshot exceeds 32 KiB")
    return result


def reject_sensitive(value: Any, label: str) -> None:
    if value is None:
        raise SnapshotError("null field")
    if isinstance(value, str) and (
        any(marker in value.lower() for marker in SENSITIVE_TEXT)
        or SENSITIVE_UUID.search(value)
        or SENSITIVE_IPV4.search(value)
    ):
        raise SnapshotError(f"{label} contains a sensitive value")
    if isinstance(value, dict):
        for key, child in value.items():
            reject_sensitive(child, "field")
    elif isinstance(value, list):
        for index, child in enumerate(value):
            reject_sensitive(child, f"{label}[{index}]")


def read_payload(path: str | None) -> Any:
    if path in (None, "-"):
        raw = sys.stdin.buffer.read(MAX_BODY_BYTES + 1)
    else:
        with open(path, "rb") as handle:
            raw = handle.read(MAX_BODY_BYTES + 1)
    if len(raw) > MAX_BODY_BYTES:
        raise SnapshotError("input exceeds 32 KiB")
    try:
        return json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, ValueError, RecursionError) as exc:
        raise SnapshotError("input is not valid UTF-8 JSON") from exc


def upload(url: str, source: str, token: str, payload: dict[str, Any]) -> tuple[int, bool | None]:
    parsed = urllib.parse.urlsplit(url)
    if (parsed.scheme != "https" or not parsed.hostname or parsed.username is not None
            or parsed.path not in ("", "/") or parsed.query or parsed.fragment
            or any(c.isspace() or c == "\\" for c in url)):
        raise SnapshotError("endpoint must use HTTPS")
    headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
    client_id = os.environ.get("CF_ACCESS_CLIENT_ID")
    client_secret = os.environ.get("CF_ACCESS_CLIENT_SECRET")
    if client_id or client_secret:
        if not client_id or not client_secret:
            raise SnapshotError("incomplete Access credentials")
        headers["CF-Access-Client-Id"] = client_id
        headers["CF-Access-Client-Secret"] = client_secret
    endpoint = url.rstrip("/") + "/api/v1/report/" + urllib.parse.quote(source, safe="")
    body = json.dumps(payload, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    request = urllib.request.Request(
        endpoint,
        data=body,
        method="POST",
        headers=headers,
    )
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, request, fp, code, msg, headers, newurl):
            return None

    try:
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect)
        with opener.open(request, timeout=15) as response:
            response_body = json.loads(response.read(MAX_BODY_BYTES).decode("utf-8"))
            if (response.status != 200 or not isinstance(response_body, dict)
                    or response_body.get("ok") is not True or response_body.get("source") != source
                    or response_body.get("observedAt") != payload["observedAt"]
                    or type(response_body.get("accepted")) is not bool):
                raise RuntimeError("unexpected Worker acknowledgement")
            return response.status, response_body["accepted"]
    except urllib.error.HTTPError as exc:
        raise RuntimeError(f"Worker returned HTTP {exc.code}") from exc
    except (urllib.error.URLError, TimeoutError, ValueError) as exc:
        raise RuntimeError("Worker request failed") from exc


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Upload one NodeDeck mobile-probe snapshot")
    parser.add_argument("--source", required=True, choices=sorted(SOURCE_TOKENS))
    parser.add_argument("--endpoint", default=os.environ.get("PROBE_ENDPOINT"), help="HTTPS ingestion origin")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--input", default="-", help="JSON path, or - for stdin")
    mode.add_argument("--collect", action="store_true", help="collect local v3 and systemd summaries once")
    parser.add_argument("--dry-run", action="store_true", help="validate without sending")
    args = parser.parse_args(argv)
    try:
        if args.collect:
            if __package__:
                from .collect_v3 import collect
            else:
                from collect_v3 import collect
            raw = collect(args.source, now_ms())
        else:
            raw = read_payload(args.input)
        payload = normalize(raw, args.source)
        if args.dry_run:
            print(json.dumps(payload, ensure_ascii=False, separators=(",", ":")))
            return 0
        token = os.environ.get(SOURCE_TOKENS[args.source], "")
        if not args.endpoint:
            raise SnapshotError("missing HTTPS endpoint")
        if not 16 <= len(token) <= 512 or not token.isascii() or not token.isprintable() or " " in token:
            raise SnapshotError(f"{SOURCE_TOKENS[args.source]} is not set")
        status, accepted = upload(args.endpoint, args.source, token, payload)
        print(json.dumps({"status": status, "accepted": accepted}, separators=(",", ":")))
        return 0
    except (SnapshotError, RuntimeError) as exc:
        print(f"mobile-probe: {exc}", file=sys.stderr)
        return 2
    except (ValueError, OSError, OverflowError):
        print("mobile-probe: input or connection failed", file=sys.stderr)
        return 2


if __name__ == "__main__":
    # Keep the exception type shared when the companion imports this CLI as a module.
    sys.modules.setdefault((__package__ + "." if __package__ else "") + "report_snapshot", sys.modules[__name__])
    raise SystemExit(main())
