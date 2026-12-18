#!/usr/bin/env bash
# carrier.sh: A COMPANY OR RESIDENT CARRIER HAS A SEAT OF ITS OWN THAT READS WHAT IS DUE AND TAKES A WAKE, AND NOTHING ELSE (row
# m3-carrier-seat-reads-what-is-due; q79 (2)): the loop outside the vault reads the company's wake and pause with a key of its
# own, not with the Owner's, so it holds no held row and reaches no other company.
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] bash tools/m3/carrier.sh make|remove <company-or-resident>
# The vault is the standing vault of tools/m3/move_company_in.sh (M2_VAULT; ja-ocr-trial when unset), and the company is
# one that moved in there. A resident moved by tools/m3/move_resident_in.sh uses the same commands:
# give its resident name for <company> throughout (same lead-<name>.made, its place and room).
# With the Owner's key at A's door:
#   make     the carrier: a person of the kind agent named carrier-<company>; ONE Grant with no role that reaches the
#            company's place alone, with the powers of the carrier's three verbs that the read-outs of
#            tools/m3/company_wake.sh read|take and tools/m3/company_asks.sh read call (talk.wake.read, talk.wake.take,
#            talk.read.place_asks: row m3-carrier-reads-are-verbs-of-their-own), and talk.turn.job_end for the end of
#            a job it ran (company_wake.sh end), and talk.turn.carry_answer, the Owner's answer on one ask carried
#            (company_asks.sh answer with its key; row m3-carried-answer-on-one-ask, q84), and no other; the
#            Owner's mode row that lets its reversible work go with no ask (a loosening row stands at the vault; the
#            Grant still reaches the one place); both machines named for it; a key
#            of its own in the folder carrier-<company> beside the vault (mode 700), enrolled, copied to B; a member of
#            the company's room (the room's turns are read by who is in it). The record carrier-<company>.made beside
#            the vault. A second make makes nothing. It prints the carrier's two read-out lines (its key's path, never a key).
#   remove   the Owner removes it: its key removed (people.remove_key; the guard holds it, the Owner confirms) and its
#            Grant taken back; from then on its key is refused. The record is renamed carrier-<company>.removed.
# The last line is "carrier green: ..." or "carrier red: <the first answer not expected>". Exit 0, 1, 2.
# Sourced (tools/m3/carrier_seat.sh), it defines carrier_make and carrier_remove and does nothing else.
set -uo pipefail
M3_CARRIER_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=move_company_in.sh
declare -F move_company_in > /dev/null || . "$M3_CARRIER_HERE/move_company_in.sh"

# the verbs the read-out calls, and the job's end it writes: the carrier's Grant holds their powers and no other
M3_CARRIER_VERBS='["talk.wake.read", "talk.wake.take", "talk.read.place_asks", "talk.turn.job_end", "talk.turn.carry_answer"]'
M3_CARRIER_GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":null,"powers":@POWERS@,"reach":{"At":@PLACE@},"kind":"Ordinary","line_maxima":{},"widens":null}'
M3_CARRIER_MODE='{"Put":{"id":"@ID@","about":{"Class":"checkin.class.reversible_work"},"at":"Vault","whom":{"Person":"@PERSON@"},"mode":"NeverAsk","author":{"PolicyHolder":"@OWNER@"}}}'
CARRIER=""; CK=""; CKB=""; CGRANT=""; CPOWERS=""; CREAD=""

