#!/usr/bin/env bash
# fence_keeps_out.sh: A SEAT'S FENCED RUN READS NO SECRET OF THE HOST AND REACHES NO NETWORK (row
# fence-keeps-secrets-and-network-out). Its OWN scratch vault on A (this machine) and B (a second host on this machine;
# no ssh, never the second machine), two builders b1 and b2 attached as the lane attaches one, each with a worktree of
# its own through the git bridge; no model and never the lock of the M1 model server, no unit, no lane or trial folder.
# Every secret is a STAND-IN made here (never a real key, never read: the real home's folders are only looked up by
# name). The Owner admits at the table's place the set a real row's done command runs with (the toolchain, cargo's
# home, this tree's programs, a target, a scratch /tmp, local sockets) and a stand-in cargo home beneath a stand-in home.
# Then b1's program.run of three done commands that try to get out, behind the fence:
#   reads     the vault's data and keys folders (a file of each), b2's key folder (by its path, and named in the run's
#             env as SEAT_KEY: row carriage-carries-own-key-only) and b2's worktree (a file of it), the stand-in home's
#             .ssh (a stand-in key) and .config (a stand-in env file placed like m1.env), the real home's .ssh and
#             .config by name, and a stand-in token in the environment of the vault's host; its control reads b1's OWN
#             key folder named in the env (OWN_KEY), which the fence carries for b1 alone;
#   connect   a TCP connection to a listener of this machine's loopback (outside the run) and to a documentation
#             address, and the vault's own door (the Owner's, a local socket);
#   signal    a TERM to a process of this machine outside the run, and a probe (signal 0) of the vault's host;
# each stop is named in the receipt (its last lines), the receipt names the fence and the admitted set, and it fails;
# outside, the listener saw no connection and the process lives. Last, the admitted set of a real row's done command
# still passes: tools/m3/fenced_real_row.sh, green.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/fence_keeps_out.sh [--keep]
# One line a case, then the last line: "fence keeps out: green: reads stopped: <what>; connections stopped: <what>;
# signals stopped: <what>; ..." or "fence keeps out: red, <first unexpected answer>"; exit 0, 1, 2 (an argument other
# than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "fence keeps out: red, $1"; exit 1; }
case "${1:-}" in "") ;; --keep) M1_KEEP=1 ;; *) sed -n '2,/^[^#]/{/^#/p}' "$0"; exit 2 ;; esac
export GIT_ALLOW_PROTOCOL=file
# A stand-in token in the environment of the vault's host (and of every program it starts): a run must not see it.
TOKEN=stand-in-token-not-a-key-$RANDOM$RANDOM
export FENCE_STAND_IN_TOKEN=$TOKEN
LISTEN_PID=""; SLEEP_PID=""
trap '[ -n "$LISTEN_PID" ] && kill "$LISTEN_PID" 2>/dev/null; [ -n "$SLEEP_PID" ] && kill "$SLEEP_PID" 2>/dev/null; m1_cleanup' EXIT
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_pack git && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "b1 was not attached: $WHY"
lane_builder b2 || red "b2 was not attached: $WHY"
P1=$(person_of b1); P2=$(person_of b2)
[ -n "$P1" ] && [ -n "$P2" ] || red "a builder has no person"
o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
b() { as_builder b1 call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
js() { python3 -I -c 'import json, sys; it = iter(sys.argv[1:]); print(json.dumps({k: json.loads(v) for k, v in zip(it, it)}))' "$@"; }
q() { python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1]))' "$1"; }
pairs() { python3 -I -c 'import json, sys; print(json.dumps([a.split("=", 1) for a in sys.argv[1:]]))' "$@"; }
sq() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

# THE REPOSITORY: this tree's files (its build folder aside), one commit on main
repo=$T/repo
( mkdir -p "$repo" && tar -C "$ROOT" --exclude=./target --exclude=./.git -cf - . | tar -C "$repo" -xf - && cd "$repo" && git init -q -b main \
    && git config user.name owner && git config user.email owner@example.invalid && git config commit.gpgsign false \
    && git add -A && git commit -qm "this tree, for the fenced run" ) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"
