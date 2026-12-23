#!/usr/bin/env bash
# door_start_joins_the_seats_open_turn.sh: A DOOR START JOINS THE TURN THE SEAT'S HOOK START OPENED IN ITS ROOM (row
# m3-door-start-joins-the-seats-open-turn; q156 (a); the owner's line 4: continuity is the Engine; q43, q44: one seat a
# room). The join key is the ROOM: a kit's MCP server told the seat's room (ONEIRON_ROOM) that finds a live hook start
# whose turn stands open in that room joins it and gives no start of its own, whatever the processes' kinship; a hook
# start that finds the door's start turn open in its room takes it as the seat's turn; ONE turn at hook end, its wrote
# line naming the seat's write through the door. Its OWN scratch vault on A (this machine) and B (a second host on this
# machine), a throwaway home, no unit, no lane or trial folder, no key printed or added, no model; no lead and no job
# is started. Five seats, one a kit (cc1 claude-code, ag1 antigravity, codex1, grok1, sol1), are attached as the lane
# attaches a builder (tools/m2/attach.sh), each with its own place and room. For each kit with a hook and each of its
# two forms (host A, and the ssh form through a stub ssh on the PATH that runs the far command here with a login's bare
# variables) and each order, the hook and the door are SEPARATE processes (two stub harnesses, one runs the kit's hook
# lines as the kit prints them, the other starts the entry's server from the entry's variables ALONE; they share only
# this check as a grandparent):
#   hook first   hook start; the door (its first call: no start in its reply); a write through the door (notes_create);
#                hook end; the server ended: the seat's room holds ONE new turn, by the seat, Complete, whose wrote line
#                names the write
#   door first   the door (its first call gives the start: its turn opened); hook start (it says the start was given at
#                the door); a write through the door; hook end; the server ended: the same ONE turn
# sol (no hook): the door's own start keeps its turn: ONE new turn of the door's session, the write named in it. Then,
# unedited, tools/m3/every_kit_door_start_keeps_its_turn.sh (green, no NOT MENDED line) and tools/m2/rehearse.sh (exit
# 0) run with the same program. With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/door_start_joins_the_seats_open_turn.sh [--keep]
# One line a kit, form and order, then the last line: "door start joins the seat's open turn: green" or "door start
# joins the seat's open turn: red, <first unexpected answer>"; exit 0, 1 (red), 2 (an argument other than --keep).
# M3 piece: q156 (a)
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "door start joins the seat's open turn: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
KITS=(claude-code antigravity codex grok sol); declare -A NAME=([claude-code]=cc1 [antigravity]=ag1 [codex]=codex1 [grok]=grok1 [sol]=sol1)
for k in "${KITS[@]}"; do lane_builder "${NAME[$k]}" || red "the seat ${NAME[$k]} ($k) was not attached: $WHY"; done
echo "seated: $(for k in "${KITS[@]}"; do printf '%s (%s) %s, ' "${NAME[$k]}" "$k" "$(person_of "${NAME[$k]}" | cut -c1-12)"; done)each at a place of its own with its own room"

# THE FAR MACHINE: a stub ssh that runs the far command here with a login's bare variables
VH=vault-host
mkdir -p "$T/sshbin" "$T/home"; : > "$T/ssh.log"
cat > "$T/sshbin/ssh" <<PY
#!/usr/bin/env python3
# ssh on the PATH of tools/m3/door_start_joins_the_seats_open_turn.sh: notes each call (its host), then plays the far
# machine: the far command runs here under sh with a login's bare variables, SSH_CONNECTION as sshd sets it
import os, sys
a, i = sys.argv[1:], 0
while i < len(a) and a[i].startswith("-"):
    i += 2 if a[i] in ("-o", "-p", "-i", "-l", "-F", "-J", "-E", "-b", "-c", "-D", "-L", "-R", "-S", "-W", "-w", "-m", "-Q", "-O", "-e", "-B", "-I") else 1
host, cmd = (a[i] if i < len(a) else ""), " ".join(a[i + 1:])
with open("$T/ssh.log", "a") as f:
    f.write(host + "\n")
os.execve("/bin/sh", ["sh", "-c", cmd], {"PATH": "/usr/bin:/bin", "HOME": "$T/home", "USER": os.environ.get("USER", ""),
                                         "SSH_CONNECTION": "127.0.0.1 50022 127.0.0.1 22", "SSH_CLIENT": "127.0.0.1 50022 22"})
