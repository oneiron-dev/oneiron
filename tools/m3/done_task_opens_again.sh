#!/usr/bin/env bash
# done_task_opens_again.sh: A DONE TASK OPENS AGAIN BY A RECORDED ACT (row m3-done-task-opens-again). Its OWN scratch
# vault on A (this machine) and B (a second host on this machine; no ssh), two builders attached as the lane attaches
# one (tools/m2/lane.sh), no unit, no lane or trial folder, no key printed. A table of four rows is imported (lane.sh
# import): d-held (taken by b1, then closed by the table while b1 holds it), d-done (taken by b1 and finished by it),
# d-open (never taken, closed by the table) and d-live (open; never closed).
#   close    the Owner closes d-held and d-open (tasks.steer Close, with a reason); b1 finishes d-done: each reads Done
#            through the door (tasks.get: the result, by whom), and the time of each first Done is kept by the check;
#   refused  a seat that may not close a task (b2: no steering power) is refused its reopen by name (grant.missing_power),
#            and the Owner's reopen of a task that is not Done (d-live, Open) is refused tasks.not_in_that_state; both
#            change nothing;
#   reopen   the Owner opens each of the three again in ONE act with a reason (tasks.steer Reopen): each reads Open at
#            tasks.get (no result, no holder, nobody it is given to), in the Owner's tasks.list and in its ready rows;
#   kept     tasks.tries of each: the first Done stands, unchanged (by, time, text) and set aside by the Owner, when and
#            why (the reopen's reason); b1's try of d-held ended at the first close with its reason, b1's try of d-done
#            ended Done with its words; nothing deleted or rewritten;
#   claim    claimed like any open task: b2 takes d-held (b1 held it before), b1 takes d-done again (its try number 2),
#            b2 takes d-open; each read back Taken, held by its taker;
#   again    a later close makes each Done again (the Owner's close of d-held, b1's finish of d-done, b2's finish of
#            d-open), read back Done with the new result; the first Done still readable beside it with its time, and a
#            take afterwards is refused as of any closed task.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/done_task_opens_again.sh [--keep]
# With no M1_PROGRAM it builds this tree's program first (cargo). One line a case, then the last line: "done task opens
# again: green (...)" or "done task opens again: red, <first unexpected answer>"; exit 0, 1, 2 (an argument other than
# --keep: this usage).
# M3 piece: 7
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "done task opens again: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "b1 was not attached: $WHY"
lane_builder b2 || red "b2 was not attached: $WHY"
P1=$(person_of b1); P2=$(person_of b2)
[ -n "$P1" ] && [ -n "$P2" ] && [ "$P1" != "$P2" ] || red "the two builders have no persons of their own: ${P1:-none}, ${P2:-none}"
echo "seated: b1 ${P1:0:12} and b2 ${P2:0:12}, each at a place of its own with its room; the table at ${TABLE:0:12}"

python3 -I - "$T/table.sqlite" <<'PY' || red "the four-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
rows = (("d-held", "a row the table closes while a seat holds it"), ("d-done", "a row its builder finishes"),
        ("d-open", "a row the table closes, never taken"), ("d-live", "a row that stays open"))
