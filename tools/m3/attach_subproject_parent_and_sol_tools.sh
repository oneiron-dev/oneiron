#!/usr/bin/env bash
# [M1_PROGRAM=<oneiron>] bash tools/m3/attach_subproject_parent_and_sol_tools.sh [--keep]
# Run the real attach CLI against the shared scratch vault. Both hosts and both seats' sockets are local.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
export M1_CONFIG=/dev/null
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "subproject attach red: $1"; exit 1; }
build && need_a && need_pack notes && need_pack talk && need_pack recall && need_b || red "$WHY"
PA=$M1_PROGRAM; SEAT_A=$T/a.seat

# Give trial_vault the scratch hosts' addresses. Only ssh is a stand-in: run B's command in its own home.
FA=$T/home/.local/share/oneiron/scratch; FB=$T/far/.local/share/oneiron/scratch
mkdir -p "$T/bin" "$FA/bin" "$FB/bin" && ln -s "$PA" "$FA/bin/oneiron" && ln -s "$TB/o" "$FB/bin/oneiron" \
  && ln -s "$T/a.keys" "$FA/keys" && ln -s "$TB/b.keys" "$FB/keys" && ln -s "$TB/ann" "$FB/ann" \
  && ln -s "$SEAT_A" "$FA.seats" && ln -s "$TB/b.seat" "$FB.seats" || red "scratch host paths"
