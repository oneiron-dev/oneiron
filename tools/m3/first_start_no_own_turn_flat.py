#!/usr/bin/env python3
"""first_start_no_own_turn_flat.py: the fill, the paired clock and the answer of tools/m3/first_start_no_own_turn_flat.sh
(row m3-first-start-reads-no-whole-room-back). Run by that script alone, with M3_OLD and M3_NEW (the two sides' folders:
company-p1.json, company-p2.json, door, seat, owner, program), M3_M2 (tools/m2), M3_HERE (tools/m3), M3_STAGES (the
turns in each room of the old side at each stage; the new side holds the first) and M3_PAIRS."""
import json, os, subprocess, sys, socket, time

M2, HERE = os.environ["M3_M2"], os.environ["M3_HERE"]
OLD, NEW = os.environ["M3_OLD"], os.environ["M3_NEW"]
STAGES = [int(x) for x in os.environ.get("M3_STAGES", "400,3000").split(",")]
PAIRS = int(os.environ.get("M3_PAIRS", "30"))
WARM = 3
BOUND = 1.5
PAGE = 64  # a page of the room: before each stage's clock both sides take one page of fresh turns of the Owner's
BEHIND = 70  # the turns after the answer: more than one page (64), so the answer stands on an older page
sys.path.insert(0, M2)
import mcp_client  # noqa: E402,F401
from mcp_client import Red  # noqa: E402
sys.path.insert(0, HERE)
from paired_pass import paired_pass, line  # noqa: E402

flat = lambda s: " ".join(str(s).split())
VOCAB = [f"{a}{b}" for a in ("lat", "mor", "sen", "vik", "dal", "rop", "tum", "gal", "fen", "kor", "bis", "nal")
         for b in ("ar", "en", "ix", "od", "ul", "ey", "is", "on", "at", "um", "or", "el", "ap", "ig", "ust", "ane", "ok", "ry", "ech", "il")]
PERSONS = {"p1": "person (a), no Complete turn in its room", "p2": "person (b), its newest Complete turn on its room's oldest page"}


def words(i, n=12):
    return " ".join(VOCAB[(i * 7919 + k * 104729) % len(VOCAB)] for k in range(n))


class Kit:
    """What the company was handed: its kit's lines, read from <folder>/.oneiron/kit.txt."""
    def __init__(self, c):
        self.c = c
        lines = open(f"{c['folder']}/.oneiron/kit.txt").read().splitlines()
        after = lambda w: lines[next(i for i, l in enumerate(lines) if l.startswith(w)) + 1]
        self.export = next(l for l in lines if l.startswith("export ONEIRON_DOOR="))
        self.hook1, self.hook2 = after("hook line 1"), after("hook line 2")

    def hook(self, line, **env):
        t0 = time.monotonic()
        p = subprocess.run(["bash", "-c", self.export + " && " + line], cwd=self.c["folder"], env={"PATH": "/usr/bin:/bin", **env},
                           capture_output=True, text=True, timeout=600)
        secs = time.monotonic() - t0
        if p.returncode or "oneiron hook:" in p.stderr:
            raise Red(f"{self.c['name']}'s kit's {line.split()[1:3]} gave exit {p.returncode} after {secs:.2f} s: {flat(p.stderr)[:240]}")
        return p.stdout, secs

    def first_start(self, tag, **view):
        """A session's FIRST hook start, a session of its own; no end. Its recall's lines (recall.txt) and its text."""
        c = self.c
        self.hook(self.hook1, TASK=f"run {tag}: where does the {c['word']} ledger stand", ONEIRON_SESSION=f"fs-{c['name']}-{tag}", **view)
        out = open(os.path.join(c["folder"], "recall.txt"), encoding="utf-8", errors="replace").read()
        return sum(1 for l in out.splitlines() if l.strip()), out


def side(folder, name):
    s = {"name": name, **{k: open(f"{folder}/{k}").read().strip() for k in ("door", "seat", "owner", "program")}}
    s["co"] = {c: json.load(open(f"{folder}/company-{c}.json")) for c in PERSONS}
    s["kit"] = {c: Kit(s["co"][c]) for c in PERSONS}
    s["filled"] = {c: 0 for c in PERSONS}
    return s


