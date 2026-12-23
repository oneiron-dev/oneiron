#!/usr/bin/env python3
"""tool_fields_client.py: the MCP client of the tool fields check (tools/m2/tool_fields.sh, row hole-tool-fields). It
starts the server command given after `--` (`--as <key folder> mcp` for a seat, plain `mcp` on the Owner's side) and
speaks MCP to it on its standard input and output, one JSON-RPC message a line, as a harness does. One JSON object on
standard output: {"ok": true, ...what it read} or {"ok": false, "why": the first answer that was not the expected one}.
Exit 0 or 1.
  1. tools/list; every listed tool's input schema is {"args": <the schema of its form>, "place": ...}, and every place of
     every args schema says its type (type, enum, oneOf or anyOf; a place the form takes as any value says so in its
     description), every object with fields names which are required, each a field it lists.
  2. --calls names three verbs of different packs, each with the values the check holds for some fields by name
     (--calls '[{"verb": "notes.find", "values": {"words": "orchard"}}, ...]'). For each, the arguments are built from
     the listed schema alone: every field it marks required, filled by its type (a value the check holds for that
     field's name is taken), and no other field. That call is accepted: the Gate answers it (done) as the caller.
  3. For each of the three, a call that leaves out one required field is refused, and the refusal names that field
     (serde's "missing field `x`"): one call for each required field. So no field is made required that the form does
     not make so, and none the form needs is left unmarked (the call of 2 would be refused).
  4. For each of the three, every field the schema lists (required or not) is the form's own under that name: the
     call of 2 with that field set to a value of another type is refused, and the refusal names the field. So no field
     is listed that the form does not read by that name.
  --same-as <file>: the args schemas of the tools both lists name are the same (the Owner's list, kept with --keep-list
  <file> by the run before). --person: the caller the receipts must name.
"""
import argparse
import json
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp_client import whole_view  # noqa: E402


class Red(Exception):
    pass


class Session:
    def __init__(self, command):
        self.p = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
        self.next_id = 0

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

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(timeout=20)
        except Exception:
            self.p.kill()


def text_of(result):
    content = result.get("content") or [] if isinstance(result, dict) else []
    return (content[0].get("text") or "") if content and isinstance(content[0], dict) else ""


def opened(s):
    a = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "m2-tool-fields", "version": "1"}})
    r = a.get("result") or {}
    if "tools" not in (r.get("capabilities") or {}):
        raise Red(f"initialize was not answered with the tools capability: {json.dumps(a)[:300]}")
    s.send("notifications/initialized", notify=True)
    a = s.send("tools/list")
    if "error" in a:
        raise Red(f"tools/list was refused: {a['error'].get('message', '')[:300]}")
    tools = (a.get("result") or {}).get("tools")
    if not isinstance(tools, list) or not tools:
        raise Red(f"tools/list gave no list of tools: {json.dumps(a)[:300]}")
    # the server's own tool reply_more (row hole-reply-budget: it reads a long reply on by its cursor) is no verb and
    # takes no form: it is set aside here, and every other listed tool is checked as a verb's
    return [t for t in tools if not (isinstance(t, dict) and t.get("name") == "reply_more" and (t.get("_meta") or {}).get("server") is True)]


TYPED = ("type", "enum", "oneOf", "anyOf")


# typed <tool> <path> <node> <untyped>: every place of the schema says its type (a place that does not is added to
# untyped); an object's required names are its fields
def typed(tool, path, node, untyped):
    if not isinstance(node, dict):
        raise Red(f"tool {tool}: the schema at {path or 'args'} is no JSON object: {json.dumps(node)[:200]}")
    if not any(k in node for k in TYPED):
        # a place the form takes as any value (serde_json's Value), or a type inside itself, says so in words
        if not isinstance(node.get("description"), str) or not node["description"]:
            untyped.append(f"{tool} at {path or 'args'}")
        return 0
    fields = 0
    props = node.get("properties")
    if props is not None:
        if node.get("type") != "object" or not isinstance(props, dict):
            raise Red(f"tool {tool}: the fields at {path or 'args'} are not those of an object: {json.dumps(node)[:200]}")
        req = node.get("required")
        if not isinstance(req, list) or any(not isinstance(x, str) or x not in props for x in req) or len(set(req)) != len(req):
            raise Red(f"tool {tool}: the object at {path or 'args'} with fields {', '.join(sorted(props)[:6])} names no required list of those fields: {json.dumps(req)}")
        for name, sub in props.items():
            fields += 1
            fields += typed(tool, f"{path}.{name}" if path else name, sub, untyped)
    if isinstance(node.get("items"), dict):
        fields += typed(tool, f"{path}[]", node["items"], untyped)
    for i, sub in enumerate(node.get("prefixItems") or []):
        fields += typed(tool, f"{path}[{i}]", sub, untyped)
    if isinstance(node.get("additionalProperties"), dict):
        fields += typed(tool, f"{path}{{}}", node["additionalProperties"], untyped)
    for key in ("oneOf", "anyOf"):
        for i, sub in enumerate(node.get(key) or []):
            fields += typed(tool, f"{path}<{i}>", sub, untyped)
    return fields


