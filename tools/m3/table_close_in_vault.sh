#!/usr/bin/env bash
# table_close_in_vault.sh: A ROW THE TABLE CLOSES IS CLOSED IN THE VAULT IN ONE ACT, WHATEVER ITS STATE (row
# m3-table-close-is-closed-in-the-vault). Its OWN scratch vault on A (this machine) and B (a second host on this machine;
# no ssh), two builders attached as the lane attaches one (tools/m2/lane.sh), no unit, no lane or trial folder, no key
# printed. A table of six rows is imported (lane.sh import): c-open (open, never taken), c-taken (taken by b1), c-back
# (taken by b2 and given back with its state), c-base and c-wait (c-wait waits on c-base, which has no result) and
# c-handed (taken by b2 and handed in on its branch).
#   refusal  THE HOLE OF TUE 8 DEC 16:09, reproduced: the Owner's tasks.take of the row that waits on another (the lane's
#            `vault_seats done` of a row closed on the table, never taken) is refused tasks.not_in_that_state, "the task
#            is not ready: something it waits on has no result"; its whole text is printed;
#   close    the Owner closes each of the five with a reason in ONE act (tasks.steer Close: the reason its result with no
#            try, under his name), whatever it reads as: Open, Taken, Open again after a give-back, Open and not ready,
#            Taken and handed in;
#   list     the Owner's tasks.list at the table says each is closed (done by a result with no try), by him, and why;
#   start    each holder's hook start (b1 of c-taken, b2 of c-handed) shows the task closed, by him and why;
#   history  tasks.tries of each: the try by its builder, ended at the close with its reason (c-taken, c-handed) or by its
#            own give-back with its own words (c-back); who made the task; the hand-in of c-handed still reads handed-in;
#   refused  afterwards a take (by its holder, by another, by the Owner of the waiting row) is refused
#            tasks.not_in_that_state, naming the close, and a hand-in (by the holder of c-taken, by the builder who
#            handed c-handed in) is refused program.not_the_holder, the task closed; the hand-in that stood is not replaced;
#   kept     nothing is deleted: the six tasks stand at the table, c-base still open.
# THE CALLABLE MODE (row m3-table-close-helper-is-callable): the same close, of ONE row of a real table, at the vault's
# Owner door, with nothing made, built or scratched:
#   M1_PROGRAM=<oneiron> bash tools/m3/table_close_in_vault.sh --close <row> --reason <text> --table-state closed|landed --door <the Owner's door> --place <the table's place>
# <row> is the id the table knows the row by (the task's line, as a seat's take and finish find it), or the task's id.
# EVERY PAGE (row m3-table-close-helper-reads-every-page): a task's exact id (66 lowercase hex) is read whole with
# tasks.get at the table's place, no list; a row id, or an id tasks.get does not find there, is looked for in every page
# of tasks.list, its next cursor followed until there is none, and only after the last page is it tasks.not_found.
# The table's state is given, never guessed (a closed and a landed row can both read Open in the vault). closed: the
# Owner's tasks.steer Close at the table's place with the reason, from any state: exit 0 and ONE line "closed: task <id>
# (row <row>) from <state>, why: <reason>"; a task already closed (Done, Failed, Cancelled): exit 0, "already closed:
# task <id> (row <row>) reads <state>; nothing written". landed: refused by name, table.row_landed, nothing changed (take
# and finish close a landed row): exit 3. No task for the row: tasks.not_found on stderr, exit 4. A refusal of the
# vault: its answer printed WHOLE on stderr, exit 1; nothing is half done (the close is one act).
# THE REOPEN MODE (row m3-table-reopen-opens-the-vault-task): a row the table opens again is opened again in the
# vault, at the vault's Owner door, with nothing made, built or scratched:
#   M1_PROGRAM=<oneiron> bash tools/m3/table_close_in_vault.sh --reopen <row> --reason <text> --door <the Owner's door> --place <the table's place>
# It finds the row's task as --close finds it (the exact id with tasks.get, a row id in every page of tasks.list) and
# calls the Owner's act tasks.steer Reopen with the reason as what is left. A task that reads Done or Failed: exit 0 and
# ONE line "opened again: task <id> (row <row>) from <state>, now <state>, left: <reason>". A task that has not ended
# (Open, Assigned, Taken, Blocked, Unconfirmed, Forked): exit 0, "open already: task <id> (row <row>) reads <state>,
# held by <holder or nobody>; nothing changed" (a holder keeps it). No task for the row: tasks.not_found on stderr,
# exit 4, as --close answers. Any other answer of the door (a refusal, or a task that reads as cancelled): its answer
# WHOLE on stderr, exit 1; nothing is half done (the reopen is one act).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/table_close_in_vault.sh [--keep]
# One line a case, then the last line: "table close in vault: green (...)" or "table close in vault: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep or the callable mode's: this usage).
# M3 piece: 7
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
if [ "${1:-}" = --close ] || [ "${1:-}" = --reopen ]; then
  MODE=${1#--} ROW="" REASON="" STATE="" DOOR="" PLACE=""
  NAME="table $MODE in vault"
  while [ $# -gt 0 ]; do
    case "$1" in
      --close|--reopen) [ "$1" = "--$MODE" ] && [ $# -ge 2 ] || usage; ROW=$2; shift 2 ;;
      --reason) [ $# -ge 2 ] || usage; REASON=$2; shift 2 ;;
      --table-state) [ $# -ge 2 ] || usage; STATE=$2; shift 2 ;;
      --door) [ $# -ge 2 ] || usage; DOOR=$2; shift 2 ;;
      --place) [ $# -ge 2 ] || usage; PLACE=$2; shift 2 ;;
      *) usage ;;
    esac
  done
  [ -n "$ROW" ] && [ -n "$REASON" ] && [ -n "$DOOR" ] && [ -n "$PLACE" ] && [ -n "${M1_PROGRAM:-}" ] || usage
  if [ "$MODE" = reopen ]; then [ -z "$STATE" ] || usage; else case "$STATE" in
    landed) echo "table close in vault: refused, table.row_landed: the row $ROW is landed on the table; take and finish close a landed row in the vault; nothing changed" >&2; exit 3 ;;
    closed) ;;
    *) usage ;;
  esac; fi
  W=$(mktemp -d "${TMPDIR:-/tmp}/table-close.XXXXXX") || exit 1
  trap 'rm -rf "$W"' EXIT
  call() { ( cd "$W" && ONEIRON_DOOR=$DOOR timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" call "$1" --place "$PLACE" "$2" ); }
  found="" PAGES=0 SEEN=0 GOT=""
  # an exact task id: tasks.get at the table's place reads it whole (tasks.no_such_task when no task there has that id)
  if [[ "$ROW" =~ ^[0-9a-f]{66}$ ]]; then
    call tasks.get "{\"task\":\"$ROW\"}" > "$W/get" 2> "$W/get.err"
    found=$(python3 -I - "$W/get" <<'PY'
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: sys.exit(1)
if d.get("answer") != "done": sys.exit(1)
t = d.get("output", d)
print(t["task"], t.get("state"), t.get("holder") or "-")
PY
) || { found=""; GOT="tasks.get of the id answered: $(cat "$W/get" "$W/get.err" 2> /dev/null | head -c 300 | tr '\n\t' '  ')"; }
  fi
  # a row id, or an id tasks.get did not find: every page of tasks.list, its next cursor followed until there is none
  if [ -z "$found" ]; then
    AFTER=null
    while :; do
      PAGES=$((PAGES + 1))
      call tasks.list "{\"asked\":null,\"origin\":null,\"role\":null,\"live_only\":false,\"count\":0,\"after\":$AFTER,\"ready_only\":false}" > "$W/list" 2> "$W/list.err"
      page=$(python3 -I - "$W/list" "$ROW" <<'PY'
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: sys.exit(2)
if d.get("answer") != "done": sys.exit(2)
out = d.get("output", d)
tasks, hit = out.get("tasks") or [], ""
for item in tasks:
    t = item[-1] if isinstance(item, list) else item
    if sys.argv[2] in (t.get("line"), t.get("task")): hit = "%s %s %s" % (t["task"], t.get("state"), t.get("holder") or "-"); break
print(len(tasks), json.dumps(out.get("next")) if out.get("next") else "null", hit)
PY
)
      if [ $? != 0 ]; then { echo "$NAME: refused, the vault's tasks.list at the table's place (page $PAGES, after $AFTER):"; cat "$W/list" "$W/list.err"; } >&2; exit 1; fi
      read -r n next hit <<< "$page"
      SEEN=$((SEEN + n))
      if [ -n "$hit" ]; then found=$hit; break; fi
      [ "$next" = null ] && break
      if [ "$next" = "$AFTER" ]; then { echo "$NAME: refused, the vault's tasks.list at the table's place gave the same next cursor again after page $PAGES: $next"; } >&2; exit 1; fi
      AFTER=$next
    done
  fi
  if [ -z "$found" ]; then echo "$NAME: refused, tasks.not_found: no task at the table's place $PLACE is the row $ROW (every list page read: $PAGES page(s), $SEEN task(s)${GOT:+; $GOT}); nothing changed" >&2; exit 4; fi
  read -r TASK WAS HOLDER <<< "$found"
  if [ "$MODE" = reopen ]; then
    case "$WAS" in
      Open|Assigned|Taken|Blocked|Unconfirmed|Forked)
        [ "$HOLDER" = - ] && HOLDER=nobody
        echo "open already: task $TASK (row $ROW) reads $WAS, held by $HOLDER; nothing changed"; exit 0 ;;
    esac
    call tasks.steer "$(python3 -I -c 'import json, sys; print(json.dumps({"Reopen": {"task": sys.argv[1], "left": sys.argv[2]}}))' "$TASK" "$REASON")" > "$W/reopen" 2> "$W/reopen.err"
    rc=$?
    NOW=$(python3 -I -c 'import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
print(d.get("output", d).get("state"))' "$W/reopen" 2> /dev/null)
    if [ $rc != 0 ] || [ -z "$NOW" ]; then
      { echo "$NAME: refused, the vault's tasks.steer Reopen of task $TASK (row $ROW, from $WAS):"; cat "$W/reopen" "$W/reopen.err"; } >&2; exit 1
    fi
    echo "opened again: task $TASK (row $ROW) from $WAS, now $NOW, left: $REASON"
    exit 0
  fi
  case "$WAS" in Done|Failed|Cancelled) echo "already closed: task $TASK (row $ROW) reads $WAS; nothing written"; exit 0 ;; esac
  call tasks.steer "$(python3 -I -c 'import json, sys; print(json.dumps({"Close": {"task": sys.argv[1], "reason": sys.argv[2]}}))' "$TASK" "$REASON")" > "$W/close" 2> "$W/close.err"
  rc=$?
  if [ $rc != 0 ] || [ "$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1])).get("answer"))' "$W/close" 2> /dev/null)" != done ]; then
    { echo "table close in vault: refused, the vault's tasks.steer Close of task $TASK (row $ROW, from $WAS):"; cat "$W/close" "$W/close.err"; } >&2; exit 1
  fi
  echo "closed: task $TASK (row $ROW) from $WAS, why: $REASON"
  exit 0
fi
case "${1:-}" in ""|--keep) ;; *) usage ;; esac
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "table close in vault: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "b1 was not attached: $WHY"
lane_builder b2 || red "b2 was not attached: $WHY"
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
P1=$(person_of b1); P2=$(person_of b2)
[ -n "$P1" ] && [ -n "$P2" ] && [ "$P1" != "$P2" ] || red "the two builders have no persons of their own: ${P1:-none}, ${P2:-none}"
echo "seated: b1 ${P1:0:12} and b2 ${P2:0:12}, each at a place of its own with its room; the table at ${TABLE:0:12}"

