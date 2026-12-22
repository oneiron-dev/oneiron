#!/usr/bin/env bash
# check_company_attach.sh: A NEW COMPANY COMES INTO THE VAULT AS A CHILD PROJECT, BY ATTACH AND BY THE MOVE THAT CALLS IT
# (row company-at-attach-and-move).
#   bash tools/m3/check_company_attach.sh
# LOCAL AND OFFLINE: no vault is served, no program, harness or model runs and no other machine is reached. The move
# library (tools/m3/move_company_in.sh) is sourced and its own attach is called. What stands in: the door, a program of
# this check's that writes down every call, keeps the vault's people, cards, projects, rooms, Grants and notes in a file,
# answers in the landed shapes (project-frame as the row gives it) and refuses what the door refuses; machine B, a folder
# here; pack_in, which finds every pack in force; and speaks, which asks that door once. That door answers a named call told
# again as the Gate does (core-gate, commit/call_key.rs): the same request has its first answer and does nothing, another
# request under the name is refused, and a refusal keeps no name. The cases, a line each:
#   fresh     a fresh name: the door sees the agent invited and accepted, a card for a child of the root project led by it,
#             the start signed for that card, its room linked and the agent added to it, and the role member At the child;
#             the record names that person, project, place and room, each once. No id is drawn and no room is made;
#   again     attach told again: the same names from the record, whose bytes stand, and no word of the Owner's;
#   old       a record of before, which names no project: read as it is, its bytes stand;
#   stopped   an attachment whose every act in turn is refused, one whose every answer in turn is lost, and one whose every
#             call in turn is lost before it: each try is red, the next goes on, and at the end one person, invited once,
#             leads one project, started from the one card proposed, with one room and one role;
#   reply     company_home alone, the answer to its card lost: the next try, which names fewer helpers, has that same card.
#             A card the door refused is asked for with other helpers. An invitation that is over is followed by one more,
#             and a home begun anew, its stages moved away, has a new person;
#   wrong     another project, place, world or room than the one asked for, a start with no room and a held start: red by
#             name, with no Grant given and no record;
#   unproved  an accept that says done and names nobody or another, a link that names no room or no project, an add whose
#             roster is another room's, no room's, without members or without the person: red, and no stage is kept for it;
#   enrolment B's key refused after A's was enrolled: red; the folders moved away, the next try has the same person,
#             project and room, one role, and a new name for the new key's call;
#   table     the second role at the lane's table, once, though the try after it was stopped. Once it is asked for, given or
#             its answer lost, a try that names another table or none is red and names the first; one refused is let go;
#   names     the companies orchard.stages and orchard beside one another, whichever comes first; no name holds a /; a file
#             of stages left under its name of before goes on;
#   helpers   company_home alone for a person attached before, with two helpers: one card, one project, one room with all of
#             them in it, no Grant and no person made; told again it says the same; a stranger to the card is refused. From
#             the record a helper is one who is in the room and on the project, and neither alone is enough;
#   move      the move in, the way back and the move in again: what they keep in the record is added after its lines, which
#             stand; the start line names the child's place and room.
# The last line is "company attachment green", or "company attachment red: <the first answer not expected>". Exit 0, 1, 2.
set -uo pipefail
umask 077
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
red() { echo "company attachment red: $1"; exit 1; }
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
KEEP=$(mktemp -d /tmp/m3-company-attach.XXXXXX) || red "no throwaway folder"
trap 'rm -rf "$KEEP"' EXIT
unset HARNESS VAULT_HOST M2_ALSO_AT ONEIRON_MODEL
# shellcheck source=move_company_in.sh
. "$ROOT/tools/m3/move_company_in.sh" || red "the move library was not sourced"
# shellcheck source=move_company_back.sh
. "$ROOT/tools/m3/move_company_back.sh" || red "the way back was not sourced"

# ---- THE STAND-IN DOOR: door.py <vault folder> <owner | lead <key folder>> <the program's words>
cat > "$KEEP/door.py" <<'PY'
import hashlib, json, os, sys
folder, words = sys.argv[1], sys.argv[2:]
kept = os.path.join(folder, "vault.json")
v = json.load(open(kept))
who = words.pop(0)
key = words.pop(0) if who == "lead" else None

def save():
    with open(kept + ".new", "w") as f: json.dump(v, f)
    os.replace(kept + ".new", kept)
def new(what):
    v["n"] += 1
    return "01" + hashlib.sha256(f"{what} {v['n']}".encode()).hexdigest()
def refuse(word, why):
    save()
    print(json.dumps({"code": 1, "data": {"receipt": None, "why": why, "word": word}, "message": why}))
    sys.exit(f"refused ({word}): {why}")
def usage(why):
    save()
    print("usage: " + why, file=sys.stderr); sys.exit(2)
def place(project): return {"world": v["world"], "facet": "Whole", "relationship": "Whole", "project": {"One": project}}
def roster(room): return {"of": room, "members": [{"who": p, "window": {"from": None, "until": None}, "role": None} for p in v["rooms"][room]["in"]]}
def in_vault(*people):
    for p in people:
        if p not in v["people"]: refuse("project.not_in_the_vault", f"{p[:12]} is not in the vault")
def room_here(room, at):
    if room not in v["rooms"] or v["rooms"][room]["at"] != at: refuse("scope.no_such_room", "no such room at this place")
