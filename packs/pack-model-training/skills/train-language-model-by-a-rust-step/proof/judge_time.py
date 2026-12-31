#!/usr/bin/env python3
"""The judge of part (d) of proof/on_a_card.sh, the time: it reads the run lines and prints the round lines and the
verdict lines. All the arithmetic of part (d) is here, and --self-test holds it to stand-in cases with no card; the
script runs the programs, asks the card's tool whether the card is held alone, and writes down what each run left.
It judges the triples of part (h), the candidates, as well: their rule is under THE CANDIDATES below.

    judge_time.py run-line FILE SEED MAKE TURN RECIPE FOLDER OTHERS_BEFORE OTHERS_AFTER
    judge_time.py oracle LINES FILE
    judge_time.py again LINES FILE SEED
    judge_time.py verdict LINES
    judge_time.py tried-line NAME TURN STACK FOLDER OTHERS_BEFORE OTHERS_AFTER
    judge_time.py candidate LINES NAME
    judge_time.py --self-test

`run-line` prints the line of one run from what it left in FOLDER, a folder of the script's `run_of`: settings.json
(the copy both programs are handed), out/report.json and evaluation.json. FILE is the settings file, `tiny` or
`larger`; MAKE is 1, or 2 for a round made again; TURN is the run's place in its round, 1, 2 or 3, and RECIPE the
recipe of that place: `row-3`, `rust-step`, `row-3`. OTHERS_BEFORE and OTHERS_AFTER are the numbers of other compute
processes the card's tool listed before and after the run, or `unread` when it gave no answer.

LINES is a file of such lines, with one `rules` line before them and the larger file's `oracle` line; each line is a
word and its fields, `name=value`:

    rules goal_loss=<nats> noise_percent=<per cent> least_seconds=<s>
    oracle file=larger steps=<n> rust_loss=<x> oracle_loss=<y> tolerance=<t>
    run file= seed= make= turn= recipe= seconds= loads= steps= steps_asked= tokens= tokens_asked= training_loss=
        held_out_loss= others_before= others_after= device=

A ROUND is one file and one seed: row 3, this recipe, row 3 again, back to back. A run's time is its loop's timer,
`seconds`; this recipe's is that PLUS `loads`, the load times of its modules. The round's ratio is this recipe's time
over the mean of the two row 3 times; its noise is the difference of the two row 3 times over their mean. One make
of a round is
- FAILED, and not made again: of the tiny file, when a run's held-out loss is over `goal_loss`; of the larger file,
  when a run did not take every step (its `steps` and `tokens` beside what its settings ask) or its training loss is
  no finite number, or when its slower side (the larger of this recipe's time and row 3's mean) ran under
  `least_seconds`;
- unknown, when another process was on the card before or after one of its runs, or the tool gave no answer;
- over the noise, when its noise is over `noise_percent`.
An unknown round, or one over the noise, is made again ONCE: `again` exits 3 after its first make. The second make
stands: over the noise again, it is marked noisy and counts as it is; unknown again, no ratio of it stands.

The VERDICT of a file is one line: the median ratio of its rounds, the worst seed's ratio (the largest), the largest
noise, and the gap, how far the median lies from 1: named, ahead or behind, or `no gap shown` when it is smaller than
the largest noise. No bar on the gap. A file with a FAILED round is FAILED; so is the larger file when its oracle
pair (part (b)'s oracle at its sizes, not timed) is over its tolerance, and then no round of it is timed. A file
with a round unknown again is unknown.

THE CANDIDATES (part (h)). A candidate is a remade form of a kernel, and its TRIPLE is three runs of this recipe's
program on one settings file, back to back with the card held alone: its parent (the step as it stands, with the
forms kept before it), the candidate in its kernel's place, its parent again. `tried-line` prints the line of one
such run from what it left in FOLDER (out/report.json and out/model.safetensors): NAME is the
candidate, TURN the run's place in the triple, STACK the remade forms in place in the run, commas between (`none`:
the step's own kernels alone).

    tried name= turn= stack= seconds= steps= steps_asked= training_loss= bytes= others_before= others_after=

A run's time is its loop's timer, `seconds`: every module is loaded before it, on both sides. `bytes` is the
SHA-256 of the weights the run left. `candidate` prints the one verdict line of NAME's triple in LINES. The ratio
is the candidate's time over the mean of its parent's two; the noise is the difference of the parent's two times
over their mean; the gain is how far the ratio lies under 1. The candidate is
- FAILED, when a run did not take every step or its training loss is no finite number, or when the parent's two
  runs, the same program on the same settings, did not leave the same bytes (a run must repeat bit for bit);
- unknown, when another process was on the card before or after one of its runs, or the tool gave no answer;
- kept, when its gain is larger than the noise;
- put back otherwise: a gain under the noise, or none.

Exit codes. run-line and tried-line: 0. oracle: 0 within the tolerance, 1 FAILED. again: 0 the round stands, 3 make
it again. verdict: 0 every verdict names its gap or `no gap shown`, 1 one is FAILED, 4 none is FAILED and one is
unknown. candidate: 0 kept, 3 put back, 1 FAILED, 4 unknown. --self-test: 0 when every stand-in case prints what it
must, 1 when one does not. Every form: 2 for a bad call, or for lines or files that cannot be read.
"""

import hashlib
import json
import math
import statistics
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

