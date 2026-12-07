#!/usr/bin/env bash
# team_seats.sh: EIGHT SCRIPTED SEATS AT ONCE IN ONE VAULT (row team-seats; the part of team-at-once that waits on no
# signing row). Its OWN vault on A and on B (tools/m1/lib.sh, the seats' side of each door: tools/m2/seat.sh); not the
# lane's vault, no trial vault; no model call.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/team_seats.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built. Eight builder keys are attached as the lane attaches one
# (lane_builder of tools/m2/lane.sh: a place and a room of its own, a member at the table's place). A table of ten rows
# in the lane's form is imported at the table's place (lane_import). A small git repository of the check's own (a bare
# remote beside it) holds a branch for each seat. Then AT ONCE, nine sessions: seat-1 to seat-8, each under its own key,
# and seat-8h, a second session under seat-8's key. Each session: hook start with its session id and a long task; when
# all nine have started, each seat takes a different row of the table (tasks.take with its own key at A's seats' door,
# the row read Taken with the seat as holder); writes a plan, ONE caller-named write sent twice from two server
# processes (one note), and a result through its MCP server (tools/m2/team_seats_notes.py: each title exactly once);
# when every seat holds its row, takes the next seat's row and is refused 'taken by' that seat; runs its done command
# through the Engine under its row's task (program.run, read passed: its run receipt), hands its head in and lands it
# through its keyed door (program.land, read landed with a commit that names the receipt); hook end with its session id
# keeps a turn of about 70 kB; reads its own turn back whole from host B through its MCP server, page by page
# (tools/m2/turn_end_whole_client.py: Complete, byte for byte, its markers once). seat-8 and seat-8h's turns overlap and
# each holds only its own session's text. After: the table's place holds the ten rows once each; each landed row's
# holder is its seat; the remote's main carries every seat's file.
# TEAM-AT-ONCE calls this script with M2_TEAM_MORE=<file>: the file is sourced after the seats end and its function
# team_more runs with T, FA, TABLE and the seats' records in place; its red is this script's red.
# One line: "team_seats: green (...)" or "team_seats: red: <the first answer not expected>"; lines "passed: ..." come
# before it. Its hosts are stopped; --keep leaves the folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
# shellcheck source=lane.sh
. "$HERE/lane.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,25p' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-team-seats.XXXXXX)
trap m1_cleanup EXIT
SEATS=8; ROWS=10
SESSIONS="1 2 3 4 5 6 7 8 8h"
NSESS=9
BUDGET=${M2_REPLY_BUDGET:-12000}
TURN_BYTES=${M2_TEAM_TURN_BYTES:-70000}
DONE_CMD="sh check.sh"; EXPECT="team seat green"
REPO=$T/team/repo; REMOTE=$T/team/remote.git
WHY=""

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
}

# field <file> <python expression over d, the call's output>: printed bare (a string) or as JSON; nothing when it fails
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

vault() {
  build && need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  [ -n "$M1_HOST_B" ] || { WHY="B is a second host on this machine, not a second machine (M1_HOST_B is not set, nor in $M1_CONF_FILE)"; return 1; }
}

attach_seats() {
  local n
  for n in $(seq 1 "$SEATS"); do
    lane_builder "seat-$n" 2> "$T/attach.$n.err" || { WHY="attaching seat-$n: $WHY"; return 1; }
  done
  [ "$(for n in $(seq 1 "$SEATS"); do sed -n 's/^place=//p' "$FA/lead-seat-$n.made"; done | sort -u | wc -l)" = "$SEATS" ] \
    || { WHY="the $SEATS seats were not given a place each"; return 1; }
  passed "$SEATS builder keys attached, each at a place of its own with its room there, each a member at the table's place"
}

# the table: ten open rows in the lane's sqlite form, imported at the table's place
import_table() {
  python3 -I - "$T/table.sqlite" "$DONE_CMD" "$EXPECT" "$ROWS" <<'PY' || { WHY="the table of ten was not made"; return 1; }
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for n in range(1, int(sys.argv[4]) + 1):
    rid = "t%02d" % n
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
              (rid, "build", n, "7", "the piece of " + rid, sys.argv[2], sys.argv[3], "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
  bash "$HERE/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || { WHY="lane.sh rows did not read the table: $(first "$T/rows.err")"; return 1; }
  lane_import seat-1 "$T/rows.json" > "$T/import.out" 2>&1 || { WHY="the import of the table of $ROWS: $WHY"; return 1; }
  [ "$(grep -c '^row t' "$FA/imported")" = "$ROWS" ] || { WHY="the import recorded $(grep -c '^row t' "$FA/imported") rows, not $ROWS"; return 1; }
  passed "a table of $ROWS rows imported at the table's place: $WHY"
}
task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }
row_of() { printf 't%02d' "$1"; }

