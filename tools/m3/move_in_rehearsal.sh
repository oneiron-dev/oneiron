#!/usr/bin/env bash
# move_in_rehearsal.sh: A COMPANY'S MOVE-IN, REHEARSED WHOLE ON A COPY OF ITS FOLDER (row m3-move-in-rehearsed-on-a-company-copy;
# PAGE 06:05 and the owner's line 1: move the rest in). Its OWN scratch vault on A (this machine) and B (a second host on
# this machine; no ssh), no unit, no lane or trial folder, no lead started, no model, no key printed. The vault already
# holds one company, co1, moved in by the one command (tools/m3/move_company_in.sh) with two notes and a kept turn. Then:
#   copy      the company folder named as the argument (else a fixture shaped like one: CHARTER.md, HANDOVER.md, PLAN.md,
#             HOLES-ONEIRON.md, a loop.log of more than one post's piece, an ORDER-*.md, a FROM-*.md, ASK-THE-OWNER.md,
#             LOOP-STATE.json, a lifted pause file, TURN-CONTEXT.md, REQUEST-ANSWERS.md, a turn's request files open and
#             answered) is copied to scratch, read only: its files at the top, the names of its subfolders, and the request
#             files of turns/<stamp>/ with their answers, each file whole whatever its size; nothing is written into the
#             folder named. A file that does not go in is named with its cause on a line of its own (row
#             move-drops-no-file-in-silence): not carried: "<its path in the folder>" <cause>: binary (NUL) or non-UTF-8 (of
#             the top's files the move does not read), symlink, not a regular file, private boundary (a hidden name), or over
#             the ceiling, where M3_MAX_FILE_BYTES=<bytes> sets one (unset or 0: none);
#   move      the copy moves in by the one command, and the move carries its handover (HANDOVER.md, else STATE.md) in as
#             the lead's first note: the lead wrote it, kind plan, its text the file's;
#   carried   what the move carried in besides (row m3-move-in-lacks-closed): the charter and PLAN.md the lead's notes of
#             kind plan, each its file's text, written before the handover (the handover the newest of the place's notes);
#             each ORDER-*.md and FROM-*.md a turn of the Owner in the room holding its file's text, the loop's logs the
#             Owner's turns whose pieces joined are the log, ASK-THE-OWNER.md the lead's turn addressed to the Owner, its text,
#             REQUEST-ANSWERS.md and TURN-CONTEXT.md each a turn of the Owner holding its text;
#   carrier   (row m3-rehearsal-reads-out-as-the-carrier; q88 (5)) after the move the company's carrier is made by
#             tools/m3/carrier.sh make: its own person and key at the seats' side, ONE Grant at the company's place alone;
#             the cases wake and asks read with THAT key alone, as a carrier outside reads at the company's switch;
#   wake      (row m3-rehearsal-uses-the-landed-pieces) LOOP-STATE.json's wake and the pause file's state, held by the
#             move, read out as the carrier by tools/m3/company_wake.sh read as the folder says them; a pause file put in
#             the copy (or the standing one lifted) and the move run again: the read turns, and back; then the carrier's
#             tools/m3/company_wake.sh take: taken once when due, else the read's line and nothing taken; a STUB carrier
#             only prints;
#   asks      the asks of ASK-THE-OWNER.md and the request files still open (no <KIND>-ANSWER.md), held by the move, read
#             out as the carrier by tools/m3/company_asks.sh read, each once with its id and kind; the STUB carrier prints
#             kind and id. The asks to the Owner a carrier's read does not show (talk.read.asks reads the reader's own
#             asks) are a JOINT line, the product lacks it (row m3-carrier-reads-are-verbs-of-their-own), and the Owner's
#             door reads them alone; the answer stays the Owner's (row m3-carried-answer-on-one-ask). No ASK-THE-OWNER.md
#             and a bus/ holding answers alone (q94 (2)): the move says in ONE line that nothing is open, the read lists
#             no ask, and the phone's line is a CARRIER line; an open ask the move cannot hold stays a LACKS;
#   turn1     the lead's first loop turn, with the kit's own lines alone and a scripted session (no lead, no model): the
#             kit's hook line 1 shows the carried handover (its note and its words) and opens the turn in the kit's room;
#             through the kit's MCP server the turn writes two notes (a decision, a result) and one post (the kit's ask to
#             the Owner); the kit's hook line 2 keeps the turn in that room;
#   charter   the newest charter the move carried in is shown whole at the first hook start (the kit's recall.txt);
#   turn2     a second turn's hook start recalls the first (its kept turn, or both notes it wrote);
#   standing  co1's record, notes and room's turns read the same as before the company came;
#   again     the move run again for the company (and co1) adds nothing: the same records, kits, places, rooms and notes;
#   new       a new order and more lines of the loop's log in the copy: the move run again carries those two in and nothing else;
#   LACKS     one line "LACKS: <what>" for each thing the company's own loop does today with what the folder holds that the
#             move and the kit do not yet cover, or "LACKS: nothing"; one line "CARRIER: <what>" for each the vault holds and
#             a command reads out (its case above green) while the loop or the bus outside is not pointed at it yet (the
#             Orchestrator's switch). The lines name kinds of files, never their words.
# No line names the folder or prints a word of what it holds but the LACKS lines and the names of the files not carried; the
# scratch copy goes with the vault.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_MAX_FILE_BYTES=<bytes>] bash tools/m3/move_in_rehearsal.sh [--keep] [--no-harness] [<company folder>]
# THE FOLDER SHAPES (row m3-move-in-takes-every-folder-shape): a copy with no HANDOVER.md and no STATE.md moves in all the
# same (the lead's first note says so and names the files read; the turns go on with it as the newest plan); the copy
# takes the projects' own HANDOVER.md, STATE.md and PLAN.md (subfolders one or two deep, not data, models, runs, results,
# turns, checkpoints) and the answers kept in turns/<turn>/*-ANSWER.md|json, and the case "projects" checks that hook
# start names each project; --no-harness (no loop or turn script names the lead's harness) moves the copy first with no
# harness named (case "harness": ONE line says the kit waits for its name, no kit), then with claude-code's for the turns.
# A LACKS line of these shapes is printed only when its case is not green.
# One line a case, the CARRIER and LACKS lines, then the last line: "move-in rehearsal: green: ..." or "move-in rehearsal: red, <first
# unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
SRC="" KEEP="" NO_HARNESS=""
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) KEEP=--keep; shift ;;
    --no-harness) NO_HARNESS=1; shift ;;
    -*) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
    *) [ -z "$SRC" ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }; SRC=$1; shift ;;
  esac