def ask(door, method, params):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(900)
        s.connect(door)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
        return json.loads(s.makefile("rb").readline())


def calls(door, items):
    got = ask(door, "calls", {"calls": items})
    answers = (got.get("result") or {}).get("answers") or []
    if len(answers) != len(items):
        raise Red(f"the door answered {len(answers)} of {len(items)} calls: {flat(json.dumps(got))[:300]}")
    for a in answers:
        if "error" in a:
            e = a["error"] if isinstance(a["error"], dict) else {}
            raise Red(f"the Owner's {items[0]['verb']} was refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")
    return [a["result"] for a in answers]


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


def fill(s, c, upto):
    """The room of company c on side s to `upto` turns of the Owner's: each on the head the one before gave."""
    co = s["co"][c]
    place = json.loads(co["place"])
    out = calls(s["door"], [{"verb": "talk.read.room", "place": place, "args": {"room": co["room"], "after": None, "rows": 1}}])[0]
    head = found(out.get("output"), "head") if isinstance(out.get("output"), dict) else None
    for j in range(s["filled"][c], upto):
        post = {"verb": "talk.turn.post", "place": place, "args": {
            "placing": {"room": co["room"], "thread": None, "head": head, "answers": None, "addressed": [], "once_for": None, "continues": None,
                        "regenerates": None, "started_session": None},
            "parts": [{"text": f"{c} turn {j}: the {co['word']} ledger page {j}: {words(j)}", "quote": None}], "end": "Complete"}}
        t = calls(s["door"], [post])[0]
        head = found(t.get("output"), "turn") or head
        s["filled"][c] += 1


def settled(door, most=600, still=5.0):
    t0, last, since = time.monotonic(), None, time.monotonic()
    while True:
        seq = (ask(door, "status", {}).get("result") or {}).get("commit")
        now = time.monotonic()
        if seq != last:
            last, since = seq, now
        elif now - since >= still or now - t0 >= most:
            return now - t0, seq
        time.sleep(0.5)


def asks(s, door, *args):
    p = subprocess.run(["bash", f"{HERE}/company_asks.sh", *args], cwd=s["co"]["p1"]["folder"], capture_output=True, text=True, timeout=300,
                       env={"PATH": "/usr/bin:/bin", "ONEIRON_PROGRAM": s["program"], "ONEIRON_DOOR": door,
                            **({"ONEIRON_AS": s["co"]["p1"]["key"]} if door == s["seat"] else {})})
    if p.returncode:
        raise Red(f"company_asks.sh {args[0]} gave exit {p.returncode}: {flat(p.stdout + p.stderr)[:300]}")
    return p.stdout


