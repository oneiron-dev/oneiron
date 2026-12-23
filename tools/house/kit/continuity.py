"""Save continuity state before a lead's fresh session (Neon) or compaction (Claude).

`python3 -I tools/house/kit/continuity.py OP` reads ONE frame on stdin, {vault, place, room, lead,
phase, source, revision, settings, input} with OP its phase (before, after, tick, request or read),
and prints ONE reply {state, refs, reason}. The exit code is 0 whatever the state. Only a `done`
reply carries refs: the visible text as strings (the Owner's work, the status, each fault, each page
whole), the numbers the status shows, and the objects {"nonce"}, {"fresh"}, {"compact"} and
{"last_status"}.

`source` and `revision` name the lead's snapshot manifest in Notes and its pin: {"root",
"generation", "entries": [{name, note, pin, digest, role}]}, each name relative to the root. Every
page is read through the door as the lead, at its pin, and must hash to its digest: a page is
carried in exact UTF-8, never as a summary. The memory pages go to shape.py beside this file. A
snapshot that fails these checks is refused, except before a turn: the Owner's work is never held,
and the failure shows beside it as a fault, as an unsafe snapshot's faults do.

Once a call, before anything is saved or shown, the piece asks the host on ONEIRON_CONTROL_FD
(`go <source>`) and goes on only when the host answers the frame's revision. The seat keeps its
record in continuity.sqlite3 in its key folder (ONEIRON_AS), changed in one transaction a call,
under the scope (vault, place, room, lead): Neon's one-use nonces by (session, turn), each with the
generation it was asked at, Claude's saves by (session, source, revision), held compact requests
and the last status.
"""

import datetime
import hashlib
import json
import os
import re
import secrets
import sqlite3
import subprocess
import sys
from contextlib import closing, contextmanager
from pathlib import Path

SHAPE = Path(__file__).resolve().with_name("shape.py")
MINUTE_MS = 60_000
CONTROL_LINE_BYTES = 4096
FRAME_CHUNK_BYTES = 65536
DESCRIPTOR = re.compile(r"[0-9]+")
DIGEST = re.compile(r"[0-9a-f]{64}")
MEMORY_PAGE = re.compile(r"memory/[^/\\]+\.md")
RULING_PAGE = re.compile(r"RULINGS/([0-9]{4}-[0-9]{2}-[0-9]{2})\.md")
CODE_FENCE = re.compile(r" {0,3}(`{3,}|~{3,})")
HEADING = re.compile(r" {0,3}#{1,6}(?:[ \t]|$)")
# The pages a restart reads whole, in this order, and the role each one carries.
RESTART_PAGES = {"STATE.md": "state", "HANDOVER.md": "handover", "memory/MEMORY.md": "index"}
MEMORY_LIMITS = ("index_bytes", "page_bytes", "link_bytes", "board_bytes")
END_TIMES = ("state_ms", "mark_ms", "end_ms", "confirmed_ms")
# A verb of a pack that is not installed reads as nothing open, never as a refusal of the lead.
OPTIONAL = ("tasks.list", "talk.read.asks")
SCHEMA = (
    "CREATE TABLE IF NOT EXISTS scopes (scope TEXT PRIMARY KEY, body TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS nonces (scope TEXT, nonce TEXT, session TEXT NOT NULL,"
    " turn TEXT NOT NULL, generation INTEGER, spent INTEGER NOT NULL, PRIMARY KEY (scope, nonce))",
    "CREATE TABLE IF NOT EXISTS saves (scope TEXT, session TEXT, source TEXT, revision TEXT,"
    " generation INTEGER NOT NULL, PRIMARY KEY (scope, session, source, revision))",
)


class Refused(Exception):
    """A reply that is not done: refused, or waiting while a request is held."""

    def __init__(self, reason, state="refused"):
        super().__init__(reason)
        self.state = state


def require(condition, reason):
    if not condition:
        raise Refused(reason)


def encode(value):
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":"))


