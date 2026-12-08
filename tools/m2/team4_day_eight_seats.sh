#!/usr/bin/env bash
# team4_day_eight_seats.sh: THE EIGHT-SEAT DAY WITH THE TABLE INSIDE THE VAULT AS THE ONLY RECORD (fourth team read).
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh): tools/m1/lib.sh, the seats'
# side of each door (tools/m2/seat.sh), eight REAL builder identities attached as the lane attaches one (tools/m2/lane.sh:
# a key, a place and a room each, a member at the table's place), no unit, no lane or trial folder, no live service, no
# key printed. NO EXTERNAL TABLE IS MADE OR READ: the nine rows are created at the table's place with tasks.create, the
# inside way; the export is the only copy outside the vault, and the fresh restore takes that copy as it is.
#   THE DAY: eight seats b1..b8, nine rows day-01..day-09.
#     claims  each seat takes its row through its own keyed door (tasks.take): b1..b8 hold day-01..day-08;
#     handover  b1 takes day-09, commits the first half on row/day-09 and gives it back with its state (done, running,
#               next, files, "branch: row/day-09 at <the newest commit>"); b2 takes it (try 2); b2's hook start must show
#               the newest commit and the next action of b1's state, whole; b2 commits the second half;
#     hand-ins  every seat runs its row's done command in its worktree through the Engine (program.run, passed at the
#               head it committed), then hands that head in on its branch (program.hand_in) with its own key;
#     landings  day-01..day-07 and day-09 land from inside (lane.sh land, the builder's own keyed door, a real bare
#               remote of this check): each landing names the passed receipt of the handed-in head, pushes the actual
#               commit, and closes its own try; after EACH landing the table is exported (lane.sh's post-landing export);
#               day-08 is left handed in, so the day keeps a seat and a hand-in to compare after the restore;
#     restore   the newest export is imported into a FRESH vault with the eight names attached again; its table is
#               exported and compared row for row with the source: state, attempts (the second try counts 2), seat
#               (claimed_by), hand-in (branch, head, repository) and the actual landed commit. Signed try ids, receipts
#               and audit stamps are NOT promised by the projection and are not compared; the tries themselves are
#               read in the source vault AND in the fresh one: the source says try 1 given back by b1, try 2 done by b2;
#               the restored record must hold the same two logical tries or the day says a try record was lost (the
#               counts alone are printed apart as projection truth). A second restore takes a file from before the
#               first landing, while b2 still holds day-09, and checks that b2's next hook gets b1's state.
#   Every check appends to one failure file; a discrepancy does not stop the day: all landings and the restore still run,
#   and the last line names the count and the first failure. A setup failure (no vault, no export) is said as such.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team4_day_eight_seats.sh [--keep]
# The last line: "day eight seats: green (...)" or "day eight seats: red, N failed check(s); first: ..."; exit 0, 1, 2.
set -uo pipefail
case "${1:-}" in
  "") ;;
  --keep) M1_KEEP=1 ;;
  *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
M2=$HERE
ROOT=$(cd "$HERE/../.." && pwd)
DAY=$(mktemp -d /tmp/m2-team4-day.XXXXXX)
trap 'rm -rf "$DAY"' EXIT
LOG=$DAY/day.log
FAILS=$DAY/fails
: > "$LOG"; : > "$FAILS"
say() { printf '%s\n' "$*" | tee -a "$LOG"; }
fail() { printf 'FAIL: %s\n' "$*" >> "$FAILS"; printf 'FAIL: %s\n' "$*" >&2; }
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
day_task() { awk -F'\t' -v r="$1" '$1==r { print $2; exit }' "$DAY/tasks.tsv"; }
imported_task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }
head_of() { /usr/bin/git -C "$DAY/wt/$1" rev-parse HEAD; }
head_in_day() { cat "$DAY/head.$1"; }
attempt_of() { cat "$DAY/attempt.$1"; }
# outfield <file> <field>: the field INSIDE the call's output, never the door-call receipt beside it
outfield() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
o = d.get("output", d)
v = o.get(sys.argv[2]) if isinstance(o, dict) else None
if v is None: sys.exit(1)
print(v if isinstance(v, str) else json.dumps(v))' "$1" "$2" 2> /dev/null; }

