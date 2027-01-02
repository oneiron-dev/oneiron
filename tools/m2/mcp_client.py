#!/usr/bin/env python3
"""mcp_client.py: the MCP client of M2's step 2. It starts the server command given after `--` (the program's
`--as <key folder> mcp`, on this machine or through ssh) and speaks MCP to it on its standard input and output, one
JSON-RPC message a line, as a harness does. It holds nothing but what it is given: the command, the place, the ids to
look for. One JSON object on standard output: {"ok": true, ...what it read} or {"ok": false, "why": the first answer
that was not the expected one}. Exit 0 or 1.
  side a: initialize; tools/list; help; notes.create, read back by notes.brief.view; the Owner's note read; notes.find finds
          the note; talk.turn.post in the room, read back by talk.read.room; grant.give_role of admin to itself, which
          parks an Owner Check-In hold, and grant.make_owner of itself, which the Gate refuses. Every done call's
          receipt names the person (--person) as its actor.
  side b: initialize; tools/list; help; the note written on A read by notes.brief.view (waited for, the path carries it).
"""
import argparse
import json
import re
import subprocess
import sys
import time

# Each M2 client names the tools it needs. With --tools these are listed directly; otherwise help lists the verbs.
NEEDED = ["notes_create", "notes_brief_view", "notes_find", "talk_turn_post", "talk_read_room"]


def verb_name(tool):
    """Undo the scoped spelling for M2's verbs. Core names like memory.read_document_at keep their own underscores."""
    if "." in tool:
        return tool
    if tool.startswith(("grant_", "memory_", "pack_")):
        return tool.replace("_", ".", 1)
    return tool.replace("_", ".")


class Red(Exception):
    pass


# A long reply comes in parts (row hole-reply-budget): each part's text starts with the line "[reply_more: <bytes> bytes
# left, cursor <cursor>]" and carries no structuredContent; the tool reply_more reads on by the cursor, "none" on the last
PART = re.compile(r"^\[reply_more: (\d+) bytes left, cursor ([^\s:\]]+)")


def whole(s, r, what):
    """THE JOINING READER: a tool reply as a harness reads it, as one object: its structuredContent, else its text
    parsed; a reply in parts is followed by reply_more and its parts joined before the parse. `s` is the Session."""
    if r.get("structuredContent") is not None:
        return r["structuredContent"]
    return json.loads(whole_text(s, r, what))


def whole_text(s, r, what):
    """Join the parts before reading either a verb's JSON or help's plain text."""
    text = r["content"][0]["text"]
    if not PART.match(text):
        return text
    bodies = []
    while True:
        line, nl, body = text.partition("\n")
        m = PART.match(line)
        if not nl or not m:
            raise Red(f"{what}: part {len(bodies) + 1} of the reply does not start with the line naming the bytes left: {line[:200]!r}")
        bodies.append(body)
        if m.group(2) == "none":
            return "".join(bodies)
        if len(bodies) > 10000:
            raise Red(f"{what}: more than 10,000 parts: the cursor does not read on")
        a = s.send("tools/call", {"name": "reply_more", "arguments": {"cursor": m.group(2)}})
        if "error" in a:
            raise Red(f"{what}: reply_more was answered with a protocol error: {json.dumps(a['error'])[:300]}")
        r = a["result"]
        if r.get("isError"):
            raise Red(f"{what}: reply_more came back as an error after {len(bodies)} parts: {r['content'][0]['text'][:300]}")
        text = r["content"][0]["text"]


def whole_view(command):
    """The server's command, asking for THE WHOLE VIEW by name (docs/ops/attach.md, THE MODEL VIEW). A server shows short
    ids (`pr12`) when nothing is asked, as a model reads them; a grade of the record holds a reply to whole ids. The words
    go after the command's own, or into its last word when that is the line a shell or ssh runs."""
    asks = ["--reply-view", "whole"]
    if "mcp" in command:
        return command + asks
    return command[:-1] + [" ".join([command[-1], *asks])]


