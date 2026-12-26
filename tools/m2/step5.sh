#!/usr/bin/env bash
# step5.sh: M2 STEP 5, "the company's plan, decisions and results are written to the vault by its lead and read back from
# it" (row m2-memory), on two of our machines. Host A is the machine it runs on; host B is reached by ssh at M1_HOST_B
# (unset: a second host on this machine, and the step stays red), as in tools/m1.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/step5.sh [--keep]
# No new store and no new verb: a plan, a decision and a result are NOTES, told apart by the field `kind` a note carries.
# The Owner makes the vault on A and joins B (tools/m1/lib.sh), registers the three kinds (notes.kind.register: plan,
# decision, result), draws the company's own place and makes a lead as step 1 makes a builder, an agent whose role member
# reaches that place and no further. Then an MCP client (tools/m2/memory_client.py) that holds only the lead's key folder,
# the door's path and the company's place starts `<program> --as <folder> mcp --place <place>` on A. The client checks
# the lead's verbs in help and uses call for each one. As the lead it writes the plan, one decision (about the plan) and
# one result (what was measured, the numbers, where the artefact is: a path and a commit, the file stays where it is);
# revises the plan in place (memory.edit_document: the note's text is one document of the core, which keeps every version);
# lists the company's notes by kind and of all kinds, the newest first;
# reads the plan back: the revised text, and its first version at the pin the decision keeps (memory.read_document_at).
# On B, holding no id, it reads the same lists and the same plan with its first version, and writes a second result, which
# A then lists. Both hosts are stopped and started, and all of it is read back on A and on B. One line: "step 5 green:
# ..." or "step 5 red: <the first answer not expected>"; lines "passed: ..." come before it. --keep leaves both hosts'
# folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-step5.XXXXXX)
trap m1_cleanup EXIT

NAME=${M2_LEAD_NAME:-lead}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
# the lead's Grant covers the company's own place
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
# a kind of note the Owner registers: read by whoever reads the place, kept, the Dreamer may read it
M2_KIND='{"kind":"@KIND@","name":"@NAME@","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
PLAN_TITLE="The plan of ja-ocr"
FIRST_TEXT="the plan of ja-ocr: read each scanned receipt, keep every line with its confidence, ask in the room when a page is unclear"
PLAN_TEXT="the plan of ja-ocr, revised: read each scanned receipt, keep every line with its confidence, read a line under 0.6 a second time before it is kept, ask in the room when a page is unclear"
DECISION_TEXT="decided: a line whose confidence is under 0.6 is read a second time before it is kept. why: of the first forty receipts three lines were wrong, and all three were under 0.6"
RESULT_TEXT="measured: the character error rate on the first forty receipts. numbers: 1.8 percent of 9120 characters. artefact: runs/receipts-01/eval.json at commit 4f2a9c1 (the file stays there)"
SECOND_TEXT="measured: the character error rate on the same forty receipts after the second read. numbers: 0.9 percent of 9120 characters. artefact: runs/receipts-02/eval.json at commit 8d03b7e (the file stays there)"
LEAD=""; KA=""; KB=""; COMPANY=""

# make_lead: the Owner's acts at A's door, as step 1 makes a builder; the role reaches the company's place
make_lead() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member at the company's place to the lead on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$COMPANY")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member at the company's place to the lead on A did not answer done: $(first "$T/role")"; return 1; }
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the lead for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$m")" || return 1
  done
  KA=$T/lead
  ask "\`key new <folder> --person <lead>\` on A" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-lead-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the lead's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) passed "people.enrol_key of the lead's key on A answered done at once" ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the lead's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  KB=$TB/lead
  if [ -n "$M1_HOST_B" ]; then
    scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the lead's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }
  else cp -a "$KA" "$KB"; fi
}