# make_repo: the check's own repository, its bare remote, one branch and worktree a row; day-09's branch is empty at the
# base (b1 makes its first commit). All branches start at main, and each row writes its own file, so the landings into
# one main do not conflict.
make_repo() {
  mkdir -p "$DAY/wt" || return 1
  (
    /usr/bin/git init -q --bare "$DAY/remote.git" || exit 1
    /usr/bin/git init -q -b main "$DAY/repo" || exit 1
    /usr/bin/git -C "$DAY/repo" config user.name fixture || exit 1
    /usr/bin/git -C "$DAY/repo" config user.email fixture@example.invalid || exit 1
    /usr/bin/git -C "$DAY/repo" config commit.gpgsign false || exit 1
    printf 'the base\n' > "$DAY/repo/README" || exit 1
    /usr/bin/git -C "$DAY/repo" add README || exit 1
    /usr/bin/git -C "$DAY/repo" commit -qm base || exit 1
    /usr/bin/git -C "$DAY/repo" push -q "$DAY/remote.git" main || exit 1
    for rid in day-01 day-02 day-03 day-04 day-05 day-06 day-07 day-08; do
      /usr/bin/git -C "$DAY/repo" worktree add -q -b "row/$rid" "$DAY/wt/$rid" main || exit 1
      printf 'the work of %s\n' "$rid" > "$DAY/wt/$rid/$rid.txt" || exit 1
      /usr/bin/git -C "$DAY/wt/$rid" add . || exit 1
      /usr/bin/git -C "$DAY/wt/$rid" commit -qm "the work of $rid" || exit 1
    done
    /usr/bin/git -C "$DAY/repo" worktree add -q -b row/day-09 "$DAY/wt/day-09" main || exit 1
  ) > "$DAY/repo.log" 2>&1 || { fail "the scratch repository and its branches: $(first "$DAY/repo.log")"; return 1; }
}

# create_row <row id> <order> <piece>: one open row at the table's place, made INSIDE the vault (no sqlite table)
create_row() {
  local rid=$1 order=$2 piece=$3 args task rev
  args=$(python3 -I -c 'import json, sys; print(json.dumps({"line": sys.argv[1], "role": "Task", "brief": {"objective": sys.argv[3], "intent": "unblocks step 7", "limits": [], "read_first": [], "done_means": ["true", ""], "ask_when": []}, "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True, "watch": False, "origin": None, "written_from": []}))' "$rid" "$order" "$piece")
  o "create.$rid" tasks.create "$TABLE" "$args" || { fail "tasks.create of $rid: $(first "$T/create.$rid.err" "$T/create.$rid")"; return 1; }
  done_ans "create.$rid" || { fail "tasks.create of $rid answered no done: $(first "$T/create.$rid")"; return 1; }
  [ "$(outfield "$T/create.$rid" state)" = Open ] || { fail "the created row $rid does not read Open: $(first "$T/create.$rid")"; return 1; }
  task=$(outfield "$T/create.$rid" task) || { fail "tasks.create of $rid answered no task: $(first "$T/create.$rid")"; return 1; }
  printf '%s\t%s\n' "$rid" "$task" >> "$DAY/tasks.tsv"
  rev=$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "line": None, "objective": None, "intent": None, "limits": None, "read_first": None, "done_means": None, "ask_when": None, "priority": int(sys.argv[2]), "expected": None, "waits_on": None, "open_to_take": None}))' "$task" "$order")
  o "revise.$rid" tasks.revise "$TABLE" "$rev" && done_ans "revise.$rid" || fail "tasks.revise of $rid to order $order: $(first "$T/revise.$rid.err" "$T/revise.$rid")"
}

# take_row <seat> <row id>: the seat's own keyed claim; the row must read Taken with that seat as holder
take_row() {
  local who=$1 rid=$2 task attempt
  task=$(day_task "$rid"); [ -n "$task" ] || { fail "no task of $rid in the table's record"; return 1; }
  b "$who" "take.$rid" tasks.take "{\"task\":\"$task\"}" || { fail "$who's tasks.take of $rid: $(first "$T/take.$rid.err" "$T/take.$rid")"; return 1; }
  done_ans "take.$rid" || { fail "$who's tasks.take of $rid answered no done: $(first "$T/take.$rid")"; return 1; }
  attempt=$(outfield "$T/take.$rid" attempt) || { fail "$who's take of $rid answered no try: $(first "$T/take.$rid")"; return 1; }
  printf '%s\n' "$attempt" > "$DAY/attempt.$rid"
  b "$who" "get.$rid" tasks.get "{\"task\":\"$task\"}" || { fail "tasks.get of $rid after the take: $(first "$T/get.$rid.err")"; return 1; }
  [ "$(outfield "$T/get.$rid" state)" = Taken ] && [ "$(outfield "$T/get.$rid" holder)" = "$(person_of "$who")" ] \
    || { fail "$rid after $who's take reads $(outfield "$T/get.$rid" state) held by $(outfield "$T/get.$rid" holder), not Taken by $who"; return 1; }
}

