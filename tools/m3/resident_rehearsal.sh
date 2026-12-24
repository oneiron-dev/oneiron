#!/usr/bin/env bash
# resident_rehearsal.sh: A RESIDENT'S MOVE-IN AND A SWAP OF ITS HARNESS AND MODEL, REHEARSED ON A COPY (row
# m3-resident-rehearsed-through-a-swap; the owner's line 4, the continuity of the house's people; the Orchestrator's page
# of 11:00, THE TABLE DRAINS (a), and of 11:29), in the style of the companies' rehearsal (move_in_rehearsal.sh).
# M3 piece: 5
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), no unit, no lane or trial
# folder, no key printed; NO model, lead or job is started: the seats are called through the door as a harness calls
# them. Built only from what has landed: the resident's move-in by one command (tools/m3/move_resident_in.sh), the
# harnesses' kits (tools/m2/attach.sh: claude-code, then codex), the key folder issued as tools/m3/resident_carries_over.sh
# issues it to a second harness. Four acts, then one line a case:
#   copy    the folder given by --copied (itself a copy: the run copies its top files, memory/ and journal/ again into its
#           scratch, each whole whatever its size, and writes nothing into it; a file no move can carry stays out and is
#           named, below), else a FIXTURE in the shape of a resident's folder:
#           standing words (CLAUDE.md, BRIEF.md), a handover (HANDOVER.md), its memory (memory/*.md, the index MEMORY.md),
#           a journal and its progress (JOURNAL.md, PROGRESS.md), its open asks and a request to it (ASK-THE-OWNER.md,
#           ASK-FROM-*.md), its rooms' turns (FROM-*.md, ANSWER-TO-*.md) and a working file (a spec);
#   seat 1  the copy moves in by the one command with the Claude Code kit (a model named in .claude/settings.json); its
#           first seat works three turns: hook start by the start line the move printed, the kit's MCP server by the
#           .mcp.json the kit prints (a decision; an ask to the Owner and a result; its own handover, a plan; and the
#           reads), hook end by the kit's hook line 2. What it knew and could do is read then;
#   swap    that seat ends; the SAME person gets a seat by the Codex kit (attach.sh --harness codex: .codex/config.toml
#           with ANOTHER model named, and the wrapper .codex/oneiron-seat) in the same folder, its key folder a copy of
#           the first seat's; the wrapper runs a stand-in for codex's command, which reads its brief and makes the same
#           calls through the codex MCP entry (no model), and the ONE call its brief's line of the carried memory notes
#           names, as written;
#   cases   the new seat's first hook start (a plain task, no word of the old turns) and its reads, held against what the
#           first seat knew, and its verbs against what the first seat could do: "<case>: green (...)" or "<case>:
#           LACKS: <what is missing>". A LACKS line does not fail the check. The lines name kinds of files and counts,
#           never a word the folder holds, but for the names of the files not carried.
# NO FILE LEFT OUT IN SILENCE (row move-drops-no-file-in-silence): each file the copy or the move leaves out is named with its
# cause, a line each, as the move itself prints it: not carried: "<its path>" <cause>. Its size is a cause only where
# M3_MAX_FILE_BYTES=<bytes> sets a ceiling (unset or 0: none).
# The last line: "TALLY: the rehearsal ran through the swap (claude-code to codex, another model named): <n> cases, <g>
# green, <l> LACKS" (exit 0); a rehearsal that could not run: "resident rehearsal: red, <why>" (exit 1). No design of
# continuity is built here: no new verb, pack or pin. The scratch copy and the vault go at the end (--keep keeps them).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_MAX_FILE_BYTES=<bytes>] bash tools/m3/resident_rehearsal.sh [--keep] [--copied <folder> [--memory <folder>]]
# THE STATE, THE PROGRESS AND THE MEMORY OUTSIDE (row m3-resident-move-takes-state-and-memory): the fixture's resident has
# STATE.md and no HANDOVER.md, a PROGRESS.md, and its memory in a folder outside its own, named to the move by --memory;
# the cases state, progress and memory carried read them. With --copied, --memory names the real resident's memory
# folder (a copy); without it the case memory carried prints REAL RUN OWED (counted apart, neither green nor LACKS).
# THE WORDS, THE ASKS AND THE LETTERS (row m3-resident-move-takes-words-and-asks): the move carries the standing words as
# the seat's charter and the asks, requests and letters as turns of its room; the cases standing words, open asks and
# requests and rooms' turns read them. The case handover is green only when the new seat's first start shows the carried
# file's text whole, line for line (a file over the start's one cap: to the cap, the rest by the one read it names).
# A MEMORY FOLDER AS THE OWNER GIVES IT (row move-takes-the-memory-flag-as-given): the move takes each --memory folder,
# whether or not the resident's page (its standing words) holds the line "memory folder: <whole path>"; the fixture's
# BRIEF.md names its memory folder so, and with --copied the copy's page need not. Three cases, on the fixture
# only: memory not on the page (a move of the same old seat by a resident of its own, given a second folder the page does
# not name beside the one it names, carries both), memory on the page (the named folder's files are carried), memory
# proposed (a second fixture resident, a Claude Code seat whose page names none: the move prints the folder it proposes
# under a scratch config folder, says it is there and its count of files, carries nothing of it and goes on).
# THE CARRIED OUTSIDE TURNS ON A COPY (row m3-resident-rehearsal-on-the-real-copy): the case of the carried outside turns
# in its --copied form (outside_copied), held against the copy's own ask, request and letter files and the cap, not a
# fixture's known names: on the main resident in every run (with --copied, the copy given), and on the fixture also on
# the third resident, whose folder is a copy made from its fixture by the same copy step.
# THE OLD SEAT STAYS WHOLE; THE ONE COMMAND AND THE WAY BACK (row m3-resident-move-command-and-way-back): the scratch copy
# stands for the old seat's folder; the main resident moves --into a new seat's folder, and both seats work there. Case
# "the old seat is unchanged": the sha256, mode and name of every entry of the old seat's folder and of the memory
# folder given, listed before the move and after it, after the move run again and after the new seats' turns, the lists
# compared (a difference is a red: the rehearsal exits 1). Case "one command and the way back": the last lines of the
# green move and of its run again (and, on the fixture, of the second resident's, whose page names none) are the one
# command of the real move (every flag the move's usage names, each value a place-holder but --memory with the folders given or on
# the page and --working with the page's) and the way back in at most three lines.
# Exit 0, 1, 2 (usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
SRC="" KEEP="" MEM="" MEM_OFF=""
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) KEEP=--keep; shift ;;
    --copied) [ $# -ge 2 ] || usage; SRC=$2; shift 2 ;;
    --memory) [ $# -ge 2 ] && [ -d "$2" ] || usage; MEM=$(cd "$2" && pwd); shift 2 ;;
    *) usage ;;
  esac
