#!/usr/bin/env bash
# wrapper_any_generation_is_one_start.sh: A WRAPPER AT ANY GENERATION ABOVE THE SERVER IS ONE START (row
# m3-wrapper-any-generation-is-one-start; q143 (4)). The kit's MCP server below a wrapped harness finds the wrapper's
# start when the wrapper's OWN process (the hook start's parent: its pid and its start time) is an ancestor of the
# server at any generation (same_harness in hosts/node/src/hook.rs), so a launcher with more layers under the wrapper
# (nice, timeout, uv run) makes no second start at the door; a start whose wrapper is not an ancestor of the server is
# never taken. Its OWN scratch vault on A (this machine) and B (a second host on this machine), a throwaway home, no
# unit, no lane or trial folder, no key printed; no lead and no job is started. ONE seat, sol1, is attached as the lane
# attaches a builder (tools/m2/attach.sh, unchanged: the sol kit's MCP entry and its wrapper <workspace>/.prime/oneiron-seat).
# A STUB harness behind the wrapper: layers of its own process, the last its agent, which starts the kit's server from
# the entry with a cleared environment (no ONEIRON_SESSION, as prime-agent's kernel hands its server none) and calls one
# tool. A WATCHER reads /proc while each run lasts: each server of the seat and its ancestors, the wrapper's generation
# above it counted, and every session marked open in the seat's key folder. Then from the vault, as the seat, its room.
#   gen 4, 8, 12  the wrapper at that generation above the server; the agent writes a note (notes_create): the seat's
#                 room holds exactly ONE turn of the run's session (the wrapper's start, kept Complete by its hook end,
#                 the note written in it), no door-start mark in the key folder and no door-start turn;
#   side by side  two wrapped sessions of the ONE seat at once, each wrapper at generation 8 under the same shell, both
#                 servers alive and each having called while the other's start was marked open: each session ONE turn
#                 holding its own note and never the other's, no door-start mark or turn;
#   no wrapper    a server with no wrapper above it, started from the same shell beside a wrapped session of the same
#                 seat (whose start is marked open when the bare server calls, a read): the bare server gets the door's
#                 own start (its first tool reply carries THE START AT THE DOOR; exactly one door-start mark, gone when
#                 its server ends; a door-start turn only where its server knows the room, which the kit's MCP entry
#                 does not name, kept Complete), and the wrapped session keeps its one turn; no mark is left open.
# The real sol start is measured by tools/m3/wrapped_seat_first_call_is_one_start.sh; codex and grok: UNRUN by name
# (q139: no builder installs or signs in a harness). With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/wrapper_any_generation_is_one_start.sh [--keep]
# One line a case, then the last line: "wrapper any generation: green" or "wrapper any generation: red, <first
# unexpected answer>"; exit 0, 1 (red), 2 (an argument other than --keep: this usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "wrapper any generation: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
n=sol1
lane_builder "$n" || red "the seat $n was not attached: $WHY"
place=$(rec "$n" place); room=$(rec "$n" room)
KA=$FA/lead-$n; KB=$TB/lead-$n; COMPANY=$place; ROOM=$room; LEAD=$(person_of "$n"); OWNER=owner; A_VAULT=scratch; M1_HOST_B=""
HARNESS=sol kit "$n" > "$T/kit" 2> "$T/kit.err" || red "the sol kit did not print: $(first "$T/kit.err")"
WS=$T/ws-sol; ENTRY=$WS/.prime/agent/settings.json; W=$WS/.prime/oneiron-seat
mkdir -p "$(dirname "$ENTRY")"
awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$T/kit" > "$ENTRY"
sed -n '/^#!\/usr\/bin\/env python3$/,/^# end of oneiron-seat$/p' "$T/kit" > "$W"; chmod 700 "$W"
[ -s "$ENTRY" ] && [ -s "$W" ] && python3 -I -c 'import ast,sys; ast.parse(open(sys.argv[1]).read())' "$W" || red "the sol kit holds no MCP entry line and a wrapper that parses: $(first "$T/kit")"
echo "seated: $n at a place of its own with its room; the sol kit's MCP entry and wrapper in its workspace"

