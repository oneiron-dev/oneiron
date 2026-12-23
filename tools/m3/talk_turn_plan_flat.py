#!/usr/bin/env python3
"""talk_turn_plan_flat.py: the fill and the clock of tools/m3/talk_turn_plan_flat.sh (row m3-talk-turn-plan-flat-in-old-vault).
Run by that script alone, with M3_T (the scratch folder), M3_PA (the program), M3_DOOR_A (the Owner's side of A's door),
M3_M2 (tools/m2), M3_HERE (tools/m3) and M3_STAGES (the turns in the room at each stage, comma separated). One line a
stage's fill, one a call at each stage, then the last line. The fill, the kit's calls and the timing are those of
tools/m3/year_old_vault.py (row m3-year-old-vault-answers-in-time), cut to one room. A TIMING CHECK COMPARES ANSWERS OF ONE
SIZE AT EVERY STAGE (row m3-room-page-flat-in-a-long-room): at the first stage the room already holds one full page (PAGE turns of
the same kind the fills write, written before the first measure), each timed answer's count of turns and bytes is printed, and a
stage whose counts differ from the first stage's is red by name (answers of different sizes)."""
import json, os, shlex, socket, statistics, subprocess, sys, time

M2, HERE = os.environ["M3_M2"], os.environ["M3_HERE"]
# THE PAIRED CLOCK (row m3-piece-5-clocks-are-paired): M3_OLD and M3_NEW name the two sides' folders (company.json and the
# door of each vault, standing at once); without them, one vault in M3_T at the door M3_DOOR_A, as before.
OLD, NEW = os.environ.get("M3_OLD"), os.environ.get("M3_NEW")
T, DOOR_A = os.environ.get("M3_T"), os.environ.get("M3_DOOR_A")
PAIRS = int(os.environ.get("M3_PAIRS", "60"))
STAGES = [int(x) for x in os.environ.get("M3_STAGES", "0,2000,6000").split(",")]
RUNS = 5
BOUND = 1.5
PAGE = 64
sys.path.insert(0, M2)
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402
sys.path.insert(0, HERE)
from paired_pass import paired_pass, line  # noqa: E402

mcp_client.NEEDED = ["talk_turn_post", "talk_read_room"]
flat = lambda s: " ".join(str(s).split())
VOCAB = [f"{a}{b}" for a in ("lat", "mor", "sen", "vik", "dal", "rop", "tum", "gal", "fen", "kor", "bis", "nal")
         for b in ("ar", "en", "ix", "od", "ul", "ey", "is", "on", "at", "um", "or", "el", "ap", "ig", "ust", "ane", "ok", "ry", "ech", "il")]


class Kit:
    """What the company was handed: its kit's lines, read from <folder>/.oneiron/kit.txt."""
    def __init__(self, c):
        self.c = c
        lines = open(f"{c['folder']}/.oneiron/kit.txt").read().splitlines()
        after = lambda words: lines[next(i for i, l in enumerate(lines) if l.startswith(words)) + 1]
        self.export = next(l for l in lines if l.startswith("export ONEIRON_DOOR="))
        self.config = json.loads(after("MCP config (Claude Code"))["mcpServers"]["oneiron"]
        self.hook1, self.hook2 = after("hook line 1"), after("hook line 2")

    def hook(self, line, **words):
        t0 = time.monotonic()
        p = subprocess.run(["bash", "-c", self.export + " && " + line], cwd=self.c["folder"], env={"PATH": "/usr/bin:/bin", **words},
                           capture_output=True, text=True, timeout=600)
        secs = time.monotonic() - t0
        if p.returncode or "oneiron hook:" in p.stderr:
            raise Red(f"{self.c['name']}'s kit's {line.split()[1:3]} gave exit {p.returncode} after {secs:.2f} s: {flat(p.stderr)[:240]}")
        return p.stdout, secs

    def session(self):
        cfg = self.config
        s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in cfg.get("env", {}).items()] + [cfg["command"]] + cfg["args"], 60)
        mcp_client.opened(s, "A")
        return s


def words(i, n=12):
    return " ".join(VOCAB[(i * 7919 + k * 104729) % len(VOCAB)] for k in range(n))


def ask(method, params, door=None):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(900)
        s.connect(door or DOOR_A)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
        return json.loads(s.makefile("rb").readline())


def calls(items, door=None):
    got = ask("calls", {"calls": items}, door)
    answers = (got.get("result") or {}).get("answers") or []
    if len(answers) != len(items):
        raise Red(f"the door answered {len(answers)} of {len(items)} calls: {flat(json.dumps(got))[:300]}")
    out = []
    for a in answers:
        if "error" in a:
            e = a["error"] if isinstance(a["error"], dict) else {}
            raise Red(f"the Owner's {items[0]['verb']} was refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")
        out.append(a["result"])
    return out


def found(d, key):
    if isinstance(d, dict):
        if isinstance(d.get(key), str):
            return d[key]
        d = list(d.values())
    if isinstance(d, list):
        for x in d:
            v = found(x, key)
            if v:
                return v
    return None


