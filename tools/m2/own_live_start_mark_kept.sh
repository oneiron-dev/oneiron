#!/usr/bin/env bash
# own_live_start_mark_kept.sh: A SEAT'S OWN LIVE START MARK IS KEPT BY ITS FIRST CALL AT THE DOOR (row
# hole-own-live-start-mark-is-not-closed; ja-ocr's hole of 9 Dec 08:15: 13 minutes into a running turn the seat's first
# tool call, notes_list, was answered THE START AT THE DOOR, and the door closed that very turn's own hook start mark,
# 775 s old, over the bound of 600 s, as ended without an end; the notice was cut at 2000 of 2672 characters mid-line).
# What the hook and the door's server of one session share today, in the SSH form of the kits (both run on the vault's
# host through ssh, the hook naming no session): the seat's key folder there and the seat's room (ONEIRON_ROOM, the
# join key), and the moment: the hook runs right before the harness starts its session. The server now looks for its
# hook's start at initialize (as the harness starts it) and takes the mark then; a mark this live server took counts at
# any age. Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), made and removed
# here: no unit, no lane or trial folder, no real company's folder, no lead and no model started, no key printed. A
# fixture company moves in by the one command (tools/m3/move_company_in.sh); its lead is the ONE attached seat. Every
# hook line and every server runs as the SSH form runs them (SSH_CONNECTION set, the server's entry as the kit prints
# it: no word for the instructions), so a mark no server took is judged by its beat; the check AGES a beat past the
# bound of 600 s, it does not sleep it out:
#   (i)   own: a session that dies after its hook start opened its turn (a FOREIGN mark), then this session's hook start
#         inside that one's bound, the foreign beat aged past the bound, this session's server started (initialize),
#         then this session's mark aged past the bound and the first call: its reply carries no START AT THE DOOR, the
#         room holds ONE start since this session's hook and no 'ended without an end' of its mark, the mark stands,
#         taken by the server; a second call: no start; the session's hook end keeps its turn
#   (ii)  foreign: a session with no hook (its server alone, a reply budget smaller than its start): the first call gets
#         the door's start, which closes the foreign mark over the bound as before (ONE closure turn, 'of this seat'
#         once, the start's ONE line names it); the notice is longer than one reply part, its line shows whole lines
#         only, and it arrives whole once reply_more is joined: as many characters as it says it has
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/own_live_start_mark_kept.sh [--keep]
# Lines "(i) pass: ...", "(ii) pass: ...", then the last line: "own live start mark kept: green: ..." or "own live start
# mark kept: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
m2=$(cd "$(dirname "$0")" && pwd); m3=$(cd "$m2/../m3" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=../m3/move_company_in.sh
. "$m3/move_company_in.sh"
red() { echo "own live start mark kept: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

cat > "$T/own.py" <<'PY'
import json, os, re, subprocess, sys, time
program, door, key, place, room = sys.argv[1:6]
DOOR, LINE, MARK = "THE START AT THE DOOR", "an earlier session of this seat ended without an end: ", "ENDED WITHOUT AN END: "
OPENED, KEPT_BY = "turn started with the vault's recall", "kept by "
BOUND, SMALL = 600, 1400
FAR = {"SSH_CONNECTION": "192.0.2.1 50000 192.0.2.2 22"}   # what sshd sets at the far end (a documentation address)
PART = re.compile(r"^\[reply_more: (\d+) bytes left, cursor ([^\s:\]]+)")
case = "setup"

class Red(Exception):
    pass

def red(why):
    raise Red(why)

ENV = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room}

def hook(event, args, said=""):
    p = subprocess.run([program, "hook", event] + args, input=said, env=dict(ENV, **FAR), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
    if p.returncode != 0: red(f"hook {event} exited {p.returncode}: {(p.stderr or p.stdout).strip()[:300]}")
    return p.stdout, p.stderr

def start(task):
    return hook("start", ["--query", task])[0]

def end(task):
    out, err = hook("end", [], f"asked: {task}\ndone and said: the turn of {task!r} ended in order\n")
    if "kept turn" not in out: red(f"the end of {task!r} kept no turn: {(err or out)[:300]!r}")

def call(verb, args):
    p = subprocess.run([program, "call", verb, "--place", place, json.dumps(args)], env=ENV, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
    try:
        got = json.loads(p.stdout)
    except ValueError:
        got = {}
    if got.get("answer") != "done": red(f"{verb} as the lead: {(p.stdout or p.stderr).strip()[:300]}")
    return got["output"]

def turns():
    """The seat's room as its lead reads it: [(turn, end, its whole text)] oldest first."""
    out, after = [], None
    while True:
        page = call("talk.read.room", {"room": room, "after": after, "rows": 200, "order": "OldestFirst", "limit": 4000})
        for t in page.get("turn_headers") or page.get("turns") or []:
            out.append((t.get("turn"), t.get("end"), "".join((m.get("text") or "") for m in t.get("messages") or [])))
        after = page.get("next_after")
        if not after: return out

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

def age(path, by=2 * BOUND):
    """The mark's beat put back past the bound (its time of change), as a session long silent leaves it."""
    at = int(time.time()) - by
    os.utime(path, (at, at))

def beat_age(path):
    return int(time.time() - os.stat(path).st_mtime)

class Session:
    """A harness's MCP server as the kit's SSH form starts it at the far end: the entry's variables alone."""
    def __init__(self, budget):
        env = dict(FAR, PATH="/usr/bin:/bin", HOME=os.environ.get("HOME", "/tmp"), ONEIRON_DOOR=door, ONEIRON_PLACE=place, ONEIRON_ROOM=room, ONEIRON_REPLY_BUDGET=str(budget),
                   ONEIRON_REPLY_VIEW="whole")  # the start with whole ids: (ii) holds it to be longer than one reply part
        self.p = subprocess.Popen(["env", "-i"] + [f"{k}={v}" for k, v in env.items()] + [program, "--as", key, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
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

    def tool(self, name, arguments):
        a = self.send("tools/call", {"name": name, "arguments": arguments})
        if "error" in a: red(f"tools/call {name}: {json.dumps(a['error'])[:300]}")
        if a["result"].get("isError"): red(f"tools/call {name} came back as an error: {a['result']['content'][0]['text'][:300]}")
        return a["result"]

    def first_call(self):
        return self.tool("notes_list", {"args": {"kind": "plan", "tag": None, "about": None, "count": 1}})

    def read_on(self, cursor):
        """The parts from `cursor` on, each without its first line, joined (a reply_more client)."""
        bodies = []
        while cursor != "none":
            text = self.tool("reply_more", {"cursor": cursor})["content"][0]["text"]
            line, _, body = text.partition("\n")
            m = PART.match(line)
            if not m: red(f"a part read on does not start with the line naming the bytes left: {line[:200]!r}")
            bodies.append(body)
            cursor = m.group(2)
            if len(bodies) > 10000: red("more than 10,000 parts: the cursor does not read on")
        return "".join(bodies)

    def close(self):
        try:
            self.p.stdin.close(); self.p.wait(timeout=60)
        except Exception:
            self.p.kill()

def doors(r):
    return [c.get("text") or "" for c in r.get("content") or [] if DOOR in (c.get("text") or "")]

servers = []
try:
    # (i) own: a foreign mark inside the bound, this session's hook start, the server, both marks past the bound
    case = "(i)"
    if marks(): red(f"the case starts with marks {list(marks())} open")
    task_f = "the turn of a session that dies: fold the tide tables"
    before = marks()
    start(task_f)
    foreign, (foreign_path, foreign_text) = new_mark(before)
    if "\nroom " not in foreign_text: red("the dying session's start names no room it opened a turn in")
    t0 = len(turns())
    task_a = "the own turn of (i): fold the heron ledger, then call the door after the bound"
    before = marks()
    page = start(task_a)
    own, (own_path, own_text) = new_mark(before)
    if not own.startswith("hook-start-"): red(f"the hook start that names no session marked {own}, not a hook-start mark")
    if [l for l in page.split("\n") if LINE in l]: red("this session's hook start, inside the foreign mark's bound, closed it")
    if foreign not in marks(): red("this session's hook start closed the foreign mark inside its bound")
    age(foreign_path)
    s1 = Session(8000); servers.append(s1)
    words = s1.opened()
    if DOOR in words: red("the instructions of an entry without the word hold the door's start")
    kept = [l for l in open(own_path, encoding="utf-8").read().split("\n") if l.startswith(KEPT_BY)]
    if not kept: red("the server took no mark at initialize: its session's hook mark names no server that kept it")
    if [l for l in open(foreign_path, encoding="utf-8").read().split("\n") if l.startswith(KEPT_BY)]: red("the server took the foreign mark past the bound as its session's")
    age(own_path)
    silent = beat_age(own_path)
    first = s1.first_call()
    if doors(first): red(f"the first call after the bound carries the door's start: {doors(first)[0][:300]!r}")
    if own not in marks(): red(f"the session's own mark {own} was closed by its first call")
    ts = turns()[t0:]
    opened = [x for _, _, x in ts if x.startswith(OPENED)]
    if len(opened) != 1 or f"asked: {task_a}" not in opened[0]: red(f"the room holds {len(opened)} starts since the session's hook, not its ONE")
    closed = [x for _, _, x in ts if MARK in x]
    if closed: red(f"the room holds an 'ended without an end' since the session's hook: {closed[0][:300]!r}")
    second = s1.first_call()
    if doors(second): red("the second call carries the door's start")
    s1.close()
    end(task_a)
    ts = turns()[t0:]
    if [x for _, _, x in ts if MARK in x]: red("the room holds an 'ended without an end' after the session's end")
    own_turns = [(t, e) for t, e, x in ts if f"asked: {task_a}" in x]
    if len(own_turns) != 1 or own_turns[0][1] != "Complete": red(f"the session's turn is found {len(own_turns)} times, or not Complete after its end")
    if own in marks(): red("the session's hook end left its mark")
    if foreign not in marks(): red("a call or an end of this session closed the foreign mark")
    print(f"(i) pass: the session's hook mark {own[:28]}... was taken by its server at initialize ({kept[0].split(' ')[2]}); its beat {silent} s old "
          f"(over the bound of {BOUND} s), the first call carried no {DOOR}, nor the second; the room holds ONE start since the hook and no 'ended "
          f"without an end'; the hook end kept its turn Complete; the foreign mark past the bound was not taken", flush=True)

    # (ii) foreign: a session with no hook and a small budget: the door's start closes the foreign mark as before,
    # and its notice arrives whole once reply_more is joined
    case = "(ii)"
    t1 = len(turns())
    s2 = Session(SMALL); servers.append(s2)
    s2.opened()
    r = s2.first_call()
    texts = [c.get("text") or "" for c in r.get("content") or []]
    if len(texts) != 1: red(f"the first reply over the budget holds {len(texts)} texts, not one")
    line, _, _ = texts[0].partition("\n")
    if not PART.match(line) or "] " + DOOR not in line: red(f"the first part's line holds no door's start: {line[:300]!r}")
    if len(line.encode()) > SMALL: red(f"the first part's line has {len(line.encode())} bytes, over the budget {SMALL}")
    m = re.search(r"its (\d+) characters, whole", line)
    if not m: red(f"the door's line does not say the start is whole: {line[:300]!r}")
    said = int(m.group(1))
    carried = re.search(r'until 0 bytes are left: (".*")$', line)
    if carried:
        shown = json.loads(carried.group(1))
        if shown and not shown.endswith("\n"): red(f"the line shows a start cut mid-line: {shown[-80:]!r}")
        cursor = re.findall(r'\{"cursor":"([^"]+)"\}', line)[-1]
        notice = shown + s2.read_on(cursor)
    else:
        whole = re.search(r'written \\n\): (".*")$', line)
        if not whole: red(f"the door's line carries no start: {line[:300]!r}")
        notice = shown = json.loads(whole.group(1))
    if len(notice) != said: red(f"the notice joined holds {len(notice)} characters, it says it has {said}")
    if len(notice.encode()) <= SMALL: red(f"the notice of {len(notice.encode())} bytes is no longer than one reply part ({SMALL})")
    lines = [l for l in notice.split("\n") if LINE in l]
    if len(lines) != 1 or foreign not in lines[0]: red(f"the door's start said {len(lines)} lines that a session ended without an end, or not of the foreign mark: {notice[:400]!r}")
    if foreign in marks(): red(f"the foreign mark {foreign} still stands after the door's start")
    ts = turns()
    cl = [(t, e, x) for t, e, x in ts if MARK in x]
    if len(cl) != 1: red(f"the room holds {len(cl)} closure turns, not 1")
    t, e, x = cl[0]
    if e != "Complete" or f"asked: {task_f}" not in x: red(f"the closure is {e}, or not the dead session's turn: {x[:300]!r}")
    if x.count("of this seat") != 1: red(f"the closure says 'of this seat' {x.count('of this seat')} times, not once: {x[-500:]!r}")
    door_starts = [x for _, _, x in ts[t1:] if x.startswith(OPENED)]
    if len(door_starts) != 1: red(f"the session with no hook got {len(door_starts)} starts in the room, not 1")
    if doors(s2.first_call()): red("the second call of the session with no hook carries the door's start again")
    s2.close()
    how = f"{len(shown)} characters of whole lines on the line, the rest by reply_more" if carried else "whole on the line"
    print(f"(ii) pass: the session with no hook got ONE start at the door, which closed the foreign mark past the bound as before "
          f"(ONE closure turn, Complete, 'of this seat' once; the start's one line names it); its notice of {len(notice)} characters "
          f"({len(notice.encode())} bytes, over the reply budget of {SMALL}) arrived whole, {how}", flush=True)
except Red as e:
    print(f"RED {case}: {e}", flush=True); sys.exit(1)
finally:
    for s in servers:
        if s.p.poll() is None: s.p.kill()
PY

CO=co-ownmark
move_company_in "$CO" "$T/folder-$CO" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
python3 -I "$T/own.py" "$PA" "$SEAT_A" "$FA/lead-$CO" "$(rec $CO place)" "$(rec $CO room)" > "$T/own.out" 2> "$T/own.err"
rc=$?
sed -e '/^RED /d' "$T/own.out"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/own.out" | head -1)$(tail -n 5 "$T/own.err" | cut -c1-300)"
echo "own live start mark kept: green: the first call after the bound carried no start at the door, the room holds one start and no 'ended without an end' for the session's own mark; a foreign dead mark over the bound is closed as before; the long notice arrives whole"