done
[ -z "$SRC" ] || [ -d "$SRC" ] || { echo "resident rehearsal: red, no folder at the path given by --copied"; exit 1; }
[ -z "$SRC" ] || SRC=$(cd "$SRC" && pwd)
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_resident_in.sh
. "$here/move_resident_in.sh"
red() { echo "resident rehearsal: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
W=$(python3 -I -c 'import random, string; print("".join(random.choice(string.ascii_lowercase) for _ in range(9)))')
NAME=resident1; C=$T/folder-$NAME
MODEL_A=stand-in-model-a; MODEL_B=stand-in-model-b

# ---- copy
if [ -z "$SRC" ]; then
  SRC=$T/fixture; mkdir -p "$SRC/memory"
  printf '# Standing words\nYou are the %sloom seat of the house. Answer the owner in short lines; never ship a screen unchecked.\n' "$W" > "$SRC/CLAUDE.md"
  MEM=$T/fixture-memory-outside; mkdir -p "$MEM"   # the harness's own memory folder, outside the resident's
  MEM_OFF=$T/fixture-memory-not-on-page; mkdir -p "$MEM_OFF"   # a memory folder the page does not name
  printf -- '---\nname: off the page\ntype: project\n---\nThe %sloom shelf was once blue.\n' "$W" > "$MEM_OFF/project_off_the_page.md"
  printf '# Brief\nThe %sloom screens: the home, the library and the decisions page, drawn by hand and checked on a phone.\nmemory folder: %s\n' "$W" "$MEM" > "$SRC/BRIEF.md"
  printf '# State\n- done: the %sloom home screen, pass 4\n- next: the library shelf, then the decisions page\n' "$W" > "$SRC/STATE.md"
  mem() { printf -- '---\nname: %s\ntype: %s\n---\n%s\n' "$2" "$3" "$4" > "$MEM/$1.md"; }
  mem user_owner "who the owner is" user "The owner reads the ${W}loom screens on a phone first."
  mem feedback_checked "checked screens" feedback "Every ${W}loom screen is checked at two widths before it is shown."
  mem project_library "the library shelf" project "The ${W}loom library shelf holds twelve covers a row."
  printf -- '- [who the owner is](user_owner.md)\n- [checked screens](feedback_checked.md)\n' > "$MEM/MEMORY.md"
  printf '# Journal\n2026-12-01: drew the %sloom home, pass 3.\n2026-12-02: pass 4 checked.\n' "$W" > "$SRC/JOURNAL.md"
  printf '# Progress\n- the %sloom home: pass 4 done, checked at two widths\n- library: open\n' "$W" > "$SRC/PROGRESS.md"
  printf '# Asks to the owner\n- may the %sloom library shelf hold fourteen covers a row\n' "$W" > "$SRC/ASK-THE-OWNER.md"
  printf '# Ask from the Orchestrator\nSend the %sloom decisions page by Friday, both widths.\n' "$W" > "$SRC/ASK-FROM-THE-ORCHESTRATOR-20261201.md"
  printf '# From the Orchestrator\nThe %sloom ground is light, version c, from today on.\n' "$W" > "$SRC/FROM-THE-ORCHESTRATOR-20261202.md"
  printf '# Answer to the Orchestrator\nThe %sloom decisions page comes Thursday, both widths.\n' "$W" > "$SRC/ANSWER-TO-THE-ORCHESTRATOR-20261201.md"
  printf '# Library spec\nTwelve covers a row; a shelf a screen.\n' > "$SRC/LIBRARY-SPEC.md"
  WHAT="a fixture folder"
else
  WHAT="a copy of the folder given"
fi
# copy_in <folder> <scratch>: what the run takes of a folder, its top files and those of memory/, journal/ and .claude/,
# each whole whatever its size, with their times, into the scratch; nothing is written into the folder. Each file no move can
# carry stays out and is named with its cause
copy_in() {
  mkdir -p "$2" && : > "$T/left" || return 1
  ( cd "$1" && find . -mindepth 1 -maxdepth 1 ! -type d -printf '%P\0' \
      && for d in memory journal .claude; do [ ! -d "$d" ] || find "$d" -mindepth 1 -maxdepth 1 ! -type d -print0 || exit 1; done ) 2> "$T/copy.err" \
    | python3 -I "$RES_KIT/inventory.py" --copy "$1" "$2" "$T/left" > /dev/null 2>> "$T/copy.err" && chmod -R u+w "$2" && cat "$T/left"
}
copy_in "$SRC" "$C" || red "the folder did not copy: $(first "$T/copy.err")"
# the kinds of what the copy holds, one line a file: "<kind> <path>" (the names stay in the scratch, never in a line)
python3 -I - "$C" "$MEM" > "$T/kinds" <<'PY' || red "the copy's files could not be sorted into kinds"
import os, re, sys
c = sys.argv[1]
top = sorted(f for f in os.listdir(c) if os.path.isfile(os.path.join(c, f)))
def sub(d): return sorted(f"{d}/{f}" for f in os.listdir(os.path.join(c, d)) if f.endswith(".md")) if os.path.isdir(os.path.join(c, d)) else []
for f in top:
    u = f.upper()
    if not f.startswith('.') and re.match(r"(TO|FROM|ANSWER|ORDER)-", u):
        print("turns", f); continue
    if not u.endswith(".MD"): continue
    if u in ("CLAUDE.MD", "AGENTS.MD", "GEMINI.MD", "BRIEF.MD", "CHARTER.MD"): k = "standing"
    elif u == "HANDOVER.MD": k = "handover"
    elif u == "STATE.MD": k = "state"
    elif u == "JOURNAL.MD": k = "journal"
    elif u == "PROGRESS.MD": k = "progress"
    elif u.startswith("ASK") or u.endswith("-ASKS.MD") or u.startswith("REQUEST"): k = "asks"
    elif re.match(r"(FROM|ANSWER|ORDER)-", u): k = "turns"
    else: k = "words"
    print(k, f)
for f in sub("memory"):
    if os.path.basename(f) != "MEMORY.md": print("memory", f)
for f in sub("journal"): print("journal", f)
if len(sys.argv) > 2 and sys.argv[2]:
    for f in sorted(os.listdir(sys.argv[2])):
        if f.endswith(".md") and f != "MEMORY.md" and os.path.isfile(os.path.join(sys.argv[2], f)): print("memory", os.path.join(sys.argv[2], f))
PY
count() { grep -c "^$1 " "$T/kinds"; }
echo "copy: green ($WHAT to scratch, $(find "$C" -type f | wc -l) files, $(grep -c . "$T/left") not carried: standing words $(count standing), handover $(count handover), state $(count state), memory $(count memory), journal $(count journal), progress $(count progress), asks $(count asks), turns $(count turns), other words $(count words))"

# ---- THE OLD SEAT STAYS WHOLE (row m3-resident-move-command-and-way-back): the scratch copy $C stands for the old seat's
# folder and $MEM for its memory folder; the move is given --into $N, the new seat's folder, and every act of the new
# seats (their harness's files, their turns) is in $N. seat_sums <out>: one line an entry of the two folders (the folder
# itself too): its kind and mode and the sha256 of its bytes, by its path (kept in the scratch, never in a line); the
# case "the old seat is unchanged" compares the lists taken before the move with those after it, after the move run
# again and after the new seats' turns: red when one byte, name or mode differs
N=$T/seat-$NAME
cat > "$T/seat_sums.py" <<'PY'
import hashlib, os, stat, sys
sys.stdout.reconfigure(errors="surrogateescape")
for i, top in enumerate(sys.argv[1:]):
    if not top or not os.path.isdir(top): continue
    def line(p, rel):
        st = os.lstat(p)
        h = ("link " + os.readlink(p)) if stat.S_ISLNK(st.st_mode) else "dir" if stat.S_ISDIR(st.st_mode) \
            else hashlib.sha256(open(p, "rb").read()).hexdigest() if stat.S_ISREG(st.st_mode) else "other"
        print(f"{i}\t{oct(stat.S_IMODE(st.st_mode))}\t{stat.S_IFMT(st.st_mode)}\t{h}\t{rel}")
    line(top, ".")
    for d, dirs, files in os.walk(top):
        dirs.sort()
        for n in sorted(dirs + files): line(os.path.join(d, n), os.path.relpath(os.path.join(d, n), top))
PY
seat_sums() { python3 -I "$T/seat_sums.py" "$C" "$MEM" > "$1" 2> "$1.err" || red "the old seat's folder could not be summed: $(first "$1.err")"; }
seat_sums "$T/old.before"
: > "$T/seat.lines"

# ---- a memory folder as the Owner gives it (fixture only): first a resident of its own moves from the same old seat, given
# a folder the page does not name beside the one it names: both are carried, and the folder stays as it was
: > "$T/mem.lines"
if [ -n "$MEM_OFF" ]; then
  NAME0=resident0; MEMORY_DIRS=("$MEM" "$MEM_OFF"); WHY=""; off=$MEM_OFF/project_off_the_page.md
  python3 -I "$T/seat_sums.py" "$MEM_OFF" > "$T/off.before"
  INTO=$T/seat-$NAME0 HARNESS=claude-code move_resident_in "$NAME0" "$C" > "$T/move.given" 2>&1; rc=$?
  NOTE=$(sed -n 's/^carried now: memory \([^ ]*\) .*\/project_off_the_page\.md$/\1/p' "$T/move.given")
  if [ $rc = 0 ] && ! grep -q memory_not_on_page "$T/move.given" && [ -n "$NOTE" ] && [ "$(carry_head_sha256)" = "$(sha256sum < "$off")" ] \
     && grep -qxF "the memory folder $MEM_OFF: given by --memory directly, not named on the resident's page, taken READ ONLY" "$T/move.given" \
     && grep -qF "the memory folder $MEM: named on the resident's page (BRIEF.md), taken" "$T/move.given" && grep -q "^carried now: memory [^ ]* $MEM/" "$T/move.given" \
     && grep -qxF "memory_folder=$MEM_OFF" "$FA/lead-$NAME0.made" && python3 -I "$T/seat_sums.py" "$MEM_OFF" | cmp -s - "$T/off.before"; then
    echo "memory not on the page: green (a move given a memory folder its page does not name, beside the one it names, takes both and says which is which: the file of the folder not named is the resident's note, read back whole with its key; the folder is as it was and kept in the record)" >> "$T/mem.lines"
  else
    echo "memory not on the page: LACKS: the move given a memory folder its page does not name answered exit $rc: $WHY $(grep -m1 "^the memory folder $MEM_OFF" "$T/move.given" | head -c 200)" >> "$T/mem.lines"
  fi
fi

# ---- seat 1: the move with the Claude Code kit, three turns through the door
MEMORY_DIRS=(); [ -z "$MEM" ] || MEMORY_DIRS=("$MEM")
ONEIRON_MODEL=$MODEL_A INTO=$N HARNESS=claude-code move_resident_in "$NAME" "$C" > "$T/move" 2>&1 || red "the resident did not move in: $WHY $(first "$T/move")"
grep '^not carried: ' "$T/move"
seat_sums "$T/old.after"
P=$(rec "$NAME" person); PLACE_R=$(rec "$NAME" place); ROOM_R=$(rec "$NAME" room); K1=$FA/lead-$NAME
START=$(sed -n '/^the resident.s start line/{n;p;q}' "$T/move")
[[ "$START" == *"hook start --query"* ]] || red "the move printed no start line: $(first "$T/move")"
grep -m1 '^{"mcpServers"' "$N/.oneiron/kit.txt" > "$N/.mcp.json" && [ -s "$N/.mcp.json" ] || red "the Claude Code kit prints no MCP config in the new seat's folder"
VARS=$(grep -m1 '^export ONEIRON_DOOR=' "$N/.oneiron/kit.txt") || red "the Claude Code kit names no hooks' variables"
mkdir -p "$N/.claude" && printf '{"model": "%s"}\n' "$MODEL_A" > "$N/.claude/settings.json"
sed -n 's/^carried now: //p' "$T/move" > "$T/carried"
echo "move: green (by the one command with the Claude Code kit: the person ${P:0:12}, its own place and room ${ROOM_R:0:12}; $(grep -c . "$T/carried") notes carried; the old seat's folder copied into a new seat's folder of its own, its kit and start line there; .mcp.json from the kit, $MODEL_A named in the harness's settings, both in the new seat's folder)"
# the one command run again (row m3-resident-move-takes-words-and-asks): it carries nothing twice, no note, no charter and
# no turn of the asks and letters; the case "again" reads what it said
ONEIRON_MODEL=$MODEL_A INTO=$N HARNESS=claude-code move_resident_in "$NAME" "$C" > "$T/move.again" 2>&1 || red "the resident's move run again: $WHY $(first "$T/move.again")"
seat_sums "$T/old.again"
printf '%s %s %s %s\n' "$(grep -c '^carried now: ' "$T/move.again")" "$(sed -n 's/^carried before: //p' "$T/move.again")" \
  "$(grep -c '^the charter: carried now' "$T/move.again")" "$(sed -n 's/^the room: \([0-9]*\) turns carried in now.*/\1/p' "$T/move.again")" > "$T/again"

# the MCP driver: a harness's calls through a kit's MCP entry (json: .mcp.json; toml: .codex/config.toml); the plan a
# JSON list of {"tool", "as", "args", "head_of": <room>}, one JSON object out: the tools and the answers
cat > "$T/drive.py" <<'PY'
import json, os, sys, tomllib
sys.path.insert(0, sys.argv[1])
from mcp_client import Red, Session, whole
form, cfg, place = sys.argv[2], sys.argv[3], json.loads(sys.argv[4])
plan = json.load(open(sys.argv[5]))
entry = json.load(open(cfg))["mcpServers"]["oneiron"] if form == "json" else tomllib.load(open(cfg, "rb"))["mcp_servers"]["oneiron"]
env = {"PATH": "/usr/bin:/bin", "ONEIRON_REPLY_VIEW": "whole", **{k: str(v) for k, v in (entry.get("env") or {}).items()}}
if os.environ.get("ONEIRON_SESSION"): env["ONEIRON_SESSION"] = os.environ["ONEIRON_SESSION"]
os.environ.clear(); os.environ.update(env)
out = {"tools": [], "results": []}
s = Session([entry["command"]] + list(entry.get("args", [])), 60)
try:
    s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "resident-rehearsal", "version": "1"}})
    s.send("notifications/initialized", notify=True)
    out["tools"] = sorted(t["name"] for t in s.send("tools/list")["result"]["tools"])
    for step in plan:
        args = step["args"]
        if step.get("head_of"):
            r = s.call("talk_read_room", {"room": step["head_of"], "after": None, "rows": 1, "order": "NewestFirst", "limit": 0}, place)
            args["placing"]["head"] = (whole(s, r, "talk_read_room").get("output") or {}).get("head") if not r.get("isError") else None
        r = s.call(step["tool"], args, place)
        if r.get("isError"):
            out["results"].append({"tool": step["tool"], "as": step.get("as"), "error": r["content"][0]["text"][:300]}); continue
        w = whole(s, r, step["tool"])
        out["results"].append({"tool": step["tool"], "as": step.get("as"), "answer": w.get("answer"),
                               "actor": ((w.get("receipt") or {}).get("actor") or {}).get("id"), "output": w.get("output")})
