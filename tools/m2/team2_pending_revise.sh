#!/usr/bin/env bash
# One controlled pending Gate answer. Everything else, including the second import and readiness read, is real.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd);. "$here/lane.sh";eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
need_a && need_pack talk && need_pack tasks && make_person >/dev/null || exit 2
FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$KA" "$FA/lead-seat"; printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
printf '%s\n' '[{"id":"build","state":"claimed","claimed_by":"seat","depends_on":"part"},{"id":"part","state":"open"}]' > "$T/input"
eval "$(declare -f oa | sed '1s/^oa/live_oa/')"
marker=$T/pending-revise
# An operator starts import, but its first tasks.revise has not been decided. Never fake a done answer.
oa() {
  if [[ $1 == call && $2 == tasks.revise && ! -e $marker ]]; then
    touch "$marker"; echo '{"answer":"held","held":"fixture-check-in","receipt":{"end":"Held"}}'; return 0
  fi
  live_oa "$@"
}
first_rc=0; lane_import seat "$T/input" || first_rc=$?; [ -f "$marker" ] || exit 2
before=$(grep -c '^set build ' "$FA/imported" || :)
# As on an import resumed after a pending move ended without applying it, a new revise is free to run now.
lane_import seat "$T/input" || { echo "second import failed: $WHY"; exit 2; }
row=$(awk '$1=="row" && $2=="build"{print $3;exit}' "$FA/imported");prereq=$(awk '$1=="row" && $2=="part"{print $3;exit}' "$FA/imported")
lead_a call tasks.give_back --place "$TABLE" "{\"task\":\"$row\",\"text\":\"stop and wait for the part\"}" > "$T/back" && [ "$(jget "$T/back" answer)" = done ] || exit 2
oa call tasks.get --place "$TABLE" "{\"task\":\"$row\"}" > "$T/check" && oa call tasks.get --place "$TABLE" "{\"task\":\"$prereq\"}" > "$T/part" || exit 2
python3 -I - "$T" "$first_rc" "$before" "$prereq" <<'PY'
import json,sys,pathlib
t=pathlib.Path(sys.argv[1]);row=json.load(open(t/'check'))['output']; dep=json.load(open(t/'part'))['output']; print('import with pending revise exit=%s; recorded set build=%s; after unrestricted retry & give-back: waits_on=%d ready=%s; prerequisite=%s' % (sys.argv[2],sys.argv[3],len(row['waits_on']),row['ready'],dep['state']))
assert dep['state']=='Open' and row['state']=='Open';assert row['waits_on']==[sys.argv[4]] and not row['ready'],'resume skipped the revision that never applied'
PY
