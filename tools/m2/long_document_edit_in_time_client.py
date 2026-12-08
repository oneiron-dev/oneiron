#!/usr/bin/env python3
"""long_document_edit_in_time_client.py: the MCP client of tools/m2/long_document_edit_in_time.sh (row
hole-long-document-edit-returns-in-time). It starts the server command given after `--` (the program's `--as <key folder>
mcp`, as the lead's harness starts it), speaks MCP to it as a harness does, and as the lead:
  the short document, three of them: notes_create of a plan of 2,000 characters (revision 1), then memory_edit_document
      appending 1,900 characters at its end (revision 2);
  the long document: notes_create of a plan of 1,184 characters (revision 1), 28 appends that bring it to 34,000
      characters at revision 29, then the same append of 1,900 characters at its end (revision 30).
Each edit is made at the pin the edit before it answered, as the lead makes it. Around each edit the Owner's door
(--door) is asked `rows_read`: the rows the store read for it. Each edit's seconds are timed from the outside, with the
wall clock (ms since 1970) at its start and its end, so the shell can join the host's own trace (ONEIRON_TURN_TRACE).
The text the last edit answered is read back at its pin once and must be the text written, byte for byte.
One JSON object on standard output: {"ok": true, "edits": [...]} or {"ok": false, "why"}. Exit 0 or 1.
"""
import argparse
import json
import os
import socket
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

mcp_client.NEEDED = ["notes_create", "memory_edit_document", "memory_read_document_at"]

WORDS = ["受領書", "the receipt", "合計", "a line kept with its confidence", "読み直し", "page", "税込", "ask in the room",
         "under 0.6 read twice", "店名", "the totals line", "日付"]
LONG, REVISIONS, APPEND, SHORT, SHORTS = 34000, 29, 1900, 2000, 3


def text_of(name, chars):
    """A text of `chars` characters, its own for each name, Japanese and English mixed."""
    out, i = f"[{name}] ", sum(map(ord, name))
    while len(out) < chars:
        out += WORDS[i % len(WORDS)] + ("。\n" if i % 5 == 4 else ", ")
        i += 7
    return out[:chars]


class Door:
    """The Owner's door, asked only `rows_read`."""
    def __init__(self, path):
        self.path = path

    def rows_read(self):
        if not self.path:
            return None
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as c:
            c.connect(self.path)
            f = c.makefile("rw")
            f.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "rows_read", "params": {}}) + "\n")
            f.flush()
            return json.loads(f.readline())["result"]["rows_read"]


class Lead:
    def __init__(self, s, o, door):
        self.s, self.place, self.person, self.door = s, json.loads(o.place), o.person, door
        self.edits = []

    def done(self, tool, args):
        return self.s.done(tool, args, self.place, self.person)

    def create(self, doc, text):
        made = self.done("notes_create", {"kind": "plan", "title": f"The {doc} plan", "text": text, "tags": [], "about": [],
                                          "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                                          "source": "Observed", "written_from": [], "origin": None})
        return made["note"], made["pin"]

    def append(self, doc, note, pin, now, insert, revision):
        r0 = self.door.rows_read()
        w0, t0 = int(time.time() * 1000), time.monotonic()
        edited = self.done("memory_edit_document", {"entity": note, "offset": len(now), "remove": 0, "insert": insert, "at": pin,
                                                    "source": "Observed", "written_from": []})
        secs = time.monotonic() - t0
        w1 = int(time.time() * 1000)
        r1 = self.door.rows_read()
        text = now + insert
        if edited.get("chars") != len(text):
            raise Red(f"the append of {len(insert)} characters to the {doc} document at revision {revision} says {edited.get('chars')} characters, not {len(text)}")
        if edited.get("stale") is not False:
            raise Red(f"the append to the {doc} document at revision {revision} says stale {edited.get('stale')}, not false: no other seat wrote it")
        self.edits.append({"doc": doc, "revision": revision, "chars_before": len(now), "chars_after": len(text), "inserted": len(insert),
                           "secs": round(secs, 3), "start_ms": w0, "end_ms": w1, "rows_read": None if r0 is None else r1 - r0})
        return edited["pin"], text

    def read_back(self, doc, note, pin, text):
        seen = self.done("memory_read_document_at", {"document": {"entity": note, "fork": None}, "at": pin})
        if not seen or seen.get("text") != text:
            raise Red(f"the {doc} document read at the last edit's pin is not the text written: {len((seen or {}).get('text') or '')} characters, not {len(text)}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--door", default="")
    ap.add_argument("--secs", type=int, default=600)
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(command, o.secs)
    try:
        mcp_client.opened(s, "A")
        lead = Lead(s, o, Door(o.door))
        # the short document, three times: 2,000 characters at revision 1; the append is revision 2
        for k in range(SHORTS):
            text = text_of(f"the short plan {k + 1}", SHORT)
            note, pin = lead.create("short", text)
            pin, text = lead.append("short", note, pin, text, text_of("the appended part, short", APPEND), 2)
            lead.read_back("short", note, pin, text)
        # the long document: 34,000 characters in 29 revisions; the append is revision 30
        part, extra = divmod(LONG, REVISIONS)
        whole = text_of("the long plan", LONG)
        text = whole[:part + extra]
        note, pin = lead.create("long", text)
        for revision in range(2, REVISIONS + 1):
            pin, text = lead.append("long", note, pin, text, whole[len(text):len(text) + part], revision)
        if len(text) != LONG:
            raise Red(f"the long document stood at {len(text)} characters at revision {REVISIONS}, not {LONG}")
        pin, text = lead.append("long", note, pin, text, text_of("the appended part, long", APPEND), REVISIONS + 1)
        lead.read_back("long", note, pin, text)
        print(json.dumps({"ok": True, "edits": lead.edits}))
        return 0
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e), "edits": lead.edits if "lead" in dir() else []}, ensure_ascii=False))
        return 1
    except Exception as e:  # an answer that is not the shape expected
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}, ensure_ascii=False))
        return 1
    finally:
        s.close()


if __name__ == "__main__":
    sys.exit(main())