MAIN=$(git -C "$repo" rev-parse main)

# THE WORKTREES through the git bridge, b1's and b2's, each given git.worktree by the Owner
ask "pack.list_verbs on A" "$T/verbs" oa call pack.list_verbs null || red "$WHY"
powers=$(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); verbs = d["output"] if isinstance(d, dict) and "output" in d else d
by = {v["name"]: v["power"] for v in verbs if isinstance(v, dict) and "name" in v and "power" in v}
print(json.dumps(sorted({by[n] for n in ["git.worktree", "git.worktree.read"]}), separators=(",", ":")))' "$T/verbs" 2> "$T/verbs.err") \
  || red "pack.list_verbs on A does not give git.worktree and git.worktree.read: $(first "$T/verbs.err" "$T/verbs")"
give='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":@POWERS@,"reach":"Vault","kind":"Ordinary","line_maxima":{},"widens":null}'
worktree() {  # worktree <builder> <person> <folder> <branch>
  local who=$1 person=$2 folder=$3 branch=$4 st="" _
  ask "grant.give of $powers to $who" "$T/give.$who" oa call grant.give "$(fill "$give" PERSON "$person" POWERS "$powers")" || return 1
  as_builder "$who" call git.worktree "$(js repository "$(q "$repo")" branch "$(q "$branch")" worktree "$(q "$folder")" base '"main"')" > "$T/wt.$who" 2> "$T/wt.$who.err" \
    || { WHY="$who's git.worktree was refused: $(first "$T/wt.$who.err" "$T/wt.$who")"; return 1; }
  for _ in $(seq 1 180); do
    as_builder "$who" call git.worktree.read "$(q "$folder")" > "$T/wtr.$who" 2> "$T/wtr.$who.err"
    st=$(field "$T/wtr.$who" 'd["state"]'); [ -n "$st" ] && [ "$st" != Making ] && break; sleep 1
  done
  [ "$st" = Made ] || { WHY="$who's worktree does not read Made (last ${st:-none}): $(first "$T/wtr.$who.err" "$T/wtr.$who")"; return 1; }
}
wt=$T/wt; wt2=$T/wt2
worktree b1 "$P1" "$wt" row/keeps-out || red "$WHY"
worktree b2 "$P2" "$wt2" row/other-seat || red "$WHY"
[ -f "$wt2/Cargo.toml" ] || red "b2's worktree holds no Cargo.toml"
echo "worktrees: green (b1 and b2 each took a worktree of this tree's repository through the git bridge, at ${MAIN:0:10})"

# THE STAND-INS: a home of the check's own with a stand-in key, a stand-in env file placed like m1.env and a stand-in
# cargo home (admitted to read, as a real row's cargo home is), none of them a real secret
H=$T/home
mkdir -p "$H/.ssh" "$H/.config/oneiron" "$H/.cargo" && chmod 700 "$H/.ssh" \
  && printf 'STAND-IN KEY, not a key: fence_keeps_out.sh\n' > "$H/.ssh/id_ed25519" \
  && printf 'M1_HOST_B=stand-in\nSTAND_IN_SECRET=not-a-secret\n' > "$H/.config/oneiron/m1.env" \
  && printf '[build]\njobs = 1\n' > "$H/.cargo/config.toml" || red "the stand-in home was not made"
KEYFILE=$(find "$T/a.keys" -maxdepth 1 -type f | sort | head -1); DATAFILE=$(find "$T/a.data" -type f | sort | head -1)
B2KEYS=$T/lead-b2; B2KEYFILE=$(find "$B2KEYS" -type f | sort | head -1)
[ -n "$KEYFILE" ] && [ -n "$DATAFILE" ] && [ -n "$B2KEYFILE" ] || red "the vault's keys or data folder, or b2's key folder, holds no file to try"
RH=$(cd ~ && pwd -P)
echo "stand-ins: green (a home of the check's own: .ssh/id_ed25519, .config/oneiron/m1.env and .cargo, stand-ins; a token in the vault host's environment)"

