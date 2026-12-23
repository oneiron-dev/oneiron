#!/usr/bin/env bash
# one_row_inside.sh: ONE BUILD TASK IS DISPATCHED, BUILT, TESTED AND LANDED WHOLLY INSIDE A VAULT (row
# m3-one-row-built-inside: M3's whole, THE BUILD MOVES IN). It chains the pieces that landed one by one, each through
# the door: the dispatch to a seat (dispatch_to_seat.sh), the git bridge's worktree (git_bridge.sh), the sandbox
# runner's fence (sandbox_run.sh), the landing with its after and grade (landing_parity.sh) and the second reading
# (second_reading.sh). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), one
# builder attached as the lane attaches one (tools/m2/lane.sh), a small git repository of its own (one script with one
# test) and a bare remote beside it (never a public remote), its own stand-in reader on the loopback (no key, no paid
# call, never the lock of the M1 model server), no unit, no lane or trial folder, no key printed. A table of two open
# rows is imported (lane.sh import): m3-inside, whose change passes its test, and m3-inside-red, whose change fails it.
#   dispatch  the dispatcher (the Owner) names the builder b1 by its roster note at the table and gives it both rows
#             (tasks.assign); b1's hook start shows them given to it by name; b1 takes them (its tries) and notes its plan;
#   worktree  b1, given git.worktree by the Owner, takes a worktree of the repository on a branch of each row through
#             the git bridge (git.worktree, read Made at main's commit); its confined session makes the change and commits;
#   test      b1's run of the row's done command (program.run, at the worktree's head) runs the row's test in the sandbox
#             runner behind the Landlock fence (sandbox-run): the receipt names the fence, the test's exit and its last
#             line, and is kept under the row's work id; m3-inside's passes, m3-inside-red's does not;
#   land      b1 hands both in (program.hand_in, on the route m3.builder) and lands them (program.land): m3-inside lands
#             on its receipt (the done command runs again in the fence on the merged tree, and the Owner's after and grade
#             run with the published commit) and the remote's main moves to it; m3-inside-red is refused
#             program.no_passed_run, and main stays where it was, the remote's and the repository's;
#   reading   the Owner dispatches the second reading of the landed row on the second route m3.reader
#             (program.second_reading, held and told again until done): the reader is sent one request and its findings
#             come back as rows under the row's work id (program.reading);
#   end       b1 finishes the row with its landing; tasks.get reads it Done with its try and result by b1, program.landing
#             landed at the published commit, and program.read the passed receipt at the handed-in head.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/one_row_inside.sh [--keep]
# One line a case, then the last line: "one row inside: green: one row dispatched, built in a worktree through the git
# bridge, tested in the sandbox runner, landed on its receipt and read a second time; the failing row refused (...)" or
# "one row inside: red, <first unexpected answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 whole: one row built inside
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "one row inside: red, $1"; exit 1; }
export GIT_ALLOW_PROTOCOL=file
READER_PID=""
cleanup() {
  if [ -n "$READER_PID" ]; then kill "$READER_PID" 2>/dev/null; wait "$READER_PID" 2>/dev/null; READER_PID=""; fi
  m1_cleanup
}
trap cleanup EXIT
build || red "$WHY"

# THE READER: the check's own stand-in, on the loopback (second_reading.sh's), named before A starts so A reaches it
python3 -I "$here/stand_in_reader.py" "$T/reader.record" > "$T/reader.log" 2>&1 & READER_PID=$!
port=""
for _ in $(seq 1 50); do port=$(sed -n 's/^port //p' "$T/reader.record" 2>/dev/null | head -1); [ -n "$port" ] && break; sleep .1; done
[ -n "$port" ] || red "the stand-in reader did not listen: $(first "$T/reader.log")"
M1_MODEL_SERVER=127.0.0.1:$port
sent() { grep -c '^request ' "$T/reader.record" 2>/dev/null; }

need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_pack git && need_pack model \
  && need_pack wire_chat && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "b1 was not attached: $WHY"
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
P1=$(person_of b1)
[ -n "$P1" ] && [ "$(rec b1 place)" != "$TABLE" ] || red "the builder has no person or no place of its own: ${P1:-none}"

