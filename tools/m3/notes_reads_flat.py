#!/usr/bin/env python3
"""notes_reads_flat.py: the fill and the clock of tools/m3/notes_reads_flat.sh (row m3-notes-reads-flat-in-old-vault).
Run by that script alone, with M3_T (the scratch folder), M3_PA (the program), M3_DOOR_A (the Owner's side of A's door),
M3_M2 (tools/m2), M3_HERE (tools/m3) and M3_STAGES (the notes at the company's place at each stage, comma separated).
The fill, the kit and the timing are those of tools/m3/year_old_vault.py. One line a stage's fill, one a call at each
stage, then the last line."""
import json, os, shlex, socket, statistics, subprocess, sys, time

T, PA, DOOR_A, M2 = (os.environ[k] for k in ("M3_T", "M3_PA", "M3_DOOR_A", "M3_M2"))
STAGES = [int(x) for x in os.environ.get("M3_STAGES", "0,2000,6000").split(",")]
RUNS = 5
BOUND = 1.5
# q111 (2): the stage-0 vault holds 16 notes of each kind the hook start lists (and 16 tagged charter), so every stage
# answers the same count: of each 12 notes 8 are the lead's to read, two of each kind; 8 rounds of 12 give 16 a kind.
BASE = 96
# Seconds the check waits after a stage's fill before its clock (M3_SETTLE, default 0): the vault at rest.
SETTLE = float(os.environ.get("M3_SETTLE", "0"))
sys.path.insert(0, M2)
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

mcp_client.NEEDED = ["notes_find"]
flat = lambda s: " ".join(str(s).split())
VOCAB = [f"{a}{b}" for a in ("lat", "mor", "sen", "vik", "dal", "rop", "tum", "gal", "fen", "kor", "bis", "nal")
         for b in ("ar", "en", "ix", "od", "ul", "ey", "is", "on", "at", "um", "or", "el", "ap", "ig", "ust", "ane", "ok", "ry", "ech", "il",
               "and", "ov", "ep", "irt", "os", "ack", "uv", "em", "ilt", "ard", "op", "eg", "ux", "ash", "ib", "ode", "ern", "ig", "aw", "esk",
               "uth", "ip", "orn", "ef", "ald", "un", "ez", "ock", "ith", "ay")]
# The lists hook start makes at a place (hosts/node/src/hook.rs: PLANS 16 of each kind, the charter's 4 by its tag).
LISTS = [("notes.list plan", {"kind": "plan", "tag": None, "about": None, "count": 16}),
         ("notes.list decision", {"kind": "decision", "tag": None, "about": None, "count": 16}),
         ("notes.list result", {"kind": "result", "tag": None, "about": None, "count": 16}),
         ("notes.list charter", {"kind": None, "tag": "charter", "about": None, "count": 4})]
RECALL = "a recall (notes_find)"
CALLS = [name for name, _ in LISTS] + [RECALL]
KINDS = ["plan", "decision", "result", "observation"]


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


def note(kind, title, text, tags, held=False):
    return {"kind": kind, "title": title, "text": text, "tags": tags, "about": [],
            "overrides": {"extraction": None, "level": "writer_only" if held else None, "retention": None, "archive_after_days": None},
            "source": "UserStated", "written_from": [], "origin": None}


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


DONE = {"notes": 0, "held": 0, "charter": 0, "ledger": 0}


def fill(c, upto):
    """Fill the company's place to `upto` notes of the Owner: of each 12, 4 held, 2 tagged charter, 2 tagged ledger."""
    have = DONE["notes"] + DONE["held"]
    items = []
    for i in range(have, upto):
        j = i % 12
        held = j < 4
        tags = ["charter"] if j in (4, 5, 0) else ["ledger"] if j in (6, 7, 1) else []
        kind = KINDS[i % 4]
        title = f"{c['name']} {'held ' if held else ''}note {i}: {c['word']} {words(i, 3)}"
        items.append({"verb": "notes.create", "place": json.loads(c["place"]),
                      "args": note(kind, title, f"{c['name']} wrote: {words(i)}", tags, held=held)})
    for x in range(0, len(items), 50):
        batch = items[x:x + 50]
        calls(batch)
        for it in batch:
            DONE["held" if it["args"]["overrides"]["level"] else "notes"] += 1
            for t in it["args"]["tags"]:
                DONE[t] += 1


