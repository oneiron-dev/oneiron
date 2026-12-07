"""hook_start_race_client.py: the sessions of tools/m2/hook_start_race.sh under ONE key, each in a thread of its own,
released by one barrier, so that they start (or end) at the same moment in one room; and the room read back.
  python3 -I hook_start_race_client.py start <plan.json>   (each session's `hook start --session --query`)
  python3 -I hook_start_race_client.py end <plan.json>     (each session's `hook end --session`, its turn on stdin)
  python3 -I hook_start_race_client.py opened <plan.json> <room.json>   (the room after the starts)
  python3 -I hook_start_race_client.py closed <plan.json> <room.json>   (the room after the ends)
plan: {"program", "door", "key", "place", "room", "tmp", "secs", "person", "opened" (hook.rs OPENED),
       "sessions": [{"session", "ask", "said"}], "kept": {session: turn} (for "closed", from "end")}
One JSON line on standard output: {"ok": true, ...} or {"ok": false, "why": <the first answer not expected>}. Exit 0 or 1."""
import json
import subprocess
import sys
import threading
import time


def flat(s):
    return " ".join((s or "").split())


def at_once(plan, word):
    sessions = plan["sessions"]
    barrier = threading.Barrier(len(sessions))
    out = [None] * len(sessions)

    def run(i):
        s = sessions[i]
        args = [plan["program"], "--as", plan["key"], "hook", word, "--place", plan["place"], "--room", plan["room"], "--session", s["session"]]
        stdin = ""
        if word == "start":
            args += ["--query", s["ask"]]
        else:
            stdin = "asked: %s\ndone and said: %s\n" % (s["ask"], s["said"])
        env = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": plan["door"]}
        barrier.wait()
        t0 = time.monotonic()
        try:
            p = subprocess.run(args, input=stdin, capture_output=True, text=True, timeout=plan["secs"], env=env, cwd=plan["tmp"])
            out[i] = {"session": s["session"], "exit": p.returncode, "out": p.stdout, "err": p.stderr, "secs": round(time.monotonic() - t0, 2)}
        except subprocess.TimeoutExpired:
            out[i] = {"session": s["session"], "exit": "timeout", "out": "", "err": "no answer in %s s" % plan["secs"], "secs": plan["secs"]}

    threads = [threading.Thread(target=run, args=(i,)) for i in range(len(sessions))]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    for o in out:
        if o["exit"] != 0:
            return {"ok": False, "why": "hook %s of session %s gave exit %s: %s" % (word, o["session"], o["exit"], flat(o["err"] + o["out"])[:400])}
        if o["err"].strip():
            return {"ok": False, "why": "hook %s of session %s exited 0 and said on its standard error: %s" % (word, o["session"], flat(o["err"])[:400])}
    kept = {}
    if word == "end":
        for o in out:
            line = next((l for l in o["out"].splitlines() if l.startswith("kept turn ")), None)
            if line is None:
                return {"ok": False, "why": "hook end of session %s printed no 'kept turn <id> in room': %s" % (o["session"], flat(o["out"])[:300])}
            kept[o["session"]] = line.split()[2]
    return {"ok": True, "secs": [o["secs"] for o in out], "kept": kept}


def session_of(first):
    return next((l[len("session: "):].strip() for l in first.splitlines() if l.startswith("session: ")), None)


def read_turns(plan, room_file):
    d = json.load(open(room_file))
    if d.get("answer") != "done":
        raise ValueError("talk.read.room as the person did not answer done: " + json.dumps(d)[:300])
    turns = d["output"]["turns"]
    if d["output"].get("next_after") is not None:
        raise ValueError("talk.read.room gave the room in more than one page: %s" % json.dumps(d["output"]["next_after"]))
    return turns


def show(t):
    return json.dumps({"turn": t["turn"][:12], "end": t["end"], "follows": (t["row"].get("follows") or "-")[:12],
                       "first": flat((t["messages"][0].get("text") or "") if t["messages"] else "")[:160]}, ensure_ascii=False)


