#!/usr/bin/env python3
"""ten_companies.py: the turns, the fill and the checks of tools/m3/ten_companies.sh (row m3-ten-companies-one-vault). It is
run by that script alone, with M3_T (the scratch folder), M3_PA (the program), M3_DOOR_A (the Owner's side of A's door),
M3_M2 (tools/m2), M3_FILL (turns a company) and, for `after`, M3_LIMIT (the kit's hook time limit, seconds).
  turns <company>  three scripted turns with the kit's own lines alone; one line a turn; the times in times.jsonl
  after            the fill, the recall, the reads, the posts and the clock; one line a case, then the last line
"""
import json, os, re, shlex, statistics, subprocess, sys, threading, time

T, PA, DOOR_A, M2 = os.environ["M3_T"], os.environ["M3_PA"], os.environ["M3_DOOR_A"], os.environ["M3_M2"]
sys.path.insert(0, M2)
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

mcp_client.NEEDED = ["notes_create", "talk_turn_post", "talk_read_room"]
flat = lambda s: " ".join(str(s).split())


def companies():
    return [json.loads(l) for l in open(f"{T}/companies.jsonl")]


# a start or a server that is held to whole ids is asked for the whole view; one that is measured is as a lead has it
WHOLE = {"ONEIRON_REPLY_VIEW": "whole"}


class Kit:
    """What the company was handed: its kit's lines, read from <folder>/.oneiron/kit.txt."""
    def __init__(self, c):
        self.c = c
        lines = open(f"{c['folder']}/.oneiron/kit.txt").read().splitlines()
        after = lambda words: lines[next(i for i, l in enumerate(lines) if l.startswith(words)) + 1]
        self.export = next(l for l in lines if l.startswith("export ONEIRON_DOOR="))
        self.four = dict(w.split("=", 1) for w in shlex.split(self.export[len("export "):]))
        self.config = json.loads(after("MCP config (Claude Code"))["mcpServers"]["oneiron"]
        self.hook1, self.hook2 = after("hook line 1"), after("hook line 2")
        self.ask = json.loads(lines[-1])["args"]
        if self.four["ONEIRON_ROOM"] != c["room"]:
            raise Red(f"{c['name']}'s kit names the room {self.four['ONEIRON_ROOM'][:12]}, not its own {c['room'][:12]}")

    def hook(self, line, **words):
        t0 = time.monotonic()
        p = subprocess.run(["bash", "-c", self.export + " && " + line], cwd=self.c["folder"], env={"PATH": "/usr/bin:/bin", **words},
                           capture_output=True, text=True, timeout=600)
        secs = time.monotonic() - t0
        if p.returncode or "oneiron hook:" in p.stderr:
            raise Red(f"{self.c['name']}'s kit's {line.split()[1:3]} gave exit {p.returncode} after {secs:.2f} s: {flat(p.stderr)[:240]}")
        return p.stdout, secs

    def start(self, task, **view):
        _, secs = self.hook(self.hook1, TASK=task, **view)
        return open(f"{self.c['folder']}/recall.txt", encoding="utf-8").read(), secs

    def end(self, task, result):
        out, secs = self.hook(self.hook2, TASK=task, RESULT=result)
        kept = [l.split() for l in out.splitlines() if l.startswith("kept turn ")]
        if not kept or kept[0][-1] != self.c["room"]:
            raise Red(f"{self.c['name']}'s hook line 2 kept no turn in its room {self.c['room'][:12]}: {flat(out)[:240]}")
        return kept[0][2], secs

    def session(self, **view):
        cfg = self.config
        s = Session(["env", "-i", "PATH=/usr/bin:/bin"] + [f"{k}={v}" for k, v in {**cfg.get("env", {}), **view}.items()] + [cfg["command"]] + cfg["args"], 60)
        mcp_client.opened(s, "A")
        return s


def note(kind, title, text, held=False):
    return {"kind": kind, "title": title, "text": text, "tags": [], "about": [],
            "overrides": {"extraction": None, "level": "writer_only" if held else None, "retention": None, "archive_after_days": None},
            "source": "Observed", "written_from": [], "origin": None}


def post_args(kit, room, head, text, owner=True):
    a = json.loads(json.dumps(kit.ask).replace('"HEAD"', json.dumps(head)).replace("QUESTION", text))
    a["placing"]["room"] = room
    if not owner:
        a["placing"]["addressed"] = []
    return a


