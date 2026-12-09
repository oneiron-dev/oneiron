#!/usr/bin/env bash
# run_beside.sh: M2 BESIDE, "a builder's program runs beside the host's loop and the door answers while it runs" (row
# m2-run-beside), on two of our machines. A is this machine; B is reached by ssh at M1_HOST_B (unset: a second host on
# this machine, and the check stays red), as in tools/m1. It runs alone, in its own vault on A and on B by
# tools/m1/lib.sh, prints one line, stops its hosts, touches no trial vault and compiles nothing of ours.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/run_beside.sh [--keep]
# The Owner makes the vault and joins B, and makes a builder as tools/m2/run.sh does. The check makes a small git
# repository with a worktree on each machine and four small programs. As the builder, on A and then on B:
# (1) nap.sh sleeps 20 seconds; while it runs, `status` and memory.read_row at that machine's door each answer in under
#     2000 ms (measured on that machine), a note written there meanwhile is found on the other machine, and program.read
#     still reads Running after all of that; then the run ends 'done command passed' with 20 seconds or more;
# (2) door.sh asks the door of its own machine (`status`) and ends with that answer (the vault's id) in its last lines;
# (3) two runs of pair.sh are started together: each waits for the other's mark, so both pass only if both ran at once;
# (4) slow.sh runs, the host is killed (KILL), the program's process group goes with it, and after the host starts
#     again the run reads Cut and 'cut', never 'done command passed'.
# "beside green: ..." or "beside red: <first unexpected answer>"; exit 0, 1, 2; --keep keeps.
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
T=$(mktemp -d /tmp/m2-run-beside.XXXXXX)
trap m1_cleanup EXIT

# ---- THE ARGUMENT TEXTS, as tools/m2/run.sh has them; the program is handed its own machine's door and program.
NAME=${M2_BUILDER_NAME:-wren}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
RUN_ARGS='{"work":"@WORK@","worktree":"@WORKTREE@","command":"@COMMAND@","expect":"@EXPECT@","env":[["ONEIRON_DOOR","@DOOR@"],["M2_PROGRAM","@PROGRAM@"]]}'
EXPECTED="beside check: the program ended as it should"
NAP=20
STAMP=$(date +%s)
BUILDER=""; KA=""; KB=""; READ_OUT=""; READ_JSON=""; READ_STATE=""; SEED=""; SLOWEST=0; COUNT=0

# as_a / as_b <args...>: the program, in a session that holds only the builder's key folder and the path of the seats'
# side of the door (tools/m2/seat.sh): a call there is carried only when the builder's own key proves it
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
as_b() {
  local q; q=$(printf '%q ' "$@")
  on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat timeout ${M1_CALL_SECS:-60} $TB/o --as $KB $q"
}
as_side() { local side=$1; shift; if [ "$side" = a ]; then as_a "$@"; else as_b "$@"; fi; }
# on_side <a|b> <shell line>: run on that machine
on_side() { if [ "$1" = a ]; then bash -c "$2"; else on_b "$2"; fi; }
wt_of() { [ "$1" = a ] && echo "$T/wt-row" || echo "$TB/wt-row"; }
# door_of <a|b>: the door the builder's program is handed on that machine: the seats' side, as the builder itself
door_of() { [ "$1" = a ] && echo "$T/a.seat" || echo "$TB/b.seat"; }
program_of() { [ "$1" = a ] && echo "$M1_PROGRAM" || echo "$TB/o"; }
# actor <file>: the id of the person the printed answer's receipt names as its actor
actor() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))["receipt"]["actor"]
if a.get("kind") != "Person": sys.exit(1)
print(a["id"])' "$1" 2>/dev/null; }
# has_in_lines <json> <text>: one of the run's last lines holds that text
has_in_lines() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
sys.exit(0 if any(sys.argv[2] in line for line in d.get("last_lines", [])) else 1)' "$1" "$2" 2>/dev/null; }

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

