#!/usr/bin/env bash
# go_table_record.sh: THE VAULT'S TABLE IS THE LANE'S RECORD AND THE OUTSIDE TABLE ITS MIRROR (row
# m3-go-vault-table-is-the-record; the owner's line 1, move the builders in; the GO for stage 2). Its OWN scratch vault
# on this machine (tools/m1/lib.sh, the seats' side of the door; no ssh, no unit, no lane or trial folder, no push, no key
# printed), one seat b1 in it named at the table by the Owner (lane.sh roster_note), and THE GO written beside it: the
# record `table-record` reads `vault` (tools/m2/lane.sh: no import writes such a vault; its export names a mirror that
# differs and overwrites it). Nothing is imported into it: no outside table, no rows file, no record `imported`.
#   life     in the vault alone, through the door: the Owner adds g1 (tasks.steer Add); b1 claims it (tasks.take) and
#            hands it in on its branch (program.hand_in); b1 asks q1 about it (a row of the table's question kind) and
#            the Owner answers it; the Owner closes g1 with a reason and reopens it with what is left (tasks.steer);
#   out      after EACH of those acts the mirror is written FROM the vault by ONE command, `lane.sh export` with b1's two
#            inputs (ONEIRON_AS, ONEIRON_DOOR, P, TABLE), M2_TABLE_EXPORT and M2_TABLE_RECORD=vault: green, table.json
#            turned to a file of its own, and the row reads there as the act left it in the vault;
#   import   the mirror changed outside (g1 closed there, q1's answer said again, a row z1 the vault never had) while
#            g1 changed inside too (b1 claims it again): the import of that mirror into the vault (lane_import) is
#            refused by name and writes nothing: no record `imported`, the vault's tasks read as before, no z1;
#   differs  the next way out is green and NAMES g1, q1 and z1 (the mirror differed from the vault), turns table.json to
#            the vault's read (g1 claimed by b1 at 2 attempts, q1's answer the vault's, no z1), keeps the outside's file
#            under its time, and leaves the vault's tasks as they were: the mirror is overwritten, never the vault;
#   back     tools/m3/table_way_back.sh, run unedited at the end with the same M1_PROGRAM, is green (no row lost on the
#            way back); its output is printed as it is.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/go_table_record.sh [--keep]
# With no M1_PROGRAM it builds this tree's program first (cargo); with one it builds nothing and hands it on unchanged.
# One line a case, then the last line: "go table record: green: ..." or "go table record: red, <the first that did not
# hold>"; exit 0, 1, 2 (usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd); ROOT=$(cd "$here/../.." && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
W=$(mktemp -d /tmp/m3-go-table-record.XXXXXX)
[ "${1:-}" = --keep ] && echo "kept: $W" >&2 || trap 'rm -rf "$W"' EXIT
red() { echo "go table record: red, $1"; exit 1; }
first() { cat "$@" 2>/dev/null | head -c 300 | tr '\n\t' '  '; }
GIVEN=${M1_PROGRAM:-}
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
if [ -z "$M1_PROGRAM" ]; then
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "${pkg:-}" ] || red "no M1_PROGRAM, and this tree has no program of hosts/home to build"
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$W/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$W/build.log" | cut -c1-200)"
  M1_PROGRAM=$ROOT/target/debug/$bin
fi
[ -x "$M1_PROGRAM" ] || red "no program at $M1_PROGRAM"
export M1_PROGRAM

# the repository g1 is handed in from: main, and the row's branch in a worktree
REPO=$W/repo
git_() { git -C "$REPO" -c user.name=fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false "$@"; }
{ git init -q -b main "$REPO" && git_ commit --allow-empty -qm base \
  && git_ worktree add -qb row/g1 "$W/wt-g1" main && git_ -C "$W/wt-g1" commit --allow-empty -qm "g1: the work"; } > "$W/git.log" 2>&1 \
  || red "the repository was not made: $(first "$W/git.log")"

