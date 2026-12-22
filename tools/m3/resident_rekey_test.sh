#!/usr/bin/env bash
# resident_rekey_test.sh: AN ALREADY-ATTACHED RESIDENT WITH A COPIED KEY IS RE-KEYED TO ONE KEY PER HOST (row
# resident-rekeyed-with-a-key-per-host).
# M3 piece: 5
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), both started with the seats' side
# of the door (tools/m2/seat.sh), no trial vault, no model call and no private key printed.
# Proves:
#   1 legacy   a resident attached with the pre-per-host-keys copied key folder holds the exact same key on A and B, both
#              speak (`done`), and a saved copy of B's old copied folder answers `done` at B's seat door;
#   2 rekey    running the single Owner command (`rekey_resident`, invoked by `tools/m3/rekey_resident.sh <name>` and
#              `tools/m2/attach.sh rekey <name>`) generates a fresh key on B (`key new` on B), enrols it on A, rotates A to
#              its own fresh key made on A, and retires the old shared key;
#   3 keys     B holds a distinct new key made on B, A holds its own distinct key, neither equals the old shared key, both
#              folders are mode 700, and no staging/old folders remain;
#   4 done     calls from B with B's new key (`people.read`, `notes.list`, `notes.create`) answer `done` as the resident,
#              and A speaks cleanly (`done`) with its own distinct key and reads back B's note;
#   5 retired  the saved copy of the old copied folder on B is refused `people.key_not_bound` on B (`people.read`,
#              `notes.list`) and on A;
#   6 again    re-running rekey on the re-keyed resident and on a standing per-host resident (`keeper`) is a no-op
#              (`already distinct`), leaving keys and `keeper`'s notes untouched;
#   7 refusal  when A's key cannot sign `people.enrol_key`, rekey fails cleanly naming `people.enrol_key`, cleans staging
#              folders, and leaves the resident's existing keys working; CLI entry points dispatch cleanly.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/resident_rekey_test.sh [--keep]
# One line an act, then: "resident rekey: green: ..." or "resident rekey: red, <first unexpected answer>". Exit 0, 1, 2.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# shellcheck source=../m2/attach.sh
. "$ROOT/tools/m2/attach.sh"
# shellcheck source=../m2/seat.sh
. "$ROOT/tools/m2/seat.sh"
# shellcheck source=rekey_resident.sh
. "$HERE/rekey_resident.sh"
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m3-resident-rekey.XXXXXX)
trap m1_cleanup EXIT
WHY=""
red() { echo "resident rekey: red, $1"; exit 1; }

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

build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
W=$(python3 -I -c 'import random, string; print("".join(random.choice(string.ascii_lowercase) for _ in range(9)))')

note_json() {
  python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": [], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Generated", "written_from": [], "origin": None}))' "$1" "$2"
}

