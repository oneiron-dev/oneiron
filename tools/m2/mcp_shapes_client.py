#!/usr/bin/env python3
"""mcp_shapes_client.py: the MCP client of tools/m2/mcp_shapes.sh (row hole-mcp-shapes). It starts the server command
given after `--` (`oneiron mcp` at the check's own vault) and speaks MCP to it as a harness does.
  1. tools/list: the field `after` of talk_read_room and the field `at` of memory_read_document_at each list their real
     kinds: no branch that admits a boolean (or any value), a text branch (a turn's id; a pin), and an object branch with
     the fields a caller copies, each required ({at, turn}; {heads}).
  2. The values those schemas name are taken: after = the `read_on` a read gave, unchanged, and after = a turn's id; at =
     the pin notes_create answered, and at = {"heads": [that pin]}. A boolean in either field is refused, naming it.
  3. The frame: a line that is JSON but no request (`true`) is -32600; a line that is no JSON is -32700; tools/call whose
     params.name is no text, or whose params.arguments is no object, is -32602 naming that field.
One JSON object on standard output: {"ok": true, "line": ...} or {"ok": false, "why": the first answer not expected}.
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp_client  # noqa: E402
from mcp_client import Red, Session  # noqa: E402

mcp_client.NEEDED = ["talk_turn_post", "talk_read_room", "notes_create", "memory_read_document_at"]


def branches(node):
    """The branches of a schema, its anyOf/oneOf flattened (a null branch left out: the field may be left empty)."""
    alts = node.get("anyOf") or node.get("oneOf")
    if not alts:
        return [node]
    out = []
    for alt in alts:
        out += [b for b in branches(alt) if b.get("type") != "null"]
    return out


def field_of(tools, tool, field):
    t = next((t for t in tools if t.get("name") == tool), None)
    if t is None:
        raise Red(f"tools/list does not name {tool}")
    node = (((t.get("inputSchema") or {}).get("properties") or {}).get("args") or {}).get("properties", {}).get(field)
    if not isinstance(node, dict):
        raise Red(f"the args schema of {tool} does not list the field {field}")
    return node


def typed_as(tools, tool, field, copied):
    node = field_of(tools, tool, field)
    each = branches(node)
    loose = [b for b in each if b.get("type") in (None, "boolean")]
    if loose:
        raise Red(f"{tool}.{field} lists a branch that admits a boolean (no type, or boolean): {json.dumps(node)[:400]}")
    if not any(b.get("type") == "string" for b in each):
        raise Red(f"{tool}.{field} lists no text branch: {json.dumps(node)[:400]}")
    objects = [b for b in each if b.get("type") == "object"]
    if not any(set(copied) <= set((b.get("properties") or {}).keys()) and set(copied) <= set(b.get("required") or []) for b in objects):
        raise Red(f"{tool}.{field} lists no object branch with the fields {copied}, each required: {json.dumps(node)[:400]}")
    return "/".join(sorted(b.get("type") for b in each))


def refused_naming(s, tool, args, place, field):
    r = s.call(tool, args, place)
    text = r["content"][0]["text"] if r.get("content") else ""
    if not r.get("isError"):
        raise Red(f"{tool} with {field}=true was not refused: {text[:300]}")
    if f"at {field}" not in text and f"`{field}`" not in text:
        raise Red(f"the refusal of {tool} with {field}=true does not name the field {field}: {text[:400]}")


def raw(s, line):
    s.p.stdin.write(line + "\n")
    s.p.stdin.flush()
    got = s.p.stdout.readline()
    if not got:
        raise Red(f"the server ended without answering the line {line[:80]}")
    return json.loads(got)


def coded(s, line, code, words, what):
    a = raw(s, line)
    err = a.get("error") or {}
    if err.get("code") != code:
        raise Red(f"{what}: answered {json.dumps(a)[:300]}, not the code {code}")
    message = err.get("message", "")
    if any(w not in message for w in words):
        raise Red(f"{what}: the message of {code} does not name {words}: {message[:300]}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--room", required=True)
    ap.add_argument("--place", default="")
    ap.add_argument("--turn", required=True, help="the form of a post, with @ROOM@ and @TEXT@ to fill")
    ap.add_argument("--note", required=True, help="the form of a note, with @TITLE@ and @TEXT@ to fill")
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(command, 60)
    place = json.loads(o.place) if o.place else None
    try:
        mcp_client.opened(s, "A")
        tools = s.send("tools/list")["result"]["tools"]
        after_kinds = typed_as(tools, "talk_read_room", "after", ["at", "turn"])
        at_kinds = typed_as(tools, "memory_read_document_at", "at", ["heads"])

        posted = []
        for text in ("the first turn", "the second turn"):
            args = json.loads(o.turn.replace("@ROOM@", o.room).replace("@TEXT@", text).replace("@THREAD@", "null").replace("@HEAD@", "null"))
            args["placing"]["head"] = posted[-1] if posted else None
            posted.append(s.done("talk_turn_post", args, place, "")["turn"])
        first = s.done("talk_read_room", {"room": o.room, "rows": 1}, place, "")
        read_on = first.get("read_on")
        if not isinstance(read_on, dict) or set(read_on) != {"at", "turn"}:
            raise Red(f"a read of the room gave no read_on {{at, turn}}: {json.dumps(first)[:300]}")
        on = s.done("talk_read_room", {"room": o.room, "rows": 1, "after": read_on}, place, "")
        if [t["turn"] for t in on["turns"]] != posted[1:]:
            raise Red(f"after = the read_on a read gave did not give the second turn: {json.dumps(on)[:300]}")
        by_id = s.done("talk_read_room", {"room": o.room, "after": posted[0]}, place, "")
        if [t["turn"] for t in by_id["turns"]] != posted[1:]:
            raise Red(f"after = the first turn's id did not give the second turn: {json.dumps(by_id)[:300]}")
        refused_naming(s, "talk_read_room", {"room": o.room, "rows": 1, "after": True}, place, "after")

        made = s.done("notes_create", json.loads(o.note.replace("@TITLE@", "The pear store").replace("@TEXT@", "the late pears keep in the cold room")), place, "")
        pin, note = made.get("pin"), made.get("note")
        if not isinstance(pin, str):
            raise Red(f"notes_create answered no pin: {json.dumps(made)[:300]}")
        doc = {"entity": note, "fork": None}
        for at in (pin, {"heads": [pin]}):
            read = s.done("memory_read_document_at", {"document": doc, "at": at}, place, "")
            if read.get("text") != "the late pears keep in the cold room":
                raise Red(f"memory_read_document_at at {json.dumps(at)} did not give the note's text: {json.dumps(read)[:300]}")
        refused_naming(s, "memory_read_document_at", {"document": doc, "at": True}, place, "at")

        coded(s, "true", -32600, [], "a line that is JSON but no request")
        coded(s, "not json at all", -32700, [], "a line that is no JSON")
        coded(s, json.dumps({"jsonrpc": "2.0", "id": 90, "method": "tools/call", "params": {"name": 5}}), -32602, ["params.name"], "tools/call whose name is a number")
        coded(s, json.dumps({"jsonrpc": "2.0", "id": 91, "method": "tools/call", "params": {"name": "talk_read_room", "arguments": True}}), -32602, ["params.arguments"], "tools/call whose arguments are a boolean")
        print(json.dumps({"ok": True, "line": f"after lists {after_kinds} and at lists {at_kinds}, no boolean; read_on, a turn id, a pin and its heads were taken and true refused naming the field; true is -32600, no JSON -32700, a wrong name or arguments -32602 naming the field"}))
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
