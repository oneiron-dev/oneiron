#!/usr/bin/env bash
# land_one_at_a_time.sh: LANDINGS INTO ONE REPOSITORY TAKE TURNS (row land-one-at-a-time; a hole of the builders' move,
# from q51). Its OWN vault on A and on B (tools/m1/lib.sh, the seats' side of each door: tools/m2/seat.sh); not the
# lane's vault, no trial vault; scripted seats, no model call.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/land_one_at_a_time.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built. Eight builder keys are attached as the lane attaches one
# (lane_builder of tools/m2/lane.sh). A small git repository of the check's own (a bare remote beside it) holds a
# branch for each landing. Each landing runs its head through the Engine first (program.run, read passed) and is handed
# in, all through the seat's keyed door; then:
#  1. eight seats land AT ONCE into the one repository (program.land, one call each) and all eight read landed at that
#     first call; the remote's main holds the eight commits, each on the one before, none lost, every seat's file there;
#  2. two more land at once with a change to the same line: one lands, the other is handed back with the file named;
#  3. a landing killed while it holds the turn (its push held by the repository's pre-push hook, its process group
#     killed) leaves the next one, waiting for the turn meanwhile, landing;
#  4. a commit pushed to the remote from outside between two landings does not fail the next, and one pushed from
#     outside while a landing pushes (the pre-push hook) is fetched, merged and pushed again: that landing reads landed.
# One line: "land_one_at_a_time: green (...)" or "land_one_at_a_time: red: <the first answer not expected>"; lines
# "passed: ..." come before it. Its hosts are stopped; --keep leaves the folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
# shellcheck source=lane.sh
. "$HERE/lane.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-land-turn.XXXXXX)
trap m1_cleanup EXIT
SEATS=8
DONE_CMD="sh check.sh"; EXPECT="land seat green"
REPO=$T/land/repo; REMOTE=$T/land/remote.git; OUTSIDE=$T/land/outside
STAMP=$(basename "$T" | tr -dc 'A-Za-z0-9')
WHY=""

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
}

# field <file> <python expression over d, the call's output>: printed bare (a string) or as JSON; nothing when it fails
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

vault() {
  build && need_a && need_pack tasks && need_pack program && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  [ -n "$M1_HOST_B" ] || { WHY="B is a second host on this machine, not a second machine (M1_HOST_B is not set, nor in $M1_CONF_FILE)"; return 1; }
}

attach_seats() {
  local n
  for n in $(seq 1 "$SEATS"); do
    lane_builder "seat-$n" 2> "$T/attach.$n.err" || { WHY="attaching seat-$n: $WHY"; return 1; }
  done
  passed "$SEATS builder keys attached, each at a place of its own with its room there, each a member at the table's place"
}

# the check's own repository: main on a bare remote beside it; a branch and a worktree for each landing
# branch <name> <file> <text>: the branch row/<name> off main, adding or changing <file>, with check.sh
branch() {
  git -C "$REPO" worktree add -q -b "row/$1" "$T/land/wt-$1" main \
    && ( cd "$T/land/wt-$1" && printf 'echo "%s"\n' "$EXPECT" > check.sh && printf '%s\n' "$3" > "$2" && git add check.sh "$2" \
         && git -c commit.gpgsign=false -c user.name=builder -c user.email=builder@example.invalid commit -q -m "the work of $1" )
}
make_repo() {
  (
    set -e
    mkdir -p "$T/land"; git init -q --bare "$REMOTE"; git --git-dir="$REMOTE" symbolic-ref HEAD refs/heads/main
    git init -q -b main "$REPO"; cd "$REPO"
    git config user.name builder; git config user.email builder@example.invalid; git config commit.gpgsign false
    printf '%s\n' "the base" "the line two landings change" > README; git add README; git commit -q -m "the base"; git push -q "$REMOTE" main
    for n in $(seq 1 "$SEATS"); do branch "seat-$n" "seat-$n.txt" "the work of seat $n"; done
    branch clash-1 README "the base
the line as clash-1 has it"
    branch clash-2 README "the base
the line as clash-2 has it"
    for b in killed after-kill outside-between outside-during; do branch "$b" "$b.txt" "the work of $b"; done
    git clone -q -b main "$REMOTE" "$OUTSIDE"
    git -C "$OUTSIDE" config user.name outside; git -C "$OUTSIDE" config user.email outside@example.invalid; git -C "$OUTSIDE" config commit.gpgsign false
  ) > "$T/repo.log" 2>&1 || { WHY="the check's small git repository was not made: $(first "$T/repo.log")"; return 1; }
  passed "the check's repository: $SEATS seat branches, two that change one line, four more, a bare remote and a clone outside"
}

