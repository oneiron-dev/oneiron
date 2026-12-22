#!/usr/bin/env bash
# check_attach_definition_project.sh: A NEW COMPANY'S LEAD, MADE FROM A SAVED DEFINITION, LEADS A PROJECT OF ITS OWN (row
# attach-definition-lands-in-its-project; tools/m2/attach.sh --definition, tools/m2/definition_kit.sh).
#   bash tools/m2/check_attach_definition_project.sh
# LOCAL AND OFFLINE: no vault is served, no harness or model runs, and machine B is a folder here behind a stand-in for ssh. The
# command itself is run. Its program is the recording door of tools/m3/check_company_attach.sh, taken out of that file as it
# stands, which writes down every call and keeps the vault in a file; joined to it is what a definition asks of the program, in
# the forms the program answers in: agentdef.save, `resident admit|show`, the Grants with their powers (one At the root's place
# reaches every project under it) and the place in each receipt. The root's place has the form of one drawn with `oneiron id`.
#   once      the Owner saves a definition at the root's place and runs `attach.sh --definition REF NAME` once: the person of the
#             one admission sits on the lead seat of one project under the root, in its home room; the one Grant that stands for
#             it is the bound, At the project's place, moved there before it had a key; `resident show` gives the definition by
#             that person; no World is drawn, no room made beside the project's, nobody invited and no role given
#   speaks    its key speaks at the project's place, and is refused at the root's and for what the bound does not hold
#   again     told again, with the REF and without: the record and the kit stand byte for byte, and the vault is only read
#   second    another company beside it, whose bound lets it enrol a key on B: a project of its own, closed to the first lead
#   loop      the seat loop: the same home, no reference for the native host, and its identity says that host does not run it
#   stopped   every act after the admission in turn refused, its answer lost, or lost before it: each try is red, the next goes
#             on, and at the end one person of one admission leads one project with one Grant
#   stray     a Grant that somebody else gave the lead is named, and neither taken back nor added to
#   leftover  sourced, as the moves of tools/m3 do it: an attach that ended red after the admission leaves nothing of the
#             definition in that shell, which then goes on with the same person; the next, of a definition saved at a place of
#             its own, takes nothing over from it
#   root      a door that names the root's place as a project's and names no place in a receipt is understood too; one that
#             names no root is red before anything is admitted; and a definition saved at a place drawn with `oneiron id`,
#             of the root's very form, has its home there and no project
# One line a case. The last line is "attach-definition-lands-in-its-project green", or "... red: <the first thing not as
# expected>". Exit 0, 1, 2.
set -uo pipefail
umask 077
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
for v in $(compgen -v | grep -E '^(ONEIRON|M1|M2)_|^(HARNESS|VAULT_HOST)$'); do unset "$v"; done   # the caller's own seat is not this check's
C=begin
red() { echo "attach-definition-lands-in-its-project red: $C: $(tr '\n' ' ' <<< "$1")"; exit 1; }
T=$(mktemp -d /tmp/m2-definition-project.XXXXXX) || red "no throwaway folder"
trap 'rm -rf "$T"' EXIT

# ---- THE PROGRAM: door.py <vault folder> <owner | lead <key folder>> <the program's words>, with home.py, what that check
# judges of a company's home; and in front of it, who speaks: at the seats' side the lead whose key folder --as names, else the
# Owner
part() {
  awk -v from="cat > \"\$KEEP/$1\" <<'PY'" '$0 == from { on = 1; next } on && $0 == "PY" { exit } on' "$ROOT/tools/m3/check_company_attach.sh" > "$T/$2"
  [ -s "$T/$2" ] || red "tools/m3/check_company_attach.sh holds no $1"
}
part door.py door.py; part judge.py home.py
python3 -I - "$T/door.py" 2> "$T/said" <<'PY' || red "$(cat "$T/said")"
import sys
door = open(sys.argv[1]).read()
def join(old, new):
    global door
    if door.count(old) != 1: sys.exit(f"the recording door of tools/m3/check_company_attach.sh does not hold this once: {old}")
    door = door.replace(old, new)

