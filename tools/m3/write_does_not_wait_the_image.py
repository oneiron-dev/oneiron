#!/usr/bin/env python3
"""write_does_not_wait_the_image.py: the fill, the probe, the kill and the read-back of tools/m3/write_does_not_wait_the_image.sh
(row m3-write-does-not-wait-the-image). Run by that script alone, with M3_SIDE (the vault's folder: company.json, the door,
A's data folder and A's process), M3_LOG (A's standard error, with ONEIRON_TURN_TRACE), M3_M2, M3_HERE and M3_ACTS. The fill
is tools/m3/write_flat_in_old_vault.py's own (its mix and batches). One line a 2000 acts, one an image write, the last line."""
import json, os, re, signal, subprocess, sys, threading, time

SIDE, LOG, HERE = os.environ["M3_SIDE"], os.environ["M3_LOG"], os.environ["M3_HERE"]
os.environ["M3_OLD"] = os.environ["M3_NEW"] = SIDE
ACTS = int(os.environ.get("M3_ACTS", "20000"))
SLICE = 2000
EVERY = 0.15          # the probe's pace: one note every 0.15 s
LOOP_BOUND = 0.25     # (1) the loop's own part of a turn (its tick, with the store's step) beside an image write: the part of
                      #     the tick from the moment taken to the journal's cut (a tick's work before the moment is no wait)
CUT_BOUND = 0.25      # (1) the time the journal's cut holds the journal
IMAGES_LEAST = 3
KILL_AT = 2           # (2) the image write in whose middle A is killed
sys.path.insert(0, HERE)
import write_flat_in_old_vault as flat  # noqa: E402
from write_flat_in_old_vault import Red, Side, fill, found, note, words  # noqa: E402

TEXT = f"the probe wrote: {words(4242, 17)}"


def store_folder(data):
    for root, _, files in os.walk(data):
        if "oneiron.journal" in files:
            return root
    return None


class Watch:
    """The store's folder, every 20 ms: an image's temporary file seen first begins a window, its name seen ends it."""
    def __init__(self, folder):
        self.folder, self.windows, self.stop, self.lock = folder, [], False, threading.Lock()
        self.open = None   # (generation, start)

    def run(self):
        seen = set()
        while not self.stop:
            try:
                names = set(os.listdir(self.folder))
            except OSError:
                names = set()
            now = time.time()
            with self.lock:
                for n in names - seen:
                    m = re.fullmatch(r"oneiron\.image\.(\d+)(\.tmp)?", n)
                    if not m:
                        continue
                    g = int(m.group(1))
                    if m.group(2) and self.open is None:
                        self.open = (g, now)
                    elif not m.group(2):
                        start = self.open[1] if self.open and self.open[0] == g else now
                        self.windows.append({"gen": g, "start": start, "end": now, "how": "whole"})
                        self.open = None
            seen = names
            time.sleep(0.02)

    def in_middle(self):
        with self.lock:
            return self.open is not None and time.time() - self.open[1] >= 0.1

    def cut(self, at):
        with self.lock:
            if self.open:
                self.windows.append({"gen": self.open[0], "start": self.open[1], "end": at, "how": "killed"})
                self.open = None


class Probe:
    """ONE note of one size, again and again, by the Owner at A's door."""
    def __init__(self, side):
        self.side, self.stop, self.k = side, False, 0
        self.sent = []   # (send, answered or None, note id or None, title)
        self.paused = threading.Event()

    def run(self):
        while not self.stop:
            if self.paused.is_set():
                time.sleep(0.05)
                continue
            self.k += 1
            title = f"probe note {self.k:06d}"
            t0 = time.time()
            nid, t1 = None, None
            try:
                out = self.side.call("notes.create", note("observation", title, TEXT))
                t1 = time.time()
                nid = found(out.get("output"), "note")
            except Exception:
                pass
            self.sent.append((t0, t1 if nid else None, nid, title))
            time.sleep(max(0.0, EVERY - (time.time() - t0)))


def proc_of(pid):
    argv = open(f"/proc/{pid}/cmdline", "rb").read().split(b"\0")[:-1]
    env = dict(x.split(b"=", 1) for x in open(f"/proc/{pid}/environ", "rb").read().split(b"\0") if b"=" in x)
    return [a.decode() for a in argv], os.readlink(f"/proc/{pid}/cwd"), {k.decode(): v.decode() for k, v in env.items()}


