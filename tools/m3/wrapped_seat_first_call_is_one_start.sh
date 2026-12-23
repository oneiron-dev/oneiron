#!/usr/bin/env bash
# wrapped_seat_first_call_is_one_start.sh: A WRAPPED SEAT'S FIRST CALL THROUGH THE DOOR MAKES NO SECOND START ON A REAL
# HARNESS (row m3-wrapped-seat-first-call-is-one-start; q139 (3)). The landed wrapper_start_reaches_the_model.sh showed
# the real sol start whole, but its model called no tool, so that the server below a real harness finds the wrapper's
# start (same_harness in hosts/node/src/hook.rs: the hook's parent, the wrapper, up to 6 generations above the server)
# was shown only by a stub's process shape. Its OWN scratch vault on A (this machine) and B (a second host on this
# machine), a throwaway home, no unit, no lane or trial folder, no key printed; no lead and no job is started. ONE seat,
# sol1, is attached as the lane attaches a builder (tools/m2/attach.sh, unchanged: the sol kit's two files, its MCP
# entry in <workspace>/.prime/agent/settings.json and its wrapper <workspace>/.prime/oneiron-seat), given a row of a
# table by name. The Owner's note of kind observation at the TABLE's place holds a word of its own (the quince word),
# which no start of the seat shows (a start reads the seat's own place, and at the table only the direction note).
# A WATCHER reads /proc while each run lasts: the kit's MCP server of this seat (its command: the program, --as the
# seat's key folder, mcp) and its ancestors up to the wrapper, each generation counted, and whether the server's
# environment carries ONEIRON_SESSION.
#   stub     the landed check's stub harness behind the wrapper (a launcher and its agent, the agent starts the kit's
#            server and calls notes_list): the stub's shape, its generations up to the wrapper;
#   real     sol (prime-agent through the sol kit, its tools on, as the landed check runs it; --small: one prompt), the
#            task ONE line that names ONE read through the door (the server oneiron's tool notes_list at the
#            table's place, kind observation, count 1, answer its title). The wrapper hands sol the start and the task through a recorder
#            that execs sol in its own place (no generation added) and keeps the prompt. Then from the vault, as the
#            seat: the turn the wrapper's hook end kept in the seat's room, of the run's own session, says the quince
#            word (the read's answer, under the seat: the call was made, through the door, with the seat's key), and
#            the seat has exactly ONE start for that session (the wrapper's turn) and none of the door's ("door-start-"
#            sessions), no turn open after; the recorded prompt holds the start once and no quince word. The real start
#            runs as a seat on host A does, with no SSH_CONNECTION (a server that has one takes any open mark of the
#            seat's as its start, the SSH form, and same_harness is not asked: the watcher says so, red). The real tree
#            from the server up to the wrapper is printed with its generations, beside the stub's, and same_harness's
#            reading of it (the wrapper at generation 2 to 6 above the server: recognised).
# The model makes no call (no quince word said): at most two more starts; no call in three is UNRUN by name, not green.
# A second start, or a real tree same_harness does not recognise, is red. codex and grok: UNRUN by name (q139: no
# builder installs or signs in a harness). With no sol on this host (PATH or ~/.local/bin): UNRUN. With no M1_PROGRAM
# it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/wrapped_seat_first_call_is_one_start.sh [--keep]
# One line a case and a real start, then the last line: "wrapped seat first call: green: ...", "wrapped seat first
# call: UNRUN, <why>" or "wrapped seat first call: red, <first unexpected answer>"; exit 0, 1 (red or UNRUN), 2 (an
# argument other than --keep: this usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "wrapped seat first call: red, $1"; exit 1; }
unrun() { echo "wrapped seat first call: UNRUN, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
as_seat() { local n=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$n" ONEIRON_PLACE="$(rec "$n" place)" ONEIRON_ROOM="$(rec "$n" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "text": sys.argv[3], "tags": [], "about": [],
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
WORD="quince lantern $((RANDOM % 9000 + 1000))-$((RANDOM % 9000 + 1000))"
oa call notes.create --place "$TABLE" "$(note_args observation "$WORD" "$WORD, by the walnut hedge.")" > "$T/word" 2> "$T/word.err" \
  && [ "$(jget "$T/word" answer)" = done ] || red "the Owner's quince note at the table: $(first "$T/word.err" "$T/word")"
echo "seated: $n at a place of its own with its room, given its row w-sol by name at the table; the Owner's note of kind observation at the table's place holds the quince word"

KA=$FA/lead-$n; KB=$TB/lead-$n; COMPANY=$place; ROOM=$room; LEAD=$(person_of "$n"); OWNER=owner; A_VAULT=scratch; M1_HOST_B=""
HARNESS=sol kit "$n" > "$T/kit" 2> "$T/kit.err" || red "the sol kit did not print: $(first "$T/kit.err")"
files() { # <kit> <workspace>: writes the kit's two files there (as the landed check does); prints the entry's path
  local kit=$1 ws=$2 at=$2/.prime entry=$2/.prime/agent/settings.json
  mkdir -p "$(dirname "$entry")"
  awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$kit" > "$entry"
  sed -n '/^#!\/usr\/bin\/env python3$/,/^# end of oneiron-seat$/p' "$kit" > "$at/oneiron-seat"; chmod 700 "$at/oneiron-seat"
  [ -s "$entry" ] && [ -s "$at/oneiron-seat" ] && python3 -I -c 'import ast,sys; ast.parse(open(sys.argv[1]).read())' "$at/oneiron-seat" || return 1
  echo "$entry"
}
WS=$T/ws-sol; ENTRY=$(files "$T/kit" "$WS") || red "the sol kit holds no MCP entry line and a wrapper that parses: $(first "$T/kit")"
W=$WS/.prime/oneiron-seat

# THE WATCHER: <key folder> <out> <stop file>: each process of the kit's server of this seat (its command line: --as
# the key folder, then mcp), once it is the program itself, with its ancestors to the first; one JSON line each; and at
# its stop one line of every session marked open in the key folder while it watched (a hook start's mark, the
# wrapper's; the door's own start marks "door-start-..." there whether or not its server knows the room)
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

# THE TREE: <watch file> <wrapper path>: the first server's generations up to the wrapper and same_harness's reading of
# them (as hosts/node/src/hook.rs reads them: the hook's parent is the wrapper, the server's parent is never it; the
# wrapper at the server's grandparent or an ancestor up to 6 above it is the same harness); one JSON line
cat > "$T/tree.py" <<'PY'
import json, os, sys
WRAPPER_UP = 6
every = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
lines, marks = [l for l in every if "chain" in l], [m for l in every for m in l.get("marks", [])]
door = [m for m in marks if m.startswith("door-start-")]
if not lines:
    print(json.dumps({"seen": 0, "door_marks": len(door), "marks": marks})); sys.exit(0)
chain, wrapper = lines[0]["chain"], sys.argv[2]
def name(p):
    a = p["argv"] or [p["comm"]]
    base = os.path.basename(a[0])
    if base.startswith("python") or base in ("bash", "sh"):
        rest = [x for x in a[1:] if not x.startswith("-")]
        if "-m" in a[1:]:
            return f"{base} -m {a[a.index('-m') + 1]}"
        return f"{base} {os.path.basename(rest[0])}" if rest else base
    if base == "oneiron" or a[-1] == "mcp":
        return f"{base} --as <the seat's key folder> mcp"
    return base
at = next((i for i, p in enumerate(chain) if any(x == wrapper for x in p["argv"][:2])), None)
shown = chain[: (at + 2) if at is not None else min(len(chain), 9)]
tree = " <- ".join(f"{i}: {name(p)}" for i, p in enumerate(shown))
print(json.dumps({"seen": len(lines), "wrapper_at": at, "tree": tree, "recognised": "yes" if at is not None and 2 <= at <= WRAPPER_UP else "no",
                  "sessions": [l["session"] for l in lines], "far": "yes" if any(l["far"] == "yes" for l in lines) else "no",
                  "door_marks": len(door), "marks": marks}))
PY

# THE ROOM: <program> <door> <key> <place> <room> <session>: as the seat, every turn of its room: of the session's own
# its count, its text, its author, open or not; the door's starts; one JSON line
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
turns, mine, door, left, after = 0, [], 0, [], None
while True:
    page = call("talk.read.room", {"room": room, "after": after, "rows": 200, "order": "OldestFirst", "limit": 400})["output"]
    for t in page.get("turn_headers") or page.get("turns") or []:
        turns += 1
        whole = call("talk.read.turn", {"room": room, "turn": t.get("turn")})["output"] if t.get("turn") else t
        msgs = whole.get("messages") or (whole.get("turn") or {}).get("messages") or t.get("messages") or []
        text = "\n".join((m.get("text") or "") for m in msgs)
        s = next((l[len("session: "):] for l in text.split("\n") if l.startswith("session: ")), "")
        door += s.startswith("door-start-")
        if t.get("end") != "Complete":
            left.append(s or "no session line")
        if s == session:
            by = ((whole.get("turn") or {}).get("row") or {}).get("author") or (whole.get("row") or {}).get("author") or (t.get("row") or {}).get("author")
            mine.append({"turn": t.get("turn"), "text": text, "end": t.get("end"), "by": by})
    after = page.get("next_after")
    if not after:
        break
print(json.dumps({"ok": True, "turns": turns, "mine": mine, "door": door, "left": left}))
PY

# THE STUB'S SHAPE: the landed check's stub harness (a launcher, its agent, the agent starts the kit's server)
cat > "$T/stub.py" <<PY
import json, os, subprocess, sys, time
sys.path.insert(0, "$m2")
from mcp_client import Red, Session, whole
entry, word, table = sys.argv[1:4]
if len(sys.argv) == 4:
    prompt = sys.stdin.read()
    a = subprocess.run([sys.executable, "-I", os.path.abspath(__file__), entry, word, table, "--agent"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, text=True)
    sys.stdout.write(f"the stub harness was handed {len(prompt)} characters; its agent said: {a.stdout.strip()}\n")
    sys.exit(a.returncode)
s = None
try:
    e = json.load(open(entry))["mcpServers"]["oneiron"]
    base = {k: os.environ[k] for k in ("PATH", "HOME", "USER", "LANG", "TERM") if k in os.environ}
    os.environ.clear(); os.environ.update(base)
    s = Session([e["command"]] + list(e.get("args") or []), 120)
    s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
    s.send("notifications/initialized", notify=True)
    r = s.call("notes_list", {"kind": "observation", "tag": None, "about": None, "count": 1}, json.loads(table))
    out = whole(s, r, "notes_list")
    print("the read answered " + str(out.get("answer")) + ", the quince word in it: " + ("yes" if word in json.dumps(out.get("output")) else "no"))
    time.sleep(2)   # the server stays a moment, as a harness's does for its session, so the watcher reads its tree
finally:
    if s is not None:
        s.close()
PY
STUB_SESSION=stub-$RANDOM$RANDOM; watch_start "$T/watch.stub"
( cd "$WS" && printf '%s' "The stub's one read ($STUB_SESSION)." | env -i PATH=/usr/bin:/bin HOME="$T/home" ONEIRON_SESSION="$STUB_SESSION" "$W" python3 -I "$T/stub.py" "$ENTRY" "$WORD" "$TABLE" ) > "$T/run.stub" 2> "$T/run.stub.err"; rc=$?
watch_stop
[ "$rc" = 0 ] || red "the wrapper around the stub harness exited $rc: $(first "$T/run.stub" "$T/run.stub.err")"
python3 -I "$T/tree.py" "$T/watch.stub" "$W" > "$T/tree.stub"; ts() { jget "$T/tree.stub" "$1"; }
[ "$(ts seen)" -ge 1 ] 2> /dev/null || red "the watcher saw no server of the stub harness"
[ "$(ts recognised)" = yes ] || red "the stub's tree is not read as one harness by same_harness: $(ts tree)"
[ "$(ts door_marks)" = 0 ] || red "the stub's server gave the door's own start (its mark in the key folder): $(ts marks)"
python3 -I "$T/room.py" "$PA" "$SEAT_A" "$KA" "$place" "$room" "$STUB_SESSION" > "$T/room.stub" 2> "$T/room.stub.err" || red "$(jget "$T/room.stub" why 2>/dev/null || first "$T/room.stub.err")"
python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); sys.exit(0 if len(d["mine"]) == 1 and d["door"] == 0 and not d["left"] else 1)' "$T/room.stub" \
  || red "the stub's run did not leave one start and none of the door's: $(first "$T/room.stub")"
grep -q 'the quince word in it: yes' "$T/run.stub" || red "the stub's read did not answer the quince word: $(first "$T/run.stub")"
echo "stub's shape: $(ts tree); the wrapper at generation $(ts wrapper_at), same_harness recognises it; one start for its session, none of the door's"

# THE REAL START: sol through the kit's wrapper, the task one line that names one read
real_cmd() { command -v "$1" 2> /dev/null || { [ -x "$HOME/.local/bin/$1" ] && echo "$HOME/.local/bin/$1"; }; }
for k in codex grok; do
  if c=$(real_cmd "$k"); then echo "real start ($k): UNRUN (its command is on this host, no login is made or copied: q139)"; else echo "real start ($k): UNRUN (no $k on this host; q139: no builder installs or signs in a harness)"; fi
done
SOL=$(real_cmd sol) || unrun "no sol on this host (PATH or ~/.local/bin): the real wrapped seat's first call was not measured"
ver=$("$(real_cmd prime-agent || echo prime-agent)" --version 2> /dev/null | head -1)
cat > "$T/recorder.py" <<'PY'
import os, sys, tempfile
data = sys.stdin.buffer.read()
open(sys.argv[1], "wb").write(data)
f = tempfile.TemporaryFile()
f.write(data); f.seek(0)
os.dup2(f.fileno(), 0)
os.execv(sys.argv[2], sys.argv[2:])
PY
TASK_LINE="In the Python REPL call the MCP server oneiron once: await mcp.call_tool(\"oneiron\", \"notes_list\", {\"args\": {\"kind\": \"observation\", \"tag\": None, \"about\": None, \"count\": 1}, \"place\": $TABLE}); answer with the title of the note it returns, one line, nothing else."
GOT=""; tries=0
while [ "$tries" -lt 3 ] && [ -z "$GOT" ]; do
  tries=$((tries + 1)); S=wrapped-$tries-$RANDOM$RANDOM
  watch_start "$T/watch.$tries"; t0=$(date +%s)
  ( cd "$WS" && printf '%s' "$TASK_LINE" | env -u ONEIRON_TABLE -u SSH_CONNECTION -u SSH_CLIENT -u SSH_TTY PATH="$(dirname "$SOL"):$PATH" ONEIRON_REPLY_VIEW=whole ONEIRON_SESSION="$S" timeout 900 "$W" python3 -I "$T/recorder.py" "$T/prompt.$tries" "$SOL" -t low --tools --small ) > "$T/real.$tries" 2> "$T/real.$tries.err"; rc=$?
  secs=$(( $(date +%s) - t0 )); watch_stop
  python3 -I "$T/tree.py" "$T/watch.$tries" "$W" > "$T/tree.$tries"
  python3 -I "$T/room.py" "$PA" "$SEAT_A" "$KA" "$place" "$room" "$S" > "$T/room.$tries" 2> "$T/room.$tries.err" || red "$(jget "$T/room.$tries" why 2>/dev/null || first "$T/room.$tries.err")"
  said=$(grep -F "$WORD" "$T/real.$tries" | head -1)
  echo "real start (sol) $tries of 3: sol (prime-agent $ver) through the sol kit's wrapper, $secs s, exit $rc; servers of the seat seen: $(jget "$T/tree.$tries" seen); the quince word said: $([ -n "$said" ] && echo yes || echo "no ($(tail -c 160 "$T/real.$tries" | tr '\n' ' '))")"
  [ -n "$said" ] && GOT=$tries
done
[ -n "$GOT" ] || unrun "the model made no call in three real starts of sol (the quince word never said; servers seen: $(for i in 1 2 3; do printf '%s ' "$(jget "$T/tree.$i" seen 2>/dev/null)"; done)); the real wrapped seat's first call was not measured"
i=$GOT; tj() { jget "$T/tree.$i" "$1"; }; rj() { jget "$T/room.$i" "$1"; }
P=$T/prompt.$i
python3 -I - "$P" "$TASK_LINE" "$WORD" "$TASK_ID" > "$T/prompt.$i.check" <<'PY' || red "the recorded prompt of start $i: $(cat "$T/prompt.$i.check")"
import re, sys
p, task, word, row = open(sys.argv[1]).read(), sys.argv[2], sys.argv[3], sys.argv[4]
HEAD, END, DOOR = "the start in parts: ", "the end of the start: ", "THE START AT THE DOOR"
why = []
if not p.endswith("\n\n" + task): why.append("it does not end with the task after one blank line")
RECALLS = "the vault recalls for "
# a start short enough for one part begins "the vault recalls for <person> (N lines):"; a longer one has its head in
# its first 1,000 characters and its end mark last (m3-start-cut-by-a-harness-still-whole); either way one start
if p.count(HEAD) > 1 or p.count(END) > 1 or p.count(RECALLS) > 1: why.append(f"it holds {p.count(HEAD)} heads, {p.count(END)} end marks and {p.count(RECALLS)} recalls, not one start")
if not (p.startswith(RECALLS) or re.search(r"^" + re.escape(HEAD) + r"\d+ characters in all", p[:1000], re.M)): why.append(f"it does not begin with a start: {p[:120]!r}")
if DOOR in p: why.append("it holds the door's start")
if word in p: why.append("the quince word stands in the start: the answer proves no call")
if f"- task {row} given to you by name at the table" not in p: why.append("the start does not name the row given to the seat")
print("; ".join(why) or f"{len(p)} characters: one start first ({len(p) - len(task) - 2} characters, the row w-sol by name in it), the task last, no quince word"); sys.exit(1 if why else 0)
PY
[ "$(tj seen)" -ge 1 ] 2> /dev/null || red "start $i: the model said the quince word, but the watcher saw no server of the seat"
python3 -I - "$T/room.$i" "$WORD" "$LEAD" > "$T/room.$i.check" <<'PY' || red "start $i, the seat's room: $(cat "$T/room.$i.check")"
import json, sys
d, word, person = json.load(open(sys.argv[1])), sys.argv[2], sys.argv[3]
why = []
if d["door"]: why.append(f"{d['door']} turns of the door's own start: a second start")
if len(d["mine"]) != 1: why.append(f"{len(d['mine'])} turns of the run's session, not one start")
elif word not in d["mine"][0]["text"]: why.append("the turn the hook end kept does not say the quince word")
elif d["mine"][0]["by"] != person: why.append(f"the run's turn is by {d['mine'][0]['by']}, not by the seat {person}")
elif d["mine"][0]["end"] != "Complete": why.append(f"the run's turn is {d['mine'][0]['end']}, not kept Complete")
if d["left"]: why.append(f"turns left open: {d['left']}")
print("; ".join(why) or f"turn {d['mine'][0]['turn'][:12]} of the run's session, by the seat, Complete, says the quince word; {d['turns']} turns in the room, none of the door's"); sys.exit(1 if why else 0)
PY
[ "$(tj door_marks)" = 0 ] || red "start $i: a second start: the seat's server gave the door's own start (its mark in the key folder while the run lasted: $(tj marks))"
[ "$(tj far)" = no ] || red "start $i: the seat's server ran with SSH_CONNECTION set, so the door took any open mark as the start (the SSH form) and same_harness was not what found it"
[ "$(tj recognised)" = yes ] || red "start $i: the real tree is not read as one harness by same_harness (a hole in hosts/node/src/hook.rs): $(tj tree); the wrapper at generation $(tj wrapper_at)"
sess=$(python3 -I -c 'import json, sys; s = json.load(open(sys.argv[1]))["sessions"]; print(s[0] or "none")' "$T/tree.$i")
case "$sess" in wrapped-*) bysess="the server's environment carries the wrapper's ONEIRON_SESSION ($sess), so start_given finds the start by that session as well as by same_harness" ;;
  *) bysess="the server's environment carries no ONEIRON_SESSION of the wrapper's and no SSH_CONNECTION, so start_given found the start by same_harness alone" ;; esac
echo "real start (sol): green: start $i of 3: the call through the door is under the seat: $(cat "$T/room.$i.check"); the key folder's open marks while it ran: $(tj marks) (none of the door's); the recorded prompt: $(cat "$T/prompt.$i.check")"
echo "real tree (sol): $(tj tree); the wrapper at generation $(tj wrapper_at) above the server (same_harness reads 2 to 6: recognised); $bysess"
echo "stub's tree:     $(ts tree); the wrapper at generation $(ts wrapper_at)"
echo "wrapped seat first call: green: a real sol seat's first call through the door (notes_list, the quince word said and kept in its turn) has exactly one start, the wrapper's, none of the door's, in start $i of 3; real tree to the wrapper $(tj wrapper_at) generations (stub $(ts wrapper_at)), recognised by same_harness; codex UNRUN, grok UNRUN"
