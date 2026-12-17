"""Execute remote-agent regressions locally with every external operation stubbed."""
import ast
from concurrent.futures import ThreadPoolExecutor
import importlib.util
import io
import time
from types import SimpleNamespace
from unittest.mock import patch
import json
import os
from pathlib import Path
import tempfile
import unittest

SOURCE = Path(__file__).resolve().parents[1] / "assets" / "remote_agent.py"
TREE = ast.parse(SOURCE.read_text(encoding="utf-8"))
FUNCTIONS = {node.name: node for node in TREE.body if isinstance(node, ast.FunctionDef)}
DOMAINS = next(ast.literal_eval(node.value) for node in TREE.body
               if isinstance(node, ast.Assign)
               and any(isinstance(target, ast.Name) and target.id == "ANTI_CHINA_DOMAINS" for target in node.targets))


def sandbox(root):
    # Load production definitions up to the stdin RPC dispatcher.
    ctx = {}
    exec(compile(SOURCE.read_text(encoding="utf-8").split("HANDLERS = {")[0], str(SOURCE), "exec"), ctx)
    ctx.update(LEDGER_DIR=str(root), LEDGER_JSON_PATH=str(root / "traffic_ledger.json"),
               LEDGER_FALLBACK_JSON_PATH=str(root / "fallback.json"),
               LEDGER_BIN_PATH=str(root / "ledger.py"), LEDGER_SH_BIN_PATH=str(root / "ledger.sh"),
               LEDGER_SERVICE_PATH=str(root / "ledger.service"), CONFIG_PATH=str(root / "config.json"),
               METRICS_HISTORY_PATH=str(root / "metrics_history.jsonl"),
               STORAGE_POLICY_PATH=str(root / "storage_policy.json"),
               run_cmd=lambda cmd, timeout=8: ("active", "", 0) if cmd[-1] == "nodedeck-telemetry" else ("", "", 1))
    return ctx


def make_daemon(root):
    spec = importlib.util.spec_from_file_location("telemetry", SOURCE.with_name("nodedeck_telemetry_v3.py"))
    mod = importlib.util.module_from_spec(spec)
    with patch.dict(os.environ, NODEDECK_DATA_DIR=str(root)):
        spec.loader.exec_module(mod)
    return mod


def make_agent(config_path):
    namespace = {"json": json, "os": os, "CONFIG_PATH": str(config_path),
                 "SINGBOX_DIR": str(config_path.parent), "ANTI_CHINA_DOMAINS": DOMAINS,
                 "BACKUP_PREFIX": "config.json.bak.", "MAX_BACKUP_VIEW": 12,
                 "get_sb_ver": lambda: "sing-box version 1.12.14",
                 "get_wg_tunnel_info": lambda: None,
                 "load_disabled_users": lambda: [], "sync_user_audit_rules": lambda config: None}
    selected = [FUNCTIONS[name] for name in ("_is_antichina_rule", "is_antichina_enabled",
                                            "handle_mutate", "handle_sb_config")]
    exec(compile(ast.Module(body=selected, type_ignores=[]), str(SOURCE), "exec"), namespace)
    namespace["atomic_apply_config"] = lambda config, **kwargs: config_path.write_text(json.dumps(config), encoding="utf-8") or "demo-backup"
    return namespace


