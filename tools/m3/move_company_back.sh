#!/usr/bin/env bash
# move_company_back.sh: A COMPANY THAT MOVED IN GOES BACK TO ITS FOLDER BY ONE COMMAND (row m3-company-way-back).
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] bash tools/m3/move_company_back.sh <company> <folder>
# The way back of tools/m3/move_company_in.sh, in the same standing vault (M2_VAULT; ja-ocr-trial when unset), for the
# company its record lead-<company>.made beside the vault names. With the lead's own key at the seats' side of A's door it
# reads what the company has inside (the notes at its place, the turns of its room, as the lead reads them) and writes
# into <folder> what the company's own loop reads:
#   the handover  the lead's newest note of kind plan that is no going back and no file the move carried in as a note
#                 (the charter, PLAN.md: the record's carried= lines), whole, as the folder's handover: the file
#                 the move carried in (the record's handover=, HANDOVER.md or STATE.md), else HANDOVER.md. A handover
#                 file that is neither the one carried in at the move nor the vault's is the loop's own, newer: it is
#                 kept, never written over, and the line says so;
#   the rest      every note and every turn of the room as plain files under ONE dated folder, from-the-vault-<date>/:
#                 notes/<kind>-<note>.md and turns/<turn>.txt (a header of plain lines, then the text or the messages; a
#                 turn not Complete says so), and index.txt, one line each, newest first.
# Nothing in the vault is deleted or trimmed (q20). The going back is ONE recorded act: a note of the lead of kind plan,
# tagged went-back, titled "went back to its folder at <time UTC>", whose text names the handover note, the file and
# the dated folder and holds the handover's text whole; as the lead's newest plan it is the first line of what the kit's
# next hook start recalls. Its id, time and folder are kept in the record (went_back=<note> <time> <folder name>).
# Run again it records no second act and writes no file whose bytes stand there already (the same dated folder).
# The last line: "company way back green: <company>: <what was written>; the act <note> at <time>" or "company way back
# red: <the first answer not expected>". Exit 0, 1, 2. Sourced (tools/m3/company_way_back.sh), it defines
# move_company_back and does nothing else.
set -uo pipefail
M3_BACK_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
declare -F attached > /dev/null || . "$M3_BACK_HERE/../m2/attach.sh"