done
[ -z "$SRC" ] || [ -d "$SRC" ] || { echo "move-in rehearsal: red, no folder at the path given"; exit 1; }
[ -z "$SRC" ] || SRC=$(cd "$SRC" && pwd)
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
# shellcheck source=carrier.sh
. "$here/carrier.sh"
red() { echo "move-in rehearsal: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
CO=co-moved   # the company's name in the scratch vault: never the folder's own
C=$T/folder-$CO
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
move() { move_company_in "$1" "$2" > "$T/move.$1" 2>&1 || red "$1 did not move in: $WHY $(first "$T/move.$1")"; }
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
# snapshot <company> <out>: the record, and the Owner's read of the company's notes and room
snapshot() {
  { grep -v '^made_at=' "$FA/lead-$1.made"
    oa call notes.list --place "$(rec "$1" place)" '{"kind":null,"tag":null,"about":null,"count":null}' | unwrap | python3 -I -c 'import json, sys; [print(n["note"], n["kind"], n["writer"], n.get("version")) for n in json.load(sys.stdin)]'
    oa call talk.read.room --place "$(rec "$1" place)" "{\"room\":\"$(rec "$1" room)\",\"after\":null,\"rows\":null}" | unwrap | python3 -I -c 'import json, sys; [print(t["turn"], t["end"], len(t["messages"])) for t in json.load(sys.stdin)["turns"]]'
  } > "$2" 2> "$2.err"
}

# the vault holds one company with notes and turns
move co1 "$T/folder-co1"
for i in 1 2; do
  as_lead co1 call notes.create --place "$(rec co1 place)" "$(note_args "co1 note $i" "the scroll inventory of co1, page $i")" > "$T/note$i" 2> "$T/note$i.err" \
    && [ "$(jget "$T/note$i" answer)" = done ] || red "co1's note $i: $(first "$T/note$i.err" "$T/note$i")"
done
as_lead co1 hook start --query "the tsubame ledger" > "$T/co1.start" 2> "$T/co1.start.err" || red "co1's hook start: $(first "$T/co1.start.err")"
printf 'asked: the tsubame ledger\ndone and said: tsubame-done, the ledger is folded\n' | as_lead co1 hook end > "$T/co1.end" 2> "$T/co1.end.err" \
  && grep -q '^kept turn ' "$T/co1.end" || red "co1's hook end kept no turn: $(first "$T/co1.end" "$T/co1.end.err")"
snapshot co1 "$T/co1.before"
[ "$(grep -c . "$T/co1.before")" -ge 7 ] || red "the snapshot of co1 does not hold its record, two notes and its turn: $(first "$T/co1.before" "$T/co1.before.err")"
echo "standing: co1 moved in with two notes and a kept turn"

# copy: the folder named (read only), else a fixture shaped like a company's
if [ -z "$SRC" ]; then
  SRC=$T/fixture; mkdir -p "$SRC"
  printf '# Charter of the fixture company\nWe read old ledgers and publish what we measure.\n' > "$SRC/CHARTER.md"
  printf '# Handover\nNEXT: fold the kestrel ledger, page 14, and measure the margin notes.\nOpen: the second column of page 12.\n' > "$SRC/HANDOVER.md"
  printf '# Holes we met in the vault\n- 2026-12-08 08:00 the recall misses a two-letter word\n' > "$SRC/HOLES-ONEIRON.md"
  for i in $(seq 1 1200); do printf '2026-12-08 06:%02d turn 20261208-%04d started; the heron scroll, page %d of the copy\n' $((i % 60)) "$i" "$i"; done > "$SRC/loop.log"
  printf '# Plan\n1. fold the kestrel ledger\n2. measure the margin notes of page 12\n' > "$SRC/PLAN.md"
  printf '# Order of the Owner\nPublish the margin notes once the kestrel fold is measured.\n' > "$SRC/ORDER-OWNER-MARGIN-NOTES.md"
  printf '# From the house\nThe second column of page 12 is ruled by the old scale.\n' > "$SRC/FROM-HOUSE-SECOND-COLUMN.md"
  printf '# Asks to the owner\n- may we publish the kestrel margin notes before page 14\n' > "$SRC/ASK-THE-OWNER.md"
  python3 -I -c 'import json, sys, time; print(json.dumps({"last_turn": "20261208-0607", "waiting_for": "the lead'"'"'s word: NEXT: when the kestrel fold ends", "card_ids": ["KE-014-fold"],
    "until": time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(time.time() + 3600)), "since": time.time(), "updated": time.strftime("%Y-%m-%d %H:%M:%S")}))' > "$SRC/LOOP-STATE.json"
  mkdir -p "$SRC/turns/20261208-0607" "$SRC/turns/.20261208-0607-FETCH-1"
  printf '{"fetch": [{"url": "the kestrel scans", "why": "page 14"}]}\n' > "$SRC/turns/20261208-0607/FETCH.json"
  printf '[2026-12-08 06:20] FETCHED the kestrel scans\n' > "$SRC/turns/20261208-0607/FETCH-ANSWER.md"
  printf '{"jobs": [{"id": "KE-014-fold", "what": "fold the kestrel ledger, page 14"}]}\n' > "$SRC/turns/20261208-0607/JOBS.json"
  printf '{"publish": [{"what": "the kestrel margin notes"}]}\n' > "$SRC/turns/20261208-0607/PUBLISH.json"
  : > "$SRC/FIXTURE-LEAD-PAUSED.lifted-20261208-0500"
  printf '# Turn context\nREQUEST-ANSWERS: none open.\n' > "$SRC/TURN-CONTEXT.md"
  printf '# Answers to the requests of the last turn\nFETCH: none.\n' > "$SRC/REQUEST-ANSWERS.md"
  touch -d '2026-12-08 05:00' "$SRC/ORDER-OWNER-MARGIN-NOTES.md"; touch -d '2026-12-08 05:30' "$SRC/FROM-HOUSE-SECOND-COLUMN.md"
  WHAT="a fixture folder"
else
  WHAT="a copy of the folder given"
fi
mkdir -p "$C" && : > "$T/left" || red "no scratch folder for the copy"
( cd "$SRC" && find . -mindepth 1 -maxdepth 1 ! -name '.*' -type d -printf '%P\0' ) > "$T/copied.folders" 2> "$T/copied.err" \
  && ( cd "$SRC" && [ ! -d bus ] || find bus -mindepth 1 -maxdepth 1 ! -name '.*' -type d -print0 ) > "$T/copied.bus" 2>> "$T/copied.err" \
  || red "the folder given could not be listed: $(first "$T/copied.err")"
while IFS= read -r -d '' name; do mkdir -p "$C/$name" 2>> "$T/copied.err" || red "a folder's name did not copy: $(first "$T/copied.err")"; done < <(cat "$T/copied.folders" "$T/copied.bus")
# take: of the files listed to it (each path in the folder ended by a NUL) those a move can carry, copied at their paths whatever
# their size and listed, a line each; each other one is named with its cause in $T/left
take() { python3 -I "$here/../../kits/resident/inventory.py" --copy "$SRC" "$C" "$T/left" --company 2>> "$T/copied.err"; }
( cd "$SRC" && find . -mindepth 1 -maxdepth 1 ! -type d -printf '%P\0' ) 2>> "$T/copied.err" | take > "$T/copied.top" \
  || red "the files at the top of the folder did not copy: $(first "$T/copied.err")"
# and the request files of the turns' folders (turns/<stamp>/<KIND>.json; their answers are copied below)
( cd "$SRC" && [ ! -d turns ] || find turns -mindepth 2 -maxdepth 2 -path 'turns/[!.]*' ! -type d \
    \( -name FETCH.json -o -name JOBS.json -o -name QUEUE-ORDER.json -o -name PUBLISH.json -o -name PICTURES.json \) -print0 ) 2>> "$T/copied.err" | take > "$T/copied.requests" \
  || red "the turns' request files of the folder did not copy: $(first "$T/copied.err")"
