#!/usr/bin/env bash
# upgrade_resume.sh: AN UPGRADE OF A STANDING VAULT CUT BETWEEN ITS TWO HOSTS IS FINISHED BY RUNNING IT AGAIN (row
# upgrade-resume; M2-09 and M2-11 of the batch read of M2). Host A is the machine it runs on, B is M1_HOST_B (the
# environment, else m1.env). It makes its OWN vault with tools/m2/trial.sh (M2_VAULT=upgrade-resume: the units
# oneiron-upgrade-resume on A and B and oneiron-upgrade-resume-path on A; never the trial vault of ja-ocr or the lane's):
#   1. the vault is made on the OLDER program (the example oneiron_before_pages of hosts/home: the Dreamer as it was
#      declared before it paged, 0.4.0) with notes, talk, model, wire_chat and dreamer installed, and a marker note is
#      written on A and read on B;
#   2. B HELD BACK: a drop-in on B keeps B's unit on the old program; `trial.sh upgrade` to this tree's program must not
#      say green;
#   3. THE CUT: the drop-in gone, `trial.sh upgrade` is killed right after B's restart (M2_CUT_AFTER=b): B runs the new
#      program, which names dreamer as changed, and A the old;
#   4. `trial.sh upgrade` again ends green, and `trial.sh status` is green: both hosts on the new commit, no pack named
#      changed at either door, and the marker note written before the cut read on both;
#   5. tools/m2/pack_upgrade.sh stays green, and the booked tools/m2/upgrade_stub.sh (copied unchanged) is green;
#   6. its own units are stopped (and its folders removed, unless M1_KEEP=1) at the end, green or red.
# With no M1_PROGRAM and M2_OLD_PROGRAM the two programs of this tree are built (as pack_upgrade.sh builds them). The
# commit recorded is M1_COMMIT, else the git commit of this clean tree, else the first ten hex of the program's sha256.
# One line: "upgrade_resume: green (...)" or "upgrade_resume: red (<the first answer not expected>)". Exit 0, 1, 2.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
m1_config
export M2_VAULT=upgrade-resume M2_VAULT_SAYS="The upgrade-resume check's own vault"
UNIT=oneiron-$M2_VAULT
REL=.local/share/oneiron/$M2_VAULT
DA=$HOME/$REL
DB=""
TRIAL=$HERE/trial.sh
T=$(mktemp -d /tmp/m2-upgrade-resume.XXXXXX)
WHY=""; NEW=${M1_PROGRAM:-}; OLD=${M2_OLD_PROGRAM:-}; NEWC=""; OLDC=""; NOTES=""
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
    # one unit at a time: a unit B does not have (the path) makes a systemctl of several stop none
    cmd="for u in $UNIT-path.service $UNIT.service; do systemctl --user stop \$u; systemctl --user disable \$u; systemctl --user reset-failed \$u; done >/dev/null 2>&1; rm -f \$HOME/.config/systemd/user/$UNIT.service \$HOME/.config/systemd/user/$UNIT-path.service; rm -rf \$HOME/.config/systemd/user/$UNIT.service.d; systemctl --user daemon-reload"
    [ "${M1_KEEP:-0}" = 1 ] || cmd="$cmd; rm -rf \$HOME/$REL \$HOME/$REL.seats \$HOME/$REL.lock"
    on "$side" "$cmd" > /dev/null 2>&1
  done
}
STOPPED=""
cleanup() {
  units_gone
  rm -rf "$T"
}
trap cleanup EXIT

