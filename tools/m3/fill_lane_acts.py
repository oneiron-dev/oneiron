#!/usr/bin/env python3
"""fill_lane_acts.py <owner door> <seats door> <program> <table place> <tasks file> <repo> <seat key folder>... (row
m3-readback-check-fills-the-whole-table): the rest of the history a night of landings leaves on a check's OWN throwaway
vault, after tools/m3/fill_history.py made its rows: the lane's acts, each by the verb the lane tool calls, as the
builder (its own key at the seats' side, proved: `<program> --as <key folder> prove <names>`, as `lane.sh` calls with a
builder's two inputs) or as the Owner where the lane calls as the Owner, asked through the door's `calls`, a batch a
request. <tasks file>: "<line> <task>" a row, as fill_history.py writes it. The row i is held by the seat i mod n.
  claims     tasks.take of the rows 0..199 by their seats (200);
  hand-ins   program.hand_in of the rows 0..149 by their holders: repo <repo>, branch row/<line>, head a commit of <repo>
             made here on that branch (150);
  landings   the rows 0..119: program.restore_landing as the Owner (the landed record lane.sh import keeps: landed at the
             commit from the branch; nothing merged or pushed), then tasks.finish by the holder with the result
             "landed at <commit> from <branch>", as the landing closes a row (lane.sh land) (120);
  reopens    tasks.give_back of the rows 120..149 by their holders, "reopened on the lane's table: <why>", as the relay
             gives a reopen (30);
  questions  tasks.ask on the rows 150..189 by their holders, the Owner asked (40); the Owner answers 30 of them, the
             rows 150..179 (tasks.answer, "answered").
Prints one line counting each kind. Exit 1 with the first refusal or a call not done."""
import json, os, secrets, socket, subprocess, sys

CLAIMS, HANDINS, LANDINGS, REOPENS, QUESTIONS, ANSWERED = 200, 150, 120, 30, 40, 30
BATCH = 50


def ask(door, method, params):
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(600)
    s.connect(door)
    s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
    line = s.makefile("rb").readline()
    s.close()
    return json.loads(line)


def found(d, key):
    """The first text under `key` anywhere in d, else None."""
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


def calls(door, verb, items, key=None):
    """Each (place, args) of `verb` through the door's `calls`, BATCH a request; with a key folder each call proved by it.
    The outputs in order; exit 1 with the first answer that is not done."""
    out = []
    for i in range(0, len(items), BATCH):
        part = [{"verb": verb, "place": p, "args": a} for p, a in items[i:i + BATCH]]
        if key:
            names = [secrets.token_hex(32) for _ in part]
            r = subprocess.run([PROGRAM, "--as", key, "prove", *names], capture_output=True, text=True, timeout=600, stdin=subprocess.DEVNULL,
                               env={"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": SEATS})
            proofs = [ln for ln in r.stdout.splitlines() if ln.strip()]
            if r.returncode != 0 or len(proofs) != len(names):
                sys.exit(f"fill_lane_acts: prove of {len(names)} calls of {verb}: exit {r.returncode}: {' '.join((r.stderr or r.stdout).split())[:200]}")
            for p, n, proof in zip(part, names, proofs):
                p["call"], p["as"] = n, json.loads(proof)
        got = ask(SEATS if key else OWNER, "calls", {"calls": part})
        answers = (got.get("result") or {}).get("answers")
        if not isinstance(answers, list) or len(answers) != len(part):
            sys.exit(f"fill_lane_acts: the door did not answer each of {len(part)} calls of {verb}: {json.dumps(got)[:300]}")
        for a in answers:
            r = a.get("result")
            if "error" in a or not isinstance(r, dict) or r.get("answer") != "done":
                e = a.get("error") if isinstance(a.get("error"), dict) else {}
                sys.exit(f"fill_lane_acts: {verb} not done: {e.get('message') or json.dumps(a)[:300]} ({json.dumps((e.get('data') or {}).get('word'))})")
            out.append(r.get("output"))
    return out


