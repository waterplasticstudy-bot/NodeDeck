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


if __name__ == "__main__":
    unittest.main()
