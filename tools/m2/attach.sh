#!/usr/bin/env bash
# attach.sh: THE KIT that attaches a company to a vault that stands (row m2-company-turn; M2 step 7, its first half). The
# company's lead stays in its own harness (Claude Code, Antigravity, a loop) and works with the vault through the door, as
# the person whose key the kit makes. THE COMPANY IS HANDED ONLY ITS OWN KEYED DOOR: the seats' side of the vault's door
# (`run --seats <path>`, a socket outside the keys folder), where a call is proved by the caller's own key or not carried;
# nothing it is handed names the Owner's side, <keys>/door. Host A is the machine this runs on; host B is reached by ssh.
#   [M1_HOST_B=<ssh name>] bash tools/m2/attach.sh [--harness claude-code|antigravity|codex|grok|sol] [--vault-host <ssh name>]
#       [--parent <project-id> | --project <existing-project-id>] [--tools <csv>] <company>
#   [M1_HOST_B=<ssh name>] bash tools/m2/attach.sh --definition <REF> [--vault-host <ssh name>] <company>
#   [M1_HOST_B=<ssh name>] bash tools/m2/attach.sh rekey <company>   (same as tools/m3/rekey_resident.sh <company>: re-keys an already-attached resident holding a shared copied key on A and B to a distinct key made on each host, and retires the old shared key; checked by tools/m3/resident_rekey_test.sh)
# The vault is the trial vault of tools/m2/trial.sh (tools/m2/rehearse.sh sources this file and attaches to a throwaway
# vault). With the Owner's key at A's door it:
#   installs the packs notes and talk when their verbs are not in force (and waits for them on B);
#   starts the company's project under the root or --parent, or joins a non-root --project (tools/m2/company_project.sh):
#   its place is the company's place, where the kinds plan, decision and result are registered (docs/ops/attach.md), and
#   the room its start makes is the company's room, with the lead in it;
#   makes the lead: a person of the kind agent, named as the company, the role member at the company's place and no
#   further (its own notes, its room, its asks: not a second Owner), both machines named for it, a key of its own on each
#   machine, made there in the folder lead-<company> beside the vault (mode 700; A's key enrolled on A, B's key made on B
#   and enrolled on A by A's key);
#   checks that the lead's key speaks at the seats' side of A's door and of B's;
#   writes the record lead-<company>.made beside the vault, and the place and the room into `places` and `rooms` there
#   (tools/m2/trial.sh upgrade reads them).
# Then it prints, and keeps in attach-<company>.txt beside the vault (the keys' paths, never a key), what the company is
# handed: the MCP config, the two hook lines with their four variables (a lane's builder, whose record names the table,
# five: ONEIRON_TABLE too, row m3-kit-names-the-table), how the lead makes a request and its kinds and asks by one command, where
# the answers reach it (row m3-lead-sees-answers-and-knows-requests), and the call the lead asks the Owner with. After
# them it keeps apart in attach-<company>.owner.txt what is for the holder of the vault's Owner key alone: the two commands
# that list the room's open asks and answer one. Without --parent, --project or --tools these are printed too, as before.
# A second run makes nothing and prints the same.
# --tools <csv> selects MCP verbs or packs (for example notes.list,recall.ask) without changing the seat's Grant.
# --harness antigravity prints the company's lines as Antigravity reads them instead, each file ready to write into the
# lead's workspace, and keeps them in attach-<company>.antigravity.txt: the plugin with the MCP server
# (.agents/plugins/oneiron-vault/plugin.json and mcp_config.json) and .agents/hooks.json with the two hook lines
# (PreInvocation and Stop), for a harness on A and for one on another machine. tools/m2/attach_antigravity.sh checks them.
# --harness codex and --harness grok print them as Codex and Grok read them (row seat-kit-codex-and-grok), kept in
# attach-<company>.codex.txt and .grok.txt: the MCP entry, one TOML line for <workspace>/.codex/config.toml or
# <workspace>/.grok/config.toml, and ONE wrapper script (<workspace>/.codex/oneiron-seat, .grok/oneiron-seat) around the
# harness's command that runs hook start before it (the recall in front of the task; with the lane's table, ONEIRON_TABLE
# too, so the rows given to the seat by name are in it) and hook end after it. tools/m3/seat_kits.sh checks them.
# --harness sol prints them as sol reads them (row m3-kit-for-the-fifth-harness), kept in attach-<company>.sol.txt: sol
# runs prime-agent, which reads its MCP servers from <workspace>/.prime/agent/settings.json and has no hooks of its own,
# so the pair is that file's entry and the same wrapper around sol's command (<workspace>/.prime/oneiron-seat), and the
# kit says so in one line. tools/m3/kit_fifth_harness.sh checks them.
# --vault-host <ssh name> (codex, grok and sol alone; row m3-kits-ssh-form-for-wrapper-harnesses) prints their SSH FORM
# instead, for a harness on another machine, kept in attach-<company>.<harness>.ssh.txt: the same two files, whose MCP
# entry runs the server on the vault's host through ssh and whose wrapper runs both hooks there through ssh, as the seat;
# a host not reached ends a hook with one named line inside its time limit and the turn goes on. The name is the
# parameter's alone (no host is named in the tree). tools/m3/kits_ssh_form.sh checks them.
# --definition <REF> (row attach-takes-a-saved-definition; tools/m2/definition_kit.sh) makes the lead from a saved definition
# in place of an invitation: REF, one JSON argument {"place":<place>,"definition":"<id>","version":<n>}, names the saved
# version. The version's one admission gives the lead, with no member role. A NEW company's definition is saved at the place of
# the vault's root project, which `oneiron project-frame '{}'` names: its lead gets the company's own project, as above, on its
# lead seat, with the bound's powers At the project's place and no further (row attach-definition-lands-in-its-project;
# tools/m2/check_attach_definition_project.sh checks it). For one saved at any other place, that place is the company's, with
# no project started. The lead's key on B is made and enrolled as above when the version's bound holds people.enrol_key; else
# its one key is A's, which every line of the kit uses, and the kit and the last line say so. The seat and the models of the
# definition name the harness and the model of the kit, whatever --harness or the environment says. A seat with no kit here
# is named in the vault's plain lines (attach-<company>.unrendered.txt); the seat loop, the vault's own, is handed its
# identity (attach-<company>.loop.txt). A company attached so needs no REF to be printed again; one attached before, whose
# lead has been bound to a definition since, takes its REF once. tools/m2/definition_attach_check.sh checks them.
# The last line is "attach green: ..." or "attach red: <the first answer that was not the expected one>". Exit 0, 1, 2.
set -uo pipefail
M2_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m1/lib.sh
declare -F m1_config > /dev/null || . "$M2_HERE/../m1/lib.sh"
# shellcheck source=company_project.sh
. "$M2_HERE/company_project.sh"
# shellcheck source=definition_kit.sh
. "$M2_HERE/definition_kit.sh"

M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_KIND='{"kind":"@KIND@","name":"@NAME@","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_ROOM_READ='{"room":"@ROOM@","after":@AFTER@,"rows":null}'
M2_NOTES='{"kind":null,"tag":null,"about":null,"count":null}'
# the turn that answers an ask: in the ask's thread, after it, naming its message, addressed to the asker
M2_ANSWER='{"placing":{"room":"@ROOM@","thread":"TURN","head":"TURN","answers":"MESSAGE","addressed":[{"Person":"@PERSON@"}],"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":"ANSWER","quote":null}],"end":"Complete"}'
# Antigravity's hook contract (antigravity.google/docs/hooks): a hook reads one JSON object on its standard input
# (camelCase: lastUserInput, transcriptPath) and answers with one on its standard output. This is the command of both
# hook lines in hooks.json: `python3 -c <this> start|end <the words that run the program with the four variables>`.
# PreInvocation runs before each model call. Only the first call of each top-level prompt hands `hook start` the
# turn's words and the session (conversationId: each end closes only its own session's turn) and gives its recall
# back as a system message of the session; end reads
# what the lead said from Antigravity's transcript (JSON lines: USER_INPUT, then PLANNER_RESPONSE rows with content),
# hands `hook end` what was asked and said, and lets the session stop. A transcript it cannot read (none named, missing,
# not JSON lines) is no empty answer: it hands `hook end` the reason as `unread`, says it on the standard error, and the
# turn is kept as not Complete (the next start tells the seat so; row hole-stop-unread-transcript). Both events hand the
# hook what names the conversation and its log (transcriptPath, conversationId, rootConversationId): the whole log goes
# into the vault by it, whatever this reads of the last exchange. No single quote in it: it is quoted whole.
# THE WHOLE LOG (row the-agy-adapter-reads-the-whole-log-in-step-order): the file the hook names keeps 2,048 characters
# of the head and of the tail of a long text, a marker between, and makes every argument a string; so end reads
# transcript_full.jsonl beside it, as the import does, when that file holds every step the named one holds, and else
# the named file. A full file it cannot read is not taken: only the named one leaves the transcript unread.
# A turn that called tools hands its parts too (`exchange_parts`), in the transcript's order: the text of each
# PLANNER_RESPONSE, the calls, what came back and the images. A SYSTEM_MESSAGE gives none, and neither does thinking.
# A USER_INPUT begins what was said and the parts anew, but for one a hook put in (source SYSTEM_SDK), which gives none.
# HOW A RETURN FINDS ITS CALL (row the-agy-adapter-links-calls-as-the-import-reader-does): as in the import's reader of the
# same log, packs/pack-source-import/src/normalized/antigravity.rs, so that a turn's calls are told one way in the vault;
# the two change together. A step stated again (RUNNING, then DONE) stands as it was stated last, in the place it took
# first. A call that states no id (agy writes none) is named by its step and its place there, <step_index>/<place>. A
# return is a GENERIC or a TOOL_RESULT row, or a row of a type not known here. It answers the call whose id it states.
# Where none is stated, the GENERIC steps of a complete run, one for each call right after the planner's step in step
# order, answer those calls by position: the return of call o of step P is step P+1+o, wherever the log wrote it (a
# block is at times written out of place). A planner's step that states no step_index keeps its line: its run is the
# rows right after it. Any other return has `tool_call_id` null: what it answers is not known, and nothing here guesses it.
# An ERROR row with no content gives its error as the content.
M2_ANTIGRAVITY_HOOK='import json, os, subprocess, sys
event, run = sys.argv[1], sys.argv[2:] + ["hook", sys.argv[1]]
hook = json.load(sys.stdin)
asked, said, session = hook.get("lastUserInput") or "", [], hook.get("conversationId")
whose = {k: hook[k] for k in ("transcriptPath", "conversationId", "rootConversationId") if hook.get(k)}
if event == "start":
    invocation, root = hook.get("invocationNum"), hook.get("rootConversationId")
    first = invocation is None or (type(invocation) is int and invocation == 0)
    if not first or (root is not None and root != session):
        print("{}")
        sys.exit(0)
    recall = subprocess.run(run, input=json.dumps(dict(whose, prompt=asked, session_id=session)), stdout=subprocess.PIPE, text=True).stdout
    print(json.dumps({"injectSteps": [{"systemMessage": {"systemMessage": recall}}]} if recall.strip() else {}))
