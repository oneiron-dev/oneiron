#!/usr/bin/env bash
# old_vault_call_beside_a_new_one.sh: A CALL IN AN OLD VAULT TAKES THE TIME THE SAME CALL TAKES IN A NEW ONE, MEASURED SIDE
# BY SIDE (row m3-old-vault-call-beside-a-new-one; the owner's line 1, usable; q124 (1): a stage after a stage reads the
# host's load as growth or hides it). Two OWN throwaway vaults on this machine, made and removed: no unit, no lane or trial
# folder, no lead, no model, no key printed. Each is made by the program (make, run, install notes and talk) with one room
# its Owner makes (scope.make_room).
#   fill    the OLD vault's room to M3_TURNS turns (default 6000) the way tools/m3/talk_other_verbs_flat.sh grows its
#           room: the Owner's posts on the room's trunk through its door, each on the head the one before gave (one
#           request a turn); the NEW vault's room holds ONE such turn (so the turn K has a turn before it in both);
#   place   the same few turns on top of each room, of the same texts: a turn K of about 1 KiB, a turn B with a thread of
#           three replies, an ask A on B; so each call's answer has the same size in both;
#   pair    each call is made in both vaults, pair after pair in one pass (tools/m3/paired_pass.py, old first in an even
#           pair, new first in an odd one), M3_PAIRS pairs a call (default 100) after 3 warm-up pairs: talk.read.turn of K
#           (a fixed-size read of about 1 KiB), talk.read.thread of B (a thread read), a plain post on the trunk, a post
#           with an answer (in A's thread, answering A's message), talk.head.move (from the head to A, then between B
#           and A); each call's two medians, the median of its paired ratios (old / new), its answers' sizes and the
#           host's 1-minute load are printed; then the whole pass again (two passes).
# GREEN: in each pass every call's paired ratio is within 1.5 (the bound of tools/m3/talk_other_verbs_flat.sh, unchanged)
# and its answers have one size in both vaults. Else one line a call: "OVER: <call>: paired ratio <r> in pass <p>" (a call
# over in BOTH passes is "A REAL COST: <call> ...") or "SIZE DIFFERS: <call> ...".
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_TURNS=6000] [M3_PAIRS=100] bash tools/m3/old_vault_call_beside_a_new_one.sh [--keep]
# One line a vault made, one for the fill, one a call in each pass, then the last line: "old vault beside a new one:
# green: ..." or "old vault beside a new one: red, <why>"; exit 0, 1, 2.
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); ROOT=$(cd "$here/../.." && pwd)
KEEP=0
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
red() { echo "old vault beside a new one: red, $1"; exit 1; }
T=$(mktemp -d /tmp/m3-old-beside-new.XXXXXX) || red "no scratch folder"
done_with() { if [ "$KEEP" = 1 ]; then echo "kept: $T" >&2; else rm -rf "$T"; fi; }
trap done_with EXIT
PA=${M1_PROGRAM:-}
case "$PA" in ""|/*) ;; *) PA=$PWD/$PA ;; esac
if [ -z "$PA" ]; then
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p host-home ) > "$T/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"
  PA=$ROOT/target/debug/oneiron
fi
[ -x "$PA" ] || red "no program that runs: $PA"
M3_T=$T M3_PA=$PA M3_HERE=$here python3 -I - <<'PY'
import json, os, socket, subprocess, sys, time
T, PA, HERE = os.environ["M3_T"], os.environ["M3_PA"], os.environ["M3_HERE"]
TURNS, PAIRS, PASSES, BOUND = int(os.environ.get("M3_TURNS", "6000")), int(os.environ.get("M3_PAIRS", "100")), 2, 1.5
sys.path.insert(0, HERE)
from paired_pass import paired_pass, line  # noqa: E402

VOCAB = [f"{a}{b}" for a in ("lat", "mor", "sen", "vik", "dal", "rop", "tum", "gal", "fen", "kor", "bis", "nal")
         for b in ("ar", "en", "ix", "od", "ul", "ey", "is", "on", "at", "um", "or", "el", "ap", "ig", "ust", "ane", "ok", "ry", "ech", "il")]
words = lambda i, n=12: " ".join(VOCAB[(i * 7919 + k * 104729) % len(VOCAB)] for k in range(n))
flat = lambda s: " ".join(str(s).split())


class Red(Exception):
    pass


def found(d, key):
    if isinstance(d, dict):
        if isinstance(d.get(key), str):
            return d[key]
        d = list(d.values())
    if isinstance(d, list):
        for x in d:
            v = found(x, key)
            if v:
                return v
    return None


RUNNING = []


class Vault:
    """One throwaway vault on this machine: its folder, its host's process, its Owner's door, its place and its room."""
    def __init__(self, name):
        self.name, self.dir = name, f"{T}/{name}"
        os.makedirs(self.dir)
        self.door, self.proc = f"{self.dir}/keys/door", None
        made = self.prog("make", f"{self.dir}/data", f"{self.dir}/keys", "--first-person", "Ann")
        if not made.startswith("made vault"):
            raise Red(f"make of the {name} vault printed no 'made vault': {flat(made)[:200]}")
        log = open(f"{self.dir}/run.log", "ab")
        self.proc = subprocess.Popen([PA, "run", f"{self.dir}/data", f"{self.dir}/keys"], cwd=self.dir, stdout=log, stderr=log, stdin=subprocess.DEVNULL)
        RUNNING.append(self)
        for _ in range(120):
            if os.path.exists(self.door) and subprocess.run([PA, "status"], cwd=self.dir, env=self.env(), capture_output=True, timeout=60).returncode == 0:
                break
            if self.proc.poll() is not None:
                break
            time.sleep(0.5)
        else:
            raise Red(f"the {name} vault's door did not answer status in 60 s: {flat(open(f'{self.dir}/run.log').read())[-200:]}")
        if self.proc.poll() is not None:
            raise Red(f"the {name} vault's host ended: {flat(open(f'{self.dir}/run.log').read())[-200:]}")
        self.place = json.loads(self.prog("id").splitlines()[0])
        for pack in ("notes", "talk"):
            self.prog("install", pack)
        time.sleep(2)  # an install comes into force at the host's next turn
        out = self.calls([{"verb": "scope.make_room", "place": self.place, "args": None}])[0]
        self.room = out["output"]
        self.owner = ((out.get("receipt") or {}).get("actor") or {}).get("id")
        self.head = None

    def env(self):
        return {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": self.door}

    def prog(self, *args):
        p = subprocess.run([PA, *args], cwd=self.dir, env=self.env(), capture_output=True, text=True, timeout=120)
        if p.returncode:
            raise Red(f"`oneiron {' '.join(args[:2])}` on the {self.name} vault gave exit {p.returncode}: {flat(p.stderr + p.stdout)[:240]}")
        return p.stdout

    def ask(self, method, params):
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(600)
            s.connect(self.door)
            s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
            raw = s.makefile("rb").readline()
        return raw

    def calls(self, items):
        got = json.loads(self.ask("calls", {"calls": items}))
        answers = (got.get("result") or {}).get("answers") or []
        if len(answers) != len(items):
            raise Red(f"the {self.name} vault's door answered {len(answers)} of {len(items)} calls: {flat(json.dumps(got))[:300]}")
        out = []
        for a in answers:
            if "error" in a:
                e = a["error"] if isinstance(a["error"], dict) else {}
                raise Red(f"{items[0]['verb']} in the {self.name} vault was refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")
            out.append(a["result"])
        return out

    def one(self, verb, args):
        """One call, timed by the pass: the size of its answer's output (what the caller reads; the receipt carries the
        vault's own ids and times, of one length in both)."""
        raw = self.ask("calls", {"calls": [{"verb": verb, "place": self.place, "args": args}]})
        a = ((json.loads(raw).get("result") or {}).get("answers") or [None])[0]
        if not a or "error" in a:
            e = (a or {}).get("error") if isinstance((a or {}).get("error"), dict) else {}
            raise Red(f"{verb} in the {self.name} vault was refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")
        return a["result"]

    def post(self, text, head, thread=None, answers=None):
        return {"placing": {"room": self.room, "thread": thread, "head": head, "answers": answers, "addressed": [], "once_for": None,
                            "continues": None, "regenerates": None, "started_session": None},
                "parts": [{"text": text, "quote": None}], "end": "Complete"}

    def owner_turn(self, text, head, thread=None, answers=None):
        o = self.calls([{"verb": "talk.turn.post", "place": self.place, "args": self.post(text, head, thread, answers)}])[0].get("output") or {}
        return o["turn"], (o.get("messages") or [None])[0], o.get("head")

    def stop(self):
        if self.proc and self.proc.poll() is None:
            subprocess.run([PA, "stop"], cwd=self.dir, env=self.env(), capture_output=True, timeout=60)
            try:
                self.proc.wait(20)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()


def fill(v, upto):
    """The room to `upto` turns of the Owner's: each on the head the one before gave, one request a turn."""
    head = None
    for j in range(upto):
        t = v.calls([{"verb": "talk.turn.post", "place": v.place, "args": v.post(f"the room turn {j}: the alder ledger page {j}: {words(j)}", head)}])[0]
        head = found(t.get("output"), "turn") or head
    v.head = head


def place_fixture(v):
    """The same turns on top of each room: K (about 1 KiB of text), B with three replies in its thread, the ask A on B."""
    k, _, v.head = v.owner_turn("the long page: " + words(11, 120)[:900], v.head)
    b, _, v.head = v.owner_turn(f"the alder ledger, where the margin notes go: {words(0, 6)}", v.head)
    tip = b
    for n in range(3):
        tip, _, _ = v.owner_turn(f"thread reply {n} on the alder ledger: {words(n, 5)}", tip, thread=b)
    a, msg_a, v.head = v.owner_turn(f"ask: fold the alder ledger and say the margin: {words(7, 5)}", b)
    v.fx = {"k": k, "b": b, "a": a, "msg_a": msg_a, "tip": a}
    v.moved = 0


def size(out):
    return len(json.dumps(out.get("output"), sort_keys=True, separators=(",", ":")))


def read_turn(v):
    return lambda i: size(v.one("talk.read.turn", {"room": v.room, "turn": v.fx["k"]}))


def read_thread(v):
    return lambda i: size(v.one("talk.read.thread", {"room": v.room, "thread": v.fx["b"], "after": None, "rows": 64}))


def plain_post(v):
    def f(i):
        out = v.one("talk.turn.post", v.post(f"plain {i + 10:06d}: the alder ledger goes on {words(abs(i), 4)}", v.head))
        v.head = out["output"]["head"]
        return size(out)
    return f


def answer_post(v):
    def f(i):
        out = v.one("talk.turn.post", v.post(f"answer {i + 10:06d}: the margin stands at {words(abs(i), 4)}", v.fx["tip"], thread=v.fx["a"], answers=v.fx["msg_a"]))
        v.fx["tip"] = out["output"]["turn"]
        return size(out)
    return f


def head_move(v):
    def f(i):
        to = v.fx["a"] if v.moved % 2 == 0 else v.fx["b"]
        out = v.one("talk.head.move", {"room": v.room, "from": v.head, "to": to})
        v.head, v.moved = out["output"]["head"], v.moved + 1
        return size(out)
    return f


CALLS = [("read a turn of about 1 KiB", read_turn), ("read a thread", read_thread), ("a plain post", plain_post),
         ("a post with an answer", answer_post), ("a head's move", head_move)]


def main():
    try:
        old, new = Vault("old"), Vault("new")
        vaults = [old, new]
        for v in vaults:
            print(f"vault {v.name}: made and running on this machine, its room {v.room[:12]}", flush=True)
        t0 = time.monotonic()
        fill(old, TURNS)
        fill(new, 1)
        print(f"fill: {TURNS} turns of the Owner's in the old vault's one room in {time.monotonic() - t0:.1f} s, by its door, one request a turn on the head the one before gave; the new vault's room holds one (so its turn K has a turn before it, as in the old)", flush=True)
        for v in vaults:
            place_fixture(v)
        over, sizes = {}, []
        for p in range(1, PASSES + 1):
            for name, mk in CALLS:
                r = paired_pass(name, mk(old), mk(new), pairs=PAIRS)
                print(f"pass {p}: " + line(r), flush=True)
                if r["ratio"] > BOUND:
                    over.setdefault(name, []).append((p, r["ratio"]))
                if r["sizes_old"] != r["sizes_new"] or len(r["sizes_old"]) > 1:
                    sizes.append(f"SIZE DIFFERS: {name} in pass {p}: {sorted(r['sizes_old'])} bytes in the old vault, {sorted(r['sizes_new'])} in the new")
        bad = list(sizes)
        for name, ps in over.items():
            tag = "A REAL COST" if len(ps) == PASSES else "OVER"
            bad.append(f"{tag}: {name}: paired ratio " + ", ".join(f"{r:.2f} in pass {p}" for p, r in ps) + f" (bound {BOUND})")
        for b in bad:
            print(b)
        if bad:
            print(f"old vault beside a new one: red, {len(bad)} lines above ({TURNS} turns beside none, {PAIRS} pairs a call, {PASSES} passes)")
            return 1
        print(f"old vault beside a new one: green: each of {len(CALLS)} calls in a vault of {TURNS} turns takes the time it takes in a new one, measured side by side ({PAIRS} pairs a call, {PASSES} passes, every paired ratio within {BOUND}, answers of one size)")
        return 0
    finally:
        for v in RUNNING:
            v.stop()


try:
    sys.exit(main())
except Red as e:
    print(f"old vault beside a new one: red, {e}")
    sys.exit(1)
PY
