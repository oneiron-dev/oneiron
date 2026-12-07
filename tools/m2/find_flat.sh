#!/usr/bin/env bash
# find_flat.sh: A FIND COSTS WHAT IT MATCHES, NOT THE WHOLE VAULT (row hole-find-grows; the third part of hole 2 of ja-ocr's
# first real turn: `hook start` runs 16 finds and must take about a second however large the vault is).
#   [M1_PROGRAM=<oneiron>] [M2_FIND_SMALL=2000] [M2_FIND_BIG=20000] [M2_FIND_RUNS=20] bash tools/m2/find_flat.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as M1's grader builds it (host-node, then the program of
# hosts/home). Its own vault on this machine (tools/m1/lib.sh), its host started with the seats' side of the door
# (tools/m2/seat.sh); the Owner makes a person with a key of its own (an agent, the role member) and a room, as
# hook_start_time.sh does. The Owner writes SMALL notes at his side of the door: 5 that hold the query's six words, and
# filler of 17 words drawn from 600 words none of which is a query word. Then, on one connection, RUNS times a many-word
# notes.find (the six words) and a one-word notes.find (the first word), each the median of RUNS calls, and one
# `hook start --query <six words>` of the person at the seats' door. The Owner writes filler up to BIG notes and the same
# is timed again. When the small fill's pace says the fill up to BIG would take over ten minutes, BIG is 10,000 and the
# line says so. Every find must give the same 5 notes at both sizes, and the hook must recall notes. One line:
# "find flat: green: ..." when each find at BIG takes at most twice its time at SMALL and hook start at BIG ends within
# 5 s; else "find flat: red: <what was not met>". The six numbers, the first (cold) call of each find and the fill times
# are in the line either way. Its host is stopped. --keep leaves the vault's folder. Exit 0 green, 1 red, 2 usage.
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
M1_HOST_B=""   # one machine: the check is of the find and the host that answers it
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
SMALL=${M2_FIND_SMALL:-2000}
BIG=${M2_FIND_BIG:-20000}
RUNS=${M2_FIND_RUNS:-20}
T=$(mktemp -d /tmp/m2-find-flat.XXXXXX)
trap m1_cleanup EXIT

# build: M1_PROGRAM, the program of this tree (as tools/m2/hook_start_time.sh builds it), when none is named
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

# ---- the person, made by the Owner (as tools/m2/hook_start_time.sh makes it)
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
  local call; call="m2-find-flat-enrol-$(basename "$T")"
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

# vault <words|fill|find> ...: the Owner at his side of the door, one connection, a call a line.
#   words: prints the six query words.  fill <from> <to>: writes the notes numbered from..to-1 (notes 0..4 hold the six
#   query words, every other note is filler; the same numbers give the same notes) and prints the seconds it took.
#   find <runs>: RUNS times a many-word and a one-word notes.find; prints "<many median ms> <one median ms> <many first ms>
#   <one first ms> <the notes the many-word find gave, sorted, joined by commas> <the notes the one-word find gave>"
vault() {
  python3 -I -c '
import json, random, socket, statistics, sys, time
what, door, place, note, find = sys.argv[1:6]
place = json.loads(place)
syll = ["ba", "ke", "mi", "to", "ru", "sa", "ne", "ho", "li", "du", "fa", "ge", "pi", "zo", "wu", "ja", "ve", "qi", "xo", "yu"]
r = random.Random(20261207)
vocab = sorted({"".join(r.choice(syll) for _ in range(4)) for _ in range(900)})[:600]   # filler: four syllables
query = sorted({"".join(r.choice(syll) for _ in range(5)) for _ in range(12)})[:6]      # query: five, none in the filler
if what == "words":
    print(" ".join(query)); sys.exit(0)
s = socket.socket(socket.AF_UNIX); s.connect(door); f = s.makefile("rw")
def call(i, verb, args):
    f.write(json.dumps({"jsonrpc": "2.0", "id": i, "method": "call", "params": {"verb": verb, "place": place, "args": args}}) + "\n"); f.flush()
    a = json.loads(f.readline())
    if a.get("result", {}).get("answer") != "done":
        print("%s %d: %s" % (verb, i, json.dumps(a)[:300]), file=sys.stderr); sys.exit(1)
    return a["result"].get("output")
if what == "fill":
    lo, hi = int(sys.argv[6]), int(sys.argv[7])
    t0 = time.monotonic()
    for i in range(lo, hi):
        w = random.Random(i).choices(vocab, k=17)
        if i < 5:
            w[3 + i:9 + i] = query   # the six query words in the text, at a place of their own in each of the 5
        args = json.loads(note.replace("@TITLE@", " ".join(w[:3])).replace("@TEXT@", " ".join(w[3:])))
        call(i, "notes.create", args)
    print("%.0f" % (time.monotonic() - t0)); sys.exit(0)
runs = int(sys.argv[6])
times, gave = {"many": [], "one": []}, {}
for i in range(runs):
    for name, words in (("many", " ".join(query)), ("one", query[0])):
        t0 = time.perf_counter()
        out = call(i, "notes.find", json.loads(find.replace("@WORDS@", words)))
        times[name].append((time.perf_counter() - t0) * 1000)
        gave[name] = ",".join(sorted(x["note"]["note"] for x in out))
print("%.1f %.1f %.1f %.1f %s %s" % (statistics.median(times["many"]), statistics.median(times["one"]), times["many"][0], times["one"][0], gave["many"] or "-", gave["one"] or "-"))
' "$1" "$T/a.keys/door" "$PLACE" "$M1_NOTE" "$M1_FIND" "${@:2}"
}

