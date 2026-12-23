#!/usr/bin/env python3
"""seat_kits_client.py: the MCP client of tools/m3/seat_kits.sh (row seat-kit-codex-and-grok). It reads the MCP entry of a
seat's kit from the TOML file the harness reads (--toml: [mcp_servers.oneiron] with command, args and env, as Codex and
Grok read it), starts that command with that environment and nothing else of the caller's but PATH, and speaks MCP to it
as a harness does: initialize, tools/list, then people_read at the seat's place (--place), whose receipt must name the
seat's person (--person) as its actor. One JSON object on standard output: {"ok": true, "tools": <n>, "actor": <id>} or
{"ok": false, "why": the first answer that was not the expected one}. Exit 0 or 1."""
import argparse
import json
import os
import sys
import tomllib

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "m2"))
from mcp_client import Red, Session, whole, whole_view  # noqa: E402


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--toml", required=True)
    a.add_argument("--person", required=True)
    a.add_argument("--place", required=True)
    o = a.parse_args()
    s = None
    try:
        with open(o.toml, "rb") as f:
            entry = tomllib.load(f)["mcp_servers"]["oneiron"]
        command = [entry["command"]] + list(entry.get("args", []))
        env = {"PATH": "/usr/bin:/bin", **{k: str(v) for k, v in (entry.get("env") or {}).items()}}
        os.environ.clear()
        os.environ.update(env)
        s = Session(whole_view(command), 60)
        r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "seat-kits", "version": "1"}})
        if "tools" not in ((r.get("result") or {}).get("capabilities") or {}):
            raise Red(f"initialize was not answered with the tools capability: {json.dumps(r)[:300]}")
        s.send("notifications/initialized", notify=True)
        r = s.send("tools/list")
        if "error" in r:
            raise Red(f"tools/list was refused: {json.dumps(r['error'])[:300]}")
        names = [t["name"] for t in r["result"]["tools"]]
        if "people_read" not in names:
            raise Red(f"tools/list names {len(names)} tools and not people_read: {', '.join(names)[:300]}")
        r = s.call("people_read", None, json.loads(o.place))
        if r.get("isError"):
            raise Red(f"people_read came back as an error: {r['content'][0]['text'][:300]}")
        actor = (whole(s, r, "people_read").get("receipt") or {}).get("actor") or {}
        if actor.get("id") != o.person:
            raise Red(f"people_read was answered as {json.dumps(actor)}, not the seat's person {o.person}")
        print(json.dumps({"ok": True, "tools": len(names), "actor": actor["id"]}))
        return 0
    except (Red, OSError, KeyError, ValueError, tomllib.TOMLDecodeError) as e:
        print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}" if not isinstance(e, Red) else str(e)}))
        return 1
    finally:
        if s is not None:
            s.close()


if __name__ == "__main__":
    sys.exit(main())
