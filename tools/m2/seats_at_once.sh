#!/usr/bin/env bash
# seats_at_once.sh: EIGHT SEATS TURN IN ONE VAULT AT THE SAME MOMENT (row m2-seats-at-once; what the builders' move needs:
# the lane's width is 8, so up to eight builders stand in one vault at once, each attached as ja-ocr's lead is).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/seats_at_once.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on A and on B
# (tools/m1/lib.sh, the seats' side of the door on each, tools/m2/seat.sh); no trial vault, no lane's vault, no M1 unit.
# The Owner makes eight seats (each an agent, both machines named for it, its own key enrolled and its key folder
# copied to B, a place of its own and a room there that it alone of the seats is in, and its own Grant: the role member
# at its own place, as attach.sh gives a company's lead, and at the table's place, where the rows stay; no other seat's
# place is in its reach) and opens three times eight rows of
# the pack tasks, open to take (tasks.create, as tools/m2/row_run.sh opens a row). Then tools/m2/seats_at_once_client.py
# runs the eight seats together, three rounds, each seat holding only its key folder and the seats' side of A's door and
# speaking as tools/m2/attach.sh wires a lead (the two hook lines with their four variables, the MCP server kept open):
# hook start; tasks_take of the round's rows in the table's order until one is its own (a take that loses must be a
# refusal tasks.not_holder naming the holder); two notes; one edited (memory_edit_document); the newest turn of its room
# (its own open turn); hook end. In round one each seat tries once to read the next seat's room, named at the place
# where that room is: refused.
# Then: (1) every hook and call exited 0 but for those refusals, and no hook start took over 10 s; (2) each round's rows
# have one holder each and each seat holds one (the Owner's tasks.get and tasks.tries on A: one try, by the seat that
# was answered Taken); (3) the 24 turns are kept, each Complete in its own seat's room with the seat as author (the
# Owner's talk.read.room on A), and on B every note reads at its newest version as its own seat (memory.read_document_at
# at the seats' side of B's door); (4) the refusals of the other room.
# One line: "seats_at_once: green (...)" with the slowest hook start and end of each round in seconds, or
# "seats_at_once: red: <the first answer not expected>"; lines "passed: ..." come before it. Its hosts are stopped; --keep
# leaves the folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-seats.XXXXXX)
trap m1_cleanup EXIT
SEATS=8; ROUNDS=3; START_SECS=10

