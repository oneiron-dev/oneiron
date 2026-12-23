"""One NEXT-WAKE tick. The lead's plan is the request; Talk keeps its result.

The host supplies local card evidence, epoch seconds and a revision fence.
Only the read-only profile maps file keys to paths. This piece never takes
wakes, writes plans or waits for the predicate to change.
"""

import json
import os
import re
import select
import stat
import subprocess
import sys
import time

SCOPE = ("vault", "place", "room", "lead")
LAUNCH = {"ONEIRON_PROGRAM", "ONEIRON_AS", "ONEIRON_DOOR", "ONEIRON_KIT_PROFILE",
          "ONEIRON_CONTROL_FD"}
PREFIX = "NEXT-WAKE "
# A tick must also finish when the door or the control peer stops responding.
# This is an I/O bound, never the clock for the lead's at-most.
IO_TIMEOUT = 5
REPLY_BYTES = 4096
INVALID = (OSError, ValueError, KeyError, TypeError, AttributeError, IndexError,
           RecursionError, OverflowError)

# The host's frame and profile for this run; main() sets both.
frame = None
profile = None


def encode(value):
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":"))


def finish(state, reason, refs=None):
    print(encode({"state": state, "refs": refs or [], "reason": reason}))
    sys.exit()


def refuse(why, category="unavailable"):
    finish("refused", f"{category}: {why}")


def require(condition):
    if not condition:
        raise ValueError


def unique(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs))
    return result


def decode(text):
    # Neither a frame nor a plan may give two answers for the same field.
    return json.loads(text, object_pairs_hook=unique, parse_constant=invalid_number)


def invalid_number(value):
    raise ValueError


def read_profile():
    path = os.environ["ONEIRON_KIT_PROFILE"]
    require(os.path.isabs(path))
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        mode = os.fstat(stream.fileno()).st_mode
        require(stat.S_ISREG(mode) and not mode & 0o222)
        return decode(stream.read())


def call(verb, args, name=None):
    cmd = [os.environ["ONEIRON_PROGRAM"], "--as", os.environ["ONEIRON_AS"],
           "call", verb, "--place", encode(frame["place"]), "--args-stdin"]
    if name:
        cmd.extend(["--call", name])
    result = subprocess.run(cmd, input=encode(args).encode(), capture_output=True,
                            timeout=IO_TIMEOUT,
                            env={"ONEIRON_DOOR": os.environ["ONEIRON_DOOR"]})
    if result.returncode:
        refuse(verb)
    reply = decode(result.stdout)
    if reply["answer"] != "done":
        refuse(verb)
    receipt = reply["receipt"]
    require(receipt["end"] == "Applied" and receipt["verb"] == verb)
    require(receipt["place"] == frame["place"])
    require(receipt["actor"] == {"kind": "Person", "id": profile["actor"]})
    return reply["output"]


def local(row):
    # Reading a place can also show notes in narrower places.
    key = row["key"]
    require(key == {"table": "memory.entity", "key": list(bytes.fromhex(row["note"]))})
    seen = call("memory.read_row", key)
    require(seen["key"] == key and seen["row"]["stamp"]["who"] == row["writer"])
    return seen["row"]["place"] == frame["place"]


def identifier(value):
    return isinstance(value, str) and re.fullmatch("01[0-9a-f]{64}", value)


def label(value):
    return (isinstance(value, str) and value.strip() and value.isprintable()
            and value not in (".", "..") and "/" not in value and "\\" not in value)


def moment(value):
    return type(value) is int and 0 <= value < 2**64


def predicate(data):
    if not isinstance(data, dict) or data.get("room") != frame["room"]:
        return False
    if not label(data.get("unit")) or not moment(data.get("expires")):
        return False
    if not moment(data.get("at_most", 0)):
        return False
    keys = data.keys() - {"room", "unit", "expires", "at_most"}
    if keys == {"file"}:
        return label(data["file"]) and data["file"] in profile["files"]
    if keys != {"cards"}:
        return False
    cards = data["cards"]
    evidence = frame["input"]["cards"]
    return (isinstance(cards, list) and cards
            and all(label(c) and c in evidence for c in cards)
            and len(set(cards)) == len(cards))


