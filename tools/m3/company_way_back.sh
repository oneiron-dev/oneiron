#!/usr/bin/env bash
# company_way_back.sh: A COMPANY THAT MOVED IN GOES BACK TO ITS FOLDER BY ONE COMMAND (row m3-company-way-back; a live
# company's switch is cheap to give when it can be undone: m3-table-way-back did it for the table, this for a company).
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), made and removed here: no unit,
# no lane or trial folder, no real company's folder, no lead started, no model, no key printed. The vault already holds
# one company, co1, moved in by the one command (tools/m3/move_company_in.sh) with two notes and a kept turn. Then:
#   move      a fixture company (CHARTER.md, HANDOVER.md, HOLES-ONEIRON.md, loop.log) moves in by the one command, its
#             handover carried in as the lead's first note;
#   turns     two scripted turns through the kit's own lines (hook line 1, its MCP server, hook line 2; no lead, no
#             model): the first writes a decision and a result and posts one ask to the Owner, the second recalls the
#             first and writes a NEW handover (a note of kind plan);
#   back      the way back, ONE command (tools/m3/move_company_back.sh), writes into a scratch copy of the folder what
#             the company's old loop reads: the new handover as the folder's HANDOVER.md, and every note and turn made
#             inside as plain files under ONE dated folder; the folder that moved in is not touched;
#   kept      nothing in the vault is deleted or trimmed: every note and turn reads as before, and ONE note more stands,
#             the act of going back, kept in the record; the kit's next hook start says, in the first line of what the
#             vault recalls, that the company went back and when;
#   loop      a scripted turn of the old loop on the scratch folder finds the new handover there;
#   again     the way back run again writes nothing new: no file, no second act, no note;
#   return    the move-in run again (from the scratch folder) is the SAME person, place and room, adds no note, place
#             or room, carries no handover twice, carries the old loop's new line of loop.log once (one turn; a third
#             run adds nothing), and its hook start recalls the going back, the decision and the result;
#   standing  co1's record, notes and room's turns read the same as before the company came;
#   LEFT      one line "LEFT: <what>" for each thing the way back does not cover yet.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/company_way_back.sh [--keep]
# One line a case, the LEFT lines, then the last line: "company way back: green: ..." or "company way back: red, <first
# unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
# shellcheck source=move_company_back.sh
. "$here/move_company_back.sh"
red() { echo "company way back: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
CO=co-moved
F=$T/folder-$CO     # the folder that moves in
S=$T/scratch-$CO    # the scratch copy the way back writes into
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
move() { move_company_in "$1" "$2" > "$T/move.$1" 2>&1 || red "$1 did not move in: $WHY $(first "$T/move.$1")"; }
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
# snapshot <company> <out>: the record, and the Owner's read of the company's notes and room
snapshot() {
  { grep -v '^made_at=' "$FA/lead-$1.made"
    oa call notes.list --place "$(rec "$1" place)" '{"kind":null,"tag":null,"about":null,"count":null}' | unwrap | python3 -I -c 'import json, sys; [print("note", n["note"], n["kind"], n["writer"], n.get("version")) for n in json.load(sys.stdin)]'
    oa call talk.read.room --place "$(rec "$1" place)" "{\"room\":\"$(rec "$1" room)\",\"after\":null,\"rows\":null}" | unwrap | python3 -I -c 'import json, sys; [print("turn", t["turn"], t["end"], len(t["messages"])) for t in json.load(sys.stdin)["turns"]]'
  } > "$2" 2> "$2.err"
}
# files <folder> <out>: every file under the folder with its bytes' hash and its time of change
files() { ( cd "$1" && find . -type f -printf '%P %T@ ' -exec sha256sum {} \; | awk '{print $1, $2, $3}' | sort ) > "$2"; }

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

# move: a fixture company by the one command, its handover carried in
mkdir -p "$F"
printf '# Charter of the fixture company\nWe read old ledgers and publish what we measure.\n' > "$F/CHARTER.md"
printf '# Handover\nNEXT: fold the kestrel ledger, page 14, and measure the margin notes.\nOpen: the second column of page 12.\n' > "$F/HANDOVER.md"
printf '# Holes we met in the vault\n- 2026-12-08 08:00 the recall misses a two-letter word\n' > "$F/HOLES-ONEIRON.md"
printf '2026-12-08 06:00 turn 20261208-0600 started\n2026-12-08 06:20 turn 20261208-0600 ended: NEXT: when the fold ends\n' > "$F/loop.log"
cp "$F/HANDOVER.md" "$T/handover.first"
move "$CO" "$F"
[ -n "$HANDOVER" ] && grep -q "^the handover HANDOVER.md: carried in as the lead's first note $HANDOVER" "$T/move.$CO" \
  || red "the move did not carry the handover in: $(first "$T/move.$CO")"
H_FIRST=$HANDOVER
echo "move: green (the fixture company by the one command: place $(rec $CO place | cut -c1-40), room $(rec $CO room | cut -c1-12), lead $(rec $CO person | cut -c1-12); HANDOVER.md the lead's first note ${H_FIRST:0:12})"

# turns: the kit's own lines, a scripted session (tools/m2/mcp_client.py, as a harness speaks MCP)
NEW_HANDOVER='# Handover
NEXT: publish the kestrel margin notes, pages 14 to 16, and ask the Owner for the plover ledger.
Done inside: the kestrel ledger folded, 14 pages, 3 margin notes measured.
Open: the second column of page 12.
'
kit_turn() {
  python3 -I - "$m2" "$F/.oneiron/kit.txt" "$1" "$(rec $CO person)" "${@:2}" <<'PY'
import json, shlex, subprocess, sys
here, kit, cwd, lead, step = sys.argv[1:6]
rest = sys.argv[6:]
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
def session():
    s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in config.get("env", {}).items()] + [config["command"]] + config["args"], 60)
    mcp_client.opened(s, "A")
    return s
