"""Synthetic local data only. No systemctl, remote probes or credentials."""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))
import collect_v3 as v3
import report_snapshot as report

NOW = 1_797_984_000_000


def metric(at=NOW):
    return {"v": 3, "t": at // 1000, "x": [117, 512, 357, 45_000_000, 30_000_000],
            "d": 30_000, "k": [500, 2], "iface": "not-exported", "agentEpoch": "private-generation"}


def probe(i, result=(0, 120_000), *, rev="x", proto="tcping", family="v4"):
    return {"v": 3, "t": NOW // 1000 - (14-i) * 60, "x": [list(result), None, None],
            "e": 1, "r": rev, "sessionEpoch": "private-session", "carrierSeq": {"ct": i + 1},
            "family":{"ct": family}, "proto":{"ct": proto}, "intervalMs":{"ct": 60_000}}


def inspect(kind):
    return {"process":"running", "restartCount":3}


class CollectTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def write(self, stream, *rows):
        file = self.root / (stream + "_history.jsonl")
        file.write_bytes(("".join(json.dumps(row) + "\n" for row in rows) + '{"partial":').encode())

    def test_real_v3_units_independent_times_and_missing_data(self):
        self.write("metrics", metric(NOW - 360_000))
        self.write("probe", probe(14))
        value = report.normalize(v3.collect("entry_b", NOW, self.root, inspect), "entry_b", NOW)
        self.assertEqual(value["host"], {"cpuPct":11.7, "memoryPct":51.2, "diskPct":35.7,
                                        "rxMbps":12, "txMbps":8, "tcpRetransmitPct":0.4})
        self.assertEqual(value["health"], "unknown")
        self.assertNotEqual(value["measuredAt"]["host"], value["observedAt"])
        self.assertEqual(value["bot"], inspect("bot"))
        self.assertNotIn("lastPollOk", value["bot"])
        self.assertNotIn("private", json.dumps(value))
        self.assertNotIn("iface", json.dumps(value))
        self.assertNotIn("not-exported", json.dumps(value))

    def test_gateway_permissions_do_not_manufacture_a_fresh_timestamp(self):
        with self.assertRaises(report.SnapshotError):
            v3.collect("entry_a", NOW, self.root, lambda _: {})
        self.write("metrics", metric(NOW-360_000), metric(NOW+1_000))
        result = v3.collect("entry_a", NOW, self.root, lambda _: {})
        self.assertEqual(result["observedAt"], report.iso_time(NOW-360_000))
        self.assertNotIn("bot", result)
        self.assertNotIn("service", result)

    def test_exit_never_opens_probe_history_or_bot(self):
        self.write("metrics", metric())
        with mock.patch.object(v3, "history", wraps=v3.history) as read:
            status = mock.Mock(return_value={"process":"stopped"})
            result = v3.collect("exit", NOW, self.root, status)
            status.assert_called_once_with("gateway")
            self.assertEqual(read.call_count, 1)
        self.assertEqual(result["health"], "error")
        self.assertNotIn("bot", result)
        self.assertNotIn("path", result)
        self.assertNotIn("dns", result)

    def test_statistics_ignore_mixed_targets_and_do_not_bridge_loss_or_pause(self):
        rows = [probe(4, (0, 400000), rev="old"), probe(5, (0, 300000), family="v6"),
                probe(6, (0, 220000), proto="icmp"), probe(7), probe(8,(0, 122000)),
                probe(9,(1,None)), probe(10,(0, 145000)), probe(11,(7,None)), probe(12, (0,110000)),
                probe(14), probe(14)]
        item, = v3.carrier_summary(rows, NOW)
        self.assertEqual((item["success"], item["tested"], item["planned"]), (5, 6, 9))
        self.assertEqual(item["jitterMs"], 2)
        self.assertEqual(item["p95Ms"], 145)
        self.assertEqual(item["lastSuccessAt"], report.iso_time(NOW))
        self.assertNotIn("sessionEpoch", item)
        self.assertEqual(v3.carrier_summary([probe(10), probe(14, rev="new", proto="icmp")], NOW), [])

    def test_no_rate_or_retransmit_on_invalid_intervals_and_low_counts(self):
        self.assertNotIn("rxMbps", v3.host_metrics({**metric(), "d":1}))
        self.assertNotIn("tcpRetransmitPct", v3.host_metrics({**metric(), "k":[49,1]}))
        item, = v3.carrier_summary([probe(14,(1,None))], NOW)
        self.assertEqual(item["success"],0)
        self.assertNotIn("p95Ms", item)

    def test_read_only_service_states_and_environment(self):
        with mock.patch("subprocess.run") as run:
            run.return_value.stdout = b"LoadState=loaded\nActiveState=active\nSubState=running\nNRestarts=3\n"
            self.assertEqual(v3.unit_state("bot"), inspect("bot"))
            args, kwargs = run.call_args
            self.assertEqual(args[0][1], "show")
            self.assertEqual(set(kwargs["env"]), {"LC_ALL", "PATH"})
            run.return_value.stdout = b"LoadState=not-found\nActiveState=inactive\n"
            self.assertEqual(v3.unit_state("bot"), {})
            run.side_effect = subprocess.TimeoutExpired("systemctl", 3)
            self.assertEqual(v3.unit_state("bot"), {})

    def test_desktop_contract_fixture(self):
        value = json.loads((Path(__file__).resolve().parents[1] / "tests/cache.json").read_text())
        self.assertEqual(report.normalize(value, "entry_b", NOW), value)

    def test_python_to_worker_contract_all_sources(self):
        self.write("metrics", metric())
        self.write("probe", probe(12), probe(13,(1,None)), probe(14))
        script = """
import { sandbox } from './tests/support.mjs';
import { readFileSync } from 'node:fs';
const { source, at, body } = JSON.parse(readFileSync(0,'utf8'));
const { read, send } = sandbox();
const report = await send(source, body, at);
if (report.status !== 200) throw Error('report rejected');
const row = (await read(at)).sources.find(item => item.source === source);
if (row.stale || row.history.length !== 1) throw Error('bad stored sample');
const { source: alias, role, ...payload } = row.data;
console.log(JSON.stringify(payload));
"""
        for source in report.SOURCE_TOKENS:
            value = report.normalize(v3.collect(source,NOW,self.root,inspect), source, NOW)
            result = subprocess.run(["node", "--input-type=module", "-e", script], check=True, text=True,
                                    input=json.dumps({"source":source,"at":NOW,"body":value}),
                                    cwd=Path(__file__).resolve().parents[1], capture_output=True, timeout=12)
            self.assertEqual(value,json.loads(result.stdout))

    def test_validation_does_not_echo_untrusted_values(self):
        payload = {"schemaVersion":1, "observedAt":report.iso_time(NOW)}
        for invalid in [None, {"health":[]}, {"host":{"sensitive-field":"https://example.invalid"}},
                        {"carriers":[None]}, {"host":{}}, {"host":{"cpuPct":True}},
                        {"outlet":{"state":"ok"}}, {"measuredAt":{"host":report.iso_time(NOW+1000)}}]:
            with self.assertRaises(report.SnapshotError) as cm:
                report.normalize({**payload, **invalid} if invalid else None,"entry_a",NOW)
            self.assertNotIn("sensitive-field", str(cm.exception))

    def test_uploader_rejects_non_origin_redirect_and_invalid_ack(self):
        payload = {"observedAt":report.iso_time(NOW)}
        for url in ["http://probe.invalid", "https://probe.invalid/page", "https://probe.invalid?x", "https://name@probe.invalid"]:
            with self.assertRaises(report.SnapshotError):
                report.upload(url, "entry_a", "", payload)
        with mock.patch.dict(os.environ,{},clear=True), mock.patch("urllib.request.build_opener") as build:
            response = build.return_value.open.return_value.__enter__.return_value
            response.status = 200
            response.read.return_value = b'{"ok":true}'
            with self.assertRaises(RuntimeError):
                report.upload("https://probe.invalid", "entry_a", "", payload)
            self.assertIsNone(build.call_args.args[1]().redirect_request(None,None,302,"",{},"https://other.invalid"))