# make_repos: a small git repository of the check's own on A ($T/repo) and on B ($TB/repo), each with a worktree at
# <repo>/../wt-row on the branch row/m2-run-beside-check; the maker script is copied to B and run there through on_b
make_repos() {
  cat > "$T/make-repo.sh" <<'EOF'
#!/usr/bin/env bash
set -eu; repo=$1; wt=$2; nap=$3
expected="beside check: the program ended as it should"
mkdir -p "$repo"; git init -q "$repo"
# nap.sh: marks its start, sleeps, prints the expected line
{ printf '%s\n' 'echo started > nap.started' "sleep $nap"; printf 'echo "%s"\n' "$expected"; } > "$repo/nap.sh"
# door.sh: asks the door of its own machine, and prints the expected line only after that call answered
{ printf '%s\n' '"$M2_PROGRAM" status || exit 1'; printf 'echo "%s"\n' "$expected"; } > "$repo/door.sh"
# pair.sh <me> <other>: marks its start, waits at most 20 s for the other's mark, and passes only if it came
{ printf '%s\n' 'echo up > "pair.$1"; i=0' 'while [ ! -e "pair.$2" ] && [ "$i" -lt 200 ]; do sleep 0.1; i=$((i + 1)); done' '[ -e "pair.$2" ] || { echo "the other program ($2) never started while $1 ran"; exit 1; }' 'echo "$1 met $2"'; printf 'echo "%s"\n' "$expected"; } > "$repo/pair.sh"
{ printf '%s\n' 'echo $$ > slow.pid' 'sleep 120'; printf 'echo "%s"\n' "$expected"; } > "$repo/slow.sh"
git -C "$repo" add nap.sh door.sh pair.sh slow.sh && git -C "$repo" -c user.name=builder -c user.email=builder@example.invalid commit -q -m "the check programs" && git -C "$repo" worktree add -q -b row/m2-run-beside-check "$wt"
EOF
  bash "$T/make-repo.sh" "$T/repo" "$T/wt-row" "$NAP" > "$T/repo-a.log" 2>&1 || { WHY="the small git repository and its worktree on A ($T/repo, branch row/m2-run-beside-check) were not made: $(first "$T/repo-a.log")"; return 1; }
  if [ -n "$M1_HOST_B" ]; then scp -q -o BatchMode=yes "$T/make-repo.sh" "$M1_HOST_B:$TB/make-repo.sh" 2> "$T/repo-b-copy.err" || { WHY="the maker of the small git repository does not copy to B: $(first "$T/repo-b-copy.err")"; return 1; }; else cp -a "$T/make-repo.sh" "$TB/make-repo.sh"; fi
  on_b "bash $TB/make-repo.sh $TB/repo $TB/wt-row $NAP" > "$T/repo-b.log" 2>&1 || { WHY="the small git repository and its worktree on B ($TB/repo, branch row/m2-run-beside-check) were not made: $(first "$T/repo-b.log")"; return 1; }
}

