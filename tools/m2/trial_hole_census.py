#!/usr/bin/env python3
"""trial_hole_census.py: THE TRIAL'S HOLES BY STRETCH, THE APPARATUS'S IN A COLUMN OF THEIR OWN (row
trial-holes-by-stretch-apparatus-apart; the Orchestrator's sections of 9 Dec 12:33, 13:05, 13:18 (q186) and 13:54).

    python3 -I trial_hole_census.py --program <oneiron> --door <the Owner's door> --seat <the seat's person id>
        --place <the seat's place> --room <the seat's room> --keys <the seat's key folder> --hooks <the loop's hooks.jsonl>
        --upgrades <folder of the upgrades' run folders> --from <time> --to <time>
        [--vault <name in the run logs, ja-ocr-trial>] [--loop <session prefix, ja-ocr-turn->]
        [--first-named <time>] [--ruled '<from> <to> <what was ruled, and whose section>'] ...

READ ONLY, AS THE OWNER: its calls go to the Owner's door alone (`vault.receipts`, the listing of row
owner-lists-receipts-by-time; `notes.list` of the seat's start-mark-ended notes at its place; `talk.read.room` of its room),
NEVER through the seat's door or with its key, and it writes nothing in the vault; the rest it reads from files: the marks
in the key folder's sessions-open (their first line, the session; nothing else), the loop's hooks.jsonl (the turns: start and
end rows) and the run.log of each upgrade. It prints no content of a row, no key and no host's name: times, ids, sessions.

STRETCHES: between two upgrades of the vault (each run.log line '<time> <vault> UPGRADED ...'), cut further at each
--ruled stretch. In each: THE VOID RULE (13:18, q186): every act or read by the seat's key outside the seat's own sessions
(the loop's turns, by hooks.jsonl: from a start row's begin to its end row) voids the stretch it falls in, EXCEPT the
upgrade's own reads, apparatus that voids nothing: (a) the census and readbacks by the Owner's key (from the run.log's
'before census' to its 'UPGRADED' line) and (b) the check's window (from 'UPGRADED' to 'final checks', the seat's key).
A --ruled stretch is VOID by its ruling, whatever the receipts say. A VOID stretch prints VOID with the count of the acts
and reads that voided it and their first and last time; its turns and holes are listed by id and enter NO total.

HOLES and their COLUMN (12:33 and 13:54): found at four places, each named by its session: (1) a mark in sessions-open
(a hole once its turn is over: a loop session whose end row stands, or any other session); (2) a note tagged
start-mark-ended ('a start mark of this seat ended with no turn: <session>'); (3) a closure turn in the room ('ENDED
WITHOUT AN END', its session from its 'asked:' line) and the start's line 'an earlier session of this seat ended without
an end: session <s>, turn <t>' in the loop's start rows (the same hole when it names the same turn); (4) the check's
window of the run logs. THE APPARATUS'S when THAT session carries the prefix upgrade-check- or the digest of no words
(hook-start-cbf29ce484222325-), or, for a session that names neither, when it began inside a check's window; THE
PRODUCT'S for a loop session (ja-ocr-turn-...); a door-start-* session or a nameless hook-start-<other digest> is the
product's before the first named loop turn and TO LOOK AT from it on (in neither total). A turn in the room inside a loop
turn's window that is neither the turn its end kept nor a closure is a DOOR START (a hook start that did not reach the
vault), printed with its id, in neither total. The first named turn: --first-named, else the first start row of a loop
session in hooks.jsonl (said so).
Last line: 'trial census: <S> stretches (<V> VOID): <T> turns, <P> product holes, <A> apparatus holes, <L> to look at
(VOID stretches enter no total)'. Exit 0 read, 1 a source that does not read, 2 usage.
"""
import datetime
import glob
import json
import os
import re
import subprocess
import sys

APPARATUS_PREFIX = "upgrade-check-"
NO_WORDS = "hook-start-cbf29ce484222325-"
HOOK_SESSION = "hook-start-"
DOOR_SESSION = "door-start-"
TAG = "start-mark-ended"
TITLE = "a start mark of this seat ended with no turn: "
MARK = "ENDED WITHOUT AN END: "
LINE = "an earlier session of this seat ended without an end: "
MARGIN = 2.0
STAMP = re.compile(r"^(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}) (.*)$")


