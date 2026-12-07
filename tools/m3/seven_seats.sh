#!/usr/bin/env bash
# seven_seats.sh: SEVEN SEATS WORK ONE TABLE AT ONCE, AND NO ROW IS TAKEN TWICE OR LOST (row m3-seven-seats-one-table).
# Stage 2 runs the lane's width (seven builders) on the ONE table in the vault. Its OWN scratch vault on A (this machine)
# and B (a second host on this machine; no ssh), seven seats s1..s7 and one reader rd attached as the lane attaches a
# builder (tools/m2/lane.sh), a small git repository of its own (one test script) with a bare remote beside it (never a
# public remote), no model, no unit, no lane or trial folder, no key printed. A table of 12 small open rows r01..r12 is
# imported (lane.sh import); each row adds its own file rows/<row>.txt, and r01 and r02 both change shared.txt too.
# The seven stand-in seats (shell loops, no model) start together; each, with its own key at the seats' side:
#   next     reads the rows ready to take (tasks.list ready_only, the table's order) and takes the first (tasks.take);
#            a take refused because another seat was first is a lost race, kept by its refusal's name, and the seat
#            tries the next ready row;
#   build    cuts a worktree of the repository on row/<row> from main as it stands, makes the row's change and commits;
#   run      runs the row's done command 'sh test.sh' through the door (program.run: behind the fence) and reads it ended;
#   land     hands it in (program.hand_in) and asks for the landing (program.land), read until it ends; landed, the seat
#            finishes the row (tasks.finish, "landed at <commit>"); handed back (the one conflict: r01 and r02 both
#            change shared.txt from the same main), the row stands with its seat by name (tasks.get Taken by it, its
#            try unchanged; program.landing names it and the file): the seat merges main, mends, runs, hands in again and
#            lands; then it takes the next row, until none is ready.
# Beside them the reader reads the table's views next, claims and changed (tools/m2/table_views.sh) again and again
# until the seats have ended. One line a case, then the last line:
#   (1) every row is taken by exactly one seat (one try each, by the seat that took it), ends Done and landed;
#   (2) the landings come one after another on main, each on the head before it (13 commits in one line, none a merge,
#       each landed commit the one after the last); the one conflict handed back to its seat by name and landed at its
#       second hand-in;
#   (3) no read of a view shows a row twice, in two states or held by two seats; a row read claimed is never read
#       open to take after it; changed, read after the run, names one add, one claim and one landing a row;
#   (4) the last line names the wall time and the acts refused for a lost race, by name.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/seven_seats.sh [--keep]
# The last line: "seven seats: green: 12 of 12 rows landed by 7 seats ..., the conflict of <row> reopened to <seat> by
# name and landed at its second hand-in ..., wall time <n> s, lost races refused <k> (...)" or "seven seats: red: <the
# first unexpected answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
. "$m2/table_views.sh"
red() { echo "seven seats: red: $1"; exit 1; }
export GIT_ALLOW_PROTOCOL=file
SEATS="s1 s2 s3 s4 s5 s6 s7"; ROWS="r01 r02 r03 r04 r05 r06 r07 r08 r09 r10 r11 r12"
PIDS=""
cleanup() { local p; for p in $PIDS; do kill "$p" 2>/dev/null; done; for p in $PIDS; do wait "$p" 2>/dev/null; done; m1_cleanup; }
trap cleanup EXIT
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
TOP=$T
for s in $SEATS rd; do lane_builder "$s" || red "$s was not attached: $WHY"; done
echo "seated: s1 to s7 and the reader rd, each at a place of its own; the table at ${TABLE:0:12}"

# THE REPOSITORY: one test on main, shared.txt and the folder rows/; a bare remote beside it
repo=$T/repo; remote=$T/remote.git
(
  git init -q --bare "$remote" && git init -q -b main "$repo" && cd "$repo" && git config user.name owner \
    && git config user.email owner@example.invalid && git config commit.gpgsign false && mkdir rows \
    && printf '%s\n' '#!/bin/sh' '# the one test: each row file says its row is done; shared.txt holds no conflict' \
      'for f in rows/*.txt; do [ -e "$f" ] || continue; read -r l < "$f"; [ "$l" = "done: $(basename "$f" .txt)" ] || { echo "test: failed, $f says: $l"; exit 1; }; done' \
      'grep -qE "^(<<<<<<<|=======|>>>>>>>)" shared.txt && { echo "test: failed, shared.txt holds a conflict"; exit 1; }' \
      'echo "test: ok"' > test.sh \
    && printf 'shared: main\n' > shared.txt && printf 'the rows of seven_seats.sh\n' > rows/README \
    && git add test.sh shared.txt rows/README && git commit -qm "the first commit: one test" && git push -q "$remote" main
) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"
MAIN0=$(git -C "$repo" rev-parse main)

