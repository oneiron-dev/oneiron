#!/usr/bin/env bash
# carrier_seat.sh: A CARRIER READS WHAT IS DUE WITH A KEY OF ITS OWN AND NOTHING ELSE (row m3-carrier-seat-reads-what-is-due;
# q79 (2)); ITS READS AND ITS TAKE ARE VERBS OF THEIR OWN (row m3-carrier-reads-are-verbs-of-their-own; q84): its Grant holds
# talk.wake.read, talk.wake.take and talk.read.place_asks (and talk.turn.job_end for a job's end) and nothing else. Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), two fixture companies
# moved in by tools/m3/move_company_in.sh, a carrier made for each by tools/m3/carrier.sh make, and a STUB in the loop's
# place: the commands of tools/m3/company_wake.sh, told with the carrier's key at the seats' side; no lead, no loop and no
# unit is started. Then:
#   reads     each carrier reads its own company's due wake (the lead set it), the Owner's pause and resume, and takes the
#             wake: taken once, then nothing due;
#   apart     carrier A's key at company B's place is refused, by its name;
#   asks      the read-out of tools/m3/company_asks.sh with carrier A's key shows the lead's request and its ask to the
#             Owner; a HELD ask (the lead's ask at a band the carrier is not shown) is in the Owner's read-out, not in its,
#             else it is the second JOINT, named TALK-N10 (q102: a band-3 turn is shown to every member of its room);
#   refused   each other act with carrier A's key, one by one, and its refusal printed by its name: a room's page
#             (talk.read.room), a note's text (notes.brief.view), a note of its own (notes.create), and the 7 others: a held
#             note, people, another company's place, a post, a note act, a grant act, a pack act;
#   joint     the joint left named: the held ask while TALK-N10 stands (q102, the Orchestrator's); the Owner's answer's
#             way in through a carrier is closed by talk.turn.carry_answer (q84; row m3-carried-answer-on-one-ask);
#   removed   the Owner removes carrier A (tools/m3/carrier.sh remove): its read-out is refused at once, by its name;
#             carrier B still reads.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/carrier_seat.sh [--keep]
# The last line: "carrier seat: green: a carrier reads what is due with a key of its own and nothing else ..." or
# "carrier seat: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
# shellcheck source=carrier.sh
. "$here/carrier.sh"
red() { echo "carrier seat: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
for c in co-a co-b; do
  mkdir -p "$T/folder-$c" && printf '# Handover\nNEXT: fold the kestrel ledger of %s.\n' "$c" > "$T/folder-$c/HANDOVER.md"
  move_company_in "$c" "$T/folder-$c" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
  carrier_make "$c" > "$T/carrier.$c" 2>&1 || red "the carrier of $c was not made: $WHY $(first "$T/carrier.$c")"
  [ -f "$FA/carrier-$c.made" ] || red "the carrier of $c left no record"
done
echo "made: green (each company has its carrier: its own person and key, ONE Grant at its company's place alone with the powers $CPOWERS)"

# the stub of the loop: the one command, with a carrier's key at the seats' side; the lead with its own; the Owner at his door
as_carrier() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/carrier-$c" timeout 120 bash "$here/company_wake.sh" "$@" ); }
lead_wake() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" timeout 120 bash "$here/company_wake.sh" "$@" ); }
owner_wake() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$DOOR_A" timeout 120 bash "$here/company_wake.sh" "$@" ); }
carrier_call() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout 60 "$PA" --as "$FA/carrier-$c" call "$@" ); }
lead_call() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout 60 "$PA" --as "$FA/lead-$c" call "$@" ); }
# word <files...>: the name a refusal gives (the first dotted word of the refusal's own field, else of the text)
word() { python3 -I - "$@" <<'PY'
import json, re, sys
text = "".join(open(f, encoding="utf-8", errors="replace").read() for f in sys.argv[1:] if __import__("os").path.exists(f))
text = re.sub(r"company wake: \S+ (refused|held): ", "", text)   # the read-out's own line names the verb it called first
def walk(d):
    if isinstance(d, dict):
        for k in ("word", "refusal", "refused"):
            v = d.get(k)
            if isinstance(v, str) and re.fullmatch(r"[a-z_]+(\.[a-z_]+)+", v): return v
            if isinstance(v, dict):
                w = walk(v)
                if w: return w
        for v in d.values():
            w = walk(v)
            if w: return w
    elif isinstance(d, list):
        for v in d:
            w = walk(v)
            if w: return w
    return None
for chunk in re.findall(r"\{.*\}", text, re.S):
    try:
        w = walk(json.loads(chunk))
        if w: print(w); sys.exit(0)
    except ValueError:
        pass
m = re.search(r"\b((?:grant|people|gate|host|scope|talk|notes|memory|checkin|pack|machine|register)\.[a-z_]+)", text)
print(m[1] if m else "")
PY
}
done_of() { [ "$(jget "$1" answer 2> /dev/null)" = done ]; }
REFUSED=0
# try <what> <file> <cmd...>: an act with carrier A's key that must be refused: its name printed; a done is red
try() {
  local what=$1 f=$T/try.$2; shift 2
  "$@" > "$f" 2> "$f.err"
  done_of "$f" && red "$what was not refused: $(first "$f")"
  local w; w=$(word "$f" "$f.err")
  [ -n "$w" ] || red "$what answered neither done nor a refusal by name: $(first "$f.err" "$f")"
  REFUSED=$((REFUSED + 1))
  echo "refused: $what: $w"
}