def usage(why):
    sys.stderr.write(f"trial_hole_census: {why}\n")
    sys.exit(2)


def when(text):
    try:
        return float(text)
    except ValueError:
        pass
    try:
        return datetime.datetime.fromisoformat(text.strip().replace(" ", "T")).timestamp()
    except ValueError:
        usage(f"{text!r} is no time (unix seconds or YYYY-MM-DDTHH:MM:SS)")


def shown(secs):
    return datetime.datetime.fromtimestamp(secs).strftime("%Y-%m-%d %H:%M:%S")


def hm(secs):
    return datetime.datetime.fromtimestamp(secs).strftime("%d %b %H:%M:%S")


def args_of(argv):
    a = {"ruled": [], "vault": "ja-ocr-trial", "loop": "ja-ocr-turn-", "first-named": None}
    i = 0
    while i < len(argv):
        k = argv[i]
        if not k.startswith("--") or i + 1 >= len(argv):
            usage(f"'{k}' is no '--<name> <value>'")
        name, value = k[2:], argv[i + 1]
        if name == "ruled":
            a["ruled"].append(value)
        else:
            a[name] = value
        i += 2
    for need in ("program", "door", "seat", "place", "room", "keys", "hooks", "upgrades", "from", "to"):
        if need not in a:
            usage(f"--{need} is not given")
    return a


class Owner:
    """The Owner's reads at the Owner's door: one call at a time, with the program the vault runs."""

    def __init__(self, program, door):
        self.program, self.env = program, {"PATH": "/usr/bin:/bin", "HOME": os.path.expanduser("~"), "ONEIRON_DOOR": door}

    def call(self, verb, place, args):
        p = subprocess.run([self.program, "call", verb, "--place", place, json.dumps(args)], stdin=subprocess.DEVNULL,
                           capture_output=True, text=True, timeout=180, env=self.env, cwd="/")
        try:
            d = json.loads(p.stdout)
        except ValueError:
            d = None
        if not isinstance(d, dict) or "output" not in d or d.get("answer") not in (None, "done"):
            sys.stderr.write(f"trial_hole_census: the Owner's {verb} did not read: {' '.join((p.stderr or p.stdout).split())[:300]}\n")
            sys.exit(1)
        return d["output"]


def receipts(owner, place, start, end):
    out, after = [], None
    while True:
        page = owner.call("vault.receipts", place, {"from": int(start * 1000), "to": int(end * 1000), "after": after})
        out.extend(page.get("receipts") or [])
        after = page.get("next")
        if not after:
            return out


def room_turns(owner, place, room):
    out, after, pages = [], None, 0
    while True:
        page = owner.call("talk.read.room", place, {"room": room, "after": after, "rows": None})
        for t in page.get("turns") or []:
            text = "".join((m.get("text") or "") for m in t.get("messages") or [])
            at = ((t.get("row") or {}).get("at") or 0) / 1000
            out.append((t.get("turn"), at, text))
        after, pages = page.get("next_after"), pages + 1
        if not after or pages >= 1000:
            return out


def upgrades_of(folder, vault):
    """Each upgrade of the vault: its time (the UPGRADED line), its apparatus windows: (a) the Owner's census and
    readbacks, (b) the check's window."""
    ups = []
    for log in sorted(glob.glob(os.path.join(folder, "*", "run.log"))):
        lines = []
        for raw in open(log, encoding="utf-8", errors="replace"):
            m = STAMP.match(raw.rstrip("\n"))
            if m:
                lines.append((when(m.group(1)), m.group(2)))
        census = [t - sum(int(s) for s in re.findall(r"\((\d+) s\)", x)) for t, x in lines if x.startswith(f"{vault} before census:")]
        upgraded = [t for t, x in lines if x.startswith(f"{vault} UPGRADED ")]
        if not upgraded:
            continue
        u = upgraded[-1]
        finals = [t for t, x in lines if t >= u and x.startswith("locked timing: final checks")]
        end = finals[0] if finals else u + 60
        ups.append({"at": u, "census": (min(census + [u]) - MARGIN, u + MARGIN), "check": (u - MARGIN, end + MARGIN),
                    "run": os.path.basename(os.path.dirname(log))})
    return sorted(ups, key=lambda x: x["at"])