def schemas(tools):
    with_fields = 0
    fields = 0
    untyped = []
    for t in tools:
        name = t.get("name") if isinstance(t, dict) else None
        schema = t.get("inputSchema") if isinstance(t, dict) else None
        props = schema.get("properties") if isinstance(schema, dict) else None
        if not isinstance(schema, dict) or schema.get("type") != "object" or not isinstance(props, dict) or "args" not in props:
            raise Red(f"tool {name}: its inputSchema is not an object with an args property: {json.dumps(schema)[:300]}")
        args = props["args"]
        if not isinstance(args, dict) or not any(k in args for k in TYPED):
            raise Red(f"tool {name}: its args schema names a form but says no type or field of it: {json.dumps(args)[:300]}")
        fields += typed(name, "", args, untyped)
        if isinstance(args.get("properties"), dict) and args["properties"]:
            with_fields += 1
    if untyped:
        raise Red(f"{len(untyped)} places of the listed args schemas say no type: {'; '.join(untyped[:8])}")
    return with_fields, fields


def tool_of(tools, verb):
    for t in tools:
        if (t.get("_meta") or {}).get("verb") == verb:
            return t
    raise Red(f"tools/list names no tool of the verb {verb}")


def pack_of(tool):
    m = re.match(r"The verb \S+ of (\S+) \(", tool.get("description") or "")
    return m.group(1) if m else (tool.get("_meta") or {}).get("verb", "").split(".")[0]


# built <schema> <values> <path>: a value of the schema, built from it alone: an object of its required fields (a value
# the check holds for a field's name is taken), the first of an enum or of oneOf, the type's least value otherwise
def built(node, values, path):
    if not isinstance(node, dict):
        return None
    if "enum" in node:
        return node["enum"][0]
    if "anyOf" in node:
        # an optional value (anyOf [T, null]) is given as null; else its first
        subs = node["anyOf"]
        return None if any(s.get("type") == "null" for s in subs if isinstance(s, dict)) else built(subs[0], values, path)
    if "oneOf" in node:
        return built(node["oneOf"][0], values, path)
    kind = node.get("type")
    if kind == "object":
        props = node.get("properties")
        if isinstance(props, dict):
            return {f: (values[f] if f in values and not path else built(props[f], values, f"{path}.{f}")) for f in node.get("required") or []}
        return {}
    if kind == "array":
        n = node.get("minItems") or 0
        item = node.get("items") if isinstance(node.get("items"), dict) else {}
        pre = node.get("prefixItems")
        return [built(pre[i] if pre else item, values, f"{path}[{i}]") for i in range(n)]
    if kind == "string":
        return "the check's text"
    if kind == "integer":
        return max(1, node.get("minimum") or 0)
    if kind == "number":
        return 1.0
    if kind == "boolean":
        return False
    return None


# json_kinds <schema>: the kinds of JSON value the schema takes at the top
def json_kinds(node):
    if not isinstance(node, dict):
        return set()
    kinds = set()
    if "enum" in node:
        kinds |= {type(v).__name__ for v in node["enum"]}
    if node.get("type"):
        kinds.add({"string": "str", "integer": "int", "number": "float", "boolean": "bool", "object": "dict", "array": "list", "null": "NoneType"}[node["type"]])
    for key in ("anyOf", "oneOf"):
        for sub in node.get(key) or []:
            kinds |= json_kinds(sub)
    if "float" in kinds:
        kinds.add("int")
    return kinds


# other_kind <schema>: a value of a kind the schema does not take, and that no other value of the call shows alike
def other_kind(node):
    taken = json_kinds(node)
    for v in (987654321, "a text of another kind 987654321", True, [987654321]):
        if type(v).__name__ not in taken:
            return v
    return None


