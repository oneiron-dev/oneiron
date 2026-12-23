#!/usr/bin/env python3
"""write_flat_in_old_vault.py: the fill and the paired clock of tools/m3/write_flat_in_old_vault.sh (row
m3-write-flat-in-old-vault). Run by that script alone, with M3_OLD and M3_NEW (the two sides' folders: company.json, the
door, A's data folder and A's process of each vault, standing at once), M3_M2 (tools/m2), M3_HERE (tools/m3), M3_ACTS
(the old side's acts) and M3_PAIRS. The fill's mix is the year-old check's (tools/m3/year_old_vault.py); the pairs are
tools/m3/paired_pass.py's paired_steps. One line a 2000 acts of the fill, one a write, then the last line."""
import json, os, socket, statistics, subprocess, sys, threading, time

M2, HERE = os.environ["M3_M2"], os.environ["M3_HERE"]
OLD, NEW = os.environ["M3_OLD"], os.environ["M3_NEW"]
ACTS = int(os.environ.get("M3_ACTS", "20000"))
PAIRS = int(os.environ.get("M3_PAIRS", "60"))
SLICE = 2000
SMALL_TURNS, SMALL_NOTES = 400, 64
BOUND = 1.5
RSS_LINE = 10 * 1024 ** 3
sys.path.insert(0, M2)
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402
sys.path.insert(0, HERE)
from paired_pass import paired_steps  # noqa: E402

mcp_client.NEEDED = ["talk_turn_post"]
flat = lambda s: " ".join(str(s).split())
VOCAB = [f"{a}{b}" for a in ("lat", "mor", "sen", "vik", "dal", "rop", "tum", "gal", "fen", "kor", "bis", "nal")
         for b in ("ar", "en", "ix", "od", "ul", "ey", "is", "on", "at", "um", "or", "el", "ap", "ig", "ust", "ane", "ok", "ry", "ech", "il")]


def words(i, n=12):
    return " ".join(VOCAB[(i * 7919 + k * 104729) % len(VOCAB)] for k in range(n))


class Side:
    """One standing vault: its company, the Owner's side of A's door, A's data folder and A's vault process."""
    def __init__(self, name, folder):
        self.name = name
        self.c = json.load(open(f"{folder}/company.json"))
        self.door = open(f"{folder}/door").read().strip()
        self.data = open(f"{folder}/data").read().strip()
        self.pid = int(open(f"{folder}/pid").read().strip())
        self.place = json.loads(self.c["place"])
        lines = open(f"{self.c['folder']}/.oneiron/kit.txt").read().splitlines()
        after = lambda w: lines[next(i for i, l in enumerate(lines) if l.startswith(w)) + 1]
        self.config = json.loads(after("MCP config (Claude Code"))["mcpServers"]["oneiron"]
        self.kit_ask = json.loads(lines[-1])["args"]
        self.head = None
        self.s = None
        self.done = {"turns": 0, "posts": 0, "notes": 0, "held": 0}
        self.longest = (0.0, "none")

    def session(self):
        cfg = self.config
        s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in cfg.get("env", {}).items()] + [cfg["command"]] + cfg["args"], 60)
        mcp_client.opened(s, "A")
        return s

    def ask(self, method, params):
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(900)
            s.connect(self.door)
            s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
            return json.loads(s.makefile("rb").readline())

    def calls(self, items):
        got = self.ask("calls", {"calls": items})
        answers = (got.get("result") or {}).get("answers") or []
        if len(answers) != len(items):
            raise Red(f"the {self.name} side's door answered {len(answers)} of {len(items)} calls: {flat(json.dumps(got))[:300]}")
        out = []
        for a in answers:
            if "error" in a:
                e = a["error"] if isinstance(a["error"], dict) else {}
                raise Red(f"the {self.name} side's {items[0]['verb']} was refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")
            out.append(a["result"])
        return out

    def call(self, verb, args):
        return self.calls([{"verb": verb, "place": self.place, "args": args}])[0]

    def data_bytes(self):
        total = 0
        for root, _, files in os.walk(self.data):
            for f in files:
                try:
                    total += os.lstat(os.path.join(root, f)).st_size
                except OSError:
                    pass
        return total

    def rss(self, field="VmRSS:"):
        try:
            for l in open(f"/proc/{self.pid}/status"):
                if l.startswith(field):
                    return int(l.split()[1]) * 1024
        except OSError:
            pass
        return 0

    def peak(self):
        """The process's RSS peak so far (VmHWM): a compaction's buffer shows here though it is gone at the slice's end."""
        return self.rss("VmHWM:")

    def timed(self, what, f):
        """One write of the fill, timed: the longest of the slice is printed (one compaction's stall shows there)."""
        t0 = time.monotonic()
        out = f()
        secs = time.monotonic() - t0
        if secs > self.longest[0]:
            self.longest = (secs, what)
        return out

    def room_head(self):
        out = self.call("talk.read.room", {"room": self.c["room"], "after": None, "rows": None})
        return found(out.get("output"), "head") if isinstance(out.get("output"), dict) else None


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


