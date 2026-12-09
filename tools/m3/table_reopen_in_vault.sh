#!/usr/bin/env bash
# table_reopen_in_vault.sh: A ROW THE TABLE OPENS AGAIN IS OPENED AGAIN IN THE VAULT (row
# m3-table-reopen-opens-the-vault-task). Its OWN scratch vault on A (this machine) and B (a second host on this machine;
# no ssh), two builders attached as the lane attaches one (tools/m2/lane.sh), no unit, no lane or trial folder, no key
# printed. A table of two rows is imported (lane.sh import): r-closed (taken by b1, then closed by the table while b1
# holds it) and r-landed (taken by b2, handed in on its branch and finished by b2, as the landing closes a landed row).
# The helper (tools/m3/table_close_in_vault.sh, its callable modes --close and --reopen) is called as the lane calls
# it, at the Owner's door and the table's place:
#   closed   --close r-closed --table-state closed closes it from Taken; --close r-landed --table-state landed is
#            refused table.row_landed (exit 3), r-landed stays Done by b2's finish; each read Done, its first result kept;
#   refused  a refusal of the door (a blank reason at the Owner's door; the seats' side of the door, no key) is printed
#            on stderr, exit 1, nothing on stdout, and nothing changed (tasks.get and tasks.tries read as before);
#   reopen   --reopen of each: exit 0, ONE line "opened again: task <id> (row <row>) from Done, now Open, left:
#            <reason>"; each reads Open at tasks.get with nobody holding it or given it, no result, ready in the list;
#   again    a second --reopen of r-closed: exit 0, "open already: ... reads Open, held by nobody; nothing changed",
#            tasks.get and tasks.tries read as before;
#   claim    a seat takes each and hands it in (b2 takes r-closed, which b1 held; b1 takes r-landed, which b2 finished):
#            each reads Taken, held by its taker, its hand-in handed-in on its branch;
#   held     --reopen of the open and held r-closed: exit 0, "open already: ... reads Taken, held by <b2>; nothing
#            changed"; its holder, its tries and its hand-in read as before;
#   kept     tasks.tries of each: the first Done stands, unchanged (by, time, text), set aside by the Owner with the
#            reopen's reason; b1's try of r-closed ended at the close, b2's try of r-landed ended Done with its words;
#   unknown  --reopen of a row no task has: exit 4, tasks.not_found on stderr (the answer --close gives), nothing on stdout.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/table_reopen_in_vault.sh [--keep]
# With no M1_PROGRAM it builds this tree's program first (cargo). One line a case, then the last line: "table reopen in
# vault: green (...)" or "table reopen in vault: red, <first unexpected answer>"; exit 0, 1, 2 (an argument other than
# --keep: this usage).
# M3 piece: 7
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "table reopen in vault: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "b1 was not attached: $WHY"
lane_builder b2 || red "b2 was not attached: $WHY"
P1=$(person_of b1); P2=$(person_of b2)
[ -n "$P1" ] && [ -n "$P2" ] && [ "$P1" != "$P2" ] || red "the two builders have no persons of their own: ${P1:-none}, ${P2:-none}"
echo "seated: b1 ${P1:0:12} and b2 ${P2:0:12}, each at a place of its own with its room; the table at ${TABLE:0:12}"

