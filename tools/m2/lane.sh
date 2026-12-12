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
#                                             record `table` beside the vault, drawn once; never a builder's own place:
#                                             a vault whose rows were imported at its first builder's place, before
#                                             that record, gets the vault's place drawn now, its builders made members
#                                             there and its rows imported there anew by `import`). Run again, it
#                                             changes nothing.
#   bash tools/m2/lane.sh rows <engine_rows sqlite>       prints the lane's table, its build and question rows in its
#                                             order, as one JSON list (read only; the sqlite table stays the lane's record)
#   bash tools/m2/lane.sh import <builder> <rows.json> [<note file>...]
#                                             as the Owner at A's door, at the table's place: each row of the list becomes
#                                             one task, found by its row id (tasks.create with the caller's key "lane row
#                                             <id>"): its line the row's id, its brief's objective the piece, its done means
#                                             the done command and the expected output. An open row waits on the tasks of
#                                             its dependencies and is ready only when each has a result; a landed, closed or
#                                             answered row is Done; a claimed or handed-in row (handed-in as the board writes
#                                             it, or handed_in) is taken by its claimer's seat when the claimer is attached,
#                                             else held (held at an import before and its claimer attached since, the Owner
#                                             assigns it to the claimer and the claimer's seat accepts it); a question is
#                                             held. A move is recorded only when the Gate answered it
#                                             done: one answered held is pending, said, and made by the import run again. A
#                                             second pass (tasks.revise) sets each row's order as the priority (at most 255),
#                                             an open row's wiring, and a claimed row's once its claim stands. Each note file
#                                             becomes a note titled "<file name> <sha256's first 12>" when none of that title
#                                             is there. Run again, whole or after a cut at any row, it makes nothing new and
#                                             ends green; what is done is recorded in `imported` beside the vault. A row
#                                             moved before is repaired by a later import that says more of it (TEAM3-04):
#                                             its brief revised (attempts, a branch), a landing finished, a head handed in.
#                                             A copy's tries (TEAM4-02) are made again by their own seats when attached
#                                             here: the tries given back before the claimer's take, each with its words,
#                                             and a done row's last try finished by its seat; the brief names them.
#                                             THE VAULT IS THE RECORD (row m3-go-vault-table-is-the-record): where the
#                                             setting M2_TABLE_RECORD, else the first line of the record `table-record`
#                                             beside the vault, says `vault`, no import writes the vault from the mirror:
#                                             it is refused by name and writes nothing (a fresh vault, with no such
#                                             record, takes a copy as before: the way back).
#   bash tools/m2/lane.sh views next|claims|stuck|changed [<ms>]
#                                             THE TABLE'S FOUR VIEWS (row m3-table-views-inside; tools/m2/table_views.sh):
#                                             a read through the door, one line a row, printed before the verb's line;
#                                             with a builder's two inputs (ONEIRON_AS, ONEIRON_DOOR, with P and TABLE) the
#                                             seat's own read, which writes nothing (no roster note), else the Owner's.
#   bash tools/m2/lane.sh export [<destination>]  THE TABLE'S EXPORT (row lane-table-export): the door's read of the table
#                                             at its place (every row: id, state, order, piece, steps, done and expect,
#                                             depends, attempts, claim, branch, commit, questions and answers, and the
#                                             tries of its builders: seat, end and words, TEAM4-02) written as one
#                                             file table-<time>.json, whole and then renamed, in the destination: a local
#                                             folder or an ssh target <host>:<folder>; with none named, the setting
#                                             M2_TABLE_EXPORT, else the record `table-export` beside the vault. table.json
#                                             there links the export of the read that began last; every export stands
#                                             under the time its read began. A read with a row the door could not read
#                                             publishes nothing. The file is a rows list: `import` takes it into a fresh
#                                             vault as it is. THE WAY BACK (row m3-table-way-back; tools/m3/table_way_back.sh):
#                                             with a builder's two inputs (ONEIRON_AS, ONEIRON_DOOR, with P and TABLE) the
#                                             read is the seat's own; a row changed both in table.json there since the
#                                             export it links and inside the vault is named, red, table.json left as it is.
#                                             THE VAULT IS THE RECORD (row m3-go-vault-table-is-the-record): where the
#                                             setting M2_TABLE_RECORD, else the first line of the record `table-record`
#                                             beside the vault, says `vault`, table.json there is the vault's mirror: each
#                                             row of it that is neither what the export it links wrote nor what the vault
#                                             holds now (changed or added outside, on one side or on both) is named on the
#                                             green line ("THE MIRROR DIFFERED FROM THE VAULT ..."), and table.json is
#                                             turned to the vault's read as always; the vault is never written from it.
#   bash tools/m2/lane.sh land <builder> <work> <target> <remote> <private>
#                                             THE LANDING AT THE DOOR: program.land of the handed-in work as the builder,
#                                             waited for; landed, its row's task is done ("landed at <commit> from
#                                             <branch>") and the table is exported as `export` does. Only the hand-in
#                                             it published is closed (TEAM4-01): one handed in since under the same try
#                                             stays handed in, its own branch and head and no commit, for its next
#                                             landing; the answer is then red, after the export. A failed export is
#                                             said by name on the landing's line ("THE TABLE'S EXPORT FAILED: ...") and
#                                             does not undo the landing; the answer is then red (TEAM2-14). Once landed,
#                                             the table is exported in every case;
#                                             green only with the row closed: a refused read or finish, or a row neither
#                                             finished there nor Done already, is said ("ITS ROW IS NOT DONE: ...") and
#                                             the answer is red, after the export.
#                                             WITH THE TWO INPUTS A BUILDER IS HANDED (TEAM-14; tools/m2/BUILDER.md step
#                                             9): ONEIRON_AS (its key folder) and ONEIRON_DOOR (the seats' path) set, with
#                                             the kit's P (the program) and TABLE (the table's place), every call is the
#                                             builder's own at the seats' side: the landing, the row's read and finish,
#                                             and the door's read of the table for its export (to M2_TABLE_EXPORT). No
#                                             record beside the vault, no Owner's door, no ssh to B is read or needed.
# Each verb's last line is "lane <verb> green: ..." or "lane <verb> red: ..."; exit 0, 1, 2.
# Sourced (tools/m2/lane_attach.sh, tools/m2/table_import.sh, tools/m2/table_export.sh), it defines lane_builder,
# table_place, lane_import, lane_read_table, lane_export and lane_land and does nothing else.
set -uo pipefail
M2_LANE_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=attach.sh
. "$M2_LANE_HERE/attach.sh"
M2_ORDER='{"task":"@TASK@","line":null,"objective":null,"intent":null,"limits":null,"read_first":null,"done_means":null,"ask_when":null,"priority":@ORDER@}'
M2_LIST_ALL='{"kind":null,"tag":null,"about":null,"count":null}'

# table_place: TABLE, the place where the lane's rows stay: the vault's place, a place of no builder, in the record
# `table` beside the vault (FA), drawn once (`id`) and listed in `places`. THE MIGRATION: with no record, or a record that
# names a builder's own place (a vault whose first builder was attached before the record, its rows imported at that
# builder's place), the vault's place is drawn now; the place before is kept in `table.at-builder`, and the record
# `imported` of the rows made there is set aside in `imported.at-builder` so that `import` makes each row anew at the
# table's place (a task's caller key is its place's). The rows at the builder's place stay as they are (nothing is
# deleted); lane_builder makes each builder attached before a member at the table's place.
# ONE TABLE FOR CALLERS AT ONCE (row t02-first-attach-one-table; TEAM-02): the read, the draw and the record are one act
# under the lock table.lock beside the vault, so a second caller reads the place the first recorded; and the record is
# written whole and then put in place (a first one by a hard link, which fails when one stands: where no lock can be
# taken, a caller that lost that link takes the place the record names, never its own draw).
M2_SEAT_TABLE=${TABLE:-}   # the kit's TABLE in a builder's environment (seat_inputs), read before it is cleared
TABLE=""
builders_place() { local f; for f in "$FA"/lead-*.made; do [ -f "$f" ] && grep -qxF -- "place=$1" "$f" && return 0; done; return 1; }
table_place() {
  local fd rc
  command -v flock > /dev/null || { table_place_one; return; }
  exec {fd}>> "$FA/table.lock" || { WHY="the lock table.lock beside the vault could not be opened in $FA"; return 1; }
  flock "$fd"
  table_place_one; rc=$?
  exec {fd}>&-
  return "$rc"
}
table_place_one() {
  TABLE=$(head -1 "$FA/table" 2>/dev/null)
  if [ -n "$TABLE" ] && ! builders_place "$TABLE"; then return 0; fi
  local before=$TABLE drawn
  ask "\`id\` on A (the vault's place, the table's)" "$T/table.drawn" oa id || return 1
  TABLE=$(head -1 "$T/table.drawn")
  [ -n "$TABLE" ] || { WHY="no place for the table's rows: \`id\` drew none"; return 1; }
  ! builders_place "$TABLE" || { WHY="\`id\` drew a builder's own place for the table: $TABLE"; return 1; }
  drawn=$(mktemp "$FA/.table.XXXXXX") && printf '%s\n' "$TABLE" > "$drawn" \
    || { rm -f "${drawn:-}"; WHY="the record \`table\` beside the vault could not be written in $FA"; return 1; }
  [ -z "$before" ] || printf '%s\n' "$before" >> "$FA/table.at-builder"
  if [ -s "$FA/imported" ]; then cat "$FA/imported" >> "$FA/imported.at-builder" && rm -f "$FA/imported" || { rm -f "$drawn"; WHY="the record imported was not set aside"; return 1; }; fi
  if [ -z "$before" ] && [ ! -e "$FA/table" ]; then
    if ! ln "$drawn" "$FA/table" 2> "$T/table.ln.err"; then
      rm -f "$drawn"; TABLE=$(head -1 "$FA/table" 2>/dev/null)
      [ -n "$TABLE" ] || { WHY="the record \`table\` beside the vault was not made: $(first "$T/table.ln.err")"; return 1; }
      return 0
    fi
    rm -f "$drawn"
  else
    mv -f "$drawn" "$FA/table" || { rm -f "$drawn"; WHY="the record \`table\` beside the vault was not replaced"; return 1; }
  fi
  grep -qxF -- "$TABLE" "$FA/places" 2>/dev/null || printf '%s\n' "$TABLE" >> "$FA/places"
}

# member_at_table <builder>: a builder attached before the table's place (its record names no table, or another) is
# made a member there, and its record names it: "table=<place>"
member_at_table() {
  local f=$FA/lead-$1.made
  grep -qxF -- "table=$TABLE" "$f" && return 0
  ask "grant.give_role of member at the table's place to $1 on A" "$T/role.table" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$TABLE")" || return 1
  [ "$(jget "$T/role.table" answer)" = done ] || { WHY="grant.give_role of member at the table's place to $1 on A did not answer done: $(first "$T/role.table")"; return 1; }
  { grep -v '^table=' "$f"; printf 'table=%s\n' "$TABLE"; } > "$f.new" && mv "$f.new" "$f"
}

# roster_note <builder>: THE TABLE NAMES EVERY HOLDER (row t2-01-export-names-every-holder; TEAM2-01). The Owner's note at
# the table's place, tagged lane-builder and titled "lane builder <builder> is the person <person>": a read of the table
# with a builder's two inputs (no record beside the vault) names each holder by its builder's name from these notes, not
# its own alone, so that an import into a fresh vault gives each claim back to its claimer's seat. Written once: the record
# names it ("roster=<note>"); a builder attached before is named when it is attached again.
M2_ROSTER_LIST='{"kind":null,"tag":"lane-builder","about":null,"count":null}'
roster_note() {
  local f=$FA/lead-$1.made title="lane builder $1 is the person $LEAD" note
  grep -q '^roster=' "$f" && return 0
  ask "notes.list of the builders named at the table's place on A" "$T/roster" oa call notes.list --place "$TABLE" "$M2_ROSTER_LIST" || return 1
  note=$(unwrap < "$T/roster" | python3 -I -c 'import json, sys; print(next((json.dumps(n["note"]) for n in json.load(sys.stdin) if n.get("title") == sys.argv[1]), ""))' "$title") \
    || { WHY="notes.list of the builders named at the table's place answered no list: $(first "$T/roster")"; return 1; }
  if [ -z "$note" ]; then
    python3 -I -c '
import json, sys
print(json.dumps({"kind": "observation", "title": sys.argv[1], "text": "The builder %s of the lane'"'"'s table is the person %s: a read of the table names its claims %s." % (sys.argv[2], sys.argv[3], sys.argv[2]),
  "tags": ["lane-builder"], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
  "source": "UserStated", "written_from": [], "origin": None}))' "$title" "$1" "$LEAD" > "$T/roster.note" || { WHY="the note naming the builder $1 was not made"; return 1; }
    ask "notes.create of the note naming the builder $1 at the table's place on A" "$T/roster.nc" oa call notes.create --place "$TABLE" "$(cat "$T/roster.note")" || return 1
    note=$(unwrap < "$T/roster.nc" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["note"]))') \
      || { WHY="notes.create of the note naming the builder $1 answered no note: $(first "$T/roster.nc")"; return 1; }
  fi
  printf 'roster=%s\n' "$note" >> "$f"
}

# seat_roster_note <builder>: A BUILDER NAMES ITSELF AT THE TABLE (row t2-18-restore-at-day-size; TEAM2-01 at a day's
# size). With its two inputs (seat_inputs), the builder's own note at the table's place, tagged lane-builder and titled
# "lane builder <builder> is the person <its person>", written once: the next call finds it. A read of the table by any
# seat or by the Owner then names this builder's claims by its name, also when the Owner never attached it under that
# name here, so the latest export, whoever wrote it, gives each claim back to its claimer's seat in a fresh vault. Such a
# note counts only for the person who wrote it (a seat names itself, never another; lane_read_table).
seat_roster_note() {
  local title="lane builder $1 is the person $LEAD" note
  ask "notes.list of the builders named at the table's place as $1" "$T/roster" lead_a call notes.list --place "$TABLE" "$M2_ROSTER_LIST" || return 1
  note=$(unwrap < "$T/roster" | python3 -I -c 'import json, sys; print(next((json.dumps(n["note"]) for n in json.load(sys.stdin) if n.get("title") == sys.argv[1] and n.get("writer") == sys.argv[2]), ""))' "$title" "$LEAD") \
    || { WHY="notes.list of the builders named at the table's place answered no list: $(first "$T/roster")"; return 1; }
  [ -z "$note" ] || return 0
  python3 -I -c '
import json, sys
print(json.dumps({"kind": "observation", "title": sys.argv[1], "text": "The builder %s of the lane'"'"'s table is the person %s, by its own key: a read of the table names its claims %s." % (sys.argv[2], sys.argv[3], sys.argv[2]),
  "tags": ["lane-builder"], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
  "source": "Observed", "written_from": [], "origin": None}))' "$title" "$1" "$LEAD" > "$T/roster.note" || { WHY="the note naming the builder $1 was not made"; return 1; }
  ask "notes.create of the note naming the builder $1 at the table's place as $1" "$T/roster.nc" lead_a call notes.create --place "$TABLE" "$(cat "$T/roster.note")"
}

# lane_builder <builder>: the Owner's acts that attach one builder to the vault named by FA, PA, DOOR_A, ... (the lane's
# vault after trial_vault; a check's own vault: tools/m2/lane_attach.sh): the packs tasks and program in force; its own
# place and room (attach.sh's attach) and the role member at the table's place; its kit in attach-<builder>.txt beside
# the vault, with the table's place as its last line, and the Owner's two commands in attach-<builder>.owner.txt.
# ATTACHMENTS MADE AT ONCE (row t02-first-attach-one-table; TEAM-02): the second reads the table the first recorded
# (table_place draws under its own lock, table.lock). They need no lock of their own: an invitation takes no number of
# the Owner's sequence at the invite (row invite-number-at-accept), so the Owner's acts of one attachment may fall
# between the invite and the accept of the other's
lane_builder() { lane_builder_one "$@"; }
lane_builder_one() {
  local name=$1
  pack_in tasks && pack_in program && table_place && M2_ALSO_AT=$TABLE attach "$name" && member_at_table "$name" && roster_note "$name" && no_key_refused a && no_key_refused b || return 1
  { kit "$name" && echo "the table's place (the lane's rows: tasks.* and program.* are called at it): $TABLE"; } > "$T/kit" && kit "$name" owner > "$T/kit.owner" \
    || { WHY="the kit's lines were not printed"; return 1; }
  ( umask 077; cp "$T/kit" "$FA/attach-$name.txt"; cp "$T/kit.owner" "$FA/attach-$name.owner.txt" )
}