def given_held(out):
    """The held notes (the Owner's, writer only) an answer gave the lead: none, by the holders term."""
    items = out if isinstance(out, list) else (out.get("found") or out.get("notes") or []) if isinstance(out, dict) else []
    seen = [x.get("note") if isinstance(x, dict) and isinstance(x.get("note"), dict) else x for x in items]
    return [x for x in seen if isinstance(x, dict) and " held note " in str(x.get("title", ""))]


def clock(c, stage, rec, gave):
    kit = Kit(c)
    for k in range(RUNS):
        for name, args in LISTS:
            out, secs = kit.call("notes.list", args)
            if given_held(out):
                raise Red(f"the lead's {name} gave a held note of the Owner at {stage} notes: {flat(json.dumps(given_held(out)[0]))[:200]}")
            rec.setdefault(name, []).append(secs)
            gave[name] = len(out) if isinstance(out, list) else 0
        s = kit.session()
        try:
            run = stage * 10 + k
            t0 = time.monotonic()
            got = s.done("notes_find", {"words": f"{c['word']} ledger {words(run * 13, 3)}", "kind": None, "count": 8}, None, c["person"])
            rec.setdefault(RECALL, []).append(time.monotonic() - t0)
        finally:
            s.close()
        gave[RECALL] = len(got) if isinstance(got, list) else len((got.get("found") or got.get("notes") or [])) if isinstance(got, dict) else 0
        if given_held(got):
            raise Red(f"the lead's recall gave a held note of the Owner at {stage} notes")


def load():
    return open("/proc/loadavg").read().split()[0]


def main():
    c = json.loads(open(f"{T}/companies.jsonl").readline())
    medians, sizes = {}, {}
    for n in STAGES:
        t0 = time.monotonic()
        fill(c, max(n, BASE))
        secs = time.monotonic() - t0
        if SETTLE:
            time.sleep(SETTLE)
        base = f" (a base of {BASE}: 16 the lead reads of each kind the hook start lists, 16 tagged charter)" if n < BASE else ""
        print(f"fill to {n}{base}: {DONE['notes'] + DONE['held']} notes of the Owner at the company's place ({DONE['held']} held, {DONE['charter']} tagged charter,"
              f" {DONE['ledger']} tagged ledger) in {secs:.1f} s, by A's door in batches of 50 (the fastest honest way: each note an act and a commit);"
              f" the host's 1-minute load {load()}", flush=True)
        rec, gave = {}, {}
        clock(c, n, rec, gave)
        medians[n] = {k: statistics.median(rec[k]) for k in CALLS}
        sizes[n] = dict(gave)
        for k in CALLS:
            mark = " [the row m3-notes-find-flat-in-old-vault's, outside this row's green]" if k == RECALL else ""
            print(f"stage {n}: {k}{mark}: median {medians[n][k]:.3f} s of " + ", ".join(f"{x:.3f}" for x in rec[k]) + f" (gives the lead {gave[k]} notes; load {load()})", flush=True)
    small, large = STAGES[0], STAGES[-1]
    lists = [name for name, _ in LISTS]
    print(f"the row m3-notes-find-flat-in-old-vault's (outside this row's green): {RECALL}: medians "
          + ", ".join(f"{medians[n][RECALL]:.3f} s at {n}" for n in STAGES) + " notes (gives the lead " + ", ".join(str(sizes[n][RECALL]) for n in STAGES) + " notes)")
    reds = []
    for k in lists:
        given = [sizes[n][k] for n in STAGES]
        if len(set(given)) > 1:
            reds.append(f"SIZE DIFFERS: {k} gives the lead " + ", ".join(f"{g} notes at {n}" for g, n in zip(given, STAGES)) + " (a timing compares answers of one size)")
        a, b = medians[small][k], medians[large][k]
        if b > BOUND * a:
            reds.append(f"GROWS: {k}: {a:.3f} s at {small} notes, {b:.3f} s at {large} notes ({b / a:.2f} times)")
    for g in reds:
        print(g)
    ratio = ", ".join(f"{k} {medians[small][k]:.3f} to {medians[large][k]:.3f} s ({sizes[large][k]} notes)" for k in lists)
    if reds:
        print(f"notes reads flat: red, {len(reds)} lists grow past {BOUND} times or answer another size ({ratio})")
        return 1
    print(f"notes reads flat: green: notes are listed in an old vault in the time of a new one ({small} to {large} notes: {ratio};"
          f" every list within {BOUND} times at one answer size, no held note given to the lead)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Red as e:
        print(f"notes reads flat: red, {e}")
        sys.exit(1)
