#!/usr/bin/env bash
# late_carried_answer_recalled.sh: AN ANSWER CARRIED IN LATE FROM ANOTHER MACHINE IS STILL RECALLED AT THE SEAT'S NEXT
# START (row m3-late-carried-answer-is-recalled; q160 (3); the owner's lines 1 and 4: a resident's or a lead's answers
# across two machines). A start keeps an index in its key folder (hosts/node/src/hook.rs ROOMS_READ_BACK) and the room is
# read by time: an answer written on B at a moment OLDER than what the seat read last, carried to A afterwards, stood
# below what the seat's start reads. Its OWN scratch vault on A (this machine) and B (a second host on this machine; no
# ssh), one fixture company moved in by tools/m3/move_company_in.sh; the ask and the answer by tools/m3/company_asks.sh;
# no lead, loop, model or unit is started; no key printed.
#   late     the lead asks the Owner on A; the ask reaches B; A stops; the Owner answers on B, which carries nothing while
#            A is away; B stops and A starts again; the lead starts and ends on A (its turn, newer than the answer,
#            ends after it: by moment the answer is behind it); B starts and the carriage brings the answer to A; the
#            lead's NEXT start shows the answer ("the answer to your ask <id>", its words whole), once, and the start
#            after that does not show it again;
#   index    before each start M3_FILL (70) turns of the Owner's, so the lead's turns leave the newest page and the start
#            reads the room back to the lead's ended turn and keeps its index (hosts/node/src/hook.rs ROOMS_READ_BACK); with
#            the index file cut short (a killed start), then with it missing, the start errors nothing ("not read"
#            nowhere, nothing on its standard error), reads the room back once (the index is whole again, from the
#            room's newest turn), and the start after it errors nothing; the rows the door's reads handed out for each
#            (rows_read) are printed.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/late_carried_answer_recalled.sh [--keep]
# One line a part, then the last line: "late carried answer: green: ..." or "late carried answer: red, <first unexpected
# answer>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "late carried answer: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
mkdir -p "$T/folder-co-a"
printf '# Handover\nNEXT: fold the kestrel ledger, page 14.\n' > "$T/folder-co-a/HANDOVER.md"
move_company_in co-a "$T/folder-co-a" > "$T/move.co-a" 2>&1 || red "co-a did not move in: $WHY $(first "$T/move.co-a")"
P=$(rec co-a place) ROOM=$(rec co-a room) LEAD=$(rec co-a person)
KEYS=$FA/lead-co-a
# the Owner on B speaks with his key there (need_b enrolled it): a program that names it before every command
printf '#!/bin/sh\nexec %q --as %q "$@"\n' "$PB" "$TB/ann" > "$T/owner-on-b" && chmod +x "$T/owner-on-b"
asks_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$DOOR_A" timeout 300 bash "$here/company_asks.sh" "$@" ); }
asks_b() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$T/owner-on-b" ONEIRON_DOOR="$DOOR_B" timeout 300 bash "$here/company_asks.sh" "$@" ); }
lead_asks() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KEYS" timeout 300 bash "$here/company_asks.sh" "$@" ); }
start_of() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KEYS" ONEIRON_PLACE="$P" ONEIRON_ROOM="$ROOM" ${SESSION:+ONEIRON_SESSION="$SESSION"} timeout 120 "$PA" hook start --query "$1" ); }
end_of() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KEYS" ONEIRON_PLACE="$P" ONEIRON_ROOM="$ROOM" timeout 120 "$PA" hook end ); }
WORDS="quillwort tamarisk"
HEAD="the answers to your asks and requests ("
start() { start_of "$WORDS" > "$T/$1" 2> "$T/$1.err" || red "the lead's hook start ($1): $(first "$T/$1.err" "$T/$1")"; }
end() { printf 'asked: %s\ndone and said: %s\n' "$WORDS" "$2" | end_of > "$T/$1" 2>&1 || red "the lead's hook end ($1): $(first "$T/$1")"; }
shows() { grep -q -F -- "- the answer to your ask $ASK:" "$T/$1" && grep -q -F "  | $ANS" "$T/$1"; }
# read_on <door> <turn> [--as <keys>]: whether the Owner reads the turn there
read_on() {
  local door=$1 turn=$2; shift 2
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$door" timeout 30 "$PA" "$@" call talk.read.turn --place "$P" "{\"room\":\"$ROOM\",\"turn\":\"$turn\"}" ) 2>/dev/null \
    | python3 -I -c 'import json, sys; a = json.load(sys.stdin); sys.exit(0 if (a.get("output") or {}).get("turn") else 1)' 2>/dev/null
}
rows_read() { python3 -I -c '
import json, socket, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); f = s.makefile("rw")
f.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "rows_read", "params": {}}) + "\n"); f.flush()
print(json.loads(f.readline())["result"]["rows_read"])' "$DOOR_A"; }

