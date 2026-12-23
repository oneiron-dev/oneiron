#!/usr/bin/env python3
"""vault_at_size.py: ONE command that says where the time and the memory of a vault of N long turns go, and whether a change is kept.

  python3 -I tools/vault_at_size.py --program <oneiron> --turns 10000 --vault <folder> --out before.json
  python3 -I tools/vault_at_size.py --program <oneiron> --turns 10000 --vault <folder> --against before.json --goal start

It fills a vault with N turns of about 2,100 characters each (`memory.put_record`, 100 a line of the door), or takes the one that stands in
--vault again. Then, --rounds times, on a fresh copy of it, with the step profile on (ONEIRON_STEP_PROFILE, hosts/node/src/door.rs): the start,
--asks times `memory.search` (limit 10) and `recall.ask` (effort call), --writes lines of 100 turns, the memory by part, the stop. It prints one
table: each of the five by step, p50 and p95 in ms, and the memory by part in MiB. The times are the host's own records (`host.start:`,
`host.steps:`, `host.stop:`, `host.memory:`); beside each stands what the caller waited (`round trip`), and beside the asks how many rows each
was served. --recall-rows <N> has every `recall.ask` say that number of rows (0: no number cuts them); without it none says one.

--turns-from <folder> names turns.jsonl.gz and questions.jsonl.gz (one JSON object a line: id, speaker, at, text; id, question). Without it the turns
and the questions are made here from one seed: words of a made-up language by Zipf's law, the same on every machine.

THE JUDGEMENT, with --against <file of a run before> and --goal <start|search|recall|write|stop|memory|peak|disk>: the change is KEPT (exit 0) when the goal got
better by more than the noise and no other of the eight got worse by more than the noise; else REVERT (exit 1), and the line says why. The noise
of a number is the larger of 3 % and the spread of its rounds (half the distance from the least to the most, of either run). A run is compared
with one of the same size and the same machine alone. Exit 2: it could not measure, whatever went wrong; exit 1 says REVERT and nothing else."""
import argparse, gzip, json, math, os, random, shutil, signal, socket, statistics, subprocess, sys, tempfile, time

GOALS = ("start", "search", "recall", "write", "stop", "memory", "peak", "disk")
MIB = 1 << 20


class Broken(Exception):
    """the measurement could not be made"""


def made_turns(n=4000, seed=50):
    """turns and questions of a made-up language, the same on every machine"""
    rng = random.Random(seed)
    parts = ["ba", "de", "ki", "lo", "mu", "na", "pe", "ri", "so", "ta", "ve", "zu", "shi", "tron", "gel", "mar"]
    words = sorted({"".join(rng.choice(parts) for _ in range(rng.randint(1, 4))) for _ in range(30_000)}, key=lambda w: rng.random())
    weights = [1 / (rank + 2) for rank in range(len(words))]
    turns = []
    for at in range(n):
        text = " ".join(rng.choices(words, weights, k=360))[: rng.randint(1400, 2800)]
        turns.append({"id": f"made-{at}", "speaker": "user" if at % 2 else "assistant", "at": 1_700_000_000 + 60 * at, "text": text})
    questions = [{"id": f"q-{at}", "question": " ".join(rng.choices(words, weights, k=rng.randint(6, 24)))} for at in range(400)]
    return turns, questions


def read_lines(path):
    with gzip.open(path, "rt", encoding="utf-8") as f:
        return [json.loads(line) for line in f]


def read_object(path, names):
    """the JSON object in the file `path`, which holds each of `names`"""
    with open(path, encoding="utf-8") as f:
        try:
            held = json.load(f)
        except ValueError as e:
            raise Broken(f"{path} does not read as JSON: {e}")
    missing = [name for name in names if not isinstance(held, dict) or name not in held]
    if missing:
        raise Broken(f"{path} does not say: {', '.join(missing)}")
    return held


