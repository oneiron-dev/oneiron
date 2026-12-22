#!/usr/bin/env bash
# move_resident_in.sh: A RESIDENT MOVES INTO A STANDING VAULT BY ONE COMMAND (row m3-resident-moves-in-by-one-command; the
# owner's line 4: the continuity of the house's people is the Engine itself).
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] [M3_MAX_FILE_BYTES=<bytes>] bash tools/m3/move_resident_in.sh [--harness <kind>] [--memory <folder>]... [--working <folder>]... [--into <folder>] <resident> <folder>
#   by a saved definition: the same with --definition <REF> (BY A SAVED DEFINITION, below)
# The vault is the standing vault named by M2_VAULT (tools/m2/attach.sh trial_vault; ja-ocr-trial when unset). With the
# Owner's key at A's door it makes, as tools/m2/attach.sh does: the resident's person (an agent, a member at its own place
# and no further), its OWN place, its ONE room there and its key folder lead-<resident> beside the vault on A and on B;
# the Owner registers there the kinds `memory` and `document`, open to whoever reads the place (level vault, as attach's
# plan, decision and result are). THE MOVE SETS NO LEVEL OF ITS OWN (row move-carries-in-at-the-kinds-own-level; checked by
# tools/m3/move_resident_open_level_check.sh): each note takes the level its kind has in the vault (the Setting
# notes.kind.level). So a kind that stands there already is left as it stands, and a journal, of the shipped kind diary,
# stays the resident's and the Owner's alone. Then, with the RESIDENT'S OWN KEY at the seats' side of A's door, it carries
# the folder's memory in as the resident's own notes (source Imported), titled "carried <path in the folder>" and its text
# the file's whole:
#   HANDOVER.md (or handover.md)       one note of kind plan: the first line of every hook start's recall;
#   STATE.md                           the plan when there is no HANDOVER.md, else a note of kind observation;
#   PROGRESS.md                        one note of kind observation;
#   memory/*.md (not MEMORY.md, the index of the others)   one note of kind memory each, and so the *.md of every
#                                      folder named by --memory (outside the folder);
#   JOURNAL.md, journal/*.md           one note of kind diary each (the shipped kind: no Dreamer extraction).
# THE STANDING WORDS, THE ASKS AND THE LETTERS (row m3-resident-move-takes-words-and-asks; q108's lacks 3, 7 and 8):
#   CHARTER.md, CLAUDE.md, AGENTS.md, GEMINI.md, BRIEF.md (any case)   the standing words a harness reads from a file of
#                                      its own: ONE note of the resident, kind plan tagged charter, titled "charter: <the
#                                      files>, carried in at the move", each file's text whole under one line that names
#                                      it, carried before the plan, so that hook start shows it as a company's charter is
#                                      shown, whole, in any harness, and the handover stays the newest plan;
#   ASK-THE-OWNER.md, (THE-)OWNER-ASKS.md   the resident's asks to the Owner: its turn in its room addressed to the
#                                      Owner, as the company's move carries a company's (an ask he reads by talk.read.asks);
#   ASK-FROM-<who>*.md, REQUEST(S)-FROM-<who>*.md, <who>-ASKS.md   an ask to the resident, or the asks between it and
#                                      one who is not in the vault: a turn of the Owner in the room, addressed to nobody;
#   ASK-<who>*.md, REQUEST(S)-<who>*.md   the resident's own ask to one who is not in the vault: its turn, addressed to
#                                      nobody;
#   FROM-<who>*.md, ORDER-*.md          a letter or an order to the resident: a turn of the Owner in the room;
#   ANSWER-TO-<who>*.md, ANSWER-*.md   the resident's letter: its own turn in the room.
# Turn classification and the list of claimed sources come from the resident letter reader.
# Each turn's first line names its file, its sender (or to whom it went) and its date (the name's eight digits, else
# the file's time), then the text whole (a file over 48 KiB in pieces cut at a line's end), oldest first; a carried ask
# is a record: it starts nothing and notifies nobody. Each is kept in the record (carried=<turn> <file>:<its sha256, 16
# digits>[#<piece> of <pieces>]); a run again posts only a file not carried yet or changed since.
# A MEMORY FOLDER AS THE OWNER GIVES IT (row move-takes-the-memory-flag-as-given, which ends the refusal of row
# m3-resident-move-memory-only-from-page): --memory is the Owner's own act of access, so each real folder given by it is
# taken alike, named on the resident's page or not, and the move says which. A symlink is named and not followed; what
# does not open as a folder ends the move before anything is made; the command line takes no folder from the environment
# (MEMORY_DIRS counts when sourced). The resident's page is its standing words above (CHARTER.md,
# CLAUDE.md, AGENTS.md, GEMINI.md, BRIEF.md at the folder's top), and a memory folder stands on it by ONE line form:
#   memory folder: <the folder's whole path>
# One that only the page names is not carried: the move says so, and the one command it prints last gives it. The page
# stays the gate of a --working folder (below): one it does not name is refused by name before anything is made, nothing
# of it is copied, and the refusal names the line that would allow it and the page's file. A folder the page names is
# taken by --memory as before: READ ONLY, its files of any size. For a Claude Code seat whose page names no memory folder
# the move PROPOSES one and prints it: <config>/projects/<the seat's folder, each character not a letter or digit (so
# each /) as ->/memory, <config> being CLAUDE_CONFIG_DIR, else ~/.claude; it says whether that folder is there and how
# many files it holds at its top, opens no file in it, copies nothing and goes on with the move.
# For work beyond the top, use the same page and a matching --working <folder> (repeatable; WORKING_DIRS when sourced):
#   working folder: <the nested folder's whole path>
# Each grants that directory's files, not its siblings or children. Keep the built-in memory/*.md and journal/*.md.
# Other branches: one not-carried count from metadata only. No content read, not even by the first --into copy.
# It writes the resident's kit, as tools/m2/attach.sh prints it for the harness (<kind>: claude-code, antigravity, codex,
# grok or sol; claude-code when none is named), into <folder>/.oneiron/kit.txt (mode 600; the keys' paths, never a key) and
# prints the resident's start line: the hooks' variables and hook line 1. It starts no resident, switches none, reads no
# other folder. The start passes the harness and ONEIRON_MODEL (unknown if absent); the move picks no model.
# Every remaining work text in the admitted roots becomes a note of kind document. Non-inputs are reported by name and cause.
# NO FILE LEFT OUT IN SILENCE (row move-drops-no-file-in-silence): a file goes in whole, whatever its size. Each one
# that does not is named with its cause on a line of its own, `not carried: "<its path>" <cause>`: binary (NUL), non-UTF-8,
# symlink, not a regular file, not Markdown (in a memory folder), a private name, the memory index, or over a ceiling. There
# is a ceiling only where someone set one: M3_MAX_FILE_BYTES=<bytes> for this move (unset or 0: none), or the vault's own
# Setting notes.note.max_bytes. "left out for their size: <n>" counts those of the two ceilings, each named above it. A file
# the vault does not take within M1_CALL_SECS (60 s when unset) ends the move red, named; a run again goes on from there.
# Run again: the same person, place and room. The note writer decides which carried sources changed.
# THE OLD SEAT STAYS WHOLE, THE ONE COMMAND AND THE WAY BACK (row m3-resident-move-command-and-way-back; the Orchestrator's
# ruling of 8 Dec 16:54: the real move happens only while the old seat stays whole as the way back, its folder and its
# memory folder untouched). With --into <folder> (INTO when sourced) the new seat gets a folder of its own: the move reads
# the old seat's folder and the memory folders only and writes nothing into them; at the first move into it, it copies
# the admitted part of the old folder into the new one (bytes, modes and times; a file that stands there already is never written over) and
# marks it (.oneiron/copied-from); the kit goes into <the new folder>/.oneiron/kit.txt and the start line works there.
# A run again copies nothing (the new seat's own changes stay). A new folder that is the old one, lies inside it or
# holds it, or lies inside a memory folder, is refused by name (resident.into_the_old_seat) before anything is made.
# Without --into the kit goes into the folder, as before. After every green move it prints, last, the ONE command of
# the real move as a hand types it (each value a place-holder <...>, but --memory with each path taken or standing on the
# page, and --working with each on the page; omit each flag when its kind has none) and under it the way back in three lines: what stays where, what is left
# in the vault (nothing is closed or deleted) and the one act that returns the resident to the old seat: the way back,
# tools/m3/move_resident_back.sh (row m3-resident-way-back-runs-as-typed), which writes out what the new seat wrote. The
# move keeps for it in the record lead-<resident>.made: old_seat=, new_seat=, memory_folder= (each line once) and
# moved_at=<milliseconds> of the first green move.
# BY A SAVED DEFINITION (row moves-use-the-definition-kit): --definition <REF> beside the arguments above, or a caller's
# move_resident_in <resident> <folder> [<REF>]. REF is one JSON argument, {"place":PLACE,"definition":ID,"version":N}: the
# saved version's place object, the definition's whole id and the saved version's number. It goes on as it came, as the
# second argument of attach, which alone reads and admits it and returns the seat's harness and model. So no --harness is
# needed, and neither a --harness, its default nor the caller's ONEIRON_MODEL stands in for them; what depends on the
# harness (Claude Code's proposed memory folder, the kit's form) is chosen once attach has returned. The kit, written where
# the seat works, and the start line name that one pair, and the one command names --definition with its REF in the
# place of --harness; a seat of the vault's own loop gets its native handoff where the start line stands. A caller that
# sources this file has its own HARNESS and ONEIRON_MODEL back after the move, as they stood.
# The last line but those is "resident move-in green: <resident>: person <p>, place <pl>, room <r>, <n> notes carried
# now, <k> carried before"; a refusal's last line is "resident move-in red: <the first answer not expected>". Exit 0, 1, 2.
# Sourced (tools/m3/resident_moves_in.sh), it defines move_resident_in and does nothing else.
set -uo pipefail
M3_RES_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
. "$M3_RES_HERE/../m2/attach.sh"
# shellcheck source=definition_move.sh
. "$M3_RES_HERE/definition_move.sh"