def frame(card):
    if card not in v["cards"]: refuse("project.card_missing", "no such card")
    project = "01" + hashlib.sha256(("birth " + card).encode()).hexdigest()
    signed = {"card": card, "signed": {"project": project, "signer": v["owner"]}}
    return {"args_raw": json.dumps(signed, sort_keys=True).encode().hex(), "place": place(project), "project": project}

verb = words[1] if words[0] == "call" else " ".join(words[:2]) if words[0] == "key" else words[0]
rest, given = words[2:] if words[0] in ("call", "key") else words[1:], {}
if words[0] == "call":
    left, rest = rest, []
    while left:
        w = left.pop(0)
        if w in ("--place", "--call", "--args-raw", "--stdin"): given[w[2:]] = left.pop(0)
        else: rest.append(w)
args = json.loads(rest[0]) if rest and rest[0][:1] in "{[\"n" else None
at = json.loads(given["place"]) if "place" in given else None
actor = v["owner"]
if key is not None:
    actor = v["keys"].get(open(os.path.join(key, "key")).read())
v["calls"].append({"who": who, "verb": verb, "args": args, "at": at, "raw": given.get("args-raw"), "call": given.get("call")})
if actor is None: refuse("people.key_not_bound", "the key speaks for nobody")
if key is not None and not any(g["holder"]["id"] == actor and g["reach"] == {"At": at} for g in v["grants"]):
    refuse("grant.none", "no Grant reaches this place")

# a fault of this check's: refuse it, hold it, lose the call before it is done (drop), do it and lose the answer, or do it
# and say something else: other fields (say) or another output (out)
fault = next((f for f in v["faults"] if f["verb"] == (verb + " card" if verb == "project-frame" and args else verb)), None)
if fault: v["faults"].remove(fault)
do = fault["do"] if fault else None
if do == "refuse": refuse("check.refused", "refused by this check")
if do == "drop": v["calls"].pop(); save(); sys.exit(124)
receipt = {"actor": {"id": actor, "kind": "Person"}, "changed": [], "end": "Done", "verb": verb}
if do == "hold":
    save(); print(json.dumps({"answer": "held", "output": None, "receipt": dict(receipt, end="Held")})); sys.exit(0)

# a call told again by its name: its first answer, and nothing is done
request = [verb, args, given.get("args-raw"), at, actor]
named = v["named_calls"].get(given.get("call"))
if named and named["request"] != request: refuse("gate.call_id_reused", "the call id was used for another request")

if named: out = named["out"]
elif verb == "id": out = dict(place(None), world=new("world"), project="Whole")
elif verb == "project-frame": out = frame(args["card"]) if args else {"place": place(v["root"]), "project": v["root"]}
elif verb == "key new":
    if rest[1:2] != ["--person"]: usage("key new <folder> --person <person>")
    os.makedirs(rest[0])
    raw = json.dumps({"key": new("key"), "person": rest[2]}).encode().hex()
    open(os.path.join(rest[0], "key"), "w").write(raw)
    out = {"args_raw": raw, "enrol_key": {"person": rest[2]}, "folder": rest[0], "key": raw[:16]}
elif verb == "people.invite":
    if args != {"kind": "Agent", "label": args["label"], "lasts": 86400000, "by_link": False, "asks_account": False}: refuse("door_frame", "another invitation")
    out = {"invitation": new("invitation"), "person": new("person")}
    v["invited"][out["invitation"]] = [out["person"], args["label"]]
elif verb == "people.accept":
    asked = v["invited"].get(args["invitation"]) or refuse("people.invitation_unknown", "no such invitation")
    if asked[0] in v["people"]: refuse("people.invitation_closed", "the invitation is closed")
    out = asked[0]; v["people"][out] = asked[1]
elif verb == "people.read": out = {"labels": [], "people": [[p, "Human" if p == v["owner"] else "Agent"] for p in v["people"]]}
elif verb == "people.enrol_key":
    if "call" not in given: refuse("check.unnamed", "an enrolment is told under a name")
    person = json.loads(bytes.fromhex(given["args-raw"]))["person"]
    if key is not None and person != actor: refuse("people.not_yours", "another person's key")
    v["keys"][given["args-raw"]] = person; out = None
elif verb == "project.propose":
    card = args["card"]
    in_vault(args["shown_to"], card["lead"], *card["board"], *card["members"])
    if any(p not in v["projects"] for p in card["parents"]): refuse("project.unknown_project", "no such parent")
    out = new("card"); v["cards"][out] = args
elif verb == "project.start":
    card = json.loads(bytes.fromhex(given["args-raw"]))["card"]
    born = frame(card)
    if born["args_raw"] != given["args-raw"]: refuse("project.bad_signature", "not the birth of this card")
    if born["project"] not in v["projects"]:
        v["projects"][born["project"]] = {"card": card, "room": new("room")}
        v["rooms"][v["projects"][born["project"]]["room"]] = {"at": born["place"], "in": [v["owner"]], "linked": None}
    out = {"home_room": v["projects"][born["project"]]["room"], "project": born["project"]}
elif verb == "project.read_seats":
    born = v["projects"].get(args)
    out = {k: v["cards"][born["card"]]["card"][k] for k in ("lead", "board", "members", "parents")} if born else None
elif verb == "scope.make_room":
    out = new("room"); v["rooms"][out] = {"at": at, "in": [v["owner"]], "linked": None}
elif verb == "scope.link_room_project":
    room_here(args["room"], at)
    if args["project"] not in v["projects"]: refuse("project.unknown_project", "no such project")
    v["rooms"][args["room"]]["linked"] = args["project"]; out = args
