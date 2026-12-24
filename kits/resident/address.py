"""Resident address records, durable cutover journal, staged publication, and kit rendering.

This module owns the local filesystem representation of a resident's or company's
live address beside a vault:
  - `lead-<name>.made` and optional `carrier-<name>.made` records
  - `places` and `rooms` indexes beside the vault
  - active kits (`.oneiron/kit.txt` under `new_seat`, `attach-<name>*.txt` beside the vault)
  - private move journal (`.rehome/lead-<name>.move.json`) and crash-safe staged publication

Never reads private key bytes; only references key folder paths.
"""

from __future__ import annotations

from dataclasses import dataclass, field
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import socket
from typing import Any


PLACE_AXES = ("world", "facet", "relationship", "project")

DEFAULT_SSH_CONNECT_TIMEOUT = 10
DEFAULT_SSH_SERVER_ALIVE_INTERVAL: int | None = None
DEFAULT_SSH_SERVER_ALIVE_COUNT_MAX: int | None = None


def ssh_limit_options(
    *,
    connect_timeout: int | None = DEFAULT_SSH_CONNECT_TIMEOUT,
    server_alive_interval: int | None = DEFAULT_SSH_SERVER_ALIVE_INTERVAL,
    server_alive_count_max: int | None = DEFAULT_SSH_SERVER_ALIVE_COUNT_MAX,
) -> list[str]:
    opts: list[str] = []
    for name, value in (
        ("ConnectTimeout", connect_timeout),
        ("ServerAliveInterval", server_alive_interval),
        ("ServerAliveCountMax", server_alive_count_max),
    ):
        if value is None or value <= 0:
            continue
        opts.extend(["-o", f"{name}={value}"])
    return opts
HEX_ID_RE = re.compile(r"^[0-9a-f]{66}$")

# Record keys whose first whitespace-separated token is a vault note or turn id.
ID_LIST_KEYS = ("carried", "handover", "nohandover", "held", "went_back")

# The Antigravity hook adapter of a kit rendered here (no single quotes in it): a shorter one of its own, and NOT the text
# of M2_ANTIGRAVITY_HOOK that tools/m2/attach.sh prints. Its end hands `hook end` what was asked and said and nothing more:
# no `exchange_parts` (a turn's calls and what came back) and no word of where the conversation's log lies (the far hook
# line below takes no log along). Its start answers `injectSteps` in that one's form, which agy took in every real start
# (row the-agy-adapter-reads-the-whole-log-in-step-order): a top-level `systemMessage` is no field agy's docs list.
ANTIGRAVITY_HOOK_ADAPTER = (
    "import json, subprocess, sys\n"
    'event, run = sys.argv[1], sys.argv[2:] + ["hook", sys.argv[1]]\n'
    "hook = json.load(sys.stdin)\n"
    'asked, said, session = hook.get("lastUserInput") or "", [], hook.get("conversationId")\n'
    'if event == "start":\n'
    '    invocation, root = hook.get("invocationNum"), hook.get("rootConversationId")\n'
    "    first = invocation is None or (type(invocation) is int and invocation == 0)\n"
    "    if not first or (root is not None and root != session):\n"
    '        print("{}")\n'
    "        sys.exit(0)\n"
    '    recall = subprocess.run(run, input=json.dumps({"prompt": asked, "session_id": session}), '
    "stdout=subprocess.PIPE, text=True).stdout\n"
    '    print(json.dumps({"injectSteps": [{"systemMessage": {"systemMessage": recall}}]} if recall.strip() else {}))\n'
    "else:\n"
    '    path, unread = hook.get("transcriptPath"), None\n'
    "    if not path:\n"
    '        unread = "no transcript path in Stop hook"\n'
    "    else:\n"
    "        try:\n"
    '            with open(path, encoding="utf-8") as f:\n'
    "                for line in f:\n"
    "                    if not line.strip(): continue\n"
    "                    row = json.loads(line)\n"
    '                    kind = row.get("type")\n'
    '                    if kind == "USER_INPUT":\n'
    '                        asked, said = row.get("content") or asked, []\n'
    '                    elif kind == "PLANNER_RESPONSE" and row.get("content"):\n'
    '                        said.append(row["content"])\n'
    "        except (OSError, UnicodeError, ValueError) as e:\n"
    '            unread = f"could not read transcript {path}: {e}"\n'
    '    payload = {"session_id": session, "unread": unread} if unread else {"asked": asked, "said": "\\n".join(said), "session_id": session}\n'
    "    if unread:\n"
    '        sys.stderr.write(f"oneiron hook end: {unread}\\n")\n'
    "    subprocess.run(run, input=json.dumps(payload), text=True)\n"
    '    print("{}")'
)

ANSWER_TEMPLATE = (
    '{"placing":{"room":"@ROOM@","thread":"TURN","head":"TURN","answers":"MESSAGE",'
    '"addressed":[{"Person":"@PERSON@"}],"once_for":null,"continues":null,'
    '"regenerates":null,"started_session":null},"parts":[{"text":"ANSWER","quote":null}],'
    '"end":"Complete"}'
)

WRAPPER_TEMPLATE = """#!/usr/bin/env python3
# oneiron-seat: the wrapper of a seat's @KIND@ kit (tools/m2/attach.sh --harness @KIND@) around the harness's command. The
# task comes on the standard input. Before the command, hook start with the seat's key at the seats' side of the door
# gives the vault's recall (the rows given to the seat by name at the table among it) and opens the turn in the seat's
# room; the recall goes in front of the task on the command's standard input. After it, hook end keeps the turn in the
# room: what was asked and what the command said (its standard output, passed on whole). The command is the words after
# the wrapper's name, else the harness's own. What a hook says goes to the standard error and never stops the command.
# THE SSH FORM (SEAT's host: the vault's host, the kit's one parameter): both hooks run there through ssh, the seat's
# variables on ssh's command line, and act there as the seat. Each hook has its own time limit (LIMIT seconds; ssh's
# connect limit is shorter): a host not reached, or a hook not answered in time, ends that hook with one line on the
# standard error that names it, and the turn goes on without it, as with any failed hook.
import json, os, shlex, signal, subprocess, sys, uuid
SEAT = @SEAT@
LIMIT = 60
run = sys.argv[1:] or SEAT["harness"]
hook_env = dict(os.environ, **SEAT["env"])
session = os.environ.get("ONEIRON_SESSION") or "seat-" + uuid.uuid4().hex
task = sys.stdin.read()
def hook(event, said):
    host = SEAT.get("host")
    if host:
        far = "env " + " ".join(shlex.quote(f"{k}={v}") for k, v in SEAT["env"].items()) + " " + shlex.quote(SEAT["program"]) + " hook " + event
        line, env, where = ["ssh", "-o", "BatchMode=yes", *SEAT.get("ssh_options", ["-o", "ConnectTimeout=10"]), host, far], os.environ, f"the vault's host {host} through ssh"
    else:
        line, env, where = [SEAT["program"], "hook", event], hook_env, "the vault"
    try:
        p = subprocess.Popen(line, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env, text=True, start_new_session=True)
    except OSError as e:
        sys.stderr.write(f"oneiron-seat: hook {event} did not run ({e}); the turn goes on without it\\n")
        return ""
    try:
        out, err = p.communicate(json.dumps(said), timeout=LIMIT)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.communicate()
        sys.stderr.write(f"oneiron-seat: hook {event}: {where} did not answer within the hook's time limit of {LIMIT} s; the turn goes on without it\\n")
        return ""
    sys.stderr.write(err)
    if host and p.returncode == 255:
        why = (err.strip().splitlines() or ["ssh gave no reason"])[-1]
        sys.stderr.write(f"oneiron-seat: hook {event}: the vault's host {host} was not reached through ssh ({why}); the turn goes on without it\\n")
        return ""
    return out
recall = hook("start", {"prompt": task, "session_id": session})
brief = recall.rstrip("\\n") + "\\n\\n" + task if recall.strip() else task
done = subprocess.run(run, input=brief, stdout=subprocess.PIPE, env=dict(os.environ, ONEIRON_SESSION=session), text=True)
sys.stdout.write(done.stdout)
sys.stdout.flush()
sys.stderr.write(hook("end", {"asked": task, "said": done.stdout, "session_id": session}))
sys.exit(done.returncode)"""


