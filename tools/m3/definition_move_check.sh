#!/usr/bin/env bash
# definition_move_check.sh: BOTH MOVE COMMANDS KEEP THE SELECTED KIT AND START IDENTITY (row
# moves-use-the-definition-kit). A resident and a company move in by a saved definition, --definition REF, with no
# --harness and no model of the caller's. In each, REF reaches attach as it was given, and the kit written and the start
# line printed name one seat: the harness and the model attach returned, the seats' side of the door, the lead's key
# folder, its place and its room.
#   bash tools/m3/definition_move_check.sh
# LOCAL AND OFFLINE: no vault is served, no harness or model runs, no other machine is reached and nothing of the account
# is read. Both commands run as they are typed, from a throwaway tree that links this one's files; only tools/m2/attach.sh
# is its own there: it sources the real one and stands in for the one function attach, whose taking of a definition is not
# this row's. The standing vault is a throwaway folder, its program a stand-in that keeps notes and turns in a file and
# answers hook start with the seat it was told, and ssh a stand-in that runs the far words here with none of the caller's
# variables. The inventory, the letters, the notes' writer, attached, the kit's writer and the printed lines are the real
# ones, and every start line is run as printed. The cases, a line each:
#   resident  Sol by its definition, into a folder of its own (--memory, --into): the seat above, the old seat untouched;
#   company   Sol by its definition: the seat above;
#   again     the command each move prints to repeat it, typed, and the two functions as a caller that sources the files
#             calls them: REF whole again, nothing carried twice, the same kit and start line;
#   mixed     a --harness and variables that say otherwise, a MEMORY_DIRS among them, change nothing of either;
#   ssh       the company's --vault-host: the ssh form of the kit and of the start line, the same seat;
#   model     a model the kit says is unknown (blank or unprintable) is unknown in the start line too;
#   loop      a seat of the vault's own loop: the native handoff, with no hook, harness or ssh in it;
#   memory    Claude Code's memory folder is looked for and proposed for the seat attach returned as Claude Code's alone; a
#             --memory folder no page names is taken as given: carried whole, left as it was, kept in the record and given
#             again by the one command; a new seat inside it, or one inside the old seat, is refused, a symlink not followed;
#   refused   a REF attach refuses, and an attach that takes none: red by name, nothing carried in, no kit;
#   plain     with no definition: attach NAME alone, the kit that waits for its harness, the lines as they were;
#   scoped    a shell that sourced the files: its own HARNESS and ONEIRON_MODEL stand as they were (value, unset or not,
#             exported or not) after a move by a definition, refused or made, and its next plain move goes by them;
#   ssh-refused   --vault-host beside a definition whose harness has no ssh form: red by name, nothing carried in, no kit;
#             beside one that has it (Sol's, Codex's, Grok's): the ssh form, whatever --harness says;
#   self-check    what the cases are read with, against what it once let pass. A Sol kit with a right TOML entry first is
#             refused, its JSON entry of another room, through ssh, gone or right; an output with a native handoff beside
#             its start line, or with two start lines, does not pass for that start line.
# The last line is "definition moves: green: ..." or "definition moves: red, <the first answer not expected>"; exit 0, 1, 2.
set -uo pipefail
umask 077
red() { echo "definition moves: red, $1"; exit 1; }
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
T=$(mktemp -d /tmp/m3-definition-move.XXXXXX) || red "no throwaway folder"
trap 'rm -rf "$T"' EXIT
FA=$T/home/.local/share/oneiron/standing; PROGRAM=$FA/bin/oneiron; STORE=$FA/bin/store.json
WHY=""

