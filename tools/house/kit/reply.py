"""The relay seat's client: a lead's turns out to the Owner's phone, his presses and words back in.

    python3 -I tools/house/kit/reply.py OP < frame

One JSON frame on stdin, {vault, place, room, lead, phase, source, revision, settings, input}; one JSON
line on stdout, {state, refs, reason}: done, waiting, refused or unknown, then what each piece of the work
came to in its order, then a safe code that quotes nothing. The exit code is 0 whatever the state.

  OP      phase    source, revision               input
  read    read     the binding, any               {}
  send    request  the lead's request note, pin   {delivery: the pin preflight answered, or null}
  press   request  the phone's event, its ms      {reply_to, option, comment: his exact words, or null}
  say     request  the phone's event, its ms      {text: his exact words, reply_to: or null}
  before  before   the binding, any               {opening: the turn the lead goes on to answer, now}
  after   after    the binding, any               {opening: the turn the lead has answered, now}
  tick    tick     the binding, any               {opening: the turn being answered, or null; now}

THE LAUNCH reads four variables and no other: ONEIRON_PROGRAM (run by its absolute path), ONEIRON_DOOR
(all that program is given), ONEIRON_AS (the relay seat's key folder) and ONEIRON_KIT_PROFILE, one JSON
file nobody may write: `source` {vault, place, room, lead}, the one scope served; `binding` and `route`,
the seat's own; `reader`, the key folder of a second seat that only reads; `transfer_place`, where
preflight stores its pins; `relay_host`, the socket of the process that holds the phone's one bot;
`journal`, a private folder; and, if wanted, `outbox_root` (preflight's) and `rows`, the turns a page.

THE SEATS. The relay seat calls talk.relay.read, talk.relay.press and talk.relay.say, and nothing else: it
has no power over notes, files or held acts and never writes as the Owner. What the lead asks for is proved
by the reader seat, never taken from the frame. A request is a note the lead alone wrote, at the frame's
place and pin; a file's pin is a version the lead's own key stored at the transfer place, with that hash
and length, under the band the relay may show.

OUT. Words go to the phone only from a turn talk.relay.read shows (the lead's, Complete, addressed to the
Owner, within the stored band), and nothing in them is a command. A turn no request names is an ordinary
reply, its Markdown turned into the phone's, or a card with its real options, `then`, recommendation and
`why`. A request {op, turn, binding, target, digest} must name that turn, this binding, this route and the
SHA-256 of the turn's text. Its `op` is one of
  answer    the reply; with a delivery, its files follow in preflight's order; then `closing`, if given,
            which must be the turn's own last line
  photo     the same, and every file must be a photo; document: the same, every file a document
  paste     the exact text; a `name` keeps it for an edit
  text      the reply as one message kept under `name`
  edit      the turn's text in place of the named message, by its original id on the same route
  pin       pins the named message, while it still shows that turn; unpin takes the pin off
  digest    one message a `day`, at most a line for each of the `exceptions` the lead chose; the same
            day's next one edits it
  list      sends nothing: the names on this route and what stays unresolved (turn and digest null)

THE JOURNAL. A turn has one reply: one intent, one indexed attempt for each part, one end. An attempt is on
disk before the relay host is given the part, and the phone's id of it after. Just before, the page that
showed the turn and the request are read again, so a pause, a grant taken back, a turn withdrawn or a
request changed stops the very next part. A part whose outcome was lost is never sent again: a later run
asks the relay host after it, once. `sent` lets the rest go on, `unsent` lets the part go, and any other
answer leaves the reply unresolved for good. A file leaves the outbox for its `.sent` folder only when the
phone has all of it and it is still the file that was pinned; no batch sweeps up an unresolved one.

IN. An event of his is on disk, in the order it came, before anything is done with it, and is filed once. A
press settles its card through talk.relay.press, whose first winner stands. Its comment and every later
word go through talk.relay.say, dated by the phone, and settle nothing. The source id keeps what they are
about: `EVENT>TURN` for a reply to what the phone showed of a turn, `EVENT+comment>CARD` for a press's
comment, `EVENT>sent:ID` for a message this journal does not know. While the lead is on a turn his words
wait in that order and no ordinary reply goes out; a press is filed at once.

NOTICES (working, wait, stopped, refused, recovery, closed, unshown) are messages of their own in fixed
words, one for each cause and never part of a reply. A press or word that could not be filed shows one.

THE RELAY HOST gets one JSON line a connection and answers one. {route, key, at, of, part, ...}, its `part`
text, card, photo, document, edit, pin, unpin or notice, is answered {"sent": id} (for an edit or a pin the
same id), {"busy": true} when it was not taken, or {"refused": code}. {route, lookup: key} is answered
{"sent": id} or {"unsent": true}. An id, like an event's, is a text of up to 128 letters, digits or ._:- .
The host need not tell a repeat from a first send.
"""

import base64
import contextlib
import fcntl
import hashlib
import html
import importlib.util
import itertools
import json
import os
import re
import socket
import sqlite3
import stat
import subprocess
import sys

PHASES = {"read": "read", "send": "request", "press": "request", "say": "request",
          "before": "before", "after": "after", "tick": "tick"}
INPUT = {"read": set(), "send": {"delivery"}, "press": {"reply_to", "option", "comment"}, "say": {"text", "reply_to"},
         "before": {"opening", "now"}, "after": {"opening", "now"}, "tick": {"opening", "now"}}
FRAME = {"vault", "place", "room", "lead", "phase", "source", "revision", "settings", "input"}
SCOPE = ("vault", "place", "room", "lead")
LAUNCH = ("ONEIRON_PROGRAM", "ONEIRON_DOOR", "ONEIRON_AS", "ONEIRON_KIT_PROFILE")
# What each op of a request must say, and may say, beside the five fields that match it to its turn.
MATCH = {"op", "turn", "binding", "target", "digest"}
MUST = {"answer": set(), "photo": set(), "document": set(), "paste": set(), "text": {"name"}, "edit": {"name"},
        "pin": {"name"}, "unpin": {"name"}, "digest": {"day", "exceptions"}, "list": set()}
