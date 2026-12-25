"""Install native Claude Code capture from attach.sh's saved company kit."""

import argparse
import hashlib
from itertools import takewhile
import json
import os
from pathlib import Path
import re
import shlex
import sys


# These small adapters travel with the registration. No dependency on a checkout
# at hook time, and no shell code from the kit (including its bash -c) is run.
# Default ssh first-answer knobs; each is an install option (0 omits that option).
DEFAULT_CONNECT_TIMEOUT = 10
DEFAULT_SERVER_ALIVE_INTERVAL = 5
DEFAULT_SERVER_ALIVE_COUNT_MAX = 3


def ssh_limits(
    connect_timeout=DEFAULT_CONNECT_TIMEOUT,
    server_alive_interval=DEFAULT_SERVER_ALIVE_INTERVAL,
    server_alive_count_max=DEFAULT_SERVER_ALIVE_COUNT_MAX,
):
    parts = []
    for name, value in (
        ("ConnectTimeout", connect_timeout),
        ("ServerAliveInterval", server_alive_interval),
        ("ServerAliveCountMax", server_alive_count_max),
    ):
        if value is None or value == 0:
            continue
        if not isinstance(value, int) or isinstance(value, bool) or value < 0:
            raise ValueError(f"{name} must be a non-negative integer")
        parts.append(f'"-o", "{name}={value}", ')
    return "".join(parts)


def ssh_adapter(
    connect_timeout=DEFAULT_CONNECT_TIMEOUT,
    server_alive_interval=DEFAULT_SERVER_ALIVE_INTERVAL,
    server_alive_count_max=DEFAULT_SERVER_ALIVE_COUNT_MAX,
):
    limits = ssh_limits(connect_timeout, server_alive_interval, server_alive_count_max)
    return (
        "import os, shlex, sys\n"
        "host, *words = sys.argv[1:]\n"
        'session = os.environ.get("ONEIRON_SESSION")\n'
        "if session:\n"
        '    words.insert(0, "ONEIRON_SESSION=" + session)\n'
        f'os.execvp("ssh", ["ssh", "-o", "BatchMode=yes", {limits}host, shlex.join(["env", *words])])'
    )


LIMITS = ssh_limits()
SSH = ssh_adapter()
# Earlier kits wrote the adapter without limits; the pattern matches any kit adapter written by ssh_adapter().
ADAPTERS = (SSH, ssh_adapter(0, 0, 0))
_SSH_ADAPTER_RE = re.compile(
    r'^import os, shlex, sys\n'
    r'host, \*words = sys\.argv\[1:\]\n'
    r'session = os\.environ\.get\("ONEIRON_SESSION"\)\n'
    r'if session:\n'
    r'    words\.insert\(0, "ONEIRON_SESSION=" \+ session\)\n'
    r'os\.execvp\("ssh", \["ssh", "-o", "BatchMode=yes", '
    r'(?:"-o", "ConnectTimeout=\d+", )?'
    r'(?:"-o", "ServerAliveInterval=\d+", )?'
    r'(?:"-o", "ServerAliveCountMax=\d+", )?'
    r'host, shlex\.join\(\["env", \*words\]\)\]\)$'
)

# In a far hook it stands before the ssh: it reads the session's log here, where Claude Code writes it, and hands its
# bytes over with the event. Its text is the file's after the lines that say what it is.
EVENT = (Path(__file__).resolve().parents[2] / "tools/m2/session_event.py").read_text(encoding="utf-8").split('"""\n', 1)[1]

