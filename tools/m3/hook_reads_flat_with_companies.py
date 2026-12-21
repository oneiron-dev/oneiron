#!/usr/bin/env python3
"""hook_reads_flat_with_companies.py: the fill and the measures of tools/m3/hook_reads_flat_with_companies.sh (row
m3-hook-reads-flat-with-the-companies). Run by that script alone, with the variables of tools/m3/ten_companies.py (M3_T,
M3_PA, M3_DOOR_A, M3_M2) and M3_LOG (host A's log, its trace on: ONEIRON_TURN_TRACE).
  fill <company> <turns>  the company's lead posts into its own room through its kit's MCP server until it holds <turns>
  stage <label>           c01's hook start and hook end, 3 tries: the rows host A read for each read of each hook (the least
                          of the 3), printed and kept in stages.jsonl
  judge                   every talk.read.room a hook makes within 5 rows of its stage of 3 at every later stage; each
                          checkin.open_asks a hook makes (the hook start makes at least one) measured at all four stages
                          and the same at each (row m3-go-open-asks-read-by-person); each talk.turn.post a hook makes
                          (the hook start and the hook end each make at least one) measured at all four stages and the
                          same at each, the start's and the end's apart (row m3-go-post-finds-its-room-by-key); each
                          notes.find (the hook start makes at least one) and each notes.list (the hook start and the
                          hook end each make at least one) measured at all four stages and the same at each, the
                          start's and the end's apart (row m3-go-notes-reads-flat-with-companies); every other read
                          flat by the bound or ONE LACKS line with its rise and its cause; the last line
"""
import json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ten_companies as tc  # noqa: E402
from ten_companies import Kit, Red  # noqa: E402

T, LOG = tc.T, os.environ["M3_LOG"]
BOUND = 5  # pre-registered by the row: at most 5 rows above the stage of 3
STAGES = ("3 companies", "6 companies", "12 companies", "12 companies and 30 bare seats")  # as the script runs them
ASKS = "checkin.open_asks"  # read by the person (row m3-go-open-asks-read-by-person): the same rows at every stage
POST = "talk.turn.post"  # its room found by the place's key (row m3-go-post-finds-its-room-by-key): the same rows at every stage
FIND = "notes.find"  # its words and order read by place (row m3-go-notes-reads-flat-with-companies): the same rows at every stage
LIST = "notes.list"  # its order read by place (row m3-go-notes-reads-flat-with-companies): the same rows at every stage
# The calls judged by equality, each with the hooks that must make it at least once.
EQUAL = {ASKS: ("start",), POST: ("start", "end"), FIND: ("start",), LIST: ("start", "end")}
TRIES = 3


def size():
    return os.path.getsize(LOG)


def topup(name, k):
    """`k` more turns of the company's lead in its own room, through its kit's MCP server: the page of its newest 64 turns
    a hook start reads then holds those alone, as it did at the stage before (the measures of a stage add turns)."""
    c = next(x for x in tc.companies() if x["name"] == name)
    kit = Kit(c)
    s = kit.session()
    try:
        head = tc.head_of(s, c)
        for i in range(k):
            a = tc.post_args(kit, c["room"], head, f"{c['name']} page turn {i + 1}: the {c['word']} ledger, margin note {i + 1}", owner=False)
            head = s.done("talk_turn_post", a, None, c["person"])["turn"]
    finally:
        s.close()
    print(f"top-up {name}: {k} turns more in its room")


def prime(label):
    """c01's tries of a stage, not measured: before the stage of 3, so that c01's room stands at every measured stage as
    it does after a stage (its tries, then one hook start and end of its own, then 64 turns more)."""
    c = tc.companies()[0]
    kit, n, w = Kit(c), c["name"], c["word"]
    for i in range(TRIES):
        task = f"{n} at {label}, try {i + 1}: where does the {w} ledger stand"
        kit.start(task)
        kit.end(task, f"{w}-measured, the ledger stands")
    print(f"prime: c01's {TRIES} tries before {label}, not measured")


def stage(label):
    cs = tc.companies()
    c = cs[0]
    kit, n, w = Kit(c), c["name"], c["word"]
    best = {"start": {}, "end": {}}
    totals = {"start": [], "end": []}
    # A call of a line of several (`calls`) is read from its `host.call` line; any other line from its `host.linerows`.
    for i in range(TRIES):
        task = f"{n} at {label}, try {i + 1}: where does the {w} ledger stand"
        a = size()
        kit.start(task)
        b = size()
        kit.end(task, f"{w}-measured, the ledger stands")
        e = size()
        for hook, (x, y) in (("start", (a, b)), ("end", (b, e))):
            # the trace of this hook alone: from the byte the log stood at when it began to the byte at its end
            with open(LOG, "rb") as f:
                f.seek(x)
                seg = f.read(y - x).decode("utf-8", "replace")
            got = []
            lines = seg.splitlines()
            for j, l in enumerate(lines):
                ws = l.split()
                if l.startswith("host.call: ") and len(ws) >= 5:
                    tb = " ".join(lines[j + 1].split()[2:]) if j + 1 < len(lines) and lines[j + 1].startswith("host.tables: ") else ""
                    got.append([ws[4], int(ws[3]), tb])
                elif l.startswith("host.linerows: ") and len(ws) >= 4 and ws[1] != "calls":
                    got.append([ws[2] if ws[1] == "call" else ws[1], int(ws[3]), " ".join(ws[4:])])
            seen = {}
            for r in got:
                seen[r[0]] = seen.get(r[0], 0) + 1
                if seen[r[0]] > 1:
                    r[0] = f"{r[0]}#{seen[r[0]]}"
            totals[hook].append(sum(r[1] for r in got))
            for lab, rows, tables in got:
                if lab not in best[hook] or rows < best[hook][lab][0]:
                    best[hook][lab] = (rows, tables)
    rec = {"stage": label, "start": {k: v[0] for k, v in best["start"].items()}, "end": {k: v[0] for k, v in best["end"].items()},
           "start_total": min(totals["start"]), "end_total": min(totals["end"])}
    with open(f"{T}/stages.jsonl", "a") as f:
        f.write(json.dumps(rec) + "\n")
    for hook in ("start", "end"):
        print(f"rows at {label}: c01's hook {hook}: " + ", ".join(f"{k} {v[0]}" for k, v in best[hook].items()) + f" (in all {rec[hook + '_total']}, the least of {TRIES})")


