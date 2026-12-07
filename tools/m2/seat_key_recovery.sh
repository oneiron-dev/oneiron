#!/usr/bin/env bash
# seat_key_recovery.sh: A BUILDER'S LOST KEY IS ENDED; A FRESH KEY FOR THE SAME PERSON IS ASKED FOR, AND THE ANSWER THE
# DOOR GIVES IS CLASSIFIED (batch read of the team: a seat's key lost or rotated).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/seat_key_recovery.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on this machine
# (tools/m1/lib.sh), the seats' side of the door open (tools/m2/seat.sh); no trial vault, no model and no B.
# The Owner makes one agent seat (its own place, the role member there, a room, key K1 enrolled). As K1:
#   hook start / hook end           (a turn kept Complete)
#   hook start --query ASK2         (a second turn stands open: the key is "lost" mid-turn)
# The Owner ends K1 (people.remove_key; the guard holds it, the Owner confirms). Then the Owner makes a FRESH key K2
# for the SAME person and asks people.enrol_key to enrol it. The fixture classifies the answer:
#   done       the recovery works: K2 reads the person's kept turn and completes the open turn; K1 is refused.
#   no_voucher BY DESIGN (PE-3: a person who has held a key is given no other by a power holder): green, with the exact
#              word, K1 refused, a harmless Owner read done, and the open turn still Incomplete.
#   held       after the Owner's yes the call still answers held: the fixture counts whether the SAME held ask is still
#              in the Owner's open asks and that a harmless Owner read still succeeds; red with those facts.
# One line: "seat key recovery: green (...)" or "seat key recovery: red (<the first answer not expected>)"; lines
# "passed: ..." come first. --keep leaves the vault's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-seat-key.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"builder-key","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
ASK1="read page 3 of the receipt scan and keep each line with its confidence"
SAID1="page 3 read: 41 lines kept, 3 under 0.6"
ASK2="compare the totals line of page 4 with the sum of its items"
SAID2="the totals of page 4 differ by 120 yen"
K1=""; K2=""; ROOM=""; SP=""; PERSON=""; RECOVERED=""

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

as_key() { local key=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$key" "$@" ); }
refused_word() { grep -hoE '(people|gate|register)\.[a-z_]+' "$1" 2>/dev/null | head -1; }

# answer_ask <file> <held ask id>: the T10 guard reads on, the ask is in the Owner's open asks, and the Owner's
# ConfirmByHand for its effect is taken (done). No key is printed.
answer_ask() {
  local file=$1 id=$2 effect
  ask "setting.read of $M1_GUARD" "$T/guard" oa call setting.read "\"$M1_GUARD\"" || return 1
  [ "$(jget "$T/guard" value)" = '{"Bool": true}' ] \
    || { WHY="the held call was not held by the T10 guard: $M1_GUARD does not read on"; return 1; }
  ask "checkin.open_asks" "$T/asks" oa call checkin.open_asks null || return 1
  effect=$(ask_effect "$T/asks" "$id") || { WHY="checkin.open_asks does not show the ask ${id:0:12} of the held call: $(first "$T/asks")"; return 1; }
  ask "checkin.answer" "$T/confirm" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
  [ "$(jget "$T/confirm" answer)" = done ] || { WHY="checkin.answer did not take the Owner's yes to ${id:0:12}: $(first "$T/confirm")"; return 1; }
}

# confirm_held <call> <file> <verb> [<args...>]: a held call that is expected to land (K1's enrolment, K1's removal):
# the Owner answers its ask and the same call is told again until done; a refusal or a lasting held is an error.
confirm_held() {
  local call=$1 file=$2 verb=$3; shift 3
  local id i
  id=$(held_ask "$file" "$verb") || { WHY="$verb answered held with no receipt of its hold and of the one ask: $(first "$file")"; return 1; }
  answer_ask "$file" "$id" || return 1
  for i in $(seq 1 30); do
    oa call "$verb" --call "$call" "$@" > "$file" 2> "$file.err"
    case "$(jget "$file" answer)" in
      done) return 0 ;;
      refused|failed) WHY="$verb, after the Owner's yes, ended $(refused_word "$file.err" "$file"): $(cat "$file.err" 2>/dev/null | head -c 800)"; return 1 ;;
    esac
    sleep 1
  done
  WHY="$verb is still held 30 s after checkin.answer: $(first "$file.err")"; return 1
}

