#!/usr/bin/env python3
"""sessions_mcp_kit.py: write one note through the MCP config tools/m2/attach.sh actually prints.

The harness starts the server from that JSON as given: command, args and env, in a clean environment. The kit's env has
ONEIRON_DOOR, ONEIRON_PLACE and ONEIRON_REPLY_BUDGET, and no ONEIRON_SESSION. One note is written as the seat.
One JSON object on stdout: {"note": <id>} or {"why": <the first answer not expected>}. Exit 0 or 1.
  python3 -I sessions_mcp_kit.py --config <the printed MCP config> --person <id> --title <t> --text <x> --out <file>
"""
import argparse, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import mcp_client  # noqa: E402
from mcp_client import Red, Session, opened  # noqa: E402

mcp_client.NEEDED = ["notes_create"]


def note(title, text):
    return {"kind": "observation", "title": title, "text": text, "tags": [], "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            "source": "Observed", "written_from": [], "origin": None}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", required=True)
    ap.add_argument("--person", required=True)
    ap.add_argument("--title", required=True)
    ap.add_argument("--text", required=True)
    ap.add_argument("--out", required=True)
    o = ap.parse_args()
    c = json.loads(o.config)["mcpServers"]["oneiron"]
    # exactly how a harness starts a server from this config: a clean env and the config's own env, nothing else
    cmd = ["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in (c.get("env") or {}).items()] + [c["command"]] + c["args"]
    try:
        s = Session(cmd, 120)
        try:
            opened(s, "A")
            made = s.done("notes_create", note(o.title, o.text), None, o.person)
            json.dump({"note": made["note"]}, open(o.out, "w"))
        finally:
            s.close()
    except Red as e:
        print(json.dumps({"why": str(e)}))
        sys.exit(1)
    except Exception as e:
        print(json.dumps({"why": f"{type(e).__name__}: {e}"}))
        sys.exit(1)
    print(json.dumps({"note": json.load(open(o.out))["note"]}))


if __name__ == "__main__":
    main()