FILES = ("tiny", "larger")  # in the order of the verdicts
TRIPLE = ("row-3", "rust-step", "row-3")  # the recipes of a round's turns 1, 2 and 3
RULE_FIELDS = ("goal_loss", "noise_percent", "least_seconds")
ORACLE_FIELDS = ("file", "steps", "rust_loss", "oracle_loss", "tolerance")
RUN_FIELDS = (
    "file", "seed", "make", "turn", "recipe", "seconds", "loads", "steps", "steps_asked", "tokens", "tokens_asked",
    "training_loss", "held_out_loss", "others_before", "others_after", "device",
)
TRIED_FIELDS = (
    "name", "turn", "stack", "seconds", "steps", "steps_asked", "training_loss", "bytes", "others_before",
    "others_after",
)
HELD, FAILED, CANNOT, AGAIN, UNKNOWN = 0, 1, 2, 3, 4
PUT_BACK = AGAIN  # a candidate under the noise: exit 3
USAGE = __doc__.split("\n\n")[1]


class Unread(ValueError):
    """Lines, or a run's files, that cannot be read: exit 2."""


@dataclass(frozen=True)
class Rules:
    goal_loss: float
    noise_percent: float
    least_seconds: float


@dataclass(frozen=True)
class Oracle:
    steps: int
    rust_loss: float
    oracle_loss: float
    tolerance: float
    stated: str  # the tolerance in the script's own words

    @property
    def apart(self):
        return abs(self.rust_loss - self.oracle_loss)

    @property
    def holds(self):
        return self.apart <= self.tolerance  # a loss that is no number is outside every tolerance


@dataclass(frozen=True)
class Run:
    file: str
    seed: int
    make: int
    turn: int
    recipe: str
    seconds: float
    loads: float
    steps: int
    steps_asked: int
    tokens: int
    tokens_asked: int
    training_loss: float
    held_out_loss: float
    others_before: int | None  # None: the card's tool gave no answer
    others_after: int | None
    device: str

    @property
    def time(self):
        """The run's time in a ratio: its loop's timer, with this recipe's module loads in it."""
        return self.seconds + self.loads

    @property
    def name(self):
        return f"{self.recipe} again" if self.turn == 3 else self.recipe


@dataclass(frozen=True)
class Made:
    """One make of a round: its three runs in turn order, and what the judge makes of them."""

    runs: tuple
    ratio: float
    noise: float
    slower: float
    failed: tuple  # why it is FAILED
    shared: tuple  # why it is unknown
    over: bool  # its noise is over the rules' share

    @property
    def file(self):
        return self.runs[0].file

    @property
    def seed(self):
        return self.runs[0].seed

    @property
    def make(self):
        return self.runs[0].make

    @property
    def state(self):
        return "FAILED" if self.failed else "unknown" if self.shared else "over" if self.over else "held"


def fields_of(words, names, where):
    """The `name=value` fields of a line: exactly `names`, each once."""
    fields = {}
    for word in words:
        name, equals, value = word.partition("=")
        if not equals or not value or name in fields:
            raise Unread(f"{where}: {word!r} is not one name=value field")
        fields[name] = value
    if sorted(fields) != sorted(names):
        raise Unread(f"{where}: the fields of this line are {' '.join(names)}")
    return fields


def number(text, where):
    try:
        return float(text)
    except ValueError:
        raise Unread(f"{where}: {text!r} is no number") from None


def count(text, where):
    try:
        return int(text)
    except ValueError:
        raise Unread(f"{where}: {text!r} is no whole number") from None


def others(text, where):
    return None if text == "unread" else count(text, where)


def run_from(given, where):
    """A run from the fields of its line."""
    run = Run(
        file=given["file"], seed=count(given["seed"], where), make=count(given["make"], where),
        turn=count(given["turn"], where), recipe=given["recipe"], seconds=number(given["seconds"], where),
        loads=number(given["loads"], where), steps=count(given["steps"], where),
        steps_asked=count(given["steps_asked"], where), tokens=count(given["tokens"], where),
        tokens_asked=count(given["tokens_asked"], where), training_loss=number(given["training_loss"], where),
        held_out_loss=number(given["held_out_loss"], where), others_before=others(given["others_before"], where),
        others_after=others(given["others_after"], where), device=given["device"],
    )
    if run.file not in FILES or run.make not in (1, 2) or run.turn not in (1, 2, 3):
        raise Unread(f"{where}: a run is of the file tiny or larger, of make 1 or 2, of turn 1, 2 or 3")
    if run.recipe != TRIPLE[run.turn - 1]:
        raise Unread(f"{where}: turn {run.turn} of a round is {TRIPLE[run.turn - 1]}")
    if not (math.isfinite(run.time) and run.seconds > 0 and run.loads >= 0):
        raise Unread(f"{where}: a run's seconds are a number above 0, and its loads 0 or more")
    return run


def read(lines):
    """The rules, the oracle pairs by file and the runs that the lines hold."""
    rules, oracles, runs = None, {}, []
    for at, line in enumerate(lines, 1):
        words, where = line.split(), f"line {at}"
        if not words:
            continue
        kind, words = words[0], words[1:]
        if kind == "rules":
            if rules is not None:
                raise Unread(f"{where}: a second rules line")
            given = fields_of(words, RULE_FIELDS, where)
            rules = Rules(*(number(given[name], where) for name in RULE_FIELDS))
        elif kind == "oracle":
            given = fields_of(words, ORACLE_FIELDS, where)
            if given["file"] != "larger" or "larger" in oracles:
                raise Unread(f"{where}: one oracle pair is made, of the larger file")
            oracles["larger"] = Oracle(
                count(given["steps"], where), number(given["rust_loss"], where),
                number(given["oracle_loss"], where), number(given["tolerance"], where), given["tolerance"],
            )
        elif kind == "run":
            runs.append(run_from(fields_of(words, RUN_FIELDS, where), where))
        else:
            raise Unread(f"{where}: {kind!r} begins no line of the judge")
    if rules is None:
        raise Unread("the lines hold no rules line")
    return rules, oracles, runs


