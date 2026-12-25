"""A far kit's hook line: the harness writes its log on this machine, and the vault's program runs on another one.

usage: python3 -I -c TEXT RUN... start|end|compact < the hook's event   (RUN: the words that run the hook there)

TEXT is this file after these lines; the kits carry it whole in their far hook lines (kits/claude/install.py,
tools/m2/attach.sh), so no checkout is needed when a hook runs. An end hands over every byte of the session's log, and of
those of its helpers' logs that changed, as `session_log` on the hook's standard input inside an explicit length- and
SHA-256-framed envelope (`[oneiron.carried/1 ...]`), so a cut or dropped transfer never leaks into the room: no path of
this machine, and nothing of the log in the words of a command. A log longer than one piece goes in resumable pieces
whose progress is saved after every vault acknowledgment (`session log next: `), so an interrupted transfer resumes where
it left off instead of restarting from byte 0. A start marks here where its session's log lies. When the vault's recall
is given, it hands over by the same line, with `end`, the logs of sessions whose harness is gone, or has left them inside
a turn for this one, until the vault says that it keeps them (`session log kept: `, hosts/node/src/hook/live_import.rs).
A mark says where a log lies, which hooks it is for and how many bytes of a version the vault has taken, and holds no
word of the log. An event that names no log goes on as it came.
"""
import base64, hashlib, json, os, shlex, stat, subprocess, sys, time
from pathlib import Path

KEPT = b"session log kept: "
NEXT = b"session log next: "
FRAME_HEAD = b"[oneiron.carried/1 "
FRAME_TAIL = b"\n[/oneiron.carried/1]\n"
PIECE = 512 * 1024  # bytes per carried piece: bounded per ssh call, resumable across starts
HEAD_LIMIT = 64 * 1024  # first-line cap carried with offset > 0 so identity matches piece 0
IDS = ("session_id", "conversationId", "session", "rootConversationId")
PATHS = ("session_log", "transcript_path", "transcriptPath")
PLACE = ("session_log_name", "session_log_bytes", "session_exchange", "session_exchange_offset")
SAID = ("said", "response", "last_assistant_message", "exchange_parts", "unread")
SEAT = ("ONEIRON_AS", "ONEIRON_DOOR", "ONEIRON_PLACE", "ONEIRON_ROOM")
RECOVERY = 10  # the seconds a start spends on the logs of other sessions
WAITED = 7 * 24 * 60 * 60  # how long a mark waits for a log that is not there

run, verb, now = sys.argv[1:], sys.argv[-1], time.time()


def note(text):
    print("oneiron hook: " + text, file=sys.stderr)


def named(event, keys):
    return next((event[k] for k in keys if isinstance(event.get(k), str) and event[k].strip()), None)


def processes():
    """Each process here: its parent, when it began, its words."""
    table = {}
    ask = ["ps", "-A", "-ww", "-o", "pid=", "-o", "ppid=", "-o", "lstart=", "-o", "args="]
    try:
        told = subprocess.run(ask, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=dict(os.environ, LC_ALL="C"))
    except OSError:
        return table
    for line in told.stdout.decode(errors="replace").splitlines():
        words = line.split(None, 7)
        if len(words) == 8:
            began = time.mktime(time.strptime(" ".join(words[2:7]), "%a %b %d %H:%M:%S %Y"))
            table[int(words[0])] = (int(words[1]), began, words[7].split())
    return table


def harness(table):
    """The harness of this hook: the nearest process above it that does more than run a line."""
    pid = os.getppid()
    while pid in table:
        parent, began, words = table[pid]
        name = os.path.basename(words[0]).lstrip("-")
        line = any(w.startswith("-") and w.endswith("c") for w in words[1:4])
        shell = name.startswith("python") or name in ("sh", "bash", "dash", "zsh", "ksh", "fish")
        if not (line and shell or name in ("env", "timeout", "nice", "nohup")):
            return [pid, began]
        pid = parent
    return None