printf 'vault=%s\nmachine_a=%s\nmachine_b=%s\nowner=%s\nhost_b=far\n' "$A_VAULT" "$A_MACHINE" "$B_MACHINE" "$OWNER" > "$FA/made"
cat > "$T/bin/ssh" <<'SH'
#!/usr/bin/env bash
while [ "$1" = -o ]; do shift 2; done
[ "$1" = far ] || exit 1
shift; HOME=${HOME%/*}/far exec bash -c "$*"
SH
chmod 700 "$T/bin/ssh" || red "local transport"
run() {
  env -i HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" M2_VAULT=scratch bash "$m2/attach.sh" "$@" > "$T/said" 2>&1
}
seat() { run "$@" || red "attach.sh $*: $(tail -n 3 "$T/said")"; }
usage() { run "$@"; [ $? = 2 ] || red "expected exit 2 for $*"; }
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made"; }
read_at_door() { home_call "$1" "$T/$1" "$@" || red "$WHY"; }
# Read the printed settings from the company's part of stdout (the default attach also prints the Owner's part).
# Run the local command as printed, asking for whole IDs so we can check the receipt and read back the same note.
sol_entry() {
  local kept=$FA/attach-$1.sol${3:+.ssh}.txt
  env -i PATH=/usr/bin:/bin HOME="$T/home" ONEIRON_REPLY_VIEW=whole python3 -I -B - \
    "$m2" "$T/said" "$kept" "$FA/lead-$1" "$(person_of "$1")" "${2:-}" "${3:-}" "$note" <<'PY'
import json, shlex, sys
m2, said, kept, key, person, tools, host, note = sys.argv[1:]
sys.path.insert(0, m2)
from mcp_client import Session

text = open(kept).read()
assert text in open(said).read() and "keys/door" not in text and "a.keys" not in text
lines = text.splitlines()
i = next(i for i, line in enumerate(lines) if ".prime/agent/settings.json" in line)
entry = json.loads(lines[i+1])["mcpServers"]["oneiron"]
assert entry["type"] == "stdio" and not entry.get("env")
args = entry["args"]
if host:
    assert entry["command"] == "ssh" and args[-2] == host
    args = shlex.split(args[-1])
assert args[args.index("--as"):] == ["--as", key, "mcp"] + (["--tools", tools] if tools else []), args
if host:
    sys.exit(0)
assert entry["command"] == "/usr/bin/env"
if not tools:
    assert "--tools" not in args
s = Session([entry["command"], *args], 60)
try:
    hello = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "sol", "version": "1"}})
    assert "tools" in hello["result"]["capabilities"], hello
    s.send("notifications/initialized", notify=True)
    s.tools = {t["name"] for t in s.send("tools/list")["result"]["tools"]}
    # reply_more and start_map are server utilities, independent of the selected verb surface.
    expected = {"call", "help"}
    if tools:
        expected = {"notes_list"} if tools == "notes.list" else {"notes_create", "notes_list", "recall_ask"}
    assert s.tools - {"reply_more", "start_map"} == expected, s.tools
    if "notes_create" in s.tools:
        print(s.done("notes_create", json.loads(note), None, person)["note"])
finally:
    s.close()
PY
}

oa project-frame '{}' > "$T/root" && root=$(home_text "$T/root" project) || red "root frame"
note=$(fill "${M1_NOTE/UserStated/Observed}" TITLE sub-a TEXT private)
seat --harness sol wonder-parent
sol_entry wonder-parent || red "default Sol kit and compact MCP tools"
wonder=$(rec wonder-parent project); parent_place=$(rec wonder-parent place)
usage --parent "$wonder" --project "$wonder" conflict
usage --parent '' bad
usage --project '' bad
for bad in '' ' ' '--full' 'notes,--full' 'notes.list,' 'notes,,talk' 'notes, talk' $'notes\ttalk' $'notes\001'; do usage --tools "$bad" bad; done

tools=notes.create,notes.list,recall.ask
child=(--harness sol --parent "$wonder" --tools "$tools" sub-a)
seat "${child[@]}"
a=$(rec sub-a project); place=$(rec sub-a place); room=$(rec sub-a room); lead=$(person_of sub-a)
read_at_door project.read_parent_chain --place "$place" "\"$a\""
python3 -I - "$T/project.read_parent_chain.json" "$T/root" "$a" "$place" "$wonder" "$parent_place" <<'PY' || red "sub-a -> wonder-parent -> root"
import json, sys
chain, root = (json.load(open(path)) for path in sys.argv[1:3])
a, place, wonder, parent = sys.argv[3:]
assert json.loads(place)["project"] == {"One": a} and json.loads(parent)["project"] == {"One": wonder}
assert chain["ancestors"] == [[0, json.loads(place)], [1, json.loads(parent)], [2, root["place"]]], chain
PY
read_at_door people.read null
mv "$T/people.read.json" "$T/before"
mv "$FA/attach-sub-a.sol.txt" "$T/first.kit" || red "no first kit"
seat "${child[@]}"
cmp "$T/first.kit" "$FA/attach-sub-a.sol.txt" && [ "$(person_of sub-a) $(rec sub-a project) $(rec sub-a room)" = "$lead $a $room" ] || red "reprint changed sub-a or did not restore its kit"
read_at_door people.read null
read_at_door project.read_children --place "$parent_place" "\"$wonder\""
python3 -I - "$T/before" "$T/people.read.json" "$T/project.read_children.json" "$a" <<'PY' || red "duplicate person or project"
import json, sys
before, after, children = (json.load(open(path)) for path in sys.argv[1:4])
assert {p[0] for p in before["people"]} == {p[0] for p in after["people"]}
assert [child["project"] for child in children] == [sys.argv[4]]
PY
id=$(sol_entry sub-a "$tools") || red "scoped Sol kit, tools/list or notes_create"
seat "${child[@]}" --vault-host far
sol_entry sub-a "$tools" far || red "scoped Sol SSH entry"

# Stop after the invitation, try a different parent, then finish with the original person and parent.
M2_PARENT_PROJECT=$wonder company_lead sub-b || red "$WHY"
run sub-b --parent "$root" && red "changed parent of a half-made attachment"
grep -q -- '--parent' "$T/said" || red "no parent conflict: $(tail -1 "$T/said")"
seat sub-b --parent "$wonder"
[ "$(person_of sub-b)" = "$LEAD" ] || red "sub-b was invited twice"
sibling=$(rec sub-b place)
read_at_door project.read_seats "\"$(rec sub-b project)\""
[ "$(jget "$T/project.read_seats.json" parents)" = "[\"$wonder\"]" ] || red "sub-b is not a sibling"

as_builder sub-a call notes.list --place "$place" "$M2_NOTES" > "$T/list" && jhas "$T/list" "\"$id\"" || red "sub-a cannot read its MCP note at its own place"
denied() {
  local verb args
  for verb in notes.create notes.list; do
    args=$note; [ "$verb" = notes.create ] || args=$M2_NOTES
    as_builder "$1" call "$verb" --place "$2" "$args" > "$T/deny" 2>&1 && red "$1 could call $verb at $2"
    grep -qF grant.missing_power "$T/deny" || red "$1 $verb: $(first "$T/deny")"
  done
}
denied sub-a "$sibling"
denied sub-a "$parent_place"

seat --project "$a" sub-a-peer --harness sol --tools notes.list
sol_entry sub-a-peer notes.list || red "peer Sol kit and notes_list"
peer=$(person_of sub-a-peer)
[ "$peer" != "$lead" ] && [ "$(rec sub-a-peer project) $(rec sub-a-peer room) $(rec sub-a-peer place)" = "$a $room $place" ] \
  && home_member "$a" "$peer" && home_in_room "$place" "$room" "$peer" || red "peer did not join sub-a's project and room"
as_builder sub-a-peer call notes.list --place "$place" "$M2_NOTES" > "$T/peer" && jhas "$T/peer" "\"$id\"" || red "peer cannot see sub-a's note"
denied sub-a-peer "$sibling"

read_at_door grant.show null
mv "$T/grant.show.json" "$T/grants"
run --project "$root" root-peer && red "joined the root"
grep -q 'root project' "$T/said" && [ ! -f "$FA/lead-root-peer.made" ] || red "root join: $(tail -1 "$T/said")"
read_at_door grant.show null
python3 -I - "$T/grants" "$T/grant.show.json" "$place" "$lead" "$peer" <<'PY' || red "member Grants"
import json, sys
def members(path):
    return {g["id"]: g for g, state in json.load(open(path))["grants"] if state == "Standing" and g["role"] == "member"}
grants = members(sys.argv[1])
assert grants.keys() == members(sys.argv[2]).keys(), "root attempt changed Grants"
for who in sys.argv[4:]:
    reach = [g["reach"] for g in grants.values() if g["holder"] == {"kind":"Person", "id":who}]
    assert reach == [{"At": json.loads(sys.argv[3])}], reach
PY
echo "subproject attach green: compact and scoped Sol tools; sub-a and its peer share one home under wonder-parent, isolated from parent and sibling"
