"""One serialized step of the house kit. Only the clock takes wakes."""

import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import select
import signal
import socket
import sqlite3
import subprocess
import sys
import time


CLIENTS = {"files": ("files", "file"), "alerts": ("desk", "alert"), "stack": ("desk", "stack")}
# Every name a group of the lead's map may hold (packs/pack-talk/src/lead_defaults.rs). A budget the
# map does not name is no limit; a place's own entry that holds another name is malformed.
NAMES = {
    "memory": {"index_bytes", "link_bytes", "page_bytes"},
    "desk": {"report_lines_per_day", "refresh_min", "blocks_wakes", "blocks_min", "stale_hours",
             "stack_delay_min", "gap_min", "research_refresh_hours"},
    "bus": {"title_chars", "task_chars", "message_chars", "cancel_chars", "max_parts",
            "writes_per_min", "tasks_per_day", "messages_per_day", "pending_per_receiver",
            "outbox_files_per_turn", "company_outbox_files_per_turn", "company_outside_messages"},
    "helpers": {"intake_min", "request_id_chars", "default_min", "pool_slots", "ageing_min",
                "fable_kib", "fable_settle_min"},
    "phone": {"working_min", "short_reply_chars", "outbox_items", "outbox_mib", "photo_mib",
              "panel_px"},
    "mcp": {"poll_ms"},
}
TICK = 0.25
DOOR_TIMEOUT = 2
INVALID = (KeyError, TypeError, ValueError, AttributeError, OSError, subprocess.SubprocessError)


def encode(value):
    return json.dumps(value, allow_nan=False, sort_keys=True, separators=(",", ":"))


def result(state, reason):
    return dict(state=state, refs=[], reason=reason)


def require(condition):
    if not condition:
        raise ValueError


def identifier(value):
    return isinstance(value, str) and re.fullmatch(r"01[0-9a-f]{64}", value) is not None


def profile(path):
    p = json.loads(Path(path).read_bytes())
    require(os.path.isabs(p["program"]) and os.path.isabs(p["door"]))
    require(p["phase"] in ("before", "after", "tick") and isinstance(p["work"], list))
    for field in ("opening", "answered"):
        require(p[field] is None or identifier(p[field]))
    folders = [p["carrier"], p["reader"], p["workers"]["files"], p["workers"]["desk"]]
    require(all(os.path.isabs(folder) for folder in folders))
    paths = {Path(folder).resolve() for folder in folders}
    require(len(paths) == len(folders))
    # Distinct folders must not be copies of the same seat, either.
    names = [path / "key.public" for path in paths]
    keys = [encode(json.loads(name.read_bytes())) for name in names if name.exists()]
    require(len(keys) == len(set(keys)))
    return p