# attach_legacy <name>: attaches a resident the pre-per-host-keys way (one key made on A and copied verbatim to B).
attach_legacy() {
  local name=$1 k m inv enrol call
  KA=$FA/lead-$name; KB=$TB/lead-$name
  ask "\`id\` on A (legacy $name place)" "$T/leg.$name.place" oa id || return 1
  COMPANY=$(head -1 "$T/leg.$name.place"); [ -n "$COMPANY" ] || { WHY="\`id\` drew no place for $name"; return 1; }
  for k in plan decision result; do
    ask "notes.kind.register $k for $name" "$T/leg.$name.kind.$k" oa call notes.kind.register --place "$COMPANY" "$(fill "$M2_KIND" KIND "$k" NAME "${k^}")" || return 1
    [ "$(jget "$T/leg.$name.kind.$k" answer)" = done ] || { WHY="notes.kind.register $k for $name did not answer done"; return 1; }
  done
  ask "people.invite $name" "$T/leg.$name.inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$name")" || return 1
  inv=$(unwrap < "$T/leg.$name.inv" > "$T/leg.$name.inv.json" && jget "$T/leg.$name.inv.json" invitation) || { WHY="people.invite $name gave no invitation"; return 1; }
  LEAD=$(jget "$T/leg.$name.inv.json" person) || { WHY="people.invite $name gave no person"; return 1; }
  ask "people.accept $name" "$T/leg.$name.acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role $name" "$T/leg.$name.role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$COMPANY")" || return 1
  [ "$(jget "$T/leg.$name.role" answer)" = done ] || { WHY="grant.give_role $name did not answer done"; return 1; }
  for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent $name on ${m:0:12}" "$T/leg.$name.m.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$m")" || return 1
    [ "$(jget "$T/leg.$name.m.$m" answer)" = done ] || { WHY="machine.name_agent $name did not answer done"; return 1; }
  done
  ask "\`key new\` for legacy $name on A" "$T/leg.$name.key" oa key new "$KA" --person "$LEAD" || return 1
  chmod 700 "$KA" && chmod g-s "$KA"
  enrol=$(jget "$T/leg.$name.key" args_raw) || { WHY="\`key new\` for legacy $name printed no args_raw"; return 1; }
  call="m3-rekey-legacy-$name-${LEAD:0:12}"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key for legacy $name was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" >&2 || return 1 ;;
    *) WHY="people.enrol_key for legacy $name answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "scope.make_room $name" "$T/leg.$name.rm" oa call scope.make_room --place "$COMPANY" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/leg.$name.rm") || { WHY="scope.make_room $name gave no room"; return 1; }
  ask "scope.add_to_room $name" "$T/leg.$name.add" oa call scope.add_to_room --place "$COMPANY" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$LEAD")" || return 1
  [ "$(jget "$T/leg.$name.add" answer)" = done ] || { WHY="scope.add_to_room $name did not answer done"; return 1; }
  cp -a "$KA" "$KB"
  chmod 700 "$KB" && chmod g-s "$KB"
  printf '%s\n' "$COMPANY" >> "$FA/places"; printf '%s %s\n' "$ROOM" "$COMPANY" >> "$FA/rooms"
  printf 'company=%s\nperson=%s\nplace=%s\nroom=%s\nmade_at=%s\n' "$name" "$LEAD" "$COMPANY" "$ROOM" "$(date '+%F %T')" > "$FA/lead-$name.made"
  speaks_as a "$KA" 60 && speaks_as b "$KB" 90 || return 1
}

# ---- 1 legacy: standing keeper + pre-per-host-keys resident legacy with copied key on A and B
attach keeper || red "1 legacy: attach keeper failed: $WHY"
KEEPER_LEAD=$(rec keeper person); KEEPER_PLACE=$(rec keeper place)
lead_a_as "$FA/lead-keeper" call notes.create --place "$KEEPER_PLACE" "$(note_json "keeper standing $W" "keeper stands untouched")" > "$T/keeper.note" 2> "$T/keeper.note.err" \
  && [ "$(jget "$T/keeper.note" answer)" = done ] || red "1 legacy: keeper note failed: $(first "$T/keeper.note.err" "$T/keeper.note")"
cp "$FA/lead-keeper/key.public" "$T/keeper.pub.a.0"
cp "$TB/lead-keeper/key.public" "$T/keeper.pub.b.0"

attach_legacy legacy || red "1 legacy: attach_legacy failed: $WHY"
LEGACY_LEAD=$(rec legacy person); LEGACY_PLACE=$(rec legacy place)
cmp -s "$FA/lead-legacy/key.public" "$TB/lead-legacy/key.public" \
  || red "1 legacy: pre-rekey legacy resident does not hold the same copied key on A and B"
cp "$TB/lead-legacy/key.public" "$T/old-legacy.pub"
cp -a "$TB/lead-legacy" "$T/old-copied-b"
chmod 700 "$T/old-copied-b" && chmod g-s "$T/old-copied-b"
lead_b_as "$T/old-copied-b" call people.read --place "$LEGACY_PLACE" null > "$T/old-b.before" 2> "$T/old-b.before.err" \
  && [ "$(jget "$T/old-b.before" answer)" = done ] && [ "$(actor "$T/old-b.before")" = "$LEGACY_LEAD" ] \
  || red "1 legacy: saved copy of B's old key did not answer done before rekey: $(first "$T/old-b.before.err" "$T/old-b.before")"
