#!/usr/bin/env python3
"""form_refusal_client.py: the MCP client of the form refusal check (tools/m2/form_refusal.sh, row hole-form-refusal). It
starts the server command given after `--` (a seat's `--as <key folder> mcp`) and speaks MCP to it as a harness does.
One JSON object on standard output: {"ok": true, "line": ...} or {"ok": false, "why": the first answer that was not the
expected one}. Exit 0 or 1.
  1. tools/list gives notes_create; its args schema has the field `overrides`, a nested form (Overrides) with its fields.
  2. notes_create (the check's note, --base) with a text where `overrides`' form is wanted is refused with
     host.door_frame; the text names every field of that nested form (to the leaf), and no word of the text given.
  3. notes_create with a field the form does not have is refused with host.door_frame; the text names that field and
     every field of the form.
  4. The call made again from what the two refusals named is taken: exactly the form's fields the second named (each
     the check's value of that name), with `overrides` built of exactly the fields the first named (a required one by the
     kind it says, an enum's first value or a number's least; one it says may be left out, empty), is taken: the Gate
     answers it as the seat (done, or held for the Owner by its own rule), and no refusal.
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp_client import whole_view  # noqa: E402
from tool_fields_client import Red, Session, opened, text_of, tool_of  # noqa: E402

MARK = "may be left out): "
GIVEN = "quartz zebra pellucid"
VERB, NESTED = "notes.create", "overrides"


def fields_to_leaf(node, out):
    """Every field name a schema holds, to the leaf."""
    if isinstance(node, dict):
        for name, sub in (node.get("properties") or {}).items():
            out.add(name)
            fields_to_leaf(sub, out)
        for key in ("anyOf", "oneOf", "prefixItems"):
            for sub in node.get(key) or []:
                fields_to_leaf(sub, out)
        for key in ("items", "additionalProperties"):
            fields_to_leaf(node.get(key), out)
    return out


def object_branch(node):
    if isinstance(node, dict) and isinstance(node.get("properties"), dict):
        return node
    for sub in (node or {}).get("anyOf") or (node or {}).get("oneOf") or []:
        found = object_branch(sub)
        if found:
            return found
    return None


def refused(s, tool, args, place, what):
    r = s.call(tool["name"], args, place)
    text = text_of(r)
    if not r.get("isError"):
        raise Red(f"{what}: tools/call {tool['name']} with {json.dumps(args)[:200]} was not refused: {json.dumps(r.get('structuredContent'))[:300]}")
    if not text.startswith("host.door_frame:"):
        raise Red(f"{what}: the refusal is not host.door_frame: {text[:300]}")
    if MARK not in text:
        raise Red(f"{what}: the refusal names no fields the form wants: {text[:400]}")
    try:
        wants = json.loads(text.split(MARK, 1)[1])
    except ValueError as e:
        raise Red(f"{what}: what the refusal says the form wants does not read as one schema ({e}): {text[:400]}")
    return text, wants


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", required=True)
    ap.add_argument("--place", default="")
    ap.add_argument("--person", default="")
    ap.add_argument("command", nargs=argparse.REMAINDER)
    o = ap.parse_args()
    command = o.command[1:] if o.command[:1] == ["--"] else o.command
    s = Session(whole_view(command))
    try:
        place = json.loads(o.place) if o.place else None
        base = json.loads(o.base)
        tools = opened(s)
        tool = tool_of(tools, VERB)
        form = tool["inputSchema"]["properties"]["args"]
        after = object_branch((form.get("properties") or {}).get(NESTED))
        if not after:
            raise Red(f"tool {tool['name']}: its schema shows no nested form at {NESTED}: {json.dumps(form)[:300]}")
        nested = sorted(fields_to_leaf(after, set()))
        own = sorted((form.get("properties") or {}).keys())

        # 2. a text where the nested form is wanted
        text1, wants1 = refused(s, tool, dict(base, **{NESTED: GIVEN}), place, f"a text where {NESTED}'s form is wanted")
        unnamed = [f for f in nested if f'"{f}"' not in text1.split(MARK, 1)[1]]
        if unnamed:
            raise Red(f"the refusal of a text at {NESTED} does not name the fields {', '.join(unnamed)} of its form: {text1[:400]}")
        if any(word in text1 for word in GIVEN.split() if len(word) > 3):
            raise Red(f"the refusal of a text at {NESTED} quotes the text the call gave: {text1[:400]}")
        got1 = object_branch(wants1)
        if not got1 or sorted(got1["properties"]) != sorted(after["properties"]):
            raise Red(f"the refusal of a text at {NESTED} wants not the fields of {NESTED}'s form ({', '.join(sorted(after['properties']))}): {json.dumps(wants1)[:300]}")

        # 3. a field the form does not have
        text2, wants2 = refused(s, tool, dict(base, since_turn=3), place, "a field the form does not have")
        if "since_turn" not in text2.split(MARK, 1)[0]:
            raise Red(f"the refusal of an unknown field does not name it: {text2[:300]}")
        unnamed = [f for f in own if f'"{f}"' not in text2.split(MARK, 1)[1]]
        if unnamed:
            raise Red(f"the refusal of an unknown field does not name the form's fields {', '.join(unnamed)}: {text2[:400]}")

        # 4. the call made again from what the refusals named
        top = object_branch(wants2) or {}
        named = sorted(top.get("properties") or {})
        if NESTED not in named or sorted(named) != sorted(own):
            raise Red(f"the refusal of an unknown field names not the form's fields {', '.join(own)}: {json.dumps(wants2)[:300]}")

        def by_kind(node):
            for sub in [node] + list(node.get("anyOf") or []) + list(node.get("oneOf") or []):
                if isinstance(sub, dict) and sub.get("enum"):
                    return sub["enum"][0]
                if isinstance(sub, dict) and sub.get("type") == "integer":
                    return max(1, sub.get("minimum") or 0)
            return None

        # a field the refusal says may be left out is left empty; a required one is filled by its kind
        required1 = got1.get("required") or []
        made_after = {name: (by_kind(sub) if name in required1 else None) for name, sub in got1["properties"].items()}
        missing = [name for name in named if name != NESTED and name not in base]
        if missing:
            raise Red(f"the refusal named fields the check holds no value of: {', '.join(missing)}")
        args = {name: (made_after if name == NESTED else base[name]) for name in named}
        r = s.call(tool["name"], args, place)
        made = r.get("structuredContent") or {}
        # taken: the door carried it and the Gate answered it as the seat (done, or held for the Owner by the Gate's
        # own rule for this Grant), not a refusal
        if r.get("isError") or made.get("answer") not in ("done", "held"):
            raise Red(f"the call made again from what the refusals named, {json.dumps(args)[:200]}, was not taken: {text_of(r)[:300]}")
        actor = ((made.get("receipt") or {}).get("actor") or {}).get("id")
        if o.person and actor != o.person:
            raise Red(f"the call made again was answered as {actor}, not as the seat {o.person}")
        line = (f"{VERB} with a text at {NESTED} refused host.door_frame naming {NESTED}'s fields {', '.join(nested)}; "
                f"the unknown field since_turn refused host.door_frame naming the form's fields {', '.join(own)}; "
                f"made again from them with {NESTED} {json.dumps(made_after, separators=(',', ':'))}, taken: the Gate answered {made.get('answer')} as the seat")
        print(json.dumps({"ok": True, "line": line}))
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
