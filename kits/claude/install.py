"""Install native Claude Code capture from attach.sh's saved company kit."""

import argparse
import json
import os
from pathlib import Path
import re
import shlex
import sys


# These small adapters travel with the registration. No dependency on a checkout
# at hook time, and no shell code from the kit (including its bash -c) is run.
SSH = """import os, shlex, sys
host, *words = sys.argv[1:]
session = os.environ.get("ONEIRON_SESSION")
if session:
    words.insert(0, "ONEIRON_SESSION=" + session)
os.execvp("ssh", ["ssh", "-o", "BatchMode=yes", host, shlex.join(["env", *words])])"""

FAILURE = """import json, subprocess, sys
session = json.load(sys.stdin)["session_id"]
if not isinstance(session, str) or not session.strip():
    sys.exit("StopFailure needs a session_id")
end = {"session_id": session, "unread": "Claude Code reported StopFailure"}
sys.exit(subprocess.run(sys.argv[1:], input=json.dumps(end).encode()).returncode)"""


def unique(pairs):
    result = {}
    for name, value in pairs:
        if name in result:
            raise ValueError("duplicate binding or JSON key")
        result[name] = value
    return result


def assignments(words):
    return unique(word.split("=", 1) for word in words)


def read_kit(path):
    entries = []
    exports = []
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line.startswith("{"):
            data = json.loads(line, object_pairs_hook=unique)
            if "oneiron" in data.get("mcpServers", {}):
                entries.append(data["mcpServers"]["oneiron"])
        elif line.startswith("export "):
            exports.extend(w for w in shlex.split(line)[1:] if w.startswith("ONEIRON_"))

    # The company kit has exactly two entries, local then far. They and
    # the hooks must name the same seat, even when installing only one form.
    local, far = entries
    hooks = assignments(exports)
    program = local["command"]
    args = ["--as", hooks["ONEIRON_AS"], "mcp"]
    common = {key: hooks[key] for key in ("ONEIRON_DOOR", "ONEIRON_PLACE", "ONEIRON_ROOM",
                                         "ONEIRON_HARNESS", "ONEIRON_MODEL")}
    allowed = common.keys() | {"ONEIRON_AS", "ONEIRON_TABLE"}
    if hooks.keys() - allowed or hooks["ONEIRON_HARNESS"] != "claude-code":
        raise ValueError("expected Claude Code hook variables")
    if not os.path.isabs(program) or not all(v and v.isprintable() for v in [program, *hooks.values()]):
        raise ValueError("invalid program or hook binding")
    budget = local["env"]["ONEIRON_REPLY_BUDGET"]
    env = dict(common, ONEIRON_REPLY_BUDGET=budget)
    if not budget.isdecimal() or local != {"command": program, "args": args, "env": env}:
        raise ValueError("local MCP and hook bindings disagree")
    return program, hooks, local, far_host(far, local)


def far_host(far, local):
    flag, _, ssh, option, batch, host, *remote = far["args"]
    if far["command"] != "bash" or (flag, ssh, option, batch) != ("-c", "ssh", "-o", "BatchMode=yes"):
        raise ValueError("expected the ssh MCP entry")
    if not re.fullmatch(r"[\w.][\w.@:-]*", host):
        raise ValueError("invalid ssh host")
    words = shlex.split(" ".join(remote))
    if words[-4:] != [local["command"], *local["args"]] or assignments(words[:-4]) != local["env"]:
        raise ValueError("far and local MCP bindings disagree")
    return host


def command(host, env, *args):
    run = ["python3", "-I", "-c", SSH, host] if host else ["env"]
    return [*run, *(f"{k}={v}" for k, v in env.items()), *args]


def add_hook(hooks, event, words):
    group = {"hooks": [{"type": "command", "command": "exec " + shlex.join(words)}]}
    groups = hooks.setdefault(event, [])
    if groups.count(group) > 1:
        raise ValueError(f"duplicate Oneiron {event} hook")
    for existing in groups:
        if existing == group:
            continue
        for hook in existing["hooks"]:
            cmd = hook.get("command", "")
            if ("ONEIRON_DOOR=" in cmd or "oneiron" in cmd) and re.search(r"\bhook\s+(start|end)\b", cmd):
                raise ValueError(f"conflicting Oneiron {event} hook")
    if group not in groups:
        groups.append(group)


def config(path):
    if not path.exists():
        return {}
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)


def destination(root, *parts):
    for part in parts:
        root = root / part
        if root.is_symlink():
            raise ValueError(f"refusing to install through a symlink: {root}")
    return root


def write(path, content):
    if not path.exists() or path.read_bytes() != content:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)


def install(kit, seat, mode):
    if not seat.is_dir():
        raise ValueError("--seat must name an existing copy")
    home = Path(os.environ["HOME"])
    skill = destination(home, ".claude", "skills", "oneiron", "SKILL.md")
    mcp_path = destination(seat, ".mcp.json")
    settings_path = destination(seat, ".claude", "settings.json")
    settings = config(settings_path)
    for env in (os.environ, settings.get("env", {}),
                config(settings_path.with_name("settings.local.json")).get("env", {}),
                config(home / ".claude/settings.json").get("env", {})):
        if env.get("ONEIRON_CAPTURE_MODE") in ("bridge", "loop"):
            raise ValueError("bridge or loop capture already manages this seat")

    program, binding, server, host = read_kit(kit)
    if mode == "local":
        host = None
    else:
        run = command(host, server["env"], program, *server["args"])
        server = {"command": run[0], "args": run[1:]}
    mcp = config(mcp_path)
    servers = mcp.setdefault("mcpServers", {})
    if servers.setdefault("oneiron", server) != server:
        raise ValueError("conflicting Oneiron MCP registration")
    hooks = settings.setdefault("hooks", {})
    run = command(host, binding, program, "hook")
    add_hook(hooks, "UserPromptSubmit", [*run, "start"])
    add_hook(hooks, "Stop", [*run, "end"])
    add_hook(hooks, "StopFailure", ["python3", "-I", "-c", FAILURE, *run, "end"])

    # Check all bindings and existing registrations before changing any file.
    write(skill, Path(__file__).with_name("SKILL.md").read_bytes())
    for path, data in ((mcp_path, mcp), (settings_path, settings)):
        write(path, (json.dumps(data, indent=2) + "\n").encode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", required=True, type=Path)
    parser.add_argument("--seat", required=True, type=Path)
    parser.add_argument("--mode", required=True, choices=("local", "far"))
    try:
        install(**vars(parser.parse_args()))
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        sys.exit(f"Oneiron Claude install: {error}")