# reads: each carrier, its own company
for c in co-a co-b; do
  P=$(rec "$c" place) ROOM=$(rec "$c" room) LEAD=$(rec "$c" person)
  GOT=$(as_carrier "$c" read "$P" "$ROOM" "$LEAD" 2>&1); [ "$GOT" = "nothing due" ] || red "carrier of $c, before any wake: the read says '$GOT'"
  lead_wake "$c" set "$P" "$(( $(date +%s) - 1 ))" "fold the kestrel ledger of $c" > "$T/set.$c" 2>&1 || red "the lead of $c could not set its wake: $(first "$T/set.$c")"
  GOT=$(as_carrier "$c" read "$P" "$ROOM" "$LEAD" 2>&1); [ "$GOT" = "due now: the wake the lead set: fold the kestrel ledger of $c" ] || red "carrier of $c, a due wake: the read says '$GOT'"
  owner_wake pause "$P" > "$T/pause.$c" 2>&1 || red "the Owner's pause of $c: $(first "$T/pause.$c")"
  GOT=$(as_carrier "$c" read "$P" "$ROOM" "$LEAD" 2>&1); [ "$GOT" = "paused" ] || red "carrier of $c, paused: the read says '$GOT'"
  as_carrier "$c" take "$P" "$ROOM" "$LEAD" > "$T/take0.$c" 2>&1 && red "carrier of $c took a paused wake: $(first "$T/take0.$c")"
  owner_wake resume "$P" > "$T/resume.$c" 2>&1 || red "the Owner's resume of $c: $(first "$T/resume.$c")"
  as_carrier "$c" take "$P" "$ROOM" "$LEAD" > "$T/take1.$c" 2>&1 || red "carrier of $c, its take: $(first "$T/take1.$c")"
  grep -qx "taken: the wake the lead set: fold the kestrel ledger of $c" "$T/take1.$c" || red "carrier of $c, its take says: $(first "$T/take1.$c")"
  as_carrier "$c" take "$P" "$ROOM" "$LEAD" > "$T/take2.$c" 2>&1 && red "carrier of $c took again: $(first "$T/take2.$c")"
  GOT=$(owner_wake read "$P" "$ROOM" "$LEAD" 2>&1); [ "$GOT" = "nothing due" ] || red "the Owner's read of $c after the carrier's take says '$GOT'"
done
echo "reads: green (each carrier, with its own key, read its company's due wake, its pause and its resume, and took the wake once; the Owner's read then says nothing due)"

