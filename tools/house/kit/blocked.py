"""One Lead's block observations and incident-keyed desk lines, at the frame's place.

`python3 -I tools/house/kit/blocked.py OP` reads one frame on stdin and prints {state,refs,reason}.
Every call goes through the door as the Lead seat; each write waits for the control peer to
release this frame's source revision.
"""

import hashlib
import json
import os
import re
import subprocess
import sys

PHASES = {"block": "request", "tell": "request", "unblock": "request",
          "after": "after", "tick": "tick"}
# The row's own count, not a desk setting: two consecutive stuck first lines and no block.
STUCK_LINES = 2
# What a task report says of a block. The kit's bookkeeping stays in its own record.
REPORTED = ("incident", "what", "need", "from", "since", "until", "default", "blocked_on",
            "extension", "expired", "end", "ended")
NEGATIVE = r"\b(?:no|not|never|nothing|neither|nor|without|\w+n['’]t)\b"


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)


def key(*parts):
    return hashlib.sha256(encode(parts).encode()).hexdigest()


def vault_id(value):
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{66}", value) is not None


def number(value, name):
    if type(value) not in (int, float) or not value >= 0:
        raise ValueError(f"{name} must be a number of at least 0")
    return value


def desk_settings(desk):
    # Hosts keeping settings as integers use 1 or 0 for the switch.
    enabled = desk["enabled"]
    if type(enabled) is not bool and number(enabled, "desk.enabled") not in (0, 1):
        raise ValueError("desk.enabled must be true or false")
    limits = {name: number(desk[name], f"desk.{name}")
              for name in ("block_turns", "block_minutes", "repeat_hours")}
    return dict(limits, enabled=bool(enabled))


class Stopped(Exception):
    """The control peer released nothing more: stop, EOF, another revision or an unreadable line."""


class Unsettled(Exception):
    """The door gave no readable answer. For a released write, its outcome is unknown."""

    def __init__(self, verb, write):
        super().__init__(f"{verb}: no answer from the door")
        self.write = write


