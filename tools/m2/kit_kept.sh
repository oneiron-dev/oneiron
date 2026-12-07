#!/usr/bin/env bash
# kit_kept.sh: THE STARTER OF A STANDING VAULT HANDS ITS ONE-TIME RECOVERY KIT TO ITS OPERATOR (row kit-kept; M2-01 of the
# batch read of M2). Its OWN standing vault, made by the starter as the trial vault and the lane's vault are made
# (tools/m2/trial.sh start with M2_VAULT=kit-kept-check: units oneiron-kit-kept-check on A and on B, its -path unit on A, the
# folders ~/.local/share/oneiron/kit-kept-check); it touches neither the lane's vault nor ja-ocr's trial vault.
#   [M1_HOST_B=<ssh name>] bash tools/m2/kit_kept.sh [--keep]
# It checks, in order: the starter makes the vault; the kit stands at kit/recovery-kit in the vault's folder on A, a file of
# mode 0600 in a folder of mode 0700, and the starter printed exactly one line about it, naming that file; no byte of the
# kit's seed (whole, or its first 16 hex characters) is in the starter's output or in the journal of the vault's unit on A
# and on B; then the way back in: the Owner writes a note, a FRESH key folder is made (`key new <folder> --person <owner>`),
# the kit alone enrols it (`oneiron --kit <kit> call people.enrol_key` at the seats' side of A's door, where a call is
# carried only with the caller's own proof; the kit's two keys are both made from its seed, so no other factor is asked;
# when the T10 guard holds the enrolment, its second step, the Owner's one confirm, is given by the kit too:
# checkin.open_asks, checkin.answer and the same call told again, each proved by the kit), and that fresh key reads the note written before (`--as <folder> call notes.find` there). Then its vault is taken down on
# both machines (units stopped, disabled and their files removed; its folders removed): it held this check's note alone.
# --keep leaves it standing. One line: "kit_kept: green (...)" or "kit_kept: red (<the first answer not expected>)".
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
export M2_VAULT=kit-kept-check M2_VAULT_SAYS="The vault of the check kit_kept"
# the commit the starter records beside the program (a tree copied without its history names none of its own)
export M1_COMMIT=${M1_COMMIT:-$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null || echo kit-kept-check)}
UNIT=oneiron-$M2_VAULT
REL=.local/share/oneiron/$M2_VAULT
DA=$HOME/$REL
P=$DA/bin/oneiron
T=$(mktemp -d /tmp/kit-kept.XXXXXX)
WHY=""
on_side() { if [ "$1" = a ]; then bash -c "$2"; else "${M1_SSH[@]}" "$M1_HOST_B" "$2"; fi; }
# down: this check's vault taken down on A and on B (its units and its folders; nothing else)
down() {
  local side
  for side in a b; do
    [ "$side" = a ] || [ -n "$M1_HOST_B" ] || continue
    on_side "$side" "for u in $UNIT-path $UNIT; do systemctl --user disable --now \$u; systemctl --user stop \$u; done >/dev/null 2>&1; rm -f \$HOME/.config/systemd/user/$UNIT.service \$HOME/.config/systemd/user/$UNIT-path.service; systemctl --user daemon-reload; rm -rf \$HOME/$REL \$HOME/$REL.seats \$HOME/$REL.lock" > /dev/null 2>&1
  done
}
cleanup() { [ "$KEEP" = yes ] || down; rm -rf "$T"; }
trap cleanup EXIT
SINCE=$(date '+%F %T')

