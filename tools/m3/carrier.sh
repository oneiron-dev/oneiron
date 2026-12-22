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
#            Grant still reaches the one place); both machines named for it; a key of its own on each machine, made
#            there in the folder carrier-<company> beside the vault (mode 700; A's key enrolled on A, B's key made on B
#            and enrolled on A by A's key); a member of the company's room (the room's turns are read by who is in it).
#            The record carrier-<company>.made beside the vault. A second make makes nothing. It prints the carrier's
#            two read-out lines (its key's path, never a key).
#   remove   the Owner removes it: its keys removed (people.remove_key on A's key and B's key; the guard holds it, the
#            Owner confirms) and its Grant taken back; from then on both keys are refused. The record is renamed
#            carrier-<company>.removed.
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

# grant_id_of <file>: the Grant id written by a grant.give answer
grant_id_of() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); o = d.get("output")
g = o if isinstance(o, str) else (o or {}).get("grant") if isinstance(o, dict) else None
if not g:
    g = [bytes(k["key"]).hex() for k in d["receipt"]["changed"] if k["table"] == "grant.grant"]
    g = g[0] if len(g) == 1 else None
if not g: sys.exit(1)
print(g)' "$1"; }

# carrier_a / carrier_b <args...>: the program in a session that holds only the carrier's key folder and the seats' side
carrier_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout "${M1_CALL_SECS:-60}" "$PA" --as "$CK" "$@" ); }
carrier_b() {
  local q; q=$(printf '%q ' "$@")
  on_b "cd $(printf %q "$TB") && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$(printf %q "$SEAT_B") timeout ${M1_CALL_SECS:-60} $(printf %q "$PB") --as $(printf %q "$CKB") $q"
}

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

# carrier_owners_confirm <call name> <args_raw>: carrier_a's people.enrol_key on A answered held, in $T/c.b.enrol;
# the Owner confirms the ask at A's door (oa call checkin.answer) and the same carrier_a call is told again until done.
carrier_owners_confirm() {
  local call=$1 enrol=$2 id effect i rc
  id=$(held_ask "$T/c.b.enrol" people.enrol_key) \
    || { WHY="people.enrol_key of the carrier's key on B answered held with no receipt of its hold and of the one ask it opened: $(first "$T/c.b.enrol")"; return 1; }
  ask "checkin.open_asks on A" "$T/c.b.asks" oa call checkin.open_asks null || return 1
  effect=$(ask_effect "$T/c.b.asks" "$id") \
    || { WHY="checkin.open_asks on A does not show the one ask ${id:0:12} of the held enrolment of the carrier's key on B: $(unwrap < "$T/c.b.asks" | head -c 300)"; return 1; }
  ask "checkin.answer on A" "$T/c.b.confirm" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
  [ "$(jget "$T/c.b.confirm" answer)" = done ] \
    || { WHY="checkin.answer on A did not take the Owner's yes to the ask ${id:0:12}: $(first "$T/c.b.confirm")"; return 1; }
  for i in $(seq 1 60); do
    rc=0
    carrier_a call people.enrol_key --place "$COMPANY" --call "$call" --args-raw "$enrol" > "$T/c.b.enrol" 2> "$T/c.b.enrol.err" || rc=$?
    if [ "$rc" != 0 ]; then
      if [ "$rc" = 124 ] && [ ! -s "$T/c.b.enrol.err" ] && [ ! -s "$T/c.b.enrol" ]; then sleep 1; continue; fi
      WHY="people.enrol_key of the carrier's key on B, the same call told again by the carrier's key on A, was refused: $(first "$T/c.b.enrol.err" "$T/c.b.enrol")"; return 1
    fi
    case "$(jget "$T/c.b.enrol" answer)" in
      done) return 0 ;;
      held) sleep 1 ;;
      *) WHY="people.enrol_key of the carrier's key on B, the same call told again, answered neither done nor held: $(first "$T/c.b.enrol")"; return 1 ;;
    esac
  done
  WHY="people.enrol_key of the carrier's key on B is still held 60 s after checkin.answer took the Owner's yes: $(first "$T/c.b.enrol")"; return 1
}