# prepare <seat> <name>: as seat-<seat> at its keyed door: program.run of row/<name>'s head (read passed), then
# program.hand_in; the work id is land-<name>-<stamp>. Its last line in $T/prep.<name>: "green" or "red <why>"
prepare() {
  local n=$1 name=$2 L=$T/p.$2 work="land-$2-$STAMP" head st i
  attached "seat-$n" && table_place || { echo "red $WHY"; return; }
  head=$(git -C "$T/land/wt-$name" rev-parse HEAD)
  lead_a call program.run --place "$TABLE" "$(python3 -I -c 'import json, sys; print(json.dumps({"work": sys.argv[1], "worktree": sys.argv[2], "command": sys.argv[3], "expect": sys.argv[4], "env": []}))' "$work" "$T/land/wt-$name" "$DONE_CMD" "$EXPECT")" > "$L.run" 2> "$L.run.err" \
    || { echo "red seat-$n's program.run of $name was refused: $(first "$L.run.err" "$L.run")"; return; }
  for i in $(seq 1 180); do
    lead_a call program.read --place "$TABLE" "\"$work\"" > "$L.read" 2> "$L.read.err"; st=$(field "$L.read" 'd["state"]')
    [ "$st" = Ended ] && break; sleep 1
  done
  [ "$(field "$L.read" '[d["passed"], d["commit"]]')" = "[true, \"$head\"]" ] \
    || { echo "red seat-$n's run of $name at ${head:0:12} does not read passed at that commit: $(first "$L.read.err" "$L.read")"; return; }
  lead_a call program.hand_in --place "$TABLE" "{\"work\":\"$work\",\"repo\":\"$REPO\",\"branch\":\"row/$name\",\"head\":\"$head\"}" > "$L.hand" 2> "$L.hand.err" \
    && [ "$(field "$L.hand" 'd["reads"]')" = handed-in ] || { echo "red seat-$n's program.hand_in of row/$name did not read handed-in: $(first "$L.hand.err" "$L.hand")"; return; }
  echo green
}
# land <seat> <name>: program.land as seat-<seat>, ONE call, then program.landing until it no longer reads landing (900 s);
# the landing's answer in $T/l.<name>.landing
land() {
  local n=$1 name=$2 L=$T/l.$2 work="land-$2-$STAMP" st="" i
  attached "seat-$n" && table_place || { echo "red $WHY" > "$L.res"; return; }
  lead_a call program.land --place "$TABLE" "{\"work\":\"$work\",\"target\":\"main\",\"remote\":\"$REMOTE\",\"private\":\"\"}" > "$L.land" 2> "$L.land.err" \
    || { echo "red seat-$n's program.land of $name was refused: $(first "$L.land.err" "$L.land")" > "$L.res"; return; }
  for i in $(seq 1 900); do
    lead_a call program.landing --place "$TABLE" "\"$work\"" > "$L.landing" 2> "$L.landing.err"; st=$(field "$L.landing" 'd["reads"]')
    [ -n "$st" ] && [ "$st" != landing ] && break; sleep 1
  done
  echo "${st:-nothing}" > "$L.res"
}
reads() { head -1 "$T/l.$1.res" 2>/dev/null; }
said() { first "$T/l.$1.landing.err" "$T/l.$1.landing"; }
# at_once <cmd> <seat:name>...: the command for each pair, all at once, waited for
at_once() {
  local cmd=$1 p pids=(); shift
  for p in "$@"; do "$cmd" "${p%%:*}" "${p#*:}" > "$T/$cmd.${p#*:}" & pids+=($!); done
  wait "${pids[@]}"
}
prepared() {
  local p; for p in "$@"; do [ "$(head -1 "$T/prepare.${p#*:}")" = green ] || { WHY="preparing ${p#*:}: $(cut -c5- "$T/prepare.${p#*:}")"; return 1; }; done
}
chain() { git --git-dir="$REMOTE" log --first-parent --format='%H %s' main; }

eight_at_once() {
  local pairs=() n c prev="" want got
  for n in $(seq 1 "$SEATS"); do pairs+=("$n:seat-$n"); done
  at_once prepare "${pairs[@]}"; prepared "${pairs[@]}" || return 1
  at_once land "${pairs[@]}"
  for n in $(seq 1 "$SEATS"); do
    [ "$(reads "seat-$n")" = landed ] || { WHY="seat-$n's landing, one of $SEATS at once, reads $(reads "seat-$n") at its first call: $(said "seat-$n")"; return 1; }
  done
  # the remote's main: the eight landings, each on the one before, the base under them; each its seat's own commit
  chain > "$T/chain.8"
  got=$(head -n "$SEATS" "$T/chain.8" | sed 's/^[0-9a-f]* //; s/: landed$//' | sort | tr '\n' ' ')
  want=$(for n in $(seq 1 "$SEATS"); do echo "land-seat-$n-$STAMP"; done | sort | tr '\n' ' ')
  [ "$got" = "$want" ] && [ "$(sed -n "$((SEATS + 1))p" "$T/chain.8" | cut -d' ' -f2-)" = "the base" ] \
    || { WHY="the remote's main does not hold the $SEATS landings one on the other over the base: $(cut -d' ' -f2- "$T/chain.8" | tr '\n' ';')"; return 1; }
  for n in $(seq 1 "$SEATS"); do
    c=$(field "$T/l.seat-$n.landing" 'd["commit"]')
    grep -q "^$c land-seat-$n-$STAMP: landed$" "$T/chain.8" || { WHY="seat-$n's landing names the commit ${c:0:12}, not its commit on the remote's main"; return 1; }
  done
  [ "$(git --git-dir="$REMOTE" ls-tree --name-only main | grep -c '^seat-[0-9]*\.txt$')" = "$SEATS" ] || { WHY="the remote's main does not carry the $SEATS seats' files"; return 1; }
  passed "$SEATS seats landed at once into one repository, each at its first call; the remote's main holds the $SEATS commits one on the other, none lost"
}

same_line() {
  local a b
  at_once prepare 1:clash-1 2:clash-2; prepared 1:clash-1 2:clash-2 || return 1
  at_once land 1:clash-1 2:clash-2
  a=$(reads clash-1); b=$(reads clash-2)
  case "$a $b" in
    "landed handed back") ;; "handed back landed") ;;
    *) WHY="two landings at once that change one line read '$a' and '$b', not one landed and one handed back: $(said clash-1) / $(said clash-2)"; return 1 ;;
  esac
  local back=clash-2; [ "$a" = landed ] || back=clash-1
  [ "$(field "$T/l.$back.landing" 'd["files"]')" = '["README"]' ] || { WHY="$back was handed back without its file README named: $(said "$back")"; return 1; }
  passed "two landings at once with a change to the same line: one landed, $back handed back naming README"
}