def request(row):
    if row["writer"] != frame["lead"] or row["editor"] != frame["lead"]:
        return None
    if row["kind"] != "plan" or row["tags"] != ["wait"] or row["status"] != "Active":
        return None
    if not identifier(row["pin"]) or not local(row):
        return None
    view = call("notes.brief.view", {"note": row["note"]})
    if view["note"]["pin"] != row["pin"]:
        refuse("note changed during read", "stale")
    try:
        data = decode(view["text"])
    except (ValueError, RecursionError):
        return None
    return data if predicate(data) else None


def check_scope():
    require(call("vault.read", None)["vault"] == frame["vault"])
    rooms = call("scope.read_rooms", None)
    # An entry may also carry the room's kind, title and status.
    require(any(r["room"] == frame["room"] and r["place"] == frame["place"]
                and r["in_now"] is True for r in rooms))
    roster = call("scope.read_roster", {"of": frame["room"], "labels": False,
                                        "within": {"from": None, "until": None}})
    members = {m["who"] for m in roster["members"] if m["in_now"] is True}
    require({frame["lead"], profile["actor"]} <= members)


def current():
    check_scope()
    rows = call("notes.list", {"kind": "plan", "tag": "wait"})
    now = frame["input"]["now"]
    # Notes lists the newest request first. An unrelated or invalid note
    # does not supersede the lead's last valid wait for this unit.
    for index, row in enumerate(rows):
        if row["note"] != frame["source"]:
            continue
        if row["pin"] != frame["revision"]:
            refuse("revision changed", "stale")
        if row["status"] != "Active":
            refuse("source not current", "stale")
        data = request(row)
        if not data:
            refuse("invalid or unapproved request")
        if now >= data["expires"]:
            refuse("request expired", "stale")
        for newer in rows[:index]:
            other = request(newer)
            if other and other["unit"] == data["unit"]:
                refuse("newer NEXT-WAKE for this unit", "replaced")
        return data
    refuse("source not current", "stale")


def control_fd():
    value = os.environ["ONEIRON_CONTROL_FD"]
    require(re.fullmatch("[0-9]+", value))
    fd = int(value)
    require(stat.S_ISSOCK(os.fstat(fd).st_mode))
    return fd


def check_stop(data):
    if data.strip() == b"stop":
        finish("waiting", "stopped by host")
    require(not data.strip())


def permit():
    message = f"go {frame['source']}\n".encode()
    fd = control_fd()
    require(os.write(fd, message) == len(message))
    # The host can keep the socket open. Accept one JSON pin, bare or
    # newline-terminated, even when split across writes. Never accept a
    # valid prefix of a different reply or wait forever for its suffix.
    until = time.monotonic() + IO_TIMEOUT
    answer = b""
    while len(answer) < REPLY_BYTES:
        if not select.select([fd], [], [], max(0, until - time.monotonic()))[0]:
            refuse("control timed out")
        chunk = os.read(fd, REPLY_BYTES - len(answer))
        if not chunk:
            finish("waiting", "host did not confirm revision")
        answer += chunk
        line, newline, rest = answer.partition(b"\n")
        if line.strip() == b"stop":
            finish("waiting", "stopped by host")
        try:
            revision = decode(line)
        except json.JSONDecodeError:
            if newline:
                raise
            continue
        check_stop(rest)
        if revision != frame["revision"]:
            refuse("host revision changed", "stale")
        return fd
    refuse("oversized control reply")


def arrived(path):
    # Walk only the approved path. Do not follow links, even in a parent,
    # or open the final object (it may be a FIFO).
    parts = path.split("/")[1:]
    flags = os.O_PATH | os.O_DIRECTORY | os.O_NOFOLLOW
    parent = os.open("/", flags)
    try:
        for part in parts[:-1]:
            child = os.open(part, flags, dir_fd=parent)
            os.close(parent)
            parent = child
        info = os.stat(parts[-1], dir_fd=parent, follow_symlinks=False)
    except FileNotFoundError:
        return False
    finally:
        os.close(parent)
    if not stat.S_ISREG(info.st_mode):
        refuse("not a regular file")
    return True


def reason(data):
    if "cards" in data:
        ended = sum(frame["input"]["cards"][c] for c in data["cards"])
        if ended == len(data["cards"]):
            return "all cards ended"
        pending = f"{ended} of {len(data['cards'])} cards ended"
    else:
        if arrived(profile["files"][data["file"]]):
            return "file arrived"
        pending = "file not yet present"
    if "at_most" in data and frame["input"]["now"] >= data["at_most"]:
        return "at-most reached"
    finish("waiting", pending)


