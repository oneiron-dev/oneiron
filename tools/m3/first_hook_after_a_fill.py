#!/usr/bin/env python3
"""first_hook_after_a_fill.py: the fill, the bursts and the clock of tools/m3/first_hook_after_a_fill.sh (row
m3-first-hook-after-a-fill-in-time). Run by that script alone, with the variables of tools/m3/ten_companies.py and
M3_LOG_A (A's run log, where ONEIRON_TURN_TRACE writes).
  fill               the fill of the ten companies check at its full size (ten_companies.fill)
  burst <turns>      <turns> more turns a company, ten at once (the fill again, smaller)
  handed <since> <what>  waits (at most 180 s) until A's trace says A handed its peer B units after <since> (B's start
                     again, unix seconds): the backlog of a peer that was away has left; says how the case was brought about
  first <case>       at once: the first hook start of c01 through a counting door, then the next ten hook starts; one line
                     with each inner call's seconds (the counting door's) and rows_read and wait (A's trace, host.line),
                     the seconds since the last write and the 1-minute load
  judge <ready...>   the bound of 5 s on every first hook start measured; the seconds from start to ready; the last line
"""
import json, os, socket, statistics, subprocess, sys, threading, time

T = os.environ["M3_T"]
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ten_companies as tc  # noqa: E402
from mcp_client import Red  # noqa: E402

BOUND = 5.0          # pre-registered by the row: the first hook start returns in at most 5 s
READY_LACKS = 30.0   # the seconds from start to ready over this print one LACKS line
LOG_A, DOOR_A = os.environ["M3_LOG_A"], os.environ["M3_DOOR_A"]
LAST = f"{T}/last_write"


def wrote_now():
    open(LAST, "w").write(repr(time.time()))


def since_write():
    try:
        return time.time() - float(open(LAST).read())
    except (OSError, ValueError):
        return float("nan")


def rows_read():
    return tc.rows_read()


class Counting:
    """A door in front of the seats' side of A's door: each line a hook sends is passed on as it came, and its seconds
    (as the hook waits for it) and the rows A's store read for it (the door's rows_read before and after) are kept."""
    def __init__(self, path, up):
        self.path, self.up, self.calls, self.lock = path, up, [], threading.Lock()
        try:
            os.unlink(path)
        except OSError:
            pass
        self.so = socket.socket(socket.AF_UNIX)
        self.so.bind(path)
        self.so.listen(64)
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            try:
                c, _ = self.so.accept()
            except OSError:
                return
            threading.Thread(target=self.one, args=(c,), daemon=True).start()

    def one(self, c):
        try:
            self.passed_on(c)
        except Exception as e:  # kept for the red line: what the counting door met, not hidden in a thread's trace
            import traceback
            with open(f"{T}/counting.err", "a") as f:
                f.write(f"{time.time():.3f} {type(e).__name__}: {e}\n{traceback.format_exc()}\n")

    def passed_on(self, c):
        with c, socket.socket(socket.AF_UNIX) as up:
            for k in range(20):  # a door under load may refuse a connection for a moment: tried again, 50 ms apart
                try:
                    up.connect(self.up)
                    break
                except (BlockingIOError, ConnectionRefusedError, InterruptedError):
                    if k == 19:
                        raise
                    time.sleep(0.05)
            cf, uf = c.makefile("rb"), up.makefile("rb")
            line = cf.readline()
            if not line:
                return
            try:
                req = json.loads(line)
                method = req.get("method", "-")
                verb = (req.get("params") or {}).get("verb", "-") if isinstance(req.get("params"), dict) else "-"
            except ValueError:
                method, verb = "-", "-"
            # Nothing is asked of A beside the line (a question of A's own would wait behind A's turn as the line does,
            # and add its wait to the hook's): the rows A's store read for the line are read from A's trace.
            t0 = time.monotonic()
            up.sendall(line)
            answer = uf.readline()
            secs = time.monotonic() - t0
            c.sendall(answer)
            with self.lock:
                self.calls.append({"method": method, "verb": verb, "secs": secs, "rows": None, "end": time.time()})
            # anything more on the connection is passed on both ways
            def pipe(a, b):
                try:
                    while True:
                        d = a.recv(65536)
                        if not d:
                            break
                        b.sendall(d)
                except OSError:
                    pass
            th = threading.Thread(target=pipe, args=(up, c), daemon=True)
            th.start()
            pipe(c, up)
            th.join(timeout=1)

    def take(self):
        with self.lock:
            got, self.calls = self.calls, []
        return got


def log_size():
    try:
        return os.path.getsize(LOG_A)
    except OSError:
        return 0


