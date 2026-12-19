"""House knowledge for an enrolled lead, read only: shared Notes and exported memory files.

`python3 -I tools/house/kit/library.py OP` reads one frame {vault, place, room, lead, phase,
source, revision, settings, input} on standard input (phase "read", settings {}) and prints one
line {state, refs, reason} on standard output; the exit code is 0 whatever the state. OP is:

  list           input {}: the shared Note the frame pins, [{id, pin}]
  open           input {}: that Note with its clean text, [{id, pin, text}]
  search_memory  input {query}: [{path}] of every exported file that holds each word of the
                 query as a whole word (in any case), in path order
  read_memory    input {path}: [{path, text}] of one file, the path strictly relative to the
                 exports

The source is a shared Note: an observation the profile's writer created at exactly the
profile's place; the revision is its current pin. A stale, archived or missing source serves
nothing. The launch gives five variables and the piece reads no other: ONEIRON_PROGRAM (the
linked program, run by its absolute path), ONEIRON_DOOR, ONEIRON_AS, ONEIRON_CONTROL_FD (a duplex
socket; it may be descriptor 2, so the piece never writes a diagnostic) and ONEIRON_KIT_PROFILE (a
read-only JSON file: vault, place, room, lead, reader, writer, exports, policy, audits). Every
path comes from the profile; neither the frame nor its input can name one.

The policy file is read again for every read: missing or invalid, it serves nothing. Its
never_serve names (an exported file's relative path, a folder of them, or a shared Note's title)
are withheld before anything is matched, counted or looked up, unless its exceptions name the
reader the door proved on every call of this run. A line that holds an exclude_lines marker is
cut from a text before the text is matched or served. A withheld, missing, escaping or linked
path all read alike.

A read is worked out, the host is asked on the control descriptor (`go <source>`), and the read
is worked out again and served only when the host answered the frame's revision as JSON. Once
the profile is loaded, every read, served or refused, appends one line to both audit files; a
line holds the op, the scope's ids and the outcome, never a query, a path, a title or a text.
"""

import json
import os
import posixpath
import re
import select
import stat
import subprocess
import sys
import time

OPS = ("list", "open", "search_memory", "read_memory")
FRAME = frozenset({"vault", "place", "room", "lead", "phase", "source", "revision", "settings",
                   "input"})
PROFILE = frozenset({"vault", "place", "room", "lead", "reader", "writer", "exports", "policy",
                     "audits"})
POLICY = frozenset({"never_serve", "exceptions", "exclude_lines"})
SCOPE = ("vault", "place", "room", "lead")
INPUT = {"list": set(), "open": set(), "search_memory": {"query"}, "read_memory": {"path"}}
IDENTIFIER = re.compile(r"01[0-9a-f]{64}")
DESCRIPTOR = re.compile(r"[0-9]{1,9}")
LINE = re.compile(r"[^\n]*\n|[^\n]+")
FOLDER = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
FILE = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC
AUDIT = os.O_WRONLY | os.O_APPEND | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC
DATA_BYTES = 1 << 20
DOOR_SECONDS = 20
CONTROL_SECONDS = 5
CONTROL_BYTES = 4096
# A whole JSON answer with no line end yet: wait this long for more, so that an answer cut
# across two writes is never taken for its first part.
SETTLE_SECONDS = 0.2
# Withheld, missing, escaping and linked paths, and a Note that is not a shared one: one answer.
NOT_FOUND = "not-found"


class Refused(Exception):
    """A read that ends unserved. Its reason is a fixed word that quotes nothing it was given."""

    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason="invalid-request"):
    if not condition:
        raise Refused(reason)


def unique(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("a field given twice")
    return fields


def no_constant(name):
    raise ValueError(name)


def decode(data):
    return json.loads(data, object_pairs_hook=unique, parse_constant=no_constant)


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)


def same(left, right):
    # JSON equality with no conversion: 1, 1.0, true and "1" are four values.
    return encode(left) == encode(right)


def identifier(value):
    return isinstance(value, str) and IDENTIFIER.fullmatch(value) is not None


def absolute(value):
    """An absolute path with no NUL and no `.` or `..` part."""
    return (isinstance(value, str) and value.startswith("/") and "\0" not in value
            and not {".", ".."} & set(value.split("/")))


