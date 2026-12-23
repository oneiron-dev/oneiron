#!/usr/bin/env bash
# seat_key_at_once.sh: A SEAT'S KEY SERVES ITS HOOKS, ITS MCP SERVER AND A READ AT THE SAME TIME (row hole-seat-key; hole 1
# of ja-ocr's first real turn: the key folder admitted one process at a time, the seat's MCP server held it for the whole
# turn, and a hook or a read with the same key beside it was refused secret.keystore_locked).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/seat_key_at_once.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its own vault, on this machine alone
# (a key folder is one machine's): the Owner makes the vault and a seat as tools/m2/step4.sh makes it (an agent with the
# role member, this machine named for it, a key of its own enrolled, a room it is in). Then, holding only the seat's key
# folder and the seats' side of the door (tools/m2/seat.sh):
#   the seat's MCP server is started (`--as <folder> mcp`), answers initialize and tools/list, and is KEPT OPEN;
#   while it is open, with the same key: `hook start` opens the turn in the room; one read through the keyed door
#   (`--as <folder> call talk.read.room`) shows that open turn as the seat's; the open server writes a note; `hook end`
#   keeps the turn, naming the note; four reads are started at the same moment and each is answered as the seat;
#   a second MCP server is started beside the first, reads the kept turn, and the first lists the note.
# One line on the standard output: "seat key at once: green", or "seat key at once: red: <the first call that was refused
# or did not load>"; everything else goes to the standard error. Its host is stopped. --keep leaves its folder. Exit 0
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
M1_HOST_B=""   # one machine: nothing here goes to a second
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-seat-key.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"wren","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
# an agent's note is what it observed: "only a human states" (ARCH-0040, memory.source_not_the_writers)
M2_NOTE=${M1_NOTE/UserStated/Observed}
SEAT=""; KA=""; ROOM=""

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

# make_seat: the Owner's acts at his side of the door: the agent invited and let in, its role, this machine named for it,
# its key made and enrolled, a room made and the agent added (tools/m2/step4.sh, make_builder and the room)
make_seat() {
  local inv enrol call
  ask "people.invite of an agent" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv.json" person) || { WHY="people.invite answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to the seat" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the seat did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the seat for this machine" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the seat for this machine did not answer done: $(first "$T/named")"; return 1; }
  KA=$T/seat
  ask "\`key new <folder> --person <seat>\`" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  call="m2-seat-key-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "scope.make_room" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the seat" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the seat did not answer done: $(first "$T/add")"; return 1; }
}