# THE WATCHER: <key folder> <out> <stop file>: each process of the kit's server of this seat (its command line: --as
# the key folder, then mcp), once it is the program itself, with its ancestors to the first; one JSON line each; at its
# stop one line of every session marked open in the key folder while it watched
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
            chain, pid = [], int(d)
            while pid > 1 and len(chain) < 64:
                c, p, s = stat(pid)
                chain.append({"pid": pid, "started": s, "comm": c, "argv": argv(pid)})
                pid = p
        except (OSError, ValueError, IndexError):
            continue
        done.add((d, started))
        session = next((e.decode(errors="replace").split("=", 1)[1] for e in env if e.startswith(b"ONEIRON_SESSION=")), None)
        far = any(e.startswith(b"SSH_CONNECTION=") and len(e) > len(b"SSH_CONNECTION=") for e in env)
        with open(out, "a") as f:
            f.write(json.dumps({"chain": chain, "session": session, "far": "yes" if far else "no"}) + "\n")
    time.sleep(0.05)
with open(out, "a") as f:
    f.write(json.dumps({"marks": sorted(marks)}) + "\n")
PY
watch_start() { rm -f "$T/watch.stop"; : > "$1"; python3 -I "$T/watch.py" "$KA" "$1" "$T/watch.stop" & WATCHER=$!; }
watch_stop() { touch "$T/watch.stop"; wait "$WATCHER" 2> /dev/null; }

# THE TREE: <watch file> <wrapper path>: each server seen: its tag (the stub's), the wrapper's generation above it (the
# process running the wrapper's file; none when no wrapper is above it), the wrapper's pid, whether it carries
# ONEIRON_SESSION or SSH_CONNECTION; and the marks; one JSON line
cat > "$T/tree.py" <<'PY'
import json, sys
every = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
lines, marks = [l for l in every if "chain" in l], [m for l in every for m in l.get("marks", [])]
servers = []
for l in lines:
    chain = l["chain"]
    at = next((i for i, p in enumerate(chain) if any(x == sys.argv[2] for x in p["argv"][:2])), None)
    tag = next((p["argv"][p["argv"].index("--tag") + 1] for p in chain if "--tag" in p["argv"][:-1]), "")
    servers.append({"tag": tag, "wrapper_at": at, "wrapper": chain[at]["pid"] if at is not None else None, "session": l["session"], "far": l["far"]})
print(json.dumps({"servers": servers, "door_marks": [m for m in marks if m.startswith("door-start-")], "marks": marks}))
PY

# THE ROOM: <program> <door> <key> <place> <room>: as the seat, every turn of its room: its session line, its text,
# its end; one JSON line
cat > "$T/room.py" <<'PY'
import json, subprocess, sys
program, door, key, place, room = sys.argv[1:6]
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
turns, after = [], None
while True:
    page = call("talk.read.room", {"room": room, "after": after, "rows": 200, "order": "OldestFirst", "limit": 400})["output"]
    for t in page.get("turn_headers") or page.get("turns") or []:
        whole = call("talk.read.turn", {"room": room, "turn": t.get("turn")})["output"] if t.get("turn") else t
        msgs = whole.get("messages") or (whole.get("turn") or {}).get("messages") or t.get("messages") or []
        text = "\n".join((m.get("text") or "") for m in msgs)
        s = next((l[len("session: "):] for l in text.split("\n") if l.startswith("session: ")), "")
        turns.append({"turn": t.get("turn"), "session": s, "end": t.get("end"), "text": text})
    after = page.get("next_after")
    if not after:
        break
print(json.dumps({"ok": True, "turns": turns}))
PY
room_now() { python3 -I "$T/room.py" "$PA" "$SEAT_A" "$KA" "$place" "$room" > "$T/room.$1" 2> "$T/room.$1.err" || red "$1: the seat's room: $(jget "$T/room.$1" why 2>/dev/null || first "$T/room.$1.err")"; }