def texts(value):
    """A list of non-empty strings."""
    return isinstance(value, list) and all(isinstance(item, str) and item for item in value)


def read_bounded(path, reason, read_only=False):
    """A regular file's JSON, opened without following a link at its name. A file that no one
    may read is unreadable whoever runs the piece, even a user whom permissions do not stop."""
    try:
        with os.fdopen(os.open(path, FILE), "rb") as stream:
            mode = os.fstat(stream.fileno()).st_mode
            require(stat.S_ISREG(mode) and mode & 0o444, reason)
            require(not (read_only and mode & 0o222), reason)
            data = stream.read(DATA_BYTES + 1)
    except OSError:
        raise Refused(reason) from None
    require(len(data) <= DATA_BYTES, reason)
    try:
        return decode(data)
    except (ValueError, RecursionError):
        raise Refused(reason) from None


def load_profile():
    path = os.environ.get("ONEIRON_KIT_PROFILE", "")
    require(absolute(path), "invalid-launch")
    profile = read_bounded(path, "invalid-launch", read_only=True)
    require(isinstance(profile, dict) and profile.keys() == PROFILE, "invalid-launch")
    ids = ("vault", "room", "lead", "reader", "writer")
    require(all(identifier(profile[key]) for key in ids), "invalid-launch")
    require(isinstance(profile["place"], dict), "invalid-launch")
    require(absolute(profile["exports"]) and absolute(profile["policy"]), "invalid-launch")
    audits = profile["audits"]
    require(isinstance(audits, list) and len(audits) == 2 and all(map(absolute, audits)),
            "invalid-launch")
    # Two audit files of their own: neither is the other, nor the policy.
    files = {posixpath.normpath(path) for path in (*audits, profile["policy"])}
    require(len(files) == 3, "invalid-launch")
    return profile


def load_policy(path):
    policy = read_bounded(path, "policy-unavailable")
    require(isinstance(policy, dict) and policy.keys() == POLICY, "policy-unavailable")
    exceptions = policy["exceptions"]
    require(texts(policy["never_serve"]) and texts(policy["exclude_lines"]), "policy-unavailable")
    require(isinstance(exceptions, dict) and all(map(texts, exceptions.values())),
            "policy-unavailable")
    return policy


def withheld_names(policy, reader):
    """The never_serve names withheld from this reader: each whose exceptions do not name it."""
    return [name for name in policy["never_serve"]
            if reader not in policy["exceptions"].get(name, [])]


def withheld(name, names):
    """Whether a relative path or a title is a withheld name, or lies in a folder of one."""
    for entry in names:
        for form in (entry, posixpath.normpath(entry)):
            if name == form or name.startswith(form + "/"):
                return True
    return False


def clean(text, markers):
    """The text without each line that holds a marker; every other line as it was."""
    return "".join(line for line in LINE.findall(text) if not any(m in line for m in markers))


def matcher(query):
    """Whether a text holds every word of the query as a whole word, in any case."""
    patterns = [re.compile(r"(?<!\w)" + re.escape(word) + r"(?!\w)", re.IGNORECASE)
                for word in query.split()]
    return lambda text: all(pattern.search(text) for pattern in patterns)


def operation():
    require(len(sys.argv) == 2 and sys.argv[1] in OPS, "invalid-launch")
    return sys.argv[1]


def check_launch():
    """The linked program, the door, the key folder and the control descriptor of the launch."""
    program = os.environ.get("ONEIRON_PROGRAM", "")
    door = os.environ.get("ONEIRON_DOOR", "")
    seat = os.environ.get("ONEIRON_AS", "")
    number = os.environ.get("ONEIRON_CONTROL_FD", "")
    require(absolute(program) and door and seat, "invalid-launch")
    # A plain number, neither the frame's standard input nor the reply's standard output.
    require(DESCRIPTOR.fullmatch(number) and int(number) > 1, "invalid-launch")
    try:
        duplex = stat.S_ISSOCK(os.fstat(int(number)).st_mode)
    except OSError:
        duplex = False
    require(duplex, "invalid-launch")
    return program, door, seat, int(number)