else:
    steps, exchange, links, batches = {}, [], {}, {}
    path, unread = hook.get("transcriptPath") or "", None
    def stated(held, name, other=None):
        return other if held.get(name) in (None, "") else held[name]
    def called(call, place):
        return {"type": "tool_call", "id": stated(call, "id", place), "name": call.get("name"), "input": call["args"] if "args" in call else call.get("input")}
    def read(path):
        steps = {}
        for n, line in enumerate(open(path, encoding="utf-8"), 1):
            if not line.strip():
                continue
            row = json.loads(line)
            if not isinstance(row, dict):
                raise ValueError("line %d is no JSON object" % n)
            index = row.get("step_index")
            steps[index if type(index) is int and index >= 0 else "L%d" % n] = row
        return steps
    try:
        steps = read(path)
    except (OSError, ValueError) as e:
        unread = "the transcript %s could not be read: %s" % (path or "(the Stop event names none)", e)
        print("oneiron hook: hook.transcript_unread: " + unread + "; the turn is not marked Complete", file=sys.stderr)
    try:
        full = {} if unread else read(os.path.join(os.path.dirname(path), "transcript_full.jsonl"))
    except (OSError, ValueError):
        full = {}
    if full and steps.keys() <= full.keys():
        steps = full
    def answers(step, row):
        return row is not None and row.get("type") == "GENERIC" and stated(row, "tool_call_id") is None and step not in links
    rows = list(steps.items())
    for at, (step, row) in enumerate(rows):
        calls = [c for c in row.get("tool_calls") or [] if isinstance(c, dict)] if row.get("type") == "PLANNER_RESPONSE" else []
        calls = batches[step] = [called(c, "%s/%d" % (step, place)) for place, c in enumerate(calls)]
        after = [(s, steps.get(s)) for s in range(step + 1, step + 1 + len(calls))] if type(step) is int else rows[at + 1:at + 1 + len(calls)]
        if len(after) == len(calls) and all(answers(s, r) for s, r in after):
            links.update((s, call["id"]) for (s, _), call in zip(after, calls))
    for step, row in rows:
        kind, content = row.get("type"), row.get("content")
        if kind == "USER_INPUT":
            if row.get("source") != "SYSTEM_SDK":
                said, exchange = [], []
        elif kind == "PLANNER_RESPONSE":
            if content:
                said.append(content)
                exchange.append({"type": "text", "text": content})
            exchange += batches[step]
        elif kind == "TOOL_CALL":
            exchange.append(called(row, "%s/0" % step))
        elif kind == "IMAGE_REF":
            exchange.append({"type": "image_ref", "ref": row.get("ref")})
        elif kind != "SYSTEM_MESSAGE":
            if kind != "TOOL_RESULT":
                content = content or (row.get("status") == "ERROR" and row.get("error")) or ""
                content = content if isinstance(content, str) else json.dumps(content)
            exchange.append({"type": "tool_result", "tool_call_id": stated(row, "tool_call_id", links.get(step)), "content": content})
    end = {"asked": asked, "unread": unread} if unread else {"asked": asked, "said": "\n".join(said)}
    if not unread and any(p["type"] != "text" for p in exchange):
        end["exchange_parts"] = exchange
    subprocess.run(run, input=json.dumps(dict(whose, **end, session_id=session)), stdout=sys.stderr, text=True)
    print(json.dumps({"decision": "stop"}))'
# what `hook start` and `hook end` write (hosts/node/src/hook.rs, OPENED and WROTE)
M2_OPENED="turn started with the vault's recall"
M2_WROTE="wrote: "

# ---- WHERE THE VAULT STANDS. The Owner speaks through oa and ob of tools/m1/lib.sh (his key on B is $TB/ann); the lead
# through lead_a and lead_b. PA and PB are the program on A and on B, DOOR_A and DOOR_B the Owner's side of the two doors,
# SEAT_A and SEAT_B the seats' side (all the company is handed), FA and TB the folders the lead's key folder lies in on A
# and on B.
PA=""; PB=""; DOOR_A=""; DOOR_B=""; SEAT_A=""; SEAT_B=""; FA=""; LEAD=""; COMPANY=""; ROOM=""; KA=""; KB=""
# trial_vault: the trial vault of tools/m2/trial.sh, read from its record `made`
trial_vault() {
  local rel=.local/share/oneiron/${M2_VAULT:-ja-ocr-trial} host home   # M2_VAULT: another standing vault (tools/m2/lane.sh)
  FA=$HOME/$rel
  [ -f "$FA/made" ] || { WHY="no trial vault stands on this machine (no record \`made\` in its folder): \`tools/m2/trial.sh start\` makes it"; return 1; }
  made() { sed -n "s/^$1=//p" "$FA/made" | head -1; }
  A_VAULT=$(made vault); A_MACHINE=$(made machine_a); B_MACHINE=$(made machine_b); OWNER=$(made owner); host=$(made host_b)
  [ -z "$M1_HOST_B" ] || [ "$M1_HOST_B" = "$host" ] || { WHY="the trial vault's second machine is $host, and M1_HOST_B names $M1_HOST_B"; return 1; }
  M1_HOST_B=$host
  home=$("${M1_SSH[@]}" "$M1_HOST_B" 'echo $HOME' 2> "$T/b.ssh.err") && [ -n "$home" ] || { WHY="ssh to M1_HOST_B failed: $(first "$T/b.ssh.err")"; return 1; }
  TB=$home/$rel; PA=$FA/bin/oneiron; DOOR_A=$FA/keys/door; PB=$TB/bin/oneiron; DOOR_B=$TB/keys/door
  SEAT_A=$FA.seats; SEAT_B=$TB.seats   # the unit's `run --seats` (tools/m2/trial.sh)
  oa() { ( cd "$T" && ONEIRON_DOOR=$DOOR_A timeout "${M1_CALL_SECS:-60}" "$PA" "$@" ); }
  ob() { local q; q=$(printf '%q ' "$@"); on_b "cd $TB && ONEIRON_DOOR=$DOOR_B timeout ${M1_CALL_SECS:-60} $PB $q"; }
}
# lead_a / lead_b <args...>: the program in a session that holds only the lead's key folder and the path of the seats' side
lead_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout "${M1_CALL_SECS:-60}" "$PA" --as "$KA" "$@" ); }
lead_b() { local q; q=$(printf '%q ' "$@"); on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$SEAT_B timeout ${M1_CALL_SECS:-60} $PB --as $KB $q"; }
# seat_status <a|b>: `status` at the seats' side on that machine, in $T/<side>.status
seat_status() {
  if [ "$1" = a ]; then ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout "${M1_CALL_SECS:-60}" "$PA" status )
  else on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$SEAT_B timeout ${M1_CALL_SECS:-60} $PB status"; fi > "$T/$1.status" 2> "$T/$1.status.err"
}
# no_key_refused <a|b>: a call at the seats' side on that machine that names no key is not carried
no_key_refused() {
  local out=$T/$1.nokey
  if [ "$1" = a ]; then ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout 20 "$PA" call people.read null )
  else on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$SEAT_B timeout 20 $PB call people.read null"; fi > "$out" 2>&1
  grep -q 'host.door_not_the_owners_side' "$out" && return 0
  WHY="a call with no key at the seats' side of the door on ${1^^} was not refused host.door_not_the_owners_side: $(first "$out")"; return 1
}
actor() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))["receipt"]["actor"]
if a.get("kind") != "Person": sys.exit(1)
print(a["id"])' "$1" 2>/dev/null; }
# attached <company>: the record of an attachment is read: LEAD, COMPANY (its place), ROOM, KA and KB, and PROJECT ("" for
# one attached before a company's home was a project)
attached() {
  local f=$FA/lead-$1.made
  definition_leave "$1"
  [ -f "$f" ] || { WHY="the company $1 is not attached to this vault (no record lead-$1.made beside it): \`tools/m2/attach.sh $1\` attaches it"; return 1; }
  LEAD=$(sed -n 's/^person=//p' "$f"); COMPANY=$(sed -n 's/^place=//p' "$f"); ROOM=$(sed -n 's/^room=//p' "$f"); KA=$FA/lead-$1; KB=$TB/lead-$1
  PROJECT=$(sed -n 's/^project=//p' "$f")
  [ -n "$LEAD" ] && [ -n "$COMPANY" ] && [ -n "$ROOM" ] || { WHY="the record lead-$1.made names no person, place or room"; return 1; }
}
# speaks <a|b> <secs>: people.read at the company's place (where the lead's Grant reaches) with the lead's key on that machine
# is answered as the lead (on B once the enrolment is there). A call that gives no answer at all (its seconds ran out on a busy
# machine, or its host is starting) is waited for too; a refusal in words is the first answer
speaks() {
  local side=$1 secs=$2 out=$T/$1.speaks t0; t0=$(date +%s)
  while :; do
    M1_CALL_SECS=20 "lead_$side" call people.read --place "$COMPANY" null > "$out" 2> "$out.err" && break
    definition_bound "$side" "$out" && return 0
    { [ ! -s "$out.err" ] && [ ! -s "$out" ] || grep -q 'people.key_not_bound' "$out.err" "$out"; } && [ $(( $(date +%s) - t0 )) -lt "$secs" ] \
      || { WHY="people.read on ${side^^} with the lead's key was refused: $(first "$out.err" "$out")$( [ -s "$out.err" ] || [ -s "$out" ] || echo "no answer in $secs s")"; return 1; }
    sleep 0.5
  done
  [ "$(actor "$out")" = "$LEAD" ] || { WHY="people.read on ${side^^} with the lead's key was answered as $(actor "$out"), not the lead $LEAD"; return 1; }
}
# pack_in <pack> [<seconds>]: its verbs are in force at A's door (installed now when they are not), and at B's
pack_in() {
  local p=$1 i secs=${2:-60}
  has() { python3 -I -c 'import json, sys; sys.exit(0 if any(v["name"].startswith(sys.argv[2] + ".") for v in json.load(open(sys.argv[1]))["output"]) else 1)' "$1" "$p" 2>/dev/null; }
  ask "pack.list_verbs on A" "$T/verbs" oa call pack.list_verbs null || return 1
  if ! has "$T/verbs"; then
    ask "\`install $p\` at A's door" "$T/install.$p" oa install "$p" || return 1
    echo "passed: the pack $p was installed at A's door" >&2
  fi
  for i in $(seq 1 "$secs"); do
    oa call pack.list_verbs null > "$T/verbs" 2> "$T/verbs.err" && has "$T/verbs" \
      && ob --as "$TB/ann" call pack.list_verbs null > "$T/verbs.b" 2> "$T/verbs.b.err" && has "$T/verbs.b" && return 0
    sleep 1
  done
  WHY="the verbs of the pack $p are not in force on A and on B $secs s after its install: $(first "$T/verbs.err" "$T/verbs.b.err")"; return 1
}
# reading_packs: a seat's hooks hand its whole sessions to the pack import (import.session, hosts/node/src/hook/live_import.rs);
# extract lists what in them is owed a reading, and dreamer reads it. The Owner installs them as notes and talk; who may use
# them where stays as the grants and roles in force say: none is made here. A program or a vault that does not take one of them
# yet is said, and the seat is attached all the same: its hooks mark the logs they could not hand over, and hand them over once
# the pack is in, by a later attachment or by the Owner's own `install`
reading_packs() {
  local p was=${WHY:-}
  for p in import extract dreamer; do
    pack_in "$p" 10 || echo "not brought in: the pack $p, so the seat's sessions wait for it: $WHY" >&2
  done
  WHY=$was
}

