#!/usr/bin/env bash
# move_resident_open_level_check.sh: WHAT A RESIDENT CARRIES IN IS OPEN TO WHOEVER READS ITS PLACE (row
# move-carries-in-at-the-kinds-own-level). tools/m3/move_resident_in.sh sets no level of its own: each carried file is a
# note at the level its kind has in the vault, and the kinds the move registers, memory and document, are open as attach's
# plan, decision and result are.
# M3 piece: 5
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), offline: no standing vault, no
# real resident's folder, no harness started, no model call, no key printed. The move is the real one (sourced:
# move_resident_in), and each read below is the vault's own program: oneiron --as <the reader's key folder> call. Five
# acts, one line each:
#   1 move     newcomer moves in from a fixture folder: a charter, a handover, a state, a journal, a memory note
#              (memory/research.md) and, by --working, a work text (work/spec.md); the Owner's notes.kind.list at its
#              place gives memory and document the level of plan, vault;
#   2 shut     reader, a second member of the vault with its own person, key and place (neither the Owner nor newcomer),
#              has no role at newcomer's place: notes.list there is refused it (grant.missing_power);
#   3 open     the Owner makes reader a member at newcomer's place: its notes.list there gives the memory note and the work
#              text as newcomer's, and notes.brief.view gives it each one's text whole, byte for byte; so too the handover,
#              the state and the charter;
#   4 journal  the journal took its kind's level as well, a diary's writer_only: newcomer is given it by both reads, and
#              reader, a member there, by neither;
#   5 stands   both kinds stand at elder's place at writer_only, as a move before this row registered them: the move goes
#              on, says so and leaves them, and what it carries is elder's alone; once the Owner sets notes.kind.level to
#              vault at the two kinds' rows, what the next move carries is given to reader, a member there, whole.
# With no M1_PROGRAM it builds this tree's program first (cargo, offline).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/move_resident_open_level_check.sh [--keep]
# The last line: "resident open level: green: ..." or "resident open level: red, <the first answer not expected>"; exit 0,
# 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
umask 077
red() { echo "resident open level: red, $1"; exit 1; }
# nothing of the caller's seat, of another move or of this machine's own configuration
unset CDPATH M2_VAULT M2_ALSO_AT INTO MEMORY_DIRS WORKING_DIRS HARNESS VAULT_HOST
unset ONEIRON_DOOR ONEIRON_AS ONEIRON_PLACE ONEIRON_ROOM ONEIRON_SESSION ONEIRON_TABLE ONEIRON_MODEL ONEIRON_HARNESS
M1_CONFIG=/dev/null M1_MODEL_SERVER='' M1_MODEL_ID=''
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../m2" && pwd) || exit 1
# the scratch folder, its removal at the end and --keep, as kits/resident/check_carrier.sh takes them
. <(sed '/^HERE=/d; /^build() {/,$d' "$HERE/team_claim_dep.sh") || red "the scratch setup did not load"
# shellcheck source=move_resident_in.sh
. "$ROOT/tools/m3/move_resident_in.sh" || red "the move did not load"
export CLAUDE_CONFIG_DIR=$T/config   # the move looks for a memory folder to propose: in here, not in this machine's own
if [ -z "$M1_PROGRAM" ]; then
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build --offline --locked -q -p host-node -p host-home ) > "$T/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/oneiron
fi
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
W=$(python3 -I -c 'import random, string; print("".join(random.choice(string.ascii_lowercase) for _ in range(9)))')

