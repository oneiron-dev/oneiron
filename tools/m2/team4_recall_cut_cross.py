"""TEAM3-09 CROSSED: what the cut-page recall does on a no match and on a match inside the cut.

The row t3-09-recall-no-match (hosts/node/src/hook.rs:160,913-940,1106-1118) scores a start's candidate
turns on ONE page cut to SCORE_BYTES=4096 per message: a turn the page gives whole is scored as it
stands, a cut turn is read whole only when its cut text holds one of the words. The original booked
check (tools/m2/sessions_recall_no_match.py) asserts only that a synthetic tail marker and "- turn " do
not appear. A narrow fix that sends headers alone, or trims tails, also passes it; it does not prove the
bound the row names, nor that a word inside the cut still recalls its turn.

Two phases in one scratch room of 64 Complete turns of 70,000 bytes:
  no-match  the query qzxvbn holds no note and no turn. The start must show no prior turn, move no tail
            marker, and report the reply bytes. The bound compared below is the size of ONE raw copy of
            all the turns: it distinguishes cut-page traffic from fetching the entire history.
  match     the newest turn carries "walnut" at about byte 2000 of its last message, inside the first
            4096 bytes. A start with that word must read that turn whole (a tail marker crosses the wire)
            and recall it by id. A fix that stops reading bodies cannot pass this phase.
Only bytes, synthetic markers and turn ids are counted; no note, proof, key or reply body of a real
person is read. Run by team4_recall_cut_cross.sh with M1_PROGRAM on the staged tree.
"""
import json, socket, socketserver, subprocess, sys, threading, time
from pathlib import Path

p, d, k, place, room = sys.argv[1:]
real = str(Path(d) / "a.seat")
prox = str(Path(d) / "meter")
env = dict(PATH="/usr/bin:/bin", ONEIRON_DOOR=real)
marker = "this-unshown-tail-427"
walnut = "walnut"
nbytes, ends = [], []


def call(verb, args):
    r = subprocess.run([p, "--as", k, "call", verb, "--place", place, json.dumps(args)], cwd=d, env=env, text=True, capture_output=True)
    assert r.returncode == 0, (verb, r.stderr[:300])
    x = json.loads(r.stdout)
    assert x["answer"] == "done", (verb, r.stdout[:300])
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
tail = "done and said: " + "x" * (35000 - len("done and said: ") - len(marker)) + marker
# the newest turn carries the match word inside the cut (about byte 2000 of its last message)
walnut_tail = "done and said: " + "y" * 2000 + " " + walnut + " " + "z" * (35000 - len("done and said: ") - 2002 - len(marker)) + marker
turns = []
with socketserver.ThreadingUnixStreamServer(prox, Meter) as srv:
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    try:
        placing["head"] = call("talk.read.room", dict(room=room, after=None, rows=1, order="NewestFirst", limit=0))["head"]
        for i in range(64):
            posted = call("talk.turn.post", dict(placing=placing,
                                                 parts=[dict(text=first, quote=None), dict(text=walnut_tail if i == 63 else tail, quote=None)],
                                                 end="Complete"))["turn"]
            turns.append(posted)
            placing["head"] = call("talk.read.room", dict(room=room, after=None, rows=1, order="NewestFirst", limit=0))["head"]
        # PHASE 1: no note and no turn holds qzxvbn
        nbytes.clear(); ends.clear()
        r = subprocess.run([p, "--as", k, "hook", "start", "--session", "meter1", "--place", place, "--room", room,
                            "--query", "qzxvbn"], cwd=d, env=dict(env, ONEIRON_DOOR=prox),
                           capture_output=True, timeout=180)
        assert r.returncode == 0 and not r.stderr, r.stderr[:300]
        assert marker.encode() not in r.stdout, "a prior turn's body reached the start's output"
        assert b"- turn " not in r.stdout, "the start rendered a prior turn"
        wire1 = sum(nbytes)
        assert sum(ends) == 0, f"the no-match start transferred {sum(ends)} prior-turn tails on the wire"
        assert wire1 < 64 * 70_000, f"no-match transferred {wire1} bytes: as many as one raw copy of the full history"
        print(f"no-match: green (reply_bytes={wire1}, old_tail_markers=0, no turn rendered; below raw full-history bytes)")
        # PHASE 2: walnut stands at about byte 2000 of the newest turn's last message, inside the 4096 cut
        nbytes.clear(); ends.clear()
        r2 = subprocess.run([p, "--as", k, "hook", "start", "--session", "meter2", "--place", place, "--room", room,
                             "--query", walnut], cwd=d, env=dict(env, ONEIRON_DOOR=prox, ONEIRON_REPLY_VIEW="whole"),
                            capture_output=True, timeout=180)
        assert r2.returncode == 0 and not r2.stderr, r2.stderr[:300]
        newest = turns[-1]
        needle = f"- turn {newest} in room {room}".encode()
        assert needle in r2.stdout, f"the word inside the cut did not recall the newest turn {newest} as '- turn {newest} in room {room}': {r2.stdout[-600:]!r}"
        wire2 = sum(nbytes)
        assert sum(ends) >= 1, f"the matching start did not read the matching turn whole: no tail marker on the wire ({wire2} bytes)"
        assert wire2 > 60_000, f"the matching start moved only {wire2} bytes: no whole turn was read"
        print(f"match-in-cut: green (turn {newest[:12]} recalled; reply_bytes={wire2}, old_tail_markers={sum(ends)} >= 1: the turn was read whole)")
    finally:
        srv.shutdown()
        t.join()
print("recall cut cross: green (a no-match start stays under the cut-page bound and renders nothing; a word inside the cut still recalls its whole turn)")
