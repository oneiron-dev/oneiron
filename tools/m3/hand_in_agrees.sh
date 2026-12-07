#!/usr/bin/env bash
# hand_in_agrees.sh: A HAND-IN ON THE RECORD REACHES THE VAULT ALSO AFTER THE LANDING REOPENED THE ROW (row
# vault-takes-second-hand-in). Its OWN scratch vault on this machine (tools/m1/lib.sh, the seats' side of the door), one
# seat attached as the import knows one (lead-<seat>.made beside the vault), and a SCRATCH RECORD: a SQLite table of the
# lane's columns, moved by the record's own rules (engine_rows.py: a claim counts a new attempt unless the same session
# claimed the row before; a hand-in names its branch; a reopen leaves the row open with no claimer, its branch and
# attempts kept). No real board, lane vault, unit or ssh; no key printed. Each act is made on the record and relayed to
# the vault as the stage-1 relay makes it, with the seat's own key: a claim takes the task (tasks.take, the vault first),
# a hand-in is program.hand_in of the branch's head, a reopen is tasks.give_back with the text the relay gives a reopen
# ("reopened on the lane's table: <why>").
#   the five acts, row "agree": claimed by the seat, handed in, reopened as the landing reopens a row for a conflict,
#   claimed again by the same seat, handed in again on a new head; after EACH the record's row and the vault's task (the
#   door's read of the table, tools/m2/lane.sh) show the same state, holder, branch and attempts.
#   the measured order, rows "race" and "rehand" (t3-09-recall-no-match, Tue 8 Dec 01:08 to 01:11; the lane's sync imports
#   the record after the first hand-in): the claim again finds the vault's
#   task still held by the seat (the reopen's give-back not relayed yet) and takes nothing; the give-back arrives after
#   it; the seat's hand-in again is then refused BY NAME at the seat (program.not_the_holder), never silently; and the
#   import of the record (its path: the claimer takes the row and hands its head in) brings the vault to the record, on a
#   new head (race, the merge as measured) and on the same head (rehand: a head the door holds from a try given back).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/hand_in_agrees.sh [--keep]
# The last line: "hand-in agrees: green: ..." naming the five acts, or "hand-in agrees: red, <the first that did not
# hold>"; exit 0, 1, 2 (usage). With no M1_PROGRAM it builds this tree's program first (cargo).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
. "$m2/lane.sh"
eval "$(sed -e '/^turn_sessions() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/turn_sessions.sh")"
red() { echo "hand-in agrees: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack talk && need_pack tasks && need_pack program && make_person > /dev/null || red "the scratch vault: $WHY"
FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$T/lead" "$T/lead-seat"
printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "${PLACE:-}" "${ROOM:-}" > "$FA/lead-seat.made"
REC=$T/record.db; REPO=$T/repo; WHYR="a merge conflict git cannot make, onto rebuild: tools/m2/booked.list"

# the scratch record, two rows; its moves as the lane's table makes them
python3 -I - "$REC" <<'PY' || red "the scratch record was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (position integer, id text primary key, kind text, state text, piece text, done_cmd text, done_expect text, steps text, "
          "depends_on text, claimed_by text, landed_commit text, question text, about text, default_meanwhile text, answer text, attempts integer, branch text)")
c.execute("create table events (seq integer primary key autoincrement, row text, action text, by text)")
for n, rid in enumerate(("agree", "race", "rehand"), 1):
    c.execute("insert into rows values (?,?,'build','open',?,'true','','7','','','','','','','',0,'')", (n, rid, "the piece of " + rid))
