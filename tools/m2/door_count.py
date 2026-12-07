#!/usr/bin/env python3
"""door_count.py: a door proxy that records what was asked, by name alone, and relays to the real door.

    python3 -I door_count.py <listen socket> <real door socket> <log file>

The program under test finds the door at <listen socket>; each request line it writes is recorded in
<log file> as one line `<method><TAB><verb>` (the verb of a `call`, or `-` for a request that names
none) and then written to <real door socket>; the door's answer is relayed back. Only the method and
the verb are kept: no argument, no challenge, no signature and no text of any request is written
anywhere. One connection carries one request and its answer (the door's clients open a connection per
request), and a connection that stays open for several requests is relayed as it comes. Nothing is
judged here: this is a count of what the program asked, not a fence.
"""
import json
import os
import socket
import sys
import threading

listen, target, log = sys.argv[1:4]
try:
    os.unlink(listen)
except FileNotFoundError:
    pass


def named(line: bytes) -> bytes:
    """The method and verb of one request, and nothing else of it."""
    try:
        request = json.loads(line)
    except Exception:
        return b"unreadable\t-\n"
    method = request.get("method") if isinstance(request, dict) else None
    params = request.get("params") if isinstance(request, dict) else None
    verb = params.get("verb") if isinstance(params, dict) else None
    return ("%s\t%s\n" % (method if isinstance(method, str) else "-", verb if isinstance(verb, str) else "-")).encode()


server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
server.bind(listen)
server.listen(16)
lock = threading.Lock()


def relay(client: socket.socket) -> None:
    up = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    up.connect(target)
    reader = client.makefile("rb")
    answers = up.makefile("rb")
    try:
        for line in reader:
            with lock, open(log, "ab") as out:
                out.write(named(line))
            up.sendall(line)
            answer = answers.readline()
            if not answer:
                break
            client.sendall(answer)
    finally:
        reader.close()
        answers.close()
        client.close()
        up.close()


while True:
    connection, _ = server.accept()
    threading.Thread(target=relay, args=(connection,), daemon=True).start()
