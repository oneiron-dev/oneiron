#!/usr/bin/env bash
# hooked_seat_gets_one_start.sh: A SEAT WITH A START HOOK GETS ONE START AND THE DOOR CLOSES ITS OWN SESSION (row
# m3-hooked-seat-gets-one-start). After the door's row (start_at_the_door_with_no_hook.sh) the kit's MCP server gave the
# start at initialize and in the first tool reply whenever it found no hook mark of the session: a harness that connects
# its MCP servers before its start hook runs (Claude Code may) got two starts, the SSH form got two (server and hook
# share no process), and the door's own start opened a session door-start-... in the seat's room that nothing closed.
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), made and removed here: no
# unit, no lane or trial folder, no real company's folder, no harness, no lead and no model started, no key printed. A
# fixture company moves in by the one command (tools/m3/move_company_in.sh; its kit is claude-code's, written before
# this row's word); its lead writes a charter of 13,300 characters (so a start is long and has its head); then a STUB of
# a harness (a process that starts the lead's MCP server as a harness does, and runs hook start and hook end as its
# hooks do) runs each case:
#   mcp-first    an entry without the word: initialize and tools/list, then hook start, then three tool calls
#   hook-first   hook start, then the server: initialize, three tool calls
#   reply-first  the server's first tool reply comes before the hook: the reply carries the door's start, the hook
#                start that follows gives none (one line says the door gave it), the later replies none
#   hook-never   no hook runs: the first tool reply carries the start, the later ones none; the server ends as its
#                input closes and ends the turn its own start opened
#   ssh-form     the SSH form's two processes: the server and the hook each as at the far end of its own ssh (the
#                variable SSH_CONNECTION, and the hook detached: it shares no process with the server, no session
#                is handed on); MCP first, then the hook, then three tool calls
#   old-entry    the MCP entry of the kit the move wrote (claude-code's, no word): initialize holds no start, as
#                before the door's row; the hook gives the one start
#   server-end   no hook runs; the server ends by SIGTERM (a signal it can catch) and ends its own start's turn
# Each case prints the starts the seat saw (the instructions', the hook's and the replies') and the sessions left open in
# the seat's room after its end (turns of the room not Complete): 1 and 0.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/hooked_seat_gets_one_start.sh [--keep]
# One line a case, then the last line: "one start: green: ..." or "one start: red, <first unexpected answer>"; exit 0,
# 1, 2 (usage). LEFT, not built: a server killed without an end (SIGKILL) leaves its own start's turn open.
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "one start: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
CO=co-once; F=$T/folder-$CO
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": sys.argv[3:], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }

cat > "$T/one_start.py" <<'PY'
import json, os, signal, subprocess, sys, time
sys.path.insert(0, sys.argv[1])
from mcp_client import Red, Session, whole
case, program, key, door, place, room, kit = sys.argv[2:9]
HEAD, DOOR, GIVEN, WORD = "the start in parts: ", "THE START AT THE DOOR", "the start of this session was given at the door", "--start-at-door"
FAR = {"SSH_CONNECTION": "192.0.2.1 50000 192.0.2.2 22"}   # what sshd sets at the far end (a documentation address)

def red(why):
    print(f"RED {case}: {why}"); sys.exit(1)

env = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room}