class Permission:
    """Pin the host and the two actors, then fence each release by the opening read."""

    def __init__(self, p):
        self.p = p
        status = self.run(["status"], None)
        require(status["vault"] == p["vault"])
        self.machine = status["machine"]
        self.actors = {"owner": status["first_person"], "lead": p["lead"]}
        self.switches, self.settings, clock = self.read()
        self.revision = clock["stop_revision"]
        self.deadline = time.monotonic() + clock["deadline_s"]

    def run(self, args, data):
        reply = subprocess.run(
            [self.p["program"], *args], input=encode(data).encode(), capture_output=True,
            env={"ONEIRON_DOOR": self.p["door"]}, check=True, timeout=DOOR_TIMEOUT,
        )
        return json.loads(reply.stdout)

    def call(self, role, verb, args):
        place = self.p["place"]
        reply = self.run(["--as", self.p[role], "call", verb, "--place", encode(place),
                          "--args-stdin"], args)
        receipt = reply["receipt"]
        require(reply["answer"] == "done" and receipt["verb"] == verb)
        require(receipt["machine"] == self.machine and receipt["place"] == place)
        actor = receipt["actor"]
        require(actor["kind"] == "Person" and self.actors.setdefault(role, actor["id"]) == actor["id"])
        require(len(set(self.actors.values())) == len(self.actors))
        return reply["output"]

    def setting(self, name):
        value = self.call("reader", "setting.read", name)
        require(value["key"] == name and value["mark"] == "Risky")
        require(value["standing"] in ("Settled", "Empty"))
        require(value["source"] in ("Default", {"Row": "Vault"}))
        return value["value"]["Map"]

    def read(self):
        p = self.p
        entry = self.setting("talk.lead.places")[p["place"]["world"]]["Map"]
        for key in ("room", "lead"):
            require(entry[key] == {"Text": p[key]})
        defaults = self.setting("talk.lead.defaults")
        settings = {}
        for group in {**NAMES, **defaults}:
            # A malformed group is unavailable, not a reason to substitute some
            # built-in policy or stop clients of an unrelated group. A group the map
            # does not name holds no budget, and its clients run.
            with contextlib.suppress(KeyError, TypeError, ValueError, AttributeError):
                fields = defaults.get(group, {"Map": {}})["Map"]
                local = entry.get(group, {"Map": {}})["Map"]
                settings[group] = limits(group, fields, local)
        require(settings)
        wake = self.call("carrier", "talk.wake.read", {"room": p["room"], "lead": p["lead"]})
        clock = wake["clock"]
        require(wake["taken"] is False and identifier(clock["stop_revision"]))
        return entry, settings, clock

    def enabled(self, stream):
        group = "phone" if stream == "files" else "desk"
        return group in self.settings and self.switches.get(stream, {}).get("Bool") is True

    def check(self, stream):
        entry, settings, clock = self.read()
        require(entry[stream]["Bool"] is True and settings == self.settings)
        require(clock["stop_revision"] == self.revision and time.monotonic() < self.deadline)


def limits(group, defaults, local):
    values = {key: field["Int"] for key, field in defaults.items()}
    # Pool limits are issuer-wide, not a fresh allowance at each place.
    for key, field in local.items():
        require(key in defaults or key in NAMES.get(group, ()))
        require(key not in ("pool_slots", "writes_per_min"))
        values[key] = field["Int"]
    require(all(type(n) is int and n >= 0 for n in values.values()))
    return values


def key_of(*fields):
    digest = hashlib.sha256()
    for field in fields:
        data = encode(field).encode()
        digest.update(len(data).to_bytes(8, "big"))
        digest.update(data)
    return digest.hexdigest()


class Ledger:
    """The issuer lock spans selection through settlement, not just the SQL writes."""

    def __init__(self, db, p):
        self.db = db
        self.scope = key_of(p["vault"], p["place"], p["lead"], p["room"])
        db.execute("PRAGMA synchronous = EXTRA")
        db.execute("""CREATE TABLE IF NOT EXISTS work (
            id TEXT PRIMARY KEY, scope TEXT, stream TEXT, request TEXT, queued REAL,
            issued INTEGER DEFAULT 0, outcome TEXT)""")
        # The two turns that answered a reservation: no files job is released without them.
        db.execute("""CREATE TABLE IF NOT EXISTS answered (
            id TEXT PRIMARY KEY, opening TEXT NOT NULL, answered TEXT NOT NULL)""")

    def pending(self):
        rows = self.db.execute("SELECT id,request FROM work WHERE scope=? AND stream='stack' "
                               "AND NOT issued ORDER BY rowid", (self.scope,))
        return {key: json.loads(body) for key, body in rows}

    def lookup(self, key, job):
        row = self.db.execute("SELECT request,queued,issued,outcome FROM work WHERE id=?",
                              (key,)).fetchone()
        if not row:
            return None, None
        body, queued, issued, answer = row
        require(encode(job) == body)
        if issued and not answer:
            return queued, result("unknown", "unsettled")
        return queued, json.loads(answer) if answer else None

    def reserve(self, key, job):
        now = time.time()
        self.db.execute("INSERT INTO work(id,scope,stream,request,queued) VALUES(?,?,?,?,?)",
                        (key, self.scope, job["class"], encode(job), now))
        return now

    def answer(self, key, job, queued, p):
        if queued is None:
            queued = self.reserve(key, job)
        self.db.execute("INSERT OR IGNORE INTO answered(id,opening,answered) VALUES(?,?,?)",
                        (key, p["opening"], p["answered"]))
        return queued

    def answered(self, key):
        return self.db.execute("SELECT 1 FROM answered WHERE id=?", (key,)).fetchone() is not None

    def issue(self, key):
        # Autocommit with full sync: no byte of a permit goes out before this returns.
        self.db.execute("UPDATE work SET issued=1 WHERE id=?", (key,))

    def settle(self, key, answer):
        self.db.execute("UPDATE work SET outcome=? WHERE id=?", (encode(answer), key))