def loop_turns(path, prefix):
    """The loop's turns from hooks.jsonl: [{session, name, began, end, kept}] (end None: no end row, the loop killed)."""
    rows = []
    try:
        for line in open(path, encoding="utf-8"):
            line = line.strip()
            if line:
                try:
                    rows.append(json.loads(line))
                except ValueError:
                    continue
    except OSError as e:
        sys.stderr.write(f"trial_hole_census: the hooks file does not read: {e.strerror}\n")
        sys.exit(1)
    turns, closed_lines = [], []
    for r in rows:
        at = when(r.get("at", "0"))
        if r.get("hook") == "start":
            began = at - float(r.get("seconds") or 0)
            name = r.get("session") or r.get("turn") or datetime.datetime.fromtimestamp(began).strftime("%Y%m%d-%H%M")
            turns.append({"session": r.get("session"), "name": name, "began": began, "end": None, "kept": None})
            for ln in (r.get("stdout") or "").split("\n"):
                if ln.startswith(LINE):
                    for m in re.finditer(r"session (\S+?), turn (\w+)", ln):
                        closed_lines.append((at, m.group(1), m.group(2)))
                    for m in re.finditer(r"session (\S+?) \(", ln):
                        closed_lines.append((at, m.group(1), None))
        elif r.get("hook") == "end":
            mine = [t for t in turns if t["end"] is None and (not r.get("session") or t["session"] == r.get("session"))]
            if mine:
                mine[-1]["end"] = at
                k = re.search(r"kept turn (\w+)", r.get("stdout") or "")
                mine[-1]["kept"] = k.group(1) if k else None
    for i, t in enumerate(turns):
        t["window"] = (t["began"] - MARGIN, (t["end"] if t["end"] is not None else (turns[i + 1]["began"] if i + 1 < len(turns) else float("inf"))) + MARGIN)
    first = next((t["began"] for t in turns if (t["session"] or "").startswith(prefix)), None)
    return turns, closed_lines, first


def began_of(session):
    """When a session began, by its name alone: hook-start-<digest>-<pid>-<ns>, upgrade-check-<commit>-<UTC>,
    <loop>-YYYYMMDD-HHMMSS-<hex>; None when the name does not tell."""
    m = re.match(r"^hook-start-[0-9a-f]{16}-\d+-(\d{12,})$", session)
    if m:
        return int(m.group(1)) / 1e9
    m = re.match(r"^upgrade-check-\w+-(\d{8}T\d{6})$", session)
    if m:
        return datetime.datetime.strptime(m.group(1), "%Y%m%dT%H%M%S").replace(tzinfo=datetime.timezone.utc).timestamp()
    m = re.search(r"-(\d{8}-\d{6})-[0-9a-f]+$", session)
    if m:
        return datetime.datetime.strptime(m.group(1), "%Y%m%d-%H%M%S").timestamp()
    return None


def column(session, at, first_named, checks, loop):
    """The column of a hole of `session`: apparatus, product or look, and why."""
    if session.startswith(APPARATUS_PREFIX):
        return "apparatus", "the prefix upgrade-check-"
    if session.startswith(NO_WORDS):
        return "apparatus", "the digest of no words"
    if session.startswith(loop):
        return "product", "the loop's session"
    if at is not None and any(w[0] <= at <= w[1] for w in checks):
        return "apparatus", "began in the check's window"
    if first_named is not None and at is not None and at >= first_named:
        return "look", "a nameless or door session after the first named turn"
    return "product", "before the first named turn"


def closure_session(text):
    for pat in (r"asked: the start of session (\S+) by its hook", r"the hook start marked (\S+) \(it named no session\)",
                r"the door's MCP server of session (\S+) ended"):
        m = re.search(pat, text)
        if m:
            return m.group(1)
    return None


