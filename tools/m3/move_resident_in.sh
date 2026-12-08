#!/usr/bin/env bash
# move_resident_in.sh: A RESIDENT MOVES INTO A STANDING VAULT BY ONE COMMAND (row m3-resident-moves-in-by-one-command; the
# owner's line 4: the continuity of the house's people is the Engine itself).
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] bash tools/m3/move_resident_in.sh [--harness <kind>] [--memory <folder>]... [--into <folder>] <resident> <folder>
# The vault is the standing vault named by M2_VAULT (tools/m2/attach.sh trial_vault; ja-ocr-trial when unset). With the
# Owner's key at A's door it makes, as tools/m2/attach.sh does: the resident's person (an agent, a member at its own place
# and no further), its OWN place, its ONE room there and its key folder lead-<resident> beside the vault on A and on B;
# the Owner registers there the kind `memory` (held: writer_only). Then, with the RESIDENT'S OWN KEY at the seats' side of
# A's door, it carries the folder's memory in as the resident's own notes, each held to it (level writer_only: only the
# resident and the Owner read it; its source Imported), titled "carried <path in the folder>" and its text the file's whole:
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
# Each turn's first line names its file, its sender (or to whom it went) and its date (the name's eight digits, else
# the file's time), then the text whole (a file over 48 KiB in pieces cut at a line's end), oldest first; a carried ask
# is a record: it starts nothing and notifies nobody. Each is kept in the record (carried=<turn> <file>:<its sha256, 16
# digits>[#<piece> of <pieces>]); a run again posts only a file not carried yet or changed since.
# A MEMORY FOLDER ONLY FROM THE PAGE (row m3-resident-move-memory-only-from-page; the Orchestrator's ruling of 8 Dec 15:54:
# naming a harness's memory folder is an act of access). The resident's page is its standing words above (CHARTER.md,
# CLAUDE.md, AGENTS.md, GEMINI.md, BRIEF.md at the folder's top), and a memory folder stands on it by ONE line form:
#   memory folder: <the folder's whole path>
# A --memory folder no such line names is refused by name (resident.memory_not_on_page) before anything is made: nothing
# of it is copied, and the refusal names the line that would allow it and the page's file. A folder the page names is
# taken by --memory as before: READ ONLY, at most 1 MiB a file. For a Claude Code seat whose page names no memory folder
# the move PROPOSES one and prints it: <config>/projects/<the seat's folder, each character not a letter or digit (so
# each /) as ->/memory, <config> being CLAUDE_CONFIG_DIR, else ~/.claude; it says whether that folder is there and how
# many files it holds at its top, opens no file in it, copies nothing and goes on with the move.
# It writes the resident's kit, as tools/m2/attach.sh prints it for the harness (<kind>: claude-code, antigravity, codex
# or grok; claude-code when none is named), into <folder>/.oneiron/kit.txt (mode 600; the keys' paths, never a key) and
# prints the resident's start line: the hooks' variables and hook line 1. It starts no resident, switches none, reads no
# other folder, and neither records nor decides which model the person is.
# Run again it makes nothing: the same person, place and room, the same kit, and no note twice (a file whose title the
# resident's notes already hold is not carried again; a file changed since is not carried again either).
# THE OLD SEAT STAYS WHOLE, THE ONE COMMAND AND THE WAY BACK (row m3-resident-move-command-and-way-back; the Orchestrator's
# ruling of 8 Dec 16:54: the real move happens only while the old seat stays whole as the way back, its folder and its
# memory folder untouched). With --into <folder> (INTO when sourced) the new seat gets a folder of its own: the move reads
# the old seat's folder and the memory folders only and writes nothing into them; at the first move into it, it copies
# the old folder into the new one (bytes, modes and times; a file that stands there already is never written over) and
# marks it (.oneiron/copied-from); the kit goes into <the new folder>/.oneiron/kit.txt and the start line works there.
# A run again copies nothing (the new seat's own changes stay). A new folder that is the old one, lies inside it or
# holds it, or lies inside a memory folder, is refused by name (resident.into_the_old_seat) before anything is made.
# Without --into the kit goes into the folder, as before. After every green move it prints, last, the ONE command of
# the real move as a hand types it (each value a place-holder <...>, but --memory with each path that stands on the
# page; no --memory when the page names none) and under it the way back in three lines: what stays where, what is left
# in the vault (nothing is closed or deleted) and the one act that returns the resident to the old seat: the way back,
# tools/m3/move_resident_back.sh (row m3-resident-way-back-runs-as-typed), which writes out what the new seat wrote. The
# move keeps for it in the record lead-<resident>.made: old_seat=, new_seat=, memory_folder= (each line once) and
# moved_at=<milliseconds> of the first green move.
# The last line but those is "resident move-in green: <resident>: person <p>, place <pl>, room <r>, <n> notes carried
# now, <k> carried before"; a refusal's last line is "resident move-in red: <the first answer not expected>". Exit 0, 1, 2.
# Sourced (tools/m3/resident_moves_in.sh), it defines move_resident_in and does nothing else.
set -uo pipefail
M3_RES_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
. "$M3_RES_HERE/../m2/attach.sh"

