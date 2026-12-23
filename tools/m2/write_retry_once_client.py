#!/usr/bin/env python3
"""write_retry_once_client.py: the MCP client of tools/m2/write_retry_once.sh (row hole-write-retry-once; M2-12 of the
batch read of M2). It starts the seat's MCP server from the config the kit printed (tools/m2/attach.sh: command, args and
env, in a session with nothing else in its environment), each send in a server process of its own (a harness that lost
a reply and reconnected), and speaks MCP to it as a harness:
  1. tools/list: notes_create's input schema names the field `call`, the caller's own name for the call;
  2. a note written with a call name, its reply read; the same write sent again from another session under another
     JSON-RPC id answers with the first answer: the same note and the same receipt;
  3. a LOST REPLY: a session sends a named write and ends without reading the reply; the write sent again from a new
     session answers with one note, and a third send with the same note again;
  4. the same call name with other args is refused (the Gate's word), and writes no note;
  5. two sessions send one named write at the same moment: both answers name one note;
  6. a write that names no call, sent twice, still makes two notes (an unnamed call is its own each time).
  Then notes_list as the seat counts the notes of each title: exactly one for each named write, none for the refused
  one, two for the unnamed pair.
One JSON object on standard output: {"ok": true, "line": ...} or {"ok": false, "why": ...}. Exit 0 or 1.
  write_retry_once_client.py --config <the printed MCP config line> --place <json> --person <id> --mark <text>
"""
import argparse
import json
import os
import sys
import threading

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

mcp_client.NEEDED = ["notes_create", "notes_list"]


def server(c):
    env = dict(c.get("env") or {})
    return Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in env.items()] + [c["command"]] + c["args"], 60)


