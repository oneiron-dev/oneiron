#!/usr/bin/env bash
# landing_parity.sh: THE INSIDE LANDING RECORDS WHAT THE OUTSIDE ONE DOES (row m3-landing-after-and-grade, M3 piece 6).
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), one builder attached as the
# lane attaches one (tools/m2/lane.sh), a small git repository and a bare remote of its own beside it (never a public
# remote), no unit, no lane or trial folder, no key printed. Five branches off main, each run passed through the Engine
# at its head, handed in and landed (program.land) by the builder, one line a case:
#   unset    nothing set: it lands and its record says "after: not set" and "grade: not set";
#   record   the Owner sets a scan (program.land.scan), an after (program.land.after) and a grade (program.land.grade),
#            the builder's run is the check: the branch lands and ONE landed record holds the four lines (the check
#            passed on the merged tree, the scan's line, the after's and the grade's, each of them given the published
#            commit), and the builder cannot set the grade;
#   check    a branch whose done command passed at its head and fails on the merged tree: handed back, nothing published;
#   scan     a branch with a made-up token (put together at run time from parts): refused land.scan_hit, nothing
#            published;
#   grade    a branch the grade reads red: published and landed all the same, the record holds the grade's line and
#            names land.grade_red.
# No real secret, kit or key is used. With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/landing_parity.sh [--keep]
# The last line: "landing parity: green (...)" or "landing parity: red, <first unexpected answer>"; exit 0, 1, 2 (an
# argument other than --keep: this usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "landing parity: red, $1"; exit 1; }
export GIT_ALLOW_PROTOCOL=file
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "the builder was not attached: $WHY"
b=b1

# the repository, its remote, and the five branches off main (the token put together here, from parts)
repo=$T/repo; remote=$T/remote.git
token="fake""_demo_""$(printf 'Q%.0s' $(seq 1 12))$(printf '7%.0s' $(seq 1 12))"
(
  git init -q --bare "$remote" && git init -q -b main "$repo" && cd "$repo" && git config user.name fixture && git config user.email fixture@example.invalid \
    && git config commit.gpgsign false && printf 'the base\n' > README && git add README && git commit -qm base && git push -q "$remote" main \
    && for x in unset record check scan grade; do
      git checkout -qb "row/$x" main && printf 'the line %s brings\n' "$x" > "$x.txt" \
        && { [ "$x" != scan ] || printf 'a second line: %s\n' "$token" >> "$x.txt"; } && git add "$x.txt" && git commit -qm "$x" || exit 1
    done && git checkout -q main
) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"

