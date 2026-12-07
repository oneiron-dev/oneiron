#!/usr/bin/env bash
# hook_start_time.sh: THE START HOOK ANSWERS IN ABOUT A SECOND AND DOES NOT SLOW AS THE VAULT GROWS (row hole-hook-start;
# hole 2 of ja-ocr's first real turn: `hook start` took 37.1 s on an empty vault, 16 notes.find, the room, the asks and the
# post each a call of its own through the keyed door).
#   [M1_PROGRAM=<oneiron>] [M2_HOOK_NOTES=2000] [M2_HOOK_RUNS=3] bash tools/m2/hook_start_time.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as M1's grader builds it (host-node, then the program of
# hosts/home). Its own vault on this machine (tools/m1/lib.sh), its host started with the seats' side of the door
# (tools/m2/seat.sh). The Owner makes a person with a key of its own (an agent, the role member) and a room, and adds the
# person. Then, as the person, with its key folder and the seats' door alone: `hook start --query <six words>` on the EMPTY
# vault, RUNS times at the seats' door (the wall time is the median) and once more through a socket that passes every line
# on and counts the requests (the count of door calls: every line the hook sends, a challenge as much as a call). The
# Owner then writes NOTES notes, each of 17 words drawn from 600 (each word of the query stands in about 1 note of 40),
# and the same start is timed and counted again; it must recall notes now. One line:
# "hook start: green: ..." when (a) the count of door calls is the same on both vaults and at most 3, (b) the time with
# the notes is at most 1.5 times the empty one, (c) the empty time is under 2 s; on a host whose load is over its processor
# count (c) is printed as NOT MEASURED UNDER LOAD with the load, and the line says green on (a) and (b) alone. Else
# "hook start: red: <what was not met>". Both times, both counts and the load are in the line either way. Its host is
# stopped. --keep leaves the vault's folder. Exit 0 green, 1 red, 2 usage.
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
M1_HOST_B=""   # one machine: the check is of the hook and the host that answers it
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
NOTES=${M2_HOOK_NOTES:-2000}
RUNS=${M2_HOOK_RUNS:-3}
T=$(mktemp -d /tmp/m2-hook-time.XXXXXX)
COUNTER_PID=""
cleanup() { [ -n "$COUNTER_PID" ] && kill "$COUNTER_PID" 2>/dev/null; m1_cleanup; }
trap cleanup EXIT

# build: M1_PROGRAM, the program of this tree (as tools/m2/idle.sh builds it), when none is named
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# ---- the person, made by the Owner (as tools/m2/step4.sh makes it, on one machine)
M2_INVITE='{"kind":"Agent","label":"wren","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
BUILDER=""; KA=""; ROOM=""
make_person() {
  ask "people.invite of an agent" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite answered no invitation: $(first "$T/inv")"; return 1; }
  BUILDER=$(jget "$T/inv.json" person) || { WHY="people.invite answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to the person" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the person did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the person for this machine" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$BUILDER" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the person did not answer done: $(first "$T/named")"; return 1; }
  KA=$T/person
  ask "\`key new <folder> --person <person>\`" "$T/key" oa key new "$KA" --person "$BUILDER" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-hook-time-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the person's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the person's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "scope.make_room" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the person" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the person did not answer done: $(first "$T/add")"; return 1; }
}

# counter: a socket at $T/a.counted that passes every line on to the seats' door and its answer back, and appends one line
# to $T/requests for each request line a caller sent
counter() {
  python3 -I -c '
import socket, sys, threading
at, door, log = sys.argv[1:4]
s = socket.socket(socket.AF_UNIX); s.bind(at); s.listen(64)
def serve(c):
    d = socket.socket(socket.AF_UNIX); d.connect(door)
    def back():
        while (b := d.recv(1 << 16)): c.sendall(b)
        c.close()
    threading.Thread(target=back, daemon=True).start()
    while (b := c.recv(1 << 16)):
        with open(log, "a") as f: f.write("request\n" * b.count(b"\n"))
        d.sendall(b)
    d.shutdown(socket.SHUT_WR)
while True:
    c, _ = s.accept()
    threading.Thread(target=serve, args=(c,), daemon=True).start()' "$T/a.counted" "$T/a.seat" "$T/requests" 2> "$T/counter.err" & COUNTER_PID=$!
  local i; for i in $(seq 1 50); do [ -S "$T/a.counted" ] && return 0; sleep 0.1; done
  WHY="the counting socket did not open: $(first "$T/counter.err")"; return 1
}

