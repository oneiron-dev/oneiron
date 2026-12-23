#!/usr/bin/env bash
# stage2_short_run.sh: STAGE 2 RUNS FOR A SHORT TIME IN ONE VAULT AND PASSES A LIST WRITTEN BEFORE THE RUN (row
# m3-stage-2-short-run; the owner's line 0: pre-register the test, run it for a short time, check that it works as
# intended). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), a scratch
# repository and a scratch bare remote of its own (never a public remote), three builder seats s1, s2, s3 and the
# steering seat look attached as the lane attaches a builder (tools/m2/lane.sh), no model, no unit, no lane or trial
# folder, no key printed. It is built from the commands the landed m3 pieces give; no product code of its own. A seam
# the product lacks is a JOINT: a line 'JOINT <n>: <what the product lacks>' above the last line, and not counted.
# THE LIST, written before the run (the row's piece), one line a case:
#   (1) a table of six small rows with real done commands (k1 a cargo test of one small crate, offline) is taken into
#       the vault by the product's import (lane.sh import) and is the one table;
#   (2) three seats take rows at once: no row is taken twice, none is lost;
#   (3) each seat builds its row by program.run behind the fence, in a worktree through the git bridge (git.worktree),
#       and the receipt names the fence;
#   (4) each hand-in is landed from inside (program.land): the merged tree is tested, the Owner's scan runs before the
#       publish, and the scratch remote's head holds the commits;
#   (5) a row whose done command fails (f6: passes at its head, fails on the merged tree) is refused by the inside
#       landing and reads so at the table;
#   (6) a row whose merge conflicts (c4 and c5 both change shared.txt) is reopened (given back), handed over to a
#       second seat and lands;
#   (7) a seat's question on its row (tasks.ask) is answered by the steer inside (look's tasks.steer Answer), and that
#       seat's next hook start shows the answer;
#   (8) the host is stopped and started in the middle, as the upgrade at every green head does (no seat's call in
#       flight), and every claim, hand-in and open turn still stands;
#   (9) the table is written back out by the way-back command (lane.sh export) and equals the vault's, row for row.
# The core, 1 to 4 and 9, must run and pass. It also prints, as measured numbers with no limit set on them: the run's
# minutes and the median seconds of a seat's hook start.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/stage2_short_run.sh [--keep]
# With no M1_PROGRAM it builds this tree's program first (cargo). The last line: "stage 2 short run: green: <n> of 9
# (...); minutes <m>; median hook start <s> s" or "stage 2 short run: red: <the first unexpected answer>"; exit 0
# (green), 1 (red), 2 (an argument other than --keep: this usage).
# M3 piece: 6
set -uo pipefail
STARTED=$(date +%s)
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "stage 2 short run: red: $1"; exit 1; }
export GIT_ALLOW_PROTOCOL=file
SEATS="s1 s2 s3"; ROWS="c4 c5 f6 k1 r2 r3"
PIDS=""
cleanup() { local p; for p in $PIDS; do kill "$p" 2>/dev/null; done; for p in $PIDS; do wait "$p" 2>/dev/null; done; m1_cleanup; }
trap cleanup EXIT
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_pack git && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
TOP=$T
for s in $SEATS look; do lane_builder "$s" || red "$s was not attached: $WHY"; done
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
js() { python3 -I -c 'import json, sys; it = iter(sys.argv[1:]); print(json.dumps({k: json.loads(v) for k, v in zip(it, it)}))' "$@"; }
q() { python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1]))' "$1"; }
pairs() { python3 -I -c 'import json, sys; print(json.dumps([a.split("=", 1) for a in sys.argv[1:]]))' "$@"; }
PL=$(person_of look)
for s in $SEATS look; do echo "$s $(person_of "$s")" >> "$T/people"; done
echo "seated: s1, s2, s3 and the steering seat look, each at a place of its own; the table at ${TABLE:0:12}"

# THE GRANTS: the git bridge's verbs to each builder; the steering (tasks.dispatch at the table's place) to look
ask "pack.list_verbs on A" "$T/verbs" oa call pack.list_verbs null || red "$WHY"
powers=$(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); verbs = d["output"] if isinstance(d, dict) and "output" in d else d
by = {v["name"]: v["power"] for v in verbs if isinstance(v, dict) and "name" in v and "power" in v}
print(json.dumps(sorted({by[n] for n in ["git.worktree", "git.worktree.read"]}), separators=(",", ":")))' "$T/verbs" 2> "$T/verbs.err") \
  || red "pack.list_verbs on A does not give git.worktree and git.worktree.read: $(first "$T/verbs.err" "$T/verbs")"
give='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":@POWERS@,"reach":"Vault","kind":"Ordinary","line_maxima":{},"widens":null}'
for s in $SEATS; do ask "grant.give of $powers to $s" "$T/give.$s" oa call grant.give "$(fill "$give" PERSON "$(person_of "$s")" POWERS "$powers")" || red "$WHY"; done
GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":["tasks.dispatch"],"reach":{"At":@PLACE@},"kind":"Ordinary","line_maxima":{},"widens":null}'
oa call grant.give "$(fill "$GIVE" PERSON "$PL" PLACE "$TABLE")" > "$T/grant" 2> "$T/grant.err"
[ "$(jget "$T/grant" answer)" = done ] || red "the Owner's grant.give of tasks.dispatch to look: $(first "$T/grant.err" "$T/grant")"