# start_run <a|b> <work> <command>: program.run as the builder in that machine's worktree; done at once, that work
# Running, as the builder
start_run() {
  local side=$1 work=$2 cmdline=$3 out=$T/$2.run who args wt; wt=$(wt_of "$1")
  args=$(fill "$RUN_ARGS" WORK "$work" WORKTREE "$wt" COMMAND "$cmdline" EXPECT "$EXPECTED" DOOR "$(door_of "$side")" PROGRAM "$(program_of "$side")")
  as_side "$side" call program.run "$args" > "$out" 2> "$out.err" || { WHY="program.run of $work on ${side^^} ($cmdline in $wt) was refused: $(first "$out.err" "$out")"; return 1; }
  [ "$(jget "$out" answer)" = done ] && unwrap < "$out" > "$out.json" && [ "$(jget "$out.json" work)" = "$work" ] && [ "$(jget "$out.json" state)" = Running ] || { WHY="program.run of $work on ${side^^} ($cmdline in $wt) did not answer done with that work Running: $(first "$out")"; return 1; }
  who=$(actor "$out"); [ "$who" = "$BUILDER" ] || { WHY="program.run of $work on ${side^^} was answered as ${who:-nobody}, not the builder $BUILDER: $(first "$out")"; return 1; }
}
# read_run <a|b> <work>: program.read as the builder, once; READ_OUT, READ_JSON and READ_STATE keep the answer
read_run() {
  local side=$1 work=$2 out=$T/$2.read
  as_side "$side" call program.read "\"$work\"" > "$out" 2> "$out.err"
  unwrap < "$out" > "$out.json" 2> /dev/null; READ_OUT=$out; READ_JSON=$out.json
  READ_STATE=$(jget "$out.json" state 2> /dev/null)
}
# wait_run <a|b> <work> <Ended|Cut>: program.read every second, at most 60 times, until the run leaves Running (Ended)
# or reads Cut. This is how a caller waits for the end of a run.
wait_run() {
  local side=$1 work=$2 want=$3 i state=""
  for i in $(seq 1 60); do
    read_run "$side" "$work"; state=$READ_STATE
    if [ "$want" = Cut ]; then [ "$state" = Cut ] && break; elif [ -n "$state" ] && [ "$state" != Running ]; then break; fi
    sleep 1
  done
  if [ "$want" = Cut ]; then [ "$state" = Cut ] || { WHY="program.read of $work on ${side^^} did not read Cut in 60 tries (last state ${state:-none}): $(first "$READ_OUT.err" "$READ_OUT")"; return 1; }; else [ -n "$state" ] && [ "$state" != Running ] || { WHY="program.read of $work on ${side^^} was still Running, or gave no state, after 60 tries: $(first "$READ_OUT.err" "$READ_OUT")"; return 1; }; fi
}
# passed_run <a|b> <work>: the run, in READ_JSON, ended with exit 0 and reads 'done command passed'
passed_run() {
  [ "$(jget "$READ_JSON" state)" = Ended ] && [ "$(jget "$READ_JSON" exit)" = 0 ] && [ "$(jget "$READ_JSON" reads)" = "done command passed" ] && [ "$(jget "$READ_JSON" who)" = "$BUILDER" ] \
    || { WHY="program.read of $2 on ${1^^} does not read Ended with exit 0 and 'done command passed', run by the builder: $(first "$READ_OUT")"; return 1; }
}
# wait_file <a|b> <path> <half seconds>: the file is there on that machine
wait_file() {
  local i; for i in $(seq 1 "$3"); do on_side "$1" "test -s $2" 2> /dev/null && return 0; sleep 0.5; done; return 1
}

# timed <a|b> <label> <out> <program args...>: the call at that machine's door, its wait measured ON that machine; red
# unless it answers with exit 0 in under 2000 ms
timed() {
  local side=$1 label=$2 out=$3; shift 3
  local rc="" ms="" t0 q
  if [ "$side" = a ]; then
    t0=$(date +%s%N); M1_CALL_SECS=30 oa "$@" > "$out" 2> "$out.err"; rc=$?; ms=$(( ($(date +%s%N) - t0) / 1000000 ))
  else
    q=$(printf '%q ' "$@")
    on_b "cd $TB && t0=\$(date +%s%N); ONEIRON_DOOR=$TB/b.keys/door timeout 30 $TB/o $q > $TB/timed.out 2> $TB/timed.err; rc=\$?; echo \$rc \$(( (\$(date +%s%N) - t0) / 1000000 )); cat $TB/timed.out; cat $TB/timed.err 1>&2" > "$out.raw" 2> "$out.err"
    read -r rc ms < "$out.raw"; tail -n +2 "$out.raw" > "$out"
  fi
  [[ "$ms" =~ ^[0-9]+$ ]] || { WHY="$label, while the program ran, gave no measured time: $(first "$out.err" "$out")"; return 1; }
  COUNT=$(( COUNT + 1 )); [ "$ms" -gt "$SLOWEST" ] && SLOWEST=$ms
  [ "$rc" = 0 ] || { WHY="$label, while the program ran, gave exit $rc in $ms ms: $(first "$out.err" "$out")"; return 1; }
  [ "$ms" -lt 2000 ] || { WHY="$label, while the program ran, took $ms ms, not under 2000: $(first "$out.err" "$out")"; return 1; }
}

