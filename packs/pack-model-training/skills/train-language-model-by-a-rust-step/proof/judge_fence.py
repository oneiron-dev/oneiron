#!/usr/bin/env python3
"""The judge of part (f) of proof/on_a_card.sh, the fence's cost: it reads the run lines and prints the one outcome
line, `(f) fence: ...`. All the arithmetic of part (f) is here, in the standard library alone, and --self-test holds
it to made numbers with no card; the script runs the program bare and inside the fence, asks the card's tool whether
the card is held alone, and writes down what each run left.

    judge_fence.py run-line SIDE TURN FOLDER EXIT OTHERS_BEFORE OTHERS_AFTER
    judge_fence.py verdict LINES
    judge_fence.py --self-test

`run-line` prints the line of one run from what it left in FOLDER (out/report.json). SIDE is `warm` (the one start
inside the fence before the turns, which warms the order's kernel cache and is not timed), `bare` or `inside`; TURN
is 0 for the warm start and 1, 2, ... for the turns; EXIT is the run's exit status. OTHERS_BEFORE and OTHERS_AFTER
are the numbers of other compute processes the card's tool listed before and after the run, or `unread` when it gave
no answer. A run that failed, or whose report does not hold its time, is a line all the same: `seconds=unread`.

LINES is a file of such lines with one `rules` line before them; each line is a word and its fields, `name=value`:

    rules bar_percent=<per cent> turns=<n> least_seconds=<s>
    run side= turn= exit= seconds= loads= others_before= others_after=

`seconds` is the run's timed span, its loop's own timer (report.json, `timer.seconds`). `loads` is what its modules
took to load (report.json's `modules`, each `load_seconds`, summed): before the span and NOT in it, so a compile of
the kernels is told apart from the fence. The lines hold the warm start, then the turns in their order, each a run
bare and then a run inside.

THE OUTCOME, one line. The cost is the median of the inside spans over the median of the bare spans, less 1; the
noise is the bare runs' own spread, their largest span less their smallest, over their median. Against the bar:
- MET, when the cost and the noise are both within the bar (at it or under);
- OVER THE BAR, when the cost is over the bar and the noise within it;
- NOT TOLD APART, when the noise is over the bar: nothing is claimed either way, and the line gives the numbers.
The arithmetic is exact, on the numbers as written: a cost at the bar is at it, not a rounding over it.
The outcome is `not measured: <why>`, and nothing is claimed, when a run failed or its time cannot be read, when the
card's tool listed another process or gave no answer before or after any run, when fewer turns ran than `turns`, or
when a span was under `least_seconds`.

Exit codes. run-line: 0. verdict: 0 MET, 1 OVER THE BAR, 3 NOT TOLD APART, 4 not measured. --self-test: 0 when each
made case prints what it must, its last line then `fence judge self-test: ok`; 1 when one does not. Every form: 2
for a bad call, or for lines that cannot be read.
"""

import json
import math
import statistics
import sys
import tempfile
from dataclasses import dataclass
from fractions import Fraction
from pathlib import Path

SIDES = ("warm", "bare", "inside")
RULE_FIELDS = ("bar_percent", "turns", "least_seconds")
RUN_FIELDS = ("side", "turn", "exit", "seconds", "loads", "others_before", "others_after")
MET, OVER_THE_BAR, CANNOT, NOT_TOLD_APART, NOT_MEASURED = 0, 1, 2, 3, 4
USAGE = __doc__.split("\n\n")[1]


class Unread(ValueError):
    """Lines that cannot be read, or a bad call: exit 2."""


@dataclass(frozen=True)
class Rules:
    bar_percent: Fraction
    turns: int
    least_seconds: Fraction


@dataclass(frozen=True)
class Run:
    side: str
    turn: int
    exit: int
    seconds: Fraction | None  # None: its time cannot be read
    loads: Fraction | None
    others_before: int | None  # None: the card's tool gave no answer
    others_after: int | None

    @property
    def name(self):
        return "the warm start" if self.side == "warm" else f"turn {self.turn} {self.side}"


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
    """A number exactly as written: no NaN, no infinity."""
    try:
        return Fraction(text)
    except (ValueError, ZeroDivisionError):
        raise Unread(f"{where}: {text!r} is no number") from None


def count(text, where):
    try:
        return int(text)
    except ValueError:
        raise Unread(f"{where}: {text!r} is no whole number") from None