QUERY=""
# write_notes <n>: the Owner writes n notes at his side of the door (one connection, a call a line); the query's words on
# standard output
write_notes() {
  python3 -I -c '
import json, random, socket, sys
n, door, place, note = int(sys.argv[1]), sys.argv[2], json.loads(sys.argv[3]), sys.argv[4]
r = random.Random(20261207)
syll = ["ba", "ke", "mi", "to", "ru", "sa", "ne", "ho", "li", "du", "fa", "ge", "pi", "zo", "wu", "ja", "ve", "qi", "xo", "yu"]
vocab = sorted({"".join(r.choice(syll) for _ in range(4)) for _ in range(900)})[:600]
query = [vocab[i] for i in (7, 107, 207, 307, 407, 507)]
if n:
    s = socket.socket(socket.AF_UNIX); s.connect(door); f = s.makefile("rw")
    for i in range(n):
        w = [r.choice(vocab) for _ in range(17)]
        args = json.loads(note.replace("@TITLE@", " ".join(w[:3])).replace("@TEXT@", " ".join(w[3:])))
        f.write(json.dumps({"jsonrpc": "2.0", "id": i, "method": "call", "params": {"verb": "notes.create", "place": place, "args": args}}) + "\n"); f.flush()
        a = json.loads(f.readline())
        if a.get("result", {}).get("answer") != "done":
            print("note %d: %s" % (i, json.dumps(a)[:300]), file=sys.stderr); sys.exit(1)
print(" ".join(query))' "$1" "$T/a.keys/door" "$PLACE" "$M1_NOTE"
}

# start_at <door> <out>: one `hook start` of the person at that door
start_at() {
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$1" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" --as "$KA" hook start --query "$QUERY" --place "$PLACE" --room "$ROOM" ) > "$2" 2> "$2.err"
}
# measure <name>: SECS, the median wall time of RUNS starts at the seats' door; CALLS, the requests of one more start
SECS=""; CALLS=""
measure() {
  local name=$1 i t0 t1; local times=()
  for i in $(seq 1 "$RUNS"); do
    t0=$(date +%s%N); start_at "$T/a.seat" "$T/$name.$i"; t1=$(date +%s%N)
    grep -q . "$T/$name.$i.err" && { WHY="hook start on the $name vault said: $(first "$T/$name.$i.err")"; return 1; }
    times+=( $(( (t1 - t0) / 1000000 )) )
  done
  SECS=$(printf '%s\n' "${times[@]}" | sort -n | sed -n "$(( (RUNS + 1) / 2 ))p")
  : > "$T/requests"
  start_at "$T/a.counted" "$T/$name.counted"
  grep -q . "$T/$name.counted.err" && { WHY="hook start on the $name vault, through the counting socket, said: $(first "$T/$name.counted.err")"; return 1; }
  CALLS=$(wc -l < "$T/requests")
}
ms() { printf '%d.%03d s' $(( $1 / 1000 )) $(( $1 % 1000 )); }

hook_time() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  counter || return 1
  QUERY=$(write_notes 0) && [ -n "$QUERY" ] || { WHY="the query's words were not drawn"; return 1; }
  local load0; load0=$(cut -d' ' -f1 /proc/loadavg)
  measure empty || return 1
  local e_ms=$SECS e_calls=$CALLS
  grep -q '^- note ' "$T/empty.1" && { WHY="hook start on the empty vault recalled a note: $(first "$T/empty.1")"; return 1; }
  local w0 w1; w0=$(date +%s)
  write_notes "$NOTES" > /dev/null 2> "$T/notes.err" || { WHY="the Owner's $NOTES notes were not written: $(first "$T/notes.err")"; return 1; }
  w1=$(date +%s)
  measure full || return 1
  local f_ms=$SECS f_calls=$CALLS
  local recalled; recalled=$(grep -c '^- note ' "$T/full.1")
  [ "$recalled" -ge 1 ] || { WHY="hook start with $NOTES notes recalled no note for words that stand in them: $(first "$T/full.1" "$T/full.1.err")"; return 1; }
  local load1 cpus; load1=$(cut -d' ' -f1 /proc/loadavg); cpus=$(nproc)
  local numbers="door calls $e_calls on the empty vault and $f_calls with $NOTES notes; wall time $(ms "$e_ms") empty and $(ms "$f_ms") with $NOTES notes (median of $RUNS, $recalled notes recalled; the notes took $(( w1 - w0 )) s to write); load $load0 before and $load1 after on $cpus processors"
  local reds=""
  [ "$e_calls" = "$f_calls" ] && [ "$e_calls" -le 3 ] || reds="(a) the count of door calls is not the same on both vaults and at most 3"
  [ $(( f_ms * 10 )) -le $(( e_ms * 15 )) ] || reds="${reds:+$reds; }(b) the time with $NOTES notes is over 1.5 times the empty one"
  local c="(c) the empty time is under 2 s"
  if python3 -I -c 'import sys; sys.exit(0 if max(float(sys.argv[1]), float(sys.argv[2])) > int(sys.argv[3]) else 1)' "$load0" "$load1" "$cpus"; then
    c="(c) NOT MEASURED UNDER LOAD (load $load0 to $load1 on $cpus processors; the empty start took $(ms "$e_ms") there)"
  elif [ "$e_ms" -ge 2000 ]; then
    reds="${reds:+$reds; }(c) the empty time is not under 2 s"
  fi
  if [ -n "$reds" ]; then WHY="$reds: $numbers"; return 1; fi
  WHY="(a) the same count of door calls on both vaults, at most 3; (b) the time with $NOTES notes is at most 1.5 times the empty one; $c: $numbers"
}

WHY=""
if hook_time; then echo "hook start: green: $WHY"; exit 0; else echo "hook start: red: ${WHY:-no answer}"; exit 1; fi
