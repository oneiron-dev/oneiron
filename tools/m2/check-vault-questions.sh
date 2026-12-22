#!/usr/bin/env bash
# check-vault-questions.sh: THE LANE'S QUESTIONS, PROJECTED FROM THE VAULT ONTO A PRIVATE COPY OF A q204-SHAPED TABLE
# (row record-and-project-lane-questions). Disposable: a throwaway folder of its own, no vault, no program, no unit, no ssh,
# and the lane's own table is never named. It writes a table in the lane's sqlite form (tools/m2/table_import.sh's
# columns: the build rows parts and r31; the question q204 about parts, default steel, open; the question q205 about r31,
# which the table alone says answered), copies it with tools/m2/lane_questions.py (copy), and projects onto the copy the
# vault's reads of the table's place in the door's form (tasks.list, tasks.brief, tasks.tries, tasks.questions), as
# hosts/home/tests/table_evidence.rs drives the vault itself (the seat's one act that answers a question):
#   answered  q204 asked by its asker, edited, answered by the seat look in one act (the brief's third revision, the answer
#             whole): the copy's q204 reads answered, the question as edited, about parts, default steel, the answer whole
#             byte for byte, its place kept, its asker and its answering seat beside it; q205 reads open, as the vault holds
#             it (the table's own answer is no accepted fact); the build rows as they were; the two genuine asks apart, in
#             the order of their ids, and no row of the table;
#   replay    the same read again records no new event and changes nothing;
#   reopened  q204 reopened in the vault: open, its answer, its revision, its asker and its answering seat kept, the reopen
#             recorded once;
#   rebuild   a new copy with the newest read alone gives the same questions, authors, asks and events;
#   stops     two tasks of q204, a closing result that does not say the brief's answer, q204 another vault's task, asks out
#             of the order of their ids: each stops and writes nothing; a read that is not whole is refused, nothing written;
#   live      the table itself is refused as no private copy, and stays byte for byte as it was through every case.
#   bash tools/m2/check-vault-questions.sh
# One line a case, then the last line: "check-vault-questions: green (...)" or "check-vault-questions: red: <why>".
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/check-vault-questions.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "check-vault-questions: red: $1"; exit 1; }
lq() { python3 -I "$HERE/lane_questions.py" "$@"; }
digest() { sha256sum "$1" | cut -c1-64; }
# the content of a table file, read only
content() { python3 -I -c 'import sqlite3, sys; d = sqlite3.connect("file:" + sys.argv[1] + "?mode=ro", uri=True); print("\n".join(d.iterdump()))' "$1" | sha256sum | cut -c1-64; }

# the table and the vault's reads; $T/expect.py judges a copy's `show` against what the vault holds
python3 -I - "$T" <<'PY' || red "the private table and the vault's reads were not written"
import hashlib, json, os, sqlite3, sys
t = sys.argv[1]
def i(label): return "01" + hashlib.sha256(("check-vault-questions " + label).encode()).hexdigest()
OWNER, ASKER, SEAT, BUILDER = i("owner"), i("asker"), i("look"), i("b1")
PARTS, R31, Q204, Q205, R1 = i("parts"), i("r31"), i("q204"), i("q205"), i("q204 answered")
ASKS = sorted([i("ask one"), i("ask two")])
FIRST = "Which bearing goes into the row parts?\nSteel holds the load; ceramic runs cooler."
EDITED = "Which bearing goes into the row parts, steel or ceramic?\nThe second shift runs them hot."
ANSWER = "ceramic: the row parts run hot under the second shift.\n" + "".join(
    f"{n}: the ceramic bearing stays; Lager {n} bleibt kühl, 軸受 {n}.\n" for n in range(1, 61))
def mark(about): return f"a question of the lane's table about {about}: answered by the Owner, never taken"
c = sqlite3.connect(os.path.join(t, "table.sqlite"))
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
c.executemany("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", [
    ("parts", "build", 1, "7", "the piece of parts", "true", "", "", "", "claimed", "b1", "", "", "", "", ""),
    ("q204", "question", 2, "7", "", "", "", "", "", "open", "", "", FIRST, "parts", "steel", ""),
    ("q205", "question", 3, "7", "", "", "", "", "", "answered", "", "", "Does r31 wait on the owner's word?", "r31", "carry on", "yes, said in the hall"),
    ("r31", "build", 4, "7", "the piece of r31", "true", "", "", "q205", "open", "", "", "", "", "", "")])
