#!/usr/bin/env python3
"""hole_mcp_no_args_empty_object_client.py: the MCP client of tools/m2/hole_mcp_no_args_empty_object.sh (row
hole-mcp-no-args-empty-object). It starts the server command given after `--` (`oneiron mcp` at the check's own vault)
and speaks MCP to it as a harness does; a reply in parts is joined by reply_more before it is read.
  1. tools/list: the tools whose args schema is a form that takes nothing (type null, or an object without fields) are
     found from the list itself; pack_list_catalogue and grant_show are among them, two at least. Each one's
     inputSchema requires nothing (no required property), so a harness builds {} by itself.
  2. Each of them that reads (annotations.readOnlyHint) is called four ways: with no arguments member, with {}, with
     {"args": {}} and with {"args": null}. Each call answers done, and the three give the output {"args": null} gives.
     A write that takes nothing is not called (its call has an effect: a room made, the vault deleted).
One JSON object on standard output: {"ok": true, "line": ...} or {"ok": false, "why": the first answer not expected}.
"""
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

mcp_client.NEEDED = ["pack_list_catalogue", "grant_show", "reply_more"]
PAGED = re.compile(r"^\[reply_more: (\d+) bytes left, cursor ([^\s:\]]+)")
SHAPES = [("no arguments member", None), ("{}", {}), ('{"args": {}}', {"args": {}}), ('{"args": null}', {"args": None})]


def takes_nothing(schema):
    if not isinstance(schema, dict):
        return False
    if schema.get("type") == "null":
        return True
    return schema.get("type") == "object" and "additionalProperties" not in schema and not schema.get("properties")


def whole(s, result):
    """The reply's text, its parts joined by reply_more as a harness joins them."""
    text = (result.get("content") or [{}])[0].get("text", "")
    m = PAGED.match(text)
    if not m:
        return text
    bodies = []
    while True:
        bodies.append(text.split("\n", 1)[1] if "\n" in text else "")
        if m.group(2) == "none":
            return "".join(bodies)
        a = s.send("tools/call", {"name": "reply_more", "arguments": {"cursor": m.group(2)}})
        if "error" in a:
            raise Red(f"reply_more was answered with a protocol error: {json.dumps(a['error'])[:300]}")
        text = (a["result"].get("content") or [{}])[0].get("text", "")
        m = PAGED.match(text)
        if not m:
            raise Red(f"a part read on by reply_more has no first line of a part: {text[:200]}")


def called(s, tool, shape, arguments):
    params = {"name": tool}
    if arguments is not None:
        params["arguments"] = arguments
    a = s.send("tools/call", params)
    if "error" in a:
        raise Red(f"{tool} with {shape} was answered with a protocol error: {json.dumps(a['error'])[:300]}")
    r = a["result"]
    text = whole(s, r)
    if r.get("isError"):
        raise Red(f"{tool} with {shape} was refused: {text[:300]}")
    try:
        answer = json.loads(text)
    except ValueError:
        raise Red(f"{tool} with {shape} answered no JSON: {text[:200]}")
    if answer.get("answer") != "done":
        raise Red(f"{tool} with {shape} answered {answer.get('answer')}, not done: {text[:300]}")
    return answer.get("output")


def main():
    args = sys.argv[1:]
    command = args[args.index("--") + 1:] if "--" in args else args
    s = Session(command, 60)
    try:
        mcp_client.opened(s, "A")
        tools = s.send("tools/list")["result"]["tools"]
        nothing = []
        for t in tools:
            if (t.get("_meta") or {}).get("server") is True:
                continue
            schema = t.get("inputSchema") or {}
            if takes_nothing((schema.get("properties") or {}).get("args")):
                nothing.append(t)
        names = [t["name"] for t in nothing]
        missing = [n for n in ("pack_list_catalogue", "grant_show") if n not in names]
        if missing or len(names) < 2:
            raise Red(f"tools/list names {len(names)} tools whose form takes nothing ({', '.join(names) or '-'}), not {', '.join(missing) or 'two at least'}")
        for t in nothing:
            required = (t.get("inputSchema") or {}).get("required")
            if required:
                raise Red(f"the inputSchema of {t['name']}, whose form takes nothing, requires {json.dumps(required)}: a harness cannot send {{}}")
        reads = [t for t in nothing if (t.get("annotations") or {}).get("readOnlyHint") is True]
        writes = [t["name"] for t in nothing if t not in reads]
        for t in reads:
            outputs = [(shape, called(s, t["name"], shape, arguments)) for shape, arguments in SHAPES]
            base = outputs[-1][1]
            for shape, output in outputs[:-1]:
                if output != base:
                    raise Red(f"{t['name']} with {shape} gave another output than with {{\"args\": null}}: {json.dumps(output)[:200]} against {json.dumps(base)[:200]}")
        line = (f"{len(nothing)} listed tools take nothing, none with a required property; the {len(reads)} that read "
                f"({', '.join(t['name'] for t in reads)}) answered done with no arguments member, {{}}, {{\"args\": {{}}}} and "
                f"{{\"args\": null}} alike, the same output each; the {len(writes)} that write ({', '.join(writes) or '-'}) by their schema alone")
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
