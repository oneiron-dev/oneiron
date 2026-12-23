#!/usr/bin/env bash
# kit_fifth_harness.sh: A SOL SESSION ATTACHES AS A SEAT WITH ITS OWN KIT (row m3-kit-for-the-fifth-harness; q77 (6): the
# loops of 2 of 7 companies start their lead or a leg with sol, and the kit had pairs for claude-code, antigravity, codex
# and grok alone). sol runs prime-agent, which reads its MCP servers from <workspace>/.prime/agent/settings.json and has
# no hooks of its own, so sol's pair is that file's entry and a wrapper around sol's command (tools/m2/attach.sh --harness
# sol). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), a throwaway home, no
# unit, no lane or trial folder, no key printed; no model, no lead and no job is started. One seat, sol1, is attached as
# the lane attaches a builder (a place of its own and its room there, a member at the table's place); a table of one open
# row is imported and the Owner gives it to sol1 by name (tasks.assign). Then:
#   attach    `tools/m2/attach.sh --harness sol` takes the harness's name (a usage refusal is red); sol1's kit, as the
#             lane's attach prints it (attach.sh kit with HARNESS=sol), says in one line that sol has no hooks and the
#             pair wraps its command, names its own key folder and no Owner's door, and its two files are written by
#             their path lines into the workspace of a throwaway home: .prime/agent/settings.json and .prime/oneiron-seat;
#   parse     settings.json is in the form prime-agent reads: mcpServers.oneiron with type stdio, a command and its args,
#             and no env value that is a plain string (prime-agent passes over such a file whole); the wrapper is Python;
#   start     the wrapper with no command runs its own, `sol --tools`, which is a STUB of sol on the throwaway PATH: it
#             plays sol's protocol alone (the brief on its standard input when no words are given; the settings of its
#             folder read as prime-agent reads them); it was handed hook start's recall in front of the task, which
#             shows the row given to sol1 by name;
#   door      the stub starts the settings' server oneiron, speaks MCP to it (initialize, tools/list) and makes ONE tool
#             call, notes_create of a result: it is answered as sol1's person, and the Owner reads that note at sol1's
#             place as written by sol1's person;
#   end       the wrapper's hook end keeps the turn: sol1 reads it Complete in its own room, by its person, with what the
#             stub said;
#   listing   with prime-agent on this machine, its own `prime-agent mcp list` over a throwaway home holding the entry
#             names oneiron; without it the line says UNRUN;
#   four      the check of the codex and grok kits, tools/m3/seat_kits.sh, run as written, ends green;
#   rehearsal tools/m3/move_in_all.sh on a fixture company whose own loop starts its lead with sol reads the harness sol
#             and prints no LACKS line for it.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/kit_fifth_harness.sh [--keep]
# One line a case, then the last line: "fifth harness kit: green: sol ..." or "fifth harness kit: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "fifth harness kit: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
lane_builder sol1 || red "the seat sol1 was not attached: $WHY"
P=$(person_of sol1); place=$(rec sol1 place); room=$(rec sol1 room)
[ -n "$P" ] && [ -n "$place" ] && [ -n "$room" ] || red "the seat sol1 has no person, place and room of its own"
echo "seated: sol1 ${P:0:12} at a place of its own with its room ${room:0:12}; the table at ${TABLE:0:12}"

