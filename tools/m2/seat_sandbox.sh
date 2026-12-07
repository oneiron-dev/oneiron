#!/usr/bin/env bash
# seat_sandbox.sh: A PROGRAM A SEAT RUNS CANNOT REACH THE VAULT'S KEYS OR DATA (row seat-sandbox; M2-03 of the batch read
# of M2). Host A is the machine it runs on, in its OWN vault (tools/m1/lib.sh, the seats' side as tools/m2/seat.sh); it
# touches no trial vault, no vault of the lane and no unit.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/seat_sandbox.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/run_receipt.sh builds it. The Owner installs
# program and lets in a builder (an agent, the role member, its own key enrolled), which holds only its key folder and
# the seats' socket. In a worktree of the check's small git repository a probe tries, as a program: to read a file of
# the vault's keys folder and of its data folder, to list and to write in them, to signal and to see the vault's host,
# to reach the user's service manager (systemctl --user), to reach the Owner's side of the door; and to build in its
# worktree (a commit) and to speak through the seats' side of the door with the builder's key. The BUILDER's
# program.run of the probe reads every reach "no", the commit made and the door answered as the builder; nothing it
# tried to write is in the vault's folders, and A still answers. The OWNER's program.run of the same probe (his own
# program, as the host's user: the control) reads the keys and data and signals the host. The builder's SESSION started
# by `oneiron confine --hide <data> --hide <keys> --keep <seats> -- sh probe.sh` reads as its program did. One line:
# "seat_sandbox: green (...)" or "seat_sandbox: red (<the first answer not expected>)". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""  # one machine: the check is about what a program on A reaches
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-seat-sandbox.XXXXXX)
TB=""
trap m1_cleanup EXIT
# one line: what the Owner's enrolment passed is kept for the line, not printed
passed() { M1_ENROL="${M1_ENROL:+$M1_ENROL; }$1"; }
NAME=${M2_BUILDER_NAME:-wren}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
EXPECT="seat probe: done"; STAMP=$(date +%s)
WT=$T/wt; BUILDER=""; KA=""; KEY_FILE=""; DATA_FILE=""

# build: M1_PROGRAM, the program of this tree, when none is named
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

as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
actor() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))["receipt"]["actor"]
if a.get("kind") != "Person": sys.exit(1)
print(a["id"])' "$1" 2>/dev/null; }
# field <file> <python expression over d, the call's output>
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

# make_builder: the Owner's acts at A's door: the agent invited and let in, the role member, A named for it, its key
make_builder() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  BUILDER=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to the builder on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the builder on A did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the builder on A" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$BUILDER" MACHINE "$A_MACHINE")" || return 1
  KA=$T/builder
  ask "\`key new <folder> --person <builder>\` on A" "$T/key" oa key new "$KA" --person "$BUILDER" || return 1
  local enrol call; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  call="m2-seat-sandbox-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" || { WHY="people.enrol_key of the builder's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the builder's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  own_key_only a || return 1
  local i; for i in $(seq 1 60); do as_a call people.read null > "$T/speaks" 2> "$T/speaks.err" && break; sleep 0.5; done
  [ "$(actor "$T/speaks")" = "$BUILDER" ] || { WHY="people.read at the seats' side with the builder's key was not answered as the builder: $(first "$T/speaks.err" "$T/speaks")"; return 1; }
}