def made_of(rules, runs):
    """What the judge makes of the three runs of one make of a round."""
    first, rust, second = runs
    mean = (first.time + second.time) / 2
    failed, shared = [], []
    for run in runs:
        if run.file == "tiny" and not run.held_out_loss <= rules.goal_loss:
            failed.append(f"{run.name}'s held-out loss {run.held_out_loss:.4f} is over the goal {rules.goal_loss:g}")
        if run.file == "larger" and (run.steps, run.tokens) != (run.steps_asked, run.tokens_asked):
            failed.append(
                f"{run.name} took {run.steps} steps of {run.steps_asked}, {run.tokens} tokens of {run.tokens_asked}"
            )
        if run.file == "larger" and not math.isfinite(run.training_loss):
            failed.append(f"{run.name}'s training loss is {run.training_loss}, no finite number")
        for when, seen in (("before", run.others_before), ("after", run.others_after)):
            if seen is None:
                shared.append(f"no answer from the card's tool {when} {run.name}")
            elif seen:
                shared.append(f"{seen} other process{'es' if seen > 1 else ''} on the card {when} {run.name}")
    slower = max(rust.time, mean)
    if first.file == "larger" and not slower >= rules.least_seconds:
        failed.append(f"its slower side ran {slower:.3f} s, under the {rules.least_seconds:g} s the file states")
    noise = abs(first.time - second.time) / mean
    return Made(tuple(runs), rust.time / mean, noise, slower, tuple(failed), tuple(shared),
                100 * noise > rules.noise_percent)


def rounds_of(rules, runs):
    """The makes of every round by (file, seed), in the order the lines first name them."""
    turns = {}
    for run in runs:
        made = turns.setdefault((run.file, run.seed, run.make), {})
        if run.turn in made:
            raise Unread(f"round {run.file} seed {run.seed} make {run.make} has turn {run.turn} twice")
        made[run.turn] = run
    rounds = {}
    for (file, seed, make), made in turns.items():
        if sorted(made) != [1, 2, 3]:
            raise Unread(f"round {file} seed {seed} make {make} has not its three runs")
        rounds.setdefault((file, seed), []).append(made_of(rules, [made[turn] for turn in (1, 2, 3)]))
    for (file, seed), makes in rounds.items():
        makes.sort(key=lambda made: made.make)
        again = [made.make for made in makes] == [1, 2] and makes[0].state in ("unknown", "over")
        if [made.make for made in makes] != [1] and not again:
            raise Unread(
                f"round {file} seed {seed}: a second make comes only after a first one unknown or over the noise"
            )
    return rounds


def oracle_line(file, oracle):
    return (
        f"oracle {file} whole_step steps {oracle.steps} rust_loss {oracle.rust_loss} oracle_loss {oracle.oracle_loss} "
        f"abs_diff {oracle.apart:.3e} tolerance {oracle.stated} {'ok' if oracle.holds else 'FAILED'}"
    )


def round_line(rules, made, last):
    """The line of one make of a round; `last`: no make of the round comes after it."""
    words = [f"round {made.file} seed {made.seed} make {made.make}:"]
    for run in made.runs:
        parts = "" if run.recipe == "row-3" else f" (timer {run.seconds:.3f} + loads {run.loads:.3f})"
        words.append(f"{run.name} {run.time:.3f} s{parts} {run.tokens / run.time:.0f} tokens_a_second,")
    words.append(f"ratio {made.ratio:.3f} noise {100 * made.noise:.2f} %;")
    losses = " ".join(f"{run.held_out_loss:.4f}" for run in made.runs)
    if made.file == "tiny":
        words.append(f"held-out losses {losses} (goal {rules.goal_loss:g})")
    else:
        steps = " ".join(str(run.steps) for run in made.runs)
        trained = " ".join(f"{run.training_loss:.4f}" for run in made.runs)
        words.append(
            f"steps {steps} of {made.runs[0].steps_asked}, training losses {trained}, held-out losses {losses} "
            f"(printed, not judged); slower side {made.slower:.3f} s ({rules.least_seconds:g} s or more)"
        )
    if made.state == "FAILED":
        tail = "FAILED: " + "; ".join(made.failed)
    elif made.state == "unknown":
        why = "; ".join(made.shared)
        tail = f"unknown ({why}): made again" if not last else f"unknown again ({why}): no ratio of it stands"
    elif made.state == "over":
        bar = f"{rules.noise_percent:g} %"
        tail = f"over {bar} noise: made again" if not last else f"over {bar} noise again: marked noisy"
    else:
        tail = "stands"
    return " ".join(words) + ": " + tail


def verdict_line(rules, file, finals):
    """The verdict of a file from the make that stands of each of its rounds, and its exit code."""
    failed = [made for made in finals if made.state == "FAILED"]
    if failed:
        why = "; ".join(f"the round of seed {made.seed}: {', '.join(made.failed)}" for made in failed)
        return f"verdict {file}: FAILED: {why}", FAILED
    unknown = [str(made.seed) for made in finals if made.state == "unknown"]
    if unknown:
        seeds = ", ".join(unknown)
        return f"verdict {file}: unknown: the card was not held alone in the round of seed {seeds}, made again; " \
               "no gap is named", UNKNOWN
    median = statistics.median(made.ratio for made in finals)
    worst = max(finals, key=lambda made: made.ratio)
    largest = max(made.noise for made in finals)
    gap = abs(median - 1)
    head = (
        f"verdict {file}: median ratio {median:.3f}, worst seed {worst.seed} at {worst.ratio:.3f}, "
        f"largest noise {100 * largest:.2f} %"
    )
    if gap < largest or gap == 0:
        return f"{head}: no gap shown (the gap is {100 * gap:.2f} %, the largest noise {100 * largest:.2f} %)", HELD
    way = "ahead" if median < 1 else "behind"
    return f"{head}: gap: the rust step takes {median:.3f} times row 3's time, {way} by {100 * gap:.1f} %", HELD


