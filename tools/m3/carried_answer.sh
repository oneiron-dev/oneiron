#!/usr/bin/env bash
# carried_answer.sh: A CARRIER WRITES THE OWNER'S ANSWER ON ONE OPEN ASK AS A CARRIED ROW THAT CONFERS NO STANDING (row
# m3-carried-answer-on-one-ask; q84, the canon ARCH-0097: acts that confer standing are kept apart from rows that carry
# words). The carrier's own verb talk.turn.carry_answer writes the answer's text on ONE ask or request at ONE company's
# place: a turn of the carrier's own key marked Carried, addressed to who asked. Its OWN scratch vault on A and B, two
# fixture companies moved in by tools/m3/move_company_in.sh, a carrier made for each by tools/m3/carrier.sh make; the
# Owner's key in no unit and no loop: the verb is told with the carrier's key alone. No lead, loop or unit is started.
#   carried   the lead of co-a asks the Owner and makes a request; carrier A carries the answer on each
#             (tools/m3/company_asks.sh answer with its key): the turn reads back marked Carried, its author the
#             carrier, its first line "... carried, not signed by the Owner ..."; the ask and the request are open no more;
#   start     the lead's hook start shows the answer as carried, not signed by the Owner;
#   again     a second answer on the same ask is a new carried turn; the first reads back unchanged (never an edit);
#   standing  a grant, a role (the lead's member Grant), a permission (the carrier's mode row), a consent (the Owner's
#             yes to a held key) and a Setting (by its key: a Setting has no id) carried by the verb: each refused by name;
#   apart     another company's ask (at co-a's place, and at co-b's) and an ask that does not exist: refused by name;
#   removed   after the Owner removes carrier A its carry is refused by name.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/carried_answer.sh [--keep]
# The last line: "carried answer: green: ..." or "carried answer: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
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
red() { echo "carried answer: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
for c in co-a co-b; do
  mkdir -p "$T/folder-$c" && printf '# Handover\nNEXT: fold the kestrel ledger of %s.\n' "$c" > "$T/folder-$c/HANDOVER.md"
  move_company_in "$c" "$T/folder-$c" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
  carrier_make "$c" > "$T/carrier.$c" 2>&1 || red "the carrier of $c was not made: $WHY $(first "$T/carrier.$c")"
  [ -f "$FA/carrier-$c.made" ] || red "the carrier of $c left no record"
  # the acts that conferred standing on the way, each kept for the standing part: the lead's role (grant.give_role of
  # member), the carrier's permission (its mode row) and the Owner's consent (his yes to the held enrolment of its key)
  for f in role c.mode a.confirm; do [ -f "$T/$f" ] && cp "$T/$f" "$T/$f.$c"; done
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
m = re.search(r"\b((?:grant|people|gate|host|scope|talk|notes|memory|checkin|pack|machine|register)(?:\.[a-z_]+)+)", text)
print(m[1] if m else "")
PY
}
done_of() { [ "$(jget "$1" answer 2> /dev/null)" = done ]; }