class AddressError(RuntimeError):
    """Raised when an address record, kit, or staged publication is invalid."""


# --- Place normalization ----------------------------------------------------------------------


def _normalize_axis(axis: object, name: str) -> str | dict[str, str]:
    if axis == "Whole":
        return "Whole"
    if isinstance(axis, dict) and set(axis.keys()) == {"One"}:
        val = axis["One"]
        if isinstance(val, str) and val:
            return {"One": val}
    raise ValueError(f"invalid Place axis {name!r}: {axis!r}")


def normalize_place(raw: object) -> dict[str, Any]:
    """Validate and normalize a Place JSON string or dict into canonical axis order."""
    if isinstance(raw, str):
        try:
            raw = json.loads(raw)
        except json.JSONDecodeError as exc:
            raise ValueError(f"Place JSON does not decode: {exc}") from exc
    if not isinstance(raw, dict) or set(raw.keys()) != set(PLACE_AXES):
        raise ValueError(f"expected Place object with keys {PLACE_AXES}, got {raw!r}")
    world = raw["world"]
    if not isinstance(world, str) or not world:
        raise ValueError(f"invalid Place world: {world!r}")
    return {
        "world": world,
        "facet": _normalize_axis(raw["facet"], "facet"),
        "relationship": _normalize_axis(raw["relationship"], "relationship"),
        "project": _normalize_axis(raw["project"], "project"),
    }


def canonical_place_json(place: object) -> str:
    """Serialize a Place in canonical single-line JSON matching Rust's Place order."""
    norm = normalize_place(place)
    return json.dumps(norm, separators=(",", ":"), ensure_ascii=False)


def same_place(a: object, b: object) -> bool:
    try:
        return normalize_place(a) == normalize_place(b)
    except ValueError:
        return False


def place_inside(inner: object, outer: object) -> bool:
    i = normalize_place(inner)
    o = normalize_place(outer)
    if i["world"] != o["world"]:
        return False
    for axis in ("facet", "relationship", "project"):
        if o[axis] != "Whole" and i[axis] != o[axis]:
            return False
    return True


# --- Record parsing and translation -----------------------------------------------------------


@dataclass
class MadeRecord:
    path: Path
    lines: list[str]
    company: str
    person: str
    place: dict[str, Any]
    room: str
    project: str | None = None
    table: str | None = None
    old_seat: str | None = None
    new_seat: str | None = None
    memory_folders: list[str] = field(default_factory=list)
    moved_at: str | None = None
    work_place: dict[str, Any] | None = None
    work_room: str | None = None
    harness: str | None = None
    model: str | None = None
    grant: str | None = None
    key: str | None = None
    key_b: str | None = None
    referenced_ids: list[str] = field(default_factory=list)


def _last_field(lines: list[str], key: str) -> str | None:
    prefix = f"{key}="
    found: str | None = None
    for line in lines:
        if line.startswith(prefix):
            found = line[len(prefix) :]
    return found


def _all_fields(lines: list[str], key: str) -> list[str]:
    prefix = f"{key}="
    return [line[len(prefix) :] for line in lines if line.startswith(prefix)]


def parse_made(path: str | os.PathLike[str]) -> MadeRecord:
    """Parse a `lead-<name>.made` or `carrier-<name>.made` record."""
    rec_path = Path(path)
    if not rec_path.is_file():
        raise AddressError(f"record file does not exist: {rec_path}")
    text = rec_path.read_text(encoding="utf-8")
    lines = text.splitlines()

    company = _last_field(lines, "company")
    person = _last_field(lines, "person")
    place_raw = _last_field(lines, "place")
    room = _last_field(lines, "room")
    if not company or not person or not place_raw or not room:
        raise AddressError(
            f"record {rec_path} must define company=, person=, place=, and room="
        )
    if "/" in company or company in (".", ".."):
        raise AddressError(f"invalid company name in {rec_path}: {company!r}")

    place = normalize_place(place_raw)
    project = _last_field(lines, "project") or None
    table = _last_field(lines, "table") or None
    if table is not None:
        table = canonical_place_json(table)
    old_seat = _last_field(lines, "old_seat") or None
    new_seat = _last_field(lines, "new_seat") or None
    memory_folders = [v for v in _all_fields(lines, "memory_folder") if v]
    moved_at = _last_field(lines, "moved_at") or None

    work_place_raw = _last_field(lines, "work_place") or None
    work_place = normalize_place(work_place_raw) if work_place_raw else None
    work_room = _last_field(lines, "work_room") or None

    harness = _last_field(lines, "harness") or None
    model = _last_field(lines, "model") or None
    grant = _last_field(lines, "grant") or None
    key = _last_field(lines, "key") or None
    key_b = _last_field(lines, "key_b") or None

    refs: list[str] = []
    seen_refs: set[str] = set()
    for line in lines:
        k, sep, v = line.partition("=")
        if sep and k in ID_LIST_KEYS and v:
            tok = v.split(" ", 1)[0].strip()
            if HEX_ID_RE.match(tok) and tok not in seen_refs:
                seen_refs.add(tok)
                refs.append(tok)

    return MadeRecord(
        path=rec_path,
        lines=lines,
        company=company,
        person=person,
        place=place,
        room=room,
        project=project,
        table=table,
        old_seat=old_seat,
        new_seat=new_seat,
        memory_folders=memory_folders,
        moved_at=moved_at,
        work_place=work_place,
        work_room=work_room,
        harness=harness,
        model=model,
        grant=grant,
        key=key,
        key_b=key_b,
        referenced_ids=refs,
    )


