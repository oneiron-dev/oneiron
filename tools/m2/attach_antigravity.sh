#!/usr/bin/env bash
# attach_antigravity.sh: THE KIT'S WIRING FOR ANTIGRAVITY, checked with the printed files alone (row attach-antigravity).
# Host A is the machine it runs on; host B is reached by ssh at M1_HOST_B (the environment, else m1.env, as tools/m1 reads
# it; unset: a second host on this machine).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/attach_antigravity.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as M1's grader builds it. In its own vault (tools/m1/lib.sh, each
# host with the seats' side of its door: seat.sh) the kit attaches a company named agy-check and prints its lines as
# `tools/m2/attach.sh --harness antigravity` prints them (attach and kit of attach.sh, HARNESS=antigravity). Then:
#   the three files of a harness on A are written into a workspace as printed (.agents/plugins/oneiron-vault/plugin.json
#   and mcp_config.json, .agents/hooks.json) and each parses as JSON, as do the two of a harness on another machine; no
#   line names the Owner's side of the door;
#   PreInvocation opens a turn at the first model call of each of two prompts in one conversation. Its system message
#   recalls the plan the Owner wrote before that prompt. A later invocation or a subagent opens nothing;
#   the server of mcp_config.json, started as printed, lists the seat's tools, and the lead writes a result through it;
#   Stop reads the transcript and completes the very turn the start opened. Read back with the lead's key, each turn
#   holds what the lead said, the first also the result it wrote (what M2's step 7 counts as a real turn).
# One line on the standard output: "attach antigravity green: ..." or "attach antigravity red: <the first answer not
# expected>"; the lines "passed: ..." and the kit's lines go to the standard error. Its hosts are stopped. --keep leaves
# both hosts' folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=attach.sh
. "$HERE/attach.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-agy.XXXXXX)
trap m1_cleanup EXIT

NAME=agy-check
PLUGIN=oneiron-vault
CONVERSATION=ec33ebf9-0cba-4100-8142-c61503f6c587
PLAN_TEXT="the plan of the check: read the walnut receipts first, then the ledgers"
RESULT_TEXT="measured: the character error rate on the first forty receipts. numbers: 1.8 percent of 9120 characters. artefact: runs/receipts-01/eval.json at commit 4f2a9c1"
TASK="read the walnut receipts as the plan says"
SAID="the first forty walnut receipts are read; the result is in the vault"
M2_PLAN='{"kind":"plan","title":"The plan of the check","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"UserStated","written_from":[],"origin":null}'

