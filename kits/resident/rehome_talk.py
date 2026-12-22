"""Carry a room's conversation into another room as history.

`copy_turns` reads the old room oldest first and has every author tell their own turns again in the new room. Both rooms
then read the same turns in the same order: authors, words, ends and marks, branches and threads, answers and quotes.
It gives which new turn stands for which old one. That map is the caller's alone: the new room is told nothing of it.

The old room is only read. Every turn is told by its own author, under that author's own Grants, with the verb that
writes its mark: a job's end with talk.turn.job_end, a carried answer with talk.turn.carry_answer. So neither comes to
read as a fresh word of its author's. What an author may not do at the new place ends the run with the door's answer:
nobody tells a turn for another, and nobody is added to a room.

A run that was cut is run again with the same arguments. A copy that stands whole is taken as it is. The rest is told
under the call names it had, so the door gives its first answer for what it has done, and no turn is told twice.

Left behind, because a copy that said it would not be true, or because no read or Grant gives it:
- a turn with no words, which asks a seat to go on or to answer again: a copy would ask it afresh. It is not in the map,
  and what followed it follows the turn before it;
- the link from a turn to the session it started, which on a job's end says whose job it was: a copy started none;
- whom a job's end was addressed to: a carrier's Grants let it name nobody, except as the end of a job it ran;
- a turn's band: no read of a room tells it, so a copy gets the one the door gives any post there.
"""

from collections import defaultdict
import re


# The first line talk.turn.carry_answer writes. The answer's own words follow the blank line after it.
CARRIED = re.compile(r"answer to (?P<what>ask|request) (?P<id>[0-9a-f]+) "
                     r"\([^()]*, carried, not signed by the Owner\): .*\n\n(?P<words>(?s:.*))")


def copy_turns(call, reader, old, old_room, new, new_room):
    """Carry the turns `reader` is shown in `old_room` into `new_room`; gives {old turn's id: its copy's id}.

    `old` and `new` are the rooms' places: a Place object, or None for the default place. `reader` reads both rooms.
    `call(who, verb, place, args, *, once=None)` submits as that Person and gives a done answer's output; at any other
    answer it raises. `once` is the call's stable name (--call)."""
    source = with_words(read_room(call, reader, old, old_room))
    for seen in source.values():
        check_tellable(seen, source)
    copies = Copies(call, reader, new, new_room, source)
    for first, *_ in copies.writes.values():
        copies.carry(first)
    for _, *later in copies.writes.values():  # last, for they can name what others said in between
        for write in later:
            copies.carry(write)
    return {turn: copies.turns[turn] for turn in source}


def read_room(call, reader, place, room):
    """The room's turns by id, oldest first. How long a page is, the door's Setting says."""
    turns, after = {}, None
    while True:
        page = call(reader, "talk.read.room", place, {"room": room, "after": after, "rows": None})
        turns.update((seen["turn"], seen) for seen in page["turns"])
        after = page["next_after"]
        if after is None:
            return turns


def with_words(turns):
    """The turns that have words. What followed one that has none follows the turn before it."""
    for seen in turns.values():
        for link in ("follows", "thread"):
            while seen["row"][link] in turns and not turns[seen["row"][link]]["messages"]:
                seen["row"][link] = turns[seen["row"][link]]["row"]["follows"]
    return {turn: seen for turn, seen in turns.items() if seen["messages"]}


def check_tellable(seen, source):
    """Stop before anything is told when a turn cannot be told as it reads."""
    why, mark = None, seen["row"]["mark"]
    if any(message["text"] is None for message in seen["messages"]):
        why = "its words are not shown to the reader"
    elif mark == "Carried":
        answer = carried(seen)
        if answer is None or answer["what"] == "ask" and answer["id"] not in source:
            why = "talk.turn.carry_answer cannot tell this carried answer again"
    elif mark not in (None, "JobEnd"):
        why = f"no verb is known here that writes the mark {mark}"
    if why is not None:
        raise ValueError(f"turn {seen['turn']} cannot be carried: {why}")


def carried(seen):
    return CARRIED.fullmatch("".join(message["text"] for message in seen["messages"]))


def writes(seen):
    """The turn's messages, one list for each time its author wrote in it: the last message of a write has its end."""
    lists = [[]]
    for message in seen["messages"]:
        lists[-1].append(message)
        if message["row"]["end"] is not None:
            lists.append([])
    return [write for write in lists if write]


