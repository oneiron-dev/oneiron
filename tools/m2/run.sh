#!/usr/bin/env bash
# run.sh: M2 RUN, "a builder asks the Engine to run a command in its own worktree" (row m2-run), on two of our
# machines. A is this machine; B is reached by ssh at M1_HOST_B (unset: a second host on this machine, and the check
# stays red), as in tools/m1. It runs alone, in its own vault on A and on B by tools/m1/lib.sh, prints one line, stops
# its hosts, and compiles nothing of ours.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/run.sh [--keep]
# The Owner makes the vault and joins B, and makes a builder as in step 1 (an agent let in, the role member, both
# machines named for it, its own key enrolled and copied to B); a member holds program.run and program.read. The
# check makes a small git repository on each machine, a worktree on row/m2-run-check, and three small programs (one
# prints its CARGO_BUILD_JOBS and RUST_TEST_THREADS and the expected line, one a line that differs, one sleeps). As
# the builder on A and on B it runs the first two by program.run and reads each back by program.read (who, what and
# where, exit, seconds, last lines, how it reads); then the sleeping run on A is cut by a hard stop of A, which takes
# the program with it, and after A starts again reads as cut. "run green: ..." or "run red: <first unexpected
# answer>"; exit 0, 1, 2; --keep keeps.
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
T=$(mktemp -d /tmp/m2-run.XXXXXX)
trap m1_cleanup EXIT

# ---- THE ARGUMENT TEXTS, from the forms of step 1 and of the pack program (its preset gives a member both verbs). @X@ is
# replaced before the call. A row whose check is red only because a text is not the real form mends it here.
NAME=${M2_BUILDER_NAME:-wren}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
RUN_ARGS='{"work":"@WORK@","worktree":"@WORKTREE@","command":"@COMMAND@","expect":"@EXPECT@","env":[["CARGO_BUILD_JOBS","3"],["RUST_TEST_THREADS","2"]]}'
RUN_PLACE_FLAGS=()  # no --place is given unless a call is refused for want of one; it is then set here, spliced in below
EXPECTED="the done command's line: 7 of 7 green"; WRONG="the done command's line: 6 of 7 green"
STAMP=$(date +%s)
BUILDER=""; KA=""; KB=""; READ_OUT=""; READ_JSON=""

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
# rcheck <json> line <line>: that line is in last_lines; rcheck <json> diff <key>: print that field of differs
rcheck() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
if sys.argv[2] == "line": sys.exit(0 if sys.argv[3] in d.get("last_lines", []) else 1)
v = (d.get("differs") or {}).get(sys.argv[3])
if v is None: sys.exit(1)
print(v if isinstance(v, str) else json.dumps(v))' "$1" "$2" "$3" 2>/dev/null; }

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
# <repo>/../wt-row on the branch row/m2-run-check; the maker script is copied to B and run there through on_b
make_repos() {
  cat > "$T/make-repo.sh" <<'EOF'
#!/usr/bin/env bash
set -eu; repo=$1; wt=$2
expected="the done command's line: 7 of 7 green"; wrong="the done command's line: 6 of 7 green"
mkdir -p "$repo"; git init -q "$repo"
{ printf '%s\n' 'echo "jobs=$CARGO_BUILD_JOBS threads=$RUST_TEST_THREADS"'; printf '%s\n' 'echo building'; printf 'echo "%s"\n' "$expected"; } > "$repo/pass.sh"
printf 'echo "%s"\n' "$wrong" > "$repo/fail.sh"
{ printf '%s\n' 'echo $$ > slow.pid' 'sleep 120'; printf 'echo "%s"\n' "$expected"; } > "$repo/slow.sh"
git -C "$repo" add pass.sh fail.sh slow.sh && git -C "$repo" -c user.name=builder -c user.email=builder@example.invalid commit -q -m "the check programs" && git -C "$repo" worktree add -q -b row/m2-run-check "$wt"
EOF
  bash "$T/make-repo.sh" "$T/repo" "$T/wt-row" > "$T/repo-a.log" 2>&1 || { WHY="the small git repository and its worktree on A ($T/repo, branch row/m2-run-check) were not made: $(first "$T/repo-a.log")"; return 1; }
  if [ -n "$M1_HOST_B" ]; then scp -q -o BatchMode=yes "$T/make-repo.sh" "$M1_HOST_B:$TB/make-repo.sh" 2> "$T/repo-b-copy.err" || { WHY="the maker of the small git repository does not copy to B: $(first "$T/repo-b-copy.err")"; return 1; }; else cp -a "$T/make-repo.sh" "$TB/make-repo.sh"; fi
  on_b "bash $TB/make-repo.sh $TB/repo $TB/wt-row" > "$T/repo-b.log" 2>&1 || { WHY="the small git repository and its worktree on B ($TB/repo, branch row/m2-run-check) were not made: $(first "$T/repo-b.log")"; return 1; }
}