class Seat:
    def __init__(self, frame):
        self.frame = frame
        self.task = frame["input"]["task"]
        if not isinstance(self.task, str) or not self.task.strip():
            raise ValueError("piece required")
        # Other pieces can have a local name rather than a Tasks entity. Link those
        # observations to their request; Notes.about only accepts vault ids.
        self.has_id = vault_id(self.task)
        self.lead = frame["lead"]
        self.desk = desk_settings(frame["settings"]["desk"])
        self.refs = []
        self.notices = []
        self.released = 0
        if not isinstance(frame["source"], str) or not re.fullmatch(r"\S+", frame["source"]):
            raise ValueError("source note id required")
        program = os.environ["ONEIRON_PROGRAM"]
        if not os.path.isabs(program):
            raise ValueError("absolute program path required")
        self.door = os.environ["ONEIRON_DOOR"]
        self.command = [program, "--as", os.environ["ONEIRON_AS"], "call"]
        fd = os.environ["ONEIRON_CONTROL_FD"]
        if not (fd.isascii() and fd.isdigit()):
            raise ValueError("decimal control fd required")
        self.control = os.fdopen(int(fd), "r+b", buffering=0)
        # The receiver the profile names; a launch or profile that names none means Nyx.
        to = None
        profile = os.environ.get("ONEIRON_KIT_PROFILE")
        if profile is not None:
            if not os.path.isabs(profile):
                raise ValueError("absolute profile path required")
            with open(profile, encoding="utf-8") as stream:
                to = json.load(stream).get("to")
        self.to = to if isinstance(to, str) and to.strip() else "Nyx"

    def release(self):
        """Ask the control peer before a write; go on only for this frame's own revision."""
        request = f"go {self.frame['source']}\n".encode()
        try:
            if self.control.write(request) != len(request):
                raise Stopped("control closed")
            line = self.control.readline()
        except OSError as err:
            raise Stopped("control closed") from err
        if not line.endswith(b"\n") or line.strip() == b"stop":
            raise Stopped("control stopped")
        try:
            same = encode(json.loads(line)) == encode(self.frame["revision"])
        except ValueError as err:
            raise Stopped("unreadable control line") from err
        if not same:
            raise Stopped("source revision changed")
        self.released += 1

    def call(self, verb, args=None, *, write=False, name=None):
        command = [*self.command, verb, "--place", encode(self.frame["place"]), "--args-stdin"]
        if name:
            command.extend(["--call", name])
        if write:
            self.release()
        try:
            result = subprocess.run(command, input=encode(args).encode(), capture_output=True,
                                    env={"ONEIRON_DOOR": self.door})
            reply = json.loads(result.stdout)
        except (OSError, ValueError) as err:
            raise Unsettled(verb, write) from err
        if not isinstance(reply, dict):
            raise Unsettled(verb, write)
        if result.returncode:
            word = (reply.get("data") or {}).get("word")
            if not word:
                raise Unsettled(verb, write)
            if verb == "tasks.get" and word == "tasks.no_such_task":
                return None
            raise ValueError(f"{verb} refused: {word}")
        if reply.get("answer") != "done":
            raise Unsettled(verb, write)
        receipt = reply["receipt"]
        if receipt["actor"] != {"kind": "Person", "id": self.lead}:
            raise ValueError("not the Lead seat")
        if receipt["place"] != self.frame["place"]:
            raise ValueError("wrong place")
        return reply["output"]

    def check_request(self):
        # A permit names a revision, not arbitrary input supplied beside that revision.
        if self.call("vault.read")["vault"] != self.frame["vault"]:
            raise ValueError("wrong vault")
        view = self.call("notes.brief.view", {"note": self.frame["source"]})
        note = view["note"]
        if note["writer"] != self.lead or note["editor"] != self.lead:
            raise ValueError("not a Lead request")
        if not note["pin"] or encode(note["pin"]) != encode(self.frame["revision"]):
            raise Stopped("source revision changed")
        if encode(json.loads(view["text"])) != encode(self.frame["input"]):
            raise ValueError("input differs from Lead request")
        if self.call("memory.read_row", note["key"])["row"]["place"] != self.frame["place"]:
            raise ValueError("request outside the private place")

    def find(self, tag):
        notes = self.call("notes.list", {"tag": tag, "count": None, "kind": None, "about": None})
        mine = [n for n in notes if n["writer"] == self.lead]
        # Each change links to its predecessor. Only the head is current, even if two
        # observations have the same clock stamp. A held line has no predecessor.
        prior = {item for note in mine for item in note["about"]}
        heads = [note["note"] for note in mine if note["note"] not in prior]
        if len(heads) > 1:
            raise ValueError("conflicting block observations")
        return heads[0] if heads else None

    def create(self, title, tags, origin, body, level, previous=None):
        about = [self.task if self.has_id else self.frame["source"]]
        if previous:
            about.append(previous)
        created = self.call("notes.create", {
            "kind": "observation", "title": title, "tags": tags,
            "about": about,
            "text": encode(body), "source": "Generated", "written_from": [],
            "overrides": {"extraction": "disabled", "retention": "durable",
                          "level": level, "archive_after_days": None},
            "origin": list(bytes.fromhex(origin)),
        }, write=True)
        return created["note"]

    def report(self, block, active):
        """File the block on a task the Lead holds; any other piece keeps the observation."""
        block.pop("disposition", None)
        task = self.call("tasks.get", {"task": self.task}) if self.has_id else None
        if not task or task["holder"] != self.lead or task["state"] not in ("Taken", "Blocked"):
            return "scoped observation"
        # Preserve each wait list verbatim. Closing one incident must not clear another.
        pieces = sorted(active.values(), key=lambda b: b["since"])
        waits = [item for b in pieces for item in b["blocked_on"]]
        # A refile or retry after a stopped Notes write can already have this disposition.
        if task["blocked_on"] != waits:
            text = encode({field: block[field] for field in REPORTED if field in block})
            args = {"task": self.task, "blocked_on": waits, "text": text}
            name = key("kit.report", self.frame["source"], self.frame["revision"], task["attempt"])
            task = self.call("tasks.report", args, write=True, name=name)
        self.refs.append(self.task)
        block["disposition"] = task["state"]
        return task["state"]

    def tell(self, block, line, record_note):
        # Notes scopes named origins to the writer and place. No trigger, revision or
        # repeat window in the origin: even racing triggers name the same held item.
        origin = key("kit.held", str(block["incident"]))
        note = self.find(origin)
        if not note:
            line = " ".join(line.splitlines())
            desk = {
                "kind": "held", "incident": block["incident"], "from": self.lead, "to": self.to,
                "need": block["need"], "until": block["until"], "default": block["default"],
                "source_ref": self.frame["source"], "revision": self.frame["revision"],
                "task": self.task, "room": self.frame["room"], "refs": [record_note],
                "at": self.frame["input"]["now"], "since": block["since"], "line": line,
                "repeat_hours": self.desk["repeat_hours"],
            }
            note = self.create("Held", ["desk", "held", origin], origin, {"desk": desk},
                               "relationship")
        self.refs.append(note)