# text <file> <word>: a fixture text of 120 lines, not all of it ASCII
text() { local i; for i in $(seq 1 120); do printf 'Line %s of the %s%s: 0,71 m at the quay — measured twice, “kept”.\n' "$i" "$W" "$2"; done > "$1"; }
# move <resident>: the command on its fixture folder, its output in $T/move.<resident>
move() {
  WORKING_DIRS=("$T/folder-$1/work")
  move_resident_in "$1" "$T/folder-$1" > "$T/move.$1" 2>&1 || red "$1 did not move in: $WHY $(first "$T/move.$1")"
}
# note_of <resident> <path>: the note its last move carried that file as
note_of() { sed -n "s|^carried now: [a-z]* \([^ ]*\) $2\$|\1|p" "$T/move.$1"; }
level_of() {  # level_of <place> <kind>: its level in force there, as the Owner's notes.kind.list gives it
  oa call notes.kind.list --place "$1" null 2> "$T/kinds.seen.err" | unwrap \
    | python3 -I -c 'import json, sys; print(next(k["level"] for k in json.load(sys.stdin) if k["kind"] == sys.argv[1]))' "$2" 2> /dev/null
}
member_at() {  # member_at <who> <place>: the Owner makes that one a member there
  ask "grant.give_role of member at that place to $1" "$T/member" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$(rec "$1" person)" PLACE "$2")" \
    && [ "$(jget "$T/member" answer)" = done ] || red "$1 was not made a member: ${WHY:-$(first "$T/member")}"
}
# list_as <who> <place> <out>: notes.list at the place with that one's own key, answered to that person
list_as() {
  lead_a_as "$FA/lead-$1" call notes.list --place "$2" "$M2_NOTES" > "$3" 2> "$3.err" && [ "$(actor "$3")" = "$(rec "$1" person)" ] \
    || red "notes.list as $1: $(first "$3.err" "$3")"
}
in_list() {  # in_list <list> <writer> <note> <title>: that list gives the note, by that writer and under that title
  unwrap < "$1" | python3 -I -c '
import json, sys
sys.exit(not any([n["writer"], n["note"], n["title"]] == sys.argv[1:] for n in json.load(sys.stdin)))' "${@:2}"
}
# reads_whole <who> <place> <note> <file>: notes.brief.view with that one's own key gives the file's text, byte for byte
reads_whole() {
  lead_a_as "$FA/lead-$1" call notes.brief.view --place "$2" "{\"note\":\"$3\"}" > "$T/view" 2> "$T/view.err" && [ "$(actor "$T/view")" = "$(rec "$1" person)" ] \
    && unwrap < "$T/view" | python3 -I -c 'import json, sys; sys.exit(json.load(sys.stdin)["text"].encode() != open(sys.argv[1], "rb").read())' "$4"
}
# not_given <who> <place> <list> <note>: neither that one's list, read before, nor its notes.brief.view gives the note
not_given() {
  grep -qF -- "$4" "$3" && return 1
  lead_a_as "$FA/lead-$1" call notes.brief.view --place "$2" "{\"note\":\"$4\"}" > "$T/view" 2> "$T/view.err" && return 1
  [ "$(jget "$T/view" word)" = notes.no_such_note ]
}
# given <act> <who> <resident> <place> <list> <note> <title> <file>: who is given that note of the resident's, in the list
# by its writer and title, and by its text the file's whole
given() {
  [ -n "$6" ] || red "$1: \"$7\" was not carried: $(first "$T/move.$3")"
  in_list "$5" "$(rec "$3" person)" "$6" "$7" || red "$1: notes.list does not give $2 $3's note \"$7\" (${6:0:12})"
  reads_whole "$2" "$4" "$6" "$8" || red "$1: notes.brief.view does not give $2 $3's note \"$7\" (${6:0:12}) whole: $(first "$T/view.err" "$T/view")"
}
# file_given <act> <who> <resident> <place> <list> <path>: the same of the file at that path of the resident's folder
file_given() { given "${@:1:5}" "$(note_of "$3" "$6")" "carried $6" "$T/folder-$3/$6"; }

# ---- 1 move
F=$T/folder-newcomer; mkdir -p "$F/memory" "$F/work"
printf 'Newcomer keeps the %sharbour tables.\n\nworking folder: %s\n' "$W" "$F/work" > "$F/CHARTER.md"
text "$F/HANDOVER.md" handover; text "$F/STATE.md" state; text "$F/JOURNAL.md" journal
text "$F/memory/research.md" research; text "$F/work/spec.md" spec
move newcomer
P=$(rec newcomer person); PLACE_N=$(rec newcomer place)
for kind in memory document plan; do
  level=$(level_of "$PLACE_N" "$kind"); [ "$level" = vault ] || red "1 move: the kind $kind at newcomer's place is at level ${level:-unknown}, not vault"
done
echo "1 move: green (newcomer is ${P:0:12}, $(grep -c '^carried now: ' "$T/move.newcomer") files and its charter carried in; the kinds memory and document are at plan's level, vault)"

# ---- 2 shut
attach reader > "$T/attach.reader" 2>&1 || red "2 shut: reader was not attached: $WHY"
R=$(rec reader person)
[ -n "$R" ] && [ "$R" != "$P" ] && [ "$R" != "$OWNER" ] || red "2 shut: reader is no person of its own"
lead_a_as "$FA/lead-reader" call notes.list --place "$PLACE_N" "$M2_NOTES" > "$T/shut" 2> "$T/shut.err" && red "2 shut: reader lists newcomer's place with no role there"
[ "$(jget "$T/shut" word)" = grant.missing_power ] || red "2 shut: notes.list with no role there was not refused grant.missing_power: $(first "$T/shut.err" "$T/shut")"
echo "2 shut: green (reader is ${R:0:12}, neither the Owner nor newcomer; with no role at newcomer's place notes.list there is refused it)"

