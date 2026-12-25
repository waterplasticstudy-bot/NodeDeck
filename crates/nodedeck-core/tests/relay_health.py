"""Offline tests of status handling and configuration gates, without opening any sockets."""
import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

source = Path(__file__).resolve().parents[1] / "assets" / "relay_health.py"
spec = importlib.util.spec_from_file_location("health", source)
health = importlib.util.module_from_spec(spec)
spec.loader.exec_module(health)


class RelayHealthTests(unittest.TestCase):
    def setUp(self):
        self.options = {"path": "example", "landing": False, "port": 443,
                        "expected": "192.0.2.2", "timeout": 1,
                        "urls": ["https://192.0.2.8/trace", "https://example.com/trace"]}
        self.out = {"type": "shadowsocks", "method": "2022-test", "tag": "relay",
                    "server": "192.0.2.2", "server_port": 443}
        self.dns = {"type": "udp", "tag": "resolver", "server": "192.0.2.9", "detour": "relay"}
        self.route = {"final": "relay", "default_domain_resolver": {"server": "resolver"},
                      "rules": [{"action": "sniff"}, {"action": "resolve", "strategy": "ipv4_only"},
                                {"auth_user": ["test"], "outbound": "relay"}]}
        self.config = {"route": self.route, "dns": {"servers": [self.dns]},
                       "outbounds": [self.out, {"tag": "direct", "type": "direct"}]}
        for name, value in (("service_config", self.config), ("run_checks", ["ok", "ok"])):
            mock = patch.object(health, name, return_value=value)
            setattr(self, name, mock.start())
            self.addCleanup(mock.stop)
        # RFC 5737 fixtures stand in for public upstream addresses.
        mock = patch.object(health.ipaddress, "ip_address")
        mock.start().return_value.is_global = True
        self.addCleanup(mock.stop)

    def test_wrong_destination_and_member_bypass_do_not_make_requests(self):
        for key, value in (("server", "192.0.2.3"), ("server_port", 8443), ("method", "legacy"),
                           ("type", "direct"), ("detour", "other")):
            with patch.dict(self.out, {key: value}):
                self.assertEqual(health.inspect(self.options), "routeMismatch")
        self.route["rules"][-1]["outbound"] = "direct"
        self.assertEqual(health.inspect(self.options), "routeMismatch")
        self.run_checks.assert_not_called()

    def test_resolve_requires_exclusive_relay_dns(self):
        for key, value in (("detour", "direct"), ("type", "local"), ("tag", "other")):
            with patch.dict(self.dns, {key: value}):
                self.assertEqual(health.inspect(self.options), "dnsMismatch")
        dns = self.config["dns"]
        for change in ({"rules": [{"server": "other"}]}, {"final": "other"},
                       {"servers": [self.dns, {"tag": "other", "detour": "direct"}]}):
            with patch.dict(dns, change):
                self.assertEqual(health.inspect(self.options), "dnsMismatch")
        self.route["rules"][1] = {"action": "resolve", "server": "other"}
        self.assertEqual(health.inspect(self.options), "dnsMismatch")
        self.run_checks.assert_not_called()

    def test_conditional_resolve_still_checks_dns(self):
        self.route["rules"][1] = {"action": "resolve", "domain": ["example.com"], "server": "resolver"}
        with patch.dict(self.dns, {"detour": "direct"}):
            self.assertEqual(health.inspect(self.options), "dnsMismatch")
        self.run_checks.assert_not_called()
        self.assertEqual(health.inspect(self.options), "ok")
        self.run_checks.assert_called_once()

    def test_domain_passthrough_runs_both_exit_checks(self):
        self.route["rules"].pop(1)
        self.config["dns"]["servers"].insert(0, {"tag": "unused", "type": "local"})
        self.config["dns"]["rules"] = [{"domain": ["example.com"], "server": "unused"}]
        for resolver in ("resolver", {"server": "resolver", "strategy": "prefer_ipv4"}):
            with self.subTest(resolver=resolver):
                self.route["default_domain_resolver"] = resolver
                self.run_checks.reset_mock()
                self.assertEqual(health.inspect(self.options), "ok")
                self.run_checks.assert_called_once_with(self.config, "192.0.2.2", self.options["urls"], 1)
        self.run_checks.return_value = ["ok", "failed"]
        self.assertEqual(health.inspect(self.options), "domainFailed")
        self.run_checks.return_value = ["mismatch", "ok"]
        self.assertEqual(health.inspect(self.options), "exitMismatch")

    def test_domain_passthrough_rejects_bypass_and_ambiguous_resolvers(self):
        self.route["rules"].pop(1)
        for resolver in (None, "", {}, "missing", {"server": "missing"}):
            with patch.dict(self.route, {"default_domain_resolver": resolver}):
                self.assertEqual(health.inspect(self.options), "dnsMismatch")
        for detour in (None, "direct", "other"):
            with patch.dict(self.dns, {"detour": detour}):
                self.assertEqual(health.inspect(self.options), "dnsMismatch")
        with patch.dict(self.config["dns"], {"servers": [self.dns, dict(self.dns)]}):
            self.assertEqual(health.inspect(self.options), "dnsMismatch")
        with patch.dict(self.config, {"outbounds": [self.out, dict(self.out)]}):
            self.assertEqual(health.inspect(self.options), "routeMismatch")
        self.route["rules"].append({"action": "route", "outbound": "direct"})
        self.assertEqual(health.inspect(self.options), "routeMismatch")
        self.run_checks.assert_not_called()

    def test_domain_passthrough_only_needs_the_default_resolver_detour(self):
        self.route["rules"] = []
        self.config["dns"]["servers"] = [{"tag": "resolver", "detour": "relay"}]
        self.assertEqual(health.inspect(self.options), "ok")
        self.run_checks.assert_called_once()
        self.run_checks.reset_mock()
        self.config["dns"]["servers"] = []
        self.assertEqual(health.inspect(self.options), "dnsMismatch")
        self.run_checks.assert_not_called()

    def test_failed_or_different_exit_is_never_green(self):
        for values, result in (
            (["ok", "ok"], "ok"), (["ok", "failed"], "domainFailed"),
            (["failed", "failed"], "probeFailed"), (["failed", "ok"], "probeFailed"),
            (["ok", "mismatch"], "exitMismatch"), (["mismatch", "failed"], "exitMismatch"),
        ):
            self.run_checks.return_value = values
            self.assertEqual(health.inspect(self.options), result)

    def test_landing_checks_both_transports_without_an_external_request(self):
        self.options["landing"] = True
        self.config["inbounds"] = [{"type": "shadowsocks", "method": "2022-test", "listen_port": 443}]
        with patch.object(health.subprocess, "check_output") as ss:
            ss.return_value = 'tcp LISTEN 0 128 *:443 *:* users:(("sing-box",pid=1))\n'
            self.assertEqual(health.inspect(self.options), "listenerMissing")
            ss.return_value += 'udp UNCONN 0 0 *:443 *:* users:(("sing-box",pid=1))\n'
            self.assertEqual(health.inspect(self.options), "listening")
            self.service_config.return_value = None
            self.assertEqual(health.inspect(self.options), "serviceDown")
        self.run_checks.assert_not_called()


if __name__ == "__main__":
    unittest.main()