def wire(value):
    # Exact UTF-8: a page goes out as it reads, never escaped into another form.
    return json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode()


def text(value):
    return isinstance(value, str) and bool(value.strip())


def count(value):
    return type(value) is int and value >= 0


def number(value):
    return type(value) in (int, float) and value >= 0


def first(checks):
    """The reason of the first check that failed, or None when every one holds."""
    return next((why for failed, why in checks if failed), None)


def done(refs):
    return "done", "ok", refs


def check_frame(op, frame):
    require(isinstance(frame, dict) and frame.get("phase") == op, "the phase is not the op")
    require(all(text(frame.get(key)) for key in ("vault", "room", "lead")),
            "invalid vault, room or lead")
    source = frame.get("source")
    require(text(source) and source.isprintable(), "invalid source")
    require(frame.get("revision") is not None and frame.get("place") is not None,
            "invalid revision or place")
    data, settings = frame.get("input"), frame.get("settings")
    require(isinstance(data, dict) and isinstance(settings, dict), "invalid input or settings")
    require(data.get("kit") in ("neon", "claude"), "invalid kit")
    # A limit the settings do not name is no limit; one they name is a number.
    memory = settings.get("memory", {})
    require(isinstance(memory, dict)
            and all(number(memory[key]) for key in MEMORY_LIMITS if key in memory),
            "invalid settings.memory")
    # A restart can precede session allocation. Other phases use a session key,
    # but only the clock needs clock settings, and only a turn needs turn counts.
    if op == "read":
        return
    require(text(data.get("session")), "invalid session")
    require(isinstance(settings.get("save"), dict), "invalid settings.save")
    if op in ("before", "after"):
        check_turn(data)
    if op in ("tick", "request"):
        check_clock(data)


def check_turn(data):
    """A kit turn's fields. Left out, work reads as none, the counts as zero, owner_turn as false
    and context_tokens as unmeasured; given, each must have its form."""
    tokens = data.get("context_tokens")
    turn = data.get("turn")
    require(text(turn) or count(turn) or data["kit"] == "claude", "invalid turn")
    require(tokens is None or count(tokens), "invalid context_tokens")
    require(count(data.get("turns", 0)) and type(data.get("owner_turn", False)) is bool,
            "invalid turns or owner_turn")


def check_clock(data):
    require(count(data.get("now_ms")), "invalid clock time")
    last = data.get("last_compact_ms")
    require(last is None or count(last), "invalid last_compact_ms")


class Door:
    """The lead's own seat: each call goes through the linked program with the lead's key, here."""

    def __init__(self, frame):
        program = os.environ["ONEIRON_PROGRAM"]
        require(os.path.isabs(program), "need the linked program by its absolute path")
        self.command = [program, "--as", os.environ["ONEIRON_AS"], "call"]
        self.env = {"ONEIRON_DOOR": os.environ["ONEIRON_DOOR"]}
        self.place, self.lead = frame["place"], frame["lead"]
        require(self.call("vault.read")["vault"] == frame["vault"], "another vault")
        self.in_room(frame["room"])

    def call(self, verb, args=None, absent_ok=False):
        """The verb's output, called as the lead here. None where the door does not do it and that
        is allowed: a pack not installed, or (absent_ok) a read of what is not there."""
        result = subprocess.run(
            [*self.command, verb, "--place", encode(self.place), "--args-stdin"],
            input=encode(args).encode(), capture_output=True, env=self.env)
        reply = json.loads(result.stdout)
        if result.returncode or reply["answer"] != "done":
            missing = (reply.get("data") or {}).get("word") == "gate.no_such_verb"
            require(absent_ok or (verb in OPTIONAL and missing), f"the door did not do {verb}")
            return None
        receipt = reply["receipt"]
        # Another seat, or a call answered at another place, is never the lead's own here.
        require(receipt["actor"] == {"kind": "Person", "id": self.lead},
                "another seat: not the lead's seat")
        require(receipt["place"] == self.place, "another place answered")
        return reply["output"]

    def in_room(self, room):
        rooms = self.call("scope.read_rooms")
        require(any(r["room"] == room and r["place"] == self.place and r["in_now"] for r in rooms),
                "the lead is not in the room here")

    def note(self, note_id, name):
        """The lead's own note of this place, as it stands, and its text."""
        view = self.call("notes.brief.view", {"note": note_id})
        note = view["note"]
        require(note["note"] == note_id, f"another note answered: {name}")
        require(note["writer"] == note["editor"] == self.lead, f"wrong writer: {name}")
        require(self.call("memory.read_row", note["key"])["row"]["place"] == self.place,
                f"another place: {name}")
        return note, view["text"]

    def head(self, note_id, pin):
        note, body = self.note(note_id, "the snapshot manifest")
        require(note["pin"] == pin,
                "wrong pin: the snapshot manifest does not stand at the revision")
        return note, body

    def page(self, note_id, pin, name):
        """A page's exact text at its pin (it may have moved on since)."""
        note, body = self.note(note_id, name)
        if note["pin"] == pin:
            return body
        at = self.call("memory.read_document_at",
                       {"document": {"entity": note_id, "fork": None}, "at": pin}, absent_ok=True)
        # A pin that is no version of this page: another page's, or none at all.
        require(at is not None and at["pin"] == pin, f"wrong pin: {name}")
        return at["text"]