def due(p, job, queued, settings, answered):
    if job["class"] == "files":
        # Only an answer on record releases a files job: at its `after` step or at a later tick.
        return answered and p["phase"] in ("after", "tick")
    if job["class"] == "stack":
        # A delay nobody named holds nothing back.
        delay = settings["desk"].get("stack_delay_min", 0) * 60
        return (job["input"].get("important") is True or time.time() - queued >= delay
                or (p["phase"] == "before" and p["opening"]))
    return True


def answering(p, job):
    """An approved files job at the `after` step of a turn with both its opening and its answer."""
    return (job["class"] == "files" and job["input"].get("approved") is True
            and p["phase"] == "after" and p["opening"] is not None and p["answered"] is not None)


class Handoff:
    def __init__(self, permission, ledger, key, job):
        self.permission = permission
        self.ledger = ledger
        self.key = key
        self.job = job
        self.issued = False
        self.request = f"go {job['source']}\n".encode()
        self.buffer = b""

    def permit(self, pipe):
        part = pipe.recv(len(self.request) - len(self.buffer))
        if not part:
            require(not self.buffer)
            return False
        self.buffer += part
        require(self.request.startswith(self.buffer))
        if self.buffer == self.request:
            self.permission.check(self.job["class"])
            if not self.issued:
                self.ledger.issue(self.key)
                self.issued = True
            pipe.sendall((encode(self.job["revision"]) + "\n").encode())
            self.buffer = b""
        return True

    def supervise(self, proc, pipe, exited, frame):
        # Never block on an incomplete request or a full worker pipe. A client may
        # close control after its last request and still have an active subtree.
        pipe.setblocking(False)
        readers = [exited, pipe, proc.stdout]
        data = memoryview(encode(frame).encode())
        output = bytearray()
        check_at = time.monotonic() + TICK
        while True:
            if time.monotonic() >= check_at:
                self.permission.check(self.job["class"])
                check_at = time.monotonic() + TICK
            ready, writable, _ = select.select(readers, [proc.stdin] if data else [], [],
                                               max(0, check_at - time.monotonic()))
            if exited in ready:
                return output
            if writable:
                data = data[os.write(proc.stdin.fileno(), data[:select.PIPE_BUF]):]
                if not data:
                    proc.stdin.close()
            if pipe in ready and not self.permit(pipe):
                readers.remove(pipe)
            if proc.stdout in ready:
                part = os.read(proc.stdout.fileno(), 65536)
                if not part:
                    readers.remove(proc.stdout)
                output.extend(part)

    def run(self, script, op, folder):
        p = self.permission.p
        frame = {k: p[k] for k in ("vault", "place", "room", "lead", "phase")}
        frame.update({k: self.job[k] for k in ("source", "revision", "input")})
        frame["settings"] = self.permission.settings
        host, child = socket.socketpair()
        with host, child:
            env = dict(ONEIRON_PROGRAM=p["program"], ONEIRON_DOOR=p["door"], ONEIRON_AS=folder,
                       ONEIRON_CONTROL_FD=str(child.fileno()))
            self.permission.check(self.job["class"])
            with subprocess.Popen(["/usr/bin/python3", "-I", script, op], env=env, cwd="/",
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                  pass_fds=(child.fileno(),), start_new_session=True) as proc:
                child.close()
                try:
                    with os.fdopen(os.pidfd_open(proc.pid), "rb", buffering=0) as exited:
                        output = self.supervise(proc, host, exited, frame)
                finally:
                    with contextlib.suppress(OSError):
                        host.send(b"stop\n", socket.MSG_DONTWAIT)
                    with contextlib.suppress(ProcessLookupError):
                        os.killpg(proc.pid, signal.SIGKILL)
                require(proc.wait() == 0)
                output.extend(proc.stdout.read())
        answer = json.loads(output)
        require(answer["state"] in ("done", "waiting", "refused", "unknown"))
        require(isinstance(answer["refs"], list) and isinstance(answer["reason"], str))
        require(self.issued or answer["state"] in ("waiting", "refused"))
        if self.issued:
            self.ledger.settle(self.key, answer)
        return answer


