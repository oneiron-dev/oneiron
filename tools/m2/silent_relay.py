#!/usr/bin/env python3
"""silent_relay.py: a relay between two Unix sockets that can go silent while its sockets stay open: the stall of a
forward as the trial's path showed it on 9 Dec (a forward that still takes connections and carries no byte), for a
check's own vault (tools/m2/call_told_when_path_is_down.sh); never the trial's units or vault.
  python3 -I tools/m2/silent_relay.py <its socket> <the door it relays to> <mode file>
The mode file holds one word, read before each read and each write of bytes:
  pass               bytes pass both ways (no file, or an empty one, is pass)
  silent             no byte passes either way; connections are taken and held open
  cut-after:<text>   bytes pass both ways until bytes to the door that hold <text> passed in; then the relay writes
                     silent in the mode file itself, so the answer to them is held (the request left, its reply does not)
Held bytes are kept and passed when the mode passes again. It runs until it is killed."""
import os
import socket
import sys
import threading
import time


def mode(path):
    try:
        with open(path) as f:
            return f.read().strip() or "pass"
    except OSError:
        return "pass"


def held(path):
    while mode(path) == "silent":
        time.sleep(0.05)


def pump(src, dst, path, to_door):
    try:
        while True:
            held(path)
            data = src.recv(65536)
            if not data:
                break
            held(path)
            dst.sendall(data)
            now = mode(path)
            if to_door and now.startswith("cut-after:") and now[len("cut-after:"):].encode() in data:
                with open(path + ".new", "w") as f:
                    f.write("silent\n")
                os.replace(path + ".new", path)
    except OSError:
        pass
    finally:
        for s in (src, dst):
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def main():
    if len(sys.argv) != 4:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    at, door, path = sys.argv[1:]
    if os.path.exists(at):
        os.unlink(at)
    srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    srv.bind(at)
    srv.listen(64)
    while True:
        caller, _ = srv.accept()
        up = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            up.connect(door)
        except OSError:
            caller.close()
            continue
        threading.Thread(target=pump, args=(caller, up, path, True), daemon=True).start()
        threading.Thread(target=pump, args=(up, caller, path, False), daemon=True).start()


if __name__ == "__main__":
    main()
