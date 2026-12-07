# tools/m2/team_at_once_more.sh: sourced by tools/m2/team_seats.sh (M2_TEAM_MORE) for tools/m2/team_at_once.sh; never
# run. Its function team_more runs once the nine sessions have ended, with T, FA, TABLE, PA, SEAT_A, DOOR_A and the
# seats' records in place, in the same vault. WHAT WAITED ON THE SIGNING ROWS (sign-request-own-seat, M2-04;
# sign-slot-per-write, M2-08), and the table after the last landing:
#   1. the Owner lets each of the eight seats change one Setting its own key must sign (grant.give at the vault:
#      setting.set and setting.key.people.recovery_wait_ms, nothing else) and writes, as step 6 of M2 does for his
#      agent, the mode row that lets that seat's reversible work go with no ask;
#   2. AT ONCE, each seat tells its own setting.set once at A's seats' door, proved by its key (`prove`, the door's line:
#      tools/m2/team_at_once_door.py), and is answered gate.sign_this_first: eight writes wait to be signed at once;
#   3. while all eight wait: each seat's own proof reads ONE frame, its key's to sign; the readout of its call with no
#      proof (on the seats' side and on the Owner's side) and with the next seat's proof reads nothing: no seat reads
#      another's pending signing request;
#   4. AT ONCE, the eight seats' programs tell their calls again (`--as <key> call ... --call <its name>`): each signs
#      its own frame and its call lands done, the receipt naming its seat; nothing waits for any call afterwards;
#   5. AT ONCE, each seat finishes its row as a landing through the lane does (lane_land of tools/m2/lane.sh: "landed at
#      <commit> from <branch>"), and the door's read of the table (lane_read_table) reads ten rows: eight landed, each
#      with the commit its seat's landing read, two open.
TAO_KEY=people.recovery_wait_ms
TAO_POWERS='["setting.set","setting.key.people.recovery_wait_ms"]'
TAO_GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":null,"powers":@POWERS@,"reach":"Vault","kind":"Ordinary","line_maxima":{},"widens":null}'
TAO_SIGN=gate.sign_this_first
# the Owner's mode row for one seat, as step 6 of M2 writes it for his agent: its reversible work goes with no ask
TAO_MODE_ROW='{"Put":{"id":"@ID@","about":{"Class":"checkin.class.reversible_work"},"at":"Vault","whom":{"Person":"@AGENT@"},"mode":"NeverAsk","author":{"PolicyHolder":"@OWNER@"}}}'
TAO_DOOR=${M2_TEAM_DOOR_CLIENT:-$(dirname "${BASH_SOURCE[0]}")/team_at_once_door.py}

tao_set() { printf '{"key":"%s","place":"Vault","value":{"Int":%s}}' "$TAO_KEY" "$((86400000 + $1 * 1000))"; }
tao_name() { printf 'team-sign-%s-%s' "$1" "$(basename "$T")"; }
tao_person() { sed -n 's/^person=//p' "$FA/lead-seat-$1.made"; }
# tao_prove <n> <call>: seat-n's key's proof over the challenge A's seats' door gives for <call> now (one JSON line)
tao_prove() { attached "seat-$1" && lead_a prove "$2"; }
# tao_line <socket> <method> <params> <out>: one line at that door
tao_line() { python3 -I "$TAO_DOOR" "$1" "$2" "$3" > "$4" 2> "$4.err"; }
# tao_get <file> <python expression over a, the answer line>
tao_get() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))
r = eval(sys.argv[2], {"a": a})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

tao_give() {
  local n
  for n in $(seq 1 "$SEATS"); do
    ask "grant.give of setting.set over $TAO_KEY to seat-$n on A" "$T/tao.give.$n" oa call grant.give "$(fill "$TAO_GIVE" PERSON "$(tao_person "$n")" POWERS "$TAO_POWERS")" || return 1
    [ "$(jget "$T/tao.give.$n" answer)" = done ] || { WHY="grant.give of setting.set over $TAO_KEY to seat-$n did not answer done: $(first "$T/tao.give.$n")"; return 1; }
    ask "checkin.write_mode_row on A (seat-$n's reversible work goes with no ask)" "$T/tao.mode.$n" oa call checkin.write_mode_row \
      "$(fill "$TAO_MODE_ROW" ID "01$(python3 -I -c 'import secrets; print(secrets.token_hex(32))')" AGENT "$(tao_person "$n")" OWNER "$OWNER")" || return 1
    [ "$(jget "$T/tao.mode.$n" answer)" = done ] || { WHY="checkin.write_mode_row for seat-$n did not answer done: $(first "$T/tao.mode.$n")"; return 1; }
  done
}

