#!/usr/bin/env bash
# open_carried_notes.sh: OPEN CARRIED NOTES TO FOLLOW THEIR KIND'S LEVEL IN THE VAULT
# (row carried-notes-follow-their-kinds-level).
#   [M2_VAULT=<standing vault>] bash tools/m3/open_carried_notes.sh <resident>
#   [M2_VAULT=<standing vault>] bash tools/m3/open_carried_notes.sh --place <place-json>
#
# For a resident moved in under the old `writer_only` move tool (or an explicit place JSON), this
# single Owner command:
#   1. checks `memory` and `document` kinds via `notes.kind.list`: where one still stands at its old
#      `writer_only` default with `notes.kind.level` unset (`"kind"`), sets `notes.kind.level` to
#      `"vault"` at that kind's row via `setting.set_at_row` (leaving any explicit Owner setting
#      untouched);
#   2. reads every kind in force whose `notes.kind.level` today is NOT `writer_only`;
#   3. lists held `notes.private_note` entities inside the place (`memory.read_by_place`) and calls
#      the Gate's `memory.open_held` move on each with:
#        - `open_kind: "notes.note"`,
#        - `clear_writer_only_field: "level"`,
#        - `only_if_source: "Imported"`,
#        - `only_if_field_in: {"field": "kind", "values": <open kinds>}`.
#
# Every note carried in by an earlier move whose kind's level is open becomes a shared `notes.note`
# with its id, text, and original writer (`stamp.who`) preserved and its words indexed in the shared
# indexes. Any note of a `writer_only` kind or any note its holder explicitly locked by its
# own act (e.g. a locked `diary` or `memory` note, `source != Imported`) is untouched. Writes no `memory.owner_access` record. Idempotent:
# running a second time changes nothing (`0` modified).
#
# Last line: "open carried notes green: <target>: <n> notes opened (<k> kinds updated)" or
# "open carried notes red: <why>". Exit 0, 1, 2.
# Sourced, it defines `open_carried_notes` and does nothing else.
set -uo pipefail
M3_OCN_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
declare -F attached > /dev/null || . "$M3_OCN_HERE/../m2/attach.sh"

OPENED_COUNT=0
OPENED_KINDS=0

