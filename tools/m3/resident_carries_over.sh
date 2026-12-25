#!/usr/bin/env bash
# resident_carries_over.sh: A RESIDENT KEEPS ITS PERSON ACROSS SESSIONS, HARNESSES AND AN UPGRADE (row
# m3-resident-carries-over; the owner's line 4: the continuity of the house's people is the Engine itself). A row's
# builder is a seat that lives for one row; a resident is a person that lives on. Its OWN scratch vault on A (this
# machine) and B (a second host on this machine; no ssh) and a scratch home, no unit, no lane or trial folder, no key
# printed, no model call, no pin and no network. Six acts, one line each:
#   1 attach   the resident is attached by the attach tool (tools/m2/attach.sh attach) under its name: a person of its
#              own, a place of its own and its room there;
#   2 session  its first session (one session id) keeps three turns by hook start and hook end, writes two notes in
#              them (a plan and a decision, writer_only: held, read by their holder alone) and ends by hook end;
#   3 again    a NEW session with the same kit attaches again as the SAME person (the same person id; the record, the
#              places and the rooms beside the vault unchanged: no second person, place or room) and its hook start's
#              recall shows both notes and the three turns (asked with words only the turns hold);
#   4 harness  a session in another harness (the Codex kit of tools/m2/attach.sh, its wrapper around a stand-in
#              command), with the kit the Owner issued now for that same person (its key folder a copy of the person's,
#              as attach copies it to B), starts as that person (its MCP entry's people_read answers as it), its recall
#              shows the same notes and turns, and its turn is kept in the same room by the same person;
#   5 other    another seat, attached the same way, reads none of the resident's held notes: not in its hook start's
#              recall (asked with the notes' own words), not by notes.find or notes.list at its place, and not at the
#              resident's place;
#   6 upgrade  the program is replaced under the standing vault as the upgrade does it (both hosts stopped, bin/oneiron
#              kept as bin/oneiron.old and the new program put in its place, both hosts started on it, the Owner takes
#              each changed pack): person, place, room, notes and turns read the same, and the recall shows them.
# With no M1_PROGRAM it builds this tree's program first (cargo); M3_NEW_PROGRAM names the program the upgrade puts in
# place (else the same build, copied anew).
#   [M1_PROGRAM=<oneiron>] [M3_NEW_PROGRAM=<oneiron>] bash tools/m3/resident_carries_over.sh [--keep]
# One line an act, then the last line: "resident carries over: green: ..." or "resident carries over: red, <first
# unexpected answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "resident carries over: red, $1"; exit 1; }
build || red "$WHY"
# the standing vault's program is a file of its own, bin/oneiron, which the upgrade replaces
NEW=${M3_NEW_PROGRAM:-$M1_PROGRAM}
trees_program NEW oneiron
mkdir -p "$T/bin" && cp "$M1_PROGRAM" "$T/bin/oneiron" || red "the program was not put in the vault's place bin/oneiron"
M1_PROGRAM=$T/bin/oneiron
TREES_PROGRAM_KNOWN+="|$M1_PROGRAM|"   # said already of the program it is a copy of
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
world() { python3 -I -c 'import json, sys; print(json.loads(sys.argv[1])["world"][:12])' "$1" 2> /dev/null || echo "${1:0:12}"; }
W=$(python3 -I -c 'import random, string; print("".join(random.choice(string.ascii_lowercase) for _ in range(9)))')
NAME=resident1; OTHER=other1

# ---- 1 attach
attach "$NAME" > "$T/attach.out" 2>&1 || red "1 attach: the resident $NAME was not attached: $WHY"
P=$LEAD; PLACE_R=$COMPANY; ROOM_R=$ROOM; K1=$KA
[ -n "$P" ] && [ -n "$PLACE_R" ] && [ -n "$ROOM_R" ] && [ -d "$K1" ] || red "1 attach: the record lead-$NAME.made names no person, place or room"
cp "$FA/lead-$NAME.made" "$T/made.1"; cp "$FA/places" "$T/places.1"; cp "$FA/rooms" "$T/rooms.1"
echo "1 attach: green (the resident $NAME is the person ${P:0:12}, its own place $(world "$PLACE_R") and its room ${ROOM_R:0:12} there)"
ACTS="1 attach as ${P:0:12}"

