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
#   bash tools/m2/lane.sh rows <engine_rows sqlite>       prints the lane's table, its build and question rows in its
#                                             order, as one JSON list (read only; the sqlite table stays the lane's record)
#   bash tools/m2/lane.sh import <builder> <rows.json> [<note file>...]
#                                             as the Owner at A's door, at the table's place: each row of the list becomes
#                                             one task, found by its row id (tasks.create with the caller's key "lane row
#                                             <id>"): its line the row's id, its brief's objective the piece, its done means
#                                             the done command and the expected output. An open row waits on the tasks of
#                                             its dependencies and is ready only when each has a result; a landed, closed or
#                                             answered row is Done; a claimed row is taken by its claimer's seat when the
#                                             claimer is attached, else held; a question is held. A second pass (tasks.revise)
#                                             sets each open row's order as the priority and its wiring. Each note file
#                                             becomes a note titled "<file name> <sha256's first 12>" when none of that title
#                                             is there. Run again, whole or after a cut at any row, it makes nothing new and
#                                             ends green; what is done is recorded in `imported` beside the vault.
# Each verb's last line is "lane <verb> green: ..." or "lane <verb> red: ..."; exit 0, 1, 2.
# Sourced (tools/m2/lane_attach.sh, tools/m2/table_import.sh), it defines lane_builder, table_place and lane_import and
# does nothing else.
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