killed() {
  local i pid="" e st
  at_once prepare 3:killed 4:after-kill; prepared 3:killed 4:after-kill || return 1
  # the repository's pre-push hook holds the push of the landing 'killed' (and only it) until it is killed
  printf '#!/bin/sh\n[ "${LAND_WORK:-}" = "land-killed-%s" ] && { touch "%s/held"; sleep 600; }\nexit 0\n' "$STAMP" "$T" > "$REPO/.git/hooks/pre-push"
  chmod +x "$REPO/.git/hooks/pre-push"
  land 3 killed & local kpid=$!
  for i in $(seq 1 120); do [ -e "$T/held" ] && break; sleep 0.5; done
  [ -e "$T/held" ] || { WHY="the landing 'killed' did not reach its push in 60 s: $(said killed)"; return 1; }
  land 4 after-kill & local apid=$!
  sleep 3
  attached seat-4 || return 1
  lead_a call program.landing --place "$TABLE" "\"land-after-kill-$STAMP\"" > "$T/after.wait" 2>&1
  st=$(field "$T/after.wait" 'd["reads"]')
  [ "$st" = landing ] || { WHY="the landing after-kill did not wait for the turn 'killed' held: it reads ${st:-nothing}: $(first "$T/after.wait")"; return 1; }
  # the landing program that holds the turn: the process group of the sh whose LAND_WORK names it
  for e in /proc/[0-9]*/environ; do
    tr '\0' '\n' 2>/dev/null < "$e" | grep -qx "LAND_WORK=land-killed-$STAMP" || continue
    i=${e#/proc/}; i=${i%/environ}
    [ "$(ps -o pgid= -p "$i" 2>/dev/null | tr -d ' ')" = "$i" ] && { pid=$i; break; }
  done
  [ -n "$pid" ] || { WHY="no landing program of 'killed' was found to kill"; return 1; }
  kill -KILL -- "-$pid" 2>/dev/null
  wait "$kpid" "$apid"
  [ "$(reads after-kill)" = landed ] || { WHY="the landing after 'killed' was killed holding the turn reads $(reads after-kill): $(said after-kill)"; return 1; }
  [ "$(reads killed)" != landed ] || { WHY="the killed landing reads landed"; return 1; }
  git --git-dir="$REMOTE" log --format=%s main | grep -q "^land-killed-$STAMP" && { WHY="the remote holds the killed landing"; return 1; }
  rm -f "$REPO/.git/hooks/pre-push"
  passed "a landing killed while it held the turn (it reads $(reads killed)) left the next one, waiting meanwhile, landing"
}

outside() {
  local out
  at_once prepare 5:outside-between 6:outside-during; prepared 5:outside-between 6:outside-during || return 1
  out=$( cd "$OUTSIDE" && git pull -q origin main && printf 'from outside\n' > outside.txt && git add outside.txt && git commit -q -m "pushed from outside" && git push -q origin main 2>&1 ) \
    || { WHY="the push from outside was refused: $out"; return 1; }
  land 5 outside-between
  [ "$(reads outside-between)" = landed ] || { WHY="the landing after a push from outside reads $(reads outside-between): $(said outside-between)"; return 1; }
  [ "$(chain | sed -n 2p | cut -d' ' -f2-)" = "pushed from outside" ] || { WHY="the landing after a push from outside is not on that commit: $(chain | head -3 | tr '\n' ';')"; return 1; }
  # while the landing outside-during pushes, the remote moves from outside once (the pre-push hook)
  printf '#!/bin/sh\nif [ "${LAND_WORK:-}" = "land-outside-during-%s" ] && [ ! -e "%s/moved" ]; then touch "%s/moved"; unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX; cd "%s" && git pull -q origin main && echo moved > moved.txt && git add moved.txt && git commit -q -m "moved from outside" && git push -q origin main; fi\nexit 0\n' \
    "$STAMP" "$T" "$T" "$OUTSIDE" > "$REPO/.git/hooks/pre-push"
  chmod +x "$REPO/.git/hooks/pre-push"
  land 6 outside-during
  rm -f "$REPO/.git/hooks/pre-push"
  [ "$(reads outside-during)" = landed ] || { WHY="the landing whose push met a remote moved from outside reads $(reads outside-during): $(said outside-during)"; return 1; }
  [ "$(chain | sed -n 2p | cut -d' ' -f2-)" = "moved from outside" ] || { WHY="the remote did not move from outside during the landing outside-during: $(chain | head -3 | tr '\n' ';')"; return 1; }
  passed "a commit pushed from outside between two landings did not fail the next; one pushed while a landing pushed was fetched and merged ($(field "$T/l.outside-during.landing" 'd["scan"]' | sed 's/.*; //'))"
}

check() {
  vault && attach_seats && make_repo || return 1
  eight_at_once && same_line && killed && outside || return 1
  WHY="$SEATS builder keys attached to the vault ${A_VAULT:0:12}; $SEATS landings at once into one repository through their keyed doors all read landed at the first call, the remote's main holding the $SEATS commits one on the other; of two at once changing one line one landed and one was handed back naming the file; a landing killed holding the turn left the next landing; a push from outside between landings and one during a push failed none"
}

if check; then echo "land_one_at_a_time: green ($WHY)"; exit 0; else echo "land_one_at_a_time: red: ${WHY:-no answer}"; exit 1; fi
