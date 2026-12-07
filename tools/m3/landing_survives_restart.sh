#!/usr/bin/env bash
# landing_survives_restart.sh: AN INSIDE LANDING CUT BY ITS HOST'S STOP IS NEVER HALF DONE AFTER THE START (row
# m3-landing-survives-restart, a seam of stage 2: there the landing runs inside the lane's vault, whose host the
# landing's upgrade restarts several times an hour). Its OWN scratch vault on A (this machine) and B (a second host on
# this machine; no ssh), one builder attached as the lane attaches one (tools/m2/lane.sh), a small git repository and
# a bare remote of its own beside it (never a public remote), no unit, no lane or trial folder, no key printed. It
# stops and starts ONLY its own host A (the Owner's stop at its door, as tools/m1 does), never a unit. Three branches
# off main, each run passed through the Engine at its head and handed in by the builder, one line a case:
#   cut      landed (program.land) while its done command runs on the merged tree (it waits there, in the landing's
#            worktree only, until a time set at its run); A is stopped in that wait and started again: after the start
#            the row reads landed and the remote's main holds its commit once (or it reads handed in again with a line
#            that says why, and the next landing lands it once); no lock of the turn is left held, no landing's
#            worktree is left (no half merge);
#   publish  landed with an after the Owner set (program.land.after) that waits the first time it runs: A is stopped
#            after the publish (the remote holds the commit) and before the table's write (the landing still reads
#            landing), and started again: the row reads landed at the remote's head, and there is no second commit;
#   queued   handed in and landed behind "cut" (it waits for the turn when A stops): after the start it lands after
#            "cut", in order (its commit's parent is cut's), once.
# A stop the check cannot place (the wait was not reached) is a JOINT: named on its line and not counted.
# No real secret, kit or key is used. With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/landing_survives_restart.sh [--keep]
# The last line: "landing survives restart: green: 3 of 3 (...)" or "landing survives restart: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 piece: seam of stage 2
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "landing survives restart: red, $1"; exit 1; }
export GIT_ALLOW_PROTOCOL=file
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "the builder was not attached: $WHY"
b=b1
STAMP=$(date +%s)$$
counted=0; joints=""; lines=""

# the repository, its remote, and the three branches off main
repo=$T/repo; remote=$T/remote.git
(
  git init -q --bare "$remote" && git init -q -b main "$repo" && cd "$repo" && git config user.name fixture && git config user.email fixture@example.invalid \
    && git config commit.gpgsign false && printf 'the base\n' > README && git add README && git commit -qm base && git push -q "$remote" main \
    && for x in cut queued publish; do
      git checkout -qb "row/$x" main && printf 'the line %s brings\n' "$x" > "$x.txt" && git add "$x.txt" && git commit -qm "$x" || exit 1
    done && git checkout -q main
) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"

