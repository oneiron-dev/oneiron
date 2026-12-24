"""The recipe's own check: the tiny setting, the CPU, one thread, no network. From the folder:

    python3 -I -B -m unittest discover -v -s tests -t . -p 'test_recipe.py'

Every run is a program of the folder started as SKILL.md starts it. "The same bytes" is held only between runs of
this one pass, on this machine, with this build of the library: no hash from elsewhere is kept here.
"""

import functools
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

FOLDER = Path(__file__).resolve().parent.parent
PYTHON = [sys.executable, "-I", "-B"]
# The CPU and one thread, whatever the machine holds.
ENV = {**os.environ, "CUDA_VISIBLE_DEVICES": "", "OMP_NUM_THREADS": "1", "MKL_NUM_THREADS": "1"}
TRAINING = ("data/training.pins.json", "data/training", "settings/tiny.json")
HELD_OUT = ("data/held-out.pins.json", "data/held-out")
RESULT = ("out/model.safetensors", "out/vocabulary.json", "out/config.json")
# Starts a program of the folder with a watch on every file it opens and every use of a socket.
WATCH = """
import runpy, sys
seen = open(sys.argv[1], "w", encoding="utf-8", buffering=1)
watched = lambda event, args: event == "open" or event.startswith("socket.")
sys.addaudithook(lambda event, args: watched(event, args) and seen.write(f"{event}\\t{args[0] if args else ''}\\n"))
sys.argv = sys.argv[2:]
runpy.run_path(sys.argv[0], run_name="__main__")
"""
SCRATCH = None


def setUpModule():
    global SCRATCH
    SCRATCH = Path(tempfile.mkdtemp(prefix="recipe-"))
    unittest.addModuleCleanup(shutil.rmtree, SCRATCH)


def program(*words, stdin=None):
    """Run one program of the folder, from the folder, to its end; what it printed."""
    done = subprocess.run([*PYTHON, *map(str, words)], cwd=FOLDER, env=ENV, input=stdin, capture_output=True)
    if done.returncode:
        raise AssertionError(f"{words[0]} ended with {done.returncode}: {done.stderr.decode(errors='replace')}")
    return done.stdout


def train(run):
    """The tiny run in the folder `run`, from its start or on from the checkpoints `run` holds."""
    program("scripts/train.py", *TRAINING, run / "checkpoints", run / "out")
    return run


@functools.cache
def whole_run():
    """The tiny run from its start to its end with no stop, made once: the others are held against it."""
    return train(SCRATCH / "whole")


@functools.cache
def learned():
    """A vocabulary learned from the training part by the tokenizer's own command."""
    program("scripts/tokenizer.py", "learn", *TRAINING[:2], 320, SCRATCH / "vocabulary.json")
    return SCRATCH / "vocabulary.json"


def digests(run):
    """The hash of each file of a run's result and of each checkpoint it kept."""
    files = [run / name for name in RESULT] + sorted((run / "checkpoints").iterdir())
    return {str(file.relative_to(run)): hashlib.sha256(file.read_bytes()).hexdigest() for file in files}


def report(run):
    return json.loads((run / "out/report.json").read_bytes())


def there_and_back(text, *vocabulary):
    """A text through the tokenizer's two commands: its token ids, and the text they give back."""
    ids = program("scripts/tokenizer.py", "encode", *vocabulary, stdin=text)
    return ids.split(), program("scripts/tokenizer.py", "decode", *vocabulary, stdin=ids)