PY
chmod 755 "$T/sshbin/ssh"

# THE ROOM: <program> <door> <key> <place> <room>: as the seat, every turn of its room with its session, author, end
# and whole text; one JSON line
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
        text = "".join((m.get("text") or "") for m in msgs)
        s = next((l[len("session: "):] for l in text.split("\n") if l.startswith("session: ")), "")
        by = ((whole.get("turn") or {}).get("row") or {}).get("author") or (whole.get("row") or {}).get("author") or (t.get("row") or {}).get("author")
        end = (whole.get("turn") or {}).get("end") or whole.get("end") or t.get("end")
        turns.append({"turn": t.get("turn"), "session": s, "by": by, "end": end, "text": text})
    after = page.get("next_after")
    if not after:
        break
print(json.dumps({"ok": True, "turns": turns}))
PY

# THE TWO STUB HARNESSES, each its own process below the run: "hook" runs the kit's hook lines it is handed, each a
# child of its own; "door" starts the entry's server from the entry's variables alone and makes the calls it is handed
cat > "$T/agent.py" <<PY
import json, os, subprocess, sys, tomllib
sys.path.insert(0, "$m2")
from mcp_client import Red, Session, whole_view
mode = sys.argv[1]
def answer(d):
    sys.stdout.write(json.dumps(d) + "\n"); sys.stdout.flush()