M3_MEMORY_KIND='{"kind":"memory","name":"Memory","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
# THE STATE, THE PROGRESS AND THE MEMORY WHEREVER THEY LIE (row m3-resident-move-takes-state-and-memory; q108's lacks 4 to
# 6): STATE.md is taken as the company's move takes it, the plan when there is no HANDOVER.md (with both, HANDOVER.md is
# the plan and STATE.md a note of kind observation the seat finds); PROGRESS.md a note of kind observation; and memory
# from every folder named by --memory <folder> (repeatable; MEMORY_DIRS when sourced: a harness keeps a seat's memory
# outside its folder) besides memory/ in the folder, its *.md but the index MEMORY.md, titled "carried memory of
# <folder's name>/<file>".
declare -p MEMORY_DIRS > /dev/null 2>&1 || MEMORY_DIRS=()
declare -p WORKING_DIRS > /dev/null 2>&1 || WORKING_DIRS=()
RES_KIT=$M3_RES_HERE/../../kits/resident
. "$RES_KIT/notes.sh" || return 1 2>/dev/null || exit 1
M3_DOCUMENT_KIND='{"kind":"document","name":"Document","extraction":"disabled","level":"vault","retention":"durable","archive_after_days":null}'

# Read both kinds of folder with the same anchored line, in standing-page order.
page_folders() {
  python3 -I - "$1" "$T/page.memory" "$T/page.working" 2> "$T/page.memory.err" <<'PY'
import os, re, sys
folder = sys.argv[1]
ORDER = ("CHARTER.MD", "CLAUDE.MD", "AGENTS.MD", "GEMINI.MD", "BRIEF.MD")
page = sorted((f for f in os.listdir(folder) if f.upper() in ORDER and not os.path.islink(os.path.join(folder, f)) and os.path.isfile(os.path.join(folder, f))), key=lambda f: (ORDER.index(f.upper()), f))
with open(sys.argv[2], 'w') as memory, open(sys.argv[3], 'w') as working:
    for f in page:
        for dest in memory, working: print("page", f, file=dest)
    for f in page:
        with open(os.path.join(folder, f), encoding="utf-8", errors="replace") as src:
            for l in src:
                m = re.fullmatch(r"\s*(memory|working) folder: (/.*?)\s*", l.rstrip("\n"))
                if m: print(f"{f}\t{m[2]}", file=memory if m[1] == 'memory' else working)
PY
}
# The page gates --working alone, with a corrective line. A --memory folder is taken as given: MEMORY_SAID says of each
# whether the page names it too, MEMORY_TAKEN holds the whole path of each one taken. Only memory has a proposal.
MEMORY_SAID=""; MEMORY_TAKEN=()
folders_from_page() {
  local folder=$1 type=$2 page=$T/page.$2 f pf d rd p named off="" taken="" given cfg prop n
  shift 2
  [ "$type" = working ] || MEMORY_TAKEN=()
  # the page's file a line is proposed for: the one that names such a folder already, else BRIEF.md, else the first
  pf=$(grep -v '^page ' "$page" | cut -f1 | head -1)
  [ -n "$pf" ] || pf=$(sed -n 's/^page //p' "$page" | grep -ix brief.md | head -1)
  [ -n "$pf" ] || pf=$(sed -n 's/^page //p' "$page" | head -1); pf=${pf:-BRIEF.md}
  for d in "$@"; do
    if [ -z "$d" ]; then
      [ "$type" = memory ] && continue
      WHY="resident.working_not_on_page: empty --working path"; return 1
    fi
    rd=$(cd "$d" 2> /dev/null && pwd -P) || rd=$d
    named=""
    while IFS=$'\t' read -r f p; do
      [ "$f" != "${f#page }" ] && continue
      { [ "$p" = "$d" ] || [ "$(cd "$p" 2> /dev/null && pwd -P)" = "$rd" ]; } && { named=$f; break; }
    done < "$page"
    if [ "$type" = memory ]; then
      given=$(cd "$d" 2> /dev/null && pwd) || { WHY="the memory folder given by --memory does not open as a folder: $d; nothing of it was copied and nothing was made"; return 1; }
      taken="$taken$rd"$'\n'
      # the inventory follows no symlink, so none is said to be taken
      [ ! -L "$given" ] || { MEMORY_SAID="${MEMORY_SAID}the memory folder $d: a symlink, not followed, so nothing of it is carried; --memory $rd would take its folder"$'\n'; continue; }
      MEMORY_TAKEN+=("$given")
      [ -n "$named" ] || { MEMORY_SAID="${MEMORY_SAID}the memory folder $d: given by --memory directly, not named on the resident's page, taken READ ONLY"$'\n'; continue; }
    fi
    if [ -n "$named" ]; then
      [ "$type" = memory ] || continue
      taken="$taken$rd"$'\n'; MEMORY_SAID="${MEMORY_SAID}the memory folder $d: named on the resident's page ($named), taken READ ONLY, at most 1 MiB a file"$'\n'
    else off="$off \"$type folder: $d\""; fi
  done
  if [ -n "$off" ]; then
    p=$(sed -n 's/^page //p' "$page" | paste -sd, - | sed 's/,/, /g'); p=${p:-the folder holds none of its files}
    WHY="resident.working_not_on_page: the working folder given by --working is not named on the resident's page ($p); nothing of it was copied and nothing was made. The line$off on the page ($pf) would allow it"
    return 1
  fi
  [ "$type" = memory ] || return 0
  while IFS=$'\t' read -r f p; do
    [ "$f" != "${f#page }" ] && continue
    rd=$(cd "$p" 2> /dev/null && pwd -P) || rd=$p
    grep -qxF -- "$rd" <<< "$taken" || MEMORY_SAID="${MEMORY_SAID}the memory folder $p: named on the resident's page ($f) and not given by --memory, so not carried"$'\n'
  done < "$T/page.memory"
  if [ -z "$(grep -v '^page ' "$T/page.memory")" ] && [ "${HARNESS:-claude-code}" = claude-code ]; then
    cfg=${CLAUDE_CONFIG_DIR:-${HOME:+$HOME/.claude}}
    if [ -z "$cfg" ]; then MEMORY_SAID="${MEMORY_SAID}the memory folder proposed: none (no CLAUDE_CONFIG_DIR and no HOME to find Claude Code's config folder by)"$'\n'
    else
      prop=$cfg/projects/$(printf '%s' "$folder" | sed 's/[^A-Za-z0-9]/-/g')/memory
      rd=$(cd "$prop" 2> /dev/null && pwd -P) || rd=$prop
      grep -qxF -- "$rd" <<< "$taken" && return 0   # given by --memory already: nothing left to propose
      if [ -d "$prop" ]; then n=$(find "$prop" -mindepth 1 -maxdepth 1 -type f 2> /dev/null | wc -l); n="it is there and holds $n files at its top"
      else n="it is not there"; fi
      MEMORY_SAID="${MEMORY_SAID}the memory folder proposed (Claude Code; the page names none): $prop: $n; no file in it opened, nothing of it copied; --memory $prop would take it"$'\n'
    fi
  fi
  return 0
}

