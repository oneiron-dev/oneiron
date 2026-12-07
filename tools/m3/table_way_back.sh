#!/usr/bin/env bash
# table_way_back.sh: THE ONE TABLE IN THE VAULT IS WRITTEN BACK OUT AS THE LANE'S TABLE BY ONE COMMAND (row
# m3-table-way-back: stage 2 makes the vault the one table; its GO is cheap only with a way back that loses no row).
# Its OWN two scratch vaults on this machine (tools/m1/lib.sh, the seats' side of the door; no ssh, no unit, no lane or
# trial folder, no push, no key printed), one seat b1 in each, named at the table by the Owner (lane.sh roster_note).
# THE SOURCE: a table of every shape is imported (lane.sh rows, then import): open, open behind a dependency, claimed,
# claimed with 2 attempts, handed in, landed, closed, an open and an answered question, in an order. Inside, through the
# door: b1 claims a row and hands it in; b1 claims one, runs its check, hands it in and lands it (lane_land; the push is
# acknowledged on this machine only); b1 asks a question (a row of the table's question kind) and the look answers it;
# the look (the Owner's tasks.steer) adds a row, closes one with a reason, puts one first and reopens the closed one.
# THE WAY OUT is ONE command of tools/m2/lane.sh: `lane.sh export` with b1's two inputs (ONEIRON_AS, ONEIRON_DOOR, P,
# TABLE) and M2_TABLE_EXPORT, in the format `import` reads. The three cases, one line each:
#   same    that file imported into a FRESH vault (b1 attached there) and written out again by the same command gives
#           the same table, row for row and field for field: state, branch, head, attempts, claimer, order,
#           dependencies, question and answer, the reason of a close, and every other field the export writes;
#   bytes   a second way out with no change inside is byte for byte the first;
#   both    a row changed on both sides (closed in the written-out table, given back inside) is NAMED by the next way
#           out, which is red and keeps table.json on the outside's file; a row changed on one side only is not named.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/table_way_back.sh [--keep]
# With no M1_PROGRAM it builds this tree's program first (cargo). The last line: "table way back: green: same ...;
# bytes ...; both ..." or "table way back: red, <the first that did not hold>"; exit 0, 1, 2 (usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd); ROOT=$(cd "$here/../.." && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
W=$(mktemp -d /tmp/m3-table-way-back.XXXXXX)
[ "${1:-}" = --keep ] && echo "kept: $W" >&2 || trap 'rm -rf "$W"' EXIT
red() { echo "table way back: red, $1"; exit 1; }
first() { cat "$@" 2>/dev/null | head -c 300 | tr '\n\t' '  '; }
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

# the landing's push goes nowhere: a git on the host's PATH that acknowledges a push on this machine
mkdir -p "$W/bin"; cat > "$W/bin/git" <<GIT
#!/bin/sh
if [ "\$1" = push ]; then echo ack >> '$W/acks'; exit 0; fi
exec /usr/bin/git "\$@"
GIT
chmod 700 "$W/bin/git"; export PATH="$W/bin:$PATH" GIT_ALLOW_PROTOCOL=file GIT_CONFIG_NOSYSTEM=1
# the repository both vaults name: main, and a branch for each row handed in inside, each in a worktree
REPO=$W/repo
git_() { /usr/bin/git -C "$REPO" -c user.name=fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false "$@"; }
{ /usr/bin/git init -q -b main "$REPO" && git_ commit --allow-empty -qm base \
  && git_ worktree add -qb row/hand1 "$W/wt-hand1" main && git_ -C "$W/wt-hand1" commit --allow-empty -qm "hand1: the work" \
  && git_ worktree add -qb row/land1 "$W/wt-land1" main && echo landed > "$W/wt-land1/land1.txt" \
  && git_ -C "$W/wt-land1" add land1.txt && git_ -C "$W/wt-land1" commit -qm "land1: the work"; } > "$W/git.log" 2>&1 \
  || red "the repository was not made: $(first "$W/git.log")"