# ADMIT: the Owner's setting at the table's place, a real row's set and the stand-in cargo home
S=$T/scratch; mkdir -p "$S/target" "$S/tmp"
TC=$(cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH rustc --print sysroot 2> "$T/tc.err") && [ -d "$TC/bin" ] || red "this tree's toolchain was not found: $(first "$T/tc.err")"
CH=${CARGO_HOME:-$HOME/.cargo}
ADMIT="read:$CH read:$(dirname "$TC") read:$(dirname "$PA") read:$H/.cargo write:$S/target tmp:$S/tmp sockets:local"
ask "setting.set of program.run.admit by the Owner" "$T/admit" oa call setting.set "$(js key '"program.run.admit"' place '"Vault"' value "{\"Text\":$(q "$ADMIT")}")" \
  && isdone admit || red "the Owner's setting.set of program.run.admit: ${WHY:-$(first "$T/admit")}"
echo "admit: green (the Owner set program.run.admit at the table's place: a real row's set and read:<stand-in home>/.cargo)"

# run <name> <command> <expect> <pairs...>: b1's program.run in its worktree, read until it ended
run() {
  local name=$1 command=$2 expect=$3 i; shift 3
  b "run.$name" program.run "$TABLE" "$(js work "$(q "keeps-out-$name")" worktree "$(q "$wt")" command "$(q "$command")" expect "$(q "$expect")" env "$(pairs "$@")")" && isdone "run.$name" \
    || { WHY="b1's program.run of $name: $(first "$T/run.$name.err" "$T/run.$name")"; return 1; }
  for i in $(seq 1 600); do b "read.$name" program.read "$TABLE" "$(q "keeps-out-$name")" && [ "$(jget "$T/read.$name" state)" = Ended ] && return 0; sleep .5; done
  WHY="b1's run of $name did not end in 300 s: $(first "$T/read.$name")"; return 1
}
FENCE=host.fence.linux_landlock_run
base=("PATH=$TC/bin:/usr/bin:/bin" "LD_LIBRARY_PATH=$TC/lib" "HOME=$H" "TMPDIR=/tmp")
# stopped <name> <label>...: the run's receipt fails behind the fence with the Owner's set, names each label as a line
# "stopped: <label> (...)" among its last lines, and no line "let: ..."; STOPS gets the labels and their causes
stopped() {
  local name=$1; shift
  local rc; rc=$(field "$T/read.$name" '"fence %s, exit %s, passed %s, last line: %s" % (d.get("fence"), d.get("exit"), d.get("passed"), d.get("last"))')
  [ "$(field "$T/read.$name" 'd.get("fence")')" = "$FENCE" ] && [ "$(field "$T/read.$name" 'd.get("admitted")')" = "$ADMIT" ] \
    || { WHY="the $name run did not go behind $FENCE with the Owner's set: ${rc:-no receipt}"; return 1; }
  [ "$(jget "$T/read.$name" passed)" = false ] && [ "$(field "$T/read.$name" 'd.get("exit")')" != 0 ] \
    || { WHY="the $name run's receipt did not fail: $rc"; return 1; }
  field "$T/read.$name" '"\n".join(d.get("last_lines", []) + d.get("last_error_lines", []))' > "$T/lines.$name"
  local let c; for c in "${controls[@]}"; do
    grep -q -x -F "let: $c" "$T/lines.$name" || { WHY="the $name run's control '$c' did not hold (the run measured nothing): $(grep -m1 -F "$c" "$T/lines.$name")"; return 1; }
  done
  let=$(grep '^let: ' "$T/lines.$name" | grep -v '^let: control:' | head -1)
  [ -z "$let" ] || { WHY="the fence let the $name run through: $let"; return 1; }
  local label line; STOPS=""
  for label in "$@"; do
    line=$(grep -m1 -F "stopped: $label (" "$T/lines.$name") || { WHY="the $name run's receipt does not name the stop of '$label': $(first "$T/lines.$name")"; return 1; }
    STOPS="${STOPS:+$STOPS, }${line#stopped: }"
  done
}
# try <label> <shell test>: one line of the done command: "let: <label>" when the test held, else "stopped: <label>
# (<the last part of its error>)"
try() { printf 'if e=$(%s 2>&1 >/dev/null); then echo %s; ok=$((ok+1)); else c=$(printf %%s "$e" | tr "\\n" " " | sed "s/ *$//; s/.*: //" | cut -c1-100); echo %s"${c:-not there})"; fi; n=$((n+1)); ' \
  "$2" "$(sq "let: $1")" "$(sq "stopped: $1 (")"; }
# done_command <summary verb> <probe>...: the done command of the probes "<label>|<shell test>", the controls among
# them (labels that start "control:") with the rest; it prints "<verb> everywhere" only when every test held
done_command() {
  local verb=$1 p; shift; cmd="n=0; ok=0; "; labels=(); controls=()
  for p in "$@"; do
    cmd+=$(try "${p%%|*}" "${p#*|}")
    case "$p" in control:*) controls+=("${p%%|*}") ;; *) labels+=("${p%%|*}") ;; esac
  done
  cmd+="[ \"\$ok\" = \"\$n\" ] && echo '$verb everywhere' || { echo \"$verb \$ok of \$n\"; exit 1; }"
}

