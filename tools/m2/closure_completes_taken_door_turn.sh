#!/usr/bin/env bash
# closure_completes_taken_door_turn.sh: THE CLOSURE OF A KILLED START COMPLETES THE DOOR TURN THAT START TOOK (row
# hole-closure-finds-the-door-turn-it-took; the sequence FL of the upgrade check's proof, its finding FL2). A later start
# that closes a killed start takes its mark first (renamed <mark>.<pid>.closing) and runs that session's hook end; the end
# must read the mark's "took" lines there and end the door's turn the killed start took, not keep a turn of its own beside
# it. Its OWN scratch vault on A (this machine) and B (a second host on this machine), made and removed here: no unit, no
# lane or trial folder, no real company's folder, no lead and no model started, no key printed. A fixture company moves in
# by the one command (tools/m3/move_company_in.sh); its lead is the ONE attached seat. THE FAR MACHINE is a stub ssh on the
# check's PATH (as in tools/m2/start_mark_known_by_session_name.sh): the far command runs under sh as its child with a
# login's bare variables and SSH_CONNECTION as sshd sets it. The kit's lines are run as printed. The check AGES a mark's
# beat past the bound of 600 s (its time of change); it does not sleep it out:
#   (1) a door of the seat has an open turn: the kit's MCP entry (SSH form, no session named) starts and makes one call
#   (2) a nameless hook start in the SSH form (the kit's far hook line 1, no ONEIRON_SESSION) takes that door's turn: its
#       mark says "took <the door's session>" and the door's mark is gone; then it is killed with no end (no hook line 2)
#   (3) past the bound, the seat's next door start closes the killed start: GREEN when the door's turn is then Complete
#       with the closure's "ENDED WITHOUT AN END" in it, no other closure turn was kept beside it, and no mark of the
#       killed start is left (open or closing)
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/closure_completes_taken_door_turn.sh [--keep]
# Lines "(1) pass: ...", "(2) pass: ...", "(3) pass: ...", then the last line: "closure completes the taken door turn: ...:
# green" or "closure completes the taken door turn: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
m2=$(cd "$(dirname "$0")" && pwd); m3=$(cd "$m2/../m3" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=../m3/move_company_in.sh
. "$m3/move_company_in.sh"
red() { echo "closure completes the taken door turn: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

# THE FAR MACHINE: a stub ssh, one process a connection, the far command its child under sh with bare variables
mkdir -p "$T/sshbin" "$T/home" "$T/ws"; : > "$T/ssh.log"
cat > "$T/sshbin/ssh" <<PY
#!/usr/bin/env python3
# ssh on the PATH of tools/m2/closure_completes_taken_door_turn.sh: notes each far command (one JSON line), then plays the
# far machine: the command runs here under sh, a child of this process, with a login's bare variables
import json, os, random, subprocess, sys
a, i = sys.argv[1:], 0
while i < len(a) and a[i].startswith("-"):
    i += 2 if a[i] in ("-o", "-p", "-i", "-l", "-F", "-J", "-E", "-b", "-c", "-D", "-L", "-R", "-S", "-W", "-w", "-m", "-Q", "-O", "-e", "-B", "-I") else 1
cmd = " ".join(a[i + 1:])
with open("$T/ssh.log", "a") as f:
    f.write(json.dumps({"cmd": cmd}) + "\n")
port = str(random.randint(40000, 60000))
sys.exit(subprocess.call(["/bin/sh", "-c", cmd], env={"PATH": "/usr/bin:/bin", "HOME": "$T/home", "USER": os.environ.get("USER", ""),
                                                      "SSH_CONNECTION": f"127.0.0.1 {port} 127.0.0.1 22", "SSH_CLIENT": f"127.0.0.1 {port} 22"}))
PY
chmod 755 "$T/sshbin/ssh"

cat > "$T/closure.py" <<'PY'
import json, os, subprocess, sys, time
program, kit, key, place, room, T = sys.argv[1:7]
DOOR, LINE, MARK = "THE START AT THE DOOR", "an earlier session of this seat ended without an end: ", "ENDED WITHOUT AN END: "
OPENED, TOOK, OWN, BOUND = "turn started with the vault's recall", "took ", "kept as a turn of its own", 600
PATH = f"{T}/sshbin:/usr/bin:/bin"
case = "setup"

class Red(Exception):
    pass

def red(why):
    raise Red(why)

lines = open(kit, encoding="utf-8").read().split("\n")
def after(mark, n=1):
    i = next((i for i, l in enumerate(lines) if l.startswith(mark)), None)
    if i is None: red(f"the kit holds no line {mark!r}")
    return lines[i + 1:i + 1 + n]
START, END = after("the two hook lines from another machine", 2)
ENTRY = json.loads(after("MCP config for a harness on another machine")[0])["mcpServers"]["oneiron"]

def env_of(session, **more):
    e = {"PATH": PATH, "HOME": f"{T}/home", **more}
    if session is not None: e["ONEIRON_SESSION"] = session
    return e

def hook(line, session, task, result=""):
    p = subprocess.run(["bash", "-c", line], env=env_of(session, TASK=task, RESULT=result), cwd=f"{T}/ws", stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
    if p.returncode != 0: red(f"the kit's hook line exited {p.returncode}: {(p.stderr or p.stdout).strip()[:300]}")
    return p.stdout, p.stderr

ENV = {"PATH": "/usr/bin:/bin", "ONEIRON_AS": key, "ONEIRON_PLACE": place}
def call(verb, args):
    p = subprocess.run([program, "call", verb, "--place", place, json.dumps(args)], env=dict(ENV, ONEIRON_DOOR=os.environ["SEAT_A"]), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
    try:
        got = json.loads(p.stdout)
    except ValueError:
        got = {}
    if got.get("answer") != "done": red(f"{verb} as the lead: {(p.stdout or p.stderr).strip()[:300]}")
    return got["output"]

def turns():
    """The seat's room as its lead reads it: [(turn, end, its whole text)] oldest first."""
    out, after_ = [], None
    while True:
        page = call("talk.read.room", {"room": room, "after": after_, "rows": 200, "order": "OldestFirst", "limit": 4000})
        for t in page.get("turn_headers") or page.get("turns") or []:
            out.append((t.get("turn"), t.get("end"), "".join((m.get("text") or "") for m in t.get("messages") or [])))
        after_ = page.get("next_after")
        if not after_: return out

OPEN_DIR = os.path.join(key, "sessions-open")
def marks():
    """The marks of open starts in the seat's key folder: {session: (path, text)}."""
    out = {}
    for f in sorted(os.listdir(OPEN_DIR)) if os.path.isdir(OPEN_DIR) else []:
        if "." in f: continue
        text = open(os.path.join(OPEN_DIR, f), encoding="utf-8").read()
        out[text.split("\n", 1)[0].strip()] = (os.path.join(OPEN_DIR, f), text)
    return out

def closing():
    return [f for f in sorted(os.listdir(OPEN_DIR)) if f.endswith(".closing")] if os.path.isdir(OPEN_DIR) else []

def age(*sessions):
    at = int(time.time()) - 2 * BOUND
    for s in sessions:
        os.utime(marks()[s][0], (at, at))

class Session:
    """A harness's MCP server as the kit's ssh form starts it: the entry's command and args, its variables alone."""
    def __init__(self, session):
        self.p = subprocess.Popen([ENTRY["command"]] + list(ENTRY.get("args") or []), env=env_of(session, **(ENTRY.get("env") or {})), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1, cwd=f"{T}/ws")
        self.n = 0

    def send(self, method, params=None, notify=False):
        msg = {"jsonrpc": "2.0", "method": method}
        if params is not None: msg["params"] = params
        if not notify:
            self.n += 1
            msg["id"] = self.n
        self.p.stdin.write(json.dumps(msg) + "\n"); self.p.stdin.flush()
        if notify: return None
        line = self.p.stdout.readline()
        if not line: red(f"the server ended without answering {method} (exit {self.p.poll()})")
        return json.loads(line)

    def opened(self):
        r = self.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
        if "result" not in r: red(f"initialize: {json.dumps(r)[:200]}")
        self.send("notifications/initialized", notify=True)
        return r["result"].get("instructions") or ""

    def call(self):
        a = self.send("tools/call", {"name": "notes_list", "arguments": {"args": {"kind": "plan", "tag": None, "about": None, "count": 1}}})
        if "error" in a: red(f"tools/call notes_list: {json.dumps(a['error'])[:300]}")
        if a["result"].get("isError"): red(f"notes_list came back as an error: {a['result']['content'][0]['text'][:300]}")
        return [c.get("text") or "" for c in a["result"].get("content") or []]

    def close(self):
        try:
            self.p.stdin.close(); self.p.wait(timeout=60)
        except Exception:
            self.p.kill()

servers = []
try:
    # (1) a door of the seat has an open turn
    case = "(1)"
    if marks(): red(f"the case starts with marks {list(marks())} open")
    t0 = len(turns())
    door_srv = Session(None); servers.append(door_srv)
    door_srv.opened()
    door_srv.call()
    doors = [m for m in marks() if m.startswith("door-start-")]
    if len(doors) != 1: red(f"the bare door start left {len(doors)} door-start marks, not 1: {list(marks())}")
    door = doors[0]
    door_turns = [t for t, _, x in turns()[t0:] if x.startswith(OPENED)]
    if len(door_turns) != 1: red(f"the bare door start opened {len(door_turns)} turns in the room, not 1")
    door_turn = door_turns[0]
    print(f"(1) pass: the kit's MCP entry in the SSH form, no session named, opened the door's turn {door_turn} (mark {door})", flush=True)

    # (2) a nameless hook start in the SSH form takes the door's turn, then is killed with no end
    case = "(2)"
    task = "the nameless start of the check: fold the heron ledger"
    before = marks()
    hook(START, None, task)
    new = {s: v for s, v in marks().items() if s not in before}
    if len(new) != 1: red(f"the nameless hook start left {len(new)} new marks, not 1")
    killed, (_, text) = next(iter(new.items()))
    if not killed.startswith("hook-start-"): red(f"the nameless hook start marked {killed!r}, not a hook-start mark")
    if f"{TOOK}{door}" not in text.split("\n"): red(f"the nameless hook start in the SSH form took no door's open turn (its mark: {' | '.join(text.strip().split(chr(10)))[:300]})")
    if door in marks(): red("the door's mark stands after a hook start took its turn")
    door_srv.close()
    time.sleep(1)
    ends = {t: e for t, e, _ in turns()}
    if ends.get(door_turn) == "Complete": red("the door's turn the hook start took was ended before any closure")
    print(f"(2) pass: the nameless hook start {killed} in the SSH form took the door's turn (its mark: took {door}); killed with no end, "
          f"the door's turn stands {ends.get(door_turn)}", flush=True)

    # (3) past the bound, the seat's next door start closes the killed start
    case = "(3)"
    age(*marks())
    t1 = len(turns())
    nxt = Session(None); servers.append(nxt)
    nxt.opened()
    first = nxt.call()
    named = [x[x.find(LINE):][:300] for x in first if LINE in x]
    after_ = turns()
    final = {t: (e, x) for t, e, x in after_}
    end_, text_ = final.get(door_turn, (None, ""))
    beside = [(e, x[:200]) for t, e, x in after_[t1:] if MARK in x and t != door_turn]
    if killed in marks(): red(f"the seat's next start past the bound left the killed start's mark open; its first call names {named or 'no ended session'}")
    if beside: red(f"the closure kept a turn of its own beside the door's turn ({len(beside)}: {beside[0][1]!r}); the door's turn {door_turn} stands {end_}")
    if [x for x in first if OWN in x]: red(f"the closure says it was {OWN!r}: {named}")
    if end_ != "Complete" or MARK not in text_: red(f"the door's turn {door_turn} the killed start took is {end_} after the closure, {'with' if MARK in text_ else 'without'} its {MARK.strip()}")
    if closing(): red(f"the closure left the taken mark {closing()}")
    nxt.close()
    print(f"(3) pass: past the bound the seat's next door start closed the killed start {killed} (its first call names {named[0][:160] if named else 'no ended session'!r}); "
          f"the door's turn {door_turn} it took is Complete with the closure's {MARK.strip()} in it, no turn kept beside it, no mark left", flush=True)
except Red as e:
    print(f"RED {case}: {e}", flush=True); sys.exit(1)
finally:
    for s in servers:
        if s.p.poll() is None: s.p.kill()
PY

CO=co-closure
move_company_in "$CO" "$T/folder-$CO" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
KIT=$T/folder-$CO/.oneiron/kit.txt
[ -s "$KIT" ] || red "the move wrote no kit"
SEAT_A=$T/a.seat python3 -I "$T/closure.py" "$PA" "$KIT" "$FA/lead-$CO" "$(rec $CO place)" "$(rec $CO room)" "$T" > "$T/closure.out" 2> "$T/closure.err"
rc=$?
sed -e '/^RED /d' "$T/closure.out"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/closure.out" | head -1)$(tail -n 5 "$T/closure.err" | cut -c1-300)"
echo "closure completes the taken door turn: a killed nameless start that took a door's open turn is closed past the bound by ending that door's turn Complete, no turn kept beside it: green"