M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
open_args() { python3 -I -c '
import json, sys
print(json.dumps({"line": sys.argv[1], "role": "Task",
  "brief": {"objective": "a row of the table eight seats race for", "intent": "the builders move", "limits": [], "read_first": [], "done_means": ["true", ""], "ask_when": []},
  "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True,
  "watch": False, "origin": None, "written_from": []}))' "$1"; }

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# make_seat <n>: the Owner's acts at A's door for seat n; its person, key folder and room go to $T/seats.json's lines
make_seat() {
  local n=$1 inv person room enrol call m sp key=$T/seat$n
  ask "people.invite of seat $n" "$T/inv$n" oa call people.invite "$(fill "$M2_INVITE" NAME "seat-$n")" || return 1
  inv=$(unwrap < "$T/inv$n" > "$T/inv$n.json" && jget "$T/inv$n.json" invitation) || { WHY="people.invite of seat $n answered no invitation: $(first "$T/inv$n")"; return 1; }
  person=$(jget "$T/inv$n.json" person) || { WHY="people.invite of seat $n answered no person: $(first "$T/inv$n")"; return 1; }
  ask "people.accept of seat $n" "$T/acc$n" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of seat $n for ${m:0:12}" "$T/named$n" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$person" MACHINE "$m")" || return 1
    [ "$(jget "$T/named$n" answer)" = done ] || { WHY="machine.name_agent of seat $n for ${m:0:12} did not answer done: $(first "$T/named$n")"; return 1; }
  done
  ask "\`key new <folder> --person <seat $n>\`" "$T/key$n" oa key new "$key" --person "$person" || return 1
  enrol=$(jget "$T/key$n" args_raw) || { WHY="\`key new --person\` of seat $n printed no args_raw: $(first "$T/key$n")"; return 1; }
  call="m2-seats-$n-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of seat $n's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of seat $n's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  # the seat's own place, and its room there, as tools/m2/attach.sh gives a company: the Gate binds a post's audience
  # to the room at the act's place (core-gate-read judge.rs, destination_roster), so one room a place
  ask "\`id\` on A (seat $n's own place)" "$T/place$n" oa id || return 1
  sp=$(head -1 "$T/place$n"); [ -n "$sp" ] || { WHY="\`id\` on A drew no place for seat $n"; return 1; }
  # its own Grant, as attach.sh gives a lead: the role member at its own place; and the role member at the table's
  # place, where the rows of the table stay (the vault's place). No other seat's place is in its reach.
  ask "grant.give_role of member at seat $n's place" "$T/role$n" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$person" PLACE "$sp")" || return 1
  [ "$(jget "$T/role$n" answer)" = done ] || { WHY="grant.give_role of member at seat $n's place did not answer done: $(first "$T/role$n")"; return 1; }
  ask "grant.give_role of member at the table's place to seat $n" "$T/rolet$n" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$person" PLACE "$PLACE")" || return 1
  [ "$(jget "$T/rolet$n" answer)" = done ] || { WHY="grant.give_role of member at the table's place to seat $n did not answer done: $(first "$T/rolet$n")"; return 1; }
  ask "scope.make_room for seat $n" "$T/rm$n" oa call scope.make_room --place "$sp" "$M1_MAKE_ROOM" || return 1
  room=$(room_made "$T/rm$n") || { WHY="scope.make_room for seat $n did not answer done with a room: $(first "$T/rm$n")"; return 1; }
  ask "scope.add_to_room of seat $n" "$T/add$n" oa call scope.add_to_room --place "$sp" "$(fill "$M2_ADD" ROOM "$room" PERSON "$person")" || return 1
  [ "$(jget "$T/add$n" answer)" = done ] || { WHY="scope.add_to_room of seat $n did not answer done: $(first "$T/add$n")"; return 1; }
  if [ -n "$M1_HOST_B" ]; then scp -q -r -o BatchMode=yes "$key" "$M1_HOST_B:$TB/seat$n" 2> "$T/kb$n.err" || { WHY="seat $n's key folder does not copy to B: $(first "$T/kb$n.err")"; return 1; }
  else cp -a "$key" "$TB/seat$n"; fi
  python3 -I -c 'import json, sys; print(json.dumps({"person": sys.argv[1], "key": sys.argv[2], "key_b": sys.argv[3], "room": sys.argv[4], "place": sys.argv[5]}))' "$person" "$key" "$TB/seat$n" "$room" "$sp" >> "$T/seats.jsonl"
}

# open_rows: the Owner opens ROUNDS times SEATS rows on A, open to take; $T/rounds.json lists each round's task ids
open_rows() {
  local r k out
  : > "$T/rows.txt"
  for r in $(seq 1 "$ROUNDS"); do
    for k in $(seq 1 "$SEATS"); do
      out=$T/open.$r.$k
      oa call tasks.create --place "$PLACE" "$(open_args "m2-seats-r$r-$k")" > "$out" 2> "$out.err" \
        || { WHY="tasks.create of row $k of round $r was refused: $(first "$out.err" "$out")$(missing_of "$out.err" "$out")"; return 1; }
      echo "$r $(unwrap < "$out" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["task"])')" >> "$T/rows.txt"
    done
  done
  python3 -I -c '
import json, sys
rows = [l.split() for l in open(sys.argv[1]) if l.strip()]
print(json.dumps([[t for r, t in rows if int(r) == n] for n in range(1, int(sys.argv[2]) + 1)]))' "$T/rows.txt" "$ROUNDS" > "$T/rounds.json"
}

