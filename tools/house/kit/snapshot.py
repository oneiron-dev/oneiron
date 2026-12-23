"""Carry a lead's kit files into private vault Notes, and render them back.

`snapshot` reconciles the files of the kit profile's approved roots into the lead's
private pages, then publishes ONE writer-only manifest Note last. `handback` renders
the latest vault revision of every page the newest complete manifest tracks into an
empty folder: one numbered folder per root, in the order of the manifest's roots.

Entries are keyed by (absolute approved root, name inside it), so two roots with one
basename never share a page. `input.seat` must select one of these roots. A link
inside a root is recorded as skipped and never followed: entries are classified by
lstat, and folders and files are opened with O_NOFOLLOW. Before each outward
write (a page, the manifest, a handback file) the piece asks the host on the
control descriptor and goes on only at the frame's revision, so a stop leaves the
previous manifest the newest complete one. A file and its page that both changed
since that manifest are a conflict: nothing is written and both copies stay.
"""

import hashlib
import json
import os
import re
import stat
import subprocess
import sys
from contextlib import ExitStack
from datetime import datetime, timezone
from pathlib import Path

FIELDS = frozenset("vault place room lead phase source revision settings input".split())
PHASES = {"snapshot": "request", "handback": "read"}
IDENTIFIER = re.compile(r"01[0-9a-f]{64}")
DESCRIPTOR = re.compile(r"[1-9][0-9]{0,8}")
CONTROL_LINE_BYTES = 1024
FOLDER = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
FILE = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC
# A resident can move in before these packs are installed.
OPTIONAL = {"tasks.list", "talk.read.asks"}


class Refused(Exception):
    def __init__(self, reason, refs=()):
        super().__init__(reason)
        self.refs = list(refs)


def require(condition, reason):
    if not condition:
        raise Refused(reason)


SURROGATE = re.compile(r"[\ud800-\udfff]")


def sanitize(text):
    return SURROGATE.sub("\ufffd", text)


def encode(value):
    text = json.dumps(value, allow_nan=False, ensure_ascii=False, sort_keys=True,
                      separators=(",", ":"))
    text.encode()
    return text


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def identifier(value):
    return isinstance(value, str) and IDENTIFIER.fullmatch(value) is not None


def reference(note):
    require(note["pin"] is not None, "note has no single pin")
    return {"note": note["note"], "pin": note["pin"]}


class Control:
    """The host's fence: ask before each outward write, go on only at the frame's revision."""

    def __init__(self, frame):
        # The request is one line: validate the source before a byte is written.
        require(identifier(frame["source"]) and identifier(frame["revision"]),
                "need the charter's note and pin")
        number = os.environ["ONEIRON_CONTROL_FD"]
        # A plain number, and not the frame's stdin or the reply's stdout.
        require(DESCRIPTOR.fullmatch(number) and int(number) > 1, "invalid control descriptor")
        try:
            duplex = stat.S_ISSOCK(os.fstat(int(number)).st_mode)
        except OSError:
            duplex = False
        require(duplex, "control is not a duplex socket")
        self.stream = os.fdopen(int(number), "r+b", buffering=0)
        self.request = f"go {frame['source']}\n".encode()
        self.revision = encode(frame["revision"])

    def release(self):
        try:
            sent = self.stream.write(self.request)
            line = self.stream.readline(CONTROL_LINE_BYTES)
        except OSError:
            raise Refused("stopped") from None
        # A bare stop, EOF, or a line cut short by EOF: halt before the write.
        if sent != len(self.request) or line == b"stop\n" or not line.endswith(b"\n"):
            raise Refused("stopped")
        try:
            answer = encode(json.loads(line))
        except ValueError:
            raise Refused("invalid control answer") from None
        require(answer == self.revision, "charter revision changed")


