#!/usr/bin/env bash
# carrier_per_host_key.sh: EACH HOST MAKES ITS OWN CARRIER KEY AND NO PRIVATE KEY IS COPIED BETWEEN HOSTS
# (row carrier-key-is-made-on-each-host). Its OWN scratch vault on A (this machine) and B (a second host on this
# machine; no ssh), fixture companies moved in by tools/m3/move_company_in.sh, and carriers made and removed by
# tools/m3/carrier.sh. Then:
#   1 static    tools/m3/carrier.sh contains no private-key copy between hosts (no scp / cp -a of $CK to $CKB);
#   2 preexist  a pre-existing key folder on B alone ($CKB) causes carrier_make to refuse cleanly before writing
#               anything (no $CK, no carrier-<name>.made, $CKB untouched, no carrier person created in the vault);
#   3 make      carrier_make for co-a and co-b makes mode 700 folders on A and B with distinct public keys
#               (key.public alone, never reading a private key), records both public keys in carrier-<name>.made,
#               and leaves only the carrier's one standing Grant (no temporary people.enrol_key Grant standing);
#   4 speaks    both A's key (at SEAT_A) and B's key (at SEAT_B) speak as the same carrier person, read a wake set
#               by the lead, and are refused people.read and people.enrol_key; a second carrier_make adds nothing;
#   5 vouch     when A's carrier key cannot sign for B's people.enrol_key, carrier_make fails with a named
#               people.enrol_key error, writes no carrier-<name>.made, takes back its temporary enrolment Grant,
#               and leaves B's key unbound (people.key_not_bound);
#   6 remove    carrier_remove co-a removes both keys (A's key on A and B's key on B and A are refused
#               people.key_not_bound), revokes the carrier's Grant (Ended, zero standing Grants), and renames the
#               record to carrier-co-a.removed, while co-b's carrier still speaks on both A and B.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/carrier_per_host_key.sh [--keep]
# The last line: "carrier per-host key: green: ..." or "carrier per-host key: red, <first unexpected answer>".
# Exit 0, 1, 2 (usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
# shellcheck source=carrier.sh
. "$here/carrier.sh"
red() { echo "carrier per-host key: red, $1"; exit 1; }

# ---- 1 static: no private-key copy in tools/m3/carrier.sh
if grep -Eq 'scp .*"\$CK".*"\$M1_HOST_B:\$CKB"|cp -a "\$CK" "\$CKB"|\bscp\b' "$here/carrier.sh"; then
  red "1 static: tools/m3/carrier.sh still copies a key folder between hosts"
fi
echo "1 static: green (tools/m3/carrier.sh has no scp or cp -a copying \$CK to \$CKB)"