MAY = {"answer": {"closing"}, "photo": {"closing"}, "document": {"closing"}, "paste": {"name"}}
WITH_FILES = ("answer", "photo", "document")
MANIFEST = {"binding", "room", "lead", "turn", "request", "digest", "files"}
PANEL = {"index", "count", "top", "height"}
PIN = {"artifact", "version", "hash", "bytes"}
CHUNKED = {"chunks", "whole_bytes", "whole_digest", "digest_alg"}
ENTRY = PIN | {"kind", "caption", "panel", "policy_revision"}
NOTICES = {
    "working": "Still working on it.",
    "wait": "Working on your earlier message. This one is kept and comes next.",
    "stopped": "Stopped. Your words are kept. Nothing more goes out until you resume.",
    "refused": "That message was not recorded. Send it again or open the app.",
    "recovery": "Your choice is not confirmed. Open the app to check this card.",
    "closed": "This card already has its answer. The later press changed nothing.",
    "unshown": "Something could not be shown here. Open the app to see it.",
}
BAND_CEILING = 2  # Sensitive: the relay read's own ceiling, asked again of a stored file
PHONE_TEXT = 4096  # the longest message the phone takes, as it counts
STRETCH = 4 * 1024 * 1024
FRAME_BYTES = 4 * 1024 * 1024
LINE_BYTES = 64 * 1024
DOOR_SECONDS = 120
HOST_SECONDS = 300
IDENTIFIER = re.compile(r"01[0-9a-f]{64}")
DIGEST = re.compile(r"[0-9a-f]{64}")
EVENT = re.compile(r"[A-Za-z0-9._:-]{1,128}")
NAME = re.compile(r"[A-Za-z0-9._-]{1,64}")
DAY = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
PANEL_NAME = re.compile(r"(.*)\.panel-[0-9]+(\.[^./]*)?", re.DOTALL)
SENT = ".sent"  # hidden, so preflight takes nothing from it again
CAPTION = ".caption"
WORST = ("done", "waiting", "refused", "unknown")
SCHEMA = (
    "CREATE TABLE IF NOT EXISTS items (key TEXT PRIMARY KEY, plan TEXT, request TEXT, most INTEGER,"
    " state TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS parts (item TEXT, at INTEGER, kind TEXT NOT NULL, state TEXT NOT NULL, sent TEXT,"
    " file TEXT, away TEXT, PRIMARY KEY (item, at))",
    "CREATE TABLE IF NOT EXISTS names (name TEXT PRIMARY KEY, sent TEXT NOT NULL, turn TEXT NOT NULL,"
    " digest TEXT NOT NULL, format TEXT NOT NULL, pinned INTEGER NOT NULL)",
    "CREATE TABLE IF NOT EXISTS events (seq INTEGER PRIMARY KEY, event TEXT UNIQUE, kind TEXT NOT NULL,"
    " digest TEXT NOT NULL, came TEXT, state TEXT NOT NULL, turns TEXT NOT NULL, word TEXT)",
    "CREATE TABLE IF NOT EXISTS facts (name TEXT PRIMARY KEY, value TEXT)",
)


class Stop(Exception):
    """This run goes no further here; what is open stays open for a later run."""

    def __init__(self, state, reason):
        super().__init__(reason)
        self.state, self.reason = state, reason


class Refuse(Exception):
    """One piece of work is refused for good; the run may go on with the next."""

    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


class Denied(Exception):
    """The vault's own refusal of one call, by its word."""

    def __init__(self, word):
        super().__init__(word)
        self.word = word


class Unanswered(Exception):
    """A call no readable answer came back for: it may or may not have landed."""


def require(ok, reason="invalid-request"):
    if not ok:
        raise Refuse(reason)


def unique(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("a field twice")
    return fields


def no_constant(word):
    raise ValueError(word)


def decode(data):
    try:
        return json.loads(data, object_pairs_hook=unique, parse_constant=no_constant)
    except RecursionError:
        raise ValueError("nested too deep") from None


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)


def same(left, right):
    # JSON equality with no conversion: 1, 1.0, true and "1" are four different values.
    return encode(left) == encode(right)


def digest(*fields):
    return hashlib.sha256(encode(list(fields)).encode()).hexdigest()


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def identifier(value):
    return isinstance(value, str) and IDENTIFIER.fullmatch(value) is not None


def text(value):
    return isinstance(value, str) and value.strip() != ""


def absolute(value):
    return isinstance(value, str) and os.path.isabs(value) and "\0" not in value


# The phone's form of the lead's Markdown: a small set of tags, everything else escaped.

INLINE = re.compile(
    r"\\(?P<plain>[\\`*_{}\[\]()#+.!~>|-])"
    r"|(?P<tick>`+)(?P<code>.+?)(?<!`)(?P=tick)(?!`)"
    r"|!?\[(?P<label>[^\[\]\n]+)\]\((?P<link>(?:https?://|mailto:)[^\s()<>\"]+)\)"
    r"|\*\*\*(?=[^\s*])(?P<both>.+?)(?<=[^\s*])\*\*\*"
    r"|\*\*(?=\S)(?P<bold>.+?)(?<=\S)\*\*"
    r"|(?<!\w)__(?=\S)(?P<strong>.+?)(?<=\S)__(?!\w)"
    r"|~~(?=\S)(?P<gone>.+?)(?<=\S)~~"
    r"|(?<![\w*])\*(?=[^\s*])(?P<star>[^*\n]+?)(?<=[^\s*])\*(?![\w*])"
    r"|(?<!\w)_(?=[^\s_])(?P<under>[^_\n]+?)(?<=[^\s_])_(?!\w)")
TAGS = {"bold": "b", "strong": "b", "gone": "s", "star": "i", "under": "i"}
FENCE = re.compile(r" {0,3}(`{3,}|~{3,})[^`]*")
HEADING = re.compile(r" {0,3}#{1,6}[ \t]+(.*?)[ \t]*#*[ \t]*")
BULLET = re.compile(r"([ \t]*)[-*+][ \t]+(.*)")
QUOTE = re.compile(r" {0,3}>[ \t]?(.*)")


def escaped(words):
    return html.escape(words, quote=False)


def inline(words):
    out, at = [], 0
    for found in INLINE.finditer(words):
        out.append(escaped(words[at:found.start()]))
        kind, at = found.lastgroup, found.end()
        if kind == "plain":
            out.append(escaped(found["plain"]))
        elif kind == "code":
            out.append(f"<code>{escaped(found['code'])}</code>")
        elif kind == "link":
            out.append(f'<a href="{html.escape(found["link"])}">{inline(found["label"])}</a>')
        elif kind == "both":
            out.append(f"<b><i>{inline(found['both'])}</i></b>")
        else:
            out.append(f"<{TAGS[kind]}>{inline(found[kind])}</{TAGS[kind]}>")
    return "".join(out) + escaped(words[at:])


def units(words):
    """The length the phone counts: UTF-16 units."""
    return len(words.encode("utf-16-le")) // 2


def reach(words, most):
    """How many characters of the words fit in `most` units, never half of one."""
    return len(words.encode("utf-16-le")[:2 * most].decode("utf-16-le", "ignore"))


def pieces(line, most):
    """A line in pieces the phone counts as at most `most` long, cut at a space where one stands."""
    while units(line) > most:
        room = reach(line, most)
        cut = line.rfind(" ", 1, room + 1)
        cut = cut if cut > 0 else room
        yield line[:cut]
        line = line[cut:].removeprefix(" ")
    yield line


def shown_lines(markdown, most):
    """Each line as (the block it stands in, what the phone shows of it, its length there)."""
    fence, block = None, 0
    for raw in markdown.expandtabs(4).split("\n"):
        opening = FENCE.fullmatch(raw)
        if fence is None and opening:
            fence, block = opening[1], block + 1
        elif fence is not None and raw.strip().startswith(fence) and not raw.strip().strip(fence[0]):
            fence = None
        elif fence is not None or raw.lstrip().startswith("|"):
            # A table keeps its columns the way code does.
            key = ("pre", block if fence else "table")
            yield from ((key, escaped(piece), units(piece)) for piece in pieces(raw, most))
        else:
            yield from (shown_line(piece) for piece in pieces(raw, most))


def shown_line(raw):
    heading, quote, bullet = HEADING.fullmatch(raw), QUOTE.fullmatch(raw), BULLET.fullmatch(raw)
    if heading and heading[1]:
        bold = re.sub(r"</?b>", "", inline(heading[1]))
        key, shown = ("line", 0), f"<b>{bold}</b>"
    elif quote:
        key, shown = ("blockquote", 0), inline(quote[1])
    elif bullet:
        key, shown = ("line", 0), f"{bullet[1]}\u2022 {inline(bullet[2])}"
    else:
        key, shown = ("line", 0), inline(raw)
    return key, shown, units(html.unescape(re.sub(r"<[^<>]*>", "", shown)))


