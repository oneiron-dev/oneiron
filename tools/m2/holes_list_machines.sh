#!/usr/bin/env bash
# holes_list_machines.sh: THE HOLE LIST RUNS ITS TWO-MACHINE CHECKS ON TWO MACHINES (row holes-list-gets-the-second-machine;
# q185: booked.sh blanked the second machine and the model server for every line, and 19 checks of tools/m2/holes.list read
# red for the runner, not for the product).
#   [M1_HOST_B=<ssh name>] [M1_MODEL_SERVER=<host:port>] [M1_MODEL_ID=<id>] [M1_PROGRAM=<oneiron>] bash tools/m2/holes_list_machines.sh
# The machines: the environment, then the file $M1_CONFIG (default ~/.config/oneiron/m1.env) for what is still empty, as
# tools/m1 reads them; no host's name is in the tree. The ASKING lines of holes.list are those whose command names M1_HOST_B,
# M1_MODEL_SERVER or M1_MODEL_ID (this check's own line apart); each of the 19 of q185 and run_beside must be one of them.
# 1. NONE GIVEN: booked.sh, called with no machine, no model server and an absent kits folder, on two asking lines
#    (doc_read_inline and steps_read_true) and standing_kits: each reads UNRUN, none RED, nothing runs, the last line counts
#    "3 unrun" and booked.sh exits 1.
# 2. THE MACHINES GIVEN: booked.sh on every asking line, the caller's machines in its environment: no line reads UNRUN and
#    none ends on the runner's cause (no second machine, no model server named). A RED there is the product's: it is printed
#    with its last line and leaves this check green.
# One line a check: "<id> <green|RED|UNRUN> <seconds>", then "asking lines: <n> in <s> s", then the last line
# "holes_list_machines: <what it saw, or the first answer not expected>", and last "holes_list_machines: green" or
# "holes_list_machines: red". Exit 0 green, 1 red.
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
LIST=$HERE/holes.list
T=$(mktemp -d "${TMPDIR:-/tmp}/holes-list-machines.XXXXXX")
WHY=""
NEEDED="doc_read_inline edit_reply_around first_attach_one_table kit_kept land_inside land_one_at_a_time list_by_edit
  one_room_a_place recall_newest rehearsals_true team_at_once team_seats turn_end_whole turn_on_b upgrade_old_vault_taken
  upgrade_one_binary upgrade_readback_text vault_outlives steps_read_true run_beside"
RUNNER_CAUSE='no second machine|M1_HOST_B is not set|no model server of our own is named|M1_MODEL_ID are not set'

machines() {  # the environment, then m1.env for what is still empty
  local conf=${M1_CONFIG:-$HOME/.config/oneiron/m1.env} k v
  if [ -f "$conf" ]; then
    while IFS='=' read -r k v; do
      case "$k" in M1_HOST_B|M1_MODEL_SERVER|M1_MODEL_ID) ;; *) continue ;; esac
      v=${v%\"}; v=${v#\"}
      [ -n "${!k:-}" ] || printf -v "$k" '%s' "$v"
    done < "$conf"
  fi
  M1_HOST_B=${M1_HOST_B:-} M1_MODEL_SERVER=${M1_MODEL_SERVER:-} M1_MODEL_ID=${M1_MODEL_ID:-}
}

