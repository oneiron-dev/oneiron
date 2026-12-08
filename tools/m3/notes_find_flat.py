#!/usr/bin/env python3
"""notes_find_flat.py: the lead's own notes, the fill and the clock of tools/m3/notes_find_flat.sh (row
m3-notes-find-flat-in-old-vault). Run by that script alone, with M3_T (the scratch folder), M3_PA (the program),
M3_DOOR_A (the Owner's side of A's door), M3_M2 (tools/m2), M3_HERE (tools/m3) and M3_STAGES (the notes at the
company's place at each stage, comma separated). The kit, the fill and the timing are those of
tools/m3/notes_reads_flat.py. One line a stage's fill, one a recall at each stage, then the last line."""
import json, os, shlex, socket, statistics, subprocess, sys, time

T, PA, DOOR_A, M2 = (os.environ[k] for k in ("M3_T", "M3_PA", "M3_DOOR_A", "M3_M2"))
STAGES = [int(x) for x in os.environ.get("M3_STAGES", "0,2000,6000").split(",")]
RUNS = 5
BOUND = 1.5
COUNT = 8
# A stage under BASE notes holds BASE: the plain word stands in notes of the first BASE alone, so every recall answers
# one size at every stage.
BASE = 96
sys.path.insert(0, M2)
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

mcp_client.NEEDED = ["notes_find"]
flat = lambda s: " ".join(str(s).split())
VOCAB = [f"{a}{b}" for a in ("lat", "mor", "sen", "vik", "dal", "rop", "tum", "gal", "fen", "kor", "bis", "nal")
         for b in ("ar", "en", "ix", "od", "ul", "ey", "is", "on", "at", "um", "or", "el", "ap", "ig", "ust", "ane", "ok", "ry", "ech", "il",
               "and", "ov", "ep", "irt", "os", "ack", "uv", "em", "ilt", "ard", "op", "eg", "ux", "ash", "ib", "ode", "ern", "ig", "aw", "esk",
               "uth", "ip", "orn", "ef", "ald", "un", "ez", "ock", "ith", "ay")]
KINDS = ["plan", "decision", "result", "observation"]
PLAIN, EVERY, OWN = "marrow", "alder", "quillon"
# The three recalls a lead makes: (name, words).
RECALLS = [(f"the plain word ({PLAIN})", PLAIN), (f"the word in every note ({EVERY})", EVERY), (f"the word of its own held note ({OWN})", OWN)]
# A recall still OPEN in this row (q137): measured and printed at every stage with its ratio to the smallest stage, on a
# line that begins OPEN and names the row that holds it to the bound; it is not held to BOUND here (its answer's size is).
# Row m3-find-common-word-flat-after-a-write takes the mark off.
OPEN = {f"the word in every note ({EVERY})": "m3-find-common-word-flat-after-a-write"}


class Kit:
    """What the company was handed: its kit's lines, read from <folder>/.oneiron/kit.txt."""
    def __init__(self, c):
        self.c = c
        lines = open(f"{c['folder']}/.oneiron/kit.txt").read().splitlines()
        after = lambda words: lines[next(i for i, l in enumerate(lines) if l.startswith(words)) + 1]
        self.export = next(l for l in lines if l.startswith("export ONEIRON_DOOR="))
        self.config = json.loads(after("MCP config (Claude Code"))["mcpServers"]["oneiron"]
        hook1 = after("hook line 1")
        # The lead's own program and key folder, as hook line 1 names them: `<program> --as <folder> hook start ...`.
        self.caller = hook1[:hook1.index(" hook ")]

    def call(self, verb, args):
        line = f"{self.caller} call {verb} --place {shlex.quote(self.c['place'])} {shlex.quote(json.dumps(args))}"
        t0 = time.monotonic()
        p = subprocess.run(["bash", "-c", self.export + " && " + line], cwd=self.c["folder"], env={"PATH": "/usr/bin:/bin"},
                           capture_output=True, text=True, timeout=600)
        secs = time.monotonic() - t0
        if p.returncode:
            raise Red(f"the lead's {verb} gave exit {p.returncode} after {secs:.2f} s: {flat(p.stderr or p.stdout)[:240]}")
        out = json.loads(p.stdout)
        return out.get("output", out), secs

    def session(self):
        cfg = self.config
        s = Session(["env", "-i", "PATH=/usr/bin:/bin"] + [f"{k}={v}" for k, v in cfg.get("env", {}).items()] + [cfg["command"]] + cfg["args"], 60)
        mcp_client.opened(s, "A")
        return s


def note(kind, title, text, tags, held=False, source="UserStated"):
    return {"kind": kind, "title": title, "text": text, "tags": tags, "about": [],
            "overrides": {"extraction": None, "level": "writer_only" if held else None, "retention": None, "archive_after_days": None},
            "source": source, "written_from": [], "origin": None}


def words(i, n=17):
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
    for a in answers:
        if "error" in a:
            e = a["error"] if isinstance(a["error"], dict) else {}
            raise Red(f"the Owner's {items[0]['verb']} was refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")
    return answers


DONE = {"notes": 0, "held": 0, PLAIN: 0, "plain read": 0}


def own(c):
    """The lead writes 4 notes held for it alone, by its kit's key; the first has the word only it answers."""
    kit = Kit(c)
    for k in range(4):
        word = f" {OWN}" if k == 0 else ""
        kit.call("notes.create", note(KINDS[k], f"{c['name']} lead own note {k}:{word} {words(9000 + k, 3)}", f"{c['name']} lead kept: {words(9100 + k)}", [], held=True, source="Generated"))