# lead_owners_confirm <call name> <args_raw>: lead_a's people.enrol_key on A answered held, in $T/b.enrol;
# the Owner confirms the T10 ask at A's door (oa call checkin.answer) and the same lead_a call is told again until done.
lead_owners_confirm() {
  local call=$1 enrol=$2 id effect i rc
  id=$(held_ask "$T/b.enrol" people.enrol_key) \
    || { WHY="people.enrol_key of the lead's key on B answered held with no receipt of its hold and of the one ask it opened: $(first "$T/b.enrol")"; return 1; }
  ask "setting.read of $M1_GUARD on A" "$T/b.guard" oa call setting.read "\"$M1_GUARD\"" || return 1
  [ "$(jget "$T/b.guard" value)" = '{"Bool": true}' ] \
    || { WHY="people.enrol_key of the lead's key on B was held, and not by the T10 guard: $M1_GUARD does not read on ($(unwrap < "$T/b.guard" | head -c 200)), so another guard holds the lead's enrolment"; return 1; }
  passed "people.enrol_key of the lead's key on B was held by the T10 guard ($M1_GUARD reads on; its receipt ends Held and opened the ask ${id:0:12})"
  ask "checkin.open_asks on A" "$T/b.asks" oa call checkin.open_asks null || return 1
  effect=$(ask_effect "$T/b.asks" "$id") \
    || { WHY="checkin.open_asks on A does not show the one ask ${id:0:12} of the held enrolment of B's key: $(unwrap < "$T/b.asks" | head -c 300)"; return 1; }
  passed "checkin.open_asks on A shows the one ask of that enrolment (${id:0:12})"
  ask "checkin.answer on A" "$T/b.confirm" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
  [ "$(jget "$T/b.confirm" answer)" = done ] || { WHY="checkin.answer on A did not take the Owner's yes to the ask ${id:0:12}: $(first "$T/b.confirm")"; return 1; }
  for i in $(seq 1 60); do
    rc=0
    lead_a call people.enrol_key --place "$COMPANY" --call "$call" --args-raw "$enrol" > "$T/b.enrol" 2> "$T/b.enrol.err" || rc=$?
    if [ "$rc" != 0 ]; then
      if [ "$rc" = 124 ] && [ ! -s "$T/b.enrol.err" ] && [ ! -s "$T/b.enrol" ]; then sleep 1; continue; fi
      WHY="people.enrol_key of the lead's key on B, the same call told again by the lead's key on A, was refused: $(first "$T/b.enrol.err" "$T/b.enrol")"; return 1
    fi
    case "$(jget "$T/b.enrol" answer)" in
      done) break ;;
      held) sleep 1 ;;
      *) WHY="people.enrol_key of the lead's key on B, the same call told again, answered neither done nor held: $(first "$T/b.enrol")"; return 1 ;;
    esac
  done
  [ "$(jget "$T/b.enrol" answer)" = done ] \
    || { WHY="people.enrol_key of the lead's key on B is still held 60 s after checkin.answer took the Owner's yes: $(first "$T/b.enrol")"; return 1; }
  passed "checkin.answer on A took the Owner's yes (ApproveOnce, ConfirmByHand) and the lead's enrolment of B's key, told again, answers done"
}

# attach <company> [<REF>]: the Owner's acts at A's door (as tools/m2/step5.sh makes a lead, and company_project.sh its home).
# With the REF of a saved definition (definition_kit.sh) the lead is the agent its version's admission makes, no invited one
# with the member role, and its home is the place the definition was saved at, or a project of its own for one saved at the
# root's. A red end, whichever act it came from, leaves nothing of a definition at hand (definition_leave); WHY and the exit
# are that act's
attach() { attach_acts "$@" || { local rc=$?; definition_leave; return "$rc"; }; }
attach_acts() {
  local name=$1 k m enrol call enrol_b call_b rc asked ref
  KA=$FA/lead-$name; KB=$TB/lead-$name
  definition_ref "$@" || return 1
  if [ -n "${M2_PARENT_PROJECT:-}${M2_EXISTING_PROJECT:-}" ]; then
    [ -z "${M2_PARENT_PROJECT:-}" ] || [ -z "${M2_EXISTING_PROJECT:-}" ] || { WHY="choose --parent or --project, not both"; return 2; }
    [ -z "$DEFINITION_REF${M2_ALSO_AT:-}" ] || { WHY="--parent and --project are for invited seats at one place only"; return 1; }
  fi
  if [ -f "$FA/lead-$name.made" ]; then
    # attached leaves whatever no green attach put at hand, the REF just asked for too: it is put back, for the reprint is held to it
    ref=$DEFINITION_REF
    attached "$name" && home_matches "$PROJECT" "$COMPANY" && DEFINITION_REF=$ref && definition_reprint "$name" && speaks a 30 && { [ -n "$DEFINITION_ONE_KEY" ] || speaks b 60; } && definition_done "$name"; return
  fi
  { [ ! -e "$KA" ] || definition_key "$name" a; } && { on_b "[ ! -e $(printf %q "$KB") ]" || definition_key "$name" b; } \
    || { WHY="a half-made attachment of $name lies beside the vault (the key folder lead-$name, and no record lead-$name.made): an earlier run ended red; move the folder away on both machines, then attach"; definition_half "$name"; return 1; }
  pack_in notes && pack_in talk || return 1
  reading_packs
  if [ -n "$DEFINITION_REF" ]; then definition_admit "$name" && definition_home "$name" || return 1
  else company_lead "$name" && company_home "$name" "$LEAD" || return 1; fi
  for k in plan decision result; do
    ask "notes.kind.register of the kind $k at the company's place on A" "$T/kind.$k" oa call notes.kind.register --place "$COMPANY" "$(fill "$M2_KIND" KIND "$k" NAME "${k^}")" || return 1
    [ "$(jget "$T/kind.$k" answer)" = done ] || { WHY="notes.kind.register of the kind $k at the company's place on A did not answer done: $(first "$T/kind.$k")"; return 1; }
  done
  if [ -z "$DEFINITION_REF" ] && ! home_did member "$COMPANY"; then   # a definition's lead is a member nowhere, at a table's place neither
    ask "grant.give_role of member at the company's place to the lead on A" "$T/role" oa call grant.give_role --call "$HOME_CALLS-member" "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$COMPANY")" || return 1
    [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member at the company's place to the lead on A did not answer done: $(first "$T/role")"; return 1; }
    home_keep member "$COMPANY" || return 1
  fi
  # M2_ALSO_AT (tools/m2/lane.sh): a second place where the lead is a member too, the lane's table's place. The place is kept
  # before the role is asked for there, for the role may stand though its answer was lost: a later try that names another
  # table, or none, is red, so that no role is left standing at a place the record does not name. A first asking that the
  # door refused gave no role, and lets the place go
  asked=$(home_had table_asked); asked=${asked:-$(home_had table)}
  [ -z "$asked" ] || [ "$asked" = "${M2_ALSO_AT:-}" ] \
    || { WHY="an earlier try of $name asked for its lead's role at the table's place $asked, where it may stand, and this one names ${M2_ALSO_AT:-no table} (M2_ALSO_AT): attach it again with M2_ALSO_AT set to that first place ($HOME_STAGES)"; return 1; }
  if [ -z "$DEFINITION_REF" ] && [ -n "${M2_ALSO_AT:-}" ] && [ "$M2_ALSO_AT" != "$COMPANY" ] && ! home_did table "$M2_ALSO_AT"; then
    [ -n "$asked" ] || home_keep table_asked "$M2_ALSO_AT" || return 1
    ask "grant.give_role of member at the table's place to the lead on A" "$T/role.t" oa call grant.give_role --call "$HOME_CALLS-table" "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$M2_ALSO_AT")" \
      || { [ -n "$asked" ] || ! home_refused "$T/role.t" || home_keep table_asked ""; return 1; }
    [ "$(jget "$T/role.t" answer)" = done ] || { WHY="grant.give_role of member at the table's place to the lead on A did not answer done: $(first "$T/role.t")"; return 1; }
    home_keep table "$M2_ALSO_AT" || return 1
  fi
  for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the lead for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$m")" || return 1
    [ "$(jget "$T/named.$m" answer)" = done ] || { WHY="machine.name_agent of the lead for machine ${m:0:12} on A did not answer done: $(first "$T/named.$m")"; return 1; }
  done
  definition_key "$name" a || { ask "\`key new <folder> --person <lead>\` on A" "$T/key" oa key new "$KA" --person "$LEAD" && definition_keep "$name" a; } || return 1
  chmod 700 "$KA" && chmod g-s "$KA"
  enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  call="m2-attach-$name-${LEAD:0:12}$AGAIN"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the lead's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" >&2 || return 1 ;;
    *) WHY="people.enrol_key of the lead's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  speaks a 60 || return 1
  definition_key "$name" b || { ask "\`key new <folder> --person <lead>\` on B" "$T/key.b" ob key new "$KB" --person "$LEAD" && definition_keep "$name" b; } || return 1
  on_b "chmod 700 $(printf %q "$KB") && chmod g-s $(printf %q "$KB")" || { WHY="chmod 700 of the lead's key folder on B failed"; return 1; }
  enrol_b=$(jget "$T/key.b" args_raw) || { WHY="\`key new --person\` on B printed no args_raw: $(first "$T/key.b")"; return 1; }
  call_b="m2-attach-$name-b-${LEAD:0:12}$AGAIN"
  rc=0
  lead_a call people.enrol_key --place "$COMPANY" --call "$call_b" --args-raw "$enrol_b" > "$T/b.enrol" 2> "$T/b.enrol.err" || rc=$?
  if [ "$rc" = 124 ] && [ ! -s "$T/b.enrol.err" ] && [ ! -s "$T/b.enrol" ]; then
    rc=0
    lead_a call people.enrol_key --place "$COMPANY" --call "$call_b" --args-raw "$enrol_b" > "$T/b.enrol" 2> "$T/b.enrol.err" || rc=$?
  fi
  if [ "$rc" != 0 ] && definition_one_key; then definition_made "$name"; return; fi   # the bound gives it no second key: A's is its one
  [ "$rc" = 0 ] || { WHY="people.enrol_key of the lead's key on B (vouched by the lead's key on A) was refused: $(first "$T/b.enrol.err" "$T/b.enrol")"; return 1; }
  case "$(jget "$T/b.enrol" answer)" in
    done) ;;
    held) lead_owners_confirm "$call_b" "$enrol_b" >&2 || return 1 ;;
    *) WHY="people.enrol_key of the lead's key on B answered neither done nor held: $(first "$T/b.enrol")"; return 1 ;;
  esac
  [ "$(actor "$T/b.enrol")" = "$LEAD" ] || { WHY="people.enrol_key of the lead's key on B was answered as $(actor "$T/b.enrol"), not the lead $LEAD"; return 1; }
  speaks a 60 && speaks b 90 || return 1
  if [ -n "$DEFINITION_REF" ]; then definition_made "$name"; return; fi
  printf '%s\n' "$COMPANY" >> "$FA/places"; printf '%s %s\n' "$ROOM" "$COMPANY" >> "$FA/rooms"
  printf 'company=%s\nperson=%s\nproject=%s\nplace=%s\nroom=%s\nmade_at=%s\n%s' "$name" "$LEAD" "$PROJECT" "$COMPANY" "$ROOM" "$(date '+%F %T')" "${M2_ALSO_AT:+table=$M2_ALSO_AT
}" > "$FA/lead-$name.made" && rm -f "$HOME_STAGES"
}

# lead_a_as / lead_b_as <key folder> <args...>: like lead_a / lead_b, with an explicit key folder (used by rekey_resident)
lead_a_as() {
  local k=$1; shift
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout "${M1_CALL_SECS:-60}" "$PA" --as "$k" "$@" )
}
lead_b_as() {
  local k=$1; shift
  local q; q=$(printf '%q ' "$@")
  on_b "cd $(printf %q "$TB") && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$(printf %q "$SEAT_B") timeout ${M1_CALL_SECS:-60} $(printf %q "$PB") --as $(printf %q "$k") $q"
}

