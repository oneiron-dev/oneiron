#!/usr/bin/env bash
# definition_attach_check.sh: A COMPANY'S LEAD IS TAKEN FROM A SAVED DEFINITION, ONCE (row attach-takes-a-saved-definition;
# tools/m2/attach.sh --definition, and sourced attach <company> [<REF>]; tools/m2/definition_kit.sh). Offline: a stand-in for
# the program answers `resident admit|show` and the acts of an attach in the forms the program prints them in, a power that
# nothing gives is refused as the vault refuses it, and a stand-in for ssh makes a second folder here the other machine. No
# vault, model, vendor's program or network.
#   invitation  a company attached with no REF prints its kit again byte for byte, before a definition is known and after,
#               and the vault is asked nothing of definitions
#   definition  the command, with a --harness and an ONEIRON_MODEL that say otherwise: the lead is the person admitted, at the
#               saved place, in the room made there; one admission, of the REF as it was given; no invitation, no role, no
#               place drawn and no project started. The kit's own local MCP entry, started with nothing else in its
#               environment, speaks at the seats' side with the lead's key as the definition's harness and model; the kit
#               names nothing of the Owner's side
#   keys        a bound with no people.enrol_key gives the lead one key, A's: none is left on B, no more power is given for
#               one, and the kit, the record and the last line say so. With it there is a key made on each machine, B's
#               enrolled by A's, as every company's lead has. No key folder is copied; B's key refused otherwise is red.
#               A lead whose bound holds no memory.read speaks with its keys all the same, and nobody else's pass for them
#   reprint     without the REF and with it: the same lead, place, room and kit; the vault is only read, the records stand
#   loop        the seat loop leaves the native host's reference on the Owner's side, its six fields under the protection the
#               host asks for, and hands the lead its identity and no harness's kit
#   seats       antigravity, codex, grok and sol, and the three ssh forms, are those harnesses' own kits and one line more; a
#               seat with no kit is named and is no other harness's, and what its name holds is never run
#   models      no list, an empty one and a blank first model say `unknown`, never the model that was there before
#   conflicts   what is no REF, or is of another version, definition or place, admits nobody and changes nothing; nor does a
#               key that speaks for somebody else pass for the lead's
#   bound       an invited lead that was bound to a definition since (agentdef.bind) takes its REF by a read; its record's
#               other lines stand
#   partial     an attach that ended red after its admission, its call not made or the answer lost, is gone on with, as the
#               same person with the same keys; a key folder that was not kept is named, on the machine it is on
#   admission   one that may have made an agent and gave no profile is kept and not asked again, and whoever is new among the
#               vault's people is named; one that made nobody (held, refused, not taken) leaves nothing, and is no
#               invitation; an attachment begun by an invitation takes no REF
#   standing    a definition saved where another definition's room stands: its lead is added to that room, and the lists name
#               the place and the room once
#   callers     sourced, a definition names the harness and the model for its own lead alone, whether the two are the
#               shell's own or local to the function that attached, as in the moves of tools/m3
#   leftover    an attach that ended red once the definition was read, a first one or a reprint, for a harness's seat or the
#               loop's, leaves nothing of it in the shell that sourced it: the next company, by its record and no attach of
#               its own, has its own kit byte for byte, under the caller's harness and model, and people.read refused to its
#               key is red. Nor is anything taken over from an attach that never ended, or from a record not read to the end
#   bash tools/m2/definition_attach_check.sh
# One line a case. The last line is "attach-takes-a-saved-definition green", or "... red: <the first thing not as expected>".
# Exit 0, 1.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
for v in $(compgen -v | grep -E '^(ONEIRON|M1|M2)_|^(HARNESS|VAULT_HOST)$'); do unset "$v"; done   # the caller's own seat is not this check's
T=$(mktemp -d /tmp/m2-definition.XXXXXX) || exit 1
trap 'rm -rf "$T"' EXIT
exec < /dev/null
export HOME=$T/home M1_CONFIG=/dev/null PATH=$T/bin:$PATH
FA=$HOME/.local/share/oneiron/ja-ocr-trial; FAR=$T/far/.local/share/oneiron/ja-ocr-trial
mkdir -p "$T/bin" "$FA/bin" "$FA/keys" "$FAR/bin" "$FAR/keys"; chmod 700 "$FA" "$FAR"

# ---- THE STAND-IN FOR THE PROGRAM. Its vault is $T/vault.json; each call is a line of $T/calls, the side of the door it came
# by first. In the vault, `cut` names the next call that gets no answer, before it is done or after ("after owner
# scope.make_room"), `admit` how the next admission ends with no profile ([an agent was made, the line, the exit, a cut
# from then on]), and `deny` a power that nobody but the Owner has
{ echo "#!$(command -v python3) -I"; echo "T = '$T'"; cat <<'PY'; } > "$FA/bin/oneiron"
import hashlib, json, os, sys
words, door = sys.argv[1:], os.environ.get("ONEIRON_DOOR", "")
seats, far = door.endswith(".seats"), door.startswith(T + "/far/")
V = json.load(open(T + "/vault.json"))
with open(T + "/calls", "a") as calls:
    calls.write(("seat" if seats else "owner") + ("-b " if far else "-a ") + " ".join(words) + "\n")

def end(code=0):
    with open(T + "/vault.json", "w") as f: json.dump(V, f)
    sys.exit(code)

def answer(d):
    print(json.dumps(d))
    end()

def drawn(what):
    V["drawn"] += 1
    return "01" + hashlib.sha256(f"{what} {V['drawn']}".encode()).hexdigest()

def refuse(word, why, receipt=True):
    said = f"refused ({word}): {why}"
    print(json.dumps({"code": 1, "data": {"receipt": {"actor": {"id": person, "kind": "Person"}, "end": "Refused"} if receipt else None, "why": why, "word": word}, "message": said}))
    print(said, file=sys.stderr)
    end(1)

def say(line, code=1):   # nothing on the standard output: `resident` without a profile, or a door that closed
    if line: print(line, file=sys.stderr)
    end(code)

CUT = "host.door: the door closed before it answered"

def done(output, changed=()):
    rows = [{"table": table, "key": list(bytes.fromhex(row))} for table, row in changed]
    answer({"answer": "done", "output": output, "receipt": {"actor": {"id": person, "kind": "Person"}, "changed": rows}})

def profile(agent, **more):
    of = V["made"][agent]
    answer({"agent": agent, **of, **V["saved"][of["definition"]][str(of["version"])], **more})

def home(card):   # the project a card's signed start makes, its place, and the start itself
    project = "01" + hashlib.sha256(f"birth {card}".encode()).hexdigest()
    return {"args_raw": f"birth/{card}", "place": {"world": V["world"], "facet": "Whole", "relationship": "Whole", "project": {"One": project}}, "project": project}

def roster(room): return {"of": room, "members": [{"who": who, "role": None} for at, who in V["in"] if at == room]}

def may(power):   # a member's role holds both the powers asked for here (core/core-grant/src/role_table.rs), a bound those it names
    of = V["made"].get(person)
    bound = V["saved"][of["definition"]][str(of["version"])] if of else {"place": None, "max_powers": []}
    if [person, at] not in V["roles"] and not (at == json.dumps(bound["place"], sort_keys=True) and power in bound["max_powers"]) or power == V["deny"]:
        refuse("grant.missing_power", f"no standing Grant gives {power} here: a missing power is a missing verb")

key = None
if words[0] == "--as": key, words = words[1], words[2:]
if words == ["mcp"]: answer({"as": key, "env": {k: v for k, v in os.environ.items() if k.startswith("ONEIRON_")}})
person = V["owner"]
if seats and not key: refuse("host.door_not_the_owners_side", "a call at this side is proved by the caller's own key", receipt=False)
if seats:
    person = V["keys"].get(open(key + "/key.public").read())
    if not person: refuse("people.key_not_bound", "the key speaks for nobody who is in", receipt=False)