def stuck(text):
    """A first line that says the Lead is stuck or blocked, not that it no longer is."""
    first = text.partition("\n")[0].lower()
    # A negative answer ("Blocked: no") differs from the reason ("Blocked: no reply yet").
    first = re.sub(r"\b(?:stuck|blocked)\s*[:?=-]\s*(?:no|not now|none|false)\s*(?=$|[.,;!?])",
                   " ", first)
    first = re.sub(r"\b(?:stuck|blocked)\s+(?:no\s+(?:more|longer)|any\s*more)\b", " ", first)
    for clause in re.split(r"[.;!?]|\bbut\b", first):
        match = re.search(r"\b(?:stuck|blocked)\b", clause)
        if match and not re.search(NEGATIVE, clause[:match.start()]):
            return True
    return False


def completed(record, data):
    """Count a completed turn (never a start) once against each block that saw it."""
    turn = data["turn"]
    if turn is None or not isinstance(data["first_line"], str):
        raise ValueError("a completed turn needs an id and first line")
    # Each block keeps the turns it counted, so a replayed turn counts once and a new
    # incident counts its own turns from its own Since.
    for block in record["active"].values():
        seen = block.setdefault("turns", [])
        if data["now"] >= block["since"] and turn not in seen:
            seen.append(turn)
            block["completed"] = len(seen)
    # A replay from before a clear line or unblock must not start or break a new streak.
    if record["active"] or data["now"] < record.get("last_after", 0):
        return
    if not stuck(data["first_line"]):
        if record["streak"]:
            record["last_after"] = data["now"]
            record["streak"] = None
        return
    streak = record["streak"] or {"incident": key("unfiled", data["task"], turn),
                                  "since": data["now"], "turns": []}
    if turn not in streak["turns"]:
        record["last_after"] = data["now"]
        streak["turns"].append(turn)
    record["streak"] = streak


def deadline(block, data):
    until = number(data["until"], "until")
    if "until" not in block or until <= block["until"]:
        return until
    # Refiling the same wait window at a later clock reading must not slide the deadline
    # forward. Only a reason (a newly explained need, or a reason given) can extend it.
    reason = data.get("reason", "").strip()
    if not reason and data["need"].strip() != block["need"].strip():
        reason = data["need"].strip()
    if not reason:
        if until - data["now"] <= block["until"] - block["since"]:
            return block["until"]
        raise ValueError("explain the renewed need to extend Until")
    if "extension" in block:
        raise ValueError("Until was extended once already")
    block["extension"] = {"from": block["until"], "until": until,
                          "reason": reason, "at": data["now"]}
    block.pop("expired", None)
    return until


def file_block(seat, record, data):
    active = record["active"]
    incident = str(data["incident"])
    filing = key(seat.frame["source"], seat.frame["revision"])
    closed = record["history"].get(incident)
    if closed and filing in closed["filings"]:
        return "already ended"
    if closed:
        raise ValueError("a new block needs a new incident")
    block = active.setdefault(incident, {"incident": data["incident"], "since": data["now"],
                                         "completed": 0, "filings": []})
    if filing in block["filings"] or data["now"] < block.get("filed", data["now"]):
        return "already filed"
    block["until"] = deadline(block, data)
    block.update({field: data[field] for field in ("what", "need", "from", "default")})
    if not block["need"] or not str(block["need"]).strip():
        raise ValueError("a block needs a non-empty need")
    waits = data["blocked_on"]
    if not isinstance(waits, list) or not all(map(vault_id, waits)):
        raise ValueError("blocked_on must be an array of task IDs")
    block["blocked_on"] = waits
    block["filed"] = data["now"]
    block["filings"].append(filing)
    record["streak"] = None
    return seat.report(block, active)


def unblock(seat, record, data):
    incident = str(data["incident"])
    if incident in record["history"]:
        return "already ended"
    if not data["end"].strip():
        raise ValueError("end note required")
    if incident not in record["active"]:
        raise ValueError("no active block for this incident")
    block = record["active"].pop(incident)
    block.update(end=data["end"], ended=data["now"])
    record["history"][incident] = block
    record["last_after"] = data["now"]
    return seat.report(block, record["active"])


def told(record, data):
    incident = str(data["incident"])
    if incident in record["history"]:
        return "already ended"
    if incident not in record["active"]:
        raise ValueError("no active block for this incident")
    return None


