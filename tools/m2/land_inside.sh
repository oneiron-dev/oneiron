#!/usr/bin/env bash
# land_inside.sh: M2 LAND INSIDE, "a builder hands in from inside and the landing merges its branch, scans before any push
# and writes the commit on the row" (row m2-land, for the builders' move; no step of M2's grader), on two of our machines.
# A is this machine; B is reached by ssh at M1_HOST_B (unset: a second host on this machine, and the check stays red), as
# in tools/m1. It runs alone, in its own vault on A and on B by tools/m1/lib.sh, prints one line, stops its hosts, and
# compiles nothing of ours.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/land_inside.sh [--keep]
# The Owner makes the vault and joins B, and makes a builder as in step 1 (an agent let in, the role member, both
# machines named for it, its own key enrolled and copied to B); a member holds program.hand_in, program.land and
# program.landing. The check makes a small git repository of its own on A and a bare remote of its own beside it (never
# a public remote), with three branches: row/land-ok-<n> (merges), row/land-key-<n> (adds a file with a key shape, put
# together at run time) and row/land-clash-<n> (changes the line row/land-ok-<n> changes). As the builder on A it runs
# each branch's head through the Engine first (program.run in a worktree of its own, read passed: a landing takes only a
# passed run of exactly the handed-in head, row row-run-receipt), then hands each in (the row holds its branch and head commit and reads handed-in) and lands it (program.land: the Engine merges
# the branch into main in the repository, runs the scan before any push, pushes to the check's remote, and keeps the
# commit and the scan's line on the row); the row is read as landed with that commit on A and on B, the remote holds
# it, the key's branch is stopped before the push and named on its row, and the clashing branch is handed back with its
# files named. "land inside: green, ..." or "land inside: red, <first unexpected answer>"; exit 0, 1, 2; --keep keeps.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-land.XXXXXX)
trap m1_cleanup EXIT
# one line: what passed on the way is kept for the line, not printed
passed() { M1_ENROL="${M1_ENROL:+$M1_ENROL; }$1"; }

# ---- THE ARGUMENT TEXTS, from the forms of step 1 and of the pack program. @X@ is replaced before the call.
NAME=${M2_BUILDER_NAME:-wren}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
HAND_IN_ARGS='{"work":"@WORK@","repo":"@REPO@","branch":"@BRANCH@","head":"@HEAD@"}'
LAND_ARGS='{"work":"@WORK@","target":"main","remote":"@REMOTE@","private":"@PRIVATE@"}'
STAMP=$(date +%s)
BUILDER=""; KA=""; KB=""
REPO=$T/land/repo; REMOTE=$T/land/remote.git; PRIVATE=$T/land/private-patterns

# as_a / as_b <args...>: the program, in a session that holds only the builder's key folder and the path of the seats'
# side of the door (tools/m2/seat.sh): a call there is carried only when the builder's own key proves it
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
as_b() {
  local q; q=$(printf '%q ' "$@")
  on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat timeout ${M1_CALL_SECS:-60} $TB/o --as $KB $q"
}
# actor <file>: the id of the person the printed answer's receipt names as its actor
actor() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))["receipt"]["actor"]
if a.get("kind") != "Person": sys.exit(1)
print(a["id"])' "$1" 2>/dev/null; }
# make_builder: the Owner's acts at A's door: the agent invited and let in, its role, its key made and enrolled
make_builder() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  BUILDER=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] && [ "$(unwrap < "$T/acc" | tr -d '"')" = "$BUILDER" ] || { WHY="people.accept on A did not answer done with the person $BUILDER: $(first "$T/acc")"; return 1; }
  ask "grant.give_role of member to the builder on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the builder on A did not answer done: $(first "$T/role")"; return 1; }
  # GR-8: an agent's Grant counts on a machine named for it; the Owner names both machines for the builder.
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the builder for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$BUILDER" MACHINE "$m")" || return 1
    [ "$(jget "$T/named.$m" answer)" = done ] || { WHY="machine.name_agent of the builder for machine ${m:0:12} on A did not answer done: $(first "$T/named.$m")"; return 1; }
  done
  KA=$T/builder
  ask "\`key new <folder> --person <builder>\` on A" "$T/key" oa key new "$KA" --person "$BUILDER" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-builder-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" || { WHY="people.enrol_key of the builder's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) passed "people.enrol_key of the builder's key on A answered done at once" ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the builder's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  # the key folder goes to B as it is: the builder's session there holds it and the door's path, nothing else
  KB=$TB/builder
  if [ -n "$M1_HOST_B" ]; then scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the builder's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }; else cp -a "$KA" "$KB"; fi
}