# carrier_enrol_b <call name> <args_raw>: carrier_a enrols B's carrier key on A (vouched by A's held key)
carrier_enrol_b() {
  local call=$1 enrol=$2 rc=0
  carrier_a call people.enrol_key --place "$COMPANY" --call "$call" --args-raw "$enrol" > "$T/c.b.enrol" 2> "$T/c.b.enrol.err" || rc=$?
  if [ "$rc" = 124 ] && [ ! -s "$T/c.b.enrol.err" ] && [ ! -s "$T/c.b.enrol" ]; then
    rc=0
    carrier_a call people.enrol_key --place "$COMPANY" --call "$call" --args-raw "$enrol" > "$T/c.b.enrol" 2> "$T/c.b.enrol.err" || rc=$?
  fi
  [ "$rc" = 0 ] \
    || { WHY="people.enrol_key of the carrier's key on B (vouched by the carrier's key on A) was refused: $(first "$T/c.b.enrol.err" "$T/c.b.enrol")"; return 1; }
  case "$(jget "$T/c.b.enrol" answer)" in
    done) ;;
    held) carrier_owners_confirm "$call" "$enrol" > /dev/null || return 1 ;;
    *) WHY="people.enrol_key of the carrier's key on B answered neither done nor held: $(first "$T/c.b.enrol")"; return 1 ;;
  esac
  [ "$(actor "$T/c.b.enrol")" = "$CARRIER" ] \
    || { WHY="people.enrol_key of the carrier's key on B was answered as $(actor "$T/c.b.enrol"), not the carrier $CARRIER"; return 1; }
}

# carrier_speaks <a|b> <secs>: a carrier's read verb at the company's place with the carrier's key on that machine
# is answered as the carrier (on B once the enrolment is there). When M3_CARRIER_VERBS names custom verbs without
# talk.wake.read or talk.read.room, waits until the key is bound (refused grant.*, not people.key_not_bound).
carrier_speaks() {
  local side=$1 secs=$2 out=$T/c.$1.speaks t0 probe_verb="" probe_args=""
  t0=$(date +%s)
  if [[ "$M3_CARRIER_VERBS" == *'"talk.wake.read"'* ]]; then
    probe_verb=talk.wake.read
    probe_args="{\"room\":\"$ROOM\",\"lead\":\"$LEAD\",\"page\":64}"
  elif [[ "$M3_CARRIER_VERBS" == *'"talk.read.room"'* ]]; then
    probe_verb=talk.read.room
    probe_args="{\"room\":\"$ROOM\",\"after\":null,\"rows\":1}"
  fi
  if [ -n "$probe_verb" ]; then
    while :; do
      M1_CALL_SECS=20 "carrier_$side" call "$probe_verb" --place "$COMPANY" "$probe_args" > "$out" 2> "$out.err" && break
      { [ ! -s "$out.err" ] && [ ! -s "$out" ] || grep -q 'people.key_not_bound' "$out.err" "$out"; } && [ $(( $(date +%s) - t0 )) -lt "$secs" ] \
        || { WHY="$probe_verb on ${side^^} with the carrier's key was refused: $(first "$out.err" "$out")$( [ -s "$out.err" ] || [ -s "$out" ] || echo "no answer in $secs s")"; return 1; }
      sleep 0.5
    done
    [ "$(actor "$out")" = "$CARRIER" ] \
      || { WHY="$probe_verb on ${side^^} with the carrier's key was answered as $(actor "$out"), not the carrier $CARRIER"; return 1; }
  else
    while :; do
      M1_CALL_SECS=20 "carrier_$side" call people.read --place "$COMPANY" null > "$out" 2> "$out.err" && return 0
      if grep -q 'grant\.' "$out.err" "$out"; then return 0; fi
      { [ ! -s "$out.err" ] && [ ! -s "$out" ] || grep -q 'people.key_not_bound' "$out.err" "$out"; } && [ $(( $(date +%s) - t0 )) -lt "$secs" ] \
        || { WHY="carrier's key on ${side^^} was not bound: $(first "$out.err" "$out")$( [ -s "$out.err" ] || [ -s "$out" ] || echo "no answer in $secs s")"; return 1; }
      sleep 0.5
    done
  fi
}

# carrier_said <company>: the record read: CARRIER, CGRANT, CK and CKB, and the read-out line CREAD
carrier_said() {
  local f=$FA/carrier-$1.made
  CARRIER=$(sed -n 's/^person=//p' "$f" 2> /dev/null); CGRANT=$(sed -n 's/^grant=//p' "$f" 2> /dev/null); CK=$FA/carrier-$1; CKB=$TB/carrier-$1
  CREAD="ONEIRON_PROGRAM=$PA ONEIRON_DOOR=$SEAT_A ONEIRON_AS=$CK bash $M3_CARRIER_HERE/company_wake.sh read|take $COMPANY $ROOM $LEAD"
}