for pos, (rid, piece) in enumerate(rows, 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", piece, "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
declare -A TK
for r in d-held d-done d-open d-live; do TK[$r]=$(task_of "$r"); [ -n "${TK[$r]}" ] || red "the import recorded no task for $r: $(first "$FA/imported")"; done

o() { oa call "$2" --place "$TABLE" "$3" > "$T/$1" 2> "$T/$1.err"; }
b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
refused_as() { ! isdone "$1" && grep -qF -- "$2" "$T/$1" "$T/$1.err"; }
why() { python3 -I -c 'import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: print(open(sys.argv[1]).read().strip()[:400]); sys.exit()
print(d.get("message") or d.get("answer") or json.dumps(d)[:400])' "$T/$1"; }
js() { python3 -I -c 'import json, sys; print(json.dumps({k: v for k, v in zip(sys.argv[1::2], sys.argv[2::2])}))' "$@"; }
steer() { python3 -I -c 'import json, sys; print(json.dumps({sys.argv[1]: {"task": sys.argv[2], sys.argv[3]: sys.argv[4]}}))' "$@"; }
# got <file> <python expression over t, the output>: prints the expression's value (json for a list or a dict)
got() { python3 -I -c 'import json, sys
d = json.load(open(sys.argv[1])); t = d.get("output", d)
v = eval(sys.argv[2])
print(json.dumps(v) if isinstance(v, (list, dict)) else v)' "$T/$1" "$2" 2> /dev/null; }
read_task() { o "get.$1.$2" tasks.get "{\"task\":\"${TK[$1]}\"}" || red "tasks.get of $1: $(first "$T/get.$1.$2.err" "$T/get.$1.$2")"; }
# shape <row> <tag>: "state holder assignee result.by result.text" of the task as tasks.get reads it
shape() { read_task "$1" "$2"; got "get.$1.$2" '" | ".join(str(x) for x in (t["state"], t.get("holder"), t.get("assignee"), (t.get("result") or {}).get("by"), (t.get("result") or {}).get("text")))'; }

# close: the first Done of each, read back through the door
b b1 take.held tasks.take "{\"task\":\"${TK[d-held]}\"}" && isdone take.held || red "b1's take of d-held: $(first "$T/take.held.err" "$T/take.held")"
b b1 take.done tasks.take "{\"task\":\"${TK[d-done]}\"}" && isdone take.done || red "b1's take of d-done: $(first "$T/take.done.err" "$T/take.done")"
FIN1="d-done built on row/d-done, its check green"
b b1 fin.done tasks.finish "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "attempt": None, "result": sys.argv[2], "behind": None, "judged": None}))' "${TK[d-done]}" "$FIN1")" && isdone fin.done \
  || red "b1's finish of d-done: $(first "$T/fin.done.err" "$T/fin.done")"
declare -A CLOSE1
CLOSE1[d-held]="closed on the table: d-held is folded into d-open"; CLOSE1[d-open]="closed on the table: not needed now"; CLOSE1[d-done]=$FIN1
for r in d-held d-open; do
  o "close1.$r" tasks.steer "$(steer Close "${TK[$r]}" reason "${CLOSE1[$r]}")" && isdone "close1.$r" || red "the Owner's close of $r: $(first "$T/close1.$r.err" "$T/close1.$r")"
done
OWN=$(actor "$T/close1.d-open")
[ -n "$OWN" ] && [ "$OWN" != "$P1" ] && [ "$OWN" != "$P2" ] || red "the close is signed by no Owner of its own: ${OWN:-none}"
declare -A BY1
BY1[d-held]=$OWN; BY1[d-open]=$OWN; BY1[d-done]=$P1
for r in d-held d-done d-open; do
  s=$(shape "$r" first)
  case "$s" in "Done | "*" | ${BY1[$r]} | ${CLOSE1[$r]}") ;; *) red "$r does not read Done by its first close through the door: $s" ;; esac
done
# the first Done's time, as the tries read gives it now (before any reopen)
declare -A AT1 RES1
for r in d-held d-done d-open; do
  o "tries1.$r" tasks.tries "{\"task\":\"${TK[$r]}\"}" || red "tasks.tries of $r: $(first "$T/tries1.$r.err" "$T/tries1.$r")"
  read -r RES1[$r] AT1[$r] < <(got "tries1.$r" '" ".join(str(x) for x in next(([e["result"], e["at"]] for e in t.get("results") or [] if e["closes"]), ["none", "none"]))')
  [ -n "${AT1[$r]:-}" ] && [ "${AT1[$r]}" != none ] || red "tasks.tries of the Done $r gives no result that closes it: $(first "$T/tries1.$r")"
done
echo "close: green (d-held closed by the Owner while b1 holds it, d-open closed by him, d-done finished by b1; each read back Done with its result, e.g. d-held: $(shape d-held show | cut -c1-200))"

# refused: a seat that may not close the task; a task that is not Done
o rb.before tasks.get "{\"task\":\"${TK[d-held]}\"}"
b b2 re.b2 tasks.steer "$(steer Reopen "${TK[d-held]}" left "b2 wants to build it")"
refused_as re.b2 grant.missing_power || red "b2's reopen of d-held was not refused grant.missing_power: $(first "$T/re.b2" "$T/re.b2.err")"
[ "$(shape d-held after-b2)" = "$(shape d-held first)" ] || red "b2's refused reopen changed d-held: $(shape d-held after-b2)"
o re.live tasks.steer "$(steer Reopen "${TK[d-live]}" left "it is open already")"
refused_as re.live tasks.not_in_that_state || red "the Owner's reopen of the open d-live was not refused tasks.not_in_that_state: $(first "$T/re.live" "$T/re.live.err")"
[ "$(shape d-live after)" = "Open | None | None | None | None" ] || red "the refused reopen changed d-live: $(shape d-live after)"
echo "refused: green (b2, who may not close the task: $(first "$T/re.b2.err" "$T/re.b2" | cut -c1-140); a task not Done: $(why re.live | cut -c1-140))"

# reopen: one act each, with a reason
declare -A WHYO
for r in d-held d-done d-open; do
  WHYO[$r]="opened again on the table: $r is built again, the conflict at its landing is left"
  o "reopen.$r" tasks.steer "$(steer Reopen "${TK[$r]}" left "${WHYO[$r]}")" && isdone "reopen.$r" || red "the Owner's reopen of $r: $(first "$T/reopen.$r.err" "$T/reopen.$r")"
  [ "$(got "reopen.$r" 't["state"]')" = Open ] || red "the Owner's reopen of $r answers $(got "reopen.$r" 't["state"]'), not Open: $(first "$T/reopen.$r")"
  s=$(shape "$r" reopened)
  [ "$s" = "Open | None | None | None | None" ] || red "$r does not read Open after the reopen (state | holder | given to | result by | result text): $s"
done
[ "$(actor "$T/reopen.d-held")" = "$OWN" ] || red "the reopen is not signed by the Owner: $(actor "$T/reopen.d-held")"
o list tasks.list '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":false}' || red "the Owner's tasks.list: $(first "$T/list.err")"
o ready tasks.list '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":true}' || red "the Owner's ready tasks.list: $(first "$T/ready.err")"
for r in d-held d-done d-open; do
  [ "$(got list "next((x[-1] if isinstance(x, list) else x)['state'] for x in t['tasks'] if (x[-1] if isinstance(x, list) else x)['task'] == '${TK[$r]}')")" = Open ] || red "the table's list does not show $r open: $(first "$T/list")"
  [ "$(got ready "any((x[-1] if isinstance(x, list) else x)['task'] == '${TK[$r]}' for x in t['tasks'])")" = True ] || red "the table's ready rows do not show $r: $(first "$T/ready")"
done
echo "reopen: green (the Owner ${OWN:0:12} opened each again in one act, tasks.steer Reopen with its reason; tasks.get, the table's list and its ready rows show the three open, nobody holding or given any)"

# kept: the first Done and its time, who opened it again, when and why; the tries as they ended
kept() {  # <row> <tag>: the first result stands unchanged, set aside by the Owner with the reopen's reason
  o "tries.$1.$2" tasks.tries "{\"task\":\"${TK[$1]}\"}" || return 1
  python3 -I - "$T/tries.$1.$2" "${RES1[$1]}" "${AT1[$1]}" "${BY1[$1]}" "${CLOSE1[$1]}" "$OWN" "${WHYO[$1]}" <<'PY'
import json, sys
d = json.load(open(sys.argv[1])); t = d.get("output", d)
res, at, by, text, own, why = sys.argv[2:8]
first = [e for e in t.get("results") or [] if e["result"] == res]
ok = len(first) == 1 and str(first[0]["at"]) == at and first[0]["by"] == by and first[0]["text"] == text and first[0]["outcome"] == "Done" \
    and not first[0]["closes"] and (first[0].get("set_aside") or {}).get("by") == own and (first[0].get("set_aside") or {}).get("why") == why \
    and int((first[0].get("set_aside") or {}).get("at") or 0) >= int(at)
print(json.dumps(first[0] if first else t)[:500]); sys.exit(0 if ok else 1)
PY
}
for r in d-held d-done d-open; do kept "$r" reopened > "$T/kept.$r" || red "the first Done of $r is not kept as it was, set aside by the Owner, when and why: $(first "$T/kept.$r")"; done
tries_end() { got "tries.$1.$2" "' '.join('%s:%s:%s:%s' % (x['by'][:12], x['number'], (x.get('ended') or {}).get('how'), (x.get('ended') or {}).get('text')) for x in t['tries'])"; }
[ "$(tries_end d-held reopened)" = "${P1:0:12}:1:SetAside:${CLOSE1[d-held]}" ] || red "b1's try of d-held does not stay ended at the first close with its reason: $(tries_end d-held reopened)"
[ "$(got tries.d-held.reopened "str(t['tries'][0]['ended']['at'])")" = "${AT1[d-held]}" ] || red "b1's try of d-held does not end at the time of the first close: $(first "$T/tries.d-held.reopened")"
[ "$(tries_end d-done reopened)" = "${P1:0:12}:1:Done:$FIN1" ] || red "b1's try of d-done does not stay ended Done with its words: $(tries_end d-done reopened)"
echo "kept: green (each first Done stands as it was, by whom, at its time, with its words, set aside by ${OWN:0:12} and why; e.g. $(cut -c1-260 "$T/kept.d-held"))"

# claim: like any open task
b b2 take2.held tasks.take "{\"task\":\"${TK[d-held]}\"}" && isdone take2.held || red "b2's take of the reopened d-held: $(first "$T/take2.held.err" "$T/take2.held")"
b b1 take2.done tasks.take "{\"task\":\"${TK[d-done]}\"}" && isdone take2.done || red "b1's take again of the reopened d-done: $(first "$T/take2.done.err" "$T/take2.done")"
b b2 take2.open tasks.take "{\"task\":\"${TK[d-open]}\"}" && isdone take2.open || red "b2's take of the reopened d-open: $(first "$T/take2.open.err" "$T/take2.open")"
declare -A TAKER; TAKER[d-held]=$P2; TAKER[d-done]=$P1; TAKER[d-open]=$P2
for r in d-held d-done d-open; do
  s=$(shape "$r" taken)
  [ "$s" = "Taken | ${TAKER[$r]} | ${TAKER[$r]} | None | None" ] || red "$r does not read Taken by its new taker: $s"
done
o tries2 tasks.tries "{\"task\":\"${TK[d-done]}\"}"
[ "$(got tries2 "' '.join('%s:%s' % (x['by'][:12], x['number']) for x in t['tries'])")" = "${P1:0:12}:1 ${P1:0:12}:2" ] || red "b1's second try of d-done is not try 2 after try 1: $(first "$T/tries2")"
echo "claim: green (b2 took d-held, which b1 held before; b1 took d-done again as try 2; b2 took d-open; each read back Taken by its taker)"

# again: a later close makes each Done again; the first Done still readable
CLOSE1B="closed on the table again: d-held is folded into d-open after all"
o close2.d-held tasks.steer "$(steer Close "${TK[d-held]}" reason "$CLOSE1B")" && isdone close2.d-held || red "the Owner's second close of d-held: $(first "$T/close2.d-held.err" "$T/close2.d-held")"
FIN2="d-done built again on row/d-done, its check green"
b b1 fin2.done tasks.finish "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "attempt": None, "result": sys.argv[2], "behind": None, "judged": None}))' "${TK[d-done]}" "$FIN2")" && isdone fin2.done \
  || red "b1's second finish of d-done: $(first "$T/fin2.done.err" "$T/fin2.done")"
FIN3="d-open built on row/d-open, its check green"
b b2 fin2.open tasks.finish "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "attempt": None, "result": sys.argv[2], "behind": None, "judged": None}))' "${TK[d-open]}" "$FIN3")" && isdone fin2.open \
  || red "b2's finish of d-open: $(first "$T/fin2.open.err" "$T/fin2.open")"
declare -A BY2 TEXT2; BY2[d-held]=$OWN; TEXT2[d-held]=$CLOSE1B; BY2[d-done]=$P1; TEXT2[d-done]=$FIN2; BY2[d-open]=$P2; TEXT2[d-open]=$FIN3
for r in d-held d-done d-open; do
  s=$(shape "$r" again)
  case "$s" in "Done | "*" | ${BY2[$r]} | ${TEXT2[$r]}") ;; *) red "$r does not read Done again by its later close: $s" ;; esac
  kept "$r" again > "$T/kept2.$r" || red "after the later close the first Done of $r is not readable as it was: $(first "$T/kept2.$r")"
  [ "$(got "tries.$r.again" "[[e['by'], e['text'], e['closes'], e.get('set_aside')] for e in t['results']][-1]")" = "$(python3 -I -c 'import json, sys; print(json.dumps([sys.argv[1], sys.argv[2], True, None]))' "${BY2[$r]}" "${TEXT2[$r]}")" ] \
    || red "the tries read of $r does not give the later Done as the one that closes it now: $(first "$T/tries.$r.again")"
done
[ "$(tries_end d-held again)" = "${P1:0:12}:1:SetAside:${CLOSE1[d-held]} ${P2:0:12}:2:SetAside:$CLOSE1B" ] || red "the tries of d-held after the later close: $(tries_end d-held again)"
b b1 take3.held tasks.take "{\"task\":\"${TK[d-held]}\"}"
refused_as take3.held tasks.not_in_that_state || red "a take of d-held, Done again, was not refused: $(first "$T/take3.held" "$T/take3.held.err")"
echo "again: green (d-held closed again by the Owner, d-done finished again by b1, d-open finished by b2: each Done again with its new result; the first Done still read beside it with its time; a take then refused: $(why take3.held | cut -c1-120))"

echo "done task opens again: green (the Owner opened a Done task again in ONE recorded act, tasks.steer Reopen with its reason, from a table close while held, a builder's finish and a close never taken; who, when and why kept and the first Done readable with its time; claimed like any open task and Done again by a later close; a seat that may not close it and a task not Done refused by name)"