# the check's own repository: main on a bare remote beside it; a branch and a worktree for each seat, its own file
make_repo() {
  (
    set -e
    mkdir -p "$T/team"; git init -q --bare "$REMOTE"; git init -q -b main "$REPO"; cd "$REPO"
    git config user.name builder; git config user.email builder@example.invalid; git config commit.gpgsign false
    printf '%s\n' "the base" > README; git add README; git commit -q -m "the base"; git push -q "$REMOTE" main
    for n in $(seq 1 "$1"); do
      git worktree add -q -b "row/seat-$n" "$T/team/wt-$n" main
      ( cd "$T/team/wt-$n"; printf 'echo "%s"\n' "$2" > check.sh; printf 'the work of seat %s\n' "$n" > "seat-$n.txt"
        git add check.sh "seat-$n.txt"; git -c commit.gpgsign=false -c user.name=builder -c user.email=builder@example.invalid commit -q -m "the work of seat $n" )
    done
  ) > "$T/repo.log" 2>&1 || { WHY="the check's small git repository was not made: $(first "$T/repo.log")"; return 1; }
}

# the long texts of one session: its task, its result, and the loop's text hook end is handed, with a marker in each last line
texts() {
  python3 -I - "$T/s.$1" "$1" "$TURN_BYTES" <<'PY'
import json, os, sys
d, name, size = sys.argv[1], sys.argv[2], int(sys.argv[3])
mark = name + "-" + os.path.basename(os.path.dirname(d))[-6:]
def text(n, marker):
    last = f"final requirement {marker}: keep every line"
    out, i, b = [], 0, 0
    while b < n:
        out.append(f"line {i} of {name}: 領収書の行を読み、each line kept {'x' * (i % 7)}\n"); b += len(out[-1].encode()); i += 1
    body = "".join(out).encode()[: max(0, n - len(last.encode()) - 1)]
    while True:
        try: body = body.decode(); break
        except UnicodeDecodeError: body = body[:-1]
    body = body + "y" * (n - len(last.encode()) - 1 - len(body.encode()))
    return body + "\n" + last
task = text(size // 2, f"TASK-{mark}")
result = text(size - size // 2 - len("asked: ") - len("\ndone and said: "), f"SAID-{mark}")
for k, t in (("task", task), ("result", result), ("loop", "asked: " + task + "\ndone and said: " + result)):
    open(f"{d}.{k}", "w", encoding="utf-8").write(t)
print(json.dumps([f"TASK-{mark}", f"SAID-{mark}"]))
PY
}

# wait_all <barrier>: every session has passed the barrier (a file each), or one has ended red; 600 s at most
wait_all() {
  local i
  for i in $(seq 1 1200); do
    [ "$(ls "$T/bar" 2>/dev/null | grep -c "^$1\.")" -ge "$NSESS" ] && return 0
    ls "$T"/res.* > /dev/null 2>&1 && grep -lq '^red' "$T"/res.* 2>/dev/null && { WHY="another session ended red before the barrier $1"; return 1; }
    sleep 0.5
  done
  WHY="the barrier $1 was not passed by all $NSESS sessions in 600 s"; return 1
}
pass() { touch "$T/bar/$1.$S"; }

# session <s>: one seat's work, in a process of its own; its last line in $T/res.<s>: "green <what>" or "red <why>"
session() {
  S=$1; local n=${1%h} helper="" task row next nrow out i kept st head commit receipt
  [ "$1" = "$n" ] || helper=1
  local L=$T/s.$S.log
  attached "seat-$n" || return 1
  local sess="team-$S-$(basename "$T")"
  local markers; markers=$(texts "$S") || { WHY="the texts of $S were not made"; return 1; }
  # hook start, with the session's id and its long task. seat-8h starts once seat-8's start has returned (q53: two
  # starts of one person at the same moment in an empty room: the second is refused talk.shape_refused); the two turns
  # still overlap: start 8, start 8h, then each ends
  if [ -n "$helper" ]; then
    for i in $(seq 1 1200); do [ -e "$T/bar/opened.$n" ] && break; grep -q '^red' "$T/res.$n" 2>/dev/null && { WHY="seat-$n ended red before its start"; return 1; }; sleep 0.5; done
    [ -e "$T/bar/opened.$n" ] || { WHY="seat-$n's start did not return in 600 s"; return 1; }
  fi
  lead_a hook start --session "$sess" --place "$COMPANY" --room "$ROOM" < "$T/s.$S.task" > "$L.start" 2> "$L.start.err"
  [ ! -s "$L.start.err" ] || { WHY="hook start of $S said: $(first "$L.start.err")"; return 1; }
  pass opened; pass started; wait_all started || return 1
  if [ -z "$helper" ]; then
    row=$(row_of "$n"); task=$(task_of "$row")
    # the claim: its own row, with its own key at A's seats' door
    lead_a call tasks.take --place "$TABLE" "{\"task\":\"$task\"}" > "$L.take" 2> "$L.take.err" \
      || { WHY="$S's tasks.take of its row $row was refused: $(first "$L.take.err" "$L.take")"; return 1; }
    lead_a call tasks.get --place "$TABLE" "{\"task\":\"$task\"}" > "$L.get" 2> "$L.get.err"
    [ "$(field "$L.get" 'd["state"]')" = Taken ] && [ "$(field "$L.get" 'd["holder"]')" = "$LEAD" ] \
      || { WHY="$S's row $row does not read Taken with $S (${LEAD:0:12}) as its holder: $(first "$L.get.err" "$L.get")"; return 1; }
  fi
  # the notes: a plan, one named write sent twice, a result; each once
  local cfg; cfg=$(awk 'f{print; exit} /^MCP config \(Claude Code/{f=1}' "$FA/attach-seat-$n.txt")
  python3 -I "$HERE/team_seats_notes.py" --config "$cfg" --person "$LEAD" --mark "$S-$(basename "$T")" > "$L.notes" 2> "$L.notes.err"
  [ "$(field "$L.notes" 'd["ok"]')" = true ] || { WHY="$S's notes: $(field "$L.notes" 'd["why"]' || first "$L.notes.err" "$L.notes")"; return 1; }
  pass claimed; wait_all claimed || return 1
  if [ -z "$helper" ]; then
    # no claim held twice: the next seat's row is refused 'taken by' that seat
    next=$(( n % SEATS + 1 )); nrow=$(row_of "$next")
    if lead_a call tasks.take --place "$TABLE" "{\"task\":\"$(task_of "$nrow")\"}" > "$L.take2" 2> "$L.take2.err"; then
      WHY="$S took $nrow, the row seat-$next holds: $(first "$L.take2")"; return 1
    fi
    grep -q "taken by $(sed -n 's/^person=//p' "$FA/lead-seat-$next.made")" "$L.take2" "$L.take2.err" \
      || { WHY="$S's take of $nrow (held by seat-$next) was not refused 'taken by' seat-$next: $(first "$L.take2.err" "$L.take2")"; return 1; }
    # the run receipt of its head, the hand-in and the landing, through its keyed door
    head=$(git -C "$T/team/wt-$n" rev-parse HEAD)
    lead_a call program.run --place "$TABLE" "$(python3 -I -c 'import json, sys; print(json.dumps({"work": sys.argv[1], "worktree": sys.argv[2], "command": sys.argv[3], "expect": sys.argv[4], "env": []}))' "$task" "$T/team/wt-$n" "$DONE_CMD" "$EXPECT")" > "$L.run" 2> "$L.run.err" \
      || { WHY="$S's program.run under its row $row was refused: $(first "$L.run.err" "$L.run")"; return 1; }
    for i in $(seq 1 180); do
      lead_a call program.read --place "$TABLE" "\"$task\"" > "$L.read" 2> "$L.read.err"; st=$(field "$L.read" 'd["state"]')
      [ "$st" = Ended ] && break; sleep 1
    done
    [ "$(field "$L.read" '[d["passed"], d["commit"]]')" = "[true, \"$head\"]" ] \
      || { WHY="$S's run of its head ${head:0:12} does not read passed at that commit: $(first "$L.read.err" "$L.read")"; return 1; }
    receipt=$(field "$L.read" 'd["receipt"]')
    # a landing refused only because the remote moved under it (another seat landed first: the landing of the program
    # pack takes no turn a repository: q51) is handed in and landed again, as a builder does
    # after a refused landing; each such re-land is counted and named in the line
    local tries=0
    while :; do
      tries=$((tries + 1))
      lead_a call program.hand_in --place "$TABLE" "{\"work\":\"$task\",\"repo\":\"$REPO\",\"branch\":\"row/seat-$n\",\"head\":\"$head\"}" > "$L.hand" 2> "$L.hand.err" \
        && [ "$(field "$L.hand" 'd["reads"]')" = handed-in ] || { WHY="$S's program.hand_in of row/seat-$n (try $tries) did not read handed-in: $(first "$L.hand.err" "$L.hand")"; return 1; }
      lead_a call program.land --place "$TABLE" "{\"work\":\"$task\",\"target\":\"main\",\"remote\":\"$REMOTE\",\"private\":\"\"}" > "$L.land" 2> "$L.land.err" \
        || { WHY="$S's program.land of row/seat-$n (try $tries) was refused: $(first "$L.land.err" "$L.land")"; return 1; }
      for i in $(seq 1 240); do
        lead_a call program.landing --place "$TABLE" "\"$task\"" > "$L.landing" 2> "$L.landing.err"; st=$(field "$L.landing" 'd["reads"]')
        [ -n "$st" ] && [ "$st" != landing ] && break; sleep 1
      done
      [ "$st" = failed ] && [ "$tries" -lt 12 ] || break
      [[ "$(field "$L.landing" 'd["why"]')" == "the push of "*" was refused; the scan had 0 hits" ]] || break
      echo "$S $(field "$L.landing" 'd["why"]')" >> "$T/relanded"; sleep "0.$(( RANDOM % 9 + 1 ))"
    done
    commit=$(field "$L.landing" 'd["commit"]')
    [ "$st" = landed ] && [[ "$commit" =~ ^[0-9a-f]{40}$ ]] && [ "$(field "$L.landing" 'd["receipt"]')" = "$receipt" ] \
      || { WHY="$S's landing of row/seat-$n (try $tries) does not read landed with a commit and its run's receipt ${receipt:0:12}: $(first "$L.landing.err" "$L.landing")"; return 1; }
  fi
  # hook end with its session id: the long turn kept
  lead_a hook end --session "$sess" --place "$COMPANY" --room "$ROOM" < "$T/s.$S.loop" > "$L.end" 2> "$L.end.err"
  [ ! -s "$L.end.err" ] || { WHY="hook end of $S said: $(first "$L.end.err")"; return 1; }
  kept=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$L.end" | head -1)
  [ -n "$kept" ] || { WHY="hook end of $S printed no 'kept turn <id> in room': $(first "$L.end")"; return 1; }
  pass ended
  # its own turn read back whole from B, through its MCP server there, page by page
  # the turn names the seat's three notes once each (hook end's wrote line); seat-8's two sessions are one person at one
  # place, so each may name its sibling session's notes too, and nothing else
  local sib=""; case "$S" in 8) sib=8h ;; 8h) sib=8 ;; esac
  python3 -I -c '
import json, sys
d, s, k, m, mine, sib = sys.argv[1:7]
notes = lambda f: [json.load(open(f))[w] for w in ("plan", "named", "result")] if f else []
print(json.dumps([{"name": s, "kind": "loop", "kept": k, "given": f"{d}.loop", "task": f"{d}.task", "result": f"{d}.result", "markers": json.loads(m),
  "wrote": notes(mine), "wrote_also": notes(sib)}]))' "$T/s.$S" "$S" "$kept" "$markers" "$L.notes" "${sib:+$T/s.$sib.log.notes}" > "$L.expect" \
    || { WHY="$S's expectation of its turn was not written (its notes: $(first "$L.notes"))"; return 1; }
  local inner; inner="cd $TB && exec env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$SEAT_B ONEIRON_REPLY_BUDGET=$BUDGET $PB --as $KB mcp --place $(printf '%q' "$COMPANY")"
  python3 -I "$HERE/turn_end_whole_client.py" --side b --place "$COMPANY" --person "$LEAD" --room "$ROOM" --expect "$L.expect" --budget "$BUDGET" -- "${M1_SSH[@]}" "$M1_HOST_B" "$inner" > "$L.b" 2> "$L.b.err"
  [ "$(field "$L.b" 'd["ok"]')" = true ] || { WHY="$S's own turn ${kept:0:12} read back on B: $(field "$L.b" 'd["why"]' || first "$L.b.err" "$L.b")"; return 1; }
  WHY="$S kept ${kept:0:12}${commit:+, landed ${commit:0:12}}"
}