def gone(pid):
    """Ended whole: reaped, or a zombie whose last thread ended (a thread still in a write holds the files)."""
    try:
        st = dict(l.split(":", 1) for l in open(f"/proc/{pid}/status") if ":" in l)
        return "Z" in st.get("State", "") and int(st.get("Threads", "1").strip()) <= 1
    except (OSError, ValueError):
        return True


def start_again(argv, cwd, env, side, most=300):
    """A started again as it ran; a start refused while the killed one still lets go of its files is tried again."""
    t0, tries = time.time(), 0
    while time.time() - t0 < most:
        tries += 1
        log = open(LOG, "ab")
        p = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)
        log.close()
        while p.poll() is None and time.time() - t0 < most:
            try:
                if (side.ask("status", {}).get("result") or {}).get("commit") is not None:
                    return p, time.time() - t0, tries
            except Exception:
                pass
            time.sleep(0.25)
        p.wait()
        time.sleep(0.5)
    raise Red(f"A did not answer status in {most} s after it was started again ({tries} starts)")


def up(side, most=300):
    t0 = time.time()
    while time.time() - t0 < most:
        try:
            if (side.ask("status", {}).get("result") or {}).get("commit") is not None:
                return time.time() - t0
        except Exception:
            pass
        time.sleep(0.25)
    raise Red(f"A did not answer status in {most} s after it was started again")


def trace():
    turns, lines, images = [], [], []
    for l in open(LOG, errors="replace"):
        p = l.split()
        try:
            if l.startswith("host.turn: "):
                end, took = int(p[1]), int(p[2])
                part = dict(x.split("=", 1) for x in p[3:6])
                turns.append((end - took, end, int(part["in"]), int(part["tick"]), int(part["out"]), " ".join(p[6:])))
            elif l.startswith("host.line: ") and len(p) >= 6 and p[4] == "calls" and p[5] == "notes.create":
                end, answer, waited = int(p[1]), int(p[2]), int(p[3])
                lines.append((end - answer - waited, end - answer, end))
            elif l.startswith("store.image: "):
                images.append((int(p[1]), p[2], p[3:]))
        except (ValueError, IndexError):
            pass
    return turns, lines, images


def overlap(a0, a1, b0, b1):
    return max(0.0, min(a1, b1) - max(a0, b0))


