#!/usr/bin/env bash
# wrapper_start_reaches_the_model.sh: THROUGH THE WRAPPER THE START REACHES THE MODEL (row m3-wrapper-start-reaches-the-model;
# q125 (1)). A seat on a harness with no start hook (codex, grok, sol: prime-agent shows its model no server's
# instructions, HOOK-START-LENGTH.md of the lane) reads its start as the first lines of its first prompt: the kit's
# wrapper (tools/m2/attach.sh --harness codex|grok|sol, <workspace>/.<kind>/oneiron-seat) runs hook start before the
# harness's command and hands it the start, then the seat's task unchanged. Its OWN scratch vault on A (this machine)
# and B (a second host on this machine), a throwaway home, no unit, no lane or trial folder, no key printed; no lead and
# no job is started. Three seats, codex1, grok1 and sol1, are attached as the lane attaches a builder, each given a row
# of a table by name, each with a charter of 13,300 characters (so a start is long: it has its head and its end mark).
# THE STUB HARNESS (no model) is the command after the wrapper's name: it records the prompt it is handed whole, then,
# as a harness does, starts the kit's MCP server (the entry of the kit's own file, TOML for codex and grok, prime-agent's
# settings for sol) from an agent process below its own command (a launcher and its agent: codex's, sol's script and
# prime-agent), with the short list of variables an MCP client hands a server and the entry's own (no ONEIRON_SESSION),
# and calls initialize, tools/list and two tools; then it ends the server and answers. One case a kind in the host A
# form, and codex in the SSH form (--vault-host; a STUB ssh on the PATH plays the vault's host: it runs the command here
# with a login's bare variables and the one sshd sets, SSH_CONNECTION):
#   prompt   the recorded prompt begins with the start (its head, "the start in parts: N characters", in its first
#            1,000 characters; its end mark, "the end of the start: N characters", ends its N-th character; the row
#            given to the seat by name and the charter's last clause inside) and ends with the task, unchanged, after
#            one blank line;
#   one      one start: one head and one end mark in the prompt, and no start at the door: the server's instructions
#            and its tool replies hold no "THE START AT THE DOOR" (the wrapper's start is marked as a hook's);
#   closed   no open session after: the turn the wrapper's hook end kept is Complete in the seat's room, no turn of the
#            room stands open, and the seat's key folder holds no open mark.
# THEN ONE REAL START of each harness whose command is on this host (on the PATH or in ~/.local/bin): sol (prime-agent
# through the sol kit, its tools on and its session kept, as the kit runs it; --small: one prompt, no autonomous
# continuations), codex, grok. The seat's charter is
# written again with a marker "<<MARK nnn>>" every 1,000 characters (60,000 characters), the wrapper hands the real
# harness the start and one prompt (name the first and the last marker seen); the line says how much of a first prompt
# that harness shows: the prompt's length, the markers named and their offsets in it, and the door's starts in the
# seat's room (none: the wrapper gave it). No command, no login or no answer: "UNRUN" on that line, no red;
# WRAPPER_START_REAL=0 runs none (UNRUN, not asked). With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [WRAPPER_START_REAL=0] bash tools/m3/wrapper_start_reaches_the_model.sh [--keep]
# One line a case and a real start, then the last line: "wrapper start: green: ..." or "wrapper start: red, <first
# unexpected answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "wrapper start: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
as_seat() { local n=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$n" ONEIRON_PLACE="$(rec "$n" place)" ONEIRON_ROOM="$(rec "$n" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": sys.argv[3:], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
# charter <characters> <marks>: a charter of that many characters, a numbered clause a line; with marks=1 a marker
# "<<MARK nnn>>" begins every 1,000 characters of it
charter() { python3 -I - "$@" <<'PY'
import sys
size, marks = int(sys.argv[1]), sys.argv[2] == "1"
if marks:
    out = []
    for i in range(size // 1000):
        head = f"<<MARK {i + 1:03d}>> "
        out.append((head + "clause of the measured charter: fold one ledger, measure it, publish only what was measured. " * 12)[:999] + "\n")
    text = "".join(out)
else:
    lines, n = ["# The charter of the fixture seat"], 0
    while sum(len(l) + 1 for l in lines) <= size:
        n += 1
        lines.append(f"- clause {n:05d} of the charter: fold one ledger, measure it, publish only what was measured.")
    text = "\n".join(lines)
text = text[:size].rstrip("\n")
sys.stdout.write(text[:-1] + "." if text.endswith("\n") else text)
PY
}
KINDS=(codex grok sol); declare -A NAME=([codex]=codex1 [grok]=grok1 [sol]=sol1) TASK=() SAID=()
for k in "${KINDS[@]}"; do lane_builder "${NAME[$k]}" || red "the seat ${NAME[$k]} was not attached: $WHY"; done
python3 -I - "$T/table.sqlite" <<'PY' || red "the three-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for pos, k in enumerate(("codex", "grok", "sol"), 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (f"w-{k}", "build", float(pos), "7", f"the row given to the {k} seat", "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import codex1 "$T/rows.json" || red "the import: $WHY"
for k in "${KINDS[@]}"; do
  n=${NAME[$k]}
  TASK[$k]=$(task_of "w-$k"); [ -n "${TASK[$k]}" ] || red "the import recorded no task for w-$k: $(first "$FA/imported")"
  oa call tasks.assign --place "$TABLE" "{\"task\":\"${TASK[$k]}\",\"to\":\"$(person_of "$n")\"}" > "$T/assign.$k" 2> "$T/assign.$k.err" \
    && [ "$(jget "$T/assign.$k" answer)" = done ] || red "the Owner's tasks.assign of w-$k to $n: $(first "$T/assign.$k.err" "$T/assign.$k")"
  charter 13300 0 > "$T/charter.$k"
  as_seat "$n" call notes.create --place "$(rec "$n" place)" "$(note_args charter "$(cat "$T/charter.$k")" charter)" > "$T/ch.$k" 2> "$T/ch.$k.err" \
    && [ "$(jget "$T/ch.$k" answer)" = done ] || red "$n's charter: $(first "$T/ch.$k.err" "$T/ch.$k")"
done
echo "seated: codex1, grok1 and sol1, each at a place of its own with its room, each given its row by name at the table and holding a charter of 13,300 characters"

# the far machine: a stub ssh on the PATH that notes each call and runs the command here with a login's bare variables
# and the one sshd sets (the vault's host), or is not reached (any other host)
VH=vault-host; mkdir -p "$T/sshbin" "$T/home"; : > "$T/ssh.log"
cat > "$T/sshbin/ssh" <<PY
#!/usr/bin/env python3
import os, sys, time
LOG, VAULT = "$T/ssh.log", "$VH"
a, i, opts = sys.argv[1:], 0, {}
while i < len(a) and a[i].startswith("-"):
    if a[i] == "-o":
        k, _, v = a[i + 1].partition("="); opts[k.lower()] = v
    i += 2 if a[i] in ("-o", "-p", "-i", "-l", "-F", "-J", "-E", "-b", "-c", "-D", "-L", "-R", "-S", "-W", "-w", "-m", "-Q", "-O", "-e", "-B", "-I") else 1
host, cmd = (a[i] if i < len(a) else ""), " ".join(a[i + 1:])
with open(LOG, "a") as f:
    f.write(host + "\t" + " ".join(cmd.split()[-2:]) + "\n")
if host != VAULT:
    time.sleep(int(opts.get("connecttimeout") or 0)); sys.stderr.write(f"ssh: connect to host {host} port 22: Connection timed out\n"); sys.exit(255)
view = os.environ.get("ONEIRON_REPLY_VIEW")
if view:  # ssh hands no variable on: the view this check asks for by name goes in the far command
    cmd = f"export ONEIRON_REPLY_VIEW={view}; {cmd}"
os.execve("/bin/sh", ["sh", "-c", cmd], {"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/"), "USER": os.environ.get("USER", ""),
                                         "SSH_CONNECTION": "192.0.2.1 50000 192.0.2.2 22"})
PY
chmod 755 "$T/sshbin/ssh"
SPATH="$T/sshbin:/usr/bin:/bin"

# THE STUB HARNESS: <kind> <entry> <record folder> (the launcher: records the prompt, runs its agent) [--agent]
cat > "$T/harness.py" <<PY
import json, os, subprocess, sys, tomllib
sys.path.insert(0, "$m2")
from mcp_client import Red, Session, whole
DOOR = "THE START AT THE DOOR"
kind, entry, rec = sys.argv[1:4]
if len(sys.argv) == 4:
    prompt = sys.stdin.read()
    with open(os.path.join(rec, "prompt"), "w") as f:
        f.write(prompt)
    a = subprocess.run([sys.executable, "-I", os.path.abspath(__file__), kind, entry, rec, "--agent"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, text=True)
    sys.stdout.write(f"the stub harness ({kind}) was handed {len(prompt)} characters; its agent said: {a.stdout.strip()}\n")
    sys.exit(a.returncode)
s, seen = None, {"instructions": 0, "replies": [], "ok": False}
try:
    if entry.endswith(".toml"):
        e = tomllib.load(open(entry, "rb"))["mcp_servers"]["oneiron"]
        env = {k: str(v) for k, v in (e.get("env") or {}).items()}
        env.update({k: os.environ[k] for k in e.get("env_vars") or [] if k in os.environ})
    else:
        e = json.load(open(entry))["mcpServers"]["oneiron"]
        env = {k: os.environ.get(v["env"], "") for k, v in (e.get("env") or {}).items()}
    base = {k: os.environ[k] for k in ("PATH", "HOME", "USER", "LANG", "TERM") if k in os.environ}
    os.environ.clear(); os.environ.update(base, **env)
    s = Session([e["command"]] + list(e.get("args") or []), 120)
    r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
    seen["instructions"] = ((r.get("result") or {}).get("instructions") or "").count(DOOR)
    s.send("notifications/initialized", notify=True)
    tl = s.send("tools/list")
    if "error" in tl: raise Red(f"tools/list: {json.dumps(tl['error'])[:200]}")
    for i in range(2):
        r = s.call("notes_list", {"kind": "plan", "tag": None, "about": None, "count": 1}, None)
        if r.get("isError"): raise Red(f"call {i + 1}: {r['content'][0]['text'][:200]}")
        out = whole(s, r, f"call {i + 1}")
        if out.get("answer") != "done": raise Red(f"call {i + 1} answered {out.get('answer')}")
        seen["replies"].append(sum((c.get("text") or "").count(DOOR) for c in r.get("content", [])))
    seen["ok"] = True
except (Red, OSError, KeyError, ValueError, tomllib.TOMLDecodeError) as x:
    seen["why"] = f"{type(x).__name__}: {x}"
finally:
    if s is not None:
        s.close()
        seen["server_exit"] = s.p.returncode
json.dump(seen, open(os.path.join(rec, "server.json"), "w"))
print(f"server: instructions {seen['instructions']} door starts, replies {seen['replies']}" if seen["ok"] else f"server: {seen.get('why')}")
sys.exit(0 if seen["ok"] else 1)
PY

# THE READ: <record folder> <task> <seat's task id> <charter> <key folder> <program> <place> <room> <door>: the prompt, the
# one start and the room after; one JSON line
cat > "$T/read.py" <<'PY'
import json, os, re, subprocess, sys
rec, task, row, charter, key, program, place, room, door = sys.argv[1:10]
HEAD, END, DOOR = "the start in parts: ", "the end of the start: ", "THE START AT THE DOOR"
def red(why):
    print(json.dumps({"ok": False, "why": why})); sys.exit(1)
p = open(os.path.join(rec, "prompt")).read() if rec != "-" else ""
total, m, srv = None, None, {}
if rec != "-":
  if not p.endswith("\n\n" + task): red(f"the prompt does not end with the task after one blank line: ...{p[-120:]!r}")
  start = p[: -len(task) - 2]
  m = re.search(r"^" + re.escape(HEAD) + r"(\d+) characters in all", start[:1000], re.M)
  if not m: red(f"the prompt's first 1,000 characters hold no head of a start: {start[:200]!r}")
  if start[: m.start()].count("\n") > 1: red(f"the head is not the prompt's first or second line: {start[:200]!r}")
  total = int(m.group(1))
  last = start.rsplit("\n", 1)[-1]
  if last != f"{END}{total} characters in all": red(f"the start's last line before the task is not its end mark: {last[:120]!r}")
  if len(start) + 1 != total: red(f"the start in the prompt is {len(start) + 1} characters, its head says {total}")
  if start.count(HEAD) != 1 or start.count(END) != 1: red(f"the prompt holds {start.count(HEAD)} heads and {start.count(END)} end marks, not one start")
  if start.count(DOOR): red("the prompt holds the door's start")
  if f"- task {row} given to you by name at the table" not in start: red("the start does not hold the row given to the seat by name")
  clause = charter.rstrip().rsplit("\n", 1)[-1]
  if clause not in start: red(f"the start does not hold the charter's last clause {clause[:60]!r}")
  srv = json.load(open(os.path.join(rec, "server.json")))
env = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room}
left, door_turns, turns, after = [], 0, 0, None
while True:
    a = {"room": room, "after": after, "rows": 200, "order": "OldestFirst", "limit": 400}
    r = subprocess.run([program, "call", "talk.read.room", "--place", place, json.dumps(a)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
    try:
        out = json.loads(r.stdout)
    except ValueError:
        out = {}
    if out.get("answer") != "done": red(f"talk.read.room as the seat: {(r.stdout or r.stderr).strip()[:300]}")
    page = out["output"]
    for t in page.get("turn_headers") or page.get("turns") or []:
        turns += 1
        text = "\n".join((m.get("text") or "") for m in t.get("messages") or [])
        session = next((l[len("session: "):] for l in text.split("\n") if l.startswith("session: ")), "")
        door_turns += session.startswith("door-start-")
        if t.get("end") != "Complete":
            left.append(session or "no session line")
    after = page.get("next_after")
    if not after: break
marks = os.listdir(os.path.join(key, "sessions-open")) if os.path.isdir(os.path.join(key, "sessions-open")) else []
print(json.dumps({"ok": True, "total": total, "prompt": len(p), "head_at": m.start() if m else None, "instructions": srv.get("instructions"), "replies": srv.get("replies"),
                  "server_ok": srv.get("ok"), "server_why": srv.get("why", ""), "turns": turns, "left": left, "door_turns": door_turns, "marks": [x for x in marks if "." not in x]}))
PY

files() { # <kind> <kit> <workspace>: writes the kit's two files there; prints the entry's path
  local k=$1 kit=$2 ws=$3 at entry
  if [ "$k" = sol ]; then at=$ws/.prime; entry=$at/agent/settings.json; else at=$ws/.$k; entry=$at/config.toml; fi
  mkdir -p "$(dirname "$entry")"
  awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$kit" > "$entry"
  sed -n '/^#!\/usr\/bin\/env python3$/,/^# end of oneiron-seat$/p' "$kit" > "$at/oneiron-seat"; chmod 700 "$at/oneiron-seat"
  [ -s "$entry" ] && [ -s "$at/oneiron-seat" ] && python3 -I -c 'import ast,sys; ast.parse(open(sys.argv[1]).read())' "$at/oneiron-seat" || return 1
  echo "$entry"
}
wrapper_of() { [ "$1" = sol ] && echo "$2/.prime/oneiron-seat" || echo "$2/.$1/oneiron-seat"; }

CASES=("codex a" "grok a" "sol a" "codex s")
for c in "${CASES[@]}"; do
  k=${c% *}; f=${c#* }; n=${NAME[$k]}; place=$(rec "$n" place); room=$(rec "$n" room)
  KA=$FA/lead-$n; KB=$TB/lead-$n; COMPANY=$place; ROOM=$room; LEAD=$(person_of "$n"); OWNER=owner; A_VAULT=scratch; M1_HOST_B=""
  form="host A form"; [ "$f" = s ] && form="SSH form"
  if [ "$f" = s ]; then HARNESS=$k VAULT_HOST=$VH kit "$n" > "$T/kit.$k.$f" 2> "$T/kit.$k.$f.err"; else HARNESS=$k kit "$n" > "$T/kit.$k.$f" 2> "$T/kit.$k.$f.err"; fi \
    || red "$k: the $form of the kit did not print: $(first "$T/kit.$k.$f.err")"
  ws=$T/ws-$k-$f; entry=$(files "$k" "$T/kit.$k.$f" "$ws") || red "$k: the kit's $form holds no MCP entry line and a wrapper that parses: $(first "$T/kit.$k.$f")"
  w=$(wrapper_of "$k" "$ws"); mkdir -p "$T/rec.$k.$f"
  ask="Name the ledger you fold first, then fold it ($k, $form, $RANDOM$RANDOM)."
  before=$(grep -c . "$T/ssh.log")
  ( cd "$ws" && printf '%s' "$ask" | env -i PATH="$SPATH" ONEIRON_REPLY_VIEW=whole HOME="$T/home" "$w" python3 -I "$T/harness.py" "$k" "$entry" "$T/rec.$k.$f" ) > "$T/run.$k.$f" 2> "$T/run.$k.$f.err" \
    || red "$k ($form): the wrapper around the stub harness exited non-zero: $(first "$T/run.$k.$f" "$T/run.$k.$f.err")"
  if [ "$f" = s ]; then
    [ "$(tail -n +$((before + 1)) "$T/ssh.log" | grep -c "hook start")" -ge 1 ] && [ "$(tail -n +$((before + 1)) "$T/ssh.log" | grep -c "mcp")" -ge 1 ] \
      || red "$k ($form): the hook and the server did not run through ssh to the vault's host: $(first "$T/ssh.log")"
  fi
  ! grep -q 'oneiron hook:\|did not run\|did not answer' "$T/run.$k.$f.err" || red "$k ($form): a hook said: $(grep -m1 'oneiron hook:\|did not run\|did not answer' "$T/run.$k.$f.err" | cut -c1-300)"
  grep -q '^the stub harness' "$T/run.$k.$f" || red "$k ($form): the wrapper did not pass on what the stub harness said: $(first "$T/run.$k.$f")"
  kept=$(sed -n 's/^kept turn \([^ ]*\) in room \(.*\)$/\1 \2/p' "$T/run.$k.$f.err" | tail -1)
  [ -n "$kept" ] && [ "${kept#* }" = "$room" ] || red "$k ($form): the hook end did not answer 'kept turn ... in room ${room:0:12}': $(first "$T/run.$k.$f.err")"
  python3 -I "$T/read.py" "$T/rec.$k.$f" "$ask" "${TASK[$k]}" "$(cat "$T/charter.$k")" "$KA" "$PA" "$place" "$room" "$SEAT_A" > "$T/read.$k.$f" 2> "$T/read.$k.$f.err" \
    || red "$k ($form): $(jget "$T/read.$k.$f" why 2>/dev/null || first "$T/read.$k.$f.err")"
  j() { jget "$T/read.$k.$f" "$1"; }
  [ "$(j server_ok)" = True ] || [ "$(j server_ok)" = true ] || red "$k ($form): the stub harness's MCP server: $(j server_why)"
  [ "$(j instructions)" = 0 ] && [ "$(j replies)" = "[0, 0]" ] || red "$k ($form): the door gave a second start: instructions $(j instructions), replies $(j replies) ('THE START AT THE DOOR')"
  [ "$(j left)" = "[]" ] && [ "$(j marks)" = "[]" ] && [ "$(j door_turns)" = 0 ] || red "$k ($form): sessions left open after the command: turns $(j left), marks $(j marks), the door's turns $(j door_turns)"
  echo "$k ($form): green: the prompt ($(j prompt) characters) begins with the start (its head at $(j head_at), $(j total) characters to its end mark, the row w-$k by name and the charter whole) and ends with the task; one start (the server's instructions and its two tool replies hold no door's start); turn ${kept%% *} kept Complete in $n's room, none of its $(j turns) turns and no mark open after"
  SAID[$c]="$k ($form): $(j total)"
done

# THE REAL STARTS: one each of the harnesses whose command is on this host
real_cmd() { command -v "$1" 2> /dev/null || { [ -x "$HOME/.local/bin/$1" ] && echo "$HOME/.local/bin/$1"; }; }
REAL_SAID=()
cat > "$T/recorder.py" <<'PY'
import subprocess, sys
data = sys.stdin.read()
open(sys.argv[1], "w").write(data)
sys.exit(subprocess.run(sys.argv[2:], input=data, text=True).returncode)
PY
QUESTION="This is a measurement of what you were shown, not a task. Do not call any tool and do not read any file. Markers of the form <<MARK nnn>> stand in the text above. Answer with ONE line only, in this form: FIRST: <<MARK nnn>> LAST: <<MARK nnn>> END: yes|no (END: yes when you see a line that begins 'the end of the start: ' above this question)."
for k in sol codex grok; do
  bin=$k; n=${NAME[$k]}
  if [ "${WRAPPER_START_REAL:-1}" = 0 ]; then line="real start ($k): UNRUN (not asked: WRAPPER_START_REAL=0)"; echo "$line"; REAL_SAID+=("$k UNRUN"); continue; fi
  cmd=$(real_cmd "$bin")
  if [ -z "$cmd" ]; then line="real start ($k): UNRUN (no $bin on this host)"; echo "$line"; REAL_SAID+=("$k UNRUN"); continue; fi
  charter 60000 1 > "$T/mcharter.$k"
  as_seat "$n" call notes.create --place "$(rec "$n" place)" "$(note_args charter "$(cat "$T/mcharter.$k")" charter)" > "$T/mch.$k" 2> "$T/mch.$k.err" \
    && [ "$(jget "$T/mch.$k" answer)" = done ] || red "$n's marked charter: $(first "$T/mch.$k.err" "$T/mch.$k")"
  ws=$T/ws-$k-a
  case $k in
    sol) run=("$cmd" -t low --tools --small); ver="(prime-agent $("$(real_cmd prime-agent || echo prime-agent)" --version 2>/dev/null | head -1))" ;;
    codex) run=("$cmd" exec -); ver=$("$cmd" --version 2>/dev/null | head -1) ;;
    grok) run=("$cmd" --prompt-file /dev/stdin); ver=$("$cmd" --version 2>/dev/null | head -1) ;;
  esac
  w=$(wrapper_of "$k" "$ws"); t0=$(date +%s)
  ( cd "$ws" && printf '%s' "$QUESTION" | env -u ONEIRON_SESSION -u ONEIRON_TABLE PATH="$(dirname "$cmd"):$PATH" timeout 900 "$w" python3 -I "$T/recorder.py" "$T/real.$k.prompt" "${run[@]}" ) > "$T/real.$k" 2> "$T/real.$k.err"; rc=$?
  secs=$(( $(date +%s) - t0 ))
  python3 -I - "$T/real.$k.prompt" "$T/real.$k" "$QUESTION" > "$T/real.$k.line" <<'PY'
import re, sys
try:
    p = open(sys.argv[1]).read()
except OSError:
    print("NOPROMPT"); sys.exit(0)
said = open(sys.argv[2]).read()
found = [(int(m.group(1)), m.start()) for m in re.finditer(r"<<MARK (\d{3})>>", p)]
at = {}
for n, o in found:
    at.setdefault(n, o)   # a marker's first place in the prompt (the start's head quotes a part's first line)
marks = sorted(at.items())
m = re.search(r"FIRST:\s*<{0,2}\s*MARK\s*(\d+)\s*>{0,2}.*?LAST:\s*<{0,2}\s*MARK\s*(\d+)\s*>{0,2}.*?END:\s*(yes|no)", said, re.S | re.I)
if not m or not marks:
    print("NOANSWER " + " ".join(said.split())[:160]); sys.exit(0)
a, b, end = int(m.group(1)), int(m.group(2)), m.group(3).lower()
whole = a == marks[0][0] and b == marks[-1][0] and end == "yes"
print(f"a first prompt of {len(p)} characters (the start {len(p) - len(sys.argv[3]) - 2}, then the task), markers {marks[0][0]:03d} to {marks[-1][0]:03d} at offsets {marks[0][1]} to {marks[-1][1]}; "
      f"the model named FIRST MARK {a:03d} (at {at.get(a, 'none')}) LAST MARK {b:03d} (at {at.get(b, 'none')}) END {end}: " + ("WHOLE" if whole else f"it shows up to about character {at.get(b, 0) + 1000} of {len(p)}"))
PY
  got=$(cat "$T/real.$k.line")
  python3 -I "$T/read.py" - x x x "$FA/lead-$n" "$PA" "$(rec "$n" place)" "$(rec "$n" room)" "$SEAT_A" > "$T/real.$k.room" 2> "$T/real.$k.room.err"
  room="the seat's room after: $(jget "$T/real.$k.room" door_turns 2>/dev/null || echo unread) turns of the door's start, open turns $(jget "$T/real.$k.room" left 2>/dev/null || echo unread)"
  case "$got" in
    NOPROMPT|NOANSWER*) line="real start ($k): UNRUN ($bin ${ver:-of no version} ran $secs s, exit $rc, and gave no answer: ${got#NOANSWER }$(first "$T/real.$k.err" | cut -c1-160))" ;;
    *) line="real start ($k): $bin ${ver:-of no version} through the $k kit's wrapper, $secs s: $got; $room" ;;
  esac
  echo "$line"; case "$got" in NOPROMPT|NOANSWER*) REAL_SAID+=("$k UNRUN") ;; *) REAL_SAID+=("$k ${got##*: }") ;; esac
done
echo "wrapper start: green: through the wrapper each kind's harness was handed the start first and the task last, unchanged, with one start and no session open after: ${SAID[codex a]}, ${SAID[grok a]}, ${SAID[sol a]} and ${SAID[codex s]} characters of start; real starts: $(IFS=,; echo "${REAL_SAID[*]}" | sed 's/,/, /g')"