def translate_made_lines(
    lines: list[str],
    *,
    new_place: dict[str, Any],
    new_room: str,
    new_project: str,
    id_map: dict[str, str],
    work_place: dict[str, Any] | None = None,
    work_room: str | None = None,
) -> list[str]:
    """Produce replacement `lead-<name>.made` lines with updated address and translated ids.

    Publishes `project=`, `place=`, and `room=` exactly once, keeps `company=`, `person=`,
    `table=`, `made_at=`, `old_seat=`, `new_seat=`, `memory_folder=`, `moved_at=`, and any
    other metadata, and translates already-carried/way-back/wake note and turn ids.
    """
    place_json = canonical_place_json(new_place)
    work_place_json = canonical_place_json(work_place) if work_place is not None else None

    out: list[str] = []
    emitted_project = False
    emitted_place = False
    emitted_room = False
    emitted_work_place = False
    emitted_work_room = False

    for line in lines:
        key, sep, val = line.partition("=")
        if not sep:
            out.append(line)
            continue

        if key == "project":
            if not emitted_project:
                out.append(f"project={new_project}")
                emitted_project = True
            continue
        if key == "place":
            if not emitted_project:
                out.append(f"project={new_project}")
                emitted_project = True
            if not emitted_place:
                out.append(f"place={place_json}")
                emitted_place = True
            continue
        if key == "room":
            if not emitted_room:
                out.append(f"room={new_room}")
                emitted_room = True
            continue
        if key == "work_place":
            if work_place_json is not None and not emitted_work_place:
                out.append(f"work_place={work_place_json}")
                emitted_work_place = True
            continue
        if key == "work_room":
            if work_room is not None and not emitted_work_room:
                out.append(f"work_room={work_room}")
                emitted_work_room = True
            continue

        if key in ID_LIST_KEYS and val:
            first_tok, sp, rest = val.partition(" ")
            mapped = id_map.get(first_tok, first_tok)
            new_val = f"{mapped}{sp}{rest}" if sp else mapped
            out.append(f"{key}={new_val}")
            continue

        out.append(line)

    if not emitted_project:
        out.append(f"project={new_project}")
    if not emitted_place:
        out.append(f"place={place_json}")
    if not emitted_room:
        out.append(f"room={new_room}")
    if work_place_json is not None and not emitted_work_place:
        out.append(f"work_place={work_place_json}")
    if work_room is not None and not emitted_work_room:
        out.append(f"work_room={work_room}")
    return out


def translate_carrier_lines(
    lines: list[str],
    *,
    new_place: dict[str, Any],
    new_room: str,
    new_grant: str | None = None,
) -> list[str]:
    """Produce replacement `carrier-<name>.made` lines keeping company/person/keys/made_at."""
    place_json = canonical_place_json(new_place)
    out: list[str] = []
    emitted_place = False
    emitted_room = False
    emitted_grant = False

    for line in lines:
        key, sep, _ = line.partition("=")
        if not sep:
            out.append(line)
            continue
        if key == "place":
            if not emitted_place:
                out.append(f"place={place_json}")
                emitted_place = True
            continue
        if key == "room":
            if not emitted_room:
                out.append(f"room={new_room}")
                emitted_room = True
            continue
        if key == "grant" and new_grant is not None:
            if not emitted_grant:
                out.append(f"grant={new_grant}")
                emitted_grant = True
            continue
        out.append(line)

    if new_grant is not None and not emitted_grant:
        out.append(f"grant={new_grant}")
    if not emitted_place:
        out.append(f"place={place_json}")
    if not emitted_room:
        out.append(f"room={new_room}")
    return out


def render_lines(lines: list[str]) -> str:
    return "\n".join(lines) + "\n" if lines else ""


# --- Kit metadata extraction and rendering ----------------------------------------------------


@dataclass
class KitMetadata:
    harness: str = "claude-code"
    model: str = "unknown"
    vault_host: str = ""
    exports: str = "-"
    host_a: str = ""
    host_b: str = "this machine"
    key_b: str = ""
    table: str = ""


def _clean_model(value: str | None) -> str:
    if isinstance(value, str) and value.strip() and value.isprintable():
        return value
    return "unknown"


