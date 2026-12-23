#!/usr/bin/env python3
"""door_calls_outside_turns.py: the reader of tools/m2/door_calls_outside_turns.sh (row trial-door-calls-outside-turns).

    python3 -I door_calls_outside_turns.py <data folder> <door> <from> <to> <turns file> (--log <file> | --unit <name>)
        [--verbs <file>]
    python3 -I door_calls_outside_turns.py <data folder> <door> <from> <to> <turns file> --receipts [--place <place>]

READ ONLY. It reads what the door logged (from a file, or from the user unit's log by `journalctl --user -u <name>`): the
door's own log, which a host writes always (row door-logs-each-call-with-its-connection: `door.open: <unix ms> <connection>
<side> <actor kind> <actor id>` at a connection's first line, `door.call: <unix ms> <connection> <method> <verb> <act|read|->`
for each call, `door.close: ...`), or, from a host older than it, the `host.line: <unix ms> ...  <method> <verb> ...` lines
it writes when it runs with ONEIRON_TURN_TRACE (read only when the door's own log has no line in the stretch), the
store's journal (`<data folder>/oneiron.journal`: its records are counted by their frames; each record is sealed, so its
time and verb are not read here; the Owner's `vault.receipts` lists them, the source --receipts below), and, only when the log holds calls to sort into acts and reads, the door's own list of
verbs (`pack.list_verbs`, one read at the door, after <to>; --verbs <file> hands that list instead and the door is not
asked; the door's own log says act or read of each call from its receipt, and then the door is asked only for a call
whose answer had none). It performs no act, restarts nothing and prints no content of a row, no key and no host's name: times, the
tool's name, act or read, and a connection's number.

A CONNECTION at the door: an MCP server (a harness's session) asks the tool list (`pack.list_verbs`) at its start, and
asks it again before each tool call by a tool's name (its lookup of the verb, followed at once by the call). The door's
own log numbers its connections, but a client opens one a request (each call of `oneiron call`, each call of an MCP
server: a server is no connection of the door's), so a connection here is a server's, told by its tool list: a `pack.list_verbs` that no other call
follows within LOOKUP_SECS is a server's start, one that is followed is the lookup of that call and is told with it.
Inside a window the first server's start is the turn's own (a turn has ONE) and every further one is a connection beyond
it; outside every window each is a connection. A call a further connection makes after its tool list cannot be told
from the turn's own calls, and two servers that ask within LOOKUP_SECS of each other are told as one: that is the joint
the door lacks, and the line `joint:` says so.

Times: <from>, <to> and each window are unix seconds or local `YYYY-MM-DDTHH:MM:SS[.fff]`. The turns file: one window a
line, `<start> <end> [<name>]`; `#` starts a comment.
Lines: one a call that is not the turns' own (`<time> <act|read> <tool> connection <n|not recorded> ...`; from the door's
own log, under it `  at the door: connection <n>, <actor kind> <actor id>`, who the call proved), the kept facts
(`door log:`, `journal:`, `joint:`), and last `outside: A acts, R reads, C connections`. When the door logged no line at
all in the stretch (a host without the trace), nothing was measured: the last line says so with `?` for each count and
the exit is 3. Exit 0 measured, 2 usage, 1 a source that does not read.

--receipts: the source is the vault's own record and no door log is read. The Owner's call of `vault.receipts` at the
door (its Owners' socket; at --place when given) lists every receipt of the stretch in time order, page by page: the
time, act or read, the verb, the actor and the call of each. One line a call through a door (a person's call; a call
that left several receipts is one, an act when any wrote) outside every window, `<time> <act|read> <verb> actor <id>
call <id>`; the machine's and the packs' own work and a body's inner acts are counted and not listed. A PLAIN READ LEAVES
NO RECEIPT (row plain-reads-leave-no-signed-receipt), so a read is listed only when its receipt stands: it was refused or
held, or a row was written beside it. Every read is in the door's own log (--log, --unit). A receipt names no connection
either, so the last line is `outside: A acts, ? reads, ? connections` and the exit is 0 (the acts are measured).
"""
import datetime
import json
import os
import re
import socket
import subprocess
import sys

LIST = "pack.list_verbs"
# the Owner's list of the vault's receipts by time (row owner-lists-receipts-by-time)
RECEIPTS = "vault.receipts"
# a server asks its lookup and then the call itself at once (measured: 11 ms on an idle host)
LOOKUP_SECS = 1.0
LINE = re.compile(r"host\.line: (\d{12,}) \d+ \d+ (\S+) (\S+)")
TURN = re.compile(r"host\.(?:turn|line|call): (\d{12,}) ")
# the door's own log (row door-logs-each-call-with-its-connection), written with or without the trace
DOOR_CALL = re.compile(r"door\.call: (\d{12,}) (\d+) (\S+) (\S+) (act|read|-)(?: (\S+) (\S+))?")
DOOR_OPEN = re.compile(r"door\.open: (\d{12,}) (\d+) (\S+) (?:(\S+) (\S+)|-)")
DOOR = re.compile(r"door\.(?:open|call|close): (\d{12,}) ")