def is_date(value):
    try:
        datetime.date.fromisoformat(value)
    except ValueError:
        return False
    return True


def roles(name):
    """The roles a relative page path may carry; none for a path outside the snapshot's form."""
    if name in RESTART_PAGES:
        return (RESTART_PAGES[name],)
    if MEMORY_PAGE.fullmatch(name):
        return ("hub", "spoke")
    ruling = RULING_PAGE.fullmatch(name)
    return ("ruling",) if ruling and is_date(ruling[1]) else ()


def checked_entry(entry, root, pages):
    require(isinstance(entry, dict), "invalid manifest entry")
    require(entry.get("root", root) == root, "page from another snapshot root")
    name = entry.get("name")
    require(isinstance(name, str) and name not in pages, "a page with no name, or named twice")
    require(entry.get("role") in roles(name), f"not a page of the snapshot's form: {name}")
    digest = entry.get("digest")
    require(isinstance(digest, str) and DIGEST.fullmatch(digest), f"invalid digest: {name}")
    require(text(entry.get("note")) and text(entry.get("pin")),
            f"invalid note or pin: {name}")
    return name


class Snapshot:
    """The lead's manifest at the frame's revision, and each page it pins, checked by its digest."""

    def __init__(self, door, frame):
        manifest, body = door.head(frame["source"], frame["revision"])
        require(manifest["kind"] == "observation", "the source is not an observation")
        try:
            spec = json.loads(body)
        except ValueError:
            spec = None
        require(isinstance(spec, dict) and text(spec.get("root")) and count(spec.get("generation"))
                and isinstance(spec.get("entries"), list), "invalid manifest")
        # The root is the snapshot's namespace, never a local path to open.
        root, self.generation = spec["root"], spec["generation"]
        require(root.isprintable() and ".." not in Path(root).parts, "invalid snapshot root")
        self.pages = {}
        for entry in spec["entries"]:
            name = checked_entry(entry, root, self.pages)
            page = door.page(entry["note"], entry["pin"], name)
            digest = hashlib.sha256(page.encode("utf-8")).hexdigest()
            require(digest == entry["digest"], f"bad digest: {name}")
            self.pages[name] = page

    def newest_ruling(self):
        return max((name for name in self.pages if name.startswith("RULINGS/")), default=None)


