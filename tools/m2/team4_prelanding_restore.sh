#!/usr/bin/env bash
# team4_prelanding_restore.sh: THE SECOND TRY KEPT ACROSS A RESTORE (fourth team read; the small operational case).
# One scratch vault on A (this machine) and B (a second host on this machine; no ssh), two real builders attached as the
# lane attaches one, no unit, no live service, no key printed, no sqlite table: the row is created INSIDE the vault with
# tasks.create.
#   the day   b1 takes carry, commits the first half on row/carry and gives it back with its state (done, running, next,
#             files, "branch: row/carry at <the newest commit>"); b2 takes it (try 2); b2's hook start must show b1's
#             next action and newest commit; b2 commits the second half, runs the row's check, and hands it in;
#   the copy  the table is exported BEFORE any landing, while b2 still holds carry (attempts 2, branch row/carry, head);
#   restore   that file is imported into a FRESH vault with b1 and b2 attached again (fresh persons); the table is
#             exported and compared with the source on state, attempts, seat, hand-in branch/head/repo (all equal);
#             then the restored tasks.tries is read (must hold try 1 given back by b1 with its state, try 2 by b2) and
#             b2's hook start is read (must show b1's next action and newest commit). The signed ids and stamps are
#             mapped by seat, never compared; the projection's attempts count is printed apart.
# A lost try record or a lost handover is a red line, not a harmless green from the count. Every check is recorded;
# both phases run even when the first fails.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team4_prelanding_restore.sh [--keep]
# The last line: "prelanding restore: green (...)" or "prelanding restore: red, N failed check(s); first: ..."; exit 0/1/2.
set -uo pipefail
case "${1:-}" in
  "") ;;
  --keep) M1_KEEP=1 ;;
  *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
M2=$HERE
DAY=$(mktemp -d /tmp/m2-team4-pre.XXXXXX)
trap 'rm -rf "$DAY"' EXIT
LOG=$DAY/pre.log; FAILS=$DAY/fails
: > "$LOG"; : > "$FAILS"
say() { printf '%s\n' "$*" | tee -a "$LOG"; }
fail() { printf 'FAIL: %s\n' "$*" >> "$FAILS"; printf 'FAIL: %s\n' "$*" >&2; }
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
outfield() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
o = d.get("output", d)
v = o.get(sys.argv[2]) if isinstance(o, dict) else None
if v is None: sys.exit(1)
print(v if isinstance(v, str) else json.dumps(v))' "$1" "$2" 2> /dev/null; }
head_in_day() { cat "$DAY/head.$1"; }
imported_task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }
NEXT="next: write the second half in second.txt, run the row's done command, hand in on the branch"
M1PROG=""