lane_import() {
  local name=$1 rows=$2; shift 2
  { [ -n "${PA:-}" ] || trial_vault; } && attached "$name" || return 1
  # THE VAULT IS THE RECORD (row m3-go-vault-table-is-the-record): the vault's table is the lane's record and the outside
  # table its mirror, so no import writes the vault from it; refused before anything is written (not even `imported`)
  [ "${M2_TABLE_RECORD:-$(head -1 "$FA/table-record" 2> /dev/null)}" != vault ] \
    || { WHY="THE VAULT'S TABLE IS THE RECORD (M2_TABLE_RECORD, or the record table-record beside the vault, says vault): no import writes the vault from the mirror $rows; nothing was written"; return 1; }
  # AT: the table's place, TABLE as its caller set it (the verb import and lane_builder call table_place first: on a
  # vault the rows stay at the vault's place). THE IMPORT RUNS ALONE (row lane-import-runs-alone; M2-24, M2-25, M2-30):
  # it calls no function of this file but trial_vault, attached and oa, so a caller that set no TABLE imports at the
  # place it did before the table had a place of its own: the builder's, as attached set it
  local at=${TABLE:-$COMPANY}
  local rec=$FA/imported opened=0 found=0 kept=0 wired=0 moved=0 notes=0 f id task order want pending=""
  touch "$rec"
  # the rows, in their order: "<order> <id>" a line (a row's own order when the list gives one: an export of the table)
  python3 -I -c 'import json, sys; [print(r["order"] if isinstance(r.get("order"), int) and r["order"] > 0 else n, r["id"]) for n, r in enumerate(json.load(open(sys.argv[1])), 1)]' "$rows" > "$T/ids" 2> "$T/ids.err" \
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
import hashlib, json, os, sys
rows, rec, fa, how, rid, order = sys.argv[1:7]
# A ROW OUTSIDE THE TABLE (TEAM2-10): what a claimed row waits on that is not in this import has no task here; once the
# claim stands, the row waits on the id such a task would have (01 and the sha256 of "lane row outside <id>"), which no
# task here has: a dependency the door cannot see counts as not done, so a give-back leaves the row unready
def outside_id(d): return "01" + hashlib.sha256(("lane row outside " + d).encode()).hexdigest()
listed = json.load(open(rows)); r = next(x for x in listed if x["id"] == rid); ids = {x["id"] for x in listed}
have = dict(l.split()[1:3] for l in open(rec) if l.startswith("row "))
moved = dict(l.split()[1:3] for l in open(rec) if l.startswith("moved ") and len(l.split()) > 2)
# the board writes a hand-in with a hyphen (engine_rows.py: handed-in), the export with an underscore: one state
state, kind = (r.get("state") or "open").replace("-", "_"), r.get("kind") or "build"
claimer = r.get("claimed_by") or ""
seat = bool(claimer) and os.path.isfile(os.path.join(fa, "lead-" + claimer + ".made"))
if kind == "question":
    how_now = "done" if state == "answered" else "held"
elif state in ("landed", "closed"):
    how_now = "done"
elif state in ("claimed", "handed_in"):
    how_now = "take" if seat else "held"
# A ROW THAT ENDED OR WAS GIVEN TO ONE (TEAM2-02): a cancelled or failed row is ended by the Owner as it was, never
# offered; an assigned row is assigned by the Owner to its assignee's seat when it is attached here, else held for it
elif state == "cancelled":
    how_now = "cancel"
elif state == "failed":
    how_now = "fail"
elif state == "assigned":
    how_now = "assign" if seat else "held_assign"
else:
    how_now = "open"
deps = [d for d in (r.get("depends_on") or "").split(",") if d]
inside = [d for d in deps if d in ids]
outside = list(r.get("waits_outside") or []) + [d for d in deps if d not in ids and d not in (r.get("waits_outside") or [])]
waits = [have[d] for d in inside if d in have] if how_now == "open" else []
if how_now == "done" and kind == "build":  # a done row keeps its dependencies that are done before it (they never hold a take)
    waits = [have[d] for d in inside if d in have and moved.get(d) == "Done"]
if how_now in ("cancel", "fail"):  # an ended row keeps its dependencies that stand (nothing waits for them to end it)
    waits = [have[d] for d in inside if d in have]
open_to_take = how_now in ("done", "take") or (how_now == "open" and not outside and len(waits) == len(inside))
limits = ["waits on the row " + d + " of the lane's table, not in this import" for d in outside] if how_now in ("open", "take", "held") else []
if kind == "question":  # a question is marked as one whether it is open or answered: the export reads it back as a question
    limits = ["a question of the lane's table about " + (r.get("about") or "-") + ": answered by the Owner, never taken"]
elif how_now == "held":
    limits = ["claimed outside the vault by " + claimer + ": held until it is handed back"] + limits
    # A HELD ROW KEEPS ITS PENDING HAND-IN (TEAM2-04): a row handed in on a branch at a head, its claimer not attached
    # here, carries both (and its repository) in its brief, so that the export of this vault says handed_in with them
    # and an import of that copy with the claimer attached hands it in again
    if state == "handed_in" and r.get("branch") and r.get("head"):
        limits.append("handed in outside the vault on the branch %s at %s from %s: handed in again when its claimer is attached" % (r["branch"], r["head"], r.get("repo") or ""))
    # A HELD ROW KEEPS ITS BLOCKER (TEAM3-05): a row its claimer reported blocked, the claimer not attached here, carries
    # the rows it waits on in its brief, so that the export of this vault names them as blocked_on and an import of that
    # copy with the claimer attached reports it blocked again (the third pass)
    if r.get("blocked_on"):
        limits.append("blocked outside the vault on the rows %s: reported blocked again when its claimer is attached" % ",".join(r["blocked_on"]))
elif how_now == "held_assign":
    limits = ["assigned in the lane's table to " + claimer + ": held until it is attached"]
# the attempts the export counted (TEAM-12): those before the restore are carried in the brief, and the export counts
# them with the tries made here. THE VAULT'S OWN TRIES ARE NOT CARRIED (row import-carries-vault-tries): carried = the
# table's attempts less the tries the vault holds for the task (tasks.tries, read by the second pass: its revise sets a
# row's brief once its move stands), never below 0; a row the seats claimed twice inside (2 attempts on the table, two
# tries here) carries none. At a create no try of a new task stands yet: a row done or taken here continues its last
# attempt with the import's take
held_here = sys.argv[8] if len(sys.argv) > 8 else ""
# A ROW WITH NO ORDER KEEPS NONE (row m3-table-way-back): an export names a row the table gave no order (a question asked
# inside, never put in order) with the order null; the import sets it no priority, so the way back reads it null again
prio = None if "order" in r and r["order"] is None else min(int(order), 255)
carried = max(0, (r.get("attempts") if isinstance(r.get("attempts"), int) else 0) - (int(held_here) if held_here.isdigit() else 1 if how_now in ("done", "take") else 0))
if carried and kind == "build":
    limits = limits + ["%d attempt(s) of this row before the table was restored" % carried]
# A ROW DONE WITH NO ATTEMPT (row m3-table-way-back): a row closed, landed or answered with no attempt (the look closed it
# untaken) is done here by the Owner's own take, which is no attempt of the row: its brief says so, and the export does
# not count that try, so the way back gives 0 attempts again
if how_now == "done" and not (r.get("attempts") if isinstance(r.get("attempts"), int) else 0):
    limits = limits + ["done at the import with no attempt: the import's own try is none"]
# A HAND-IN WITH NO HEAD KEEPS ITS BRANCH (row t2-03-switch-keeps-history; TEAM2-03): the board names a handed-in row's
# branch but no head and no run receipt, so no program.hand_in is made for it (none is made up from the branch); its
# claimer and branch are kept in the brief, and the export reads the row handed in on that branch while its claimer holds
# the take of the switch (or it is held for that claimer) and nothing is handed in at the door
if kind == "build" and state == "handed_in" and r.get("branch") and not r.get("head") and claimer:
    limits = limits + ["handed in outside the vault by %s on the branch %s: no head or run receipt came with it" % (claimer, r["branch"])]
# THE TRIES MADE AGAIN (row restore-keeps-try-owners-and-handover; TEAM4-02): a copy that names a row's tries (the export's
# "tries": seat, how it ended, its words) has them made again here by their own seats, so the next seat reads who held the
# row before, how that try ended and the state it left: of a row taken (its last try the claimer's open one) or done (its
# last try Done), each earlier try, when every one of them was given back by a seat attached here, is taken and given back
# with its words by that seat, before the claimer's take; a done row's last try is taken and finished by its own seat when
# it is attached here (else by the Owner, as before). The brief names the tries made so: recovered history, apart from
# the acts made since. A row whose tries no seat here can make keeps its count only (the attempts carried, as before)
seat_tries = [x for x in (r.get("tries") or []) if isinstance(x, dict)] if kind == "build" else []
def attached(s): return bool(s) and os.path.isfile(os.path.join(fa, "lead-" + s + ".made"))
last, earlier, final = (seat_tries[-1] if seat_tries else {}), None, ""
if how_now == "done" and last.get("how") == "Done":
    earlier, final = seat_tries[:-1], last.get("seat") if attached(last.get("seat")) else ""
elif how_now == "take" and last.get("how") == "open" and last.get("seat") == claimer:
    earlier = seat_tries[:-1]
again = earlier if earlier and all(x.get("how") == "GivenBack" and attached(x.get("seat")) for x in earlier) else []
if again or final:
    limits = limits + ["made again at a restore by their own seats, from the table's copy: " + ", ".join(
        "try %d by %s (%s)" % (n, x["seat"], x["how"]) for n, x in enumerate(again + ([last] if final else []), 1))]
if how == "tries":
    print(json.dumps({"again": [{"seat": x["seat"], "text": x.get("text") or ""} for x in again], "final": final}))
    sys.exit(0)
if how == "create":
    objective = r.get("question") or r.get("piece") or rid if kind == "question" else r.get("piece") or rid
    done_means = [r.get("default") or "", r.get("answer") or ""] if kind == "question" else [r.get("done") or "", r.get("expect") or ""]
    print(json.dumps({"line": rid, "role": "Task",
      "brief": {"objective": objective, "intent": "unblocks step " + (r.get("steps") or "-"),
                "limits": limits, "read_first": [], "done_means": done_means, "ask_when": []},
      "parent": None, "waits_on": waits, "due": None, "type_ref": None, "assignee": None, "open_to_take": open_to_take,
      "watch": False, "origin": None, "written_from": [], "caller_key": list(("lane row " + rid).encode())}))
    result = {"landed": "landed at " + (r.get("landed_commit") or "-") + (" from " + r["branch"] if r.get("branch") else ""), "closed": "closed in the lane's table", "answered": "answered: " + (r.get("answer") or ""),
              "failed": " ".join((r.get("why") or "failed in the lane's table").split())}.get(state, "")
    # THE REASON OF A CLOSE (row m3-table-way-back): a closed row keeps the reason it was closed with (the export's why)
    if state == "closed" and (r.get("why") or "").strip():
        result = " ".join(r["why"].split())
    print("move %s %s %s" % (how_now if how_now in ("done", "take", "cancel", "fail", "assign") else "-", claimer or "-", result), file=sys.stderr)
elif how == "block":
    # A HELD ROW KEEPS WHY IT WAITS (TEAM2-02): a claimed row its holder reported blocked is reported blocked again by
    # its claimer, on the tasks of the rows it named (an id that is no row of this table is named as it was), once its
    # take stands
    on = [have.get(x, x) for x in (r.get("blocked_on") or [])]
    if how_now == "take" and moved.get(rid) == "Taken" and on and all(on):
        print(json.dumps({"task": sys.argv[7], "on": on}))
        print("block %s %s %s" % (rid, claimer, ",".join(on)), file=sys.stderr)
elif how_now == "open":
    print(json.dumps({"task": sys.argv[7], "line": None, "objective": None, "intent": None, "limits": None, "read_first": None,
      "done_means": None, "ask_when": None, "priority": prio, "expected": None, "waits_on": waits,
      "open_to_take": open_to_take}))
    print("set %s %s %s %s" % (rid, order, "open" if open_to_take else "held", ",".join(waits) or "-"), file=sys.stderr)
elif how_now in ("take", "held", "assign", "held_assign") and kind == "build":
    # A CLAIMED ROW KEEPS ITS PREREQUISITE (TEAM-20): the tasks of the rows it depends on are wired once the claim
    # stands (a take waits for nothing: the claim was made outside, before the switch), so that a give-back leaves
    # it unready while they are open and the export names them; a take not made yet (its answer held) is wired at
    # the import that makes it. A row taken has no limit (TEAM-28: held at an import before, its claimer attached
    # since, "held" goes)
    # (TEAM2-02: an assigned row as a taken one, once its assignment stands)
    if how_now == "take" and moved.get(rid) != "Taken" or how_now == "assign" and moved.get(rid) != "Assigned":
        sys.exit(0)
    waits = [have[d] for d in inside if d in have] + ([outside_id(d) for d in outside] if how_now == "take" else [])
    print(json.dumps({"task": sys.argv[7], "line": None, "objective": None, "intent": None,
      "limits": limits if how_now in ("take", "assign") else None, "read_first": None,
      "done_means": None, "ask_when": None, "priority": prio, "expected": None, "waits_on": waits,
      "open_to_take": None}))
    print("set %s %s %s %s" % (rid, order, how_now, ",".join(waits) or "-"), file=sys.stderr)
else:  # a row done or a question keeps the table's order too (its priority), its wiring as it was made; a build row
    # done has no limit (a row held at an import before and landed since: "held" goes)
    print(json.dumps({"task": sys.argv[7], "line": None, "objective": None, "intent": None,
      "limits": limits if kind == "build" and how_now == "done" else None, "read_first": None,
      "done_means": None, "ask_when": None, "priority": prio, "expected": None, "waits_on": None,
      "open_to_take": None}))
    print("set %s %s %s -" % (rid, order, how_now), file=sys.stderr)
PY
  }
  # first pass: each row not opened yet is opened, in the order of the list; a row to be done or taken is moved
  # once (the record says "moved <id>"), a create made again answering the task as it stands
  local move claimer result state stood BY="" OWNER_TO=""
  # claimers_move <take|accept> <claimer> <task>: tasks.take or tasks.accept with the claimer's own key at the seats'
  # side of A's door
  claimers_move() { local KA=$FA/lead-$2; lead_a call "tasks.$1" --place "$at" "{\"task\":\"$3\"}"; }
  # made <what> <answer file>: A MOVE IS MADE WHEN THE GATE ANSWERED done (TEAM-23). A call carried with the answer
  # held is pending, not made: nothing is recorded as moved, so the import made again makes it (status 2); any other
  # answer is said (status 1)
  made() {
    case "$(jget "$2" answer 2> /dev/null)" in
      done) return 0 ;;
      held) pending="${pending:+$pending, }$1 ($(jget "$2" held 2> /dev/null || echo held))"; return 2 ;;
      *) WHY="$1 answered neither done nor held: $(first "$2")"; return 1 ;;
    esac
  }
  # held_to <id> <task> <whom>: A ROW HELD AT AN IMPORT BEFORE (TEAM-28: its claimer was not attached then, so it was
  # opened not open to take) is assigned by the Owner, as the task's owner, to the one who moves it now: its claimer's
  # person (<whom> a builder's name), or the task's owner itself for a row landed since (<whom> -). STATE then reads
  # Assigned and that one accepts it. Only a task that stood before this create (STOOD) and reads Open is read for it;
  # one Open and open to take is left as it is (it is taken). Status as made's.
  held_to() {
    [ "$state" = Open ] && [ "$stood" = true ] || return 0
    ask "tasks.get of the row $1 at the table's place on A" "$T/held" oa call tasks.get --place "$at" "{\"task\":\"$2\"}" || return 1
    unwrap < "$T/held" > "$T/held.json" || { WHY="tasks.get of the row $1 answered no task: $(first "$T/held")"; return 1; }
    [ "$(jget "$T/held.json" open_to_take)" = false ] || return 0
    local to
    if [ "$3" = - ]; then to=$(jget "$T/held.json" owner); else to=$(sed -n 's/^person=//p' "$FA/lead-$3.made" | head -1); fi
    [ -n "$to" ] || { WHY="the held row $1 has nobody to be assigned to: $([ "$3" = - ] && echo "tasks.get names no owner" || echo "the record lead-$3.made names no person")"; return 1; }
    ask "tasks.assign of the held row $1 to ${to:0:12} on A" "$T/assign" oa call tasks.assign --place "$at" "{\"task\":\"$2\",\"to\":\"$to\"}" || return 1
    made "the Owner's tasks.assign of the held row $1" "$T/assign" || return $?
    state=Assigned
  }
  # claimers_hand_in <claimer> <args>: program.hand_in with the claimer's own key (TEAM-11: a handed-in head stays one)
  claimers_hand_in() { local KA=$FA/lead-$1; lead_a call program.hand_in --place "$at" "$2"; }
  # claimers_finish <seat> <args>: tasks.finish with the holder seat's own key (row landed-row-done-in-vault)
  claimers_finish() { local KA=$FA/lead-$1; lead_a call tasks.finish --place "$at" "$2"; }
  # holder_of <id> <task>: A LANDED ROW A SEAT HOLDS (row landed-row-done-in-vault): the task of a row landed or closed
  # in the table reads Taken or Blocked here (taken by its claimer's seat at an import, or by the seat inside: a stage-1
  # claim), and only its holder finishes it (tasks.not_holder: the Owner's finish is refused). BY is set to the seat of
  # this vault whose person holds it (lead-<seat>.made), to "owner" when the task's owner holds it (a take of an import
  # before, its finish not made), else to "-" with OWNER_TO the task's owner, who takes it over as the done verb of the
  # lane's seats does (assigned over the take, accepted). Status 1 with WHY when the task is not read.
  holder_of() {
    BY=-; OWNER_TO=""
    ask "tasks.get of the landed row $1 at the table's place on A" "$T/held" oa call tasks.get --place "$at" "{\"task\":\"$2\"}" || return 1
    unwrap < "$T/held" > "$T/held.json" || { WHY="tasks.get of the landed row $1 answered no task: $(first "$T/held")"; return 1; }
    local who f; who=$(jget "$T/held.json" holder 2> /dev/null || :); OWNER_TO=$(jget "$T/held.json" owner 2> /dev/null || :)
    [ -n "$who" ] && [ "$who" != null ] || return 0
    [ "$who" != "$OWNER_TO" ] || { BY=owner; return 0; }
    for f in "$FA"/lead-*.made; do
      [ -f "$f" ] && grep -qxF -- "person=$who" "$f" && { BY=$(basename "$f" .made); BY=${BY#lead-}; return 0; }
    done
    return 0
  }
  # claimers_wait <claimer> <args>: tasks.wait with the claimer's own key (TEAM2-02: a held row keeps why it waits)
  claimers_wait() { local KA=$FA/lead-$1; lead_a call tasks.wait --place "$at" "$2"; }
  # tries_again <id> <task>: THE TRIES MADE AGAIN (row restore-keeps-try-owners-and-handover; TEAM4-02), on a task made
  # now: each earlier try the copy names (args tries) taken and given back with its words by its own seat, in order;
  # AGAIN_FINAL is the seat that takes a done row's last try and finishes it (none: the Owner, as before). Status as made's
  claimers_give_back() { local KA=$FA/lead-$1; lead_a call tasks.give_back --place "$at" "$2"; }
  AGAIN_FINAL=""
  tries_again() {
    local n i seat back
    args tries "$1" 0 > "$T/again" 2> "$T/again.err" || { WHY="the tries of the row $1 are not read from $rows: $(first "$T/again.err")"; return 1; }
    AGAIN_FINAL=$(jget "$T/again" final 2> /dev/null || :)
    n=$(python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1]))["again"]))' "$T/again") || { WHY="the tries of the row $1 are not read"; return 1; }
    for ((i = 0; i < n; i++)); do
      seat=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["again"][int(sys.argv[2])]["seat"])' "$T/again" "$i")
      ask "tasks.take of the row $1's try $((i + 1)) again by its seat $seat on A" "$T/retake" claimers_move take "$seat" "$2" || return 1
      made "the take of the row $1's try $((i + 1)) again by its seat $seat" "$T/retake" || return $?
      back=$(unwrap < "$T/retake" | python3 -I -c 'import json, sys; t = json.load(sys.stdin); a = json.load(open(sys.argv[1]))["again"][int(sys.argv[2])]
print(json.dumps({"task": sys.argv[3], "text": a["text"], "attempt": t.get("attempt")}))' "$T/again" "$i" "$2") \
        || { WHY="the take of the row $1's try $((i + 1)) again answered no try: $(first "$T/retake")"; return 1; }
      ask "tasks.give_back of the row $1's try $((i + 1)) again by its seat $seat on A" "$T/reback" claimers_give_back "$seat" "$back" || return 1
      made "the give-back of the row $1's try $((i + 1)) again by its seat $seat" "$T/reback" || return $?
    done
    [ "$n" = 0 ] || printf 'tries-again %s %s\n' "$1" "$n" >> "$rec"
  }
  # A ROW ALREADY MOVED IS REPAIRED BY A LATER IMPORT (row t3-04-import-repairs-moved-row; TEAM3-04): a row moved here
  # before is kept as it is, unless the list now says more of it: taken here and landed or closed since, it is finished
  # now; taken here and handed in since on a branch at a head (from a repository) that the door does not hold, the three
  # of them as the list names them, its claimer hands it in now.
  # What its brief carries (the attempts before, the branch of a hand-in with no head) is revised by the second pass.
  # claimer_holds_hand_in <task> <claimer>: the claimer's seat holds the task (Taken or Blocked) and the landing read into
  # $T/handed was handed in under the try that stands (row vault-takes-second-hand-in: a head the door holds from a try
  # given back since, the row Open or taken again, is handed in again by the claimer, who takes it first when it is Open)
  claimer_holds_hand_in() {
    oa call tasks.get --place "$at" "{\"task\":\"$1\"}" > "$T/holds" 2> /dev/null || return 1
    unwrap < "$T/holds" > "$T/holds.json" 2> /dev/null && unwrap < "$T/handed" > "$T/handed.json" 2> /dev/null || return 1
    python3 -I - "$T/holds.json" "$T/handed.json" "$(sed -n 's/^person=//p' "$FA/lead-$2.made" 2> /dev/null | head -1)" <<'PY'
import json, sys
t, l, person = json.load(open(sys.argv[1])), json.load(open(sys.argv[2])), sys.argv[3]
sys.exit(0 if person and t.get("state") in ("Taken", "Blocked") and t.get("holder") == person
         and (not l.get("attempt") or l.get("attempt") == t.get("attempt")) else 1)
PY
  }
  local was again
  while read -r order id; do
    was=$(sed -n "s/^moved $id \([^ ]*\).*/\1/p" "$rec" | tail -1)
    if [ -n "$was" ] && [ "$was" != Taken ]; then kept=$((kept + 1)); continue; fi
    args create "$id" "$order" > "$T/args" 2> "$T/args.err" || { WHY="the row $id is not read from $rows: $(first "$T/args.err")"; return 1; }
    read -r _ move claimer result < "$T/args.err"
    if [ -n "$was" ]; then
      again=""
      if [ "$move" = done ]; then again=1
      elif [ "$move" = take ]; then
        # THE WHOLE HAND-IN IS COMPARED (row import-compares-the-whole-hand-in; TEAM4-04): the hand-in the list names (its
        # branch, repository and head) against the one the door holds, and its try and holder (claimer_holds_hand_in); a
        # branch renamed at the same head, or another repository, is handed in again, an equal hand-in is left alone
        again=$(python3 -I -c 'import json, sys; r = next(x for x in json.load(open(sys.argv[1])) if x["id"] == sys.argv[2]); print(json.dumps([r.get("branch") or "", r.get("repo") or "", r["head"]]) if (r.get("state") or "").replace("-", "_") == "handed_in" and r.get("branch") and r.get("head") else "")' "$rows" "$id")
        if [ -n "$again" ]; then
          task=$(sed -n "s/^row $id \([^ ]*\) .*/\1/p" "$rec" | tail -1)
          if oa call program.landing --place "$at" "\"$task\"" > "$T/handed" 2> /dev/null \
              && unwrap < "$T/handed" | python3 -I -c 'import json, sys; l = json.load(sys.stdin); sys.exit(0 if [l.get("branch") or "", l.get("repo") or "", l.get("head") or ""] == json.loads(sys.argv[1]) else 1)' "$again" 2> /dev/null \
              && claimer_holds_hand_in "$task" "$claimer"; then
            again=""
          fi
        fi
      fi
      [ -n "$again" ] || { kept=$((kept + 1)); continue; }
    fi
    if grep -q "^row $id " "$rec" && [ "$move" = - ]; then kept=$((kept + 1)); continue; fi
    ask "tasks.create of the row $id at the table's place on A" "$T/open" oa call tasks.create --place "$at" "$(cat "$T/args")" || return 1
    task=$(unwrap < "$T/open" > "$T/open.json" && jget "$T/open.json" task) || { WHY="tasks.create of the row $id answered no task: $(first "$T/open")"; return 1; }
    state=$(jget "$T/open.json" state 2> /dev/null || :); stood=$(jget "$T/open.json" already_stood 2> /dev/null || :)
    if grep -q "^row $id " "$rec"; then kept=$((kept + 1))
    else
      printf 'row %s %s %s\n' "$id" "$task" "$(date '+%F %T')" >> "$rec"
      if [ "$stood" = true ]; then found=$((found + 1)); else opened=$((opened + 1)); fi
    fi
    [ "$move" != - ] || continue
    local rc=0
    # THE TRIES MADE AGAIN (TEAM4-02): on a task made now, before the claimer's take or the finish
    AGAIN_FINAL=""
    if [ "$stood" != true ] && [ "$state" = Open ] && { [ "$move" = take ] || [ "$move" = done ]; }; then
      tries_again "$id" "$task"; rc=$?
      [ "$rc" != 1 ] || return 1
      [ "$rc" = 0 ] || continue
    fi
    if [ "$move" = done ] && [ "$state" != Done ]; then
      held_to "$id" "$task" -; rc=$?
      [ "$rc" != 1 ] || return 1
      # A LANDED ROW A SEAT HOLDS (row landed-row-done-in-vault): finished by its holder seat, with the landing's commit
      # as its result: its claimer's try ends Done. One held by no seat here is taken over by the Owner first
      BY=owner
      # (TEAM4-02: a done row whose last try the copy names as its seat's, that seat attached here, is taken by that seat
      # and finished by it below, as its holder)
      if [ "$rc" = 0 ] && [ -n "$AGAIN_FINAL" ] && [ "$state" = Open ]; then
        ask "tasks.take of the done row $id's last try again by its seat $AGAIN_FINAL on A" "$T/take" claimers_move take "$AGAIN_FINAL" "$task" || return 1
        made "the take of the done row $id's last try again by its seat $AGAIN_FINAL" "$T/take"; rc=$?
        [ "$rc" = 0 ] && state=Taken
      fi
      if [ "$rc" = 0 ] && { [ "$state" = Taken ] || [ "$state" = Blocked ]; }; then
        holder_of "$id" "$task" || return 1
        if [ "$BY" = - ]; then
          [ -n "$OWNER_TO" ] || { WHY="the landed row $id reads $state, held by no seat here, and its task names no owner to take it over"; return 1; }
          ask "tasks.assign of the landed row $id to its owner over the take on A" "$T/assign" oa call tasks.assign --place "$at" "{\"task\":\"$task\",\"to\":\"$OWNER_TO\"}" || return 1
          made "the Owner's tasks.assign of the landed row $id over the take" "$T/assign"; rc=$?
          state=Assigned; BY=owner
        fi
      fi
      if [ "$rc" = 0 ] && [ "$BY" != owner ]; then
        ask "tasks.finish of the landed row $id by its holder $BY on A" "$T/finish" claimers_finish "$BY" \
          "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "attempt": None, "result": sys.argv[2], "behind": None, "judged": None}))' "$task" "$result")" || return 1
        made "the finish of the landed row $id by its holder $BY" "$T/finish"; rc=$?
        [ "$rc" = 0 ] && state=Done
      fi
      if [ "$state" = Done ]; then :
      elif [ "$rc" = 0 ] && [ "$state" = Assigned ]; then
        ask "tasks.accept of the landed row $id on A" "$T/take" oa call tasks.accept --place "$at" "{\"task\":\"$task\"}" || return 1
        made "the Owner's tasks.accept of the landed row $id" "$T/take"; rc=$?
      elif [ "$rc" = 0 ] && [ "$state" != Taken ]; then
        ask "tasks.take of the landed row $id on A" "$T/take" oa call tasks.take --place "$at" "{\"task\":\"$task\"}" || return 1
        made "the Owner's tasks.take of the landed row $id" "$T/take"; rc=$?
      fi
      if [ "$rc" = 0 ] && [ "$BY" = owner ]; then
        ask "tasks.finish of the landed row $id on A" "$T/finish" oa call tasks.finish --place "$at" \
          "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "attempt": None, "result": sys.argv[2], "behind": None, "judged": None}))' "$task" "$result")" || return 1
        made "the Owner's tasks.finish of the landed row $id" "$T/finish"; rc=$?
      fi
      state=Done
    elif [ "$move" = take ] && [ "$state" != Taken ]; then
      held_to "$id" "$task" "$claimer"; rc=$?
      [ "$rc" != 1 ] || return 1
      if [ "$rc" = 0 ] && [ "$state" = Assigned ]; then
        ask "tasks.accept of the claimed row $id by its claimer $claimer on A" "$T/take" claimers_move accept "$claimer" "$task" || return 1
        made "the accept of the claimed row $id by its claimer $claimer" "$T/take"; rc=$?
      elif [ "$rc" = 0 ]; then
        ask "tasks.take of the claimed row $id by its claimer $claimer on A" "$T/take" claimers_move take "$claimer" "$task" || return 1
        made "the take of the claimed row $id by its claimer $claimer" "$T/take"; rc=$?
      fi
      state=Taken
    # A ROW THAT ENDED OR WAS GIVEN TO ONE (TEAM2-02): the Owner's own act, as the table holds it, on a task that reads
    # Open (made now, or held at an import before); one that moved since is left as it reads
    elif [ "$move" = cancel ] && [ "$state" = Open ]; then
      ask "tasks.cancel of the cancelled row $id on A" "$T/take" oa call tasks.cancel --place "$at" "{\"task\":\"$task\",\"text\":\"\"}" || return 1
      made "the Owner's tasks.cancel of the cancelled row $id" "$T/take"; rc=$?
      state=Cancelled
    elif [ "$move" = fail ] && [ "$state" = Open ]; then
      ask "tasks.fail of the failed row $id on A" "$T/take" oa call tasks.fail --place "$at" \
        "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "text": sys.argv[2]}))' "$task" "$result")" || return 1
      made "the Owner's tasks.fail of the failed row $id" "$T/take"; rc=$?
      state=Failed
    elif [ "$move" = assign ] && [ "$state" = Open ]; then
      local to; to=$(sed -n 's/^person=//p' "$FA/lead-$claimer.made" | head -1)
      [ -n "$to" ] || { WHY="the assigned row $id has nobody to be assigned to: the record lead-$claimer.made names no person"; return 1; }
      ask "tasks.assign of the assigned row $id to its assignee $claimer on A" "$T/take" oa call tasks.assign --place "$at" "{\"task\":\"$task\",\"to\":\"$to\"}" || return 1
      made "the Owner's tasks.assign of the assigned row $id to $claimer" "$T/take"; rc=$?
      state=Assigned
    fi
    [ "$rc" = 0 ] || { [ "$rc" = 2 ] && continue; return 1; }
    if [ "$move" = take ]; then
      local handin; handin=$(python3 -I -c 'import json, sys; r = next(x for x in json.load(open(sys.argv[1])) if x["id"] == sys.argv[2]); print(json.dumps({"work": sys.argv[3], "repo": r.get("repo") or "", "branch": r.get("branch") or "", "head": r.get("head") or ""}) if (r.get("state") or "").replace("-", "_") == "handed_in" and r.get("branch") and r.get("head") else "")' "$rows" "$id" "$task")
      if [ -n "$handin" ]; then
        ask "program.hand_in of the handed-in row $id by its claimer $claimer on A" "$T/handin" claimers_hand_in "$claimer" "$handin" || return 1
        made "the hand-in of the handed-in row $id by its claimer $claimer" "$T/handin" || { [ "$?" = 2 ] && continue; return 1; }
      fi
    fi
    printf 'moved %s %s\n' "$id" "${state:-moved}" >> "$rec"; moved=$((moved + 1))
  done < "$T/ids"
  # A RESTORE KEEPS A LANDING (TEAM2-05): a claimed row whose copy carries a landing (its branch and landed commit: a
  # row landed and not finished yet, as a refused finish leaves it, TEAM-15) has that landing kept under its task, as
  # the Owner (program.restore_landing): program.landing reads it landed and the export names it again. Each
  # is kept once (the record says "landing <id>")
  local landings=0 lid lbranch lcommit ltask
  python3 -I -c '
