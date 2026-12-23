#!/usr/bin/env bash
# kits_ssh_form.sh: THE KITS OF THE WRAPPER HARNESSES HAVE AN SSH FORM (row m3-kits-ssh-form-for-wrapper-harnesses; q83
# (1)). The companies' loops run codex, grok and sol on their own machine, not on the vault's host A; each of the three
# kits gets its second form by ONE parameter that names the vault's host (VAULT_HOST, attach.sh --vault-host; a
# parameter, never a name in the tree): the MCP entry runs the server on that host through ssh and the wrapper runs hook
# start and hook end there through ssh, each acting there as the seat. Its OWN scratch vault on A (this machine) and B
# (a second host on this machine), a throwaway home, no unit, no lane or trial folder, no key printed or added, no ssh
# setting of a real account changed, no model; no lead and no job is started. THE FAR MACHINE is played with what this
# machine has: ssh to itself when it reaches itself in BatchMode with a host key it already knows (an `ssh` on the
# check's PATH notes each call and runs the real one), else a STUB ssh on the PATH that notes each call and runs the
# command here with a login's bare variables (the vault's host) or is not reached (any other host: after ssh's connect
# limit, exit 255); the line "far machine:" says which (KITS_SSH_FORM_STUB=1 takes the stub on a machine that reaches
# itself). Three seats, codex1, grok1 and sol1, are attached as the lane attaches a builder; a table of three open rows
# is imported and the Owner gives each seat its row by name. For each kit:
#   kit       the host A form and the ssh form are printed (the same lines but the entry and the wrapper's host): the ssh
#             form's MCP entry runs ssh to the vault's host, its wrapper names the host, and neither names an Owner's door;
#   mcp       each form's MCP entry, started as the harness starts it, answers initialize, tools/list and ONE tool call
#             (people_read at the seat's place) as the seat's person; the ssh form's tools/list and its tool call answer
#             the same bytes as the host A form's (the receipt aside: it names the call), and its server ran through ssh;
#   start     the wrapper of each form around a stand-in harness (no model: it prints what it was handed) hands it hook
#             start's recall, with the row given to the seat by name; the ssh form's recall is the same bytes as the host
#             A form's, and its hook start ran through ssh. THE SAME CALL AT THE SAME STAGE (row
#             m3-kits-ssh-form-green-on-the-head): each form's start is the first start of a session of its own, and a
#             first start also shows the seat's last turns kept in its room before that session (row
#             m3-first-start-shows-what-was-carried); so the two starts are compared at the same stage, none of the
#             seat's turns kept in its room by either form: the host A form's stand-in holds its turn open (it was
#             handed its words) until the ssh form's whole turn has run, and only then answers, so both hook ends follow
#             both starts. Both replies are compared whole, byte for byte, but the session each wrapper was handed
#             (ONEIRON_SESSION, named by the check, one a form): a first start that shows what was carried names its own
#             session in that line (the turns the mcp case's door starts kept, for a kit whose entry names the room), so
#             the ssh form's recall is the host A form's with the ssh form's session in place of the host A form's;
#   end       each form's hook end keeps its turn Complete in the seat's room, with what the stand-in said ("kept turn
#             <its own turn> in room <the seat's room>", the same line but the turn); the ssh form's ran through ssh;
#   gone      the kit printed for a host that is not reached (192.0.2.1, a documentation address): each hook ends with
#             ONE line that names the host, inside the hook's own time limit, and the turn goes on: the stand-in is
#             handed the task alone, says it, and the wrapper exits as it does.
# Then: no key added (the account's ~/.ssh reads the same before and after). With no M1_PROGRAM it builds this tree's
# program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/kits_ssh_form.sh [--keep]
# One line a case, then the last line: "kits ssh form: green: the three kits reach the vault's host through ssh: ..." or
# "kits ssh form: red, <first unexpected answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "kits ssh form: red, $1"; exit 1; }
# the account's ssh folder as it reads before the check (names, sizes, times and bytes): read again at the end
ssh_state() { [ -d "$HOME/.ssh" ] || { echo absent; return; }; ( cd "$HOME/.ssh" && find . -xdev -type f -printf '%p %s %T@ %m\n' | sort && find . -xdev -type f -exec sha256sum {} + 2>/dev/null | sort ) | sha256sum | cut -c1-16; }
SSH_BEFORE=$(ssh_state)
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
KINDS=(codex grok sol); declare -A NAME=([codex]=codex1 [grok]=grok1 [sol]=sol1) TASK=() SAID=()
for k in "${KINDS[@]}"; do lane_builder "${NAME[$k]}" || red "the seat ${NAME[$k]} was not attached: $WHY"; done
echo "seated: codex1 $(person_of codex1 | cut -c1-12), grok1 $(person_of grok1 | cut -c1-12) and sol1 $(person_of sol1 | cut -c1-12), each at a place of its own with its room; the table at ${TABLE:0:12}"