def worse(code, other):
    order = (HELD, UNKNOWN, FAILED)
    return max(code, other, key=order.index)


def verdict(lines):
    """The exit code, and the oracle line, the round lines and the verdict line of each file that the lines hold."""
    rules, oracles, runs = read(lines)
    rounds = rounds_of(rules, runs)
    code, out = HELD, []
    for file in FILES:
        makes_of = {seed: makes for (named, seed), makes in rounds.items() if named == file}
        oracle = oracles.get(file)
        if oracle is None and not makes_of:
            continue  # the file was not run
        if file == "larger":
            if oracle is None:
                raise Unread("the larger file's rounds have no oracle pair before them")
            out.append(oracle_line(file, oracle))
            if not oracle.holds:
                if makes_of:
                    raise Unread("a round of the larger file was timed after its oracle pair FAILED")
                out.append(f"verdict {file}: FAILED: its oracle pair is over its tolerance, so no round of it is timed")
                code = worse(code, FAILED)
                continue
        if not makes_of:
            raise Unread(f"the {file} file has its oracle pair and no round")
        finals = []
        for seed, makes in makes_of.items():
            if makes[-1].make == 1 and makes[-1].state in ("unknown", "over"):
                raise Unread(f"round {file} seed {seed} was not made again")
            out.extend(round_line(rules, made, made is makes[-1]) for made in makes)
            finals.append(makes[-1])
        line, judged = verdict_line(rules, file, finals)
        out.append(line)
        code = worse(code, judged)
    if not out:
        raise Unread("the lines hold no run")
    return code, out


def again(lines, file, seed):
    """Whether the round of that file and seed is to be made again, after its make the lines hold last."""
    rules, _, runs = read(lines)
    makes = rounds_of(rules, runs).get((file, seed))
    if not makes:
        raise Unread(f"the lines hold no round of the {file} file with seed {seed}")
    return makes[-1].make == 1 and makes[-1].state in ("unknown", "over")


def oracle_holds(lines, file):
    """Whether the oracle pair of that file is within its tolerance."""
    _, oracles, _ = read(lines)
    if file not in oracles:
        raise Unread(f"the lines hold no oracle pair of the {file} file")
    return oracles[file].holds


def read_json(path):
    try:
        return json.loads(path.read_bytes())
    except (OSError, ValueError) as error:
        raise Unread(f"{path}: {error}") from None


def run_line(file, seed, make, turn, recipe, folder, before, after):
    """The line of one run, from what it left in its folder."""
    folder = Path(folder)
    settings = read_json(folder / "settings.json")
    report = read_json(folder / "out" / "report.json")
    evaluation = read_json(folder / "evaluation.json")
    try:
        timer, steps = report["timer"], settings["steps"]
        loads = sum(module["load_seconds"] for module in report["modules"]) if recipe == "rust-step" else 0
        loss = report["training_loss"]  # this recipe writes a loss that is no number as null
        given = {
            "file": file, "seed": seed, "make": make, "turn": turn, "recipe": recipe,
            "seconds": float(timer["seconds"]), "loads": float(loads), "steps": timer["steps"],
            "steps_asked": steps, "tokens": timer["tokens"],
            "tokens_asked": steps * settings["batch"] * settings["model"]["context"],
            "training_loss": math.nan if loss is None else float(loss),
            "held_out_loss": float(evaluation["held_out_loss"]), "others_before": before, "others_after": after,
            "device": "_".join(str(report["device"]).split()),
        }
    except (KeyError, TypeError, ValueError) as error:
        raise Unread(f"{folder}: the run's files do not hold what its line takes ({error!r})") from None
    line = "run " + " ".join(f"{name}={given[name]}" for name in RUN_FIELDS)
    run_from(fields_of(line.split()[1:], RUN_FIELDS, str(folder)), str(folder))  # the line reads back as a run
    return line


# ---------------------------------------------------------------------------------------------------------------
# THE CANDIDATES: the triple of one remade form (its parent, the candidate, its parent again).

TURNS = ("parent", "candidate", "parent again")


@dataclass(frozen=True)
class Tried:
    """One run of a candidate's triple."""

    name: str
    turn: int
    stack: str
    seconds: float
    steps: int
    steps_asked: int
    training_loss: float
    bytes: str
    others_before: int | None
    others_after: int | None


def tried_from(given, where):
    """A run of a triple from the fields of its line."""
    tried = Tried(
        name=given["name"], turn=count(given["turn"], where), stack=given["stack"],
        seconds=number(given["seconds"], where), steps=count(given["steps"], where),
        steps_asked=count(given["steps_asked"], where), training_loss=number(given["training_loss"], where),
        bytes=given["bytes"], others_before=others(given["others_before"], where),
        others_after=others(given["others_after"], where),
    )
    if tried.turn not in (1, 2, 3) or not (math.isfinite(tried.seconds) and tried.seconds > 0):
        raise Unread(f"{where}: a run of a triple is of turn 1, 2 or 3, and its seconds are a number above 0")
    return tried