# ---- the stand-ins: the vault's folder and program, ssh, and attach in a tree whose other files are this one's
mkdir -p "$FA/bin" "$T/bin" "$T/tree/tools/m2" "$T/tree/tools/m3"
ln -s "$ROOT/kits" "$T/tree/kits" && ln -s "$ROOT"/tools/m3/* "$T/tree/tools/m3/" || red "the throwaway tree could not be made"
printf 'vault=%s\nmachine_a=%s\nmachine_b=%s\nowner=%s\nhost_b=second-machine\n' "$(printf 'a%.0s' {1..64})" "$(printf 'b%.0s' {1..64})" "$(printf 'c%.0s' {1..64})" "$(printf 'd%.0s' {1..64})" > "$FA/made"
cat > "$PROGRAM" <<'PY'
#!/usr/bin/env python3
import hashlib, json, os, sys
args, key = sys.argv[1:], None
if args[0] == "--as": key, args = args[1], args[2:]
if args[0] != "call":   # `hook start` as a start line runs it, or `seat`: the seat this program was told
    print(json.dumps({"seat": {k: v for k, v in os.environ.items() if k.startswith("ONEIRON_")}, "in": os.getcwd(), "words": args}))
    sys.exit()
store = os.path.join(os.path.dirname(os.path.realpath(sys.argv[0])), "store.json")
held = json.load(open(store)) if os.path.exists(store) else {"notes": [], "turns": []}
verb, rest, place, field, body = args[1], args[2:], None, None, None
while rest:
    if rest[0] == "--place": place, rest = rest[1], rest[2:]
    elif rest[0] == "--stdin": field, rest = rest[1], rest[2:]
    else: body, rest = json.loads(rest[0]), rest[1:]
if field: body[field] = sys.stdin.buffer.read().decode("utf-8")
who = open(os.path.join(key, "person")).read() if key else "the Owner"
made = hashlib.sha256(f"{verb} {len(held['notes'])} {len(held['turns'])}".encode()).hexdigest()
out = None
if verb == "notes.list": out = [n for n in held["notes"] if n["place"] == place]
elif verb == "notes.brief.view": out = {"text": next(n["text"] for n in held["notes"] if n["note"] == body["note"])}
elif verb == "talk.read.room": out = {"head": len(held["turns"]) or None, "turns": []}
elif verb == "notes.create":
    held["notes"].append(dict(body, note=made, pin=made[::-1], place=place, writer=who, status="Active")); out = {"note": made}
elif verb == "talk.turn.post":
    held["turns"].append(dict(body, turn=made, writer=who)); out = {"turn": made, "head": len(held["turns"])}
elif verb != "notes.kind.register": sys.exit(f"the stand-in vault has no verb {verb}")
json.dump(held, open(store, "w"))
print(json.dumps({"answer": "done", "output": out}))
PY
cat > "$T/bin/ssh" <<'SH'
#!/bin/sh
while [ "$1" = -o ]; do shift 2; done
echo "$1" >> "${0%/bin/ssh}/ssh.hosts"; shift
exec env -i HOME="$HOME" PATH=/usr/bin:/bin sh -c "$*"
SH
chmod 700 "$PROGRAM" "$T/bin/ssh"
printf '. %q\n' "$ROOT/tools/m2/attach.sh" > "$T/tree/tools/m2/attach.sh"
cat >> "$T/tree/tools/m2/attach.sh" <<'SH'
# attach <name> [<REF>]: each call's arguments kept as they came. With a REF, what an attach that takes a definition returns
# beside the record: the saved version's harness in HARNESS and its model in the exported ONEIRON_MODEL
attach() {
  local at said id
  at=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
  python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1:]))' "$@" >> "$at/attach.calls"
  if [ $# -gt 1 ] && [ ! -e "$at/attach.takes-none" ]; then
    said=$(python3 -I -c 'import json, sys
ref = json.loads(sys.argv[1])
print("\n".join(json.load(open(sys.argv[2]))[ref["definition"]][str(ref["version"])]))' "$2" "$at/saved.json" 2> /dev/null) \
      || { WHY="the stand-in attach: no such saved version"; return 1; }
    HARNESS=${said%%$'\n'*}; export ONEIRON_MODEL=${said#*$'\n'}
  fi
  id() { printf '%s' "$*" | sha256sum | cut -c1-64; }
  if [ ! -f "$FA/lead-$1.made" ]; then
    mkdir "$FA/lead-$1" && id person "$1" | tr -d '\n' > "$FA/lead-$1/person" || return 1
    printf 'company=%s\nperson=%s\nplace={"world":"%s","facet":"Whole","relationship":"Whole","project":"Whole"}\nroom=%s\n' \
      "$1" "$(id person "$1")" "$(id world "$1")" "$(id room "$1")" > "$FA/lead-$1.made"
  fi
  attached "$1"
}
SH

# ---- the saved definitions, each version's harness and model, and REF for one of them
SOL=$(printf '5%.0s' {1..64}); LOOP=$(printf '6%.0s' {1..64}); CLAUDE=$(printf '7%.0s' {1..64}); OTHERS=$(printf '8%.0s' {1..64})
SOL_MODEL='gpt-6.2 sol "max" $HOME & it'\''s'; TASK='count "the" ledgers; $HOME & it'\''s done'
python3 -I -c 'import json, sys
sol, loop, claude, others, model = sys.argv[2:]
json.dump({sol: {"2": ["codex", "an older version"], "3": ["sol", model], "4": ["sol", "gpt-6.2\tsol"]}, loop: {"1": ["loop", "glm-5.3"]}, claude: {"1": ["claude-code", "opus-5.5"]},
  others: {"1": ["antigravity", "gemini-3.5"], "2": ["unheard-of", "one-more"], "3": ["codex", "gpt-6.2"], "4": ["grok", "grok-5"]}}, open(sys.argv[1], "w"))' \
  "$T/saved.json" "$SOL" "$LOOP" "$CLAUDE" "$OTHERS" "$SOL_MODEL"
ref() { printf '{"place": {"world": "%s", "facet": "Whole", "relationship": "Whole", "project": "Whole"}, "definition": "%s", "version": %s}' "$(printf 'e%.0s' {1..64})" "$1" "$2"; }
REF=$(ref "$SOL" 3)

# ---- the commands, and what is read of them
typed() { ( cd "$T/tree" && env -i HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" "$@" ) 2>&1; }
# move <resident|company> <out> [<name>=<value>]... -- <argument>...: the command as typed, its environment these alone
move() {
  local form=$1 out=$2 vars=(); shift 2
  while [ "$1" != -- ]; do vars+=("$1"); shift; done; shift
  typed M2_VAULT=standing "${vars[@]}" bash "tools/m3/move_${form}_in.sh" "$@" > "$out"
}
last() { tail -n "${2:-1}" "$1" | tr '\n' ' ' | cut -c1-400; }
# attach_had <argument>...: attach's last call had these arguments and no other, byte for byte
attach_had() { [ "$(tail -n 1 "$T/attach.calls")" = "$(python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1:]))' "$@")" ]; }
# start_of <local|ssh|loop> <out>: the line under the first heading that mode is printed with, the start line's or, for a
# seat of the vault's own loop, the native handoff's; nothing when <out> has no such heading. It does not say that <out> has
# no other heading: a start line is compared with starts_as, and that there is none is read with headings
start_of() {
  local said="start line"; [ "$1" != loop ] || said="native handoff"
  sed -n "/^the [a-z]*'s $said (/{n;p;q}" "$2"
}
# headings <out>: how many such headings <out> has, start lines' and native handoffs' together
headings() { grep -c "^the [a-z]*'s \(start line\|native handoff\) (" "$1"; }
# sole_start_of <local|ssh|loop> <out>: start_of's line when its heading is the only one of either kind in <out>; else it
# prints nothing and fails
sole_start_of() {
  local line; line=$(start_of "$1" "$2")
  [ -n "$line" ] && [ "$(headings "$2")" = 1 ] && printf '%s\n' "$line"
}
# starts_as <local|ssh|loop> <out> <line>: <line> is what sole_start_of prints of <out>. An empty <line> never is: two outputs
# it fails on do not pass for alike
starts_as() { local line; line=$(sole_start_of "$1" "$2") && [ "$line" = "$3" ]; }
sums() { tar --sort=name -C "$1" -cf - . | sha256sum; }
# one_seat <local|ssh|loop> <out> <kit> <name> <harness> <model>: the move printed and wrote that mode's form and no other,
# and the kit's MCP entry, the kit's hooks and the start line, run as printed, each name that one seat. local: a start line
# that runs hook start with the task, and an MCP entry, both here; ssh: the same two through ssh; loop: the native handoff
one_seat() {
  local mode=$1 out=$2 kit=$3 start
  start=$(sole_start_of "$mode" "$out") \
    || { WHY="it did not print the $([ "$mode" = loop ] && echo "native handoff" || echo "start line") of the $mode form, and that alone: $(last "$out")"; return 1; }
  [ "$(stat -c %a "$kit" 2>&1)" = 600 ] && [ "$(stat -c %a "$(dirname "$kit")")" = 700 ] || { WHY="its kit $kit is not there with mode 600 in a folder of mode 700"; return 1; }
  # a native handoff runs nothing: the stand-in program is asked, after it and after no start line, for the seat it leaves
  if [ "$mode" = loop ]; then
    case "$start" in *hook*|*ssh*|*oneiron-seat*) WHY="its native handoff holds something to run: $start"; return 1 ;; esac
    start="$start && $(printf %q "$PROGRAM") seat"
  fi
  : > "$T/ssh.hosts"
  typed TASK="$TASK" bash -c "$start" > "$T/started" || { WHY="its start line did not run as printed: $(last "$T/started")"; return 1; }
  case "$mode:$(cat "$T/ssh.hosts")" in ssh:?*|local:|loop:) ;; *) WHY="its start line is not the $mode form's: ssh was asked for '$(cat "$T/ssh.hosts")'"; return 1 ;; esac
  WHY=$(python3 -I - "$mode" "$kit" "$T/started" "$FA" "$4" "$5" "$6" "$TASK" <<'PY'
import json, os, shlex, sys, tomllib
mode, kit, started, vault, name, harness, model, task = sys.argv[1:]
lines, started = open(kit, encoding="utf-8").read().splitlines(), json.load(open(started))
record = dict(l.rstrip("\n").split("=", 1) for l in open(f"{vault}/lead-{name}.made", encoding="utf-8"))
want = {"ONEIRON_DOOR": vault + ".seats", "ONEIRON_AS": f"{vault}/lead-{name}", "ONEIRON_PLACE": record["place"],
        "ONEIRON_ROOM": record["room"], "ONEIRON_HARNESS": harness, "ONEIRON_MODEL": model}
pairs = lambda words: dict(w.split("=", 1) for w in words if w.startswith("ONEIRON_"))
# Codex's and Grok's entry is a line of their own TOML, every other harness's one of JSON. The harness says which is read: a line
# of the other form is not its entry, so it neither stands in for one that is missing nor hides one that is wrong
TOML, JSON = "mcp_servers.", '{"mcpServers"'
own, other = (TOML, JSON) if harness in ("codex", "grok") else (JSON, TOML)
line = next((l for l in lines if l.startswith(own)), None)
if line is None: sys.exit(print(f"the kit has no MCP entry of {harness}'s form, a line that begins {own}") or 1)
try:
    entry = (tomllib.loads(line)["mcp_servers"] if own == TOML else json.loads(line)["mcpServers"])["oneiron"]
    if not (isinstance(entry["command"], str) and isinstance(entry["args"], list)): raise TypeError("its command is no string or its args are no list")
except (ValueError, KeyError, TypeError) as e: sys.exit(print(f"the kit's MCP entry is not of {harness}'s form ({e!r}): {line[:160]}") or 1)
# its command is ssh in the ssh form alone, and no form reaches ssh behind another command
if (entry["command"] == "ssh", "ssh" in entry["args"]) != (mode == "ssh", False): sys.exit(print(f"the kit's MCP entry runs {entry['command']} {entry['args'][:3]}: not the {mode} form's") or 1)
words = shlex.split(entry["args"][-1]) if entry["command"] == "ssh" else entry["args"]
mcp = {**entry.get("env", {}), **pairs(words), "ONEIRON_AS": words[words.index("--as") + 1]}
wrapper = next((json.loads(l[len("SEAT = "):])["env"] for l in lines if l.startswith("SEAT = ")), None)
hooks = wrapper or pairs(shlex.split(next(l for l in lines if l.startswith("export ONEIRON_"))))
for where, seat in ("the kit's MCP entry", mcp), ("the kit's hooks", hooks), ("the start line", started["seat"]):
    for k, v in want.items():
        if seat.get(k) != v: sys.exit(print(f"{where} names {k} {seat.get(k)!r}, not {v!r}") or 1)
# and the kit holds its harness's form alone: an entry of the other, right or wrong, is one no harness of its would read
if any(l.startswith(other) for l in lines): sys.exit(print(f"the kit has an MCP entry of another form beside {harness}'s, a line that begins {other}") or 1)
ran = ["seat"] if mode == "loop" else ["hook", "start", "--query", task]
if started["words"] != ran: sys.exit(print(f"the start line ran {started['words']}, not {ran}") or 1)
PY
) || return 1
}

# ---- the folders that move: a resident's old seat whose page names its memory folder, one whose page names none, a company's
OLD=$T/"ivy's old seat"; MEM=$T/"memory of ivy"; NEW=$T/"ivy's \"new\" \$HOME seat"; BARE=$T/bare; CO=$T/"the foundry's \"own\" \$HOME folder"
mkdir -p "$OLD" "$MEM" "$BARE" "$CO"
printf '# Ivy\nIvy keeps the harbour tables.\n\nmemory folder: %s\n' "$MEM" > "$OLD/CHARTER.md"
printf 'The north quay is counted, the south quay is next.\n' | tee "$OLD/HANDOVER.md" "$BARE/HANDOVER.md" > "$CO/HANDOVER.md"
printf 'The tide tables come from the port office.\n' > "$MEM/tides.md"
printf 'Please send the tide tables.\n' | tee "$OLD/FROM-ANNA-20261201.md" > "$CO/ORDER-20261201.md"
OLD_WAS=$(sums "$OLD"; sums "$MEM")

# ---- resident and company: by the definition alone
move resident "$T/ivy" -- --definition "$REF" --memory "$MEM" --into "$NEW" ivy "$OLD" || red "resident: it did not move in: $(last "$T/ivy" 3)"
attach_had ivy "$REF" || red "resident: attach was not called with the name and REF as given: $(last "$T/attach.calls")"
one_seat local "$T/ivy" "$NEW/.oneiron/kit.txt" ivy sol "$SOL_MODEL" || red "resident: $WHY"
grep -q "^Sol: two files in the seat's workspace" "$NEW/.oneiron/kit.txt" || red "resident: the kit written is not Sol's"
[ "$(sums "$OLD"; sums "$MEM")" = "$OLD_WAS" ] || red "resident: the old seat or its memory folder changed"
grep -q '^resident move-in green: ivy: .* 2 notes carried now' "$T/ivy" && grep -q '^the charter: carried now ' "$T/ivy" && grep -q '^the room: 1 turns carried in now' "$T/ivy" \
  || red "resident: its handover and memory, its charter and its letter were not carried in: $(grep '^resident move-in\|^the charter\|^the room' "$T/ivy" | cut -c1-200)"
echo "resident: green (REF whole to attach; the local Sol kit where the new seat works and the start line, run as printed, name the harness and the model attach returned, the seats' side of the door, the lead's key, its place and its room; the old seat untouched)"
move company "$T/foundry" -- --definition "$REF" foundry "$CO" || red "company: it did not move in: $(last "$T/foundry" 3)"
attach_had foundry "$REF" || red "company: attach was not called with the name and REF as given: $(last "$T/attach.calls")"
one_seat local "$T/foundry" "$CO/.oneiron/kit.txt" foundry sol "$SOL_MODEL" || red "company: $WHY"
grep -q "^Sol: two files in the seat's workspace" "$CO/.oneiron/kit.txt" || red "company: the kit written is not Sol's"
echo "company: green (the same of the company's folder: the pair now stands in its start line too)"

# ---- again: the printed command, its place-holders filled in and nothing else
fill_in() { python3 -I -c 'import shlex, sys
line, swaps = sys.argv[1], sys.argv[2:]
for hold, value in zip(swaps[::2], swaps[1::2]):
    if hold not in line: sys.exit(1)
    line = line.replace(hold, shlex.quote(value))
print(line)' "$@"; }
cp "$NEW/.oneiron/kit.txt" "$T/ivy.kit"; cp "$CO/.oneiron/kit.txt" "$T/foundry.kit"; cp "$STORE" "$T/store.was"
line=$(sed -n '/^the one command of the real move, /{n;p;q}' "$T/ivy")
case "$line" in *--harness*) red "again: the resident's command asks for a harness beside its definition: $line" ;; esac
line=$(fill_in "$line" "<the standing vault>" standing "<the new seat's folder, outside the old one>" "$NEW" "<the resident's name>" ivy "<the old seat's folder>" "$OLD") || red "again: the resident's command lacks a place-holder: $line"
typed bash -c "$line" > "$T/ivy.2" || red "again: the resident's command, typed, did not move it in: $(last "$T/ivy.2" 3)"
attach_had ivy "$REF" && starts_as local "$T/ivy.2" "$(sole_start_of local "$T/ivy")" || red "again: the resident's command, typed, did not keep REF and the start line"
line=$(fill_in "$(sed -n 's/^the same move again, by its definition: //p' "$T/foundry")" "<the standing vault>" standing) || red "again: the company's move printed no command to repeat it"
typed bash -c "$line" > "$T/foundry.2" || red "again: the company's command, typed, did not move it in: $(last "$T/foundry.2" 3)"
attach_had foundry "$REF" && starts_as local "$T/foundry.2" "$(sole_start_of local "$T/foundry")" || red "again: the company's command, typed, did not keep REF and the start line"
same() { cmp -s "$NEW/.oneiron/kit.txt" "$T/ivy.kit" && cmp -s "$CO/.oneiron/kit.txt" "$T/foundry.kit" && cmp -s "$STORE" "$T/store.was"; }
mkdir "$T/sourced"
typed M2_VAULT=standing T="$T/sourced" bash -c '. tools/m3/move_resident_in.sh && . tools/m3/move_company_in.sh && m1_config && trial_vault || exit 1
INTO=$1 MEMORY_DIRS=("$2")
move_resident_in ivy "$3" "$5" > "$T/ivy" && move_company_in foundry "$4" "$5" > "$T/foundry" || { echo "$WHY"; exit 1; }' - "$NEW" "$MEM" "$OLD" "$CO" "$REF" > "$T/sourced.said" \
  || red "again: a sourced function did not move its folder in: $(last "$T/sourced.said")"
[ "$(tail -n 2 "$T/attach.calls")" = "$(printf '%s\n' "$(sed -n '1p' "$T/attach.calls")" "$(sed -n '2p' "$T/attach.calls")")" ] || red "again: a sourced function did not hand REF to attach: $(last "$T/attach.calls" 2)"
starts_as local "$T/sourced/ivy" "$(sole_start_of local "$T/ivy")" && starts_as local "$T/sourced/foundry" "$(sole_start_of local "$T/foundry")" || red "again: a sourced function printed another start line"
same || red "again: a kit changed, or something was carried in twice"
echo "again: green (the command each move prints, typed, and the two functions sourced: REF whole again, the same kits and start lines, nothing carried twice)"

# ---- mixed: a harness and variables that say otherwise
mkdir "$T/stray" && printf 'No --memory gives this folder.\n' > "$T/stray/stray.md"
say=(HARNESS=grok VAULT_HOST=elsewhere ONEIRON_HARNESS=grok ONEIRON_MODEL=callers-own MEMORY_DIRS="$T/stray")
move resident "$T/ivy.3" "${say[@]}" -- --harness codex --definition "$REF" --memory "$MEM" --into "$NEW" ivy "$OLD" || red "mixed: the resident did not move in: $(last "$T/ivy.3" 3)"
move company "$T/foundry.3" "${say[@]}" -- --harness codex --definition "$REF" foundry "$CO" || red "mixed: the company did not move in: $(last "$T/foundry.3" 3)"
starts_as local "$T/ivy.3" "$(sole_start_of local "$T/ivy")" && starts_as local "$T/foundry.3" "$(sole_start_of local "$T/foundry")" && same || red "mixed: a --harness or a variable of the caller's changed a kit or a start line, or had something carried in"
echo "mixed: green (--harness codex and the caller's HARNESS, VAULT_HOST, ONEIRON_MODEL and MEMORY_DIRS: the same kits and start lines, nothing more carried in)"

# ---- ssh: the company's --vault-host, Sol's remote wrapper
move company "$T/far" -- --vault-host far-vault --definition "$REF" foundry "$CO" || red "ssh: it did not move in: $(last "$T/far" 3)"
grep -q '^SEAT = .*"host": "far-vault"' "$CO/.oneiron/kit.txt" || red "ssh: the kit is not the ssh form for far-vault"
: > "$T/ssh.hosts"
one_seat ssh "$T/far" "$CO/.oneiron/kit.txt" foundry sol "$SOL_MODEL" || red "ssh: $WHY"
[ "$(cat "$T/ssh.hosts")" = far-vault ] || red "ssh: the start line did not run on far-vault through ssh: $(start_of ssh "$T/far" | cut -c1-200)"
echo "ssh: green (--vault-host: the kit's ssh form and the start line through ssh name the same seat)"

# ---- model: the kit's own rule of a model it cannot say
move company "$T/odd" -- --definition "$(ref "$SOL" 4)" foundry "$CO" || red "model: it did not move in: $(last "$T/odd" 3)"
one_seat local "$T/odd" "$CO/.oneiron/kit.txt" foundry sol unknown || red "model: $WHY"
echo "model: green (an unprintable model is unknown in the kit and in the start line)"

# ---- loop: the vault's own loop, in both forms; a --vault-host makes no remote wrapper of it
own=$T/home/.claude/projects/$(printf '%s' "$BARE" | sed 's/[^A-Za-z0-9]/-/g')/memory; mkdir -p "$own" && touch "$own/a.md"
printf '#!/bin/sh\necho "$1" >> %q\nexec /usr/bin/find "$@"\n' "$T/looked" > "$T/bin/find"; chmod 700 "$T/bin/find"
move resident "$T/weaver" -- --definition "$(ref "$LOOP" 1)" weaver "$BARE" || red "loop: the resident did not move in: $(last "$T/weaver" 3)"
one_seat loop "$T/weaver" "$BARE/.oneiron/kit.txt" weaver loop glm-5.3 || red "loop: the resident: $WHY"
move company "$T/loom" -- --vault-host far-vault --definition "$(ref "$LOOP" 1)" loom "$CO" || red "loop: the company did not move in: $(last "$T/loom" 3)"
one_seat loop "$T/loom" "$CO/.oneiron/kit.txt" loom loop glm-5.3 || red "loop: the company: $WHY"
for out in weaver loom; do
  grep -q "^the [a-z]*'s native handoff (" "$T/$out" || red "loop: $out got no native handoff"
  case "$(start_of loop "$T/$out")" in *hook*|*ssh*|*oneiron-seat*) red "loop: $out is handed something to run: $(start_of loop "$T/$out")" ;; esac
  grep -iE 'claude|antigravity|codex|grok|--harness' "$T/$out" > "$T/named" && red "loop: $out names a vendor's harness: $(last "$T/named")"
done
echo "loop: green (both forms: the native handoff with the pair and the room's credentials, nothing in it to run, no ssh and no vendor's harness)"

# ---- memory: a proposal that depends on the harness, made once attach has returned it
grep -q '^the memory folder proposed' "$T/weaver" && red "memory: the loop's seat was proposed Claude Code's memory folder"
[ ! -e "$T/looked" ] || red "memory: Claude Code's memory folder was looked into for a seat that is not its own: $(last "$T/looked")"
move resident "$T/moss" -- --definition "$(ref "$CLAUDE" 1)" moss "$BARE" || red "memory: the resident did not move in: $(last "$T/moss" 3)"
one_seat local "$T/moss" "$BARE/.oneiron/kit.txt" moss claude-code opus-5.5 || red "memory: $WHY"
[ "$(grep -cF "the memory folder proposed (Claude Code; the page names none): $own: it is there and holds 1 files" "$T/moss")" = 1 ] && [ "$(cat "$T/looked")" = "$own" ] \
  || red "memory: Claude Code's seat was not proposed its memory folder, looked at once: $(grep '^the memory folder' "$T/moss" | cut -c1-300)"
# as given: BARE holds no standing page, so no line names MEM; the Owner's --memory is enough
said() { grep '^the memory folder\|^resident move-in' "$1" | cut -c1-300 | tr '\n' ' '; }
given="the memory folder $MEM: given by --memory directly, not named on the resident's page, taken READ ONLY"; mem_was=$(sums "$MEM")
move resident "$T/moss.2" -- --definition "$REF" --memory "$MEM" moss "$BARE" || red "memory: a memory folder no page names was not taken: $(last "$T/moss.2" 3)"
grep -q 'memory_not_on_page' "$T/moss.2" && red "memory: the move still speaks of a memory folder not on the page: $(grep -m 1 'memory_not_on_page' "$T/moss.2" | cut -c1-300)"
attach_had moss "$REF" && grep -qxF "$given" "$T/moss.2" && grep -q '^resident move-in green: moss: .* 1 notes carried now, 1 carried before$' "$T/moss.2" \
  || red "memory: the move did not say that it took the folder as given and carried its one file: $(said "$T/moss.2")"
python3 -I - "$STORE" "$FA/lead-moss/person" "$MEM" <<'PY' || red "memory: moss's own memory notes are not the files of the folder given, each whole"
import json, os, sys
store, person, mem = sys.argv[1:]
who = open(person).read()
held = {n["title"]: n["text"] for n in json.load(open(store))["notes"] if n["writer"] == who and n["kind"] == "memory"}
sys.exit(held != {f"carried memory of {os.path.basename(mem)}/{f}": open(os.path.join(mem, f)).read() for f in os.listdir(mem)})
PY
[ "$(sums "$MEM")" = "$mem_was" ] || red "memory: the folder given changed"
[ "$(grep -cxF "memory_folder=$MEM" "$FA/lead-moss.made")" = 1 ] || red "memory: the record does not keep the folder given: $(grep '^memory_folder=' "$FA/lead-moss.made" | tr '\n' ' ')"
line=$(fill_in "$(sed -n '/^the one command of the real move, /{n;p;q}' "$T/moss.2")" "<the standing vault>" standing "<the new seat's folder, outside the old one>" "$T/moss's new seat" "<the resident's name>" moss "<the old seat's folder>" "$BARE") \
  || red "memory: the one command lacks a place-holder"
cp "$STORE" "$T/store.was"; kept() { cmp -s "$STORE" "$T/store.was" && [ "$(sums "$MEM")" = "$mem_was" ]; }
typed bash -c "$line" > "$T/moss.3" && grep -qxF "$given" "$T/moss.3" && kept || red "memory: the one command, typed, did not give the folder again, or carried it twice: $(last "$T/moss.3" 3)"
# what stays closed: a new seat inside a folder given, a folder given inside the old seat (both before attach), a symlink
calls=$(wc -l < "$T/attach.calls"); mkdir "$BARE/inside"; ln -s "$MEM" "$T/alias"
move resident "$T/moss.4" -- --definition "$REF" --memory "$MEM" --into "$MEM/seat" moss "$BARE" && red "memory: a new seat inside a memory folder given was made"
move resident "$T/moss.5" -- --definition "$REF" --memory "$BARE/inside" moss "$BARE" && red "memory: a memory folder inside the old seat was taken"
grep -q '^resident move-in red: resident.into_the_old_seat: ' "$T/moss.4" && grep -q '^resident move-in red: .*--memory must be outside the old seat: ' "$T/moss.5" && [ "$(wc -l < "$T/attach.calls")" = "$calls" ] && kept \
  || red "memory: a new seat inside a folder given, or a folder given inside the old seat, was not refused by name before attach: $(last "$T/moss.4") $(last "$T/moss.5")"
move resident "$T/moss.6" -- --definition "$REF" --memory "$T/alias" moss "$BARE" && grep -qF "the memory folder $T/alias: a symlink, not followed, " "$T/moss.6" && kept \
  || red "memory: a symlink given was followed, or not said: $(said "$T/moss.6")"
rmdir "$BARE/inside"
# Claude Code's own folder, given: taken, and not proposed beside that
move resident "$T/moss.7" -- --definition "$(ref "$CLAUDE" 1)" --memory "$own" moss "$BARE" && grep -qF "the memory folder $own: given by --memory directly, " "$T/moss.7" && ! grep -q '^the memory folder proposed' "$T/moss.7" \
  || red "memory: Claude Code's own folder, given, was not taken, or was still proposed: $(said "$T/moss.7")"
echo "memory: green (Claude Code's folder looked for and proposed for its own seat alone, and no more once it is given; one no page names is taken by --memory as given: carried whole, left as it was, kept in the record, given again by the one command; a new seat inside it and one inside the old seat refused before attach, a symlink not followed)"

# ---- refused: by attach, or by none that takes a definition
mkdir "$T/n1" "$T/n2"; cp "$CO/HANDOVER.md" "$T/n1"; cp "$CO/HANDOVER.md" "$T/n2"; cp "$STORE" "$T/store.was"
none() {   # none <what is said>: both forms red with it, nothing carried in and no kit
  local form out
  for form in resident company; do
    out=$T/none.$form
    move "$form" "$out" ONEIRON_MODEL=callers-own -- --harness codex --definition "$2" "no-$form" "$T/n$1" && red "refused: the $form's move went on: $(last "$out")"
    tail -n 1 "$out" | grep -qF -- "$form move-in red: $3" || red "refused: the $form's move did not say so: $(last "$out")"
  done
  [ ! -e "$T/n$1/.oneiron" ] && cmp -s "$STORE" "$T/store.was" || red "refused: something was carried in, or a kit was written"
}
none 1 "$(ref "$SOL" 99)" "the stand-in attach: no such saved version"
touch "$T/attach.takes-none"; none 2 "$REF" "attach returned no harness for the definition given for no-"; rm "$T/attach.takes-none"
echo "refused: green (a REF attach refuses, and an attach that takes none, end both forms red by name; nothing carried in, no kit guessed)"

# ---- plain: no definition, the forms and the lines as they were
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made"; }
mkdir "$T/plain"; cp "$CO/HANDOVER.md" "$T/plain"
move company "$T/waits" -- quarry "$T/plain" || red "plain: the company with no harness did not move in: $(last "$T/waits")"
attach_had quarry || red "plain: attach was called with more than the name: $(last "$T/attach.calls")"
[ "$(grep -c "^the kit waits for the harness's name: run the move again with --harness " "$T/waits")" = 1 ] && [ ! -e "$T/plain/.oneiron" ] && [ "$(headings "$T/waits")" = 0 ] || red "plain: the company with no harness was not told that its kit waits"
move company "$T/quarry" ONEIRON_MODEL=callers-own -- --harness codex quarry "$T/plain" || red "plain: the company did not move in: $(last "$T/quarry")"
# old_line <name> <folder>: the start line of a company moved in with no definition, as it was before there were any
old_line() { printf '%s\n' "cd $(printf %q "$2") && export ONEIRON_DOOR=$(printf %q "$FA.seats") ONEIRON_AS=$(printf %q "$FA/lead-$1") ONEIRON_PLACE=$(printf %q "$(rec "$1" place)") ONEIRON_ROOM=$(rec "$1" room) && $(printf %q "$PROGRAM") hook start --query \"\$TASK\""; }
old=$(old_line quarry "$T/plain")
starts_as local "$T/quarry" "$old" && ! grep -q -e '--definition' -e '^the same move again' "$T/quarry" || red "plain: the company's lines are not as they were, under $(headings "$T/quarry") heading(s): $(start_of local "$T/quarry")"
move resident "$T/fern" -- fern "$BARE" || red "plain: the resident did not move in: $(last "$T/fern" 3)"
attach_had fern && one_seat local "$T/fern" "$BARE/.oneiron/kit.txt" fern claude-code unknown || red "plain: the resident by default: ${WHY:-attach was called with more than the name}"
grep -qF 'move_resident_in.sh --harness <claude-code|antigravity|codex|grok> --into ' "$T/fern" || red "plain: the resident's one command is not as it was"
move resident "$T/reed" ONEIRON_MODEL=callers-own -- --harness sol reed "$BARE" || red "plain: the resident with --harness sol did not move in: $(last "$T/reed" 3)"
one_seat local "$T/reed" "$BARE/.oneiron/kit.txt" reed sol callers-own || red "plain: the resident with --harness sol: $WHY"
echo "plain: green (attach NAME alone; the kit that waits, the company's old start line and the resident's defaults as they were; a resident takes --harness sol too)"
# ---- scoped: in a shell that sourced the two files, the caller's own HARNESS and ONEIRON_MODEL across moves by a definition
mkdir "$T/seats"; for name in kiln forge lark wren; do mkdir "$T/seats/$name" && cp "$CO"/*.md "$T/seats/$name"; done
cat > "$T/caller.sh" <<'SH'
. tools/m3/move_resident_in.sh && . tools/m3/move_company_in.sh && m1_config && trial_vault || exit 1
seats=$1 REF=$2 NONE=$3 NO_SSH=$4
# own: the two as this shell holds them: the value and whether it is exported, or that it is unset
own() { local v; for v in HARNESS ONEIRON_MODEL; do declare -p "$v" 2> /dev/null || echo "$v is unset"; done; }
# given <moved|refused> <move> <name> <REF>: the move by that definition ends so; what else a move leaves its caller is there
# (START as it was printed, or WHY); and the two are as they were before it
given() {
  local was got=moved; was=$(own); WHY="" START=""
  "$2" "$3" "$seats/$3" "$4" > "$T/$3.given" || got=refused
  [ "$got" = "$1" ] || { echo "$2 $3 by a definition was $got, not $1: ${WHY:-no reason}"; exit 1; }
  if [ "$got" = moved ]; then [ -n "$START" ] && grep -qxF -- "$START" "$T/$3.given"; else [ -n "$WHY" ]; fi \
    || { echo "$2 $3 by a definition was $got and left its caller no START as printed, or no WHY"; exit 1; }
  [ "$(own)" = "$was" ] || { echo "$2 $3 by a definition was $got and left its caller's two as:" $(own) "(they were:" $was")"; exit 1; }
}
plain() { "$1" "$2" "$seats/$2" > "$T/$2" || { echo "$1 $2 with no definition did not move in: $WHY"; exit 1; }; }
# HARNESS set and empty, as a command given no --harness has it, and a model that is not exported
HARNESS="" ONEIRON_MODEL=callers-own
given moved move_company_in forge "$REF"
given moved move_resident_in lark "$REF"
# both unset: unset again and not empty, so that the resident's default stands
unset HARNESS ONEIRON_MODEL
given moved move_company_in forge "$REF"
given moved move_resident_in wren "$REF"
given refused move_resident_in wren "$NONE"
[ -z "${HARNESS+x}" ] && [ -z "${ONEIRON_MODEL+x}" ] || { echo "HARNESS or ONEIRON_MODEL, unset before a refused definition, is set after it"; exit 1; }
plain move_resident_in wren
# HARNESS named and the model exported: refused by attach, and by --vault-host once attach has answered; then made
HARNESS=codex; export ONEIRON_MODEL=callers-own
given refused move_company_in kiln "$NONE"
VAULT_HOST=far-vault given refused move_company_in kiln "$NO_SSH"
plain move_company_in kiln
given moved move_company_in forge "$REF"
plain move_company_in forge
given moved move_resident_in lark "$REF"
plain move_resident_in lark
SH
typed M2_VAULT=standing T="$T/sourced" bash "$T/caller.sh" "$T/seats" "$REF" "$(ref "$SOL" 99)" "$(ref "$CLAUDE" 1)" > "$T/scoped.said" || red "scoped: $(last "$T/scoped.said")"
for name in kiln forge; do
  grep -q "^the kit waits for the harness's name" "$T/sourced/$name" && red "scoped: the company $name lost its caller's codex to the definition before: its kit waits"
  starts_as local "$T/sourced/$name" "$(old_line "$name" "$T/seats/$name")" || red "scoped: the next plain move of the company $name printed another start line: $(last "$T/sourced/$name")"
  grep -q "^Codex: two files in the seat's workspace" "$T/seats/$name/.oneiron/kit.txt" && grep -q '^SEAT = .*"ONEIRON_HARNESS": "codex", "ONEIRON_MODEL": "callers-own"' "$T/seats/$name/.oneiron/kit.txt" \
    || red "scoped: the next plain move of the company $name wrote a kit that is not its caller's codex and model"
done
one_seat local "$T/sourced/lark" "$T/seats/lark/.oneiron/kit.txt" lark codex callers-own || red "scoped: the next plain move of a resident whose caller names codex: $WHY"
one_seat local "$T/sourced/wren" "$T/seats/wren/.oneiron/kit.txt" wren claude-code unknown || red "scoped: the next plain move of a resident whose caller names no harness: $WHY"
echo "scoped: green (both functions sourced: after a definition refused by attach or for its --vault-host, and after one that moved in, the caller's HARNESS and ONEIRON_MODEL are unset, unexported or exported as they were; the next plain move writes the caller's codex kit and start line, or the resident's default)"

# ---- ssh-refused: --vault-host is held to the harness attach returned, and before anything is carried in
mkdir "$T/unmoved" && cp "$CO"/*.md "$T/unmoved"; cp "$STORE" "$T/store.was"
for seat in "claude-code $CLAUDE 1" "antigravity $OTHERS 1" "unheard-of $OTHERS 2"; do
  read -r harness id version <<< "$seat"; out=$T/unmoved.$harness
  move company "$out" -- --vault-host far-vault --definition "$(ref "$id" "$version")" unmoved "$T/unmoved" && red "ssh-refused: the company moved in by $harness's definition: $(last "$out")"
  tail -n 1 "$out" | grep -qF -- "company move-in red: --vault-host only supports codex, grok, or sol (not $harness)" || red "ssh-refused: the move did not say why $harness's definition is refused: $(last "$out")"
  [ ! -e "$T/unmoved/.oneiron" ] && cmp -s "$STORE" "$T/store.was" || red "ssh-refused: by $harness's definition something was carried in, or a kit was written"
done
for seat in "sol $SOL 3 $SOL_MODEL" "codex $OTHERS 3 gpt-6.2" "grok $OTHERS 4 grok-5"; do
  read -r harness id version model <<< "$seat"
  move company "$T/reached" -- --vault-host far-vault --harness claude-code --definition "$(ref "$id" "$version")" foundry "$CO" || red "ssh-refused: the company did not move in by $harness's definition: $(last "$T/reached")"
  grep -q "^${harness^}: two files in the seat's workspace" "$CO/.oneiron/kit.txt" && grep -q '^SEAT = .*"host": "far-vault"' "$CO/.oneiron/kit.txt" || red "ssh-refused: by $harness's definition the kit is not its ssh form for far-vault"
  one_seat ssh "$T/reached" "$CO/.oneiron/kit.txt" foundry "$harness" "$model" || red "ssh-refused: by $harness's definition: $WHY"
  [ "$(cat "$T/ssh.hosts")" = far-vault ] || red "ssh-refused: by $harness's definition the start line did not run on far-vault through ssh"
done
echo "ssh-refused: green (--vault-host beside a definition of claude-code, antigravity or a harness with no ssh form is red by name, no note or turn carried in and no kit written; beside Sol's, Codex's and Grok's it gives their ssh kit and start line, --harness claude-code or not)"

# ---- self-check: the kit checker and the comparison of start lines, against what each once let pass
mkdir "$T/sham"
# sham_kit <own|beside|room|ssh|gone>: the company's Sol kit as `company` got it (own), or with a line of TOML that names the
# same seat, here, before its one JSON entry, and that entry as it was (beside), of another room, run through ssh, or gone
sham_kit() {
  python3 -I - "$1" "$T/foundry.kit" > "$T/sham/kit.txt" <<'PY'
import json, shlex, sys, tomllib
how, kit = sys.argv[1:]
for line in open(kit, encoding="utf-8"):
    if how != "own" and line.startswith('{"mcpServers"'):
        entry = json.loads(line)["mcpServers"]["oneiron"]
        right = {"command": entry["command"], "args": entry["args"]}
        toml = "mcp_servers.oneiron = { " + ", ".join(f"{k} = {json.dumps(v)}" for k, v in right.items()) + " }"
        assert tomllib.loads(toml)["mcp_servers"]["oneiron"] == right
        print(toml)
        if how == "gone": continue
        if how == "room": entry["args"] = ["ONEIRON_ROOM=" + "0" * 64 if a.startswith("ONEIRON_ROOM=") else a for a in entry["args"]]
        if how == "ssh": entry.update(command="ssh", args=["-o", "BatchMode=yes", "far-vault", shlex.join(["env", *entry["args"]])])
        line = json.dumps({"mcpServers": {"oneiron": entry}}) + "\n"
    sys.stdout.write(line)
PY
}
sham_kit own && one_seat local "$T/foundry" "$T/sham/kit.txt" foundry sol "$SOL_MODEL" || red "self-check: the company's own Sol kit is refused: $WHY"
for shape in "room the kit's MCP entry names ONEIRON_ROOM '0000" "ssh the kit's MCP entry runs ssh ['-o'" "gone the kit has no MCP entry of sol's form" \
             "beside the kit has an MCP entry of another form beside sol's"; do
  read -r how why <<< "$shape"; sham_kit "$how" || red "self-check: the Sol kit to refuse ($how) could not be made"
  one_seat local "$T/foundry" "$T/sham/kit.txt" foundry sol "$SOL_MODEL" && red "self-check: a Sol kit with a right TOML entry before its JSON entry ($how) passed"
  case "$WHY" in "$why"*) ;; *) red "self-check: the Sol kit ($how) was refused for something else: ${WHY:-no reason}" ;; esac
done
line=$(sole_start_of local "$T/foundry"); starts_as local "$T/foundry" "$line" || red "self-check: the company's own output is no match for its start line"
cat "$T/loom" "$T/foundry" > "$T/sham/handoff-first"; cat "$T/foundry" "$T/loom" > "$T/sham/handoff-last"; cat "$T/foundry" "$T/foundry" > "$T/sham/twice"
for out in handoff-first handoff-last twice; do
  [ "$(start_of local "$T/sham/$out")" = "$line" ] || red "self-check: the output $out does not hold the start line it is to be refused beside"
  starts_as local "$T/sham/$out" "$line" && red "self-check: the output $out, which has a heading too many, passed for its start line"
done
starts_as local "$T/waits" "$(sole_start_of local "$T/waits")" && red "self-check: two outputs with no start line passed for alike"
echo "self-check: green (a Sol kit with a right TOML entry first is refused: for its JSON entry when that is of another room, through ssh or gone, and for holding both when that is right; an output with a native handoff before or after its start line, or with two start lines, does not pass for that start line)"
echo "definition moves: green: a resident and a company moved in by a saved definition; REF reached attach whole, and the kit and the start line of each name the harness and the model it returned, its door, key and room, with no harness and no model asked of the caller"