out = {"ok": True}
try:
    if step == "first":
        (handover,) = rest
        task = "the first turn after the move: read the handover and fold the kestrel ledger"
        hook(hook1, TASK=task)
        recall = open(f"{cwd}/recall.txt", encoding="utf-8").read()
        if handover not in recall:
            raise Red(f"hook start does not show the carried handover {handover[:12]}: {flat(recall)[:240]}")
        s = session()
        try:
            page = s.done("talk_read_room", {"room": room, "after": None, "rows": None}, None, lead)
            out["decision"] = s.done("notes_create", note("decision", "Fold the kestrel ledger first", "decided: the kestrel ledger is folded before the margin notes"), None, lead)["note"]
            out["result"] = s.done("notes_create", note("result", "The kestrel ledger folded", "result: the kestrel ledger folded, 14 pages, 3 margin notes measured"), None, lead)["note"]
            a = json.loads(json.dumps(ask).replace('"HEAD"', json.dumps(page["head"])).replace("QUESTION", "the kestrel ledger is folded: may we publish the margin notes"))
            out["post"] = s.done("talk_turn_post", a, None, lead)["turn"]
        finally:
            s.close()
        end = hook(hook2, TASK=task, RESULT="kestrel-done, the handover read, a decision and a result written, the Owner asked")
        kept = [l.split() for l in end.splitlines() if l.startswith("kept turn ")]
        if not kept or kept[0][-1] != room:
            raise Red(f"the kit's hook line 2 kept no turn in the kit's room {room[:12]}: {flat(end)[:240]}")
        out["kept"] = kept[0][2]
    elif step == "second":
        first, decision, result, words = rest
        task = "the second turn: where does the kestrel ledger stand, and the handover for the next"
        hook(hook1, TASK=task)
        recall = open(f"{cwd}/recall.txt", encoding="utf-8").read()
        if first not in recall and not (decision in recall and result in recall):
            raise Red(f"the second turn's hook start recalls neither the first turn {first[:12]} nor both its notes: {flat(recall)[:240]}")
        s = session()
        try:
            out["handover"] = s.done("notes_create", note("plan", "handover: the kestrel ledger folded, the margin notes next", words), None, lead)["note"]
        finally:
            s.close()
        end = hook(hook2, TASK=task, RESULT="kestrel-again, the ledger stands folded, a new handover written")
        kept = [l.split() for l in end.splitlines() if l.startswith("kept turn ")]
        if not kept:
            raise Red(f"the second turn's hook end kept no turn: {flat(end)[:240]}")
        out["kept"] = kept[0][2]
    else:
        # a next hook start alone, in another folder: what the vault recalls, its first lines
        (task,) = rest
        hook(hook1, TASK=task)
        out["recall"] = open(f"{cwd}/recall.txt", encoding="utf-8").read()