def shape(memory, limits):
    """The landed validator's [basename, kind] pairs for the memory pages."""
    ran = subprocess.run([sys.executable or "python3", "-I", str(SHAPE)],
                         input=wire({"pages": memory, "limits": limits}), capture_output=True)
    require(ran.returncode == 0, "shape.py did not run")
    pairs = json.loads(ran.stdout)
    require(isinstance(pairs, list) and all(isinstance(pair, list) and len(pair) == 2
                                            and all(isinstance(part, str) for part in pair)
                                            for pair in pairs), "shape.py answered out of form")
    return pairs


def headings(page):
    """The page's headings outside code fences."""
    levels, fence = [], None
    for line in page.removeprefix("\ufeff").splitlines():
        if fence:
            if line.strip().startswith(fence) and not line.strip().strip(fence[0]):
                fence = None
            continue
        opening = CODE_FENCE.match(line)
        if opening:
            fence = opening[1]
        elif HEADING.match(line) and line.strip(" #\t"):
            levels.append(len(line.lstrip().split()[0]))
    # A document title above four sections is not a fifth handover section.
    if len(levels) == 5 and levels[0] == 1 and min(levels[1:]) > 1:
        return 4
    return len(levels)


def sound_row(row, lead):
    return (isinstance(row, dict) and row.get("who") == lead
            and all(text(row.get(key)) for key in ("status", "line", "next")))


def board_faults(board, lead, budget):
    if not isinstance(board, list):
        return ["board: not a list of rows"]
    found = [f"board row {number}: needs status, line and next as text, and who as the lead"
             for number, row in enumerate(board, 1) if not sound_row(row, lead)]
    size = len(wire(board))
    if budget is not None and size > budget:
        found.append(f"board: {size} bytes, over board_bytes {budget}")
    return found


def faults(snapshot, frame, broken=None):
    """What makes the snapshot unsafe to reset from, one line each; none when it is sound. A
    snapshot that failed its own checks (broken) is one fault. No board given is no board fault."""
    limits, board = frame["settings"].get("memory", {}), frame["input"].get("board", [])
    found = board_faults(board, frame["lead"], limits.get("board_bytes"))
    if snapshot is None:
        return [f"unsafe snapshot: {broken}", *found]
    pages = snapshot.pages
    lines = [f"{name}: missing" for name in ("STATE.md", "HANDOVER.md") if name not in pages]
    if "HANDOVER.md" in pages and headings(pages["HANDOVER.md"]) != 4:
        lines.append("HANDOVER.md: needs four headings")
    memory = {name.removeprefix("memory/"): page
              for name, page in pages.items() if name.startswith("memory/")}
    for name, kind in shape(memory, limits):
        detail = " (missing linked page)" if kind == "link" else ""
        lines.append(f"memory/{name}: {kind}{detail}")
    return lines + found


def tasks(door, lead):
    """The lead's open tasks and the open asks that name the lead."""
    after = None
    while True:
        page = door.call("tasks.list", {
            "asked": lead, "origin": None, "role": None, "live_only": True,
            "count": 0, "after": after, "ready_only": False,
        })
        if page is None:
            return
        yield from (task for _, task in page["tasks"])
        if not page["more"]:
            return
        after = page["next"]
        require(after is not None, "tasks.list gave more with no next")


def open_lines(door, frame):
    """Each unresolved task, open ask and board line once, in that order."""
    lines = [task["line"] for task in tasks(door, frame["lead"])]
    asks = door.call("talk.read.asks") or {"asks": []}
    lines += [ask["text"] for ask in asks["asks"] if ask["room"] == frame["room"]]
    board = frame["input"].get("board")
    if isinstance(board, list):
        lines += [row["line"] for row in board if sound_row(row, frame["lead"])]
    return list(dict.fromkeys(line for line in lines if text(line)))