# THE FENCE'S SET: the Owner admits what a real row's done command runs with (as tools/m3/fenced_real_row.sh)
S=$T/scratch; mkdir -p "$S/target" "$S/tmp"
TC=$(cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH rustc --print sysroot 2> "$T/tc.err") && [ -x "$TC/bin/cargo" ] || red "this tree's toolchain was not found: $(first "$T/tc.err")"
CH=${CARGO_HOME:-$HOME/.cargo}
ADMIT="read:$CH read:$(dirname "$TC") read:$(dirname "$PA") write:$S/target tmp:$S/tmp sockets:local"
oa call setting.set "$(js key '"program.run.admit"' place '"Vault"' value "{\"Text\":$(q "$ADMIT")}")" > "$T/admit" 2> "$T/admit.err"
[ "$(jget "$T/admit" answer)" = done ] || red "the Owner's setting.set of program.run.admit: $(first "$T/admit.err" "$T/admit")"
ENV=$(pairs "PATH=$TC/bin:/usr/bin:/bin" "LD_LIBRARY_PATH=$TC/lib" "HOME=/tmp" "TMPDIR=/tmp" "CARGO_HOME=$CH" "CARGO_TARGET_DIR=$S/target" CARGO_BUILD_JOBS=4 CARGO_TERM_COLOR=never)
# THE OWNER'S SCAN before every publish (program.land.scan), as tools/m3/landing_parity.sh sets it
SCAN='git diff --name-only "$2" | while IFS= read -r f; do [ -f "$f" ] && grep -nHE "fake_[a-z]+_[A-Z]{12}[0-9]{12}" -- "$f"; done | grep . && exit 1; echo "the stage-2 scan: 0 hits in $(git diff --name-only "$2" | wc -l) file(s)"'
oa call setting.set "$(js key '"program.land.scan"' place '"Vault"' value "{\"Text\":$(q "$SCAN")}")" > "$T/scanset" 2> "$T/scanset.err"
[ "$(jget "$T/scanset" answer)" = done ] || red "the Owner's setting.set of program.land.scan: $(first "$T/scanset.err" "$T/scanset")"

# THE REPOSITORY: one test on main, shared.txt, rows/, and one small crate (tiny/, no dependency, its lock committed)
repo=$T/repo; remote=$T/remote.git
(
  git init -q --bare "$remote" && git init -q -b main "$repo" && cd "$repo" && git config user.name owner \
    && git config user.email owner@example.invalid && git config commit.gpgsign false && mkdir rows tiny tiny/src \
    && printf '%s\n' '#!/bin/sh' '# the one test: each row file says its row is done; shared.txt holds no conflict' \
      'for f in rows/*.txt; do [ -e "$f" ] || continue; read -r l < "$f"; [ "$l" = "done: $(basename "$f" .txt)" ] || { echo "test: failed, $f says: $l"; exit 1; }; done' \
      'grep -qE "^(<<<<<<<|=======|>>>>>>>)" shared.txt && { echo "test: failed, shared.txt holds a conflict"; exit 1; }' \
      'echo "test: ok"' > test.sh \
    && printf 'shared: main\n' > shared.txt && printf 'the rows of stage2_short_run.sh\n' > rows/README \
    && printf '[package]\nname = "tiny"\nversion = "0.1.0"\nedition = "2021"\n' > tiny/Cargo.toml \
    && printf 'pub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {\n        assert_eq!(super::add(2, 3), 5);\n    }\n}\n' > tiny/src/lib.rs \
    && ( cd tiny && PATH=$TC/bin:$PATH CARGO_HOME=$CH cargo generate-lockfile --offline ) \
    && git add -A && git commit -qm "the first commit: one test and one small crate" && git push -q "$remote" main
) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"
MAIN0=$(git -C "$repo" rev-parse main)

# (1) THE TABLE: six rows, real done commands, imported by the product's import
KCMD='cd tiny && cargo test --offline --lib > /tmp/k1-cargo.log 2>&1; rc=$?; grep "^test result" /tmp/k1-cargo.log | tail -1 | sed "s/; finished in .*//"; exit $rc'
KEXP='test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'
FCMD='sh rows/f6.sh'
python3 -I - "$T/table.sqlite" "$KCMD" "$KEXP" "$FCMD" <<'PY' || red "the six-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1]); kcmd, kexp, fcmd = sys.argv[2:5]
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
rows = [("c4", "rows/c4.txt says c4 is done; shared.txt names c4", "sh test.sh", "test: ok"),
        ("c5", "rows/c5.txt says c5 is done; shared.txt names c5", "sh test.sh", "test: ok"),
        ("f6", "rows/f6.txt says f6 is done; rows/ holds what it held at the row's cut", fcmd, "test: ok"),
        ("k1", "rows/k1.txt says k1 is done; the small crate's tests pass, offline", kcmd, kexp),
        ("r2", "rows/r2.txt says r2 is done", "sh test.sh", "test: ok"),
        ("r3", "rows/r3.txt says r3 is done", "sh test.sh", "test: ok")]
