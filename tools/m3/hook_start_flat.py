#!/usr/bin/env python3
"""hook_start_flat.py: the fill and the clock of tools/m3/hook_start_flat.sh (row m3-hook-start-flat-in-year-old-vault).
Run by that script alone, with M3_T (the scratch folder), M3_PA (the program), M3_DOOR_A (the Owner's side of A's door),
M3_M2 (tools/m2), M3_HERE (tools/m3), M3_STAGES (the turns in the room at each stage) and M3_NOTES (the notes at the
company's place at each stage: at the first stage that many of EACH kind the start lists, at the later ones that many in
all). The fill, the kit's calls, the rest and the timing are those of tools/m3/talk_turn_plan_flat.py and
tools/m3/notes_reads_flat.py, with the rest of tools/m3/verb_list_flat.sh (q115) and a session's first start (q114)."""
import json, os, socket, statistics, subprocess, sys, time

T, PA, DOOR_A, M2, HERE = (os.environ[k] for k in ("M3_T", "M3_PA", "M3_DOOR_A", "M3_M2", "M3_HERE"))
STAGES = [int(x) for x in os.environ.get("M3_STAGES", "400,3000").split(",")]
NOTES = [int(x) for x in os.environ.get("M3_NOTES", "64,3000").split(",")]
RUNS = 5
BOUND = 1.5
PAGE = 64
sys.path.insert(0, M2)
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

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


def ask(method, params):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(900)
        s.connect(DOOR_A)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
        return json.loads(s.makefile("rb").readline())


def calls(items):
    got = ask("calls", {"calls": items})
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