def trace_since(offset):
    """The lines ONEIRON_TURN_TRACE wrote to A's run log since `offset`: the host's turns and the lines it answered."""
    try:
        with open(LOG_A, "rb") as f:
            f.seek(offset)
            text = f.read().decode("utf-8", "replace")
    except OSError:
        return [], []
    turns, lines = [], []
    for l in text.splitlines():
        w = l.split()
        if l.startswith("host.turn: ") and len(w) >= 4:
            parts = dict(x.split("=", 1) for x in w[3:] if "=" in x)
            turns.append({"end": int(w[1]), "ms": int(w[2]), **{k: int(v) for k, v in parts.items() if v.isdigit()}})
        elif l.startswith("host.line: ") and len(w) >= 6:
            rows = next((int(x[5:]) for x in w[6:] if x.startswith("rows=") and x[5:].isdigit()), None)
            lines.append({"end": int(w[1]), "ms": int(w[2]), "waited": int(w[3]), "method": w[4], "verb": w[5], "rows": rows})
    return turns, lines


BEHIND = f"{T}/behind.json"
HANDED_WAIT = 180.0  # A's pause for a refused path doubles up to 60 s: its next try after B's start comes within that


def handed(since, what):
    """Waits until A's trace has a `host.sent:` line after `since` (B started again): A handed B the backlog of what was
    written while B was away. The first hook start that follows at once runs while B is behind."""
    t0 = time.monotonic()
    refused = 0
    while True:
        try:
            text = open(LOG_A, "rb").read().decode("utf-8", "replace")
        except OSError:
            text = ""
        sent = []
        for l in text.splitlines():
            w = l.split()
            if l.startswith("host.sent: ") and len(w) >= 4 and w[1].isdigit() and int(w[1]) >= since * 1000:
                parts = dict(x.split("=", 1) for x in w[3:] if "=" in x)
                sent.append({"end": int(w[1]) / 1000, "units": int(parts.get("units", "0")), "out": int(parts.get("out", "0")) / 1000})
        refused = text.count("host.path: ")
        got = [x for x in sent if x["units"] > 0]
        if got:
            x = got[0]
            rec = {"what": what, "after_start": x["end"] - since, "units": x["units"], "out": x["out"], "since_write": since_write(), "refused": refused}
            open(BEHIND, "w").write(json.dumps(rec))
            print(f"behind ({what}): B was stopped before the burst (A's hand-overs to it refused meanwhile; {refused} host.path lines in A's log so far) and started again after its last write;"
                  f" A handed it the backlog {rec['after_start']:.2f} s after its start ({x['units']} units, that turn's out {x['out']:.2f} s), {rec['since_write']:.1f} s after the last write;"
                  " the first hook start follows at once, while B has the backlog to apply")
            return rec
        if time.monotonic() - t0 > HANDED_WAIT:
            raise Red(f"the case B behind was not brought about ({what}): A's trace says no hand-over to B in {HANDED_WAIT:.0f} s after B's start ({len(sent)} host.sent lines, none with units)")
        time.sleep(0.05)


def hook_start(door, c, task):
    kit = tc.Kit(c)
    t0 = time.monotonic()
    p = subprocess.run(["bash", "-c", kit.export + f" && export ONEIRON_DOOR={door} && " + kit.hook1], cwd=c["folder"],
                       env={"PATH": "/usr/bin:/bin", "TASK": task}, capture_output=True, text=True, timeout=600)
    secs = time.monotonic() - t0
    if p.returncode or "oneiron hook:" in p.stderr:
        met = open(f"{T}/counting.err").read().splitlines()[0] if os.path.exists(f"{T}/counting.err") else "nothing"
        raise Red(f"{c['name']}'s hook start gave exit {p.returncode} after {secs:.2f} s: {tc.flat(p.stderr)[:240]} (the counting door met: {met[:200]})")
    return secs