# THE STUB: python3 stub.py --tag <tag> <entry> <layers> <what> <out> [<wait for> <release>]: <layers> processes of its
# own, one under the other; the last (the agent) starts the kit's server from the entry with a cleared environment
# (<out>.up once it is initialized) and calls one tool, <what> "write:<title>" (notes_create at the seat's place) or
# "read" (notes_list), its answer in <out>.called; then, with a release file, it holds the server until that file is there (at most 120 s). With <wait
# for>, the agent first waits for that file (another run's call) before it calls.
cat > "$T/stub.py" <<PY
import json, os, subprocess, sys, time
sys.path.insert(0, "$m2")
from mcp_client import Red, Session, whole
tag, entry, layers, what, out = sys.argv[2], sys.argv[3], int(sys.argv[4]), sys.argv[5], sys.argv[6]
wait_for, release = (sys.argv[7], sys.argv[8]) if len(sys.argv) > 8 else ("", "")
if layers > 1:
    sys.stdin.read() if not sys.stdin.isatty() else None
    a = subprocess.run([sys.executable, "-I", os.path.abspath(__file__)] + sys.argv[1:4] + [str(layers - 1)] + sys.argv[5:], stdin=subprocess.DEVNULL)
    sys.exit(a.returncode)
def until(path, secs):
    t = time.time()
    while path and not os.path.exists(path) and time.time() - t < secs:
        time.sleep(0.05)
s = None
try:
    e = json.load(open(entry))["mcpServers"]["oneiron"]
    base = {k: os.environ[k] for k in ("PATH", "HOME", "USER", "LANG", "TERM") if k in os.environ}
    os.environ.clear(); os.environ.update(base, ONEIRON_REPLY_VIEW="whole")
    s = Session([e["command"]] + list(e.get("args") or []), 120)
    s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
    s.send("notifications/initialized", notify=True)
    open(out + ".up", "w").close()
    until(wait_for, 120)
    if what.startswith("write:"):
        args = {"kind": "observation", "title": what[6:], "text": what[6:] + ", written by the stub's agent.", "tags": [], "about": [],
                "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
        r = s.call("notes_create", args, None); verb = "notes_create"
    else:
        r = s.call("notes_list", {"kind": "observation", "tag": None, "about": None, "count": 1}, None); verb = "notes_list"
    got = whole(s, r, verb)
    door = any("THE START AT THE DOOR" in (c.get("text") or "") for c in r.get("content") or [])
    json.dump({"answer": got.get("answer"), "note": (got.get("output") or {}).get("note") if isinstance(got.get("output"), dict) else None,
               "door_start_in_reply": door, "why": json.dumps(got)[:300] if got.get("answer") != "done" else ""}, open(out + ".part", "w"))
    os.rename(out + ".part", out + ".called")
    until(release, 120)
    time.sleep(0.5)   # the server stays a moment, as a harness's does for its session, so the watcher reads its tree
except Red as x:
    open(out + ".red", "w").write(str(x))
finally:
    if s is not None:
        s.close()
PY
called() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d.get(sys.argv[2]) if d.get(sys.argv[2]) is not None else "")' "$1.called" "$2" 2> /dev/null; }
# wrapped <session> <tag> <generation> <what> <out> [<wait for> <release>]: the stub behind the kit's wrapper, the
# wrapper at <generation> above the server (the stub's layers one fewer: the top layer is the wrapper's child)
wrapped() { local s=$1 tag=$2 gen=$3; shift 3
  ( cd "$WS" && printf '%s' "The stub's turn ($s)." | env -i PATH=/usr/bin:/bin HOME="$T/home" ONEIRON_SESSION="$s" "$W" python3 -I "$T/stub.py" --tag "$tag" "$ENTRY" "$((gen - 1))" "$@" ); }
mkdir -p "$T/home"
for k in codex grok; do echo "real start ($k): UNRUN (q139: no builder installs or signs in a harness; the stub's shapes below)"; done