# THE TABLE: every shape, in an order, with the board's columns (attempts and branch too)
python3 -I - "$W/table.sqlite" <<'PY' || red "the table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text, attempts integer, branch text)")
C = "0123456789abcdef0123456789abcdef01234567"
for n, (rid, kind, dep, state, by, commit, q, about, dflt, ans, att, br) in enumerate((
        ("o1", "build", "", "open", "", "", "", "", "", "", 0, ""),
        ("d1", "build", "o1", "open", "", "", "", "", "", "", 0, ""),
        ("c1", "build", "", "claimed", "b1", "", "", "", "", "", 1, ""),
        ("c2", "build", "o1", "claimed", "b1", "", "", "", "", "", 2, ""),
        ("h1", "build", "", "handed-in", "b1", "", "", "", "", "", 1, "row/h1"),
        ("l1", "build", "", "landed", "", C, "", "", "", "", 1, "row/l1"),
        ("x1", "build", "", "closed", "", "", "", "", "", "", 0, ""),
        ("q1", "question", "", "open", "", "", "which landing first?", "o1", "o1 first", "", 0, ""),
        ("q2", "question", "", "answered", "", "", "is l1 whole?", "l1", "yes", "yes: it is", 0, ""),
        ("hand1", "build", "", "open", "", "", "", "", "", "", 0, ""),
        ("land1", "build", "", "open", "", "", "", "", "", "", 0, ""),
        ("cl1", "build", "", "open", "", "", "", "", "", "", 0, ""),
        ("cl2", "build", "", "open", "", "", "", "", "", "", 0, "")), 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, kind, float(n), "7", "the piece of " + rid if kind == "build" else "",
              "true" if kind == "build" else "", "", "", dep, state, by, commit, q, about, dflt, ans, att, br))
c.commit()
PY
bash "$m2/lane.sh" rows "$W/table.sqlite" > "$W/rows.json" 2> "$W/rows.err" || red "lane.sh rows did not read the table: $(first "$W/rows.err")"

# a vault of its own, one seat b1 in it named at the table: run in a subshell by phase
vault() {
  . "$m2/lane.sh"; eval "$(sed -e '/^turn_sessions() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/turn_sessions.sh")"
  need_a && need_pack talk && need_pack tasks && need_pack program && need_pack notes && make_person > /dev/null || { echo "the scratch vault: $WHY"; exit 2; }
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$T/lead" "$T/lead-b1"
  printf '%s\n' "$TABLE" > "$FA/table"; printf '%s\n' "$TABLE" > "$FA/places"   # the record of the table's place (lane.sh table_place)
  printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "${PLACE:-}" "${ROOM:-}" > "$FA/lead-b1.made"
  roster_note b1 || { echo "the Owner's note naming b1: $WHY"; exit 2; }
}
# wayout <dest> <out>: THE ONE COMMAND, with b1's two inputs; its whole output in <out>
wayout() { ( cd "$T" && env -i PATH="$PATH" HOME="$HOME" ONEIRON_AS="$FA/lead-b1" ONEIRON_DOOR="$SEAT_A" P="$PA" TABLE="$TABLE" M2_TABLE_EXPORT="$1" bash "$m2/lane.sh" export ) > "$2" 2>&1; }
green_out() { [ "$(tail -n 1 "$1" | cut -c1-17)" = "lane export green" ]; }
task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }
b() { local out=$1; shift; lead_a call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
o() { local out=$1; shift; oa call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
isdone() { [ "$(jget "$T/$1" answer 2> /dev/null)" = done ]; }
must() { isdone "$1" || { echo "$2: $(first "$T/$1.err" "$T/$1")"; exit 1; }; }
import_all() { local i; for i in 1 2 3; do lane_import b1 "$1" > /dev/null && return 0; case "$WHY" in *"NOT MADE YET"*) sleep 1 ;; *) return 1 ;; esac; done; return 1; }