memory_from_page() {
  MEMORY_SAID=""
  page_folders "$1" || { WHY="the resident's page could not be read: $(first "$T/page.memory.err")"; return 1; }
  folders_from_page "$1" working "${WORKING_DIRS[@]}" && folders_from_page "$1" memory "${MEMORY_DIRS[@]}"
}

# The charter is one carried source. Use the same write path as individual notes.
CHARTER_SAID=""
carry_charter() {
  local folder=$1 n title
  python3 -I - "$folder" "$T/charter.args" "$T/charter.text" 2> "$T/charter.err" <<'PY' || { WHY="the standing words of the folder could not be read: $(first "$T/charter.err")"; return 1; }
import json, os, sys
folder, args, text = sys.argv[1:]
ORDER = ("CHARTER.MD", "CLAUDE.MD", "AGENTS.MD", "GEMINI.MD", "BRIEF.MD")
top = sorted(json.load(open(os.path.join(os.path.dirname(args), 'res.pages'))), key=lambda f: (ORDER.index(f.upper()), f))
parts = []
for f in top:
    t = open(os.path.join(folder, f), encoding="utf-8", errors="replace").read()
    parts.append(f"# {f}: standing words, carried in at the move\n\n{t}" + ("" if t.endswith("\n") else "\n"))
open(text, "w", encoding="utf-8").write("\n".join(parts))
open(args, "w", encoding="utf-8").write(json.dumps({"kind": "plan", "title": f"charter: {', '.join(top)}, carried in at the move", "tags": ["charter"], "about": [],
    "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
    "source": "Imported", "written_from": [], "origin": None}, ensure_ascii=False) if top else "")
PY
  [ -s "$T/charter.args" ] || { CHARTER_SAID="no standing words in the folder"; return 0; }
  title=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["title"])' "$T/charter.args")
  carry_one "$T/charter.text" "$title" "$T/charter.args" || return 1
  [ "$ACTION" != refused ] || { WHY="not carried: $title ($WHY)"; return 1; }   # no seat without its standing words
  if [ "$ACTION" = before ]; then CHARTER_SAID="carried before ($title)"
  else CHARTER_SAID="carried now as the resident's note $NOTE, tagged charter ($title)"; fi
}