# seat_b <n>: seat n's key, copied to B, speaks there (at its own place, where its Grant reaches) once its enrolment
# has travelled (at most 120 s)
seat_b() {
  local n=$1 i out=$T/b.speaks$n sp
  sp=$(sed -n "${n}p" "$T/seats.jsonl" | python3 -I -c 'import json, shlex, sys; print(shlex.quote(json.load(sys.stdin)["place"]))')
  for i in $(seq 1 240); do
    on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat timeout 10 $TB/o --as $TB/seat$n call people.read --place $sp null" > "$out" 2> "$out.err" && return 0
    grep -q 'people.key_not_bound' "$out.err" "$out" || { WHY="people.read on B as seat $n was refused: $(first "$out.err" "$out")"; return 1; }
    sleep 0.5
  done
  WHY="seat $n's key is not bound on B in 120 s"; return 1
}

# turns: the eight seats, three rounds, together (tools/m2/seats_at_once_client.py)
turns() {
  python3 -I -c '
import json, sys
seats = [json.loads(l) for l in open(sys.argv[1])]
print(json.dumps({"program": sys.argv[2], "door": sys.argv[3], "place": sys.argv[4], "tmp": sys.argv[5], "secs": 120,
                  "seats": seats, "rounds": json.load(open(sys.argv[6]))}))' "$T/seats.jsonl" "$M1_PROGRAM" "$T/a.seat" "$PLACE" "$T" "$T/rounds.json" > "$T/plan.json" \
    || { WHY="the plan of the seats was not written"; return 1; }
  python3 -I "$HERE/seats_at_once_client.py" "$T/plan.json" > "$T/turns.json" 2> "$T/turns.err"
  [ "$(jget "$T/turns.json" ok)" = true ] && return 0
  WHY=$(jget "$T/turns.json" why) || WHY="the seats printed no answer: $(first "$T/turns.err" "$T/turns.json")"; return 1
}

# held: (2) and (1)'s time, from what the seats were answered and from the Owner's reads on A
held() {
  local r k task out
  for task in $(python3 -I -c 'import json, sys; [print(t) for r in json.load(open(sys.argv[1])) for t in r]' "$T/rounds.json"); do
    oa call tasks.get --place "$PLACE" "{\"task\":\"$task\"}" > "$T/get.$task" 2> "$T/get.$task.err" || { WHY="tasks.get of $task on A was refused: $(first "$T/get.$task.err")"; return 1; }
    oa call tasks.tries --place "$PLACE" "{\"task\":\"$task\"}" > "$T/tries.$task" 2> "$T/tries.$task.err" || { WHY="tasks.tries of $task on A was refused: $(first "$T/tries.$task.err")"; return 1; }
  done
  python3 -I - "$T" "$START_SECS" > "$T/held.json" <<'PY'
import json, sys
t, limit = sys.argv[1], float(sys.argv[2])
rounds = json.load(open(f"{t}/rounds.json")); res = json.load(open(f"{t}/turns.json"))["seats"]
def out(p):
    d = json.load(open(p)); return d["output"] if "output" in d else d
def red(why): print(json.dumps({"ok": False, "why": why})); sys.exit(0)
slow, losses = [], 0
for r, rows in enumerate(rounds, 1):
    holders = {}
    for s in res:
        x = s["rounds"][r - 1]
        if x["held"] in holders: red(f"round {r}: the row {x['held'][:12]} was answered Taken to seat {holders[x['held']]} and to seat {s['seat']}")
        holders[x["held"]] = s["seat"]; losses += len(x["lost"])
        for row, by, _ in x["lost"]:
            if by not in [q["person"] for q in res]: red(f"round {r}: seat {s['seat']} lost the row {row[:12]} to {by[:12]}, no seat")
    if sorted(holders) != sorted(rows): red(f"round {r}: the rows held are not the round's eight: {len(holders)} held")
    for row in rows:
        g, tr = out(f"{t}/get.{row}"), out(f"{t}/tries.{row}")
        want = res[holders[row] - 1]["person"]
        if g.get("state") != "Taken" or g.get("holder") != want: red(f"round {r}: tasks.get of the row {row[:12]} on A does not read Taken by seat {holders[row]}: {json.dumps(g)[:200]}")
        tries = [(x["number"], x["by"]) for x in tr["tries"]]
        if tries != [(1, want)]: red(f"round {r}: tasks.tries of the row {row[:12]} on A is not one try by seat {holders[row]}: {tries}")
    st = max(s["rounds"][r - 1]["start"] for s in res); en = max(s["rounds"][r - 1]["end"] for s in res)
    slow.append(f"round {r}: slowest start {st:.2f} s, end {en:.2f} s")
    if st > limit: red(f"round {r}: a hook start took {st:.2f} s, over {limit:.0f} s ({'; '.join(slow)})")
print(json.dumps({"ok": True, "slow": "; ".join(slow), "losses": losses}))
PY
  [ "$(jget "$T/held.json" ok)" = true ] && return 0
  WHY=$(jget "$T/held.json" why) || WHY="the holders were not read: $(first "$T/held.json")"; return 1
}