if words == ["id"]:
    print(json.dumps({"world": drawn("place"), "facet": "Whole", "relationship": "Whole", "project": "Whole"}, separators=(",", ":")))
    end()
if words[0] == "project-frame":
    card = json.loads(words[1]).get("card")
    answer(home(card) if card else {"place": {"world": V["world"], "facet": "Whole", "relationship": "Whole", "project": {"One": V["root"]}}, "project": V["root"]})
if words[0] == "install":
    V["packs"].append(words[1])
    done(None)
if words[:2] == ["key", "new"]:
    os.mkdir(words[2])
    public = drawn("key")
    with open(words[2] + "/key.public", "w") as f: f.write(public)
    with open(words[2] + "/key.private", "w") as f: f.write("private of " + public)
    answer({"key": public, "folder": words[2], "args_raw": f"{words[4]}/{public}"})
if words[:2] == ["resident", "admit"]:
    fails, V["admit"], ref = V["admit"], None, json.loads(words[2])
    definition, version = ref["definition"], ref["version"]
    if len(definition) != 66: say("resident.ref: `definition` must be a full door id", 2)
    if fails: V["cut"] = "".join(fails[3:])
    if fails and not fails[0]: say(*fails[1:3])
    if V["saved"].get(definition, {}).get(str(version), {}).get("place") != ref["place"]: say(f"refused (agentdef.no_such_definition): no definition {definition[2:14]} at the call's place")
    if [definition, version] in V["admitted"]: say(f"refused (pack.agent_admitted_already): agentdef.def_{definition} with this digest was admitted already")
    agent = drawn("agent")
    V["people"].append([agent, "Agent"])
    V["admitted"].append([definition, version])
    if fails: say(*fails[1:3])   # the vault keeps the agent all the same
    V["made"][agent] = {"definition": definition, "version": version}
    profile(agent, digest=hashlib.sha256(definition.encode()).hexdigest())
if words[:2] == ["resident", "show"]:
    if words[2] not in V["made"]: say(f"refused (agentdef.no_such_agent): no definition at the call's place names the agent {words[2][2:14]} as made from it")
    profile(words[2])
if words[0] != "call":
    print("usage: a stand-in for oneiron", file=sys.stderr)
    end(2)

verb, words, at, name = words[1], words[2:], None, None
while words[0] in ("--place", "--call"):
    if words[0] == "--call": name = words[1]
    else: at = json.dumps(json.loads(words[1]), sort_keys=True)
    words = words[2:]
when, _, what = V["cut"].partition(" ")
when = when if what == ("seat " if seats else "owner ") + verb else ""
if when: V["cut"] = ""
if when == "before": say(CUT)
if name in V["told"]:   # a named call told again has its first answer, and does nothing
    if V["told"][name][0] != words: refuse("gate.call_id_reused", "the call id was used for another request")
    done(*V["told"][name][1:])
args = json.loads(words[0]) if words[0] != "--args-raw" else words[1].split("/")
output, changed = None, []
if verb == "pack.list_verbs": output = [{"name": pack + ".a_verb"} for pack in V["packs"]]
elif verb == "people.invite":
    output = {"invitation": drawn("invitation"), "person": drawn("person")}
    V["invited"][output["invitation"]] = output["person"]
elif verb == "people.accept":
    output = V["invited"][args["invitation"]]
    V["people"].append([output, "Agent"])
elif verb == "project.propose": output = drawn("card")
elif verb == "project.start":
    born = home(args[1])
    output = {"home_room": V["rooms"].setdefault(json.dumps(born["place"], sort_keys=True), drawn("room")), "project": born["project"]}
elif verb == "scope.link_room_project": output = args
elif verb == "scope.read_roster": output = roster(args["of"])
elif verb == "grant.give_role": V["roles"].append([args["holder"]["id"], json.dumps(args["reach"]["At"], sort_keys=True)])
elif verb == "agentdef.bind":   # a lead that was bound is of the version as one that was admitted is
    if not any(json.dumps(v["place"], sort_keys=True) == at for v in V["saved"].get(args["definition"], {}).values()): refuse("agentdef.no_such_definition", f"no definition {args['definition'][2:14]} at the call's place")
    V["made"][args["agent"]] = {k: args[k] for k in ("definition", "version")}
    output = [{"from": V["made"][args["agent"]], "made": args["agent"], "made_as": "Resident"}]
elif verb == "people.enrol_key":   # a person's second key is vouched for by that person's own key alone
    if seats: may("people.enrol_key")
    vouched = args[0] == person if seats else args[0] not in V["keys"].values()
    if not vouched: refuse("people.no_voucher", "nothing that is already the person's vouches for the new key")
    V["keys"][args[1]] = args[0]
elif verb == "scope.make_room":
    if at in V["rooms"]: refuse("scope.place_has_a_room", f"the place {at} holds the room {V['rooms'][at]} already, and a place holds one room: draw a place for the new room")
    output = V["rooms"][at] = drawn("room")
    changed = [("scope.room", output)]
elif verb == "scope.add_to_room":
    if [args["room"], args["who"]] in V["in"]: refuse("register.no_such_move", "no move Add from In to In")
    V["in"].append([args["room"], args["who"]])
    output = roster(args["room"])
elif verb == "people.read":
    if seats: may("memory.read")
    output = {"people": V["people"]}
elif verb not in ("notes.kind.register", "machine.name_agent"): refuse("gate.no_such_verb", verb)
if name: V["told"][name] = [words, output, changed]
if when: say(CUT)
done(output, changed)
PY
printf '#!/usr/bin/env bash\nwhile [ "$1" = -o ]; do shift 2; done\nshift; HOME=%q exec bash -c "$*"\n' "$T/far" > "$T/bin/ssh"
printf '#!/usr/bin/env bash\necho "$*" >> %q; exit 1\n' "$T/copied" > "$T/bin/scp"   # no key folder is copied
chmod 755 "$FA/bin/oneiron" "$T/bin/ssh" "$T/bin/scp"; cp "$FA/bin/oneiron" "$FAR/bin/oneiron"
id_of() { printf '01%s' "$(sha256sum <<< "$1" | cut -c 1-64)"; }
python3 -I -c 'import json, sys
print(json.dumps({"owner": sys.argv[1], "world": "01" + "e" * 64, "root": "01" + "d" * 64, "people": [[sys.argv[1], "Human"]], "invited": {}, "drawn": 0, "packs": [], "saved": {}, "made": {}, "admitted": [], "keys": {}, "roles": [], "rooms": {}, "in": [], "told": {}, "cut": "", "admit": None, "deny": ""}))' "$(id_of owner)" > "$T/vault.json"
printf 'vault=%s\nmachine_a=%s\nmachine_b=%s\nowner=%s\nhost_b=far\n' "$(id_of vault)" "$(id_of a)" "$(id_of b)" "$(id_of owner)" > "$FA/made"

