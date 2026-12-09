#!/usr/bin/env bash
# start_mark_known_by_session_name.sh: A SEAT'S START MARK IS KNOWN BY ITS SESSION'S NAME IN THE SSH FORM (row
# hole-start-mark-known-by-session-name; ja-ocr's holes of 9 Dec 08:15 and 09:19, q177). The kit's ssh form now carries
# the session's name the loop exports (ONEIRON_SESSION) across ssh on its MCP entry and on its two hook lines, so the
# hook start marks its turn under that name and the server, told the same name, takes that mark at any age; a server so
# named takes no other session's mark in the ssh form (a dead session's, a nameless stray start's). With no name
# exported, the far commands are the old ones, byte for byte, and every reply is as before. Its OWN scratch vault on A
# (this machine) and B (a second host on this machine), made and removed here: no unit, no lane or trial folder, no real
# company's folder, no lead and no model started, no key printed. A fixture company moves in by the one command
# (tools/m3/move_company_in.sh); its lead is the ONE attached seat. THE FAR MACHINE is a stub ssh on the check's PATH: a
# process of its own a connection (as sshd's), which runs the far command under sh as its child with a login's bare
# variables and SSH_CONNECTION as sshd sets it; nothing of the caller's environment crosses but the command's words.
# The kit's lines are run as printed (bash -c, the entry's command and args with its variables alone). The check AGES a
# mark's beat past the bound of 600 s (its time of change), as own_live_start_mark_kept.sh does; it does not sleep it out:
#   (1) named: ONEIRON_SESSION exported, hook line 1 marks the turn under that name; the mark is aged past the bound;
#       only then the harness starts the server (its first call): initialize and the first call carry no START AT THE
#       DOOR, the server took that mark, the room holds ONE start since the hook and no 'ended without an end', the
#       second call no start; hook line 2 keeps the turn Complete and takes the mark away; every far command carried the name
#   (2) a dead session's mark (named, no end) and a nameless stray start's mark, then a new session under another name:
#       its server takes its own mark and neither other; all three aged past the bound, the first call gives no start;
#       a later start of a third session closes the dead mark and the stray one as before (ONE closure turn each) and
#       not the new session's own, which its live server keeps
#   (3) no name: the far commands carry none and are the old kit's, byte for byte (the old line run beside the new);
#       the nameless hook start's mark is taken at initialize, the first call after the bound gives no start, the room
#       holds one start, the end keeps the turn
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/start_mark_known_by_session_name.sh [--keep]
# Lines "(1) pass: ...", "(2) pass: ...", "(3) pass: ...", then the last line: "start mark known by session name: green:
# ..." or "start mark known by session name: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
m2=$(cd "$(dirname "$0")" && pwd); m3=$(cd "$m2/../m3" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=../m3/move_company_in.sh
. "$m3/move_company_in.sh"
red() { echo "start mark known by session name: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

# THE FAR MACHINE: a stub ssh, one process a connection, the far command its child under sh with bare variables
mkdir -p "$T/sshbin" "$T/home" "$T/ws"; : > "$T/ssh.log"
cat > "$T/sshbin/ssh" <<PY
#!/usr/bin/env python3
# ssh on the PATH of tools/m2/start_mark_known_by_session_name.sh: notes each far command (one JSON line), then plays the
# far machine: the command runs here under sh, a child of this process, with a login's bare variables
import json, os, random, subprocess, sys
a, i = sys.argv[1:], 0
while i < len(a) and a[i].startswith("-"):
    i += 2 if a[i] in ("-o", "-p", "-i", "-l", "-F", "-J", "-E", "-b", "-c", "-D", "-L", "-R", "-S", "-W", "-w", "-m", "-Q", "-O", "-e", "-B", "-I") else 1
cmd = " ".join(a[i + 1:])
with open("$T/ssh.log", "a") as f:
    f.write(json.dumps({"cmd": cmd}) + "\n")
if os.environ.get("STUB_SSH_DRY"):
    sys.exit(0)   # the old kit's line, run beside the new one: its far command noted, not run
port = str(random.randint(40000, 60000))
sys.exit(subprocess.call(["/bin/sh", "-c", cmd], env={"PATH": "/usr/bin:/bin", "HOME": "$T/home", "USER": os.environ.get("USER", ""),
                                                      "SSH_CONNECTION": f"127.0.0.1 {port} 127.0.0.1 22", "SSH_CLIENT": f"127.0.0.1 {port} 22"}))
PY
chmod 755 "$T/sshbin/ssh"

cat > "$T/named.py" <<'PY'
import json, os, re, subprocess, sys, time, uuid
program, kit, key, place, room, T = sys.argv[1:7]
DOOR, LINE, MARK = "THE START AT THE DOOR", "an earlier session of this seat ended without an end: ", "ENDED WITHOUT AN END: "
OPENED, KEPT_BY, BOUND = "turn started with the vault's recall", "kept by ", 600
NAMED = '"${ONEIRON_SESSION:+ONEIRON_SESSION=$(printf %q "$ONEIRON_SESSION") }"'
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
if NAMED not in START or NAMED not in END: red("the kit's far hook lines carry no ONEIRON_SESSION across ssh")

def far_log():
    return [json.loads(l)["cmd"] for l in open(f"{T}/ssh.log", encoding="utf-8") if l.strip()]

def env_of(session, **more):
    e = {"PATH": PATH, "HOME": f"{T}/home", **more}
    if session is not None: e["ONEIRON_SESSION"] = session
    return e

def hook(line, session, task, result="", **more):
    p = subprocess.run(["bash", "-c", line], env=env_of(session, TASK=task, RESULT=result, **more), cwd=f"{T}/ws", stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
    if p.returncode != 0: red(f"the kit's hook line exited {p.returncode}: {(p.stderr or p.stdout).strip()[:300]}")
    return p.stdout, p.stderr

def start(task, session, line=None):
    hook(line or START, session, task)
    return open(f"{T}/ws/recall.txt", encoding="utf-8").read()

def end(task, session):
    out, err = hook(END, session, task, f"the turn of {task!r} ended in order")
    if "kept turn" not in out: red(f"the end of {task!r} kept no turn: {(err or out)[:300]!r}")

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

def marks():
    """The marks of open starts in the seat's key folder: {session: (path, text)}."""
    d = os.path.join(key, "sessions-open")
    out = {}
    for f in sorted(os.listdir(d)) if os.path.isdir(d) else []:
        if "." in f: continue
        text = open(os.path.join(d, f), encoding="utf-8").read()
        out[text.split("\n", 1)[0].strip()] = (os.path.join(d, f), text)
    return out

def new_mark(before):
    m = {s: v for s, v in marks().items() if s not in before}
    if len(m) != 1: red(f"the start left {len(m)} new marks, not 1")
    return next(iter(m.items()))

def kept(session):
    return [l for l in marks().get(session, ("", ""))[1].split("\n") if l.startswith(KEPT_BY)]

def age(*sessions):
    at = int(time.time()) - 2 * BOUND
    for s in sessions:
        os.utime(marks()[s][0], (at, at))

def beat_age(session):
    return int(time.time() - os.stat(marks()[session][0]).st_mtime)

class Session:
    """A harness's MCP server as the kit's ssh form starts it: the entry's command and args, its variables alone."""
    def __init__(self, session):
        self.p = subprocess.Popen([ENTRY["command"]] + list(ENTRY.get("args") or []), env=env_of(session, **(ENTRY.get("env") or {})), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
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
        return [c.get("text") or "" for c in a["result"].get("content") or [] if DOOR in (c.get("text") or "")]

    def close(self):
        try:
            self.p.stdin.close(); self.p.wait(timeout=60)
        except Exception:
            self.p.kill()

def since(t0):
    ts = turns()[t0:]
    return ts, [x for _, _, x in ts if x.startswith(OPENED)], [x for _, _, x in ts if MARK in x]

servers = []
tag = uuid.uuid4().hex[:8]
try:
    # (1) named: the server starts only at its first call, after the bound
    case = "(1)"
    if marks(): red(f"the case starts with marks {list(marks())} open")
    s1n, task1 = f"turn-{tag}-one", "the named turn of (1): fold the heron ledger, then call the door after the bound"
    log0, t0, before = len(far_log()), len(turns()), marks()
    page = start(task1, s1n)
    mark, _ = new_mark(before)
    if mark != s1n: red(f"the named hook start marked {mark!r}, not its session's name {s1n!r}")
    age(s1n)
    silent = beat_age(s1n)
    s1 = Session(s1n); servers.append(s1)
    if DOOR in s1.opened(): red("the instructions of an entry without the word hold the door's start")
    first = s1.call()
    if first: red(f"the first call after the bound carries the door's start: {first[0][:300]!r}")
    if not kept(s1n): red("the server did not take its session's mark (no 'kept by' line under it)")
    ts, opened, closed = since(t0)
    if len(opened) != 1 or f"asked: {task1}" not in opened[0]: red(f"the room holds {len(opened)} starts since the session's hook, not its ONE")
    if closed: red(f"the room holds an 'ended without an end' since the session's hook: {closed[0][:300]!r}")
    if s1.call(): red("the second call carries the door's start")
    s1.close()
    end(task1, s1n)
    ts, opened, closed = since(t0)
    if closed: red("the room holds an 'ended without an end' after the session's end")
    own = [e for _, e, x in ts if f"asked: {task1}" in x]
    if own != ["Complete"]: red(f"the session's turn is found {len(own)} times, or not Complete after its end: {own}")
    if s1n in marks(): red("the session's hook end left its mark")
    far = far_log()[log0:]
    unnamed = [c for c in far if f"ONEIRON_SESSION={s1n} " not in c]
    if len(far) != 3 or unnamed: red(f"of {len(far)} far commands (hook start, the server, hook end), {len(unnamed)} carry not the session's name: {unnamed[:1]}")
    print(f"(1) pass: the session {s1n} named its mark by ONEIRON_SESSION across ssh (3 far commands, each with the name); its beat {silent} s old "
          f"(over the bound of {BOUND} s) when the server started at its first call: the server took its mark, no {DOOR} in the first call nor the "
          f"second, ONE start in the room and no 'ended without an end'; hook line 2 kept the turn Complete and took the mark away", flush=True)

    # (2) a dead session's mark, a nameless stray start's, then a new session under another name
    case = "(2)"
    dead, task_d = f"turn-{tag}-dead", "the dead session's turn of (2): fold the tide tables"
    task_s = "the stray start of (2): an upgrade's check, no name"
    new, task_n = f"turn-{tag}-new", "the new session's turn of (2): fold the salt ledger"
    t2, before = len(turns()), marks()
    start(task_d, dead)
    new_mark(before)
    before = marks()
    start(task_s, None)
    stray, _ = new_mark(before)
    if not stray.startswith("hook-start-"): red(f"the nameless start marked {stray!r}, not a hook-start mark")
    before = marks()
    page = start(task_n, new)
    mark, _ = new_mark(before)
    if mark != new: red(f"the new session's start marked {mark!r}, not {new!r}")
    if [l for l in page.split("\n") if LINE in l] or dead not in marks() or stray not in marks(): red("the new session's start, inside the bound, closed the dead or the stray mark")
    sn = Session(new); servers.append(sn)
    sn.opened()
    if not kept(new): red("the new session's server did not take its own mark at initialize")
    if kept(dead) or kept(stray): red(f"the new session's server took {'the dead session' if kept(dead) else 'the stray start'}'s mark as its own")
    age(dead, stray, new)
    if sn.call(): red("the new session's first call after the bound carries the door's start")
    if kept(dead) or kept(stray): red("the new session's first call took another session's mark")
    later, task_l = f"turn-{tag}-later", "a later session's turn of (2): fold the reed accounts"
    page = start(task_l, later)
    said = [l for l in page.split("\n") if LINE in l]
    if new not in marks(): red("a later start closed the new session's own mark, which its live server keeps")
    if dead in marks() or stray in marks(): red(f"a later start left the {'dead' if dead in marks() else 'stray'} mark open past the bound")
    if [l for l in said if new in l] or not [l for l in said if dead in l] or not [l for l in said if stray in l]:
        red(f"the later start's lines on ended sessions name not the dead and the stray marks alone: {said}")
    ts, opened, closed = since(t2)
    for who, task in (("dead", task_d), ("stray", task_s)):
        c = [x for x in closed if f"asked: {task}" in x]
        if len(c) != 1: red(f"the room holds {len(c)} closure turns of the {who} start, not 1")
    if [x for x in closed if f"asked: {task_n}" in x]: red("the room holds a closure of the new session's own turn")
    sn.close()
    end(task_n, new)
    end(task_l, later)
    ts, opened, closed = since(t2)
    for task in (task_n, task_l):
        own = [e for _, e, x in ts if f"asked: {task}" in x and MARK not in x]
        if own != ["Complete"]: red(f"the turn of {task!r} is found {len(own)} times, or not Complete after its end: {own}")
    print(f"(2) pass: beside a dead named session's mark and a nameless stray start's, the new session {new}'s server took its own mark and "
          f"neither other; all three past the bound, its first call gave no start; a later start closed the dead and the stray marks as before "
          f"(ONE closure turn each) and not the new session's, which its live server kept; both ends kept their turns Complete", flush=True)

    # (3) no name: the far commands are the old kit's, the replies as before
    case = "(3)"
    if marks(): red(f"the case starts with marks {list(marks())} open")
    task3 = "the nameless turn of (3): fold the kelp register"
    log0 = len(far_log())
    hook(START.replace(NAMED, ""), None, task3, STUB_SSH_DRY="1")
    old_cmd = far_log()[-1]
    if marks(): red("the old kit's line, noted and not run, left a mark")
    t3, before = len(turns()), marks()
    start(task3, None)
    mark, _ = new_mark(before)
    if not mark.startswith("hook-start-"): red(f"the nameless start marked {mark!r}, not a hook-start mark")
    new_cmd = far_log()[-1]
    if new_cmd != old_cmd: red(f"with no name the far hook start differs from the old kit's: {new_cmd[:200]!r} / {old_cmd[:200]!r}")
    s3 = Session(None); servers.append(s3)
    if DOOR in s3.opened(): red("the instructions of an entry without the word hold the door's start")
    entry_cmd = far_log()[-1]
    if entry_cmd != " ".join(ENTRY["args"][6:]) or "ONEIRON_SESSION" in entry_cmd: red(f"with no name the entry's far command is not the old one: {entry_cmd[:200]!r}")
    if not kept(mark): red("the nameless start's mark was not taken at initialize, as before")
    age(mark)
    if s3.call(): red("the nameless session's first call after the bound carries the door's start")
    ts, opened, closed = since(t3)
    if len(opened) != 1 or closed: red(f"the room holds {len(opened)} starts and {len(closed)} closures since the nameless hook, not one and none")
    s3.close()
    end(task3, None)
    if [c for c in far_log()[log0:] if "ONEIRON_SESSION" in c]: red("a far command of the nameless session carries ONEIRON_SESSION")
    ts, opened, closed = since(t3)
    own = [e for _, e, x in ts if f"asked: {task3}" in x]
    if own != ["Complete"] or closed or marks(): red(f"the nameless turn is {own}, {len(closed)} closures, marks {list(marks())} after its end")
    print("(3) pass: with no name the far hook start and the entry's far command are the old kit's byte for byte and carry no ONEIRON_SESSION; "
          "the nameless mark was taken at initialize as before, the first call after the bound gave no start, ONE start in the room, the end kept it Complete", flush=True)
except Red as e:
    print(f"RED {case}: {e}", flush=True); sys.exit(1)
finally:
    for s in servers:
        if s.p.poll() is None: s.p.kill()
PY

CO=co-named
move_company_in "$CO" "$T/folder-$CO" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
KIT=$T/folder-$CO/.oneiron/kit.txt
[ -s "$KIT" ] || red "the move wrote no kit"
SEAT_A=$T/a.seat python3 -I "$T/named.py" "$PA" "$KIT" "$FA/lead-$CO" "$(rec $CO place)" "$(rec $CO room)" "$T" > "$T/named.out" 2> "$T/named.err"
rc=$?
sed -e '/^RED /d' "$T/named.out"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/named.out" | head -1)$(tail -n 5 "$T/named.err" | cut -c1-300)"
echo "start mark known by session name: green: named, a server that starts at its first call after the bound gets no START AT THE DOOR, the room holds one start and no 'ended without an end'; a dead session's mark is not taken for the new session's; with no name the replies are as before"
