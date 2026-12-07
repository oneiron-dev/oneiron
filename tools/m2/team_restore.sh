#!/usr/bin/env bash
# A real export, import into a separate new scratch vault, export again. No ssh, git push, or user units.
# The two spare fixtures model an attached builder of the same name, not a backup of the same keys.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); serial=$(mktemp -d); trap 'rm -rf "$serial"' EXIT
cat > "$serial/input" <<'JSON'
[{"id":"submitted","piece":"tested, handed in, not landed yet","done":"true","expect":"","state":"open"},
 {"id":"waiting","piece":"builder waiting on parts","done":"true","expect":"","state":"open"},
 {"id":"parts","piece":"order the parts","state":"open","done":"true","expect":""},
 {"id":"question","kind":"question","question":"Which bearing?","about":"parts","default":"steel","answer":"ceramic","state":"answered"},
 {"id":"away","state":"claimed","claimed_by":"not-here","piece":"held outside","done":"true","expect":""}]
JSON
phase() (
 local input=$1 out=$2; shift 2
 . "$here/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
 need_a && need_pack talk && need_pack tasks && need_pack program && make_person > /dev/null || { echo 'vault setup failed'; exit 2; }
 FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); export GIT_CONFIG_NOSYSTEM=1
 ln -s "$T/lead" "$T/lead-seat"; printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
 lane_import seat "$input" || { echo "import: $WHY"; exit 2; }
 task() { awk -v id="$1" '$1=="row" && $2==id{print $3;exit}' "$FA/imported"; }
 seatcall() { lead_a call "$1" --place "$TABLE" "$2" > "$T/r" || return 1; [ "$(jget "$T/r" answer)" = done ]; }
 sr=$(task submitted); wr=$(task waiting); part=$(task parts)
 if [ "$out" = source ]; then
  seatcall tasks.take "{\"task\":\"$sr\"}" && seatcall tasks.give_back "{\"task\":\"$sr\",\"text\":\"first build ended early\"}" && seatcall tasks.take "{\"task\":\"$sr\"}" || exit 2
  repo=$T/topic; git init -q -b topic "$repo" && git -C "$repo" -c commit.gpgsign=false -c user.email=fixture@invalid -c user.name=fixture commit --allow-empty -qm example || exit 2; head=$(git -C "$repo" rev-parse HEAD)
  seatcall program.run "{\"work\":\"$sr\",\"worktree\":\"$repo\",\"command\":\"true\",\"expect\":\"\",\"env\":[]}" || exit 2
  for ((i=0;i<60;i++)); do seatcall program.read "\"$sr\"" && [ "$(jget "$T/r" reads)" = 'done command passed' ] && break; sleep .2; done; [ "$(jget "$T/r" reads)" = 'done command passed' ] || exit 2
  seatcall program.hand_in "{\"work\":\"$sr\",\"repo\":\"$repo\",\"branch\":\"topic\",\"head\":\"$head\"}" || exit 2
  seatcall tasks.take "{\"task\":\"$wr\"}" && seatcall tasks.wait "{\"task\":\"$wr\",\"on\":[\"$part\"]}" || exit 2
  seatcall tasks.get "{\"task\":\"$wr\"}" && [ "$(jget "$T/r" state)" = Blocked ] && [ "$(jget "$T/r" holder)" = "$LEAD" ] || exit 2
 fi
 lane_export "$serial/$out" || { echo "export: $WHY"; exit 2; }
 # What the look would really offer after restore, not a guess from the JSON export.
 oa call tasks.list --place "$TABLE" '{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":true}' > "$serial/$out/ready" || exit 2
)
phase "$serial/input" source || exit 2; phase "$serial/source/table.json" restored || exit 2
python3 -IB - "$serial" <<'PY'
import json,sys,pathlib
p=pathlib.Path(sys.argv[1]); tables={t:{r['id']:r for r in json.load(open(p/t/'table.json'))} for t in ('source','restored')}; a=tables['source']; b=tables['restored']; ready={t:{r[1]['line'] for r in json.load(open(p/t/'ready'))['output']['tasks']} for t in ('source','restored')}
assert len(a)==len(b)==5 and 'parts' in ready['source'] and 'parts' in ready['restored'], 'control failed'
checks=[('waiting', 'waiting' not in ready['restored'] and a['waiting']['claimed_by']=='seat',f"real source state=Blocked by seat; source export={(a['waiting']['state'],a['waiting']['claimed_by'])}; ready source={'waiting' in ready['source']} restored={'waiting' in ready['restored']}"),
        ('handin',(b['submitted']['state'],b['submitted']['branch'])==(a['submitted']['state'],a['submitted']['branch'])==('handed_in','topic'),f"source={(a['submitted']['state'],a['submitted']['branch'])}; restored={(b['submitted']['state'],b['submitted']['branch'])}"),
        ('attempts',a['submitted']['attempts']==b['submitted']['attempts']==2,f"submitted attempts {a['submitted']['attempts']} -> {b['submitted']['attempts']}"),
        ('question',a['question']['kind']=='question' and a['question']['answer']=='ceramic' and a['question']['about']=='parts',f"input answered/parts/ceramic; export={a['question']['kind']}/{a['question']['state']}/about={a['question']['about']!r}/answer={a['question']['answer']!r}"),
        ('away','away' not in ready['restored'] and a['away']['claimed_by']=='not-here',f"outside claim by not-here; export={(a['away']['state'],a['away']['claimed_by'])}; ready source={'away' in ready['source']} restored={'away' in ready['restored']}")]
for n,ok,detail in checks: print(f'{n}: {"PASS" if ok else "FAIL"}: {detail}')
assert all(ok for n,ok,detail in checks),'table contents or ready claims changed on restore'
PY