sc() { as_builder "$b" call "$1" --place "$TABLE" "$2" > "$T/res" 2> "$T/res.err" && [ "$(jget "$T/res" answer)" = done ]; }
# ran_and_handed <x> <done command>: the branch's head run through the Engine in a worktree of its own (passed), then
# handed in
ran_and_handed() {
  local x=$1 wt=$T/wt-$1 head i args
  git -C "$repo" worktree add -q --detach "$wt" "row/$x" > /dev/null 2>&1 || { WHY="no worktree of row/$x"; return 1; }
  head=$(git -C "$wt" rev-parse HEAD)
  args=$(python3 -I -c 'import json, sys; print(json.dumps({"work": "survive-" + sys.argv[1], "worktree": sys.argv[2], "command": sys.argv[3], "expect": "ready", "env": []}))' "$x" "$wt" "$2")
  sc program.run "$args" || { WHY="program.run of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
  for i in $(seq 1 150); do sc program.read "\"survive-$x\"" && [ "$(jget "$T/res" state)" = Ended ] && break; sleep .2; done
  [ "$(jget "$T/res" passed)" = true ] && [ "$(jget "$T/res" commit)" = "$head" ] || { WHY="the run of row/$x did not pass at its head: $(first "$T/res")"; return 1; }
  sc program.hand_in "{\"work\":\"survive-$x\",\"repo\":\"$repo\",\"branch\":\"row/$x\",\"head\":\"$head\"}" || { WHY="program.hand_in of row/$x: $(first "$T/res.err" "$T/res")"; return 1; }
}
# land <x>: program.land as the builder (the answer in $T/x.land); reads <x>: program.landing now, in $T/x.landing
land() { sc program.land "{\"work\":\"survive-$1\",\"target\":\"main\",\"remote\":\"$remote\",\"private\":\"\"}" && cp "$T/res" "$T/$1.land" || { WHY="program.land of row/$1: $(first "$T/res.err" "$T/res")"; return 1; }; }
reads() { sc program.landing "\"survive-$1\"" && cp "$T/res" "$T/$1.landing" && jget "$T/$1.landing" reads; }
# ended <x>...: each reads other than landing (300 s)
ended() {
  local i x r all
  for i in $(seq 1 300); do
    all=1; for x in "$@"; do r=$(reads "$x"); [ -n "$r" ] && [ "$r" != landing ] || all=""; done
    [ -n "$all" ] && return 0; sleep 1
  done
  WHY="after the start, $* still read landing (or nothing) after 300 s: $(first "$T/res.err" "$T/res")"; return 1
}
field() { jget "$T/$1.landing" "$2"; }
at_remote() { git --git-dir="$remote" rev-parse main 2> /dev/null; }
times_on_remote() { git --git-dir="$remote" log --format=%s main 2> /dev/null | grep -cxF "survive-$1: landed"; }
# wait_for <glob> <secs>: the first file the glob names within the time, in FOUND
wait_for() {
  local i f
  for i in $(seq 1 $(( $2 * 5 ))); do
    for f in $1; do [ -e "$f" ] && { FOUND=$f; return 0; }; done; sleep .2
  done
  return 1
}
# landers: the landing programs of this check's works still alive
landers() {
  local e
  for e in /proc/[0-9]*/environ; do tr '\0' '\n' 2> /dev/null < "$e" | grep -q "^LAND_WORK=survive-" && echo "${e#/proc/}"; done | sed 's|/environ||'
}
# restart: the Owner's stop of A at its door, the landing programs gone with it, and A started again on its folders
restart() {
  local i
  stop_a
  [ -z "$A_PID" ] || { WHY="A did not stop"; return 1; }
  for i in $(seq 1 50); do [ -z "$(landers)" ] && break; sleep .2; done
  [ -z "$(landers)" ] || { WHY="a landing program outlived its host's stop: $(landers | head -3 | tr '\n' ' ')"; return 1; }
  STOPPED_AT=$(at_remote)
  m1_start_a "${A_FLAGS[@]}" || return 1
}
# clean_after <what>: no lock of the turn held, no number left, no landing's worktree left in the repository
clean_after() {
  local f left=""
  for f in "$repo"/.git/oneiron-land/*/[0-9]*; do
    [ -e "$f" ] || continue
    flock -n "$f" true || { WHY="$1: the turn's number $(basename "$f") is still locked"; return 1; }
    left="$left $(basename "$f")"
  done
  [ -z "$left" ] || { WHY="$1: the turn's numbers$left are left in the repository"; return 1; }
  git -C "$repo" worktree list --porcelain | grep -q '^worktree .*oneiron-land\.' && { WHY="$1: a landing's worktree is left: $(git -C "$repo" worktree list | grep oneiron-land | head -1)"; return 1; }
  [ -z "${HELD_WT:-}" ] || [ ! -e "$HELD_WT" ] || { WHY="$1: the cut landing's worktree $HELD_WT is left"; return 1; }
  [ -z "$(git -C "$repo" status --porcelain)" ] || { WHY="$1: the repository's own tree is not clean: $(git -C "$repo" status --porcelain | head -3 | tr '\n' ' ')"; return 1; }
  return 0
}
count() { counted=$((counted + 1)); lines="${lines:+$lines; }$1"; }
joint() { joints="${joints:+$joints; }$1"; echo "JOINT: $1"; }

# every branch's run passes at its head; cut's done command waits on the merged tree (a landing's worktree), only
# until a time set now, and nowhere else
until_t=$(( $(date +%s) + 150 ))
ran_and_handed cut "case \"\$PWD\" in *oneiron-land*) : > held-$STAMP; while [ \"\$(date +%s)\" -lt $until_t ]; do sleep 1; done ;; esac; test -f cut.txt && echo ready" || red "$WHY"
ran_and_handed queued 'test -f queued.txt && echo ready' || red "$WHY"
ran_and_handed publish 'test -f publish.txt && echo ready' || red "$WHY"
r0=$(at_remote)

# CUT AND QUEUED: the stop in the middle of the merged tree's test, with a second landing waiting for the turn
land cut || red "$WHY"
[ "$(jget "$T/cut.land" reads)" = landing ] || red "row/cut does not read landing at its program.land: $(first "$T/cut.land")"
placed=""
if wait_for "/tmp/oneiron-land.*/held-$STAMP ${TMPDIR:-/tmp}/oneiron-land.*/held-$STAMP" 90 && [ "$(date +%s)" -lt $(( until_t - 30 )) ]; then
  placed=1; HELD_WT=$(dirname "$FOUND")
fi
land queued || red "$WHY"
sleep 2
rq=$(reads queued); rc=$(reads cut)
[ -n "$placed" ] && [ "$rc" = landing ] && [ "$rq" = landing ] || placed=""
restart || red "$WHY"
turn_now() { local f; for f in "$repo"/.git/oneiron-land/*/[0-9]*; do [ -e "$f" ] && printf '%s(%s) ' "$(basename "$f")" "$(sed -n 's/^work //p' "$f")"; done; }
echo "at the stop: ${placed:+the cut was placed in the test of the merged tree; }the turn held: $(turn_now)"
[ "$STOPPED_AT" = "$r0" ] || red "the remote's main moved from ${r0:0:10} to ${STOPPED_AT:0:10} while row/cut was in its test: something was published before the check passed"
ended cut queued || red "$WHY"
how="landed once after the start"; howq="landed after the start"
# not landed after the start: it says why, and the next landing lands it (the queued one is landed again FIRST: the
# turn, not this check, keeps the order)
again=""
for x in cut queued; do
  [ "$(field $x reads)" = landed ] && continue
  [ -n "$(field $x why)" ] || red "after the start row/$x reads $(field $x reads) and no line says why: $(first "$T/$x.landing")"
  echo "after the start row/$x reads $(field $x reads): $(field $x why | cut -c1-160)"
  again="$x${again:+ $again}"
done
if [ -n "$again" ]; then
  for x in $again; do land "$x" || red "the next landing of row/$x: $WHY"; sleep 1; done
  ended $again || red "the next landing: $WHY"
  case " $again " in *" cut "*) how="cut after the start with a line that says why, and the next landing landed it once" ;; esac
  case " $again " in *" queued "*) howq="landed again first, after the start" ;; esac
fi
[ "$(field cut reads)" = landed ] || red "row/cut, cut in its test by its host's stop, reads $(field cut reads) after the start: $(first "$T/cut.landing")"
[ "$(field queued reads)" = landed ] || red "row/queued, queued behind the cut landing, reads $(field queued reads) after the start: $(first "$T/queued.landing")"
c1=$(field cut commit); c2=$(field queued commit)
[ "$(times_on_remote cut)" = 1 ] || red "the remote's main holds row/cut's landing $(times_on_remote cut) times, not once"
[ "$(times_on_remote queued)" = 1 ] || red "the remote's main holds row/queued's landing $(times_on_remote queued) times, not once"
clean_after "after the start" || red "$WHY"
if [ -n "$placed" ]; then
  count "cut: $how at ${c1:0:10}, once on the remote; no lock held, no landing's worktree left"
  echo "cut: green ($how at ${c1:0:10}; the remote holds it once; no lock held, no half merge left; $(field cut scan | grep -o 'sent again after[^;]*' | head -1))"
else
  joint "cut: the stop could not be placed in the merged tree's test (the wait was not reached, or it ended before the stop)"
fi
# queued: after cut, in order
[ "$(git --git-dir="$remote" rev-parse "$c2^" 2> /dev/null)" = "$c1" ] || red "row/queued's commit ${c2:0:10} does not stand on row/cut's ${c1:0:10}: not in order"
if [ -n "$placed" ]; then
  count "queued: landed after cut, in order, once"
  echo "queued: green (waiting for the turn at the stop, $howq, at ${c2:0:10} on cut's ${c1:0:10}, once)"
else
  joint "queued: no cut landing was placed ahead of it"
fi

# PUBLISH: the stop between the publish and the table's write (the Owner's after waits the first time it runs)
after="if [ ! -e .git/after-once-$STAMP ]; then : > .git/after-once-$STAMP; : > .git/after-held-$STAMP; sleep 300; fi; echo \"ran at \$1\""
args=$(python3 -I -c 'import json, sys; print(json.dumps({"key": "program.land.after", "place": "Vault", "value": {"Text": sys.argv[1]}}))' "$after")
ask "setting.set of program.land.after by the Owner" "$T/set" oa call setting.set "$args" || red "$WHY"
[ "$(jget "$T/set" answer)" = done ] || red "setting.set of program.land.after, the Owner's own act, did not answer done: $(first "$T/set")"
before=$(at_remote)
land publish || red "$WHY"
placed=""; p=""
if wait_for "$repo/.git/after-held-$STAMP" 90; then
  p=$(at_remote); rp=$(reads publish)
  [ "$p" != "$before" ] && [ "$(times_on_remote publish)" = 1 ] && [ "$rp" = landing ] && placed=1
fi
restart || red "$WHY"
ended publish || red "$WHY"
howp="read landed after the start"
if [ "$(field publish reads)" != landed ]; then
  [ -n "$(field publish why)" ] || red "after the start row/publish reads $(field publish reads) and no line says why: $(first "$T/publish.landing")"
  echo "after the start row/publish reads $(field publish reads): $(field publish why | cut -c1-160)"
  land publish && ended publish || red "the next landing of row/publish: $WHY"
  howp="said why after the start, and the next landing found it published"
fi
[ "$(field publish reads)" = landed ] || red "row/publish, stopped between its publish and the table's write, reads $(field publish reads) after the start: $(first "$T/publish.landing")"
c3=$(field publish commit)
[ "$(times_on_remote publish)" = 1 ] || red "the remote's main holds row/publish's landing $(times_on_remote publish) times, not once"
[ "$(at_remote)" = "$c3" ] || red "row/publish reads landed at ${c3:0:10}, the remote's main stands at $(at_remote | cut -c1-10)"
[ "$(git --git-dir="$remote" rev-parse "$c3^" 2> /dev/null)" = "$c2" ] || red "row/publish's commit ${c3:0:10} does not stand on ${c2:0:10}: a second commit came between"
clean_after "after the start of publish" || red "$WHY"
if [ -n "$placed" ]; then
  [ "$c3" = "$p" ] || red "row/publish reads landed at ${c3:0:10}, not at ${p:0:10}, the commit the remote held at the stop: a second commit"
  count "publish: landed by the remote's head after the start, no second commit"
  echo "publish: green (the remote held ${p:0:10} and the table read landing at the stop; $howp, landed at that commit, no second; $(field publish scan | grep -o 'sent again after[^;]*' | head -1); $(field publish after))"
else
  joint "publish: the stop could not be placed between the publish and the table's write"
fi

[ "$counted" = 3 ] || red "$counted of 3 counted; ${joints:-no joint}"
echo "landing survives restart: green: 3 of 3 (cut in its test, stopped between its publish and the table's write, and queued behind the cut: each landed once, in order, no lock or half merge left)"
