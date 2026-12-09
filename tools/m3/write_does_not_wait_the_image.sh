#!/usr/bin/env bash
# write_does_not_wait_the_image.sh: A WRITE DOES NOT WAIT BEHIND THE STORE'S IMAGE WRITE (row m3-write-does-not-wait-the-image;
# the owner's line 1: a platform that lives for years, the lane's vault and ten companies write all day into one store;
# q178: the store's image was written on the loop's thread inside the tick, so a write that came in meanwhile waited it out,
# 8.13 s at about 12000 acts, and the wait grew with the store).
# Its OWN throwaway vault on A (this machine) and B (a second host on this machine; no ssh), made and removed: no unit, no
# lane or trial folder, no lead started, no model, no key printed. A runs with ONEIRON_TURN_TRACE (its turns, its lines,
# and the store's image writes, `store.image:`); the store's folder is watched besides (an image's temporary file to its
# name), so the windows of the image writes are known on a program that does not trace them.
#   fill    one fixture company (w1) moved in by the one command (tools/m3/move_company_in.sh); its vault filled to M3_ACTS
#           acts (default 20000) in the mix and the batches of tools/m3/write_flat_in_old_vault.sh (its own functions);
#   probe   beside the fill, ONE note of one size written again and again by the Owner at A's door (one `calls` of one
#           notes.create, every 0.15 s): THE WINDOW is the fill; at least 3 image writes ended inside it (the trace);
#   (1)     beside each image write, the loop's own part of every turn (its tick, with the store's step; the image is not
#           in it) under 0.25 s, and the journal's cut (`store.image: cut`) holds the journal under 0.25 s; PRINTED, not
#           bounded: the note's longest wait behind the loop's turn (host.line beside host.turn, the carry-out included)
#           and its longest answer (the check's clock), also for the image right after the restart; the carry-out's
#           longest in a turn; the time the loop took to take the moment (`store.image: began`);
#   (2)     A killed with -9 in the middle of the second image write (its temporary file on the disk, its name not yet) and
#           started again as it ran; the fill and the probe go on; at the end every probe note that was answered is read
#           back (memory.read_row of its entity, batches of 50);
#   (3)     bash tools/m3/write_flat_in_old_vault.sh, once, after this vault stopped: it still exits 0.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_ACTS=20000] bash tools/m3/write_does_not_wait_the_image.sh [--keep]
# One line a 2000 acts of the fill, one an image write, then the last line: "write does not wait the image: green: ..." or
# "write does not wait the image: red, <why>"; exit 0, 1, 2 (usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) KEEP=--keep; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
set -- $KEEP
export ONEIRON_TURN_TRACE=1
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "write does not wait the image: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_pack tasks && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
c=w1; w=alder; F=$T/folder-$c; S=$T/side
mkdir -p "$F" "$S" || red "no folder for $c"
printf '# Handover of %s\nNEXT: fold the %s ledger and measure the margin notes.\n' "$c" "$w" > "$F/HANDOVER.md"
move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder", "owner"], sys.argv[1:]))))' \
  "$c" "$w" "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" "$OWNER" > "$S/company.json"
echo "$DOOR_A" > "$S/door" && echo "$T/a.data" > "$S/data" && echo "$A_PID" > "$S/pid" || red "the side's folder was not written"
echo "move $c: green (room ${ROOM:0:12}, lead ${LEAD:0:12})"
M3_SIDE=$S M3_LOG=$T/a.run.log M3_M2=$m2 M3_HERE=$here M3_ACTS=${M3_ACTS:-20000} \
  python3 -I "$here/write_does_not_wait_the_image.py" 2> "$T/probe.err"; rc=$?
[ "$rc" != 0 ] && [ -s "$T/probe.err" ] && echo "(its standard error: $(tail -n 3 "$T/probe.err" | tr '\n' ' ' | cut -c1-400))" >&2
# A started again by the probe is the one to stop.
[ -s "$S/pid.new" ] && A_PID=$(cat "$S/pid.new")
stop_a; stop_b
[ "$rc" = 0 ] || exit "$rc"
# (3) the old check, once, unchanged, with this program
env -u ONEIRON_TURN_TRACE M1_PROGRAM=$M1_PROGRAM bash "$here/write_flat_in_old_vault.sh" > "$T/flat.log" 2>&1; frc=$?
echo "write_flat_in_old_vault.sh: exit $frc: $(tail -n 1 "$T/flat.log" | cut -c1-600)"
[ "$frc" = 0 ] || red "tools/m3/write_flat_in_old_vault.sh exits $frc: $(tail -n 1 "$T/flat.log" | cut -c1-300)"
echo "write does not wait the image: green: $(cat "$S/green")"
exit 0
