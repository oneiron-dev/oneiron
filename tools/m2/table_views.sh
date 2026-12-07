#!/usr/bin/env bash
# table_views.sh: THE TABLE'S FOUR VIEWS, READ THROUGH THE DOOR (row m3-table-views-inside). Sourced after lane.sh (its
# lane_read_table: tasks.list, tasks.brief, tasks.tries, program.landing and the roster's notes.list at the table's
# place, read until one moment of the table stands), it defines lane_views and does nothing else. A view is a read: it
# calls no verb that writes, and it takes no lock of the lane's (no table.lock, no landing's hold): what the caller's key
# is not let read at the door is in no view (direction 7: a held row is read by its holder and the Owner alone).
#   lane_views <out> next|claims|stuck|changed [<ms>]   with the caller's key: the Owner's at A's door, or a seat's own
#                                                       (SEAT_ONLY=1, KA its key folder, SEAT_A the seats' side)
# One line a row in <out>, the rows in the table's order (by order, then id) unless said:
#   next     the rows open to take, their dependencies landed (or closed):     next <id> order <n> attempts <n>
#   claims   the rows claimed or handed in, by whom, since when, which try:   claim <id> <claimed|handed_in> by <who>
#            since <time> try <n>[ branch <branch>]
#   stuck    the rows held by a seat that has ended (the roster at the table's place says "lane builder <name> ended",
#            written by the Owner or by that seat), or held with no hand-in and no open question about them for longer
#            than <ms> (the caller's time; none given: only ended seats):     stuck <id> by <who> since <time>: <why>
#   changed  every add, claim, reopen (a try given back), landing, close and answer at or after <ms> (since the epoch;
#            none given: all), with who and when, in the order of their times: <event> <id> by <who> at <time>
# <who> is the builder's name (lane_read_table's: the attachments, the roster), "owner" for the owner of the table's
# rows, else the person's id; <time> is UTC, to the millisecond. Not in a view yet: the time of a hand-in
# (program.landing keeps none) and a commit made before the hand-in (no read of the vault gives one).
lane_views() {
  local out=$1 view=$2 arg=${3:-}
  case "$view" in next|claims|stuck|changed) ;; *) WHY="no view $view: next, claims, stuck or changed"; return 1 ;; esac
  lane_read_table "$T/views.rows.json" || return 1
  python3 -I - "$T/views.rows.json" "$T/door" "$FA" "$SEAT_WHO" "$view" "$arg" "$(date +%s%3N)" > "$out" 2> "$T/views.err" <<'PY' \
    || { WHY="the view $view was not made from the door's read: $(first "$T/views.err")"; return 1; }
import datetime, glob, json, os, re, sys
rows_f, d, fa, seat_who, view, arg, now = sys.argv[1:8]
now = int(now)
def output(f):
    try: x = json.load(open(f))
    except Exception: return None
    return x.get("output", x) if isinstance(x, dict) else x
rows = json.load(open(rows_f))
tasks = [t for f in sorted((f for f in glob.glob(d + "/list/list.*") if f.rsplit(".", 1)[1].isdigit()), key=lambda f: int(f.rsplit(".", 1)[1])) for (_, t) in output(f)["tasks"]]
task_of = {t["line"]: t for t in tasks}
owners = {t.get("owner") for t in tasks if t.get("owner")}
who = {}
for f in (glob.glob(os.path.join(fa, "lead-*.made")) if fa else []):
    p = [l.split("=", 1)[1].strip() for l in open(f) if l.startswith("person=")]
    if p: who[p[0]] = os.path.basename(f)[len("lead-"):-len(".made")]
if "=" in seat_who: who.setdefault(seat_who.split("=", 1)[0], seat_who.split("=", 1)[1])
roster = output(d + "/roster") if isinstance(output(d + "/roster"), list) else []
NAMED, ENDED = re.compile(r"^lane builder (\S+) is the person (\S+)$"), re.compile(r"^lane builder (\S+) ended$")
for n in roster:
    m = NAMED.match(n.get("title") or "")
    if m and "lane-builder" in (n.get("tags") or []) and (n.get("writer") in owners or n.get("writer") == m.group(2)):
        who.setdefault(m.group(2), m.group(1))