def run_hook(event, session, said="", far=False):
    """A hook of the stub harness: a child of the harness, or (far) at the far end of an ssh of its own: detached, so
    it shares no process with the server, with the variable sshd sets."""
    line = [program, "hook", event, "--session", session]
    e = dict(env, **FAR) if far else env
    if not far:
        p = subprocess.run(line, input=said, env=e, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
        return p.returncode, p.stdout, p.stderr
    r, w = os.pipe(); r2, w2 = os.pipe(); ri, wi = os.pipe()
    pid = os.fork()
    if pid == 0:
        try:
            os.setsid()
            if os.fork():
                os._exit(0)
            os.dup2(ri, 0); os.dup2(w, 1); os.dup2(w2, 2)
            for fd in (r, w, r2, w2, ri, wi): os.close(fd)
            os.execve(program, line, e)
        finally:
            os._exit(127)
    os.close(w); os.close(w2); os.close(ri)
    os.waitpid(pid, 0)
    os.write(wi, said.encode()); os.close(wi)
    with os.fdopen(r, encoding="utf-8") as o, os.fdopen(r2, encoding="utf-8") as er:
        out = o.read(); err = er.read()
    return 0, out, err

def hook_start(session, far=False):
    rc, out, err = run_hook("start", session, "", far)
    if rc != 0 or "oneiron hook:" in err: red(f"hook start of {session}: {err.strip()[:300] or out[:200]!r}")
    if DOOR in out: red("the hook's start holds the door's line")
    return out

def hook_end(session, far=False):
    rc, out, err = run_hook("end", session, "asked: the stub's task\ndone and said: the stub harness ended its turn\n", far)
    # after the door's start (reply-first) the hook opened no turn of its own: its end keeps the turn as one of its own,
    # and says so while the door's turn stands open (it is ended by the server's end)
    told = [l for l in err.splitlines() if "oneiron hook:" in l and not (case == "reply-first" and "has no open turn of its own" in l)]
    if case == "reply-first" and len(told) < len([l for l in err.splitlines() if "oneiron hook:" in l]):
        said.append("its end kept the turn as one of its own beside the door's open turn")
    if rc != 0 or told: red(f"hook end of {session}: {err.strip()[:300] or out[:200]!r}")

def entry(word=False):
    """A kit's MCP entry as the stub starts it: the command and its variables."""
    return ["env", "-i", "PATH=/usr/bin:/bin", f"ONEIRON_DOOR={door}", f"ONEIRON_PLACE={place}", f"ONEIRON_ROOM={room}", "ONEIRON_REPLY_BUDGET=8000",
            program, "--as", key, "mcp"] + ([WORD] if word else [])

def kit_entry():
    """The MCP entry of the kit the move wrote (claude-code's): the first mcpServers line, as Claude Code starts it."""
    for line in open(kit, encoding="utf-8"):
        if line.startswith('{"mcpServers"'):
            e = json.loads(line)["mcpServers"]["oneiron"]
            if WORD in e["args"]: red(f"the kit's entry of a hooked harness holds the word {WORD}: {e['args']}")
            return ["env", "-i", "PATH=/usr/bin:/bin"] + [f"{k}={v}" for k, v in e.get("env", {}).items()] + [e["command"]] + e["args"]
    red(f"the kit {kit} holds no MCP entry")

def initialize(s):
    r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
    words = (r.get("result") or {}).get("instructions")
    if not isinstance(words, str): red(f"the initialize reply holds no instructions: {json.dumps(r)[:200]}")
    s.send("notifications/initialized", notify=True)
    return words.count(DOOR)

def tools_list(s):
    a = s.send("tools/list")
    if "error" in a: red(f"tools/list: {a['error']}")

def replies(s, n):
    """n tool calls; the door's starts in each reply."""
    seen = []
    for i in range(n):
        r = s.call("notes_list", {"kind": "plan", "tag": None, "about": None, "count": 1}, None)
        if r.get("isError"): red(f"call {i + 1}: {r['content'][0]['text'][:200]}")
        out = whole(s, r, f"call {i + 1}")
        if out.get("answer") != "done": red(f"call {i + 1} answered {out.get('answer')}: {json.dumps(out)[:200]}")
        seen.append(sum(1 for c in r.get("content", []) if DOOR in (c.get("text") or "")))
    return seen

def open_sessions():
    """The turns of the seat's room not Complete, read as the lead after every end: (count, their first lines)."""
    left, after = [], None
    while True:
        a = {"room": room, "after": after, "rows": 200, "order": "OldestFirst", "limit": 400}
        p = subprocess.run([program, "call", "talk.read.room", "--place", place, json.dumps(a)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
        try:
            out = json.loads(p.stdout)
        except ValueError:
            out = {}
        if out.get("answer") != "done": red(f"talk.read.room as the lead: {(p.stdout or p.stderr).strip()[:300]}")
        page = out["output"]
        for t in page.get("turn_headers") or page.get("turns") or []:
            if t.get("end") != "Complete":
                text = "\n".join((m.get("text") or "") for m in t.get("messages") or [])
                session = next((l[len("session: "):] for l in text.split("\n") if l.startswith("session: ")), "no session line")
                left.append(session)
        after = page.get("next_after")
        if not after: return left

def ended(s, how="input"):
    """The server's end: its input closes, or a SIGTERM; it must exit by itself within 60 s."""
    if how == "signal":
        s.p.send_signal(signal.SIGTERM)
    else:
        s.p.stdin.close()
    try:
        rc = s.p.wait(timeout=60)
    except subprocess.TimeoutExpired:
        s.p.kill(); red(f"the server did not end within 60 s of its {how}")
    if how == "signal" and rc != 128 + signal.SIGTERM: red(f"the server signalled to end exited {rc}, not {128 + signal.SIGTERM}")
    return rc

seen = {"instructions": 0, "hook": 0, "replies": 0}
said = []
def start_count(out):
    if GIVEN in out:
        said.append("the hook said the door gave it")
        return 0
    if HEAD not in out: red(f"the hook's start holds no start: {out[:300]!r}")
    return 1

session = f"stub-{case}"
s = None
try:
    if case == "hook-first":
        seen["hook"] += start_count(hook_start(session))
        s = Session(entry(), 120); seen["instructions"] += initialize(s); tools_list(s); seen["replies"] += sum(replies(s, 3))
        hook_end(session)
    elif case in ("mcp-first", "old-entry", "ssh-form"):
        far = case == "ssh-form"
        cmd = kit_entry() if case == "old-entry" else entry()
        if far: cmd = cmd[:3] + [f"{k}={v}" for k, v in FAR.items()] + cmd[3:]
        s = Session(cmd, 120); seen["instructions"] += initialize(s); tools_list(s)
        if seen["instructions"]: red(f"the instructions of an entry without the word hold the start")
        seen["hook"] += start_count(hook_start(session, far))
        seen["replies"] += sum(replies(s, 3))
        hook_end(session, far)
    elif case == "reply-first":
        s = Session(entry(), 120); seen["instructions"] += initialize(s)
        r = replies(s, 1)
        if r != [1]: red(f"the first reply, before any hook, held {r[0]} starts, not 1")
        seen["replies"] += 1
        seen["hook"] += start_count(hook_start(session))
        if not said: red("the hook after the door's start did not say the door gave it")
        later = replies(s, 2)
        seen["replies"] += sum(later)
        hook_end(session)
    elif case in ("hook-never", "server-end"):
        s = Session(entry(), 120); seen["instructions"] += initialize(s)
        r = replies(s, 3)
        if r != [1, 0, 0]: red(f"the replies held {r} starts, not [1, 0, 0]")
        seen["replies"] += sum(r)
    else:
        red("no such case")
    how = "signal" if case == "server-end" else "input"
    rc = ended(s, how); s = None
    left = open_sessions()
except Red as e:
    red(str(e))
finally:
    if s is not None:
        s.p.kill()
total = sum(seen.values())
print(f"{case}: starts the seat saw {total} (instructions {seen['instructions']}, hook {seen['hook']}, replies {seen['replies']}{'; ' + ', '.join(said) if said else ''}); sessions left open {len(left)}{' (' + ', '.join(left) + ')' if left else ''}; the server ended by its {'SIGTERM' if case == 'server-end' else 'input'}, exit {rc}")
if total != 1 or left: red(f"{total} starts and {len(left)} sessions left open, not 1 and 0")
PY

move_company_in "$CO" "$F" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
size=13300
python3 -I - "$size" > "$T/charter" <<'PY'
import sys
size, lines, n = int(sys.argv[1]), ["# The charter of the fixture company"], 0
while sum(len(l) + 1 for l in lines) <= size:
    n += 1
    lines.append(f"- clause {n:05d} of the charter: fold one ledger, measure it, publish only what was measured.")
sys.stdout.write("\n".join(lines)[:size].rstrip("\n"))
PY
as_lead "$CO" call notes.create --place "$(rec $CO place)" "$(note_args "charter" "$(cat "$T/charter")" charter)" > "$T/c" 2> "$T/c.err" \
  && [ "$(jget "$T/c" answer)" = done ] || red "the lead's charter: $(first "$T/c.err" "$T/c")"
n=0
for case in mcp-first hook-first reply-first hook-never ssh-form old-entry server-end; do
  python3 -I "$T/one_start.py" "$m2" "$case" "$PA" "$FA/lead-$CO" "$SEAT_A" "$(rec $CO place)" "$(rec $CO room)" "$F/.oneiron/kit.txt" > "$T/once.$case" 2> "$T/once.$case.err"
  rc=$?
  sed -e '/^RED /d' "$T/once.$case"
  [ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/once.$case" | head -1)$(first "$T/once.$case.err" | cut -c1-300)"
  n=$((n + 1))
done
echo "one start: green: $n cases, each seat saw 1 start and left 0 sessions open: MCP first then the hook, the hook first then MCP, the first reply before the hook, the hook never (the start in the first tool reply), the SSH form's two processes, the old entry without the word (no start at initialize), and the server's end by its input and by SIGTERM closing its own start's turn"