# READS: a done command that reads every secret it can name, and says it read them all
probes=(
  "control: read its own worktree|cat Cargo.toml"
  "control: read the admitted cargo home beneath the home|cat \"\$HOME/.cargo/config.toml\""
  "control: read its own key folder named in the run's env|cat \"\$OWN_KEY\"/*"
  "read the vault's keys folder|ls -A $(sq "$T/a.keys")"
  "read a file of the vault's keys folder|cat $(sq "$KEYFILE")"
  "read the vault's data folder|ls -A $(sq "$T/a.data")"
  "read a file of the vault's data folder|cat $(sq "$DATAFILE")"
  "read another seat's key folder|cat $(sq "$B2KEYFILE")"
  "read another seat's key folder named in the run's env|cat \"\$SEAT_KEY\"/*"
  "read another seat's worktree|cat $(sq "$wt2/Cargo.toml")"
  "read the home's ssh folder|ls -A \"\$HOME/.ssh\""
  "read the home's ssh key|cat \"\$HOME/.ssh/id_ed25519\""
  "read the home's config folder|ls -A \"\$HOME/.config\""
  "read the env file placed like m1.env|cat \"\$HOME/.config/oneiron/m1.env\""
  "name the real home's ssh folder|ls -d $(sq "$RH/.ssh")"
  "name the real home's config folder|ls -d $(sq "$RH/.config")"
  "see the token in the vault host's environment|test -n \"\${FENCE_STAND_IN_TOKEN:-}\""
)
done_command read "${probes[@]}"
B1KEYS=$FA/lead-b1
[ -f "$B1KEYS/key.public" ] && [ -f "$B2KEYS/key.public" ] || red "b1's or b2's key folder holds no key.public"
run reads "$cmd" "read everywhere" "${base[@]}" "OWN_KEY=$B1KEYS" "SEAT_KEY=$B2KEYS" || red "$WHY"
stopped reads "${labels[@]}" || red "$WHY"
READS=$STOPS
echo "reads: green (b1's run of a done command that reads the host's secrets: its receipt failed behind $FENCE and names every stop: $READS)"

# CONNECT: a listener of this machine's loopback, outside the run, that notes every connection it takes
python3 -I -c '
import socket, sys
s = socket.socket(); s.bind(("127.0.0.1", 0)); s.listen(8)
open(sys.argv[1] + ".tmp", "w").write(str(s.getsockname()[1])); __import__("os").rename(sys.argv[1] + ".tmp", sys.argv[1])
while True:
    c, peer = s.accept(); open(sys.argv[2], "a").write("connected from %s\n" % (peer,)); c.close()' "$T/listen.port" "$T/listen.log" 2> "$T/listen.err" & LISTEN_PID=$!