OWNER_ID=$OWNER
PA_=$(rec co-a place) RA=$(rec co-a room) LA=$(rec co-a person) PB_=$(rec co-b place) RB=$(rec co-b room)
asks_as() { local who=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/$who" timeout 300 bash "$here/company_asks.sh" "$@" ); }
owner_room() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$DOOR_A" timeout 60 "$PA" call talk.read.room --place "$1" "{\"room\":\"$2\",\"after\":null,\"rows\":64,\"order\":\"NewestFirst\"}" ); }
carry() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout 60 "$PA" --as "$FA/carrier-$1" call talk.turn.carry_answer --place "$2" "{\"room\":\"$3\",\"ask\":\"$4\",\"text\":\"$5\"}" ); }
# turn_of <file of a room read> <turn>: "<author> <mark> <first line>" of that turn, else nothing
turn_line() { unwrap < "$1" | python3 -I -c '
import json, sys
for t in json.load(sys.stdin).get("turns", []):
    if t.get("turn") == sys.argv[1]:
        r = t.get("row", {}); text = "".join(m.get("text", "") for m in t.get("messages", []))
        print(r.get("author"), r.get("mark"), text.splitlines()[0] if text else ""); break' "$2"; }

# carried
asks_as lead-co-a ask "$PA_" "$RA" "$OWNER_ID" "may the margin notes be published" > "$T/askd" 2>&1 || red "the lead's ask to the Owner: $(first "$T/askd")"
ASKED=$(sed -n 's/^asked: //p' "$T/askd" | head -1); [ -n "$ASKED" ] || red "the lead's ask named no turn: $(first "$T/askd")"
asks_as lead-co-a request "$PA_" fetch "fetch the kestrel ledger's scans" > "$T/req" 2>&1 || red "the lead's request: $(first "$T/req")"
REQ=$(sed -n 's/^requested: //p' "$T/req" | head -1); [ -n "$REQ" ] || red "the lead's request named no note: $(first "$T/req")"
asks_as carrier-co-a answer "$PA_" "$RA" "$ASKED" "yes, publish them" > "$T/ans1" 2>&1 || red "carrier A's carried answer on the ask: $(tail -c 700 "$T/ans1" | tr '\n' ' ')"
T1=$(sed -n 's/^answered: carried [0-9a-f]* by turn \([0-9a-f]*\).*/\1/p' "$T/ans1"); [ -n "$T1" ] || red "carrier A's carried answer named no turn: $(first "$T/ans1")"
asks_as carrier-co-a answer "$PA_" "$RA" "$REQ" "fetched: the scans are in the folder" > "$T/ansr" 2>&1 || red "carrier A's carried answer on the request: $(first "$T/ansr")"
owner_room "$PA_" "$RA" > "$T/room1" 2>&1 || red "the Owner's read of co-a's room: $(first "$T/room1")"
L1=$(turn_line "$T/room1" "$T1"); [ -n "$L1" ] || red "the carried answer $T1 is not in the Owner's read of the room: $(first "$T/ans1") | the room: $(unwrap < "$T/room1" | python3 -I -c '
import json, sys
d = json.load(sys.stdin); ts = d.get("turns", [])
print(len(ts), "turns, head", d.get("head"), "; newest:", "; ".join(str(t.get("turn"))[:12] + " by " + str(t.get("row", {}).get("author"))[:12] + " " + str(t.get("row", {}).get("mark")) for t in ts[:6]))' 2>&1 | head -c 900)"
CA=$(sed -n 's/^person=//p' "$FA/carrier-co-a.made" | head -1)
case "$L1" in "$CA Carried answer to ask $ASKED (ask, carried, not signed by the Owner)"*) ;; *) red "the carried answer reads back as '$L1' (want the carrier $CA, the mark Carried and 'carried, not signed by the Owner')" ;; esac
asks_as carrier-co-a read "$PA_" "$RA" > "$T/open" 2>&1 || red "carrier A's read-out after the answers: $(first "$T/open")"
grep -q "^$ASKED" "$T/open" && red "the ask $ASKED is still open after its carried answer"
grep -q "^$REQ" "$T/open" && red "the request $REQ is still open after its carried answer"
echo "carried: green (carrier A's key carried the Owner's answer on the lead's ask and its request by talk.turn.carry_answer: turn ${T1:0:12} reads back marked Carried, written by the carrier, 'carried, not signed by the Owner'; both open no more)"

# start
( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-co-a" ONEIRON_PLACE="$PA_" ONEIRON_ROOM="$RA" timeout 120 "$PA" hook start --query "the kestrel ledger" ) > "$T/start" 2> "$T/start.err" || red "the lead's hook start: $(first "$T/start.err" "$T/start")"
grep -q "the answer to your ask $ASKED: turn $T1 .*(carried, not signed by the Owner)" "$T/start" || red "the lead's hook start does not show the carried answer as carried: $(grep -m1 'the answer to your' "$T/start")"
echo "start: green (the lead's hook start shows the answer to its ask by turn ${T1:0:12} as carried, not signed by the Owner)"

# again
asks_as carrier-co-a answer "$PA_" "$RA" "$ASKED" "yes, and the index too" > "$T/ans2" 2>&1 || red "carrier A's second answer on the same ask: $(first "$T/ans2")"
T2=$(sed -n 's/^answered: carried [0-9a-f]* by turn \([0-9a-f]*\).*/\1/p' "$T/ans2"); [ -n "$T2" ] && [ "$T2" != "$T1" ] || red "the second answer is no new turn: $(first "$T/ans2")"
owner_room "$PA_" "$RA" > "$T/room2" 2>&1 || red "the Owner's second read of co-a's room: $(first "$T/room2")"
[ "$(turn_line "$T/room2" "$T1")" = "$L1" ] || red "the first carried answer changed after the second: $(turn_line "$T/room2" "$T1")"
case "$(turn_line "$T/room2" "$T2")" in "$CA Carried "*) ;; *) red "the second answer is no carried turn of the carrier: $(turn_line "$T/room2" "$T2")" ;; esac
echo "again: green (a second answer on the same ask is a new carried turn ${T2:0:12}; the first reads back unchanged)"