# build: M1_PROGRAM, the program of this tree (as tools/m2/idle.sh builds it), when none is named
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}
# line_after <words>: the kit's line after the one that holds those words
line_after() { grep -A1 -F -- "$1" "$T/kit" | sed -n 2p; }
# written <file under the workspace's .agents> <words of its path line>: the printed line is written there and parses as JSON
written() {
  mkdir -p "$(dirname "$T/$1")" && line_after "$2" > "$T/$1"
  python3 -I -c 'import json, sys; json.load(open(sys.argv[1]))' "$T/$1" 2> /dev/null && return 0
  WHY="the line the kit prints after '$2' does not parse as JSON: $(first "$T/$1")"; return 1
}
# hooked <event> <payload JSON>: the command of that event in the written hooks.json, run in the workspace with nothing in
# its environment and the payload on its standard input; its answer in $T/<event>.out, what it said beside it in .err.
# Antigravity runs its hooks as its own children and lives through both prompts of the session, while the MCP
# server runs beside it; a hook start names that living harness in its mark (row m3-killed-hook-start-is-closed-at-next),
# and a start whose harness is gone is closed by the next one. So every hook line runs here as the child of ONE process
# that stands for Antigravity ($T/agy.sh, a script, so it is no mere runner of a hook line) and lives until the second
# Stop has run (row attach-antigravity-check-green-on-head).
AGY_PID=""
hooked() {
  local line i
  line=$(python3 -I -c 'import json, sys; h = json.load(open(sys.argv[1]))["oneiron"][sys.argv[2]]; assert len(h) == 1 and h[0]["type"] == "command"; print(h[0]["command"])' "$T/ws/.agents/hooks.json" "$1" 2> /dev/null) \
    || { WHY="hooks.json as printed has no one command for the event $1: $(first "$T/ws/.agents/hooks.json")"; return 1; }
  if [ -z "$AGY_PID" ]; then
    cat > "$T/agy.sh" <<'AGY'
# the harness of the session: each hook line its own child, with the payload on its standard input
T=$1; CHECK=$2; stops=0
cd "$T/ws" || exit 1
while [ "$stops" -lt 2 ] && [ "$SECONDS" -lt 900 ] && kill -0 "$CHECK" 2> /dev/null; do
  [ -e "$T/agy.next" ] || { sleep 0.1; continue; }
  event=$(cat "$T/agy.next"); rm -f "$T/agy.next"
  env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole sh -c "$(cat "$T/agy.line")" < "$T/agy.payload" > "$T/$event.out" 2> "$T/$event.err"
  echo "$?" > "$T/$event.rc"
  [ "$event" != Stop ] || ((++stops))
done
AGY
    bash "$T/agy.sh" "$T" "$$" > /dev/null 2>&1 & AGY_PID=$!
  fi
  printf '%s' "$line" > "$T/agy.line"; printf '%s' "$2" > "$T/agy.payload"; rm -f "$T/$1.rc"
  echo "$1" > "$T/agy.next"
  for i in $(seq 1 3000); do
    [ -s "$T/$1.rc" ] && break
    kill -0 "$AGY_PID" 2> /dev/null || break
    sleep 0.1
  done
  [ -s "$T/$1.rc" ] || { WHY="the harness that runs the hook lines ended or did not run the hook $1 in 300 s: $(first "$T/$1.err" "$T/$1.out")"; return 1; }
  [ "$(cat "$T/$1.rc")" = 0 ] || { WHY="the command of the hook $1 as printed gave exit $(cat "$T/$1.rc"): $(first "$T/$1.err" "$T/$1.out")"; return 1; }
}
# payload <event> [<more fields as JSON>]: what Antigravity gives a hook on its standard input (antigravity.google/docs/hooks)
payload() { python3 -I -c '
import json, sys
ws, event, task, conversation, more = sys.argv[1:]
print(json.dumps({"hookEventName": event, "cwd": ws, "conversationId": conversation, "rootConversationId": conversation, "workspacePaths": [ws],
                  "transcriptPath": ws + "/transcript.jsonl", "artifactDirectoryPath": ws, "modelName": "gemini-3.6-flash-medium", "lastUserInput": task, **json.loads(more or "{}")}))' "$T/ws" "$1" "$TASK" "$CONVERSATION" "${2:-}"; }
# tools_listed: an MCP session started from the written mcp_config.json lists the seat's tools and writes the lead's result
tools_listed() {
  python3 -I - "$HERE" "$T/ws/.agents/plugins/$PLUGIN/mcp_config.json" "$LEAD" "$RESULT_TEXT" > "$T/mcp" 2> "$T/mcp.err" <<'PY'
import json, sys
here, config, lead, result_text = sys.argv[1:]
sys.path.insert(0, here)
import mcp_client
from mcp_client import Red, Session
mcp_client.NEEDED = ["notes_list", "notes_brief_view", "notes_create", "talk_read_room", "talk_turn_post", "talk_read_thread"]
c = json.load(open(config))["mcpServers"]["oneiron"]
s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in c.get("env", {}).items()] + [c["command"]] + c["args"], 60)
try:
    got = mcp_client.opened(s, "A")
    got["result"] = s.done("notes_create", {"kind": "result", "title": "Result: the first forty receipts", "text": result_text, "tags": [], "about": [],
                                            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                                            "source": "Observed", "written_from": [], "origin": None}, None, lead)["note"]
    print(json.dumps({"ok": True, **got}))
except Red as e:
    print(json.dumps({"ok": False, "why": str(e)}))
except Exception as e:
    print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
finally:
    s.close()
PY
  [ "$(jget "$T/mcp" ok)" = true ] && return 0
  WHY="the MCP server of mcp_config.json as printed: $(jget "$T/mcp" why || first "$T/mcp" "$T/mcp.err") $( [ -s "$T/mcp.err" ] && echo "(the server said: $(first "$T/mcp.err"))")"; return 1
}

# ignored <case> <fields>: a filtered call must leave even an in-progress turn alone.
ignored() {
  room_of a "$T/before-ignore.room" || return 1
  hooked PreInvocation "$(payload PreInvocation "$2")" || return 1
  room_of a "$T/after-ignore.room" || return 1
  python3 -I -c '
import json, sys
reply, before, after = (json.load(open(path)) for path in sys.argv[1:])
assert reply == {} and before == after' "$T/PreInvocation.out" "$T/before-ignore.room" "$T/after-ignore.room" \
    || { WHY="PreInvocation $1 did not answer {} with the room unchanged: $(first "$T/PreInvocation.out" "$T/PreInvocation.err")"; return 1; }
  echo "passed: PreInvocation $1 answered {} and opened no turn in the room"
}

