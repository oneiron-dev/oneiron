#!/usr/bin/env bash
# move_in_folder_shapes.sh: THE MOVE-IN TAKES A COMPANY'S FOLDER IN EVERY SHAPE THE REAL RUN MET (row
# m3-move-in-takes-every-folder-shape; q77 (7) to (10), each 1 of 7 companies in m3-every-company-rehearsed's real run).
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), no unit, no lane or trial
# folder, no lead started, no model, no key printed. One fixture company a shape, each moved in by the one command
# (tools/m3/move_company_in.sh, sourced as the rehearsal does), each case read back by the Owner and by the lead's first
# hook start (its own key, its place and room, as the kit's hook line 1 runs it):
#   nohandover  (9) a folder with no HANDOVER.md and no STATE.md moves in all the same: the lead's first note, kind plan,
#               says no handover was found and names the files the move read (and invents nothing); hook start shows it
#               as the lead's newest plan;
#   noharness   (8) a folder whose loop script names no harness, moved with no harness named: the folder is carried in and
#               ONE line says the kit waits for the harness's name, no kit is written (no guess); named after, the kit is;
#   turnsonly   (10) a folder that keeps its answers in turns/<turn>/*-ANSWER.md|json alone: each is a turn of the Owner in
#               the company's room holding its text, none of a request file or a hidden folder; hook start recalls one;
#   nested      (7) nested project folders: each project's own HANDOVER.md, STATE.md or PLAN.md is the lead's note of kind
#               plan tagged project and the project's name, at the company's ONE place and room (no second room); hook
#               start names each project, a line each, after the top's handover, its newest plan;
#   again       the move run again for each adds nothing: the same records, places, rooms, notes and turns;
#   plain       the rehearsal's plain fixture company still moves in as before (tools/m3/move_in_rehearsal.sh, green).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/move_in_folder_shapes.sh [--keep]
# One line a shape, then the last line: "move-in folder shapes: every folder shape moved in: ..." (exit 0) or
# "move-in folder shapes: red, <the first answer not expected>" (exit 1); 2 usage.
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "move-in folder shapes: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
move() { move_company_in "$1" "$T/co-$1" > "$T/move.$1" 2>&1 || red "$1 did not move in: $WHY $(first "$T/move.$1")"; }
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
start() { as_lead "$1" hook start --query "$2" > "$T/start.$1" 2> "$T/start.$1.err" || red "$1's first hook start: $(first "$T/start.$1.err")"; }
notes() { oa call notes.list --place "$(rec "$1" place)" '{"kind":null,"tag":null,"about":null,"count":null}' > "$T/notes.$1" 2> "$T/notes.$1.err" || red "the Owner's notes.list of $1: $(first "$T/notes.$1.err")"; }
room() { oa call talk.read.room --place "$(rec "$1" place)" "{\"room\":\"$(rec "$1" room)\",\"after\":null,\"rows\":null}" > "$T/room.$1" 2> "$T/room.$1.err" || red "the Owner's read of $1's room: $(first "$T/room.$1.err")"; }
view() { oa call notes.brief.view --place "$(rec "$1" place)" "{\"note\":\"$2\"}" > "$3" 2> "$3.err" || red "notes.brief.view of $1's note $2: $(first "$3.err")"; }
# snapshot <company> <out>: the record, and the Owner's read of the company's notes and room
snapshot() {
  { grep -v '^made_at=' "$FA/lead-$1.made"
    notes "$1"; unwrap < "$T/notes.$1" | python3 -I -c 'import json, sys; [print(n["note"], n["kind"], n["writer"], n.get("version")) for n in json.load(sys.stdin)]'
    room "$1"; unwrap < "$T/room.$1" | python3 -I -c 'import json, sys; [print(t["turn"], t["end"], len(t["messages"])) for t in json.load(sys.stdin)["turns"]]'
  } > "$2" 2> "$2.err"
}