# THE SOURCE VAULT: the import, the acts inside, the way out twice, then a row changed on both sides
source_vault() (
  vault
  import_all "$W/rows.json" || { echo "the import of the table: $WHY"; exit 1; }
  for r in o1 d1 c1 c2 h1 l1 x1 q1 q2 hand1 land1 cl1 cl2; do [ -n "$(task_of $r)" ] || { echo "the import recorded no task for $r"; exit 1; }; done
  # b1 claims hand1 and hands it in
  H=$(/usr/bin/git -C "$REPO" rev-parse row/hand1)
  b take.hand1 tasks.take "{\"task\":\"$(task_of hand1)\"}"; must take.hand1 "b1's take of hand1"
  b hand.hand1 program.hand_in "{\"work\":\"$(task_of hand1)\",\"repo\":\"$REPO\",\"branch\":\"row/hand1\",\"head\":\"$H\"}"
  [ "$(jget "$T/hand.hand1" reads)" = handed-in ] || { echo "b1's hand-in of hand1: $(first "$T/hand.hand1.err" "$T/hand.hand1")"; exit 1; }
  # b1 claims land1, runs its check, hands it in; the landing lands it
  TL=$(task_of land1); HL=$(/usr/bin/git -C "$REPO" rev-parse row/land1)
  b take.land1 tasks.take "{\"task\":\"$TL\"}"; must take.land1 "b1's take of land1"
  b run.land1 program.run "{\"work\":\"$TL\",\"worktree\":\"$W/wt-land1\",\"command\":\"true\",\"expect\":\"\",\"env\":[]}"; must run.land1 "b1's program.run of land1"
  for _ in $(seq 1 150); do b read.land1 program.read "\"$TL\"" && [ "$(jget "$T/read.land1" state)" = Ended ] && break; sleep 0.2; done
  [ "$(jget "$T/read.land1" passed)" = true ] || { echo "b1's run of land1 did not pass: $(first "$T/read.land1")"; exit 1; }
  b hand.land1 program.hand_in "{\"work\":\"$TL\",\"repo\":\"$REPO\",\"branch\":\"row/land1\",\"head\":\"$HL\"}"
  [ "$(jget "$T/hand.land1" reads)" = handed-in ] || { echo "b1's hand-in of land1: $(first "$T/hand.land1.err" "$T/hand.land1")"; exit 1; }
  M2_LAND_SECS=120 M2_TABLE_EXPORT=$W/landing lane_land b1 "$TL" main "$W/no-transport" '' > "$T/land" 2>&1 || { echo "the landing of land1: $WHY"; exit 1; }
  # b1 asks a question about hand1, as a row of the table's question kind; the look answers it
  QA=$(python3 -I -c 'import json; print(json.dumps({"line": "q3", "role": "Task", "brief": {"objective": "may hand1 land before o1?", "intent": "unblocks step -",
    "limits": ["a question of the lane'"'"'s table about hand1: answered by the Owner, never taken"], "read_first": [], "done_means": ["wait for o1", ""], "ask_when": []},
    "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": False, "watch": False, "origin": None,
    "written_from": [], "caller_key": list(b"lane question q3")}))')
  b ask.q3 tasks.create "$QA"; must ask.q3 "b1's question q3"
  TQ=$(jget "$T/ask.q3" task)
  o answer.q3 tasks.steer "{\"Change\":{\"task\":\"$TQ\",\"line\":null,\"objective\":null,\"done_means\":[\"wait for o1\",\"no: o1 lands first\"],\"waits_on\":null,\"open_to_take\":null}}"; must answer.q3 "the look's answer of q3 (its change)"
  o answered.q3 tasks.steer "{\"Close\":{\"task\":\"$TQ\",\"reason\":\"answered: no: o1 lands first\"}}"; must answered.q3 "the look's answer of q3 (its close)"
  # the look adds a row, closes one with a reason, puts one first, reopens one
  o add.a1 tasks.steer '{"Add":{"line":"a1","brief":{"objective":"the piece of a1","intent":"unblocks step 7","limits":[],"read_first":[],"done_means":["true","green"],"ask_when":[]},"waits_on":[],"open_to_take":true}}'
  must add.a1 "the look's add of a1"
  o close.cl1 tasks.steer "{\"Close\":{\"task\":\"$(task_of cl1)\",\"reason\":\"closed: folded into o1\"}}"; must close.cl1 "the look's close of cl1"
  o order.d1 tasks.steer "{\"Order\":{\"task\":\"$(task_of d1)\",\"to\":\"First\"}}"; must order.d1 "the look's order of d1"
  o close.cl2 tasks.steer "{\"Close\":{\"task\":\"$(task_of cl2)\",\"reason\":\"closed: too early\"}}"; must close.cl2 "the look's close of cl2"
  o reopen.cl2 tasks.steer "{\"Reopen\":{\"task\":\"$(task_of cl2)\",\"left\":\"left: all of it\"}}"; must reopen.cl2 "the look's reopen of cl2"
  echo "inside: b1 claimed hand1 and handed it in; b1 landed land1; b1 asked q3 and the look answered it; the look added a1, closed cl1 with a reason, put d1 first, closed cl2 and reopened it"
  # the way out, twice with no change between
  wayout "$W/out" "$W/way1" && green_out "$W/way1" || { echo "the way out: $(tail -n 1 "$W/way1")"; exit 1; }
  cp "$(readlink -f "$W/out/table.json")" "$W/first.json"
  wayout "$W/out" "$W/way2" && green_out "$W/way2" || { echo "the second way out: $(tail -n 1 "$W/way2")"; exit 1; }
  cp "$(readlink -f "$W/out/table.json")" "$W/second.json"; readlink "$W/out/table.json" > "$W/second.name"
  # a row changed on both sides: c1 closed in the written-out table, given back inside; o1's piece changed outside only
  python3 -I - "$W/out/table.json" <<'PY' || { echo "the outside's change was not made"; exit 1; }
