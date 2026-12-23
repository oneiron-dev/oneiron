#!/usr/bin/env bash
# rehearse.sh: THE REHEARSAL of the kit of tools/m2/attach.sh, in a throwaway vault of tools/m1/lib.sh on two machines (A is
# the machine it runs on, B is reached by ssh at M1_HOST_B). It counts for nothing in step 7, which reads the trial vault.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/rehearse.sh [--keep]
# The Owner makes the vault on A and joins B, and the kit attaches a company named rehearsal (attach, kit). The Owner writes
# the company's plan. Then one turn of the lead is run with the LINES THE KIT PRINTED and nothing else: hook line 1 (the
# start command: the recall names the plan, the turn is opened in the room); an MCP session started from the printed MCP
# config, which reads the plan, writes a result and asks the Owner in the room; the Owner's two printed commands, which
# list the ask and answer it; a second MCP session, in which the lead reads the answer; hook line 2 (the end command: the
# turn is kept). Then the check of step 7 (turn_kept) finds that turn on A, with the result it names, and reads it on B.
# One line: "rehearsal green: ..." or "rehearsal red: <the first answer not expected>". --keep leaves both hosts' folders.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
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
T=$(mktemp -d /tmp/m2-rehearse.XXXXXX)
trap m1_cleanup EXIT

PLAN_TEXT="the plan of the rehearsal: read the walnut receipts first, then the ledgers, and ask in the room when a page is unclear"
RESULT_TEXT="measured: the character error rate on the first forty receipts. numbers: 1.8 percent of 9120 characters. artefact: runs/receipts-01/eval.json at commit 4f2a9c1 (the file stays there)"
TASK="read the walnut receipts as the plan says"
QUESTION="which receipts do I read first, the walnut ones or the quince ones"
ANSWER_TEXT="the walnut ones first"
M2_PLAN='{"kind":"plan","title":"The plan of the rehearsal","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"UserStated","written_from":[],"origin":null}'