if mode == "hook":
    for line in sys.stdin:
        c = json.loads(line)
        r = subprocess.run(c["argv"], input=c.get("stdin", ""), env=c["env"], cwd=c["cwd"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
        answer({"code": r.returncode, "out": r.stdout, "err": r.stderr})
    sys.exit(0)
entry, path = sys.argv[2:4]
e = tomllib.load(open(entry, "rb"))["mcp_servers"]["oneiron"] if entry.endswith(".toml") else json.load(open(entry))["mcpServers"]["oneiron"]
os.environ.clear(); os.environ.update({"PATH": path, "HOME": "$T/home"}, **{k: str(v) for k, v in (e.get("env") or {}).items()})
s = None
for line in sys.stdin:
    c = json.loads(line)
    try:
        if c["op"] == "open":
            s = Session(whole_view([e["command"]] + list(e.get("args") or [])), 120)
            init = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-door", "version": "1"}})
            s.send("notifications/initialized", notify=True)
            answer({"pid": s.p.pid, "instructions": "THE START AT THE DOOR" in json.dumps(init)})
        elif c["op"] == "call":
            r = s.call(c["tool"], c["args"], c["place"])
            texts = [x.get("text") or "" for x in r.get("content") or [] if x.get("type") == "text"]
            answer({"error": bool(r.get("isError")), "texts": texts, "structured": r.get("structuredContent")})
        elif c["op"] == "close":
            s.close(); s = None
            answer({"closed": True})
    except (Red, OSError, ValueError, KeyError) as x:
        answer({"red": f"{type(x).__name__}: {x}"})
if s is not None: s.close()
PY

# ONE RUN: <spec> <entry> <path> <order> <place> <room> <key> <person> <cwd>: one JSON line
cat > "$T/run.py" <<PY
import json, os, subprocess, sys, time
spec, entry, path, order, place, room, key, person, cwd = sys.argv[1:10]
spec = json.load(open(spec))
DOOR, GIVEN = "THE START AT THE DOOR", "the start of this session was given at the door"
def room_now():
    r = subprocess.run(["python3", "-I", "$T/room.py", "$PA", "$SEAT_A", key, place, room], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env={"PATH": "/usr/bin:/bin"})
    d = json.loads(r.stdout)
    if not d.get("ok"): raise SystemExit(json.dumps({"red": d.get("why")}))
    return d["turns"]
def ask(p, c):
    p.stdin.write(json.dumps(c) + "\n"); p.stdin.flush()
    line = p.stdout.readline()
    if not line: raise SystemExit(json.dumps({"red": f"a stub harness ended without answering {json.dumps(c)[:200]}"}))
    d = json.loads(line)
    if "red" in d: raise SystemExit(json.dumps({"red": d["red"]}))
    return d
bare = {"PATH": "/usr/bin:/bin", "HOME": "$T/home"}
hook = subprocess.Popen(["python3", "-I", "$T/agent.py", "hook"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1, env=bare)
door = subprocess.Popen(["python3", "-I", "$T/agent.py", "door", entry, path], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1, env=bare, cwd=cwd)
before = {t["turn"] for t in room_now()}
out, why = {"order": order}, []
P = json.loads(place)
note = {"kind": "result", "title": f"the seat's result, {order}", "text": f"written through the door, {order}", "tags": [], "about": [],
        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
def hook_start():
    h = ask(hook, dict(spec["start"], cwd=cwd))
    # a kit's hook line that writes the start to recall.txt (Claude Code's): what it printed is there
    if os.path.exists(os.path.join(cwd, "recall.txt")):
        h["out"] += open(os.path.join(cwd, "recall.txt")).read()
    out["hook_start"] = (h["out"] + h["err"])[:300]
    if h["code"] != 0 or "oneiron hook:" in h["err"] or "oneiron-seat:" in h["err"]: why.append(f"hook start: exit {h['code']}: {(h['err'] or h['out'])[:300]}")
    return h
def first_call():
    ask(door, {"op": "open"})
    r = ask(door, {"op": "call", "tool": "people_read", "args": None, "place": P})
    if r["error"]: why.append(f"the door's first call was an error: {r['texts'][:1]}")
    return [t for t in r["texts"][1:] if t.startswith(DOOR)]
if order == "hook first":
    hook_start()
    starts = first_call()
    out["door_starts"] = len(starts)
    if starts: why.append(f"the door gave a start of its own beside the hook's: {starts[0][:200]!r}")
else:
    starts = first_call()
    out["door_starts"] = len(starts)
    if len(starts) != 1: why.append(f"the door gave {len(starts)} starts at its first call, not one")
if order == "door first":
    h = hook_start()
    if GIVEN not in h["out"]: why.append(f"the hook start does not say the start was given at the door: {h['out'][:200]!r}")
w = ask(door, {"op": "call", "tool": "notes_create", "args": note, "place": P})
made = (w.get("structured") or {})
if not made:
    try:
        made = json.loads(w["texts"][0])
    except (ValueError, IndexError):
        made = {}
wrote = (made.get("output") or {}).get("note") or ""
if w["error"] or not wrote: why.append(f"the write through the door: {w['texts'][:1]}")
out["write"] = wrote
if "end" in spec:
    e = ask(hook, dict(spec["end"], cwd=cwd))
    out["hook_end"] = (e["out"] + e["err"])[:300]
    if e["code"] != 0 or "oneiron hook:" in e["err"]: why.append(f"hook end: exit {e['code']}: {(e['err'] or e['out'])[:300]}")
ask(door, {"op": "close"})
door.stdin.close(); hook.stdin.close(); door.wait(timeout=60); hook.wait(timeout=60)
time.sleep(0.2)
new = [t for t in room_now() if t["turn"] not in before]
out["turns"] = [{"turn": t["turn"][:12], "session": t["session"][:40], "end": t["end"], "by_seat": t["by"] == person,
                 "wrote": [l for l in t["text"].split("\n") if l.startswith("wrote: ")]} for t in new]
if len(new) != 1: why.append(f"the seat's room holds {len(new)} new turns, not ONE: {json.dumps(out['turns'])[:600]}")
else:
    t = new[0]
    if t["by"] != person: why.append(f"the turn is by {t['by']}, not the seat")
    if t["end"] != "Complete": why.append(f"the turn is {t['end']}, not Complete")
    if wrote and not any(l.startswith("wrote: ") and wrote in l for l in t["text"].split("\n")): why.append(f"the turn's wrote line does not name the write {wrote[:12]}: {out['turns'][0]['wrote']}")
    if spec.get("door_only") and not t["session"].startswith("door-start-"): why.append(f"the turn is of session {t['session']!r}, not the door's own start")
out["why"] = why
print(json.dumps(out))
PY

# the entry of a kit's form, from the kit as attach.sh prints it: <kind> <form a|s> <kit> <workspace>
entry_of() {
  local k=$1 f=$2 kit=$3 ws=$4 file mark
  case "$k" in
    claude-code) file=$ws/.mcp.json; [ "$f" = a ] && mark='MCP config (Claude Code: .mcp.json' || mark='MCP config for a harness on another machine' ;;
    antigravity) file=$ws/.agents/plugins/oneiron-vault/mcp_config.json; [ "$f" = a ] && mark='mcp_config.json, for a harness on A' || mark='mcp_config.json, for a harness on another machine' ;;
    sol) file=$ws/.prime/agent/settings.json; mark="two files in the seat's workspace" ;;
    *) file=$ws/.$k/config.toml; mark="two files in the seat's workspace" ;;
  esac
  mkdir -p "$(dirname "$file")"
  m=$mark awk 'f{print;exit} index($0, ENVIRON["m"]) {f=1}' "$kit" > "$file"
  [ -s "$file" ] || return 1
  echo "$file"
}
# the hook lines of a kit's form, as the kit prints them: <kind> <form> <kit> <path> <workspace> > spec (JSON)
hooks_of() { python3 -I - "$@" "$T" <<'PY'
import json, shlex, sys
k, f, kit, path, ws, T = sys.argv[1:7]
lines = open(kit).read().split("\n")
after = lambda mark: next(lines[i + 1] for i, l in enumerate(lines) if mark in l)
TASK, RESULT, SID = f"the seat's task of {k}: fold the heron ledger", "the heron ledger is folded; the result is in the vault", f"stub-{k}-{f}"
env = {"PATH": path, "HOME": f"{T}/home"}
if k == "claude-code":
    four = next(l for l in lines if l.startswith("export ONEIRON_DOOR="))
    if f == "a":
        h1, h2 = next(l for l in lines if " hook start --query " in l and not l.startswith("ssh ")), next(l for l in lines if l.rstrip().endswith(" hook end") and "ssh " not in l)
        start, end = f"{four}; {h1}", f"{four}; {h2}"
    else:
        i = next(i for i, l in enumerate(lines) if l.startswith("the two hook lines from another machine"))
        start, end = lines[i + 1], lines[i + 2]
    e = dict(env, TASK=TASK, RESULT=RESULT)
    spec = {"start": {"argv": ["bash", "-c", start], "env": e}, "end": {"argv": ["bash", "-c", end], "env": e}}
elif k == "antigravity":
    hooks = json.loads(after("hooks.json, for a harness on A" if f == "a" else "hooks.json, for a harness on another machine"))["oneiron"]
    tp = f"{ws}/transcript.jsonl"
    open(tp, "w").write(json.dumps({"type": "USER_INPUT", "content": TASK}) + "\n" + json.dumps({"type": "PLANNER_RESPONSE", "content": RESULT}) + "\n")
    spec = {"start": {"argv": ["sh", "-c", hooks["PreInvocation"][0]["command"]], "env": env, "stdin": json.dumps({"conversationId": SID, "lastUserInput": TASK})},
            "end": {"argv": ["sh", "-c", hooks["Stop"][0]["command"]], "env": env, "stdin": json.dumps({"conversationId": SID, "lastUserInput": TASK, "transcriptPath": tp})}}
elif k in ("codex", "grok"):
    seat = json.loads(next(l for l in lines if l.startswith("SEAT = "))[len("SEAT = "):])
    def line(event):
        if seat.get("host"):
            far = "env " + " ".join(shlex.quote(f"{a}={b}") for a, b in seat["env"].items()) + " " + shlex.quote(seat["program"]) + " hook " + event
            return ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", seat["host"], far], env
        return [seat["program"], "hook", event], dict(env, **seat["env"])
    (a1, e1), (a2, e2) = line("start"), line("end")
    spec = {"start": {"argv": a1, "env": e1, "stdin": json.dumps({"prompt": TASK, "session_id": SID})},
            "end": {"argv": a2, "env": e2, "stdin": json.dumps({"asked": TASK, "said": RESULT, "session_id": SID})}}
else:
    spec = {"door_only": True}
print(json.dumps(spec))
PY
}

