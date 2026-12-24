#!/usr/bin/env bash
# resident_moves_in.sh: A RESIDENT MOVES INTO A STANDING VAULT BY ONE COMMAND (row m3-resident-moves-in-by-one-command;
# the owner's line 4: the continuity of the house's people is the Engine itself).
# M3 piece: 5
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), no unit, no lane or trial
# folder, no real resident's folder (each folder is a FIXTURE this check makes), no resident started or switched, no key
# printed, no model call and no pin. The command is tools/m3/move_resident_in.sh (sourced: move_resident_in). The vault
# already holds one resident, keeper, moved in by it from a fixture folder of its own (a handover, two memory notes),
# with a held decision and a kept turn of its own. Then, on a fixture folder of a handover, five memory notes (and the
# index MEMORY.md beside them) and a journal:
#   1 move     newcomer moves in by the same command: its person, its own place and room, its kit in its folder, its
#              start line printed, and seven notes carried (the handover as its plan, five memory, the journal as a
#              diary), each written by its own key; the fixture's files are as they were;
#   2 recall   its first hook start, by the start line the command printed, recalls for its person the handover (its
#              note with its text) and the five memory notes; its turn is kept by hook end;
#   3 held     the Owner reads the seven whole (memory.read_document_at); keeper, with no role at newcomer's place, reads
#              none of them (its hook start asked with their own words, notes.find, notes.list and
#              memory.read_document_at by id, at its place and at newcomer's) and newcomer none of keeper's (what a member
#              at the place is given of them: tools/m3/move_resident_open_level_check.sh);
#   4 standing keeper's record, its notes (as it reads them) and its room's turns read the same as before newcomer came;
#   5 same     a new session with the kit in newcomer's folder speaks as the SAME person and recalls the same notes;
#   6 again    the command run again for newcomer and keeper adds nothing: the same records, kits, places, rooms, keys
#              and notes, no note twice;
#   7 keys     (a) the resident's key on A and its key on B have distinct public halves (key.public alone, never a
#              private key) in mode 700 folders, and (b) both keys speak as the resident;
#   8 refusal  (c) when A's lead key cannot sign for B's people.enrol_key, attach ends red with a named error line,
#              writes no lead-<name>.made and leaves B's key unbound (people.key_not_bound); a leftover key folder on B
#              alone triggers the half-made refusal without writing KA or lead-<name>.made.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/resident_moves_in.sh [--keep]
# One line an act, then the last line: "resident move-in: green: ..." or "resident move-in: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_resident_in.sh
. "$here/move_resident_in.sh"
red() { echo "resident move-in: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
W=$(python3 -I -c 'import random, string; print("".join(random.choice(string.ascii_lowercase) for _ in range(9)))')
# move <resident>: the command, its output in $T/move.<resident>
move() { move_resident_in "$1" "$T/folder-$1" > "$T/move.$1" 2>&1 || red "$1 did not move in: $WHY $(first "$T/move.$1")"; }
# as_r <resident> <session> <args...>: the program as the resident, at the seats' side of A's door
as_r() {
  local r=$1 s=$2; shift 2
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$r" ONEIRON_PLACE="$(rec "$r" place)" ONEIRON_ROOM="$(rec "$r" room)" \
      ONEIRON_SESSION="$s" timeout "${M1_CALL_SECS:-60}" "$PA" "$@" )
}
# own_notes <resident> <out>: the notes at its place as the resident itself lists them: id, kind, title, writer, version
own_notes() {
  as_r "$1" "$1-read" call notes.list --place "$(rec "$1" place)" "$M2_NOTES" | unwrap \
    | python3 -I -c 'import json, sys; [print(n["note"], n["kind"], json.dumps(n["title"]), n["writer"], json.dumps(n.get("version"), sort_keys=True)) for n in sorted(json.load(sys.stdin), key=lambda n: n["note"])]' > "$2" 2> "$2.err"
}
# read_by_id <out> <reader: owner or a resident> <place> <note>: memory.read_document_at of the note's text, whole
read_by_id() {
  local args="{\"document\":{\"entity\":\"$4\",\"fork\":null},\"at\":null,\"offset\":0,\"count\":200000}"
  if [ "$2" = owner ]; then oa call memory.read_document_at --place "$3" "$args"; else as_r "$2" "$2-read" call memory.read_document_at --place "$3" "$args"; fi > "$1" 2>&1
}
text_read() { [ "$(jget "$1" answer 2> /dev/null)" = done ] && unwrap < "$1" | python3 -I -c 'import json, sys; d = json.load(sys.stdin); sys.stdout.write(d["text"] if isinstance(d, dict) and d.get("text") else "")' 2> /dev/null; }
snapshot() {  # snapshot <resident> <out>: its record, its own read of its notes, the Owner's read of its room's turns
  { cat "$FA/lead-$1.made"
    own_notes "$1" "$2.notes" && cat "$2.notes"
    oa call talk.read.room --place "$(rec "$1" place)" "{\"room\":\"$(rec "$1" room)\",\"after\":null,\"rows\":null}" | unwrap \
      | python3 -I -c 'import json, sys; [print(t["turn"], t["end"], t["row"]["author"], len(t["messages"])) for t in json.load(sys.stdin)["turns"]]'
  } > "$2" 2> "$2.err"
}
tree_sum() { ( cd "$1" && find . -path ./.oneiron -prune -o -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -c1-16 ); }

# ---- the standing resident, keeper: moved in from a fixture of its own, a held decision and a kept turn
F=$T/folder-keeper; mkdir -p "$F/memory"
printf 'Handover of keeper: the %slantern ledger is balanced through November; next, the December pages.\n' "$W" > "$F/HANDOVER.md"
printf -- '---\nname: lantern oil\ntype: project\n---\nThe %slantern oil is bought in spring, never in winter.\n' "$W" > "$F/memory/project_lantern_oil.md"
printf -- '---\nname: lantern wicks\ntype: reference\n---\nThe %slantern wicks are kept in the blue chest.\n' "$W" > "$F/memory/reference_lantern_wicks.md"
move keeper
grep -q "^carried before: 0$" "$T/move.keeper" && [ "$(grep -c '^carried now: ' "$T/move.keeper")" = 3 ] || red "keeper's move carried not three notes: $(first "$T/move.keeper")"
KEEPER_IDS=$(sed -n 's/^carried now: [a-z]* \([^ ]*\) .*/\1/p' "$T/move.keeper")
note_json() { python3 -I -c 'import json, sys; print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "text": sys.argv[3], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": "writer_only", "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
as_r keeper keeper-s1 hook start --session keeper-s1 --query "the ${W}lantern ledger" > "$T/k.start" 2> "$T/k.start.err" || red "keeper's hook start: $(first "$T/k.start.err")"
as_r keeper keeper-s1 call notes.create --place "$(rec keeper place)" "$(note_json decision "keeper's decision" "The ${W}lantern ledger closes on the last night of each month.")" > "$T/k.note" 2> "$T/k.note.err" \
  && [ "$(jget "$T/k.note" answer)" = done ] || red "keeper's held decision: $(first "$T/k.note.err" "$T/k.note")"
KEEPER_IDS="$KEEPER_IDS"$'\n'"$(unwrap < "$T/k.note" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])')"
printf 'asked: the %slantern ledger\ndone and said: keeper balanced the ledger\n' "$W" | as_r keeper keeper-s1 hook end --session keeper-s1 > "$T/k.end" 2> "$T/k.end.err" || red "keeper's hook end: $(first "$T/k.end.err")"
grep -q '^kept turn ' "$T/k.end" || red "keeper's hook end kept no turn: $(first "$T/k.end" "$T/k.end.err")"
snapshot keeper "$T/keeper.before"
[ "$(grep -c . "$T/keeper.before.notes")" = 4 ] || red "keeper does not read its four notes: $(first "$T/keeper.before.notes" "$T/keeper.before.notes.err" "$T/keeper.before.err")"
echo "standing: keeper moved in (person $(rec keeper person | cut -c1-12), place $(rec keeper place | cut -c1-40), room $(rec keeper room | cut -c1-12)) with three carried notes, a held decision and a kept turn"

# ---- 1 move: newcomer from the fixture folder
F=$T/folder-newcomer; mkdir -p "$F/memory"
printf 'Handover of newcomer, the last session outside:\n- done: the %sharbour tide tables for the north quay, up to March\n- next: the south quay, then the %sferry timetable\n' "$W" "$W" > "$F/HANDOVER.md"
mem() { printf -- '---\nname: %s\ndescription: %s\ntype: %s\n---\n%s\n' "$2" "$2" "$3" "$4" > "$F/memory/$1.md"; }
mem user_owner "who the owner is" user "The owner reads the ${W}harbour reports in the morning, short lines first."
mem feedback_short "short reports" feedback "Keep each ${W}harbour report under twenty lines; the owner said so twice."
mem project_tides "the tide tables" project "The ${W}harbour tide tables come from the port office, one sheet a month."
mem reference_charts "the quay charts" reference "The ${W}harbour quay charts are in the archive, drawer seven."
mem project_ferry "the ferry timetable" project "The ${W}harbour ferry timetable changes on the first of April."
printf -- '- [who the owner is](user_owner.md)\n- [short reports](feedback_short.md)\n' > "$F/memory/MEMORY.md"
printf '# Journal of newcomer\n\n2026-12-06: walked the %sgull pier; counted the bollards.\n2026-12-07: wrote the north quay tables.\n' "$W" > "$F/JOURNAL.md"
sum0=$(tree_sum "$F")
move newcomer
P=$(rec newcomer person); PLACE_N=$(rec newcomer place); ROOM_N=$(rec newcomer room)
for f in person place room; do [ "$(rec newcomer $f)" != "$(rec keeper $f)" ] || red "1 move: newcomer's $f is keeper's"; done
[ -s "$F/.oneiron/kit.txt" ] && [ "$(stat -c %a "$F/.oneiron/kit.txt")" = 600 ] && grep -qF -- "$ROOM_N" "$F/.oneiron/kit.txt" && ! grep -qF -- "lead-keeper" "$F/.oneiron/kit.txt" \
  || red "1 move: the kit in newcomer's folder is missing, not mode 600, names no room of its own or names keeper's key"
START=$(sed -n '/^the resident.s start line/{n;p;q}' "$T/move.newcomer")
[[ "$START" == *"hook start --query"* ]] || red "1 move: the command printed no start line: $(first "$T/move.newcomer")"
grep -q "^carried before: 0$" "$T/move.newcomer" || red "1 move: the first move found notes carried before"
declare -A NOTE_OF
while read -r kind id rel; do NOTE_OF[$rel]=$id; done < <(sed -n 's/^carried now: //p' "$T/move.newcomer")
for rel in HANDOVER.md memory/user_owner.md memory/feedback_short.md memory/project_tides.md memory/reference_charts.md memory/project_ferry.md JOURNAL.md; do
  [ -n "${NOTE_OF[$rel]:-}" ] || red "1 move: $rel was not carried: $(first "$T/move.newcomer")"
done
[ "${#NOTE_OF[@]}" = 7 ] || red "1 move: ${#NOTE_OF[@]} notes carried, not seven (MEMORY.md is the index and is not carried)"
grep -q "^carried now: plan ${NOTE_OF[HANDOVER.md]} " "$T/move.newcomer" && grep -q "^carried now: diary ${NOTE_OF[JOURNAL.md]} " "$T/move.newcomer" \
  && [ "$(grep -c '^carried now: memory ' "$T/move.newcomer")" = 5 ] || red "1 move: the handover is no plan, the journal no diary, or not five memory notes"
as_r newcomer n-list call notes.list --place "$PLACE_N" "$M2_NOTES" > "$T/n.list" 2> "$T/n.list.err" || red "1 move: notes.list as newcomer: $(first "$T/n.list.err")"
unwrap < "$T/n.list" | python3 -I -c '
import json, sys
mine = {n["note"]: n for n in json.load(sys.stdin)}
for i in sys.argv[2:]:
    n = mine.get(i)
    if not n or n["writer"] != sys.argv[1] or not n["title"].startswith("carried "):
        sys.exit("the note %s is not read by newcomer as its own carried note" % i)' "$P" "${NOTE_OF[@]}" 2> "$T/n.own" || red "1 move: $(first "$T/n.own")"
[ "$(tree_sum "$F")" = "$sum0" ] || red "1 move: the command changed a file of the fixture folder (beyond .oneiron/)"
echo "1 move: green (newcomer is the person ${P:0:12}, its own place $(echo "$PLACE_N" | cut -c1-40) and room ${ROOM_N:0:12}; its kit in its folder; its start line printed; 7 notes carried as its own: the handover a plan, 5 memory, the journal a diary; MEMORY.md, the index, not carried; the fixture unchanged)"

# ---- 2 recall: the first hook start by the printed start line
words="${W}harbour"
( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole TASK="$words" ONEIRON_SESSION=newcomer-s1 bash -c "$START --session newcomer-s1" ) > "$T/n.start" 2> "$T/n.start.err" \
  || red "2 recall: the start line exited non-zero: $(first "$T/n.start.err" "$T/n.start")"
recalls() {  # recalls <recall file> <what>: for newcomer, the handover's note with its text, and the five memory notes
  local f=$1 rel
  grep -q "^the vault recalls for $P " "$f" || { WHY="$2: the recall is not for newcomer ${P:0:12}: $(head -1 "$f")"; return 1; }
  # A NOTE STANDS ONCE (row a-fresh-session-start-shows-carried-parts-until-seen): the handover's text is in its block (the
  # note's line, then the text a line each, "  | ...") while that block stands, else on the line of the newest plan
  awk -v note="- note ${NOTE_OF[HANDOVER.md]}" -v text="${W}ferry timetable" '
    on && /^  \|( |$)/ { if (index($0, text)) held = 1; next }
    { on = 0 }
    index($0, note) { on = 1; if (index($0, "your newest plan") && index($0, text)) held = 1 }
    END { exit !held }' "$f" \
    || { WHY="$2: the recall does not show the handover ${NOTE_OF[HANDOVER.md]:0:12} with its text, in its block or as the newest plan: $(first "$f")"; return 1; }
  for rel in user_owner feedback_short project_tides reference_charts project_ferry; do
    grep -qF -- "- note ${NOTE_OF[memory/$rel.md]}" "$f" || { WHY="$2: the recall does not show the memory note $rel ${NOTE_OF[memory/$rel.md]:0:12}: $(first "$f")"; return 1; }
  done
}
recalls "$T/n.start" "2 recall" || red "$WHY"
printf 'asked: %s\ndone and said: newcomer read its carried notes\n' "$words" \
  | ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-newcomer" ONEIRON_PLACE="$PLACE_N" ONEIRON_ROOM="$ROOM_N" "$PA" hook end --session newcomer-s1 ) > "$T/n.end" 2> "$T/n.end.err" \
  || red "2 recall: hook end exited non-zero: $(first "$T/n.end.err")"
grep -q '^kept turn ' "$T/n.end" || red "2 recall: hook end kept no turn: $(first "$T/n.end" "$T/n.end.err")"
echo "2 recall: green (the first hook start, by the printed start line, recalled for ${P:0:12} the handover with its text and the five memory notes; its turn kept by hook end)"

# ---- 3 held: the Owner reads the seven; neither resident reads the other's
for rel in "${!NOTE_OF[@]}"; do
  read_by_id "$T/o.read" owner "$PLACE_N" "${NOTE_OF[$rel]}"
  [ "$(text_read "$T/o.read")" = "$(cat "$F/$rel")" ] || red "3 held: the Owner does not read newcomer's carried $rel (${NOTE_OF[$rel]:0:12}) whole: $(first "$T/o.read")"
done
leaks=""
# looks <reader> <other> <words> <ids...>: the reader's hook start with the words (at its place, in no room), notes.find
# and notes.list at its own place and at the other's show none of the ids
looks() {
  local r=$1 o=$2 w=$3 at pl; shift 3
  # with no room: the look opens no turn, so keeper's room reads the same after it
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$r" ONEIRON_PLACE="$(rec "$r" place)" timeout "${M1_CALL_SECS:-60}" "$PA" hook start --query "$w" ) \
    > "$T/look.$r" 2> "$T/look.$r.err" || red "3 held: $r's hook start: $(first "$T/look.$r.err")"
  for at in "$r" "$o"; do
    pl=$(rec "$at" place)
    as_r "$r" "$r-look" call notes.find --place "$pl" "$(fill "$M1_FIND" WORDS "$w")" > "$T/look.$r.find.$at" 2>&1
    as_r "$r" "$r-look" call notes.list --place "$pl" "$M2_NOTES" > "$T/look.$r.list.$at" 2>&1
  done
  for id in "$@"; do
    cat "$T/look.$r" "$T/look.$r".find.* "$T/look.$r".list.* | grep -qF -- "$id" && leaks="$leaks $r:${id:0:12}"
    for at in "$r" "$o"; do
      read_by_id "$T/look.$r.read" "$r" "$(rec "$at" place)" "$id"
      [ -z "$(text_read "$T/look.$r.read")" ] || leaks="$leaks $r:read-at-$at:${id:0:12}"
    done
  done
  grep -q "^the vault recalls for $(rec "$r" person) " "$T/look.$r" || red "3 held: $r's hook start is not for its own person: $(first "$T/look.$r")"
}
looks keeper newcomer "${W}harbour ${W}ferry ${W}gull tide quay ferry journal" "${NOTE_OF[@]}"
# shellcheck disable=SC2086
looks newcomer keeper "${W}lantern ledger oil wicks decision" $KEEPER_IDS
[ -z "$leaks" ] || red "3 held: a resident read the other's held notes:$leaks"
echo "3 held: green (the Owner reads newcomer's seven whole by memory.read_document_at; keeper's hook start, notes.find, notes.list and the same read by id, at its place and at newcomer's, show none of them; newcomer's none of keeper's four)"

# ---- 4 standing: keeper unchanged
snapshot keeper "$T/keeper.after"
cmp -s "$T/keeper.before" "$T/keeper.after" || red "4 standing: keeper does not read the same: $(diff "$T/keeper.before" "$T/keeper.after" | head -4 | tr '\n' ' ')"
echo "4 standing: green (keeper's record, its four notes and its room's turns read the same)"

# ---- 5 same: a new session with the kit in newcomer's folder
vars=$(grep -m1 '^export ONEIRON_DOOR=' "$F/.oneiron/kit.txt") || red "5 same: the kit names no hooks' variables"
( cd "$F" && env -i PATH=/usr/bin:/bin bash -c "$vars && ONEIRON_SESSION=newcomer-s2 $(printf %q "$PA") call people.read --place \"\$ONEIRON_PLACE\" null" ) > "$T/s2.people" 2> "$T/s2.people.err" \
  || red "5 same: people.read with the kit: $(first "$T/s2.people.err")"
[ "$(actor "$T/s2.people")" = "$P" ] || red "5 same: the new session speaks as $(actor "$T/s2.people"), not newcomer ${P:0:12}"
( cd "$F" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole bash -c "$vars && $(printf %q "$PA") hook start --session newcomer-s2 --query $(printf %q "$words")" ) > "$T/s2.start" 2> "$T/s2.start.err" \
  || red "5 same: hook start with the kit: $(first "$T/s2.start.err")"
recalls "$T/s2.start" "5 same" || red "$WHY"
printf 'asked: %s\ndone and said: the second session\n' "$words" | ( cd "$F" && env -i PATH=/usr/bin:/bin bash -c "$vars && $(printf %q "$PA") hook end --session newcomer-s2" ) > /dev/null 2>&1
echo "5 same: green (a new session with the kit in the folder speaks as ${P:0:12} and recalls the same handover and five memory notes)"

# ---- 6 again: the command run again adds nothing
for r in keeper newcomer; do
  cp "$FA/lead-$r.made" "$T/made.$r"; cp "$T/folder-$r/.oneiron/kit.txt" "$T/kit.$r"; own_notes "$r" "$T/notes0.$r"
  cp "$FA/lead-$r/key.public" "$T/pub.a.$r"; cp "$TB/lead-$r/key.public" "$T/pub.b.$r"
done
cp "$FA/places" "$T/places.0"; cp "$FA/rooms" "$T/rooms.0"
move newcomer; cp "$T/move.newcomer" "$T/move.newcomer.again"; move keeper
grep -q '^carried now: ' "$T/move.newcomer.again" "$T/move.keeper" && red "6 again: the second run carried a note again: $(grep -h '^carried now: ' "$T/move.newcomer.again" "$T/move.keeper" | head -2 | tr '\n' ' ')"
grep -q '^carried before: 7$' "$T/move.newcomer.again" && grep -q '^carried before: 3$' "$T/move.keeper" || red "6 again: the second run did not find the 7 and 3 notes carried before"
for r in keeper newcomer; do
  own_notes "$r" "$T/notes1.$r"
  cmp -s "$FA/lead-$r.made" "$T/made.$r" && cmp -s "$T/folder-$r/.oneiron/kit.txt" "$T/kit.$r" && cmp -s "$T/notes0.$r" "$T/notes1.$r" \
    && cmp -s "$FA/lead-$r/key.public" "$T/pub.a.$r" && cmp -s "$TB/lead-$r/key.public" "$T/pub.b.$r" \
    || red "6 again: the second run changed $r's record, kit, keys or notes"
done
cmp -s "$FA/places" "$T/places.0" && cmp -s "$FA/rooms" "$T/rooms.0" || red "6 again: the second run added a place or a room"
echo "6 again: green (run again for newcomer and keeper: carried now none, carried before 7 and 3; the same records, kits, keys, places, rooms and notes)"

# ---- 7 keys: (a) distinct keys on A and B (public halves only, mode 700), (b) both speak as the resident
for r in keeper newcomer; do
  [ -s "$FA/lead-$r/key.public" ] && [ -s "$TB/lead-$r/key.public" ] || red "7 keys: $r is missing key.public on A or B"
  [ "$(stat -c %a "$FA/lead-$r")" = 700 ] && [ "$(stat -c %a "$TB/lead-$r")" = 700 ] || red "7 keys: $r key folder is not mode 700 on A and B"
  ! cmp -s "$FA/lead-$r/key.public" "$TB/lead-$r/key.public" || red "7 keys: (a) $r has the same public key on A and on B (expected distinct per-host keys)"
  python3 -I -c 'import json, sys; a, b = json.load(open(sys.argv[1])), json.load(open(sys.argv[2])); sys.exit(0 if isinstance(a, str) and isinstance(b, str) and a and b and a != b else 1)' "$FA/lead-$r/key.public" "$TB/lead-$r/key.public" \
    || red "7 keys: (a) $r key.public on A and B did not parse as two distinct public keys"
  attached "$r" && speaks a 60 && speaks b 90 || red "7 keys: (b) $r keys do not both speak on A and B: $WHY"
done
echo "7 keys: green ((a) distinct keys on A and B for keeper and newcomer by key.public alone, mode 700 on both hosts; (b) both A's key and B's key speak as each resident)"

# ---- 8 refusal: (c) A's lead key cannot sign for B's enrolment -> red with named error, no .made, B's key unbound; leftover folder on B alone -> half-made refusal
cp "$FA/places" "$T/places.ref"; cp "$FA/rooms" "$T/rooms.ref"
orig_ob=$(declare -f ob)
eval "_res_orig_$orig_ob"
ob() {
  local rc=0
  _res_orig_ob "$@" || rc=$?
  if [ "${1:-}" = key ] && [ "${2:-}" = new ]; then
    rm -f "$KA/key.public"
  fi
  return "$rc"
}
WHY=""
if attach refuser > "$T/refuser.out" 2> "$T/refuser.err"; then
  eval "$orig_ob"; unset -f _res_orig_ob
  red "8 refusal: (c) attach refuser succeeded even though A's lead key could not sign for B's enrolment"
fi
eval "$orig_ob"; unset -f _res_orig_ob
[ -n "$WHY" ] && [[ "$WHY" == *people.enrol_key* ]] || red "8 refusal: (c) attach refuser did not fail with a named people.enrol_key error: $WHY"
[ ! -e "$FA/lead-refuser.made" ] || red "8 refusal: (c) attach refuser wrote lead-refuser.made after enrolment refusal"
cmp -s "$FA/places" "$T/places.ref" && cmp -s "$FA/rooms" "$T/rooms.ref" || red "8 refusal: (c) attach refuser updated places or rooms after refusal"
[ -s "$TB/lead-refuser/key.public" ] || red "8 refusal: (c) B's key folder was not created before refusal"
ref_b_rc=0
for _try in 1 2 3; do
  ref_b_rc=0
  lead_b call people.read --place "$COMPANY" null > "$T/refuser.b" 2>&1 || ref_b_rc=$?
  if [ "$ref_b_rc" = 0 ] || [ -s "$T/refuser.b" ]; then break; fi
  sleep 1
done
if [ "$ref_b_rc" = 0 ]; then
  red "8 refusal: (c) refuser's key on B spoke even though enrolment was refused: $(first "$T/refuser.b")"
fi
grep -q 'people.key_not_bound' "$T/refuser.b" || red "8 refusal: (c) refuser's unbound key on B was not refused people.key_not_bound: $(first "$T/refuser.b")"
rm -rf "$FA/lead-refuser"
[ ! -e "$FA/lead-refuser" ] && [ -d "$TB/lead-refuser" ] && [ ! -e "$FA/lead-refuser.made" ] || red "8 refusal: setup for B-only half-made folder failed"
WHY=""
if attach refuser > "$T/bhalf.out" 2> "$T/bhalf.err"; then
  red "8 refusal: attach refuser succeeded with a leftover key folder on B alone"
fi
[[ "$WHY" == *'move the folder away on both machines, then attach'* ]] || red "8 refusal: leftover folder on B alone did not print the half-made refusal guidance: $WHY"
[ ! -e "$FA/lead-refuser" ] && [ ! -e "$FA/lead-refuser.made" ] && [ -s "$TB/lead-refuser/key.public" ] || red "8 refusal: half-made refusal on B alone created KA or .made or altered KB"
snapshot keeper "$T/keeper.end"
cmp -s "$T/keeper.before" "$T/keeper.end" || red "8 refusal: standing keeper changed after refusal checks"
echo "8 refusal: green ((c) when A's lead key cannot sign for B's people.enrol_key, attach ended red with a named error, wrote no lead-refuser.made and left B's key unbound (people.key_not_bound); a leftover key folder on B alone triggered the half-made refusal without creating KA or .made; keeper unchanged)"
echo "resident move-in: green: newcomer moved in by one command as the person $P (place $(echo "$PLACE_N" | cut -c1-40), room ${ROOM_N:0:12}), 7 notes carried; its first hook start recalled them; neither resident, with no role at the other's place, read the other's notes; keeper unchanged; a new session the same person; the second run adding nothing; (a) distinct keys on A and B both speaking as the resident; (c) enrolment refusal without lead-<name>.made and half-made refusal on B alone"