python3 -I - "$T/table.sqlite" <<'PY' || red "the two-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
rows = (("r-closed", "a row the table closes while a seat holds it, then opens again"), ("r-landed", "a row that lands, then the table opens it again"))
for pos, (rid, piece) in enumerate(rows, 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", piece, "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
declare -A TK
for r in r-closed r-landed; do TK[$r]=$(task_of "$r"); [ -n "${TK[$r]}" ] || red "the import recorded no task for $r: $(first "$FA/imported")"; done

o() { oa call "$2" --place "$TABLE" "$3" > "$T/$1" 2> "$T/$1.err"; }
b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
hand() { b "$1" "$2" program.hand_in "{\"work\":\"${TK[$3]}\",\"repo\":\"$T/repo\",\"branch\":\"$4\",\"head\":\"0123456789abcdef0123456789abcdef01234567\"}"; }
finish() { b "$1" "$2" tasks.finish "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "attempt": None, "result": sys.argv[2], "behind": None, "judged": None}))' "${TK[$3]}" "$4")"; }
# helper <out> <mode args...>: the helper as the lane calls it, at the Owner's door (HDOOR overrides) and the table's place
helper() { local out=$1; shift; M1_PROGRAM=$PA bash "$here/table_close_in_vault.sh" "$@" --door "${HDOOR:-$DOOR_A}" --place "$TABLE" > "$T/$out" 2> "$T/$out.err"; }
got() { python3 -I -c 'import json, sys
d = json.load(open(sys.argv[1])); t = d.get("output", d)
v = eval(sys.argv[2])
print(json.dumps(v) if isinstance(v, (list, dict)) else v)' "$T/$1" "$2" 2> /dev/null; }
# shape <row> <tag>: "state | holder | given to | result by | result text" as tasks.get reads it
shape() { o "get.$1.$2" tasks.get "{\"task\":\"${TK[$1]}\"}" || red "tasks.get of $1: $(first "$T/get.$1.$2.err" "$T/get.$1.$2")"
  got "get.$1.$2" '" | ".join(str(x) for x in (t["state"], t.get("holder"), t.get("assignee"), (t.get("result") or {}).get("by"), (t.get("result") or {}).get("text")))'; }
# seen <row> <tag>: what the vault holds of the row, its tasks.get, its tasks.tries and its hand-in, outputs only
seen() {
  o "seen.get.$1.$2" tasks.get "{\"task\":\"${TK[$1]}\"}" && o "seen.tries.$1.$2" tasks.tries "{\"task\":\"${TK[$1]}\"}" \
    || red "the read of $1 ($2): $(first "$T/seen.get.$1.$2.err" "$T/seen.tries.$1.$2.err")"
  o "seen.land.$1.$2" program.landing "\"${TK[$1]}\""  # no hand-in yet is an answer too: kept as read, its receipt left out
  python3 -I -c 'import json, sys
def body(f):
    try: d = json.load(open(f))
    except Exception: return open(f).read()
    return d.get("output") if d.get("answer") == "done" else bare(d)
def bare(x):  # a refusal without its receipts (each call has its own id and time)
    if isinstance(x, dict): return {k: bare(v) for k, v in x.items() if k != "receipt" and not (isinstance(v, dict) and "call" in v and "end" in v)}
    return [bare(v) for v in x] if isinstance(x, list) else x
print(json.dumps([body(f) for f in sys.argv[1:]], sort_keys=True))' "$T/seen.get.$1.$2" "$T/seen.tries.$1.$2" "$T/seen.land.$1.$2"
}
# differs <before> <after>: where the two reads part (the first 200 characters of each from there)
differs() { python3 -I -c 'import sys
a, b = sys.argv[1], sys.argv[2]
i = next((k for k in range(min(len(a), len(b))) if a[k] != b[k]), min(len(a), len(b)))
print("before: ...%s | after: ...%s" % (a[max(0, i - 60):i + 200], b[max(0, i - 60):i + 200]))' "$1" "$2"; }

# closed: r-closed closed by the table while b1 holds it; r-landed taken, handed in and finished by b2 (the landing)
b b1 take.closed tasks.take "{\"task\":\"${TK[r-closed]}\"}" && isdone take.closed || red "b1's take of r-closed: $(first "$T/take.closed.err" "$T/take.closed")"
b b2 take.landed tasks.take "{\"task\":\"${TK[r-landed]}\"}" && isdone take.landed || red "b2's take of r-landed: $(first "$T/take.landed.err" "$T/take.landed")"
hand b2 hand.landed r-landed row/r-landed
[ "$(jget "$T/hand.landed" reads)" = handed-in ] || red "b2's hand-in of r-landed does not read handed-in: $(first "$T/hand.landed.err" "$T/hand.landed")"
FIN="r-landed built on row/r-landed, landed"
finish b2 fin.landed r-landed "$FIN" && isdone fin.landed || red "b2's finish of r-landed (the landing): $(first "$T/fin.landed.err" "$T/fin.landed")"
CLOSEWHY="closed on the table: r-closed is folded into another row"
helper close.closed --close r-closed --reason "$CLOSEWHY" --table-state closed \
  && [ "$(cat "$T/close.closed")" = "closed: task ${TK[r-closed]} (row r-closed) from Taken, why: $CLOSEWHY" ] \
  || red "the helper's --close of r-closed: $(first "$T/close.closed.err" "$T/close.closed")"
helper close.landed --close r-landed --reason "landed" --table-state landed; rc=$?
[ $rc = 3 ] && grep -qF table.row_landed "$T/close.landed.err" && [ ! -s "$T/close.landed" ] || red "the helper's --close of the landed r-landed (exit $rc): $(first "$T/close.landed.err" "$T/close.landed")"
s=$(shape r-closed first); OWN=$(actor "$T/get.r-closed.first")
[ -n "$OWN" ] && [ "$OWN" != "$P1" ] && [ "$OWN" != "$P2" ] || red "the reads are signed by no Owner of his own: ${OWN:-none}"
case "$s" in "Done | "*" | $OWN | $CLOSEWHY") ;; *) red "r-closed does not read Done by the table's close: $s" ;; esac
s2=$(shape r-landed first)
case "$s2" in "Done | "*" | $P2 | $FIN") ;; *) red "r-landed does not read Done by b2's finish: $s2" ;; esac
declare -A RES1 AT1 BY1 TEXT1
BY1[r-closed]=$OWN; TEXT1[r-closed]=$CLOSEWHY; BY1[r-landed]=$P2; TEXT1[r-landed]=$FIN
for r in r-closed r-landed; do
  o "tries1.$r" tasks.tries "{\"task\":\"${TK[$r]}\"}" || red "tasks.tries of $r: $(first "$T/tries1.$r.err" "$T/tries1.$r")"
  read -r RES1[$r] AT1[$r] < <(got "tries1.$r" '" ".join(str(x) for x in next(([e["result"], e["at"]] for e in t.get("results") or [] if e["closes"]), ["none", "none"]))')
  [ -n "${AT1[$r]:-}" ] && [ "${AT1[$r]}" != none ] || red "tasks.tries of the Done $r gives no result that closes it: $(first "$T/tries1.$r")"