class Session:
    def __init__(self, command, secs):
        self.p = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
        self.next_id = 0
        self.secs = secs
        self.tools = set()

    def send(self, method, params=None, notify=False):
        msg = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            msg["params"] = params
        if not notify:
            self.next_id += 1
            msg["id"] = self.next_id
        self.p.stdin.write(json.dumps(msg) + "\n")
        self.p.stdin.flush()
        if notify:
            return None
        line = self.p.stdout.readline()
        if not line:
            raise Red(f"the server ended without answering {method} (exit {self.p.poll()})")
        answer = json.loads(line)
        if answer.get("id") != msg["id"]:
            raise Red(f"the answer to {method} carries the id {answer.get('id')}, not {msg['id']}")
        return answer

    def call(self, tool, args, place, view=None):
        """One tools/call. `view` ("whole" or "model") names the view of this one reply in the call itself, beside its
        args, so it reaches the server over any transport (ssh hands no variable on); None leaves the session's own."""
        name = tool
        if "call" not in self.tools:
            arguments = {"args": args}
        elif tool in self.tools:
            arguments = dict(args or {})
        else:
            name = "call"
            arguments = {"verb": verb_name(tool), "args": args}
        if place is not None:
            arguments["place"] = place
        if view is not None:
            arguments["view"] = view
        a = self.send("tools/call", {"name": name, "arguments": arguments})
        if "error" in a:
            raise Red(f"tools/call {tool} was answered with a protocol error: {json.dumps(a['error'])[:300]}")
        return a["result"]

    def done(self, tool, args, place, person):
        r = self.call(tool, args, place)
        if r.get("isError"):
            raise Red(f"tools/call {tool} came back as an error: {r['content'][0]['text'][:300]}")
        s = whole(self, r, f"tools/call {tool}")
        actor = (s.get("receipt") or {}).get("actor") or {}
        if person and actor.get("id") != person:
            raise Red(f"tools/call {tool} was answered as {json.dumps(actor)}, not the person {person}")
        if s.get("answer") != "done":
            raise Red(f"tools/call {tool} answered {s.get('answer')}, not done: {json.dumps(s)[:300]}")
        return s["output"]

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(timeout=20)
        except Exception:
            self.p.kill()


def opened(s, side, *, member=False):
    a = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "m2-step2", "version": "1"}})
    r = a.get("result") or {}
    if r.get("protocolVersion") != "2025-06-18" or "tools" not in (r.get("capabilities") or {}):
        raise Red(f"initialize on {side} was not answered with the revision and the tools capability: {json.dumps(a)[:300]}")
    s.send("notifications/initialized", notify=True)
    a = s.send("tools/list")
    if "error" in a:
        raise Red(f"tools/list on {side} was refused: {a['error'].get('message', '')[:300]}")
    tools = a["result"]["tools"]
    s.tools = {t["name"] for t in tools}
    if "call" in s.tools:
        if s.tools - {"start_map"} != {"call", "help", "reply_more"} or len(s.tools) != len(tools):
            raise Red(f"tools/list on {side} expected call, help, reply_more and optional start_map, got {sorted(s.tools)}")
        reply = s.call("help", {}, None)
        if reply.get("isError"):
            raise Red(f"help on {side} was refused: {reply['content'][0]['text'][:300]}")
        # In call mode help prints one granted verb per line. Server tools such as reply_more stay in tools/list.
        granted = set(whole_text(s, reply, f"help on {side}").splitlines())
        needed = {verb_name(n) for n in NEEDED if n not in s.tools}
        missing = sorted(needed - granted)
        if missing:
            raise Red(f"help on {side} does not list {', '.join(missing)}")
        if member and "grant.give_role" in granted:
            raise Red(f"help on {side} lists grant.give_role for a member")
        if member and "grant.make_owner" in granted:
            raise Red(f"help on {side} lists grant.make_owner for a member")
    else:
        missing = [n for n in NEEDED if n not in s.tools]
        if missing:
            raise Red(f"tools/list on {side} names {len(tools)} tools and not {', '.join(missing)}")
    return {"server": r.get("serverInfo"), "tools": len(tools)}


def waited(secs, what, fn):
    t0, last = time.time(), None
    while time.time() - t0 < secs:
        try:
            got = fn()
            if got is not None:
                return got
        except Red as e:
            last = str(e)
        time.sleep(1)
    raise Red(f"{what} in {secs} s{': ' + last if last else ''}")