# door_while <a|b>: (1) the door of that machine answers while a program that sleeps $NAP seconds runs there, and a
# row written there in that time reaches the other machine
door_while() {
  local side=$1 S=${1^^} work="beside-$1-nap-$STAMP" wt other row state secs; wt=$(wt_of "$1")
  [ "$side" = a ] && other=b || other=a
  start_run "$side" "$work" "sh nap.sh" || return 1
  # the program is started at the host's next turn
  wait_file "$side" "$wt/nap.started" 60 || { WHY="the sleeping program of $work was not started on $S in 30 s (no $wt/nap.started)"; return 1; }
  timed "$side" "\`status\` at $S's door" "$T/$side.t.status" status || return 1
  grep -q "$A_VAULT" "$T/$side.t.status" || { WHY="\`status\` at $S's door, while the program ran, does not show the vault $A_VAULT: $(first "$T/$side.t.status")"; return 1; }
  if [ "$side" = a ]; then timed a "memory.read_row at A's door" "$T/a.t.read" call memory.read_row --place "$PLACE" "$(entity_key "$SEED")" || return 1
  else timed b "memory.read_row at B's door" "$T/b.t.read" --as "$TB/ann" call memory.read_row --place "$PLACE" "$(entity_key "$SEED")" || return 1; fi
  jget "$T/$side.t.read" output > /dev/null || { WHY="memory.read_row at $S's door, while the program ran, answered no row: $(first "$T/$side.t.read")"; return 1; }
  # a row written on this machine in that time reaches the other machine before the program ends
  if [ "$side" = a ]; then a_note "While a program runs on A" "a rowanberry row written on A while the program ran" || return 1; row=$NOTE; found_on b rowanberry "$row" 12 || return 1
  else b_note "While a program runs on B" "a medlar row written on B while the program ran" || return 1; row=$NOTE; found_on a medlar "$row" 12 || return 1; fi
  read_run "$side" "$work"; state=$READ_STATE
  [ "$state" = Running ] || { WHY="program.read of $work on $S read ${state:-no state}, not Running, once the door calls were answered and the row written on $S was found on ${other^^}: they were not all answered while the program ran ($(first "$READ_OUT.err" "$READ_OUT"))"; return 1; }
  wait_run "$side" "$work" Ended || return 1; passed_run "$side" "$work" || return 1
  secs=$(jget "$READ_JSON" seconds); [[ "$secs" =~ ^[0-9]+$ ]] && [ "$secs" -ge "$NAP" ] || { WHY="program.read of $work on $S keeps ${secs:-no} seconds for a program that sleeps $NAP: $(first "$READ_OUT")"; return 1; }
}
# own_door <a|b>: (2) a program that itself asks the door of its own machine ends with that call's answer in its output
own_door() {
  local side=$1 work="beside-$1-door-$STAMP"
  start_run "$side" "$work" "sh door.sh" || return 1
  wait_run "$side" "$work" Ended || return 1; passed_run "$side" "$work" || return 1
  has_in_lines "$READ_JSON" "$A_VAULT" || { WHY="program.read of $work on ${side^^} (a program that asks \`status\` at its own machine's door) does not keep the door's answer, with the vault $A_VAULT, in its last lines: $(first "$READ_OUT")"; return 1; }
}
# two_at_once <a|b>: (3) two programs started together both end, and each saw the other's mark while it ran
two_at_once() {
  local side=$1 one="beside-$1-pair-one-$STAMP" two="beside-$1-pair-two-$STAMP"
  start_run "$side" "$one" "sh pair.sh one two" || return 1
  start_run "$side" "$two" "sh pair.sh two one" || return 1
  wait_run "$side" "$one" Ended || return 1; passed_run "$side" "$one" || return 1
  has_in_lines "$READ_JSON" "one met two" || { WHY="program.read of $one on ${side^^} does not keep 'one met two' in its last lines: $(first "$READ_OUT")"; return 1; }
  wait_run "$side" "$two" Ended || return 1; passed_run "$side" "$two" || return 1
  has_in_lines "$READ_JSON" "two met one" || { WHY="program.read of $two on ${side^^} does not keep 'two met one' in its last lines: $(first "$READ_OUT")"; return 1; }
}
# CUT_FINDER: the processes of the cut run's program on one machine, as that machine numbers them, one pid a line: the
# same finder as cut_finder of tools/m2/run.sh (row hole-run-beside-finder-names-program; q195, q190). The program writes
# its pid from inside its own pid namespace (behind the fence every program is 2 there, and 2 on the machine is another
# process): it is the process whose NSpid ends in that pid AND whose working folder is this run's worktree (the same
# folder, by device and inode), never one by NSpid alone; with its process group as the machine numbers it (never group
# 0) and every child of them. The first call keeps what it found in <seen> (pid, start time and group of each); every
# call names those again while they live, so what the kill left behind is still found once the process that wrote the
# pid is gone. Exit 1 when it cannot look. Run as: python3 -I -c "$CUT_FINDER" <pid> <worktree> <seen>.
CUT_FINDER='
import os, sys
want, wt, seen = sys.argv[1:4]
w = os.stat(wt)
procs = {}  # pid: (parent, group, start time, NSpid)
for p in os.listdir("/proc"):
    if not p.isdigit(): continue
    try:
        s = open(f"/proc/{p}/stat").read(); f = s[s.rindex(")") + 2:].split()
        ns = next((l.split()[1:] for l in open(f"/proc/{p}/status") if l.startswith("NSpid:")), [])
    except (OSError, ValueError): continue
    procs[int(p)] = (int(f[1]), int(f[2]), f[19], ns)