def _parse_kit_text(text: str, meta: KitMetadata) -> None:
    lines = text.splitlines()
    for line in lines:
        s = line.strip()
        if not s:
            continue

        # Header line: "... made there (<key> on A (<host>) and <key_b> on B (<host_b>), B's key..."
        m_hdr = re.search(
            r"made there \((.+?) on A \(([^)]+)\) and (.+?) on B \(([^)]+)\), B's key",
            s,
        )
        if m_hdr:
            if not meta.host_a:
                meta.host_a = m_hdr.group(2)
            if not meta.key_b:
                meta.key_b = m_hdr.group(3)
            if meta.host_b == "this machine":
                meta.host_b = m_hdr.group(4)

        # Wrapper SEAT = {...}
        if s.startswith("SEAT = {"):
            try:
                seat = json.loads(s[len("SEAT = ") :])
            except ValueError:
                seat = None
            if isinstance(seat, dict):
                env = seat.get("env")
                if isinstance(env, dict):
                    if isinstance(env.get("ONEIRON_HARNESS"), str) and env["ONEIRON_HARNESS"]:
                        meta.harness = env["ONEIRON_HARNESS"]
                    if isinstance(env.get("ONEIRON_MODEL"), str) and env["ONEIRON_MODEL"]:
                        meta.model = _clean_model(env["ONEIRON_MODEL"])
                    if not meta.table and isinstance(env.get("ONEIRON_TABLE"), str) and env["ONEIRON_TABLE"]:
                        meta.table = canonical_place_json(env["ONEIRON_TABLE"])
                if isinstance(seat.get("host"), str) and seat["host"]:
                    meta.vault_host = seat["host"]
            continue

        # JSON MCP and hook lines (claude-code, antigravity, sol)
        if s.startswith("{"):
            try:
                obj = json.loads(s)
            except ValueError:
                obj = None
            if isinstance(obj, dict) and isinstance(obj.get("mcpServers"), dict):
                oneiron = obj["mcpServers"].get("oneiron")
                if isinstance(oneiron, dict):
                    env = oneiron.get("env")
                    if isinstance(env, dict):
                        if isinstance(env.get("ONEIRON_HARNESS"), str) and env["ONEIRON_HARNESS"]:
                            meta.harness = env["ONEIRON_HARNESS"]
                        if isinstance(env.get("ONEIRON_MODEL"), str) and env["ONEIRON_MODEL"]:
                            meta.model = _clean_model(env["ONEIRON_MODEL"])
                    args = oneiron.get("args")
                    cmd_bin = oneiron.get("command")
                    if cmd_bin == "/usr/bin/env" and isinstance(args, list):
                        # Sol /usr/bin/env args: ["ONEIRON_HARNESS=sol", "ONEIRON_MODEL=...", ...]
                        for tok in args:
                            if not isinstance(tok, str):
                                continue
                            k, sep, v = tok.partition("=")
                            if not sep:
                                continue
                            if k == "ONEIRON_HARNESS" and v:
                                meta.harness = v
                            elif k == "ONEIRON_MODEL" and v:
                                meta.model = _clean_model(v)
                            elif k == "ONEIRON_TABLE" and v and not meta.table:
                                try:
                                    meta.table = canonical_place_json(v)
                                except ValueError:
                                    pass
                    elif cmd_bin in ("bash", "ssh") and isinstance(args, list):
                        # Far ssh MCP lines carry shell-quoted KEY=VAL tokens (e.g. seat_vars).
                        for tok in args:
                            if not isinstance(tok, str):
                                continue
                            if not (tok.startswith("env ") or tok.startswith("ONEIRON_")):
                                continue
                            try:
                                words = shlex.split(tok)
                            except ValueError:
                                continue
                            for w in words:
                                k, sep, v = w.partition("=")
                                if not sep:
                                    continue
                                if k == "ONEIRON_HARNESS" and v:
                                    meta.harness = v
                                elif k == "ONEIRON_MODEL" and v:
                                    meta.model = _clean_model(v)
                                elif k == "ONEIRON_TABLE" and v and not meta.table:
                                    try:
                                        meta.table = canonical_place_json(v)
                                    except ValueError:
                                        pass
            elif isinstance(obj, dict) and isinstance(obj.get("oneiron"), dict):
                # Antigravity hooks.json line: {"oneiron": {"PreInvocation": [...], "Stop": [...]}}
                for event_hooks in obj["oneiron"].values():
                    if not isinstance(event_hooks, list):
                        continue
                    for entry in event_hooks:
                        if not isinstance(entry, dict):
                            continue
                        cmd = entry.get("command")
                        if not isinstance(cmd, str) or not cmd:
                            continue
                        try:
                            words = shlex.split(cmd)
                        except ValueError:
                            continue
                        env_words: list[str] = []
                        for idx in range(min(len(words), 6)):
                            if words[idx] == "env" and idx + 1 < len(words):
                                env_words = words[idx + 1 :]
                                break
                            if words[idx] == "ssh" and idx + 1 < len(words):
                                try:
                                    env_words = shlex.split(words[-1])
                                except ValueError:
                                    env_words = []
                                break
                        for w in env_words:
                            k, sep, v = w.partition("=")
                            if not sep:
                                continue
                            if k == "ONEIRON_HARNESS" and v:
                                meta.harness = v
                            elif k == "ONEIRON_MODEL" and v:
                                meta.model = _clean_model(v)
                            elif k == "ONEIRON_TABLE" and v and not meta.table:
                                try:
                                    meta.table = canonical_place_json(v)
                                except ValueError:
                                    pass
            continue

        # export lines (claude-code, table export, native loop)
        if s.startswith("export "):
            try:
                words = shlex.split(s)[1:]
            except ValueError:
                words = s.split()[1:]
            for w in words:
                k, sep, v = w.partition("=")
                if not sep:
                    continue
                if k == "ONEIRON_HARNESS" and v:
                    meta.harness = v
                elif k == "ONEIRON_MODEL" and v:
                    meta.model = _clean_model(v)
                elif k == "ONEIRON_TABLE" and v and not meta.table:
                    meta.table = canonical_place_json(v)
                elif k == "M2_TABLE_EXPORT":
                    meta.exports = v
            continue

        # Antigravity marker fallback
        if s.startswith("Antigravity: three files"):
            meta.harness = "antigravity"
        elif s.startswith("Sol has no hooks"):
            meta.harness = "sol"
        elif s.startswith("Codex: two files"):
            meta.harness = "codex"
        elif s.startswith("Grok: two files"):
            meta.harness = "grok"

        # Codex/Grok TOML inline fallback
        if s.startswith("mcp_servers.oneiron = "):
            m_h = re.search(r'ONEIRON_HARNESS\s*=\s*"([^"]+)"', s)
            m_m = re.search(r'ONEIRON_MODEL\s*=\s*"([^"]+)"', s)
            if m_h:
                meta.harness = m_h.group(1)
            if m_m:
                meta.model = _clean_model(m_m.group(1))


def extract_kit_metadata(
    kit_paths: list[Path],
    *,
    fallback_table: str = "",
    fallback_harness: str | None = None,
    fallback_model: str | None = None,
    fallback_key: str = "",
) -> KitMetadata:
    """Read preserved harness, model, ssh vault_host, and table metadata from existing kits."""
    meta = KitMetadata(
        harness=fallback_harness or "claude-code",
        model=_clean_model(fallback_model),
        table=fallback_table,
    )
    found_kit = False
    for path in kit_paths:
        if not path.is_file():
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except OSError:
            continue
        _parse_kit_text(text, meta)
        found_kit = True
        break

    if not found_kit and fallback_model is None:
        env_model = os.environ.get("ONEIRON_MODEL")
        if env_model:
            meta.model = _clean_model(env_model)

    if not meta.host_a:
        meta.host_a = socket.gethostname()
    if not meta.key_b:
        meta.key_b = fallback_key
    return meta


def discover_kit_targets(
    record: MadeRecord,
    meta: KitMetadata,
) -> list[tuple[Path, str, str, str]]:
    """Return `(path, part, harness, vault_host)` for every kit file to regenerate."""
    targets: list[tuple[Path, str, str, str]] = []
    seen_paths: set[Path] = set()

    if record.new_seat:
        p = Path(record.new_seat) / ".oneiron" / "kit.txt"
        targets.append((p, "company", meta.harness, meta.vault_host))
        seen_paths.add(p.resolve(strict=False))

    base = record.path.parent
    name = record.company
    candidates: list[tuple[str, str, str, str]] = [
        (f"attach-{name}.txt", "company", "claude-code", ""),
        (f"attach-{name}.antigravity.txt", "company", "antigravity", ""),
        (f"attach-{name}.codex.txt", "company", "codex", ""),
        (f"attach-{name}.codex.ssh.txt", "company", "codex", meta.vault_host),
        (f"attach-{name}.grok.txt", "company", "grok", ""),
        (f"attach-{name}.grok.ssh.txt", "company", "grok", meta.vault_host),
        (f"attach-{name}.sol.txt", "company", "sol", ""),
        (f"attach-{name}.sol.ssh.txt", "company", "sol", meta.vault_host),
        (f"attach-{name}.owner.txt", "owner", "claude-code", ""),
    ]
    for fname, part, harness, vhost in candidates:
        p = base / fname
        if p.is_file() and p.resolve(strict=False) not in seen_paths:
            if fname.endswith(".ssh.txt") and not vhost:
                # Extract vault_host specifically from this ssh kit file.
                sub = extract_kit_metadata([p], fallback_table=meta.table, fallback_harness=harness, fallback_model=meta.model)
                vhost = sub.vault_host
            targets.append((p, part, harness, vhost))
            seen_paths.add(p.resolve(strict=False))

    if not any(part == "company" for _, part, _, _ in targets):
        suffix = ""
        if meta.harness in ("antigravity", "codex", "grok", "sol"):
            suffix = f".{meta.harness}"
            if meta.vault_host and meta.harness in ("codex", "grok", "sol"):
                suffix += ".ssh"
        p = base / f"attach-{name}{suffix}.txt"
        targets.append((p, "company", meta.harness, meta.vault_host))

    return targets