def joined(lines):
    out = []
    for (tag, _), group in itertools.groupby(lines, key=lambda line: line[0]):
        body = "\n".join(shown for _, shown, _ in group)
        out.append(body if tag == "line" else f"<{tag}>{body}</{tag}>")
    return "\n".join(out).strip("\n")


def phone_texts(markdown, most):
    """The Markdown as phone texts of at most `most` each, cut between lines; blank ones left out."""
    texts, lines, size = [], [], 0
    for line in shown_lines(markdown, most):
        if lines and size + 1 + line[2] > most:
            texts.append(joined(lines))
            lines, size = [], 0
        size += line[2] + (1 if lines else 0)
        lines.append(line)
    texts.append(joined(lines))
    return [shown for shown in texts if text(re.sub(r"<[^<>]*>", "", shown))]


def exact_texts(words):
    """The words in texts the phone takes, which join to exactly the words again."""
    texts = []
    while units(words) > PHONE_TEXT:
        room = reach(words, PHONE_TEXT)
        cut = words.rfind("\n", 0, room) + 1 or room
        texts.append(words[:cut])
        words = words[cut:]
    return [*texts, words]


class Part:
    """One message of a reply. A file's bytes are read by its pin only when it is handed over."""

    def __init__(self, kind, fields, file=None, load=None):
        self.kind, self.fields, self.file, self.load = kind, {"part": kind, **fields}, file, load

    def message(self):
        if self.load is None:
            return self.fields
        data = self.load()
        self.file["sha256"] = sha256(data)
        return {**self.fields, "data": base64.b64encode(data).decode()}


def text_part(shown, form="html"):
    return Part("text", {"format": form, "text": shown})


def card_part(item):
    """A card as the lead filed it, with a text of the same words for a host that has no layout of its own."""
    rec = item["rec"]
    lines = [f"<b>{escaped(item['what'])}</b>"]
    for option in item["options"]:
        mark = " (recommended)" if rec and rec["option"] == option["id"] else ""
        lines.append(f"\u2022 <b>{escaped(option['id'])}</b>{mark}: {escaped(option['then'])}")
    if rec:
        lines.append(f"Why: {escaped(rec['why'])}")
    return Part("card", {"what": item["what"], "options": item["options"], "rec": rec, "format": "html",
                         "text": "\n".join(lines)})


class Door:
    """One seat's calls through the linked program, each answered to that seat, at that place, by this machine."""

    def __init__(self, folder, home, people):
        self.command = [os.environ["ONEIRON_PROGRAM"], "--as", folder, "call"]
        self.folder, self.home, self.people = folder, home, people

    def call(self, verb, place, args):
        reply = run_program([*self.command, verb, "--place", encode(place), "--args-stdin"], args)
        if "answer" not in reply:
            word = reply["data"].get("word") if isinstance(reply.get("data"), dict) else None
            if not text(word):
                raise Unanswered(verb)
            raise Denied(word)
        if reply["answer"] != "done":
            # A held act is nobody's here to approve: nothing was done.
            raise Denied("held")
        receipt = reply["receipt"]
        require(receipt["verb"] == verb and same(receipt["place"], place), "another-answer")
        require(receipt["machine"] == self.home["machine"], "another-answer")
        actor = receipt["actor"]
        # The Owner, the lead, the relay and the reader are four people: no folder answers as another of them.
        require(actor["kind"] == "Person", "another-seat")
        require(self.people.setdefault(actor["id"], self.folder) == self.folder, "another-seat")
        return reply["output"]


def run_program(command, args):
    try:
        ran = subprocess.run(command, input=encode(args).encode(), capture_output=True, timeout=DOOR_SECONDS,
                             env={"ONEIRON_DOOR": os.environ["ONEIRON_DOOR"]})
        reply = decode(ran.stdout)
    except (OSError, subprocess.SubprocessError, ValueError):
        raise Unanswered(command[-1]) from None
    if not isinstance(reply, dict):
        raise Unanswered(command[-1])
    return reply


class Reader:
    """The seat that proves what the lead asked for and pinned. It writes nothing."""

    def __init__(self, door, frame, transfer):
        self.door, self.transfer = door, transfer
        self.place, self.room, self.lead = frame["place"], frame["room"], frame["lead"]

    def call(self, verb, place, args, reason):
        try:
            return self.door.call(verb, place, args)
        except Denied:
            raise Refuse(reason) from None
        except Unanswered:
            raise Stop("waiting", "door-unanswered") from None

    def request(self, ref):
        """The lead's request as it stands at its pin: theirs alone, at exactly this place."""
        view = self.call("notes.brief.view", self.place, {"note": ref["note"]}, "request-unproved")
        note = view["note"]
        require(note["note"] == ref["note"] and note["kind"] == "observation", "request-unproved")
        require(note["status"] in ("Active", "Sealed"), "request-unproved")
        require(note["writer"] == note["editor"] == self.lead, "request-unproved")
        require(note["pin"] is not None and same(note["pin"], ref["pin"]), "request-moved")
        row = self.call("memory.read_row", self.place, note["key"], "request-unproved")["row"]
        require(same(row["place"], self.place), "request-unproved")
        try:
            asked = decode(view["text"])
        except ValueError:
            raise Refuse("request-invalid") from None
        return checked_request(asked)

    def prove(self, pin):
        """The stored version a pin names: the lead's own, exactly that one, and within the band."""
        require(isinstance(pin, dict) and PIN <= pin.keys() and type(pin["version"]) is int, "pin-forged")
        key = row_key(pin["artifact"])
        versions = self.call("artifacts.versions", self.transfer, {"artifact": key}, "pin-forged")
        found = [seen for seen in versions if seen["number"] == pin["version"] and not seen["archived"]]
        require(len(found) == 1, "pin-forged")
        stored = [found[0]["hash"], found[0]["bytes"], found[0]["writer"]]
        require(same(stored, [pin["hash"], pin["bytes"], self.lead]), "pin-forged")
        row = self.call("memory.read_row", self.transfer, key, "pin-forged")["row"]
        require(same(row["place"], self.transfer), "pin-forged")
        level = row["body"]["level"]
        require(row["readers"] is None and type(level) is int and level <= BAND_CEILING, "band-over")
        return found[0]

    def bytes(self, pin):
        """The pinned version's whole bytes, proved again and read back a stretch at a time."""
        self.prove(pin)
        data = bytearray()
        while True:
            args = {"artifact": row_key(pin["artifact"]), "version": pin["version"], "from": len(data),
                    "len": min(STRETCH, pin["bytes"] - len(data))}
            seen = self.call("artifacts.read", self.transfer, args, "pin-forged")
            whole = [seen["version"], seen["hash"], seen["total"]]
            require(same(whole, [pin["version"], pin["hash"], pin["bytes"]]), "pin-forged")
            data += bytes(seen["bytes"])
            if len(data) >= pin["bytes"] or not seen["bytes"]:
                require(len(data) == pin["bytes"], "pin-forged")
                return bytes(data)

    def fields(self, pin):
        """A pinned JSON file's fields."""
        try:
            fields = decode(self.bytes(pin))
        except ValueError:
            raise Refuse("manifest-invalid") from None
        require(isinstance(fields, dict), "manifest-invalid")
        return fields

    def files(self, delivery, asked, note, policy):
        """The file parts of preflight's manifest, each pin proved before the first part of the reply goes out."""
        manifest = self.fields(delivery)
        require(manifest.keys() == MANIFEST, "manifest-invalid")
        expected = {"binding": asked["binding"], "room": self.room, "lead": self.lead, "turn": asked["turn"],
                    "request": note, "digest": asked["digest"]}
        require(all(same(manifest[name], value) for name, value in expected.items()), "manifest-unmatched")
        entries = manifest["files"]
        require(isinstance(entries, list) and entries, "manifest-invalid")
        for entry in entries:
            check_entry(entry, policy)
            require(asked["op"] in ("answer", entry["kind"]), "not-a-" + asked["op"])
        check_panels([entry["panel"] for entry in entries])
        return [self.file(entry) for entry in entries]

    def file(self, entry):
        """One file part: its pin (and each chunk's) proved now, its bytes read when it is handed over."""
        seen = self.prove(entry)
        name, media, load = seen["name"], seen["media_type"], lambda: self.bytes(entry)
        if "chunks" in entry:
            index = self.fields(entry)
            require(index.keys() == CHUNKED | {"media_type"}, "manifest-invalid")
            require(all(same(index[key], entry[key]) for key in CHUNKED), "pin-forged")
            for chunk in entry["chunks"]:
                self.prove(chunk)
            name, media, load = name.removesuffix(".chunks.json"), index["media_type"], lambda: self.whole(entry)
        fields = {"pin": {key: entry[key] for key in sorted(PIN)}, "name": name, "media_type": media,
                  "caption": entry["caption"], "panel": entry["panel"]}
        content = entry.get("whole_digest") or encode(entry["hash"])
        file = {"name": name, "panel": entry["panel"], "content": content}
        return Part(entry["kind"], fields, file, load)

    def whole(self, entry):
        data = b"".join(self.bytes(chunk) for chunk in entry["chunks"])
        require(len(data) == entry["whole_bytes"] and sha256(data) == entry["whole_digest"], "pin-forged")
        return data


