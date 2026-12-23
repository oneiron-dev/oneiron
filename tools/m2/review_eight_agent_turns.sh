#!/usr/bin/env bash
# Exercise eight real, distinct agent keys in one disposable vault. No cross-seat reads.
# As in seat_key_at_once.sh, except the member grants name one shared place; each agent has its own room.
# q44 (one room a place): each room after the first is made at a place of its own, drawn for it, where its seat is also
# given the role member and speaks; every assertion stays.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
. "$HERE/../m1/lib.sh"
. "$HERE/seat.sh"
export M1_CONFIG=/dev/null M1_HOST_B='' M1_MODEL_SERVER='' M1_MODEL_ID=''
m1_config
: "${M1_PROGRAM:?name the booked binary}"
T=$(mktemp -d /tmp/m2-eight-turns.XXXXXX)
trap m1_cleanup EXIT
M2_INVITE='{"kind":"Agent","label":"wren","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
# an agent's note is what it observed: "only a human states" (ARCH-0040, memory.source_not_the_writers)
M2_NOTE=${M1_NOTE/UserStated/Observed}
SEAT=""; KA=""; ROOM=""; SP=""

make_seat() {
  local inv enrol call
  ask "people.invite of an agent" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv.json" person) || { WHY="people.invite answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to the seat" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the seat did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the seat for this machine" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the seat for this machine did not answer done: $(first "$T/named")"; return 1; }
  KA=$T/seat-$i
  ask "\`key new <folder> --person <seat>\`" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  call="m2-seat-key-$i-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  SP=$PLACE
  if [ "$i" -gt 1 ]; then
    ask "\`id\` (the place of room $i)" "$T/sp" oa id || return 1
    SP=$(head -1 "$T/sp")
    ask "grant.give_role of member at the room's place" "$T/role.sp" oa call grant.give_role "$(fill "$M2_ROLE_AT" PERSON "$SEAT" PLACE "$SP")" || return 1
    [ "$(jget "$T/role.sp" answer)" = done ] || { WHY="grant.give_role at the room's place did not answer done: $(first "$T/role.sp")"; return 1; }
  fi
  ask "scope.make_room" "$T/rm" oa call scope.make_room --place "$SP" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the seat" "$T/add" oa call scope.add_to_room --place "$SP" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the seat did not answer done: $(first "$T/add")"; return 1; }
}


need_a && need_pack notes && need_pack talk || { echo 'eight agents: fixture failed to open'; exit 2; }
M2_ROLE=$(fill '{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}' PLACE "$PLACE")
M2_ROLE_AT='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
for i in $(seq 1 "${M2_REVIEW_WIDTH:-8}"); do
  M2_INVITE=$(fill '{"kind":"Agent","label":"builder-@I@","lasts":86400000,"by_link":false,"asks_account":false}' I "$i")
  make_seat >/dev/null || { echo "eight agents: setup failed at seat $i"; exit 2; }
  printf '%s %s %s %s\n' "$KA" "$SEAT" "$ROOM" "$SP" >> "$T/participants"
done
python3 -IB - "$T" "$M1_PROGRAM" "$PLACE" <<'PY'
import concurrent.futures as cf, json, pathlib, subprocess, sys, threading, time
base,program,place = pathlib.Path(sys.argv[1]),sys.argv[2],sys.argv[3]
participants=[s.split(' ',3) for s in (base/'participants').read_text().splitlines()];width=len(participants);bar=threading.Barrier(width)
def work(job):
    i,(key,person,room,place)=job
    e=dict(PATH='/usr/bin:/bin',ONEIRON_AS=key,ONEIRON_DOOR=str(base/'a.seat'),ONEIRON_PLACE=place,ONEIRON_ROOM=room)
    def call(args,stdin=''):
        p=subprocess.run([program,'--as',key,*args], cwd=base,env=e,input=stdin,capture_output=True,text=True,timeout=45)
        if p.returncode or 'oneiron hook:' in p.stderr:
            raise AssertionError('seat %d failed during %s: %s'%(i,args[0],p.stderr[:150]))
        return p.stdout
    bar.wait();ask=f'read sample number {i}'; said=f'checked total on sample {i}'; now=time.monotonic()
    call(['hook','start','--query',ask]);duration=time.monotonic()-now
    args=dict(kind='observation',title=f'Sample {i}',text=said+' and recorded the confidence of the scanned total',tags=[],about=[],overrides={'extraction':None,'level':None,'retention':None,'archive_after_days':None},source='Observed',written_from=[],origin=None)
    rpc=dict(jsonrpc='2.0',id=i,method='tools/call',params={'name':'notes_create','arguments':{'args':args}})
    result=json.loads(call(['mcp','--reply-view','whole'],json.dumps(rpc)+'\n'))['result'];assert not result.get('isError'), 'seat write refused';result=result['structuredContent'];assert result['answer']=='done' and result['receipt']['actor']['id']==person
    note=result['output']['note']; end=call(['hook','end'],json.dumps(dict(asked=ask,said=said)))
    read=json.loads(call(['call','talk.read.room','--place',place,json.dumps(dict(room=room,after=None,rows=2))]));assert read['receipt']['actor']['id']==person
    turns=read['output']['turns']
    print(f'seat {i}: kept={end.strip()[:103]}, own room shows {len(turns)} turns, read actor matches={read["receipt"]["actor"]["id"]==person}',flush=True)
    if len(turns)!=1:
        # The Owner is in every scratch room. Count to distinguish missing data from failed seat readback.
        owner=subprocess.run([program,'call','talk.read.room','--place',place,json.dumps(dict(room=room,after=None,rows=8))],cwd=base,env=dict(PATH='/usr/bin:/bin',ONEIRON_DOOR=str(base/'a.keys/door')),capture_output=True,text=True,timeout=45,check=True)
        kept=json.loads(owner.stdout)['output']['turns'];print(f'seat {i}: Owner reads {len(kept)} turn(s) in this room, ends={[t["end"] for t in kept]}',flush=True)
    assert len(turns)==1, f'seat {i} did not read back its one complete turn'
    turn=turns[0];assert turn['row']['author']==person and turn['end']=='Complete' and turn['turn'] in end
    assert note in turn['messages'][-1]['text'] and said in turn['messages'][-1]['text']
    return note,turn['turn'],duration
with cf.ThreadPoolExecutor(max_workers=width) as pool: rows=list(pool.map(work,enumerate(participants,1)))
assert len({n for n,t,d in rows})==width and len({t for n,t,d in rows})==width
print('%d agents: every key wrote through MCP; every Complete turn named the right author, answer and note; slowest start %.3f s'%(width,max(d for n,t,d in rows)))
PY