build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
crec() { sed -n "s/^$2=//p" "$FA/carrier-$1.made" | head -1; }
as_carrier_a() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/carrier-$c" timeout 120 bash "$here/company_wake.sh" "$@" ); }
as_carrier_b() { local c=$1; shift; ( cd "$TB" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PB" ONEIRON_DOOR="$SEAT_B" ONEIRON_AS="$TB/carrier-$c" timeout 120 bash "$here/company_wake.sh" "$@" ); }
lead_wake() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" timeout 120 bash "$here/company_wake.sh" "$@" ); }
ccall_a() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout 60 "$PA" --as "$FA/carrier-$c" call "$@" ); }
ccall_b() { local c=$1; shift; ( cd "$TB" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_B" timeout 60 "$PB" --as "$TB/carrier-$c" call "$@" ); }

# standing_grants <file> <person>: prints standing grants of <person> from a grant.show JSON response (one per line: id powers)
standing_grants() { python3 -I - "$1" "$2" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
d = d.get("output", d) if isinstance(d, dict) else d
person = sys.argv[2]
for item in (d.get("grants") or []):
    g, state = (item[0], item[1]) if isinstance(item, list) and len(item) >= 2 else (item, None)
    if not isinstance(g, dict):
        continue
    h = g.get("holder") or {}
    if h.get("kind") == "Person" and h.get("id") == person and state == "Standing":
        print(g.get("id", ""), json.dumps(sorted(g.get("powers") or [])))
PY
}

grant_state() { python3 -I - "$1" "$2" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
d = d.get("output", d) if isinstance(d, dict) else d
gid = sys.argv[2]
for item in (d.get("grants") or []):
    g, state = (item[0], item[1]) if isinstance(item, list) and len(item) >= 2 else (item, None)
    if isinstance(g, dict) and g.get("id") == gid:
        print(state)
        sys.exit(0)
sys.exit(1)
PY
}

for c in co-a co-b refuser; do
  mkdir -p "$T/folder-$c" && printf '# Handover\nNEXT: check per-host carrier keys for %s.\n' "$c" > "$T/folder-$c/HANDOVER.md"
  move_company_in "$c" "$T/folder-$c" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
done

# ---- 2 preexist: leftover key folder on B alone triggers clean refusal before writing anything
mkdir -p "$TB/carrier-co-b" && printf 'keep-me\n' > "$TB/carrier-co-b/marker"
ask "people.read on A before preexist refusal" "$T/people.before" oa call people.read null || red "$WHY"
WHY=""
if carrier_make co-b > "$T/preexist.out" 2> "$T/preexist.err"; then
  red "2 preexist: carrier_make co-b succeeded despite pre-existing \$CKB on B"
fi
[ -n "$WHY" ] && [[ "$WHY" == *half-made* ]] || red "2 preexist: unexpected refusal reason: $WHY"
[ ! -e "$FA/carrier-co-b" ] || red "2 preexist: carrier_make created \$CK on A after \$CKB pre-existed"
[ ! -e "$FA/carrier-co-b.made" ] || red "2 preexist: carrier_make wrote carrier-co-b.made after \$CKB pre-existed"
[ -f "$TB/carrier-co-b/marker" ] && [ "$(cat "$TB/carrier-co-b/marker")" = "keep-me" ] \
  || red "2 preexist: carrier_make modified pre-existing \$CKB on B"
ask "people.read on A after preexist refusal" "$T/people.after" oa call people.read null || red "$WHY"
python3 -I - "$T/people.before" "$T/people.after" <<'PY' || red "2 preexist: carrier_make wrote a person into the vault despite pre-existing \$CKB"
import json, sys
a = json.load(open(sys.argv[1])).get("output")
b = json.load(open(sys.argv[2])).get("output")
sys.exit(0 if a == b else 1)
PY
rm -rf "$TB/carrier-co-b"
echo "2 preexist: green (pre-existing \$CKB on B refused cleanly before creating \$CK, carrier-co-b.made, or any vault person; \$CKB left untouched)"

# ---- 3 make: distinct per-host keys (mode 700, public halves only), both recorded, one standing Grant only
for c in co-a co-b; do
  carrier_make "$c" > "$T/carrier.$c" 2>&1 || red "3 make: carrier_make $c failed: $WHY $(first "$T/carrier.$c")"
  [ -f "$FA/carrier-$c.made" ] || red "3 make: carrier-$c.made missing"
  [ -s "$FA/carrier-$c/key.public" ] && [ -s "$TB/carrier-$c/key.public" ] \
    || red "3 make: $c is missing key.public on A or B"
  [ "$(stat -c %a "$FA/carrier-$c")" = 700 ] && [ "$(stat -c %a "$TB/carrier-$c")" = 700 ] \
    || red "3 make: $c key folder is not mode 700 on both A and B"
  ! cmp -s "$FA/carrier-$c/key.public" "$TB/carrier-$c/key.public" \
    || red "3 make: $c has identical key.public on A and B (expected distinct per-host keys)"
  rec_key_a=$(crec "$c" key); rec_key_b=$(crec "$c" key_b)
  python3 -I - "$FA/carrier-$c/key.public" "$TB/carrier-$c/key.public" "$rec_key_a" "$rec_key_b" <<'PY' \
    || red "3 make: $c key.public files and carrier-$c.made key/key_b did not match as two distinct public keys"
import json, sys
pa = json.load(open(sys.argv[1]))
pb = json.load(open(sys.argv[2]))
ra = json.loads(sys.argv[3])
rb = json.loads(sys.argv[4])
ok = isinstance(pa, str) and isinstance(pb, str) and pa and pb and pa != pb and pa == ra and pb == rb
sys.exit(0 if ok else 1)
PY
  place=$(rec "$c" place); cp=$(crec "$c" person); cg=$(crec "$c" grant)
  ask "grant.show for $c" "$T/grants.$c" oa call grant.show --place "$place" null || red "$WHY"
  sg=$(standing_grants "$T/grants.$c" "$cp")
  [ "$(printf '%s\n' "$sg" | grep -c .)" = 1 ] \
    || red "3 make: carrier of $c does not hold exactly one standing Grant: $sg"
  printf '%s\n' "$sg" | grep -Fq "$cg " || red "3 make: standing Grant for $c is not $cg: $sg"
  if printf '%s\n' "$sg" | grep -Fq 'people.enrol_key'; then
    red "3 make: temporary people.enrol_key Grant was left standing on $c: $sg"
  fi
done
echo "3 make: green (co-a and co-b each hold distinct per-host carrier public keys in mode 700 folders on A and B, both recorded in carrier-<name>.made, with only their one standing Grant and no people.enrol_key left standing)"

# ---- 4 speaks: both A's key and B's key speak as the carrier, read the wake, have no extra powers; second make is idempotent
PA_=$(rec co-a place); RA=$(rec co-a room); LA=$(rec co-a person)
CA=$(crec co-a person); CGA=$(crec co-a grant)
PB_=$(rec co-b place); RB=$(rec co-b room); LB=$(rec co-b person)
CB=$(crec co-b person)
lead_wake co-a set "$PA_" "$(( $(date +%s) - 1 ))" "carry-both-hosts" > "$T/wake.set" 2>&1 || red "4 speaks: lead wake set failed: $(first "$T/wake.set")"
OUT_A=$(as_carrier_a co-a read "$PA_" "$RA" "$LA" 2>&1) || red "4 speaks: carrier A read on A failed: $OUT_A"
[ "$OUT_A" = "due now: the wake the lead set: carry-both-hosts" ] || red "4 speaks: carrier A read on A said '$OUT_A'"
t0=$(date +%s); OUT_B=""
while :; do
  OUT_B=$(as_carrier_b co-a read "$PA_" "$RA" "$LA" 2>&1) || true
  [ "$OUT_B" = "due now: the wake the lead set: carry-both-hosts" ] && break
  [ $(( $(date +%s) - t0 )) -lt 30 ] || red "4 speaks: carrier B read on B did not see due wake in 30 s: '$OUT_B'"
  sleep 0.5
done
ccall_a co-a talk.wake.read --place "$PA_" "{\"room\":\"$RA\",\"lead\":\"$LA\",\"page\":64}" > "$T/spk.a" 2> "$T/spk.a.err" \
  || red "4 speaks: direct talk.wake.read on A failed: $(first "$T/spk.a.err" "$T/spk.a")"
ccall_b co-a talk.wake.read --place "$PA_" "{\"room\":\"$RA\",\"lead\":\"$LA\",\"page\":64}" > "$T/spk.b" 2> "$T/spk.b.err" \
  || red "4 speaks: direct talk.wake.read on B failed: $(first "$T/spk.b.err" "$T/spk.b")"
[ "$(actor "$T/spk.a")" = "$CA" ] && [ "$(actor "$T/spk.b")" = "$CA" ] \
  || red "4 speaks: actors on A ($(actor "$T/spk.a")) and B ($(actor "$T/spk.b")) did not both match carrier $CA"

# Neither A's key nor B's key holds people.read or people.enrol_key
ask "throwaway key new for extra enrol check" "$T/extra.key" oa key new "$T/extra-carrier-key" --person "$CA" || red "$WHY"
EXTRA_ENROL=$(jget "$T/extra.key" args_raw) || red "4 speaks: extra key new printed no args_raw"
for side in a b; do
  "ccall_$side" co-a people.read --place "$PA_" null > "$T/no.pr.$side" 2>&1 \
    && red "4 speaks: carrier $side was allowed people.read: $(first "$T/no.pr.$side")"
  grep -q 'grant.missing_power' "$T/no.pr.$side" \
    || red "4 speaks: carrier $side people.read was not refused grant.missing_power: $(first "$T/no.pr.$side")"
  "ccall_$side" co-a people.enrol_key --place "$PA_" --call "extra-enrol-$side" --args-raw "$EXTRA_ENROL" > "$T/no.ek.$side" 2>&1 \
    && red "4 speaks: carrier $side was allowed people.enrol_key: $(first "$T/no.ek.$side")"
  grep -q 'grant.missing_power' "$T/no.ek.$side" \
    || red "4 speaks: carrier $side people.enrol_key was not refused grant.missing_power: $(first "$T/no.ek.$side")"
done

# Idempotent second carrier_make changes nothing
cp "$FA/carrier-co-a.made" "$T/made.a.0"
cp "$FA/carrier-co-a/key.public" "$T/pub.a.0"
cp "$TB/carrier-co-a/key.public" "$T/pub.b.0"
carrier_make co-a > "$T/carrier.co-a.again" 2>&1 || red "4 speaks: second carrier_make co-a failed: $WHY $(first "$T/carrier.co-a.again")"
cmp -s "$FA/carrier-co-a.made" "$T/made.a.0" && cmp -s "$FA/carrier-co-a/key.public" "$T/pub.a.0" && cmp -s "$TB/carrier-co-a/key.public" "$T/pub.b.0" \
  || red "4 speaks: second carrier_make co-a changed record or keys"
echo "4 speaks: green (A's key and B's key both speak as $CA, both read the due wake, both are refused people.read and people.enrol_key; second make unchanged)"

# ---- 5 vouch: when A's carrier key cannot sign for B's enrolment, carrier_make fails cleanly, revokes temp Grant, leaves B unbound
orig_ob=$(declare -f ob)
eval "_cph_orig_$orig_ob"
ob() {
  local rc=0
  _cph_orig_ob "$@" || rc=$?
  if [ "${1:-}" = key ] && [ "${2:-}" = new ]; then
    rm -f "$CK/key.public"
  fi
  return "$rc"
}
WHY=""
if carrier_make refuser > "$T/refuser.out" 2> "$T/refuser.err"; then
  eval "$orig_ob"; unset -f _cph_orig_ob
  red "5 vouch: carrier_make refuser succeeded even though A's carrier key could not sign for B's enrolment"
fi
eval "$orig_ob"; unset -f _cph_orig_ob
[ -n "$WHY" ] && [[ "$WHY" == *people.enrol_key* ]] \
  || red "5 vouch: carrier_make refuser did not fail with a named people.enrol_key error: $WHY"
[ ! -e "$FA/carrier-refuser.made" ] || red "5 vouch: carrier_make refuser wrote carrier-refuser.made after enrolment failure"
[ -s "$TB/carrier-refuser/key.public" ] || red "5 vouch: B's key folder was not created on B before enrolment failure"
PR_=$(rec refuser place); RR=$(rec refuser room); LR=$(rec refuser person)
ref_b_rc=0
for _try in 1 2 3; do
  ref_b_rc=0
  ccall_b refuser talk.wake.read --place "$PR_" "{\"room\":\"$RR\",\"lead\":\"$LR\",\"page\":64}" > "$T/refuser.b" 2>&1 || ref_b_rc=$?
  if [ "$ref_b_rc" = 0 ] || [ -s "$T/refuser.b" ]; then break; fi
  sleep 1
done
[ "$ref_b_rc" != 0 ] || red "5 vouch: refuser's key on B spoke even though A's carrier key failed to vouch for it: $(first "$T/refuser.b")"
grep -q 'people.key_not_bound' "$T/refuser.b" \
  || red "5 vouch: refuser's unbound key on B was not refused people.key_not_bound: $(first "$T/refuser.b")"
ask "grant.show for refuser after failure" "$T/grants.refuser" oa call grant.show --place "$PR_" null || red "$WHY"
sg_ref=$(standing_grants "$T/grants.refuser" "$CARRIER")
if printf '%s\n' "$sg_ref" | grep -Fq 'people.enrol_key'; then
  red "5 vouch: temporary people.enrol_key Grant was left standing after refusal: $sg_ref"
fi
echo "5 vouch: green (when A's carrier key cannot sign for B's people.enrol_key, carrier_make fails with a named error, writes no .made, takes back its temporary Grant, and leaves B's key unbound)"

# ---- 6 remove: carrier_remove co-a removes BOTH keys and revokes the Grant; co-b still speaks on A and B
carrier_remove co-a > "$T/remove.a" 2>&1 || red "6 remove: carrier_remove co-a failed: $WHY $(first "$T/remove.a")"
[ ! -e "$FA/carrier-co-a.made" ] && [ -f "$FA/carrier-co-a.removed" ] \
  || red "6 remove: carrier-co-a.made was not renamed to carrier-co-a.removed"

# Key A on A: refused immediately
ccall_a co-a talk.wake.read --place "$PA_" "{\"room\":\"$RA\",\"lead\":\"$LA\",\"page\":64}" > "$T/rem.a" 2>&1 \
  && red "6 remove: key A still spoke on A after carrier_remove: $(first "$T/rem.a")"
grep -q 'people.key_not_bound' "$T/rem.a" \
  || red "6 remove: key A on A was not refused people.key_not_bound: $(first "$T/rem.a")"

# Key B on A: refused immediately (proves B's key was removed on A, not just A's key)
( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout 60 "$PA" --as "$TB/carrier-co-a" call talk.wake.read --place "$PA_" "{\"room\":\"$RA\",\"lead\":\"$LA\",\"page\":64}" ) > "$T/rem.ba" 2>&1 \
  && red "6 remove: key B still spoke on A after carrier_remove: $(first "$T/rem.ba")"
grep -q 'people.key_not_bound' "$T/rem.ba" \
  || red "6 remove: key B on A was not refused people.key_not_bound: $(first "$T/rem.ba")"

# Key B on B: refused once removal replicates to B
t0=$(date +%s)
while :; do
  if ccall_b co-a talk.wake.read --place "$PA_" "{\"room\":\"$RA\",\"lead\":\"$LA\",\"page\":64}" > "$T/rem.b" 2>&1; then
    [ $(( $(date +%s) - t0 )) -lt 30 ] || red "6 remove: key B still spoke on B 30 s after carrier_remove: $(first "$T/rem.b")"
    sleep 0.5
    continue
  fi
  if grep -q 'people.key_not_bound' "$T/rem.b"; then break; fi
  [ $(( $(date +%s) - t0 )) -lt 30 ] || red "6 remove: key B on B was not refused people.key_not_bound: $(first "$T/rem.b")"
  sleep 0.5
done

# Grant revoked: Ended, zero standing Grants for carrier A
ask "grant.show for co-a after remove" "$T/grants.a.after" oa call grant.show --place "$PA_" null || red "$WHY"
[ "$(grant_state "$T/grants.a.after" "$CGA")" = "Ended" ] \
  || red "6 remove: carrier A's Grant $CGA is not Ended after carrier_remove: $(grant_state "$T/grants.a.after" "$CGA" 2>&1)"
sg_after=$(standing_grants "$T/grants.a.after" "$CA")
[ -z "$sg_after" ] || red "6 remove: carrier A still holds standing Grants after carrier_remove: $sg_after"

# co-b's carrier still speaks on both A and B
ccall_a co-b talk.wake.read --place "$PB_" "{\"room\":\"$RB\",\"lead\":\"$LB\",\"page\":64}" > "$T/b.alive.a" 2> "$T/b.alive.a.err" \
  || red "6 remove: co-b carrier on A failed after co-a removal: $(first "$T/b.alive.a.err" "$T/b.alive.a")"
ccall_b co-b talk.wake.read --place "$PB_" "{\"room\":\"$RB\",\"lead\":\"$LB\",\"page\":64}" > "$T/b.alive.b" 2> "$T/b.alive.b.err" \
  || red "6 remove: co-b carrier on B failed after co-a removal: $(first "$T/b.alive.b.err" "$T/b.alive.b")"
[ "$(actor "$T/b.alive.a")" = "$CB" ] && [ "$(actor "$T/b.alive.b")" = "$CB" ] \
  || red "6 remove: co-b carrier did not speak as $CB on both A and B after co-a removal"
echo "6 remove: green (carrier_remove co-a removed both keys on A and B [people.key_not_bound], ended Grant $CGA with zero standing Grants left, renamed record; co-b still speaks on A and B)"

echo "carrier per-host key: green: no key copy in carrier.sh; pre-existing \$CKB refused before writing; A and B hold distinct mode 700 carrier keys vouched by A's key and both speak as the carrier without extra powers; carrier_remove cleanly removes both keys and revokes the Grant"