# start_run <a|b> <work> <worktree> <command>: program.run as the builder; done at once, that work Running, as the builder
start_run() {
  local side=$1 work=$2 wt=$3 cmdline=$4 out=$T/$2.run who args
  args=$(fill "$RUN_ARGS" WORK "$work" WORKTREE "$wt" COMMAND "$cmdline" EXPECT "$EXPECTED")
  if [ "$side" = a ]; then as_a call program.run "${RUN_PLACE_FLAGS[@]}" "$args" > "$out" 2> "$out.err"; else as_b call program.run "${RUN_PLACE_FLAGS[@]}" "$args" > "$out" 2> "$out.err"; fi || { WHY="program.run of $work on ${side^^} ($cmdline in $wt) was refused: $(first "$out.err" "$out")"; return 1; }
  [ "$(jget "$out" answer)" = done ] && unwrap < "$out" > "$out.json" && [ "$(jget "$out.json" work)" = "$work" ] && [ "$(jget "$out.json" state)" = Running ] || { WHY="program.run of $work on ${side^^} ($cmdline in $wt) did not answer done with that work Running: $(first "$out")"; return 1; }
  who=$(actor "$out"); [ "$who" = "$BUILDER" ] || { WHY="program.run of $work on ${side^^} was answered as ${who:-nobody}, not the builder $BUILDER: $(first "$out")"; return 1; }
}
# wait_run <a|b> <work> <Ended|Cut>: program.read as the builder every second, at most 60 s, until the run leaves Running
# (Ended) or reads Cut; READ_OUT and READ_JSON keep the last answer and its unwrapped output
wait_run() {
  local side=$1 work=$2 want=$3 out=$T/$2.read i state=""
  for i in $(seq 1 60); do
    if [ "$side" = a ]; then as_a call program.read "${RUN_PLACE_FLAGS[@]}" "\"$work\"" > "$out" 2> "$out.err"; else as_b call program.read "${RUN_PLACE_FLAGS[@]}" "\"$work\"" > "$out" 2> "$out.err"; fi
    unwrap < "$out" > "$out.json" 2> /dev/null; state=$(jget "$out.json" state 2> /dev/null)
    if [ "$want" = Cut ]; then [ "$state" = Cut ] && break; elif [ -n "$state" ] && [ "$state" != Running ]; then break; fi
    sleep 1
  done
  READ_OUT=$out; READ_JSON=$out.json
  if [ "$want" = Cut ]; then [ "$state" = Cut ] || { WHY="program.read of $work on ${side^^} did not read Cut in 60 s (last state ${state:-none}): $(first "$out.err" "$out")"; return 1; }; else [ -n "$state" ] && [ "$state" != Running ] || { WHY="program.read of $work on ${side^^} was still Running, or gave no state, after 60 s: $(first "$out.err" "$out")"; return 1; }; fi
}
# check_ended <a|b> <work> <machine> <worktree> <command> <pass|fail>: the kept run, in READ_JSON, as it was asked
check_ended() {
  local side=$1 work=$2 machine=$3 wt=$4 cmdline=$5 kind=$6 j=$READ_JSON
  local asked="program.read of $work on ${side^^} ($cmdline in $wt)"
  [ "$(jget "$j" work)" = "$work" ] && [ "$(jget "$j" state)" = Ended ] || { WHY="$asked does not read back that work Ended: $(first "$READ_OUT")"; return 1; }
  [ "$(jget "$j" who)" = "$BUILDER" ] && [ "$(jget "$j" machine)" = "$machine" ] && [ "$(jget "$j" worktree)" = "$wt" ] && [ "$(jget "$j" command)" = "$cmdline" ] || { WHY="$asked does not keep who ran what and where (who $BUILDER, machine $machine, that worktree and command): $(first "$READ_OUT")"; return 1; }
  [ "$(jget "$j" exit)" = 0 ] && [ -n "$(jget "$j" seconds)" ] || { WHY="$asked does not keep exit 0 and its seconds: $(first "$READ_OUT")"; return 1; }
  if [ "$kind" = pass ]; then
    rcheck "$j" line "$EXPECTED" && rcheck "$j" line "jobs=3 threads=2" || { WHY="$asked does not keep the expected line and 'jobs=3 threads=2' in its last lines: $(first "$READ_OUT")"; return 1; }
    [ "$(jget "$j" reads)" = "done command passed" ] || { WHY="$asked does not read 'done command passed': $(first "$READ_OUT")"; return 1; }
  else
    [ "$(jget "$j" reads)" = "did not print what it should" ] || { WHY="$asked does not read 'did not print what it should': $(first "$READ_OUT")"; return 1; }
    [ "$(rcheck "$j" diff line)" = 1 ] && [ "$(rcheck "$j" diff expected)" = "$EXPECTED" ] && [ "$(rcheck "$j" diff printed)" = "$WRONG" ] || { WHY="$asked does not give the first line that differs (line 1, expected '$EXPECTED', printed '$WRONG'): $(first "$READ_OUT")"; return 1; }
  fi
}
# one_run <a|b> <work> <machine> <worktree> <command> <pass|fail>
one_run() { start_run "$1" "$2" "$4" "$5" || return 1; wait_run "$1" "$2" Ended || return 1; check_ended "$@"; }
# cut_finder <pid> <worktree> <seen>: the processes of the cut run's program on this machine, as the machine numbers
# them, one pid a line (row hole-rehearsal-cut-run-red-on-head). The program writes its pid from inside its own pid
# namespace (behind the fence every program is 2 there, and 2 here is another process): it is the process whose NSpid
# ends in that pid AND whose working folder is this run's worktree (the same folder, by device and inode), never one
# by NSpid alone; with its process group as the machine numbers it (never group 0) and every child of them. The first
# call keeps what it found in <seen> (pid, start time and group of each); every call names those again while they live,
# so what the stop left behind is still found once the process that wrote the pid is gone. Exit 1 when it cannot look.
cut_finder() { python3 -I -c '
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
for p in sorted(found): print(p)' "$1" "$2" "$3"; }
# cut_run: the sleeping run on A, which writes its own pid first; host A is stopped hard (TERM, as a unit's stop),
# the program's whole process group goes with it, and after A starts again the run reads Cut and 'cut', never
# 'done command passed'
cut_run() {
  local work="run-a-cut-$STAMP" pid i spid="" pgid="" wt=$T/wt-row
  start_run a "$work" "$wt" "sh slow.sh" || return 1
  # the program is started at the host's next turn
  for i in $(seq 1 60); do [ -s "$wt/slow.pid" ] && break; sleep 0.5; done
  spid=$(tr -d ' \n' < "$wt/slow.pid" 2> /dev/null)
  [ -n "$spid" ] || { WHY="the sleeping program of $work was not started on A in 30 s (no pid in $wt/slow.pid)"; return 1; }
  # seen alive first, by the same finder that looks after the stop: a finder that finds nothing proves nothing
  cut_finder "$spid" "$wt" "$T/cut.seen" > "$T/cut.alive" 2> "$T/cut.find.err" || { WHY="the program of the cut run $work could not be looked for on A: $(first "$T/cut.find.err")"; return 1; }
  [ -s "$T/cut.alive" ] || { WHY="the program of the cut run $work was never found alive on A before the stop: no process here whose NSpid ends in the pid it wrote ($spid) and whose working folder is its worktree $wt"; return 1; }
  pgid=$(cut -d' ' -f3 "$T/cut.seen" | sort -u | tr '\n' ' '); pgid=${pgid% }
  passed "the program of the cut run $work alive on A before the stop, as the machine numbers it: pids $(first "$T/cut.alive"), process group $pgid"
  pid=$A_PID; kill -TERM "$pid" 2> /dev/null || { WHY="host A (pid $pid) could not be stopped with TERM to cut $work"; return 1; }
  for i in $(seq 1 40); do kill -0 "$pid" 2> /dev/null || break; sleep 0.5; done
  kill -0 "$pid" 2> /dev/null && kill -KILL "$pid" 2> /dev/null; wait "$pid" 2> /dev/null; A_PID=""
  for i in $(seq 1 20); do cut_finder "$spid" "$wt" "$T/cut.seen" > "$T/cut.left" 2> "$T/cut.find.err" && ! [ -s "$T/cut.left" ] && break; sleep 0.5; done
  cut_finder "$spid" "$wt" "$T/cut.seen" > "$T/cut.left" 2> "$T/cut.find.err" || { WHY="the program of the cut run $work could not be looked for on A after the stop: $(first "$T/cut.find.err")"; return 1; }
  [ -s "$T/cut.left" ] && { WHY="the program of the cut run $work (process group $pgid) is still alive 10 s after host A was stopped hard: $(first "$T/cut.left")"; return 1; }
  start_a --peer "$B_MACHINE=$(peer_door_of_b)" || return 1
  wait_run a "$work" Cut || return 1
  [ "$(jget "$READ_JSON" reads)" = cut ] || { WHY="program.read of the cut run $work on A, after A started again, does not read 'cut': $(first "$READ_OUT")"; return 1; }
}
run_check() {
  need_a && need_pack notes && need_pack program && need_b || return 1
  make_builder || return 1; make_repos || return 1
  one_run a "run-a-pass-$STAMP" "$A_MACHINE" "$T/wt-row" "sh pass.sh" pass || return 1
  one_run a "run-a-fail-$STAMP" "$A_MACHINE" "$T/wt-row" "sh fail.sh" fail || return 1
  speaks_b || return 1
  one_run b "run-b-pass-$STAMP" "$B_MACHINE" "$TB/wt-row" "sh pass.sh" pass || return 1
  one_run b "run-b-fail-$STAMP" "$B_MACHINE" "$TB/wt-row" "sh fail.sh" fail || return 1
  cut_run || return 1
  [ -n "$M1_HOST_B" ] || { WHY="the builder's programs ran on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  WHY="builder $NAME, person ${BUILDER:0:12}; work run-a-pass-$STAMP, run-a-fail-$STAMP, run-b-pass-$STAMP, run-b-fail-$STAMP and run-a-cut-$STAMP; B is $M1_HOST_B; CARGO_BUILD_JOBS=3 and RUST_TEST_THREADS=2 were in the passing program's output on both machines"
}

WHY=""
if run_check; then echo "run green: the builder's program ran in its worktree on A and on B, started by the Engine as the builder; each run is kept under its work id with its exit code, seconds and last lines; the passing program read 'done command passed', the other 'did not print what it should' with the line that differs, and a run cut by a stop read as cut ($WHY)"; exit 0; else echo "run red: ${WHY:-no answer}"; exit 1; fi