# run_row <seat> <row id>: the done command of the row, in the seat's worktree, through the Engine; the done command is
# the literal true, so the receipt's passed head is the point: it must be the head the seat committed
run_row() {
  local who=$1 rid=$2 task wt head args i st receipt
  task=$(day_task "$rid"); wt=$DAY/wt/$rid
  head=$(head_of "$rid") || { fail "no head of $rid in $wt"; return 1; }
  printf '%s\n' "$head" > "$DAY/head.$rid"
  args=$(python3 -I -c 'import json, sys; print(json.dumps({"work": sys.argv[1], "worktree": sys.argv[2], "command": "true", "expect": "", "env": []}))' "$task" "$wt")
  b "$who" "run.$rid" program.run "$args" || { fail "$who's program.run of $rid: $(first "$T/run.$rid.err" "$T/run.$rid")"; return 1; }
  st=""
  for i in $(seq 1 600); do
    b "$who" "read.$rid" program.read "\"$task\""
    st=$(outfield "$T/read.$rid" state || :)
    [ "$st" = Ended ] && break
    sleep 0.2
  done
  [ "$st" = Ended ] || { fail "$who's run of $rid did not end in 120 s: $(first "$T/read.$rid.err" "$T/read.$rid")"; return 1; }
  [ "$(outfield "$T/read.$rid" passed)" = true ] || { fail "$who's run of $rid does not read passed at $head: $(first "$T/read.$rid")"; return 1; }
  [ "$(outfield "$T/read.$rid" commit)" = "$head" ] || { fail "$who's run of $rid names $(outfield "$T/read.$rid" commit), not its head $head"; return 1; }
  receipt=$(outfield "$T/read.$rid" receipt) || { fail "$who's run of $rid answered no receipt"; return 1; }
  [ -n "$receipt" ] || { fail "$who's run of $rid has an empty receipt"; return 1; }
  printf '%s\n' "$receipt" > "$DAY/receipt.$rid"
}

# hand_row <seat> <row id>: the keyed hand-in of the head the seat ran and committed
hand_row() {
  local who=$1 rid=$2 task args
  task=$(day_task "$rid"); [ -n "$task" ] || { fail "no task of $rid for the hand-in"; return 1; }
  args=$(python3 -I -c 'import json, sys; print(json.dumps({"work": sys.argv[1], "repo": sys.argv[2], "branch": sys.argv[3], "head": sys.argv[4]}))' "$task" "$DAY/repo" "row/$rid" "$(head_in_day "$rid")")
  b "$who" "hand.$rid" program.hand_in "$args" || { fail "$who's program.hand_in of $rid: $(first "$T/hand.$rid.err" "$T/hand.$rid")"; return 1; }
  [ "$(outfield "$T/hand.$rid" reads)" = handed-in ] || { fail "$who's hand-in of $rid reads $(outfield "$T/hand.$rid" reads), not handed-in: $(first "$T/hand.$rid")"; return 1; }
}