GREEN=()
for k in "${KITS[@]}"; do
  n=${NAME[$k]}; P=$(person_of "$n"); place=$(rec "$n" place); room=$(rec "$n" room)
  KA=$FA/lead-$n; KB=$TB/lead-$n; COMPANY=$place; ROOM=$room; LEAD=$P; OWNER=owner; A_VAULT=scratch; M1_HOST_B=""
  HARNESS=$k kit "$n" > "$T/kit.$k.a" 2> "$T/kit.$k.a.err" || red "$k: the kit did not print: $(first "$T/kit.$k.a.err")"
  case "$k" in
    codex|grok|sol) HARNESS=$k VAULT_HOST=$VH kit "$n" > "$T/kit.$k.s" 2> "$T/kit.$k.s.err" || red "$k: the ssh form of the kit did not print: $(first "$T/kit.$k.s.err")" ;;
    *) cp "$T/kit.$k.a" "$T/kit.$k.s" ;;
  esac
  for f in a s; do
    form=$([ "$f" = a ] && echo "host A form" || echo "ssh form")
    path=/usr/bin:/bin; [ "$f" = s ] && path=$T/sshbin:/usr/bin:/bin
    orders=("hook first" "door first"); [ "$k" = sol ] && orders=("no hook")
    for o in "${orders[@]}"; do
      ws=$T/ws-$k-$f-${o// /-}; mkdir -p "$ws"
      entry=$(entry_of "$k" "$f" "$T/kit.$k.$f" "$ws") || red "$k, $form: the kit holds no MCP entry line"
      grep -q "ONEIRON_ROOM" "$entry" || red "$k, $form: the entry names no room: $(head -c 300 "$entry")"
      hooks_of "$k" "$f" "$T/kit.$k.$f" "$path" "$ws" > "$ws/spec.json" 2> "$ws/spec.err" || red "$k, $form: the kit's hook lines were not found: $(first "$ws/spec.err")"
      : > "$T/ssh.log"
      ( cd "$ws" && env -i PATH=/usr/bin:/bin HOME="$T/home" python3 -I "$T/run.py" "$ws/spec.json" "$entry" "$path" "$o" "$place" "$room" "$KA" "$P" "$ws" ) > "$ws/run.out" 2> "$ws/run.err"
      [ -s "$ws/run.out" ] || red "$k, $form, $o: the run said nothing: $(first "$ws/run.err")"
      if [ "$f" = s ]; then [ -s "$T/ssh.log" ] || red "$k, $form, $o: nothing ran through ssh"; fi
      got=$(python3 -I - "$ws/run.out" <<'PY'
import json, sys
d = json.loads(open(sys.argv[1]).read().strip().splitlines()[-1])
if "red" in d: print(d["red"]); sys.exit(1)
if d["why"]: print("; ".join(d["why"])); sys.exit(1)
t = d["turns"][0]
print(f"one turn in the seat's room, {t['turn']} of session {t['session'][:30]}, by the seat, {t['end']}, its wrote line names the write {d['write'][:12]} ({'the door gave no start of its own' if d['order'] == 'hook first' else ('the hook took the door start' if d['order'] == 'door first' else 'own start kept')})")
PY
) || red "$k, $form, $o: $got"
      echo "$k, $form, $o: $got"; GREEN+=("$k ($form, $o)")
    done
  done
done
# the checks that pass as written, unedited, with the same program
M1_PROGRAM=$PA bash "$here/every_kit_door_start_keeps_its_turn.sh" > "$T/every.out" 2>&1; ev=$?
[ $ev = 0 ] || red "every_kit_door_start_keeps_its_turn.sh exit $ev: $(tail -1 "$T/every.out")"
grep -q "NOT MENDED" "$T/every.out" && red "every_kit_door_start_keeps_its_turn.sh prints NOT MENDED: $(grep -m1 'NOT MENDED' "$T/every.out" | cut -c1-300)"
echo "every_kit_door_start_keeps_its_turn.sh: exit 0, no NOT MENDED: $(tail -1 "$T/every.out" | cut -c1-200)"
( unset M1_HOST_B; M1_PROGRAM=$PA bash "$m2/rehearse.sh" ) > "$T/rehearse.out" 2>&1; rv=$?
[ $rv = 0 ] || red "tools/m2/rehearse.sh exit $rv: $(tail -1 "$T/rehearse.out" | cut -c1-600)"
echo "tools/m2/rehearse.sh: exit 0: $(tail -1 "$T/rehearse.out" | cut -c1-200)"
echo "door start joins the seat's open turn: green: ${#GREEN[@]} runs (claude-code, antigravity, codex, grok: host A and ssh forms, hook first and door first: ONE turn in the seat's room naming the write; sol: own start kept)"