# _ocn_try_open_kind <place-json> <kind>: if <kind> currently stands at writer_only and has no
# explicit `notes.kind.level` Setting (still `"kind"`), set `notes.kind.level` to `"vault"` at its
# `notes.kind` row (trying project-home, outside-project, legacy world-scoped, then plain key).
_ocn_try_open_kind() {
  local place=$1 kind=$2 slot read_val
  for mode in home outside scoped plain; do
    slot=$(python3 -I -c '
import json, sys
place, kind, mode = json.loads(sys.argv[1]), sys.argv[2], sys.argv[3]
world = bytes.fromhex(place["world"])
proj = place.get("project")
if mode == "home":
    if not (isinstance(proj, dict) and "One" in proj):
        sys.exit(0)
    key = list(kind.encode() + b"\0" + world + b"\0" + bytes.fromhex(proj["One"]))
elif mode == "outside":
    key = list(kind.encode() + b"\0" + world + b"\0")
elif mode == "scoped":
    key = list(kind.encode() + b"\0" + world)
else:
    key = list(kind.encode())
print(json.dumps({"key": "notes.kind.level", "kind": "notes.kind", "row": {"table": "notes.kind", "key": key}, "person": None}))
' "$place" "$kind" "$mode") || { WHY="could not encode kind row slot for $kind"; return 1; }
    [ -n "$slot" ] || continue
    if oa call setting.read_at_row --place "$place" "$slot" > "$T/ocn.sread" 2> "$T/ocn.sread.err" \
      && [ "$(jget "$T/ocn.sread" answer)" = done ]; then
      read_val=$(unwrap < "$T/ocn.sread" | python3 -I -c '
import json, sys
v = json.load(sys.stdin).get("value")
print(v.get("Text", "") if isinstance(v, dict) else "")') || return 1
      if [ "$read_val" = kind ]; then
        local set_args
        set_args=$(python3 -I -c 'import json, sys; print(json.dumps({"at": json.loads(sys.argv[1]), "value": {"Text": "vault"}}))' "$slot") || return 1
        ask "setting.set_at_row notes.kind.level=vault for $kind" "$T/ocn.sset" oa call setting.set_at_row --place "$place" "$set_args" \
          && [ "$(jget "$T/ocn.sset" answer)" = done ] || { WHY="setting.set_at_row for $kind failed: $(first "$T/ocn.sset")"; return 1; }
        OPENED_KINDS=$((OPENED_KINDS + 1))
      fi
      return 0
    fi
  done
  return 0
}

# open_carried_notes <place-json>: runs the Owner command at <place-json>.
open_carried_notes() {
  local place=$1 kind open_kinds_json key_json opened
  OPENED_COUNT=0
  OPENED_KINDS=0
  ask "notes.kind.list at target place" "$T/ocn.kinds" oa call notes.kind.list --place "$place" null \
    && [ "$(jget "$T/ocn.kinds" answer)" = done ] || { WHY="notes.kind.list failed: $(first "$T/ocn.kinds")"; return 1; }
  for kind in memory document; do
    if unwrap < "$T/ocn.kinds" | python3 -I -c '
import json, sys
sys.exit(0 if any(k["kind"] == sys.argv[1] and k["level"] == "writer_only" for k in json.load(sys.stdin)) else 1)' "$kind"; then
      _ocn_try_open_kind "$place" "$kind" || return 1
    fi
  done
  ask "notes.kind.list after kind update" "$T/ocn.kinds2" oa call notes.kind.list --place "$place" null \
    && [ "$(jget "$T/ocn.kinds2" answer)" = done ] || { WHY="notes.kind.list (after) failed: $(first "$T/ocn.kinds2")"; return 1; }
  open_kinds_json=$(unwrap < "$T/ocn.kinds2" | python3 -I -c '
import json, sys
print(json.dumps([k["kind"] for k in json.load(sys.stdin) if k["level"] != "writer_only"]))') \
    || { WHY="could not parse open kinds from notes.kind.list"; return 1; }

  ask "memory.read_by_place for entities" "$T/ocn.rows" oa call memory.read_by_place --place "$place" '{"table":"memory.entity","limit":0}' \
    && [ "$(jget "$T/ocn.rows" answer)" = done ] || { WHY="memory.read_by_place failed: $(first "$T/ocn.rows")"; return 1; }
  unwrap < "$T/ocn.rows" | python3 -I -c '
import json, sys
for seen in json.load(sys.stdin):
    if seen["row"]["kind"] == "notes.private_note":
        print(json.dumps(seen["key"]))
' > "$T/ocn.keys" || { WHY="could not list held note keys"; return 1; }

  while IFS= read -r key_json; do
    [ -n "$key_json" ] || continue
    local args
    args=$(python3 -I -c '
import json, sys
print(json.dumps({
    "key": json.loads(sys.argv[1]),
    "open_kind": "notes.note",
    "clear_writer_only_field": "level",
    "only_if_source": "Imported",
    "only_if_field_in": {"field": "kind", "values": json.loads(sys.argv[2])},
}))
' "$key_json" "$open_kinds_json") || { WHY="could not build memory.open_held args"; return 1; }
    ask "memory.open_held" "$T/ocn.one" oa call memory.open_held --place "$place" "$args" \
      && [ "$(jget "$T/ocn.one" answer)" = done ] || { WHY="memory.open_held failed: $(first "$T/ocn.one")"; return 1; }
    opened=$(unwrap < "$T/ocn.one" | python3 -I -c 'import json, sys; print("1" if json.load(sys.stdin).get("opened") else "0")') \
      || { WHY="could not read memory.open_held answer"; return 1; }
    if [ "$opened" = 1 ]; then
      OPENED_COUNT=$((OPENED_COUNT + 1))
    fi
  done < "$T/ocn.keys"
  return 0
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
TARGET=""
PLACE_ARG=""
if [ $# -eq 2 ] && [ "$1" = --place ] && [ -n "$2" ]; then
  TARGET="place"; PLACE_ARG=$2
elif [ $# -eq 1 ] && [ -n "$1" ] && [[ "$1" != -* ]]; then
  TARGET=$1
else
  sed -n '2,${/^#/!q;p}' "$0"; exit 2
fi
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-open-carried.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if ! trial_vault; then
  echo "open carried notes red: ${WHY:-vault not ready}"; exit 1
fi
if [ -z "$PLACE_ARG" ]; then
  attached "$TARGET" || { echo "open carried notes red: ${WHY:-resident $TARGET not attached}"; exit 1; }
  PLACE_ARG=$COMPANY
fi
if open_carried_notes "$PLACE_ARG"; then
  echo "open carried notes green: $TARGET: $OPENED_COUNT notes opened ($OPENED_KINDS kinds updated)"
  exit 0
fi
echo "open carried notes red: ${WHY:-no answer}"; exit 1