def main():
    side = Side("old", SIDE)
    side.s = side.session()
    side.head = side.room_head()
    folder = store_folder(side.data)
    if not folder:
        raise Red(f"no store folder (oneiron.journal) under {side.data}")
    watch, probe = Watch(folder), Probe(side)
    tw, tp = threading.Thread(target=watch.run, daemon=True), threading.Thread(target=probe.run, daemon=True)
    tw.start()
    w0 = time.time()
    tp.start()
    killed, killing = {}, []

    def killer():
        # (2) in the middle of the KILL_AT-th image write (or the first after it): its temporary file on the disk 0.1 s at
        # least, its name not yet
        while not killed and not probe.stop:
            if len(watch.windows) >= KILL_AT - 1 and watch.in_middle():
                pid = side.pid
                argv, cwd, env = proc_of(pid)
                at = time.time()
                killing.append(at)
                os.kill(pid, signal.SIGKILL)
                watch.cut(at)
                while not gone(pid):
                    time.sleep(0.02)
                gen = watch.windows[-1]["gen"]
                named = os.path.exists(os.path.join(folder, f"oneiron.image.{gen}"))
                probe.paused.set()
                p, secs, tries = start_again(argv, cwd, env, side)
                side.pid = p.pid
                open(f"{SIDE}/pid.new", "w").write(str(p.pid))
                probe.paused.clear()
                killed.update(at=at, gen=gen, named=named, back=secs, pid=p.pid)
                print(f"(2) A killed with -9 at {flat.acts(side)} acts in the middle of image {gen} (its name on the disk: {'yes' if named else 'no'}); "
                      f"started again ({tries} starts), its door answered in {secs:.1f} s", flush=True)
                return
            time.sleep(0.02)

    def killer_said():
        try:
            killer()
        except Exception as e:
            killed.update(failed=f"{type(e).__name__}: {e}")

    tk = threading.Thread(target=killer_said, daemon=True)
    tk.start()
    first_slice = None
    while flat.acts(side) < ACTS:
        n = min(SLICE, ACTS - flat.acts(side))
        room = n * 8 // 20
        posts = room // 8
        notes = n - room
        held = notes // 3
        t0 = time.monotonic()
        side.longest = (0.0, "none")
        before = flat.acts(side)
        try:
            fill(side, room - posts, posts, notes - held, held, before)
        except Red as e:
            # the kill cut this slice: what it wrote before stays; the rest is written again once A answers
            if not killing:
                raise
            tk.join(600)
            if not killed or "failed" in killed:
                raise Red(f"the kill in the middle of an image write: {killed.get('failed', 'A was not started again')}")
            side.s = side.session()
            side.head = side.room_head()
            print(f"(the slice the kill cut at {flat.acts(side)} acts: {flat.flat(str(e))[:160]}; the fill goes on)", flush=True)
        secs = time.monotonic() - t0
        first_slice = first_slice or secs
        print(f"fill to {flat.acts(side)} acts: this slice {secs:.1f} s, data {flat.mb(side.data_bytes())}, RSS {flat.mb(side.rss())} "
              f"(peak {flat.mb(side.peak())}); images ended so far {len(watch.windows)}; probe notes {len(probe.sent)}; "
              f"host's 1-minute load {os.getloadavg()[0]:.1f}", flush=True)
    # the window ends with the fill; an image under way at its end is waited for (it is beside the probe too)
    t0 = time.time()
    while watch.open is not None and time.time() - t0 < 120:
        time.sleep(0.1)
    probe.stop = True
    tp.join(30)
    w1 = time.time()
    time.sleep(0.5)
    watch.stop = True
    if not killed:
        raise Red(f"A was not killed in the middle of an image write: {len(watch.windows)} image writes in the window")

    # (2) every probe note answered is read back
    answered = [(nid, title) for (_, t1, nid, title) in probe.sent if t1 is not None]
    missing, titled = [], 0
    for x in range(0, len(answered), 50):
        batch = answered[x:x + 50]
        items = [{"verb": "memory.read_row", "place": side.place, "args": {"table": "memory.entity", "key": list(bytes.fromhex(nid))}} for nid, _ in batch]
        outs = side.calls(items)
        for (nid, title), out in zip(batch, outs):
            row = out.get("output")
            if not row:
                missing.append(title)
            elif title in json.dumps(row):
                titled += 1
    before_kill = sum(1 for (_, t1, _, _) in probe.sent if t1 is not None and t1 < killed["at"])
    print(f"(2) read back: {len(answered) - len(missing)} of {len(answered)} probe notes answered ({before_kill} before the kill); "
          f"{len(probe.sent) - len(answered)} not answered (sent while A was down); {titled} rows read show their title", flush=True)

    # (1) beside each image write
    turns, lines, images = trace()
    began = [(t / 1000, rest) for (t, step, rest) in images if step == "began"]
    cuts = [(t / 1000, rest) for (t, step, rest) in images if step == "cut"]
    windows = []
    for w in watch.windows:
        # the trace's own window when it has one (from the moment the image was begun), else the folder's
        b = max([x for x in began if x[0] <= w["start"] + 0.05], default=None, key=lambda x: x[0])
        took = int(b[1][1]) / 1e6 if b is not None and len(b[1]) > 1 else None
        start = b[0] if b is not None and w["start"] - b[0] < 120 else w["start"]
        end, cut = w["end"], None
        if w["how"] == "whole":
            c = min([x for x in cuts if x[0] >= w["end"] - 0.05], default=None, key=lambda x: x[0])
            if c is not None and c[0] - w["end"] < 30:
                end, cut = c[0], int(c[1][2]) / 1000
        windows.append(dict(w, start=start, end=end, cut=cut, took=took))
    whole = [w for w in windows if w["how"] == "whole" and w0 <= w["start"] and w["end"] <= w1 + 1]
    reds, worst = [], {"tick": 0.0, "cut": 0.0, "wait": 0.0, "answer": 0.0, "out": 0.0, "took": 0.0}
    for i, w in enumerate(windows, 1):
        s, e = w["start"], w["end"]
        beside = [t for t in turns if overlap(t[0] / 1000, t[1] / 1000, s, e) > 0 or s <= t[0] / 1000 <= e]
        waits = []
        for (came, answering, _end) in lines:
            c, a = came / 1000, answering / 1000
            if overlap(c, a, s, e) > 0 or s <= c <= e:
                waits.append(sum(overlap(c, a, t[0] / 1000, t[1] / 1000) for t in turns))
        answers = [t1 - t0 for (t0, t1, _, _) in probe.sent if t1 is not None and overlap(t0, t1, s, e) > 0]
        # the tick of a turn runs after its carry-in: [start + in, start + in + tick] (the host's clock, in ms)
        own = [(overlap((t[0] + t[2]) / 1000, (t[0] + t[2] + t[3]) / 1000, s - (w["took"] or 0.0), e), t) for t in beside]
        tick = max((o for (o, _) in own), default=0.0)
        longest = max(own, key=lambda x: x[0], default=(0.0, None))[1]
        came_in = max((t[2] for t in beside), default=0) / 1000
        out = max((t[4] for t in beside), default=0) / 1000
        mw, ma = max(waits, default=0.0), max(answers, default=0.0)
        for k, v in (("tick", tick), ("wait", mw), ("answer", ma), ("out", out), ("took", w["took"] or 0.0), ("cut", w["cut"] or 0.0)):
            worst[k] = max(worst[k], v)
        cut = f"{w['cut']:.3f} s" if w["cut"] is not None else "none (killed)" if w["how"] == "killed" else "not in the trace"
        took = f"{w['took'] * 1000:.1f} ms" if w["took"] is not None else "not in the trace"
        after = w is next((x for x in windows if x["how"] == "whole" and x["start"] >= killed["at"]), None)
        print(f"image {i} (generation {w['gen']}, {w['how']}{', the first after the restart' if after else ''}): "
              f"{e - s:.2f} s; {len(beside)} turns beside it: the loop's own part of a turn (its tick, the store's step in it, from the moment) at most {tick:.3f} s "
              f"(carried in at most {came_in:.3f} s); the journal's cut held it {cut}; the moment taken in {took}; "
              f"PRINTED: the carry-out's longest in a turn {out:.3f} s; {len(answers)} probe notes answered beside it ({len(waits)} in the host's trace): "
              f"longest wait behind the loop's turn (carry-out included) {mw:.3f} s, longest answer {ma:.3f} s", flush=True)
        if longest is not None:
            print(f"  the turn of that tick: in={longest[2]} tick={longest[3]} out={longest[4]} (ms; its tick began "
                  f"{(longest[0] + longest[2]) / 1000 - s:+.3f} s from the image's moment) {flat.flat(longest[5])[:300]}", flush=True)
        if not beside:
            reds.append(f"no turn of the loop in the trace beside image {i}: not measured")
        if tick >= LOOP_BOUND:
            reds.append(f"WAITS: beside image {i} a turn's own part (its tick) took {tick:.3f} s (bound {LOOP_BOUND} s)")
        if w["how"] == "whole" and w in whole and w["cut"] is None:
            reds.append(f"the journal's cut of image {i} is not in the store's trace")
        if w["cut"] is not None and w["cut"] >= CUT_BOUND:
            reds.append(f"WAITS: the journal's cut of image {i} held the journal {w['cut']:.3f} s (bound {CUT_BOUND} s)")
    traced = sum(1 for (_, step, _) in images if step == "cut")
    print(f"the window: {w1 - w0:.1f} s, {len(whole)} image writes ended inside it ({traced} cut in the store's trace), {len(probe.sent)} probe notes; "
          f"{len(turns)} turns, {len(lines)} probe lines in the host's trace", flush=True)
    if len(whole) < IMAGES_LEAST:
        reds.append(f"{len(whole)} image writes ended inside the window, not {IMAGES_LEAST}")
    if missing:
        reds.append(f"LOST: {len(missing)} answered probe notes were not read back after the kill: {', '.join(missing[:5])}")
    if reds:
        print(f"write does not wait the image: red, {'; '.join(reds)}")
        return 1
    green = (f"at {flat.acts(side)} acts beside {len(whole)} image writes the loop's own part of a turn took at most {worst['tick']:.3f} s and the "
             f"journal's cut at most {worst['cut']:.3f} s (bound 0.25 s each); printed: the moment taken in at most {worst['took'] * 1000:.1f} ms, "
             f"the carry-out at most {worst['out']:.3f} s a turn, a note's wait behind the turn (carry-out included) at most {worst['wait']:.3f} s "
             f"and its answer at most {worst['answer']:.3f} s; after a kill in the middle of image {killed['gen']} every one of {len(answered)} "
             f"answered notes was read back")
    open(f"{SIDE}/green", "w").write(green)
    print(f"(1) and (2) green: {green}", flush=True)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Red as e:
        print(f"write does not wait the image: red, {e}")
        sys.exit(1)