def owner_post(c, head, text):
    return {"verb": "talk.turn.post", "place": json.loads(c["place"]), "args": {
        "placing": {"room": c["room"], "thread": None, "head": head, "answers": None, "addressed": [], "once_for": None, "continues": None,
                    "regenerates": None, "started_session": None},
        "parts": [{"text": text, "quote": None}], "end": "Complete"}}


def room_head(c):
    out = calls([{"verb": "talk.read.room", "place": json.loads(c["place"]), "args": {"room": c["room"], "after": None, "rows": 1}}], c.get("door"))[0]
    return found(out.get("output"), "head") if isinstance(out.get("output"), dict) else None


FILLED = {"turns": 0}


def fill(c, upto, filled=FILLED):
    """The room to `upto` turns of the Owner's: each on the head the one before gave, one request a turn."""
    head = room_head(c)
    for j in range(filled["turns"], upto):
        t = calls([owner_post(c, head, f"{c['name']} turn {j}: the {c['word']} ledger page {j}: {words(j)}")], c.get("door"))[0]
        head = found(t.get("output"), "turn") or head
        filled["turns"] += 1


def settled(door, most=600, still=5.0):
    """The vault at rest after a fill (q115; the wait of tools/m3/verb_list_flat.sh): its A's commit number held still
    `still` seconds (the carriage to the second replica done), at most `most` seconds. Gives the seconds and the commit."""
    t0, last, since = time.monotonic(), None, time.monotonic()
    while True:
        seq = (ask("status", {}, door).get("result") or {}).get("commit")
        now = time.monotonic()
        if seq != last:
            last, since = seq, now
        elif now - since >= still or now - t0 >= most:
            return now - t0, seq
        time.sleep(0.5)


def turn_times(kit, stage, run):
    """The two calls' times at a stage, and what each answered: its count of turns and its bytes."""
    c = kit.c
    tag = stage * 10 + run
    task = f"{c['name']} run {tag}: where does the {c['word']} ledger stand, {words(tag, 4)}"
    kit.hook(kit.hook1, TASK=task)
    s = kit.session()
    try:
        t0 = time.monotonic()
        page = s.done("talk_read_room", {"room": c["room"], "after": None, "rows": PAGE}, None, c["person"])
        rp = time.monotonic() - t0
        if not isinstance(page.get("turns"), list) or len(page["turns"]) < min(PAGE, stage):
            raise Red(f"the page of the room at {stage} turns has {len(page.get('turns') or [])} turns: {flat(json.dumps(page))[:200]}")
    finally:
        s.close()
    out, et = kit.hook(kit.hook2, TASK=task, RESULT=f"{c['word']}-run-{tag}, the ledger stands")
    sizes = {"hook end": (sum(1 for l in out.splitlines() if l.startswith("kept turn ")), len(out.encode())),
             "a page of the room": (len(page["turns"]), len(json.dumps(page, separators=(",", ":")).encode()))}
    return {"hook end": et, "a page of the room": rp}, sizes


CALLS = ["hook end", "a page of the room"]


def main():
    c = json.load(open(f"{T}/company.json"))
    kit = Kit(c)
    medians = {}
    # The first stage already holds one full page, so that the page answers as many turns there as at every later stage.
    stages = [max(STAGES[0], PAGE)] + STAGES[1:]
    first = {}
    for i, n in enumerate(stages):
        t0 = time.monotonic()
        fill(c, n)
        secs = time.monotonic() - t0
        what = f" (one full page; the stage of {STAGES[0]} turns)" if i == 0 and n != STAGES[0] else ""
        print(f"fill to {n}{what}: {FILLED['turns']} turns of the Owner's in the one room in {secs:.1f} s, by A's door, one request a turn on the head the one before gave", flush=True)
        warm, _ = turn_times(kit, n, 0)
        rec, size = {}, {}
        for run in range(1, RUNS + 1):
            times, sizes = turn_times(kit, n, run)
            for k, v in times.items():
                rec.setdefault(k, []).append(v)
                size.setdefault(k, []).append(sizes[k])
        medians[n] = {k: statistics.median(rec[k]) for k in CALLS}
        load = os.getloadavg()[0]
        for k in CALLS:
            print(f"stage {n}: {k}: median {medians[n][k]:.3f} s of " + ", ".join(f"{x:.3f}" for x in rec[k]) + f" (warm-up {warm[k]:.3f}, not counted; host's 1-minute load {load:.1f})", flush=True)
            print(f"stage {n}: {k}: answered " + ", ".join(f"{t} turns in {b} bytes" for t, b in size[k]), flush=True)
        if i == 0:
            first = {k: size[k][0][0] for k in CALLS}
        differ = [f"{k}: {', '.join(str(t) for t, _ in size[k])} turns at {n}, {first[k]} at {stages[0]}" for k in CALLS if any(t != first[k] for t, _ in size[k])]
        if differ:
            print(f"talk turn plan flat: red, answers of different sizes ({'; '.join(differ)}): a timing check compares answers of one size at every stage")
            return 1
    small, large = stages[0], stages[-1]
    grows = []
    for k in CALLS:
        a, b = medians[small][k], medians[large][k]
        if b > BOUND * a:
            grows.append(f"GROWS: {k}: {a:.3f} s at {small} turns, {b:.3f} s at {large} turns ({b / a:.2f} times)")
    for g in grows:
        print(g)
    ratio = ", ".join(f"{k} {medians[small][k]:.3f} to {medians[large][k]:.3f} s ({medians[large][k] / medians[small][k]:.2f} times)" for k in CALLS)
    if grows:
        print(f"talk turn plan flat: red, {len(grows)} calls grow past {BOUND} times ({ratio})")
        return 1
    print(f"talk turn plan flat: green: a turn posted in an old room takes the time of one in a new room ({small} to {large} turns in one room: {ratio}; each within {BOUND} times)")
    return 0