# ---- 3 open
member_at reader "$PLACE_N"
list_as reader "$PLACE_N" "$T/list.reader"
for path in memory/research.md work/spec.md HANDOVER.md STATE.md; do file_given "3 open" reader newcomer "$PLACE_N" "$T/list.reader" "$path"; done
C=$(sed -n "s/^the charter: carried now as the resident's note \([^,]*\), .*/\1/p" "$T/move.newcomer")
{ printf '# CHARTER.md: standing words, carried in at the move\n\n'; cat "$F/CHARTER.md"; } > "$T/charter.whole"
given "3 open" reader newcomer "$PLACE_N" "$T/list.reader" "$C" "charter: CHARTER.md, carried in at the move" "$T/charter.whole"
echo "3 open: green (a member at newcomer's place, reader lists there and reads whole, with its own key, the carried memory/research.md and work/spec.md, the handover, the state and the charter)"

# ---- 4 journal
J=$(note_of newcomer JOURNAL.md); level=$(level_of "$PLACE_N" diary)
[ "$level" = writer_only ] || red "4 journal: the shipped kind diary is at level ${level:-unknown}, not writer_only"
list_as newcomer "$PLACE_N" "$T/list.newcomer"
file_given "4 journal" newcomer newcomer "$PLACE_N" "$T/list.newcomer" JOURNAL.md
not_given reader "$PLACE_N" "$T/list.reader" "$J" || red "4 journal: reader is given newcomer's journal, whose kind is its writer's alone: $(first "$T/view.err" "$T/view")"
echo "4 journal: green (carried at its kind's own level, writer_only: newcomer lists it and reads it whole, reader is given it by neither read)"

# ---- 5 stands
# opens <kind>: the Owner sets notes.kind.level to vault at the row of the kind registered at elder's place. The kind stood
# in newcomer's world first, so its row in elder's is keyed by the name, a zero byte and the world (pack-notes, kind_key_in)
opens() {
  local at; at=$(python3 -I -c 'import json, sys
key = sys.argv[2].encode() + b"\0" + bytes.fromhex(json.loads(sys.argv[1])["world"])
print(json.dumps({"at": {"key": "notes.kind.level", "kind": "notes.kind", "row": {"table": "notes.kind", "key": list(key)}, "person": None}, "value": {"Text": "vault"}}))' "$PLACE_E" "$1")
  ask "setting.set_at_row of notes.kind.level for $1" "$T/level" oa call setting.set_at_row --place "$PLACE_E" "$at" \
    && [ "$(jget "$T/level" answer)" = done ] && [ "$(level_of "$PLACE_E" "$1")" = vault ] || red "5 stands: the Owner did not open the kind $1 at elder's place: ${WHY:-$(first "$T/level")}"
}
E=$T/folder-elder; mkdir -p "$E/memory" "$E/work"
printf 'Elder keeps the %slantern ledger.\n\nworking folder: %s\n' "$W" "$E/work" > "$E/CHARTER.md"
text "$E/memory/before.md" oil; text "$E/work/before.md" wicks
attach elder > "$T/attach.elder" 2>&1 || red "5 stands: elder was not attached: $WHY"
PLACE_E=$(rec elder place)
for form in "$M3_MEMORY_KIND" "$M3_DOCUMENT_KIND"; do
  ask "notes.kind.register at elder's place" "$T/kind.before" oa call notes.kind.register --place "$PLACE_E" "${form/\"level\":\"vault\"/\"level\":\"writer_only\"}" \
    && [ "$(jget "$T/kind.before" answer)" = done ] || red "5 stands: a kind was not registered at elder's place: ${WHY:-$(first "$T/kind.before")}"
done
member_at reader "$PLACE_E"
move elder
for kind in memory document; do
  grep -q "^the kind $kind stands at the resident's place already, at level writer_only: left as it stands" "$T/move.elder" && [ "$(level_of "$PLACE_E" "$kind")" = writer_only ] \
    || red "5 stands: the move did not say that the kind $kind stands at writer_only, or changed it: $(level_of "$PLACE_E" "$kind"), $(first "$T/move.elder")"
done
list_as elder "$PLACE_E" "$T/list.elder"; list_as reader "$PLACE_E" "$T/list.reader"
for path in memory/before.md work/before.md; do
  file_given "5 stands" elder elder "$PLACE_E" "$T/list.elder" "$path"
  not_given reader "$PLACE_E" "$T/list.reader" "$(note_of elder "$path")" || red "5 stands: reader is given elder's $path, whose kind stands at writer_only: $(first "$T/view.err" "$T/view")"
done
opens memory; opens document
text "$E/memory/after.md" glass; text "$E/work/after.md" hooks
move elder
list_as reader "$PLACE_E" "$T/list.reader"
for path in memory/after.md work/after.md; do file_given "5 stands" reader elder "$PLACE_E" "$T/list.reader" "$path"; done
echo "5 stands: green (kinds that stood at writer_only at elder's place: the move went on, left them and carried at that level, for elder alone; with the Owner's notes.kind.level at vault for both, reader lists and reads whole what the next move carried)"
echo "resident open level: green: a second member with read access at the resident's place lists there and reads whole, with its own key, the memory note and the work text carried in; the move sets no level of its own: each carried note is at the level its kind has in the vault"