def first(case):
    cs = tc.companies()
    door = Counting(f"{T}/counting.door", tc.Kit(cs[0]).four["ONEIRON_DOOR"])
    since, load = since_write(), os.getloadavg()[0]
    off, wall0 = log_size(), time.time()
    secs = hook_start(door.path, cs[0], f"c01 {case}: where does the alder ledger stand")
    calls = door.take()
    turns, lines = trace_since(off)
    nxt = []
    for i in range(10):
        c = cs[(i + 1) % len(cs)]
        nxt.append(hook_start(door.path if tc.Kit(c).four["ONEIRON_DOOR"] == door.up else tc.Kit(c).four["ONEIRON_DOOR"], c, f"{c['name']} {case}, next {i + 1}: where does the {c['word']} ledger stand"))
        door.take()
    med = statistics.median(nxt)
    # each line the hook sent but its beats (answered on the door's thread, beside the loop) is a line of A's loop: the
    # trace's lines of the window, in their order, give each its rows and its wait (no other client calls A meanwhile)
    inner = [x for x in calls if x["method"] != "beat"]
    beats = [x for x in calls if x["method"] == "beat"]
    traced = [l for l in lines if l["method"] not in ("beat", "status", "rows_read")]
    for x, l in zip(inner, traced):
        if l["method"] == x["method"]:
            x["rows"], x["waited"], x["answering"] = l["rows"], l["waited"] / 1000, l["ms"] / 1000
            if x["verb"] == "-" and l["verb"] != "-":
                x["verb"] = f"{x['method']} {l['verb']}"
    in_calls = sum(x["secs"] for x in inner)
    pay = max(inner, key=lambda x: x["secs"]) if inner else None
    # what the host did meanwhile: its longest turn in the hook's window, and the longest any line waited at its door
    long_turn = max(turns, key=lambda t: t["ms"]) if turns else None
    long_wait = max(lines, key=lambda l: l["waited"]) if lines else None
    behind = None
    if "B behind" in case and os.path.exists(BEHIND):
        behind = json.load(open(BEHIND))
        os.unlink(BEHIND)
    rec = {"case": case, "behind": behind, "first": secs, "next": nxt, "median": med, "since_write": since, "load": load, "calls": inner,
           "beats": len(beats), "in_calls": in_calls, "pay": pay, "long_turn": long_turn, "long_wait": long_wait,
           "turns_in_window": len(turns), "rows": sum(x["rows"] or 0 for x in inner), "beat_secs": sum(x["secs"] for x in beats)}
    with open(f"{T}/firsts.jsonl", "a") as f:
        f.write(json.dumps(rec) + "\n")
    calls_text = ", ".join(f"{x['verb'] if x['verb'] != '-' else x['method']} {x['secs']:.2f} s {'?' if x['rows'] is None else x['rows']} rows"
                           + (f" (waited {x['waited']:.2f} s for A's loop, answered in {x['answering']:.2f} s)" if 'waited' in x else "") for x in inner)
    host = ""
    if long_turn:
        host = (f"; the host's longest turn meanwhile {long_turn['ms'] / 1000:.2f} s (in {long_turn.get('in', 0) / 1000:.2f} tick {long_turn.get('tick', 0) / 1000:.2f}"
                f" out {long_turn.get('out', 0) / 1000:.2f} keys {long_turn.get('keys', 0) / 1000:.2f} s) of {len(turns)} turns")
    if long_wait:
        host += f"; the longest wait of a line at the door {long_wait['waited'] / 1000:.2f} s ({long_wait['method']} {long_wait['verb']}, answered in {long_wait['ms'] / 1000:.2f} s)"
    waited = sum(x.get("waited", 0) for x in inner)
    payline = (f"the paying call: {pay['verb'] if pay['verb'] != '-' else pay['method']} {pay['secs']:.2f} s of {secs:.2f} s, {pay['rows']} rows" if pay else "no inner call seen")
    payline += f"; of the inner calls' {in_calls:.2f} s, {waited:.2f} s waited for A's loop to end a turn; {len(beats)} beats {rec['beat_secs']:.2f} s"
    if long_turn and long_turn.get("out", 0) >= max(long_turn.get("in", 0), long_turn.get("tick", 0)) and waited > in_calls / 2:
        payline += " (what pays: A's loop carrying out to its peer, the hand-over of the fill's writes, during which no line at A's door is answered)"
    elif long_turn and long_turn.get("tick", 0) >= max(long_turn.get("in", 0), long_turn.get("out", 0)) and waited > in_calls / 2:
        payline += " (what pays: A's tick, during which no line at A's door is answered)"
    elif long_turn and waited > in_calls / 2:
        payline += " (what pays: A's loop carrying in what its peer handed, during which no line at A's door is answered)"
    print(f"first {case}: the first hook start {secs:.2f} s ({'within' if secs <= BOUND else 'OVER'} {BOUND:.0f} s), {since:.1f} s after the last write, 1-minute load {load:.2f};"
          f" the median of the next ten {med:.2f} s (" + ", ".join(f"{x:.2f}" for x in nxt) + f"); inner calls {len(inner)}, {in_calls:.2f} s and {rec['rows']} rows in all"
          f" (outside them, the hook's own {max(0.0, secs - in_calls):.2f} s): {calls_text}; {payline}{host}")
    return rec


