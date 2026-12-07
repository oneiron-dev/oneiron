#!/usr/bin/env bash
# lane.sh: THE LANE'S OWN VAULT of the Engine (row m2-first-row): the vault the builders move into. It is made and kept as
# the trial vault is (tools/m2/trial.sh with M2_VAULT=lane): user units named oneiron-lane on A (the machine this runs on)
# and on B (M1_HOST_B), oneiron-lane-path on A, the folder ~/.local/share/oneiron/lane on each (data and keys: never in the
# repo, a log or a hand-in), the seats' side of the door the socket lane.seats beside it. Nothing of the owner's is in it.
#   [M1_HOST_B=<ssh name>] bash tools/m2/lane.sh start|upgrade|status   trial.sh's verbs, for the lane's vault
#   bash tools/m2/lane.sh attach <builder>    attach.sh for the lane's vault, with the packs tasks and program in force:
#                                             the builder's key folder lead-<builder>, A PLACE OF ITS OWN and its room there
#                                             (as attach.sh gives a company: one room a place, q43), and the role member at
#                                             the table's place too, where the lane's rows stay (the vault's place: the
#                                             record `table` beside the vault; a vault whose first builder was attached
#                                             before that record keeps that builder's place, where its rows were
#                                             imported; else it is drawn once). Run again, it changes nothing.
#   bash tools/m2/lane.sh rows <engine_rows sqlite>       prints the open build rows of the lane's table as one JSON list
#                                             (read only; the sqlite table stays the lane's record)
#   bash tools/m2/lane.sh import <builder> <rows.json> [<note file>...]
#                                             as the Owner at A's door, at the table's place: each row of
#                                             the list not opened yet becomes a task (tasks.create: its line the row's id,
#                                             its brief's objective the piece, its done means the done command and the
#                                             expected output, waiting on the tasks of its dependencies that are opened;
#                                             tasks.revise: its order as the priority), and each note file becomes a note
#                                             titled "<file name> <sha256's first 12>" when none of that title is there.
#                                             It can be run again: what is opened is recorded in `imported` beside the vault.
# Each verb's last line is "lane <verb> green: ..." or "lane <verb> red: ..."; exit 0, 1, 2.
# Sourced (tools/m2/lane_attach.sh), it defines lane_builder and table_place and does nothing else.
set -uo pipefail
M2_LANE_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=attach.sh
. "$M2_LANE_HERE/attach.sh"
M2_ORDER='{"task":"@TASK@","line":null,"objective":null,"intent":null,"limits":null,"read_first":null,"done_means":null,"ask_when":null,"priority":@ORDER@}'
M2_LIST_ALL='{"kind":null,"tag":null,"about":null,"count":null}'

# table_place: TABLE, the place where the lane's rows stay (the vault's place), in the record `table` beside the vault
# (FA). With no record: the place of the first builder attached (its made_at), where `import` put the rows before each
# builder had a place of its own; with no builder either, one drawn now. Recorded once, and listed in `places`.
TABLE=""
table_place() {
  TABLE=$(head -1 "$FA/table" 2>/dev/null)
  [ -n "$TABLE" ] && return 0
  local f first=""
  first=$(for f in "$FA"/lead-*.made; do [ -f "$f" ] && printf '%s\t%s\n' "$(sed -n 's/^made_at=//p' "$f")" "$f"; done | sort | head -1 | cut -f2)
  if [ -n "$first" ]; then
    TABLE=$(sed -n 's/^place=//p' "$first")
  else
    ask "\`id\` on A (the table's place)" "$T/table" oa id || return 1
    TABLE=$(head -1 "$T/table")
  fi
  [ -n "$TABLE" ] || { WHY="no place for the table's rows: \`id\` drew none, or the first builder's record names none"; return 1; }
  printf '%s\n' "$TABLE" > "$FA/table"
  grep -qxF -- "$TABLE" "$FA/places" 2>/dev/null || printf '%s\n' "$TABLE" >> "$FA/places"
}

# lane_builder <builder>: the Owner's acts that attach one builder to the vault named by FA, PA, DOOR_A, ... (the lane's
# vault after trial_vault; a check's own vault: tools/m2/lane_attach.sh): the packs tasks and program in force; its own
# place and room (attach.sh's attach) and the role member at the table's place; its kit in attach-<builder>.txt beside
# the vault, with the table's place as its last line, and the Owner's two commands in attach-<builder>.owner.txt
lane_builder() {
  local name=$1
  pack_in tasks && pack_in program && table_place && M2_ALSO_AT=$TABLE attach "$name" && no_key_refused a && no_key_refused b || return 1
  { kit "$name" && echo "the table's place (the lane's rows: tasks.* and program.* are called at it): $TABLE"; } > "$T/kit" && kit "$name" owner > "$T/kit.owner" \
    || { WHY="the kit's lines were not printed"; return 1; }
  ( umask 077; cp "$T/kit" "$FA/attach-$name.txt"; cp "$T/kit.owner" "$FA/attach-$name.owner.txt" )
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
export M2_VAULT=lane M2_VAULT_SAYS="The Engine lane's own vault"
HERE=$M2_LANE_HERE
usage() { sed -n '2,25p' "$0"; exit 2; }
VERB=${1:-}; [ $# -gt 0 ] && shift
case "$VERB" in
  start|upgrade|status)
    [ $# -eq 0 ] || usage
    bash "$HERE/trial.sh" "$VERB" | sed -u "s/^trial vault \(green\|red\|accepted\)/lane $VERB \1/"
    exit "${PIPESTATUS[0]}" ;;
  rows)
    [ $# -eq 1 ] || usage
    python3 -I - "$1" <<'PY'
import json, sqlite3, sys
c = sqlite3.connect("file:" + sys.argv[1] + "?mode=ro", uri=True)
state = dict(c.execute("select id, state from rows"))
rows = [dict(zip(("id", "piece", "done", "expect", "steps", "depends_on"), r)) for r in
        c.execute("select id, piece, done_cmd, done_expect, steps, depends_on from rows where kind = 'build' and state = 'open' order by position")]
for r in rows:  # a dependency neither landed nor closed, and not itself opened in the vault, is named: the row is not open to take
    r["waits_outside"] = [d for d in (r["depends_on"] or "").split(",") if d and state.get(d) not in ("landed", "closed") and state.get(d) != "open"]
print(json.dumps(rows))
PY
    exit $? ;;
  attach|import) ;;
  *) usage ;;