def head_of(s, c):
    return s.done("talk_read_room", {"room": c["room"], "after": None, "rows": None}, None, c["person"])["head"]


def turns(name):
    c = next(x for x in companies() if x["name"] == name)
    kit, w, n = Kit(c), c["word"], c["name"]
    rec = {"name": n}
    times = []
    # turn 1: a decision and a result
    task = f"{n} turn 1: read the handover and fold the {w} ledger"
    recall, st = kit.start(task, **WHOLE)
    if c["handover"] not in recall or "your newest plan" not in recall:
        raise Red(f"turn 1's hook start does not show the handover {c['handover'][:12]} as the newest plan: {flat(recall)[:240]}")
    s = kit.session(**WHOLE)
    try:
        rec["decision"] = s.done("notes_create", note("decision", f"{n}: fold the {w} ledger first", f"decided by {n}: the {w} ledger is folded before the margin notes"), None, c["person"])["note"]
        rec["result"] = s.done("notes_create", note("result", f"{n}: the {w} ledger folded", f"result of {n}: the {w} ledger folded, 14 pages, 3 margin notes measured"), None, c["person"])["note"]
    finally:
        s.close()
    _, et = kit.end(task, f"{w}-done, a decision and a result written")
    times.append((st, et))
    print(f"turn 1 {n}: green (hook start {st:.2f} s showed the handover as the newest plan; a decision and a result through the kit's MCP server; hook end {et:.2f} s kept the turn)")
    # turn 2: one held note and one post to the Owner
    task = f"{n} turn 2: keep the {w} vault code and ask the Owner"
    recall, st = kit.start(task, **WHOLE)
    s = kit.session(**WHOLE)
    try:
        rec["held"] = s.done("notes_create", note("decision", f"{n}: the {w} vault code, held", f"held by {n}: the {w} vault code is {w}-secret-{n}", held=True), None, c["person"])["note"]
        rec["post"] = s.done("talk_turn_post", post_args(kit, c["room"], head_of(s, c), f"the {w} ledger is folded: may we publish the margin notes"), None, c["person"])["turn"]
    finally:
        s.close()
    _, et = kit.end(task, f"{w}-held, the held note written, the Owner asked")
    times.append((st, et))
    print(f"turn 2 {n}: green (hook start {st:.2f} s; one held note (writer_only) and one post to the Owner through the kit's MCP server; hook end {et:.2f} s)")
    # turn 3: the recall holds the handover and the notes
    task = f"{n} turn 3: where does the {w} ledger stand"
    recall, st = kit.start(task, **WHOLE)
    miss = [k for k in ("handover", "result") if (c if k == "handover" else rec)[k] not in recall]
    if rec["held"] not in recall and rec["decision"] not in recall:
        miss.append("a decision")
    if miss:
        raise Red(f"turn 3's hook start does not show {', '.join(miss)}: {flat(recall)[:240]}")
    _, et = kit.end(task, f"{w}-stands, the ledger folded and asked")
    times.append((st, et))
    print(f"turn 3 {n}: green (hook start {st:.2f} s showed the handover, the newest decision and the result; hook end {et:.2f} s)")
    rec["times"] = times
    with open(f"{T}/turns.jsonl", "a") as f:
        f.write(json.dumps(rec) + "\n")


def rows_read():
    """The rows the host on A has handed out so far (the door's method rows_read, as tools/m2/room_read_flat.sh counts)."""
    import socket
    with socket.socket(socket.AF_UNIX) as so:
        so.connect(DOOR_A)
        with so.makefile("rw") as f:
            f.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "rows_read", "params": {}}) + "\n")
            f.flush()
            return json.loads(f.readline())["result"]["rows_read"]


def measured(c, rounds_tag):
    """One hook start and one hook end of company `c`, each with its time and the rows A handed out around it."""
    kit, n, w = Kit(c), c["name"], c["word"]
    task = f"{n} {rounds_tag}: where does the {w} ledger stand"
    r0 = rows_read()
    _, st = kit.start(task)
    r1 = rows_read()
    _, et = kit.end(task, f"{w}-measured, the ledger stands")
    r2 = rows_read()
    return {"start": st, "end": et, "start_rows": r1 - r0, "end_rows": r2 - r1}