seats_at_once() {
  local s pids=() reds
  mkdir -p "$T/bar"
  for s in $SESSIONS; do
    ( if session "$s"; then echo "green $WHY"; else echo "red $WHY"; fi > "$T/res.$s" ) &
    pids+=($!)
  done
  wait "${pids[@]}"
  reds=$(for s in $SESSIONS; do grep -q '^green' "$T/res.$s" 2>/dev/null || echo "$s: $(cut -c5- "$T/res.$s" 2>/dev/null || echo 'no result')"; done)
  [ -z "$reds" ] || { WHY="$(grep -v 'ended red before the barrier' <<< "$reds" | head -3 | tr '\n' ' ')"; [ -n "$WHY" ] || WHY=$(head -1 <<< "$reds"); return 1; }
  passed "$NSESS sessions at once: $(for s in $SESSIONS; do cut -c7- "$T/res.$s"; done | tr '\n' ';')"
}

# after the seats: the table's rows once each; each landed row held by its seat; the remote's main carries every seat's file
after() {
  local out=$T/list n row lines files
  ask "tasks.list at the table's place on A" "$out" oa call tasks.list --place "$TABLE" '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":false}' || return 1
  lines=$(field "$out" '" ".join(sorted(t["line"] for (_, t) in d["tasks"]))')
  [ "$lines" = "$(for n in $(seq 1 "$ROWS"); do row_of "$n"; echo; done | sort | tr '\n' ' ' | sed 's/ $//')" ] \
    || { WHY="the table's place holds the rows '$lines', not the $ROWS rows once each"; return 1; }
  for n in $(seq 1 "$SEATS"); do
    row=$(row_of "$n")
    ask "tasks.get of $row on A" "$T/get.$row" oa call tasks.get --place "$TABLE" "{\"task\":\"$(task_of "$row")\"}" || return 1
    [ "$(field "$T/get.$row" 'd["holder"]')" = "$(sed -n 's/^person=//p' "$FA/lead-seat-$n.made")" ] \
      || { WHY="the row $row is not held by seat-$n alone: $(first "$T/get.$row")"; return 1; }
  done
  files=$(git --git-dir="$REMOTE" ls-tree --name-only main | grep -c '^seat-[0-9]*\.txt$')
  [ "$files" = "$SEATS" ] || { WHY="the remote's main carries $files of the $SEATS seats' files"; return 1; }
}

