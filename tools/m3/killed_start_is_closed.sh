#!/usr/bin/env bash
# killed_start_is_closed.sh: A START LEFT OPEN BY A KILLED SERVER IS CLOSED AT THE SEAT'S NEXT START (row
# m3-killed-start-is-closed-at-the-next). After m3-hooked-seat-gets-one-start the kit's MCP server ends its own start's
# turn (door-start-...) when it ends; one killed without an end (SIGKILL, a cut session, a lost machine) left that turn
# open in the seat's room for good. Now each start of the seat, the door's or a hook's, finds the door's starts of the
# seat still marked open (the marks of its key folder) whose server is gone, by a fact it checks (the mark names the
# server's process with its start time and the machine with its boot; on another machine, where the process cannot be
# looked at, the mark's beat that the server renews every 60 s, older than 600 s), and ends each turn with a mark that
# says it ended without an end and when that was found; its text's first line says so, ONE line. A live server's turn
# is never closed. Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), made and
# removed here: no unit, no lane or trial folder, no real company's folder, no harness, no lead and no model started, no
# key printed. Two fixture companies move in by the one command (tools/m3/move_company_in.sh): their leads are two
# seats. A STUB of a harness (it starts a lead's MCP server as a harness does, and runs hook start and hook end as its
# hooks do) runs each case:
#   ordered          (a) a server ended in order (its input closes) leaves nothing open; the next start closes nothing
#   killed-door      (b) a server killed with SIGKILL leaves its turn open; the seat's next start BY THE DOOR (a new
#                    server's first tool reply) closes it with the mark and names it in one line
#   killed-door-ssh  (b) the same in the SSH form (server and start each at the far end of an ssh: SSH_CONNECTION)
#   two-live         (c) two live servers of one seat: the second start closes nothing of the first
#   two-live-ssh     (c) the same in the SSH form
#   killed-hook      (d) the hook's start does for a killed one what the door's does
#   killed-hook-ssh  (d) the same in the SSH form (the hook detached: it shares no process with anything)
#   other-seat       (e) another seat's starts (its door's and its hook's) never close this seat's turn; this seat's
#                    next start does
# Each case prints the seat's turns left open before and after the seat's next start (turns of its room not Complete).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/killed_start_is_closed.sh [--keep]
# One line a case, then the last line: "green: a killed server's start is closed at the next start with its mark, a live
# one is not" or "red, <first unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

cat > "$T/killed.py" <<'PY'
import json, os, signal, subprocess, sys, time
sys.path.insert(0, sys.argv[1])
from mcp_client import Red, Session
program, door = sys.argv[2:4]
X = dict(zip(("key", "place", "room"), sys.argv[4:7]))
Y = dict(zip(("key", "place", "room"), sys.argv[7:10]))
cases = sys.argv[10:]
DOOR, LINE, MARK, FOUND = "THE START AT THE DOOR", "an earlier session of this seat ended without an end: ", "ENDED WITHOUT AN END: ", "Found at "
FAR = {"SSH_CONNECTION": "192.0.2.1 50000 192.0.2.2 22"}   # what sshd sets at the far end (a documentation address)
case = "setup"

def red(why):
    print(f"RED {case}: {why}", flush=True); sys.exit(1)

def env_of(seat, far=False):
    e = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": seat["key"], "ONEIRON_PLACE": seat["place"], "ONEIRON_ROOM": seat["room"]}
    return dict(e, **FAR) if far else e

def marks(seat):
    """The door's starts marked open in the seat's key folder: their sessions."""
    d = os.path.join(seat["key"], "sessions-open")
    out = set()
    for f in os.listdir(d) if os.path.isdir(d) else []:
        if "." in f: continue
        try:
            first = open(os.path.join(d, f), encoding="utf-8").readline().strip()
        except OSError:
            continue
        if first.startswith("door-start-"): out.add(first)
    return out

def serve(seat, far=False):
    """The seat's MCP server as the stub harness starts it from the kit (no word: the start comes in the first tool
    reply), initialized, and its first tool call: (the session, the door's session it opened, the door's start text)."""
    before = marks(seat)
    cmd = ["env", "-i"] + [f"{k}={v}" for k, v in env_of(seat, far).items()] + ["ONEIRON_REPLY_BUDGET=8000", program, "--as", seat["key"], "mcp"]
    s = Session(cmd, 120)
    r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
    if "result" not in r: red(f"initialize: {json.dumps(r)[:200]}")
    s.send("notifications/initialized", notify=True)
    r = s.call("notes_list", {"kind": "plan", "tag": None, "about": None, "count": 1}, None)
    if r.get("isError"): red(f"the first tool call: {r['content'][0]['text'][:200]}")
    starts = [c.get("text") or "" for c in r.get("content", []) if DOOR in (c.get("text") or "")]
    if len(starts) != 1: red(f"the first tool reply held {len(starts)} door starts, not 1")
    opened = marks(seat) - before
    if len(opened) != 1: red(f"the server's start marked {len(opened)} door sessions open, not 1")
    return s, opened.pop(), starts[0]