def row_key(artifact):
    if identifier(artifact):
        return {"table": "memory.entity", "key": list(bytes.fromhex(artifact))}
    require(isinstance(artifact, dict) and artifact.keys() == {"table", "key"}, "pin-forged")
    return artifact


def check_entry(entry, policy):
    require(isinstance(entry, dict) and entry.keys() in (ENTRY, ENTRY | CHUNKED), "manifest-invalid")
    require(entry["kind"] in ("photo", "document"), "manifest-invalid")
    require(isinstance(entry["caption"], str) and "\n" not in entry["caption"], "manifest-invalid")
    panel = entry["panel"]
    if panel is not None:
        require(entry["kind"] == "photo" and isinstance(panel, dict) and panel.keys() == PANEL, "manifest-invalid")
        require(all(type(value) is int and value >= 0 for value in panel.values()), "manifest-invalid")
        require(0 < panel["index"] <= panel["count"], "manifest-invalid")
    # Preflight's scan approved the file under one revision of the policy: only today's lets it out.
    require(policy is not None and same(entry["policy_revision"], policy), "policy-moved")
    if "chunks" in entry:
        require(entry["digest_alg"] == "sha256" and isinstance(entry["chunks"], list), "manifest-invalid")


def check_panels(panels):
    """A tall photo's panels stand together, top-down from the first to the last, as preflight cut them."""
    at = iter(panels)
    for panel in at:
        if panel is None:
            continue
        count, top = panel["count"], 0
        require(count <= len(panels), "panels-unordered")
        group = [panel, *itertools.islice(at, count - 1)]
        require(len(group) == count and None not in group, "panels-unordered")
        for index, each in enumerate(group, start=1):
            require([each["index"], each["count"], each["top"]] == [index, count, top], "panels-unordered")
            top += each["height"]


def checked_request(asked):
    op = asked.get("op") if isinstance(asked, dict) else None
    require(isinstance(op, str) and op in MUST, "request-invalid")
    need = MATCH | MUST[op]
    require(need <= asked.keys() <= need | MAY.get(op, set()), "request-invalid")
    if op == "list":
        require(asked["turn"] is None and asked["digest"] is None, "request-invalid")
    else:
        require(identifier(asked["turn"]), "request-invalid")
        require(isinstance(asked["digest"], str) and DIGEST.fullmatch(asked["digest"]), "request-invalid")
    if "name" in asked:
        require(isinstance(asked["name"], str) and NAME.fullmatch(asked["name"]), "request-invalid")
    if "closing" in asked:
        require(text(asked["closing"]) and "\n" not in asked["closing"], "request-invalid")
    if op == "digest":
        chosen = asked["exceptions"]
        require(isinstance(asked["day"], str) and DAY.fullmatch(asked["day"]), "request-invalid")
        require(isinstance(chosen, list) and all(map(identifier, chosen)), "request-invalid")
        require(len(set(chosen)) == len(chosen), "request-invalid")
    return asked


