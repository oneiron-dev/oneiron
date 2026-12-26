#!/usr/bin/env python3
"""memory_client.py: the MCP client of M2's step 5, "plan, decisions and results through MCP". It starts the server command
given after `--` (the program's `--as <key folder> mcp`, on this machine or through ssh), speaks MCP to it as mcp_client.py
does, and holds nothing but the company's place and the texts to look for: every id and every pin it uses, it reads from
the vault. One JSON object on standard output: {"ok": true, ...} or {"ok": false, "why": the first answer that was not
the expected one}. Exit 0 or 1.
  --do write   the lead's first turn: notes.create of the plan (kind plan); the plan's version read (memory.read_document_at);
               notes.create of one decision (kind decision, about the plan; its last line keeps the pin of the plan as it
               stood) and of one result (kind result); the plan revised in place (memory.edit_document); then --do read.
  --do read    the lead's next turn, from the vault alone: notes.list by kind (one plan, the decisions, the results) and of
               all kinds, the newest first; notes.brief.view of each; the plan reads the revised text; the pin kept in
               the decision about the plan reads the first version (memory.read_document_at). --results <n> waits for n
               results (the path carries a note of the other machine).
  --do result  notes.create of one more result.
Every done call's receipt names the person (--person) as its actor.
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session, waited, whole_view  # noqa: E402

mcp_client.NEEDED = ["notes_create", "notes_brief_view", "notes_list", "memory_edit_document", "memory_read_document_at"]
KINDS = ["plan", "decision", "result"]
PIN = "the plan as it stood: "


def note_args(kind, title, text, about):
    return {"kind": kind, "title": title, "text": text, "tags": [], "about": about,
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            # an agent's note is what it observed: "only a human states" (ARCH-0040)
            "source": "Observed", "written_from": [], "origin": None}


class Lead:
    def __init__(self, s, o):
        self.s, self.place, self.person = s, json.loads(o.place), o.person

    def done(self, tool, args):
        return self.s.done(tool, args, self.place, self.person)

    def create(self, kind, title, text, about=()):
        return self.done("notes_create", note_args(kind, title, text, list(about)))["note"]

    def at(self, note, version):
        seen = self.done("memory_read_document_at", {"document": {"entity": note, "fork": None}, "at": version})
        if not seen:
            raise Red(f"memory.read_document_at gives no document for the note {note} at {json.dumps(version)}")
        return seen

    def listed(self, kind):
        return self.done("notes_list", {"kind": kind, "tag": None, "about": None, "count": None})


def write(lead, o):
    plan = lead.create("plan", o.plan_title, o.first_text)
    first = lead.at(plan, None)
    if first["text"] != o.first_text:
        raise Red(f"the plan just written reads {json.dumps(first)[:300]}")
    decision = lead.create("decision", "Decision: a second read under 0.6", o.decision_text + "\n" + PIN + json.dumps(first["version"]), [plan])
    result = lead.create("result", "Result: the first forty receipts", o.result_text)
    lead.done("memory_edit_document", {"entity": plan, "offset": 0, "remove": len(o.first_text), "insert": o.plan_text, "source": "Observed", "written_from": []})
    return {"wrote": {"plan": plan, "decision": decision, "result": result}}


def read(lead, o):
    def once():
        by_kind = {k: lead.listed(k) for k in KINDS}
        everything = lead.listed(None)
        for k in KINDS:
            wrong = [n for n in by_kind[k] if n["kind"] != k]
            if wrong:
                raise Red(f"notes.list of the kind {k} gives a note of another kind: {json.dumps(wrong[0])[:300]}")
        if len(by_kind["plan"]) != 1 or not by_kind["decision"] or len(by_kind["result"]) < o.results:
            return None
        return by_kind, everything
    by_kind, everything = waited(o.secs, f"notes.list by kind does not give one plan, a decision and {o.results} result(s) in the company's place", once)
    ids = {k: [n["note"] for n in by_kind[k]] for k in KINDS}
    of_kinds = [n for n in everything if n["kind"] in KINDS]
    if sorted(n["note"] for n in of_kinds) != sorted(sum(ids.values(), [])):
        raise Red(f"notes.list of all kinds does not give the notes the lists by kind give: {json.dumps([n['note'] for n in everything])[:300]}")
    for lst in list(by_kind.values()) + [everything]:
        times = [n["written"] for n in lst]
        if times != sorted(times, reverse=True):
            raise Red(f"notes.list is not the newest first: {json.dumps(times)[:300]}")
    wrong = [n for n in of_kinds if n["writer"] != lead.person]
    if wrong:
        raise Red(f"a note of the company's place names another writer than the lead: {json.dumps(wrong[0])[:300]}")
    plan = ids["plan"][0]
    texts = {}

    def views():
        for n in of_kinds:
            texts[n["note"]] = lead.done("notes_brief_view", {"note": n["note"]})["text"]
        return texts if texts[plan] == o.plan_text else None
    waited(o.secs, f"notes.brief.view of the plan {plan} does not give the revised text", views)
    about = [n["note"] for n in lead.done("notes_list", {"kind": "decision", "tag": None, "about": plan, "count": None})]
    pins = [texts[d].rsplit(PIN, 1)[1] for d in about if PIN in texts[d]]
    if not pins:
        raise Red(f"no decision about the plan {plan} keeps the pin of an earlier version: {json.dumps(about)}")
    first = lead.at(plan, json.loads(pins[-1]))
    if first["text"] != o.first_text:
        raise Red(f"the plan's first version, read at the pin its decision keeps, reads {json.dumps(first['text'])[:300]}")
    for want, kind in ((o.decision_text, "decision"), (o.result_text, "result")):
        if not any(texts[n].startswith(want) for n in ids[kind]):
            raise Red(f"no {kind} of the company's place reads the text written: {json.dumps([texts[n] for n in ids[kind]])[:300]}")
    return {"ids": ids, "newest_first": [n["note"] for n in of_kinds], "texts": texts, "first": first["text"], "plan": plan}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--do", choices=["write", "read", "result"], required=True)
    ap.add_argument("--place", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--plan-title", default="The plan")
    ap.add_argument("--first-text", default="")
    ap.add_argument("--plan-text", default="")
    ap.add_argument("--decision-text", default="")
    ap.add_argument("--result-text", default="")
    ap.add_argument("--second-text", default="")
    ap.add_argument("--results", type=int, default=1)
    ap.add_argument("--secs", type=int, default=90)
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(whole_view(command), o.secs)
    try:
        got = mcp_client.opened(s, o.do, member=True)
        lead = Lead(s, o)
        if o.do == "result":
            got["note"] = lead.create("result", "Result: the second read", o.second_text)
        else:
            if o.do == "write":
                got.update(write(lead, o))
            got.update(read(lead, o))
        print(json.dumps({"ok": True, **got}))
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
