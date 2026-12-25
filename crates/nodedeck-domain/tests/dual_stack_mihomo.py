"""Check first-match routing in an isolated Mihomo using only loopback sockets.

Run the export_revision7 fixture first. Only the generated rule expressions are
reused. Synthetic inline sets and reject-only groups prevent downloads, health
checks and actual outbound traffic. The host's TUN and DNS settings stay idle.
"""

import base64
import ipaddress
import json
import queue
import re
import socket
import struct
import subprocess
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3] / "target" / "health-mihomo"
BINARY = ROOT / "mihomo-windows-amd64-compatible.exe"
FIXTURE = ROOT / "dual-stack-tun" / "synthetic.yaml"
LOOPBACK = "127.0.0.1"


def isolated_config(port):
    # The exporter writes each rule as a single JSON-quoted YAML list item.
    body = FIXTURE.read_text(encoding="utf-8").split("\nrules:\n", 1)[1].split("\n\n", 1)[0]
    rules = [json.loads(line.removeprefix("  - ")) for line in body.splitlines()]
    assert rules[-1] == "MATCH,落地出口"
    actions = {"DIRECT": "LocalDirect", "REJECT": "LocalReject", "落地出口": "LocalExit"}
    routed = []
    providers = {}
    for rule in rules:
        plain = rule.removesuffix(",no-resolve")
        condition, action = plain.rsplit(",", 1)
        routed.append(f"{condition},{actions[action]}{rule[len(plain):]}")
        for name in re.findall(r"(?:^|\()RULE-SET,([^,)]+)", condition):
            if name.endswith("_ip"):
                providers[name] = {"type": "inline", "behavior": "ipcidr", "payload": ["192.0.2.253/32"]}
            else:
                domain = name.replace("_", "-") + ".example.com"
                providers[name] = {"type": "inline", "behavior": "domain", "payload": ["+." + domain]}
    providers["cn_ip"]["payload"] = ["192.0.2.0/25", "2001:db8:2::/48"]
    providers["cn_domain"]["payload"] = ["+.domestic.example.com"]
    return {
        "mode": "rule",
        "log-level": "info",
        "ipv6": True,
        "socks-port": port,
        "allow-lan": False,
        "bind-address": LOOPBACK,
        "tun": {"enable": False},
        "find-process-mode": "off",
        "dns": {"enable": True, "default-nameserver": ["127.0.0.1:9"], "nameserver": ["127.0.0.1:9"]},
        "proxy-groups": [
            {"name": name, "type": "select", "proxies": ["REJECT"]} for name in actions.values()
        ],
        "rule-providers": providers,
        "rules": routed + ["MATCH,REJECT"],
    }


def address(host):
    try:
        ip = ipaddress.ip_address(host)
    except ValueError:
        raw = host.encode("ascii")
        return bytes([3, len(raw)]) + raw
    return bytes([1 if ip.version == 4 else 4]) + ip.packed


def probe(port, protocol, host, destination, wait_for):
    packet = address(host) + struct.pack("!H", destination)
    with socket.create_connection((LOOPBACK, port), timeout=3) as control, control.makefile("rb") as replies:
        control.sendall(b"\x05\x01\x00")
        assert replies.read(2) == b"\x05\x00"
        if protocol == "tcp":
            control.sendall(b"\x05\x01\x00" + packet)
            return wait_for("[TCP]")
        control.sendall(b"\x05\x03\x00\x01" + bytes(6))
        reply = replies.read(10)
        assert reply[:4] == b"\x05\x00\x00\x01"
        relay = struct.unpack("!H", reply[-2:])[0]
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
            udp.bind((LOOPBACK, 0))
            udp.sendto(bytes(3) + packet + b"fixture", (LOOPBACK, relay))
            return wait_for("[UDP]")


