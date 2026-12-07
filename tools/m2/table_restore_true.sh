#!/usr/bin/env bash
# table_restore_true.sh: A RESTORED TABLE OFFERS, HOLDS, HANDS IN AND COUNTS ITS ROWS AS THE EXPORTED TABLE DID
# (row t10-12-table-restore-true; the batch read of the TEAM, findings TEAM-10, TEAM-11 and TEAM-12).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/table_restore_true.sh
# The findings' booked check, copied unchanged: tools/m2/team_restore.sh. Its OWN two vaults on A (no host B, no push):
# a table of five rows imported (lane_import), worked by a seat (a give-back and a second take, a run and a hand-in of a
# head, a take and a wait), exported (lane_export), imported into a fresh vault and exported again. Green when, read at
# the door and in the two exports: a row Blocked by its builder and a row held for a claimer not attached are not
# offered after the restore (TEAM-10); a handed-in head is handed in again on its branch (TEAM-11); the attempts the
# export counted are the attempts after the restore (TEAM-12); an answered question stays one, with its answer.
# With no M1_PROGRAM the program of this tree is built. One line: "table_restore_true: green (...)" or
# "table_restore_true: red: <the first answer not expected>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
OUT=$(mktemp); trap 'rm -f "$OUT"' EXIT
red() { echo "table_restore_true: red: $*"; exit 1; }
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
if [ -z "$M1_PROGRAM" ]; then
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "${pkg:-}" ] || red "no M1_PROGRAM, and this tree has no program of hosts/home to build"
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$OUT" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$OUT" | cut -c1-200)"
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || red "the build left no program target/debug/$bin"
fi
export M1_PROGRAM
bash "$HERE/team_restore.sh" > "$OUT" 2>&1; rc=$?
sed 's/^/  /' "$OUT"
fails=$(grep -E '^[a-z]+: FAIL: ' "$OUT" | cut -c1-300 | paste -sd ';' -)
passes=$(grep -c -E '^[a-z]+: PASS: ' "$OUT")
if [ "$rc" -eq 0 ] && [ "$passes" -eq 5 ] && [ -z "$fails" ]; then
  echo "table_restore_true: green (the booked check team_restore.sh passed as written, 5 of 5: a row Blocked by its builder and a row held for a claimer not attached are not offered after the restore; the handed-in head is handed in on its branch again; the attempts counted 2 before and after; the answered question stays answered with its answer)"
  exit 0
fi
red "the booked check team_restore.sh exited $rc with $passes of 5 passed${fails:+: $fails}$( [ -n "$fails" ] || echo ": $(grep -v '^passed' "$OUT" | tail -n 2 | cut -c1-300 | paste -sd ' ' -)")"