# read_key_public <a|b> <folder> <out file>: reads <folder>/key.public (public half only, never a private key),
# validates it as a non-empty JSON string, and writes its canonical JSON form to <out file>.
read_key_public() {
  local side=$1 folder=$2 out=$3
  if [ "$side" = a ]; then
    [ -s "$folder/key.public" ] && cat "$folder/key.public" > "$out.raw" 2> "$out.err"
  else
    on_b "test -s $(printf %q "$folder/key.public") && cat $(printf %q "$folder/key.public")" > "$out.raw" 2> "$out.err"
  fi || { WHY="key.public is missing or unreadable in $folder on ${side^^}: $(first "$out.err")"; return 1; }
  python3 -I -c 'import json, sys; v = json.load(open(sys.argv[1])); sys.exit(0 if isinstance(v, str) and v else 1);' "$out.raw" 2>/dev/null     || { WHY="key.public in $folder on ${side^^} did not parse as a public key string"; return 1; }
  python3 -I -c 'import json, sys; print(json.dumps(json.load(open(sys.argv[1]))))' "$out.raw" > "$out" 2>/dev/null     || { WHY="key.public in $folder on ${side^^} could not be canonicalized"; return 1; }
}

# speaks_as <a|b> <key folder> <secs>: people.read at the company's place with <key folder> on that machine answers done as LEAD
speaks_as() {
  local side=$1 folder=$2 secs=$3 out=$T/$1.speaks_as t0 rc
  t0=$(date +%s)
  while :; do
    rc=0
    M1_CALL_SECS=20 "lead_${side}_as" "$folder" call people.read --place "$COMPANY" null > "$out" 2> "$out.err" || rc=$?
    if [ "$rc" = 0 ] && [ "$(jget "$out" answer)" = done ]; then break; fi
    { [ ! -s "$out.err" ] && [ ! -s "$out" ] || grep -q 'people.key_not_bound' "$out.err" "$out"; } && [ $(( $(date +%s) - t0 )) -lt "$secs" ]       || { WHY="people.read on ${side^^} with key folder $folder did not answer done: $(first "$out.err" "$out")$( [ -s "$out.err" ] || [ -s "$out" ] || echo "no answer in $secs s")"; return 1; }
    sleep 0.5
  done
  [ "$(actor "$out")" = "$LEAD" ] || { WHY="people.read on ${side^^} with key folder $folder was answered as $(actor "$out"), not the lead $LEAD"; return 1; }
}

# refused_unbound <a|b> <key folder> <secs>: waits until people.read at the company's place with <key folder> on that machine
# is refused with people.key_not_bound (confirming a key removal has taken effect on that host)
refused_unbound() {
  local side=$1 folder=$2 secs=$3 out=$T/$1.unbound t0 rc
  t0=$(date +%s)
  while :; do
    rc=0
    M1_CALL_SECS=20 "lead_${side}_as" "$folder" call people.read --place "$COMPANY" null > "$out" 2> "$out.err" || rc=$?
    if { [ "$rc" != 0 ] || [ "$(jget "$out" answer)" = refused ]; } && grep -q 'people.key_not_bound' "$out.err" "$out"; then
      return 0
    fi
    [ $(( $(date +%s) - t0 )) -lt "$secs" ]       || { WHY="retired key folder $folder on ${side^^} was not refused people.key_not_bound within $secs s (exit $rc): $(first "$out.err" "$out")"; return 1; }
    sleep 0.5
  done
}

# rekey_enrol_by_a <label> <call name> <args_raw> <out file>: enrols a new key for LEAD on A vouched by A's held key (KA);
# if held by the T10 guard, the Owner confirms via checkin.answer and the same lead_a call is retried until done.
rekey_enrol_by_a() {
  local label=$1 call=$2 enrol=$3 out=$4 rc id effect i
  rc=0
  lead_a call people.enrol_key --place "$COMPANY" --call "$call" --args-raw "$enrol" > "$out" 2> "$out.err" || rc=$?
  if [ "$rc" = 124 ] && [ ! -s "$out.err" ] && [ ! -s "$out" ]; then
    rc=0
    lead_a call people.enrol_key --place "$COMPANY" --call "$call" --args-raw "$enrol" > "$out" 2> "$out.err" || rc=$?
  fi
  [ "$rc" = 0 ] || { WHY="people.enrol_key of $label (vouched by the lead's key on A) was refused: $(first "$out.err" "$out")"; return 1; }
  case "$(jget "$out" answer)" in
    done) ;;
    held)
      id=$(held_ask "$out" people.enrol_key)         || { WHY="people.enrol_key of $label answered held with no receipt of its hold and of the one ask it opened: $(first "$out")"; return 1; }
      ask "setting.read of $M1_GUARD on A" "$out.guard" oa call setting.read "\"$M1_GUARD\"" || return 1
      [ "$(jget "$out.guard" value)" = '{"Bool": true}' ]         || { WHY="people.enrol_key of $label was held, and not by the T10 guard: $M1_GUARD does not read on ($(unwrap < "$out.guard" | head -c 200))"; return 1; }
      passed "people.enrol_key of $label was held by the T10 guard ($M1_GUARD reads on; its receipt ends Held and opened the ask ${id:0:12})" >&2
      ask "checkin.open_asks on A" "$out.asks" oa call checkin.open_asks null || return 1
      effect=$(ask_effect "$out.asks" "$id")         || { WHY="checkin.open_asks on A does not show the one ask ${id:0:12} of the held enrolment of $label: $(unwrap < "$out.asks" | head -c 300)"; return 1; }
      ask "checkin.answer on A" "$out.confirm" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
      [ "$(jget "$out.confirm" answer)" = done ] || { WHY="checkin.answer on A did not take the Owner's yes to the ask ${id:0:12}: $(first "$out.confirm")"; return 1; }
      for i in $(seq 1 60); do
        rc=0
        lead_a call people.enrol_key --place "$COMPANY" --call "$call" --args-raw "$enrol" > "$out" 2> "$out.err" || rc=$?
        if [ "$rc" != 0 ]; then
          if [ "$rc" = 124 ] && [ ! -s "$out.err" ] && [ ! -s "$out" ]; then sleep 1; continue; fi
          WHY="people.enrol_key of $label, the same call told again by the lead's key on A, was refused: $(first "$out.err" "$out")"; return 1
        fi
        case "$(jget "$out" answer)" in
          done) break ;;
          held) sleep 1 ;;
          *) WHY="people.enrol_key of $label, the same call told again, answered neither done nor held: $(first "$out")"; return 1 ;;
        esac
      done
      [ "$(jget "$out" answer)" = done ]         || { WHY="people.enrol_key of $label is still held 60 s after checkin.answer took the Owner's yes: $(first "$out")"; return 1; }
      passed "checkin.answer on A took the Owner's yes and people.enrol_key of $label answered done" >&2
      ;;
    *) WHY="people.enrol_key of $label answered neither done nor held: $(first "$out")"; return 1 ;;
  esac
  [ "$(actor "$out")" = "$LEAD" ] || { WHY="people.enrol_key of $label was answered as $(actor "$out"), not the lead $LEAD"; return 1; }
}

# owner_remove_key <call name> <json args> <out file>: the Owner removes a retired key on A (people.remove_key);
# if held by the T10 guard, the Owner confirms via checkin.answer and retries the same call until done.
owner_remove_key() {
  local call=$1 args=$2 out=$3 rc id effect i
  rc=0
  oa call people.remove_key --call "$call" "$args" > "$out" 2> "$out.err" || rc=$?
  if [ "$rc" = 124 ] && [ ! -s "$out.err" ] && [ ! -s "$out" ]; then
    rc=0
    oa call people.remove_key --call "$call" "$args" > "$out" 2> "$out.err" || rc=$?
  fi
  [ "$rc" = 0 ] || { WHY="people.remove_key on A was refused: $(first "$out.err" "$out")"; return 1; }
  case "$(jget "$out" answer)" in
    done) return 0 ;;
    held)
      id=$(held_ask "$out" people.remove_key)         || { WHY="people.remove_key on A answered held with no receipt of its hold and of the one ask it opened: $(first "$out")"; return 1; }
      ask "setting.read of $M1_GUARD on A" "$out.guard" oa call setting.read "\"$M1_GUARD\"" || return 1
      [ "$(jget "$out.guard" value)" = '{"Bool": true}' ]         || { WHY="people.remove_key on A was held, and not by the T10 guard: $M1_GUARD does not read on ($(unwrap < "$out.guard" | head -c 200))"; return 1; }
      passed "people.remove_key on A was held by the T10 guard ($M1_GUARD reads on; its receipt ends Held and opened the ask ${id:0:12})" >&2
      ask "checkin.open_asks on A" "$out.asks" oa call checkin.open_asks null || return 1
      effect=$(ask_effect "$out.asks" "$id")         || { WHY="checkin.open_asks on A does not show the one ask ${id:0:12} of the held people.remove_key: $(unwrap < "$out.asks" | head -c 300)"; return 1; }
      ask "checkin.answer on A" "$out.confirm" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
      [ "$(jget "$out.confirm" answer)" = done ] || { WHY="checkin.answer on A did not take the Owner's yes to the ask ${id:0:12}: $(first "$out.confirm")"; return 1; }
      for i in $(seq 1 60); do
        rc=0
        oa call people.remove_key --call "$call" "$args" > "$out" 2> "$out.err" || rc=$?
        if [ "$rc" != 0 ]; then
          if [ "$rc" = 124 ] && [ ! -s "$out.err" ] && [ ! -s "$out" ]; then sleep 1; continue; fi
          WHY="people.remove_key on A, the same call told again, was refused: $(first "$out.err" "$out")"; return 1
        fi
        case "$(jget "$out" answer)" in
          done) return 0 ;;
          held) sleep 1 ;;
          *) WHY="people.remove_key on A, the same call told again, answered neither done nor held: $(first "$out")"; return 1 ;;
        esac
      done
      WHY="people.remove_key on A is still held 60 s after checkin.answer took the Owner's yes: $(first "$out")"; return 1
      ;;
    *) WHY="people.remove_key on A answered neither done nor held: $(first "$out")"; return 1 ;;
  esac
}

