#!/usr/bin/env python3
"""doc_read_inline_client.py: the MCP client of tools/m2/doc_read_inline.sh (row hole-doc-read-inline). It starts the
server command given after `--` (the program's `--as <key folder> mcp`, as the lead's harness starts it: no reply budget
set, so the server's default), speaks MCP to it as a harness does, and as the lead. Every answer's line is measured as
it comes on the wire (bytes, its text escaped and its structured copy counted), and a reply in parts is read on with
reply_more, as a harness reads it.
  --do write (A): THE CAUSE, measured first with the server's budget off (--measure, the same server with
      ONEIRON_REPLY_BUDGET=0): plans of 8,251 and 9,296 characters (the lead's two lengths) read whole: the bytes of the
      reply's text (what the old budget counted, against its 12000), of its structured copy, and of the whole line. Then
      with the default config: a document of 12,000 characters with multi-byte text written; read whole: no answer's
      line is over 8000 bytes and the parts joined are the whole; slices of 3,000 by offset, read on by next_offset,
      joined are the whole; tail 500 is its last 500 characters; the document is edited, and a slice at the older pin
      reads that revision, at the head the new one.
  --do read (B): the same reads from B, waited for until the rows are there.
One JSON object on standard output: {"ok": true, ...} or {"ok": false, "why"}. Exit 0 or 1.
"""
import argparse
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

mcp_client.NEEDED = ["notes_create", "memory_edit_document", "memory_read_document_at", "reply_more"]
BUDGET = 8000
PAGED = re.compile(r"^\[reply_more: (\d+) bytes left, cursor ([^\s:\]]+)")
WORDS = ["受領書の読み直し", "the receipt is read twice", "合計金額", "a line kept with its confidence", "読み直し", "page", "税込",
         "ask in the room", "under 0.6 read twice", "店名と日付", "the totals line", "日付", "「領収書」", "\"quoted\""]


def text_of(name, chars):
    """A text of `chars` characters, its own for each name: Japanese and English mixed, with lines and quotes."""
    out, i = [f"[{name}]\n"], sum(map(ord, name))
    n = len(out[0])
    while n < chars:
        w = WORDS[i % len(WORDS)] + ("。\n" if i % 6 == 5 else ", ")
        out.append(w)
        n += len(w)
        i += 7
    return "".join(out)[:chars]


class Wire(Session):
    """A session that keeps the bytes of each answer's line as it came."""

    def __init__(self, command, secs):
        super().__init__(command, secs)
        self.widest = 0
        self.lines = 0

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
        self.last = len(line.rstrip("\n").encode())
        answer = json.loads(line)
        if answer.get("id") != msg["id"]:
            raise Red(f"the answer to {method} carries the id {answer.get('id')}, not {msg['id']}")
        return answer


