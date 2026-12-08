#!/usr/bin/env bash
# every_kit_door_start_keeps_its_turn.sh: A DOOR START ON ANY KIT KEEPS ITS TURN IN THE SEAT'S ROOM (row
# m3-every-kit-door-start-keeps-its-turn; q149 (1); the owner's line 4: continuity is the Engine; q43, q44: every attached
# seat has its own place and room). m3-sol-door-start-keeps-its-turn put ONEIRON_ROOM into the sol kit's MCP entry alone;
# the entries of claude-code, antigravity, codex and grok named no room, so a seat of those kits started bare (no wrapper,
# no hook) got the door's start and left NO turn in its room. Its OWN scratch vault on A (this machine) and B (a second
# host on this machine), a throwaway home, no unit, no lane or trial folder, no key printed or added, no model; no lead
# and no job is started. Five seats, one a kit (cc1 claude-code, ag1 antigravity, codex1, grok1, sol1), are attached as
# the lane attaches a builder (tools/m2/attach.sh), each with its own place and room. For each kit and each of its two
# forms (host A, and the ssh form: the server runs on the vault's host through ssh; codex, grok and sol by the kit's
# VAULT_HOST, claude-code and antigravity by their own second entry) the entry is taken from the kit as attach.sh
# prints it:
#   entry    the entry names the seat's room (ONEIRON_ROOM=<its room> among its variables, or on the ssh command line);
#   door     a bare stub harness (no wrapper, no hook, no harness, so no sign-in) starts the entry's server from the
#            entry's variables ALONE (its command, args and env, PATH and HOME), makes ONE call (people_read at the
#            seat's place): its reply (or the instructions) holds the door's start; the seat's room read back then, the
#            server still running, holds exactly ONE new start turn of the door's (session door-start-...), by the seat;
#            a SECOND call: its reply holds no start, and the room read back again holds no second start; once the
#            server ended its turn's end is printed.
# THE FAR MACHINE is a stub ssh on the check's PATH: it runs the far command here with a login's bare variables (HOME,
# PATH, USER, and SSH_CONNECTION as sshd sets it), so the server runs as at the far end of an ssh. Real starts: codex
# and grok UNRUN by name (q139: no builder installs or signs in a harness); claude-code, antigravity and sol are started
# here by the stub alone (sol's real bare start: tools/m3/sol_door_start_keeps_its_turn.sh). A kit whose entry names no
# room is printed NOT MENDED by name, its bare start measured as it is (the start given, no turn in the room): Claude
# Code's, which this row leaves without the room (the piece's own way: with the room in .mcp.json the rehearsal,
# tools/m2/rehearse.sh, finds the lead's result in the door's start turn, not the hooks' turn its step 7 counts; the
# row's question row names it), is NOT MENDED by name and the check stays green; any other kit NOT MENDED is red. With
# no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/every_kit_door_start_keeps_its_turn.sh [--keep]
# One line a kit and form, then the last line: "every kit door start keeps its turn: green: ..." or "every kit door
# start keeps its turn: red, <first unexpected answer>"; exit 0, 1 (red), 2 (an argument other than --keep: this usage).
# M3 piece: q149 (1)
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "every kit door start keeps its turn: red, $1"; exit 1; }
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
# ssh on the PATH of tools/m3/every_kit_door_start_keeps_its_turn.sh: notes each call (its host), then plays the far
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
echo "far machine: a stub ssh on the PATH that runs the far command here with a login's bare variables and SSH_CONNECTION as sshd sets it"

# THE ROOM: <program> <door> <key> <place> <room>: as the seat, every turn of its room: the door's own starts
# ("door-start-" sessions) with their author, end and first line; one JSON line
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
turns, doors, after = 0, [], None
while True:
    page = call("talk.read.room", {"room": room, "after": after, "rows": 200, "order": "OldestFirst", "limit": 400})["output"]
    for t in page.get("turn_headers") or page.get("turns") or []:
        turns += 1
        whole = call("talk.read.turn", {"room": room, "turn": t.get("turn")})["output"] if t.get("turn") else t
        msgs = whole.get("messages") or (whole.get("turn") or {}).get("messages") or t.get("messages") or []
        text = "\n".join((m.get("text") or "") for m in msgs)
        s = next((l[len("session: "):] for l in text.split("\n") if l.startswith("session: ")), "")
        by = ((whole.get("turn") or {}).get("row") or {}).get("author") or (whole.get("row") or {}).get("author") or (t.get("row") or {}).get("author")
        if s.startswith("door-start-"):
            doors.append({"turn": t.get("turn"), "session": s, "by": by, "end": t.get("end"), "opened": text.split("\n", 1)[0][:120]})
    after = page.get("next_after")
    if not after:
        break
print(json.dumps({"ok": True, "turns": turns, "doors": doors}))
PY

