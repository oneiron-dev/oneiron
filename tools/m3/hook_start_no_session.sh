#!/usr/bin/env bash
# hook_start_no_session.sh: A HOOK START THAT NAMES NO SESSION IS THE SEAT'S ONE START (row
# m3-hook-start-no-session-is-one-start). The kit's hook line 1, as tools/m2/attach.sh writes it, names no session: its
# start left no open mark in the seat's key folder, so the kit's MCP server found no hook's start and gave a SECOND one
# at the door (a door-start-... session), and the seat's turn was split over two sessions (q140). The mend is in the
# host: a start that names no session marks its turn open under a session of the mark's own, which the server finds
# as its harness's start; a seat attached before the mend is mended without a new attach. Its OWN scratch vault on A
# (this machine) and B (a second host on this machine; no ssh), made and removed here: no unit, no lane or trial
# folder, no real company's folder, no harness, no lead and no model started, no key printed. A fixture company moves in
# by the one command (tools/m3/move_company_in.sh, which attaches by tools/m2/attach.sh UNCHANGED; its kit is
# claude-code's); its lead writes a charter of 4,000 characters; then a STUB of a harness (one process that runs the
# kit's hook lines through bash exactly as written, with TASK and RESULT, and starts the kit's MCP server below itself
# as a harness started from the lead's start line does: with the variables of the kit's export line, the entry's own
# over them) runs each case:
#   hook-word   hook line 1 (no session), then the server from the kit's entry with the word --start-at-door (the
#               door gives the start at initialize when no hook gave it): the initialize reply holds no start, nor
#               does the first tool reply; the seat writes a note through the door; hook line 2 (no session) keeps the
#               turn and books the note
#   hook-kit    the same with the kit's entry as the move wrote it (no word): the first tool reply holds no start
#   no-hook     no hook runs: the server (with the word) gives its start at initialize (more than 0 characters) and
#               once more in the first tool reply, and ends its own start's turn as its input closes
# Each case prints the starts the vault holds for the seat after it (the seat's turns opened by a start, new in the
# case), the characters of start in the initialize reply, and the seat's turns and start marks left open.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/hook_start_no_session.sh [--keep]
# One line a case, then the last line: "hook start with no session: green: ..." or "hook start with no session: red,
# <first unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "hook start with no session: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
CO=co-nosession; F=$T/folder-$CO
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": sys.argv[3:], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }

# the stub of a harness: the kit's hook lines through bash as written, the kit's MCP server below this process
cat > "$T/no_session.py" <<'PY'
import json, os, shlex, subprocess, sys
sys.path.insert(0, sys.argv[1])
from mcp_client import Red, Session, whole, whole_view
case, kit, cwd, program, lead = sys.argv[2:7]
DOOR, WORD, OPENED, WROTE = "THE START AT THE DOOR", "--start-at-door", "turn started with the vault's recall", "wrote: "
GIVEN = "the start of this session was given at the door"

def red(why):
    print(f"RED {case}: {why}"); sys.exit(1)

lines = open(kit, encoding="utf-8").read().splitlines()
after = lambda words: lines[next(i for i, l in enumerate(lines) if l.startswith(words)) + 1]
export = next(l for l in lines if l.startswith("export ONEIRON_DOOR="))
four = dict(w.split("=", 1) for w in shlex.split(export[len("export "):]))
room, place, key = four["ONEIRON_ROOM"], four["ONEIRON_PLACE"], four["ONEIRON_AS"]
config = json.loads(after("MCP config (Claude Code"))["mcpServers"]["oneiron"]
hook1, hook2 = after("hook line 1"), after("hook line 2")
for line in (hook1, hook2, export):
    if "--session" in line or "SESSION" in line: red(f"the kit's line names a session: {line[:200]}")
if WORD in config["args"]: red(f"the kit's entry holds the word {WORD}")