# speaks_b: the builder's door on A and on B (the seats' side) carries no call without a key; people.read as the builder
# on B is answered as the builder, once the enrolment has travelled there
speaks_b() {
  local out=$T/b.speaks i who
  own_key_only a && own_key_only b || return 1
  for i in $(seq 1 120); do M1_CALL_SECS=10 as_b call people.read null > "$out" 2> "$out.err" && break
    grep -q 'people.key_not_bound' "$out.err" "$out" || { WHY="people.read on B with the builder's key file alone was refused: $(first "$out.err" "$out")"; return 1; }; sleep 0.5; done
  who=$(actor "$out"); [ "$who" = "$BUILDER" ] || { WHY="people.read on B with the builder's key file alone was answered as ${who:-nobody}, not the builder $BUILDER: $(first "$out")"; return 1; }
}

# field <file> <key>: one field of the printed answer's output (a string bare, anything else as JSON; null: nothing)
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
v = d.get(sys.argv[2]) if isinstance(d, dict) else None
if v is None: sys.exit(1)
print(v if isinstance(v, str) else json.dumps(v))' "$1" "$2" 2>/dev/null; }

# make_repo: the check's own small git repository on A with main checked out, its bare remote beside it, the three
# branches; and the check's own file of private patterns (a made-up host name: the scan's own list of this machine)
make_repo() {
  local log=$T/repo.log
  (
    set -e
    mkdir -p "$T/land"; git init -q --bare "$REMOTE"; git init -q -b main "$REPO"; cd "$REPO"
    git config user.name builder; git config user.email builder@example.invalid; git config commit.gpgsign false
    printf '%s\n' "the first line" > README; git add README; git commit -q -m "the base"; git push -q "$REMOTE" main
    git checkout -q -b "row/land-ok-$STAMP" main; printf '%s\n' "the line the landing brings" > README; printf '%s\n' "a new file" > ok.txt
    git add README ok.txt; git commit -q -m "the change that lands"
    # the planted key is put together here, at run time: no line of this file has its shape
    git checkout -q -b "row/land-key-$STAMP" main; printf 'key = "%s%s"\n' "AKIA" "$(printf 'Q%.0s' $(seq 1 16))" > settings.txt
    git add settings.txt; git commit -q -m "a setting"
    git checkout -q -b "row/land-clash-$STAMP" main; printf '%s\n' "the line another builder changed" > README
    git add README; git commit -q -m "the change that clashes"
    git checkout -q main
    printf '%s\n' '# this machine'"'"'s own names, never in a repository' '\bquillmoor\b' > "$PRIVATE"
  ) > "$log" 2>&1 || { WHY="the check's small git repository on A ($REPO, its remote $REMOTE) was not made: $(first "$log")"; return 1; }
  cd "$T" || return 1
}