# THE BARE STUB: <entry file> <place> <room> <out>: the entry's server started from its variables alone, one call, the
# room read, a second call, the room read again, the server ended, the room read once more; one JSON line
cat > "$T/stub.py" <<PY
import json, os, subprocess, sys, tomllib
sys.path.insert(0, "$m2")
from mcp_client import Red, Session
entry, place, room, key, door, program, path = sys.argv[1:8]
DOOR = "THE START AT THE DOOR"
def room_now():
    r = subprocess.run(["python3", "-I", "$T/room.py", program, door, key, place, room], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                       env={"PATH": "/usr/bin:/bin"})
    try:
        d = json.loads(r.stdout)
    except ValueError:
        raise Red(f"the room was not read: {(r.stdout or r.stderr).strip()[:300]}")
    if not d.get("ok"): raise Red(d.get("why"))
    return d
s, out = None, {}
try:
    if entry.endswith(".toml"):
        e = tomllib.load(open(entry, "rb"))["mcp_servers"]["oneiron"]
    else:
        e = json.load(open(entry))["mcpServers"]["oneiron"]
    told = {k: str(v) for k, v in (e.get("env") or {}).items()}
    os.environ.clear(); os.environ.update({"PATH": path, "HOME": "$T/home"}, **told)
    before = room_now()
    s = Session([e["command"]] + list(e.get("args") or []), 120)
    init = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-bare", "version": "1"}})
    s.send("notifications/initialized", notify=True)
    out["pid"] = s.p.pid
    out["instructions"] = DOOR in json.dumps(init)
    calls = []
    for i in (1, 2):
        r = s.call("people_read", None, json.loads(place))
        texts = [c.get("text") or "" for c in r.get("content") or [] if c.get("type") == "text"]
        # a first reply over the budget comes in parts and holds the start INSIDE its one first text, on its first line
        # after the part's words (row hole-reply-budget-with-the-door-start); one within it, as a second text
        line = texts[0].split("\n", 1)[0] if texts else ""
        inline = [line.split("] ", 1)[1][:160]] if line.startswith("[reply_more: ") and "] " + DOOR in line else []
        calls.append({"error": bool(r.get("isError")), "first": texts[0][:200] if texts else "", "starts": inline + [t.split("\n", 1)[0][:160] for t in texts[1:] if t.startswith(DOOR)],
                      "room": room_now()})
    out["calls"] = calls
    s.close(); s = None
    out["before"], out["ended"] = before, room_now()
except (Red, OSError, KeyError, ValueError, tomllib.TOMLDecodeError) as x:
    out["red"] = f"{type(x).__name__}: {x}"
finally:
    if s is not None: s.close()
print(json.dumps(out))
PY