except Red as e:
    out = {"ok": False, "why": str(e)}
except Exception as e:
    out = {"ok": False, "why": f"{type(e).__name__}: {e}"}
print(json.dumps(out))
PY
}
kit_turn "$F" first "$H_FIRST" > "$T/turn1" 2> "$T/turn1.err"
[ "$(jget "$T/turn1" ok)" = true ] || red "the first turn: $(jget "$T/turn1" why 2> /dev/null || first "$T/turn1" "$T/turn1.err")"
DECISION=$(jget "$T/turn1" decision); RESULT=$(jget "$T/turn1" result); POST=$(jget "$T/turn1" post); FIRST=$(jget "$T/turn1" kept)
kit_turn "$F" second "$FIRST" "$DECISION" "$RESULT" "$NEW_HANDOVER" > "$T/turn2" 2> "$T/turn2.err"
[ "$(jget "$T/turn2" ok)" = true ] || red "the second turn: $(jget "$T/turn2" why 2> /dev/null || first "$T/turn2" "$T/turn2.err")"
H_NEW=$(jget "$T/turn2" handover); SECOND=$(jget "$T/turn2" kept)
echo "turns: green (through the kit: a decision ${DECISION:0:12}, a result ${RESULT:0:12} and a post ${POST:0:12} to the Owner, kept as turn ${FIRST:0:12}; a second turn recalling it wrote the new handover ${H_NEW:0:12}, kept as ${SECOND:0:12})"

# back: ONE command, into a scratch copy of the folder
cp -a "$F" "$S" || red "no scratch copy of the folder"
snapshot "$CO" "$T/co.before"
files "$F" "$T/f.before"
cp "$FA/places" "$T/places.0"; cp "$FA/rooms" "$T/rooms.0"
move_company_back "$CO" "$S" > "$T/back.1" 2>&1 || red "the way back: $WHY $(first "$T/back.1")"
ACT=$BACK_ACT; AT=$BACK_AT; DIR=$BACK_DIR
[ -n "$ACT" ] && [ -n "$AT" ] && [ -n "$DIR" ] || red "the way back named no act, time or dated folder: $(first "$T/back.1")"
snapshot "$CO" "$T/co.back"
python3 -I - "$S" "$DIR" "$NEW_HANDOVER" "$(grep -c '^note ' "$T/co.back")" "$(grep -c '^turn ' "$T/co.back")" "$H_FIRST" "$DECISION" "$RESULT" "$H_NEW" "$ACT" "$FIRST" "$POST" "$SECOND" > "$T/back.check" <<'PY' || red "the scratch folder after the way back: $(first "$T/back.check")"
import glob, os, sys
folder, dated, words, n_notes, n_turns, *ids = sys.argv[1:]
h_first, decision, result, h_new, act, first, post, second = ids
why = []
if open(os.path.join(folder, "HANDOVER.md"), encoding="utf-8").read() != words: why.append("HANDOVER.md is not the new handover's text, whole")
datedish = [d for d in os.listdir(folder) if d.startswith("from-the-vault-")]
if datedish != [dated]: why.append(f"not ONE dated folder: {datedish}")
notes = {os.path.basename(p): open(p, encoding="utf-8").read() for p in glob.glob(os.path.join(folder, dated, "notes", "*.md"))}
turns = {os.path.basename(p): open(p, encoding="utf-8").read() for p in glob.glob(os.path.join(folder, dated, "turns", "*.txt"))}
for kind, note, said in (("plan", h_first, "fold the kestrel ledger, page 14"), ("decision", decision, "decided: the kestrel ledger"),
                         ("result", result, "result: the kestrel ledger folded"), ("plan", h_new, "NEXT: publish the kestrel margin notes"), ("plan", act, "went back to its folder at")):
    body = notes.get(f"{kind}-{note}.md")
    if body is None: why.append(f"no plain file of the {kind} note {note[:12]}")
    elif said not in body: why.append(f"the file of the {kind} note {note[:12]} does not hold its text")
