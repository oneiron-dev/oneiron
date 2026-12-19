#!/usr/bin/env bash
# The build host denies network and supplies this head's oneiron and exact test binaries.
umask 077
exec </dev/null 2>/dev/null
if (( $# )) || [[ ${M1_PROGRAM:-} != /* || ! -f $M1_PROGRAM || ! -x $M1_PROGRAM ||
                   ! -f ${M1_PROGRAM%/*}/host-node || ! -x ${M1_PROGRAM%/*}/host-node ]]; then
    echo 'house 03 decisions LACKS unrun M1_PROGRAM'
    exit 2
fi
exec /usr/bin/env -i PATH=/usr/bin:/bin LC_ALL=C.UTF-8 M1_CONFIG=/dev/null \
    GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file M1_PROGRAM="$M1_PROGRAM" python3 -I - <<'PY'
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

# Share the 60 s budget across the probe, every target and the joined fixture.
# Leave five seconds for timeout escalation and removing scratch homes.
DEADLINE = time.monotonic() + 55

LABEL = "house 03 decisions"
JOIN = "m3-house-03-later-word-wins"
PROBE = "m3-question-rows-inside"
PROGRAM = Path(os.environ["M1_PROGRAM"])
TARGETS = [
    ("m3-relay-seat-reads-only-his-mail",
     "packs/pack-talk/tests/m3_relay_seat_reads_only_his_mail.rs", (
         "delegate_alone_or_wrong_binding_reads_nothing",
         "relay_read_shows_only_lead_words_to_bind_giver",
         "relay_read_pages_without_repeat_or_loss",
         "relay_read_rechecks_open_asks_from_saved_mark",
         "relay_read_answers_paused_with_no_items",
         "relay_read_fails_at_once_when_grant_taken_back",
     )),
    ("m3-relayed-words-wake-and-stop-one-place",
     "packs/pack-talk/tests/m3_relayed_words_wake_and_stop_one_place.rs", (
         "relay_words_and_stop_refuse_wrong_binding",
         "relay_word_is_literal_data_with_relay_source",
         "relay_words_wake_once_and_replay_same_turn",
         "relay_stop_pauses_place_until_owner_resume",
         "relay_permissions_separate_and_end_on_withdrawal",
         "two_relay_word_ids_read_in_order_same_text",
     )),
    ("m3-phone-press-closes-one-room-ask",
     "packs/pack-talk/tests/m3_phone_press_closes_one_room_ask.rs", (
         "choice_rejects_bad_options_and_bad_recommendation",
         "relay_press_posts_one_carried_answer_to_lead",
         "relay_press_replay_returns_first_answer_only",
         "two_presses_one_winner_one_closed_refusal",
         "phone_press_cannot_answer_tasks_or_held_act",
         "press_on_other_owners_card_leaves_it_open",
     )),
    ("m3-place-asks-name-their-handler",
     "packs/pack-talk/tests/m3_place_asks_name_their_handler.rs", (
         "place_asks_projects_open_items_once_oldest_first",
         "place_asks_omits_closed_foreign_and_writer_only_items",
         "place_asks_shows_only_matched_route_and_revision",
         "place_asks_unrouted_item_stays_with_reason",
         "place_asks_reroute_applies_without_restart",
     )),
    ("m3-clock-hands-open-item-to-one-handler",
     "hosts/home/tests/m3_clock_hands_open_item_to_one_handler.rs", (
         "clock_hands_two_tickets_to_two_orders_once",
         "three_receiver_receipts_are_scoped",
         "owner_ask_stays_for_relay_read",
         "reopen_preserves_acceptances",
         "pause_then_resume_once",
         "removed_carrier_cannot_handoff",
     )),
    ("m3-carried-outcome-reaches-next-opening",
     "hosts/home/tests/m3_carried_outcome_reaches_next_opening.rs", (
         "job_outcome_returns_once_by_named_h7_call",
         "carried_answers_return_once_each_to_entry_lead",
         "relay_answer_is_not_mirrored",
         "owed_returns_delivered_once_after_resume",
         "answer_reappears_until_complete_lead_turn_ends",
     )),
    ("held-write-yes-lands",
     "hosts/node/tests/host.rs", (
         "door::caller_key::a_held_write_the_owner_approved_lands_once_when_its_seat_tells_it_again",
     )),
]


def fail(reason, owner):
    print(LABEL, "LACKS", reason, owner)
    sys.exit(2)


def scratch():
    return tempfile.TemporaryDirectory(prefix="decisions.", dir="/tmp")


def environment(home):
    return dict(os.environ, HOME=home, TMPDIR=home)


def remaining():
    seconds = DEADLINE - time.monotonic()
    if seconds <= 0:
        raise TimeoutError
    return seconds


def bounded(*args):
    return ["timeout", "-k", "2", str(remaining()), *args]


def checked(owner, command):
    with scratch() as home:
        p = subprocess.run(bounded(*command), env=environment(home),
                           stdin=subprocess.DEVNULL, capture_output=True, text=True)
    if p.returncode in (124, 126, 127, 137):
        fail("unrun", owner)
    both = p.stdout + "\n" + p.stderr
    if p.returncode or re.search(r"\b(red|skip(s|ped|ping)?|unrun|not\s+measured|lacks|"
                                 r"real\s+run\s+owed|carrier\s+only)\b", both, re.I):
        fail("failed", owner)
    if re.search(r"\b(TALK-N10|joint|disclosure|outside)\b", both, re.I):
        fail("disclosure", owner)
    return p.stdout.removesuffix("\n").split("\n")


def question():
    probe = Path("tools/m3/question_inside.sh")
    if not probe.is_file():
        fail("missing", PROBE)
    lines = checked(PROBE, ["bash", probe])
    if not lines[-1].startswith("question inside: green ("):
        fail("wrong end", PROBE)
    for step in ("answer: green (", "answered: green ("):
        if not any(line.startswith(step) for line in lines[:-1]):
            fail("lost evidence", PROBE)


def exact(owner, source, cases):
    # Look beside the supplied link, not in a target directory of our own choosing.
    binary = PROGRAM.parent / "house-tests" / source.stem
    if not binary.is_file() or not os.access(binary, os.X_OK):
        fail("unrun", owner)
    lines = checked(owner, [binary, "--exact", "--include-ignored", *cases])
    if any(lines.count(f"test {name} ... ok") != 1 for name in cases):
        fail("lost case", owner)
    results = [s for s in lines if s.startswith("test result:")]
    tests = [s for s in lines if s.startswith("test ") and not s.startswith("test result:")]
    summary = (rf"test result: ok\. {len(cases)} passed; 0 failed; 0 ignored; 0 measured; "
               r"\d+ filtered out; finished in \d+(?:\.\d+)?s")
    counts = [s for s in lines if s.startswith("running ")]
    if len(counts) != 1 or not re.fullmatch(rf"running {len(cases)} tests?", counts[0]):
        fail("incomplete", owner)
    if len(tests) != len(cases):
        fail("incomplete", owner)
    if len(results) != 1 or not re.fullmatch(summary, results[0]):
        fail("incomplete", owner)


# Use the public setup functions with a new vault. Only three small replies go to
# the driver; the shell owns both hosts and tears them down on EOF or failure.
HOST = r"""
set -uo pipefail
exec 3>&1 >"$HOME/setup" 2>&1
. tools/m1/lib.sh && . tools/m2/seat.sh && . tools/m3/carrier.sh || exit 2
m1_config
T=$HOME/fixture
mkdir "$T" || exit 2
trap m1_cleanup EXIT
need_a && need_pack tasks && need_pack notes && need_pack talk && need_b || exit 1
PA=$M1_PROGRAM DOOR_A=$T/a.keys/door PB=$TB/o DOOR_B=$TB/b.keys/door
FA=$T SEAT_A=$T/a.seat SEAT_B=$TB/b.seat
attach desk || exit 1
printf '%s %s %s %s\n' "$OWNER" "$LEAD" "$ROOM" "$COMPANY" >&3
# carrier_make grants just the powers of the three relay verbs at this place.
read -r M3_CARRIER_VERBS || exit 1
carrier_make desk || exit 1
echo "$CARRIER" >&3
read -r restart || exit 1
stop_a
start_a --peer "$B_MACHINE=$(peer_door_of_b)" || exit 1
echo reopened >&3
read -r finish
"""


def require(ok):
    if not ok:
        fail("wrong join", JOIN)


def joined(home):
    for path in ("tools/m1/lib.sh", "tools/m2/seat.sh", "tools/m2/attach.sh",
                 "tools/m3/carrier.sh", "tools/m3/move_company_in.sh"):
        if not Path(path).is_file():
            fail("unrun", JOIN)
    with subprocess.Popen(bounded("bash", "-c", HOST),
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          text=True, env=environment(home)) as fixture:
        def ready(request=None):
            if request is not None:
                print(request, file=fixture.stdin, flush=True)
            line = fixture.stdout.readline().strip()
            if not line:
                fail("unrun", JOIN)
            return line

        owner, lead, room, place = ready().split(maxsplit=3)
        base = Path(home) / "fixture"
        people = {None: owner, "lead-desk": lead}

        def client(seat, *args, data=None):
            env = environment(home)
            env["ONEIRON_DOOR"] = base / ("a.seat" if seat else "a.keys/door")
            key = ["--as", base / seat] if seat else []
            return subprocess.run([PROGRAM, *key, *args], input=data, capture_output=True,
                                  text=True, timeout=remaining(), env=env, cwd=home,
                                  stdin=subprocess.DEVNULL if data is None else None)

        def call(seat, verb, args, *, local=True, refuse=None):
            p = client(seat, "call", verb, *(["--place", place] if local else []), json.dumps(args))
            if refuse:
                require(p.returncode == 1 and re.fullmatch(refuse, json.loads(p.stdout)["data"]["word"]))
                return
            require(p.returncode == 0)
            answer = json.loads(p.stdout)
            require(answer["answer"] == "done")
            receipt = answer["receipt"]
            require(receipt["verb"] == verb and receipt["actor"] == {"kind": "Person", "id": people[seat]})
            if seat:
                require(receipt["proved"] == "proved by a key of their own")
            return answer["output"], receipt

        listing = client(None, "mcp", "--reply-budget", "0",
                         data='{"jsonrpc":"2.0","id":1,"method":"tools/list"}\n')
        require(listing.returncode == 0)
        talk = {t["_meta"]["verb"]: t["inputSchema"]["properties"]["args"]
                for t in json.loads(listing.stdout)["result"]["tools"]
                if t.get("_meta", {}).get("verb", "").startswith("talk.")}

        # Select only installed Talk operations, never a fallback write through
        # tasks.answer, carry_answer or a post masquerading as a phone event.
        def operation(pattern):
            matches = [v for v in talk if re.search(pattern, v)]
            if len(matches) != 1:
                fail("unrun", JOIN)
            return matches[0]

        bind = operation(r"[._]bind$")
        inbox = operation(r"[._](relay[._]read|read[._]relay)$")
        press = operation(r"[._]press$")
        word = operation(r"[._]relay[._]words?$")
        choice = operation(r"[._]choice$")
        bridge = "carrier-desk"
        relay = ready(json.dumps([inbox, press, word]))
        require(len({owner, lead, relay}) == 3)
        people[bridge] = relay

        def form(verb, **values):
            schema = talk[verb]
            fields = schema["properties"]
            args = {k: v for k, v in context.items() if k in fields}
            args.update(values)
            if not set(schema.get("required", [])) <= args.keys() <= fields.keys():
                fail("unrun", JOIN)
            return args

        context = dict(room=room, lead=lead, owner=owner, relay=relay, topic="proofs")
        binding, _ = call(None, bind, form(bind))
        context["binding"] = binding["binding"]

        # Give the bridge two genuine, still pending ids that it must not settle:
        # a Tasks question and the Owner's guard on another key enrolment.
        created, _ = call("lead-desk", "tasks.create", {
            "line": "edition", "role": "Task", "open_to_take": True, "watch": False,
            "waits_on": [], "written_from": [], "brief": {
                "objective": "check the edition", "intent": "", "limits": [],
                "read_first": [], "done_means": ["checked", ""], "ask_when": []}})
        task = created["task"]
        call("lead-desk", "tasks.take", {"task": task})
        asked, _ = call("lead-desk", "tasks.ask", {"task": task, "spec": {
            "what": "Which edition?", "options": [{"id": "amber", "then": "use amber"}],
            "who": [owner], "need": 0, "decide": "First", "default": "Proceed", "consult": False}})
        question = asked.get("asked", asked)["ask"]
        key = client(None, "key", "new", base / "extra", "--person", owner)
        require(key.returncode == 0)
        held = client(None, "call", "people.enrol_key", "--args-raw", json.loads(key.stdout)["args_raw"])
        require(held.returncode == 0 and json.loads(held.stdout)["answer"] == "held")
        pending, _ = call(None, "checkin.open_asks", None, local=False)
        guard, = pending

        def room_page(seat=None):
            page, _ = call(seat, "talk.read.room", {"room": room, "order": "OldestFirst"})
            require(page["next_after"] is None)
            return page

        def read(turn):
            view, _ = call(None, "talk.read.turn", {"room": room, "turn": turn})
            require(view["turn"]["turn"] == turn and view["turn"]["end"] == "Complete")
            return view["turn"]

        def post(text):
            placing = {"room": room, "head": room_page("lead-desk")["head"], "addressed": []}
            return call("lead-desk", "talk.turn.post", {
                "placing": placing, "parts": [{"text": text}], "end": "Complete"})[0]["turn"]

        options = ["zinc", "amber"]  # deliberately not sorted
        prompt = form(choice, text="Which cover?", options=options, recommendation=options[0])
        posted, card_receipt = call("lead-desk", choice, prompt)
        ask = posted["turn"]
        question_turn = read(ask)
        require(question_turn["row"]["author"] == lead)
        asks, _ = call(None, "talk.read.place_asks", {"room": room})
        require([item["id"] for item in asks["items"]] == [ask])
        card, = call(bridge, inbox, form(inbox))[0]["items"]
        require(card["ask"] == ask and card["options"] == options and card["recommendation"] == options[0])
        selected, = [o for o in card["options"] if o != card["recommendation"]]

        # These are the stand-in's inputs. The press carries no comment.
        comment = "Use amber.\n  Keep the café sign.\n"
        contrary = "Use zinc."
        start = card_receipt["at"]

        def event(verb, n, **args):
            return form(verb, event_id=f"cover-{n}", source_at=start + n, **args)

        first = event(press, 1, ask=ask, option=selected)
        inputs = [(press, first), (word, event(word, 2, text=comment)),
                  (word, event(word, 3, text=contrary))]
        commits = []
        for verb, args in inputs:
            output, receipt = call(bridge, verb, args)
            # Talk writes memory.turn rows, not necessarily entries in receipt.acts.
            written = [bytes(k["key"]).hex() for k in receipt["changed"] if k["table"] == "memory.turn"]
            require(len(written) == 1 and written[0].endswith(output["turn"]))
            require(receipt["at"] > args["source_at"])
            commits.append((output["turn"], receipt["at"]))
            if verb == press:
                # Snapshot settlement before either word can change it.
                decision = read(output["turn"])
        ids = [ask] + [turn for turn, at in commits]
        require(len(set(ids)) == 4)
        require(ready("restart") == "reopened")

        # Look through the public reads after the restart. The room is new, so
        # exact membership and order also catch a mirror or a second answer.
        def body(turn):
            return "".join(m["text"] for m in turn["messages"])

        def audit(expected):
            require([t["turn"] for t in room_page()["turns"]] == expected)
            require(read(ask) == question_turn)
            require(call(None, "tasks.get", {"task": question})[0]["state"] == "Asked")
            require(call(None, "checkin.open_asks", None, local=False)[0] == pending)
            asks, _ = call(None, "talk.read.place_asks", {"room": room})
            require(not any(item["id"] == ask for item in asks["items"]))
            turns = []
            for (turn, at), (verb, args) in zip(commits, inputs):
                seen = read(turn)
                row = seen["row"]
                require(row["room"] == room and row["author"] == relay and row["at"] == at)
                source = row["source"]
                require(source["owner"] == owner and source["event_id"] == args["event_id"]
                        and source["source_at"] == args["source_at"])
                if verb == press:
                    require(seen == decision)
                    require(row["mark"] == "Carried" and row["addressed_to"] == [lead])
                    require(row["answers"] == question_turn["messages"][-1]["message"])
                    require(source["option"] == selected)
                else:
                    require(row["answers"] is None and body(seen) == args["text"])
                turns.append(seen)
            return turns

        settled = audit(ids)
        replay, _ = call(bridge, press, first)
        require(replay["turn"] == ids[1])
        call(bridge, press, event(press, 4, ask=ask, option=options[0]), refuse=r"talk\.[a-z_.]*closed")
        for n, target in enumerate((question, guard["ask"]), 5):
            call(bridge, press, event(press, n, ask=target, option=selected), refuse=r"talk\.[a-z_.]+")
        require(audit(ids) == settled)

        # The scripted lead uses its own opening, not the stand-in's input, to
        # draft the next cover. This changes the work, not the earlier answer.
        opening = room_page("lead-desk")["turns"]
        require(opening[1:] == settled)
        cover = {"Use zinc.": "Zinc cover draft", "Use amber.": "Amber cover draft"}
        draft = cover[body(opening[-1]).splitlines()[0]]
        action = post(draft)
        require(body(read(action)) == "Zinc cover draft")
        require(audit(ids + [action]) == settled)
        print("finish", file=fixture.stdin, flush=True)
    if fixture.returncode:
        fail("unrun", JOIN)


def main():
    owner = PROBE
    try:
        question()
        gaps = []
        for owner, path, cases in TARGETS:
            source = Path(path)
            if source.is_file():
                exact(owner, source, cases)
            else:
                gaps.append(owner)
        if gaps:
            print(LABEL, "LACKS", *gaps)
            sys.exit(1)
        owner = JOIN
        with scratch() as home:
            joined(home)
    except (OSError, subprocess.TimeoutExpired):
        fail("unrun", owner)
    except (ValueError, KeyError, IndexError, TypeError, AttributeError):
        fail("wrong join" if owner == JOIN else "failed", owner)
    print(LABEL, "green")


main()
PY