def note(kind, title, text, tags):
    return {"kind": kind, "title": title, "text": text, "tags": tags, "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            "source": "UserStated", "written_from": [], "origin": None}


def room_head(c):
    out = calls([{"verb": "talk.read.room", "place": json.loads(c["place"]), "args": {"room": c["room"], "after": None, "rows": 1}}])[0]
    return found(out.get("output"), "head") if isinstance(out.get("output"), dict) else None


DONE = {"turns": 0, "notes": 0, "charter": 0, "found": 0}


def fill_turns(c, upto):
    """The room to `upto` turns of the Owner's: each on the head the one before gave, one request a turn."""
    head = room_head(c)
    for j in range(DONE["turns"], upto):
        t = calls([owner_post(c, head, f"{c['name']} turn {j}: page {j} of the margin: {words(j)}")])[0]
        head = found(t.get("output"), "turn") or head
        DONE["turns"] += 1


def fill_notes(c, upto):
    """The company's place to `upto` notes of the Owner, the kinds in turn; the first CHARTERS tagged charter, the first
    FOUND carry the task's words, every one carries COMMON."""
    items = []
    for i in range(DONE["notes"], upto):
        kind = KINDS[i % len(KINDS)]
        tags = ["charter"] if i < CHARTERS else []
        task_words = f" the {c['word']} ledger stands" if i < FOUND else ""
        items.append({"verb": "notes.create", "place": json.loads(c["place"]),
                      "args": note(kind, f"{c['name']} {kind} {i}: {words(i, 3)}{task_words}", f"{c['name']} wrote {COMMON} {i}: {words(i, 17)}", tags)})
    for x in range(0, len(items), 50):
        batch = items[x:x + 50]
        calls(batch)
        for it in batch:
            DONE["notes"] += 1
            DONE["charter"] += len(it["args"]["tags"])
            DONE["found"] += int(" ledger stands" in it["args"]["title"])


def settled(most=600, still=5.0):
    """The vault at rest after a fill (q115; the wait of tools/m3/verb_list_flat.sh): A's commit number held still for
    `still` seconds; at most `most` seconds. Gives the seconds waited and the commit."""
    t0, last, since = time.monotonic(), None, time.monotonic()
    while True:
        seq = (ask("status", {}).get("result") or {}).get("commit")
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
        ("notes.list memory 64", "notes.list", {"kind": "memory", "tag": None, "about": None, "count": 64}),
        ("talk.read.room headers 64", "talk.read.room", {"room": room, "after": None, "rows": 64, "order": "NewestFirst", "limit": 0}),
        ("talk.read.room oldest 256 cut 400", "talk.read.room", {"room": room, "after": None, "rows": 256, "order": "OldestFirst", "limit": 400}),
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


def timed_parts(c, stage):
    """Each part's times (a warm-up, then RUNS) and its answer's count, through the lead's kit's MCP server."""
    s = Kit(c).session()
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


def start_and_page(kit, stage, run):
    """A session's FIRST hook start (q114: a session of its own, as a harness names one) and a page of the room."""
    c = kit.c
    session = f"hsf-{stage}-{run}-{os.getpid()}"
    task = task_of(c, stage, run)
    _, st = kit.hook(kit.hook1, TASK=task, ONEIRON_SESSION=session)
    # Hook line 1 writes the start to recall.txt in the company's folder (what goes to the lead with the task).
    out = open(os.path.join(c["folder"], "recall.txt"), encoding="utf-8", errors="replace").read()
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


def kinds_line():
    n = DONE["notes"]
    return " ".join(f"{k} {(n + len(KINDS) - 1 - j) // len(KINDS)}" for j, k in enumerate(KINDS))


def register_memory(c):
    """The kind `memory` the start lists at a first start (hook.rs MEMORY_KIND): the move-in registers plan, decision and
    result; a company that keeps memory notes registers this one too, as the Owner does here before the fill."""
    got = ask("calls", {"calls": [{"verb": "notes.kind.register", "place": json.loads(c["place"]), "args": {
        "kind": "memory", "name": "Memory", "extraction": "allowed", "level": "vault", "retention": "durable", "archive_after_days": None}}]})
    answers = (got.get("result") or {}).get("answers") or [{}]
    if "error" in answers[0] and "already" not in json.dumps(answers[0]["error"]):
        raise Red(f"notes.kind.register of the kind memory was refused: {flat(json.dumps(answers[0]['error']))[:240]}")


def main():
    c = json.load(open(f"{T}/company.json"))
    kit = Kit(c)
    register_memory(c)
    medians, pmed, first, pfirst = {}, {}, {}, {}
    for i, n in enumerate(STAGES):
        notes = NOTES[i] * len(KINDS) if i == 0 else NOTES[i]
        t0 = time.monotonic()
        fill_turns(c, n)
        tt = time.monotonic() - t0
        t0 = time.monotonic()
        fill_notes(c, max(notes, DONE["notes"]))
        nt = time.monotonic() - t0
        print(f"fill to {n}: {DONE['turns']} turns of the Owner's in the one room in {tt:.1f} s (one request a turn on the head the one before gave) "
              f"and {DONE['notes']} notes at the company's place ({kinds_line()}; "
              f"{DONE['charter']} tagged charter, {DONE['found']} with the task's words, all with '{COMMON}') in {nt:.1f} s in batches of 50, by A's door", flush=True)
        waited, seq = settled()
        print(f"stage {n}: the vault at rest after {waited:.1f} s (A's commit {seq} held still 5 s; q115)", flush=True)
        # The warm-up is the first start after the fill: the lead's newest Complete turn lies behind every turn the fill
        # posted (none at the first stage), and the start reads the room's older pages back to it for the answers to the
        # lead's asks (hook.rs older_answers). Printed by name, not counted: the joint is named in the row's hand-in.
        warm, _ = start_and_page(kit, n, 0)
        behind = DONE["turns"] - (STAGES[i - 1] if i else 0)
        rec, size = {}, {}
        for run in range(1, RUNS + 1):
            times, sizes = start_and_page(kit, n, run)
            for k, v in times.items():
                rec.setdefault(k, []).append(v)
                size.setdefault(k, []).append(sizes[k])
        medians[n] = {k: statistics.median(rec[k]) for k in CALLS}
        load = os.getloadavg()[0]
        for k in CALLS:
            back = f"the lead's newest Complete turn {behind} turns back" if i else f"no Complete turn of the lead's among the room's {behind}"
            why = f"the first start after the fill, {back}" if k == "a first hook start" else "the first after the fill"
            print(f"stage {n}: {k}: median {medians[n][k]:.3f} s of " + ", ".join(f"{x:.3f}" for x in rec[k]) + f" (warm-up {warm[k]:.3f}, {why}: not counted; host's 1-minute load {load:.1f})", flush=True)
            unit = "lines" if k == "a first hook start" else "turns"
            print(f"stage {n}: {k}: answered " + ", ".join(f"{t} {unit} in {b} bytes" for t, b in size[k]), flush=True)
        got = timed_parts(c, n)
        pmed[n] = {}
        for label, (times, counts) in got.items():
            pmed[n][label] = statistics.median(times)
            print(f"stage {n}: part {label}: median {pmed[n][label] * 1000:.1f} ms of " + ", ".join(f"{x * 1000:.1f}" for x in times) + f", answered {counts[0]} items", flush=True)
        share = pmed[n][SHARE[0]] / medians[n]["a first hook start"]
        print(f"stage {n}: the common word's find is {share * 100:.0f}% of a first start's median (printed, left to m3-find-common-word-flat-after-a-write)", flush=True)
        if i == 0:
            first = {"a page of the room": size["a page of the room"][0][0]}
            start_lines = [t for t, _ in size["a first hook start"]]
            pfirst = {label: counts[0] for label, (_, counts) in got.items() if label != SHARE[0]}
        differ = [f"{k}: {', '.join(str(t) for t, _ in size[k])} turns at {n}, {first[k]} at {STAGES[0]}" for k in first if any(t != first[k] for t, _ in size[k])]
        if i and [t for t, _ in size["a first hook start"]] != start_lines:
            differ.append(f"a first hook start: {', '.join(str(t) for t, _ in size['a first hook start'])} lines run by run at {n}, {', '.join(map(str, start_lines))} at {STAGES[0]}")
        differ += [f"part {label}: {got[label][1]} items at {n}, {pfirst[label]} at {STAGES[0]}" for label in pfirst if any(x != pfirst[label] for x in got[label][1])]
        if differ:
            print(f"hook start flat: red, answers of different sizes ({'; '.join(differ)}): a timing check compares answers of one size at every stage")
            return 1
    small, large = STAGES[0], STAGES[-1]
    for label in pmed[small]:
        a, b = pmed[small][label], pmed[large][label]
        print(f"part {label}: {a * 1000:.1f} ms at {small} turns, {b * 1000:.1f} ms at {large} turns ({b / a:.2f} times){' part grows' if b > BOUND * a else ''}")
    grows = []
    for k in CALLS:
        a, b = medians[small][k], medians[large][k]
        if b > BOUND * a:
            grows.append(f"GROWS: {k}: {a:.3f} s at {small} turns, {b:.3f} s at {large} turns ({b / a:.2f} times)")
    for g in grows:
        print(g)
    ratio = ", ".join(f"{k} {medians[small][k]:.3f} to {medians[large][k]:.3f} s ({medians[large][k] / medians[small][k]:.2f} times)" for k in CALLS)
    if grows:
        print(f"hook start flat: red, {len(grows)} calls grow past {BOUND} times ({ratio})")
        return 1
    print(f"hook start flat: green: a first start and a page of the room take the same time in a year-old vault ({small} to {large} turns in one room, "
          f"{NOTES[0]} notes of each kind to {NOTES[-1]} notes: {ratio}; each within {BOUND} times)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Red as e:
        print(f"hook start flat: red, {e}")
        sys.exit(1)