# nohandover (9)
F=$T/co-nohandover; mkdir -p "$F/code/probe"
printf '# Charter of the probe company\nWe probe runtimes and publish what we measure.\n' > "$F/CHARTER.md"
printf '2026-12-08 06:00 turn 20261208-0600 started; the osprey runtime probe\n' > "$F/loop.log"
printf 'print("probe")\n' > "$F/code/probe/job.py"
move nohandover
N=$(rec nohandover nohandover)
[ -n "$N" ] && grep -q "^the handover: none found (no HANDOVER.md, no STATE.md): the lead's first note $N says so" "$T/move.nohandover" \
  || red "the move of a folder with no handover did not say so in the lead's first note: $(first "$T/move.nohandover")"
view nohandover "$N" "$T/view.nohandover"; notes nohandover
python3 -I - "$T/view.nohandover" "$T/notes.nohandover" "$N" "$(rec nohandover person)" > "$T/check" <<'PY' || red "the note that no handover was found: $(first "$T/check")"
import json, sys
view, listed, note, lead = json.load(open(sys.argv[1]))["output"], json.load(open(sys.argv[2]))["output"], sys.argv[3], sys.argv[4]
why = []
text = view.get("text") or ""
if not text.startswith("No handover was found at the top of the folder: no HANDOVER.md and no STATE.md."): why.append("its text does not say no handover was found")
if "The move read: CHARTER.md, loop.log." not in text: why.append(f"its text does not name the files the move read: {text[:160]!r}")
if "osprey" in text or "probe" in text: why.append("its text holds words of the files: it invents a handover")
if not listed or listed[0]["note"] != note or listed[0]["kind"] != "plan" or listed[0]["writer"] != lead: why.append("it is not the lead's newest note of kind plan")
print("; ".join(why)); sys.exit(1 if why else 0)
PY
start nohandover "where does the osprey runtime probe stand"
grep -q "^- note $N: .*; your newest plan.*No handover was found" "$T/start.nohandover" || red "hook start does not show the no-handover note as the newest plan: $(head -c 300 "$T/start.nohandover" | tr '\n' ' ')"
echo "nohandover: green (no HANDOVER.md, no STATE.md: moved in all the same; the lead's first note ${N:0:12}, kind plan, says no handover was found and names the files read, CHARTER.md and loop.log; hook start shows it as the newest plan)"

