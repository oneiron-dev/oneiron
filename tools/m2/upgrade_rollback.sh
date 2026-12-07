#!/usr/bin/env bash
# upgrade_rollback.sh: WHAT AN UPGRADED VAULT TELLS THE BUILD THAT WROTE IT (batch read of M2, head 3dc0725e7f).
#
# The program of the build before this one -- hosts/home/examples/oneiron_before_pages, the Dreamer's declaration at
# 0.4.0 -- makes a vault, installs notes and the Dreamer and writes a note. This tree's `oneiron` (the Dreamer at 0.5.0)
# opens the same folders, as tools/m2/trial.sh upgrade does, and takes the changed declaration with the Owner's one act.
# Then the OLD program opens the same folders again. It may not serve a declaration the vault has moved past; what is
# asked here is its DIAGNOSIS: the refusal of a pack it cannot run names the Owner's act ("the Owner's
# pack.accept_upgrade of <pack> takes the linked declaration", core-gate/src/call.rs:1569), and that act must be one that
# can run here. If the act answers pack.version_not_newer instead, the answer names a cure that cannot be taken.
#
#   [M1_PROGRAM=<oneiron of this tree>] [M2_OLD_PROGRAM=<oneiron of the build before>] bash tools/m2/upgrade_rollback.sh [--keep]
#
# With neither named, they are taken from ${CARGO_TARGET_DIR:-<tree>/target}/debug (: oneiron and
# examples/oneiron_before_pages), as tools/m2/pack_upgrade.sh builds them:
#   cargo build -p host-node && cargo build -p host-home --bin oneiron --example oneiron_before_pages
# Prints "passed: ..." lines and then "upgrade rollback: green (...)" or "upgrade rollback: red (<the first answer that
# was not the expected one>)". It starts no unit and touches no trial vault. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
PROG=${M1_PROGRAM:-$TARGET/debug/oneiron}
OLD=${M2_OLD_PROGRAM:-$TARGET/debug/examples/oneiron_before_pages}
T=$(mktemp -d /tmp/m2-rollback.XXXXXX)
PID=""; RUN=""
WHY=""
trap cleanup EXIT
cleanup() {
  if [ -n "$PID" ]; then ONEIRON_DOOR=$T/k/door timeout 20 "$RUN" stop >/dev/null 2>&1; kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null; fi
  if [ "${M1_KEEP:-0}" = 1 ]; then echo "kept: $T" >&2; else rm -rf "$T"; fi
}
first() { cat "$@" 2>/dev/null | head -c 400 | tr '\n\t' '  '; }
# start <program>: the vault opens at $T/k/door
start() {
  RUN=$1
  ( cd "$T" && exec "$RUN" run "$T/v" "$T/k" ) >> "$T/run.log" 2>&1 & PID=$!
  local i
  for i in $(seq 1 160); do
    [ -S "$T/k/door" ] && ONEIRON_DOOR=$T/k/door timeout 10 "$RUN" status > "$T/status.now" 2>/dev/null && return 0
    kill -0 "$PID" 2>/dev/null || break
    sleep 0.25
  done
  WHY="\`$(basename "$RUN") run\` opened no door on the vault in 40 s: $(first "$T/run.log")"
  return 1
}
stop() {
  [ -n "$PID" ] || return 0
  ONEIRON_DOOR=$T/k/door timeout 20 "$RUN" stop >/dev/null 2>&1
  local i; for i in $(seq 1 80); do kill -0 "$PID" 2>/dev/null || break; sleep 0.25; done
  kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null; PID=""
}
# call <args...>: the running program at that machine's door
call() { ONEIRON_DOOR=$T/k/door timeout 60 "$RUN" "$@"; }
# answer <file>: the "answer" field of a door result, or "refused" with the message
answer() { python3 -I -c '
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: print("no answer"); sys.exit(0)
print(d.get("answer", "refused" if "error" in d else "no answer"))' "$1" 2>/dev/null; }
say() { echo "passed: $1"; }

rollback() {
  [ -x "$PROG" ] || { WHY="no program of this tree at $PROG (name M1_PROGRAM, or build host-home's oneiron)"; return 1; }
  [ -x "$OLD" ] || { WHY="no program of the build before at $OLD (name M2_OLD_PROGRAM, or build host-home's example oneiron_before_pages)"; return 1; }
  # ---- the old program makes the vault and puts the two packs in force under ITS declarations
  ask "make under the old program" "$T/make" "$OLD" make "$T/v" "$T/k" --first-person Ann || return 1
  grep -q '^made vault' "$T/make" || { WHY="make under the old program printed no 'made vault <id> on machine <id>': $(first "$T/make")"; return 1; }
  start "$OLD" || return 1
  call install notes > "$T/i.notes" 2> "$T/i.notes.err" || { WHY="install notes under the old program: $(first "$T/i.notes.err" "$T/i.notes")"; return 1; }
  call install dreamer > "$T/i.dreamer" 2> "$T/i.dreamer.err" || { WHY="install dreamer under the old program: $(first "$T/i.dreamer.err" "$T/i.dreamer")"; return 1; }
  PLACE=$(call id 2>/dev/null | head -1); [ -n "$PLACE" ] || { WHY="id under the old program printed no place"; return 1; }
  call call notes.create --place "$PLACE" '{"kind":"observation","title":"rollback orchard","text":"the plum by the gate is picked last","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"UserStated","written_from":[],"origin":null}' > "$T/note" 2> "$T/note.err" \
    || { WHY="notes.create under the old program: $(first "$T/note.err" "$T/note")"; return 1; }
  [ "$(answer "$T/note")" = done ] || { WHY="notes.create under the old program answered $(answer "$T/note"): $(first "$T/note")"; return 1; }
  stop
  say "the old program made the vault and put notes and dreamer in force under its own declarations (the Dreamer 0.4.0) and wrote one note"
  # ---- this tree's program opens the same folders and takes the changed declaration, as tools/m2/trial.sh upgrade does
  start "$PROG" || return 1
  python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); xs=[c.get("pack") for c in d.get("packs_changed") or []]; sys.exit(0 if "dreamer" in xs else 1)' "$T/status.now" \
    || { WHY="status under this tree's program does not name dreamer as changed after the old program's vault was opened: $(first "$T/status.now")"; return 1; }
  call accept-upgrade dreamer > "$T/accept" 2> "$T/accept.err" || { WHY="\`accept-upgrade dreamer\` under this tree's program: $(first "$T/accept.err" "$T/accept")"; return 1; }
  [ "$(answer "$T/accept")" = done ] || { WHY="\`accept-upgrade dreamer\` under this tree's program answered $(answer "$T/accept"): $(first "$T/accept")"; return 1; }
  say "this tree's program opened the old program's vault, named dreamer changed, and the Owner's one accept-upgrade answered done (the Dreamer 0.5.0 is in force)"
  stop
  # ---- the old program opens the same folders again: a vault outlives the code that wrote it
  start "$OLD" || return 1
  call call notes.find --place "$PLACE" '{"words":"plum","kind":null,"count":null}' > "$T/find" 2> "$T/find.err" \
    || { WHY="notes.find under the old program after the upgrade: $(first "$T/find.err" "$T/find")"; return 1; }
  python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
def title(x):
    if isinstance(x, dict):
        if isinstance(x.get("title"), str): return x["title"]
        return next((t for v in x.values() if (t := title(v))), "")
    if isinstance(x, list): return next((t for v in x if (t := title(v))), "")
    return ""
sys.exit(0 if "orchard" in title(d) else 1)' "$T/find" \
    || { WHY="the note written under the old program (title 'rollback orchard') is not in its own notes.find answer after the upgrade: $(first "$T/find")"; return 1; }
  say "the old program opens the same vault again and finds the note it wrote"
  call call dreamer.pass --place "$PLACE" '{"rows":[]}' > "$T/pass" 2> "$T/pass.err"
  call accept-upgrade dreamer > "$T/back" 2> "$T/back.err"
  local back; back=$(answer "$T/back")
  if [ "$back" = done ]; then
    say "the old program's own \`accept-upgrade dreamer\` answered done: the vault is served by the build that wrote it again"
    WHY="the vault made by the program of the build before (the Dreamer 0.4.0) was opened by this tree's program, which took the changed declaration with the Owner's one act; the build that wrote it opened the same folders again, found its note, and took its own declaration back"
    return 0
  fi
  WHY="the old program (the Dreamer 0.4.0) opens the vault and its kit is refused at dreamer.pass: '$(first "$T/pass.err" "$T/pass")'. The refusal names the Owner's pack.accept_upgrade of the linked declaration (core-gate/src/call.rs:1569), and here that act answers $back: '$(first "$T/back.err" "$T/back")' -- core-pack/src/catalogue.rs:947-951 refuses a declaration that is not newer than the one in force, so the answer names a cure that cannot be taken, and says nothing of the way that works (a build that links a newer declaration)"
  return 1
}

ask() { local what=$1 out=$2; shift 2; "$@" > "$out" 2> "$out.err"; local rc=$?; [ "$rc" = 0 ] && return 0; WHY="$what gave exit $rc: $(first "$out.err" "$out")"; return 1; }

if rollback; then echo "upgrade rollback: green ($WHY)"; exit 0
else echo "upgrade rollback: red (${WHY:-no answer})"; exit 1; fi