c.commit(); c.close()
def seen(task, line, role, state, owner, result=None):
    return {"task": task, "line": line, "role": role, "state": state, "owner": owner, "open_to_take": False, "result": result}
def brief(task, revision, objective, limits, means, order):
    return {"output": {"task": task, "revision": revision, "newest": revision, "priority": order, "brief": {
        "objective": objective, "intent": "unblocks step 7", "limits": limits, "read_first": [], "done_means": means, "ask_when": []}}}
def tries(task, state, made_by, made_at, results):
    return {"task": task, "state": state, "tries": [], "made_by": made_by, "made_at": made_at, "results": results,
            "declined": [], "dispositions": [], "pauses": []}
def result(closes, aside=None):
    return {"result": R1, "attempt": None, "outcome": "Done", "by": SEAT, "at": 5000, "text": "answered: " + ANSWER,
            "closes": closes, "set_aside": aside}
def ask(aid, what, at):
    return {"ask": aid, "row": PARTS, "row_line": "parts", "question": what, "asker": BUILDER, "asked_at": at,
            "meanwhile": "Proceed", "state": "Asked", "answer": None, "until": None}
ASKED = [ask(ASKS[0], "Which way first?", 3000), ask(ASKS[1], "And after that?", 3100)]
def read(state="Done", results=None, q204=Q204, means=("steel", ANSWER), asks=ASKED, extra=(), unreadable=0):
    results = [result(True)] if results is None else results
    closing = {"outcome": "Done", "text": "answered: " + ANSWER, "attempt": None, "by": SEAT, "behind": None, "judged": None}
    tasks = [[0, seen(PARTS, "parts", "Task", "Taken", OWNER)], [0, seen(q204, "q204", "Task", state, ASKER, closing if state == "Done" else None)],
             [0, seen(Q205, "q205", "Task", "Open", OWNER)], [0, seen(R31, "r31", "Task", "Open", OWNER)]]
    tasks += [[0, seen(a["ask"], a["question"], "Ask", "Asked", BUILDER)] for a in asks] + [[0, x] for x in extra]
    return {"lists": [{"output": {"tasks": tasks, "more": False, "unreadable": unreadable, "next": None}}],
            "briefs": {PARTS: brief(PARTS, 1, "the piece of parts", [], ["true", ""], 1),
                       q204: brief(q204, 3, EDITED, [mark("parts")], list(means), 2),
                       Q205: brief(Q205, 1, "Does r31 wait on the owner's word?", [mark("r31")], ["carry on", ""], 3),
                       R31: brief(R31, 1, "the piece of r31", [], ["true", ""], 4),
                       **{x["task"]: brief(x["task"], 1, FIRST, [mark("parts")], ["steel", ""], 5) for x in extra}},
            "tries": {PARTS: tries(PARTS, "Taken", OWNER, 100, []), q204: tries(q204, state, ASKER, 1000, results),
                      Q205: tries(Q205, "Open", OWNER, 1100, []), R31: tries(R31, "Open", OWNER, 120, []),
                      **{x["task"]: tries(x["task"], "Open", ASKER, 1200, []) for x in extra}},
            "questions": {"output": {"questions": asks}}}
reopen = {"by": SEAT, "at": 7000, "why": "the parts changed: answer again"}
reads = {"answered": read(), "reopened": read(state="Open", results=[result(False, reopen)]),
         "twice": read(extra=[seen(i("q204 again"), "q204", "Task", "Open", ASKER)]),
         "unsaid": read(means=("steel", "steel after all")), "other": read(q204=i("q204 of another vault")),
         "unordered": read(asks=ASKED[::-1]), "partial": read(unreadable=1)}
for name, value in reads.items():
    json.dump(value, open(os.path.join(t, name + ".json"), "w"), ensure_ascii=False)