def run_before(path):
    """the run --out kept in the file `path`, with at least one finite number for each of the eight the judgement reads"""
    before = read_object(path, ("turns", "machine", "numbers"))
    for name in GOALS:
        values = before["numbers"].get(name) if isinstance(before["numbers"], dict) else None
        if not isinstance(values, list) or not values or not all(type(v) in (int, float) and math.isfinite(v) for v in values):
            raise Broken(f"{path} holds no list of numbers for {name}")
    return before


def median(name, values):
    """the median of the numbers of `name`; without one there is nothing to judge"""
    if not values:
        raise Broken(f"no number of {name} to take the median of")
    return statistics.median(values)


class Vault:
    """one vault in a folder and its door (one JSON object a line on a Unix socket)"""

    def __init__(self, program, folder, pin=None):
        self.program, self.folder, self.pin, self.process, self.sock = program, folder, pin, None, None
        self.data, self.keys, self.log = (os.path.join(folder, name) for name in ("data", "keys", "run.log"))
        self.door = os.path.join(self.keys, "door")
        if len(self.door) > 100:
            raise Broken(f"too long a path for a Unix socket: {self.door}")

    def command(self, *words):
        done = subprocess.run([self.program, *words], env={**os.environ, "ONEIRON_DOOR": self.door}, capture_output=True, text=True)
        if done.returncode:
            raise Broken(f"{words[0]}: {(done.stderr or done.stdout).strip()[:500]}")
        return done.stdout

    def start(self, profile=False, wait_s=3600):
        """milliseconds from the start of the program to its first answer at the door"""
        env = {k: v for k, v in os.environ.items() if k != "ONEIRON_STEP_PROFILE"} | ({"ONEIRON_STEP_PROFILE": "1"} if profile else {})
        run = [self.program, "run", self.data, self.keys]
        self.log_from = os.path.getsize(self.log) if os.path.exists(self.log) else 0
        with open(self.log, "ab") as log:
            began = time.monotonic()
            self.process = subprocess.Popen((["taskset", "-c", self.pin] if self.pin else []) + run, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
        while time.monotonic() - began < wait_s:
            if self.process.poll() is not None:
                raise Broken(f"the program ended with {self.process.returncode}: {self.said()[-1:]}")
            try:
                self.ask("rows_read", {})
                return (time.monotonic() - began) * 1000
            except OSError:
                self.close()
                time.sleep(0.002)
        self.kill()
        raise Broken(f"no answer in {wait_s} s")

    def said(self, mark=""):
        """the lines of the run log since the last start that begin with `mark`"""
        with open(self.log, errors="replace") as f:
            f.seek(self.log_from)
            return [line.rstrip("\n") for line in f if line.startswith(mark)]

    def close(self):
        if self.sock:
            self.sock.close()
        self.sock = None

    def ask(self, method, params):
        if self.sock is None:
            self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            self.sock.connect(self.door)
            self.lines = self.sock.makefile("rb")
        self.sock.sendall(json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode() + b"\n")
        line = self.lines.readline()
        if not line:
            raise ConnectionError("the door closed")
        answer = json.loads(line)
        if "error" in answer:
            raise Broken(f"{params.get('verb', method)}: {answer['error'].get('message', '')[:500]}")
        return answer["result"]

    def call(self, verb, args, place):
        return self.ask("call", {"verb": verb, "args": args, "place": place})["output"]

    def put(self, turns, place):
        """many turns in one line of the door"""
        calls = [{"verb": "memory.put_record", "place": place, "args": {
            "kind": "memory.record", "text": t["text"], "fields": {"speaker": t["speaker"], "at": str(t["at"])}, "source": "Observed", "level": 0,
            "written_from": [], "origin": list(origin.encode())}} for origin, t in turns]
        for answer in self.ask("calls", {"calls": calls})["answers"]:
            if "error" in answer:
                raise Broken(f"memory.put_record: {answer['error'].get('message', '')[:500]}")

    def stop(self):
        began = time.monotonic()
        self.ask("stop", {})
        self.close()
        code, self.process = self.process.wait(3600), None
        if code:
            raise Broken(f"the stop ended with {code}")
        return (time.monotonic() - began) * 1000

    def kill(self):
        if self.process:
            self.process.send_signal(signal.SIGKILL)
            self.process.wait()
        self.close()
        self.process = None

    def disk(self):
        return sum(os.path.getsize(os.path.join(d, f)) for d, _, fs in os.walk(self.data) for f in fs)

    def peak(self):
        """the most memory the process held at once, where the system says it"""
        try:
            with open(f"/proc/{self.process.pid}/status") as f:
                return next(int(line.split()[1]) * 1024 for line in f if line.startswith("VmHWM"))
        except (OSError, StopIteration):
            return 0


def numbers(line):
    """name=number words of one record"""
    return {k: int(v) for k, v in (word.split("=", 1) for word in line.split() if "=" in word)}


def fill(a, turns):
    mark, v = os.path.join(a.vault, "filled.json"), Vault(a.program, a.vault)
    if os.path.exists(mark):
        state = read_object(mark, ("turns", "place"))
        if state["turns"] != a.turns:
            raise Broken(f"{a.vault} holds {state['turns']} turns, not {a.turns}: name another folder")
        return state["place"]
    if os.path.isdir(a.vault) and os.listdir(a.vault):
        raise Broken(f"{a.vault} is not empty and not a filled vault")
    os.makedirs(a.vault, mode=0o700, exist_ok=True)
    v.command("make", v.data, v.keys, "--first-person", "Ann")
    v.start()
    try:
        for pack in ("notes", "recall"):
            v.command("install", pack)
        place = json.loads(v.command("id").splitlines()[0])
        began = time.monotonic()
        for at in range(0, a.turns, 100):
            v.put([(f"{n}", turns[n % len(turns)]) for n in range(at, min(at + 100, a.turns))], place)
        print(f"filled with {a.turns:,} turns in {time.monotonic() - began:.0f} s", flush=True)
        v.stop()
    finally:
        v.kill()
    with open(mark, "w") as f:
        json.dump({"turns": a.turns, "place": place}, f)
    return place


def round_of(a, place, turns, questions, at):
    """one start of a fresh copy, the asks, the writes, the memory, the stop: the host's records and the caller's clock, and beside them how
    many rows each `recall.ask` was served"""
    folder = tempfile.mkdtemp(prefix="v", dir=a.tmp)
    v = Vault(a.program, folder, a.pin)
    out = {"round_trip": {}, "steps": {}}
    rows_said, rows_served = {} if a.recall_rows is None else {"rows": a.recall_rows}, []
    try:
        shutil.copytree(a.vault, folder, dirs_exist_ok=True, ignore=shutil.ignore_patterns("door", "run.log", "filled.json"))
        out["disk"] = v.disk()
        out["round_trip"]["start"] = [v.start(profile=True)]
        out["peak"] = v.peak()
        out["memory_at_start"] = numbers((v.said("host.memory:") or [""])[0])
        start = (v.said("host.start:") or [""])[0]
        if not start:
            raise Broken("the program says no `host.start:` line: it has no step profile of a start")
        times, heap, counts = (start.split("|") + ["", ""])[:3]
        out["start"], out["start_heap"], out["start_counts"] = numbers(times), numbers(heap), numbers(counts)
        asked = [q["question"] for q in questions[at::a.rounds]][: a.asks]
        for name, verb, args in (
            ("search", "memory.search", lambda q: {"words": q, "vector": None, "tables": ["memory.record"], "limit": 10}),
            ("recall", "recall.ask", lambda q: {"question": q, "kinds": [], "seeds": [], "effort": "call", **rows_said}),
        ):
            took = []
            for q in asked:
                began = time.perf_counter()
                answer = v.call(verb, args(q), place)
                took.append((time.perf_counter() - began) * 1000)
                if name == "recall":
                    rows_served.append(len(answer["rows"]))
            out["round_trip"][name] = took
        took = []
        for line in range(a.writes):
            lot = [(f"round-{at}-{line}-{k}", turns[(a.turns + 100 * line + k) % len(turns)]) for k in range(100)]
            began = time.perf_counter()
            v.put(lot, place)
            took.append((time.perf_counter() - began) * 1000)
        out["round_trip"]["write"] = took
        out["memory"] = v.ask("memory_by_part", {})
        out["round_trip"]["stop"] = [v.stop()]
        out["stop"] = numbers((v.said("host.stop:") or [""])[0].split("|")[0])
        for name, verb in (("search", "memory.search"), ("recall", "recall.ask"), ("write", "memory.put_record")):
            # The record of a call, then, for one that read more than rows, what its reads were made of.
            out["steps"][name] = []
            for line in v.said("host."):
                if line.startswith(f"host.steps: {verb} "):
                    out["steps"][name].append(numbers(line))
                elif line.startswith(f"host.reads: {verb} "):
                    out["steps"][name][-1].update(numbers(line))
    finally:
        v.kill()
        shutil.rmtree(folder, ignore_errors=True)
    return out, rows_served


def at_rank(values, share):
    ordered = sorted(values)
    return ordered[max(0, math.ceil(share * len(ordered)) - 1)] if ordered else float("nan")


def summary(rounds):
    """the eight numbers the judgement reads, one value a round"""
    trips = lambda name: [median(name, r["round_trip"][name]) for r in rounds]
    return {
        **{name: trips(name) for name in ("start", "search", "recall", "write", "stop")},
        "memory": [r["memory"]["heap"] / MIB for r in rounds],
        "peak": [r["peak"] / MIB for r in rounds],
        "disk": [r["disk"] / MIB for r in rounds],
    }


def table(a, rounds, rows_served):
    print(f"\n{a.turns:,} turns, {len(rounds)} rounds; ms unless a unit stands there")
    print(f"{'':28}{'p50':>12}{'p95':>12}{'share':>8}")

    def row(name, values, whole=None):
        share = f"{100 * sum(values) / whole:7.1f}%" if whole else ""
        print(f"  {name:26}{at_rank(values, 0.5):12.3f}{at_rank(values, 0.95):12.3f}{share:>8}")

    for name in ("start", "stop"):
        print(f"{name}: the round trip p50 {at_rank([r['round_trip'][name][0] for r in rounds], 0.5):,.0f}")
        whole = sum(r[name].get("whole", 0) for r in rounds) / 1000
        for phase in rounds[0][name]:
            values = [r[name].get(phase, 0) / 1000 for r in rounds]
            row(phase, values, whole)
        if name == "start":
            told = " ".join(f"{k}={v:,}" for k, v in rounds[0]["start_counts"].items())
            grown = " ".join(f"{k}={v / MIB:,.0f}" for k, v in rounds[0]["start_heap"].items() if abs(v) > MIB)
            print(f"  counts: {told}\n  heap grown, MiB: {grown}; the most held at once {rounds[0]['peak'] / MIB:,.0f}")
    for name in ("search", "recall", "write"):
        trips = [ms for r in rounds for ms in r["round_trip"][name]]
        records = [x for r in rounds for x in r["steps"][name]]
        unit = "a line of 100 turns; the steps are of one turn" if name == "write" else "one ask"
        print(f"{name} ({unit}): the round trip p50 {at_rank(trips, 0.5):.2f} p95 {at_rank(trips, 0.95):.2f} over {len(trips)}")
        if not records:
            continue
        whole = sum(x["whole"] for x in records) / 1000
        for step in sorted({k for x in records for k in x} - {"reads"}, key=list(max(records, key=len)).index):
            row(step, [x.get(step, 0) / 1000 for x in records], whole)
        row("reads (a count)", [x.get("reads", 0) for x in records])
        if name == "recall":
            row("rows served (a count)", rows_served)
            said = "none" if a.recall_rows is None else a.recall_rows
            print(f"  rows said: {said}; served: from {min(rows_served)} to {max(rows_served)}, {statistics.mean(rows_served):.2f} at the mean")
    print("memory by part, MiB:                   right after the start   after the asks and the writes")
    for part in sorted(rounds[0]["memory"], key=lambda part: -rounds[0]["memory"][part]):
        after = rounds[0]["memory"][part]
        print(f"  {part:34}{rounds[0]['memory_at_start'].get(part, 0) / MIB:16,.1f}{after / MIB:24,.1f}")
    print(f"on disk: {rounds[0]['disk'] / MIB:,.1f} MiB")


def judge(goal, before, now):
    """kept or not, and why: `before` and `now` hold one value a round of each of the eight"""
    lines, better, worse = [], False, []
    for name in GOALS:
        was, is_ = median(name, before[name]), median(name, now[name])
        spread = max((max(v) - min(v)) / 2 for v in (before[name], now[name]))
        noise = max(0.03 * was, spread)
        moved = "better" if is_ < was - noise else "worse" if is_ > was + noise else "the same"
        lines.append(f"  {name:8}{was:14,.2f} ->{is_:14,.2f}  (noise {noise:,.2f})  {moved}{'  <- the goal' if name == goal else ''}")
        better |= name == goal and moved == "better"
        if moved == "worse":
            worse.append(name)
    print("\n".join(lines))
    if better and not worse:
        print(f"KEEP: {goal} got better by more than the noise and nothing got worse")
        return 0
    why = f"{goal} did not get better by more than the noise" if not better else f"{', '.join(worse)} got worse"
    print(f"REVERT: {why}")
    return 1


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", required=True)
    ap.add_argument("--turns", type=int, default=10_000)
    ap.add_argument("--vault", required=True, help="the filled vault: taken again when it stands there, else filled")
    ap.add_argument("--turns-from", help="a folder with turns.jsonl.gz and questions.jsonl.gz")
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--asks", type=int, default=40, help="searches and recalls a round")
    ap.add_argument("--recall-rows", type=int, help="the rows every recall.ask says; left out, none says a number and the vault's default holds")
    ap.add_argument("--writes", type=int, default=5, help="lines of 100 turns a round")
    ap.add_argument("--pin", help="the processors the host runs on (a list for taskset)")
    ap.add_argument("--tmp", default=tempfile.gettempdir())
    ap.add_argument("--out", help="keep the numbers here, for a later --against")
    ap.add_argument("--against")
    ap.add_argument("--goal", choices=GOALS)
    a = ap.parse_args()
    for name in ("rounds", "asks", "writes"):
        if getattr(a, name) < 1:
            raise Broken(f"--{name} {getattr(a, name)}: it takes at least 1 to measure")
    if a.recall_rows is not None and a.recall_rows < 0:
        raise Broken(f"--recall-rows {a.recall_rows}: a number of rows is 0 or more")
    if bool(a.against) != bool(a.goal):
        raise Broken("--against and --goal go together")
    # Before anything is measured, and before --out writes: a run before that does not read is told at once.
    before = run_before(a.against) if a.against else None
    a.program, a.vault = os.path.abspath(a.program), os.path.abspath(a.vault)
    named = a.turns_from and [read_lines(os.path.join(a.turns_from, f"{name}.jsonl.gz")) for name in ("turns", "questions")]
    turns, questions = named or made_turns()
    if not turns or len(questions) < a.rounds:
        raise Broken(f"{len(turns)} turns and {len(questions)} questions: it takes a turn, and a question for each of the {a.rounds} rounds")
    place = fill(a, turns)
    measured = [round_of(a, place, turns, questions, at) for at in range(a.rounds)]
    rounds = [out for out, _ in measured]
    table(a, rounds, [n for _, rows_served in measured for n in rows_served])
    now = {"turns": a.turns, "machine": socket.gethostname(), "load": os.getloadavg()[0], "numbers": summary(rounds), "rounds": rounds}
    if a.out:
        with open(a.out, "w") as f:
            json.dump(now, f)
    if before is None:
        return 0
    if (before["turns"], before["machine"]) != (now["turns"], now["machine"]):
        raise Broken("the run before is of another size or another machine")
    return judge(a.goal, before["numbers"], now["numbers"])


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as e:  # every failure, not the foreseen ones alone: Python would end with 1, which says REVERT
        try:
            print(f"cannot measure: {e}")
        finally:  # also when the line itself cannot be written
            sys.exit(2)