# carry_words <resident> <folder>: the folder's asks, requests and letters as turns in the resident's room, each file
# (each piece) once by the record's carried= lines. WORDS_SAID: what was done
WORDS_SAID=""
carry_words() {
  local name=$1 folder=$2 made=$FA/lead-$1.made list=$T/words.$1 i who rk key args head="" got posts=0
  while IFS=$'\t' read -r -u 3 i who key; do
    args=$(cat "$list.$i.args")
    if [ -z "$head" ]; then
      oa call talk.read.room --place "$COMPANY" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":1}" > "$list.room" 2> "$list.room.err" < /dev/null \
        && head=$(unwrap < "$list.room" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["head"]))' 2> /dev/null) && [ -n "$head" ] \
        || { WHY="the Owner's read of the resident's room gave no head: $(first "$list.room.err" "$list.room")"; return 1; }
    fi
    "$who" call talk.turn.post --place "$COMPANY" "${args/\"@HEAD@\"/$head}" > "$list.$i.out" 2> "$list.$i.err" < /dev/null && [ "$(jget "$list.$i.out" answer)" = done ] \
      && got=$(unwrap < "$list.$i.out" | python3 -I -c 'import json, sys; d = json.load(sys.stdin); print(d["turn"], json.dumps(d["head"]))' 2> /dev/null) && [ -n "$got" ] \
      || { WHY="${key%%:*} was not carried into the resident's room: $(first "$list.$i.err" "$list.$i.out")"; return 1; }
    head=${got#* }; got=${got%% *}; posts=$((posts + 1))
    printf 'carried=%s %s\n' "$got" "$key" >> "$made" || return 1
  done 3< "$list.items"
  # Only before the first poll: acknowledge this import's recorded posts, never the live head.
  local total receipt
  awk '/^carried=/ {sub(/^carried=/, "", $1); ids[++n]=$1}
       $1 ~ /^held=/ && $2=="resident-taken" {seen=$3}
       END {if (seen+0>n+0) exit 1; for(i=seen+1;i<=n;i++) print ids[i]}' "$made" > "$list.pending" \
    || { WHY="the carried turns could not be read"; return 1; }
  if [ -s "$list.pending" ]; then
    total=$(awk '/^carried=/ {n++} END {print n+0}' "$made") || return 1
    args='{"kind":"observation","title":"history carried at the move","tags":["wake-taken"],"about":[],
      "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
    oa call notes.create --place "$COMPANY" "$args" --stdin text < "$list.pending" > "$list.taken" 2> "$list.taken.err" \
      && [ "$(jget "$list.taken" answer)" = done ] \
      && receipt=$(unwrap < "$list.taken" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["note"] or "")') && [ -n "$receipt" ] \
      || { WHY="the carried turns were not marked taken"; return 1; }
    printf 'held=%s resident-taken %s\n' "$receipt" "$total" >> "$made" || return 1
  fi
  WORDS_SAID="$posts turns carried in now (of $(cat "$list.files" 2> /dev/null || echo 0) files of asks, requests and letters; a file carried before is not carried again)"
}

