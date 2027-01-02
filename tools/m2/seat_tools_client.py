#!/usr/bin/env python3
"""seat_tools_client.py: the MCP client of the seat tools check (tools/m2/seat_tools.sh, row hole-seat-tools). It starts
the server command given after `--` (the program's `--as <key folder> mcp`, or plain `mcp` on the Owner's side) and
speaks MCP to it on its standard input and output, one JSON-RPC message a line, as a harness does. It holds nothing
but what it is given: the command, the place, the ids to look for, and the file of verb names the list must be
(--expect). One JSON object on standard output: {"ok": true, ...what it read} or {"ok": false, "why": the first
answer that was not the expected one}. Exit 0 or 1.
  as the seat: initialize; tools/list is exactly the verbs of --expect, every tool's args schema is the schema of its
          form with the required fields marked; notes.brief.view of the Owner's note called with exactly the fields
          its schema requires and answered done; notes.create called with the fields of its schema and answered by the
          Gate (done, or held for the Owner); grant.give_role, not listed, called by its dotted name and held for the
          Owner, and grant.make_owner, not listed, called by its dotted name and refused.
  as the Owner (--owner-side): initialize; tools/list is exactly the verbs of --expect (the Owner's whole list), and
          every tool's args schema is checked the same way.
"""
import argparse
import json
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp_client import Red, whole, whole_text, whole_view  # noqa: E402  the joining reader: a long reply's parts joined before the parse

MAX_EXPOSED_TOOLS = 64


def with_tools(command, verbs):
    """Append --tools <csv> to the server command, matching whole_view."""
    asks = ["--tools", ",".join(verbs)]
    if "mcp" in command:
        return command + asks
    return command[:-1] + [" ".join([command[-1], *asks])]


class Session:
    def __init__(self, command, secs):
        self.p = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
        self.next_id = 0
        self.secs = secs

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
        answer = json.loads(line)
        if answer.get("id") != msg["id"]:
            raise Red(f"the answer to {method} carries the id {answer.get('id')}, not {msg['id']}")
        return answer

    def call(self, tool, args, place):
        arguments = {"args": args}
        if place is not None:
            arguments["place"] = place
        a = self.send("tools/call", {"name": tool, "arguments": arguments})
        if "error" in a:
            raise Red(f"tools/call {tool} was answered with a protocol error: {json.dumps(a['error'])[:300]}")
        return a["result"]

    def done(self, tool, args, place, person):
        r = self.call(tool, args, place)
        if r.get("isError"):
            raise Red(f"tools/call {tool} came back as an error: {r['content'][0]['text'][:300]}")
        s = whole(self, r, f"tools/call {tool}")
        actor = (s.get("receipt") or {}).get("actor") or {}
        if person and actor.get("id") != person:
            raise Red(f"tools/call {tool} was answered as {json.dumps(actor)}, not the person {person}")
        if s.get("answer") != "done":
            raise Red(f"tools/call {tool} answered {s.get('answer')}, not done: {json.dumps(s)[:300]}")
        return s["output"]

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(timeout=20)
        except Exception:
            self.p.kill()


def opened(s):
    a = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "m2-seat-tools", "version": "1"}})
    r = a.get("result") or {}
    if r.get("protocolVersion") != "2025-06-18" or "tools" not in (r.get("capabilities") or {}):
        raise Red(f"initialize was not answered with the revision and the tools capability: {json.dumps(a)[:300]}")
    s.send("notifications/initialized", notify=True)
    a = s.send("tools/list")
    if "error" in a:
        raise Red(f"tools/list was refused: {a['error'].get('message', '')[:300]}")
    tools = (a.get("result") or {}).get("tools")
    if not isinstance(tools, list):
        raise Red(f"tools/list gave no list of tools: {json.dumps(a)[:300]}")
    # the server's own tool reply_more (row hole-reply-budget: it reads a long reply on by its cursor) is no verb and
    # takes no form: it is set aside here, and every other listed tool is checked as a verb's
    return [t for t in tools if not (isinstance(t, dict) and t.get("name") == "reply_more" and (t.get("_meta") or {}).get("server") is True)]