# tao_tell <n> [<round>]: seat-n tells its setting.set once, proved by its key, at A's seats' door; its record: "ok" when
# answered gate.sign_this_first, "held <ask>" when held for the Owner's yes (an agent's change of a vault Setting: the
# check-in asks a person), else "red <why>"
tao_tell() {
  local n=$1 name proof out=$T/tao.tell.$1.${2:-1} ask
  name=$(tao_name "$n")
  proof=$(tao_prove "$n" "$name" 2> "$out.prove.err") && [ -n "$proof" ] || { echo "red seat-$n's proof for its call: $(first "$out.prove.err")"; return; }
  tao_line "$SEAT_A" call "{\"verb\":\"setting.set\",\"as\":$proof,\"call\":\"$name\",\"args\":$(tao_set "$n")}" "$out" \
    || { echo "red seat-$n's setting.set gave no answer line: $(first "$out.err")"; return; }
  [ "$(tao_get "$out" 'a["error"]["data"]["word"]')" = "$TAO_SIGN" ] && { echo ok; return; }
  if [ "$(tao_get "$out" 'a["result"]["answer"]')" = held ] && [ "${2:-1}" = 1 ]; then
    echo "held $(tao_get "$out" 'a["result"]["held"]')"; return
  fi
  echo "red seat-$n's setting.set (telling ${2:-1}) was not answered $TAO_SIGN: $(tao_get "$out" '[a["error"]["data"].get("word"), a["error"]["message"][:300]] if "error" in a else a["result"]["answer"]' || first "$out")"
}
# tao_tell_again <n>: the same call told again once the Owner said yes to its hold
tao_tell_again() { tao_tell "$1" 2; }

