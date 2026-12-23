#!/usr/bin/env bash
# sol_door_start_keeps_its_turn.sh: A DOOR START ON A SOL SEAT KEEPS ITS TURN IN THE SEAT'S ROOM (row
# m3-sol-door-start-keeps-its-turn; q143 (3); the owner's line 4: continuity is the Engine; q43, q44: every attached seat
# has its own place and room). m3-wrapped-seat-first-call-is-one-start measured that the sol kit's MCP entry gave the
# server no ONEIRON_ROOM, so a sol seat started bare (no wrapper, no hook) got the door's start in its first reply and
# no turn of it in its room. Its OWN scratch vault on A (this machine) and B (a second host on this machine), a
# throwaway home, no unit, no lane or trial folder, no key printed; no lead and no job is started. ONE seat, sol1, is
# attached as the lane attaches a builder (tools/m2/attach.sh: the sol kit's two files as it writes them, its MCP entry
# in <workspace>/.prime/agent/settings.json and its wrapper <workspace>/.prime/oneiron-seat), given a row of a table by
# name. Two notes of kind observation at the TABLE's place, tagged first and second, each hold a word of their own (the
# quince word, the pear word), which no start of the seat shows. A WATCHER reads /proc while each run lasts: the kit's
# server of this seat (its pid names the door's own session, door-start-<pid>-...) and the key folder's open marks.
#   entry    the kit's MCP entry names the seat's room (ONEIRON_ROOM=<its room> among the words of /usr/bin/env; the
#            lane's table too, ONEIRON_TABLE, as the wrapper's hooks have it);
#   stub     a bare stub harness (no wrapper, no hook) starts the entry's server as prime-agent does and makes two calls
#            (notes_list tagged first, then second): the first reply holds the door's start (the row given to the seat
#            by name in it) as a text after its own and in its structured copy (start_at_the_door: prime-agent's REPL
#            hands its agent the structured copy alone), the second none; the seat's room then holds exactly ONE start
#            turn by the seat, the door's, of that server's session, kept Complete when the server ended;
#   bare     sol (prime-agent through the sol kit's entry, its tools on; --small: one prompt), started bare in the
#            workspace WITHOUT the wrapper, no ONEIRON_SESSION, no SSH_CONNECTION; the task names two reads through the
#            door in its Python REPL and asks the two titles and the start's first words: the model says the quince word
#            and the pear word (two calls made through the door) and the door's start line (it got the start text in
#            its first reply); the seat's room read back holds exactly ONE new start turn by the seat, the door's, of
#            that run's server session: the second call added no second start;
#   wrapped  the same seat, sol through the kit's wrapper (as wrapped_seat_first_call_is_one_start.sh runs it), the task
#            one read: the room holds exactly one start of that run's session (the wrapper's), by the seat, and no new
#            turn of the door's; no door's mark in the key folder while it ran.
# The model makes no call (its words not said): at most two more starts; no call in three is UNRUN by name, not green.
# codex and grok: UNRUN by name (q139: no builder installs or signs in a harness). With no sol on this host (PATH or
# ~/.local/bin): UNRUN. With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/sol_door_start_keeps_its_turn.sh [--keep]
# One line a case and a real start, then the last line: "sol door start keeps its turn: green: ...", "sol door start
# keeps its turn: UNRUN, <why>" or "sol door start keeps its turn: red, <first unexpected answer>"; exit 0, 1 (red or
# UNRUN), 2 (an argument other than --keep: this usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "sol door start keeps its turn: red, $1"; exit 1; }
unrun() { echo "sol door start keeps its turn: UNRUN, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "text": sys.argv[3], "tags": [sys.argv[4]], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
n=sol1
lane_builder "$n" || red "the seat $n was not attached: $WHY"
python3 -I - "$T/table.sqlite" <<'PY' || red "the one-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", ("w-sol", "build", 1.0, "7", "the row given to the sol seat", "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import "$n" "$T/rows.json" || red "the import: $WHY"
TASK_ID=$(task_of w-sol); [ -n "$TASK_ID" ] || red "the import recorded no task for w-sol: $(first "$FA/imported")"
oa call tasks.assign --place "$TABLE" "{\"task\":\"$TASK_ID\",\"to\":\"$(person_of "$n")\"}" > "$T/assign" 2> "$T/assign.err" \
  && [ "$(jget "$T/assign" answer)" = done ] || red "the Owner's tasks.assign of w-sol to $n: $(first "$T/assign.err" "$T/assign")"
place=$(rec "$n" place); room=$(rec "$n" room)
WORD="quince lantern $((RANDOM % 9000 + 1000))-$((RANDOM % 9000 + 1000))"; WORD2="pear ladder $((RANDOM % 9000 + 1000))-$((RANDOM % 9000 + 1000))"
oa call notes.create --place "$TABLE" "$(note_args observation "$WORD" "$WORD, by the walnut hedge." first)" > "$T/word" 2> "$T/word.err" \
  && [ "$(jget "$T/word" answer)" = done ] || red "the Owner's quince note at the table: $(first "$T/word.err" "$T/word")"
oa call notes.create --place "$TABLE" "$(note_args observation "$WORD2" "$WORD2, by the stone well." second)" > "$T/word2" 2> "$T/word2.err" \
  && [ "$(jget "$T/word2" answer)" = done ] || red "the Owner's pear note at the table: $(first "$T/word2.err" "$T/word2")"
echo "seated: $n at a place of its own with its room ${room:0:12}, given its row w-sol by name at the table; two notes of kind observation at the table's place, tagged first and second, hold the quince word and the pear word"

KA=$FA/lead-$n; KB=$TB/lead-$n; COMPANY=$place; ROOM=$room; LEAD=$(person_of "$n"); OWNER=owner; A_VAULT=scratch; M1_HOST_B=""
HARNESS=sol kit "$n" > "$T/kit" 2> "$T/kit.err" || red "the sol kit did not print: $(first "$T/kit.err")"
files() { # <kit> <workspace>: writes the kit's two files there (as the landed checks do); prints the entry's path
  local kit=$1 ws=$2 at=$2/.prime entry=$2/.prime/agent/settings.json
  mkdir -p "$(dirname "$entry")"
  awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$kit" > "$entry"
  sed -n '/^#!\/usr\/bin\/env python3$/,/^# end of oneiron-seat$/p' "$kit" > "$at/oneiron-seat"; chmod 700 "$at/oneiron-seat"
  [ -s "$entry" ] && [ -s "$at/oneiron-seat" ] && python3 -I -c 'import ast,sys; ast.parse(open(sys.argv[1]).read())' "$at/oneiron-seat" || return 1
  echo "$entry"
}
WS=$T/ws-sol; ENTRY=$(files "$T/kit" "$WS") || red "the sol kit holds no MCP entry line and a wrapper that parses: $(first "$T/kit")"
W=$WS/.prime/oneiron-seat

# THE ENTRY: the kit's MCP server is told the seat's room
python3 -I - "$ENTRY" "$room" > "$T/entry.check" <<'PY' || red "the sol kit's MCP entry: $(cat "$T/entry.check")"
import json, sys
e, room = json.load(open(sys.argv[1]))["mcpServers"]["oneiron"], sys.argv[2]
words = [a for a in e.get("args") or [] if a.startswith("ONEIRON_")]
if f"ONEIRON_ROOM={room}" not in words:
    print(f"it names no ONEIRON_ROOM of the seat's room among its variables {[w.split('=')[0] for w in words]}: a door's start of a bare sol seat opens no turn in its room"); sys.exit(1)
print(f"{e['command']} with {', '.join(w.split('=')[0] for w in words)} (ONEIRON_ROOM={room[:12]}..., the seat's room), then the program --as the seat's key folder mcp")
PY
echo "entry: the sol kit's MCP entry in .prime/agent/settings.json, as attach.sh writes it: $(cat "$T/entry.check")"

# THE WATCHER: <key folder> <out> <stop file>: each process of the kit's server of this seat (its command line: --as
# the key folder, then mcp), once it is the program itself: its pid, its parent's command, whether its environment
# carries ONEIRON_SESSION, ONEIRON_ROOM or SSH_CONNECTION; and at its stop one line of every session marked open in the
# key folder while it watched (the door's own start marks "door-start-<the server's pid>-..." there)
cat > "$T/watch.py" <<'PY'
import json, os, sys, time
key, out, stop = sys.argv[1:4]
done, marks = set(), set()
opened = os.path.join(key, "sessions-open")
def stat(pid):
    st = open(f"/proc/{pid}/stat").read()
    f = st[st.rindex(")") + 2:].split()
    return st[st.index("(") + 1: st.rindex(")")], int(f[1]), f[19]
def argv(pid):
    return [a.decode(errors="replace") for a in open(f"/proc/{pid}/cmdline", "rb").read().split(b"\0") if a]
while not os.path.exists(stop):
    for m in (os.listdir(opened) if os.path.isdir(opened) else []):
        if "." not in m:
            try:
                marks.add(open(os.path.join(opened, m)).readline().strip())
            except OSError:
                pass
    for d in os.listdir("/proc"):
        if not d.isdigit():
            continue
        try:
            a = argv(d)
            if len(a) < 3 or a[-1] != "mcp" or "--as" not in a or a[a.index("--as") + 1] != key or os.path.basename(a[0]) == "env":
                continue
            comm, ppid, started = stat(d)
            if (d, started) in done:
                continue
            env = open(f"/proc/{d}/environ", "rb").read().split(b"\0")
            parent = (argv(ppid) or ["?"])
        except (OSError, ValueError, IndexError):
            continue
        done.add((d, started))
        val = lambda k: next((e.decode(errors="replace").split("=", 1)[1] for e in env if e.startswith(k.encode() + b"=")), None)
        with open(out, "a") as f:
            f.write(json.dumps({"pid": int(d), "parent": os.path.basename(parent[0]) + (" " + os.path.basename(parent[1]) if len(parent) > 1 and not parent[1].startswith("-") else ""),
                                "session": val("ONEIRON_SESSION"), "room": val("ONEIRON_ROOM"), "far": "yes" if val("SSH_CONNECTION") else "no"}) + "\n")
    time.sleep(0.05)
with open(out, "a") as f:
    f.write(json.dumps({"marks": sorted(marks)}) + "\n")
PY
watch_start() { rm -f "$T/watch.stop"; : > "$1"; python3 -I "$T/watch.py" "$KA" "$1" "$T/watch.stop" & WATCHER=$!; }
watch_stop() { touch "$T/watch.stop"; wait "$WATCHER" 2> /dev/null; }
# seen <watch file>: one JSON line: the servers seen, their pids and rooms, the door's marks among the open marks
seen() { python3 -I -c '
import json, sys
every = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
servers, marks = [l for l in every if "pid" in l], [m for l in every for m in l.get("marks", [])]
print(json.dumps({"seen": len(servers), "pids": [s["pid"] for s in servers], "rooms": sorted({s["room"] or "none" for s in servers}),
                  "sessions": [s["session"] for s in servers], "far": "yes" if any(s["far"] == "yes" for s in servers) else "no",
                  "parents": [s["parent"] for s in servers], "door_marks": [m for m in marks if m.startswith("door-start-")], "marks": marks}))' "$1"; }

# THE ROOM: <program> <door> <key> <place> <room> <session>: as the seat, every turn of its room: of the session's own
# its count, text, author and end; every turn of the door's own start ("door-start-" sessions) with its author and end;
# the turns left open; one JSON line
cat > "$T/room.py" <<'PY'
import json, subprocess, sys
program, door, key, place, room, session = sys.argv[1:7]
env = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room}
def call(verb, args):
    r = subprocess.run([program, "call", verb, "--place", place, json.dumps(args)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
    try:
        out = json.loads(r.stdout)
    except ValueError:
        out = {}
    if out.get("answer") != "done":
        print(json.dumps({"ok": False, "why": f"{verb} as the seat: {(r.stdout or r.stderr).strip()[:300]}"})); sys.exit(1)
    return out
turns, mine, doors, left, after = 0, [], [], [], None
while True:
    page = call("talk.read.room", {"room": room, "after": after, "rows": 200, "order": "OldestFirst", "limit": 400})["output"]
    for t in page.get("turn_headers") or page.get("turns") or []:
        turns += 1
        whole = call("talk.read.turn", {"room": room, "turn": t.get("turn")})["output"] if t.get("turn") else t
        msgs = whole.get("messages") or (whole.get("turn") or {}).get("messages") or t.get("messages") or []
        text = "\n".join((m.get("text") or "") for m in msgs)
        s = next((l[len("session: "):] for l in text.split("\n") if l.startswith("session: ")), "")
        by = ((whole.get("turn") or {}).get("row") or {}).get("author") or (whole.get("row") or {}).get("author") or (t.get("row") or {}).get("author")
        if t.get("end") != "Complete":
            left.append(s or "no session line")
        if s.startswith("door-start-"):
            doors.append({"turn": t.get("turn"), "session": s, "by": by, "end": t.get("end"), "opened": text.split("\n", 1)[0][:120]})
        if s == session:
            mine.append({"turn": t.get("turn"), "text": text, "end": t.get("end"), "by": by})
    after = page.get("next_after")
    if not after:
        break
print(json.dumps({"ok": True, "turns": turns, "mine": mine, "doors": doors, "left": left}))
PY
room_now() { # <out> [<session>]: the room as the seat reads it now
  python3 -I "$T/room.py" "$PA" "$SEAT_A" "$KA" "$place" "$room" "${2:--}" > "$1" 2> "$1.err" || red "$(jget "$1" why 2>/dev/null || first "$1.err")"
}
# one_door <room before> <room after> <watch summary>: the door's turns the run added: exactly one, of a server the
# watcher saw (its session door-start-<that pid>-...), by the seat; prints one line, exit 1 with the reason
cat > "$T/one_door.py" <<'PY'
import json, sys
before, after, seen, person = json.load(open(sys.argv[1])), json.load(open(sys.argv[2])), json.load(open(sys.argv[3])), sys.argv[4]
old = {d["turn"] for d in before["doors"]}
new = [d for d in after["doors"] if d["turn"] not in old]
pids = [f"door-start-{p}-" for p in seen["pids"]]
why = []
if len(new) != 1: why.append(f"{len(new)} new turns of the door's own start in the seat's room, not one: {[d['session'] for d in new]}")
else:
    d = new[0]
    if not any(d["session"].startswith(p) for p in pids): why.append(f"the door's turn is of session {d['session']}, of no server the watcher saw ({seen['pids']})")
    if d["by"] != person: why.append(f"the door's turn is by {d['by']}, not by the seat {person}")
    if not d["opened"].startswith("turn started with the vault's recall"): why.append(f"the door's turn opens with {d['opened']!r}, not the start's words")
if why: print("; ".join(why)); sys.exit(1)
d = new[0]
print(f"turn {d['turn'][:12]} of session {d['session']}, by the seat, {d['end']}" + ("" if d["end"] == "Complete" else " (open: its server did not end it; the seat's next start closes it)") + f"; {len(after['doors'])} turns of the door's in the room, {after['turns']} turns in all")
PY

# THE BARE STUB: no wrapper, no hook: the entry's server started as prime-agent starts it (command and args, the caller's
# own few variables), two calls; the start's text in each reply and in the instructions
cat > "$T/stub.py" <<PY
import json, os, sys
sys.path.insert(0, "$m2")
from mcp_client import Red, Session, whole
entry, word, word2, table = sys.argv[1:5]
DOOR = "THE START AT THE DOOR"
s = None
try:
    e = json.load(open(entry))["mcpServers"]["oneiron"]
    base = {k: os.environ[k] for k in ("PATH", "HOME", "USER", "LANG", "TERM") if k in os.environ}
    os.environ.clear(); os.environ.update(base, ONEIRON_REPLY_VIEW="whole")
    s = Session([e["command"]] + list(e.get("args") or []), 120)
    init = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-bare-sol", "version": "1"}})
    s.send("notifications/initialized", notify=True)
    got = []
    for tag, w in (("first", word), ("second", word2)):
        r = s.call("notes_list", {"kind": "observation", "tag": tag, "about": None, "count": 1}, json.loads(table))
        texts = [c.get("text") or "" for c in r.get("content") or [] if c.get("type") == "text"]
        out = whole(s, {"content": r["content"][:1], **({"structuredContent": r["structuredContent"]} if "structuredContent" in r else {})}, "notes_list")
        copy = (r.get("structuredContent") or {}).get("start_at_the_door")
        got.append({"answer": out.get("answer"), "word": w in json.dumps(out.get("output")), "starts": [t for t in texts[1:] if t.startswith(DOOR)], "copy": copy})
    print(json.dumps({"pid": s.p.pid, "instructions": DOOR in json.dumps(init), "first": got[0], "second": got[1]}))
except Red as e:
    print(json.dumps({"red": str(e)}))
finally:
    if s is not None:
        s.close()
PY
room_now "$T/room.0"
watch_start "$T/watch.stub"
( cd "$WS" && env -i PATH=/usr/bin:/bin HOME="$T/home" python3 -I "$T/stub.py" "$ENTRY" "$WORD" "$WORD2" "$TABLE" ) > "$T/stub" 2> "$T/stub.err"; rc=$?
watch_stop; seen "$T/watch.stub" > "$T/seen.stub"
room_now "$T/room.stub"
python3 -I - "$T/stub" "$TASK_ID" > "$T/stub.check" <<'PY' || red "the bare stub's two calls: $(cat "$T/stub.check")"
import json, sys
d, row = json.load(open(sys.argv[1])), sys.argv[2]
if "red" in d: print(d["red"]); sys.exit(1)
f, s, why = d["first"], d["second"], []
if f["answer"] != "done" or not f["word"]: why.append(f"the first call answered {f['answer']}, the quince word in it: {f['word']}")
if s["answer"] != "done" or not s["word"]: why.append(f"the second call answered {s['answer']}, the pear word in it: {s['word']}")
if len(f["starts"]) != 1: why.append(f"the first reply holds {len(f['starts'])} texts of the door's start, not one")
elif f"- task {row} given to you by name at the table" not in f["starts"][0]: why.append(f"the door's start does not name the row given to the seat: {f['starts'][0][:300]!r}")
elif f["copy"] != f["starts"][0]: why.append("the first reply's structured copy does not hold the start (start_at_the_door): a harness that hands its agent the structured copy alone (prime-agent's REPL) gets none")
if s["starts"] or s["copy"]: why.append("the second reply holds the door's start again: a second start")
if d["instructions"]: why.append("the instructions hold the start (the entry has no --start-at-door: a wrapper harness's)")
if why: print("; ".join(why)); sys.exit(1)
print(f"the first reply holds the door's start after its own text and in its structured copy ({f['starts'][0].split(chr(10), 1)[0][:150]}...; the row w-sol by name in it), the second none, the instructions none")
PY
[ "$rc" = 0 ] || red "the bare stub exited $rc: $(first "$T/stub.err")"
python3 -I "$T/one_door.py" "$T/room.0" "$T/room.stub" "$T/seen.stub" "$LEAD" > "$T/stub.door" || red "the bare stub's run, the seat's room: $(cat "$T/stub.door")"
grep -q ', by the seat, Complete;' "$T/stub.door" || red "the bare stub's run: the door's turn was not kept Complete when its server ended: $(cat "$T/stub.door")"
echo "bare stub (no wrapper, no hook): two calls through the kit's server; $(cat "$T/stub.check"); the seat's room: ONE start turn, the door's: $(cat "$T/stub.door")"

# THE REAL STARTS: sol, bare and then through the kit's wrapper
real_cmd() { command -v "$1" 2> /dev/null || { [ -x "$HOME/.local/bin/$1" ] && echo "$HOME/.local/bin/$1"; }; }
for k in codex grok; do
  if c=$(real_cmd "$k"); then echo "real start ($k): UNRUN (its command is on this host, no login is made or copied: q139)"; else echo "real start ($k): UNRUN (no $k on this host; q139: no builder installs or signs in a harness)"; fi
done
SOL=$(real_cmd sol) || unrun "no sol on this host (PATH or ~/.local/bin): the bare sol seat's door start was not measured"
ver=$("$(real_cmd prime-agent || echo prime-agent)" --version 2> /dev/null | head -1)
call_of() { echo "await mcp.call_tool(\"oneiron\", \"notes_list\", {\"args\": {\"kind\": \"observation\", \"tag\": \"$1\", \"about\": None, \"count\": 1}, \"place\": $TABLE})"; }
BARE_TASK="In the Python REPL call the MCP server oneiron twice and print each whole result, every text in it: r1 = $(call_of first); print(r1); then r2 = $(call_of second); print(r2). Answer with three lines and nothing else: line 1 the title of the note r1 returns; line 2 the title of the note r2 returns; line 3 the first line of any text in r1 that begins with THE START, else none."
GOT=""; tries=0
while [ "$tries" -lt 3 ] && [ -z "$GOT" ]; do
  tries=$((tries + 1)); room_now "$T/room.b$tries.before"
  watch_start "$T/watch.b$tries"; t0=$(date +%s)
  ( cd "$WS" && printf '%s' "$BARE_TASK" | env -u ONEIRON_SESSION -u ONEIRON_TABLE -u ONEIRON_ROOM -u ONEIRON_AS -u ONEIRON_DOOR -u SSH_CONNECTION -u SSH_CLIENT -u SSH_TTY PATH="$(dirname "$SOL"):$PATH" timeout 900 "$SOL" -t low --tools --small ) > "$T/bare.$tries" 2> "$T/bare.$tries.err"; rc=$?
  secs=$(( $(date +%s) - t0 )); sleep 1; watch_stop; seen "$T/watch.b$tries" > "$T/seen.b$tries"
  room_now "$T/room.b$tries"
  w1=$(grep -cF "$WORD" "$T/bare.$tries"); w2=$(grep -cF "$WORD2" "$T/bare.$tries")
  echo "real bare start (sol) $tries of 3: sol (prime-agent $ver) in the seat's workspace WITHOUT the wrapper, $secs s, exit $rc; servers of the seat seen: $(jget "$T/seen.b$tries" seen) (their ONEIRON_ROOM: $(python3 -I -c 'import json,sys; print(", ".join(r[:12] for r in json.load(open(sys.argv[1]))["rooms"]) or "-")' "$T/seen.b$tries")); the quince word said: $([ "$w1" -gt 0 ] && echo yes || echo no), the pear word: $([ "$w2" -gt 0 ] && echo yes || echo no)$([ "$w1" -gt 0 ] && [ "$w2" -gt 0 ] || echo " ($(tail -c 200 "$T/bare.$tries" | tr '\n' ' '))")"
  [ "$w1" -gt 0 ] && [ "$w2" -gt 0 ] && GOT=$tries
done
[ -n "$GOT" ] || unrun "the model did not make both calls in three bare starts of sol (the quince and the pear word never both said); the bare sol seat's door start was not measured"
i=$GOT
python3 -I "$T/one_door.py" "$T/room.b$i.before" "$T/room.b$i" "$T/seen.b$i" "$LEAD" > "$T/bare.door" || red "bare start $i, the seat's room: $(cat "$T/bare.door")"
python3 -I - "$T/bare.$i" "$WORD" "$WORD2" > "$T/bare.said" <<'PY' || red "bare start $i: $(cat "$T/bare.said")"
import sys
said, w1, w2 = open(sys.argv[1]).read(), sys.argv[2], sys.argv[3]
line = next((l.strip() for l in said.splitlines() if "THE START AT THE DOOR" in l), "")
if "no hook gave this session its start" not in line:
    print(f"the model said no line of the door's start (it got no start text in its first reply): {said.strip()[-300:]!r}"); sys.exit(1)
print(f"the model said the quince word (call 1), the pear word (call 2) and the start's first line from r1: {line[:160]!r}")
PY
dm=$(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["door_marks"]))' "$T/seen.b$i")
[ "$dm" = 1 ] || red "bare start $i: $dm marks of the door's own start in the key folder while it ran, not one: $(jget "$T/seen.b$i" marks)"
[ "$(jget "$T/seen.b$i" far)" = no ] || red "bare start $i: the seat's server ran with SSH_CONNECTION set (the SSH form takes any open mark as the start)"
echo "real bare start (sol): green: start $i of 3: the first call through the door gave the start text: $(cat "$T/bare.said"); the seat's room read back holds ONE start turn, the door's: $(cat "$T/bare.door"); the second call added no second start (one door's mark in the key folder while it ran, one new door's turn)"

# THE WRAPPED START: the same seat, sol through the kit's wrapper, one read
TASK_LINE="In the Python REPL call the MCP server oneiron once: $(call_of first); answer with the title of the note it returns, one line, nothing else."
GOT=""; tries=0
while [ "$tries" -lt 3 ] && [ -z "$GOT" ]; do
  tries=$((tries + 1)); S=wrapped-$tries-$RANDOM$RANDOM; room_now "$T/room.w$tries.before"
  watch_start "$T/watch.w$tries"; t0=$(date +%s)
  ( cd "$WS" && printf '%s' "$TASK_LINE" | env -u ONEIRON_TABLE -u SSH_CONNECTION -u SSH_CLIENT -u SSH_TTY PATH="$(dirname "$SOL"):$PATH" ONEIRON_SESSION="$S" timeout 900 "$W" "$SOL" -t low --tools --small ) > "$T/wrapped.$tries" 2> "$T/wrapped.$tries.err"; rc=$?
  secs=$(( $(date +%s) - t0 )); sleep 1; watch_stop; seen "$T/watch.w$tries" > "$T/seen.w$tries"
  room_now "$T/room.w$tries" "$S"
  said=$(grep -F "$WORD" "$T/wrapped.$tries" | head -1)
  echo "real wrapped start (sol) $tries of 3: sol (prime-agent $ver) through the sol kit's wrapper, $secs s, exit $rc; servers of the seat seen: $(jget "$T/seen.w$tries" seen); the quince word said: $([ -n "$said" ] && echo yes || echo "no ($(tail -c 160 "$T/wrapped.$tries" | tr '\n' ' '))")"
  [ -n "$said" ] && GOT=$tries
done
[ -n "$GOT" ] || unrun "the model made no call in three wrapped starts of sol (the quince word never said); the wrapped start was not measured"
i=$GOT
python3 -I - "$T/room.w$i.before" "$T/room.w$i" "$T/seen.w$i" "$LEAD" "$WORD" > "$T/wrapped.check" <<'PY' || red "wrapped start $i: $(cat "$T/wrapped.check")"
import json, sys
before, after, seen, person, word = json.load(open(sys.argv[1])), json.load(open(sys.argv[2])), json.load(open(sys.argv[3])), sys.argv[4], sys.argv[5]
old = {d["turn"] for d in before["doors"]}
new = [d["session"] for d in after["doors"] if d["turn"] not in old]
why = []
if new: why.append(f"{len(new)} new turns of the door's own start: a second start ({new})")
if seen["door_marks"]: why.append(f"the door's own start marked open in the key folder while it ran: {seen['door_marks']}")
if len(after["mine"]) != 1: why.append(f"{len(after['mine'])} turns of the run's session, not one start")
elif after["mine"][0]["by"] != person: why.append(f"the run's turn is by {after['mine'][0]['by']}, not by the seat {person}")
elif not after["mine"][0]["text"].startswith("turn started with the vault's recall"): why.append("the run's turn is not a start's")
elif word not in after["mine"][0]["text"]: why.append("the turn the wrapper's hook end kept does not say the quince word")
elif after["mine"][0]["end"] != "Complete": why.append(f"the run's turn is {after['mine'][0]['end']}, not kept Complete")
if why: print("; ".join(why)); sys.exit(1)
print(f"turn {after['mine'][0]['turn'][:12]} of the run's session, by the seat, Complete, says the quince word; no new turn of the door's ({len(after['doors'])} in the room, the bare runs'), no door's mark while it ran")
PY
echo "real wrapped start (sol): green: start $i of 3: one start, the wrapper's: $(cat "$T/wrapped.check")"
echo "sol door start keeps its turn: green: the sol kit's entry names the seat's room; a bare sol seat's first call through the door got the start text and its room holds ONE start turn, the door's, by the seat; the second call added no second start; the wrapped start has one start, the wrapper's, no door start; codex UNRUN, grok UNRUN"