# Of a failure it passes on the session, and where its log lies: never what the failure says.
FAILURE = """import json, subprocess, sys
event = json.load(sys.stdin)
session = event["session_id"]
if not isinstance(session, str) or not session.strip():
    sys.exit("StopFailure needs a session_id")
end = {"session_id": session, "unread": "Claude Code reported StopFailure"}
if event.get("transcript_path"):
    end["session_log"] = event["transcript_path"]
sys.exit(subprocess.run(sys.argv[1:], input=json.dumps(end).encode()).returncode)"""
# Earlier kits passed on the session alone. It is known only to be replaced.
OLD_FAILURE = """import json, subprocess, sys
session = json.load(sys.stdin)["session_id"]
if not isinstance(session, str) or not session.strip():
    sys.exit("StopFailure needs a session_id")
end = {"session_id": session, "unread": "Claude Code reported StopFailure"}
sys.exit(subprocess.run(sys.argv[1:], input=json.dumps(end).encode()).returncode)"""
# Earlier shipped session_event.py texts (by SHA-256) recognized only so reinstall replaces them.
OLD_EVENTS = (
    "e191bbe5a148eaebbe0143e3224adaaf9a828fa26f866fabda08d2a1386c5a33",
    "39bc8a9c339ad6dde7e2bbc198a3be30c2ad79e2370d7002e33518209bcd8215",
    "f2814c28b6090448c581dd97adac819590fc7ab4d3de3fe2880db7509c0f8d83",
    "caef684fe832fb67a9a7e3b0e9a123c9bf4be0a1091013e8184e52e63bcc975b",
    "f8e217a17e66292b3dfe783255d6f035aec89c16042e997f52c61cba884a3098",
)
# The adapters that stand before a hook's own words.
BEFORE = (EVENT, FAILURE, OLD_FAILURE)

# Entries that agree on these are one seat's, whatever program, model or budget they name.
SEAT = ("ONEIRON_AS", "ONEIRON_DOOR", "ONEIRON_PLACE", "ONEIRON_ROOM")

ENV = ("env", "/usr/bin/env")
SHELLS = ("sh", "bash", "dash", "zsh")
# These never run their words, so Oneiron's name is data to them.
PRINTS = ("echo", "printf", "grep", "logger", "test", "[")
# What may stand before a command and leaves its first word the program.
LEAD = re.compile(r"(?:(?:/usr/bin/)?env|exec|if|then|elif|else|while|until|do|!|\{)\Z|[A-Za-z_]\w*=")

# Shell text is blanks, comments, redirections, words (a pipe is kept as one) and what ends a command.
# The rest we can't read: an open quote, a heredoc, arithmetic, a substitution with quotes of its own, or
# what only some shells know, as &> is.
WORD = r"""(?:[^ \t\n;&|()<>'"`$\\]|\\.|'[^']*'|\$\{\w+\}|\$(?!['"{(\[])""" \
       r"""|"(?:[^"`$\\]|\\.|\$\{\w+\}|\$(?![{(\[]))*")+"""
SHELL = re.compile(r"(?:[ \t]|\\\n)+|#[^\n]*"
                   rf"|(?P<redirect>[0-9]*(?:[<>]&|>[>|]|<>|[<>])[ \t]*{WORD})"
                   rf"|(?P<end>\|\||[;)\n]|&(?!>)|\((?!\())|(?P<word>\||{WORD})|(?P<unread>.)", re.DOTALL)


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


def command(host, env, *args, adapter=SSH):
    run = ["python3", "-I", "-c", adapter, host] if host else ["env"]
    return [*run, *(f"{k}={v}" for k, v in env.items()), *args]


def hook_group(words):
    return {"hooks": [{"type": "command", "command": "exec " + shlex.join(words)}]}


def unquote(word):
    """A shell word as its program gets it, but for its variables."""
    def value(piece):
        single, double, escaped = piece.groups("")
        return single + re.sub(r'\\(?:\n|([$`"\\]))', r"\1", double) + escaped
    return re.sub(r"""\\\n|'([^']*)'|"((?:[^"\\]|\\.)*)"|\\(.)""", value, word, flags=re.DOTALL)


def shell_commands(text):
    """The words of each command in shell text, its redirections last. ValueError if we can't read it."""
    commands = [([], [])]
    for token in SHELL.finditer(text):
        kind = token.lastgroup
        if kind == "unread":
            raise ValueError("shell text that we can't read")
        if kind == "end":
            commands.append(([], []))
        elif kind:
            words, redirects = commands[-1]
            (words if kind == "word" else redirects).append(unquote(token[0]))
    return [words + redirects for words, redirects in commands]


def split_bindings(words):
    named = list(takewhile(lambda word: re.match(r"[A-Za-z_][A-Za-z_0-9]*=", word), words))
    return named, words[len(named):]


