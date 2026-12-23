#!/usr/bin/env python3
"""team_seats_notes.py: the MCP client of one seat of tools/m2/team_seats.sh (row team-seats). It starts the seat's MCP
server from the config its kit printed (tools/m2/attach.sh: command, args and env, in a session with nothing else in its
environment) and, as the seat, writes a plan; sends ONE caller-named write twice, each send from a server process of its
own (a harness that lost a reply and sent again): both answers name one note; writes a result; then lists its notes and
counts each title: the plan, the named write and the result stand exactly once (no note lost, none doubled).
One JSON object on standard output: {"ok": true, "plan", "named", "result"} or {"ok": false, "why"}. Exit 0 or 1.
  team_seats_notes.py --config <the printed MCP config line> --person <id> --mark <the session's name> [--session <id>]
--session: the harness's session, named to its MCP server as ONEIRON_SESSION (a harness that knows its session id
gives it so), so that the server notes each write as that session's and hook end books it to that session's turn alone.
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session, opened, whole  # noqa: E402

mcp_client.NEEDED = ["notes_create", "notes_list"]


def note(title, text):
    return {"kind": "observation", "title": title, "text": text, "tags": [], "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            "source": "Observed", "written_from": [], "origin": None}


def named(s, args, call, person, what):
    s.next_id += 1
    rid = s.next_id
    s.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": rid, "method": "tools/call",
                                "params": {"name": "notes_create", "arguments": {"args": args, "call": call}}}) + "\n")
    s.p.stdin.flush()
    line = s.p.stdout.readline()
    if not line:
        raise Red(f"{what}: the server ended without answering (exit {s.p.poll()})")
    a = json.loads(line)
    if "error" in a:
        raise Red(f"{what} was answered with a protocol error: {json.dumps(a['error'])[:300]}")
    r = a["result"]
    if r.get("isError"):
        raise Red(f"{what} came back as an error: {r['content'][0]['text'][:300]}")
    st = whole(s, r, what)
    actor = (st.get("receipt") or {}).get("actor") or {}
    if st.get("answer") != "done" or actor.get("id") != person:
        raise Red(f"{what} did not answer done as the seat {person[:12]}: {json.dumps(st)[:300]}")
    return st["output"]["note"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--mark", required=True)
    ap.add_argument("--session")
    o = ap.parse_args()
    c = json.loads(o.config)["mcpServers"]["oneiron"]
    env = dict(c.get("env") or {})
    if o.session:
        env["ONEIRON_SESSION"] = o.session
    cmd = ["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in env.items()] + [c["command"]] + c["args"]
    m = o.mark
    titles = {"plan": f"The plan of {m}", "named": f"The named write of {m}", "result": f"The result of {m}"}
    try:
        s = Session(cmd, 120)
        try:
            opened(s, "A")
            plan = s.done("notes_create", note(titles["plan"], f"{m} reads its row, builds the piece, runs its done command"), None, o.person)["note"]
            args = note(titles["named"], f"{m} names this write and sends it twice")
            first = named(s, args, f"{m}-named", o.person, "the named write, first send")
        finally:
            s.close()
        s = Session(cmd, 120)
        try:
            opened(s, "A")
            again = named(s, args, f"{m}-named", o.person, "the named write, sent again from a new session")
            if again != first:
                raise Red(f"the named write sent again answered the note {again[:12]}, not the first send's {first[:12]}")
            result = s.done("notes_create", note(titles["result"], f"{m} measured its done command green"), None, o.person)["note"]
            listed = s.done("notes_list", {"kind": None, "tag": None, "about": None, "count": None}, None, o.person)
        finally:
            s.close()
        listed = listed if isinstance(listed, list) else listed.get("notes", [])
        counts = {k: sum(1 for n in listed if n.get("title") == t) for k, t in titles.items()}
        if counts != {"plan": 1, "named": 1, "result": 1}:
            raise Red(f"the seat's notes by title are {counts}, not one each (a note lost or doubled)")
        print(json.dumps({"ok": True, "plan": plan, "named": first, "result": result}))
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e)}))
        sys.exit(1)
    except Exception as e:
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
        sys.exit(1)


if __name__ == "__main__":
    main()