# and what the bus folder holds at its top (q94 (2)): the names of its folders (above; bus/answers: no file of an answer) and
# its files, so the move sees whether an ask is open there
( cd "$SRC" && [ ! -d bus ] || find bus -mindepth 1 -maxdepth 1 ! -type d -print0 ) 2>> "$T/copied.err" | take > /dev/null \
  || red "the files of the bus folder did not copy: $(first "$T/copied.err")"
# the projects' handovers and plans, and the answers kept in turns/, at the same paths
( cd "$SRC" && find . -mindepth 2 -maxdepth 3 \( -type d \( -name '.*' -o -iname data -o -iname models -o -iname runs -o -iname 'results*' -o -iname turns \
   -o -iname checkpoints -o -iname node_modules \) -prune \) -o ! -type d \( -name HANDOVER.md -o -name STATE.md -o -name PLAN.md \) -printf '%P\0' \
  && { [ ! -d turns ] || find turns -mindepth 2 -maxdepth 2 -path 'turns/[!.]*' ! -type d \( -name '*-ANSWER.md' -o -name '*-ANSWER.json' \) -print0; } ) 2>> "$T/copied.err" | take > "$T/copied.deep" \
  || red "the folder's projects and answers did not copy: $(first "$T/copied.err")"
cat "$T/left"
chmod -R u+w "$C" || red "the scratch copy could not be made writable"   # a read-only folder given: its copy is the rehearsal's own
echo "copy: green ($WHAT: $(grep -c . "$T/copied.top") files at its top and $(tr -dc '\0' < "$T/copied.folders" | wc -c) names of subfolders, $(grep -vc '^turns/' "$T/copied.deep") projects' handovers or plans, $(grep -c '^turns/' "$T/copied.deep") answers kept in turns/ and $(grep -c . "$T/copied.requests") request files of its turns, to scratch$([ ! -s "$T/left" ] || echo "; $(grep -c . "$T/left") files not carried, each named above"))"