expect = f'''import json, sqlite3, sys
case, shown, table, copy = sys.argv[1:5]
got = json.load(open(shown))
def say(why): print(why); sys.exit(1)
q = {{x["id"]: x for x in got["questions"]}}
q204, q205 = q.get("q204") or {{}}, q.get("q205") or {{}}
want = dict(state="answered" if case == "answered" else "open", question={EDITED!r}, about="parts", default_meanwhile="steel",
            answer={ANSWER!r}, position=2, task={Q204!r}, revision=3, vault_order=2, asker={ASKER!r}, asked_at=1000,
            answered_by={SEAT!r}, answered_at=5000)
for k, v in want.items():
    if q204.get(k) != v: say(f"q204's {{k}} reads {{str(q204.get(k))[:60]!r}}, the vault holds {{str(v)[:60]!r}}")
if (q205.get("state"), q205.get("answer"), q205.get("default_meanwhile"), q205.get("about"), q205.get("asker"), q205.get("answered_by")) != ("open", "", "carry on", "r31", {OWNER!r}, None):
    say(f"q205 does not read as the vault holds it: {{q205}}")
if got["kinds"] != [dict(kind="build", rows=2), dict(kind="question", rows=2)]: say(f"the copy's rows are not the table's: {{got['kinds']}}")
cols = "id, kind, position, steps, piece, done_cmd, done_expect, take_first, depends_on, state, claimed_by, landed_commit, question, about, default_meanwhile, answer"
build = lambda f: sqlite3.connect("file:" + f + "?mode=ro", uri=True).execute(f"select {{cols}} from rows where kind = 'build' order by id").fetchall()
if build(table) != build(copy): say("a build row of the copy changed")
asks = [(a["ask"], a["position"], a["row"], a["row_line"], a["asker"]) for a in got["asks"]]
if asks != [({ASKS[0]!r}, 1, {PARTS!r}, "parts", {BUILDER!r}), ({ASKS[1]!r}, 2, {PARTS!r}, "parts", {BUILDER!r})]:
    say(f"the asks are not kept apart in the order of their ids: {{asks}}")
events = sorted((e["event"].split(":")[0], e["row"], e["kind"], e["by"], e["at"]) for e in got["events"])
want = [("asked", "q204", "asked", {ASKER!r}, 1000), ("asked", "q205", "asked", {OWNER!r}, 1100),
        ("result", "q204", "answered", {SEAT!r}, 5000), ("revision", "q204", "revised", None, None), ("revision", "q205", "revised", None, None)]
if case in ("reopened", "rebuilt"): want = sorted(want + [("set_aside", "q204", "reopened", {SEAT!r}, 7000)])
if events != want: say(f"the events are not each accepted event once: {{events}}")
answered = [e for e in got["events"] if e["kind"] == "answered"]
if [e["text"] for e in answered] != ["answered: " + {ANSWER!r}]: say("the answer's event does not hold the answer whole")
print("ok")
'''
open(os.path.join(t, "expect.py"), "w").write(expect)
open(os.path.join(t, "answer.bytes"), "w").write(str(len(ANSWER.encode())))
PY
before=$(digest "$T/table.sqlite")
judge() { lq show "$T/$2" > "$T/$1.shown" || red "show of the copy $2 failed: $(head -c 300 "$T/$1.shown")"
  python3 -I "$T/expect.py" "$1" "$T/$1.shown" "$T/table.sqlite" "$T/$2" > "$T/$1.judged" 2>&1 || red "$1: $(head -c 400 "$T/$1.judged")"; }

# answered
lq copy "$T/table.sqlite" "$T/copy.sqlite" > "$T/copy.out" || red "the private copy was not made: $(cat "$T/copy.out")"
lq project "$T/copy.sqlite" "$T/answered.json" > "$T/answered.out" || red "the answered read was not projected: $(cat "$T/answered.out")"
grep -q ' 5 new event(s)' "$T/answered.out" || red "the answered read did not record its five events: $(cat "$T/answered.out")"
judge answered copy.sqlite
echo "answered: q204 answered, the question as edited, about parts, default steel, the answer whole ($(cat "$T/answer.bytes") bytes), asker and seat kept; q205 open as the vault holds it; two asks apart in id order"

# replay
was=$(content "$T/copy.sqlite")
lq project "$T/copy.sqlite" "$T/answered.json" > "$T/replay.out" || red "the replay was not projected: $(cat "$T/replay.out")"
grep -q ' 0 new event(s)' "$T/replay.out" || red "a replay recorded events again: $(cat "$T/replay.out")"
[ "$(content "$T/copy.sqlite")" = "$was" ] || red "a replay of the same read changed the copy"
echo "replay: the same read again: no new event, the copy unchanged"