c.commit()
PY
record() {  # record <claim|hand-in|reopen> <row> [<seat|branch>]: the record's own move (engine_rows.py's rules); red when refused
  python3 -I - "$REC" "$@" <<'PY'
import sqlite3, sys
db, act, rid = sys.argv[1:4]; arg = sys.argv[4] if len(sys.argv) > 4 else ""
c = sqlite3.connect(db); r = c.execute("select state, attempts from rows where id=?", (rid,)).fetchone()
need = {"claim": ("open",), "hand-in": ("claimed",), "reopen": ("claimed", "handed-in")}[act]
if r[0] not in need: sys.exit(f"the record refused {act} of {rid}: it is {r[0]}")
if act == "claim":   # the same session claiming the row again is the same attempt, not a new one
    again = c.execute("select 1 from events where row=? and action='claim' and by=?", (rid, arg)).fetchone() is not None
    c.execute("update rows set state='claimed', claimed_by=?, attempts=? where id=?", (arg, r[1] + (0 if again else 1), rid))
elif act == "hand-in":
    c.execute("update rows set state='handed-in', branch=? where id=?", (arg, rid))
else:
    c.execute("update rows set state='open', claimed_by='' where id=?", (rid,))
c.execute("insert into events(row, action, by) values (?,?,?)", (rid, act, arg)); c.commit()
PY
}
task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }
# seat <verb> <json>: one call as the seat, with its own key, at the table's place; the answer in $T/s (red: $T/s.err)
seat() { lead_a call "$1" --place "$TABLE" "$2" > "$T/s" 2> "$T/s.err"; [ "$(jget "$T/s" answer 2> /dev/null)" = done ]; }
take() { seat tasks.take "{\"task\":\"$(task_of "$1")\"}" || red "the seat's tasks.take of $1: $(first "$T/s.err" "$T/s")"; }
giveback() { seat tasks.give_back "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "text": "reopened on the lane'"'"'s table: " + sys.argv[2]}))' "$(task_of "$1")" "$WHYR")" \
  || red "the seat's tasks.give_back of $1: $(first "$T/s.err" "$T/s")"; }
handin_args() { echo "$1 $2" >> "$T/heads"; python3 -I -c 'import json, sys; print(json.dumps({"work": sys.argv[1], "repo": sys.argv[2], "branch": sys.argv[3], "head": sys.argv[4]}))' "$(task_of "$1")" "$REPO" "row/$1" "$2"; }
commit() { git -C "$REPO" -c commit.gpgsign=false -c user.name=fixture -c user.email=fixture@example.invalid commit -q --allow-empty -m "$1" && git -C "$REPO" rev-parse HEAD; }
# agree <n> <act> <row>: the record's row and the vault's task (the door's read of the table, as an export reads it), the
# same state, holder, branch and attempts; one line, red when they differ
SAID=""
agree() {
  lane_read_table "$T/vault.json" || red "after $2 of $3 the door's read of the table failed: $WHY"
  python3 -I - "$REC" "$T/vault.json" "$1" "$2" "$3" <<'PY' > "$T/agree" || red "$(cat "$T/agree")"
import json, sqlite3, sys
db, vj, n, act, rid = sys.argv[1:6]
r = sqlite3.connect(db).execute("select state, claimed_by, branch, attempts from rows where id=?", (rid,)).fetchone()
rec = (r[0].replace("-", "_"), r[1] or "-", r[2] or "-", r[3])
v = next((x for x in json.load(open(vj)) if x["id"] == rid), None)
if v is None: print(f"after act {n} ({act} of {rid}) the vault has no task of the row"); sys.exit(1)
vau = (v["state"], v["claimed_by"] or "-", v["branch"] or "-", v["attempts"])
say = lambda t: "%s by %s, branch %s, attempts %s" % t
if rec != vau: print(f"after act {n} ({act} of {rid}) the record reads {say(rec)} and the vault {say(vau)}"); sys.exit(1)
print(f"act {n} {act} of {rid}: the record and the vault both read {say(rec)}")
PY
  cat "$T/agree"; SAID="${SAID:+$SAID; }$(sed 's/^act [0-9]* //; s/ of [a-z]*: the record and the vault both read /: /' "$T/agree")"
}

git init -q -b main "$REPO" && commit base > /dev/null || red "the check's repository was not made"
bash "$m2/lane.sh" rows "$REC" > "$T/rows.json" && lane_import seat "$T/rows.json" > /dev/null || red "the first import of the record: $WHY"
[ -n "$(task_of agree)" ] && [ -n "$(task_of race)" ] && [ -n "$(task_of rehand)" ] || red "the import made no task of the record's rows"