def gone(mark, table):
    if not mark["harness"] or not table:
        return now - mark["at"] > 600
    pid, began = mark["harness"]
    return pid not in table or abs(table[pid][1] - began) > 2  # ps may round it either way


def left(mark, start):
    """Whether its harness, which lives, went on from its turn to the session that `start` marks: Claude Code's process
    has one session at a time, and tells no hook that a turn was interrupted."""
    then, runs = mark["harness"], start["harness"]
    same = then and runs and then[0] == runs[0] and abs(then[1] - runs[1]) <= 2
    owed = mark.get("owed", mark["open"]) or bool(mark.get("progress"))
    return same and owed and mark["session"] != start["session"] and "conversationId" not in mark["ids"]


def place_of_marks():
    """The folder of the marks made here for the seat that the hook line names."""
    words = []
    for word in run:
        if word.startswith("ONEIRON_"):
            try:  # An Antigravity hook line holds the whole far command as one word.
                words += shlex.split(word) if " ONEIRON_" in word else [word]
            except ValueError:
                words.append(word)
    seat = sorted(word for word in words if word.split("=", 1)[0] in SEAT)
    home = os.environ.get("XDG_STATE_HOME") or os.path.join(os.path.expanduser("~"), ".local", "state")
    return Path(home, "oneiron", "session-logs", hashlib.sha256("\0".join(seat).encode()).hexdigest()[:32])


folder = place_of_marks()


def file_of(session):
    return folder / (hashlib.sha256(session.encode()).hexdigest() + ".json")


def read(file):
    try:
        mark = json.loads(file.read_text())
        return mark if mark["ids"] and mark["log"] and isinstance(mark["sent"], dict) else None
    except (OSError, ValueError, KeyError, TypeError):
        return None


def keep(mark):
    file = file_of(mark["session"])
    staged = file.with_suffix(".%d.part" % os.getpid())
    try:
        folder.mkdir(mode=0o700, parents=True, exist_ok=True)
        staged.write_text(json.dumps(mark))
        staged.replace(file)
    except OSError as e:
        note("where the log of session %s lies is not marked: %s" % (mark["session"], e))


def keep_if_same(mark):
    marked = read(file_of(mark["session"]))
    if not marked or marked["at"] == mark["at"]:
        keep(mark)


def own_log(mark):
    """The session's own log where it lies now, with the end of its path."""
    log = Path(mark["log"])
    if log.parent.match(".system_generated/logs"):
        whole = log.with_name("transcript_full.jsonl")
        log = whole if whole.is_file() else log
        return log, "/".join(log.parts[-4:])
    if not log.is_file() and log.parent.parent.name == "projects":
        log = next(log.parent.parent.glob("*/" + log.name), log)
    return log, log.name


def logs(mark):
    """The log of the session where it lies now, then those of its helpers: each with the end of its path, which says
    whose it is."""
    own_path, own_name = own_log(mark)
    if own_path.parent.match(".system_generated/logs"):
        return [(own_path, own_name)]
    helpers = sorted(own_path.with_suffix("").glob("subagents/**/agent-*.jsonl"))
    return [(own_path, own_name)] + [(path, str(path.relative_to(own_path.parent))) for path in helpers]


def valid_name(name):
    return bool(name) and name.strip() == name and not any(ord(c) < 32 or ord(c) == 127 for c in name)


def open_from_of(mark):
    """The byte length handed at the earliest start since the last handed-over end, or None."""
    value = mark.get("open_from")
    return value if isinstance(value, int) and not isinstance(value, bool) and value >= 0 else None


def line_start(data, offset):
    """Byte offset at or before `offset` that begins on a line boundary (pure byte scan)."""
    if offset <= 0:
        return 0
    prev = data.rfind(b"\n", 0, offset)
    return 0 if prev < 0 else prev + 1