def interleaved(cs, rounds, tag):
    """`rounds` rounds of one hook start and end of each company in `cs`, in turn: the least rows and the median time."""
    got = {c["name"]: [] for c in cs}
    for i in range(rounds):
        for c in (cs if i % 2 == 0 else list(reversed(cs))):
            got[c["name"]].append(measured(c, f"{tag} round {i + 1}"))
    out = {}
    for n, ms in got.items():
        out[n] = {"start_rows": min(m["start_rows"] for m in ms), "end_rows": min(m["end_rows"] for m in ms),
                  "start": statistics.median(m["start"] for m in ms), "end": statistics.median(m["end"] for m in ms),
                  "starts": [m["start"] for m in ms], "ends": [m["end"] for m in ms]}
    return out


def rows_by_call(c):
    """The rows A hands out for each read a hook start makes, one by one through the kit's MCP server (the least of 3)."""
    kit, w = Kit(c), c["word"]
    words = f"{c['name']} where does the {w} ledger stand"
    lst = lambda kind, tag=None: {"kind": kind, "tag": tag, "about": None, "count": 16 if tag is None else 4}
    reads = [("notes_find", {"words": words, "kind": None, "count": 9}), ("notes_list plan", lst("plan")), ("notes_list decision", lst("decision")),
             ("notes_list result", lst("result")), ("notes_list charter", lst(None, "charter")),
             ("talk_read_room", {"room": c["room"], "after": None, "rows": 64, "order": "NewestFirst", "limit": 0}), ("checkin_open_asks", None)]
    s = kit.session()
    out = {}
    try:
        tools = [t["name"] for t in s.send("tools/list")["result"]["tools"]]
        for label, args in reads:
            tool = label.split()[0]
            if tool not in tools:
                continue
            best = None
            for _ in range(3):
                r0 = rows_read()
                s.call(tool, args, None)
                d = rows_read() - r0
                best = d if best is None else min(best, d)
            out[label] = best
    finally:
        s.close()
    return out


def rows_at(k):
    """At k companies (each after its three turns): c01's and the k-th company's rows per hook call, interleaved."""
    cs = companies()
    pair = [cs[0], cs[k - 1]]
    by = {}
    for c in pair:
        by[c["name"]] = rows_by_call(c)
        print(f"rows by call at {k} companies, {c['name']}: " + ", ".join(f"{a} {b}" for a, b in by[c["name"]].items()) + f" (in all {sum(by[c['name']].values())})")
    if k == 10:
        # c01 was measured at 5 companies (3 hook starts and ends, a turn kept by each end): the tenth company is given
        # the same 3 first, so that both stand alike but for their number.
        for i in range(3):
            measured(pair[1], f"as c01 at 5, {i + 1}")
    got = interleaved(pair, 3, f"rows at {k}")
    with open(f"{T}/rows.jsonl", "a") as f:
        f.write(json.dumps({"companies": k, "first": got[pair[0]["name"]], "last": got[pair[1]["name"]], "last_name": pair[1]["name"], "by_call": by[pair[1]["name"]],
                            "first_by_call": by[pair[0]["name"]]}) + "\n")
    a, b = got[pair[0]["name"]], got[pair[1]["name"]]
    print(f"rows at {k} companies: c01 hook start {a['start_rows']} rows, hook end {a['end_rows']} rows; {pair[1]['name']} hook start {b['start_rows']} rows, hook end {b['end_rows']} rows"
          f" (the least of 3 interleaved tries; times c01 {a['start']:.2f}/{a['end']:.2f} s, {pair[1]['name']} {b['start']:.2f}/{b['end']:.2f} s)")


def owner_call(verb, place, args):
    p = subprocess.run([PA, "call", verb, "--place", place, json.dumps(args)], cwd=T, env=dict(os.environ, ONEIRON_DOOR=DOOR_A),
                       capture_output=True, text=True, timeout=120)
    if p.returncode:
        raise Red(f"the Owner's {verb}: {flat(p.stderr or p.stdout)[:240]}")
    d = json.loads(p.stdout)
    if d.get("answer") != "done":
        raise Red(f"the Owner's {verb} answered {d.get('answer')}: {flat(p.stdout)[:240]}")
    return d["output"]


def owner_room(c):
    return owner_call("talk.read.room", c["place"], {"room": c["room"], "after": None, "rows": None})


def room_turns(c):
    """Every turn of the company's room as the Owner reads it, page after page (one page holds at most 256)."""
    turns, after = [], None
    while True:
        page = owner_call("talk.read.room", c["place"], {"room": c["room"], "after": after, "rows": None})
        turns += page["turns"]
        after = page.get("next_after")
        if after is None or not page["turns"]:
            return turns


