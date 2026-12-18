import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import baseline


def run():
    return {"schema": 1, "evidence": "synthetic", "build": "old",
            **{k: "fixture" for k in baseline.CONDITIONS},
            "exe_sha256": "e" * 64, "fixture_sha256": "f" * 64,
            "samples": [{"t_s": i, "cpu_cores": 0 if i < 95 else 1,
                         "private_bytes": i * baseline.MIB}
                        for i in range(100)]}


class BaselineTests(unittest.TestCase):
    def test_report_does_not_turn_missing_into_zero(self):
        report = baseline.summarize(run())
        self.assertTrue(report["exploratory"])
        r = report["metrics"]
        self.assertEqual(r["cpu_cores"]["p95"], 0)
        self.assertEqual(r["cpu_cores"]["p99"], 1)
        self.assertIsNone(r["private_working_set_bytes"]["peak"])
        self.assertEqual(r["private_working_set_bytes"]["status"], "not_measured")

    def test_partial_metrics_and_low_counts(self):
        r = run()
        r["samples"] = r["samples"][:2]
        r["samples"][0].pop("private_bytes")
        m = baseline.summarize(r)["metrics"]["private_bytes"]
        self.assertEqual((m["status"], m["samples"], m["p99"]), ("partial", 1, None))

    def test_rejects_duplicate_time_and_non_numeric_metric(self):
        for field, value in [("t_s", 0), ("cpu_cores", True), ("cpu_cores", float("nan"))]:
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                r = run()
                r["samples"][1][field] = value
                baseline.summarize(r)

    def test_flags_mismatched_conditions(self):
        r, other = run(), {**run(), "build": "next", "display_mode": "changed"}
        result = baseline.suite([[r], [other]])
        self.assertFalse(result["matched_conditions"])
        self.assertEqual(result["unmatched_conditions"], ["display_mode"])

    def test_mixed_binary_group_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "exact executable"):
            baseline.suite([[run(), {**run(), "exe_sha256": "0" * 64}]])

    def test_reproducible_wav_and_large_playlist(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)
            self.assertEqual(baseline.manifest(p / "a", 2), baseline.manifest(p / "b", 2))
            with wave.open(str(p / "a" / "tone-marker-48k-mono.wav"), "rb") as w:
                self.assertEqual((w.getframerate(), w.getnframes(), w.getsampwidth()), (48000, 96000, 2))
            self.assertEqual(len((p / "a" / "tracks.jsonl").read_text(encoding="utf-8").splitlines()), 10000)

    def test_cli_exit_and_json(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "trial.json"
            p.write_text(json.dumps(run()), encoding="utf-8")
            c = [sys.executable, baseline.__file__, "summarize", "--build", str(p)]
            good = subprocess.run(c, check=True, capture_output=True, text=True)
            self.assertEqual(json.loads(good.stdout)["groups"][0]["build"], "old")
            p.write_text("{}", encoding="utf-8")
            bad = subprocess.run(c, capture_output=True, text=True)
            self.assertEqual(bad.returncode, 2)
            self.assertFalse(bad.stdout)


if __name__ == "__main__":
    unittest.main()