elif verb == "scope.add_to_room":
    room_here(args["room"], at); in_vault(args["who"])
    if args["who"] in v["rooms"][args["room"]]["in"]: refuse("register.no_such_move", "no move Add from In to In")
    v["rooms"][args["room"]]["in"].append(args["who"]); out = roster(args["room"])
elif verb == "scope.read_roster":
    room_here(args["of"], at); out = roster(args["of"])
elif verb == "notes.kind.register":
    if [at, args["kind"]] not in v["kinds"]: v["kinds"].append([at, args["kind"]])
    out = args["kind"]
elif verb == "grant.give_role":
    in_vault(args["holder"]["id"]); v["grants"].append(args); out = None
elif verb == "machine.name_agent": out = None
elif verb == "notes.create":
    out = {"note": new("note")}
    v["notes"].insert(0, dict(args, note=out["note"], writer=actor, written=1, version={"heads": []}, at=at))
elif verb == "notes.list": out = [{k: n[k] for k in ("note", "kind", "title", "writer", "written", "version")} for n in v["notes"] if n["at"] == at]
elif verb == "notes.brief.view": out = next({"text": n["text"]} for n in v["notes"] if n["note"] == args["note"])
elif verb == "talk.read.room":
    room_here(args["room"], at); out = {"head": None, "next_after": None, "turns": []}
else: usage("no such verb of the stand-in door: " + verb)

if given.get("call") and not named: v["named_calls"][given["call"]] = {"request": request, "out": out}
save()
if do == "lose": sys.exit(124)
if do == "say":
    out = fault["out"] if "out" in fault else {k: x for k, x in dict(out, **fault["say"]).items() if x is not None}
print(json.dumps({"answer": "done", "output": out, "receipt": receipt} if words[0] == "call" else out))
PY

# ---- WHAT THE CHECK JUDGES: judge.py <vault folder> <FA> <what> ...; the first thing not as it should be, and exit 1
cat > "$KEEP/judge.py" <<'PY'
import json, os, sys
folder, fa, what, name = sys.argv[1:5]
v = json.load(open(os.path.join(folder, "vault.json")))
calls = v["calls"]
def need(ok, why):
    if not ok: sys.exit(why)
def lines(file): return open(os.path.join(fa, file)).read().splitlines()
verbs = [c["verb"] for c in calls]
need("id" not in verbs, "an id was drawn")
need("scope.make_room" not in verbs, "a room was made beside the project's own")

def home(name, *others):
    """The one home of <name>: its project, its place, its room and the person who leads it, as the vault has them."""
    began = {p: x for p, x in v["projects"].items() if x and v["cards"][x["card"]]["card"]["name"] == name}
    need(len(began) == 1, f"{name} has {len(began)} started projects")
    (project, born), = began.items()
    cards = [c for c, x in v["cards"].items() if x["card"]["name"] == name]
    need(cards == [born["card"]], f"{len(cards)} cards were proposed for {name}, not the started one alone")
    asked = v["cards"][born["card"]]
    lead = asked["card"]["lead"]
    need(asked == {"shown_to": v["owner"], "card": {"name": name, "goal": None, "lead": lead, "board": [v["owner"]], "members": [lead, *others],
        "parents": [v["root"]], "world": v["world"], "slice": {"places": None, "powers": None}}}, f"the card is {asked}")
    place = {"world": v["world"], "facet": "Whole", "relationship": "Whole", "project": {"One": project}}
    rooms = [r for r in v["rooms"] if v["rooms"][r]["at"] == place]
    need(rooms == [born["room"]], f"{len(rooms)} rooms stand at the home of {name}")
    room = v["rooms"][born["room"]]
    need(room["linked"] == project, "the room is not linked to its project")
    need(room["in"] == [v["owner"], lead, *others], f"the room holds {room['in']}")
    return lead, project, place, born["room"]

if what in ("attached", "fresh"):
    lead, project, place, room = home(name)
    need([p for p, label in v["people"].items() if label == name] == [lead], f"{name} is not one person, the lead of its project")
    invited = [p for p, label in v["invited"].values() if label == name]
    need(invited == [lead], f"{len(invited)} invitations were made for {name}, not the lead's alone")
    table = json.loads(sys.argv[6]) if len(sys.argv) > 6 else None
    roles = [g for g in v["grants"] if g["holder"]["id"] == lead]
    role = lambda at: {"holder": {"kind": "Person", "id": lead}, "role": "member", "reach": {"At": at}}
    need(roles == [role(place)] * int(sys.argv[5]) + ([role(table)] if table else []), f"the lead's roles are {roles}")
    need(sorted(k for at, k in v["kinds"] if at == place) == ["decision", "plan", "result"], "the three kinds are not at the home")
    record = [l.split("=", 1) for l in lines(f"lead-{name}.made")]
    keys = ["company", "person", "project", "place", "room", "made_at"] + (["table"] if table else [])
    need([k for k, _ in record] == keys, f"the record's lines are {[k for k, _ in record]}")
    record = dict(record)
    need([record["company"], record["person"], record["project"], record["room"]] == [name, lead, project, room], f"the record says {record}")
    need(json.loads(record["place"]) == place and " " not in record["place"], f"the record's place is {record['place']}")
    made = [dict(l.split("=", 1) for l in lines(f)) for f in os.listdir(fa) if f.startswith("lead-") and f.endswith(".made")]
    need(sorted(lines("places")) == sorted(m["place"] for m in made) and sorted(lines("rooms")) == sorted(f"{m['room']} {m['place']}" for m in made),
        "places and rooms do not hold each home that has a record, once")
    for left in (f".stages/{name}.stages", f"lead-{name}.stages"):
        need(not os.path.isfile(os.path.join(fa, left)), "the stages are left behind the record")
    print(lead, project, room, record["place"])