class Vault:
    """The lead's own seat: every call goes through the linked program with the lead's key."""

    def __init__(self, frame, control, seat):
        self.frame = frame
        self.control = control
        self.seat = seat
        self.unavailable = []
        self.carried_paths = {}
        self.program = os.environ["ONEIRON_PROGRAM"]
        self.key = os.environ["ONEIRON_AS"]
        self.env = {"ONEIRON_DOOR": os.environ["ONEIRON_DOOR"]}
        require(os.path.isabs(self.program) and self.env["ONEIRON_DOOR"] and self.key.strip(),
                "need the linked program, door and lead key")
        status = self.invoke(["status"])
        require(status["vault"] == frame["vault"] and frame["lead"] != status["first_person"],
                "need a non-Owner lead in this vault")
        self.machine = status["machine"]
        rooms = self.call("scope.read_rooms")
        require(any(r["room"] == frame["room"] and r["place"] == frame["place"] and r["in_now"]
                    for r in rooms), "not the lead's room here")
        notes = self.call("notes.list", {"kind": None, "tag": None, "about": None, "count": None})
        self.mine = {n["note"]: n for n in notes if n["writer"] == frame["lead"]}
        source = self.mine.get(frame["source"])
        require(source and "charter" in source["tags"] and source["pin"] == frame["revision"],
                "not the lead's current charter pin")
        require(self.row(source)["place"] == frame["place"], "charter from another place")

    def invoke(self, command, args=None):
        # The linked program by its absolute path, with the door alone in its environment.
        result = subprocess.run([self.program, *command], env=self.env,
                                input=encode(args).encode(), capture_output=True)
        reply = json.loads(result.stdout)
        if result.returncode and reply.get("data", {}).get("word") == "gate.no_such_verb":
            return None
        require(result.returncode == 0, "door call refused")
        return reply

    def call(self, verb, args=None):
        place = self.frame["place"]
        reply = self.invoke(["--as", self.key, "call", verb, "--place", encode(place),
                             "--args-stdin"], args)
        # Only a missing verb means no such table: never suppress a permission error.
        if reply is None and verb in OPTIONAL:
            self.unavailable.append(verb)
            return None
        require(reply is not None and reply["answer"] == "done", f"{verb} not done")
        receipt = reply["receipt"]
        require(receipt["machine"] == self.machine and receipt["place"] == place
                and receipt["verb"] == verb, "unexpected receipt")
        require(receipt["actor"] == {"kind": "Person", "id": self.frame["lead"]},
                "not the lead's key")
        return reply["output"]

    def write(self, verb, args):
        self.control.release()
        return self.call(verb, args)

    def row(self, note):
        return self.call("memory.read_row", note["key"])["row"]

    def private(self, note):
        row = self.row(note)
        return (note["editor"] == self.frame["lead"] and row["kind"] == "notes.private_note"
                and row["place"] == self.frame["place"])

    def view(self, note):
        return self.call("notes.brief.view", {"note": note["note"]})

    def render(self, entry):
        """A tracked page's latest text and pin, once its recorded pin holds the recorded digest."""
        note = self.mine.get(entry["note"])
        require(note is not None, "a tracked page is gone")
        require(self.private(note) and "charter" not in note["tags"], "not a private kit page")
        view = self.view(note)
        head = reference(view["note"])
        recorded = view["text"]
        if head["pin"] != entry["pin"]:
            recorded = self.call("memory.read_document_at", {
                "document": {"entity": entry["note"], "fork": None}, "at": entry["pin"],
            })["text"]
        require(digest(recorded) == entry["digest"], "snapshot digest mismatch")
        return view["text"], head

    def create(self, kind, title, tags, text, identity):
        # A component retried after a stop names the same origin: the page that stands is reused.
        scope = ["kit", self.frame["room"], self.seat, identity, digest(text)]
        origin = hashlib.sha256(encode(scope).encode())
        created = self.write("notes.create", {
            "kind": kind, "title": title, "text": text, "tags": tags, "about": [],
            "overrides": {"extraction": "disabled", "level": "writer_only",
                          "retention": "durable", "archive_after_days": None},
            "source": "Imported", "written_from": [], "origin": list(origin.digest()),
        })
        # A named origin answers a note already standing, at its *current* pin.
        if created["note"] in self.mine:
            note = self.mine[created["note"]]
            require(self.private(note) and self.view(note)["text"] == text,
                    "partial snapshot changed before retry")
        return reference(created)

    def latest(self):
        """The newest complete manifest of this seat; every path a manifest of it carried."""
        candidates = []
        scope = {"vault": self.frame["vault"], "lead": self.frame["lead"],
                 "room": self.frame["room"], "seat": self.seat}
        for note in self.mine.values():
            if "kit-snapshot" not in note["tags"] or not self.private(note):
                continue
            view = self.view(note)
            body = json.loads(view["text"])
            if any(body.get(key) != value for key, value in scope.items()):
                continue
            for entry in body["entries"]:
                self.carried_paths[entry["note"]] = (entry["root"], entry["name"])
            candidates.append((body, reference(view["note"])))
        return max(candidates, key=lambda item: item[0]["generation"], default=(None, None))

    def tasks(self):
        after = None
        while True:
            page = self.call("tasks.list", {
                "asked": None, "origin": None, "role": None, "live_only": False,
                "count": 0, "after": after, "ready_only": False,
            })
            if page is None and after is None:
                return
            require(page and not page["unreadable"], "unreadable task rows")
            for _, row in page["tasks"]:
                yield {k: row[k] for k in ("task", "line", "role", "state")}
            if not page["more"]:
                return
            after = page["next"]

    def asks(self):
        page = self.call("talk.read.asks")
        if page is None:
            return []
        return [a["turn"] for a in page["asks"] if a["room"] == self.frame["room"]]


