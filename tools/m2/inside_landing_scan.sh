#!/usr/bin/env bash
# inside_landing_scan.sh: THE INSIDE LANDING SCANS BEFORE IT PUBLISHES (row inside-landing-scans-before-publish).
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), one builder attached as the
# lane attaches one (tools/m2/lane.sh), a small git repository and a bare remote of its own beside it (never a public
# remote), no unit, no lane or trial folder, no key printed. Three branches off main, each run passed through the Engine
# at its head, handed in and landed (program.land) by the builder:
#   plain  NO SCAN SET: it lands, the remote holds its commit, and its record says "scan: not set";
#   token  the Owner sets the Setting program.land.scan to a scan of the range's files for a made-up token shape (it
#          prints grep's <file>:<line>:<text>); the branch's commit holds such a token, put together at run time from
#          parts (no line of this file has its shape): the landing is refused by name (land.scan_hit), the row reads
#          handed-in, the record names the file and line, the token is nowhere in the record, and the remote is where
#          it was;
#   clean  under the same scan it lands, and its record holds the scan's last line.
# No real secret, kit or key is used. With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/inside_landing_scan.sh [--keep]
# One line: "inside landing scan: green (...)" or "inside landing scan: red, <first unexpected answer>"; exit 0, 1, 2
# (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^team_claim_dep() {/,$d' "$here/team_claim_dep.sh")"
red() { echo "inside landing scan: red, $1"; exit 1; }
export GIT_ALLOW_PROTOCOL=file
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "the builder was not attached: $WHY"
b=b1

# the repository, its remote, and the three branches off main (the token put together here, from parts)
repo=$T/repo; remote=$T/remote.git
token="fake""_demo_""$(printf 'Q%.0s' $(seq 1 12))$(printf '7%.0s' $(seq 1 12))"
(
  git init -q --bare "$remote" && git init -q -b main "$repo" && cd "$repo" && git config user.name fixture && git config user.email fixture@example.invalid \
    && git config commit.gpgsign false && printf 'the base\n' > README && git add README && git commit -qm base && git push -q "$remote" main \
    && for x in plain token clean; do
      git checkout -qb "row/$x" main && printf 'the line %s brings\n' "$x" > "$x.txt" \
        && { [ "$x" != token ] || printf 'a second line: %s\n' "$token" >> "$x.txt"; } && git add "$x.txt" && git commit -qm "$x" || exit 1
    done && git checkout -q main
) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"

