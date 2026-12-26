# tools/m1/lib.sh: what two_machines.sh and day.sh share; sourced, never run. Host A is the machine this runs on; host B is
# reached by ssh at $M1_HOST_B (unset: a second host on this machine, which no step counts as a second machine).
# The commands are the door's (plan HOST-DOOR-DESIGN.md (b) and (e)): make, run, call, status, stop, id, install, key new,
# pair answer; each client finds its door by ONEIRON_DOOR. Every function that checks something sets WHY and returns 1 at the
# first answer that is not the expected one, and names the piece that is missing when the answer shows it.

# ---- THE ARGUMENT TEXTS, from the Rust forms (notes CreateArgs and FindArgs, memory StateClaimInput, talk PostArgs and
# ReadThreadArgs, Scope's Nothing, machine ShowLinkArgs and ResidenceArgs, model-routing Provider and Offer, loop TryAsked,
# checkin AnswerArgs). @X@ is replaced before the call.
# A row whose step is red only because one of these texts is not the real form mends it HERE.
M1_NOTE='{"kind":"observation","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"UserStated","written_from":[],"origin":null}'
M1_FIND='{"words":"@WORDS@","kind":null,"count":null}'
M1_SHOW_LINK='{"reach":"Vault","answer":{"owner":"@OWNER@","class":"Yours"},"temporary":null}'
M1_RESIDENCE='{"machine":"@MACHINE@","level":"FullCopy"}'
M1_MAKE_ROOM='null'
M1_TURN='{"placing":{"room":"@ROOM@","thread":@THREAD@,"head":@HEAD@,"answers":null,"addressed":[],"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":"@TEXT@","quote":null}],"end":"Complete"}'
M1_THREAD='{"room":"@ROOM@","thread":"@TURN@","after":null,"rows":null}'
M1_POLICY_READ='"vault.crypto_policy"'
M1_POLICY_SET='{"key":"vault.crypto_policy","place":"Vault","value":@VALUE@}'
M1_CLAIM='{"kind":"memory.claim","subject":@NOTE@,"predicate":"orchard.grows","value":"@VALUE@","holds":{"from":null,"until":null},"source":"UserStated","stake":"Ordinary","level":0,"written_from":[],"origin":[]}'
M1_OWN_SERVER_SET='{"key":"wire_chat.own_server","place":"Vault","value":{"Text":"@SERVER@"}}'
M1_PROVIDER='{"name":"own-server","filler":"wire_chat","locality":"OwnServer","host":"@SERVER@","base_path":"/v1","login":null,"codecs":{"Generate":"openai.chat"},"requests_a_minute":0,"cache":{"warm_secs":0,"long_warm_secs":0,"blocks":0},"prepaid":false,"sends_output_cap":false,"max_output_tokens":0}'
M1_MODEL_ROW='{"id":"own/@MODEL@","kinds":["Generate"],"takes_images":false,"takes_audio":false,"context_tokens":32768,"max_output_tokens":4096,"prices":{"input":0,"output":0,"cache_read":0,"cache_write":0,"image":0,"audio_in_second":0,"audio_out_second":0},"descriptions":["a model of our own","","",""],"scores":[],"retires_at":null,"abilities":[]}'
M1_OFFER='{"name":"offer-own-server","model":"own/@MODEL@","provider":"own-server","wire_model":"@MODEL@","kinds":["Generate"],"paid":"Free"}'
M1_CHAT_ROLES_SET='{"key":"model.roles","place":"Vault","value":{"Map":{"chat":{"List":[{"Text":"offer-own-server"}]}}}}'
M1_TRY='{"room":"@ROOM@","turn":"@TURN@","rows":[@TASK@,@NOTE@]}'
# The older pass arguments are still used by tools/m2.
M1_ROLES_SET='{"key":"model.roles","place":"Vault","value":{"Map":{"dreamer.model.first":{"List":[{"Text":"offer-own-server"}]}}}}'
M1_PASS='{"rows":[@ROW@]}'
M1_CONFIRM='{"ask":"@ASK@","reply":"ApproveOnce","proof":"ConfirmByHand","effect":"@EFFECT@"}'

M1_SSH=(ssh -o BatchMode=yes -o ConnectTimeout=10)
WHY=""
# shellcheck source=trees_program.sh
. "$(dirname "${BASH_SOURCE[0]}")/trees_program.sh"