# start_prompt <plan text>: the Owner writes a plan; the first invocation must recall that very note.
start_prompt() {
  ask "notes.create of the plan at the company's place, by the Owner on A" "$T/plan" oa call notes.create --place "$COMPANY" "$(fill "$M2_PLAN" TEXT "$1")" || return 1
  plan=$(unwrap < "$T/plan" > "$T/plan.json" && jget "$T/plan.json" note) || { WHY="notes.create of the plan answered no note: $(first "$T/plan")"; return 1; }
  room_of a "$T/before.room" || return 1
  hooked PreInvocation "$(payload PreInvocation '{"invocationNum": 0}')" || return 1
  python3 -I -c '
import json, sys
steps = json.load(open(sys.argv[1]))["injectSteps"]
sys.exit(0 if len(steps) == 1 and ("- note " + sys.argv[2] + ":") in steps[0]["systemMessage"]["systemMessage"] else 1)' "$T/PreInvocation.out" "$plan" 2> /dev/null \
    || { WHY="the command of the hook PreInvocation as printed did not answer with JSON whose one system message recalls the plan ${plan:0:12}: $(first "$T/PreInvocation.out" "$T/PreInvocation.err")"; return 1; }
  room_of a "$T/open.room"
}

# stop_prompt: append to the same transcript, then compare the room before the prompt, at start and at Stop.
stop_prompt() {
  python3 -I -c '
import json, sys
with open(sys.argv[1], "a+") as transcript:
    transcript.seek(0)
    start = len(transcript.readlines())
    rows = [{"type": "USER_INPUT", "source": "USER_EXPLICIT", "content": "<USER_REQUEST>\n" + sys.argv[2] + "\n</USER_REQUEST>"}]
    if start == 0:
        rows += [{"type": "PLANNER_RESPONSE", "source": "MODEL", "tool_calls": [{"name": "call_mcp_tool", "args": {}}]},
                 {"type": "GENERIC", "source": "MODEL", "content": "the answer of a tool"}]
    rows.append({"type": "PLANNER_RESPONSE", "source": "MODEL", "content": sys.argv[3]})
    for i, row in enumerate(rows, start):
        print(json.dumps({"step_index": i, "status": "DONE", **row}), file=transcript)' "$T/ws/transcript.jsonl" "$TASK" "$SAID" \
    || { WHY="could not write the transcript"; return 1; }
  hooked Stop "$(payload Stop '{"executionNum": 0, "terminationReason": "NO_TOOL_CALL", "error": "", "fullyIdle": true, "continuationActive": false}')" || return 1
  python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); sys.exit(0 if isinstance(d, dict) and d.get("decision") == "stop" else 1)' "$T/Stop.out" 2> /dev/null \
    || { WHY="the command of the hook Stop as printed did not answer with JSON that lets the session stop: $(first "$T/Stop.out" "$T/Stop.err")"; return 1; }
  kept=$(sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$T/Stop.err")
  [ -n "$kept" ] || { WHY="the command of the hook Stop as printed kept no turn: $(first "$T/Stop.err" "$T/Stop.out")"; return 1; }
  room_of a "$T/a.room" || return 1
  python3 -I -c '
import json, sys
folder, kept, lead, opened, conversation, task, said = sys.argv[1:]
def turns(name):
    return {t["turn"]: t for t in json.load(open(f"{folder}/{name}.room"))}
before, start, end = turns("before"), turns("open"), turns("a")
assert kept not in before and start.keys() == end.keys() == before.keys() | {kept}
assert start[kept]["row"]["author"] == end[kept]["row"]["author"] == lead
assert start[kept]["end"] == "Incomplete" and end[kept]["end"] == "Complete"
first = start[kept]["messages"][0]["text"]
assert first.startswith(opened) and "session: " + conversation in first.splitlines() and task in first
assert end[kept]["messages"][0]["text"] == first
assert any(said in m["text"] for m in end[kept]["messages"][1:])' "$T" "$kept" "$LEAD" "$M2_OPENED" "$CONVERSATION" "$TASK" "$SAID" \
    || { WHY="expected one new turn for '$TASK', opened by PreInvocation and completed by Stop (${kept:0:12}) with the transcript response"; return 1; }
}