def role_of(path):
    stem = path.stem.lower()
    if stem in {"memory", "index"}:
        return "index"
    if stem in {"tasks", "state", "rulings", "readme", "rules"}:
        return stem
    if stem in {"charter", "agents", "claude", "gemini", "brief"}:
        return "rules"  # Inspectable, never another charter.
    words = re.split(r"[-_ .]+", stem)
    if words[0] == "rulings":
        return "rulings"
    if words[0] in {"from", "to", "ask", "asks", "request", "requests"}:
        return "letter"
    folder = path.parent.name.lower()
    if folder in {"day", "days", "reports", "journal"} or words[0] in {"day", "report", "journal"}:
        return "report"
    if folder == "hubs" or "hub" in words:
        return "hub"
    return "spoke"


# These limits are the lead's memory settings; one the settings do not name is
# no limit. A link budget applies to a whole index line, not to a filename or to
# the text of a plan.
LIMITS = ("index_bytes", "link_bytes", "page_bytes")
LINK = re.compile(r"\[\[.+?\]\]|\[[^\]]*\]\([^)]*\)")
HUB = re.compile(r"(?m)^\s*type:\s*['\"]?hub['\"]?\s*(?:#.*)?$")


def limits_of(settings):
    memory = settings.get("memory", {})
    require(all(type(memory[key]) is int and memory[key] >= 0 for key in LIMITS if key in memory),
            "invalid byte limit")
    return {key: memory.get(key) for key in LIMITS}


def opened(folder, name, info, flags):
    """Open an entry found by lstat; no link is followed and a swapped entry is refused."""
    fd = os.open(name, flags, dir_fd=folder)
    if not os.path.samestat(info, os.fstat(fd)):
        os.close(fd)
        raise Refused("kit changed while read")
    return fd


def open_folder(path):
    """Open an absolute directory without resolving links, even in its parents."""
    parts = Path(path).parts
    require(".." not in parts, "invalid kit path")
    fd = os.open(parts[0], FOLDER)
    for part in parts[1:]:
        try:
            child = os.open(part, FOLDER, dir_fd=fd)
        finally:
            os.close(fd)
        fd = child
    return fd


def walk(root, descend):
    """(folder fd, name, path under root, lstat) of each entry, never through a link."""
    pending = [(open_folder(root), "")]
    try:
        while pending:
            folder, prefix = pending.pop()
            try:
                with os.scandir(folder) as listing:
                    names = sorted(entry.name for entry in listing)
                for name in names:
                    info = os.lstat(name, dir_fd=folder)
                    yield folder, name, prefix + name, info
                    if stat.S_ISDIR(info.st_mode) and descend(prefix + name):
                        pending.append((opened(folder, name, info, FOLDER), prefix + name + "/"))
            finally:
                os.close(folder)
    finally:
        for folder, _ in pending:
            os.close(folder)