# move: by the one command, the handover carried in as the lead's first note
if [ -n "$NO_HARNESS" ]; then
  # harness: no harness named, the copy moves in all the same, ONE line says the kit waits, no kit is written
  HARNESS="" move "$CO" "$C"
  [ "$(grep -c "^the kit waits for the harness's name" "$T/move.$CO")" = 1 ] && [ ! -e "$C/.oneiron/kit.txt" ] \
    || red "the move with no harness named did not say in ONE line that the kit waits for its name, or wrote a kit: $(first "$T/move.$CO")"
  echo "harness: green (no loop or turn script names the lead's harness: moved in with none named, ONE line says the kit waits for its name, no kit; then named claude-code for the turns below)"
fi
move "$CO" "$C"
# nothing open on the owner's phone (q94 (2)): no ASK-THE-OWNER.md and the bus folder holding answers alone, the move says
# so in ONE line and holds no ask; the case asks reads it out as the carrier
PHONE_NONE=""
if [ ! -f "$C/ASK-THE-OWNER.md" ] && [ -d "$C/bus" ] && [ -z "$(cd "$C/bus" && find . -mindepth 1 -maxdepth 1 ! -name '.*' ! \( -name answers -type d \) -print -quit)" ]; then
  [ "$(grep -c "^the owner's phone: nothing open: " "$T/move.$CO")" = 1 ] \
    || red "the move of a folder whose bus/ holds answers alone, with no ASK-THE-OWNER.md, did not say in ONE line that nothing is open: $(first "$T/move.$CO")"
  PHONE_NONE=1
elif grep -q "^the owner's phone: nothing open" "$T/move.$CO"; then
  red "the move said nothing is open on the owner's phone, but the folder holds ASK-THE-OWNER.md or a bus/ with more than answers"
fi
[ -n "$HANDOVER" ] || red "the move carried no handover in and wrote no note that none was found"
H_NOTE=$HANDOVER; H_FILE=$HANDOVER_FILE   # the company's handover (a move of co1 sets the two anew); no file: none found
if [ -n "$H_FILE" ]; then
  grep -q "^the handover $H_FILE: \(carried in as the lead's first note\|already carried in as the lead's note\) $H_NOTE" "$T/move.$CO" || red "the move did not say it carried the handover in: $(first "$T/move.$CO")"
else
  grep -q "^the handover: none found (no HANDOVER.md, no STATE.md): the lead's first note $H_NOTE says so\|^the handover: none found; already said so in the lead's note $H_NOTE" "$T/move.$CO" \
    || red "the move of a folder with no handover did not say so in the lead's first note: $(first "$T/move.$CO")"
fi
oa call notes.list --place "$(rec $CO place)" '{"kind":null,"tag":null,"about":null,"count":null}' > "$T/co.notes" 2> "$T/co.notes.err" \
  || red "the Owner's notes.list at the company's place: $(first "$T/co.notes.err")"
oa call notes.brief.view --place "$(rec $CO place)" "{\"note\":\"$H_NOTE\"}" > "$T/co.view" 2> "$T/co.view.err" || red "notes.brief.view of the handover: $(first "$T/co.view.err")"
# the notes the move carried in besides the handover (the charter, the plan): each read, the lead's, kind plan, its file's text
CARRIED_NOTES=$(python3 -I -c 'import sys
for l in open(sys.argv[1], encoding="utf-8"):
    if l.startswith("carried=") and ":" not in l.split(" ", 1)[1] and "@" not in l.split(" ", 1)[1]: print(l.rstrip("\n")[8:])' "$FA/lead-$CO.made")
: > "$T/co.carried"
while read -r cn cf; do
  [ -n "$cn" ] || continue
  oa call notes.brief.view --place "$(rec $CO place)" "{\"note\":\"$cn\"}" > "$T/co.view.${cf//\//_}" 2> "$T/co.view.${cf//\//_}.err" < /dev/null || red "notes.brief.view of the carried $cf: $(first "$T/co.view.${cf//\//_}.err")"
  printf '%s %s\n' "$cn" "$cf" >> "$T/co.carried"
done <<< "$CARRIED_NOTES"
python3 -I - "$T/co.notes" "$T/co.view" "$H_NOTE" "$(rec $CO person)" "$C/$H_FILE" "$T/co.carried" "$C" "$T" "$FA/lead-$CO.made" > "$T/co.check" <<'PY' || red "the handover as the vault holds it: $(first "$T/co.check")"
import json, os, sys
notes, view, note, lead, path, carried, folder, tmp, made = sys.argv[1:]
held = [l[5:].split(" ", 1)[0] for l in open(made, encoding="utf-8") if l.startswith("held=")]   # their own cases below
listed = [n for n in json.load(open(notes))["output"] if n["note"] not in held]
view = json.load(open(view))["output"]
why = []
others = [l.split(" ", 1) for l in open(carried).read().splitlines()]
by = {n["note"]: n for n in listed}
if sorted(by) != sorted([note] + [n for n, _ in others]): why.append("the company's place holds %d notes besides the wake, the pause and the requests, not the handover and the %d carried in" % (len(listed), len(others)))
elif listed[0]["note"] != note: why.append("the handover is not the newest of the place's notes")
elif any(by[n]["writer"] != lead or by[n]["kind"] != "plan" for n in by): why.append("a carried note is not the lead's of kind plan")
for n, f in others:
    if json.load(open(f"{tmp}/co.view.{f.replace('/', '_')}"))["output"].get("text") != open(f"{folder}/{f}", encoding="utf-8", errors="replace").read(): why.append(f"the note's text is not {f}'s")
if os.path.isfile(path):
    if view.get("text") != open(path, encoding="utf-8", errors="replace").read(): why.append("the note's text is not the file's")
elif not (view.get("text") or "").startswith("No handover was found at the top of the folder"): why.append("the note of no handover does not say none was found")
print("; ".join(why)); sys.exit(1 if why else 0)
PY
grep -qF -- "$(rec $CO room)" "$C/.oneiron/kit.txt" || red "the company's kit does not name its room"
echo "move: green (by the one command: a place, a room and a lead of its own; its kit in the copy; $([ -n "$H_FILE" ] && echo "$H_FILE carried in as the lead's newest note, kind plan, the file's text" || echo "no handover found: the lead's newest note, kind plan, says so and names the files the move read"))"

# carried: the turns the move carried into the room, each as the record names it, read by the Owner
# room_carried <out>: every carried= turn of the record is in the room, by the Owner (the lead for the asks, addressed to
# the Owner), and its text is its file's (a log's pieces joined are the log up to its last end)
room_carried() {
  oa call talk.read.room --place "$(rec $CO place)" "{\"room\":\"$(rec $CO room)\",\"after\":null,\"rows\":null}" > "$T/co.room.c" 2> "$T/co.room.c.err" < /dev/null \
    || red "the Owner's read of the company's room: $(first "$T/co.room.c.err")"
  python3 -I - "$T/co.room.c" "$FA/lead-$CO.made" "$C" "$(rec $CO person)" "$OWNER" > "$1" <<'PY'
import hashlib, json, re, sys
room, made, folder, lead, owner = sys.argv[1:]
turns = {t["turn"]: t for t in json.load(open(room))["output"]["turns"]}
why, logs, n = [], {}, 0
for l in open(made, encoding="utf-8"):
    if not l.startswith("carried="): continue
    turn, key = l.rstrip("\n")[8:].split(" ", 1)
    if ":" not in key and "@" not in key: continue
    n += 1
    t = turns.get(turn)
    if not t: why.append(f"the turn of {key} is not in the room"); continue
    said = "".join(m.get("text") or "" for m in t["messages"]).split("\n\n", 1)[-1]
    asks = key.startswith("ASK-THE-OWNER.md:")
    if t["row"]["author"] != (lead if asks else owner) or t["end"] != "Complete": why.append(f"the turn of {key} is not the {'lead' if asks else 'Owner'}'s, Complete")
    if asks and owner not in json.dumps(t): why.append("the asks' turn is not addressed to the Owner")
    m = re.fullmatch(r"(.+)@(\d+)", key)
    if m: logs.setdefault(m[1], []).append((int(m[2]), said)); continue
    f, h = re.fullmatch(r"(.+):([0-9a-f]{16})(?:#\d+ of \d+)?", key).groups()
    b = open(f"{folder}/{f}", "rb").read()
    if hashlib.sha256(b).hexdigest()[:16] == h and "#" not in key and said != b.decode("utf-8", errors="replace"): why.append(f"the turn of {f} does not hold its text")
for f, pieces in logs.items():
    pieces.sort(); end = pieces[-1][0]
    if "".join(p for _, p in pieces) != open(f"{folder}/{f}", "rb").read()[:end].decode("utf-8", errors="replace"): why.append(f"the pieces of {f} joined are not the log")
print("; ".join(why) or f"{n} turns, {len(logs)} logs"); sys.exit(1 if why else 0)
PY
}
room_carried "$T/carried.check" || red "what the move carried into the room: $(first "$T/carried.check")"
echo "carried: green ($(grep -c . <<< "$CARRIED_NOTES" | sed 's/^0$/no/') more notes of the lead before the handover, each its file's text; $(first "$T/carried.check" | sed 's/ *$//') in the room, each its file's text, as the record names them)"

# carrier: the company's carrier, made after the move by tools/m3/carrier.sh make (as row m3-carrier-seat-reads-what-is-due
# landed it): its own person and key at the seats' side, ONE Grant at the company's place alone. The wake, the pause, the
# asks and the requests below are read with THAT key alone (q88 (5)); its Grant is not widened here
carrier_make "$CO" > "$T/carrier.$CO" 2>&1 || red "the company's carrier was not made: $WHY $(first "$T/carrier.$CO")"
[ -f "$FA/carrier-$CO.made" ] || red "the company's carrier left no record"
CKEY=$FA/carrier-$CO
echo "carrier: green (by tools/m3/carrier.sh make after the move: the company's carrier, its own person ${CARRIER:0:12} and key at the seats' side, ONE Grant at the company's place alone; the wake, the pause, the asks and the requests below are read with that key alone)"

# wake: LOOP-STATE.json's wake and the pause file's state, held in the vault by the move and read out by the one command
# (tools/m3/company_wake.sh read and take) as the carrier, its own key at the seats' side, with a STUB in the loop's place
# that only prints what it would do: no lead is woken
wake() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$CKEY" timeout 120 bash "$here/company_wake.sh" "$@" ); }
wake_read() { wake read "$(rec $CO place)" "$(rec $CO room)" "$(rec $CO person)" 2> "$T/wake.err" || echo "exit $?: $(first "$T/wake.err")"; }
stub_wake() { case "$1" in "due now: "*) echo "stub carrier (nothing started): would wake the lead now" ;; paused) echo "stub carrier (nothing started): the lead is paused, no wake" ;;
  *) echo "stub carrier (nothing started): no wake yet (${1%%:*})" ;; esac; }
# what LOOP-STATE.json of the copy says, by its own reading (empty: no wake in it)
WAKE_WANT=$([ -f "$C/LOOP-STATE.json" ] && python3 -I - "$C/LOOP-STATE.json" <<'PY'
import json, sys, time
try:
    st = json.load(open(sys.argv[1], encoding="utf-8"))
except Exception:
    st = None
if not isinstance(st, dict) or not (st.get("until") or st.get("waiting_for")): sys.exit(0)
why = " ".join(str(st.get("waiting_for") or "the loop's wake").split())[:160]
try:
    at = int(time.mktime(time.strptime(str(st["until"])[:19], "%Y-%m-%d %H:%M:%S"))) if st.get("until") else None
except ValueError:
    at = None
print(f"on a turn in the room: {why}" if at is None else f"not before {at}: {why}" if at > time.time() else f"due now: the wake the lead set: {why}")
PY
)
WAKE_HELD="" PAUSE_HELD=""
if [ -n "$WAKE_WANT" ] || compgen -G "$C/*-LEAD-PAUSED*" > /dev/null; then
  [ -z "$WAKE_WANT" ] || grep -q '^held=[^ ]* wake LOOP-STATE.json:' "$FA/lead-$CO.made" || red "the move held no wake of LOOP-STATE.json in the vault"
  PF=$(cd "$C" && ls -d -- *-LEAD-PAUSED *-LEAD-PAUSED.lifted-* 2> /dev/null | head -n 1 | sed 's/\.lifted-.*//'); PF=${PF:-COMPANY-LEAD-PAUSED}
  if [ -f "$C/$PF" ]; then W1=paused W2=${WAKE_WANT:-nothing due}; else W1=${WAKE_WANT:-nothing due} W2=paused; fi
  GOT=$(wake_read); [ "$GOT" = "$W1" ] || red "the read-out after the move says '${GOT:0:200}', the folder's wake and pause file '${W1:0:200}'"
  stub_wake "$GOT"
  # the pause file turned in the copy (put, or the standing one lifted) and the move run again; then turned back
  if [ -f "$C/$PF" ]; then mv "$C/$PF" "$C/$PF.lifted-rehearsal"; else : > "$C/$PF"; fi
  move "$CO" "$C"; GOT=$(wake_read); [ "$GOT" = "$W2" ] || red "the read-out after the pause file turned says '${GOT:0:200}', not '${W2:0:200}'"
  stub_wake "$GOT"
  if [ -f "$C/$PF" ]; then mv "$C/$PF" "$C/$PF.lifted-rehearsal"; else mv "$C/$PF.lifted-rehearsal" "$C/$PF"; fi
  move "$CO" "$C"; GOT=$(wake_read); [ "$GOT" = "$W1" ] || red "the read-out after the pause file turned back says '${GOT:0:200}', not '${W1:0:200}'"
  # the copy as the case found it (q94 (3)): a pause file the case put in, lifted again, is taken out (the vault keeps its
  # state, and a move run again holds nothing new for it)
  rm -f -- "$C/$PF.lifted-rehearsal"
  # the carrier's take: when due (and not paused) it takes it once and the read is due no more; else it answers the read's
  # line, exit 1, and takes nothing
  TOOK=$(wake take "$(rec $CO place)" "$(rec $CO room)" "$(rec $CO person)" 2> "$T/take.err"); RC=$?
  case "$GOT" in
    "due now: "*)
      [ "$RC" = 0 ] && [ "$TOOK" = "taken: ${GOT#due now: }" ] || red "the carrier's take of '${GOT:0:200}' says '${TOOK:0:200}' (exit $RC): $(first "$T/take.err")"
      AGAIN=$(wake_read); [ "${AGAIN#due now: }" != "${GOT#due now: }" ] || red "after the carrier's take the read-out still says '${AGAIN:0:200}'"
      TAKE="took it once ('${TOOK%%:*}'), then the read says '${AGAIN%%:*}'" ;;
    *)
      [ "$RC" = 1 ] && [ "$TOOK" = "$GOT" ] || red "the carrier's take with nothing due says '${TOOK:0:200}' (exit $RC), not the read's '${GOT:0:200}': $(first "$T/take.err")"
      TAKE="nothing due to take: it answered the read's '${GOT%%:*}' and took nothing" ;;
  esac
  echo "stub carrier (nothing started): its take $TAKE"
  [ -z "$WAKE_WANT" ] || WAKE_HELD=1
  PAUSE_HELD=1
  echo "wake: green (read as the carrier, with its own key alone, by tools/m3/company_wake.sh read and take: $([ -n "$WAKE_WANT" ] && echo "LOOP-STATE.json's wake (${WAKE_WANT%%:*})" || echo "no wake in LOOP-STATE.json"), and the pause file's state: '${W1%%:*}', then '${W2%%:*}' when it turned and the move ran again, then '${W1%%:*}' again; the take $TAKE; the stub carrier only printed)"
