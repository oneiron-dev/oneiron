#!/usr/bin/env bash
# list_index.sh: HOOK START AND A NOTE LIST TAKE THE SAME TIME IN A VAULT OF 3,000 NOTES AS IN ONE OF 30 (row
# hole-list-index; M2-29 of the batch read of M2: hook start met its call count, but notes.list read every note row, three
# lists of 16 at each start, so the start grew with the vault).
#   [M1_PROGRAM=<oneiron>] [M2_LIST_SMALL=30] [M2_LIST_LARGE=3000] [M2_LIST_RUNS=5] bash tools/m2/list_index.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as M1's grader builds it. Its OWN vault on this machine
# (tools/m1/lib.sh), its host started with the seats' side of the door (tools/m2/seat.sh). The Owner makes a person with a
# key of its own and a room, and writes SMALL notes of the kinds plan, decision, result and observation in turn. Then, as
# the person, with its key folder and the seats' door alone, each timed RUNS times (the median): `hook start --query <six
# words>` and `call notes.list` with count 16 and order edited. The Owner writes notes up to LARGE and both are timed
# again; the list must give 16 notes, the newest version first. One line: "list_index: green (...)" when each time
# with LARGE notes is under twice its time with SMALL and under 1.5 s; else "list_index: red (<what was not met>)". The
# four times and the load are in the line either way. Its host is stopped. --keep leaves the vault's folder. Exit 0
# green, 1 red, 2 usage.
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
SMALL=${M2_LIST_SMALL:-30}
LARGE=${M2_LIST_LARGE:-3000}
RUNS=${M2_LIST_RUNS:-5}
T=$(mktemp -d /tmp/m2-list-index.XXXXXX)
cleanup() { m1_cleanup; }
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
M2_KIND='{"kind":"@KIND@","name":"@NAME@","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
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
  local call; call="m2-list-index-enrol-$(basename "$T")"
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

QUERY=""
# write_notes <from> <to>: the Owner writes the notes numbered from..to-1 at his side of the door (one connection, a call a
# line), of the kinds plan, decision, result and observation in turn; the query's words on standard output
write_notes() {
  python3 -I -c '
import json, random, socket, sys
lo, n, door, place, note = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3], json.loads(sys.argv[4]), sys.argv[5]
kinds = ["plan", "decision", "result", "observation"]
r = random.Random(20261207)
syll = ["ba", "ke", "mi", "to", "ru", "sa", "ne", "ho", "li", "du", "fa", "ge", "pi", "zo", "wu", "ja", "ve", "qi", "xo", "yu"]
vocab = sorted({"".join(r.choice(syll) for _ in range(4)) for _ in range(900)})[:600]
query = [vocab[i] for i in (7, 107, 207, 307, 407, 507)]
if n > lo:
    s = socket.socket(socket.AF_UNIX); s.connect(door); f = s.makefile("rw")
    for i in range(lo, n):
        w = [r.choice(vocab) for _ in range(17)]
        args = json.loads(note.replace("@TITLE@", " ".join(w[:3]) + " %d" % i).replace("@TEXT@", " ".join(w[3:])))
        args["kind"] = kinds[i % 4]
        f.write(json.dumps({"jsonrpc": "2.0", "id": i, "method": "call", "params": {"verb": "notes.create", "place": place, "args": args}}) + "\n"); f.flush()
        a = json.loads(f.readline())
        if a.get("result", {}).get("answer") != "done":
            e = a.get("error", {}); print("note %d: %s %s" % (i, e.get("message", ""), json.dumps(e.get("data", a))[-400:]), file=sys.stderr); sys.exit(1)
print(" ".join(query))' "$1" "$2" "$T/a.keys/door" "$PLACE" "$M1_NOTE"
}