# hook <name>: one `hook start` of the person at the seats' door; HOOK_MS its wall time, HOOK_NOTES the notes it recalled
HOOK_MS=""; HOOK_NOTES=""
hook() {
  local t0 t1; t0=$(date +%s%N)
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" --as "$KA" hook start --query "$QUERY" --place "$PLACE" --room "$ROOM" ) > "$T/hook.$1" 2> "$T/hook.$1.err"
  t1=$(date +%s%N)
  grep -q . "$T/hook.$1.err" && { WHY="hook start with $1 notes said: $(first "$T/hook.$1.err")"; return 1; }
  HOOK_MS=$(( (t1 - t0) / 1000000 ))
  HOOK_NOTES=$(grep -c '^- note ' "$T/hook.$1")
  [ "$HOOK_NOTES" -ge 1 ] || { WHY="hook start with $1 notes recalled no note for words that stand in 5 of them: $(first "$T/hook.$1")"; return 1; }
}
ms() { printf '%d.%03d s' $(( $1 / 1000 )) $(( $1 % 1000 )); }

find_flat() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  QUERY=$(vault words) && [ -n "$QUERY" ] || { WHY="the query's words were not drawn"; return 1; }
  local fill1 fill2 said=""
  fill1=$(vault fill 0 "$SMALL" 2> "$T/fill1.err") || { WHY="the Owner's $SMALL notes were not written: $(first "$T/fill1.err")"; return 1; }
  if [ "$BIG" -gt 10000 ] && [ $(( fill1 * (BIG - SMALL) )) -gt $(( 600 * SMALL )) ]; then
    said=" (the fill of $SMALL took $fill1 s, so $BIG would take over ten minutes: 10000 notes instead)"; BIG=10000
  fi
  local s_many s_one s_many1 s_one1 s_gave_many s_gave_one
  read -r s_many s_one s_many1 s_one1 s_gave_many s_gave_one < <(vault find "$RUNS" 2> "$T/find1.err") \
    && [ -n "$s_gave_one" ] || { WHY="the finds with $SMALL notes did not answer: $(first "$T/find1.err")"; return 1; }
  hook "$SMALL" || return 1
  local s_hook=$HOOK_MS s_recalled=$HOOK_NOTES
  fill2=$(vault fill "$SMALL" "$BIG" 2> "$T/fill2.err") || { WHY="the Owner's notes up to $BIG were not written: $(first "$T/fill2.err")"; return 1; }
  local b_many b_one b_many1 b_one1 b_gave_many b_gave_one
  read -r b_many b_one b_many1 b_one1 b_gave_many b_gave_one < <(vault find "$RUNS" 2> "$T/find2.err") \
    && [ -n "$b_gave_one" ] || { WHY="the finds with $BIG notes did not answer: $(first "$T/find2.err")"; return 1; }
  hook "$BIG" || return 1
  local b_hook=$HOOK_MS b_recalled=$HOOK_NOTES
  local load cpus; load=$(cut -d' ' -f1 /proc/loadavg); cpus=$(nproc)
  local numbers="many-word find $s_many ms at $SMALL and $b_many ms at $BIG notes, one-word find $s_one ms and $b_one ms (median of $RUNS; the first call $s_many1/$s_one1 ms and $b_many1/$b_one1 ms), hook start $(ms "$s_hook") and $(ms "$b_hook") ($s_recalled and $b_recalled notes recalled); the fill took $fill1 s to $SMALL and $fill2 s more to $BIG$said; load $load on $cpus processors"
  local reds="" n
  for g in "$s_gave_many" "$s_gave_one" "$b_gave_many" "$b_gave_one"; do
    n=$(tr ',' '\n' <<< "$g" | grep -c .)
    [ "$n" = 5 ] || reds="a find gave $n notes, not the 5 that hold its words"
  done
  [ "$s_gave_many" = "$b_gave_many" ] && [ "$s_gave_one" = "$b_gave_one" ] || reds="${reds:+$reds; }a find gave other notes at $BIG than at $SMALL"
  python3 -I -c 'import sys; sys.exit(0 if float(sys.argv[2]) <= 2 * float(sys.argv[1]) else 1)' "$s_many" "$b_many" || reds="${reds:+$reds; }the many-word find at $BIG is over twice its time at $SMALL"
  python3 -I -c 'import sys; sys.exit(0 if float(sys.argv[2]) <= 2 * float(sys.argv[1]) else 1)' "$s_one" "$b_one" || reds="${reds:+$reds; }the one-word find at $BIG is over twice its time at $SMALL"
  [ "$b_hook" -le 5000 ] || reds="${reds:+$reds; }hook start at $BIG notes took over 5 s"
  if [ -n "$reds" ]; then WHY="$reds: $numbers"; return 1; fi
  WHY="each find at $BIG notes at most twice its time at $SMALL, the same 5 notes at both, hook start at $BIG within 5 s: $numbers"
}

WHY=""
if find_flat; then echo "find flat: green: $WHY"; exit 0; else echo "find flat: red: ${WHY:-no answer}"; exit 1; fi