def main(argv):
    a = args_of(argv)
    start, end = when(a["from"]), when(a["to"])
    owner = Owner(a["program"], a["door"])
    ups = [u for u in upgrades_of(a["upgrades"], a["vault"]) if start < u["at"] < end]
    checks = [u["check"] for u in ups]
    censuses = [u["census"] for u in ups]
    turns, closed_lines, first = loop_turns(a["hooks"], a["loop"])
    first_said = "from hooks.jsonl's first start row of a loop session (no line of his given)"
    if a["first-named"]:
        first, first_said = when(a["first-named"]), "as given"
    ruled = []
    for r in a["ruled"]:
        w = r.split(None, 2)
        if len(w) < 3:
            usage("--ruled is '<from> <to> <what was ruled>'")
        ruled.append((when(w[0]), when(w[1]), w[2]))
    # the stretches: cut at each upgrade outside a ruled stretch, and at each ruled stretch's ends
    cuts = sorted({start, end} | {u["at"] for u in ups if not any(r[0] <= u["at"] < r[1] for r in ruled)}
                  | {x for r in ruled for x in r[:2] if start < x < end})
    stretches = [{"from": cuts[i], "to": cuts[i + 1], "ruled": next((r[2] for r in ruled if r[0] <= cuts[i] < r[1]), None),
                  "voids": [], "apparatus_reads": 0, "turns": [], "holes": {"product": [], "apparatus": [], "look": []},
                  "door": [], "other_reads": 0} for i in range(len(cuts) - 1)]

    def stretch_of(t):
        return next((s for s in stretches if s["from"] <= t < s["to"]), stretches[-1] if t >= end and stretches else None)

    # the void rule, from the Owner's receipts
    calls = {}
    for r in receipts(owner, a["place"], start, end):
        if r.get("outer") or (r.get("actor") or {}).get("kind") != "Person":
            continue
        c = calls.setdefault(r["call"], dict(r))
        if r.get("did") == "act":
            c["did"] = "act"
    for c in calls.values():
        t = c["at"] / 1000
        s = stretch_of(t)
        if s is None:
            continue
        if (c.get("actor") or {}).get("id") != a["seat"]:
            if any(w[0] <= t <= w[1] for w in censuses + checks):
                s["apparatus_reads"] += 1
            else:
                s["other_reads"] += 1
            continue
        if any(w[0] <= t <= w[1] for w in checks):
            s["apparatus_reads"] += 1
        elif not any(tw["window"][0] <= t <= tw["window"][1] for tw in turns):
            s["voids"].append((t, c.get("did") == "act", c.get("verb")))
    # the turns
    for t in turns:
        if start <= t["began"] < end:
            stretch_of(t["began"])["turns"].append(t)
    # the holes: (2) notes, (3) closures in the room and in the start rows, (1) marks
    holes = {}

    def hole(session, at, hid, where):
        key = (session, hid)
        if key not in holes and not any(k[0] == session and where in ("start line",) for k in holes):
            holes[key] = (session, at, hid, where)

    for n in owner.call("notes.list", a["place"], {"kind": "research", "tag": TAG, "about": None, "count": None}):
        title = n.get("title") or ""
        if TAG in (n.get("tags") or []) and title.startswith(TITLE):
            s = title[len(TITLE):].strip()
            hole(s, began_of(s) or (n.get("written") or 0) / 1000, n.get("note"), "note start-mark-ended")
    kept = {t["kept"] for t in turns if t["kept"]}
    room = room_turns(owner, a["place"], a["room"])
    closure_ids = set()
    for tid, at, text in room:
        if MARK in text:
            s = closure_session(text) or "a session not named"
            closure_ids.add(tid)
            hole(s, began_of(s) or at, tid, "closure turn")
    for at, s, tid in closed_lines:
        if tid in closure_ids or any(k[0] == s for k in holes):
            continue
        hole(s, began_of(s) or at, tid or "-", "start line")
    marks_dir = os.path.join(a["keys"], "sessions-open")
    try:
        files = sorted(f for f in os.listdir(marks_dir) if "." not in f)
    except OSError as e:
        sys.stderr.write(f"trial_hole_census: the key folder's sessions-open does not read: {e.strerror}\n")
        sys.exit(1)
    running = [t for t in turns if t["end"] is None]
    for f in files:
        try:
            s = open(os.path.join(marks_dir, f), encoding="utf-8").readline().strip()
        except OSError:
            continue
        if s.startswith(a["loop"]) and any(t["session"] == s for t in running):
            print(f"open now: the mark of the loop's running turn {s} (no hole)")
            continue
        hole(s, began_of(s) or os.path.getmtime(os.path.join(marks_dir, f)), f"mark {f[:24]}", "mark in sessions-open")
    for (s, at, hid, where) in sorted(holes.values(), key=lambda h: h[1] or 0):
        if at is None or not (start <= at < end):
            continue
        col, why = column(s, at, first, checks, a["loop"])
        stretch_of(at)["holes"][col].append(f"{hid} ({where}, {s}, {hm(at)}: {why})")
    # door starts: a turn in a loop turn's window, after the first named turn, neither kept by its end nor a closure
    for tid, at, text in room:
        if first is None or at < first or not (start <= at < end) or tid in kept or tid in closure_ids:
            continue
        own = next((t for t in turns if t["window"][0] <= at <= t["window"][1]), None)
        if own is not None and own["end"] is not None:
            stretch_of(at)["door"].append(f"{tid} (in {own['name']}, {hm(at)})")
    # the lines
    total = {"turns": 0, "product": 0, "apparatus": 0, "look": 0}
    void_n = 0
    print(f"first named turn: {shown(first) if first else 'none'} ({first_said})")
    for u in ups:
        print(f"upgrade {u['run']}: at {hm(u['at'])}; apparatus: the census {hm(u['census'][0] + MARGIN)} to {hm(u['census'][1] - MARGIN)}, the check's window {hm(u['check'][0] + MARGIN)} to {hm(u['check'][1] - MARGIN)}")
    for s in stretches:
        acts = sum(1 for v in s["voids"] if v[1])
        reads = len(s["voids"]) - acts
        void = bool(s["voids"]) or bool(s["ruled"])
        head = f"stretch {hm(s['from'])} to {hm(s['to'])}: "
        if void:
            void_n += 1
            head += "VOID"
            if s["ruled"]:
                head += f" (ruled: {s['ruled']})"
            if s["voids"]:
                ts = [v[0] for v in s["voids"]]
                verbs = {}
                for v in s["voids"]:
                    verbs[v[2]] = verbs.get(v[2], 0) + 1
                head += (f" ({acts} acts, {reads} reads by the seat's key outside its sessions, first {hm(min(ts))}, last {hm(max(ts))}:"
                         f" {', '.join(f'{k} x{n}' for k, n in sorted(verbs.items()))})")
            else:
                head += " (0 acts, 0 reads by the seat's key outside its sessions)"
        else:
            head += "counts (0 acts, 0 reads by the seat's key outside its sessions)"
        body = (f"; turns {len(s['turns'])}: {', '.join(t['name'] for t in s['turns']) or '-'}"
                f"; product holes {len(s['holes']['product'])}: {'; '.join(s['holes']['product']) or '-'}"
                f"; apparatus holes {len(s['holes']['apparatus'])}: {'; '.join(s['holes']['apparatus']) or '-'}"
                f"; to look at {len(s['holes']['look'])}: {'; '.join(s['holes']['look']) or '-'}"
                f"; door starts {len(s['door'])}: {'; '.join(s['door']) or '-'}"
                f"; apparatus reads {s['apparatus_reads']}, other keys' reads {s['other_reads']}")
        print(head + body + ("; in NO total" if void else ""))
        if not void:
            total["turns"] += len(s["turns"])
            for k in ("product", "apparatus", "look"):
                total[k] += len(s["holes"][k])
    print(f"trial census: {len(stretches)} stretches ({void_n} VOID): {total['turns']} turns, {total['product']} product holes, "
          f"{total['apparatus']} apparatus holes, {total['look']} to look at (VOID stretches enter no total)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