# THE NEW SEAT'S FOLDER (--into; INTO when sourced). into_seat <old folder>: NEW_SEAT, the folder the new seat works in (the
# old folder when INTO is empty); refused (WHY: resident.into_the_old_seat ...) when it is the old folder, lies inside it
# or holds it, or lies inside a memory folder given or named on the page. It makes nothing.
declare -p INTO > /dev/null 2>&1 || INTO=""
NEW_SEAT=""; NEW_SEAT_SAID=""
into_seat() {
  local folder=$1 why
  NEW_SEAT=$folder; NEW_SEAT_SAID=""
  [ -n "${INTO:-}" ] || return 0
  NEW_SEAT=$(python3 -I -c 'import os, sys; print(os.path.realpath(sys.argv[1]))' "$INTO") && [ -n "$NEW_SEAT" ] || { WHY="the new seat's folder $INTO could not be read"; return 1; }
  why=$(python3 -I - "$NEW_SEAT" "$folder" "$T/page.memory" "${MEMORY_DIRS[@]}" <<'PY'
import os, sys
seat, old, page, mems = sys.argv[1], os.path.realpath(sys.argv[2]), sys.argv[3], sys.argv[4:]
mems += [l.rstrip("\n").split("\t", 1)[1] for l in open(page, encoding="utf-8") if "\t" in l and not l.startswith("page ")]
def inside(a, b): return a == b or a.startswith(b.rstrip("/") + "/")
if inside(seat, old) or inside(old, seat): print("the old seat's folder"); sys.exit()
for m in mems:
    if m and inside(seat, os.path.realpath(m)): print("a memory folder of the old seat"); sys.exit()
PY
) || { WHY="the new seat's folder could not be held against the old seat's"; return 1; }
  [ -z "$why" ] || { WHY="resident.into_the_old_seat: the new seat's folder $NEW_SEAT is, lies inside or holds $why; the move writes nothing into the old seat, so nothing was made"; return 1; }
}
# seat_copy <old folder>: at the first move into NEW_SEAT, only paths inventoried for copy (bytes, modes and times; a file
# that stands there already is never written over), then NEW_SEAT/.oneiron/copied-from; a run again copies nothing
seat_copy() {
  local folder=$1
  [ "$NEW_SEAT" != "$folder" ] || return 0
  if [ -f "$NEW_SEAT/.oneiron/copied-from" ]; then NEW_SEAT_SAID="the new seat's folder $NEW_SEAT: copied at the first move, nothing copied again"; return 0; fi
  mkdir -p "$NEW_SEAT" || { WHY="the new seat's folder $NEW_SEAT could not be made"; return 1; }
  NEW_SEAT_SAID=$(python3 -I - "$folder" "$NEW_SEAT" "$T/res.copy" 2> "$T/seat.copy.err" <<'PY'
import json, os, shutil, sys
old, new, manifest = sys.argv[1:]
made = kept = 0; stats = []
# Sorted relative paths, parents before children. Do not re-walk the old seat.
for rel in json.load(open(manifest)):
    s, t = os.path.join(old, rel), os.path.join(new, rel)
    if os.path.islink(s):
        if not os.path.lexists(t): os.symlink(os.readlink(s), t); made += 1
        else: kept += 1
    elif os.path.isdir(s):
        if not os.path.lexists(t): os.mkdir(t); stats.append((s, t))
        elif os.path.islink(t) or not os.path.isdir(t): sys.exit("cannot copy into " + t)
    elif os.path.lexists(t): kept += 1
    else: shutil.copy2(s, t); made += 1
for s, t in reversed(stats): shutil.copystat(s, t)   # a folder's mode and time once its files are in
print(f"the new seat's folder {new}: the old seat's folder copied into it, {made} files" + (f", {kept} there already kept as they were" if kept else "") + "; nothing written into the old one")
PY
) || { WHY="the old seat's folder did not copy into the new seat's folder $NEW_SEAT: $(first "$T/seat.copy.err")"; return 1; }
  mkdir -p "$NEW_SEAT/.oneiron" && chmod 700 "$NEW_SEAT/.oneiron" && printf '%s\n' "$folder" > "$NEW_SEAT/.oneiron/copied-from" \
    || { WHY="the new seat's folder $NEW_SEAT/.oneiron could not be marked"; return 1; }
}
# one_command_said: ONE_COMMAND, the lines a green move prints last: the one command of the real move as a hand types
# it (the memory folders taken and the page's others, the page's working folders; <REF>, when one is given, in the place of
# the harness) and the way back in three lines
ONE_COMMAND=""
one_command_said() {
  local mems="" flags="" m p rd seen="" seat="--harness <claude-code|antigravity|codex|grok>"
  [ -z "${1:-}" ] || seat="--definition $(printf %q "$1")"
  while IFS= read -r m; do
    [ -n "$m" ] || continue
    rd=$(cd "$m" 2> /dev/null && pwd -P) || rd=$m
    grep -qxF -- "$rd" <<< "$seen" && continue   # one folder once, however it is written
    seen="$seen$rd"$'\n'; m=$(printf %q "$m"); mems="$mems $m"; flags="$flags --memory $m"
  done < <(printf '%s\n' "${MEMORY_TAKEN[@]}"; grep -v '^page ' "$T/page.memory" | cut -f2-)
  local work=""
  while IFS=$'\t' read -r p m; do
    [ "$p" != "${p#page }" ] && continue
    m=$(printf %q "$m")
    case " $work " in *" $m "*) ;; *) work="$work $m"; flags="$flags --working $m" ;; esac
  done < "$T/page.working"
  mems=${mems# }
  ONE_COMMAND="the one command of the real move, as a hand types it (each <...> a place-holder; $([ -n "$mems" ] && echo "--memory with each memory folder given or named on the page" || echo "the page names no memory folder, so no --memory")):"$'\n'
  ONE_COMMAND+="M2_VAULT=<the standing vault> bash tools/m3/move_resident_in.sh $seat$flags --into <the new seat's folder, outside the old one> <the resident's name> <the old seat's folder>"$'\n'
  ONE_COMMAND+="the way back, the old seat whole:"$'\n'
  ONE_COMMAND+="- what stays where: the old seat's folder$([ -n "$mems" ] && echo " and its memory folder $mems are only read, never written: they stay as they were" || echo " is only read, never written: it stays as it was"); the new seat works in a folder of its own, a copy of the admitted work, its kit in .oneiron/kit.txt there"$'\n'
  ONE_COMMAND+="- in the vault nothing is closed or deleted: the resident's person, its own place and room and what was carried in stay, each note at its kind's level"$'\n'
  ONE_COMMAND+="- the one act back: M2_VAULT=<the standing vault> bash tools/m3/move_resident_back.sh <the resident's name> --out <a new folder, outside the old seat> writes out what the new seat wrote in the vault (its notes, its turns, its open tasks) and prints the old seat's start line; start the old seat in its own folder by it and start the new seat no more"
}