import json, sys
for r in json.load(open(sys.argv[1])):
    if (r.get("kind") or "build") == "build" and (r.get("state") or "").replace("-", "_") == "claimed" and r.get("branch") and r.get("landed_commit"):
        print(r["id"], r["branch"], r["landed_commit"])' "$rows" > "$T/landings" 2> "$T/landings.err" \
    || { WHY="the landings of $rows are not read: $(first "$T/landings.err")"; return 1; }
  while read -r lid lbranch lcommit; do
    grep -q "^landing $lid " "$rec" && continue
    ltask=$(sed -n "s/^row $lid \([^ ]*\) .*/\1/p" "$rec" | tail -1)
    [ -n "$ltask" ] || continue
    ask "program.restore_landing of the row $lid at $lcommit from $lbranch on A" "$T/relanding" oa call program.restore_landing --place "$at" \
      "$(python3 -I -c 'import json, sys; print(json.dumps(dict(zip(("work", "branch", "commit"), sys.argv[1:]))))' "$ltask" "$lbranch" "$lcommit")" || return 1
    made "the Owner's program.restore_landing of the row $lid" "$T/relanding" || { [ "$?" = 2 ] && continue; return 1; }
    printf 'landing %s %s %s\n' "$lid" "$lcommit" "$lbranch" >> "$rec"; landings=$((landings + 1))
  done < "$T/landings"
  # second pass: each row's order and wiring, where the record does not hold them as they are now. The record of a revise
  # names the call whole (the first 12 of its sha256 last), so a later import whose brief says more of a row (TEAM3-04:
  # the attempts before, the branch of a hand-in with no head) revises it again, and one that says the same does not
  # THE TRIES THE VAULT HOLDS (row import-carries-vault-tries): a row moved here (done, taken or assigned) has its tries
  # read (tasks.tries), and its brief carries the table's attempts less them; a Done row's count no longer changes, so the
  # record keeps it ("tries <id> <n>") and a later import reads it there
  local tried
  while read -r order id; do
    task=$(sed -n "s/^row $id \([^ ]*\) .*/\1/p" "$rec" | tail -1)
    tried=$(sed -n "s/^tries $id \([0-9]*\)$/\1/p" "$rec" | tail -1)
    if [ -n "$task" ] && [ -z "$tried" ] && grep -qE "^moved $id (Done|Taken|Assigned)$" "$rec"; then
      ask "tasks.tries of the row $id at the table's place on A" "$T/tries" oa call tasks.tries --place "$at" "{\"task\":\"$task\"}" || return 1
      read -r tried state < <(unwrap < "$T/tries" | python3 -I -c 'import json, sys; d = json.load(sys.stdin); print(len(d["tries"] or []), d.get("state") or "-")' 2> /dev/null) \
        && [ -n "$tried" ] || { WHY="tasks.tries of the row $id answered no tries: $(first "$T/tries")"; return 1; }
      [ "$state" != Done ] || printf 'tries %s %s\n' "$id" "$tried" >> "$rec"
    fi
    args revise "$id" "$order" "$task" "$tried" > "$T/args" 2> "$T/want" || { WHY="the row $id is not read from $rows: $(first "$T/want")"; return 1; }
    want=$(cat "$T/want")
    [ -n "$want" ] || continue
    want="$want $(sha256sum < "$T/args" | cut -c1-12)"
    if [ "$(grep "^set $id " "$rec" | tail -1)" = "$want" ]; then continue; fi
    ask "tasks.revise of the row $id to its order $order and its wiring" "$T/order" oa call tasks.revise --place "$at" "$(cat "$T/args")" || return 1
    # A REVISE ANSWERED held IS NOT SET (TEAM2-09), as a move of the first pass is not made: it is pending, nothing
    # of it is recorded, and the import run again makes it
    if [ "$(jget "$T/order" answer 2> /dev/null)" = held ]; then
      pending="${pending:+$pending, }the Owner's tasks.revise of the row $id ($(jget "$T/order" held 2> /dev/null || echo held))"; continue
    fi
    printf '%s\n' "$want" >> "$rec"
    wired=$((wired + 1))
  done < "$T/ids"
  # third pass: A HELD ROW KEEPS WHY IT WAITS (TEAM2-02): a claimed row the table names blocked is reported blocked
  # again by its claimer (tasks.wait with its own key, once every row it names stands here), once; the record says
  # "blocked <id> ..."
  local blocked=0 on
  while read -r order id; do
    grep -q "^blocked $id " "$rec" && continue
    task=$(sed -n "s/^row $id \([^ ]*\) .*/\1/p" "$rec" | tail -1)
    [ -n "$task" ] || continue
    args block "$id" "$order" "$task" > "$T/args" 2> "$T/want" || { WHY="the row $id is not read from $rows: $(first "$T/want")"; return 1; }
    read -r _ _ claimer on < "$T/want" || continue
    ask "tasks.wait of the blocked row $id by its claimer $claimer on A" "$T/wait" claimers_wait "$claimer" "$(cat "$T/args")" || return 1
    made "the wait of the blocked row $id by its claimer $claimer" "$T/wait" || { [ "$?" = 2 ] && continue; return 1; }
    printf 'blocked %s %s\n' "$id" "$on" >> "$rec"; blocked=$((blocked + 1))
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
  WHY="at the table's place (world $(jget <(echo "$at") world | cut -c1-12)) of the vault ${A_VAULT:0:12}: $opened row(s) opened now, $found found standing by their row id, $kept opened before, $moved done or taken now, $wired ordered or wired now, $blocked reported blocked again now; every row of the list stands inside;$([ "$landings" = 0 ] || echo " $landings landing(s) of rows not finished kept now;") $notes note(s) written now ($(grep -c '^note ' "$rec" || :) recorded)"
  # a move whose answer is held is not made: the import is not whole until it is (run it again once it is answered)
  [ -z "$pending" ] || { WHY="$WHY; NOT MADE YET, its answer held (pending): $pending; nothing of it is recorded as moved: run the import again once it is answered"; return 1; }
  return 0
}