# rekey_resident <name>: re-keys an already-attached resident previously holding one shared copied key folder on A and B so
# host B gets a freshly generated key made on B, host A gets a freshly generated key made on A, both are enrolled on A
# (vouched by A's held key, Owner confirming if T10-held), both speak (done) as the resident, and the old shared key is
# retired in the vault (people.remove_key, confirmed refused people.key_not_bound on both A and B) and removed from disk on
# both hosts. No private key is copied between hosts or printed. Idempotent: if A and B already hold distinct working keys
# for the resident, nothing is changed (REKEYED="already distinct").
REKEYED=""
rekey_resident() {
  local name=$1 nonce kb_new kb_old ka_new ka_old enrol_b enrol_a call_b call_a call_rm rm_args
  local pub_old pub_a_new pub_b_new mode_a mode_b
  REKEYED=""
  attached "$name" || return 1
  read_key_public a "$KA" "$T/rekey.pub.a" || return 1
  read_key_public b "$KB" "$T/rekey.pub.b" || return 1
  if ! cmp -s "$T/rekey.pub.a" "$T/rekey.pub.b"; then
    speaks_as a "$KA" 60 && speaks_as b "$KB" 90 || return 1
    REKEYED="already distinct"
    return 0
  fi
  pub_old=$(cat "$T/rekey.pub.a")
  speaks_as a "$KA" 60 || return 1
  nonce=$(python3 -I -c 'import secrets; print(secrets.token_hex(6))')
  kb_new="$TB/lead-$name.rekey-new-$nonce"
  kb_old="$TB/lead-$name.rekey-old-$nonce"
  ka_new="$FA/lead-$name.rekey-new-$nonce"
  ka_old="$FA/lead-$name.rekey-old-$nonce"

  # 1. Generate a brand-new sealed key on B (never copying private keys between hosts).
  if ! ask "\`key new <folder> --person <lead>\` on B" "$T/rekey.key.b" ob key new "$kb_new" --person "$LEAD"; then
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    return 1
  fi
  if ! on_b "chmod 700 $(printf %q "$kb_new") && chmod g-s $(printf %q "$kb_new")"; then
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    WHY="chmod 700 of the resident's new key folder on B failed"; return 1
  fi
  enrol_b=$(jget "$T/rekey.key.b" args_raw) || {
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    WHY="\`key new --person\` on B printed no args_raw"; return 1
  }
  if ! read_key_public b "$kb_new" "$T/rekey.pub.b.new"; then
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    return 1
  fi
  pub_b_new=$(cat "$T/rekey.pub.b.new")
  if [ "$pub_b_new" = "$pub_old" ]; then
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    WHY="the new key made on B has the same public key as the old shared key"; return 1
  fi

  # 2. Enrol B's new key on A (vouched by A's held key; Owner confirms if T10-held) and verify B's new key speaks (done).
  call_b="m3-rekey-$name-b-${LEAD:0:12}-$nonce"
  if ! rekey_enrol_by_a "the resident's new key on B" "$call_b" "$enrol_b" "$T/rekey.b.enrol"; then
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    return 1
  fi
  if ! speaks_as b "$kb_new" 90; then
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    return 1
  fi

  # 3. Generate a brand-new sealed key on A, enrol it on A (vouched by A's held key), and verify it speaks (done),
  #    so the old shared key can be cryptographically retired with no private key ever existing on two hosts.
  if ! ask "\`key new <folder> --person <lead>\` on A" "$T/rekey.key.a" oa key new "$ka_new" --person "$LEAD"; then
    rm -rf "$ka_new" 2>/dev/null || true
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    return 1
  fi
  if ! ( chmod 700 "$ka_new" && chmod g-s "$ka_new" ); then
    rm -rf "$ka_new" 2>/dev/null || true
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    WHY="chmod 700 of the resident's new key folder on A failed"; return 1
  fi
  enrol_a=$(jget "$T/rekey.key.a" args_raw) || {
    rm -rf "$ka_new" 2>/dev/null || true
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    WHY="\`key new --person\` on A printed no args_raw"; return 1
  }
  if ! read_key_public a "$ka_new" "$T/rekey.pub.a.new"; then
    rm -rf "$ka_new" 2>/dev/null || true
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    return 1
  fi
  pub_a_new=$(cat "$T/rekey.pub.a.new")
  if [ "$pub_a_new" = "$pub_old" ] || [ "$pub_a_new" = "$pub_b_new" ]; then
    rm -rf "$ka_new" 2>/dev/null || true
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    WHY="the new key made on A is not distinct from both the old shared key and B's new key"; return 1
  fi
  call_a="m3-rekey-$name-a-${LEAD:0:12}-$nonce"
  if ! rekey_enrol_by_a "the resident's new key on A" "$call_a" "$enrol_a" "$T/rekey.a.enrol"; then
    rm -rf "$ka_new" 2>/dev/null || true
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    return 1
  fi
  if ! speaks_as a "$ka_new" 60; then
    rm -rf "$ka_new" 2>/dev/null || true
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    return 1
  fi

  # 4. Swap the new key folders into place on B and A before revoking the old shared key (zero lockout window).
  if ! on_b "mv $(printf %q "$KB") $(printf %q "$kb_old") && { mv $(printf %q "$kb_new") $(printf %q "$KB") || { mv $(printf %q "$kb_old") $(printf %q "$KB"); exit 1; }; }"; then
    rm -rf "$ka_new" 2>/dev/null || true
    on_b "rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    WHY="swapping the new key folder into place on B failed"; return 1
  fi
  if ! ( mv "$KA" "$ka_old" && { mv "$ka_new" "$KA" || { mv "$ka_old" "$KA"; exit 1; }; } ); then
    on_b "mv $(printf %q "$KB") $(printf %q "$kb_new") && mv $(printf %q "$kb_old") $(printf %q "$KB") && rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    rm -rf "$ka_new" 2>/dev/null || true
    WHY="swapping the new key folder into place on A failed"; return 1
  fi

  # 5. Retire the old shared key in the vault (people.remove_key; Owner confirms if T10-held),
  #    rolling back the folder swap if removal fails before taking effect.
  rm_args=$(python3 -I -c 'import json, sys; print(json.dumps({"person": sys.argv[1], "key": json.loads(sys.argv[2])}))' "$LEAD" "$pub_old") || {
    mv "$KA" "$ka_new" && mv "$ka_old" "$KA" && rm -rf "$ka_new" 2>/dev/null || true
    on_b "mv $(printf %q "$KB") $(printf %q "$kb_new") && mv $(printf %q "$kb_old") $(printf %q "$KB") && rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    WHY="people.remove_key arguments could not be formatted"; return 1
  }
  call_rm="m3-rekey-$name-rm-${LEAD:0:12}-$nonce"
  if ! owner_remove_key "$call_rm" "$rm_args" "$T/rekey.rm"; then
    mv "$KA" "$ka_new" && mv "$ka_old" "$KA" && rm -rf "$ka_new" 2>/dev/null || true
    on_b "mv $(printf %q "$KB") $(printf %q "$kb_new") && mv $(printf %q "$kb_old") $(printf %q "$KB") && rm -rf $(printf %q "$kb_new")" 2>/dev/null || true
    return 1
  fi

  # 6. Wait until the retired old shared key is refused people.key_not_bound on BOTH A and B, then delete the old folders.
  if ! refused_unbound a "$ka_old" 60 || ! refused_unbound b "$kb_old" 90; then
    rm -rf "$ka_old" 2>/dev/null || true
    on_b "rm -rf $(printf %q "$kb_old")" 2>/dev/null || true
    return 1
  fi
  rm -rf "$ka_old" || { WHY="could not remove retired key folder $ka_old on A"; return 1; }
  on_b "rm -rf $(printf %q "$kb_old")" || { WHY="could not remove retired key folder $kb_old on B"; return 1; }

  # 7. Final check: mode 700, distinct keys on A and B (neither the old shared key), both speaking done as LEAD.
  mode_a=$(stat -c %a "$KA" 2>/dev/null || true)
  mode_b=$(on_b "stat -c %a $(printf %q "$KB")" 2>/dev/null || true)
  [ "$mode_a" = 700 ] && [ "$mode_b" = 700 ] || { WHY="rekeyed key folders are not mode 700 (A=$mode_a, B=$mode_b)"; return 1; }
  read_key_public a "$KA" "$T/rekey.pub.a.final" && read_key_public b "$KB" "$T/rekey.pub.b.final" || return 1
  ! cmp -s "$T/rekey.pub.a.final" "$T/rekey.pub.b.final" || { WHY="after rekey, A and B still hold the same public key"; return 1; }
  ! cmp -s "$T/rekey.pub.a.final" "$T/rekey.pub.a" && ! cmp -s "$T/rekey.pub.b.final" "$T/rekey.pub.a"     || { WHY="after rekey, A or B still holds the retired shared key"; return 1; }
  speaks_as a "$KA" 60 && speaks_as b "$KB" 90 || return 1
  REKEYED="rekeyed"
}