def start_place_and_stretch(mark, prior):
    """Where the session's own log stands at a start: (name, byte length, optional (offset, bytes)), or None."""
    try:
        own_path, own_name = own_log(mark)
    except OSError:
        return None
    if not valid_name(own_name):
        return None
    try:
        facts = own_path.stat()
    except FileNotFoundError:
        try:
            own_path.lstat()
        except FileNotFoundError:
            return own_name, 0, None
        except OSError:
            return None
        return None
    except OSError:
        return None
    if not stat.S_ISREG(facts.st_mode):
        return None
    if prior is None:
        return own_name, facts.st_size, None
    try:
        with own_path.open("rb") as f:
            st = os.fstat(f.fileno())
            if not stat.S_ISREG(st.st_mode):
                return None
            size = st.st_size
            if prior >= size or size - prior > PIECE:
                return own_name, size, None
            if prior == 0:
                begin = 0
            else:
                f.seek(prior - 1)
                if f.read(1) == b"\n":
                    begin = prior
                else:
                    window_start = max(0, size - PIECE)
                    f.seek(window_start)
                    prefix = f.read(prior - window_start)
                    prev = prefix.rfind(b"\n")
                    if prev >= 0:
                        begin = window_start + prev + 1
                    elif window_start == 0:
                        begin = 0
                    else:
                        return own_name, size, None
            f.seek(begin)
            data = f.read(size - begin)
            if not data:
                return own_name, os.fstat(f.fileno()).st_size, None
            actual_size = begin + len(data)
            if len(data) > PIECE:
                return own_name, actual_size, None
            return own_name, actual_size, (begin, data)
    except OSError:
        return own_name, facts.st_size, None


def stamp(path):
    facts = path.stat()
    return [facts.st_size, facts.st_mtime_ns]


def changed(mark, found):
    return [(path, name) for path, name in found if mark["sent"].get(name) != stamp(path)]


def frame(payload):
    """Frames a carried JSON event with exact byte length, SHA-256 and end marker."""
    body = json.dumps(payload).encode()
    digest = hashlib.sha256(body).hexdigest().encode()
    return FRAME_HEAD + str(len(body)).encode() + b" " + digest + b"]\n" + body + FRAME_TAIL


def run_framed(payload, line, within=None):
    done = subprocess.run(line, input=frame(payload), stdout=subprocess.PIPE, timeout=within)
    said, kept, nxt = [], False, None
    for out in done.stdout.splitlines(True):
        if out.startswith(KEPT):
            kept = True
        elif out.startswith(NEXT):
            parts = out[len(NEXT):].strip().split()
            if len(parts) == 2 and parts[0].isdigit():
                nxt = (int(parts[0]), parts[1].decode("ascii", "replace"))
        else:
            said.append(out)
    return done.returncode, b"".join(said), kept, nxt


def session_id_line(line):
    if len(line) <= HEAD_LIMIT:
        return line
    try:
        entry = json.loads(line)
        sid = entry.get("sessionId") if isinstance(entry, dict) else None
        if isinstance(sid, str) and sid:
            return json.dumps({"sessionId": sid}).encode()
    except ValueError:
        pass
    return line[:HEAD_LIMIT]


def head_of(data):
    """First non-empty line (and first sessionId line if different), capped so identity matches piece 0."""
    first, found = b"", b""
    for line in data.splitlines():
        if not line.strip():
            continue
        if not first:
            first = line[:HEAD_LIMIT]
            if b'"sessionId"' in line:
                if len(line) > HEAD_LIMIT:
                    found = session_id_line(line)
                break
        elif b'"sessionId"' in line:
            found = session_id_line(line)
            break
    return (first + b"\n" + found) if found else first


