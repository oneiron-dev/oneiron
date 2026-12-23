#!/usr/bin/env python3
"""talk_other_verbs_flat.py: the fill and the clock of tools/m3/talk_other_verbs_flat.sh (row m3-talk-other-verbs-flat-in-old-vault).
Run by that script alone, with M3_T (the scratch folder), M3_PA (the program), M3_DOOR_A (the Owner's side of A's door),
M3_M2 (tools/m2), M3_HERE (tools/m3) and M3_STAGES (the turns in the room at each stage, comma separated). One line a
stage's fill, one a call at each stage, then the last line. The fill, the kit's calls and the timing are those of
tools/m3/talk_turn_plan_flat.py (row m3-talk-turn-plan-flat-in-old-vault). THE PAIRED CLOCK (row m3-piece-5-clocks-are-paired):
with M3_OLD and M3_NEW (the two sides' folders, each with company.json and the door of its vault, standing at once), the old
side is filled through the stages (each stage's medians printed, named, not judged), the new side stays at the smallest, one
fixture is placed on each, and each call is judged by its paired ratio (tools/m3/paired_pass.py, paired_steps)."""
import json, os, shlex, socket, statistics, subprocess, sys, time

M2, HERE = os.environ["M3_M2"], os.environ["M3_HERE"]
# THE PAIRED CLOCK (row m3-piece-5-clocks-are-paired): M3_OLD and M3_NEW name the two sides' folders; without them, one vault
# in M3_T at the door M3_DOOR_A, as before.
OLD, NEW = os.environ.get("M3_OLD"), os.environ.get("M3_NEW")
T, DOOR_A = os.environ.get("M3_T"), os.environ.get("M3_DOOR_A")
PAIRS = int(os.environ.get("M3_PAIRS", "60"))
STAGES = [int(x) for x in os.environ.get("M3_STAGES", "0,2000,6000").split(",")]
RUNS = 5
BOUND = 1.5
sys.path.insert(0, M2)
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402
sys.path.insert(0, HERE)
from paired_pass import paired_steps, line  # noqa: E402

mcp_client.NEEDED = ["talk_turn_post", "talk_turn_ask_again", "talk_head_move", "talk_session_close", "talk_read_thread", "talk_read_replies",
                     "talk_read_span", "talk_read_turn_models"]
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
        s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in cfg.get("env", {}).items()] + [cfg["command"]] + cfg["args"], 600)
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


def placing(c, head, thread=None, answers=None, addressed=(), once_for=None, regenerates=None):
    return {"room": c["room"], "thread": thread, "head": head, "answers": answers, "addressed": [{"Person": p} for p in addressed],
            "once_for": once_for, "continues": None, "regenerates": regenerates, "started_session": None}


def post_args(c, head, text, quote=None, **how):
    return {"placing": placing(c, head, **how), "parts": [{"text": text, "quote": quote}], "end": "Complete"}


