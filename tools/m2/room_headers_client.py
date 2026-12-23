#!/usr/bin/env python3
"""room_headers_client.py: the MCP client of tools/m2/room_headers.sh (row hole-room-headers). It starts the server
command given after `--` (a seat's `--as <key folder> mcp`) and speaks MCP to it as a harness does. As the seat it posts
three turns in the room (talk_turn_post), the second of two messages: a short one and a big one of 40,000 bytes (or the
largest a post takes, if that is less), and reads the room (talk_read_room) and one turn (talk_read_turn):
  - the description of talk_read_room says to read headers first (limit 0, newest first), then one turn with
    talk_read_turn; the description of talk_read_turn names both of its fields, room and turn;
  - limit 0 with rows=3 gives three headers, newest first, in under 4,000 bytes of result, with the big message's true
    length, each message's first line, and the room's id and the turn's id;
  - a limit of 100 cuts the big body to at most 100 bytes and says so (shown of bytes); the short bodies come whole;
  - the room and turn of a header passed to talk_read_turn give that turn whole;
  - a read without the limit gives the turns whole, every body in full, as before (and limit null the same);
  - rows=1, limit 0, newest first, read on with after=<the `after` it gave>: [t3] [t2] [t1] [], more true, true, false;
  - in EVERY read the value for after (`after`, the same as `read_on`) and whether more follows (`more`) stand whole
    within the result's first 300 bytes.
The result is the text of the tool's result, as a harness shows it. One JSON object on standard output:
{"ok": true, "line": ...} or {"ok": false, "why": the first answer that was not the expected one}. Exit 0 or 1.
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

# The seat's server gives a reply over its budget in parts (row hole-reply-budget; 12000 bytes unless its config sets
# another): the first line of each names the bytes left and the cursor, and the tool reply_more reads on. A harness reads
# on, and so does this client: a reply that came in parts is joined, each part without its first line, into the reply's
# own text, byte for byte, and every check below reads that text as before.
PAGED = re.compile(r"^\[reply_more: \d+ bytes left, cursor ([^\s:\]]+)")
_one_call = Session.call


def _read_on(self, tool, args, place):
    r = _one_call(self, tool, args, place)
    text = ((r.get("content") or [{}])[0] or {}).get("text") or ""
    if not PAGED.match(text):
        return r
    parts = []
    while True:
        m = PAGED.match(text)
        if not m:
            raise Red(f"a part of {tool}'s reply has no first line naming the bytes left and the cursor: {text[:200]}")
        parts.append(text.partition("\n")[2])
        if m.group(1) == "none":
            break
        a = self.send("tools/call", {"name": "reply_more", "arguments": {"cursor": m.group(1)}})
        if "error" in a or a["result"].get("isError"):
            raise Red(f"reply_more did not read on {tool}'s reply: {json.dumps(a)[:300]}")
        text = a["result"]["content"][0]["text"]
    return {**r, "content": [{"type": "text", "text": "".join(parts)}]}


Session.call = _read_on

BIG = 40_000
HEAD = 300
SMALL = 4_000


def big_text(size):
    """A body of exactly `size` bytes, many lines, as a DECISION.md is."""
    first = "# DECISION: the plan of the OCR batch as it stands"
    lines = [first]
    n = 0
    while sum(len(x) + 1 for x in lines) < size:
        n += 1
        lines.append(f"- line {n}: the page set, its model, its GPU and what each run gave, written out in full.")
    text = "\n".join(lines)
    return text[:size], first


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
    reads = [0]
    try:
        mcp_client.opened(s, "A as the seat")
        tools = {t["name"]: t for t in s.send("tools/list")["result"]["tools"]}
        said = tools["talk_read_room"].get("description", "")
        for word in ("limit 0", "NewestFirst", "talk_read_turn", "headers first"):
            if word not in said:
                raise Red(f"the description of talk_read_room does not say {word!r}: {said[:600]}")
        passed.append("talk_read_room's description says: headers first (limit 0, NewestFirst), then talk_read_turn")
        said = tools["talk_read_turn"].get("description", "")
        m = re.search(r"the fields ([^;.]*)", said)
        named = [f.strip() for f in m.group(1).split(",")] if m else []
        if sorted(named) != ["room", "turn"] or not re.search(r"every one required|required: (room, turn|turn, room)", said):
            raise Red(f"the description of talk_read_turn does not name both of its fields, room and turn, as required: {said[:600]}")
        passed.append("talk_read_turn's description names both its fields, room and turn, required")

        posted = []

        def post(parts):
            args = json.loads(o.turn.replace("@ROOM@", o.room).replace("@TEXT@", "-"))
            args["placing"]["head"] = posted[-1] if posted else None
            args["parts"] = [{"text": p, "quote": None} for p in parts]
            r = s.call("talk_turn_post", args, place)
            if r.get("isError"):
                return None, r["content"][0]["text"][:300]
            out = (r.get("structuredContent") or json.loads(r["content"][0]["text"]))["output"]
            posted.append(out["turn"])
            return out["turn"], None

        t1, why = post(["the first turn of the room"])
        if not t1:
            raise Red(f"the first post was refused: {why}")
        asked = "asked: the plan of the OCR batch\nand the decision as it stands"
        size, refusals = None, []
        for want in (BIG, 32_768, 16_384, 8_192):
            big, first = big_text(want)
            t2, why = post([asked, big])
            if t2:
                size = want
                break
            refusals.append(f"{want}: {why}")
        if not size:
            raise Red(f"no post of a big message was taken: {'; '.join(refusals)}")
        t3, why = post(["the third turn of the room"])
        if not t3:
            raise Red(f"the third post was refused: {why}")
        turns = [t1, t2, t3]
        name = {t: f"t{i + 1}" for i, t in enumerate(turns)}
        names = lambda ids: "[" + ",".join(name.get(i, str(i)[:12]) for i in ids) + "]"  # noqa: E731
        passed.append(f"three turns posted, the second of two messages, one of {size} bytes" + (f" (refused larger: {refusals})" if refusals else ""))

        def read(what, **fields):
            """One read of the room; checks that read_on and more stand in the result's first 300 bytes."""
            args = {"room": o.room, **fields}
            r = s.call("talk_read_room", args, place)
            text = r["content"][0]["text"]
            if r.get("isError"):
                raise Red(f"the read {what} came back as an error: {text[:300]}")
            whole = json.loads(text)
            if whole.get("answer") != "done":
                raise Red(f"the read {what} answered {whole.get('answer')}, not done: {text[:300]}")
            actor = (whole.get("receipt") or {}).get("actor") or {}
            if actor.get("id") != o.person:
                raise Red(f"the read {what} was answered as {json.dumps(actor)}, not the seat")
            out = whole["output"]
            head = text.encode()[:HEAD].decode("utf-8", errors="ignore")
            if out.get("after") != out.get("read_on"):
                raise Red(f"the read {what}: after is {json.dumps(out.get('after'))}, read_on {json.dumps(out.get('read_on'))}: not the same value")
            for field in ("after", "more"):
                at = head.find(f'"{field}":')
                try:
                    if at < 0:
                        raise ValueError("not there")
                    value, _ = json.JSONDecoder().raw_decode(head, at + len(field) + 3)
                except ValueError:
                    raise Red(f"the read {what}: {field} is not whole within the result's first {HEAD} bytes: {head!r}")
                if value != out.get(field):
                    raise Red(f"the read {what}: {field} in the first {HEAD} bytes is {value!r}, the whole result says {out.get(field)!r}")
            if out["more"] != (out.get("next_after") is not None):
                raise Red(f"the read {what}: more is {out['more']} while next_after is {json.dumps(out.get('next_after'))}")
            reads[0] += 1
            return out, len(text.encode())

        # limit 0, rows 3, newest first: three headers, small, with the big message's true length
        out, n = read("limit 0 rows 3 newest first", rows=3, order="NewestFirst", limit=0)
        hs = out.get("turn_headers") or []
        if [h["turn"] for h in hs] != turns[::-1] or out.get("turns"):
            raise Red(f"limit 0 rows 3 newest first gave headers {names(h['turn'] for h in hs)} and {len(out.get('turns') or [])} whole turns, not headers [t3,t2,t1] alone")
        if n >= SMALL:
            raise Red(f"limit 0 rows 3 gave {n} bytes of result, not under {SMALL}")
        for h in hs:
            for field in ("room", "turn", "at", "seat", "end", "messages"):
                if field not in h:
                    raise Red(f"the header of {name[h['turn']]} has no {field}: {json.dumps(h)[:300]}")
            if h["room"] != o.room or h["seat"] != o.person:
                raise Red(f"the header of {name[h['turn']]} names the room {h['room'][:12]} and the seat {h['seat'][:12]}, not this room and this seat")
        h2 = hs[1]
        ms = h2["messages"]
        if [m["order"] for m in ms] != [0, 1] or ms[1]["bytes"] != size or ms[0]["bytes"] != len(asked.encode()):
            raise Red(f"the header of t2 gives its messages as {json.dumps(ms)[:300]}, not orders 0 and 1 of {len(asked.encode())} and {size} bytes")
        if ms[1]["text"] != first or ms[1]["shown"] != len(first.encode()) or ms[0]["text"] != asked.split("\n")[0]:
            raise Red(f"the header of t2 does not give each message's first line: {json.dumps(ms)[:300]}")
        passed.append(f"limit 0 rows 3 newest first: three headers [t3,t2,t1] in {n} bytes of result, the big message's length {ms[1]['bytes']}, each first line")

        # limit 100: the big body cut, and it says so
        out, n = read("limit 100 rows 3", rows=3, limit=100)
        hs = {h["turn"]: h for h in out.get("turn_headers") or []}
        if sorted(hs) != sorted(turns):
            raise Red(f"limit 100 rows 3 gave headers {names(hs)}, not the three turns")
        ms = hs[t2]["messages"]
        big_m = ms[1]
        if not (big_m["shown"] <= 100 and big_m["bytes"] == size and big_m["shown"] < big_m["bytes"] and big_m["text"] == big.encode()[:big_m["shown"]].decode()):
            raise Red(f"limit 100 does not cut the big body to at most 100 bytes and say how many of how many: {json.dumps(big_m)[:300]}")
        if ms[0]["text"] != asked or ms[0]["shown"] != ms[0]["bytes"]:
            raise Red(f"limit 100 cut a body shorter than 100 bytes: {json.dumps(ms[0])[:300]}")
        passed.append(f"limit 100: the big body cut, shown {big_m['shown']} of {big_m['bytes']} bytes; the short ones whole ({n} bytes of result)")

        # the ids of a header passed to talk_read_turn give that turn whole
        r = s.call("talk_read_turn", {"room": h2["room"], "turn": h2["turn"]}, place)
        if r.get("isError"):
            raise Red(f"talk_read_turn with the header's room and turn came back as an error: {r['content'][0]['text'][:300]}")
        whole_turn = (r.get("structuredContent") or json.loads(r["content"][0]["text"]))["output"]["turn"]
        texts = [m["text"] for m in (whole_turn or {}).get("messages", [])]
        if not whole_turn or whole_turn["turn"] != t2 or texts != [asked, big]:
            raise Red(f"talk_read_turn with the header's room and turn did not give t2 whole: {json.dumps(whole_turn)[:300]}")
        passed.append("talk_read_turn {room, turn} of t2's header gives t2 whole, every body in full")

        # a read without the limit: what it gave before
        out, n = read("without the limit, rows 3", rows=3)
        if "turn_headers" in out or [t["turn"] for t in out["turns"]] != turns:
            raise Red(f"a read without the limit gave {names(t['turn'] for t in out['turns'])} and headers {'turn_headers' in out}, not the turns [t1,t2,t3] whole")
        for field in ("turns", "next_after", "head", "read_on"):
            if field not in out:
                raise Red(f"a read without the limit has no {field}, which it gave before")
        if out["turns"][1] != whole_turn:
            raise Red(f"a read without the limit gives t2 otherwise than talk_read_turn: {json.dumps(out['turns'][1])[:300]}")
        nulled, _ = read("limit null, rows 3", rows=3, limit=None)
        if nulled != out:
            raise Red("a read with limit null does not give what the read without it gave")
        passed.append(f"without the limit (and with limit null): the turns [t1,t2,t3] whole, bodies in full, as before ({n} bytes of result)")

        # reading on with headers: rows 1, limit 0, newest first, after=<read_on>
        seen, after, mores = [], None, []
        for _ in range(len(turns) + 2):
            fields = {"rows": 1, "order": "NewestFirst", "limit": 0}
            if after is not None:
                fields["after"] = after
            out, n = read(f"rows 1 limit 0 newest first after {json.dumps(after)[:40]}", **fields)
            got = [h["turn"] for h in out.get("turn_headers") or []]
            mores.append(out["more"])
            if not got:
                break
            seen += got
            after = out["after"]
        if seen != turns[::-1] or mores != [True, True, False, False]:
            raise Red(f"reading on rows 1 limit 0 newest first gave {names(seen)} with more {mores}, not [t3,t2,t1] with more [True, True, False, False]")
        passed.append("rows 1 limit 0 newest first, read on with after=<the after it gave>: [t3] [t2] [t1] [], more true, true, false")
        passed.append(f"in each of {reads[0]} reads after (the value to hand in as after, read_on's) and more stand whole in the result's first {HEAD} bytes")
        print(json.dumps({"ok": True, "passed": passed, "line": "; ".join(passed)}))
        return 0
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e), "passed": passed}))
        return 1
    except Exception as e:  # an answer that is not the shape expected
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}", "passed": passed}))
        return 1
    finally:
        s.close()


if __name__ == "__main__":
    sys.exit(main())
