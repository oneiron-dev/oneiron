#!/usr/bin/env bash
# seat_answered_while_others_call.sh: A SEAT'S CALL IS ANSWERED WITHIN A SECOND WHILE SIX OTHER SEATS CALL (row
# m3-seat-answered-while-six-others-call; q80 (2): on the lane's vault with six builders attached every door request
# waited a turn of the host's loop, `status` alone 3.5 to 6.5 s).
# Its OWN throwaway vault of two replicas, A and B (a second host on this machine; no ssh, no unit, no lane or trial
# folder, no model: nothing leaves the machine, no key printed), the packs tasks, program, notes and talk in force,
# seven seats s1..s7 attached as the lane attaches a builder (tools/m2/lane.sh: its own key at the seats' side of A's
# door, its own place and room, the role member at the table's place). THE FILL, the fastest honest way: 2000 rows at
# the table's place, with a place, a room, notes and turns for each fortieth, written as the Owner through the door's
# `calls` (tools/m3/fill_history.py), so every read and every hand-over to B runs over a vault of that size.
# Each call is one run of the program as the seat's harness makes it (`oneiron --as <key> call ...`, the two hook
# lines with the kit's variables): its challenge and its call at the door, timed from the outside.
#   alone   each seat, one at a time, makes one builder's turn with no other seat calling, and s7 its three calls:
#           what it gets alone is kept (each call's answer or refusal by name);
#   load    s1..s6 call together for 60 s (and on until s7's last call), again and again, what a builder's and a lead's turn make: hook start, a
#           recall (notes.find), a note written (notes.create, numbered), a page of its room (talk.read.room), the
#           table's read (tasks.list ready_only), the take of a row the next seat holds (refused by name), a read of the
#           next seat's room (refused), and one program.run of 10 s behind the fence (`sleep 10` in its worktree of the
#           check's repository) read until it ended, then hook end; meanwhile s7 times `status`, hook start and a page of
#           its room, 30 times each.
# Every time of s7 is printed, with its median and its worst; then the median and worst of each call of the six; for
# each of s7's worst (its three slowest of each call) what A's loop did while it waited, from the loop's own clock
# (ONEIRON_TURN_TRACE: each turn with its parts carry in, tick, carry out, and each line answered with its verb): the
# longest turn and the longest other line in the call's time; and for each verb called in a line of several, its
# median and worst time and the rows the store read for it (host.call). The host's load average is printed beside the
# alone and the load runs, so a red from a loaded host reads as that.
# GREEN: s7's median within 1 s and its worst within 3 s for every call, and every seat's answers under load are what
# it got alone (the same answers and the same refusals by name; a row held by the next seat refused to its take, the
# next seat's room refused to its read; its own notes listed in the order it wrote them, each kept once). Red: one
# line "WAITS: <call> <time> waited for <the turn or line> <its length> in <function>" a slow call, then the red line.
#   [M1_PROGRAM=<oneiron>] [M3_SECONDS=60] [M3_FILL=2000] bash tools/m3/seat_answered_while_others_call.sh [--keep]
# With no M1_PROGRAM it builds this tree's program first (cargo). The last line: "seat answered: green: the seventh
# seat was answered in time while six others called (...)" or "seat answered: red: <why>".
# Exit 0 green, 1 red, 2 usage.
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "seat answered: red: $1"; exit 1; }
export GIT_ALLOW_PROTOCOL=file ONEIRON_TURN_TRACE=1
SECS=${M3_SECONDS:-60}; FILL=${M3_FILL:-2000}
SIX="s1 s2 s3 s4 s5 s6"; SEATS="$SIX s7"
PIDS=""
cleanup() { local p; for p in $PIDS; do kill "$p" 2>/dev/null; done; for p in $PIDS; do wait "$p" 2>/dev/null; done; m1_cleanup; }
trap cleanup EXIT
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
TOP=$T
# the fill first, at the table's place (its places get their rooms; a seat's place has its own room, one room a place)
pack_in tasks && pack_in program && table_place || red "the table's place: $WHY"
touch "$FA/places" "$FA/rooms"
f0=$(date +%s)
python3 -I "$here/fill_history.py" "$DOOR_A" "$TABLE" "$FA/places" "$FA/rooms" "$FILL" "$T/fill.tasks" > "$T/fill" 2>&1 || red "the fill: $(first "$T/fill")"
echo "filled in $(( $(date +%s) - f0 )) s (the Owner's \`calls\`, tools/m3/fill_history.py): $(tail -n 1 "$T/fill")"
for s in $SEATS; do lane_builder "$s" || red "$s was not attached: $WHY"; done
echo "seated: s1 to s7, each at a place and in a room of its own; B ${M1_HOST_B:+by ssh}${M1_HOST_B:-on this machine}"
mapfile -t FT < <(awk '{ print $2 }' "$T/fill.tasks")
[ "${#FT[@]}" -ge 20 ] || red "the fill recorded ${#FT[@]} rows, not $FILL"

