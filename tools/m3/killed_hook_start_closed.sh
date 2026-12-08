#!/usr/bin/env bash
# killed_hook_start_closed.sh: A HOOK START LEFT OPEN BY A KILLED HARNESS IS CLOSED AT THE SEAT'S NEXT START (row
# m3-killed-hook-start-is-closed-at-next). After m3-hook-start-no-session-is-one-start a hook start that names no
# session leaves its mark hook-start-... and its turn open until its end runs; a harness killed with no end (SIGKILL, a
# cut session, a lost machine) left them open for good, and in the SSH form that mark kept the door's start away from
# the seat's next session. Now the next start of the SAME seat, by the door or by the hook, finds the hook-start marks
# of the seat whose harness is gone, by a fact it checks (the mark names its harness's process and machine; in the SSH
# form, where the hook's own processes end as it prints, the kit's MCP server that took the start as its harness's,
# whose process is looked at and which beats the mark), closes each turn with the mark that says it ended without an
# end and when that was found, gives the new session its ONE start and says so in ONE line. A live harness's mark is
# never closed and still keeps the door's start away. Its OWN scratch vault on A (this machine) and B (a second host on
# this machine; no ssh), made and removed here: no unit, no lane or trial folder, no real company's folder, no real
# harness, no lead and no model started, no key printed. A fixture company moves in by the one command
# (tools/m3/move_company_in.sh); its lead is the seat. A STUB of a harness (its own process: it runs the kit's hook
# start with no session, `hook start --query "$TASK"`, through bash, and starts the seat's MCP server below itself, as a
# harness does, and makes its first tool call) runs each case:
#   killed-door      (a) the harness is killed with SIGKILL; then a first call at the door of a new session: one start
#   killed-door-ssh  (b) the same in the SSH form (hook and server each at the far end of an ssh: SSH_CONNECTION; the
#                    hook detached, sharing no process with anything)
#   live             (c) the harness lives: its server's first reply holds no second start, and another session's
#                    start at the door closes nothing
#   live-ssh         (c) the same in the SSH form (its server's first reply holds no second start)
#   killed-hook      (d) the harness is killed; the next start is a new harness's hook start, not the door's
#   killed-hook-ssh  (d) the same in the SSH form
# Each case prints the starts the new session got, the state of the old mark and turn, and the one line of the start.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/killed_hook_start_closed.sh [--keep]
# One line a case, then the last line: "killed hook start: green: ..." or "killed hook start: red, <first unexpected
# answer>"; exit 0, 1, 2 (usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "killed hook start: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

# the stub of a harness: its own process, so that it can be killed as a harness is
cat > "$T/harness.py" <<'PY'
import json, os, subprocess, sys
sys.path.insert(0, sys.argv[1])
from mcp_client import Session
program, door, key, place, room, task, far, hooked = sys.argv[2:10]
far, hooked = far == "far", hooked == "hook"
DOOR = "THE START AT THE DOOR"
FAR = {"SSH_CONNECTION": "192.0.2.1 50000 192.0.2.2 22"}   # what sshd sets at the far end (a documentation address)
env = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room}
if far: env.update(FAR)