# tao_yes: each held call's ask answered yes by the Owner (ApproveOnce, ConfirmByHand), as the guard of M1 is answered
tao_yes() {
  local n id effect
  ask "checkin.open_asks on A" "$T/tao.asks" oa call checkin.open_asks null || return 1
  for n in $(seq 1 "$SEATS"); do
    # the one open ask whose asker is seat-n (its one held call)
    read -r id effect < <(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
mine = [a for a in d if a["asker"] == sys.argv[2]]
if len(mine) == 1: print(mine[0]["ask"], mine[0]["effect"])' "$T/tao.asks" "$(tao_person "$n")" 2>/dev/null)
    [ -n "${effect:-}" ] || { WHY="checkin.open_asks on A does not show one ask of seat-$n (its held setting.set, held $(sed -n 's/^held //p' "$T/tao.tao_tell.res.$n" | cut -c1-12)): $(first "$T/tao.asks")"; return 1; }
    ask "checkin.answer of seat-$n's ask on A" "$T/tao.yes.$n" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
    [ "$(jget "$T/tao.yes.$n" answer)" = done ] || { WHY="checkin.answer on A did not take the Owner's yes to seat-$n's ask ${id:0:12}: $(first "$T/tao.yes.$n")"; return 1; }
  done
}

# tao_frames <out> <socket> <call> [<proof>]: the number of frames the readout gives; nothing when it does not read
tao_frames() {
  local params="{\"call\":\"$3\"}"
  [ -z "${4:-}" ] || params="{\"call\":\"$3\",\"as\":$4}"
  tao_line "$2" acts_to_sign "$params" "$1" && tao_get "$1" 'len(a["result"]["acts"])'
}

tao_readouts() {
  local n m name own got proof signer key
  for n in $(seq 1 "$SEATS"); do
    m=$(( n % SEATS + 1 )); name=$(tao_name "$n")
    got=$(tao_frames "$T/tao.none.$n" "$SEAT_A" "$name")
    [ "$got" = 0 ] || { WHY="the readout of seat-$n's waiting call with no proof at A's seats' door gave '${got:-no answer}', not nothing: $(first "$T/tao.none.$n" "$T/tao.none.$n.err")"; return 1; }
    got=$(tao_frames "$T/tao.owner.$n" "$DOOR_A" "$name")
    [ "$got" = 0 ] || { WHY="the readout of seat-$n's waiting call with no proof at A's Owner's side gave '${got:-no answer}', not nothing: $(first "$T/tao.owner.$n" "$T/tao.owner.$n.err")"; return 1; }
    proof=$(tao_prove "$m" "$name" 2> "$T/tao.other.$n.prove.err") && [ -n "$proof" ] || { WHY="seat-$m's proof over seat-$n's call: $(first "$T/tao.other.$n.prove.err")"; return 1; }
    got=$(tao_frames "$T/tao.other.$n" "$SEAT_A" "$name" "$proof")
    [ "$got" = 0 ] || { WHY="seat-$m READ seat-$n's pending signing request with its own proof: '${got:-no answer}' frames: $(first "$T/tao.other.$n" "$T/tao.other.$n.err")"; return 1; }
    own=$(tao_prove "$n" "$name" 2> "$T/tao.own.$n.prove.err") && [ -n "$own" ] || { WHY="seat-$n's proof over its own call: $(first "$T/tao.own.$n.prove.err")"; return 1; }
    got=$(tao_frames "$T/tao.own.$n" "$SEAT_A" "$name" "$own")
    [ "$got" = 1 ] || { WHY="seat-$n's own proof read '${got:-no answer}' frames of its waiting call, not one, while the $SEATS writes wait at once: $(first "$T/tao.own.$n" "$T/tao.own.$n.err")"; return 1; }
    signer=$(tao_get "$T/tao.own.$n" 'a["result"]["acts"][0]["signer"]')
    key=$(python3 -I -c 'import json, sys; k = json.loads(sys.argv[1])["key"]; print(k if isinstance(k, str) else json.dumps(k))' "$own")
    [ -n "$signer" ] && [ "$signer" = "$key" ] || { WHY="the frame seat-$n's proof read is not its key's to sign: its signer ${signer:0:120}, the seat's key ${key:0:120}"; return 1; }
  done
}

# tao_sign <n>: seat-n's program tells its call again: it signs its own frame and the call lands; "ok" or "red <why>"
tao_sign() {
  local n=$1 out=$T/tao.sign.$1
  attached "seat-$n" || { echo "red $WHY"; return; }
  lead_a call setting.set "$(tao_set "$n")" --call "$(tao_name "$n")" > "$out" 2> "$out.err" \
    || { echo "red seat-$n's program did not land its call: $(first "$out.err" "$out")"; return; }
  grep -q 'signed' "$out.err" || { echo "red seat-$n's program signed nothing for its call: $(first "$out.err" "$out")"; return; }
  [ "$(jget "$out" answer)" = done ] || { echo "red seat-$n's call did not answer done: $(first "$out")"; return; }
  [ "$(actor "$out")" = "$LEAD" ] || { echo "red seat-$n's call's receipt names $(actor "$out"), not seat-$n: $(first "$out")"; return; }
  echo ok
}

# tao_finish <n>: seat-n finishes its row as lane_land does once it landed; "ok" or "red <why>"
tao_finish() {
  local n=$1 row task commit out=$T/tao.finish.$1
  attached "seat-$n" || { echo "red $WHY"; return; }
  row=$(row_of "$n"); task=$(task_of "$row"); commit=$(field "$T/s.$n.log.landing" 'd["commit"]')
  [[ "$commit" =~ ^[0-9a-f]{40}$ ]] || { echo "red seat-$n's landing names no commit: $(first "$T/s.$n.log.landing")"; return; }
  lead_a call tasks.finish --place "$TABLE" "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "attempt": None, "result": sys.argv[2], "behind": None, "judged": None}))' "$task" "landed at $commit from row/seat-$n")" > "$out" 2> "$out.err" \
    || { echo "red seat-$n's tasks.finish of $row was refused: $(first "$out.err" "$out")"; return; }
  echo ok
}

# tao_at_once <function> <what>: the function for each seat at once; red names the first seat that was not ok
tao_at_once() {
  local n pids=() reds
  for n in $(seq 1 "$SEATS"); do ( "$1" "$n" > "$T/tao.$1.res.$n" 2>&1 ) & pids+=($!); done
  wait "${pids[@]}"
  reds=$(for n in $(seq 1 "$SEATS"); do grep -qx ok "$T/tao.$1.res.$n" 2>/dev/null || { cut -c5- "$T/tao.$1.res.$n" 2>/dev/null | head -1; [ -s "$T/tao.$1.res.$n" ] || echo "seat-$n gave no result"; }; done)
  [ -z "$reds" ] || { WHY="$2: $(head -2 <<< "$reds" | tr '\n' ' ')"; return 1; }
}

tao_table() {
  local out=$T/tao.table.json
  tao_at_once tao_finish "the rows finished as landed" || return 1
  lane_read_table "$out" || return 1
  python3 -I - "$out" "$T" "$SEATS" "$ROWS" > "$T/tao.table.why" 2>&1 <<'PY' || { WHY="the table after the last landing: $(first "$T/tao.table.why")"; return 1; }
import json, sys
rows, t, seats, n = json.load(open(sys.argv[1])), sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
def landing(k):
    d = json.load(open(f"{t}/s.{k}.log.landing")); return d.get("output", d)["commit"]
ids = sorted(r["id"] for r in rows)
assert ids == ["t%02d" % k for k in range(1, n + 1)], f"it reads the rows {ids}, not the {n} rows once each"
for k in range(1, n + 1):
    r = next(r for r in rows if r["id"] == "t%02d" % k)
    if k <= seats:
        assert r["state"] == "landed" and r["landed_commit"] == landing(k), f"t{k:02d} reads {r['state']} at '{r['landed_commit']}', not landed at seat-{k}'s commit {landing(k)}"
    else:
        assert r["state"] == "open" and not r["landed_commit"], f"t{k:02d}, a row no seat took, reads {r['state']} at '{r['landed_commit']}'"
PY
}

team_more() {
  tao_give || return 1
  if ! tao_at_once tao_tell "the $SEATS writes told at once"; then
    # held for the Owner's yes, each of them: he says yes to each, and the eight tell their calls again at once
    local n
    for n in $(seq 1 "$SEATS"); do grep -q '^held ' "$T/tao.tao_tell.res.$n" || return 1; done
    tao_yes || return 1
    passed "at once, the $SEATS seats' setting.set were each held for the Owner's yes (class $(python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); print(sorted({a["class"] for a in d}))' "$T/tao.asks" 2>/dev/null)), and he said yes to each"
    tao_at_once tao_tell_again "the $SEATS writes told again at once after the Owner's yes" || return 1
  fi
  tao_readouts || return 1
  passed "at once, $SEATS seats' writes (setting.set, each its own key's to sign) wait to be signed: each seat's own proof reads its one frame; no proof (either side) and the next seat's proof read nothing"
  tao_at_once tao_sign "the $SEATS waiting writes signed at once" || return 1
  local n got proof
  for n in $(seq 1 "$SEATS"); do
    proof=$(tao_prove "$n" "$(tao_name "$n")" 2> "$T/tao.after.$n.prove.err") && [ -n "$proof" ] || { WHY="seat-$n's proof over its landed call: $(first "$T/tao.after.$n.prove.err")"; return 1; }
    got=$(tao_frames "$T/tao.after.$n" "$SEAT_A" "$(tao_name "$n")" "$proof")
    [ "$got" = 0 ] || { WHY="after seat-$n's call landed, its own proof still reads '${got:-no answer}' frames waiting: $(first "$T/tao.after.$n" "$T/tao.after.$n.err")"; return 1; }
  done
  passed "at once, the $SEATS seats' programs each signed its own frame and landed its call done as itself; nothing waits for any call after"
  tao_table || return 1
  passed "after the last landing the table reads $ROWS rows: $SEATS landed, each with its seat's commit, $((ROWS - SEATS)) open"
  echo "team_at_once_more: $SEATS writes waited to be signed at once and each seat read only its own frame (no proof on either side and the next seat's proof read nothing), then all $SEATS signed at once and landed as their seats; the table read $ROWS rows, $SEATS landed with their commits, $((ROWS - SEATS)) open"
}