# 1. THE WRAPPER AT GENERATIONS 4, 8 AND 12
for gen in 4 8 12; do
  S=gen$gen-$RANDOM$RANDOM; TITLE="generation $gen note $RANDOM$RANDOM"
  watch_start "$T/watch.g$gen"
  wrapped "$S" "g$gen" "$gen" "write:$TITLE" "$T/g$gen" > "$T/run.g$gen" 2> "$T/run.g$gen.err"; rc=$?
  watch_stop
  [ "$rc" = 0 ] || red "generation $gen: the wrapper around the stub exited $rc: $(first "$T/run.g$gen.err" "$T/run.g$gen" "$T/g$gen.red")"
  [ "$(called "$T/g$gen" answer)" = done ] || red "generation $gen: the stub's notes_create was not done: $(first "$T/g$gen.called" "$T/g$gen.red")"
  NOTE=$(called "$T/g$gen" note)
  python3 -I "$T/tree.py" "$T/watch.g$gen" "$W" > "$T/tree.g$gen"
  room_now "g$gen"
  python3 -I - "$T/tree.g$gen" "$T/room.g$gen" "$S" "$gen" "$NOTE" "$(called "$T/g$gen" door_start_in_reply)" > "$T/g$gen.check" <<'PY' || red "generation $gen: $(cat "$T/g$gen.check")"
import json, sys
tree, room, s, gen, note, door_reply = json.load(open(sys.argv[1])), json.load(open(sys.argv[2])), sys.argv[3], int(sys.argv[4]), sys.argv[5], sys.argv[6]
why = []
sv = tree["servers"]
if len(sv) != 1: why.append(f"the watcher saw {len(sv)} servers of the seat, not one")
elif sv[0]["wrapper_at"] != gen: why.append(f"the wrapper stands at generation {sv[0]['wrapper_at']} above the server, not {gen}")
elif sv[0]["session"] or sv[0]["far"] == "yes": why.append(f"the server carries ONEIRON_SESSION {sv[0]['session']!r} or SSH_CONNECTION ({sv[0]['far']}): same_harness is not what is asked")
if tree["door_marks"]: why.append(f"a second start: the door's own start marked {tree['door_marks']} in the key folder")
if door_reply == "True": why.append("a second start: the stub's first tool reply carried the door's start")
mine = [t for t in room["turns"] if t["session"] == s]
door = [t for t in room["turns"] if t["session"].startswith("door-start-")]
left = [t["session"] or "no session line" for t in room["turns"] if t["end"] != "Complete"]
if door: why.append(f"{len(door)} door-start turns in the seat's room")
if len(mine) != 1: why.append(f"{len(mine)} turns of the run's session {s}, not one start")
elif note and note not in mine[0]["text"]: why.append(f"the run's turn does not hold the note its server wrote ({note[:12]})")
if left: why.append(f"turns left open: {left}")
print("; ".join(why) or f"the wrapper at generation {gen} above the server (no ONEIRON_SESSION in its environment): ONE start, the wrapper's (turn {mine[0]['turn'][:12]} of {s}, Complete, the note {note[:12]} its server wrote in it); no door-start mark or turn")
sys.exit(1 if why else 0)
PY
  echo "generation $gen: $(cat "$T/g$gen.check")"
done