def expected(path):
    names = json.load(open(path))
    if not isinstance(names, list) or not all(isinstance(n, str) for n in names):
        raise Red(f"the file of expected verbs {path} is no JSON list of verb names")
    return set(names)


# exact: the set of _meta.verb over the listed tools is exactly the expected set; a difference names the missing
# and the extra verbs (up to five of each)
def exact(tools, want):
    got = []
    for t in tools:
        verb = (t.get("_meta") or {}).get("verb") if isinstance(t, dict) else None
        if not isinstance(verb, str) or not verb:
            raise Red(f"tools/list gives a tool with no _meta.verb: {json.dumps(t)[:300]}")
        got.append(verb)
    missing = sorted(want - set(got))
    extra = sorted(set(got) - want)
    if missing or extra or len(got) != len(set(got)):
        raise Red(
            f"tools/list names {len(got)} verbs, not exactly the {len(want)} expected: "
            f"missing {', '.join(missing[:5]) or '-'}; extra {', '.join(extra[:5]) or '-'}"
        )


# required_marked <tool> <schema>: wherever the schema (through properties, items, prefixItems,
# additionalProperties, oneOf and anyOf) has "type":"object" with non-empty properties, it also has "required",
# a list whose every name is a key of those properties
def required_marked(tool, node):
    if not isinstance(node, dict):
        return
    props = node.get("properties")
    if node.get("type") == "object" and isinstance(props, dict) and props:
        req = node.get("required")
        if not isinstance(req, list) or any(not isinstance(x, str) or x not in props for x in req):
            raise Red(f"tool {tool}: an object of its args schema with properties {', '.join(sorted(props)[:5])} has no required list of those names: {json.dumps(node)[:300]}")
    if isinstance(props, dict):
        for sub in props.values():
            required_marked(tool, sub)
    items = node.get("items")
    if isinstance(items, dict):
        required_marked(tool, items)
    elif isinstance(items, list):
        for sub in items:
            required_marked(tool, sub)
    for sub in node.get("prefixItems") or []:
        required_marked(tool, sub)
    if isinstance(node.get("additionalProperties"), dict):
        required_marked(tool, node["additionalProperties"])
    for key in ("oneOf", "anyOf"):
        for sub in node.get(key) or []:
            required_marked(tool, sub)


# schemas: every tool's inputSchema is {"type":"object","properties":{"args": S, "place": ...}} where S is the
# schema of the verb's form; names the first tool that fails, and counts the tools whose S has properties
def schemas(tools):
    with_fields = 0
    for t in tools:
        name = t.get("name") if isinstance(t, dict) else None
        schema = t.get("inputSchema") if isinstance(t, dict) else None
        props = schema.get("properties") if isinstance(schema, dict) else None
        if not isinstance(schema, dict) or schema.get("type") != "object" or not isinstance(props, dict) or "args" not in props or "place" not in props:
            raise Red(f"tool {name}: its inputSchema is not an object with args and place properties: {json.dumps(schema)[:300]}")
        s = props["args"]
        if not isinstance(s, dict) or not any(k in s for k in ("type", "enum", "oneOf", "anyOf")):
            raise Red(f"tool {name}: its args schema is no schema of a form (none of type, enum, oneOf, anyOf): {json.dumps(s)[:300]}")
        required_marked(name, s)
        if "properties" in s:
            with_fields += 1
    if with_fields < 1:
        raise Red("no listed tool's args schema has properties: no form's fields are named")
    return with_fields


def tool_of(tools, verb):
    for t in tools:
        if (t.get("_meta") or {}).get("verb") == verb:
            return t
    raise Red(f"tools/list names no tool of the verb {verb}")