def tried_line(name, turn, stack, folder, before, after):
    """The line of one run of a triple, from what it left in its folder."""
    folder = Path(folder)
    report = read_json(folder / "out" / "report.json")
    try:
        weights = hashlib.sha256((folder / "out" / "model.safetensors").read_bytes()).hexdigest()
    except OSError as error:
        raise Unread(f"{folder}: {error}") from None
    try:
        loss = report["training_loss"]  # this recipe writes a loss that is no number as null
        given = {
            "name": name, "turn": turn, "stack": stack, "seconds": float(report["timer"]["seconds"]),
            "steps": report["timer"]["steps"], "steps_asked": report["settings"]["steps"],
            "training_loss": math.nan if loss is None else float(loss), "bytes": weights,
            "others_before": before, "others_after": after,
        }
    except (KeyError, TypeError, ValueError) as error:
        raise Unread(f"{folder}: the run's files do not hold what its line takes ({error!r})") from None
    line = "tried " + " ".join(f"{field}={given[field]}" for field in TRIED_FIELDS)
    tried_from(fields_of(line.split()[1:], TRIED_FIELDS, str(folder)), str(folder))  # the line reads back
    return line


def candidate(lines, name):
    """The exit code and the verdict line of the triple of the candidate `name` in the lines."""
    turns = {}
    for at, line in enumerate(lines, 1):
        words, where = line.split(), f"line {at}"
        if not words or words[0] != "tried":
            continue
        tried = tried_from(fields_of(words[1:], TRIED_FIELDS, where), where)
        if tried.name != name:
            continue
        if tried.turn in turns:
            raise Unread(f"the triple of {name} has turn {tried.turn} twice")
        turns[tried.turn] = tried
    if sorted(turns) != [1, 2, 3]:
        raise Unread(f"the lines do not hold the three runs of the triple of {name}")
    first, tried, second = (turns[turn] for turn in (1, 2, 3))
    if first.stack != second.stack or tried.stack == first.stack:
        raise Unread(f"the triple of {name} is its parent, the candidate in place, its parent again")
    failed, shared = [], []
    for run, turn in zip((first, tried, second), TURNS):
        if run.steps != run.steps_asked:
            failed.append(f"the {turn} took {run.steps} steps of {run.steps_asked}")
        if not math.isfinite(run.training_loss):
            failed.append(f"the {turn}'s training loss is {run.training_loss}, no finite number")
        for when, seen in (("before", run.others_before), ("after", run.others_after)):
            if seen is None:
                shared.append(f"no answer from the card's tool {when} the {turn}")
            elif seen:
                shared.append(f"{seen} other process{'es' if seen > 1 else ''} on the card {when} the {turn}")
    if first.bytes != second.bytes:
        failed.append("the parent's two runs did not leave the same bytes: a run does not repeat bit for bit")
    if failed:
        return FAILED, f"candidate {name}: FAILED: " + "; ".join(failed)
    if shared:
        return UNKNOWN, f"candidate {name}: unknown ({'; '.join(shared)}): no verdict of it stands"
    mean = (first.seconds + second.seconds) / 2
    ratio, noise = tried.seconds / mean, abs(first.seconds - second.seconds) / mean
    gain = 1 - ratio
    head = (
        f"candidate {name}: parent {first.seconds:.3f} s, candidate {tried.seconds:.3f} s, parent again "
        f"{second.seconds:.3f} s, {tried.steps} steps each, ratio {ratio:.3f} noise {100 * noise:.2f} %"
    )
    if gain > noise:
        return HELD, f"{head}: kept: a gain of {100 * gain:.2f} %, larger than the noise"
    if gain > 0:
        return PUT_BACK, f"{head}: put back: its gain of {100 * gain:.2f} % is under the noise"
    return PUT_BACK, f"{head}: put back: no gain (it takes {100 * -gain:.2f} % more)"


# ---------------------------------------------------------------------------------------------------------------
# THE SELF-TEST: stand-in runs, no card. Each case says what it must print; the self-test exits 0 only when each does.

RULES = "rules goal_loss=2.6 noise_percent=2 least_seconds=30"
ORACLE_HELD = "oracle file=larger steps=30 rust_loss=4.1234 oracle_loss=4.122 tolerance=5e-3"
HELD_OUT = (2.40, 2.45, 2.41)


def stand_in(file, seed, make, times, loads=0.4, held_out=HELD_OUT, steps=None, others_seen=((0, 0),) * 3):
    """The three run lines of one make of a round: row 3 takes times[0] s, this recipe's timer times[1] s and its
    module loads `loads` s more, row 3 again times[2] s."""
    asked = 200 if file == "tiny" else 100000
    lines = []
    for turn, recipe in enumerate(TRIPLE, 1):
        took = asked if steps is None else steps[turn - 1]
        given = {
            "file": file, "seed": seed, "make": make, "turn": turn, "recipe": recipe, "seconds": times[turn - 1],
            "loads": loads if recipe == "rust-step" else 0.0, "steps": took, "steps_asked": asked,
            "tokens": took * 1024, "tokens_asked": asked * 1024, "training_loss": 1.25,
            "held_out_loss": held_out[turn - 1], "others_before": others_seen[turn - 1][0],
            "others_after": others_seen[turn - 1][1], "device": "stand-in",
        }
        lines.append("run " + " ".join(f"{name}={given[name]}" for name in RUN_FIELDS))
    return lines


def tiny_rest(*seeds):
    """Rounds of the tiny file that stand, at a ratio of 0.6, for the seeds named."""
    return [line for seed in seeds for line in stand_in("tiny", seed, 1, (1.5, 0.5, 1.5))]


def larger_rest(*seeds):
    """Rounds of the larger file that stand, at a ratio of 0.75, for the seeds named."""
    return [line for seed in seeds for line in stand_in("larger", seed, 1, (60.0, 44.6, 60.0), held_out=(6.5,) * 3)]


