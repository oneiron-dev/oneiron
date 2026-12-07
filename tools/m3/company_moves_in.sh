#!/usr/bin/env bash
# company_moves_in.sh: A COMPANY MOVES INTO A STANDING VAULT BY ONE COMMAND (row m3-company-moves-in-by-one-command).
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), no unit, no lane or trial
# folder, no real company's folder, no lead started, no key printed. The command is tools/m3/move_company_in.sh (sourced:
# move_company_in). The vault already holds one company, co1, moved in by it: its lead writes two notes at its place and
# keeps a turn in its room (hook start, hook end). Then:
#   second    co2 moves in by the same command: a place, a room and a lead of its own, none of co1's;
#   first     co1's record, notes and room's turns read the same as before co2 came;
#   again     the command run again for co2 (and co1) adds nothing: the same records, places, rooms and kits;
#   apart     co2's lead keeps a turn; each lead's hook start shows its own room's turn and not the other's;
#   rows      neither lead reads the other's notes (notes.list at the other's place) or room (talk.read.room).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/company_moves_in.sh [--keep]
# One line a case, then the last line: "company moves in: green: ..." or "company moves in: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "company moves in: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
move() { move_company_in "$1" "$T/folder-$1" > "$T/move.$1" 2>&1 || red "$1 did not move in: $WHY $(first "$T/move.$1")"; }
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
# turn <company> <word>: a kept turn of the lead, asked about <word>, said "<word>-done"
turn() {
  as_lead "$1" hook start --query "the $2 ledger" > "$T/start0.$1" 2> "$T/start0.$1.err" || red "$1's hook start: $(first "$T/start0.$1.err")"
  printf 'asked: the %s ledger\ndone and said: %s-done, the ledger is folded\n' "$2" "$2" | as_lead "$1" hook end > "$T/end.$1" 2> "$T/end.$1.err" \
    || red "$1's hook end: $(first "$T/end.$1.err")"
  grep -q '^kept turn ' "$T/end.$1" || red "$1's hook end kept no turn: $(first "$T/end.$1" "$T/end.$1.err")"
}
# snapshot <company> <out>: the record, and the Owner's read of the company's notes and room
snapshot() {
  { cat "$FA/lead-$1.made" | grep -v '^made_at='
    oa call notes.list --place "$(rec "$1" place)" '{"kind":null,"tag":null,"about":null,"count":null}' | unwrap | python3 -I -c 'import json, sys; [print(n["note"], n["title"], n.get("version")) for n in json.load(sys.stdin)]'
    oa call talk.read.room --place "$(rec "$1" place)" "{\"room\":\"$(rec "$1" room)\",\"after\":null,\"rows\":null}" | unwrap | python3 -I -c 'import json, sys; [print(t["turn"], t["end"], len(t["messages"])) for t in json.load(sys.stdin)["turns"]]'
  } > "$2" 2> "$2.err"
}

# the vault holds one company with notes and turns
move co1
for i in 1 2; do
  as_lead co1 call notes.create --place "$(rec co1 place)" "$(note_args "co1 note $i" "the scroll inventory of co1, page $i")" > "$T/note$i" 2> "$T/note$i.err" \
    && [ "$(jget "$T/note$i" answer)" = done ] || red "co1's note $i: $(first "$T/note$i.err" "$T/note$i")"
done
turn co1 tsubame
snapshot co1 "$T/co1.before"
[ "$(grep -c . "$T/co1.before")" -ge 7 ] || red "the snapshot of co1 does not hold its record, two notes and its turn: $(first "$T/co1.before" "$T/co1.before.err")"
echo "standing: co1 moved in (place $(rec co1 place | cut -c1-40), room $(rec co1 room | cut -c1-12), lead $(rec co1 person | cut -c1-12)) with two notes and a kept turn"

