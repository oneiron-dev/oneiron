#!/usr/bin/env bash
# The original three-row switch, but inspect what the Owner can resume, not just the ready list.
set -eu -o pipefail
here=$(cd "$(dirname "$0")" && pwd)
# Source the setup and actual migration up to the ready-list assertion. The submitted source
# row carries branch row/third, attempts=2, as in engine_rows.py's producer schema.
eval "$(sed -n '1,/^oa call tasks.list/{ /^oa call tasks.list/!p; }' "$here/team_switch_handed_in.sh")"
need_pack program
lane_export "$T/export"
python3 -I - "$T" <<'PY'
import sqlite3, json, sys
from pathlib import Path
t=Path(sys.argv[1]); db=sqlite3.connect(t/'board.db'); original=db.execute("select state,branch,attempts from rows where id='row-2'").fetchone()
read=lambda p: next(x for x in json.loads(p.read_text()) if x['id']=='row-2')
transfer=read(t/'input'); row=read(t/'export/table.json'); observed=(row['state'],row['branch'],row['attempts'])
print('SQLite state,branch,attempts:',original,'; transfer:',tuple(transfer.get(k) for k in ('state','branch','attempts')),'; vault export:',observed)
assert original==('handed-in','row/third',2)
assert observed==('handed_in','row/third',2),'switch lost pending hand-in or attempt history'
PY