class Journal:
    """This route's own record on this host. Every change is on disk before the next step is taken."""

    def __init__(self, folder, scope):
        os.makedirs(folder, mode=0o700, exist_ok=True)
        info = os.stat(folder)
        require(info.st_uid == os.getuid() and not info.st_mode & 0o077, "journal-not-private")
        base = os.path.join(folder, "reply-" + digest(*scope)[:32])
        self.db = sqlite3.connect(base + ".sqlite3", isolation_level=None, timeout=DOOR_SECONDS)
        self.db.row_factory = sqlite3.Row
        self.db.execute("PRAGMA synchronous = EXTRA")
        for table in SCHEMA:
            self.db.execute(table)
        self.lock = os.open(base + ".lock", os.O_RDWR | os.O_CREAT | os.O_CLOEXEC, 0o600)

    def alone(self):
        """One run at a time from here on; a later one waits. The lock goes with the process."""
        fcntl.flock(self.lock, fcntl.LOCK_EX)

    @contextlib.contextmanager
    def together(self):
        self.db.execute("BEGIN IMMEDIATE")
        try:
            yield
        except BaseException:
            self.db.execute("ROLLBACK")
            raise
        self.db.execute("COMMIT")

    def put(self, query, *values):
        self.db.execute(query, values)

    def rows(self, query, *values):
        return self.db.execute(query, values).fetchall()

    def row(self, query, *values):
        return self.db.execute(query, values).fetchone()

    def fact(self, name):
        found = self.row("SELECT value FROM facts WHERE name=?", name)
        return found and decode(found["value"])

    def keep(self, name, value):
        self.put("INSERT OR REPLACE INTO facts VALUES (?,?)", name, encode(value))

    # A reply: its one intent, its parts' attempts, its one end.

    def item(self, key):
        return self.row("SELECT * FROM items WHERE key=?", key)

    def begin(self, key, parts, request, most):
        """The intent. A reply taken up again must be the very one that was begun."""
        plan = digest(*[part.fields for part in parts])
        self.put("INSERT OR IGNORE INTO items VALUES (?,?,?,?,'open')", key, plan, request and encode(request), most)
        self.put("UPDATE items SET plan=? WHERE key=? AND plan IS NULL", plan, key)
        require(self.item(key)["plan"] == plan, "plan-moved")

    def notice(self, kind, cause):
        """One notice for one cause, however often the cause is met. It goes out with the next chance."""
        self.put("INSERT OR IGNORE INTO items VALUES (?,NULL,NULL,NULL,'open')", f"notice:{kind}:{cause}")

    def part(self, key, at):
        return self.row("SELECT * FROM parts WHERE item=? AND at=?", key, at)

    def intend(self, key, at, part):
        self.put("INSERT INTO parts (item,at,kind,state,file) VALUES (?,?,?,'intent',?)",
                 key, at, part.kind, part.file and encode(part.file))

    def withdraw(self, key, at):
        self.put("DELETE FROM parts WHERE item=? AND at=? AND state='intent'", key, at)

    def confirm(self, key, at, sent):
        self.put("UPDATE parts SET state='sent', sent=? WHERE item=? AND at=?", sent, key, at)

    def end(self, key, state, named=None):
        with self.together():
            self.put("UPDATE items SET state=? WHERE key=?", state, key)
            if named and state == "done":
                sent = self.part(key, 0)["sent"]
                self.put("INSERT OR REPLACE INTO names VALUES (?,?,?,?,?,?)", named["name"], sent, named["turn"],
                         named["digest"], named["format"], named["pinned"])

    def named(self, name):
        return self.row("SELECT * FROM names WHERE name=?", name)

    def unresolved(self):
        """The content of each file the phone may or may not have, and nobody can say."""
        rows = self.rows("SELECT file FROM parts WHERE state='intent' AND file IS NOT NULL")
        return {decode(row["file"])["content"] for row in rows}

    def ref(self, key):
        """What one reply came to: each part the phone confirmed, and each file that left the outbox."""
        parts = self.rows("SELECT sent, away FROM parts WHERE item=? AND state='sent' ORDER BY at", key)
        moved = list(dict.fromkeys(part["away"] for part in parts if part["away"]))
        return {"item": key, "state": self.item(key)["state"], "sent": [part["sent"] for part in parts],
                "moved": moved}

    def shown(self, sent):
        """The turn a phone message shows now and whether it is a card; nothing for a notice or an unknown message."""
        found = self.row("SELECT item, kind FROM parts WHERE sent=? AND kind NOT IN ('pin','unpin','notice')"
                         " ORDER BY rowid DESC", sent)
        return (found["item"], found["kind"] == "card") if found else (None, False)

    # His events, in the order they came.

    def arrive(self, kind, event, came):
        """On disk before the lock is waited for, so the order is that of arrival. The same event is one event."""
        self.put("INSERT OR IGNORE INTO events (event,kind,digest,came,state,turns) VALUES (?,?,?,?,'open','[]')",
                 event, kind, digest(kind, came), encode(came))
        require(self.event(event)["digest"] == digest(kind, came), "event-conflict")

    def event(self, name):
        return self.row("SELECT * FROM events WHERE event=?", name)

    def filed(self, name, turns, word, notice):
        """The event's one end. His words are the vault's from here on; this record lets go of them."""
        with self.together():
            self.put("UPDATE events SET state=?, came=NULL, turns=?, word=? WHERE event=?",
                     "refused" if word else "done", encode(turns), word, name)
            if notice:
                self.notice(notice, name)

    # What the run before knew of the lead's turn and of a pause.

    def busy(self, opening, now):
        """Keeps the turn the lead is on, from when it was first seen; returns since when."""
        kept = self.fact("busy")
        if kept is None or kept["opening"] != opening:
            kept = {"opening": opening, "since": now}
            self.keep("busy", kept)
        return kept["since"]

    def paused(self, now):
        """One `stopped` notice each time the room is found paused after it was not."""
        kept = self.fact("paused") or {"now": False, "times": 0}
        if kept["now"] != now:
            times = kept["times"] + now
            with self.together():
                self.keep("paused", {"now": now, "times": times})
                if now:
                    self.notice("stopped", times)


class Host:
    """The relay host's private socket: one line out, one line back, a connection each."""

    def __init__(self, path, route):
        self.path, self.route = path, route

    def ask(self, message):
        """The answer; None when the message may have been taken and no answer reads; Stop when it was not taken."""
        line = json.dumps({"route": self.route, **message}, ensure_ascii=True, allow_nan=False).encode() + b"\n"
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as pipe:
            pipe.settimeout(HOST_SECONDS)
            try:
                pipe.connect(self.path)
            except OSError:
                raise Stop("waiting", "relay-away") from None
            try:
                pipe.sendall(line)
                with pipe.makefile("rb") as back:
                    answer = decode(back.readline(LINE_BYTES))
            except (OSError, ValueError):
                return None
        return answer if isinstance(answer, dict) else None


class Outbox:
    """The lead's outbox on this host, when the launch gives it. A file leaves it only as the one that was sent."""

    def __init__(self, root, journal, panel_px):
        self.root, self.journal, self.panel_px = root, journal, panel_px

    def sweep(self):
        """Moves each file whose every part the phone confirmed. One that is another file now is left as it is."""
        waiting = {}
        for row in self.journal.rows("SELECT * FROM parts WHERE state='sent' AND file IS NOT NULL AND away IS NULL"
                                     " ORDER BY item, at"):
            file = decode(row["file"])
            waiting.setdefault((row["item"], source_name(file)), []).append(file)
        for (item, name), files in waiting.items():
            if len(files) == (files[0]["panel"] or {"count": 1})["count"]:
                away = self.move(name, files)
                with self.journal.together():
                    for file in files:
                        self.journal.put("UPDATE parts SET away=? WHERE item=? AND file=?", away, item, encode(file))

    def move(self, name, files):
        """Where the file went; "" when it is gone or another one now; None when a later run may still move it."""
        try:
            folders = [os.open(self.root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)]
        except OSError:
            return None
        try:
            *inner, last = name.split("/")
            require(all(step not in ("", ".", "..") for step in [*inner, last]), "outbox-name")
            for step in inner:
                folders.append(os.open(step, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=folders[-1]))
            return self.move_in(folders[-1], last, files)
        except (FileNotFoundError, NotADirectoryError, Refuse):
            return ""
        except OSError:
            return None
        finally:
            for folder in folders:
                os.close(folder)

    def move_in(self, folder, name, files):
        handle = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=folder)
        with os.fdopen(handle, "rb") as stream:
            info = os.fstat(handle)
            require(stat.S_ISREG(info.st_mode), "outbox-name")
            data = stream.read()
        require(self.is_what_was_sent(data, files), "outbox-changed")
        with contextlib.suppress(FileExistsError):
            os.mkdir(SENT, 0o700, dir_fd=folder)
        sent = os.open(SENT, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=folder)
        try:
            now = os.stat(name, dir_fd=folder, follow_symlinks=False)
            require((now.st_dev, now.st_ino) == (info.st_dev, info.st_ino), "outbox-changed")
            stem, extension = os.path.splitext(name)
            kept = f"{stem}-{sha256(data)[:12]}{extension}" if name in os.listdir(sent) else name
            os.rename(name, kept, src_dir_fd=folder, dst_dir_fd=sent)
            with contextlib.suppress(FileNotFoundError):
                # The caption of this file alone; another file never finds it later.
                os.rename(name + CAPTION, kept + CAPTION, src_dir_fd=folder, dst_dir_fd=sent)
            os.fsync(sent)
            os.fsync(folder)
            return f"{SENT}/{kept}"
        finally:
            os.close(sent)

    def is_what_was_sent(self, data, files):
        if files[0]["panel"] is None:
            return files[0]["sha256"] == sha256(data)
        # Preflight cuts a photo the same way every time: the same panels again mean the same photo.
        preflight = beside("outbox")
        chunks = preflight.png_chunks(data) if data.startswith(preflight.PNG) else None
        cut = preflight.png_panels(chunks, self.panel_px or preflight.PANEL_DEFAULT_PX) if chunks else None
        return [sha256(panel) for _, _, panel in cut or []] == [file["sha256"] for file in files]