def check_compact(command, secs, want, *, forbidden=()):
    s = Session(whole_view(command), secs)
    try:
        tools = opened(s)
        names = {t.get("name") for t in tools if isinstance(t, dict)}
        if names - {"start_map"} != {"call", "help"} or len(names) != len(tools):
            raise Red(f"compact tools/list expected call, help and optional start_map, got {sorted(names)}")
        a = s.send("tools/call", {"name": "help", "arguments": {}})
        if "error" in a:
            raise Red(f"help was answered with a protocol error: {json.dumps(a['error'])[:300]}")
        reply = a["result"]
        if reply.get("isError"):
            raise Red(f"help was refused: {reply['content'][0]['text'][:300]}")
        text = whole_text(s, reply, "help")
        marker = "Granted verbs:\n"
        if marker not in text:
            raise Red(f"help did not list Granted verbs: {text[:300]}")
        got = [line.strip() for line in text.split(marker, 1)[1].splitlines() if line.strip()]
        missing = sorted(want - set(got))
        extra = sorted(set(got) - want)
        if missing or extra or len(got) != len(set(got)):
            raise Red(
                f"help names {len(got)} verbs, not exactly the {len(want)} expected: "
                f"missing {', '.join(missing[:5]) or '-'}; extra {', '.join(extra[:5]) or '-'}"
            )
        for name in forbidden:
            if name in got:
                raise Red(f"help lists {name}, a verb outside the seat's Grant")
    finally:
        s.close()


def fetch_scoped_catalogue(command, secs, want, *, probe_ungranted=()):
    ordered = sorted(want)
    probe = [v for v in probe_ungranted if v not in want]
    batches = []
    if ordered:
        first_size = MAX_EXPOSED_TOOLS - len(probe)
        if first_size < 1:
            raise Red(f"too many ungranted probe verbs ({len(probe)}) for batch size {MAX_EXPOSED_TOOLS}")
        batches.append((ordered[:first_size], ordered[:first_size] + probe))
        for start in range(first_size, len(ordered), MAX_EXPOSED_TOOLS):
            chunk = ordered[start:start + MAX_EXPOSED_TOOLS]
            batches.append((chunk, chunk))
    all_tools = []
    for want_batch, ask_batch in batches:
        s = Session(with_tools(whole_view(command), ask_batch), secs)
        try:
            batch_tools = opened(s)
        finally:
            s.close()
        exact(batch_tools, set(want_batch))
        all_tools.extend(batch_tools)
    exact(all_tools, want)
    with_fields = schemas(all_tools)
    return all_tools, with_fields