def side_a(s, o):
    seen = opened(s, "A", member=True)
    place = json.loads(o.place)
    note_args = json.loads(o.note_args)
    made = s.done("notes_create", note_args, place, o.person)
    note = made["note"]
    view = s.done("notes_brief_view", {"note": note}, place, o.person)
    if view.get("text") != note_args["text"] or view["note"]["writer"] != o.person:
        raise Red(f"notes.brief.view of the note written through MCP gives {json.dumps(view)[:300]}")
    owners = s.done("notes_brief_view", {"note": o.owner_note}, place, o.person)
    if owners.get("text") != o.owner_text or owners["note"]["writer"] != o.owner:
        raise Red(f"notes.brief.view of the Owner's note gives {json.dumps(owners)[:300]}")
    word = o.words

    def found():
        hits = s.done("notes_find", {"words": word, "kind": None, "count": None}, place, o.person)
        return hits if any(h["note"]["note"] == note for h in hits) else None
    waited(60, f"notes.find of '{word}' through MCP does not find the note {note}", found)
    turn_args = json.loads(o.turn_args)
    posted = s.done("talk_turn_post", turn_args, place, o.person)
    page = s.done("talk_read_room", {"room": o.room, "after": None, "rows": None}, place, o.person)
    turns = [t for t in page["turns"] if t["turn"] == posted["turn"]]
    if not turns or turn_args["parts"][0]["text"] not in json.dumps(turns[0]):
        raise Red(f"talk.read.room does not give the turn {posted['turn']} with its text: {json.dumps(page)[:300]}")
    held_reply = s.call("grant_give_role", {"holder": {"kind": "Person", "id": o.person}, "role": "admin", "reach": "Vault"}, place)
    held_sc = held_reply.get("structuredContent") or {}
    if held_reply.get("isError") or held_sc.get("answer") != "held" or not held_sc.get("held"):
        raise Red(f"grant.give_role of admin to itself did not park an Owner Check-In hold: {json.dumps(held_reply)[:300]}")
    r = s.call("grant_make_owner", {"kind": "Person", "id": o.person}, place)
    err = (r.get("structuredContent") or {}).get("error") or {}
    gate_word = (err.get("data") or {}).get("word", "")
    content = r.get("content") or []
    text = content[0].get("text", "") if content and isinstance(content[0], dict) else ""
    if not r.get("isError") or not gate_word or gate_word.startswith("host.") or gate_word not in text:
        raise Red(f"grant.make_owner of itself, outside its grant, did not come back as the Gate's refusal: {json.dumps(r)[:300]}")
    return {**seen, "note": note, "turn": posted["turn"], "refused": text[:200], "word": gate_word}


def side_b(s, o):
    seen = opened(s, "B", member=True)
    place = json.loads(o.place)

    def read():
        view = s.done("notes_brief_view", {"note": o.note}, place, o.person)
        return view if view.get("text") == o.note_text else None
    view = waited(o.secs, f"notes.brief.view on B does not give the note {o.note} written through MCP on A", read)
    if view["note"]["writer"] != o.person:
        raise Red(f"the note read on B names the writer {view['note']['writer']}, not {o.person}")
    return {**seen, "note": o.note}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--side", choices=["a", "b"], required=True)
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--owner", default="")
    ap.add_argument("--owner-note", default="")
    ap.add_argument("--owner-text", default="")
    ap.add_argument("--note-args", default="")
    ap.add_argument("--words", default="")
    ap.add_argument("--turn-args", default="")
    ap.add_argument("--room", default="")
    ap.add_argument("--note", default="")
    ap.add_argument("--note-text", default="")
    ap.add_argument("--secs", type=int, default=90)
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(whole_view(command), o.secs)
    try:
        got = side_a(s, o) if o.side == "a" else side_b(s, o)
        print(json.dumps({"ok": True, **got}))
        return 0
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e)}))
        return 1
    except Exception as e:  # an answer that is not the shape expected
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
        return 1
    finally:
        s.close()


if __name__ == "__main__":
    sys.exit(main())