# start_at <door> <out>: one `hook start` of the person at that door
start_at() {
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$1" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" --as "$KA" hook start --query "$QUERY" --place "$PLACE" --room "$ROOM" ) > "$2" 2> "$2.err"
}
LIST_ARGS='{"kind":null,"tag":null,"about":null,"count":16,"order":"edited"}'
# list_at <out>: one notes.list of the person, count 16 and order edited, at the seats' door
list_at() {
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" --as "$KA" call notes.list --place "$PLACE" "$LIST_ARGS" ) > "$1" 2> "$1.err"
}
# median <ms...>
median() { printf '%s\n' "$@" | sort -n | sed -n "$(( ($# + 1) / 2 ))p"; }
# measure <name>: HOOK_MS and LIST_MS, the median wall times of RUNS starts and RUNS lists at the seats' door
HOOK_MS=""; LIST_MS=""
measure() {
  local name=$1 i t0 t1; local hooks=() lists=()
  for i in $(seq 1 "$RUNS"); do
    t0=$(date +%s%N); start_at "$T/a.seat" "$T/$name.hook.$i"; t1=$(date +%s%N)
    grep -q . "$T/$name.hook.$i.err" && { WHY="hook start with the $name notes said: $(first "$T/$name.hook.$i.err")"; return 1; }
    hooks+=( $(( (t1 - t0) / 1000000 )) )
    t0=$(date +%s%N); list_at "$T/$name.list.$i"; t1=$(date +%s%N)
    [ -s "$T/$name.list.$i" ] || { WHY="notes.list with the $name notes answered nothing: $(first "$T/$name.list.$i.err")"; return 1; }
    lists+=( $(( (t1 - t0) / 1000000 )) )
  done
  HOOK_MS=$(median "${hooks[@]}"); LIST_MS=$(median "${lists[@]}")
}
# listed <file>: "ok" when the list gives 16 notes, the newest version first
listed() {
  python3 -I -c '
import json, sys
raw = open(sys.argv[1]).read()
a = json.loads(raw)
items = a.get("output", a) if isinstance(a, dict) else a
if isinstance(items, dict): items = items.get("output", [])
if len(items) != 16: print("%d notes, not 16: %s" % (len(items), raw[:200])); sys.exit(0)
times = [n.get("edited", 0) for n in items]
if times != sorted(times, reverse=True): print("not the newest version first: %s" % times); sys.exit(0)
print("ok")' "$1" 2>&1
}
ms() { printf '%d.%03d s' $(( $1 / 1000 )) $(( $1 % 1000 )); }

list_index() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  local k; for k in plan decision result; do
    ask "notes.kind.register of the kind $k" "$T/kind.$k" oa call notes.kind.register --place "$PLACE" "$(fill "$M2_KIND" KIND "$k" NAME "${k^}")" || return 1
    [ "$(jget "$T/kind.$k" answer)" = done ] || { WHY="notes.kind.register of the kind $k did not answer done: $(first "$T/kind.$k")"; return 1; }
  done
  QUERY=$(write_notes 0 "$SMALL" 2> "$T/notes.err") && [ -n "$QUERY" ] || { WHY="the Owner's $SMALL notes were not written: $(first "$T/notes.err")"; return 1; }
  local load0; load0=$(cut -d' ' -f1 /proc/loadavg)
  measure small || return 1
  local hs=$HOOK_MS ls=$LIST_MS
  local w0 w1; w0=$(date +%s)
  write_notes "$SMALL" "$LARGE" > /dev/null 2> "$T/notes.err" || { WHY="the Owner's notes up to $LARGE were not written: $(first "$T/notes.err")"; return 1; }
  w1=$(date +%s)
  measure large || return 1
  local hl=$HOOK_MS ll=$LIST_MS
  local said; said=$(listed "$T/large.list.1")
  [ "$said" = ok ] || { WHY="notes.list with count 16 and order edited at $LARGE notes: $said"; return 1; }
  grep -q '^- note ' "$T/large.hook.1" || { WHY="hook start with $LARGE notes recalled no note: $(first "$T/large.hook.1" "$T/large.hook.1.err")"; return 1; }
  local load1 cpus; load1=$(cut -d' ' -f1 /proc/loadavg); cpus=$(nproc)
  local numbers="hook start $(ms "$hs") at $SMALL notes and $(ms "$hl") at $LARGE; notes.list count 16 order edited $(ms "$ls") at $SMALL and $(ms "$ll") at $LARGE (medians of $RUNS; the notes took $(( w1 - w0 )) s to write); load $load0 before and $load1 after on $cpus processors"
  local reds=""
  [ "$hl" -lt $(( 2 * hs )) ] && [ "$hl" -lt 1500 ] || reds="hook start at $LARGE notes is not under twice its time at $SMALL and under 1.5 s"
  [ "$ll" -lt $(( 2 * ls )) ] && [ "$ll" -lt 1500 ] || reds="${reds:+$reds; }notes.list at $LARGE notes is not under twice its time at $SMALL and under 1.5 s"
  if [ -n "$reds" ]; then WHY="$reds: $numbers"; return 1; fi
  WHY="each time at $LARGE notes is under twice its time at $SMALL and under 1.5 s: $numbers"
}

WHY=""
if list_index; then echo "list_index: green ($WHY)"; exit 0; else echo "list_index: red (${WHY:-no answer})"; exit 1; fi