# the entry of a kit's form, from the kit as attach.sh prints it: <kind> <form a|s> <kit> <workspace>: writes the entry
# where the harness reads it and prints its path
entry_of() {
  local k=$1 f=$2 kit=$3 ws=$4 at file mark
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
# names_room <entry> <room>: whether the entry tells its server the seat's room (its env, args or ssh command line)
names_room() { python3 -I - "$1" "$2" <<'PY'
import json, shlex, sys, tomllib
path, room = sys.argv[1:3]
e = tomllib.load(open(path, "rb"))["mcp_servers"]["oneiron"] if path.endswith(".toml") else json.load(open(path))["mcpServers"]["oneiron"]
env = {k: str(v) for k, v in (e.get("env") or {}).items()}
words = [w for a in e.get("args") or [] for w in (shlex.split(a) if e.get("command") == "ssh" else [a])]
named = env.get("ONEIRON_ROOM") == room or f"ONEIRON_ROOM={room}" in words
where = "its env" if env.get("ONEIRON_ROOM") == room else ("the ssh command line" if e.get("command") == "ssh" else "the words of " + e.get("command", "?"))
print(f"{e.get('command')}: ONEIRON_ROOM={room[:12]}... in {where}" if named else f"{e.get('command')}: no ONEIRON_ROOM of the seat's room among {sorted(set(list(env) + [w.split('=')[0] for w in words if w.startswith('ONEIRON_')]))}")
sys.exit(0 if named else 1)
PY
}
# judge <stub out> <person> [unmended]: one line, exit 1 with the reason
cat > "$T/judge.py" <<'PY'
import json, sys
d, person, unmended = json.load(open(sys.argv[1])), sys.argv[2], sys.argv[3:] == ["unmended"]
if "red" in d: print(d["red"]); sys.exit(1)
c1, c2, why = d["calls"][0], d["calls"][1], []
old = {x["turn"] for x in d["before"]["doors"]}
new1 = [x for x in c1["room"]["doors"] if x["turn"] not in old]
new2 = [x for x in c2["room"]["doors"] if x["turn"] not in old]
newe = [x for x in d["ended"]["doors"] if x["turn"] not in old]
if c1["error"] or c2["error"]: why.append(f"a call came back as an error: {c1['first'] if c1['error'] else c2['first']}")
given = len(c1["starts"]) + (1 if d["instructions"] else 0)
if given != 1: why.append(f"the door gave its start {given} times by the first call (first reply {len(c1['starts'])}, instructions {d['instructions']}), not once")
if c2["starts"]: why.append("the second reply holds the door's start again")
if unmended:
    news = len(new1) + len(new2) + len(newe)
    if news: why.append(f"the entry names no room, yet the seat's room holds {news} new turns of the door's")
    if why: print("; ".join(why)); sys.exit(1)
    print(f"first call through the door: the start given ({(c1['starts'] or ['instructions'])[0][:90]}...); the seat's room read back after each call and after the server ended: NO turn of the door's start ({len(d['ended']['doors'])} door turns in all): the start is not kept")
    sys.exit(0)
if len(new1) != 1: why.append(f"after the first call the seat's room holds {len(new1)} new start turns of the door's, not one: {[x['session'] for x in new1]}")
else:
    t = new1[0]
    if t["by"] != person: why.append(f"the door's turn is by {t['by']}, not the seat {person}")
    if not t["opened"].startswith("turn started with the vault's recall"): why.append(f"the door's turn opens with {t['opened']!r}, not the start's words")
if len(new2) != 1: why.append(f"after the second call the room holds {len(new2)} new start turns of the door's: a second start" if len(new2) > 1 else f"after the second call the room holds {len(new2)} new start turns of the door's")
if len(newe) != 1: why.append(f"once the server ended the room holds {len(newe)} new start turns of the door's")
if why: print("; ".join(why)); sys.exit(1)
t, e = new1[0], newe[0]
where = "the first reply" if c1["starts"] else "the instructions"
print(f"first call through the door: {where} holds the start ({(c1['starts'] or ['instructions'])[0][:90]}...); the seat's room read back: ONE start turn, {t['turn'][:12]} of session {t['session'][:40]}, by the seat, {t['end']}; second call: no start in its reply, no second start in the room ({len(c2['room']['doors'])} door turns in all); server ended: the turn {e['end']}")
PY

GREEN=(); NOT=(); LEFT=(); NOT_YET=claude-code   # NOT_YET: the kit this row leaves without the room (its question row)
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
    ws=$T/ws-$k-$f; mkdir -p "$ws"
    entry=$(entry_of "$k" "$f" "$T/kit.$k.$f" "$ws") || red "$k, $form: the kit holds no MCP entry line: $(first "$T/kit.$k.$f")"
    mode=""; told=$(names_room "$entry" "$room") || mode=unmended
    path=/usr/bin:/bin; [ "$f" = s ] && path=$T/sshbin:/usr/bin:/bin
    : > "$T/ssh.log"
    ( cd "$ws" && env -i PATH=/usr/bin:/bin HOME="$T/home" python3 -I "$T/stub.py" "$entry" "$place" "$room" "$KA" "$SEAT_A" "$PA" "$path" ) > "$T/stub.$k.$f" 2> "$T/stub.$k.$f.err"
    [ -s "$T/stub.$k.$f" ] || red "$k, $form: the bare stub said nothing: $(first "$T/stub.$k.$f.err")"
    if [ "$f" = s ]; then [ -s "$T/ssh.log" ] || red "$k, $form: the entry's server did not run through ssh"; fi
    got=$(python3 -I "$T/judge.py" "$T/stub.$k.$f" "$P" $mode) || red "$k, $form: $got"
    if [ -n "$mode" ]; then
      echo "$k, $form: NOT MENDED: the entry names no room ($told); $got"
      if [ "$k" = "$NOT_YET" ]; then LEFT+=("$k ($form)"); else NOT+=("$k ($form)"); fi
    else
      echo "$k, $form: entry $told; $got"; GREEN+=("$k ($form)")
    fi
  done
done
for k in codex grok; do
  if command -v "$k" > /dev/null 2>&1 || [ -x "$HOME/.local/bin/$k" ]; then echo "real start ($k): UNRUN (its command is on this host, no login is made or copied: q139)"
  else echo "real start ($k): UNRUN (no $k on this host; q139: no builder installs or signs in a harness)"; fi
done
[ ${#NOT[@]} = 0 ] || red "NOT MENDED: ${NOT[*]}: their entries name no room (green: ${GREEN[*]:-none})"
echo "every kit door start keeps its turn: green: ${#GREEN[@]} of 10 kit forms ($(printf '%s, ' "${GREEN[@]}" | sed 's/, $//')): a server started from the entry's variables alone gave the start at the first call through the door, the seat's room holds ONE start turn of the door's, by the seat, and no second start after the second call$([ ${#LEFT[@]} = 0 ] || printf '; NOT MENDED by name: %s (its entry names no room: the start given, no turn kept; the row'"'"'s question row)' "$(printf '%s, ' "${LEFT[@]}" | sed 's/, $//')"); codex UNRUN, grok UNRUN (real starts)"
