#!/usr/bin/env bash
# Two legitimate sessions of one builder. The Owner recovers a row after losing contact with session one.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
need_a && need_pack notes && need_pack talk && need_pack tasks && make_person >/dev/null || { echo 'fixture failed to enroll'; exit 2; }
a='{"line":"spot-check rows","role":"Task","brief":{"objective":"Check the day table","intent":"","limits":[],"read_first":[],"done_means":["true",""],"ask_when":[]},"parent":null,"waits_on":[],"due":null,"type_ref":null,"assignee":null,"open_to_take":true,"watch":false,"origin":null,"written_from":[]}'
oa call tasks.create --place "$PLACE" "$a" > "$T/row" || exit 2
task=$(jget "$T/row" task); ref="{\"task\":\"$task\"}"
as_lead call tasks.take --place "$PLACE" "$ref" > "$T/one" || exit 2
first_try=$(jget "$T/one" attempt); test -n "$first_try" || exit 2
# Session one's hand-back request, written for the try it took, not delivered yet. NoteArgs has no attempt field.
back="{\"task\":\"$task\",\"text\":\"abandon first experiment\"}"
oa call tasks.reassign --place "$PLACE" "{\"task\":\"$task\",\"to\":\"$LEAD\"}" > "$T/reassign" || exit 2
as_lead call tasks.accept --place "$PLACE" "$ref" > "$T/two" || exit 2
second=$(jget "$T/two" attempt); test -n "$second" && test "$second" != "$first_try" || exit 2
as_lead call tasks.get --place "$PLACE" "$ref" > "$T/before" || exit 2
test "$(jget "$T/before" state)" = Taken && test "$(jget "$T/before" attempt)" = "$second" || exit 2
# First delivery (not a replay of a committed call). Read the second try back after it.
as_lead call tasks.give_back --place "$PLACE" "$back" > "$T/back" 2>&1 || :
as_lead call tasks.get --place "$PLACE" "$ref" > "$T/after" && as_lead call tasks.tries --place "$PLACE" "$ref" > "$T/tries" || exit 2
python3 -I - "$T" "$second" <<'PY'
import json,pathlib,sys
p=pathlib.Path(sys.argv[1]);a=json.load(open(p/'after'))['output'];tries=json.load(open(p/'tries'))['output']['tries']; second=next(t for t in tries if t['attempt']==sys.argv[2]);print('formerly disconnected session delivered its hand-back: state',a['state'],'try 2 end',second['ended']);assert not second['ended'] and a['state']=='Taken' and a['attempt']==second['attempt'], 'the delayed hand-back ended the replacement session’s claim'
PY