import json, sys
rows = json.load(open(sys.argv[1]))
for r in rows:
    if r["id"] == "c1": r.update(state="closed", claimed_by="")
    if r["id"] == "o1": r["piece"] = "the piece of o1, said again outside"
json.dump(rows, open(sys.argv[1], "w"), indent=1, sort_keys=True)
PY
  b back.c1 tasks.give_back "{\"task\":\"$(task_of c1)\",\"text\":\"given back: another row first\"}"; must back.c1 "b1's give-back of c1"
  o add.a2 tasks.steer '{"Add":{"line":"a2","brief":{"objective":"the piece of a2","intent":"unblocks step 7","limits":[],"read_first":[],"done_means":["true","green"],"ask_when":[]},"waits_on":[],"open_to_take":true}}'
  must add.a2 "the look's add of a2"
  wayout "$W/out" "$W/way3"; echo $? > "$W/way3.rc"
  exit 0
)
# THE FRESH VAULT: the first way out imported, and written out again by the same command
fresh_vault() (
  vault
  import_all "$W/first.json" || { echo "the import of the written-out table into a fresh vault: $WHY"; exit 1; }
  wayout "$W/fresh" "$W/way4" && green_out "$W/way4" || { echo "the way out of the fresh vault: $(tail -n 1 "$W/way4")"; exit 1; }
  cp "$(readlink -f "$W/fresh/table.json")" "$W/again.json"
)

source_vault > "$W/source.log" 2>&1 || red "the source vault: $(tail -n 1 "$W/source.log")"
cat "$W/source.log"
fresh_vault > "$W/fresh.log" 2>&1 || red "the fresh vault: $(tail -n 1 "$W/fresh.log")"

# same: field for field
python3 -I - "$W/first.json" "$W/again.json" <<'PY' > "$W/same" || red "same: $(cat "$W/same")"
import json, sys
a, b = ({r["id"]: r for r in json.load(open(f))} for f in sys.argv[1:3])
bad = []
for i in sorted(set(a) | set(b)):
    if i not in b: bad.append(f"{i} is not in the fresh vault's table"); continue
    if i not in a: bad.append(f"{i} came into the fresh vault from nowhere"); continue
    for k in sorted(set(a[i]) | set(b[i])):
        if a[i].get(k) != b[i].get(k): bad.append(f"{i}.{k}: {a[i].get(k)!r} became {b[i].get(k)!r}")