# BACK: what the last move_company_back did, one line; BACK_ACT its act's note, BACK_AT its time, BACK_DIR the dated folder,
# BACK_WROTE the files it wrote (0 when every one stood there already)
BACK=""; BACK_ACT=""; BACK_AT=""; BACK_DIR=""; BACK_WROTE=0
back_title="went back to its folder at "
# back_read <note> <out>: the note's text, whole, as the lead reads it
back_read() {
  lead_a call notes.brief.view --place "$COMPANY" "{\"note\":\"$1\"}" > "$2.raw" 2> "$2.err" && unwrap < "$2.raw" > "$2.json" \
    && python3 -I -c 'import json, sys; o = json.load(open(sys.argv[1])); sys.stdout.write(o["text"])' "$2.json" > "$2" 2>> "$2.err" \
    || { WHY="notes.brief.view of the note ${1:0:12} with the lead's key: $(first "$2.err" "$2.raw")"; return 1; }
}
# move_company_back <company> <folder>
move_company_back() {
  local name=$1 folder=$2 made file carried handover n
  BACK=""; BACK_ACT=""; BACK_AT=""; BACK_DIR=""; BACK_WROTE=0
  [ -d "$folder" ] || { WHY="no folder at $folder"; return 1; }
  attached "$name" || return 1
  made=$FA/lead-$name.made
  file=$(sed -n 's/^handover=[^ ]* \(.*\)$/\1/p' "$made" | tail -n 1); file=${file:-HANDOVER.md}
  carried=$(sed -n 's/^handover=\([^ ]*\) .*/\1/p' "$made" | tail -n 1)
  notes_of a "$T/back.notes" || return 1
  # the newest handover: the lead's newest plan that is no going back and no charter or plan carried in (notes.list gives
  # the newest first)
  handover=$(python3 -I -c '
import json, sys
notes, lead, title = json.load(open(sys.argv[1])), sys.argv[2], sys.argv[3]
acts = set(sys.argv[4:])
for n in notes:
    if n["kind"] == "plan" and n["writer"] == lead and n["note"] not in acts and not (n.get("title") or "").startswith(title):
        print(n["note"]); break' "$T/back.notes" "$LEAD" "$back_title" $(sed -n -e 's/^went_back=\([^ ]*\) .*/\1/p' -e 's/^carried=\([^ ]*\) .*/\1/p' "$made")) \
    || { WHY="the notes of $name could not be read: $(first "$T/back.notes")"; return 1; }
  [ -z "$handover" ] || back_read "$handover" "$T/back.handover" || return 1
  # the act: once
  if grep -q '^went_back=' "$made"; then
    BACK_AT=$(sed -n 's/^went_back=[^ ]* \(.* UTC\) [^ ]*$/\1/p' "$made" | tail -n 1)
    BACK_ACT=$(sed -n 's/^went_back=\([^ ]*\) .*/\1/p' "$made" | tail -n 1)
    BACK_DIR=$(sed -n 's/^went_back=.* UTC \([^ ]*\)$/\1/p' "$made" | tail -n 1)
    BACK="the going back stands recorded already ($BACK_ACT at $BACK_AT): no second act"
  else
    BACK_AT=$(date -u '+%Y-%m-%d %H:%M:%S UTC'); BACK_DIR=from-the-vault-${BACK_AT:0:10}
    python3 -I - "$T/back.act" "$BACK_AT" "$file" "$BACK_DIR" "$handover" "$T/back.handover" "$back_title" <<'PY' || { WHY="the act's text could not be made"; return 1; }
import json, sys
out, at, file, folder, note, path, title = sys.argv[1:]
text = open(path, encoding="utf-8", errors="replace").read() if note else ""
said = (f"The company went back to its folder at {at}, by the way back (tools/m3/move_company_back.sh). Its newest handover, the note {note}, "
        f"is the folder's {file}; the notes and turns it made inside are plain files under {folder}/. Nothing in the vault was deleted.\n"
        if note else f"The company went back to its folder at {at}, by the way back. It had no handover inside; the notes and turns it made inside are plain files under {folder}/. Nothing in the vault was deleted.\n")
if note: said += "\nThe handover it took back, whole:\n\n" + text
json.dump({"kind": "plan", "title": title + at, "text": said, "tags": ["went-back"], "about": [],
           "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None},
          open(out, "w"))
PY
    lead_a call notes.create --place "$COMPANY" "$(cat "$T/back.act")" > "$T/back.made" 2> "$T/back.made.err" && [ "$(jget "$T/back.made" answer)" = done ] \
      || { WHY="the going back was not recorded as the lead's note: $(first "$T/back.made.err" "$T/back.made")"; return 1; }
    BACK_ACT=$(unwrap < "$T/back.made" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null)
    [ -n "$BACK_ACT" ] || { WHY="notes.create of the going back named no note: $(first "$T/back.made")"; return 1; }
    printf 'went_back=%s %s %s\n' "$BACK_ACT" "$BACK_AT" "$BACK_DIR" >> "$made"
    BACK="the going back recorded: the lead's note $BACK_ACT at $BACK_AT"
    notes_of a "$T/back.notes" || return 1
  fi
  # the texts of every note, then the files
  room_of a "$T/back.room" || return 1
  mkdir -p "$T/back.texts"
  for n in $(python3 -I -c 'import json, sys; [print(n["note"]) for n in json.load(open(sys.argv[1]))]' "$T/back.notes"); do
    back_read "$n" "$T/back.texts/$n" || return 1
  done
  [ -z "$carried" ] || [ -f "$T/back.texts/$carried" ] || back_read "$carried" "$T/back.texts/$carried" || return 1
  python3 -I - "$folder" "$file" "$BACK_DIR" "$T/back.notes" "$T/back.room" "$T/back.texts" "$handover" "$carried" > "$T/back.wrote" 2> "$T/back.wrote.err" <<'PY' \
    || { WHY="the files could not be written into the folder: $(first "$T/back.wrote.err" "$T/back.wrote")"; return 1; }
import datetime, json, os, sys
folder, file, dated, notes, room, texts, handover, carried = sys.argv[1:]
notes, room = json.load(open(notes)), json.load(open(room))
text = lambda n: open(os.path.join(texts, n), encoding="utf-8", errors="replace").read()
wrote, said = [], []
def put(path, body):
    # a file is written only when its bytes are not there already
    data = body.encode("utf-8")
    try:
        if open(path, "rb").read() == data: return
    except FileNotFoundError:
        pass
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".new", "wb") as f: f.write(data)
    os.replace(path + ".new", path)
    wrote.append(os.path.relpath(path, folder))
flat = lambda s: " ".join(str(s).split())
def when(ms):
    # a stamp of the vault (milliseconds since 1970) with its time in UTC beside it
    try: return f"{ms} ({datetime.datetime.fromtimestamp(int(ms) / 1000, datetime.timezone.utc):%Y-%m-%d %H:%M:%S} UTC)"
    except (TypeError, ValueError, OverflowError): return str(ms)
index = []
for n in notes:
    name = f"notes/{n['kind']}-{n['note']}.md"
    head = [f"note: {n['note']}", f"kind: {n['kind']}", f"title: {flat(n.get('title') or '')}", f"writer: {n['writer']}",
            f"written: {when(n.get('written'))}", f"version: {json.dumps(n.get('version'), sort_keys=True)}"]
    put(os.path.join(folder, dated, name), "\n".join(head) + "\n\n" + text(n["note"]))
    index.append(f"{name}  {flat(n.get('title') or '')}")
for t in reversed(room):
    name = f"turns/{t['turn']}.txt"
    head = [f"turn: {t['turn']}", f"author: {t['row']['author']}", f"at: {when(t['row'].get('at'))}", f"end: {t['end']}"]
    if t["end"] != "Complete": head.append("this turn is not Complete: it was open (or its end not kept) when the company went back")
    body = "\n".join(head) + "\n"
    for i, m in enumerate(t["messages"], 1):
        body += f"\n--- message {i}\n" + (m.get("text") or json.dumps(m, sort_keys=True, ensure_ascii=False)) + "\n"
    put(os.path.join(folder, dated, name), body)
    index.append(f"{name}  {t['end']} turn of {t['row']['author'][:12]}")
put(os.path.join(folder, dated, "index.txt"), "\n".join(index) + "\n")
target = os.path.join(folder, file)
if handover:
    new = text(handover).encode("utf-8")
    try:
        now = open(target, "rb").read()
    except FileNotFoundError:
        now = None
    old = text(carried).encode("utf-8") if carried else None
    if now is None or now == old or now == new:
        put(target, text(handover)); said.append(f"{file} from the note {handover}")
    else:
        said.append(f"{file} kept: the folder's own is newer than the move and the vault's (the vault's stands in {dated}/notes)")
else:
    said.append(f"no handover inside: {file} untouched")
print(json.dumps({"wrote": wrote, "count": len(wrote), "said": "; ".join(said), "notes": len(notes), "turns": len(room)}))
PY
  BACK_WROTE=$(jget "$T/back.wrote" count)
  BACK="$BACK; $(jget "$T/back.wrote" said); $(jget "$T/back.wrote" notes) notes and $(jget "$T/back.wrote" turns) turns under $BACK_DIR/; $BACK_WROTE files written"
  echo "$BACK"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
NAME=""; FOLDER=""
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
for a in "$@"; do
  case "$a" in -*) usage ;; *) if [ -z "$NAME" ]; then NAME=$a; elif [ -z "$FOLDER" ]; then FOLDER=$a; else usage; fi ;; esac
done
[ -n "$NAME" ] && [ -n "$FOLDER" ] || usage
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-way-back.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if trial_vault && move_company_back "$NAME" "$FOLDER" > "$T/said"; then
  echo "company way back green: $NAME: $(cat "$T/said")"
  exit 0
fi
echo "company way back red: ${WHY:-no answer}"; exit 1