def unread_or(read_it, text, where):
    return None if text == "unread" else read_it(text, where)


def run_from(given, where):
    """A run from the fields of its line."""
    run = Run(
        side=given["side"], turn=count(given["turn"], where), exit=count(given["exit"], where),
        seconds=unread_or(number, given["seconds"], where), loads=unread_or(number, given["loads"], where),
        others_before=unread_or(count, given["others_before"], where),
        others_after=unread_or(count, given["others_after"], where),
    )
    if run.side not in SIDES or run.turn < 0 or (run.turn == 0) != (run.side == "warm"):
        raise Unread(f"{where}: a run is the warm start, turn 0, or a turn from 1, bare or inside")
    if (run.seconds is not None and run.seconds <= 0) or (run.loads is not None and run.loads < 0):
        raise Unread(f"{where}: a run's seconds are a number above 0, and its loads 0 or more")
    if any(seen is not None and seen < 0 for seen in (run.others_before, run.others_after)):
        raise Unread(f"{where}: the card's tool lists 0 other processes or more")
    return run


def read(lines):
    """The rules and the runs that the lines hold, the runs in their order."""
    rules, runs = None, []
    for at, line in enumerate(lines, 1):
        words, where = line.split(), f"line {at}"
        if not words:
            continue
        kind, words = words[0], words[1:]
        if kind == "rules" and rules is None and not runs:
            given = fields_of(words, RULE_FIELDS, where)
            rules = Rules(number(given["bar_percent"], where), count(given["turns"], where),
                          number(given["least_seconds"], where))
            if rules.bar_percent <= 0 or rules.turns < 1 or rules.least_seconds < 0:
                raise Unread(f"{where}: the bar is above 0, the turns 1 or more and the least seconds 0 or more")
        elif kind == "run" and rules is not None:
            runs.append(run_from(fields_of(words, RUN_FIELDS, where), where))
        else:
            raise Unread(f"{where}: the lines are one rules line, then run lines")
    if rules is None:
        raise Unread("the lines hold no rules line")
    return rules, runs


def percent(share):
    """A share in per cent, to two places (never `-0.00`)."""
    text = f"{100 * float(share):.2f}"
    return "0.00" if text == "-0.00" else text


def outcome(bare, inside, bar_percent):
    """The judged outcome of the timed spans, bare and inside, at a bar in per cent: its exit code and its line."""
    middle, fenced = statistics.median(bare), statistics.median(inside)
    cost, noise, bar = fenced / middle - 1, (max(bare) - min(bare)) / middle, Fraction(bar_percent) / 100
    cost_is = f"cost {percent(cost)} % (median inside {float(fenced):.4f} s over median bare {float(middle):.4f} s)"
    noise_is = (f"noise {percent(noise)} % (the bare runs' own spread, {float(min(bare)):.4f} to "
                f"{float(max(bare)):.4f} s, over their median)")
    stated = f"the bar of {float(bar_percent):g} % stated before the run"
    if noise > bar:
        return NOT_TOLD_APART, (f"(f) fence: NOT TOLD APART: the {noise_is} is over {stated}, so the {cost_is} is "
                                "not told apart from it: nothing is claimed either way")
    if cost <= bar:
        return MET, f"(f) fence: MET: the {cost_is} and the {noise_is} are both within {stated}"
    return OVER_THE_BAR, f"(f) fence: OVER THE BAR: the {cost_is} is over {stated}, and the {noise_is} is within it"


def not_measured(why):
    return NOT_MEASURED, f"(f) fence: not measured: {why}. Nothing is claimed of the fence."


def milliseconds(loads):
    return f"{1000 * float(statistics.median(loads)):.1f} ms"