class RemoteAgentRegressions(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix="nodedeck-agent-test-")
        self.addCleanup(self.directory.cleanup)
        self.config_path = Path(self.directory.name) / "config.json"
        self.agent = make_agent(self.config_path)

    def write_config(self, rules):
        self.config_path.write_text(json.dumps({"inbounds": [{"users": []}], "route": {"rules": rules}}), encoding="utf-8")

    def run_daemon_ticks(self, failed_tick=None):
        root = self.config_path.parent
        daemon = make_daemon(root)
        clock = {"tick": 0, "now": 1_800_000_000.0, "net_reads": 0}
        open_file = open

        def fake_open(path, *args, **kwargs):
            if path == "/proc/net/dev":
                clock["net_reads"] += 1
                value = clock["net_reads"] * 1000
                return io.StringIO(f"head\nhead\neth0: {value} 10 0 0 0 0 0 0 {value * 2} 20 0 0\n")
            if path == "/sys/class/net/eth0/ifindex":
                return io.StringIO("2\n")
            return open_file(path, *args, **kwargs)

        def wait_for_tick(manifest, slot):
            clock["tick"] += 1
            clock["now"] = float(slot)
            if clock["tick"] > 3:
                daemon.RUNNING = False
            return False

        def disk_stats():
            if clock["tick"] == failed_tick:
                raise TypeError("transient\nproc failure")
            return {"readonly": False, "free": 2_000_000_000, "usedPct": 10.0}

        errors = io.StringIO()
        targets = {carrier: {"host": "192.0.2.1", "proto": "icmp"} for carrier in ("ct", "cu", "cm")}
        with patch.object(daemon, "open", fake_open, create=True), \
             patch.object(daemon.signal, "signal"), \
             patch.object(daemon, "time", SimpleNamespace(time=lambda: clock["now"], monotonic=lambda: clock["now"])), \
             patch.object(daemon, "wait_for_sample_slot", wait_for_tick), \
             patch.object(daemon, "read_default_iface", return_value="eth0"), \
             patch.object(daemon, "read_cpu_jiffies", side_effect=lambda: (clock["now"] * 10, clock["now"] * 2)), \
             patch.object(daemon, "read_snmp_tcp", return_value={"outSegs": 100, "retransSegs": 1}), \
             patch.object(daemon, "read_mem_pct", return_value=20.0), \
             patch.object(daemon, "read_disk_stats", disk_stats), \
             patch.object(daemon, "compute_dir_bytes", return_value=0), \
             patch.object(daemon, "load_targets", return_value={"enabled": True, "revision": "rev-test", "targets": targets}), \
             patch.object(daemon, "execute_single_probe", return_value=(daemon.CODE_OK, 10_000, "v4")), \
             patch.object(daemon, "ICMP_INTERVAL_SEC", 30), \
             patch.object(daemon.sys, "stderr", errors):
            # Non-string legacy callers fall back to the real proc path.
            self.assertEqual(daemon.read_net_dev(None)["iface"], "eth0")
            daemon.daemon_loop()
        metrics = [json.loads(line) for line in Path(daemon.METRICS_V3_PATH).read_text().splitlines()]
        probes = [json.loads(line) for line in Path(daemon.PROBE_V3_PATH).read_text().splitlines()]
        return metrics, probes, errors.getvalue()

    def test_v221_daemon_three_ticks_keep_epoch_and_network_deltas(self):
        metrics, probes, errors = self.run_daemon_ticks()
        self.assertEqual(errors, "")
        self.assertEqual(len(metrics), 3)
        self.assertEqual(len(probes), 3)
        self.assertEqual(len({row["e"] for row in metrics + probes}), 1)
        self.assertEqual(len({row["sessionEpoch"] for row in probes}), 1)
        self.assertTrue(all(row["x"][3:] == [1000, 2000] for row in metrics))
        for carrier in ("ct", "cu", "cm"):
            self.assertEqual([row["carrierSeq"][carrier] for row in probes], [1, 2, 3])
        self.assertEqual([row["q"] for row in metrics], [1, 2, 3])
        self.assertTrue(all(row["iface"] == "eth0" for row in metrics))

    def test_v221_daemon_recovers_after_single_tick_exception(self):
        metrics, probes, errors = self.run_daemon_ticks(failed_tick=2)
        self.assertEqual(len(metrics), 2)
        self.assertEqual(len(probes), 2)
        self.assertEqual(len({row["e"] for row in metrics + probes}), 1)
        self.assertEqual(len(errors.splitlines()), 1)
        self.assertIn("TypeError: transient proc failure", errors)
        self.assertEqual(metrics[1]["t"] - metrics[0]["t"], 60)
        self.assertEqual(metrics[1]["d"], 60_000)
        self.assertTrue(all(row["x"][3:] == [1000, 2000] for row in metrics))
        for carrier in ("ct", "cu", "cm"):
            self.assertEqual([row["carrierSeq"][carrier] for row in probes], [1, 2])

    def test_t1_concurrent_cpu_and_light_overview(self):
        root = self.config_path.parent
        v3 = root / "v3"
        v3.mkdir()
        (v3 / "metrics_history.jsonl").write_text(json.dumps({"t": int(time.time()), "x": [135]}))
        ctx = sandbox(root)
        ctx["read_cpu_stat"] = lambda: (52, 120)
        with ThreadPoolExecutor(max_workers=8) as pool:
            self.assertEqual(list(pool.map(lambda _: ctx["get_cpu_pct"](), range(20))), [(13.5, "history")] * 20)
        ctx["STATE"]["cpu_last_ts"] = 0
        self.assertEqual(ctx["get_cpu_pct"](), (13.5, "jiffies"))
        ctx["STATE"].update(cpu_prev=None, cpu_last_ts=None, cpu_last_pct=None)
        (v3 / "metrics_history.jsonl").unlink()
        with patch("time.sleep") as pause:
            self.assertEqual(ctx["get_cpu_pct"](), (None, "jiffies"))
            pause.assert_called_once_with(0.20)
        dev = "head\nhead\nwg0: 9900 1 0 0 0 0 0 0 1000 1 0 0\neth0: 20 1 0 0 0 0 0 0 10 1 0 0\n"
        files = {"/proc/net/route": "wg0 00000000\neth0 00000000\n", "/proc/net/dev": dev,
                 "/proc/meminfo": "MemTotal: 4096 kB\nMemFree: 512 kB\n", "/proc/uptime": "45 5"}
        def fake_open(path, *args, **kwargs):
            if path in files:
                return io.StringIO(files[path])
            raise FileNotFoundError(path)
        ctx.update(open=fake_open, get_security_info=self.fail, get_vnstat_monthly=self.fail,
                   get_os_name=lambda: "test", load_disabled_users=list, get_tcp_retrans=dict,
                   get_udp_stats=dict, get_conntrack_info=dict)
        with patch.object(os, "getloadavg", lambda: (0, 0, 0), create=True), \
             patch.object(os, "uname", lambda: SimpleNamespace(release="test"), create=True):
            overview = ctx["handle_overview"]({"light": True})
        self.assertTrue(overview["light"])
        self.assertEqual(overview["network"]["iface"], "eth0")
        self.assertEqual(overview["network"]["rxBytes"], 20)
        self.assertTrue(all(k in overview for k in ("cpu", "disk", "memory", "storageHealth", "monotonicSec", "agentEpoch")))
        daemon = make_daemon(root)
        (root / "route").write_text("Iface Destination Gateway Flags\nwg0 00000000 0 3\neth0 00000000 0 3\n")
        self.assertEqual(daemon.read_default_iface(str(root / "route")), "eth0")
        self.assertEqual(daemon.next_sample_slot(60.3), 90)

    def test_t7_storage_health_and_clock_skew_paging(self):
        root = self.config_path.parent
        ctx = sandbox(root)
        (root / "v3").mkdir()
        f = root / "v3" / "metrics_history.jsonl"
        now = int(time.time())
        f.write_text("".join(json.dumps({"t": now + dt}) + "\n" for dt in (-950, -30, 0, 120)))
        page = ctx["handle_telemetry_page"]({"lookbackSec": 900, "toSec": now - 7200, "maxRows": 1})
        self.assertEqual(page["rows"], [{"t": now - 30}])
        self.assertEqual(ctx["handle_telemetry_page"]({"lookbackSec": 900, "cursor": page["nextCursor"]})["rows"], [{"t": now}])
        self.assertEqual(page["storageHealth"]["guard"], "v3_healthy")
        self.assertEqual(page["storageHealth"]["guardStatus"], "ok")
        os.utime(f, (now - 600, now - 600))
        self.assertEqual(ctx["_read_vps_storage_health"]()["guard"], "v3_zombie")
        ctx["run_cmd"] = lambda *args, **kwargs: ("", "", 1)
        self.assertEqual(ctx["_read_vps_storage_health"]()["guard"], "none")
        legacy = {"installed": True, "active": True, "version": 2, "updatedAt": now}
        self.assertEqual(ctx["_read_vps_storage_health"](legacy)["guard"], "v2_only")

    def test_t8_daemon_ack_and_rotation_with_live_appends(self):
        root = self.config_path.parent
        ctx = sandbox(root)
        daemon = make_daemon(root)
        (root / "v3").mkdir()
        manifest = {"controlVersion": 1}
        daemon.atomic_write_json(daemon.MANIFEST_PATH, manifest)
        protected = [self.config_path, root / "traffic_ledger.json"]
        for p in protected:
            p.write_bytes(b'{"users":{}}')
        for path in (daemon.PROBE_V3_PATH, daemon.METRICS_V3_PATH, ctx["METRICS_HISTORY_PATH"]):
            Path(path).write_bytes(b'{"t":1}\n')
        def writer():
            deadline = time.monotonic() + 2
            while time.monotonic() < deadline:
                daemon.append_history(daemon.PROBE_V3_PATH, {"t": 2})
                if daemon.process_control(manifest):
                    daemon.append_history(daemon.PROBE_V3_PATH, {"t": 3})
                    return
                time.sleep(.01)
            self.fail("request did not reach daemon")
        with ThreadPoolExecutor(max_workers=1) as pool:
            for action in ("prune_probes", "prune_metrics", "purge_history", "set_policy"):
                task = pool.submit(writer)
                result = ctx["handle_ledger_manage"]({"action": action, "retentionDays": 3})
                task.result()
                self.assertTrue(result["applied"])
                self.assertFalse(list((root / "v3").glob("*.bak")))
                self.assertEqual([p.read_bytes() for p in protected], [b'{"users":{}}'] * 2)
                lines = Path(daemon.PROBE_V3_PATH).read_text().splitlines()
                self.assertEqual([json.loads(line)["t"] for line in lines][-1], 3)
                if action == "prune_probes":
                    self.assertEqual(Path(daemon.METRICS_V3_PATH).read_bytes(), b'{"t":1}\n')
                if action == "prune_metrics":
                    self.assertEqual(Path(daemon.METRICS_V3_PATH).stat().st_size, 0)
                    self.assertEqual(Path(ctx["METRICS_HISTORY_PATH"]).stat().st_size, 0)

    def test_t9_no_ack_preserves_inode_and_reports_pending(self):
        root = self.config_path.parent
        ctx = sandbox(root)
        ctx["CONTROL_TIMEOUT_SEC"] = .05
        (root / "v3").mkdir()
        f = root / "v3" / "probe_history.jsonl"
        f.write_bytes(b'{"t":1}\n')
        inode = f.stat().st_ino
        (root / "v3" / "ack.json").write_text('{"reqId":"old","applied":true}')
        result = ctx["handle_ledger_manage"]({"action": "prune_probes"})
        self.assertFalse(result["applied"])
        self.assertEqual(result["reason"], "daemon_no_ack")
        self.assertEqual((f.stat().st_ino, f.stat().st_size), (inode, 0))
        self.assertFalse((root / "v3" / "control.json").exists())

    def test_t9_busy_writer_and_expired_control_do_not_erase_new_rows(self):
        root = self.config_path.parent
        ctx = sandbox(root)
        ctx["CONTROL_TIMEOUT_SEC"] = .02
        daemon = make_daemon(root)
        v3 = root / "v3"
        v3.mkdir()
        history = v3 / "probe_history.jsonl"
        history.write_bytes(b'{"t":8}\n')
        with daemon.history_lock():
            result = ctx["handle_ledger_manage"]({"action": "prune_probes"})
            self.assertFalse(result["applied"])
        with ctx["directory_guard"](str(v3 / "control.lock")):
            with self.assertRaises(BlockingIOError):
                ctx["handle_ledger_manage"]({"action": "prune_probes"})
        daemon.atomic_write_json(daemon.CONTROL_PATH, {
            "reqId": "expired", "action": "rotate_probes", "expiresAt": time.time() - 1,
        })
        self.assertFalse(daemon.process_control({}))
        self.assertEqual(history.read_bytes(), b'{"t":8}\n')
        self.assertFalse((v3 / "ack.json").exists())

    def test_version_probe_recovers_after_install(self):
        responses = iter([("", "", 1), ("sing-box version 1.12.14", "", 0)])
        namespace = {"STATE": {"sb_ver": None}, "run_cmd": lambda _: next(responses),
                     "resolve_singbox_bin": lambda: "sing-box"}
        exec(compile(ast.Module(body=[FUNCTIONS["get_sb_ver"]], type_ignores=[]), str(SOURCE), "exec"), namespace)
        self.assertEqual(namespace["get_sb_ver"](), "unknown")
        self.assertEqual(namespace["get_sb_ver"](), "sing-box version 1.12.14")
        self.assertEqual(namespace["get_sb_ver"](), "sing-box version 1.12.14")

    def test_singbox_config_metadata_when_installed_and_absent(self):
        missing = self.agent["handle_sb_config"]({})
        self.assertFalse(missing["installed"])
        self.assertEqual(missing["version"], "sing-box version 1.12.14")
        self.assertEqual(missing["configPath"], str(self.config_path))
        self.assertFalse(missing["antichina"])
        self.assertEqual(missing["inbounds"], [])
        self.config_path.write_text(json.dumps({"inbounds": [], "route": {"rules": []}}), encoding="utf-8")
        installed = self.agent["handle_sb_config"]({})
        self.assertTrue(installed["installed"])
        self.assertEqual(installed["version"], missing["version"])
        self.assertEqual(installed["configPath"], missing["configPath"])

    def test_antichina_recognizes_legacy_modern_partial_and_string_rules(self):
        for mode in ({"action": "reject"}, {"outbound": "block"}):
            for domains in (DOMAINS[0], DOMAINS[:1], DOMAINS[1:4], DOMAINS):
                with self.subTest(mode=mode, domains=domains):
                    self.assertTrue(self.agent["is_antichina_enabled"]({"route": {"rules": [dict(mode, domain_suffix=domains)]}}))
        for rule in ({"action": "reject", "domain_suffix": DOMAINS[1:3]},
                     {"action": "reject", "domain_suffix": [DOMAINS[1]] * 3},
                     {"outbound": "direct", "domain_suffix": DOMAINS},
                     {"action": "reject", "domain_suffix": None}):
            self.assertFalse(self.agent["is_antichina_enabled"]({"route": {"rules": [rule]}}))

    def test_toggle_with_no_inbound(self):
        self.config_path.write_text('{"inbounds":[]}', encoding="utf-8")
        result = self.agent["handle_mutate"]({"action": "toggle_antichina", "enable": True})
        self.assertTrue(result["antichina"])

    def test_toggle_removes_legacy_and_partial_rules_and_returns_final_state(self):
        original = [{"action": "sniff"}, {"outbound": "block", "domain_suffix": DOMAINS[1:4]},
                    {"action": "reject", "domain_suffix": DOMAINS[0]},
                    {"outbound": "block", "domain_suffix": DOMAINS + ["keep.example.com"]},
                    {"action": "reject", "domain_suffix": ["example.com"]}]
        self.write_config(original)
        for enabled in (False, True, True, False):
            with self.subTest(enabled=enabled):
                response = self.agent["handle_mutate"]({"action": "toggle_antichina", "enable": enabled})
                self.assertEqual(response["antichina"], enabled)
                config = json.loads(self.config_path.read_text(encoding="utf-8"))
                self.assertEqual(self.agent["is_antichina_enabled"](config), enabled)
                rules = config["route"]["rules"]
                self.assertEqual(rules[0], {"action": "sniff"})
                self.assertIn({"action": "reject", "domain_suffix": ["example.com"]}, rules)
                self.assertIn({"outbound": "block", "domain_suffix": ["keep.example.com"]}, rules)
                self.assertEqual(sum(self.agent["_is_antichina_rule"](rule) for rule in rules), int(enabled))

    def test_vps_history_pruning_and_storage_health_guards(self):
        import shutil
        import time

        tmpdir = Path(self.directory.name) / "nodedeck_store"
        tmpdir.mkdir()
        metrics_file = tmpdir / "metrics_history.jsonl"
        ledger_file = tmpdir / "traffic_ledger.json"
        policy_file = tmpdir / "storage_policy.json"
        daemon_bin = tmpdir / "nodedeck-ledger.py"
        service_unit = tmpdir / "nodedeck-ledger.service"
        daemon_bin.write_text("#!/usr/bin/env python3\n# NODEDECK_LEDGER_SCHEMA=2\n", encoding="utf-8")
        service_unit.write_text("[Unit]\n", encoding="utf-8")
        now_sec = int(time.time())
        ledger_file.write_text(json.dumps({
            "version": 2,
            "updatedAt": now_sec - 15,
            "day": "2026-12-16",
            "month": "2026-12",
            "users": {
                "Alice": {
                    "todayUp": 100,
                    "todayDown": 200,
                    "recentIps": [{"ip": "192.0.2.15", "subnet": "192.0.2.0/24", "firstSeen": now_sec - 60, "lastSeen": now_sec - 15, "hits": 3}],
                    "peakConcurrentSubnets24h": 2,
                    "lastConcurrentAt": now_sec - 15,
                    "lastConcurrentIps": ["192.0.2.15", "198.51.100.77"],
                }
            },
            "concurrentEvents": [{"ts": now_sec - 15, "user": "Alice", "ips": ["192.0.2.15", "198.51.100.77"]}],
        }), encoding="utf-8")
        # Write 10 old points (10 days ago) and 5 recent points (last 30 mins)
        lines = [json.dumps({"t": now_sec - 10 * 86400 + i * 60, "c": 5.0, "m": 20.0, "d": 10.0, "rx": 100, "tx": 50}) for i in range(10)]
        lines += [json.dumps({"t": now_sec - (5 - i) * 300, "c": 12.5 + i, "m": 30.0, "d": 15.0, "rx": 2048, "tx": 1024}) for i in range(5)]
        metrics_file.write_text("\n".join(lines) + "\n", encoding="utf-8")

        namespace = {
            **sandbox(tmpdir),
            "json": json,
            "os": os,
            "shutil": shutil,
            "time": time,
            "datetime": __import__("datetime"),
            "LEDGER_DIR": str(tmpdir),
            "LEDGER_JSON_PATH": str(ledger_file),
            "LEDGER_FALLBACK_JSON_PATH": str(tmpdir / "fallback.json"),
            "METRICS_HISTORY_PATH": str(metrics_file),
            "STORAGE_POLICY_PATH": str(policy_file),
            "LEDGER_BIN_PATH": str(daemon_bin),
            "LEDGER_SH_BIN_PATH": str(tmpdir / "nodedeck-ledger.sh"),
            "LEDGER_SERVICE_PATH": str(service_unit),
            "LEDGER_SCHEMA_VERSION": 2,
            "HISTORY_DEFAULT_RETENTION_DAYS": 7,
            "HISTORY_ALLOWED_RETENTION_DAYS": (1, 3, 7, 14, 30),
            "HISTORY_MAX_BYTES": 2 * 1024 * 1024,
            "HISTORY_MAX_SAMPLES": 10080,
            "HISTORY_MAX_RESPONSE_POINTS": 360,
            "LOW_DISK_FREE_BYTES": 1024,
            "HIGH_DISK_USED_PCT": 99.9,
            "LEDGER_STALE_SEC": 180,
            "CONFIG_PATH": str(self.config_path),
            "VPS_LEDGER_SCRIPT": "#!/usr/bin/env python3\n# NODEDECK_LEDGER_SCHEMA=2\n",
            "_METRICS_STAT_CACHE": {"key": None, "sample_count": 0, "oldest_ts": 0, "newest_ts": 0},
            "run_cmd": lambda cmd, timeout=8: ("inactive", "", 3) if cmd[-1] == "nodedeck-telemetry" else ("active", "", 0),
        }
        exec(compile(ast.Module(body=[fn for name, fn in FUNCTIONS.items() if name != "run_cmd"], type_ignores=[]), str(SOURCE), "exec"), namespace)

        # 1. History query filters by window
        hist = namespace["handle_history"]({"hours": 24})
        self.assertEqual(len(hist["samples"]), 5)
        self.assertEqual(hist["storageHealth"]["guardStatus"], "ok")
        self.assertEqual(hist["storageHealth"]["schemaVersion"], 2)
        self.assertEqual(hist["storageHealth"]["problems"], [])

        # 2. Policy change prunes expired records immediately
        res_pol = namespace["handle_ledger_manage"]({"action": "set_policy", "retentionDays": 3})
        self.assertTrue(res_pol["ok"])
        self.assertEqual(res_pol["storageHealth"]["retentionDays"], 3)
        self.assertEqual(res_pol["storageHealth"]["sampleCount"], 5)

        # 3. Single-member month reset preserves today/total/IPs and rejects __ALL__
        ledger_before = json.loads(ledger_file.read_text(encoding="utf-8"))
        ledger_before["users"]["Alice"]["monthUp"] = 500
        ledger_before["users"]["Alice"]["monthDown"] = 900
        ledger_before["users"]["Alice"]["totalUp"] = 1200
        ledger_file.write_text(json.dumps(ledger_before), encoding="utf-8")
        with self.assertRaises(ValueError):
            namespace["handle_ledger_manage"]({"action": "reset_member_month", "username": "__ALL__"})
        res_rm = namespace["handle_ledger_manage"]({"action": "reset_member_month", "username": "Alice"})
        self.assertTrue(res_rm["ok"])
        after_rm = json.loads(ledger_file.read_text(encoding="utf-8"))
        self.assertEqual(after_rm["users"]["Alice"]["monthUp"], 0)
        self.assertEqual(after_rm["users"]["Alice"]["monthDown"], 0)
        self.assertEqual(after_rm["users"]["Alice"]["todayUp"], 100)
        self.assertEqual(after_rm["users"]["Alice"]["totalUp"], 1200)
        self.assertEqual(len(after_rm["users"]["Alice"]["recentIps"]), 1)

        # 4. Restart action succeeds and reports ok
        res_restart = namespace["handle_ledger_manage"]({"action": "restart"})
        self.assertTrue(res_restart["ok"])

        # 5. Clear IP history preserves traffic bytes
        protected = ledger_file.read_bytes()
        res_ip = namespace["handle_ledger_manage"]({"action": "clear_ip_history"})
        self.assertTrue(res_ip["ok"])
        self.assertEqual(protected, ledger_file.read_bytes())
        saved_ledger = namespace["_read_vps_ledger_status"]()
        self.assertEqual(saved_ledger["users"]["Alice"]["todayUp"], 100)
        self.assertEqual(saved_ledger["users"]["Alice"]["recentIps"], [])
        self.assertEqual(saved_ledger["concurrentEvents"], [])

        # 6. Prune metrics clears history file while keeping ledger intact
        res_prune = namespace["handle_ledger_manage"]({"action": "prune_metrics"})
        self.assertTrue(res_prune["ok"])
        self.assertEqual(res_prune["storageHealth"]["sampleCount"], 0)
        self.assertEqual(json.loads(ledger_file.read_text(encoding="utf-8"))["users"]["Alice"]["todayDown"], 200)

    def test_close_conn_blocks_wildcard_and_member_kill_targets_single_user(self):
        import io
        import re
        import urllib.error
        import urllib.request

        self.config_path.write_text(
            json.dumps({
                "inbounds": [{"users": [{"name": "Alice"}, {"name": "Me"}]}],
                "experimental": {"clash_api": {"external_controller": "127.0.0.1:19090", "secret": "s"}},
            }),
            encoding="utf-8",
        )
        deleted_urls = []

        class _Resp(io.BytesIO):
            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

        def fake_urlopen(req, timeout=4):
            if req.get_method() == "DELETE":
                deleted_urls.append(req.full_url)
                if req.full_url.endswith("/c_gone"):
                    raise urllib.error.HTTPError(req.full_url, 404, "Not Found", {}, None)
                return _Resp(b"{}")
            payload = {
                "connections": [
                    {"id": "c_alice_1", "metadata": {"user": "Alice"}},
                    {"id": "c_gone", "metadata": {"user": "Alice"}},
                    {"id": "c_me_1", "metadata": {"user": "Me"}},
                ]
            }
            return _Resp(json.dumps(payload).encode("utf-8"))

        fake_urllib = type("U", (), {
            "request": type("R", (), {"Request": urllib.request.Request, "urlopen": staticmethod(fake_urlopen)}),
            "error": urllib.error,
        })
        ns = {"json": json, "re": re, "urllib": fake_urllib, "CONFIG_PATH": str(self.config_path)}
        exec(
            compile(
                ast.Module(
                    body=[FUNCTIONS["handle_close_conn"], FUNCTIONS["handle_kill_member_connections"]],
                    type_ignores=[],
                ),
                str(SOURCE),
                "exec",
            ),
            ns,
        )
        with self.assertRaises(ValueError):
            ns["handle_close_conn"]({"id": "__ALL__"})
        with self.assertRaises(ValueError):
            ns["handle_kill_member_connections"]({"username": "__ALL__"})
        res = ns["handle_kill_member_connections"]({"username": "Alice"})
        self.assertTrue(res["ok"])
        self.assertEqual(res["matched"], 2)
        self.assertEqual(res["closed"], 1)
        self.assertEqual(res["alreadyGone"], 1)
        self.assertEqual(res["failed"], 0)
        self.assertEqual(
            deleted_urls,
            ["http://127.0.0.1:19090/connections/c_alice_1", "http://127.0.0.1:19090/connections/c_gone"],
        )

    def test_v3_telemetry_daemon_snmp_paging_ssrf_and_quota(self):
        import importlib.util
        import time

        v3_path = Path(__file__).resolve().parents[1] / "assets" / "nodedeck_telemetry_v3.py"
        spec = importlib.util.spec_from_file_location("nodedeck_telemetry_v3", v3_path)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)

        # 1. Shuffled /proc/net/snmp column headers map accurately by column name
        snmp_file = Path(self.directory.name) / "snmp"
        snmp_file.write_text(
            "Tcp: ActiveOpens RetransSegs OutSegs InSegs\n"
            "Tcp: 12 35 1000 950\n",
            encoding="utf-8",
        )
        parsed = mod.read_snmp_tcp(str(snmp_file))
        self.assertEqual(parsed, {"outSegs": 1000, "retransSegs": 35})

        # 2. SSRF guard rejects private, loopback, metadata, mapped v6; allows demo doc IPs only when allow_demo=True
        for bad in ("127.0.0.1", "10.0.0.5", "169.254.169.254", "192.168.1.1", "192.0.2.10", "::1", "::ffff:127.0.0.1"):
            self.assertFalse(mod.is_globally_routable_ip(bad, allow_demo=False), bad)
        self.assertTrue(mod.is_globally_routable_ip("192.0.2.10", allow_demo=True))
        self.assertFalse(mod.is_globally_routable_ip("203.0.113.8", allow_demo=False))

        # 3. Paginated stream reads ALL 420 legacy v2 records without 360-point pre-sampling, keeping unique peak
        root = Path(self.directory.name) / "v3_root"
        v3_dir = root / "v3"
        v3_dir.mkdir(parents=True)
        mod.ROOT_DIR = str(root)
        mod.V3_DIR = str(v3_dir)
        mod.METRICS_V3_PATH = str(v3_dir / "metrics_history.jsonl")
        mod.PROBE_V3_PATH = str(v3_dir / "probe_history.jsonl")
        mod.LEGACY_METRICS_PATH = str(root / "metrics_history.jsonl")
        mod.LEDGER_JSON_PATH = str(root / "traffic_ledger.json")
        mod.LEDGER_JSON_PATH_FILE = Path(mod.LEDGER_JSON_PATH)
        mod.LEDGER_JSON_PATH_FILE.write_text('{"version":2,"users":{"Alice":{"monthDown":999}}}\n', encoding="utf-8")

        now_sec = int(time.time())
        legacy_lines = []
        for i in range(420):
            rx_val = 9_999_999 if i == 210 else 1000
            legacy_lines.append(json.dumps({"t": now_sec - (420 - i) * 60, "c": 10.0, "m": 30.0, "rx": rx_val, "tx": 500}))
        Path(mod.LEGACY_METRICS_PATH).write_text("\n".join(legacy_lines) + "\n", encoding="utf-8")

        page = mod.read_paged_stream("metrics", now_sec - 30_000, now_sec + 60, 0, 512)
        self.assertEqual(len(page["rows"]), 420)
        self.assertTrue(any(r.get("rx") == 9_999_999 for r in page["rows"]))

        # 4. Quota enforcement trims oversized v3 metrics without touching traffic_ledger.json
        v3_lines = [
            json.dumps({"v": 3, "t": now_sec - (1000 - i) * 30, "w": 30, "e": 1, "q": i, "i": 0, "d": 30000, "x": [100, 300, 100, 500, 500], "k": [100, 1, 10, 0, 0, 10, 0, 0]})
            for i in range(1000)
        ]
        Path(mod.METRICS_V3_PATH).write_text("\n".join(v3_lines) + "\n", encoding="utf-8")
        mod.enforce_quota_and_retention({"retentionDays": 7, "maxBytes": 300 * 1024})
        self.assertLessEqual(os.path.getsize(mod.METRICS_V3_PATH), 120 * 1024)
        self.assertEqual(json.loads(Path(mod.LEDGER_JSON_PATH).read_text(encoding="utf-8"))["users"]["Alice"]["monthDown"], 999)


if __name__ == "__main__":
    unittest.main()
