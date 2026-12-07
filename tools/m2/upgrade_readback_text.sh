#!/usr/bin/env bash
# upgrade_readback_text.sh: AN UPGRADE'S READBACK COMPARES WHAT THE VAULT SAYS, NOT ONLY ITS IDS (row upgrade-readback-text;
# M2-33 of the batch read of M2). `trial.sh upgrade` reads, before and after, every note of the places and every turn of
# the rooms beside the vault, on A and on B: with this row each note comes with its title and its text as its version and
# pin (the plan as a document with pins), and each turn with the text of each of its messages, so different text under the
# same id is a loss. Host A is the machine it runs on, B is M1_HOST_B (the environment, else m1.env).
#   [M1_HOST_B=<ssh name>] [M1_COMMIT=<commit>] bash tools/m2/upgrade_readback_text.sh [--keep]
# It checks, in order:
#   1. the booked check of M2-33 (copied unchanged): python3 -IB tools/review/test_m2_kit_evidence.py
#      Kit.test_upgrade_compares_saved_text_not_just_row_ids;
#   2. trial.sh's comparison over two readbacks: a title or a message's text changed under the same id is named lost; a
#      note whose text was edited since (its `edited` moment later) holds its new version and is not;
#   3. its OWN standing vault, made by the starter as the trial vault is (tools/m2/trial.sh with
#      M2_VAULT=upgrade-readback-text: units oneiron-upgrade-readback-text on A and B and its -path unit on A, folders
#      ~/.local/share/oneiron/upgrade-readback-text; never ja-ocr's trial vault or the lane's), with notes and talk
#      installed, a plan note (its text a document with a pin) and a room with a turn at a place listed beside it, both
#      read on B; then `trial.sh upgrade` ends green, and its line says that it read on each machine the title and the
#      version of each note and the text of each message it compared.
# Then its vault is taken down on both machines (units stopped, disabled, their files and its folders removed); --keep
# leaves it standing.
# One line: "upgrade_readback_text: green (...)" or "upgrade_readback_text: red (<the first answer not expected>)".
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
KEEP=no
case "$#:${1:-}" in 0:) ;; 1:--keep) KEEP=yes ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
exec < /dev/null
m1_config
export M2_VAULT=upgrade-readback-text M2_VAULT_SAYS="The vault of the check upgrade_readback_text"
export M1_COMMIT=${M1_COMMIT:-$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null || echo upgrade-readback-text)}
UNIT=oneiron-$M2_VAULT
REL=.local/share/oneiron/$M2_VAULT
DA=$HOME/$REL
DB=""
T=$(mktemp -d /tmp/upgrade-readback-text.XXXXXX)
WHY=""
oa() { ( cd "$T" && ONEIRON_DOOR=$DA/keys/door timeout "${M1_CALL_SECS:-60}" "$DA/bin/oneiron" "$@" ); }
ob() { local q; q=$(printf '%q ' "$@"); on_b "cd $DB && ONEIRON_DOOR=$DB/keys/door timeout ${M1_CALL_SECS:-60} $DB/bin/oneiron $q"; }
on_side() { if [ "$1" = a ]; then bash -c "$2"; else "${M1_SSH[@]}" "$M1_HOST_B" "$2"; fi; }
# down: this check's vault taken down on A and on B (its units and its folders; nothing else)
down() {
  local side
  for side in a b; do
    [ "$side" = a ] || [ -n "$M1_HOST_B" ] || continue
    on_side "$side" "for u in $UNIT-path $UNIT; do systemctl --user disable --now \$u; systemctl --user stop \$u; systemctl --user reset-failed \$u; done >/dev/null 2>&1; rm -f \$HOME/.config/systemd/user/$UNIT.service \$HOME/.config/systemd/user/$UNIT-path.service; systemctl --user daemon-reload; rm -rf \$HOME/$REL \$HOME/$REL.seats \$HOME/$REL.lock" > /dev/null 2>&1
  done
}
cleanup() { [ "$KEEP" = yes ] || down; rm -rf "$T"; }
trap cleanup EXIT

# compare <before lines> <after lines>: trial.sh's own lost_in over two readbacks written here
compare() {
  printf '%s\n' "$1" | sort -u > "$T/c.before"; printf '%s\n' "$2" | sort -u > "$T/c.after"
  bash -c "$(sed -n '/^lost_in() {$/,/^}$/p' "$HERE/trial.sh")"$'\nlost_in "$1" "$2"' lost_in "$T/c.before" "$T/c.after"
}