def verdict(lines):
    """The exit code and the one outcome line of the lines."""
    rules, runs = read(lines)
    if not runs or runs[0].side != "warm":
        raise Unread("the lines hold no warm start before the turns")
    for run in runs:
        if run.exit != 0:
            return not_measured(f"{run.name} failed (exit {run.exit})")
        if run.seconds is None or run.loads is None:
            return not_measured(f"the time of {run.name} cannot be read from its report")
    for run in runs:
        for when, seen in (("before", run.others_before), ("after", run.others_after)):
            if seen is None:
                return not_measured(f"the card's tool gave no answer {when} {run.name}: the card was not shown held "
                                    "alone")
            if seen:
                return not_measured(f"the card was not held alone: {seen} other process{'es' if seen > 1 else ''} "
                                    f"on it {when} {run.name}")
    turns = runs[1:]
    order = [(run.side, run.turn) for run in turns]
    if order != [(side, turn) for turn in range(1, len(turns) // 2 + 1) for side in ("bare", "inside")]:
        raise Unread("after the warm start the runs are not a run bare and a run inside, turn by turn from turn 1")
    bare, inside = turns[0::2], turns[1::2]
    if len(bare) < rules.turns:
        return not_measured(f"{len(bare)} turns ran, fewer than the {rules.turns} stated")
    short = next((run for run in turns if run.seconds < rules.least_seconds), None)
    if short is not None:
        return not_measured(f"{short.name} timed {float(short.seconds):.3f} s, under the "
                            f"{float(rules.least_seconds):g} s a span must last to show the bar")
    code, line = outcome([run.seconds for run in bare], [run.seconds for run in inside], rules.bar_percent)
    return code, (f"{line}; {len(bare)} turns, bare and inside alternating, the card held alone; module loads, apart "
                  f"from the timed span: the warm start {milliseconds([runs[0].loads])}, median bare "
                  f"{milliseconds([run.loads for run in bare])}, median inside "
                  f"{milliseconds([run.loads for run in inside])}")


def run_line(side, turn, folder, status, before, after):
    """The line of one run from what it left in its folder, its timed span and its module loads apart, and why its
    time cannot be read (None when it can)."""
    seconds = loads = "unread"
    why = None
    if count(status, "EXIT") == 0:
        report = Path(folder) / "out" / "report.json"
        try:
            said = json.loads(report.read_bytes())
            span = float(said["timer"]["seconds"])
            spent = math.fsum(float(module["load_seconds"]) for module in said["modules"])
        except (OSError, ValueError, KeyError, TypeError) as error:
            why = f"{report}: no time to read ({error!r})"
        else:
            if math.isfinite(span) and span > 0 and math.isfinite(spent) and spent >= 0:
                seconds, loads = repr(span), repr(spent)
            else:
                why = f"{report}: a span of {span} s and module loads of {spent} s are no time"
    given = {"side": side, "turn": turn, "exit": status, "seconds": seconds, "loads": loads,
             "others_before": before, "others_after": after}
    line = "run " + " ".join(f"{name}={given[name]}" for name in RUN_FIELDS)
    run_from(fields_of(line.split()[1:], RUN_FIELDS, str(folder)), str(folder))  # the line reads back as a run
    return line, why


# ---------------------------------------------------------------------------------------------------------------
# THE SELF-TEST: made numbers, no card. Each case says what it must print; the self-test exits 0 only when each does.

RULES = "rules bar_percent=1 turns=7 least_seconds=30"
BARE = ("36.20", "36.25", "36.31", "36.22", "36.28", "36.24", "36.27")  # median 36.25, spread 0.11 s: 0.30 %
# 04:19's six (25 Dec, the house's RTX 4090, the tiny run of seed 58 three times bare and three times inside): the two
# medians, the largest bare and the smallest inside as the house gave them to four places; the smallest bare and the
# largest inside made so that the cost and the noise come out as that run's, 3.40 % and 4.67 %.
BARE_0419 = ("0.42487", "0.43590", "0.41606")
INSIDE_0419 = ("0.43090", "0.43932", "0.44105")
FAILED_RUN = {"exit": 1, "seconds": "unread", "loads": "unread"}


def made(bare, inside, changed=None, until=None):
    """The lines of a part: the rules, the warm start (its modules compiled, 285.3 ms), then a run bare and a run
    inside turn by turn with the spans given (module loads 2.1 ms bare, 2.4 ms inside). `changed` gives other fields
    of a run by (side, turn); `until` cuts the lines there, as the script stops after a run that failed."""
    changed = changed or {}

    def line_of(side, turn, seconds, loads):
        given = {"side": side, "turn": turn, "exit": 0, "seconds": seconds, "loads": loads, "others_before": 0,
                 "others_after": 0, **changed.get((side, turn), {})}
        return "run " + " ".join(f"{name}={given[name]}" for name in RUN_FIELDS)

    lines = [RULES, line_of("warm", 0, "0.0125", "0.2853")]
    for turn, (spans_bare, spans_inside) in enumerate(zip(bare, inside), 1):
        lines += [line_of("bare", turn, spans_bare, "0.0021"), line_of("inside", turn, spans_inside, "0.0024")]
    return lines[:until]


class Case:
    """What one made case printed, and what it lacked."""

    def __init__(self):
        self.shown, self.lacks = [], []

    def need(self, holds, what):
        if not holds:
            self.lacks.append(what)

    def judged(self, lines, code):
        """The verdict's line of `lines`, which must end with exit `code`."""
        got, line = verdict(lines)
        self.shown.append(line)
        self.need(got == code, f"the verdict exits {got}, not {code}")
        return line


def met(case):
    inside = ("36.26", "36.30", "36.33", "36.29", "36.35", "36.28", "36.31")  # median 36.30
    out = case.judged(made(BARE, inside), MET)
    case.need("(f) fence: MET: the cost 0.14 % (median inside 36.3000 s over median bare 36.2500 s) and the noise "
              "0.30 % (the bare runs' own spread, 36.2000 to 36.3100 s, over their median) are both within the bar "
              "of 1 % stated before the run; 7 turns, bare and inside alternating, the card held alone" in out,
              "the cost and the noise, both within the bar, with their numbers")
    case.need("module loads, apart from the timed span: the warm start 285.3 ms, median bare 2.1 ms, median inside "
              "2.4 ms" in out, "each side's module loads, apart from the span")


def at_the_bar(case):
    bare = ("35.82", "35.90", "35.95", "36.00", "36.05", "36.10", "36.18")  # median 36.00, spread 0.36 s: 1 %
    inside = ("36.30", "36.33", "36.35", "36.36", "36.38", "36.40", "36.42")  # median 36.36: a cost of 1 %
    out = case.judged(made(bare, inside), MET)
    case.need("MET: the cost 1.00 %" in out and "noise 1.00 %" in out,
              "a cost and a noise at the bar exactly are within it (in floats 36.36 / 36 - 1 is over 0.01)")


def over_the_bar(case):
    inside = ("36.90", "36.95", "36.88", "36.99", "36.92", "36.97", "36.93")  # median 36.93
    out = case.judged(made(BARE, inside), OVER_THE_BAR)
    case.need("(f) fence: OVER THE BAR: the cost 1.88 % (median inside 36.9300 s over median bare 36.2500 s) is over "
              "the bar of 1 % stated before the run, and the noise 0.30 % (the bare runs' own spread, 36.2000 to "
              "36.3100 s, over their median) is within it" in out, "a cost over the bar, under a noise within it")


def the_six_of_0419(case):
    code, line = outcome([Fraction(span) for span in BARE_0419], [Fraction(span) for span in INSIDE_0419], 1)
    case.shown.append(line)
    case.need(code == NOT_TOLD_APART, f"the outcome is {code}, not {NOT_TOLD_APART}")
    case.need("(f) fence: NOT TOLD APART: the noise 4.67 % (the bare runs' own spread, 0.4161 to 0.4359 s, over their "
              "median) is over the bar of 1 % stated before the run, so the cost 3.40 % (median inside 0.4393 s over "
              "median bare 0.4249 s) is not told apart from it: nothing is claimed either way" == line,
              "04:19's cost of 3.40 %, not told apart from its noise of 4.67 %")
    # The same six as a part's lines under the rules stated now: three turns are no measure.
    out = case.judged(made(BARE_0419, INSIDE_0419), NOT_MEASURED)
    case.need("(f) fence: not measured: 3 turns ran, fewer than the 7 stated. Nothing is claimed of the fence." == out,
              "fewer turns than stated, not measured")


def noise_over_the_bar(case):
    bare = ("36.00", "36.90", "36.20", "36.50", "36.30", "36.40", "36.10")  # median 36.30, spread 0.90 s: 2.48 %
    inside = ("36.31", "36.35", "36.38", "36.36", "36.33", "36.40", "36.37")  # median 36.36: a cost of 0.17 %
    out = case.judged(made(bare, inside), NOT_TOLD_APART)
    case.need("(f) fence: NOT TOLD APART: the noise 2.48 %" in out and "so the cost 0.17 %" in out
              and "nothing is claimed either way" in out, "a cost under the bar under a noise over it, not told apart")
    case.need("MET:" not in out, "no MET under a noise over the bar")


def a_run_that_fails(case):
    out = case.judged(made(BARE, BARE, changed={("inside", 4): FAILED_RUN}, until=10), NOT_MEASURED)
    case.need("(f) fence: not measured: turn 4 inside failed (exit 1). Nothing is claimed of the fence." == out,
              "a turn that failed, not measured")
    out = case.judged(made(BARE, BARE, changed={("warm", 0): FAILED_RUN}, until=2), NOT_MEASURED)
    case.need("(f) fence: not measured: the warm start failed (exit 1). Nothing is claimed of the fence." == out,
              "a warm start that failed, not measured")


def a_time_that_cannot_be_read(case):
    out = case.judged(made(BARE, BARE, changed={("bare", 2): {"seconds": "unread", "loads": "unread"}}), NOT_MEASURED)
    case.need("(f) fence: not measured: the time of turn 2 bare cannot be read from its report. Nothing is claimed of "
              "the fence." == out, "a run whose time cannot be read, not measured")


def a_card_not_held_alone(case):
    out = case.judged(made(BARE, BARE, changed={("bare", 5): {"others_before": 1}}), NOT_MEASURED)
    case.need("not measured: the card was not held alone: 1 other process on it before turn 5 bare." in out,
              "another process on the card, not measured")
    out = case.judged(made(BARE, BARE, changed={("inside", 2): {"others_after": "unread"}}), NOT_MEASURED)
    case.need("not measured: the card's tool gave no answer after turn 2 inside" in out,
              "no answer from the card's tool, not measured")


def a_span_too_short(case):
    out = case.judged(made(("29.99",) + BARE[1:], BARE), NOT_MEASURED)
    case.need("(f) fence: not measured: turn 1 bare timed 29.990 s, under the 30 s a span must last to show the bar."
              in out, "a span under the least stated, not measured")


def a_run_line_from_a_runs_files(case):
    with tempfile.TemporaryDirectory() as top:
        report = Path(top) / "out" / "report.json"
        report.parent.mkdir()
        modules = [{"kernel": "add", "load_seconds": 0.25}, {"kernel": "multiply", "load_seconds": 0.125}]
        report.write_text(json.dumps({"modules": modules, "timer": {"seconds": 36.2692, "steps": 25000}}))
        ran, why = run_line("inside", "3", top, "0", "0", "unread")
        failed, _ = run_line("inside", "3", top, "1", "0", "0")
        report.write_text(json.dumps({"modules": modules}))
        no_timer, no_timer_why = run_line("bare", "4", top, "0", "0", "0")
    case.shown.extend((ran, failed, no_timer))
    case.need(ran == "run side=inside turn=3 exit=0 seconds=36.2692 loads=0.375 others_before=0 others_after=unread"
              and why is None, "the timed span and the module loads, apart, from the run's report")
    case.need(" exit=1 seconds=unread loads=unread " in failed, "no time of a run that failed")
    case.need(" exit=0 seconds=unread loads=unread " in no_timer and "no time to read" in (no_timer_why or ""),
              "no time of a report that holds no timer, and why")


CASES = (
    ("MET: the cost and the noise within the bar", met),
    ("MET at the bar exactly: the arithmetic is exact", at_the_bar),
    ("OVER THE BAR: the cost over the bar, the noise within it", over_the_bar),
    ("04:19's six: NOT TOLD APART at 3.40 % and 4.67 %; as a part now, not measured", the_six_of_0419),
    ("NOT TOLD APART: the noise over the bar, whatever the cost", noise_over_the_bar),
    ("not measured: a run that failed", a_run_that_fails),
    ("not measured: a time that cannot be read", a_time_that_cannot_be_read),
    ("not measured: a card not held alone", a_card_not_held_alone),
    ("not measured: a span under the least stated", a_span_too_short),
    ("a run line from a run's files", a_run_line_from_a_runs_files),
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
        print(f"fence judge self-test: {lacking} of {len(CASES)} made cases do not print what they must")
        return 1
    print("fence judge self-test: ok")
    return 0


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
        if form == "run-line" and len(args) == 6:
            line, why = run_line(*args)
            if why is not None:
                print(f"judge_fence.py: {why}", file=sys.stderr)
            print(line)
            return 0
        if form == "verdict" and len(args) == 1:
            code, line = verdict(lines_of(args[0]))
            print(line)
            return code
    except Unread as error:
        print(f"judge_fence.py: {error}", file=sys.stderr)
        return CANNOT
    print(USAGE, file=sys.stderr)
    return CANNOT


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