class Case:
    """What one stand-in case printed, and what it lacked."""

    def __init__(self):
        self.shown, self.lacks = [], []

    def need(self, holds, what):
        if not holds:
            self.lacks.append(what)

    def judged(self, lines, code):
        """The verdict's lines of `lines`, which must end with exit `code`."""
        got, out = verdict(lines)
        self.shown.extend(out)
        self.need(got == code, f"the verdict exits {got}, not {code}")
        return "\n".join(out)

    def again(self, lines, file, seed, wanted):
        self.need(again(lines, file, seed) == wanted, f"the round of seed {seed} is {'' if wanted else 'not '}"
                  "to be made again, and the judge says otherwise")


def a_clean_set(case):
    lines = [RULES, *stand_in("tiny", 58, 1, (1.49, 0.5, 1.51)), *stand_in("tiny", 59, 1, (1.5, 0.575, 1.5)),
             *stand_in("tiny", 60, 1, (1.495, 0.425, 1.505))]
    for seed in (58, 59, 60):
        case.again(lines, "tiny", seed, False)
    out = case.judged(lines, HELD)
    # The ratios are 0.6, 0.65 and 0.55 only when this recipe's loads of 0.4 s count in its time.
    case.need("verdict tiny: median ratio 0.600, worst seed 59 at 0.650, largest noise 1.33 %" in out,
              "the median ratio, the worst seed's ratio or the largest noise")
    case.need("gap: the rust step takes 0.600 times row 3's time, ahead by 40.0 %" in out, "the gap, named")


def a_gap_under_the_noise(case):
    lines = [RULES, *stand_in("tiny", 58, 1, (2.0, 1.6, 2.03)), *stand_in("tiny", 59, 1, (2.01, 1.6, 2.01)),
             *stand_in("tiny", 60, 1, (2.0, 1.62, 2.02))]
    out = case.judged(lines, HELD)
    case.need("verdict tiny: median ratio 0.995, worst seed 60 at 1.005, largest noise 1.49 %: no gap shown" in out,
              "no gap shown, for a gap of 0.50 % under a noise of 1.49 %")
    case.need("gap: the rust step" not in out, "no gap named")


def a_round_over_the_noise_twice(case):
    first = [RULES, *stand_in("tiny", 58, 1, (1.0, 0.2, 1.05))]
    case.again(first, "tiny", 58, True)
    lines = [*first, *stand_in("tiny", 58, 2, (1.0, 0.2, 1.04)), *tiny_rest(59, 60)]
    case.again(lines, "tiny", 58, False)
    out = case.judged(lines, HELD)
    case.need("round tiny seed 58 make 1:" in out and "noise 4.88 %; " in out and "over 2 % noise: made again" in out,
              "the first make, over 2 % noise and made again")
    case.need("noise 3.92 %; " in out and "over 2 % noise again: marked noisy" in out,
              "the second make, over 2 % again and marked noisy")
    case.need("largest noise 3.92 %" in out, "the noisy round, counted as it is")


def an_unknown_round_made_again(case):
    first = [RULES, *tiny_rest(58), *stand_in("tiny", 59, 1, (1.5, 0.5, 1.5), others_seen=((0, 0), (1, 0), (0, 0)))]
    case.again(first, "tiny", 59, True)
    lines = [*first, *stand_in("tiny", 59, 2, (1.5, 0.5, 1.5)), *tiny_rest(60)]
    case.again(lines, "tiny", 59, False)
    out = case.judged(lines, HELD)
    case.need("unknown (1 other process on the card before rust-step): made again" in out,
              "the first make, unknown and made again")
    case.need("round tiny seed 59 make 2:" in out and "verdict tiny: median ratio 0.600" in out,
              "the second make, which stands")


def a_tiny_run_over_the_goal(case):
    lines = [RULES, *tiny_rest(58, 59), *stand_in("tiny", 60, 1, (1.5, 0.5, 1.5), held_out=(2.40, 2.71, 2.41))]
    case.again(lines, "tiny", 60, False)
    out = case.judged(lines, FAILED)
    case.need("verdict tiny: FAILED: the round of seed 60: rust-step's held-out loss 2.7100 is over the goal 2.6"
              in out, "the round FAILED by its run over the goal, not made again")


def an_oracle_pair_over_its_tolerance(case):
    lines = [RULES, *tiny_rest(58, 59, 60), "oracle file=larger steps=30 rust_loss=4.2 oracle_loss=4.1 tolerance=5e-3"]
    case.need(not oracle_holds(lines, "larger"), "the oracle pair, over its tolerance")
    out = case.judged(lines, FAILED)
    case.need("oracle larger whole_step steps 30 rust_loss 4.2 oracle_loss 4.1 abs_diff 1.000e-01 tolerance 5e-3 "
              "FAILED" in out, "the oracle line, FAILED")
    case.need("verdict larger: FAILED: its oracle pair is over its tolerance, so no round of it is timed" in out,
              "the larger file FAILED, with no timed round")
    case.need("round larger" not in out and "verdict tiny: median ratio 0.600" in out, "the tiny file's verdict alone")


def a_larger_run_short_of_its_steps(case):
    lines = [RULES, ORACLE_HELD, *stand_in("larger", 58, 1, (60.0, 44.6, 60.0), steps=(100000, 99000, 100000)),
             *larger_rest(59, 60)]
    case.again(lines, "larger", 58, False)
    out = case.judged(lines, FAILED)
    case.need("verdict larger: FAILED: the round of seed 58: rust-step took 99000 steps of 100000, 101376000 tokens "
              "of 102400000" in out, "the round FAILED by a run that did not take every step")


