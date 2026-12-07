#!/usr/bin/env bash
# A synthetic pre-switch sqlite board -> the production rows exporter -> production importer -> the vault's ready list.
# No real board, SSH, key inspection or standing units. All identities and rows belong to this fixture.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
need_a && need_pack talk && need_pack tasks && make_person > /dev/null || exit 2
FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$T/lead" "$T/lead-seat"
printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
python3 -IB - "$T/board.db" <<'PY'
import sqlite3,sys
cx=sqlite3.connect(sys.argv[1]);cx.execute('CREATE TABLE rows (position integer,id text,kind text,state text,piece text,done_cmd text,done_expect text,steps text,depends_on text,claimed_by text,landed_commit text,question text,about text,default_meanwhile text,answer text,attempts integer,branch text)')
for i,state in enumerate(('open','claimed','handed-in')):
    cx.execute('insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)',(i+1,'row-'+str(i), 'build',state,'fixture piece','true','','','','seat' if i else '', '', '', '', '', '', i, 'row/third' if i==2 else ''))
cx.commit()
PY
bash "$here/lane.sh" rows "$T/board.db" > "$T/input" && lane_import seat "$T/input" || { echo "import failed: $WHY"; exit 2; }
oa call tasks.list --place "$TABLE" '{"asked":null,"origin":null,"role":null,"live_only":true,"ready_only":true,"after":null,"count":8}' > "$T/next" || exit 2
python3 -IB - "$T" <<'PY'
import json,sys,pathlib
p=pathlib.Path(sys.argv[1]); rows=json.load(open(p/'input')); got=[r['line'] for _,r in json.load(open(p/'next'))['output']['tasks']]; print('rows reader:', [(r['id'],r['state']) for r in rows], 'ready after import:',got)
assert 'row-0' in got and 'row-1' not in got, 'control rows failed';assert 'row-2' not in got, 'a handed-in row is in the ready queue after migration'
PY