def expire(record, now):
    """Past Until, every answer for the piece carries its safe default until the block ends."""
    messages = []
    for block in record["active"].values():
        if now >= block["until"]:
            message = (f"{block['incident']} reached Until. Default: {block['default']}. "
                       "Silence grants no authority; keep the block until explicitly ended.")
            block.setdefault("expired", {"at": now, "message": message})
            messages.append(message)
    return messages


def alerts(seat, record, data, record_note):
    """Write the held line of each incident due now; a line that stands is never written twice."""
    if not seat.desk["enabled"]:
        return "desk off" if data["op"] == "tell" else None
    now = data["now"]
    asked = str(data["incident"]) if data["op"] == "tell" else None
    for name, block in record["active"].items():
        limit, minutes = seat.desk["block_turns"], seat.desk["block_minutes"]
        turns = block["completed"] >= limit
        elapsed = now - block["since"] >= minutes * 60_000
        if name == asked or turns or elapsed:
            line = (f"Held: {block['what']}; need {block['need']} from {block['from']}. "
                    f"Since {block['since']}; Until {block['until']}; default: {block['default']}.")
            seat.tell(block, line, record_note)
    streak = record["streak"]
    if streak and len(streak["turns"]) >= STUCK_LINES:
        # No filed deadline to infer. Ask for the missing record, not permission to proceed.
        missing = dict(streak, need="File the block and name what is needed", until=None,
                       default="Wait for an explicit decision")
        seat.tell(missing, "Held: two consecutive stuck turns without a block record.", record_note)
    return None


def process(seat, op):
    frame = seat.frame
    data = frame["input"]
    if op not in PHASES or op != data["op"] or frame["phase"] != PHASES[op]:
        raise ValueError("wrong operation or phase")
    number(data["now"], "now")
    if op in ("block", "tell", "unblock"):
        if type(data["incident"]) not in (str, int) or not str(data["incident"]).strip():
            raise ValueError("incident id required")
    seat.check_request()
    origin = key("kit.blocks", frame["place"], seat.task)
    note = seat.find(origin)
    if note:
        view = seat.call("notes.brief.view", {"note": note})
        if view["note"]["editor"] != seat.lead:
            raise ValueError("foreign edit of block observation")
        record = json.loads(view["text"])
    else:
        record = {"task": seat.task, "active": {}, "history": {}, "streak": None}
    before = encode(record)
    reasons = []
    if op == "block":
        reasons.append(file_block(seat, record, data))
    elif op == "unblock":
        reasons.append(unblock(seat, record, data))
    elif op == "after":
        completed(record, data)
    elif op == "tell":
        reasons.append(told(record, data))
    # Surfaced with whatever this frame answers, even when a later write is stopped.
    seat.notices.extend(expire(record, data["now"]))
    if before != encode(record):
        # Leave a signed observation of each transition, including the end note. Only
        # the held envelope is shared with Nyx. A retry names the same transition.
        title = "Block ended" if op == "unblock" else "Piece blocks"
        change = key(origin, frame["source"], frame["revision"])
        note = seat.create(title, ["kit-blocks", origin], change, record, "writer_only", note)
    if note:
        seat.refs.append(note)
    reasons.append(alerts(seat, record, data, note))
    return [reason for reason in reasons if reason]


def read_frame():
    """One JSON frame: answer as soon as it is whole, whether or not stdin is closed after it."""
    data = b""
    decoder = json.JSONDecoder()
    while chunk := os.read(0, 65536):
        data += chunk
        try:
            text = data.decode()
            frame, end = decoder.raw_decode(text.lstrip())
        except ValueError:
            continue
        if text.lstrip()[end:].strip():
            raise ValueError("one frame expected")
        return frame
    return json.loads(data)


def main():
    seat = None
    try:
        seat = Seat(read_frame())
        state, reasons = "done", process(seat, sys.argv[1])
    except Stopped as err:
        # Nothing more was released: never done, and a later frame can finish the work.
        state, reasons = "waiting", [f"stopped: {err}"]
    except Unsettled as err:
        state, reasons = ("unknown" if err.write else "waiting"), [str(err)]
    except (OSError, KeyError, ValueError, TypeError, AttributeError, IndexError) as err:
        state, reasons = "refused", [str(err) or type(err).__name__]
    except Exception as err:  # still one answer on stdout: the host reads nothing else
        released = seat is not None and seat.released > 0
        state, reasons = ("unknown" if released else "refused"), [type(err).__name__]
    notices = seat.notices if seat else []
    # Refs name released work, so only a done answer carries them.
    refs = seat.refs if seat and state == "done" else []
    print(encode({"state": state, "refs": refs, "reason": "; ".join(reasons + notices)}))


if __name__ == "__main__":
    main()
