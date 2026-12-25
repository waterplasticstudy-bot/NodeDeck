"""Short-lived, read-only SS relay check. Only status codes leave this host."""
import contextlib
import http.client
import ipaddress
import json
import os
from pathlib import Path
import signal
import socket
import ssl
import subprocess
import time
from urllib.parse import urlsplit


def service_config(path):
    """Only trust the known single-file systemd layouts. Never guess how fragments merge."""
    pid = subprocess.check_output(
        ["systemctl", "show", "sing-box", "-p", "MainPID", "--value"],
        stderr=subprocess.DEVNULL, timeout=2, text=True,
    ).strip()
    if not pid.isdigit() or int(pid) <= 0:
        return None
    argv = Path("/proc", pid, "cmdline").read_bytes().decode().split("\0")
    files = []
    for index, arg in enumerate(argv):
        if arg in ("-c", "--config"):
            files.append(Path(argv[index + 1]).resolve())
        elif arg in ("-C", "--config-directory"):
            files.extend(p.resolve() for p in Path(argv[index + 1]).glob("*.json"))
        elif arg.startswith(("--config=", "--config-directory=")):
            raise ValueError
    if files != [Path(path).resolve()]:
        raise ValueError
    with open(path, encoding="utf-8") as stream:
        return json.load(stream)


def check_route(config, expected, port):
    """Reject alternate routes before issuing any external request."""
    route = config.get("route", {})
    tag = route.get("final")
    choices = [item for item in config.get("outbounds", []) if item.get("tag") == tag]
    if not tag or len(choices) != 1:
        return "routeMismatch"
    outbound = choices[0]
    if (outbound.get("type") != "shadowsocks" or not outbound.get("method", "").startswith("2022-")
            or outbound.get("server") != expected or outbound.get("server_port") != port
            or outbound.get("detour") or outbound.get("plugin")):
        return "routeMismatch"
    resolve_rules = []
    for rule in route.get("rules", []):
        action = rule.get("action", "route")
        if action == "route":
            if rule.get("outbound") != tag:
                return "routeMismatch"
        elif action not in ("sniff", "resolve", "reject") or "outbound" in rule:
            return "routeMismatch"
        if action == "resolve":
            resolve_rules.append(rule)
    dns = config.get("dns", {})
    servers = dns.get("servers", [])
    resolver = route.get("default_domain_resolver")
    if isinstance(resolver, dict):
        resolver = resolver.get("server")
    if not isinstance(resolver, str) or not resolver:
        return "dnsMismatch"
    defaults = [server for server in servers if server.get("tag") == resolver]
    if len(defaults) != 1 or defaults[0].get("detour") != tag:
        return "dnsMismatch"
    # SS-2022 can pass the original domain to the landing host for resolution.
    # Without a resolve action, unrelated DNS servers are outside this path.
    if not resolve_rules:
        return "ok"
    server = defaults[0]
    if (len(servers) != 1 or dns.get("rules") or dns.get("final", resolver) != resolver
            or any(rule.get("server", resolver) != resolver for rule in resolve_rules)
            or server.get("type") not in ("udp", "tcp", "tls", "https", "quic", "h3")):
        return "dnsMismatch"
    try:
        if not ipaddress.ip_address(server.get("server")).is_global:
            return "dnsMismatch"
    except ValueError:
        return "dnsMismatch"
    return "ok"


def trace(port, url, expected, timeout):
    """TLS identity is that of the fixed diagnostic endpoint, never the local forwarder."""
    endpoint = urlsplit(url)
    deadline = time.monotonic() + timeout
    while True:
        try:
            conn = socket.create_connection(("127.0.0.1", port), timeout=timeout)
            break
        except ConnectionRefusedError:
            if time.monotonic() >= deadline:
                raise
            time.sleep(0.05)
    with conn, ssl.create_default_context().wrap_socket(conn, server_hostname=endpoint.hostname) as tls:
        tls.sendall(("GET " + endpoint.path + " HTTP/1.1\r\nHost: " + endpoint.hostname
                     + "\r\nConnection: close\r\n\r\n").encode("ascii"))
        with http.client.HTTPResponse(tls) as response:
            response.begin()
            if response.status != 200:
                return "failed"
            addresses = [line[3:] for line in response.read(4096).decode().splitlines() if line.startswith("ip=")]
            if len(addresses) != 1:
                return "failed"
            return "ok" if ipaddress.ip_address(addresses[0]) == ipaddress.ip_address(expected) else "mismatch"


def run_checks(config, expected, urls, timeout):
    # Fixed-destination loopback forwards, never a general proxy. No controller, storage or key files.
    isolated = {name: config[name] for name in ("outbounds", "dns", "route")}
    isolated["log"] = {"disabled": True}
    isolated["inbounds"] = []
    with contextlib.ExitStack() as stack:
        for index, url in enumerate(urls):
            sock = stack.enter_context(socket.socket())
            sock.bind(("127.0.0.1", 0))
            isolated["inbounds"].append({
                "type": "direct", "tag": "health-" + str(index), "listen": "127.0.0.1",
                "listen_port": sock.getsockname()[1], "network": "tcp",
                "override_address": urlsplit(url).hostname, "override_port": 443,
            })
    # An independent watchdog also terminates the child on abrupt SSH disconnection.
    with subprocess.Popen(
        ["timeout", "-k", "1", str(3 * timeout), "sing-box", "run", "-c", "stdin"],
        stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True,
    ) as child:
        try:
            child.stdin.write(json.dumps(isolated).encode())
            child.stdin.close()
            results = []
            for inbound, url in zip(isolated["inbounds"], urls):
                if child.poll() is not None:
                    raise RuntimeError
                try:
                    results.append(trace(inbound["listen_port"], url, expected, timeout))
                except (OSError, ValueError, http.client.HTTPException):
                    results.append("failed")
            if child.poll() is not None:
                raise RuntimeError
            return results
        finally:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(child.pid, signal.SIGTERM)
            try:
                child.wait(timeout=1)
            except subprocess.TimeoutExpired:
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(child.pid, signal.SIGKILL)


def inspect(options):
    config = service_config(options["path"])
    if config is None:
        return "serviceDown"
    port = options["port"]
    if options["landing"]:
        if not any(item.get("type") == "shadowsocks" and item.get("method", "").startswith("2022-")
                   and item.get("listen_port") == port for item in config.get("inbounds", [])):
            return "routeMismatch"
        sockets = subprocess.check_output(["ss", "-Hlnptu"], timeout=2, text=True, stderr=subprocess.DEVNULL)
        protocols = {line.split()[0] for line in sockets.splitlines()
                     if "sing-box" in line and line.split()[4].endswith(":" + str(port))}
        return "listening" if {"tcp", "udp"} <= protocols else "listenerMissing"
    expected = options["expected"]
    status = check_route(config, expected, port)
    if status != "ok":
        return status
    business, domain = run_checks(config, expected, options["urls"], options["timeout"])
    if "mismatch" in (business, domain):
        return "exitMismatch"
    if business != "ok":
        return "probeFailed"
    return "ok" if domain == "ok" else "domainFailed"


if __name__ == "__main__":
    try:
        print(json.dumps(inspect(OPTIONS)))
    except Exception:
        print(json.dumps("unverified"))