# line_after <words>: the kit's line after the one that begins with those words; line_with <words> [<not these>]: the one that holds them
line_after() { grep -A1 -F -- "$1" "$T/kit" | sed -n 2p; }
line_with() { grep -F -- "$1" "$T/kit" | grep -v -F -- "${2:-ssh -o BatchMode}" | head -1; }
# owners_line <words>: the one of the Owner's two commands, which the kit prints apart from the company's lines, that holds them
owners_line() { grep -F -- "$1" "$T/kit.owner" | head -1; }
# plain <text>: bash with nothing in its environment, as a harness that was given only the kit's lines
plain() { ( cd "$T/turn" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole bash -c "$1" ); }
# session <turn|answer> <out> <the ask's turn>: an MCP session of the lead, its server started from the printed config
session() {
  python3 -I - "$HERE" "$1" "$(line_after 'MCP config (Claude Code')" "$LEAD" "$ROOM" "$PLAN_TEXT" "$RESULT_TEXT" "$(line_after 'the lead asks the Owner')" "$QUESTION" "$ANSWER_TEXT" "${3:-}" > "$T/$2" 2> "$T/$2.err" <<'PY'
import json, sys
here, do, config, lead, room, plan_text, result_text, ask, question, answer, asked = sys.argv[1:]
sys.path.insert(0, here)
import mcp_client
from mcp_client import Red, Session
mcp_client.NEEDED = ["notes_list", "notes_brief_view", "notes_create", "talk_read_room", "talk_turn_post", "talk_read_thread"]
c = json.loads(config)["mcpServers"]["oneiron"]
s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in c.get("env", {}).items()] + [c["command"]] + c["args"], 60)
try:
    got = mcp_client.opened(s, "A")
    done = lambda tool, args: s.done(tool, args, None, lead)   # no place named: the config's own
    if do == "turn":
        plans = done("notes_list", {"kind": "plan", "tag": None, "about": None, "count": None})
        if len(plans) != 1:
            raise Red(f"notes.list of the kind plan gives {len(plans)} notes, not the one plan")
        if done("notes_brief_view", {"note": plans[0]["note"]})["text"] != plan_text:
            raise Red("notes.brief.view of the plan does not give the plan's text")
        got["result"] = done("notes_create", {"kind": "result", "title": "Result: the first forty receipts", "text": result_text, "tags": [], "about": [plans[0]["note"]],
                                              "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                                              "source": "Observed", "written_from": [], "origin": None})["note"]
        head = done("talk_read_room", {"room": room, "after": None, "rows": None})["head"]
        got["ask"] = done("talk_turn_post", json.loads(ask.replace('"HEAD"', json.dumps(head)).replace("QUESTION", question))["args"])["turn"]
    else:
        page = done("talk_read_thread", {"room": room, "thread": asked, "after": None, "rows": None})
        if answer not in json.dumps(page):
            raise Red(f"talk.read.thread of the ask does not give the Owner's answer: {json.dumps(page)[:300]}")
    print(json.dumps({"ok": True, **got}))
except Red as e:
    print(json.dumps({"ok": False, "why": str(e)}))
except Exception as e:
    print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
finally:
    s.close()
PY
  [ "$(jget "$T/$2" ok)" = true ] && return 0
  WHY="the lead's MCP session ($1), started from the printed MCP config: $(jget "$T/$2" why || first "$T/$2" "$T/$2.err") $( [ -s "$T/$2.err" ] && echo "(the server said: $(first "$T/$2.err"))")"; return 1
}

rehearse() {
  need_a && need_pack notes && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  attach rehearsal && kit rehearsal > "$T/kit" && kit rehearsal owner > "$T/kit.owner" || return 1
  ! grep -q -F -- "$DOOR_A" "$T/kit" || { WHY="the lines the kit hands the company name the Owner's side of the door ($DOOR_A): $(grep -m1 -F -- "$DOOR_A" "$T/kit" | cut -c1-200)"; return 1; }
  echo "passed: the kit attached the company rehearsal: lead ${LEAD:0:12}, room ${ROOM:0:12}, the lead's key speaks on A and on B"
  sed 's/^/kit: /' "$T/kit" >&2
  ask "notes.create of the plan at the company's place, by the Owner on A" "$T/plan" oa call notes.create --place "$COMPANY" "$(fill "$M2_PLAN" TEXT "$PLAN_TEXT")" || return 1
  local plan; plan=$(unwrap < "$T/plan" > "$T/plan.json" && jget "$T/plan.json" note) || { WHY="notes.create of the plan answered no note: $(first "$T/plan")"; return 1; }
  mkdir -p "$T/turn"
  local four h1 h2 asks answer; four=$(line_with 'export ONEIRON_DOOR='); h1=$(line_with ' hook start --query '); h2=$(line_with ' hook end')
  asks=$(owners_line ' call talk.read.asks '); answer=$(owners_line ' call talk.turn.post ')
  [ -n "$four" ] && [ -n "$h1" ] && [ -n "$h2" ] && [ -n "$asks" ] && [ -n "$answer" ] || { WHY="the kit did not print the hooks' variables, the two hook lines and the Owner's two commands: $(first "$T/kit")"; return 1; }
  # the start command
  plain "$four; TASK=$(printf '%q' "$TASK"); $h1" 2> "$T/h1.err" || { WHY="hook line 1 as printed gave exit $?: $(first "$T/h1.err")"; return 1; }
  grep -q "^- note $plan:" "$T/turn/recall.txt" || { WHY="hook line 1 as printed did not recall the plan ${plan:0:12}: $(first "$T/turn/recall.txt" "$T/h1.err")"; return 1; }
  echo "passed: hook line 1 as printed recalled the plan ${plan:0:12} for the lead"
  # the MCP session: the plan read, a result written, the Owner asked
  session turn s1 || return 1
  local result q qm; result=$(jget "$T/s1" result); q=$(jget "$T/s1" ask)
  echo "passed: an MCP session started from the printed config read the plan, wrote the result ${result:0:12} and asked the Owner (ask ${q:0:12}; $(jget "$T/s1" tools) tools)"
  # the Owner's two commands
  plain "$asks" > "$T/asks" 2> "$T/asks.err" || { WHY="the Owner's first command as printed (talk.read.asks) gave exit $?: $(first "$T/asks.err" "$T/asks")"; return 1; }
  qm=$(python3 -I -c '
import json, sys
a = [a for a in json.load(open(sys.argv[1]))["output"]["asks"] if a["turn"] == sys.argv[2] and a["asker"] == sys.argv[3] and sys.argv[4] in json.dumps(a)]
if len(a) != 1: sys.exit(1)
print(a[0]["messages"][0])' "$T/asks" "$q" "$LEAD" "$QUESTION" 2>/dev/null) \
    || { WHY="the Owner's first command as printed does not list the lead's ask ${q:0:12} once with its text: $(first "$T/asks")"; return 1; }
  answer=${answer//TURN/$q}; answer=${answer//MESSAGE/$qm}; answer=${answer//ANSWER/$ANSWER_TEXT}
  plain "$answer" > "$T/answered" 2> "$T/answered.err" && [ "$(jget "$T/answered" answer)" = done ] \
    || { WHY="the Owner's second command as printed (the answer) was not done: $(first "$T/answered.err" "$T/answered")"; return 1; }
  plain "$asks" > "$T/asks2" 2> "$T/asks2.err"
  grep -q "$q" "$T/asks2" && { WHY="the lead's ask ${q:0:12} is still listed open after the Owner answered it: $(first "$T/asks2")"; return 1; }
  session answer s2 "$q" || return 1
  echo "passed: the Owner's two printed commands listed the ask and answered it, and the lead read the answer through MCP"
  # the end command
  plain "$four; TASK=$(printf '%q' "$TASK"); RESULT=$(printf '%q' "the first forty walnut receipts are read; the result is in the vault"); $h2" > "$T/h2" 2> "$T/h2.err" \
    || { WHY="hook line 2 as printed gave exit $?: $(first "$T/h2.err")"; return 1; }
  local kept; kept=$(sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$T/h2")
  [ -n "$kept" ] || { WHY="hook line 2 as printed kept no turn: $(first "$T/h2.err" "$T/h2")"; return 1; }
  echo "passed: hook line 2 as printed kept the turn ${kept:0:12}"
  # what step 7 counts
  turn_kept || return 1
  [ "$TURN" = "$kept" ] && [ "$WROTE" = "result $result" ] \
    || { WHY="the check of step 7 does not find the turn ${kept:0:12} with the result ${result:0:12} it names: it finds the turn '${TURN:0:12}' naming '$WROTE' ($(python3 -I -c 'import json, sys; print(json.dumps([[t["turn"][:12], t["end"], [m["text"] for m in t["messages"]]] for t in json.load(open(sys.argv[1]))])[:900])' "$T/a.room"))"; return 1; }
  if [ -z "$M1_HOST_B" ]; then
    WHY="the kit worked on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="with the kit's printed lines alone a turn of the lead was recalled for (the plan ${plan:0:12}), read the plan and wrote the result ${result:0:12} through MCP, asked the Owner and was answered by his two commands, and was kept (turn ${kept:0:12}); the check of step 7 finds that turn on A and reads it on B (lead ${LEAD:0:12}, room ${ROOM:0:12}; B is $M1_HOST_B)"
}

WHY=""
if rehearse; then echo "rehearsal green: $WHY"; exit 0; else echo "rehearsal red: ${WHY:-no answer}"; exit 1; fi