# source_day: the two tries and the pre-landing copy
source_day() (
  set --
  eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$M2|" "$M2/team_claim_dep.sh")"
  export GIT_ALLOW_PROTOCOL=file
  build || { fail "the program was not built: $WHY"; exit 2; }
  need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b \
    || { fail "the scratch vault did not come up: $WHY"; exit 2; }
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
  done_ans() { [ "$(jget "$T/$1" answer 2> /dev/null)" = done ]; }
  b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
  for who in b1 b2; do lane_builder "$who" || { fail "attaching $who: $WHY"; exit 2; }; done
  P1=$(person_of b1); P2=$(person_of b2)
  # the row, inside the vault only
  args=$(python3 -I -c 'import json; print(json.dumps({"line":"carry","role":"Task","brief":{"objective":"the row one seat begins and the next finishes","intent":"unblocks step 7","limits":[],"read_first":[],"done_means":["true",""],"ask_when":[]},"parent":None,"waits_on":[],"due":None,"type_ref":None,"assignee":None,"open_to_take":True,"watch":False,"origin":None,"written_from":[]}))')
  o create tasks.create "$TABLE" "$args" && done_ans create || { fail "tasks.create of carry: $(first "$T/create.err" "$T/create")"; exit 2; }
  task=$(outfield "$T/create" task) || { fail "tasks.create answered no task"; exit 2; }
  printf '%s\n' "$task" > "$DAY/task"
  rev=$(python3 -I -c 'import json,sys; print(json.dumps({"task":sys.argv[1],"line":None,"objective":None,"intent":None,"limits":None,"read_first":None,"done_means":None,"ask_when":None,"priority":1,"expected":None,"waits_on":None,"open_to_take":None}))' "$task")
  o revise tasks.revise "$TABLE" "$rev" && done_ans revise || fail "tasks.revise of carry to order 1: $(first "$T/revise.err" "$T/revise")"
  # the repository, branch row/carry
  repo=$DAY/repo; mkdir -p "$repo"
  { /usr/bin/git init -q --bare "$DAY/remote.git" && /usr/bin/git init -q -b main "$repo" \
      && /usr/bin/git -C "$repo" config user.name fixture && /usr/bin/git -C "$repo" config user.email fixture@example.invalid \
      && /usr/bin/git -C "$repo" config commit.gpgsign false && printf 'the base\n' > "$repo/README" \
      && /usr/bin/git -C "$repo" add README && /usr/bin/git -C "$repo" commit -qm base \
      && /usr/bin/git -C "$repo" worktree add -q -b row/carry "$DAY/wt" main; } > "$DAY/repo.log" 2>&1 \
    || { fail "the repository: $(first "$DAY/repo.log")"; exit 2; }
  # b1: take, commit the first half, give back with its state
  b b1 take1 tasks.take "{\"task\":\"$task\"}" && done_ans take1 || { fail "b1's take: $(first "$T/take1.err" "$T/take1")"; exit 2; }
  A1=$(outfield "$T/take1" attempt) || { fail "b1's take answered no try"; exit 2; }
  printf 'the first half\n' > "$DAY/wt/first.txt"
  /usr/bin/git -C "$DAY/wt" add first.txt && /usr/bin/git -C "$DAY/wt" commit -qm "carry: the first half" || fail "b1's commit"
  H1=$(/usr/bin/git -C "$DAY/wt" rev-parse HEAD) || exit 2
  printf '%s\n' "$H1" > "$DAY/h1"
  STATE=$(printf 'done: the first half of carry, first.txt written and committed\nrunning: nothing (the first seat ends here: its context reached 300k)\nnext: write the second half in second.txt, run the row'"'"'s done command, hand in on the branch\nfiles: first.txt\nbranch: row/carry at %s' "$H1")
  ARGS=$(python3 -I -c 'import json,sys; print(json.dumps({"task":sys.argv[1],"text":sys.argv[2],"attempt":sys.argv[3]}))' "$task" "$STATE" "$A1")
  b b1 back tasks.give_back "$ARGS" && done_ans back || fail "b1's give-back: $(first "$T/back.err" "$T/back")"
  # b2: take (try 2), its next hook shows b1's state; commit, run, hand in
  b b2 take2 tasks.take "{\"task\":\"$task\"}" && done_ans take2 || { fail "b2's take: $(first "$T/take2.err" "$T/take2")"; exit 2; }
  A2=$(outfield "$T/take2" attempt) || { fail "b2's take answered no try"; exit 2; }
  as_builder b2 hook start --query "go on with the row I took" --place "$(rec b2 place)" --room "$(rec b2 room)" --table "$TABLE" > "$T/start.b2" 2> "$T/start.b2.err" \
    || fail "b2's hook start: $(first "$T/start.b2.err")"
  grep -qF -- "| $NEXT" "$T/start.b2" || fail "the live vault: b2's next hook does not show b1's next action"
  grep -qF -- "$H1" "$T/start.b2" || fail "the live vault: b2's next hook does not show b1's newest commit"
  printf 'the second half\n' > "$DAY/wt/second.txt"
  /usr/bin/git -C "$DAY/wt" add second.txt && /usr/bin/git -C "$DAY/wt" commit -qm "carry: the second half" || fail "b2's commit"
  H2=$(/usr/bin/git -C "$DAY/wt" rev-parse HEAD) || exit 2
  printf '%s\n' "$H2" > "$DAY/head.carry"
  runargs=$(python3 -I -c 'import json,sys; print(json.dumps({"work":sys.argv[1],"worktree":sys.argv[2],"command":"true","expect":"","env":[]}))' "$task" "$DAY/wt")
  b b2 run program.run "$runargs" || fail "b2's program.run: $(first "$T/run.err" "$T/run")"
  st=""
  for i in $(seq 1 300); do b b2 read program.read "\"$task\""; st=$(outfield "$T/read" state || :); [ "$st" = Ended ] && break; sleep 0.2; done
  [ "$st" = Ended ] && [ "$(outfield "$T/read" passed)" = true ] && [ "$(outfield "$T/read" commit)" = "$H2" ] \
    || fail "b2's run does not read passed at $H2: $(first "$T/read.err" "$T/read")"
  b b2 hand program.hand_in "{\"work\":\"$task\",\"repo\":\"$repo\",\"branch\":\"row/carry\",\"head\":\"$H2\"}" \
    && [ "$(outfield "$T/hand" reads)" = handed-in ] || fail "b2's hand-in: $(first "$T/hand.err" "$T/hand")"
  printf 'carry\tb2\trow/carry\t%s\t2\n' "$H2" > "$DAY/wants.tsv"
  lane_export "$DAY/pre" || fail "the pre-landing export: $WHY"
  TEAM4_ROWS=1 python3 -I "$HERE/team4_day_eight_seats_verify.py" export "$DAY/pre" "$DAY/empty.tsv" "$DAY/wants.tsv" 0 \
    || fail "the pre-landing copy is not handed_in under b2 with attempts 2 and its head (see EXPORT FAIL)"
  say "the pre-landing copy is written: $DAY/pre/table.json (b1's try given back, b2's try handed in, attempts 2)"
  exit 0
)

