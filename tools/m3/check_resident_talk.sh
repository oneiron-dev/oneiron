#!/usr/bin/env bash
# check_resident_talk.sh: A ROOM'S CONVERSATION COMES ALONG AS HISTORY (row resident-rehome-talk).
# M3 piece: 5
#   [M1_PROGRAM=<oneiron>] bash tools/m3/check_resident_talk.sh
# kits/resident/rehome_talk.py at the door of ONE scratch vault on this machine (tools/m1/lib.sh): no model, no network, no
# second host, no key printed. Everyone who writes has a key of their own; the old room is at the default place, the new
# one at a relationship's own place in the same world.
# The row's case: two successive turns of a room arrive in the new one, and both rooms read the same messages in the same
# order, blanks and line ends as they were, by the same authors, with the same ends; one copy for each turn.
# The builder's own, after it: a room of more than one page with answers, quotes, a thread, a branch, turns made again,
# turns written bit by bit, a partial turn, a job's end and a carried answer; a run cut after every call it writes, then
# run again; a new room with words and a head of its own; a room read out of order; an author who cannot write there; a
# turn no verb can tell again; a wider destination audience; an identical local reply after C1 on resume; a pre-submission
# failure in tell_first; an empty-message ask_again turn; a private thread.
# The last line is "resident room transfer green" only when all of it held; else a red line, and exit 1.
set -uo pipefail
umask 077
unset CDPATH M2_VAULT M2_ALSO_AT INTO MEMORY_DIRS VAULT_HOST
unset ONEIRON_DOOR ONEIRON_AS ONEIRON_PLACE ONEIRON_ROOM ONEIRON_SESSION ONEIRON_TABLE ONEIRON_MODEL ONEIRON_HARNESS
M1_CONFIG=/dev/null M1_KEEP=0 M1_MODEL_SERVER='' M1_MODEL_ID=''
red() { echo "resident room transfer red: $*"; exit 1; }
ROOT=$(cd "$(dirname "$0")/../.." && pwd) || exit 1
cd "$ROOT" || exit 1
if [[ -z ${M1_PROGRAM:-} ]]; then
  cargo build --offline --locked -q -p host-node -p host-home || red "could not build oneiron"
  M1_PROGRAM=${CARGO_TARGET_DIR:-target}/debug/oneiron