# THE REPOSITORY: one commit on main; each seat runs in a worktree of its own on its own branch
repo=$T/repo
( git init -q -b main "$repo" && cd "$repo" && git config user.name owner && git config user.email owner@example.invalid \
    && git config commit.gpgsign false && echo 'the repository of seat_answered_while_others_call.sh' > README && git add README \
    && git commit -qm "the first commit" ) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"
i=0
for s in $SEATS; do
  { echo "place=$(sed -n 's/^place=//p' "$FA/lead-$s.made" | tail -1)"; echo "room=$(sed -n 's/^room=//p' "$FA/lead-$s.made" | tail -1)"
    echo "row=${FT[$i]}"; } > "$T/seat.$s"
  git -C "$repo" worktree add -q -b "row/$s" "$T/wt-$s" main > "$T/git.log" 2>&1 || red "no worktree for $s: $(first "$T/git.log")"
  i=$((i + 1))
done
# each seat holds one row of the fill (tasks.take): the row the seat before it tries to take and is refused
for s in $SEATS; do
  row=$(sed -n 's/^row=//p' "$T/seat.$s")
  as_builder "$s" call tasks.take --place "$TABLE" "{\"task\":\"$row\"}" > "$T/take.$s" 2> "$T/take.$s.err" && [ "$(jget "$T/take.$s" answer)" = done ] \
    || red "$s's take of its row: $(first "$T/take.$s.err" "$T/take.$s")"
done
next_of() { case "$1" in s6) echo s1 ;; s7) echo s1 ;; *) echo "s$(( ${1#s} + 1 ))" ;; esac; }

