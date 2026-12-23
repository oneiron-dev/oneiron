#!/usr/bin/env bash
# carried_answer_recalled_after_restart.sh: AN ANSWER CARRIED IN LATE IS STILL RECALLED WHEN THE HOST RESTARTED BEFORE
# THE SEAT'S NEXT START (row m3-carried-answer-recalled-after-restart; q163 (1); the owner's lines 1 and 4: a resident's
# or a lead's answers across two machines, and the landing's upgrade restarts a host at every landing). The story of
# tools/m3/late_carried_answer_recalled.sh with ONE more act: after the carriage and before the lead's next start the
# check's own host on A is stopped and started (no unit of ours). The host keeps the turns that came in as a derived
# file in its keys folder (hosts/node/src/lib.rs CAME_IN_FILE), read back at open. Its OWN scratch vault on A (this
# machine) and B (a second host on this machine; no ssh), one fixture company moved in by tools/m3/move_company_in.sh;
# the ask and the answer by tools/m3/company_asks.sh; no lead, loop, model or unit is started; no key printed.
#   restart  the lead asks the Owner on A; the ask reaches B; A stops; the Owner answers on B; B stops and A starts
#            again; the lead starts and ends on A twice (its turns, newer than the answer, end after it); B starts and
#            the carriage brings the answer to A; A is stopped and started; the lead's NEXT start shows the answer ("the
#            answer to your ask <id>", its words whole), once, and the start after that does not show it again;
#   kept     with the host's kept file cut short, then with it missing, A is stopped and started: the host opens, and
#            the lead's start after it errors nothing ("not read" nowhere, nothing on its standard error); the host
#            keeps the file whole again (its first line names the commit it holds what came in after).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/carried_answer_recalled_after_restart.sh [--keep]
# One line a part, then the last line: "carried answer after restart: green: ..." or "carried answer after restart:
# red, <first unexpected answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "carried answer after restart: red, $1"; exit 1; }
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
KEPT_FILE=$T/a.keys/turns-came-in
restart_a() {  # restart_a <why>: A stopped and started again with its flags; B still runs and meets it again
  stop_a; m1_start_a "${A_FLAGS[@]}" || red "A did not start again ($1): $WHY"
}
restart_a "after the carriage"
read_on "$DOOR_A" "$ANS_TURN" || red "the answer carried to A is not read there after A started again"
echo "restarted: A was stopped and started after the carriage, before the lead's next start"
start s2
shows s2 || red "the answer carried in before the restart is not recalled at the lead's next start: $(grep -c -F "$HEAD" "$T/s2") answer blocks, $(wc -l < "$T/s2") lines ($(grep -m1 -F 'not read: ' "$T/s2" | cut -c1-200))"
[ "$(grep -c -F -- "- the answer to your ask $ASK:" "$T/s2")" = 1 ] || red "the next start shows the answer more than once"
start s3
shows s3 && red "the start after that recalls the answer carried in before the restart again"
echo "restart: green (the answer to the lead's ask written on B while A was away, carried to A after the lead's turns there ended, then A stopped and started, is recalled at the lead's next start, once, and the start after that does not recall it)"

# ---- kept
clean() {  # clean <name>: the start errors nothing
  ! grep -q -F 'not read: ' "$T/$1" || red "the start ($1) says a part was not read: $(grep -m1 -F 'not read: ' "$T/$1" | cut -c1-300)"
  [ ! -s "$T/$1.err" ] || red "the start ($1) wrote an error: $(first "$T/$1.err")"
}
kept_whole() {  # kept_whole <when>: the host's kept file is there again and begins with the commit it holds turns after
  head -1 "$KEPT_FILE" 2>/dev/null | grep -q -E '^from [0-9]+$' || red "after A started ($1) its kept file is not whole again: $(head -c 200 "$KEPT_FILE" 2>&1 | tr '\n' ' ')"
}
[ -s "$KEPT_FILE" ] || red "A keeps no file of the turns that came in ($KEPT_FILE)"
size=$(wc -c < "$KEPT_FILE"); stop_a
head -c $(( size / 2 - 1 )) "$KEPT_FILE" > "$KEPT_FILE.cut" && mv "$KEPT_FILE.cut" "$KEPT_FILE"
m1_start_a "${A_FLAGS[@]}" || red "A did not start with its kept file cut short: $WHY"
kept_whole "with the file cut short"
start k1; clean k1; start k1b; clean k1b
shows k1 && red "a start after the kept file was cut short recalls the answer again"
stop_a; rm -f "$KEPT_FILE"
m1_start_a "${A_FLAGS[@]}" || red "A did not start with its kept file missing: $WHY"
kept_whole "with the file missing"
start k2; clean k2; start k2b; clean k2b
shows k2 && red "a start after the kept file went missing recalls the answer again"
echo "kept: green (with the host's kept file cut short ($size bytes halved), then missing, A opens, keeps the file whole again, and the lead's starts after it error nothing)"
echo "carried answer after restart: green: the answer carried in before a restart of the host is recalled once at the next start and not again; a missing or cut-short kept file errors nothing"