def exchange_tail(data):
    """Lines from the last user prompt onward, so a long log's Stop keeps the room turn before piecewise upload."""
    lines = [line for line in data.splitlines(True) if line.strip()]
    start = 0
    for i, raw in enumerate(lines):
        try:
            entry = json.loads(raw)
        except ValueError:
            return raw
        if not isinstance(entry, dict):
            return raw
        if entry.get("isMeta") is True:
            continue
        msg = entry.get("message")
        if not isinstance(msg, dict) or entry.get("type") != "user":
            continue
        content = msg.get("content")
        if isinstance(content, list):
            if any(isinstance(b, dict) and b.get("type") == "tool_result" for b in content):
                continue
            if any(
                isinstance(b, dict)
                and (
                    (b.get("type") == "text" and (isinstance(b.get("text"), str) or isinstance(b.get("content"), str)))
                    or b.get("type") in ("image", "image_ref")
                )
                for b in content
            ):
                start = i
        elif isinstance(content, str):
            start = i
    return b"".join(lines[start:])


def send_file_bytes(mark, st, data, name, helper, line, deadline=None):
    """Hands one file's bytes over (in resumable pieces when > PIECE), saving progress after every ack."""
    total = len(data)
    progress = mark.get("progress")
    if not isinstance(progress, dict):
        progress = {}
        mark["progress"] = progress
    if total <= PIECE:
        entry = {"name": name, "base64": base64.b64encode(data).decode()}
        if helper:
            entry["helper"] = True
        left = None if deadline is None else max(0.001, deadline - time.monotonic())
        _, _, kept, _ = run_framed(dict(mark["ids"], session_log=[entry]), line, left)
        if kept:
            mark["sent"][name] = st
            progress.pop(name, None)
            mark["tries"] = 0
            keep_if_same(mark)
        return kept

    snapshot = hashlib.sha256(data).hexdigest()
    saved = progress.get(name)
    if (
        isinstance(saved, dict)
        and saved.get("snapshot") == snapshot
        and saved.get("total") == total
        and isinstance(saved.get("offset"), int)
        and 0 <= saved["offset"] < total
    ):
        offset = saved["offset"]
    else:
        offset = 0
        progress[name] = {"snapshot": snapshot, "total": total, "offset": 0}

    head_b64, rewinds = None, 0
    while offset < total:
        left = None if deadline is None else deadline - time.monotonic()
        if left is not None and left <= 0:
            return False
        chunk = data[offset : min(total, offset + PIECE)]
        entry = {
            "name": name,
            "base64": base64.b64encode(chunk).decode(),
            "snapshot": snapshot,
            "offset": offset,
            "total": total,
        }
        if offset > 0:
            if head_b64 is None:
                head_b64 = base64.b64encode(head_of(data)).decode()
            entry["head"] = head_b64
        if helper:
            entry["helper"] = True
        _, _, kept, nxt = run_framed(dict(mark["ids"], session_log=[entry]), line, left)
        if kept:
            mark["sent"][name] = st
            progress.pop(name, None)
            mark["tries"] = 0
            keep_if_same(mark)
            return True
        if nxt and nxt[1] == snapshot:
            new_offset = nxt[0]
            if offset < new_offset < total:
                offset = new_offset
                progress[name] = {"snapshot": snapshot, "total": total, "offset": offset}
                mark["tries"] = 0
                keep_if_same(mark)
                continue
            if new_offset <= offset and rewinds < 8:  # asked for the same byte again, 0 too: one more try, no end
                rewinds += 1
                offset = new_offset
                progress[name] = {"snapshot": snapshot, "total": total, "offset": offset}
                keep_if_same(mark)
                continue
        return False
    return False


def send_file(mark, path, name, helper, line, deadline=None):
    st = stamp(path)  # before the bytes: what is written since shows
    return send_file_bytes(mark, st, path.read_bytes(), name, helper, line, deadline)