def owner_post(c, head, text, **how):
    return {"verb": "talk.turn.post", "place": json.loads(c["place"]), "args": post_args(c, head, text, **how)}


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
    """The vault at rest after a fill (q115; the wait of tools/m3/talk_turn_plan_flat.py): its A's commit number held still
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


def owner_turn(c, head, text, **how):
    """One post of the Owner's through A's door: its turn and its first message."""
    out = calls([owner_post(c, head, text, **how)], c.get("door"))[0]
    o = out.get("output") or {}
    return o["turn"], (o.get("messages") or [None])[0], ((out.get("receipt") or {}).get("actor") or {}).get("id")


def place_fixture(c, n):
    """The same few turns on top of the room at every stage: B on the trunk with a thread of three replies, and the ask
    A on B addressed to the lead. Texts of one length at every stage."""
    tag = f"{n:06d}"
    b, _, owner = owner_turn(c, room_head(c), f"stage {tag}: the {c['word']} ledger, where the margin notes go: {words(0, 6)}")
    tip = b
    for k in range(3):
        tip, _, _ = owner_turn(c, tip, f"stage {tag}: thread reply {k} on the {c['word']} ledger: {words(k, 5)}", thread=b)
    a, msg_a, _ = owner_turn(c, b, f"stage {tag}: ask: fold the {c['word']} ledger and say the margin: {words(7, 5)}", addressed=[c["person"]])
    return {"b": b, "a": a, "msg_a": msg_a, "owner": owner}


def size(out):
    return len(json.dumps(out, sort_keys=True, separators=(",", ":")))


WRITES = ["post an answer", "post in a thread", "post with a quote", "session.close", "post once_for", "head.move"]
REST = ["ask_again", "post a retry", "read thread", "read replies", "read span", "read turn_models"]
CALLS = WRITES + REST


def steps(s, c, fx, st, stage):
    """The calls of a run as the lead makes them through its kit, in order, each a callable of (run) that makes it once and
    gives its answer's size; st carries the tip, the head and the quoted turn from call to call."""
    room, me = c["room"], c["person"]
    tag = lambda run: f"{stage:06d}.{run:03d}"
    go = lambda tool, args: s.done(tool, args, None, me)

    def answer(run):
        out = go("talk_turn_post", post_args(c, st["tip"], f"answer {tag(run)}: the margin stands at {words(run, 4)}", thread=fx["a"], answers=fx["msg_a"], addressed=[x for x in [fx["owner"]] if x]))
        st["tip"] = out["turn"]
        return size(out)

    def in_thread(run):
        out = go("talk_turn_post", post_args(c, st["tip"], f"thread {tag(run)}: and the notes go under it {words(run, 4)}", thread=fx["a"]))
        st["tip"] = out["turn"]
        return size(out)

    def quote(run):
        out = go("talk_turn_post", post_args(c, st["head"], f"quote {tag(run)}: as asked, {words(run, 4)}", quote={"message": fx["msg_a"], "start": 0, "end": 5}))
        st["quoted"], st["head"] = out["turn"], out["head"]
        return size(out)

    def once(run):
        out = go("talk_turn_post", post_args(c, st["head"], f"once {tag(run)}: said once, {words(run, 4)}", once_for={"turn": st["quoted"], "scope": "Author"}))
        st["head"] = out["head"]
        return size(out)

    def head_move(run):
        out = go("talk_head_move", {"room": room, "from": st["head"], "to": fx["a"]})
        st["head"] = out["head"]
        return size(out)

    return {
        "post an answer": answer,
        "post in a thread": in_thread,
        "post with a quote": quote,
        "session.close": lambda run: size(go("talk_session_close", {"room": room})),
        "post once_for": once,
        "head.move": head_move,
        "ask_again": lambda run: size(go("talk_turn_ask_again", {"room": room, "ask": {"turn": st["quoted"], "how": "MakeAgain"}})),
        "post a retry": lambda run: size(go("talk_turn_post", post_args(c, fx["a"], f"retry {tag(run)}: said again, {words(run, 4)}", regenerates=st["quoted"]))),
        "read thread": lambda run: size(go("talk_read_thread", {"room": room, "thread": fx["b"], "after": None, "rows": 64})),
        "read replies": lambda run: size(go("talk_read_replies", {"room": room, "turn": fx["b"], "after": None, "rows": 64})),
        "read span": lambda run: size(go("talk_read_span", {"room": room, "after": fx["b"], "through": fx["a"], "session": None, "include_forks": False})),
        "read turn_models": lambda run: size(go("talk_read_turn_models", {"room": room, "thread": fx["b"], "after": None})),
    }


def one_run(s, c, fx, st, stage, run):
    """Each call once, as the lead makes it through its kit: its time and its answer's size."""
    times, sizes = {}, {}
    step = steps(s, c, fx, st, stage)
    for k in CALLS:
        t0 = time.monotonic()
        sizes[k] = step[k](run)
        times[k] = time.monotonic() - t0
    return times, sizes


def main():
    c = json.load(open(f"{T}/company.json"))
    medians, sizes_at = {}, {}
    for n in STAGES:
        t0 = time.monotonic()
        fill(c, n)
        secs = time.monotonic() - t0
        print(f"fill to {n}: {FILLED['turns']} turns of the Owner's in the one room in {secs:.1f} s, by A's door, one request a turn on the head the one before gave", flush=True)
        fx = place_fixture(c, n)
        st = {"tip": fx["a"], "head": fx["a"]}
        s = Kit(c).session()
        try:
            warm, _ = one_run(s, c, fx, st, n, 0)
            rec, sz = {}, {}
            for run in range(1, RUNS + 1):
                times, sizes = one_run(s, c, fx, st, n, run)
                for k in CALLS:
                    rec.setdefault(k, []).append(times[k])
                    sz.setdefault(k, set()).add(sizes[k])
        finally:
            s.close()
        medians[n] = {k: statistics.median(rec[k]) for k in CALLS}
        sizes_at[n] = {k: sz[k] for k in CALLS}
        load = os.getloadavg()[0]
        for k in CALLS:
            print(f"stage {n}: {k}: median {medians[n][k]:.3f} s of " + ", ".join(f"{x:.3f}" for x in rec[k]) + f"; answer {'/'.join(str(x) for x in sorted(sz[k]))} bytes (warm-up {warm[k]:.3f}, not counted; host's 1-minute load {load:.1f})", flush=True)
    small, large = STAGES[0], STAGES[-1]
    bad = []
    for k in CALLS:
        seen = set().union(*(sizes_at[n][k] for n in STAGES))
        if len(seen) > 1:
            bad.append(f"SIZE DIFFERS: {k}: " + ", ".join(f"{'/'.join(str(x) for x in sorted(sizes_at[n][k]))} bytes at {n} turns" for n in STAGES))
    for k in CALLS:
        a, b = medians[small][k], medians[large][k]
        if b > BOUND * a:
            bad.append(f"GROWS: {k}: {a:.3f} s at {small} turns, {b:.3f} s at {large} turns ({b / a:.2f} times)")
    for g in bad:
        print(g)
    ratio = ", ".join(f"{k} {medians[small][k]:.3f} to {medians[large][k]:.3f} s ({medians[large][k] / medians[small][k]:.2f} times)" for k in CALLS)
    if bad:
        print(f"talk other verbs flat: red, {len(bad)} calls grow past {BOUND} times or answer another size ({ratio})")
        return 1
    print(f"talk other verbs flat: green: every verb of Talk takes in an old room the time it takes in a new one ({small} to {large} turns in one room, answers of one size at every stage: {ratio}; each within {BOUND} times)")
    return 0