# kept: (3) the 24 turns in their rooms on A (the Owner's read), and every note at its newest version on B as its seat
kept() {
  local n room sp
  for n in $(seq 1 "$SEATS"); do
    room=$(sed -n "${n}p" "$T/seats.jsonl" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["room"])')
    sp=$(sed -n "${n}p" "$T/seats.jsonl" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["place"])')
    oa call talk.read.room --place "$sp" "{\"room\":\"$room\",\"after\":null,\"rows\":null}" > "$T/room$n" 2> "$T/room$n.err" \
      || { WHY="talk.read.room of seat $n's room on A by the Owner was refused: $(first "$T/room$n.err")"; return 1; }
  done
  # the reads on B, one ssh for all: a line per note, "<seat> <note> " then the answer
  python3 -I - "$T" "$TB" > "$T/reads_b.sh" <<'PY'
import json, shlex, sys
t, tb = sys.argv[1:3]
res = json.load(open(f"{t}/turns.json"))["seats"]
places = [json.loads(l)["place"] for l in open(f"{t}/seats.jsonl")]
print("cd " + shlex.quote(tb))
for s in res:
    for x in s["rounds"]:
        for note in x["notes"]:
            args = json.dumps({"document": {"entity": note["note"], "fork": None}, "at": None})
            print(f"printf '%s %s ' {s['seat']} {note['note']}; env -i PATH=/usr/bin:/bin ONEIRON_DOOR={tb}/b.seat timeout 20 {tb}/o --as {tb}/seat{s['seat']} call memory.read_document_at --place {shlex.quote(places[s['seat'] - 1])} {shlex.quote(args)} 2>&1 | tr '\\n' ' '; echo")
PY
  if [ -n "$M1_HOST_B" ]; then scp -q -o BatchMode=yes "$T/reads_b.sh" "$M1_HOST_B:$TB/reads_b.sh" 2> "$T/rb.err" || { WHY="the reads of B do not copy there: $(first "$T/rb.err")"; return 1; }; else cp "$T/reads_b.sh" "$TB/reads_b.sh"; fi
  local i
  for i in $(seq 1 18); do
    on_b "bash $TB/reads_b.sh" > "$T/reads_b.out" 2> "$T/reads_b.err"
    python3 -I - "$T" "$SEATS" > "$T/kept.json" <<'PY'
import json, sys
t, seats = sys.argv[1], int(sys.argv[2])
res = json.load(open(f"{t}/turns.json"))["seats"]
def red(why): print(json.dumps({"ok": False, "why": why})); sys.exit(0)
turns = 0
for s in res:
    d = json.load(open(f"{t}/room{s['seat']}")); page = d["output"] if "output" in d else d
    mine = {x["turn"]: x for x in page["turns"]}
    for x in page["turns"]:
        if x["row"]["author"] != s["person"]: red(f"seat {s['seat']}'s room holds a turn {x['turn'][:12]} by {x['row']['author'][:12]}, not the seat")
    for x in s["rounds"]:
        k = mine.get(x["turn"])
        if not k or k["end"] != "Complete": red(f"the turn {x['turn'][:12]} of seat {s['seat']} in round {x['round']} is not kept Complete in its room: {json.dumps(k)[:200]}")
        turns += 1
    if len(page["turns"]) != len(s["rounds"]): red(f"seat {s['seat']}'s room holds {len(page['turns'])} turns, not {len(s['rounds'])}")
got = {}
for line in open(f"{t}/reads_b.out"):
    p = line.split(" ", 2)
    if len(p) == 3: got[(int(p[0]), p[1])] = p[2]
notes = 0
for s in res:
    for x in s["rounds"]:
        for n in x["notes"]:
            a = got.get((s["seat"], n["note"]), "")
            try: d = json.loads(a)
            except Exception: red(f"WAIT on B, seat {s['seat']}'s note {n['note'][:12]} of round {x['round']} does not read: {a[:200]}")
            o = d.get("output") or {}
            if (d.get("receipt") or {}).get("actor", {}).get("id") != s["person"]: red(f"on B, seat {s['seat']}'s note {n['note'][:12]} was read as {json.dumps(d.get('receipt', {}).get('actor'))}, not the seat")
            if o.get("text") != n["text"]: red(f"WAIT on B, seat {s['seat']}'s note {n['note'][:12]} of round {x['round']} reads {json.dumps(o.get('text'))[:120]}, not its newest version {json.dumps(n['text'])[:120]}")
            notes += 1
print(json.dumps({"ok": True, "turns": turns, "notes": notes}))
PY
    [ "$(jget "$T/kept.json" ok)" = true ] && return 0
    case "$(jget "$T/kept.json" why)" in WAIT*) sleep 5 ;; *) break ;; esac
  done
  WHY=$(jget "$T/kept.json" why) || WHY="the kept turns and notes were not read: $(first "$T/kept.json" "$T/reads_b.err")"; WHY=${WHY#WAIT }; return 1
}