def hand_whole(mark, event, files_to_send, line, within=None):
    """Fast single-call framed hand-over when all files fit inside one piece."""
    files, sent = [], {}
    for path, name in files_to_send:
        sent[name] = stamp(path)  # before the bytes: what is written since shows
        files.append({"name": name, "base64": base64.b64encode(path.read_bytes()).decode()})
    code, said, kept, _ = run_framed(dict(event, session_log=files), line, within)
    if kept:
        progress = mark.get("progress")
        if isinstance(progress, dict):
            for name in sent:
                progress.pop(name, None)
        mark.update(sent=dict(mark["sent"], **sent), open=False, owed=False, tries=0)
    return code, said, kept


def hand_end(mark, event, line):
    """Handles `hook end`: one framed call for small logs, or turn-first + resumable pieces for long logs."""
    log_only = set(event) <= set(IDS)
    own, *helpers = logs(mark)
    own_path, own_name = own
    changed_helpers = changed(mark, helpers)
    own_size = own_path.stat().st_size
    helpers_size = sum(p.stat().st_size for p, _ in changed_helpers)
    if own_size + helpers_size <= PIECE:
        code, said, kept = hand_whole(mark, event, [own] + changed_helpers, line)
        if not log_only and code == 0:
            mark.pop("open_from", None)
        return code, said, kept
    st_own = stamp(own_path)
    own_data = own_path.read_bytes()
    turn_event = dict(event, session_log={"deferred": True})
    # An event that names the log alone ends no turn: the vault makes none of it, and the log goes in its pieces only.
    if not log_only:
        open_from = open_from_of(mark)
        if (
            open_from is not None
            and open_from <= len(own_data)
            and valid_name(own_name)
            and event.get("exchange_parts") is None
        ):
            begin = line_start(own_data, open_from)
            turn_event["session_exchange"] = base64.b64encode(own_data[begin:]).decode()
            turn_event["session_exchange_offset"] = begin
            turn_event["session_log_name"] = own_name
            turn_event["session_log_bytes"] = len(own_data)
        elif not any(event.get(k) is not None for k in SAID):
            turn_event["session_exchange"] = base64.b64encode(exchange_tail(own_data)).decode()
    code, said, _, _ = run_framed(turn_event, line)
    if not log_only and code == 0:
        mark.pop("open_from", None)
    keep_if_same(mark)
    kept = False
    try:
        if send_file_bytes(mark, st_own, own_data, own_name, False, line):
            mark["open"] = False
            keep_if_same(mark)
            kept = True
            for h_path, h_name in changed_helpers:
                if not send_file(mark, h_path, h_name, True, line):
                    kept = False
                    break
            if kept:
                mark["owed"] = False
                keep_if_same(mark)
    except (OSError, subprocess.TimeoutExpired) as e:
        note("the log of session %s is not handed over yet: %s" % (mark["session"], type(e).__name__))
    return code, said, kept


def hand_recover(mark, line, deadline):
    """Hands over owed files for `mark` within `deadline`, resuming long logs piece by piece."""
    own, *helpers = logs(mark)
    own_path, own_name = own
    changed_helpers = changed(mark, helpers)
    own_needed = mark["open"] or mark["sent"].get(own_name) != stamp(own_path)
    own_size = own_path.stat().st_size if own_needed else 0
    helpers_size = sum(p.stat().st_size for p, _ in changed_helpers)
    if own_needed and own_size + helpers_size <= PIECE:
        left = max(0.001, deadline - time.monotonic())
        return hand_whole(mark, mark["ids"], [own] + changed_helpers, line, left)[2]
    if own_needed:
        if not send_file(mark, own_path, own_name, False, line, deadline):
            return False
        mark["open"] = False
        keep_if_same(mark)
    for h_path, h_name in changed_helpers:
        if deadline - time.monotonic() <= 0:
            return False
        if not send_file(mark, h_path, h_name, True, line, deadline):
            return False
    mark["owed"] = False
    keep_if_same(mark)
    return True