check() {
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE); the starter needs it"; return 1; }
  # a vault left by an earlier run of this check goes first: the starter makes a new one
  down
  # 1. the starter makes the vault
  bash "$HERE/trial.sh" start > "$T/start.out" 2>&1
  grep -q '^trial vault green: made now' "$T/start.out" || { WHY="the starter did not make the vault: $(grep -m1 '^trial vault' "$T/start.out" | cut -c1-300)"; return 1; }
  # 2. the kit stands, 0600 in a folder of 0700, and one line of the starter names it
  local kit=$DA/kit/recovery-kit
  [ -f "$kit" ] || { WHY="no recovery kit stands at $kit after the starter made the vault"; return 1; }
  [ "$(stat -c %a "$kit")" = 600 ] && [ "$(stat -c %a "$DA/kit")" = 700 ] || { WHY="the kit is at mode $(stat -c %a "$kit") in a folder of mode $(stat -c %a "$DA/kit"), not 0600 in 0700"; return 1; }
  local said; said=$(grep -ci 'recovery kit' "$T/start.out")
  [ "$said" = 1 ] && grep -qF "$kit" "$T/start.out" && grep -qi 'off this host' "$T/start.out" \
    || { WHY="the starter printed $said lines about the recovery kit, not one that names $kit and says to move it off the host"; return 1; }
  # 3. no byte of the kit's seed in the starter's output or the unit's journal (on A and on B)
  local seed; seed=$(sed -n 2p "$kit")
  [ "${#seed}" = 64 ] || { WHY="the kit's second line is no seed of 64 hex characters (it has ${#seed})"; return 1; }
  on_side a "journalctl --user -u $UNIT -u $UNIT-path --since '$SINCE' --no-pager -o cat" > "$T/journal.a" 2> "$T/journal.a.err" \
    || { WHY="the journal of $UNIT on A does not read: $(first "$T/journal.a.err")"; return 1; }
  on_side b "journalctl --user -u $UNIT --since '$SINCE' --no-pager -o cat" > "$T/journal.b" 2> "$T/journal.b.err" \
    || { WHY="the journal of $UNIT on B does not read: $(first "$T/journal.b.err")"; return 1; }
  local f
  for f in start.out journal.a journal.b; do
    if grep -qiF -e "$seed" -e "${seed:0:16}" "$T/$f"; then WHY="the kit's seed is in $f (not printed here)"; return 1; fi
  done
  # 4. the way back in: a note before; a fresh key enrolled by the kit alone reads it
  local owner place word note enrol
  ONEIRON_DOOR=$DA/keys/door "$P" status > "$T/status" 2> "$T/status.err" && owner=$(jget "$T/status" first_person owner person) \
    || { WHY="status at A's door names no Owner: $(first "$T/status.err" "$T/status")"; return 1; }
  place=$("$P" id) && [ -n "$place" ] || { WHY="\`id\` drew no place"; return 1; }
  word=kitkept$RANDOM$RANDOM
  ask "\`install notes\` at A's door" "$T/install" env ONEIRON_DOOR="$DA/keys/door" "$P" install notes || return 1
  sleep "${M1_TURN_SECS:-2}"   # the install comes into force at the host's next turn
  ask "notes.create at A's door, the Owner" "$T/note" env ONEIRON_DOOR="$DA/keys/door" "$P" call notes.create --place "$place" "$(fill "$M1_NOTE" TITLE "written before the way back in" TEXT "the word $word")" || return 1
  note=$(unwrap < "$T/note" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["note"]))' 2>/dev/null) || { WHY="notes.create answered no note: $(first "$T/note")"; return 1; }
  ask "\`key new <fresh folder> --person <owner>\`" "$T/key" env ONEIRON_DOOR="$DA/keys/door" "$P" key new "$T/fresh" --person "$owner" || return 1
  enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  KIT=$kit
  local call how; call="kit-kept-enrol-$(basename "$T")"
  ask "people.enrol_key proved by the kit at the seats' side of A's door" "$T/enrol" kc people.enrol_key --call "$call" --args-raw "$enrol" || return 1
  # a change of keys is guarded (card T10): a held enrolment takes the Owner's one confirm, and the kit gives it
  case "$(jget "$T/enrol" answer)" in
    done) how="answered done at once" ;;
    held) kit_confirm "$call" "$enrol" || return 1; how="was held by the T10 guard and the kit itself gave the Owner's one confirm (checkin.answer, ApproveOnce, ConfirmByHand), the second step" ;;
    *) WHY="people.enrol_key proved by the kit answered neither done nor held: $(first "$T/enrol")"; return 1 ;;
  esac
  local i
  for i in $(seq 1 20); do
    ONEIRON_DOOR=$DA.seats "$P" --as "$T/fresh" call notes.find --place "$place" "$(fill "$M1_FIND" WORDS "$word")" > "$T/find" 2> "$T/find.err" \
      && jhas "$T/find" "$note" && break
    [ "$i" -lt 20 ] || { WHY="the fresh key the kit enrolled does not find the note written before: $(first "$T/find.err" "$T/find")"; return 1; }
    sleep 1
  done
  for f in enrol enrol.err asks asks.err confirm confirm.err find find.err key note; do
    [ -e "$T/$f" ] || continue
    if grep -qiF -e "$seed" -e "${seed:0:16}" "$T/$f"; then WHY="the kit's seed is in the answer $f (not printed here)"; return 1; fi
  done
  WHY="the starter made vault $(sed -n 's/^vault=//p' "$DA/made" | cut -c1-12) on A and B ($M1_HOST_B); the kit stands at A:~/$REL/kit/recovery-kit, 0600 in 0700, named by one line of the starter; its seed is in neither the starter's output nor the journals of $UNIT on A and B; the kit alone enrolled a fresh key at the seats' side of A's door (the enrolment $how; no other factor: both the kit's keys come from its seed) and that key read the note written before"
}
# kc <verb> ...: a call at the seats' side of A's door, proved by the recovery kit KIT alone
kc() { ONEIRON_DOOR=$DA.seats "$P" --kit "$KIT" call "$@"; }
# kit_confirm <call name> <args_raw>: people.enrol_key proved by the kit answered held, in $T/enrol; the kit answers the one
# ask of that hold (as the Owner answers it at his door: tools/m1/lib.sh owners_confirm) and the same call, told again, is done
kit_confirm() {
  local call=$1 enrol=$2 id effect i
  id=$(held_ask "$T/enrol" people.enrol_key) \
    || { WHY="people.enrol_key proved by the kit answered held with no receipt of its hold and of the one ask it opened: $(first "$T/enrol")"; return 1; }
  ask "checkin.open_asks proved by the kit" "$T/asks" kc checkin.open_asks null || return 1
  effect=$(ask_effect "$T/asks" "$id") \
    || { WHY="checkin.open_asks proved by the kit does not show the one ask ${id:0:12} of the held enrolment: $(unwrap < "$T/asks" | head -c 300)"; return 1; }
  ask "checkin.answer proved by the kit" "$T/confirm" kc checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
  [ "$(jget "$T/confirm" answer)" = done ] || { WHY="checkin.answer proved by the kit did not take the yes to the ask ${id:0:12}: $(first "$T/confirm")"; return 1; }
  for i in $(seq 1 30); do
    ask "people.enrol_key proved by the kit, the same call told again" "$T/enrol" kc people.enrol_key --call "$call" --args-raw "$enrol" || return 1
    [ "$(jget "$T/enrol" answer)" = done ] && return 0
    sleep 1
  done
  WHY="people.enrol_key proved by the kit is still held 30 s after checkin.answer took the kit's yes: $(first "$T/enrol")"; return 1
}

if check; then echo "kit_kept: green ($WHY)"; exit 0; else echo "kit_kept: red ($WHY)"; exit 1; fi