def run(line, argv, said=""):
    """A hook line: through bash as a child of this harness, or (far) at the far end of an ssh of its own, detached."""
    if not far:
        p = subprocess.run(["bash", "-c", line], input=said, env=dict(env, P=program, TASK=task, RESULT="the stub's turn ended in order"),
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
        return p.stdout, p.stderr
    r, w = os.pipe(); r2, w2 = os.pipe(); ri, wi = os.pipe()
    pid = os.fork()
    if pid == 0:
        try:
            os.setsid()
            if os.fork():
                os._exit(0)
            os.dup2(ri, 0); os.dup2(w, 1); os.dup2(w2, 2)
            for fd in (r, w, r2, w2, ri, wi): os.close(fd)
            os.execve(program, [program] + argv, env)
        finally:
            os._exit(127)
    os.close(w); os.close(w2); os.close(ri)
    os.waitpid(pid, 0)
    os.write(wi, said.encode()); os.close(wi)
    with os.fdopen(r, encoding="utf-8") as o, os.fdopen(r2, encoding="utf-8") as er:
        return o.read(), er.read()

out, err = run('"$P" hook start --query "$TASK"', ["hook", "start", "--query", task]) if hooked else ("", "")
s = Session(["env", "-i"] + [f"{k}={v}" for k, v in env.items()] + ["ONEIRON_REPLY_BUDGET=8000", program, "--as", key, "mcp"], 120)
r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
s.send("notifications/initialized", notify=True)
r = s.call("notes_list", {"kind": "plan", "tag": None, "about": None, "count": 1}, None)
texts = [c.get("text") or "" for c in r.get("content", []) if DOOR in (c.get("text") or "")]
print(json.dumps({"hook": out, "hook_err": err, "server": s.p.pid, "door_starts": len(texts), "text": "\n".join(texts), "error": bool(r.get("isError"))}), flush=True)
sys.stdin.readline()
out, err = ("kept turn (no hook)", "") if not hooked else run('printf "asked: %s\\ndone and said: %s\\n" "$TASK" "$RESULT" | "$P" hook end', ["hook", "end"],
               f"asked: {task}\ndone and said: the stub's turn ended in order\n")
s.p.stdin.close(); s.p.wait(timeout=60)
print(json.dumps({"end": out, "end_err": err}), flush=True)
PY

cat > "$T/killed_hook.py" <<'PY'
import json, os, signal, subprocess, sys, time
sys.path.insert(0, sys.argv[1])
from mcp_client import Red, Session
m2, program, door, harness_py = sys.argv[1:5]
X = dict(zip(("key", "place", "room"), sys.argv[5:8]))
cases = sys.argv[8:]
DOOR, LINE, MARK, FOUND = "THE START AT THE DOOR", "an earlier session of this seat ended without an end: ", "ENDED WITHOUT AN END: ", "Found at "
OPENED = "turn started with the vault's recall"
FAR = {"SSH_CONNECTION": "192.0.2.1 50000 192.0.2.2 22"}
case = "setup"

def red(why):
    print(f"RED {case}: {why}", flush=True); sys.exit(1)

def env_of(far=False):
    e = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": X["key"], "ONEIRON_PLACE": X["place"], "ONEIRON_ROOM": X["room"]}
    return dict(e, **FAR) if far else e

def hook_marks():
    """The hook starts with no session marked open in the seat's key folder: their sessions."""
    d = os.path.join(X["key"], "sessions-open")
    out = set()
    for f in os.listdir(d) if os.path.isdir(d) else []:
        if "." in f: continue
        try:
            first = open(os.path.join(d, f), encoding="utf-8").readline().strip()
        except OSError:
            continue
        if first.startswith("hook-start-"): out.add(first)
    return out

def all_marks():
    d = os.path.join(X["key"], "sessions-open")
    return sorted(f for f in os.listdir(d) if "." not in f) if os.path.isdir(d) else []

def turns():
    """The seat's room as its lead reads it: [(turn, end, its text)] oldest first."""
    out, after = [], None
    while True:
        a = {"room": X["room"], "after": after, "rows": 200, "order": "OldestFirst", "limit": 4000}
        p = subprocess.run([program, "call", "talk.read.room", "--place", X["place"], json.dumps(a)], env=env_of(), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
        try:
            got = json.loads(p.stdout)
        except ValueError:
            got = {}
        if got.get("answer") != "done": red(f"talk.read.room as the lead: {(p.stdout or p.stderr).strip()[:300]}")
        page = got["output"]
        for t in page.get("turn_headers") or page.get("turns") or []:
            out.append((t.get("turn"), t.get("end"), "\n".join((m.get("text") or "") for m in t.get("messages") or [])))
        after = page.get("next_after")
        if not after: return out

def left_open():
    return [t for t, end, _ in turns() if end != "Complete"]

def of_task(task):
    found = [(t, end, text) for t, end, text in turns() if text.startswith(OPENED) and f"asked: {task}" in text]
    if len(found) != 1: red(f"the turn of the task {task!r} is found {len(found)} times in the room, not once")
    return found[0]

def harness(task, far, hooked=True):
    h = subprocess.Popen([sys.executable, "-I", harness_py, m2, program, door, X["key"], X["place"], X["room"], task, "far" if far else "near", "hook" if hooked else "nohook"],
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
    line = h.stdout.readline()
    try:
        ready = json.loads(line)
    except ValueError:
        h.kill(); red(f"the stub harness did not start: {line[:300]!r}")
    if "oneiron hook:" in ready["hook_err"]: red(f"the harness's hook start: {ready['hook_err'][:300]}")
    if ready["error"]: red("the harness's first tool call at the door was an error")
    return h, ready

def end_harness(h):
    h.stdin.write("end\n"); h.stdin.flush()
    ended = json.loads(h.stdout.readline())
    if "kept turn" not in ended["end"]: red(f"the harness's hook end kept no turn: {(ended['end_err'] or ended['end'])[:300]!r}")
    h.wait(timeout=60)

def gone(pid, secs=60):
    t = time.time() + secs
    while time.time() < t:
        try:
            st = open(f"/proc/{pid}/stat").read()
        except OSError:
            return True
        if st[st.rfind(")") + 2:].startswith("Z"): return True
        time.sleep(0.2)
    return False

def kill9(h, ready):
    h.send_signal(signal.SIGKILL); h.wait(timeout=30)
    # the harness's server sees its input end, as at the far end of a cut ssh
    if not gone(ready["server"]): red(f"the killed harness's server {ready['server']} did not end within 60 s")

def serve(far):
    """A new session's MCP server, with no hook before it: its first tool reply. (the server, its door starts, the text)"""
    s = Session(["env", "-i"] + [f"{k}={v}" for k, v in env_of(far).items()] + ["ONEIRON_REPLY_BUDGET=8000", program, "--as", X["key"], "mcp"], 120)
    r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
    if "result" not in r: red(f"initialize: {json.dumps(r)[:200]}")
    s.send("notifications/initialized", notify=True)
    r = s.call("notes_list", {"kind": "plan", "tag": None, "about": None, "count": 1}, None)
    if r.get("isError"): red(f"the first tool call: {r['content'][0]['text'][:200]}")
    texts = [c.get("text") or "" for c in r.get("content", []) if DOOR in (c.get("text") or "")]
    return s, len(texts), "\n".join(texts)

def end_in_order(s):
    s.p.stdin.close()
    try:
        s.p.wait(timeout=60)
    except subprocess.TimeoutExpired:
        s.p.kill(); red("the server did not end within 60 s of its input's end")

def one_line(text, killed):
    lines = [l for l in text.split("\n") if LINE in l]
    if killed is None:
        if lines: red(f"a start closed a turn it must not: {lines[0][:300]!r}")
        return None
    if len(lines) != 1: red(f"the next start said {len(lines)} lines that an earlier session ended without an end, not 1: {text[:400]!r}")
    if killed not in lines[0]: red(f"the start's line does not name {killed}: {lines[0][:300]!r}")
    return lines[0]

def closed(task, mark):
    t, end, text = of_task(task)
    if end != "Complete": red(f"the turn of the killed harness ({task!r}) is {end}, not closed")
    if MARK not in text or FOUND not in text: red(f"the closed turn holds no mark that it ended without an end and when that was found: {text[-400:]!r}")
    if mark in hook_marks(): red(f"the mark {mark} of the killed harness still stands")
    return t

def new_starts(before):
    return [(t, text) for t, end, text in turns()[before:] if text.startswith(OPENED)]

harnesses, servers = [], []
try:
    for case in cases:
        if left_open() or all_marks(): red(f"the case starts with turns {left_open()} or marks {all_marks()} open")
        far = case.endswith("-ssh")
        task = f"the stub's turn of {case}: fold the heron ledger"
        h, ready = harness(task, far); harnesses.append(h)
        marks = hook_marks()
        if len(marks) != 1: red(f"the harness's hook start marked {len(marks)} hook starts open, not 1")
        mark = marks.pop()
        if ready["door_starts"]: red(f"the harness's server gave a second start at the door after its hook's ({ready['door_starts']})")
        old, old_end, _ = of_task(task)
        if old_end == "Complete": red("the harness's hook start opened no turn")
        if case.startswith("killed-"):
            kill9(h, ready)
            if mark not in hook_marks() or of_task(task)[1] == "Complete": red("the killed harness's mark or turn was closed before the next start")
            before = len(turns())
            if case.startswith("killed-door"):
                s, door_starts, text = serve(far); servers.append(s)
                line = one_line(text, mark)
                got = f"starts the new session got {len(new_starts(before))} (at the door {door_starts})"
                if door_starts != 1: red(f"the new session's first reply held {door_starts} starts, not 1")
            else:
                ntask = f"the stub's next turn of {case}: fold the margin notes"
                h2, r2 = harness(ntask, far); harnesses.append(h2)
                line = one_line(r2["hook"], mark)
                if not r2["hook"].startswith(LINE): red(f"the next hook start does not say it first: {r2['hook'][:200]!r}")
                got = f"starts the new session got {len(new_starts(before))} (by its hook 1, at the door {r2['door_starts']})"
                if r2["door_starts"]: red(f"the new session's server gave a second start at the door ({r2['door_starts']})")
            if len(new_starts(before)) != 1: red(f"the new session got {len(new_starts(before))} starts in the room, not 1")
            t = closed(task, mark)
            state = f"the old mark closed, the old turn {t[:12]} Complete with the mark"
            if case.startswith("killed-door"):
                end_in_order(s)
            else:
                end_harness(h2)
        else:
            got = f"starts the harness's session got 1 (by its hook; at the door {ready['door_starts']})"
            line = None
            if not far:
                # another harness's session, with no hook: its start at the door
                o, ro = harness(f"another session of {case}", False, False); harnesses.append(o)
                one_line(ro["text"], None)
                got += f"; another live harness's session got its own start at the door ({ro['door_starts']}) and it said no line"
                if mark not in hook_marks() or of_task(task)[1] == "Complete": red("another session's start closed the live harness's mark or turn")
                end_harness(o)
            if mark not in hook_marks() or of_task(task)[1] == "Complete": red("the live harness's mark or turn was closed")
            state = "the live mark and turn left open, nothing closed"
            end_harness(h)
            if of_task(task)[1] != "Complete" or mark in hook_marks(): red("the live harness's own end did not close its turn and mark")
            state += ", until the harness's own end closed them"
        print(f"{case}: {got}; {state}; " + (f"the start's line: {line}" if line else "the start said no line of an ended session"), flush=True)
        rest = left_open()
        if rest or all_marks(): red(f"the case ends with turns {rest} or marks {all_marks()} open")
except Red as e:
    red(str(e))
finally:
    for h in harnesses:
        if h.poll() is None: h.kill()
    for s in servers:
        if s.p.poll() is None: s.p.kill()
PY

CO=co-hookkill
move_company_in "$CO" "$T/folder-$CO" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
python3 -I "$T/killed_hook.py" "$m2" "$PA" "$SEAT_A" "$T/harness.py" "$FA/lead-$CO" "$(rec $CO place)" "$(rec $CO room)" \
  killed-door killed-door-ssh live live-ssh killed-hook killed-hook-ssh > "$T/kh.out" 2> "$T/kh.err"
rc=$?
sed -e '/^RED /d' "$T/kh.out"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/kh.out" | head -1)$(tail -n 5 "$T/kh.err" | cut -c1-300)"
echo "killed hook start: green: a hook start whose harness was killed is closed at the seat's next start (by the door and by the hook, local and SSH form) with its mark and one line, and the new session gets one start; a live harness's start is not closed and keeps the door's second start away"
