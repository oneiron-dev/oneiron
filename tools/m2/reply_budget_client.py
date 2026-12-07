#!/usr/bin/env python3
"""reply_budget_client.py: the MCP client of tools/m2/reply_budget.sh (row hole-reply-budget). It starts the seat's MCP
server from the config the kit printed (tools/m2/attach.sh: command, args and env, in a session with nothing else in
its environment), and the same server with ONEIRON_REPLY_BUDGET=0, one at a time, and speaks MCP to each as a harness:
  1. as printed: tools/list names reply_more with its one field, cursor; the seat writes a note of 200,000 bytes (lines
     with Japanese in them, so a part must end on a character's edge) and one of 500 bytes (notes_create);
  2. budget 0: notes_brief_view of each, the whole reply in one text;
  3. as printed: notes_brief_view of the long note comes as its first part, each part within the budget and its first
     line naming the bytes left (exactly what is still to come) and the cursor; reply_more reads on until 0 bytes are
     left; the parts joined, each without its first line, are budget 0's reply byte for byte, the receipt of each call
     set aside (two calls, two receipts); the short note's reply is budget 0's, unchanged (one text, structuredContent);
     eight more long replies, then the first long reply's cursor is refused cleanly (the error says to call the tool
     again) and the second's still reads on.
One JSON object on standard output: {"ok": true, "line": ...} or {"ok": false, "why": ...}. Exit 0 or 1.
  reply_budget_client.py --config <the printed MCP config line> --place <json> --person <id>
"""
import argparse
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

mcp_client.NEEDED = ["notes_create", "notes_brief_view", "reply_more"]
FIRST = re.compile(r"^\[reply_more: (\d+) bytes left, cursor ([^\s:\]]+)")
NOTE = {"kind": "observation", "title": "", "text": "", "tags": [], "about": [],
        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
        "source": "Observed", "written_from": [], "origin": None}


def text_of(size, seed):
    out, i, n = [], 0, 0
    while n < size:
        out.append(f"{seed} {i}: ページの行、読み続ける {'x' * (i % 11)}\n")
        n += len(out[-1].encode())
        i += 1
    raw = "".join(out).encode()[:size]
    while True:
        try:
            text = raw.decode()
            break
        except UnicodeDecodeError:
            raw = raw[:-1]
    return text + "y" * (size - len(text.encode()))


def server(c, budget=None):
    env = dict(c.get("env") or {})
    if budget is not None:
        env["ONEIRON_REPLY_BUDGET"] = budget
    return Session(["env", "-i", "PATH=/usr/bin:/bin"] + [f"{k}={v}" for k, v in env.items()] + [c["command"]] + c["args"], 60)


def view(s, note, place):
    r = s.call("notes_brief_view", {"note": note}, place)
    if r.get("isError"):
        raise Red(f"notes_brief_view came back as an error: {r['content'][0]['text'][:300]}")
    return r


def without_receipt(text, what):
    """The reply's text with its receipt cut out, byte for byte; None when the receipt is not found as one span."""
    try:
        d = json.loads(text)
    except ValueError as e:
        raise Red(f"{what} is no JSON text: {e}: {text[:200]}")
    if not isinstance(d.get("receipt"), dict):
        raise Red(f"{what} carries no receipt: {text[:300]}")
    cut = json.dumps(d["receipt"], separators=(",", ":"), ensure_ascii=False)
    return (text.replace(cut, "", 1) if text.count(cut) == 1 else None), d


def same_but_receipt(a, b, what):
    ca, da = without_receipt(a, what + " (budget as printed)")
    cb, db = without_receipt(b, what + " (budget 0)")
    if ca is not None and cb is not None:
        if ca != cb:
            n = next((i for i, (x, y) in enumerate(zip(ca, cb)) if x != y), min(len(ca), len(cb)))
            raise Red(f"{what}: the reply as printed and budget 0's differ at byte {n} (receipts set aside): {ca[max(0, n - 60):n + 60]!r} / {cb[max(0, n - 60):n + 60]!r}")
        return "byte for byte"
    da.pop("receipt"), db.pop("receipt")
    if da != db:
        raise Red(f"{what}: the reply as printed and budget 0's differ (receipts set aside)")
    return "as JSON"