def as_seat(command, o):
    want = expected(o.expect)
    check_compact(command, o.secs, want, forbidden=("grant.give_role", "grant.make_owner"))
    tools, with_fields = fetch_scoped_catalogue(
        command, o.secs, want, probe_ungranted=("grant.give_role", "grant.make_owner")
    )
    if not o.person or not o.note_args or not o.place:
        raise Red("the seat's run needs --person, --place and --note-args")
    place = json.loads(o.place)
    note_args = json.loads(o.note_args)
    if not isinstance(note_args, dict):
        raise Red("the note args given are no JSON object")
    if not o.owner_note or not o.owner_text:
        raise Red("the seat's run needs --owner-note and --owner-text")

    # fields_of <tool> <args>: the args name only fields of the tool's form, and every field the form requires
    def fields_of(tool, args):
        form = tool["inputSchema"]["properties"]["args"]
        props = form.get("properties") if isinstance(form, dict) else None
        if not isinstance(props, dict):
            raise Red(f"tool {tool.get('name')}: its args schema has no properties, so its fields cannot be checked: {json.dumps(form)[:300]}")
        outside = [k for k in args if k not in props]
        if outside:
            raise Red(f"tool {tool.get('name')}: the args name fields its form does not: {', '.join(sorted(outside)[:5])}")
        lacking = [k for k in form.get("required") or [] if k not in args]
        if lacking:
            raise Red(f"tool {tool.get('name')}: its form requires fields the args do not give: {', '.join(sorted(lacking)[:5])}")
        return form

    names = [t.get("name") for t in tools]
    if "grant_give_role" in names:
        raise Red("tools/list names grant_give_role, a tool outside the seat's Grant")
    if "grant_make_owner" in names:
        raise Red("tools/list names grant_make_owner, a tool outside the seat's Grant")

    view_tool = tool_of(tools, "notes.brief.view")
    view_form = fields_of(view_tool, {"note": o.owner_note})
    if view_form.get("required") != ["note"]:
        raise Red(f"tool {view_tool.get('name')}: its form requires {json.dumps(view_form.get('required'))}, not the note alone")
    create = tool_of(tools, "notes.create")
    fields_of(create, note_args)

    s = Session(with_tools(whole_view(command), ["notes.brief.view", "notes.create"]), o.secs)
    try:
        opened(s)
        # a read, called with exactly the fields its schema requires: answered done as the seat
        owners = s.done(view_tool["name"], {"note": o.owner_note}, place, o.person)
        if not isinstance(owners, dict) or owners.get("text") != o.owner_text:
            raise Red(f"notes.brief.view of the Owner's note, called with the fields of its schema, gives {json.dumps(owners)[:300]}")
        # a write, with the fields of its schema: the Gate answers it (done; or held for the Owner: Check-in asks for the
        # write of an agent whose Grant names no role)
        r = s.call(create["name"], note_args, place)
        made = r.get("structuredContent") or {}
        if r.get("isError") or made.get("answer") not in ("done", "held") or ((made.get("receipt") or {}).get("actor") or {}).get("id") != o.person:
            raise Red(f"tools/call {create['name']} with the fields of its schema was not answered done or held as the seat: {json.dumps(r)[:300]}")
        note = (made.get("output") or {}).get("note") if made.get("answer") == "done" else "held " + str(made.get("held"))[:12]
        held_reply = s.call("grant.give_role", {"holder": {"kind": "Person", "id": o.person}, "role": "admin", "reach": "Vault"}, place)
        held_sc = (held_reply.get("structuredContent") or {}) if isinstance(held_reply, dict) else {}
        if not isinstance(held_reply, dict) or held_reply.get("isError") or held_sc.get("answer") != "held" or not held_sc.get("held"):
            raise Red(f"grant.give_role of admin by its name did not park an Owner Check-In hold: {json.dumps(held_reply)[:300]}")
        r = s.call("grant.make_owner", {"kind": "Person", "id": o.person}, place)
        text = ""
        if isinstance(r, dict):
            content = r.get("content") or []
            if content and isinstance(content[0], dict):
                text = content[0].get("text") or ""
        if not isinstance(r, dict) or not r.get("isError") or "grant." not in text:
            raise Red(f"grant.make_owner by its name, outside the seat's Grant, did not come back as the Gate's refusal (a grant. word): {json.dumps(r)[:300]}")
        return {"tools": len(tools), "with_fields": with_fields, "write": made.get("answer"), "note": note, "refused": text[:120]}
    finally:
        s.close()


def as_owner(command, o):
    want = expected(o.expect)
    check_compact(command, o.secs, want)
    tools, with_fields = fetch_scoped_catalogue(command, o.secs, want)
    return {"tools": len(tools), "with_fields": with_fields}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--owner-side", action="store_true")
    ap.add_argument("--expect", required=True)
    ap.add_argument("--place", default="")
    ap.add_argument("--person", default="")
    ap.add_argument("--note-args", default="")
    ap.add_argument("--owner-note", default="")
    ap.add_argument("--owner-text", default="")
    ap.add_argument("--secs", type=int, default=90)
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    try:
        got = as_owner(command, o) if o.owner_side else as_seat(command, o)
        print(json.dumps({"ok": True, **got}))
        return 0
    except Red as e:
        print(json.dumps({"ok": False, "why": str(e)}))
        return 1
    except Exception as e:  # an answer that is not the shape expected
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
        return 1


if __name__ == "__main__":
    sys.exit(main())