done
echo "closed: green (--close r-closed from Taken: $(cut -c1-90 "$T/close.closed")...; --close of the landed r-landed refused, exit 3, it stays Done by b2's finish; r-closed: $(echo "$s" | cut -c1-60)...)"

# refused: a refusal of the door, nothing on stdout, nothing changed
before=$(seen r-closed refused.before)
helper re.blank --reopen r-closed --reason "   "; rc=$?
[ $rc != 0 ] && [ $rc != 2 ] && [ ! -s "$T/re.blank" ] && grep -qF "must not be blank" "$T/re.blank.err" || red "a --reopen with a blank reason was not the door's refusal on stderr (exit $rc): $(first "$T/re.blank.err" "$T/re.blank")"
HDOOR=$SEAT_A helper re.seat --reopen r-closed --reason "opened again from the seats' side"; rc2=$?
[ $rc2 != 0 ] && [ $rc2 != 2 ] && [ ! -s "$T/re.seat" ] && [ -s "$T/re.seat.err" ] || red "a --reopen at the seats' side of the door, no key, was not refused on stderr (exit $rc2): $(first "$T/re.seat.err" "$T/re.seat")"
after=$(seen r-closed refused.after); [ "$after" = "$before" ] || red "a refused --reopen changed r-closed: $(differs "$before" "$after")"
echo "refused: green (a blank reason: exit $rc, $(tail -n +2 "$T/re.blank.err" | head -c 160 | tr '\n' ' '); the seats' side: exit $rc2, $(tail -n +2 "$T/re.seat.err" | head -c 120 | tr '\n' ' '); r-closed reads as before)"