if [r["id"] for r in json.load(open(sys.argv[1]))] != [r["id"] for r in json.load(open(sys.argv[2]))]: bad.append("the rows' order differs")
if bad: print("; ".join(bad)); sys.exit(1)
r = a
need = {"o1": ("open", None), "d1": ("open", None), "c1": ("claimed", "b1"), "c2": ("claimed", "b1"), "h1": ("handed_in", "b1"), "l1": ("landed", None),
        "x1": ("closed", None), "cl2": ("open", None), "q1": ("open", None), "q2": ("answered", None), "q3": ("answered", None), "hand1": ("handed_in", "b1"),
        "land1": ("landed", None), "cl1": ("closed", None), "a1": ("open", None)}
miss = [f"{i} reads {r.get(i, {}).get('state')}/{r.get(i, {}).get('claimed_by')!r}, not {s}/{by}" for i, (s, by) in need.items()
        if i not in r or r[i]["state"] != s or (by and r[i]["claimed_by"] != by)]
if r.get("c2", {}).get("attempts") != 2: miss.append(f"c2 reads {r.get('c2', {}).get('attempts')} attempts, not 2")
if r.get("d1", {}).get("depends_on") != "o1" or r.get("d1", {}).get("order") != 1: miss.append(f"d1 does not read first, behind o1: {r.get('d1')}")
if r.get("cl1", {}).get("why") != "closed: folded into o1": miss.append(f"cl1's close has no reason: {r.get('cl1', {}).get('why')!r}")
if r.get("q3", {}).get("answer") != "no: o1 lands first" or r.get("q3", {}).get("about") != "hand1": miss.append(f"q3 is not answered about hand1: {r.get('q3')}")
if not (r.get("hand1", {}).get("head") and r.get("hand1", {}).get("branch") == "row/hand1"): miss.append(f"hand1 has no head on its branch: {r.get('hand1')}")
if not (r.get("land1", {}).get("landed_commit") and r.get("land1", {}).get("branch") == "row/land1"): miss.append(f"land1 has no commit on its branch: {r.get('land1')}")
if miss: print("the source table is not of every shape: " + "; ".join(miss)); sys.exit(1)
print(f"{len(a)} rows, {sum(len(x) for x in a.values())} fields, each the same")
PY
echo "same: green (the way out imported into a fresh vault and written out again: $(cat "$W/same"); every shape kept: open, behind a dependency, claimed, 2 attempts, handed in with its head, landed with its commit, closed with its reason, reopened, open and answered questions, the look's row and order)"

# bytes: the second way out is the first, byte for byte
cmp -s "$W/first.json" "$W/second.json" || red "bytes: the second way out with no change inside differs from the first: $(diff "$W/first.json" "$W/second.json" | head -c 300 | tr '\n' ' ')"
echo "bytes: green (two ways out with no change between: $(wc -c < "$W/first.json") bytes each, the same, sha256 $(sha256sum < "$W/first.json" | cut -c1-12))"

# both: the third way out names c1 and only c1, is red, and keeps table.json on the outside's file
[ "$(cat "$W/way3.rc")" != 0 ] || red "both: the way out after c1 changed on both sides was green: $(tail -n 1 "$W/way3")"
last=$(tail -n 1 "$W/way3")
grep -qF "CHANGED ON BOTH SIDES" <<< "$last" && grep -qE ': c1 \(' <<< "$last" || red "both: the way out did not name c1 as changed on both sides: $last"
grep -qE '(: |; )(o1|a2) \(' <<< "$last" && red "both: the way out named a row changed on one side only: $last"
[ "$(readlink "$W/out/table.json")" = "$(cat "$W/second.name")" ] || red "both: table.json was turned from the outside's file to $(readlink "$W/out/table.json")"
kept=$(ls "$W/out" | grep -c '^table-.*\.json$')
[ "$kept" = 3 ] || red "both: the vault's table of the third way out was not kept beside the others ($kept files)"
echo "both: green (c1, closed outside and given back inside, named by the way out: $(sed 's/.*inside the vault: //; s/; the vault.*//' <<< "$last"); o1 changed outside only and a2 added inside only not named; table.json kept on the outside's file, the vault's table kept under its time)"

echo "table way back: green: same (a fresh vault's way out equals the source's, row for row and field for field), bytes (a second way out is byte for byte the first), both (a row changed on both sides is named, not silently won); one command: lane.sh export with a seat's two inputs"