M3_MEMORY_KIND='{"kind":"memory","name":"Memory","extraction":"allowed","level":"writer_only","retention":"durable","archive_after_days":null}'
# THE STATE, THE PROGRESS AND THE MEMORY WHEREVER THEY LIE (row m3-resident-move-takes-state-and-memory; q108's lacks 4 to
# 6): STATE.md is taken as the company's move takes it, the plan when there is no HANDOVER.md (with both, HANDOVER.md is
# the plan and STATE.md a note of kind observation the seat finds); PROGRESS.md a note of kind observation; and memory
# from every folder named by --memory <folder> (repeatable; MEMORY_DIRS when sourced: a harness keeps a seat's memory
# outside its folder) besides memory/ in the folder, its *.md but the index MEMORY.md, titled "carried memory of
# <folder's name>/<file>". A file over 1 MiB stays out and is counted ("left out over 1 MiB: <n>").
declare -p MEMORY_DIRS > /dev/null 2>&1 || MEMORY_DIRS=()
# carried_files <folder>: "<kind> <path in the folder, or a whole path for memory outside it>", one a line, in the order
# they are carried
carried_files() {
  ( cd "$1" && LC_ALL=C && {
      h=""
      for f in HANDOVER.md handover.md; do [ -f "$f" ] && { echo "plan $f"; h=1; break; }; done
      [ ! -f STATE.md ] || { if [ -n "$h" ]; then echo "observation STATE.md"; else echo "plan STATE.md"; fi; }
      [ ! -f PROGRESS.md ] || echo "observation PROGRESS.md"
      for f in memory/*.md; do [ -f "$f" ] && [ "$(basename "$f")" != MEMORY.md ] && echo "memory $f"; done
      for f in JOURNAL.md journal/*.md; do [ -f "$f" ] && echo "diary $f"; done
    }
    for d in "${MEMORY_DIRS[@]}"; do
      [ -n "$d" ] && [ -d "$d" ] || continue
      d=$(cd "$d" && pwd)
      for f in "$d"/*.md; do [ -f "$f" ] && [ "$(basename "$f")" != MEMORY.md ] && echo "memory $f"; done
    done )
}

# page_memory <folder> <out>: the resident's page, read: "page <file>" a line for each of its files (the standing words'
# order), then "<file>\t<path>" a line for each memory folder a line of it names ("memory folder: <whole path>")
page_memory() {
  python3 -I - "$1" > "$2" 2> "$2.err" <<'PY'
import os, re, sys
folder = sys.argv[1]
ORDER = ("CHARTER.MD", "CLAUDE.MD", "AGENTS.MD", "GEMINI.MD", "BRIEF.MD")
page = sorted((f for f in os.listdir(folder) if f.upper() in ORDER and os.path.isfile(os.path.join(folder, f))), key=lambda f: (ORDER.index(f.upper()), f))
for f in page: print("page", f)
for f in page:
    for l in open(os.path.join(folder, f), encoding="utf-8", errors="replace"):
        m = re.fullmatch(r"\s*memory folder: (/.*?)\s*", l.rstrip("\n"))
        if m: print(f"{f}\t{m[1]}")
PY
}
# memory_from_page <folder>: each folder of MEMORY_DIRS must stand on the resident's page, else the move is refused
# (WHY: resident.memory_not_on_page ...); MEMORY_SAID: one line a folder taken, named on the page and not given, or
# proposed (a Claude Code seat whose page names none)
MEMORY_SAID=""
memory_from_page() {
  local folder=$1 pf d rd p named off="" taken="" cfg prop n
  page_memory "$folder" "$T/page.memory" || { WHY="the resident's page could not be read: $(first "$T/page.memory.err")"; return 1; }
  # the page's file a line is proposed for: the one that names a memory folder already, else BRIEF.md, else the first
  pf=$(grep -v '^page ' "$T/page.memory" | cut -f1 | head -1)
  [ -n "$pf" ] || pf=$(sed -n 's/^page //p' "$T/page.memory" | grep -ix brief.md | head -1)
  [ -n "$pf" ] || pf=$(sed -n 's/^page //p' "$T/page.memory" | head -1); pf=${pf:-BRIEF.md}
  MEMORY_SAID=""
  for d in "${MEMORY_DIRS[@]}"; do
    [ -n "$d" ] || continue
    rd=$(cd "$d" 2> /dev/null && pwd -P) || rd=$d
    named=""
    while IFS=$'\t' read -r f p; do
      [ "$f" != "${f#page }" ] && continue
      { [ "$p" = "$d" ] || [ "$(cd "$p" 2> /dev/null && pwd -P)" = "$rd" ]; } && { named=$f; break; }
    done < "$T/page.memory"
    if [ -n "$named" ]; then
      taken="$taken$rd"$'\n'; MEMORY_SAID="${MEMORY_SAID}the memory folder $d: named on the resident's page ($named), taken READ ONLY, at most 1 MiB a file"$'\n'
    else off="$off \"memory folder: $d\""; fi
  done
  if [ -n "$off" ]; then
    p=$(sed -n 's/^page //p' "$T/page.memory" | paste -sd, - | sed 's/,/, /g'); p=${p:-the folder holds none of its files}
    WHY="resident.memory_not_on_page: the memory folder given by --memory is not named on the resident's page ($p); nothing of it was copied and nothing was made. The line$off on the page ($pf) would allow it"
    return 1
  fi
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
      if [ -d "$prop" ]; then n=$(find "$prop" -mindepth 1 -maxdepth 1 -type f 2> /dev/null | wc -l); n="it is there and holds $n files at its top"
      else n="it is not there"; fi
      MEMORY_SAID="${MEMORY_SAID}the memory folder proposed (Claude Code; the page names none): $prop: $n; no file in it opened, nothing of it copied; the line \"memory folder: $prop\" on the page ($pf) and --memory $prop would take it"$'\n'
    fi
  fi
  return 0
}

# carry_charter <folder>: the folder's standing words as ONE note of the resident tagged charter, once (a title its notes
# hold already, $T/res.titles, is not carried again). CHARTER_SAID: what was done
CHARTER_SAID=""
carry_charter() {
  local folder=$1 n title
  python3 -I - "$folder" "$T/charter.args" "$T/charter.text" 2> "$T/charter.err" <<'PY' || { WHY="the standing words of the folder could not be read: $(first "$T/charter.err")"; return 1; }
import json, os, sys
folder, args, text = sys.argv[1:]
ORDER = ("CHARTER.MD", "CLAUDE.MD", "AGENTS.MD", "GEMINI.MD", "BRIEF.MD")
top = sorted((f for f in os.listdir(folder) if f.upper() in ORDER and os.path.isfile(os.path.join(folder, f)) and os.path.getsize(os.path.join(folder, f)) <= 1 << 20),
             key=lambda f: (ORDER.index(f.upper()), f))
parts = []
for f in top:
    t = open(os.path.join(folder, f), encoding="utf-8", errors="replace").read()
    parts.append(f"# {f}: standing words, carried in at the move\n\n{t}" + ("" if t.endswith("\n") else "\n"))
open(text, "w", encoding="utf-8").write("\n".join(parts))
open(args, "w", encoding="utf-8").write(json.dumps({"kind": "plan", "title": f"charter: {', '.join(top)}, carried in at the move", "tags": ["charter"], "about": [],
    "overrides": {"extraction": None, "level": "writer_only", "retention": None, "archive_after_days": None},
    "source": "Imported", "written_from": [], "origin": None}, ensure_ascii=False) if top else "")
PY
  [ -s "$T/charter.args" ] || { CHARTER_SAID="no standing words in the folder"; return 0; }
  title=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["title"])' "$T/charter.args")
  if grep -qxF -- "$title" "$T/res.titles"; then CHARTER_SAID="carried before ($title)"; return 0; fi
  lead_a call notes.create --place "$COMPANY" "$(cat "$T/charter.args")" --stdin text < "$T/charter.text" > "$T/charter.out" 2> "$T/charter.err" \
    && [ "$(jget "$T/charter.out" answer)" = done ] && n=$(unwrap < "$T/charter.out" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null) && [ -n "$n" ] \
    || { WHY="notes.create of the standing words (the charter) with the resident's key: $(first "$T/charter.err" "$T/charter.out")"; return 1; }
  printf '%s\n' "$title" >> "$T/res.titles"
  CHARTER_SAID="carried now as the resident's note $n, tagged charter ($title)"
}

# carry_words <resident> <folder>: the folder's asks, requests and letters as turns in the resident's room, each file
# (each piece) once by the record's carried= lines. WORDS_SAID: what was done
WORDS_SAID=""
carry_words() {
  local name=$1 folder=$2 made=$FA/lead-$1.made list=$T/words.$1 i who rk key args head="" got posts=0
  python3 -I - "$folder" "$made" "$ROOM" "$OWNER" "$list" > "$list.items" 2> "$list.err" <<'PY' || { WHY="the asks and letters of the folder could not be read: $(first "$list.err")"; return 1; }
import hashlib, json, os, re, sys, time
folder, made, room, owner, out = sys.argv[1:]
PIECE = 48 * 1024   # a post's arguments travel as one argument of the program
have = {l.rstrip("\n").split(" ", 1)[1] for l in open(made, encoding="utf-8") if l.startswith("carried=") and " " in l}
top = [f for f in os.listdir(folder) if not f.startswith(".") and f.upper().endswith(".MD") and os.path.isfile(os.path.join(folder, f)) and os.path.getsize(os.path.join(folder, f)) <= 1 << 20]
def who_when(f, *prefixes, cut=-3):
    """the party a file's name names (its words in capitals after the prefix, before the name's character cut) and its
    date (the name's eight digits, else the file's time)"""
    stem = f[:cut]
    for p in prefixes:
        if stem.upper().startswith(p): stem = stem[len(p):]; break
    m = re.search(r"(?<!\d)(\d{4})-?(\d{2})-?(\d{2})(?!\d)", stem)
    when = f"{m[1]}-{m[2]}-{m[3]}" if m else time.strftime("%Y-%m-%d", time.localtime(os.path.getmtime(os.path.join(folder, f)))) + " (the file's time)"
    words = []
    for w in re.split(r"[-_ ]+", stem):
        if not w or re.fullmatch(r"\d+", w) or w != w.upper(): break
        words.append(w)
    return (" ".join(words).lower() or "one the name does not say"), when
OWNER_ASKS = re.compile(r"(ASKS?-(TO-)?(THE-)?OWNER.*|(THE-)?OWNER-ASKS)\.MD")
items = []
for f in top:
    u = f.upper()
    if OWNER_ASKS.fullmatch(u):
        _, when = who_when(f)
        items.append((f, "lead_a", True, f"{f}, the resident's asks to the Owner, dated {when}, carried in at the move (a record: it notifies nobody)"))
    elif re.match(r"(ASKS?|REQUESTS?)-FROM-", u):
        who, when = who_when(f, "ASKS-FROM-", "ASK-FROM-", "REQUESTS-FROM-", "REQUEST-FROM-")
        items.append((f, "oa", False, f"{f}, an ask to you from {who}, dated {when}, carried in at the move (a record: open until you answer it; it notifies nobody)"))
    elif u.endswith("-ASKS.MD") or u.endswith("-REQUESTS.MD"):
        who, when = who_when(f, cut=f.rfind("-"))
        items.append((f, "oa", False, f"{f}, the open asks between you and {who}, dated {when}, carried in at the move (a record: it notifies nobody)"))
    elif re.match(r"(ASKS?|REQUESTS?)(-|\.MD)", u):
        who, when = who_when(f, "ASKS-TO-", "ASK-TO-", "ASKS-", "ASK-", "REQUESTS-TO-", "REQUEST-TO-", "REQUESTS-", "REQUEST-")
        items.append((f, "lead_a", False, f"{f}, your ask to {who}, dated {when}, carried in at the move (a record: it notifies nobody)"))
    elif u.startswith("FROM-"):
        who, when = who_when(f, "FROM-")
        items.append((f, "oa", False, f"{f}, a letter to you from {who}, dated {when}, carried in at the move"))
    elif u.startswith("ORDER-"):
        who, when = who_when(f, "ORDER-FROM-", "ORDER-")
        items.append((f, "oa", False, f"{f}, an order to you, dated {when}, carried in at the move"))
    elif u.startswith("ANSWER-"):
        who, when = who_when(f, "ANSWER-TO-", "ANSWERS-TO-", "ANSWER-")
        items.append((f, "lead_a", False, f"{f}, your letter to {who}, dated {when}, carried in at the move"))
def cut(b):
    """pieces of at most PIECE bytes, each cut after a line's end when the piece holds one, else between characters"""
    pieces = []
    while b:
        if len(b) <= PIECE: pieces.append(b); break
        at = b.rfind(b"\n", 0, PIECE) + 1
        if at == 0:
            at = PIECE
            while at > 0 and (b[at] & 0xC0) == 0x80: at -= 1
        pieces.append(b[:at]); b = b[at:]
    return pieces
n = 0
for f, who, to_owner, title in sorted(items, key=lambda it: (os.path.getmtime(os.path.join(folder, it[0])), it[0])):
    b = open(os.path.join(folder, f), "rb").read(); pieces = cut(b)
    for i, p in enumerate(pieces, 1):
        key = f"{f}:{hashlib.sha256(b).hexdigest()[:16]}" + (f"#{i} of {len(pieces)}" if len(pieces) > 1 else "")
        if key in have: continue
        args = {"placing": {"room": room, "thread": None, "head": "@HEAD@", "answers": None, "addressed": [{"Person": owner}] if to_owner else [],
                "once_for": None, "continues": None, "regenerates": None, "started_session": None},
                "parts": [{"text": title + (f", piece {i} of {len(pieces)}" if len(pieces) > 1 else "") + ":\n\n" + p.decode("utf-8", errors="replace"), "quote": None}], "end": "Complete"}
        open(f"{out}.{n}.args", "w", encoding="utf-8").write(json.dumps(args, ensure_ascii=False))
        print(f"{n}\t{who}\t{key}"); n += 1
print(sum(1 for f, *_ in items), file=open(f"{out}.files", "w"))
PY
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
    printf 'carried=%s %s\n' "$got" "$key" >> "$made"
  done 3< "$list.items"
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
# seat_copy <old folder>: at the first move into NEW_SEAT, the old folder copied into it (bytes, modes and times; a file
# that stands there already is never written over), then NEW_SEAT/.oneiron/copied-from; a run again copies nothing
seat_copy() {
  local folder=$1
  [ "$NEW_SEAT" != "$folder" ] || return 0
  if [ -f "$NEW_SEAT/.oneiron/copied-from" ]; then NEW_SEAT_SAID="the new seat's folder $NEW_SEAT: copied at the first move, nothing copied again"; return 0; fi
  mkdir -p "$NEW_SEAT" || { WHY="the new seat's folder $NEW_SEAT could not be made"; return 1; }
  NEW_SEAT_SAID=$(python3 -I - "$folder" "$NEW_SEAT" 2> "$T/seat.copy.err" <<'PY'
import os, shutil, sys
old, new = sys.argv[1:]
made = kept = 0; stats = []
for d, dirs, files in os.walk(old):
    rel = os.path.relpath(d, old); to = os.path.join(new, rel) if rel != "." else new
    for n in sorted(dirs):
        s, t = os.path.join(d, n), os.path.join(to, n)
        if os.path.islink(s):
            if not os.path.lexists(t): os.symlink(os.readlink(s), t); made += 1
            else: kept += 1
        elif not os.path.lexists(t): os.mkdir(t); stats.append((s, t))
    for n in sorted(files):
        s, t = os.path.join(d, n), os.path.join(to, n)
        if os.path.lexists(t): kept += 1; continue
        if os.path.islink(s): os.symlink(os.readlink(s), t)
        else: shutil.copy2(s, t)
        made += 1
for s, t in reversed(stats): shutil.copystat(s, t)   # a folder's mode and time once its files are in
print(f"the new seat's folder {new}: the old seat's folder copied into it, {made} files" + (f", {kept} there already kept as they were" if kept else "") + "; nothing written into the old one")
PY
) || { WHY="the old seat's folder did not copy into the new seat's folder $NEW_SEAT: $(first "$T/seat.copy.err")"; return 1; }
  mkdir -p "$NEW_SEAT/.oneiron" && chmod 700 "$NEW_SEAT/.oneiron" && printf '%s\n' "$folder" > "$NEW_SEAT/.oneiron/copied-from" \
    || { WHY="the new seat's folder $NEW_SEAT/.oneiron could not be marked"; return 1; }
}
# one_command_said: ONE_COMMAND, the lines a green move prints last: the one command of the real move as a hand types
# it (the page's memory folders from $T/page.memory) and the way back in three lines
ONE_COMMAND=""
one_command_said() {
  local mems="" flags="" m p
  while IFS=$'\t' read -r p m; do
    [ "$p" != "${p#page }" ] && continue
    m=$(printf %q "$m")
    case " $mems " in *" $m "*) ;; *) mems="$mems $m"; flags="$flags --memory $m" ;; esac
  done < "$T/page.memory"
  mems=${mems# }
  ONE_COMMAND="the one command of the real move, as a hand types it (each <...> a place-holder; $([ -n "$mems" ] && echo "--memory with the memory folder the page names" || echo "the page names no memory folder, so no --memory")):"$'\n'
  ONE_COMMAND+="M2_VAULT=<the standing vault> bash tools/m3/move_resident_in.sh --harness <claude-code|antigravity|codex|grok>$flags --into <the new seat's folder, outside the old one> <the resident's name> <the old seat's folder>"$'\n'
  ONE_COMMAND+="the way back, the old seat whole:"$'\n'
  ONE_COMMAND+="- what stays where: the old seat's folder$([ -n "$mems" ] && echo " and its memory folder $mems are only read, never written: they stay as they were" || echo " is only read, never written: it stays as it was"); the new seat works in a folder of its own, a copy, its kit in .oneiron/kit.txt there"$'\n'
  ONE_COMMAND+="- in the vault nothing is closed or deleted: the resident's person, its own place and room and what was carried in stay, a record held to it"$'\n'
  ONE_COMMAND+="- the one act back: M2_VAULT=<the standing vault> bash tools/m3/move_resident_back.sh <the resident's name> --out <a new folder, outside the old seat> writes out what the new seat wrote in the vault (its notes, its turns, its open tasks) and prints the old seat's start line; start the old seat in its own folder by it and start the new seat no more"
}

# move_resident_in <resident> <folder>: attach (made once; a second run reads the record), the kind memory at its place,
# the folder's notes carried in by the resident's key (each once), the kit into the folder, and START: the resident's
# start line, printed. CARRIED: the notes carried now ("<kind> <note> <path>" a line); BEFORE: how many were carried before
START=""; CARRIED=""; BEFORE=0
move_resident_in() {
  local name=$1 folder=$2 kind rel title n
  CARRIED=""; BEFORE=0
  [ -d "$folder" ] || { WHY="no folder $folder"; return 1; }
  folder=$(cd "$folder" && pwd)
  # a memory folder only from the resident's page, and a new seat's folder outside the old seat: refused before anything
  # is made
  memory_from_page "$folder" || return 1
  into_seat "$folder" || return 1
  attach "$name" && attached "$name" || return 1
  ask "notes.kind.register of the kind memory at the resident's place on A" "$T/kind.memory" oa call notes.kind.register --place "$COMPANY" "$M3_MEMORY_KIND" || return 1
  [ "$(jget "$T/kind.memory" answer)" = done ] || { WHY="notes.kind.register of the kind memory at the resident's place did not answer done: $(first "$T/kind.memory")"; return 1; }
  # the titles the resident's own notes at its place hold already: a file so titled was carried before
  lead_a call notes.list --place "$COMPANY" "$M2_NOTES" > "$T/res.listed" 2> "$T/res.listed.err" \
    && unwrap < "$T/res.listed" | python3 -I -c 'import json, sys; [print(n["title"]) for n in json.load(sys.stdin) if n["writer"] == sys.argv[1]]' "$LEAD" > "$T/res.titles" \
    || { WHY="notes.list at the resident's place with its own key: $(first "$T/res.listed.err" "$T/res.listed")"; return 1; }
  OVER=0
  carry_charter "$folder" || return 1
  while read -r kind rel; do
    [ -n "$rel" ] || continue
    src=$folder/$rel; title="carried $rel"
    case "$rel" in /*) src=$rel; title="carried memory of $(basename "$(dirname "$rel")")/$(basename "$rel")" ;; esac
    [ "$(stat -c %s "$src")" -le 1048576 ] || { OVER=$((OVER + 1)); continue; }
    if grep -qxF -- "$title" "$T/res.titles"; then BEFORE=$((BEFORE + 1)); continue; fi
    python3 -I -c '
import json, sys
print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": "writer_only", "retention": None, "archive_after_days": None},
  "source": "Imported", "written_from": [], "origin": None}))' "$kind" "$title" > "$T/carry.args"
    lead_a call notes.create --place "$COMPANY" "$(cat "$T/carry.args")" --stdin text < "$src" > "$T/carry.out" 2> "$T/carry.err" \
      && [ "$(jget "$T/carry.out" answer)" = done ] && n=$(unwrap < "$T/carry.out" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null) && [ -n "$n" ] \
      || { WHY="notes.create of $rel ($kind) with the resident's key: $(first "$T/carry.err" "$T/carry.out")"; return 1; }
    printf '%s\n' "$title" >> "$T/res.titles"
    CARRIED="$CARRIED$kind $n $rel"$'\n'
  done < <(carried_files "$folder")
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
  START="cd $(printf %q "$NEW_SEAT") && export ONEIRON_DOOR=$(printf %q "$SEAT_A") ONEIRON_AS=$(printf %q "$KA") ONEIRON_PLACE=$(printf %q "$COMPANY") ONEIRON_ROOM=$ROOM && $(printf %q "$PA") hook start --query \"\$TASK\""
  one_command_said
  printf '%s' "$CARRIED" | sed 's/^/carried now: /'
  echo "carried before: $BEFORE"
  echo "the charter: $CHARTER_SAID"
  echo "the room: $WORDS_SAID"
  printf '%s' "$MEMORY_SAID"
  echo "left out over 1 MiB: $OVER"
  [ -z "$NEW_SEAT_SAID" ] || echo "$NEW_SEAT_SAID"
  echo "the resident's start line (its kit: $NEW_SEAT/.oneiron/kit.txt):"
  echo "$START"
  # last, the one command of the real move and the way back (the command line prints them after its green line)
  [ -n "${M3_RES_CLI:-}" ] || printf '%s\n' "$ONE_COMMAND"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
NAME=""; FOLDER=""; HARNESS=claude-code
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --harness) [ $# -ge 2 ] || usage; HARNESS=$2; shift 2 ;;
    --memory) [ $# -ge 2 ] && [ -d "$2" ] || usage; MEMORY_DIRS+=("$(cd "$2" && pwd)"); shift 2 ;;
    --into) [ $# -ge 2 ] && [ -n "$2" ] || usage; INTO=$2; shift 2 ;;
    -*) usage ;;
    *) if [ -z "$NAME" ]; then NAME=$1; elif [ -z "$FOLDER" ]; then FOLDER=$1; else usage; fi; shift ;;
  esac
done
case "$HARNESS" in claude-code|antigravity|codex|grok) ;; *) usage ;; esac
[ -n "$NAME" ] && [ -n "$FOLDER" ] || usage
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-resident-in.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""; M3_RES_CLI=1
if trial_vault && move_resident_in "$NAME" "$FOLDER"; then
  echo "resident move-in green: $NAME: person $LEAD, place $COMPANY, room $ROOM, $(printf '%s' "$CARRIED" | grep -c .) notes carried now, $BEFORE carried before"
  printf '%s\n' "$ONE_COMMAND"
  exit 0
fi
echo "resident move-in red: ${WHY:-no answer}"; exit 1