# restore_day: the fresh vault, the import, the compare, the restored tries and the next hook
restore_day() (
  set --
  eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$M2|" "$M2/team_claim_dep.sh")"
  export GIT_ALLOW_PROTOCOL=file
  build || { fail "the program was not built: $WHY"; exit 2; }
  need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b \
    || { fail "the fresh vault did not come up: $WHY"; exit 2; }
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
  done_ans() { [ "$(jget "$T/$1" answer 2> /dev/null)" = done ]; }
  [ -f "$DAY/pre/table.json" ] || { fail "no pre-landing copy to restore"; exit 2; }
  for who in b1 b2; do lane_builder "$who" || { fail "attaching $who to the fresh vault: $WHY"; exit 2; }; done
  lane_import b2 "$DAY/pre/table.json" || { fail "the import of the pre-landing copy: $WHY"; exit 2; }
  lane_export "$DAY/restored" || { fail "the export of the restored table: $WHY"; exit 2; }
  TEAM4_ROWS=1 python3 -I "$HERE/team4_day_eight_seats_verify.py" compare "$DAY/pre/table.json" "$DAY/restored/table.json" "$DAY/remote.git" "$DAY/wants.tsv" \
    || fail "the projection is not restored (see RESTORE FAIL)"
  t=$(imported_task_of carry)
  [ -n "$t" ] || { fail "the restored table has no task of carry"; exit 2; }
  o get tasks.get "$TABLE" "{\"task\":\"$t\"}" && done_ans get || fail "tasks.get of the restored carry"
  [ "$(outfield "$T/get" state)" = Taken ] && [ "$(outfield "$T/get" holder)" = "$(person_of b2)" ] \
    || fail "the restored carry reads $(outfield "$T/get" state) held by $(outfield "$T/get" holder), not Taken by b2"
  o tries tasks.tries "$TABLE" "{\"task\":\"$t\"}" && done_ans tries || fail "tasks.tries of the restored carry"
  python3 -I "$HERE/team4_day_eight_seats_verify.py" restored-tries "$T/tries" "$FA" "$NEXT" "$(cat "$DAY/h1")" open \
    || fail "the restored carry does not hold its two logical tries (b1 given back with its state, b2 open); the table's attempts count may still read 2"
  TEAM4_ROWS=1 python3 -I - "$DAY/restored/table.json" <<'PY'
import json, sys
rows = json.load(open(sys.argv[1]))
if isinstance(rows, dict): rows = rows.get("output", rows)
r = {x["id"]: x for x in rows}["carry"]
print("projection truth: the restored table reads attempts=%s for carry (source and copy agree), while tasks.tries of the restored task holds its own records as printed above; signed try ids and stamps are not promised and are not compared" % r.get("attempts"))
PY
  as_builder b2 hook start --query "go on with the row I took" --place "$(rec b2 place)" --room "$(rec b2 room)" --table "$TABLE" > "$T/start" 2> "$T/start.err" \
    || fail "b2's hook start in the restored vault: $(first "$T/start.err")"
  grep -qF -- "| $NEXT" "$T/start" || fail "the restored vault loses the handover: b2's next hook does not show b1's next action"
  grep -qF -- "$(cat "$DAY/h1")" "$T/start" || fail "the restored vault loses the handover: b2's next hook does not show b1's newest commit"
  say "the restored table is written: $DAY/restored/table.json"
  exit 0
)

: > "$DAY/empty.tsv"
say "prelanding restore: two real builders, one row created inside, a second try, the copy taken before any landing"
source_day
src=$?
if [ -f "$DAY/pre/table.json" ]; then
  restore_day
  res=$?
else
  fail "no pre-landing copy stands, so the restore could not be run"
  res=2
fi
count=$(wc -l < "$FAILS" | tr -d ' ')
if [ "$count" = 0 ] && [ "$src" = 0 ] && [ "$res" = 0 ]; then
  printf '%s\n' "prelanding restore: green: the pre-landing copy (b2 holds the second try, attempts 2, branch and head) restored into a fresh vault with every projected field equal; the restored record holds both logical tries (b1 given back with its state, b2 open) and b2's next hook shows b1's next action and newest commit"
  exit 0
else
  printf '%s\n' "prelanding restore: red, $count failed check(s); first: $(head -1 "$FAILS" 2> /dev/null || echo none)"
  exit 1
fi
