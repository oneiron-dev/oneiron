#!/usr/bin/env python3
"""turn_end_whole_client.py: the MCP client of tools/m2/turn_end_whole.sh (row turn-end-whole). It starts the server
command given after `--` (the seat's `--as <key folder> mcp`, on this machine or through ssh) and reads the room as the
seat, as a harness does: the room's headers (talk_read_room, limit 0, NewestFirst, a few rows a page, read on with
`after`), then each kept turn whole (talk_read_turn). Every reply over the server's budget comes in parts, each part
within the budget (its first line included), read on with reply_more; the parts joined are the reply. On B the turns
are waited for until every message of each is there.
--expect is a JSON file: a list of {"name", "kept" (the turn hook end kept), "kind" ("loop": a start opened the turn with
the task and hook end was handed `asked: <task>\\ndone and said: <result>`; "plain": hook end alone was handed the text),
"given" (the file hook end was handed), "task" and "result" (files, for a loop), "markers"}. A loop turn reads: its first
message the start's, holding `asked: <task>` byte for byte; the messages after it `done and said: <result>` byte for
byte; the two joined as hook end was handed them are its input byte for byte. A plain turn's messages joined are its
input byte for byte. Each is Complete (its end and its row's end) and holds each of its markers exactly once.
One JSON object on standard output: {"ok": true, "line": ...} or {"ok": false, "why": ...}. Exit 0 or 1.
  turn_end_whole_client.py --side a|b --place <json> --person <id> --room <id> --expect <file> --budget <n> -- <server>
"""
import argparse
import hashlib
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session, opened, whole_view  # noqa: E402

mcp_client.NEEDED = ["talk_read_room", "talk_read_turn", "reply_more"]
WROTE = "wrote: "
PAGED = re.compile(r"^\[reply_more: (\d+) bytes left, cursor ([^\s:\]]+)")
OPENED = "turn started with the vault's recall"


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


class Reader:
    def __init__(self, s, place, person, budget):
        self.s, self.place, self.person, self.budget = s, place, person, budget
        self.parts = self.replies = self.widest = 0

    def read(self, tool, args):
        """One tool's reply as the harness reads it: every part within the budget, joined; its answer done as the seat."""
        r = self.s.call(tool, args, self.place)
        text = ((r.get("content") or [{}])[0] or {}).get("text") or ""
        if r.get("isError"):
            raise Red(f"{tool} came back as an error: {text[:300]}")
        self.replies += 1
        if PAGED.match(text):
            parts = []
            while True:
                size = len(text.encode())
                self.widest = max(self.widest, size)
                if size > self.budget:
                    raise Red(f"a part of {tool}'s reply is {size} bytes, over the budget of {self.budget}")
                m = PAGED.match(text)
                if not m:
                    raise Red(f"a part of {tool}'s reply has no first line naming the bytes left and the cursor: {text[:200]}")
                parts.append(text.partition("\n")[2])
                self.parts += 1
                if m.group(2) == "none":
                    break
                a = self.s.send("tools/call", {"name": "reply_more", "arguments": {"cursor": m.group(2)}})
                if "error" in a or a["result"].get("isError"):
                    raise Red(f"reply_more did not read on {tool}'s reply: {json.dumps(a)[:300]}")
                text = a["result"]["content"][0]["text"]
            text = "".join(parts)
        else:
            size = len(text.encode())
            self.widest = max(self.widest, size)
            if size > self.budget:
                raise Red(f"{tool}'s reply is {size} bytes in one piece, over the budget of {self.budget}")
            self.parts += 1
        whole = json.loads(text)
        if whole.get("answer") != "done":
            raise Red(f"{tool} answered {whole.get('answer')}, not done: {text[:300]}")
        actor = (whole.get("receipt") or {}).get("actor") or {}
        if actor.get("id") != self.person:
            raise Red(f"{tool} was answered as {json.dumps(actor)}, not the seat {self.person}")
        return whole["output"]

    def headers(self, room):
        """Every turn's header of the room, newest first, page by page."""
        out, after = [], None
        for _ in range(1000):
            page = self.read("talk_read_room", {"room": room, "after": after, "rows": 4, "order": "NewestFirst", "limit": 0})
            out.extend(page.get("turn_headers") or [])
            if not page.get("more"):
                return out
            if page.get("after") == after:
                raise Red(f"talk_read_room gave the page after {json.dumps(after)} again")
            after = page.get("after")
        raise Red("talk_read_room did not end its pages in 1000 reads")