def cases():
    for host, port, cidr in [
        ("203.0.113.10", 3478, "203.0.113.10/32"),
        ("198.51.100.20", 5349, "198.51.100.20/32"),
        ("2001:db8:1::10", 19302, "2001:db8:1::10/128"),
        ("192.168.1.2", 3478, "192.168.0.0/16"),
        ("::1", 3478, "::1/128"),
        ("fd00::7", 5349, "fc00::/7"),
        ("fe80::7", 19303, "fe80::/10"),
        ("ff02::1", 3479, "ff00::/8"),
    ]:
        yield "udp", host, port, "LocalDirect", f"IPCIDR({cidr})"
    yield "udp", "stun.qq.com", 3478, "LocalDirect", "DomainSuffix(qq.com)"
    yield "udp", "voice.wechat.com", 19303, "LocalDirect", "DomainSuffix(wechat.com)"
    yield "udp", "stun.hitv.com", 3479, "LocalDirect", "DomainSuffix(stun.hitv.com)"
    yield "udp", "call.domestic.example.com", 5349, "LocalDirect", "RuleSet(cn_domain)"
    yield "udp", "192.0.2.11", 3478, "LocalDirect", "RuleSet(cn_ip)"
    yield "udp", "2001:db8:2::2", 19309, "LocalDirect", "RuleSet(cn_ip)"
    yield "tcp", "2001:db8:2::2", 443, "LocalDirect", "RuleSet(cn_ip)"
    yield "udp", "stun.l.google.com", 443, "LocalReject", "DomainSuffix(stun.l.google.com)"
    yield "tcp", "stun.cloudflare.com", 443, "LocalReject", "DomainSuffix(stun.cloudflare.com)"
    yield "udp", "2001:db8:3::2", 3478, "LocalReject", "AND("
    for protocol in ("udp", "tcp"):
        yield protocol, "2001:db8:3::2", 443, "LocalExit", "Match"
    yield "tcp", "192.0.2.200", 3478, "LocalExit", "Match"
    for port in (19301, 19310, 443):
        yield "udp", "192.0.2.200", port, "LocalExit", "Match"
    for port in (3478, 3479, 5349, *range(19302, 19310)):
        yield "udp", "192.0.2.200", port, "LocalReject", "AND("


def main():
    if not __debug__:
        raise RuntimeError("Run with Python assertions enabled")
    version = subprocess.check_output([BINARY, "-v"], text=True, timeout=5)
    assert "Mihomo Meta v1.19.35 " in version
    work = FIXTURE.parent / "route-fixture"
    work.mkdir(exist_ok=True)
    with socket.socket() as listener:
        listener.bind((LOOPBACK, 0))
        port = listener.getsockname()[1]
    encoded = base64.b64encode(json.dumps(isolated_config(port)).encode()).decode("ascii")
    events = queue.Queue()

    def read_logs(stream):
        for line in stream:
            events.put(line.decode("utf-8", "replace").strip())

    def wait_for(marker):
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            try:
                line = events.get(timeout=0.2)
            except queue.Empty:
                if process.poll() is not None:
                    break
                continue
            if marker in line:
                return line
        raise AssertionError(f"missing Mihomo event {marker}")

    process = subprocess.Popen(
        [BINARY, "-d", work, "-config", encoded],
        cwd=work,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        creationflags=subprocess.CREATE_NO_WINDOW,
    )
    try:
        threading.Thread(target=read_logs, args=(process.stdout,), daemon=True).start()
        assert f"{LOOPBACK}:{port}" in wait_for("SOCKS proxy listening")
        checks = list(cases())
        for protocol, host, target, action, match in checks:
            line = probe(port, protocol, host, target, wait_for)
            assert f"match {match}" in line and f"using {action}[REJECT]" in line, (host, target, line)
        print(f"Mihomo v1.19.35: {len(checks)} synthetic first-match checks passed")
    finally:
        process.terminate()
        process.wait(timeout=5)


if __name__ == "__main__":
    main()