def side(folder):
    c = json.load(open(f"{folder}/company.json"))
    c["door"] = open(f"{folder}/door").read().strip()
    return c


def paired_main():
    """The old side filled in the check's stages (each stage's medians printed, named, not judged), the new side at the
    smallest; both at rest; then each call paired, old against new, and judged by its paired ratio."""
    old, new = side(OLD), side(NEW)
    kits = {"old": Kit(old), "new": Kit(new)}
    filled = {"old": {"turns": 0}, "new": {"turns": 0}}
    stages = [max(STAGES[0], PAGE)] + STAGES[1:]
    t0 = time.monotonic()
    fill(new, stages[0], filled["new"])
    print(f"new side: fill to {stages[0]} (one full page; the stage of {STAGES[0]} turns): {filled['new']['turns']} turns of the Owner's in {time.monotonic() - t0:.1f} s", flush=True)
    staged = {}
    for n in stages:
        t0 = time.monotonic()
        fill(old, n, filled["old"])
        print(f"old side: fill to {n}: {filled['old']['turns']} turns of the Owner's in the one room in {time.monotonic() - t0:.1f} s, by its A's door, one request a turn", flush=True)
        rec = {}
        for run in range(1, RUNS + 1):
            times, _ = turn_times(kits["old"], n, run)
            for k, v in times.items():
                rec.setdefault(k, []).append(v)
        staged[n] = {k: statistics.median(rec[k]) for k in CALLS}
    for name, c in (("old", old), ("new", new)):
        waited, seq = settled(c["door"])
        print(f"{name} side: at rest after {waited:.1f} s (its A's commit {seq} held still 5 s: the fill's carriage to its second replica done)", flush=True)
    sessions = {k: kits[k].session() for k in kits}
    tasks = {}

    def hook_end(k):
        def prep(i):
            c = kits[k].c
            tasks[k] = f"pair {i + 1000}: where does the {c['word']} ledger stand, {words(i + 1000, 4)}"
            kits[k].hook(kits[k].hook1, TASK=tasks[k])

        def call(i):
            out, _ = kits[k].hook(kits[k].hook2, TASK=tasks[k], RESULT=f"pair {i + 1000}, the ledger stands")
            return len(out.encode())
        return prep, call

    def page(k):
        def call(i):
            c = kits[k].c
            got = sessions[k].done("talk_read_room", {"room": c["room"], "after": None, "rows": PAGE}, None, c["person"])
            return len(json.dumps(got, separators=(",", ":")).encode())
        return call

    results = []
    try:
        po, eo = hook_end("old")
        pn, en = hook_end("new")
        results.append(paired_pass("hook end", eo, en, pairs=PAIRS, prep_old=po, prep_new=pn))
        results.append(paired_pass("a page of the room", page("old"), page("new"), pairs=100))
    finally:
        for s in sessions.values():
            s.close()
    small, large = stages[0], stages[-1]
    bad = []
    for r in results:
        k = r["name"]
        print(line(r) + f"; the stage medians (named, not judged): {staged[small][k]:.3f} s at {small} turns, {staged[large][k]:.3f} s at {large} turns", flush=True)
        if r["sizes_old"] != r["sizes_new"]:
            bad.append(f"SIZE DIFFERS: {k}: answers {sorted(r['sizes_old'])} bytes old, {sorted(r['sizes_new'])} new")
        elif r["ratio"] > BOUND:
            bad.append(f"GROWS: {k}: paired ratio {r['ratio']:.2f} ({r['old_median']:.3f} s at {large} turns, {r['new_median']:.3f} s at {small})")
    for b in bad:
        print(b)
    ratio = ", ".join(f"{r['name']} {r['ratio']:.2f} ({r['pairs']} pairs)" for r in results)
    if bad:
        print(f"talk turn plan flat: red, {len(bad)} calls over {BOUND} times or of different sizes, paired ({ratio})")
        return 1
    print(f"talk turn plan flat: green: a turn posted in an old room takes the time of one in a new room ({large} turns beside {small}, paired: {ratio}; each within {BOUND} times)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(paired_main() if OLD and NEW else main())
    except Red as e:
        print(f"talk turn plan flat: red, {e}")
        sys.exit(1)