def read_frame(op, profile, data):
    require(len(data) <= DATA_BYTES)
    try:
        frame = decode(data)
    except (ValueError, RecursionError):
        raise Refused("invalid-request") from None
    require(isinstance(frame, dict) and frame.keys() == FRAME)
    require(frame["phase"] == "read" and same(frame["settings"], {}))
    ids = ("vault", "room", "lead", "source", "revision")
    require(all(identifier(frame[key]) for key in ids))
    require(all(same(frame[key], profile[key]) for key in SCOPE))
    given = frame["input"]
    require(isinstance(given, dict) and given.keys() == INPUT[op])
    if op == "search_memory":
        require(isinstance(given["query"], str) and given["query"].split())
    if op == "read_memory":
        require(isinstance(given["path"], str))
    return frame


class Control:
    """The host's fence: `go <source>` goes out; the read goes on only at the frame's revision."""

    def __init__(self, fd, frame):
        self.fd = fd
        self.request = f"go {frame['source']}\n".encode()
        self.revision = frame["revision"]

    def release(self):
        try:
            data = self.request
            while data:
                data = data[os.write(self.fd, data):]
            answer = self.answer()
        except OSError:
            raise Refused("not-released") from None
        line, _, rest = answer.partition(b"\n")
        if b"stop" in (line.strip(), rest.strip()):
            raise Refused("stopped")
        # One line and nothing after it: a second answer never rides on the first.
        require(not rest.strip(), "not-released")
        try:
            value = decode(line)
        except (ValueError, RecursionError):
            raise Refused("not-released") from None
        require(same(value, self.revision), "stale")

    def answer(self):
        """The host's answer: read until a line ends, the host hangs up or a bare one settles."""
        until = time.monotonic() + CONTROL_SECONDS
        data = b""
        while b"\n" not in data and len(data) <= CONTROL_BYTES:
            if data.strip() == b"stop":
                return data
            whole = complete(data)
            wait = until - time.monotonic()
            if whole:
                wait = min(wait, SETTLE_SECONDS)
            if wait <= 0 or not select.select([self.fd], [], [], wait)[0]:
                require(whole, "not-released")
                return data
            chunk = os.read(self.fd, CONTROL_BYTES + 1 - len(data))
            if not chunk:
                return data
            data += chunk
        return data

    def still(self):
        """Nothing from the host since it released this read: a stop now withdraws it."""
        try:
            if not select.select([self.fd], [], [], 0)[0]:
                return
            data = os.read(self.fd, CONTROL_BYTES).strip()
        except OSError:
            raise Refused("not-released") from None
        if data == b"stop":
            raise Refused("stopped")
        require(not data, "not-released")


def complete(data):
    """Whether bytes are one whole JSON value."""
    try:
        decode(data)
    except (ValueError, RecursionError):
        return False
    return True


class Door:
    """Calls through the linked program under the launch's key; each must prove the reader."""

    def __init__(self, launch, profile):
        self.program, self.door, self.seat, _ = launch
        self.place = profile["place"]
        self.actor = {"kind": "Person", "id": profile["reader"]}

    def call(self, verb, args=None):
        command = [self.program, "--as", self.seat, "call", verb, "--place", encode(self.place),
                   "--args-stdin"]
        try:
            # The door alone in its environment; nothing of the program may reach descriptor 2.
            result = subprocess.run(command, input=encode(args).encode(), stdout=subprocess.PIPE,
                                    stderr=subprocess.DEVNULL, env={"ONEIRON_DOOR": self.door},
                                    timeout=DOOR_SECONDS, check=False)
            reply = decode(result.stdout)
        except (OSError, ValueError, RecursionError, subprocess.SubprocessError):
            raise Refused("unavailable") from None
        require(result.returncode == 0 and reply["answer"] == "done", "unavailable")
        receipt = reply["receipt"]
        require(receipt["verb"] == verb and receipt["end"] == "Applied", "unavailable")
        # The reader the exceptions name is the one the door proved, never one a string claims.
        require(same(receipt["actor"], self.actor) and same(receipt["place"], self.place),
                "not-authorized")
        return reply["output"]


def shared(note, frame, profile):
    """Whether a listed Note is the source as a shared one: an observation of the writer alone."""
    writer = profile["writer"]
    return (note["note"] == frame["source"] and note["kind"] == "observation"
            and note["writer"] == writer and note["editor"] == writer)