# THE TABLE: 12 open rows
python3 -I - "$T/table.sqlite" <<'PY' || red "the 12-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for n in range(1, 13):
    rid = "r%02d" % n
    piece = "rows/%s.txt says the row is done%s" % (rid, "; shared.txt names it" if n <= 2 else "")
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(n), "7", piece, "sh test.sh", "test: ok", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
T0=$(date +%s%3N); sleep 0.05
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import s1 "$T/rows.json" || red "the import: $WHY"
: > "$T/tasks"
for r in $ROWS; do t=$(task_of "$r"); [ -n "$t" ] || red "the import recorded no task for $r"; echo "$r $t" >> "$T/tasks"; done
for s in $SEATS rd; do echo "$s $(person_of "$s")" >> "$T/people"; done
echo "table: 12 open rows imported at the table's place (r01 and r02 both change shared.txt), main at ${MAIN0:0:10}"

# ---- THE SEAT: a stand-in builder, no model; every call with its own key at the seats' side
row_of() { awk -v t="$1" '$2 == t { print $1 }' "$TOP/tasks"; }
js() { python3 -I -c 'import json, sys; it = iter(sys.argv[1:]); print(json.dumps({k: json.loads(v) for k, v in zip(it, it)}))' "$@"; }
q() { python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1]))' "$1"; }
word_of() { jget "$1.err" word || jget "$1" word || grep -ohE '(tasks|program|gate|scope)\.[a-z_]+' "$1.err" "$1" 2>/dev/null | grep -vxE 'tasks\.(take|list)' | head -1; }
gitr() { local i; for i in 1 2 3 4 5; do git "$@" && return 0; sleep ".$((RANDOM % 9 + 1))"; done; return 1; }
seat() {
  local s=$1 ids t took rid wt head word i reads c
  trap - EXIT
  T=$TOP/seat.$s; mkdir -p "$T"; cd "$T" || exit 1
  act() { echo "$(date +%s%3N) $s $*" >> "$TOP/acts"; }
  fail() { act "error $*"; exit 1; }
  call() { local out=$1; shift; as_builder "$s" call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
  isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
  # run <task> <row> <head>: the done command through the door, read until it ended; it passed at the head
  run() {
    call run program.run "$(js work "$(q "$1")" worktree "$(q "$TOP/wt-$2")" command '"sh test.sh"' expect '"test: ok"' env '[]')" && isdone run \
      || fail "$2: program.run: $(first "$T/run.err" "$T/run")"
    for i in $(seq 1 300); do call read program.read "$(q "$1")" && [ "$(jget "$T/read" state)" = Ended ] && break; sleep .5; done
    [ "$(jget "$T/read" passed)" = true ] && [ "$(jget "$T/read" commit)" = "$3" ] && [ -n "$(jget "$T/read" fence)" ] \
      || fail "$2: the run did not pass behind the fence at ${3:0:10}: $(first "$T/read")"
    act "ran $2 $3 $(jget "$T/read" fence)"
  }
  # land <task> <row> <head>: hand in, ask for the landing, read it until it ended; LANDING_READS its reads
  land() {
    call hand program.hand_in "$(js work "$(q "$1")" repo "$(q "$repo")" branch "$(q "row/$2")" head "$(q "$3")")" && [ "$(jget "$T/hand" reads)" = handed-in ] \
      || fail "$2: program.hand_in: $(first "$T/hand.err" "$T/hand")"
    act "handed-in $2 $3"
    call land program.land "$(js work "$(q "$1")" target '"main"' remote "$(q "$remote")" private '""')" && isdone land \
      || fail "$2: program.land: $(first "$T/land.err" "$T/land")"
    act "asked-landing $2"
    reads=""
    for i in $(seq 1 600); do
      call landing program.landing "$(q "$1")" && reads=$(jget "$T/landing" reads)
      [ -n "$reads" ] && [ "$reads" != landing ] && break; sleep .5
    done
  }
  while :; do
    call next tasks.list '{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":true}' \
      || fail "tasks.list ready_only: $(first "$T/next.err" "$T/next")"
    ids=$(python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); print(" ".join(t["task"] for (_, t) in d["tasks"]))' "$T/next") \
      || fail "tasks.list ready_only answered no list: $(first "$T/next")"
    [ -n "$ids" ] || break
    took=""
    for t in $ids; do
      if call take tasks.take "{\"task\":\"$t\"}" && isdone take; then took=$t; break; fi
      word=$(word_of "$T/take"); act "lost $(row_of "$t") ${word:-unnamed} $(first "$T/take.err" "$T/take" | tr ' ' '_' | cut -c1-120)"
    done
    [ -n "$took" ] || continue
    rid=$(row_of "$took")
    call got tasks.get "{\"task\":\"$took\"}" || fail "$rid: tasks.get after the take: $(first "$T/got.err")"
    act "took $rid $(jget "$T/got" attempt)"
    wt=$TOP/wt-$rid
    gitr -C "$repo" worktree add -q -b "row/$rid" "$wt" main > "$T/git.log" 2>&1 || fail "$rid: no worktree: $(first "$T/git.log")"
    printf 'done: %s\n' "$rid" > "$wt/rows/$rid.txt"
    case "$rid" in r01|r02) printf 'shared: %s\n' "$rid" > "$wt/shared.txt" ;; esac
    gitr -C "$wt" add -A > "$T/git.log" 2>&1 && gitr -C "$wt" -c commit.gpgsign=false -c user.name="$s" -c user.email="$s@example.invalid" commit -qm "the row $rid" > "$T/git.log" 2>&1 \
      || fail "$rid: the commit: $(first "$T/git.log")"
    head=$(git -C "$wt" rev-parse HEAD); act "cut $rid $(git -C "$wt" rev-parse HEAD~1) $head"
    run "$took" "$rid" "$head"
    land "$took" "$rid" "$head"
    if [ "$reads" = "handed back" ]; then
      call held tasks.get "{\"task\":\"$took\"}" || fail "$rid: tasks.get after the hand-back: $(first "$T/held.err")"
      act "back $rid files=$(jget "$T/landing" files | tr -d '[]" ' ) by=$(jget "$T/landing" handed_in_by) state=$(jget "$T/held" state) holder=$(jget "$T/held" holder) try=$(jget "$T/held" attempt)"
      # the mend: main merged into the row's branch, the conflict resolved by naming both rows
      git -C "$wt" -c commit.gpgsign=false -c user.name="$s" -c user.email="$s@example.invalid" merge -q main > "$T/git.log" 2>&1
      printf 'shared: %s\n' "$(git -C "$wt" show main:shared.txt | sed 's/^shared: //') $rid" > "$wt/shared.txt"
      gitr -C "$wt" add -A > "$T/git.log" 2>&1 && gitr -C "$wt" -c commit.gpgsign=false -c user.name="$s" -c user.email="$s@example.invalid" commit -qm "the row $rid: main merged" > "$T/git.log" 2>&1 \
        || fail "$rid: the mend's commit: $(first "$T/git.log")"
      head=$(git -C "$wt" rev-parse HEAD); act "mended $rid $head"
      run "$took" "$rid" "$head"
      land "$took" "$rid" "$head"
    fi
    [ "$reads" = landed ] || fail "$rid: the landing reads ${reads:-nothing}: $(first "$T/landing")"
    c=$(jget "$T/landing" commit)
    call finish tasks.finish "$(js task "$(q "$took")" attempt null result "$(q "landed at $c")" behind null judged null)" && isdone finish \
      || fail "$rid: tasks.finish: $(first "$T/finish.err" "$T/finish")"
    act "landed $rid $c"
  done
  act "ended"
}