def a_larger_round_under_its_seconds(case):
    lines = [RULES, ORACLE_HELD, *[line for seed in (58, 59, 60) for line in
                                    stand_in("larger", seed, 1, (20.0, 15.0, 20.2), held_out=(6.5,) * 3)]]
    out = case.judged(lines, FAILED)
    case.need("its slower side ran 20.100 s, under the 30 s the file states" in out,
              "the rounds FAILED by a slower side under 30 s")


def a_larger_clean_set(case):
    lines = [RULES, ORACLE_HELD, *larger_rest(58), *stand_in("larger", 59, 1, (61.0, 48.4, 61.0), held_out=(6.5,) * 3),
             *stand_in("larger", 60, 1, (59.0, 40.9, 59.0), held_out=(6.5,) * 3)]
    out = case.judged(lines, HELD)
    case.need("abs_diff 1.400e-03 tolerance 5e-3 ok" in out, "the oracle line, ok")
    case.need("held-out losses 6.5000 6.5000 6.5000 (printed, not judged)" in out, "the held-out losses, not judged")
    case.need("verdict larger: median ratio 0.750, worst seed 59 at 0.800, largest noise 0.00 %: gap: the rust step "
              "takes 0.750 times row 3's time, ahead by 25.0 %" in out, "the gap of the larger file, named")


def a_round_unknown_again(case):
    lines = [RULES, *stand_in("tiny", 58, 1, (1.5, 0.5, 1.5), others_seen=((0, 0), (0, 0), ("unread", 0))),
             *stand_in("tiny", 58, 2, (1.5, 0.5, 1.5), others_seen=((0, 2), (0, 0), (0, 0))), *tiny_rest(59, 60)]
    out = case.judged(lines, UNKNOWN)
    case.need("unknown (no answer from the card's tool before row-3 again): made again" in out,
              "the first make, unknown and made again")
    case.need("unknown again (2 other processes on the card after row-3): no ratio of it stands" in out,
              "the second make, unknown again")
    case.need("verdict tiny: unknown: the card was not held alone in the round of seed 58" in out,
              "the file unknown, with no gap named")


def a_run_line_from_a_runs_files(case):
    with tempfile.TemporaryDirectory() as top:
        folder = Path(top)
        (folder / "out").mkdir()
        settings = {"seed": 59, "steps": 200, "batch": 16, "model": {"context": 64}}
        (folder / "settings.json").write_text(json.dumps(settings))
        modules = [{"kernel": "add", "load_seconds": 0.25}, {"kernel": "multiply", "load_seconds": 0.125}]
        timer = {"seconds": 1.5, "steps": 200, "tokens": 204800, "tokens_a_second": 136533.3}
        report = {"device": "a card sm_89", "training_loss": None, "modules": modules, "timer": timer}
        (folder / "out" / "report.json").write_text(json.dumps(report))
        (folder / "evaluation.json").write_text(json.dumps({"held_out_loss": 2.41}))
        rust = run_line("tiny", "59", "1", "2", "rust-step", str(folder), "0", "unread")
        row3 = run_line("tiny", "59", "1", "1", "row-3", str(folder), "0", "0")
    case.shown.extend((rust, row3))
    case.need("seconds=1.5 loads=0.375 " in rust, "this recipe's module loads, summed from its report")
    case.need("steps=200 steps_asked=200 tokens=204800 tokens_asked=204800 " in rust, "the steps and tokens asked")
    case.need("training_loss=nan " in rust and "others_after=unread " in rust and "device=a_card_sm_89" in rust,
              "a loss that is no number, a tool with no answer, the device")
    case.need(" loads=0.0 " in row3, "no loads of row 3's beside its timer")


def triple(name, times, stacks=("none", None, "none"), steps=(6000,) * 3, weights=("aa", "bb", "aa"),
           others_seen=((0, 0),) * 3):
    """The three lines of a candidate's triple: its parent takes times[0] s, the candidate times[1] s, its parent
    again times[2] s."""
    lines = []
    for turn in (1, 2, 3):
        given = {
            "name": name, "turn": turn, "stack": stacks[turn - 1] or name, "seconds": times[turn - 1],
            "steps": steps[turn - 1], "steps_asked": 6000, "training_loss": 1.25, "bytes": weights[turn - 1],
            "others_before": others_seen[turn - 1][0], "others_after": others_seen[turn - 1][1],
        }
        lines.append("tried " + " ".join(f"{field}={given[field]}" for field in TRIED_FIELDS))
    return lines


def tried_out(case, lines, name, code):
    """The verdict line of the candidate `name`, which must end with exit `code`."""
    got, line = candidate(lines, name)
    case.shown.append(line)
    case.need(got == code, f"the candidate's verdict exits {got}, not {code}")
    return line


def a_candidate_with_a_gain_larger_than_the_noise(case):
    stacks = ("one_form", "one_form,other_form", "one_form")
    lines = [*triple("one_form", (18.0, 15.0, 18.2)), *triple("other_form", (15.0, 14.9, 15.0), stacks)]
    out = tried_out(case, lines, "one_form", HELD)
    case.need("parent 18.000 s, candidate 15.000 s, parent again 18.200 s, 6000 steps each, ratio 0.829 noise "
              "1.10 %: kept: a gain of 17.13 %, larger than the noise" in out, "the candidate kept, with its triple")
    out = tried_out(case, lines, "other_form", HELD)
    case.need("ratio 0.993 noise 0.00 %: kept: a gain of 0.67 %" in out, "the next candidate, by its own triple")