# a lead's call needs its power, by a Grant that reaches the call's place
join('''if key is not None and not any(g["holder"]["id"] == actor and g["reach"] == {"At": at} for g in v["grants"]):
    refuse("grant.none", "no Grant reaches this place")
''', '''root_place = place(v["root"]) if v["root_is_named"] else dict(place(None), project="Whole")
here = at or root_place
power = {"people.read": "memory.read"}.get(verb, verb)
def gives(g): return g["holder"]["id"] == actor and all(g["reach"]["At"][k] in ("Whole", here[k]) for k in here) and (g["role"] == "member" or power in g["powers"])
if key is not None and not any(map(gives, v["grants"])):
    save()
    why = f"no standing Grant gives {power} here"
    print(json.dumps({"code": 1, "data": {"receipt": {"actor": {"id": actor, "kind": "Person"}, "end": "Refused"}, "why": why, "word": "grant.missing_power"}, "message": why}))
    sys.exit(f"refused (grant.missing_power): {why}")
''')
join('''"end": "Done", "verb": verb}
''', '''"end": "Done", "verb": verb}
if not v["root_is_named"]: receipt["place"] = here
''')
join('''{"place": place(v["root"]), "project": v["root"]}''', '''{"place": root_place, "project": v["root"]}''')
join('''    out = new("room"); v["rooms"][out] = {"at": at, "in": [v["owner"]], "linked": None}
''', '''    out = new("room"); v["rooms"][out] = {"at": at, "in": [v["owner"]], "linked": None}
    receipt["changed"] = [{"table": "scope.room", "key": list(bytes.fromhex(out))}]
''')
join('''    in_vault(args["holder"]["id"]); v["grants"].append(args); out = None
''', '''    in_vault(args["holder"]["id"]); v["grants"].append(dict(args, id=new("grant"), powers=[], kind="Ordinary")); out = None
''')
join('''else: usage("no such verb of the stand-in door: " + verb)
''', '''elif verb == "pack.list_verbs": out = [{"name": pack + ".a_verb"} for pack in ("agentdef", "notes", "talk")]
elif verb == "agentdef.save":
    out = {"made": {"definition": new("definition"), "version": 1}}
    v["saved"][out["made"]["definition"]] = dict(args["fields"], place=at)
elif verb == "resident":   # hosts/home/src/resident_command.rs: what its calls leave in the vault, and the profile it prints
    how, *asked = rest
    of = json.loads(asked[0]) if how == "admit" else dict(v["made"].get(asked[0], {"definition": None, "version": 0}), place=json.loads(asked[1]))
    v["calls"][-1]["args"] = {how: of}
    saved = v["saved"].get(of["definition"])
    if not saved or saved["place"] != of["place"]: refuse("agentdef.no_such_" + ("definition" if how == "admit" else "agent"), "none at the call's place")
    made = {"definition": of["definition"], "version": of["version"]}
    if how == "admit":
        if made in v["made"].values(): refuse("pack.agent_admitted_already", "this version was admitted already")
        asked = [new("agent")]
        v["people"][asked[0]] = saved["name"]; v["made"][asked[0]] = made
        v["grants"].append({"id": new("grant"), "holder": {"id": asked[0], "kind": "Person"}, "role": None, "kind": "Ordinary", "powers": saved["bound"]["verbs"], "reach": {"At": saved["place"]}})
    out = dict(made, agent=asked[0], place=saved["place"], name=saved["name"], seat=saved["seat"], models=saved["models"], on=True, retired=False, max_powers=saved["bound"]["verbs"])
    if how == "admit": out["digest"] = hashlib.sha256(made["definition"].encode()).hexdigest()
elif verb == "grant.show": out = {"grants": [[g, "Standing"] for g in v["grants"]] + [[g, "Ended"] for g in v["ended"]]}
elif verb == "grant.give": in_vault(args["holder"]["id"]); v["grants"].append(dict(args, id=new("grant"))); out = None
elif verb == "grant.take_back":
    gone = [g for g in v["grants"] if g["id"] == args["grant"]] or refuse("grant.no_such_grant", "no such Grant stands")
    v["grants"].remove(gone[0]); v["ended"].append(gone[0]); out = None
else: usage("no such verb of the stand-in door: " + verb)
''')
open(sys.argv[1], "w").write(door)
PY
mkdir "$T/bin"
printf '#!/usr/bin/env bash\nwhile [ "$1" = -o ]; do shift 2; done\nshift; HOME=$(dirname "$HOME")/far exec bash -c "$*"\n' > "$T/bin/ssh"
printf '#!/usr/bin/env bash\nDOOR=%q\n' "$T/door.py" > "$T/oneiron"
cat >> "$T/oneiron" <<'SH'
V=${ONEIRON_DOOR%%/home/*}; V=${V%%/far/*}
case "$ONEIRON_DOOR" in
  *.seats) [ "${1:-}" = --as ] || { echo "refused (host.door_not_the_owners_side): a call here is proved by the caller's own key" >&2; exit 1; }; who=(lead "$2"); shift 2 ;;
  *) who=(owner); [ "${1:-}" != --as ] || shift 2 ;;
esac
exec python3 -I "$DOOR" "$V" "${who[@]}" "$@"
SH
chmod 755 "$T/bin/ssh" "$T/oneiron"; export PATH=$T/bin:$PATH M1_CONFIG=/dev/null

# ---- THE CHECK'S OWN WORDS. vault <case> [named]: a new vault with nobody in it but the Owner, and its folders on A and on B;
# `named`: its door names the root's place as a project's, and no place in a receipt
id() { printf "01$1%.0s" ''; printf "$1%.0s" {1..63}; }
vault() {
  C=$1; V=$T/$1; export HOME=$V/home
  FA=$HOME/.local/share/oneiron/ja-ocr-trial; FAR=$V/far/.local/share/oneiron/ja-ocr-trial
  mkdir -p "$FA/bin" "$FA/keys" "$FAR/bin" "$FAR/keys" && ln -s "$T/oneiron" "$FA/bin/oneiron" && ln -s "$T/oneiron" "$FAR/bin/oneiron" \
    && printf 'vault=%s\nmachine_a=%s\nmachine_b=%s\nowner=%s\nhost_b=far\n' "$(id 4)" "$(id b)" "$(id c)" "$(id a)" > "$FA/made" || red "no folders"
  python3 -I -c 'import json, sys
owner, world, root = sys.argv[1:4]
json.dump({"n": 0, "owner": owner, "world": world, "root": root, "people": {owner: "the Owner"}, "projects": {root: None}, "invited": {}, "cards": {}, "rooms": {}, "kinds": [], "grants": [], "keys": {},
  "named_calls": {}, "notes": [], "calls": [], "faults": [], "saved": {}, "made": {}, "ended": [], "root_is_named": len(sys.argv) > 5}, open(sys.argv[4], "w"))' "$(id a)" "$(id e)" "$(id d)" "$V/vault.json" "${@:2}" || red "no vault"
  owner project-frame '{}' > "$V/root" && ROOT_PLACE=$(of "$V/root" 'd["place"]') || red "the door names no root project"
}
owner() { ONEIRON_DOOR=$FA/keys/door "$FA/bin/oneiron" "$@" 2> "$V/owner.err"; }
# of <file> <python>: the value it has for d, the file's JSON; a text bare, all else as one line. change <python>: v, the vault, is changed by it
of() { python3 -I -c 'import json, sys
d = json.load(open(sys.argv[1])); r = eval(sys.argv[2]); print(r if isinstance(r, str) else json.dumps(r, separators=(",", ":")))' "$1" "$2" 2> "$T/said"; }
change() { python3 -I -c 'import json, sys
v = json.load(open(sys.argv[1])); exec(sys.argv[2]); json.dump(v, open(sys.argv[1], "w"))' "$V/vault.json" "$1" || red "the vault was not changed by: $1"; }
# saved <name> <seat> <place> [<one power more>]: the Owner saves a definition there, with the bound of docs/ops/definition-resident.md; REF names it
saved() {
  owner call agentdef.save --place "$3" "$(python3 -I -c 'import json, sys
print(json.dumps({"definition": None, "after": None, "fields": {"name": sys.argv[1], "seat": sys.argv[2], "models": ["model-b", "model-a"], "bound": {"places": [], "propose_only": False,
  "verbs": ["memory.read", "notes.brief.view", "notes.create", "notes.find", "notes.list", *sys.argv[3:], "talk.read.room", "talk.turn.post"]}}}))' "$1" "$2" "${@:4}")" > "$V/saved" || red "the definition $1 was not saved: $(cat "$V/owner.err")"
  REF=$(python3 -I -c 'import json, sys; print(json.dumps(dict(json.load(open(sys.argv[1]))["output"]["made"], place=json.loads(sys.argv[2]))))' "$V/saved" "$3")
}
att() { bash "$ROOT/tools/m2/attach.sh" "$@" > "$V/out" 2> "$V/err"; }
said() { tail -n 1 "$V/out" | cut -c 1-600; }
green() { att "$@" && [[ "$(said)" = "attach green: "* ]] || red "attach.sh $*: $(said) $(tail -n 2 "$V/err")"; }
# stops <words> <attach.sh's words...>: that run is red with those words, and leaves no record
stops() {
  local words=$1; shift
  ! att "$@" && [[ "$(said)" = "attach red: "*"$words"* ]] || red "attach.sh $* was to be stopped by '$words': $(said)"
  [ ! -e "$FA/lead-${!#}.made" ] || red "a stopped attachment left a record"
}
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made"; }
# lead <company> <verb> <place>: that call at the seats' side with the lead's own key
lead() { ( cd "$V" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$FA.seats" "$FA/bin/oneiron" --as "$FA/lead-$1" call "$2" --place "$3" null ) > "$V/lead" 2> "$V/lead.err"; }
# closed <company> <verb> <place>: that call is refused, and for want of a Grant that gives it there
closed() { ! lead "$@" && grep -q '(grant\.missing_power)' "$V/lead.err"; }
# lands <company> <keys: 1 or 2>: the vault and the record hold what the row asks of that company, attached by REF
lands() {
  HOMED=$(python3 -I "$T/home.py" "$V" "$FA" home "$1" 2> "$T/said") || red "$1: $(cat "$T/said")"
  python3 -I - "$V/vault.json" "$FA" "$1" "$REF" "$HOMED" "$2" 2> "$T/said" <<'PY' || red "$1: $(tail -n 1 "$T/said")"
import json, os, sys
file, fa, name, ref, homed, keys = sys.argv[1:]
v, ref, (project, room, place) = json.load(open(file)), json.loads(ref), homed.split(" ", 2)
place, version = json.loads(place), {k: ref[k] for k in ("definition", "version")}
bound = sorted(v["saved"][ref["definition"]]["bound"]["verbs"])
def need(ok, why):
    if not ok: sys.exit(why)

# the person: made by the one admission of that version, and by no invitation
people = [p for p, made in v["made"].items() if made == version]
admitted = [c for c in v["calls"] if c["verb"] == "resident" and "admit" in (c["args"] or {}) and c["args"]["admit"] == ref]
need(len(people) == 1 and len(admitted) == 1, f"{len(admitted)} admissions of the version made {len(people)} people")
person, = people
told = {c["verb"] for c in v["calls"]}
need(not told & {"people.invite", "people.accept", "grant.give_role"}, f"somebody was invited, or given a role: {sorted(told)}")

# on the lead seat of its project (home.py: the one started project of that name, under the root alone, with its one room)
card = v["cards"][v["projects"][project]["card"]]["card"]
need(card["lead"] == person and card["parents"] == [v["root"]], f"the lead seat of {project} under {card['parents']} is {card['lead']}'s, not {person}'s")

# its powers: the bound At the project's place, and nothing else; what the admission gave it At the root's is over
stands = [(g["reach"], g["role"], g["kind"], sorted(g["powers"])) for g in v["grants"] if g["holder"]["id"] == person]
need(stands == [({"At": place}, None, "Ordinary", bound)], f"what stands for the lead is {stands}, not {bound} At {place} alone")
over = [(g["reach"], sorted(g["powers"])) for g in v["ended"] if g["holder"]["id"] == person]
need(over == [({"At": ref["place"]}, bound)], f"what is over of the lead's Grants is {over}")
own = [i for i, c in enumerate(v["calls"]) if c["verb"] == "people.enrol_key" and json.loads(bytes.fromhex(c["raw"]))["person"] == person]
moved = [i for i, c in enumerate(v["calls"]) if c["verb"] == "grant.give" and c["args"]["holder"]["id"] == person]
need(own and moved and max(moved) < min(own), "the lead had a key before its powers were At its project's place")

# no World is drawn: whatever names one, in the vault or in a call, names the vault's own
def worlds(x):
    for k, y in x.items() if isinstance(x, dict) else enumerate(x) if isinstance(x, list) else ():
        if k == "world": yield y
        else: yield from worlds(y)
need(set(worlds(v)) == {v["world"]} and "id" not in told, f"another World than the vault's is named: {set(worlds(v))}")

# the record
lines = [l.split("=", 1) for l in open(os.path.join(fa, f"lead-{name}.made")).read().splitlines()]
want = ["company", "person", "project", "place", "room", "made_at", "definition", "models", *(["key_on_b"] if keys == "1" else []), "definition_place"]
need([k for k, _ in lines] == want, f"the record's lines are {[k for k, _ in lines]}")
says = dict(lines)
need([says["company"], says["person"], says["project"], says["room"]] == [name, person, project, room] and json.loads(says["place"]) == place, f"the record says {says}")
need(says["definition"].split()[:2] == [ref["definition"], "1"] and json.loads(says["definition_place"]) == ref["place"], f"the record says of the definition {says}")
for file, line in ("places", says["place"]), ("rooms", f"{room} {says['place']}"):
    need(open(os.path.join(fa, file)).read().splitlines().count(line) == 1, f"{file} does not hold the project's once")
need(not os.path.exists(os.path.join(fa, ".stages", f"{name}.stages")), "the stages are left behind the record")
need(sum(p == person for p in v["keys"].values()) == int(keys), f"the lead has {sum(p == person for p in v['keys'].values())} keys")
PY
}
# holds <company>: what the vault holds of its project, its room, and its lead's Grants and keys; nothing when it cannot be read
holds() {
  of "$V/vault.json" "[d['projects']['$(rec "$1" project)'], d['rooms']['$(rec "$1" room)'], *([x for x in d[k] if x['holder']['id'] == '$(rec "$1" person)'] for k in ('grants', 'ended')), sorted(k for k, p in d['keys'].items() if p == '$(rec "$1" person)')]"
}
# shown <company>: `oneiron resident show` gives the definition of REF by the lead of its record
shown() {
  owner resident show "$(rec "$1" person)" "$(rec "$1" definition_place)" > "$V/show" || red "$1: resident show: $(cat "$V/owner.err")"
  [ "$(of <(printf '[%s,%s]' "$(cat "$V/show")" "$REF") "[d[0]['agent'] == '$(rec "$1" person)', d[0]['definition'] == d[1]['definition'], d[0]['version'] == d[1]['version']]")" = '[true,true,true]' ] \
    || red "$1: resident show gives $(cat "$V/show") for $REF"
}

# ---- once, speaks, again
vault once
saved "The Grower" claude-code "$ROOT_PLACE"
green --definition "$REF" orchard
lands orchard 1; shown orchard
owner call project.read_seats "\"$(rec orchard project)\"" > "$V/seats" && [ "$(of "$V/seats" 'd["output"]["lead"]')" = "$(rec orchard person)" ] || red "the project's seats do not show the admitted person as its lead: $(cat "$V/seats")"
grep -qF "$(rec orchard room)" "$FA/attach-orchard.txt" && grep -qF "$(rec orchard project)" "$FA/attach-orchard.txt" || red "the company's kit does not name the project and its room"
! grep -qE 'project[^a-z0-9]+Whole' "$FA/attach-orchard.txt" || red "the company's kit names the root's place"
echo "$C: one admission; its person $(rec orchard person | cut -c 1-12) leads one project under the root, in its home room, with the bound At its place alone; resident show gives the definition by it, and no World is drawn"

C=speaks; PLACE=$(rec orchard place)
lead orchard people.read "$PLACE" && [ "$(of "$V/lead" 'd["receipt"]["actor"]["id"]')" = "$(rec orchard person)" ] || red "the lead's key does not speak at its project's place: $(cat "$V/lead.err")"
closed orchard people.read "$ROOT_PLACE" || red "the lead's key reads at the root's place"
closed orchard notes.kind.register "$PLACE" || red "the lead's key does what the bound does not hold"
echo "$C: as the lead at its project's place; refused at the root's, and refused what the bound does not hold"

C=again; cp "$FA/lead-orchard.made" "$V/made"; cp "$FA/attach-orchard.txt" "$V/kit"; change 'v["calls"] = []'
green orchard; green --definition "$REF" orchard
cmp -s "$V/made" "$FA/lead-orchard.made" && cmp -s "$V/kit" "$FA/attach-orchard.txt" || red "the record or the kit is another"
[ "$(of "$V/vault.json" 'sorted({c["verb"] for c in d["calls"]})')" = '["people.read","resident"]' ] && [ "$(of "$V/vault.json" 'sorted({h for c in d["calls"] if c["verb"] == "resident" for h in c["args"]})')" = '["show"]' ] \
  || red "the vault was told more than two reads: $(of "$V/vault.json" '[c["verb"] for c in d["calls"]]')"
echo "$C: with the REF and without, the same record and the same kit, and the vault was only read"

C=second; was=$(holds orchard) && [ -n "$was" ] || red "the vault does not hold the first company: $(cat "$T/said")"
saved "The Smith" codex "$ROOT_PLACE" people.enrol_key
green --definition "$REF" foundry
lands foundry 2; shown foundry
[ "$(rec foundry project)" != "$(rec orchard project)" ] && [ "$(rec foundry person)" != "$(rec orchard person)" ] || red "the two companies are not two"
closed orchard people.read "$(rec foundry place)" && closed foundry people.read "$PLACE" || red "one company's lead reads at the other's place"
[ "$(holds orchard)" = "$was" ] || red "the first company is not as it was: $(holds orchard)"
echo "$C: another company beside it, a project of its own and a key on each machine; neither lead reads at the other's place, and the first is as it was"

C=loop
saved "The Miller" loop "$ROOT_PLACE"
green --definition "$REF" mill
lands mill 1; shown mill
[ ! -e "$FA/lead-mill.resident.json" ] && grep -q "the vault's native host does not run it: that host has a lead read its definition at the place it works at" "$FA/attach-mill.loop.txt" || red "the lead has a reference by which the native host cannot run it, or is not told so"
[ "$(tail -n 1 "$FA/attach-mill.loop.txt" > "$V/identity"; of "$V/identity" '[d["person"], d["room"], d["place"]["project"]]')" = "[\"$(rec mill person)\",\"$(rec mill room)\",{\"One\":\"$(rec mill project)\"}]" ] || red "the identity is $(cat "$V/identity")"
echo "$C: the same home; no reference for the native host, and the identity says that this host does not run it"

# ---- stopped: every act after the admission, in its order
acts='project-frame project.propose project-frame_card project.start scope.link_room_project scope.add_to_room grant.show grant.take_back grant.give notes.kind.register machine.name_agent people.enrol_key'
for how in refuse lose drop; do
  vault "stopped-$how"; saved "The Vintner" claude-code "$ROOT_PLACE"
  # the root is asked for once before the admission: that try leaves nothing, and admits nobody
  change "v['faults'] = [{'verb': a.replace('_card', ' card'), 'do': '$how'} for a in 'project-frame $acts'.split()]"
  stops "project-frame" --definition "$REF" vineyard
  [ ! -e "$FA/.stages/vineyard.stages" ] && [ "$(of "$V/vault.json" 'd["made"]')" = '{}' ] || red "a root that did not answer left something: $(ls -A "$FA/.stages")"
  for act in $acts; do
    # a lost add is seen in the room's own roster, and that try goes on
    [ "$how $act" != "lose scope.add_to_room" ] || continue
    stops "${act%_card}" --definition "$REF" vineyard
  done
  [ "$(of "$V/vault.json" 'd["faults"]')" = '[]' ] || red "not every act was stopped: $(of "$V/vault.json" 'd["faults"]')"
  green vineyard; lands vineyard 1; shown vineyard
done
echo "stopped: after a refusal, a lost answer and a lost call of each act in turn, one person of one admission leads one project with one Grant"

# ---- stray
vault stray; saved "The Beekeeper" claude-code "$ROOT_PLACE"
change 'v["faults"] = [{"verb": "grant.show", "do": "refuse"}]'; stops "grant.show" --definition "$REF" hive
change 'v["grants"].append({"id": "stray", "holder": v["grants"][0]["holder"], "role": "member", "kind": "Ordinary", "powers": [], "reach": v["grants"][0]["reach"]}); v["calls"] = [c for c in v["calls"] if c["verb"] == "resident"]'
stops "not the bound of its version alone" hive
[ "$(of "$V/vault.json" 'len(d["grants"])')" = 2 ] && [ "$(of "$V/vault.json" '[c["verb"] for c in d["calls"] if c["verb"] in ("grant.give", "grant.take_back", "key new")]')" = '[]' ] || red "something was given, taken back or keyed beside a stray Grant"
change 'v["grants"].pop()'; green hive; lands hive 1
echo "$C: a Grant that somebody else gave the lead stops the attachment by name; once it is gone, the attachment goes on"

# ---- leftover
vault leftover; saved "The Fletcher" loop "$ROOT_PLACE"; change 'v["faults"] = [{"verb": "people.enrol_key", "do": "refuse"}]'
( WHY=""; . "$ROOT/tools/m2/attach.sh" && m1_config && trial_vault || red "attach.sh was not sourced: $WHY"
  ! attach quiver "$REF" && [[ "$WHY" = "people.enrol_key of the lead's key on A was refused: "* ]] || red "an attach was to end red at the lead's key: $WHY"
  for v in $(compgen -v DEFINITION_ | grep -vxE 'DEFINITION_(ALONE|HAD|PUT)'); do [ -z "${!v-}" ] || red "a red attach left at hand $v=${!v}"; done
  attach quiver && [ "$DEFINITION_AT" = "$(rec quiver definition_place)" ] || red "not gone on with in the same shell: $WHY"
  lands quiver 1; shown quiver
  OWN=$(owner id) && saved "The Bowyer" loop "$OWN" && attach yew "$REF" && [ -z "$DEFINITION_AT$PROJECT" ] && [ -e "$FA/lead-yew.resident.json" ] || red "the next company, of a definition saved at a place of its own: at hand $DEFINITION_AT, project $PROJECT: $WHY"
) || exit 1
echo "$C: after a red attach nothing of the definition is in the shell that sourced it; it goes on with the same person, and the next company has its own home"

# ---- root
vault named named; saved "The Cooper" claude-code "$ROOT_PLACE"
[[ "$ROOT_PLACE" = *'"project":{"One":'* ]] || red "the root's place is not named as a project's"
green --definition "$REF" cooperage; lands cooperage 1; shown cooperage
vault unnamed; saved "The Cooper" claude-code "$ROOT_PLACE"; change 'v["faults"] = [{"verb": "project-frame", "do": "say", "say": {"place": None}}]'
stops "named no place of the root project" --definition "$REF" cooperage
[ ! -e "$FA/.stages/cooperage.stages" ] && [ "$(of "$V/vault.json" 'd["made"]')" = '{}' ] || red "somebody was admitted, or a stage kept, under a root that was not named"
vault own; OWN=$(owner id) && saved "The Hermit" claude-code "$OWN"; change 'v["calls"] = []'
[ "$(of <(printf '[%s,%s]' "$OWN" "$ROOT_PLACE") '[k for k in d[0] if d[0][k] != d[1][k]]')" = '["world"]' ] || red "the place drawn is not of the root's form in another World"
green --definition "$REF" cell
[ -z "$(rec cell project)$(rec cell definition_place)" ] && [ "$(of <(rec cell place) 'd == json.loads('"'$OWN'"')')" = true ] || red "a definition saved at a place of its own has not its home there: $(cat "$FA/lead-cell.made")"
[ "$(of "$V/vault.json" '[c["verb"] for c in d["calls"] if c["verb"].startswith(("project", "grant.")) or c["verb"] == "id"]')" = '[]' ] || red "a project was started, or a Grant moved, for a definition saved at a place of its own"
C=root
echo "$C: known by its place in both forms; not named, nobody is admitted; a place of the same form and another World is a home of its own"
echo "attach-definition-lands-in-its-project green"
