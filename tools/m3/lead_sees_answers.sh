#!/usr/bin/env bash
# lead_sees_answers.sh: A LEAD SEES EVERY ANSWER TO ITS ASKS AND REQUESTS AT THE START OF ITS TURN, AND ITS KIT NAMES THE
# ASK AND THE REQUEST (row m3-lead-sees-answers-and-knows-requests; q81 (1) and (2)). Its OWN scratch vault on A (this
# machine) and B (a second host on this machine; no ssh); two fixture companies moved in by tools/m3/move_company_in.sh;
# the asks, the requests and the answers by tools/m3/company_asks.sh alone; no lead, no loop and no unit is started.
# The lead's start is `hook start` with its kit's variables, its words ones that nothing in the vault holds. Then:
#   none      before any ask, the lead's start prints no block (the reference for "no byte more");
#   block     the lead asks the Owner and makes a publish request; the other company's lead asks and requests too; the
#             Owner makes a request of his own at the lead's place. The carrier answers all four, each in the asker's
#             room addressed to the asker; then the lead asks once more (a turn of its own in the room, which ends no turn
#             of its harness): the lead's next start prints the block with the answer to its ask and to its
#             request, each whole, and nothing of the two answers to the others (the Owner's in the lead's own room);
#   again     a second start, no turn of the lead ended between: the same block again;
#   ended     the lead's hook end completes the turn its start opened after the answers: the next start, and the one
#             after it, print no block, and the start's output is the one of "none", byte for byte;
#   apart     the other company's lead's start shows its own answer and nothing of this lead's;
#   kit       each harness's kit (claude-code, antigravity, codex, grok, sol) names the ask (talk_turn_post, company_asks.sh
#             ask), the request and its kinds (notes_create tagged request and request-<kind>, company_asks.sh request) and
#             where the answers reach the lead (hook start); no Owner's door;
#   mcp       the MCP server's words (its `initialize` instructions, the lead's key at the seats' side) name the same.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/lead_sees_answers.sh [--keep]
# The last line: "lead sees answers: green: ..." or "lead sees answers: red, <first unexpected answer>"; exit 0, 1, 2.
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "lead sees answers: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
mkdir -p "$T/folder-co-a" "$T/folder-co-b"
printf '# Handover\nNEXT: fold the kestrel ledger, page 14.\n' > "$T/folder-co-a/HANDOVER.md"
printf '# Handover\nNEXT: read the heron scroll.\n' > "$T/folder-co-b/HANDOVER.md"
for c in co-a co-b; do
  move_company_in "$c" "$T/folder-$c" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
done
P=$(rec co-a place) ROOM=$(rec co-a room) LEAD=$(rec co-a person)
PB_=$(rec co-b place) ROOMB=$(rec co-b room)
# the carrier (the Owner's door) and a lead (its seat and key), each by the one command
asks() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$DOOR_A" timeout 300 bash "$here/company_asks.sh" "$@" ); }
lead_asks() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" timeout 300 bash "$here/company_asks.sh" "$@" ); }
start_of() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$1" ONEIRON_PLACE="$(rec "$1" place)" ONEIRON_ROOM="$(rec "$1" room)" timeout 120 "$PA" hook start --query "$2" ); }
end_of() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$1" ONEIRON_PLACE="$(rec "$1" place)" ONEIRON_ROOM="$(rec "$1" room)" timeout 120 "$PA" hook end ); }
WORDS="quillwort tamarisk"
HEAD="the answers to your asks and requests ("
start() { start_of co-a "$WORDS" > "$T/$1" 2> "$T/$1.err" || red "the lead's hook start ($1): $(first "$T/$1.err" "$T/$1")"; }
blocks() { grep -c -F "$HEAD" "$T/$1"; }

# none
start s0
[ "$(blocks s0)" = 0 ] || red "before any ask the start prints a block: $(first "$T/s0")"
echo "none: green (before any ask the lead's start prints no block; $(wc -c < "$T/s0") bytes)"

