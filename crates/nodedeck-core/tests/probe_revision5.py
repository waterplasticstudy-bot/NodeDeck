"""Offline dual-protocol scheduling and WireGuard sampling contracts."""
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
from remote_agent_regressions import make_daemon

class ProbeRevisionFive(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix="probe-revision5-")
        self.addCleanup(self.directory.cleanup)
        self.daemon = make_daemon(Path(self.directory.name))
        self.manifest = {"epoch": 1, "sessionEpoch": "test", "budgetResetAt": 99_999,
                         "budgetUsedBytes": 0, "effectiveIntervalMs": {}, "nextDueAtMs": {}}
        self.config = {"enabled": True, "dualProtocol": True, "revision": "r1", "egressInterface": "eth0",
                       "targets": {c: {"host": "192.0.2.1", "proto": "icmp"} for c in ("ct", "cu", "cm")},
                       "comparisonTargets": {c: {"host": "192.0.2.2", "proto": "tcping", "port": 443} for c in ("ct", "cu", "cm")}}

    def test_independent_protocol_cadence_and_sequence(self):
        daemon = self.daemon
        due = {}
        with patch.object(daemon, "execute_single_probe", return_value=(0, 10_000, "v4")) as run:
            first = daemon.run_scheduled_probes(self.config, self.manifest, due, 100)
            self.assertEqual(run.call_count, 6)
            self.assertEqual([r["carrierSeq"]["ct"] for r in first], [1, 1])
            self.assertEqual([r["proto"]["ct"] for r in first], ["icmp", "tcping"])
            self.assertEqual([r["intervalMs"]["ct"] for r in first], [120_000, 450_000])
            self.assertEqual(daemon.run_scheduled_probes(self.config, self.manifest, due, 130), [])
            second = daemon.run_scheduled_probes(self.config, self.manifest, due, 220)
            self.assertEqual(len(second), 1)
            self.assertEqual(second[0]["carrierSeq"]["ct"], 2)
            self.assertEqual(run.call_count, 9)
            self.assertTrue(all(call.args[2] == "eth0" for call in run.call_args_list))

    def test_dns_reservation_and_recorded_family(self):
        d = self.daemon
        due = {}
        settings = {"enabled": True, "targets": {"ct": {"proto": "tcping", "host": "example.com", "port": 443}}}
        self.manifest["budgetUsedBytes"] = d.ACTIVE_BUDGET_CAP_BYTES - d.TCP_V4_EST_BYTES
        with patch.object(d, "execute_single_probe", return_value=(0, 10_000, "v6")) as run:
            paused = d.run_scheduled_probes(settings, self.manifest, {}, 120)[0]
            self.assertEqual(paused["x"][0][0], d.CODE_BUDGET_PAUSED)
            run.assert_not_called()
            self.manifest["budgetUsedBytes"] = 0
            row = d.run_scheduled_probes(settings, self.manifest, due, 120)[0]
            self.assertEqual(row["family"]["ct"], "v6")
            self.assertEqual(row["intervalMs"]["ct"], 300_000)
            self.assertEqual(self.manifest["budgetUsedBytes"], d.TCP_V6_EST_BYTES)
            self.assertEqual(d.run_scheduled_probes(settings, self.manifest, due, 360), [])
            run.return_value = (0, 10_000, "v4")
            row = d.run_scheduled_probes(settings, self.manifest, due, 420)[0]
            self.assertEqual(row["intervalMs"]["ct"], 240_000)
            self.assertEqual(self.manifest["budgetUsedBytes"], d.TCP_V6_EST_BYTES + d.TCP_V4_EST_BYTES)

    def test_parallel_protocols_reserve_one_shared_budget(self):
        daemon = self.daemon
        self.manifest["budgetUsedBytes"] = daemon.ACTIVE_BUDGET_CAP_BYTES - daemon.ICMP_EST_BYTES
        with patch.object(daemon, "execute_single_probe", return_value=(0, 10_000, "v4")) as run:
            rows = daemon.run_scheduled_probes(self.config, self.manifest, {}, 100)
            self.assertEqual(run.call_count, 1)
            self.assertEqual(self.manifest["budgetUsedBytes"], daemon.ACTIVE_BUDGET_CAP_BYTES)
            codes = [cell[0] for row in rows for cell in row["x"]]
            self.assertEqual(codes.count(daemon.CODE_BUDGET_PAUSED), 5)
            self.assertLess(self.manifest["budgetUsedBytes"], daemon.MONTHLY_BUDGET_BYTES)

    def test_wireguard_uses_private_single_host_and_bound_ping(self):
        daemon = self.daemon
        replies = [SimpleNamespace(stdout="wg0", returncode=0),
                   SimpleNamespace(stdout="PUBLIC 10.55.0.1/32", returncode=0),
                   SimpleNamespace(stdout="time=4.5 ms", returncode=0)]
        with patch.object(daemon.shutil, "which", return_value="/stub"), patch.object(daemon.subprocess, "run", side_effect=replies) as run:
            self.assertEqual(daemon.read_wireguard_latency(), {"interface": "wg0", "rttMs": 4.5})
            self.assertEqual(run.call_args.args[0][-3:], ["-I", "wg0", "10.55.0.1"])
        replies = [SimpleNamespace(stdout="wg0", returncode=0),
                   SimpleNamespace(stdout="PUBLIC 0.0.0.0/0", returncode=0),
                   SimpleNamespace(stdout="", returncode=1)]
        with patch.object(daemon.shutil, "which", return_value="/stub"), patch.object(daemon.subprocess, "run", side_effect=replies) as run:
            self.assertIsNone(daemon.read_wireguard_latency())
            self.assertEqual(run.call_count, 3)
        replies = [SimpleNamespace(stdout="wg0", returncode=0),
                   SimpleNamespace(stdout="PUBLIC 0.0.0.0/0", returncode=0),
                   SimpleNamespace(stdout="4: wg0 inet 10.8.0.2/32 scope global wg0", returncode=0),
                   SimpleNamespace(stdout="time=11.4 ms", returncode=0)]
        with patch.object(daemon.shutil, "which", return_value="/stub"), patch.object(daemon.subprocess, "run", side_effect=replies) as run:
            self.assertEqual(daemon.read_wireguard_latency(), {"interface": "wg0", "rttMs": 11.4})
            self.assertEqual(run.call_args.args[0][-3:], ["-I", "wg0", "10.8.0.1"])

if __name__ == "__main__":
    unittest.main()
