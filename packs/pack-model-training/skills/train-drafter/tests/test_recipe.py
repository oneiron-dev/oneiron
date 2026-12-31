"""Exercise both programs as they run in the fence, with only the standard library."""

import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SETTINGS = ROOT / "settings/tiny.json"
TRAIN = ROOT / "data/training.jsonl"
HELD = ROOT / "data/held-out.jsonl"
SEED = 0x0D2AF7E2


class Drafter(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.empty = self.folder / "empty.jsonl"
        self.empty.touch()

    def run_script(self, script, *args, status=0):
        cmd = [sys.executable, "-I", "-B", ROOT / "scripts" / script, *args]
        result = subprocess.run(cmd, cwd=self.folder, capture_output=True, text=True)
        self.assertEqual(result.returncode, status, result.stderr)

    def train(self, name, rows=TRAIN, settings=SETTINGS, base=None, status=0):
        out = self.folder / name
        extra = [] if base is None else [base]
        self.run_script("train.py", rows, settings, out, *extra, status=status)
        self.assertEqual(out.exists(), status == 0)
        return out

    def evaluate(self, candidate, incumbent, status=0, held=HELD):
        report = self.folder / (candidate.name + ".json")
        self.run_script("evaluate.py", candidate, incumbent, held, SETTINGS, report, status=status)
        self.assertEqual(report.exists(), status == 0)
        if status == 0:
            return json.loads(report.read_bytes())

    def test_scratch_beats_the_untrained_incumbent(self):
        trained = self.train("candidate")
        data = trained.read_bytes()
        length, = struct.unpack_from("<Q", data)
        self.assertEqual(length % 8, 0)
        header = json.loads(data[8:8 + length])
        meta = header["__metadata__"]
        settings = json.loads(SETTINGS.read_bytes())
        for key in ("target_model", "target_tokenizer", "runtime", "seed", "vocab_size"):
            self.assertEqual(meta[key], str(settings[key]))
        self.assertEqual(meta["rows_trained"], "4")
        table = header["draft_logits"]
        self.assertEqual(table["dtype"], "F32")
        self.assertEqual(table["shape"], [32, 32])
        self.assertEqual(table["data_offsets"], [0, 4 * 32 * 32])
        logits = struct.unpack("<1024f", data[8 + length:])
        self.assertGreater(logits[32 + 2], logits[32])  # 1 -> 2, never 1 -> 0

        report = self.evaluate(trained, self.train("baseline", self.empty))
        self.assertTrue(report["passed"])
        self.assertEqual(report["seed"], SEED)
        self.assertEqual((report["cases"], report["families"]), (7, 6))
        # Two mail turns count once, at (2 + 4) / 2. Five other families gain four each.
        self.assertAlmostEqual(report["mean_accepted_gain"], 23 / 6)
        self.assertAlmostEqual(report["noise"], 1 / 6)
        self.assertEqual(report["quality_low"], 1.0)
        offer = report["offer"]
        self.assertEqual(offer["seat"], "drafter")
        self.assertEqual(offer["place"], "local_vault")
        self.assertIsNone(offer["cost"])
        self.assertEqual(offer["rows"]["training"], 4)
        self.assertEqual(offer["rows"]["held_out"], 7)
        self.assertEqual(offer["do_nothing_baseline"]["score"], report["incumbent_mean_accepted"])

    def test_inverted_transitions_lose_even_with_a_follow_limit(self):
        reversed_rows = self.folder / "backwards"
        turns = (json.loads(line)["tokens"] for line in TRAIN.read_text().splitlines())
        reversed_rows.write_text("".join(json.dumps({"tokens": t[::-1]}) + "\n" for t in turns))
        report = self.evaluate(self.train("loser", reversed_rows), self.train("winner"))
        self.assertFalse(report["passed"])
        self.assertLess(report["mean_accepted_gain"], 0)
        self.assertEqual(report["divergences_seen"], 26)
        self.assertEqual(report["divergences_followed"], 14)

    def test_mismatched_or_corrupt_checkpoint_leaves_no_output(self):
        good = self.train("good")
        for key in ("target_model", "target_tokenizer"):
            with self.subTest(key=key):
                settings = json.loads(SETTINGS.read_bytes())
                settings[key] += "-other"
                changed = self.folder / "changed.json"
                changed.write_text(json.dumps(settings))
                other = self.train(key, settings=changed)
                self.evaluate(good, other, status=1)
                self.train("increment", base=other, status=1)
        broken = self.folder / "truncated"
        broken.write_bytes(good.read_bytes()[:-1])
        self.evaluate(broken, good, status=1)

    def test_bad_input_leaves_no_output(self):
        rows = self.folder / "bad"
        for line in ("{", "{}", '{"tokens":[]}', '{"tokens":[true]}', '{"tokens":[2.5]}',
                     '{"tokens":[-1]}', '{"tokens":[32]}'):
            with self.subTest(line=line):
                rows.write_text('{"tokens":[1,2]}\n' + line)
                self.train("invalid", rows, status=1)
        bad = self.folder / "settings"
        settings = json.loads(SETTINGS.read_bytes())
        settings["smoothing"] = -1
        bad.write_text(json.dumps(settings))
        self.train("invalid", settings=bad, status=1)
        good = self.train("good")
        rows.write_text('{"tokens":[1,2],"source_family":"only"}\n' * 2)
        self.evaluate(good, good, status=1, held=rows)

    def test_repeatable_in_one_pass_or_resumed(self):
        baseline = self.train("empty", self.empty)
        first, second = self.train("first"), self.train("second")
        self.assertEqual(first.read_bytes(), second.read_bytes())
        self.assertEqual(self.evaluate(first, baseline), self.evaluate(second, baseline))
        lines = TRAIN.read_text().splitlines(keepends=True)
        part = self.folder / "part"
        part.write_text("".join(lines[:2]))
        base = self.train("base", part)
        part.write_text("".join(lines[2:]))
        resumed = self.train("resumed", part, base=base)
        self.assertEqual(first.read_bytes(), resumed.read_bytes())