# block
Q="which scale rules the second column of page 12"
lead_asks co-a ask "$P" "$ROOM" "$OWNER" "$Q" > "$T/ask" 2>&1 || red "the lead's ask: $(first "$T/ask")"
ASK=$(sed -n 's/^asked: //p' "$T/ask"); [ -n "$ASK" ] || red "the lead's ask named no turn: $(first "$T/ask")"
lead_asks co-a request "$P" publish "the publish of the kestrel ledger, page 14" > "$T/req" 2>&1 || red "the lead's request: $(first "$T/req")"
REQ=$(sed -n 's/^requested: //p' "$T/req"); [ -n "$REQ" ] || red "the lead's request named no note: $(first "$T/req")"
lead_asks co-b ask "$PB_" "$ROOMB" "$OWNER" "may the heron scroll be read aloud" > "$T/askb" 2>&1 || red "the other lead's ask: $(first "$T/askb")"
ASKB=$(sed -n 's/^asked: //p' "$T/askb")
asks request "$P" fetch "the Owner's own fetch of the kestrel atlas" > "$T/reqo" 2>&1 || red "the Owner's request at the lead's place: $(first "$T/reqo")"
REQO=$(sed -n 's/^requested: //p' "$T/reqo")
ANS_ASK="the old scale rules the second column; read it so"
ANS_REQ="published nowhere: the stub carrier only printed it"
ANS_B="read it aloud, softly"
ANS_O="fetched for the Owner alone"
asks answer "$P" "$ROOM" "$ASK" "$ANS_ASK" > "$T/a1" 2>&1 || red "the answer to the lead's ask: $(first "$T/a1")"
asks answer "$P" "$ROOM" "$REQ" "$ANS_REQ" > "$T/a2" 2>&1 || red "the answer to the lead's request: $(first "$T/a2")"
asks answer "$PB_" "$ROOMB" "$ASKB" "$ANS_B" > "$T/a3" 2>&1 || red "the answer to the other lead's ask: $(first "$T/a3")"
asks answer "$P" "$ROOM" "$REQO" "$ANS_O" > "$T/a4" 2>&1 || red "the answer to the Owner's own request in the lead's room: $(first "$T/a4")"
lead_asks co-a ask "$P" "$ROOM" "$OWNER" "and the third column" > "$T/ask3" 2>&1 || red "the lead's later ask: $(first "$T/ask3")"
start s1
check_block() {
  [ "$(blocks "$1")" = 1 ] || red "the start ($1) prints $(blocks "$1") blocks: $(tr '\n' ' ' < "$T/$1" | cut -c1-500)"
  grep -q -F "${HEAD}2)" "$T/$1" || red "the block ($1) does not hold two answers: $(grep -F "$HEAD" "$T/$1")"
  grep -q -F -- "- the answer to your ask $ASK:" "$T/$1" || red "the block ($1) names no answer to the ask $ASK: $(tr '\n' ' ' < "$T/$1" | cut -c1-500)"
  grep -q -F -- "- the answer to your request $REQ:" "$T/$1" || red "the block ($1) names no answer to the request $REQ"
  grep -q -F "  | $ANS_ASK" "$T/$1" || red "the block ($1) does not show the answer to the ask whole"
  grep -q -F "  | $ANS_REQ" "$T/$1" || red "the block ($1) does not show the answer to the request whole"
  ! grep -q -F -e "$ANS_B" -e "$ANS_O" "$T/$1" || red "the start ($1) shows an answer to another seat: $(grep -F -e "$ANS_B" -e "$ANS_O" "$T/$1" | head -1)"
  [ "$(grep -n -F "$HEAD" "$T/$1" | cut -d: -f1)" -lt "$(grep -n '^the vault recalls' "$T/$1" | cut -d: -f1)" ] || red "the block ($1) is not before the recall"
}
check_block s1
echo "block: green (the lead's start shows the answers to its ask and to its request, whole, in a block of its own before the recall; nothing of the answers to the other lead's ask and to the Owner's own request in this room)"

# again
start s2
check_block s2
diff <(grep -A99999 -F "$HEAD" "$T/s1" | sed '/^the vault recalls/,$d') <(grep -A99999 -F "$HEAD" "$T/s2" | sed '/^the vault recalls/,$d') > /dev/null || red "the second start's block is not the first's"
echo "again: green (the next start, no turn of the lead ended between, prints the same block)"

# ended
printf 'asked: %s\ndone and said: %s\n' "$WORDS" "folded the ledger" | end_of co-a > "$T/e1" 2>&1 || red "the lead's hook end: $(first "$T/e1")"
start s3
[ "$(blocks s3)" = 0 ] || red "after a turn of the lead ended after the answers, the start still prints the block"
cmp -s "$T/s0" "$T/s3" || red "after the answers left, the start is not the one before any ask, byte for byte: $(diff "$T/s0" "$T/s3" | head -5 | tr '\n' ' ')"
printf 'asked: %s\ndone and said: %s\n' "$WORDS" "folded it again" | end_of co-a > "$T/e2" 2>&1 || red "the lead's second hook end: $(first "$T/e2")"
start s4
[ "$(blocks s4)" = 0 ] || red "the start after that prints the block again"
cmp -s "$T/s0" "$T/s4" || red "the start after that is not the one before any ask, byte for byte"
echo "ended: green (once a turn the lead began after the answers has ended, the next two starts print no block, each the same bytes as the start before any ask)"