class Recipe(unittest.TestCase):
    def test_two_runs_from_the_same_pins_give_the_same_bytes(self):
        self.assertEqual(digests(train(SCRATCH / "again")), digests(whole_run()))

    def test_held_out_loss_ends_under_the_unigram_baseline(self):
        judged = SCRATCH / "evaluation.json"
        program("scripts/evaluate.py", whole_run() / "out", *HELD_OUT, judged)
        judged = json.loads(judged.read_bytes())
        self.assertEqual({case["file"] for case in judged["cases"]}, {"english.txt", "japanese.txt"})
        self.assertLess(judged["held_out_loss"], judged["unigram_loss"])

    def test_a_stopped_run_goes_on_and_ends_with_the_bytes_of_the_unstopped_run(self):
        run = SCRATCH / "stopped"
        command = [*PYTHON, "scripts/train.py", *TRAINING, run / "checkpoints", run / "out"]
        quiet = {"stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
        with subprocess.Popen(command, cwd=FOLDER, env=ENV, **quiet) as running:
            # Killed outright as soon as its first checkpoint stands, wherever the loop is by then.
            while running.poll() is None and not list((run / "checkpoints").glob("step-*.checkpoint")):
                time.sleep(0.01)
            running.kill()
        self.assertEqual(running.returncode, -signal.SIGKILL, "the run ended before it was stopped")
        self.assertFalse((run / "out").exists())
        train(run)
        self.assertGreater(report(run)["from_step"], 0)
        self.assertEqual(digests(run), digests(whole_run()))

    def test_a_half_written_checkpoint_is_passed_over_for_the_last_whole_one(self):
        run = SCRATCH / "half"
        shutil.copytree(whole_run() / "checkpoints", run / "checkpoints")
        whole, last = sorted((run / "checkpoints").iterdir())
        last.write_bytes(last.read_bytes()[: last.stat().st_size // 2])
        told = report(train(run))
        self.assertEqual(told["passed_over"], [last.name])
        self.assertEqual(told["from_step"], int(whole.stem.removeprefix("step-")))
        self.assertEqual(digests(run), digests(whole_run()))

    def test_japanese_text_passes_each_tokenizer_and_comes_back_unchanged(self):
        text = (FOLDER / "data/held-out/japanese.txt").read_bytes()
        as_bytes, back = there_and_back(text)
        self.assertEqual(back, text)
        as_merges, back = there_and_back(text, learned())
        self.assertEqual(back, text)
        self.assertEqual(len(as_bytes), len(text))
        self.assertLess(len(as_merges), len(as_bytes))

    def test_characters_the_learned_vocabulary_never_saw_come_back_unchanged(self):
        text = "Üïöé Ελληνικά кириллица العربية 한국어 鬱蒼 🍙🚃 \u0000\u00a0\ufeff"
        training = "".join(file.read_text(encoding="utf-8") for file in (FOLDER / "data/training").iterdir())
        self.assertEqual([character for character in text if character != " " and character in training], [])
        self.assertEqual(there_and_back(text.encode(), learned())[1], text.encode())

    def test_the_folder_copied_to_another_place_runs_as_skill_md_says(self):
        copy = SCRATCH / "another place" / "recipe"
        shutil.copytree(FOLDER, copy, ignore=shutil.ignore_patterns("__pycache__", "run"))
        commands = re.search(r"```sh\n(.*?)```", (copy / "SKILL.md").read_text(encoding="utf-8"), re.DOTALL).group(1)
        said = subprocess.run(["sh", "-e", "-c", commands], cwd=copy, env=ENV, capture_output=True)
        self.assertEqual(said.returncode, 0, said.stderr.decode(errors="replace"))
        self.assertEqual(digests(copy / "run"), digests(whole_run()))
        self.assertTrue((copy / "run/evaluation.json").exists())
        self.assertEqual(said.stdout.decode().splitlines()[-1], "ことばと words")

    def test_the_training_program_opens_no_held_out_file_and_no_socket(self):
        log, run = SCRATCH / "opened", SCRATCH / "watched"
        program("-c", WATCH, log, "scripts/train.py", *TRAINING, run / "checkpoints", run / "out")
        events = [line.split("\t", 1) for line in log.read_text(encoding="utf-8").splitlines()]
        opened = {(FOLDER / path).resolve() for event, path in events if event == "open"}
        # The watch sees the program's opens: the training part is among them. The held-out part lies beside it.
        self.assertIn((FOLDER / "data/training/japanese.txt").resolve(), opened)
        held_out = [(FOLDER / path).resolve() for path in HELD_OUT]
        self.assertTrue(all(path.exists() for path in held_out))
        self.assertEqual([path for path in opened if path in held_out or held_out[1] in path.parents], [])
        self.assertEqual([event for event, _ in events if event.startswith("socket.")], [])

    def test_the_report_holds_the_timed_span_steps_and_tokens_a_second(self):
        told = report(whole_run())
        settings, timer = told["settings"], told["timer"]
        tokens = settings["steps"] * settings["batch"] * settings["model"]["context"]
        self.assertEqual(settings["steps"], json.loads((FOLDER / TRAINING[2]).read_bytes())["steps"])
        self.assertGreater(timer["seconds"], 0)
        self.assertEqual((timer["steps"], timer["tokens"]), (settings["steps"], tokens))
        self.assertAlmostEqual(timer["tokens_a_second"], tokens / timer["seconds"])