check() {
  # 1. the booked check of M2-33
  python3 -IB "$ROOT/tools/review/test_m2_kit_evidence.py" Kit.test_upgrade_compares_saved_text_not_just_row_ids > "$T/booked" 2>&1 \
    || { WHY="the booked check of M2-33 fails: $(grep -m1 -E 'Error|FAIL' "$T/booked" | cut -c1-300)"; return 1; }
  # 2. the comparison: a changed title or message text is lost; a note edited since is not
  local was now lost
  was=$'note n1\nnote n1 title 1111\nnote n1 version aaaa\nnote n1 edited 5\nturn t1\nturn t1 message m1 cccc'
  now=$'note n1\nnote n1 title 2222\nnote n1 version aaaa\nnote n1 edited 5\nturn t1\nturn t1 message m1 dddd'
  lost=$(compare "$was" "$now") || { WHY="trial.sh's lost_in did not run: $lost"; return 1; }
  [ "$lost" = $'note n1 title 1111\nturn t1 message m1 cccc' ] || { WHY="a title and a message's text changed under the same ids, and trial.sh's comparison names as lost: '${lost//$'\n'/; }'"; return 1; }
  now=$'note n1\nnote n1 title 1111\nnote n1 version bbbb\nnote n1 edited 9\nturn t1\nturn t1 message m1 cccc\nturn t2'
  lost=$(compare "$was" "$now") || { WHY="trial.sh's lost_in did not run: $lost"; return 1; }
  [ -z "$lost" ] || { WHY="a note edited since the first readback (its edited moment later) is named lost: '${lost//$'\n'/; }'"; return 1; }
  now=$'note n1\nnote n1 title 1111\nnote n1 version bbbb\nnote n1 edited 5\nturn t1\nturn t1 message m1 cccc'
  lost=$(compare "$was" "$now") || { WHY="trial.sh's lost_in did not run: $lost"; return 1; }
  [ "$lost" = 'note n1 version aaaa' ] || { WHY="a version changed under the same id with no later edit is not named lost: '${lost//$'\n'/; }'"; return 1; }
  # 3. its own vault: made, written, read on B, upgraded
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE); the starter needs it"; return 1; }
  local home; home=$("${M1_SSH[@]}" "$M1_HOST_B" 'echo $HOME' 2> "$T/ssh.err") && [ -n "$home" ] || { WHY="ssh to $M1_HOST_B failed: $(first "$T/ssh.err")"; return 1; }
  DB=$home/$REL; TB=$DB
  down
  bash "$HERE/trial.sh" start > "$T/start.out" 2>&1
  grep -q '^trial vault green: made now' "$T/start.out" || { WHY="the starter did not make the vault: $(grep -m1 '^trial vault' "$T/start.out" | cut -c1-300)"; return 1; }
  local p
  for p in notes talk; do
    ask "\`install $p\` at A's door" "$T/install.$p" oa install "$p" || return 1
    sleep "${M1_TURN_SECS:-2}"
  done
  PLACE=$(oa id 2> "$T/id.err" | head -1); [ -n "$PLACE" ] || { WHY="\`id\` on A drew no place: $(first "$T/id.err")"; return 1; }
  local word="medlar$RANDOM$$" said="the room's turn says pomelo$RANDOM$$" room note
  ask "notes.create of the plan on A" "$T/nc" oa call notes.create --place "$PLACE" "$(fill "$M1_NOTE" TITLE "Upgrade readback plan" TEXT "the plan: read back $word after the upgrade")" || return 1
  note=$(unwrap < "$T/nc" | python3 -I -c 'import json, sys; d = json.load(sys.stdin); assert d.get("pin"); print(json.dumps(d["note"]))' 2>/dev/null) \
    || { WHY="notes.create of the plan on A answered no note with a pin: $(first "$T/nc")"; return 1; }
  ask "scope.make_room at the place on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  room=$(room_made "$T/rm") || { WHY="scope.make_room at the place did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "talk.turn.post in the room on A" "$T/tp" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$room" THREAD null HEAD null TEXT "$said")" || return 1
  [ "$(jget "$T/tp" answer)" = done ] || { WHY="talk.turn.post in the room on A did not answer done: $(first "$T/tp")"; return 1; }
  printf '%s\n' "$PLACE" > "$DA/places"; printf '%s %s\n' "$room" "$PLACE" > "$DA/rooms"
  printf '%s\n%s\n%s\n%s\n' "$PLACE" "$note" "$word" "$(date +%s)" > "$DA/marker"
  found_on b "$word" "$note" 90 || return 1
  local i args; args="{\"room\":\"$room\",\"after\":null,\"rows\":null}"
  for i in $(seq 1 90); do
    ob --as "$DB/ann" call talk.read.room --place "$PLACE" "$args" > "$T/b.room" 2> "$T/b.room.err" && grep -q -F -- "$said" "$T/b.room" && break
    [ "$i" -lt 90 ] || { WHY="the turn posted on A is not read in the room on B in 90 s: $(first "$T/b.room.err" "$T/b.room")"; return 1; }
    sleep 1
  done
  sleep 1
  bash "$HERE/trial.sh" upgrade > "$T/up.out" 2>&1
  grep -q '^trial vault green' "$T/up.out" || { WHY="the upgrade of its own vault did not go green: $(grep -m1 '^trial vault red' "$T/up.out" | cut -c1-400)"; return 1; }
  local line; line=$(grep -m1 '^trial vault green' "$T/up.out")
  python3 -I -c '
import re, sys
line = sys.argv[1]
for side in ("A", "B"):
    m = re.search(side + r" (\d+) notes and (\d+) turns, their texts read: (\d+) titles and versions, (\d+) messages", line)
    if not m: sys.exit(side + " names no texts read")
    notes, turns, texts, messages = map(int, m.groups())
    if notes < 1 or turns < 1 or texts < 2 * notes or messages < turns: sys.exit(side + ": %d notes, %d turns, %d titles and versions, %d messages" % (notes, turns, texts, messages))' "$line" 2> "$T/counts" \
    || { WHY="the upgrade's line does not say it read the texts of what it compared: $(first "$T/counts") [$(cut -c1-300 <<< "$line")]"; return 1; }
  WHY="the booked check of M2-33 passes; a title or a message's text changed under the same id is named lost, a note edited since is not; its own vault on A and B ($M1_HOST_B), with a plan note (its text pinned) and a room's turn read on both, upgraded green comparing what each says: $(sed -n 's/.*hold what they held before, \(A .* now)\); the Owner.*/\1/p' <<< "$line" | cut -c1-400)"
}

if check; then echo "upgrade_readback_text: green ($WHY)"; exit 0; else echo "upgrade_readback_text: red (${WHY:-no answer})"; exit 1; fi