# the table: three open rows, each given to one seat by name
python3 -I - "$T/table.sqlite" <<'PY' || red "the three-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for pos, k in enumerate(("codex", "grok", "sol"), 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (f"s-{k}", "build", float(pos), "7", f"the row given to the {k} seat", "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import codex1 "$T/rows.json" || red "the import: $WHY"
for k in "${KINDS[@]}"; do
  TASK[$k]=$(task_of "s-$k"); [ -n "${TASK[$k]}" ] || red "the import recorded no task for s-$k: $(first "$FA/imported")"
  oa call tasks.assign --place "$TABLE" "{\"task\":\"${TASK[$k]}\",\"to\":\"$(person_of "${NAME[$k]}")\"}" > "$T/assign.$k" 2> "$T/assign.$k.err" \
    && [ "$(jget "$T/assign.$k" answer)" = done ] || red "the Owner's tasks.assign of s-$k to ${NAME[$k]}: $(first "$T/assign.$k.err" "$T/assign.$k")"
done
echo "given: s-codex ${TASK[codex]:0:12} to codex1, s-grok ${TASK[grok]:0:12} to grok1 and s-sol ${TASK[sol]:0:12} to sol1, by name"

# the far machine: this machine by ssh to itself (BatchMode, a host key already known: nothing is added), else the stub
REAL=""; VH=vault-host; GONE=192.0.2.1
[ -n "${KITS_SSH_FORM_STUB:-}" ] || for h in "$(uname -n)" localhost; do
  if timeout 20 ssh -o BatchMode=yes -o ConnectTimeout=5 -o StrictHostKeyChecking=yes "$h" true < /dev/null > /dev/null 2>&1; then REAL=$(command -v ssh); VH=$h; break; fi
done
mkdir -p "$T/sshbin"; : > "$T/ssh.log"
cat > "$T/sshbin/ssh" <<PY
#!/usr/bin/env python3
# ssh on the PATH of tools/m3/kits_ssh_form.sh: it notes each call (the host, the far command's last two words), then runs
# the real ssh when this machine reaches itself by it, else plays the far machine: the vault's host runs the command here
# with a login's bare variables (none of the caller's), and any other host is not reached (after the connect limit, 255).
import os, sys, time
REAL, LOG, VAULT = $(printf '%s' "$REAL" | python3 -I -c 'import json,sys; print(json.dumps(sys.stdin.read()))'), "$T/ssh.log", "$VH"
a, i, opts = sys.argv[1:], 0, {}
while i < len(a) and a[i].startswith("-"):
    if a[i] == "-o":
        k, _, v = a[i + 1].partition("="); opts[k.lower()] = v
    i += 2 if a[i] in ("-o", "-p", "-i", "-l", "-F", "-J", "-E", "-b", "-c", "-D", "-L", "-R", "-S", "-W", "-w", "-m", "-Q", "-O", "-e", "-B", "-I") else 1
host, cmd = (a[i] if i < len(a) else ""), " ".join(a[i + 1:])
with open(LOG, "a") as f:
    f.write(host + "\t" + " ".join(cmd.split()[-2:]) + "\n")