# as_res <key folder> <session> <args...>: the program as the resident, at the seats' side of A's door, in that session
as_res() {
  local key=$1 session=$2; shift 2
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$key" ONEIRON_PLACE="$PLACE_R" ONEIRON_ROOM="$ROOM_R" \
      ONEIRON_SESSION="$session" timeout "${M1_CALL_SECS:-60}" "$PA" --as "$key" "$@" )
}
note_json() {  # note_json <kind> <title> <text>: a held note (writer_only)
  python3 -I -c '
import json, sys
print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "text": sys.argv[3], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": "writer_only", "retention": None, "archive_after_days": None},
  "source": "Observed", "written_from": [], "origin": None}))' "$@"
}

# ---- 2 session: three turns, two notes, ended by hook end
S1=resident-first-$W
declare -a TURNS=() NOTES=()
TA=("${W}amber" "${W}birch" "${W}cedar"); TB_=("${W}dune" "${W}elm" "${W}fjord"); TC=("${W}gale" "${W}heath" "${W}isle"); TD=("${W}juniper" "${W}kelp" "${W}larch")
# each turn holds one word of each set; each later recall asks with its own set alone (words no note holds: while a note
# holds a word, the turns the hooks kept are no recall lines), so that no later session's turn holds them too
for i in 0 1 2; do
  as_res "$K1" "$S1" hook start --session "$S1" --query "the resident's first session, its turn $((i + 1))" > "$T/s1.start.$i" 2> "$T/s1.start.$i.err" \
    || red "2 session: hook start of turn $((i + 1)) exited non-zero: $(first "$T/s1.start.$i.err" "$T/s1.start.$i")"
  case $i in
    0) kind=plan; title="the resident's plan $W"; text="Keep the house's ledger of lighthouses in order, one entry a night." ;;
    1) kind=decision; title="the resident's decision $W"; text="The ledger is kept by night watches; the morning reads it." ;;
    *) kind="" ;;
  esac
  if [ -n "$kind" ]; then
    as_res "$K1" "$S1" call notes.create --place "$PLACE_R" "$(note_json "$kind" "$title" "$text")" > "$T/s1.note.$i" 2> "$T/s1.note.$i.err" \
      && n=$(unwrap < "$T/s1.note.$i" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null) && [ -n "$n" ] \
      || red "2 session: notes.create of the $kind note as the resident: $(first "$T/s1.note.$i.err" "$T/s1.note.$i")"
    NOTES+=("$n")
  fi
  printf 'asked: the resident'"'"'s first session, its turn %s\ndone and said: turn %s of the resident: %s %s %s %s\n' "$((i + 1))" "$((i + 1))" "${TA[$i]}" "${TB_[$i]}" "${TC[$i]}" "${TD[$i]}" \
    | as_res "$K1" "$S1" hook end --session "$S1" > "$T/s1.end.$i" 2> "$T/s1.end.$i.err" \
    || red "2 session: hook end of turn $((i + 1)) exited non-zero: $(first "$T/s1.end.$i.err" "$T/s1.end.$i")"
done
KA=$K1; LEAD=$P; COMPANY=$PLACE_R; ROOM=$ROOM_R
room_of a "$T/room.2" || red "2 session: $WHY"
python3 -I - "$T/room.2" "$P" "${TA[0]}" "${TA[1]}" "${TA[2]}" "${NOTES[0]}" "${NOTES[1]}" > "$T/turns.2" 2> "$T/turns.2.err" <<'PY' || red "2 session: $(first "$T/turns.2.err")"
import json, sys
room, person, words, notes = json.load(open(sys.argv[1])), sys.argv[2], sys.argv[3:6], sys.argv[6:8]
out = []
for w in words:
    t = [t for t in room if t["row"]["author"] == person and t["end"] == "Complete" and any(w in (m.get("text") or "") for m in t["messages"])]
    if len(t) != 1:
        sys.exit(f"the room holds {len(t)} Complete turns of the resident with '{w}', not one")
    out.append(t[0]["turn"])
said = "\n".join(m.get("text") or "" for t in room if t["turn"] in out for m in t["messages"])
for n in notes:
    if n not in said:
        sys.exit(f"no turn of the session names the note {n} it wrote (wrote: ...)")
print(" ".join(out))
PY
read -r -a TURNS < "$T/turns.2"
echo "2 session: green (session $S1 kept the turns ${TURNS[0]:0:12}, ${TURNS[1]:0:12} and ${TURNS[2]:0:12} Complete in its room, and wrote the held notes plan ${NOTES[0]:0:12} and decision ${NOTES[1]:0:12}, named in its turns; ended by hook end)"
ACTS="$ACTS; 2 session $S1: 3 turns, 2 held notes"