# the table: one open row, given to sol1 by name
python3 -I - "$T/table.sqlite" <<'PY' || red "the one-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", ("s-sol", "build", 1.0, "7", "the row given to the sol seat", "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import sol1 "$T/rows.json" || red "the import: $WHY"
TASK=$(task_of s-sol); [ -n "$TASK" ] || red "the import recorded no task for s-sol: $(first "$FA/imported")"
oa call tasks.assign --place "$TABLE" "{\"task\":\"$TASK\",\"to\":\"$P\"}" > "$T/assign" 2> "$T/assign.err" \
  && [ "$(jget "$T/assign" answer)" = done ] || red "the Owner's tasks.assign of s-sol to sol1: $(first "$T/assign.err" "$T/assign")"
echo "given: s-sol ${TASK:0:12} to sol1, by name"

# attach: the attach command takes the name; the kit's lines; its two files written into a throwaway home by their paths
H=$T/home-sol; WS=$H/ws; mkdir -p "$H" "$WS" "$T/bin"
for h in sol nonesuch; do
  ( cd "$T" && env -i PATH=/usr/bin:/bin HOME="$H" bash "$m2/attach.sh" --harness "$h" kit-probe ) > "$T/usage.$h" 2>&1; echo $? > "$T/usage.$h.rc"
done
[ "$(cat "$T/usage.nonesuch.rc")" = 2 ] || red "attach.sh --harness nonesuch was not refused by its usage (exit $(cat "$T/usage.nonesuch.rc")): the probe proves nothing"
[ "$(cat "$T/usage.sol.rc")" != 2 ] && grep -q '^attach red: no trial vault stands' "$T/usage.sol" \
  || red "attach.sh --harness sol does not take the harness's name: exit $(cat "$T/usage.sol.rc"), $(first "$T/usage.sol")"
KA=$FA/lead-sol1; KB=$TB/lead-sol1; COMPANY=$place; ROOM=$room; LEAD=$P; OWNER=owner; A_VAULT=scratch; M1_HOST_B=""
HARNESS=sol kit sol1 > "$T/kit.sol" 2> "$T/kit.sol.err" || red "the kit did not print: $(first "$T/kit.sol.err")"
grep -qx "Sol has no hooks of its own (sol runs prime-agent, which has none), so the pair wraps sol's command: hook start before it, hook end after it exits." "$T/kit.sol" \
  || red "the kit does not say in one line that sol has no hooks and the pair wraps its command: $(first "$T/kit.sol")"
python3 -I - "$T/kit.sol" "$WS" <<'PY' > "$T/written" 2>&1 || red "the kit's two files were not written by their path lines: $(first "$T/written")"
import os, re, sys
lines, ws = open(sys.argv[1]).read().splitlines(), sys.argv[2]
def path_of(line):
    m = re.search(r"<workspace>/(\S+?)[ ,(]", line)
    return os.path.join(ws, m.group(1)) if m else None
head = next(i for i, l in enumerate(lines) if l.startswith("Sol: two files in the seat's workspace"))
settings = path_of(lines[head][lines[head].index("The MCP server,"):])
wrap_at = next(i for i, l in enumerate(lines) if l.startswith("the wrapper around sol's command, "))
wrapper = path_of(lines[wrap_at])
end = lines.index("# end of oneiron-seat")
assert settings and settings.endswith("/.prime/agent/settings.json"), f"the settings path line names {settings}"
assert wrapper and wrapper.endswith("/.prime/oneiron-seat"), f"the wrapper path line names {wrapper}"
for path, body in ((settings, lines[head + 1] + "\n"), (wrapper, "\n".join(lines[wrap_at + 1:end + 1]) + "\n")):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w").write(body)
os.chmod(wrapper, 0o700)
print(settings, wrapper)
PY
grep -qF -- "a.keys" "$T/kit.sol" && red "the kit of sol1 names the Owner's door"
grep -qF -- "$KA" "$T/kit.sol" || red "the kit of sol1 does not name its own key folder"
echo "attach (sol): green (\`attach.sh --harness sol\` takes the name; the kit says sol has no hooks and the pair wraps its command; .prime/agent/settings.json and the wrapper .prime/oneiron-seat, $(wc -l < "$WS/.prime/oneiron-seat") lines, written into a throwaway home by their path lines; no Owner's door)"

# parse: the form prime-agent reads
python3 -I -c '
import ast, json, sys
e = json.load(open(sys.argv[1]))["mcpServers"]["oneiron"]
assert e.get("type") == "stdio", "type is not stdio"
assert isinstance(e.get("command"), str) and isinstance(e.get("args"), list) and all(isinstance(a, str) for a in e["args"]), "command or args missing"
bad = [k for k, v in (e.get("env") or {}).items() if not (isinstance(v, dict) and set(v) == {"env"})]
assert not bad, "env values that prime-agent does not take (only {\"env\": NAME}): " + ", ".join(bad)
ast.parse(open(sys.argv[2]).read())' "$WS/.prime/agent/settings.json" "$WS/.prime/oneiron-seat" > "$T/parse" 2>&1 \
  || red "the kit's files are not in the form sol reads (prime-agent's mcpServers.oneiron, a Python wrapper): $(tail -1 "$T/parse")"
echo "parse (sol): green (.prime/agent/settings.json: mcpServers.oneiron, type stdio, command and args, no plain env value; .prime/oneiron-seat is Python)"

# the stub of sol: sol's protocol alone (its options, its brief, prime-agent's settings of its folder, MCP), no model
cat > "$T/bin/sol.in" <<'PY'
#!/usr/bin/env python3
# a STUB of sol (tools/m3/kit_fifth_harness.sh): no model. Its brief: its words, else its standard input; its folder: -C,
# else the current one; the MCP server oneiron of <folder>/.prime/agent/settings.json, started as prime-agent starts it
# (command, args, env values taken from the caller's variables), and ONE tool call through it.
import json, os, sys
sys.path.insert(0, @M2@)
from mcp_client import Red, Session, whole, whole_view
args, cwd, words, i = sys.argv[1:], os.getcwd(), [], 0
while i < len(args):
    a = args[i]
    if a in ("-t", "-f", "--done-file", "--gate", "-C"):
        cwd = args[i + 1] if a == "-C" else cwd; i += 2; continue
    if a == "--": words = args[i + 1:]; break
    if a.startswith("-"): i += 1; continue
    words = args[i:]; break
brief = " ".join(words) if words else sys.stdin.read()
print("stand-in sol was handed:\n" + brief)
try:
    e = json.load(open(os.path.join(cwd, ".prime", "agent", "settings.json")))["mcpServers"]["oneiron"]
    if e.get("type") != "stdio": raise Red("the server oneiron is not of type stdio")
    env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin")}
    for k, v in (e.get("env") or {}).items():
        if not (isinstance(v, dict) and set(v) == {"env"}): raise Red(f"the env value {k} is not taken by prime-agent")
        env[k] = os.environ.get(v["env"], "")
    os.environ.clear(); os.environ.update(env)
    s = Session(whole_view([e["command"]] + list(e.get("args") or [])), 60)
    try:
        r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-sol", "version": "1"}})
        if "tools" not in ((r.get("result") or {}).get("capabilities") or {}): raise Red(f"initialize: {json.dumps(r)[:200]}")
        s.send("notifications/initialized", notify=True)
        names = [t["name"] for t in s.send("tools/list")["result"]["tools"]]
        if "notes_create" not in names: raise Red(f"tools/list names {len(names)} tools and not notes_create")
        note = {"kind": "result", "title": "sol stub result", "text": "the sol stub made one tool call through the door", "tags": [], "about": [],
                "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
        r = s.call("notes_create", note, None)
        if r.get("isError"): raise Red(f"notes_create came back as an error: {r['content'][0]['text'][:200]}")
        o = whole(s, r, "notes_create")
        print(f"stub sol: tool call notes_create through the door answered {o.get('answer')}: note {o['output']['note']} as {o['receipt']['actor']['id']} ({len(names)} tools)")
    finally:
        s.close()
except (Red, OSError, KeyError, ValueError) as x:
    print(f"stub sol: red: {type(x).__name__}: {x}"); sys.exit(1)
PY
python3 -I -c 'import json, sys; open(sys.argv[3], "w").write(open(sys.argv[1]).read().replace("@M2@", json.dumps(sys.argv[2])))' "$T/bin/sol.in" "$m2" "$T/bin/sol" \
  && rm -f "$T/bin/sol.in" && chmod 755 "$T/bin/sol" || red "the stub of sol was not written"
ask="the sol seat builds its row $RANDOM"
( cd "$WS" && printf '%s' "$ask" | env -i PATH="$T/bin:/usr/bin:/bin" ONEIRON_REPLY_VIEW=whole HOME="$H" "$WS/.prime/oneiron-seat" ) > "$T/run" 2> "$T/run.err" \
  || red "the wrapper around the stub of sol exited non-zero: $(grep -m1 '^stub sol: red' "$T/run" || first "$T/run.err" "$T/run")"
grep -qF -- "- task $TASK given to you by name at the table, assigned: s-sol" "$T/run" \
  || red "the start path did not hand sol the row given to sol1 by name: $(first "$T/run" "$T/run.err")"
grep -qF -- "$ask" "$T/run" || red "sol was not handed the task: $(first "$T/run")"
[ "$(grep -n -F -- "given to you by name" "$T/run" | head -1 | cut -d: -f1)" -lt "$(grep -n -F -- "$ask" "$T/run" | tail -1 | cut -d: -f1)" ] \
  || red "the recall does not come in front of the task"
echo "start (sol): green (\`sol --tools\` was handed the recall in front of the task: $(grep -F -- "- task $TASK" "$T/run" | cut -c1-100))"

# door: one tool call, answered as sol1 and recorded as sol1's
read -r answer note actor < <(sed -n 's/^stub sol: tool call notes_create through the door answered \([^:]*\): note \([^ ]*\) as \([^ ]*\) .*/\1 \2 \3/p' "$T/run")
[ "${answer:-}" = done ] && [ -n "${note:-}" ] || red "the stub's tool call did not answer done with a note: $(first "$T/run")"
[ "$actor" = "$P" ] || red "the tool call through the kit's MCP server was answered as $actor, not sol1's person $P"
oa call notes.list --place "$place" '{"kind":null,"tag":null,"about":null,"count":null}' > "$T/notes" 2> "$T/notes.err" || red "the Owner's notes.list at sol1's place: $(first "$T/notes.err")"
python3 -I -c '
import json, sys
n = [x for x in json.load(open(sys.argv[1]))["output"] if x["note"] == sys.argv[2]]
sys.exit(0 if n and n[0]["writer"] == sys.argv[3] and n[0]["kind"] == "result" else 1)' "$T/notes" "$note" "$P" \
  || red "the Owner does not read the note ${note:0:12} at sol1's place as a result written by sol1: $(head -c 300 "$T/notes")"
echo "door (sol): green (notes_create through .prime/agent/settings.json's server answered as sol1 ${P:0:12}; the Owner reads the note ${note:0:12} at sol1's place, written by sol1)"

# end: the turn kept in sol1's room
room_of a "$T/room" || red "$WHY"
turn=$(python3 -I -c '
import json, sys
for t in reversed(json.load(open(sys.argv[1]))):
    text = "\n".join(m.get("text") or "" for m in t["messages"])
    if t["row"]["author"] == sys.argv[2] and t["end"] == "Complete" and sys.argv[3] in text and "stand-in sol was handed" in text:
        print(t["turn"], "naming" if sys.argv[4] in text else "not naming"); break' "$T/room" "$P" "$ask" "$note")
[ -n "$turn" ] || red "the end path kept no Complete turn of sol1 with what the stub said in its room: $(first "$T/run.err") $(head -c 300 "$T/room")"
echo "end (sol): green (the turn ${turn:0:12} read Complete in sol1's room ${room:0:12}, by ${P:0:12}, with what the stub said, ${turn#* } the note)"

# listing: prime-agent's own, over a throwaway home, or UNRUN
if pa=$(command -v prime-agent); then
  mkdir -p "$H/.prime/agent" "$H/.prime/agent-rs" "$T/pa"
  cp "$WS/.prime/agent/settings.json" "$H/.prime/agent/settings.json"; cp "$WS/.prime/agent/settings.json" "$H/.prime/agent-rs/settings.json"
  ( cd "$WS" && env -i PATH="/usr/bin:/bin:$(dirname "$pa")" HOME="$H" PRIME_AGENT_RS_SOCKET_DIR="$T/pa" timeout 30 prime-agent mcp list ) > "$T/list" 2>&1
  grep -q '^oneiron: stdio' "$T/list" || red "\`prime-agent mcp list\` with the kit's entry in a throwaway home does not name the server oneiron: $(first "$T/list")"
  lst="\`prime-agent mcp list\` names oneiron: stdio"
else
  lst="UNRUN (no prime-agent on this machine)"
fi
echo "listing (sol): $lst"

# four: the other kits' check, as written
M1_PROGRAM=$M1_PROGRAM bash "$here/seat_kits.sh" > "$T/seat_kits" 2>&1 < /dev/null
tail -n 1 "$T/seat_kits" | grep -q '^seat kits: green' || red "the check of the codex and grok kits, tools/m3/seat_kits.sh, is not green: $(tail -n 1 "$T/seat_kits" | cut -c1-240)"
echo "four (codex, grok): green (tools/m3/seat_kits.sh as written: $(tail -n 1 "$T/seat_kits" | cut -c1-90)...)"

# rehearsal: a fixture company whose own loop starts its lead with sol
F=$T/fixture/companies; mkdir -p "$F/dune/turns" "$T/fixture/tools/companies"
printf '# Handover\nNEXT: read the fourth dune survey.\n' > "$F/dune/HANDOVER.md"
printf '#!/usr/bin/env bash\n# the loop of dune: one turn an hour, its lead in sol\nC=$(cd "$(dirname "$0")" && pwd)\nSOL=${DUNE_SOL:-/usr/local/bin/sol}\nwhile :; do\n  SOL_EXTRA_RULE="lead" $SOL --tools -t max -C "$C" --done-file "$C/turns/DECISION.md" "Read TURN.md and do what it says." < /dev/null\n  sleep 3600\ndone\n' > "$F/dune/loop.sh"
bash "$here/move_in_all.sh" --copy-to "$T/copies" "$F" > "$T/all.copy" 2>&1 < /dev/null || red "move_in_all.sh did not copy the fixture: $(tail -n 1 "$T/all.copy")"
grep -qx 'harness sol' "$T/copies/1.harness" || red "move_in_all.sh does not read the harness sol in the fixture's loop: $(tr '\n' ' ' < "$T/copies/1.harness")"
M1_PROGRAM=$M1_PROGRAM bash "$here/move_in_all.sh" --copied "$T/copies" > "$T/all" 2>&1 < /dev/null
tail -n 1 "$T/all" | grep -q '^move-in all: every rehearsal ran' || red "move_in_all.sh on the fixture: $(tail -n 1 "$T/all" | cut -c1-240)"
grep -q '^company 1: \(green\|CARRIER only\|[0-9]* LACKS\)' "$T/all" || red "move_in_all.sh did not rehearse the fixture company: $(grep -m1 '^company 1:' "$T/all" | cut -c1-200)"
# its LACKS lines stand in the TALLY ("TALLY <n> of <m>: LACKS: ..."); the old kit list printed "LACKS: the harness sol: ..."
grep -q 'LACKS: the harness' "$T/all" && red "the rehearsal of a company whose loop starts sol prints a LACKS line for its harness: $(grep -m1 'LACKS: the harness' "$T/all" | cut -c1-200)"
echo "rehearsal (sol): green (move_in_all.sh reads the harness sol in the fixture company's loop and prints no LACKS line for it: $(grep -m1 '^company 1:' "$T/all" | cut -c1-60))"

echo "fifth harness kit: green: sol's kit is green: attach.sh --harness sol prints .prime/agent/settings.json (prime-agent's form) and the wrapper .prime/oneiron-seat (sol has no hooks: start before it, end after it); the stub of sol got the recall with its row given by name, one tool call through the door was sol1's (note ${note:0:12}), the end kept turn ${turn:0:12}; listing: ${lst%% (*}; seat_kits.sh green; the rehearsal prints no LACKS line for sol"