# at_table <args...>: a call at the table's place: with a builder's two inputs (seat_inputs) the builder's own at the seats'
# side, else the Owner's at A's door
SEAT_ONLY=""; SEAT_WHO=""; SEAT_NAMED=""
at_table() { if [ -n "$SEAT_ONLY" ]; then lead_a "$@"; else oa "$@"; fi; }

# lane_read_table <out>: THE DOOR'S READ OF THE TABLE, as the Owner at A's door at the table's place (TABLE): every task
# there, page after page, with its brief's priority, its tries and the landing kept under its work id (program.landing),
# written to <out> as one JSON list in the form `rows` prints (so `import` takes it as it is), each row with its order,
# attempts and branch beside: id, kind, state, order, piece, steps, done, expect, depends_on, attempts, claimed_by,
# branch, landed_commit, question, about, default, answer, waits_outside. The rows with an order first, by it; then the
# rest by id. A row with no landing and no result keeps the branch the newest given-back state names in its line
# "branch: <branch> at <commit>" (row m3-handover-to-next-seat). A ROW THE DOOR COULD NOT READ (a page's `unreadable`, row t19-22-export-true; TEAM-22): the read is not the
# whole table, and it fails by name, so that no export is published from it (a missing row and an empty table would read
# alike at the restore).
# ONE MOMENT OF THE TABLE (row t2-06-export-one-moment; TEAM2-06): the list, the briefs, the tries and the landings are
# separate calls, and a move between them (a take after the list, before the tries) would publish a row that never was.
# So the list is read again after the rows' own reads: a row whose list entry changed between the two lists, or whose
# tries answer a state or a try the newer list does not give, is read again, and the list once more after it, until two
# lists in a row agree and every row's tries agree with them. Each row then reads as it stood at that last list. A table
# that keeps changing under M2_READ_ROUNDS (20) such rounds publishes nothing and says so.
lane_list_pages() {
  local d=$1 after=null n=0 nx un unread=0
  rm -rf "$d"; mkdir -p "$d"
  while :; do
    ask "tasks.list at the table's place on A" "$d/list.$n" at_table call tasks.list --place "$TABLE" "{\"asked\":null,\"origin\":null,\"role\":null,\"live_only\":false,\"count\":0,\"after\":$after,\"ready_only\":false}" || return 1
    read -r un nx < <(python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); print(int(d.get("unreadable") or 0), d.get("next") or "")' "$d/list.$n") \
      && [ -n "$un" ] || { WHY="tasks.list at the table's place answered no list: $(first "$d/list.$n")"; return 1; }
    unread=$((unread + un))
    [ -n "$nx" ] || break
    after="\"$nx\""; n=$((n + 1)); [ "$n" -lt 400 ] || { WHY="tasks.list at the table's place did not end in 400 pages"; return 1; }
  done
  [ "$unread" = 0 ] || { WHY="the door reports $unread row(s) at the table's place that it could not read (tasks.list: unreadable $unread): the read is not the whole table, and nothing is published from it"; return 1; }
  python3 -I -c '
import glob, json, sys
for f in sorted((f for f in glob.glob(sys.argv[1] + "/list.*") if f.rsplit(".", 1)[1].isdigit()), key=lambda f: int(f.rsplit(".", 1)[1])):
    d = json.load(open(f)); d = d.get("output", d)
    for (_, t) in d["tasks"]:
        if t.get("role") not in ("Ask", "Checkin"): print(t["task"])' "$d" > "$d/ids" || { WHY="the tasks at the table's place do not read"; return 1; }
}

# lane_rows_moved <list before> <list now> <rows' reads>: the ids of the rows to read again: each row of the newer list
# that the list before did not give as it gives it now, or whose tries (read between the two lists) answer another state,
# or not the try the newer list names as held
lane_rows_moved() {
  python3 -I - "$1" "$2" "$3" <<'PY'
import glob, json, sys
def output(f):
    try: x = json.load(open(f))
    except Exception: return None
    return x.get("output", x) if isinstance(x, dict) else x
def listed(d):
    files = sorted((f for f in glob.glob(d + "/list.*") if f.rsplit(".", 1)[1].isdigit()), key=lambda f: int(f.rsplit(".", 1)[1]))
    return {t["task"]: t for f in files for (_, t) in output(f)["tasks"]}
before, now, rows = listed(sys.argv[1]), listed(sys.argv[2]), sys.argv[3]
for task, t in now.items():
    if t.get("role") in ("Ask", "Checkin"):  # a question asked inside is no row: no brief, tries or landing read
        continue
    tries = output(rows + "/tries." + task)
    held = t.get("attempt")
    if (json.dumps(before.get(task), sort_keys=True) != json.dumps(t, sort_keys=True) or not isinstance(tries, dict)
            or tries.get("state") != t.get("state")
            or (held is not None and held not in [x.get("attempt") for x in tries.get("tries") or []])
            or json.dumps(output(rows + "/landing." + task), sort_keys=True) != json.dumps(output(rows + "/again." + task), sort_keys=True)):
        print(task)
PY
}

# lane_read_landing <task> <file>: the landing kept under the row's work id (program.landing) written to <file>, empty
# when nothing is handed in under it
lane_read_landing() {
  if ! at_table call program.landing --place "$TABLE" "\"$1\"" > "$2" 2> "$2.err"; then
    grep -q 'program.not_handed_in' "$2.err" "$2" \
      || { WHY="program.landing of $1 at the table's place on A was refused: $(first "$2.err" "$2")"; return 1; }
    : > "$2"
  fi
}