def invocation(line):
    """Unwrap the kit's commands without executing any of them."""
    host, named = None, []
    if isinstance(line, str):
        (words,) = shell_commands(line.strip(" \t\n"))  # More than one command proves no seat.
        named, words = split_bindings(words)
        if words[:1] == ["exec"]:
            words = words[1:]
    else:
        words = line  # Direct argv starts with a program, even if its path contains '='.
    while words:
        if words[0] in ENV:
            bindings, words = split_bindings(words[1:])
            named.extend(bindings)
        elif words[:3] == ["python3", "-I", "-c"] and words[3:4] and (
            words[3] in BEFORE or hashlib.sha256(words[3].encode()).hexdigest() in OLD_EVENTS
        ):
            words = words[4:]
        elif words[:3] == ["python3", "-I", "-c"] and len(words) >= 5 and (words[3] in ADAPTERS or _SSH_ADAPTER_RE.fullmatch(words[3])):
            host = words[4]
            named, words = split_bindings(words[5:])
        else:
            break
    return host, named, words


def is_oneiron(words, program):
    return bool(words) and (words[0] == program or os.path.basename(words[0]) == "oneiron")


def bare(text):
    """Without the quotes and escapes that another shell or program may still take off."""
    return re.sub(r"\\\n|['\"\\]", "", text)


def live(line):
    """Each command of shell text or of a direct argv, but for the words that are only data.

    Any program may run the words after it. What PRINTS get is data, unless a pipe may take it to a shell.
    """
    commands = shell_commands(line) if isinstance(line, str) else [line]
    piped = any("|" in words for words in commands)
    for words in commands:
        lead = list(takewhile(LEAD.match, words))
        run = words[len(lead):]
        tool = os.path.basename(run[0]) if run and not piped else None
        if tool in PRINTS:
            continue
        if tool in SHELLS and run[1:2] in (["-c"], ["-lc"]) and run[2:]:
            yield from live(run[2])
            words = lead + run[3:]
        yield bare("\0".join(words))


def invokes(line, program, verb):
    """Recognize more forms than we can prove safe to replace, regardless of action.

    What names Oneiron and the verb counts if we can't read it, or if a variable may be either of them.
    """
    if not isinstance(line, str):
        line = [str(word) for word in line or ()]
    oneiron = rf"(?:oneiron[\w.-]*|{re.escape(bare(program))})"
    text = bare(line if isinstance(line, str) else "\0".join(line))
    if not (re.search(oneiron, text, re.I) and re.search(rf"\b{verb}\b", text)):
        return False
    gap = r"[\s\0,}\])]+"
    key = rf"{gap}(?:--as[^\s\0]*{gap}[^\0]*?{gap})?"
    verb += r"(?![\w./-])"
    run = re.compile(rf"{oneiron}{key}(?:{verb}|\$)|\$\{{?\w+{key}{verb}", re.I)
    try:
        return any(run.search(command) for command in live(line))
    except ValueError:
        return True


def seat_of(line, env, program):
    """The ssh host, if any, and the SEAT values that an Oneiron command line acts with.

    The line is shell text or words: what this kit writes or wrote, or a form of
    docs/ops/attach.md. Any other is a ValueError, for it proves no seat.
    """
    host, named, words = invocation(line)
    if not is_oneiron(words, program):
        raise ValueError("not a known Oneiron executable")
    if host is not None:
        env = {}  # ssh leaves Claude Code's env behind
    env = {**env, **assignments(named)}
    verb = words[1:]
    if verb[:1] == ["--as"]:
        _, env["ONEIRON_AS"], *verb = verb
    if verb not in (["mcp"], ["mcp", "--full"], ["hook", "start"], ["hook", "end"], ["hook", "compact"]):
        raise ValueError("not a known Oneiron command line")
    return host, [env.get(key) for key in SEAT]


def claim(name, line, env, mine, program):
    """Refuse an Oneiron entry unless it is provably this seat's, here or at the kit's host."""
    try:
        host, seat = seat_of(line, env, program)
    except ValueError:
        host = seat = None
    if seat != mine[1] or host not in (None, mine[0]):
        raise ValueError(f"conflicting Oneiron {name}")