def unread(name, path, info):
    """Why an entry is not read (None for a regular file). A link's target is never touched."""
    if stat.S_ISLNK(info.st_mode):
        return "symlink"
    if name.startswith("."):
        return "hidden"
    try:
        path.encode()
    except UnicodeEncodeError:
        return "not a UTF-8 name"
    if stat.S_ISDIR(info.st_mode):
        return "folder"
    if not stat.S_ISREG(info.st_mode):
        return "not regular"
    return None


def read_file(folder, name, info, role, limits):
    if role == "tasks":
        return None, "Tasks table"
    suffix = Path(name).suffix.lower()
    if suffix not in (".md", ".txt") and (suffix or role == "spoke"):
        return None, "not kit text"
    limit = None
    if role == "index":
        limit = limits["index_bytes"]
    elif role in {"hub", "spoke"}:
        limit = limits["page_bytes"]
    with os.fdopen(opened(folder, name, info, FILE), "rb") as stream:
        data = stream.read() if limit is None else stream.read(limit + 1)
    if limit is not None and len(data) > limit:
        return None, "over byte limit"
    if not data or b"\0" in data:
        return None, "empty or binary"
    try:
        text = data.decode()
    except UnicodeDecodeError:
        return None, "not UTF-8"
    link = limits["link_bytes"]
    if role == "index" and link is not None and any(len(line.encode()) > link and LINK.search(line)
                                                    for line in text.splitlines()):
        return None, "over link byte limit"
    return text, None


def inventory(roots, limits):
    files, skipped = [], []
    for root in roots:
        def descend(path, root=root):
            # A hidden folder is not walked. A nested approved root is walked once, as its own.
            hidden = os.path.basename(path).startswith(".")
            return not hidden and os.path.join(root, path) not in roots

        for folder, name, path, info in walk(root, descend):
            reason = unread(name, path, info)
            if reason == "folder":
                continue
            item = {"root": root, "name": path}
            text = None
            if reason is None:
                role = role_of(Path(path))
                text, reason = read_file(folder, name, info, role, limits)
            if text is None:
                skipped.append({"root": root, "name": sanitize(path),
                                "filename": sanitize(name), "reason": reason})
                continue
            if role == "spoke" and text.startswith("---") and HUB.search(text.split("---", 2)[1]):
                role = "hub"
            files.append((dict(item, role=role, digest=digest(text)), text, info.st_mtime_ns))
    files.sort(key=lambda f: (f[0]["root"], f[0]["name"]))
    skipped.sort(key=lambda s: (s["root"], s["name"]))
    return files, skipped


DATE = re.compile(r"(?<!\d)\d{4}-\d\d-\d\d(?:[ T]\d\d:\d\d(?::\d\d)?(?:Z|[+-]\d\d:\d\d)?)?")


def rulings(path, text, modified):
    # Keep the original file intact. Index dated blocks without rewording the quote.
    blocks = []
    for line in text.splitlines(keepends=True):
        date = DATE.search(line)
        if date:
            blocks.append({"source": str(path), "time": date.group(), "quote": line})
        elif blocks:
            blocks[-1]["quote"] += line
    if not blocks:
        date = DATE.search(path.name)
        when = datetime.fromtimestamp(modified / 1e9, timezone.utc).isoformat()
        blocks.append({"source": str(path), "time": date.group() if date else when, "quote": text})
    return blocks


