#!/usr/bin/env python3
"""room_newest_client.py: the MCP client of tools/m2/room_newest.sh (row hole-room-newest). It starts the server command
given after `--` (a seat's `--as <key folder> mcp`) and speaks MCP to it as a harness does. As the seat it posts three
turns in the room (talk_turn_post) and reads the room (talk_read_room):
  - the tool's description says both orders;
  - rows=1, order NewestFirst gives the third turn alone;
  - after=<the first turn's id, as text> gives the second and the third, in that order;
  - rows=1 read on oldest first from no after, each time with after=<the read_on the read before gave, unchanged>, gives
    the first, the second, the third and then nothing, none repeated and none skipped; the same newest first gives
    the third, the second, the first and then nothing; a read that gave nothing still names where to read on;
  - a fourth turn posted then is what after=<that last read_on> gives.
Every read answers done as the seat. One JSON object on standard output: {"ok": true, "line": ...} or
{"ok": false, "why": the first answer that was not the expected one}. Exit 0 or 1.
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session, whole_view  # noqa: E402

mcp_client.NEEDED = ["talk_turn_post", "talk_read_room"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--room", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--place", default="")
    ap.add_argument("--turn", required=True, help="the form of a post, with @ROOM@ and @TEXT@ to fill")
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(whole_view(command), 60)
    place = json.loads(o.place) if o.place else None
    passed = []
    try:
        mcp_client.opened(s, "A as the seat")
        tools = s.send("tools/list")["result"]["tools"]
        read_tool = next(t for t in tools if t["name"] == "talk_read_room")
        said = read_tool.get("description", "")
        if "NewestFirst" not in said or "OldestFirst" not in said:
            raise Red(f"the description of talk_read_room does not say both orders (NewestFirst, OldestFirst): {said[:400]}")
        passed.append("the description of talk_read_room says both orders")

        posted = []

        def post(text):
            # each turn on the trunk follows the one before it (the first: the room is empty)
            args = json.loads(o.turn.replace("@ROOM@", o.room).replace("@TEXT@", text))
            args["placing"]["head"] = posted[-1] if posted else None
            posted.append(s.done("talk_turn_post", args, place, o.person)["turn"])
            return posted[-1]

        def read(**fields):
            args = {"room": o.room, **fields}
            out = s.done("talk_read_room", args, place, o.person)
            return [t["turn"] for t in out["turns"]], out

        texts = ["the first turn of the room", "the second turn of the room", "the third turn of the room"]
        turns = [post(t) for t in texts]
        name = {t: f"t{i + 1}" for i, t in enumerate(turns)}
        names = lambda ids: "[" + ",".join(name.get(i, i[:12]) for i in ids) + "]"  # noqa: E731
        passed.append(f"three turns posted as the seat: {' '.join(t[:12] for t in turns)}")

        got, _ = read(rows=1, order="NewestFirst")
        if got != [turns[2]]:
            raise Red(f"rows=1 newest first gave {names(got)}, not the third turn [t3]")
        passed.append("rows=1 newest first gives [t3]")

        got, out = read(after=turns[0], rows=None)
        if got != turns[1:]:
            raise Red(f"after=<the first turn's id, a string> gave {names(got)}, not [t2,t3]")
        passed.append("after=<t1's id as text> gives [t2,t3]")
        got, _ = read(after=out["read_on"], rows=None)
        if got:
            raise Red(f"after=<the read_on of the read that gave [t2,t3]> gave {names(got)}, not nothing")

        def walk(order, want):
            seen, after, last = [], None, None
            for _ in range(len(turns) + 2):
                got, out = read(rows=1, after=after, order=order)
                if out.get("read_on") is None:
                    raise Red(f"a read {order} after {json.dumps(after)} gave {names(got)} and no read_on to read on from")
                last = out["read_on"]
                if not got:
                    break
                seen += got
                after = out["read_on"]
            else:
                raise Red(f"reading on {order} with rows=1 gave no empty page after {names(seen)}")
            if seen != want:
                raise Red(f"reading on {order} with rows=1 and after=<the read_on before> gave {names(seen)}, not {names(want)}")
            if after is not None and last != after:
                raise Red(f"the read that gave nothing {order} named {json.dumps(last)} to read on from, not {json.dumps(after)}")
            return last

        last = walk("OldestFirst", turns)
        passed.append("rows=1 oldest first, each with after=<the read_on before, unchanged>: [t1] [t2] [t3] [], none repeated, none skipped")
        walk("NewestFirst", turns[::-1])
        passed.append("rows=1 newest first, the same: [t3] [t2] [t1] []")
        fourth = post("the fourth turn of the room")
        name[fourth] = "t4"
        got, _ = read(after=last, rows=None)
        if got != [fourth]:
            raise Red(f"after=<the read_on of the empty read> gave {names(got)} once a fourth turn was posted, not [t4]")
        passed.append("a fourth turn posted then is what after=<the read_on of the empty read> gives: [t4]")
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