def set_hooks(hooks, kit, env, mine, program):
    """Replace this seat's Oneiron hooks, in every event, by the kit's one group an event.

    A group goes where the first it replaces stood, else last. Other hooks stay as they are.
    """
    for event in {**hooks, **kit}:
        ours = [kit[event]] if event in kit else []
        groups = []
        for group in hooks.get(event, []):
            others = []
            for hook in group.get("hooks", []):
                line = hook.get("command", "")
                if "args" in hook:  # A hook with args runs without a shell.
                    line = [line, *hook["args"]]
                if invokes(line, program, "hook"):
                    claim(f"{event} hook", line, env, mine, program)
                else:
                    others.append(hook)
            if others == group.get("hooks", []):
                groups.append(group)
                continue
            groups += ours
            ours = []
            if others:
                groups.append({**group, "hooks": others})
        hooks[event] = groups + ours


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


def install(
    kit,
    seat,
    mode,
    ssh_connect_timeout=DEFAULT_CONNECT_TIMEOUT,
    ssh_server_alive_interval=DEFAULT_SERVER_ALIVE_INTERVAL,
    ssh_server_alive_count_max=DEFAULT_SERVER_ALIVE_COUNT_MAX,
):
    if not seat.is_dir():
        raise ValueError("--seat must name an existing copy")
    home = Path(os.environ["HOME"])
    skill = destination(home, ".claude", "skills", "oneiron", "SKILL.md")
    mcp_path = destination(seat, ".mcp.json")
    settings_path = destination(seat, ".claude", "settings.json")
    settings = config(settings_path)
    # In Claude Code's order, where the last to name a variable wins.
    envs = [config(home / ".claude/settings.json").get("env", {}), settings.get("env", {}),
            config(settings_path.with_name("settings.local.json")).get("env", {})]
    for env in (os.environ, *envs):
        if env.get("ONEIRON_CAPTURE_MODE") in ("bridge", "loop"):
            raise ValueError("bridge or loop capture already manages this seat")
    inherited = {key: value for env in envs for key, value in env.items()}

    program, binding, server, host = read_kit(kit)
    mine = host, [binding[key] for key in SEAT]
    adapter = ssh_adapter(
        ssh_connect_timeout,
        ssh_server_alive_interval,
        ssh_server_alive_count_max,
    )
    if mode == "local":
        host = None
    else:
        run = command(host, server["env"], program, *server["args"], adapter=adapter)
        server = {"command": run[0], "args": run[1:]}
    mcp = config(mcp_path)
    servers = mcp.setdefault("mcpServers", {})
    for name, old in servers.items():
        line = [old.get("command", ""), *old.get("args", [])]
        if name == "oneiron" or invokes(line, program, "mcp"):
            claim("MCP registration", line, {**inherited, **old.get("env", {})}, mine, program)
    servers["oneiron"] = server
    run = command(host, binding, program, "hook", adapter=adapter)
    if host:
        run = ["python3", "-I", "-c", EVENT, *run]
    set_hooks(settings.setdefault("hooks", {}), {
        "UserPromptSubmit": hook_group([*run, "start"]),
        "Stop": hook_group([*run, "end"]),
        "StopFailure": hook_group(["python3", "-I", "-c", FAILURE, *run, "end"]),
        "SessionStart": {"matcher": "compact", **hook_group([*run, "compact"])},
    }, inherited, mine, program)

    # Check all bindings and existing registrations before changing any file.
    write(skill, Path(__file__).with_name("SKILL.md").read_bytes())
    for path, data in ((mcp_path, mcp), (settings_path, settings)):
        write(path, (json.dumps(data, indent=2) + "\n").encode())


def _non_negative_int(raw):
    value = int(raw)
    if value < 0:
        raise argparse.ArgumentTypeError("must be >= 0")
    return value


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", required=True, type=Path)
    parser.add_argument("--seat", required=True, type=Path)
    parser.add_argument("--mode", required=True, choices=("local", "far"))
    parser.add_argument("--ssh-connect-timeout", type=_non_negative_int, default=DEFAULT_CONNECT_TIMEOUT)
    parser.add_argument("--ssh-server-alive-interval", type=_non_negative_int, default=DEFAULT_SERVER_ALIVE_INTERVAL)
    parser.add_argument("--ssh-server-alive-count-max", type=_non_negative_int, default=DEFAULT_SERVER_ALIVE_COUNT_MAX)
    try:
        install(**vars(parser.parse_args()))
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        sys.exit(f"Oneiron Claude install: {error}")
