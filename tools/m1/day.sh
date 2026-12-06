#!/usr/bin/env bash
# day.sh: STEP 8 OF M1, the 24 hours (plan HOST-DOOR-DESIGN.md (e)8). It makes vault A on this machine and joins machine B (ssh at
# M1_HOST_B, as two_machines.sh does), then every M1_DAY_EVERY seconds (300) writes one note with notes.create and finds it
# with notes.find on A and on B, for M1_DAY_HOURS hours (24). Once, it calls with a key nobody enrolled and expects
# people.key_not_bound. At the end: `status` on both, and the last note of each machine found on the other.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m1/day.sh
# Its record, in M1_DAY_DIR (default ~/.local/state/oneiron-m1/day): pid while it runs, commit (the commit of the tree the
# program was built from), day.log (one line a round), and result ("green: ..." or "red: ...", ending "; the program of commit
# <commit>") at the end, which `two_machines.sh --steps 8` reads. The commit is M1_COMMIT (the starter's word, for a program and
# a script copied out of their tree), else the git tree this script is in. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
case "${1:-}" in "") ;; *) sed -n '2,11p' "$0"; exit 2 ;; esac
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
HOURS=${M1_DAY_HOURS:-24}; EVERY=${M1_DAY_EVERY:-300}
COMMIT=${M1_COMMIT:-}
if [ -z "$COMMIT" ] && COMMIT=$(git -C "$HERE" rev-parse --short=10 HEAD 2>/dev/null); then
  [ -z "$(git -C "$HERE" status --porcelain --untracked-files=no 2>/dev/null)" ] || COMMIT="$COMMIT+changes"
fi
COMMIT=${COMMIT:-unnamed}
mkdir -p "$M1_DAY_DIR"; LOG=$M1_DAY_DIR/day.log
rm -f "$M1_DAY_DIR/result"; echo $$ > "$M1_DAY_DIR/pid"; : > "$LOG"; echo "$COMMIT" > "$M1_DAY_DIR/commit"
T=$(mktemp -d /tmp/m1-day.XXXXXX)
trap 'm1_cleanup; rm -f "$M1_DAY_DIR/pid"' EXIT
end_with() { local l="$1; the program of commit $COMMIT"; echo "$l" > "$M1_DAY_DIR/result"; echo "$l"; [ "${1%%:*}" = green ]; exit $?; }
say() { echo "$(date '+%F %T') $*" >> "$LOG"; }

need_a && need_pack notes && need_b || end_with "red: the two machines did not come up: $WHY"
say "up: vault $A_VAULT, A machine $A_MACHINE, B machine $B_MACHINE on ${M1_HOST_B:-this machine}; $HOURS h, a round every $EVERY s; the program of commit $COMMIT (sha256 $(sha256sum "$M1_PROGRAM" | cut -c1-16))"

# the one call the script means to be refused: a key nobody enrolled
ob key new "$TB/stranger" --person "$OWNER" > /dev/null 2>&1
ob --as "$TB/stranger" call notes.find --place "$PLACE" "$(fill "$M1_FIND" WORDS stranger)" > "$T/stranger" 2>&1
grep -q 'people.key_not_bound' "$T/stranger" || end_with "red: a call with a key nobody enrolled was not refused people.key_not_bound: $(first "$T/stranger")"

rounds=$(( HOURS * 3600 / EVERY )); fails=0; last_a=""; last_b=""; wa=""; wb=""; start=$(date +%s)
for n in $(seq 1 "$rounds"); do
  ra=ok; rb=ok
  if a_note "Day $n on A" "round $n of the day run, written on A: d${n}a" && found_on a "d${n}a" "$NOTE" 30; then last_a=$NOTE; wa=d${n}a; else ra="fail: $WHY"; fails=$((fails+1)); fi
  if b_note "Day $n on B" "round $n of the day run, written on B: d${n}b" && found_on b "d${n}b" "$NOTE" 30; then last_b=$NOTE; wb=d${n}b; else rb="fail: $WHY"; fails=$((fails+1)); fi
  # step 8 reads these lines while the run is under way (two_machines.sh: "round N of M: A ok; B ok" is a clean round)
  say "round $n of $rounds: A $ra; B $rb"
  sleep $(( start + n * EVERY - $(date +%s) > 0 ? start + n * EVERY - $(date +%s) : 0 ))
done
oa status > "$T/a.end" 2>&1; ob status > "$T/b.end" 2>&1
say "end: A status $(first "$T/a.end"); B status $(first "$T/b.end")"
[ "$fails" = 0 ] || end_with "red: $fails of $((rounds * 2)) rounds failed; the first: $(grep -m1 fail "$LOG" | cut -c1-200)"
found_on b "$wa" "$last_a" 120 || end_with "red: A's last note is not found on B: $WHY"
found_on a "$wb" "$last_b" 120 || end_with "red: B's last note is not found on A: $WHY"
[ -n "$M1_HOST_B" ] || end_with "red: $rounds rounds over $HOURS h all done, but both hosts ran ON THIS MACHINE: M1_HOST_B names no second machine"
end_with "green: $rounds rounds over $HOURS h on A and on ${M1_HOST_B:-this machine}, every notes.create and notes.find done, the stranger's key refused people.key_not_bound, the last note of each machine found on the other"