# kind_at <kind> <its form>: the kind registered at the resident's place. One that stands there already with other defaults
# (an earlier move's, or the Owner's own) is left as it stands: its level is the vault's to say. KINDS_SAID: each such kind
KINDS_SAID=""
kind_at() {
  local level
  if ask "notes.kind.register of the kind $1 at the resident's place on A" "$T/kind.$1" oa call notes.kind.register --place "$COMPANY" "$2"; then
    [ "$(jget "$T/kind.$1" answer)" = done ] && return 0
    WHY="notes.kind.register of the kind $1 at the resident's place did not answer done: $(first "$T/kind.$1")"; return 1
  fi
  grep -q 'notes.refused_by_rule' "$T/kind.$1.err" && oa call notes.kind.list --place "$COMPANY" null > "$T/kinds" 2> "$T/kinds.err" \
    && level=$(unwrap < "$T/kinds" | python3 -I -c 'import json, sys; print(next(k["level"] for k in json.load(sys.stdin) if k["kind"] == sys.argv[1]))' "$1" 2> /dev/null) \
    && [ -n "$level" ] || return 1
  WHY=""; KINDS_SAID="${KINDS_SAID}the kind $1 stands at the resident's place already, at level $level: left as it stands (the Owner's Setting notes.kind.level changes it)"$'\n'
}

