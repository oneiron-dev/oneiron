#!/usr/bin/env bash
# end_without_start_books_writes.sh: AN END WITH NO OPEN TURN OF ITS OWN BOOKS ITS SESSION'S WRITES IN THE TURN IT KEEPS
# (row hole-end-without-start-books-its-writes; the Orchestrator's cases D1 and D1OLD of the company loop's session name).
# When hook start never reaches the vault (its far command fails, ssh 255) the turn goes on; the seat writes a note
# through the kit's MCP server; then hook end runs. Before the mend that write stood in NO turn's account: the end found no
# open turn of its own and kept a turn with no "wrote:" line, and the door's own turn (the server, with no hook's mark,
# gives a start of its own at the door) did not book it either. Its OWN scratch vault on A (this machine) and B (a second
# host on this machine), made and removed here: no unit, no lane or trial folder, no real company's folder, no lead and no
# model started, no key printed. A fixture company moves in by the one command (tools/m3/move_company_in.sh); its lead is
# the ONE attached seat. THE FAR MACHINE is a stub ssh on the check's PATH (as in closure_completes_taken_door_turn.sh):
# the far command runs under sh as its child with a login's bare variables; while the check says the far side is down it
# answers a hook start as sshd's absence does (exit 255) and runs nothing. The kit's lines are run as printed:
#   (1) NAMED (D1): ONEIRON_SESSION exported for hook line 1 (which fails, 255), the kit's far MCP entry and hook line 2;
#       the seat writes one note through the server under that name; GREEN when the turn the end keeps has a "wrote:"
#       line that names the note and the room's turns name it exactly once (the door's turn does not, too)
#   (2) NAMELESS (D1OLD): no name exported, the far entry as the company's loop wrote it before the room was in it (no
#       ONEIRON_ROOM: the door's own start opens no turn in the room); the same GREEN
#   (3) NAMELESS with the kit's entry as printed now (the room in it): the door's own turn opens in the room and books the
#       note at the server's end; GREEN when the room's turns name it exactly once (the end does not book it again)
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/end_without_start_books_writes.sh [--keep]
# Lines "(1) pass: ...", "(2) pass: ...", "(3) pass: ...", then the last line: "end without start books its writes: ...:
# green" or "end without start books its writes: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
m2=$(cd "$(dirname "$0")" && pwd); m3=$(cd "$m2/../m3" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=../m3/move_company_in.sh
. "$m3/move_company_in.sh"
red() { echo "end without start books its writes: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

# THE FAR MACHINE: a stub ssh, one process a connection, the far command its child under sh with bare variables; while
# <T>/far-down stands, a hook start's far command is not run and ssh exits 255 as when the host cannot be reached
mkdir -p "$T/sshbin" "$T/home" "$T/ws"; : > "$T/ssh.log"
cat > "$T/sshbin/ssh" <<PY
#!/usr/bin/env python3
# ssh on the PATH of tools/m2/end_without_start_books_writes.sh: notes each far command (one JSON line), then plays the
# far machine: the command runs here under sh, a child of this process, with a login's bare variables
import json, os, random, subprocess, sys
a, i = sys.argv[1:], 0
while i < len(a) and a[i].startswith("-"):
    i += 2 if a[i] in ("-o", "-p", "-i", "-l", "-F", "-J", "-E", "-b", "-c", "-D", "-L", "-R", "-S", "-W", "-w", "-m", "-Q", "-O", "-e", "-B", "-I") else 1
host, cmd = (a[i] if i < len(a) else ""), " ".join(a[i + 1:])
down = os.path.exists("$T/far-down") and " hook start" in cmd
with open("$T/ssh.log", "a") as f:
    f.write(json.dumps({"cmd": cmd, "down": down}) + "\n")
if down:
    sys.stderr.write(f"ssh: connect to host {host} port 22: Connection refused\n")
    sys.exit(255)
port = str(random.randint(40000, 60000))
sys.exit(subprocess.call(["/bin/sh", "-c", cmd], env={"PATH": "/usr/bin:/bin", "HOME": "$T/home", "USER": os.environ.get("USER", ""),
                                                      "SSH_CONNECTION": f"127.0.0.1 {port} 127.0.0.1 22", "SSH_CLIENT": f"127.0.0.1 {port} 22"}))
PY
chmod 755 "$T/sshbin/ssh"

cat > "$T/books.py" <<'PY'
import json, os, re, secrets, subprocess, sys, time
program, kit, key, place, room, T, m2 = sys.argv[1:8]
sys.path.insert(0, m2)
from mcp_client import whole, whole_view, Red as ClientRed
DOOR, OPENED, WROTE = "THE START AT THE DOOR", "turn started with the vault's recall", "wrote: "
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
if not any(str(a).startswith("ONEIRON_ROOM=") for a in ENTRY.get("args") or []): red("the kit's far MCP entry names no room")
# the far entry as the company's loop wrote it before the room was in it (the Orchestrator's case D1OLD)
OLD_ENTRY = dict(ENTRY, args=[a for a in ENTRY["args"] if not str(a).startswith("ONEIRON_ROOM=")])

def env_of(session, **more):
    e = {"PATH": PATH, "HOME": f"{T}/home", **more}
    if session is not None: e["ONEIRON_SESSION"] = session
    return e

def hook(line, session, task, result="", rc=0):
    p = subprocess.run(["bash", "-c", line], env=env_of(session, TASK=task, RESULT=result), cwd=f"{T}/ws", stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
    if p.returncode != rc: red(f"the kit's hook line exited {p.returncode}, not {rc}: {(p.stderr or p.stdout).strip()[:300]}")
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

def names(text, note):
    return any(l.startswith(WROTE) and note in l for l in text.split("\n"))

OPEN_DIR = os.path.join(key, "sessions-open")
def marks():
    return sorted(f for f in os.listdir(OPEN_DIR) if "." not in f) if os.path.isdir(OPEN_DIR) else []

class Session:
    """A harness's MCP server as the kit's ssh form starts it: the entry's command and args, its variables alone."""
    def __init__(self, entry, session):
        self.p = subprocess.Popen(whole_view([entry["command"]] + list(entry.get("args") or [])), env=env_of(session, **(entry.get("env") or {})), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1, cwd=f"{T}/ws")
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

    def tool(self, name, args):
        a = self.send("tools/call", {"name": name, "arguments": {"args": args}})
        if "error" in a: red(f"tools/call {name}: {json.dumps(a['error'])[:300]}")
        if a["result"].get("isError"): red(f"{name} came back as an error: {a['result']['content'][0]['text'][:300]}")
        try:
            got = whole(self, a["result"], f"tools/call {name}")
        except ClientRed as e:
            red(str(e))
        texts = [c.get("text") or "" for c in a["result"].get("content") or []]
        return got, texts

    def close(self):
        try:
            self.p.stdin.close(); self.p.wait(timeout=60)
        except Exception:
            self.p.kill()

def one_turn(tag, entry, session, kept_names):
    """One turn of the seat whose hook start does not reach the vault: the note it writes through the server, the turn
    its end keeps, and every turn of the room that names the note in a wrote line."""
    if marks(): red(f"the case starts with marks {marks()} open")
    t0 = len(turns())
    task = f"the {tag} turn of the check: count the heron ledger"
    open(f"{T}/far-down", "w").close()
    try:
        _, err = hook(START, session, task, rc=255)
    finally:
        os.remove(f"{T}/far-down")
    srv = Session(entry, session)
    try:
        srv.opened()
        _, first = srv.tool("notes_list", {"kind": "plan", "tag": None, "about": None, "count": 1})
        door = any(DOOR in x for x in first)
        got, _ = srv.tool("notes_create", {"kind": "observation", "title": f"The {tag} turn's own write", "text": f"The heron ledger counted in the {tag} turn.",
                                           "tags": [], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                                           "source": "Observed", "written_from": [], "origin": None})
        note = (got.get("output") or {}).get("note")
        if got.get("answer") != "done" or not note: red(f"notes_create did not answer done with a note: {json.dumps(got)[:300]}")
    finally:
        srv.close()
    out, err = hook(END, session, task, result="counted the heron ledger")
    m = re.search(r"kept turn (\S+) in room", out)
    if not m: red(f"hook end kept no turn: {(out + err).strip()[:300]}")
    kept = m.group(1)
    room_now = turns()
    since = room_now[t0:]
    by_id = {t: (e, x) for t, e, x in room_now}
    booked = [t for t, _, x in room_now if names(x, note)]
    kept_end, kept_text = by_id.get(kept, (None, ""))
    print(f"{tag}: hook start {'(session ' + session + ') ' if session else '(no session) '}failed 255 ({err.strip()[:80] if err else 'its far command not run'}); "
          f"the server {'gave its own start at the door' if door else 'gave no start at the door'}; note {note}; the end kept turn {kept} {kept_end}; "
          f"the room's turns since: {len(since)}; turns naming the note in a wrote line: {booked}", flush=True)
    for t, e, x in since:
        print(f"{tag}:   {t} {e}: {x[:120]!r} ... {x[-160:]!r}", flush=True)
    if marks(): red(f"marks left after the turn: {marks()}")
    if len(booked) != 1:
        red(f"the note {note} the seat wrote is booked by {len(booked)} of the room's turns ({booked or 'none: the write stands in no turn'}), not exactly 1")
    if kept_names and not names(kept_text, note):
        red(f"the turn {kept} the end kept names no write of its session (its text ends {kept_text[-200:]!r}); the note is booked in {booked}")
    return note, kept, booked

reds = []
def form(n, fn):
    global case
    case = n
    try:
        fn()
    except Red as e:
        reds.append(f"{n}: {e}")
        print(f"RED {n}: {e}", flush=True)

def named():
    name = f"co-turn-{time.strftime('%Y%m%d-%H%M%S')}-{secrets.token_hex(3)}"
    note, kept, _ = one_turn("(1)", ENTRY, name, True)
    print(f"(1) pass: named session {name}: hook start not reached (255); the note {note} written through the kit's far MCP entry under that name is named in the "
          f"wrote line of the turn {kept} the end kept, and by no other turn of the room", flush=True)

def nameless_old():
    note, kept, _ = one_turn("(2)", OLD_ENTRY, None, True)
    print(f"(2) pass: no session named, the far entry with no room: hook start not reached (255); the note {note} is named in the wrote line of the turn {kept} "
          f"the end kept, and by no other turn of the room", flush=True)

def nameless_roomed():
    note, kept, booked = one_turn("(3)", ENTRY, None, False)
    whose = "the end's own" if booked[0] == kept else "the door's own turn"
    print(f"(3) pass: no session named, the kit's far entry with the room: the note {note} is booked once, in the turn {booked[0]} ({whose}), not again by the end", flush=True)

form("(1)", named)
form("(2)", nameless_old)
form("(3)", nameless_roomed)
if reds:
    sys.exit(1)
PY

CO=co-books
move_company_in "$CO" "$T/folder-$CO" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
KIT=$T/folder-$CO/.oneiron/kit.txt
[ -s "$KIT" ] || red "the move wrote no kit"
SEAT_A=$T/a.seat python3 -I "$T/books.py" "$PA" "$KIT" "$FA/lead-$CO" "$(rec $CO place)" "$(rec $CO room)" "$T" "$m2" > "$T/books.out" 2> "$T/books.err"
rc=$?
cat "$T/books.out"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/books.out" | head -1)$(grep -c '^RED ' "$T/books.out" | sed 's/^/ (forms red: /;s/$/ of 3)/') $(tail -n 3 "$T/books.err" | cut -c1-300)"
echo "end without start books its writes: a turn whose hook start never reached the vault books the note its seat wrote exactly once: in the turn its end keeps (named; nameless with no door turn in the room), else in the door's own turn: green"
