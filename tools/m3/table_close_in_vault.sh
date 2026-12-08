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
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/table_close_in_vault.sh [--keep]
# One line a case, then the last line: "table close in vault: green (...)" or "table close in vault: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 piece: 7
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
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
  o "close.$r" tasks.steer "$(python3 -I -c 'import json, sys; print(json.dumps({"Close": {"task": sys.argv[1], "reason": sys.argv[2]}}))' "${TK[$r]}" "${WHYC[$r]}")"
  isdone "close.$r" || red "the Owner's close of $r ($(echo "$before" | tr ' ' '\n' | grep "^$r=")): $(first "$T/close.$r.err" "$T/close.$r")"
  [ "$(jget "$T/close.$r" verb)" = tasks.steer ] || red "the close of $r is not one act tasks.steer: $(first "$T/close.$r")"
done
OWN=$(actor "$T/close.c-open")
[ -n "$OWN" ] && [ "$OWN" != "$P1" ] && [ "$OWN" != "$P2" ] || red "the close is signed by no Owner of its own: ${OWN:-none}"
echo "close: green (the Owner ${OWN:0:12} closed each of the five in one act, tasks.steer Close with its reason, from Open, Taken, Open after a give-back, Open not ready, Taken and handed in)"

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
hs() { as_builder "$1" hook start --query "what is given to me to build" --place "$(rec "$1" place)" --room "$(rec "$1" room)" --table "$TABLE" > "$T/start.$1" 2> "$T/start.$1.err"; }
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