esac
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m2-lane.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""

lane_attach() {
  local name=$1
  trial_vault && lane_builder "$name" || return 1
  cat "$T/kit" "$T/kit.owner"
  WHY="the builder $name is attached to the lane's vault ${A_VAULT:0:12}: person ${LEAD:0:12}, its key speaks at the seats' side of A's door and of B's ($M1_HOST_B); its own place (world $(jget <(echo "$COMPANY") world | cut -c1-12)) and its room ${ROOM:0:12} there; a member at the table's place (world $(jget <(echo "$TABLE") world | cut -c1-12)); the packs notes, talk, tasks and program are in force"
}

lane_import() {
  local name=$1 rows=$2; shift 2
  trial_vault && attached "$name" && table_place || return 1
  local rec=$FA/imported opened=0 kept=0 notes=0 f id task order=0
  touch "$rec"
  # the rows, in their order
  python3 -I -c 'import json, sys; [print(r["id"]) for r in json.load(open(sys.argv[1]))]' "$rows" > "$T/ids" 2> "$T/ids.err" \
    || { WHY="the rows file $rows is not a JSON list of rows: $(first "$T/ids.err")"; return 1; }
  while read -r id; do
    order=$((order + 1))
    if grep -q "^row $id " "$rec"; then kept=$((kept + 1)); continue; fi
    python3 -I - "$rows" "$id" "$rec" > "$T/args" <<'PY'
import json, sys
rows, rid, rec = sys.argv[1:4]
r = next(x for x in json.load(open(rows)) if x["id"] == rid)
have = dict(l.split()[1:3] for l in open(rec) if l.startswith("row "))
waits = [have[d] for d in (r.get("depends_on") or "").split(",") if d and d in have]
outside = r.get("waits_outside") or []
print(json.dumps({"line": rid, "role": "Task",
  "brief": {"objective": r["piece"], "intent": "unblocks step " + (r.get("steps") or "-"),
            "limits": ["waits on the row " + d + " of the lane's table, not landed yet" for d in outside], "read_first": [],
            "done_means": [r["done"], r["expect"]], "ask_when": []},
  "parent": None, "waits_on": waits, "due": None, "type_ref": None, "assignee": None, "open_to_take": not outside,
  "watch": False, "origin": None, "written_from": []}))
PY
    ask "tasks.create of the row $id at the table's place on A" "$T/open" oa call tasks.create --place "$TABLE" "$(cat "$T/args")" || return 1
    task=$(unwrap < "$T/open" > "$T/open.json" && jget "$T/open.json" task) || { WHY="tasks.create of the row $id answered no task: $(first "$T/open")"; return 1; }
    ask "tasks.revise of the row $id to its order $order" "$T/order" oa call tasks.revise --place "$TABLE" "$(fill "$M2_ORDER" TASK "$task" ORDER "$order")" || return 1
    printf 'row %s %s %s\n' "$id" "$task" "$(date '+%F %T')" >> "$rec"
    opened=$((opened + 1))
  done < "$T/ids"
  # the notes: the lane's page and its direction note, each once a text
  for f in "$@"; do
    local title; title="$(basename "$f") $(sha256sum < "$f" | cut -c1-12)"
    if grep -qF "note $title " "$rec"; then continue; fi
    ask "notes.list at the table's place on A" "$T/list" oa call notes.list --place "$TABLE" "$M2_LIST_ALL" || return 1
    if unwrap < "$T/list" | python3 -I -c 'import json, sys; sys.exit(0 if any(n.get("title") == sys.argv[1] for n in json.load(sys.stdin)) else 1)' "$title"; then
      continue
    fi
    python3 -I -c '
import json, sys
print(json.dumps({"kind": "observation", "title": sys.argv[1], "text": open(sys.argv[2]).read(), "tags": [], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "UserStated",
  "written_from": [], "origin": None}))' "$title" "$f" > "$T/note" || { WHY="the note file $f is not read"; return 1; }
    ask "notes.create of $title at the table's place on A" "$T/nc" oa call notes.create --place "$TABLE" "$(cat "$T/note")" || return 1
    printf 'note %s %s\n' "$title" "$(unwrap < "$T/nc" > "$T/nc.json" && jget "$T/nc.json" note)" >> "$rec"
    notes=$((notes + 1))
  done
  WHY="at the table's place (world $(jget <(echo "$TABLE") world | cut -c1-12)) of the vault ${A_VAULT:0:12}: $opened row(s) opened now, $kept opened before; $notes note(s) written now ($(grep -c '^note ' "$rec") recorded)"
}

case "$VERB" in
  attach) [ $# -eq 1 ] || usage; lane_attach "$1" ;;
  import) [ $# -ge 2 ] || usage; lane_import "$@" ;;
esac
rc=$?
if [ "$rc" = 0 ]; then echo "lane $VERB green: $WHY"; exit 0; else echo "lane $VERB red: ${WHY:-no answer}"; exit 1; fi