# land_row <seat> <row id>: the inside landing at the seat's own keyed door through lane.sh (program.land,
# program.landing until it is no longer landing, the row's finish by its holder, and the table's export after it). Then:
# the landing names a 40-hex commit and the try of the take, the remote's main is that commit, the row's file is in that
# commit, and the export after the landing holds every landing made so far.
land_row() {
  local who=$1 rid=$2 task out rc reads commit branch attempt
  task=$(day_task "$rid"); attempt=$(attempt_of "$rid"); out=$T/land.$rid.out
  env -i PATH=/usr/bin:/bin HOME="$DAY" M1_CONFIG=/dev/null \
      P="$PA" ONEIRON_AS="$FA/lead-$who" ONEIRON_DOOR="$SEAT_A" TABLE="$TABLE" \
      M2_TABLE_EXPORT="$DAY/export" GIT_ALLOW_PROTOCOL=file \
      bash "$M2/lane.sh" land "$who" "$task" main "$DAY/remote.git" '' > "$out" 2>&1
  rc=$?
  [ "$rc" = 0 ] || fail "lane.sh land of $rid as $who (exit $rc): $(first "$out")"
  o "landing.$rid" program.landing "$TABLE" "\"$task\"" || { fail "program.landing of $rid: $(first "$T/landing.$rid.err" "$T/landing.$rid")"; return 1; }
  reads=$(outfield "$T/landing.$rid" reads || :)
  [ "$reads" = landed ] || { fail "program.landing of $rid reads ${reads:-nothing}, not landed: $(first "$T/landing.$rid")"; return 1; }
  commit=$(outfield "$T/landing.$rid" commit) || { fail "the landing of $rid names no commit"; return 1; }
  branch=$(outfield "$T/landing.$rid" branch) || { fail "the landing of $rid names no branch"; return 1; }
  [ "$branch" = "row/$rid" ] || fail "the landing of $rid names branch $branch, not row/$rid"
  [[ "$commit" =~ ^[0-9a-f]{40}$ ]] || { fail "the landing of $rid names commit [$commit], not a 40-hex commit"; return 1; }
  [ "$(outfield "$T/landing.$rid" attempt)" = "$attempt" ] || fail "the landing of $rid names try $(outfield "$T/landing.$rid" attempt), not the try of its hand-in $attempt"
  [ "$(outfield "$T/landing.$rid" receipt)" = "$(cat "$DAY/receipt.$rid")" ] || fail "the landing of $rid does not name the receipt of its passed run"
  [ "$(/usr/bin/git --git-dir="$DAY/remote.git" rev-parse main)" = "$commit" ] \
    || { fail "the remote's main is $(/usr/bin/git --git-dir="$DAY/remote.git" rev-parse main 2>/dev/null), not the landing's $commit"; return 1; }
  if [ "$rid" = day-09 ]; then
    /usr/bin/git --git-dir="$DAY/remote.git" cat-file -e "$commit:first.txt" 2> /dev/null || fail "the landing commit $commit of day-09 does not carry first.txt"
    /usr/bin/git --git-dir="$DAY/remote.git" cat-file -e "$commit:second.txt" 2> /dev/null || fail "the landing commit $commit of day-09 does not carry second.txt"
  else
    /usr/bin/git --git-dir="$DAY/remote.git" cat-file -e "$commit:$rid.txt" 2> /dev/null \
      || fail "the landing commit $commit of $rid does not carry $rid.txt"
  fi
  printf '%s\t%s\t%s\t%s\n' "$rid" "$commit" "$branch" "$([ "$rid" = day-09 ] && echo 2 || echo 1)" >> "$DAY/expected.tsv"
  LANDED=$((LANDED + 1))
  python3 -I "$HERE/team4_day_eight_seats_verify.py" export "$DAY/export" "$DAY/expected.tsv" "$DAY/wants.tsv" "$LANDED" \
    || fail "the export after the landing of $rid is not the table of the day (see the EXPORT FAIL lines)"
}