# reopen: each opened again, in one act, with the reason as what is left
declare -A LEFT
for r in r-closed r-landed; do
  LEFT[$r]="opened again on the table: $r is built again, the conflict at its landing is left"
  helper reopen.$r --reopen "$r" --reason "${LEFT[$r]}" || red "the helper's --reopen of $r: $(first "$T/reopen.$r.err" "$T/reopen.$r")"
  [ "$(cat "$T/reopen.$r")" = "opened again: task ${TK[$r]} (row $r) from Done, now Open, left: ${LEFT[$r]}" ] || red "the --reopen line of $r does not name the case: $(first "$T/reopen.$r")"
  s=$(shape "$r" reopened)
  [ "$s" = "Open | None | None | None | None" ] || red "$r does not read Open with nobody holding it after the --reopen (state | holder | given to | result by | result text): $s"
done
o ready tasks.list '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":true}' || red "the Owner's ready tasks.list: $(first "$T/ready.err")"
for r in r-closed r-landed; do
  [ "$(got ready "any((x[-1] if isinstance(x, list) else x)['task'] == '${TK[$r]}' for x in t['tasks'])")" = True ] || red "the table's ready rows do not show $r: $(first "$T/ready")"
done
echo "reopen: green ($(cut -c1-150 "$T/reopen.r-closed")...; both read Open at tasks.get, nobody holding or given either, no result, both in the table's ready rows)"

# again: a second --reopen changes nothing
before=$(seen r-closed again.before)
helper again --reopen r-closed --reason "opened again twice" || red "the second --reopen of r-closed: $(first "$T/again.err" "$T/again")"
[ "$(cat "$T/again")" = "open already: task ${TK[r-closed]} (row r-closed) reads Open, held by nobody; nothing changed" ] || red "the second --reopen's line: $(first "$T/again")"
after=$(seen r-closed again.after); [ "$after" = "$before" ] || red "the second --reopen changed r-closed: $(differs "$before" "$after")"
echo "again: green (exit 0, $(cut -c1-140 "$T/again"); tasks.get, tasks.tries and the hand-in read as before)"

# claim: a seat takes each and hands it in
b b2 take2.closed tasks.take "{\"task\":\"${TK[r-closed]}\"}" && isdone take2.closed || red "b2's take of the reopened r-closed: $(first "$T/take2.closed.err" "$T/take2.closed")"
hand b2 hand2.closed r-closed row/r-closed
b b1 take2.landed tasks.take "{\"task\":\"${TK[r-landed]}\"}" && isdone take2.landed || red "b1's take of the reopened r-landed: $(first "$T/take2.landed.err" "$T/take2.landed")"
hand b1 hand2.landed r-landed row/r-landed-again
declare -A TAKER BRANCH; TAKER[r-closed]=$P2; TAKER[r-landed]=$P1; BRANCH[r-closed]=row/r-closed; BRANCH[r-landed]=row/r-landed-again
for r in r-closed r-landed; do
  s=$(shape "$r" taken)
  [ "$s" = "Taken | ${TAKER[$r]} | ${TAKER[$r]} | None | None" ] || red "$r does not read Taken by its new taker: $s"
  o "land.$r" program.landing "\"${TK[$r]}\"" || red "program.landing of $r: $(first "$T/land.$r.err" "$T/land.$r")"
  [ "$(jget "$T/land.$r" reads)" = handed-in ] && [ "$(jget "$T/land.$r" handed_in_by)" = "${TAKER[$r]}" ] && [ "$(jget "$T/land.$r" branch)" = "${BRANCH[$r]}" ] \
    || red "the hand-in of the reopened $r does not read handed-in by its taker on its branch: $(first "$T/land.$r")"