def usage(why):
    sys.stderr.write(f"door_calls_outside_turns: {why}\n")
    sys.exit(2)


def when(text):
    """Unix seconds of a time given as unix seconds or local ISO."""
    try:
        return float(text)
    except ValueError:
        pass
    try:
        return datetime.datetime.fromisoformat(text.replace(" ", "T")).timestamp()
    except ValueError:
        usage(f"{text!r} is no time (unix seconds or YYYY-MM-DDTHH:MM:SS)")


def shown(secs):
    return datetime.datetime.fromtimestamp(secs).strftime("%Y-%m-%d %H:%M:%S.%f")[:-3]


def windows_of(path):
    out = []
    try:
        lines = open(path, encoding="utf-8").read().splitlines()
    except OSError as e:
        usage(f"the turns file does not read: {e.strerror}")
    for n, line in enumerate(lines, 1):
        words = line.split("#", 1)[0].split()
        if not words:
            continue
        if len(words) < 2:
            usage(f"line {n} of the turns file is not '<start> <end> [<name>]'")
        start, end = when(words[0]), when(words[1])
        out.append((start, end, " ".join(words[2:]) or f"turn {len(out) + 1}"))
    return sorted(out)


def log_lines(source, name, start, end):
    if source == "--log":
        try:
            return open(name, encoding="utf-8", errors="replace").read().splitlines()
        except OSError as e:
            sys.stderr.write(f"door_calls_outside_turns: the log {name} does not read: {e.strerror}\n")
            sys.exit(1)
    command = ["journalctl", "--user", "-u", name, "--no-pager", "-o", "cat", "--since", f"@{int(start) - 60}", "--until", f"@{int(end) + 60}"]
    got = subprocess.run(command, capture_output=True, text=True)
    if got.returncode != 0:
        sys.stderr.write(f"door_calls_outside_turns: the log of the unit {name} does not read: {got.stderr.strip()[:200]}\n")
        sys.exit(1)
    return got.stdout.splitlines()


def own_log_calls(lines, start, end):
    """The calls of the door's own log from <start> to <end>, each `(time, verb, (connection, actor), act|read|-)`: the
    actor is the one at the end of the call's line, else the one of its connection's open line."""
    opened, calls = {}, []
    for m in map(DOOR_OPEN.search, lines):
        if m:
            opened.setdefault(m.group(2), []).append((float(m.group(1)) / 1000, f"{m.group(4)} {m.group(5)}" if m.group(4) else "no actor named"))
    for m in map(DOOR_CALL.search, lines):
        if not m or m.group(3) not in ("call", "calls") or m.group(4) == "-":
            continue
        t = float(m.group(1)) / 1000
        if start <= t <= end:
            number = m.group(2)
            actor = f"{m.group(6)} {m.group(7)}" if m.group(6) else max((o for o in opened.get(number, []) if o[0] <= t), default=(0, "no open line read"))[1]
            calls.append((t, m.group(4), (number, actor), m.group(5)))
    return calls


def journal_records(data):
    """The records of the store's journal by their frames (frame 0 is its head), and whether its end is whole."""
    path = os.path.join(data, "oneiron.journal")
    try:
        with open(path, "rb") as f:
            bytes_ = f.read()
    except OSError as e:
        return None, f"{path} does not read: {e.strerror}"
    at, frames = 0, 0
    while at + 40 <= len(bytes_):
        length = int.from_bytes(bytes_[at:at + 4], "little")
        if at + 40 + length > len(bytes_):
            break
        at += 40 + length
        frames += 1
    return max(frames - 1, 0), "" if at == len(bytes_) else f", and {len(bytes_) - at} bytes of a record being written"