# reopened
lq project "$T/copy.sqlite" "$T/reopened.json" > "$T/reopened.out" || red "the reopened read was not projected: $(cat "$T/reopened.out")"
grep -q ' 1 new event(s)' "$T/reopened.out" || red "the reopen was not recorded once: $(cat "$T/reopened.out")"
judge reopened copy.sqlite
lq project "$T/copy.sqlite" "$T/reopened.json" | grep -q ' 0 new event(s)' || red "a replay of the reopen recorded it again"
echo "reopened: q204 open again, its answer, revision 3, asker and answering seat kept, the reopen recorded once"

# rebuild
lq copy "$T/table.sqlite" "$T/again.sqlite" > /dev/null && lq project "$T/again.sqlite" "$T/reopened.json" > "$T/again.out" \
  || red "the rebuilt copy was not made: $(cat "$T/again.out" 2> /dev/null)"
judge rebuilt again.sqlite
python3 -I -c 'import json, sys
a, b = (json.load(open(f)) for f in sys.argv[1:3])
strip = lambda g: (g["questions"], g["asks"], g["kinds"], sorted((e["event"], e["kind"], e["by"], e["at"], e["text"]) for e in g["events"]))
sys.exit(strip(a) != strip(b))' "$T/reopened.shown" "$T/rebuilt.shown" || red "the rebuilt copy differs from the copy kept through each read"
echo "rebuild: a new copy from the newest read alone reads as the copy kept through every read"