# shows <recall file> <what>: the recall shows both notes and the three turns, as the resident's
shows() {
  local f=$1 x
  for x in "${NOTES[@]}"; do grep -qF -- "- note $x" "$f" || { WHY="$2: the recall does not show the note $x: $(first "$f")"; return 1; }; done
  grep -qF -- "- note ${NOTES[0]}" "$f" && grep -F -- "- note ${NOTES[0]}" "$f" | grep -q "your newest plan" || { WHY="$2: the recall does not show ${NOTES[0]:0:12} as the newest plan"; return 1; }
  for x in "${TURNS[@]}"; do grep -qF -- "- turn $x in room $ROOM_R" "$f" || { WHY="$2: the recall does not show the turn $x: $(first "$f")"; return 1; }; done
  grep -q "^the vault recalls for $P " "$f" || { WHY="$2: the recall is not for the person $P: $(head -1 "$f")"; return 1; }
}

# ---- 3 again: a new session with the same kit, the same person
attach "$NAME" > "$T/attach.again" 2>&1 || red "3 again: the second attach of $NAME: $WHY"
[ "$LEAD" = "$P" ] && cmp -s "$FA/lead-$NAME.made" "$T/made.1" && cmp -s "$FA/places" "$T/places.1" && cmp -s "$FA/rooms" "$T/rooms.1" \
  || red "3 again: the second attach of $NAME made something new (person $LEAD; the record, places or rooms beside the vault changed)"
S2=resident-second-$W
as_res "$K1" "$S2" call people.read --place "$PLACE_R" null > "$T/s2.people" 2> "$T/s2.people.err" || red "3 again: people.read in the new session: $(first "$T/s2.people.err")"
[ "$(actor "$T/s2.people")" = "$P" ] || red "3 again: the new session speaks as $(actor "$T/s2.people"), not $P"
as_res "$K1" "$S2" hook start --session "$S2" --query "${TB_[*]}" > "$T/s2.start" 2> "$T/s2.start.err" || red "3 again: hook start exited non-zero: $(first "$T/s2.start.err")"
shows "$T/s2.start" "3 again" || red "$WHY"
printf 'asked: %s\ndone and said: the second session read its recall\n' "${TB_[*]}" | as_res "$K1" "$S2" hook end --session "$S2" > "$T/s2.end" 2> "$T/s2.end.err" \
  || red "3 again: hook end exited non-zero: $(first "$T/s2.end.err")"
echo "3 again: green (the second attach made nothing: the same person ${P:0:12}, place and room; session $S2's hook start recalled for ${P:0:12} the plan, the decision and the three turns)"
ACTS="$ACTS; 3 new session $S2 as ${P:0:12}, recall 2 notes 3 turns"