# ---------------------------------------------------------------------------------------------------------------
# THE SOURCE DAY. One scratch vault, the table inside it; the only copy outside is the export after each landing.
# ---------------------------------------------------------------------------------------------------------------
source_day() (
  set --
  eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$M2|" "$M2/team_claim_dep.sh")"
  export GIT_ALLOW_PROTOCOL=file
  build || { fail "the program was not built: $WHY"; exit 2; }
  need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b \
    || { fail "the scratch vault of the day did not come up: $WHY"; exit 2; }
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
  done_ans() { [ "$(jget "$T/$1" answer 2> /dev/null)" = done ]; }
  b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
  P1=""; P2=""
  for n in 1 2 3 4 5 6 7 8; do
    lane_builder "b$n" || { fail "attaching the builder b$n: $WHY"; exit 2; }
    say "seat b$n attached: person $(person_of "b$n" | cut -c1-12), a place $(rec "b$n" place | cut -c1-12) and its room $(rec "b$n" room | cut -c1-12) of its own, a member at the table's place ${TABLE:0:12}"
  done
  P1=$(person_of b1); P2=$(person_of b2)
  [ -n "$P1" ] && [ -n "$P2" ] && [ "$P1" != "$P2" ] || { fail "the first two seats have no persons of their own: ${P1:-none}, ${P2:-none}"; exit 2; }
  : > "$DAY/tasks.tsv"; : > "$DAY/expected.tsv"; LANDED=0
  make_repo || exit 2
  say "the table is inside the vault only: nine rows are created at its place with tasks.create (no sqlite table is made or read)"
  for n in 1 2 3 4 5 6 7 8 9; do
    rid=$(printf 'day-%02d' "$n")
    create_row "$rid" "$n" "the piece of $rid, the eight-seat day" || { fail "the day cannot start: $rid was not created"; exit 2; }
  done
  say "nine rows created inside: $(cut -f1 "$DAY/tasks.tsv" | tr '\n' ' ')"

  # THE SECOND TRY: b1 begins day-09, commits the first half, gives the row back with its state; b2 takes it as try 2
  if take_row b1 day-09; then
    A1=$(attempt_of day-09)
    printf 'the first half of day-09, written by the first seat\n' > "$DAY/wt/day-09/first.txt"
    /usr/bin/git -C "$DAY/wt/day-09" add first.txt && /usr/bin/git -C "$DAY/wt/day-09" commit -qm "day-09: the first half, by b1" \
      || fail "b1's first commit on row/day-09"
    H1=$(head_of day-09)
    printf '%s\n' "$H1" > "$DAY/h1"
    STATE=$(printf 'done: the first half of day-09, first.txt written and committed\nrunning: nothing (the first seat ends here: its context reached 300k)\nnext: write the second half in second.txt, run the row'"'"'s done command, hand in on the branch\nfiles: first.txt\nbranch: row/day-09 at %s' "$H1")
    ARGS=$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "text": sys.argv[2], "attempt": sys.argv[3]}))' "$(day_task day-09)" "$STATE" "$A1")
    b b1 back.day-09 tasks.give_back "$ARGS" && done_ans back.day-09 \
      || fail "b1's give-back of day-09 with its state: $(first "$T/back.day-09.err" "$T/back.day-09")"
    if take_row b2 day-09; then
      as_builder b2 hook start --query "go on with the row I took" --place "$(rec b2 place)" --room "$(rec b2 room)" --table "$TABLE" > "$T/start.b2" 2> "$T/start.b2.err" \
        || fail "b2's hook start after taking day-09: $(first "$T/start.b2.err")"
      grep -qF -- "| next: write the second half in second.txt, run the row's done command, hand in on the branch" "$T/start.b2" \
        || fail "b2's hook start does not show the next action of the state b1 left"
      grep -qF -- "$H1" "$T/start.b2" || fail "b2's hook start does not show the newest commit $H1 of the state b1 left"
      say "the second try: b1's state reached b2's next hook (the next action and the newest commit ${H1:0:12})"
      printf 'the second half of day-09, written by the second seat\n' > "$DAY/wt/day-09/second.txt"
      /usr/bin/git -C "$DAY/wt/day-09" add second.txt && /usr/bin/git -C "$DAY/wt/day-09" commit -qm "day-09: the second half, by b2" \
        || fail "b2's second commit on row/day-09"
      run_row b2 day-09 && hand_row b2 day-09 || fail "day-09 was not run and handed in by its second seat"
    else
      fail "b2 could not take day-09 after b1 gave it back"
    fi
  else
    fail "b1 could not take day-09 for the second-try case"
  fi

  # EVERY SEAT'S OWN ROW: a keyed claim, a commit, the run at that head, the keyed hand-in
  for n in 1 2 3 4 5 6 7 8; do
    rid=$(printf 'day-%02d' "$n"); who="b$n"
    if take_row "$who" "$rid"; then
      run_row "$who" "$rid" && hand_row "$who" "$rid" || fail "$rid was not run and handed in by $who"
    else
      fail "$who could not claim $rid"
    fi
  done
  say "claims and hand-ins: $(for n in 1 2 3 4 5 6 7 8; do rid=$(printf 'day-%02d' "$n"); printf '%s=%s ' "$rid" "$(outfield "$T/hand.$rid" reads || echo no)"; done)day-09=$(outfield "$T/hand.day-09" reads || echo no)"
  # the seat and the hand-in each row must keep: day-01..day-08 under b1..b8, the second try of day-09 under b2
  : > "$DAY/wants.tsv"
  for n in 1 2 3 4 5 6 7 8; do
    rid=$(printf 'day-%02d' "$n")
    printf '%s\tb%s\trow/%s\t%s\t1\n' "$rid" "$n" "$rid" "$(head_in_day "$rid" 2> /dev/null || :)" >> "$DAY/wants.tsv"
  done
  printf 'day-09\tb2\trow/day-09\t%s\t2\n' "$(head_in_day day-09 2> /dev/null || :)" >> "$DAY/wants.tsv"
  # A FILE FROM BEFORE ANY LANDING, while b2 still holds the second-try row: the restore of this copy is the
  # operational case (the next seat's hook must get b1's state), separate from the newest file's restore.
  lane_export "$DAY/pre" || fail "the export of the table before the first landing: $WHY"
  [ -f "$DAY/pre/table.json" ] && python3 -I "$HERE/team4_day_eight_seats_verify.py" export "$DAY/pre" "$DAY/expected.tsv" "$DAY/wants.tsv" 0 \
    || fail "the pre-landing export is not the nine handed-in rows under their seats (see the EXPORT FAIL lines)"
  say "pre-landing copy: $DAY/pre/table.json (all nine rows handed in; day-09 is b2's second try)"

  # THE LANDINGS: seven rows and the second-try row; day-08 stays handed in for the restore's seat/hand-in compare
  for rid in day-01 day-02 day-03 day-04 day-05 day-06 day-07 day-09; do
    case "$rid" in
      day-09) who=b2 ;;
      day-0*) who="b$((10#${rid#day-0}))" ;;
    esac
    if [ ! -f "$DAY/head.$rid" ] || [ ! -f "$DAY/attempt.$rid" ]; then
      fail "$rid has no run/claim of the day, so it could not land"
      continue
    fi
    if land_row "$who" "$rid"; then
      say "landed $rid by $who: $(outfield "$T/landing.$rid" commit | cut -c1-12) on $(outfield "$T/landing.$rid" branch); the table exported after it"
    fi
  done

  # THE TRIES OF THE SECOND-TRY ROW, in the source vault (the real signed records; only their count is promised to the copy)
  if [ -n "$(day_task day-09)" ]; then
    o tries09 tasks.tries "$TABLE" "{\"task\":\"$(day_task day-09)\"}" && done_ans tries09 \
      && python3 -I "$HERE/team4_day_eight_seats_verify.py" tries "$T/tries09" "$P1" "$P2" \
           "next: write the second half in second.txt, run the row's done command, hand in on the branch" "${H1:-}" \
      || fail "the tries of day-09 are not try 1 given back by b1 with its state and try 2 done by b2"
  fi
  o final09 tasks.get "$TABLE" "{\"task\":\"$(day_task day-09)\"}" && done_ans final09 || fail "tasks.get of the landed day-09"
  [ "$(outfield "$T/final09" state)" = Done ] || fail "day-09 after its landing reads $(outfield "$T/final09" state), not Done"
  python3 -I "$HERE/team4_day_eight_seats_verify.py" export "$DAY/export" "$DAY/expected.tsv" "$DAY/wants.tsv" "$LANDED" \
    || fail "the last export of the source day is not the table of the day"
  printf '%s\n' "$LANDED" > "$DAY/landed"
  say "the source day is written: $LANDED landings of 9 rows; day-08 is still handed in by b8; the newest export is $DAY/export/table.json"
  exit 0
)