def fence(frame):
    """Ask the host once; go on only at the frame's revision. A stop, a closed channel or another
    revision halts the call before anything is saved or shown."""
    number = os.environ["ONEIRON_CONTROL_FD"]
    # A decimal descriptor the host passed on: never the frame's stdin or the reply's stdout.
    require(DESCRIPTOR.fullmatch(number) and int(number) > 1, "invalid control descriptor")
    request = f"go {frame['source']}\n".encode()
    try:
        with os.fdopen(int(number), "r+b", buffering=0) as control:
            sent = control.write(request)
            line = control.readline(CONTROL_LINE_BYTES)
    except OSError:
        return False
    if sent != len(request) or line == b"stop\n" or not line.endswith(b"\n"):
        return False
    try:
        return encode(json.loads(line)) == encode(frame["revision"])
    except ValueError:
        return False


def pinned(frame):
    """The snapshot a Claude save names: (source, revision), after its session."""
    return frame["source"], encode(frame["revision"])


class Record:
    """The seat's continuity record of one scope (vault, place, room, lead)."""

    def __init__(self, db, scope):
        self.db, self.scope = db, scope
        row = db.execute("SELECT body FROM scopes WHERE scope = ?", (scope,)).fetchone()
        empty = {"generation": None, "status": None, "requested": []}
        self.read = row[0] if row else encode(empty)
        body = json.loads(self.read)
        require(isinstance(body, dict) and set(body) == {"generation", "status", "requested"}
                and (body["generation"] is None or count(body["generation"]))
                and (body["status"] is None or isinstance(body["status"], str))
                and isinstance(body["requested"], list), "the seat's continuity record is damaged")
        self.body = body

    @property
    def generation(self):
        """The generation of the last fresh session; -1 before the first, so any is newer."""
        saved = self.body["generation"]
        return -1 if saved is None else saved

    @property
    def status(self):
        return self.body["status"]

    @status.setter
    def status(self, line):
        self.body["status"] = line

    def nonce(self, session, turn):
        """The (nonce, generation asked at) outstanding for this session and turn, or None."""
        return self.db.execute(
            "SELECT nonce, generation FROM nonces"
            " WHERE scope = ? AND session = ? AND turn = ? AND spent = 0",
            (self.scope, session, encode(turn))).fetchone()

    def spent(self, nonce):
        if not isinstance(nonce, str):
            return False
        found = self.db.execute("SELECT 1 FROM nonces WHERE scope = ? AND nonce = ? AND spent = 1",
                                (self.scope, nonce)).fetchone()
        return found is not None

    def issue(self, session, turn, generation):
        """The turn's one nonce: the one outstanding, or a new one asked at this generation."""
        outstanding = self.nonce(session, turn)
        if outstanding:
            return outstanding[0]
        nonce = secrets.token_hex(32)
        self.db.execute("INSERT INTO nonces VALUES (?, ?, ?, ?, ?, 0)",
                        (self.scope, nonce, session, encode(turn), generation))
        return nonce

    def rotate(self, nonce, generation):
        # Accept just this turn. Other turns still need to advance the generation.
        self.db.execute("UPDATE nonces SET spent = 1 WHERE scope = ? AND nonce = ?",
                        (self.scope, nonce))
        self.body["generation"] = generation

    def start_work(self, session):
        # A prior end does not cover new work, even if the session still points
        # at the very same manifest when the new turn is interrupted.
        self.db.execute("DELETE FROM saves WHERE scope = ? AND session = ?", (self.scope, session))

    def keep(self, session, frame, generation):
        self.db.execute("REPLACE INTO saves VALUES (?, ?, ?, ?, ?)",
                        (self.scope, session, *pinned(frame), generation))

    def kept(self, session, frame):
        found = self.db.execute(
            "SELECT 1 FROM saves WHERE scope = ? AND session = ? AND source = ? AND revision = ?",
            (self.scope, session, *pinned(frame))).fetchone()
        return found is not None

    def hold(self, session):
        if session not in self.body["requested"]:
            self.body["requested"].append(session)

    def release(self, session):
        if session in self.body["requested"]:
            self.body["requested"].remove(session)

    def write(self):
        if encode(self.body) != self.read:
            self.db.execute("REPLACE INTO scopes VALUES (?, ?)", (self.scope, encode(self.body)))


