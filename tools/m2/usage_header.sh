#!/usr/bin/env bash
# usage_header.sh: A SCRIPT'S USAGE IS ITS WHOLE HEADER, WITH NO LINE COUNT (row lane-usage-header). A usage that printed a
# counted range of the script itself (sed -n '2,<n>p' "$0") changed with every new header line, and two rows that each added
# one conflicted in that line at the landing. Now a usage prints the comment header from line 2 up to the line before the
# first non-comment line (sed -n '2,${/^#/!q;p}' "$0").
#   bash tools/m2/usage_header.sh
# A scratch copy of tools/m2 and tools/m1 (lane.sh sources attach.sh, which sources ../m1/lib.sh) gets one more comment line
# at the end of lane.sh's header; lane.sh run with no verb must exit 2 and print its header from line 2 through that line,
# the added line last. And no file under tools/m2 holds a counted usage line: a sed range of two line numbers, or a head or
# tail with a count, that reads the script itself ("$0" or BASH_SOURCE), but for the booked copies named in BOOKED below:
# a batch read's booked check is copied into the tree byte for byte and never edited, so its count never drifts and no
# merge meets it there (q62); a row that copies another booked file with a counted usage line names it in BOOKED.
# Runs no program and starts no vault.
# One line: "usage_header: green (...)" or "usage_header: red (<what failed>)". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-usage-header.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
# THE BOOKED COPIES (q61, q62; row usage-skips-booked-copies), one file name a line, named once: every booked check of the
# batch reads m2, team and team-2 of 7 Dec 2026 (their tests/tools/m2) that this check's own scan calls counted there, whether
# or not the tree holds it yet. A booked check is copied into the tree byte for byte and never edited (direction 8), so its
# count never drifts. A listed name the tree lacks, or whose copy here has the uncounted line, is no error.
BOOKED='
hook_end_room_reads.sh
landing_failed_export_green.sh
landing_held_finish.sh
landing_two_inputs_export.sh
model_down.sh
model_restart.sh
seat_key_recovery.sh
seat_note_own_edit_missed.sh
seat_note_own_session_mcp_copies.sh
seat_note_read_not_write.sh
team2_restore_held_handin.sh
team2_restore_landing.sh
team2_restore_outside_dep.sh
team2_restore_states.sh
team_board_ready.sh
team_claim_dep.sh
team_claims_race.sh
team_recall_growth.sh
team_restart.sh
turn_restart.sh
turn_sessions.sh
upgrade_rollback.sh
'

usage_header() {
  mkdir -p "$T/tools" && cp -R "$HERE" "$T/tools/m2" && cp -R "$HERE/../m1" "$T/tools/m1" \
    || { WHY="could not copy tools/m2 and tools/m1 to $T"; return 1; }
  local lane=$T/tools/m2/lane.sh end added want got rc
  end=$(awk 'NR > 1 && !/^#/ { print NR - 1; exit }' "$lane")
  [ -n "$end" ] && [ "$end" -ge 2 ] || { WHY="lane.sh has no comment header from line 2"; return 1; }
  added="# usage_header: one more header line $$-$RANDOM, after line $end"
  awk -v n="$end" -v line="$added" '{ print } NR == n { print line }' "$lane" > "$T/lane.sh" && mv "$T/lane.sh" "$lane" \
    || { WHY="could not add a header line to the copy of lane.sh"; return 1; }
  want=$(sed -n "2,$((end + 1))p" "$lane")
  got=$(timeout 30 bash "$lane" 2> "$T/err"); rc=$?
  [ "$rc" = 2 ] || { WHY="the copy of lane.sh run with no verb exited $rc, not 2 (usage): $(head -c 300 "$T/err")"; return 1; }
  grep -qxF -- "$added" <<< "$got" \
    || { WHY="the copy of lane.sh with one more header line ($((end + 1))) does not print it in its usage; it printed $(wc -l <<< "$got") lines, the last: $(tail -1 <<< "$got" | cut -c1-200)"; return 1; }
  [ "$got" = "$want" ] \
    || { WHY="the usage of the copy of lane.sh is not its header, lines 2 to $((end + 1)): $(diff <(echo "$want") <(echo "$got") | head -5 | cut -c1-200 | tr '\n' ' ')"; return 1; }
  local counted
  counted=$(grep -rnIE -e "sed +-n +['\"]?[0-9]+,[0-9]+p['\"]? +\"?\\\$(0|\{0\}|\{BASH_SOURCE)" \
                       -e "(head|tail) +(-n *)?[-+]?[0-9]+ +\"?\\\$(0|\{0\}|\{BASH_SOURCE)" "$HERE" | sed "s|^$HERE/|tools/m2/|")
  local booked
  local names; names=" $(tr '\n' ' ' <<< "$BOOKED") "
  booked=$(awk -F: -v names="$names" 'index(names, " " substr($1, 10) " ")' <<< "$counted" | cut -d: -f1 | sort -u | grep -c .)
  counted=$(awk -F: -v names="$names" '!index(names, " " substr($1, 10) " ")' <<< "$counted")
  [ -z "$counted" ] \
    || { WHY="$(grep -c . <<< "$counted") counted usage lines under tools/m2, the first: $(head -3 <<< "$counted" | cut -c1-160 | tr '\n' ' ')"; return 1; }
  local scripts
  scripts=$(grep -rlIE "^#!.*(bash|sh)" "$HERE" | grep -c .)
  WHY="the copy of lane.sh with one more header line (line $((end + 1))) prints its header lines 2 to $((end + 1)), the added line last, and exits 2; none of the $scripts shell scripts under tools/m2 holds a counted usage line, but the $booked booked copies named in BOOKED"
}

if usage_header; then echo "usage_header: green ($WHY)"; exit 0; else echo "usage_header: red (${WHY:-no answer})"; exit 1; fi
