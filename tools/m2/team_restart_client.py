"""team_restart_client.py: the eight seats of tools/m2/team_restart.sh, one thread each, together.
Each seat holds only its key folder and the seats' side of the door on A. A phase is run from a plan:
  start: `hook start --query <ask>` (opens the seat's turn in its own room and place)
  end:   `hook end` with `asked: <ask>` / `done and said: <said>` (completes the turn its own start opened)
A barrier holds the eight at the phase's start, so they start/end at the same moment. No MCP, no model.
  python3 -I team_restart_client.py <plan.json>
plan: {"program","door","tmp","phase","secs","seats":[{"person","key","room","place","ask","said","turn"?}]}
One JSON line on standard output: {"ok":true,"seats":[...]} or {"ok":false,"why":<first unexpected answer>}; exit 0/1.
"""
import json
import subprocess
import sys
import threading
import time

OPENED = "turn started with the vault's recall"


def main():
    plan = json.load(open(sys.argv[1]))
    program, door, tmp = plan["program"], plan["door"], plan.get("tmp", ".")
    phase, secs = plan["phase"], plan.get("secs", 120)
    seats = plan["seats"]
    n = len(seats)
    barrier = threading.Barrier(n)
    results = [None] * n
    failed = []
    lock = threading.Lock()

    def env_of(seat):
        return {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": seat["key"],
                "ONEIRON_PLACE": seat["place"], "ONEIRON_ROOM": seat["room"]}

    def run(i):
        seat = seats[i]
        try:
            barrier.wait(timeout=secs * 4)
            t0 = time.monotonic()
            if phase == "start":
                p = subprocess.run([program, "hook", "start", "--query", seat["ask"]], capture_output=True,
                                   text=True, timeout=secs, env=env_of(seat), cwd=tmp)
            elif phase == "end":
                stdin = "asked: %s\ndone and said: %s\n" % (seat["ask"], seat["said"])
                p = subprocess.run([program, "hook", "end"], input=stdin, capture_output=True, text=True,
                                   timeout=secs, env=env_of(seat), cwd=tmp)
            else:
                raise ValueError("unknown phase %r" % phase)
            took = round(time.monotonic() - t0, 2)
            said = [line for line in p.stderr.splitlines() if line.startswith("oneiron hook:")]
            if p.returncode != 0 or said:
                raise AssertionError("seat %d's hook %s gave exit %d: %s" % (
                    i + 1, phase, p.returncode, " ".join((said[0] if said else p.stderr + p.stdout).split())[:300]))
            out = " ".join(p.stdout.split())
            if phase == "start":
                if out and not out.startswith("the vault recalls"):
                    raise AssertionError("seat %d's hook start printed neither the recall nor nothing: %s" % (i + 1, out[:300]))
                results[i] = {"seat": i + 1, "person": seat["person"], "start_secs": took, "recall_lines": len(p.stdout.splitlines())}
                return
            if not out.startswith("kept turn "):
                raise AssertionError("seat %d's hook end kept no turn: %s" % (i + 1, out[:300]))
            turn = out.split()[2]
            if seat.get("turn") and turn != seat["turn"]:
                raise AssertionError("seat %d's hook end kept the turn %s, not the turn %s its start opened" % (
                    i + 1, turn[:12], seat["turn"][:12]))
            results[i] = {"seat": i + 1, "person": seat["person"], "turn": turn, "end_secs": took}
        except Exception as e:  # noqa: BLE001 - the first unexpected answer is the report
            with lock:
                failed.append("seat %d: %s: %s" % (i + 1, type(e).__name__, e))
            barrier.abort()

    threads = [threading.Thread(target=run, args=(i,)) for i in range(n)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    if failed:
        print(json.dumps({"ok": False, "why": failed[0]}))
        return 1
    print(json.dumps({"ok": True, "seats": results}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
