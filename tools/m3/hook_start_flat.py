#!/usr/bin/env python3
"""hook_start_flat.py: the fill and the clock of tools/m3/hook_start_flat.sh (row m3-hook-start-flat-in-year-old-vault).
Run by that script alone, with M3_OLD and M3_NEW (the two sides' folders: company.json and the door of each vault, standing
at once), M3_M2 (tools/m2), M3_HERE (tools/m3), M3_STAGES (the turns in the room at each stage), M3_NOTES (the notes at the
company's place at each stage: at the first stage that many of EACH kind the start lists, at the later ones that many in
all) and M3_PAIRS. The fill, the kit's calls, the rest and the timing are those of tools/m3/talk_turn_plan_flat.py and
tools/m3/notes_reads_flat.py, with the rest of tools/m3/verb_list_flat.sh (q115) and a session's first start (q114).
THE PAIRED CLOCK (row m3-hook-start-flat-clock-is-paired, as m3-piece-5-clocks-are-paired did for talk_turn_plan_flat):
the old side is filled through the stages, the new side stays at the smallest; at each stage both sides make the stage
clock's runs (each side's medians printed, named, not judged; both sides' state goes on alike), and then EVERY clocked
call is made in both, pair after pair (tools/m3/paired_pass.py), and judged by the median of its paired ratios.
THE OWNER'S WORDS STAND FIRST (row m3-opening-puts-owner-words-first): a start shows before all else what the Owner said to the
lead since its last turn. So the fill's turns are not said to the lead (fill_turns), and before EVERY start, outside the clock,
the Owner says one word to it (owner_says): a start owes that one word at every stage, and shows it first (words_first)."""
import json, os, socket, statistics, subprocess, sys, time

M2, HERE = os.environ["M3_M2"], os.environ["M3_HERE"]
OLD, NEW = os.environ["M3_OLD"], os.environ["M3_NEW"]
STAGES = [int(x) for x in os.environ.get("M3_STAGES", "400,3000").split(",")]
NOTES = [int(x) for x in os.environ.get("M3_NOTES", "64,3000").split(",")]
# Pairs a call: a first hook start and a page of the room (each the first of its own session, as the stage clock made
# them) M3_PAIRS; each part of the start, made in one session a side as the stage clock made them, READ_PAIRS.
PAIRS = int(os.environ.get("M3_PAIRS", "60"))
READ_PAIRS = 100
RUNS = 5
BOUND = 1.5
PAGE = 64
sys.path.insert(0, M2)
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402
sys.path.insert(0, HERE)
from paired_pass import paired_pass, paired_steps  # noqa: E402

mcp_client.NEEDED = ["talk_read_room", "notes_find"]
flat = lambda s: " ".join(str(s).split())
VOCAB = [f"{a}{b}" for a in ("lat", "mor", "sen", "vik", "dal", "rop", "tum", "gal", "fen", "kor", "bis", "nal")
         for b in ("ar", "en", "ix", "od", "ul", "ey", "is", "on", "at", "um", "or", "el", "ap", "ig", "ust", "ane", "ok", "ry", "ech", "il")]
# The kinds the start lists (hosts/node/src/hook.rs: PLAN_KIND, NEWEST_KINDS, MEMORY_KIND), and the charter's tag.
KINDS = ["plan", "decision", "result", "memory"]
CHARTERS = 4
# The task's words stand in a FIXED set of notes, written at the first stage (so the find answers the same at both);
# COMMON stands in every note: its find is the row m3-find-common-word-flat-after-a-write's, printed and not bounded.
FOUND = 16
COMMON = "folio"
# The first line of the Owner's words in a start (hosts/node/src/hook/owner_words.rs HEAD), and how the lines of the start's own
# map begin, the only ones that stand before it: what was not read, and a long start's head (hook.rs PARTIAL, START_HEAD, START_PART).
WORDS = "Owner's words since your last turn:"
MAP = ("partial: ", "the start in parts: ", "start part ")
# The turns the part that reads the room's oldest asks for: 256, and never more than the smallest stage fills. A room of fewer
# turns answers with all it holds, so at small stages (M3_STAGES=64,128) its answer would grow with the stage, and that is no
# clock of one size; at the default stages it asks for 256.
OLDEST = min(256, STAGES[0])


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
        s = Session(["env", "-i", "PATH=/usr/bin:/bin"] + [f"{k}={v}" for k, v in cfg.get("env", {}).items()] + [cfg["command"]] + cfg["args"], 60)
        mcp_client.opened(s, "A")
        return s