check() {
  build || return 1
  need_a && need_pack notes && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  HARNESS=antigravity
  attach "$NAME" && kit "$NAME" > "$T/kit" || return 1
  ! grep -q -F -- "$DOOR_A" "$T/kit" || { WHY="the lines the kit hands the company name the Owner's side of the door ($DOOR_A): $(grep -m1 -F -- "$DOOR_A" "$T/kit" | cut -c1-200)"; return 1; }
  sed 's/^/kit: /' "$T/kit" >&2
  # the files, written as printed
  written "ws/.agents/plugins/$PLUGIN/plugin.json" "/plugins/$PLUGIN/plugin.json:" \
    && written "ws/.agents/plugins/$PLUGIN/mcp_config.json" "/plugins/$PLUGIN/mcp_config.json, for a harness on A" \
    && written ws/.agents/hooks.json "/hooks.json, for a harness on A" \
    && written "far/.agents/plugins/$PLUGIN/mcp_config.json" "/plugins/$PLUGIN/mcp_config.json, for a harness on another machine" \
    && written far/.agents/hooks.json "/hooks.json, for a harness on another machine" || return 1
  echo "passed: the kit attached the company $NAME (lead ${LEAD:0:12}, room ${ROOM:0:12}) and its Antigravity files parse as JSON: plugin.json, mcp_config.json and hooks.json for a harness on A, mcp_config.json and hooks.json for one on another machine"
  python3 -I -c '
import json, sys
for path in sys.argv[1:]:
    hooks = json.load(open(path))["oneiron"]
    assert set(hooks) == {"PreInvocation", "Stop"}
    for commands in hooks.values():
        assert isinstance(commands, list) and len(commands) == 1
        assert commands[0]["type"] == "command" and commands[0]["command"].strip()' "$T/ws/.agents/hooks.json" "$T/far/.agents/hooks.json" \
    || { WHY="expected one command each for PreInvocation and Stop alone in both hooks.json files"; return 1; }
  echo "passed: both hooks.json files bind PreInvocation and Stop once each, with no SessionStart"
  local plan kept
  ignored "for a subagent (rootConversationId differs from conversationId)" '{"invocationNum": 0, "rootConversationId": "other-root"}' || return 1
  start_prompt "$PLAN_TEXT" || return 1
  echo "passed: the hook PreInvocation as printed answered through the keyed door with JSON whose system message recalls the plan ${plan:0:12}"
  # the MCP server
  tools_listed || return 1
  local result; result=$(jget "$T/mcp" result)
  echo "passed: the MCP server of mcp_config.json as printed listed $(jget "$T/mcp" tools) tools to the lead, and the lead wrote the result ${result:0:12} through it"
  ignored "at the later invocation (invocationNum: 1)" '{"invocationNum": 1}' || return 1
  stop_prompt || return 1
  notes_of a "$T/a.notes" || return 1
  local got; got=$(real_turn "$T/a.room" "$T/a.notes" "$kept")
  [ "${got%%$'\n'*}" = "$kept result $result" ] && grep -q -F -- "$SAID" "$T/a.room" \
    || { WHY="the turn ${kept:0:12} the hook Stop kept is not read back in the room, with the lead's key, as the turn the start opened, complete, with what the lead said and the result ${result:0:12}: real_turn gives '${got:0:120}' ($(python3 -I -c 'import json, sys; print(json.dumps([[t["turn"][:12], t["end"], [m["text"] for m in t["messages"]]] for t in json.load(open(sys.argv[1]))])[:700])' "$T/a.room"))"; return 1; }
  echo "passed: the hook Stop as printed answered with JSON that lets the session stop and kept the turn ${kept:0:12}, read back with the lead's key: opened by the start, complete, with what the lead said and the result ${result:0:12}"

  local first_plan=$plan first_turn=$kept
  TASK="where should the indigo invoices be filed"
  SAID="the indigo invoices go in the cedar archive"
  start_prompt "file the indigo invoices in the cedar archive" || return 1
  [ "$plan" != "$first_plan" ] || { WHY="the Owner did not write a new plan between prompts"; return 1; }
  echo "passed: the second prompt's PreInvocation system message recalls the new note ${plan:0:12} the Owner wrote after the first Stop"
  stop_prompt || return 1
  echo "passed: both prompts in one conversation opened exactly one turn each and Stop completed that same turn (${first_turn:0:12}, ${kept:0:12}); the first turn's wrote: line names the lead's result ${result:0:12}"
  WHY="both files parse as JSON (.agents/hooks.json and .agents/plugins/$PLUGIN/mcp_config.json with its plugin.json, as \`attach.sh --harness antigravity\` prints them for a harness on A and for one on another machine; no line names the Owner's side of the door), hook start and hook end answer through the keyed door (PreInvocation recalled both plans as system messages; Stop completed both turns, the first with the result ${result:0:12}), the MCP command lists the seat's tools ($(jget "$T/mcp" tools) tools; lead ${LEAD:0:12}, room ${ROOM:0:12}; B is ${M1_HOST_B:-on this machine})"
}

WHY=""
if check >&2; then echo "attach antigravity green: $WHY"; exit 0; else echo "attach antigravity red: ${WHY:-no answer}"; exit 1; fi