# THE FIVE ACTS, in the relay's order (a claim: the vault first; every other act: the record first)
take agree; record claim agree seat || red "the record refused the claim"; agree 1 "claim" agree
h1=$(commit "agree one"); record hand-in agree row/agree || red "the record refused the hand-in"
seat program.hand_in "$(handin_args agree "$h1")" || red "the seat's hand-in of agree was refused: $(first "$T/s.err" "$T/s")"; agree 2 "hand-in" agree
record reopen agree || red "the record refused the reopen"; giveback agree; agree 3 "reopen" agree
take agree; record claim agree seat || red "the record refused the claim again"; agree 4 "claim again" agree
h2=$(commit "agree two, the merge"); record hand-in agree row/agree || red "the record refused the hand-in again"
seat program.hand_in "$(handin_args agree "$h2")" || red "the seat's hand-in again of agree was refused: $(first "$T/s.err" "$T/s")"; agree 5 "hand-in again" agree
FIVE=$SAID; SAID=""

# THE MEASURED ORDER: the reopen's give-back relayed after the same seat's claim again. race_case <row> <new|same>: the
# hand-in again on a new head (the merge, as measured) or on the same head; the lane's sync imports the record once
# after the first hand-in (the row then stands moved Taken in the import's record), and once more at the end
REFUSED=""
race_case() {
  local r=$1 ha hb
  take "$r"; record claim "$r" seat || red "the record refused the claim of $r"
  ha=$(commit "$r one"); record hand-in "$r" "row/$r" || red "the record refused the hand-in of $r"
  seat program.hand_in "$(handin_args "$r" "$ha")" || red "the seat's hand-in of $r was refused: $(first "$T/s.err" "$T/s")"
  sync_import || red "the sync after the hand-in of $r: $WHY"
  record reopen "$r" || red "the record refused the reopen of $r"
  seat tasks.get "{\"task\":\"$(task_of "$r")\"}" && [ "$(unwrap < "$T/s" | python3 -I -c 'import json, sys; print(json.load(sys.stdin).get("holder") or "")')" = "$LEAD" ] \
    || red "before the late give-back the seat does not hold $r in the vault"
  record claim "$r" seat || red "the record refused the claim again of $r"   # the vault's task stood Taken by this seat already
  giveback "$r"                                                               # the reopen's give-back, relayed late
  if [ "$2" = new ]; then hb=$(commit "$r two, the merge"); else hb=$ha; fi
  record hand-in "$r" "row/$r" || red "the record refused the hand-in again of $r"
  seat program.hand_in "$(handin_args "$r" "$hb")" && red "the seat's hand-in again of $r was taken by a vault that reads it Open"
  local named; named=$(cat "$T/s" "$T/s.err" 2> /dev/null | grep -o 'program\.not_the_holder' | head -1)
  [ -n "$named" ] || red "the seat's hand-in again of $r failed, but not by name: $(first "$T/s.err" "$T/s")"
  echo "the measured order, $r ($2 head): the seat's hand-in again is refused at the seat by name, $named"
  REFUSED=$named
  sync_import || red "the import of the record did not bring $r to the vault: $WHY"
  agree "$3" "import after the refused hand-in ($2 head)" "$r"
}
# sync_import <head>: the import of the record, as the lane's sync gives it: a handed-in row with its branch's head and repository
sync_import() {
  bash "$m2/lane.sh" rows "$REC" | python3 -I -c '
import json, sys
heads = dict(l.split() for l in open(sys.argv[1]))
rows = json.load(sys.stdin)
for r in rows:
    if r["state"].replace("-", "_") == "handed_in" and r["id"] in heads:
        r.update(head=heads[r["id"]], repo=sys.argv[2])
json.dump(rows, open(sys.argv[3], "w"))' "$T/heads" "$REPO" "$T/rows.json" || { WHY="the record's rows were not read"; return 1; }
  lane_import seat "$T/rows.json" > /dev/null
}
race_case race new 6
race_case rehand same 7
echo "hand-in agrees: green: claim, hand-in, reopen, claim again, hand-in again; the record's and the vault's state, holder, branch and attempts equal after each ($FIVE); the give-back relayed after the claim again: the seat's hand-in refused by name ($REFUSED), the import brings the vault to the record ($SAID)"
