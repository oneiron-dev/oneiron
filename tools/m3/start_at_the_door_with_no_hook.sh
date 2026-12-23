#!/usr/bin/env bash
# start_at_the_door_with_no_hook.sh: A SEAT WHOSE HARNESS HAS NO START HOOK GETS ITS START AT THE DOOR (row
# m3-start-at-the-door-with-no-hook). prime-agent has no start hook, and its MCP servers' instructions did not reach the
# model at a session's start (HOOK-START-LENGTH.md of the lane, 8 Dec): the kit's MCP server gives the start itself
# when no hook gave it in this session. Its OWN scratch vault on A (this machine) and B (a second host on this machine;
# no ssh), made and removed here: no unit, no lane or trial folder, no real company's folder, no harness, no lead and no
# model started, no key printed. A fixture company moves in by the one command (tools/m3/move_company_in.sh); its lead
# writes a charter of 13,300 characters; then a STUB of a harness (a process that starts the lead's MCP server as a
# harness does, an MCP client that joins a long reply by reply_more) opens a session:
#   no hook   no hook is installed: the initialize reply's instructions hold the start's first 2,000 characters after
#             one line that says how many of how many; from them alone the seat reads the head (the whole's length, its
#             parts in order, the ONE call that reads each); the first tool reply holds the same once, as a text after
#             its own; every part's call made through the kit reaches it (the charter whole, in order, once); the
#             second and the third reply hold no start.
#   hook      the stub runs hook start (its session named) and then starts the server: the hook's start is the one
#             start, the instructions and every reply hold none.
#   late      the stub starts the server first (the instructions hold the start) and runs hook start after: the hook
#             gives no second start (one line says the door gave it) and the first tool reply holds none: ONE start
#             (row m3-hooked-seat-gets-one-start; the look's ruling, q125).
# Every entry the stub starts is made with the word --start-at-door (a harness with no hook and no wrapper: the door
# gives the start in the instructions), as tools/m3/hooked_seat_gets_one_start.sh checks the entries without it.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/start_at_the_door_with_no_hook.sh [--keep]
# One line a case, then the last line: "start at the door: green: ..." or "start at the door: red, <first unexpected
# answer>"; exit 0, 1, 2 (usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "start at the door: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
CO=co-door; F=$T/folder-$CO
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
move() { mkdir -p "$2"; move_company_in "$1" "$2" > "$T/move.$1" 2>&1 || red "$1 did not move in: $WHY $(first "$T/move.$1")"; }
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": sys.argv[3:], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
# charter_text <characters> <name>: a charter of exactly that many characters, a numbered clause a line, no newline last
charter_text() { python3 -I - "$@" <<'PY'
import sys
size, name = int(sys.argv[1]), sys.argv[2]
lines, n = [f"# The {name} charter of the fixture company"], 0
while sum(len(l) + 1 for l in lines) <= size:
    n += 1
    lines.append(f"- clause {n:05d} of the {name} charter: fold one ledger, measure it, publish only what was measured.")
text = "\n".join(lines)[:size]
text = text[:-1] + "." if text.endswith("\n") else text
sys.stdout.write(text)
PY
}

# the stub of a harness: it starts the lead's MCP server as a harness does (and, for a seat with the hook, runs hook start
# itself first or after), and reads what the seat is given as a lead reads it
cat > "$T/door_reader.py" <<'PY'
import json, os, re, subprocess, sys
sys.path.insert(0, sys.argv[1])
from mcp_client import Red, Session, whole
case, charter_file, note, program, key, door, place, room = sys.argv[2:10]
charter = open(charter_file, encoding="utf-8").read()
HEAD, PART, END, DOOR = "the start in parts: ", "start part ", "the end of the start: ", "THE START AT THE DOOR"
GIVEN = "the start of this session was given at the door"
SHOWN = 2000

def red(why):
    print(f"RED {case}: {why}"); sys.exit(1)