for n, (rid, piece, cmd, exp) in enumerate(rows, 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(n), "7", piece, cmd, exp, "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import s1 "$T/rows.json" || red "(1) the import: $WHY"
: > "$T/tasks"
for r in $ROWS; do t=$(task_of "$r"); [ -n "$t" ] || red "(1) the import recorded no task for $r"; echo "$r $t" >> "$T/tasks"; done
oa call tasks.list --place "$TABLE" '{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":false}' > "$T/all" 2> "$T/all.err" \
  || red "(1) tasks.list at the table: $(first "$T/all.err")"
python3 -I - "$T/all" "$T/tasks" > "$T/one" 2>&1 <<'PY' || red "(1) $(tail -n 1 "$T/one")"
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
have = sorted(t["task"] for (_, t) in d["tasks"]); want = sorted(l.split()[1] for l in open(sys.argv[2]))
if have != want: sys.exit("the table's place holds %d live tasks, not the six imported: %s" % (len(have), " ".join(x[:8] for x in have)))
print("(1) green: six rows with real done commands (k1 a cargo test of the small crate tiny, offline; f6 a check of its own) imported by lane.sh import; the table's place holds them and no other")
PY
cat "$T/one"; GREEN=1; SAID="1"

# ---- THE SEAT: a stand-in builder (a shell loop, no model); every call with its own key at the seats' side
row_of() { awk -v t="$1" '$2 == t { print $1 }' "$TOP/tasks"; }
task_of_row() { awk -v r="$1" '$1 == r { print $2 }' "$TOP/tasks"; }
cmd_of() { case "$1:$2" in k1:done_cmd) echo "$KCMD" ;; k1:done_expect) echo "$KEXP" ;; f6:done_cmd) echo "$FCMD" ;; *:done_cmd) echo "sh test.sh" ;; *) echo "test: ok" ;; esac; }
word_of() { jget "$1.err" word || jget "$1" word || grep -ohE '(tasks|program|gate|scope)\.[a-z_]+' "$1.err" "$1" 2>/dev/null | grep -vxE 'tasks\.(take|list)' | head -1; }
gitr() { local i; for i in 1 2 3 4 5; do git "$@" && return 0; sleep ".$((RANDOM % 9 + 1))"; done; return 1; }
settled() { grep -cE ' (landed|refused) ' "$TOP/acts"; }
# park <seat> <how>: at a point with no call in flight, the seat waits while the host is restarted
park() { [ -e "$TOP/pause" ] || return 0; echo "$2" > "$TOP/parked.$1"; while [ -e "$TOP/pause" ]; do sleep .2; done; rm -f "$TOP/parked.$1"; }
seat() {
  local s=$1 ids t took rid wt head word i reads c base cont cmd expect sess asked=""
  trap - EXIT
  T=$TOP/seat.$s; mkdir -p "$T"; cd "$T" || exit 1
  : > "$T/gave"
  act() { echo "$(date +%s%3N) $s $*" >> "$TOP/acts"; }
  fail() { act "error $*"; exit 1; }
  call() { local out=$1; shift; as_builder "$s" call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
  isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
  hstart() {  # the turn's hook start, timed; $1 the session, $2 the file
    local t0 t1
    t0=$(date +%s%3N)
    ONEIRON_REPLY_VIEW=whole as_builder "$s" hook start --session "$1" --query "go on with my row of the table" --place "$(rec "$s" place)" --room "$(rec "$s" room)" --table "$TABLE" > "$T/$2" 2> "$T/$2.err" \
      || fail "hook start: $(first "$T/$2.err")"
    t1=$(date +%s%3N); echo "$s $((t1 - t0))" >> "$TOP/hooks"
  }
  hend() {
    printf 'asked: go on with my row of the table\ndone and said: %s\n' "$2" \
      | as_builder "$s" hook end --session "$1" --place "$(rec "$s" place)" --room "$(rec "$s" room)" > "$T/end" 2> "$T/end.err"
  }
  run() {  # run <task> <row> <head> <worktree>: the done command through the door, read until it ended
    cmd=$(cmd_of "$2" done_cmd); expect=$(cmd_of "$2" done_expect)
    call run program.run "$(js work "$(q "$1")" worktree "$(q "$4")" command "$(q "$cmd")" expect "$(q "$expect")" env "$ENV")" && isdone run \
      || fail "$2: program.run: $(first "$T/run.err" "$T/run")"
    for i in $(seq 1 600); do call read program.read "$(q "$1")" && [ "$(jget "$T/read" state)" = Ended ] && break; sleep .5; done
    [ "$(jget "$T/read" passed)" = true ] && [ "$(jget "$T/read" commit)" = "$3" ] \
      || fail "$2: the run did not pass at ${3:0:10}: $(first "$T/read")"
    act "ran $2 $3 $(jget "$T/read" fence)"
  }
  land() {  # land <task> <row> <head> <branch>: hand in, ask for the landing, read it until it ended
    call hand program.hand_in "$(js work "$(q "$1")" repo "$(q "$repo")" branch "$(q "$4")" head "$(q "$3")")" && [ "$(jget "$T/hand" reads)" = handed-in ] \
      || fail "$2: program.hand_in: $(first "$T/hand.err" "$T/hand")"
    act "handed-in $2 $3"
    call land program.land "$(js work "$(q "$1")" target '"main"' remote "$(q "$remote")" private '""')" && isdone land \
      || fail "$2: program.land: $(first "$T/land.err" "$T/land")"
    reads=""
    for i in $(seq 1 600); do
      call landing program.landing "$(q "$1")" && reads=$(jget "$T/landing" reads)
      [ -n "$reads" ] && [ "$reads" != landing ] && break; sleep .5
    done
    cp "$T/landing" "$TOP/landing.$2.$(date +%s%3N)"
  }
  worktree() {  # worktree <branch> <folder> <base>: through the git bridge, read until Made
    local st=""
    as_builder "$s" call git.worktree "$(js repository "$(q "$repo")" branch "$(q "$1")" worktree "$(q "$2")" base "$(q "$3")")" > "$T/wt.out" 2> "$T/wt.err" \
      || fail "git.worktree of $1: $(first "$T/wt.err" "$T/wt.out")"
    for i in $(seq 1 180); do
      as_builder "$s" call git.worktree.read "$(q "$2")" > "$T/wtr" 2> "$T/wtr.err"
      st=$(jget "$T/wtr" state); [ -n "$st" ] && [ "$st" != Making ] && break; sleep .5
    done
    [ "$st" = Made ] || fail "the worktree of $1 does not read Made: $(first "$T/wtr.err" "$T/wtr")"
    act "worktree $1 $(jget "$T/wtr" commit)"
  }
  commit() { gitr -C "$1" add -A > "$T/git.log" 2>&1 && gitr -C "$1" -c commit.gpgsign=false -c user.name="$s" -c user.email="$s@example.invalid" commit -qm "$2" > "$T/git.log" 2>&1; }
  local deadline=$(( $(date +%s) + 1200 ))
  while [ "$(settled)" -lt 6 ]; do
    [ "$(date +%s)" -lt "$deadline" ] || fail "the table did not settle in 1200 s"
    call next tasks.list '{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":true}' \
      || fail "tasks.list ready_only: $(first "$T/next.err" "$T/next")"
    ids=$(python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); print(" ".join(t["task"] for (_, t) in d["tasks"]))' "$T/next") \
      || fail "tasks.list ready_only answered no list: $(first "$T/next")"
    took=""
    for t in $ids; do
      grep -qxF "$t" "$T/gave" && continue
      if call take tasks.take "{\"task\":\"$t\"}" && isdone take; then took=$t; break; fi
      word=$(word_of "$T/take"); act "lost $(row_of "$t") ${word:-unnamed}"
    done
    [ -n "$took" ] || { park "$s" idle; sleep 1; continue; }
    rid=$(row_of "$took")
    call got tasks.get "{\"task\":\"$took\"}" || fail "$rid: tasks.get after the take: $(first "$T/got.err")"
    act "took $rid $(jget "$T/got" attempt)"
    sess="$s-$rid-$(date +%s%3N)"
    hstart "$sess" "start.$rid"
    if [ -s "$T/asked" ] && grep -qF -- "- your question $(cat "$T/asked") " "$T/start.$rid"; then act "shown $(cat "$T/asked")"; : > "$T/asked"; fi
    park "$s" "held $rid $sess"
    # (7) the seat that takes r2 asks about it first and waits for the steer's answer
    if [ "$rid" = r2 ]; then
      owner=$(jget "$T/got" owner)
      call ask tasks.ask "$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "spec": {"what": "r2: may the row file say more than its done line?", "options": [{"id": "answered", "then": "go on as the answer says"}], "rec": None, "who": [sys.argv[2]], "need": 0, "decide": "First", "until": None, "default": "Proceed", "consult": False}}))' "$took" "$owner")" \
        && isdone ask || fail "r2: tasks.ask: $(first "$T/ask.err" "$T/ask")"
      asked=$(python3 -I -c 'import json, sys; o = json.load(open(sys.argv[1]))["output"]; print(o["asked"]["ask"] if "asked" in o else o["ask"])' "$T/ask")
      act "asked r2 $asked"
      for i in $(seq 1 240); do
        call mine tasks.questions "{\"asker\":\"$(person_of "$s")\",\"open_only\":false}"
        python3 -I -c 'import json, sys; o = json.load(open(sys.argv[1]))["output"]; sys.exit(0 if any(x["ask"] == sys.argv[2] and x["state"] == "Settled" for x in o["questions"]) else 1)' "$T/mine" "$asked" 2>/dev/null && break
        sleep .5
      done
      act "answered $asked"; echo "$asked" > "$T/asked"
      # the seat's turn ends, and its next hook start shows the answer
      hend "$sess" "asked a question on r2; the answer came" || act "turn-lost $rid $(first "$T/end.err" | tr ' ' '_')"
      sess="$s-$rid-$(date +%s%3N)"
      hstart "$sess" "start.$rid.answered"
      grep -qF -- "- your question $asked " "$T/start.$rid.answered" && { act "shown $asked"; : > "$T/asked"; }
    fi
    wt=$TOP/wt-$rid-$s
    if [ -n "$(git -C "$repo" branch --list "row/$rid")" ]; then
      # (6) the row was handed over: a branch of the seat's own on the first seat's branch; main merged and mended
      worktree "row/$rid-$s" "$wt" "row/$rid"; branch="row/$rid-$s"; cont=1
      git -C "$wt" -c commit.gpgsign=false -c user.name="$s" -c user.email="$s@example.invalid" merge -q main > "$T/git.log" 2>&1
      printf 'shared: %s\n' "$(git -C "$wt" show main:shared.txt | sed 's/^shared: //') $rid" > "$wt/shared.txt"
      commit "$wt" "the row $rid: main merged, by $s" || fail "$rid: the mend's commit: $(first "$T/git.log")"
    else
      worktree "row/$rid" "$wt" main; branch="row/$rid"; cont=""
      printf 'done: %s\n' "$rid" > "$wt/rows/$rid.txt"
      case "$rid" in
        c4|c5) printf 'shared: %s\n' "$rid" > "$wt/shared.txt" ;;
        f6) n=$(ls "$wt"/rows/*.txt | wc -l)
            printf '%s\n' '#!/bin/sh' "# f6's check: rows/ holds the $n row file(s) it held at the row's cut" \
              "[ \"\$(ls rows/*.txt | wc -l)\" = $n ] || { echo \"test: failed, rows/ holds \$(ls rows/*.txt | wc -l) row files, not $n\"; exit 1; }" 'sh test.sh' > "$wt/rows/f6.sh" ;;
      esac
      commit "$wt" "the row $rid" || fail "$rid: the commit: $(first "$T/git.log")"
    fi
    head=$(git -C "$wt" rev-parse HEAD); act "cut $rid $branch $head"
    run "$took" "$rid" "$head" "$wt"
    if [ "$rid" = f6 ]; then  # it lands after another row has landed: its merged tree then holds a row file more
      for i in $(seq 1 1200); do [ "$(git --git-dir="$remote" rev-parse main)" != "$MAIN0" ] && break; sleep .5; done
    fi
    land "$took" "$rid" "$head" "$branch"
    if [ "$reads" = "handed back" ] && [ "$rid" = f6 ]; then
      act "refused $rid $(jget "$T/landing" why | tr ' ' '_' | cut -c1-200)"
      hend "$sess" "f6 refused by the landing" || act "turn-lost $rid $(first "$T/end.err" | tr ' ' '_')"
      continue
    fi
    if [ "$reads" = "handed back" ] && [ -z "$cont" ]; then
      act "back $rid files=$(jget "$T/landing" files | tr -d '[]" ')"
      call give tasks.give_back "$(js task "$(q "$took")" text "$(q "handed back by the landing: a conflict on shared.txt; the branch $branch holds my work; the next seat merges main")")" && isdone give \
        || fail "$rid: tasks.give_back: $(first "$T/give.err" "$T/give")"
      echo "$took" >> "$T/gave"; act "gave $rid"
      hend "$sess" "$rid given back after a conflict" || act "turn-lost $rid $(first "$T/end.err" | tr ' ' '_')"
      continue
    fi
    [ "$reads" = landed ] || fail "$rid: the landing reads ${reads:-nothing}: $(first "$T/landing")"
    c=$(jget "$T/landing" commit)
    call finish tasks.finish "$(js task "$(q "$took")" attempt null result "$(q "landed at $c")" behind null judged null)" && isdone finish \
      || fail "$rid: tasks.finish: $(first "$T/finish.err" "$T/finish")"
    act "landed $rid $c"
    hend "$sess" "$rid landed at $c" && act "turn-kept $rid $sess" || act "turn-lost $rid $(first "$T/end.err" | tr ' ' '_')"
  done
  act "ended"
}

# ---- THE STEER: look reads the open questions at the table and answers each (tasks.steer Answer)
steer() {
  local qs a
  trap - EXIT
  T=$TOP/look; mkdir -p "$T"; cd "$T" || exit 1
  while [ ! -e "$TOP/seats.ended" ]; do
    as_builder look call tasks.questions --place "$TABLE" '{"asker":null,"open_only":true}' > "$T/open" 2> "$T/open.err"
    qs=$(python3 -I -c 'import json, sys; print(" ".join(x["ask"] for x in json.load(open(sys.argv[1]))["output"]["questions"]))' "$T/open" 2>/dev/null)
    for a in $qs; do
      as_builder look call tasks.steer --place "$TABLE" "$(python3 -I -c 'import json, sys; print(json.dumps({"Answer": {"ask": sys.argv[1], "text": "Answer from the steer: one done line only; say more in the hand-in."}}))' "$a")" > "$T/answer" 2> "$T/answer.err" \
        && echo "$(date +%s%3N) look answered $a" >> "$TOP/acts"
    done
    sleep 1
  done
}

: > "$T/acts"; : > "$T/hooks"
START=$(date +%s%3N)
steer & LPID=$!; PIDS="$PIDS $LPID"
SPIDS=""
for s in $SEATS; do seat "$s" & SPIDS="$SPIDS $!"; done
PIDS="$PIDS $SPIDS"

# (8) THE RESTART in the middle: once a row has landed, every seat parks (no call in flight; a parked seat holds its
# claim and its open turn), the claims, hand-ins and landings are read, the host is stopped and started, and read again
snap() {  # snap <file>: every row's state, holder, try and landing as the Owner reads them
  local r t
  : > "$1"
  for r in $ROWS; do
    t=$(task_of_row "$r")
    oa call tasks.get --place "$TABLE" "{\"task\":\"$t\"}" > "$T/snap.get" 2>/dev/null
    oa call program.landing --place "$TABLE" "\"$t\"" > "$T/snap.landing" 2>/dev/null
    echo "$r $(jget "$T/snap.get" state) $(jget "$T/snap.get" holder) $(jget "$T/snap.get" attempt) $(jget "$T/snap.landing" reads | tr ' ' '_') $(jget "$T/snap.landing" head)" >> "$1"
  done
}
RESTART=""
for i in $(seq 1 2400); do [ "$(grep -c ' landed ' "$T/acts")" -ge 1 ] && break; alive=0; for p in $SPIDS; do kill -0 "$p" 2>/dev/null && alive=1; done; [ "$alive" = 1 ] || break; sleep .5; done
if [ "$(grep -c ' landed ' "$T/acts")" -ge 1 ]; then
  touch "$T/pause"
  for i in $(seq 1 2400); do
    n=0; for s in $SEATS; do [ -e "$T/parked.$s" ] && n=$((n + 1)); done
    e=$(grep -c ' ended$' "$T/acts"); [ $((n + e)) -ge 3 ] && break; sleep .5
  done
  cat "$T"/parked.* > "$T/parked" 2>/dev/null
  snap "$T/before"
  stop_a; m1_start_a "${A_FLAGS[@]}" > "$T/restart.log" 2>&1 && RESTART=done || RESTART="the host did not start again: $WHY"
  snap "$T/after"
  rm -f "$T/pause"
fi
bad=0; for p in $SPIDS; do wait "$p" || bad=$((bad + 1)); done
END=$(date +%s%3N)
touch "$T/seats.ended"; wait "$LPID"
WALL=$(( (END - START + 500) / 1000 ))
grep ' error ' "$T/acts" > /dev/null && red "a seat stopped: $(grep -m1 ' error ' "$T/acts" | cut -d' ' -f2-)"
[ "$bad" = 0 ] || red "$bad seat(s) ended with no error said: $(tail -n 3 "$T/acts" | tr '\n' '|')"
echo "run: the three seats ended in $WALL s ($(grep -c ' took ' "$T/acts") takes, $(grep -c ' lost ' "$T/acts") lost races, $(grep -c ' landed ' "$T/acts") landings)"

for r in $ROWS; do
  t=$(task_of_row "$r")
  oa call tasks.tries --place "$TABLE" "{\"task\":\"$t\"}" > "$T/tries.$r" 2> "$T/tries.$r.err" || red "tasks.tries of $r: $(first "$T/tries.$r.err")"
  oa call tasks.get --place "$TABLE" "{\"task\":\"$t\"}" > "$T/get.$r" 2> "$T/get.$r.err" || red "tasks.get of $r: $(first "$T/get.$r.err")"
  oa call program.landing --place "$TABLE" "\"$t\"" > "$T/landing.$r" 2> "$T/landing.$r.err" || red "program.landing of $r: $(first "$T/landing.$r.err" "$T/landing.$r")"
done
git --git-dir="$remote" rev-list --reverse --parents main > "$T/chain" || red "the remote's main does not read"
# (9) the way back: the one command with look's two inputs, then the vault's table read row for row
( cd "$T" && env -i PATH="$PATH" HOME="$HOME" ONEIRON_AS="$FA/lead-look" ONEIRON_DOOR="$SEAT_A" P="$PA" TABLE="$TABLE" M2_TABLE_EXPORT="$T/out" bash "$m2/lane.sh" export ) > "$T/wayout" 2>&1; echo $? > "$T/wayout.rc"

python3 -I - "$T" "$ROWS" "$MAIN0" "$ADMIT" "$RESTART" > "$T/judge" 2>&1 <<'PY'
import glob, json, statistics, sys
T, rows, main0, admit, restart = sys.argv[1], sys.argv[2].split(), sys.argv[3], sys.argv[4], sys.argv[5]
FENCE = "host.fence.linux_landlock_run"
def out(f):
    d = json.load(open(f)); return d.get("output", d) if isinstance(d, dict) else d
people = dict(l.split() for l in open(T + "/people")); seat_of = {v: k for k, v in people.items()}
acts = [l.rstrip("\n").split(" ", 3) for l in open(T + "/acts")]
def A(kind): return [a for a in acts if len(a) > 2 and a[2] == kind]
tries = {r: out("%s/tries.%s" % (T, r)).get("tries") or [] for r in rows}
get = {r: out("%s/get.%s" % (T, r)) for r in rows}
landing = {r: out("%s/landing.%s" % (T, r)) for r in rows}
res = {}
def say(n, ok, line): res[n] = ok; print("(%d) %s: %s" % (n, "green" if ok else "red", line))
# (6) first: which row was handed over, to whom
backs = A("back"); gave = A("gave")
over = None
if len(backs) == 1 and len(gave) == 1:
    row = backs[0][3].split()[0]; first_seat = backs[0][1]
    tk = [a for a in A("took") if a[3].split()[0] == row]
    tr = tries[row]
    second = [a[1] for a in tk if a[1] != first_seat]
    ok = (row in ("c4", "c5") and "files=shared.txt" in backs[0][3] and len(tk) == 2 and len(second) == 1 and len(tr) == 2
          and (tr[0].get("ended") or {}).get("how") == "GivenBack" and tr[1].get("by") == people[second[0]] and get[row].get("state") == "Done" and landing[row].get("reads") == "landed")
    over = (row, first_seat, second[0] if second else None)
    say(6, ok, "the conflict of %s on shared.txt handed back to %s, given back (try 1 ended %s), taken by %s (try 2), main merged on its own branch, landed at %s" % (
        row, first_seat, (tr[0].get("ended") or {}).get("how") if tr else None, second[0] if second else "no second seat", str(landing[row].get("commit"))[:10]))
else:
    say(6, False, "%d hand-back(s) and %d give-back(s), not the one conflict handed over" % (len(backs), len(gave)))
# (2) no row taken twice, none lost
bad = []
for r in rows:
    by = [a[1] for a in A("took") if a[3].split()[0] == r]
    want = 2 if over and r == over[0] else 1
    if len(by) != want or len(tries[r]) != want: bad.append("%s taken %d time(s), %d tries" % (r, len(by), len(tries[r])))
    elif any(t.get("by") != people[b] for t, b in zip(tries[r], by)): bad.append("%s's tries are not by the seats that took it" % r)
    if want == 2 and len(set(by)) != 2: bad.append("%s taken twice by one seat" % r)
settled = {a[3].split()[0] for a in A("landed") + A("refused")}
lost = [r for r in rows if r not in settled]
if lost: bad.append("lost: " + " ".join(lost))
seats = sorted({a[1] for a in A("took")})
t0 = sorted(int(a[0]) for a in A("took"))[:3]
say(2, not bad, "; ".join(bad) if bad else "%d takes by %s, every row taken once (the handed-over row by a second seat), none lost; %d take(s) lost a race, refused by name; the first three takes within %.1f s" % (
    len(A("took")), " ".join(seats), len(A("lost")), (t0[-1] - t0[0]) / 1000 if t0 else 0))
# (3) every run behind the fence, in a worktree through the git bridge
ran = A("ran"); wts = A("worktree")
bad = [a[3] for a in ran if a[3].split()[-1] != FENCE]
if len(wts) < 6 or len(ran) < 6: bad.append("%d worktrees and %d runs for 6 rows" % (len(wts), len(ran)))
say(3, not bad, "; ".join(bad) if bad else "%d worktrees made by git.worktree, %d runs by program.run, every receipt naming %s and passing at its head (k1's cargo test of tiny among them, offline)" % (len(wts), len(ran), FENCE))
# (4) the landings from inside
chain = [l.split() for l in open(T + "/chain")]
landed = {r: landing[r].get("commit") for r in rows if landing[r].get("reads") == "landed"}
line = [c[0] for c in chain[1:]]
bad = []
if chain[0] != [main0]: bad.append("the remote's main does not begin at the first commit")
if sorted(line) != sorted(landed.values()): bad.append("the remote's main holds %d commits after the first, the landings %d" % (len(line), len(landed)))
for r, c in landed.items():
    s = landing[r].get("scan") or ""
    if "passed on the merged tree" not in s or "scan: the stage-2 scan: 0 hits" not in s: bad.append("%s's record: %s" % (r, s[:200]))
    if get[r].get("state") != "Done": bad.append("%s landed but reads %s" % (r, get[r].get("state")))
if len(landed) < 5: bad.append("%d rows landed, not 5" % len(landed))
say(4, not bad, "; ".join(bad) if bad else "%d hand-ins landed by program.land, each record holding the done command passed on the merged tree (behind the fence) and the Owner's scan before the publish; the scratch remote's main holds the %d commits in one line, %s to %s" % (
    len(landed), len(line), main0[:10], line[-1][:10] if line else "-"))
# (5) the refused row
f = landing["f6"]; why = f.get("why") or ""
ok = f.get("reads") == "handed back" and "fails the done command" in why and get["f6"].get("state") == "Taken" and not landed.get("f6") and len(A("refused")) == 1
say(5, ok, "f6, passed at its head, refused by the inside landing: %s; it reads %s by %s at the table, nothing published" % (why[:160], get["f6"].get("state"), seat_of.get(get["f6"].get("holder"), "?")))
# (7) the question
asked = A("asked"); shown = A("shown"); ans = [a for a in A("answered") if a[1] == "look"]
ok = len(asked) == 1 and len(ans) >= 1 and len(shown) == 1 and shown[0][1] == asked[0][1] and shown[0][3] == asked[0][3].split()[1]
say(7, ok, "%s asked on r2 (ask %s), look answered by tasks.steer, and %s's next hook start showed the answer" % (asked[0][1] if asked else "no seat", asked[0][3].split()[1][:12] if asked else "-", shown[0][1] if shown else "no seat's"))
# (8) the restart
try:
    before = open(T + "/before").read(); after = open(T + "/after").read(); parked = open(T + "/parked").read().split("\n")
except OSError:
    before = after = None; parked = []
held = [p.split() for p in parked if p.startswith("held ")]
kept = {a[3].split()[1] for a in A("turn-kept")} | set()
turns_ok = all(any(a[1] == p[2].split("-")[0] for a in A("turn-kept") if a[3].split()[0] == p[1]) or
               any(a[3].split()[0] == p[1] and a[1] == p[2].split("-")[0] for a in A("refused") + A("gave")) for p in held)
lostturns = A("turn-lost")
ok = restart == "done" and before is not None and before == after and before.strip() != "" and held and turns_ok and not lostturns
say(8, ok, "the host stopped and started with %d seat(s) parked holding a claim and an open turn (%s): the six rows' state, holder, try and landing read the same before and after (%s); %s" % (
    len(held), ", ".join(p[1] for p in held), "same" if before == after else "NOT the same", "every open turn kept by its hook end after the restart" if turns_ok and not lostturns else "turns lost: %s" % [a[3] for a in lostturns]) if restart else "no restart was made")
# (9) the way back
rc = open(T + "/wayout.rc").read().strip(); last = open(T + "/wayout").read().strip().split("\n")[-1]
bad = []
try:
    exp = {r["id"]: r for r in json.load(open(T + "/out/table.json"))}
except Exception as e:
    exp = {}; bad.append("no table.json: %s" % e)
if rc != "0": bad.append("lane.sh export exit %s: %s" % (rc, last))
for r in rows:
    e = exp.get(r)
    if not e: bad.append("%s is not in the way out" % r); continue
    g = get[r]; st = {"Done": "landed", "Taken": "claimed", "Open": "open"}.get(g.get("state"), g.get("state"))
    if e.get("state") != st: bad.append("%s: way out %s, the vault %s" % (r, e.get("state"), g.get("state")))
    if st == "landed" and e.get("landed_commit") != landing[r].get("commit"): bad.append("%s: way out commit %s, the vault's landing %s" % (r, e.get("landed_commit"), landing[r].get("commit")))
    if st == "claimed" and e.get("claimed_by") != seat_of.get(g.get("holder")): bad.append("%s: way out claimed by %s, the vault's holder %s" % (r, e.get("claimed_by"), seat_of.get(g.get("holder"))))
    if int(e.get("attempts") or 0) != len(tries[r]): bad.append("%s: way out %s attempts, the vault %d tries" % (r, e.get("attempts"), len(tries[r])))
extra = sorted(set(exp) - set(rows))
if any(exp[x].get("kind") != "question" for x in extra): bad.append("the way out holds rows the vault's table has not: %s" % " ".join(extra))
say(9, not bad, "; ".join(bad) if bad else "lane.sh export (look's two inputs) wrote %d rows; each of the six equals the vault's, row for row: state, holder, commit and attempts%s" % (
    len(exp), "; beside them %d question row(s): %s" % (len(extra), " ".join(extra)) if extra else ""))
hooks = [int(l.split()[1]) for l in open(T + "/hooks") if l.strip()]
print("HOOKS %.2f %d" % (statistics.median(hooks) / 1000 if hooks else -1, len(hooks)))
print("RES " + " ".join("%d=%s" % (n, "g" if v else "r") for n, v in sorted(res.items())))
PY
grep -v '^HOOKS \|^RES ' "$T/judge"
grep -q '^RES ' "$T/judge" || red "the judge did not end: $(tail -n 3 "$T/judge" | tr '\n' ' ')"
read -r _ MED NH < <(grep '^HOOKS ' "$T/judge")
RES=$(grep '^RES ' "$T/judge" | cut -d' ' -f2-)
MIN=$(python3 -I -c "print('%.1f' % (($(date +%s) - $STARTED) / 60))")
GREENS=$(tr ' ' '\n' <<< "$RES" | grep -c '=g$')
REDS=$(tr ' ' '\n' <<< "$RES" | grep '=r$' | cut -d= -f1 | tr '\n' ' ')
GREENS=$((GREENS + 1))
[ -z "$REDS" ] || red "piece(s) ${REDS% } ran and failed (above); minutes $MIN; median hook start $MED s of $NH"
echo "stage 2 short run: green: $GREENS of 9 (the list written before the run: 1 to 9 each ran and passed); minutes $MIN (the seats' run $WALL s); median hook start $MED s of $NH"