# ---------------------------------------------------------------------------------------------------------------
# THE RESTORE. A fresh vault, the same eight names attached again (fresh persons), the newest export imported as it is,
# the table exported again and compared row for row with the source copy.
# ---------------------------------------------------------------------------------------------------------------
restore_day() (
  set --
  eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$M2|" "$M2/team_claim_dep.sh")"
  export GIT_ALLOW_PROTOCOL=file
  build || { fail "the program was not built: $WHY"; exit 2; }
  need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b \
    || { fail "the fresh vault of the restore did not come up: $WHY"; exit 2; }
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
  done_ans() { [ "$(jget "$T/$1" answer 2> /dev/null)" = done ]; }
  [ -f "$DAY/export/table.json" ] || { fail "the restore cannot start: the source day wrote no export"; exit 2; }
  for n in 1 2 3 4 5 6 7 8; do
    lane_builder "b$n" || { fail "attaching the builder b$n to the fresh vault: $WHY"; exit 2; }
  done
  say "the fresh vault stands with the eight names attached again (fresh persons); importing the newest export of the day"
  lane_import b1 "$DAY/export/table.json" || { fail "the import of the newest export into the fresh vault: $WHY"; exit 2; }
  [ "$(grep -c '^row day-' "$FA/imported")" = 9 ] || { fail "the import recorded $(grep -c '^row day-' "$FA/imported" | tr -d ' ') of the 9 rows"; exit 2; }
  lane_export "$DAY/restored" || { fail "the export of the restored table: $WHY"; exit 2; }
  python3 -I "$HERE/team4_day_eight_seats_verify.py" compare "$DAY/export/table.json" "$DAY/restored/table.json" "$DAY/remote.git" "$DAY/wants.tsv" \
    || fail "the restore does not keep every meaningful field of the day (see the RESTORE FAIL lines)"
  # day-08 is the row left handed in: its seat and its hand-in must stand in the fresh vault too
  t8=$(imported_task_of day-08)
  if [ -n "$t8" ]; then
    o get08 tasks.get "$TABLE" "{\"task\":\"$t8\"}" && done_ans get08 || fail "tasks.get of the restored day-08"
    [ "$(outfield "$T/get08" state)" = Taken ] && [ "$(outfield "$T/get08" holder)" = "$(person_of b8)" ] \
      || fail "the restored day-08 reads $(outfield "$T/get08" state) held by $(outfield "$T/get08" holder), not Taken by b8"
    o left08 tasks.tries "$TABLE" "{\"task\":\"$t8\"}" && done_ans left08 || fail "tasks.tries of the restored day-08"
    python3 -I - "$T/left08" "$(person_of b8)" <<'PY' || fail "the restored day-08 does not hold one try of its seat"
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d); tries = d.get("tries") or []
sys.exit(0 if len(tries) == 1 and tries[0].get("by") == sys.argv[2] and tries[0].get("ended") is None else 1)
PY
    o land08 program.landing "$TABLE" "\"$t8\"" && done_ans land08 || fail "program.landing of the restored day-08"
    [ "$(outfield "$T/land08" reads)" = handed-in ] && [ "$(outfield "$T/land08" branch)" = row/day-08 ] \
      && [ "$(outfield "$T/land08" head)" = "$(head_in_day day-08)" ] \
      || fail "the restored day-08 reads $(outfield "$T/land08" reads) on branch $(outfield "$T/land08" branch) at head $(outfield "$T/land08" head), not its hand-in"
  else
    fail "the restored table has no task of day-08"
  fi
  # THE TRIES OF THE RESTORED day-09: the export counts 2 attempts, but does the restored record itself hold the two
  # logical tries (b1 given back with its state, b2 done), or only a count? Read it and say the projection truth apart.
  t9=$(imported_task_of day-09)
  if [ -n "$t9" ]; then
    o gett9 tasks.get "$TABLE" "{\"task\":\"$t9\"}" && done_ans gett9 || fail "tasks.get of the restored day-09"
    o tries9r tasks.tries "$TABLE" "{\"task\":\"$t9\"}" && done_ans tries9r || fail "tasks.tries of the restored day-09"
    python3 -I "$HERE/team4_day_eight_seats_verify.py" restored-tries "$T/tries9r" "$FA" \
      "next: write the second half in second.txt, run the row's done command, hand in on the branch" "$(cat "$DAY/h1" 2> /dev/null || :)" Done \
      || fail "the restored day-09 does not hold its two logical tries (b1 given back with its state, b2 done): the table's attempts count may still read 2"
    python3 -I - "$DAY/restored/table.json" <<'PY'