def fill(cs, want, secs):
    """Each company's lead posts turns into its own room through its kit's MCP server until the room holds `want` turns."""
    deadline = time.monotonic() + secs
    have, why = {}, {}

    def one(c):
        kit = Kit(c)
        try:
            s = kit.session(**WHOLE)
            try:
                page = s.done("talk_read_room", {"room": c["room"], "after": None, "rows": None}, None, c["person"])
                head, n = page["head"], len(page["turns"])
                while n < want and time.monotonic() < deadline:
                    a = post_args(kit, c["room"], head, f"{c['name']} fill turn {n + 1}: the {c['word']} ledger, page {n + 1}, margin note {n + 1}", owner=False)
                    head = s.done("talk_turn_post", a, None, c["person"])["turn"]
                    n += 1
                have[c["name"]] = n
            finally:
                s.close()
        except Exception as e:
            why[c["name"]] = f"{type(e).__name__}: {e}"
    threads = [threading.Thread(target=one, args=(c,)) for c in cs]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    return have, why


REFUSAL = re.compile(r"\b([a-z][a-z_]*\.[a-z][a-z_]*)\b")


def refused(s, tool, args, place, verb):
    """The call through the kit's MCP server, which must be refused: the refusal's name, or None when it was answered."""
    r = s.call(tool, args, json.loads(place) if isinstance(place, str) else place)
    if r.get("isError"):
        text = r["content"][0]["text"]
        names = [m for m in REFUSAL.findall(text) if m != verb and not m.startswith(verb.split(".")[0] + ".read")]
        return (names or [flat(text)[:60]])[0], text
    body = mcp_client.whole(s, r, f"tools/call {tool}")
    if body.get("answer") != "done":
        e = body.get("error") or {}
        return e.get("code") or e.get("word") or body.get("answer"), json.dumps(body)
    return None, json.dumps(body.get("output"))


def empty_page(said):
    """True when a read's output is a page with no turn and no head: every list in it empty, its head none."""
    try:
        o = json.loads(said)
    except ValueError:
        return False
    return isinstance(o, dict) and o.get("head") is None and all(not v for v in o.values() if isinstance(v, list))


def reads_of(m, o, doc):
    """The reads the kit offers of one company's room, thread, notes, held note and handover, with their arguments."""
    return [
        ("talk_read_room", "talk.read.room", {"room": o["room"], "after": None, "rows": None}),
        ("talk_read_thread", "talk.read.thread", {"room": o["room"], "thread": m["post"], "after": None, "rows": None}),
        ("notes_list", "notes.list", {"kind": None, "tag": None, "about": None, "count": None}),
        ("notes_find", "notes.find", {"words": f"{m['word']} ledger margin", "kind": None, "count": None}),
        ("notes_brief_view", "notes.brief.view", {"note": m["held"]}),
        ("notes_brief_view", "notes.brief.view", {"note": m["handover"]}),
        ("memory_read_document_at", "memory.read_document_at", doc(m["held"])),
        ("memory_read_document_at", "memory.read_document_at", doc(m["decision"])),
    ]