def writes_of(door, verbs_file):
    """Each verb's `writes` from the door's own list of verbs."""
    if verbs_file:
        listed = json.load(open(verbs_file, encoding="utf-8"))
    else:
        s = socket.socket(socket.AF_UNIX)
        s.settimeout(120)
        try:
            s.connect(door)
            request = {"jsonrpc": "2.0", "id": 1, "method": "call", "params": {"verb": LIST, "args": None}}
            s.sendall((json.dumps(request) + "\n").encode())
            answer = json.loads(s.makefile("rb").readline())
        except (OSError, ValueError) as e:
            sys.stderr.write(f"door_calls_outside_turns: the door did not give its list of verbs: {e}\n")
            sys.exit(1)
        finally:
            s.close()
        listed = (answer.get("result") or {}).get("output")
        if not isinstance(listed, list):
            sys.stderr.write(f"door_calls_outside_turns: the door's list of verbs was refused: {json.dumps(answer.get('error'))[:200]}\n")
            sys.exit(1)
    listed = listed.get("output", listed) if isinstance(listed, dict) else listed
    return {v["name"]: bool(v.get("writes")) for v in listed if isinstance(v, dict) and "name" in v}


def door_call(door, verb, args, place):
    """One call at the door's socket as the Owner's side gives it: its output, or exit 1 with what it answered."""
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(120)
    params = {"verb": verb, "args": args}
    if place:
        params["place"] = place
    try:
        s.connect(door)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": "call", "params": params}) + "\n").encode())
        answer = json.loads(s.makefile("rb").readline())
    except (OSError, ValueError) as e:
        sys.stderr.write(f"door_calls_outside_turns: the door did not answer {verb}: {e}\n")
        sys.exit(1)
    finally:
        s.close()
    result = answer.get("result") or {}
    if "output" not in result or result.get("answer") not in (None, "done"):
        why = answer.get("error") or result.get("refused") or result
        sys.stderr.write(f"door_calls_outside_turns: {verb} was refused at the door: {json.dumps(why)[:300]}\n")
        sys.exit(1)
    return result["output"]


def receipts_of(door, start, end, place):
    """Every receipt from <start> to <end> by the Owner's `vault.receipts`, page after page, in time order."""
    out, after, pages = [], None, 0
    while True:
        page = door_call(door, RECEIPTS, {"from": int(start * 1000), "to": int(end * 1000), "after": after}, place)
        out.extend(page.get("receipts") or [])
        pages += 1
        after = page.get("next")
        if not after:
            return out, pages


def by_receipts(door, start, end, windows, place):
    """The source --receipts: the receipts of the stretch sorted against the turns. One line a call through a door (a
    person's call, no body's inner act) outside every window; the machine's and the packs' own work and the inner acts
    are counted in the kept facts. A call that left several receipts is one call: an act when any of them wrote. A plain
    read leaves no receipt: the reads are not measured here, and one whose receipt stands is listed."""
    receipts, pages = receipts_of(door, start, end, place)
    calls, own_work, inner = {}, 0, 0
    for r in receipts:
        if r.get("outer"):
            inner += 1
            continue
        if (r.get("actor") or {}).get("kind") != "Person":
            own_work += 1
            continue
        first = calls.setdefault(r["call"], dict(r))
        if r.get("did") == "act":
            first["did"] = "act"
    acts = reads = inside = 0
    for c in sorted(calls.values(), key=lambda c: (c["at"], c["receipt"])):
        t = c["at"] / 1000
        if any(w[0] <= t <= w[1] for w in windows):
            inside += 1
            continue
        kind = "act" if c.get("did") == "act" else "read"
        ended = "" if c.get("end") == "Applied" else f" (ended {c.get('end')})"
        print(f"{shown(t)} {kind} {c['verb']} actor {c['actor']['id']} call {c['call']}{ended}")
        acts, reads = acts + (kind == "act"), reads + (kind == "read")
    print(f"receipts: {len(receipts)} from {shown(start)} to {shown(end)} ({pages} page(s) of the Owner's {RECEIPTS}): {len(calls)} calls through a door, {inside} of them inside the turns ({len(windows)} windows); {own_work} the machine's or a pack's own work and {inner} inner acts of a body, not listed")
    print(f"joint: a plain read leaves no receipt (the {reads} read(s) listed were refused, held or have a row beside them), and a receipt names no connection (not the MCP server, not the harness's session): the reads and the connections are not measured by this source; the door's own log tells both (--log, --unit)")
    print(f"outside: {acts} acts, ? reads, ? connections")
    return 0