lead_a_as "$FA/lead-legacy" call notes.create --place "$LEGACY_PLACE" "$(note_json "before rekey $W" "note written before per-host rekey $W")" > "$T/legacy.note0" 2> "$T/legacy.note0.err" \
  && [ "$(jget "$T/legacy.note0" answer)" = done ] || red "1 legacy: legacy pre-rekey note failed: $(first "$T/legacy.note0.err" "$T/legacy.note0")"
echo "1 legacy: green (legacy resident ${LEGACY_LEAD:0:12} holds the identical copied key folder on A and B; saved copy of B's old folder answers done at B's seat door)"

# ---- 2 rekey: run the single Owner command, recording that B's new key is generated on B
OB_KEY_NEW_LOG="$T/ob-key-new.log"
: > "$OB_KEY_NEW_LOG"
orig_ob=$(declare -f ob)
eval "_rk_orig_$orig_ob"
ob() {
  if [ "${1:-}" = key ] && [ "${2:-}" = new ]; then
    printf '%s\n' "${3:-}" >> "$OB_KEY_NEW_LOG"
  fi
  _rk_orig_ob "$@"
}
WHY=""
rekey_resident legacy || { eval "$orig_ob"; unset -f _rk_orig_ob; red "2 rekey: rekey_resident legacy failed: $WHY"; }
eval "$orig_ob"; unset -f _rk_orig_ob
[ "$REKEYED" = rekeyed ] || red "2 rekey: expected REKEYED=rekeyed, got '${REKEYED:-empty}'"
[ -s "$OB_KEY_NEW_LOG" ] && grep -q "^$TB/lead-legacy\\.rekey-new-" "$OB_KEY_NEW_LOG" \
  || red "2 rekey: ob key new did not run on B to generate B's fresh key"
echo "2 rekey: green (rekey_resident legacy completed with REKEYED=rekeyed after generating B's fresh key on B)"

# ---- 3 keys: distinct new key on B, distinct key on A, neither equals old shared key, mode 700, no staging leftovers
[ -s "$FA/lead-legacy/key.public" ] && [ -s "$TB/lead-legacy/key.public" ] \
  || red "3 keys: missing key.public on A or B after rekey"
[ "$(stat -c %a "$FA/lead-legacy")" = 700 ] && [ "$(stat -c %a "$TB/lead-legacy")" = 700 ] \
  || red "3 keys: key folders are not mode 700 on A and B (A=$(stat -c %a "$FA/lead-legacy"), B=$(stat -c %a "$TB/lead-legacy"))"
leftovers=$(find "$FA" "$TB" -maxdepth 1 -name 'lead-legacy.rekey-*' 2>/dev/null)
[ -z "$leftovers" ] || red "3 keys: leftover staging/old key folders remain: $leftovers"
python3 -I - "$T/old-legacy.pub" "$FA/lead-legacy/key.public" "$TB/lead-legacy/key.public" <<'PY' \
  || red "3 keys: A, B, and old public keys are not three distinct valid public key strings"
import json, sys
old, a, b = [json.load(open(p)) for p in sys.argv[1:4]]
assert all(isinstance(x, str) and x for x in (old, a, b)), "not non-empty strings"
assert a != b, "A and B still share a public key"
assert b != old, "B still holds the old copied public key"
assert a != old, "A still holds the old shared public key"
PY
if [ -f "$FA/lead-legacy/machine.key" ] && [ -f "$TB/lead-legacy/machine.key" ]; then
  ! cmp -s "$FA/lead-legacy/machine.key" "$TB/lead-legacy/machine.key" \
    || red "3 keys: machine.key on A and B are identical (key material was copied)"
fi
echo "3 keys: green (B holds a distinct new key made on B, A holds its own distinct key, neither equals the old shared key, both mode 700, zero leftover folders)"