check() {
  vault && attach_seats && import_table && make_repo "$SEATS" "$EXPECT" || return 1
  seats_at_once || return 1
  after || return 1
  if [ -n "${M2_TEAM_MORE:-}" ]; then
    # shellcheck disable=SC1090
    . "$M2_TEAM_MORE" && team_more || { WHY="${WHY:-team_more of $M2_TEAM_MORE said red}"; return 1; }
  fi
  WHY="$SEATS builder keys attached (a place and a room each) to the vault ${A_VAULT:0:12}; a table of $ROWS imported; at once $NSESS sessions ($SEATS keys, seat-8 two sessions under one key, the second started once the first's start returned): each seat took a different row (held by it alone, the next seat's take refused 'taken by'), wrote a plan, one named write sent twice (one note) and a result, no note lost or doubled; ran its head through the Engine (passed), handed in and landed through its keyed door with that receipt ($(cat "$T/relanded" 2>/dev/null | wc -l) landing(s) refused because another seat's landing moved the remote first, each handed in and landed again: the program pack's landing takes no turn a repository); each session kept a turn of $TURN_BYTES bytes and read it back whole on B ($M1_HOST_B), naming its three notes once each, seat-8's two sessions each their own; the remote's main carries the $SEATS seats' files"
}

if check; then echo "team_seats: green ($WHY)"; exit 0; else echo "team_seats: red: ${WHY:-no answer}"; exit 1; fi