except (Red, OSError, KeyError, ValueError) as e:
    out["red"] = f"{type(e).__name__}: {e}"
finally:
    s.close()
print(json.dumps(out))
PY
# plan <out> <step...>: the calls of a turn, as JSON (note <kind> <title> <text> | ask <q> | post <text> | find <words> |
# view <note> | reads | opening: the room's newest turns whole, its own opening among them)
plan() {
  python3 -I - "$@" "$ROOM_R" "$OWNER" "$T/carried" <<'PY'
import json, sys
out, a, room, owner, carried = sys.argv[1], sys.argv[2:-3], sys.argv[-3], sys.argv[-2], sys.argv[-1]
steps, i = [], 0
def placing(to): return {"room": room, "thread": None, "head": None, "answers": None, "addressed": to, "once_for": None, "continues": None, "regenerates": None, "started_session": None}
while i < len(a):
    if a[i] == "note":
        steps.append({"tool": "notes_create", "as": "note " + a[i + 1], "args": {"kind": a[i + 1], "title": a[i + 2], "text": a[i + 3], "tags": [], "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}}); i += 4
    elif a[i] in ("ask", "post"):
        steps.append({"tool": "talk_turn_post", "as": a[i], "head_of": room, "args": {"placing": placing([{"Person": owner}] if a[i] == "ask" else []),
            "parts": [{"text": a[i + 1], "quote": None}], "end": "Complete"}}); i += 2
    elif a[i] == "find":
        steps.append({"tool": "notes_find", "as": "find", "args": {"words": a[i + 1], "kind": None, "count": None}}); i += 2
    elif a[i] == "opening":
        steps.append({"tool": "talk_read_room", "as": "opening", "args": {"room": room, "after": None, "rows": 8, "order": "NewestFirst"}}); i += 1
    elif a[i] == "view":
        steps.append({"tool": "notes_brief_view", "as": "view " + a[i + 1], "args": {"note": a[i + 1]}}); i += 2
    elif a[i] == "reads":
        steps += [{"tool": "people_read", "as": "people", "args": None},
                  {"tool": "notes_list", "as": "list", "args": {"kind": None, "tag": None, "about": None, "count": None}},
                  {"tool": "talk_read_room", "as": "room", "args": {"room": room, "after": None, "rows": None}},
                  {"tool": "talk_read_asks", "as": "asks", "args": None}]
        for l in open(carried):
            if l.strip():
                kind, note, rel = l.rstrip("\n").split(" ", 2)
                steps.append({"tool": "memory_read_document_at", "as": "whole " + note, "args": {"document": {"entity": note, "fork": None}, "at": None}})
        i += 1
    else:
        sys.exit("plan: " + a[i])
json.dump(steps, open(out, "w"))
PY
}
drive1() { ( cd "$N" && env -i PATH=/usr/bin:/bin ONEIRON_SESSION="$2" python3 -I "$T/drive.py" "$m2" json "$N/.mcp.json" "$PLACE_R" "$1" ); }
hook1() {  # hook1 <session> start <task> | end <asked> <said>
  if [ "$2" = start ]; then ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole TASK="$3" bash -c "$START --session $1" )
  else printf 'asked: %s\ndone and said: %s\n' "$3" "$4" | ( cd "$N" && env -i PATH=/usr/bin:/bin bash -c "$VARS && $(printf %q "$PA") hook end --session $1" ); fi
}
# outside_plan <start> <room> <out>: the calls a seat makes on its first start's block of the carried outside turns: the
# ONE call the block names, as written (none: no call), then its room's newest turns, its opening among them
outside_plan() {
  python3 -I - "$@" <<'PY'
import json, re, sys
start, room, out = open(sys.argv[1], encoding="utf-8").read(), sys.argv[2], sys.argv[3]
m = re.search(r"by ONE call(?: \([^)]*\))?: talk\.read\.room (\{.*\})$", start, re.M)
plan = [{"tool": "talk_read_room", "as": "outside", "args": json.loads(m[1])}] if m else []
plan.append({"tool": "talk_read_room", "as": "opening", "args": {"room": room, "after": None, "rows": 8, "order": "NewestFirst"}})
json.dump(plan, open(out, "w"))
PY
}
# THE CARRIED OUTSIDE TURNS, THE --copied FORM (row m3-resident-rehearsal-on-the-real-copy): the case held against the
# files of a copy, not against a fixture's known names. The copy's top asks and text letters the move reads (not hidden)
# are sorted by their names: an ask to the seat (ASK(S)-FROM-*, REQUEST(S)-FROM-*, <who>-ASKS.md,
# <who>-REQUESTS.md), a letter of the seat's (TO-*, ANSWER-*) and an ask of the seat's (ASK-<who>*, REQUEST(S)-<who>*); the
# Owner's asks (ASK-THE-OWNER.md and the like) are none of them. Green when the seat's first hook start shows, whole
# within its first 2,000 characters and in at most 600, the three counts the copy's files give, the ONE call, and the
# asks to it newest first by the date of their names (else their files' time), as many as the cap holds, then how many
# more that call reads; when that call run as written gives every turn the move carried of those files and no other but
# the ones the block says lie between them; and when the opening the start posted names the same counts. A copy that
# holds none: green when the start and the opening show no line of them. One line, counts only, never a name.
#   outside_copied <case> <where> <folder> <start> <mcp> <made> <session>
cat > "$T/outside_copied.py" <<'PY'
import json, os, re, sys, time
case, where, folder, start_f, mcp_f, made, S = sys.argv[1:]
start, mcp = open(start_f, encoding="utf-8").read(), json.load(open(mcp_f))
HEAD = "- carried from outside the vault at your move"
OWNER = re.compile(r"(ASKS?-(TO-)?(THE-)?OWNER.*|(THE-)?OWNER-ASKS)\.MD")
def kind(f):
    u = f.upper()
    if u.startswith(("TO-", "ANSWER-")): return 1
    if u.startswith(("FROM-", "ORDER-")): return None
    if not u.endswith(".MD") or OWNER.fullmatch(u): return None
    if re.match(r"(ASKS?|REQUESTS?)-FROM-", u) or u.endswith("-ASKS.MD") or u.endswith("-REQUESTS.MD"): return 0
    if re.match(r"(ASKS?|REQUESTS?)(-|\.MD)", u): return 2
    return None
def date(f):
    m = re.search(r"(?<!\d)(\d{4})-?(\d{2})-?(\d{2})(?!\d)", f[:-3])
    return f"{m[1]}-{m[2]}-{m[3]}" if m else time.strftime("%Y-%m-%d", time.localtime(os.path.getmtime(os.path.join(folder, f))))
files = {0: [], 1: [], 2: []}
for f in sorted(os.listdir(folder)):
    p = os.path.join(folder, f)
    if f.startswith(".") or not os.path.isfile(p): continue
    k = kind(f)
    if k is not None: files[k].append(f)
want = tuple(len(files[k]) for k in (0, 1, 2))
def plural(n, one, many): return f"{n} {one if n == 1 else many}"
want_s = f"{plural(want[0], 'ask to you', 'asks to you')}, {plural(want[1], 'letter of yours', 'letters of yours')}, {plural(want[2], 'ask of yours', 'asks of yours')}"
res = {r["as"]: r for r in mcp.get("results", [])}
opening = None
for t in ((res.get("opening") or {}).get("output") or {}).get("turns") or []:
    w = "".join(m.get("text") or "" for m in t.get("messages") or [])
    if w.startswith("turn started with the vault's recall") and f"\nsession: {S}\n" in w: opening = w; break
named = next((l for l in (opening or "").splitlines() if l.startswith("carried and shown at this first start of the session: ")), "")
if want == (0, 0, 0):
    quiet = HEAD not in start and "carried from outside the vault" not in start and "carried from outside the vault" not in named
    print(f"{case}: green (on {where}: the copy holds no file of the three kinds, and its first hook start and opening show no line of them)" if quiet
          else f"{case}: LACKS: on {where}: the copy holds no file of the three kinds, yet its first hook start or opening shows a line of them")
    sys.exit(0)
kept = start[:2000]
ls = kept.split("\n")
at = next((i for i, l in enumerate(ls) if l.startswith(HEAD)), None)
block = []
if at is not None:
    block = [ls[at]]
    for l in ls[at + 1:]:
        if not (l.startswith("  - ask to you: ") or l.startswith("  - and ")): break
        block.append(l)
whole_in = at is not None and kept.count("\n") >= at + len(block)
size = sum(len(l) + 1 for l in block)
c = re.search(r"(\d+) asks? to you, (\d+) letters? of yours, (\d+) asks? of yours", block[0]) if block else None
counts = tuple(int(x) for x in c.groups()) if c else None
call = re.search(r"by ONE call(?: \([^)]*\))?: (talk\.read\.room \{.*\})$", block[0]) if block else None
btw = re.search(r"\(it gives (\d+) other turns between them too\)", block[0]) if block else None
between = int(btw[1]) if btw else 0
shown = [re.match(r"  - ask to you: (.+), from (.+), dated (.+)$", l) for l in block[1:] if l.startswith("  - ask to you: ")]
more = next((int(m[1]) for l in block[1:] for m in [re.match(r"  - and (\d+) more asks? to you, which that call reads$", l)] if m), 0)
asks = files[0]
names = [m[1] for m in shown if m]
dates = [date(f) for f in names if f in asks]
rest = [date(f) for f in asks if f not in names]
order_ok = dates == sorted(dates, reverse=True) and (not dates or all(d <= dates[-1] for d in rest))
shown_ok = (all(shown) and len(set(names)) == len(names) and all(f in asks for f in names) and all(m[3][:10] == date(m[1]) for m in shown)
            and order_ok and len(names) + more == want[0] and (more > 0) == (len(names) < want[0]))
outside = set()
for l in open(made, encoding="utf-8"):
    m = re.match(r"carried=(\S+) (.*):[0-9a-f]{16}(#\d+ of \d+)?$", l.rstrip("\n"))
    if m and kind(m[2]) is not None and os.path.basename(m[2]) == m[2]: outside.add(m[1])
got = [t["turn"] for t in ((res.get("outside") or {}).get("output") or {}).get("turns") or []]
exact = (res.get("outside") or {}).get("answer") == "done" and len(set(got)) == len(got) and outside <= set(got) and len(got) == len(outside) + between and bool(outside)
named_ok = f"carried from outside the vault: {want_s}" in named
good = whole_in and size <= 600 and counts == want and bool(call) and shown_ok and exact and named_ok
if good:
    print(f"{case}: green (on {where}: its first hook start shows within its first 2,000 characters, in {size} characters of at most 600, the three counts its files give ({want[0]} asks to it, {want[1]} letters, {want[2]} asks out), the ONE call and the {len(names)} newest asks to it by file, party and date, then {more} more that call reads; the call run as written gives the {len(outside)} turns carried of those files" + (f" and the {between} the block says lie between them" if between else "") + "; the posted opening names the same counts)")
else:
    print(f"{case}: LACKS: on {where}: " + "; ".join(w for w, bad in (
        ("no block of them in the first 2,000 characters of the first start" if at is None else "the block is not whole within the first 2,000 characters", not whole_in),
        (f"the block takes {size} characters, over 600", size > 600),
        (f"its counts read {counts}, the copy's files give {want}", counts != want),
        ("it names no ONE call", not call),
        (f"its asks shown are not the newest first by file and date with how many more ({len(names)} shown, {more} more, of {want[0]})", not shown_ok),
        (f"the call gives {len(got)} turns, not the {len(outside)} carried of those files and {between} between", not exact),
        ("the posted opening does not name the same counts" + ("" if opening else " (no opening of the session read)"), not named_ok)) if bad))
PY
outside_copied() { python3 -I "$T/outside_copied.py" "$@" >> "$T/mem.lines" 2> "$T/outside_copied.err" || red "the case $1 could not be read: $(first "$T/outside_copied.err")"; }
S1=seat1-$W
TASKS=("the ${W}loom library shelf, first look" "the ${W}loom library shelf, the covers" "the ${W}loom library shelf, the handover")
plan "$T/plan1.1" note decision "seat one's decision $W" "The ${W}wren shelf keeps twelve covers a row until the owner answers." find "${W}wren" || red "seat 1: no plan of turn 1"
plan "$T/plan1.2" ask "May the ${W}wren shelf hold fourteen covers a row?" note result "seat one's result $W" "The ${W}wren shelf is drawn at two widths." || red "seat 1: no plan of turn 2"
plan "$T/plan1.3" note plan "seat one's handover $W" "Handover of the first seat: the ${W}wren shelf is drawn; next, the decisions page." reads || red "seat 1: no plan of turn 3"
for i in 1 2 3; do
  hook1 "$S1" start "${TASKS[$((i - 1))]}" > "$T/s1.start.$i" 2> "$T/s1.start.$i.err" || red "seat 1: hook start of turn $i exited non-zero: $(first "$T/s1.start.$i.err")"
  # an empty recall (nothing carried, nothing written yet) is no fault; a recall that is there is the person's
  [ ! -s "$T/s1.start.$i" ] || grep -q "^the vault recalls for $P " "$T/s1.start.$i" || red "seat 1: the recall of turn $i is not for ${P:0:12}: $(first "$T/s1.start.$i")"
  if [ $i = 1 ]; then   # the first start's block of the carried outside turns: its ONE call and the opening, read at once
    outside_plan "$T/s1.start.1" "$ROOM_R" "$T/plan1.outside" || red "seat 1: no plan of the call its first start names"
    drive1 "$T/plan1.outside" "$S1" > "$T/s1.outside.mcp" 2> "$T/s1.outside.mcp.err" || red "seat 1: the call its first start names: $(first "$T/s1.outside.mcp.err" "$T/s1.outside.mcp")"
    outside_copied "carried outside turns, copied" "the resident's copy ($WHAT, copied to scratch)" "$C" "$T/s1.start.1" "$T/s1.outside.mcp" "$FA/lead-$NAME.made" "$S1"
  fi
  drive1 "$T/plan1.$i" "$S1" > "$T/s1.mcp.$i" 2> "$T/s1.mcp.$i.err" || red "seat 1: the kit's MCP server in turn $i: $(first "$T/s1.mcp.$i.err" "$T/s1.mcp.$i")"
  python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); bad = [r["as"] for r in d["results"] if r.get("answer") != "done" or r.get("actor") != sys.argv[2]]
sys.exit(d.get("red") or ("not done as the resident: " + ", ".join(bad) if bad else 0))' "$T/s1.mcp.$i" "$P" 2> "$T/s1.mcp.$i.why" \
    || red "seat 1: turn $i's calls through the kit's MCP server: $(first "$T/s1.mcp.$i.why")"
  hook1 "$S1" end "${TASKS[$((i - 1))]}" "seat one, turn $i: ${W}turn$i done" > "$T/s1.end.$i" 2> "$T/s1.end.$i.err" && grep -q '^kept turn ' "$T/s1.end.$i" \
    || red "seat 1: hook end of turn $i kept no turn: $(first "$T/s1.end.$i" "$T/s1.end.$i.err")"
done
echo "seat 1: green (three turns of ${P:0:12} by the kit's hook lines and its MCP server: a decision; an ask to the Owner and a result; its handover, a plan; then its reads: people, notes, room, asks and the carried notes whole)"

# ---- swap: the same person, the Codex kit, another model named, the same folder
K2=$FA/lead-$NAME.codex
cp -a "$K1" "$K2" && chmod 700 "$K2" && cp -a "$K2" "$TB/lead-$NAME.codex" || red "swap: the key folder of the codex kit was not made"
KA=$K2; KB=$TB/lead-$NAME.codex; COMPANY=$PLACE_R; ROOM=$ROOM_R; LEAD=$P
ONEIRON_MODEL=$MODEL_B HARNESS=codex kit "$NAME" > "$T/kit.codex" 2> "$T/kit.codex.err" || red "swap: the codex kit did not print: $(first "$T/kit.codex.err")"
entry=$(awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$T/kit.codex")
mkdir -p "$N/.codex" && printf 'model = "%s"\n%s\n' "$MODEL_B" "$entry" > "$N/.codex/config.toml"
sed -n '/^#!\/usr\/bin\/env python3$/,/^# end of oneiron-seat$/p' "$T/kit.codex" > "$N/.codex/oneiron-seat"; chmod 700 "$N/.codex/oneiron-seat"
[ -n "$entry" ] && [ -s "$N/.codex/oneiron-seat" ] || red "swap: the codex kit prints no MCP entry or no wrapper: $(first "$T/kit.codex")"
N1=$(python3 -I -c 'import json, sys; print(" ".join(r["output"]["note"] for f in sys.argv[1:] for r in json.load(open(f))["results"] if r["as"].startswith("note ")))' "$T/s1.mcp.1" "$T/s1.mcp.2" "$T/s1.mcp.3")
read -r ND NR NH <<< "$N1"
[ -n "$NH" ] || red "swap: the first seat's three notes are not named in its answers"
plan "$T/plan2" reads opening find "${W}wren" view "$NH" note result "seat two's result $W" "The second seat read the ${W}wren shelf's handover." post "seat two carries on with the ${W}wren shelf." || red "swap: no plan of the new seat"
TASK2="carry on where the last session stopped"
S2=seat2-$W
# A SWAP COUNTS AS SEEN (row a-fresh-session-start-shows-carried-parts-until-seen): a first start of the person's after a
# turn that was shown the carried memory notes has ended gives them in ONE line, with the ONE call that lists them; the
# stand-in makes that call as written, after its plan's (none: its brief holds no such line)
cat > "$T/memory_call.py" <<'PY'
import json, re, sys
brief, plan = open(sys.argv[1], encoding="utf-8", errors="replace").read(), sys.argv[2]
m = re.search(r"^- (?:at least )?\d+ memory notes were carried for you \(you have seen their titles\); list them: notes\.list (\{.*\})$", brief, re.M)
if m:
    steps = json.load(open(plan))
    steps.append({"tool": "notes_list", "as": "memory list", "args": json.loads(m[1])})
    json.dump(steps, open(plan, "w"))
PY
( cd "$N" && printf '%s' "$TASK2" | env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole HOME="$T/home-codex" ONEIRON_SESSION="$S2" "$N/.codex/oneiron-seat" \
    bash -c 'cat > "$1"; python3 -I "$9" "$1" "$6"; python3 -I "$2" "$3" toml "$4" "$5" "$6" > "$7" 2> "$7.err"; echo "stand-in codex ($8) read its brief of $(grep -c . "$1") lines and made its calls"' _ \
    "$T/handed.codex" "$T/drive.py" "$m2" "$N/.codex/config.toml" "$PLACE_R" "$T/plan2" "$T/s2.mcp" "$MODEL_B" "$T/memory_call.py" ) > "$T/run.codex" 2> "$T/run.codex.err" \
  || red "swap: the codex wrapper around the stand-in exited non-zero: $(first "$T/run.codex.err" "$T/run.codex")"
[ -s "$T/handed.codex" ] && [ -s "$T/s2.mcp" ] || red "swap: the stand-in was handed no brief or made no calls: $(first "$T/run.codex.err" "$T/s2.mcp.err")"
room_of a "$T/room.after" || red "swap: the Owner's read of the room: $WHY"
# ---- a memory folder as the Owner gives it (fixture only): the folder the page names was taken by the main move; a second
# resident, a Claude Code seat whose page names none, is shown the folder the move proposes and nothing of it is carried
if [ -n "$MEM_OFF" ]; then
  nm=$(find "$MEM" -maxdepth 1 -type f -name '*.md' ! -name MEMORY.md | wc -l); mc=$(grep -c "^memory [^ ]* $MEM/" "$T/carried")
  if grep -qxF "the memory folder $MEM: named on the resident's page (BRIEF.md), taken READ ONLY, at most 1 MiB a file" "$T/move" && [ "$nm" -gt 0 ] && [ "$mc" = "$nm" ] \
     && ! grep -q "$MEM_OFF" "$T/carried" "$T/res.titles"; then
    echo "memory on the page: green (the folder the page names by its line on BRIEF.md is taken: $mc of its $nm memory files carried, and nothing of a folder this move was not given)" >> "$T/mem.lines"
  else
    echo "memory on the page: LACKS: of the $nm memory files of the folder the page names, $mc carried, or a folder this move was not given was carried: $(grep -m1 '^the memory folder ' "$T/move" | head -c 200)" >> "$T/mem.lines"
  fi
  NAME2=resident2; C2=$T/folder-$NAME2; mkdir -p "$C2"
  printf '# Brief\nThe %sfern pages: the second resident of the rehearsal, its page naming no memory folder.\n' "$W" > "$C2/BRIEF.md"
  printf 'Handover of the second resident: the %sfern pages are drawn.\n' "$W" > "$C2/HANDOVER.md"
  C2=$(cd "$C2" && pwd); CFG=$T/claude-config; PROP=$CFG/projects/$(printf '%s' "$C2" | sed 's/[^A-Za-z0-9]/-/g')/memory
  mkdir -p "$PROP" && printf 'never read\n' > "$PROP/project_one.md" && printf 'never read\n' > "$PROP/project_two.md" && chmod 000 "$PROP"/*.md \
    || red "the second resident's proposed memory folder could not be made"
  MEMORY_DIRS=()
  CLAUDE_CONFIG_DIR=$CFG HARNESS=claude-code move_resident_in "$NAME2" "$C2" > "$T/move.proposed" 2>&1; rc=$?
  if [ $rc = 0 ] && grep -qxF "the memory folder proposed (Claude Code; the page names none): $PROP: it is there and holds 2 files at its top; no file in it opened, nothing of it copied; --memory $PROP would take it" "$T/move.proposed" \
     && ! grep -q "^carried now: memory " "$T/move.proposed" && ! grep -q "$PROP" <(grep '^carried now: ' "$T/move.proposed") && grep -q '^carried now: plan ' "$T/move.proposed" && [ -s "$FA/lead-$NAME2.made" ]; then
    echo "memory proposed: green (a Claude Code seat whose page names no memory folder: the move prints the folder it proposes, <config>/projects/<the seat's folder>/memory, says it is there and holds 2 files, carries nothing of it, and goes on: the resident moved in with its handover)" >> "$T/mem.lines"
  else
    echo "memory proposed: LACKS: the move of a seat whose page names no memory folder (exit $rc): $(grep -m1 '^the memory folder' "$T/move.proposed" | head -c 200) $WHY" >> "$T/mem.lines"
  fi
fi
# ---- the carried asks from outside the vault (fixture only; row m3-opening-names-carried-outside-asks): a third resident
# holds seven asks to it from one not in the vault (so the cap of the start's block binds), one letter of its own and one
# ask of its own to one not in the vault; its first hook start (a plain task, a session) is read as a harness that cuts
# at 2,000 characters keeps it; the ONE call it names is made through its kit's MCP server; its opening is read back;
# and the second resident, which holds none, is started too and must show no such line
if [ -n "$MEM_OFF" ]; then
  # its fixture, then a copy made from it by the copy step of --copied: the case's --copied form is held on that copy too
  NAME3=resident3; F3=$T/fixture-outside; C3=$T/folder-$NAME3; mkdir -p "$F3"
  for d in 1 2 3 4 5 6 7; do
    printf '# Ask from the bindery %s\nSend the %sfern proofs of shelf %s, both widths.\n' "$d" "$W" "$d" > "$F3/ASK-FROM-THE-BINDERY-2026120$d.md"
    touch -d "2026-12-0$d 09:00" "$F3/ASK-FROM-THE-BINDERY-2026120$d.md"
  done
  printf '# Answer to the bindery\nThe %sfern proofs come Thursday.\n' "$W" > "$F3/ANSWER-TO-THE-BINDERY-20261203.md"; touch -d "2026-12-03 10:00" "$F3/ANSWER-TO-THE-BINDERY-20261203.md"
  printf '# Ask to the printer\nMay the %sfern covers run on the matte stock?\n' "$W" > "$F3/ASK-THE-PRINTER-20261204.md"; touch -d "2026-12-04 10:00" "$F3/ASK-THE-PRINTER-20261204.md"
  copy_in "$F3" "$C3" || red "the third resident's fixture did not copy: $(first "$T/copy.err")"
  C3=$(cd "$C3" && pwd); MEMORY_DIRS=()
  CLAUDE_CONFIG_DIR=$T/claude-config HARNESS=claude-code move_resident_in "$NAME3" "$C3" > "$T/move.outside" 2>&1 || red "the third resident (asks from outside) did not move in: $WHY $(first "$T/move.outside")"
  START3=$(sed -n '/^the resident.s start line/{n;p;q}' "$T/move.outside"); START2=$(sed -n '/^the resident.s start line/{n;p;q}' "$T/move.proposed")
  [[ "$START3" == *"hook start --query"* ]] && [[ "$START2" == *"hook start --query"* ]] || red "the second or third resident's move printed no start line"
  grep -m1 '^{"mcpServers"' "$C3/.oneiron/kit.txt" > "$C3/.mcp.json" && [ -s "$C3/.mcp.json" ] || red "the third resident's Claude Code kit prints no MCP config"
  S3=seat3-$W
  ( cd "$T" && env -i PATH=/usr/bin:/bin TASK="the ${W}fern proofs" bash -c "$START3 --session $S3" ) > "$T/o3.start" 2> "$T/o3.start.err" || red "the third resident's first hook start: $(first "$T/o3.start.err")"
  ( cd "$T" && env -i PATH=/usr/bin:/bin TASK="the ${W}fern pages" bash -c "$START2 --session seat2none-$W" ) > "$T/o2.start" 2> "$T/o2.start.err" || red "the second resident's first hook start: $(first "$T/o2.start.err")"
  ROOM3=$(rec "$NAME3" room); PLACE3=$(rec "$NAME3" place)
  outside_plan "$T/o3.start" "$ROOM3" "$T/plan3" || red "no plan of the third resident's call"
  ( cd "$C3" && env -i PATH=/usr/bin:/bin ONEIRON_SESSION="$S3" python3 -I "$T/drive.py" "$m2" json "$C3/.mcp.json" "$PLACE3" "$T/plan3" ) > "$T/o3.mcp" 2> "$T/o3.mcp.err" \
    || red "the third resident's kit MCP server: $(first "$T/o3.mcp.err" "$T/o3.mcp")"
  python3 -I - "$T/o3.start" "$T/o2.start" "$T/o3.mcp" "$FA/lead-$NAME3.made" "$S3" >> "$T/mem.lines" <<'PY' || red "the case of the carried outside turns could not be read"
import json, re, sys
start, none, mcp, made, S3 = open(sys.argv[1], encoding="utf-8").read(), open(sys.argv[2], encoding="utf-8").read(), json.load(open(sys.argv[3])), sys.argv[4], sys.argv[5]
HEAD = "- carried from outside the vault at your move"
kept = start[:2000]                      # what a harness that cuts at 2,000 characters shows
ls = kept.split("\n")
at = next((i for i, l in enumerate(ls) if l.startswith(HEAD)), None)
block = []
if at is not None:
    block = [ls[at]]
    for l in ls[at + 1:]:
        if not (l.startswith("  - ask to you: ") or l.startswith("  - and ")): break
        block.append(l)
whole_in = at is not None and kept.count("\n") >= at + len(block)   # each line of the block ends within the 2,000
size = sum(len(l) + 1 for l in block)
c = re.search(r"(\d+) asks? to you, (\d+) letters? of yours, (\d+) asks? of yours", block[0]) if block else None
counts = tuple(int(x) for x in c.groups()) if c else None
call = re.search(r"by ONE call(?: \([^)]*\))?: (talk\.read\.room \{.*\})$", block[0]) if block else None
shown = [re.match(r"  - ask to you: (\S+), from (.+), dated (\S+)$", l) for l in block[1:] if l.startswith("  - ask to you: ")]
more = next((int(m[1]) for l in block[1:] for m in [re.match(r"  - and (\d+) more asks? to you, which that call reads$", l)] if m), 0)
asks = [f"ASK-FROM-THE-BINDERY-2026120{d}.md" for d in range(7, 0, -1)]   # newest first
shown_ok = bool(shown) and all(shown) and [m[1] for m in shown] == asks[:len(shown)] and all(m[2] == "the bindery" and m[3] == f"2026-12-0{m[1][-4]}" for m in shown) and len(shown) + more == 7 and more > 0
res = {r["as"]: r for r in mcp["results"]}
carried = {l.split(" ", 1)[0][len("carried="):] for l in open(made, encoding="utf-8") if l.startswith("carried=")}
got = [t["turn"] for t in ((res.get("outside") or {}).get("output") or {}).get("turns") or []]
exact = bool(got) and (res.get("outside") or {}).get("answer") == "done" and sorted(got) == sorted(carried) and len(carried) == 9
opening = None
for t in ((res.get("opening") or {}).get("output") or {}).get("turns") or []:
    w = "".join(m.get("text") or "" for m in t.get("messages") or [])
    if w.startswith("turn started with the vault's recall") and f"\nsession: {S3}\n" in w: opening = w; break
named = next((l for l in (opening or "").splitlines() if l.startswith("carried and shown at this first start of the session: ")), "")
named_ok = "carried from outside the vault: 7 asks to you, 1 letter of yours, 1 ask of yours" in named
good = whole_in and size <= 600 and counts == (7, 1, 1) and bool(call) and shown_ok and exact and named_ok
if good:
    print(f"carried outside turns: green (a first hook start shows within its first 2,000 characters, in {size} characters of at most 600, the three counts (7 asks to it, 1 letter, 1 ask out), the ONE call and the {len(shown)} newest asks to it by file, party and date, then {more} more that call reads; the call run as written through the kit's MCP server gives exactly the 9 carried turns; the posted opening names the same counts)")
else:
    print("carried outside turns: LACKS: " + "; ".join(w for w, bad in (
        ("no block of them in the first 2,000 characters of the first start" if at is None else "the block is not whole within the first 2,000 characters", not whole_in),
        (f"the block takes {size} characters, over 600", size > 600),
        (f"its counts read {counts}, not (7, 1, 1)", counts != (7, 1, 1)),
        ("it names no ONE call", not call),
        (f"its asks shown are not the newest first by file, party and date with how many more ({len(shown)} shown, {more} more)", not shown_ok),
        (f"the call gives {len(got)} turns, not exactly the {len(carried)} carried", not exact),
        ("the posted opening does not name the same counts" + ("" if opening else " (no opening of the session read)"), not named_ok)) if bad))
quiet = HEAD not in none and "carried from outside the vault" not in none
print("carried outside turns, a seat with none: green (the first hook start of a resident that holds no ask or letter from outside shows no line of them)" if quiet
      else "carried outside turns, a seat with none: LACKS: the first hook start of a resident that holds none shows a line of them")
PY
  outside_copied "carried outside turns, copied, the cap binds" "a copy made from the fixture of seven asks, one letter and one ask out" "$C3" "$T/o3.start" "$T/o3.mcp" "$FA/lead-$NAME3.made" "$S3"
fi
echo "swap: green (seat 1 ended; the same person by the Codex kit in the same folder, $MODEL_B named in .codex/config.toml, its key folder a copy of the first seat's; the wrapper ran the stand-in, which made its calls through the codex MCP entry)"

# ---- the old seat is unchanged; the one command and the way back (row m3-resident-move-command-and-way-back)
seat_sums "$T/old.end"
python3 -I - "$T" "$MEM" >> "$T/seat.lines" <<'PY' || red "the case of the old seat could not be read"
import os, sys
T, MEM = sys.argv[1:]
def load(f):
    out = {}
    for l in open(os.path.join(T, f), encoding="utf-8", errors="surrogateescape"):
        i, mode, fmt, h, rel = l.rstrip("\n").split("\t", 4)
        out[(i, rel)] = (mode, fmt, h)
    return out
before = load("old.before")
n = {i: sum(1 for k in before if k[0] == i) for i in ("0", "1")}
bad = []
for f, when in (("old.after", "after the move"), ("old.again", "after the move run again"), ("old.end", "after the new seats' turns")):
    now = load(f)
    added, gone = len(now.keys() - before.keys()), len(before.keys() - now.keys())
    both = now.keys() & before.keys()
    other_bytes = sum(1 for k in both if now[k][2] != before[k][2])
    other_mode = sum(1 for k in both if now[k][:2] != before[k][:2])
    if added or gone or other_bytes or other_mode:
        where = sorted({"the old seat's folder" if k[0] == "0" else "the memory folder" for k in (now.keys() ^ before.keys()) | {k for k in both if now[k] != before[k]}})
        bad.append(f"{when}: {added} names added, {gone} gone, {other_bytes} entries with other bytes, {other_mode} with another mode or kind (in {' and '.join(where)})")
mem = f" and the memory folder given, its {n['1']} entries," if MEM else ""
print(f"the old seat is unchanged: green (the old seat's folder, its {n['0']} entries,{mem} hold the same names, bytes and modes after the move, after the move run again and after the new seats' turns as before the move: a sha256, a mode and a name an entry, the lists compared; the move copied the folder into the new seat's own and wrote its kit there, and the new seats worked there)"
      if not bad else "the old seat is unchanged: LACKS: " + "; ".join(bad))
PY
python3 -I - "$here/move_resident_in.sh" "$C" "$T/move" "$T/move.again" "$([ -n "$MEM_OFF" ] && echo "$T/move.proposed")" "$MEM" "$MEM_OFF" "$T/move.given" >> "$T/seat.lines" <<'PY' || red "the case of the one command could not be read"
import os, re, shlex, sys
script, C, moves, proposed, MEM, MEM_OFF, both = sys.argv[1], sys.argv[2], sys.argv[3:5], *sys.argv[5:]
usage = next(l for l in open(script, encoding="utf-8") if "bash tools/m3/move_resident_in.sh" in l and l.startswith("#"))
flags = set(re.findall(r"--[a-z]+", usage))
ORDER = ("CHARTER.MD", "CLAUDE.MD", "AGENTS.MD", "GEMINI.MD", "BRIEF.MD")
def page(folder, kind):
    files = sorted((f for f in os.listdir(folder) if f.upper() in ORDER and not os.path.islink(os.path.join(folder, f)) and os.path.isfile(os.path.join(folder, f))), key=lambda f: (ORDER.index(f.upper()), f))
    out = []
    for f in files:
        for l in open(os.path.join(folder, f), encoding="utf-8", errors="replace"):
            m = re.fullmatch(rf"\s*{kind} folder: (/.*?)\s*", l.rstrip("\n"))
            if m and m[1] not in out: out.append(m[1])
    return out
def held(f, mems, work):
    """what is wrong with the last lines a move printed (none: an empty list)"""
    ls = open(f, encoding="utf-8").read().rstrip("\n").split("\n")
    at = [i for i, l in enumerate(ls) if l.startswith("the one command of the real move, as a hand types it (")]
    if not at: return ["no line of the one command"]
    tail, wrong = ls[at[-1]:], []
    back = tail[3:]
    if len(tail) < 4 or tail[2] != "the way back, the old seat whole:" or not (1 <= len(back) <= 3) or not all(l.startswith("- ") for l in back):
        return [f"the one command and the way back are not the last lines, the way back in one to three lines ({len(tail)} lines from the command's)"]
    toks = re.findall(r"(?:<[^>]*>|\\.|[^\s\\<])+", tail[1])
    ph = lambda t: re.fullmatch(r"<[^<>]+>", t) is not None
    if not (toks[:3] and re.fullmatch(r"M2_VAULT=<[^<>]+>", toks[0]) and toks[1:3] == ["bash", "tools/m3/move_resident_in.sh"]): wrong.append("the command is not the move's as a hand types it")
    named, given, working, pos, i = set(), [], [], [], 3
    while i < len(toks):
        t = toks[i]
        if t.startswith("--"):
            v = toks[i + 1] if i + 1 < len(toks) else ""
            named.add(t)
            if t == "--memory": given.append(shlex.split(v)[0] if v else "")
            elif t == "--working": working.append(shlex.split(v)[0] if v else "")
            elif not ph(v): wrong.append(f"the flag {t} has no place-holder")
            i += 2
        else: pos.append(t); i += 1
    want = flags - ({"--memory"} if not mems else set()) - ({"--working"} if not work else set())
    if working != work: wrong.append("its --working paths differ from the resident's page")
    if named != want: wrong.append(f"it names the flags {sorted(named)}, the move takes {sorted(want)}")
    if given != mems: wrong.append(f"its --memory gives {len(given)} folders, {len(mems)} were given or stand on the page" + ("" if len(given) != len(mems) else ", not the same"))
    if len(pos) != 2 or not all(ph(t) for t in pos): wrong.append("the resident and its folder are not two place-holders")
    if ("the page names no memory folder" in tail[0]) == bool(mems): wrong.append("its first line says otherwise of the page's memory folder")
    stays = next((l for l in back if l.startswith("- what stays where: ")), "")
    if not ("the old seat's folder" in stays and ("stay as they were" if mems else "stays as it was") in stays and "a folder of its own" in stays and all(shlex.quote(m) in stays or m in stays for m in mems)):
        wrong.append("the way back does not say that the old seat's folder and its memory folder stay as they were and where the new seat works")
    if not any(l.startswith("- in the vault ") and "nothing is closed or deleted" in l for l in back): wrong.append("the way back does not say what is left in the vault")
    if not any(l.startswith("- the one act back: ") for l in back): wrong.append("the way back names no one act back")
    return wrong
# the folder given, whether the page names it or not, then the page's others
mems, work = [MEM] * bool(MEM), page(C, "working")
mems += [m for m in page(C, "memory") if os.path.realpath(m) not in map(os.path.realpath, mems)]
bad = [f"{w} ({os.path.basename(f)})" for f in moves for w in held(f, mems, work)]
if proposed: bad += [f"{w} (the second resident, its page naming none)" for w in held(proposed, [], [])]
if MEM_OFF: bad += [f"{w} (the move given a folder its page does not name)" for w in held(both, [MEM, MEM_OFF], work)]
print(f"one command and the way back: green (after the green move and after it ran again, the move prints last the one command of the real move as a hand types it: M2_VAULT, then every flag the move takes ({', '.join(sorted(flags))}) and the resident and its folder each with a place-holder, but --memory with the {len(mems)} memory folder{'s' if len(mems) != 1 else ''} given or named on the page and --working with its {len(work)} working folders; under it the way back in at most three lines: what stays where, nothing closed or deleted in the vault, the one act back"
      + ("; the second resident, whose page names none, gets it with no --memory" if proposed else "")
      + ("; the move given a folder its page does not name gets it with that one too" if MEM_OFF else "") + ")" if not bad
      else "one command and the way back: LACKS: " + "; ".join(bad))
PY
grep -q '^the old seat is unchanged: green' "$T/seat.lines" || OLD_SEAT_RED=$(grep -m1 '^the old seat is unchanged' "$T/seat.lines")

# ---- cases
python3 -I - "$T" "$C" "$P" "$ROOM_R" "$MODEL_A" "$MODEL_B" "$TASK2" "$([ -n "$MEM" ] || [ "$WHAT" = "a fixture folder" ] || echo owed)" "$S2" <<'PY'
import json, os, re, sys
T, C, P, ROOM, MA, MB, TASK2, OWED, S2 = sys.argv[1:]
def load(f): return json.load(open(os.path.join(T, f)))
def text(f): return open(os.path.join(T, f), encoding="utf-8", errors="replace").read()
kinds = {}
for l in text("kinds").splitlines():
    k, f = l.split(" ", 1); kinds.setdefault(k, []).append(f)
carried = [l.split(" ", 2) for l in text("carried").splitlines() if l]            # kind note path
s1 = [load(f"s1.mcp.{i}") for i in (1, 2, 3)]
s2 = load("s2.mcp")
def res(d, a): return next((r for r in d["results"] if r.get("as") == a), None)
def ok(r): return bool(r) and r.get("answer") == "done" and r.get("actor") == P
w1 = {}
for d in s1:
    w1.update({r["as"][5:]: r["output"]["note"] for r in d["results"] if r["as"].startswith("note ") and ok(r)})
handed = text("handed.codex"); recall = handed[:handed.rfind(TASK2)] if TASK2 in handed else handed
s1turns = [m for i in (1, 2, 3) for m in re.findall(r"^kept turn (\S+)", text(f"s1.end.{i}"), re.M)]
room_after = load("room.after")
lines = []
def case(name, good, green, lacks): lines.append(f"{name}: green ({green})" if good else f"{name}: LACKS: {lacks}")
def shown(note): return f"- note {note}" in recall
first1 = text("s1.start.1")
def shown1(note): return f"- note {note}" in first1

# what the new seat knows
case("person", ok(res(s2, "people")) and f"the vault recalls for {P} " in handed,
     "the codex MCP entry's people_read answers as the same person; its first hook start recalls for that person",
     "the new seat does not speak as the same person")
case("newest plan", any(l.startswith(f"- note {w1.get('plan')}") and "your newest plan" in l for l in recall.splitlines()),
     "the first seat's own handover, its last plan, is the new seat's newest plan at its first hook start",
     "the new seat's first hook start does not show the first seat's last plan as its newest plan")
def whole(n, f): return ((res(s2, "whole " + n) or {}).get("output") or {}).get("text") == open(os.path.join(C, f), encoding="utf-8", errors="replace").read()
h = [(n, f) for k, n, f in carried if k == "plan"]
def rust_lines(t):
    ls = t.split("\n")
    if ls and ls[-1] == "": ls.pop()
    return [l[:-1] if l.endswith("\r") else l for l in ls]
def shown_text(start, note):
    """the text a first start shows under the handover's line of `note` ("  | " lines), and the character the start says
    it stops at (None: shown whole)"""
    out, at, on = [], None, False
    for l in start.splitlines():
        if l.startswith(f"- note {note}: ") and "(the handover carried for you" in l: on = True; continue
        if on and (l.startswith("  | ") or l.rstrip() == "  |"): out.append(l[4:]); continue
        if on:
            m = re.match(r"- the handover is shown to its first (\d+) of", l)
            at = int(m[1]) if m else None
            break
    return (out if on else None), at
# THE HANDOVER SHOWN WHOLE (q114 (1)): the folder's handover, or its STATE.md when it holds none, is green only when the
# new seat's first start (a plain task) shows the file's text whole, line for line: never its presence alone. A file
# longer than the start's one cap (64,000 characters) is shown to the cap, character for character, with the one read
# that gives the rest, and the new seat's read of that note gives the file's text whole.
if kinds.get("handover") or (kinds.get("state") and h):
    hn, hf = h[0] if h else (None, None)
    lines_, at = shown_text(recall, hn) if hn else (None, None)
    ftext = open(os.path.join(C, hf), encoding="utf-8", errors="replace").read() if hf else ""
    whole_shown = lines_ is not None and at is None and lines_ == rust_lines(ftext)
    capped = lines_ is not None and at is not None and lines_ == rust_lines(ftext[:at]) and whole(hn, hf)
    case("handover", whole_shown or capped, f"the folder's {hf} ({'its handover' if hf != 'STATE.md' or kinds.get('handover') else 'its state, the handover of a folder with no HANDOVER.md'}), carried as a plan, is shown at the new seat's first hook start "
         + ("whole, its text the file's line for line" if whole_shown else f"to the start's cap, its first {at} of {len(ftext)} characters the file's line for line, with the one read that gives the rest, which gives the file's text whole"),
         "the folder's handover, carried as a plan, is " + ("not carried" if not h
         else f"shown at the new seat's first hook start but not as the file's text ({len(lines_)} lines shown{'' if at is None else f' to character {at}'}, the file has {len(rust_lines(ftext))})" if lines_ is not None
         else "shown at the first seat's first hook start (its task held the words) and not at the new seat's (a plain task): beside the newest plan, an older note is recalled by the task's words alone" if shown1(hn)
         else "shown at neither seat's first hook start"))
elif kinds.get("state"):
    case("handover", False, "", "the folder holds no HANDOVER.md but a STATE.md: the move carries HANDOVER.md alone, so the folder's state reaches neither seat")
else:
    case("handover", False, "", "the folder holds no handover file: neither seat is shown where the last session outside stopped")
mem = [n for k, n, f in carried if k == "memory"]
if OWED == "owed" and not kinds.get("memory"):
    pass
elif kinds.get("memory"):
    # A SWAP COUNTS AS SEEN (row a-fresh-session-start-shows-carried-parts-until-seen; Design 24 Dec 20:35): "seen" is kept for
    # the person in the room, never for a seat, a harness or a model. The first seat's first start, before a turn of the
    # person that was shown them had ended, shows each carried memory note; the new seat's first start gives them in ONE
    # line, its count the number carried, and the ONE call that line names, made by the new seat as written, lists each.
    one = re.search(r"^- (\d+) memory notes were carried for you \(you have seen their titles\); list them: notes\.list \{.*\}$", recall, re.M)
    called = res(s2, "memory list")
    listed_m = {n["note"] for n in ((called or {}).get("output") or [])} if ok(called) else set()
    case("memory", len(mem) == len(kinds["memory"]) and all(shown1(n) for n in mem) and bool(one) and int(one[1]) == len(mem) and set(mem) <= listed_m,
         f"{len(mem)} of {len(kinds['memory'])} memory files carried; the first seat's first hook start, before any turn shown them had ended, showed each; the new seat's first hook start gives them in ONE line that counts the {len(mem)} carried, and the ONE call that line names, made by the new seat as written, lists each",
         f"{len(mem)} of {len(kinds['memory'])} memory files carried; the first seat's first hook start showed {sum(shown1(n) for n in mem)} of them; the new seat's first hook start "
         + (f"gives them in ONE line that counts {one[1]}" if one else "gives no ONE line of them with their count")
         + "; " + (f"the ONE call that line names, made by the new seat, lists {len(set(mem) & listed_m)} of them" if called else "the new seat made no call such a line names"))
else:
    case("memory", False, "", "the folder holds no memory/*.md: no memory of the seat was carried (the move reads memory/ in the folder alone)")
listed2 = {n["note"] for n in ((res(s2, "list") or {}).get("output") or [])}
listed1 = {n["note"] for n in ((res(s1[2], "list") or {}).get("output") or [])}
jr = [n for k, n, f in carried if k == "diary"]
if kinds.get("journal"):
    case("journal", len(jr) == len(kinds["journal"]) and set(jr) <= listed2, f"{len(jr)} journal files carried as diary notes, each in the new seat's notes_list",
         f"{len(set(jr) & listed2)} of {len(kinds['journal'])} journal files carried and in the new seat's notes_list")
case("notes of seat 1", all(shown(w1.get(k)) for k in ("decision", "result")),
     "the first seat's decision and result are shown at the new seat's first hook start",
     f"{sum(shown(w1.get(k)) for k in ('decision', 'result'))} of the first seat's decision and result shown at the new seat's first hook start")
case("notes read", bool(listed1) and listed1 <= listed2, f"the new seat's notes_list holds all {len(listed1)} notes the first seat listed at its end",
     f"the new seat's notes_list misses {len(listed1 - listed2)} of the {len(listed1)} notes the first seat listed")
whole_ok = sum(1 for k, n, f in carried if ((res(s2, "whole " + n) or {}).get("output") or {}).get("text") == open(os.path.join(C, f), encoding="utf-8", errors="replace").read())
if kinds.get("state"):
    st = [n for k, n, f in carried if f == "STATE.md"]
    case("state", len(st) == 1 and whole(st[0], "STATE.md"), "the folder's STATE.md is carried as the seat's " + ("plan (no HANDOVER.md)" if not kinds.get("handover") else "note beside the handover") + " and the new seat reads it whole",
         "the folder's STATE.md is not carried or not read whole by the new seat")
mc = [(n, f) for k, n, f in carried if k == "memory"]
if OWED == "owed":
    lines.append("memory carried: REAL RUN OWED (the resident's memory folder outside its own is pulled only when the Orchestrator's page names its path; the fixture proves --memory)")
elif kinds.get("memory"):
    out = sum(1 for f in kinds["memory"] if f.startswith("/"))
    case("memory carried", len(mc) == len(kinds["memory"]) and all(whole(n, f) for n, f in mc), f"{len(mc)} of {len(kinds['memory'])} memory files carried ({out} from a folder outside the resident's), each read whole by the new seat",
         f"{len(mc)} of {len(kinds['memory'])} memory files carried and read whole by the new seat")
if carried: case("carried whole", whole_ok == len(carried), f"the new seat reads each of the {len(carried)} carried notes whole (memory_read_document_at), its file's text",
     f"the new seat reads {whole_ok} of the {len(carried)} carried notes whole")
f2 = json.dumps((res(s2, "find") or {}).get("output"))
case("find", bool(w1.get("decision")) and w1["decision"] in f2, "notes_find with a word of the first seat's decision finds it for the new seat",
     "notes_find does not find the first seat's decision for the new seat")
v = (res(s2, "view " + str(w1.get("plan"))) or {}).get("output") or {}
case("handover read", "Handover of the first seat" in (v.get("text") or ""), "the new seat reads the first seat's handover whole (notes_brief_view)",
     "the new seat does not read the first seat's handover")
r2 = json.dumps((res(s2, "room") or {}).get("output"))
case("turns read", len(s1turns) == 3 and all(t in r2 for t in s1turns), "the new seat's talk_read_room holds the first seat's three kept turns",
     f"the new seat's talk_read_room holds {sum(t in r2 for t in s1turns)} of the first seat's {len(s1turns)} kept turns")
# THE OPENING NAMES WHAT WAS CARRIED (row m3-opening-names-what-was-carried; q114's joint): the opening the new seat's
# first start posted, read from the vault through the codex kit (talk_read_room), names each carried part that start
# showed, with its count (the handover by its title, the memory notes, the kept turns), and no part it did not show.
def carried_shown_at(start):
    ho = [(m[1], m[2], m[3]) for m in re.finditer(r'^- note (\S+): "(.*)" \(the handover carried for you, at its version \S+, (\d+) lines;', start, re.M)]
    me = sorted(m[1] for m in re.finditer(r'^- note (\S+): ".*" \(a memory carried for you, ', start, re.M))
    tu = sorted(m[1] for m in re.finditer(r'^- turn (\S+) in room \S+, kept by .*, before this session: ', start, re.M))
    return ho, me, tu
opening = None
for t in ((res(s2, "opening") or {}).get("output") or {}).get("turns") or []:
    whole_t = "".join(m.get("text") or "" for m in t.get("messages") or [])
    if whole_t.startswith("turn started with the vault's recall") and f"\nsession: {S2}\n" in whole_t: opening = whole_t; break
named = next((l[len("carried and shown at this first start of the session: "):] for l in (opening or "").splitlines() if l.startswith("carried and shown at this first start of the session: ")), "")
n_ho = [(m[2], m[1], m[3]) for m in re.finditer(r'the handover "(.*?)" \(note (\S+), (\d+) lines\)', named)]
n_me = next((sorted(x.strip() for x in m[2].split(",") if x.strip()) for m in re.finditer(r'(\d+) memory notes \(([^)]*)\)', named) if int(m[1]) == len(m[2].split(","))), [])
n_tu = next((sorted(x.strip() for x in m[2].split(",") if x.strip()) for m in re.finditer(r'(\d+) kept turns \(([^)]*)\)', named) if int(m[1]) == len(m[2].split(","))), [])
s_ho, s_me, s_tu = carried_shown_at(recall)
case("opening", opening is not None and bool(s_ho or s_me or s_tu) and n_ho == s_ho and n_me == s_me and n_tu == s_tu,
     f"the new seat's opening, read through the codex kit's talk_read_room, names each carried part its first start showed and none it did not: {'the handover by its title (' + s_ho[0][2] + ' lines), ' if s_ho else ''}{len(s_me)} memory notes, {len(s_tu)} kept turns",
     "the new seat's opening is not in the room the codex kit reads" if opening is None
     else f"the new seat's first start showed {len(s_ho)} handover, {len(s_me)} memory notes and {len(s_tu)} kept turns; its opening names {len(n_ho)} handover ({'the same' if n_ho == s_ho else 'not the one shown'}), {len(n_me)} memory notes ({'the same' if n_me == s_me else 'not those shown'}) and {len(n_tu)} kept turns ({'the same' if n_tu == s_tu else 'not those shown'})" + ("" if named else ": it names no carried part (the carried block is read after the opening is posted)"))
case("turns recalled", len(s1turns) == 3 and all(f"- turn {t} " in recall for t in s1turns),
     "the new seat's first hook start, with a plain task, shows the first seat's three turns",
     f"the new seat's first hook start, with a plain task (no word of the old turns), shows {sum(f'- turn {t} ' in recall for t in s1turns)} of the first seat's {len(s1turns)} kept turns: a turn is recalled by its words alone, so the new seat is not shown what the last session did")
ask = ((res(s1[1], "ask") or {}).get("output") or {}).get("turn")
a1, a2 = json.dumps((res(s1[2], "asks") or {}).get("output")), json.dumps((res(s2, "asks") or {}).get("output"))
case("open ask", bool(ask) and ask in r2 and (ask in a2) == (ask in a1),
     f"the first seat's open ask to the Owner is in the room the new seat reads, and the new seat's talk_read_asks {'lists it' if ask in a2 else 'leaves it out'} as the first seat's did",
     "the first seat's open ask is not read by the new seat as the first seat read it")
def words_of(f):
    t = open(os.path.join(C, f), encoding="utf-8", errors="replace").read()
    return [l.strip() for l in t.splitlines() if len(l.strip()) > 20 and not l.startswith("#")][:3]
reads2 = handed + json.dumps(s2)
def held(files): return [f for f in files if words_of(f) and all(w in reads2 or json.dumps(w)[1:-1] in reads2 for w in words_of(f))]
for kind, what, why in (("standing", "standing words", "the standing words (CLAUDE.md and the like, read by a harness of its own at its start: Codex reads AGENTS.md) are not held by the vault, so the new seat's start shows none of them"),
                        ("progress", "progress", "the progress file is not carried"),
                        ("asks", "open asks and requests", "the asks and requests the folder holds are not held in the vault (not in the room, the asks or the notes)"),
                        ("turns", "rooms' turns", "the turns the folder holds (words from and to others) are not carried into the room")):
    if kinds.get(kind):
        n = len(held(kinds[kind]))
        case(what, n == len(kinds[kind]), f"{n} of {len(kinds[kind])} files of the kind {what} read by the new seat", f"{n} of {len(kinds[kind])} files of the kind {what} read by the new seat: {why}")
seen = json.dumps(room_after) + reads2
def stamps(t, pair):
    chunks = [m.get("text") or "" for m in t["messages"]]
    return (t["row"]["author"] == P and t["end"] == "Complete" and chunks
            and ("seat start: " + pair) in chunks[0].partition("\nasked: ")[0].splitlines()
            and any(("seat end: " + pair) in m.splitlines() for m in chunks[1:]))
left, right = "claude-code / " + MA, "codex / " + MB
starts = [t for t in room_after if t["turn"] in s1turns]
next_seat = [t for t in room_after if t["messages"] and any(l == "session: " + S2 for l in t["messages"][0]["text"].splitlines())]
case("model", MA in seen and MB in seen and bool(starts) and len(starts) == len(s1turns) and all(stamps(t, left) for t in starts)
     and len(next_seat) == 1 and stamps(next_seat[0], right)
     and recall.splitlines().count("seat swap: " + left + " -> " + right) == 1,
     "both seats named on their own turns; one swap in the second opening",
     "harness/model missing on an opening or completion or swap not shown exactly once")
# Read the vault, not the command's carried counter or the harness's transcript.
letters = [f for f in kinds.get("turns", []) if f.upper().startswith(("FROM-", "TO-"))]
def delivered(f):
    rows = [t for t in room_after if t["messages"] and t["messages"][0]["text"].startswith(f + ", ")]
    own = f.upper().startswith("TO-")
    return bool(rows) and all((t["row"]["author"] == P) == own and t["end"] == "Complete" for t in rows)
if letters:
    case("letter direction", all(map(delivered, letters)), f"{len(letters)} letters held in the right direction", "missing or reversed letter")
a_notes, a_before, a_charter, a_turns = (text("again").split() + ["?"] * 4)[:4]
words_turns = sum(len(kinds.get(k, [])) for k in ("asks", "turns"))
case("again", a_notes == "0" and a_before == str(len(carried)) and a_charter == "0" and a_turns == "0",
     f"the one command run again carries nothing twice: no note ({a_before} carried before), no charter, no turn of the {words_turns} files of asks and letters",
     f"the one command run again carried {a_notes} notes ({a_before} before, of {len(carried)}), {a_charter} charters and {a_turns} turns of asks and letters")
# what the new seat can do
t1, t2 = set(s1[0]["tools"]), set(s2["tools"])
case("tools", bool(t1) and t1 <= t2, f"the codex MCP entry lists all {len(t1)} tools the Claude Code entry listed",
     f"the codex MCP entry lacks {len(t1 - t2)} of the {len(t1)} tools: {', '.join(sorted(t1 - t2))[:200]}")
used1 = {r["tool"] for d in s1 for r in d["results"] if ok(r)}
used2 = {r["tool"] for r in s2["results"] if ok(r)}
for tool in sorted(used1):
    case(f"verb {tool}", tool in used2, "done as the same person by the new seat, as by the first",
         f"the new seat's {tool} was not done as the person: {[r.get('error') for r in s2['results'] if r['tool'] == tool][:1]}")
kept = [t for t in room_after if t["row"]["author"] == P and t["end"] == "Complete" and "stand-in codex" in "\n".join(m.get("text") or "" for m in t["messages"])]
case("turn kept", len(kept) == 1, "the codex wrapper's hook end kept the new seat's turn Complete in the same room, by the same person",
     f"{len(kept)} turns of the new seat kept Complete in the room by the person, not one")
if s2.get("red"): lines.append(f"calls: LACKS: the new seat's calls stopped: {s2['red'][:200]}")
lines += [l for l in text("mem.lines").splitlines() if l]   # a memory folder as the Owner gives it (fixture only)
lines += [l for l in text("seat.lines").splitlines() if l]  # the old seat unchanged; the one command and the way back
for l in lines: print(l)
g = sum(1 for l in lines if ": green (" in l); o = sum(1 for l in lines if ": REAL RUN OWED (" in l)
print(f"TALLY: the rehearsal ran through the swap (claude-code to codex, another model named): {len(lines)} cases, {g} green, {len(lines) - g - o} LACKS" + (f", {o} REAL RUN OWED" if o else ""))
PY
rc=$?
[ $rc = 0 ] || red "the cases could not be read (exit $rc)"
# the old seat changed by the move is no lack but a fault: the way back rests on it
[ -z "${OLD_SEAT_RED:-}" ] || red "the move changed the old seat: ${OLD_SEAT_RED#*LACKS: }"
exit 0