# ---- THE READER: each of the views next, claims and changed read again and again, the three at once, until the seats end
viewer() {
  local v=$1 n=0 s0
  trap - EXIT
  mkdir -p "$TOP/views"
  while [ ! -e "$TOP/seats.ended" ]; do
    n=$((n + 1))
    ( T=$TOP/views/$n.$v; mkdir -p "$T"; SEAT_ONLY=1; KA=$FA/lead-rd; s0=$(date +%s%3N)
      if lane_views "$T/lines" "$v" "$([ "$v" = changed ] && echo "$T0")"; then echo "$s0 $(date +%s%3N)" > "$T/when"; else echo "$WHY" > "$T/why"; fi )
  done
}

: > "$T/acts"
VPIDS=""; for v in next claims changed; do viewer "$v" & VPIDS="$VPIDS $!"; done; PIDS="$PIDS $VPIDS"
START=$(date +%s%3N)
SPIDS=""
for s in $SEATS; do seat "$s" & SPIDS="$SPIDS $!"; done
PIDS="$PIDS $SPIDS"
bad=0; for p in $SPIDS; do wait "$p" || bad=$((bad + 1)); done
END=$(date +%s%3N)
touch "$T/seats.ended"; for p in $VPIDS; do wait "$p"; done
WALL=$(( (END - START + 500) / 1000 ))
grep ' error ' "$T/acts" > /dev/null && red "a seat stopped: $(grep -m1 ' error ' "$T/acts" | cut -d' ' -f2-)"
[ "$bad" = 0 ] || red "$bad seat(s) ended with no error said: $(tail -n 3 "$T/acts" | tr '\n' '|')"
echo "run: the seven seats ended in $WALL s ($(grep -c ' took ' "$T/acts") takes, $(grep -c ' lost ' "$T/acts") lost races, $(grep -c ' landed ' "$T/acts") landings)"