fi

# asks: the asks of ASK-THE-OWNER.md and the request files still open, held in the vault by the move and read out by the
# one command (tools/m3/company_asks.sh read) as the carrier, its own key at the seats' side, with the STUB carrier: it
# prints the kind and id alone. The answer is not run here: it stays the Owner's (row m3-carried-answer-on-one-ask)
asks() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$CKEY" timeout 300 bash "$here/company_asks.sh" "$@" ); }
owner_asks() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$DOOR_A" timeout 300 bash "$here/company_asks.sh" "$@" ); }
# asks_check <read-out> <ask|request|both>: the read-out's asks are those the move carried of ASK-THE-OWNER.md, its
# requests those still open the move held, each with its kind, oldest first; "none" for the asks: a read with no ask line
asks_check() {
  python3 -I - "$1" "$FA/lead-$CO.made" "$2" <<'PY'
import sys
rows = [l.rstrip("\n").split("\t") for l in open(sys.argv[1], encoding="utf-8") if l.strip()]
made = open(sys.argv[2], encoding="utf-8").read().splitlines()
what = sys.argv[3]
asks = [l.split(" ", 1)[0][len("carried="):] for l in made if l.startswith("carried=") and l.split(" ", 1)[1].startswith("ASK-THE-OWNER.md:")]
KIND = {"FETCH": "fetch", "JOBS": "job", "QUEUE-ORDER": "queue-order", "PUBLISH": "publish", "PICTURES": "picture"}
want = {l.split(" ")[0][len("held="):]: KIND[l.split(" ")[2].split(":")[0].rsplit("/", 1)[-1][:-len(".json")]] for l in made if l.startswith("held=") and l.split(" ")[1] == "request"}
got_asks = [r[0] for r in rows if r[1] == "ask"]
got = {r[0]: r[1] for r in rows if r[1] != "ask"}
why = []
if what == "none" and got_asks: why.append(f"{len(got_asks)} asks listed, not the {len(asks)} the move carried or none")
elif what != "none" and sorted(got_asks) != sorted(asks): why.append(f"{len(got_asks)} asks listed, the move carried {len(asks)} of ASK-THE-OWNER.md")
if what != "asks" and got != want: why.append(f"{len(got)} requests listed, not the {len(want)} still open the move held, each with its kind")
if [int(r[2]) for r in rows] != sorted(int(r[2]) for r in rows): why.append("not oldest first")
print("; ".join(why) or f"{len(got_asks)} asks of the file and {len(got)} open requests ({', '.join(sorted(got.values())) or 'none open'})"); sys.exit(1 if why else 0)
PY
}
ASKS_HELD="" REQUESTS_HELD="" ASKS_JOINT="" PHONE_NONE_READ=""
if [ -f "$C/ASK-THE-OWNER.md" ] || [ -d "$C/turns" ] || [ -n "$PHONE_NONE" ]; then
  asks read "$(rec $CO place)" "$(rec $CO room)" > "$T/asks.list" 2> "$T/asks.err" || red "the carrier's read-out of the asks and requests: $(first "$T/asks.err" "$T/asks.list")"
  N_ASKS=$(grep -c '^carried=[^ ]* ASK-THE-OWNER.md:' "$FA/lead-$CO.made")
  if [ "$N_ASKS" -gt 0 ] && ! grep -qP '^[^\t]+\task\t' "$T/asks.list"; then
    # the carrier's read shows no ask to the Owner: a JOINT (talk.read.asks reads the reader's own open asks); its
    # requests are checked, and the asks the move holds are read by the Owner's door alone, as before
    asks_check "$T/asks.list" none > "$T/asks.check" || red "the asks and requests the carrier read out: $(first "$T/asks.check")"
    owner_asks read "$(rec $CO place)" "$(rec $CO room)" > "$T/asks.owner" 2> "$T/asks.owner.err" || red "the Owner's read-out of the asks: $(first "$T/asks.owner.err" "$T/asks.owner")"
    asks_check "$T/asks.owner" asks > "$T/asks.owner.check" || red "the asks the Owner's door reads out: $(first "$T/asks.owner.check")"
    ASKS_JOINT=1
  else
    asks_check "$T/asks.list" both > "$T/asks.check" || red "the asks and requests the carrier read out: $(first "$T/asks.check")"
  fi
  while IFS=$'\t' read -r id kind at line; do echo "stub carrier (nothing sent): would carry the $kind ${id:0:16}"; done < "$T/asks.list"
  [ ! -f "$C/ASK-THE-OWNER.md" ] || ASKS_HELD=1
  [ ! -d "$C/turns" ] || REQUESTS_HELD=1
  # nothing open on the phone: the carrier's read lists no ask (asks_check above: none carried, none listed)
  [ -z "$PHONE_NONE" ] || PHONE_NONE_READ=1
  echo "asks: green (read as the carrier, with its own key alone, by tools/m3/company_asks.sh read: $(first "$T/asks.check" | sed 's/ *$//'), each once with its id and kind, oldest first; the stub carrier only printed; the answer not run here, it stays the Owner's)"
  [ -z "$ASKS_JOINT" ] || echo "JOINT: the $N_ASKS asks of ASK-THE-OWNER.md to the Owner are not in the carrier's read-out: talk.read.asks reads the reader's own open asks and the carrier is not the one asked (the product lacks a read of the open asks at ONE place for the carrier: row m3-carrier-reads-are-verbs-of-their-own); the Owner's door reads them out ($(first "$T/asks.owner.check" | sed 's/ and [0-9]* open requests.*//'))"