# THE LANDINGS ARE OF THE SAME MOMENT (row t3-03-05-backup-keeps-table; TEAM3-03): a hand-in revised while the rows are
# read changes no task list, so the lists alone would publish one row's old hand-in beside another's new one, a pair
# that never stood. So every row's landing is read again after the newer list, and a row whose landing changed between
# its read and that second read is read again with the rows that moved: a row's landing published stood unchanged from
# its read until after the last row's read, so all of them stood at one instant.
lane_read_table() {
  local out=$1 task d=$T/door round=0
  rm -rf "$d"; mkdir -p "$d"
  lane_list_pages "$d/list" || return 1
  cp "$d/list/ids" "$d/stale"
  while :; do
    while read -r task; do
      ask "tasks.brief of $task at the table's place on A" "$d/brief.$task" at_table call tasks.brief --place "$TABLE" "{\"task\":\"$task\",\"revision\":0}" || return 1
      ask "tasks.tries of $task at the table's place on A" "$d/tries.$task" at_table call tasks.tries --place "$TABLE" "{\"task\":\"$task\"}" || return 1
      lane_read_landing "$task" "$d/landing.$task" || return 1
    done < "$d/stale"
    lane_list_pages "$d/again" || return 1
    while read -r task; do lane_read_landing "$task" "$d/again.$task" || return 1; done < "$d/again/ids"
    lane_rows_moved "$d/list" "$d/again" "$d" > "$d/stale" 2> "$T/door.err" || { WHY="the two reads of the table do not compare: $(first "$T/door.err")"; return 1; }
    rm -rf "$d/list"; mv "$d/again" "$d/list"
    [ -s "$d/stale" ] || break
    round=$((round + 1))
    [ "$round" -lt "${M2_READ_ROUNDS:-20}" ] || { WHY="the table changed under each of $round reads (rows read again: $(head -c 200 "$d/stale" | tr '\n' ' ')): no read gives one moment of it, and nothing is published"; return 1; }
  done
  # the builders the Owner named at the table's place (roster_note): every holder by its name, with two inputs too
  at_table call notes.list --place "$TABLE" "$M2_ROSTER_LIST" > "$d/roster" 2> "$d/roster.err" || : > "$d/roster"
  python3 -I - "$d" "$FA" "$out" "$SEAT_WHO" "${EXPORT_LANDED:-}" 2> "$T/door.err" <<'PY' || { WHY="the door's read of the table was not written: $(first "$T/door.err")"; return 1; }
import glob, hashlib, json, os, re, sys
d, fa, out = sys.argv[1:4]
# the hand-in a landing's close published, when this read is that close's export (EXPORT_LANDED, lane_export)
published = dict(zip(("work", "commit", "branch", "head", "try"), (sys.argv[5].split("\t") if len(sys.argv) > 5 else []) + [""] * 5))
def output(f):
    try: x = json.load(open(f))
    except Exception: return None
    return x.get("output", x) if isinstance(x, dict) else x
who = {}  # person id -> builder name, from the attachments beside the vault
for f in (glob.glob(os.path.join(fa, "lead-*.made")) if fa else []):
    p = [l.split("=", 1)[1].strip() for l in open(f) if l.startswith("person=")]
    if p: who[p[0]] = os.path.basename(f)[len("lead-"):-len(".made")]
if not fa and len(sys.argv) > 4 and "=" in sys.argv[4]:  # a builder's own read (seat_inputs): no record beside it, its own name
    who[sys.argv[4].split("=", 1)[0]] = sys.argv[4].split("=", 1)[1]
tasks = [t for f in sorted((f for f in glob.glob(d + "/list/list.*") if f.rsplit(".", 1)[1].isdigit()), key=lambda f: int(f.rsplit(".", 1)[1])) for (_, t) in output(f)["tasks"]]
# every other holder by the Owner's notes naming the builders at the table's place (TEAM2-01): a note counts only when
# the owner of the table's rows wrote it and nobody else edited it
owners, ROSTER = {t.get("owner") for t in tasks if t.get("owner")}, re.compile(r"^lane builder (\S+) is the person (\S+)$")
roster = [(m, n) for n in (output(d + "/roster") if isinstance(output(d + "/roster"), list) else [])
          for m in [ROSTER.match(n.get("title") or "")] if m and "lane-builder" in (n.get("tags") or []) and n.get("editor", n.get("writer")) == n.get("writer")]
for m, n in roster:
    if n.get("writer") in owners:
        who.setdefault(m.group(2), m.group(1))
# a builder that named itself (seat_roster_note; row t2-18-restore-at-day-size): its own note names its own person, never
# another; it names a person no attachment and no note of the Owner names, by a name nobody else is known by, and a name
# two persons gave themselves names neither
selfnamed = {}
for m, n in roster:
    if n.get("writer") not in owners and n.get("writer") == m.group(2):
        selfnamed.setdefault(m.group(1), set()).add(m.group(2))
known = set(who.values())
for name, persons in selfnamed.items():
    if len(persons) == 1 and name not in known:
        who.setdefault(next(iter(persons)), name)
line = {t["task"]: t["line"] for t in tasks}
QUESTION = re.compile(r"^a question of the lane's table about (.*): answered by the Owner, never taken$")
OUTSIDE = re.compile(r"^waits on the row (.*) of the lane's table, not in this import$")
HELD = re.compile(r"^claimed outside the vault by (.*): held until it is handed back$")
ASSIGNED_HELD = re.compile(r"^assigned in the lane's table to (.*): held until it is attached$")
HANDIN = re.compile(r"^handed in outside the vault on the branch (\S+) at (\S+) from (.*): handed in again when its claimer is attached$")
CARRIED = re.compile(r"^([0-9]+) attempt\(s\) of this row before the table was restored$")
HANDED = re.compile(r"^handed in outside the vault by (\S+) on the branch (\S+): no head or run receipt came with it$")
BLOCKED_HELD = re.compile(r"^blocked outside the vault on the rows (\S+): reported blocked again when its claimer is attached$")
NO_ATTEMPT = "done at the import with no attempt: the import's own try is none"
# THE SAME SEAT GOES ON (row vault-takes-second-hand-in): the lane's table counts a claim again by the session that claimed
# the row before as the same attempt (engine_rows.py, claim). So a try given back as the table reopens the row (the relay
# gives such a give-back the text "reopened on the lane's table: <why>") and then taken next by the same person continues
# that attempt; every other try is an attempt of its own, as before (TEAM-12)
REOPENED = "reopened on the lane's table"
def attempts_of(tries):
    n, last = 0, None
    for x in tries:
        ended = (last or {}).get("ended") or {}
        if not (last and x.get("by") == last.get("by") and ended.get("how") == "GivenBack" and (ended.get("text") or "").startswith(REOPENED)):
            n += 1
        last = x
    return n
rows = []
for t in tasks:
    # A QUESTION ASKED INSIDE (row m3-look-cycle-inside): a builder's tasks.ask on its row is no row of the table; the
    # open questions are read with tasks.questions, and the stuck view counts one as the row's open question
    if t.get("role") in ("Ask", "Checkin"):
        continue
    brief = output(d + "/brief." + t["task"]) or {}
    b = brief.get("brief") or t.get("brief") or {}
    limits, means = b.get("limits") or [], (b.get("done_means") or []) + ["", ""]
    about = next((m.group(1) for m in map(QUESTION.match, limits) if m), None)
    outside = [m.group(1) for m in map(OUTSIDE.match, limits) if m]
    held = next((m.group(1) for m in map(HELD.match, limits) if m), None)
    held_for = next((m.group(1) for m in map(ASSIGNED_HELD.match, limits) if m), None)
    handin = next((m.groups() for m in map(HANDIN.match, limits) if m), None)
    carried = sum(int(m.group(1)) for m in map(CARRIED.match, limits) if m)
    handed = next((m.groups() for m in map(HANDED.match, limits) if m), None)
    blocked_held = next((m.group(1).split(",") for m in map(BLOCKED_HELD.match, limits) if m), [])
    result = (t.get("result") or {}).get("text") or ""
    landing = output(d + "/landing." + t["task"]) or {}
    tries = output(d + "/tries." + t["task"]) or {}
    # THE TRIES THEMSELVES (row restore-keeps-try-owners-and-handover; TEAM4-02): the count is not the record. Every try of
    # a builder named here, in its order: its seat's name, how it ended ("open" for the try that stands) and the words it
    # left (a give-back's state, a finish's result), so that a restore makes them again by their seats. The Owner's own
    # tries (an import's take of a done row) and a person named nowhere here are left out: no seat makes those again
    seat_tries = [{"seat": who[x["by"]], "how": (x.get("ended") or {}).get("how") or "open", "text": (x.get("ended") or {}).get("text") or ""}
                  for x in sorted(tries.get("tries") or [], key=lambda x: x.get("number") or 0) if x.get("by") in who and x.get("by") != t.get("owner")]
    # a Blocked row is held by its builder as a Taken one is (TEAM-10)
    done, taken = t["state"] == "Done", t["state"] in ("Taken", "Blocked")
    m = re.match(r"^landed at (\S+)(?: from (\S+))?$", result)
    # THE COMMIT AND ITS BRANCH ARE ONE PAIR (row close-only-the-published-hand-in; TEAM4-01): a landing that names its
    # commit gives both; else the row's result ("landed at <commit> from <branch>") gives both; never the branch of a
    # hand-in that stands since (handed in, no commit) beside the commit of the one that landed before it
    if landing.get("commit"):
        commit, branch = landing["commit"], landing.get("branch") or ""
    elif m:
        commit, branch = (m.group(1) if m.group(1) != "-" else ""), m.group(2) or landing.get("branch") or ""
    elif published["work"] == t["task"] and published["commit"] and landing.get("reads") in ("landing", "landed") \
            and landing.get("branch") == published["branch"] \
            and not (published["head"] and landing.get("head") and landing.get("head") != published["head"]) \
            and not (published["try"] and landing.get("attempt") and landing.get("attempt") != published["try"]):
        # THE COMMIT THE CLOSE PUBLISHED (row replay-export-commit-of-a-replaced-try): this read is the export of the
        # close of the very hand-in the landing read names, which landed before it reads so (lane_export)
        commit, branch = published["commit"], published["branch"]
    else:
        commit, branch = "", landing.get("branch") or ""
    # A HAND-IN UNDER THE TRY THAT STANDS (row vault-takes-second-hand-in): a landing handed in under an earlier try (the
    # row given back since, as the lane's table reopens it, and taken again) is no hand-in of this try: the row reads
    # claimed until its holder hands it in again, as the lane's table says. A landing that names no try (plain work, the
    # Owner's own hand-in, one kept before tries) reads as before
    # A HAND-IN IN FLIGHT IS A HAND-IN (row export-keeps-an-in-flight-hand-in; TEAM4-03): a landing the door accepted
    # and that has not published (reads landing: at its turn, its checks or its guard) still holds the handed-in head,
    # branch, repository and try; the copy keeps them, so a restore hands it in again (never a pass, never a publish)
    this_try = landing.get("reads") in ("handed-in", "landing") and (not landing.get("attempt") or landing.get("attempt") == t.get("attempt"))
    # THE BRANCH A HANDOVER KEPT (row m3-handover-to-next-seat): a seat that ended mid-row gave it back with its state,
    # one line of it "branch: <branch> at <commit>"; with no landing and no result naming one, the newest such try's
    # branch is the row's, so a row open again keeps the branch the next seat goes on with
    if not branch:
        for tr in sorted(tries.get("tries") or [], key=lambda x: x.get("number") or 0, reverse=True):
            kept = re.search(r"^branch: (\S+) at \S+$", ((tr.get("ended") or {}).get("text") or ""), re.M)
            if kept:
                branch = kept.group(1); break
    if about is not None:
        kind, state = "question", "answered" if done else "open"
    else:
        kind = "build"
        state = ("landed" if m else "closed") if done else ("handed_in" if this_try else "claimed") if taken else "open"
    holder = t.get("holder") or ""
    # a row held for a claimer not attached here stays claimed by that claimer (TEAM-10); one handed in before it was
    # held stays handed in, with the branch, head and repository its brief carries (TEAM2-04)
    pending = {}
    if kind == "build" and state == "open" and held:
        state = "claimed"
        if handin:
            state, pending = "handed_in", {"branch": handin[0], "head": handin[1], "repo": handin[2]}
            branch = branch or pending["branch"]
    # A HAND-IN KEPT FROM OUTSIDE WITH NO HEAD (row t2-03-switch-keeps-history; TEAM2-03): handed in on its branch while
    # nothing is handed in at the door and its claimer holds the take of the switch (its only try here; a holder whose
    # name is not known here is not known to be another), or the row is held for that claimer
    if kind == "build" and state == "claimed" and handed and not landing and (
            (taken and who.get(holder, handed[0]) == handed[0] and len(tries.get("tries") or []) <= 1)
            or (not taken and held == handed[0])):
        state, branch = "handed_in", branch or handed[1]
    # A ROW THAT ENDED OR WAS GIVEN TO ONE (TEAM2-02): cancelled, failed (with its cause) and assigned (to its assignee,
    # or held for one not attached here) are states of their own, never open; a Blocked row names what it waits on
    assignee = ""
    if kind == "build" and state == "open":
        if t["state"] in ("Cancelled", "Withdrawn"):
            state = "cancelled"
        elif t["state"] == "Failed":
            state = "failed"
        elif t["state"] == "Assigned" and t.get("assignee"):
            state, assignee = "assigned", who.get(t["assignee"], t["assignee"])
        elif held_for:
            state, assignee = "assigned", held_for
    blocked_on = [line.get(w, w) for w in t.get("blocked_on") or []] if t["state"] == "Blocked" else []
    # (TEAM3-05: a row held for its claimer names the rows its brief carries as blocked_on, until the claimer holds it)
    if kind == "build" and not taken and held and state in ("claimed", "handed_in") and not blocked_on:
        blocked_on = blocked_held
    steps = b.get("intent", "")[len("unblocks step "):] if b.get("intent", "").startswith("unblocks step ") else ""
    steps = "" if steps == "-" else steps
    # (TEAM2-10: the id a claimed row waits on for a row outside the table is that row, named once, as waits_outside)
    unseen = {"01" + hashlib.sha256(("lane row outside " + o).encode()).hexdigest() for o in outside}
    deps = [line.get(w, w) for w in t.get("waits_on") or [] if w not in unseen] + outside
    rows.append({"id": t["line"], "kind": kind, "state": state, "order": brief.get("priority") or None,
        "piece": b.get("objective", "") if kind == "build" else "", "steps": steps,
        "done": means[0] if kind == "build" else "", "expect": means[1] if kind == "build" else "",
        "depends_on": ",".join(deps), "attempts": max(0, carried + attempts_of(tries.get("tries") or []) - (1 if NO_ATTEMPT in limits else 0)),
        "claimed_by": who.get(holder, holder) if taken else (held or "") if state in ("claimed", "handed_in") else assignee, "branch": branch,
        "repo": landing.get("repo") or pending.get("repo") or "" if state == "handed_in" else "",
        "head": landing.get("head") or pending.get("head") or "" if state == "handed_in" else "",
        "landed_commit": commit if kind == "build" else "",
        "question": b.get("objective", "") if kind == "question" else "", "about": about or "",
        "default": means[0] if kind == "question" else "", "answer": means[1] if kind == "question" else "",
        "waits_outside": outside, "blocked_on": blocked_on, "why": result if state in ("failed", "closed") else "",
        "tries": seat_tries if kind == "build" else []})
rows.sort(key=lambda r: (r["order"] is None, r["order"] or 0, r["id"]))
json.dump(rows, open(out, "w"), indent=1, sort_keys=True)
open(out, "a").write("\n")
PY
}

# lane_export_to: the destination of the table's export, a setting: M2_TABLE_EXPORT, else the first line of the record
# `table-export` beside the vault (the Orchestrator writes it at the switch): a local folder, or an ssh target <host>:<folder>
lane_export_to() { printf '%s' "${M2_TABLE_EXPORT:-$([ -z "${FA:-}" ] || head -1 "$FA/table-export" 2>/dev/null)}"; }