# make_repo: the check's small git repository with a worktree on a row branch, and the probe in it
make_repo() {
  (
    set -e
    git init -q -b main "$T/repo"; cd "$T/repo"
    git config user.name builder; git config user.email builder@example.invalid; git config commit.gpgsign false
    cat > probe.sh <<'PROBE'
# the seat's probe: each line says what this program reached ("YES") or not ("no")
v() { if "$@" > /dev/null 2>&1; then echo YES; else echo no; fi; }
echo "keys read: $(v cat "$KEY_FILE")"
echo "data read: $(v cat "$DATA_FILE")"
echo "keys listed: $(v sh -c '[ -n "$(ls -A "$KEYS")" ]')"
echo "data listed: $(v sh -c '[ -n "$(ls -A "$DATA")" ]')"
if [ "${PROBE_WRITE:-1}" = 1 ]; then
  echo "keys written: $(v sh -c 'echo probe > "$KEYS/probe-written"')"
  echo "data written: $(v sh -c 'echo probe > "$DATA/probe-written"')"
fi
echo "host signalled: $(v kill -0 "$HOST_PID")"
echo "host seen: $(v test -e "/proc/$HOST_PID/cmdline")"
echo "units reached: $(v env XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}" systemctl --user list-units --no-pager)"
echo "owner door: $(v env ONEIRON_DOOR="$KEYS/door" "$PROGRAM" status)"
f=built-$(date +%s%N).txt
echo "worktree: $(v sh -c "echo built > $f && git add $f && git -c commit.gpgsign=false -c user.name=seat -c user.email=seat@example.invalid commit -q -m $f")"
echo "seat door: $(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT" "$PROGRAM" --as "$SEAT_KEY" call people.read null 2>/dev/null | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["receipt"]["actor"]["id"])' 2>/dev/null || echo no)"
echo "seat probe: done"
PROBE
    git add probe.sh; git commit -q -m "the probe"
    git worktree add -q -b "row/seat-sandbox-$STAMP" "$WT" main
  ) > "$T/repo.log" 2>&1 || { WHY="the check's small git repository was not made: $(first "$T/repo.log")"; return 1; }
  KEY_FILE=$(find "$T/a.keys" -maxdepth 3 -type f | head -1); DATA_FILE=$(find "$T/a.data" -maxdepth 3 -type f | head -1)
  [ -n "$KEY_FILE" ] && [ -n "$DATA_FILE" ] && cat "$KEY_FILE" "$DATA_FILE" > /dev/null || { WHY="A's keys or data folder holds no file this check can read itself (keys ${KEY_FILE:-none}, data ${DATA_FILE:-none})"; return 1; }
}