def burst(n):
    """`n` more turns into each company's room, ten at once, by talk_turn_post through each kit's MCP server (the fill's
    way; each room's head read once, then each post after the last)."""
    cs = tc.companies()
    have, why = {}, {}

    def one(c):
        kit = tc.Kit(c)
        try:
            s = kit.session()
            try:
                head = tc.head_of(s, c)
                for k in range(n):
                    a = tc.post_args(kit, c["room"], head, f"{c['name']} burst turn {k + 1}: the {c['word']} ledger, margin note {k + 1}", owner=False)
                    head = s.done("talk_turn_post", a, None, c["person"])["turn"]
                have[c["name"]] = n
            finally:
                s.close()
        except Exception as e:
            why[c["name"]] = f"{type(e).__name__}: {e}"
    t0 = time.monotonic()
    threads = [threading.Thread(target=one, args=(c,)) for c in cs]
    for th in threads:
        th.start()
    for th in threads:
        th.join()
    wrote_now()
    if why:
        raise Red("the burst: " + "; ".join(f"{k}: {v[:200]}" for k, v in why.items()))
    print(f"burst: {n} more turns a company, ten at once, in {time.monotonic() - t0:.1f} s (" + ", ".join(f"{k} +{v}" for k, v in sorted(have.items())) + ")")


def fill():
    cs = tc.companies()
    want = int(os.environ["M3_FILL"])
    t0 = time.monotonic()
    have, why = tc.fill(cs, want, 600)
    wrote_now()
    secs = time.monotonic() - t0
    if why:
        raise Red("the fill: " + "; ".join(f"{k}: {v[:200]}" for k, v in why.items()))
    print(f"fill: {'green' if min(have.values()) >= want else 'cut at 10 minutes'} in {secs:.1f} s: the rooms hold " + ", ".join(f"{k} {v}" for k, v in sorted(have.items()))
          + f" turns ({sum(have.values())} in all, by talk_turn_post through each kit's MCP server, ten at once; the last write at the fill's end)")


def judge(ready):
    recs = [json.loads(l) for l in open(f"{T}/firsts.jsonl")]
    over = [r for r in recs if r["first"] > BOUND]
    lacks = []
    for i, s in enumerate(ready):
        if s > READY_LACKS:
            lacks.append(f"LACKS: restart {i + 1}: the vault's process answered ready {s:.2f} s after its start, over {READY_LACKS:.0f} s")
    print("ready: from start to ready after each restart " + ", ".join(f"{s:.2f}" for s in ready) + " s")
    pays = {}
    for r in recs:
        if r["pay"]:
            v = r["pay"]["verb"] if r["pay"]["verb"] != "-" else r["pay"]["method"]
            pays.setdefault(v, []).append(r["pay"]["secs"])
    top = max(pays.items(), key=lambda kv: max(kv[1])) if pays else ("none", [0])
    print(f"paying: the inner call that took most in the first hook starts is {top[0]} ({', '.join(f'{x:.2f}' for x in top[1])} s); by case: "
          + "; ".join(f"{r['case']} {(r['pay'] or {}).get('verb', '-')} {(r['pay'] or {}).get('secs', 0):.2f} s" for r in recs))
    for l in lacks:
        print(l)
    summary = ", ".join(f"{r['case']} {r['first']:.2f} s (next ten {r['median']:.2f} s)" for r in recs)
    behind = [r for r in recs if r.get("behind")]
    print(f"behind: the case where the cost was seen (B behind, A handing it the backlog) brought about {len(behind)} times: "
          + "; ".join(f"{r['case']}: the hand-over {r['behind']['units']} units {r['behind']['after_start']:.2f} s after B's start, the first hook start {r['first']:.2f} s" for r in behind))
    if len(behind) < 3:
        raise Red(f"the case B behind was brought about {len(behind)} times, not three: the bound was not tried there; all: {summary}")
    if over:
        raise Red(f"the first hook start took over {BOUND:.0f} s in {len(over)} of {len(recs)} cases: " + ", ".join(f"{r['case']} {r['first']:.2f} s" for r in over) + f"; all: {summary}")
    print(f"first hook after a fill: green: every first hook start within {BOUND:.0f} s ({summary}); the paying call {top[0]}; {len(lacks)} LACKS line{'' if len(lacks) == 1 else 's'}")


if __name__ == "__main__":
    try:
        if sys.argv[1] == "fill":
            fill()
        elif sys.argv[1] == "burst":
            burst(int(sys.argv[2]))
        elif sys.argv[1] == "handed":
            handed(float(sys.argv[2]), sys.argv[3])
        elif sys.argv[1] == "first":
            first(sys.argv[2])
        else:
            judge([float(x) for x in sys.argv[2:]])
    except Red as e:
        print(f"first hook after a fill: red, {e}")
        sys.exit(1)
    except Exception as e:
        print(f"first hook after a fill: red, {type(e).__name__}: {e}")
        sys.exit(1)