# ran_at <work> <branch>: the branch's head run through the Engine as the builder on A, in a worktree of its own at that
# head (`true`, no expected output), under the row's work id, and read passed
ran_at() {
  local work=$1 branch=$2 wt=$T/land/wt-$1 out=$T/$1.run r=$T/$1.read i
  git -C "$REPO" worktree add -q --detach "$wt" "$branch" > "$out.wt" 2>&1 || { WHY="no worktree of $branch for its run: $(first "$out.wt")"; return 1; }
  as_a call program.run "{\"work\":\"$work\",\"worktree\":\"$wt\",\"command\":\"true\",\"expect\":\"\",\"env\":[]}" > "$out" 2> "$out.err" \
    || { WHY="program.run of $branch on A was refused: $(first "$out.err" "$out")"; return 1; }
  for i in $(seq 1 60); do
    as_a call program.read "\"$work\"" > "$r" 2> "$r.err"
    [ "$(field "$r" passed)" = true ] && return 0
    [ "$(field "$r" state)" = Ended ] && break; sleep 1
  done
  WHY="the run of $branch's head on A does not read passed: $(first "$r.err" "$r")"; return 1
}
# hand_in <work> <branch>: program.hand_in as the builder on A; the row holds that branch and head and reads handed-in
hand_in() {
  local work=$1 branch=$2 out=$T/$1.hand head who
  head=$(git -C "$REPO" rev-parse "$branch")
  as_a call program.hand_in "$(fill "$HAND_IN_ARGS" WORK "$work" REPO "$REPO" BRANCH "$branch" HEAD "$head")" > "$out" 2> "$out.err" \
    || { WHY="program.hand_in of $branch on A was refused: $(first "$out.err" "$out")"; return 1; }
  [ "$(jget "$out" answer)" = done ] && [ "$(field "$out" reads)" = handed-in ] && [ "$(field "$out" branch)" = "$branch" ] && [ "$(field "$out" head)" = "$head" ] \
    || { WHY="program.hand_in of $branch on A did not answer done with the row handed-in at that branch and head $head: $(first "$out")"; return 1; }
  who=$(actor "$out"); [ "$who" = "$BUILDER" ] || { WHY="program.hand_in of $branch was answered as ${who:-nobody}, not the builder $BUILDER: $(first "$out")"; return 1; }
}
# land <work>: program.land as the builder on A, then program.landing every second (at most 90 s) until it is no longer
# landing; LANDED keeps the last answer
land() {
  local work=$1 out=$T/$1.land i reads=""
  as_a call program.land "$(fill "$LAND_ARGS" WORK "$work" REMOTE "$REMOTE" PRIVATE "$PRIVATE")" > "$out" 2> "$out.err" \
    || { WHY="program.land of $work on A was refused: $(first "$out.err" "$out")"; return 1; }
  [ "$(jget "$out" answer)" = done ] && [ "$(field "$out" reads)" = landing ] || { WHY="program.land of $work on A did not answer done with the row landing: $(first "$out")"; return 1; }
  LANDED=$T/$work.landing
  for i in $(seq 1 90); do
    as_a call program.landing "\"$work\"" > "$LANDED" 2> "$LANDED.err"; reads=$(field "$LANDED" reads)
    [ -n "$reads" ] && [ "$reads" != landing ] && return 0; sleep 1
  done
  WHY="program.landing of $work on A still read ${reads:-nothing} after 90 s: $(first "$LANDED.err" "$LANDED")"; return 1
}
# read_on_b <work> <reads> <commit>: program.landing as the builder on B reads the row so, with that commit, within 60 s
read_on_b() {
  local work=$1 want=$2 commit=$3 out=$T/$1.b i
  for i in $(seq 1 60); do
    M1_CALL_SECS=10 as_b call program.landing "\"$work\"" > "$out" 2> "$out.err"
    [ "$(field "$out" reads)" = "$want" ] && [ "$(field "$out" commit)" = "$commit" ] && return 0; sleep 1
  done
  WHY="program.landing of $work on B does not read $want with the commit ${commit:0:12} in 60 s: $(first "$out.err" "$out")"; return 1
}

