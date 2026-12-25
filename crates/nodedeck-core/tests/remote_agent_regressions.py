"""Execute remote-agent regressions locally with every external operation stubbed."""
import ast
from concurrent.futures import ThreadPoolExecutor
import datetime
import importlib.util
import io
import time
import threading
from types import SimpleNamespace
from unittest.mock import Mock, patch
import json
import os
from pathlib import Path
import tempfile
import unittest

SOURCE = Path(__file__).resolve().parents[1] / "assets" / "remote_agent.py"
SOURCE_TEXT = SOURCE.read_text(encoding="utf-8")
DEFINITIONS = compile(SOURCE_TEXT.split("HANDLERS = {")[0], str(SOURCE), "exec")
TREE = ast.parse(SOURCE_TEXT)
FUNCTIONS = {node.name: node for node in TREE.body if isinstance(node, ast.FunctionDef)}
DOMAINS = next(ast.literal_eval(node.value) for node in TREE.body
               if isinstance(node, ast.Assign)
               and any(isinstance(target, ast.Name) and target.id == "ANTI_CHINA_DOMAINS" for target in node.targets))


def sandbox(root):
    # Load production definitions up to the stdin RPC dispatcher.
    ctx = {}
    exec(DEFINITIONS, ctx)
    ctx.update(LEDGER_DIR=str(root), LEDGER_JSON_PATH=str(root / "traffic_ledger.json"),
               LEDGER_FALLBACK_JSON_PATH=str(root / "fallback.json"),
               LEDGER_BIN_PATH=str(root / "ledger.py"), LEDGER_SH_BIN_PATH=str(root / "ledger.sh"),
               LEDGER_SERVICE_PATH=str(root / "ledger.service"), CONFIG_PATH=str(root / "config.json"),
               SINGBOX_DIR=str(root), DISABLED_USERS_PATH=str(root / "disabled_users.archive"),
               CERT_DIR=str(root / "certs"), ACME_DATA_DIR=str(root / "acme"),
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
    # Keep real locking, temp files, backups, config parsing and rollback. Only host operations are stubbed.
    ctx = sandbox(config_path.parent)
    ctx.update(os=SimpleNamespace(**vars(os)), shutil=SimpleNamespace(**vars(ctx["shutil"])),
               subprocess=SimpleNamespace(Popen=Mock(), DEVNULL=ctx["subprocess"].DEVNULL),
               run_cmd=Mock(return_value=("", "", 0)),
               resolve_singbox_bin=lambda: "sing-box", get_sb_ver=lambda: "sing-box version 1.12.14",
               _restart_singbox=Mock())
    ctx["os"].chown = Mock()
    ctx["shutil"].which = lambda _name: None
    return ctx


class RemoteAgentRegressions(unittest.TestCase):
    def test_overview_reuses_one_audit_snapshot_and_health(self):
        with tempfile.TemporaryDirectory(prefix="nodedeck-overview-") as root:
            ctx = sandbox(Path(root))
            config_path = Path(root) / "config.json"
            config_path.write_text(json.dumps({"experimental": {"clash_api": {
                "external_controller": "127.0.0.1:9090"}}}), encoding="utf-8")
            audit = {"enabled": True, "connections": [], "userSummary": {},
                     "storageHealth": {"marker": "same-audit"}}
            calls = []
            ctx.update(get_cpu_pct=lambda: (2.0, "test"), get_iface=lambda: "eth0",
                       get_os_name=lambda: "test", get_tcp_retrans=lambda: {},
                       get_udp_stats=lambda: {}, get_tcp_states=lambda: {},
                       get_conntrack_info=lambda: {}, get_vnstat_monthly=lambda iface: {},
                       get_security_info=lambda **kwargs: {}, get_sb_ver=lambda: "test",
                       load_disabled_users=lambda: [], is_antichina_enabled=lambda cfg: False,
                       get_wg_tunnel_info=lambda **kwargs: None, recent_wg_latency=lambda: None,
                       handle_audit=lambda params: calls.append(params) or audit,
                       _overview_storage_health=lambda light: {"marker": "light"})
            real_open = open
            proc = {"/proc/meminfo": "MemTotal: 100 kB\nMemAvailable: 50 kB\n",
                    "/proc/uptime": "100.0 0.0", "/proc/net/dev": "header\nheader\n"}
            def fake_open(path, *args, **kwargs):
                return io.StringIO(proc[str(path)]) if str(path) in proc else real_open(path, *args, **kwargs)
            ctx["open"] = fake_open
            ctx["os"] = SimpleNamespace(path=os.path, cpu_count=lambda: 2,
                                        getloadavg=lambda: (0.1, 0.1, 0.1),
                                        uname=lambda: SimpleNamespace(release="test"))
            full = ctx["handle_overview"]({})
            self.assertIs(full["auditSnapshot"], audit)
            self.assertIs(full["storageHealth"], audit["storageHealth"])
            self.assertEqual(len(calls), 1)
            light = ctx["handle_overview"]({"light": True})
            self.assertIsNone(light["auditSnapshot"])
            self.assertEqual(len(calls), 1)

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix="nodedeck-agent-test-")
        self.addCleanup(self.directory.cleanup)
        self.config_path = Path(self.directory.name) / "config.json"
        self.agent = make_agent(self.config_path)

    def write_config(self, rules):
        self.config_path.write_text(json.dumps({"inbounds": [{"users": []}], "route": {"rules": rules}}), encoding="utf-8")

    def run_daemon_ticks(self, failed_tick=None, probe_block=None, without_targets=False, reload_pending=False):
        root = self.config_path.parent
        daemon = make_daemon(root)
        clock = {"tick": 0, "now": 1_800_000_000.0, "net_reads": 0}
        open_file = open
        pending_entered = threading.Event()

        def fake_open(path, *args, **kwargs):
            if path == "/proc/net/dev":
                clock["net_reads"] += 1
                value = clock["net_reads"] * 1000
                return io.StringIO(f"head\nhead\neth0: {value} 10 0 0 0 0 0 0 {value * 2} 20 0 0\n")
            if path == "/sys/class/net/eth0/ifindex":
                return io.StringIO("2\n")
            return open_file(path, *args, **kwargs)

        def wait_for_tick(manifest, slot):
            # Allow the real independent worker to finish before advancing the fake UTC clock.
            time.sleep(0.02)
            if reload_pending and clock["tick"] == 1:
                self.assertTrue(pending_entered.wait(1))
            clock["tick"] += 1
            if clock["tick"] == 2 and probe_block is not None:
                # A slow DNS/probe worker must not prevent the first metrics write or next tick.
                self.assertTrue(Path(daemon.METRICS_V3_PATH).is_file())
                probe_block.set()
            clock["now"] = float(slot)
            if clock["tick"] > 3:
                daemon.RUNNING = False
            return reload_pending and clock["tick"] == 2

        def disk_stats():
            if clock["tick"] == failed_tick:
                raise TypeError("transient\nproc failure")
            return {"readonly": False, "free": 2_000_000_000, "usedPct": 10.0}

        def run_probe(*_args):
            if reload_pending and _args[0]["host"] == "192.0.2.1":
                pending_entered.set()
                while not daemon._probe_cancelled():
                    time.sleep(.001)
                return daemon.CODE_LOCAL_ERROR, None, "unknown"
            if probe_block is not None:
                self.assertTrue(probe_block.wait(1))
            return daemon.CODE_OK, 10_000, "v4"

        errors = io.StringIO()
        targets = {carrier: {"host": "192.0.2.1", "proto": "icmp"} for carrier in ("ct", "cu", "cm")}
        def target_config():
            if without_targets:
                return None
            return {"enabled": True, "cadenceMode": "budget20m", "revision": "rev-new" if reload_pending and clock["tick"] >= 2 else "rev-test",
                    "targets": {carrier: {**target, "host": "192.0.2.2"} for carrier, target in targets.items()} if reload_pending and clock["tick"] >= 2 else targets,
                    "egressInterface": "eth0"}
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
             patch.object(daemon, "load_targets", side_effect=target_config), \
             patch.object(daemon, "execute_single_probe", side_effect=run_probe) as probe, \
             patch.object(daemon, "ICMP_INTERVAL_SEC", 30), \
             patch.object(daemon, "ACTIVE_BUDGET_CAP_BYTES", 50_000_000), \
             patch.object(daemon.sys, "stderr", errors):
            # Non-string legacy callers fall back to the real proc path.
            self.assertEqual(daemon.read_net_dev(None)["iface"], "eth0")
            daemon.daemon_loop()
            self.assertEqual(probe.called, not without_targets)
            self.assertTrue(all(call.args[2] == "eth0" for call in probe.call_args_list))
        metrics = [json.loads(line) for line in Path(daemon.METRICS_V3_PATH).read_text().splitlines()]
        probes = [json.loads(line) for line in Path(daemon.PROBE_V3_PATH).read_text().splitlines()] if Path(daemon.PROBE_V3_PATH).exists() else []
        return metrics, probes, errors.getvalue()

    def test_sighup_replaces_pending_probe_in_same_sampling_tick(self):
        metrics, probes, errors = self.run_daemon_ticks(reload_pending=True)
        self.assertEqual(len(metrics), 3)
        self.assertEqual(errors, "")
        current = [row for row in probes if row["r"] == "rev-new"]
        self.assertTrue(current)
        self.assertEqual(current[0]["t"], metrics[1]["t"])
        self.assertEqual(current[0]["x"][0][0], 0)
        self.assertTrue(all(row["x"][0][0] == 11 for row in probes if row["r"] == "rev-test"))

    def test_metrics_only_daemon_has_no_target_configuration(self):
        metrics, probes, errors = self.run_daemon_ticks(without_targets=True)
        self.assertEqual(len(metrics), 3)
        self.assertEqual(probes, [])
        self.assertEqual(errors, "")

    def test_slow_probe_worker_keeps_metrics_loop_responsive(self):
        metrics, _, errors = self.run_daemon_ticks(probe_block=threading.Event())
        self.assertEqual(len(metrics), 3)
        self.assertEqual(errors, "")

    def test_probe_interface_tcp_binding_and_fail_closed(self):
        daemon = make_daemon(self.config_path.parent)
        sock = Mock()
        sock.connect_ex.return_value = 0
        with patch.object(daemon.socket, "if_nametoindex", return_value=2), \
             patch.object(daemon.socket, "SO_BINDTODEVICE", 25, create=True), \
             patch.object(daemon.socket, "socket", return_value=sock):
            code, _ = daemon.probe_tcping_ip("192.0.2.1", daemon.socket.AF_INET, 443, 900, "eth0")
            self.assertEqual(code, daemon.CODE_OK)
            sock.setsockopt.assert_any_call(daemon.socket.SOL_SOCKET, 25, b"eth0\0")
            sock.reset_mock()
            sock.setsockopt.side_effect = PermissionError("binding denied")
            self.assertEqual(daemon.probe_tcping_ip("192.0.2.1", daemon.socket.AF_INET, 443, 900, "eth0"), (daemon.CODE_DENIED, None))
            sock.connect_ex.assert_not_called()
            sock.close.assert_called_once()
        with patch.object(daemon.socket, "if_nametoindex", side_effect=OSError("missing device")), \
             patch.object(daemon.socket, "socket") as create_socket:
            self.assertEqual(daemon.execute_single_probe({"host": "192.0.2.1"}, True, "missing0")[0], daemon.CODE_LOCAL_ERROR)
            create_socket.assert_not_called()

    def test_probe_interface_icmp_and_trial_propagation(self):
        daemon = make_daemon(self.config_path.parent)
        with patch.object(daemon.socket, "if_nametoindex", return_value=2), \
             patch.object(daemon.shutil, "which", return_value="/bin/ping"), \
             patch.object(daemon.subprocess, "run", return_value=SimpleNamespace(returncode=0, stdout="time=12.5 ms", stderr="")) as ping:
            self.assertEqual(daemon.probe_icmp_ip("192.0.2.1", daemon.socket.AF_INET, 900, "eth0"), (daemon.CODE_OK, 12500))
            self.assertEqual(ping.call_args.args[0][-3:], ["-I", "eth0", "192.0.2.1"])
        with patch.object(daemon, "execute_single_probe", return_value=(0, 12000, "v4")) as probe:
            daemon.run_trial_batch({"candidates": {"ct": {"host": "192.0.2.1"}}, "egressInterface": "eth0"})
            self.assertEqual(probe.call_count, 5)
            self.assertTrue(all(call.kwargs["egress_interface"] == "eth0" for call in probe.call_args_list))

    def test_agent_probe_interface_binding_and_invalid_config(self):
        ctx = sandbox(self.config_path.parent)
        sock = Mock()
        sock.connect_ex.return_value = 0
        payload = {"candidates": {"ct": {"host": "192.0.2.1", "proto": "tcping", "port": 443}}, "egressInterface": "eth0"}
        with patch.object(ctx["socket"], "if_nametoindex", return_value=2), \
             patch.object(ctx["socket"], "SO_BINDTODEVICE", 25, create=True), \
             patch.object(ctx["socket"], "socket", return_value=sock), \
             patch.dict(ctx, _v3_is_globally_routable=lambda ip: True):
            result = ctx["handle_probe_once"](payload)
            self.assertTrue(all(attempt["code"] == 0 for attempt in result["results"]["ct"]["attempts"]))
            self.assertEqual(sock.setsockopt.call_count, 10)
            sock.setsockopt.assert_any_call(ctx["socket"].SOL_SOCKET, 25, b"eth0\0")
            sock.reset_mock()
            sock.setsockopt.side_effect = PermissionError("binding denied")
            result = ctx["handle_probe_once"](payload)
            self.assertTrue(all(attempt["code"] == 5 for attempt in result["results"]["ct"]["attempts"]))
            sock.connect_ex.assert_not_called()
        with patch.object(ctx["socket"], "socket") as create_socket:
            result = ctx["handle_probe_once"]({**payload, "egressInterface": "eth0; echo x"})
            self.assertEqual(result["results"]["ct"]["attempts"][0]["code"], 11)
            with self.assertRaisesRegex(ValueError, "出口网卡"):
                ctx["handle_targets_apply"]({"payload": {"egressInterface": "eth0; echo x"}})
            create_socket.assert_not_called()
        self.assertFalse((self.config_path.parent / "probe_targets.json").exists())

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
        monthly = {"rxBytes": 500, "txBytes": 300, "source": "vnstat"}
        ctx.update(open=fake_open, get_security_info=self.fail, get_vnstat_monthly=Mock(return_value=monthly),
                   get_os_name=lambda: "test", load_disabled_users=list, get_tcp_retrans=dict,
                   get_udp_stats=dict, get_conntrack_info=dict)
        with patch.object(os, "getloadavg", lambda: (0, 0, 0), create=True), \
             patch.object(os, "uname", lambda: SimpleNamespace(release="test"), create=True):
            overview = ctx["handle_overview"]({"light": True})
        self.assertTrue(overview["light"])
        self.assertEqual(overview["network"]["iface"], "eth0")
        self.assertEqual(overview["network"]["rxBytes"], 20)
        ctx["get_vnstat_monthly"].assert_called_once_with("eth0")
        self.assertEqual(overview["network"]["monthlyBilled"], monthly)
        self.assertTrue(all(k in overview for k in ("cpu", "disk", "memory", "storageHealth", "monotonicSec", "agentEpoch")))
        daemon = make_daemon(root)
        (root / "route").write_text("Iface Destination Gateway Flags\nwg0 00000000 0 3\neth0 00000000 0 3\n")
        self.assertEqual(daemon.read_default_iface(str(root / "route")), "eth0")
        self.assertEqual(daemon.next_sample_slot(60.3), 90)

    def test_vnstat_shared_cache_respects_interface_and_month(self):
        ctx = sandbox(self.config_path.parent)
        local = time.localtime()
        entry = {"date": {"year": local.tm_year, "month": local.tm_mon}, "rx": 500, "tx": 300}
        def query(*args, **kwargs):
            return json.dumps({"interfaces": [{"traffic": {"month": [entry]}}]}), "", 0
        ctx["run_cmd"] = Mock(side_effect=query)
        read = ctx["get_vnstat_monthly"]
        with patch("shutil.which", return_value="/usr/bin/vnstat"):
            with ThreadPoolExecutor(max_workers=4) as pool:
                samples = list(pool.map(read, ["eth0"] * 6))
            self.assertTrue(all(s["rxBytes"] == 500 and s["txBytes"] == 300 for s in samples))
            self.assertEqual(ctx["run_cmd"].call_count, 1)
            entry["rx"] = 0
            self.assertEqual(read("eth1")["rxBytes"], 0)
            self.assertEqual(ctx["run_cmd"].call_count, 2)
            ctx["STATE"]["vnstat_ts"] = 0
            entry["date"]["year"] -= 1
            self.assertIsNone(read("eth1"))
            entry["date"]["year"] += 1
            del entry["tx"]
            self.assertIsNone(read("eth2"))
        with patch("shutil.which", return_value=None):
            self.assertIsNone(read("eth0"))

    def test_t7_storage_health_and_clock_skew_paging(self):
        root = self.config_path.parent
        ctx = sandbox(root)
        (root / "v3").mkdir()
        f = root / "v3" / "metrics_history.jsonl"
        now = int(time.time())
        f.write_text("".join(json.dumps({"t": now + dt}) + "\n" for dt in (-950, -30, 0, 120)))
        (root / "v3" / "manifest.json").write_text(json.dumps({"schema": 3, "heartbeatAt": now, "intervalSec": 30}))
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

    def test_revision5_wg_queries_public_fields_and_keeps_legacy_summary(self):
        ctx = sandbox(self.config_path.parent)
        key = "abcdefghijklmnop-public"
        calls = []
        dump = ["wg0\tPRIVATE-MATERIAL\tlocalpub-rest\t51820\toff",
                "wg0\t" + key + "\tPRESHARED-MATERIAL\t203.0.113.7:51820\t10.8.0.2/32,0.0.0.0/0\t"
                + str(int(time.time()) - 20) + "\t123\t456\t0"]
        def run(command, timeout=8):
            calls.append(command)
            self.assertEqual(command, ["wg", "show", "all", "dump"])
            return "\n".join(dump), "", 0
        ctx["run_cmd"] = run
        with patch.object(ctx["shutil"], "which", return_value="/stub"):
            result = ctx["get_wg_tunnel_info"]()
        self.assertEqual(result["role"], "client_full_tunnel")
        self.assertEqual(result["rxBytes"], 123)
        self.assertEqual(result["interfaces"][0]["publicKeyPrefix"], "localpub")
        self.assertEqual(result["interfaces"][0]["peers"][0]["publicKeyPrefix"], "abcdefgh")
        self.assertNotIn(key, json.dumps(result))
        self.assertNotIn("PRIVATE-MATERIAL", json.dumps(result))
        self.assertNotIn("PRESHARED-MATERIAL", json.dumps(result))
        self.assertEqual(result["endpoint"], "203.0.113.7:51820")
        self.assertEqual(len(calls), 1)
        dump[1] = dump[1].replace("203.0.113.7", "identifier")
        with patch.object(ctx["shutil"], "which", return_value="/stub"):
            self.assertEqual(ctx["get_wg_tunnel_info"]()["endpoint"], "")
        calls.clear()
        with patch.object(ctx["shutil"], "which", return_value="/stub"):
            light = ctx["get_wg_tunnel_info"](light=True)
        self.assertEqual(calls, [["wg", "show", "all", "dump"]])
        self.assertEqual(light["peerCount"], 1)
        self.assertNotIn("endpoint", json.dumps(light))
        self.assertNotIn("abcdefgh", json.dumps(light))

    def test_revision5_route_resolves_all_addresses_binds_device_and_keeps_gaps(self):
        ctx = sandbox(self.config_path.parent)
        ctx["probe_interface_error"] = lambda interface: 0
        ctx["get_iface"] = lambda: "enp3s0"
        ctx["_v3_is_globally_routable"] = lambda ip: ip == "192.0.2.1"
        ctx["run_cmd"] = Mock(return_value=("1.|-- 192.0.2.8 0.0% 2 1.0 2.0 1.0 3.0 1.0\n2.|-- ??? 100.0 2 0 0 0 0 0", "", 0))
        with patch.object(ctx["shutil"], "which", return_value="/stub"):
            result = ctx["handle_route_trace"]({"host": "192.0.2.1", "egressInterface": "eth0"})
        self.assertEqual(result["hops"][0]["rttMs"], 2.0)
        self.assertIsNone(result["hops"][1]["ip"])
        self.assertEqual(ctx["run_cmd"].call_args.args[0][-3:], ["-I", "eth0", "192.0.2.1"])
        answers = [(ctx["socket"].AF_INET, 1, 6, "", (ip, 0)) for ip in ("192.0.2.1", "10.0.0.1")]
        with patch.object(ctx["socket"], "getaddrinfo", return_value=answers):
            with self.assertRaisesRegex(ValueError, "非公网"):
                ctx["handle_route_trace"]({"host": "example.com", "egressInterface": "eth0"})
        with patch.object(ctx["shutil"], "which", return_value=None):
            result = ctx["handle_route_trace"]({"host": "192.0.2.1"})
        self.assertIn("未安装", result["note"])
        self.assertEqual(result["hops"], [])
        with self.assertRaisesRegex(ValueError, "无效"):
            ctx["_trace_destination"]("example.com;touch /tmp/x")
        ctx["run_cmd"] = Mock(return_value=("1 192.0.2.8 1.0 ms 3.0 ms", "permission denied", 1))
        with patch.object(ctx["shutil"], "which", side_effect=lambda name: "/stub" if name == "traceroute" else None):
            result = ctx["handle_route_trace"]({"host": "192.0.2.1"})
        self.assertEqual(len(result["hops"]), 1)
        self.assertIn("权限", result["note"])

    def test_revision5_mesh_inspection_and_df_are_readonly_and_private(self):
        ctx = sandbox(self.config_path.parent)
        ctx["get_wg_tunnel_info"] = lambda: {"interfaces": [{"name": "wg0", "publicKeyPrefix": "abcdefgh",
            "peers": [{"allowedIps": ["0.0.0.0/0", "10.8.0.2/32"]}]}]}
        ctx["_read_mesh_bindings"] = lambda: {"outbound": [], "dns": [], "reality": []}
        calls = []
        def run(command, timeout=8):
            calls.append(command)
            if command[0] == "iptables":
                return "-A FORWARD -i wg0 -j TCPMSS --clamp-mss-to-pmtu\n-A FORWARD -o wg0 -j TCPMSS --set-mss 1280", "", 0
            if command[:3] == ["ip", "-j", "link"]:
                return '[{"mtu":1320}]', "", 0
            if command[:3] == ["ip", "-j", "route"]:
                return '[{"dev":"eth0"}]', "", 0
            if command[0] == "sysctl":
                return "1", "", 0
            return "", "", 0
        ctx["run_cmd"] = run
        with patch.object(ctx["shutil"], "which", return_value="/stub"):
            result = ctx["handle_wg_inspect"]({"testDf": True, "dfPayload": 999999})
        self.assertEqual(result["dfResult"], "passed")
        self.assertEqual(result["interfaces"][0]["mtu"], 1320)
        self.assertTrue(result["interfaces"][0]["mssIn"] and result["interfaces"][0]["mssOut"])
        self.assertEqual(calls[-1][-3:], ["-s", "1292", "10.8.0.2"])
        self.assertIn("wg0", calls[-1])
        ctx["get_wg_tunnel_info"] = lambda: None
        with patch.object(ctx["shutil"], "which", return_value=None):
            result = ctx["handle_wg_inspect"]({"testDf": True})
        self.assertEqual(result["dfResult"], "unavailable")
        self.assertIsNotNone(result["note"])

    def test_mss_requires_forward_rule_for_right_interface_and_safe_size(self):
        mss = sandbox(self.config_path.parent)["_has_tcp_mss"]
        self.assertFalse(mss("-A UNUSED -i wg0 -j TCPMSS --clamp-mss-to-pmtu", "wg0", "-i", 1320))
        self.assertFalse(mss("-A FORWARD -i wg0 -j TCPMSS --set-mss 1460", "wg0", "-i", 1320))
        self.assertFalse(mss("-A FORWARD -i wg00 -j TCPMSS --set-mss 1280", "wg0", "-i", 1320))
        self.assertIsNone(mss("-A FORWARD -i wg0 -j TCPMSS --set-mss 1280", "wg0", "-i", None))

    def test_revision5_bindings_projection_never_returns_tags_or_secrets(self):
        ctx = sandbox(self.config_path.parent)
        self.config_path.write_text('{}')
        value = {"outbound": [{"interface": "wg0", "detour": True}], "dns": [{"interface": "wg0", "detour": False}],
                 "reality": [{"interface": "eth0", "detour": False}], "private_key": "secret", "uuid": "identifier"}
        ctx["run_cmd"] = Mock(return_value=(json.dumps(value), "", 0))
        with patch.object(ctx["shutil"], "which", return_value="/stub"):
            result = ctx["_read_mesh_bindings"]()
        self.assertEqual(set(result), {"outbound", "dns", "reality"})
        self.assertNotIn("secret", json.dumps(result))
        self.assertNotIn("identifier", json.dumps(result))
        self.assertEqual(ctx["run_cmd"].call_args.args[0][0], "jq")
        # Pure Python fallback when jq is unavailable still strips secrets/tags cleanly
        self.config_path.write_text(json.dumps({
            "inbounds": [{"type": "vless", "users": [{"uuid": "u-secret"}], "tls": {"reality": {"private_key": "k-secret", "handshake": {"bind_interface": "eth0"}}}}],
            "outbounds": [{"tag": "direct", "type": "direct", "bind_interface": "usvpswg0"}],
            "dns": {"servers": [{"tag": "cf", "detour": "direct"}]},
            "route": {"final": "direct"},
        }))
        with patch.object(ctx["shutil"], "which", return_value=None):
            py_res = ctx["_read_mesh_bindings"]()
        self.assertEqual(py_res, {
            "outbound": [{"interface": "usvpswg0", "detour": False}],
            "dns": [{"interface": "usvpswg0", "detour": True}],
            "reality": [{"interface": "eth0", "detour": False}],
        })
        self.assertNotIn("secret", json.dumps(py_res))

    def test_revision5_wg_history_freshness_and_invalid_rows(self):
        root = self.config_path.parent
        (root / "v3").mkdir()
        history = root / "v3" / "metrics_history.jsonl"
        ctx = sandbox(root)
        now = int(time.time())
        history.write_text(json.dumps({"t": now - 10, "wireguard": {"rttMs": 3.5}}) + "\ninvalid\n")
        self.assertEqual(ctx["recent_wg_latency"](), 3.5)
        with history.open("a") as stream:
            stream.write(json.dumps({"t": now, "wireguard": {"rttMs": None}}))
        self.assertEqual(ctx["recent_wg_latency"](), 3.5)
        history.write_text(json.dumps({"t": now - 301, "wireguard": {"rttMs": 3.5}}))
        self.assertIsNone(ctx["recent_wg_latency"]())

    def test_revision5_comparison_targets_validate_before_write(self):
        ctx = sandbox(self.config_path.parent)
        primary = {"ct": {"host": "192.0.2.1", "proto": "icmp", "timeoutMs": 1000}}
        comparison = {"ct": {"host": "192.0.2.2", "proto": "tcping", "port": 443, "timeoutMs": 1000}}
        ctx["_v3_is_globally_routable"] = lambda ip: ip.startswith("192.0.2.")
        daemon = self.config_path.parent / "daemon.py"
        daemon.write_bytes(b"fake daemon")
        original_open = open
        def redirected_open(path, *args, **kwargs):
            return original_open(daemon if path == "/usr/local/bin/nodedeck-telemetry.py" else path, *args, **kwargs)
        import hashlib
        params = {"requiredDaemonSha": hashlib.sha256(daemon.read_bytes()).hexdigest(),
                  "payload": {"dualProtocol": True, "targets": primary, "comparisonTargets": comparison}}
        with patch("builtins.open", redirected_open), patch.object(ctx["shutil"], "which", return_value=None):
            self.assertTrue(ctx["handle_targets_apply"](params)["ok"])
            comparison["ct"]["host"] = "10.0.0.1"
            with self.assertRaisesRegex(ValueError, "非公网"):
                ctx["handle_targets_apply"](params)
            comparison["ct"]["host"] = "192.0.2.2"
            comparison["ct"]["proto"] = "icmp"
            comparison["ct"].pop("port")
            with self.assertRaisesRegex(ValueError, "协议不同"):
                ctx["handle_targets_apply"](params)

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