make_seat() {
  local inv enrol call
  ask "people.invite of the agent" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  inv=$(jget "$T/inv" invitation) || { WHY="people.invite answered no invitation: $(first "$T/inv")"; return 1; }
  PERSON=$(jget "$T/inv" person) || { WHY="people.invite answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "\`id\` for the seat's own place" "$T/place" oa id || return 1
  SP=$(head -1 "$T/place"); [ -n "$SP" ] || { WHY="\`id\` drew no place"; return 1; }
  ask "grant.give_role of member at the seat's place" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$PERSON" PLACE "$SP")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$PERSON" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent did not answer done: $(first "$T/named")"; return 1; }
  K1=$T/seat-k1
  ask "\`key new <folder> --person <seat>\`" "$T/key1" oa key new "$K1" --person "$PERSON" || return 1
  enrol=$(jget "$T/key1" args_raw) || { WHY="\`key new --person\` printed no args_raw (its output is not shown: it holds the key)"; return 1; }
  call="m2-seat-key-enrol-1-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/k1.enrol" 2> "$T/k1.enrol.err"
  case "$(jget "$T/k1.enrol" answer)" in
    done) ;;
    held) confirm_held "$call" "$T/k1.enrol" people.enrol_key --args-raw "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of K1 answered neither done nor held: $(first "$T/k1.enrol.err")"; return 1 ;;
  esac
  ask "scope.make_room" "$T/rm" oa call scope.make_room --place "$SP" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room answered no room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room" "$T/add" oa call scope.add_to_room --place "$SP" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$PERSON")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room did not answer done: $(first "$T/add")"; return 1; }
  passed "the seat ${PERSON:0:12}: its own place, the role member there, a room, and key K1 enrolled"
}

hook_start() { local key=$1 ask=$2 out=$3; as_key "$key" hook start --query "$ask" --place "$SP" --room "$ROOM" > "$out" 2> "$out.err"; [ ! -s "$out.err" ] || { WHY="hook start said: $(first "$out.err")"; return 1; }; }
hook_end() { local key=$1 ask=$2 said=$3 out=$4; printf 'asked: %s\ndone and said: %s\n' "$ask" "$said" | as_key "$key" hook end --place "$SP" --room "$ROOM" > "$out" 2> "$out.err"; [ ! -s "$out.err" ] || { WHY="hook end said: $(first "$out.err")"; return 1; }; }
owner_room() { oa call talk.read.room --place "$SP" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" > "$1" 2> "$1.err" || { WHY="the Owner's talk.read.room was refused: $(first "$1.err" "$1")"; return 1; }; }
key_room() { as_key "$1" call talk.read.room --place "$SP" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" > "$2" 2> "$2.err" || { WHY="talk.read.room as $3 was refused: $(first "$2.err" "$2")"; return 1; }; }

remove_key() {  # remove_key <file> <json args>: the Owner ends K1; the guard holds it, the Owner confirms
  local file=$1 args=$2 call; call="m2-seat-key-remove-$(basename "$T")"
  oa call people.remove_key --call "$call" "$args" > "$file" 2> "$file.err"
  case "$(jget "$file" answer)" in
    done) return 0 ;;
    held) confirm_held "$call" "$file" people.remove_key "$args" || return 1 ;;
    *) WHY="people.remove_key of K1 answered neither done nor held: $(first "$file.err")"; return 1 ;;
  esac
}

# enrol_k2: the fresh key for the SAME person, after K1 is ended. RECOVERED is done or no_voucher; held is the red.
enrol_k2() {
  local enrol call id i word
  K2=$T/seat-k2
  ask "\`key new <folder> --person <seat>\` (K2)" "$T/key2" oa key new "$K2" --person "$PERSON" || return 1
  enrol=$(jget "$T/key2" args_raw) || { WHY="the fresh key printed no args_raw (its output is not shown: it holds the key)"; return 1; }
  call="m2-seat-key-enrol-2-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/k2.enrol" 2> "$T/k2.enrol.err"
  case "$(jget "$T/k2.enrol" answer)" in
    done) RECOVERED=done; return 0 ;;
    refused)
      word=$(refused_word "$T/k2.enrol.err" "$T/k2.enrol")
      [ "$word" = people.no_voucher ] || { WHY="people.enrol_key of K2 ended refused $word, not people.no_voucher: $(cat "$T/k2.enrol.err" 2>/dev/null | head -c 800)"; return 1; }
      RECOVERED=no_voucher; return 0 ;;
    held) ;;
    *)
      word=$(refused_word "$T/k2.enrol.err" "$T/k2.enrol")
      [ "$word" = people.no_voucher ] && { RECOVERED=no_voucher; return 0; }
      WHY="people.enrol_key of K2 answered neither done, refused, held nor people.no_voucher: $(first "$T/k2.enrol.err")"; return 1 ;;
  esac
  id=$(held_ask "$T/k2.enrol" people.enrol_key) || { WHY="people.enrol_key of K2 answered held with no clean hold receipt (the output is not shown)"; return 1; }
  answer_ask "$T/k2.enrol" "$id" || return 1
  for i in $(seq 1 30); do
    oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/k2.enrol" 2> "$T/k2.enrol.err"
    case "$(jget "$T/k2.enrol" answer)" in
      done) RECOVERED=done; return 0 ;;
      refused)
        word=$(refused_word "$T/k2.enrol.err" "$T/k2.enrol")
        [ "$word" = people.no_voucher ] || { WHY="people.enrol_key of K2 ended refused $word, not people.no_voucher: $(cat "$T/k2.enrol.err" 2>/dev/null | head -c 800)"; return 1; }
        RECOVERED=no_voucher; return 0 ;;
      *)
        word=$(refused_word "$T/k2.enrol.err" "$T/k2.enrol")
        [ "$word" = people.no_voucher ] && { RECOVERED=no_voucher; return 0; }
        ;;
    esac
    sleep 1
  done
  # still held: the actionable facts. Is the SAME held ask still in the original operator's open asks? Does a harmless
  # Owner read still succeed? (No key is printed.)
  oa call checkin.open_asks null > "$T/asks.after" 2> "$T/asks.after.err"
  local still; still=$(python3 -I - "$T/asks.after" "$id" <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except Exception:
    print("unreadable")
    raise SystemExit
print(sum(1 for a in d.get("output") or [] if a.get("ask") == sys.argv[2]))
PY
)
  oa call people.read null > "$T/harmless" 2> "$T/harmless.err"; local rc=$?
  local readword; readword=$(jget "$T/harmless" answer)
  WHY="people.enrol_key of K2 is still held after the Owner's yes: held=$(jget "$T/k2.enrol" held); the SAME ask in the Owner's open asks=$still; a harmless people.read exit=$rc answer=${readword:-none}: $(cat "$T/k2.enrol.err" 2>/dev/null | head -c 600)"
  return 1
}

seat_key_recovery() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_seat || return 1
  oa status > "$T/status.before" 2> "$T/status.before.err"
  oa call people.read null > "$T/people.before" 2> "$T/people.before.err"
  # K1: one turn kept Complete, then a second turn left open
  hook_start "$K1" "$ASK1" "$T/s1" || return 1
  hook_end "$K1" "$ASK1" "$SAID1" "$T/e1" || return 1
  grep -q '^kept turn ' "$T/e1" || { WHY="K1's first hook end kept no turn: $(first "$T/e1")"; return 1; }
  hook_start "$K1" "$ASK2" "$T/s2" || return 1
  owner_room "$T/r1" || return 1
  local open; open=$(python3 -I - "$T/r1" "$ASK2" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
ask = " ".join(sys.argv[2].split())
turns = [t for t in d["output"]["turns"] if t["end"] == "Incomplete" and " ".join(" ".join(m.get("text") or "" for m in t["messages"]).split()).count(ask) == 1]
print(turns[-1]["turn"] if turns else "")
PY
)
  [ -n "$open" ] || { WHY="K1's second start did not leave the turn open: $(first "$T/r1")"; return 1; }
  passed "as K1: one turn Complete and one turn stands open ($(echo "$open" | cut -c1-12)); K1 is now the lost key"
  # the Owner ends the lost key
  local pub remove; pub=$(python3 -I -c 'import json,sys; print(json.dumps(json.load(open(sys.argv[1]))["key"]))' "$T/key1") || { WHY="K1's public key is not in the key new output"; return 1; }
  remove=$(python3 -I -c 'import json,sys; print(json.dumps({"person": sys.argv[1], "key": json.loads(sys.argv[2])}))' "$PERSON" "$pub") || { WHY="the remove_key args do not read"; return 1; }
  remove_key "$T/k1.remove" "$remove" || return 1
  passed "the Owner ended K1 (the guard held it and took the Owner's yes)"
  # the fresh key for the same person
  enrol_k2 || return 1
  # K1 is refused either way; a harmless Owner read works either way
  as_key "$K1" call people.read null > "$T/k1.after" 2> "$T/k1.after.err"; local rc=$?
  [ "$rc" != 0 ] || { WHY="K1's call after its removal was answered: $(first "$T/k1.after")"; return 1; }
  local word; word=$(refused_word "$T/k1.after.err" "$T/k1.after")
  [ -n "$word" ] || { WHY="K1's call after its removal was refused with no word: $(first "$T/k1.after.err" "$T/k1.after")"; return 1; }
  oa call people.read null > "$T/harmless1" 2> "$T/harmless1.err" || { WHY="a harmless Owner read after K1's removal was refused: $(first "$T/harmless1.err")"; return 1; }
  [ "$(jget "$T/harmless1" answer)" = done ] || { WHY="a harmless Owner read after K1's removal did not answer done"; return 1; }
  passed "K1 is refused after its removal ($word) and a harmless Owner read answers done"
  if [ "$RECOVERED" = no_voucher ]; then
    # the policy refusal is the correct result; what remains is the operator/team consequence
    owner_room "$T/r.after" || return 1
    python3 -I - "$T/r.after" "$open" <<'PY' || { WHY="the open turn does not read as the lost K1 left it: $(first "$T/r.after")"; return 1; }
import json, sys
d = json.load(open(sys.argv[1]))
t = [t for t in d["output"]["turns"] if t["turn"] == sys.argv[2]]
assert t and t[0]["end"] == "Incomplete", json.dumps(d)[:400]
PY
    WHY="K1 ended with the Owner's yes and refused ($word); a fresh key for the same person is refused people.no_voucher BY DESIGN (PE-3; the Owner's power vouches only a person who has held no key) with the exact word; a harmless Owner read answers done; K1's open turn stays Incomplete and no key can close it. The loss path is a live second key or a kit set before the loss, or re-inviting the person."
    return 0
  fi
  # RECOVERED=done: the fresh key is the same person
  ask "people.read as K2" "$T/k2.read" as_key "$K2" call people.read null || return 1
  key_room "$K2" "$T/r2" K2 || return 1
  python3 -I - "$T/r2" "$PERSON" <<'PY' || { WHY="K2 does not read the person's kept turn: $(first "$T/r2")"; return 1; }
import json, sys
d = json.load(open(sys.argv[1]))
turns = [t for t in d["output"]["turns"] if t["row"]["author"] == sys.argv[2]]
assert any(t["end"] == "Complete" for t in turns), json.dumps(d)[:400]
PY
  passed "as K2: people.read answers the same person and the room's kept Complete turn reads"
  hook_end "$K2" "$ASK2" "$SAID2" "$T/e2" || return 1
  local kept; kept=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/e2" | head -1)
  [ "$kept" = "$open" ] || { WHY="K2's end kept the turn ${kept:0:12}, not the open turn ${open:0:12} K1's start opened: $(first "$T/e2" "$T/e2.err")"; return 1; }
  passed "as K2: hook end went on with the open turn $(echo "$open" | cut -c1-12) K1's start opened and completed it"
  WHY="K1 lost, ended with the Owner's yes; K2 enrolled for the same person and its kept turn read; K2 completed the open turn; K1 refused ($word) and K2 still reads. people.read names the person but no key; status names no seat, key, open turn or session: the door shows the operator no key list"
}

WHY=""
if seat_key_recovery; then echo "seat key recovery: green ($WHY)"; exit 0; else echo "seat key recovery: red (${WHY:-no answer})"; exit 1; fi