# ---- 4 done: calls from B with B's new key answer done; A speaks cleanly with its own key distinct from B's
lead_b_as "$TB/lead-legacy" call people.read --place "$LEGACY_PLACE" null > "$T/b.after.read" 2> "$T/b.after.read.err" \
  && [ "$(jget "$T/b.after.read" answer)" = done ] && [ "$(actor "$T/b.after.read")" = "$LEGACY_LEAD" ] \
  || red "4 done: people.read from B with new key did not answer done as legacy: $(first "$T/b.after.read.err" "$T/b.after.read")"
b_saw_before=0
for _i in $(seq 1 60); do
  if lead_b_as "$TB/lead-legacy" call notes.list --place "$LEGACY_PLACE" "$M2_NOTES" > "$T/b.after.notes" 2> "$T/b.after.notes.err" \
    && [ "$(jget "$T/b.after.notes" answer)" = done ] && [ "$(actor "$T/b.after.notes")" = "$LEGACY_LEAD" ] \
    && grep -q "before rekey $W" "$T/b.after.notes"; then
    b_saw_before=1; break
  fi
  sleep 1
done
[ "$b_saw_before" = 1 ] || red "4 done: notes.list from B with new key did not answer done with pre-rekey note: $(first "$T/b.after.notes.err" "$T/b.after.notes")"
lead_b_as "$TB/lead-legacy" call notes.create --place "$LEGACY_PLACE" "$(note_json "after rekey on B $W" "written from B with its own key $W")" > "$T/b.after.write" 2> "$T/b.after.write.err" \
  && [ "$(jget "$T/b.after.write" answer)" = done ] && [ "$(actor "$T/b.after.write")" = "$LEGACY_LEAD" ] \
  || red "4 done: notes.create from B with new key did not answer done as legacy: $(first "$T/b.after.write.err" "$T/b.after.write")"

lead_a_as "$FA/lead-legacy" call people.read --place "$LEGACY_PLACE" null > "$T/a.after.read" 2> "$T/a.after.read.err" \
  && [ "$(jget "$T/a.after.read" answer)" = done ] && [ "$(actor "$T/a.after.read")" = "$LEGACY_LEAD" ] \
  || red "4 done: people.read from A with A's key did not answer done as legacy: $(first "$T/a.after.read.err" "$T/a.after.read")"
a_saw_b=0
for _i in $(seq 1 60); do
  if lead_a_as "$FA/lead-legacy" call notes.list --place "$LEGACY_PLACE" "$M2_NOTES" > "$T/a.after.notes" 2> "$T/a.after.notes.err" \
    && [ "$(jget "$T/a.after.notes" answer)" = done ] && [ "$(actor "$T/a.after.notes")" = "$LEGACY_LEAD" ] \
    && grep -q "before rekey $W" "$T/a.after.notes" && grep -q "after rekey on B $W" "$T/a.after.notes"; then
    a_saw_b=1; break
  fi
  sleep 1
done
[ "$a_saw_b" = 1 ] || red "4 done: notes.list from A did not answer done with both pre-rekey and B-written notes: $(first "$T/a.after.notes.err" "$T/a.after.notes")"
no_key_refused a && no_key_refused b || red "4 done: keyless refusal failed: $WHY"
echo "4 done: green (B's new key answered done on people.read, notes.list and notes.create as ${LEGACY_LEAD:0:12}; A's distinct key answered done and read back B's note)"

# ---- 5 retired: the saved copy of the old copied folder on B is no longer accepted on B or on A
old_b_rc=0
lead_b_as "$T/old-copied-b" call people.read --place "$LEGACY_PLACE" null > "$T/old.b.read" 2> "$T/old.b.read.err" || old_b_rc=$?
[ "$old_b_rc" != 0 ] && grep -q 'people.key_not_bound' "$T/old.b.read.err" "$T/old.b.read" \
  || red "5 retired: old copied folder on B was not refused people.key_not_bound on people.read (rc=$old_b_rc): $(first "$T/old.b.read.err" "$T/old.b.read")"