def render_kit(
    *,
    name: str,
    program: str,
    key: str,
    seat_door: str,
    place: dict[str, Any] | str,
    room: str,
    lead: str,
    owner: str,
    vault_short: str,
    owner_door: str = "",
    part: str = "company",
    harness: str = "claude-code",
    model: str = "unknown",
    table: str = "",
    vault_host: str = "",
    exports: str = "-",
    host_a: str = "",
    host_b: str = "this machine",
    key_b: str = "",
    asks_script: str = "",
    work_place: dict[str, Any] | None = None,
    work_room: str | None = None,
    ssh_connect_timeout: int | None = DEFAULT_SSH_CONNECT_TIMEOUT,
    ssh_server_alive_interval: int | None = DEFAULT_SSH_SERVER_ALIVE_INTERVAL,
    ssh_server_alive_count_max: int | None = DEFAULT_SSH_SERVER_ALIVE_COUNT_MAX,
) -> str:
    """Render an `attach.sh`-compatible kit text for the seat or owner.

    Never names `owner_door` when `part != "owner"`.
    """
    place_json = canonical_place_json(place)
    table_json = canonical_place_json(table) if table else ""
    host = host_a or socket.gethostname()
    kb = key_b or key
    q = shlex.quote
    clean_model = _clean_model(model)
    identity = {"ONEIRON_HARNESS": harness, "ONEIRON_MODEL": clean_model}
    seat_vars = " ".join(f"{k}={q(v)}" for k, v in identity.items())
    budget = "8000"
    env = {"ONEIRON_DOOR": seat_door, "ONEIRON_PLACE": place_json, "ONEIRON_REPLY_BUDGET": budget, **identity}
    four = (
        f"ONEIRON_DOOR={q(seat_door)} ONEIRON_AS={q(key)} ONEIRON_PLACE={q(place_json)} "
        f"ONEIRON_ROOM={room} {seat_vars}"
        + (f" ONEIRON_TABLE={q(table_json)}" if table_json else "")
    )
    variables = (
        "the hooks' four variables:"
        if not table_json
        else (
            "the hooks' five variables (ONEIRON_TABLE: the place of the lane's table, "
            "where hook start reads the rows given to the seat by name; a --table, or an "
            "ONEIRON_TABLE set at the hook's call after this line, wins):"
        )
    )
    far = (
        f"ONEIRON_DOOR={q(seat_door)} ONEIRON_PLACE={q(place_json)} "
        f"ONEIRON_REPLY_BUDGET={budget} {seat_vars} {q(program)} --as {q(key)} mcp"
    )
    roomed = dict(env, ONEIRON_ROOM=room)
    far_roomed = (
        f"ONEIRON_DOOR={q(seat_door)} ONEIRON_PLACE={q(place_json)} "
        f"ONEIRON_REPLY_BUDGET={budget} ONEIRON_ROOM={q(room)} {seat_vars} "
        f"{q(program)} --as {q(key)} mcp"
    )
    named = '"${ONEIRON_SESSION:+ONEIRON_SESSION=$(printf %q "$ONEIRON_SESSION") }"'
    far_entry = {
        "command": "bash",
        "args": [
            "-c",
            'exec "$0" "${@:1:3}" ${ONEIRON_SESSION:+"ONEIRON_SESSION=$(printf %q "$ONEIRON_SESSION")"} "${@:4}"',
            "ssh",
            "-o",
            "BatchMode=yes",
            host,
            f"ONEIRON_DOOR={q(seat_door)}",
            f"ONEIRON_PLACE={q(place_json)}",
            f"ONEIRON_REPLY_BUDGET={budget}",
            f"ONEIRON_ROOM={q(room)}",
            seat_vars,
            q(program),
            "--as",
            q(key),
            "mcp",
        ],
    }
    assert " ".join(far_entry["args"][6:]) == far_roomed

    if part == "owner":
        if not owner_door:
            raise AddressError("owner_door is required to render owner kit")
        answer = ANSWER_TEMPLATE.replace("@ROOM@", room).replace("@PERSON@", lead)
        owners = [
            f"for the holder of the vault's Owner key alone, on A (no line of the company's; the Owner's side of the door): the open asks of the room of {name}, each with its turn, its messages and its text:",
            f"ONEIRON_DOOR={q(owner_door)} {q(program)} call talk.read.asks --place {q(place_json)} null",
            "and the answer to one (TURN: the ask's turn; MESSAGE: its first message; ANSWER: the words):",
            f"ONEIRON_DOOR={q(owner_door)} {q(program)} call talk.turn.post --place {q(place_json)} {q(answer)}",
        ]
        return render_lines(owners)

    ask = {
        "args": {
            "placing": {
                "room": room,
                "thread": None,
                "head": "HEAD",
                "answers": None,
                "addressed": [{"Person": owner}],
                "once_for": None,
                "continues": None,
                "regenerates": None,
                "started_session": None,
            },
            "parts": [{"text": "QUESTION", "quote": None}],
            "end": "Complete",
        }
    }

    company = [
        f"attached: the company {name} to the vault {vault_short}: its lead is the person {lead} (an agent, the role member at the company's place), a key of its own on each machine, made there ({key} on A ({host}) and {kb} on B ({host_b}), B's key enrolled on A by A's key); the company's room is {room}, the Owner {owner} in it",
        f"the company's place: {place_json}",
        f"the company's door on A: {seat_door} (the seats' side of the vault's door: it carries a call proved by the key in the lead's key folder, and no other; the company is handed no other socket)",
        "MCP config (Claude Code: .mcp.json; for Antigravity's files run the kit with --harness antigravity), for a harness on A (ONEIRON_REPLY_BUDGET: a tool reply longer than that many bytes comes in parts, the tool reply_more reads on; 0 turns it off):",
        json.dumps({"mcpServers": {"oneiron": {"command": program, "args": ["--as", key, "mcp"], "env": roomed}}}),
        "MCP config for a harness on another machine (the server runs on A, through ssh):",
        json.dumps({"mcpServers": {"oneiron": far_entry}}),
        variables,
        f"export {four}",
        "hook line 1, before a turn (recall.txt goes to the lead with the task; the turn is opened in the room):",
        f'{q(program)} hook start --query "$TASK" > recall.txt',
        "hook line 2, after it (the turn is kept in the room, with the notes the lead wrote in it):",
        f"printf 'asked: %s\\ndone and said: %s\\n' \"$TASK\" \"$RESULT\" | {q(program)} hook end",
        "the two hook lines from another machine:",
        f'ssh -o BatchMode=yes {host} {named}{q(four + " " + q(program) + " hook start --query ")}"$(printf %q "$TASK")" > recall.txt',
        f"printf 'asked: %s\\ndone and said: %s\\n' \"$TASK\" \"$RESULT\" | ssh -o BatchMode=yes {host} {named}{q(four + ' ' + q(program) + ' hook end')}",
        "the lead asks the Owner in the room through MCP, tool talk_turn_post (HEAD: the head talk_read_room gives, null in an empty room), and reads the answer in the ask's thread (talk_read_thread):",
        json.dumps(ask),
    ]

    table_export = (
        []
        if exports == "-"
        else [
            "the table's export, written after each of the builder's landings (lane.sh land with the two inputs: set it with them; "
            + (
                "none is set yet: the Owner names it in the record table-export beside the vault, and this kit is printed again)"
                if not exports
                else "its destination)"
            )
            + ":",
            f"export M2_TABLE_EXPORT={q(exports)}",
        ]
    )
    if harness == "claude-code":
        company[-2:-2] = [
            "Native Claude (instead of loop or bridge capture): from the kit distribution run python3 -I kits/claude/install.py --kit KIT --seat COPY --mode local (or --mode far). KIT is this saved kit; COPY is the seat directory. Installs the skill, MCP and prompt/stop hooks. Do not enable both paths.",
        ]
    company = company[:-2] + table_export + company[-2:]

    ssh_opts = ssh_limit_options(
        connect_timeout=ssh_connect_timeout,
        server_alive_interval=ssh_server_alive_interval,
        server_alive_count_max=ssh_server_alive_count_max,
    )
    ssh = ["ssh", "-o", "BatchMode=yes", *ssh_opts, vault_host] if vault_host else []
    on = (
        "for a harness on A"
        if not vault_host
        else (
            f"for a harness on another machine (the ssh form: the MCP server and both hooks run on the vault's host {vault_host} "
            "through ssh and act there as the seat; that machine needs ssh to the host in BatchMode and holds no key of the seat; a host not reached ends a hook with one line that names it, and the turn goes on)"
        )
    )
    seat_of = lambda own, hook_env: json.dumps(
        {
            "program": program,
            "env": hook_env,
            "harness": own,
            **(
                {"host": vault_host, **({"ssh_options": ssh_opts} if ssh_opts != ["-o", "ConnectTimeout=10"] else {})}
                if vault_host
                else {}
            ),
        }
    )

    if harness == "antigravity":
        plugin, at = "oneiron-vault", "<workspace>/.agents"
        here = (
            "env "
            + " ".join(
                q(f"{k}={v}")
                for k, v in [
                    ("ONEIRON_DOOR", seat_door),
                    ("ONEIRON_AS", key),
                    ("ONEIRON_PLACE", place_json),
                    ("ONEIRON_ROOM", room),
                ]
                + list(identity.items())
                + ([("ONEIRON_TABLE", table_json)] if table_json else [])
            )
            + " "
            + q(program)
        )
        there = f"ssh -o BatchMode=yes {host} {q(four + ' ' + q(program))}"
        hooks = lambda run: json.dumps(
            {
                "oneiron": {
                    event: [
                        {
                            "type": "command",
                            "command": f"python3 -c {q(ANTIGRAVITY_HOOK_ADAPTER)} {word} {run}",
                            "timeout": 60,
                        }
                    ]
                    for event, word in [("PreInvocation", "start"), ("Stop", "end")]
                }
            }
        )
        company = (
            company[:3]
            + [
                f"Antigravity: three files in the lead's workspace, each the one line after its path. The plugin, {at}/plugins/{plugin}/plugin.json:",
                json.dumps(
                    {
                        "name": plugin,
                        "version": "1.0.0",
                        "description": f"The vault of {name} through its own keyed door, as its lead: notes (plan, decision, result), the room, the asks.",
                    }
                ),
                f"{at}/plugins/{plugin}/mcp_config.json, for a harness on A (the lead sees the server as {plugin}_oneiron; a session allows its tools with the permission mcp({plugin}_oneiron/*); with the sandbox on, Antigravity starts it outside the sandbox). A headless session (agy -p) denies the tools unless its settings allow mcp({plugin}_oneiron/*):",
                json.dumps({"mcpServers": {"oneiron": {"command": program, "args": ["--as", key, "mcp"], "env": roomed}}}),
                f"{at}/hooks.json, for a harness on A (PreInvocation: at the first model call of each prompt the vault's recall reaches the lead as a system message and the turn is opened in the room; Stop: the turn is kept in the room, with the notes the lead wrote in it):",
                hooks(here),
                f"{at}/plugins/{plugin}/mcp_config.json, for a harness on another machine (the server runs on A, through ssh):",
                json.dumps({"mcpServers": {"oneiron": far_entry}}),
                f"{at}/hooks.json, for a harness on another machine (the two hook lines run on A, through ssh):",
                hooks(there),
                "With agy 1.6.1, an interactive session read these files once the workspace was added.",
                "Antigravity gives the vault no signal when it compacts a conversation, so the charter comes whole once per conversation unless the Setting notes.start.charter is each for that person.",
            ]
            + company[-2 - len(table_export) :]
        )
    elif harness in ("codex", "grok"):
        def toml(v: Any) -> str:
            if isinstance(v, str):
                return json.dumps(v)
            if isinstance(v, list):
                return "[" + ", ".join(map(toml, v)) + "]"
            return "{ " + ", ".join(f"{k} = {toml(x)}" for k, x in v.items()) + " }"

        at = f"<workspace>/.{harness}"
        own = {"codex": ["codex", "exec", "-"], "grok": ["grok", "--prompt-file", "/dev/stdin"]}[harness]
        hook_env = {
            "ONEIRON_DOOR": seat_door,
            "ONEIRON_AS": key,
            "ONEIRON_PLACE": place_json,
            "ONEIRON_ROOM": room,
            **identity,
        }
        if table_json:
            hook_env["ONEIRON_TABLE"] = table_json
        entry = "mcp_servers.oneiron = " + toml(
            {"command": program, "args": ["--as", key, "mcp"], "env": roomed}
            if not ssh
            else {
                "command": "ssh",
                "args": ssh[1:] + ["env " + far_roomed],
                **({"env_vars": ["SSH_AUTH_SOCK"]} if harness == "codex" else {}),
            }
        )
        script = WRAPPER_TEMPLATE.replace("@KIND@", harness).replace("@SEAT@", seat_of(own, hook_env))
        company = (
            company[:3]
            + [
                f"{harness.capitalize()}: two files in the seat's workspace, each after its path line, {on}. The MCP entry, {at}/config.toml ({harness}'s own TOML; the server is named oneiron, it speaks with the seat's key at the seats' side of the door; "
                + (
                    "Codex reads a project's file in a trusted project"
                    + (
                        "; codex hands the server only a short list of the caller's variables and those named in env_vars: SSH_AUTH_SOCK, for an ssh key held in an agent"
                        if ssh
                        else ""
                    )
                    if harness == "codex"
                    else "Grok reads a project's file once the folder is trusted: /hooks-trust, or ~/.grok/trusted_folders.toml"
                )
                + "), one line:",
                entry,
                f"the wrapper around {harness}'s command, {at}/oneiron-seat (mode 700): hook start before the command (the vault's recall, with the rows given to the seat by name at the table, in front of the task; the turn opened in the seat's room), hook end after it (the turn kept in the room); its lines up to the line '# end of oneiron-seat':",
            ]
            + script.splitlines()
            + [
                "# end of oneiron-seat",
                f"the harness's command through it, in the workspace, the task on its standard input (any other command after the wrapper's name takes the place of {harness}'s own):",
                f"{at}/oneiron-seat {' '.join(map(q, own))}",
            ]
            + company[-2 - len(table_export) :]
        )
    elif harness == "sol":
        at, own = "<workspace>/.prime", ["sol", "--tools"]
        hook_env = {
            "ONEIRON_DOOR": seat_door,
            "ONEIRON_AS": key,
            "ONEIRON_PLACE": place_json,
            "ONEIRON_ROOM": room,
            **identity,
        }
        if table_json:
            hook_env["ONEIRON_TABLE"] = table_json
        told = {"ONEIRON_ROOM": room, **({"ONEIRON_TABLE": table_json} if table_json else {})}
        entry = {
            "mcpServers": {
                "oneiron": (
                    {
                        "type": "stdio",
                        "command": "/usr/bin/env",
                        "args": [f"{k}={v}" for k, v in dict(env, **told).items()] + [program, "--as", key, "mcp"],
                    }
                    if not ssh
                    else {
                        "type": "stdio",
                        "command": "ssh",
                        "args": ssh[1:]
                        + ["env " + " ".join(f"{k}={q(v)}" for k, v in told.items()) + " " + far],
                    }
                )
            }
        }
        script = WRAPPER_TEMPLATE.replace("@KIND@", harness).replace("@SEAT@", seat_of(own, hook_env))
        company = (
            company[:3]
            + [
                "Sol has no hooks of its own (sol runs prime-agent, which has none), so the pair wraps sol's command: hook start before it, hook end after it exits.",
                f"Sol: two files in the seat's workspace (the folder sol runs in, its -C), each after its path line, {on}. The MCP server, {at}/agent/settings.json (prime-agent's settings of that folder; the server is named oneiron, it speaks with the seat's key at the seats' side of the door; prime-agent takes an env value only from the caller's own variables, so the seat's are words of /usr/bin/env; a settings file already there takes oneiron as one more key of mcpServers), one line:",
                json.dumps(entry),
                f"the wrapper around sol's command, {at}/oneiron-seat (mode 700): hook start before the command (the vault's recall, with the rows given to the seat by name at the table, in front of the task; the turn opened in the seat's room), hook end after it (the turn kept in the room); its lines up to the line '# end of oneiron-seat':",
            ]
            + script.splitlines()
            + [
                "# end of oneiron-seat",
                "sol's command through it, in the workspace, the task on its standard input (sol reads its brief there when no words are given; any other command after the wrapper's name, such as sol with its -t, -C and --done-file, takes the place of sol's own):",
                f"{at}/oneiron-seat {' '.join(map(q, own))}",
            ]
            + company[-2 - len(table_export) :]
        )

    kinds = ["fetch", "job", "queue-order", "publish", "picture"]
    request = {
        "args": {
            "kind": "observation",
            "title": "request KIND: WHAT",
            "text": "WHAT",
            "tags": ["request", "request-KIND"],
            "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            "source": "Observed",
            "written_from": [],
            "origin": None,
        }
    }
    asks = asks_script or str(Path(__file__).resolve().parent.parent.parent / "tools" / "m3" / "company_asks.sh")
    by_one = f"ONEIRON_PROGRAM={q(program)} ONEIRON_DOOR={q(seat_door)} ONEIRON_AS={q(key)} bash {q(asks)}"
    requests = [
        "the lead makes a REQUEST of the Owner (its kinds: "
        + ", ".join(kinds)
        + ") as a note at the company's place through MCP, tool notes_create, "
        "of kind observation tagged request and request-<kind> (KIND: one of the kinds; WHAT: the request's words):",
        json.dumps(request),
        "the request and the ask by one command each, with the lead's key (KIND and WHAT as above; QUESTION: the ask's words):",
        f'{by_one} request {q(place_json)} KIND "$WHAT"',
        f'{by_one} ask {q(place_json)} {room} {owner} "$QUESTION"',
        "the Owner's answer to an ask or a request is a turn of his in the room addressed to the lead, its first line "
        "'answer to ask <the ask's turn> (ask): ...' or 'answer to request <the request's note> (<kind>): ...'; hook start shows each, "
        "whole, in a block of its own at every start until a turn of the lead begun after it has ended; an answer to another seat is never in it",
    ]
    company = company[:-2] + requests + company[-2:]

    if work_place is not None and work_room is not None:
        wp_json = canonical_place_json(work_place)
        company.append(
            f"retained private work address (distinct relationship slice linked to root): place={wp_json} room={work_room}"
        )

    return render_lines(company)