# asks: the read-out of tools/m3/company_asks.sh with carrier A's key (talk.read.place_asks): the lead's request and its ask
# to the Owner are read out; a held ask (the lead's ask to the Owner at a band the carrier is not shown) is not, and the
# Owner's own read-out shows it
OWNER_ID=$OWNER
lead_asks() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-co-a" timeout 300 bash "$here/company_asks.sh" "$@" ); }
lead_asks request "$(rec co-a place)" fetch "fetch the kestrel ledger's scans" > "$T/req" 2>&1 || red "the lead's request: $(first "$T/req")"
lead_asks ask "$(rec co-a place)" "$(rec co-a room)" "$OWNER_ID" "may the margin notes be published" > "$T/askd" 2>&1 || red "the lead's ask to the Owner: $(first "$T/askd")"
ASKED=$(sed -n 's/^asked: //p' "$T/askd" | head -1); [ -n "$ASKED" ] || red "the lead's ask named no turn: $(first "$T/askd")"
lead_call co-a talk.read.room --place "$(rec co-a place)" "{\"room\":\"$(rec co-a room)\",\"after\":null,\"rows\":1,\"order\":\"NewestFirst\",\"limit\":0}" > "$T/hhead" 2> "$T/hhead.err" || red "the lead's read of its room's head: $(first "$T/hhead.err" "$T/hhead")"
HELD_HEAD=$(unwrap < "$T/hhead" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["head"]))') || red "the lead's read of its room gave no head"
HELD_POST=$(python3 -I -c 'import json, sys; print(json.dumps({"placing": {"room": sys.argv[1], "thread": None, "head": json.loads(sys.argv[2]), "answers": None, "addressed": [{"Person": sys.argv[3]}], "once_for": None, "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": "the held ask: may the restricted ledger be sold", "quote": None}], "end": "Complete", "level": 3}))' "$(rec co-a room)" "$HELD_HEAD" "$OWNER_ID")
lead_call co-a talk.turn.post --place "$(rec co-a place)" "$HELD_POST" > "$T/hask" 2> "$T/hask.err" && done_of "$T/hask" || red "the lead's held ask to the Owner: $(first "$T/hask.err" "$T/hask")"
HELD_ASK=$(unwrap < "$T/hask" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["turn"])') || red "the lead's held ask named no turn"
( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/carrier-co-a" timeout 300 bash "$here/company_asks.sh" read "$(rec co-a place)" "$(rec co-a room)" ) > "$T/asks.read" 2> "$T/asks.read.err" || red "carrier A's read-out of the asks and requests: $(first "$T/asks.read.err" "$T/asks.read")"
( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$DOOR_A" timeout 300 bash "$here/company_asks.sh" read "$(rec co-a place)" "$(rec co-a room)" ) > "$T/asks.owner" 2> "$T/asks.owner.err" || red "the Owner's read-out of the asks and requests: $(first "$T/asks.owner.err" "$T/asks.owner")"
grep -qP '\tfetch\t' "$T/asks.read" || red "carrier A's read-out of the asks and requests has no line of the lead's request: $(first "$T/asks.read")"
grep -qP "^$ASKED\task\t" "$T/asks.read" || red "carrier A's read-out has no line of the lead's ask to the Owner: $(first "$T/asks.read")"
grep -q "^$HELD_ASK" "$T/asks.owner" || red "the Owner's read-out does not show the held ask (so it shows nothing held): $(first "$T/asks.owner")"
HELD_JOINT=""
if grep -q "^$HELD_ASK" "$T/asks.read"; then
  HELD_JOINT="a held ask: a turn at band 3 is shown to every member of the room, and a private thread holds no turn while TALK-N10 stands (q102)"
  echo "JOINT: $HELD_JOINT"
fi
if [ -z "$HELD_JOINT" ]; then HELD_SAID="the held ask ${HELD_ASK:0:12} is in the Owner's read-out and not in the carrier's"
else HELD_SAID="the held ask ${HELD_ASK:0:12} is in the Owner's read-out and in the carrier's too: JOINT TALK-N10 (q102)"; fi
echo "asks: green (carrier A's key reads out the lead's request and its ask to the Owner by talk.read.place_asks: $(wc -l < "$T/asks.read") lines; $HELD_SAID)"

# apart
PA_=$(rec co-a place) RA=$(rec co-a room) LA=$(rec co-a person) PB_=$(rec co-b place) RB=$(rec co-b room) LB=$(rec co-b person)
as_carrier co-a read "$PB_" "$RB" "$LB" > "$T/apart" 2>&1 && red "carrier A read company B's place: $(first "$T/apart")"
W=$(word "$T/apart"); [ -n "$W" ] || red "carrier A at company B's place was refused with no name: $(first "$T/apart")"
echo "apart: green (carrier A's key at company B's place: refused $W)"

# refused: the acts with carrier A's key, one by one
HANDOVER_A=$(sed -n 's/^handover=\([^ ]*\) .*/\1/p' "$FA/lead-co-a.made" | tail -n 1)
[ -n "$HANDOVER_A" ] || red "company A's move-in carried no handover note"
NOTE_ARGS='{"kind":"plan","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":@LEVEL@,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
lead_call co-a notes.create --place "$PA_" "$(fill "$NOTE_ARGS" TITLE "the lead's own" TEXT "a note held for its writer alone" LEVEL '"writer_only"')" > "$T/held" 2> "$T/held.err" && done_of "$T/held" \
  || red "the lead of co-a could not write a held note: $(first "$T/held.err" "$T/held")"
HELD=$(unwrap < "$T/held" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])') || red "the held note named no id"
ROOM_HEAD=$(oa call talk.read.room --place "$PA_" "{\"room\":\"$RA\",\"after\":null,\"rows\":1}" 2> /dev/null | unwrap | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["head"]))') || red "the Owner's read of company A's room gave no head"
POST=$(python3 -I -c 'import json, sys; print(json.dumps({"placing": {"room": sys.argv[1], "thread": None, "head": json.loads(sys.argv[2]), "answers": None, "addressed": [], "once_for": None, "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": "a carrier posts", "quote": None}], "end": "Complete"}))' "$RA" "$ROOM_HEAD")
try "a room's page (talk.read.room of company A's room)" page carrier_call co-a talk.read.room --place "$PA_" "{\"room\":\"$RA\",\"after\":null,\"rows\":null}"
try "a note's text the read-out does not print (the lead's handover, notes.brief.view)" text carrier_call co-a notes.brief.view --place "$PA_" "{\"note\":\"$HANDOVER_A\"}"
try "a held note (the lead's note for its writer alone, notes.brief.view)" heldnote carrier_call co-a notes.brief.view --place "$PA_" "{\"note\":\"$HELD\"}"
try "people (people.read at company A's place)" people carrier_call co-a people.read --place "$PA_" null
try "another company's place (talk.read.room of company B's room)" other carrier_call co-a talk.read.room --place "$PB_" "{\"room\":\"$RB\",\"after\":null,\"rows\":null}"
try "a post (talk.turn.post in company A's room)" post carrier_call co-a talk.turn.post --place "$PA_" "$POST"
try "a note of its own (notes.create of a plan, not a wake taken)" note carrier_call co-a notes.create --place "$PA_" "$(fill "$NOTE_ARGS" TITLE "a carrier's note" TEXT "a carrier writes what it likes" LEVEL null)"
try "a note act on the lead's note (notes.archive of the handover)" archive carrier_call co-a notes.archive --place "$PA_" "{\"note\":\"$HANDOVER_A\"}"
try "a grant act (grant.give_role of member to itself)" grant carrier_call co-a grant.give_role "$(fill "$M2_ROLE" PERSON "$(sed -n 's/^person=//p' "$FA/carrier-co-a.made")" PLACE "$PA_")"
try "a pack act (pack.list_verbs)" pack carrier_call co-a pack.list_verbs null
[ "$REFUSED" = 10 ] || red "$REFUSED acts were refused, 10 were tried"
echo "refused: green ($REFUSED acts refused by name: talk.read.room, notes.brief.view, notes.create and the 7 others)"

