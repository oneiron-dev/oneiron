#!/usr/bin/env bash
# views_inside.sh: A SEAT READS THE TABLE'S FOUR VIEWS THROUGH THE DOOR (row m3-table-views-inside). Its OWN scratch vault
# on A (this machine) and B (a second host on this machine; no ssh), three builders attached as the lane attaches one
# (tools/m2/lane.sh), no unit, no lane or trial folder, no key printed. Eight rows in known states are made through the
# door (lane.sh import as the Owner at the table's place, then the builders' own calls): vo open; vd open behind vc, not
# landed; vc claimed by b1; ve claimed by b2, a seat that has ended (its own roster note "lane builder b2 ended"); vh
# claimed and handed in by b1 (program.hand_in); vl landed; vx closed; vr claimed by b1 and given back (reopened). The
# reader is b3, a seat with its own key at the seats' side (tools/m2/table_views.sh, lane_views). One line a case:
#   next     exactly vo and vr, in order; the same by `lane.sh views next` with b3's two inputs;
#   claims   exactly vc (b1), ve (b2) and vh (b1, handed in on its branch), each with its time and try 1;
#   stuck    with no time given exactly ve (its seat has ended); with 0 ms exactly vc and ve (vh is handed in);
#   changed  since before the import: the eight adds, the six claims, the reopen of vr, the landing of vl and the close
#            of vx, with who, in the order of their times; since after the import: exactly the reopen of vr;
#   no-write every call the views made answered changed nothing (each receipt: no row changed), and all were b3's own;
#   no-lock  two reads of next run while b2 takes vo: both return the same rows as before, and vo stands Taken by b2.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/views_inside.sh [--keep]
# The last line: "views inside: green (...)" or "views inside: red, <first unexpected answer>"; exit 0, 1, 2 (an argument
# other than --keep: this usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
. "$m2/table_views.sh"
red() { echo "views inside: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
for s in b1 b2 b3; do lane_builder $s || red "$s was not attached: $WHY"; done
echo "seated: b1, b2 and b3, each at a place of its own; the table at ${TABLE:0:12}"

python3 -I - "$T/table.sqlite" <<'PY' || red "the eight-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for n, (rid, dep, state, by, commit) in enumerate((("vo", "", "open", "", ""), ("vd", "vc", "open", "", ""), ("vc", "", "claimed", "b1", ""),
        ("ve", "", "claimed", "b2", ""), ("vh", "", "claimed", "b1", ""), ("vl", "", "landed", "", "0123456789abcdef0123456789abcdef01234567"),
        ("vx", "", "closed", "", ""), ("vr", "", "claimed", "b1", "")), 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(n), "7", "the piece of " + rid, "true", "", "", dep, state, by, commit, "", "", "", ""))
c.commit()
PY
T0=$(date +%s%3N); sleep 0.05
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
for r in vo vd vc ve vh vl vx vr; do eval "T_$r=\$(task_of $r)"; [ -n "$(eval echo "\$T_$r")" ] || red "the import recorded no task for $r"; done
sleep 0.05; T1=$(date +%s%3N); sleep 0.05

o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$2" "$3" > "$T/$out" 2> "$T/$out.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
b b1 hand program.hand_in "$TABLE" "{\"work\":\"$T_vh\",\"repo\":\"$T/repo\",\"branch\":\"row/vh\",\"head\":\"0123456789abcdef0123456789abcdef01234567\"}"
[ "$(jget "$T/hand" reads)" = handed-in ] || red "b1's hand-in of vh: $(first "$T/hand.err" "$T/hand")"
b b1 back tasks.give_back "$TABLE" "{\"task\":\"$T_vr\",\"text\":\"given back: another row first\"}" && isdone back || red "b1's give-back of vr: $(first "$T/back.err" "$T/back")"
b b2 ended notes.create "$TABLE" '{"kind":"observation","title":"lane builder b2 ended","text":"The seat b2 has ended its session.","tags":["lane-builder"],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}' \
  && isdone ended || red "b2's note of its end: $(first "$T/ended.err" "$T/ended")"
echo "made: eight rows through the door (vo vd vc ve vh vl vx vr), vh handed in and vr given back by b1, b2 ended"

# view <name> <out> [<ms>]: b3's own read through the door, in a folder of its own
view() { ( T=$T/view.$2; rm -rf "$T"; mkdir -p "$T"; SEAT_ONLY=1; KA=$FA/lead-b3; lane_views "$T/lines" "$1" "${3:-}" || { echo "$WHY" > "$T/why"; exit 1; } ); }
lines() { cat "$T/view.$1/lines"; }
plain() { sed -E -e 's/ since [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z/ since TIME/' -e 's/ at [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z$/ at TIME/' "$T/view.$1/lines"; }
want() { local got; got=$(plain "$1"); [ "$got" = "$2" ] || red "the view $1 printed [$(lines "$1" | tr '\n' '|')], not [$(tr '\n' '|' <<< "$2")]"; }

view next next || red "the view next: $(first "$T/view.next/why")"
want next "next vo order 1 attempts 0
next vr order 8 attempts 1"
# the same view as the verb a seat runs with its two inputs: lane.sh views next
( cd "$T" && env -i PATH=/usr/bin:/bin HOME="$HOME" ONEIRON_AS="$FA/lead-b3" ONEIRON_DOOR="$SEAT_A" P="$PA" TABLE="$TABLE" bash "$m2/lane.sh" views next ) > "$T/verb.next" 2>&1
[ "$(tail -n 1 "$T/verb.next" | cut -c1-16)" = "lane views green" ] && [ "$(head -n -1 "$T/verb.next")" = "$(lines next)" ] \
  || red "lane.sh views next with b3's two inputs printed [$(tr '\n' '|' < "$T/verb.next" | cut -c1-300)]"
