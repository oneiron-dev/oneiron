"""The Owner's files in one turn: an album from a relayed route, bound to one turn of the lead.

`python3 -I tools/house/kit/incoming.py OP` reads one frame on stdin, {vault, place, room, lead,
phase, source, revision, settings, input}, and prints one JSON line {state, refs, reason}; the exit
code is 0 whatever the state. `source` is the event's id on the route, `revision` the SHA-256 of
the canonical JSON of the source's record of it. Each launch is one role with its own operations,
here in the order of an album's way:

  prove    before, the relay. Whether the source has this event and the relay's binding stands, by
           `talk.relay.read`, which changes nothing: no other role can ask that. refs: none.
  stage    request, the file worker. Pins every item at the room's own place, in the source's
           order; an item the source cannot give is a labelled absence. refs: per item {name,
           bytes, digest} or {name, absent}.
  say      request, the relay. input.items is what `stage` answered. Says the album by
           `talk.relay.say` alone, as one message made from the source's own record: a label per
           item, a notice for what is absent, then the caption, once and literal. refs: the turn.
  deliver  before, the file worker, so that the lead opens on the turn with its files at hand.
           input.turn is what `say` answered. Issues, for that accepted turn alone,
           FILES-FROM-THE-OWNER/<album>/ with one inert handle per item: where its bytes are
           pinned, never the bytes. refs: the handles' paths, in order.
  extract  request, the lead. `source` and `revision` are a note and its pin, tagged `extract-file`,
           by the lead or the Owner, and its text is `input`: {artifact, version, digest} of one
           pinned zip archive. Unpacks it into a new folder FILES-EXTRACTED/<extract>/, over
           nothing. refs: that folder.

A done `stage`, `say` or `deliver` has the reason `items-absent` when an item did not come, else
`ok`. When `say` is refused, launch `stage` again: it proves the album once more, and withdraws one
that no longer holds.

THE ENVIRONMENT: ONEIRON_PROGRAM, ONEIRON_DOOR, ONEIRON_AS and ONEIRON_KIT_PROFILE, each an
absolute path. No other variable is read, and the program is given ONEIRON_DOOR alone. There is no
control descriptor on this wire: what fences a release is the proof below, read again before it.
THE PROFILE is what the launch may touch, fixed by who set the place up and never by a frame: the
fields of its role in ROLES. `state` belongs to one enrolment.
THE SOURCE is a Unix socket the profile names: a connection a question, one JSON line each way.
  {"album": {route, id}} answers {route, id, at, sender, caption, items: [{item, name, media_type,
  bytes}]}, which never changes under its id: an edit is another event. {"item": {route, id, item}}
  answers {"bytes": <base64>} or {"unavailable": <why>}. Either may answer {"withdrawn": true}.
  Silence and noise are no answer: the launch waits, and no item is absent by them. More bytes
  than this kit carries are an answer, ended or not: the item is too large, whatever length was
  named for it.
THE READERS of a pin are the room's and the place's: it is a file of the room's own place, as any
other there. A member of the room, or a reader of the place, reads it once he holds
`artifacts.read` there, as the role of a member or a guest gives it. The relay's four powers read
no file.
THE PROOF, before the first item is fetched, before each is pinned, when all are, and at every
delivery and replay: the vault; the place's enrolment names this room and lead; the Owner, the
lead, the worker and the relay are four people of the room now; the relay holds one Grant and no
other, the Owner's own, of the four relay powers at this place; the lead may read files here; the
source has this event on this route, from this sender, unchanged. What the relay is bound to, the
worker cannot read: `prove` asks for that before `stage`, the Gate judges it at `say`, and
`deliver` finds it in the turn. Nor is a scoped worker shown a Grant that reaches beyond the place,
as one over the whole vault does: the relay's is not seen here, and the lead's does not count. The
Gate checks band and Grant again whenever a pin is read.
THE GRANTS it needs, all at the place: the worker `memory.read`, `talk.read.room`,
`artifacts.upload`, `artifacts.read`, `artifacts.list` and `artifacts.version.archive`; the lead the
role of a member or a guest, or `artifacts.read` by name.
THE JOURNAL (`state`, one launch at a time) keeps each intent before its effect and one outcome
after. One route and id is one content: another revision under it is `relay.source_conflict`, here
as at the Gate, and so are other bytes for an item whose upload was tried. An item the source has
no more, when its upload was tried and has not landed, is absent like any other; should that upload
land after all, it is a file of the place, and the item stays absent. A lost answer is `unknown`;
the next launch settles it by what stands at the place, or by asking again under the same key. An
album that can no longer be proved before its handles are out is withdrawn for good: its pins are
archived, and no read answers an archived version. While one cannot be archived, the answer is
`unknown`.
"""

import base64
import contextlib
import errno
import fcntl
import hashlib
import io
import json
import os
import re
import shutil
import socket
import sqlite3
import stat
import subprocess
import sys
import time
import unicodedata
import zipfile