# the table: six open rows, c-wait waiting on c-base
python3 -I - "$T/table.sqlite" <<'PY' || red "the six-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
rows = (("c-open", "a row never taken", ""), ("c-taken", "a row a seat takes", ""), ("c-back", "a row given back", ""),
        ("c-base", "the row another waits on", ""), ("c-wait", "a row that waits on another", "c-base"), ("c-handed", "a row handed in", ""))
for pos, (rid, piece, dep) in enumerate(rows, 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", piece, "true", "", "", dep, "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
declare -A TK
for r in c-open c-taken c-back c-base c-wait c-handed; do TK[$r]=$(task_of "$r"); [ -n "${TK[$r]}" ] || red "the import recorded no task for $r: $(first "$FA/imported")"; done

o() { oa call "$2" --place "$TABLE" "$3" > "$T/$1" 2> "$T/$1.err"; }
b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
refused_as() { ! isdone "$1" && grep -qF -- "$2" "$T/$1" "$T/$1.err"; }
why() { python3 -I -c 'import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: print(open(sys.argv[1]).read().strip()[:400]); sys.exit()
print(d.get("message") or d.get("answer") or json.dumps(d)[:400])' "$T/$1"; }
hand() { b "$1" "$2" program.hand_in "{\"work\":\"${TK[$3]}\",\"repo\":\"$T/repo\",\"branch\":\"$4\",\"head\":\"0123456789abcdef0123456789abcdef01234567\"}"; }
state_of() { o "get.$1" tasks.get "{\"task\":\"${TK[$1]}\"}" || red "tasks.get of $1: $(first "$T/get.$1.err")"; jget "$T/get.$1" state; }

# the five states the table may close a row in
b b1 take.taken tasks.take "{\"task\":\"${TK[c-taken]}\"}" && isdone take.taken || red "b1's take of c-taken: $(first "$T/take.taken.err" "$T/take.taken")"
b b2 take.back tasks.take "{\"task\":\"${TK[c-back]}\"}" && isdone take.back || red "b2's take of c-back: $(first "$T/take.back.err" "$T/take.back")"
BACKWHY="state: half of it built on row/c-back; left: the check"
b b2 back tasks.give_back "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "text": sys.argv[2]}))' "${TK[c-back]}" "$BACKWHY")" && isdone back \
  || red "b2's give-back of c-back: $(first "$T/back.err" "$T/back")"
b b2 take.handed tasks.take "{\"task\":\"${TK[c-handed]}\"}" && isdone take.handed || red "b2's take of c-handed: $(first "$T/take.handed.err" "$T/take.handed")"
hand b2 hand.handed c-handed row/c-handed
[ "$(jget "$T/hand.handed" reads)" = handed-in ] || red "b2's hand-in of c-handed does not read handed-in: $(first "$T/hand.handed.err" "$T/hand.handed")"
before=""
for r in c-open c-taken c-back c-wait c-handed; do before="$before $r=$(state_of "$r")"; done
[ "$before" = " c-open=Open c-taken=Taken c-back=Open c-wait=Open c-handed=Taken" ] || red "the five rows do not read as set up:$before"
[ "$(jget "$T/get.c-wait" ready)" = False ] || [ "$(jget "$T/get.c-wait" ready)" = false ] || red "c-wait reads ready: $(first "$T/get.c-wait")"
echo "set up: green (five rows:$before; c-wait not ready, c-handed handed in by b2 on row/c-handed)"

# refusal: the hole of 16:09, the lane's way to end a row it closed (the Owner takes it, then finishes it)
o owner.take tasks.take "{\"task\":\"${TK[c-wait]}\"}"
refused_as owner.take tasks.not_in_that_state && grep -qF "not ready" "$T/owner.take" "$T/owner.take.err" \
  || red "the Owner's tasks.take of the waiting row was not the refusal of 16:09: $(first "$T/owner.take" "$T/owner.take.err")"
echo "refusal: green (reproduced, the whole refusal of the Owner's tasks.take of a row that waits on another: refused ($(why owner.take)))"

# close: one act each, the Owner's, with its reason
declare -A WHYC
for r in c-open c-taken c-back c-wait c-handed; do
  WHYC[$r]="closed on the table: $r is folded into another row"
  printf '%s\t%s\n' "${TK[$r]}" "${WHYC[$r]}" >> "$T/rows.want"
  was=$(echo "$before" | tr ' ' '\n' | sed -n "s/^$r=//p")
  M1_PROGRAM=$PA bash "$0" --close "$r" --reason "${WHYC[$r]}" --table-state closed --door "$DOOR_A" --place "$TABLE" > "$T/close.$r" 2> "$T/close.$r.err" \
    || red "the callable mode's close of $r ($was): $(first "$T/close.$r.err" "$T/close.$r")"
  [ "$(cat "$T/close.$r")" = "closed: task ${TK[$r]} (row $r) from $was, why: ${WHYC[$r]}" ] || red "the callable mode's line of $r does not name the task and the state it closed from: $(first "$T/close.$r")"
done
OWN=$(actor "$T/get.c-open")
[ -n "$OWN" ] && [ "$OWN" != "$P1" ] && [ "$OWN" != "$P2" ] || red "the close is signed by no Owner of its own: ${OWN:-none}"
echo "close: green (the Owner ${OWN:0:12} closed each of the five through the callable mode, one act, tasks.steer Close with its reason, from Open, Taken, Open after a give-back, Open not ready, Taken and handed in; e.g. $(cut -c1-120 "$T/close.c-taken"))"
# the callable mode's three other answers: a landed row refused, a row already closed, a row not found
M1_PROGRAM=$PA bash "$0" --close c-base --reason "landed" --table-state landed --door "$DOOR_A" --place "$TABLE" > "$T/cm.landed" 2> "$T/cm.landed.err"; rc=$?
[ $rc = 3 ] && grep -qF "table.row_landed" "$T/cm.landed.err" && [ ! -s "$T/cm.landed" ] && [ "$(state_of c-base)" = Open ] \
  || red "the callable mode's close of a landed row was not refused by name with nothing changed (exit $rc): $(first "$T/cm.landed.err" "$T/cm.landed")"
echo "landed refused: green (exit 3, $(cut -c1-110 "$T/cm.landed.err"); c-base still Open)"
M1_PROGRAM=$PA bash "$0" --close c-taken --reason "closed twice" --table-state closed --door "$DOOR_A" --place "$TABLE" > "$T/cm.again" 2> "$T/cm.again.err"; rc=$?
[ $rc = 0 ] && [ "$(cat "$T/cm.again")" = "already closed: task ${TK[c-taken]} (row c-taken) reads Done; nothing written" ] \
  || red "the callable mode's close of a row already closed (exit $rc): $(first "$T/cm.again" "$T/cm.again.err")"
echo "already closed: green (exit 0, $(cut -c1-120 "$T/cm.again"))"
M1_PROGRAM=$PA bash "$0" --close c-nowhere --reason "no such row" --table-state closed --door "$DOOR_A" --place "$TABLE" > "$T/cm.none" 2> "$T/cm.none.err"; rc=$?
[ $rc = 4 ] && grep -qF "tasks.not_found" "$T/cm.none.err" && [ ! -s "$T/cm.none" ] || red "the callable mode's close of a row not found (exit $rc): $(first "$T/cm.none.err" "$T/cm.none")"
echo "task not found: green (exit 4, $(cut -c1-110 "$T/cm.none.err"))"

# list: closed, by whom, why
o list tasks.list '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":false}' || red "the Owner's tasks.list: $(first "$T/list.err")"
python3 -I - "$T/list" "$OWN" "$T/rows.want" > "$T/list.say" <<'PY' || red "the list does not say each closed, by the Owner and why: $(first "$T/list.say")"
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
want = dict(line.rstrip("\n").split("\t", 2)[:2] for line in open(sys.argv[3]))
seen = {}
for item in d["tasks"]:
    t = item[-1] if isinstance(item, list) else item
    seen[t["task"]] = t
bad = []
for task, reason in want.items():
    t = seen.get(task)
    r = (t or {}).get("result") or {}
    if not t or t["state"] != "Done" or r.get("attempt") is not None or r.get("by") != sys.argv[2] or r.get("text") != reason:
        bad.append("%s: %s" % (task[:12], json.dumps({k: (t or {}).get(k) for k in ("line", "state", "result")})[:300]))
print("; ".join(bad) or "each of %d closed" % len(want)); sys.exit(1 if bad else 0)
PY
echo "list: green (the Owner's tasks.list at the table: $(cat "$T/list.say"), each Done by a result with no try, by ${OWN:0:12}, its reason the result's text)"

# start: each holder's hook start says closed, by whom and why
hs() { ONEIRON_REPLY_VIEW=whole as_builder "$1" hook start --query "what is given to me to build" --place "$(rec "$1" place)" --room "$(rec "$1" room)" --table "$TABLE" > "$T/start.$1" 2> "$T/start.$1.err"; }
for pair in b1:c-taken b2:c-handed; do
  who=${pair%%:*}; r=${pair#*:}
  hs "$who" || red "$who's hook start failed: $(first "$T/start.$who.err")"
  want="- task ${TK[$r]} given to you by name at the table, closed (done) by $OWN, why: ${WHYC[$r]}: $r"
  grep -qxF -- "$want" "$T/start.$who" || red "$who's hook start does not say $r closed, by whom and why: $(grep -F -- "${TK[$r]}" "$T/start.$who" | head -3 | cut -c1-300)$(first "$T/start.$who.err")"
done
grep -qF -- "${TK[c-back]}" "$T/start.b2" && red "b2's hook start shows c-back, which it gave back before the close: $(grep -F -- "${TK[c-back]}" "$T/start.b2" | head -1)"
echo "start: green (b1's hook start: $(grep -F -- "${TK[c-taken]}" "$T/start.b1" | cut -c1-200); b2's says the same of c-handed)"

# history: the tries, who made the task, the hand-in
tries_say() {  # <row> <builder person> <how> <text>: the one try by that builder, ended <how> with <text>; made by the Owner
  o "tries.$1" tasks.tries "{\"task\":\"${TK[$1]}\"}" || return 1
  python3 -I - "$T/tries.$1" "$2" "$3" "$4" "$OWN" <<'PY'
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
tries = d.get("tries") or []
ok = d.get("state") == "Done" and d.get("made_by") == sys.argv[5] and len(tries) == 1 and tries[0]["by"] == sys.argv[2] \
    and (tries[0].get("ended") or {}).get("how") == sys.argv[3] and (tries[0].get("ended") or {}).get("text") == sys.argv[4] and (tries[0].get("ended") or {}).get("at")
print(json.dumps(d)[:400]); sys.exit(0 if ok else 1)
PY
}
tries_say c-taken "$P1" SetAside "${WHYC[c-taken]}" > "$T/h1" || red "the history of c-taken does not say its try by b1 ended at the close and why: $(first "$T/h1" "$T/tries.c-taken.err")"
tries_say c-handed "$P2" SetAside "${WHYC[c-handed]}" > "$T/h2" || red "the history of c-handed does not say its try by b2 ended at the close and why: $(first "$T/h2" "$T/tries.c-handed.err")"
tries_say c-back "$P2" GivenBack "$BACKWHY" > "$T/h3" || red "the history of c-back does not keep b2's give-back with its words: $(first "$T/h3" "$T/tries.c-back.err")"
for r in c-open c-wait; do
  o "tries.$r" tasks.tries "{\"task\":\"${TK[$r]}\"}" && [ "$(jget "$T/tries.$r" state)" = Done ] && [ "$(jget "$T/tries.$r" made_by)" = "$OWN" ] \
    || red "the history of $r does not read Done, made by the Owner: $(first "$T/tries.$r" "$T/tries.$r.err")"
done
o landing program.landing "\"${TK[c-handed]}\"" || red "program.landing of c-handed: $(first "$T/landing.err" "$T/landing")"
[ "$(jget "$T/landing" reads)" = handed-in ] && [ "$(jget "$T/landing" handed_in_by)" = "$P2" ] && [ "$(jget "$T/landing" branch)" = row/c-handed ] \
  || red "the hand-in of c-handed does not stand after the close: $(first "$T/landing")"
echo "history: green (tasks.tries: c-taken's try by b1 and c-handed's by b2 set aside at the close with its reason, c-back's by b2 given back with its own words; each made by the Owner and Done; the hand-in of c-handed stands)"

# refused: a closed task is neither taken nor handed in
for case in "b1 c-taken" "b2 c-taken" "b2 c-open" "b1 c-back" "b2 c-handed" "- c-wait"; do
  who=${case% *}; r=${case#* }
  if [ "$who" = - ]; then o "re.$r.$who" tasks.take "{\"task\":\"${TK[$r]}\"}"; else b "$who" "re.$r.$who" tasks.take "{\"task\":\"${TK[$r]}\"}"; fi
  refused_as "re.$r.$who" tasks.not_in_that_state && grep -qF "reads as done (closed by $OWN" "$T/re.$r.$who" "$T/re.$r.$who.err" \
    || red "a take of the closed $r by ${who/-/the Owner} was not refused tasks.not_in_that_state naming the close: $(first "$T/re.$r.$who" "$T/re.$r.$who.err")"
done
hand b1 rehand.taken c-taken row/c-taken
refused_as rehand.taken program.not_the_holder && grep -qF "is closed" "$T/rehand.taken" "$T/rehand.taken.err" \
  || red "b1's hand-in of the closed c-taken was not refused program.not_the_holder: $(first "$T/rehand.taken" "$T/rehand.taken.err")"
hand b2 rehand.handed c-handed row/c-handed-again
refused_as rehand.handed program.not_the_holder && grep -qF "is closed" "$T/rehand.handed" "$T/rehand.handed.err" \
  || red "b2's hand-in again of the closed c-handed was not refused program.not_the_holder: $(first "$T/rehand.handed" "$T/rehand.handed.err")"
o landing2 program.landing "\"${TK[c-handed]}\""
[ "$(jget "$T/landing2" branch)" = row/c-handed ] || red "the refused hand-in replaced the one that stood: $(first "$T/landing2")"
echo "refused: green (six takes refused, e.g. $(why re.c-taken.b1 | cut -c1-160); two hand-ins refused, e.g. $(why rehand.taken | cut -c1-140))"

# kept: nothing deleted
kept=""
for r in c-open c-taken c-back c-base c-wait c-handed; do kept="$kept $r=$(state_of "$r")"; done
[ "$kept" = " c-open=Done c-taken=Done c-back=Done c-base=Open c-wait=Done c-handed=Done" ] || red "the six tasks do not stand as closed and kept:$kept"
echo "kept: green (every task stands:$kept)"

echo "table close in vault: green (the Owner closed a row in each of five states in ONE act, tasks.steer Close with its reason; the list, each holder's hook start and the tries say closed, by him and why; a take and a hand-in afterwards are refused by name; nothing deleted; the hole of 16:09 is the Owner's tasks.take of a row that waits on another, refused tasks.not_in_that_state)"