def note_args(title, text):
    return {"kind": "observation", "title": title, "text": text, "tags": [], "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            "source": "Observed", "written_from": [], "origin": None}


def request(args, call, place, rid):
    arguments = {"args": args, "place": place}
    if call is not None:
        arguments["call"] = call
    return {"jsonrpc": "2.0", "id": rid, "method": "tools/call", "params": {"name": "notes_create", "arguments": arguments}}


def answered(a, what):
    if "error" in a:
        raise Red(f"{what} was answered with a protocol error: {json.dumps(a['error'])[:300]}")
    return a["result"]


def created(r, what, person):
    if r.get("isError"):
        raise Red(f"{what} came back as an error: {r['content'][0]['text'][:300]}")
    s = r.get("structuredContent") or {}
    if s.get("answer") != "done" or not isinstance(s.get("output"), dict) or not s["output"].get("note"):
        raise Red(f"{what} answered no note: {json.dumps(s)[:300]}")
    actor = (s.get("receipt") or {}).get("actor") or {}
    if actor.get("id") != person:
        raise Red(f"{what} was answered as {json.dumps(actor)}, not the seat {person}")
    return s


def send_once(c, args, call, place, rid, what, person):
    """One named or unnamed notes_create in a server process of its own, its reply read; the session ends after."""
    s = server(c)
    try:
        return created(answered(raw(s, request(args, call, place, rid)), what), what, person)
    finally:
        s.close()


def raw(s, msg):
    """Sends one message with its own JSON-RPC id and reads the one answer, which must carry that id."""
    s.p.stdin.write(json.dumps(msg) + "\n")
    s.p.stdin.flush()
    line = s.p.stdout.readline()
    if not line:
        raise Red(f"the server ended without answering the request {msg['id']} (exit {s.p.poll()})")
    a = json.loads(line)
    if a.get("id") != msg["id"]:
        raise Red(f"the answer carries the id {a.get('id')}, not {msg['id']}")
    return a


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", required=True)
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--mark", required=True)
    o = ap.parse_args()
    c = json.loads(o.config)["mcpServers"]["oneiron"]
    place = json.loads(o.place)
    m = o.mark
    titles = {k: f"write-retry-once {m} {k}" for k in ("read", "lost", "other", "same-moment", "unnamed")}
    said = []

    # 1. the field is named where a harness reads the tool
    s = server(c)
    try:
        mcp_client.opened(s, "A")
        tools = {t["name"]: t for t in s.send("tools/list")["result"]["tools"]}
        field = tools["notes_create"]["inputSchema"]["properties"].get("call")
        if not field or field.get("type") != "string":
            raise Red(f"tools/list: notes_create's input schema names no text field call: {json.dumps(tools['notes_create']['inputSchema'])[:300]}")
    finally:
        s.close()
    said.append("notes_create's schema names call")

    # 2. the booked check's shape: a reply read, the same write sent again from another session
    a1 = note_args(titles["read"], f"first measured result {m}")
    first = send_once(c, a1, f"{m}-read", place, 11, "the named write", o.person)
    again = send_once(c, a1, f"{m}-read", place, 12, "the named write sent again from another session", o.person)
    if again["output"]["note"] != first["output"]["note"]:
        raise Red(f"the named write sent again from another session made a second note: {first['output']['note']} then {again['output']['note']}")
    if again.get("receipt") != first.get("receipt"):
        raise Red(f"the named write sent again gave the same note but not the first answer's receipt: {json.dumps(first.get('receipt'))[:200]} / {json.dumps(again.get('receipt'))[:200]}")
    said.append("a write sent again from another session answered with the first answer (its note and receipt)")

    # 3. a lost reply: the first session sends and ends without reading what it was answered
    a2 = note_args(titles["lost"], f"a result whose reply was lost {m}")
    lost = server(c)
    lost.p.stdin.write(json.dumps(request(a2, f"{m}-lost", place, 21)) + "\n")
    lost.p.stdin.flush()
    lost.p.stdin.close()
    lost.p.wait(timeout=60)
    second = send_once(c, a2, f"{m}-lost", place, 22, "the write whose reply was lost, sent again", o.person)
    third = send_once(c, a2, f"{m}-lost", place, 23, "the same write a third time", o.person)
    if third["output"]["note"] != second["output"]["note"]:
        raise Red(f"after a lost reply, two more sends of one named write made two notes: {second['output']['note']} then {third['output']['note']}")
    said.append("after a lost reply the write sent again twice answered with one note")

    # 4. the same name with other args: refused, nothing written
    s = server(c)
    try:
        r = answered(raw(s, request(note_args(titles["other"], f"other args under a used name {m}"), f"{m}-read", place, 31)), "the used call name with other args")
    finally:
        s.close()
    word = (((r.get("structuredContent") or {}).get("error") or {}).get("data") or {}).get("word", "")
    if not r.get("isError") or not word or word.startswith("host."):
        raise Red(f"the call name of a done write, sent with other args, was not refused by the Gate: {json.dumps(r)[:300]}")
    said.append(f"the used name with other args was refused ({word})")

    # 5. two sessions at the same moment
    a5 = note_args(titles["same-moment"], f"one write sent twice at once {m}")
    got, errs = [None, None], []
    gate = threading.Barrier(2)

    def one(i):
        try:
            s = server(c)
            try:
                gate.wait(timeout=30)
                got[i] = created(answered(raw(s, request(a5, f"{m}-same-moment", place, 51 + i)), "a send at the same moment"), "a send at the same moment", o.person)
            finally:
                s.close()
        except Exception as e:  # noqa: BLE001
            errs.append(str(e))
    ts = [threading.Thread(target=one, args=(i,)) for i in (0, 1)]
    [t.start() for t in ts]
    [t.join(timeout=120) for t in ts]
    if errs or None in got:
        raise Red(f"two sends of one named write at the same moment: {errs[0] if errs else 'one did not answer'}")
    if got[0]["output"]["note"] != got[1]["output"]["note"]:
        raise Red(f"two sends of one named write at the same moment made two notes: {got[0]['output']['note']} and {got[1]['output']['note']}")
    said.append("two sends at the same moment answered with one note")

    # 6. unnamed: still a call of its own each time
    a6 = note_args(titles["unnamed"], f"an unnamed write {m}")
    u1 = send_once(c, a6, None, place, 61, "an unnamed write", o.person)
    u2 = send_once(c, a6, None, place, 62, "the unnamed write again", o.person)
    if u1["output"]["note"] == u2["output"]["note"]:
        raise Red("two unnamed writes answered with one note: an unnamed call is its own each time")

    # the count, as the seat
    s = server(c)
    try:
        mcp_client.opened(s, "A")
        listed = s.done("notes_list", {"kind": None, "tag": None, "about": None, "count": None, "order": None}, place, o.person)
    finally:
        s.close()
    count = {k: sum(1 for n in listed if n.get("title") == t) for k, t in titles.items()}
    want = {"read": 1, "lost": 1, "other": 0, "same-moment": 1, "unnamed": 2}
    if count != want:
        raise Red(f"notes_list as the seat counts the notes of each write {json.dumps(count)}, not {json.dumps(want)}")
    said.append(f"notes_list counts {json.dumps(count)}")
    return "; ".join(said)


if __name__ == "__main__":
    try:
        print(json.dumps({"ok": True, "line": main()}))
        sys.exit(0)
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e)}))
        sys.exit(1)
    except Exception as e:  # noqa: BLE001
        print(json.dumps({"ok": False, "why": f"the client failed: {type(e).__name__}: {e}"}))
        sys.exit(1)