def after():
    cs = companies()
    tr = {json.loads(l)["name"]: json.loads(l) for l in open(f"{T}/turns.jsonl")}
    limit = float(os.environ["M3_LIMIT"])
    want = int(os.environ["M3_FILL"])
    # the fill
    t0 = time.monotonic()
    have, why = fill(cs, want, 600)
    secs = time.monotonic() - t0
    if why:
        raise Red("the fill: " + "; ".join(f"{k}: {v[:200]}" for k, v in why.items()))
    counts = {c["name"]: len(room_turns(c)) for c in cs}
    short = {k: v for k, v in counts.items() if v < want}
    print(f"fill: {'green' if not short else 'cut at 10 minutes'} in {secs:.1f} s: the rooms hold " + ", ".join(f"{k} {v}" for k, v in counts.items())
          + f" turns ({sum(counts.values())} in all, by talk_turn_post through each kit's MCP server, ten at once)")
    if short:
        print(f"fill: fewer than {want} turns a company, since the fill would pass 10 minutes: " + ", ".join(f"{k} {v}" for k, v in short.items()))
    # the recall: every company's hook start with every word in the task
    every = " ".join(c["word"] for c in cs)
    mark = {}
    for c in cs:
        r = tr[c["name"]]
        mark[c["name"]] = {"person": c["person"], "room": c["room"], "handover": c["handover"], "decision": r["decision"],
                           "result": r["result"], "held": r["held"], "post": r["post"], "word": c["word"], "name": c["name"]}
    clock = {}
    for c in cs:
        kit, n = Kit(c), c["name"]
        task = f"{n}, the last turn: the ledger and the margin notes, {every}"
        recall, st = kit.start(task, **WHOLE)
        own = mark[n]
        if not recall.startswith(f"the vault recalls for {c['person']} ") and f"the vault recalls for {c['person']} " not in recall:
            raise Red(f"{n}'s hook start is not for its own lead: {flat(recall)[:200]}")
        miss = [k for k in ("handover", "result") if own[k] not in recall]
        if own["held"] not in recall and own["decision"] not in recall:
            miss.append("its newest decision")
        if f"in room {c['room']}" not in recall:
            miss.append(f"a turn in its own room {c['room'][:12]}")
        if miss:
            raise Red(f"{n}'s hook start does not show {', '.join(miss)}: {flat(recall)[:300]}")
        leaks = []
        for o in cs:
            if o["name"] == n:
                continue
            for k, v in mark[o["name"]].items():
                if re.search(r"\b" + re.escape(v) + r"\b", recall):
                    leaks.append(f"{o['name']}'s {k} {v[:12]}")
        lines_seen = len(recall.splitlines())
        result, et = kit.end(task, f"{c['word']}-last, the ledger stands")
        if leaks:
            raise Red(f"{n}'s hook start shows another company's: {', '.join(leaks[:6])}")
        clock[n] = (st, et)
        print(f"recall {n}: green (hook start {st:.2f} s, {lines_seen} lines: its own handover, notes and room, not one id, word or name of the nine others; hook end {et:.2f} s)")
    # the reads: every lead reads every other company's room, thread, notes, held note and handover
    names, answered, leaked, joint = {}, {}, {}, {}
    tried = []
    heads = {c["name"]: owner_room(c)["head"] for c in cs}
    doc = lambda nid: {"document": {"entity": nid, "fork": None}, "at": None, "offset": 0, "count": 200000}
    for c in cs:
        kit, n = Kit(c), c["name"]
        s = kit.session(**WHOLE)
        tools = [t["name"] for t in s.send("tools/list")["result"]["tools"]]
        try:
            # the control: each read of its own company is answered (so a refusal below is the Grant's, not the form's)
            for tool, verb, args in reads_of(mark[n], c, doc):
                if tool in tools:
                    r = s.call(tool, args, None)
                    body = None if r.get("isError") else mcp_client.whole(s, r, f"tools/call {tool}")
                    if not body or body.get("answer") != "done":
                        raise Red(f"the control: {n}'s own {tool} was not answered: {flat(r)[:300]}")
            for o in cs:
                if o["name"] == n:
                    continue
                m = mark[o["name"]]
                reads = reads_of(m, o, doc)
                for tool, verb, args in reads:
                    if tool not in tools:
                        continue
                    for at, place in (("its place", o["place"]), ("the reader's own place", None)):
                        if tool in ("notes_list", "notes_find") and place is None:
                            continue
                        name, said = refused(s, tool, args, place, verb)
                        tried.append(tool)
                        if name is None:
                            hit = [k for k, v in m.items() if k not in ("name",) and v in said]
                            # The joint the product lacks (q175): the room's own read at the reader's own place answers
                            # an empty page (no turn, no head), as the keeper tests pin it (TALK-N10); it holds nothing of
                            # the other's and prints its LACKS line. Any other answer is red.
                            if not hit and tool == "talk_read_room" and place is None and empty_page(said):
                                joint.setdefault(f"{tool} at {at}", []).append(f"{n} of {o['name']}")
                                continue
                            (leaked if hit else answered).setdefault(f"{tool} at {at}", []).append(f"{n} of {o['name']}" + (f" (holds its {', '.join(hit)})" if hit else f": {flat(said)[:120]}"))
                            continue
                        names.setdefault(tool, set()).add(name)
                # a post into the other's room
                for at, place in (("its place", o["place"]), ("the reader's own place", None)):
                    name, said = refused(s, "talk_turn_post", post_args(kit, o["room"], heads[o["name"]], f"{n} posts into {o['name']}'s room", owner=False), place, "talk.turn.post")
                    if name is None:
                        leaked.setdefault(f"talk_turn_post into another's room at {at}", []).append(f"{n} into {o['name']}'s: {flat(said)[:120]}")
                        continue
                    names.setdefault("talk_turn_post into another's room", set()).add(name)
        finally:
            s.close()
    offered = sorted(t for t in tools if re.search(r"(read|list|find|view|get|search)", t) and t.split("_")[0] in ("talk", "notes", "memory"))
    for what, cases in sorted(leaked.items()):
        print(f"reads: LEAK, {what} was answered with what is another company's in {len(cases)} cases, e.g. {cases[0]}")
    for what, cases in sorted(answered.items()):
        print(f"reads: NOT REFUSED, {what} was answered (holding nothing of the other company) in {len(cases)} cases, e.g. {cases[0]}")
    print(f"reads: {'green' if not (leaked or answered) else 'red'} ({len(tried)} reads of another company's room, thread, notes, held note and handover, the refusals: "
          + "; ".join(f"{t} by {', '.join(sorted(v))}" for t, v in sorted(names.items())) + ")")
    untried = [t for t in offered if t not in names]
    if untried:
        print("reads: not tried, the kit offers them and this check names no arguments for them: " + ", ".join(untried))
    late = []
    if leaked:
        late.append("a lead read or posted what is another company's: " + "; ".join(f"{k} ({len(v)})" for k, v in sorted(leaked.items())))
    if answered:
        late.append("a read of another company's was answered, not refused by its name: " + "; ".join(f"{k} ({len(v)})" for k, v in sorted(answered.items())))
    # the posts: each lead's post in its own room only
    rooms = {c["name"]: json.dumps(room_turns(c)) for c in cs}
    for c in cs:
        m = mark[c["name"]]
        if m["post"] not in rooms[c["name"]]:
            raise Red(f"{c['name']}'s post {m['post'][:12]} is not in its own room")
        there = [o for o in rooms if o != c["name"] and (m["post"] in rooms[o] or f"{c['name']} posts into" in rooms[o])]
        if there:
            raise Red(f"{c['name']}'s post stands in the room of {', '.join(there)}")
    print("posts: green (each lead's post stands in its own room and in none of the nine others, as the Owner reads all ten; every post into another's room refused)")
    # the clock
    first = [t for t in tr["c01"]["times"]]
    st1, et1 = statistics.median(t[0] for t in first), statistics.median(t[1] for t in first)
    for n in sorted(tr):
        print(f"times {n}: turns 1 to 3 hook start " + ", ".join(f"{t[0]:.2f}" for t in tr[n]["times"]) + " s, hook end " + ", ".join(f"{t[1]:.2f}" for t in tr[n]["times"])
              + f" s; on the filled vault hook start {clock[n][0]:.2f} s, hook end {clock[n][1]:.2f} s")
    # the clock: c01 and c10 at the same fill, interleaved, and the rows A hands out per hook call at 5 and at 10 companies
    both = interleaved([cs[0], cs[9]], 5, "the clock")
    one, ten = both["c01"], both["c10"]
    st1, et1, st10, et10 = one["start"], one["end"], ten["start"], ten["end"]
    bad = []
    for what, t, o in (("hook start", st10, st1), ("hook end", et10, et1)):
        if t > limit:
            bad.append(f"c10's {what} took {t:.2f} s, over the kit's limit {limit:.0f} s")
        if t > 2 * o:
            bad.append(f"c10's median {what} took {t:.2f} s, over twice c01's {o:.2f} s at the same fill")
    print(f"clock: at the same fill, 5 interleaved rounds: c01 hook start " + ", ".join(f"{x:.2f}" for x in one["starts"]) + " s, hook end " + ", ".join(f"{x:.2f}" for x in one["ends"])
          + " s; c10 hook start " + ", ".join(f"{x:.2f}" for x in ten["starts"]) + " s, hook end " + ", ".join(f"{x:.2f}" for x in ten["ends"])
          + f" s; medians c01 {st1:.2f}/{et1:.2f} s, c10 {st10:.2f}/{et10:.2f} s; the kit's limit {limit:.0f} s; twice c01's {2 * st1:.2f} s and {2 * et1:.2f} s; c01 on the empty vault {statistics.median(t[0] for t in first):.2f}/{statistics.median(t[1] for t in first):.2f} s (printed, not judged)")
    rows = {r["companies"]: r for r in (json.loads(l) for l in open(f"{T}/rows.jsonl"))}
    # A call grows with the companies when c01's own rows rise from 5 to 10 companies (the spread between two companies
    # at one size is no rise): ONE LACKS line with its numbers a call, each the look's row; no rise is judged red here.
    lacks = []
    # A hook of the recall on the filled vault (each company's first after the fill) over the kit's limit or over twice
    # the others' median is no red of this check (the clock judges c10 at the same fill) but prints its LACKS line.
    for n in sorted(clock):
        for k, what in ((0, "hook start"), (1, "hook end")):
            t, others = clock[n][k], [clock[o][k] for o in sorted(clock) if o != n]
            if others and (t > limit or t > 2 * statistics.median(others)):
                lacks.append(f"LACKS: {n}'s {what} of the recall, its first on the filled vault, took {t:.2f} s ("
                             + (f"over the kit's limit {limit:.0f} s; " if t > limit else "") + f"over twice the others' median {statistics.median(others):.2f} s: "
                             + ", ".join(f"{x:.2f}" for x in others) + " s)")
    for kind in ("start_rows", "end_rows"):
        what = "hook start" if kind == "start_rows" else "hook end"
        a5, a10 = rows[5]["first"][kind], rows[10]["first"][kind]
        print(f"rows: {what}: at 5 companies c01 {a5}, c05 {rows[5]['last'][kind]}; at 10 companies c01 {a10}, c10 {rows[10]['last'][kind]}"
              f" (c01 {a10 - a5:+d} from 5 to 10 companies; c10 minus c01 at 10: {rows[10]['last'][kind] - a10:+d})")
        if a10 > a5:
            lacks.append(f"LACKS: the {what} (all its reads) grows with the companies: c01 {a5} rows at 5 companies, {a10} at 10 ({a10 - a5:+d}); c05 {rows[5]['last'][kind]} at 5, c10 {rows[10]['last'][kind]} at 10")
    f5, f10, l10 = rows[5]["first_by_call"], rows[10]["first_by_call"], rows[10]["by_call"]
    print("rows by call: c01 at 5 companies, c01 at 10, c10 at 10: " + ", ".join(f"{a} {f5.get(a)}/{f10.get(a)}/{l10.get(a)}" for a in f10)
          + f" (in all {sum(f5.values())}/{sum(f10.values())}/{sum(l10.values())})")
    for a in f10:
        if f5.get(a) is not None and f10[a] > f5[a]:
            lacks.append(f"LACKS: {a} (a read of the hook start) grows with the companies: c01 {f5[a]} rows at 5 companies, {f10[a]} at 10 ({f10[a] - f5[a]:+d}); c10 {l10.get(a)} at 10")
    for what, cases in sorted(joint.items()):
        lacks.append(f"LACKS: {what} of another company's room answers an empty page (no turn, no head), not a refusal by its name, in {len(cases)} cases"
                     f" (e.g. {cases[0]}): the keeper tests pin that page (TALK-N10, q55) and the core's roster read cannot tell a room of the reader's"
                     " at another place from one not its own (q175)")
    for line in lacks:
        print(line)
    if bad:
        late.append("the clock: " + "; ".join(bad))
    if late:
        raise Red("; ".join(late))
    fillnote = f"{min(counts.values())} to {max(counts.values())} turns a room"
    print(f"ten companies: green: ten companies share one vault apart and in time (ten moved in by one command with a handover each, three turns each through the kit, {fillnote}; every hook start its own alone; {len(tried) - sum(len(v) for v in joint.values())} cross reads and 180 cross posts refused by name, {sum(len(v) for v in joint.values())} answered an empty page; c10's median hook start {st10:.2f} s and end {et10:.2f} s at the same fill, within {limit:.0f} s and twice c01's {st1:.2f} s and {et1:.2f} s); {len(lacks)} LACKS line{'' if len(lacks) == 1 else 's'}")


if __name__ == "__main__":
    try:
        if sys.argv[1] == "turns":
            turns(sys.argv[2])
        elif sys.argv[1] == "rows":
            rows_at(int(sys.argv[2]))
        else:
            after()
    except Red as e:
        print(f"{'red: ' if sys.argv[1] == 'turns' else 'ten companies: red, '}{e}")
        sys.exit(1)
    except Exception as e:
        print(f"{'red: ' if sys.argv[1] == 'turns' else 'ten companies: red, '}{type(e).__name__}: {e}")
        sys.exit(1)