def subject(door, frame, profile):
    """The source as notes.list shows it, before its place or its text is looked up."""
    notes = door.call("notes.list", {"kind": "observation"})
    found = [note for note in notes if note["note"] == frame["source"]]
    require(len(found) == 1 and shared(found[0], frame, profile), NOT_FOUND)
    return found[0]


def current(door, note, frame, profile):
    """The source stands at exactly the profile's place, live, at the frame's revision."""
    # A call at a place also shows the notes of the places inside it.
    row = door.call("memory.read_row", note["key"])["row"]
    require(same(row["place"], profile["place"]), NOT_FOUND)
    require(note["status"] == "Active" and same(note["pin"], frame["revision"]), "stale")


def read_note(op, door, frame, profile, policy):
    names = withheld_names(policy, profile["reader"])
    note = subject(door, frame, profile)
    require(not withheld(note["title"], names), NOT_FOUND)
    current(door, note, frame, profile)
    if op == "list":
        return [{"id": note["note"], "pin": note["pin"]}]
    view = door.call("notes.brief.view", {"note": note["note"]})
    seen = view["note"]
    require(shared(seen, frame, profile) and not withheld(seen["title"], names), NOT_FOUND)
    require(seen["status"] == "Active" and same(seen["pin"], frame["revision"]), "stale")
    require(isinstance(view["text"], str), "unavailable")
    return [{"id": seen["note"], "pin": seen["pin"],
             "text": clean(view["text"], policy["exclude_lines"])}]


def own_files(profile):
    """The (device, inode) of the profile, the policy and the audits: never served from exports."""
    own = set()
    for path in (os.environ["ONEIRON_KIT_PROFILE"], profile["policy"], *profile["audits"]):
        try:
            info = os.stat(path)
        except OSError:
            continue
        own.add((info.st_dev, info.st_ino))
    return own


def open_root(path):
    """The exports folder, reached from / without following a link."""
    fd = os.open("/", FOLDER)
    try:
        for part in path.split("/"):
            if part:
                child = os.open(part, FOLDER, dir_fd=fd)
                os.close(fd)
                fd = child
    except BaseException:
        os.close(fd)
        raise
    return fd


def opened(folder, name, info, flags):
    """An entry found by lstat, opened without following a link; None if it was swapped."""
    fd = os.open(name, flags, dir_fd=folder)
    if os.path.samestat(info, os.fstat(fd)):
        return fd
    os.close(fd)
    return None


def read_text(folder, name, info, own):
    """A regular file's whole UTF-8 text; None for anything else or for one of the piece's own."""
    if not stat.S_ISREG(info.st_mode) or (info.st_dev, info.st_ino) in own:
        return None
    fd = opened(folder, name, info, FILE)
    if fd is None:
        return None
    with os.fdopen(fd, "rb") as stream:
        data = stream.read()
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return None


def visit(folder, prefix, raw, names, own):
    """One listed name: ("folder", fd, path), ("file", text, path) or None to skip it."""
    try:
        path = prefix + os.fsencode(raw).decode("utf-8")
    except UnicodeDecodeError:
        return None
    # Withheld before it is looked up; a link is never followed, to a file or to a folder.
    if withheld(path, names):
        return None
    try:
        info = os.lstat(raw, dir_fd=folder)
        if stat.S_ISDIR(info.st_mode):
            fd = opened(folder, raw, info, FOLDER)
            return None if fd is None else ("folder", fd, path)
        text = read_text(folder, raw, info, own)
    except OSError:
        return None
    return None if text is None else ("file", text, path)


def listing(folder):
    """The names in a folder; none when it cannot be listed."""
    try:
        return os.listdir(folder)
    except OSError:
        return []


def exported(root, names, own, matches):
    """The path of each file under the exports that may be read and matches, in path order."""
    found = []
    pending = [(os.dup(root), "")]
    try:
        while pending:
            folder, prefix = pending.pop()
            try:
                for raw in listing(folder):
                    kind, value, path = visit(folder, prefix, raw, names, own) or (None,) * 3
                    if kind == "folder":
                        pending.append((value, path + "/"))
                    elif kind == "file" and matches(value):
                        found.append(path)
            finally:
                os.close(folder)
    finally:
        for folder, _ in pending:
            os.close(folder)
    return sorted(found)