# ---- late
start s0
Q="which scale rules the second column of page 12"
lead_asks ask "$P" "$ROOM" "$OWNER" "$Q" > "$T/ask" 2>&1 || red "the lead's ask: $(first "$T/ask")"
ASK=$(sed -n 's/^asked: //p' "$T/ask"); [ -n "$ASK" ] || red "the lead's ask named no turn: $(first "$T/ask")"
for i in $(seq 1 120); do read_on "$DOOR_B" "$ASK" --as "$TB/ann" && break; sleep 0.5; done
read_on "$DOOR_B" "$ASK" --as "$TB/ann" || red "the lead's ask did not reach B in 60 s"
stop_a
ANS="the old scale rules the second column; read it so"
asks_b answer "$P" "$ROOM" "$ASK" "$ANS" > "$T/answer" 2>&1 || red "the Owner's answer on B: $(first "$T/answer")"
ANS_TURN=$(sed -n 's/^answered: ask [^ ]* ([^)]*) by turn //p' "$T/answer"); [ -n "$ANS_TURN" ] || red "the answer on B named no turn: $(first "$T/answer")"
sleep 1; stop_b
m1_start_a "${A_FLAGS[@]}" || red "A did not start again: $WHY"
read_on "$DOOR_A" "$ANS_TURN" && red "the answer reached A while B was away"
start s1
shows s1 && red "the lead's start shows the answer before it was carried"
end e1 "folded the ledger"
start s1b
end e1b "folded it again"
start_b --peer "$A_MACHINE=$(peer_door_of_a)" || red "B did not start again: $WHY"
for i in $(seq 1 120); do read_on "$DOOR_A" "$ANS_TURN" && break; sleep 0.5; done
read_on "$DOOR_A" "$ANS_TURN" || red "the answer written on B was not carried to A in 60 s"
echo "carried: the answer $ANS_TURN written on B while A was away reached A after the lead's turns there ended"
start s2
shows s2 || red "the answer carried in late is not recalled at the lead's next start: $(grep -c -F "$HEAD" "$T/s2") answer blocks, $(wc -l < "$T/s2") lines ($(grep -m1 -F 'not read: ' "$T/s2" | cut -c1-200))"
[ "$(grep -c -F -- "- the answer to your ask $ASK:" "$T/s2")" = 1 ] || red "the next start shows the answer more than once"
start s3
shows s3 && red "the start after that recalls the answer carried in late again"
echo "late: green (the answer to the lead's ask written on B while A was away, carried to A after the lead's turn there ended, is recalled at the lead's next start, once, and the start after that does not recall it)"