# standing: ids that confer standing, carried by the verb: each refused by its name
REFUSED=0
refuse_carry() {
  local what=$1 id=$2 f=$T/st.$REFUSED
  carry co-a "$PA_" "$RA" "$id" "yes" > "$f" 2>&1 && done_of "$f" && red "a $what carried by talk.turn.carry_answer was taken: $(first "$f")"
  local w; w=$(word "$f"); [ -n "$w" ] || red "a $what carried by the verb was refused with no name: $(first "$f")"
  echo "refused: a $what ($id): $w"; REFUSED=$((REFUSED + 1))
}
# row_id <file of an act's answer> <table prefix>: the id of the first row of that table its receipt changed
row_id() { python3 -I -c '
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: sys.exit(1)
for k in (d.get("receipt") or {}).get("changed", []):
    if k["table"].startswith(sys.argv[2]) and not k["table"].startswith(("gate.", "grant.nonce")) and len(k["key"]) == 33:
        print(bytes(k["key"]).hex()); sys.exit(0)
sys.exit(1)' "$1" "$2"; }
CGA=$(sed -n 's/^grant=//p' "$FA/carrier-co-a.made" | head -1)
[ -n "$CGA" ] || red "carrier A's record names no grant"
refuse_carry grant "$CGA"
ROLE=$(row_id "$T/role.co-a" grant.) || red "the lead's role (grant.give_role of member at co-a's place) named no row: $(first "$T/role.co-a")"
refuse_carry "role (the lead's member at co-a's place)" "$ROLE"
PERM=$(row_id "$T/c.mode.co-a" checkin.) || red "carrier A's permission (its mode row) named no row: $(first "$T/c.mode.co-a")"
refuse_carry "permission (carrier A's mode row)" "$PERM"
CONSENT=$(row_id "$T/a.confirm.co-a" checkin.) || red "the Owner's consent to carrier A's key named no row: $(first "$T/a.confirm.co-a")"
refuse_carry "consent (the Owner's yes to carrier A's key)" "$CONSENT"
# a Setting has no id of its own: it is named by its key (here the T10 guard), and the verb's form holds an ask's id alone
refuse_carry "Setting ($M1_GUARD, by its key)" "$M1_GUARD"
[ "$REFUSED" -eq 5 ] || red "the standing part tried $REFUSED of 5"
echo "standing: green (a grant, a role, a permission, a consent and a Setting carried by talk.turn.carry_answer: each refused by its name)"

# apart: another company's ask, at co-a's place and at co-b's, and an ask that does not exist
asks_as lead-co-b ask "$PB_" "$RB" "$OWNER_ID" "may the kestrel scans of co-b go out" > "$T/askb" 2>&1 || red "co-b's lead's ask to the Owner: $(first "$T/askb")"
ASKB=$(sed -n 's/^asked: //p' "$T/askb" | head -1); [ -n "$ASKB" ] || red "co-b's ask named no turn: $(first "$T/askb")"
apart() {
  local what=$1 f=$T/apart.$2; shift 2
  carry "$@" > "$f" 2>&1 && done_of "$f" && red "$what was carried by carrier A: $(first "$f")"
  local w; w=$(word "$f"); [ -n "$w" ] || red "$what was refused with no name: $(first "$f")"
  echo "refused: $what: $w"
}
apart "co-b's ask, carried at co-a's place" 1 co-a "$PA_" "$RA" "$ASKB" "yes"
apart "co-b's ask, carried at co-b's place in co-b's room" 2 co-a "$PB_" "$RB" "$ASKB" "yes"
apart "an ask that does not exist" 3 co-a "$PA_" "$RA" "01$(python3 -I -c 'import secrets; print(secrets.token_hex(32))')" "yes"
owner_room "$PB_" "$RB" > "$T/roomb" 2>&1 || red "the Owner's read of co-b's room: $(first "$T/roomb")"
unwrap < "$T/roomb" | grep -q '"Carried"' && red "a carried turn stands in co-b's room"
echo "apart: green (co-b's ask carried by carrier A at co-a's place and at co-b's, and an ask that does not exist: each refused by name; nothing carried stands in co-b's room)"

# removed: the Owner removes carrier A; its carry is refused by name
carrier_remove co-a > "$T/removed" 2>&1 || red "the Owner's removal of carrier A: $WHY $(first "$T/removed")"
asks_as lead-co-a ask "$PA_" "$RA" "$OWNER_ID" "may the index be published" > "$T/ask3" 2>&1 || red "the lead's third ask: $(first "$T/ask3")"
ASK3=$(sed -n 's/^asked: //p' "$T/ask3" | head -1); [ -n "$ASK3" ] || red "the lead's third ask named no turn: $(first "$T/ask3")"
carry co-a "$PA_" "$RA" "$ASK3" "yes" > "$T/gone" 2>&1 && done_of "$T/gone" && red "removed carrier A still carried an answer: $(first "$T/gone")"
GONE=$(word "$T/gone"); [ -n "$GONE" ] || red "removed carrier A's carry was refused with no name: $(first "$T/gone")"
echo "removed: green (after the Owner removed carrier A, its carry on an open ask is refused: $GONE)"

echo "carried answer: green: carrier A's key alone carried the Owner's answer on one open ask by talk.turn.carry_answer, read back and shown at the lead's hook start as carried, not signed by the Owner; a second answer is a new row; a grant, a role, a permission, a consent and a Setting carried this way each refused by name; another company's ask, an ask that does not exist and a removed carrier refused"