# (1) every row: taken by exactly one seat, one try by it, Done, landed
for r in $ROWS; do
  t=$(awk -v r="$r" '$1 == r { print $2 }' "$T/tasks")
  oa call tasks.tries --place "$TABLE" "{\"task\":\"$t\"}" > "$T/tries.$r" 2> "$T/tries.$r.err" || red "tasks.tries of $r: $(first "$T/tries.$r.err")"
  oa call tasks.get --place "$TABLE" "{\"task\":\"$t\"}" > "$T/get.$r" 2> "$T/get.$r.err" || red "tasks.get of $r: $(first "$T/get.$r.err")"
  oa call program.landing --place "$TABLE" "\"$t\"" > "$T/landing.$r" 2> "$T/landing.$r.err" || red "program.landing of $r: $(first "$T/landing.$r.err" "$T/landing.$r")"
done
python3 -I - "$T" "$ROWS" > "$T/one" 2>&1 <<'PY' || red "$(tail -n 1 "$T/one")"
import json, sys
T, rows = sys.argv[1], sys.argv[2].split()
def out(f):
    d = json.load(open(f)); return d.get("output", d) if isinstance(d, dict) else d
people = dict(l.split() for l in open(T + "/people"))
acts = [l.split() for l in open(T + "/acts")]
took = {}
for a in acts:
    if a[2] == "took": took.setdefault(a[3], []).append(a[1])
for r in rows:
    by = took.get(r, [])
    if len(by) != 1: sys.exit("%s was taken by %d seats (%s), not by exactly one" % (r, len(by), " ".join(by) or "none"))
    tr = out("%s/tries.%s" % (T, r)).get("tries") or []
    if len(tr) != 1 or tr[0].get("by") != people[by[0]]:
        sys.exit("%s has %d tries (%s), not one by %s, the seat that took it" % (r, len(tr), " ".join(str(x.get("by"))[:12] for x in tr), by[0]))
    g = out("%s/get.%s" % (T, r)); l = out("%s/landing.%s" % (T, r))
    if g.get("state") != "Done": sys.exit("%s reads %s, not Done" % (r, g.get("state")))
    if l.get("reads") != "landed" or not l.get("commit"): sys.exit("%s's landing reads %s, not landed with a commit" % (r, l.get("reads")))
    if l.get("handed_in_by") != people[by[0]]: sys.exit("%s was handed in by %s, not by %s" % (r, str(l.get("handed_in_by"))[:12], by[0]))