# ---- index
fill() {  # fill <n>: n turns of the Owner's in the lead's room at A, on its head: the lead's turns leave the newest page
  python3 -I - "$PA" "$DOOR_A" "$P" "$ROOM" "$1" > "$T/fill" 2>&1 <<'PY' || red "the fill of the lead's room: $(tail -n 1 "$T/fill")"
import json, subprocess, sys
program, door, place, room, n = sys.argv[1:]
env = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door}
def call(name, args):
    p = subprocess.run([program, "call", name, "--place", place, json.dumps(args)], capture_output=True, text=True, timeout=60, env=env)
    out = json.loads(p.stdout or "{}")
    if p.returncode or out.get("answer") != "done":
        sys.exit(f"{name}: {(p.stdout or p.stderr)[:300]}")
    return out["output"]
head = call("talk.read.room", {"room": room, "after": None, "rows": 1, "order": "NewestFirst", "limit": 0}).get("head")
for i in range(int(n)):
    head = call("talk.turn.post", {"placing": {"room": room, "thread": None, "head": head, "answers": None, "addressed": [], "once_for": None,
        "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": f"the Owner's note {i} on the margin", "quote": None}], "end": "Complete"})["turn"]
PY
}
INDEX=$KEYS/rooms-read-back/$ROOM
counted() {  # counted <name>: a start, and the rows the door's reads handed out for it in ROWS
  local c0 c1; c0=$(rows_read) || red "rows_read at A's door"; start "$1"; c1=$(rows_read) || red "rows_read at A's door"
  ! grep -q -F 'not read: ' "$T/$1" || red "the start ($1) says a part was not read: $(grep -m1 -F 'not read: ' "$T/$1" | cut -c1-300)"
  [ ! -s "$T/$1.err" ] || red "the start ($1) wrote an error: $(first "$T/$1.err")"
  ROWS=$(( c1 - c0 ))
}
whole() {  # whole <name>: the index the start kept is whole: the lead, the turn it read back from, and that it reached the lead's ended turn
  python3 -I -c 'import json, sys; k = json.load(open(sys.argv[1])); sys.exit(0 if k.get("person") == sys.argv[2] and k.get("through") and k.get("ended") is True else 1)' "$INDEX" "$LEAD" 2>/dev/null \
    || red "after the start ($1) the index is not whole (the lead, its through, ended true): $(head -c 300 "$INDEX" 2>&1)"
}
through() { python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["through"])' "$INDEX"; }
# each start below follows FILL turns of the Owner's (more than the newest page), so it reads the room back to the lead's
# newest ended turn: the read back the index is for
FILL=${M3_FILL:-70}
fill "$FILL"; counted i0; r_first=$ROWS; whole i0; t0=$(through)
size=$(wc -c < "$INDEX"); head -c $(( size / 2 )) "$INDEX" > "$INDEX.cut" && mv "$INDEX.cut" "$INDEX"
fill "$FILL"; counted i1; r_cut=$ROWS; whole i1; t1=$(through)
[ "$t1" != "$t0" ] || red "the start with the index cut short did not read the room back: its index names the turn of the start before"
counted i2; r_cut_next=$ROWS; whole i2
rm -f "$INDEX"
fill "$FILL"; counted i3; r_gone=$ROWS; whole i3; t3=$(through)
[ "$t3" != "$t1" ] || red "the start with the index missing did not read the room back: no index was kept"
counted i4; r_gone_next=$ROWS; whole i4
[ "$r_cut_next" -lt "$r_cut" ] && [ "$r_gone_next" -lt "$r_gone" ] || red "the start after the read back read no fewer rows than it ($r_cut then $r_cut_next; $r_gone then $r_gone_next): the room is read back again"
echo "index: rows a start read after $FILL turns of the Owner's: the first read back $r_first; index cut short $r_cut, the start after it $r_cut_next; index missing $r_gone, the start after it $r_gone_next"
echo "index: green (with the index cut short and with it missing a start errors nothing, reads the room back to the lead's ended turn once and keeps the index whole again; the start after it errors nothing)"
echo "late carried answer: green: the answer carried in late is recalled once at the next start and not again; a missing or cut-short index reads the room back once"
