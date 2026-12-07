#!/usr/bin/env bash
# inside_scan_names.sh: THE INSIDE LANDING REFUSES A HAND-IN THAT NAMES A LISTED MACHINE (row
# m3-inside-scan-stops-host-names). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no
# ssh), one builder attached as the lane attaches one, a small git repository and a bare remote of its own beside it
# (never a public remote), no unit, no lane or trial folder, no key printed. The names list is a file of this check's
# scratch folder, outside the repository, given to the landing as program.land's `private` (LAND_PRIVATE), and holds
# MADE-UP names alone (zorblat, quimby). Five branches off main, each run passed through the Engine at its head, handed
# in and landed (program.land) by the builder:
#   word     an added line names ZORBLAT as a whole word, in another case: stopped before the publish, it reads so, the
#            hit names the file, and the remote's head does not move;
#   message  a listed name stands only in the commit message: stopped the same way;
#   inword   a listed name inside a longer word: it lands;
#   removes  a branch that only REMOVES a line with a listed name: it lands;
#   nolist   no list given: it lands, and its record says no names list was scanned (never that one was).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/inside_scan_names.sh [--keep]
# One line a case, then the last line: "inside scan names: green: 4 of 4 (...)" or "inside scan names: red, <first
# unexpected answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "inside scan names: red, $1"; exit 1; }
case "${1:-}" in "") ;; --keep) M1_KEEP=1 ;; *) sed -n '2,/^[^#]/{/^#/p}' "$0"; exit 2 ;; esac
export GIT_ALLOW_PROTOCOL=file
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "the builder was not attached: $WHY"
b=b1
NAMES=$T/names.list
printf '# made-up names, no machine of ours\nzorblat\nquimby\n' > "$NAMES"

repo=$T/repo; remote=$T/remote.git
(
  git init -q --bare "$remote" && git init -q -b main "$repo" && cd "$repo" && git config user.name fixture && git config user.email fixture@example.invalid \
    && git config commit.gpgsign false && printf 'the base\n' > README && printf 'keep this line\nan old note on quimby\n' > old.txt \
    && git add README old.txt && git commit -qm base && git push -q "$remote" main \
    && git checkout -qb row/word main && printf 'it ran on ZORBLAT today\n' > word.txt && git add word.txt && git commit -qm "word" \
    && git checkout -qb row/message main && printf 'a plain line\n' > message.txt && git add message.txt && git commit -qm "built on Quimby" \
    && git checkout -qb row/inword main && printf 'the zorblatty and quimbyesque words\n' > inword.txt && git add inword.txt && git commit -qm "inword" \
    && git checkout -qb row/removes main && printf 'keep this line\n' > old.txt && git add old.txt && git commit -qm "removes an old note" \
    && git checkout -qb row/nolist main && printf 'a line with no list\n' > nolist.txt && git add nolist.txt && git commit -qm "nolist" \
    && git checkout -q main
) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"

sc() { as_builder "$b" call "$1" --place "$TABLE" "$2" > "$T/res" 2> "$T/res.err" && [ "$(jget "$T/res" answer)" = done ]; }
ran_and_handed() {
  local x=$1 wt=$T/wt-$1 head i
  git -C "$repo" worktree add -q --detach "$wt" "row/$x" > /dev/null 2>&1 || { WHY="no worktree of row/$x"; return 1; }
  head=$(git -C "$wt" rev-parse HEAD)
  sc program.run "{\"work\":\"names-$x\",\"worktree\":\"$wt\",\"command\":\"echo ready\",\"expect\":\"ready\",\"env\":[]}" || { WHY="program.run of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
  for i in $(seq 1 150); do sc program.read "\"names-$x\"" && [ "$(jget "$T/res" state)" = Ended ] && break; sleep .2; done
  [ "$(jget "$T/res" passed)" = true ] && [ "$(jget "$T/res" commit)" = "$head" ] || { WHY="the run of row/$x did not pass at its head: $(first "$T/res")"; return 1; }
  sc program.hand_in "{\"work\":\"names-$x\",\"repo\":\"$repo\",\"branch\":\"row/$x\",\"head\":\"$head\"}" || { WHY="program.hand_in of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
}
land() {  # land <x> <names list file or empty>
  local x=$1 list=$2 i reads=""
  sc program.land "{\"work\":\"names-$x\",\"target\":\"main\",\"remote\":\"$remote\",\"private\":\"$list\"}" || { WHY="program.land of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
  for i in $(seq 1 90); do
    sc program.landing "\"names-$x\"" && cp "$T/res" "$T/$x.landing"; reads=$(jget "$T/res" reads)
    [ -n "$reads" ] && [ "$reads" != landing ] && return 0; sleep 1
  done
  WHY="program.landing of row/$x still read ${reads:-nothing} after 90 s: $(first "$T/res")"; return 1
}
at_remote() { git --git-dir="$remote" rev-parse main 2> /dev/null; }
for x in word message inword removes nolist; do ran_and_handed "$x" || red "$WHY"; done
c0=$(at_remote)

# stopped <x> <what the hit names>: refused before the publish, named, the remote where it was
stopped() {
  local x=$1 want=$2 reads hits
  land "$x" "$NAMES" || red "$WHY"
  reads=$(jget "$T/$x.landing" reads); hits=$(jget "$T/$x.landing" hits)
  [ "$reads" != landed ] || red "row/$x, which names a listed machine, landed: $(first "$T/$x.landing")"
  [[ "$hits" == *"$want"*"own list"* ]] || red "the refusal of row/$x does not name $want as a name of the list: reads $reads, hits $hits"
  [ "$(at_remote)" = "$c0" ] || red "after row/$x the remote holds main at $(at_remote), not $c0: it was published"
  echo "$x: green (row/$x reads $reads before the publish: $hits; the remote stays at ${c0:0:10})"
}
stopped word "word.txt"
stopped message "commit message"

# lands <x> <list>: landed, at the remote
lands() {
  local x=$1 list=$2 c
  land "$x" "$list" || red "$WHY"
  [ "$(jget "$T/$x.landing" reads)" = landed ] || red "row/$x does not read landed: $(first "$T/$x.landing")"
  c=$(jget "$T/$x.landing" commit); [ -n "$c" ] && [ "$(at_remote)" = "$c" ] || red "after row/$x the remote holds main at $(at_remote), not its landed ${c:-commit}"
  SCAN=$(jget "$T/$x.landing" scan)
}
lands inword "$NAMES"; [[ "$SCAN" == *"names list of 2 line(s)"* ]] || red "row/inword's record does not say the names list was scanned: $SCAN"
echo "inword: green (a listed name inside a longer word lands; its record: ${SCAN:0:160})"
lands removes "$NAMES"; [[ "$SCAN" == *"names list of 2 line(s)"* ]] || red "row/removes's record does not say the names list was scanned: $SCAN"
echo "removes: green (a branch that only removes a line with a listed name lands)"
lands nolist ""
[[ "$SCAN" == *"no names list given: no names scanned"* ]] || red "with no list given, row/nolist's record does not say no names list was scanned: $SCAN"
[[ "$SCAN" == *"names list of"* ]] && red "with no list given, row/nolist's record reads as scanned: $SCAN"
echo "nolist: green (no list given: it lands, and its record says so: ${SCAN:0:160})"
echo "inside scan names: green: 4 of 4 (a listed name as a whole word in another case and one in a commit message stopped before the publish; inside a longer word and on a removed line it lands; no list given reads as not scanned)"