# noharness (8)
F=$T/co-noharness; mkdir -p "$F"
printf '# Handover\nNEXT: index the wren letters, box 3.\n' > "$F/HANDOVER.md"
printf '#!/usr/bin/env bash\n# the loop of the company: one turn every hour\nwhile :; do ./take_turn TURN.md > turns.log 2>&1; sleep 3600; done\n' > "$F/loop.sh"
HARNESS="" move noharness
[ "$(grep -c "the kit waits for the harness's name" "$T/move.noharness")" = 1 ] || red "the move with no harness named did not say in ONE line that the kit waits for its name: $(first "$T/move.noharness")"
[ ! -e "$F/.oneiron/kit.txt" ] || red "the move with no harness named wrote a kit (a guess)"
grep -q "^the handover HANDOVER.md: carried in as the lead's first note $(rec noharness handover | cut -d' ' -f1)" "$T/move.noharness" || red "the move with no harness named did not carry the folder in: $(first "$T/move.noharness")"
start noharness "the wren letters"
grep -q "^- note $(rec noharness handover | cut -d' ' -f1): .*; your newest plan.*wren letters" "$T/start.noharness" || red "the lead's hook start does not show the handover: $(head -c 300 "$T/start.noharness" | tr '\n' ' ')"
HARNESS=claude-code move noharness
grep -q "MCP config (Claude Code" "$F/.oneiron/kit.txt" 2> /dev/null || red "the move with the harness named after wrote no claude-code kit"
grep -q "the kit waits" "$T/move.noharness" && red "the move with the harness named still says the kit waits"
echo "noharness: green (no harness named: the folder carried in, ONE line says the kit waits for the harness's name, no kit written; hook start shows the handover; with --harness claude-code after, its kit)"

# turnsonly (10)
F=$T/co-turnsonly; mkdir -p "$F/turns/R-20261207-010000-aa01" "$F/turns/R-20261208-050000-bb02" "$F/turns/.20261208-0510-PUBLISH-1"
printf '# Handover\nNEXT: read the plover archive index.\n' > "$F/HANDOVER.md"
printf '{"fetch": ["the plover archive index"]}\n' > "$F/turns/R-20261207-010000-aa01/FETCH.json"
printf '# Fetch answer\nFETCH: the plover archive index, 41 pages, fetched to fetched/plover.\n' > "$F/turns/R-20261207-010000-aa01/FETCH-ANSWER.md"
printf '{"door": "answered", "jobs": ["the gannet census"]}\n' > "$F/turns/R-20261208-050000-bb02/DOOR-ANSWER.json"
printf '# Jobs answer\nJOBS: the gannet census queued as job 7.\n' > "$F/turns/R-20261208-050000-bb02/JOBS-ANSWER.md"
printf '# Publish answer\nPUBLISH: held.\n' > "$F/turns/.20261208-0510-PUBLISH-1/PUBLISH-ANSWER.md"
move turnsonly
room turnsonly
python3 -I - "$T/room.turnsonly" "$FA/lead-turnsonly.made" "$F" "$OWNER" > "$T/check" <<'PY' || red "the answers kept in turns/ as the room holds them: $(first "$T/check")"
import json, re, sys
room, made, folder, owner = sys.argv[1:]
turns = {t["turn"]: t for t in json.load(open(room))["output"]["turns"]}
want = ["turns/R-20261207-010000-aa01/FETCH-ANSWER.md", "turns/R-20261208-050000-bb02/DOOR-ANSWER.json", "turns/R-20261208-050000-bb02/JOBS-ANSWER.md"]
got = {}
for l in open(made, encoding="utf-8"):
    if l.startswith("carried=turns/") or (l.startswith("carried=") and " turns/" in l):
        turn, key = l.rstrip("\n")[8:].split(" ", 1)
        got[re.sub(r":[0-9a-f]{16}$", "", key)] = turn
why = []
if sorted(got) != sorted(want): why.append(f"carried {sorted(got)}, not the three answers alone")
for f, turn in got.items():
    t = turns.get(turn)
    said = "".join(m.get("text") or "" for m in (t or {}).get("messages", [])).split("\n\n", 1)[-1]
    if not t or t["row"]["author"] != owner or t["end"] != "Complete": why.append(f"the turn of {f} is not the Owner's, Complete")
    elif f in want and said != open(f"{folder}/{f}", encoding="utf-8").read(): why.append(f"the turn of {f} does not hold its text")
print("; ".join(why) or got["turns/R-20261207-010000-aa01/FETCH-ANSWER.md"]); sys.exit(1 if why else 0)
PY
FETCH=$(head -n 1 "$T/check" | tr -d " ")
start turnsonly "the plover archive index fetched"
grep -q "^- turn $FETCH in room .*plover archive index, 41 pages" "$T/start.turnsonly" || red "hook start does not recall the answer kept in turns/ (turn $FETCH): $(grep '^- ' "$T/start.turnsonly" | cut -c1-300 | tr '\n' ' ')"
echo "turnsonly: green (no answers file at the top: the 3 answers kept in turns/<turn>/ are the Owner's turns in the room, each its file's text, no request file or hidden folder carried; hook start recalls the fetch's answer ${FETCH:0:12})"

# nested (7)
F=$T/co-nested; mkdir -p "$F/projects/ledger" "$F/projects/margins" "$F/code/fold" "$F/data/pages"
printf '# Handover\nNEXT: fold the kestrel ledger, page 14.\n' > "$F/HANDOVER.md"
printf '# State of the ledger project\nPage 12 folded.\n' > "$F/projects/ledger/STATE.md"
printf '# Handover of the margins project\nNEXT: measure the margin notes.\n' > "$F/projects/margins/HANDOVER.md"
printf '# Plan of the fold package\n1. fold\n' > "$F/code/fold/PLAN.md"
printf '# Not a project\n' > "$F/data/pages/HANDOVER.md"
rooms0=$(grep -c . "$FA/rooms"); places0=$(grep -c . "$FA/places")
move nested
[ "$(grep -c . "$FA/rooms")" = $((rooms0 + 1)) ] && [ "$(grep -c . "$FA/places")" = $((places0 + 1)) ] || red "the nested company has not ONE place and ONE room"
notes nested
python3 -I - "$T/notes.nested" "$FA/lead-nested.made" "$(rec nested person)" > "$T/projects" <<'PY' || red "the projects' notes: $(first "$T/projects")"
import json, sys
listed, made, lead = json.load(open(sys.argv[1]))["output"], sys.argv[2], sys.argv[3]
want = {"projects/ledger/STATE.md": "ledger", "projects/margins/HANDOVER.md": "margins", "code/fold/PLAN.md": "fold"}
carried = dict(l.rstrip("\n")[8:].split(" ", 1)[::-1] for l in open(made, encoding="utf-8") if l.startswith("carried="))
by = {n["note"]: n for n in listed}
why = []
if sorted(f for f in carried if "/" in f) != sorted(want): why.append(f"carried {sorted(carried)}, not the three projects' files alone")
for f, p in want.items():
    n = by.get(carried.get(f))
    if not n or n["writer"] != lead or n["kind"] != "plan" or sorted(n["tags"]) != sorted(["project", p]): why.append(f"{f} is not the lead's plan tagged project and {p}")
    else: print(p, n["note"])
print("; ".join(why)); sys.exit(1 if why else 0)
PY
start nested "the kestrel ledger"
H=$(rec nested handover | cut -d' ' -f1)
grep -q "^- note $H: .*; your newest plan" "$T/start.nested" || red "hook start does not show the top's handover as the newest plan: $(head -c 300 "$T/start.nested" | tr '\n' ' ')"
while read -r p n; do
  [ -n "$p" ] || continue
  [ "$(grep -c "^- project $p: note $n: " "$T/start.nested")" = 1 ] || red "hook start does not name the project $p in one line: $(grep '^- project' "$T/start.nested" | head -4 | tr '\n' ' ')"
done < "$T/projects"
echo "nested: green (3 projects, each its own handover or plan the lead's note tagged project and its name, at the company's ONE place and room; data/ not entered; hook start names each project, a line each, after the top's handover)"

# again: nothing twice
for c in nohandover noharness turnsonly nested; do snapshot "$c" "$T/$c.before"; done
cp "$FA/places" "$T/places.0"; cp "$FA/rooms" "$T/rooms.0"
for c in nohandover turnsonly nested; do move "$c"; done
HARNESS="" move noharness
for c in nohandover noharness turnsonly nested; do
  snapshot "$c" "$T/$c.after"
  cmp -s "$T/$c.before" "$T/$c.after" || red "the move run again changed $c: $(diff "$T/$c.before" "$T/$c.after" | head -4 | tr '\n' ' ')"
done
cmp -s "$FA/places" "$T/places.0" && cmp -s "$FA/rooms" "$T/rooms.0" || red "the move run again added a place or a room"
echo "again: green (the move run again for the four: the same records, places, rooms, notes and turns; nothing carried twice)"

# plain: the rehearsal's own fixture company, as before
M1_PROGRAM=$M1_PROGRAM bash "$here/move_in_rehearsal.sh" > "$T/plain" 2>&1 < /dev/null
last=$(grep -v '^[[:space:]]*$' "$T/plain" | tail -n 1)
[[ "$last" == "move-in rehearsal: green"* ]] || red "the rehearsal's plain fixture company: ${last:0:300}"
echo "plain: green (the rehearsal's plain fixture company moved in as before: $(grep -c '^LACKS: ' "$T/plain") LACKS lines, none of a folder shape)"
grep -q "^LACKS: .*\(nested project folders\|the rehearsal stopped\|no loop or turn script read names\|no answer reaches the room\)" "$T/plain" && red "the rehearsal of the plain fixture still prints a folder shape's LACKS line"
echo "move-in folder shapes: every folder shape moved in: no handover, no harness named, answers in turns/ alone, nested projects, each by the one command into its own place and room; run again nothing twice; the plain fixture as before"