@contextmanager
def record(frame):
    """The scope's record, changed in ONE transaction: all of a call's changes land, or none."""
    scope = encode([frame[key] for key in ("vault", "place", "room", "lead")])
    path = Path(os.environ["ONEIRON_AS"]) / "continuity.sqlite3"
    with closing(sqlite3.connect(path, timeout=30, isolation_level=None)) as db:
        db.execute("PRAGMA synchronous = FULL")
        db.execute("BEGIN IMMEDIATE")
        try:
            for table in SCHEMA:
                db.execute(table)
            seat = Record(db, scope)
            yield seat
            seat.write()
            db.execute("COMMIT")
        except BaseException:
            db.execute("ROLLBACK")
            raise


class Turn:
    """One call's frame, its verified snapshot and the faults found in it."""

    def __init__(self, op, frame, door):
        self.op, self.frame, self.data, self.door = op, frame, frame["input"], door
        self.save = frame["settings"].get("save")
        self.session, self.claude = self.data.get("session"), self.data["kit"] == "claude"
        self.snapshot, self.broken = None, None
        try:
            self.snapshot = Snapshot(door, frame)
            self.faults = faults(self.snapshot, frame)
        except Refused as failed:
            self.lose(failed)
        self.open = open_lines(door, frame) if op == "read" else []

    def lose(self, failed):
        """Show faults with the Owner's work, hold the clock, never release broken pages."""
        if self.op in ("read", "after"):
            raise failed
        self.snapshot, self.broken = None, str(failed)
        self.faults = faults(None, self.frame, self.broken)

    def recheck(self):
        """After the fence: the snapshot still stands at the revision."""
        if self.snapshot is None:
            return
        try:
            self.door.head(self.frame["source"], self.frame["revision"])
        except Refused as failed:
            self.lose(failed)

    @property
    def generation(self):
        return None if self.snapshot is None else self.snapshot.generation

    def label(self):
        label = f"{self.data['kit']} session {self.session}"
        return label + (f", turn {self.data['turn']}" if "turn" in self.data else "")

    def pressure(self):
        """The displayed limit and the decision use the same measurement."""
        data, save = self.data, self.save
        tokens, turns = data.get("context_tokens"), data.get("turns", 0)
        field = "save_on_owner_turn_at" if data.get("owner_turn") else "save_at_prompt_tokens"
        limit = save.get(field)
        require(number(limit), f"invalid {field}")
        if tokens is None:
            threshold = save.get("save_at_turns_without_store")
            require(number(threshold), "invalid save_at_turns_without_store")
            line = (f"context: unavailable (context_tokens is null); turns: {turns}; save "
                    f"threshold: {threshold} turns (save_at_turns_without_store), {limit} tokens "
                    f"({field}) once measured")
            due, numbers = turns >= threshold, [turns, limit, threshold]
        else:
            threshold = limit
            line = (f"context: {tokens} tokens; turns: {turns}; save threshold: {limit} tokens "
                    f"({field})")
            due, numbers = tokens >= threshold, [tokens, turns, limit]
        status = {"context_tokens": tokens, "turns": turns, "save_threshold": threshold}
        if self.claude:
            pct = save.get("claude_pct")
            require(number(pct), "invalid claude_pct")
            line += f"; Claude compacts at {pct}% (claude_pct)"
            status["claude_pct"] = pct
        return due, [line, *numbers, status]


def ordered(data):
    times = [data.get(key) for key in END_TIMES]
    return all(count(time) for time in times) and times == sorted(times)


def two_answers(answers):
    """The work answer and the save answer."""
    return isinstance(answers, list) and len(answers) == 2 and all(map(text, answers))


def unsafe(turn):
    return bool(turn.faults), "unsafe snapshot: " + "; ".join(turn.faults)