fi

# projects: each project's handover or plan the lead's note tagged project and its name, which hook start names, a line each
PROJECTS=$(grep -vc '^turns/' "$T/copied.deep")
if [ "${PROJECTS:-0}" -gt 0 ]; then
  # hook start with the lead's key at its place, no room named: it opens no turn (the first turn below opens the one)
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$CO" ONEIRON_PLACE="$(rec $CO place)" timeout 60 "$PA" hook start --query "the projects" ) \
    > "$T/co.projects" 2> "$T/co.projects.err" || red "the lead's hook start for the projects: $(first "$T/co.projects.err")"
  python3 -I - "$T/co.notes" "$FA/lead-$CO.made" "$T/copied.deep" "$T/co.projects" > "$T/projects.check" <<'PY' || red "the projects: $(first "$T/projects.check")"
import json, os, sys
listed, made, deep, start = json.load(open(sys.argv[1]))["output"], sys.argv[2], sys.argv[3], open(sys.argv[4], encoding="utf-8").read().splitlines()
carried = dict(l.rstrip("\n")[8:].split(" ", 1)[::-1] for l in open(made, encoding="utf-8") if l.startswith("carried="))
by = {n["note"]: n for n in listed}
why, names = [], set()
for f in [l for l in open(deep).read().splitlines() if l and not l.startswith("turns/")]:
    p = os.path.basename(os.path.dirname(f)); n = by.get(carried.get(f))
    if not n or sorted(n["tags"]) != sorted(["project", p]): why.append(f"a project's file is not the lead's note tagged project and its name"); continue
    names.add(p)
for p in names:
    if sum(l.startswith(f"- project {p}: note ") for l in start) != 1: why.append("hook start does not name a project in one line")
print("; ".join(why) or f"{len(names)} projects"); sys.exit(1 if why else 0)
PY
  echo "projects: green ($(first "$T/projects.check") of nested folders, each its own handover or plan the lead's note tagged project and its name, at the company's ONE place and room; hook start names each, a line each)"
fi

# turn1 and turn2: the kit's own lines, a scripted session (tools/m2/mcp_client.py, as a harness speaks MCP)
kit_turn() {
  python3 -I - "$m2" "$C/.oneiron/kit.txt" "$C" "$(rec $CO person)" "$@" <<'PY'
import json, shlex, subprocess, sys
here, kit, cwd, lead, step, word = sys.argv[1:7]
rest = sys.argv[7:]
sys.path.insert(0, here)
import mcp_client
from mcp_client import Red, Session
mcp_client.NEEDED = ["notes_create", "talk_turn_post", "talk_read_room"]
lines = open(kit).read().splitlines()
after = lambda words: lines[next(i for i, l in enumerate(lines) if l.startswith(words)) + 1]
export = next(l for l in lines if l.startswith("export ONEIRON_DOOR="))
four = dict(w.split("=", 1) for w in shlex.split(export[len("export "):]))
room = four["ONEIRON_ROOM"]
config = json.loads(after("MCP config (Claude Code"))["mcpServers"]["oneiron"]
hook1, hook2 = after("hook line 1"), after("hook line 2")
ask = json.loads(lines[-1])["args"]
def hook(line, **words):
    p = subprocess.run(["bash", "-c", export + " && " + line], cwd=cwd, env={"PATH": "/usr/bin:/bin", "ONEIRON_REPLY_VIEW": "whole", **words}, capture_output=True, text=True, timeout=120)
    if p.returncode or "oneiron hook:" in p.stderr:
        raise Red(f"the kit's {line.split()[1:3]} gave exit {p.returncode}: {p.stderr[:240]}")
    return p.stdout
note = lambda kind, title, text: {"kind": kind, "title": title, "text": text, "tags": [], "about": [],
    "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
flat = lambda s: " ".join(s.split())
out = {"ok": True}
try:
    if step == "first":
        handover, words = rest
        task = f"the first turn after the move: read the handover and fold the {word} ledger"
        hook(hook1, TASK=task)
        recall = open(f"{cwd}/recall.txt", encoding="utf-8").read()
        mine = [l for l in recall.splitlines() if handover in l]
        if not mine or "your newest plan" not in mine[0] or flat(words)[:40] not in flat(mine[0]):
            raise Red(f"hook start does not show the carried handover {handover[:12]} as the newest plan with its words: {flat(recall)[:240]}")
        s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in config.get("env", {}).items()] + [config["command"]] + config["args"], 60)
        try:
            mcp_client.opened(s, "A")
            page = s.done("talk_read_room", {"room": room, "after": None, "rows": None}, None, lead)
            opened = [t for t in page["turns"] if t["row"]["author"] == lead and t["end"] == "Incomplete"
                      and (t["messages"][0].get("text") or "").startswith("turn started with the vault's recall")]
            if len(opened) != 1:
                raise Red(f"the kit's room {room[:12]} does not hold the one turn hook start opened: {json.dumps(page)[:240]}")
            out["opened"] = opened[0]["turn"]
            out["decision"] = s.done("notes_create", note("decision", f"Fold the {word} ledger first", f"decided: the {word} ledger is folded before the margin notes"), None, lead)["note"]
            out["result"] = s.done("notes_create", note("result", f"The {word} ledger folded", f"result: the {word} ledger folded, 14 pages, 3 margin notes measured"), None, lead)["note"]
            a = json.loads(json.dumps(ask).replace('"HEAD"', json.dumps(page["head"])).replace("QUESTION", f"the {word} ledger is folded: may we publish the margin notes"))
            out["post"] = s.done("talk_turn_post", a, None, lead)["turn"]
        finally:
            s.close()
        end = hook(hook2, TASK=task, RESULT=f"{word}-done, the handover read, a decision and a result written, the Owner asked")
        kept = [l.split() for l in end.splitlines() if l.startswith("kept turn ")]
        if not kept or kept[0][-1] != room:
            raise Red(f"the kit's hook line 2 kept no turn in the kit's room {room[:12]}: {flat(end)[:240]}")
        out["kept"] = kept[0][2]
        out["recall"] = recall
    else:
        first, decision, result = rest
        task = f"the second turn: where does the {word} ledger stand"
        hook(hook1, TASK=task)
        recall = open(f"{cwd}/recall.txt", encoding="utf-8").read()
        if first not in recall and not (decision in recall and result in recall):
            raise Red(f"the second turn's hook start recalls neither the first turn {first[:12]} nor both its notes: {flat(recall)[:240]}")
        out["by"] = "the turn" if first in recall else "its two notes"
        end = hook(hook2, TASK=task, RESULT=f"{word}-again, the ledger stands folded")
        if not any(l.startswith("kept turn ") for l in end.splitlines()):
            raise Red(f"the second turn's hook end kept no turn: {flat(end)[:240]}")