def hook(line, **words):
    """A hook line of the kit, run as written by bash, with the kit's export line before it; a child of this harness."""
    p = subprocess.run(["bash", "-c", export + " && " + line], cwd=cwd, env={"PATH": "/usr/bin:/bin", **words}, capture_output=True, text=True, timeout=120)
    if p.returncode or "oneiron hook:" in p.stderr: red(f"the kit's {' '.join(line.split()[1:3])} gave exit {p.returncode}: {p.stderr.strip()[:300]}")
    return p.stdout

def entry(word):
    """The kit's MCP entry as a harness started from the lead's start line starts it: the harness's variables (the
    kit's export line, which the start line exports before the harness runs) and the entry's own over them."""
    env = {**four, **config.get("env", {})}
    return ["env", "-i", "PATH=/usr/bin:/bin"] + [f"{k}={v}" for k, v in env.items()] + [config["command"]] + config["args"] + ([WORD] if word else [])

def room_turns():
    """The room's turns as the lead reads them, whole."""
    env = {"PATH": "/usr/bin:/bin", **four}
    p = subprocess.run([program, "call", "talk.read.room", "--place", place, json.dumps({"room": room, "after": None, "rows": None})], env=env, capture_output=True, text=True, timeout=120)
    try:
        out = json.loads(p.stdout)
    except ValueError:
        out = {}
    if out.get("answer") != "done": red(f"talk.read.room as the lead: {(p.stdout or p.stderr).strip()[:300]}")
    return {t["turn"]: t for t in out["output"]["turns"]}

def text_of(t):
    return "\n".join((m.get("text") or "") for m in t.get("messages") or [])

def marks():
    d = os.path.join(key, "sessions-open")
    left = []
    for f in os.listdir(d) if os.path.isdir(d) else []:
        if "." in f: continue
        try:
            left.append(open(os.path.join(d, f), encoding="utf-8").readline().strip())
        except OSError:
            pass
    return left

def initialize(s):
    r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
    words = (r.get("result") or {}).get("instructions")
    if not isinstance(words, str): red(f"the initialize reply holds no instructions: {json.dumps(r)[:200]}")
    s.send("notifications/initialized", notify=True)
    a = s.send("tools/list")
    if "error" in a: red(f"tools/list: {a['error']}")
    i = words.find(DOOR)
    return 0 if i < 0 else len(words) - i

def starts_in(r):
    return sum(1 for c in r.get("content", []) if DOOR in (c.get("text") or ""))

def listed(s, n):
    r = s.call("notes_list", {"kind": "plan", "tag": None, "about": None, "count": 1}, None)
    if r.get("isError"): red(f"tool reply {n}: {r['content'][0]['text'][:200]}")
    if whole(s, r, f"tool reply {n}").get("answer") != "done": red(f"tool reply {n} was not done")
    return starts_in(r)