class ObservedConfigLock:
    """Wake the test only once the second worker has actually encountered the held lock."""
    def __init__(self, lock):
        self.lock = lock
        self.contended = threading.Event()

    def __enter__(self):
        if not self.lock.acquire(blocking=False):
            self.contended.set()
            self.lock.acquire()

    def __exit__(self, *_args):
        self.lock.release()


class ConfigTransactionRegressions(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="nodedeck-config-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.path = self.root / "config.json"
        self.archive = self.root / "disabled_users.archive"
        self.lock = self.root / "config.json.nodedeck-lock"
        self.ctx = make_agent(self.path)
        self.config = {
            "inbounds": [{"type": "vless", "tag": "main", "listen_port": 8443,
                          "users": [{"name": "Alice", "uuid": "a"}, {"name": "Bob", "uuid": "b"}]}],
            "route": {"final": "managed", "rules": [
                {"auth_user": ["Alice"], "outbound": "direct"},
                {"auth_user": "Bob", "outbound": "managed"},
                {"auth_user": ["Bob"], "domain_suffix": DOMAINS, "action": "reject"},
                {"action": "sniff"},
            ]},
        }
        self.path.write_text(json.dumps(self.config), encoding="utf-8")

    def read_config(self):
        return json.loads(self.path.read_text(encoding="utf-8"))

    def test_pause_keeps_new_archives_out_of_config_directory_glob_and_honors_legacy_files(self):
        self.ctx["handle_mutate"]({"action": "pause_user", "uuid": "a"})
        self.assertTrue(self.archive.is_file())
        self.assertEqual(list(self.root.glob("*.json")), [self.path])
        legacy = self.root / "disabled_users.json"
        self.archive.rename(legacy)
        self.ctx["handle_mutate"]({"action": "resume_user", "uuid": "a"})
        self.assertEqual(json.loads(legacy.read_text(encoding="utf-8")), [])
        self.assertFalse(self.archive.exists())
        self.assertEqual(len(self.read_config()["inbounds"][0]["users"]), 2)

    def test_member_and_inbound_writers_read_under_one_reentrant_lock(self):
        checking, release = threading.Event(), threading.Event()
        lock = self.ctx["_CONFIG_LOCK"] = ObservedConfigLock(self.ctx["_CONFIG_LOCK"])

        def check(_command, timeout):
            checking.set()
            self.assertTrue(release.wait(5))
            return "", "", 0

        self.ctx["run_cmd"].side_effect = check
        with ThreadPoolExecutor(max_workers=2) as pool:
            first = pool.submit(self.ctx["handle_mutate"], {"action": "pause_user", "uuid": "a"})
            try:
                self.assertTrue(checking.wait(5))
                self.assertTrue(self.lock.is_dir())
                second = pool.submit(self.ctx["handle_sb_inbound_mutate"],
                                     {"op": "upsert_user", "tag": "main", "username": "Cara", "password": "c"})
                self.assertTrue(lock.contended.wait(5))
                self.assertFalse(second.done())
                self.assertEqual(self.ctx["run_cmd"].call_count, 1)
            finally:
                release.set()
            self.assertTrue(first.result(5)["ok"])
            self.assertTrue(second.result(5)["ok"])
        self.assertFalse(self.lock.exists())
        self.assertEqual([user["name"] for user in self.read_config()["inbounds"][0]["users"]], ["Bob", "Cara"])
        self.assertEqual(self.ctx["load_disabled_users"]()[0]["name"], "Alice")
        self.assertEqual(len(list(self.root.glob("config.json.bak.*"))), 2)

    def test_existing_external_lock_stops_changes_before_loading_config(self):
        self.lock.mkdir()
        self.ctx["open"] = Mock(side_effect=AssertionError("read without owning lock"))
        for handler, params in (("handle_mutate", {"action": "configure_audit", "enable": True}),
                                ("handle_sb_inbound_mutate", {"op": "delete", "tag": "main"})):
            with self.assertRaisesRegex(RuntimeError, "其他操作"):
                self.ctx[handler](params)
        self.assertTrue(self.lock.is_dir())
        self.ctx["open"].assert_not_called()
        self.ctx["run_cmd"].assert_not_called()

    def test_member_reader_waits_for_archive_commit(self):
        reloading, release = threading.Event(), threading.Event()
        lock = self.ctx["_CONFIG_LOCK"] = ObservedConfigLock(self.ctx["_CONFIG_LOCK"])

        def restart():
            reloading.set()
            self.assertTrue(release.wait(5))

        self.ctx["_restart_singbox"].side_effect = restart
        with ThreadPoolExecutor(max_workers=2) as pool:
            writer = pool.submit(self.ctx["handle_mutate"], {"action": "pause_user", "uuid": "a"})
            try:
                self.assertTrue(reloading.wait(5))
                self.assertFalse(self.archive.exists())
                reader = pool.submit(self.ctx["handle_sb_config"], {"includeRaw": False})
                self.assertTrue(lock.contended.wait(5))
                self.assertFalse(reader.done())
            finally:
                release.set()
            self.assertTrue(writer.result(5)["ok"])
            users = reader.result(5)["inbounds"][0]["usersDetail"]
        self.assertEqual([(u["name"], u.get("enabled", True)) for u in users], [("Bob", True), ("Alice", False)])

    def test_audit_and_member_operations_preserve_routes_including_manual_direct(self):
        for request in ({"action": "configure_audit", "enable": True},
                        {"action": "add_user", "name": "Cara", "uuid": "c"},
                        {"action": "edit_user", "uuid": "c", "newName": "Dora"},
                        {"action": "pause_user", "uuid": "c"},
                        {"action": "resume_user", "uuid": "c"},
                        {"action": "delete_user", "uuid": "c"},
                        {"op": "upsert_user", "tag": "main", "username": "Eve"},
                        {"op": "delete_user", "tag": "main", "username": "Eve"},
                        {"action": "configure_audit", "enable": False},
                        {"action": "toggle_antichina", "enable": False}):
            with self.subTest(request=request):
                fn = self.ctx["handle_mutate" if "action" in request else "handle_sb_inbound_mutate"]
                self.assertTrue(fn(request)["ok"])
                self.assertEqual(self.read_config()["route"], self.config["route"])
        self.assertEqual(json.loads(self.archive.read_text(encoding="utf-8")), [])
        self.path.write_text('{"inbounds":[]}', encoding="utf-8")
        self.ctx["handle_mutate"]({"action": "configure_audit", "enable": True})
        self.assertNotIn("route", self.read_config())

    def test_invalid_archive_blocks_member_mutation_and_is_never_rewritten_by_audit(self):
        before = self.path.read_bytes()
        for data in (b"{", b"{}", b"[1]", b"\xff"):
            self.archive.write_bytes(data)
            with self.assertRaisesRegex(RuntimeError, "归档"):
                self.ctx["handle_mutate"]({"action": "pause_user", "uuid": "a"})
            self.assertEqual(self.path.read_bytes(), before)
            self.assertEqual(self.archive.read_bytes(), data)
        self.ctx["run_cmd"].assert_not_called()
        self.ctx["handle_mutate"]({"action": "configure_audit", "enable": True})
        self.assertEqual(self.archive.read_bytes(), b"\xff")
        self.assertFalse(self.lock.exists())

    def test_archive_replace_failure_rolls_back_config_and_keeps_original_bytes(self):
        before = self.path.read_bytes()
        original = b'[{"name":"Old", "uuid":"old"}]\n'
        self.archive.write_bytes(original)
        files = set(self.root.iterdir())

        def replace(src, dst):
            if Path(dst) == self.archive:
                self.assertEqual(Path(src).parent, self.root)
                self.assertEqual(self.archive.read_bytes(), original)
                self.assertEqual([u["name"] for u in json.loads(Path(src).read_text(encoding="utf-8"))], ["Old", "Alice"])
                raise PermissionError("private-test-marker")
            os.replace(src, dst)

        self.ctx["os"].replace = replace
        with self.assertRaisesRegex(RuntimeError, "归档写入失败") as caught:
            self.ctx["handle_mutate"]({"action": "pause_user", "uuid": "a"})
        self.assertNotIn("private-test-marker", str(caught.exception))
        self.assertEqual(self.path.read_bytes(), before)
        self.assertEqual(self.archive.read_bytes(), original)
        self.assertEqual(self.ctx["_restart_singbox"].call_count, 2)
        self.assertEqual(set(self.root.iterdir()) - files, set(self.root.glob("config.json.bak.*")))

    def test_relay_validation_for_manual_check_reload_and_atomic_apply_never_echoes_output(self):
        check = self.ctx["run_cmd"]
        self.ctx["handle_service"]({"action": "check"})
        self.assertEqual(check.call_args.args[0], ["sing-box", "check", "-c", str(self.path)])
        relay = self.root / "relay.json"
        relay.write_text("{}", encoding="utf-8")
        check.return_value = ("private-test-stdout", "private-test-stderr", 17)
        for handler, params in (("handle_service", {"action": "check"}), ("handle_service", {"action": "reload"}),
                                ("handle_mutate", {"action": "pause_user", "uuid": "a"})):
            with self.assertRaisesRegex(RuntimeError, "relay.json.*17") as caught:
                self.ctx[handler](params)
            self.assertNotIn("private-test", str(caught.exception))
            command = check.call_args.args[0]
            self.assertEqual(command[:3], ["sing-box", "check", "-c"])
            self.assertEqual(command[4:], ["-c", str(relay)])
            if handler == "handle_service":
                self.assertEqual(command[3], str(self.path))
            else:
                self.assertTrue(Path(command[3]).name.startswith(".config-"))
        self.ctx["subprocess"].Popen.assert_not_called()
        self.ctx["_restart_singbox"].assert_not_called()
        self.assertEqual(self.read_config(), self.config)
        self.assertFalse(self.archive.exists())
        check.return_value = ("", "", 0)
        self.assertTrue(self.ctx["handle_service"]({"action": "reload"})["restarting"])
        self.ctx["subprocess"].Popen.assert_called_once()

    def test_rollback_reports_firewall_and_reload_failures_and_keeps_backup(self):
        self.ctx["shutil"].which = lambda name: name == "ufw"
        self.ctx["_protect_ssh_before_ufw"] = Mock(return_value={22})
        self.ctx["_restart_singbox"].side_effect = [RuntimeError("重载失败"), OSError("private-test-reload")]
        reverted = []

        def run(cmd, timeout):
            if cmd[:2] == ["ufw", "delete"]:
                reverted.append(cmd[-1])
                return "", "private-test-firewall", 5
            return "Rule added", "", 0

        self.ctx["run_cmd"].side_effect = run
        with self.assertRaisesRegex(RuntimeError, "重载失败.*回滚失败") as caught:
            self.ctx["atomic_apply_config"]({"inbounds": []}, ufw_port_add=8443, ufw_proto_add="shadowsocks")
        message = str(caught.exception)
        self.assertEqual(set(reverted), {"8443/tcp", "8443/udp"})
        for marker in ("8443/tcp", "8443/udp", "恢复后重载", "config.json.bak."):
            self.assertIn(marker, message)
        self.assertNotIn("private-test", message)
        self.assertEqual(self.read_config(), self.config)
        self.assertEqual(next(self.root.glob("config.json.bak.*")).read_bytes(), self.path.read_bytes())
        self.assertFalse(self.lock.exists())

    def test_failed_certificate_and_config_restore_are_reported_independently(self):
        certs = self.root / "certs"
        certs.mkdir()
        cert = certs / "example.com.crt"
        key = certs / "example.com.key"
        cert.write_bytes(b"old public")
        key.write_bytes(b"old private")
        before = self.path.read_bytes()
        args = {"certMode": "origin_pem", "domain": "example.com",
                "certificatePem": "-----BEGIN CERTIFICATE-----\nYQ==\n-----END CERTIFICATE-----",
                "keyPem": "-----BEGIN PRIVATE KEY-----\nYg==\n-----END PRIVATE KEY-----"}

        def replace(src, dst):
            if Path(src).name.startswith(".restore-") and Path(dst) in (key, self.path):
                raise PermissionError("private-test-marker")
            os.replace(src, dst)

        self.ctx["os"].replace = replace
        self.ctx["_restart_singbox"].side_effect = RuntimeError("重载失败")
        with self.assertRaisesRegex(RuntimeError, "回滚失败") as caught:
            self.ctx["atomic_apply_config"]({"inbounds": []}, certificate_args=args)
        message = str(caught.exception)
        self.assertIn("证书恢复", message)
        self.assertIn("主配置恢复", message)
        self.assertNotIn("private-test", message)
        self.assertEqual(cert.read_bytes(), b"old public")
        self.assertEqual(next(self.root.glob("config.json.bak.*")).read_bytes(), before)
        self.assertEqual(list(self.root.rglob(".restore-*")), [])
        self.ctx["_restart_singbox"].assert_called_once()

    def test_safe_config_view_keeps_structured_export_and_drops_unknown_or_nested_secrets(self):
        main = self.config["inbounds"][0]
        main.update(tls={"server_name": "example.com", "key": ["private-test-tls"],
                         "reality": {"private_key": "private-test-reality", "short_id": ["export-id"]}},
                    transport={"type": "ws", "path": "/export", "headers": {
                        "Host": ["example.com"], "Authorization": "private-test-header"}},
                    password={"nested": "private-test-inbound"})
        main["users"][0].update(uuid="export-uuid", future_option="private-test-user")
        main["users"][1].update(password={"nested": "private-test-member"})
        self.config["inbounds"].append({"type": "shadowsocks", "tag": "ss", "password": "export-server",
                                        "users": [{"name": "Cara", "password": "export-member"}]})
        self.config.update(outbounds=[{"type": "socks", "tag": "managed", "username": "private-test-username",
                                      "password": "private-test-password", "uuid": "private-test-uuid",
                                      "future_option": {"nested": ["private-test-nested"]}},
                                     {"type": "direct", "tag": {"auth": "private-test-nonstring"}}],
                           dns={"final": "resolver", "servers": [{"address": "https://example.com/private-test-dns"}]},
                           log={"level": "warn", "output": "private-test-log"},
                           experimental={"clash_api": {"secret": "private-test-clash"}},
                           endpoints=[{"private_key": "private-test-endpoint"}])
        self.config["route"]["rules"].append({"action": "reject", "port": [443], "network": "udp",
                                             "domain_suffix": [{"token": "private-test-rule"}]})
        self.path.write_text(json.dumps(self.config), encoding="utf-8")
        self.archive.write_text('[{"name":"Old","uuid":"old","extension":"private-test-disabled"}]', encoding="utf-8")
        members = self.ctx["handle_users"]({})
        self.assertNotIn("private-test", json.dumps(members))
        self.assertEqual(members["activeUsers"][0]["uuid"], "export-uuid")
        self.assertEqual(members["disabledUsers"][0]["uuid"], "old")
        for include in (True, False):
            view = self.ctx["handle_sb_config"]({"includeRaw": include})
            self.assertNotIn("private-test", json.dumps(view))
            self.assertEqual(view["outbounds"], [{"type": "socks", "tag": "managed"}, {"type": "direct"}])
            self.assertEqual(view["rules"][-1], {"action": "reject", "port": [443], "network": "udp"})
            self.assertEqual(view["rules"][0], self.config["route"]["rules"][0])
            self.assertEqual(view["dns"], {"final": "resolver"})
            self.assertEqual(view["log"], {"level": "warn"})
            self.assertNotIn("export-", view["rawJson"])
            if include:
                raw = json.loads(view["rawJson"])
                self.assertEqual(raw["inbounds"][0], {"type": "vless", "tag": "main", "listen_port": 8443})
                self.assertEqual(raw["outbounds"], view["outbounds"])
                self.assertEqual(raw["route"], {"rules": view["rules"], "final": "managed"})
            else:
                self.assertEqual(view["rawJson"], "")
            primary, ss = view["inbounds"]
            self.assertEqual(primary["usersDetail"][0]["uuid"], "export-uuid")
            self.assertFalse(primary["usersDetail"][-1]["enabled"])
            self.assertEqual((primary["shortId"], primary["wsPath"], primary["wsHost"]), ("export-id", "/export", "example.com"))
            self.assertEqual(ss["usersDetail"][0]["password"], "export-server:export-member")
            self.assertEqual(ss["usersDetail"][0]["userPassword"], "export-member")
        self.assertEqual(self.read_config(), self.config)


class RevisionSevenRegressions(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix="nodedeck-revision7-")
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.ctx = sandbox(self.root)

    def test_tail_lookup_decodes_only_recent_rows_and_gzip_byte_pages_roundtrip(self):
        import base64
        import gzip
        (self.root / "v3").mkdir()
        now = int(time.time())
        rows = [{"t": now - 30 * (9999 - index), "q": index, "x": [index]} for index in range(10000)]
        (self.root / "v3" / "metrics_history.jsonl").write_text(
            "".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
        self.ctx["_telemetry_page_storage_health"] = Mock(return_value={})
        original = self.ctx["json"].loads
        with patch.object(self.ctx["json"], "loads", wraps=original) as decoded:
            first = self.ctx["handle_telemetry_page"]({"sinceSec": now - 90, "gzip": True, "maxRows": 2})
        self.assertLess(decoded.call_count, 20)
        first_rows = json.loads(gzip.decompress(base64.b64decode(first["rowsGzipB64"])))
        self.assertEqual(first_rows, rows[-4:-2])
        self.assertFalse(first["complete"])
        second = self.ctx["handle_telemetry_page"]({
            "sinceSec": now - 90, "gzip": True, "byteCursor": first["nextByteCursor"]})
        second_rows = json.loads(gzip.decompress(base64.b64decode(second["rowsGzipB64"])))
        self.assertEqual(second_rows, rows[-2:])
        self.assertTrue(second["complete"])
        self.assertNotIn("storageHealth", second)
        self.ctx["_telemetry_page_storage_health"].assert_called_once()

    def test_storage_boundaries_read_small_samples(self):
        path = self.root / "large.jsonl"
        rows = [{"t": index, "padding": "x" * 100} for index in range(5000)]
        path.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
        original = self.ctx["json"].loads
        with patch.object(self.ctx["json"], "loads", wraps=original) as decoded:
            size, count, first, last, _ = self.ctx["_history_stats"](str(path))
        self.assertEqual(size, path.stat().st_size)
        self.assertGreater(count, 0)
        self.assertEqual((first, last), (0, 4999))
        self.assertLess(decoded.call_count, 5)

    def test_sighup_breaks_wait_without_prune(self):
        daemon = make_daemon(self.root)
        daemon.RELOAD_DUE = True
        with patch.object(daemon, "enforce_quota_and_retention") as prune:
            self.assertTrue(daemon.wait_for_sample_slot({}, time.time() + 30))
        prune.assert_not_called()
        self.assertFalse(daemon.RELOAD_DUE)

    def test_blocked_dns_is_bounded_and_cancellation_allows_replacement(self):
        daemon = make_daemon(self.root)
        entered, release = threading.Event(), threading.Event()
        cancel = threading.Event()
        config = {"enabled": True, "revision": "old", "targets": {
            "ct": {"host": "example.com", "proto": "tcping", "port": 443}}}
        manifest = {"epoch": 1, "sessionEpoch": "test", "budgetResetAt": 99999,
                    "budgetUsedBytes": 12, "effectiveIntervalMs": {}, "nextDueAtMs": {}}
        def blocked_resolve(*args, **kwargs):
            entered.set()
            release.wait(2)
            return [(daemon.socket.AF_INET, 1, 6, "", ("192.0.2.1", 0))]
        try:
            with patch.object(daemon.socket, "getaddrinfo", side_effect=blocked_resolve), \
                 patch.object(daemon, "probe_tcping_ip", return_value=(0, 1000)) as probe:
                with ThreadPoolExecutor(max_workers=1) as pool:
                    old = pool.submit(daemon._scheduled_probe_tick, config, manifest.copy(), {}, 100, cancel)
                    self.assertTrue(entered.wait(1))
                    cancel.set()
                    old_manifest, _, rows = old.result(timeout=1)
                    self.assertEqual(old_manifest["budgetUsedBytes"], 12)
                    self.assertEqual(rows[0]["x"][0][0], daemon.CODE_DNS_ERROR)
                    probe.assert_not_called()
                    next_config = {**config, "revision": "new", "targets": {
                        "ct": {"host": "192.0.2.2", "proto": "tcping", "port": 443}}}
                    with patch.object(daemon, "is_globally_routable_ip", return_value=True):
                        new = pool.submit(daemon._scheduled_probe_tick, next_config, old_manifest, {}, 100)
                        updated, _, rows = new.result(timeout=1)
                    self.assertEqual(updated["appliedRevision"], "new")
                    self.assertEqual(rows[0]["r"], "new")
                    self.assertEqual(probe.call_count, 1)
        finally:
            release.set()

    def test_dns_timeout_returns_without_waiting_for_libc(self):
        daemon = make_daemon(self.root)
        release = threading.Event()
        try:
            with patch.object(daemon.socket, "getaddrinfo", side_effect=lambda *a, **k: (release.wait(2), [])[1]), \
                 patch.object(daemon, "DNS_TIMEOUT_SEC", .05):
                started = time.monotonic()
                self.assertEqual(daemon.resolve_safe_ip("example.com")[2], daemon.CODE_DNS_ERROR)
                self.assertLess(time.monotonic() - started, .5)
        finally:
            release.set()

    def test_dns_prefers_ipv4_caches_by_interface_and_expires(self):
        daemon = make_daemon(self.root)
        answers = [(daemon.socket.AF_INET6, 1, 6, "", ("2001:4860::1", 0)),
                   (daemon.socket.AF_INET, 1, 6, "", ("192.0.2.1", 0))]
        with patch.object(daemon.socket, "getaddrinfo", return_value=answers) as resolve, \
             patch.object(daemon.time, "monotonic", return_value=100):
            first = daemon.resolve_safe_ip("example.com", True, "eth0")
            self.assertEqual(first[1], daemon.socket.AF_INET)
            self.assertEqual(daemon.resolve_safe_ip("example.com", True, "eth0"), first)
            self.assertEqual(resolve.call_count, 1)
            daemon.resolve_safe_ip("example.com", True, "eth1")
            self.assertEqual(resolve.call_count, 2)
        with patch.object(daemon.socket, "getaddrinfo", return_value=answers) as resolve, \
             patch.object(daemon.time, "monotonic", return_value=401):
            daemon.resolve_safe_ip("example.com", True, "eth0")
            resolve.assert_called_once()

    def test_dns_advances_next_round_without_retries_or_extra_budget(self):
        d = make_daemon(self.root)
        target = {"host": "example.com", "port": 443, "proto": "tcping"}
        cfg = {"enabled": True, "cadenceMode": "highFreq60s", "targets": {"ct": target}}
        manifest = {"epoch": 1, "sessionEpoch": "test", "budgetResetAt": 99999}
        answers = [(d.socket.AF_INET, 1, 6, "", (ip, 0)) for ip in ("192.0.2.1", "192.0.2.1", "192.0.2.2")]
        answers.insert(0, (d.socket.AF_INET6, 1, 6, "", ("2001:db8::1", 0)))
        due = {}
        with patch.object(d, "_resolve_addresses", return_value=answers) as dns, \
             patch.object(d, "is_globally_routable_ip", return_value=True), \
             patch.object(d, "probe_tcping_ip", side_effect=[(d.CODE_TIMEOUT, None), (0, 1100), (0, 1300)]) as tcp:
            rows = [d.run_scheduled_probes(cfg, manifest, due, t)[0] for t in (100, 160, 220)]
            self.assertEqual([call.args[0] for call in tcp.call_args_list], ["192.0.2.1", "192.0.2.2", "192.0.2.2"])
            self.assertEqual([r["x"][0] for r in rows], [[1, None], [0, 1100], [0, 1300]])
            self.assertEqual([r["carrierSeq"]["ct"] for r in rows], [1, 2, 3])
            self.assertNotEqual(rows[0]["ep"], rows[1]["ep"])
            self.assertEqual(rows[1]["ep"], rows[2]["ep"])
            self.assertNotIn("192.0.2.", json.dumps(rows))
            self.assertEqual(manifest["highFrequencyUsedBytes"], 3 * d.TCP_V4_EST_BYTES)
            dns.assert_called_once()

    def test_dns_pool_scope_expiry_denial_and_local_errors(self):
        d = make_daemon(self.root)
        answers = [(d.socket.AF_INET, 1, 6, "", ("192.0.2." + n, 0)) for n in ("1", "2")]
        def probe(port=443, iface="eth0"):
            return d.execute_single_probe({"host": "example.com", "port": port}, True, iface)[0]
        with patch.object(d, "_resolve_addresses", return_value=answers) as dns, \
             patch.object(d, "probe_interface_error", return_value=0), \
             patch.object(d.time, "monotonic", return_value=100) as clock, \
             patch.object(d, "probe_tcping_ip", return_value=(d.CODE_LOCAL_ERROR, None)) as tcp:
            self.assertEqual(probe(), d.CODE_LOCAL_ERROR)
            tcp.return_value = (d.CODE_UNREACHABLE, None)
            self.assertEqual(probe(), d.CODE_UNREACHABLE)
            tcp.return_value = (0, 1234)
            probe()
            probe(8443)
            probe(iface="eth1")
            clock.return_value += d.DNS_CACHE_TTL_SEC
            probe()
            self.assertEqual([c.args[0][-1] for c in tcp.call_args_list], list("112111"))
            dns.return_value = answers * d.DNS_MAX_CANDIDATES + [(d.socket.AF_INET, 1, 6, "", ("127.0.0.1", 0))]
            self.assertEqual(probe(8443), d.CODE_DENIED)
            dns.return_value = []
            self.assertEqual(probe(8443), d.CODE_DNS_ERROR)
            self.assertEqual(tcp.call_count, 6)

    def test_dns_single_address_and_cancel_do_not_switch(self):
        d = make_daemon(self.root)
        answers = [(d.socket.AF_INET, 1, 6, "", ("192.0.2." + n, 0)) for n in ("1", "2")]
        cancel = threading.Event()
        def fail(*args):
            cancel.set()
            return d.CODE_TIMEOUT, None
        with patch.object(d, "_resolve_addresses", side_effect=[answers, answers[:1]]), \
             patch.object(d, "probe_tcping_ip", side_effect=fail) as tcp:
            d._PROBE_CONTEXT.cancel = cancel
            for port in (443, 443, 8443, 8443):
                cancel.clear()
                self.assertEqual(d.execute_single_probe({"host": "example.com", "port": port}, True)[0], d.CODE_TIMEOUT)
            self.assertEqual([c.args[0] for c in tcp.call_args_list], ["192.0.2.1"] * 4)

    def test_submillisecond_icmp_and_tcp_two_second_linger(self):
        daemon = make_daemon(self.root)
        reply = SimpleNamespace(returncode=0, stdout="64 bytes time<1 ms", stderr="")
        with patch.object(daemon.shutil, "which", return_value="/stub"), \
             patch.object(daemon.subprocess, "run", return_value=reply):
            self.assertEqual(daemon.probe_icmp_ip("192.0.2.1", daemon.socket.AF_INET, 1000),
                             (daemon.CODE_OK_SUB_MS, 500))
        sock = Mock()
        sock.connect_ex.return_value = daemon.errno.EINPROGRESS
        sock.getsockopt.return_value = 0
        with patch.object(daemon.socket, "socket", return_value=sock), \
             patch.object(daemon.select, "select", return_value=([], [sock], [])) as wait:
            self.assertEqual(daemon.probe_tcping_ip("192.0.2.1", daemon.socket.AF_INET, 443, 2000)[0], 0)
        self.assertEqual(wait.call_args.args[-1], 2.0)
        self.assertEqual(sock.setsockopt.call_args.args[1], daemon.socket.SO_LINGER)

    def test_preflight_failure_refunds_and_high_frequency_keeps_separate_budget(self):
        daemon = make_daemon(self.root)
        manifest = {"epoch": 1, "sessionEpoch": "r7", "budgetResetAt": 99999,
                    "budgetUsedBytes": 1234, "effectiveIntervalMs": {}, "nextDueAtMs": {}}
        config = {"enabled": True, "targets": {"ct": {"host": "example.com", "port": 443, "proto": "tcping"}}}
        with patch.object(daemon, "execute_single_probe", return_value=(daemon.CODE_DNS_ERROR, None, "unknown")):
            daemon.run_scheduled_probes(config, manifest, {}, 100)
        self.assertEqual(manifest["budgetUsedBytes"], 1234)
        config["cadenceMode"] = "highFreq60s"
        with patch.object(daemon, "execute_single_probe", return_value=(0, 1000, "v4")):
            daemon.run_scheduled_probes(config, manifest, {}, 100)
        self.assertEqual(manifest["budgetUsedBytes"], 1234)
        self.assertEqual(manifest["highFrequencyUsedBytes"], daemon.TCP_V4_EST_BYTES)

    def test_trace_udp_to_icmp_fallback_uses_detected_interface(self):
        self.ctx["get_iface"] = lambda: "enp3s0"
        self.ctx["probe_interface_error"] = lambda interface: 0
        self.ctx["_v3_is_globally_routable"] = lambda ip: True
        run = Mock(side_effect=[("1 * * *", "", 0), ("1 192.0.2.2 1 ms", "", 0)])
        self.ctx["run_cmd"] = run
        with patch.object(self.ctx["shutil"], "which", side_effect=lambda name: "/stub" if name == "traceroute" else None):
            result = self.ctx["handle_route_trace"]({"host": "192.0.2.1"})
        self.assertEqual(run.call_count, 2)
        self.assertEqual(run.call_args.args[0][1], "-I")
        self.assertIn("enp3s0", run.call_args.args[0])
        self.assertEqual(result["hops"][0]["ip"], "192.0.2.2")
        self.assertEqual(result["egressInterface"], "enp3s0")

    def test_trace_mtr_header_only_falls_back_to_traceroute_with_interface(self):
        self.ctx["get_iface"] = lambda: "eth0"
        self.ctx["probe_interface_error"] = lambda interface: 0
        self.ctx["_v3_is_globally_routable"] = lambda ip: True
        mtr_empty = "Start: 2026-12-20T00:00:00+0000\nHOST: test  Loss%   Snt   Last   Avg  Best  Wrst StDev\n"
        run = Mock(side_effect=[(mtr_empty, "", 0), (" 1  192.0.2.9  1.23 ms  1.45 ms\n", "", 0)])
        self.ctx["run_cmd"] = run
        with patch.object(self.ctx["shutil"], "which", return_value="/stub"):
            result = self.ctx["handle_route_trace"]({"host": "192.0.2.1"})
        self.assertEqual(run.call_count, 2)
        self.assertEqual(run.call_args_list[0].args[0][0], "mtr")
        self.assertEqual(run.call_args_list[1].args[0][0], "traceroute")
        self.assertIn("eth0", run.call_args_list[1].args[0])
        self.assertEqual(result["hops"][0]["ip"], "192.0.2.9")
        self.assertIsNone(result["note"])

    def test_wait_for_sample_slot_invokes_idle_probe_flush_callback(self):
        daemon = make_daemon(self.root)
        flushed = []
        daemon._ON_IDLE_WAIT = lambda: flushed.append(1)
        try:
            daemon.wait_for_sample_slot({}, time.time() + 0.05)
        finally:
            daemon._ON_IDLE_WAIT = None
        self.assertGreaterEqual(len(flushed), 1)

    def test_telemetry_page_skips_single_row_at_max_bytes_boundary(self):
        (self.root / "v3").mkdir()
        now = int(time.time())
        big = {"t": now, "p": "a" * 5000}
        row_size = len(json.dumps(big, separators=(",", ":"), ensure_ascii=False).encode("utf-8")) + 1
        (self.root / "v3" / "metrics_history.jsonl").write_text(
            json.dumps(big) + "\n" + json.dumps({"t": now, "q": 2}) + "\n", encoding="utf-8")
        self.ctx["_telemetry_page_storage_health"] = Mock(return_value={})
        page = self.ctx["handle_telemetry_page"]({"sinceSec": now - 60, "maxBytes": row_size + 1})
        self.assertTrue(page["complete"])
        self.assertEqual(len(page["rows"]), 1)
        self.assertEqual(page["rows"][0]["q"], 2)

    def test_cycle_traffic_short_months_reboot_wrap_iface_and_calibration(self):
        daemon = make_daemon(self.root)
        # UTC+8 短月与跨年账期起点验证
        def ts(y, m, d, h=12):
            return int(datetime.datetime(y, m, d, h, 0, tzinfo=datetime.timezone(datetime.timedelta(hours=8))).timestamp())

        self.assertEqual(daemon.compute_cycle_key(ts(2026, 3, 15), 31, 480), "2026-02-28")
        self.assertEqual(daemon.compute_cycle_key(ts(2026, 2, 28), 31, 480), "2026-02-28")
        self.assertEqual(daemon.compute_cycle_key(ts(2028, 3, 10), 31, 480), "2028-02-29")
        self.assertEqual(daemon.compute_cycle_key(ts(2027, 1, 3), 5, 480), "2026-12-05")
        self.assertEqual(daemon.compute_cycle_key(ts(2027, 1, 5), 5, 480), "2027-01-05")

        # 正常增量 -> 重启归零续算 -> 32 位上限回绕 -> 切换网卡 -> 幂等校准 -> 跨账期归零
        pol = {"resetDay": 5, "tzOffsetMin": 480, "calibration": None}
        net = lambda rx, tx, iface="eth0", idx=2: {"iface": iface, "ifindex": idx, "rxBytes": rx, "txBytes": tx}
        st, dirty, flush = daemon.advance_cycle_traffic(None, net(1000, 500), ts(2026, 12, 10), pol)
        self.assertTrue(dirty and flush)
        self.assertEqual((st["cycleKey"], st["rxBytes"], st["txBytes"]), ("2026-12-05", 0, 0))

        st, dirty, flush = daemon.advance_cycle_traffic(st, net(3000, 1500), ts(2026, 12, 10, 13), pol)
        self.assertTrue(dirty and not flush)
        self.assertEqual((st["rxBytes"], st["txBytes"]), (2000, 1000))

        # 重启后内核计数器归零重跑，必须续加而非清空当月累计
        st, dirty, flush = daemon.advance_cycle_traffic(st, net(400, 250), ts(2026, 12, 10, 14), pol)
        self.assertTrue(flush)
        self.assertEqual((st["rxBytes"], st["txBytes"]), (2400, 1250))

        # 32 位上限附近回绕
        near_max = (1 << 32) - 100
        st["lastRawRx"] = near_max
        st["lastRawTx"] = near_max
        st, _, _ = daemon.advance_cycle_traffic(st, net(50, 20), ts(2026, 12, 10, 15), pol)
        self.assertEqual((st["rxBytes"], st["txBytes"]), (2550, 1370))

        # 切换网卡只重置基线，不把新网卡历史启动累计叠加进来
        st, _, flush = daemon.advance_cycle_traffic(st, net(999_999, 888_888, iface="ens3", idx=3), ts(2026, 12, 10, 16), pol)
        self.assertTrue(flush)
        self.assertEqual((st["iface"], st["rxBytes"], st["txBytes"]), ("ens3", 2550, 1370))

        # 幂等校准：同 ID 重复调用不再重置累计
        cal_pol = {"resetDay": 5, "tzOffsetMin": 480, "calibration": {"id": "cal-1", "rxBytes": 100_000, "txBytes": 50_000}}
        st, _, flush = daemon.advance_cycle_traffic(st, net(1_000_000, 900_000, iface="ens3", idx=3), ts(2026, 12, 11), cal_pol)
        self.assertTrue(flush)
        self.assertEqual((st["rxBytes"], st["txBytes"], st["lastCalibrationId"]), (100_000, 50_000, "cal-1"))
        st, _, _ = daemon.advance_cycle_traffic(st, net(1_000_500, 900_200, iface="ens3", idx=3), ts(2026, 12, 11, 13), cal_pol)
        self.assertEqual((st["rxBytes"], st["txBytes"]), (100_500, 50_200))

        # 跨入下月账单日自动归零
        st, _, flush = daemon.advance_cycle_traffic(st, net(1_001_000, 900_600, iface="ens3", idx=3), ts(2027, 1, 5), cal_pol)
        self.assertTrue(flush)
        self.assertEqual((st["cycleKey"], st["rxBytes"], st["txBytes"]), ("2027-01-05", 0, 0))

        # 冷启与切换账单日自动从 vnstat 按日无损回填历史流量（不归零）
        seeder = Mock(side_effect=[(230_000, 240_000), (120_000, 130_000)])
        seeded_st, _, _ = daemon.advance_cycle_traffic(
            None, net(5000, 6000), ts(2026, 12, 20),
            {"resetDay": 1, "tzOffsetMin": 480, "calibration": None, "configured": False},
            vnstat_seeder=seeder,
        )
        self.assertEqual((seeded_st["seededFrom"], seeded_st["rxBytes"], seeded_st["txBytes"]), ("vnstat", 230_000, 240_000))
        changed_st, _, flush = daemon.advance_cycle_traffic(
            seeded_st, net(5500, 6500), ts(2026, 12, 20, 13),
            {"resetDay": 5, "tzOffsetMin": 480, "calibration": None, "configured": True},
            vnstat_seeder=seeder,
        )
        self.assertTrue(flush)
        self.assertEqual((changed_st["cycleKey"], changed_st["configured"], changed_st["rxBytes"], changed_st["txBytes"]), ("2026-12-05", True, 120_000, 130_000))

    def test_remote_agent_cycle_traffic_live_delta_and_apply(self):
        v3 = self.root / "v3"
        v3.mkdir()
        now = int(time.time())
        cycle_start = self.ctx["_compute_cycle_key"](now, 5, 480)
        # 未配置且零起步时若机器装有 vnstat，必须让位给 vnstat 不得覆写归零
        (v3 / "cycle_traffic.json").write_text(json.dumps({
            "version": 1, "cycleKey": cycle_start, "resetDay": 1, "tzOffsetMin": 480,
            "configured": False, "seededFrom": "zero",
            "iface": "eth0", "ifindex": 2, "rxBytes": 0, "txBytes": 0,
            "lastRawRx": 500, "lastRawTx": 800, "lastCalibrationId": None, "calibratedAt": None, "updatedAt": now,
        }), encoding="utf-8")
        with patch.object(self.ctx["shutil"], "which", return_value="/usr/bin/vnstat"):
            self.assertIsNone(self.ctx["get_cycle_traffic_monthly"]("eth0", 900, 1100))

        (v3 / "cycle_traffic.json").write_text(json.dumps({
            "version": 1, "cycleKey": cycle_start, "resetDay": 5, "tzOffsetMin": 480,
            "configured": True, "seededFrom": "vnstat",
            "iface": "eth0", "ifindex": 2, "rxBytes": 10_000, "txBytes": 20_000,
            "lastRawRx": 500, "lastRawTx": 800, "lastCalibrationId": None, "calibratedAt": None, "updatedAt": now,
        }), encoding="utf-8")

        live = self.ctx["get_cycle_traffic_monthly"]("eth0", 900, 1100)
        self.assertEqual(live["source"], "v3_cycle")
        self.assertEqual(live["cycleStart"], cycle_start)
        self.assertEqual((live["rxBytes"], live["txBytes"]), (10_400, 20_300))

        # 旧版守护文件缺少 CYCLE_TRAFFIC_PATH 时拒绝并提示升级
        fake_bin = self.root / "old-daemon.py"
        fake_bin.write_text("#!/usr/bin/env python3\n# old\n", encoding="utf-8")
        self.ctx["CYCLE_V3_BIN"] = str(fake_bin)
        with self.assertRaises(ValueError):
            self.ctx["handle_cycle_traffic_apply"]({"resetDay": 5})

        # 参数非法拦截
        fake_bin.write_text("#!/usr/bin/env python3\nCYCLE_TRAFFIC_PATH = 'ok'\n", encoding="utf-8")
        with self.assertRaises(ValueError):
            self.ctx["handle_cycle_traffic_apply"]({"resetDay": 0})
        with self.assertRaises(ValueError):
            self.ctx["handle_cycle_traffic_apply"]({"resetDay": 5, "rxBytes": 100})

        # 正常下发并由 SIGHUP 模拟守护即时落盘确认
        self.ctx["CYCLE_APPLY_WAIT_SEC"] = 0.2
        self.ctx["get_iface"] = lambda: "eth0"
        self.ctx["read_net_bytes"] = lambda iface: (2000, 3000, 0, 0, 0, 0, 0, 0)

        def fake_kill(cmd, timeout=3):
            pol = json.loads((v3 / "cycle_policy.json").read_text(encoding="utf-8"))
            cal = pol["calibration"]
            (v3 / "cycle_traffic.json").write_text(json.dumps({
                "version": 1, "cycleKey": cycle_start, "resetDay": pol["resetDay"], "tzOffsetMin": pol["tzOffsetMin"],
                "configured": True, "seededFrom": "calibration",
                "iface": "eth0", "ifindex": 2, "rxBytes": cal["rxBytes"], "txBytes": cal["txBytes"],
                "lastRawRx": 2000, "lastRawTx": 3000, "lastCalibrationId": cal["id"], "calibratedAt": now, "updatedAt": now,
            }), encoding="utf-8")
            return "", "", 0

        self.ctx["run_cmd"] = fake_kill
        with patch.object(self.ctx["shutil"], "which", return_value="/bin/systemctl"):
            res = self.ctx["handle_cycle_traffic_apply"]({"resetDay": 5, "tzOffsetMin": 480, "rxBytes": 123_456, "txBytes": 654_321})
        self.assertTrue(res["ok"] and res["applied"])
        self.assertEqual((res["rxBytes"], res["txBytes"], res["resetDay"]), (123_456, 654_321, 5))


class PacketLossRegressions(unittest.TestCase):
    def setUp(self):
        self.ctx = sandbox(SOURCE.parent)
        self.ctx["probe_interface_error"] = lambda interface: 0
        self.ctx["get_wg_tunnel_info"] = lambda: None
        self.ctx["_v3_is_globally_routable"] = lambda address: address.startswith("192.0.2.")
        self.result = SimpleNamespace(stdout="10 packets transmitted, 2 received, 80% packet loss\n"
                                     "64 bytes: icmp_seq=1 ttl=50 time=12.25 ms\n"
                                     "64 bytes: icmp_seq=2 ttl=50 time<1 ms\n",
                                     stderr="", returncode=0)
        self.process = patch.object(self.ctx["subprocess"], "run", return_value=self.result)
        self.run = self.process.start()
        self.addCleanup(self.process.stop)

    def test_packet_loss_parses_rtt_and_keeps_df_and_binding(self):
        result = self.ctx["handle_packet_loss_test"]({"count": 10, "publicTarget": "192.0.2.1", "egressInterface": "eth0"})
        self.assertEqual(result["inbound"]["target"], "192.0.2.1")
        self.assertIsNone(result["wireguard"])
        self.assertEqual([bucket["sizeBytes"] for bucket in result["inbound"]["buckets"]], [56, 512, 1400])
        bucket = result["inbound"]["buckets"][0]
        self.assertEqual((bucket["sent"], bucket["received"], bucket["samplesMs"]), (10, 2, [12.25, 0.5]))
        for call in self.run.call_args_list:
            command = call.args[0]
            self.assertEqual(command[command.index("-M") + 1], "do")
            self.assertEqual(command[command.index("-I") + 1], "eth0")
            self.assertLessEqual(call.kwargs["timeout"], 25)
            self.assertEqual(call.kwargs["env"]["LC_ALL"], "C")

    def test_packet_loss_validates_count_size_bool_interface_and_target(self):
        with self.assertRaises(ValueError):
            self.ctx["handle_packet_loss_test"]({})
        cases = [{"count": value} for value in (True, False, 4, 21, "10", 10.0)]
        cases += [{"publicSizes": value} for value in ([True], [31], [1473], [], [56] * 4, "56")]
        cases += [{"publicTarget": value} for value in (True, "example.com;id", "-localhost", "192.0.2.1%eth0", chr(0))]
        cases += [{"includeWireguard": value} for value in (1, None, "true")]
        for params in cases:
            with self.subTest(params=params), self.assertRaises(ValueError):
                self.ctx["handle_packet_loss_test"]({"count": 10, **params})
        self.ctx["probe_interface_error"] = lambda interface: 11
        with self.assertRaises(ValueError):
            self.ctx["handle_packet_loss_test"]({"count": 10, "egressInterface": "bad;iface"})
        self.run.assert_not_called()

    def test_packet_loss_rejects_any_unroutable_dns_result_and_prefers_ipv4(self):
        socket = self.ctx["socket"]
        addresses = [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("192.0.2.1", 0)),
                     (socket.AF_INET, socket.SOCK_STREAM, 6, "", ("198.51.100.1", 0))]
        with patch.object(socket, "getaddrinfo", return_value=addresses):
            with self.assertRaises(ValueError):
                self.ctx["handle_packet_loss_test"]({"count": 10, "publicTarget": "example.com"})
        self.run.assert_not_called()
        self.ctx["_v3_is_globally_routable"] = lambda address: True
        # Only the family tag is simulated. Both opaque test endpoints stay in RFC 5737.
        addresses[0] = (socket.AF_INET6, socket.SOCK_STREAM, 6, "", ("192.0.2.1", 0, 0, 0))
        with patch.object(socket, "getaddrinfo", return_value=addresses):
            result = self.ctx["handle_packet_loss_test"]({"count": 10, "publicTarget": "example.com"})
        self.assertEqual(result["inbound"]["target"], "198.51.100.1")
        self.assertTrue(all(call.args[0][-1] == "198.51.100.1" for call in self.run.call_args_list))

    def test_packet_loss_reserved_literal_rejected_by_real_route_guard(self):
        ctx = sandbox(SOURCE.parent)
        with self.assertRaisesRegex(ValueError, "非公网"):
            ctx["handle_packet_loss_test"]({"count": 10, "publicTarget": "203.0.113.2"})
        self.run.assert_not_called()

    def test_packet_loss_wg_payload_is_fixed_capped_and_interface_bound(self):
        self.ctx["get_wg_tunnel_info"] = lambda: {"interfaces": [{"name": "wg0", "peers": []}]}
        self.ctx["_private_wg_host"] = lambda interfaces: ("wg0", "192.0.2.2")
        result = self.ctx["handle_packet_loss_test"]({"count": 10, "publicSizes": [1472]})
        buckets = result["wireguard"]["buckets"]
        self.assertEqual([bucket["sizeBytes"] for bucket in buckets], [56, 512, 1292])
        for call in self.run.call_args_list:
            command = call.args[0]
            self.assertEqual(command[command.index("-I") + 1], "wg0")
            self.assertLessEqual(int(command[command.index("-s") + 1]), 1292)
        self.assertIsNone(result["inbound"])
        self.run.reset_mock()
        self.assertIsNone(self.ctx["handle_packet_loss_test"]({"count": 5, "includeWireguard": False})["wireguard"])
        self.run.assert_not_called()

    def test_packet_loss_public_and_bound_tunnel_legs_keep_ascending_sizes_and_wg_cap(self):
        self.ctx["get_wg_tunnel_info"] = lambda: {"interfaces": [{"name": "wg0", "peers": []}]}
        self.ctx["_private_wg_host"] = lambda interfaces: ("wg0", "192.0.2.2")
        params = {"count": 20, "publicTarget": "192.0.2.1", "egressInterface": "eth0",
                  "publicSizes": [1400, 56, 512], "wireguardSizes": [1472]}
        self.ctx["handle_packet_loss_test"](params)
        commands = [call.args[0] for call in self.run.call_args_list]
        eth_sizes = [int(cmd[cmd.index("-s") + 1]) for cmd in commands if cmd[cmd.index("-I") + 1] == "eth0"]
        wg_sizes = [int(cmd[cmd.index("-s") + 1]) for cmd in commands if cmd[cmd.index("-I") + 1] == "wg0"]
        self.assertEqual(eth_sizes, [56, 512, 1400])
        self.assertEqual(wg_sizes, [56, 512, 1292])
        self.assertEqual(len(commands), 6)
        self.assertTrue(all(cmd[cmd.index("-c") + 1] == "20" for cmd in commands))
        self.ctx["PACKET_LOSS_WG_SIZES"] = (56, 512, 1400)
        with self.assertRaises(ValueError):
            self.ctx["handle_packet_loss_test"](params)
        self.assertEqual(self.run.call_count, 6)

    def test_packet_loss_detects_mtu_block_and_reports_execution_failure(self):
        self.result.returncode = 1
        for message in ("ping: local error: Message too long", "Frag needed", "mtu=1320"):
            self.result.stderr = message
            result = self.ctx["handle_packet_loss_test"]({"count": 10, "publicTarget": "192.0.2.1"})
            self.assertTrue(all(bucket["mtuBlocked"] for bucket in result["inbound"]["buckets"]))
        self.result.stdout = ""
        self.result.stderr = "operation not permitted"
        self.result.returncode = 2
        result = self.ctx["handle_packet_loss_test"]({"count": 10, "publicTarget": "192.0.2.1"})
        self.assertTrue(all(bucket["sent"] == 0 and bucket["error"] for bucket in result["inbound"]["buckets"]))

    def test_packet_loss_discovery_timeout_sends_no_packets(self):
        release = threading.Event()
        self.addCleanup(release.set)
        self.ctx["PACKET_LOSS_DISCOVERY_TIMEOUT_SEC"] = 0.01
        self.ctx["_packet_loss_discover"] = lambda *_args: (release.wait(1), None)
        with self.assertRaisesRegex(ValueError, "超时"):
            self.ctx["handle_packet_loss_test"]({"count": 10, "publicTarget": "192.0.2.1"})
        self.run.assert_not_called()

    def test_packet_loss_budget_preserves_partial_output_without_unsent_loss(self):
        subprocess = self.ctx["subprocess"]
        self.run.side_effect = subprocess.TimeoutExpired("ping", 1, output=b"64 bytes: icmp_seq=1 ttl=50 time=2 ms\n")
        bucket = self.ctx["_packet_loss_ping"]("192.0.2.1", None, 56, 20, time.monotonic() + 1)
        self.assertEqual((bucket["sent"], bucket["received"], bucket["samplesMs"]), (1, 1, [2.0]))
        self.assertIsNotNone(bucket["error"])
        self.run.reset_mock()
        bucket = self.ctx["_packet_loss_ping"]("192.0.2.1", None, 56, 20, time.monotonic() - 1)
        self.assertEqual((bucket["sent"], bucket["received"]), (0, 0))
        self.run.assert_not_called()


class ServerTuningBaselineTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.ctx = sandbox(self.root)

    def test_new_vless_and_ss2022_inbounds_default_tfo_and_local_dns(self):
        self.ctx["run_cmd"] = lambda cmd, timeout=8: ("PrivateKey: priv_demo\nPublicKey: pub_demo\n", "", 0)
        vless = self.ctx["_build_vps_inbound"](
            "vless", "vless-in", 443, {"sni": "example.com"}, existing=None, local_dns_tag="local-dns"
        )
        self.assertTrue(vless["tcp_fast_open"])
        self.assertEqual(vless["tls"]["reality"]["handshake"]["domain_resolver"], "local-dns")

        ss = self.ctx["_build_vps_inbound"]("shadowsocks", "ss-in", 9444, {}, existing=None)
        self.assertTrue(ss["tcp_fast_open"])

    def test_memory_profiles_scale_conservatively_for_small_hosts(self):
        small = self.ctx["_tuning_memory_profile"](702, "front")
        medium = self.ctx["_tuning_memory_profile"](1536, "landing")
        large = self.ctx["_tuning_memory_profile"](4096, "standalone")
        self.assertEqual((small["tier"], small["memoryHigh"], small["memoryMax"], small["initcwnd"]), ("small", "192M", "288M", 32))
        self.assertEqual((medium["tier"], medium["memoryHigh"], medium["initcwnd"]), ("medium", "384M", 24))
        self.assertEqual((large["tier"], large["memoryMax"]), ("large", "1024M"))

    def test_front_patch_passes_relay_health_check_route_with_local_reality_dns(self):
        import importlib.util
        relay_path = SOURCE.parent / "relay_health.py"
        spec = importlib.util.spec_from_file_location("relay_health_check", relay_path)
        relay_mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(relay_mod)

        orig = {
            "inbounds": [
                {
                    "type": "vless",
                    "tag": "vless-in",
                    "listen_port": 443,
                    "tls": {"enabled": True, "reality": {"enabled": True, "handshake": {"server": "example.com", "server_port": 443}}},
                }
            ],
            "outbounds": [
                {"type": "shadowsocks", "tag": "ss-exit", "method": "2022-blake3-aes-128-gcm", "server": "198.51.100.10", "server_port": 9444}
            ],
            "route": {"final": "ss-exit", "rules": [{"action": "sniff"}, {"auth_user": ["alice"], "outbound": "ss-exit"}]},
        }
        patched, notes = self.ctx["_patch_singbox_for_role"](orig, "front", "eth0", (1, 14, 10))
        self.assertEqual(notes, [])
        self.assertTrue(patched["inbounds"][0]["tcp_fast_open"])
        self.assertEqual(patched["inbounds"][0]["tls"]["reality"]["handshake"]["domain_resolver"], "local-dns")
        self.assertTrue(patched["dns"]["optimistic"])
        self.assertEqual(relay_mod.check_route(patched, "198.51.100.10", 9444), "ok")

    def test_landing_patch_supports_114_failover_and_113_compat_and_strips_v6_reject(self):
        orig = {
            "inbounds": [{"type": "shadowsocks", "tag": "ss-in", "listen_port": 9444, "method": "2022-blake3-aes-128-gcm"}],
            "outbounds": [{"type": "direct", "tag": "direct"}],
            "route": {"final": "direct", "rules": [{"ip_cidr": ["::/0"], "action": "reject"}]},
        }
        p114, _ = self.ctx["_patch_singbox_for_role"](orig, "landing", "eth0", (1, 14, 10))
        self.assertTrue(p114["dns"]["optimistic"])
        self.assertEqual(p114["dns"]["final"], "doh-fallback")
        self.assertEqual(p114["dns"]["strategy"], "prefer_ipv4")
        self.assertTrue(p114["inbounds"][0]["tcp_fast_open"])
        self.assertFalse(any(r.get("ip_cidr") in ("::/0", ["::/0"]) for r in p114["route"]["rules"]))
        self.assertTrue(any(r.get("ip_is_private") is True and r.get("action") == "reject" for r in p114["route"]["rules"]))
        self.assertTrue(any(r.get("ip_cidr") == ["100.64.0.0/10", "::ffff:0:0/96"] for r in p114["route"]["rules"]))

        p113, _ = self.ctx["_patch_singbox_for_role"](orig, "landing", "eth0", (1, 13, 5))
        self.assertNotIn("optimistic", p113["dns"])
        self.assertEqual(p113["dns"]["final"], "doh-primary")

    def test_apply_creates_backup_guards_dual_stack_and_rolls_back_on_failure(self):
        cfg_path = self.root / "config.json"
        orig_cfg = {
            "inbounds": [{"type": "shadowsocks", "tag": "ss-in", "listen_port": 9444, "method": "2022-blake3-aes-128-gcm"}],
            "outbounds": [{"type": "direct", "tag": "direct"}],
            "route": {"final": "direct", "rules": []},
        }
        cfg_path.write_text(json.dumps(orig_cfg), encoding="utf-8")
        sysctl_path = self.root / "99-nodedeck-tuning.conf"
        nic_path = self.root / "nodedeck-nic-tuning.service"
        dropin_path = self.root / "99-nodedeck-perf.conf"
        journald_path = self.root / "99-nodedeck-journald.conf"
        backup_root = self.root / "tuning-backups"
        self.ctx.update({
            "SINGBOX_DIR": str(self.root),
            "CONFIG_PATH": str(cfg_path),
            "SERVER_TUNING_SYSCTL_PATH": str(sysctl_path),
            "SERVER_TUNING_NIC_SERVICE_PATH": str(nic_path),
            "SERVER_TUNING_SINGBOX_DROPIN_PATH": str(dropin_path),
            "SERVER_TUNING_JOURNALD_DROPIN_PATH": str(journald_path),
            "SERVER_TUNING_BACKUP_ROOT": str(backup_root),
            "_has_systemd": lambda: True,
            "_is_root": lambda: True,
            "get_iface": lambda: "eth0",
            "get_sb_ver": lambda: "sing-box version 1.14.10",
            "_read_total_memory_mib": lambda: 702,
            "_check_singbox_config": lambda path, timeout: None,
            "_detect_global_ipv6": lambda iface: (["2001:db8::1"], False),
            "_detect_networkd_version": lambda: 257,
            "run_cmd": lambda cmd, timeout=8: ("", "", 0),
            "_restart_singbox": lambda: None,
        })
        # Guard: refuse disabling IPv6 on a dual-stack interface with global IPv6
        with self.assertRaisesRegex(ValueError, "禁止对双栈网卡禁用 IPv6"):
            self.ctx["handle_server_tuning_apply"]({"role": "front", "disableLinkLocalIpv6": True})
        self.assertFalse(sysctl_path.exists())

        # Happy path: writes all managed files and executable RESTORE.sh
        result = self.ctx["handle_server_tuning_apply"]({"role": "landing"})
        self.assertTrue(result["ok"])
        self.assertTrue(Path(result["restoreScript"]).is_file())
        self.assertTrue(sysctl_path.is_file() and "tcp_reordering = 10" in sysctl_path.read_text(encoding="utf-8"))
        self.assertTrue(nic_path.is_file() and "initcwnd 24" in nic_path.read_text(encoding="utf-8"))
        self.assertTrue(dropin_path.is_file() and "MemoryMax=288M" in dropin_path.read_text(encoding="utf-8"))
        self.assertTrue(journald_path.is_file() and "SystemMaxUse=64M" in journald_path.read_text(encoding="utf-8"))
        updated_cfg = json.loads(cfg_path.read_text(encoding="utf-8"))
        self.assertEqual(updated_cfg["dns"]["strategy"], "prefer_ipv4")

        # Failure rollback: restore original config & remove newly created files
        cfg_path.write_text(json.dumps(orig_cfg), encoding="utf-8")
        for p in (sysctl_path, nic_path, dropin_path, journald_path):
            p.unlink()
        def fail_restart():
            raise RuntimeError("simulated restart failure")
        self.ctx["_restart_singbox"] = fail_restart
        with self.assertRaisesRegex(RuntimeError, "simulated restart failure"):
            self.ctx["handle_server_tuning_apply"]({"role": "landing"})
        self.assertEqual(json.loads(cfg_path.read_text(encoding="utf-8")), orig_cfg)
        self.assertFalse(sysctl_path.exists())
        self.assertFalse(dropin_path.exists())


if __name__ == "__main__":
    unittest.main()