def result_text(data, why):
    target = "file: " + data["file"] if "file" in data else "cards: " + ", ".join(data["cards"])
    # The first line is the useful part even in a short room preview. Keep
    # the request identity independent of the clock and the current head.
    return f"{PREFIX}{data['unit']}: {why} ({target})\n{data['name']}"


def delivered(turn, data):
    row = turn["row"]
    if turn["end"] != "Complete" or row["author"] != profile["actor"]:
        return None
    if row["room"] != frame["room"] or row["addressed_to"] != [frame["lead"]]:
        return None
    # Talk may split the single part into several messages.
    text = "".join(m["text"] or "" for m in turn["messages"])
    if not text.endswith("\n" + data["name"]):
        return None
    reasons = ["file arrived" if "file" in data else "all cards ended"]
    if "at_most" in data:
        reasons.append("at-most reached")
    for why in reasons:
        if text == result_text(data, why):
            return why
    refuse("source already answered for a different request", "stale")


def delivery(data):
    after = None
    seen = set()
    while True:
        page = call("talk.read.room", {"room": frame["room"], "after": after, "rows": None})
        for turn in page["turns"]:
            why = delivered(turn, data)
            if why:
                return turn["turn"], why
        cursor = page["next_after"]
        if cursor is None:
            data["head"] = page.get("head")
            return None, None
        # RoomAfter also carries the moment. A turn id is sufficient for after.
        after = cursor["turn"] if isinstance(cursor, dict) else cursor
        require(isinstance(after, str) and after and after not in seen)
        seen.add(after)


def post(data, why):
    placing = {"room": frame["room"], "head": data["head"], "thread": None, "answers": None,
               "addressed": [{"Person": frame["lead"]}], "once_for": None, "continues": None,
               "regenerates": None, "started_session": None}
    text = result_text(data, why)
    args = {"placing": placing, "parts": [{"text": text, "quote": None}], "end": "Complete"}
    try:
        result = call("talk.turn.post", args, data["name"])
        require(result["end"] == "Complete" and identifier(result["turn"]))
    except (*INVALID, subprocess.TimeoutExpired):
        # An interrupted write can have committed. Look for it on the next tick.
        finish("unknown", "post outcome unavailable")
    finish("done", why, [result["turn"]])


def tick():
    current()
    fd = permit()
    # The host may have paused, or the lead changed or superseded the
    # request while we were asking. Never release the pre-fence snapshot.
    data = current()
    data["name"] = PREFIX + frame["source"]
    posted, why = delivery(data)
    if select.select([fd], [], [], 0)[0]:
        check_stop(os.read(fd, REPLY_BYTES))
    if read_profile() != profile:
        refuse("host profile changed", "stale")
    if posted:
        # A file can disappear and a card reopen after the result was sent.
        finish("done", why, [posted])
    post(data, reason(data))


def main():
    global frame, profile
    try:
        frame = decode(sys.stdin.buffer.read())
        require(sys.argv[1:] == ["tick"] and frame["phase"] == "tick")
        require(frame.keys() == {*SCOPE, "phase", "source", "revision", "settings", "input"})
        require(all(identifier(frame[k]) for k in ("vault", "lead", "room", "source", "revision")))
        require(isinstance(frame["place"], dict) and frame["settings"] == {})
        host = frame["input"]
        require(host.keys() == {"now", "cards"} and moment(host["now"]))
        require(isinstance(host["cards"], dict))
        require(all(label(c) and type(v) is bool for c, v in host["cards"].items()))
        # CPython may set LC_CTYPE itself when starting with an empty locale.
        require(os.environ.keys() - {"LC_CTYPE"} == LAUNCH)
        require(os.environ.get("LC_CTYPE", "C.UTF-8") == "C.UTF-8")
        control_fd()
        require(os.path.isabs(os.environ["ONEIRON_PROGRAM"]))
        require(os.environ["ONEIRON_AS"] and os.environ["ONEIRON_DOOR"])
        profile = read_profile()
        require(profile.keys() == {"actor", "files"} and identifier(profile["actor"]))
        for key, path in profile["files"].items():
            require(label(key) and isinstance(path, str) and os.path.isabs(path))
            require("\0" not in path and not {"", ".", ".."}.intersection(path.split("/")[1:]))
        tick()
    except subprocess.TimeoutExpired:
        refuse("door timed out")
    except INVALID:
        refuse("invalid request or evidence unavailable")


if __name__ == "__main__":
    main()