# kit <company> [owner]: the lines an attached lead's harness is wired with, which name the seats' side of the door and
# never the Owner's; with `owner`, the Owner's two commands instead, which are his alone and are kept apart. HARNESS
# (claude-code when unset, or antigravity) says in whose form the company's lines are printed; for a lead of a saved
# definition its seat does, and the kit has one line of that definition more (definition_kit.sh)
kit() {
  local -x M2_DEFINITION_TOLD="" M2_DEFINITION_PLAIN="" M2_DEFINITION_WHO="" M2_DEFINITION_ONE_KEY=""
  if [ "${2:-}" = owner ]; then definition_owner "$1"
  else
    definition_of "$1" || return 1
    if [ -n "$DEFINITION_ID" ]; then
      local HARNESS=$DEFINITION_SEAT; local -x ONEIRON_MODEL=$DEFINITION_MODEL
      definition_told
      [ "$HARNESS" != loop ] || { definition_loop "$1"; return; }
    fi
  fi
  # THE LANE'S KIT NAMES ITS TABLE'S EXPORT (TEAM2-14): with tools/m2/lane.sh loaded (lane_export_to defined), the kit
  # of a builder names the destination of the table's export (M2_TABLE_EXPORT, else the record table-export beside the
  # vault), so that its landing with the two inputs (BUILDER.md step 9) exports the table; a company's kit has no table
  local exports=- table=""
  if declare -F lane_export_to > /dev/null; then exports=$(lane_export_to 2> /dev/null); fi
  # THE KIT NAMES THE TABLE (row m3-kit-names-the-table; q67): when the lead's record names the lane's table (table=<place>,
  # where tools/m2/lane.sh made it a member), the hooks' variables carry it as ONEIRON_TABLE, so that hook start shows the
  # rows given to the seat by name with the kit's lines alone; a company's kit has no table and no such variable. A
  # --table, or an ONEIRON_TABLE set at the hook's call after the kit's line, still wins
  [ ! -f "$FA/lead-$1.made" ] || table=$(sed -n 's/^table=//p' "$FA/lead-$1.made" | tail -n 1)
  python3 -I - "$1" "$PA" "$KA" "$SEAT_A" "$COMPANY" "$ROOM" "$LEAD" "$OWNER" "$(uname -n)" "$M2_ANSWER" "$KB" "${M1_HOST_B:-this machine}" "${A_VAULT:0:12}" "$DOOR_A" "${2:-company}" "${HARNESS:-claude-code}" "$M2_ANTIGRAVITY_HOOK" "$exports" "$table" "${VAULT_HOST:-}" "$(cd "$M2_HERE/../m3" && pwd)/company_asks.sh" "$M2_HERE/session_event.py" "${M2_MCP_TOOLS:-}" <<'PY'
import json, os, shlex, sys
name, program, key, seat, place, room, lead, owner, host, answer, key_b, host_b, vault, door, part, harness, adapter, exports, table, vault_host, asks, session_event, mcp_tools = sys.argv[1:]
q = shlex.quote
mcp_args = ["--as", key, "mcp"] + (["--tools", mcp_tools] if mcp_tools else [])
remote_mcp = [q(program), *map(q, mcp_args)]
# Caller names the actual model of this kit; not a request to choose or start one.
model = os.environ.get("ONEIRON_MODEL") or "unknown"
if not model.strip() or not model.isprintable(): model = "unknown"
identity = {"ONEIRON_HARNESS":harness, "ONEIRON_MODEL":model}
seat_vars = " ".join(f"{k}={q(v)}" for k,v in identity.items())
# the wrapper of the codex and grok kits (below): its task on the standard input; ONE session id for its start and end
WRAPPER = """#!/usr/bin/env python3
# oneiron-seat: the wrapper of a seat's @KIND@ kit (tools/m2/attach.sh --harness @KIND@) around the harness's command. The
# task comes on the standard input. Before the command, hook start with the seat's key at the seats' side of the door
# gives the vault's recall (the rows given to the seat by name at the table among it) and opens the turn in the seat's
# room; the recall goes in front of the task on the command's standard input. After it, hook end keeps the turn in the
# room: what was asked and what the command said (its standard output, passed on whole). The command is the words after
# the wrapper's name, else the harness's own. What a hook says goes to the standard error and never stops the command.
# THE SSH FORM (SEAT's host: the vault's host, the kit's one parameter): both hooks run there through ssh, the seat's
# variables on ssh's command line, and act there as the seat. Each hook has its own time limit (LIMIT seconds; ssh's
# connect limit is shorter): a host not reached, or a hook not answered in time, ends that hook with one line on the
# standard error that names it, and the turn goes on without it, as with any failed hook.
import json, os, shlex, signal, subprocess, sys, uuid
SEAT = @SEAT@
LIMIT = 60
run = sys.argv[1:] or SEAT["harness"]
hook_env = dict(os.environ, **SEAT["env"])
session = os.environ.get("ONEIRON_SESSION") or "seat-" + uuid.uuid4().hex
task = sys.stdin.read()
def hook(event, said):
    host = SEAT.get("host")
    if host:
        far = "env " + " ".join(shlex.quote(f"{k}={v}") for k, v in SEAT["env"].items()) + " " + shlex.quote(SEAT["program"]) + " hook " + event
        line, env, where = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", host, far], os.environ, f"the vault's host {host} through ssh"
    else:
        line, env, where = [SEAT["program"], "hook", event], hook_env, "the vault"
    try:
        p = subprocess.Popen(line, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env, text=True, start_new_session=True)
    except OSError as e:
        sys.stderr.write(f"oneiron-seat: hook {event} did not run ({e}); the turn goes on without it\\n")
        return ""
    try:
        out, err = p.communicate(json.dumps(said), timeout=LIMIT)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.communicate()
        sys.stderr.write(f"oneiron-seat: hook {event}: {where} did not answer within the hook's time limit of {LIMIT} s; the turn goes on without it\\n")
        return ""
    sys.stderr.write(err)
    if host and p.returncode == 255:
        why = (err.strip().splitlines() or ["ssh gave no reason"])[-1]
        sys.stderr.write(f"oneiron-seat: hook {event}: the vault's host {host} was not reached through ssh ({why}); the turn goes on without it\\n")
        return ""
    return out
recall = hook("start", {"prompt": task, "session_id": session})
brief = recall.rstrip("\\n") + "\\n\\n" + task if recall.strip() else task
done = subprocess.run(run, input=brief, stdout=subprocess.PIPE, env=dict(os.environ, ONEIRON_SESSION=session), text=True)
sys.stdout.write(done.stdout)
sys.stdout.flush()
sys.stderr.write(hook("end", {"asked": task, "said": done.stdout, "session_id": session}))
sys.exit(done.returncode)"""
# ONEIRON_REPLY_BUDGET: the bytes of a tool reply the harness shows inline (the server's default; 0 turns it off): a
# longer reply comes in parts, read on by the server's own tool reply_more (hosts/mcp, row hole-reply-budget)
budget = "8000"
env = {"ONEIRON_DOOR": seat, "ONEIRON_PLACE": place, "ONEIRON_REPLY_BUDGET": budget, **identity}
four = f"ONEIRON_DOOR={q(seat)} ONEIRON_AS={q(key)} ONEIRON_PLACE={q(place)} ONEIRON_ROOM={room} {seat_vars}" + (f" ONEIRON_TABLE={q(table)}" if table else "")
variables = "the hooks' four variables:" if not table else ("the hooks' five variables (ONEIRON_TABLE: the place of the lane's table, where hook start reads the rows "
    "given to the seat by name; a --table, or an ONEIRON_TABLE set at the hook's call after this line, wins):")
far = f"ONEIRON_DOOR={q(seat)} ONEIRON_PLACE={q(place)} ONEIRON_REPLY_BUDGET={budget} {seat_vars} " + " ".join(remote_mcp)
# THE DOOR'S START KEEPS ITS TURN ON ANY KIT (row m3-every-kit-door-start-keeps-its-turn; checked by
# tools/m3/every_kit_door_start_keeps_its_turn.sh): a seat started bare (no wrapper, no hook) gets its start from the
# kit's MCP server, whose start opens the turn in the room the server is told; so the entries of antigravity, codex and
# grok name the seat's room, in both forms (sol's does since row m3-sol-door-start-keeps-its-turn), and so does Claude
# Code's (.mcp.json, both forms: env and far) since row m3-door-start-joins-the-seats-open-turn: a door told the room
# joins the turn the seat's hook start opened there, whatever the processes' kinship (checked by
# tools/m3/door_start_joins_the_seats_open_turn.sh). A kit written before this row is mended by attaching again
roomed = dict(env, ONEIRON_ROOM=room)
local_entry = {"command": program, "args": mcp_args, "env": roomed}
far_roomed = f"ONEIRON_DOOR={q(seat)} ONEIRON_PLACE={q(place)} ONEIRON_REPLY_BUDGET={budget} ONEIRON_ROOM={q(room)} {seat_vars} " + " ".join(remote_mcp)
# A START MARK IS KNOWN BY ITS SESSION'S NAME (row hole-start-mark-known-by-session-name; checked by
# tools/m2/start_mark_known_by_session_name.sh): the ssh form's MCP entry (the company's and Antigravity's) and its two hook
# lines carry the session's name the loop exports (ONEIRON_SESSION, a new one a turn, exported before hook line 1 and the
# harness) across ssh, so the server and the hook start of one session name ONE mark, which that server takes at any
# age. With none exported, the far command is as before, byte for byte. The entry runs ssh through bash, which puts the
# name after the host; ssh joins the words after the host into the far command, as it did the one word before.
named = '"${ONEIRON_SESSION:+ONEIRON_SESSION=$(printf %q "$ONEIRON_SESSION") }"'
far_entry = {"command": "bash", "args": ["-c", 'exec "$0" "${@:1:3}" ${ONEIRON_SESSION:+"ONEIRON_SESSION=$(printf %q "$ONEIRON_SESSION")"} "${@:4}"', "ssh", "-o", "BatchMode=yes", host,
                                         f"ONEIRON_DOOR={q(seat)}", f"ONEIRON_PLACE={q(place)}", f"ONEIRON_REPLY_BUDGET={budget}", f"ONEIRON_ROOM={q(room)}", seat_vars, *remote_mcp]}
assert " ".join(far_entry["args"][6:]) == far_roomed
answer = answer.replace("@ROOM@", room).replace("@PERSON@", lead)
ask = {"args": {"placing": {"room": room, "thread": None, "head": "HEAD", "answers": None, "addressed": [{"Person": owner}], "once_for": None,
                            "continues": None, "regenerates": None, "started_session": None},
                "parts": [{"text": "QUESTION", "quote": None}], "end": "Complete"}}
company = [
    f"attached: the company {name} to the vault {vault}: its lead is the person {lead} (an agent, the role member at the company's place), a key of its own on each machine, made there ({key} on A ({host}) and {key_b} on B ({host_b}), B's key enrolled on A by A's key); the company's room is {room}, the Owner {owner} in it",
    f"the company's place: {place}",
    f"the company's door on A: {seat} (the seats' side of the vault's door: it carries a call proved by the key in the lead's key folder, and no other; the company is handed no other socket)",
    "MCP config (Claude Code: .mcp.json; for Antigravity's files run the kit with --harness antigravity), for a harness on A (ONEIRON_REPLY_BUDGET: a tool reply longer than that many bytes comes in parts, the tool reply_more reads on; 0 turns it off):",
    json.dumps({"mcpServers": {"oneiron": local_entry}}),
    "MCP config for a harness on another machine (the server runs on A, through ssh):",
    json.dumps({"mcpServers": {"oneiron": far_entry}}),
    variables,
    f"export {four}",
    "hook line 1, before a turn (recall.txt goes to the lead with the task; the turn is opened in the room):",
    f'{q(program)} hook start --query "$TASK" > recall.txt',
    "hook line 2, after it (the turn is kept in the room, with the notes the lead wrote in it):",
    f"printf 'asked: %s\\ndone and said: %s\\n' \"$TASK\" \"$RESULT\" | {q(program)} hook end",
    "the two hook lines from another machine:",
    f'ssh -o BatchMode=yes {host} {named}{q(four + " " + q(program) + " hook start --query ")}"$(printf %q "$TASK")" > recall.txt',
    f"printf 'asked: %s\\ndone and said: %s\\n' \"$TASK\" \"$RESULT\" | ssh -o BatchMode=yes {host} {named}{q(four + ' ' + q(program) + ' hook end')}",
    "the lead asks the Owner in the room through MCP, tool talk_turn_post (HEAD: the head talk_read_room gives, null in an empty room), and reads the answer in the ask's thread (talk_read_thread):",
    json.dumps(ask),
]
# the lane's builder: the destination of the table's export, for its landing (lane.sh land) with the two inputs; set
# before the lines of the ask, which stay the last two
table_export = [] if exports == "-" else [
    "the table's export, written after each of the builder's landings (lane.sh land with the two inputs: set it with them; " +
    ("none is set yet: the Owner names it in the record table-export beside the vault, and this kit is printed again)" if not exports else "its destination)") + ":",
    f"export M2_TABLE_EXPORT={q(exports)}",
]
if harness == "claude-code":
    company[-2:-2] = [
        "Native Claude (instead of loop or bridge capture): from the kit distribution run python3 -I kits/claude/install.py --kit KIT --seat COPY --mode local (or --mode far). KIT is this saved kit; COPY is the seat directory. Installs the skill, MCP and prompt/stop hooks. Do not enable both paths.",
    ]
company = company[:-2] + table_export + company[-2:]
# THE SSH FORM OF THE WRAPPER HARNESSES' KITS (row m3-kits-ssh-form-for-wrapper-harnesses; checked by
# tools/m3/kits_ssh_form.sh): ONE parameter, VAULT_HOST (attach.sh --vault-host), names the vault's host as the seat's
# machine reaches it by ssh; with it the codex, grok and sol kits print their second form, for a harness on another
# machine: the MCP entry runs the server on that host through ssh, and the wrapper runs both hooks there through ssh
# (SEAT's host), each acting there as the seat with the seat's key folder on the vault's host. Without it: the host A form.
ssh = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", vault_host] if vault_host else []
on = "for a harness on A" if not vault_host else (f"for a harness on another machine (the ssh form: the MCP server and both hooks run on the vault's host {vault_host} "
    "through ssh and act there as the seat; that machine needs ssh to the host in BatchMode and holds no key of the seat; a host not reached ends a hook with one line that names it, and the turn goes on)")
seat_of = lambda own, hook_env: json.dumps({"program": program, "env": hook_env, "harness": own, **({"host": vault_host} if vault_host else {})})
if harness == "antigravity":
    # Antigravity reads a workspace's plugins (plugin.json and mcp_config.json in .agents/plugins/<name>/; the server is
    # named <plugin>_<server>) and its hooks (.agents/hooks.json: a name, then the events with their commands)
    plugin, at = "oneiron-vault", "<workspace>/.agents"
    here = "env " + " ".join(q(f"{k}={v}") for k, v in [("ONEIRON_DOOR", seat), ("ONEIRON_AS", key), ("ONEIRON_PLACE", place), ("ONEIRON_ROOM", room)]
                             + list(identity.items()) + ([("ONEIRON_TABLE", table)] if table else [])) + " " + q(program)
    # the log lies where the harness runs: session_event.py takes its bytes along, whole in the line but for what it is
    carries = open(session_event, encoding="utf-8").read().split('"""\n', 1)[1]
    there = f"python3 -I -c {q(carries)} ssh -o BatchMode=yes {host} {q(four + ' ' + q(program))}"
    hooks = lambda run: json.dumps({"oneiron": {event: [{"type": "command", "command": f"python3 -c {q(adapter)} {word} {run}", "timeout": 60}]
                                                for event, word in [("PreInvocation", "start"), ("Stop", "end")]}})
    company = company[:3] + [
        f"Antigravity: three files in the lead's workspace, each the one line after its path. The plugin, {at}/plugins/{plugin}/plugin.json:",
        json.dumps({"name": plugin, "version": "1.0.0", "description": f"The vault of {name} through its own keyed door, as its lead: notes (plan, decision, result), the room, the asks."}),
        f"{at}/plugins/{plugin}/mcp_config.json, for a harness on A (the lead sees the server as {plugin}_oneiron; a session allows its tools with the permission mcp({plugin}_oneiron/*); with the sandbox on, Antigravity starts it outside the sandbox). A headless session (agy -p) denies the tools unless its settings allow mcp({plugin}_oneiron/*):",
        json.dumps({"mcpServers": {"oneiron": local_entry}}),
        f"{at}/hooks.json, for a harness on A (PreInvocation: at the first model call of each prompt the vault's recall reaches the lead as a system message and the turn is opened in the room; Stop: the turn is kept in the room, with the notes the lead wrote in it):",
        hooks(here),
        f"{at}/plugins/{plugin}/mcp_config.json, for a harness on another machine (the server runs on A, through ssh):",
        json.dumps({"mcpServers": {"oneiron": far_entry}}),
        f"{at}/hooks.json, for a harness on another machine (the two hook lines run on A, through ssh):",
        hooks(there),
        "With agy 1.6.1, an interactive session read these files once the workspace was added.",
        "Antigravity gives the vault no signal when it compacts a conversation, so the charter comes whole once per conversation unless the Setting notes.start.charter is each for that person.",
    ] + company[-2 - len(table_export):]
elif harness in ("codex", "grok"):
    # THE SEAT KITS OF CODEX AND GROK (row seat-kit-codex-and-grok; checked by tools/m3/seat_kits.sh). Each harness reads
    # its MCP servers from a TOML file of its own, [mcp_servers.<name>] with command, args and env (Codex:
    # <project>/.codex/config.toml or $CODEX_HOME/config.toml; Grok: <project>/.grok/config.toml or ~/.grok/config.toml).
    # Neither gives a session the words of a hook before it starts (Codex has no such hook; Grok's SessionStart output is
    # not read, its docs on hooks), so ONE wrapper script around the harness's command carries hook start and hook end.
    toml = lambda v: json.dumps(v) if isinstance(v, str) else "[" + ", ".join(map(toml, v)) + "]" if isinstance(v, list) else \
        "{ " + ", ".join(f"{k} = {toml(x)}" for k, x in v.items()) + " }"
    at = f"<workspace>/.{harness}"
    own = {"codex": ["codex", "exec", "-"], "grok": ["grok", "--prompt-file", "/dev/stdin"]}[harness]
    hook_env = {"ONEIRON_DOOR": seat, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room, **identity}
    if table:
        hook_env["ONEIRON_TABLE"] = table
    # CODEX'S SHORT LIST (row m3-move-in-prints-the-ssh-form; q90 (3)): codex starts an MCP server with a short list of the
    # caller's variables (HOME, LOGNAME, PATH, SHELL, USER, LANG, LC_ALL, TERM, TMPDIR, TZ) and those its entry names in
    # env_vars; its ssh form names SSH_AUTH_SOCK, so a seat machine whose ssh key is held only in an agent reaches the host
    entry = "mcp_servers.oneiron = " + toml(local_entry if not ssh else
                                            {"command": "ssh", "args": ssh[1:] + ["env " + far_roomed], **({"env_vars": ["SSH_AUTH_SOCK"]} if harness == "codex" else {})})
    script = WRAPPER.replace("@KIND@", harness).replace("@SEAT@", seat_of(own, hook_env))
    company = company[:3] + [
        f"{harness.capitalize()}: two files in the seat's workspace, each after its path line, {on}. The MCP entry, {at}/config.toml ({harness}'s own TOML; the server is named oneiron, it speaks with the seat's key at the seats' side of the door; " + ("Codex reads a project's file in a trusted project" + ("; codex hands the server only a short list of the caller's variables and those named in env_vars: SSH_AUTH_SOCK, for an ssh key held in an agent" if ssh else "") if harness == "codex" else "Grok reads a project's file once the folder is trusted: /hooks-trust, or ~/.grok/trusted_folders.toml") + "), one line:",
        entry,
        f"the wrapper around {harness}'s command, {at}/oneiron-seat (mode 700): hook start before the command (the vault's recall, with the rows given to the seat by name at the table, in front of the task; the turn opened in the seat's room), hook end after it (the turn kept in the room); its lines up to the line '# end of oneiron-seat':",
    ] + script.splitlines() + [
        "# end of oneiron-seat",
        f"the harness's command through it, in the workspace, the task on its standard input (any other command after the wrapper's name takes the place of {harness}'s own):",
        f"{at}/oneiron-seat {' '.join(map(q, own))}",
    ] + company[-2 - len(table_export):]
elif harness == "sol":
    # THE SEAT KIT OF SOL (row m3-kit-for-the-fifth-harness; checked by tools/m3/kit_fifth_harness.sh). sol runs
    # prime-agent with its -C folder (else the current one) as the session's folder and its brief as words or, when none
    # is given, on its standard input. prime-agent reads the MCP servers of <that folder>/.prime/agent/settings.json:
    # {"mcpServers": {<name>: {"type": "stdio", "command", "args", "env"}}}, where an env value is only {"env": <a
    # variable of the caller's>} and a plain string makes it pass over the whole file; so the seat's variables are words
    # of /usr/bin/env in args. prime-agent has no hooks of its own, so the pair wraps sol's command with the same
    # wrapper as codex's and grok's.
    at, own = "<workspace>/.prime", ["sol", "--tools"]
    hook_env = {"ONEIRON_DOOR": seat, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room, **identity}
    if table:
        hook_env["ONEIRON_TABLE"] = table
    # THE DOOR'S START KEEPS ITS TURN (row m3-sol-door-start-keeps-its-turn; checked by
    # tools/m3/sol_door_start_keeps_its_turn.sh): a sol seat started bare (no wrapper) gets its start from the kit's MCP
    # server, whose `hook start` opens the turn in the room the server is told and shows the rows given at the table it
    # is told; so the entry names the seat's room (and the lane's table, as the wrapper's hooks do), in both forms. A kit
    # written before this row is mended by attaching again (the record stands; the kit is printed anew)
    told = {"ONEIRON_ROOM": room, **({"ONEIRON_TABLE": table} if table else {})}
    entry = {"mcpServers": {"oneiron": {"type": "stdio", "command": "/usr/bin/env",
                                        "args": [f"{k}={v}" for k, v in dict(env, **told).items()] + [program, *mcp_args]} if not ssh else
                            {"type": "stdio", "command": "ssh", "args": ssh[1:] + ["env " + " ".join(f"{k}={q(v)}" for k, v in told.items()) + " " + far]}}}
    script = WRAPPER.replace("@KIND@", harness).replace("@SEAT@", seat_of(own, hook_env))
    company = company[:3] + [
        "Sol has no hooks of its own (sol runs prime-agent, which has none), so the pair wraps sol's command: hook start before it, hook end after it exits.",
        f"Sol: two files in the seat's workspace (the folder sol runs in, its -C), each after its path line, {on}. The MCP server, {at}/agent/settings.json (prime-agent's settings of that folder; the server is named oneiron, it speaks with the seat's key at the seats' side of the door; prime-agent takes an env value only from the caller's own variables, so the seat's are words of /usr/bin/env; a settings file already there takes oneiron as one more key of mcpServers), one line:",
        json.dumps(entry),
        f"the wrapper around sol's command, {at}/oneiron-seat (mode 700): hook start before the command (the vault's recall, with the rows given to the seat by name at the table, in front of the task; the turn opened in the seat's room), hook end after it (the turn kept in the room); its lines up to the line '# end of oneiron-seat':",
    ] + script.splitlines() + [
        "# end of oneiron-seat",
        "sol's command through it, in the workspace, the task on its standard input (sol reads its brief there when no words are given; any other command after the wrapper's name, such as sol with its -t, -C and --done-file, takes the place of sol's own):",
        f"{at}/oneiron-seat {' '.join(map(q, own))}",
    ] + company[-2 - len(table_export):]
# THE KIT NAMES THE ASK AND THE REQUEST (row m3-lead-sees-answers-and-knows-requests), in every harness's kit: how the lead
# makes a request and its kinds (notes_create tagged request and request-<kind>, or company_asks.sh request), how it asks
# by one command too, and where the Owner's answers to both reach it (hook start, a block of its own); set before the
# lines of the ask, which stay the last two
KINDS = ["fetch", "job", "queue-order", "publish", "picture"]
request = {"args": {"kind": "observation", "title": "request KIND: WHAT", "text": "WHAT", "tags": ["request", "request-KIND"], "about": [],
                    "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed",
                    "written_from": [], "origin": None}}
by_one = f"ONEIRON_PROGRAM={q(program)} ONEIRON_DOOR={q(seat)} ONEIRON_AS={q(key)} bash {q(asks)}"
requests = [
    "the lead makes a REQUEST of the Owner (its kinds: " + ", ".join(KINDS) + ") as a note at the company's place through MCP, tool notes_create, "
    "of kind observation tagged request and request-<kind> (KIND: one of the kinds; WHAT: the request's words):",
    json.dumps(request),
    "the request and the ask by one command each, with the lead's key (KIND and WHAT as above; QUESTION: the ask's words):",
    f"{by_one} request {q(place)} KIND \"$WHAT\"",
    f"{by_one} ask {q(place)} {room} {owner} \"$QUESTION\"",
    "the Owner's answer to an ask or a request is a turn of his in the room addressed to the lead, its first line "
    "'answer to ask <the ask's turn> (ask): ...' or 'answer to request <the request's note> (<kind>): ...'; hook start shows each, "
    "whole, in a block of its own at every start until a turn of the lead begun after it has ended; an answer to another seat is never in it",
]
company = company[:-2] + requests + company[-2:]
owners = [
    f"for the holder of the vault's Owner key alone, on A (no line of the company's; the Owner's side of the door): the open asks of the room of {name}, each with its turn, its messages and its text:",
    f"ONEIRON_DOOR={q(door)} {q(program)} call talk.read.asks --place {q(place)} null",
    "and the answer to one (TURN: the ask's turn; MESSAGE: its first message; ANSWER: the words):",
    f"ONEIRON_DOOR={q(door)} {q(program)} call talk.turn.post --place {q(place)} {q(answer)}",
]
# a lead of a saved definition (definition_kit.sh): its line after the company's door, and for a seat with no kit here the
# heading of the plain lines names the seat and no other harness; the Owner's line is after his two commands. Of one that was
# admitted, the first line says what it is, and with one key where that is: a word of the line that is not there is an error
told, plain = os.environ.get("M2_DEFINITION_TOLD"), os.environ.get("M2_DEFINITION_PLAIN")
for invited, own in [("(an agent, the role member at the company's place), ", os.environ.get("M2_DEFINITION_WHO")),
                     (f"a key of its own on each machine, made there ({key} on A ({host}) and {key_b} on B ({host_b}), B's key enrolled on A by A's key); ",
                      os.environ.get("M2_DEFINITION_ONE_KEY") and f"its one key {key}, made on A ({host}); ")]:
    if own:
        before, after = company[0].split(invited)
        company[0] = before + own + after
if plain:
    company[3] = plain + company[3][company[3].index(", for a harness on A"):]
if told:
    company.insert(3, told); owners.append(told)
for line in owners if part == "owner" else company:
    print(line)
PY
}