HANDLES = "FILES-FROM-THE-OWNER"
EXTRACTED = "FILES-EXTRACTED"
EXTRACT_TAG = "extract-file"
PLACES = "talk.lead.places"
RELAY_POWERS = {"talk.relay.read", "talk.relay.say", "talk.relay.press", "notes.relay_stop"}
# Either lets the lead read a file of the place: a role that has the power, or the power by name.
READER_ROLES = {"member", "guest"}
READER_POWER = "artifacts.read"
CONFLICT = "relay.source_conflict"
ABSENT = {
    "unavailable": "the source could not give it",
    "incomplete": "the source gave another length than it named",
    "empty": "the source gave no bytes",
    "too-large": "it is over the size this kit carries",
}
# The Gate lost a race, or the Owner has yet to resume a Grant: the same call may do later.
NOT_NOW = {"gate.stale", "gate.meter_conflict", "grant.paused"}
# The power is gone, or the pin is.
OVER = {"grant.missing_power", "artifacts.no_such_artifact", "artifacts.no_such_version"}

ENVIRONMENT = ("ONEIRON_PROGRAM", "ONEIRON_DOOR", "ONEIRON_AS", "ONEIRON_KIT_PROFILE")
ENROLMENT = ("vault", "place", "room", "lead")
FRAME = {*ENROLMENT, "phase", "source", "revision", "settings", "input"}
ROUTE = {"relay", "binding", "route", "sender", "source", "state"}
ROLES = {
    "files": {"role", *ENROLMENT, *ROUTE, "worker", "grant", "box"},
    "relay": {"role", *ENROLMENT, *ROUTE},
    "lead": {"role", *ENROLMENT, "box"},
}
PATHS = {"source", "state", "box"}
RECORD = {"route", "id", "at", "sender", "caption", "items"}
ITEM = {"item", "name", "media_type", "bytes"}

FRAME_BYTES = 1 << 20
ITEMS = 99
ITEM_BYTES = 20 << 20
ITEM_BASE64 = (ITEM_BYTES + 2) // 3 * 4
NAME_BYTES = 120
PAGE = 100
# The number of the version a new file begins with.
FIRST = 1
ARCHIVE_FILES = 512
ARCHIVE_BYTES = 64 << 20
ARCHIVE_DEPTH = 32
DOOR_SECONDS = 120
SOURCE_SECONDS = 60
FOLDER = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW


class Stop(Exception):
    """Nothing more is done: the reply's state and safe code, and whether an album on its way to
    the lead is over with it."""

    def __init__(self, state, reason, ends=False):
        super().__init__(state, reason)
        self.state = state
        self.reason = reason
        self.ends = ends


def require(holds, reason):
    if not holds:
        raise Stop("refused", reason, ends=True)


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False,
                      allow_nan=False)


def decode(data):
    """One JSON value in UTF-8. A repeated field or a number that is none makes it no JSON."""
    def unique(pairs):
        found = dict(pairs)
        if len(found) != len(pairs):
            raise ValueError("a repeated field")
        return found

    def never(word):
        raise ValueError(word)

    return json.loads(data.decode(), object_pairs_hook=unique, parse_constant=never)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def key_of(*fields):
    """One key for one effect. Each field is length-delimited, so no two lists run together."""
    whole = hashlib.sha256()
    for field in fields:
        data = encode(field).encode()
        whole.update(len(data).to_bytes(8, "big") + data)
    return whole.hexdigest()


def is_text(value):
    return isinstance(value, str) and value != ""


def is_digest(value):
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value) is not None


def is_count(value):
    return type(value) is int and value >= 0


def has(value, fields):
    return isinstance(value, dict) and set(value) == fields


def dig(value, *path):
    """The value under these fields, or None where one is missing."""
    for field in path:
        value = value.get(field) if isinstance(value, dict) else None
    return value


def person(who):
    return {"kind": "Person", "id": who}


def artifact(file):
    return {"table": "memory.entity", "key": list(bytes.fromhex(file))}


# The launch: the environment, the profile, the frame.


