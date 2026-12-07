#!/usr/bin/env bash
# Publish a table while two handed-in heads are being revised. Both tasks stay Taken by
# their original builder. Change the first *read* row's hand-in, then the other's, after
# the exporter read the first program.landing. Its two task lists really do agree. Every
# door reply is real. The latest published pair must be one that stood at some instant.
#   M1_PROGRAM=<oneiron> bash tools/m2/team3_export_handins.sh
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^M2_TABLE_EXPORT=/,$d' "$here/team2_lander_disconnect.sh")"
# The fixture's r already has a real hand-in at $head. Add a second independent row,
# under the same seat, so this needs no other seat's identity or credential.
printf '%s\n' '[{"id":"s","state":"claimed","claimed_by":"seat","done":"true"}]' > "$T/add"
lane_import seat "$T/add" || { echo "setup: $WHY"; exit 2; }
r_task=$task
other=$(awk '$1=="row" && $2=="s"{print $3;exit}' "$FA/imported")
hand_in() { sc program.hand_in "{\"work\":\"$1\",\"repo\":\"$repo\",\"branch\":\"$2\",\"head\":\"$3\"}"; }
# Both heads exist and their branches are left pointing at them for the whole test.
git -C "$repo" branch topic-second "$head" || exit 2
hand_in "$other" topic-second "$head" || exit 2
git -C "$repo" worktree add -qb revised "$T/revised" "$head" && echo another >> "$T/revised/output" && git -C "$T/revised" commit -qam revised || exit 2
new=$(git -C "$T/revised" rev-parse HEAD); git -C "$repo" branch revised-second "$new" || exit 2
lane_export "$T/before" || exit 2
at_table() {
  oa "$@" || return 1
  if [ "$2" = program.landing ] && [ ! -e "$T/read-first" ]; then
    if [ "${!#}" = "\"$r_task\"" ]; then one=$r_task; two=$other; order=rs; else one=$other; two=$r_task; order=sr; fi
    printf '%s\n' "$order" > "$T/read-first"
    hand_in "$one" revised "$new" && hand_in "$two" revised-second "$new" || return 1
  fi
}
lane_export "$T/during" && lane_export "$T/after" || { echo "setup: $WHY"; exit 2; }
python3 -I - "$T" "$head" "$new" <<'PY'
import json,pathlib,sys
p=pathlib.Path(sys.argv[1]);old,new=sys.argv[2:4];order=(p/'read-first').read_text().strip();assert order in ('rs','sr')
def pair(k):
    by={r['id']:r for r in json.load(open(p/k/'table.json'))}; assert all(by[x]['state']=='handed_in' for x in order); return tuple(by[x]['head'] for x in order)
a,m,b=map(pair,('before','during','after'));assert a==(old,old) and b==(new,new)
print('published heads in read order:',tuple('old' if x==old else 'new' if x==new else '?' for x in m),'; actual sequence: old/old, new/old, new/new')
assert m in (a,(new,old),b), 'the copy retains the later hand-in but loses the earlier one'
PY