def words(i, n=12):
    return " ".join(VOCAB[(i * 7919 + k * 104729) % len(VOCAB)] for k in range(n))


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


def owner_post(c, head, text, to):
    """A turn of the Owner's in the company's room, addressed to the person `to`."""
    return {"verb": "talk.turn.post", "place": json.loads(c["place"]), "args": {
        "placing": {"room": c["room"], "thread": None, "head": head, "answers": None, "addressed": [{"Person": to}], "once_for": None, "continues": None,
                    "regenerates": None, "started_session": None},
        "parts": [{"text": text, "quote": None}], "end": "Complete"}}


def note(kind, title, text, tags):
    return {"kind": kind, "title": title, "text": text, "tags": tags, "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            "source": "UserStated", "written_from": [], "origin": None}


class Side:
    """One of the two vaults that stand at once: its company (company.json), its A's door, the lead's kit, what was filled."""
    def __init__(self, folder, name):
        self.name = name
        self.c = json.load(open(f"{folder}/company.json"))
        self.door = open(f"{folder}/door").read().strip()
        self.kit = Kit(self.c)
        self.owner = (ask(self.door, "status", {}).get("result") or {}).get("first_person")
        if not self.owner:
            raise Red(f"the {name} side's door names no Owner in its status")
        self.done = {"turns": 0, "notes": 0, "charter": 0, "found": 0, "words": 0}


def room_head(sd):
    c = sd.c
    out = calls(sd.door, [{"verb": "talk.read.room", "place": json.loads(c["place"]), "args": {"room": c["room"], "after": None, "rows": 1}}])[0]
    return found(out.get("output"), "head") if isinstance(out.get("output"), dict) else None


def fill_turns(sd, upto):
    """The room to `upto` turns of the Owner's: each on the head the one before gave, one request a turn."""
    c, done = sd.c, sd.done
    head = room_head(sd)
    for j in range(done["turns"], upto):
        # ADDRESSED TO THE OWNER HIMSELF (row m3-opening-puts-owner-words-first): a turn of his addressed to the lead, or to nobody,
        # is his word to the lead, and a start shows every such word first until a turn of the lead's has ended. The fill's
        # turns are the room's age and no words to the lead: said to it they would swell its start with the stage.
        t = calls(sd.door, [owner_post(c, head, f"{c['name']} turn {j}: page {j} of the margin: {words(j)}", sd.owner)])[0]
        head = found(t.get("output"), "turn") or head
        done["turns"] += 1


def owner_says(sd):
    """The Owner says one word to the lead: the one the lead's next start owes it, for the start before showed the last one and
    its turn has ended. It holds none of the task's words, so no other part of the start finds it. Gives its text."""
    c, done = sd.c, sd.done
    said = f"{c['name']} word {done['words']}: {words(done['words'], 5)}"
    calls(sd.door, [owner_post(c, room_head(sd), said, c["person"])])
    done["words"] += 1
    return said


def words_first(sd, out, said):
    """THE OWNER'S WORDS STAND FIRST (row m3-opening-puts-owner-words-first): the start `out` shows the word he `said` before all but
    its own map, whole, once, and no other word of his. Else red."""
    lines = out.splitlines()
    first = next((i for i, l in enumerate(lines) if not l.startswith(MAP)), len(lines))
    head, turn, text, after = (lines[first:] + [""] * 4)[:4]
    if not (head == WORDS and turn.startswith("- turn ") and text == f"  | {said}" and not after.startswith(("- turn ", "  | ", "- still owed "))
            and lines.count(WORDS) == 1 and out.count(said) == 1):
        raise Red(f"a start on the {sd.name} side does not show the Owner's one word to the lead ({said}) first: {flat(out)[:400]}")


def fill_notes(sd, upto):
    """The company's place to `upto` notes of the Owner, the kinds in turn; the first CHARTERS tagged charter, the first
    FOUND carry the task's words, every one carries COMMON."""
    c, done = sd.c, sd.done
    items = []
    for i in range(done["notes"], upto):
        kind = KINDS[i % len(KINDS)]
        tags = ["charter"] if i < CHARTERS else []
        task_words = f" the {c['word']} ledger stands" if i < FOUND else ""
        items.append({"verb": "notes.create", "place": json.loads(c["place"]),
                      "args": note(kind, f"{c['name']} {kind} {i}: {words(i, 3)}{task_words}", f"{c['name']} wrote {COMMON} {i}: {words(i, 17)}", tags)})
    for x in range(0, len(items), 50):
        batch = items[x:x + 50]
        calls(sd.door, batch)
        for it in batch:
            done["notes"] += 1
            done["charter"] += len(it["args"]["tags"])
            done["found"] += int(" ledger stands" in it["args"]["title"])


def settled(door, most=600, still=5.0):
    """The vault at rest after a fill (q115; the wait of tools/m3/verb_list_flat.sh): its A's commit number held still for
    `still` seconds (the carriage to its second replica done); at most `most` seconds. Gives the seconds waited and the commit."""
    t0, last, since = time.monotonic(), None, time.monotonic()
    while True:
        seq = (ask(door, "status", {}).get("result") or {}).get("commit")
        now = time.monotonic()
        if seq != last:
            last, since = seq, now
        elif now - since >= still or now - t0 >= most:
            return now - t0, seq
        time.sleep(0.5)


def task_of(c, stage, run):
    return f"run {stage * 10 + run}: where does the {c['word']} ledger stand"


def parts(c):
    """The reads a session's first hook start makes at the door (hosts/node/src/hook.rs start), as it makes them."""
    room = c["room"]
    return [
        ("notes.find of the task's words", "notes.find", {"words": f"where does the {c['word']} ledger stand", "kind": None, "count": 35}),
        ("notes.list plan", "notes.list", {"kind": "plan", "tag": None, "about": None, "count": 16}),
        ("notes.list decision", "notes.list", {"kind": "decision", "tag": None, "about": None, "count": 16}),
        ("notes.list result", "notes.list", {"kind": "result", "tag": None, "about": None, "count": 16}),
        ("notes.list charter", "notes.list", {"kind": None, "tag": "charter", "about": None, "count": 4}),
        ("notes.list charter unbounded", "notes.list", {"kind": None, "tag": "charter", "about": None, "count": None}),
        ("notes.list memory 64", "notes.list", {"kind": "memory", "tag": None, "about": None, "count": 64}),
        ("talk.read.room headers 64", "talk.read.room", {"room": room, "after": None, "rows": 64, "order": "NewestFirst", "limit": 0}),
        (f"talk.read.room oldest {OLDEST} cut 400", "talk.read.room", {"room": room, "after": None, "rows": OLDEST, "order": "OldestFirst", "limit": 400}),
        ("talk.read.room newest 64 cut 4096 (the words' scoring)", "talk.read.room", {"room": room, "after": None, "rows": 64, "order": "NewestFirst", "limit": 4096}),
        ("checkin.open_asks", "checkin.open_asks", None),
    ]


SHARE = ("notes.find of a word in every note (m3-find-common-word-flat-after-a-write's share; not bounded)", "notes.find",
         {"words": COMMON, "kind": None, "count": 35})


def count_of(out):
    """An answer's count of items: the length of its first list (hits, notes, turns, asks)."""
    if isinstance(out, list):
        return len(out)
    if isinstance(out, dict):
        known = [len(out[k]) for k in ("hits", "notes", "turns", "turn_headers", "asks", "open") if isinstance(out.get(k), list)]
        if known:
            return max(known)
        for v in out.values():
            if isinstance(v, list):
                return len(v)
    return 0


def timed_parts(sd, stage):
    """Each part's times (a warm-up, then RUNS) and its answer's count, through the lead's kit's MCP server."""
    c = sd.c
    s = sd.kit.session()
    got = {}
    try:
        for label, verb, args in parts(c) + [SHARE]:
            times, counts = [], []
            for k in range(RUNS + 1):
                t0 = time.monotonic()
                out = s.done(verb, args, None, c["person"])
                secs = time.monotonic() - t0
                if k:
                    times.append(secs)
                    counts.append(count_of(out))
            got[label] = (times, counts)
    finally:
        s.close()
    return got


def start_and_page(sd, stage, run):
    """A session's FIRST hook start (q114: a session of its own, as a harness names one), which shows first the one word the
    Owner said just before it, and a page of the room."""
    kit, c = sd.kit, sd.c
    session = f"hsf-{stage}-{run}-{os.getpid()}"
    task = task_of(c, stage, run)
    said = owner_says(sd)
    _, st = kit.hook(kit.hook1, TASK=task, ONEIRON_SESSION=session)
    # Hook line 1 writes the start to recall.txt in the company's folder (what goes to the lead with the task).
    out = open(os.path.join(c["folder"], "recall.txt"), encoding="utf-8", errors="replace").read()
    words_first(sd, out, said)
    s = kit.session()
    try:
        t0 = time.monotonic()
        page = s.done("talk_read_room", {"room": c["room"], "after": None, "rows": PAGE}, None, c["person"])
        rp = time.monotonic() - t0
        if not isinstance(page.get("turns"), list):
            raise Red(f"the page of the room at {stage} turns has no turns: {flat(json.dumps(page))[:200]}")
    finally:
        s.close()
    kit.hook(kit.hook2, TASK=task, RESULT=f"{c['word']}-run-{stage * 10 + run}, the ledger stands", ONEIRON_SESSION=session)
    sizes = {"a first hook start": (sum(1 for l in out.splitlines() if l.strip()), len(out.encode())),
             "a page of the room": (len(page["turns"]), len(json.dumps(page, separators=(",", ":")).encode()))}
    return {"a first hook start": st, "a page of the room": rp}, sizes


CALLS = ["a first hook start", "a page of the room"]


def kinds_line(sd):
    n = sd.done["notes"]
    return " ".join(f"{k} {(n + len(KINDS) - 1 - j) // len(KINDS)}" for j, k in enumerate(KINDS))


def register_memory(sd):
    """The kind `memory` the start lists at a first start (hook.rs MEMORY_KIND): the move-in registers plan, decision and
    result; a company that keeps memory notes registers this one too, as the Owner does here before the fill."""
    c = sd.c
    got = ask(sd.door, "calls", {"calls": [{"verb": "notes.kind.register", "place": json.loads(c["place"]), "args": {
        "kind": "memory", "name": "Memory", "extraction": "allowed", "level": "vault", "retention": "durable", "archive_after_days": None}}]})
    answers = (got.get("result") or {}).get("answers") or [{}]
    if "error" in answers[0] and "already" not in json.dumps(answers[0]["error"]):
        raise Red(f"notes.kind.register of the kind memory was refused: {flat(json.dumps(answers[0]['error']))[:240]}")


def fill(sd, i, n):
    """The side to stage i: n turns in its room, and its notes (at the first stage NOTES[0] of each kind, later NOTES[i])."""
    notes = NOTES[i] * len(KINDS) if i == 0 else NOTES[i]
    t0 = time.monotonic()
    fill_turns(sd, n)
    tt = time.monotonic() - t0
    t0 = time.monotonic()
    fill_notes(sd, max(notes, sd.done["notes"]))
    nt = time.monotonic() - t0
    d = sd.done
    print(f"{sd.name} side: fill to {n}: {d['turns']} turns of the Owner's in the one room in {tt:.1f} s (one request a turn on the head the one before gave) "
          f"and {d['notes']} notes at the company's place ({kinds_line(sd)}; "
          f"{d['charter']} tagged charter, {d['found']} with the task's words, all with '{COMMON}') in {nt:.1f} s in batches of 50, by its A's door", flush=True)


def stage_clock(sd, n, behind, first_stage, at=None):
    """The stage clock's runs of one side at stage n (a warm-up, then RUNS; each side's state goes on alike): its medians
    printed, named, NOT judged. `at`: the turns the side holds when it is not filled to n (the new side). `behind`: the
    turns the fill posted since the lead's last start (None: the side was not filled again). Gives the medians, the sizes
    (count, bytes) of each call run by run, and the parts' counts."""
    at = at or n
    warm, _ = start_and_page(sd, n, 0)
    rec, size = {}, {}
    for run in range(1, RUNS + 1):
        times, sizes = start_and_page(sd, n, run)
        for k, v in times.items():
            rec.setdefault(k, []).append(v)
            size.setdefault(k, []).append(sizes[k])
    med = {k: statistics.median(rec[k]) for k in CALLS}
    load = os.getloadavg()[0]
    for k in CALLS:
        back = f"the lead's newest Complete turn {behind} turns of the fill back" if not first_stage else f"no Complete turn of the lead's among the fill's {behind}"
        why = f"the first start after the fill, {back}" if k == "a first hook start" else "the first after the fill"
        if behind is None:
            why = "the first of the stage, the side not filled again"
        print(f"{sd.name} side: stage {n} (at {at} turns; stage clock, named, not judged): {k}: median {med[k]:.3f} s of " + ", ".join(f"{x:.3f}" for x in rec[k])
              + f" (warm-up {warm[k]:.3f}, {why}: not counted; host's 1-minute load {load:.1f})", flush=True)
        unit = "lines" if k == "a first hook start" else "turns"
        print(f"{sd.name} side: stage {n} (at {at} turns): {k}: answered " + ", ".join(f"{t} {unit} in {b} bytes" for t, b in size[k]), flush=True)
    got = timed_parts(sd, n)
    for label, (times, counts) in got.items():
        print(f"{sd.name} side: stage {n} (at {at} turns; stage clock, named, not judged): part {label}: median {statistics.median(times) * 1000:.1f} ms of "
              + ", ".join(f"{x * 1000:.1f}" for x in times) + f", answered {counts[0]} items", flush=True)
    return med, size, {label: counts for label, (_, counts) in got.items()}


def runs(sd, n):
    """The stage clock's run of side sd, made pair after pair: a session's FIRST hook start (a session of its own, q114),
    then a page of the room as the first tool call of a session of the kit's MCP server of its own, while the start's turn
    stands open; the session closed and the turn ended by hook line 2 before the side's next start. What is not clocked
    (the session's opening; the close and the end of the run before; the Owner's one word to the lead, which the start must
    show first) is made in the prep, outside the clock, as the stage clock made it outside its clock. The start gives its
    recall's count of lines, the page its count of turns (one size: the same on both sides). Gives prep, call and finish
    (the last run's close and end)."""
    kit, c = sd.kit, sd.c
    held = {}

    def finish():
        if held.get("s"):
            held.pop("s").close()
        if held.get("task"):
            task, session, run = held.pop("task"), held.pop("session"), held.pop("run")
            kit.hook(kit.hook2, TASK=task, RESULT=f"{c['word']}-run-{n * 10 + run}, the ledger stands", ONEIRON_SESSION=session)

    def prep(i, k):
        if k == CALLS[0]:
            finish()
            held["said"] = owner_says(sd)
        else:
            held["s"] = kit.session()

    def call(i, k):
        if k == CALLS[0]:
            run = 100 + i
            task, session = task_of(c, n, run), f"hsf-{n}-{run}-{os.getpid()}"
            kit.hook(kit.hook1, TASK=task, ONEIRON_SESSION=session)
            held.update(task=task, session=session, run=run)
            out = open(os.path.join(c["folder"], "recall.txt"), encoding="utf-8", errors="replace").read()
            words_first(sd, out, held["said"])
            return sum(1 for l in out.splitlines() if l.strip())
        page = held["s"].done("talk_read_room", {"room": c["room"], "after": None, "rows": PAGE}, None, c["person"])
        if not isinstance(page.get("turns"), list):
            raise Red(f"the page of the room on the {sd.name} side has no turns: {flat(json.dumps(page))[:200]}")
        return len(page["turns"])
    return prep, call, finish


def part_calls(sd, session, verb, args):
    """One part of the start of side sd, made in that side's one session of the kit's MCP server. Gives its count of items."""
    return lambda i: count_of(session.done(verb, args, None, sd.c["person"]))


def say(r, unit, n, small):
    """The one line of a paired result: both sides' medians, the paired ratio, the pairs, the answers' sizes, the load."""
    sz = lambda x: "/".join(str(v) for v in sorted(x))
    return (f"stage {n}: {r['name']}: old {r['old_median']:.4f} s at {n} turns, new {r['new_median']:.4f} s at {small}, paired ratio {r['ratio']:.2f} "
            f"({r['pairs']} pairs; answers {sz(r['sizes_old'])} and {sz(r['sizes_new'])} {unit}; host's 1-minute load {r['load'][0]:.1f} to {r['load'][1]:.1f})")


def paired_at(old, new, n, small):
    """EVERY clocked call of the check, paired, old side (at stage n) against new (at the smallest): a first hook start and a
    page of the room (PAIRS pairs), each part of the start and the common word's share (READ_PAIRS pairs)."""
    out = {}
    po, co, fo = runs(old, n)
    pn, cn, fn = runs(new, n)
    try:
        for r in paired_steps(CALLS, co, cn, pairs=PAIRS, warm=3, prep_old=po, prep_new=pn):
            out[r["name"]] = r
            print(say(r, "lines" if r["name"] == CALLS[0] else "turns", n, small), flush=True)
    finally:
        fo(), fn()
    s_old, s_new = old.kit.session(), new.kit.session()
    try:
        for label, verb, args in parts(old.c) + [SHARE]:
            args_new = [a for (l, _, a) in parts(new.c) + [SHARE] if l == label][0]
            r = paired_pass(f"part {label}", part_calls(old, s_old, verb, args), part_calls(new, s_new, verb, args_new), pairs=READ_PAIRS)
            out[label] = r
            grows = " part grows" if label != SHARE[0] and r["ratio"] > BOUND else ""
            print(say(r, "items", n, small) + grows, flush=True)
    finally:
        s_old.close(), s_new.close()
    return out


def main():
    old, new = Side(OLD, "old"), Side(NEW, "new")
    for sd in (old, new):
        register_memory(sd)
    small, large = STAGES[0], STAGES[-1]
    fill(new, 0, small)
    bad, judged, first = [], {}, {}
    for i, n in enumerate(STAGES):
        fill(old, i, n)
        # ONE SIZE ON BOTH SIDES: when this clock was paired, a first start's recall grew one line a run of the lead's (9 to 13
        # lines, then 13), and in the stage clock the old side's fill set it back to 9 at the later stage (the lead's turns
        # off the newest page). So at a later stage the new side takes ONE page (64) of fresh turns of the Owner's too (and
        # the old side when its fill gave fewer), and both sides' newest pages hold the same before the clock. (At row
        # m3-grades-match-owner-words-first-opening: 10 lines in every run at every stage, 3 of them the Owner's one word.)
        if i:
            t0 = time.monotonic()
            fresh = [sd for sd in (old, new) if sd is new or n - STAGES[i - 1] < PAGE]
            for sd in fresh:
                fill_turns(sd, sd.done["turns"] + PAGE)
            print(f"stage {n}: one page ({PAGE}) of fresh turns of the Owner's on the {' and '.join(sd.name for sd in fresh)} side in {time.monotonic() - t0:.1f} s: "
                  f"the old side's room holds {old.done['turns']} of the Owner's, the new side's {new.done['turns']} "
                  f"(each as many of the lead's runs, and before each run one word of his to the lead)", flush=True)
        for sd in (old, new):
            waited, seq = settled(sd.door)
            print(f"stage {n}: the {sd.name} side at rest after {waited:.1f} s (its A's commit {seq} held still 5 s; q115)", flush=True)
        # The stage clock's runs on BOTH sides (the new side's at the smallest stage: the load's share, named), so that both
        # sides' rooms take the same runs; the warm-up is the first start after the fill (hook.rs older_answers), named.
        behind = old.done["turns"] - (STAGES[i - 1] if i else 0)
        med, size, pcounts = stage_clock(old, n, behind, i == 0)
        stage_clock(new, n, new.done["turns"] if i == 0 else None, i == 0, at=small)
        # ONE SIZE AT EVERY STAGE, on the old side as before: its counts at a later stage against its first stage's.
        if i == 0:
            first = {"page": size["a page of the room"][0][0], "start": [t for t, _ in size["a first hook start"]],
                     "parts": {label: counts[0] for label, counts in pcounts.items() if label != SHARE[0]}}
        else:
            differ = [f"a page of the room: {', '.join(str(t) for t, _ in size['a page of the room'])} turns at {n}, {first['page']} at {small}"] \
                if any(t != first["page"] for t, _ in size["a page of the room"]) else []
            if [t for t, _ in size["a first hook start"]] != first["start"]:
                differ.append(f"a first hook start: {', '.join(str(t) for t, _ in size['a first hook start'])} lines run by run at {n}, {', '.join(map(str, first['start']))} at {small}")
            differ += [f"part {label}: {pcounts[label]} items at {n}, {first['parts'][label]} at {small}" for label in first["parts"] if any(x != first["parts"][label] for x in pcounts[label])]
            if differ:
                print(f"hook start flat: red, answers of different sizes ({'; '.join(differ)}): a timing check compares answers of one size at every stage")
                return 1
        got = paired_at(old, new, n, small)
        share = got[SHARE[0]]["old_median"] / got["a first hook start"]["old_median"]
        print(f"stage {n}: the common word's find is {share * 100:.0f}% of a first start's median on the old side (printed, left to m3-find-common-word-flat-after-a-write)", flush=True)
        for label, r in got.items():
            if r["sizes_old"] != r["sizes_new"] and label != SHARE[0]:
                bad.append(f"SIZE DIFFERS: stage {n}: {r['name']}: answers {sorted(r['sizes_old'])} old, {sorted(r['sizes_new'])} new")
        for k in CALLS:
            judged[(n, k)] = got[k]
            if got[k]["ratio"] > BOUND and got[k]["sizes_old"] == got[k]["sizes_new"]:
                bad.append(f"GROWS: {k}: paired ratio {got[k]['ratio']:.2f} at {n} turns ({got[k]['old_median']:.3f} s at {n} turns, {got[k]['new_median']:.3f} s at {small})")
        if i == len(STAGES) - 1:
            for label, r in got.items():
                if label not in CALLS:
                    print(f"part {label}: paired ratio {r['ratio']:.2f} ({r['old_median'] * 1000:.1f} ms at {large} turns, {r['new_median'] * 1000:.1f} ms at {small})"
                          f"{' part grows' if label != SHARE[0] and r['ratio'] > BOUND else ''}")
    for b in bad:
        print(b)
    ratio = ", ".join(f"{k} {r['ratio']:.2f} at {n}" for (n, k), r in judged.items())
    if bad:
        print(f"hook start flat: red, {len(bad)} calls over {BOUND} times or of different sizes, paired ({PAIRS} pairs: {ratio})")
        return 1
    print(f"hook start flat: green: a first start and a page of the room take the same time in a year-old vault ({large} turns beside {small} in one room, "
          f"{NOTES[-1]} notes beside {NOTES[0]} of each kind, paired, {PAIRS} pairs a call: {ratio}; each within {BOUND} times)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Red as e:
        print(f"hook start flat: red, {e}")
        sys.exit(1)