done
echo "claim: green (b2 took r-closed, which b1 held, and handed it in on row/r-closed; b1 took r-landed, which b2 finished, and handed it in on row/r-landed-again; each Taken, held by its taker)"

# held: a --reopen of the open and held task leaves its holder
before=$(seen r-closed held.before)
helper held --reopen r-closed --reason "opened again while b2 holds it" || red "the --reopen of the held r-closed: $(first "$T/held.err" "$T/held")"
[ "$(cat "$T/held")" = "open already: task ${TK[r-closed]} (row r-closed) reads Taken, held by $P2; nothing changed" ] || red "the --reopen of the held r-closed: $(first "$T/held")"
after=$(seen r-closed held.after); [ "$after" = "$before" ] || red "the --reopen of the held r-closed changed it: $(differs "$before" "$after")"
echo "held: green (exit 0, $(cut -c1-150 "$T/held")...; b2 still holds it, its hand-in on row/r-closed stands)"

# kept: the first Done readable in tasks.tries, set aside by the Owner with the reopen's reason
for r in r-closed r-landed; do
  o "tries.$r" tasks.tries "{\"task\":\"${TK[$r]}\"}" || red "tasks.tries of $r: $(first "$T/tries.$r.err")"
  python3 -I - "$T/tries.$r" "${RES1[$r]}" "${AT1[$r]}" "${BY1[$r]}" "${TEXT1[$r]}" "$OWN" "${LEFT[$r]}" > "$T/kept.$r" <<'PY' || red "the first Done of $r is not readable as it was, set aside by the Owner and why: $(first "$T/kept.$r")"
import json, sys
d = json.load(open(sys.argv[1])); t = d.get("output", d)
res, at, by, text, own, why = sys.argv[2:8]
first = [e for e in t.get("results") or [] if e["result"] == res]
ok = len(first) == 1 and str(first[0]["at"]) == at and first[0]["by"] == by and first[0]["text"] == text and first[0]["outcome"] == "Done" \
    and not first[0]["closes"] and (first[0].get("set_aside") or {}).get("by") == own and (first[0].get("set_aside") or {}).get("why") == why
print(json.dumps(first[0] if first else t)[:400]); sys.exit(0 if ok else 1)
PY
done
tries_end() { got "tries.$1" "' '.join('%s:%s:%s' % (x['by'][:12], x['number'], (x.get('ended') or {}).get('how')) for x in t['tries'])"; }
[ "$(tries_end r-closed)" = "${P1:0:12}:1:SetAside ${P2:0:12}:2:None" ] || red "the tries of r-closed: $(tries_end r-closed)"
[ "$(tries_end r-landed)" = "${P2:0:12}:1:Done ${P1:0:12}:2:None" ] || red "the tries of r-landed: $(tries_end r-landed)"
echo "kept: green (each first Done stands in tasks.tries as it was, by whom, at its time, with its words, set aside by ${OWN:0:12} with the reopen's reason; e.g. $(cut -c1-220 "$T/kept.r-landed"))"

# unknown: a row no task has
helper none --reopen r-nowhere --reason "no such row"; rc=$?
[ $rc = 4 ] && grep -qF tasks.not_found "$T/none.err" && [ ! -s "$T/none" ] || red "the --reopen of a row no task has (exit $rc): $(first "$T/none.err" "$T/none")"
echo "unknown: green (exit 4, $(cut -c1-140 "$T/none.err"))"

echo "table reopen in vault: green (the helper's --reopen opened a row closed by --close and a landed row again in ONE act, tasks.steer Reopen with its reason: Open, nobody holding it; taken and handed in again by another seat; the first Done readable in tasks.tries; a reopen of an open or held task changed nothing and kept its holder; a refusal of the door on stderr with nothing changed; a row with no task tasks.not_found)"