if len(notes) != int(n_notes): why.append(f"{len(notes)} note files, not the {n_notes} notes the Owner reads at the company's place")
if len(turns) != int(n_turns): why.append(f"{len(turns)} turn files, not the {n_turns} turns of the company's room")
for turn, said in ((first, "kestrel-done"), (post, "may we publish the margin notes"), (second, "kestrel-again")):
    body = turns.get(f"{turn}.txt")
    if body is None: why.append(f"no plain file of the turn {turn[:12]}")
    elif said not in body: why.append(f"the file of the turn {turn[:12]} does not hold what was said")
if not os.path.isfile(os.path.join(folder, dated, "index.txt")): why.append("no index.txt")
print("; ".join(why)); sys.exit(1 if why else 0)
PY
files "$F" "$T/f.after"
cmp -s "$T/f.before" "$T/f.after" || red "the way back touched the folder that moved in: $(diff "$T/f.before" "$T/f.after" | head -3 | tr '\n' ' ')"
echo "back: green (ONE command into the scratch copy: HANDOVER.md is the new handover ${H_NEW:0:12} whole; every note ($(ls "$S/$DIR/notes" | wc -l)) and turn ($(ls "$S/$DIR/turns" | wc -l)) of the company as plain files under $DIR/; the folder that moved in untouched)"

# kept: nothing deleted or trimmed, ONE act more, recorded
python3 -I - "$T/co.before" "$T/co.back" "$ACT" > "$T/kept.check" <<'PY' || red "the vault after the way back: $(first "$T/kept.check")"
import sys
before, after, act = [l.rstrip("\n") for l in open(sys.argv[1])], [l.rstrip("\n") for l in open(sys.argv[2])], sys.argv[3]
why = []
gone = [l for l in before if not l.startswith("went_back=") and l not in after]
if gone: why.append(f"{len(gone)} lines of the company's record, notes or turns read otherwise: {gone[0][:80]}")
new = [l for l in after if l not in before]
notes = [l for l in new if l.startswith("note ")]
if len(notes) != 1 or notes[0].split()[1] != act: why.append(f"not ONE note more, the act: {new}")
if [l for l in new if l.startswith("turn ")]: why.append("a turn more or changed")
if [l.split("=")[1].split()[0] for l in new if l.startswith("went_back=")] != [act]: why.append("the record does not keep the act")
print("; ".join(why)); sys.exit(1 if why else 0)
PY
cmp -s "$FA/places" "$T/places.0" && cmp -s "$FA/rooms" "$T/rooms.0" || red "the way back changed the places or rooms"
echo "kept: green (every note and turn of the company reads as before; ONE note more, the act ${ACT:0:12}, kept in the record)"

# loop: a scripted turn of the old loop on the scratch folder
python3 -I - "$S" > "$T/loop.out" 2> "$T/loop.err" <<'PY' || red "the old loop's turn: $(first "$T/loop.out" "$T/loop.err")"
import os, sys, time
folder = sys.argv[1]
handover = open(os.path.join(folder, "HANDOVER.md"), encoding="utf-8").read()
nxt = [l for l in handover.splitlines() if l.startswith("NEXT:")]
if not nxt or "publish the kestrel margin notes" not in nxt[0]:
    print(f"the handover the loop reads is not the new one: {nxt}"); sys.exit(1)
stamp = time.strftime("%Y-%m-%d %H:%M", time.gmtime())
with open(os.path.join(folder, "loop.log"), "a") as f:
    f.write(f"{stamp} turn started: the loop read HANDOVER.md, {nxt[0]}\n")
print(nxt[0])
PY
echo "loop: green (the old loop's scripted turn read HANDOVER.md in the scratch folder: $(cut -c1-60 "$T/loop.out"))"