def side(folder):
    c = json.load(open(f"{folder}/company.json"))
    c["door"] = open(f"{folder}/door").read().strip()
    return c


def stage_runs(c, n):
    """One stage's measure as main() makes it: a fixture placed, one warm-up run, RUNS runs; each call's median and sizes."""
    fx = place_fixture(c, n)
    st = {"tip": fx["a"], "head": fx["a"]}
    s = Kit(c).session()
    try:
        warm, _ = one_run(s, c, fx, st, n, 0)
        rec, sz = {}, {}
        for run in range(1, RUNS + 1):
            times, sizes = one_run(s, c, fx, st, n, run)
            for k in CALLS:
                rec.setdefault(k, []).append(times[k])
                sz.setdefault(k, set()).add(sizes[k])
    finally:
        s.close()
    return {k: statistics.median(rec[k]) for k in CALLS}, sz


def paired_main():
    """The old side filled through the check's stages (each stage's medians printed, named, not judged), the new side at the
    smallest; both at rest; one fixture placed on each; then the runs of both sides in lockstep, each call paired, old
    against new (paired_steps), and judged by its paired ratio."""
    old, new = side(OLD), side(NEW)
    filled = {"old": {"turns": 0}, "new": {"turns": 0}}
    small, large = STAGES[0], STAGES[-1]
    t0 = time.monotonic()
    fill(new, small, filled["new"])
    print(f"new side: fill to {small} (the smallest stage): {filled['new']['turns']} turns of the Owner's in {time.monotonic() - t0:.1f} s", flush=True)
    staged = {}
    for n in STAGES:
        t0 = time.monotonic()
        fill(old, n, filled["old"])
        print(f"old side: fill to {n}: {filled['old']['turns']} turns of the Owner's in the one room in {time.monotonic() - t0:.1f} s, by its A's door, one request a turn", flush=True)
        staged[n], sz = stage_runs(old, n)
        load = os.getloadavg()[0]
        print(f"old side: stage {n} (named, not judged): " + "; ".join(f"{k} {staged[n][k]:.3f} s, {'/'.join(str(x) for x in sorted(sz[k]))} bytes" for k in CALLS)
              + f" (host's 1-minute load {load:.1f})", flush=True)
    for name, c in (("old", old), ("new", new)):
        waited, seq = settled(c["door"])
        print(f"{name} side: at rest after {waited:.1f} s (its A's commit {seq} held still 5 s: the fill's carriage to its second replica done)", flush=True)
    fx = {"old": place_fixture(old, large), "new": place_fixture(new, small)}
    st = {k: {"tip": fx[k]["a"], "head": fx[k]["a"]} for k in fx}
    print(f"the fixture placed on both sides (a trunk turn with a thread of three replies and an ask on it; old at {large} turns, new at {small})", flush=True)
    sessions = {"old": Kit(old).session(), "new": Kit(new).session()}
    try:
        step = {"old": steps(sessions["old"], old, fx["old"], st["old"], large), "new": steps(sessions["new"], new, fx["new"], st["new"], small)}
        results = paired_steps(CALLS, lambda i, k: step["old"][k](i + 100), lambda i, k: step["new"][k](i + 100), pairs=PAIRS)
    finally:
        for s in sessions.values():
            s.close()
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
    ratio = ", ".join(f"{r['name']} {r['ratio']:.2f}" for r in results)
    if bad:
        print(f"talk other verbs flat: red, {len(bad)} calls over {BOUND} times or answer another size, paired ({PAIRS} pairs: {ratio})")
        return 1
    print(f"talk other verbs flat: green: every verb of Talk takes in an old room the time it takes in a new one ({large} turns beside {small}, paired, {PAIRS} pairs a call, answers of one size on both sides: {ratio}; each within {BOUND} times)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(paired_main() if OLD and NEW else main())
    except Red as e:
        print(f"talk other verbs flat: red, {e}")
        sys.exit(1)
