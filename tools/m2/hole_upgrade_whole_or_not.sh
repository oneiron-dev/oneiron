#!/usr/bin/env bash
# hole_upgrade_whole_or_not.sh: A REFUSED UPGRADE LEAVES A STANDING VAULT'S OLD PROGRAM RUNNING AND ITS PACKS IN FORCE (row
# hole-upgrade-whole-or-not; ja-ocr's hole of 15:45 on 7 Dec: the trial vault's upgrade of 14:24 put a program whose talk
# declaration had changed under an unraised version 0.3.0 in the vault's place, the Owner's accept was refused
# pack.version_not_newer, and talk.read.room was refused gate.not_available_here from then on). Host A is the machine it runs
# on, B is M1_HOST_B (the environment, else m1.env). Its OWN vault, made and upgraded by tools/m2/trial.sh (M2_VAULT=
# hole-upgrade-whole-or-not: the units oneiron-hole-upgrade-whole-or-not on A and B and its -path on A; never the trial vault
# of ja-ocr or the lane's):
#   1. the vault stands on this tree's `oneiron`, notes and talk installed, the kinds plan, decision and result registered, a
#      room with one turn kept by the hook lines as the Owner (hook start, hook end), its place and room listed beside the
#      vault for trial.sh's read back, and a marker note;
#   2. before: talk.read.room on A and on B gives the room's turns, and `hook start` in the room answers on A and on B (exit
#      0, nothing on its standard error);
#   3. NOT RAISED: `trial.sh upgrade` to the example oneiron_talk_unraised of hosts/home -- THE CHEAPEST HONEST PROGRAM WHOSE
#      TALK DECLARATION DIFFERS: this tree's program, talk's declaration with one more receipt word (talk.whole_or_not) and
#      its version left at the linked one, talk's own body under the changed pin (the module talk_changed beside the examples) -- ends
#      with exit 1 and the line "trial vault red: refused pack.version_not_newer: ..."; then both units run this tree's
#      program again, no pack is named changed at either door, talk.read.room on A and on B gives every turn it gave before,
#      and `hook start` answers on A and on B as before;
#   4. THE STATE THE UPGRADE OF 14:24 LEFT, made by hand (what trial.sh did before this row): the not-raised program in the
#      vault's place on both machines, talk named changed at A's door, talk.read.room refused gate.not_available_here;
#   5. RAISED, from that state: `trial.sh upgrade` to the example oneiron_talk_raised (the same change, talk's version one
#      patch up) ends green and names talk accepted; both units run it, no pack is named changed at either door, and
#      talk.read.room and `hook start` answer on A and on B under the new declaration, every turn of before still read;
#   6. its own units are stopped and its folders removed (unless M1_KEEP=1) at the end, green or red.
# With no M1_PROGRAM, M2_UNRAISED_PROGRAM and M2_RAISED_PROGRAM the three programs of this tree are built:
#   cargo build -p host-node && cargo build -p host-home --bin oneiron --example oneiron_talk_unraised --example oneiron_talk_raised
# One line: "hole_upgrade_whole_or_not: green (...)" or "hole_upgrade_whole_or_not: red (<the first answer not expected>)".
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
m1_config
export M2_VAULT=hole-upgrade-whole-or-not M2_VAULT_SAYS="The hole-upgrade-whole-or-not check's own vault"
UNIT=oneiron-$M2_VAULT
REL=.local/share/oneiron/$M2_VAULT
DA=$HOME/$REL
DB=""
TRIAL=$HERE/trial.sh
T=$(mktemp -d /tmp/m2-whole-or-not.XXXXXX)
WHY=""; BASE=${M1_PROGRAM:-}; UNRAISED=${M2_UNRAISED_PROGRAM:-}; RAISED=${M2_RAISED_PROGRAM:-}
PLACE=""; ROOM=""; TURNS=""; SAID=""
M2_KIND='{"kind":"@KIND@","name":"@NAME@","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
oa() { ( cd "$T" && ONEIRON_DOOR=$DA/keys/door timeout "${M1_CALL_SECS:-60}" "$DA/bin/oneiron" "$@" ); }
ob() { local q; q=$(printf '%q ' "$@"); on_b "cd $DB && ONEIRON_DOOR=$DB/keys/door timeout ${M1_CALL_SECS:-60} $DB/bin/oneiron $q"; }
on() { if [ "$1" = a ]; then bash -c "$2"; else on_b "$2"; fi; }
runs() { on "$1" "p=\$(systemctl --user show -p MainPID --value $UNIT) && [ \"\$p\" -gt 0 ] && sha256sum /proc/\$p/exe | cut -c1-64" 2>/dev/null; }
sha() { sha256sum "$1" | cut -c1-64; }