class Copies:
    """The copies in the new room so far, and how the next write of an old turn gets its own."""

    def __init__(self, call, reader, place, room, source):
        self.call, self.reader, self.place, self.room, self.source = call, reader, place, room, source
        self.writes = {turn: writes(seen) for turn, seen in source.items()}
        self.holder = {one["message"]: write for told in self.writes.values() for write in told for one in write}
        self.turns, self.messages = {}, {}  # an old id: its copy's id
        self.standing = defaultdict(list)  # the turns the new room had before this run, under the turn each follows
        for there in read_room(call, reader, place, room).values():
            self.standing[there["row"]["follows"]].append(there)

    def carry(self, write):
        """Give a write its copy: the one that stands, or one its author tells now."""
        if write[0]["message"] in self.messages:
            return
        for named in self.named(write):
            self.carry(named)
        seen = self.source[write[0]["row"]["turn"]]
        parent = self.turns.get(seen["row"]["follows"])
        if seen["turn"] in self.turns:
            self.tell(write, self.last_quoted(write) or self.turns[seen["turn"]])
        elif parent is None:
            self.tell_first(write)
        elif not self.take(seen, parent):
            self.tell(write, parent)

    def named(self, write):
        """The writes that come first: the turn's own before this one, and those it names. The order of the read alone
        does not do: two machines' clocks can put an answer before its ask."""
        seen = self.source[write[0]["row"]["turn"]]
        row, told = seen["row"], self.writes[seen["turn"]]
        found = told[:told.index(write)]
        if not found:
            turns = [row["follows"], row["thread"], row["regenerates"], (row["once_for"] or {}).get("turn")]
            found = [self.writes[turn][0] for turn in turns if turn in self.writes]
        messages = [message["row"]["answers"] for message in write] + self.quoted(write)
        return found + [self.holder[message] for message in messages if message in self.holder]

    def quoted(self, write):
        return [message["row"]["quote"]["message"] for message in write if message["row"]["quote"] is not None]

    def last_quoted(self, write):
        """The copy of the last turn the write quotes, if any: a thread's words are quoted only by what follows them."""
        turns = [self.holder[message][0]["row"]["turn"] for message in self.quoted(write) if message in self.holder]
        return next((copy for turn, copy in reversed(self.turns.items()) if turn in turns), None)

    def take(self, seen, parent):
        """Take the copy an earlier run finished, if one stands."""
        for there in self.standing[parent]:
            if there["turn"] not in self.turns.values() and self.reads_as(there, seen):
                self.keep(there["turn"], seen["messages"], [message["message"] for message in there["messages"]])
                return True
        return False

    def keep(self, copy, messages, copied):
        self.turns[messages[0]["row"]["turn"]] = copy
        self.messages.update(zip((message["message"] for message in messages), copied, strict=True))

    def links(self, seen):
        """Whom the turn addresses and which turns it names, by their copies' ids. A link to a turn with no copy is left
        out, as a read leaves out a link to a turn it does not show."""
        row, once = seen["row"], seen["row"]["once_for"]
        if once is not None:
            once = {**once, "turn": self.turns[once["turn"]]} if once["turn"] in self.turns else None
        return {
            "addressed_to": [] if row["mark"] == "JobEnd" else row["addressed_to"],
            "thread": self.turns.get(row["thread"]),
            "regenerates": self.turns.get(row["regenerates"]),
            "once_for": once,
        }

    def message(self, message):
        """The message as it reads in the new room."""
        row, quote = message["row"], message["row"]["quote"]
        if quote is not None:
            quote = {**quote, "message": self.messages.get(quote["message"])}
        answers = self.messages.get(row["answers"])
        return {"text": message["text"], "end": row["end"], "answers": answers, "quote": quote}

    def reads_as(self, there, seen):
        """Whether a turn of the new room reads as the copy of `seen`, whatever it follows."""
        row = {**self.links(seen), "author": seen["row"]["author"], "mark": seen["row"]["mark"]}
        said = [self.message(message) for message in seen["messages"]]
        if row["mark"] == "Carried":
            ask = carried(seen)["id"]
            said[0]["text"] = said[0]["text"].replace(ask, self.turns.get(ask, ask), 1)
        reads = [{"text": message["text"], **{key: message["row"][key] for key in ("end", "answers", "quote")}}
                 for message in there["messages"]]
        return said == reads and all(there["row"][key] == value for key, value in row.items())

    def tell_first(self, write):
        """Tell a turn that follows nothing: it goes on the new room's own head.

        A run that was cut may have told it on an earlier head. The door then refuses its name for another request, and
        a turn that opens with its words shows which head that was. The same words do not make it the copy (two rooms
        can open alike): the door alone knows what was told under the name."""
        now = self.call(self.reader, "talk.read.room", self.place, {"room": self.room, "after": None, "rows": 1})
        earlier = [head for head, turns in self.standing.items()
                   if any(there["messages"] and there["messages"][0]["text"] == write[0]["text"] for there in turns)]
        refused = None
        for head in [now["head"], *earlier]:
            try:
                self.tell(write, head)
                return
            except (Exception, SystemExit) as error:  # a kit's call may end the program with the door's answer
                refused = refused or error
        raise refused

    def tell(self, write, head):
        """Have the author tell it after `head`, or go on with the turn's copy when an earlier write of it has one."""
        seen = self.source[write[0]["row"]["turn"]]
        row, links, said = seen["row"], self.links(seen), [self.message(message) for message in write]
        placing = {"room": self.room, "thread": links["thread"], "head": head, "answers": said[0]["answers"],
                   "addressed": [], "once_for": None, "continues": None, "regenerates": None, "started_session": None}
        verb = "talk.turn.post"
        if seen["turn"] in self.turns:
            placing["continues"] = self.turns[seen["turn"]]
        else:
            placing |= {"addressed": [{"Person": who} for who in links["addressed_to"]],
                        "once_for": links["once_for"], "regenerates": links["regenerates"]}
            verb = {"JobEnd": "talk.turn.job_end", "Carried": "talk.turn.carry_answer"}.get(row["mark"], verb)
        args = {"placing": placing, "end": said[-1]["end"] or "Incomplete",
                "parts": [{"text": message["text"], "quote": message["quote"]} for message in said]}
        if verb == "talk.turn.carry_answer":
            answer = carried(seen)
            args = {"room": self.room, "ask": self.turns.get(answer["id"], answer["id"]), "text": answer["words"]}
        once = f"rehome-talk-{self.room}-{write[0]['message']}"
        posted = self.call(row["author"], verb, self.place, args, once=once)
        self.keep(posted["turn"], write, posted["messages"])