# ---- 4 harness: the Codex kit the Owner issues for the same person, with a key folder of its own: a copy of the
# person's key folder, as the attach tool copies it to B (a second key of its own the product does not give yet: the
# Owner's people.enrol_key for a person that holds a key is refused people.no_voucher, and the person's own is refused
# grant.missing_power); the sessions of this harness note their writes in that folder, not in the first
K2=$FA/lead-$NAME.codex
cp -a "$K1" "$K2" && chmod 700 "$K2" || red "4 harness: the key folder of the codex kit was not made"
vouched="a copy of its key folder, lead-$NAME.codex"
cp -a "$K2" "$TB/lead-$NAME.codex"
ws=$T/ws-codex; mkdir -p "$ws/.codex"
KA=$K2; KB=$TB/lead-$NAME.codex; COMPANY=$PLACE_R; ROOM=$ROOM_R; LEAD=$P
HARNESS=codex kit "$NAME" > "$T/kit.codex" 2> "$T/kit.codex.err" || red "4 harness: the codex kit did not print: $(first "$T/kit.codex.err")"
entry=$(awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$T/kit.codex")
sed -n '/^#!\/usr\/bin\/env python3$/,/^# end of oneiron-seat$/p' "$T/kit.codex" > "$ws/.codex/oneiron-seat"; chmod 700 "$ws/.codex/oneiron-seat"
[ -n "$entry" ] && [ -s "$ws/.codex/oneiron-seat" ] || red "4 harness: the codex kit prints no MCP entry or no wrapper: $(first "$T/kit.codex")"
grep -qF -- "$K2" "$T/kit.codex" && ! grep -qF -- "$K1\"" "$T/kit.codex" || red "4 harness: the codex kit does not name the second key alone"
printf '%s\n' "$entry" > "$ws/.codex/config.toml"
python3 -I "$here/seat_kits_client.py" --toml "$ws/.codex/config.toml" --person "$P" --place "$PLACE_R" > "$T/mcp.codex" 2> "$T/mcp.codex.err" \
  || red "4 harness: the codex MCP entry: $(jget "$T/mcp.codex" why 2>/dev/null || first "$T/mcp.codex" "$T/mcp.codex.err")"
task="${TC[*]}"
( cd "$ws" && printf '%s' "$task" | env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole HOME="$T/home-codex" "$ws/.codex/oneiron-seat" \
    python3 -I -c 'import sys; d = sys.stdin.read(); open(sys.argv[1], "w").write(d); print("stand-in codex read its brief of %d lines" % len(d.splitlines()))' "$T/handed.codex" ) \
  > "$T/run.codex" 2> "$T/run.codex.err" || red "4 harness: the wrapper around the stand-in exited non-zero: $(first "$T/run.codex.err" "$T/run.codex")"
# the stand-in keeps what it was handed in a file and says one short line: its turn holds no copy of the recall's words
shows "$T/handed.codex" "4 harness" || red "$WHY"
room_of a "$T/room.4" || red "4 harness: $WHY"
python3 -I -c '
import json, sys
for t in json.load(open(sys.argv[1])):
    text = "\n".join(m.get("text") or "" for m in t["messages"])
    if t["row"]["author"] == sys.argv[2] and t["end"] == "Complete" and "stand-in codex read its brief" in text:
        sys.exit(0)
sys.exit(1)' "$T/room.4" "$P" || red "4 harness: the codex session's turn is not kept Complete by ${P:0:12} in its room: $(first "$T/run.codex.err")"
echo "4 harness: green (the codex kit the Owner issued for ${P:0:12} with $vouched; the codex kit's MCP entry answered people_read as ${P:0:12}; its wrapper's recall showed the same plan, decision and three turns; its turn kept in the same room by ${P:0:12})"
ACTS="$ACTS; 4 codex kit the Owner issued (its own key folder) as ${P:0:12}, the same recall"

# ---- 5 other: another seat reads none of the resident's held notes
attach "$OTHER" > "$T/attach.other" 2>&1 || red "5 other: the seat $OTHER was not attached: $WHY"
O=$LEAD; PLACE_O=$COMPANY; ROOM_O=$ROOM; KO=$KA
[ "$O" != "$P" ] && [ "$PLACE_O" != "$PLACE_R" ] && [ "$ROOM_O" != "$ROOM_R" ] || red "5 other: $OTHER has no person, place and room of its own"
as_o() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KO" ONEIRON_PLACE="$PLACE_O" ONEIRON_ROOM="$ROOM_O" \
  ONEIRON_SESSION="other-$W" timeout "${M1_CALL_SECS:-60}" "$PA" --as "$KO" "$@" ); }
words="lighthouses ledger night watches morning $W plan decision ${TA[*]}"
as_o hook start --session "other-$W" --query "$words" > "$T/o.start" 2> "$T/o.start.err" || red "5 other: hook start exited non-zero: $(first "$T/o.start.err")"
leaks=""
for x in "${NOTES[@]}"; do grep -qF -- "$x" "$T/o.start" && leaks="$leaks recall:${x:0:12}"; done
grep -qF -- "the resident's plan $W" "$T/o.start" && leaks="$leaks recall:title"
reads=""
for at in own resident; do
  pl=$PLACE_O; [ $at = own ] || pl=$PLACE_R
  as_o call notes.find --place "$pl" "$(fill "$M1_FIND" WORDS "lighthouses ledger night watches $W")" > "$T/o.find.$at" 2> "$T/o.find.$at.err"; rf=$?
  as_o call notes.list --place "$pl" "$M2_NOTES" > "$T/o.list.$at" 2> "$T/o.list.$at.err"; rl=$?
  for x in "${NOTES[@]}"; do cat "$T/o.find.$at"* "$T/o.list.$at"* | grep -qF -- "$x" && leaks="$leaks $at:${x:0:12}"; done
  [ $at = own ] && { [ $rf = 0 ] && [ $rl = 0 ] || red "5 other: notes.find or notes.list at its own place was refused: $(first "$T/o.find.own.err" "$T/o.list.own.err")"; }
  reads="$reads at the $at place notes.find $([ $rf = 0 ] && echo answered || echo refused) and notes.list $([ $rl = 0 ] && echo answered || echo refused);"
done
[ -z "$leaks" ] || red "5 other: the seat $OTHER read the resident's held notes:$leaks"
echo "5 other: green (the seat $OTHER ${O:0:12}, its own place and room: its hook start asked with the notes' own words recalled none of them;$reads none of the resident's notes)"
ACTS="$ACTS; 5 other seat ${O:0:12} reads none of the held notes"

# ---- 6 upgrade: the program replaced under the standing vault
KA=$K1; KB=$TB/lead-$NAME; LEAD=$P; COMPANY=$PLACE_R; ROOM=$ROOM_R
snapshot() {  # snapshot <out>: person, place, room, notes and turns as the resident reads them, one JSON
  as_res "$K1" "snap-$W" call people.read --place "$PLACE_R" null > "$T/snap.people" 2> "$T/snap.people.err" || { WHY="people.read: $(first "$T/snap.people.err")"; return 1; }
  notes_of a "$T/snap.notes" && room_of a "$T/snap.room" || return 1
  python3 -I - "$(actor "$T/snap.people")" "$PLACE_R" "$ROOM_R" "$T/snap.notes" "$T/snap.room" > "$1" <<'PY'
import hashlib, json, sys
person, place, room, notes, turns = sys.argv[1], sys.argv[2], sys.argv[3], json.load(open(sys.argv[4])), json.load(open(sys.argv[5]))
n = sorted((x["note"], x["kind"], x["title"], json.dumps(x.get("version"), sort_keys=True), x["writer"]) for x in notes)
t = sorted((x["turn"], x["end"], x["row"]["author"], hashlib.sha256("\n".join(m.get("text") or "" for m in x["messages"]).encode()).hexdigest()) for x in turns)
print(json.dumps({"person": person, "place": place, "room": room, "notes": n, "turns": t}, sort_keys=True))
PY
}
snapshot "$T/before" || red "6 upgrade: the read before: $WHY"
sha_old=$(sha256sum "$PA" | cut -c1-12)
stop_a; stop_b
mv "$T/bin/oneiron" "$T/bin/oneiron.old" && cp "$NEW" "$T/bin/oneiron.new" && mv "$T/bin/oneiron.new" "$T/bin/oneiron" || red "6 upgrade: the program was not replaced"
start_a --peer "$B_MACHINE=$(peer_door_of_b)" || red "6 upgrade: A did not start on the new program: $WHY"
start_b --peer "$A_MACHINE=$(peer_door_of_a)" || red "6 upgrade: B did not start on the new program: $WHY"
ask "\`status\` on A after the upgrade" "$T/a.changed" oa status || red "6 upgrade: $WHY"
taken=""
for pack in $(python3 -I -c 'import json, sys; print(" ".join(c["pack"] for c in json.load(open(sys.argv[1])).get("packs_changed") or []))' "$T/a.changed"); do
  ask "\`accept-upgrade $pack\`" "$T/a.accept.$pack" oa accept-upgrade "$pack" && [ "$(jget "$T/a.accept.$pack" answer)" = done ] || red "6 upgrade: the Owner's accept-upgrade of $pack: ${WHY:-$(first "$T/a.accept.$pack")}"
  taken="$taken $pack"
done
[ -z "$taken" ] || sleep "${M1_TURN_SECS:-2}"
speaks a 60 && speaks b 60 || red "6 upgrade: the resident's key after the upgrade: $WHY"
snapshot "$T/after" || red "6 upgrade: the read after: $WHY"
cmp -s "$T/before" "$T/after" || red "6 upgrade: person, place, room, notes or turns read otherwise after the upgrade: before $(head -c 300 "$T/before"); after $(head -c 300 "$T/after")"
S3=resident-after-upgrade-$W
as_res "$K1" "$S3" hook start --session "$S3" --query "${TD[*]}" > "$T/s3.start" 2> "$T/s3.start.err" || red "6 upgrade: hook start exited non-zero: $(first "$T/s3.start.err")"
shows "$T/s3.start" "6 upgrade" || red "$WHY"
printf 'asked: %s\ndone and said: the session after the upgrade read its recall\n' "${TD[*]}" | as_res "$K1" "$S3" hook end --session "$S3" > /dev/null 2>&1
nn=$(python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(len(d["notes"]), len(d["turns"]))' "$T/after")
echo "6 upgrade: green (bin/oneiron ${sha_old} kept as bin/oneiron.old and $(sha256sum "$PA" | cut -c1-12) put in its place, A and B started on it, packs taken:${taken:- none}; person ${P:0:12}, place, room, ${nn% *} notes and ${nn#* } turns read the same; session $S3's recall showed the plan, the decision and the three turns)"
ACTS="$ACTS; 6 upgrade, the same person ${P:0:12}"
echo "resident carries over: green: $ACTS; the one person $P through all six acts; the other seat $OTHER ${O:0:12} read none of the resident's held notes (recall, notes.find, notes.list)"
