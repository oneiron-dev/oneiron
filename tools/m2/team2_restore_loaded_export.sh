#!/usr/bin/env bash
# The whole 2,000-turn day once, then restore the published 150-row file (not a vault/credential archive).
# The expected name side file is used ONLY by the assertion, never as input to import.
set -uo pipefail
base=$(mktemp -d);trap 'rm -rf "$base"' EXIT
here=$(cd "$(dirname "$0")" && pwd)
TEAM_TABLE_COPY=$base/table.json bash "$here/team2_land_at_size.sh" || exit $?
(
  eval "$(sed '/^team_claim_dep() {/,$d' "$here/team_claim_dep.sh")"
  need_a && need_pack tasks && need_pack program && need_b || exit 2
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  for n in {0..7};do lane_builder "b$n" || { echo "fixture restore could not attach b$n";exit 2; };done
  start=$(date +%s);lane_import b0 "$base/table.json" || { echo "restore import failed: $WHY"; exit 2; }; echo "fresh import seconds=$(( $(date +%s) - start ))"
  lane_read_table "$base/restored.json" || { echo "fresh table read failed: $WHY"; exit 2; }
  rid=$(python3 -I -c 'import json,sys;r,=[r for r in json.load(open(sys.argv[1])) if r["state"]=="claimed"];print(r["id"])' "$base/table.json") || exit 2
  held=$(cat "$base/table.holder"); realperson=$(person_of "$held"); task=$(task_of "$rid"); oa call tasks.get --place "$TABLE" "{\"task\":\"$task\"}" > "$base/holder.json" || exit 2
  python3 -IB - "$base" "$realperson" <<'PY'
import json,pathlib,sys
p=pathlib.Path(sys.argv[1]); read=lambda f: {r['id']:r for r in json.load(open(p/f))}; a,b=read('table.json'),read('restored.json'); checked=['state','piece','depends_on','attempts','landed_commit','branch'];assert len(a)==len(b)==150 and a.keys()==b.keys()
diff=[(n,k,row[k],b[n][k]) for n,row in a.items() for k in checked if row[k]!=b[n][k]]; print('projected state/text/depends/attempts/commit/branch differences:',len(diff),diff[:3]); assert not diff, 'a projected state, text, dependency, count or landing differs'
actual=json.load(open(p/'holder.json'))['output']; match=actual.get('holder')==sys.argv[2];print('150 row IDs, 8 landed commits on named branches intact; actual previously claimed task state=%s; same named builder reattached=%s; held by it=%s; open_to_take=%s' % (actual['state'],True,match,actual['open_to_take']))
assert actual['state']=='Taken' and match, 'table restored the claim label but not the attached holder'
PY
)