def kill9(s):
    s.p.send_signal(signal.SIGKILL); s.p.wait(timeout=30)

def end_in_order(s):
    s.p.stdin.close()
    try:
        s.p.wait(timeout=60)
    except subprocess.TimeoutExpired:
        s.p.kill(); red("the server did not end within 60 s of its input's end")

def run_hook(seat, event, session, said="", far=False):
    """A hook of the stub harness: a child of the harness, or (far) at the far end of an ssh of its own: detached, so
    it shares no process with the server, with the variable sshd sets."""
    line = [program, "hook", event, "--session", session]
    e = env_of(seat, far)
    if not far:
        p = subprocess.run(line, input=said, env=e, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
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
            os.execve(program, line, e)
        finally:
            os._exit(127)
    os.close(w); os.close(w2); os.close(ri)
    os.waitpid(pid, 0)
    os.write(wi, said.encode()); os.close(wi)
    with os.fdopen(r, encoding="utf-8") as o, os.fdopen(r2, encoding="utf-8") as er:
        return o.read(), er.read()

def hook_start(seat, session, far=False):
    out, err = run_hook(seat, "start", session, "", far)
    # a seat whose vault recalls nothing gets an empty start: its turn is opened all the same
    if "oneiron hook:" in err: red(f"hook start of {session}: {err.strip()[:300] or out[:200]!r}")
    return out

def hook_end(seat, session, far=False):
    out, err = run_hook(seat, "end", session, "asked: the stub's task\ndone and said: the stub harness ended its turn\n", far)
    if "oneiron hook:" in err or "kept turn" not in out: red(f"hook end of {session}: {err.strip()[:300] or out[:200]!r}")

def turns(seat):
    """The seat's room as its lead reads it: [(session, end, its texts)] a turn."""
    out, after = [], None
    while True:
        a = {"room": seat["room"], "after": after, "rows": 200, "order": "OldestFirst", "limit": 4000}
        p = subprocess.run([program, "call", "talk.read.room", "--place", seat["place"], json.dumps(a)], env=env_of(seat), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
        try:
            got = json.loads(p.stdout)
        except ValueError:
            got = {}
        if got.get("answer") != "done": red(f"talk.read.room as the lead: {(p.stdout or p.stderr).strip()[:300]}")
        page = got["output"]
        for t in page.get("turn_headers") or page.get("turns") or []:
            text = "\n".join((m.get("text") or "") for m in t.get("messages") or [])
            session = next((l[len("session: "):].strip() for l in text.split("\n") if l.startswith("session: ")), None)
            out.append((session, t.get("end"), text))
        after = page.get("next_after")
        if not after: return out

def left_open(seat):
    return sorted(s or "no session line" for s, end, _ in turns(seat) if end != "Complete")

def one_line(text, killed):
    """The ONE line of a start that names the killed sessions; red when there is not exactly one, or it is not first."""
    lines = [l for l in text.split("\n") if LINE in l]
    if killed and len(lines) != 1: red(f"the next start said {len(lines)} lines that an earlier session ended without an end, not 1: {text[:400]!r}")
    if not killed:
        if lines: red(f"a start closed a turn it must not: {lines[0][:300]!r}")
        return None
    for k in killed:
        if k not in lines[0]: red(f"the start's line does not name {k}: {lines[0][:300]!r}")
    return lines[0]

def marked(seat, killed):
    """Each killed session's turn: Complete now, with the mark and when it was found."""
    for k in killed:
        found = [(end, text) for s, end, text in turns(seat) if s == k]
        if len(found) != 1: red(f"the turn of {k} is found {len(found)} times in the room, not once")
        end, text = found[0]
        if end != "Complete": red(f"the turn of the killed {k} is {end}, not closed")
        if MARK not in text or FOUND not in text: red(f"the closed turn of {k} holds no mark that it ended without an end and when that was found: {text[-400:]!r}")

def say(before, after, line, more=""):
    print(f"{case}: turns left open before the seat's next start {len(before)}{' (' + ', '.join(before) + ')' if before else ''}; after it {len(after)}{' (' + ', '.join(after) + ')' if after else ''} (the next start's own turn not counted)"
          + (f"; its line: {line[:160]}" if line else "; it said no line of an ended session") + (f"; {more}" if more else ""), flush=True)

servers = []
def served(seat, far=False):
    s, session, text = serve(seat, far); servers.append(s); return s, session, text

try:
    for case in cases:
        if left_open(X) or left_open(Y): red(f"the case starts with turns open: {left_open(X)} {left_open(Y)}")
        far = case.endswith("-ssh")
        if case == "ordered":
            s, ses, _ = served(X); end_in_order(s)
            before = left_open(X)
            if before: red(f"a server ended in order left {before} open: {[t[2][-600:] for t in turns(X) if t[0] in before]!r}")
            s2, ses2, text = served(X)
            line = one_line(text, [])
            after = [t for t in left_open(X) if t != ses2]
            end_in_order(s2)
            say(before, after, line, "the server ended in order left nothing open")
        elif case in ("killed-door", "killed-door-ssh"):
            s, ses, _ = served(X, far); kill9(s)
            before = left_open(X)
            if before != [ses]: red(f"the killed server left {before} open, not its own turn {ses}")
            s2, ses2, text = served(X, far)
            line = one_line(text, [ses])
            after = [t for t in left_open(X) if t != ses2]
            if after: red(f"after the next start {after} stand open")
            if ses in marks(X): red(f"the mark of the killed {ses} still stands in the key folder")
            marked(X, [ses])
            end_in_order(s2)
            say(before, after, line, "the killed turn is Complete with its mark")
        elif case in ("two-live", "two-live-ssh"):
            s1, ses1, _ = served(X, far)
            before = left_open(X)
            s2, ses2, text = served(X, far)
            line = one_line(text, [])
            after = [t for t in left_open(X) if t != ses2]
            if after != [ses1]: red(f"after the second start {after} stand open, not the first's {ses1}")
            end_in_order(s1); end_in_order(s2)
            say(before, after, line, "both live sessions stayed open until each server's own end")
        elif case in ("killed-hook", "killed-hook-ssh"):
            s, ses, _ = served(X, far); kill9(s)
            before = left_open(X)
            if before != [ses]: red(f"the killed server left {before} open, not its own turn {ses}")
            mine = f"stub-{case}"
            text = hook_start(X, mine, far)
            line = one_line(text, [ses])
            if not text.startswith(LINE): red(f"the hook's start does not say it first: {text[:200]!r}")
            after = [t for t in left_open(X) if t != mine]
            if after: red(f"after the hook's start {after} stand open")
            marked(X, [ses])
            hook_end(X, mine, far)
            say(before, after, line, "the killed turn is Complete with its mark")
        elif case == "other-seat":
            s, ses, _ = served(X); kill9(s)
            before = left_open(X)
            if before != [ses]: red(f"the killed server left {before} open, not its own turn {ses}")
            ohook = hook_start(Y, "stub-other-seat")
            one_line(ohook, [])
            if left_open(X) != [ses] or ses not in marks(X): red(f"another seat's hook start closed this seat's turn: {left_open(X)}")
            hook_end(Y, "stub-other-seat")
            o, oses, otext = served(Y)
            one_line(otext, [])
            if left_open(X) != [ses] or ses not in marks(X): red(f"another seat's door start closed this seat's turn: {left_open(X)}")
            end_in_order(o)
            print(f"{case}: this seat's killed turn left open after another seat's door start and hook start: 1 ({ses})", flush=True)
            text = hook_start(X, "stub-other-seat-x")
            line = one_line(text, [ses])
            after = [t for t in left_open(X) if t != "stub-other-seat-x"]
            if after: red(f"after this seat's own next start {after} stand open")
            marked(X, [ses])
            hook_end(X, "stub-other-seat-x")
            say(before, after, line, "closed by this seat's own next start, never by another's")
        else:
            red("no such case")
        rest = left_open(X)
        if rest: red(f"the case ends with {rest} open")
except Red as e:
    red(str(e))
finally:
    for s in servers:
        if s.p.poll() is None: s.p.kill()
PY

for co in co-killed co-other; do
  move_company_in "$co" "$T/folder-$co" > "$T/move.$co" 2>&1 || red "$co did not move in: $WHY $(first "$T/move.$co")"
done
python3 -I "$T/killed.py" "$m2" "$PA" "$SEAT_A" \
  "$FA/lead-co-killed" "$(rec co-killed place)" "$(rec co-killed room)" "$FA/lead-co-other" "$(rec co-other place)" "$(rec co-other room)" \
  ordered killed-door killed-door-ssh two-live two-live-ssh killed-hook killed-hook-ssh other-seat > "$T/killed.out" 2> "$T/killed.err"
rc=$?
sed -e '/^RED /d' "$T/killed.out"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/killed.out" | head -1)$(tail -n 5 "$T/killed.err" | cut -c1-300)"
echo "green: a killed server's start is closed at the next start with its mark, a live one is not (8 cases: the order's end, SIGKILL then the door's start and the hook's, local and SSH form, two live servers, another seat)"