def note(kind, title, text, held=False):
    return {"kind": kind, "title": title, "text": text, "tags": [], "about": [],
            "overrides": {"extraction": None, "level": "writer_only" if held else None, "retention": None, "archive_after_days": None},
            "source": "UserStated", "written_from": [], "origin": None}


def owner_post(side, head, text):
    return {"verb": "talk.turn.post", "place": side.place, "args": {
        "placing": {"room": side.c["room"], "thread": None, "head": head, "answers": None, "addressed": [], "once_for": None, "continues": None,
                    "regenerates": None, "started_session": None},
        "parts": [{"text": text, "quote": None}], "end": "Complete"}}


def lead_post(side, head, text):
    a = json.loads(json.dumps(side.kit_ask).replace('"HEAD"', json.dumps(head)).replace("QUESTION", text))
    a["placing"]["room"] = side.c["room"]
    return a


def size(out):
    return len(json.dumps(out, sort_keys=True, separators=(",", ":")))


def turn(side, text):
    out = side.timed("a turn", lambda: side.calls([owner_post(side, side.head, text)])[0])
    side.head = found(out.get("output"), "turn") or side.head
    side.done["turns"] += 1
    return out


def post(side, text):
    out = side.timed("a post", lambda: side.s.done("talk_turn_post", lead_post(side, side.head, text), None, side.c["person"]))
    side.head = out.get("turn") or side.head
    side.done["posts"] += 1
    return out


