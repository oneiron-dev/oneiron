"""sessions_recall_no_match.py: what a start costs when no note holds any of its words.

Count only bytes and a synthetic marker, never a proof or a reply. The room holds 64 Complete turns of 70,000 bytes;
no note holds the query word. A start may show none of those turns, but row t2-17 says it reads whole only the turns it
may show. It reads all 64 whole here, because `found_any` is false and every Complete turn becomes a candidate.
"""
import json, socket, socketserver, subprocess, sys, threading, time
from pathlib import Path

p, d, k, place, room = sys.argv[1:]
real = str(Path(d) / "a.seat")
prox = str(Path(d) / "meter")
env = dict(PATH="/usr/bin:/bin", ONEIRON_DOOR=real)
marker = "this-unshown-tail-427"
nbytes, ends = [], []


def call(verb, args):
    r = subprocess.run([p, "--as", k, "call", verb, "--place", place, json.dumps(args)], cwd=d, env=env, text=True, capture_output=True)
    assert r.returncode == 0, (verb, r.stderr[:100])
    x = json.loads(r.stdout)
    assert x["answer"] == "done"
    return x["output"]


class Meter(socketserver.StreamRequestHandler):
    def handle(self):
        with socket.socket(socket.AF_UNIX) as u:
            u.connect(real)
            with u.makefile("rb") as f:
                while line := self.rfile.readline():
                    u.sendall(line)
                    reply = f.readline()
                    nbytes.append(len(reply))
                    ends.append(reply.count(marker.encode()))
                    self.wfile.write(reply)


placing = dict(room=room, thread=None, head=None, answers=None, addressed=[], once_for=None,
               continues=None, regenerates=None, started_session=None)
prefix = "turn started with the vault's recall: 0 lines\nsession: older\nasked: "
first = prefix + "a" * (35000 - len(prefix))
last = "done and said: " + "x" * (35000 - len("done and said: ") - len(marker)) + marker
with socketserver.ThreadingUnixStreamServer(prox, Meter) as srv:
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    try:
        placing["head"] = call("talk.read.room", dict(room=room, after=None, rows=1, order="NewestFirst", limit=0))["head"]
        for _ in range(64):
            placing["head"] = call("talk.turn.post", dict(placing=placing,
                                                         parts=[dict(text=first, quote=None), dict(text=last, quote=None)],
                                                         end="Complete"))["turn"]
            placing["head"] = call("talk.read.room", dict(room=room, after=None, rows=1, order="NewestFirst", limit=0))["head"]
        nbytes.clear()
        ends.clear()
        t0 = time.monotonic()
        r = subprocess.run([p, "--as", k, "hook", "start", "--session", "meter", "--place", place, "--room", room,
                            "--query", "qzxvbn"], cwd=d, env=dict(env, ONEIRON_DOOR=prox),
                           capture_output=True, timeout=120)
        elapsed = (time.monotonic() - t0) * 1000
    finally:
        srv.shutdown()
        t.join()
assert r.returncode == 0 and not r.stderr, r.stderr[:200]
assert marker.encode() not in r.stdout, "a prior turn's body reached the start's output"
assert b"- turn " not in r.stdout, "the start rendered a prior turn"
wire = sum(nbytes)
print(f"64 Complete turns of 70,000 bytes; no note holds the query; reply_bytes={wire}, old_tail_markers_on_wire={sum(ends)}, start_ms={elapsed:.1f}", flush=True)
assert sum(ends) == 0, f"the start transferred {sum(ends)} prior-turn bodies on the wire although it may show none"
print("the start read headers alone: no 64-turn body transfer")