def opened(plan, room_file):
    turns = read_turns(plan, room_file)
    n = len(plan["sessions"])
    if len(turns) != n:
        return {"ok": False, "why": "the room holds %d turns after %d starts at once, not %d: %s" % (len(turns), n, n, "; ".join(show(t) for t in turns)[:900])}
    by_session = {}
    for t in turns:
        first = (t["messages"][0].get("text") or "") if t["messages"] else ""
        if t["row"]["author"] != plan["person"]:
            return {"ok": False, "why": "a turn of the room is not the person's: %s" % show(t)}
        if t["end"] != "Incomplete" or not first.startswith(plan["opened"]):
            return {"ok": False, "why": "a turn of the room is not a start's open turn: %s" % show(t)}
        s = session_of(first)
        if s in by_session:
            return {"ok": False, "why": "two open turns name the session %s: %s; %s" % (s, show(by_session[s]), show(t))}
        by_session[s] = t
    for s in plan["sessions"]:
        t = by_session.get(s["session"])
        if t is None:
            return {"ok": False, "why": "no open turn names the session %s: %s" % (s["session"], "; ".join(show(t) for t in turns)[:900])}
        if flat("asked: " + s["ask"]) not in flat(t["messages"][0].get("text")):
            return {"ok": False, "why": "the open turn of session %s does not carry its own asks: %s" % (s["session"], show(t))}
    ids = {t["turn"] for t in turns}
    roots = [t for t in turns if t["row"].get("follows") is None]
    if len(roots) != 1:
        return {"ok": False, "why": "%d turns of the room name no parent, not 1: %s" % (len(roots), "; ".join(show(t) for t in roots)[:900])}
    for t in turns:
        if t is not roots[0] and t["row"]["follows"] not in ids:
            return {"ok": False, "why": "a turn names a parent that does not stand in the room: %s" % show(t)}
    forks = len(turns) - 1 - len({t["row"]["follows"] for t in turns if t is not roots[0]})
    return {"ok": True, "turns": {s: t["turn"] for s, t in by_session.items()}, "forks": forks}


def closed(plan, room_file):
    turns = read_turns(plan, room_file)
    n = len(plan["sessions"])
    if len(turns) != n:
        return {"ok": False, "why": "the room holds %d turns after %d ends at once, not %d (an end made a turn of its own): %s" % (len(turns), n, n, "; ".join(show(t) for t in turns)[:900])}
    by_id = {t["turn"]: t for t in turns}
    for s in plan["sessions"]:
        own = plan["turns"][s["session"]]
        if plan["kept"][s["session"]] != own:
            return {"ok": False, "why": "the end of session %s kept turn %s, not the turn %s its own start opened" % (s["session"], plan["kept"][s["session"]][:12], own[:12])}
        t = by_id.get(own)
        if t is None or t["end"] != "Complete":
            return {"ok": False, "why": "the turn session %s's start opened is not Complete after its end: %s" % (s["session"], show(t) if t else "gone")}
        text = flat(" ".join(m.get("text") or "" for m in t["messages"]))
        if flat(s["said"]) not in text:
            return {"ok": False, "why": "the turn of session %s does not carry what it said: %s" % (s["session"], show(t))}
        for o in plan["sessions"]:
            if o is not s and flat(o["said"]) in text:
                return {"ok": False, "why": "the turn of session %s carries what session %s said: %s" % (s["session"], o["session"], show(t))}
    return {"ok": True}


def main():
    word, plan = sys.argv[1], json.load(open(sys.argv[2]))
    try:
        r = at_once(plan, word) if word in ("start", "end") else {"opened": opened, "closed": closed}[word](plan, sys.argv[3])
    except Exception as e:  # a reading that is not the expected shape is red, with what it was
        r = {"ok": False, "why": "%s: %s" % (type(e).__name__, e)}
    print(json.dumps(r, ensure_ascii=False))
    sys.exit(0 if r["ok"] else 1)


if __name__ == "__main__":
    main()