# at_once: the seat's processes, all with the one key folder; one JSON line {"ok": ..., "why": ...} in $T/at_once
at_once() {
  python3 -I - "$HERE" "$M1_PROGRAM" "$KA" "$T/a.seat" "$PLACE" "$ROOM" "$SEAT" "$T" \
    "$(fill "$M2_NOTE" TITLE "Quince cordons" TEXT "the quince cordons are tied in on the south wall, written while the hooks ran")" > "$T/at_once" 2> "$T/at_once.err" <<'PY'
import json, subprocess, sys
here, program, key, door, place_text, room, seat, tmp, note_text = sys.argv[1:]
sys.path.insert(0, here)
from mcp_client import Red, Session, opened
place, opened_words, secs = json.loads(place_text), "turn started with the vault's recall", 120
base = ["env", "-i", "PATH=/usr/bin:/bin", f"ONEIRON_DOOR={door}", program, "--as", key]
read_room = {"room": room, "after": None, "rows": None}

def ran(what, args, stdin=""):
    """One process of the seat, run to its end beside what is open: its standard output. A hook exits 0 whatever it
    met and says what it met in one line on the standard error."""
    p = subprocess.run(base + args, input=stdin, capture_output=True, text=True, timeout=secs, cwd=tmp)
    said = [line for line in p.stderr.splitlines() if line.startswith("oneiron hook:")]
    if p.returncode != 0 or said:
        raise Red(f"{what} gave exit {p.returncode}: {' '.join((said[0] if said else p.stderr + p.stdout).split())[:300]}")
    return p.stdout

def server(what):
    s = Session(base + ["mcp", "--reply-view", "whole"], secs)
    try:
        opened(s, what)
    except Red as e:
        s.close()
        raise Red(f"{what} did not load: {e}")
    return s

def turn_of_seat(turns, end):
    mine = [t for t in turns if t["row"]["author"] == seat and t["end"] == end and (t["messages"][0].get("text") or "").startswith(opened_words)]
    return mine[-1] if mine else None

open_servers = []
try:
    first = server("the seat's MCP server")
    open_servers.append(first)
    ran("hook start beside the open MCP server", ["hook", "start", "--query", "where are the quince cordons tied", "--place", place_text, "--room", room])
    page = json.loads(ran("the read through the keyed door beside the open MCP server (talk.read.room)", ["call", "talk.read.room", "--place", place_text, json.dumps(read_room)]))
    if (page["receipt"]["actor"] or {}).get("id") != seat:
        raise Red(f"the read through the keyed door was answered as {json.dumps(page['receipt']['actor'])}, not the seat {seat}")
    if not turn_of_seat(page["output"]["turns"], "Incomplete"):
        raise Red(f"the read through the keyed door does not show the turn hook start opened as the seat: {json.dumps(page['output'])[:300]}")
    note = first.done("notes_create", json.loads(note_text), place, seat)["note"]
    kept = ran("hook end beside the open MCP server", ["hook", "end", "--place", place_text, "--room", room], "asked: where are the quince cordons tied\ndone and said: on the south wall\n")
    if not kept.startswith("kept turn "):
        raise Red(f"hook end beside the open MCP server kept no turn: {kept[:300]}")
    turn = kept.split()[2]
    reads = [subprocess.Popen(base + ["call", "people.read", "--place", place_text, "null"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, cwd=tmp) for _ in range(4)]
    for n, p in enumerate(reads, 1):
        out, err = p.communicate(timeout=secs)
        if p.returncode != 0 or (json.loads(out)["receipt"]["actor"] or {}).get("id") != seat:
            raise Red(f"read {n} of four started at the same moment with the one key gave exit {p.returncode}: {' '.join((err + out).split())[:300]}")
    second = server("a second MCP server beside the first")
    open_servers.append(second)
    done = turn_of_seat(second.done("talk_read_room", read_room, place, seat)["turns"], "Complete")
    if not done or done["turn"] != turn or note not in json.dumps(done["messages"]):
        raise Red(f"the second MCP server does not read the kept turn {turn} as the seat's, complete and naming the note {note}: {json.dumps(done)[:300]}")
    listed = first.done("notes_list", {"kind": None, "tag": None, "about": None, "count": None}, place, seat)
    if note not in [n["note"] for n in listed]:
        raise Red(f"the first MCP server, the second open beside it, does not list the note {note} it wrote")
    print(json.dumps({"ok": True, "note": note, "turn": turn}))
except Red as e:
    print(json.dumps({"ok": False, "why": str(e)}))
except Exception as e:  # an answer that is not the shape expected
    print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
finally:
    for s in open_servers:
        s.close()
PY
  [ "$(jget "$T/at_once" ok)" = true ] && return 0
  WHY=$(jget "$T/at_once" why) || WHY="the seat's processes printed no answer: $(first "$T/at_once.err" "$T/at_once")"
  local said; said=$(grep -m1 -E 'secret\.|host\.' "$T/at_once.err" 2>/dev/null | cut -c1-200)
  WHY="$WHY${said:+ (the program said: $said)}"; return 1
}

seat_key_at_once() {
  build && need_a && need_pack notes && need_pack talk && make_seat && at_once
}

WHY=""
if seat_key_at_once >&2; then echo "seat key at once: green"; exit 0; else echo "seat key at once: red: ${WHY:-no answer}"; exit 1; fi