def dispatch(p, permission, ledger, key, job):
    stream = job["class"]
    slug, op = CLIENTS[stream]
    require(identifier(job["source"]) and identifier(job["revision"]))
    require(isinstance(job["input"], dict))
    queued, previous = ledger.lookup(key, job)
    if previous and previous["state"] == "unknown":
        return previous
    if previous is None and answering(p, job):
        # Kept before any stop or switch is read: a held answer still releases at a later tick.
        queued = ledger.answer(key, job, queued, p)
    if not permission:
        return result("waiting", "no-permission")
    if not permission.enabled(stream):
        return result("waiting", "disabled")
    if previous:
        return previous
    if stream == "files":
        require(job["input"].get("approved") is True)
    if queued is None:
        queued = ledger.reserve(key, job)
    if not due(p, job, queued, permission.settings, ledger.answered(key)):
        return result("waiting", "pending")
    script = Path(__file__).resolve().with_name(slug + ".py")
    if script.is_symlink() or not script.is_file():
        return result("waiting", "unavailable")
    handoff = Handoff(permission, ledger, key, job)
    try:
        return handoff.run(script, op, p["workers"][slug])
    except INVALID:
        if handoff.issued:
            return result("unknown", "unsettled")
        return result("waiting", "stopped")


def step(p, ledger):
    try:
        permission = Permission(p)
    except INVALID:
        # A stop never turns an earlier unmatched intent into an ordinary wait.
        permission = None
    answers = []
    pending = ledger.pending()
    for job in p["work"]:
        try:
            key = key_of(ledger.scope, job["class"], job["source"], job["revision"])
            pending.pop(key, None)
            answers.append(dispatch(p, permission, ledger, key, job))
        except INVALID:
            answers.append(result("refused", "invalid-request"))
    for key, job in pending.items():
        answers.append(dispatch(p, permission, ledger, key, job))
    if len(answers) == 1:
        return answers[0]
    for state in ("unknown", "refused", "done", "waiting"):
        if any(a["state"] == state for a in answers):
            return dict(state=state, refs=answers, reason="step")
    return result("waiting", "idle")


def main(path):
    os.umask(0o077)
    try:
        p = profile(path)
        state = Path(p["state_dir"])
        state.mkdir(mode=0o700, parents=True, exist_ok=True)
        with (state / "issuer.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            with contextlib.closing(sqlite3.connect(state / "work.db", isolation_level=None)) as db:
                return step(p, Ledger(db, p))
    except sqlite3.Error:
        return result("unknown", "journal")
    except INVALID:
        return result("waiting", "no-permission")


if __name__ == "__main__":
    print(encode(main(sys.argv[1])))