def fill(c, upto):
    """Fill the company's place to `upto` notes of the Owner: of each 12, 4 held. Every note has the word in every
    note; notes of the first BASE hold the plain word, 16 the lead reads (j 4 and 10) and 8 held (j 2)."""
    have = DONE["notes"] + DONE["held"]
    items = []
    for i in range(have, upto):
        j = i % 12
        held = j < 4
        plain = i < BASE and j in (2, 4, 10)
        kind = KINDS[i % 4]
        title = f"{c['name']} {'held ' if held else ''}note {i}: {EVERY} {words(i, 3)}{' ' + PLAIN if plain else ''}"
        items.append({"verb": "notes.create", "place": json.loads(c["place"]),
                      "args": note(kind, title, f"{c['name']} wrote: {words(i)}", [], held=held)})
    for x in range(0, len(items), 50):
        batch = items[x:x + 50]
        calls(batch)
        for it in batch:
            held = bool(it["args"]["overrides"]["level"])
            DONE["held" if held else "notes"] += 1
            if PLAIN in it["args"]["title"]:
                DONE[PLAIN] += 1
                DONE["plain read"] += 0 if held else 1


def found_of(out):
    items = out if isinstance(out, list) else (out.get("found") or out.get("notes") or []) if isinstance(out, dict) else []
    return [x.get("note") if isinstance(x, dict) and isinstance(x.get("note"), dict) else x for x in items]


def given_held(out):
    """The held notes of the Owner (writer only) an answer gave the lead: none, by the holders term."""
    return [x for x in found_of(out) if isinstance(x, dict) and " held note " in str(x.get("title", ""))]


def clock(c, stage, rec, gave):
    kit = Kit(c)
    for k in range(RUNS):
        for name, w in RECALLS:
            s = kit.session()
            try:
                t0 = time.monotonic()
                got = s.done("notes_find", {"words": w, "kind": None, "count": COUNT}, None, c["person"])
                rec.setdefault(name, []).append(time.monotonic() - t0)
            finally:
                s.close()
            found = found_of(got)
            gave[name] = len(found)
            if given_held(got):
                raise Red(f"the lead's recall of {w} gave a held note of the Owner at {stage} notes: {flat(json.dumps(given_held(got)[0]))[:200]}")
            if w == OWN and not (len(found) == 1 and isinstance(found[0], dict) and "lead own note 0" in str(found[0].get("title", ""))):
                raise Red(f"the lead's recall of {OWN} did not give its own held note alone at {stage} notes: {flat(json.dumps(got))[:300]}")


def load():
    return open("/proc/loadavg").read().split()[0]


def main():
    c = json.loads(open(f"{T}/companies.jsonl").readline())
    t0 = time.monotonic()
    own(c)
    print(f"own: the lead wrote 4 notes held for it alone by its kit's key in {time.monotonic() - t0:.1f} s (one with the word {OWN})", flush=True)
    names = [name for name, _ in RECALLS]
    medians, sizes = {}, {}
    for n in STAGES:
        t0 = time.monotonic()
        fill(c, max(n, BASE))
        secs = time.monotonic() - t0
        base = f" (a base of {BASE})" if n < BASE else ""
        print(f"fill to {n}{base}: {DONE['notes'] + DONE['held']} notes of the Owner at the company's place ({DONE['held']} held for the Owner alone,"
              f" every note with {EVERY}, {DONE[PLAIN]} with {PLAIN} of which the lead reads {DONE['plain read']}) in {secs:.1f} s, by A's door in"
              f" batches of 50; the lead's own held notes 4; the host's 1-minute load {load()}", flush=True)
        rec, gave = {}, {}
        clock(c, n, rec, gave)
        medians[n] = {k: statistics.median(rec[k]) for k in names}
        sizes[n] = dict(gave)
        for k in names:
            mark = f"OPEN (row {OPEN[k]}, not held to {BOUND} times here): " if k in OPEN else ""
            ratio = f"; {medians[n][k] / medians[STAGES[0]][k]:.2f} times stage {STAGES[0]}" if k in OPEN else ""
            print(f"{mark}stage {n}: a recall of {k}: median {medians[n][k]:.3f} s of " + ", ".join(f"{x:.3f}" for x in rec[k]) + f" (gives the lead {gave[k]} notes{ratio}; load {load()})", flush=True)
    small, large = STAGES[0], STAGES[-1]
    reds = []
    for k in names:
        given = [sizes[n][k] for n in STAGES]
        if len(set(given)) > 1:
            reds.append(f"SIZE DIFFERS: {k} gives the lead " + ", ".join(f"{g} notes at {n}" for g, n in zip(given, STAGES)) + " (a timing compares answers of one size)")
        a, b = medians[small][k], medians[large][k]
        if k in OPEN:
            print(f"OPEN: {k}: {a:.3f} s at {small} notes, {b:.3f} s at {large} notes ({b / a:.2f} times); its bound is row {OPEN[k]}'s")
        elif b > BOUND * a:
            reds.append(f"GROWS: {k}: {a:.3f} s at {small} notes, {b:.3f} s at {large} notes ({b / a:.2f} times)")
    for g in reds:
        print(g)
    ratio = ", ".join(f"{'OPEN ' if k in OPEN else ''}{k} {medians[small][k]:.3f} to {medians[large][k]:.3f} s ({sizes[large][k]} notes)" for k in names)
    if reds:
        print(f"notes find flat: red, {len(reds)} recalls grow past {BOUND} times or answer another size ({ratio})")
        return 1
    print(f"notes find flat: green: notes are found in an old vault in the time of a new one ({small} to {large} notes: {ratio};"
          f" every recall not OPEN within {BOUND} times, every recall at one answer size, no held note of the Owner given to the lead, its own held note found)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Red as e:
        print(f"notes find flat: red, {e}")
        sys.exit(1)