# owner_told <file> <verb> <call> <args>: the Owner's call at A's door; held by the guard: his yes, and the call again
owner_told() {
  local file=$1 verb=$2 call=$3 args=$4 id effect i
  oa call "$verb" --call "$call" "$args" > "$file" 2> "$file.err"
  case "$(jget "$file" answer)" in
    done) return 0 ;;
    held) ;;
    *) WHY="$verb answered neither done nor held: $(first "$file.err" "$file")"; return 1 ;;
  esac
  id=$(held_ask "$file" "$verb") || { WHY="$verb answered held with no receipt of its one ask: $(first "$file")"; return 1; }
  ask "checkin.open_asks on A" "$file.asks" oa call checkin.open_asks null || return 1
  effect=$(ask_effect "$file.asks" "$id") || { WHY="checkin.open_asks does not show the ask ${id:0:12} of the held $verb"; return 1; }
  ask "checkin.answer on A" "$file.yes" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
  for i in $(seq 1 30); do
    oa call "$verb" --call "$call" "$args" > "$file" 2> "$file.err"
    [ "$(jget "$file" answer)" = done ] && return 0
    sleep 1
  done
  WHY="$verb is still held 30 s after the Owner's yes: $(first "$file.err" "$file")"; return 1
}

# carrier_said <company>: the record read: CARRIER, CGRANT, CK and CKB, and the read-out line CREAD
carrier_said() {
  local f=$FA/carrier-$1.made
  CARRIER=$(sed -n 's/^person=//p' "$f" 2> /dev/null); CGRANT=$(sed -n 's/^grant=//p' "$f" 2> /dev/null); CK=$FA/carrier-$1; CKB=$TB/carrier-$1
  CREAD="ONEIRON_PROGRAM=$PA ONEIRON_DOOR=$SEAT_A ONEIRON_AS=$CK bash $M3_CARRIER_HERE/company_wake.sh read|take $COMPANY $ROOM $LEAD"
}