def before(turn, seat):
    due, status = turn.pressure()
    work = turn.data.get("work")
    # Only coordinator decisions can introduce top-level control keys in refs.
    if isinstance(work, str):
        work = work if work.strip() else None
    elif work:
        work = {"work": work}
    refs = [work, *status] if work else status
    if seat.status:
        refs.append(f"Last status: {seat.status}")
    refs += turn.faults
    # The Owner's work is never held. A due Neon save comes after it, in the same turn: never in a
    # turn of its own, with no work before it.
    if turn.claude and work:
        seat.start_work(turn.session)
    due = due and not turn.claude and bool(work)
    if due:
        nonce = seat.issue(turn.session, turn.data["turn"], turn.generation)
        refs += ["SAVE NOW", {"nonce": nonce}]
    seat.status = f"{turn.label()}: working" + ("; a save is due" if due else "")
    return done(refs)


def neon_after(turn, seat, status):
    data, generation, mark = turn.data, turn.snapshot.generation, turn.data.get("mark")
    issued = seat.nonce(turn.session, data["turn"])
    if issued is None and not mark:
        seat.status = f"{turn.label()}: turn ended; {status[0]}"
        return done([*status, *turn.faults, "Turn ended; no save was asked of it"])
    # The generation belongs to the snapshot this turn started from. A turn in
    # a different session may have started from a different snapshot root.
    nonce, asked_at = issued or (None, None)
    floor = seat.generation if asked_at is None else asked_at
    why = first([
        # A spent nonce is a replay; any other mark is not this session and turn's nonce.
        (mark != nonce, "replay" if seat.spent(mark) else "wrong nonce"),
        (not two_answers(data.get("answers")), "missing second answer"),
        (data.get("clean_end") is not True, "failed end"),
        (not ordered(data) or data["state_ms"] < data.get("started_ms", 0),
         "failed end: timestamps out of order"),
        unsafe(turn),
        (generation <= floor, "stale state"),
    ])
    if why:
        raise Refused(why)
    seat.rotate(nonce, generation)
    saved = f"{turn.label()}: saved generation {generation}; fresh session"
    seat.status = f"{saved}; {status[0]}"
    work, save = data["answers"]
    return done([work, *status, save, saved, {"fresh": True}])


def claude_after(turn, seat, status):
    data, generation = turn.data, turn.snapshot.generation
    why = first([
        (data.get("clean_end") is not True, "failed end"),
        (not ordered(data), "failed end: timestamps out of order"),
        (data.get("mark") != turn.session, "wrong mark: the mark is not this session"),
        unsafe(turn),
    ])
    if why:
        raise Refused(why)
    seat.keep(turn.session, turn.frame, generation)
    saved = f"{turn.label()}: saved generation {generation}"
    seat.status = f"{saved}; {status[0]}"
    return done([*status, saved])


def after(turn, seat):
    due, status = turn.pressure()
    if turn.claude:
        return claude_after(turn, seat, status)
    data = turn.data
    answers = data.get("answers")
    # The work itself can push a previously short prompt over the threshold.
    # Continue behind that answer in this turn, never start a save-only turn.
    first_answer = isinstance(answers, list) and len(answers) == 1 and text(answers[0])
    if (due and first_answer and not data.get("mark") and data.get("clean_end") is not False
            and not seat.nonce(turn.session, data["turn"])):
        nonce = seat.issue(turn.session, data["turn"], turn.generation)
        seat.status = f"{turn.label()}: work answered; a save is due"
        return done([answers[0], *status, *turn.faults, "SAVE NOW", {"nonce": nonce}])
    return neon_after(turn, seat, status)


def quiet(data, save):
    # Express measured pressure as a percentage of the configured prompt budget.
    # With no prompt count the cache threshold still applies; turns are Neon-only.
    start, cache = data.get("started_ms"), data.get("input_cache_tokens")
    tokens = data.get("context_tokens")
    if not count(start) or not count(cache):
        return False
    if not number(save.get("input_cache_tokens")) or not number(save.get("quiet_minutes")):
        return False
    if tokens is not None:
        pct, limit = save.get("claude_pct"), save.get("save_at_prompt_tokens")
        if not count(tokens) or not number(pct) or not number(limit) or tokens * 100 < limit * pct:
            return False
    return (data["now_ms"] - start >= save["quiet_minutes"] * MINUTE_MS
            and cache >= save["input_cache_tokens"])


