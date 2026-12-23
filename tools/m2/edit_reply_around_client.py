#!/usr/bin/env python3
"""edit_reply_around_client.py: the MCP client of tools/m2/edit_reply_around.sh (row hole-edit-reply-around). It starts
the server command given after `--` (the program's `--as <key folder> mcp`, on this machine or through ssh), speaks MCP
to it as a harness does, and as the lead:
  --do write (A): tools/list's description of memory_edit_document says a seat need not read the document back;
      notes.create of a plan of 6,000 characters, Japanese and English mixed; a splice in the middle on the head: its
      reply's around is the head's text there (200 characters each side, at the place the splice went, no character
      split), base is the pin it was made on and stale is false.
  --do stale (A, after another seat's edit at the front): a splice on the older read (the middle splice's pin): stale is
      true, base names that pin, both texts stand at the head and around is the head's text there; then a splice on
      the head (stale false) and a whole replace on the head (around: its first and last 200, stale false).
  --do onb (B): the last pin of A read on B (waited for); a splice on B's head and a whole replace there, each with
      around the head's text and stale false.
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
# The marks of the edits: 【 and 】 stand in no text of WORDS, so an edit's span is its own text and no other.
OWNER_MARK = "【Owner: the first line, written by another seat】"


def text_of(name, chars):
    """A text of `chars` characters, its own for each name, Japanese and English mixed (chars and bytes differ)."""
    out, i = f"[{name}] ", sum(map(ord, name))
    while len(out) < chars:
        out += WORDS[i % len(WORDS)] + ("。" if i % 5 == 4 else ", ")
        i += 7
    return out[:chars]


def one_pin(what, answer):
    pin = answer.get("pin") if isinstance(answer, dict) else None
    if not isinstance(pin, str) or not re.fullmatch(r"[0-9a-f]{66}", pin):
        raise Red(f"{what} answered no one pin: {json.dumps(answer, ensure_ascii=False)[:300]}")
    return pin


class Lead:
    def __init__(self, s, o):
        self.s, self.place, self.person, self.note = s, json.loads(o.place), o.person, o.note

    def done(self, tool, args):
        return self.s.done(tool, args, self.place, self.person)

    def read_at(self, pin):
        seen = self.done("memory_read_document_at", {"document": {"entity": self.note, "fork": None}, "at": pin})
        if not seen or not isinstance(seen.get("text"), str):
            raise Red(f"the read at the pin {pin} gave no text: {json.dumps(seen, ensure_ascii=False)[:300]}")
        return seen["text"]

    def edit(self, what, args, stale, base, insert=None, whole=None):
        """One edit; its reply's around, base and stale checked against the head read at the pin it answered."""
        r = self.done("memory_edit_document", {"entity": self.note, **args, "source": "Observed", "written_from": []})
        pin = one_pin(f"memory.edit_document ({what})", r)
        head = self.read_at(pin)
        if (r.get("chars"), r.get("bytes")) != (len(head), len(head.encode())):
            raise Red(f"{what}: chars and bytes {(r.get('chars'), r.get('bytes'))} are not the head's {(len(head), len(head.encode()))}")
        if r.get("stale") is not stale:
            raise Red(f"{what}: stale is {json.dumps(r.get('stale'))}, not {json.dumps(stale)}")
        if r.get("base") != base:
            raise Red(f"{what}: base is {r.get('base')}, not the pin it was made on {base}")
        a = r.get("around")
        if not isinstance(a, dict) or not all(isinstance(a.get(k), int) for k in ("from", "to")) or not all(isinstance(a.get(k), str) for k in ("before", "after")):
            raise Red(f"{what}: the reply gives no around with from, to, before and after: {json.dumps(r, ensure_ascii=False)[:300]}")
        f, t = a["from"], a["to"]
        if whole is not None:
            if head != whole:
                raise Red(f"{what}: the head at the replace's pin is not its text")
            want = (0, len(head), head[:200], head[-200:])
            if (f, t, a["before"], a["after"]) != want:
                raise Red(f"{what}: around is not the replace's first and last 200: from {f}, to {t}, before {len(a['before'])} and after {len(a['after'])} characters")
            return pin, head
        if not 0 <= f <= t <= len(head) or head[f:t] != insert:
            raise Red(f"{what}: around's span {f}..{t} is {head[f:t][:80]!r} at the head, not the text inserted {insert!r}")
        want_before, want_after = head[max(0, f - 200):f], head[t:t + 200]
        if a["before"] != want_before or a["after"] != want_after:
            raise Red(f"{what}: around is not the head's text there: before {len(a['before'])} characters (head: {len(want_before)}), after {len(a['after'])} (head: {len(want_after)})")
        # No character is split: the three parts, as bytes of UTF-8, are the head's bytes there.
        start = len(head[:max(0, f - 200)].encode())
        if (a["before"] + insert + a["after"]).encode() != head.encode()[start:start + len((a["before"] + insert + a["after"]).encode())]:
            raise Red(f"{what}: around's bytes are not the head's bytes there")
        return pin, head