check() {
  local line id cmd n
  : > "$T/asking.list"
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in ''|'#'*) continue ;; esac
    id=${line%%[[:space:]]*}; cmd=${line#"$id"}
    [ "$id" != holes_list_machines ] || continue
    [[ "$cmd" =~ (^|[^A-Za-z0-9_])(M1_HOST_B|M1_MODEL_SERVER|M1_MODEL_ID)([^A-Za-z0-9_]|$) ]] && echo "$line" >> "$T/asking.list"
    [ "$id" = standing_kits ] && echo "$line" > "$T/kits.line"
  done < "$LIST"
  for id in $NEEDED; do
    grep -q "^$id " "$T/asking.list" || { WHY="the line of $id in tools/m2/holes.list does not ask for the second machine"; return 1; }
  done
  [ -s "$T/kits.line" ] && grep -q 'M2_KITS' "$T/kits.line" || { WHY="the line of standing_kits does not name M2_KITS"; return 1; }
  n=$(wc -l < "$T/asking.list")

  # 1. none given
  { grep -E '^(doc_read_inline|steps_read_true) ' "$T/asking.list"; cat "$T/kits.line"; } > "$T/none.list"
  local out rc
  out=$(env M1_HOST_B= M1_MODEL_SERVER= M1_MODEL_ID= M2_KITS="$T/no-kits" M1_CONFIG=/dev/null M1_PROGRAM=/bin/false \
    TMPDIR="$T" bash "$HERE/booked.sh" --list "$T/none.list" 2> "$T/none.err"); rc=$?
  local want
  want=$(printf 'doc_read_inline UNRUN 0\nsteps_read_true UNRUN 0\nstanding_kits UNRUN 0\nbooked all: 0 green, 0 red, 0 absent, 3 unrun, of 3')
  [ "$out" = "$want" ] || { WHY="with none given, booked.sh said: $(tr '\n' ';' <<< "$out") $(tr '\n' ' ' < "$T/none.err" | cut -c1-300)"; return 1; }
  [ "$rc" = 1 ] || { WHY="with none given and three lines UNRUN, booked.sh exited $rc, not 1"; return 1; }
  grep -q 'doc_read_inline UNRUN: the caller gave no M1_HOST_B' "$T/none.err" \
    && grep -q 'steps_read_true UNRUN: the caller gave no M1_HOST_B; the caller gave no M1_MODEL_SERVER; the caller gave no M1_MODEL_ID' "$T/none.err" \
    && grep -q "standing_kits UNRUN: no kits folder $T/no-kits on this machine" "$T/none.err" \
    || { WHY="with none given, the UNRUN lines do not say what is missing: $(grep UNRUN "$T/none.err" | tr '\n' ' ' | cut -c1-400)"; return 1; }
  ls "$T"/booked.*/*.log > /dev/null 2>&1 && { WHY="with none given, a line ran: $(ls "$T"/booked.*/*.log | head -3)"; return 1; }
  echo "none given: doc_read_inline, steps_read_true and standing_kits read UNRUN with what is missing, none RED, none ran, exit 1"

  # 2. the machines given
  machines
  [ -n "$M1_HOST_B" ] || { WHY="no second machine given: M1_HOST_B is in neither the environment nor ${M1_CONFIG:-$HOME/.config/oneiron/m1.env}"; return 1; }
  [ -n "$M1_MODEL_SERVER" ] && [ -n "$M1_MODEL_ID" ] || { WHY="no model server given: M1_MODEL_SERVER and M1_MODEL_ID are not both in the environment or ${M1_CONFIG:-$HOME/.config/oneiron/m1.env}"; return 1; }
  local t0=$SECONDS
  env M1_HOST_B="$M1_HOST_B" M1_MODEL_SERVER="$M1_MODEL_SERVER" M1_MODEL_ID="$M1_MODEL_ID" \
    bash "$HERE/booked.sh" --list "$T/asking.list" > "$T/given.out" 2> "$T/given.err"
  local total=$((SECONDS - t0)) logs st secs reds=0 greens=0
  bad=""; first_bad() { [ -n "$bad" ] || bad=$1; }
  logs=$(sed -n 's/^booked: each check.s output in //p' "$T/given.err" | head -1)
  while read -r id st secs; do
    case "$id" in booked) continue ;; esac
    echo "$id $st $secs"
    case "$st" in
      UNRUN) first_bad "$id UNRUN: $(grep "  $id UNRUN:" "$T/given.err" | cut -c1-200)" ;;
      RED) reds=$((reds + 1))
           if [ -n "$logs" ] && tail -n 3 "$logs/$id.log" | grep -Eq "$RUNNER_CAUSE"; then
             first_bad "$id ends on the runner's cause: $(tail -n 1 "$logs/$id.log" | cut -c1-250)"
           else echo "  $id RED, the product's: $(tail -n 1 "$logs/$id.log" 2> /dev/null | cut -c1-300)"; fi ;;
      green) greens=$((greens + 1)) ;;
      *) first_bad "$id read $st" ;;
    esac
  done < "$T/given.out"
  echo "asking lines: $n in $total s ($(tail -n 1 "$T/given.out"))"
  [ "$(grep -cE ' (green|RED|UNRUN|absent|none) [0-9]+$' "$T/given.out")" = "$n" ] || { WHY="booked.sh printed no line for some of the $n asking lines: $(tail -n 3 "$T/given.err" | tr '\n' ' ' | cut -c1-300)"; return 1; }
  [ -z "$bad" ] || { WHY="with the machines given, $bad"; return 1; }
  WHY="with none given, two asking lines and standing_kits read UNRUN with what is missing and none RED; with the second machine and the model server given by the caller, none of the $n asking lines read UNRUN or ended on the runner's cause ($greens green, $reds red of the product's, $total s)"
}

if check; then echo "holes_list_machines: $WHY"; echo "holes_list_machines: green"; rm -rf "$T"; exit 0; fi
echo "holes_list_machines: $WHY; its files in $T"; echo "holes_list_machines: red"; exit 1