# carrier_make <company>
carrier_make() {
  local name=$1 inv enrol enrol_b call call_b enrol_grant enrol_rc save_why m f=$FA/carrier-$1.made
  attached "$name" || return 1
  if [ -f "$f" ]; then carrier_said "$name" && carrier_speaks a 30 && carrier_speaks b 60; return; fi
  CK=$FA/carrier-$name; CKB=$TB/carrier-$name
  [ ! -e "$CK" ] && on_b "[ ! -e $(printf %q "$CKB") ]" \
    || { WHY="a half-made carrier of $name lies beside the vault (the key folder carrier-$name and no record): move the folder away on both machines, then make"; return 1; }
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
  CGRANT=$(grant_id_of "$T/c.give") || { WHY="grant.give of the carrier's Grant named no Grant: $(first "$T/c.give")"; return 1; }
  ask "checkin.write_mode_row of the carrier's take at $name's place on A" "$T/c.mode" oa call checkin.write_mode_row \
    "$(fill "$M3_CARRIER_MODE" ID "01$(python3 -I -c 'import secrets; print(secrets.token_hex(32))')" PERSON "$CARRIER" OWNER "$OWNER")" || return 1
  [ "$(jget "$T/c.mode" answer)" = done ] || { WHY="checkin.write_mode_row of the carrier's take did not answer done: $(first "$T/c.mode")"; return 1; }
  for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the carrier for machine ${m:0:12} on A" "$T/c.named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$CARRIER" MACHINE "$m")" || return 1
    [ "$(jget "$T/c.named.$m" answer)" = done ] || { WHY="machine.name_agent of the carrier did not answer done: $(first "$T/c.named.$m")"; return 1; }
  done
  ask "\`key new <folder> --person <carrier>\` on A" "$T/c.key" oa key new "$CK" --person "$CARRIER" || return 1
  chmod 700 "$CK" && chmod g-s "$CK"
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
  carrier_speaks a 60 || return 1
  ask "\`key new <folder> --person <carrier>\` on B" "$T/c.key.b" ob key new "$CKB" --person "$CARRIER" || return 1
  on_b "chmod 700 $(printf %q "$CKB") && chmod g-s $(printf %q "$CKB")" \
    || { WHY="chmod 700 of the carrier's key folder on B failed"; return 1; }
  enrol_b=$(jget "$T/c.key.b" args_raw) || { WHY="\`key new --person\` on B printed no args_raw: $(first "$T/c.key.b")"; return 1; }
  python3 -I -c 'import json, sys; print(json.dumps(json.load(open(sys.argv[1]))["key"]))' "$T/c.key.b" > "$T/c.pub.b" 2> /dev/null \
    || { WHY="\`key new\` on B printed no public key"; return 1; }
  owner_told "$T/c.enrol_give" grant.give "m3-carrier-enrol-give-$name-${CARRIER:0:12}" \
    "$(fill "$M3_CARRIER_GIVE" PERSON "$CARRIER" POWERS '["people.enrol_key"]' PLACE "$COMPANY")" || return 1
  enrol_grant=$(grant_id_of "$T/c.enrol_give") \
    || { WHY="grant.give of the carrier's temporary enrolment Grant named no Grant: $(first "$T/c.enrol_give")"; return 1; }
  call_b="m3-carrier-$name-b-${CARRIER:0:12}"
  enrol_rc=0
  carrier_enrol_b "$call_b" "$enrol_b" || enrol_rc=$?
  if [ "$enrol_rc" != 0 ]; then
    save_why=$WHY
    owner_told "$T/c.enrol_back" grant.take_back "m3-carrier-enrol-back-$name-${CARRIER:0:12}" "{\"grant\":\"$enrol_grant\"}" > /dev/null 2>&1 || true
    WHY=$save_why
    return 1
  fi
  owner_told "$T/c.enrol_back" grant.take_back "m3-carrier-enrol-back-$name-${CARRIER:0:12}" "{\"grant\":\"$enrol_grant\"}" || return 1
  carrier_speaks a 60 && carrier_speaks b 90 || return 1
  printf 'company=%s\nperson=%s\ngrant=%s\nplace=%s\nroom=%s\nkey=%s\nkey_b=%s\nmade_at=%s\n' \
    "$name" "$CARRIER" "$CGRANT" "$COMPANY" "$ROOM" "$(cat "$T/c.pub")" "$(cat "$T/c.pub.b")" "$(date '+%F %T')" > "$f"
  carrier_said "$name"
}

# carrier_remove <company>: its keys removed and its Grant taken back, by the Owner
carrier_remove() {
  local name=$1 f=$FA/carrier-$1.made key key_b
  attached "$name" || return 1
  [ -f "$f" ] || { WHY="$name has no carrier (no record carrier-$name.made beside the vault)"; return 1; }
  carrier_said "$name"
  key=$(sed -n 's/^key=//p' "$f" | head -1)
  key_b=$(sed -n 's/^key_b=//p' "$f" | head -1)
  [ -n "$key" ] || { WHY="the record carrier-$name.made names no key"; return 1; }
  owner_told "$T/c.remove" people.remove_key "m3-carrier-remove-$name-${CARRIER:0:12}" "{\"person\":\"$CARRIER\",\"key\":$key}" || return 1
  if [ -n "$key_b" ] && [ "$key_b" != "$key" ]; then
    owner_told "$T/c.remove.b" people.remove_key "m3-carrier-remove-b-$name-${CARRIER:0:12}" "{\"person\":\"$CARRIER\",\"key\":$key_b}" || return 1
  fi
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