view = os.environ.get("ONEIRON_REPLY_VIEW")
if view:  # ssh hands no variable on: the view this check asks for by name goes in the far command
    cmd = f"export ONEIRON_REPLY_VIEW={view}; {cmd}"; a[i + 1:] = [cmd]
if REAL:
    os.execv(REAL, [REAL] + a)
if host != VAULT:
    time.sleep(int(opts.get("connecttimeout") or 0))
    sys.stderr.write(f"ssh: connect to host {host} port 22: Connection timed out\n")
    sys.exit(255)
os.execve("/bin/sh", ["sh", "-c", cmd], {"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/"), "USER": os.environ.get("USER", "")})
PY
chmod 755 "$T/sshbin/ssh"
if [ -n "$REAL" ]; then FAR="ssh to itself (this machine reaches its own name in BatchMode with a known host key; the PATH's ssh notes each call and runs the real ssh)"; SSH_HOME=$HOME
else FAR="a stub ssh on the PATH that runs the command here with a login's bare variables ($([ -n "${KITS_SSH_FORM_STUB:-}" ] && echo "KITS_SSH_FORM_STUB is set" || echo "this machine does not reach itself by ssh in BatchMode"))"; SSH_HOME=""; fi
echo "far machine: $FAR"
SPATH="$T/sshbin:/usr/bin:/bin"
calls() { grep -c -P "^\Q$1\E\t.*$2\$" "$T/ssh.log"; }

# the MCP client: the entry as the harness reads it (TOML for codex and grok, prime-agent's settings for sol), started with
# that entry's variables and PATH (and HOME) alone; initialize, tools/list, people_read at the seat's place
cat > "$T/client.py" <<PY
import hashlib, json, os, sys, time, tomllib
sys.path.insert(0, "$m2")
from mcp_client import Red, Session, whole
path, person, place, home, hold, kept = sys.argv[1:7]
s = None
try:
    if path.endswith(".toml"):
        e = tomllib.load(open(path, "rb"))["mcp_servers"]["oneiron"]; env = {k: str(v) for k, v in (e.get("env") or {}).items()}
    else:
        e = json.load(open(path))["mcpServers"]["oneiron"]; env = {k: os.environ.get(v["env"], "") for k, v in (e.get("env") or {}).items()}
    base = {"PATH": os.environ["PATH"]}
    if home: base["HOME"] = home
    os.environ.clear(); os.environ.update({**base, "ONEIRON_REPLY_VIEW": "whole", **env})
    s = Session([e["command"]] + list(e.get("args") or []), 90)
    r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "kits-ssh-form", "version": "1"}})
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
    if actor != person: raise Red(f"people_read was answered as {actor}, not the seat's person {person}")
    body = json.dumps({k: v for k, v in o.items() if k != "receipt"}, sort_keys=True)
    h = lambda b: hashlib.sha256(b.encode()).hexdigest()[:16]
    open(kept, "w").write(body)
    print(json.dumps({"ok": True, "tools": len(names), "list": h(json.dumps(tl["result"], sort_keys=True)), "call": h(body), "bytes": len(body), "actor": actor, "answer": o.get("answer")}), flush=True)
    if hold:
        # its session held open (its door's start, when it gave one, not yet ended) until <hold>.go is there
        open(hold + ".held", "w").close()
        t = time.time()
        while not os.path.exists(hold + ".go") and time.time() - t < 600:
            time.sleep(0.1)
except (Red, OSError, KeyError, ValueError, tomllib.TOMLDecodeError) as x:
    print(json.dumps({"ok": False, "why": f"{type(x).__name__}: {x}"})); sys.exit(1)
finally:
    if s is not None: s.close()
PY

