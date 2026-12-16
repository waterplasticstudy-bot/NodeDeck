"""Execute remote-agent regressions locally with every external operation stubbed."""
import ast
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
            "run_cmd": lambda cmd, timeout=8: ("active", "", 0),
        }
        selected = [
            FUNCTIONS[name]
            for name in (
                "_load_storage_policy",
                "_save_storage_policy",
                "_installed_ledger_schema_version",
                "_read_vps_ledger_status",
                "_read_vps_storage_health",
                "_prune_vps_metrics_file",
                "handle_history",
                "handle_ledger_manage",
            )
        ]
        exec(compile(ast.Module(body=selected, type_ignores=[]), str(SOURCE), "exec"), namespace)

        # 1. History query filters by window
        hist = namespace["handle_history"]({"hours": 24})
        self.assertEqual(len(hist["samples"]), 5)
        self.assertEqual(hist["storageHealth"]["guardStatus"], "ok")
        self.assertEqual(hist["storageHealth"]["schemaVersion"], 2)

        # 2. Policy change prunes expired records immediately
        res_pol = namespace["handle_ledger_manage"]({"action": "set_policy", "retentionDays": 3})
        self.assertTrue(res_pol["ok"])
        self.assertEqual(res_pol["storageHealth"]["retentionDays"], 3)
        self.assertEqual(res_pol["storageHealth"]["sampleCount"], 5)

        # 3. Clear IP history preserves traffic bytes
        res_ip = namespace["handle_ledger_manage"]({"action": "clear_ip_history"})
        self.assertTrue(res_ip["ok"])
        saved_ledger = json.loads(ledger_file.read_text(encoding="utf-8"))
        self.assertEqual(saved_ledger["users"]["Alice"]["todayUp"], 100)
        self.assertEqual(saved_ledger["users"]["Alice"]["recentIps"], [])
        self.assertEqual(saved_ledger["concurrentEvents"], [])

        # 4. Prune metrics clears history file while keeping ledger intact
        res_prune = namespace["handle_ledger_manage"]({"action": "prune_metrics"})
        self.assertTrue(res_prune["ok"])
        self.assertEqual(res_prune["storageHealth"]["sampleCount"], 0)
        self.assertEqual(json.loads(ledger_file.read_text(encoding="utf-8"))["users"]["Alice"]["todayDown"], 200)


if __name__ == "__main__":
    unittest.main()