def in_worktree(p):
    try: c = os.stat(f"/proc/{p}/cwd")
    except OSError: return False
    return (c.st_dev, c.st_ino) == (w.st_dev, w.st_ino)
found = {p for p, (_, _, _, ns) in procs.items() if ns and ns[-1] == want and in_worktree(p)}
kept = []
if os.path.exists(seen): kept = [l.split() for l in open(seen) if l.strip()]
found |= {int(p) for p, start, _ in kept if int(p) in procs and procs[int(p)][2] == start}
groups = ({procs[p][1] for p in found} | {int(g) for _, _, g in kept}) - {0}
found |= {p for p, v in procs.items() if v[1] in groups}
while True:
    more = {p for p, v in procs.items() if v[0] in found} - found
    if not more: break
    found |= more
if not kept:
    with open(seen, "w") as o: o.writelines(f"{p} {procs[p][2]} {procs[p][1]}\n" for p in sorted(found))
for p in sorted(found): print(p)'
# cut_finder <a|b> <pid> <worktree> <seen>: CUT_FINDER on that machine (on B over ssh, the program handed as base64)
cut_finder() {
  if [ "$1" = a ]; then python3 -I -c "$CUT_FINDER" "$2" "$3" "$4"
  else on_b "python3 -I -c \"\$(echo $(printf '%s' "$CUT_FINDER" | base64 -w0) | base64 -d)\" $2 $3 $4"; fi
}
# cut_run <a|b>: (4) the host of that machine is killed (KILL) while slow.sh runs; the program's whole process group
# goes with it, and after the host starts again the run reads Cut and 'cut', never 'done command passed'. The program is
# looked for by CUT_FINDER, and it must be SEEN ALIVE by it before the kill: a finder that finds nothing proves nothing.
cut_run() {
  local side=$1 S=${1^^} work="beside-$1-cut-$STAMP" wt pid i spid="" pgid="" seen; wt=$(wt_of "$1")
  if [ "$side" = a ]; then seen=$T/cut-a.seen; else seen=$TB/cut-b.seen; fi
  start_run "$side" "$work" "sh slow.sh" || return 1
  wait_file "$side" "$wt/slow.pid" 60 || { WHY="the sleeping program of $work was not started on $S in 30 s (no $wt/slow.pid)"; return 1; }
  spid=$(on_side "$side" "tr -d ' \n' < $wt/slow.pid" 2> /dev/null)
  [[ "$spid" =~ ^[0-9]+$ ]] || { WHY="the sleeping program of $work on $S wrote no pid in $wt/slow.pid"; return 1; }
  cut_finder "$side" "$spid" "$wt" "$seen" > "$T/cut.alive" 2> "$T/cut.find.err" || { WHY="the program of the cut run $work could not be looked for on $S: $(first "$T/cut.find.err")"; return 1; }
  [ -s "$T/cut.alive" ] || { WHY="the program of the cut run $work was never found alive on $S before the kill: no process there whose NSpid ends in the pid it wrote ($spid) and whose working folder is its worktree $wt"; return 1; }
  pgid=$(on_side "$side" "cut -d' ' -f3 $seen | sort -u | tr '\n' ' '" 2> /dev/null); pgid=${pgid% }
  passed "the program of the cut run $work alive on $S before the kill, as the machine numbers it: pids $(first "$T/cut.alive"), process group $pgid"
  if [ "$side" = a ]; then
    pid=$A_PID; kill -KILL "$pid" 2> /dev/null || { WHY="host A (pid $pid) could not be killed to cut $work"; return 1; }
    wait "$pid" 2> /dev/null; A_PID=""
  else
    on_b "kill -KILL $B_PID" 2> /dev/null || { WHY="host B (pid $B_PID) could not be killed to cut $work"; return 1; }
    B_PID=""
  fi
  for i in $(seq 1 30); do cut_finder "$side" "$spid" "$wt" "$seen" > "$T/cut.left" 2> "$T/cut.find.err" && ! [ -s "$T/cut.left" ] && break; sleep 0.5; done
  cut_finder "$side" "$spid" "$wt" "$seen" > "$T/cut.left" 2> "$T/cut.find.err" || { WHY="the program of the cut run $work could not be looked for on $S after the kill: $(first "$T/cut.find.err")"; return 1; }
  [ -s "$T/cut.left" ] && { WHY="the program of the cut run $work (process group $pgid) is still alive 15 s after host $S was killed: $(first "$T/cut.left")"; return 1; }
  if [ "$side" = a ]; then start_a --peer "$B_MACHINE=$(peer_door_of_b)" || return 1; else start_b --peer "$A_MACHINE=$(peer_door_of_a)" || return 1; fi
  wait_run "$side" "$work" Cut || return 1
  [ "$(jget "$READ_JSON" reads)" = cut ] || { WHY="program.read of the cut run $work on $S, after $S started again, does not read 'cut': $(first "$READ_OUT")"; return 1; }
}
beside_check() {
  need_a && need_pack notes && need_pack program && need_b || return 1
  make_builder || return 1; make_repos || return 1; speaks_b || return 1
  # the row the memory read reads, on both machines before a program runs
  a_note "Orchard" "the quince tree was grafted in march and set fruit in june" || return 1; SEED=$NOTE
  found_on b quince "$SEED" 30 || return 1
  local side
  for side in a b; do door_while "$side" || return 1; own_door "$side" || return 1; two_at_once "$side" || return 1; done
  cut_run b || return 1
  cut_run a || return 1
  [ -n "$M1_HOST_B" ] || { WHY="the programs ran beside two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  WHY="builder $NAME, person ${BUILDER:0:12}; B is $M1_HOST_B; $COUNT door calls (status and memory.read_row on each machine) while a program that sleeps $NAP s ran, the slowest in $SLOWEST ms, each measured on its own machine; work ids beside-{a,b}-{nap,door,pair-one,pair-two,cut}-$STAMP"
}

WHY=""
if beside_check; then echo "beside green: on A and on B the door answered within 2 seconds while a program ran, a row written meanwhile reached the other machine, a program that asked its own door ended, two programs ran at once, a run cut by a kill reads cut ($WHY)"; exit 0; else echo "beside red: ${WHY:-no answer}"; exit 1; fi