def main(argv):
    if len(argv) >= 6 and argv[5] == "--receipts":
        data, door, start, end, turns = argv[:5]
        place = argv[7] if len(argv) >= 8 and argv[6] == "--place" else None
        return by_receipts(door, when(start), when(end), windows_of(turns), place)
    if len(argv) < 7 or argv[5] not in ("--log", "--unit"):
        usage("python3 -I door_calls_outside_turns.py <data> <door> <from> <to> <turns file> (--log <file> | --unit <name> [--verbs <file>] | --receipts [--place <place>])")
    data, door, start, end, turns, source, name = argv[:7]
    verbs_file = argv[8] if len(argv) >= 9 and argv[7] == "--verbs" else None
    start, end = when(start), when(end)
    windows = windows_of(turns)
    lines = log_lines(source, name, start, end)
    # the door's own log when it has a line in the stretch, else the trace's lines (a host older than that log)
    door_logged = [t for t in (float(m.group(1)) / 1000 for m in map(DOOR.search, lines) if m) if start <= t <= end]
    logged = door_logged or [float(m.group(1)) / 1000 for m in map(TURN.search, lines) if m]
    in_stretch = [t for t in logged if start <= t <= end]
    calls = []
    if door_logged:
        calls = own_log_calls(lines, start, end)
    else:
        for m in map(LINE.search, lines):
            if not m or m.group(2) not in ("call", "calls"):
                continue
            t = float(m.group(1)) / 1000
            if start <= t <= end:
                calls.extend((t, verb, None, None) for verb in m.group(3).split("+") if verb and verb != "-")
    calls.sort(key=lambda c: (c[0], c[1]))
    records, rest = journal_records(data)
    writes = writes_of(door, verbs_file) if any(c[3] not in ("act", "read") for c in calls) else {}
    listed, acts, reads, connections, own_seen = [], 0, 0, 0, set()
    inside_calls = 0
    for i, (t, verb, at_door, did) in enumerate(calls):
        if verb == LIST and i + 1 < len(calls) and calls[i + 1][1] != LIST and calls[i + 1][0] - t <= LOOKUP_SECS:
            # the lookup of the call that follows: told with that call
            inside_calls += any(w[0] <= t <= w[1] for w in windows)
            continue
        window = next((w for w in windows if w[0] <= t <= w[1]), None)
        kind = did if did in ("act", "read") else "act" if writes.get(verb) else "read"
        door_line = f"\n  at the door: connection {at_door[0]}, {at_door[1]}" if at_door else ""
        tool = verb.replace(".", "_")
        if window is None:
            connection = "not recorded"
            if verb == LIST:
                connections += 1
                connection = f"{connections} (its tool list: a server started outside every turn)"
            listed.append(f"{shown(t)} {kind} {tool} connection {connection}{door_line}")
        elif verb == LIST and window in own_seen:
            connections += 1
            listed.append(f"{shown(t)} {kind} {tool} connection {connections} (its tool list: a second server inside the turn {window[2]}, {shown(window[0])} to {shown(window[1])}, beyond the turn's own){door_line}")
        else:
            if verb == LIST:
                own_seen.add(window)
            inside_calls += 1
            continue
        acts, reads = acts + (kind == "act"), reads + (kind == "read")
    for line in listed:
        print(line)
    if not in_stretch:
        print(f"door log: no line from {shown(start)} to {shown(end)}: neither the door's own log (door.call, of a host since row door-logs-each-call-with-its-connection) nor the trace's (a host run with ONEIRON_TURN_TRACE); {len(lines)} lines read")
    elif door_logged:
        numbers = {c[2][0] for c in calls}
        actors = {c[2][1] for c in calls}
        print(f"door log: {len(calls)} calls from {shown(start)} to {shown(end)} in the door's own log, {inside_calls} of them the turns' own ({len(windows)} windows); they came on {len(numbers)} connections of the door, proved as {len(actors)} actor(s)")
    else:
        print(f"door log: {len(calls)} calls from {shown(start)} to {shown(end)} in the trace's lines (a host older than the door's own log), {inside_calls} of them the turns' own ({len(windows)} windows)")
    if records is None:
        print(f"journal: {rest}")
    else:
        print(f"journal: {records} records kept, each sealed (its time, verb and actor are read inside the Gate alone){rest}; every act leaves one (its receipt), listed by time to the Owner by {RECEIPTS} (the source --receipts), and a plain read leaves none")
    if door_logged:
        print(f"joint: the door names its connection on each call and the actor it proved, but a client opens one a request (an MCP server too, and a foreign run with the company's own key proves the same person): a server is told by its tool list alone, so a call a further server makes after its tool list is not told from the turn's own, and two servers starting within {LOOKUP_SECS:g} s are told as one")
    else:
        print(f"joint: the door names no connection on a call (not in the trace's lines, not in the receipt): a connection is told by its tool list alone, so a call a further connection makes after its tool list is not told from the turn's own, and two servers starting within {LOOKUP_SECS:g} s are told as one")
    if not in_stretch:
        print("outside: ? acts, ? reads, ? connections (not measured: the door logged nothing in the stretch)")
        return 3
    print(f"outside: {acts} acts, {reads} reads, {connections} connections")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
