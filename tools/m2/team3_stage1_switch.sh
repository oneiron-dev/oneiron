#!/usr/bin/env bash
# Import the stage-1 sync's transfer of a pre-existing SQLite hand-in, then re-import
# lane.sh rows of the same board into that already-populated vault. A switch in place
# must preserve the submitted branch and the count even when no head receipt came
# from SQLite. The fixture has no outbox event for a submission made BEFORE the sync.
# Provide a source copy of the lane's engine_rows.py; only its pure rows_for_vault
# projection is used, on our three-row scratch SQLite database. Never open a real board.
#   STAGE1_ROWS_PY=<source file> M1_PROGRAM=<oneiron> bash tools/m2/team3_stage1_switch.sh
set -uo pipefail
[ $# -eq 0 ] && [ -f "${STAGE1_ROWS_PY:-}" ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^bash "\$here\/lane.sh" rows /,$d' "$here/team_switch_handed_in.sh")"
need_pack program || exit 2
python3 -IB - "$STAGE1_ROWS_PY" "$T/board.db" > "$T/mirror" <<'PY' || exit 2
import sqlite3,sys,runpy,json
c=sqlite3.connect(sys.argv[2]);c.row_factory=sqlite3.Row
json.dump(runpy.run_path(sys.argv[1])['rows_for_vault'](c),sys.stdout)
PY
lane_import seat "$T/mirror" && lane_export "$T/first" || { echo "stage-1 import/export: $WHY"; exit 2; }
bash "$here/lane.sh" rows "$T/board.db" > "$T/final" && lane_import seat "$T/final" && lane_export "$T/switch" || { echo "switch import/export: $WHY"; exit 2; }
python3 -I - "$T" <<'PY'
import json,pathlib,sys
p=pathlib.Path(sys.argv[1]);fields=('state','branch','attempts')
def read(f):
 r,=[x for x in json.load(open(p/f)) if x['id']=='row-2'];return tuple(r.get(k) for k in fields)
mirror,one,final,switch=map(read,['mirror','first/table.json','final','switch/table.json'])
print('stage-1 transfer:',mirror,'standing vault:',one,'final transfer from lane.sh rows:',final,'vault after re-import:',switch)
assert final==('handed-in','row/third',2)
assert switch==('handed_in','row/third',2),'standing vault did not acquire the corrected hand-in branch/count at the switch'
PY
