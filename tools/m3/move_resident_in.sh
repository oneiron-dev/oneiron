#!/usr/bin/env bash
# move_resident_in.sh: A RESIDENT MOVES INTO A STANDING VAULT BY ONE COMMAND (row m3-resident-moves-in-by-one-command; the
# owner's line 4: the continuity of the house's people is the Engine itself).
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] bash tools/m3/move_resident_in.sh [--harness <kind>] <resident> <folder>
# The vault is the standing vault named by M2_VAULT (tools/m2/attach.sh trial_vault; ja-ocr-trial when unset). With the
# Owner's key at A's door it makes, as tools/m2/attach.sh does: the resident's person (an agent, a member at its own place
# and no further), its OWN place, its ONE room there and its key folder lead-<resident> beside the vault on A and on B;
# the Owner registers there the kind `memory` (held: writer_only). Then, with the RESIDENT'S OWN KEY at the seats' side of
# A's door, it carries the folder's memory in as the resident's own notes, each held to it (level writer_only: only the
# resident and the Owner read it; its source Imported), titled "carried <path in the folder>" and its text the file's whole:
#   HANDOVER.md (or handover.md)       one note of kind plan: the first line of every hook start's recall;
#   memory/*.md (not MEMORY.md, the index of the others)   one note of kind memory each;
#   JOURNAL.md, journal/*.md           one note of kind diary each (the shipped kind: no Dreamer extraction).
# It writes the resident's kit, as tools/m2/attach.sh prints it for the harness (<kind>: claude-code, antigravity, codex
# or grok; claude-code when none is named), into <folder>/.oneiron/kit.txt (mode 600; the keys' paths, never a key) and
# prints the resident's start line: the hooks' variables and hook line 1. It starts no resident, switches none, reads no
# other folder, and neither records nor decides which model the person is.
# Run again it makes nothing: the same person, place and room, the same kit, and no note twice (a file whose title the
# resident's notes already hold is not carried again; a file changed since is not carried again either).
# The last line is "resident move-in green: <resident>: person <p>, place <pl>, room <r>, <n> notes carried now, <k>
# carried before" or "resident move-in red: <the first answer not expected>". Exit 0, 1, 2.
# Sourced (tools/m3/resident_moves_in.sh), it defines move_resident_in and does nothing else.
set -uo pipefail
M3_RES_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
. "$M3_RES_HERE/../m2/attach.sh"

M3_MEMORY_KIND='{"kind":"memory","name":"Memory","extraction":"allowed","level":"writer_only","retention":"durable","archive_after_days":null}'
# carried_files <folder>: "<kind> <path in the folder>", one a line, in the order they are carried
carried_files() {
  ( cd "$1" && LC_ALL=C && {
      for f in HANDOVER.md handover.md; do [ -f "$f" ] && { echo "plan $f"; break; }; done
      for f in memory/*.md; do [ -f "$f" ] && [ "$(basename "$f")" != MEMORY.md ] && echo "memory $f"; done
      for f in JOURNAL.md journal/*.md; do [ -f "$f" ] && echo "diary $f"; done
    } )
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
  attach "$name" && attached "$name" || return 1
  ask "notes.kind.register of the kind memory at the resident's place on A" "$T/kind.memory" oa call notes.kind.register --place "$COMPANY" "$M3_MEMORY_KIND" || return 1
  [ "$(jget "$T/kind.memory" answer)" = done ] || { WHY="notes.kind.register of the kind memory at the resident's place did not answer done: $(first "$T/kind.memory")"; return 1; }
  # the titles the resident's own notes at its place hold already: a file so titled was carried before
  lead_a call notes.list --place "$COMPANY" "$M2_NOTES" > "$T/res.listed" 2> "$T/res.listed.err" \
    && unwrap < "$T/res.listed" | python3 -I -c 'import json, sys; [print(n["title"]) for n in json.load(sys.stdin) if n["writer"] == sys.argv[1]]' "$LEAD" > "$T/res.titles" \
    || { WHY="notes.list at the resident's place with its own key: $(first "$T/res.listed.err" "$T/res.listed")"; return 1; }
  while read -r kind rel; do
    [ -n "$rel" ] || continue
    title="carried $rel"
    if grep -qxF -- "$title" "$T/res.titles"; then BEFORE=$((BEFORE + 1)); continue; fi
    python3 -I -c '
import json, sys
print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": "writer_only", "retention": None, "archive_after_days": None},
  "source": "Imported", "written_from": [], "origin": None}))' "$kind" "$title" > "$T/carry.args"
    lead_a call notes.create --place "$COMPANY" "$(cat "$T/carry.args")" --stdin text < "$folder/$rel" > "$T/carry.out" 2> "$T/carry.err" \
      && [ "$(jget "$T/carry.out" answer)" = done ] && n=$(unwrap < "$T/carry.out" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null) && [ -n "$n" ] \
      || { WHY="notes.create of $rel ($kind) with the resident's key: $(first "$T/carry.err" "$T/carry.out")"; return 1; }
    printf '%s\n' "$title" >> "$T/res.titles"
    CARRIED="$CARRIED$kind $n $rel"$'\n'
  done < <(carried_files "$folder")
  mkdir -p "$folder/.oneiron" && chmod 700 "$folder/.oneiron" || { WHY="the folder $folder/.oneiron could not be made"; return 1; }
  ( umask 077; kit "$name" > "$folder/.oneiron/kit.txt.new" && mv "$folder/.oneiron/kit.txt.new" "$folder/.oneiron/kit.txt" ) \
    || { WHY="the kit of $name was not written into $folder/.oneiron/kit.txt"; return 1; }
  START="cd $(printf %q "$folder") && export ONEIRON_DOOR=$(printf %q "$SEAT_A") ONEIRON_AS=$(printf %q "$KA") ONEIRON_PLACE=$(printf %q "$COMPANY") ONEIRON_ROOM=$ROOM && $(printf %q "$PA") hook start --query \"\$TASK\""
  printf '%s' "$CARRIED" | sed 's/^/carried now: /'
  echo "carried before: $BEFORE"
  echo "the resident's start line (its kit: $folder/.oneiron/kit.txt):"
  echo "$START"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
NAME=""; FOLDER=""; HARNESS=claude-code
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --harness) [ $# -ge 2 ] || usage; HARNESS=$2; shift 2 ;;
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
WHY=""
if trial_vault && move_resident_in "$NAME" "$FOLDER"; then
  echo "resident move-in green: $NAME: person $LEAD, place $COMPANY, room $ROOM, $(printf '%s' "$CARRIED" | grep -c .) notes carried now, $BEFORE carried before"
  exit 0
fi
echo "resident move-in red: ${WHY:-no answer}"; exit 1
