#!/usr/bin/env bash
# handover_inside.sh: A BUILDER THAT ENDS MID-ROW HANDS ITS STATE TO THE NEXT SEAT THAT TAKES THE ROW, INSIDE THE VAULT (row
# m3-handover-to-next-seat; the house's rule since 23:07: at 300k of context a builder writes its state on the row and
# ends, and a fresh builder goes on). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no
# ssh), two builders attached as the lane attaches one (tools/m2/lane.sh: a place and a room each, a member at the
# table's place): seat A (b1) and seat B (b2). No unit, no lane or trial folder, no key printed. A table of one open row,
# m3-carry, is imported; a small git repository stands beside it (main, and the row's branch row/m3-carry in a worktree);
# the landing's push is acknowledged on this machine only (as tools/m2/team2_lander_disconnect.sh). The cases:
#   take      seat A takes the row (tasks.take): try 1, held by A;
#   commit    A commits once on the row's branch;
#   not-held  seat B, a builder that does not hold the row, cannot write a state on it: its tasks.report and its
#             tasks.give_back with a state are refused tasks.not_holder, and the row's try 1 carries no word of B's;
#   state     A writes its state on the row as it gives it back (tasks.give_back, its text: done, running, what to check
#             next, the files, and the line "branch: <branch> at <its newest commit>");
#   open      the row reads Open again, no holder; tasks.tries counts one try, given back with A's state word for word;
#             the table's export reads the row open, 1 attempt, its branch kept;
#   take2     seat B takes the row: try 2, held by B;
#   start     B's hook start (its own place and room, the table's place as --table) shows the row given to it, taken,
#             and under it A's state in full, every line, the branch and the branch's newest commit (git's) among them;
#   hand-in   B runs the row's check in the worktree (program.run), hands it in on the branch (program.hand_in), and
#             lands it (lane.sh's lane_land, as B): the landing records try 2 and no other; tasks.tries reads try 1
#             given back and try 2 done; the export reads the row landed with 2 attempts on its branch.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/handover_inside.sh [--keep]
# With no M1_PROGRAM it builds this tree's program first (cargo). One line a case, then the last line: "handover inside:
# green (...)" or "handover inside: red, <first unexpected answer>"; exit 0, 1, 2 (an argument other than --keep).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "handover inside: red, $1"; exit 1; }
build || red "$WHY"
# the landing's push goes nowhere: a git on the host's PATH that acknowledges a push on this machine
mkdir -p "$T/bin"; cat > "$T/bin/git" <<GIT
#!/bin/sh
if [ "\$1" = push ]; then echo ack >> '$T/acks'; exit 0; fi
exec /usr/bin/git "\$@"
GIT
chmod 700 "$T/bin/git"; export PATH="$T/bin:$PATH" GIT_ALLOW_PROTOCOL=file
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "seat A (b1) was not attached: $WHY"
lane_builder b2 || red "seat B (b2) was not attached: $WHY"
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
P1=$(person_of b1); P2=$(person_of b2)
[ -n "$P1" ] && [ -n "$P2" ] && [ "$P1" != "$P2" ] || red "the two seats have no persons of their own: ${P1:-none}, ${P2:-none}"
echo "seated: A ${P1:0:12} and B ${P2:0:12}, each at a place of its own with its room; the table at ${TABLE:0:12}"

