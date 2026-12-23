#!/usr/bin/env python3
"""Checks of tools/vault_at_size.py through its command line: what it cannot measure ends with exit 2, never with 1, which says REVERT.

Each case hands it one fault beside a sound rest: a vault folder whose `filled.json` reads, one turn and two questions, a run before with
every number. The program it names is not there, so nothing is ever measured, and a case holds only when the fault itself is told: the exit
code, `cannot measure:` and the words that name it.

Run:  python3 -I tools/test_vault_at_size.py      Exit 0 when every check holds, 1 otherwise. Standard library only.
"""
import gzip
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOL = Path(__file__).resolve().parent / "vault_at_size.py"
GOALS = ("start", "search", "recall", "write", "stop", "memory", "peak", "disk")


def run_before(**changed):
    return {"turns": 100, "machine": "probe", "numbers": {name: [1.0, 2.0] for name in GOALS}, **changed}


def without(held, name):
    return {key: value for key, value in held.items() if key != name}


class WhatCannotBeMeasuredEndsWithTwo(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.mark = self.folder / "filled.json"
        self.mark.write_text(json.dumps({"turns": 100, "place": {}}))
        self.lines("turns", [{"id": "t", "speaker": "user", "at": 1, "text": "a turn"}])
        self.lines("questions", [{"id": "q", "question": "a question"}] * 2)

    def lines(self, name, items):
        with gzip.open(self.folder / f"{name}.jsonl.gz", "wt") as f:
            f.writelines(json.dumps(item) + "\n" for item in items)

    def told(self, fault, *options):
        command = [sys.executable, "-I", "-B", TOOL, "--program", self.folder / "no-program", "--vault", self.folder, "--turns", "100",
                   "--turns-from", self.folder, "--rounds", "1", *options]
        done = subprocess.run(list(map(str, command)), capture_output=True, text=True, timeout=120)
        self.assertEqual(done.returncode, 2, done)
        self.assertRegex(done.stdout, "(?m)^cannot measure: .*" + fault, done)

    def test_a_count_below_one(self):
        for option in ("--rounds", "--asks", "--writes"):
            for count in ("0", "-1"):
                with self.subTest(option=option, count=count):
                    self.told(f"{option} {count}", option, count)

    def test_a_number_of_rows_below_none(self):
        self.told("--recall-rows -1", "--recall-rows", "-1")

    def test_a_run_before_that_does_not_read(self):
        path = self.folder / "before.json"
        numbers = run_before()["numbers"]
        cases = [("does not read as JSON", "{"), ("turns, machine, numbers", "[]")]
        cases += [(f"does not say: {name}", json.dumps(without(run_before(), name))) for name in ("turns", "machine", "numbers")]
        cases += [(f"no list of numbers for {name}", json.dumps(run_before(numbers=without(numbers, name)))) for name in GOALS]
        bad = ([], None, 1.0, ["1.0"], [True], [float("nan")])
        cases += [("no list of numbers for peak", json.dumps(run_before(numbers={**numbers, "peak": values}))) for values in bad]
        cases += [("no list of numbers for start", json.dumps(run_before(numbers=[1.0])))]
        self.told("before.json", "--against", path, "--goal", "start")
        for fault, text in cases:
            with self.subTest(fault=fault, text=text):
                path.write_text(text)
                self.told(fault, "--against", path, "--goal", "start")

    def test_a_filled_vault_whose_mark_does_not_read(self):
        for fault, text in (("does not read as JSON", "{"), ("does not say: turns", '{"place": {}}'), ("does not say: place", '{"turns": 100}')):
            with self.subTest(fault=fault):
                self.mark.write_text(text)
                self.told("filled.json " + fault)

    def test_a_round_with_nothing_to_ask(self):
        self.told("2 questions", "--rounds", "3")
        self.lines("turns", [])
        self.told("0 turns")

    def test_a_failure_nobody_foresaw(self):
        (self.folder / "questions.jsonl.gz").write_bytes(gzip.compress(b"{"))
        self.told("Expecting property name")


if __name__ == "__main__":
    unittest.main()