def head_of(text, where):
    """The head as the lead reads it from `text`: (whole length, [(part, length, what, call or None)], where the head ends)."""
    at, head, parts, end, count = 0, None, [], None, 0
    for line in text.split("\n"):
        if line.startswith(HEAD) and head is None:
            m = re.match(r"^the start in parts: (\d+) characters in all, (\d+) parts in order", line)
            if not m: red(f"{where}: the head's line does not name the whole's length and its parts: {line[:200]!r}")
            head, count = int(m.group(1)), int(m.group(2))
        elif head is not None and line.startswith(PART):
            m = re.match(r"^start part (\d+), (\d+) characters: (.*)$", line)
            if not m: red(f"{where}: a part's line does not say its length: {line[:200]!r}")
            what, _, call = m.group(3).partition("; read it again")
            call = call.partition(": ")[2] if call else None
            parts.append((int(m.group(1)), int(m.group(2)), what, call))
        elif head is not None:
            end = at
            break
        at += len(line) + 1
    if head is None: red(f"{where}: no head in the first {len(text)} characters: {text[:200]!r}")
    if end is None or end > 1000: red(f"{where}: the head does not end within the first 1,000 characters (at {end})")
    if len(parts) != count: red(f"{where}: the head names {count} parts and lists {len(parts)}")
    if sum(p[1] for p in parts) != head: red(f"{where}: the parts' lengths add up to {sum(p[1] for p in parts)}, not the whole's {head}")
    return head, parts, end

def door_block(text):
    """The start at the door in `text` (from its line to the end), or None."""
    i = text.find(DOOR)
    return None if i < 0 else text[i:]

def starts_in(r):
    return sum(1 for c in r.get("content", []) if DOOR in (c.get("text") or ""))

env = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room}
def hook_start(session):
    p = subprocess.run([program, "hook", "start", "--session", session], input="", env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
    if p.returncode != 0 or "oneiron hook:" in p.stderr or (HEAD not in p.stdout and not (case == "late" and p.stdout.startswith(GIVEN))): red(f"the hook's start of {session}: {p.stderr.strip()[:200] or p.stdout[:200]!r}")
    if DOOR in p.stdout: red("the hook's start holds the door's line")
    return p.stdout

hooked = None
if case == "hook":
    hooked = hook_start("stub-harness-hook")
s = Session(["env", "-i", "PATH=/usr/bin:/bin", f"ONEIRON_DOOR={door}", f"ONEIRON_PLACE={place}", f"ONEIRON_ROOM={room}", program, "--as", key, "mcp", "--start-at-door", "--reply-view", "whole"], 120)
try:
    r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
    words = (r.get("result") or {}).get("instructions")
    if not isinstance(words, str): red(f"the initialize reply holds no instructions: {json.dumps(r)[:200]}")
    s.send("notifications/initialized", notify=True)
    block = door_block(words)
    if case == "late":
        hooked = hook_start("stub-harness-late")
    # the charter's call (the long reply comes in parts): the first tool reply of the session, then twice more
    pin = {"document": {"entity": note, "fork": None}, "at": None}
    replies = []
    for n in range(3):
        r = s.call("memory_read_document_at", pin, None)
        if r.get("isError"): red(f"call {n + 1}: {r['content'][0]['text'][:200]}")
        out = whole(s, r, f"call {n + 1}")
        if out.get("answer") != "done" or out["output"].get("text") != charter: red(f"call {n + 1} did not give the charter whole: {json.dumps(out)[:200]}")
        replies.append(r)
    later = [starts_in(r) for r in replies[1:]]
    if any(later): red(f"a later reply holds the start: {later}")
    if case in ("hook", "late"):
        if case == "hook" and block is not None: red(f"the instructions hold the start, yet the hook gave it: {block[:200]!r}")
        if case == "late" and block is None: red("the instructions hold no start, and no hook had given it then")
        if starts_in(replies[0]): red("the first reply holds the start, yet the hook gave it")
        if case == "late":
            if not hooked.startswith(GIVEN) or HEAD in hooked: red(f"the hook after the door's start gave a second start: {hooked[:200]!r}")
            h, _, _ = head_of(block.partition(chr(10))[2], "the door's start in the instructions")
            print(f"late: green (the instructions held the door's start before the hook ran, {h} characters with its head; the hook after it gave none and said so; the first, second and third replies held none: ONE start in all)")
            sys.exit(0)
        h, _, _ = head_of(hooked, "the hook's start")
        print(f"hook: green (the hook's start, {h} characters with its head; the instructions held no start; the first, second and third replies held none: 1 start in all, the reply none after the hook)")
        sys.exit(0)
    # no hook: the instructions hold the start's first 2,000 characters after the line that says so
    if block is None: red(f"the instructions hold no start: {words[-300:]!r}")
    line, _, kept = block.partition("\n")
    m = re.search(r"its first (\d+) of (\d+) characters", line)
    if not m: red(f"the door's line does not say how many of how many: {line[:300]!r}")
    if int(m.group(1)) != SHOWN or len(kept) != SHOWN: red(f"the instructions hold {len(kept)} characters of the start, the line says {m.group(1)}, not {SHOWN}")
    total, parts, head_end = head_of(kept, "the instructions")
    if total != int(m.group(2)): red(f"the door's line says {m.group(2)} characters, the head {total}")
    if kept.endswith(f"{END}{total} characters in all\n"): red("the kept part ends with the end mark, yet it was cut")
    # the first tool reply holds the same once, as a text after its own
    first = [c.get("text") for c in replies[0].get("content", [])]
    if len(first) != 2 or first[1] != block or starts_in(replies[0]) != 1: red(f"the first reply holds {starts_in(replies[0])} starts in {len(first)} texts, not the instructions' start once after its own")
    # every part the head names a call for, reached by that call through the kit
    reached, charter_by = [], 0
    for n, length, what, call in parts:
        if not call: continue
        verb, _, args = call.partition(" ")
        at = None
        if args.startswith("--place "):
            # a part read at another place (the table's) is printed as `<verb> --place <place> <args>`, as `call` takes it
            at, end = json.JSONDecoder().raw_decode(args, len("--place "))
            args = args[end:].lstrip()
        r = s.call(verb.replace(".", "_"), json.loads(args), at)
        if r.get("isError"): red(f"the call of part {n} came back as an error: {r['content'][0]['text'][:200]}")
        if starts_in(r): red(f"the call of part {n} holds the start again")
        out = whole(s, r, f"part {n}")
        if out.get("answer") != "done": red(f"the call of part {n} answered {out.get('answer')}")
        # a part's output is the verb's own: a document's is an object with its text; a list's (notes.list,
        # talk.read.room, checkin.open_asks) is a list and holds no text of its own (as the cut reader reads it)
        output = out["output"]
        text = (output.get("text") if isinstance(output, dict) else None) or ""
        if what.startswith(f"the charter, note {note}"):
            if text != charter: red(f"the charter's call gives {len(text)} characters, not the charter's {len(charter)} whole and in order")
        charter_by += charter in text
        reached.append(n)
    if not reached or charter_by != 1: red(f"the head's calls reach parts {reached}; the charter came {charter_by} times, not once")
    print(f"no hook: green (the instructions: {len(words)} characters, the start's first {SHOWN} of its {total} among them, the head within its first {head_end}; the first reply held the same once after its own; the second and third replies held no start; {len(reached)} call(s) of the head reached part(s) {', '.join(map(str, reached))}: the charter whole, in order, once)")
    print(f"WORDS {len(words)} {total}")
finally:
    s.close()
PY

move "$CO" "$F"
LEAD=$FA/lead-$CO
size=13300
charter_text "$size" "door$size" > "$T/charter.$size"
[ "$(python3 -I -c 'import sys; print(len(open(sys.argv[1], encoding="utf-8").read()))' "$T/charter.$size")" = "$size" ] || red "the charter's fixture is not $size characters"
as_lead "$CO" call notes.create --place "$(rec $CO place)" "$(note_args "charter of $size" "$(cat "$T/charter.$size")" charter)" > "$T/c.$size" 2> "$T/c.$size.err" \
  && [ "$(jget "$T/c.$size" answer)" = done ] || red "the lead's charter of $size: $(first "$T/c.$size.err" "$T/c.$size")"
C=$(unwrap < "$T/c.$size" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])')
words=""
for case in nohook hook late; do
  [ "$case" = late ] && { printf 'the stub harness ended its turn\n' | as_lead "$CO" hook end --session stub-harness-hook > "$T/end.hook" 2>&1 || red "the hook's end: $(first "$T/end.hook")"; }
  python3 -I "$T/door_reader.py" "$m2" "$case" "$T/charter.$size" "$C" "$PA" "$LEAD" "$SEAT_A" "$(rec $CO place)" "$(rec $CO room)" > "$T/door.$case" 2> "$T/door.$case.err"
  rc=$?
  sed -e '/^RED /d' -e '/^WORDS /d' "$T/door.$case"
  [ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/door.$case" | head -1)$(first "$T/door.$case.err" | cut -c1-300)"
  [ "$case" = nohook ] && words=$(sed -n 's/^WORDS //p' "$T/door.$case")
done
set -- $words
echo "start at the door: green: with no hook the instructions held $1 characters, the start's first 2,000 of its $2 among them (its head: the whole's length, its parts in order, the call of each); the first tool reply held the same once and the second reply held no start; the head's call gave the charter of 13,300 characters whole, in order, once; a seat whose hook gave the start got that one start, not two"