if what == "fresh":
    # what the door saw, in its order, each once
    acts = ["people.invite", "people.accept", "project.propose", "project.start", "scope.link_room_project", "scope.add_to_room", "grant.give_role"]
    need([x for x in verbs if x in acts] == acts, f"the door saw {verbs}")
    seen = {c["verb"]: c for c in calls if c["verb"] in acts}
    signed = json.loads(bytes.fromhex(seen["project.start"]["raw"]))
    need(signed == {"card": v["projects"][project]["card"], "signed": {"project": project, "signer": v["owner"]}}, f"the start was signed as {signed}")
    need(seen["scope.link_room_project"]["args"] == {"room": room, "project": project} and seen["scope.link_room_project"]["at"] == place, "the link is another's")
    need(seen["scope.add_to_room"]["args"] == {"room": room, "who": lead, "history": "Full", "role": None} and seen["scope.add_to_room"]["at"] == place, "the add is another's")
    need({c["call"] for c in calls if c["call"] and c["verb"] == "people.enrol_key"} == {f"m2-attach-{name}-{lead[:12]}", f"m2-attach-{name}-b-{lead[:12]}"}, "the enrolments' names changed")
    # the acts that would make a second thing when told again have a name each, one mark in the three; no other call has one
    named = {c["verb"]: c["call"] for c in calls if c["call"] and c["verb"] != "people.enrol_key"}
    mark = named.get("people.invite", "").removeprefix(f"m2-attach-{name}-").removesuffix("-invite")
    need(mark and named == {x: f"m2-attach-{name}-{mark}-{act}" for x, act in (("people.invite", "invite"), ("project.propose", "propose"), ("grant.give_role", "member"))},
        f"the names of the acts are {named}")
if what == "home":
    _, project, place, room = home(name, *sys.argv[5:])
    print(project, room, json.dumps(place, separators=(",", ":")))
if what == "unmade":
    need(not v["grants"], f"a Grant was given: {v['grants']}")
    need(not os.path.exists(os.path.join(fa, f"lead-{name}.made")), "a record was written")
PY

