#!/usr/bin/env python3
"""pin_client.py: the MCP client of tools/m2/note_pin.sh. It starts the server command given after `--` (the program's
`--as <key folder> mcp`), speaks MCP to it as mcp_client.py does, and as the lead: notes.create of a plan, which must
answer one pin; memory.edit_document of the whole text, which must answer another; memory.read_document_at with the
first pin as `at`, which must give the first text and that same pin; and at no version, which must give the revised
text and the second pin. One JSON object on standard output: {"ok": true, "note", "first_pin", "second_pin"} or
{"ok": false, "why": the first answer that was not the expected one}. Exit 0 or 1.
"""
import argparse
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session, whole_view  # noqa: E402

mcp_client.NEEDED = ["notes_create", "memory_edit_document", "memory_read_document_at"]


def one_pin(what, answer):
    pin = answer.get("pin") if isinstance(answer, dict) else None
    if not isinstance(pin, str) or not re.fullmatch(r"[0-9a-f]{66}", pin):
        raise Red(f"{what} answered no one pin: {json.dumps(answer)[:300]}")
    return pin


def turn(s, o):
    place = json.loads(o.place)

    def done(tool, args):
        return s.done(tool, args, place, o.person)
    made = done("notes_create", {"kind": "plan", "title": "The plan, by MCP", "text": o.first_text, "tags": [], "about": [],
                                 "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                                 "source": "Observed", "written_from": [], "origin": None})
    note, first = made["note"], one_pin("notes.create", made)
    edited = done("memory_edit_document", {"entity": note, "offset": 0, "remove": len(o.first_text), "insert": o.plan_text, "source": "Observed", "written_from": []})
    second = one_pin("memory.edit_document", edited)
    if second == first:
        raise Red(f"memory.edit_document answered the pin of the first text, {first}")
    document = {"entity": note, "fork": None}
    at_first = done("memory_read_document_at", {"document": document, "at": first})
    if not at_first or at_first.get("text") != o.first_text or at_first.get("pin") != first:
        raise Red(f"memory.read_document_at the first pin {first} did not give the first text and that same pin: {json.dumps(at_first)[:300]}")
    now = done("memory_read_document_at", {"document": document, "at": None})
    if not now or now.get("text") != o.plan_text or now.get("pin") != second:
        raise Red(f"memory.read_document_at no version did not give the revised text and the pin {second} of the revision: {json.dumps(now)[:300]}")
    return {"note": note, "first_pin": first, "second_pin": second}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--first-text", required=True)
    ap.add_argument("--plan-text", required=True)
    ap.add_argument("--secs", type=int, default=90)
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(whole_view(command), o.secs)
    try:
        mcp_client.opened(s, "A")
        print(json.dumps({"ok": True, **turn(s, o)}))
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