# move_resident_in <resident> <folder> [<REF>]: attach (made once; a second run reads the record; with REF, by that
# definition, whose harness and model the kit and START then name), the kind memory at its place, the folder's notes
# carried in by the resident's key (each once), the kit into the folder, and START: the resident's start line, printed.
# CARRIED: the notes carried now ("<kind> <note> <path>" a line); BEFORE: how many were carried before
START=""; CARRIED=""; BEFORE=0
move_resident_in() {
  local name=$1 folder=$2 ref=${3:-} kind rel title n
  CARRIED=""; BEFORE=0; KINDS_SAID=""
  [ -d "$folder" ] || { WHY="no folder $folder"; return 1; }
  folder=$(cd "$folder" && pwd)
  # Memory folders as given, working folders only from the resident's page, and a new seat's folder outside the old seat and
  # every memory folder: refused before anything is made
  # (by a definition the harness is not known yet, so Claude Code's own memory folder is not looked for here)
  if [ -n "$ref" ]; then HARNESS=- memory_from_page "$folder" || return 1
  else memory_from_page "$folder" || return 1; fi
  into_seat "$folder" || return 1
  M3_MAX_FILE_BYTES=${M3_MAX_FILE_BYTES:-} python3 -I "$RES_KIT/inventory.py" "$folder" "$T" "${MEMORY_DIRS[@]}" --working "${WORKING_DIRS[@]}" 2> "$T/inventory.err" || { WHY="cannot inventory the authorized roots: $(first "$T/inventory.err")"; return 1; }
  if [ -n "$ref" ]; then
    local HARNESS="" ONEIRON_MODEL=""   # the definition's, for this move alone: the caller's own stand again when it returns
    local VAULT_HOST=""   # the resident's kit and start line are the vault's own machine's: its move has no ssh form
    definition_attach "$name" "$ref" || return 1
    # the memory folders said again: the harness is known now, and Claude Code's own is proposed to its seat alone
    MEMORY_SAID=""; folders_from_page "$folder" memory "${MEMORY_DIRS[@]}" || return 1
  else attach "$name" && attached "$name" || return 1; fi
  kind_at document "$M3_DOCUMENT_KIND" && kind_at memory "$M3_MEMORY_KIND" || return 1
  # Resident notes, with their current identities and pins.
  lead_a call notes.list --place "$COMPANY" "$M2_NOTES" > "$T/res.listed" 2> "$T/res.listed.err" \
    && unwrap < "$T/res.listed" | python3 -I -c 'import json, sys; [print(n["title"]) for n in json.load(sys.stdin) if n["writer"] == sys.argv[1]]' "$LEAD" > "$T/res.titles" \
    || { WHY="notes.list at the resident's place with its own key: $(first "$T/res.listed.err" "$T/res.listed")"; return 1; }
  local list=$T/words.$name label src
  python3 -I "$RES_KIT/letters.py" "$folder" "$FA/lead-$name.made" "$ROOM" "$OWNER" "$list" "$T/res.top" > "$list.items" 2> "$list.err" || { WHY="asks and letters could not be read"; return 1; }
  python3 -I - "$T/res.files" "$list.names" > "$T/res.queue" <<'PY' || { WHY="no complete file inventory"; return 1; }
import json,sys
turns=set(json.load(open(sys.argv[2])))
for row in json.load(open(sys.argv[1])):
    if row[2] not in turns:
        sys.stdout.buffer.write(('\0'.join(row)+'\0').encode())
PY
  OVER=$(cat "$T/res.over") || return 1
  carry_charter "$folder" || return 1
  while IFS= read -r -d '' kind && IFS= read -r -d '' src && IFS= read -r -d '' rel && IFS= read -r -d '' label; do
    title="carried $label"
    python3 -I -c '
import json,sys
print(json.dumps({"kind":sys.argv[1],"title":sys.argv[2],"tags":[],"about":[],
  "overrides":{"extraction":None,"level":None,"retention":None,"archive_after_days":None},
  "source":"Imported","written_from":[],"origin":None}))' "$kind" "$title" > "$T/carry.args" || return 1
    carry_one "$src" "$title" "$T/carry.args" || return 1
    if [ "$ACTION" = before ]; then BEFORE=$((BEFORE + 1)); continue; fi
    if [ "$ACTION" = refused ]; then
      python3 -I -c 'import json, sys; print("not carried:", json.dumps(sys.argv[1]), sys.argv[2])' "$rel" "$WHY" || return 1
      OVER=$((OVER + 1)); continue
    fi
    CARRIED="$CARRIED$kind $NOTE $rel"$'\n'
  done < "$T/res.queue"
  carry_words "$name" "$folder" || return 1
  seat_copy "$folder" || return 1
  mkdir -p "$NEW_SEAT/.oneiron" && chmod 700 "$NEW_SEAT/.oneiron" || { WHY="the folder $NEW_SEAT/.oneiron could not be made"; return 1; }
  ( umask 077; kit "$name" > "$NEW_SEAT/.oneiron/kit.txt.new" && mv "$NEW_SEAT/.oneiron/kit.txt.new" "$NEW_SEAT/.oneiron/kit.txt" ) \
    || { WHY="the kit of $name was not written into $NEW_SEAT/.oneiron/kit.txt"; return 1; }
  # THE WAY BACK'S RECORD (row m3-resident-way-back-runs-as-typed): the old seat's folder, the new seat's, every memory
  # folder given or named on the page and the moment of the first green move (milliseconds, the vault's clock's unit),
  # kept in the record so that tools/m3/move_resident_back.sh holds its --out against them and carries out only what
  # was written since; a line that stands in the record already is not written again
  local made=$FA/lead-$name.made line
  { printf 'old_seat=%s\nnew_seat=%s\n' "$folder" "$NEW_SEAT"
    for line in "${MEMORY_DIRS[@]}"; do [ -z "$line" ] || printf 'memory_folder=%s\n' "$line"; done
    grep -v '^page ' "$T/page.memory" | cut -f2- | sed 's/^/memory_folder=/'
  } > "$T/rec.lines"
  while IFS= read -r line; do grep -qxF -- "$line" "$made" || printf '%s\n' "$line" >> "$made"; done < "$T/rec.lines"
  grep -q '^moved_at=' "$made" || printf 'moved_at=%s\n' "$(date +%s%3N)" >> "$made"
  START="cd $(printf %q "$NEW_SEAT") && export ONEIRON_DOOR=$(printf %q "$SEAT_A") ONEIRON_AS=$(printf %q "$KA") ONEIRON_PLACE=$(printf %q "$COMPANY") ONEIRON_ROOM=$ROOM ONEIRON_HARNESS=$(printf %q "${HARNESS:-claude-code}") ONEIRON_MODEL=$(printf %q "${ONEIRON_MODEL:-unknown}") && $(printf %q "$PA") hook start --query \"\$TASK\""
  one_command_said "$ref"
  printf '%s' "$CARRIED" | sed 's/^/carried now: /'
  echo "carried before: $BEFORE"
  echo "the charter: $CHARTER_SAID"
  echo "the room: $WORDS_SAID"
  printf '%s' "$MEMORY_SAID$KINDS_SAID"
  echo "left out for their size: $OVER$([ "$OVER" = 0 ] || echo ", each named above with the ceiling it is over")"
  [ -z "$NEW_SEAT_SAID" ] || echo "$NEW_SEAT_SAID"
  if [ -n "$ref" ] && [ "$HARNESS" = loop ]; then definition_handoff "the resident's" "$NEW_SEAT"
  else
    echo "the resident's start line (its kit: $NEW_SEAT/.oneiron/kit.txt):"
    echo "$START"
  fi
  # last, the one command of the real move and the way back (the command line prints them after its green line)
  [ -n "${M3_RES_CLI:-}" ] || printf '%s\n' "$ONE_COMMAND"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
NAME=""; FOLDER=""; HARNESS=claude-code; DEFINITION=""
MEMORY_DIRS=()   # the folders given by --memory here, and none a caller's environment names
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --harness) [ $# -ge 2 ] || usage; HARNESS=$2; shift 2 ;;
    --memory) [ $# -ge 2 ] && [ -d "$2" ] && MEM=$(cd "$2" && pwd) || usage; MEMORY_DIRS+=("$MEM"); shift 2 ;;
    --working) [ $# -ge 2 ] && [ -n "$2" ] || usage; WORKING_DIRS+=("$2"); shift 2 ;;
    --into) [ $# -ge 2 ] && [ -n "$2" ] || usage; INTO=$2; shift 2 ;;
    --definition) [ $# -ge 2 ] && [ -n "$2" ] || usage; DEFINITION=$2; shift 2 ;;
    -*) usage ;;
    *) if [ -z "$NAME" ]; then NAME=$1; elif [ -z "$FOLDER" ]; then FOLDER=$1; else usage; fi; shift ;;
  esac
done
# by a definition the harness is attach's to return, so it is not chosen here
[ -n "$DEFINITION" ] || case "$HARNESS" in claude-code|antigravity|codex|grok|sol) ;; *) usage ;; esac
[ -n "$NAME" ] && [ -n "$FOLDER" ] || usage
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-resident-in.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""; M3_RES_CLI=1
if trial_vault && move_resident_in "$NAME" "$FOLDER" ${DEFINITION:+"$DEFINITION"}; then
  echo "resident move-in green: $NAME: person $LEAD, place $COMPANY, room $ROOM, $(printf '%s' "$CARRIED" | grep -c .) notes carried now, $BEFORE carried before"
  printf '%s\n' "$ONE_COMMAND"
  exit 0
fi
echo "resident move-in red: ${WHY:-no answer}"; exit 1
