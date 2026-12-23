#!/usr/bin/env python3
"""room_newest_door_client.py: the MCP client of tools/m2/room_newest_door.sh (row hole-room-newest-door). It starts the
server command given after `--` (a seat's `--as <key folder> mcp`, its reply budget 8000 as the lead's) and speaks MCP to
it as a harness does. As the seat it posts 12 turns of 8 KiB of Japanese text each (talk_turn_post, each after the one
before) and reads the room at its door:
  - tools/list: talk_read_room's description names both arguments, order (NewestFirst) and limit (limit 0, headers
    alone), output.head and the walk back by talk_read_turn and follows; its args' schema has order and limit;
  - ONE call, order NewestFirst, limit 0, rows 10, comes back whole in ONE part (no reply_more line, within the budget):
    the 10 newest turn ids newest to oldest, each header with its at, seat, follows (the turn before it), bytes (the
    body's whole length) and its first 60 characters, and no body; more is true;
  - its next_after, handed in as after, gives the 2 older turns, newest to oldest, and more false;
  - output.head is the newest turn; talk_read_turn {room, turn: head} gives it whole and its row.follows is the turn
    before it;
  - rows 0 is refused with its code (talk.page_refused) and its words (page limit must be positive) and names the
    headers' argument (`limit` 0) after them;
  - the read with neither argument gives the 12 turns oldest first, every body whole, no headers, as before (a reply
    over the budget is read on by reply_more and joined, as a harness does).
One JSON object on standard output: {"ok": true, "line": ...} or {"ok": false, "why": the first answer that was not the
expected one}. Exit 0 or 1.
"""
import argparse
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session, whole_view  # noqa: E402

mcp_client.NEEDED = ["talk_turn_post", "talk_read_room", "talk_read_turn"]
PAGED = re.compile(r"^\[reply_more: \d+ bytes left, cursor ([^\s:\]]+)")
BUDGET = 8000
TURNS = 12
SIZE = 8192
ROWS = 10
CHARS = 60


def japanese(n):
    """About 8 KiB of Japanese text, lines longer than 60 characters, distinct for each turn."""
    lines, i = [], 0
    while sum(len(x.encode()) + 1 for x in lines) < SIZE:
        lines.append(f"第{n}回の報告、{i}行目：日本語の文書を画像から読み取り、各ページの文字認識の結果を確かめて、誤りを記録し、次の作業に備える。")
        i += 1
    raw = "\n".join(lines).encode()[:SIZE]
    while True:
        try:
            return raw.decode()
        except UnicodeDecodeError:
            raw = raw[:-1]


