#!/usr/bin/env bash
# late_attach_import.sh: A REPEATED IMPORT GIVES A HELD OUTSIDE CLAIM TO ITS BUILDER ONCE THAT BUILDER IS ATTACHED
# (row t28-late-attach-import; the batch read of the TEAM, finding TEAM-28: the first import of tools/m2/lane.sh rightly
# holds the row of a builder who is not attached yet, Open and not open to take; when that builder attaches and the same
# rows are imported again, the import sent the seat's tasks.take before anything assigned or opened the held row:
# tasks.not_assignee, exit 1, the task still held by nobody).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/late_attach_import.sh
# The finding's booked check, as written: tools/m2/team_late_attach_import.sh (its OWN vault on this machine, made by
# tools/m1/lib.sh with the seats' side of the door: one row claimed by `later` imported by lane_import while `later` is
# not attached, then `later` enrolled and attached and the same rows imported again; no ssh, no trial vault, no lane's
# vault). With no M1_PROGRAM the program of this tree is built. Green when the booked check ends 0: the import again
# ends green and the task is held by later's person.
# One line: "late_attach_import: green (...)" or "late_attach_import: red: <...>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-late-attach-import.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""; SAID=""
first() { local f; for f in "$@"; do [ -s "$f" ] && { head -c 300 "$f" | tr '\n' ' '; return; }; done; }

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

check() {
  build || return 1
  local rc line
  ( cd "$ROOT" && env M1_PROGRAM="$M1_PROGRAM" M1_CONFIG=/dev/null M1_HOST_B= M1_MODEL_SERVER= M1_MODEL_ID= timeout 600 bash tools/m2/team_late_attach_import.sh ) > "$T/booked" 2>&1
  rc=$?
  line=$(grep -m1 '^reimport ' "$T/booked")
  [ "$rc" = 0 ] || { WHY="the booked check tools/m2/team_late_attach_import.sh ended $rc: ${line:-$(tail -c 300 "$T/booked" | tr '\n' ' ')}"; return 1; }
  SAID="the booked check tools/m2/team_late_attach_import.sh, as written, ended 0: $line"
}

if check; then echo "late_attach_import: green ($SAID)"; exit 0; fi
echo "late_attach_import: red: ${WHY:-no answer}"; exit 1