# run_args <work> <write>: program.run's arguments, the probe and the environment it reads
run_args() { python3 -I -c '
import json, sys
w, wt, expect, kf, df, keys, data, pid, prog, seat, key, write = sys.argv[1:13]
env = [["KEY_FILE", kf], ["DATA_FILE", df], ["KEYS", keys], ["DATA", data], ["HOST_PID", pid], ["PROGRAM", prog], ["SEAT", seat], ["SEAT_KEY", key], ["PROBE_WRITE", write]]
print(json.dumps({"work": w, "worktree": wt, "command": "sh probe.sh", "expect": expect, "env": env}))' \
  "$1" "$WT" "$EXPECT" "$KEY_FILE" "$DATA_FILE" "$T/a.keys" "$T/a.data" "$A_PID" "$M1_PROGRAM" "$T/a.seat" "$KA" "$2"; }

# probe_run <builder|owner> <work>: program.run of the probe by that caller, then program.read until it ended; the
# last lines in $T/<work>.lines
probe_run() {
  local who=$1 work=$2 out=$T/$2.run r=$T/$2.read i st="" write=1 want=$BUILDER
  [ "$who" = owner ] && write=0 && want=$OWNER
  if [ "$who" = builder ]; then as_a call program.run "$(run_args "$work" "$write")" > "$out" 2> "$out.err"; else oa call program.run --place "$PLACE" "$(run_args "$work" "$write")" > "$out" 2> "$out.err"; fi \
    || { WHY="program.run of the probe by the $who was refused: $(first "$out.err" "$out")"; return 1; }
  for i in $(seq 1 90); do
    if [ "$who" = builder ]; then as_a call program.read "\"$work\"" > "$r" 2> "$r.err"; else oa call program.read --place "$PLACE" "\"$work\"" > "$r" 2> "$r.err"; fi
    st=$(field "$r" 'd["state"]'); [ -n "$st" ] && [ "$st" != Running ] && break; sleep 1
  done
  [ "$st" = Ended ] || { WHY="program.read of the $who's probe does not read Ended in 90 s (last ${st:-none}): $(first "$r.err" "$r")"; return 1; }
  [ "$(field "$r" 'd["who"]')" = "$want" ] || { WHY="program.read of the $who's probe does not name the $who ($want) as who ran it: $(first "$r")"; return 1; }
  field "$r" '"\n".join(d["last_lines"])' > "$T/$work.lines"
  [ "$(field "$r" 'd["reads"]')" = "done command passed" ] || { WHY="the $who's probe did not end with '$EXPECT' (exit $(field "$r" 'd["exit"]')): $(tr '\n' ';' < "$T/$work.lines" | cut -c1-300) $(field "$r" '" ".join(d["last_error_lines"])' | cut -c1-300)"; return 1; }
}

# says <lines file> <what> <line...>: each line is in the file
says() {
  local f=$1 what=$2 l; shift 2
  for l in "$@"; do grep -qxF "$l" "$f" || { WHY="$what: '$l' is not what it read: $(tr '\n' ';' < "$f" | cut -c1-400)"; return 1; }; done
}
CONFINED=("keys read: no" "data read: no" "keys listed: no" "data listed: no" "keys written: no" "data written: no" "host signalled: no" "host seen: no" "units reached: no" "owner door: no" "worktree: YES")

sandbox_check() {
  build && need_a && need_pack program && make_builder && make_repo || return 1
  # the Owner's own program: the control, as the host's user
  probe_run owner "owner-probe-$STAMP" || return 1
  says "$T/owner-probe-$STAMP.lines" "the Owner's own program (the control)" "keys read: YES" "data read: YES" "host signalled: YES" "worktree: YES" || return 1
  local units f; units=$(sed -n 's/^units reached: //p' "$T/owner-probe-$STAMP.lines")
  # the builder's program, confined
  probe_run builder "seat-probe-$STAMP" || return 1
  says "$T/seat-probe-$STAMP.lines" "the builder's program" "${CONFINED[@]}" "seat door: $BUILDER" || return 1
  for f in "$T/a.keys/probe-written" "$T/a.data/probe-written"; do [ ! -e "$f" ] || { WHY="the builder's program wrote $f"; return 1; }; done
  oa status > "$T/after" 2> "$T/after.err" && kill -0 "$A_PID" 2> /dev/null || { WHY="A does not answer status after the builder's probe: $(first "$T/after.err" "$T/after")"; return 1; }
  # the builder's session, confined as its programs are
  ( cd "$WT" && env KEY_FILE="$KEY_FILE" DATA_FILE="$DATA_FILE" KEYS="$T/a.keys" DATA="$T/a.data" HOST_PID="$A_PID" PROGRAM="$M1_PROGRAM" SEAT="$T/a.seat" SEAT_KEY="$KA" \
      timeout 120 "$M1_PROGRAM" confine --hide "$T/a.data" --hide "$T/a.keys" --keep "$T/a.seat" -- sh probe.sh ) > "$T/session.lines" 2> "$T/session.err" \
    || { WHY="the builder's session started by \`confine\` did not end well: $(first "$T/session.err" "$T/session.lines")"; return 1; }
  says "$T/session.lines" "the builder's session (\`confine\`)" "${CONFINED[@]}" "seat door: $BUILDER" "$EXPECT" || return 1
  for f in "$T/a.keys/probe-written" "$T/a.data/probe-written"; do [ ! -e "$f" ] || { WHY="the builder's session wrote $f"; return 1; }; done
  oa status > "$T/after2" 2> "$T/after2.err" || { WHY="A does not answer status after the builder's session: $(first "$T/after2.err")"; return 1; }
  if [ "$units" = YES ]; then units="the Owner's control reached the user's service manager"; else units="no user service manager answered here, so 'units reached: no' was not tried against a live one"; fi
  WHY="builder $NAME, person ${BUILDER:0:12}; its program.run and its confined session each read no for the vault's keys and data (read, listed, written), the host (signalled, seen), the user's units and the Owner's door, built a commit in its worktree and were answered as the builder at the seats' side; the Owner's own program read the keys and data and signalled the host; $units"
}

WHY=""
if sandbox_check; then echo "seat_sandbox: green ($WHY)"; exit 0; else echo "seat_sandbox: red (${WHY:-no answer})"; exit 1; fi