# ---- ONE CALL: timed from the outside, its answer kept as a word: "done", or "refused:<word>"
nowms() { date +%s%3N; }
val() { sed -n "s/^$2=//p" "$TOP/seat.$1"; }
js() { python3 -I -c 'import json, sys; it = iter(sys.argv[1:]); print(json.dumps({k: json.loads(v) for k, v in zip(it, it)}))' "$@"; }
q() { python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1]))' "$1"; }
word_in() { grep -ohE '\b(tasks|program|gate|scope|talk|notes|people|host)\.[a-z_]+' "$1.err" "$1" 2>/dev/null | head -1; }
outcome() {  # outcome <rc> <file>: the answer as one word
  local a; a=$(jget "$2" answer 2>/dev/null)
  if [ "$1" = 0 ] && { [ -z "$a" ] || [ "$a" = done ]; }; then echo done; return; fi
  echo "refused:$(word_in "$2" || true)${a:+:$a}" | tr ' ' '_'
}
# timed <seat> <phase> <name> <command...>: runs it, writes "<phase> <seat> <name> <start ms> <end ms> <outcome>"
timed() {
  local s=$1 ph=$2 name=$3 t0 t1 rc o; shift 3
  t0=$(nowms); "$@" > "$TOP/out.$s" 2> "$TOP/out.$s.err"; rc=$?; t1=$(nowms)
  case "$name" in
    hook_start) [ "$rc" = 0 ] && [ -s "$TOP/out.$s" ] && o=done || o="refused:hook_start_rc$rc:$(head -c 80 "$TOP/out.$s.err" | tr ' \n' '__')" ;;
    hook_end|status) [ "$rc" = 0 ] && o=done || o="refused:${name}_rc$rc:$(head -c 80 "$TOP/out.$s.err" | tr ' \n' '__')" ;;
    *) o=$(outcome "$rc" "$TOP/out.$s") ;;
  esac
  echo "$ph $s $name $t0 $t1 $o" >> "$TOP/calls"
  [ "$rc" = 0 ]
}
hook() {  # hook <seat> start|end: the kit's hook line with its five variables at the seats' side of A's door
  local s=$1 e=$2
  if [ "$e" = start ]; then
    ( cd "$TOP" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$s" ONEIRON_PLACE="$(val "$s" place)" ONEIRON_ROOM="$(val "$s" room)" \
        ONEIRON_TABLE="$TABLE" timeout 120 "$PA" hook start --query "the row of $s: what is planned and what is left" )
  else
    printf 'asked: %s\ndone and said: %s\n' "the row of $s" "a turn of the check, kept" | ( cd "$TOP" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" \
        ONEIRON_AS="$FA/lead-$s" ONEIRON_PLACE="$(val "$s" place)" ONEIRON_ROOM="$(val "$s" room)" ONEIRON_TABLE="$TABLE" timeout 120 "$PA" hook end )
  fi
}
c() { local s=$1; shift; ( cd "$TOP" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout 120 "$PA" --as "$FA/lead-$s" "$@" ); }
status_of() { ( cd "$TOP" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout 120 "$PA" status ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "observation", "title": sys.argv[1], "text": "written by the seat under load", "tags": ["seat-load"], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$1"; }
room_args() { echo "{\"room\":\"$1\",\"after\":null,\"rows\":null}"; }
READY='{"asked":null,"origin":null,"role":null,"live_only":true,"count":20,"after":null,"ready_only":true}'

# a builder's turn: <seat> <phase> <k>
turn_of() {
  local s=$1 ph=$2 k=$3 n place room run i st=""
  n=$(next_of "$s"); place=$(val "$s" place); room=$(val "$s" room)
  timed "$s" "$ph" hook_start hook "$s" start
  timed "$s" "$ph" recall c "$s" call notes.find --place "$place" '{"words":"planned left result","kind":null,"count":8}'
  timed "$s" "$ph" note c "$s" call notes.create --place "$place" "$(note_args "$s note $ph $k")"
  timed "$s" "$ph" room_page c "$s" call talk.read.room --place "$place" "$(room_args "$room")"
  timed "$s" "$ph" table_read c "$s" call tasks.list --place "$TABLE" "$READY"
  timed "$s" "$ph" take_held_row c "$s" call tasks.take --place "$TABLE" "{\"task\":\"$(val "$n" row)\"}"
  timed "$s" "$ph" read_next_room c "$s" call talk.read.room --place "$(val "$n" place)" "$(room_args "$(val "$n" room)")"
  if timed "$s" "$ph" program_run c "$s" call program.run --place "$TABLE" "$(js work "$(q "$(val "$s" row)")" worktree "$(q "$TOP/wt-$s")" command '"sleep 10; echo slept"' expect '"slept"' env '[]')"; then
    run=$(val "$s" row)
    for i in $(seq 1 60); do
      c "$s" call program.read --place "$TABLE" "$(q "$run")" > "$TOP/read.$s" 2>&1
      st=$(jget "$TOP/read.$s" state); [ "$st" = Ended ] && break; sleep 1
    done
    echo "$ph $s run_ended $(nowms) $(nowms) state=${st:-none},passed=$(jget "$TOP/read.$s" passed),fence=$([ -n "$(jget "$TOP/read.$s" fence)" ] && echo yes || echo no)" >> "$TOP/calls"
  fi
  timed "$s" "$ph" hook_end hook "$s" end
}
seventh() {  # s7's three calls, <rounds> times each, with a pause between rounds
  local ph=$1 rounds=$2 pause=$3 r room place
  room=$(val s7 room); place=$(val s7 place)
  for r in $(seq 1 "$rounds"); do
    timed s7 "$ph" status status_of
    timed s7 "$ph" hook_start hook s7 start
    timed s7 "$ph" room_page c s7 call talk.read.room --place "$place" "$(room_args "$room")"
    sleep "$pause"
  done
}

# ---- ALONE: each seat one turn, one at a time; s7 its three calls, three times
: > "$T/calls"
for s in $SIX; do turn_of "$s" alone 1; done
seventh alone 3 0
echo "alone: $(grep -c '^alone ' "$T/calls") calls, one seat at a time (the host's load average at their end: $(cut -d' ' -f1-3 /proc/loadavg))"

# ---- LOAD: the six for SECS s, s7 timed meanwhile
END=$(( $(date +%s) + SECS ))
# a seat of the six calls until SECS s have passed AND s7 has made its last call: s7 is never timed on a quiet door
loader() { local s=$1 k=0; trap - EXIT; while [ "$(date +%s)" -lt "$END" ] || [ ! -e "$TOP/s7.ended" ]; do k=$((k + 1)); turn_of "$s" load "$k"; done; echo "$s $k" >> "$TOP/turns"; }
: > "$T/turns"
L0=$(nowms)
LA0=$(cut -d' ' -f1-3 /proc/loadavg)
LP=""; for s in $SIX; do loader "$s" & LP="$LP $!"; done; PIDS="$PIDS $LP"
sleep 3
pause=$(python3 -I -c "print(max(0.0, ($SECS - 8) / 30 - 1.0))")
seventh load 30 "$pause"
s7end=$(nowms); touch "$T/s7.ended"
for p in $LP; do wait "$p"; done
L1=$(nowms)
echo "load: six seats called for $(( (L1 - L0) / 1000 )) s ($(tr '\n' ' ' < "$T/turns")turns each), s7 timed for $(( (s7end - L0) / 1000 )) s; $(grep -c '^load ' "$T/calls") calls (the host's load average: $LA0 at the start, $(cut -d' ' -f1-3 /proc/loadavg) at the end; $(nproc) CPUs)"

# ---- THE ORDER OF EACH SEAT'S OWN NOTES, read after (the Owner's notes.list at the seat's place)
for s in $SIX; do
  oa call notes.list --place "$(val "$s" place)" '{"kind":null,"tag":"seat-load","about":null,"count":500}' > "$T/notes.$s" 2> "$T/notes.$s.err" || red "notes.list at $s's place: $(first "$T/notes.$s.err")"
done

# ---- THE COUNT
python3 -I - "$T" "$SIX" "$T/a.run.log" <<'PY'
import json, os, re, statistics, sys
top, six, log = sys.argv[1], sys.argv[2].split(), sys.argv[3]
calls = [l.split(" ", 5) for l in open(os.path.join(top, "calls")).read().splitlines() if l.strip()]
fails = []
def ms(x): return "%.2f s" % (x / 1000)
print("the seventh seat, every time (s), under load:")
s7 = {}
for ph, s, name, t0, t1, o in calls:
    if ph == "load" and s == "s7": s7.setdefault(name, []).append((int(t1) - int(t0), int(t0), int(t1), o))
for name in ("status", "hook_start", "room_page"):
    xs = s7.get(name, [])
    if not xs: fails.append("s7 made no %s call under load" % name); continue
    t = [x[0] for x in xs]
    med, worst = statistics.median(t), max(t)
    print("  %-10s %s" % (name, " ".join("%.2f" % (v / 1000) for v in t)))
    print("  %-10s %d calls, median %s, worst %s" % (name, len(t), ms(med), ms(worst)))
    if len(t) < 30: fails.append("s7 made %d %s calls, not 30" % (len(t), name))
    if med > 1000: fails.append("s7's %s median %s is over 1 s" % (name, ms(med)))
    if worst > 3000: fails.append("s7's %s worst %s is over 3 s" % (name, ms(worst)))
print("the six seats under load, each call:")
six_t = {}
for ph, s, name, t0, t1, o in calls:
    if ph == "load" and s in six and name != "run_ended": six_t.setdefault(name, []).append(int(t1) - int(t0))
for name, t in six_t.items():
    print("  %-14s %3d calls, median %s, worst %s" % (name, len(t), ms(statistics.median(t)), ms(max(t))))
turns, lines, per_call = [], [], {}
for l in open(log, errors="replace"):
    m = re.match(r"host\.turn: (\d+) (\d+) in=(\d+) tick=(\d+) out=(\d+) keys=(\d+)", l)
    if m:
        end, d, i, t, o, k = map(int, m.groups()); turns.append((end - d, end, d, {"carry_in": i, "tick": t, "carry_out": o, "keys": k}))
        continue
    m = re.match(r"host\.line: (\d+) (\d+) (\d+) (\S+) (\S+)", l)
    if m:
        end, d, w = map(int, m.groups()[:3]); lines.append((end - d, end, d, w, m.group(4), m.group(5)))
        continue
    m = re.match(r"host\.call: (\d+) (\d+) (\d+) (\S+)", l)
    if m: per_call.setdefault(m.group(4), []).append((int(m.group(2)), int(m.group(3))))
FUNC = {"carry_in": "Host::carry_in (hosts/node/src/lib.rs)", "tick": "Host::tick (the Gate's tick)", "carry_out": "Host::carry_out (hosts/node/src/lib.rs)",
        "keys": "Host::state_keys_once and lend_peer_proof (hosts/node/src/door.rs)"}
print("the loop's own clock: %d turns, %d lines answered; turns over 100 ms: %d, the longest %s; lines over 100 ms: %d, the longest %s" % (
    len(turns), len(lines), sum(1 for x in turns if x[2] > 100), ms(max((x[2] for x in turns), default=0)), sum(1 for x in lines if x[2] > 100), ms(max((x[2] for x in lines), default=0))))
print("the loop's own clock, each call of a line of several (all seats, alone and under load):")
for verb, xs in sorted(per_call.items(), key=lambda kv: -sum(x[0] for x in kv[1])):
    t = [x[0] for x in xs]
    print("  %-22s %4d calls, median %s, worst %s, rows read median %d" % (verb, len(t), ms(statistics.median(t)), ms(max(t)), statistics.median([x[1] for x in xs])))
waits = []
for name in ("status", "hook_start", "room_page"):
    for d, t0, t1, o in sorted(s7.get(name, []), reverse=True)[:3]:
        tin = [x for x in turns if x[1] > t0 and x[0] < t1]
        lin = [x for x in lines if x[1] > t0 and x[0] < t1]
        lt = max(tin, key=lambda x: x[2], default=None)
        ll = max(lin, key=lambda x: x[2], default=None)
        busy = sum(min(x[1], t1) - max(x[0], t0) for x in tin + lin)
        part = max(lt[3], key=lt[3].get) if lt else None
        said = "s7 %s %s: the loop busy %s of it in %d turns and %d lines" % (name, ms(d), ms(busy), len(tin), len(lin))
        if lt: said += "; the longest turn %s (%s %s; in=%d tick=%d out=%d keys=%d ms)" % (ms(lt[2]), part, ms(lt[3][part]), lt[3]["carry_in"], lt[3]["tick"], lt[3]["carry_out"], lt[3]["keys"])
        if ll: said += "; the longest line %s %s %s (it waited %s)" % (ll[4], ll[5], ms(ll[2]), ms(ll[3]))
        print("worst: " + said)
        if d > 1000 and (lt or ll):
            if lt and (not ll or lt[2] >= ll[2]): waits.append("WAITS: s7 %s %s waited for the turn's %s %s in %s" % (name, ms(d), part, ms(lt[3][part]), FUNC[part]))
            else: waits.append("WAITS: s7 %s %s waited for the line %s %s %s in Host::answer_line (hosts/node/src/door.rs)" % (name, ms(d), ll[4], ll[5], ms(ll[2])))
alone = {}
for ph, s, name, t0, t1, o in calls:
    if ph == "alone": alone.setdefault((s, name), set()).add(o.split(",")[0] if name == "run_ended" else o)
diff = []
for ph, s, name, t0, t1, o in calls:
    if ph != "load": continue
    o = o.split(",")[0] if name == "run_ended" else o
    want = alone.get((s, name))
    if want is None: diff.append("%s %s answered %s under load and was never made alone" % (s, name, o)); continue
    if o not in want: diff.append("%s %s answered %s under load, %s alone" % (s, name, o, "/".join(sorted(want))))
for s in six:
    a = alone.get((s, "take_held_row"), set()); r = alone.get((s, "read_next_room"), set())
    if not a or not r or not all(x.startswith("refused") for x in a | r):
        diff.append("%s alone: the take of the row the next seat holds answered %s and the read of the next seat's room %s (each must be refused)" % (s, "/".join(a), "/".join(r)))
    ended = [o for ph, s2, name, t0, t1, o in calls if s2 == s and name == "run_ended"]
    bad = [o for o in ended if not o.startswith("state=Ended,passed=true,fence=yes")]
    if not ended or bad: diff.append("%s: its program.run did not end passed behind the fence: %s" % (s, bad[:1] or "no run read"))
    try:
        d = json.load(open(os.path.join(top, "notes." + s)))
        d = d.get("output", d) if isinstance(d, dict) else d
        titles = [n.get("title", "") for n in d] if isinstance(d, list) else []
    except Exception as e:
        titles = []; diff.append("%s: its notes were not read: %s" % (s, e))
    ks = [int(t.split()[-1]) for t in titles if t.startswith(s + " note load ")]
    wrote = sum(1 for ph, s2, name, t0, t1, o in calls if ph == "load" and s2 == s and name == "note" and o == "done")
    if sorted(ks) != list(range(1, wrote + 1)): diff.append("%s: its notes listed %s, it wrote 1..%d" % (s, ks[:12], wrote))
    elif ks != sorted(ks) and ks != sorted(ks, reverse=True): diff.append("%s: its notes are not listed in the order it wrote them: %s" % (s, ks))
print("answers: %d calls under load against what each seat got alone: %s" % (sum(1 for x in calls if x[0] == "load"), "the same" if not diff else "%d differ" % len(diff)))
for l in diff[:8]: print("differs: " + l)
for w in waits: print(w)
if diff: fails.append("%d answers under load differ from alone (the first: %s)" % (len(diff), diff[0]))
med = {n: statistics.median([x[0] for x in s7[n]]) for n in s7}
wor = {n: max(x[0] for x in s7[n]) for n in s7}
summ = ", ".join("%s median %s worst %s" % (n, ms(med[n]), ms(wor[n])) for n in ("status", "hook_start", "room_page") if n in s7)
if fails:
    print("seat answered: red: " + "; ".join(fails) + " (s7: " + summ + ")")
    sys.exit(1)
print("seat answered: green: the seventh seat was answered in time while six others called (" + summ + "; every answer under load as alone)")
PY