# 2. TWO WRAPPED SESSIONS OF THE ONE SEAT SIDE BY SIDE
SA=side-a-$RANDOM$RANDOM; SB=side-b-$RANDOM$RANDOM; TA="side a note $RANDOM$RANDOM"; TB_="side b note $RANDOM$RANDOM"; REL=$T/side.release
watch_start "$T/watch.side"
wrapped "$SA" side-a 8 "write:$TA" "$T/sa" "$T/sb.called" "$REL" > "$T/run.sa" 2> "$T/run.sa.err" & PA_=$!
wrapped "$SB" side-b 8 "write:$TB_" "$T/sb" "$T/sa.up" "$REL" > "$T/run.sb" 2> "$T/run.sb.err" & PB_=$!
for _ in $(seq 1 1800); do [ -e "$T/sa.called" ] && [ -e "$T/sb.called" ] && break; [ -e "$T/sa.red" ] || [ -e "$T/sb.red" ] && break; sleep 0.1; done
both=no; [ -e "$T/sa.called" ] && [ -e "$T/sb.called" ] && both=yes
touch "$REL"; wait "$PA_"; ra=$?; wait "$PB_"; rb=$?
watch_stop
[ "$both" = yes ] || red "side by side: the two stubs did not both call while both servers lived: $(first "$T/sa.red" "$T/sb.red" "$T/run.sa.err" "$T/run.sb.err")"
[ "$ra" = 0 ] && [ "$rb" = 0 ] || red "side by side: the wrappers exited $ra and $rb: $(first "$T/run.sa.err" "$T/run.sb.err")"
python3 -I "$T/tree.py" "$T/watch.side" "$W" > "$T/tree.side"
room_now side
python3 -I - "$T/tree.side" "$T/room.side" "$SA" "$SB" "$(called "$T/sa" note)" "$(called "$T/sb" note)" "$(called "$T/sa" answer)" "$(called "$T/sb" answer)" "$(called "$T/sa" door_start_in_reply)" "$(called "$T/sb" door_start_in_reply)" > "$T/side.check" <<'PY' || red "side by side: $(cat "$T/side.check")"
import json, sys
tree, room = json.load(open(sys.argv[1])), json.load(open(sys.argv[2]))
sa, sb, na, nb, aa, ab, da, db = sys.argv[3:11]
why = []
sv = {s["tag"]: s for s in tree["servers"]}
if sorted(sv) != ["side-a", "side-b"]: why.append(f"the watcher saw the servers {sorted(sv)}, not one of each session")
else:
    if sv["side-a"]["wrapper_at"] != 8 or sv["side-b"]["wrapper_at"] != 8: why.append(f"the wrappers stand at {sv['side-a']['wrapper_at']} and {sv['side-b']['wrapper_at']}, not 8 and 8")
    if sv["side-a"]["wrapper"] == sv["side-b"]["wrapper"]: why.append("both servers stand under one wrapper process")
    if any(s["session"] or s["far"] == "yes" for s in sv.values()): why.append("a server carries ONEIRON_SESSION or SSH_CONNECTION")
if aa != "done" or ab != "done" or not na or not nb: why.append(f"the two writes answered {aa} and {ab}")
if tree["door_marks"]: why.append(f"a second start: the door's own start marked {tree['door_marks']}")
if "True" in (da, db): why.append("a second start: a first tool reply carried the door's start")
door = [t for t in room["turns"] if t["session"].startswith("door-start-")]
if door: why.append(f"{len(door)} door-start turns in the seat's room")
for s, own, other, name in ((sa, na, nb, "a"), (sb, nb, na, "b")):
    mine = [t for t in room["turns"] if t["session"] == s]
    if len(mine) != 1: why.append(f"session {name}: {len(mine)} turns, not one start"); continue
    if mine[0]["end"] != "Complete": why.append(f"session {name}: its turn is {mine[0]['end']}")
    if own and own not in mine[0]["text"]: why.append(f"session {name}: its turn does not hold its own note ({own[:12]})")
    if other and other in mine[0]["text"]: why.append(f"session {name}: its turn holds the OTHER session's note ({other[:12]}): it took the other's start")
left = [t["session"] or "no session line" for t in room["turns"] if t["end"] != "Complete"]
if left: why.append(f"turns left open: {left}")
print("; ".join(why) or f"two wrapped sessions of the seat at once, each wrapper at generation 8 under the same shell (wrapper pids {sv['side-a']['wrapper']} and {sv['side-b']['wrapper']}), each server called while the other's start was open: each session ONE turn holding its own note and not the other's; no door-start mark or turn")
sys.exit(1 if why else 0)
PY
echo "side by side: $(cat "$T/side.check")"