old_b_notes_rc=0
lead_b_as "$T/old-copied-b" call notes.list --place "$LEGACY_PLACE" "$M2_NOTES" > "$T/old.b.notes" 2> "$T/old.b.notes.err" || old_b_notes_rc=$?
[ "$old_b_notes_rc" != 0 ] && grep -q 'people.key_not_bound' "$T/old.b.notes.err" "$T/old.b.notes" \
  || red "5 retired: old copied folder on B was not refused people.key_not_bound on notes.list (rc=$old_b_notes_rc): $(first "$T/old.b.notes.err" "$T/old.b.notes")"

old_a_rc=0
lead_a_as "$T/old-copied-b" call people.read --place "$LEGACY_PLACE" null > "$T/old.a.read" 2> "$T/old.a.read.err" || old_a_rc=$?
[ "$old_a_rc" != 0 ] && grep -q 'people.key_not_bound' "$T/old.a.read.err" "$T/old.a.read" \
  || red "5 retired: old copied folder was not refused people.key_not_bound on A (rc=$old_a_rc): $(first "$T/old.a.read.err" "$T/old.a.read")"
echo "5 retired: green (old copied folder from B is refused people.key_not_bound on B (people.read, notes.list) and on A)"

# ---- 6 again: idempotent re-run on legacy and standing keeper untouched
cp "$FA/lead-legacy/key.public" "$T/legacy.pub.a.1"
cp "$TB/lead-legacy/key.public" "$T/legacy.pub.b.1"
rekey_resident legacy || red "6 again: second rekey_resident legacy failed: $WHY"
[ "$REKEYED" = "already distinct" ] || red "6 again: expected already distinct on second run, got '$REKEYED'"
cmp -s "$FA/lead-legacy/key.public" "$T/legacy.pub.a.1" && cmp -s "$TB/lead-legacy/key.public" "$T/legacy.pub.b.1" \
  || red "6 again: second rekey_resident legacy changed keys"

rekey_resident keeper || red "6 again: rekey_resident keeper failed: $WHY"
[ "$REKEYED" = "already distinct" ] || red "6 again: expected already distinct for standing keeper, got '$REKEYED'"
cmp -s "$FA/lead-keeper/key.public" "$T/keeper.pub.a.0" && cmp -s "$TB/lead-keeper/key.public" "$T/keeper.pub.b.0" \
  || red "6 again: standing keeper keys changed"
lead_a_as "$FA/lead-keeper" call notes.list --place "$KEEPER_PLACE" "$M2_NOTES" > "$T/keeper.notes.after" 2> "$T/keeper.notes.after.err" \
  && [ "$(jget "$T/keeper.notes.after" answer)" = done ] && grep -q "keeper standing $W" "$T/keeper.notes.after" \
  || red "6 again: standing keeper lost its note or failed to speak: $(first "$T/keeper.notes.after.err" "$T/keeper.notes.after")"
echo "6 again: green (second rekey of legacy and rekey of standing keeper are no-ops: already distinct, keys and keeper's notes unchanged)"

# ---- 7 refusal: enrolment refusal leaves existing keys working and cleans staging; CLI usage/dispatch checks
attach_legacy refuser || red "7 refusal: attach_legacy refuser failed: $WHY"
REF_LEAD=$(rec refuser person); REF_PLACE=$(rec refuser place)
cp "$FA/lead-refuser/key.public" "$T/refuser.pub.orig"
orig_ob=$(declare -f ob)
eval "_rk_ref_orig_$orig_ob"
ob() {
  local rc=0
  _rk_ref_orig_ob "$@" || rc=$?
  if [ "${1:-}" = key ] && [ "${2:-}" = new ]; then
    mv "$FA/lead-refuser/key.public" "$T/refuser.pub.hidden"
  fi
  return "$rc"
}
WHY=""
if rekey_resident refuser; then
  eval "$orig_ob"; unset -f _rk_ref_orig_ob
  [ ! -f "$T/refuser.pub.hidden" ] || mv "$T/refuser.pub.hidden" "$FA/lead-refuser/key.public"
  red "7 refusal: rekey_resident refuser succeeded even though A's key could not sign for people.enrol_key"
