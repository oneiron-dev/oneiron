#!/usr/bin/env python3
"""list_by_edit_client.py: the MCP client of tools/m2/list_by_edit.sh (row hole-list-by-edit). It starts the server command
given after `--` (the program's `--as <key folder> mcp`, on this machine or through ssh), speaks MCP to it as a harness
does, and as the lead:
  --do write (A): tools/list shows notes_list's field `order` with its word `edited`; 20 notes of mixed kinds (a plan
      first, then decisions, results and observations), and then the FIRST note, the plan, is edited in place
      (memory.edit_document, the whole text replaced at the pin notes.create answered); then the read below.
  --do read (A, B): notes_list with count 15, no kind and order edited (waited for, on B, until the edit is here): 15
      items, the plan as item 1 with edited later than written, its version and its pin those of the edit, every item
      newest version first and none edited before it was written. What notes_list with no order gives is said beside
      it (where the plan stands there), not judged.
One JSON object on standard output: {"ok": true, "plan", "edited", "written", "pin", "default_at", ...} or {"ok": false,
"why"}. Exit 0 or 1.
"""
import argparse
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session, whole_view  # noqa: E402

mcp_client.NEEDED = ["notes_create", "notes_list", "memory_edit_document"]

KINDS = ["decision", "result", "observation"]
PLAN_FIRST = "Plan rev 1: read the order, sort the receipts, then train the small head."
PLAN_NOW = "Plan rev 2: the kanji head trains first; the furigana head waits for the second read."


def note_args(kind, title, text):
    return {"kind": kind, "title": title, "text": text, "tags": [], "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            "source": "Observed", "written_from": [], "origin": None}


class Lead:
    def __init__(self, s, o):
        self.s, self.place, self.person = s, json.loads(o.place), o.person

    def done(self, tool, args):
        return self.s.done(tool, args, self.place, self.person)

    def listed(self, order):
        args = {"kind": None, "tag": None, "about": None, "count": 15}
        if order:
            args["order"] = order
        return self.done("notes_list", args)


def the_order_is_listed(s):
    tools = {t["name"]: t for t in s.send("tools/list")["result"]["tools"]}
    args = tools["notes_list"]["inputSchema"]["properties"]["args"]
    fields, required = (args.get("properties") or {}), set(args.get("required") or [])
    if "order" not in fields or "order" in required or "edited" not in json.dumps(fields["order"]):
        raise Red(f"tools/list does not show notes_list's field order (not required) with its word edited: {json.dumps(args)[:400]}")


def write(lead):
    the_order_is_listed(lead.s)
    made = lead.done("notes_create", note_args("plan", "The living plan", PLAN_FIRST))
    plan, pin = made["note"], made.get("pin")
    for i in range(1, 20):
        kind = KINDS[i % len(KINDS)]
        lead.done("notes_create", note_args(kind, f"{kind.capitalize()} {i} of the receipts", f"the {kind} number {i}: page {i} read and kept"))
    time.sleep(0.05)
    edited = lead.done("memory_edit_document", {"entity": plan, "replace": PLAN_NOW, "at": pin, "source": "Observed", "written_from": []})
    if not edited.get("pin"):
        raise Red(f"memory.edit_document of the plan answered no pin: {json.dumps(edited)[:300]}")
    return plan, edited["pin"]


def judged(lead, plan, pin, side):
    items = lead.listed("edited")
    if len(items) != 15:
        raise Red(f"notes_list with count 15 and order edited on {side} gives {len(items)} items, not 15")
    first = items[0]
    if first.get("note") != plan:
        raise Red(f"item 1 of notes_list with count 15, no kind and order edited on {side} is {first.get('note')} ({first.get('kind')}), not the plan {plan} edited last")
    if not isinstance(first.get("edited"), int) or not isinstance(first.get("written"), int) or not first["edited"] > first["written"]:
        raise Red(f"the plan listed on {side} does not say it was edited after it was written: written {first.get('written')}, edited {first.get('edited')}")
    if first.get("pin") != pin or (first.get("version") or {}).get("heads") != [pin]:
        raise Red(f"the plan listed on {side} names the version {json.dumps(first.get('version'))} and the pin {first.get('pin')}, not the edit's pin {pin}")
    times = [n.get("edited") for n in items]
    if times != sorted(times, reverse=True) or any(n.get("edited", 0) < n.get("written", 0) for n in items):
        raise Red(f"notes_list with order edited on {side} is not the newest version first, or names an edit before a write: {json.dumps(times)}")
    plain = lead.listed(None)
    at = next((f"item {i + 1}" for i, n in enumerate(plain) if n.get("note") == plan), f"none of the {len(plain)} items")
    return {"plan": plan, "written": first["written"], "edited": first["edited"], "pin": pin, "default_at": at, "kinds": sorted({n["kind"] for n in items})}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--do", choices=["write", "read"], required=True)
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--plan")
    ap.add_argument("--pin")
    ap.add_argument("--secs", type=int, default=120)
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(whole_view(command), o.secs)
    side = "A" if o.do == "write" else "B"
    try:
        mcp_client.opened(s, side)
        lead = Lead(s, o)
        if o.do == "write":
            plan, pin = write(lead)
            got = judged(lead, plan, pin, side)
        else:
            got = mcp_client.waited(o.secs, f"notes_list on {side} did not give the plan edited last first", lambda: judged(lead, o.plan, o.pin, side))
        print(json.dumps({"ok": True, **got}))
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