import json, sys
rows = json.load(open(sys.argv[1]))
if isinstance(rows, dict): rows = rows.get("output", rows)
r = {x["id"]: x for x in rows}["day-09"]
print("projection truth: the restored table reads attempts=%s for day-09 (the source and the copy agree), while tasks.tries of the restored task holds its own records as printed above; signed try ids and stamps are not promised by the projection and are not compared" % r.get("attempts"))
PY
  else
    fail "the restored table has no task of day-09"
  fi
  say "the restore is written: $DAY/restored/table.json"
  exit 0
)

# ---------------------------------------------------------------------------------------------------------------
# THE OPERATIONAL RESTORE OF A PRE-LANDING COPY: b2 still holds day-09 (the second try), and the next seat's hook must
# get b1's next action and newest commit. Only b1 and b2 are attached; the other rows are held for their absent
# claimers, which the projection keeps (their hand-ins stay named).
# ---------------------------------------------------------------------------------------------------------------
restore_pre() (
  set --
  eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$M2|" "$M2/team_claim_dep.sh")"
  export GIT_ALLOW_PROTOCOL=file
  build || { fail "the program was not built: $WHY"; exit 2; }
  need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b \
    || { fail "the fresh vault of the pre-landing restore did not come up: $WHY"; exit 2; }
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
  done_ans() { [ "$(jget "$T/$1" answer 2> /dev/null)" = done ]; }
  [ -f "$DAY/pre/table.json" ] || { fail "the pre-landing restore cannot start: the source day wrote no pre-landing copy"; exit 2; }
  for n in 1 2; do
    lane_builder "b$n" || { fail "attaching b$n to the fresh vault: $WHY"; exit 2; }
  done
  lane_import b2 "$DAY/pre/table.json" || { fail "the import of the pre-landing copy: $WHY"; exit 2; }
  lane_export "$DAY/pre-restored" || { fail "the export of the pre-landing restore: $WHY"; exit 2; }
  python3 -I "$HERE/team4_day_eight_seats_verify.py" compare "$DAY/pre/table.json" "$DAY/pre-restored/table.json" "$DAY/remote.git" "$DAY/wants.tsv" \
    || fail "the pre-landing copy is not restored as a table (see the RESTORE FAIL lines)"
  t9=$(imported_task_of day-09)
  if [ -n "$t9" ]; then
    o get9p tasks.get "$TABLE" "{\"task\":\"$t9\"}" && done_ans get9p || fail "tasks.get of the pre-landing restored day-09"
    [ "$(outfield "$T/get9p" state)" = Taken ] && [ "$(outfield "$T/get9p" holder)" = "$(person_of b2)" ] \
      || fail "in the pre-landing restore day-09 reads $(outfield "$T/get9p" state) held by $(outfield "$T/get9p" holder), not Taken by b2"
    o tries9p tasks.tries "$TABLE" "{\"task\":\"$t9\"}" && done_ans tries9p || fail "tasks.tries of the pre-landing restored day-09"
    python3 -I "$HERE/team4_day_eight_seats_verify.py" restored-tries "$T/tries9p" "$FA" \
      "next: write the second half in second.txt, run the row's done command, hand in on the branch" "$(cat "$DAY/h1" 2> /dev/null || :)" open \
      || fail "the pre-landing restore does not hold the two logical tries of day-09 (b1 given back with its state, b2 open)"
    as_builder b2 hook start --query "go on with the row I took" --place "$(rec b2 place)" --room "$(rec b2 room)" --table "$TABLE" > "$T/start.p2" 2> "$T/start.p2.err" \
      || fail "b2's hook start in the pre-landing restore: $(first "$T/start.p2.err")"
    grep -qF -- "| next: write the second half in second.txt, run the row's done command, hand in on the branch" "$T/start.p2" \
      || fail "the pre-landing restore loses the handover: b2's next hook does not show b1's next action"
    grep -qF -- "$(cat "$DAY/h1" 2> /dev/null || :)" "$T/start.p2" \
      || fail "the pre-landing restore loses the handover: b2's next hook does not show b1's newest commit $(cat "$DAY/h1" 2> /dev/null || :)"
    say "the pre-landing restore is written: $DAY/pre-restored/table.json (b2 holds day-09; its next hook's handover check is above)"
  else
    fail "the pre-landing restored table has no task of day-09"
  fi
  exit 0
)