# ---- configuration: the environment, then the file $M1_CONFIG (default ~/.config/oneiron/m1.env) for what is still empty.
m1_config() {
  local conf=${M1_CONFIG:-$HOME/.config/oneiron/m1.env} k v
  if [ -f "$conf" ]; then
    while IFS='=' read -r k v || [ -n "$k" ]; do
      case "$k" in
        M1_HOST_B|M1_MODEL_SERVER|M1_MODEL_ID|M1_DAY_DIR|M1_DAY_HOURS|M1_DAY_EVERY) ;;
        M1_WRAP_AFTER_MS|M1_DREAMER_WRAP_AFTER_MS) v=$(tr -d "\"' " <<< "$v") ;;
        *) continue ;;
      esac
      [ -z "${!k:-}" ] && printf -v "$k" '%s' "${v%\"}" && printf -v "$k" '%s' "${!k#\"}"
    done < "$conf"
  fi
  M1_HOST_B=${M1_HOST_B:-}; M1_MODEL_SERVER=${M1_MODEL_SERVER:-}; M1_MODEL_ID=${M1_MODEL_ID:-}
  M1_DAY_DIR=${M1_DAY_DIR:-$HOME/.local/state/oneiron-m1/day}
  M1_CONF_FILE=$conf
}

# ---- small readers
first() { cat "$@" 2>/dev/null | head -c 300 | tr '\n\t' '  '; }
fill() { local t=$1; shift; while [ $# -ge 2 ]; do t=${t//@$1@/$2}; shift 2; done; printf '%s' "$t"; }
# jget <file> <key>...: the first value under any of the keys, anywhere in the file's JSON (a string printed bare)
jget() { python3 -I -c '
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: sys.exit(1)
keys = sys.argv[2:]
def walk(x):
    if isinstance(x, dict):
        for k in keys:
            if k in x: return x[k]
        for v in x.values():
            r = walk(v)
            if r is not None: return r
    if isinstance(x, list):
        for v in x:
            r = walk(v)
            if r is not None: return r
    return None
r = walk(d)
if r is None: sys.exit(1)
print(r if isinstance(r, str) else json.dumps(r))' "$@" 2>/dev/null; }
# deadline_ms <file>: the milliseconds of a deadline as setting.read answered them, and nothing where the key is not set (no
# deadline); exit 1 for an answer that is neither
deadline_ms() {
  local value; value=$(jget "$1" value) || return 1
  [ "$value" = Absent ] && return 0
  value=$(printf '%s' "$value" | tr -dc '0-9'); [ -n "$value" ] && printf '%s' "$value"
}
# in_time <seconds> <deadline ms>: these seconds end inside that deadline; where none is set they always do
in_time() { [ -z "$2" ] || [ $(( $1 * 1000 )) -le "$2" ]; }
# jhas <file> <json value>: the file's JSON holds that value somewhere
jhas() { python3 -I -c '
import json, sys
want = json.loads(sys.argv[2])
def walk(x):
    if x == want: return True
    if isinstance(x, dict): return any(walk(v) for v in x.values())
    if isinstance(x, list): return any(walk(v) for v in x)
    return False
sys.exit(0 if walk(json.load(open(sys.argv[1]))) else 1)' "$1" "$2" 2>/dev/null; }
# unwrap: a printed {"output": ...} gives its output
unwrap() { python3 -I -c 'import json, sys; d = json.load(sys.stdin); d = d["output"] if isinstance(d, dict) and "output" in d else d; print(json.dumps(d))' 2>/dev/null; }
# next_policy <file>: the policy that setting.read printed in the file, at the next revision that changes nothing else
# (every class reads its written list at the new epoch too; core-gate-tests walk/crypto_policy.rs, next_revision), as the
# JSON of a Setting value; its revision on standard error
next_policy() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
d = d["output"] if isinstance(d, dict) and "output" in d else d
v = d["value"] if isinstance(d, dict) and "value" in d else d
m = v["Map"]
old = m["revision"]["Int"]; new = old + 1
m["revision"] = {"Int": new}
m.pop("closes", None)
for held in m["classes"]["Map"].values():
    c = held["Map"]; spans = c["read"]["List"]
    for span in spans:
        s = span["Map"]
        if s["list"] == c["written"] and s["to"]["Int"] == old:
            s["to"] = {"Int": new}; break
    else:
        spans.append({"Map": {"list": c["written"], "from": {"Int": new}, "to": {"Int": new}}})
print(json.dumps(v, separators=(",", ":")))
print(new, file=sys.stderr)' "$1"; }
# firststr <json text>: the first string inside (a world's id inside a place)
firststr() { python3 -I -c '
import json, sys
def walk(x):
    if isinstance(x, str): return x
    for v in (x.values() if isinstance(x, dict) else x if isinstance(x, list) else []):
        r = walk(v)
        if r is not None: return r
r = walk(json.loads(sys.argv[1]))
if r is None: sys.exit(1)
print(r)' "$1" 2>/dev/null; }
# the piece an answer shows to be missing
missing_of() {
  case "$(cat "$@" 2>/dev/null)" in
    *door_frame*) echo " (missing: text forms at the door, row door-text-forms)";;
    *no_such_verb*|*not_installed*|*passed_on*|*not_linked*) echo " (missing: the pack in the program, row host-home)";;
    *keeper_missing*) echo " (missing: talk 0.2.0, row talk-keeper-port)";;
    *answer_not_at_hand*) echo " (missing: a model call that leaves, rows mw1-gate-send and mw1-wire)";;
    *"usage: host-node"*|*"unknown command"*|*"no such command"*) echo " (missing: the door's commands, row door)";;
    *) echo "";;
  esac
}
# usage_piece <command words...>: the row whose piece a command is, for a program that answers it with its usage
usage_piece() {
  case " $* " in
    *" install "*) echo "\`install\` and the linked packs, the program of row host-home";;
    *" key "*|*" --as "*) echo "a caller's own key at the door (\`key new\`, \`--as\`), row door-caller-key";;
    *" pair "*|*" --peer "*|*" --joining "*) echo "the path between two doors (\`make --joining\`, \`pair answer\`, \`--peer\`), row door-path";;
    *) echo "the door's commands, row door";;
  esac
}
# missing_in <files...> -- <command words...>: missing_of, with a usage answer named by the command's own row
missing_in() {
  local files=() m; while [ $# -gt 0 ] && [ "$1" != -- ]; do files+=("$1"); shift; done; shift
  m=$(missing_of "${files[@]}")
  case "$m" in *"row door)") echo " (missing: $(usage_piece "$@"))";; *) echo "$m";; esac
}
# ask <what> <out> <command...>: run it; a non-zero exit sets WHY
ask() {
  local what=$1 out=$2; shift 2
  "$@" > "$out" 2> "$out.err"; local rc=$?
  [ "$rc" = 0 ] && return 0
  WHY="$what gave exit $rc: $(first "$out.err" "$out")$(missing_in "$out.err" "$out" -- "$@")"; return 1
}