def clock(turn, seat):
    """A Claude compact, released by a request or by the quiet timer, and only when it is safe."""
    data, save, now = turn.data, turn.save, turn.data["now_ms"]
    if not turn.claude:
        return "waiting", "Neon starts a fresh session after work instead", []
    if turn.op == "request":
        seat.hold(turn.session)
    last = data.get("last_compact_ms")
    spacing = save.get("spacing_minutes")
    spaced = number(spacing) and (last is None or now - last >= spacing * MINUTE_MS)
    lease = data.get("lease_until_ms")
    guarded = data.get("guard") is True and count(lease) and lease > now
    asked = turn.session in seat.body["requested"]
    # Queued input beats even a forced compact. The clock never starts a model turn.
    why = first([
        (bool(data.get("pending", True)), "queued input comes first"),
        (data.get("live") is not False, "the session is live"),
        (save.get("enabled") is not True, "saving is off"),
        (not guarded, "held: no clock guard and lease"),
        (not spaced, "too soon after a compact"),
        unsafe(turn),
        (not seat.kept(turn.session, turn.frame), "this snapshot is not saved in this session"),
        (not asked and not quiet(data, save), "not asked, and not quiet"),
    ])
    if why:
        return "waiting", why, []
    seat.release(turn.session)
    seat.status = f"claude session {turn.session}: compact released"
    return done([{"compact": True}])


def read(turn, seat):
    pages = turn.snapshot.pages
    require(RESTART_PAGES.keys() <= pages.keys(), "the snapshot lacks a page a restart reads")
    ruling = turn.snapshot.newest_ruling()
    refs = [pages[name] for name in (*RESTART_PAGES, ruling) if name]
    refs += turn.open
    if text(turn.session):
        refs.append(turn.session)
    refs += turn.faults
    return done([*refs, {"last_status": seat.status or "no status saved yet"}])


STEPS = {"before": before, "after": after, "tick": clock, "request": clock, "read": read}


def run(op, frame):
    require(op in STEPS, "no such op")
    check_frame(op, frame)
    door = Door(frame)
    turn = Turn(op, frame, door)
    if not fence(frame):
        raise Refused("stopped", "waiting" if op in ("tick", "request") else "refused")
    # Recheck after waiting: the room or the snapshot may have changed at the fence.
    door.in_room(frame["room"])
    turn.recheck()
    with record(frame) as seat:
        return STEPS[op](turn, seat)


def read_frame():
    """ONE JSON object on stdin, taken as soon as it is whole: the host need not close stdin."""
    data, decoder = b"", json.JSONDecoder()
    while chunk := os.read(0, FRAME_CHUNK_BYTES):
        data += chunk
        try:
            unread = data.decode("utf-8").lstrip()
            frame, end = decoder.raw_decode(unread)
        except ValueError:
            continue
        require(not unread[end:].strip(), "one frame expected")
        return frame
    return json.loads(data.decode("utf-8"))


def main():
    os.umask(0o077)
    try:
        op = sys.argv[1] if len(sys.argv) == 2 else None
        frame = read_frame()
        wire(frame)  # A frame that cannot go back out as UTF-8 is refused before any call.
        state, reason, refs = run(op, frame)
    except Refused as no:
        state, reason, refs = no.state, str(no), []
    except sqlite3.Error:
        state, reason, refs = "refused", "the seat's continuity record is unreadable", []
    except Exception:  # The reply is the contract: one JSON line and exit 0, never a traceback.
        state, reason, refs = "refused", "invalid frame or unavailable door", []
    reply = {"state": state, "refs": refs if state == "done" else [], "reason": reason}
    sys.stdout.buffer.write(wire(reply) + b"\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
