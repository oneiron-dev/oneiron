#!/usr/bin/env bash
# move_in_ssh_form.sh: A COMPANY'S MOVE-IN PRINTS THE SSH FORM OF ITS KIT (row m3-move-in-prints-the-ssh-form; q90 (2) and
# (3), left by m3-kits-ssh-form-for-wrapper-harnesses). tools/m3/move_company_in.sh takes ONE parameter that names the
# vault's host (--vault-host, VAULT_HOST when sourced; a parameter, never a name in the tree) and hands it to the kit as
# tools/m2/attach.sh --vault-host does, so the kit it writes for codex, grok and sol is the ssh form. Its OWN scratch vault
# on A (this machine) and B (a second host on this machine), a throwaway home, no unit, no lane or trial folder, no key
# printed, added or authorized, no known_hosts line, no ssh setting of a real account changed, no model, no lead started.
# THE FAR MACHINE is played as tools/m3/kits_ssh_form.sh plays it: ssh to itself when this machine reaches its own name in
# BatchMode with a host key it already knows (an `ssh` on the check's PATH notes each call and runs the real one), else a
# stub ssh that runs the command here (KITS_SSH_FORM_STUB=1 takes the stub). Three companies move in, one a harness, each
# with a handover in its folder. For each of codex, grok and sol:
#   same      the move with no parameter prints what the head printed, byte for byte: its lines are the head's (the start
#             line by the head's own template) and its kit is attach.sh's host A form; run again with no parameter after
#             the ssh form, the kit is the first run's again, byte for byte;
#   kit       the move with the parameter writes the ssh form (attach.sh's kit with the vault's host): its MCP entry runs ssh
#             to the vault's host, its wrapper names the host, no Owner's door; codex's entry names env_vars =
#             ["SSH_AUTH_SOCK"]; its start line runs hook start on the vault's host through ssh; the other lines unchanged;
#   mcp       the ssh form's MCP entry, started as the harness starts it, answers initialize, tools/list and ONE tool call
#             (people_read at the company's place) as the lead, through ssh, the same bytes as the host A form's. THE SAME
#             STATE (row m3-move-in-ssh-form-holds-the-door-start, the hold of tools/m3/kits_ssh_form.sh): an entry that
#             names the seat's room gives its session a door start whose turn is kept in the room when the session ends, so
#             the host A form's session is held open after its answer (its door's start not ended, its turn not kept)
#             until the ssh form's session has answered and ended; only then does it end. The hold is the session's
#             alone, so it holds as well for an entry that names no room. Each comparison below with the host A form's
#             bytes (the short list's, the second machine's) is made the same way;
#   hooks     the ssh form's wrapper around a stand-in harness (no model) runs hook start and hook end through ssh: the
#             recall shows the company's handover and the turn is kept Complete in the company's room; the move's start
#             line, run as printed, answers the recall through ssh too.
# CODEX'S SHORT LIST (q90 (3)): codex hands an MCP server only HOME, LOGNAME, PATH, SHELL, USER, LANG, LC_ALL, TERM, TMPDIR
# and TZ of its own variables, and those its entry names in env_vars. With the key held only in an agent (a throwaway
# ssh-agent that holds the account's own key, an ssh that reads no key file and no ssh setting of the account), the codex
# entry's call made under env -i with that short list is refused, and with the short list and SSH_AUTH_SOCK answered.
# TWO MACHINES (q90 (2)): when the second machine of M1 (M1_HOST_B of m1.env) reaches this machine's name by ssh in
# BatchMode with a host key it already knows, the codex kit's three calls (one MCP tool call, hook start, hook end) run
# FROM that machine (a throwaway folder there, removed after); else the line says 'two machines: not measured' and why.
# No key added: the account's ~/.ssh reads the same before and after, here and on the second machine. With no M1_PROGRAM
# it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/move_in_ssh_form.sh [--keep]
# One line a case, then the last line: "move-in ssh form: green: ...; two machines: measured|not measured (...)" or
# "move-in ssh form: red, <first unexpected answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "move-in ssh form: red, $1"; exit 1; }
# the account's ssh folder (names, sizes, times, modes and bytes), here and on the second machine: read again at the end
SSH_STATE='if [ -d "$HOME/.ssh" ]; then cd "$HOME/.ssh" && { find . -xdev -type f -printf "%p %s %T@ %m\n" | sort; find . -xdev -type f -exec sha256sum {} + 2>/dev/null | sort; } | sha256sum | cut -c1-16; else echo absent; fi'
SSH_BEFORE=$(bash -c "$SSH_STATE")
AGENT_PID=""; FAR_DIR=""; HB=""; HOLD_AT=""; HOLD_PID=""
leave() { [ -z "$HOLD_AT" ] || touch "$HOLD_AT.go" 2> /dev/null; [ -z "$HOLD_PID" ] || wait "$HOLD_PID" 2> /dev/null; [ -z "$AGENT_PID" ] || kill "$AGENT_PID" 2> /dev/null; [ -z "$FAR_DIR" ] || "${M1_SSH[@]}" "$HB" "rm -rf $FAR_DIR" < /dev/null > /dev/null 2>&1; m1_cleanup; }
trap leave EXIT
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