def check(reader, room, e):
    turn = reader.read("talk_read_turn", {"room": room, "turn": e["kept"]})["turn"]
    if not turn or turn.get("turn") != e["kept"]:
        raise Red(f"talk_read_turn of {e['name']} ({e['kept'][:12]}) gave no such turn: {json.dumps(turn)[:300]}")
    ends = (turn.get("end"), (turn.get("row") or {}).get("end"))
    if ends != ("Complete", "Complete"):
        raise Red(f"the turn of {e['name']}: its end reads {ends[0]} and its row's end {ends[1]}, not both Complete")
    texts = [m.get("text") for m in turn.get("messages") or []]
    if any(t is None for t in texts):
        raise Red(f"the turn of {e['name']}: a message gives no text to the seat")
    given = open(e["given"], encoding="utf-8").read()
    joined = "".join(texts)
    if e["kind"] == "plain":
        kept = joined
        if texts and texts[0].startswith(OPENED):
            raise Red(f"the turn of {e['name']}, ended alone, begins with a start's message")
    else:
        task, result = open(e["task"], encoding="utf-8").read(), open(e["result"], encoding="utf-8").read()
        if len(texts) < 2 or not texts[0].startswith(OPENED):
            raise Red(f"the turn of {e['name']} is not the turn its start opened, gone on with by its end ({len(texts)} messages)")
        asked = texts[0].partition("\nasked: ")[2]
        if sha(asked) != sha(task):
            raise Red(f"the turn of {e['name']}: its start's message holds {len(asked.encode())} bytes of the task, not the task's {len(task.encode())} byte for byte (its last 120: {asked[-120:]!r})")
        said = "".join(texts[1:])
        if "wrote" in e:
            # (tools/m2/team_seats.sh) the end adds hook end's line naming the notes the person wrote since the start:
            # each note of e["wrote"] once and no other: not even a note of a second session under the same key (row
            # t06-mcp-note-own-session: each session's MCP server notes its writes as that session's)
            said, _, line = said.rpartition("\n" + WROTE)
            ids = [w.split(" ")[-1] for w in line.split(", ")] if said else []
            for w in e["wrote"]:
                if ids.count(w) != 1:
                    raise Red(f"the turn of {e['name']}: hook end's line names its note {w[:12]} {ids.count(w)} times, not once: {WROTE}{line[:300]}")
            other = [w for w in ids if w not in e["wrote"]]
            if other or len(ids) != len(set(ids)):
                raise Red(f"the turn of {e['name']}: hook end's line names notes not its own, or one twice: {WROTE}{line[:300]}")
        if sha(said) != sha("done and said: " + result):
            raise Red(f"the turn of {e['name']}: its end's messages hold {len(said.encode())} bytes, not 'done and said: ' and the result's {len(result.encode())} byte for byte (its last 120: {said[-120:]!r})")
        kept = "asked: " + asked + "\n" + said
    if sha(kept) != sha(given):
        raise Red(f"the turn of {e['name']}: what it keeps ({len(kept.encode())} bytes) is not what hook end was handed ({len(given.encode())} bytes) byte for byte")
    for marker in e["markers"]:
        if joined.count(marker) != 1:
            raise Red(f"the turn of {e['name']}: its marker {marker} stands in it {joined.count(marker)} times, not once")
    return len(given.encode()), len(texts), sha(given)[:12]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--side", choices=["a", "b"], required=True)
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--room", required=True)
    ap.add_argument("--expect", required=True)
    ap.add_argument("--budget", type=int, required=True)
    ap.add_argument("--secs", type=int, default=180)
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    expect = json.load(open(o.expect))
    s = Session(whole_view(command), o.secs)
    try:
        opened(s, o.side.upper())
        reader = Reader(s, json.loads(o.place), o.person, o.budget)
        # every kept turn is in the room's headers with every byte of its messages (on B: once the path carried it)
        need = {e["kept"]: e for e in expect}
        t0, last = time.time(), ""
        while True:
            try:
                heads = {h["turn"]: h for h in reader.headers(o.room)}
                missing = [e["name"] for k, e in need.items() if k not in heads]
                if not missing:
                    break
                last = f"the room's headers on {o.side.upper()} do not name the turns of {', '.join(missing)}"
            except Red as red:
                if o.side == "a":
                    raise
                last = str(red)
            if o.side == "a" or time.time() - t0 > o.secs:
                raise Red(last + (f" after {o.secs} s" if o.side == "b" else ""))
            time.sleep(2)
        seen = []
        for e in expect:
            for _ in range(o.secs // 2):
                try:
                    seen.append((e["name"],) + check(reader, o.room, e))
                    break
                except Red as red:
                    if o.side == "a":
                        raise
                    last = str(red)
                    time.sleep(2)
            else:
                raise Red(f"on B after {o.secs} s: {last}")
        line = "; ".join(f"{n}: {b} bytes in {m} messages, sha256 {h}" for n, b, m, h in seen)
        print(json.dumps({"ok": True, "line": f"{line} ({reader.replies} replies in {reader.parts} parts, the widest {reader.widest} bytes, budget {o.budget})"}))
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