# carrier_make <company>
carrier_make() {
  local name=$1 inv enrol call m f=$FA/carrier-$1.made
  attached "$name" || return 1
  if [ -f "$f" ]; then carrier_said "$name"; return 0; fi
  CK=$FA/carrier-$name; CKB=$TB/carrier-$name
  [ ! -e "$CK" ] || { WHY="a half-made carrier of $name lies beside the vault (the key folder carrier-$name and no record): move it away, then make"; return 1; }
  ask "pack.list_verbs on A" "$T/c.verbs.$name" oa call pack.list_verbs null || return 1
  CPOWERS=$(python3 -I -c '
import json, sys
by = {v["name"]: v["power"] for v in json.load(open(sys.argv[1]))["output"]}
want = json.loads(sys.argv[2])
miss = [v for v in want if v not in by]
if miss: print("not in force: " + ", ".join(miss), file=sys.stderr); sys.exit(1)
print(json.dumps(sorted({by[v] for v in want})))' "$T/c.verbs.$name" "$M3_CARRIER_VERBS" 2> "$T/c.powers.err") \
    || { WHY="the read-out's verbs are not all in force at A's door: $(first "$T/c.powers.err")"; return 1; }
  ask "people.invite of the carrier of $name on A" "$T/c.inv" oa call people.invite "$(fill "$M2_INVITE" NAME "carrier-$name")" || return 1
  inv=$(unwrap < "$T/c.inv" > "$T/c.inv.json" && jget "$T/c.inv.json" invitation) || { WHY="people.invite answered no invitation: $(first "$T/c.inv")"; return 1; }
  CARRIER=$(jget "$T/c.inv.json" person) || { WHY="people.invite answered no person: $(first "$T/c.inv")"; return 1; }
  ask "people.accept of the carrier's invitation on A" "$T/c.acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give of the carrier's Grant on A" "$T/c.give" oa call grant.give "$(fill "$M3_CARRIER_GIVE" PERSON "$CARRIER" POWERS "$CPOWERS" PLACE "$COMPANY")" || return 1
  [ "$(jget "$T/c.give" answer)" = done ] || { WHY="grant.give of the carrier's Grant did not answer done: $(first "$T/c.give")"; return 1; }
  CGRANT=$(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); o = d.get("output")
g = o if isinstance(o, str) else (o or {}).get("grant") if isinstance(o, dict) else None
if not g:
    g = [bytes(k["key"]).hex() for k in d["receipt"]["changed"] if k["table"] == "grant.grant"]
    g = g[0] if len(g) == 1 else None
if not g: sys.exit(1)
print(g)' "$T/c.give") || { WHY="grant.give of the carrier's Grant named no Grant: $(first "$T/c.give")"; return 1; }
  ask "checkin.write_mode_row of the carrier's take at $name's place on A" "$T/c.mode" oa call checkin.write_mode_row \
    "$(fill "$M3_CARRIER_MODE" ID "01$(python3 -I -c 'import secrets; print(secrets.token_hex(32))')" PERSON "$CARRIER" OWNER "$OWNER")" || return 1
  [ "$(jget "$T/c.mode" answer)" = done ] || { WHY="checkin.write_mode_row of the carrier's take did not answer done: $(first "$T/c.mode")"; return 1; }
  for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the carrier for machine ${m:0:12} on A" "$T/c.named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$CARRIER" MACHINE "$m")" || return 1
    [ "$(jget "$T/c.named.$m" answer)" = done ] || { WHY="machine.name_agent of the carrier did not answer done: $(first "$T/c.named.$m")"; return 1; }
  done
  ask "\`key new <folder> --person <carrier>\` on A" "$T/c.key" oa key new "$CK" --person "$CARRIER" || return 1
  chmod 700 "$CK"
  enrol=$(jget "$T/c.key" args_raw) || { WHY="\`key new --person\` printed no args_raw"; return 1; }
  python3 -I -c 'import json, sys; print(json.dumps(json.load(open(sys.argv[1]))["key"]))' "$T/c.key" > "$T/c.pub" 2> /dev/null || { WHY="\`key new\` printed no public key"; return 1; }
  call="m3-carrier-$name-${CARRIER:0:12}"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the carrier's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" > /dev/null || return 1 ;;
    *) WHY="people.enrol_key of the carrier's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "scope.add_to_room of the carrier on A" "$T/c.add" oa call scope.add_to_room --place "$COMPANY" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$CARRIER")" || return 1
  [ "$(jget "$T/c.add" answer)" = done ] || { WHY="scope.add_to_room of the carrier did not answer done: $(first "$T/c.add")"; return 1; }
  if [ -n "$M1_HOST_B" ]; then
    scp -q -r -p -o BatchMode=yes "$CK" "$M1_HOST_B:$CKB" 2> "$T/ckb.err" || { WHY="the carrier's key folder does not copy to B: $(first "$T/ckb.err")"; return 1; }
  else cp -a "$CK" "$CKB"; fi
  printf 'company=%s\nperson=%s\ngrant=%s\nplace=%s\nroom=%s\nkey=%s\nmade_at=%s\n' "$name" "$CARRIER" "$CGRANT" "$COMPANY" "$ROOM" "$(cat "$T/c.pub")" "$(date '+%F %T')" > "$f"
  carrier_said "$name"
}

# carrier_remove <company>: its key removed and its Grant taken back, by the Owner
carrier_remove() {
  local name=$1 f=$FA/carrier-$1.made key
  attached "$name" || return 1
  [ -f "$f" ] || { WHY="$name has no carrier (no record carrier-$name.made beside the vault)"; return 1; }
  carrier_said "$name"
  key=$(sed -n 's/^key=//p' "$f")
  owner_told "$T/c.remove" people.remove_key "m3-carrier-remove-$name-${CARRIER:0:12}" "{\"person\":\"$CARRIER\",\"key\":$key}" || return 1
  owner_told "$T/c.back" grant.take_back "m3-carrier-back-$name-${CARRIER:0:12}" "{\"grant\":\"$CGRANT\"}" || return 1
  mv "$f" "$FA/carrier-$name.removed"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
[ $# -eq 2 ] && case "$1" in make|remove) true ;; *) false ;; esac || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-carrier.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if trial_vault && "carrier_$1" "$2"; then
  if [ "$1" = make ]; then echo "the carrier's read-out (its own key at the seats' side):"; echo "$CREAD"; fi
  echo "carrier green: $2: $1 done: the carrier $CARRIER, its Grant $CGRANT at the place $COMPANY"
  exit 0
fi
echo "carrier red: ${WHY:-no answer}"; exit 1
