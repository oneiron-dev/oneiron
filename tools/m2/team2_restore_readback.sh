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

  for key in waiting submitted away question; do
    taskid=$(task "$key"); oa call tasks.get --place "$TABLE" "{\"task\":\"$taskid\"}" > "$serial/$out/$key.get" || exit 2
  done
  oa call program.landing --place "$TABLE" "\"$sr\"" > "$serial/$out/submitted.landing" || exit 2
 # What the look would really offer after restore, not a guess from the JSON export.
 oa call tasks.list --place "$TABLE" '{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":true}' > "$serial/$out/ready" || exit 2
)
phase "$serial/input" source && phase "$serial/source/table.json" restored || exit 2
python3 -IB - "$serial" <<'PY'
import json,pathlib,sys
p=pathlib.Path(sys.argv[1]); marks=[]
for tag in ['source','restored']:
    path=p/tag
    d=lambda name:json.loads((path/name).read_text())['output']
    a={r['id']:r for r in json.loads((path/'table.json').read_text())};waiting=d('waiting.get');away=d('away.get');land=d('submitted.landing');q=d('question.get');r=a['question']
    assert waiting['holder'] and a['waiting']['claimed_by']=='seat' and not away['open_to_take'] and not away['holder'] and a['away']['claimed_by']=='not-here'
    assert q['state']=='Done' and (r['kind'],r['state'],r['about'],r['answer'])==('question','answered','parts','ceramic')
    marks.append((land['reads'],land['branch'],land['repo'],land['head']));assert a['submitted']['attempts']==2
    print(tag,'hand-in:',marks[-1][0:2],'; answered question about parts: ceramic; attempts=2; away reserve retained; waiting state:',waiting['state'],'held:',bool(waiting['holder']),'blocked_on length:',len(waiting.get('blocked_on') or []))
assert marks[0]==marks[1] and marks[0][0]=='handed-in' and len(marks[0][-1])==40
print('Both hand-ins really exist and agree on branch, repository and handed-in head; no claim that the old signed test receipt reappeared.')
PY