# units_gone: the check's own units stopped and disabled on both machines, their files and (unless M1_KEEP=1) its folders gone
units_gone() {
  local side cmd
  for side in a b; do
    [ "$side" = a ] || [ -n "$DB" ] || continue
    cmd="for u in $UNIT-path.service $UNIT.service; do systemctl --user stop \$u; systemctl --user disable \$u; systemctl --user reset-failed \$u; done >/dev/null 2>&1; rm -f \$HOME/.config/systemd/user/$UNIT.service \$HOME/.config/systemd/user/$UNIT-path.service; systemctl --user daemon-reload"
    [ "${M1_KEEP:-0}" = 1 ] || cmd="$cmd; rm -rf \$HOME/$REL \$HOME/$REL.seats \$HOME/$REL.lock"
    on "$side" "$cmd" > /dev/null 2>&1
  done
}
trap 'units_gone; rm -rf "$T"' EXIT

build() {
  [ -z "$BASE" ] || [ -z "$UNRAISED" ] || [ -z "$RAISED" ] || return 0
  local target=${CARGO_TARGET_DIR:-target}
  case "$target" in /*) ;; *) target=$ROOT/$target ;; esac
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node \
      && cargo build -q -p host-home --bin oneiron --example oneiron_talk_unraised --example oneiron_talk_raised ) > "$T/build.log" 2>&1 \
    || { WHY="the programs of this tree do not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  [ -n "$BASE" ] || BASE=$target/debug/oneiron
  [ -n "$UNRAISED" ] || UNRAISED=$target/debug/examples/oneiron_talk_unraised
  [ -n "$RAISED" ] || RAISED=$target/debug/examples/oneiron_talk_raised
  [ -x "$BASE" ] && [ -x "$UNRAISED" ] && [ -x "$RAISED" ] || { WHY="the build left no program $BASE, $UNRAISED or $RAISED"; return 1; }
  # each program is copied once into this run's folder: a later build in the same target folder changes nothing here
  cp "$BASE" "$T/base" && cp "$UNRAISED" "$T/unraised" && cp "$RAISED" "$T/raised" || { WHY="the programs were not copied for this run"; return 1; }
  BASE=$T/base; UNRAISED=$T/unraised; RAISED=$T/raised
}
# trial <out> <verb> <env words...>: trial.sh for this check's own vault; its exit in RC
RC=0
trial() { local out=$1 verb=$2; shift 2; ( env "$@" timeout 900 bash "$TRIAL" "$verb" ) > "$out" 2> "$out.err"; RC=$?; }
last_of() { grep -E '^trial vault (green|red)' "$1" | tail -1 | cut -c1-500; }

# turns_on <a|b> <out>: the ids of the room's turns as talk.read.room gives them to the Owner on that machine, one a line,
# sorted (the page is the room's whole: a new vault's room holds a handful)
turns_on() {
  local args="{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}"
  if [ "$1" = a ]; then oa call talk.read.room --place "$PLACE" "$args"; else ob --as "$DB/ann" call talk.read.room --place "$PLACE" "$args"; fi > "$2.page" 2> "$2.err" \
    || { WHY="talk.read.room on ${1^^} was refused: $(first "$2.err" "$2.page")"; return 1; }
  unwrap < "$2.page" | python3 -I -c 'import json, sys; [print(t["turn"]) for t in json.load(sys.stdin)["turns"]]' 2> "$2.err" | sort > "$2" \
    && [ -s "$2" ] || { WHY="talk.read.room on ${1^^} gave no turn of the room: $(first "$2.page" "$2.err")"; return 1; }
}
# start_on <a|b> <out> <words>: `hook start` in the room as the Owner on that machine: exit 0 and nothing on its standard
# error (a read it could not make, the room's turns among them, is said there)
start_on() {
  local rc
  if [ "$1" = a ]; then oa hook start --query "$3" --place "$PLACE" --room "$ROOM"; else ob --as "$DB/ann" hook start --query "$3" --place "$PLACE" --room "$ROOM"; fi > "$2" 2> "$2.err"
  rc=$?
  [ "$rc" = 0 ] || { WHY="hook start on ${1^^} gave exit $rc: $(first "$2.err" "$2")"; return 1; }
  ! grep -q . "$2.err" || { WHY="hook start on ${1^^} said on its standard error: $(first "$2.err")"; return 1; }
}
# answers <what> <sha>: both units run that program, no pack is named changed at either door, talk.read.room on A and on B
# gives every turn read before (TURNS), and `hook start` answers on both; SAID: what it found
answers() {
  local what=$1 want=$2 side st i
  for side in a b; do
    st=$(runs "$side")
    [ "$st" = "$want" ] || { WHY="$what: the unit on ${side^^} does not run the program it should (sha256 ${want:0:12}): it runs ${st:0:12}"; return 1; }
    for i in $(seq 1 30); do
      if [ "$side" = a ]; then oa status; else ob status; fi > "$T/$side.st" 2> "$T/$side.st.err" && break
      sleep 1
    done
    st=$(python3 -I -c 'import json,sys; print(" ".join(c["pack"] for c in json.load(open(sys.argv[1])).get("packs_changed") or []))' "$T/$side.st" 2>&1)
    [ -z "$st" ] || { WHY="$what: ${side^^}'s door names $st as changed: $(first "$T/$side.st")"; return 1; }
    # B reads the room as A wrote it: its copy may come a little later
    for i in $(seq 1 45); do turns_on "$side" "$T/$side.turns" && [ -z "$(comm -23 "$TURNS" "$T/$side.turns")" ] && break; sleep 2; done
    turns_on "$side" "$T/$side.turns" || { WHY="$what: $WHY"; return 1; }
    [ -z "$(comm -23 "$TURNS" "$T/$side.turns")" ] || { WHY="$what: talk.read.room on ${side^^} no longer gives the turn(s) $(comm -23 "$TURNS" "$T/$side.turns" | tr '\n' ' ')"; return 1; }
    start_on "$side" "$T/$side.start" "$what: the vertical scans of the order" || { WHY="$what: $WHY"; return 1; }
  done
  SAID="both units on sha256 ${want:0:12}, no pack changed at either door, talk.read.room gives the $(wc -l < "$TURNS") turn(s) of before on A and on B, hook start answers on both"
}

check() {
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  local home; home=$("${M1_SSH[@]}" "$M1_HOST_B" 'echo $HOME' 2> "$T/ssh.err") && [ -n "$home" ] || { WHY="ssh to $M1_HOST_B failed: $(first "$T/ssh.err")"; return 1; }
  DB=$home/$REL
  units_gone   # what an earlier run of this check left
  build || return 1
  local basesha unraisedsha raisedsha basec
  basesha=$(sha "$BASE"); unraisedsha=$(sha "$UNRAISED"); raisedsha=$(sha "$RAISED")
  [ "$basesha" != "$unraisedsha" ] && [ "$basesha" != "$raisedsha" ] && [ "$unraisedsha" != "$raisedsha" ] || { WHY="two of the three programs are one file"; return 1; }
  basec=$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null || echo "${basesha:0:10}")
  # ---- 1. the vault, on this tree's program
  trial "$T/start" start M2_PROGRAM="$BASE" M1_COMMIT="$basec"
  grep -q '^trial vault green' "$T/start" || { WHY="trial.sh start of the check's own vault: $(last_of "$T/start") $(first "$T/start.err")"; return 1; }
  local p k
  for p in notes talk; do
    ask "\`install $p\` at A's door" "$T/install.$p" oa install "$p" || return 1
    sleep "${M1_TURN_SECS:-2}"
  done
  PLACE=$(oa id 2> "$T/id.err" | head -1); [ -n "$PLACE" ] || { WHY="\`id\` on A drew no place: $(first "$T/id.err")"; return 1; }
  for k in plan decision result; do
    ask "notes.kind.register of the kind $k on A" "$T/kind.$k" oa call notes.kind.register --place "$PLACE" "$(fill "$M2_KIND" KIND "$k" NAME "${k^}")" || return 1
  done
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  start_on a "$T/k.start" "the first turn: the vertical scans of the order" || return 1
  printf 'asked: the vertical scans of the order\ndone and said: they are read\n' | ( cd "$T" && ONEIRON_DOOR=$DA/keys/door timeout 60 "$DA/bin/oneiron" hook end --place "$PLACE" --room "$ROOM" ) > "$T/k.end" 2> "$T/k.end.err" \
    || { WHY="hook end of the first turn on A: $(first "$T/k.end.err" "$T/k.end")"; return 1; }
  local word="medlar$RANDOM$$" nc note
  oa call notes.create --place "$PLACE" "$(fill "$M1_NOTE" TITLE "Whole or not marker" TEXT "the marker $word was written before the upgrades")" > "$T/nc" 2> "$T/nc.err" \
    || { WHY="notes.create of the marker on A was refused: $(first "$T/nc.err" "$T/nc")"; return 1; }
  note=$(unwrap < "$T/nc" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["note"]))' 2>/dev/null) || { WHY="notes.create on A answered no note: $(first "$T/nc")"; return 1; }
  printf '%s\n' "$PLACE" > "$DA/places"
  printf '%s %s\n' "$ROOM" "$PLACE" > "$DA/rooms"
  printf '%s\n%s\n%s\n%s\n' "$PLACE" "$note" "$word" "$(date +%s)" > "$DA/marker"
  TB=$DB; found_on b "$word" "$note" 90 || return 1
  # ---- 2. before
  turns_on a "$T/turns.before" || return 1
  TURNS=$T/turns.before
  answers "before the upgrades" "$basesha" || return 1
  passed "the check's own vault stands on A and B ($M1_HOST_B) on this tree's program (commit $basec): $SAID"
  # ---- 3. not raised: refused by name, the old program runs again, every pack answers as before
  sleep 1
  trial "$T/unraised.out" upgrade M2_PROGRAM="$UNRAISED" M1_COMMIT="unraised-${unraisedsha:0:10}"
  [ "$RC" = 1 ] || { WHY="the upgrade to a program whose talk declaration changed under an unraised version did not end with exit 1 (exit $RC): $(last_of "$T/unraised.out") $(first "$T/unraised.out.err")"; return 1; }
  local line; line=$(last_of "$T/unraised.out")
  [[ "$line" == "trial vault red: refused pack.version_not_newer: "* ]] || { WHY="the refused upgrade's line does not name the refusal first: $line $(first "$T/unraised.out.err")"; return 1; }
  [ "$(grep -cE '^trial vault (green|red)' "$T/unraised.out")" = 1 ] || { WHY="the refused upgrade printed more than one line of its end: $(first "$T/unraised.out")"; return 1; }
  answers "after the refused upgrade" "$basesha" || return 1
  passed "not raised (talk's declaration with one more receipt word, its version left): the upgrade ended exit 1, \"${line:0:120}...\"; then $SAID"
  # ---- 4. THE STATE THE UPGRADE OF 14:24 LEFT the trial vault in, made by hand in this vault (what an upgrade before this
  # row's mend did): the program whose talk declaration the Owner cannot take in the vault's place on both machines, talk
  # named changed at A's door and talk.read.room refused gate.not_available_here. The next upgrade must mend it.
  scp -q -o BatchMode=yes "$UNRAISED" "$M1_HOST_B:$DB/bin/oneiron.sim" 2> "$T/sim.err" && cp "$UNRAISED" "$DA/bin/oneiron.sim" 2>> "$T/sim.err" \
    || { WHY="the program of the state of 14:24 was not copied to its place: $(first "$T/sim.err")"; return 1; }
  local side i
  for side in b a; do
    on "$side" "cd \$HOME/$REL/bin && mv oneiron.sim oneiron && systemctl --user restart $UNIT" 2> "$T/sim.err" \
      || { WHY="the unit on ${side^^} was not restarted on the program of the state of 14:24: $(first "$T/sim.err")"; return 1; }
  done
  for i in $(seq 1 60); do oa status > "$T/sim.st" 2> /dev/null && break; sleep 0.5; done
  [ "$(runs a)" = "$unraisedsha" ] && [ "$(runs b)" = "$unraisedsha" ] || { WHY="the units do not both run the program of the state of 14:24"; return 1; }
  grep -q '"pack":"talk"' "$T/sim.st" || { WHY="in the state of 14:24 A's door does not name talk as changed: $(first "$T/sim.st")"; return 1; }
  oa call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" > "$T/sim.read" 2> "$T/sim.read.err" \
    && { WHY="in the state of 14:24 talk.read.room on A was not refused: $(first "$T/sim.read")"; return 1; }
  grep -q 'gate.not_available_here' "$T/sim.read.err" "$T/sim.read" || { WHY="in the state of 14:24 talk.read.room on A was refused otherwise than gate.not_available_here: $(first "$T/sim.read.err" "$T/sim.read")"; return 1; }
  passed "the state of 14:24 made by hand: both units on the program whose talk declaration the Owner cannot take, talk named changed at A's door, talk.read.room refused gate.not_available_here"
  # ---- 5. raised, from that state: the upgrade passes, both answer under the new declaration
  sleep 1
  trial "$T/raised.out" upgrade M2_PROGRAM="$RAISED" M1_COMMIT="raised-${raisedsha:0:10}"
  [ "$RC" = 0 ] && grep -q '^trial vault green' "$T/raised.out" || { WHY="the upgrade to the program with talk's version raised did not end green (exit $RC): $(last_of "$T/raised.out") $(first "$T/raised.out.err")"; return 1; }
  grep -q '^trial vault accepted: talk ' "$T/raised.out" || { WHY="the upgrade with talk's version raised did not say talk accepted: $(first "$T/raised.out")"; return 1; }
  answers "after the upgrade with talk's version raised" "$raisedsha" || return 1
  passed "raised, from the state of 14:24 ($(grep -m1 '^trial vault accepted: talk ' "$T/raised.out" | cut -c22-90)): the upgrade ended green; then $SAID"
}

ends() {
  units_gone
  local side s
  for side in a b; do
    [ "$side" = a ] || [ -n "$DB" ] || continue
    s=$(on "$side" "systemctl --user is-active $UNIT.service $UNIT-path.service" 2>/dev/null | tr '\n' ' ')
    case "$s" in *" active"*|active*) WHY="${WHY:+$WHY; }the check's own units on ${side^^} are not stopped: $s"; return 1 ;; esac
  done
}
if check; then ok=1; else ok=0; fi
ends || ok=0
if [ "$ok" = 1 ]; then echo "hole_upgrade_whole_or_not: green (in its own vault on A and B: an upgrade to a program whose talk declaration changed under an unraised version (the example oneiron_talk_unraised: one more receipt word) was refused pack.version_not_newer by name with exit 1, the old program ran again on both and talk.read.room and hook start answered as before; the state the upgrade of 14:24 left, made by hand, was mended by the next upgrade: with talk's version raised (oneiron_talk_raised) it passed and both answered under the new declaration; its own units stopped)"; exit 0
else echo "hole_upgrade_whole_or_not: red (${WHY:-no answer})"; exit 1; fi