lane_import() {
  local name=$1 rows=$2; shift 2
  { [ -n "${PA:-}" ] || trial_vault; } && attached "$name" || return 1
  # AT: the table's place, TABLE as table_place set it (the verb import, lane_builder); a caller that set none imports
  # at the builder's own place, where the rows stood before the table had a place of its own
  local at=${TABLE:-$COMPANY}
  local rec=$FA/imported opened=0 found=0 kept=0 wired=0 moved=0 notes=0 f id task order want
  touch "$rec"
  # the rows, in their order: "<order> <id>" a line
  python3 -I -c 'import json, sys; [print(n, r["id"]) for n, r in enumerate(json.load(open(sys.argv[1])), 1)]' "$rows" > "$T/ids" 2> "$T/ids.err" \
    || { WHY="the rows file $rows is not a JSON list of rows: $(first "$T/ids.err")"; return 1; }
  # args <create|revise> <id> <order> [<task>]: a row's call, from the rows file and what the record holds. A row's
  # task is found by its row id: tasks.create names the caller's key "lane row <id>", so a create made again (its
  # answer lost, the record cut) answers the task that stands. An open row waits on the tasks of its dependencies,
  # and is open to take when every one of them stands inside and none is outside the list; one opened before a row
  # it depends on is held until the revise of the second pass wires it. A landed, closed or answered row is opened
  # to be done at once (the Owner takes it and gives its result); a claimed row is taken by its claimer's seat when
  # the claimer is attached here (lead-<claimer>), else it is held; a question is held, never to take. The revise
  # sets an open row's order as the priority and the wiring; WANT is what the record keeps of it. On stderr, after
  # a create: "move <done|take|-> <claimer> <result>".
  args() { python3 -I - "$rows" "$rec" "$FA" "$@" <<'PY'
import json, os, sys
rows, rec, fa, how, rid, order = sys.argv[1:7]
listed = json.load(open(rows)); r = next(x for x in listed if x["id"] == rid); ids = {x["id"] for x in listed}
have = dict(l.split()[1:3] for l in open(rec) if l.startswith("row "))
state, kind = r.get("state") or "open", r.get("kind") or "build"
claimer = r.get("claimed_by") or ""
seat = bool(claimer) and os.path.isfile(os.path.join(fa, "lead-" + claimer + ".made"))
if kind == "question":
    how_now = "done" if state == "answered" else "held"
elif state in ("landed", "closed"):
    how_now = "done"
elif state in ("claimed", "handed_in"):
    how_now = "take" if seat else "held"
else:
    how_now = "open"
deps = [d for d in (r.get("depends_on") or "").split(",") if d]
inside = [d for d in deps if d in ids]
outside = list(r.get("waits_outside") or []) + [d for d in deps if d not in ids and d not in (r.get("waits_outside") or [])]
waits = [have[d] for d in inside if d in have] if how_now == "open" else []
open_to_take = how_now in ("done", "take") or (how_now == "open" and not outside and len(waits) == len(inside))
limits = ["waits on the row " + d + " of the lane's table, not in this import" for d in outside] if how_now == "open" else []
if how_now == "held":
    limits = ["a question of the lane's table about " + (r.get("about") or "-") + ": answered by the Owner, never taken"] if kind == "question" \
        else ["claimed outside the vault by " + claimer + ": held until it is handed back"]
if how == "create":
    objective = r.get("question") or r.get("piece") or rid if kind == "question" else r.get("piece") or rid
    done_means = [r.get("default") or "", r.get("answer") or ""] if kind == "question" else [r.get("done") or "", r.get("expect") or ""]
    print(json.dumps({"line": rid, "role": "Task",
      "brief": {"objective": objective, "intent": "unblocks step " + (r.get("steps") or "-"),
                "limits": limits, "read_first": [], "done_means": done_means, "ask_when": []},
      "parent": None, "waits_on": waits, "due": None, "type_ref": None, "assignee": None, "open_to_take": open_to_take,
      "watch": False, "origin": None, "written_from": [], "caller_key": list(("lane row " + rid).encode())}))
    result = {"landed": "landed at " + (r.get("landed_commit") or "-"), "closed": "closed in the lane's table", "answered": "answered: " + (r.get("answer") or "")}.get(state, "")
    print("move %s %s %s" % (how_now if how_now in ("done", "take") else "-", claimer or "-", result), file=sys.stderr)
elif how_now == "open":
    print(json.dumps({"task": sys.argv[7], "line": None, "objective": None, "intent": None, "limits": None, "read_first": None,
      "done_means": None, "ask_when": None, "priority": min(int(order), 255), "expected": None, "waits_on": waits,
      "open_to_take": open_to_take}))
    print("set %s %s %s %s" % (rid, order, "open" if open_to_take else "held", ",".join(waits) or "-"), file=sys.stderr)
PY
  }
  # first pass: each row not opened yet is opened, in the order of the list; a row to be done or taken is moved
  # once (the record says "moved <id>"), a create made again answering the task as it stands
  local move claimer result state
  # claimers_take <claimer> <task>: tasks.take with the claimer's own key at the seats' side of A's door
  claimers_take() { local KA=$FA/lead-$1; lead_a call tasks.take --place "$at" "{\"task\":\"$2\"}"; }
  while read -r order id; do
    if grep -q "^moved $id " "$rec"; then kept=$((kept + 1)); continue; fi
    args create "$id" "$order" > "$T/args" 2> "$T/args.err" || { WHY="the row $id is not read from $rows: $(first "$T/args.err")"; return 1; }
    read -r _ move claimer result < "$T/args.err"
    if grep -q "^row $id " "$rec" && [ "$move" = - ]; then kept=$((kept + 1)); continue; fi
    ask "tasks.create of the row $id at the table's place on A" "$T/open" oa call tasks.create --place "$at" "$(cat "$T/args")" || return 1
    task=$(unwrap < "$T/open" > "$T/open.json" && jget "$T/open.json" task) || { WHY="tasks.create of the row $id answered no task: $(first "$T/open")"; return 1; }
    state=$(jget "$T/open.json" state 2> /dev/null || :)
    if grep -q "^row $id " "$rec"; then kept=$((kept + 1))
    else
      printf 'row %s %s %s\n' "$id" "$task" "$(date '+%F %T')" >> "$rec"
      if [ "$(jget "$T/open.json" already_stood 2> /dev/null)" = true ]; then found=$((found + 1)); else opened=$((opened + 1)); fi
    fi
    [ "$move" != - ] || continue
    if [ "$move" = done ] && [ "$state" != Done ]; then
      if [ "$state" != Taken ]; then
        ask "tasks.take of the landed row $id on A" "$T/take" oa call tasks.take --place "$at" "{\"task\":\"$task\"}" || return 1
      fi
      ask "tasks.finish of the landed row $id on A" "$T/finish" oa call tasks.finish --place "$at" \
        "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "attempt": None, "result": sys.argv[2], "behind": None, "judged": None}))' "$task" "$result")" || return 1
      state=Done
    elif [ "$move" = take ] && [ "$state" != Taken ]; then
      ask "tasks.take of the claimed row $id by its claimer $claimer on A" "$T/take" claimers_take "$claimer" "$task" || return 1
      state=Taken
    fi
    printf 'moved %s %s\n' "$id" "${state:-moved}" >> "$rec"; moved=$((moved + 1))
  done < "$T/ids"
  # second pass: each row's order and wiring, where the record does not hold them as they are now
  while read -r order id; do
    task=$(sed -n "s/^row $id \([^ ]*\) .*/\1/p" "$rec" | tail -1)
    args revise "$id" "$order" "$task" > "$T/args" 2> "$T/want" || { WHY="the row $id is not read from $rows: $(first "$T/want")"; return 1; }
    want=$(cat "$T/want")
    [ -n "$want" ] || continue   # a row done, taken or held: no order, no wiring
    if [ "$(grep "^set $id " "$rec" | tail -1)" = "$want" ]; then continue; fi
    ask "tasks.revise of the row $id to its order $order and its wiring" "$T/order" oa call tasks.revise --place "$at" "$(cat "$T/args")" || return 1
    printf '%s\n' "$want" >> "$rec"
    wired=$((wired + 1))
  done < "$T/ids"
  # the notes: the lane's page and its direction note, each once a text
  for f in "$@"; do
    local title; title="$(basename "$f") $(sha256sum < "$f" | cut -c1-12)"
    if grep -qF "note $title " "$rec"; then continue; fi
    ask "notes.list at the table's place on A" "$T/list" oa call notes.list --place "$at" "$M2_LIST_ALL" || return 1
    if unwrap < "$T/list" | python3 -I -c 'import json, sys; sys.exit(0 if any(n.get("title") == sys.argv[1] for n in json.load(sys.stdin)) else 1)' "$title"; then
      continue
    fi
    python3 -I -c '
import json, sys
print(json.dumps({"kind": "observation", "title": sys.argv[1], "text": open(sys.argv[2]).read(), "tags": [], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "UserStated",
  "written_from": [], "origin": None}))' "$title" "$f" > "$T/note" || { WHY="the note file $f is not read"; return 1; }
    ask "notes.create of $title at the table's place on A" "$T/nc" oa call notes.create --place "$at" "$(cat "$T/note")" || return 1
    printf 'note %s %s\n' "$title" "$(unwrap < "$T/nc" > "$T/nc.json" && jget "$T/nc.json" note)" >> "$rec"
    notes=$((notes + 1))
  done
  WHY="at the table's place (world $(jget <(echo "$at") world | cut -c1-12)) of the vault ${A_VAULT:0:12}: $opened row(s) opened now, $found found standing by their row id, $kept opened before, $moved done or taken now, $wired ordered or wired now; every row of the list stands inside; $notes note(s) written now ($(grep -c '^note ' "$rec" || :) recorded)"
  return 0
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
export M2_VAULT=lane M2_VAULT_SAYS="The Engine lane's own vault"
HERE=$M2_LANE_HERE
usage() { sed -n '2,31p' "$0"; exit 2; }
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
cols = ("id", "kind", "state", "piece", "done", "expect", "steps", "depends_on", "claimed_by", "landed_commit", "question", "about", "default", "answer")
rows = [dict(zip(cols, r)) for r in c.execute("select id, kind, state, piece, done_cmd, done_expect, steps, depends_on, claimed_by, landed_commit, "
        "question, about, default_meanwhile, answer from rows where kind in ('build', 'question') order by position")]
ids = {r["id"] for r in rows}
for r in rows:  # the whole table in its order; a dependency the table does not hold is named: the row is not open to take
    r["waits_outside"] = [d for d in (r["depends_on"] or "").split(",") if d and d not in ids]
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

case "$VERB" in
  attach) [ $# -eq 1 ] || usage; lane_attach "$1" ;;
  import) [ $# -ge 2 ] || usage; trial_vault && attached "$1" && table_place && lane_import "$@" ;;
esac
rc=$?
if [ "$rc" = 0 ]; then echo "lane $VERB green: $WHY"; exit 0; else echo "lane $VERB red: ${WHY:-no answer}"; exit 1; fi