def carried(vault, item, text, used):
    # Legacy move-in titles can be ambiguous. Require the actual private bytes,
    # and never assign one old note to two paths.
    root, name = Path(item["root"]), item["name"]
    path = root / name
    # The resident mover uses the path within a seat, but only the
    # immediate directory name for a separately carried memory folder.
    titles = {f"carried {name}", f"carried memory of {root.name}/{name}",
              f"carried memory of {path.parent.name}/{path.name}"}
    if root.name == "memory":
        titles.add(f"carried memory/{name}")
    if item["role"] == "state":
        titles.add(f"handover: {name}, carried in at the move")
    for note in vault.mine.values():
        if note["title"] not in titles or note["note"] in used or "charter" in note["tags"]:
            continue
        claimed = vault.carried_paths.get(note["note"])
        if claimed and claimed != (item["root"], name):
            continue
        if item["role"] == "state" and note["kind"] != item["kind"]:
            continue
        if note["status"] == "Active" and vault.private(note):
            view = vault.view(note)
            if view["text"] == text:
                item["kind"] = note["kind"]
                return reference(view["note"])
    return None


def kind_of(role, newest, kinds):
    if newest:
        return "plan"
    kind = {"rulings": "decision", "report": "result", "state": "observation",
            "letter": "observation", "rules": "observation"}.get(role, "memory")
    return kind if kind in kinds else "observation"


def promote(item, text, current, baseline, vault_moved):
    if not vault_moved:
        return "new", item, text
    return "new", dict(item, digest=digest(current), file_digest=baseline), current


def step(vault, item, text, last, used):
    """What a file needs, read only: keep, page (one standing), new, or conflict."""
    if last is None:
        ref = carried(vault, item, text, used)
        return ("page", dict(item, **ref), text) if ref else ("new", item, text)
    current, head = vault.render(last)
    # A different file may trigger publication while this one is unchanged on
    # disk. Pin the current Note in that generation, but keep the disk baseline:
    # replay must not import the old file over a vault edit, or miss a conflict.
    baseline = last.get("file_digest", last["digest"])
    vault_moved = head["pin"] != last["pin"] or last["digest"] != baseline
    if item["digest"] == baseline:
        if item["kind"] == "plan" and last["kind"] != "plan":
            return promote(item, text, current, baseline, vault_moved)
        if head["pin"] == last["pin"]:
            return "keep", last, text
        return "keep", dict(last, **head, digest=digest(current), file_digest=baseline), current
    if vault_moved:
        # Only identical copies can be reconciled without choosing a side.
        if current != text:
            return "conflict", dict(head, root=item["root"], name=item["name"],
                                    digest=item["digest"]), text
        if item["role"] != "state":
            return "page", dict(item, kind=last["kind"], **head), text
    # A changed STATE is published as a new plan.
    return "new", item, text


def plan(vault, files, previous):
    old = {(e["root"], e["name"]): e for e in previous}
    used = {e["note"] for e in previous}
    kinds = {k["kind"] for k in vault.call("notes.kind.list")}
    newest = max((f for f in files if f[0]["role"] == "state"), key=lambda f: f[2], default=None)
    steps = []
    for file in files:
        item, text, modified = file
        item["kind"] = kind_of(item["role"], file is newest, kinds)
        if item["role"] == "rulings":
            item["rulings"] = rulings(Path(item["root"]) / item["name"], text, modified)
        action, value, content = step(vault, item, text, old.get((item["root"], item["name"])),
                                      used)
        if action == "page":
            used.add(value["note"])
        steps.append((action, value, content))
    return steps


def snapshot(vault, roots, previous, manifest):
    files, skipped = inventory(roots, limits_of(vault.frame["settings"]))
    body = {key: vault.frame[key] for key in ("vault", "lead", "room", "source", "revision")}
    body.update(seat=vault.seat, roots=roots, tasks=list(vault.tasks()), asks=vault.asks(),
                unavailable=vault.unavailable, skipped=skipped)
    generation = previous["generation"] if previous else 0
    prior = previous["entries"] if previous else []
    steps = plan(vault, files, prior)
    conflicts = [value for action, value, _ in steps if action == "conflict"]
    if conflicts:
        # Stop before any outward write: the file, the page and the manifest all stay.
        raise Refused("conflict", conflicts)
    # Vault-only edits need no publication: handback reads the live heads.
    if (len(steps) == len(prior) and all(action == "keep" for action, _, _ in steps)
            and previous == dict(body, generation=generation, entries=prior)):
        return [reference(e) for e in prior] + [manifest]
    entries = []
    for action, value, text in steps:
        if action == "new":
            path = Path(value["root"]) / value["name"]
            value = dict(value, **vault.create(
                value["kind"], f"carried {path}", ["kit", value["role"]], text,
                [generation + 1, value["root"], value["name"], value["kind"]]))
        entries.append(value)
    body.update(generation=generation + 1, entries=entries)
    manifest = vault.create("observation", f"kit snapshot: {vault.seat}", ["kit-snapshot"],
                            encode(body), ["manifest", body["generation"]])
    return [reference(e) for e in entries] + [manifest]


