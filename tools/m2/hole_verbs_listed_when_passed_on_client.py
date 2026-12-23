#!/usr/bin/env python3
"""hole_verbs_listed_when_passed_on_client.py: the MCP client of tools/m2/hole_verbs_listed_when_passed_on.sh (row
hole-verbs-listed-when-passed-on). It starts the server command given after `--` (`oneiron mcp` at the check's own
vault) and speaks MCP to it as a harness does; a reply in parts is joined by reply_more before it is read.
  --phase waits: talk stands under another declaration than the program links. tools/list carries talk_read_room and
     every other talk_ tool, each description STARTING with the one sentence that the pack talk is in force under
     another declaration and waits on the Owner's pack.accept_upgrade (a tool of notes does not say it); a call of
     talk_read_room in the room is refused by name: isError, the Gate's word gate.not_available_here.
  --phase answers: after the Owner's accept, tools/list carries talk_read_room without that sentence (no tool says
     it), and the same call answers done with the room's turn (--turn).
One JSON object on standard output: {"ok": true, "line": ...} or {"ok": false, "why": the first answer not expected}.
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session, whole, whole_view  # noqa: E402

mcp_client.NEEDED = ["talk_read_room", "notes_create", "reply_more"]
SAYS = "NOT AVAILABLE HERE YET: the pack talk is in force under another declaration"
WORD = "gate.not_available_here"


def listed(s):
    a = s.send("tools/list")
    if "error" in a:
        raise Red(f"tools/list was refused: {a['error'].get('message', '')[:300]}")
    return {t["name"]: t for t in a["result"]["tools"]}


def talk_tools(tools):
    return {n: t for n, t in tools.items() if (t.get("_meta") or {}).get("verb", "").startswith("talk.")}


def word_of(r):
    """The Gate's word of a refused tool reply: its structured error's data.word, else the word in its text."""
    err = (r.get("structuredContent") or {}).get("error") or {}
    data = err.get("data") if isinstance(err, dict) else None
    if isinstance(data, dict) and data.get("word"):
        return data["word"]
    text = (r.get("content") or [{}])[0].get("text", "")
    return WORD if WORD in text else None


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--phase", choices=["waits", "answers"], required=True)
    p.add_argument("--room", required=True)
    p.add_argument("--turn", required=True)
    p.add_argument("command", nargs=argparse.REMAINDER)
    a = p.parse_args()
    command = a.command[1:] if a.command[:1] == ["--"] else a.command
    s = Session(whole_view(command), 60)
    args = {"room": a.room, "after": None, "rows": None}
    try:
        mcp_client.opened(s, "A")
        tools = listed(s)
        talk = talk_tools(tools)
        if "talk_read_room" not in talk:
            raise Red(f"tools/list carries no talk_read_room among {len(tools)} tools")
        if a.phase == "waits":
            for name, t in sorted(talk.items()):
                d = t.get("description", "")
                first = d.split(". ", 1)[0]
                if not d.startswith(SAYS) or "pack.accept_upgrade" not in first:
                    raise Red(f"the description of {name} does not start with the one sentence that talk waits on the Owner's pack.accept_upgrade: {d[:240]!r}")
            plain = tools["notes_create"].get("description", "")
            if plain.startswith("NOT AVAILABLE"):
                raise Red(f"the description of notes_create, whose pack runs here, says it is not available: {plain[:200]!r}")
            r = s.call("talk_read_room", args, None)
            if not r.get("isError"):
                raise Red(f"talk_read_room under another declaration was not refused: {json.dumps(r)[:300]}")
            word = word_of(r)
            if word != WORD:
                raise Red(f"talk_read_room under another declaration was refused otherwise than {WORD} (word {word}): {(r.get('content') or [{}])[0].get('text', '')[:300]}")
            sentence = talk["talk_read_room"]["description"].split(". ", 1)[0]
            line = (f"{len(talk)} talk_ tools listed among {len(tools)}, each description first saying \"{sentence}\"; "
                    f"talk_read_room refused by name, {word}")
        else:
            says = [n for n, t in talk.items() if t.get("description", "").startswith("NOT AVAILABLE")]
            if says:
                raise Red(f"after the Owner's accept {', '.join(sorted(says))} still say(s) not available: {talk[says[0]]['description'][:200]!r}")
            out = s.done("talk_read_room", args, None, None)
            turns = [t.get("turn") for t in (out or {}).get("turns", [])]
            if a.turn not in turns:
                raise Red(f"talk_read_room after the Owner's accept answered done without the room's turn {a.turn[:12]}: {json.dumps(out)[:300]}")
            line = f"{len(talk)} talk_ tools listed with no such sentence; talk_read_room answered done with the room's turn"
        print(json.dumps({"ok": True, "line": line}))
        return 0
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e)}))
        return 1
    except Exception as e:  # noqa: BLE001
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
        return 1
    finally:
        s.close()


if __name__ == "__main__":
    sys.exit(main())