def joined(s, r, tool):
    """The text of a tool's reply, its parts read on by reply_more and joined; and how many parts it came in."""
    text = ((r.get("content") or [{}])[0] or {}).get("text") or ""
    if not PAGED.match(text):
        return text, 1
    parts = []
    while True:
        m = PAGED.match(text)
        if not m:
            raise Red(f"a part of {tool}'s reply has no first line naming the bytes left and the cursor: {text[:200]}")
        parts.append(text.partition("\n")[2])
        if m.group(1) == "none":
            return "".join(parts), len(parts)
        a = s.send("tools/call", {"name": "reply_more", "arguments": {"cursor": m.group(1)}})
        if "error" in a or a["result"].get("isError"):
            raise Red(f"reply_more did not read on {tool}'s reply: {json.dumps(a)[:300]}")
        text = a["result"]["content"][0]["text"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--room", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--place", default="")
    ap.add_argument("--turn", required=True, help="the form of a post, with @ROOM@ and @TEXT@ to fill")
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(whole_view(command), 120)
    place = json.loads(o.place) if o.place else None
    passed = []
    try:
        mcp_client.opened(s, "A as the seat")
        tools = {t["name"]: t for t in s.send("tools/list")["result"]["tools"]}
        tool = tools["talk_read_room"]
        said = tool.get("description", "")
        for word in ("order", "NewestFirst", "limit", "limit 0", "headers", "head", "talk_read_turn", "follows"):
            if not re.search(r"(?<![\w])" + re.escape(word) + r"(?![\w])", said):
                raise Red(f"the description of talk_read_room as tools/list gives it does not name {word!r}: {said[:900]}")
        fields = ((tool.get("inputSchema") or {}).get("properties") or {}).get("args", {}).get("properties") or {}
        if "order" not in fields or "limit" not in fields:
            raise Red(f"the args of talk_read_room as tools/list gives them have no order or no limit: {sorted(fields)}")
        passed.append("tools/list: talk_read_room's description names order (NewestFirst), limit (limit 0, headers), output.head and the walk back by talk_read_turn and follows")

        posted, texts = [], []
        for n in range(1, TURNS + 1):
            text = japanese(n)
            args = json.loads(o.turn.replace("@ROOM@", o.room).replace("@TEXT@", "-"))
            args["placing"]["head"] = posted[-1] if posted else None
            args["parts"] = [{"text": text, "quote": None}]
            r = s.call("talk_turn_post", args, place)
            body, _ = joined(s, r, "talk_turn_post")
            if r.get("isError"):
                raise Red(f"the post of turn {n} was refused: {body[:300]}")
            posted.append(json.loads(body)["output"]["turn"])
            texts.append(text)
        name = {t: f"t{i + 1}" for i, t in enumerate(posted)}
        names = lambda ids: "[" + ",".join(name.get(i, str(i)[:12]) for i in ids) + "]"  # noqa: E731
        passed.append(f"{TURNS} turns posted, each of {len(texts[0].encode())} bytes of Japanese text, each after the one before")

        def read(what, args):
            r = s.call("talk_read_room", {"room": o.room, **args}, place)
            text, parts = joined(s, r, "talk_read_room")
            if r.get("isError"):
                raise Red(f"the read {what} came back as an error: {text[:300]}")
            whole = json.loads(text)
            if whole.get("answer") != "done":
                raise Red(f"the read {what} answered {whole.get('answer')}, not done: {text[:300]}")
            if ((whole.get("receipt") or {}).get("actor") or {}).get("id") != o.person:
                raise Red(f"the read {what} was not answered as the seat")
            return whole["output"], r, parts

        # ONE call: newest first, headers alone, rows 10: whole in one part
        out, r, parts = read("newest first, limit 0, rows 10", {"order": "NewestFirst", "limit": 0, "rows": ROWS})
        first = r["content"][0]["text"]
        size = len(first.encode())
        if parts != 1 or PAGED.match(first) or size > BUDGET or len(r["content"]) != 1:
            raise Red(f"the read newest first with headers alone and rows {ROWS} came in {parts} parts ({size} bytes in the first), not whole in one part within the budget {BUDGET}")
        hs = out.get("turn_headers") or []
        want = posted[::-1][:ROWS]
        if [h.get("turn") for h in hs] != want or out.get("turns"):
            raise Red(f"the read newest first with headers alone and rows {ROWS} gave headers {names(h.get('turn') for h in hs)} and {len(out.get('turns') or [])} whole turns, not {names(want)} alone")
        before = {t: (posted[i - 1] if i else None) for i, t in enumerate(posted)}
        for h in hs:
            n = name[h["turn"]]
            for field in ("turn", "at", "seat", "follows", "messages"):
                if field not in h:
                    raise Red(f"the header of {n} has no {field}: {json.dumps(h, ensure_ascii=False)[:300]}")
            if h["seat"] != o.person:
                raise Red(f"the header of {n} names the seat {str(h['seat'])[:12]}, not this seat")
            if h["follows"] != before[h["turn"]]:
                raise Red(f"the header of {n} says it follows {names([h['follows']])}, not {names([before[h['turn']]])}")
            body = texts[posted.index(h["turn"])]
            m = (h["messages"] or [{}])[0]
            line = body.split("\n")[0][:CHARS]
            if len(h["messages"]) != 1 or m.get("bytes") != len(body.encode()) or m.get("text") != line or m.get("shown") != len(line.encode()):
                raise Red(f"the header of {n} does not give the body's {len(body.encode())} bytes and its first {CHARS} characters alone: {json.dumps(m, ensure_ascii=False)[:300]}")
        if out.get("more") is not True or out.get("next_after") is None:
            raise Red(f"the read of the {ROWS} newest says more {out.get('more')} and next_after {json.dumps(out.get('next_after'))}, with 2 older turns to come")
        passed.append(f"ONE call order NewestFirst, limit 0, rows {ROWS}: whole in one part of {size} bytes (budget {BUDGET}), the {ROWS} newest ids newest to oldest {names(h['turn'] for h in hs)}, each header with at, seat, follows, bytes and its first {CHARS} characters, no body")

        older, _, _ = read("after its next_after", {"order": "NewestFirst", "limit": 0, "rows": ROWS, "after": out["next_after"]})
        got = [h.get("turn") for h in older.get("turn_headers") or []]
        if got != posted[1::-1] or older.get("more") is not False:
            raise Red(f"the read after the next_after gave {names(got)} with more {older.get('more')}, not [t2,t1] with more false")
        passed.append("its next_after handed in as after: the 2 older [t2,t1], more false")

        head = out.get("head")
        if head != posted[-1]:
            raise Red(f"output.head is {names([head])}, not the newest turn t{TURNS}")
        r = s.call("talk_read_turn", {"room": o.room, "turn": head}, place)
        text, _ = joined(s, r, "talk_read_turn")
        if r.get("isError"):
            raise Red(f"talk_read_turn of the head came back as an error: {text[:300]}")
        turn = json.loads(text)["output"]["turn"] or {}
        if turn.get("turn") != head or [m.get("text") for m in turn.get("messages") or []] != [texts[-1]] or (turn.get("row") or {}).get("follows") != posted[-2]:
            raise Red(f"talk_read_turn of the head did not give t{TURNS} whole with row.follows t{TURNS - 1}: {text[:300]}")
        passed.append(f"output.head is t{TURNS}; talk_read_turn {{room, turn: head}} gives it whole and its row.follows is t{TURNS - 1}")

        r = s.call("talk_read_room", {"room": o.room, "order": "NewestFirst", "rows": 0}, place)
        text = r["content"][0]["text"]
        words, code = "page limit must be positive", "talk.page_refused"
        at_words = text.find(words)
        if not r.get("isError") or code not in text or at_words < 0 or text.find("`limit` 0", at_words + len(words)) < 0:
            raise Red(f"rows 0 is not refused with {code} and {words!r}, then naming `limit` 0: {text[:300]}")
        passed.append(f"rows 0 refused: {text[:240]}")

        plain, r, parts = read("with neither argument", {})
        ids = [t.get("turn") for t in plain.get("turns") or []]
        bodies = [[m.get("text") for m in t.get("messages") or []] for t in plain.get("turns") or []]
        if ids != posted or bodies != [[t] for t in texts] or "turn_headers" in plain:
            raise Red(f"the read with neither argument gave {names(ids)} (headers {'turn_headers' in plain}), not the {TURNS} turns oldest first, whole")
        for field in ("after", "head", "more", "next_after", "read_on", "turns"):
            if field not in plain:
                raise Red(f"the read with neither argument has no {field}, which it gave before")
        if plain["more"] is not False or plain["head"] != head:
            raise Red(f"the read with neither argument says more {plain['more']} and head {names([plain['head']])}")
        same, _, _ = read("order OldestFirst, limit null", {"order": "OldestFirst", "limit": None})
        if same != plain:
            raise Red("the read with order OldestFirst and limit null does not give what the read with neither argument gave")
        passed.append(f"neither argument: the {TURNS} turns oldest first, every body whole, no headers, as before ({parts} parts joined); OldestFirst with limit null the same")
        print(json.dumps({"ok": True, "passed": passed, "line": "; ".join(passed)}, ensure_ascii=False))
        return 0
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e), "passed": passed}, ensure_ascii=False))
        return 1
    except Exception as e:  # an answer that is not the shape expected
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}", "passed": passed}, ensure_ascii=False))
        return 1
    finally:
        s.close()


if __name__ == "__main__":
    sys.exit(main())