fi
[[ $M1_PROGRAM = /* ]] || M1_PROGRAM=$PWD/$M1_PROGRAM
# shellcheck source=../m2/attach.sh
. "$ROOT/tools/m2/attach.sh"
# shellcheck source=../m2/seat.sh
. "$ROOT/tools/m2/seat.sh"
exec < /dev/null
m1_config
M1_HOST_B=''
T=$(mktemp -d /tmp/m3-resident-talk.XXXXXX) || exit 1
trap m1_cleanup EXIT
WHY=''

# person <name>: an agent with a key of its own in $T/people/<name> and its id beside it
person() {
  local name=$1 at=$T/people/$1 inv id enrol
  mkdir -p "$T/people"
  ask "people.invite of $name" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$name")" || return 1
  inv=$(jget "$T/inv" invitation) && id=$(jget "$T/inv" person) || { WHY="people.invite of $name answered $(first "$T/inv")"; return 1; }
  ask "people.accept of $name" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "machine.name_agent of $name" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$id" MACHINE "$A_MACHINE")" || return 1
  ask "key new for $name" "$T/key" oa key new "$at" --person "$id" || return 1
  chmod 700 "$at"
  enrol=$(jget "$T/key" args_raw) || { WHY="key new for $name printed no args_raw"; return 1; }
  ask "people.enrol_key of $name" "$T/a.enrol" oa call people.enrol_key --call "resident-talk-$name" --args-raw "$enrol" || return 1
  [ "$(jget "$T/a.enrol" answer)" = done ] || owners_confirm "resident-talk-$name" "$enrol" > /dev/null || return 1
  echo "$id" > "$at.id"
}

need_a && need_pack talk || red "$WHY"
for name in lead other carrier outsider; do person "$name" || red "$WHY"; done

python3 -I -B - "$ROOT" "$T" "$OWNER" "$M1_PROGRAM" <<'PY' || red "$(tail -n 1 "$T/why" 2> /dev/null || echo "the check did not run to its end")"
import json
from pathlib import Path
import secrets
import subprocess
import sys
import time
import traceback

root, T, OWNER, program = sys.argv[1:]
sys.path.insert(0, root + "/kits/resident")
from rehome_talk import copy_turns

people = {path.stem: path.read_text().strip() for path in Path(T, "people").glob("*.id")}
lead, other, carrier, outsider = (people[name] for name in ("lead", "other", "carrier", "outsider"))
keys = {who: f"{T}/people/{name}" for name, who in people.items()}


class Refused(Exception):
    pass


def call(who, verb, place, args, *, once=None):
    """The row's adapter: one call as that Person, with that Person's own key; the Owner at the Owner's side."""
    line = [program, *(["--as", keys[who]] if who != OWNER else []), "call", verb, "--args-stdin"]
    line += ["--place", json.dumps(place)] if place is not None else []
    line += ["--call", once] if once is not None else []
    env = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": f"{T}/" + ("a.keys/door" if who == OWNER else "a.seat")}
    ran = subprocess.run(line, input=json.dumps(args), text=True, capture_output=True, cwd=T, env=env, timeout=60)
    answer = json.loads(ran.stdout) if ran.returncode == 0 else {}
    if answer.get("answer") != "done":
        raise Refused(f"{verb}: {answer.get('answer') or ran.stderr.strip()[:300]}")
    return answer["output"]


def make_room(place, *members):
    room = call(OWNER, "scope.make_room", place, None)
    for who in members:
        call(OWNER, "scope.add_to_room", place, {"room": room, "who": who, "history": "Full", "role": None})
    return place, room


def narrower():
    return {**world, "relationship": {"One": "01" + secrets.token_hex(32)}}


def read(place, room, who=OWNER):
    """The room as the door gives it, page after page."""
    turns, owners, pages, after = [], [], 0, None
    while True:
        page = call(who, "talk.read.room", place, {"room": room, "after": after, "rows": None})
        turns, owners, pages, after = turns + page["turns"], owners + page["word_sources"], pages + 1, page["next_after"]
        if after is None:
            return {"turns": turns, "owners": owners, "head": page["head"], "pages": pages}


def post(who, at, words, head, *, verb="talk.turn.post", end="Complete", quotes=(), **placing):
    parts = [words] if isinstance(words, str) else words
    return call(who, verb, at[0], {
        "placing": {"room": at[1], "thread": None, "head": head, "answers": None, "addressed": [], "once_for": None,
                    "continues": None, "regenerates": None, "started_session": None, **placing},
        "parts": [{"text": text, "quote": quote} for text, quote in zip(parts, [*quotes, *[None] * len(parts)])], "end": end})


def words_of(page):
    return [(turn["row"]["author"], turn["end"], [message["text"] for message in turn["messages"]]) for turn in page["turns"]]


def with_ids(value, ids):
    """What a read of the old room gives, with every id the copies' own; when and in which session each was written is
    left out, for that is the copy's own too."""
    if isinstance(value, dict):
        return {key: with_ids(one, ids) for key, one in value.items() if key not in ("at", "session")}
    if isinstance(value, list):
        return [with_ids(one, ids) for one in value]
    return ids.get(value, value) if isinstance(value, str) else value


def roster(at):
    return call(OWNER, "scope.read_roster", at[0], {"of": at[1], "within": {"from": None, "until": None}, "labels": False})


def carried_whole(source, new, copies, own=(), in_order=True):
    """Both rooms read the same under the map: every visible turn, once, in order, with all its links. `own`: the
    new room's own turns."""
    old, page = read(*source), read(*new)
    turns = old["turns"]
    told = {turn["turn"]: turn for turn in page["turns"] if turn["turn"] not in own}
    assert set(copies) == {turn["turn"] for turn in turns}, "the map does not name each old turn"
    assert len(copies) == len(told) and set(copies.values()) == set(told), "the new room does not hold each copy once"
    if in_order:
        assert list(copies) == [turn["turn"] for turn in turns] and list(copies.values()) == list(told), "another order"
    ids = {source[1]: new[1], **copies}
    for turn in turns:
        ids.update((a["message"], b["message"]) for a, b in zip(turn["messages"], told[copies[turn["turn"]]]["messages"], strict=True))
    for turn in turns:
        there, here = with_ids(turn, ids), with_ids(told[copies[turn["turn"]]], {})
        if turn["row"]["mark"] == "Carried":
            ask = turn["answered"]["turn"]
            there["messages"][0]["text"] = there["messages"][0]["text"].replace(ask, ids[ask], 1)
        if turn["row"]["mark"] == "JobEnd":
            there["row"]["addressed_to"] = []
        assert there == here, f"a copy reads otherwise: {there} and {here}"
    by_turn = lambda owners: sorted(owners, key=lambda one: one["turn"])
    assert by_turn(with_ids(old["owners"], ids)) == by_turn(one for one in page["owners"] if one["turn"] not in own), "the Owner's own words are not the same turns"


def the_rows_case():
    page = read(*old)
    before = page, roster(old)
    new, asked = make_room(narrower(), lead, other), []

    def heard(who, verb, place, args, *, once=None):
        asked.append((who, verb, place))
        return call(who, verb, place, args, once=once)

    copies = copy_turns(heard, lead, *old, *new)
    arrived = read(*new)
    assert words_of(page) == two == words_of(arrived), f"the new room reads {words_of(arrived)}"
    assert list(copies) == [turn["turn"] for turn in page["turns"]] and list(copies.values()) == [turn["turn"] for turn in arrived["turns"]]
    assert len(set(copies.values())) == 2 and not set(copies) & set(copies.values()), "a turn has no copy of its own"
    assert arrived["head"] == copies[page["head"]], "the next word would not go on from the last copy"
    assert [one for one in asked if one[1] not in ("talk.read.room", "scope.read_roster")] == [(lead, "talk.turn.post", new[0]), (other, "talk.turn.post", new[0])]
    assert (lead, "scope.read_roster", old[0]) in asked and (lead, "scope.read_roster", new[0]) in asked, "rosters were not checked"
    assert before == (read(*old), roster(old)), "the old room was changed"
    carried_whole(old, new, copies)


def tell_a_long_room(at):
    """A room that holds every kind of turn a carrying meets, and a private thread beside it."""
    opened = post(lead, at, "Before we ", None, end="Incomplete")["turn"]
    post(lead, at, "start.", opened, continues=opened)
    ask = post(lead, at, "  Which ledger?\n\n\tThe blue one, or the red one?  \n", opened, addressed=[{"Person": OWNER}])
    both = post(other, at, ["Both.\n", "\n in two parts "], ask["turn"], answers=ask["messages"][0], quotes=[None, words(ask, 2, 15)])
    begun = post(lead, at, "I began", both["turn"], end="Incomplete")
    urged = post(other, at, "Go on.", begun["turn"], answers=begun["messages"][0])
    post(lead, at, " and went on", begun["turn"], continues=begun["turn"], end="Incomplete", quotes=[words(urged, 0, 5)])
    post(lead, at, ["; ", "it is done.\n"], begun["turn"], continues=begun["turn"], answers=both["messages"][0])
    aside = post(other, at, "a word aside", ask["turn"], thread=ask["turn"])
    reply = post(lead, at, "\tand one more", aside["turn"], thread=ask["turn"], answers=aside["messages"][0], end="Incomplete")
    more = post(other, at, "one more?", reply["turn"], thread=ask["turn"], quotes=[words(reply, 1, 4)])
    post(lead, at, " aside", more["turn"], thread=ask["turn"], continues=reply["turn"], quotes=[words(more, 0, 3)])
    post(lead, at, "one more, said better", reply["turn"], thread=ask["turn"], regenerates=reply["turn"])
    post(other, at, f"on an older turn, {ask['turn']}", ask["turn"], addressed=[{"Person": lead}])
    post(lead, at, "It is done, said better.", both["turn"], regenerates=begun["turn"])
    post(carrier, at, "the count came out even\n", None, verb="talk.turn.job_end")
    post(OWNER, at, "the scan came to its end", read(*at)["head"], verb="talk.turn.job_end", addressed=[{"Person": lead}])
    call(carrier, "talk.turn.carry_answer", at[0], {"room": at[1], "ask": ask["turn"], "text": " The blue one.\n\n  Keep   both pages. \n"})
    again = post(other, at, "Both, again.", ask["turn"], regenerates=both["turn"])
    heard = post(other, at, "what I was asked", again["turn"], once_for={"turn": again["turn"], "scope": "Author"})
    last = post(OWNER, at, "  The Owner's own words.  ", heard["turn"], once_for={"turn": heard["turn"], "scope": "All"}, answers=heard["messages"][0])
    half = post(lead, at, "half a senten", last["turn"], end="Incomplete")["turn"]
    post(lead, at, "half a senten", last["turn"], end="Incomplete")
    post(lead, at, "ce, and its end", half, continues=half)
    apart = narrower()
    thread = call(OWNER, "scope.start_thread", apart, at[1])
    call(OWNER, "scope.add_to_thread", apart, {"thread": thread, "who": lead, "history": "Full"})
    try:  # the door takes no turn in a private thread today (TALK-N10); from the day it does, nobody else may read a copy
        post(lead, (apart, at[1]), PRIVATE, ask["turn"], thread=ask["turn"])
    except Refused:
        pass


def words(said, start, end):
    return {"message": said["messages"][0], "start": start, "end": end}


def open_asks(at, ids):
    items = call(OWNER, "talk.read.place_asks", at[0], {"room": at[1]})["items"]
    return [(ids[one["id"]], one["kind"], one["asker"], one["text"]) for one in items]


def long_rooms_case():
    new, told = make_room(narrower(), lead, other, carrier), []

    def counted(who, verb, place, args, *, once=None):
        if once is not None:
            told.append(once)
        return call(who, verb, place, args, once=once)

    before = roster(new)
    copies = copy_turns(counted, OWNER, *long, *new)
    writes = len(told)
    assert read(*long)["pages"] > 2, "the long room is one page"
    assert roster(new) == before, "somebody was added to the new room"
    assert words_of(read(*new, who=outsider)) == [], "a person who is in neither room reads the copies"
    assert PRIVATE not in str(words_of(read(*new, who=other))), "a private thread's words are in the room"
    carried_whole(long, new, copies)
    asks = open_asks(long, copies)
    assert asks and asks == open_asks(new, {copy: copy for copy in copies.values()}), "another ask is open in the new room"
    assert copy_turns(counted, OWNER, *long, *new) == copies, "a second run gives another map"
    assert set(told) == set(told[:writes]), "a second run used different call identities"
    carried_whole(long, new, copies)
    return writes


def cut_case(writes):
    """A run cut after every call it writes: the door has done it, the run has not heard. Then it is run again."""
    for number in range(writes):
        new, left = make_room(narrower(), lead, other, carrier), [number]

        def cut(who, verb, place, args, *, once=None):
            output = call(who, verb, place, args, once=once)
            if once is not None:
                left[0] -= 1
                if left[0] < 0:
                    raise Refused("cut")
            return output

        try:
            copy_turns(cut, OWNER, *long, *new)
        except Refused as error:
            assert str(error) == "cut", f"cut after call {number}: {error}"
        else:
            raise AssertionError("the cut run went through")
        carried_whole(long, new, copy_turns(call, OWNER, *long, *new))


def out_of_order_case():
    """The old room as clocks that differ could order it: every answer before what it answers."""
    new = make_room(narrower(), lead, other, carrier)

    def backwards(who, verb, place, args, *, once=None):
        output = call(who, verb, place, args, once=once)
        return {**output, "turns": output["turns"][::-1]} if verb == "talk.read.room" and args["room"] == long[1] else output

    carried_whole(long, new, copy_turns(backwards, OWNER, *long, *new), in_order=False)


def untellable_case():
    """A turn that no verb tells as it reads stops the run before anybody has told anything."""
    def press(turn):  # as a press on the Owner's phone is written: one line, no answer of its own under it
        if turn["row"]["mark"] == "Carried":
            turn["messages"][0]["text"] = turn["messages"][0]["text"].split("\n")[0]

    def unknown(turn):
        turn["row"]["mark"] = turn["row"]["mark"] and "Unheard"

    def unread(turn):
        turn["messages"] and turn["messages"][-1].update(text=None)

    new = make_room(narrower(), lead, other, carrier)
    for change in (press, unknown, unread):
        def changed(who, verb, place, args, *, once=None):
            assert once is None, f"{verb} was called"
            output = call(who, verb, place, args)
            if verb == "talk.read.room":
                for turn in output["turns"]:
                    change(turn)
            return output

        try:
            copy_turns(changed, OWNER, *long, *new)
        except ValueError as error:
            assert "cannot be carried" in str(error), error
        else:
            raise AssertionError(f"a run went through: {change.__name__}")
    assert read(*new)["turns"] == [], "something was told"


def own_words_case():
    """The new room has words of its own, one of them the old room's first words; a run is cut, and somebody speaks."""
    new = make_room(narrower(), lead, other)
    first = post(lead, new, two[0][2], None)["turn"]
    second = post(other, new, "a word of this room's own", first)["turn"]

    def cut(who, verb, place, args, *, once=None):
        if who == other:
            raise Refused("cut")
        return call(who, verb, place, args, once=once)

    try:
        copy_turns(cut, OWNER, *old, *new)
    except Refused:
        pass
    between = post(lead, new, "said between the two runs", read(*new)["head"])["turn"]
    copies = copy_turns(call, OWNER, *old, *new)
    page = {turn["turn"]: turn for turn in read(*new)["turns"]}
    one, two_ = copies.values()
    assert list(page) == [first, second, one, between, two_], "a turn was told twice, or one of the room's own was taken for a copy"
    assert page[one]["row"]["follows"] == second and page[two_]["row"]["follows"] == one, "a copy does not hang where it belongs"
    assert read(*new)["head"] == between, "the room's own head was moved"


def absent_author_case():
    new = make_room(narrower(), lead, other)

    def without(who, verb, place, args, *, once=None):
        if who == other:
            raise Refused("this author is not here")
        return call(who, verb, place, args, once=once)

    try:
        copy_turns(without, OWNER, *old, *new)
    except Refused as error:
        assert str(error) == "this author is not here"
    else:
        raise AssertionError("a run without one author went through")
    assert words_of(read(*new)) == two[:1], "somebody wrote for an author who was not there"


def wider_audience_case():
    """A destination room with a reader who could not read the source history fails closed before any turn is told."""
    def no_writes(who, verb, place, args, *, once=None):
        assert once is None, f"{verb} was called despite wider destination audience"
        return call(who, verb, place, args)

    new = make_room(narrower(), lead, other, outsider)
    try:
        copy_turns(no_writes, OWNER, *old, *new)
    except ValueError:
        pass
    else:
        raise AssertionError("copy_turns allowed a destination room with outsider having Full history")
    assert read(*new)["turns"] == [], "turns were posted to a destination room with wider audience"
    assert words_of(read(*new, who=outsider)) == [], "outsider read carried turns"

    src = make_room(narrower(), lead, other)
    post(lead, src, "written before outsider joined", None)
    time.sleep(0.01)
    call(OWNER, "scope.add_to_room", src[0], {"room": src[1], "who": outsider, "history": "FromNow", "role": None})
    dst = make_room(narrower(), lead, other, outsider)
    try:
        copy_turns(no_writes, OWNER, *src, *dst)
    except ValueError:
        pass
    else:
        raise AssertionError("copy_turns allowed a FromNow member of source to read earlier turns in destination")
    assert read(*dst)["turns"] == [], "turns were posted despite FromNow audience widening"
    assert words_of(read(*dst, who=outsider)) == [], "outsider read earlier turns via FromNow widening"


def identical_local_post_on_resume_case():
    """Resuming after an identical local reply under C1 posts a distinct carried turn and targets it for follow-ups."""
    src = make_room(narrower(), lead, other)
    t1 = post(lead, src, "Opening question?", None)
    t2 = post(other, src, "Exact same reply.", t1["turn"], answers=t1["messages"][0],
              quotes=[words(t1, 0, 7)], addressed=[{"Person": lead}])
    t3 = post(lead, src, "Follow-up to turn 2.", t2["turn"], answers=t2["messages"][0], quotes=[words(t2, 0, 5)])
    dst = make_room(narrower(), lead, other)

    def stop_before_t2(who, verb, place, args, *, once=None):
        if once is not None and who == other:
            raise Refused("interrupted before turn 2")
        return call(who, verb, place, args, once=once)

    try:
        copy_turns(stop_before_t2, OWNER, *src, *dst)
    except Refused as error:
        assert str(error) == "interrupted before turn 2", error
    else:
        raise AssertionError("the interrupted run went through")

    after_c1 = read(*dst)["turns"]
    assert len(after_c1) == 1, f"expected only C1 after cut, got {len(after_c1)}"
    c1 = after_c1[0]
    c1_msg = c1["messages"][0]["message"]
    local_t2 = post(
        other, dst, "Exact same reply.", c1["turn"],
        answers=c1_msg, quotes=[{"message": c1_msg, "start": 0, "end": 7}],
        addressed=[{"Person": lead}],
    )

    copies = copy_turns(call, OWNER, *src, *dst)
    assert copies[t1["turn"]] == c1["turn"], "C1 was not reused on resume"
    assert copies[t2["turn"]] != local_t2["turn"], "resume claimed other's independent local post by content alone"
    page = {turn["turn"]: turn for turn in read(*dst)["turns"]}
    assert local_t2["turn"] in page, "the local post disappeared"
    carried_whole(src, dst, copies, own=(local_t2["turn"],))
    c2_msg = page[copies[t2["turn"]]]["messages"][0]["message"]
    c3 = page[copies[t3["turn"]]]
    assert c3["row"]["follows"] == copies[t2["turn"]], "follow-up did not follow the carried turn"
    assert c3["messages"][0]["row"]["answers"] == c2_msg, "follow-up did not answer the carried turn"
    assert c3["messages"][0]["row"]["quote"]["message"] == c2_msg, "follow-up did not quote the carried turn"
    assert copy_turns(call, OWNER, *src, *dst) == copies, "a second resume did not keep the same carried map"


def tell_first_preserves_failure_case():
    """A pre-submission failure on head C in tell_first propagates unchanged and never retries on earlier head A."""
    dst = make_room(narrower(), lead, other)
    a = post(other, dst, "local turn A", None)["turn"]
    b = post(lead, dst, two[0][2], a)["turn"]
    c = post(other, dst, "local turn C", b)["turn"]
    assert read(*dst)["head"] == c

    write_attempts = []

    def fail_before_submit(who, verb, place, args, *, once=None):
        if once is not None:
            write_attempts.append((verb, args["placing"]["head"]))
            raise RuntimeError("adapter transport failure before submission")
        return call(who, verb, place, args, once=once)

    try:
        copy_turns(fail_before_submit, OWNER, *old, *dst)
    except RuntimeError as error:
        assert str(error) == "adapter transport failure before submission", error
    else:
        raise AssertionError("pre-submission adapter failure did not propagate")
    assert write_attempts == [("talk.turn.post", c)], f"tell_first retried unexpectedly: {write_attempts}"
    assert [turn["turn"] for turn in read(*dst)["turns"]] == [a, b, c], "a turn was posted after pre-submission failure"

    exit_attempts = []

    def exit_before_submit(who, verb, place, args, *, once=None):
        if once is not None:
            exit_attempts.append((verb, args["placing"]["head"]))
            raise SystemExit(7)
        return call(who, verb, place, args, once=once)

    try:
        copy_turns(exit_before_submit, OWNER, *old, *dst)
    except SystemExit as error:
        assert error.code == 7, error
    else:
        raise AssertionError("SystemExit in tell_first did not propagate")
    assert exit_attempts == [("talk.turn.post", c)], f"tell_first retried after SystemExit: {exit_attempts}"
    assert [turn["turn"] for turn in read(*dst)["turns"]] == [a, b, c], "a turn was posted after SystemExit"

    copies = copy_turns(call, OWNER, *old, *dst)
    page = {turn["turn"]: turn for turn in read(*dst)["turns"]}
    one, two_ = copies.values()
    assert list(page) == [a, b, c, one, two_], "working run after failure did not append cleanly on C"
    assert page[one]["row"]["follows"] == c and page[two_]["row"]["follows"] == one, "carried turns did not follow C"


def ask_again_rejected_case():
    """A source room containing an empty-message ask_again turn fails closed before any turn is posted."""
    src = make_room(narrower(), lead, other)
    ask = post(lead, src, "Which ledger?", None)
    reply = post(other, src, "Both.", ask["turn"], answers=ask["messages"][0])
    request = call(OWNER, "talk.turn.ask_again", src[0], {"room": src[1], "ask": {"turn": reply["turn"], "how": "MakeAgain"}})["turn"]
    post(other, src, "what I was asked", request, once_for={"turn": request, "scope": "Author"})
    dst = make_room(narrower(), lead, other)

    def no_writes(who, verb, place, args, *, once=None):
        assert once is None, f"{verb} was called despite empty-message ask_again turn"
        return call(who, verb, place, args)

    try:
        copy_turns(no_writes, OWNER, *src, *dst)
    except ValueError as error:
        assert request in str(error) and "cannot be carried" in str(error), error
    else:
        raise AssertionError("copy_turns silently dropped an empty-message ask_again turn")
    assert read(*dst)["turns"] == [], "turns were posted despite empty-message ask_again turn"


def main():
    global world, old, two, long, PRIVATE
    room = call(OWNER, "scope.make_room", None, None)
    world = next(one["place"] for one in call(OWNER, "scope.read_rooms", None, None) if one["room"] == room)
    for who in (lead, other, outsider):
        call(OWNER, "grant.give_role", None, {"holder": {"kind": "Person", "id": who}, "role": "member", "reach": {"At": world}})
    verbs = {one["name"]: one["power"] for one in call(OWNER, "pack.list_verbs", None, None)}
    powers = sorted({verbs["talk.turn.job_end"], verbs["talk.turn.carry_answer"]})
    call(OWNER, "grant.give", None, {"holder": {"kind": "Person", "id": carrier}, "role": None, "powers": powers, "reach": {"At": world}, "kind": "Ordinary", "line_maxima": {}, "widens": None})
    call(OWNER, "checkin.write_mode_row", None, {"Put": {"id": "01" + secrets.token_hex(32), "about": {"Class": "checkin.class.reversible_work"}, "at": "Vault", "whom": {"Person": carrier}, "mode": "NeverAsk", "author": {"PolicyHolder": OWNER}}})
    old = (None, room)
    for who in (lead, other, carrier):  # a room inside this one's place is read by who is in both
        call(OWNER, "scope.add_to_room", None, {"room": room, "who": who, "history": "Full", "role": None})
    two = [(lead, "Complete", ["  The first turn,\n\n\twith a tab and blanks at its end  \n"]), (other, "Complete", ["\n", "and the next: \u00e9\u4e2d\U0001f4d3\r\n "])]
    post(other, old, two[1][2], post(lead, old, two[0][2][0], None)["turn"])
    the_rows_case()
    print("passed: two successive turns arrived in the new room: the same words, authors and ends in the same order, one copy each")
    call(OWNER, "setting.set", None, {"key": "talk.read.room_page_max", "place": "Vault", "value": {"Int": 3}})
    PRIVATE, long = "a private word", make_room(narrower(), lead, other, carrier)
    tell_a_long_room(long)
    writes = long_rooms_case()
    print("passed: a long room arrived with every link and mark, and the same asks are open; a second run told nothing twice")
    own_words_case()
    print("passed: a new room kept its own words and its own head, and a cut run went on past them")
    absent_author_case()
    untellable_case()
    print("passed: nobody told a turn for an absent author, and a turn no verb can tell stopped the run at its start")
    wider_audience_case()
    print("passed: a destination room with a wider audience stopped the run before anything was told")
    identical_local_post_on_resume_case()
    print("passed: an identical local post after C1 was never claimed on resume, and follow-ups targeted the carried turn")
    tell_first_preserves_failure_case()
    print("passed: pre-submission failures in tell_first propagated unchanged without retrying on an earlier head")
    ask_again_rejected_case()
    print("passed: an empty-message ask_again turn failed closed with zero turns posted")
    call(OWNER, "setting.set", None, {"key": "talk.read.room_page_max", "place": "Vault", "value": {"Int": 64}})
    out_of_order_case()
    print("passed: a room read backwards arrived with every link")
    cut_case(writes)
    print(f"passed: a run cut after each of its {writes} calls was finished by the next, no turn told twice")


try:
    main()
except Exception as error:
    traceback.print_exc()
    Path(T, "why").write_text(f"{type(error).__name__}: {' '.join(str(error).split())[:600]}\n")
    sys.exit(1)
PY
echo "resident room transfer green"
