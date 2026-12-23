"""A far kit's hook line: the harness writes its log on this machine, and the vault's program runs on another one.

usage: python3 -I -c TEXT RUN... start|end|compact < the hook's event   (RUN: the words that run the hook there)

TEXT is this file after these lines; the kits carry it whole in their far hook lines (kits/claude/install.py,
tools/m2/attach.sh), so no checkout is needed when a hook runs. An end hands over every byte of the session's log, and of
those of its helpers' logs that changed, as `session_log` on the hook's standard input: no path of this machine, and
nothing of the log in the words of a command. A start marks here where its session's log lies. When the vault's recall is
given, it hands over by the same line, with `end`, the logs of sessions whose harness is gone, or has left them inside a
turn for this one, until the vault says that it keeps them (`session log kept: `, hosts/node/src/hook/live_import.rs). A
mark says where a log lies and which hooks it is for, and holds no word of it. An event that names no log goes on as it
came.
"""
import base64, hashlib, json, os, shlex, subprocess, sys, time
from pathlib import Path

KEPT = b"session log kept: "
IDS = ("session_id", "conversationId", "session", "rootConversationId")
PATHS = ("session_log", "transcript_path", "transcriptPath")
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
    return same and mark["open"] and mark["session"] != start["session"] and "conversationId" not in mark["ids"]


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


def logs(mark):
    """The log of the session where it lies now, then those of its helpers: each with the end of its path, which says
    whose it is."""
    log = Path(mark["log"])
    if log.parent.match(".system_generated/logs"):
        whole = log.with_name("transcript_full.jsonl")
        log = whole if whole.is_file() else log
        return [(log, "/".join(log.parts[-4:]))]
    if not log.is_file() and log.parent.parent.name == "projects":
        log = next(log.parent.parent.glob("*/" + log.name), log)
    helpers = sorted(log.with_suffix("").glob("subagents/**/agent-*.jsonl"))
    return [(log, log.name)] + [(path, str(path.relative_to(log.parent))) for path in helpers]


def stamp(path):
    facts = path.stat()
    return [facts.st_size, facts.st_mtime_ns]


def changed(mark, found):
    return [(path, name) for path, name in found if mark["sent"].get(name) != stamp(path)]


def hand(mark, event, line, within=None):
    """Runs the hook with the logs in its event: how it ended, what it printed, and whether the vault keeps them now."""
    own, *helpers = logs(mark)
    files, sent = [], {}
    for path, name in [own] + changed(mark, helpers):
        sent[name] = stamp(path)  # before the bytes: what is written since shows
        files.append({"name": name, "base64": base64.b64encode(path.read_bytes()).decode()})
    event = json.dumps(dict(event, session_log=files)).encode()
    done = subprocess.run(line, input=event, stdout=subprocess.PIPE, timeout=within)
    lines = done.stdout.splitlines(True)
    said = [line for line in lines if not line.startswith(KEPT)]
    if len(said) < len(lines):
        mark.update(sent=dict(mark["sent"], **sent), open=False, tries=0)
    return done.returncode, b"".join(said), len(said) < len(lines)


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
            if mark["open"] or changed(mark, logs(mark)):
                mark.update(tries=mark["tries"] + 1, tried=now)
                kept = hand(mark, mark["ids"], run[:-1] + ["end"], left)[2]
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
                keep(dict(mark, open=True))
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
    fresh = {"sent": {}, "tries": 0, "tried": 0}
    mark = dict(old or fresh, session=session, log=os.path.abspath(log), at=now, harness=harness(table), open=True,
                ids={k: event[k] for k in IDS if k in event})
    due = [] if verb == "end" else [read(file) for file in folder.glob("*.json")]
    due = sorted((m for m in due if m and (gone(m, table) or left(m, mark))), key=lambda m: m["at"])
    keep(mark)
    event = {k: v for k, v in event.items() if k not in PATHS}
    if verb == "start":
        code = subprocess.run(run, input=json.dumps(dict(event, session_log=[])).encode()).returncode
        recover([mark if m["session"] == session else m for m in due], session)
        return code
    try:
        code, said, _ = hand(mark, event, run)
    except OSError as e:
        if not any(event.get(k) is not None for k in SAID):
            event["unread"] = "the transcript %s could not be read: %s" % (log, e.strerror)
        return subprocess.run(run, input=json.dumps(event).encode()).returncode
    keep(mark)
    sys.stdout.buffer.write(said)
    return code


sys.exit(main())
