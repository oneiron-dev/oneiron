#!/usr/bin/env python3
"""doc_replace_client.py: the MCP client of tools/m2/doc_replace.sh (row hole-doc-replace). It starts the server command
given after `--` (the program's `--as <key folder> mcp`, on this machine or through ssh), speaks MCP to it as a harness
does, and as the lead:
  --do write (A): tools/list shows memory_edit_document's replace form with its fields; notes.create of a plan of some
      thousand characters; memory.edit_document replaces it whole with a shorter text at the pin read, then with a longer
      one at the pin that answered; then the old forms: a splice that appends, one in the middle, and the whole text
      removed and inserted. After each edit the read at the pin it answered (memory.read_document_at) is the text
      expected byte for byte, and chars and bytes in the edit's and in the read's replies are that text's own.
  --do swap (B): every pin of A read on B (waited for: the path carries the rows) gives its text; then the same two
      replaces, a shorter text and a longer one, made on B and read at their pins.
  --do read (A): every pin of B read on A gives its text.
One JSON object on standard output: {"ok": true, "note", "pins": {name: pin}} or {"ok": false, "why"}. Exit 0 or 1.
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

WORDS = ["受領書", "the receipt", "合計", "a line kept with its confidence", "読み直し", "page", "税込", "ask in the room",
         "under 0.6 read twice", "店名", "the totals line", "日付"]


def text_of(name, chars):
    """A text of `chars` characters, its own for each name, Japanese and English mixed (chars and bytes differ)."""
    out, i = f"[{name}] ", sum(map(ord, name))
    while len(out) < chars:
        out += WORDS[i % len(WORDS)] + ("。" if i % 5 == 4 else ", ")
        i += 7
    return out[:chars]


TEXTS = {"first": text_of("the plan, first", 1100), "shorter": text_of("the plan, shorter", 260), "longer": text_of("the plan, longer", 2400),
         "b-shorter": text_of("the plan on B, shorter", 180), "b-longer": text_of("the plan on B, longer", 1900)}


def splice(text, offset, remove, insert):
    return text[:offset] + insert + text[offset + remove:]


def one_pin(what, answer):
    pin = answer.get("pin") if isinstance(answer, dict) else None
    if not isinstance(pin, str) or not re.fullmatch(r"[0-9a-f]{66}", pin):
        raise Red(f"{what} answered no one pin: {json.dumps(answer, ensure_ascii=False)[:300]}")
    return pin


def lengths_said(what, answer, text):
    want = (len(text), len(text.encode()))
    got = (answer.get("chars"), answer.get("bytes"))
    if got != want:
        raise Red(f"{what} says chars and bytes {got}, not the text's own {want}")


class Lead:
    def __init__(self, s, o):
        self.s, self.place, self.person, self.note = s, json.loads(o.place), o.person, None

    def done(self, tool, args):
        return self.s.done(tool, args, self.place, self.person)

    def read_at(self, pin):
        return self.done("memory_read_document_at", {"document": {"entity": self.note, "fork": None}, "at": pin})

    def check_read(self, what, pin, text):
        seen = self.read_at(pin)
        if not seen or seen.get("text") != text:
            got = (seen or {}).get("text")
            raise Red(f"the read at the pin of {what} is not its text byte for byte: {len(got or '')} characters, not {len(text)}"
                      f"{'' if got is None else ', first difference at ' + str(next((i for i, (x, y) in enumerate(zip(got, text)) if x != y), min(len(got), len(text))))}")
        if seen.get("pin") != pin:
            raise Red(f"the read at the pin of {what} answered the pin {seen.get('pin')}, not {pin}")
        lengths_said(f"memory.read_document_at the pin of {what}", seen, text)

    def edit(self, what, args, text):
        edited = self.done("memory_edit_document", {"entity": self.note, **args, "source": "Observed", "written_from": []})
        pin = one_pin(f"memory.edit_document ({what})", edited)
        lengths_said(f"memory.edit_document ({what})", edited, text)
        self.check_read(what, pin, text)
        return pin


def the_form_is_listed(s):
    tools = {t["name"]: t for t in s.send("tools/list")["result"]["tools"]}
    args = tools["memory_edit_document"]["inputSchema"]["properties"]["args"]
    fields, required = set((args.get("properties") or {}).keys()), set(args.get("required") or [])
    if not {"replace", "at", "offset", "remove", "insert"} <= fields or required & {"replace", "at", "offset", "remove", "insert"}:
        raise Red(f"tools/list does not show memory_edit_document's replace form with its fields: fields {sorted(fields)}, required {sorted(required)}")
    if "replace" not in tools["memory_edit_document"]["description"]:
        raise Red("the description of memory_edit_document does not say what replace does")


def write(lead, o):
    the_form_is_listed(lead.s)
    made = lead.done("notes_create", {"kind": "plan", "title": "The plan, replaced whole", "text": TEXTS["first"], "tags": [], "about": [],
                                      "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                                      "source": "Observed", "written_from": [], "origin": None})
    lead.note = made["note"]
    pins = {"first": one_pin("notes.create", made)}
    lead.check_read("the note as created", pins["first"], TEXTS["first"])
    pins["shorter"] = lead.edit("the replace with a shorter text", {"replace": TEXTS["shorter"], "at": pins["first"]}, TEXTS["shorter"])
    pins["longer"] = lead.edit("the replace with a longer text", {"replace": TEXTS["longer"], "at": pins["shorter"]}, TEXTS["longer"])
    # the old forms: what they gave
    now = TEXTS["longer"]
    for name, (offset, remove, insert) in (("a splice that appends", (len(now), 0, " (kept)")), ("a splice in the middle", (100, 37, "[read twice]")),
                                           ("the whole text removed and inserted", (0, None, TEXTS["longer"]))):
        remove = len(now) if remove is None else remove
        now = splice(now, offset, remove, insert)
        pins[name] = lead.edit(name, {"offset": offset, "remove": remove, "insert": insert}, now)
    pins["old forms"] = pins.pop("the whole text removed and inserted")
    lead.check_read("the longer replace, read again at its pin", pins["longer"], TEXTS["longer"])
    return pins


EXPECT = {"first": TEXTS["first"], "shorter": TEXTS["shorter"], "longer": TEXTS["longer"], "old forms": TEXTS["longer"],
          "b-shorter": TEXTS["b-shorter"], "b-longer": TEXTS["b-longer"]}


def read_all(lead, pins, secs):
    for name, pin in pins.items():
        if name in EXPECT:
            mcp_client.waited(secs, f"the pin of {name} did not read here", lambda: lead.check_read(name, pin, EXPECT[name]) or True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--do", choices=["write", "swap", "read"], required=True)
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--note")
    ap.add_argument("--pins", default="{}")
    ap.add_argument("--secs", type=int, default=120)
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(whole_view(command), o.secs)
    try:
        mcp_client.opened(s, "A" if o.do != "swap" else "B")
        lead = Lead(s, o)
        if o.do == "write":
            pins = write(lead, o)
        else:
            lead.note = o.note
            read_all(lead, json.loads(o.pins), o.secs)
            pins = {}
            if o.do == "swap":
                last = json.loads(o.pins)["old forms"]
                pins["b-shorter"] = lead.edit("the replace on B with a shorter text", {"replace": TEXTS["b-shorter"], "at": last}, TEXTS["b-shorter"])
                pins["b-longer"] = lead.edit("the replace on B with a longer text", {"replace": TEXTS["b-longer"], "at": pins["b-shorter"]}, TEXTS["b-longer"])
        print(json.dumps({"ok": True, "note": lead.note, "pins": pins, "lengths": {k: [len(v), len(v.encode())] for k, v in TEXTS.items()}}))
        return 0
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e)}, ensure_ascii=False))
        return 1
    except Exception as e:  # an answer that is not the shape expected
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}, ensure_ascii=False))
        return 1
    finally:
        s.close()


if __name__ == "__main__":
    sys.exit(main())