def main():
    old, new = side(OLD, "old"), side(NEW, "new")
    # Person (b): one hook start and end of p2's lead before any fill, its newest Complete turn on its room's oldest page.
    for s in (old, new):
        k = s["kit"]["p2"]
        task = "run 0: where does the birch ledger stand"
        k.hook(k.hook1, TASK=task, ONEIRON_SESSION="fs-p2-ended")
        k.hook(k.hook2, TASK=task, RESULT="birch-run-0, the ledger stands", ONEIRON_SESSION="fs-p2-ended")
    print("person (b): p2's lead's one hook start and end on both sides, before any fill: its newest Complete turn on its room's oldest page", flush=True)
    t0 = time.monotonic()
    for c in PERSONS:
        fill(new, c, STAGES[0])
    print(f"new side: fill to {STAGES[0]}: {new['filled']['p1']} and {new['filled']['p2']} turns of the Owner's in p1's and p2's rooms in {time.monotonic() - t0:.1f} s", flush=True)
    bad, results = [], []
    n_run = [0]
    for n in STAGES:
        t0 = time.monotonic()
        for c in PERSONS:
            fill(old, c, n)
        print(f"old side: fill to {n}: {old['filled']['p1']} and {old['filled']['p2']} turns of the Owner's in p1's and p2's rooms in {time.monotonic() - t0:.1f} s, one request a turn", flush=True)
        # ONE SIZE: each first start opens a turn of the person, and those crowd the newest page; so before each stage's
        # clock BOTH sides take one page of fresh turns of the Owner's, and the newest page holds the same on both.
        for s in (old, new):
            for c in PERSONS:
                fill(s, c, s["filled"][c] + PAGE)
        print(f"stage {n}: one page ({PAGE}) of fresh turns of the Owner's in each room of both sides: the old side's rooms hold {old['filled']['p1']} and "
              f"{old['filled']['p2']} of the Owner's, the new side's {new['filled']['p1']} and {new['filled']['p2']} (and each side as many opened by the starts)", flush=True)
        for s in (old, new):
            waited, seq = settled(s["door"])
            print(f"stage {n}: {s['name']} side at rest after {waited:.1f} s (its A's commit {seq} held still 5 s)", flush=True)
        for c, who in PERSONS.items():
            warm = {"old": [], "new": []}

            def start(s):
                def call(i):
                    n_run[0] += 1
                    t0 = time.monotonic()
                    lines, _ = s["kit"][c].first_start(f"{n}-{s['name']}-{n_run[0]:06d}")
                    if i < 0:
                        warm[s["name"]].append(time.monotonic() - t0)
                    return lines
                return call
            r = paired_pass(f"stage {n}: {who}: a first start", start(old), start(new), pairs=PAIRS, warm=WARM)
            r["sizes_old"], r["sizes_new"] = {f"{x} lines" if isinstance(x, int) else x for x in r["sizes_old"]}, {f"{x} lines" if isinstance(x, int) else x for x in r["sizes_new"]}
            results.append(r)
            print(line(r).replace(" bytes;", ";") + "; warm pairs (not counted: the first start after a fill reads the pages the fill wrote, once): old "
                  + ", ".join(f"{x:.3f}" for x in warm["old"]) + " s, new " + ", ".join(f"{x:.3f}" for x in warm["new"]) + " s", flush=True)
            if r["sizes_old"] != r["sizes_new"]:
                bad.append(f"SIZE DIFFERS: {r['name']}: {sorted(r['sizes_old'])} old, {sorted(r['sizes_new'])} new")
            elif r["ratio"] > BOUND:
                bad.append(f"GROWS: {who}: paired ratio {r['ratio']:.2f} at {n} turns ({r['old_median']:.3f} s at {n} turns, {r['new_median']:.3f} s at {STAGES[0]})")
    # (c) an answer on an older page than the newest, to an ask of person (a), arrives at its next first start.
    co = old["co"]["p1"]
    got = asks(old, old["seat"], "ask", co["place"], co["room"], old["owner"], "which scale rules the second column of the alder ledger")
    ask_id = next((l.split()[-1] for l in got.splitlines() if l.startswith("asked:")), None)
    if not ask_id:
        raise Red(f"the lead's ask named no turn: {flat(got)[:200]}")
    got = asks(old, old["door"], "answer", co["place"], co["room"], ask_id, "the old scale, as on page 12")
    behind = old["filled"]["p1"]
    fill(old, "p1", behind + BEHIND)
    lines, out = old["kit"]["p1"].first_start("answer", ONEIRON_REPLY_VIEW="whole")
    shown = f"the answer to your ask {ask_id}" in out
    print(f"answer: p1's lead asked (turn {ask_id[:12]}), the Owner answered ({flat(got)[:80]}), {BEHIND} turns of the Owner's followed; "
          f"the lead's next first start {'shows' if shown else 'does NOT show'} the answer ({lines} lines)", flush=True)
    if not shown:
        bad.append(f"the answer to the ask {ask_id} on an older page than the newest is not shown at the lead's first start: {flat(out)[:300]}")
    for b in bad:
        print(b)
    ratio = ", ".join(f"{r['name'].replace(': a first start', '')} {r['ratio']:.2f}" for r in results)
    if bad:
        print(f"first start no own turn flat: red, {len(bad)} of {len(results) + 1} ({ratio})")
        return 1
    print(f"first start no own turn flat: all green: a first start with no Complete turn of its own on the newest page takes the time "
          f"of one in a short room ({STAGES[-1]} turns beside {STAGES[0]}, paired, {PAIRS} pairs: {ratio}; each within {BOUND} times), "
          f"and the answer on an older page to the person's ask arrives")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Red as e:
        print(f"first start no own turn flat: red, {e}")
        sys.exit(1)