# apart
start_of co-b "$WORDS" > "$T/b1" 2> "$T/b1.err" || red "the other lead's start: $(first "$T/b1.err" "$T/b1")"
grep -q -F "  | $ANS_B" "$T/b1" || red "the other lead's start does not show its own answer: $(tr '\n' ' ' < "$T/b1" | cut -c1-400)"
grep -q -F "${HEAD}1)" "$T/b1" || red "the other lead's block does not hold its one answer"
! grep -q -F -e "$ANS_ASK" -e "$ANS_REQ" -e "$ANS_O" "$T/b1" || red "the other lead's start shows an answer of this lead's room"
echo "apart: green (the other company's lead sees its own answer, and none of this lead's)"

# kit
KA=$FA/lead-co-a; KB=$TB/lead-co-a; COMPANY=$P; LEAD=$(rec co-a person); A_VAULT=scratch; M1_HOST_B=""
for h in claude-code antigravity codex grok sol; do
  HARNESS=$h kit co-a > "$T/kit.$h" 2> "$T/kit.$h.err" || red "the $h kit did not print: $(first "$T/kit.$h.err")"
  python3 -I - "$T/kit.$h" "$h" "$DOOR_A" <<'PY' || red "the $h kit: $(first "$T/kit.$h.why")"
import json, sys
text, h, door = open(sys.argv[1], encoding="utf-8").read(), sys.argv[2], sys.argv[3]
lines = text.splitlines()
why = []
for words in ("talk_turn_post", "notes_create", "request-<kind>", "tagged request and request-<kind>", "company_asks.sh", " request ", " ask ",
              "fetch", "job", "queue-order", "publish", "picture", "answer to ask", "answer to request", "hook start shows each"):
    if words not in text: why.append(f"no {words!r}")
req = [json.loads(l) for l in lines if l.startswith('{"args": {"kind": "observation"')]
if len(req) != 1 or req[0]["args"]["tags"] != ["request", "request-KIND"]: why.append(f"no one notes_create request line: {req}")
if door in text: why.append("it names the Owner's door")
if not any("the lead asks the Owner" in l for l in lines[-2:]): why.append("the ask's lines are not the last two")
open(sys.argv[1] + ".why", "w").write("; ".join(why))
sys.exit(1 if why else 0)
PY
done
echo "kit: green (each of the five harnesses' kits names the ask and the request: talk_turn_post and notes_create tagged request and request-<kind> with its five kinds, company_asks.sh ask and request, and the answers at hook start; no Owner's door)"

# mcp
python3 -I - "$PA" "$FA/lead-co-a" "$SEAT_A" "$P" > "$T/mcp" 2>&1 <<'PY' || red "the MCP server's words: $(first "$T/mcp")"
import json, subprocess, sys
program, key, seat, place = sys.argv[1:]
p = subprocess.Popen([program, "--as", key, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                     env={"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": seat, "ONEIRON_PLACE": place})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "lead-sees-answers", "version": "1"}}}) + "\n")
p.stdin.flush()
said = json.loads(p.stdout.readline())
p.kill()
words = said["result"]["instructions"]
lacks = [w for w in ("ASKS the Owner", "talk_turn_post", "REQUEST", "notes_create", "tagged request and request-<kind>", "fetch, job, queue-order, publish, picture",
                     "answer to ask", "answer to request", "hook start shows each") if w not in words]
print("the instructions lack: " + ", ".join(lacks) if lacks else "named")
sys.exit(1 if lacks else 0)
PY
echo "mcp: green (the MCP server's initialize instructions, as the lead's key gets them, name the ask, the request with its kinds and the answers at hook start)"
echo "lead sees answers: green: a lead sees every answer to its asks and requests at the start of its turn (hook start's block of its own, the answers whole, again at each start until a turn it began after them has ended, then the same bytes as before any ask; never an answer to another seat, in its room or another), and its kit in each of five harnesses and the MCP server's words name the ask and the request"