class Lead:
    def __init__(self, s, place, person, budget):
        self.s, self.place, self.person, self.budget = s, place, person, budget
        self.parts = 0

    def reply(self, tool, args):
        """The tool's answer as the harness reads it: each line within the budget, the parts joined; its output."""
        a = self.s.send("tools/call", {"name": tool, "arguments": {"args": args, "place": self.place}})
        if "error" in a:
            raise Red(f"tools/call {tool} was answered with a protocol error: {json.dumps(a['error'])[:300]}")
        bodies = []
        while True:
            if self.budget and self.s.last > self.budget:
                raise Red(f"an answer of {tool} came as a line of {self.s.last} bytes, over the budget of {self.budget}")
            self.s.widest = max(self.s.widest, self.s.last)
            self.s.lines += 1
            r = a["result"]
            if r.get("isError"):
                raise Red(f"tools/call {tool} came back as an error: {r['content'][0]['text'][:300]}")
            text = r["content"][0]["text"]
            m = PAGED.match(text)
            if not m:
                if bodies:
                    raise Red(f"a part of {tool}'s reply has no first line naming the bytes left: {text[:200]!r}")
                s = r.get("structuredContent") or json.loads(text)
                break
            bodies.append(text.split("\n", 1)[1])
            self.parts += 1
            if m.group(2) == "none":
                s = json.loads("".join(bodies))
                break
            a = self.s.send("tools/call", {"name": "reply_more", "arguments": {"cursor": m.group(2)}})
            if "error" in a:
                raise Red(f"reply_more was answered with a protocol error: {json.dumps(a['error'])[:300]}")
        actor = (s.get("receipt") or {}).get("actor") or {}
        if self.person and actor.get("id") != self.person:
            raise Red(f"tools/call {tool} was answered as {json.dumps(actor)}, not the person {self.person}")
        if s.get("answer") != "done":
            raise Red(f"tools/call {tool} answered {s.get('answer')}, not done: {json.dumps(s)[:300]}")
        return s["output"]

    def write(self, title, text):
        made = self.reply("notes_create", {"kind": "plan", "title": title, "text": text, "tags": [], "about": [],
                                           "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                                           "source": "Observed", "written_from": [], "origin": None})
        return made["note"], made["pin"]

    def read(self, note, at, **slice_):
        seen = self.reply("memory_read_document_at", {"document": {"entity": note, "fork": None}, "at": at, **slice_})
        if not isinstance(seen, dict) or "text" not in seen:
            raise Red(f"memory_read_document_at of {note[:12]} gave no text: {json.dumps(seen, ensure_ascii=False)[:300]}")
        return seen


PLAN_WORDS = ["Rev 9: read each receipt twice under 0.6 confidence", "JO-129 held-out test on the business documents",
              "keep the totals line with its confidence", "ask the Owner in the room when a page is unclear", "領収書",
              "the queue on the GPU host: 71 of 75 jobs ahead", "\"decision\": keep the v1 fast model as the baseline"]


def plan_like(name, chars):
    """A plan as the lead writes one: English lines, a few Japanese words, quotes and line ends."""
    out, i, n = [f"# {name}\n"], 0, 0
    n = len(out[0])
    while n < chars:
        w = f"- {PLAN_WORDS[i % len(PLAN_WORDS)]} ({i}).\n"
        out.append(w)
        n += len(w)
        i += 3
    return "".join(out)[:chars]


def measure(s, place, person):
    """The cause, with the budget off: what the harness receives for a whole read of plans of the lead's two lengths."""
    lead = Lead(s, place, person, 0)
    out = {}
    for chars in (8251, 9296):
        text = plan_like(f"the lead's plan of {chars}", chars)
        note, pin = lead.write(f"a plan of {chars} characters", text)
        a = s.send("tools/call", {"name": "memory_read_document_at", "arguments": {"args": {"document": {"entity": note, "fork": None}, "at": pin}, "place": place}})
        r = a["result"]
        content = sum(len(c.get("text", "").encode()) for c in r["content"])
        structured = len(json.dumps(r.get("structuredContent"), ensure_ascii=False, separators=(",", ":")).encode()) if "structuredContent" in r else 0
        out[chars] = {"text bytes": len(text.encode()), "content": content, "structured": structured, "line": s.last, "old cut": content > 12000}
    return out


def check_doc(lead, note, pin, doc, what):
    """The reads of the check at `pin`: whole, slices of 3000, tail 500."""
    whole = lead.read(note, pin)
    if whole["text"] != doc:
        raise Red(f"{what}: the whole read, its parts joined, is not the document: {len(whole['text'])} characters, not {len(doc)}")
    if (whole.get("chars"), whole.get("bytes"), whole.get("offset"), whole.get("next_offset")) != (len(doc), len(doc.encode()), 0, None):
        raise Red(f"{what}: the whole read says chars {whole.get('chars')}, bytes {whole.get('bytes')}, offset {whole.get('offset')}, next_offset {whole.get('next_offset')}")
    joined, at, slices = "", 0, 0
    while at is not None:
        part = lead.read(note, pin, offset=at, count=3000)
        if part.get("offset") != at or part.get("chars") != len(doc) or part.get("bytes") != len(doc.encode()):
            raise Red(f"{what}: the slice at {at} says offset {part.get('offset')}, chars {part.get('chars')}, bytes {part.get('bytes')}")
        if len(part["text"]) != min(3000, len(doc) - at):
            raise Red(f"{what}: the slice at {at} holds {len(part['text'])} characters, not {min(3000, len(doc) - at)}")
        joined += part["text"]
        at = part.get("next_offset")
        slices += 1
        if slices > 100:
            raise Red(f"{what}: next_offset does not come to an end")
    if joined != doc:
        raise Red(f"{what}: the slices of 3000 joined are not the document: {len(joined)} characters, not {len(doc)}")
    tail = lead.read(note, pin, tail=500)
    if tail["text"] != doc[-500:] or tail.get("offset") != len(doc) - 500 or tail.get("next_offset") is not None:
        raise Red(f"{what}: tail 500 is not the last 500 characters ({len(tail['text'])} characters at offset {tail.get('offset')})")
    return slices


DOC = text_of("the document of the check", 12000)
EDITED = "an edit after the first revision. " + DOC


def write_side(lead, o):
    if len(DOC.encode()) <= len(DOC):
        raise Red("the document has no multi-byte text")
    note, pin = lead.write("a long document read inline", DOC)
    slices = check_doc(lead, note, pin, DOC, "on A at the first pin")
    edited = lead.reply("memory_edit_document", {"entity": note, "offset": 0, "remove": 0, "insert": EDITED[:len(EDITED) - len(DOC)], "at": pin, "source": "Observed", "written_from": []})
    new_pin = edited["pin"]
    older = lead.read(note, pin, offset=6000, count=3000)
    if older["text"] != DOC[6000:9000]:
        raise Red("on A a slice at the older pin does not read that revision")
    head = lead.read(note, None, offset=0, count=3000)
    if head["text"] != EDITED[:3000] or head.get("chars") != len(EDITED):
        raise Red("on A a slice at the head does not read the edited text")
    return {"note": note, "pin": pin, "new_pin": new_pin, "slices": slices}


def read_side(lead, o):
    def there():
        seen = lead.read(o.note, o.new_pin, count=10)
        return True if seen["text"] == EDITED[:10] else None
    mcp_client.waited(o.secs, "the edited document did not read on B", there)
    slices = check_doc(lead, o.note, o.pin, DOC, "on B at the first pin")
    head = lead.read(o.note, o.new_pin, tail=500)
    if head["text"] != EDITED[-500:]:
        raise Red("on B tail 500 at the edit's pin is not its last 500 characters")
    older = lead.read(o.note, o.pin, offset=6000, count=3000)
    if older["text"] != DOC[6000:9000]:
        raise Red("on B a slice at the older pin does not read that revision")
    return {"slices": slices}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--do", choices=["write", "read"], required=True)
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--note")
    ap.add_argument("--pin")
    ap.add_argument("--new-pin")
    ap.add_argument("--secs", type=int, default=120)
    ap.add_argument("--measure", action="store_true", help="budget off: measure the cause, then end")
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Wire(command, o.secs)
    try:
        info = mcp_client.opened(s, "A" if o.do == "write" else "B")
        place = json.loads(o.place)
        if o.measure:
            m = measure(s, place, o.person)
            said = "; ".join(f"{c} characters ({v['text bytes']} bytes): the reply's text {v['content']} bytes (what the old budget counted, "
                             f"against 12000: {'cut' if v['old cut'] else 'not cut'}), its structured copy {v['structured']}, the whole line {v['line']}" for c, v in m.items())
            print(json.dumps({"ok": True, "measured": m, "said": said}))
            return 0
        lead = Lead(s, place, o.person, BUDGET)
        got = write_side(lead, o) if o.do == "write" else read_side(lead, o)
        got.update({"ok": True, "widest": s.widest, "lines": s.lines, "parts": lead.parts, "server": info.get("server"),
                    "doc": [len(DOC), len(DOC.encode())]})
        print(json.dumps(got))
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