# --- Index file helpers (`places`, `rooms`) ---------------------------------------------------


def update_places_index(existing_text: str | None, places_to_add: list[dict[str, Any]]) -> str:
    """Keep all existing `places` index lines and append any new Place not already recorded."""
    lines = [l for l in (existing_text or "").splitlines() if l.strip()]
    known: list[dict[str, Any]] = []
    for line in lines:
        try:
            known.append(normalize_place(line))
        except ValueError:
            pass
    for place in places_to_add:
        norm = normalize_place(place)
        if not any(norm == p for p in known):
            lines.append(canonical_place_json(norm))
            known.append(norm)
    return render_lines(lines)


def update_rooms_index(
    existing_text: str | None,
    rooms_to_add: list[tuple[str, dict[str, Any]]],
) -> str:
    """Keep all existing `rooms` index lines and append any new `(room, place)` pair."""
    lines = [l for l in (existing_text or "").splitlines() if l.strip()]
    known: list[tuple[str, dict[str, Any]]] = []
    for line in lines:
        room_id, sp, rest = line.partition(" ")
        if room_id and sp and rest.strip():
            try:
                known.append((room_id, normalize_place(rest.strip())))
            except ValueError:
                pass
    for room_id, place in rooms_to_add:
        norm = normalize_place(place)
        if not any(r == room_id and p == norm for r, p in known):
            lines.append(f"{room_id} {canonical_place_json(norm)}")
            known.append((room_id, norm))
    return render_lines(lines)


