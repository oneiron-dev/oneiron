#!/usr/bin/env bash
# asks_and_requests.sh: A COMPANY'S ASKS TO THE OWNER AND ITS TURN'S REQUESTS ARE READ OUT BY ONE COMMAND AND ANSWERED BY
# ONE (row m3-asks-and-requests-read-out; q74 (4) and (5)). Its OWN scratch vault on A (this machine) and B (a second host
# on this machine; no ssh), the fixture company (its ASK-THE-OWNER.md) and a second company moved in by
# tools/m3/move_company_in.sh, and a STUB carrier that only prints what it would carry (nothing is sent, started,
# fetched or published): the commands of tools/m3/company_asks.sh alone; no lead, no loop and no unit is started. Then:
#   listed    the lead asks the Owner once more (the move carried the first ask in) and makes one request of each kind
#             (fetch, job, queue-order, publish, picture): the one read lists the seven, each once, oldest first, each
#             with its id and kind; the stub carrier prints them;
#   answered  the carrier answers the lead's ask and the publish request, one command each: both leave the list, the
#             five others stay; the lead's next hook start shows each answer;
#   refused   an answer for an unknown id is refused by name (asks.unknown_id), a second answer for the same ask and the
#             same request too (asks.answered_already); the list is unchanged;
#   apart     the other company's place lists nothing of this one;
#   restart   A stopped and started on its folders: the read is the same, word for word.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/asks_and_requests.sh [--keep]
# The last line: "asks and requests: green: a company's asks and requests are read out by one command and answered by one
# ..." or "asks and requests: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "asks and requests: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
ASK1="may we publish the kestrel margin notes before page 14"
mkdir -p "$T/folder-co-a" "$T/folder-co-b"
printf '# Handover\nNEXT: fold the kestrel ledger, page 14.\n' > "$T/folder-co-a/HANDOVER.md"
printf '# Asks to the owner\n- %s\n' "$ASK1" > "$T/folder-co-a/ASK-THE-OWNER.md"
printf '# Handover\nNEXT: read the heron scroll.\n' > "$T/folder-co-b/HANDOVER.md"
for c in co-a co-b; do
  move_company_in "$c" "$T/folder-$c" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
done
P=$(rec co-a place) ROOM=$(rec co-a room) LEAD=$(rec co-a person)
# the one command, as the carrier (the Owner's door) or as the lead (its seat and key)
asks() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$DOOR_A" timeout 300 bash "$here/company_asks.sh" "$@" ); }
lead_asks() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-co-a" ONEIRON_PLACE="$P" ONEIRON_ROOM="$ROOM" timeout 300 bash "$here/company_asks.sh" "$@" ); }
lead_start() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-co-a" ONEIRON_PLACE="$P" ONEIRON_ROOM="$ROOM" timeout 120 "$PA" hook start --query "$1" ); }
reads() { asks read "$1" "$2" > "$3" 2> "$3.err" || red "the read at ${1:0:60}: $(first "$3.err" "$3")"; }
# the stub carrier: it reads the list by the one command and only prints what it would carry
carrier() { reads "$P" "$ROOM" "$T/carrier.list"; while IFS=$'\t' read -r id kind at line; do echo "stub carrier (nothing sent): would carry the $kind ${id:0:16} of $at: $line"; done < "$T/carrier.list"; }

# listed
lead_asks ask "$P" "$ROOM" "$OWNER" "which scale rules the second column of page 12" > "$T/ask2" 2>&1 || red "the lead's ask: $(first "$T/ask2")"
ASK2=$(sed -n 's/^asked: //p' "$T/ask2"); [ -n "$ASK2" ] || red "the lead's ask named no turn: $(first "$T/ask2")"
for k in fetch job queue-order publish picture; do
  lead_asks request "$P" "$k" "the $k of the kestrel ledger, page 14" > "$T/req.$k" 2>&1 || red "the lead's $k request: $(first "$T/req.$k")"
  grep -q '^requested: ' "$T/req.$k" || red "the lead's $k request named no note: $(first "$T/req.$k")"
done
PUBLISH=$(sed -n 's/^requested: //p' "$T/req.publish")
reads "$P" "$ROOM" "$T/list1"
python3 -I - "$T/list1" "$ASK2" "$ASK1" <<'PY' || red "the list: $(tr '\t\n' ' |' < "$T/list1" | cut -c1-400)"
import sys
rows = [l.rstrip("\n").split("\t") for l in open(sys.argv[1], encoding="utf-8") if l.strip()]
ids = [r[0] for r in rows]; kinds = sorted(r[1] for r in rows); ats = [int(r[2]) for r in rows]
assert len(rows) == 7 and len(set(ids)) == 7, f"{len(rows)} lines, {len(set(ids))} ids"
assert kinds == sorted(["ask", "ask", "fetch", "job", "queue-order", "publish", "picture"]), kinds
assert ats == sorted(ats), "not oldest first"
assert rows[0][1] == "ask" and sys.argv[3] in rows[0][3], f"the carried ask is not first: {rows[0]}"
assert rows[1][0] == sys.argv[2], f"the lead's ask is not second: {rows[1]}"
PY
carrier > "$T/carried1" || red "the stub carrier"
[ "$(grep -c '^stub carrier (nothing sent): would carry' "$T/carried1")" = 7 ] || red "the stub carrier printed: $(first "$T/carried1")"
cat "$T/carried1"
echo "listed: green (two asks and one request of each kind, listed once each, oldest first, each with its id and kind)"