seats_at_once() {
  build && need_a && need_pack notes && need_pack talk && need_pack tasks && need_b || return 1
  local n; for n in $(seq 1 "$SEATS"); do make_seat "$n" || return 1; done
  passed "the Owner made $SEATS seats, each with its own key, a place of its own and a room there, and the role member at that place and at the table's"
  open_rows || return 1
  passed "the Owner opened $ROUNDS times $SEATS rows of the pack tasks, open to take"
  for n in $(seq 1 "$SEATS"); do seat_b "$n" || return 1; done
  passed "each seat's key speaks on B"
  turns || return 1
  passed "the $SEATS seats ran $ROUNDS rounds together: every hook and call exited 0 but for the refusals expected"
  held || return 1
  passed "each round's rows have one holder each and each seat held one ($(jget "$T/held.json" losses) takes lost, each a refusal naming the holder)"
  kept || return 1
  local refused said
  refused=$(python3 -I -c 'import json, sys; print(len([s for s in json.load(open(sys.argv[1]))["seats"] if s.get("refused_other_room")]))' "$T/turns.json")
  said=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["seats"][0]["refused_other_room"][:60])' "$T/turns.json")
  [ -n "$M1_HOST_B" ] || { WHY="B is a second host on this machine, not a second machine (M1_HOST_B is not set, nor in $M1_CONF_FILE)"; return 1; }
  WHY="$SEATS seats, $ROUNDS rounds; $(jget "$T/held.json" slow); $(jget "$T/held.json" losses) lost takes, each refused naming the holder; $(jget "$T/kept.json" turns) turns kept in their seats' rooms; $(jget "$T/kept.json" notes) notes read at their newest version as their seats on B ($M1_HOST_B); each seat's one read of another seat's room refused ($refused of $SEATS: $said)"
}

WHY=""
if seats_at_once >&2; then echo "seats_at_once: green ($WHY)"; exit 0; else echo "seats_at_once: red: ${WHY:-no answer}"; exit 1; fi