before = room_turns()
said = []
s = None
try:
    if case in ("hook-word", "hook-kit"):
        task = f"the stub's turn of {case}: fold the heron ledger"
        hook(hook1, TASK=task)
        recall = open(os.path.join(cwd, "recall.txt"), encoding="utf-8").read()
        if not recall.strip() or DOOR in recall or GIVEN in recall: red(f"hook line 1 gave no start of its own: {recall[:300]!r}")
        s = Session(whole_view(entry(case == "hook-word")), 120)
        chars = initialize(s)
        if chars: red(f"the initialize reply after the hook's start holds {chars} characters of a second start")
        first = listed(s, 1)
        if first: red("the first tool reply after the hook's start holds a second start")
        note = {"kind": "plan", "title": f"the heron ledger, {case}", "text": f"plan of {case}: the heron ledger is folded before the margin notes", "tags": [], "about": [],
                "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
        r = s.call("notes_create", note, None)
        if r.get("isError") or starts_in(r): red(f"notes_create through the door: {json.dumps(r)[:300]}")
        made = whole(s, r, "notes_create")
        if made.get("answer") != "done": red(f"notes_create answered {made.get('answer')}")
        written = made["output"]["note"]
        end = hook(hook2, TASK=task, RESULT="the heron ledger folded, one plan written through the door")
        kept = [l.split() for l in end.splitlines() if l.startswith("kept turn ")]
        if not kept or kept[0][-1] != room: red(f"hook line 2 kept no turn in the room: {end.strip()[:300]!r}")
        kept = kept[0][2]
    elif case == "no-hook":
        s = Session(entry(True), 120)
        chars = initialize(s)
        if not chars: red("the initialize reply of a server with no hook before it holds no start")
        replies = [listed(s, 1), listed(s, 2)]
        if replies != [1, 0]: red(f"the first and the second tool reply held {replies} starts, not [1, 0]")
        written = kept = None
    else:
        red("no such case")
    s.close(); s = None
except Red as e:
    red(str(e))
finally:
    if s is not None:
        s.p.kill()
now = room_turns()
new = [t for k, t in now.items() if k not in before]
starts = [t for t in new if t["row"]["author"] == lead and text_of(t).startswith(OPENED)]
door = [t for t in starts if "\nsession: door-start-" in text_of(t)]
left = [t["turn"] for t in now.values() if t["row"]["author"] == lead and t["end"] != "Complete"]
mark_left = marks()
booked = ""
if kept:
    k = now.get(kept)
    if not k or k["end"] != "Complete": red(f"the kept turn {kept[:12]} is not Complete in the room")
    if not text_of(k).startswith(OPENED): red(f"hook line 2 did not go on with the turn hook line 1 opened: {text_of(k)[:200]!r}")
    if WROTE not in text_of(k) or written not in text_of(k): red(f"the session-less end did not book the note {written[:12]} written through the door: {text_of(k)[-300:]!r}")
    booked = f"; the note {written[:12]} written through the door booked by the session-less hook end in turn {kept[:12]}"
print(f"{case}: starts counted for the seat {len(starts)} ({len(door)} at the door); characters of start in the initialize reply {chars}{booked}; the seat's turns left open {len(left)}, start marks left {len(mark_left)}")
if len(starts) != 1: red(f"the vault holds {len(starts)} starts for the seat after the case, not 1")
if case != "no-hook" and door: red("the door gave a start after the hook's")
if left or mark_left: red(f"left open: turns {left}, marks {mark_left}")
print(f"CHARS {chars}")
PY

move_company_in "$CO" "$F" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
python3 -I - 4000 > "$T/charter" <<'PY'
import sys
size, lines, n = int(sys.argv[1]), ["# The charter of the fixture company"], 0
while sum(len(l) + 1 for l in lines) <= size:
    n += 1
    lines.append(f"- clause {n:05d} of the charter: fold one ledger, measure it, publish only what was measured.")
sys.stdout.write("\n".join(lines)[:size].rstrip("\n"))
PY
as_lead "$CO" call notes.create --place "$(rec $CO place)" "$(note_args "charter" "$(cat "$T/charter")" charter)" > "$T/c" 2> "$T/c.err" \
  && [ "$(jget "$T/c" answer)" = done ] || red "the lead's charter: $(first "$T/c.err" "$T/c")"
declare -A chars
for case in hook-word hook-kit no-hook; do
  mkdir -p "$T/cwd.$case"
  python3 -I "$T/no_session.py" "$m2" "$case" "$F/.oneiron/kit.txt" "$T/cwd.$case" "$PA" "$(rec $CO person)" > "$T/ns.$case" 2> "$T/ns.$case.err"
  rc=$?
  sed -e '/^RED /d' -e '/^CHARS /d' "$T/ns.$case"
  [ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/ns.$case" | head -1) $(first "$T/ns.$case.err" | cut -c1-300)"
  chars[$case]=$(sed -n 's/^CHARS //p' "$T/ns.$case")
done
echo "hook start with no session: green: starts counted for the seat 1 in each case; characters of start in the initialize reply after a hook start ${chars[hook-word]} (and ${chars[hook-kit]} with the kit's own entry, whose first tool reply held none either), with no hook ${chars[no-hook]}; the note written through the door was booked by the session-less hook end; no turn and no start mark left open"