# answered
ANS_ASK="the old scale rules the second column; read it so"
ANS_PUB="published nowhere: the stub carrier only printed it"
asks answer "$P" "$ROOM" "$ASK2" "$ANS_ASK" > "$T/ans1" 2>&1 || red "the answer to the ask: $(first "$T/ans1")"
asks answer "$P" "$ROOM" "$PUBLISH" "$ANS_PUB" > "$T/ans2" 2>&1 || red "the answer to the publish request: $(first "$T/ans2")"
reads "$P" "$ROOM" "$T/list2"
[ "$(grep -c . "$T/list2")" = 5 ] || red "after two answers the list holds $(grep -c . "$T/list2") lines"
grep -q -e "^$ASK2	" -e "^$PUBLISH	" "$T/list2" && red "an answered one is still listed"
[ "$(cut -f1 "$T/list2")" = "$(cut -f1 "$T/list1" | grep -v -x -e "$ASK2" -e "$PUBLISH")" ] || red "the five others did not stay as they were"
lead_start "which scale rules the second column of page 12" > "$T/start1" 2> "$T/start1.err" || red "the lead's hook start: $(first "$T/start1.err" "$T/start1")"
grep -qF "$ANS_ASK" "$T/start1" || red "the lead's next hook start does not show the answer to its ask: $(tr '\n' ' ' < "$T/start1" | cut -c1-400)"
lead_start "the publish of the kestrel ledger" > "$T/start2" 2> "$T/start2.err" || red "the lead's second hook start: $(first "$T/start2.err" "$T/start2")"
grep -qF "$ANS_PUB" "$T/start2" || red "the lead's next hook start does not show the answer to its publish request: $(tr '\n' ' ' < "$T/start2" | cut -c1-400)"
echo "answered: green (one command each for an ask and a request: both leave the list, the five others stay, the lead's next hook start shows each answer)"

# refused
asks answer "$P" "$ROOM" 01nosuchaskorrequest "an answer to nothing" > "$T/ref1" 2>&1 && red "an answer for an unknown id was taken: $(first "$T/ref1")"
grep -q "refused: asks.unknown_id" "$T/ref1" || red "an unknown id was refused not by name: $(first "$T/ref1")"
asks answer "$P" "$ROOM" "$ASK2" "again" > "$T/ref2" 2>&1 && red "a second answer to the ask was taken: $(first "$T/ref2")"
grep -q "refused: asks.answered_already" "$T/ref2" || red "a second answer to the ask was refused not by name: $(first "$T/ref2")"
asks answer "$P" "$ROOM" "$PUBLISH" "again" > "$T/ref3" 2>&1 && red "a second answer to the request was taken: $(first "$T/ref3")"
grep -q "refused: asks.answered_already" "$T/ref3" || red "a second answer to the request was refused not by name: $(first "$T/ref3")"
reads "$P" "$ROOM" "$T/list3"
cmp -s "$T/list2" "$T/list3" || red "the refused answers changed the list"
echo "refused: green (an unknown id: asks.unknown_id; a second answer to the ask and to the request: asks.answered_already; the list unchanged)"

# apart
reads "$(rec co-b place)" "$(rec co-b room)" "$T/list.b"
[ ! -s "$T/list.b" ] || red "the other company's place lists: $(first "$T/list.b")"
echo "apart: green (the other company's place lists nothing)"

# restart
stop_a; [ -z "$A_PID" ] || red "A did not stop"
m1_start_a "${A_FLAGS[@]}" || red "A did not start again: $WHY"
reads "$P" "$ROOM" "$T/list4"
cmp -s "$T/list2" "$T/list4" || red "after the restart the list is not the same: $(tr '\t\n' ' |' < "$T/list4" | cut -c1-300)"
asks answer "$P" "$ROOM" "$ASK2" "again" > "$T/ref4" 2>&1 && red "after the restart a second answer to the ask was taken"
grep -q "refused: asks.answered_already" "$T/ref4" || red "after the restart a second answer was refused not by name: $(first "$T/ref4")"
echo "restart: green (after A's restart the list is the same, word for word, and the answered ask stays answered)"
echo "asks and requests: green: a company's asks and requests are read out by one command and answered by one (tools/m3/company_asks.sh read and answer: the room's asks to the Owner and the place's request notes, oldest first with id and kind; an answer is the Owner's turn in the lead's room naming the id; unknown and second answers refused by name; nothing of it at another place; the same after a restart)"