echo "next: green ($(lines next | tr '\n' ';') also by lane.sh views next with b3's two inputs)"

view claims claims || red "the view claims: $(first "$T/view.claims/why")"
want claims "claim vc claimed by b1 since TIME try 1
claim ve claimed by b2 since TIME try 1
claim vh handed_in by b1 since TIME try 1 branch row/vh"
grep -qvE ' since [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]{12}Z ' "$T/view.claims/lines" && red "a claim has no time: $(lines claims | tr '\n' '|')"
echo "claims: green ($(lines claims | tr '\n' ';'))"

view stuck stuck || red "the view stuck: $(first "$T/view.stuck/why")"
want stuck "stuck ve by b2 since TIME: its seat has ended"
view stuck stuck0 0 || red "the view stuck at 0 ms: $(first "$T/view.stuck0/why")"
[ "$(plain stuck0 | sed 's/held [0-9]* s/held N s/')" = "stuck vc by b1 since TIME: held N s with no hand-in or question
stuck ve by b2 since TIME: its seat has ended" ] || red "the view stuck at 0 ms printed [$(lines stuck0 | tr '\n' '|')]"
echo "stuck: green (no time: ve, its seat has ended; 0 ms: vc and ve, vh handed in is not stuck)"

view changed changed "$T0" || red "the view changed: $(first "$T/view.changed/why")"
[ "$(plain changed | LC_ALL=C sort)" = "$(LC_ALL=C sort <<'W'
add vo by owner at TIME
add vd by owner at TIME
add vc by owner at TIME
add ve by owner at TIME
add vh by owner at TIME
add vl by owner at TIME
add vx by owner at TIME
add vr by owner at TIME
claim vc by b1 at TIME
claim ve by b2 at TIME
claim vh by b1 at TIME
claim vl by owner at TIME
claim vx by owner at TIME
claim vr by b1 at TIME
reopen vr by b1 at TIME
landing vl by owner at TIME
close vx by owner at TIME
W
)" ] || red "the view changed since before the import printed [$(lines changed | tr '\n' '|')]"
sed 's/.* at //' "$T/view.changed/lines" | LC_ALL=C sort -c 2> /dev/null || red "the view changed is not in the order of its times: $(lines changed | tr '\n' '|')"
view changed changed1 "$T1" || red "the view changed since after the import: $(first "$T/view.changed1/why")"
want changed1 "reopen vr by b1 at TIME"
echo "changed: green ($(wc -l < "$T/view.changed/lines") changes since before the import, in time order; since after it: $(lines changed1))"

# no-write: every call of the views answered with no row changed, each by b3's own person
P3=$(person_of b3)
python3 -I - "$T" "$P3" <<'PY' > "$T/nowrite" 2>&1 || red "a view's call wrote or was not b3's own: $(first "$T/nowrite")"
import glob, json, sys
n = 0
for f in glob.glob(sys.argv[1] + "/view.*/door/**", recursive=True):
    try: x = json.load(open(f))
    except Exception: continue
    r = x.get("receipt") if isinstance(x, dict) else None
    if not r: continue
    n += 1
    if r.get("changed"): sys.exit("%s changed %s" % (f, r["changed"]))
    if (r.get("actor") or {}).get("id") != sys.argv[2]: sys.exit("%s was called by %s" % (f, r.get("actor")))
if n < 8: sys.exit("only %d calls read" % n)
print(n)
PY
echo "no-write: green ($(cat "$T/nowrite") calls of the views, each b3's own, none changed a row)"

# no-lock: two reads while b2 takes vo
( view next lock1 ) & r1=$!; ( view next lock2 ) & r2=$!
b b2 take tasks.take "$TABLE" "{\"task\":\"$T_vo\"}"; tk=$?
wait $r1; rc1=$?; wait $r2; rc2=$?
[ "$tk" = 0 ] && isdone take || red "b2's take of vo during two reads: $(first "$T/take.err" "$T/take")"
[ "$rc1" = 0 ] && [ "$rc2" = 0 ] || red "a read during the take did not return: $(first "$T/view.lock1/why" "$T/view.lock2/why")"
for v in lock1 lock2; do
  case "$(plain $v)" in "next vo order 1 attempts 0
next vr order 8 attempts 1"|"next vr order 8 attempts 1") ;; *) red "a read during the take printed [$(lines $v | tr '\n' '|')]" ;; esac
done
o get tasks.get "$TABLE" "{\"task\":\"$T_vo\"}" || red "tasks.get of vo: $(first "$T/get.err")"
[ "$(jget "$T/get" state)" = Taken ] && [ "$(jget "$T/get" holder)" = "$(person_of b2)" ] || red "vo does not stand Taken by b2 after the reads: $(first "$T/get")"
echo "no-lock: green (two reads of next during b2's take of vo both returned; vo stands Taken by b2)"

echo "views inside: green (next, claims, stuck and changed-since each print exactly their rows from eight known states, read by a seat through the door; a read changed nothing and two reads during a claim returned while the claim held)"