# the table: one open row
python3 -I - "$T/table.sqlite" <<'PY' || red "the one-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", ("m3-carry", "build", 1.0, "7", "the row one seat begins and the next finishes", "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
TK=$(task_of m3-carry); [ -n "$TK" ] || red "the import recorded no task for m3-carry: $(first "$FA/imported")"
M2_TABLE_EXPORT=$T/export; mkdir -p "$M2_TABLE_EXPORT"

# the repository: main, and the row's branch in a worktree
BR=row/m3-carry; repo=$T/repo; wt=$T/wt
{ /usr/bin/git init -q -b main "$repo" && /usr/bin/git -C "$repo" config user.name fixture && /usr/bin/git -C "$repo" config user.email fixture@example.invalid \
  && /usr/bin/git -C "$repo" config commit.gpgsign false && /usr/bin/git -C "$repo" commit --allow-empty -qm base \
  && /usr/bin/git -C "$repo" worktree add -qb "$BR" "$wt" main; } > "$T/git.log" 2>&1 || red "the repository was not made: $(first "$T/git.log")"

b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$2" "$3" > "$T/$out" 2> "$T/$out.err"; }
o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
refused_as() { ! isdone "$1" && grep -qF -- "$2" "$T/$1" "$T/$1.err"; }
tries() { o "$1" tasks.tries "$TABLE" "{\"task\":\"$TK\"}" && isdone "$1"; }
# try_field <file> <number> <field>: of tasks.tries' answer, the try of that number: attempt, by, how (its end), text
try_field() { python3 -I -c '
import json, sys
v = json.load(open(sys.argv[1]))["output"]; t = next((t for t in v["tries"] if t["number"] == int(sys.argv[2])), None)
if t is None: sys.exit(0)
e = t.get("ended") or {}
print({"attempt": t["attempt"], "by": t["by"], "how": e.get("how") or "open", "text": e.get("text") or ""}[sys.argv[3]], end="")' "$@"; }
count_tries() { python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1]))["output"]["tries"]))' "$1"; }
# exported <field>: the row m3-carry of the newest export
exported() { python3 -I -c 'import json, sys; r = next(x for x in json.load(open(sys.argv[1])) if x["id"] == "m3-carry"); print(r.get(sys.argv[2]) if r.get(sys.argv[2]) is not None else "")' "$M2_TABLE_EXPORT/table.json" "$1"; }

# take: seat A takes the row
b b1 take1 tasks.take "$TABLE" "{\"task\":\"$TK\"}" && isdone take1 || red "A's take of m3-carry: $(first "$T/take1.err" "$T/take1")"
A1=$(jget "$T/take1" attempt); [ -n "$A1" ] || red "A's take answered no try: $(first "$T/take1")"
tries tries1 && [ "$(count_tries "$T/tries1")" = 1 ] && [ "$(try_field "$T/tries1" 1 attempt)" = "$A1" ] && [ "$(try_field "$T/tries1" 1 by)" = "$P1" ] \
  || red "after A's take, tasks.tries does not read one try, try 1 by A: $(first "$T/tries1.err" "$T/tries1")"
echo "take: green (A took m3-carry ${TK:0:12}: try 1 ${A1:0:12}, held by A)"

# commit: A commits once on the row's branch
{ echo "the first half, by seat A" > "$wt/carry.txt" && /usr/bin/git -C "$wt" add carry.txt && /usr/bin/git -C "$wt" commit -qm "m3-carry: the first half"; } > "$T/commit1.log" 2>&1 \
  || red "A's commit on $BR: $(first "$T/commit1.log")"
HEAD1=$(/usr/bin/git -C "$repo" rev-parse "$BR")
echo "commit: green (A committed once on $BR: ${HEAD1:0:12})"

# not-held: seat B, which does not hold the row, cannot write a state on it
b b2 report2 tasks.report "$TABLE" "{\"task\":\"$TK\",\"text\":\"done: nothing of mine\",\"blocked_on\":[]}"
refused_as report2 tasks.not_holder || red "B's tasks.report on the row A holds was not refused tasks.not_holder: $(first "$T/report2.err" "$T/report2")"
b b2 back2 tasks.give_back "$TABLE" "{\"task\":\"$TK\",\"text\":\"done: a state B does not hold\"}"
refused_as back2 tasks.not_holder || red "B's tasks.give_back with a state on the row A holds was not refused tasks.not_holder: $(first "$T/back2.err" "$T/back2")"
tries tries2 && [ "$(count_tries "$T/tries2")" = 1 ] && [ "$(try_field "$T/tries2" 1 how)" = open ] && [ -z "$(try_field "$T/tries2" 1 text)" ] \
  || red "after B's refused writes the row's try 1 is not open with no words: $(first "$T/tries2")"
echo "not-held: green (B's tasks.report and tasks.give_back on the row A holds refused tasks.not_holder; try 1 stands open, no word of B's on it)"