sc() { as_builder "$b" call "$1" --place "$TABLE" "$2" > "$T/res" 2> "$T/res.err" && [ "$(jget "$T/res" answer)" = done ]; }
# ran_and_handed <x> <done command>: the branch's head run through the Engine in a worktree of its own (passed), then
# handed in
ran_and_handed() {
  local x=$1 wt=$T/wt-$1 head i args
  git -C "$repo" worktree add -q --detach "$wt" "row/$x" > /dev/null 2>&1 || { WHY="no worktree of row/$x"; return 1; }
  head=$(git -C "$wt" rev-parse HEAD)
  args=$(python3 -I -c 'import json, sys; print(json.dumps({"work": "parity-" + sys.argv[1], "worktree": sys.argv[2], "command": sys.argv[3], "expect": "ready", "env": []}))' "$x" "$wt" "$2")
  sc program.run "$args" || { WHY="program.run of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
  for i in $(seq 1 150); do sc program.read "\"parity-$x\"" && [ "$(jget "$T/res" state)" = Ended ] && break; sleep .2; done
  [ "$(jget "$T/res" passed)" = true ] && [ "$(jget "$T/res" commit)" = "$head" ] || { WHY="the run of row/$x did not pass at its head: $(first "$T/res")"; return 1; }
  sc program.hand_in "{\"work\":\"parity-$x\",\"repo\":\"$repo\",\"branch\":\"row/$x\",\"head\":\"$head\"}" || { WHY="program.hand_in of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
}
# land <x>: program.land as the builder, then program.landing until it is no longer landing (90 s); the answer in $T/x.landing
land() {
  local x=$1 i reads=""
  sc program.land "{\"work\":\"parity-$x\",\"target\":\"main\",\"remote\":\"$remote\",\"private\":\"\"}" || { WHY="program.land of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
  for i in $(seq 1 90); do
    sc program.landing "\"parity-$x\"" && cp "$T/res" "$T/$x.landing"; reads=$(jget "$T/res" reads)
    [ -n "$reads" ] && [ "$reads" != landing ] && return 0; sleep 1
  done
  WHY="program.landing of row/$x still read ${reads:-nothing} after 90 s: $(first "$T/res")"; return 1
}
at_remote() { git --git-dir="$remote" rev-parse main 2> /dev/null; }
field() { jget "$T/$1.landing" "$2"; }
# owner_sets <key> <command>: the Owner's own act sets the landing's Setting
owner_sets() {
  local args
  args=$(python3 -I -c 'import json, sys; print(json.dumps({"key": sys.argv[1], "place": "Vault", "value": {"Text": sys.argv[2]}}))' "$1" "$2")
  ask "setting.set of $1 by the Owner" "$T/set" oa call setting.set "$args" || return 1
  [ "$(jget "$T/set" answer)" = done ] || { WHY="setting.set of $1, the Owner's own act, did not answer done: $(first "$T/set")"; return 1; }
}

# every branch's run passes at its head; check's done command fails once record's file is on main
ran_and_handed unset 'test -f unset.txt && echo ready' || red "$WHY"
ran_and_handed record 'test -f record.txt && echo ready' || red "$WHY"
ran_and_handed check 'test -f check.txt && test ! -f record.txt && echo ready' || red "$WHY"
ran_and_handed scan 'test -f scan.txt && echo ready' || red "$WHY"
ran_and_handed grade 'test -f grade.txt && echo ready' || red "$WHY"

# unset: nothing set; the record says so for the after and the grade
land unset || red "$WHY"
[ "$(field unset reads)" = landed ] || red "with nothing set row/unset does not read landed: $(first "$T/unset.landing")"
c0=$(field unset commit)
[ "$(at_remote)" = "$c0" ] || red "with nothing set the remote holds main at $(at_remote), not the landed $c0"
[ "$(field unset after)" = "after: not set" ] && [ "$(field unset grade)" = "grade: not set" ] || red "with nothing set the record does not say after: not set and grade: not set: $(first "$T/unset.landing")"
[[ "$(field unset scan)" == *"scan: not set"* ]] || red "with nothing set the record does not say scan: not set: $(field unset scan)"
echo "unset: green (landed at ${c0:0:10}; after: not set, grade: not set, scan: not set)"

# the Owner sets the scan, the after and the grade; the builder may not set the grade
scan='git diff --name-only "$2" | while IFS= read -r f; do [ -f "$f" ] && grep -nHE "fake_[a-z]+_[A-Z]{12}[0-9]{12}" -- "$f"; done | grep . && exit 1; echo "the token scan: 0 hits in $(git diff --name-only "$2" | wc -l) file(s)"'
after='[ "$LAND_COMMIT" = "$1" ] || { echo "the after was not given the commit"; exit 1; }; echo "ran at $1"'
grade='if git cat-file -e "$1:grade.txt" 2> /dev/null; then echo "red at $1"; exit 1; fi; echo "green at $1"'
owner_sets program.land.scan "$scan" && owner_sets program.land.after "$after" && owner_sets program.land.grade "$grade" || red "$WHY"
bset=$(python3 -I -c 'import json; print(json.dumps({"key": "program.land.grade", "place": "Vault", "value": {"Text": "true"}}))')
as_builder "$b" call setting.set "$bset" > "$T/set.b" 2>&1 && [ "$(jget "$T/set.b" answer)" = done ] && red "the builder set program.land.grade: only the Owner sets it"

# record: the four lines in one landed record
land record || red "$WHY"
[ "$(field record reads)" = landed ] || red "under the scan, the after and the grade row/record does not read landed: $(first "$T/record.landing")"
c1=$(field record commit); s1=$(field record scan)
[ "$(at_remote)" = "$c1" ] || red "the remote holds main at $(at_remote), not row/record's landed $c1"
[[ "$s1" == *"the done command, passed on the merged tree"* ]] || red "the landed record does not hold the check on the merged tree: $s1"
[[ "$s1" == *"scan: the token scan: 0 hits in 1 file(s)"* ]] || red "the landed record does not hold the scan's last line: $s1"
[ "$(field record after)" = "after: ran at $c1" ] || red "the landed record does not hold the after's line with the published commit: $(field record after)"
[ "$(field record grade)" = "grade: green at $c1" ] || red "the landed record does not hold the grade's line with the published commit: $(field record grade)"
[ -z "$(field record why)" ] || red "a green landing's record names a failure: $(field record why)"
echo "record: green (landed at ${c1:0:10}; check: passed on the merged tree; $(sed 's/^[^;]*; \(scan: [^;]*\);.*/\1/' <<< "$s1"); $(field record after); $(field record grade))"

# check: the done command fails on the merged tree; nothing published
land check || red "$WHY"
[ "$(field check reads)" = "handed back" ] || red "a merged tree that fails the check does not read handed back: $(first "$T/check.landing")"
[[ "$(field check why)" == *"fails the done command"* ]] || red "the handing back does not name the failed check: $(field check why)"
[ "$(at_remote)" = "$c1" ] || red "after the failed check the remote holds main at $(at_remote), not $c1: it was published"
echo "check: green (handed back, the remote still at ${c1:0:10}: $(field check why | cut -c1-120))"

# scan: a made-up token is refused by name; nothing published, never printed
land scan || red "$WHY"
[ "$(field scan reads)" = handed-in ] || red "the branch with a made-up token does not read handed-in: $(first "$T/scan.landing")"
[[ "$(field scan why)" == "land.scan_hit: "* ]] || red "the refusal of the token's branch is not named land.scan_hit: $(field scan why)"
[[ "$(field scan hits)" == *"scan.txt:2"* ]] || red "the refusal does not name scan.txt:2: $(field scan hits)"
grep -qF -- "$token" "$T/scan.landing" && red "the landing's record prints the matched text"
[ "$(at_remote)" = "$c1" ] || red "after the scan hit the remote holds main at $(at_remote), not $c1: the token was published"
git --git-dir="$remote" log --all -p 2> /dev/null | grep -qF -- "$token" && red "the remote holds the token"
echo "scan: green (refused land.scan_hit at $(field scan hits); the remote still at ${c1:0:10})"

# grade: red, named in the record; the landing stands published
land grade || red "$WHY"
[ "$(field grade reads)" = landed ] || red "a red grade does not leave the row landed: $(first "$T/grade.landing")"
c2=$(field grade commit)
[ -n "$c2" ] && [ "$(at_remote)" = "$c2" ] || red "under a red grade the remote holds main at $(at_remote), not the landed ${c2:-commit}: it was unpublished"
[ "$(field grade grade)" = "grade: red at $c2" ] || red "the record does not hold the red grade's line: $(field grade grade)"
[ "$(field grade after)" = "after: ran at $c2" ] || red "the record of the red grade does not hold the after's line: $(field grade after)"
[[ "$(field grade why)" == "land.grade_red: "* ]] || red "the red grade is not named land.grade_red in the record: $(field grade why)"
echo "grade: green (landed at ${c2:0:10} and published; $(field grade grade); $(field grade why | cut -c1-100))"

echo "landing parity: green (scan, check, after and grade in one record; a failed check and a scan hit are not published; a red grade is named)"