# o <out> <verb> <place> <args>: the Owner's call; b <out> <verb> <place> <args>: the builder's own
o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
b() { as_builder b1 call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
js() { python3 -I -c 'import json, sys; it = iter(sys.argv[1:]); print(json.dumps({k: json.loads(v) for k, v in zip(it, it)}))' "$@"; }
q() { python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1]))' "$1"; }
# field <file> <python expression over d, the call's output>
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

# THE TWO ROUTES (second_reading.sh's): one server of our own, two models and two offers at the table's place (where the
# reading is asked), a route each
own='{"key":"wire_chat.own_server","place":"Vault","value":{"Text":"@SERVER@"}}'
route_set='{"key":"model.roles","place":"Vault","value":{"Map":{"m3.builder":{"List":[{"Text":"offer-m3-builder"}]},"m3.reader":{"List":[{"Text":"offer-m3-reader"}]}}}}'
ask "setting.set of wire_chat.own_server" "$T/s0" oa call setting.set "$(fill "$own" SERVER "$M1_MODEL_SERVER")" || red "$WHY"
ask "model.provider.put" "$T/s1" oa call model.provider.put --place "$TABLE" "$(fill "$M1_PROVIDER" SERVER "$M1_MODEL_SERVER")" || red "$WHY"
for m in builder reader; do
  ask "model.model.put of m3-$m-model" "$T/s2$m" oa call model.model.put --place "$TABLE" "$(fill "$M1_MODEL_ROW" MODEL "m3-$m-model")" || red "$WHY"
  offer=$(fill "$M1_OFFER" MODEL "m3-$m-model"); offer=${offer//offer-own-server/offer-m3-$m}
  ask "model.offer.put of offer-m3-$m" "$T/s3$m" oa call model.offer.put --place "$TABLE" "$offer" || red "$WHY"
done
ask "setting.set of model.roles" "$T/s4" oa call setting.set "$route_set" || red "$WHY"
ask "model.here.report" "$T/s5" oa call model.here.report --place "$TABLE" 'null' || red "$WHY"

# THE REPOSITORY: one script with one test on main, and a bare remote beside it
repo=$T/repo; remote=$T/remote.git
(
  git init -q --bare "$remote" && git init -q -b main "$repo" && cd "$repo" && git config user.name owner \
    && git config user.email owner@example.invalid && git config commit.gpgsign false \
    && printf '#!/bin/sh\n# the one test of this repository: line.txt says what the row asks for\nread -r line < line.txt || { echo "test: no line.txt"; exit 1; }\n[ "$line" = "built inside" ] || { echo "test: failed, line.txt says: $line"; exit 1; }\necho "test: ok, 1 passed"\n' > test.sh \
    && chmod +x test.sh && printf 'the small repository of one_row_inside.sh\n' > README && git add README test.sh \
    && git commit -qm "the first commit: one script with one test" && git push -q "$remote" main
) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"
MAIN=$(git -C "$repo" rev-parse main)

# THE TABLE: two open rows
python3 -I - "$T/table.sqlite" <<'PY' || red "the two-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for rid, pos, piece in (("m3-inside", 1, "line.txt says: built inside"), ("m3-inside-red", 2, "line.txt says what the row asks, in a hurry")):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", piece, "sh test.sh", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
TG=$(task_of m3-inside); TR=$(task_of m3-inside-red)
[ -n "$TG" ] && [ -n "$TR" ] || red "the import recorded no task for m3-inside or m3-inside-red: $(first "$FA/imported")"

# DISPATCH: the builder named b1 by its roster note at the table, given both rows by name; its hook start shows them
o roster notes.list "$TABLE" '{"kind":null,"tag":"lane-builder","about":null,"count":null}' || red "notes.list of the roster: $(first "$T/roster.err" "$T/roster")"
named=$(unwrap < "$T/roster" | python3 -I -c 'import json, sys; print(next((n["title"].rsplit(" ", 1)[1] for n in json.load(sys.stdin) if n["title"].startswith("lane builder b1 is the person ")), ""))')
[ "$named" = "$P1" ] || red "the roster at the table does not name b1's person: ${named:-nothing}"
for t in "$TG" "$TR"; do
  o assign tasks.assign "$TABLE" "{\"task\":\"$t\",\"to\":\"$named\"}" && isdone assign || red "the dispatcher's tasks.assign of $t to b1: $(first "$T/assign.err" "$T/assign")"
done
ONEIRON_REPLY_VIEW=whole as_builder b1 hook start --query "what is given to me to build" --place "$(rec b1 place)" --room "$(rec b1 room)" --table "$TABLE" > "$T/start" 2> "$T/start.err" \
  || red "b1's hook start failed: $(first "$T/start.err")"
grep -qF -- "- task $TG given to you by name at the table, assigned: m3-inside" "$T/start" \
  && grep -qF -- "- task $TR given to you by name at the table, assigned: m3-inside-red" "$T/start" \
  || red "b1's hook start does not show both rows given to it by name: $(first "$T/start" "$T/start.err")"
b take tasks.take "$TABLE" "{\"task\":\"$TG\"}" && isdone take && [ "$(actor "$T/take")" = "$P1" ] || red "b1's take of m3-inside: $(first "$T/take.err" "$T/take")"
o got tasks.get "$TABLE" "{\"task\":\"$TG\"}" || red "tasks.get of m3-inside: $(first "$T/got.err")"
TRY=$(jget "$T/got" attempt)
[ "$(jget "$T/got" state)" = Taken ] && [ "$(jget "$T/got" holder)" = "$P1" ] && [ -n "$TRY" ] || red "m3-inside does not read Taken by b1 with its try: $(first "$T/got")"
b taker tasks.take "$TABLE" "{\"task\":\"$TR\"}" && isdone taker || red "b1's take of m3-inside-red: $(first "$T/taker.err" "$T/taker")"
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "text": sys.argv[3], "tags": [], "about": [sys.argv[4]],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
b plan notes.create "$(rec b1 place)" "$(note_args plan "plan of m3-inside" "a worktree through the git bridge, line.txt, the test in the sandbox runner, hand in and land" "$TG")" && isdone plan \
  || red "b1's plan note: $(first "$T/plan.err" "$T/plan")"
echo "dispatch: green (the dispatcher named b1 (${P1:0:12}) from the roster at the table and gave it m3-inside ${TG:0:12} and m3-inside-red ${TR:0:12}; b1's hook start showed both given to it by name; b1 took them, its try ${TRY:0:12}, and noted its plan)"

# WORKTREE: b1 given git.worktree by the Owner; a worktree of each row's branch through the git bridge; the change
# made and committed by b1's confined session
ask "pack.list_verbs on A" "$T/verbs" oa call pack.list_verbs null || red "$WHY"
powers=$(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); verbs = d["output"] if isinstance(d, dict) and "output" in d else d
by = {v["name"]: v["power"] for v in verbs if isinstance(v, dict) and "name" in v and "power" in v}
print(json.dumps(sorted({by[n] for n in ["git.worktree", "git.worktree.read"]}), separators=(",", ":")))' "$T/verbs" 2> "$T/verbs.err") \
  || red "pack.list_verbs on A does not give git.worktree and git.worktree.read: $(first "$T/verbs.err" "$T/verbs")"
give='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":@POWERS@,"reach":"Vault","kind":"Ordinary","line_maxima":{},"widens":null}'
ask "grant.give of $powers to b1" "$T/give" oa call grant.give "$(fill "$give" PERSON "$P1" POWERS "$powers")" || red "$WHY"
[ "$(jget "$T/give" answer)" = done ] || red "grant.give of $powers to b1 did not answer done: $(first "$T/give")"
# worktree <row> <change line>: b1's worktree of row/<row>, read Made at main's commit, the change committed in it
worktree() {
  local row=$1 wt=$T/wt-$1 i st=""
  as_builder b1 call git.worktree "$(js repository "$(q "$repo")" branch "$(q "row/$row")" worktree "$(q "$wt")" base '"main"')" > "$T/wt.$row" 2> "$T/wt.$row.err" \
    || { WHY="b1's git.worktree of row/$row was refused: $(first "$T/wt.$row.err" "$T/wt.$row")"; return 1; }
  for i in $(seq 1 90); do
    as_builder b1 call git.worktree.read "$(q "$wt")" > "$T/wtr.$row" 2> "$T/wtr.$row.err"
    st=$(field "$T/wtr.$row" 'd["state"]'); [ -n "$st" ] && [ "$st" != Making ] && break; sleep 1
  done
  [ "$st" = Made ] && [ "$(field "$T/wtr.$row" 'd["who"]')" = "$P1" ] && [ "$(field "$T/wtr.$row" 'd["commit"]')" = "$MAIN" ] \
    || { WHY="b1's worktree of row/$row does not read Made by b1 at main's commit (last ${st:-none}): $(first "$T/wtr.$row.err" "$T/wtr.$row")"; return 1; }
  ( cd "$wt" && timeout 120 "$PA" confine --hide "$T/a.data" --hide "$T/a.keys" --keep "$SEAT_A" -- \
      sh -c 'printf "%s\n" "$1" > line.txt && git add line.txt && git -c commit.gpgsign=false -c user.name=b1 -c user.email=b1@example.invalid commit -q -m "$2" && git rev-parse HEAD' sh "$2" "the row $row: line.txt" ) \
    > "$T/commit.$row" 2> "$T/commit.$row.err" || { WHY="b1's session did not commit in its worktree of row/$row: $(first "$T/commit.$row.err" "$T/commit.$row")"; return 1; }
  HEAD_NOW=$(tail -1 "$T/commit.$row")
  [ -n "$HEAD_NOW" ] && [ "$(git -C "$repo" rev-parse "refs/heads/row/$row")" = "$HEAD_NOW" ] || { WHY="the repository's row/$row is not at b1's commit ${HEAD_NOW:-none}"; return 1; }
}
worktree m3-inside "built inside" || red "$WHY"; HG=$HEAD_NOW
worktree m3-inside-red "built in a hurry" || red "$WHY"; HR=$HEAD_NOW
[ "$(git -C "$repo" rev-parse main)" = "$MAIN" ] || red "main moved while b1 built"
echo "worktree: green (b1, given git.worktree, took a worktree of row/m3-inside and of row/m3-inside-red through the git bridge, each Made at main's ${MAIN:0:10}; its confined session committed line.txt: row/m3-inside at ${HG:0:10}, row/m3-inside-red at ${HR:0:10}; main unmoved)"

# TEST: the row's done command, plain 'sh test.sh', run by b1 through the door: program.run runs it in the sandbox
# runner behind the fence, and the fence is read from program.read's receipt (row program-run-fenced)
done_cmd='sh test.sh'; done_expect='test: ok, 1 passed'
# run <task> <row>: program.run of the done command in b1's worktree of the row, read until it ended; RUN_READ is its read
run() {
  local i
  b run program.run "$TABLE" "$(js work "$(q "$1")" worktree "$(q "$T/wt-$2")" command "$(q "$done_cmd")" expect "$(q "$done_expect")" env '[]')" && isdone run \
    || { WHY="b1's program.run of row/$2: $(first "$T/run.err" "$T/run")"; return 1; }
  for i in $(seq 1 300); do b "read.$2" program.read "$TABLE" "$(q "$1")" && [ "$(jget "$T/read.$2" state)" = Ended ] && return 0; sleep .5; done
  WHY="b1's run of row/$2 did not end in 150 s: $(first "$T/read.$2")"; return 1
}
receipt_line() { field "$T/read.$1" '"receipt: fence %s, exit %s, last line: %s" % (d.get("fence"), d.get("exit"), d.get("last"))'; }
run "$TG" m3-inside || red "$WHY"
RG=$(receipt_line m3-inside)
[ "$(jget "$T/read.m3-inside" passed)" = true ] && [ "$(jget "$T/read.m3-inside" commit)" = "$HG" ] \
  && [[ "$RG" == "receipt: fence host.fence.linux_landlock_run, exit 0, last line: test: ok, 1 passed" ]] \
  || red "m3-inside's run did not pass at its head with the fence's receipt: ${RG:-no receipt line}: $(first "$T/read.m3-inside")"
run "$TR" m3-inside-red || red "$WHY"
RR=$(receipt_line m3-inside-red)
[ "$(jget "$T/read.m3-inside-red" passed)" = false ] && [[ "$RR" == "receipt: fence host.fence.linux_landlock_run, exit 1, last line: test: failed, line.txt says: built in a hurry" ]] \
  || red "m3-inside-red's run did not fail its test in the fence: ${RR:-no receipt line}: $(first "$T/read.m3-inside-red")"
echo "test: green (b1's program.run of each row's done command '$done_cmd' ran its test in the sandbox runner, the fence read from program.read's receipt, kept under the row's work id: m3-inside passed at ${HG:0:10} ($RG); m3-inside-red did not ($RR))"

# LAND: the Owner's after and grade set; both rows handed in on the builder's route and landed by b1
owner_sets() {
  ask "setting.set of $1 by the Owner" "$T/set" oa call setting.set "$(js key "$(q "$1")" place '"Vault"' value "{\"Text\":$(q "$2")}")" && [ "$(jget "$T/set" answer)" = done ] \
    || { WHY="setting.set of $1, the Owner's own act: ${WHY:-$(first "$T/set")}"; return 1; }
}
owner_sets program.land.after '[ "$LAND_COMMIT" = "$1" ] || { echo "the after was not given the commit"; exit 1; }; echo "ran at $1"' || red "$WHY"
owner_sets program.land.grade 'if [ "$(git show "$1:line.txt" 2> /dev/null)" = "built inside" ]; then echo "green at $1"; else echo "red at $1"; exit 1; fi' || red "$WHY"
hand() { b "hand.$2" program.hand_in "$TABLE" "$(js work "$(q "$1")" repo "$(q "$repo")" branch "$(q "row/$2")" head "$(q "$3")" route '"m3.builder"')"; }
hand "$TG" m3-inside "$HG" && [ "$(jget "$T/hand.m3-inside" reads)" = handed-in ] || red "b1's hand-in of m3-inside: $(first "$T/hand.m3-inside.err" "$T/hand.m3-inside")"
landit() { b "land.$2" program.land "$TABLE" "$(js work "$(q "$1")" target '"main"' remote "$(q "$remote")" private '""')"; }
landit "$TG" m3-inside && isdone land.m3-inside || red "b1's program.land of m3-inside: $(first "$T/land.m3-inside.err" "$T/land.m3-inside")"
reads=""
for _ in $(seq 1 120); do
  b landing program.landing "$TABLE" "$(q "$TG")" && reads=$(jget "$T/landing" reads)
  [ -n "$reads" ] && [ "$reads" != landing ] && break; sleep 1
done
C1=$(jget "$T/landing" commit)
[ "$reads" = landed ] && [ -n "$C1" ] || red "m3-inside does not read landed: $(first "$T/landing")"
[ "$(git --git-dir="$remote" rev-parse main)" = "$C1" ] && [ "$(git -C "$repo" rev-parse main)" = "$C1" ] || red "main is not at the landed $C1 (the remote's at $(git --git-dir="$remote" rev-parse main))"
[ "$(git --git-dir="$remote" show "$C1:line.txt")" = "built inside" ] || red "the landed commit does not hold the row's change"
S1=$(jget "$T/landing" scan)
[[ "$S1" == *"the done command, passed on the merged tree"* ]] && [ "$(jget "$T/landing" after)" = "after: ran at $C1" ] && [ "$(jget "$T/landing" grade)" = "grade: green at $C1" ] \
  || red "the landed record does not hold the check on the merged tree, the after and the grade at $C1: $(first "$T/landing")"
hand "$TR" m3-inside-red "$HR"
if [ "$(jget "$T/hand.m3-inside-red" reads)" = handed-in ]; then
  landit "$TR" m3-inside-red
  ! isdone land.m3-inside-red && grep -qF program.no_passed_run "$T/land.m3-inside-red" "$T/land.m3-inside-red.err" \
    || red "the landing of m3-inside-red, whose test failed, was not refused program.no_passed_run: $(first "$T/land.m3-inside-red.err" "$T/land.m3-inside-red")"
  refusal="its landing refused program.no_passed_run"
else
  grep -qF program.no_passed_run "$T/hand.m3-inside-red" "$T/hand.m3-inside-red.err" || red "b1's hand-in of m3-inside-red: $(first "$T/hand.m3-inside-red.err" "$T/hand.m3-inside-red")"
  refusal="its hand-in refused program.no_passed_run"
fi
sleep "${M1_TURN_SECS:-2}"
[ "$(git --git-dir="$remote" rev-parse main)" = "$C1" ] && [ "$(git -C "$repo" rev-parse main)" = "$C1" ] \
  || red "main moved after the failing row's landing was asked: the remote's at $(git --git-dir="$remote" rev-parse main), not $C1"
git --git-dir="$remote" log --format=%H main | grep -qx "$HR" && red "the remote's main holds the failing row's commit"
git --git-dir="$remote" show "main:line.txt" | grep -qx "built in a hurry" && red "the remote's main holds the failing row's change"
echo "land: green (m3-inside landed on its receipt at ${C1:0:10}: $(sed 's/;.*//' <<< "$S1"), $(jget "$T/landing" after), $(jget "$T/landing" grade); m3-inside-red: $refusal, main unmoved at ${C1:0:10})"

# UNFENCED: a passed receipt that names no fence (the Owner's own run, as the host's user, of the same done command at
# row/m3-inside's head under a plain work id) is refused by program.land by name, and main stays where it was
WU=m3-unfenced-$(basename "$T")
o urun program.run "$TABLE" "$(js work "$(q "$WU")" worktree "$(q "$T/wt-m3-inside")" command "$(q "$done_cmd")" expect "$(q "$done_expect")" env '[]')" && isdone urun \
  || red "the Owner's program.run of row/m3-inside under $WU: $(first "$T/urun.err" "$T/urun")"
for _ in $(seq 1 300); do o uread program.read "$TABLE" "$(q "$WU")" && [ "$(jget "$T/uread" state)" = Ended ] && break; sleep .5; done
[ "$(jget "$T/uread" passed)" = true ] && [ "$(jget "$T/uread" commit)" = "$HG" ] && [ "$(field "$T/uread" 'd.get("fence")')" = null ] \
  || red "the Owner's own run under $WU did not pass at ${HG:0:10} with no fence on its receipt: $(first "$T/uread")"
b uhand program.hand_in "$TABLE" "$(js work "$(q "$WU")" repo "$(q "$repo")" branch '"row/m3-inside"' head "$(q "$HG")" route '"m3.builder"')" && [ "$(jget "$T/uhand" reads)" = handed-in ] \
  || red "b1's hand-in of $WU: $(first "$T/uhand.err" "$T/uhand")"
b uland program.land "$TABLE" "$(js work "$(q "$WU")" target '"main"' remote "$(q "$remote")" private '""')"
! isdone uland && grep -qF program.run_not_fenced "$T/uland" "$T/uland.err" \
  || red "b1's program.land of a passed receipt with no fence was not refused program.run_not_fenced: $(first "$T/uland.err" "$T/uland")"
sleep "${M1_TURN_SECS:-2}"
[ "$(git --git-dir="$remote" rev-parse main)" = "$C1" ] || red "main moved after the landing of a receipt with no fence was asked"
echo "unfenced: green (the Owner's own run of '$done_cmd' at ${HG:0:10} under $WU passed with no fence on program.read's receipt; b1's program.land of it was refused by name, program.run_not_fenced; main unmoved at ${C1:0:10})"

# READING: the second reading of the landed row, dispatched by the Owner on the second route, back on the row
ask "setting.set of program.reading.route" "$T/s6" oa call setting.set '{"key":"program.reading.route","place":"Vault","value":{"Text":"m3.reader"}}' || red "$WHY"
[ "$(sent)" = 0 ] || red "the reader was sent $(sent) requests before the reading was dispatched"
call="m3-whole-reading-$(basename "$T")"
ask_reading() { oa call program.second_reading --place "$TABLE" --call "$call" "$(js work "$(q "$TG")" branch '"row/m3-inside"' piece '"M3 whole: one row built inside"' route null)" > "$T/r.read" 2> "$T/r.read.err"; rc=$?; }
ends=$(( $(date +%s) + ${M3_READING_SECS:-120} ))
ask_reading
while [ "$rc" = 0 ] && grep -q '"answer":"held"' "$T/r.read"; do
  [ "$(date +%s)" -lt "$ends" ] || red "the second reading is still held ${M3_READING_SECS:-120} s after it was asked: $(first "$T/r.read")"
  sleep 1; ask_reading
done
[ "$rc" = 0 ] && isdone r.read || red "the second reading on m3.reader did not answer done (exit $rc): $(first "$T/r.read.err" "$T/r.read")"
[ "$(sent)" = 1 ] && grep -q '^request m3-reader-model /v1/chat/completions$' "$T/reader.record" || red "the reader was not sent ONE request for m3-reader-model: $(first "$T/reader.record")"
o seen program.reading "$TABLE" "$(q "$TG")" || red "program.reading of m3-inside: $(first "$T/seen.err" "$T/seen")"
rd=$(field "$T/seen" '"%s %s %s %s %d" % (d["work"], d["builder_route"], d["reading"]["route"], d["reading"]["reader"], len([r for r in d["rows"] if r["work"] == d["work"] and r["route"] == "m3.reader" and r["text"]]))')
[[ "$rd" == "$TG m3.builder m3.reader "*"m3-reader-model 2" ]] && [ "$(jget "$T/seen" findings)" = 2 ] \
  || red "program.reading of m3-inside does not show 2 finding rows of the row's work id from the route m3.reader: ${rd:-nothing}: $(first "$T/seen")"
echo "reading: green (the second reading of the landed row was dispatched on m3.reader, the reader sent one request; 2 finding rows came back under the row's work id ${TG:0:12}, naming the route and the reader $(cut -d' ' -f4 <<< "$rd"))"

# END: the row finished by b1 with its landing; its try, receipt and commit read on it
b finish tasks.finish "$TABLE" "$(js task "$(q "$TG")" attempt null result "$(q "landed at $C1 on its receipt: $RG")" behind null judged null)" && isdone finish \
  || red "b1's finish of m3-inside: $(first "$T/finish.err" "$T/finish")"
o end tasks.get "$TABLE" "{\"task\":\"$TG\"}" || red "tasks.get of m3-inside at the end: $(first "$T/end.err")"
[ "$(jget "$T/end" state)" = Done ] && [ "$(field "$T/end" 'd["result"]["attempt"]')" = "$TRY" ] && [ "$(field "$T/end" 'd["result"]["by"]')" = "$P1" ] \
  && [[ "$(field "$T/end" 'd["result"]["text"]')" == "landed at $C1 on its receipt: "* ]] \
  || red "m3-inside does not end Done with its try ${TRY:0:12} and b1's result naming the commit: $(first "$T/end")"
o endland program.landing "$TABLE" "$(q "$TG")" && [ "$(jget "$T/endland" reads)" = landed ] && [ "$(jget "$T/endland" commit)" = "$C1" ] && [ "$(jget "$T/endland" handed_in_by)" = "$P1" ] \
  || red "the dispatcher does not read m3-inside landed at $C1, handed in by b1: $(first "$T/endland")"
o endrun program.read "$TABLE" "$(q "$TG")" && [ "$(jget "$T/endrun" passed)" = true ] && [ "$(jget "$T/endrun" commit)" = "$HG" ] \
  || red "the dispatcher does not read m3-inside's passed receipt at ${HG:0:10}: $(first "$T/endrun")"
echo "end: green (m3-inside reads Done with its try ${TRY:0:12} and b1's result, landed at ${C1:0:10} handed in by b1, its receipt passed at ${HG:0:10})"

echo "one row inside: green: one row dispatched, built in a worktree through the git bridge, tested in the sandbox runner, landed on its receipt and read a second time; the failing row refused (m3-inside landed at ${C1:0:10}, m3-inside-red refused with main unmoved)"