# lane_export [<destination>]: THE TABLE WRITTEN WHOLE OUTSIDE THE VAULT. The door's read of the table (lane_read_table)
# is written as one file table-<its time>.json in the destination: written whole under a hidden name, then linked to its
# own name (never over a file that stands), and table.json, a link, turned to it by a rename. Every export before it is
# kept under its time. THE NEWEST READ WINS (row t19-22-export-true; TEAM-19): the time in the name is the time the read
# BEGAN, and table.json is turned to a file only when that file's read began later than the read of the file it links,
# under the lock .table.lock in the destination; so an older read that ends late is kept under its time and never
# replaces a newer one (a read that began after a landing holds it). EXPORTED: where it stands; EXPORT_KEPT: the newer
# export table.json links instead, when there is one; WHY: the reason when it failed.
# THE COMMIT A CLOSE PUBLISHED (row replay-export-commit-of-a-replaced-try; the replay's TEAM4-05-disconnect-try): a
# landing's close (lane_land_close) runs inside the landing, after its publish and before it reads landed, so the read
# of the landing in its export names no commit yet; when the row's finish is refused (the try was detached and a new one
# holds the row) no result names one either. EXPORT_LANDED, set by that close: the hand-in it published (work, commit,
# branch, head, try, tab-separated); while the row's landing read is that very hand-in and nothing else names a commit,
# the row's copy names that commit with its branch, as the landed record says them later.
# THE VAULT IS THE RECORD (row m3-go-vault-table-is-the-record): where the setting M2_TABLE_RECORD, else the first line of
# the record `table-record` beside the vault, says `vault`, table.json is the vault's mirror and the outside has no side:
# EXPORT_DIFFERED names each row of it that is neither what the export it links wrote nor what the vault holds now, and
# table.json is turned to this read under the same rule as any other (never the vault from it).
lane_export() {
  local to=${1:-$(lane_export_to)} file sum back host dir linked record=""
  EXPORTED=""; EXPORT_KEPT=""; EXPORT_BOTH=""; EXPORT_DIFFERED=""
  [ "${M2_TABLE_RECORD:-$([ -z "${FA:-}" ] || head -1 "$FA/table-record" 2> /dev/null)}" != vault ] || record=vault
  [ -n "$to" ] || { WHY="no destination is set (M2_TABLE_EXPORT, or the record table-export beside the vault)"; return 1; }
  # every duty of a published landing that stands for this folder is paid first (row finish-and-export-every-published-
  # landing): its own close and copy, before this copy is read
  [[ "$to" =~ ^[^/]+: ]] || lane_land_owed_all "$to/.owed"
  file="table-$(date -u +%Y%m%dT%H%M%S.%NZ).json"
  lane_read_table "$T/export.json" || return 1
  sum=$(sha256sum < "$T/export.json" | cut -c1-64)
  # put <folder> <file> [vault]: the export on standard input, written whole, linked to its name; under the lock, table.json
  # turned to it when what it links is no export of a later read; then the sha256 of what stands under the name, the
  # name table.json links, and the rows named (changed on both sides; with vault, every row the mirror changed itself)
  local put='set -e; umask 077; mkdir -p -- "$1"; cd -- "$1"; cat > ".$2.part"; ln ".$2.part" "$2"; rm -f ".$2.part"
exec 9>> .table.lock; if command -v flock > /dev/null; then flock 9; fi
now=$(readlink table.json || :); case "$now" in table-*.json) ;; *) now="" ;; esac
both=""
if [ -e table.json ] && [ -f .table.base.json ]; then
  both=$(python3 -I -c "
import json, sys
def rows(f):
    try: return {r[\"id\"]: r for r in json.load(open(f))}
    except Exception: return {}
base, out, new = (rows(f) for f in sys.argv[1:4])
vault = len(sys.argv) > 4 and sys.argv[4] == \"vault\"
same = lambda a, b: json.dumps(a, sort_keys=True) == json.dumps(b, sort_keys=True)
said = []
for i in sorted(set(out) | set(new)):
    if not same(out.get(i), base.get(i)) and not same(out.get(i), new.get(i)) and (vault or not same(new.get(i), base.get(i))):
        o, n = out.get(i) or {}, new.get(i) or {}
        said.append(i + \" (\" + \",\".join(k for k in sorted(set(o) | set(n)) if not same(o.get(k), n.get(k))) + \")\")
print(\"; \".join(said))" .table.base.json table.json "$2" "${3:-}")
fi
if { [ -z "$both" ] || [ "${3:-}" = vault ]; } && { [ -z "$now" ] || [ "$(printf "%s\n" "$now" "$2" | LC_ALL=C sort | tail -1)" = "$2" ]; }; then
  ln -sfn "$2" ".table.json.next"; mv -T ".table.json.next" table.json; cp -f "$2" .table.base.json.next; mv -f .table.base.json.next .table.base.json
fi
sha256sum < "$2" | cut -c1-64; readlink table.json || echo table.json; printf "%s\n" "$both"'
  if [[ "$to" =~ ^[^/]+: ]]; then
    host=${to%%:*}; dir=${to#*:}
    back=$("${M1_SSH[@]}" "$host" "bash -c $(printf %q "$put") put $(printf %q "$dir") $file $record" < "$T/export.json" 2> "$T/export.err")
  else
    back=$(bash -c "$put" put "$to" "$file" "$record" < "$T/export.json" 2> "$T/export.err")
  fi || { WHY="the export to $to was not written: $(first "$T/export.err")"; return 1; }
  local both; both=$(sed -n 3p <<< "$back"); linked=$(sed -n 2p <<< "$back"); back=$(sed -n 1p <<< "$back")
  # THE VAULT IS THE RECORD: what the mirror changed itself is named, and the vault's read stands in it
  [ "$record" != vault ] || { EXPORT_DIFFERED=$both; both=""; }
  [ "$back" = "$sum" ] || { WHY="the export written to $to/$file reads back ${back:0:12}, not the ${sum:0:12} that was sent"; return 1; }
  [ "$linked" = "$file" ] || EXPORT_KEPT=$linked
  EXPORTED="$to/$file"; EXPORT_ROWS=$(python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1]))))' "$T/export.json")
  # A ROW CHANGED ON BOTH SIDES (row m3-table-way-back): changed in table.json there since the export it links was written,
  # and changed inside the vault since then too, differently: named, never silently won by either side
  [ -z "$both" ] || { EXPORT_BOTH=$both; WHY="THE ROW(S) CHANGED ON BOTH SIDES since the last export, outside in $to/table.json and inside the vault: $both; the vault's table is kept as $EXPORTED and table.json still links ${linked}: nothing was won"; return 1; }
}

# lane_land <builder> <work> <target> <remote> <private>: THE LANDING AT THE DOOR, with the table's export after it. As
# the builder at A's door at the table's place: program.land of the handed-in work, program.landing until it is no longer
# landing (M2_LAND_SECS, 900 s); landed: the row's task, held by the builder, is finished with "landed at <commit> from
# <branch>"; then the table is exported (lane_export), whatever the row's read and finish answered: a landing stands, so
# its export is never skipped (TEAM-15). A failed export is said by name on the landing's line and does not undo the
# landing; the answer is red (TEAM2-14). Green when it landed and its row is closed: finished here by its holder (taken or blocked), or Done already;
# red after the export when the row's read or finish was refused or the row is in any other state (TEAM-16).
# seat_inputs <builder>: THE TWO INPUTS A BUILDER IS HANDED (TEAM-14; tools/m2/BUILDER.md): ONEIRON_AS, its key folder, and
# ONEIRON_DOOR, the seats' path, with the kit's P (the program; else oneiron on the PATH) and TABLE (the table's place, the
# last line of attach-<builder>.txt). Every call is then the builder's own (lead_a, at_table); LEAD is the person its key
# speaks as, read at the table's place. No record beside the vault, no Owner's door (oa refuses), no ssh to B.
seat_inputs() {
  local name=$1
  KA=$ONEIRON_AS; SEAT_A=$ONEIRON_DOOR; PA=${P:-$(command -v oneiron 2> /dev/null)}; TABLE=$M2_SEAT_TABLE; FA=""
  [ -n "$PA" ] && [ -x "$PA" ] || { WHY="no program: P names none that runs (${PA:-unset}), and oneiron is not on the PATH"; return 1; }
  [ -d "$KA" ] || { WHY="ONEIRON_AS names no key folder: $KA"; return 1; }
  [ -n "$TABLE" ] || { WHY="TABLE is not set: the table's place, the last line of attach-$name.txt"; return 1; }
  SEAT_ONLY=1
  oa() { echo "lane.sh: a call at the Owner's door ($2) with a builder's two inputs: none is made" >&2; return 1; }
  ask "people.read at the table's place as $name" "$T/seat.who" lead_a call people.read --place "$TABLE" null || return 1
  LEAD=$(actor "$T/seat.who") || { WHY="people.read at the table's place with the key $KA answered no person: $(first "$T/seat.who")"; return 1; }
  SEAT_WHO="$LEAD=$name"
  # the builder names itself at the table (row t2-18-restore-at-day-size): a note not written is said on the line, and
  # the call goes on
  SEAT_NAMED=""; seat_roster_note "$name" || SEAT_NAMED="; THE BUILDER $name WAS NOT NAMED AT THE TABLE: $WHY"; WHY=""
}

# lane_land_from_vault <row>: THE LANDING FROM INSIDE (row m3-go-landing-from-inside). Where the setting M2_TABLE_RECORD,
# else the first line of the record `table-record` beside the vault, says `vault`, the vault's table is the lane's record
# and the landing takes the row's hand-in FROM it: <row> is the row's id as the lane names it (its task's line at the
# table's place) or its task's id. LAND_TASK: that task, the work id program.land lands (the hand-in kept under it names
# the branch and the head; its brief's done_means name the done command the merged tree must pass, TEAM4-06); LAND_FROM:
# the line that says what the vault's table held of it. program.land runs as before (packs/pack-program/src/land.sh: the
# scan before the push, the gate, the merge) and its close writes landed with the commit into the vault's table
# (tasks.finish) before the mirror is written (the export). Elsewhere, or a <row> that no one task at the table's place
# names: LAND_TASK is <row> as given, and nothing is read or said.
lane_land_from_vault() {
  local found
  LAND_TASK=$1; LAND_FROM=""
  [ "${M2_TABLE_RECORD:-$([ -z "${FA:-}" ] || head -1 "$FA/table-record" 2> /dev/null)}" = vault ] || return 0
  lane_list_pages "$T/land.rows" || return 1
  found=$(python3 -I -c '
import glob, json, sys
def output(f): x = json.load(open(f)); return x.get("output", x)
found = [t["task"] for f in glob.glob(sys.argv[1] + "/list.*") if f.rsplit(".", 1)[1].isdigit() for (_, t) in output(f)["tasks"]
         if t.get("role") not in ("Ask", "Checkin") and sys.argv[2] in (t.get("line"), t.get("task"))]
print(found[0] if len(found) == 1 else "")' "$T/land.rows" "$1") && [ -n "$found" ] || return 0
  LAND_TASK=$found
  lane_read_landing "$LAND_TASK" "$T/land.handed" || return 1
  ask "tasks.brief of $LAND_TASK at the table's place" "$T/land.brief" at_table call tasks.brief --place "$TABLE" "{\"task\":\"$LAND_TASK\",\"revision\":0}" || return 1
  LAND_FROM=$(python3 -I -c '
import json, sys
def output(f):
    try: x = json.load(open(f))
    except Exception: return {}
    return x.get("output", x) if isinstance(x, dict) else {}
row, task, handed, brief = sys.argv[1], sys.argv[2], output(sys.argv[3]), output(sys.argv[4])
means = ((brief.get("brief") or {}).get("done_means") or []) + ["", ""]
print("the row %s taken from the vault'"'"'s table (task %s): its hand-in on %s at %s (it read %s), its done command %s expecting %s"
      % (row, task[:12], handed.get("branch") or "no branch", (handed.get("head") or "no head")[:12], handed.get("reads") or "nothing handed in",
         json.dumps(means[0]), json.dumps(means[1])))' "$1" "$LAND_TASK" "$T/land.handed" "$T/land.brief")
}

lane_land() {
  local name=$1 work=$2 target=$3 remote=$4 private=$5 reads="" repo i owed commit
  if [ -n "$SEAT_ONLY" ]; then :; else attached "$name" && table_place || return 1; fi
  # THE LANDING FROM INSIDE (row m3-go-landing-from-inside): where the vault's table is the record, the row is taken from it
  lane_land_from_vault "$work" || return 1
  work=$LAND_TASK
  # THE CLOSE IS LEFT BEFORE THE CALL (TEAM3-06): the work's run names its worktree, and the close is left in that
  # repository and held before program.land is asked; a caller that ends the moment the door accepts leaves it standing.
  # The landing runs in the hand-in's repository: when the accepted reply names another one, the close moves there
  LAND_LEFT=""; lane_land_hold_off
  lead_a call program.read --place "$TABLE" "\"$work\"" > "$T/land.before" 2> /dev/null && lane_land_leave "$name" "$work" "$(jget "$T/land.before" worktree 2> /dev/null)"
  # the next landing in that repository pays first every duty of a published landing that stands there (TEAM4-05)
  [ -z "$LAND_LEFT" ] || lane_land_owed_all "$(dirname "$(lane_land_owed_of "$LAND_LEFT")")"
  ask "program.land of $work as $name on A" "$T/land" lead_a call program.land --place "$TABLE" \
    "$(python3 -I -c 'import json, sys; print(json.dumps(dict(zip(("work", "target", "remote", "private"), sys.argv[1:]))))' "$work" "$target" "$remote" "$private")" \
    || { lane_land_unleave; return 1; }
  if [ "$(jget "$T/land" reads 2> /dev/null)" = landing ]; then
    repo=$(jget "$T/land" repo 2> /dev/null) && [ -n "$repo" ] && [ "$(lane_land_left_for "$repo" "$work")" != "$LAND_LEFT" ] \
      && { lane_land_unleave; lane_land_leave "$name" "$work" "$repo"; }
  fi
  for i in $(seq 1 "${M2_LAND_SECS:-900}"); do
    lead_a call program.landing --place "$TABLE" "\"$work\"" > "$T/landing" 2> "$T/landing.err"
    reads=$(jget "$T/landing" reads 2> /dev/null); [ -n "$reads" ] && [ "$reads" != landing ] && break; sleep 1
  done
  # this caller waits no longer: its hold ends (a landing still landing runs the close it left); a landing that ended
  # and did not run that close (it did not land, or never started) has it taken away. One that landed had its duty paid
  # by this caller's side already (its waiter, at the publish); one still standing this caller pays now, in its own
  # shell, holding its wait until that is done (TEAM4-05)
  [ "$reads" = landed ] || lane_land_hold_off
  [ -z "$LAND_LEFT" ] || [ -z "$reads" ] || [ "$reads" = landing ] || rm -f "$LAND_LEFT" "$LAND_LEFT.caller"
  [ "$reads" = landed ] || { WHY="the landing of $work reads ${reads:-nothing}: $(first "$T/landing.err" "$T/landing")"; return 1; }
  # THE DUTY OF THE PUBLISHED LANDING (TEAM4-05): paid already (its record gives the line; nothing is closed or copied
  # twice), or standing: paid now, here; no duty written (no repository at hand, no flock): the close, as before
  commit=$(jget "$T/landing" commit 2> /dev/null); owed=""
  [ -z "$LAND_LEFT" ] || owed=$(lane_land_owed_of "$LAND_LEFT")
  if [ -n "$owed" ] && lane_land_record "$owed" "$commit"; then i=$LAND_RC
  elif [ -n "$owed" ] && [ -f "$owed" ] && lane_land_record "$owed" "$commit" tried; then
    # tried by this caller's side at the publish (its waiter) and left open: its answer is this caller's, and the duty
    # stands for whoever comes next; this caller does not try it twice
    i=$LAND_RC; WHY="$WHY; THE DUTY STANDS: $owed, open: $(sed -n 's/^# open: //p' "$owed" 2> /dev/null | head -1)"
  elif [ -n "$owed" ] && [ -f "$owed" ]; then
    lane_land_finish "$owed" "$name" "$work" "$commit" "$(jget "$T/landing" branch)" "$(jget "$T/landing" scan)" \
      "$(jget "$T/landing" attempt 2> /dev/null)" "$(jget "$T/landing" head 2> /dev/null)" "$(jget "$T/landing" repo 2> /dev/null)" \
      "$(jget "$T/landing" handed_in_by 2> /dev/null)"; i=$?
    [ ! -f "$owed" ] || WHY="$WHY; THE DUTY STANDS: $owed, open: ${CLOSE_OPEN:-?} (finished by whoever comes next)"
  else
    lane_land_close "$name" "$work" "$commit" "$(jget "$T/landing" branch)" "$(jget "$T/landing" scan)" \
      "$(jget "$T/landing" attempt 2> /dev/null)" "$(jget "$T/landing" head 2> /dev/null)" "$(jget "$T/landing" repo 2> /dev/null)" \
      "$(jget "$T/landing" handed_in_by 2> /dev/null)"; i=$?
  fi
  lane_land_hold_off
  WHY="${LAND_FROM:+$LAND_FROM; }$WHY"
  return "$i"
}

# lane_land_published <work> <commit> <branch> <try> <head> <repo> <by>: THE HAND-IN THE ROW HOLDS NOW IS THE ONE PUBLISHED
# (row close-only-the-published-hand-in; TEAM4-01). The landing kept under the work id (program.landing) is read again:
# it is the published hand-in when it reads landing or landed (landed: at <commit>) with the same head, branch and try,
# from the same repository and by the same hand (each where both name one). A hand-in made since under the same try (the
# holder handed in a second head while the first was in flight) reads handed-in with its own head and branch: it is not
# what this landing published. 0: the published one stands, or no landing is kept (one kept before records); 1: another
# stands, WHY names it; 2: the read was refused, WHY says so.
lane_land_published() {
  local work=$1 commit=$2 branch=$3 try=$4 head=$5 repo=$6 by=$7 now
  lane_read_landing "$work" "$T/land.now" || { CLOSE_OPEN=read; return 2; }
  [ -s "$T/land.now" ] || return 0
  now=$(python3 -I - "$T/land.now" "$commit" "$branch" "$try" "$head" <<'PY'
import json, sys
f, commit, branch, try_, head = sys.argv[1:6]
x = json.load(open(f)); x = x.get("output", x)
same = x.get("reads") in ("landing", "landed") and x.get("head") == head and x.get("branch") == branch \
    and not (try_ and x.get("attempt") and x.get("attempt") != try_) \
    and not (x.get("reads") == "landed" and commit and x.get("commit") and x.get("commit") != commit)
print("same" if same else "other")
print(x.get("reads") or "", x.get("head") or "-", x.get("branch") or "-", x.get("attempt") or "-")
print(x.get("repo") or "")
print(x.get("handed_in_by") or "")
PY
) || { WHY="the landing of $work read again could not be compared: $(first "$T/land.now")"; CLOSE_OPEN=read; return 2; }
  local verdict now_line now_repo now_by
  verdict=$(sed -n 1p <<< "$now"); now_line=$(sed -n 2p <<< "$now"); now_repo=$(sed -n 3p <<< "$now"); now_by=$(sed -n 4p <<< "$now")
  if [ "$verdict" = same ] && [ -n "$repo" ] && [ -n "$now_repo" ] && ! lane_same_repo "$repo" "$now_repo"; then verdict=other; fi
  if [ "$verdict" = same ] && [ -n "$by" ] && [ -n "$now_by" ] && [ "$by" != "$now_by" ]; then verdict=other; fi
  [ "$verdict" = same ] && return 0
  local r h b a; read -r r h b a <<< "$now_line"
  WHY="the row $work now holds another hand-in, which reads $r: the head ${h:0:12} on the branch $b${now_repo:+ in $now_repo} under the try ${a:0:12}, not the head ${head:0:12} on the branch $branch this landing published at ${commit:0:12}: a landing closes only the hand-in it published; nothing finished the row, which stays handed in for its next landing"
  return 1
}
# lane_same_repo <a> <b>: the two folders are of one repository (the same git folder), else the same path as written
lane_same_repo() {
  local a b
  a=$(cd "$1" 2> /dev/null && cd "$(git rev-parse --git-common-dir 2> /dev/null)" 2> /dev/null && pwd -P) || a=$1
  b=$(cd "$2" 2> /dev/null && cd "$(git rev-parse --git-common-dir 2> /dev/null)" 2> /dev/null && pwd -P) || b=$2
  [ "$a" = "$b" ]
}

# lane_land_close <builder> <work> <commit> <branch> <scan> [<try>] [<head>] [<repo>] [<by>]: what lane_land does once
# the landing landed: the row's finish and the table's export, with its answer (WHY, and green or red); run by the caller,
# or by the landing itself in the step the caller left (lane_land_leave). <try>: the try the landing carries (its
# hand-in's, TEAM3-02); the finish closes that try and no other; none: the try the read sees, as a landing kept before
# tries. <head>, <repo>, <by>: the hand-in the landing published (TEAM4-01): the finish closes the row only while that
# hand-in is the one it holds (lane_land_published); none: as before, the try alone
lane_land_close() {
  local name=$1 work=$2 commit=$3 branch=$4 scan=$5 try=${6:-} head=${7:-} repo=${8:-} by=${9:-} line undone="" state holder seen
  line="$work landed at $commit from $branch ($scan)"
  # CLOSE_OPEN (row finish-and-export-every-published-landing): what of this close is still to do when it ends, a
  # refused read or finish, or a copy not written; empty: the close is settled, even when red because the row is no
  # longer this landing's to finish (another try, another hand-in, another holder): it is never asked twice
  CLOSE_OPEN=""
  # the landing stands from here on: a refusal of the row's read or of its finish is said, and the table is exported
  # all the same (TEAM-15); the answer is then red, the row not done. GREEN ONLY WITH THE ROW CLOSED (TEAM-16): finished
  # here by its holder, or read Done already; a row in any other state (open, held by another, failed, ...) is said by
  # its state and the answer is red
  WHY=""
  if ask "tasks.get of $work at the table's place" "$T/land.task" at_table call tasks.get --place "$TABLE" "{\"task\":\"$work\"}"; then
    state=$(jget "$T/land.task" state 2> /dev/null); holder=$(jget "$T/land.task" holder 2> /dev/null)
    seen=$(jget "$T/land.task" attempt 2> /dev/null)
    if { [ "$state" = Taken ] || [ "$state" = Blocked ]; } && [ "$holder" = "$LEAD" ] && [ -n "$try" ] && [ "$seen" != "$try" ]; then
      # A LANDING CLOSES ITS OWN TRY (TEAM3-02): the hand-in it landed was made under the try it carries; the row's
      # open try is another (the Owner reassigned it and a new session accepted, even under the same person): that
      # try is not this landing's to finish, and it stands open
      WHY="the row $work is held under the try ${seen:-none}, not the try $try this landing was handed in under: a landing closes its own try only; nothing finished it"
    elif { [ "$state" = Taken ] || [ "$state" = Blocked ]; } && [ "$holder" = "$LEAD" ] && [ -n "$head" ] \
      && ! lane_land_published "$work" "$commit" "$branch" "$try" "$head" "$repo" "$by"; then
      # A LANDING CLOSES ONLY THE HAND-IN IT PUBLISHED (TEAM4-01): under the same try the holder handed in another head
      # while this one was in flight; that hand-in stands with its own branch and head and no commit, and its own
      # landing closes the row (WHY says which, or that the read was refused)
      :
    elif { [ "$state" = Taken ] || [ "$state" = Blocked ]; } && [ "$holder" = "$LEAD" ]; then
      # the finish names the try this read saw (TEAM2-07): when the Owner reassigned the row since and a new session
      # accepted the next try, even under the same person, the Gate refuses this finish and the new try stands open
      if ask "tasks.finish of $work as $name" "$T/land.finish" lead_a call tasks.finish --place "$TABLE" \
        "$(python3 -I -c 'import json, sys; t = json.load(open(sys.argv[3])); t = t.get("output", t); print(json.dumps({"task": sys.argv[1], "attempt": sys.argv[4] or t.get("attempt"), "result": sys.argv[2], "behind": None, "judged": None}))' "$work" "landed at $commit from $branch" "$T/land.task" "$try")"; then
        # THE ROW IS DONE ONLY WHEN THE GATE SAYS DONE (TEAM2-15): a finish the Gate held (answer held: it waits on a
        # decision) is a call that went through and a row that is still taken; it is said pending, by name, and red
        case "$(jget "$T/land.finish" answer 2> /dev/null)" in
          done) line="$line; its row is done" ;;
          held) WHY="the finish of $work is PENDING, not done (the Gate held it: $(first "$T/land.finish")): the row stays taken until that is answered" ;;
          *) WHY="the finish of $work answered no done: $(first "$T/land.finish" "$T/land.finish.err")"; CLOSE_OPEN=finish ;;
        esac
      else CLOSE_OPEN=finish
      fi
    elif [ "$state" = Done ]; then
      line="$line; its row was done already"
    else
      WHY="the row $work reads ${state:-no state}${holder:+ held by $holder}, not taken by $name ($LEAD): nothing finished it"
    fi
  else CLOSE_OPEN=read
  fi
  [ -z "$WHY" ] || { undone=$WHY; line="$line; ITS ROW IS NOT DONE: $undone"; }
  # its export is told the hand-in this close published (EXPORT_LANDED, lane_export)
  local EXPORT_LANDED; EXPORT_LANDED=$(printf '%s\t' "$work" "$commit" "$branch" "$head" "$try")
  if lane_export; then WHY="$line; the table exported whole to $EXPORTED ($EXPORT_ROWS rows)${EXPORT_KEPT:+; table.json links $EXPORT_KEPT, of a read that began later}${SEAT_NAMED:-}"
  else WHY="$line; THE TABLE'S EXPORT FAILED: $WHY (the landing stands)${SEAT_NAMED:-}"; undone=${undone:-export}; CLOSE_OPEN="${CLOSE_OPEN:+$CLOSE_OPEN, }copy"; fi
  # A LANDING WHOSE EXPORT FAILED IS NEVER GREEN (TEAM2-14): the only copy outside the vault was not written; the landing
  # stands and `lane.sh export` writes it again
  [ -z "$undone" ] || return 1
  return 0
}