def parts_of(s, first, budget):
    """Every part of a long reply from its first: (the joined bodies, the count of parts, the first cursor)."""
    bodies, lines, r = [], [], first
    while True:
        if r.get("isError") and bodies:
            raise Red(f"reply_more came back as an error after {len(bodies)} parts: {r['content'][0]['text'][:300]}")
        if len(r.get("content") or []) != 1 or "structuredContent" in r:
            raise Red(f"part {len(bodies) + 1} is not one text alone: {json.dumps(r)[:300]}")
        text = r["content"][0]["text"]
        if len(text.encode()) > budget:
            raise Red(f"part {len(bodies) + 1} has {len(text.encode())} bytes, over the budget {budget}")
        line, nl, body = text.partition("\n")
        m = FIRST.match(line)
        if not nl or not m:
            raise Red(f"the first line of part {len(bodies) + 1} does not name the bytes left and the cursor: {line[:200]!r}")
        bodies.append(body)
        lines.append((int(m.group(1)), m.group(2)))
        if m.group(2) == "none":
            break
        if len(bodies) > 10000:
            raise Red("more than 10,000 parts: the cursor does not read on")
        a = s.send("tools/call", {"name": "reply_more", "arguments": {"cursor": m.group(2)}})
        if "error" in a:
            raise Red(f"reply_more was answered with a protocol error: {json.dumps(a['error'])[:300]}")
        r = a["result"]
    joined = "".join(bodies)
    total = len(joined.encode())
    seen = 0
    for i, (body, (left, _)) in enumerate(zip(bodies, lines)):
        seen += len(body.encode())
        if left != total - seen:
            raise Red(f"the first line of part {i + 1} says {left} bytes are left, and {total - seen} came after it")
    if lines[-1][0] != 0:
        raise Red("the last part does not say 0 bytes are left")
    return joined, len(bodies), lines[0][1]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", required=True)
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    o = ap.parse_args()
    place = json.loads(o.place)
    c = json.loads(o.config)["mcpServers"]["oneiron"]
    printed = (c.get("env") or {}).get("ONEIRON_REPLY_BUDGET")
    if not printed or not printed.isdigit() or int(printed) == 0:
        print(json.dumps({"ok": False, "why": f"the printed MCP config sets no reply budget (ONEIRON_REPLY_BUDGET in its env): {json.dumps(c)[:300]}"}))
        return 1
    budget = int(printed)
    long_text, short_text = text_of(200_000, "long"), text_of(500, "short")
    s = None
    try:
        # 1. as printed: the list, and the two notes written
        s = server(c)
        got = mcp_client.opened(s, "A")
        listed = s.send("tools/list")["result"]["tools"]
        more = next(t for t in listed if t["name"] == "reply_more")
        schema = more.get("inputSchema") or {}
        if list((schema.get("properties") or {}).keys()) != ["cursor"] or schema.get("required") != ["cursor"]:
            raise Red(f"tools/list names reply_more without its one field cursor: {json.dumps(more)[:300]}")
        notes = {}
        for name, text in (("long", long_text), ("short", short_text)):
            notes[name] = s.done("notes_create", {**NOTE, "title": f"The {name} note", "text": text}, place, o.person)["note"]
        s.close()
        # 2. budget 0: the whole replies
        s = server(c, "0")
        mcp_client.opened(s, "A (budget 0)")
        whole = {name: view(s, note, place) for name, note in notes.items()}
        for name, r in whole.items():
            if "structuredContent" not in r or FIRST.match(r["content"][0]["text"]):
                raise Red(f"with budget 0 the {name} note's reply is paged: {json.dumps(r)[:300]}")
        if json.loads(whole["long"]["content"][0]["text"])["output"]["text"] != long_text:
            raise Red("with budget 0 the long note's reply does not hold its 200,000 bytes")
        s.close()
        # 3. as printed: the long reply in parts, the short one unchanged, the cursors bounded
        s = server(c)
        mcp_client.opened(s, "A")
        joined, count, first_cursor = parts_of(s, view(s, notes["long"], place), budget)
        how = same_but_receipt(joined, whole["long"]["content"][0]["text"], "the long note's reply joined")
        if json.loads(joined)["output"]["text"] != long_text:
            raise Red("the long note's reply joined does not hold the note's 200,000 bytes")
        short = view(s, notes["short"], place)
        if set(short) != set(whole["short"]) or "structuredContent" not in short or len(short["content"]) != 1:
            raise Red(f"the short note's reply is not budget 0's shape: {json.dumps(short)[:300]}")
        short_how = same_but_receipt(short["content"][0]["text"], whole["short"]["content"][0]["text"], "the short note's reply")
        if json.loads(short["content"][0]["text"]) != short["structuredContent"]:
            raise Red("the short note's text and structuredContent differ")
        firsts = [view(s, notes["long"], place) for _ in range(8)]
        cursors = [FIRST.match(r["content"][0]["text"]).group(2) for r in firsts]
        gone = s.send("tools/call", {"name": "reply_more", "arguments": {"cursor": first_cursor}})
        if "error" in gone or not gone["result"].get("isError") or not re.search(r"call the tool again", gone["result"]["content"][0]["text"], re.I):
            raise Red(f"the cursor {first_cursor} of the ninth-newest long reply is not refused cleanly with the word to call the tool again: {json.dumps(gone)[:300]}")
        held = s.send("tools/call", {"name": "reply_more", "arguments": {"cursor": cursors[0]}})
        if "error" in held or held["result"].get("isError") or not FIRST.match(held["result"]["content"][0]["text"]):
            raise Red(f"the cursor {cursors[0]} of the eighth-newest long reply does not read on: {json.dumps(held)[:300]}")
        line = (f"budget {budget} as the kit prints it: the 200,000-byte note's reply came in {count} parts, each within the budget and its first line naming "
                f"the bytes left and the cursor; joined they are budget 0's reply ({len(joined.encode())} bytes) {how}, receipts set aside; the 500-byte note's reply "
                f"is budget 0's {short_how}, unchanged; after eight more long replies the first cursor is refused ('{gone['result']['content'][0]['text'][:80]}...') "
                f"and the eighth-newest reads on; tools: {got['tools']}")
        print(json.dumps({"ok": True, "line": line}))
        return 0
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e)}))
        return 1
    except Exception as e:
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
        return 1
    finally:
        if s:
            s.close()


if __name__ == "__main__":
    sys.exit(main())