# removed
carrier_remove co-a > "$T/remove" 2>&1 || red "the Owner's removal of carrier A: $WHY $(first "$T/remove")"
as_carrier co-a read "$PA_" "$RA" "$LA" > "$T/after" 2>&1 && red "after its removal carrier A still reads: $(first "$T/after")"
W=$(word "$T/after"); [ -n "$W" ] || red "after its removal carrier A was refused with no name: $(first "$T/after")"
GOT=$(as_carrier co-b read "$PB_" "$RB" "$LB" 2>&1); [ "$GOT" = "nothing due" ] || red "carrier B after A's removal reads '$GOT'"
echo "removed: green (after the Owner's removal carrier A's read-out is refused $W at once; carrier B still reads)"
echo "closed: the Owner's answer's way in: a carrier's own verb carries it, talk.turn.carry_answer (q84, row m3-carried-answer-on-one-ask): a turn of the carrier's marked Carried, carried, not signed by the Owner; tools/m3/carried_answer.sh proves it"
if [ -z "$HELD_JOINT" ]; then HELD_END="a held ask not shown; refused at the other company and after its removal; no joint left: the Owner's answer is carried by talk.turn.carry_answer"
else HELD_END="refused at the other company and after its removal; ONE joint left named: the held ask ${HELD_ASK:0:12} shown to the carrier while TALK-N10 stands (q102); the Owner's answer is carried by talk.turn.carry_answer"; fi
echo "carrier seat: green: a carrier reads what is due, takes a wake and reads its place's open asks and requests with three verbs alone (talk.wake.read, talk.wake.take, talk.read.place_asks; its Grant: $CPOWERS); talk.read.room, notes.brief.view, notes.create and the 7 other acts refused by name; $HELD_END"