# again: the way back run again writes nothing new
files "$S" "$T/s.before"; cp "$FA/lead-$CO.made" "$T/made.back"
move_company_back "$CO" "$S" > "$T/back.2" 2>&1 || red "the way back run again: $WHY $(first "$T/back.2")"
files "$S" "$T/s.after"
cmp -s "$T/s.before" "$T/s.after" || red "the way back run again wrote into the folder: $(diff "$T/s.before" "$T/s.after" | head -3 | tr '\n' ' ')"
[ "$BACK_WROTE" = 0 ] && [ "$BACK_ACT" = "$ACT" ] || red "the way back run again wrote $BACK_WROTE files, its act $BACK_ACT"
cmp -s "$FA/lead-$CO.made" "$T/made.back" || red "the way back run again changed the record"
snapshot "$CO" "$T/co.again"
cmp -s "$T/co.back" "$T/co.again" || red "the way back run again changed the vault: $(diff "$T/co.back" "$T/co.again" | head -3 | tr '\n' ' ')"
echo "again: green (run again: no file written or changed, no second act, the same record, notes and turns)"

# next: the kit's next hook start (in a folder of its own) recalls first that the company went back, and when
mkdir -p "$T/next"
kit_turn "$T/next" next "the next turn after the way back" > "$T/next.out" 2> "$T/next.err"
[ "$(jget "$T/next.out" ok)" = true ] || red "the kit's next hook start: $(jget "$T/next.out" why 2> /dev/null || first "$T/next.out" "$T/next.err")"
python3 -I - "$T/next.out" "$ACT" "$AT" > "$T/next.check" <<'PY' || red "the kit's next hook start: $(first "$T/next.check")"
import json, sys
recall, act, at = json.load(open(sys.argv[1]))["recall"].splitlines(), sys.argv[2], sys.argv[3]
why = []
if not recall or not recall[0].startswith("the vault recalls"): why.append(f"its first line is not the recall's head: {(recall or [''])[0][:160]}")
elif len(recall) < 2 or act not in recall[1] or f"went back to its folder at {at}" not in recall[1]: why.append(f"the first line it recalls does not say the company went back and when: {(recall + ['', ''])[1][:200]}")
print("; ".join(why)); sys.exit(1 if why else 0)
PY
echo "next: green (the kit's next hook start recalls first: went back to its folder at $AT, the act ${ACT:0:12})"

# return: the move-in run again, from the scratch folder, is the same person and adds nothing
cp "$S/.oneiron/kit.txt" "$T/kit.s"
snapshot "$CO" "$T/co.pre"
move "$CO" "$S"
grep -q "^the handover HANDOVER.md: already carried in as the lead's note $H_FIRST" "$T/move.$CO" || red "the move-in run again did not say the handover was carried already: $(first "$T/move.$CO")"
cmp -s "$S/.oneiron/kit.txt" "$T/kit.s" || red "the move-in run again changed the kit"
cmp -s "$FA/places" "$T/places.0" && cmp -s "$FA/rooms" "$T/rooms.0" || red "the move-in run again added a place or a room"
# what the old loop's turn added to loop.log outside is carried in, once (tools/m3/move_company_in.sh); nothing else
snapshot "$CO" "$T/co.return"
python3 -I - "$T/co.pre" "$T/co.return" > "$T/return.added" <<'PY' || red "the move-in run again: $(first "$T/return.added")"
import sys
before, after = [l.rstrip("\n") for l in open(sys.argv[1])], [l.rstrip("\n") for l in open(sys.argv[2])]
why = []
gone = [l for l in before if l not in after]
if gone: why.append(f"it changed what stood: {gone[0][:80]}")
new = [l for l in after if l not in before]
if [l for l in new if l.startswith("note ")]: why.append("it added a note")
turns = [l for l in new if l.startswith("turn ")]
carried = [l for l in new if l.startswith("carried=")]
if len(turns) != 1 or len(carried) != 1 or turns[0].split()[1] != carried[0].split("=")[1].split()[0] or not carried[0].split()[-1].startswith("loop.log@"):
    why.append(f"it added more than the old loop's new line of loop.log as one turn: {new}")