# ---- WHAT STEP 7 COUNTS: a real turn of the lead, as the vault holds it. `hook start` with the lead's key opened the turn
# in the company's room (its first message begins with M2_OPENED: the recall), `hook end` with the same key completed it,
# and its line `wrote: <kind> <note>, ...` names at least one note of the kind plan, decision or result that the lead's key
# wrote at the company's place after the turn's start. The Gate proves the key of each of the three acts and keeps no
# word of the program that spoke for it: the kit gives the lead's harness two ways to the door, the hooks and the MCP
# server, and a note the hooks did not write came through the other. Every read of this check goes through the seats'
# side of the door, the one the company is handed, with the lead's key.
# room_of <a|b> <out>: every turn of the company's room as the lead reads it on that machine, one JSON list
room_of() {
  local side=$1 out=$2 after=null
  echo '[]' > "$out"
  while [ -n "$after" ]; do
    "lead_$side" call talk.read.room --place "$COMPANY" "$(fill "$M2_ROOM_READ" ROOM "$ROOM" AFTER "$after")" > "$T/page" 2> "$T/page.err" \
      && after=$(python3 -I -c '
import json, sys
page, out = json.load(open(sys.argv[1]))["output"], sys.argv[2]
json.dump(json.load(open(out)) + page["turns"], open(out + ".new", "w"))
print(json.dumps(page["next_after"]) if page["next_after"] else "")' "$T/page" "$out" 2> "$T/page.err") && mv "$out.new" "$out" \
      || { WHY="talk.read.room on ${side^^} with the lead's key does not give the turns of the company's room ${ROOM:0:12}: $(first "$T/page.err" "$T/page")"; return 1; }
  done
}
# notes_of <a|b> <out>: the notes of the company's place as the lead lists them on that machine
notes_of() {
  "lead_$1" call notes.list --place "$COMPANY" "$M2_NOTES" > "$T/listed" 2> "$T/listed.err" && unwrap < "$T/listed" > "$2" \
    || { WHY="notes.list on ${1^^} with the lead's key does not give the notes of the company's place: $(first "$T/listed.err" "$T/listed")"; return 1; }
}
# real_turn <room file> <notes file> [<turn>]: the newest real turn of the lead (or that one), on two lines: "<turn> <kind>
# <note>, ..." and "said <sha256>", the hash of what the turn holds: the words of each of its messages, as the reader is
# given them, and each note it names with its title and the version its text stands at (its heads: hashes of the content,
# so one text reads as one version on every machine). Two reads are of the same turn only when both lines agree (M2-34).
real_turn() { python3 -I -c '
import hashlib, json, sys
room, notes, lead, opened, wrote = json.load(open(sys.argv[1])), {n["note"]: n for n in json.load(open(sys.argv[2]))}, *sys.argv[3:6]
for t in reversed(room):
    said = [m.get("text") or "" for m in t["messages"]]
    if t["row"]["author"] != lead or t["end"] != "Complete" or len(said) < 2 or not said[0].startswith(opened): continue
    if len(sys.argv) > 6 and t["turn"] != sys.argv[6]: continue
    named = [line[len(wrote):] for line in "".join(said[1:]).splitlines() if line.startswith(wrote)]
    held = []
    for pair in (named[-1].split(", ") if named else []):
        kind, _, note = pair.partition(" ")
        n = notes.get(note)
        if n and kind in ("plan", "decision", "result") and n["kind"] == kind and n["writer"] == lead and n["written"] >= t["row"]["at"]:
            held.append(pair)
    if held:
        holds = {"said": [m.get("text") for m in t["messages"]],
                 "notes": [[p, notes[p.partition(" ")[2]].get("title"), notes[p.partition(" ")[2]].get("version"), notes[p.partition(" ")[2]].get("pin")] for p in held]}
        print(t["turn"], ", ".join(held))
        print("said", hashlib.sha256(json.dumps(holds, sort_keys=True, ensure_ascii=False).encode()).hexdigest()); sys.exit(0)
sys.exit(1)' "$1" "$2" "$LEAD" "$M2_OPENED" "$M2_WROTE" "${@:3}" 2>/dev/null; }
# turn_kept: the vault answers at the seats' side of the door on A and on B, which carries no call without a key, and the
# lead's key speaks on both; TURN is the newest real turn of the lead read on A ("" when there is none yet) and WROTE the
# notes it names; with a turn, B gives the same within 90 s: the same turn naming the same notes, the same words in each of
# its messages and the same title and version of each note it names (real_turn's two lines). A note it names may be
# edited on A meanwhile, so after a read of B that differs A is read again, the same turn, and B is held to that.
TURN=""; WROTE=""; HOLDS=""
turn_kept() {
  local s got b i
  for s in a b; do
    seat_status "$s" \
      || { WHY="the seats' side of the door on ${s^^} (the company's door: \`run --seats\`; in the trial vault, put by \`tools/m2/trial.sh upgrade\`) does not answer status: $(first "$T/$s.status.err" "$T/$s.status")"; return 1; }
    grep -q "$A_VAULT" "$T/$s.status" || { WHY="\`status\` at the seats' side on ${s^^} does not show the vault ${A_VAULT:0:12}: $(first "$T/$s.status")"; return 1; }
    no_key_refused "$s" && speaks "$s" 90 || return 1
  done
  room_of a "$T/a.room" && notes_of a "$T/a.notes" || return 1
  got=$(real_turn "$T/a.room" "$T/a.notes") || { TURN=""; return 0; }
  TURN=${got%% *}; WROTE=${got%%$'\n'*}; WROTE=${WROTE#* }; HOLDS=${got##*$'\n'said }
  for i in $(seq 1 90); do
    room_of b "$T/b.room" && notes_of b "$T/b.notes" || return 1
    b=$(real_turn "$T/b.room" "$T/b.notes" "$TURN")
    [ "$b" = "$got" ] && return 0
    sleep 1
    room_of a "$T/a.room" && notes_of a "$T/a.notes" || return 1
    got=$(real_turn "$T/a.room" "$T/a.notes" "$TURN") \
      || { WHY="the turn ${TURN:0:12} of the lead, kept on A, is no longer read on A as a real turn of the lead naming its notes"; return 1; }
    WROTE=${got%%$'\n'*}; WROTE=${WROTE#* }; HOLDS=${got##*$'\n'said }
  done
  WHY="the turn ${TURN:0:12} of the lead, kept on A with the notes it names ($WROTE; what it holds hashes to ${HOLDS:0:16}), is not read the same on B in 90 s: B reads $( [ -n "$b" ] && echo "'${b%%$'\n'*}', what it holds hashing to ${b##*said }" | cut -c1-200 || echo "no such real turn")"; return 1
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
if [ "${1:-}" = rekey ]; then
  [ $# -eq 2 ] && [ -n "$2" ] && [[ "$2" != -* ]] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
  NAME=$2
  exec < /dev/null
  m1_config
  T=$(mktemp -d /tmp/m2-rekey.XXXXXX)
  trap 'rm -rf "$T"' EXIT
  WHY=""
  if trial_vault && rekey_resident "$NAME" && no_key_refused a && no_key_refused b; then
    echo "rekey green: $NAME: person ${LEAD:0:12} on vault ${A_VAULT:0:12}: $REKEYED (distinct per-host keys on A and on B ($M1_HOST_B), both answering done at the seats' side of the door)"
    exit 0
  fi
  echo "rekey red: ${WHY:-no answer}"; exit 1
fi
attach_usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
M2_PARENT_PROJECT=""; M2_EXISTING_PROJECT=""; M2_MCP_TOOLS=""
NAME=""; HARNESS=claude-code; VAULT_HOST=""; REF=()
while [ $# -gt 0 ]; do
  case "$1" in
    --parent|--project)
      [[ -z "$M2_PARENT_PROJECT$M2_EXISTING_PROJECT" && -n "${2:-}" && "$2" != -* && "$2" != *[[:space:][:cntrl:]]* ]] || attach_usage
      if [ "$1" = --parent ]; then M2_PARENT_PROJECT=$2; else M2_EXISTING_PROJECT=$2; fi
      shift 2 ;;
    --tools)
      # MCP accepts up to 64 verb or pack Names (96 bytes each), never an option as a selector.
      [[ -z "$M2_MCP_TOOLS" && ${2:-} =~ ^[a-z0-9_-]+([.,][a-z0-9_-]+)*$ && ,$2 != *,--* ]] || attach_usage
      IFS=, read -r -a selectors <<< "$2"
      [ "${#selectors[@]}" -le 64 ] || attach_usage
      for selector in "${selectors[@]}"; do [ "${#selector}" -le 96 ] || attach_usage; done
      M2_MCP_TOOLS=$2; shift 2 ;;
    --harness) [ $# -ge 2 ] || attach_usage; HARNESS=$2; shift 2 ;;
    --definition) [ $# -ge 2 ] && [ -n "$2" ] || attach_usage; REF=("$2"); shift 2 ;;
    --vault-host) [ $# -ge 2 ] && [ -n "$2" ] || attach_usage; VAULT_HOST=$2; shift 2 ;;
    -*) attach_usage ;;
    *) [ -z "$NAME" ] || attach_usage; NAME=$1; shift ;;
  esac
done
case "$HARNESS" in claude-code) KEPT="" ;; antigravity|codex|grok|sol) KEPT=.$HARNESS ;; *) attach_usage ;; esac
# the ssh form is the wrapper harnesses' (the other two kits print both forms already); kept apart from the host A form. The
# seat of a definition is known once its lead is attached (definition_kept)
case "$HARNESS:$VAULT_HOST" in *:) ;; codex:*|grok:*|sol:*) KEPT=$KEPT.ssh ;; *) [ "${#REF[@]}" -gt 0 ] || attach_usage ;; esac
[ -n "$NAME" ] || attach_usage
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m2-attach.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if trial_vault && attach "$NAME" "${REF[@]}" && definition_kept && no_key_refused a && no_key_refused b && kit "$NAME" > "$T/kit" && kit "$NAME" owner > "$T/kit.owner"; then
  ( umask 077; cp "$T/kit" "$FA/attach-$NAME$KEPT.txt"; cp "$T/kit.owner" "$FA/attach-$NAME.owner.txt" )
  cat "$T/kit"
  # Keep the Owner's commands in the separate file when printing a scoped kit. Preserve the original two-part print otherwise.
  [ -n "$M2_PARENT_PROJECT$M2_EXISTING_PROJECT$M2_MCP_TOOLS" ] || cat "$T/kit.owner"
  and_b=" and of B's ($M1_HOST_B)"
  echo "attach green: the company $NAME is attached to the vault ${A_VAULT:0:12}: its lead ${LEAD:0:12} speaks with its own key at the seats' side of A's door${DEFINITION_ONE_KEY:-$and_b}, which carries no call without a key; its room is ${ROOM:0:12}; the company's lines above are kept in $FA/attach-$NAME$KEPT.txt (they name no socket of the Owner's) and the Owner's two commands in $FA/attach-$NAME.owner.txt${DEFINITION_ID:+; its lead is of the saved definition ${DEFINITION_ID:0:12}, version $DEFINITION_VERSION, for the seat $DEFINITION_SEAT}"
  exit 0
fi
echo "attach red: ${WHY:-no answer}"; exit 1