sc() { as_builder "$b" call "$1" --place "$TABLE" "$2" > "$T/res" 2> "$T/res.err" && [ "$(jget "$T/res" answer)" = done ]; }
# ran_and_handed <x>: the branch's head run through the Engine in a worktree of its own (passed), then handed in
ran_and_handed() {
  local x=$1 wt=$T/wt-$1 head i
  git -C "$repo" worktree add -q --detach "$wt" "row/$x" > /dev/null 2>&1 || { WHY="no worktree of row/$x"; return 1; }
  head=$(git -C "$wt" rev-parse HEAD)
  sc program.run "{\"work\":\"scan-$x\",\"worktree\":\"$wt\",\"command\":\"test -f $x.txt && echo ready\",\"expect\":\"ready\",\"env\":[]}" || { WHY="program.run of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
  for i in $(seq 1 150); do sc program.read "\"scan-$x\"" && [ "$(jget "$T/res" state)" = Ended ] && break; sleep .2; done
  [ "$(jget "$T/res" passed)" = true ] && [ "$(jget "$T/res" commit)" = "$head" ] || { WHY="the run of row/$x did not pass at its head: $(first "$T/res")"; return 1; }
  sc program.hand_in "{\"work\":\"scan-$x\",\"repo\":\"$repo\",\"branch\":\"row/$x\",\"head\":\"$head\"}" || { WHY="program.hand_in of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
}
# land <x>: program.land as the builder, then program.landing until it is no longer landing (90 s); the answer in $T/x.landing
land() {
  local x=$1 i reads=""
  sc program.land "{\"work\":\"scan-$x\",\"target\":\"main\",\"remote\":\"$remote\",\"private\":\"\"}" || { WHY="program.land of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
  for i in $(seq 1 90); do
    sc program.landing "\"scan-$x\"" && cp "$T/res" "$T/$x.landing"; reads=$(jget "$T/res" reads)
    [ -n "$reads" ] && [ "$reads" != landing ] && return 0; sleep 1
  done
  WHY="program.landing of row/$x still read ${reads:-nothing} after 90 s: $(first "$T/res")"; return 1
}
at_remote() { git --git-dir="$remote" rev-parse main 2> /dev/null; }
for x in plain token clean; do ran_and_handed "$x" || red "$WHY"; done

# 1. no scan set: lands, and the record says so
land plain || red "$WHY"
[ "$(jget "$T/plain.landing" reads)" = landed ] || red "with no scan set row/plain does not read landed: $(first "$T/plain.landing")"
c1=$(jget "$T/plain.landing" commit); s1=$(jget "$T/plain.landing" scan)
[ "$(at_remote)" = "$c1" ] || red "with no scan set the remote holds main at $(at_remote), not the landed $c1"
[[ "$s1" == *"scan: not set"* ]] || red "with no scan set the landed record does not say scan: not set: $s1"

# 2. the Owner sets the scan: a grep of the range's files for the made-up token shape; exit 1 on a hit
scan='git diff --name-only "$2" | while IFS= read -r f; do [ -f "$f" ] && grep -nHE "fake_[a-z]+_[A-Z]{12}[0-9]{12}" -- "$f"; done | grep . && exit 1; echo "the token scan: 0 hits in $(git diff --name-only "$2" | wc -l) file(s)"'
set_args=$(python3 -I -c 'import json, sys; print(json.dumps({"key": "program.land.scan", "place": "Vault", "value": {"Text": sys.argv[1]}}))' "$scan")
ask "setting.set of program.land.scan by the Owner" "$T/set" oa call setting.set "$set_args" || red "$WHY"
[ "$(jget "$T/set" answer)" = done ] || red "setting.set of program.land.scan, the Owner's own act, did not answer done: $(first "$T/set")"
as_builder "$b" call setting.set "$set_args" > "$T/set.b" 2>&1 && [ "$(jget "$T/set.b" answer)" = done ] && red "the builder set program.land.scan: only the Owner sets it"

# 3. the token's branch: refused by name, nothing published, the row stays handed in, file and line named, no token
land token || red "$WHY"
[ "$(jget "$T/token.landing" reads)" = handed-in ] || red "the branch with a made-up token does not read handed-in after its landing: $(first "$T/token.landing")"
why=$(jget "$T/token.landing" why); hits=$(jget "$T/token.landing" hits)
[[ "$why" == "land.scan_hit: "* ]] || red "the refusal of the token's branch is not named land.scan_hit: $why"
[[ "$hits" == *"token.txt:2"* ]] || red "the refusal does not name token.txt:2: $hits"
grep -qF -- "$token" "$T/token.landing" && red "the landing's record prints the matched text"
[ -z "$(jget "$T/token.landing" commit)" ] || red "the refused branch keeps a commit: $(first "$T/token.landing")"
[ "$(at_remote)" = "$c1" ] || red "after the refused landing the remote holds main at $(at_remote), not $c1: the token was published"
git --git-dir="$remote" log --all -p 2> /dev/null | grep -qF -- "$token" && red "the remote holds the token"

# 4. a clean branch under the same scan: lands, its record holds the scan's last line
land clean || red "$WHY"
[ "$(jget "$T/clean.landing" reads)" = landed ] || red "under the scan the clean branch does not read landed: $(first "$T/clean.landing")"
c2=$(jget "$T/clean.landing" commit); s2=$(jget "$T/clean.landing" scan)
[ "$(at_remote)" = "$c2" ] || red "the remote holds main at $(at_remote), not the clean branch's landed $c2"
[[ "$s2" == *"scan: the token scan: 0 hits in 1 file(s)"* ]] || red "the clean branch's record does not hold the scan's last line: $s2"

echo "inside landing scan: green (a hit is refused by name and nothing is published; a clean branch lands with its scan line; no scan set is recorded as not set)"
