#!/usr/bin/env bash
# pack_refusal_true.sh: THE PACK REFUSAL NAMES AN ACCEPTANCE THAT WORKS ON THE BINARY THAT IS LINKED (row pack-refusal-true;
# M2-32 of the batch read of M2). Host A is the machine it runs on; it needs no second host and touches no trial vault.
#   [M1_PROGRAM=<oneiron of this tree>] [M2_OLD_PROGRAM=<oneiron of the build before>] bash tools/m2/pack_refusal_true.sh
# With neither named, both are built from this tree as tools/m2/pack_upgrade.sh builds them: the program oneiron of
# hosts/home (the Dreamer 0.5.0) and its example oneiron_before_pages (the Dreamer 0.4.0). It checks, in order:
# 1. the finding's booked check tools/m2/upgrade_rollback.sh, copied unchanged, says green: the old program makes the
#    vault, this tree's program takes the Dreamer 0.5.0 with the Owner's one accept-upgrade, the old program opens the
#    vault again, finds its note, and the act its refusal names, its own accept-upgrade of dreamer, answers done;
# 2. that refusal (the old program's dreamer.pass before its act) is true on that binary: it names the version in force
#    (0.5.0) as newer than the one linked (0.4.0), says the Owner's pack.accept_upgrade takes the linked declaration back,
#    and names the other way, a program that links 0.5.0 or newer;
# 3. after it, the old program's status names no pack as changed and its dreamer.pass is not refused as not available here;
# 4. this tree's program opens the same folders again: status names dreamer changed, the Owner's one accept-upgrade
#    answers done, status names no pack changed, and the note the old program wrote is found.
# One line: "pack_refusal_true: green (...)" or "pack_refusal_true: red (<the first answer not expected>)". Exit 0, 1, 2.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}; M2_OLD_PROGRAM=${M2_OLD_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
case "$M2_OLD_PROGRAM" in ""|/*) ;; *) M2_OLD_PROGRAM=$PWD/$M2_OLD_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-pack-refusal-true.XXXXXX)
V=""; PID=""; RUN=""; WHY=""
cleanup() {
  if [ -n "$PID" ]; then ONEIRON_DOOR=$V/k/door timeout 20 "$RUN" stop >/dev/null 2>&1; kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null; fi
  [ "${M1_KEEP:-0}" = 1 ] && { echo "kept: $T ${V}" >&2; return; }
  rm -rf "$T"; [ -n "$V" ] && rm -rf "$V"
}
trap cleanup EXIT
first() { cat "$@" 2>/dev/null | head -c 300 | tr '\n\t' '  '; }
answer() { python3 -I -c '
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: print("no answer"); sys.exit(0)
print(d.get("answer", "refused" if "error" in d else "no answer"))' "$1" 2>/dev/null; }
# changed <status file>: the packs a status names as changed, one per line
changed() { python3 -I -c 'import json, sys; [print(c.get("pack")) for c in json.load(open(sys.argv[1])).get("packs_changed") or []]' "$1" 2>/dev/null; }

build() {
  [ -z "$M1_PROGRAM" ] || [ -z "$M2_OLD_PROGRAM" ] || return 0
  local pkg="" bin="" target=${CARGO_TARGET_DIR:-$ROOT/target}
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" --bin "$bin" --example oneiron_before_pages ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  [ -n "$M1_PROGRAM" ] || M1_PROGRAM=$target/debug/$bin
  [ -n "$M2_OLD_PROGRAM" ] || M2_OLD_PROGRAM=$target/debug/examples/oneiron_before_pages
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
  [ -x "$M2_OLD_PROGRAM" ] || { WHY="the build left no old program $M2_OLD_PROGRAM"; return 1; }
}

# start <program>: the vault the booked check kept opens at $V/k/door
start() {
  RUN=$1
  ( cd "$V" && exec "$RUN" run "$V/v" "$V/k" ) >> "$T/run.log" 2>&1 & PID=$!
  local i
  for i in $(seq 1 160); do
    [ -S "$V/k/door" ] && ONEIRON_DOOR=$V/k/door timeout 10 "$RUN" status > "$T/status.now" 2>/dev/null && return 0
    kill -0 "$PID" 2>/dev/null || break
    sleep 0.25
  done
  WHY="\`$(basename "$RUN") run\` opened no door on the kept vault in 40 s: $(first "$T/run.log")"
  return 1
}
stop() {
  [ -n "$PID" ] || return 0
  ONEIRON_DOOR=$V/k/door timeout 20 "$RUN" stop >/dev/null 2>&1
  local i; for i in $(seq 1 80); do kill -0 "$PID" 2>/dev/null || break; sleep 0.25; done
  kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null; PID=""
}
call() { ( cd "$V" && ONEIRON_DOOR=$V/k/door timeout 60 "$RUN" "$@" ); }

check() {
  build || return 1
  # 1. the booked check, as booked, its folder kept for what follows
  ( cd "$ROOT" && M1_PROGRAM=$M1_PROGRAM M2_OLD_PROGRAM=$M2_OLD_PROGRAM timeout -k 10 600 bash "$HERE/upgrade_rollback.sh" --keep ) > "$T/booked.out" 2> "$T/booked.err"
  V=$(sed -n 's/^kept: //p' "$T/booked.err" | tail -1)
  grep -q '^upgrade rollback: green' "$T/booked.out" \
    || { WHY="the booked check tools/m2/upgrade_rollback.sh is not green: $(grep -m1 '^upgrade rollback:' "$T/booked.out" | cut -c1-600)"; return 1; }
  [ -n "$V" ] && [ -d "$V/v" ] || { WHY="the booked check kept no vault folder: $(first "$T/booked.err")"; return 1; }
  # 2. the refusal the old program gave at dreamer.pass, before its act
  local said; said=$(cat "$V/pass.err" "$V/pass" 2>/dev/null | head -c 2000 | tr '\n\t' '  ')
  case "$said" in
    *"in force in this vault at 0.5.0, newer than the declaration this program links (dreamer 0.4.0)"*"pack.accept_upgrade of dreamer takes the linked declaration back"*"a program that links dreamer 0.5.0 or newer serves the vault as it stands"*) ;;
    *) WHY="the old program's refusal at dreamer.pass does not name the version in force, the act that takes the linked declaration back and the newer program: '$said'"; return 1 ;;
  esac
  # 3. the old program, after its own act: nothing changed, the pass not refused as not here
  start "$M2_OLD_PROGRAM" || return 1
  [ -z "$(changed "$T/status.now")" ] || { WHY="the old program's status still names packs changed after its accept-upgrade: $(changed "$T/status.now" | tr '\n' ' ')"; return 1; }
  # the place of the note the booked check wrote (its receipt names it; `id` draws a new place at each call)
  local place; place=$(python3 -I -c 'import json, sys; print(json.dumps(json.load(open(sys.argv[1]))["receipt"]["place"], separators=(",", ":")))' "$V/note" 2>/dev/null)
  [ -n "$place" ] || { WHY="the booked check's notes.create answer names no place: $(first "$V/note")"; return 1; }
  call call dreamer.pass --place "$place" '{"rows":[]}' > "$T/pass.old" 2> "$T/pass.old.err"
  ! grep -q 'does not run here' "$T/pass.old" "$T/pass.old.err" \
    || { WHY="the old program's dreamer.pass is still refused after its accept-upgrade: $(first "$T/pass.old.err" "$T/pass.old")"; return 1; }
  stop
  # 4. this tree's program again: one act takes 0.5.0 once more and the note stays
  start "$M1_PROGRAM" || return 1
  [ "$(changed "$T/status.now")" = dreamer ] || { WHY="this tree's program does not name dreamer as changed on the vault the old program took back: $(first "$T/status.now")"; return 1; }
  call accept-upgrade dreamer > "$T/again" 2> "$T/again.err"
  [ "$(answer "$T/again")" = done ] || { WHY="this tree's accept-upgrade dreamer after the old program's answered $(answer "$T/again"): $(first "$T/again.err" "$T/again")"; return 1; }
  call status > "$T/status.after" 2>/dev/null
  [ -z "$(changed "$T/status.after")" ] || { WHY="after the second accept-upgrade the status still names packs changed: $(first "$T/status.after")"; return 1; }
  call call notes.find --place "$place" '{"words":"plum","kind":null,"count":null}' > "$T/find" 2> "$T/find.err"
  grep -q 'rollback orchard' "$T/find" || { WHY="this tree's program does not find the old program's note after the round trip: $(first "$T/find.err" "$T/find")"; return 1; }
  stop
  WHY="the booked upgrade_rollback.sh is green; the old program's refusal names 0.5.0 in force, its own accept-upgrade that takes 0.4.0 back and a program that links 0.5.0 or newer; after that act it serves the vault, and this tree's program takes 0.5.0 again with one act and finds the note"
}

if check; then echo "pack_refusal_true: green ($WHY)"; exit 0
else echo "pack_refusal_true: red (${WHY:-no answer})"; exit 1; fi