fi
eval "$orig_ob"; unset -f _rk_ref_orig_ob
[ -f "$T/refuser.pub.hidden" ] && mv "$T/refuser.pub.hidden" "$FA/lead-refuser/key.public" \
  || red "7 refusal: test hook did not hide A's key.public during enrolment"
[ -n "$WHY" ] && [[ "$WHY" == *people.enrol_key* ]] \
  || red "7 refusal: rekey_resident refuser did not fail with a named people.enrol_key error: $WHY"
ref_leftovers=$(find "$FA" "$TB" -maxdepth 1 -name 'lead-refuser.rekey-*' 2>/dev/null)
[ -z "$ref_leftovers" ] || red "7 refusal: leftover staging folders after refusal: $ref_leftovers"
cmp -s "$FA/lead-refuser/key.public" "$T/refuser.pub.orig" && cmp -s "$TB/lead-refuser/key.public" "$T/refuser.pub.orig" \
  || red "7 refusal: failed rekey altered refuser's existing keys"
speaks_as a "$FA/lead-refuser" 60 && speaks_as b "$TB/lead-refuser" 90 \
  || red "7 refusal: refuser's existing keys stopped speaking after refused rekey: $WHY"
rekey_resident refuser && [ "$REKEYED" = rekeyed ] \
  || red "7 refusal: refuser did not rekey cleanly once A's key was intact: $WHY"

WHY=""
if rekey_resident no-such-resident; then
  red "7 refusal: rekey_resident succeeded for an unattached resident"
fi
[[ "$WHY" == *'not attached'* ]] || red "7 refusal: unattached resident gave unexpected WHY: $WHY"

bash -n "$ROOT/tools/m2/attach.sh" "$ROOT/tools/m3/rekey_resident.sh" || red "7 refusal: bash -n failed on attach.sh or rekey_resident.sh"
rc_u1=0; bash "$ROOT/tools/m3/rekey_resident.sh" > /dev/null 2>&1 || rc_u1=$?
rc_u2=0; bash "$ROOT/tools/m2/attach.sh" rekey > /dev/null 2>&1 || rc_u2=$?
[ "$rc_u1" = 2 ] && [ "$rc_u2" = 2 ] || red "7 refusal: usage exit codes were $rc_u1 and $rc_u2, expected 2"
mkdir -p "$T/empty-home"
rc_c1=0; HOME="$T/empty-home" M1_CONFIG=/dev/null M1_HOST_B="" bash "$ROOT/tools/m3/rekey_resident.sh" legacy > "$T/cli.1" 2>&1 || rc_c1=$?
rc_c2=0; HOME="$T/empty-home" M1_CONFIG=/dev/null M1_HOST_B="" bash "$ROOT/tools/m2/attach.sh" rekey legacy > "$T/cli.2" 2>&1 || rc_c2=$?
[ "$rc_c1" = 1 ] && grep -q '^rekey red: no trial vault stands on this machine' "$T/cli.1" \
  && [ "$rc_c2" = 1 ] && grep -q '^rekey red: no trial vault stands on this machine' "$T/cli.2" \
  || red "7 refusal: CLI dispatch mismatch (c1=$rc_c1 $(first "$T/cli.1"); c2=$rc_c2 $(first "$T/cli.2"))"
echo "7 refusal: green (enrolment refusal leaves existing keys intact with zero leftovers and recovers on retry; unattached resident refused; both CLI commands parse and dispatch cleanly)"

echo "resident rekey: green: legacy resident ${LEGACY_LEAD:0:12} re-keyed to distinct per-host keys made on A and B; calls from B with the new key answered done (people.read, notes.list, notes.create); A speaks cleanly with its own distinct key; old copied folder on B refused people.key_not_bound on both B and A; idempotent on re-run and standing keeper unchanged; enrolment refusal leaves existing keys intact"