build() {
  [ -z "$NEW" ] || [ -z "$OLD" ] || return 0
  local pkg="" bin="" target=${CARGO_TARGET_DIR:-target}
  case "$target" in /*) ;; *) target=$ROOT/$target ;; esac
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" --bin "$bin" --example oneiron_before_pages ) > "$T/build.log" 2>&1 \
    || { WHY="the programs of this tree do not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  [ -n "$NEW" ] || NEW=$target/debug/$bin
  [ -n "$OLD" ] || OLD=$target/debug/examples/oneiron_before_pages
  [ -x "$NEW" ] && [ -x "$OLD" ] || { WHY="the build left no program $NEW or $OLD"; return 1; }
}
commits() {
  NEWC=${M1_COMMIT:-}
  if [ -z "$NEWC" ] && NEWC=$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null); then
    [ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no 2>/dev/null)" ] || NEWC=""
  fi
  [ -n "$NEWC" ] || NEWC=$(sha "$NEW" | cut -c1-10)
  OLDC=$(sha "$OLD" | cut -c1-10)
}
# trial <out> <env words...>: trial.sh, for this check's own vault, with those words in its environment; its exit in RC
RC=0
trial() { local out=$1; shift; ( env "$@" timeout 900 bash "$TRIAL" "${TRIAL_VERB:-upgrade}" ) > "$out" 2> "$out.err"; RC=$?; }
green_in() { grep -q '^trial vault green' "$1"; }
last_of() { grep -E '^trial vault (green|red)' "$1" | tail -1 | cut -c1-400; }

check() {
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  local home; home=$("${M1_SSH[@]}" "$M1_HOST_B" 'echo $HOME' 2> "$T/ssh.err") && [ -n "$home" ] || { WHY="ssh to $M1_HOST_B failed: $(first "$T/ssh.err")"; return 1; }
  DB=$home/$REL
  units_gone   # what an earlier run of this check left
  build && commits || return 1
  local newsha oldsha; newsha=$(sha "$NEW"); oldsha=$(sha "$OLD")
  [ "$newsha" != "$oldsha" ] || { WHY="the old program and the new are one file (sha256 ${newsha:0:12})"; return 1; }
  # ---- 1. the vault, on the old program
  TRIAL_VERB=start trial "$T/start" M2_PROGRAM="$OLD" M1_COMMIT="$OLDC"
  green_in "$T/start" || { WHY="trial.sh start of the check's own vault on the old program: $(last_of "$T/start") $(first "$T/start.err")"; return 1; }
  local p
  for p in notes talk model wire_chat dreamer; do
    ask "\`install $p\` at A's door (old program)" "$T/install.$p" oa install "$p" || return 1
    sleep "${M1_TURN_SECS:-2}"
  done
  PLACE=$(oa id 2> "$T/id.err" | head -1); [ -n "$PLACE" ] || { WHY="\`id\` on A drew no place: $(first "$T/id.err")"; return 1; }
  local word="quince$RANDOM$$"
  oa call notes.create --place "$PLACE" "$(fill "$M1_NOTE" TITLE "Upgrade resume marker" TEXT "the marker $word was written before the cut")" > "$T/nc" 2> "$T/nc.err" \
    || { WHY="notes.create of the marker on A was refused: $(first "$T/nc.err" "$T/nc")"; return 1; }
  NOTE=$(unwrap < "$T/nc" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["note"]))' 2>/dev/null) || { WHY="notes.create on A answered no note: $(first "$T/nc")"; return 1; }
  printf '%s\n' "$PLACE" > "$DA/places"
  printf '%s\n%s\n%s\n%s\n' "$PLACE" "$NOTE" "$word" "$(date +%s)" > "$DA/marker"
  TB=$DB; found_on b "$word" "$NOTE" 90 || return 1
  ask "\`status\` on A (old program)" "$T/a.st0" oa status || return 1
  [ -z "$(python3 -I -c 'import json,sys; print(" ".join(c["pack"] for c in json.load(open(sys.argv[1])).get("packs_changed") or []))' "$T/a.st0")" ] \
    || { WHY="status on A under the old program names a pack as changed: $(first "$T/a.st0")"; return 1; }
  passed "the check's own vault stands on A and B ($M1_HOST_B) on the old program (dreamer 0.4.0, commit $OLDC), the marker note ${NOTE:1:12} written on A and read on B"
  sleep 1
  # ---- 2. B held back on the old program: no green
  local am; am=$(sed -n 's/^machine_a=//p' "$DA/made")
  on_b "cp $DB/bin/oneiron $DB/bin/oneiron.held && mkdir -p \$HOME/.config/systemd/user/$UNIT.service.d && printf '[Service]\nExecStart=\nExecStart=$DB/bin/oneiron.held run $DB/data $DB/keys --seats $DB.seats --peer $am=$DB/a.door\n' > \$HOME/.config/systemd/user/$UNIT.service.d/hold.conf && systemctl --user daemon-reload" 2> "$T/hold.err" \
    || { WHY="the drop-in that holds B on the old program was not written: $(first "$T/hold.err")"; return 1; }
  trial "$T/held" M2_PROGRAM="$NEW" M1_COMMIT="$NEWC" M2_B_CATCHUP_SECS=20
  ! green_in "$T/held" || { WHY="an upgrade whose B is held on the old program said green: $(last_of "$T/held")"; return 1; }
  passed "with B held on the old program the upgrade did not say green (exit $RC: $(last_of "$T/held" | cut -c1-200))"
  on_b "rm -rf \$HOME/.config/systemd/user/$UNIT.service.d && systemctl --user daemon-reload" 2> "$T/hold.err" \
    || { WHY="the drop-in on B was not removed: $(first "$T/hold.err")"; return 1; }
  # ---- 3. the cut right after B's restart
  trial "$T/cut" M2_PROGRAM="$NEW" M1_COMMIT="$NEWC" M2_CUT_AFTER=b
  [ "$RC" = 137 ] || { WHY="the upgrade with M2_CUT_AFTER=b was not killed after B's restart (exit $RC): $(last_of "$T/cut") $(first "$T/cut.err")"; return 1; }
  local i ra rb bc=""
  for i in $(seq 1 60); do ob status > "$T/b.cut" 2> /dev/null && break; sleep 0.5; done
  ra=$(runs a); rb=$(runs b)
  [ "$rb" = "$newsha" ] && [ "$ra" = "$oldsha" ] \
    || { WHY="after the cut B does not run the new program and A the old (A ${ra:0:12}, B ${rb:0:12}; new ${newsha:0:12}, old ${oldsha:0:12})"; return 1; }
  bc=$(python3 -I -c 'import json,sys; print(" ".join(c["pack"] for c in json.load(open(sys.argv[1])).get("packs_changed") or []))' "$T/b.cut" 2>/dev/null)
  passed "the upgrade was killed right after B's restart: B runs the new program (it names '${bc:-nothing}' as changed) and A the old"
  # ---- 4. upgrade again: green; status: green
  trial "$T/resume" M2_PROGRAM="$NEW" M1_COMMIT="$NEWC"
  green_in "$T/resume" || { WHY="the upgrade run again after the cut did not end green: $(last_of "$T/resume") $(first "$T/resume.err")"; return 1; }
  passed "the upgrade run again ended green: $(last_of "$T/resume" | cut -c1-260)"
  TRIAL_VERB=status trial "$T/status" M1_COMMIT="$NEWC"
  green_in "$T/status" || { WHY="trial.sh status after the resumed upgrade: $(last_of "$T/status")"; return 1; }
  local side
  for side in a b; do
    if [ "$side" = a ]; then oa status > "$T/$side.end" 2>&1; else ob status > "$T/$side.end" 2>&1; fi
    [ -z "$(python3 -I -c 'import json,sys; print(" ".join(c["pack"] for c in json.load(open(sys.argv[1])).get("packs_changed") or []))' "$T/$side.end" 2>&1)" ] \
      || { WHY="after the resumed upgrade ${side^^}'s door names a pack as changed: $(first "$T/$side.end")"; return 1; }
    [ "$(runs "$side")" = "$newsha" ] || { WHY="after the resumed upgrade the unit on ${side^^} does not run the new program"; return 1; }
  done
  passed "status green: both hosts on the new commit $NEWC (sha256 ${newsha:0:12}), no pack named changed at either door, the marker note written before the cut read on both"
  # ---- 5. pack_upgrade.sh and the booked stub
  env -u M2_VAULT -u M2_VAULT_SAYS M1_PROGRAM="$NEW" M2_OLD_PROGRAM="$OLD" timeout 1200 bash "$HERE/pack_upgrade.sh" > "$T/pack" 2>&1
  grep -q '^pack upgrade: green' "$T/pack" || { WHY="tools/m2/pack_upgrade.sh: $(grep '^pack upgrade:' "$T/pack" | cut -c1-300)"; return 1; }
  passed "tools/m2/pack_upgrade.sh stays green"
  env -u CARGO_TARGET_DIR -u M2_VAULT -u M2_VAULT_SAYS timeout 600 bash "$HERE/upgrade_stub.sh" > "$T/stub" 2>&1
  grep -q '^upgrade stub: green' "$T/stub" || { WHY="the booked tools/m2/upgrade_stub.sh: $(tail -1 "$T/stub" | cut -c1-300)"; return 1; }
  passed "the booked upgrade_stub.sh is green (build, b-side, partial)"
}

ends() {
  units_gone
  local side s
  for side in a b; do
    [ "$side" = a ] || [ -n "$DB" ] || continue
    s=$(on "$side" "systemctl --user is-active $UNIT.service $UNIT-path.service" 2>/dev/null | tr '\n' ' ')
    case "$s" in *" active"*|active*) WHY="${WHY:+$WHY; }the check's own units on ${side^^} are not stopped: $s"; return 1 ;; esac
  done
  STOPPED="its own units stopped on A and B"
}
if check; then ok=1; else ok=0; fi
ends || ok=0
if [ "$ok" = 1 ]; then echo "upgrade_resume: green (an upgrade killed right after B's restart, run again, ended green with both hosts on the new commit $NEWC and the marker note written before the cut read on both; with B held back it did not say green; pack_upgrade.sh and the booked upgrade_stub.sh green; $STOPPED)"; exit 0
else echo "upgrade_resume: red (${WHY:-no answer})"; exit 1; fi