# entity_key <id>: the row key of the entity with that id (bare, or quoted as JSON), as the text a row key takes
entity_key() { python3 -I -c 'import json, sys; print(json.dumps({"table": "memory.entity", "key": list(bytes.fromhex(sys.argv[1].strip(chr(34))))}))' "$1"; }

# ---- host A: this machine, in $T
oa() { ( cd "$T" && ONEIRON_DOOR=$T/a.keys/door timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" "$@" ); }
A_PID=""; A_UP=no; A_VAULT=""; A_MACHINE=""; OWNER=""; PLACE=""; A_FLAGS=()
start_a() {  # start_a [run flags...]: run A in the background until its door answers status; A_FLAGS keeps the flags (a restart)
  A_FLAGS=("$@")
  # the model server of our own is in A's network table under the name the vault's rows give it (step 5)
  [ -z "${M1_MODEL_SERVER:-}" ] || set -- --reach "$M1_MODEL_SERVER=$M1_MODEL_SERVER" "$@"
  ( cd "$T" && exec "$M1_PROGRAM" run "$T/a.data" "$T/a.keys" "$@" ) >> "$T/a.run.log" 2>&1 & A_PID=$!
  local i; for i in $(seq 1 60); do
    [ -S "$T/a.keys/door" ] && oa status > "$T/a.status" 2> "$T/a.status.err" && return 0
    kill -0 "$A_PID" 2>/dev/null || break; sleep 0.5
  done
  WHY="\`$(basename "$M1_PROGRAM") run <data> <keys>$( [ $# -gt 0 ] && printf ' %s' "$@")\` on A opened no door that answers status in 30 s: $(first "$T/a.run.log" "$T/a.status")$(missing_in "$T/a.run.log" -- run "$@")"; return 1
}
stop_a() {
  [ -n "$A_PID" ] || return 0
  oa stop > "$T/a.stop" 2>&1
  local i; for i in $(seq 1 40); do kill -0 "$A_PID" 2>/dev/null || break; sleep 0.5; done
  kill "$A_PID" 2>/dev/null; wait "$A_PID" 2>/dev/null; A_PID=""
}
# need_a: A made, running, its status read, the owner and a world drawn (once)
need_a() {
  [ "$A_UP" = yes ] && return 0
  [ "$A_UP" = no ] || { WHY=$A_UP; return 1; }
  if [ -z "${M1_PROGRAM:-}" ] || [ ! -x "$M1_PROGRAM" ]; then A_UP="no program: M1_PROGRAM names none that runs (${M1_PROGRAM:-unset})"; WHY=$A_UP; return 1; fi
  trees_program M1_PROGRAM oneiron   # it names one by now: said in one line, unless this run built it or has said it
  if ! ask "\`$(basename "$M1_PROGRAM") make <data> <keys> --first-person Ann\` on A" "$T/a.make" oa make "$T/a.data" "$T/a.keys" --first-person Ann \
     || ! grep -q '^made vault' "$T/a.make"; then
    [ -n "$WHY" ] || WHY="make on A printed no 'made vault <id> on machine <id>': $(first "$T/a.make")"
    A_UP="the program has no door: $WHY"; WHY=$A_UP; return 1
  fi
  A_VAULT=$(sed -n 's/^made vault \([^ ,]*\).*/\1/p' "$T/a.make" | head -1)
  A_MACHINE=$(sed -n 's/.* on machine \([^ ,]*\).*/\1/p' "$T/a.make" | head -1)
  start_a || { A_UP=$WHY; return 1; }
  if ! grep -q "$A_VAULT" "$T/a.status"; then A_UP="\`status\` on A does not show the vault $A_VAULT: $(first "$T/a.status")"; WHY=$A_UP; return 1; fi
  OWNER=$(jget "$T/a.status" owner first_person person)
  if [ -z "$OWNER" ]; then
    oa call people.read 'null' > "$T/a.people" 2>&1
    OWNER=$(jget "$T/a.people" person id)
  fi
  [ -n "$OWNER" ] || { A_UP="neither \`status\` nor people.read on A names the owner: $(first "$T/a.status" "$T/a.people")"; WHY=$A_UP; return 1; }
  if ! ask "\`id\` on A" "$T/a.id" oa id || ! PLACE=$(head -1 "$T/a.id") || [ -z "$PLACE" ]; then
    A_UP="\`id\` on A drew no place: ${WHY:-empty}"; WHY=$A_UP; return 1
  fi
  A_UP=yes
}
# need_pack <name> on A: installed at the door (once)
declare -A M1_PACKS
need_pack() {
  local p=$1
  [ "${M1_PACKS[$p]:-}" = yes ] && return 0
  ask "\`install $p\` at A's door" "$T/a.install.$p" oa install "$p" || return 1
  M1_PACKS[$p]=yes; sleep "${M1_TURN_SECS:-2}"   # the install comes into force at the host's next turn
}
# a_note <title> <text>: notes.create on A; NOTE is the note's id as JSON
NOTE=""
a_note() {
  oa call notes.create --place "$PLACE" "$(fill "$M1_NOTE" TITLE "$1" TEXT "$2")" > "$T/a.nc" 2> "$T/a.nc.err" \
    || { WHY="notes.create on A was refused: $(first "$T/a.nc.err" "$T/a.nc")$(missing_of "$T/a.nc.err" "$T/a.nc")"; return 1; }
  NOTE=$(unwrap < "$T/a.nc" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["note"]))' 2>/dev/null) \
    || { WHY="notes.create on A answered no note: $(first "$T/a.nc")"; return 1; }
}

# ---- host B: by ssh at $M1_HOST_B, else a second host on this machine
B_UP=no; B_PID=""; B_MACHINE=""; TB=""; FWD_PID=""
on_b() { if [ -n "$M1_HOST_B" ]; then "${M1_SSH[@]}" "$M1_HOST_B" "$1"; else bash -c "$1"; fi; }
ob() {  # ob <args...>: the program on B at B's door; standard input is passed on
  local q; q=$(printf '%q ' "$@")
  on_b "cd $TB && ONEIRON_DOOR=$TB/b.keys/door timeout ${M1_CALL_SECS:-60} $TB/o $q"
}
b_where() { [ -n "$M1_HOST_B" ] && echo "B (by ssh)" || echo "B (on this machine)"; }
# need_b_made: B's folder, its program, and `make --joining` (once). A joining copy has no machine id yet: its key, and so
# its id, is made when it answers the pairing; b_machine reads it from what `pair answer` prints on B.
need_b_made() {
  [ -n "$TB" ] && return 0
  if [ -n "$M1_HOST_B" ]; then
    TB=$("${M1_SSH[@]}" "$M1_HOST_B" 'mktemp -d /tmp/m1-b.XXXXXX' 2>"$T/b.ssh.err") || { WHY="ssh to M1_HOST_B failed: $(first "$T/b.ssh.err")"; TB=""; return 1; }
    scp -q -o BatchMode=yes "$M1_PROGRAM" "$M1_HOST_B:$TB/o" 2>"$T/b.scp.err" || { WHY="the program does not copy to B: $(first "$T/b.scp.err")"; return 1; }
  else
    TB=$T/b; mkdir -p "$TB"; ln -s "$M1_PROGRAM" "$TB/o"
  fi
  ask "\`make <data> <keys> --joining\` on $(b_where)" "$T/b.make" ob make "$TB/b.data" "$TB/b.keys" --joining || return 1
}
# b_machine: B's machine id, the field "machine" of the JSON `pair answer` printed on B (what B says it is; A's redeem must
# then answer that same id)
b_machine() {
  B_MACHINE=$(jget "$T/b.answer" machine)
  [[ "$B_MACHINE" =~ ^[0-9a-f]{16,}$ ]] || { WHY="\`pair answer\` on B printed no machine id: $(first "$T/b.answer")"; B_MACHINE=""; return 1; }
}
start_b() {  # start_b [run flags...]
  local q; q=$(printf '%q ' "$@")
  B_PID=$(on_b "cd $TB; nohup $TB/o run $TB/b.data $TB/b.keys $q >> $TB/run.log 2>&1 < /dev/null & echo \$!")
  local i; for i in $(seq 1 60); do
    on_b "test -S $TB/b.keys/door" && ob status > "$T/b.status" 2> "$T/b.status.err" && return 0
    on_b "kill -0 $B_PID" 2>/dev/null || break; sleep 0.5
  done
  WHY="\`run <data> <keys>\` on $(b_where) opened no door that answers status in 30 s: $(on_b "head -c 300 $TB/run.log" | tr '\n' ' ')"; return 1
}
stop_b() {
  [ -n "$B_PID" ] || return 0
  ob stop > /dev/null 2>&1; sleep 1; on_b "kill $B_PID 2>/dev/null"; B_PID=""
}
# the carrier of the path: OpenSSH's forward of the two doors (design (d)3); with no M1_HOST_B the doors are local
peer_door_of_b() { [ -n "$M1_HOST_B" ] && echo "$T/b.door" || echo "$TB/b.keys/door"; }
peer_door_of_a() { [ -n "$M1_HOST_B" ] && echo "$TB/a.door" || echo "$T/a.keys/door"; }
start_forward() {
  [ -n "$M1_HOST_B" ] || return 0
  "${M1_SSH[@]}" -N -o ExitOnForwardFailure=yes -o StreamLocalBindUnlink=yes \
    -L "$T/b.door:$TB/b.keys/door" -R "$TB/a.door:$T/a.keys/door" "$M1_HOST_B" 2> "$T/fwd.err" & FWD_PID=$!
  sleep 2; kill -0 "$FWD_PID" 2>/dev/null || { WHY="the ssh forward of the two doors failed: $(first "$T/fwd.err")"; return 1; }
}
# need_b: the second machine joined (design (d)5 and (e)2), its rows carried both ways by the path (once)
need_b() {
  [ "$B_UP" = yes ] && return 0
  [ "$B_UP" = no ] || { WHY=$B_UP; return 1; }
  if _need_b; then B_UP=yes; else B_UP=$WHY; return 1; fi
}
_need_b() {
  need_a || return 1
  ask "machine.show_link on A" "$T/a.offer" oa call machine.show_link "$(fill "$M1_SHOW_LINK" OWNER "$OWNER")" || return 1
  need_b_made || return 1
  start_forward || return 1
  start_b --peer "$A_MACHINE=$(peer_door_of_a)" || return 1
  unwrap < "$T/a.offer" > "$T/a.offer.json" || cp "$T/a.offer" "$T/a.offer.json"
  ob pair answer < "$T/a.offer.json" > "$T/b.answer" 2> "$T/b.answer.err" \
    || { WHY="\`pair answer\` on B gave: $(first "$T/b.answer.err" "$T/b.answer")$(missing_in "$T/b.answer.err" "$T/b.answer" -- pair answer)"; return 1; }
  b_machine || return 1
  ask "machine.redeem on A" "$T/a.redeem" oa call machine.redeem "$(unwrap < "$T/b.answer" || cat "$T/b.answer")" || return 1
  grep -q "$B_MACHINE" "$T/a.redeem" || { WHY="machine.redeem on A did not answer B's machine $B_MACHINE: $(first "$T/a.redeem")"; return 1; }
  stop_a; start_a --peer "$B_MACHINE=$(peer_door_of_b)" || return 1
  ask "machine.set_residence on A" "$T/a.res" oa call machine.set_residence "$(fill "$M1_RESIDENCE" MACHINE "$B_MACHINE")" || return 1
  local i ok=no; for i in $(seq 1 60); do
    ob status > "$T/b.status" 2> "$T/b.status.err" && grep -q "$A_VAULT" "$T/b.status" && grep -Eq '"?joined"?: *true' "$T/b.status" && { ok=yes; break; }
    sleep 1
  done
  [ "$ok" = yes ] || { WHY="\`status\` on B does not show the vault $A_VAULT joined in 60 s: $(first "$T/b.status")"; return 1; }
  # a row written on B needs the owner proved on B: a key of his own there, enrolled from A
  ask "\`key new <folder> --person <owner>\` on B" "$T/b.key" ob key new "$TB/ann" --person "$OWNER" || return 1
  # `key new --person` prints {"key", "folder", "enrol_key": <the call's arguments>, "args_raw": <the same, encoded>}
  local enrol; enrol=$(jget "$T/b.key" args_raw) || { WHY="\`key new --person\` on B printed no args_raw for people.enrol_key: $(first "$T/b.key")"; return 1; }
  local call; call="m1-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err"; local rc=$?
  [ "$rc" = 0 ] || { WHY="people.enrol_key on A gave exit $rc: $(first "$T/a.enrol.err" "$T/a.enrol")$(missing_of "$T/a.enrol.err")"; return 1; }
  # the program prints a held call with exit 0. A change of keys is guarded (card T10) by a setting of the Owner's: an
  # enrolment done at once passes, and a held one (no key enrolled yet) takes his one confirm at A's door
  case "$(jget "$T/a.enrol" answer)" in
    done) passed "people.enrol_key on A answered done at once (the Owner was asked no confirm)" ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  enrol_reaches_b
}
# ---- THE ENROLMENT'S TRAVEL TO B (question q16). The enrolment done on A binds the Owner's key on B only once A's commit
# of it has reached B by the path; a write on B before that is refused people.key_not_bound. So need_b waits for it, at
# most M1_TRAVEL_SECS (30 s, the limit of the door test a_key_made_on_the_joined_machine_and_enrolled_on_the_first_speaks_on_
# the_joined_machine), as one printed line with the seconds it took; past that the step is red. B's status gives B's own
# commit number, never A's, so what is read on B is what A's commit changes there: B's Gate binds the key, i.e. a read
# (people.read, which writes nothing) proved by that key at B's door is no longer refused people.key_not_bound. Both
# commit numbers are in the line. The write on B that follows is told once, as before: nothing refused is told again.
M1_TRAVEL_SECS=${M1_TRAVEL_SECS:-30}
enrol_reaches_b() {
  local t0 ms a_commit b_commit secs refused=0
  t0=$(date +%s%N)
  oa status > "$T/a.enrolled" 2> "$T/a.enrolled.err"; a_commit=$(jget "$T/a.enrolled" commit) || a_commit="?"
  while :; do
    M1_CALL_SECS=10 ob --as "$TB/ann" call people.read null > "$T/b.bound" 2> "$T/b.bound.err" && break
    ms=$(( ($(date +%s%N) - t0) / 1000000 ))
    grep -q 'people.key_not_bound' "$T/b.bound.err" "$T/b.bound" \
      || { WHY="people.read on B (--as the Owner's key there), to see the enrolment arrived, was refused, and not people.key_not_bound: $(first "$T/b.bound.err" "$T/b.bound")$(missing_in "$T/b.bound.err" "$T/b.bound" -- --as)"; return 1; }
    refused=$(( refused + 1 ))
    [ "$ms" -lt $(( M1_TRAVEL_SECS * 1000 )) ] \
      || { WHY="the Owner's key enrolled on A (A at commit $a_commit) is not bound on B $M1_TRAVEL_SECS s after the enrolment was done: people.read on B --as that key is still refused people.key_not_bound, $refused times ($(first "$T/b.bound.err"))"; return 1; }
    sleep 0.5
  done
  ms=$(( ($(date +%s%N) - t0) / 1000000 )); secs=$(( ms / 1000 )).$(( ms % 1000 / 100 ))
  ob status > "$T/b.status" 2> "$T/b.status.err"; b_commit=$(jget "$T/b.status" commit) || b_commit="?"
  passed "the enrolment reached B in $secs s (at most $M1_TRAVEL_SECS): A's commit of it (A at commit $a_commit) binds the Owner's key on B, people.read on B --as that key answers (B at commit $b_commit; refused people.key_not_bound $refused times before)"
}
# ---- THE OWNER'S ONE CONFIRM of his held key enrolment, given as he gives it at his own door (the door test
# a_key_made_on_the_joined_machine_and_enrolled_on_the_first_speaks_on_the_joined_machine): the hold is the T10 guard's,
# checkin.open_asks shows the one ask of this enrolment, checkin.answer takes his yes and the enrolment is done. Each of
# the three is one printed line ("passed: ..."); M1_ENROL keeps them for a step's green line. A held call names no guard:
# the hold's receipt names the verb and the ask its commit opened, and the guard's own setting says whether it asks.
M1_GUARD=checkin.guard.keys_or_recovery_change
M1_ENROL=""
passed() { M1_ENROL="${M1_ENROL:+$M1_ENROL; }$1"; echo "passed: $1"; }
# held_ask <file> <verb>: the id of the one ask the printed hold of that verb opened (its receipt's row of checkin.ask)
held_ask() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); r = d["receipt"]
ids = [bytes(k["key"]).hex() for k in r["changed"] if k["table"] == "checkin.ask"]
if d["answer"] != "held" or r["verb"] != sys.argv[2] or r["end"] != "Held" or len(ids) != 1: sys.exit(1)
print(ids[0])' "$@" 2>/dev/null; }
# room_made <file>: the id of the room the printed scope.make_room made: the call is done, and its receipt shows the roster
# row of that room (scope.room) written on this machine
room_made() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); room = d["output"]
rows = [bytes(k["key"]).hex() for k in d["receipt"]["changed"] if k["table"] == "scope.room"]
if d["answer"] != "done" or rows != [room]: sys.exit(1)
print(room)' "$@" 2>/dev/null; }
# ask_effect <file> <ask id>: the effect of that ask, when the printed checkin.open_asks shows it exactly once
ask_effect() { python3 -I -c '
import json, sys
e = [a["effect"] for a in json.load(open(sys.argv[1]))["output"] if a["ask"] == sys.argv[2]]
if len(e) != 1: sys.exit(1)
print(e[0])' "$@" 2>/dev/null; }
owners_confirm() {  # owners_confirm <call name> <args_raw>: people.enrol_key on A answered held, in $T/a.enrol
  local call=$1 enrol=$2 id effect i
  id=$(held_ask "$T/a.enrol" people.enrol_key) \
    || { WHY="people.enrol_key on A answered held with no receipt of its hold and of the one ask it opened: $(first "$T/a.enrol")"; return 1; }
  ask "setting.read of $M1_GUARD on A" "$T/a.guard" oa call setting.read "\"$M1_GUARD\"" || return 1
  [ "$(jget "$T/a.guard" value)" = '{"Bool": true}' ] \
    || { WHY="people.enrol_key on A was held, and not by the T10 guard: $M1_GUARD does not read on ($(unwrap < "$T/a.guard" | head -c 200)), so another guard holds the Owner's enrolment"; return 1; }
  passed "people.enrol_key on A was held by the T10 guard ($M1_GUARD reads on; its receipt ends Held and opened the ask ${id:0:12})"
  ask "checkin.open_asks on A" "$T/a.asks" oa call checkin.open_asks null || return 1
  effect=$(ask_effect "$T/a.asks" "$id") \
    || { WHY="checkin.open_asks on A does not show the one ask ${id:0:12} of the held enrolment: $(unwrap < "$T/a.asks" | head -c 300)"; return 1; }
  passed "checkin.open_asks on A shows the one ask of that enrolment (${id:0:12})"
  ask "checkin.answer on A" "$T/a.confirm" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
  [ "$(jget "$T/a.confirm" answer)" = done ] || { WHY="checkin.answer on A did not take the Owner's yes to the ask ${id:0:12}: $(first "$T/a.confirm")"; return 1; }
  # the enrolment's end is read by telling the same call again (as step 5 reads a held call's end)
  for i in $(seq 1 30); do
    ask "people.enrol_key on A, the same call told again" "$T/a.enrol" oa call people.enrol_key --call "$call" --args-raw "$enrol" || return 1
    [ "$(jget "$T/a.enrol" answer)" = done ] && break
    sleep 1
  done
  [ "$(jget "$T/a.enrol" answer)" = done ] \
    || { WHY="people.enrol_key on A is still held 30 s after checkin.answer took the Owner's yes: $(first "$T/a.enrol")"; return 1; }
  passed "checkin.answer on A took the Owner's yes (ApproveOnce, ConfirmByHand) and the enrolment, told again, answers done"
}
# b_note <title> <text>: notes.create on B with the owner's key there; NOTE is the note's id as JSON
b_note() {
  ob --as "$TB/ann" call notes.create --place "$PLACE" "$(fill "$M1_NOTE" TITLE "$1" TEXT "$2")" > "$T/b.nc" 2> "$T/b.nc.err" \
    || { WHY="notes.create on B (--as the owner's key there) was refused: $(first "$T/b.nc.err" "$T/b.nc")$(missing_in "$T/b.nc.err" "$T/b.nc" -- --as)"; return 1; }
  NOTE=$(unwrap < "$T/b.nc" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["note"]))' 2>/dev/null) \
    || { WHY="notes.create on B answered no note: $(first "$T/b.nc")"; return 1; }
}
# found_on <a|b> <word> <note json> <seconds>: notes.find on that machine finds the note within the time
found_on() {
  local side=$1 word=$2 note=$3 secs=$4 i out=$T/$1.find
  for i in $(seq 1 "$secs"); do
    if [ "$side" = a ]; then oa call notes.find --place "$PLACE" "$(fill "$M1_FIND" WORDS "$word")" > "$out" 2>&1
    else ob --as "$TB/ann" call notes.find --place "$PLACE" "$(fill "$M1_FIND" WORDS "$word")" > "$out" 2>&1; fi
    jhas "$out" "$note" && return 0
    sleep 1
  done
  WHY="notes.find on ${side^^} does not find the note $note in $secs s: $(first "$out")$(missing_of "$out")"; return 1
}

m1_cleanup() {
  # the cleanup runs to its end in a check that set errexit too (row t2-03-switch-keeps-history): a kill of a host that
  # ended at its stop is no failure, and it must neither leave B running and the folders behind nor turn a green exit red
  set +e
  stop_a; stop_b
  [ -n "$FWD_PID" ] && kill "$FWD_PID" 2>/dev/null
  if [ "${M1_KEEP:-0}" = 1 ]; then echo "kept: A in $T, B in ${M1_HOST_B:-this machine}:$TB" >&2; return; fi
  [ -n "$TB" ] && [ -n "$M1_HOST_B" ] && "${M1_SSH[@]}" "$M1_HOST_B" "rm -rf $TB" 2>/dev/null
  rm -rf "$T"
}