# the far machine: this machine by ssh to itself (BatchMode, a host key already known: nothing is added), else the stub
REAL=""; VH=vault-host
[ -n "${KITS_SSH_FORM_STUB:-}" ] || for h in "$(uname -n)" localhost; do
  if timeout 20 ssh -o BatchMode=yes -o ConnectTimeout=5 -o StrictHostKeyChecking=yes "$h" true < /dev/null > /dev/null 2>&1; then REAL=$(command -v ssh); VH=$h; break; fi
done
# the ssh that reads no key file and no ssh setting of the account (sshagent/ssh): the vault's host as `ssh -G` resolves
# it, the account's known hosts (strict), one identity file that does not exist (so ssh tries none of its own), no master
if [ -n "$REAL" ]; then
  ssh -G "$VH" < /dev/null > "$T/ssh.G" 2> /dev/null || red "ssh -G $VH gave nothing"
  { echo "Host *"
    sed -n -E 's/^(hostname|user|port|userknownhostsfile|hostkeyalias|proxyjump|proxycommand) (.*)$/  \1 \2/p' "$T/ssh.G" | grep -v -E ' none$'
    printf '  StrictHostKeyChecking yes\n  BatchMode yes\n  IdentitiesOnly no\n  IdentityFile %s/no-such-key\n  ControlMaster no\n  ControlPath none\n  UpdateHostKeys no\n' "$T"
  } > "$T/agent_only.conf"
fi
mkdir -p "$T/sshbin" "$T/sshagent"; : > "$T/ssh.log"
cat > "$T/sshbin/ssh" <<PY
#!/usr/bin/env python3
# ssh on the PATH of tools/m3/move_in_ssh_form.sh: it notes each call (the host, the far command's last two words), then
# runs the real ssh when this machine reaches itself by it, else plays the far machine (the vault's host runs the command
# here with a login's bare variables). Called as sshagent/ssh it reads no key file and no ssh setting of the account
# (-F, the check's file): the key comes from the agent SSH_AUTH_SOCK names, or not at all (the stub: a live agent or no).
import os, subprocess, sys
REAL, LOG, VAULT, CONF = $(printf '%s' "$REAL" | python3 -I -c 'import json,sys; print(json.dumps(sys.stdin.read()))'), "$T/ssh.log", "$VH", "$T/agent_only.conf"
agent = os.path.basename(os.path.dirname(os.path.abspath(sys.argv[0]))) == "sshagent"
a, i = sys.argv[1:], 0
while i < len(a) and a[i].startswith("-"):
    i += 2 if a[i] in ("-o", "-p", "-i", "-l", "-F", "-J", "-E", "-b", "-c", "-D", "-L", "-R", "-S", "-W", "-w", "-m", "-Q", "-O", "-e", "-B", "-I") else 1
host, cmd = (a[i] if i < len(a) else ""), " ".join(a[i + 1:])
with open(LOG, "a") as f:
    f.write(host + "\t" + ("agent " if agent else "") + " ".join(cmd.split()[-2:]) + "\n")
view = os.environ.get("ONEIRON_REPLY_VIEW")
if view:  # ssh hands no variable on: the view this check asks for by name goes in the far command
    cmd = f"export ONEIRON_REPLY_VIEW={view}; {cmd}"; a[i + 1:] = [cmd]
if REAL:
    os.execv(REAL, [REAL] + (["-F", CONF] if agent else []) + a)