land_check() {
  need_a && need_pack notes && need_pack program && need_b || return 1
  make_builder || return 1; make_repo || return 1
  local ok="land-ok-$STAMP" key="land-key-$STAMP" clash="land-clash-$STAMP" commit scan at hits files
  ran_at "$ok" "row/$ok" && ran_at "$key" "row/$key" && ran_at "$clash" "row/$clash" || return 1
  hand_in "$ok" "row/$ok" && hand_in "$key" "row/$key" && hand_in "$clash" "row/$clash" || return 1
  # the branch that merges: landed, its commit on main in the repository and on the check's remote, the scan's line
  land "$ok" || return 1
  [ "$(field "$LANDED" reads)" = landed ] || { WHY="the landing of row/$ok does not read landed: $(first "$LANDED")"; return 1; }
  commit=$(field "$LANDED" commit); scan=$(field "$LANDED" scan)
  [[ "$commit" =~ ^[0-9a-f]{40}$ ]] || { WHY="the landed row $ok keeps no commit: $(first "$LANDED")"; return 1; }
  [[ "$scan" == "ran before the push: "*", 0 hits" ]] || { WHY="the landed row $ok does not keep a scan that ran before the push with 0 hits: $(first "$LANDED")"; return 1; }
  at=$(git --git-dir="$REMOTE" rev-parse main 2> /dev/null); [ "$at" = "$commit" ] || { WHY="the check's remote holds main at ${at:-nothing}, not the landed commit $commit"; return 1; }
  at=$(git -C "$REPO" rev-parse main); [ "$at" = "$commit" ] || { WHY="main in the repository on A is at $at, not the landed commit $commit"; return 1; }
  git -C "$REPO" merge-base --is-ancestor "row/$ok" main 2> /dev/null || git -C "$REPO" diff --quiet "row/$ok" main -- README ok.txt \
    || { WHY="the landed commit $commit does not carry the branch row/$ok"; return 1; }
  speaks_b || return 1
  read_on_b "$ok" landed "$commit" || return 1
  # the branch with the planted key: stopped before the push, named on its row; the remote is where it was
  land "$key" || return 1
  [ "$(field "$LANDED" reads)" = "stopped by the scan" ] || { WHY="the landing of row/$key (a planted key) does not read stopped by the scan: $(first "$LANDED")"; return 1; }
  hits=$(field "$LANDED" hits); [[ "$hits" == *"settings.txt (a key shape)"* ]] || { WHY="the stopped row $key does not name settings.txt and the key shape: $(first "$LANDED")"; return 1; }
  [ -z "$(field "$LANDED" commit)" ] || { WHY="the stopped row $key keeps a commit: $(first "$LANDED")"; return 1; }
  at=$(git --git-dir="$REMOTE" rev-parse main 2> /dev/null); [ "$at" = "$commit" ] || { WHY="after the stopped landing of row/$key the check's remote holds main at ${at:-nothing}, not $commit"; return 1; }
  # the branch that cannot merge: handed back with the files of the conflict named
  land "$clash" || return 1
  [ "$(field "$LANDED" reads)" = "handed back" ] || { WHY="the landing of row/$clash (it clashes with row/$ok) does not read handed back: $(first "$LANDED")"; return 1; }
  files=$(field "$LANDED" files); [[ "$files" == *'"README"'* ]] || { WHY="the handed-back row $clash does not name README as the file of the conflict: $(first "$LANDED")"; return 1; }
  at=$(git --git-dir="$REMOTE" rev-parse main 2> /dev/null); [ "$at" = "$commit" ] || { WHY="after the handed-back landing of row/$clash the check's remote holds main at ${at:-nothing}, not $commit"; return 1; }
  [ -n "$M1_HOST_B" ] || { WHY="the landing ran with two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  WHY="builder $NAME, person ${BUILDER:0:12}; row/$ok landed at ${commit:0:12} ($scan) and read landed on A and on B ($M1_HOST_B); row/$key stopped: $hits; row/$clash handed back: $(field "$LANDED" why), files $files"
}

WHY=""
if land_check; then echo "land inside: green, when the builder handed in row/<id>; the landing merged it, the scan ran before the push with 0 hits, the check's remote holds the commit and the row reads landed with that commit on A and on B; a branch with a planted key was stopped before the push and named on the row; a branch that could not merge was handed back with its files named ($WHY)"; exit 0; else echo "land inside: red, ${WHY:-no answer}"; exit 1; fi