seats = sorted({s for v in took.values() for s in v})
print("(1) green: 12 of 12 rows taken each by exactly one seat, one try by it, Done and landed; %d seats took rows (%s)" % (len(seats), " ".join(seats)))
PY
cat "$T/one"

# (2) the landings one after another on main; the conflict handed back to its seat by name, landed at its second hand-in
git -C "$repo" fetch -q "$remote" main 2> /dev/null
git --git-dir="$remote" rev-list --reverse --parents main > "$T/chain" || red "the remote's main does not read"
python3 -I - "$T" "$ROWS" "$MAIN0" > "$T/two" 2>&1 <<'PY' || red "$(tail -n 1 "$T/two")"
import json, sys
T, rows, main0 = sys.argv[1], sys.argv[2].split(), sys.argv[3]
def out(f):
    d = json.load(open(f)); return d.get("output", d) if isinstance(d, dict) else d
people = dict(l.split() for l in open(T + "/people"))
chain = [l.split() for l in open(T + "/chain")]
if chain[0] != [main0]: sys.exit("the remote's main does not begin at the first commit %s" % main0[:10])
for i, c in enumerate(chain[1:], 1):
    if len(c) != 2: sys.exit("the commit %s on main has %d parents: not one landing on the head before it" % (c[0][:10], len(c) - 1))
    if c[1] != chain[i - 1][0]: sys.exit("the commit %s on main stands on %s, not on the head before it" % (c[0][:10], c[1][:10]))
landed = {r: out("%s/landing.%s" % (T, r))["commit"] for r in rows}
line = [c[0] for c in chain[1:]]
if sorted(line) != sorted(landed.values()) or len(line) != 12:
    sys.exit("main holds %d commits after the first, the landings %d: %s" % (len(line), len(set(landed.values())), " ".join(x[:8] for x in line)))
acts = [l.split(" ", 3) for l in open(T + "/acts")]
backs = [a for a in acts if a[2] == "back"]
if len(backs) != 1: sys.exit("%d landings were handed back, not the one conflict: %s" % (len(backs), " | ".join(" ".join(a[1:]) for a in backs)))
_, seat, _, rest = backs[0]
row, kv = rest.split(" ", 1)
kv = dict(x.split("=", 1) for x in kv.split())
if row not in ("r01", "r02"): sys.exit("the row handed back is %s, not r01 or r02" % row)
if kv.get("files") != "shared.txt": sys.exit("%s was handed back on the files [%s], not shared.txt" % (row, kv.get("files")))
me = people[seat]
if kv.get("by") != me or kv.get("state") != "Taken" or kv.get("holder") != me:
    sys.exit("%s handed back does not stand with its seat %s by name: landing by %s, the task %s held by %s" % (row, seat, kv.get("by", "")[:12], kv.get("state"), kv.get("holder", "")[:12]))
took = [a for a in acts if a[2] == "took" and a[3].split()[0] == row]
if kv.get("try") != took[0][3].split()[1]: sys.exit("%s's try changed at the hand-back: %s, taken as %s" % (row, kv.get("try"), took[0][3].split()[1]))
hands = [a for a in acts if a[2] == "handed-in" and a[3].split()[0] == row]
if len(hands) != 2: sys.exit("%s was handed in %d times, not twice" % (row, len(hands)))
if out("%s/landing.%s" % (T, row))["head"] != hands[1][3].split()[1]: sys.exit("%s landed from a head that is not its second hand-in" % row)
other = "r02" if row == "r01" else "r01"
order = {c: i for i, c in enumerate(line)}
if order[landed[row]] < order[landed[other]]: sys.exit("%s landed before %s, whose landing made its conflict" % (row, other))
print("(2) green: 12 landings one after another on main, each on the head before it (13 commits in one line from %s to %s, no merge); the conflict of %s on shared.txt handed back to %s by name (the task Taken by it, its try unchanged) and landed at its second hand-in at %s, after %s" % (main0[:10], line[-1][:10], row, seat, landed[row][:10], other))
print("CONFLICT %s %s" % (row, seat))
PY
grep -v '^CONFLICT ' "$T/two"
read -r _ CROW CSEAT < <(grep '^CONFLICT ' "$T/two")