# second: co2 by the same command
move co2
for f in person place room; do [ "$(rec co2 $f)" != "$(rec co1 $f)" ] || red "co2's $f is co1's"; done
grep -qF -- "$(rec co2 room)" "$T/folder-co2/.oneiron/kit.txt" && ! grep -qF -- "lead-co1" "$T/folder-co2/.oneiron/kit.txt" || red "co2's kit does not name its room, or names co1's key folder"
grep -q 'hook start --query' "$T/move.co2" || red "the command printed no start line for co2: $(first "$T/move.co2")"
echo "second: green (co2: place $(rec co2 place | cut -c1-40), room $(rec co2 room | cut -c1-12), lead $(rec co2 person | cut -c1-12); its kit in its folder; its start line printed)"

# first: co1 unchanged
snapshot co1 "$T/co1.after"
cmp -s "$T/co1.before" "$T/co1.after" || red "co1 does not read the same after co2 moved in: $(diff "$T/co1.before" "$T/co1.after" | head -4 | tr '\n' ' ')"
echo "first: green (co1's record, its two notes and its room's turns read the same)"

# again: nothing added
for c in co1 co2; do cp "$FA/lead-$c.made" "$T/made.$c"; cp "$T/folder-$c/.oneiron/kit.txt" "$T/kit.$c"; done
cp "$FA/places" "$T/places.0"; cp "$FA/rooms" "$T/rooms.0"
move co2; move co1
for c in co1 co2; do cmp -s "$FA/lead-$c.made" "$T/made.$c" && cmp -s "$T/folder-$c/.oneiron/kit.txt" "$T/kit.$c" || red "the command run again changed $c's record or kit"; done
cmp -s "$FA/places" "$T/places.0" && cmp -s "$FA/rooms" "$T/rooms.0" || red "the command run again added a place or a room"
echo "again: green (run again for co2 and co1: the same records, kits, places and rooms)"

# apart: each lead's hook start shows its own room's turn, not the other's
turn co2 kestrel
as_lead co1 hook start --query "the tsubame kestrel ledger" > "$T/start.co1" 2> "$T/start.co1.err" || red "co1's hook start: $(first "$T/start.co1.err")"
as_lead co2 hook start --query "the tsubame kestrel ledger" > "$T/start.co2" 2> "$T/start.co2.err" || red "co2's hook start: $(first "$T/start.co2.err")"
grep -q 'tsubame-done' "$T/start.co1" || red "co1's hook start does not show its own room's turn: $(first "$T/start.co1" "$T/start.co1.err")"
grep -q 'kestrel-done' "$T/start.co2" || red "co2's hook start does not show its own room's turn: $(first "$T/start.co2" "$T/start.co2.err")"
grep -q 'kestrel-done' "$T/start.co1" && red "co1's hook start shows co2's turn"
grep -q 'tsubame-done' "$T/start.co2" && red "co2's hook start shows co1's turn"
echo "apart: green (each lead's hook start shows its own room's turn and not the other's)"

# rows: neither reads the other's notes or room
for pair in "co1 co2" "co2 co1"; do
  set -- $pair
  as_lead "$1" call notes.list --place "$(rec "$2" place)" '{"kind":null,"tag":null,"about":null,"count":null}' > "$T/x.notes.$1" 2>&1
  if [ "$(jget "$T/x.notes.$1" answer)" = done ]; then
    [ "$(unwrap < "$T/x.notes.$1" | python3 -I -c 'import json, sys; print(len(json.load(sys.stdin)))')" = 0 ] || red "$1 reads $2's notes: $(first "$T/x.notes.$1")"
  fi
  as_lead "$1" call talk.read.room --place "$(rec "$2" place)" "{\"room\":\"$(rec "$2" room)\",\"after\":null,\"rows\":null}" > "$T/x.room.$1" 2>&1
  [ "$(jget "$T/x.room.$1" answer)" = done ] && unwrap < "$T/x.room.$1" | grep -q '"turn"' && red "$1 reads $2's room: $(first "$T/x.room.$1")"
done
echo "rows: green (neither lead reads the other's notes or room)"
echo "company moves in: green: co2 moved in by one command (place $(rec co2 place | cut -c1-40), room $(rec co2 room | cut -c1-12), lead $(rec co2 person | cut -c1-12)); the two hook starts apart; co1 unchanged; the second run adding nothing"