name = lambda p: "owner" if p in owners else who.get(p, p)
# a seat has ended when the Owner, or that seat itself, wrote so at the table's place
ended = set()
for n in roster:
    m = ENDED.match(n.get("title") or "")
    if m and "lane-builder" in (n.get("tags") or []) and n.get("editor", n.get("writer")) == n.get("writer") and (n.get("writer") in owners or name(n.get("writer")) == m.group(1)):
        ended.add(m.group(1))
when = lambda ms: datetime.datetime.fromtimestamp(ms / 1000, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"
def tries(r):
    t = task_of.get(r["id"])
    return (output(d + "/tries." + t["task"]) or {}) if t else {}
def open_try(r):
    t = task_of.get(r["id"]) or {}
    return next((x for x in tries(r).get("tries") or [] if x.get("attempt") == t.get("attempt") and x.get("ended") is None), None)
state = {r["id"]: r["state"] for r in rows}
asked = {r["about"] for r in rows if r["kind"] == "question" and r["state"] == "open"}
# a question asked inside on a row (tasks.ask, its parent the row's task) and not yet answered is an open question about it
by_task = {t["task"]: t for t in tasks}
asked |= {by_task[t["parent"]]["line"] for t in tasks if t.get("role") == "Ask" and t.get("state") == "Asked" and t.get("parent") in by_task}
lines = []
if view == "next":
    for r in rows:
        deps = [x for x in (r["depends_on"] or "").split(",") if x]
        if r["kind"] == "build" and r["state"] == "open" and all(state.get(x) in ("landed", "closed") for x in deps) and not r.get("waits_outside"):
            lines.append("next %s order %s attempts %d" % (r["id"], r["order"] if r["order"] is not None else "-", r["attempts"]))
elif view == "claims":
    for r in rows:
        if r["kind"] == "build" and r["state"] in ("claimed", "handed_in"):
            tr = open_try(r)
            lines.append("claim %s %s by %s since %s try %s%s" % (r["id"], r["state"], r["claimed_by"] or "-", when(tr["at"]) if tr else "-",
                tr["number"] if tr else "-", " branch " + r["branch"] if r.get("branch") else ""))
elif view == "stuck":
    idle = int(arg) if arg else None
    for r in rows:
        if r["kind"] != "build" or r["state"] != "claimed":
            continue
        tr = open_try(r)
        since = tr["at"] if tr else None
        if r["claimed_by"] in ended:
            why = "its seat has ended"
        elif idle is not None and since is not None and r["id"] not in asked and now - since > idle:
            why = "held %d s with no hand-in or question" % ((now - since) // 1000)
        else:
            continue
        lines.append("stuck %s by %s since %s: %s" % (r["id"], r["claimed_by"] or "-", when(since) if since else "-", why))
elif view == "changed":
    since = int(arg) if arg else 0
    events = []
    for r in rows:
        tt = tries(r)
        if tt.get("made_at") is not None:
            events.append((tt["made_at"], "add", r["id"], tt.get("made_by")))
        for x in tt.get("tries") or []:
            events.append((x["at"], "claim", r["id"], x["by"]))
            e = x.get("ended")
            if not e or e.get("at") is None:
                continue
            if e["how"] == "GivenBack":
                events.append((e["at"], "reopen", r["id"], x["by"]))
            elif e["how"] == "Done":
                kind = "answer" if r["kind"] == "question" else "landing" if (e.get("text") or "").startswith("landed at ") else "close"
                events.append((e["at"], kind, r["id"], x["by"]))
    order = {"add": 0, "claim": 1, "reopen": 2, "landing": 3, "close": 3, "answer": 3}
    for at, ev, rid, by in sorted(events, key=lambda e: (e[0], order[e[1]], e[2])):
        if at >= since:
            lines.append("%s %s by %s at %s" % (ev, rid, name(by), when(at)))
sys.stdout.write("".join(l + "\n" for l in lines))
PY
}