def by_seat(verb, rows, args):
    """`verb` of each row by its holder seat, at the table's place: the count done."""
    n = 0
    for k, key in enumerate(KEYS):
        mine = [r for r in rows if r % len(KEYS) == k]
        n += len(calls(SEATS, verb, [(TABLE, args(r)) for r in mine], key))
    return n


OWNER, SEATS, PROGRAM, table, tasks_file, repo, *KEYS = sys.argv[1:]
if not KEYS:
    sys.exit(__doc__)
TABLE = json.loads(table)
TASK = [ln.split()[1] for ln in open(tasks_file).read().splitlines() if ln.strip()]
if len(TASK) < CLAIMS:
    sys.exit(f"fill_lane_acts: {len(TASK)} rows made, {CLAIMS} claims asked")
line = lambda r: f"row-{r:03d}"
# the heads handed in: a commit a row on its branch row/<line> of the repository <repo>
git = lambda *a: subprocess.run(["git", "-C", repo, "-c", "user.name=fixture", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false", *a],
                                capture_output=True, text=True, check=True, stdin=subprocess.DEVNULL).stdout.strip()
subprocess.run(["git", "init", "-q", "-b", "main", repo], check=True, stdin=subprocess.DEVNULL)
git("commit", "-q", "--allow-empty", "-m", "main")
base = git("rev-parse", "HEAD")
tree = git("rev-parse", "HEAD^{tree}")
HEAD = {}
for r in range(HANDINS):
    HEAD[r] = git("commit-tree", tree, "-p", base, "-m", f"{line(r)}: its piece")
    git("update-ref", f"refs/heads/row/{line(r)}", HEAD[r])
LANDED = {r: HEAD[r] for r in range(LANDINGS)}   # landed as it was handed in: the squash names its head

claims = by_seat("tasks.take", range(CLAIMS), lambda r: {"task": TASK[r]})
handins = by_seat("program.hand_in", range(HANDINS), lambda r: {"work": TASK[r], "repo": repo, "branch": f"row/{line(r)}", "head": HEAD[r]})
calls(OWNER, "program.restore_landing", [(TABLE, {"work": TASK[r], "branch": f"row/{line(r)}", "commit": LANDED[r]}) for r in range(LANDINGS)])
landings = by_seat("tasks.finish", range(LANDINGS), lambda r: {"task": TASK[r], "attempt": None, "result": f"landed at {LANDED[r][:10]} from row/{line(r)}", "behind": None, "judged": None})
reopens = by_seat("tasks.give_back", range(LANDINGS, LANDINGS + REOPENS), lambda r: {"task": TASK[r], "text": f"reopened on the lane's table: a merge conflict onto rebuild in tools/m3/{line(r)}.sh"})
owner = found(calls(OWNER, "tasks.get", [(TABLE, {"task": TASK[0]})])[0], "owner")
if not owner:
    sys.exit("fill_lane_acts: tasks.get of the first row names no owner")
qrows = list(range(HANDINS, HANDINS + QUESTIONS))
asks = {}
for k, key in enumerate(KEYS):
    mine = [r for r in qrows if r % len(KEYS) == k]
    outs = calls(SEATS, "tasks.ask", [(TABLE, {"task": TASK[r], "spec": {
        "what": f"{line(r)}: does the readback of a whole night's table stay within the minute?\nMeanwhile I build it and say so in the hand-in.",
        "options": [{"id": "answered", "then": "go on as the answer says"}], "rec": None, "who": [owner], "need": 0, "decide": "First",
        "until": None, "default": "Proceed", "consult": False}}) for r in mine], key)
    for r, o in zip(mine, outs):
        asks[r] = found(o, "ask")
        if not asks[r]:
            sys.exit(f"fill_lane_acts: tasks.ask on {line(r)} answered no ask: {json.dumps(o)[:300]}")
answered = len(calls(OWNER, "tasks.answer", [(TABLE, {"ask": asks[r], "option": "answered", "evidence": []}) for r in qrows[:ANSWERED]]))
print(f"{claims} claims, {handins} hand-ins, {landings} landings, {reopens} reopens, {len(asks)} questions of which {answered} answered, by {len(KEYS)} seats")