# 3. A SERVER WITH NO WRAPPER ABOVE IT BESIDE A WRAPPED SESSION OF THE SAME SEAT
SW=beside-$RANDOM$RANDOM; TW="beside note $RANDOM$RANDOM"; REL=$T/bare.release
watch_start "$T/watch.bare"
wrapped "$SW" wrapped 8 "write:$TW" "$T/bw" "" "$REL" > "$T/run.bw" 2> "$T/run.bw.err" & PW_=$!
( cd "$WS" && env -i PATH=/usr/bin:/bin HOME="$T/home" python3 -I "$T/stub.py" --tag bare "$ENTRY" 7 read "$T/bb" "$T/bw.called" "$REL" < /dev/null ) > "$T/run.bb" 2> "$T/run.bb.err" & PN_=$!
for _ in $(seq 1 1800); do [ -e "$T/bw.called" ] && [ -e "$T/bb.called" ] && break; [ -e "$T/bw.red" ] || [ -e "$T/bb.red" ] && break; sleep 0.1; done
both=no; [ -e "$T/bw.called" ] && [ -e "$T/bb.called" ] && both=yes
touch "$REL"; wait "$PW_"; rw=$?; wait "$PN_"; rn=$?
watch_stop
[ "$both" = yes ] || red "no wrapper: the two stubs did not both call: $(first "$T/bw.red" "$T/bb.red" "$T/run.bw.err" "$T/run.bb.err")"
[ "$rw" = 0 ] && [ "$rn" = 0 ] || red "no wrapper: the wrapped run and the bare stub exited $rw and $rn: $(first "$T/run.bw.err" "$T/run.bb.err")"
sleep 1   # the bare server ended its door start by hook end as it ended
# the sessions still marked open in the seat's key folder, joined by commas
left_open() { for f in "$KA"/sessions-open/*; do [ -f "$f" ] && case "$f" in *.*) ;; *) head -1 "$f" ;; esac; done 2> /dev/null | paste -sd, -; }
python3 -I "$T/tree.py" "$T/watch.bare" "$W" > "$T/tree.bare"
room_now bare
python3 -I - "$T/tree.bare" "$T/room.bare" "$SW" "$(called "$T/bw" note)" "$(called "$T/bb" answer)" "$(called "$T/bb" door_start_in_reply)" "$(called "$T/bw" door_start_in_reply)" "$(left_open)" > "$T/bare.check" <<'PY' || red "no wrapper: $(cat "$T/bare.check")"
import json, sys
tree, room = json.load(open(sys.argv[1])), json.load(open(sys.argv[2]))
sw, nw, ab, db, dw = sys.argv[3:8]
left_marks = [m for m in sys.argv[8].split(",") if m]
why = []
sv = {s["tag"]: s for s in tree["servers"]}
if sorted(sv) != ["bare", "wrapped"]: why.append(f"the watcher saw the servers {sorted(sv)}, not the bare one and the wrapped one")
else:
    if sv["bare"]["wrapper_at"] is not None: why.append(f"the bare server has a wrapper above it at {sv['bare']['wrapper_at']}")
    if sv["wrapped"]["wrapper_at"] != 8: why.append(f"the wrapped server's wrapper stands at {sv['wrapped']['wrapper_at']}, not 8")
if ab != "done": why.append(f"the bare server's read answered {ab}")
if len(tree["door_marks"]) != 1: why.append(f"{len(tree['door_marks'])} door-start marks in the key folder, not the bare server's one: {tree['door_marks']}")
if db != "True": why.append("the bare server's first tool reply did not carry the door's start: it took the wrapped session's start")
if dw == "True": why.append("the wrapped server's first tool reply carried the door's start: a second start")
door = [t for t in room["turns"] if t["session"].startswith("door-start-")]
mine = [t for t in room["turns"] if t["session"] == sw]
if len(door) > 1: why.append(f"{len(door)} door-start turns in the seat's room, not at most the bare server's one")
elif door and door[0]["end"] != "Complete": why.append(f"the door's turn is {door[0]['end']}, not ended with its server")
if left_marks: why.append(f"marks of open turns left in the key folder after both servers ended: {left_marks}")
if len(mine) != 1: why.append(f"the wrapped session has {len(mine)} turns, not one start")
elif nw and nw not in mine[0]["text"]: why.append("the wrapped session's turn does not hold its own note")
left = [t["session"] or "no session line" for t in room["turns"] if t["end"] != "Complete"]
if left: why.append(f"turns left open: {left}")
turn = f"its turn {door[0]['turn'][:12]} kept Complete" if door else "no turn in the room: the kit's MCP entry names no room, so the door's start is its mark and its text"
print("; ".join(why) or f"a server with no wrapper above it, started from the same shell while the wrapped session's start was open: the door's own start (its first tool reply carried THE START AT THE DOOR, one door-start mark {tree['door_marks'][0][:24]}, gone when its server ended; {turn}), the wrapper's start not taken; the wrapped session keeps its ONE turn; no mark left open")
sys.exit(1 if why else 0)
PY
echo "no wrapper: $(cat "$T/bare.check")"
echo "wrapper any generation: green"