except Red as e:
    out = {"ok": False, "why": str(e)}
except Exception as e:
    out = {"ok": False, "why": f"{type(e).__name__}: {e}"}
print(json.dumps(out))
PY
}
if [ -n "$H_FILE" ]; then WORDS=$(grep -v '^[[:space:]]*$' "$C/$H_FILE" | head -n 1); else WORDS="No handover was found at the top of the folder"; fi
kit_turn first kestrel "$H_NOTE" "$WORDS" > "$T/turn1" 2> "$T/turn1.err"
[ "$(jget "$T/turn1" ok)" = true ] || red "the first turn: $(jget "$T/turn1" why 2> /dev/null || first "$T/turn1" "$T/turn1.err")"
FIRST=$(jget "$T/turn1" kept)
oa call talk.read.room --place "$(rec $CO place)" "{\"room\":\"$(rec $CO room)\",\"after\":null,\"rows\":null}" > "$T/co.room" 2> "$T/co.room.err" || red "the Owner's read of the company's room: $(first "$T/co.room.err")"
python3 -I - "$T/co.room" "$T/turn1" "$(rec $CO person)" > "$T/room.check" <<'PY' || red "the first turn as the room holds it: $(first "$T/room.check")"
import json, sys
room, turn, lead = json.load(open(sys.argv[1]))["output"]["turns"], json.load(open(sys.argv[2])), sys.argv[3]
by = {t["turn"]: t for t in room}
why = []
k = by.get(turn["kept"])
if not k or k["end"] != "Complete" or k["row"]["author"] != lead: why.append("the kept turn is not Complete by the lead")
else:
    said = "".join(m.get("text") or "" for m in k["messages"])
    if "kestrel-done" not in said: why.append("the kept turn does not hold what the lead said")
    if turn["decision"] not in said or turn["result"] not in said: why.append("the kept turn does not name its two notes")
p = by.get(turn["post"])
if not p or p["row"]["author"] != lead or "may we publish" not in json.dumps(p): why.append("the post is not in the room by the lead")
print("; ".join(why)); sys.exit(1 if why else 0)
PY
echo "turn1: green (the kit's hook line 1 showed the handover as the newest plan and opened the turn in the kit's room; through the kit's MCP server a decision, a result and one post to the Owner; hook line 2 kept the turn ${FIRST:0:12}, naming both notes)"
# charter: the newest charter the move carried in (CHARTER.md, TURN-LEAD.md, CLAUDE.md, AGENTS.md, TURN-PROMPT*.md) is shown
# whole at the first hook start (the kit's hook line 1, its recall.txt)
CHARTER_SHOWN=""
if [ -n "$(sed -n 's/^carried=[^ ]* \(CHARTER.md\|TURN-LEAD.md\|CLAUDE.md\|AGENTS.md\|TURN-PROMPT.*\.md\)$/\1/p' "$FA/lead-$CO.made")" ]; then
  python3 -I - "$T/turn1" "$FA/lead-$CO.made" "$C" > "$T/charter.check" <<'PY' || red "the charter at the first hook start: $(first "$T/charter.check")"
import fnmatch, json, sys
recall = json.load(open(sys.argv[1]))["recall"].splitlines()
names = ("CHARTER.md", "TURN-LEAD.md", "CLAUDE.md", "AGENTS.md")
mine = [l[len("carried="):].split(" ", 1) for l in open(sys.argv[2], encoding="utf-8").read().splitlines() if l.startswith("carried=")]
note, f = [m for m in mine if m[1] in names or fnmatch.fnmatch(m[1], "TURN-PROMPT*.md")][-1]
text = open(f"{sys.argv[3]}/{f}", "rb").read().decode("utf-8", errors="replace").splitlines()
heads = [i for i, l in enumerate(recall) if l.startswith("Your own note (yours to change; not a rule), note ")]
if len(heads) != 1: print(f"{len(heads)} charter lines, not one"); sys.exit(1)
i = heads[0]
if note not in recall[i]: print(f"the charter shown is not the note {note[:12]} of {f}"); sys.exit(1)
if recall[i + 1:i + 1 + len(text)] != ["  | " + l for l in text]: print(f"the charter's text is not shown whole, line by line ({f})"); sys.exit(1)
print(f"{f}, {len(text)} lines, the note {note[:12]}")
PY
  CHARTER_SHOWN=1
  echo "charter: green (the kit's hook line 1 at the first turn showed the charter whole: $(first "$T/charter.check" | sed 's/ *$//'))"
fi
kit_turn second kestrel "$FIRST" "$(jget "$T/turn1" decision)" "$(jget "$T/turn1" result)" > "$T/turn2" 2> "$T/turn2.err"
[ "$(jget "$T/turn2" ok)" = true ] || red "the second turn: $(jget "$T/turn2" why 2> /dev/null || first "$T/turn2" "$T/turn2.err")"
echo "turn2: green (the second turn's hook start recalls the first by $(jget "$T/turn2" by), and its hook end keeps it)"

# standing: co1 unchanged
snapshot co1 "$T/co1.after"
cmp -s "$T/co1.before" "$T/co1.after" || red "co1 does not read the same after the company moved in: $(diff "$T/co1.before" "$T/co1.after" | head -4 | tr '\n' ' ')"
echo "standing: green (co1's record, its two notes and its room's turns read the same)"

# again: nothing added
snapshot "$CO" "$T/co.before"
for c in co1 "$CO"; do cp "$FA/lead-$c.made" "$T/made.$c"; done
cp "$C/.oneiron/kit.txt" "$T/kit.co"; cp "$FA/places" "$T/places.0"; cp "$FA/rooms" "$T/rooms.0"
move "$CO" "$C"; move co1 "$T/folder-co1"
grep -q "^the handover${H_FILE:+ $H_FILE}: \(already carried in as the lead's note\|none found; already said so in the lead's note\) $H_NOTE" "$T/move.$CO" || red "the move run again did not say the handover was already carried: $(first "$T/move.$CO")"
for c in co1 "$CO"; do cmp -s "$FA/lead-$c.made" "$T/made.$c" || red "the move run again changed $c's record"; done
cmp -s "$C/.oneiron/kit.txt" "$T/kit.co" || red "the move run again changed the company's kit"
cmp -s "$FA/places" "$T/places.0" && cmp -s "$FA/rooms" "$T/rooms.0" || red "the move run again added a place or a room"
snapshot "$CO" "$T/co.after"
cmp -s "$T/co.before" "$T/co.after" || red "the move run again changed the company's notes or room: $(diff "$T/co.before" "$T/co.after" | head -4 | tr '\n' ' ')"
echo "again: green (run again for the company and co1: the same records, kit, places, rooms, notes and turns; the handover not carried twice)"