# --- Durable private move journal and crash-safe staged publication ---------------------------


def rehome_dir(record_path: Path) -> Path:
    return record_path.parent / ".rehome"


def move_record_path(record_path: Path) -> Path:
    return rehome_dir(record_path) / f"{record_path.stem}.move.json"


def publish_manifest_path(record_path: Path) -> Path:
    return rehome_dir(record_path) / f"{record_path.stem}.publish.json"


def grants_map_path(record_path: Path) -> Path:
    return rehome_dir(record_path) / f"{record_path.stem}.grants-map.json"


def _fsync_dir(directory: Path) -> None:
    try:
        fd = os.open(str(directory), os.O_RDONLY)
    except OSError:
        return
    try:
        os.fsync(fd)
    except OSError:
        pass
    finally:
        os.close(fd)


def ensure_private_dir(path: Path) -> None:
    if not path.exists():
        path.mkdir(parents=True, exist_ok=True)
        os.chmod(path, 0o700)
        _fsync_dir(path.parent)


def atomic_write_text(path: Path, text: str, *, mode: int = 0o600) -> None:
    """Write `text` atomically to `path` with fsync on file and parent directory."""
    ensure_private_dir(path.parent)
    data = text.encode("utf-8")
    tmp = path.parent / f".{path.name}.tmp.{os.getpid()}"
    fd = os.open(str(tmp), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode)
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        os.chmod(tmp, mode)
        os.replace(tmp, path)
        _fsync_dir(path.parent)
    except BaseException:
        try:
            tmp.unlink()
        except OSError:
            pass
        raise