if agent and subprocess.run(["ssh-add", "-l"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode not in (0, 1):
    sys.stderr.write(f"{os.environ.get('USER', '')}@{host}: Permission denied (publickey).\n"); sys.exit(255)
if host != VAULT:
    sys.stderr.write(f"ssh: connect to host {host} port 22: Connection timed out\n"); sys.exit(255)
os.execve("/bin/sh", ["sh", "-c", cmd], {"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/"), "USER": os.environ.get("USER", "")})
PY
chmod 755 "$T/sshbin/ssh"; cp "$T/sshbin/ssh" "$T/sshagent/ssh"
if [ -n "$REAL" ]; then FAR="ssh to itself (this machine reaches its own name in BatchMode with a known host key; the PATH's ssh notes each call and runs the real ssh)"; SSH_HOME=$HOME
else FAR="a stub ssh on the PATH that runs the command here with a login's bare variables ($([ -n "${KITS_SSH_FORM_STUB:-}" ] && echo "KITS_SSH_FORM_STUB is set" || echo "this machine does not reach itself by ssh in BatchMode"))"; SSH_HOME=""; fi
echo "far machine: $FAR"
SPATH="$T/sshbin:/usr/bin:/bin"
calls() { grep -c -P "^\Q$1\E\t.*$2\$" "$T/ssh.log"; }

# the MCP client: the entry as the harness reads it (TOML for codex and grok, prime-agent's settings for sol). plain: the
# entry's variables with PATH (and HOME) alone; codex: as codex starts it, codex's short list of the caller's variables,
# those the entry names in env_vars, and the entry's own. initialize, tools/list, people_read at the company's place;
# <kept>: the call's body (receipt aside) written there; <hold>: after its answer, <hold>.held is written and the session
# stays open (its door's start, when it gave one, not ended) until <hold>.go is there (at most 600 s)
cp "$m2/mcp_client.py" "$T/mcp_client.py"
cat > "$T/client.py" <<'PY'
import hashlib, json, os, sys, time, tomllib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp_client import Red, Session, whole
SHORT = ("HOME", "LOGNAME", "PATH", "SHELL", "USER", "__CF_USER_TEXT_ENCODING", "LANG", "LC_ALL", "TERM", "TMPDIR", "TZ")
mode, path, person, place, home, hold, kept = (sys.argv[1:] + [""] * 3)[:7]
s = None
try:
    if path.endswith(".toml"):
        e = tomllib.load(open(path, "rb"))["mcp_servers"]["oneiron"]; env = {k: str(v) for k, v in (e.get("env") or {}).items()}
    else:
        e = json.load(open(path))["mcpServers"]["oneiron"]; env = {k: os.environ.get(v["env"], "") for k, v in (e.get("env") or {}).items()}
    if mode == "codex":
        base = {k: os.environ[k] for k in SHORT + tuple(e.get("env_vars") or ()) if k in os.environ}
    else:
        base = {"PATH": os.environ["PATH"]}
        if home: base["HOME"] = home
    os.environ.clear(); os.environ.update({**base, "ONEIRON_REPLY_VIEW": "whole", **env})
    s = Session([e["command"]] + list(e.get("args") or []), 90)
    r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "move-in-ssh-form", "version": "1"}})
    if "tools" not in ((r.get("result") or {}).get("capabilities") or {}): raise Red(f"initialize: {json.dumps(r)[:300]}")
    s.send("notifications/initialized", notify=True)
    tl = s.send("tools/list")
    if "error" in tl: raise Red(f"tools/list was refused: {json.dumps(tl['error'])[:300]}")
    names = [t["name"] for t in tl["result"]["tools"]]
    if "people_read" not in names: raise Red(f"tools/list names {len(names)} tools and not people_read")
    r = s.call("people_read", None, json.loads(place))
    if r.get("isError"): raise Red(f"people_read came back as an error: {r['content'][0]['text'][:300]}")
    o = whole(s, r, "people_read")
    actor = ((o.get("receipt") or {}).get("actor") or {}).get("id")
    if actor != person: raise Red(f"people_read was answered as {actor}, not the lead {person}")
    body = json.dumps({k: v for k, v in o.items() if k != "receipt"}, sort_keys=True)
    h = lambda b: hashlib.sha256(b.encode()).hexdigest()[:16]
    if kept: open(kept, "w").write(body)
    print(json.dumps({"ok": True, "tools": len(names), "list": h(json.dumps(tl["result"], sort_keys=True)), "call": h(body), "bytes": len(body), "actor": actor,
                      "answer": o.get("answer"), "vars": sorted(os.environ)}), flush=True)
    if hold:
        open(hold + ".held", "w").close()
        t = time.time()
        while not os.path.exists(hold + ".go") and time.time() - t < 600:
            time.sleep(0.1)
except (Red, OSError, KeyError, ValueError, tomllib.TOMLDecodeError) as x:
    print(json.dumps({"ok": False, "why": f"{type(x).__name__}: {x}"})); sys.exit(1)
finally:
    if s is not None: s.close()