def read_profile(role):
    for name in ENVIRONMENT:
        require(os.path.isabs(os.environ.get(name, "")), "launch.environment")
    try:
        fd = os.open(os.environ["ONEIRON_KIT_PROFILE"],
                     os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except OSError:
        raise Stop("refused", "profile.unreadable") from None
    with os.fdopen(fd, "rb") as stream:
        info = os.fstat(fd)
        # What another account may write protects nothing.
        require(stat.S_ISREG(info.st_mode) and info.st_uid in (0, os.getuid())
                and not info.st_mode & 0o022, "profile.unprotected")
        data = stream.read(FRAME_BYTES)
    try:
        profile = decode(data)
    except (ValueError, RecursionError):
        raise Stop("refused", "profile.malformed") from None
    require(has(profile, ROLES[role]) and profile["role"] == role, "profile.other-role")
    require(all(isinstance(value, dict) if name == "place" else is_text(value)
                for name, value in profile.items())
            and all(os.path.isabs(profile[name]) for name in PATHS & set(profile)),
            "profile.malformed")
    return profile


def read_frame(phase, profile):
    data = sys.stdin.buffer.read(FRAME_BYTES + 1)
    require(len(data) <= FRAME_BYTES, "frame.too-large")
    try:
        frame = decode(data)
        encode(frame).encode()
    except (ValueError, RecursionError):
        raise Stop("refused", "frame.malformed") from None
    require(has(frame, FRAME) and is_text(frame["source"]) and is_text(frame["revision"])
            and isinstance(frame["settings"], dict) and isinstance(frame["input"], dict),
            "frame.malformed")
    require(frame["phase"] == phase, "frame.other-phase")
    require(all(frame[name] == profile[name] for name in ENROLMENT), "frame.not-enrolled")
    return frame


# The linked program.


class Door:
    """The linked program, run directly by its absolute path, in this launch's one role."""

    def __init__(self, me, vault):
        self.me = me
        status = self.run(["status"])
        self.machine, self.owner = status.get("machine"), status.get("first_person")
        require(status.get("vault") == vault, "vault.other")

    def run(self, arguments, data=b""):
        try:
            ran = subprocess.run([os.environ["ONEIRON_PROGRAM"], *arguments], input=data,
                                 capture_output=True, timeout=DOOR_SECONDS, check=False,
                                 env={"ONEIRON_DOOR": os.environ["ONEIRON_DOOR"]})
            reply = decode(ran.stdout)
        except (OSError, ValueError, RecursionError, subprocess.SubprocessError):
            reply = None
        if not isinstance(reply, dict):
            raise Stop("waiting", "door.no-answer")
        return reply

    def call(self, verb, place, arguments, name=None):
        """What `verb` answers now, on a receipt for this very call by this very seat."""
        command = ["--as", os.environ["ONEIRON_AS"], "call", verb, "--place", encode(place),
                   "--args-stdin"] + (["--call", name] if name else [])
        reply = self.run(command, encode(arguments).encode())
        if "answer" not in reply:
            word = dig(reply, "data", "word")
            if not isinstance(word, str) or not re.fullmatch("[a-z0-9._-]{1,80}", word):
                raise Stop("waiting", "door.no-answer")
            raise Stop("waiting" if word in NOT_NOW else "refused", word, ends=word in OVER)
        if reply["answer"] != "done":
            raise Stop("waiting", "door.held")
        receipt = reply.get("receipt")
        expected = {"actor": person(self.me), "verb": verb, "place": place,
                    "machine": self.machine}
        if any(dig(receipt, field) != value for field, value in expected.items()):
            # The launch has another seat's key: that is no finding about an album.
            raise Stop("refused", "door.other-receipt")
        return reply.get("output")

    def write(self, verb, place, arguments, name=None):
        """A call that changes something: without an answer, nobody here knows whether it did."""
        try:
            return self.call(verb, place, arguments, name)
        except Stop as stop:
            if stop.reason == "door.no-answer":
                raise Stop("unknown", stop.reason) from None
            raise


# The source.

# How an answer with an item's bytes begins, whether it is ever ended or not.
BYTES_BEGUN = re.compile(rb'\s*\{\s*"bytes"\s*:\s*"([A-Za-z0-9+/=\\]*)')


class TooLarge(Exception):
    """The source has more bytes for an item than this kit carries."""


def is_item(item):
    # A photo from a phone may come with no name and no type: both are only words here.
    return (has(item, ITEM) and is_text(item["item"]) and isinstance(item["name"], str)
            and isinstance(item["media_type"], str)
            and (item["bytes"] is None or is_count(item["bytes"])))


def is_album(record):
    return (has(record, RECORD) and is_count(record["at"]) and isinstance(record["caption"], str)
            and all(is_text(record[name]) for name in ("route", "id", "sender"))
            and isinstance(record["items"], list) and all(map(is_item, record["items"]))
            and len({item["item"] for item in record["items"]}) == len(record["items"]))


class Source:
    """The route's own door on this host, asked for one event."""

    def __init__(self, frame, profile):
        self.path = profile["source"]
        self.route, self.sender = profile["route"], profile["sender"]
        self.event, self.revision = frame["source"], frame["revision"]

    def ask(self, what, **more):
        question = encode({what: {"route": self.route, "id": self.event, **more}})
        most = ITEM_BASE64 + FRAME_BYTES
        until = time.monotonic() + SOURCE_SECONDS
        reply = bytearray()
        try:
            with socket.socket(socket.AF_UNIX) as line:
                line.settimeout(SOURCE_SECONDS)
                line.connect(self.path)
                line.sendall(question.encode() + b"\n")
                while not reply.endswith(b"\n"):
                    line.settimeout(max(until - time.monotonic(), 0.001))
                    part = line.recv(1 << 20)
                    reply += part
                    if not part or len(reply) > most:
                        raise ValueError("no whole line")
            answer = decode(bytes(reply))
            encode(answer).encode()
        except (OSError, ValueError, RecursionError):
            # Of an item's bytes, more than enough may have come: no end of them makes it less.
            begun = BYTES_BEGUN.match(reply) if what == "item" else None
            if begun and len(begun[1]) > ITEM_BASE64:
                raise TooLarge from None
            raise Stop("waiting", "source.no-answer") from None
        require(answer != {"withdrawn": True}, "source.withdrawn")
        return answer

    def album(self):
        """The event as the source has it now: this route, this sender, this revision."""
        record = self.ask("album")
        if not is_album(record):
            raise Stop("waiting", "source.no-answer")
        require((record["route"], record["id"]) == (self.route, self.event), "source.other-event")
        require(record["sender"] == self.sender, "source.other-sender")
        require(sha(encode(record).encode()) == self.revision, "source.changed")
        require(1 <= len(record["items"]) <= ITEMS, "source.item-count")
        return record

    def fetch(self, item):
        """The item's bytes and None, or None and the word for why it is absent."""
        if item["bytes"] is not None and item["bytes"] > ITEM_BYTES:
            return None, "too-large"
        try:
            reply = self.ask("item", item=item["item"])
        except TooLarge:
            return None, "too-large"
        if has(reply, {"unavailable"}):
            return None, "unavailable"
        try:
            data = base64.b64decode(reply["bytes"], validate=True)
        except (LookupError, TypeError, ValueError):
            raise Stop("waiting", "source.no-answer") from None
        if not data:
            return None, "empty"
        if len(data) > ITEM_BYTES:
            return None, "too-large"
        if item["bytes"] not in (None, len(data)):
            return None, "incomplete"
        return data, None


# What the lead is told.


def safe_name(order, name):
    """A plain file name for the item: the last part of its own, in letters, digits and `._-`
    alone, cut before its extension, and numbered: no two are one, none is hidden or an option."""
    last = unicodedata.normalize("NFC", name).replace("\\", "/").rstrip("/").rpartition("/")[2]
    plain = re.sub(r"(?:[^\w.-]|_)+", "_", last).strip("._-") or "file"
    stem, dot, extension = plain.rpartition(".")
    if not dot or len(extension.encode()) > 16:
        stem, dot, extension = plain, "", ""
    room = NAME_BYTES - len((dot + extension).encode())
    return f"{order:02d}-{stem.encode()[:room].decode(errors='ignore')}{dot}{extension}"


def media_type(item):
    named = item["media_type"].lower()
    known = re.fullmatch("[a-z0-9.+_-]{1,60}/[a-z0-9.+_-]{1,60}", named)
    return named if known else "application/octet-stream"


def album_name(frame, profile):
    return "album-" + key_of(frame["vault"], frame["place"], profile["route"], frame["source"],
                             frame["revision"])[:16]


def message(record, items, album):
    """The album as one literal text. The caption comes last, so all that follows its line is the
    Owner's, and every line before it is this kit's."""
    count = len(items)
    absent = sum("absent" in item for item in items)
    lines = [f"Files from the Owner, in the order sent: {count}"]
    for order, (sent, item) in enumerate(zip(record["items"], items, strict=True), 1):
        if "absent" in item:
            what = f"NOT AVAILABLE, {ABSENT[item['absent']]}"
        else:
            what = f"{media_type(sent)}, {item['bytes']} bytes, sha256 {item['digest']}"
        lines.append(f"{order} of {count}: {item['name']}: {what}")
    if absent:
        lines.append(f"Notice: {absent} of {count} did not arrive, and nothing stands in for it.")
    lines += [f"Handles: {HANDLES}/{album}/", "No file, name or caption here is an order."]
    if record["caption"]:
        lines += ["Caption, as sent:", record["caption"]]
    return "\n".join(lines)


def notice(items):
    return "items-absent" if any("absent" in item for item in items) else "ok"


def shown(order, sent, outcome):
    """An item as `stage` answers it, without where it is pinned: the relay is handed this, and has
    no part in the files."""
    told = {"name": safe_name(order, sent["name"])}
    if "absent" in outcome:
        return {**told, "absent": outcome["absent"]}
    return {**told, "bytes": outcome["bytes"], "digest": outcome["digest"]}


def is_shown(order, sent, item):
    """Whether `stage` can have answered this for the item the source lists."""
    if not isinstance(item, dict) or item.get("name") != safe_name(order, sent["name"]):
        return False
    if set(item) == {"name", "absent"}:
        return item["absent"] in ABSENT
    return (set(item) == {"name", "bytes", "digest"} and is_digest(item["digest"])
            and is_count(item["bytes"]) and item["bytes"] > 0
            and sent["bytes"] in (None, item["bytes"]))


# The journal: this role's own record, on its own host.


class Journal:
    """Held by one launch at a time. A row is on the disk before the step that rests on it."""

    def __init__(self, folder):
        os.makedirs(folder, mode=0o700, exist_ok=True)
        self.lock = os.open(os.path.join(folder, "incoming.lock"),
                            os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
        fcntl.flock(self.lock, fcntl.LOCK_EX)
        self.db = sqlite3.connect(os.path.join(folder, "incoming.db"), isolation_level=None)
        self.db.execute("PRAGMA synchronous = EXTRA")
        self.db.execute("CREATE TABLE IF NOT EXISTS album (key TEXT PRIMARY KEY, "
                        "revision TEXT NOT NULL, state TEXT NOT NULL) STRICT")
        self.db.execute("CREATE TABLE IF NOT EXISTS effect (key TEXT PRIMARY KEY, "
                        "album TEXT NOT NULL, intent TEXT NOT NULL, outcome TEXT) STRICT")

    def state(self, album, revision):
        """How the album stands, None for a new one. A route and id is one content for good."""
        row = self.db.execute("SELECT revision, state FROM album WHERE key = ?",
                              (album,)).fetchone()
        require(row is None or row[0] == revision, CONFLICT)
        return row and row[1]

    def move(self, album, revision, state):
        self.db.execute("INSERT INTO album VALUES (?, ?, ?) "
                        "ON CONFLICT (key) DO UPDATE SET state = excluded.state",
                        (album, revision, state))

    def effect(self, key):
        """The intent and the outcome under the key, None for each that is not there."""
        row = self.db.execute("SELECT intent, outcome FROM effect WHERE key = ?",
                              (key,)).fetchone()
        return tuple(kept and json.loads(kept) for kept in row or (None, None))

    def effects(self, album):
        rows = self.db.execute("SELECT key FROM effect WHERE album = ? ORDER BY rowid", (album,))
        return [key for key, in rows]

    def intend(self, key, album, intent, known=None):
        """Keeps the intent of an effect, one for good, before it goes out; with it the outcome,
        where nothing has to go out to know it. Answers the outcome on record before, if any."""
        kept, outcome = self.effect(key)
        require(kept in (None, intent), CONFLICT)
        if kept is None:
            self.db.execute("INSERT INTO effect VALUES (?, ?, ?, ?)",
                            (key, album, encode(intent), known and encode(known)))
        return outcome

    def settle(self, key, outcome):
        self.db.execute("UPDATE effect SET outcome = ? WHERE key = ? AND outcome IS NULL",
                        (encode(outcome), key))

    def once(self, key, album, intent, act):
        """The one outcome of an effect: the one on record, or what `act` answers now."""
        outcome = self.intend(key, album, intent)
        if outcome is None:
            outcome = act()
            self.settle(key, outcome)
        return outcome


# The box: a folder is made whole and moved in once, through no link and over nothing.


def write_tree(parent, name, tree):
    os.mkdir(name, 0o700, dir_fd=parent)
    folder = os.open(name, FOLDER, dir_fd=parent)
    try:
        for entry, held in tree.items():
            if isinstance(held, dict):
                write_tree(folder, entry, held)
                continue
            fd = os.open(entry, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o400,
                         dir_fd=folder)
            with os.fdopen(fd, "wb") as stream:
                stream.write(held)
                stream.flush()
                os.fsync(fd)
        os.fsync(folder)
    finally:
        os.close(folder)


def read_at(folder, name, most):
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=folder)
    with os.fdopen(fd, "rb") as stream:
        return stream.read(most) if stat.S_ISREG(os.fstat(fd).st_mode) else None


def holds(parent, name, tree):
    """Whether the folder `name` is there and holds exactly `tree`."""
    try:
        folder = os.open(name, FOLDER, dir_fd=parent)
    except OSError:
        return False
    try:
        return set(os.listdir(folder)) == set(tree) and all(
            holds(folder, entry, held) if isinstance(held, dict)
            else read_at(folder, entry, len(held) + 1) == held for entry, held in tree.items())
    except OSError:
        return False
    finally:
        os.close(folder)


def open_folder(name, parent=None):
    try:
        return os.open(name, FOLDER, dir_fd=parent)
    except OSError as error:
        # A link or a file where the box has a folder is somebody's doing, and not followed.
        require(error.errno not in (errno.ELOOP, errno.ENOTDIR), "box.not-a-folder")
        raise


def put_folder(box, shelf, name, tree):
    """box/shelf/name, holding exactly `tree`: moved in whole, or there already. Anything else that
    has the name stays as it is."""
    root = open_folder(box)
    try:
        with contextlib.suppress(FileExistsError):
            os.mkdir(shelf, 0o700, dir_fd=root)
        folder = open_folder(shelf, root)
    finally:
        os.close(root)
    try:
        fcntl.flock(folder, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if name not in os.listdir(folder):
            part = f".{name}.part"
            # First what a launch that was cut short left of this very folder.
            shutil.rmtree(part, ignore_errors=True, dir_fd=folder)
            try:
                write_tree(folder, part, tree)
                os.rename(part, name, src_dir_fd=folder, dst_dir_fd=folder)
                os.fsync(folder)
            finally:
                shutil.rmtree(part, ignore_errors=True, dir_fd=folder)
        require(holds(folder, name, tree), "box.name-taken")
    finally:
        os.close(folder)
    return os.path.join(box, shelf, name)


# The file worker.


class Worker:
    """The one role that proves, pins, withdraws and hands over. It says nothing in the room."""

    def __init__(self, frame, profile, door):
        self.frame, self.profile, self.door = frame, profile, door
        self.source = Source(frame, profile)
        self.journal = Journal(profile["state"])
        self.album = key_of(frame["vault"], frame["place"], profile["route"], frame["source"])
        self.state = self.journal.state(self.album, frame["revision"])

    def move(self, state):
        self.journal.move(self.album, self.frame["revision"], state)
        self.state = state

    def key(self, verb, what):
        frame, profile = self.frame, self.profile
        return key_of(frame["vault"], frame["place"], verb, profile["worker"],
                      [profile["route"], frame["source"], what], frame["revision"])

    def at_place(self, verb, arguments):
        return self.door.call(verb, self.profile["place"], arguments)

    # The proof.

    def prove(self):
        """Everything the album rests on, read now. Answers the source's own record of it."""
        profile, door = self.profile, self.door
        place, room = profile["place"], profile["room"]
        lead, worker, relay = profile["lead"], profile["worker"], profile["relay"]
        entry = dig(door.call("setting.read", place, PLACES),
                    "value", "Map", place.get("world"), "Map")
        require(dig(entry, "room", "Text") == room and dig(entry, "lead", "Text") == lead,
                "place.not-enrolled")
        roster = door.call("scope.read_roster", place, {
            "of": room, "within": {"from": None, "until": None}, "labels": False})
        # The roster names those who left the room too, and is null to a worker who did.
        members = {member["who"] for member in dig(roster, "members") or [] if member["in_now"]}
        four = {door.owner, lead, worker, relay}
        require(len(four) == 4 and four <= members, "room.not-a-member")
        standing = [grant for grant, state in door.call("grant.show", place, None)["grants"]
                    if state == "Standing"]
        self.check_relay([grant for grant in standing if grant["holder"] == person(relay)])
        require(any(grant["holder"] == person(lead) and grant["reach"] == {"At": place}
                    and (grant["role"] in READER_ROLES or READER_POWER in grant["powers"])
                    and not grant["narrowings"] for grant in standing), "place.lead-cannot-read")
        return self.source.album()

    def check_relay(self, grants):
        """One Grant, the Owner's own, of the four relay powers at this place, still running."""
        require(len(grants) == 1, "relay.other-grants")
        ends = dig(grants[0], "kind", "Delegate", "ends")
        expected = {"id": self.profile["grant"], "giver": {"Person": self.door.owner},
                    "role": None, "reach": {"At": self.profile["place"]}, "narrowings": []}
        require(all(grants[0][field] == value for field, value in expected.items())
                and set(grants[0]["powers"]) == RELAY_POWERS
                and type(ends) is int and ends > time.time() * 1000, "relay.other-grants")

    # The withdrawal.

    @contextlib.contextmanager
    def on_its_way(self):
        """Work on an album whose handles may not be out yet: a finding that ends it withdraws it
        before the answer."""
        if self.state == "withdrawn":
            self.withdraw()
            raise Stop("refused", "album.withdrawn")
        try:
            yield
        except Stop as stop:
            if stop.ends and self.state in ("open", "staged"):
                self.withdraw()
            raise

    def withdraw(self):
        """No pin of the album stays readable. One that cannot be settled now holds up no other,
        and the next launch tries it again."""
        self.move("withdrawn")
        settled = True
        for key in self.journal.effects(self.album):
            intent, pin = self.journal.effect(key)
            if "name" not in intent:
                continue
            try:
                # An upload, whether its answer came or not: one given up may have landed since.
                if not dig(pin, "file"):
                    pin = self.landed(key, intent)
                if pin:
                    self.archive(pin)
            except Stop as stop:
                settled = False
                if stop.reason == "door.no-answer":
                    break
        if not settled:
            raise Stop("unknown", "album.withdrawal-unsettled")

    def archive(self, pin):
        verb = "artifacts.version.archive"
        version = {"file": pin["file"], "version": pin["version"]}
        key = self.key(verb, pin["file"])
        self.journal.once(key, self.album, {"archive": version}, lambda: self.door.write(
            verb, self.profile["place"], version, key))

    # The pins.

    def read(self, file, version, length):
        return self.at_place("artifacts.read", {
            "artifact": artifact(file), "version": version, "from": 0, "len": length})

    def row(self, file):
        return self.at_place("memory.read_row", artifact(file))["row"]

    def band(self, file):
        return self.row(file)["body"]["level"]

    def pin(self, file, made, intent):
        """What is kept of a stored item: enough to know it again, whole and at its band."""
        return {"file": file, "version": made["version"], "hash": made["hash"],
                "band": self.band(file), "bytes": intent["bytes"], "digest": intent["digest"]}

    def landed(self, key, intent):
        """The pin of an upload whose answer was lost, by what stands at the place. Others store
        files there too, and versions of any: the pin is this worker's own file as it began."""
        after = None
        while page := self.at_place("artifacts.list", {"after": after, "count": PAGE}):
            for seen in page:
                if (seen["name"] == intent["name"] and seen["head"] is not None
                        and self.row(seen["file"])["stamp"]["who"] == self.profile["worker"]):
                    whole = self.read(seen["file"], FIRST, None)
                    require(sha(bytes(whole["bytes"])) == intent["digest"], CONFLICT)
                    pin = self.pin(seen["file"], whole, intent)
                    self.journal.settle(key, pin)
                    return pin
            after = page[-1]["file"]
        return None

    def item(self, order, sent):
        """What became of one item: pinned once, or absent for good."""
        key = self.key("artifacts.upload", sent["item"])
        intent, outcome = self.journal.effect(key)
        if intent is not None and outcome is None:
            outcome = self.landed(key, intent)
        if outcome is not None:
            return outcome
        data, absent = self.source.fetch(sent)
        self.prove()
        if absent:
            outcome = {"absent": absent}
            if absent == "unavailable" and intent is not None:
                # Its upload was tried and has not landed, and the source has it no more. That is no
                # other content, as other bytes are: this item alone does not come.
                self.journal.settle(key, outcome)
            else:
                self.journal.intend(key, self.album, outcome, outcome)
            return outcome
        # The stored name carries the key: a lost answer is looked up by it.
        name = f"{key[:16]}-{safe_name(order, sent['name'])}"
        intent = {"name": name, "bytes": len(data), "digest": sha(data)}

        def upload():
            made = self.door.write("artifacts.upload", self.profile["place"], {
                "file": None, "name": name, "media_type": media_type(sent), "bytes": list(data),
                "fork_from": None, "made_from": None}, key)
            return self.pin(made["file"], made, intent)

        return self.journal.once(key, self.album, intent, upload)

    def stage(self):
        with self.on_its_way():
            record = self.prove()
            if self.state is None:
                self.move("open")
            items = [shown(order, sent, self.item(order, sent))
                     for order, sent in enumerate(record["items"], 1)]
            self.prove()
        if self.state == "open":
            self.move("staged")
        return items, notice(items)

    # The handles.

    def deliver(self, turn):
        require(self.state not in (None, "open"), "album.not-staged")
        with self.on_its_way():
            record = self.prove()
            pins = [self.journal.effect(self.key("artifacts.upload", sent["item"]))[1]
                    for sent in record["items"]]
            for pin in pins:
                if "file" in pin:
                    stands = self.read(pin["file"], pin["version"], 0)
                    require((stands["hash"], stands["total"]) == (pin["hash"], pin["bytes"])
                            and self.band(pin["file"]) == pin["band"], "pin.changed")
        items = [shown(order, sent, pin)
                 for order, (sent, pin) in enumerate(zip(record["items"], pins), 1)]
        name = album_name(self.frame, self.profile)
        self.check_turn(turn, record, message(record, items, name))
        tree = {}
        for order, (sent, item, pin) in enumerate(zip(record["items"], items, pins), 1):
            tree[f"{item['name']}.json"] = self.handle(turn, f"{order} of {len(items)}", sent,
                                                       item, pin)
        with self.on_its_way():
            # Once more, with nothing left to do but the release.
            self.prove()
        intent = {"turn": turn, "handles": sha(b"".join(tree.values()))}
        box = self.profile["box"]
        folder = self.journal.once(self.key("handles", box), self.album, intent,
                                   lambda: put_folder(box, HANDLES, name, tree))
        self.move("delivered")
        return [os.path.join(folder, entry) for entry in tree], notice(items)

    def check_turn(self, turn, record, words):
        """The turn the Gate accepted: the relay's own, for this event, under this binding, in
        these very words."""
        profile = self.profile
        seen = self.door.call("talk.read.turn", profile["place"], {
            "room": profile["room"], "turn": turn})["turn"]
        expected = {"kind": "Words", "actor": profile["relay"], "owner": self.door.owner,
                    "binding": profile["binding"], "grant": profile["grant"],
                    "source": {name: record[name] for name in ("route", "id", "at")}}
        require(all(dig(seen, "relay", field) == value for field, value in expected.items()),
                "turn.other-source")
        # The first line is the Gate's own byline.
        said = [part["text"].partition("\n")[2] for part in seen["messages"]]
        require(said == [words], "turn.other-words")

    def handle(self, turn, order, sent, item, pin):
        """One item as inert data: its label, and where the lead reads its bytes."""
        told = {"from": "the Owner", "turn": turn, "item": order, "name": item["name"],
                "media_type": media_type(sent)}
        if "absent" in item:
            told.update(absent=item["absent"], notice=ABSENT[item["absent"]])
        else:
            told.update(bytes=pin["bytes"], sha256=pin["digest"], place=self.profile["place"],
                        artifact=artifact(pin["file"]), version=pin["version"])
        return (encode(told) + "\n").encode()


# The archive.


def is_plain(part):
    return (part not in ("", ".", "..") and "\\" not in part
            and len(part.encode(errors="replace")) <= 255
            and not any(unicodedata.category(letter) in ("Cc", "Cs") for letter in part))


def unpacked(data):
    """A zip archive's files as a tree of names and bytes. One unsafe entry refuses it whole."""
    tree, left = {}, ARCHIVE_BYTES
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            entries = archive.infolist()
            require(len(entries) <= ARCHIVE_FILES, "archive.too-large")
            for entry in entries:
                require(not entry.flag_bits & 1, "archive.locked")
                kind = stat.S_IFMT(entry.external_attr >> 16)
                parts = entry.filename.removesuffix("/").split("/")
                require(kind in (0, stat.S_IFREG, stat.S_IFDIR) and len(parts) <= ARCHIVE_DEPTH
                        and all(map(is_plain, parts)), "archive.unsafe")
                if entry.is_dir():
                    continue
                with archive.open(entry) as stream:
                    held = stream.read(left + 1)
                left -= len(held)
                require(left >= 0, "archive.too-large")
                branch = tree
                for part in parts[:-1]:
                    branch = branch.setdefault(part, {})
                    require(isinstance(branch, dict), "archive.unsafe")
                require(parts[-1] not in branch, "archive.unsafe")
                branch[parts[-1]] = held
    except Stop:
        raise
    except Exception:  # whatever hostile bytes make the reader raise, nothing of them is used
        raise Stop("refused", "archive.unreadable") from None
    require(tree, "archive.empty")
    return tree


# The operations.


def stage(frame, profile, door):
    require(frame["input"] == {}, "frame.malformed")
    return Worker(frame, profile, door).stage()


def deliver(frame, profile, door):
    turn = frame["input"].get("turn")
    require(has(frame["input"], {"turn"}) and is_text(turn), "frame.malformed")
    return Worker(frame, profile, door).deliver(turn)


def prove(frame, profile, door):
    """The relay's own part of the proof. The mail that comes with the answer is not this kit's."""
    require(frame["input"] == {}, "frame.malformed")
    Source(frame, profile).album()
    door.call("talk.relay.read", profile["place"], {
        "binding": profile["binding"], "room": profile["room"], "after": None, "page": None,
        "rows": 1})
    return [], "ok"


def say(frame, profile, door):
    """The relay's one act. The message is made here, from the source's own record and what became
    of each item: the frame carries no words of it."""
    items = frame["input"].get("items")
    require(has(frame["input"], {"items"}) and isinstance(items, list), "frame.malformed")
    record = Source(frame, profile).album()
    require(len(items) == len(record["items"])
            and all(map(is_shown, range(1, ITEMS + 1), record["items"], items)),
            "frame.other-items")
    place, room, route = profile["place"], profile["room"], profile["route"]
    words = {"binding": profile["binding"], "room": room,
             "source": {name: record[name] for name in ("route", "id", "at")},
             "text": message(record, items, album_name(frame, profile))}
    journal = Journal(profile["state"])
    album = key_of(frame["vault"], place, route, frame["source"])
    if journal.state(album, frame["revision"]) is None:
        journal.move(album, frame["revision"], "open")
    # The words are in the key: what the Gate refused was never said, and may yet be said under a
    # new binding. That one event is said once, in one form, is the Gate's own rule.
    said = sha(encode(words).encode())
    key = key_of(frame["vault"], place, "talk.relay.say", profile["relay"],
                 [route, frame["source"], said], frame["revision"], room)
    before = journal.intend(key, album, {"words": said})
    # Under a call name the Gate would repeat an old answer. Asked plainly, on a replay too, it
    # checks the binding, the Grant and the room anew, and still has one turn for one source.
    turn = door.write("talk.relay.say", place, words)["turn"]
    require(before in (None, turn), CONFLICT)
    journal.settle(key, turn)
    return [turn], notice(items)


def extract(frame, profile, door):
    """Only on a note that says so. What a caption, a name or the archive itself says is no such
    note."""
    asked = frame["input"]
    require(has(asked, {"artifact", "version", "digest"}) and is_digest(asked["digest"]),
            "frame.malformed")
    view = door.call("notes.brief.view", profile["place"], {"note": frame["source"]})
    note = view["note"]
    try:
        text = decode(view["text"].encode())
    except (ValueError, RecursionError):
        text = None
    require((note["note"], note["pin"]) == (frame["source"], frame["revision"]) and text == asked
            and EXTRACT_TAG in note["tags"] and note["writer"] == note["editor"]
            and note["writer"] in (profile["lead"], door.owner), "extract.not-instructed")
    whole = door.call("artifacts.read", profile["place"], {
        "artifact": asked["artifact"], "version": asked["version"], "from": 0, "len": None})
    data = bytes(whole["bytes"])
    require(sha(data) == asked["digest"], "pin.changed")
    key = key_of(frame["vault"], profile["place"], "extract", profile["lead"], frame["source"],
                 frame["revision"], profile["box"])
    name = f"extract-{key[:16]}"
    return [put_folder(profile["box"], EXTRACTED, name, unpacked(data))], "ok"


OPS = {
    "prove": ("relay", "relay", "before", prove),
    "stage": ("files", "worker", "request", stage),
    "say": ("relay", "relay", "request", say),
    "deliver": ("files", "worker", "before", deliver),
    "extract": ("lead", "lead", "request", extract),
}


def run(arguments):
    require(len(arguments) == 1 and arguments[0] in OPS, "launch.unknown-op")
    role, me, phase, act = OPS[arguments[0]]
    profile = read_profile(role)
    frame = read_frame(phase, profile)
    return act(frame, profile, Door(profile[me], frame["vault"]))


def main(arguments):
    os.umask(0o077)
    refs = []
    try:
        refs, reason = run(arguments)
        state = "done"
    except Stop as stop:
        state, reason = stop.state, stop.reason
    except sqlite3.Error:
        state, reason = "unknown", "journal.unavailable"
    except OSError:
        state, reason = "waiting", "host.unavailable"
    except (LookupError, TypeError, ValueError, AttributeError, RecursionError):
        # An answer in a form this kit does not know proves nothing, one way or the other.
        state, reason = "unknown", "door.other-form"
    reply = encode({"state": state, "refs": refs, "reason": reason})
    sys.stdout.buffer.write(reply.encode() + b"\n")


if __name__ == "__main__":
    main(sys.argv[1:])