def a_candidate_under_the_noise(case):
    out = tried_out(case, triple("one_form", (18.0, 17.9, 18.4)), "one_form", PUT_BACK)
    case.need("ratio 0.984 noise 2.20 %: put back: its gain of 1.65 % is under the noise" in out,
              "the candidate put back, its gain under the noise")
    out = tried_out(case, triple("one_form", (18.0, 19.0, 18.0)), "one_form", PUT_BACK)
    case.need("put back: no gain (it takes 5.56 % more)" in out, "the slower candidate put back")


def a_candidate_whose_parent_does_not_repeat(case):
    out = tried_out(case, triple("one_form", (18.0, 15.0, 18.0), weights=("aa", "bb", "cc")), "one_form", FAILED)
    case.need("FAILED: the parent's two runs did not leave the same bytes" in out, "the triple FAILED by its bytes")
    out = tried_out(case, triple("one_form", (18.0, 15.0, 18.0), steps=(6000, 5999, 6000)), "one_form", FAILED)
    case.need("FAILED: the candidate took 5999 steps of 6000" in out, "the triple FAILED by a run short of its steps")


def a_candidate_on_a_shared_card(case):
    seen = ((0, 0), (0, 1), ("unread", 0))
    out = tried_out(case, triple("one_form", (18.0, 15.0, 18.0), others_seen=seen), "one_form", UNKNOWN)
    case.need("unknown (1 other process on the card after the candidate; no answer from the card's tool before the "
              "parent again): no verdict of it stands" in out, "the triple unknown, the card not held alone")


def a_tried_line_from_a_runs_files(case):
    with tempfile.TemporaryDirectory() as top:
        folder = Path(top)
        (folder / "out").mkdir()
        timer = {"seconds": 15.5, "steps": 6000, "tokens": 6144000}
        report = {"training_loss": 1.5, "timer": timer, "settings": {"steps": 6000}}
        (folder / "out" / "report.json").write_text(json.dumps(report))
        (folder / "out" / "model.safetensors").write_bytes(b"weights")
        line = tried_line("one_form", "2", "one_form", str(folder), "0", "0")
    case.shown.append(line)
    case.need("tried name=one_form turn=2 stack=one_form seconds=15.5 steps=6000 steps_asked=6000 "
              "training_loss=1.5 bytes=" + hashlib.sha256(b"weights").hexdigest() + " others_before=0" in line,
              "the timer, the steps taken beside the steps the run was asked, and the hash of the weights")


CASES = (
    ("a clean set: the gap named, with the median and the worst seed", a_clean_set),
    ("a gap under the largest noise: no gap shown", a_gap_under_the_noise),
    ("a round over 2 % twice: marked noisy", a_round_over_the_noise_twice),
    ("an unknown round made again", an_unknown_round_made_again),
    ("a tiny-file run over the goal: the round FAILED, not made again", a_tiny_run_over_the_goal),
    ("a larger-file oracle pair over its tolerance: the file FAILED with no timed round",
     an_oracle_pair_over_its_tolerance),
    ("a larger-file run short of its steps: the round FAILED", a_larger_run_short_of_its_steps),
    ("a larger-file round whose slower side ran under 30 s: FAILED", a_larger_round_under_its_seconds),
    ("a larger-file clean set: its held-out losses printed, not judged", a_larger_clean_set),
    ("a round unknown again: the file unknown", a_round_unknown_again),
    ("a run line from a run's files", a_run_line_from_a_runs_files),
    ("a candidate with a gain larger than the noise: kept", a_candidate_with_a_gain_larger_than_the_noise),
    ("a candidate under the noise, or slower: put back", a_candidate_under_the_noise),
    ("a candidate whose parent does not repeat bit for bit, or with a run short of its steps: FAILED",
     a_candidate_whose_parent_does_not_repeat),
    ("a candidate on a card that was not held alone: unknown", a_candidate_on_a_shared_card),
    ("a tried line from a run's files", a_tried_line_from_a_runs_files),
)


def self_test():
    lacking = 0
    for name, check in CASES:
        case = Case()
        try:
            check(case)
        except Unread as error:
            case.lacks.append(f"the judge could not read the case: {error}")
        lacking += bool(case.lacks)
        print(f"self-test {name}: " + ("ok" if not case.lacks else "WRONG: it lacks " + "; ".join(case.lacks)))
        for line in case.shown:
            print(f"    {line}")
    if lacking:
        print(f"judge_time: self-test: {lacking} of {len(CASES)} stand-in cases do not print what they must")
        return FAILED
    print(f"judge_time: self-test: each of the {len(CASES)} stand-in cases, with no card, prints what it must")
    return HELD


def lines_of(path):
    try:
        return Path(path).read_text().splitlines()
    except OSError as error:
        raise Unread(f"{path}: {error}") from None


def main(argv):
    try:
        if argv == ["--self-test"]:
            return self_test()
        form, args = (argv[0], argv[1:]) if argv else ("", [])
        if form == "run-line" and len(args) == 8:
            print(run_line(*args))
            return HELD
        if form == "oracle" and len(args) == 2:
            return HELD if oracle_holds(lines_of(args[0]), args[1]) else FAILED
        if form == "again" and len(args) == 3:
            return AGAIN if again(lines_of(args[0]), args[1], count(args[2], "SEED")) else HELD
        if form == "verdict" and len(args) == 1:
            code, out = verdict(lines_of(args[0]))
            print("\n".join(out))
            return code
        if form == "tried-line" and len(args) == 6:
            print(tried_line(*args))
            return HELD
        if form == "candidate" and len(args) == 2:
            code, line = candidate(lines_of(args[0]), args[1])
            print(line)
            return code
    except Unread as error:
        print(f"judge_time.py: {error}", file=sys.stderr)
        return CANNOT
    print(USAGE, file=sys.stderr)
    return CANNOT


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