# state: A writes its state on the row as it gives it back
STATE="done: the first half of m3-carry, carry.txt written and committed
running: nothing (seat A ends here: its context reached 300k)
next: write the second half in carry.txt, run the row's done command, hand in on the branch
files: carry.txt
branch: $BR at $HEAD1"
args=$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "text": sys.argv[2], "attempt": sys.argv[3]}))' "$TK" "$STATE" "$A1")
b b1 back1 tasks.give_back "$TABLE" "$args" && isdone back1 || red "A's give-back with its state: $(first "$T/back1.err" "$T/back1")"
echo "state: green (A gave the row back with its state, $(printf '%s\n' "$STATE" | wc -l) lines: done, running, next, files, branch)"

# open: the row is open again, one try counted, its branch kept
o get1 tasks.get "$TABLE" "{\"task\":\"$TK\"}" || red "tasks.get after the give-back: $(first "$T/get1.err")"
[ "$(jget "$T/get1" state)" = Open ] || red "after A's give-back m3-carry does not read Open: $(first "$T/get1")"
python3 -I -c 'import json, sys; sys.exit(0 if json.load(open(sys.argv[1]))["output"]["holder"] is None else 1)' "$T/get1" || red "after A's give-back m3-carry still has a holder: $(first "$T/get1")"
tries tries3 || red "tasks.tries after the give-back: $(first "$T/tries3.err")"
[ "$(count_tries "$T/tries3")" = 1 ] && [ "$(try_field "$T/tries3" 1 how)" = GivenBack ] || red "after the give-back tasks.tries does not read one try, given back: $(first "$T/tries3")"
[ "$(try_field "$T/tries3" 1 text)" = "$STATE" ] || red "try 1's words are not A's state word for word: $(try_field "$T/tries3" 1 text | head -c 300)"
lane_export "$M2_TABLE_EXPORT" || red "the table's export after the give-back: $WHY"
[ "$(exported state)" = open ] && [ "$(exported attempts)" = 1 ] && [ "$(exported branch)" = "$BR" ] \
  || red "the export after the give-back reads m3-carry state=$(exported state) attempts=$(exported attempts) branch=[$(exported branch)], not open, 1, $BR"
echo "open: green (m3-carry reads Open with no holder; one try, given back with A's state word for word; the export: open, 1 attempt, branch $BR)"

# take2: seat B takes the row as try 2
b b2 take2 tasks.take "$TABLE" "{\"task\":\"$TK\"}" && isdone take2 || red "B's take of m3-carry after the give-back: $(first "$T/take2.err" "$T/take2")"
A2=$(jget "$T/take2" attempt); [ -n "$A2" ] && [ "$A2" != "$A1" ] || red "B's take answered no new try: $(first "$T/take2")"
tries tries4 && [ "$(count_tries "$T/tries4")" = 2 ] && [ "$(try_field "$T/tries4" 2 attempt)" = "$A2" ] && [ "$(try_field "$T/tries4" 2 by)" = "$P2" ] \
  && [ "$(try_field "$T/tries4" 2 how)" = open ] || red "after B's take, tasks.tries does not read try 2 by B, open: $(first "$T/tries4")"
echo "take2: green (B took m3-carry: try 2 ${A2:0:12}, held by B; two tries counted)"

# start: B's hook start shows A's state in full, with the branch and its newest commit
ONEIRON_REPLY_VIEW=whole as_builder b2 hook start --query "go on with the row I took" --place "$(rec b2 place)" --room "$(rec b2 room)" --table "$TABLE" > "$T/start.b2" 2> "$T/start.b2.err" \
  || red "B's hook start failed: $(first "$T/start.b2.err")"