def source_name(file):
    """The outbox file a stored name came from: a panel's name says which photo it was cut from."""
    cut = PANEL_NAME.fullmatch(file["name"]) if file["panel"] else None
    return cut[1] + (cut[2] or "") if cut else file["name"]


def beside(slug):
    """Another client of this kit, read for its functions alone."""
    path = os.path.join(os.path.dirname(os.path.realpath(__file__)), slug + ".py")
    spec = importlib.util.spec_from_file_location("kit_" + slug, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def profile_of(path):
    try:
        with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as file:
            mode = os.fstat(file.fileno()).st_mode
            require(stat.S_ISREG(mode) and not mode & 0o222, "invalid-launch")
            profile = decode(file.read())
    except (OSError, ValueError):
        raise Refuse("invalid-launch") from None
    needed = {"source", "binding", "route", "reader", "transfer_place", "relay_host", "journal"}
    allowed = needed | {"outbox_root", "rows"}
    require(isinstance(profile, dict) and needed <= profile.keys() <= allowed, "invalid-launch")
    require(isinstance(profile["source"], dict) and profile["source"].keys() == set(SCOPE), "invalid-launch")
    require(identifier(profile["binding"]) and text(profile["route"]), "invalid-launch")
    require(isinstance(profile["transfer_place"], dict), "invalid-launch")
    require(all(map(absolute, (profile["reader"], profile["relay_host"], profile["journal"]))), "invalid-launch")
    require(absolute(profile.get("outbox_root", "/")), "invalid-launch")
    # The seat that proves a request is never the one that carries it.
    require(os.path.realpath(profile["reader"]) != os.path.realpath(os.environ["ONEIRON_AS"]), "another-seat")
    return profile


def check_frame(op, frame, profile):
    require(isinstance(frame, dict) and frame.keys() == FRAME and frame["phase"] == PHASES[op])
    require(same({name: frame[name] for name in SCOPE}, profile["source"]), "another-scope")
    given, source = frame["input"], frame["source"]
    require(isinstance(given, dict) and given.keys() == INPUT[op])
    require(isinstance(frame["settings"], dict) and isinstance(frame["settings"].get("phone", {}), dict))
    if op in ("press", "say"):
        require(isinstance(source, str) and EVENT.fullmatch(source))
        require(type(frame["revision"]) is int and frame["revision"] >= 0)
        about = given["reply_to"]
        require(isinstance(about, str) and EVENT.fullmatch(about) or op == "say" and about is None)
        require(text(given["text"]) if op == "say" else text(given["option"]))
        require(op == "say" or given["comment"] is None or text(given["comment"]))
    elif op == "send":
        require(identifier(source) and frame["revision"] is not None)
    else:
        require(source == profile["binding"], "another-binding")
    if "now" in given:
        require(type(given["now"]) is int and given["now"] >= 0)
        require(identifier(given["opening"]) or op == "tick" and given["opening"] is None)


class Client:
    """One run of one op, from the frame to what each piece of its work came to."""

    def __init__(self, op, frame, profile):
        self.op, self.frame, self.given, self.route = op, frame, frame["input"], profile["route"]
        self.phone = frame["settings"].get("phone", {})
        self.binding, self.rows = profile["binding"], profile.get("rows")
        self.state, self.reason, self.refs = "done", "ok", []
        self.relay = self.reader = self.halt = None
        self.settled = False
        self.journal = Journal(profile["journal"], [*(frame[name] for name in SCOPE), self.route])
        self.host = Host(profile["relay_host"], self.route)
        root = profile.get("outbox_root")
        self.outbox = root and Outbox(root, self.journal, self.phone.get("panel_px"))
        self.seats = os.environ["ONEIRON_AS"], profile["reader"]
        self.transfer = profile["transfer_place"]

    def run(self):
        if self.op in ("press", "say"):
            came = {"at": self.frame["revision"], "reply_to": self.given["reply_to"],
                    "option": self.given.get("option"), "text": self.given.get("comment", self.given.get("text"))}
            self.journal.arrive(self.op, self.frame["source"], came)
        self.journal.alone()
        try:
            self.launch()
        except Stop as stop:
            self.outcome(stop.state, stop.reason)
            if self.op == "press":
                self.journal.notice("recovery", self.frame["source"])
        else:
            for step in self.steps():
                self.attempt(step)
        if self.op != "read":
            self.attempt(self.flush)
        if self.outbox:
            self.outbox.sweep()
        if self.op in ("press", "say") and not self.refs:
            self.refs.append(self.event_ref(self.frame["source"]))
        refs = [self.journal.ref(ref) if isinstance(ref, str) else ref for ref in self.refs]
        return {"state": self.state, "refs": refs, "reason": self.reason}

    def steps(self):
        out = [self.resume, self.mail, self.inward]
        if self.op == "tick":
            return [self.working, self.inward] if self.given["opening"] else [self.idle, *out]
        return {"read": [self.look], "send": [self.resume, self.send], "press": [self.inward], "say": [self.inward],
                "before": [self.before, self.inward], "after": [self.after, *out]}[self.op]

    def launch(self):
        """The vault this scope is in, and the two seats' doors."""
        try:
            home = run_program([os.environ["ONEIRON_PROGRAM"], "status"], {})
        except Unanswered:
            raise Stop("waiting", "door-unanswered") from None
        require(home["vault"] == self.frame["vault"], "another-vault")
        people = {self.frame["lead"]: "the lead", home["first_person"]: "the Owner"}
        self.relay = Door(self.seats[0], home, people)
        self.reader = Reader(Door(self.seats[1], home, people), self.frame, self.transfer)

    def attempt(self, step):
        """One step; what stops it does not stop the ones after it."""
        try:
            step()
        except Stop as stop:
            self.outcome(stop.state, stop.reason)
        except Refuse as refusal:
            self.outcome("refused", refusal.reason)

    def outcome(self, state, reason):
        if WORST.index(state) > WORST.index(self.state):
            self.state, self.reason = state, reason

    def setting(self, name, unset):
        """The number the settings give `name`; `unset` when they do not name it."""
        if name not in self.phone:
            return unset
        value = self.phone[name]
        require(type(value) is int and value > 0, "settings-invalid")
        return value

    # The relay seat's reading.

    def call(self, verb, args):
        args = {"binding": self.binding, "room": self.frame["room"], **args}
        return self.relay.call(verb, self.frame["place"], args)

    def page(self, after, page):
        """One page of what the phone may be shown now. A pause or a grant taken back stops the step here."""
        try:
            seen = self.call("talk.relay.read", {"after": after, "page": page, "rows": self.rows})
        except Denied:
            raise Stop("refused", "revoked") from None
        except Unanswered:
            raise Stop("waiting", "door-unanswered") from None
        self.journal.paused(seen.get("line") is not None)
        if seen.get("line") is not None:
            raise Stop("waiting", "paused")
        return seen

    def pages(self):
        """Every turn past the mark, or still asking, with the place of the page that shows it; then the new mark."""
        after, page = self.journal.fact("mark:" + self.binding), None
        while True:
            seen = self.page(after, page)
            for item in seen["items"]:
                yield item, (after, page)
            if seen["next"] is None:
                self.mark = seen["mark"]
                return
            page = seen["next"]

    # Out.

    def look(self):
        """The turns the phone may be shown and what became of each. Sends nothing."""
        for item, _ in self.pages():
            kept = self.journal.item(item["turn"])
            self.refs.append({"item": item["turn"], "state": kept["state"] if kept else "new"})

    def mail(self):
        """Every turn no request has taken goes out in the lead's order, as an ordinary reply or a card."""
        if self.journal.fact("busy"):
            return
        ended = True
        for item, where in self.pages():
            kept = self.journal.item(item["turn"])
            if kept and kept["request"]:
                ended = ended and kept["state"] != "open"
            elif kept is None or kept["state"] == "open":
                self.reply(item, where)
        if ended:
            # Every turn up to here has its end: the next run starts after them.
            self.journal.keep("mark:" + self.binding, self.mark)

    def reply(self, item, where):
        most = self.most(item["turn"])
        parts = [card_part(item)] if item["kind"] == "Choice" else texts(item["text"], most)
        try:
            self.deliver(item["turn"], parts, self.fence(item, where), most=most)
        except Refuse as refusal:
            # Only this reply ends here. He hears of it, unless he has answered it or the lead took it back.
            if refusal.reason != "turn-gone":
                self.journal.notice("unshown", item["turn"])
            self.outcome("refused", refusal.reason)

    def most(self, key):
        """Where a reply's texts are cut: as when it was begun, else as the settings say now, else as the phone does."""
        kept = self.journal.item(key)
        return kept["most"] if kept else min(self.setting("short_reply_chars", PHONE_TEXT), PHONE_TEXT)

    def fence(self, item, where, ref=None, asked=None):
        """Asked again before each part: the request stands as it was, and the page still shows this very turn."""
        def check():
            if ref:
                require(same(self.reader.request(ref), asked), "request-moved")
            require(any(same(seen, item) for seen in self.page(*where)["items"]), "turn-gone")
        return check

    def deliver(self, key, parts, fence, ref=None, named=None, most=None):
        """Hands each part to the relay host once; a part the phone already has is passed over."""
        self.settle()
        self.refs.append(key)
        try:
            self.journal.begin(key, parts, ref, most)
            for at, part in enumerate(parts):
                if self.journal.part(key, at) is None:
                    self.hand(key, at, len(parts), part, fence)
        except Refuse:
            self.journal.end(key, "refused")
            raise
        self.journal.end(key, "done", named)

    def hand(self, key, at, of, part, fence):
        message = {"key": f"{key}#{at}", "at": at, "of": of, **part.message()}
        fence()
        self.journal.intend(key, at, part)
        try:
            answer = self.host.ask(message)
        except Stop as stop:
            self.journal.withdraw(key, at)
            self.stop_sending(stop)
        sent = sent_id(answer)
        if sent and part.fields.get("sent") in (None, sent):
            self.journal.confirm(key, at, sent)
        elif same(answer, {"busy": True}):
            self.journal.withdraw(key, at)
            self.stop_sending(Stop("waiting", "relay-busy"))
        elif isinstance(answer, dict) and answer.keys() == {"refused"}:
            self.journal.withdraw(key, at)
            raise Refuse("relay-refused")
        else:
            self.stop_sending(Stop("unknown", "outcome-lost"))

    def stop_sending(self, stop):
        """The relay host is away, busy or silent: this run gives it nothing more."""
        self.halt = stop
        raise stop

    def settle(self):
        """Asks the relay host after each part whose outcome was lost, once. Its answer decides, not a second send."""
        if self.halt:
            raise self.halt
        if self.settled:
            return
        lost = self.journal.rows("SELECT item, at FROM parts JOIN items ON key=item WHERE parts.state='intent'"
                                 " AND items.state='open' ORDER BY parts.rowid")
        for key, at in lost:
            try:
                answer = self.host.ask({"lookup": f"{key}#{at}"})
            except Stop as stop:
                self.stop_sending(stop)
            if sent_id(answer):
                self.journal.confirm(key, at, sent_id(answer))
            elif same(answer, {"unsent": True}):
                self.journal.withdraw(key, at)
            else:
                self.journal.end(key, "unknown")
                self.refs.append(key)
                self.outcome("unknown", "unresolved")
        self.settled = True

    # What the lead asks for by a request.

    def send(self):
        delivery = self.given["delivery"]
        self.request({"note": self.frame["source"], "pin": self.frame["revision"], "delivery": delivery})

    def resume(self):
        """Takes up again each request a pause or an absent host left open; one that no longer holds ends here."""
        self.settle()
        left = self.journal.rows("SELECT * FROM items WHERE state='open' AND request IS NOT NULL ORDER BY rowid")
        for kept in left:
            try:
                self.request(decode(kept["request"]))
            except Refuse as refusal:
                self.journal.end(kept["key"], "refused")
                self.outcome("refused", refusal.reason)

    def request(self, ref):
        asked = self.reader.request(ref)
        op, turn = asked["op"], asked["turn"]
        require(asked["binding"] == self.binding and asked["target"] == self.route, "request-unmatched")
        if op == "list":
            return self.list()
        key = f"{op}:{ref['note']}:{digest(ref['pin'])}" if op in ("pin", "unpin") else turn
        kept = self.journal.item(key)
        if kept:
            # One turn has one reply: a second request for it changes nothing.
            require(kept["request"] == encode(ref), "already-answered")
        if kept and kept["state"] != "open":
            self.refs.append(key)
            return self.outcome(kept["state"], "unresolved" if kept["state"] == "unknown" else "ended")
        if key != turn:
            return self.pin(key, ref, asked)
        for item, where in self.pages():
            if item["turn"] == turn:
                return self.answer(ref, asked, item, where)
        raise Refuse("turn-not-eligible")

    def answer(self, ref, asked, item, where):
        """The parts one request makes of its turn, all of them settled before the first goes out."""
        op, turn, delivery = asked["op"], asked["turn"], ref["delivery"]
        require(item["kind"] != "Choice", "a-card")
        words = item["text"]
        require(sha256(words.encode()) == asked["digest"], "request-unmatched")
        require(op in WITH_FILES if delivery is not None else op not in ("photo", "document"), "delivery-unmatched")
        most, name, named = self.most(turn), asked.get("name"), None
        if op == "digest":
            chosen = [line for line in words.split("\n") if line.strip()]
            require(len(chosen) <= len(asked["exceptions"]), "not-a-digest")
            # No request can say this name, so no other message takes the day's place.
            name = "digest:" + asked["day"]
        shown = self.journal.named(name) if name else None
        if op in WITH_FILES:
            parts = self.with_files(asked, ref, words, most)
        elif op == "edit" or op == "digest" and shown:
            require(shown, "name-unknown")
            parts = exact_parts(words) if shown["format"] == "plain" else texts(words, PHONE_TEXT)
            require(len(parts) == 1, "too-long")
            parts = [Part("edit", {**parts[0].fields, "part": "edit", "sent": shown["sent"]})]
        else:
            parts = exact_parts(words) if op == "paste" else texts(words, PHONE_TEXT)
            require(not name or len(parts) == 1, "too-long")
        if name:
            named = {"name": name, "turn": turn, "digest": asked["digest"], "format": parts[0].fields["format"],
                     "pinned": shown["pinned"] if shown and parts[0].kind == "edit" else 0}
        self.deliver(turn, parts, self.fence(item, where, ref, asked), ref, named, most)

    def with_files(self, asked, ref, words, most):
        """The answer, then the pinned files in preflight's order, then the turn's own last line."""
        closing = asked.get("closing")
        if closing:
            words, _, last = words.rstrip().rpartition("\n")
            require(last.strip() == closing.strip() and text(words), "closing-unmatched")
        files = []
        if ref["delivery"] is not None:
            files = self.reader.files(ref["delivery"], asked, ref["note"], self.phone.get("policy_revision"))
        if asked["op"] == "answer":
            # The outbox still holds a file nobody can vouch for: a batch that sweeps it up again must not send it.
            begun = self.journal.item(asked["turn"])
            require(begun or self.journal.unresolved().isdisjoint(part.file["content"] for part in files),
                    "file-unresolved")
        return [*texts(words, most), *files, *(texts(closing, most) if closing else [])]

    def pin(self, key, ref, asked):
        """Pins or unpins a named message, only while it still shows the turn the request names."""
        def check():
            require(same(self.reader.request(ref), asked), "request-moved")
            self.page(self.journal.fact("mark:" + self.binding), None)
        shown = self.journal.named(asked["name"])
        require(shown and [shown["turn"], shown["digest"]] == [asked["turn"], asked["digest"]], "name-unmatched")
        named = {**dict(shown), "pinned": int(asked["op"] == "pin")}
        self.deliver(key, [Part(asked["op"], {"sent": shown["sent"]})], check, ref, named)

    def list(self):
        for shown in self.journal.rows("SELECT * FROM names ORDER BY rowid"):
            self.refs.append({"name": shown["name"], "sent": shown["sent"], "turn": shown["turn"],
                              "pinned": bool(shown["pinned"])})
        lost = self.journal.rows("SELECT key FROM items WHERE state='unknown' ORDER BY rowid")
        self.refs.extend(row["key"] for row in lost)

    # The lead's turn, as the clock tells it.

    def before(self):
        self.journal.busy(self.given["opening"], self.given["now"])

    def after(self):
        kept = self.journal.fact("busy")
        if kept and kept["opening"] != self.given["opening"]:
            # A later turn is already open: its own end lets the queue go.
            raise Stop("waiting", "another-turn")
        self.journal.keep("busy", None)

    def idle(self):
        self.journal.keep("busy", None)

    def working(self):
        """He hears once that a long turn is still going: at the first ask when no wait is named."""
        since = self.journal.busy(self.given["opening"], self.given["now"])
        if self.given["now"] - since >= self.setting("working_min", 0) * 60_000:
            self.page(self.journal.fact("mark:" + self.binding), None)
            self.journal.notice("working", self.given["opening"])

    # In.

    def inward(self):
        """Files what he pressed and said in the order it came. While the lead is on a turn, his words wait."""
        busy = self.journal.fact("busy")
        for event in self.journal.rows("SELECT * FROM events WHERE state='open' ORDER BY seq"):
            own = event["event"] == self.frame["source"] or self.op not in ("press", "say")
            if busy and event["kind"] == "say":
                self.journal.notice("wait", busy["opening"])
                if own:
                    self.outcome("waiting", "queued")
                continue
            self.file(event)
            if own:
                self.refs.append(self.event_ref(event["event"]))
        self.shown_pause()

    def shown_pause(self):
        """He hears once that things are stopped, while his words go on being kept."""
        with contextlib.suppress(Stop):
            self.page(self.journal.fact("mark:" + self.binding), None)

    def event_ref(self, name):
        kept = self.journal.event(name)
        if kept["state"] != "open":
            self.outcome(kept["state"], kept["word"] or "ok")
        return {"item": name, "state": kept["state"], "turns": decode(kept["turns"])}

    def file(self, event):
        """One event's end: the press, then its comment under say; or his words, tied to what he replied to."""
        came, name, turns = decode(event["came"]), event["event"], []
        about, card = self.journal.shown(came["reply_to"])
        word = notice = None
        source = name if came["reply_to"] is None else f"{name}>{about or 'sent:' + came['reply_to']}"
        if event["kind"] == "press":
            source = source.replace(">", "+comment>", 1)
            try:
                pressed = {"ask": about, "option": came["option"]}
                word = self.carry("talk.relay.press", name, came["at"], pressed, turns) if card else "not-a-card"
            except Stop:
                self.journal.notice("recovery", name)
                raise
            notice = word and ("closed" if word == "relay.closed" else "recovery")
        if came["text"] is not None:
            unsaid = self.carry("talk.relay.say", source, came["at"], {"text": came["text"]}, turns)
            word, notice = word or unsaid, notice or unsaid and "refused"
        self.journal.filed(name, turns, word, notice)

    def carry(self, verb, source, at, what, turns):
        """One call under one source id, which the vault files once however often it is asked. Returns its refusal."""
        args = {"source": {"route": self.route, "id": source, "at": at}, **what}
        for again in (True, False):
            try:
                turns.append(self.call(verb, args)["turn"])
                return None
            except Unanswered:
                if not again:
                    raise Stop("waiting", "door-unanswered") from None
            except Denied as denied:
                # Taken back altogether, or only this one call? His words wait for a grant; a bad call ends.
                self.allowed()
                return denied.word

    # Notices.

    def allowed(self):
        """A pause or a silent door does not stop a notice, whose words come from here; a grant taken back does."""
        if self.relay is None:
            return
        try:
            self.page(self.journal.fact("mark:" + self.binding), None)
        except Stop as stop:
            if stop.reason == "revoked":
                raise

    def flush(self):
        """Every notice still owed goes out, each a message of its own and no part of what the work came to."""
        owed = self.journal.rows("SELECT key FROM items WHERE state='open' AND key LIKE 'notice:%' ORDER BY rowid")
        if owed:
            self.settle()
        refs = list(self.refs)
        try:
            for (key,) in owed:
                kind = key.split(":")[1]
                self.deliver(key, [Part("notice", {"notice": kind, "text": NOTICES[kind]})], self.allowed)
        except Stop as stop:
            if stop.reason == "revoked":
                self.journal.put("UPDATE items SET state='refused' WHERE state='open' AND key LIKE 'notice:%'")
            raise
        finally:
            self.refs = refs


def texts(markdown, most):
    return [text_part(shown) for shown in phone_texts(markdown, most)]


def exact_parts(words):
    return [text_part(piece, "plain") for piece in exact_texts(words)]


def sent_id(answer):
    """The phone's id of a message, when the relay host answers with one."""
    if isinstance(answer, dict) and answer.keys() == {"sent"}:
        sent = answer["sent"]
        if isinstance(sent, str) and EVENT.fullmatch(sent):
            return sent
    return None


def answer_to(args):
    try:
        require(len(args) == 1 and args[0] in PHASES)
        require(all(absolute(os.environ.get(name)) for name in LAUNCH), "invalid-launch")
        profile = profile_of(os.environ["ONEIRON_KIT_PROFILE"])
        data = sys.stdin.buffer.read(FRAME_BYTES + 1)
        require(len(data) <= FRAME_BYTES)
        frame = decode(data)
        check_frame(args[0], frame, profile)
    except Refuse as refusal:
        return {"state": "refused", "refs": [], "reason": refusal.reason}
    except (OSError, ValueError, KeyError, TypeError):
        return {"state": "refused", "refs": [], "reason": "invalid-request"}
    try:
        return Client(args[0], frame, profile).run()
    except Refuse as refusal:
        return {"state": "refused", "refs": [], "reason": refusal.reason}
    except Exception:
        # Nothing here says what came of the last step, and nothing of the fault is quoted: the journal knows.
        return {"state": "unknown", "refs": [], "reason": "client-fault"}


if __name__ == "__main__":
    sys.stderr = open(os.devnull, "w")
    print(encode(answer_to(sys.argv[1:])))