def handback(vault, roots, out, body, manifest):
    require(body and set(body["roots"]) == set(roots), "no matching snapshot")
    require(all(not out.is_relative_to(root) and not Path(root).is_relative_to(out)
                for root in roots), "out overlaps the kit")
    files, refs = {}, []
    for entry in body["entries"]:
        group = str(body["roots"].index(entry["root"]))
        name = Path(entry["name"])
        require(name.parts and not name.is_absolute() and ".." not in name.parts, "unsafe name")
        target = Path(group) / name
        require(target not in files, "duplicate name")
        text, ref = vault.render(entry)
        files[target] = text.encode()
        refs.append(ref)
    write_files(vault.control, out, files)
    return refs + [manifest]


def write_files(control, out, files):
    # Hold the actual directories across releases. A stop undoes only our creates,
    # before closing those descriptors, even if a directory name was replaced.
    with ExitStack() as handles, ExitStack() as undo:
        root = open_folder(out)
        handles.callback(os.close, root)
        require(not os.listdir(root), "need empty out")
        folders = {Path(): root}
        for target, data in files.items():
            control.release()
            for path in reversed(target.parents):
                if path not in folders:
                    parent = folders[path.parent]
                    os.mkdir(path.name, dir_fd=parent)
                    undo.callback(os.rmdir, path.name, dir_fd=parent)
                    folders[path] = os.open(path.name, FOLDER, dir_fd=parent)
                    handles.callback(os.close, folders[path])
            folder = folders[target.parent]
            flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
            with os.fdopen(os.open(target.name, flags, 0o600, dir_fd=folder), "wb") as stream:
                undo.callback(os.unlink, target.name, dir_fd=folder)
                stream.write(data)
        undo.pop_all()


def profile():
    """The approved roots and the handback folder, from the launcher's read-only profile."""
    path = os.environ["ONEIRON_KIT_PROFILE"]
    require(os.path.isabs(path), "need absolute profile")
    with os.fdopen(os.open(path, FILE), "rb") as stream:
        require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode), "need a profile file")
        config = json.loads(stream.read())
    roots, out = config["roots"], config["out"]
    require(isinstance(roots, list) and roots and len(set(roots)) == len(roots)
            and all(isinstance(r, str) and os.path.isabs(r) for r in roots),
            "need distinct absolute roots")
    require(isinstance(out, str) and os.path.isabs(out), "need absolute out")
    return roots, Path(out)


def run(op, frame):
    require(isinstance(frame, dict) and set(frame) == FIELDS, "invalid frame")
    require(frame["phase"] == PHASES[op], "wrong phase")
    control = Control(frame)
    roots, out = profile()
    seat = frame["input"]["seat"]
    require(seat in roots, "the seat is not an approved root")
    vault = Vault(frame, control, seat)
    body, manifest = vault.latest()
    if op == "snapshot":
        return snapshot(vault, roots, body, manifest)
    return handback(vault, roots, out, body, manifest)


def main():
    os.umask(0o077)
    try:
        op, = sys.argv[1:]
        refs = run(op, json.load(sys.stdin))
        return dict(state="done", refs=refs, reason="ok")
    except Refused as error:
        return dict(state="refused", refs=error.refs, reason=str(error))
    except (ValueError, TypeError, KeyError, IndexError, AttributeError, OverflowError, OSError):
        return dict(state="refused", refs=[], reason="invalid or unavailable kit data")


if __name__ == "__main__":
    print(encode(main()))
