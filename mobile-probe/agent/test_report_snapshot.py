import datetime as dt
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import report_snapshot


NOW = int(dt.datetime(2026, 12, 23, tzinfo=dt.timezone.utc).timestamp() * 1000)


def payload(source="entry_a"):
    result = {
        "schemaVersion": 1,
        "observedAt": "2026-12-23T00:00:00.000Z",
        "health": "ok",
        "host": {"cpuPct": 20, "rxMbps": 12.5, "txMbps": 3.5},
        "path": {"tcp443": {"ok": True, "latencyMs": 131}, "ipv4": {"ok": True}, "egress": "match"},
        "carriers": [{"id": "telecom", "success": 10, "tested": 10, "rttAvgMs": 120, "p95Ms": 131}],
    }
    if source == "entry_b":
        result["bot"] = {"process": "running", "lastPollAt": result["observedAt"], "lastPollOk": True}
    return result


class ReportSnapshotTests(unittest.TestCase):
    def test_normalize_keeps_only_contract_fields(self):
        result = report_snapshot.normalize(payload(), "entry_a", NOW)
        self.assertEqual(result["schemaVersion"], 1)
        self.assertEqual(result["host"]["rxMbps"], 12.5)
        self.assertNotIn("source", result)

    def test_rejects_sensitive_or_wrong_source_fields(self):
        bad = payload()
        bad["host"]["publicIp"] = "203.0.113.10"
        with self.assertRaises(report_snapshot.SnapshotError):
            report_snapshot.normalize(bad, "entry_a", NOW)
        with self.assertRaises(report_snapshot.SnapshotError):
            report_snapshot.normalize({**payload(), "bot": {"process": "running"}}, "entry_a", NOW)

    def test_dry_run_payload_stays_small(self):
        body = json.dumps(report_snapshot.normalize(payload("entry_b"), "entry_b", NOW), separators=(",", ":"))
        self.assertLess(len(body.encode("utf-8")), report_snapshot.MAX_BODY_BYTES)

    def test_exit_outlet_summary_is_supported(self):
        value = payload()
        value["outlet"] = {
            "state": "ok",
            "lastVerifiedAt": value["observedAt"],
            "ipv4Only": True,
            "dns": {"dot": "ok", "doh": "ok", "failover": "unknown"},
        }
        result = report_snapshot.normalize(value, "exit", NOW)
        self.assertTrue(result["outlet"]["ipv4Only"])
        self.assertEqual(result["outlet"]["dns"]["dot"], "ok")


if __name__ == "__main__":
    unittest.main()