def recover(due, own):
    """Hands over the logs of sessions that are over: each until the vault keeps it, the longest waiting first."""
    until = time.monotonic() + RECOVERY
    for mark in due:
        file, kept, left = file_of(mark["session"]), False, until - time.monotonic()
        over = mark["tries"] - 3
        if left <= 0 or over >= 0 and now - mark["tried"] < 60 * 2 ** min(over, 8):
            continue
        try:
            if not logs(mark)[0][0].is_file():
                if now - mark["at"] > WAITED:
                    file.unlink()
                continue
            if mark["open"] or mark.get("owed") or mark.get("progress") or changed(mark, logs(mark)):
                mark.update(tries=mark["tries"] + 1, tried=now)
                kept = hand_recover(mark, run[:-1] + ["end"], until)
            elif mark["session"] != own:
                file.unlink()
                continue
        except (OSError, subprocess.TimeoutExpired) as e:
            note("the log of session %s is not handed over yet: %s" % (mark["session"], type(e).__name__))
        marked = read(file)
        if marked and marked["at"] == mark["at"]:  # no hook of that session has marked it since
            if kept and mark["session"] != own:
                file.unlink()
            else:
                keep(dict(mark, open=True, owed=True) if mark["session"] == own else mark)
        if not kept:
            return


def main():
    raw = sys.stdin.buffer.read()
    try:
        event = json.loads(raw)
    except ValueError:
        event = None
    session = named(event, IDS) if isinstance(event, dict) and verb in ("start", "end") else None
    old = read(file_of(session)) if session else None
    log = session and (named(event, PATHS) or old and old["log"])
    if not log:
        return subprocess.run(run, input=raw).returncode
    table = processes()
    fresh = {"sent": {}, "progress": {}, "tries": 0, "tried": 0, "owed": True}
    mark = dict(old or fresh, session=session, log=os.path.abspath(log), at=now, harness=harness(table), open=True,
                owed=True, ids={k: event[k] for k in IDS if k in event})
    due = [] if verb == "end" else [read(file) for file in folder.glob("*.json")]
    due = sorted(
        (
            m
            for m in due
            if m
            and (
                gone(m, table)
                or left(m, mark)
                or (m["session"] == session and (m.get("owed", m["open"]) or bool(m.get("progress"))))
            )
        ),
        key=lambda m: m["at"],
    )
    prior_open_from = open_from_of(old) if old else None
    if prior_open_from is None:
        mark.pop("open_from", None)
    if verb == "start":
        measured = start_place_and_stretch(mark, prior_open_from)
        if measured is not None:
            own_name, own_bytes, stretch = measured
            mark["open_from"] = own_bytes if prior_open_from is None else min(prior_open_from, own_bytes)
        else:
            stretch = None
        keep(mark)
        event = {k: v for k, v in event.items() if k not in PATHS and k not in PLACE}
        start = dict(event, session_log=[])
        if measured is not None:
            start["session_log_name"], start["session_log_bytes"] = own_name, own_bytes
        if stretch is not None:
            start["session_exchange"] = base64.b64encode(stretch[1]).decode()
            start["session_exchange_offset"] = stretch[0]
        code = subprocess.run(run, input=frame(start)).returncode
        recover([mark if m["session"] == session else m for m in due], session)
        return code
    keep(mark)
    event = {k: v for k, v in event.items() if k not in PATHS and k not in PLACE}
    log_only = set(event) <= set(IDS)
    try:
        code, said, _ = hand_end(mark, event, run)
    except OSError as e:
        if not any(event.get(k) is not None for k in SAID):
            event["unread"] = "the transcript %s could not be read: %s" % (log, e.strerror)
        code = subprocess.run(run, input=frame(event)).returncode
        if not log_only and code == 0:
            mark.pop("open_from", None)
            keep_if_same(mark)
        return code
    keep_if_same(mark)
    sys.stdout.buffer.write(said)
    return code


sys.exit(main())