# stops
was=$(content "$T/copy.sqlite")
for case in "twice:two tasks are the question q204" "unsaid:q204: its closing result does not say the answer its brief holds" \
    "other:q204 was the vault's task" "unordered:tasks.questions did not give the asks once each, in the order of their ids"; do
  why=${case#*:}; case=${case%%:*}
  lq project "$T/copy.sqlite" "$T/$case.json" > "$T/$case.out"; rc=$?
  [ "$rc" = 3 ] && grep -qF "lane questions stopped, nothing written: $why" "$T/$case.out" || red "$case did not stop for its own reason (exit $rc): $(cat "$T/$case.out")"
  [ "$(content "$T/copy.sqlite")" = "$was" ] || red "$case stopped but wrote the copy"
done
lq project "$T/copy.sqlite" "$T/partial.json" > "$T/partial.out"; rc=$?
[ "$rc" = 1 ] && [ "$(content "$T/copy.sqlite")" = "$was" ] || red "a read that is not whole was not refused untouched (exit $rc): $(cat "$T/partial.out")"
echo "stops: two tasks of q204, an unsaid answer, another vault's q204 and asks out of id order stop; a partial read is refused; nothing written"

# live
lq project "$T/table.sqlite" "$T/answered.json" > "$T/live.out"; rc=$?
[ "$rc" = 1 ] && grep -q 'no private copy' "$T/live.out" || red "the table itself was not refused (exit $rc): $(cat "$T/live.out")"
lq copy "$T/table.sqlite" "$T/copy.sqlite" > "$T/over.out"; rc=$?
[ "$rc" = 1 ] || red "a copy over a copy that stands was not refused (exit $rc)"
[ "$(digest "$T/table.sqlite")" = "$before" ] || red "the table itself changed"
echo "live: the table itself refused as no private copy, and byte for byte as it was"

# module: import lane_questions and test project(db, rows, questions, events) on a fresh in-memory sqlite connection
python3 -I - "$HERE" <<'PY' || red "module project(db, rows, questions, events) check failed"
import inspect, sqlite3, sys
sys.path.insert(0, sys.argv[1])
import lane_questions

sig = inspect.signature(lane_questions.project)
assert list(sig.parameters) == ["db", "rows", "questions", "events"], f"bad signature: {sig}"

rows = [
    {"id": "q204", "kind": "question", "order": 2, "question": "Edited Q?", "about": "parts",
     "default": "steel", "answer": "ceramic\nline 2", "asked_by": "seat-asker",
     "answered_by": "seat-look", "revision": 3, "state": "answered", "task": "task-q204"},
    {"id": "parts", "kind": "build", "order": 1, "piece": "build parts", "state": "open", "task": "task-parts"},
]
questions = [
    {"ask": "ask-02", "question": "Second ask?"},
    {"ask": "ask-01", "question": "First ask?"},
]
events = [
    {"basis": "b-ask", "id": "q204", "kind": "asked", "by": "seat-asker", "accepted": True},
    {"basis": "b-refused", "id": "q204", "kind": "answered", "by": "rogue", "accepted": False, "answer": "BOGUS-UNACCEPTED"},
    {"basis": "b-ans", "id": "q204", "kind": "answered", "by": "seat-look", "accepted": True, "answer": "ceramic\nline 2"},
]

db = sqlite3.connect(":memory:")
ret = lane_questions.project(db, rows, questions, events)
assert ret is None or isinstance(ret, (dict, list)), f"bad return type: {type(ret)}"

def read_all(conn):
    out = {}
    for (tbl,) in conn.execute("select name from sqlite_master where type = 'table' order by name"):
        cur = conn.execute(f"select rowid, * from {tbl} order by rowid")
        names = [d[0] for d in cur.description]
        out[tbl] = [dict(zip(names, r)) for r in cur.fetchall()]
    return out

snap1 = read_all(db)
all_rows = [r for tbl_rows in snap1.values() for r in tbl_rows]

# One legacy row holding id, question, about, default, answer, asker, answered-by and int order together
legacy = [r for r in all_rows if r.get("id") == "q204" and any(k in r for k in ("question", "answer", "about"))]
assert len(legacy) == 1, f"expected 1 legacy row, got {legacy}"
q = legacy[0]
assert q["kind"] == "question"
assert q["question"] == "Edited Q?"
assert q["about"] == "parts"
assert q["default_meanwhile"] == "steel"
assert q["answer"] == "ceramic\nline 2"
assert q["asked_by"] == "seat-asker"
assert q["answered_by"] == "seat-look"
assert type(q["position"]) is int and q["position"] == 2

builds = [r for r in all_rows if r.get("id") == "parts"]
assert len(builds) == 1 and builds[0]["kind"] == "build" and type(builds[0]["position"]) is int

# Genuine asks in ascending ask-id order by rowid, carrying no "build" kind
ask_rows = [r for r in all_rows if "ask" in r]
assert [r["ask"] for r in ask_rows] == ["ask-01", "ask-02"], f"asks order wrong: {ask_rows}"
assert [r["rowid"] for r in ask_rows] == sorted(r["rowid"] for r in ask_rows)
assert all(r.get("kind") != "build" for r in ask_rows)

# Accepted bases only; no unaccepted basis or answer anywhere
ev_rows = [r for r in all_rows if "basis" in r]
assert [r["basis"] for r in ev_rows] == ["b-ask", "b-ans"], f"bad bases: {ev_rows}"
for r in all_rows:
    for v in r.values():
        assert v != "b-refused" and v != "BOGUS-UNACCEPTED", f"unaccepted leaked: {r}"

# Second call with identical inputs: counts unchanged
lane_questions.project(db, rows, questions, events)
snap2 = read_all(db)
all_rows2 = [r for tbl_rows in snap2.values() for r in tbl_rows]
assert len([r for r in all_rows2 if r.get("id") == "q204" and any(k in r for k in ("question", "answer", "about"))]) == 1
assert [r["ask"] for r in all_rows2 if "ask" in r] == ["ask-01", "ask-02"]
assert [r["basis"] for r in all_rows2 if "basis" in r] == ["b-ask", "b-ans"]

# Ambiguity on fresh db rolls back completely
bad_db = sqlite3.connect(":memory:")
try:
    lane_questions.project(bad_db, [rows[0], rows[0]], questions, events)
    raise AssertionError("duplicate row id did not stop")
except lane_questions.Stop:
    pass
assert bad_db.execute("select name from sqlite_master where type = 'table'").fetchall() == []
PY
echo "module: project(db, rows, questions, events) on a fresh in-memory sqlite connection green (legacy, build, sorted asks, accepted-only events, idempotent replay, rollback on ambiguity)"
echo "check-vault-questions: green (answered, replay, reopened, rebuild, stops, live and module on a private copy of a q204-shaped table)"