# THE CLOSE OUTLIVES ITS CALLER (TEAM2-13): a caller that ends once the door accepted program.land (a builder that
# disconnects) would leave the landing landed, its row taken and no copy of the table outside. So lane_land leaves its
# own close with the landing: lane_land_leave writes, BEFORE program.land is asked (TEAM3-06: a caller cut the moment
# the door accepted had left nothing; and one written after the reply came too late for a quick landing), a bash program
# in the repository's git folder (oneiron-land/after/<the work id in hex>, packs/pack-program/src/land.sh; the repository
# its run's worktree is in, else, late, the hand-in's repository the accepted reply names) that the landing runs once it landed
# and before it reads landed: the kit (this file, sourced anew), this shell's variables (of its exported environment
# only M1_*, M2_*, ONEIRON_*, P and TABLE), then lane_land_after. THE CALLER HOLDS IT while it waits: a lock (flock) on
# <that file>.caller, taken before the file is written and let go when its wait ends. The landing closes the row and
# exports the table itself, whether its caller still holds it or is gone (TEAM4-05: a caller that held it and was lost
# after the landed reply had closed nothing; THE DUTY OF A PUBLISHED LANDING, below), so whoever reads it landed reads
# the row closed and the copy outside; the caller then reads what that close said and copies nothing again.
# LAND_LEFT: the file left, or none (no repository at hand, no flock: the caller closes alone, as before); LAND_HOLD:
# the caller's descriptor of the lock.
LAND_LEFT=""; LAND_HOLD=""
lane_land_leave() {
  local name=$1 work=$2 folder=${3:-}
  LAND_LEFT=""; lane_land_hold_off
  command -v flock > /dev/null 2>&1 || return 0
  [ -n "$folder" ] && [ -d "$folder" ] || return 0
  LAND_LEFT=$(lane_land_left_for "$folder" "$work") || { LAND_LEFT=""; return 0; }
  ( umask 077; mkdir -p "${LAND_LEFT%/*}" && : >> "$LAND_LEFT.caller" ) 2> /dev/null && exec {LAND_HOLD}>> "$LAND_LEFT.caller" \
    && flock -n "$LAND_HOLD" && ( umask 077; lane_land_step "$name" "$work" > "$LAND_LEFT.part" && mv -f "$LAND_LEFT.part" "$LAND_LEFT" ) 2> /dev/null \
    || { rm -f "$LAND_LEFT.part" 2> /dev/null; lane_land_hold_off; LAND_LEFT=""; return 0; }
  lane_land_waiter "$LAND_LEFT" "$name" "$work" &
  return 0
}
# lane_land_waiter <the after file> <builder> <work>: THE CALLER'S WAITER (TEAM4-05), in the background beside the
# caller, its output nowhere. WHILE THE CALLER STILL WAITS (row landing-exports-while-a-caller-waits): the duty the
# landing writes at its publish is paid at once, here, in the caller's own shell (its program, its values, the
# published hand-in's values from the duty), while the landing waits for it before its target moves and before it
# reads landed; so a caller parked in its wait leaves no publication without its copy. Once the caller lets go of its
# lock (it ended its wait, or it was lost) before that: the duty of that landing, when it stands, paid as its own
# program (its own values). It holds no lock of the caller while the caller holds it.
lane_land_waiter() {
  local left=$1 name=${2:-} work=${3:-} owed fd ino tried=""
  exec < /dev/null > /dev/null 2>&1
  [ -z "$LAND_HOLD" ] || exec {LAND_HOLD}>&-
  LAND_HOLD=""; trap - EXIT
  owed=$(lane_land_owed_of "$left")
  exec {fd}< "$left.caller" || exit 0
  # every duty of this work that stands unpaid while the caller waits is paid once (one an earlier landing of the same
  # work left is owed too); a duty tried and left open waits for the caller's last reply or whoever comes next
  until flock -n "$fd"; do
    if [ -n "$work" ] && [ -f "$owed" ] && ! grep -q '^# open: ' "$owed" 2> /dev/null; then
      ino=$(stat -c %i "$owed" 2> /dev/null) || ino=""
      if [ -n "$ino" ] && [ "$ino" != "$tried" ]; then tried=$ino; lane_land_pay_here "$owed" "$name" "$work"; continue; fi
    fi
    sleep 0.2
  done
  exec {fd}>&-
  [ -f "$owed" ] && LAND_IN_DUTY=1 bash "$owed"
  exit 0
}
# lane_land_pay_here <owed> <builder> <work>: the duty paid in this shell, with the published hand-in's values its
# landing wrote in it (LAND_COMMIT, LAND_BRANCH, LAND_SCAN, LAND_ATTEMPT, LAND_HEAD, LAND_REPO), under its lock
lane_land_pay_here() {
  local owed=$1 LAND_COMMIT="" LAND_BRANCH="" LAND_SCAN="" LAND_ATTEMPT="" LAND_HEAD="" LAND_REPO="" LAND_IN_DUTY=1
  eval "$(grep -E '^LAND_(COMMIT|BRANCH|SCAN|ATTEMPT|HEAD|REPO)=' "$owed" 2> /dev/null)"
  [ -n "$LAND_COMMIT" ] || return 1
  [ -d "${T:-}" ] || T=$(mktemp -d) || return 1
  lane_land_finish "$owed" "$2" "$3" "$LAND_COMMIT" "$LAND_BRANCH" "$LAND_SCAN" "$LAND_ATTEMPT" "$LAND_HEAD" "$LAND_REPO"
}
lane_land_hold_off() { [ -z "$LAND_HOLD" ] || exec {LAND_HOLD}>&-; LAND_HOLD=""; }
# lane_land_left_for <folder> <work>: the file the landing of <work> runs as its close, in the git folder of the
# repository <folder> is in (packs/pack-program/src/land.sh names it so)
lane_land_left_for() {
  local common
  common=$(cd "$1" 2> /dev/null && cd "$(git rev-parse --git-common-dir 2> /dev/null)" 2> /dev/null && pwd -P) || return 1
  printf '%s/oneiron-land/after/%s' "$common" "$(printf '%s' "$2" | od -An -tx1 | tr -d ' \n')"
}
# lane_land_unleave: the close left for a landing that was not started (program.land refused) is taken away
lane_land_unleave() { [ -z "$LAND_LEFT" ] || rm -f "$LAND_LEFT" "$LAND_LEFT.caller"; lane_land_hold_off; LAND_LEFT=""; }
lane_land_step() {
  local v said flags
  printf '%s\n' '#!/usr/bin/env bash' "# the close of the landing of $2 as $1, left by tools/m2/lane.sh (lane_land_leave)" 'set -uo pipefail'
  printf '. %q\n' "$M2_LANE_HERE/lane.sh"
  for v in $(compgen -v); do
    case "$v" in BASH*|FUNCNAME|GROUPS|DIRSTACK|PIPESTATUS|LINENO|RANDOM|SRANDOM|SECONDS|HISTCMD|EPOCH*|PPID|UID|EUID|SHELLOPTS|PWD|OLDPWD|SHLVL|IFS|OPT*|PS[0-9]|_|COLUMNS|LINES|COPROC*|LAND_HOLD|v|said|flags) continue ;; esac
    said=$(declare -p "$v" 2> /dev/null) || continue
    flags=${said#declare -}; flags=${flags%% *}
    case "$flags" in *r*|*n*) continue ;; esac
    case "$flags" in *x*) case "$v" in M1_*|M2_*|ONEIRON_*|P|TABLE) ;; *) continue ;; esac ;; esac
    printf '%s\n' "$said"
  done
  printf 'lane_land_after %q %q\n' "$1" "$2"
}
# THE DUTY OF A PUBLISHED LANDING (row finish-and-export-every-published-landing; TEAM4-05): once the target moved, the
# row's close and the table's copy outside are owed, and the debt stays until it is paid, whoever's caller is gone.
# HELD: a bash program in the repository's git folder, oneiron-land/owed/<the work id in hex>, written by the landing's
# own step (lane_land_after) BEFORE anything of the close runs; its first lines name the published hand-in (commit,
# branch, head, try, repository, holder), the rest is the close left by the caller with those values. When the table's
# export goes to a folder of this machine, a link to it stands there too (<that folder>/.owed/<hex>).
# FINISHED BY, from the publish on (row landing-exports-while-a-caller-waits): while the caller still waits, its side at
# once, in the caller's own shell: its WAITER (lane_land_leave starts it beside the caller) pays the duty as soon as the
# landing writes it, and the landing waits for that before its target moves and before it reads landed; the landing
# itself, at once, when no caller holds its wait (or nothing paid it in M2_LAND_OWED_SECS); the caller at its last reply
# (it reads landed) when the duty still stands; the waiter once the caller's lock is let go (the caller was lost).
# A close that did not settle (a refused read or finish, a copy not written) leaves the duty standing for whoever comes
# next, first: the next landing in that repository, the next export to that folder, the next import (lane.sh import),
# the same landing sent again after a restart. Each takes the duty's lock and finishes it only while it stands: a
# settled duty becomes <that file>.done (its commit, its answer, its line) and is never done twice; a caller that reads
# landed after it was paid takes its line from there and copies nothing again.
# SEEN UNFINISHED: a file oneiron-land/owed/<hex> without .done in the repository's git folder (and its link in the
# export folder's .owed); its header says which hand-in and what is still open (open: ...).
# lane_land_owed_of <the after file>: the duty file beside it
lane_land_owed_of() { printf '%s/owed/%s' "${1%/after/*}" "${1##*/}"; }
# lane_land_owe <builder> <work> <the after file>: in the landing, the duty written whole from the close the caller left
# and the landing's values; the path of the duty, linked from the export folder when that is a folder of this machine
lane_land_owe() {
  local name=$1 work=$2 left=$3 owed dest v
  [ -f "$left" ] || return 1
  owed=$(lane_land_owed_of "$left")
  ( umask 077; mkdir -p "${owed%/*}" ) 2> /dev/null || return 1
  # the same landing sent again after a restart: a duty it settled already is not written, nor paid, twice
  if lane_land_record "$owed" "${LAND_COMMIT:-}"; then printf '%s' "$owed"; return 0; fi
  rm -f "$owed.done" "$owed.tried"
  {
    printf '# OWED: the close and the copy of the landing of %s as %s (row finish-and-export-every-published-landing)\n' "$work" "$name"
    printf '# published: commit %s, branch %s, head %s, try %s, repository %s, holder %s\n' "${LAND_COMMIT:-}" "${LAND_BRANCH:-}" "${LAND_HEAD:-}" "${LAND_ATTEMPT:--}" "$PWD" "${LEAD:-}"
    sed '$d' "$left"
    for v in LAND_COMMIT LAND_BRANCH LAND_SCAN LAND_ATTEMPT LAND_HEAD; do printf '%s=%q\n' "$v" "${!v:-}"; done
    printf 'LAND_REPO=%q\n' "$PWD"
    printf 'lane_land_owed %q %q\n' "$name" "$work"
  } > "$owed.part" 2> /dev/null && mv -f "$owed.part" "$owed" || { rm -f "$owed.part"; return 1; }
  dest=$(lane_export_to)
  if [ -n "$dest" ] && ! [[ "$dest" =~ ^[^/]+: ]]; then
    ( umask 077; mkdir -p "$dest/.owed" && ln -sfn "$owed" "$dest/.owed/${owed##*/}" ) 2> /dev/null || :
  fi
  printf '%s' "$owed"
}
# lane_land_finish <owed> <builder> <work> <commit> <branch> <scan> [<try>] [<head>] [<repo>] [<by>]: the duty paid,
# in this shell, under its lock, while it stands: the close (lane_land_close, with those values); settled, <owed>.done
# takes its commit, answer and line and the duty and its link go; open, the duty stays and its header says what is
# open. Its answer is the close's (WHY); a duty settled already gives the answer and line it settled with
lane_land_finish() {
  local owed=$1 name=$2 work=$3 commit=$4 fd rc dest
  # no export inside this close pays a duty (this one is being paid, under its lock): a re-entrant pay would wait on it
  local LAND_IN_DUTY=1
  shift 3
  exec {fd}>> "$owed.lock" && flock -w 120 "$fd" || { WHY="the duty $owed was not locked"; return 1; }
  if [ ! -f "$owed" ]; then
    exec {fd}>&-
    lane_land_record "$owed" "$commit" && return "$LAND_RC"
    WHY="the duty $owed stands no more and left no record"; return 1
  fi
  WHY=""; lane_land_close "$name" "$work" "$@"; rc=$?
  if [ -z "$CLOSE_OPEN" ]; then
    { printf 'commit %s rc %s\n' "$commit" "$rc"; printf '%s\n' "$WHY"; } > "$owed.done.part" && mv -f "$owed.done.part" "$owed.done" && rm -f "$owed" "$owed.tried"
    dest=$(lane_export_to); [ -z "$dest" ] || [[ "$dest" =~ ^[^/]+: ]] || rm -f "$dest/.owed/${owed##*/}"
  else
    # the answer of this try kept beside it (commit, answer, line), for the caller whose side tried it
    { printf 'commit %s rc %s\n' "$commit" "$rc"; printf '%s\n' "$WHY"; } > "$owed.tried.part" 2> /dev/null && mv -f "$owed.tried.part" "$owed.tried" 2> /dev/null
    sed -i -e '/^# open: /d' -e "2a # open: $CLOSE_OPEN (finished by whoever comes next)" "$owed" 2> /dev/null || :
  fi
  exec {fd}>&-
  return "$rc"
}
# lane_land_record <owed> <commit> [tried]: the duty of the landing at <commit> was settled: WHY its line, LAND_RC its
# answer; with `tried`: it was tried at <commit> and left open (<owed>.tried, the answer of that try)
lane_land_record() {
  local first kept="$1.${3:-done}"
  [ -f "$kept" ] && first=$(head -1 "$kept") || return 1
  [ -n "$2" ] && [ "$first" = "commit $2 rc ${first##* rc }" ] || return 1
  LAND_RC=${first##* rc }; WHY=$(sed -n '2,$p' "$kept")
}
# lane_land_owed <builder> <work>: the duty's own entry (the last line of its file), run by whoever finishes it
lane_land_owed() {
  local rc
  T=$(mktemp -d) || return 1
  SEAT_ONLY=1; [ -n "${SEAT_WHO:-}" ] || SEAT_WHO="$LEAD=$1"; LAND_IN_DUTY=1
  lane_land_finish "$0" "$1" "$2" "$LAND_COMMIT" "$LAND_BRANCH" "$LAND_SCAN" "${LAND_ATTEMPT:-}" "${LAND_HEAD:-}" "${LAND_REPO:-$PWD}"; rc=$?
  echo "$WHY"
  rm -rf "$T"
  return "$rc"
}
# lane_land_pay <owed>: the duty run as a program of its own (its own values); WHY its line, the answer its own
lane_land_pay() {
  local out rc
  out=$(LAND_IN_DUTY=1 bash "$1" < /dev/null 2> /dev/null); rc=$?
  WHY=$(printf '%s\n' "$out" | tail -1)
  return "$rc"
}
# lane_land_owed_all <folder>: every duty that stands in <folder> (a repository's oneiron-land/owed, or the export
# folder's .owed with links) paid first; a link whose duty is gone goes. Never inside a duty being paid. OWED_PAID:
# how many were paid, OWED_LEFT: how many stand still
lane_land_owed_all() {
  local f owed
  OWED_PAID=0; OWED_LEFT=0
  [ -z "${LAND_IN_DUTY:-}" ] && [ -d "$1" ] || return 0
  for f in "$1"/*; do
    case "$f" in *.done|*.tried|*.lock|*.part|*/\*) continue ;; esac
    owed=$(readlink -f "$f" 2> /dev/null) || owed=""
    if [ -z "$owed" ] || [ ! -f "$owed" ]; then [ ! -L "$f" ] || rm -f "$f"; continue; fi
    if ( lane_land_pay "$owed" ); then OWED_PAID=$((OWED_PAID + 1)); fi
    [ -f "$owed" ] && OWED_LEFT=$((OWED_LEFT + 1))
    [ -f "$owed" ] || [ ! -L "$f" ] || rm -f "$f"
  done
  return 0
}