# THE VAULT ALONE: one seat b1 named at the table, and the GO beside it; the whole run in a subshell, its lines in a log
record_vault() (
  . "$m2/lane.sh"; eval "$(sed -e '/^turn_sessions() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/turn_sessions.sh")"
  need_a && need_pack talk && need_pack tasks && need_pack program && need_pack notes && make_person > /dev/null || { echo "the scratch vault: $WHY"; exit 2; }
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$T/lead" "$T/lead-b1"
  printf '%s\n' "$TABLE" > "$FA/table"; printf '%s\n' "$TABLE" > "$FA/places"   # the record of the table's place (lane.sh table_place)
  printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "${PLACE:-}" "${ROOM:-}" > "$FA/lead-b1.made"
  roster_note b1 || { echo "the Owner's note naming b1: $WHY"; exit 2; }
  printf 'vault\n' > "$FA/table-record"   # THE GO: the vault's table is the record, the outside table its mirror
  b() { local out=$1; shift; lead_a call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
  o() { local out=$1; shift; oa call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
  must() { [ "$(jget "$T/$1" answer 2> /dev/null)" = done ] || { echo "$2: $(first "$T/$1.err" "$T/$1")"; exit 1; }; }
  # wayout <n>: THE ONE COMMAND, with b1's two inputs and the vault as the record; its whole output in way.<n>
  wayout() { ( cd "$T" && env -i PATH="$PATH" HOME="$HOME" ONEIRON_AS="$FA/lead-b1" ONEIRON_DOOR="$SEAT_A" P="$PA" TABLE="$TABLE" \
    M2_TABLE_EXPORT="$W/out" M2_TABLE_RECORD=vault bash "$m2/lane.sh" export ) > "$W/way.$1" 2>&1; }
  # row_reads <file> <id> <fields as JSON>: the row of that id in a written-out table reads those fields
  row_reads() { python3 -I -c '
import json, sys
rows = {r["id"]: r for r in json.load(open(sys.argv[1]))}
r, want = rows.get(sys.argv[2]), json.loads(sys.argv[3])
if r is None: print(sys.argv[2] + " is not in it (rows: " + ", ".join(rows) + ")"); sys.exit(1)
bad = ["%s reads %r, not %r" % (k, r.get(k), v) for k, v in want.items() if r.get(k) != v]
if bad: print(sys.argv[2] + ": " + "; ".join(bad)); sys.exit(1)' "$@"; }
  # mirror <act> <id> <fields>: after the act, the way out is green, table.json is turned to a file of its own, and the
  # row reads there as the vault holds it
  N=0; LAST=""; OUTS=""
  mirror() {
    N=$((N + 1)); wayout "$N"
    [ "$(tail -n 1 "$W/way.$N" | cut -c1-17)" = "lane export green" ] || { echo "the way out after $1: $(tail -n 1 "$W/way.$N")"; exit 1; }
    local now; now=$(readlink "$W/out/table.json")
    [ -n "$now" ] && [ "$now" != "$LAST" ] || { echo "the way out after $1 did not turn table.json to a file of its own: ${now:-no link}"; exit 1; }
    LAST=$now
    row_reads "$W/out/table.json" "$2" "$3" > "$W/reads.$N" || { echo "the mirror after $1 does not read as the vault: $(cat "$W/reads.$N")"; exit 1; }
    OUTS="${OUTS:+$OUTS, }$1"
  }
  # tasks <file>: every task at the table's place as the Owner's door lists it, whole, in the order of their ids
  tasks() {
    o "list.$1" tasks.list '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":false}' \
      && python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); assert not d.get("next"); print(json.dumps(sorted((t for _, t in d["tasks"]), key=lambda t: t["task"]), sort_keys=True))' "$T/list.$1" > "$W/vault.$1" 2> "$W/vault.$1.err" \
      || { echo "the Owner's read of the vault's tasks ($1): $(first "$W/vault.$1.err" "$T/list.$1.err" "$T/list.$1")"; exit 1; }
  }

  # life: added, claimed, handed in, answered, closed, reopened, each written out after it
  o add.g1 tasks.steer '{"Add":{"line":"g1","brief":{"objective":"the piece of g1","intent":"unblocks step 7","limits":[],"read_first":[],"done_means":["true","green"],"ask_when":[]},"waits_on":[],"open_to_take":true}}'
  must add.g1 "the Owner's add of g1"; G1=$(jget "$T/add.g1" task)
  [ -n "$G1" ] || { echo "the add of g1 answered no task: $(first "$T/add.g1")"; exit 1; }
  mirror added g1 '{"kind": "build", "state": "open", "piece": "the piece of g1", "done": "true", "expect": "green", "claimed_by": "", "attempts": 0}'
  b take.g1 tasks.take "{\"task\":\"$G1\"}"; must take.g1 "b1's claim of g1"
  mirror claimed g1 '{"state": "claimed", "claimed_by": "b1", "attempts": 1}'
  H=$(git -C "$REPO" rev-parse row/g1)
  b hand.g1 program.hand_in "{\"work\":\"$G1\",\"repo\":\"$REPO\",\"branch\":\"row/g1\",\"head\":\"$H\"}"
  [ "$(jget "$T/hand.g1" reads)" = handed-in ] || { echo "b1's hand-in of g1: $(first "$T/hand.g1.err" "$T/hand.g1")"; exit 1; }
  mirror "handed in" g1 "{\"state\": \"handed_in\", \"claimed_by\": \"b1\", \"branch\": \"row/g1\", \"head\": \"$H\", \"repo\": \"$REPO\"}"
  QA=$(python3 -I -c 'import json; print(json.dumps({"line": "q1", "role": "Task", "brief": {"objective": "may g1 land before the GO?", "intent": "unblocks step -",
    "limits": ["a question of the lane'"'"'s table about g1: answered by the Owner, never taken"], "read_first": [], "done_means": ["wait for the GO", ""], "ask_when": []},
    "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": False, "watch": False, "origin": None,
    "written_from": [], "caller_key": list(b"lane question q1")}))')
  b ask.q1 tasks.create "$QA"; must ask.q1 "b1's question q1"; Q1=$(jget "$T/ask.q1" task)
  mirror asked q1 '{"kind": "question", "state": "open", "about": "g1", "question": "may g1 land before the GO?", "default": "wait for the GO", "answer": ""}'
  o answer.q1 tasks.steer "{\"Change\":{\"task\":\"$Q1\",\"line\":null,\"objective\":null,\"done_means\":[\"wait for the GO\",\"yes: the vault is the record\"],\"waits_on\":null,\"open_to_take\":null}}"
  must answer.q1 "the Owner's answer of q1 (its change)"
  o answered.q1 tasks.steer "{\"Close\":{\"task\":\"$Q1\",\"reason\":\"answered: yes: the vault is the record\"}}"; must answered.q1 "the Owner's answer of q1 (its close)"
  mirror answered q1 '{"kind": "question", "state": "answered", "about": "g1", "answer": "yes: the vault is the record"}'
  o close.g1 tasks.steer "{\"Close\":{\"task\":\"$G1\",\"reason\":\"closed: the GO comes first\"}}"; must close.g1 "the Owner's close of g1"
  mirror closed g1 '{"state": "closed", "claimed_by": "", "why": "closed: the GO comes first"}'
  o reopen.g1 tasks.steer "{\"Reopen\":{\"task\":\"$G1\",\"left\":\"left: all of it\"}}"; must reopen.g1 "the Owner's reopen of g1"
  mirror reopened g1 '{"state": "open", "claimed_by": "", "why": ""}'
  [ ! -e "$FA/imported" ] || { echo "a row came into the vault by import: $(first "$FA/imported")"; exit 1; }
  echo "life: green (in the vault alone, nothing imported: the Owner added g1 ${G1:0:12}; b1 claimed it and handed it in on row/g1 at ${H:0:12}; b1 asked q1 about it and the Owner answered; the Owner closed g1 with a reason and reopened it)"
  echo "out: green (after each act the mirror written from the vault by lane.sh export with b1's two inputs, table.json turned each time, the row as the vault left it: $OUTS; $N ways out)"

  # import: the mirror changed outside, g1 changed inside too; the import of the mirror writes nothing
  OUTSIDE=$LAST
  python3 -I - "$W/out/table.json" <<'PY' || { echo "the outside's change of the mirror was not made"; exit 1; }
import json, sys
rows = json.load(open(sys.argv[1]))
for r in rows:
    if r["id"] == "g1": r.update(state="closed", why="closed outside: the mirror says so")
    if r["id"] == "q1": r["answer"] = "no: said again outside"
z1 = dict(next(r for r in rows if r["id"] == "g1"), id="z1", piece="a row the mirror has and the vault never had", state="open", why="")
json.dump(rows + [z1], open(sys.argv[1], "w"), indent=1, sort_keys=True)
PY
  b take2.g1 tasks.take "{\"task\":\"$G1\"}"; must take2.g1 "b1's second claim of g1"
  tasks before
  if lane_import b1 "$W/out/table.json" > "$W/import.out" 2>&1; then echo "the import of the mirror into the vault was not refused: $(first "$W/import.out")"; exit 1; fi
  grep -qF "THE VAULT'S TABLE IS THE RECORD" <<< "$WHY" || { echo "the import of the mirror was refused, but not as the record's: $WHY"; exit 1; }
  tasks after.import
  cmp -s "$W/vault.before" "$W/vault.after.import" || { echo "the refused import changed the vault's tasks: $(diff "$W/vault.before" "$W/vault.after.import" | head -c 300)"; exit 1; }
  [ ! -e "$FA/imported" ] || { echo "the refused import wrote the record imported: $(first "$FA/imported")"; exit 1; }
  ! grep -qF '"line": "z1"' "$W/vault.after.import" || { echo "z1, the mirror's own row, came into the vault"; exit 1; }
  echo "import: green (the mirror changed outside: g1 closed, q1 answered otherwise, z1 added; g1 claimed again inside; the import of it refused: $WHY; the vault's $(python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1]))))' "$W/vault.before") tasks read as before, no z1, no record imported)"

  # differs: the next way out names what the mirror changed, overwrites it from the vault, and leaves the vault alone
  N=$((N + 1)); wayout "$N"; last=$(tail -n 1 "$W/way.$N")
  [ "$(cut -c1-17 <<< "$last")" = "lane export green" ] || { echo "the way out over a mirror that differs: $last"; exit 1; }
  grep -qF "THE MIRROR DIFFERED FROM THE VAULT" <<< "$last" || { echo "the way out did not say the mirror differed: $last"; exit 1; }
  for r in g1 q1 z1; do grep -qE "(: |; )$r \(" <<< "$last" || { echo "the way out did not name $r as differing: $last"; exit 1; }; done
  now=$(readlink "$W/out/table.json")
  [ -n "$now" ] && [ "$now" != "$OUTSIDE" ] || { echo "table.json still links the outside's file $OUTSIDE"; exit 1; }
  row_reads "$W/out/table.json" g1 '{"state": "claimed", "claimed_by": "b1", "attempts": 2, "why": ""}' > "$W/reads.g1" || { echo "the mirror was not overwritten from the vault: $(cat "$W/reads.g1")"; exit 1; }
  row_reads "$W/out/table.json" q1 '{"state": "answered", "answer": "yes: the vault is the record"}' > "$W/reads.q1" || { echo "the mirror was not overwritten from the vault: $(cat "$W/reads.q1")"; exit 1; }
  ! row_reads "$W/out/table.json" z1 '{}' > /dev/null || { echo "z1, the mirror's own row, is still in table.json"; exit 1; }
  row_reads "$W/out/$OUTSIDE" z1 '{"state": "open"}' > "$W/reads.kept" || { echo "the outside's file was not kept under its time: $(cat "$W/reads.kept")"; exit 1; }
  tasks after.export
  cmp -s "$W/vault.before" "$W/vault.after.export" || { echo "the way out changed the vault's tasks: $(diff "$W/vault.before" "$W/vault.after.export" | head -c 300)"; exit 1; }
  echo "differs: green (the way out named the mirror's own changes: $(sed 's/.*overwritten from it: //' <<< "$last"); table.json turned from $OUTSIDE to $now, the vault's read: g1 claimed by b1 at 2 attempts, q1's answer the vault's, no z1; the outside's file kept under its time; the vault's tasks as before)"
  exit 0
)

record_vault > "$W/record.log" 2>&1 || red "the vault alone: $(tail -n 1 "$W/record.log")"
cat "$W/record.log"

# back: the way back, run unedited with the program this check was given
M1_PROGRAM=${GIVEN:-$M1_PROGRAM} bash "$here/table_way_back.sh" > "$W/back.log" 2>&1; rc=$?
cat "$W/back.log"
[ "$rc" = 0 ] && [[ "$(grep -v '^$' "$W/back.log" | tail -n 1)" == 'table way back: green: '* ]] || red "back: tools/m3/table_way_back.sh ended $rc: $(tail -n 1 "$W/back.log")"
echo "back: green (tools/m3/table_way_back.sh, unedited, green: no row lost on the way back)"

echo "go table record: green: a row added, claimed, handed in, answered, closed and reopened in the vault alone; the mirror written from the vault after each act; the import of a mirror that differs refused, nothing written; the mirror that differed named and overwritten, never the vault; the way back green"