PY
STANDIN='import sys; d = sys.stdin.read(); sys.stdout.write("stand-in was handed:\n" + d + "\n[end of what it was handed]\n")'
# held_a <entry> <person> <place> <out>: the host A form's people_read, its session held open after its answer (as
# kits_ssh_form.sh holds it) until released; 0 once it answered and holds, else 1 (it has ended)
held_a() {
  HOLD_AT=$4.hold; rm -f "$HOLD_AT.held" "$HOLD_AT.go"
  PATH=$SPATH python3 -I "$T/client.py" plain "$1" "$2" "$3" "" "$HOLD_AT" "$4.body" > "$4" 2> "$4.err" & HOLD_PID=$!
  for _ in $(seq 1 1500); do [ -e "$HOLD_AT.held" ] || ! kill -0 "$HOLD_PID" 2> /dev/null && break; sleep 0.1; done
  [ -e "$HOLD_AT.held" ] || { release; return 1; }
}
# release: the held session ends (its door's start ends and keeps its turn); the host A form's client's exit
release() { local rc=0; [ -z "$HOLD_AT" ] || touch "$HOLD_AT.go"; [ -z "$HOLD_PID" ] || wait "$HOLD_PID" || rc=$?; HOLD_AT=""; HOLD_PID=""; return $rc; }
# same_body <a.body> <s.body>: the two bodies of people_read, the same bytes but the door's session each server names
# (as tools/m3/kits_ssh_form.sh compares its two recalls): a door start names its own session (door-start-<process>-
# <stamp>, the server's own) where the seat's first start shows what was carried, so the ssh form's body must be the
# host A form's with the ssh form's door session in place of the host A form's (a session named in one body alone, at
# most one each; the sessions both name stay as they are). Prints "same <lines naming its own session>" or where they
# first part, a few bytes of each around it (exit 1)
same_body() { python3 -I -c '
import re, sys
a, b = (open(p, errors="replace").read() for p in sys.argv[1:3])
door = lambda t: set(re.findall(r"door-start-[0-9]+-[0-9a-f]{6}", t))
oa, ob = sorted(door(a) - door(b)), sorted(door(b) - door(a))
if len(oa) > 1 or len(ob) > 1 or len(oa) != len(ob):
    print(f"the door sessions named in one body alone: {oa} against {ob}"); sys.exit(1)
if oa: a = a.replace(oa[0], ob[0])
if a == b:
    print(f"same {sum(1 for l in b.splitlines() if ob and ob[0] in l)}"); sys.exit(0)
i = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
print(f"first apart (each with its own door session) at byte {i} of {len(a)} and {len(b)}: {a[max(0, i - 40):i + 80]!r} against {b[max(0, i - 40):i + 80]!r}"); sys.exit(1)' "$1" "$2" 2>&1; }

# write the two files of a printed kit into a workspace: the MCP entry by its file and the wrapper; prints the entry's path
files() {
  local k=$1 kit=$2 ws=$3 at entry
  if [ "$k" = sol ]; then at=$ws/.prime; entry=$at/agent/settings.json; else at=$ws/.$k; entry=$at/config.toml; fi
  mkdir -p "$(dirname "$entry")"
  awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$kit" > "$entry"
  sed -n '/^#!\/usr\/bin\/env python3$/,/^# end of oneiron-seat$/p' "$kit" > "$at/oneiron-seat"; chmod 700 "$at/oneiron-seat"
  [ -s "$entry" ] && [ -s "$at/oneiron-seat" ] && python3 -I -c 'import ast,sys; ast.parse(open(sys.argv[1]).read())' "$at/oneiron-seat" || return 1
  echo "$entry"
}
# the lines the head printed after the carry, by its own template (tools/m3/move_company_in.sh before this row)
head_lines() {
  echo "carried in: $CARRIED_SAID"
  [ -z "$HANDOVER" ] || echo "the handover${HANDOVER_FILE:+ $HANDOVER_FILE}: $HANDOVER_SAID"
  echo "the lead's start line (its kit: $1/.oneiron/kit.txt):"
  echo "cd $(printf %q "$1") && export ONEIRON_DOOR=$(printf %q "$SEAT_A") ONEIRON_AS=$(printf %q "$KA") ONEIRON_PLACE=$(printf %q "$COMPANY") ONEIRON_ROOM=$ROOM && $(printf %q "$PA") hook start --query \"\$TASK\""
}
# move <company> <folder> <out>: the move as the command runs it (sourced), VAULT_HOST as the caller left it
# (in <out>.all; <out> holds its lines from "carried in:" on, the move's own: the attach before them prints its checks)
move() {
  move_company_in "$1" "$2" > "$3.all" 2>&1 || red "$1 did not move in: $WHY $(first "$3.all")"
  sed -n '/^carried in: /,$p' "$3.all" > "$3"; cp "$2/.oneiron/kit.txt" "$3.kit"
}
# kept <out.err> <room> <ask> <person>: the turn hook end kept, read Complete in the room with what the stand-in said
kept() {
  local got turn
  got=$(sed -n 's/^kept turn \([^ ]*\) in room \(.*\)$/\1 \2/p' "$1" | tail -1)
  [ -n "$got" ] && [ "${got#* }" = "$2" ] || return 1
  room_of a "$T/room.now" || return 1
  turn=$(python3 -I -c '
import json, sys
for t in reversed(json.load(open(sys.argv[1]))):
    text = "\n".join(m.get("text") or "" for m in t["messages"])
    if t["turn"] == sys.argv[4] and t["row"]["author"] == sys.argv[2] and t["end"] == "Complete" and sys.argv[3] in text and "stand-in was handed" in text:
        print(t["turn"]); break' "$T/room.now" "$4" "$3" "${got%% *}")
  [ -n "$turn" ] && echo "$turn"
}

KINDS=(codex grok sol); declare -A SAID=()
for k in "${KINDS[@]}"; do
  n=co-$k; folder=$T/folder-$k; word="quince$k$RANDOM$RANDOM"; HARNESS=$k
  mkdir -p "$folder" && printf '# the %s company\n\nthe handover of %s: the ledger %s is folded, the next turn opens it again\n' "$k" "$n" "$word" > "$folder/HANDOVER.md"
  # same: no parameter, the head's lines and attach.sh's host A form
  unset VAULT_HOST
  move "$n" "$folder" "$T/move.$k.1"
  P=$(rec "$n" person); place=$(rec "$n" place); room=$(rec "$n" room)
  head_lines "$folder" > "$T/head.$k.1"
  cmp -s "$T/head.$k.1" "$T/move.$k.1" || red "$k: with no parameter the move printed other lines than the head's: $(diff "$T/head.$k.1" "$T/move.$k.1" | head -4 | tr '\n' ' ' | cut -c1-300)"
  kit "$n" > "$T/kit.$k.a" 2> "$T/kit.$k.a.err" || red "$k: attach.sh's kit did not print: $(first "$T/kit.$k.a.err")"
  cmp -s "$T/kit.$k.a" "$T/move.$k.1.kit" || red "$k: with no parameter the move's kit is not attach.sh's host A form, byte for byte"
  grep -q '"command": "ssh"\|command = "ssh"' <(awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$T/move.$k.1.kit") && red "$k: with no parameter the kit's MCP entry runs ssh"
  # kit: the parameter, the ssh form
  VAULT_HOST=$VH
  move "$n" "$folder" "$T/move.$k.2"
  kit "$n" > "$T/kit.$k.s" 2> "$T/kit.$k.s.err" || red "$k: attach.sh's ssh form did not print: $(first "$T/kit.$k.s.err")"
  cmp -s "$T/kit.$k.s" "$T/move.$k.2.kit" || red "$k: with the parameter the move's kit is not attach.sh's ssh form (--vault-host), byte for byte"
  unset VAULT_HOST
  move "$n" "$folder" "$T/move.$k.3"
  cmp -s "$T/move.$k.1.kit" "$T/move.$k.3.kit" || red "$k: run again with no parameter after the ssh form, the kit is not the first run's"
  head_lines "$folder" | cmp -s - "$T/move.$k.3" || red "$k: run again with no parameter, the move printed other lines than the head's: $(head_lines "$folder" | diff - "$T/move.$k.3" | head -4 | tr '\n' ' ' | cut -c1-300)"
  cmp -s <(head -n -1 "$T/move.$k.2") <(head -n -1 "$T/move.$k.3") || red "$k: with the parameter the move's lines before the start line differ from those with none: $(diff <(head -n -1 "$T/move.$k.2") <(head -n -1 "$T/move.$k.3") | head -4 | tr '\n' ' ' | cut -c1-300)"
  START_S=$(tail -n 1 "$T/move.$k.2")
  case "$START_S" in "ssh -o BatchMode=yes -o ConnectTimeout=10 $VH "*"hook\\ start\\ --query\\ \"\$(printf %q \"\$TASK\")\"") ;; *) red "$k: with the parameter the start line is not hook start on the vault's host through ssh: ${START_S:0:240}" ;; esac
  e_a=$(files "$k" "$T/move.$k.1.kit" "$T/ws-$k-a") || red "$k: the host A form of the move's kit holds no MCP entry line and wrapper that parses"
  e_s=$(files "$k" "$T/move.$k.2.kit" "$T/ws-$k-s") || red "$k: the ssh form of the move's kit holds no MCP entry line and wrapper that parses"
  grep -qF -- "a.keys" "$T/move.$k.2.kit" && red "$k: the ssh form of the move's kit names the Owner's door"
  python3 -I -c '
import json, sys, tomllib
p, host, kind = sys.argv[1:]
e = tomllib.load(open(p, "rb"))["mcp_servers"]["oneiron"] if p.endswith(".toml") else json.load(open(p))["mcpServers"]["oneiron"]
assert e["command"] == "ssh" and host in e["args"], "the entry runs " + json.dumps([e["command"]] + list(e.get("args") or []))[:200]
if kind == "codex": assert e.get("env_vars") == ["SSH_AUTH_SOCK"], "the codex entry names env_vars " + json.dumps(e.get("env_vars"))
else: assert "env_vars" not in e, "the entry names env_vars"' "$e_s" "$VH" "$k" > "$T/form.$k" 2>&1 \
    || red "$k: the ssh form's MCP entry: $(tail -1 "$T/form.$k")"
  [ "$k" = sol ] && sub=.prime || sub=.$k
  grep -qF -- "\"host\": \"$VH\"" "$T/ws-$k-s/$sub/oneiron-seat" || red "$k: the ssh form's wrapper does not name the vault's host"
  echo "same ($k): green (no parameter: the head's $(wc -l < "$T/move.$k.1") lines, byte for byte, and attach.sh's host A form as the kit; again after the ssh form: the first kit, byte for byte)"
  echo "kit ($k): green (--vault-host: attach.sh's ssh form, the entry runs ssh to the vault's host$([ "$k" = codex ] && echo ' with env_vars = ["SSH_AUTH_SOCK"]'), the wrapper names it; the start line runs hook start there through ssh; the other lines unchanged)"

  # mcp: through ssh, the same bytes as the host A form
  # the same state: the host A form's session held open after its answer until the ssh form's session has ended
  before=$(calls "$VH" mcp)
  held_a "$e_a" "$P" "$place" "$T/mcp.$k.a" || red "$k: the host A form's MCP entry: $(jget "$T/mcp.$k.a" why 2>/dev/null || first "$T/mcp.$k.a" "$T/mcp.$k.a.err")"
  PATH=$SPATH python3 -I "$T/client.py" plain "$e_s" "$P" "$place" "$SSH_HOME" "" "$T/mcp.$k.s.body" > "$T/mcp.$k.s" 2> "$T/mcp.$k.s.err"; rc_s=$?
  release || red "$k: the host A form's MCP entry, held: $(jget "$T/mcp.$k.a" why 2>/dev/null || first "$T/mcp.$k.a" "$T/mcp.$k.a.err")"
  [ "$rc_s" = 0 ] || red "$k: the ssh form's MCP entry: $(jget "$T/mcp.$k.s" why 2>/dev/null || first "$T/mcp.$k.s" "$T/mcp.$k.s.err")"
  [ "$(calls "$VH" mcp)" -gt "$before" ] || red "$k: the ssh form's MCP server did not run through ssh to the vault's host"
  [ "$(jget "$T/mcp.$k.s" list)" = "$(jget "$T/mcp.$k.a" list)" ] || red "$k: the ssh form's list answered other bytes than the host A form's ($(jget "$T/mcp.$k.s" list) against $(jget "$T/mcp.$k.a" list))"
  same=$(same_body "$T/mcp.$k.a.body" "$T/mcp.$k.s.body") || red "$k: the ssh form's call answered other bytes than the host A form's, the host A form's session held ($(jget "$T/mcp.$k.s" call) against $(jget "$T/mcp.$k.a" call); $same)"
  echo "mcp ($k): green (through ssh: initialize, tools/list $(jget "$T/mcp.$k.s" tools) tools and people_read answered $(jget "$T/mcp.$k.s" answer) as the lead ${P:0:12}, the same $(jget "$T/mcp.$k.s" bytes) bytes as the host A form's$([ "${same#same }" != 0 ] && echo " (each naming its own door session in ${same#same } line)"), its session held open until the ssh form's ended: $(jget "$T/mcp.$k.s" call))"

  # hooks: the wrapper around the stand-in, through ssh; the move's start line as printed
  ask="lima$RANDOM$RANDOM"; bs=$(calls "$VH" "hook start"); be=$(calls "$VH" "hook end")
  ( cd "$T/ws-$k-s" && printf '%s' "$ask" | env -i PATH="$SPATH" HOME="${SSH_HOME:-$T}" "$sub/oneiron-seat" python3 -I -c "$STANDIN" ) > "$T/run.$k" 2> "$T/run.$k.err" \
    || red "$k: the ssh form's wrapper exited non-zero: $(first "$T/run.$k.err" "$T/run.$k")"
  [ "$(calls "$VH" "hook start")" -gt "$bs" ] && [ "$(calls "$VH" "hook end")" -gt "$be" ] || red "$k: the ssh form's hooks did not run through ssh to the vault's host: $(first "$T/run.$k.err")"
  grep -qF -- "$word" "$T/run.$k" || red "$k: the ssh form's hook start did not hand the stand-in the company's handover: $(first "$T/run.$k" "$T/run.$k.err")"
  turn=$(kept "$T/run.$k.err" "$room" "$ask" "$P") || red "$k: the ssh form's hook end kept no Complete turn of the lead in its room with what the stand-in said: $(first "$T/run.$k.err")"
  n0=$(wc -l < "$T/ssh.log")
  ( cd "$T" && env -i PATH="$SPATH" HOME="${SSH_HOME:-$T}" TASK="the $word ledger" bash -c "$START_S" ) > "$T/start.$k" 2> "$T/start.$k.err" \
    || red "$k: the move's start line, run as printed, failed: $(first "$T/start.$k.err" "$T/start.$k")"
  tail -n +$((n0 + 1)) "$T/ssh.log" | grep -qP "^\Q$VH\E\t" && grep -qF -- "$word" "$T/start.$k" || red "$k: the move's start line did not answer the recall through ssh: $(first "$T/start.$k" "$T/start.$k.err")"
  # THE SAME STATE (row m3-move-in-ssh-form-holds-the-door-start): the turn the start line opened is ended as the lead's
  # harness ends it, by the kit's hook line 2 from another machine (through ssh, the same task). Left open, its hook's
  # start mark stays in the seat's key folder on the vault's host, and there the ssh form's door takes it as its own
  # harness's start and gives none (row m3-hooked-seat-gets-one-start) while the host A form's door gives its own: the
  # comparisons below would read the two forms in two states
  pat='hook\ start\ --query\ '
  END_S="printf 'asked: %s\\ndone and said: %s\\n' \"\$TASK\" \"\$RESULT\" | ${START_S%"$pat"*}hook\\ end"
  ( cd "$T" && env -i PATH="$SPATH" HOME="${SSH_HOME:-$T}" TASK="the $word ledger" RESULT="the ledger read" bash -c "$END_S" ) > "$T/end.$k" 2> "$T/end.$k.err" \
    || red "$k: the start line's turn was not ended by the kit's hook line 2 through ssh: $(first "$T/end.$k.err" "$T/end.$k")"
  echo "hooks ($k): green (the ssh form's wrapper: hook start through ssh handed the stand-in the handover, hook end through ssh kept turn ${turn:0:12} Complete in the room ${room:0:12}; the move's start line answered the recall through ssh, and its turn was ended by hook line 2 through ssh)"
  SAID[$k]="$k (the ssh form written by the move: hook start, hook end and people_read through ssh)"
  [ "$k" = codex ] && { CODEX_ENTRY=$e_s; CODEX_WS=$T/ws-$k-s; CODEX_P=$P; CODEX_PLACE=$place; CODEX_ROOM=$room; CODEX_WORD=$word; CODEX_ENTRY_A=$e_a; CODEX_KA=$KA; CODEX_COMPANY=$COMPANY; }
done

# codex's short list: the key only in an agent (a throwaway agent holding the account's own key; the ssh of sshagent/ reads
# no key file and no ssh setting of the account): under env -i with the short list, refused; with SSH_AUTH_SOCK, answered
U=${USER:-$(id -un)}
short=(HOME="${SSH_HOME:-$T}" LOGNAME="${LOGNAME:-$U}" PATH="$T/sshagent:/usr/bin:/bin" SHELL=/bin/sh USER="$U" LANG=C.UTF-8 TERM=dumb TMPDIR=/tmp TZ=UTC)
ssh-agent -s -a "$T/agent.sock" < /dev/null > "$T/agent.env" 2> "$T/agent.err" && AGENT_PID=$(sed -n 's/^SSH_AGENT_PID=\([0-9]*\);.*/\1/p' "$T/agent.env") && [ -n "$AGENT_PID" ] \
  || red "a throwaway ssh-agent did not start: $(first "$T/agent.err" "$T/agent.env")"
HELD=""
if [ -n "$REAL" ]; then
  for f in $(sed -n 's/^identityfile //p' "$T/ssh.G"); do
    f=${f/#\~/$HOME}; [ -f "$f" ] || continue
    env -u SSH_ASKPASS -u DISPLAY SSH_ASKPASS_REQUIRE=never SSH_AUTH_SOCK="$T/agent.sock" ssh-add -q "$f" < /dev/null > /dev/null 2>> "$T/agent.err" && HELD="the account's own key, held in a throwaway agent"
  done
  [ -n "$HELD" ] || red "no key of the account's could be held in a throwaway agent (ssh -G names $(sed -n 's/^identityfile //p' "$T/ssh.G" | tr '\n' ' ')): $(first "$T/agent.err")"
else HELD="a throwaway agent (the stub asks only for a live agent)"; fi
( cd "$T" && env -i "${short[@]}" python3 -I "$T/client.py" codex "$CODEX_ENTRY" "$CODEX_P" "$CODEX_PLACE" ) > "$T/mcp.short" 2> "$T/mcp.short.err" \
  && red "codex's entry under its short list alone (no SSH_AUTH_SOCK) was answered: the key is not only in the agent ($(first "$T/mcp.short"))"
grep -q 'Permission denied\|publickey' "$T/mcp.short.err" "$T/mcp.short" || red "codex's entry under its short list alone was not refused by ssh for want of a key: $(first "$T/mcp.short" "$T/mcp.short.err")"
# a_held <out>: people_read through the codex kit's host A form now (the place's answer moves as the check goes on), its
# session held open until release, so the call it is compared with reads the same state
a_held() { held_a "$CODEX_ENTRY_A" "$CODEX_P" "$CODEX_PLACE" "$1" || red "the codex kit's host A form's MCP entry: $(jget "$1" why 2>/dev/null || first "$1" "$1.err")"; }
agent_calls() { grep -c -P "^\\Q$VH\\E\tagent .* mcp\$" "$T/ssh.log"; }
before=$(agent_calls)
a_held "$T/mcp.a.agent"
( cd "$T" && env -i "${short[@]}" SSH_AUTH_SOCK="$T/agent.sock" python3 -I "$T/client.py" codex "$CODEX_ENTRY" "$CODEX_P" "$CODEX_PLACE" "" "" "$T/mcp.agent.body" ) > "$T/mcp.agent" 2> "$T/mcp.agent.err"; rc_s=$?
release || red "the codex kit's host A form's MCP entry, held: $(jget "$T/mcp.a.agent" why 2>/dev/null || first "$T/mcp.a.agent" "$T/mcp.a.agent.err")"
[ "$rc_s" = 0 ] || red "codex's entry under its short list and SSH_AUTH_SOCK, the key only in the agent: $(jget "$T/mcp.agent" why 2>/dev/null || first "$T/mcp.agent" "$T/mcp.agent.err")"
[ "$(agent_calls)" -gt "$before" ] || red "codex's entry under its short list did not run through the ssh that reads no key file"
same=$(same_body "$T/mcp.a.agent.body" "$T/mcp.agent.body") || red "codex's call under its short list answered other bytes than the host A form's, its session held ($(jget "$T/mcp.agent" call) against $(jget "$T/mcp.a.agent" call); $same)"
echo "short list (codex): green (under env -i with codex's short list alone ssh found no key: $(grep -h -m1 -o 'Permission denied[^"]*' "$T/mcp.short.err" "$T/mcp.short" | head -1 | cut -c1-60); with SSH_AUTH_SOCK, named by env_vars, people_read answered as the lead through ssh, the same $(jget "$T/mcp.agent" bytes) bytes as the host A form's$([ "${same#same }" != 0 ] && echo " (each naming its own door session in ${same#same } line)"), its session held: $(jget "$T/mcp.agent" call); the key: $HELD)"

# two machines: the codex kit's three calls from the second machine of M1, when it reaches this machine with what it has
HB=$(sed -n 's/^M1_HOST_B=//p' "${M1_CONFIG:-$HOME/.config/oneiron/m1.env}" 2> /dev/null | tail -n 1); TWO=""
if [ -z "$REAL" ]; then TWO="not measured (the far machine is the stub: this machine does not reach itself by ssh, or KITS_SSH_FORM_STUB is set)"
elif [ -z "$HB" ]; then TWO="not measured (no M1_HOST_B in m1.env)"
elif ! "${M1_SSH[@]}" "$HB" true < /dev/null > "$T/hb.err" 2>&1; then TWO="not measured (this machine does not reach M1_HOST_B by ssh in BatchMode: $(first "$T/hb.err"))"
elif ! "${M1_SSH[@]}" "$HB" "timeout 30 ssh -o BatchMode=yes -o ConnectTimeout=10 -o StrictHostKeyChecking=yes $(printf %q "$VH") true" < /dev/null > "$T/hb.err" 2>&1; then
  TWO="not measured (M1_HOST_B does not reach this machine's name by ssh in BatchMode with a host key it knows: $(first "$T/hb.err"))"
fi
if [ -z "$TWO" ]; then
  HB_BEFORE=$("${M1_SSH[@]}" "$HB" "$SSH_STATE" < /dev/null 2> /dev/null)
  FAR_DIR=$("${M1_SSH[@]}" "$HB" 'mktemp -d /tmp/m3-move-in-ssh-form.XXXXXX' < /dev/null 2> "$T/hb.err") && [ -n "$FAR_DIR" ] || red "no throwaway folder on M1_HOST_B: $(first "$T/hb.err")"
  mkdir -p "$T/far/ws" && cp -r "$CODEX_WS/.codex" "$T/far/ws/" && cp "$T/client.py" "$T/mcp_client.py" "$T/far/"
  cat > "$T/far/far.sh" <<'SH'
#!/bin/sh
# on the second machine: <mcp person place | wrap task>, under codex's short list of this machine's own variables
cd "$(dirname "$0")" || exit 1
set -- "$@"
what=$1; shift
if [ "$what" = mcp ]; then
  exec env -i HOME="$HOME" LOGNAME="${LOGNAME:-$USER}" PATH=/usr/bin:/bin SHELL=/bin/sh USER="$USER" ${SSH_AUTH_SOCK:+SSH_AUTH_SOCK="$SSH_AUTH_SOCK"} python3 -I client.py codex ws/.codex/config.toml "$1" "$2" "" "" mcp.body
fi
cd ws && printf '%s' "$1" | env -i HOME="$HOME" PATH=/usr/bin:/bin USER="$USER" ${SSH_AUTH_SOCK:+SSH_AUTH_SOCK="$SSH_AUTH_SOCK"} .codex/oneiron-seat python3 -I -c 'import sys; d = sys.stdin.read(); sys.stdout.write("stand-in was handed:\n" + d + "\n[end of what it was handed]\n")'
SH
  tar -C "$T/far" -cf - . | "${M1_SSH[@]}" "$HB" "tar -C $FAR_DIR -xf -" 2> "$T/hb.err" || red "the codex kit's files did not reach M1_HOST_B: $(first "$T/hb.err")"
  a_held "$T/mcp.a.far"
  "${M1_SSH[@]}" "$HB" "sh $FAR_DIR/far.sh mcp $(printf %q "$CODEX_P") $(printf %q "$CODEX_PLACE")" < /dev/null > "$T/far.mcp" 2> "$T/far.mcp.err"; rc_s=$?
  release || red "the codex kit's host A form's MCP entry, held: $(jget "$T/mcp.a.far" why 2>/dev/null || first "$T/mcp.a.far" "$T/mcp.a.far.err")"
  [ "$rc_s" = 0 ] || red "from M1_HOST_B the codex entry's MCP call was not answered: $(jget "$T/far.mcp" why 2>/dev/null || first "$T/far.mcp" "$T/far.mcp.err")"
  "${M1_SSH[@]}" "$HB" "cat $FAR_DIR/mcp.body" < /dev/null > "$T/far.mcp.body" 2> "$T/far.mcp.err" || red "from M1_HOST_B the codex call's body did not come back: $(first "$T/far.mcp.err")"
  same=$(same_body "$T/mcp.a.far.body" "$T/far.mcp.body") || red "from M1_HOST_B the codex call answered other bytes than the host A form's, its session held ($(jget "$T/far.mcp" call) against $(jget "$T/mcp.a.far" call); $same)"
  ask="mike$RANDOM$RANDOM"
  "${M1_SSH[@]}" "$HB" "sh $FAR_DIR/far.sh wrap $ask" < /dev/null > "$T/far.run" 2> "$T/far.run.err" || red "from M1_HOST_B the codex wrapper exited non-zero: $(first "$T/far.run.err" "$T/far.run")"
  grep -qF -- "$CODEX_WORD" "$T/far.run" || red "from M1_HOST_B hook start did not hand the stand-in the company's handover: $(first "$T/far.run" "$T/far.run.err")"
  KA=$CODEX_KA; COMPANY=$CODEX_COMPANY; ROOM=$CODEX_ROOM
  turn=$(kept "$T/far.run.err" "$CODEX_ROOM" "$ask" "$CODEX_P") || red "from M1_HOST_B hook end kept no Complete turn of the lead in its room: $(first "$T/far.run.err")"
  "${M1_SSH[@]}" "$HB" "rm -rf $FAR_DIR" < /dev/null > /dev/null 2>&1 && FAR_DIR=""
  HB_AFTER=$("${M1_SSH[@]}" "$HB" "$SSH_STATE" < /dev/null 2> /dev/null)
  [ -n "$HB_AFTER" ] && [ "$HB_AFTER" = "$HB_BEFORE" ] || red "M1_HOST_B's ~/.ssh does not read the same after the check ($HB_BEFORE, then $HB_AFTER)"
  TWO="measured (from the second machine of M1, M1_HOST_B, by its own ssh: the codex kit's people_read answered the same $(jget "$T/far.mcp" bytes) bytes as the host A form's (its session held) $(jget "$T/far.mcp" call), hook start handed the handover and hook end kept turn ${turn:0:12}; its ~/.ssh read the same before and after)"
fi
echo "two machines: $TWO"
SSH_AFTER=$(bash -c "$SSH_STATE")
[ "$SSH_AFTER" = "$SSH_BEFORE" ] || red "the account's ~/.ssh does not read the same after the check ($SSH_BEFORE, then $SSH_AFTER): a key or a setting changed"
echo "no key added: the account's ~/.ssh reads the same before and after ($SSH_AFTER)"
echo "move-in ssh form: green: ${SAID[codex]}, ${SAID[grok]}, ${SAID[sol]}; with no parameter the move's output and kit unchanged, byte for byte; codex's call under its short list answered with the key only in an agent; far machine: ${FAR%% (*}; two machines: ${TWO%% (*}"