# new: a new order and more lines of the loop's log in the copy (the scratch copy only); the move carries those in alone
grep '^carried=' "$FA/lead-$CO.made" > "$T/carried.0"
printf '# A new order\nFold page 15 next.\n' > "$C/ORDER-NEW-AFTER-THE-MOVE.md"
printf '2026-12-08 09:00 turn 20261208-0900 started after the move\n' >> "$C/loop.log"
move "$CO" "$C"
grep '^carried=' "$FA/lead-$CO.made" | grep -vxF -f "$T/carried.0" > "$T/carried.new"
[ "$(grep -c . "$T/carried.new")" = 2 ] && grep -q ' ORDER-NEW-AFTER-THE-MOVE.md:' "$T/carried.new" && grep -q ' loop.log@' "$T/carried.new" \
  || red "the move run again after a new order and a longer log carried in not those two alone: $(tr '\n' ' ' < "$T/carried.new" | cut -c1-200)"
room_carried "$T/carried.check" || red "what the move carried into the room after a new order: $(first "$T/carried.check")"
echo "new: green (a new order and the log's new lines carried in by the move run again, those two turns alone)"

# LACKS: what the company's own loop does today with what the folder holds, that the move and the kit do not yet cover
# (tools/companies: HOW-THE-LOOP-WORKS.md). Covered: the handover (carried in), the turn's memory (notes and kept turns),
# an ask to the Owner (a post in the room); the folder itself stays the lead's workspace, as the attached move keeps it.
n=0 m=0
lack() { echo "LACKS: $1"; n=$((n + 1)); }
there() { local g; for g in "$@"; do compgen -G "$C/$g" > /dev/null && return 0; done; return 1; }
# carried <file or glob>...: every such file of the copy is in the record (carried=<id> <file>[:...|@...])
carried() { local g f; for g in "$@"; do for f in "$C"/$g; do [ -f "$f" ] || continue; grep -q "^carried=[^ ]* ${f##*/}\([:@]\|\$\)" "$FA/lead-$CO.made" || return 1; done; done; }
# the charter: carried in as the lead's note tagged charter and shown whole at each turn's start (the case charter): no line
if there CHARTER.md TURN-PROMPT*.md TURN-LEAD.md CLAUDE.md AGENTS.md && [ -z "$CHARTER_SHOWN" ]; then
  lack "the charter (CHARTER.md, a turn prompt): the loop hands it to the lead with each turn; the move did not carry it in as a note that hook start shows whole"
fi
! there PLAN.md || carried PLAN.md \
  || lack "PLAN.md: the company's plan is not carried in; only the handover ($H_FILE) is the lead's note, and hook start shows the newest plan alone"
! there loop.log turns.log || carried loop.log turns.log \
  || lack "loop.log: the turns the company took before the move are not carried into its room; its room starts with the first turn after the move"
# CARRIER: a line the case above it turned green; held in the vault and read out by its command, the carrier outside not
# pointed at it yet (the Orchestrator's switch, q74)
carrier_line() { echo "CARRIER: $1"; m=$((m + 1)); }
if there LOOP-STATE.json; then
  [ -n "$WAKE_HELD" ] \
    && carrier_line "LOOP-STATE.json: the loop's wake (its until and what it waits for) is held in the vault as the lead's wake note and read out by tools/m3/company_wake.sh read; the loop outside is not pointed at it yet (the Orchestrator's switch)" \
    || lack "LOOP-STATE.json: the loop wakes the lead (its NEXT: line, a job's end, an answer); the move found no until or waiting_for in it to hold as the lead's wake"
fi
if there '*-LEAD-PAUSED' '*-LEAD-PAUSED.*'; then
  [ -n "$PAUSE_HELD" ] \
    && carrier_line "the pause file (*-LEAD-PAUSED): its state is held in the vault as the Owner's pause note and read out by tools/m3/company_wake.sh read (paused, or the wake); the loop outside is not pointed at it yet (the Orchestrator's switch)" \
    || lack "the pause file (*-LEAD-PAUSED): the loop's pause of the lead has no counterpart in the vault or the kit"
fi
if there ASK-THE-OWNER.md bus; then
  if [ -n "$ASKS_HELD" ]; then
    carrier_line "the owner's phone (ASK-THE-OWNER.md, bus): the file's asks are held in the vault as the lead's asks to the Owner and read out by tools/m3/company_asks.sh read, answered by its answer; the bus outside is not pointed at it yet (the Orchestrator's switch)"
  elif [ -n "$PHONE_NONE_READ" ]; then
    # q94 (2): nothing open (no ASK-THE-OWNER.md, bus/ holds answers alone): the move said so and held no ask, the
    # carrier's read lists none; the phone's line stays a CARRIER line, as for the file's asks
    carrier_line "the owner's phone (bus): nothing open at the move (no ASK-THE-OWNER.md; bus/ holds answers alone, which stay files of the folder): the move held no ask and the carrier's read-out by tools/m3/company_asks.sh read lists none; a new ask is the lead's post to the Owner in its room; the bus outside is not pointed at it yet (the Orchestrator's switch)"
  else
    lack "the owner's phone (bus): the loop carries a new ask to the owner's phone and his answer back into TURN-CONTEXT.md; the folder holds no ASK-THE-OWNER.md whose asks the move holds in the vault"
  fi
fi
! there 'ORDER-*.md' 'FROM-*.md' || carried 'ORDER-*.md' 'FROM-*.md' \
  || lack "ORDER-*.md and FROM-*.md: orders and letters to the company come as files in its folder; the move carries none into its room and nothing posts a new one there"
if there turns REQUEST-ANSWERS.md TURN-CONTEXT.md; then
  [ -n "$REQUESTS_HELD" ] \
    && carrier_line "the request files of a turn (FETCH, JOBS, QUEUE-ORDER, PUBLISH, PICTURES): those still open are held in the vault as the lead's open requests and read out by tools/m3/company_asks.sh read, their answers carried into the room as before (REQUEST-ANSWERS.md, TURN-CONTEXT.md); the loop's scripts outside are not pointed at it yet (the Orchestrator's switch)" \
    || lack "the request files of a turn (FETCH, JOBS, QUEUE-ORDER, PUBLISH, PICTURES): the folder's copy holds no turns/ folder whose open request files the move could hold; the loop's scripts carry them out and answer in REQUEST-ANSWERS.md and TURN-CONTEXT.md"
fi
there HOLES-ONEIRON.md \
  && lack "HOLES-ONEIRON.md: the company's holes reach the lane as a file; the move gives the company no ask or room at the lane's place"
[ "$n" -gt 0 ] || echo "LACKS: nothing"
echo "move-in rehearsal: green: $WHAT moved in by one command (place $(rec $CO place | cut -c1-40), room $(rec $CO room | cut -c1-12), lead $(rec $CO person | cut -c1-12)), its handover the lead's newest note, the charter, the plan, orders, letters, logs, asks and answers carried in; a first turn through the kit kept, a second recalling it; co1 unchanged; the second run adding nothing; the wake, the pause, the asks and the open requests held in the vault and read out by their commands; $n LACKS lines, $m CARRIER lines"