def parts_of(path):
    """A strictly relative POSIX path's parts as bytes; None for any other path."""
    parts = path.split("/")
    if "\0" in path or any(part in ("", ".", "..") for part in parts):
        return None
    try:
        return [part.encode("utf-8") for part in parts]
    except UnicodeEncodeError:
        return None


def read_file(root, path, names, own):
    """One exported file's text. Every path that cannot be served is refused alike."""
    parts = parts_of(path)
    require(parts is not None and not withheld(path, names), NOT_FOUND)
    folder = os.dup(root)
    try:
        for part in parts[:-1]:
            child = os.open(part, FOLDER, dir_fd=folder)
            os.close(folder)
            folder = child
        text = read_text(folder, parts[-1], os.lstat(parts[-1], dir_fd=folder), own)
    except OSError:
        text = None
    finally:
        os.close(folder)
    require(text is not None, NOT_FOUND)
    return text


def read_memory(op, door, frame, profile, policy):
    current(door, subject(door, frame, profile), frame, profile)
    names = withheld_names(policy, profile["reader"])
    markers = policy["exclude_lines"]
    own = own_files(profile)
    try:
        root = open_root(profile["exports"])
    except OSError:
        raise Refused("unavailable") from None
    try:
        if op == "search_memory":
            words = matcher(frame["input"]["query"])
            # Matched in the clean text alone: a word on a cut line is never found.
            found = exported(root, names, own, lambda text: words(clean(text, markers)))
            return [{"path": path} for path in found]
        path = frame["input"]["path"]
        return [{"path": path, "text": clean(read_file(root, path, names, own), markers)}]
    finally:
        os.close(root)


def work_out(op, frame, profile, launch):
    """The refs of one read, from the policy as it is now and the door's answers."""
    policy = load_policy(profile["policy"])
    door = Door(launch, profile)
    require(same(door.call("vault.read")["vault"], profile["vault"]), "not-authorized")
    if op in ("list", "open"):
        return read_note(op, door, frame, profile, policy)
    return read_memory(op, door, frame, profile, policy)


def serve(context, profile, data):
    op = operation()
    context["op"] = op
    launch = check_launch()
    frame = read_frame(op, profile, data)
    context.update(source=frame["source"], revision=frame["revision"])
    # A read refused here is refused before the host is asked anything.
    work_out(op, frame, profile, launch)
    control = Control(launch[3], frame)
    control.release()
    # Never serve what was worked out before the fence: the policy, the Note and the files may
    # all have changed while the host decided.
    refs = work_out(op, frame, profile, launch)
    control.still()
    return refs


def audit(profile, context, state, reason, served):
    """One line appended to each audit file; whether both took it."""
    record = {"piece": "library", "at": time.time_ns() // 1_000_000, "op": context.get("op"),
              "reader": profile["reader"], "lead": profile["lead"], "room": profile["room"],
              "source": context.get("source"), "revision": context.get("revision"),
              "state": state, "reason": reason, "served": served}
    line = (encode(record) + "\n").encode()
    taken = 0
    for path in profile["audits"]:
        try:
            fd = os.open(path, AUDIT, 0o600)
        except OSError:
            continue
        try:
            if stat.S_ISREG(os.fstat(fd).st_mode) and os.write(fd, line) == len(line):
                taken += 1
        except OSError:
            pass
        finally:
            os.close(fd)
    return taken == len(profile["audits"])


def main():
    # The control descriptor may be descriptor 2: nothing of Python's own may ever reach it.
    sys.stderr = open(os.devnull, "w")
    profile, context = None, {}
    try:
        # The whole frame first, so that the host's write of it never fails.
        data = sys.stdin.buffer.read(DATA_BYTES + 1)
        profile = load_profile()
        state, refs, reason = "done", serve(context, profile, data), "ok"
    except Refused as refusal:
        state, refs, reason = "refused", [], refusal.reason
    except Exception:
        # Whatever else went wrong: one refusal that quotes none of it.
        state, refs, reason = "refused", [], "unavailable"
    if profile is not None and not audit(profile, context, state, reason, len(refs)):
        if state == "done":
            # A read that both audit files do not hold is not served.
            state, refs, reason = "refused", [], "audit-unavailable"
            audit(profile, context, state, reason, 0)
    sys.stdout.write(encode({"state": state, "refs": refs, "reason": reason}) + "\n")
    sys.stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main())