# (3) the views: one more changed after the run, then every read checked
( T=$TOP/views/final.changed; mkdir -p "$T"; SEAT_ONLY=1; KA=$FA/lead-rd; lane_views "$T/lines" changed "$T0" || { echo "$WHY" > "$T/why"; exit 1; } ) \
  || red "the view changed after the run: $(first "$T/views/final.changed/why")"
python3 -I - "$T" "$ROWS" > "$T/three" 2>&1 <<'PY' || red "$(tail -n 1 "$T/three")"
import glob, os, sys
T, rows = sys.argv[1], sys.argv[2].split()
seat_of = {}
for l in open(T + "/acts"):
    a = l.split()
    if a[2] == "took": seat_of[a[3]] = a[1]
reads, failed = [], []
for d in sorted(glob.glob(T + "/views/*.*")):
    n, v = os.path.basename(d).split(".", 1)
    if n == "final": continue
    if os.path.exists(d + "/why"): failed.append("%s %s: %s" % (n, v, open(d + "/why").read().strip()[:200])); continue
    if not os.path.exists(d + "/when"): continue
    s0, s1 = map(int, open(d + "/when").read().split())
    reads.append((s0, s1, v, [l.split() for l in open(d + "/lines")]))
if not reads: sys.exit("no read of a view during the run came back: %s" % (failed[0] if failed else "none was made"))
seen = {r: [] for r in rows}
for s0, s1, v, lines in reads:
    ids = [l[1] for l in lines] if v != "changed" else []
    for r in set(ids):
        if ids.count(r) > 1: sys.exit("a read of %s shows %s %d times" % (v, r, ids.count(r)))
    if v == "next":
        for l in lines: seen.setdefault(l[1], []).append((s0, s1, "open", None))
    elif v == "claims":
        for l in lines:
            seen.setdefault(l[1], []).append((s0, s1, l[2], l[4]))
            if seat_of.get(l[1]) and l[4] != seat_of[l[1]]: sys.exit("a read of claims shows %s held by %s; the seat that took it is %s" % (l[1], l[4], seat_of[l[1]]))
    else:
        claims = [l[1] for l in lines if l[0] == "claim"]
        for r in set(claims):
            if claims.count(r) > 1: sys.exit("a read of changed shows %d claims of %s" % (claims.count(r), r))
for r, obs in seen.items():
    for (a0, a1, st, by) in obs:
        if st == "open":
            later = [o for o in obs if o[2] != "open" and o[1] < a0]
            if later: sys.exit("%s was read open to take after a read that showed it %s by %s" % (r, later[0][2], later[0][3]))
fin = [l.split() for l in open(T + "/views/final.changed/lines")]
for r in rows:
    ev = sorted(l[0] for l in fin if l[1] == r)
    if ev != ["add", "claim", "landing"]: sys.exit("changed after the run shows for %s [%s], not one add, one claim and one landing" % (r, " ".join(ev)))
    who = [l[3] for l in fin if l[1] == r and l[0] == "claim"][0]
    if who != seat_of[r]: sys.exit("changed after the run shows %s claimed by %s, not %s" % (r, who, seat_of[r]))
kinds = {v: sum(1 for x in reads if x[2] == v) for v in ("next", "claims", "changed")}
print("(3) green: %d reads of the views during the run (next %d, claims %d, changed %d; %d read(s) that found no one moment said apart) never showed a row twice, in two states or held by two seats, nor open after it was read claimed; changed after the run: one add, one claim and one landing a row" % (len(reads), kinds["next"], kinds["claims"], kinds["changed"], len(failed)))
PY
cat "$T/three"

# (4) the lost races, by name
LOST=$(awk '$3 == "lost" { print $5 }' "$T/acts" | sort | uniq -c | awk '{ printf "%s%s x%s", (NR > 1 ? ", " : ""), $2, $1 }')
NLOST=$(grep -c ' lost ' "$T/acts")
echo "(4) green: wall time $WALL s from the seven seats' start to the last landing; $NLOST act(s) refused for a lost race${LOST:+: tasks.take refused $LOST}"
echo "seven seats: green: 12 of 12 rows landed by 7 seats working one table at once, each row taken by one seat and landed one after another on main; the conflict of $CROW reopened to $CSEAT by name and landed at its second hand-in; the views never showed a row in two states; wall time $WALL s; lost races refused $NLOST${LOST:+ ($LOST)}"