# ---- THE CHECK'S OWN WORDS. vault <python>: the stand-in's vault, V, is changed by it; says <python>: it is so of V
vault() { python3 -I -c 'import json, sys
V = json.load(open(sys.argv[1])); exec(sys.argv[2]); print(json.dumps(V), file=open(sys.argv[1], "w"))' "$T/vault.json" "$1" || red "the stand-in's vault was not changed by: $1"; }
says() { python3 -I -c 'import json, sys
V = json.load(open(sys.argv[1])); sys.exit(not eval(sys.argv[2]))' "$T/vault.json" "$1"; }
# saved <name> <seat> <models: JSON, or - for no list> [<place>]: a definition of that name is saved, with the bound of
# docs/ops/definition-resident.md; REF is its version 1. own_keys <name>: with people.enrol_key in it too
KIT_BOUND="['memory.read', 'notes.brief.view', 'notes.create', 'notes.find', 'notes.list', 'talk.read.room', 'talk.turn.post']"
own_keys() { now "$1" "{'max_powers': $KIT_BOUND + ['people.enrol_key']}"; }
saved() {
  local id place; id=$(id_of "definition $1"); place=${4:-"{\"world\":\"$(id_of "place $1")\",\"facet\":\"Whole\",\"relationship\":\"Whole\",\"project\":\"Whole\"}"}
  REF="{\"place\":$place,\"definition\":\"$id\",\"version\":1}"
  vault "V['saved']['$id'] = {'1': {'place': json.loads('$place'), 'name': 'The Scribe', 'seat': '$2', 'on': True, 'retired': False, 'max_powers': $KIT_BOUND}}"
  [ "$3" = - ] || vault "V['saved']['$id']['1']['models'] = json.loads('$3')"
}
# bound <company> <REF>: the Owner binds the company's lead, which was invited, to that version at the definition's place
bound() {
  local of; of=$(python3 -I -c 'import json, sys
ref = json.loads(sys.argv[1]); print(json.dumps(ref["place"])); print(json.dumps({"agent": sys.argv[2], "definition": ref["definition"], "version": ref["version"]}))' "$2" "$(rec "$1" person)")
  oa call agentdef.bind --place "${of%%$'\n'*}" "${of#*$'\n'}" > "$T/bound" 2>&1 || red "$C: agentdef.bind: $(first "$T/bound")"
}
# now <name> <what>: the answer of the vault for that definition from now on
now() { vault "V['saved']['$(id_of "definition $1")']['1'].update($2)"; }
red() { echo "attach-takes-a-saved-definition red: $(tr '\n' ' ' <<< "$1")"; exit 1; }
# asked <count> <pattern>: so many calls since the log was emptied hold it
asked() { local n; n=$(grep -cE -- "$2" "$T/calls"); [ "$n" = "$1" ] || red "$C: the program was asked $n times for '$2', not $1: $(grep -m 3 -E -- "$2" "$T/calls" | cut -c 1-200)"; }
MAKES='resident admit|people\.(invite|accept|enrol_key)|grant\.|scope\.|project[-.]|machine\.|key new|install | id$'
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | tail -n 1; }
# begins <kit> <company> <what the lead is> <its keys>: the kit's first line is every company's, with those words in it
INVITED="an agent, the role member at the company's place"; ADMITTED="an agent, made from a saved definition"
two_keys() { echo "a key of its own on each machine, made there ($KA on A ($(uname -n)) and $KB on B (far), B's key enrolled on A by A's key)"; }
one_key() { echo "its one key $KA, made on A ($(uname -n))"; }
begins() {
  local want; want="attached: the company $2 to the vault $(id_of vault | cut -c 1-12): its lead is the person $LEAD ($3), $4; the company's room is $ROOM, the Owner $OWNER in it"
  [ "$(head -n 1 "$1")" = "$want" ] || red "$C: the kit's first line is '$(head -n 1 "$1")', not '$want'"
}
# keyed <company> <a|b>: the lead's key folder on that machine holds a key that speaks for it
keyed() { local at=$FA; [ "$2" = a ] || at=$FAR; [ -e "$at/lead-$1/key.public" ] && says "V['keys'].get(open('$at/lead-$1/key.public').read()) == '$(rec "$1" person)'"; }
same() { cmp -s "$1" "$2" || red "$C: $3: $(diff "$1" "$2" | head -n 4 | cut -c 1-300)"; }
# none_of <file> <pattern> <what it would be>: no line holds it; the names of this check's folder and of the checkout, which
# may hold any word, are /T and /R
none_of() {
  sed -e "s|$T|/T|g" -e "s|${HERE%/tools/m2}|/R|g" "$1" > "$T/bare"
  ! grep -qiE -- "${2//$T//T}" "$T/bare" || red "$C: $3: $(grep -m 1 -iE -- "${2//$T//T}" "$T/bare" | cut -c 1-300)"
}
# at_hand: what this shell holds of a definition, by name: DEFINITION_ID, DEFINITION_POWERS, DEFINITION_SEAT and every other
# variable of the kit's that is not empty, but its one constant and the two lists of whose the runner is. runner: the harness and
# the model this shell would run, and whether the model is exported
at_hand() { local v; for v in $(compgen -v DEFINITION_ | grep -vxE 'DEFINITION_(ALONE|HAD|PUT)'); do local -n held=$v; [ -z "${held[*]-}" ] || printf '%s ' "$v"; done; }
runner() { echo "${HARNESS-none} ${ONEIRON_MODEL-none} $(printenv ONEIRON_MODEL || echo not exported)"; }
# unmoved <what> <runner>: <what> ended red in this very shell. Nothing of a definition is at hand, the runner is the caller's
# still, and old, whose record is read and which is not attached again, has its own kit byte for byte
unmoved() {
  [ -z "$(at_hand)" ] || red "$C: $1 left at hand: $(at_hand)"
  [ "$(runner)" = "$2" ] || red "$C: $1 left the runner $(runner), not $2"
  attached old && kit old > "$T/kit" || red "$C: $1, and then old: $WHY"
  same "$T/old.kit" "$T/kit" "$1, and then the kit of old is another"
}
# stages <company>: the file of its stages. left <company>: what lies beside the vault under its name
stages() { echo "$FA/.stages/$1.stages"; }
left() { ls -A "$FA" "$FA/.stages" 2> /dev/null | grep -E "^((lead|attach)-)?$1(\.|\$)" | tr '\n' ' '; }
cli() { bash "$HERE/attach.sh" "$@" > "$T/out" 2> "$T/err"; }
green() { cli "$@" && [[ "$(tail -n 1 "$T/out")" = "attach green: "* ]] || red "$C: attach.sh $*: $(tail -n 1 "$T/out" | cut -c 1-300) $(first "$T/err")"; }
# kept <company> <ending>: the kit the command kept is what it printed before the Owner's lines
kept() { [ -f "$FA/attach-$1$2.txt" ] || red "$C: no kit is kept as attach-$1$2.txt: $(ls "$FA")"; same "$FA/attach-$1$2.txt" <(head -n "$(wc -l < "$FA/attach-$1$2.txt")" "$T/out") "the kept kit is not the printed one"; }
# started <kit> <seat> <model>: the kit's first MCP entry, in its harness's own form, is started with its own environment and
# nothing else: it reaches the seats' side of A's door with the lead's key, as that harness and model, and tells it no more
started() {
  python3 -I - "$1" "$T/bin" "$KA" "$SEAT_A" "$COMPANY" "$ROOM" "$2" "$3" 2> "$T/started" <<'PY' || red "$C: the kit's MCP entry for $2: $(tail -n 1 "$T/started")"
import json, subprocess, sys, tomllib
kit, path, key, door, place, room, harness, model = sys.argv[1:]
line = next(l for l in open(kit) if l.startswith(('{"mcpServers"', "mcp_servers.oneiron = ")))
entry = json.loads(line)["mcpServers"]["oneiron"] if line[0] == "{" else tomllib.loads(line)["mcp_servers"]["oneiron"]
out = subprocess.run([entry["command"], *entry["args"]], env={"PATH": path + ":/usr/bin:/bin", **entry.get("env", {})}, capture_output=True, text=True)
said = json.loads(out.stdout or "null")
env = {"ONEIRON_DOOR": door, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room, "ONEIRON_REPLY_BUDGET": "8000", "ONEIRON_HARNESS": harness, "ONEIRON_MODEL": model}
if said != {"as": key, "env": env}: sys.exit(f"it was started as {said}, not with {key} and {env}: {out.stderr[:200]}")
PY
}
# shellcheck source=attach.sh
. "$HERE/attach.sh"
m1_config; WHY=""; trial_vault || red "$WHY"
: > "$T/calls"

C=invitation
green old
kept old ""; cp "$FA/attach-old.txt" "$T/old.kit"; cp "$FA/attach-old.owner.txt" "$T/old.owner"; cp "$FA/lead-old.made" "$T/old.made"
asked 1 'people.invite'; asked 1 'grant.give_role'; asked 0 'resident|agentdef'
[ "$(sed 's/=.*//' "$T/old.made" | tr '\n' ' ')" = "company person project place room made_at " ] || red "$C: its record has other lines than before: $(first "$T/old.made")"
none_of "$T/old.kit" 'definition' "its kit speaks of a definition"
attached old; begins "$T/old.kit" old "$INVITED" "$(two_keys)"; keyed old a && keyed old b || red "$C: the lead has not a key of its own on each machine"
echo "$C: attached with no REF: one invitation, one role, a key on each machine, and nothing asked of definitions"

C=definition; : > "$T/calls"
saved co claude-code '["model-b","model-a"]'; REF_CO=$REF
GIVEN=$(python3 -I -c 'import json, sys
turned = lambda d: {k: turned(d[k]) if isinstance(d[k], dict) else d[k] for k in reversed(d)}
print(json.dumps(turned(json.loads(sys.argv[1]))))' "$REF")   # the same REF in another order: one place has one text beside the vault
PLACE_CO=$(python3 -I -c 'import json, sys; print(json.dumps(json.loads(sys.argv[1])["place"], separators=(",", ":")))' "$REF")
ONEIRON_MODEL=stale green --harness grok --definition "$GIVEN" co
AGENT=$(python3 -I -c 'import json, sys; print(*json.load(open(sys.argv[1]))["made"])' "$T/vault.json")
asked 1 'resident admit'; grep -qxF "owner-a resident admit $GIVEN" "$T/calls" || red "$C: the admission was not asked of the REF as it was given"
asked 0 'people\.(invite|accept)|grant\.|project[-.]| id$'; asked 1 'owner-a call people.enrol_key'; asked 1 'make_room'; asked 3 'kind.register'; asked 2 'name_agent'; asked 1 'install agentdef'
attached co || red "$C: $WHY"
[ "$LEAD" = "$AGENT" ] && [ "$COMPANY" = "$PLACE_CO" ] || red "$C: the lead $LEAD at $COMPANY is not the admitted $AGENT at $PLACE_CO"
says "V['rooms'][json.dumps(json.loads('$COMPANY'), sort_keys=True)] == '$ROOM' and V['in'].count(['$ROOM', '$LEAD']) == 1 and not [r for r in V['roles'] if r[0] == '$LEAD']" \
  || red "$C: the lead is not in the one room of the place, once and with no role"
[ "$(rec co definition)" = "$(id_of "definition co") 1 $(id_of "definition co" | tr -d '\n' | sha256sum | cut -c 1-64)" ] && [ "$(rec co models)" = '["model-b", "model-a"]' ] \
  || red "$C: the record does not hold the version, its digest and its models: $(tail -n 3 "$FA/lead-co.made")"
[ "$(sed 's/=.*//' "$FA/lead-co.made" | tr '\n' ' ')" = "company person place room made_at definition models key_on_b " ] || red "$C: the record's lines are $(sed 's/=.*//' "$FA/lead-co.made" | tr '\n' ' ')"
[ "$(left co)" = "attach-co.owner.txt attach-co.txt lead-co lead-co.made " ] || red "$C: beside the vault are: $(left co)"
kept co ""; cp "$FA/attach-co.txt" "$T/co.kit"; cp "$FA/lead-co.made" "$T/co.made"
started "$T/co.kit" claude-code model-b
none_of "$T/co.kit" 'grok|stale' "the kit is another harness's or model's"
none_of "$T/co.kit" "$FA/keys|resident\.json|\.stages|/ann|private of" "the company's kit names the Owner's side"
echo "$C: one admission, no invitation and no role; the kit's MCP entry speaks at the seats' side with the lead's key as claude-code and model-b"

C=keys   # of the company just attached first: its bound holds no people.enrol_key
asked 1 'owner-a key new'; asked 1 'owner-b key new'; asked 1 'seat-a .*people.enrol_key'; asked 0 'grant\.'
keyed co a && [ ! -e "$FAR/lead-co" ] || red "$C: with no people.enrol_key in the bound the lead has not the one key on A, or a key folder is left on B"
begins "$T/co.kit" co "$ADMITTED" "$(one_key)"; [ "$(rec co key_on_b)" = none ] || red "$C: the record does not say that the lead has no key on B"
ALONE=" (it has no key on B, the vault's second machine: the bound of its version holds no people.enrol_key, by which a lead enrols one there)"
[[ "$(sed -n 4p "$T/co.kit")" = *"no member role$ALONE; its seat is claude-code"* ]] || red "$C: the kit does not say why the lead has one key: $(sed -n 4p "$T/co.kit")"
[[ "$(tail -n 1 "$T/out")" = *"at the seats' side of A's door$ALONE, which carries no call without a key"* ]] || red "$C: the last line does not say it: $(tail -n 1 "$T/out")"
: > "$T/calls"; saved two claude-code '["model-t"]'; own_keys two; vault "V['deny'] = 'people.enrol_key'"
! attach two "$REF" && [[ "$WHY" = *"lead's key on B"*"(grant.missing_power)"* ]] && [ -e "$FAR/lead-two" ] && [ ! -e "$FA/lead-two.made" ] || red "$C: a power that the bound holds and the vault did not give passed for one that the bound does not hold: $WHY"
vault "V['deny'] = ''"; green two; attached two; kept two ""
keyed two a && keyed two b && ! cmp -s "$FA/lead-two/key.public" "$FAR/lead-two/key.public" || red "$C: with people.enrol_key in the bound the lead has not a key of its own on each machine"
asked 1 'resident admit'; asked 1 'owner-a key new'; asked 1 'owner-b key new'; begins "$FA/attach-two.txt" two "$ADMITTED" "$(two_keys)"
[ -z "$(rec two key_on_b)" ] && [[ "$(tail -n 1 "$T/out")" = *"at the seats' side of A's door and of B's (far), which carries no call without a key"* ]] || red "$C: it is not said that the lead speaks on B: $(tail -n 1 "$T/out")"
[ ! -e "$T/copied" ] && ! grep -rqF "$(cat "$FA/lead-two/key.private")" "$T/far" || red "$C: a key folder was copied to B"
: > "$T/calls"; attach two || red "$C: again: $WHY"; asked 1 '^seat-a .*people.read'; asked 1 '^seat-b .*people.read'; asked 0 "$MAKES"
saved mute claude-code '[]'; now mute "{'max_powers': ['notes.create', 'people.enrol_key']}"
attach mute "$REF" 2> "$T/err" && keyed mute a && keyed mute b || red "$C: a lead whose bound holds no memory.read: $WHY"
[ "$(grep -c 'refused it people.read, for which the bound of its version holds no memory.read' "$T/err")" = 1 ] || red "$C: it is not said, once, that the lead reads nobody: $(tail -n 1 "$T/err")"
vault "V['keys'] = {k: ('$(rec two person)' if p == '$LEAD' else p) for k, p in V['keys'].items()}"
! attach mute 2> "$T/err" || red "$C: somebody else's key passed for that of a lead whose bound holds no memory.read"
echo "$C: one key where the bound holds no people.enrol_key, and nothing of it on B; else one made on each machine; the kit, the record and the last line say which"

C=reprint; attached co || red "$C: $WHY"
: > "$T/calls"; cp "$FA/places" "$T/places"; cp "$FA/rooms" "$T/rooms"
was="$LEAD $COMPANY $ROOM $KA $KB"
attach co || red "$C: with no REF: $WHY"
[ "$LEAD $COMPANY $ROOM $KA $KB" = "$was" ] && [ "$HARNESS $(printenv ONEIRON_MODEL)" = "claude-code model-b" ] || red "$C: with no REF the attach gives $LEAD $COMPANY $ROOM for ${HARNESS-} ${ONEIRON_MODEL-}"
kit co > "$T/kit" || red "$C: $WHY"; same "$T/co.kit" "$T/kit" "with no REF the kit is another"
attach co "$REF_CO" && kit co > "$T/kit" || red "$C: with the REF: $WHY"; same "$T/co.kit" "$T/kit" "with the REF the kit is another"
( unset HARNESS ONEIRON_MODEL; . "$HERE/attach.sh"; trial_vault && attached co && kit co > "$T/kit" ) || red "$C: a shell that only read the record printed no kit"
same "$T/co.kit" "$T/kit" "a shell that only read the record prints another kit"
asked 0 "$MAKES"; asked 3 "owner-a resident show $LEAD "; asked 0 '^seat-b '
[ -z "$(ls -A "$FA/.stages")" ] || red "$C: an attach of a company that is attached began something: $(ls -A "$FA/.stages")"
same "$T/co.made" "$FA/lead-co.made" "the record changed"; same "$T/places" "$FA/places" "the places changed"; same "$T/rooms" "$FA/rooms" "the rooms changed"
echo "$C: the same lead, place, room and kit, with the REF and without; the vault was only read"

C=loop; : > "$T/calls"
saved lp loop '["model-l"]'
green --definition "$REF" lp
kept lp .loop; cp "$FA/attach-lp.loop.txt" "$T/lp.kit"; attached lp || red "$C: $WHY"
python3 -I - "$FA/lead-lp.resident.json" "$(id_of vault)" "$LEAD" "$REF" "$(id_of "definition lp" | tr -d '\n' | sha256sum | cut -c 1-64)" 2> "$T/reference" <<'PY' || red "$C: the native host's reference: $(tail -n 1 "$T/reference")"
import json, os, stat, sys
path, vault, person, ref, digest = sys.argv[1:]
want = {"vault": vault, "place": json.loads(ref)["place"], "person": person, "definition": json.loads(ref)["definition"], "version": 1, "digest": digest}
got = json.load(open(path))
if got != want or list(got) != list(want) or type(got["version"]) is not int: sys.exit(f"it holds {got}, not {want}")
of, folder = os.lstat(path), os.lstat(os.path.dirname(path))   # what hosts/node/src/clock/native.rs, read_protected_file, asks of it
if not (stat.S_ISREG(of.st_mode) and stat.S_IMODE(of.st_mode) == 0o600 and of.st_nlink == 1 and of.st_uid == os.geteuid()): sys.exit(f"it is no file of its owner's alone: {of}")
if folder.st_mode & 0o022 or folder.st_uid != os.geteuid(): sys.exit(f"others may write in its folder: {folder}")
PY
python3 -I -c 'import json, sys
got, (person, room, ref) = json.loads(open(sys.argv[1]).read().splitlines()[-1]), sys.argv[2:]
want = {"ONEIRON_HARNESS": "loop", "ONEIRON_MODEL": "model-l", "person": person, "room": room, "models": ["model-l"], **json.loads(ref)}
sys.exit(got != want)' "$T/lp.kit" "$LEAD" "$ROOM" "$REF" || red "$C: the lead's identity is not $(tail -n 1 "$T/lp.kit")"
none_of "$T/lp.kit" 'mcp|hook|claude|codex|grok|antigravity|export' "it was handed a harness's kit"
none_of "$T/lp.kit" "$FA|resident\.json" "it was handed what is the Owner's"
grep -qF "$FA/lead-lp.resident.json" "$FA/attach-lp.owner.txt" || red "$C: the Owner is not told where the reference is"
cp -p "$FA/lead-lp.resident.json" "$T/lp.resident"; attach lp || red "$C: again: $WHY"
kit lp > "$T/kit"; same "$T/lp.kit" "$T/kit" "again the identity is another"; same "$T/lp.resident" "$FA/lead-lp.resident.json" "again the reference is another"
[ "$HARNESS $ONEIRON_MODEL" = "loop model-l" ] || red "$C: the runner is $HARNESS $ONEIRON_MODEL"
asked 1 'resident admit'; asked 0 'people\.(invite|accept)|grant\.|project[-.]|hook|mcp'
echo "$C: the native host's reference is on the Owner's side in its six fields, mode 600; the lead was handed its identity, no harness's kit, and nothing was started"

C=seats; : > "$T/calls"
# as_plain <harness> <model> [<vault host>]: the kit that harness gets with no definition, for the same lead
as_plain() { ( definition_leave; FA=$T/none; HARNESS=$1; VAULT_HOST=${3:-}; export ONEIRON_MODEL=$2; kit co ); }
for seat in antigravity codex grok sol codex:far grok:far sol:far; do
  now co "{'seat': '${seat%:*}'}"; HARNESS=claude-code ONEIRON_MODEL=stale; VAULT_HOST=""; [ "$seat" = "${seat%:*}" ] || VAULT_HOST=far
  attach co && kit co > "$T/kit" || red "$C: $seat: $WHY"
  [ "$HARNESS $ONEIRON_MODEL" = "${seat%:*} model-b" ] || red "$C: $seat: the runner is $HARNESS $ONEIRON_MODEL"
  as_plain "${seat%:*}" model-b "$VAULT_HOST" > "$T/plain"; same <(sed 1d "$T/plain") <(sed '1d;4d' "$T/kit") "the kit of $seat is not that harness's own and one line more"
  begins "$T/plain" co "$INVITED" "$(two_keys)"; begins "$T/kit" co "$ADMITTED" "$(one_key)"
  started "$T/kit" "${seat%:*}" model-b
done
now co "{'seat': 'codex'}"; green co; kept co .codex; none_of "$FA/attach-co.codex.txt" stale "a model that is not the definition's"
green --vault-host far --definition "$REF_CO" co; kept co .codex.ssh; grep -q '"ConnectTimeout=10", "far"' "$FA/attach-co.codex.ssh.txt" || red "$C: --vault-host gave no ssh form"
now co "{'seat': '''its own; touch $T/run \$(touch $T/run)'''}"
green co; kept co .unrendered; attach co && kit co > "$T/kit" || red "$C: $WHY"; started "$T/kit" "its own; touch $T/run \$(touch $T/run)" model-b
none_of "$T/kit" 'claude|codex|grok|antigravity' "a seat with no kit is handed another's"
( eval "$(grep -m 1 '^export ' "$T/kit")"; [ "$ONEIRON_HARNESS" = "$HARNESS" ] ) && grep -qF "no kit is rendered for the seat its own; touch" "$T/kit" || red "$C: a seat with no kit is not named"
[ ! -e "$T/run" ] || red "$C: what a seat's name holds was run"
asked 0 "$MAKES"
echo "$C: antigravity, codex, grok and sol, and the three ssh forms, are their own kits and one line more; a seat with no kit is named, and not run"

C=models
for models in - '[]' '[" ","model-a"]'; do
  now co "{'seat': 'codex'}"; vault "V['saved']['$(id_of "definition co")']['1'].pop('models', None)"; [ "$models" = - ] || now co "{'models': json.loads('$models')}"
  definition_leave; export ONEIRON_MODEL=stale
  attach co && kit co > "$T/kit" || red "$C: $models: $WHY"
  [ "$(printenv ONEIRON_MODEL)" = unknown ] || red "$C: $models: ONEIRON_MODEL is $ONEIRON_MODEL"
  started "$T/kit" codex unknown; none_of "$T/kit" stale "$models: the model that was there before"
  [ "$(rec co models)" = "$( [ "$models" != - ] && python3 -I -c 'import json, sys; print(json.dumps(json.loads(sys.argv[1])))' "$models" || echo '[]')" ] || red "$C: $models: the record says $(rec co models)"
done
now co "{'seat': 'claude-code', 'models': ['model-b', 'model-a']}"; definition_leave; unset ONEIRON_MODEL
attach co && kit co > "$T/kit" || red "$C: $WHY"; same "$T/co.kit" "$T/kit" "with its first seat and models again the kit is another"
same "$T/co.made" <(head -n "$(wc -l < "$T/co.made")" "$FA/lead-co.made") "the record's first lines changed"
echo "$C: no list, an empty one and a blank first model say unknown; the whole list stands in the record, in the Owner's order"

C=conflicts; : > "$T/calls"; cp "$FA/lead-co.made" "$T/co.made"
for bad in '' '{}' '[1]' "${REF_CO/\"version\":1/\"version\":0}" "${REF_CO/\"version\":1/\"version\":true}" "${REF_CO/\"version\":1/\"version\":1,\"version\":2}" "${REF_CO/\"definition\"/\"definitions\"}" "${REF_CO/\"place\":{*\}/\"place\":{\}}"; do
  WHY=""; ! attach new "$bad" && [ -n "$WHY" ] || red "$C: '$bad' was taken for a REF"
done
[ ! -s "$T/calls" ] || red "$C: the program was asked for what is no REF: $(first "$T/calls")"
for other in "${REF_CO/\"version\":1/\"version\":2}" "${REF_CO/$(id_of "definition co")/$(id_of "definition lp")}" "${REF_CO/$(id_of "place co")/$(id_of "place lp")}"; do
  WHY=""; ! attach co "$other" && [ -n "$WHY" ] || red "$C: the lead of another version, definition or place was given for $other"
done
! attach old "$REF_CO" || red "$C: an invited lead bound to no definition was given for one"
cli --definition; [ $? = 2 ] || red "$C: --definition with no REF did not end 2"
cli --harness nonesuch --definition "$REF_CO" co; [ $? = 2 ] || red "$C: a --harness that is none did not end 2"
cli --vault-host far --definition "$REF_CO" co; [ $? = 1 ] && grep -q '^attach red: co is attached, .* has no ssh form' "$T/out" || red "$C: an ssh form was given to a seat that has none: $(tail -n 1 "$T/out")"
asked 0 "$MAKES"; same "$T/co.made" "$FA/lead-co.made" "the record changed"; same "$T/old.made" "$FA/lead-old.made" "the invited lead's record changed"; [ -z "$(left new)" ] || red "$C: something of a company that was not attached is left: $(left new)"
vault "V['keys'] = {k: ('$(rec lp person)' if p == '$(rec co person)' else p) for k, p in V['keys'].items()}"
! attach co || red "$C: a key that speaks for somebody else passed for the lead's"
vault "V['keys'][open('$FA/lead-co/key.public').read()] = '$(rec co person)'"; attach co || red "$C: $WHY"
echo "$C: what is no REF is asked of nobody; one of another version, definition or place, or a key of somebody else's, changes nothing"

C=bound; : > "$T/calls"; definition_leave; unset HARNESS ONEIRON_MODEL
attach inv || red "$C: $WHY"; printf 'old_seat=/a/seat\nmemory_folder=/a/memory\nmoved_at=1\nnew_seat=/b/seat\n' >> "$FA/lead-inv.made"
saved inv sol '["model-s","model-a"]' "$(rec inv place)"; REF_INV=$REF; bound inv "$REF_INV"
cp "$FA/lead-inv.made" "$T/inv.made"; : > "$T/calls"
attach inv && [ "${HARNESS-none} ${ONEIRON_MODEL-none}" = "none none" ] || red "$C: with no REF it is a plain company still: ${HARNESS-} $WHY"; asked 0 resident
attach inv "$REF_INV" && kit inv > "$T/kit" || red "$C: $WHY"
[ "$HARNESS $ONEIRON_MODEL" = "sol model-s" ] || red "$C: the runner is $HARNESS $ONEIRON_MODEL"; started "$T/kit" sol model-s
same "$FA/lead-inv.made" <(cat "$T/inv.made"; printf 'definition=%s 1\nmodels=["model-s", "model-a"]\n' "$(id_of "definition inv")") "the record is not its old lines and the definition's two"
grep -q 'keeps the role it was invited with' "$T/kit" || red "$C: the kit does not say that the lead was invited"; begins "$T/kit" inv "$INVITED" "$(two_keys)"
now inv "{'seat': 'loop'}"; attach inv && kit inv > "$T/kit" && [ "$HARNESS" = loop ] || red "$C: with no REF: $WHY"
[ ! -e "$FA/lead-inv.resident.json" ] && grep -q "by this identity alone the vault's native host does not run it" "$T/kit" || red "$C: an invited lead was given a native reference, or is said to run by one"
asked 0 "$MAKES"; asked 2 "resident show $LEAD "
echo "$C: an invited lead took its REF by a read, its record's lines stand, and no native reference was made for it"

C=partial; n=0
for cut in "before owner people.enrol_key" "after owner people.enrol_key" "after owner scope.make_room" "before owner scope.add_to_room" "before seat people.enrol_key" "after seat people.enrol_key"; do
  n=$((n + 1)); : > "$T/calls"; saved "p$n" claude-code '["model-p"]'; own_keys "p$n"; vault "V['cut'] = '$cut'"
  definition_leave; ! attach "p$n" "$REF" && [ -z "${HARNESS-}${ONEIRON_MODEL-}" ] && [ ! -e "$FA/lead-p$n.made" ] || red "$C: an attach with no answer $cut was green, or names a runner"
  [ "$(stat -c %a "$(stages "p$n")")" = 600 ] || red "$C: $cut: what was begun is not kept to its owner"
  ( unmoved "an attach with no answer $cut" "none none not exported" ) || exit 1   # looked at aside: what goes on next goes on from the red attach itself
  attach "p$n" && attached "p$n" || red "$C: $cut: not gone on with: $WHY"
  asked 1 'resident admit'; asked 1 'owner-a key new'; asked 1 'owner-b key new'; asked 0 'people\.(invite|accept)|grant\.|project[-.]'; [ ! -e "$(stages "p$n")" ] || red "$C: $cut: the stages are still there"
  keyed "p$n" a && keyed "p$n" b && says "V['made']['$LEAD']['definition'] == '$(id_of "definition p$n")' and V['rooms'][json.dumps(json.loads('$COMPANY'), sort_keys=True)] == '$ROOM' and V['in'].count(['$ROOM', '$LEAD']) == 1" \
    || red "$C: $cut: the lead gone on with is not the one that was admitted, with its two keys, in the place's room"
done
saved seated codex '[]'; vault "V['cut'] = 'after owner scope.add_to_room'"; attach seated "$REF" && says "V['cut'] == '' and V['in'].count(['$ROOM', '$LEAD']) == 1" || red "$C: a lead that is in the room, with the answer lost, was not found in its roster: $WHY"
# a run that was killed between `key new` and its line among the stages: the folder of that machine alone is in the way
saved half codex '[]'; own_keys half; vault "V['cut'] = 'before seat people.enrol_key'"; ! attach half "$REF" || red "$C: half: green"
was=$(cat "$FA/lead-half/key.public"); sed -i '/^key_b=/d' "$(stages half)"
! attach half && [[ "$WHY" = *"Move it away on B alone"* ]] || red "$C: a key folder on B that was not kept: $WHY"
rm -r "$FAR/lead-half"; attach half && keyed half a && keyed half b && [ "$(cat "$FA/lead-half/key.public")" = "$was" ] || red "$C: with B's folder moved away: $WHY"
saved half2 codex '[]'; vault "V['cut'] = 'before owner people.enrol_key'"; ! attach half2 "$REF" || red "$C: half2: green"
sed -i '/^key_a=/d' "$(stages half2)"; ! attach half2 && [[ "$WHY" = "a half-made attachment"*"on both machines"* ]] || red "$C: a key folder on A that was not kept: $WHY"
rm -r "$FA/lead-half2"; attach half2 && keyed half2 a && says "len([m for m in V['made'].values() if m['definition'] == '$(id_of "definition half2")']) == 1" || red "$C: with A's folder moved away: $WHY"
echo "$C: gone on with as the same person with the same keys, whichever call was not made or lost its answer"

C=admission; n=0
# it may have made an agent: the program's lines when it gives no profile (hosts/home/src/resident_command.rs), or no line in
# time. The last is what the vault answers at the place of a company's project, with that company's lead in its room: the
# agent is there by then, with its Grant, though no row of the definition names it
while IFS='|' read -r -u 3 made code line; do
  n=$((n + 1)); : > "$T/calls"; saved "lost$n" codex '[]'; vault "V['admit'] = [$made, '$line', $code]"
  ! attach "lost$n" "$REF" && [[ "$WHY" = *"it may have made an agent"* ]] && [[ "$WHY" != *"made nobody"* ]] || red "$C: '$line' ($code): $WHY"
  new=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["people"][-1][0])' "$T/vault.json")
  if [ "$made" = True ]; then [[ "$WHY" = *"(new among the vault's people: $new)"* ]]; else [[ "$WHY" != *"new among"* ]]; fi || red "$C: '$line' ($code): the agent $new is not named, or one is that is not new: $WHY"
  ! attach "lost$n" "$REF" && ! attach "lost$n" && [[ "$WHY" = *"is not asked again"* ]] || red "$C: '$line' ($code), again: $WHY"
  ! attach "lost$n" "$REF_CO" || red "$C: another definition was attached over an unfinished admission"
  asked 1 'resident admit'; asked 0 'people\.(invite|accept|enrol_key)|key new'; [ ! -e "$FA/lead-lost$n.made" ] || red "$C: a lead was recorded that is not known"
done 3<<'LINES'
True|1|resident.unknown: agentdef.admit outcome unknown: the door closed before it answered
False|1|resident.unknown: agentdef.admit outcome unknown: the door closed before it answered
True|124|
True|1|resident.narrow: a grant remained standing after taking back the broad Vault admission give
True|1|resident.stopped: admission returned definition_stopped (agentdef.off)
True|1|resident.held: grant.take_back held by the vault: "0101"
True|1|refused (grant.not_yours_to_take_back): only the giver, the holder or a holder of the power over it takes this Grant back
True|1|refused (scope.audience_wider): 1 readers of 64c3ac9d6109 may not see 3 of the rows shown: ef1d534e7fc6 may not see 3747d181595c (scope.audience.place)
LINES
saved unseen codex '[]'; vault "V['admit'] = [False, 'refused (agentdef.off): the definition is off', 1, 'before owner people.read']"
! attach unseen "$REF" && [[ "$WHY" = *"it may have made an agent"* ]] || red "$C: the vault's people were not read after a refused admission, and it is said to have made nobody: $WHY"
: > "$T/calls"; saved early codex '[]'; vault "V['cut'] = 'before owner people.read'"
! attach early "$REF" && [ -z "$(left early)" ] || red "$C: the vault's people could not be read, and something is left: $(left early) $WHY"; asked 0 'resident admit'
# of two runs at once, the one that finds the stages the other made since asks nothing and leaves them; nor is it asked with
# the stages kept where this run does not look for them
: > "$T/calls"; saved twice codex '[]'
( pack_in() { mkdir -p "$FA/.stages"; echo ref=another > "$(stages twice)"; }; ! attach twice "$REF" && [[ "$WHY" = *"so nothing was asked"* ]] ) && [ "$(cat "$(stages twice)")" = ref=another ] \
  || red "$C: an admission was begun beside another run's: $(cat "$(stages twice)")"
( home_open() { HOME_STAGES=$T/elsewhere; }; ! attach apart "$REF" && [[ "$WHY" = *"so nothing was asked"* ]] ) && [ -z "$(left apart)" ] || red "$C: an admission was begun whose stages are not found again: $(left apart)"
asked 0 "$MAKES"
# it made nobody: nothing is left, and the version is asked for again once what was in the way is gone
n=0
for line in 'resident.held: agentdef.admit held by the vault: "0101"' 'refused (agentdef.off): the definition is off: nothing is made from it until it is switched on (agentdef.set_on)'; do
  n=$((n + 1)); : > "$T/calls"; saved "none$n" codex '[]'; vault "V['admit'] = [False, '$line', 1]"
  ! attach "none$n" "$REF" && [[ "$WHY" = *"made nobody: ${line%%:*}"* ]] && [ -z "$(left "none$n")" ] || red "$C: '$line' left something, or is not said: $(left "none$n") $WHY"
  asked 0 'people\.(invite|accept)|key new'; attach "none$n" "$REF" || red "$C: '$line', and then not in the way: $WHY"
done
: > "$T/calls"
! attach second "$REF_CO" && [[ "$WHY" = *"made nobody: refused (pack.agent_admitted_already)"* ]] || red "$C: a version was admitted twice: $WHY"
! attach second "${REF_CO/\"version\":1/\"version\":7}" && [[ "$WHY" = *"made nobody: refused (agentdef.no_such_definition)"* ]] || red "$C: a version that is not saved: $WHY"
! attach second "${REF_CO/$(id_of "definition co")/$(id_of "no definition")}" && [[ "$WHY" = *"made nobody: refused (agentdef.no_such_definition)"* ]] || red "$C: a definition that is not saved: $WHY"
! attach second "${REF_CO/$(id_of "definition co")/co}" && [[ "$WHY" = *"made nobody: resident.ref: "* ]] || red "$C: an id that is none: $WHY"
[ -z "$(left second)" ] || red "$C: an admission that was not taken left something: $(left second)"; asked 0 'people\.(invite|accept)|key new'
# one company is begun once: by an invitation, and a REF does not go on with it
vault "V['cut'] = 'after owner project.start'"; ! attach begun || red "$C: an attachment whose project.start got no answer was green"
cp "$(stages begun)" "$T/begun"; : > "$T/calls"; saved begun codex '[]'
mv "$(stages begun)" "$FA/lead-begun.stages"   # where a run of before kept it (home_open)
! attach begun "$REF" && [[ "$WHY" = *"begun and not finished, by an invitation"* ]] || red "$C: a definition was attached over a begun invitation: $WHY"
asked 0 "$MAKES"; same "$T/begun" "$(stages begun)" "the stages of the begun invitation changed"
attach begun && [ "$LEAD" = "$(sed -n 's/^person=//p' "$T/begun")" ] && [ -z "$(rec begun definition)" ] || red "$C: the begun invitation was not gone on with: $WHY"
echo "$C: one that may have made an agent is kept and not asked again; one that made nobody leaves nothing"

C=standing; : > "$T/calls"
saved co2 grok '["model-g"]' "$(rec co place)"; attach co2 "$REF" || red "$C: $WHY"
[ "$ROOM" = "$(rec co room)" ] && [ "$LEAD" != "$(rec co person)" ] || red "$C: the lead is not another in the room that stood"
[ "$(grep -cxF -- "$COMPANY" "$FA/places") $(grep -cxF -- "$ROOM $COMPANY" "$FA/rooms")" = "1 1" ] || red "$C: the place or the room is not listed once"
echo "$C: the lead was added to the room that stood at the definition's place"

C=callers; definition_leave
unset HARNESS ONEIRON_MODEL; attach co2 && attach old && [ "${HARNESS-none} ${ONEIRON_MODEL-none}" = "none none" ] || red "$C: unset before: ${HARNESS-none} ${ONEIRON_MODEL-none} $WHY"
HARNESS=codex; ONEIRON_MODEL=mine; attach co2 && [ "$HARNESS $ONEIRON_MODEL" = "grok model-g" ] || red "$C: $WHY"
attached old && kit old > "$T/kit" && as_kit=$(printenv ONEIRON_MODEL || echo not exported) || red "$C: $WHY"
[ "$HARNESS $ONEIRON_MODEL $as_kit" = "codex mine not exported" ] || red "$C: set before: $HARNESS $ONEIRON_MODEL ($as_kit)"; none_of "$T/kit" 'model-g|definition' "the next company's kit has the definition's"
export ONEIRON_MODEL; attach co2; HARNESS=sol; attach old && kit old > "$T/kit" || red "$C: $WHY"
[ "$HARNESS $(printenv ONEIRON_MODEL)" = "sol mine" ] && grep -q 'ONEIRON_HARNESS=sol' "$T/kit" || red "$C: set since: $HARNESS $ONEIRON_MODEL"
! attach co2 "$REF_CO" && [ "$HARNESS $ONEIRON_MODEL" = "sol mine" ] || red "$C: a red attach names the runner: $HARNESS $ONEIRON_MODEL"
[ -z "$(at_hand)" ] && attached old && kit old > "$T/kit.red" || red "$C: a red attach left at hand: $(at_hand) $WHY"; same "$T/kit" "$T/kit.red" "after a red attach the kit of old, under the caller's own two, is another"
moved() { local HARNESS="" ONEIRON_MODEL=""; attach "$1" && [ "$HARNESS $(printenv ONEIRON_MODEL)" = "$2" ]; }
export -n ONEIRON_MODEL; HARNESS=grok ONEIRON_MODEL=model-g; moved co2 "grok model-g" && attach old && kit old > "$T/kit" || red "$C: $WHY"
[ "$HARNESS $ONEIRON_MODEL $(printenv ONEIRON_MODEL || echo not exported)" = "grok model-g not exported" ] && grep -q 'ONEIRON_HARNESS=grok' "$T/kit" || red "$C: the shell's own, which are the definition's by chance, were changed after a move: ${HARNESS-none} ${ONEIRON_MODEL-none}"
HARNESS=codex ONEIRON_MODEL=mine; attach co && moved co2 "grok model-g" && [ "$HARNESS $ONEIRON_MODEL" = "claude-code model-b" ] && attach old || red "$C: $HARNESS $ONEIRON_MODEL $WHY"
[ "$HARNESS $ONEIRON_MODEL $(printenv ONEIRON_MODEL || echo not exported)" = "codex mine not exported" ] || red "$C: with a move in between the shell has not its own again: $HARNESS $ONEIRON_MODEL"
both() { local HARNESS=sol ONEIRON_MODEL=own; attach co2 && attach old && [ "$HARNESS $ONEIRON_MODEL" = "sol own" ]; }
both && [ "$HARNESS $ONEIRON_MODEL" = "codex mine" ] || red "$C: a function that attached both has not its own again, or changed the shell's: $HARNESS $ONEIRON_MODEL $WHY"
attach co2 && vault "V['cut'] = 'before seat people.read'" && ! moved co "claude-code model-b" && attached old && kit old > "$T/kit" || red "$C: $WHY"
[ "$(runner)" = "codex mine not exported" ] || red "$C: with a move in between that ended red the shell has not its own again: $(runner)"; none_of "$T/kit" 'model-g|definition' "with a move in between that ended red the next company's kit has the definition's"
attach co2 && . "$HERE/attach.sh" && trial_vault && [ "$HARNESS $ONEIRON_MODEL" = "codex mine" ] || red "$C: with the file sourced again: $HARNESS $ONEIRON_MODEL"
echo "$C: the harness and the model are the caller's own again for the next company, unset, set, exported or set since, the shell's or a function's"

C=leftover; definition_leave; unset ONEIRON_MODEL; HARNESS=claude-code ONEIRON_MODEL=mine; was="claude-code mine not exported"
# a first attach that ends red after its admission, whose profile was read: a harness's seat, and the vault's own
for seat in codex loop; do
  : > "$T/calls"; WHY=""; saved "red-$seat" "$seat" '["model-x"]'; vault "V['cut'] = 'before owner people.enrol_key'"
  ! attach "red-$seat" "$REF" && [[ "$WHY" = "people.enrol_key of the lead's key on A was refused: "* ]] || red "$C: $seat: green, or its own red answer is lost: $WHY"
  asked 1 'resident admit'; unmoved "an attach for the seat $seat that ended red after its admission" "$was"
  # the next company may be of a definition too: it is held to its own, and not to the REF of the one that ended red
  attached co && kit co > "$T/kit" || red "$C: $seat, and then the lead of another definition: $WHY"; same "$T/co.kit" "$T/kit" "$seat, and then the kit of another definition's lead is another"
done
# a reprint that ends red after its definition was read again: B's key, which is asked last, speaks for somebody else since
saved twin sol '["model-t"]'; own_keys twin; REF_TWIN=$REF; attach twin "$REF" || red "$C: $WHY"
vault "V['keys'][open('$FAR/lead-twin/key.public').read()] = '$(rec old person)'"
for ref in "" "$REF_TWIN"; do
  : > "$T/calls"; WHY=""; ! attach twin ${ref:+"$ref"} && [[ "$WHY" = "people.read on B with the lead's key was "* ]] || red "$C: a reprint: green, or its own red answer is lost: $WHY"
  asked 1 'resident show'; unmoved "a reprint${ref:+ with its REF} that ended red at the lead's key on B" "$was"
done
# the lead of a bound with no memory.read passes with people.read refused to it (keys, above); that bound is not old's
saved blind codex '[]'; now blind "{'max_powers': ['notes.create', 'people.enrol_key']}"; vault "V['cut'] = 'before seat people.enrol_key'"
! attach blind "$REF" && [[ "$WHY" = "people.enrol_key of the lead's key on B "* ]] || red "$C: blind: green, or its own red answer is lost: $WHY"
attached old && vault "V['deny'] = 'memory.read'" || red "$C: $WHY"
for side in a b; do
  WHY=""; ! speaks "$side" 5 && [[ "$WHY" = "people.read on ${side^^} with the lead's key was refused: refused (grant.missing_power)"* ]] || red "$C: people.read was refused to old's key on ${side^^}, and it passed by the bound of a definition that is not its own: $WHY"
done
vault "V['deny'] = ''"; speaks a 5 && speaks b 5 || red "$C: old, refused nothing: $WHY"
# an attach that never ended (its shell was interrupted) has cleared nothing of what it had read: reading the next record does
definition_ref twin "$REF_TWIN" && attached twin && definition_show "$LEAD" "$COMPANY" && [ -n "$DEFINITION_ID" ] && [ -n "$DEFINITION_POWERS" ] && [ -n "$DEFINITION_SEAT" ] || red "$C: the definition of twin was not read: $WHY"
attached old && unmoved "the record of old read after an attach that never ended" "$was"
# a record's definition whose reading ends red once its profile is there: the line that says it is retired has no standard error
now twin "{'retired': True}"; attached twin && ! definition_of twin 2>&- && [ -z "$(at_hand)" ] || red "$C: a definition whose reading ended red is at hand: $(at_hand)"
echo "$C: after an attach or a reprint that ended red nothing of its definition is at hand: the next company has its own kit, and people.read refused to its key is red"

C=invitation; : > "$T/calls"; unset HARNESS ONEIRON_MODEL
attach old && kit old > "$T/kit" && kit old owner > "$T/owner" || red "$C: $WHY"
same "$T/old.kit" "$T/kit" "again its kit is another"; same "$T/old.owner" "$T/owner" "again the Owner's lines are others"; same "$T/old.made" "$FA/lead-old.made" "its record changed"
asked 0 "resident|agentdef|$MAKES"; [ ! -e "$(stages old)" ] || red "$C: again it began something: $(left old)"
echo "$C: again, with definitions attached beside it: its kit and its record byte for byte, and nothing asked of definitions"
echo "attach-takes-a-saved-definition green"