def fill(side, turns, posts, notes, held, base):
    """Turns and posts in one room (one thread: each on the head the one before gave), notes and held notes by the door in
    batches of 50 beside them (a thread of their own), as the year-old check fills."""
    why = []

    def room():
        try:
            k = 0
            every = max(1, (turns + posts) // max(posts, 1)) if posts else 0
            for j in range(turns + posts):
                i = base + j
                if posts and j % every == every - 1 and k < posts:
                    post(side, f"{side.c['name']} asks: may the {side.c['word']} ledger page {i} be published, {words(i, 5)}")
                    k += 1
                else:
                    turn(side, f"{side.c['name']} turn {i}: the {side.c['word']} ledger page {i}: {words(i, 12)}")
        except Exception as e:
            why.append(f"the {side.name} side's room: {type(e).__name__}: {e}")

    t = threading.Thread(target=room)
    t.start()
    items = []
    for j in range(notes + held):
        i = base + j
        h = j < held
        items.append({"verb": "notes.create", "place": side.place,
                      "args": note("observation" if j % 2 else "decision", f"{side.c['name']} {'held ' if h else ''}note {i}: {side.c['word']} {words(i, 3)}",
                                   f"{side.c['name']} wrote: {words(i, 17)}", held=h)})
    try:
        for x in range(0, len(items), 50):
            batch = items[x:x + 50]
            side.timed(f"a call of {len(batch)} notes", lambda: side.calls(batch))
            for it in batch:
                side.done["held" if it["args"]["overrides"]["level"] else "notes"] += 1
    except Exception as e:
        why.append(f"the {side.name} side's notes: {type(e).__name__}: {e}")
    t.join()
    if why:
        raise Red("; ".join(why))


def settled(side, most=600, still=5.0):
    t0, last, since = time.monotonic(), None, time.monotonic()
    while True:
        seq = (side.ask("status", {}).get("result") or {}).get("commit")
        now = time.monotonic()
        if seq != last:
            last, since = seq, now
        elif now - since >= still or now - t0 >= most:
            return now - t0, seq
        time.sleep(0.5)


def acts(side):
    return sum(side.done.values())


def gb(n):
    return f"{n / 1024 ** 3:.2f} GB"


def mb(n):
    return f"{n / 1024 ** 2:.1f} MB"


def main():
    old, new = Side("old", OLD), Side("new", NEW)
    for side in (old, new):
        side.s = side.session()
        side.head = side.room_head()
    # The new side: the small stage, 400 turns of the room (one in eight the lead's post, as the mix) and 64 notes of each
    # kind written (an observation, a decision, a held note).
    t0 = time.monotonic()
    fill(new, SMALL_TURNS - SMALL_TURNS // 8, SMALL_TURNS // 8, 2 * SMALL_NOTES, SMALL_NOTES, 0)
    print(f"new side: the small stage in {time.monotonic() - t0:.1f} s: {acts(new)} acts ({new.done['turns']} turns, {new.done['posts']} posts, "
          f"{new.done['notes']} notes, {new.done['held']} held notes); data {mb(new.data_bytes())}, RSS {mb(new.rss())}", flush=True)
    # The old side: the year-old mix, a slice of 2000 acts at a time: 700 turns, 100 posts, 800 notes, 400 held notes.
    grows = None
    first_slice = None
    while acts(old) < ACTS:
        n = min(SLICE, ACTS - acts(old))
        room = n * 8 // 20
        posts = room // 8
        notes = n - room
        held = notes // 3
        t0 = time.monotonic()
        old.longest = (0.0, "none")
        before = acts(old)
        fill(old, room - posts, posts, notes - held, held, before)
        secs = time.monotonic() - t0
        first_slice = first_slice or secs
        db, rss = old.data_bytes(), old.rss()
        print(f"old side: fill to {acts(old)} acts ({old.done['turns']} turns, {old.done['posts']} posts, {old.done['notes']} notes, {old.done['held']} held notes): "
              f"this slice {secs:.1f} s ({secs / first_slice:.2f} times the first), data {mb(db)} ({db / max(acts(old), 1) / 1024:.1f} KB an act), "
              f"RSS of the vault's process {mb(rss)} (peak {mb(old.peak())}); longest single write {old.longest[0]:.2f} s ({old.longest[1]}); "
              f"host's 1-minute load {os.getloadavg()[0]:.1f}", flush=True)
        if rss > RSS_LINE:
            grows = f"GROWS: the RSS of the old vault's process passed 10 GB: {gb(rss)} at {acts(old)} acts over {gb(db)} of data"
            print(grows, flush=True)
            break
    if grows:
        print(f"write flat in old vault: red, the fill ended: {grows}")
        return 1
    for side in (old, new):
        waited, seq = settled(side)
        print(f"{side.name} side: at rest after {waited:.1f} s (A's commit {seq} held still 5 s); data {mb(side.data_bytes())}, RSS {mb(side.rss())}", flush=True)

    # THE PAIRED CLOCK: the writes of a working day, each made on both sides in turn.
    NAMES = ["a turn posted", "a note written", "a held note written", "a post", "a task taken and done"]
    task_of = {}

    def prep(side):
        def p(i, k):
            if k == "a task taken and done":
                out = side.call("tasks.create", {"line": f"w-{i + 100:04d}", "role": "Task", "brief": {
                    "objective": f"fold the ledger page {i + 100:04d}", "intent": "", "limits": [], "read_first": [], "done_means": ["true", ""],
                    "ask_when": []}, "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True,
                    "watch": False, "origin": None, "written_from": []})
                task_of[side.name] = found(out.get("output"), "task")
        return p

    def maker(side):
        def make(i, k):
            tag = f"{i + 100:04d}"
            if k == "a turn posted":
                return size(turn(side, f"day turn {tag}: the ledger page {tag}: {words(i + 5, 12)}").get("output"))
            if k == "a note written":
                return size(side.call("notes.create", note("observation", f"day note {tag}: {words(i + 7, 3)}", f"wrote: {words(i + 7, 17)}")).get("output"))
            if k == "a held note written":
                return size(side.call("notes.create", note("decision", f"day held note {tag}: {words(i + 9, 3)}", f"wrote: {words(i + 9, 17)}", held=True)).get("output"))
            if k == "a post":
                return size(post(side, f"day ask {tag}: may the ledger page {tag} be published, {words(i + 11, 5)}"))
            if k == "a task taken and done":
                t = task_of[side.name]
                a = side.call("tasks.take", {"task": t})
                b = side.call("tasks.finish", {"task": t, "attempt": None, "result": f"page {tag} folded", "behind": None, "judged": None})
                return size(a.get("output")) + size(b.get("output"))
            raise Red(f"no write {k}")
        return make

    rs = paired_steps(NAMES, maker(old), maker(new), pairs=PAIRS, warm=2, prep_old=prep(old), prep_new=prep(new))
    over, differs = [], []
    for r in rs:
        sz = lambda s: "/".join(str(x) for x in sorted(s))
        print(f"{r['name']}: old {r['old_median']:.4f} s at {acts(old)} acts, new {r['new_median']:.4f} s at the small stage, paired ratio {r['ratio']:.2f} "
              f"({r['pairs']} pairs; answers {sz(r['sizes_old'])} and {sz(r['sizes_new'])} bytes; host's 1-minute load {r['load'][0]:.1f} to {r['load'][1]:.1f})", flush=True)
        if r["sizes_old"] != r["sizes_new"]:
            differs.append(f"SIZE DIFFERS: {r['name']}: {sz(r['sizes_old'])} beside {sz(r['sizes_new'])} bytes")
        if r["ratio"] > BOUND:
            over.append(f"GROWS: {r['name']}: paired ratio {r['ratio']:.2f} ({r['old_median']:.4f} s at {acts(old)} acts, {r['new_median']:.4f} s at the small stage)")
    for side in (old, new):
        print(f"{side.name} side after the pairs: data {mb(side.data_bytes())}, RSS {mb(side.rss())} (peak {mb(side.peak())})", flush=True)
    for l in differs + over:
        print(l)
    ratios = ", ".join(f"{r['name']} {r['ratio']:.2f}" for r in rs)
    if differs or over:
        print(f"write flat in old vault: red, {len(over)} writes over {BOUND}, {len(differs)} of different sizes ({ratios})")
        return 1
    print(f"write flat in old vault: green: a write costs an old vault what it costs a new one ({acts(old)} acts beside {acts(new)}, "
          f"{PAIRS} pairs a write, every paired ratio within {BOUND}: {ratios})")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Red as e:
        print(f"write flat in old vault: red, {e}")
        sys.exit(1)