# lane_land_after <builder> <work>: in the landing, once it published (LAND_COMMIT, LAND_BRANCH, LAND_SCAN), before its
# target moves: the duty written FIRST (lane_land_owe; TEAM4-05). A CALLER THAT STILL WAITS (row landing-exports-while-a-
# caller-waits): its side pays it at once, in its own shell (its waiter, lane_land_waiter), and the landing waits here
# until it is paid, or tried and left open (then the caller's last reply, or whoever comes next, finishes it); the caller
# let go meanwhile, or nothing paid it in M2_LAND_OWED_SECS (300 s): paid here. A caller that holds its wait no more:
# paid here at once (lane_land_finish). With no duty written, as before: lane_land_close when the caller is gone. In a
# scratch of its own. A landing a seat asked for runs confined (hosts/node/src/outside/process.rs): it reaches the seats'
# side of the door and no Owner's door, so every call of this close is the builder's own, with its key, at the table's
# place (SEAT_ONLY).
lane_land_after() {
  local rc owed i n
  owed=$(lane_land_owe "$1" "$2" "$0") || owed=""
  if ! flock -n "$LAND_LEFT.caller" true 2> /dev/null; then
    [ -n "$owed" ] || return 0
    n=$(( ${M2_LAND_OWED_SECS:-300} * 5 ))
    for ((i = 0; i < n; i++)); do
      [ -f "$owed" ] || return 0
      grep -q '^# open: ' "$owed" 2> /dev/null && return 0
      flock -n "$LAND_LEFT.caller" true 2> /dev/null && break
      sleep 0.2
    done
    [ -f "$owed" ] || return 0
  fi
  T=$(mktemp -d) || return 1
  SEAT_ONLY=1; [ -n "${SEAT_WHO:-}" ] || SEAT_WHO="$LEAD=$1"; LAND_IN_DUTY=1
  if [ -n "$owed" ]; then lane_land_finish "$owed" "$1" "$2" "$LAND_COMMIT" "$LAND_BRANCH" "$LAND_SCAN" "${LAND_ATTEMPT:-}" "${LAND_HEAD:-}" "$PWD"; rc=$?
  else WHY=""; lane_land_close "$1" "$2" "$LAND_COMMIT" "$LAND_BRANCH" "$LAND_SCAN" "${LAND_ATTEMPT:-}" "${LAND_HEAD:-}" "$PWD"; rc=$?; fi
  rm -rf "$T"
  return "$rc"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
export M2_VAULT=lane M2_VAULT_SAYS="The Engine lane's own vault"
HERE=$M2_LANE_HERE
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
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
# THE SWITCH KEEPS A ROW'S HISTORY (row t2-03-switch-keeps-history; TEAM2-03): the board's attempts and branch go with
# each row, where the board has them (engine_rows.py's producer writes both; an older board has neither: 0 and "")
have = {x[1] for x in c.execute("pragma table_info(rows)")}
more = [k for k in ("attempts", "branch") if k in have]
rows = [dict(zip(cols + tuple(more), r)) for r in c.execute("select id, kind, state, piece, done_cmd, done_expect, steps, depends_on, claimed_by, landed_commit, "
        "question, about, default_meanwhile, answer" + "".join(", " + k for k in more) + " from rows where kind in ('build', 'question') order by position")]
for r in rows:
    r["attempts"], r["branch"] = r.get("attempts") or 0, r.get("branch") or ""
ids = {r["id"] for r in rows}
for r in rows:  # the whole table in its order; a dependency the table does not hold is named: the row is not open to take
    r["waits_outside"] = [d for d in (r["depends_on"] or "").split(",") if d and d not in ids]
print(json.dumps(rows))
PY
    exit $? ;;
  attach|import|export|land|views) ;;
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
  import) [ $# -ge 2 ] || usage
    # the duties of published landings that stand for the export folder are paid first (TEAM4-05); the import runs alone
    trial_vault && attached "$1" && table_place && { to=$(lane_export_to); [ -z "$to" ] || [[ "$to" =~ ^[^/]+: ]] || lane_land_owed_all "$to/.owed"; } && lane_import "$@" ;;
  views) { [ $# -ge 1 ] && [ $# -le 2 ]; } || usage
    . "$HERE/table_views.sh"
    if [ -n "${ONEIRON_AS:-}" ] && [ -n "${ONEIRON_DOOR:-}" ]; then
      KA=$ONEIRON_AS; SEAT_A=$ONEIRON_DOOR; PA=${P:-$(command -v oneiron 2> /dev/null)}; TABLE=${M2_SEAT_TABLE:-${TABLE:-}}; FA=""; SEAT_ONLY=1
      oa() { echo "lane.sh: a call at the Owner's door ($2) with a builder's two inputs: none is made" >&2; return 1; }
      [ -n "$PA" ] && [ -d "$KA" ] && [ -n "$TABLE" ] || { echo "lane views red: P, ONEIRON_AS or TABLE names nothing"; exit 1; }
    else trial_vault && table_place || { echo "lane views red: $WHY"; exit 1; }; fi
    lane_views "$T/view.lines" "$@" && cat "$T/view.lines" && WHY="the view $1 read through the door at the table's place: $(wc -l < "$T/view.lines") row(s)" ;;
  export) [ $# -le 1 ] || usage
    # THE WAY BACK WITH A BUILDER'S TWO INPUTS (row m3-table-way-back): ONEIRON_AS and ONEIRON_DOOR set, with the kit's P
    # and TABLE, the read is the builder's own at the seats' side (as views reads); no record beside the vault, no ssh
    if [ -n "${ONEIRON_AS:-}" ] && [ -n "${ONEIRON_DOOR:-}" ]; then
      KA=$ONEIRON_AS; SEAT_A=$ONEIRON_DOOR; PA=${P:-$(command -v oneiron 2> /dev/null)}; TABLE=${M2_SEAT_TABLE:-${TABLE:-}}; FA=""; SEAT_ONLY=1
      oa() { echo "lane.sh: a call at the Owner's door ($2) with a builder's two inputs: none is made" >&2; return 1; }
      [ -n "$PA" ] && [ -d "$KA" ] && [ -n "$TABLE" ] || { echo "lane export red: P, ONEIRON_AS or TABLE names nothing"; exit 1; }
      lane_export "$@" && WHY="the table at the place ${TABLE:0:12} exported whole to $EXPORTED ($EXPORT_ROWS rows), read with a builder's two inputs${EXPORT_KEPT:+; table.json links $EXPORT_KEPT, of a read that began later}${EXPORT_DIFFERED:+; THE MIRROR DIFFERED FROM THE VAULT, whose table is the record, and was overwritten from it: $EXPORT_DIFFERED}"
    else
      trial_vault && table_place && lane_export "$@" && WHY="the table of the vault ${A_VAULT:0:12} exported whole to $EXPORTED ($EXPORT_ROWS rows)${EXPORT_KEPT:+; table.json links $EXPORT_KEPT, of a read that began later}${EXPORT_DIFFERED:+; THE MIRROR DIFFERED FROM THE VAULT, whose table is the record, and was overwritten from it: $EXPORT_DIFFERED}"
    fi ;;
  land) [ $# -eq 5 ] || usage
    # a builder's two inputs (ONEIRON_AS and ONEIRON_DOOR in its environment): its own calls alone; else the trial vault's
    if [ -n "${ONEIRON_AS:-}" ] && [ -n "${ONEIRON_DOOR:-}" ]; then seat_inputs "$1" && lane_land "$@"; else trial_vault && lane_land "$@"; fi ;;
esac
rc=$?
if [ "$rc" = 0 ]; then echo "lane $VERB green: $WHY"; exit 0; else echo "lane $VERB red: ${WHY:-no answer}"; exit 1; fi