def accepted(s, tool, args, place, person, what):
    r = s.call(tool["name"], args, place)
    made = r.get("structuredContent") or {}
    if r.get("isError") or made.get("answer") != "done":
        raise Red(f"{what}: tools/call {tool['name']} with {json.dumps(args)[:200]} was not answered done: {text_of(r)[:300] or json.dumps(r)[:300]}")
    actor = ((made.get("receipt") or {}).get("actor") or {}).get("id")
    if person and actor != person:
        raise Red(f"{what}: tools/call {tool['name']} was answered as {actor}, not as the caller {person}")
    return made


def refused_naming(s, tool, args, place, field, words, what):
    r = s.call(tool["name"], args, place)
    text = text_of(r)
    if not r.get("isError"):
        raise Red(f"{what}: tools/call {tool['name']} with {json.dumps(args)[:200]} was not refused: {json.dumps(r.get('structuredContent'))[:300]}")
    if words not in text:
        raise Red(f"{what}: tools/call {tool['name']} was refused, but not by the field's name ({words}): {text[:300]}")
    return text


def fields_check(s, tools, call, place, person):
    verb = call["verb"]
    values = call.get("values") or {}
    tool = tool_of(tools, verb)
    form = tool["inputSchema"]["properties"]["args"]
    props = form.get("properties")
    if not isinstance(props, dict) or not props:
        raise Red(f"tool {tool['name']}: its args schema lists no fields: {json.dumps(form)[:300]}")
    unknown = [f for f in values if f not in props]
    if unknown:
        raise Red(f"tool {tool['name']}: the schema lists no field {', '.join(unknown)}, which the check holds a value for")
    required = form["required"]
    args = built(form, values, "")
    # values the check holds for fields that are not required are given too: the form takes them by these names
    for f, v in values.items():
        args.setdefault(f, v)
    made = accepted(s, tool, args, place, person, f"{verb} built from its schema")
    left_out = []
    for f in required:
        less = {k: v for k, v in args.items() if k != f}
        refused_naming(s, tool, less, place, f, f"missing field `{f}`", f"{verb} without its required field {f}")
        left_out.append(f)
    named = []
    for f, sub in props.items():
        wrong = other_kind(sub)
        if wrong is None:
            continue  # a field the form takes as any value: no value is of another kind
        refused_naming(s, tool, {**args, f: wrong}, place, f, f"the field {f}", f"{verb} with its field {f} of another kind")
        named.append(f)
    return {"verb": verb, "tool": tool["name"], "pack": pack_of(tool), "fields": sorted(props), "required": required,
            "args": args, "answer": made.get("answer"), "left_out_refused": left_out, "wrong_kind_refused": named}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--calls", required=True)
    ap.add_argument("--place", default="")
    ap.add_argument("--person", default="")
    ap.add_argument("--keep-list", default="")
    ap.add_argument("--same-as", default="")
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(whole_view(command))
    try:
        calls = json.loads(o.calls)
        place = json.loads(o.place) if o.place else None
        tools = opened(s)
        with_fields, fields = schemas(tools)
        if o.keep_list:
            json.dump({(t.get("_meta") or {}).get("verb"): t["inputSchema"]["properties"]["args"] for t in tools}, open(o.keep_list, "w"))
        same = 0
        if o.same_as:
            other = json.load(open(o.same_as))
            for t in tools:
                verb = (t.get("_meta") or {}).get("verb")
                if verb in other:
                    if other[verb] != t["inputSchema"]["properties"]["args"]:
                        raise Red(f"tool {t['name']}: its args schema is not the one the other list gives the same verb")
                    same += 1
        packs = [pack_of(tool_of(tools, c["verb"])) for c in calls]
        if len(calls) != 3 or len(set(packs)) != 3:
            raise Red(f"the check's three calls are not of three different packs: {', '.join(packs)}")
        done = [fields_check(s, tools, c, place, o.person) for c in calls]
        each = "; ".join(
            f"{c['verb']} of {c['pack']} with {json.dumps(c['args'], separators=(',', ':'))[:160]} answered {c['answer']}, "
            f"without {'/'.join(c['left_out_refused']) or '-'} refused by name, "
            f"{len(c['wrong_kind_refused'])} of {len(c['fields'])} fields ({', '.join(c['fields'])}) given another kind refused by name"
            for c in done)
        line = f"{len(tools)} tools listed, {with_fields} with fields, {fields} places typed" + (f", {same} schemas the same as the Owner's" if o.same_as else "") + f": {each}"
        print(json.dumps({"ok": True, "tools": len(tools), "with_fields": with_fields, "fields": fields, "same": same, "calls": done, "line": line}))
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