say "team4 day: eight real builder seats, the table inside one vault only, nine rows, a second try, inside landings, an export after each, a fresh restore"
source_day
src=$?
if [ -f "$DAY/export/table.json" ]; then
  restore_day
  res=$?
else
  fail "no export stands after the source day, so the restore could not be run"
  res=2
fi
if [ -f "$DAY/pre/table.json" ]; then
  restore_pre
  pre=$?
else
  fail "no pre-landing copy stands, so its operational restore could not be run"
  pre=2
fi
count=$(wc -l < "$FAILS" | tr -d ' ')
if [ "$count" = 0 ] && [ "$src" = 0 ] && [ "$res" = 0 ] && [ "$pre" = 0 ]; then
  printf '%s\n' "day eight seats: green: eight real builder identities with keyed claims and hand-ins in one vault whose table is inside it only; a second try handed over by the first seat to the second (the next hook showed its newest commit and next action); nine rows, eight inside landings with their actual commits and an export after each; the newest export restored into a fresh vault with every meaningful try field equal (state, attempts, seat, hand-in branch/head/repository, landed commit)"
  exit 0
else
  printf '%s\n' "day eight seats: red, $count failed check(s); first: $(head -1 "$FAILS" 2> /dev/null || echo none)"
  exit 1
fi