# The cause of each read that still rises, as this row measured it (rows by table at each stage): a company's content or
# a read of every row of a table the core keys by no place, room, person or parent. Each needs a key the store does not
# hold today (a new index family: the store's work after the GO, q162, q173, q174) and keeps its LACKS line. The asks a
# person may answer are read by an index of the waiting asks by person (checkin.asks_by_person), so checkin.open_asks has
# no cause here: it is judged by equality (equal_judged). A post's room is found by an index of the rooms and threads by
# place and the commit's kept check keeps its fold of every room and thread beside the store until either changes, so
# talk.turn.post has no cause here either: it is judged by equality too (equal_judged). notes.find and notes.list read
# by the act's place too, so neither has a cause here: both are judged by equality (equal_judged).
CAUSE = {}


def equal_judged(st):
    """What keeps a call of EQUAL from passing, as lines (none: they pass): the four stages, in order; for each call of
    EQUAL and each hook, each of its calls there (`checkin.open_asks`, `checkin.open_asks#2`, ... each alone) measured at
    every stage with the same count at each, the start's and the end's apart; each hook EQUAL names with at least one."""
    got = [s.get("stage") for s in st]
    if got != list(STAGES):
        return [f"the stages measured are {got}, not the four of the check {list(STAGES)}"]
    bad = []
    for call, hook in ((call, hook) for call in EQUAL for hook in ("start", "end")):
        labels = sorted({lab for s in st for lab in s[hook] if lab.split("#")[0] == call})
        if hook in EQUAL[call] and not labels:
            bad.append(f"the hook {hook}'s {call} was not measured at any stage")
        for lab in labels:
            counts = [s[hook].get(lab) for s in st]
            nums = ", ".join(f"{'none' if v is None else v} at {s['stage']}" for s, v in zip(st, counts))
            if None in counts or len(set(counts)) != 1:
                bad.append(f"the hook {hook}'s {lab} is not the same rows at every stage: {nums}")
    return bad


def judge():
    st = [json.loads(l) for l in open(f"{T}/stages.jsonl")]
    base, later = st[0], st[1:]
    bad, lacks = equal_judged(st), []
    for hook in ("start", "end"):
        for lab, b in base[hook].items():
            if lab.split("#")[0] in EQUAL:
                continue
            rises = [(s["stage"], s[hook].get(lab)) for s in later]
            over = [(sg, v) for sg, v in rises if v is not None and v > b + BOUND]
            nums = f"{b} at {base['stage']}, " + ", ".join(f"{v} at {sg}" for sg, v in rises)
            if not over:
                continue
            if lab.split("#")[0] == "talk.read.room":
                bad.append(f"the hook {hook}'s {lab} rises more than {BOUND} rows over its stage of 3: {nums}")
            else:
                cause = CAUSE.get(lab.split("#")[0], "its cause is not named by this check")
                lacks.append(f"LACKS: the hook {hook}'s {lab} grows with the companies: {nums}; its cause: {cause}")
    for l in lacks:
        print(l)
    if bad:
        raise Red("; ".join(bad))
    print(f"hook reads flat with the companies: green: every talk.read.room of c01's hook start and hook end within {BOUND} rows of its stage of 3 at "
          + ", ".join(s["stage"] for s in later) + f"; hook start in all {base['start_total']} rows at 3, " + ", ".join(f"{s['start_total']} at {s['stage']}" for s in later)
          + f"; hook end {base['end_total']} at 3, " + ", ".join(f"{s['end_total']} at {s['stage']}" for s in later) + f"; {len(lacks)} LACKS line{'' if len(lacks) == 1 else 's'}"
          + f"; each {ASKS} of the hook start the same at every stage: " + ", ".join(f"{k} {v}" for k, v in base["start"].items() if k.split("#")[0] == ASKS))


if __name__ == "__main__":
    try:
        if sys.argv[1] == "fill":
            c = next(x for x in tc.companies() if x["name"] == sys.argv[2])
            have, why = tc.fill([c], int(sys.argv[3]), 300)
            if why:
                raise Red("the fill: " + "; ".join(why.values()))
            print(f"fill {c['name']}: its room holds {have[c['name']]} turns")
        elif sys.argv[1] == "prime":
            prime(sys.argv[2])
        elif sys.argv[1] == "stage":
            # c01's room before each stage alike: one hook start and end of its own (not measured), then 64 turns more,
            # so the newest kept turn of its own stands just behind the page its hook start reads, at every stage
            warm = tc.companies()[0]
            Kit(warm).start(f"c01 before {sys.argv[2]}: where does the {warm['word']} ledger stand")
            Kit(warm).end(f"c01 before {sys.argv[2]}: where does the {warm['word']} ledger stand", f"{warm['word']}-warm, the ledger stands")
            topup("c01", 64)
            stage(sys.argv[2])
        else:
            judge()
    except Red as e:
        print(f"hook reads flat with the companies: red, {e}")
        sys.exit(1)
    except Exception as e:
        print(f"hook reads flat with the companies: red, {type(e).__name__}: {e}")
        sys.exit(1)