# write the two files of a printed kit into a workspace: the MCP entry by its file and the wrapper
files() { # <kind> <kit> <workspace>: prints the entry's path
  local k=$1 kit=$2 ws=$3 at entry
  if [ "$k" = sol ]; then at=$ws/.prime; entry=$at/agent/settings.json; else at=$ws/.$k; entry=$at/config.toml; fi
  mkdir -p "$(dirname "$entry")"
  awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$kit" > "$entry"
  sed -n '/^#!\/usr\/bin\/env python3$/,/^# end of oneiron-seat$/p' "$kit" > "$at/oneiron-seat"; chmod 700 "$at/oneiron-seat"
  [ -s "$entry" ] && [ -s "$at/oneiron-seat" ] && python3 -I -c 'import ast,sys; ast.parse(open(sys.argv[1]).read())' "$at/oneiron-seat" || return 1
  echo "$entry"
}
# run a form's wrapper around a stand-in that prints what it was handed: <wrapper> <task> <out> [HOME for ssh] [hold]
# [session]; with <hold> (a path), the stand-in writes <hold>.held once it was handed its words and answers only when
# <hold>.go is there (at most 600 s): its turn stays open, its hook end not run, until then; with <session>, the wrapper
# is handed it as ONEIRON_SESSION (else it makes its own)
standin() {
  local w=$1 ask=$2 out=$3 h=${4:-$T/home} hold=${5:-} sess=${6:-}
  mkdir -p "$T/home"
  ( cd "$(dirname "$(dirname "$w")")" && printf '%s' "$ask" | env -i PATH="$SPATH" ONEIRON_REPLY_VIEW=whole HOME="$h" ${SSH_AUTH_SOCK:+SSH_AUTH_SOCK="$SSH_AUTH_SOCK"} ${sess:+ONEIRON_SESSION="$sess"} "$w" \
      python3 -I -c '
import os, sys, time
d, hold = sys.stdin.read(), sys.argv[1]
if hold:
    open(hold + ".held", "w").close()
    t = time.time()
    while not os.path.exists(hold + ".go") and time.time() - t < 600:
        time.sleep(0.1)
sys.stdout.write("stand-in was handed:\n" + d + "\n[end of what it was handed]\n")' "$hold" ) > "$out" 2> "$out.err"
}
recall_of() { python3 -I -c '
import sys
t, ask = open(sys.argv[1]).read(), sys.argv[2]
body = t.split("stand-in was handed:\n", 1)[1].rsplit("\n[end of what it was handed]\n", 1)[0]
assert body.endswith(ask), "the task is not the end of what the stand-in was handed"
sys.stdout.write(body[: -len(ask)])' "$1" "$2"; }

for k in "${KINDS[@]}"; do
  n=${NAME[$k]}; P=$(person_of "$n"); place=$(rec "$n" place); room=$(rec "$n" room)
  KA=$FA/lead-$n; KB=$TB/lead-$n; COMPANY=$place; ROOM=$room; LEAD=$P; OWNER=owner; A_VAULT=scratch; M1_HOST_B=""
  # kit: the host A form, the ssh form, and the form for a host that is not reached
  HARNESS=$k kit "$n" > "$T/kit.$k.a" 2> "$T/kit.$k.a.err" || red "$k: the host A form of the kit did not print: $(first "$T/kit.$k.a.err")"
  HARNESS=$k VAULT_HOST=$VH kit "$n" > "$T/kit.$k.s" 2> "$T/kit.$k.s.err" || red "$k: the ssh form of the kit did not print: $(first "$T/kit.$k.s.err")"
  HARNESS=$k VAULT_HOST=$GONE kit "$n" > "$T/kit.$k.u" 2> "$T/kit.$k.u.err" || red "$k: the kit for a host not reached did not print: $(first "$T/kit.$k.u.err")"
  for f in a s u; do
    e=$(files "$k" "$T/kit.$k.$f" "$T/ws-$k-$f") || red "$k: the kit's form $f does not hold its MCP entry line and a wrapper that parses: $(first "$T/kit.$k.$f")"
    eval "E_$f=\$e"
  done
  grep -qF -- "a.keys" "$T/kit.$k.s" && red "$k: the ssh form of the kit names the Owner's door"
  grep -qF -- "$KA" "$T/kit.$k.s" || red "$k: the ssh form of the kit does not name the seat's own key folder"
  python3 -I -c '
import json, sys, tomllib
p, host = sys.argv[1], sys.argv[2]
e = tomllib.load(open(p, "rb"))["mcp_servers"]["oneiron"] if p.endswith(".toml") else json.load(open(p))["mcpServers"]["oneiron"]
assert e["command"] == "ssh" and host in e["args"], "the entry runs " + json.dumps([e["command"]] + list(e.get("args") or []))[:200]' "$E_s" "$VH" > "$T/form.$k" 2>&1 \
    || red "$k: the ssh form's MCP entry does not run ssh to the vault's host: $(tail -1 "$T/form.$k")"
  ws_a=$T/ws-$k-a; ws_s=$T/ws-$k-s; ws_u=$T/ws-$k-u
  [ "$k" = sol ] && sub=.prime || sub=.$k
  grep -qF -- "\"host\": \"$VH\"" "$ws_s/$sub/oneiron-seat" || red "$k: the ssh form's wrapper does not name the vault's host"
  grep -q '^SEAT = .*"host"' "$ws_a/$sub/oneiron-seat" && red "$k: the host A form's wrapper names a host"
  echo "kit ($k): green (host A form and ssh form by the one parameter: the entry runs ssh to the vault's host and the wrapper names it; no Owner's door)"

  # mcp: both forms, the same bytes
  # the same stage: the host A form's session held open after its call (a door's start it gave still open, its turn
  # not kept) until the ssh form's session has made its own and ended; then the host A form's ends
  before=$(calls "$VH" mcp); mhold=$T/mhold.$k; rm -f "$mhold.held" "$mhold.go"
  PATH=$SPATH python3 -I "$T/client.py" "$E_a" "$P" "$place" "" "$mhold" "$T/mcp.$k.a.body" > "$T/mcp.$k.a" 2> "$T/mcp.$k.a.err" & pid_m=$!
  for _ in $(seq 1 1500); do [ -e "$mhold.held" ] || ! kill -0 "$pid_m" 2> /dev/null && break; sleep 0.1; done
  [ -e "$mhold.held" ] || { touch "$mhold.go"; wait "$pid_m"; red "$k: the host A form's MCP entry: $(jget "$T/mcp.$k.a" why 2>/dev/null || first "$T/mcp.$k.a" "$T/mcp.$k.a.err")"; }
  PATH=$SPATH python3 -I "$T/client.py" "$E_s" "$P" "$place" "$SSH_HOME" "" "$T/mcp.$k.s.body" > "$T/mcp.$k.s" 2> "$T/mcp.$k.s.err"; rc_s=$?
  touch "$mhold.go"; wait "$pid_m" || red "$k: the host A form's MCP entry: $(jget "$T/mcp.$k.a" why 2>/dev/null || first "$T/mcp.$k.a" "$T/mcp.$k.a.err")"
  [ "$rc_s" = 0 ] || red "$k: the ssh form's MCP entry: $(jget "$T/mcp.$k.s" why 2>/dev/null || first "$T/mcp.$k.s" "$T/mcp.$k.s.err")"
  [ "$(calls "$VH" mcp)" -gt "$before" ] || red "$k: the ssh form's MCP server did not run through ssh to the vault's host"
  for x in list call; do
    [ "$(jget "$T/mcp.$k.s" $x)" = "$(jget "$T/mcp.$k.a" $x)" ] || red "$k: the ssh form's $x answered other bytes than the host A form's ($(jget "$T/mcp.$k.s" $x) against $(jget "$T/mcp.$k.a" $x))"
  done
  echo "mcp ($k): green (through ssh: initialize, tools/list $(jget "$T/mcp.$k.s" tools) tools and people_read answered $(jget "$T/mcp.$k.s" answer) as $n ${P:0:12}; the list and the call the same bytes as the host A form's: $(jget "$T/mcp.$k.s" list), $(jget "$T/mcp.$k.s" bytes) bytes $(jget "$T/mcp.$k.s" call))"

  # start and end: both forms around the stand-in; the recall the same bytes; each end keeps its turn
  # the same stage: the host A form's start, its turn held open by its stand-in; then the ssh form's whole turn; then
  # the host A form's stand-in answers and its hook end runs
  ask_a="kilo$RANDOM$RANDOM"; ask_s="lima$RANDOM$RANDOM"; hold=$T/hold.$k; rm -f "$hold.held" "$hold.go"
  sess_a="seat-kits-ssh-form-$k-a-$(printf %05d%05d $RANDOM $RANDOM)"; sess_s="seat-kits-ssh-form-$k-s-$(printf %05d%05d $RANDOM $RANDOM)"
  standin "$ws_a/$sub/oneiron-seat" "$ask_a" "$T/run.$k.a" "$T/home" "$hold" "$sess_a" & pid_a=$!
  for _ in $(seq 1 1500); do [ -e "$hold.held" ] || ! kill -0 "$pid_a" 2> /dev/null && break; sleep 0.1; done
  [ -e "$hold.held" ] || { touch "$hold.go"; wait "$pid_a"; red "$k: the host A form's stand-in was not handed its words: $(first "$T/run.$k.a.err" "$T/run.$k.a")"; }
  bs=$(calls "$VH" "hook start"); be=$(calls "$VH" "hook end")
  standin "$ws_s/$sub/oneiron-seat" "$ask_s" "$T/run.$k.s" "${SSH_HOME:-$T/home}" "" "$sess_s"; rc_s=$?
  touch "$hold.go"; wait "$pid_a"; rc_a=$?
  [ "$rc_a" = 0 ] || red "$k: the host A form's wrapper exited $rc_a: $(first "$T/run.$k.a.err" "$T/run.$k.a")"
  [ "$rc_s" = 0 ] || red "$k: the ssh form's wrapper exited $rc_s: $(first "$T/run.$k.s.err" "$T/run.$k.s")"
  [ "$(calls "$VH" "hook start")" -gt "$bs" ] || red "$k: the ssh form's hook start did not run through ssh to the vault's host: $(first "$T/run.$k.s.err")"
  [ "$(calls "$VH" "hook end")" -gt "$be" ] || red "$k: the ssh form's hook end did not run through ssh to the vault's host: $(first "$T/run.$k.s.err")"
  recall_of "$T/run.$k.a" "$ask_a" > "$T/recall.$k.a" 2> "$T/recall.$k.a.err" || red "$k: the host A form's stand-in: $(first "$T/recall.$k.a.err")"
  recall_of "$T/run.$k.s" "$ask_s" > "$T/recall.$k.s" 2> "$T/recall.$k.s.err" || red "$k: the ssh form's stand-in: $(first "$T/recall.$k.s.err")"
  grep -qF -- "- task ${TASK[$k]} given to you by name at the table, assigned: s-$k" "$T/recall.$k.s" \
    || red "$k: the ssh form's hook start did not hand the harness the row given to $n by name: $(first "$T/run.$k.s" "$T/run.$k.s.err")"
  # the host A form's recall with the ssh form's session in place of its own: what the ssh form's must be, byte for byte
  python3 -I -c 'import sys; open(sys.argv[2], "w").write(open(sys.argv[1]).read().replace(sys.argv[3], sys.argv[4]))' "$T/recall.$k.a" "$T/recall.$k.a.as-s" "$sess_a" "$sess_s"
  cmp -s "$T/recall.$k.a.as-s" "$T/recall.$k.s" || red "$k: the ssh form's recall is not the same bytes as the host A form's (each with its own session): $(diff "$T/recall.$k.a.as-s" "$T/recall.$k.s" | head -4 | tr '\n' ' ' | cut -c1-240)"
  named=$(grep -c -F -- "$sess_s" "$T/recall.$k.s")
  echo "start ($k): green (through ssh, the recall the same $(wc -c < "$T/recall.$k.s") bytes as the host A form's$([ "$named" -gt 0 ] && echo ", each naming its own session in $named line (what was carried, the same turns)"), with $(grep -F -- "- task ${TASK[$k]}" "$T/recall.$k.s" | cut -c1-80))"
  room_of a "$T/room.$k" || red "$k: $WHY"
  for f in a s; do
    eval "ask=\$ask_$f"
    kept=$(sed -n 's/^kept turn \([^ ]*\) in room \(.*\)$/\1 \2/p' "$T/run.$k.$f.err" | tail -1)
    [ -n "$kept" ] && [ "${kept#* }" = "$room" ] || red "$k: the $f form's hook end did not answer 'kept turn ... in room $room': $(first "$T/run.$k.$f.err")"
    turn=$(python3 -I -c '
import json, sys
for t in reversed(json.load(open(sys.argv[1]))):
    text = "\n".join(m.get("text") or "" for m in t["messages"])
    if t["turn"] == sys.argv[4] and t["row"]["author"] == sys.argv[2] and t["end"] == "Complete" and sys.argv[3] in text and "stand-in was handed" in text:
        print(t["turn"]); break' "$T/room.$k" "$P" "$ask" "${kept%% *}")
    [ -n "$turn" ] || red "$k: the $f form's hook end kept no Complete turn of $n with what the stand-in said: $(first "$T/run.$k.$f.err") $(head -c 200 "$T/room.$k")"
    eval "turn_$f=\$turn"
  done
  echo "end ($k): green (through ssh: 'kept turn ${turn_s:0:12} in room ${room:0:12}', the host A form's line but its own turn ${turn_a:0:12}; read Complete in $n's room by ${P:0:12} with what the stand-in said)"

  # gone: a host that is not reached ends each hook with one named line inside its time limit; the turn goes on
  ask_u="mike$RANDOM$RANDOM"; t0=$(date +%s.%N)
  standin "$ws_u/$sub/oneiron-seat" "$ask_u" "$T/run.$k.u" "${SSH_HOME:-$T/home}"; rc=$?
  secs=$(python3 -I -c "import sys; print(round($(date +%s.%N) - $t0, 1))")
  limit=$(sed -n 's/^LIMIT = \([0-9]*\)$/\1/p' "$ws_u/$sub/oneiron-seat")
  [ "$rc" = 0 ] || red "$k: with the host not reached the wrapper exited $rc, not as the stand-in did: $(first "$T/run.$k.u.err")"
  [ "$(recall_of "$T/run.$k.u" "$ask_u" 2>&1)" = "" ] || red "$k: with the host not reached the stand-in was handed more than its task: $(first "$T/run.$k.u")"
  for e in start end; do
    [ "$(grep -c "^oneiron-seat: hook $e: .*$GONE" "$T/run.$k.u.err")" = 1 ] \
      || red "$k: with the host not reached, hook $e did not end with one line naming the host: $(first "$T/run.$k.u.err")"
  done
  [ -n "$limit" ] && python3 -I -c "import sys; sys.exit(0 if $secs < $limit else 1)" \
    || red "$k: with the host not reached the two hooks took $secs s, past the hook's time limit (${limit:-none} s)"
  echo "gone ($k): green (host $GONE: $(grep -m1 "^oneiron-seat: hook start" "$T/run.$k.u.err" | cut -c1-240); both hooks ended in $secs s together, inside the hook's own limit of $limit s; the stand-in was handed its task and the wrapper exited 0)"
  SAID[$k]="$k (hook start, hook end and people_read through ssh, the same bytes; host not reached: two named lines in $secs s)"
done
echo "real starts: codex UNRUN, grok UNRUN (q139: no sign-in, no install; the stand-in harness took each one's place around its wrapper)"
SSH_AFTER=$(ssh_state)
[ "$SSH_AFTER" = "$SSH_BEFORE" ] || red "the account's ~/.ssh does not read the same after the check ($SSH_BEFORE, then $SSH_AFTER): a key or a setting changed"
echo "no key added: the account's ~/.ssh reads the same before and after ($SSH_AFTER); the seats' keys stay in their folders on the vault's host"
echo "kits ssh form: green: the three kits reach the vault's host through ssh: ${SAID[codex]}, ${SAID[grok]}, ${SAID[sol]}; far machine: ${FAR%% (*}"