if [l for l in new if not l.startswith(("note ", "turn ", "carried="))]: why.append(f"its record changed otherwise: {new}")
print("; ".join(why)); sys.exit(1 if why else 0)
PY
cp "$FA/lead-$CO.made" "$T/made.return"
move "$CO" "$S"
snapshot "$CO" "$T/co.return2"
cmp -s "$T/co.return" "$T/co.return2" && cmp -s "$FA/lead-$CO.made" "$T/made.return" || red "the move-in run a third time added to the vault: $(diff "$T/co.return" "$T/co.return2" | head -3 | tr '\n' ' ')"
mkdir -p "$T/return"
F_SAVED=$F; F=$S
kit_turn "$T/return" next "where does the kestrel ledger stand after the way back" > "$T/return.out" 2> "$T/return.err"
F=$F_SAVED
[ "$(jget "$T/return.out" ok)" = true ] || red "the hook start after the move-in run again: $(jget "$T/return.out" why 2> /dev/null || first "$T/return.out" "$T/return.err")"
python3 -I - "$T/return.out" "$ACT" "$DECISION" "$RESULT" > "$T/return.check" <<'PY' || red "the hook start after the move-in run again: $(first "$T/return.check")"
import json, sys
recall, act, decision, result = json.load(open(sys.argv[1]))["recall"], *sys.argv[2:]
lines = recall.splitlines()
# from the recall's head on: a line before it is hook start's own (since row m3-killed-hook-start-is-closed-at-next, the
# close of the 'next' step's start, which this check leaves open, says so there)
head = next((i for i, l in enumerate(lines) if l.startswith("the vault recalls")), None)
lines = lines[head:] if head is not None else []
why = []
if head is None: why.append(f"its recall has no head line ('the vault recalls for ...'): {(recall.splitlines() or [''])[0][:160]}")
elif len(lines) < 2 or act not in lines[1]: why.append("its first recalled line is not the going back")
elif "publish the kestrel margin notes" not in lines[1]: why.append("the going back it shows does not hold the handover it took back")
for name, n in (("decision", decision), ("result", result)):
    if n not in recall: why.append(f"it does not recall the {name} {n[:12]}")
print("; ".join(why)); sys.exit(1 if why else 0)
PY
echo "return: green (the move-in run again from the scratch folder: the same person $(rec $CO person | cut -c1-12), place and room, the same kit, no note, place or room added, the handover not carried twice, the old loop's new line of loop.log carried once as one turn and nothing on a third run; its hook start recalls the going back with the handover, the decision and the result)"

# standing: co1 unchanged
snapshot co1 "$T/co1.after"
cmp -s "$T/co1.before" "$T/co1.after" || red "co1 does not read the same: $(diff "$T/co1.before" "$T/co1.after" | head -4 | tr '\n' ' ')"
echo "standing: green (co1's record, its two notes and its room's turns read the same)"

# LEFT: what the way back does not cover yet, one line a piece (also one question row of the hand-in)
n=0
left() { echo "LEFT: $1"; n=$((n + 1)); }
left "the first line: the going back is the first line of what hook start recalls, after the recall's head line ('the vault recalls for ...'); a line before that head would be hook start's own (hosts/node/src/hook.rs)"
left "a held note (q39) the lead cannot read stays inside and is not written back; a turn still open at the way back is written as it stands, marked not Complete: whether the way back should wait for it or refuse is a design choice (question row)"
left "an ask to the Owner posted in the room goes back as a turn file only: no line in ASK-THE-OWNER.md, and an answer given inside after the way back does not reach the folder"
left "a second stay: a company that moves in again after going back and goes back again records no second act (the record keeps the first) and its files go to the first dated folder"
left "a handover the old loop writes after the way back is not carried in at the next move-in: the move carries one handover once"
echo "company way back: green: the fixture company moved in, took two turns through the kit and went back by ONE command (HANDOVER.md the new handover, the notes and turns under $DIR/, the act ${ACT:0:12} at $AT recalled first); run again it wrote nothing; the move-in again the same person adding nothing; co1 unchanged; $n LEFT lines"