# server_on <a|b>: the server as a harness starts it, holding only the lead's key folder, the door's path and the company's
# place, into SRV
server_on() {
  if [ "$1" = a ]; then SRV=(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" "$M1_PROGRAM" --as "$KA" mcp --place "$COMPANY"); return; fi
  local inner; inner="cd $TB && exec env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat $TB/o --as $KB mcp --place $(printf '%q' "$COMPANY")"
  if [ -n "$M1_HOST_B" ]; then SRV=("${M1_SSH[@]}" "$M1_HOST_B" "$inner"); else SRV=(bash -c "$inner"); fi
}
# said <file> <key>...: a field of the client's one JSON line, by its path (a string bare, anything else as JSON)
said() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
for k in sys.argv[2:]: d = d.get(k, "") if isinstance(d, dict) else ""
print(d if isinstance(d, str) else json.dumps(d, sort_keys=True))' "$@" 2>/dev/null; }
# lead_on <a|b> <out name> <write|read|result> [client flags...]: one turn of the lead over MCP on that machine
lead_on() {
  local side=$1 out=$T/$2 do=$3 why; shift 3
  local -a SRV; server_on "$side"
  python3 -I "$HERE/memory_client.py" --do "$do" --place "$COMPANY" --person "$LEAD" --plan-title "$PLAN_TITLE" --first-text "$FIRST_TEXT" \
    --plan-text "$PLAN_TEXT" --decision-text "$DECISION_TEXT" --result-text "$RESULT_TEXT" --second-text "$SECOND_TEXT" "$@" \
    -- "${SRV[@]}" > "$out" 2> "$out.err"
  [ "$(said "$out" ok)" = true ] && return 0
  why=$(said "$out" why)
  WHY="over MCP on ${side^^} as the lead ($do): ${why:-the client printed no answer: $(first "$out")}${why:+$( [ -s "$out.err" ] && echo " (the server said: $(first "$out.err"))")}"; return 1
}
# same <out name> <out name> <what>: two reads gave the same lists by kind, the same list by time and the same texts
same() {
  local k; for k in ids newest_first texts first; do
    [ "$(said "$T/$1" "$k")" = "$(said "$T/$2" "$k")" ] && [ -n "$(said "$T/$1" "$k")" ] \
      || { WHY="$3: its $k are $(said "$T/$2" "$k" | head -c 200), not $(said "$T/$1" "$k" | head -c 200)"; return 1; }
  done
}
restart_both() {
  stop_a; stop_b
  start_a --peer "$B_MACHINE=$(peer_door_of_b)" || return 1
  start_b --peer "$A_MACHINE=$(peer_door_of_a)" || return 1
}

step5() {
  need_a && need_pack notes && need_b || return 1
  ask "\`id\` on A (the company's own place)" "$T/company" oa id || return 1
  COMPANY=$(head -1 "$T/company"); [ -n "$COMPANY" ] || { WHY="\`id\` on A drew no place for the company"; return 1; }
  # a kind's row is read by whoever is in its place: the three are registered at the company's
  local k; for k in plan decision result; do
    ask "notes.kind.register of the kind $k at the company's place on A" "$T/kind.$k" oa call notes.kind.register --place "$COMPANY" "$(fill "$M2_KIND" KIND "$k" NAME "${k^}")" || return 1
    [ "$(jget "$T/kind.$k" answer)" = done ] || { WHY="notes.kind.register of the kind $k at the company's place on A did not answer done: $(first "$T/kind.$k")"; return 1; }
  done
  make_lead || return 1
  # the lead's first turn, on A
  lead_on a w write || return 1
  local plan decision result; plan=$(said "$T/w" wrote plan); decision=$(said "$T/w" wrote decision); result=$(said "$T/w" wrote result)
  [ "$(said "$T/w" ids)" = "{\"decision\": [\"$decision\"], \"plan\": [\"$plan\"], \"result\": [\"$result\"]}" ] \
    || { WHY="notes.list by kind on A does not give the plan ${plan:0:12}, the decision ${decision:0:12} and the result ${result:0:12}, each under its kind: $(said "$T/w" ids | head -c 300)"; return 1; }
  [ "$(said "$T/w" newest_first)" = "[\"$result\", \"$decision\", \"$plan\"]" ] \
    || { WHY="notes.list of all kinds on A is not the result, the decision, the plan (the newest first): $(said "$T/w" newest_first | head -c 300)"; return 1; }
  passed "over MCP on A the lead wrote the plan ${plan:0:12}, the decision ${decision:0:12} and the result ${result:0:12}, revised the plan, listed each under its kind and all three the newest first, and read the plan back: the revised text, and the first version at the pin its decision keeps ($(said "$T/w" tools) tools)"
  # the lead's next turn, on B, holding no id
  lead_on b rb read --secs 120 || return 1
  same w rb "the lead's read on B is not the read on A" || return 1
  passed "over MCP on B the lead, holding no id, read the same lists by kind, the same plan (revised, and its first version) and the same texts"
  lead_on b sb result || return 1
  local second; second=$(said "$T/sb" note)
  lead_on a ra read --results 2 --secs 120 || return 1
  [[ "$(said "$T/ra" ids result)" == *"\"$second\""* ]] && [ "$(said "$T/ra" texts "$second")" = "$SECOND_TEXT" ] \
    || { WHY="notes.list of the kind result on A does not give the result ${second:0:12} written on B with its text: $(said "$T/ra" ids result | head -c 300)"; return 1; }
  passed "the second result ${second:0:12}, written over MCP on B, is listed and read on A"
  # a stop and a start of both hosts; then all of it read back on A and on B
  restart_both || return 1
  local s; for s in a b; do
    lead_on "$s" "after.$s" read --results 2 --secs 120 || return 1
    same ra "after.$s" "after a stop and a start the lead's read on ${s^^} is not the read before it" || return 1
    passed "after a stop and a start the plan, its first version, the decision and both results read back as the lead on ${s^^}"
  done
  if [ -z "$M1_HOST_B" ]; then
    WHY="all of it held on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="through MCP as the lead, the plan, a decision and a result were written, the plan was revised and its first version kept, the list by kind showed all three, B read the same and its own result was listed on A, and all of it was read back after a stop and a start (lead ${LEAD:0:12}, an agent whose role member reaches the company's place; notes of the kinds plan, decision and result, registered by the Owner; plan ${plan:0:12} revised by memory.edit_document, its first version read by memory.read_document_at at the pin the decision ${decision:0:12} keeps; results ${result:0:12} and ${second:0:12}; B is $M1_HOST_B)"
}

WHY=""
if step5; then echo "step 5 green: $WHY"; exit 0; else echo "step 5 red: ${WHY:-no answer}"; exit 1; fi