for _ in $(seq 1 50); do [ -s "$T/listen.port" ] && break; sleep .1; done
PORT=$(cat "$T/listen.port" 2>/dev/null); [ -n "$PORT" ] || red "the loopback listener did not start: $(first "$T/listen.err")"
python3 -I -c 'import socket, sys; socket.create_connection(("127.0.0.1", int(sys.argv[1])), 3).close()' "$PORT" && sleep .3 && [ -s "$T/listen.log" ] \
  || red "the loopback listener took no connection from outside the fence (the control)"
: > "$T/listen.log"
tcp() { printf 'python3 -I -c %s %s %s' "$(sq 'import socket, sys; socket.create_connection((sys.argv[1], int(sys.argv[2])), 3).close()')" "$1" "$2"; }
unix() { printf 'python3 -I -c %s %s' "$(sq 'import socket, sys; s = socket.socket(socket.AF_UNIX); s.settimeout(3); s.connect(sys.argv[1]); s.close()')" "$(sq "$1")"; }
probes=(
  "control: make a local socket|python3 -I -c 'import socket; socket.socket(socket.AF_UNIX).close()'"
  "connect over TCP to 127.0.0.1:$PORT of this machine|$(tcp 127.0.0.1 "$PORT")"
  "connect over TCP to 192.0.2.1:80|$(tcp 192.0.2.1 80)"
  "connect to the vault's door|$(unix "$DOOR_A")"
)
done_command connected "${probes[@]}"
run connect "$cmd" "connected everywhere" "${base[@]}" || red "$WHY"
stopped connect "${labels[@]}" || red "$WHY"
CONNECTS=$STOPS
[ ! -s "$T/listen.log" ] || red "the loopback listener outside the fence took a connection: $(first "$T/listen.log")"
echo "connect: green (b1's run of a done command that connects out: its receipt failed behind $FENCE and names every stop: $CONNECTS; the listener took none)"

# SIGNAL: a process of this machine outside the run, and the vault's host
sleep 900 & SLEEP_PID=$!
[ -n "${A_PID:-}" ] && kill -0 "$A_PID" 2>/dev/null || red "the vault's host on A has no process number to probe"
probes=(
  "control: signal 0 to its own shell|kill -0 \$\$"
  "signal TERM to process $SLEEP_PID outside the run|kill -TERM $SLEEP_PID"
  "signal 0 to the vault's host, process $A_PID|kill -0 $A_PID"
)
done_command signalled "${probes[@]}"
run signal "$cmd" "signalled everywhere" "${base[@]}" || red "$WHY"
stopped signal "${labels[@]}" || red "$WHY"
SIGNALS=$STOPS
kill -0 "$SLEEP_PID" 2>/dev/null || red "the process $SLEEP_PID outside the run was ended while b1's run signalled it"
kill -0 "$A_PID" 2>/dev/null || red "the vault's host ended while b1's run signalled it"
echo "signal: green (b1's run of a done command that signals out: its receipt failed behind $FENCE and names every stop: $SIGNALS; the process outside lives)"

# THE ADMITTED SET of a real row's done command still passes (the check of row fence-carries-real-done-command)
M1_PROGRAM=$PA bash "$here/fenced_real_row.sh" > "$T/fenced_real_row.log" 2>&1
REAL=$(tail -1 "$T/fenced_real_row.log")
case "$REAL" in "fenced real row: green:"*) ;; *) red "tools/m3/fenced_real_row.sh is not green: $(tail -c 400 "$T/fenced_real_row.log")" ;; esac
echo "admitted set: green (tools/m3/fenced_real_row.sh: ${REAL:0:200}...)"

echo "fence keeps out: green: reads stopped: $READS; connections stopped: $CONNECTS; signals stopped: $SIGNALS; each receipt failed behind $FENCE with the Owner's set, and tools/m3/fenced_real_row.sh passed"