# ---- THE STAND-INS OF THE LIBRARY'S OWN FUNCTIONS, and a vault for each case
M1_HOST_B=""; WHY=""
owner() { python3 -I "$KEEP/door.py" "$V" owner "$@"; }
oa() { owner "$@"; }
ob() { owner "$@"; }
lead_a() { python3 -I "$KEEP/door.py" "$V" lead "$KA" "$@"; }
lead_b() { python3 -I "$KEEP/door.py" "$V" lead "$KB" "$@"; }
pack_in() { :; }
speaks() {
  "lead_$1" call people.read --place "$COMPANY" null > "$T/$1.speaks" 2> "$T/$1.speaks.err" && [ "$(actor "$T/$1.speaks")" = "$LEAD" ] && return 0
  WHY="the lead's key does not speak on ${1^^}: $(first "$T/$1.speaks.err" "$T/$1.speaks")"; return 1
}
# vault <case>: a new vault, with nobody in it but the Owner, and its folders on A and B; CASE names it in a red line
vault() {
  CASE=$1; V=$KEEP/$1; T=$V/t; FA=$V/a; TB=$V/b; mkdir -p "$T" "$FA" "$TB" || red "$CASE: no folder"
  PA=$FA/bin/oneiron; SEAT_A=$FA.seats; SEAT_B=$TB.seats; PB=$TB/bin/oneiron
  OWNER=01$(printf 'a%.0s' {1..64}); A_MACHINE=01$(printf 'b%.0s' {1..64}); B_MACHINE=01$(printf 'c%.0s' {1..64})
  LEAD=""; PROJECT=""; COMPANY=""; ROOM=""; WHY=""; JUDGED=""
  python3 -I -c 'import json, sys
root = "01" + "d" * 64
json.dump({"n": 0, "owner": sys.argv[1], "world": "01" + "e" * 64, "root": root, "people": {sys.argv[1]: "the Owner"}, "projects": {root: None}, "invited": {}, "cards": {},
  "rooms": {}, "kinds": [], "grants": [], "keys": {}, "named_calls": {}, "notes": [], "calls": [], "faults": []}, open(sys.argv[2], "w"))' "$OWNER" "$V/vault.json" || red "$CASE: no vault"
}
# faults <json list>: what the door does wrong next, each once, at its verb; told: how many calls the Owner has made
faults() { python3 -I -c 'import json, sys
v = json.load(open(sys.argv[1])); v["faults"] = json.loads(sys.argv[2]); json.dump(v, open(sys.argv[1], "w"))' "$V/vault.json" "$1" || red "$CASE: no faults set"; }
told() { python3 -I -c 'import json, sys; print(sum(c["who"] == "owner" for c in json.load(open(sys.argv[1]))["calls"]))' "$V/vault.json"; }
# judge <what> <company> ...: JUDGED, what the vault and the record were found to hold
judge() { JUDGED=$(python3 -I "$KEEP/judge.py" "$V" "$FA" "$@" 2> "$KEEP/said") || red "$CASE: $(cat "$KEEP/said")"; }
same() { [ "$2" = "$3" ] || red "$CASE: $1: '$2', not '$3'"; }
# stops <company> <words of the red answer>: attach is red with those words, and no record is written
stops() {
  WHY=""; attach "$1" 2>> "$T/said" && red "$CASE: attach was green where '$2' was to stop it"
  [[ "$WHY" = *"$2"* ]] || red "$CASE: attach was stopped by '$WHY', not by '$2'"
  [ ! -e "$FA/lead-$1.made" ] || red "$CASE: a stopped attachment left a record"
}
# goes <company>: attach is green
goes() { WHY=""; attach "$1" 2>> "$T/said" || red "$CASE: $WHY"; }
# kept <company> <stage>: the company's stages, in the folder they have to themselves, hold a line of that stage
kept() { grep -q "^$2=." "$FA/.stages/$1.stages"; }
# admit <name>: a person already in the vault, as SOMEONE
admit() {
  owner call people.invite "{\"kind\":\"Agent\",\"label\":\"$1\",\"lasts\":86400000,\"by_link\":false,\"asks_account\":false}" > "$T/admit" || red "$CASE: $1 was not invited"
  SOMEONE=$(jget "$T/admit" person) && owner call people.accept "{\"invitation\":\"$(jget "$T/admit" invitation)\"}" > "$T/admit" || red "$CASE: $1 was not let in"
}

# ---- fresh, again
vault fresh; goes orchard
judge fresh orchard 1
same "what attach set" "$LEAD $PROJECT $ROOM $COMPANY" "$JUDGED"
echo "fresh: a child project of the root led by ${LEAD:0:12}, the start signed, its room linked with the lead in it, the role member At it, and the record of them"
cp "$FA/lead-orchard.made" "$T/record"; n=$(told); PROJECT=stale; LEAD=""; COMPANY=""; ROOM=""
goes orchard
same "what attach told again set" "$LEAD $PROJECT $ROOM $COMPANY" "$JUDGED"
cmp -s "$FA/lead-orchard.made" "$T/record" || red "again: the record changed"
same "the Owner's calls" "$(told)" "$n"
echo "again: the same names from the record, and no word of the Owner's"

# ---- old
vault old; admit grove
at="{\"world\":\"01$(printf 'f%.0s' {1..64})\",\"facet\":\"Whole\",\"relationship\":\"Whole\",\"project\":\"Whole\"}"
printf 'company=grove\nperson=%s\nplace=%s\nroom=oldroom\nmade_at=2026-12-01 10:00:00\ncarried=n1 PLAN.md:0123456789abcdef\n' "$SOMEONE" "$at" > "$FA/lead-grove.made"
owner call grant.give_role "$(fill "$M2_ROLE" PERSON "$SOMEONE" PLACE "$at")" > "$T/out" && owner key new "$FA/lead-grove" --person "$SOMEONE" > "$T/key" \
  && owner call people.enrol_key --call old --args-raw "$(jget "$T/key" args_raw)" > "$T/out" && cp -R "$FA/lead-grove" "$TB/lead-grove" || red "old: no attachment of before"
cp "$FA/lead-grove.made" "$T/record"; n=$(told); PROJECT=stale
goes grove
same "what the old record sets" "$LEAD $PROJECT $ROOM $COMPANY" "$SOMEONE  oldroom $at"
cmp -s "$FA/lead-grove.made" "$T/record" || red "old: the record changed"
same "the Owner's calls" "$(told)" "$n"
echo "old: a record that names no project is read as it is"

# ---- helpers: that same person of before is given a home, with two helpers who are in the vault already
person=$SOMEONE; admit pruner; one=$SOMEONE; admit picker; two=$SOMEONE; admit stranger; n=$(told); CASE=helpers
company_home grove "$person" "$one" "$two" "$one" || red "helpers: $WHY"
judge home grove "$one" "$two"
same "the home" "$PROJECT $ROOM $COMPANY" "$JUDGED"
had="$PROJECT $ROOM $COMPANY"; m=$(told)
company_home grove "$person" "$two" && company_home grove "$person" || red "helpers: told again: $WHY"
same "the home told again" "$PROJECT $ROOM $COMPANY" "$had"
same "the Owner's calls told again" "$(told)" "$m"
company_home grove "$person" "$SOMEONE" && red "helpers: a stranger to the card came into the home"
company_home grove "$one" && red "helpers: another person was given the home"
same "the home after a refusal" "$PROJECT $ROOM $COMPANY" "$had"
python3 -I -c 'import json, sys
v = json.load(open(sys.argv[1])); since = [c["verb"] for c in v["calls"] if c["who"] == "owner"][int(sys.argv[2]):]
sys.exit(0 if since == ["project-frame", "project.propose", "project-frame", "project.start", "scope.link_room_project"] + ["scope.add_to_room"] * 3 else " ".join(since))' \
  "$V/vault.json" "$n" 2> "$KEEP/said" || red "helpers: the Owner's calls were $(cat "$KEEP/said")"
cmp -s "$FA/lead-grove.made" "$T/record" || red "helpers: company_home wrote into the old record"
# a record that names the home stands for it, with no stages beside it: no second home, and a helper is who is in its room
# and on its project
sed -i "s|^place=.*|project=$PROJECT\nplace=$COMPANY|; s|^room=.*|room=$ROOM|" "$FA/lead-grove.made"; rm "$FA/.stages/grove.stages" || red "helpers: no stages"; PROJECT=""
company_home grove "$person" "$one" || red "helpers: from the record: $WHY"
same "the home from its record" "$PROJECT $ROOM $COMPANY" "$had"
company_home grove "$person" "$SOMEONE" && red "helpers: a stranger came into the home in the record"
company_home grove "$one" && red "helpers: the home in the record was given to another person"
judge home grove "$one" "$two"
# neither the room alone nor the project alone makes a helper: the stranger is let into the room, and a helper is out of it
owner call scope.add_to_room --place "$COMPANY" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$SOMEONE")" > "$T/out" || red "helpers: the stranger was not let into the room"
company_home grove "$person" "$SOMEONE" && red "helpers: one who is in the room alone, and not on the project, was taken for a helper of the home"
[[ "$WHY" = *"do not show ${SOMEONE:0:12} as a member"* ]] || red "helpers: the one in the room alone was refused by '$WHY'"
company_home grove "$person" "$one" "$two" || red "helpers: from the record, both: $WHY"
for says in null '{}' "{\"members\":\"$one\"}"; do
  faults "[{\"verb\":\"project.read_seats\",\"do\":\"say\",\"out\":$says}]"
  company_home grove "$person" "$one" && red "helpers: seats that read $says showed a helper on the project"
done
python3 -I -c 'import json, sys
v = json.load(open(sys.argv[1])); v["rooms"][sys.argv[2]]["in"].remove(sys.argv[3]); json.dump(v, open(sys.argv[1], "w"))' "$V/vault.json" "$ROOM" "$two" || red "helpers: no helper to take out of the room"
company_home grove "$person" "$two" && red "helpers: one who is on the project alone, and not in the room, was taken for a helper of the home"
echo "helpers: one card, one project and one room for the person and both helpers, no Grant and nobody made; told again the same, a stranger to it refused, and so is one in the room alone or on the project alone"

# ---- stopped: every act of the home in turn refused, then every answer in turn lost
acts='people.invite people.accept project-frame project.propose project-frame_card project.start scope.link_room_project scope.add_to_room notes.kind.register grant.give_role machine.name_agent'
each() { python3 -I -c 'import json, sys; print(json.dumps([{"verb": x.replace("_card", " card"), "do": sys.argv[1]} for x in sys.argv[2].split()]))' "$1" "$acts"; }
vault refused; faults "$(each refuse)"
for act in $acts; do stops vineyard "check.refused"; [[ "$WHY" = *"${act%_card}"* ]] || red "refused: '$WHY' does not name $act"; done
goes vineyard; judge attached vineyard 1
# a lost accept or add is seen in the vault's own people and roster; a lost invitation, card or Grant is told again by its
# name and is not done twice: one invitation, one card, which is the one started, and one Grant
vault lost; faults "$(each lose)"
for act in $acts; do
  [ "$act" != scope.add_to_room ] || continue
  stops vineyard "gave exit 124"; [[ "$WHY" = *"${act%_card}"* ]] || red "lost: '$WHY' does not name $act"
done
goes vineyard; judge attached vineyard 1
# the call lost before its act looks the same from here: the next try is the one that does it
vault unheard; faults "$(each drop)"
for act in $acts; do stops vineyard "gave exit 124"; [[ "$WHY" = *"${act%_card}"* ]] || red "unheard: '$WHY' does not name $act"; done
goes vineyard; judge attached vineyard 1
echo "stopped: after a refusal, a lost answer and a lost call of each act in turn, one person, invited once, leads one project, started from the one card proposed, with one room and one role"

# ---- reply: the card of a home with two helpers is proposed and its answer is lost
vault reply; admit grove; person=$SOMEONE; admit pruner; one=$SOMEONE; admit picker; two=$SOMEONE; admit stranger
faults '[{"verb":"project.propose","do":"lose"}]'
company_home grove "$person" "$one" "$two" && red "reply: a card whose answer was lost was taken as read"
company_home grove "$person" "$SOMEONE" && red "reply: a stranger to the card whose answer was lost came into the home"
company_home grove "$person" "$one" || red "reply: told again with one of the two helpers: $WHY"
company_home grove "$person" "$one" "$two" || red "reply: told again with both: $WHY"
judge home grove "$one" "$two"
# a card the door refused was not made: the next try may ask for other helpers
vault refusal; admit grove; person=$SOMEONE; admit pruner
company_home grove "$person" "01$(printf '8%.0s' {1..64})" && red "reply: one who is not in the vault came into the home"
[[ "$WHY" = *project.not_in_the_vault* ]] || red "reply: one who is not in the vault was refused by '$WHY'"
company_home grove "$person" "$SOMEONE" || red "reply: after a card that was refused: $WHY"
judge home grove "$SOMEONE"
# an invitation that is over is followed by one more, with a name of its own: the answer to it may be lost too
vault over; faults '[{"verb":"people.accept","do":"refuse"}]'; stops vineyard "people.accept"
python3 -I -c 'import json, sys
v = json.load(open(sys.argv[1])); v["invited"].clear(); json.dump(v, open(sys.argv[1], "w"))' "$V/vault.json" || red "over: the invitation is not over"
faults '[{"verb":"people.invite","do":"lose"}]'; stops vineyard "people.invite"
goes vineyard; judge attached vineyard 1
# a home begun anew is another: with the stages moved away nothing is told under a name of before
vault anew; faults '[{"verb":"machine.name_agent","do":"refuse"}]'; stops vineyard "machine.name_agent"; had="$LEAD $PROJECT"
mv "$FA/.stages/vineyard.stages" "$T/moved" || red "anew: no stages"
goes vineyard; [ "${had% *}" != "$LEAD" ] && [ "${had#* }" != "$PROJECT" ] || red "anew: the person or the project of before came back"
echo "reply: the card whose answer was lost is the one started, whichever of its helpers the next try names; a refused card is let go, an invitation that is over is followed by one more, and a home begun anew has a new person"

# ---- wrong: the door names another than the one asked for, or holds the start
vault wrong
other=01$(printf '9%.0s' {1..64}); world=01$(printf 'e%.0s' {1..64}); root=01$(printf 'd%.0s' {1..64})
wide() { printf '{"world":"%s","facet":"Whole","relationship":"Whole","project":%s}' "$1" "$2"; }
faults "[{\"verb\":\"project-frame\",\"do\":\"say\",\"say\":{\"place\":null}},
  {\"verb\":\"project-frame card\",\"do\":\"say\",\"say\":{\"place\":$(wide "$world" '"Whole"')}},
  {\"verb\":\"project-frame card\",\"do\":\"say\",\"say\":{\"place\":$(wide "$world" "{\"One\":\"$other\"}")}},
  {\"verb\":\"project-frame card\",\"do\":\"say\",\"say\":{\"project\":\"$other\",\"place\":$(wide "$other" "{\"One\":\"$other\"}")}},
  {\"verb\":\"project-frame card\",\"do\":\"say\",\"say\":{\"project\":\"$root\",\"place\":$(wide "$world" "{\"One\":\"$root\"}")}},
  {\"verb\":\"project-frame card\",\"do\":\"say\",\"say\":{\"args_raw\":null}},
  {\"verb\":\"project.start\",\"do\":\"hold\"},
  {\"verb\":\"project.start\",\"do\":\"say\",\"say\":{\"project\":\"$other\"}},
  {\"verb\":\"project.start\",\"do\":\"say\",\"say\":{\"home_room\":null}},
  {\"verb\":\"scope.link_room_project\",\"do\":\"say\",\"say\":{\"room\":\"$other\"}},
  {\"verb\":\"scope.link_room_project\",\"do\":\"say\",\"say\":{\"project\":\"$other\"}},
  {\"verb\":\"scope.add_to_room\",\"do\":\"say\",\"say\":{\"of\":\"$other\"}}]"
for words in "no root project" "no signed start" "no signed start" "no signed start" "no signed start" "no signed start" "did not answer done" "did not answer the project" "did not answer the project" \
  "another room or project" "another room or project" "or another room's"; do
  stops meadow "$words"; judge unmade meadow
done
goes meadow; judge attached meadow 1
echo "wrong: another place, world, project or room than the one asked for, and a held start, stop it by name with no Grant and no record"

# ---- unproved: the door says done and does not name what it was asked for
n=0
for says in null 7 '{"person":null}' "\"$other\""; do
  vault "unproved$((n += 1))"; faults "[{\"verb\":\"people.accept\",\"do\":\"say\",\"out\":$says}]"
  company_lead vine && red "unproved: an accept that answered $says let the lead in"
  [[ "$WHY" = "people.accept on A "* ]] && kept vine invited && ! kept vine person || red "unproved: an accept that answered $says was kept, or stopped by '$WHY'"
  company_lead vine 2> /dev/null && kept vine person || red "unproved: the lead, whom the vault's people have, was not taken as in: $WHY"
done
vault unlinked; admit grove; links=('"say":{"room":null}' '"say":{"project":null}' '"say":{"room":null,"project":null}' '"out":null')
faults "[$(printf '{"verb":"scope.link_room_project","do":"say",%s}\n' "${links[@]}" | paste -sd,)]"
for says in "${links[@]}"; do
  company_home grove "$SOMEONE" && red "unproved: a link that answered $says linked the room"
  [[ "$WHY" = *"another room or project"* ]] && kept grove room && ! kept grove linked || red "unproved: a link that answered $says was kept, or stopped by '$WHY'"
done
company_home grove "$SOMEONE" && kept grove linked || red "unproved: the link that names both was refused: $WHY"
judge home grove
for says in "{\"of\":\"$other\",\"members\":null}" '{"of":null}' '{"members":null}' '{"members":[]}'; do
  vault "unproved$((n += 1))"; admit grove; faults "[{\"verb\":\"scope.add_to_room\",\"do\":\"say\",\"say\":$says}]"
  company_home grove "$SOMEONE" && red "unproved: an add whose roster has $says seated the person"
  [[ "$WHY" = *"or another room's"* ]] && kept grove linked && ! kept grove seated || red "unproved: an add whose roster has $says was kept, or stopped by '$WHY'"
  company_home grove "$SOMEONE" && kept grove seated || red "unproved: the person, whom the room's roster has, was not taken as in: $WHY"
done
echo "unproved: an accept, a link and an add that say done and do not name the person, the room and the project asked for are red, and no stage is kept"

# ---- enrolment, and the role at the lane's table
vault enrolment; M2_ALSO_AT=$(wide "$world" "{\"One\":\"$root\"}")
faults '[{"verb":"machine.name_agent","do":"refuse"}]'
stops hedge "machine.name_agent"
lead_a() { [[ "$*" != *people.enrol_key* ]] || { echo "refused (check.refused): B's key" >&2; return 1; }; python3 -I "$KEEP/door.py" "$V" lead "$KA" "$@"; }
stops hedge "lead's key on B"; had="$LEAD $PROJECT $ROOM $COMPANY"
lead_a() { python3 -I "$KEEP/door.py" "$V" lead "$KA" "$@"; }
stops hedge "half-made"
mv "$FA/lead-hedge" "$FA/moved" && mv "$TB/lead-hedge" "$TB/moved" || red "enrolment: no key folder on A or on B"
goes hedge
same "the home after the stopped enrolment" "$LEAD $PROJECT $ROOM $COMPANY" "$had"
judge attached hedge 1 "$M2_ALSO_AT"
echo "enrolment: stopped after A's key, the next try has the same person, project and room, one role, and enrols its new keys"

# ---- table: the role at the lane's table stands and the try is stopped. A later one that names another, or none, is red
one=$M2_ALSO_AT; two=$(wide "$world" "{\"One\":\"$other\"}")
# others: tries that name no table and another table are red by the name of the first, and nothing is told at the table
others() {
  for M2_ALSO_AT in "" "$two"; do stops hedge "$one"; [ -f "$FA/.stages/hedge.stages" ] || red "$CASE: the stages went with a try that was refused"; done
  unset M2_ALSO_AT; stops hedge "$one"
}
vault table; M2_ALSO_AT=$one; faults '[{"verb":"machine.name_agent","do":"refuse"}]'
stops hedge "machine.name_agent"; others
M2_ALSO_AT=$one; goes hedge; judge attached hedge 1 "$one"
# the same when the role was given and its answer was lost: nothing but the asking says that it may stand
vault untold; unset M2_ALSO_AT; faults '[{"verb":"machine.name_agent","do":"refuse"}]'; stops hedge "machine.name_agent"
M2_ALSO_AT=$one; faults '[{"verb":"grant.give_role","do":"lose"}]'; stops hedge "gave exit 124"; others
M2_ALSO_AT=$one; goes hedge; judge attached hedge 1 "$one"
# a role the door refused stands nowhere: the next try may name another table
vault let-go; unset M2_ALSO_AT; faults '[{"verb":"machine.name_agent","do":"refuse"}]'; stops hedge "machine.name_agent"
M2_ALSO_AT=$one; faults '[{"verb":"grant.give_role","do":"refuse"}]'; stops hedge "check.refused"
M2_ALSO_AT=$two; goes hedge; judge attached hedge 1 "$two"
unset M2_ALSO_AT
echo "table: the second role at the lane's table, once; a try after it that names another table or none is red, whether the role's answer came or was lost, and a role that was refused is let go"

# ---- names: a company named as the file of another's stages was
vault names; goes orchard.stages; goes orchard
judge attached orchard.stages 1; judge attached orchard 1
vault crossed; faults '[{"verb":"machine.name_agent","do":"refuse"}]'
stops orchard "machine.name_agent"; goes orchard.stages; goes orchard
judge attached orchard.stages 1; judge attached orchard 1
n=$(told); stops ../lead-orchard "holds no /"; same "the Owner's calls for a name with a /" "$(told)" "$n"
# the file of a try made before the stages had a folder of their own
vault before; faults '[{"verb":"machine.name_agent","do":"refuse"}]'; stops orchard "machine.name_agent"; had="$LEAD $PROJECT $ROOM"
grep -v '^calls=\|^asked=' "$FA/.stages/orchard.stages" > "$FA/lead-orchard.stages" && rm -r "$FA/.stages" || red "before: no stages"
goes orchard; same "the home of a try of before" "$LEAD $PROJECT $ROOM" "$had"; judge attached orchard 1
echo "names: orchard.stages and orchard stand beside one another, whichever came first, a name with a / is refused, and a file of stages of before goes on"

# ---- move
vault move; mkdir -p "$V/folder" && printf 'The hives are fed until May.\n' > "$V/folder/HANDOVER.md" || red "move: no folder"
move_company_in hive "$V/folder" > "$T/in" 2>&1 || red "move: $WHY"
head -n 6 "$FA/lead-hive.made" > "$T/record"
same "the lines the move added" "$(tail -n +7 "$FA/lead-hive.made" | sed 's/=.*//' | tr '\n' ' ')" "handover "
had="$LEAD $PROJECT $ROOM $COMPANY"
grep -qF "ONEIRON_PLACE=$(printf %q "$COMPANY") ONEIRON_ROOM=$ROOM " <<< "$START" || red "move: the start line names another place or room: $START"
grep -qF "$ROOM" "$V/folder/.oneiron/kit.txt" || red "move: the kit names another room"
move_company_back hive "$V/folder" > "$T/back" 2>&1 || red "move: the way back: $WHY"
cp "$FA/lead-hive.made" "$T/whole"
same "the lines the way back added" "$(tail -n +7 "$FA/lead-hive.made" | sed 's/=.*//' | tr '\n' ' ')" "handover went_back "
move_company_in hive "$V/folder" > "$T/in" 2>&1 || red "move: again: $WHY"
same "the home after the way back" "$LEAD $PROJECT $ROOM $COMPANY" "$had"
cmp -s "$FA/lead-hive.made" "$T/whole" || red "move: the move in again changed the record"
head -n 6 "$T/whole" | cmp -s - "$T/record" || red "move: the record's own lines changed"
sed -i '7,$d' "$FA/lead-hive.made"; judge attached hive 1
echo "move: the move in, the way back and the move in again add their lines after the record's own, which stand"
echo "company attachment green"