grep -qF -- "- task $TK given to you by name at the table, taken: m3-carry" "$T/start.b2" || red "B's hook start does not show m3-carry taken: $(first "$T/start.b2" "$T/start.b2.err")"
grep -qF -- "the state its try 1 left (given back by $P1)" "$T/start.b2" || red "B's hook start does not name the state try 1 left, given back by A: $(first "$T/start.b2" "$T/start.b2.err")"
missing=""
while IFS= read -r line; do grep -qxF -- "  | $line" "$T/start.b2" || missing="$missing [$line]"; done <<< "$STATE"
[ -z "$missing" ] || red "B's hook start leaves out lines of A's state:$missing"
NEWEST=$(/usr/bin/git -C "$repo" rev-parse "$BR")
grep -qxF -- "  | branch: $BR at $NEWEST" "$T/start.b2" || red "B's hook start does not show the branch $BR at its newest commit $NEWEST"
grep -q '^\[PARTIAL\]\|^PARTIAL' "$T/start.b2" && red "B's hook start says its picture is partial: $(head -1 "$T/start.b2")"
echo "start: green (B's hook start shows m3-carry taken and A's state in full, $(printf '%s\n' "$STATE" | wc -l) of $(printf '%s\n' "$STATE" | wc -l) lines, the branch $BR at its newest commit ${NEWEST:0:12})"

# hand-in: B finishes on the branch, hands in, lands; the landing records try 2 and no other
{ echo "the second half, by seat B" >> "$wt/carry.txt" && /usr/bin/git -C "$wt" commit -qam "m3-carry: the second half"; } > "$T/commit2.log" 2>&1 || red "B's commit on $BR: $(first "$T/commit2.log")"
HEAD2=$(/usr/bin/git -C "$repo" rev-parse "$BR")
b b2 run2 program.run "$TABLE" "{\"work\":\"$TK\",\"worktree\":\"$wt\",\"command\":\"true\",\"expect\":\"\",\"env\":[]}" && isdone run2 || red "B's program.run of m3-carry: $(first "$T/run2.err" "$T/run2")"
for _ in $(seq 1 150); do b b2 read2 program.read "$TABLE" "\"$TK\"" && [ "$(jget "$T/read2" state)" = Ended ] && break; sleep 0.2; done
[ "$(jget "$T/read2" passed)" = true ] && [ "$(jget "$T/read2" commit)" = "$HEAD2" ] || red "B's run did not pass at $HEAD2: $(first "$T/read2")"
b b2 hand2 program.hand_in "$TABLE" "{\"work\":\"$TK\",\"repo\":\"$repo\",\"branch\":\"$BR\",\"head\":\"$HEAD2\"}" && [ "$(jget "$T/hand2" reads)" = handed-in ] \
  || red "B's hand-in of m3-carry: $(first "$T/hand2.err" "$T/hand2")"
lane_land b2 "$TK" main "$T/no-transport" '' || red "B's landing of m3-carry: $WHY"
b b2 landing2 program.landing "$TABLE" "\"$TK\"" || red "program.landing of m3-carry: $(first "$T/landing2.err")"
[ "$(jget "$T/landing2" reads)" = landed ] && [ "$(jget "$T/landing2" head)" = "$HEAD2" ] || red "m3-carry does not read landed at B's head: $(first "$T/landing2")"
[ "$(jget "$T/landing2" attempt)" = "$A2" ] || red "the landing records the try $(jget "$T/landing2" attempt), not try 2 $A2"
tries tries5 && [ "$(count_tries "$T/tries5")" = 2 ] && [ "$(try_field "$T/tries5" 1 how)" = GivenBack ] && [ "$(try_field "$T/tries5" 2 how)" = Done ] \
  || red "after the landing tasks.tries does not read try 1 given back and try 2 done: $(first "$T/tries5")"
[ "$(try_field "$T/tries5" 1 text)" = "$STATE" ] || red "after the landing try 1's words are not A's state"
[ "$(exported state)" = landed ] && [ "$(exported attempts)" = 2 ] && [ "$(exported branch)" = "$BR" ] \
  || red "the export after the landing reads m3-carry state=$(exported state) attempts=$(exported attempts) branch=[$(exported branch)], not landed, 2, $BR"
echo "hand-in: green (B handed in $BR at ${HEAD2:0:12} and landed it: the landing records try 2 ${A2:0:12} and no other; try 1 given back, try 2 done; the export: landed, 2 attempts, $BR)"

echo "handover inside: green (the state seat A left shown in full to seat B at its hook start, the branch kept, two tries counted, try 2 landed)"