def load_json_file(path: Path) -> dict[str, Any] | None:
    if not path.is_file():
        return None
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise AddressError(f"cannot read JSON file {path}: {exc}") from exc
    if not isinstance(raw, dict):
        raise AddressError(f"JSON file {path} must contain an object")
    return raw


def save_json_file(path: Path, payload: dict[str, Any]) -> None:
    atomic_write_text(
        path,
        json.dumps(payload, indent=2, sort_keys=True, ensure_ascii=False) + "\n",
        mode=0o600,
    )


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


class StagedPublication:
    """Stage all replacement files on their target filesystems and commit recoverably."""

    def __init__(self, manifest_path: Path) -> None:
        self.manifest_path = manifest_path
        self._items: list[tuple[Path, str, int]] = []

    def stage(self, target: Path, content: str, *, mode: int = 0o600) -> None:
        self._items.append((target, content, mode))

    def commit(self, *, cleanup_after: list[Path] | None = None) -> None:
        entries: list[dict[str, Any]] = []
        for idx, (target, content, mode) in enumerate(self._items):
            ensure_private_dir(target.parent)
            data = content.encode("utf-8")
            digest = _sha256_bytes(data)
            staged = target.parent / f".{target.name}.rehome-stage-{idx}"
            fd = os.open(str(staged), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode)
            with os.fdopen(fd, "wb") as f:
                f.write(data)
                f.flush()
                os.fsync(f.fileno())
            os.chmod(staged, mode)
            _fsync_dir(target.parent)
            entries.append(
                {
                    "target": str(target),
                    "staged": str(staged),
                    "sha256": digest,
                    "mode": mode,
                }
            )

        cleanup_list = [str(p) for p in (cleanup_after or ())]
        manifest = {
            "version": 1,
            "phase": "staged",
            "files": entries,
            "cleanup_after": cleanup_list,
        }
        save_json_file(self.manifest_path, manifest)

        manifest["phase"] = "committing"
        save_json_file(self.manifest_path, manifest)
        _apply_committing_manifest(self.manifest_path, manifest)


def _apply_committing_manifest(manifest_path: Path, manifest: dict[str, Any]) -> None:
    for entry in manifest.get("files") or []:
        target = Path(entry["target"])
        staged = Path(entry["staged"])
        expected = entry["sha256"]
        mode = int(entry.get("mode", 0o600))
        if staged.is_file():
            actual = _sha256_bytes(staged.read_bytes())
            if actual != expected:
                raise AddressError(
                    f"staged publication digest mismatch for {staged}: {actual} != {expected}"
                )
            ensure_private_dir(target.parent)
            os.chmod(staged, mode)
            os.replace(staged, target)
            _fsync_dir(target.parent)
        elif target.is_file():
            actual = _sha256_bytes(target.read_bytes())
            if actual != expected:
                raise AddressError(
                    f"interrupted publication cannot recover {target}: staged file missing and target digest differs"
                )
        else:
            raise AddressError(
                f"interrupted publication cannot recover {target}: both staged and target files missing"
            )

    for path_str in manifest.get("cleanup_after") or []:
        p = Path(path_str)
        try:
            if p.is_file():
                p.unlink()
        except OSError:
            pass

    manifest["phase"] = "committed"
    save_json_file(manifest_path, manifest)
    try:
        manifest_path.unlink()
        _fsync_dir(manifest_path.parent)
    except OSError:
        pass


def recover_interrupted_publication(manifest_path: Path) -> bool:
    """Recover an interrupted staged publication if a manifest exists.

    Returns True if a committing/committed publication was completed, False if nothing was
    committed (either no manifest existed or a pre-commit staging draft was discarded cleanly).
    """
    manifest = load_json_file(manifest_path)
    if manifest is None:
        return False
    phase = manifest.get("phase")
    if phase == "committing":
        _apply_committing_manifest(manifest_path, manifest)
        return True
    if phase == "committed":
        for path_str in manifest.get("cleanup_after") or []:
            p = Path(path_str)
            try:
                if p.is_file():
                    p.unlink()
            except OSError:
                pass
        try:
            manifest_path.unlink()
            _fsync_dir(manifest_path.parent)
        except OSError:
            pass
        return True
    if phase == "staged":
        # Interrupted before commit point: remove staged drafts, leave old address untouched.
        for entry in manifest.get("files") or []:
            staged = Path(entry["staged"])
            try:
                if staged.is_file():
                    staged.unlink()
            except OSError:
                pass
        try:
            manifest_path.unlink()
            _fsync_dir(manifest_path.parent)
        except OSError:
            pass
        return False
    raise AddressError(f"unknown publication manifest phase in {manifest_path}: {phase!r}")