def described(s):
    tools = {t["name"]: t for t in s.send("tools/list")["result"]["tools"]}
    said = tools["memory_edit_document"]["description"]
    for word in ("around", "stale", "need not read the whole document back"):
        if word not in said:
            raise Red(f"the description of memory_edit_document does not say {word!r}")


def write(lead):
    described(lead.s)
    first = text_of("the plan, 6000", 6000)
    if len(first.encode()) <= len(first) + 1000:
        raise Red("the plan is not multi-byte enough")
    made = lead.done("notes_create", {"kind": "plan", "title": "The plan, edited in the middle", "text": first, "tags": [], "about": [],
                                      "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                                      "source": "Observed", "written_from": [], "origin": None})
    lead.note = made["note"]
    p0 = one_pin("notes.create", made)
    insert = "【A: the middle, read twice】"
    p1, head = lead.edit("a splice in the middle on the head", {"offset": 3000, "remove": 20, "insert": insert, "at": p0}, False, p0, insert=insert)
    if head.index(insert) != 3000 or head != first[:3000] + insert + first[3020:]:
        raise Red("the middle splice did not go where it was sent")
    return {"first": p0, "middle": p1}


def stale(lead, pins):
    insert = "【A: written on the older read】"
    p2, head = lead.edit("a splice on the older read, after another seat's edit", {"offset": 5000, "remove": 0, "insert": insert, "at": pins["middle"]}, True, pins["middle"], insert=insert)
    for mark in (OWNER_MARK, "【A: the middle, read twice】", insert):
        if mark not in head:
            raise Red(f"after the edit on the older read the head lacks {mark!r}: both texts do not stand")
    if not head.startswith(OWNER_MARK):
        raise Red("the other seat's edit no longer stands at the front of the head")
    insert = "【A: on the head】"
    p3, _ = lead.edit("a splice on the head", {"offset": 100, "remove": 0, "insert": insert, "at": p2}, False, p2, insert=insert)
    whole = text_of("the plan, replaced whole on A", 3000)
    p4, _ = lead.edit("a whole replace on the head", {"replace": whole, "at": p3}, False, p3, whole=whole)
    return {"older read": p2, "head": p3, "replace": p4}


def onb(lead, pins, secs):
    last = pins["replace"]
    mcp_client.waited(secs, "the last pin of A did not read on B", lambda: lead.read_at(last))
    insert = "【B: a splice on B's head】"
    p5, _ = lead.edit("a splice on B's head", {"offset": 1500, "remove": 7, "insert": insert, "at": last}, False, last, insert=insert)
    whole = text_of("the plan, replaced whole on B", 2500)
    p6, _ = lead.edit("a whole replace on B's head", {"replace": whole, "at": p5}, False, p5, whole=whole)
    return {"b-splice": p5, "b-replace": p6}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--do", choices=["write", "stale", "onb"], required=True)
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
        mcp_client.opened(s, "B" if o.do == "onb" else "A")
        lead = Lead(s, o)
        if o.do == "write":
            pins = write(lead)
        elif o.do == "stale":
            pins = stale(lead, json.loads(o.pins))
        else:
            pins = onb(lead, json.loads(o.pins), o.secs)
        print(json.dumps({"ok": True, "note": lead.note, "pins": pins}))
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
