#!/usr/bin/env python3
"""Scoped status, page directory, and fixed-version private deliverable reads.

Invocation:
    python3 -I tools/house/kit/pages.py <status|link|range>

Reads one JSON frame on stdin:
    {vault, place, room, lead, phase, source, revision, settings, input}
Writes one JSON response on stdout, with exactly these three keys:
    {state, refs, reason}

`status` refs: one lane per visible room (blocked first, then stable lane id). The
focus room's lane (`focus: true`) also carries `read`: the lead's phone line, opening
summary, private page, page directory and the scoped assistant surface reusing them.

Launch environment uses ONLY:
    ONEIRON_PROGRAM     Absolute path of the linked oneiron executable.
    ONEIRON_DOOR        Door socket path.
    ONEIRON_AS          Optional key folder for a seat (empty/unset for Owner door).
    ONEIRON_CONTROL_FD  Control socket/pipe fd for `go <source>\\n` handshake.
"""

import base64
import errno
import hashlib
import json
import math
import os
import re
import subprocess
import sys
import time

VALID_OPS = ("status", "link", "range")
REQUIRED_FRAME_KEYS = frozenset(
    {"vault", "place", "room", "lead", "phase", "source", "revision", "settings", "input"}
)
MS_PER_HOUR = 3_600_000
LINK_PREFIX = "oneiron://private/deliverable/"
PAGE_LINK_PREFIX = "oneiron://private/page/"
RESULT_LINK_PREFIX = "oneiron://private/result/"
CONTROL_LINE_LIMIT = 65_536
ENTITY_TABLE = "memory.entity"
SAFE_DELIVERABLE_DENIAL = "deliverable-access-denied"
CLOCK_KEYS = frozenset(
    {
        "as_of",
        "as_of_ms",
        "at",
        "at_ms",
        "clock",
        "clock_ms",
        "clock_time",
        "created_at",
        "created_at_ms",
        "date",
        "edited",
        "edited_at",
        "edited_ms",
        "epoch",
        "epoch_ms",
        "expires_at",
        "iso",
        "last_activity_at",
        "last_visible_time_ms",
        "local_time",
        "moment",
        "now",
        "now_ms",
        "override_at",
        "override_at_ms",
        "override_ms",
        "override_stamp_ms",
        "override_time",
        "override_time_ms",
        "recorded_at",
        "recorded_ms",
        "reported_at",
        "server_time_ms",
        "stamp",
        "stamp_ms",
        "time",
        "time_ms",
        "timestamp",
        "timestamp_ms",
        "ts",
        "ts_ms",
        "until",
        "updated_at",
        "updated_at_ms",
        "utc",
        "when",
        "written",
        "written_at",
        "written_ms",
    }
)
CLOCK_KEY_SUFFIX_RE = re.compile(
    r"(?:^|_)(?:at|ms|ts|time|stamp|clock|date|epoch|when|moment|until|expires|as_of)$"
)
PAUSED_RE = re.compile(r"\bpaused\b", re.IGNORECASE)
FORBIDDEN_LINK_MARKERS = (
    "http://",
    "https://",
    "file://",
    "/tmp/",
    "/home/",
    "/var/",
    "/etc/",
    "/usr/",
    "/opt/",
    "/root/",
    "/run/",
    "/srv/",
    "/mnt/",
    "/data/",
    "/Users/",
    "/private/var/",
)


class DoorUnavailableError(Exception):
    """Raised when the configured oneiron door cannot be reached."""


# ---------------------------------------------------------------------------
# Strict JSON / value helpers
# ---------------------------------------------------------------------------


def _reject_json_constant(token):
    raise ValueError(f"invalid JSON constant: {token}")


def strict_json_loads(text):
    return json.loads(text, parse_constant=_reject_json_constant)


def encode_json(value):
    return json.dumps(value, allow_nan=False, separators=(",", ":"), ensure_ascii=False)


def encode_canonical(value):
    return json.dumps(value, allow_nan=False, sort_keys=True, separators=(",", ":"))


def is_int(value):
    return type(value) is int


def is_number(value):
    return type(value) in (int, float) and math.isfinite(value)


def same_json(left, right):
    """Exact JSON equality by canonical encoding: 1 is not 1.0 and true is not 1."""
    try:
        return encode_canonical(left) == encode_canonical(right)
    except (TypeError, ValueError):
        return False


def normalize_hex_bytes(value, expected_len=None):
    """Accept lowercase/uppercase hex string or byte list -> (byte_list, hex_str)."""
    if isinstance(value, str):
        text = value.strip()
        if not text or len(text) % 2 != 0:
            return None
        try:
            raw = bytes.fromhex(text)
        except ValueError:
            return None
        if expected_len is not None and len(raw) != expected_len:
            return None
        return list(raw), raw.hex()
    if isinstance(value, list):
        if expected_len is not None and len(value) != expected_len:
            return None
        if not all(is_int(b) and 0 <= b <= 255 for b in value):
            return None
        raw = bytes(value)
        return list(raw), raw.hex()
    return None


def normalize_hash(value):
    parsed = normalize_hex_bytes(value, expected_len=32)
    return None if parsed is None else parsed[1]


def normalize_row_key(value):
    """Accept RowKey dict {table, key} or 33-byte entity hex id -> (dict, key_hex)."""
    if isinstance(value, str):
        parsed = normalize_hex_bytes(value, expected_len=33)
        if parsed is None:
            return None
        key_bytes, key_hex = parsed
        return {"table": ENTITY_TABLE, "key": key_bytes}, key_hex
    if isinstance(value, dict):
        table = value.get("table")
        if not isinstance(table, str) or not table:
            return None
        parsed = normalize_hex_bytes(value.get("key"))
        if parsed is None or not parsed[0]:
            return None
        key_bytes, key_hex = parsed
        return {"table": table, "key": key_bytes}, key_hex
    return None


def normalize_axis(axis):
    if axis == "Whole":
        return "Whole"
    if isinstance(axis, dict) and set(axis.keys()) == {"One"}:
        one = axis.get("One")
        if isinstance(one, str) and one:
            return {"One": one}
    return None


def normalize_place(value):
    if not isinstance(value, dict):
        return None
    world = value.get("world")
    if not isinstance(world, str) or not world:
        return None
    relationship = normalize_axis(value.get("relationship"))
    if relationship is None:
        return None
    out = dict(value)
    out["world"] = world
    out["relationship"] = relationship
    for axis_name in ("facet", "project"):
        if axis_name in value:
            axis = normalize_axis(value.get(axis_name))
            if axis is None:
                return None
            out[axis_name] = axis
    return out


def world_room_place(place):
    """Return the room place form with relationship: {"One": <world>} when distinct."""
    if not isinstance(place, dict):
        return None
    world = place.get("world")
    if not isinstance(world, str) or not world:
        return None
    candidate = dict(place)
    candidate["relationship"] = {"One": world}
    return candidate if candidate != place else None


def dedup_places(*places):
    seen = []
    for item in places:
        if item is not None and item not in seen:
            seen.append(item)
    return seen


def place_contains(outer, inner):
    if outer["world"] != inner["world"]:
        return False
    for axis_name in ("facet", "relationship", "project"):
        o_axis = outer.get(axis_name, "Whole")
        i_axis = inner.get(axis_name, "Whole")
        if o_axis != "Whole" and o_axis != i_axis:
            return False
    return True


def place_strictly_contains(outer, inner):
    return outer != inner and place_contains(outer, inner)


def stale_threshold_from_settings(settings):
    """Read settings.desk.stale_hours from the frame; compile no threshold in.

    Returns (valid, hours, ms_threshold). Missing key yields (True, None, None).
    Present key must be a finite number >= 0 (0 marks visible work stale immediately).
    """
    if not isinstance(settings, dict):
        return False, None, None
    desk = settings.get("desk")
    if desk is None:
        return True, None, None
    if not isinstance(desk, dict):
        return False, None, None
    if "stale_hours" not in desk:
        return True, None, None
    raw = desk["stale_hours"]
    if not is_number(raw) or raw < 0:
        return False, None, None
    hours = int(raw) if is_int(raw) else float(raw)
    return True, hours, raw * MS_PER_HOUR


def one_line(text, limit=160):
    compact = " ".join(str(text or "").split())
    if len(compact) <= limit:
        return compact
    return compact[: max(0, limit - 3)] + "..."


def safe_text(text):
    """Keep rendered strings free of raw host paths or public upload schemes."""
    cleaned = str(text or "")
    home = os.environ.get("HOME")
    if isinstance(home, str) and home.startswith("/") and len(home) > 1 and home in cleaned:
        cleaned = cleaned.replace(home, "[redacted]")
    for marker in FORBIDDEN_LINK_MARKERS:
        if marker in cleaned:
            cleaned = cleaned.replace(marker, "[redacted]/")
    return cleaned


def strip_reserved_keys(value):
    """Ensure non-lane nested structures contain no `room` or `status` keys."""
    if isinstance(value, dict):
        out = {}
        for key, item in value.items():
            clean_key = "lane" if key == "room" else ("state" if key == "status" else key)
            out[clean_key] = strip_reserved_keys(item)
        return out
    if isinstance(value, list):
        return [strip_reserved_keys(item) for item in value]
    return value


def as_tag_hash(as_folder):
    return hashlib.sha256((as_folder or "").encode("utf-8")).hexdigest()[:16]


def to_stamp(value):
    if not is_number(value):
        return None
    return int(value) if is_int(value) else value


def first_stamp(*values):
    for value in values:
        stamp = to_stamp(value)
        if stamp is not None:
            return stamp
    return None


# ---------------------------------------------------------------------------
# Control handshake (ONEIRON_CONTROL_FD only)
# ---------------------------------------------------------------------------


def write_all(fd, data):
    view = memoryview(data)
    sent = 0
    while sent < len(view):
        try:
            written = os.write(fd, view[sent:])
        except InterruptedError:
            continue
        if written <= 0:
            raise OSError(errno.EPIPE, "short write on control channel")
        sent += written


def read_control_line(fd):
    buf = bytearray()
    while len(buf) < CONTROL_LINE_LIMIT:
        try:
            chunk = os.read(fd, 1)
        except InterruptedError:
            continue
        if not chunk:
            return None
        buf.extend(chunk)
        if chunk == b"\n":
            return bytes(buf)
    return None


def close_control_fd(fd):
    try:
        if fd == 2:
            devnull = os.open(os.devnull, os.O_WRONLY)
            try:
                os.dup2(devnull, 2)
            finally:
                os.close(devnull)
        else:
            os.close(fd)
    except OSError:
        pass


def control_handshake(fd_raw, source, expected_revision):
    """Send `go <source>\\n` and release ONLY when JSON reply == expected_revision.

    Returns (outcome, reason) where outcome is "ok" or "refused".
    """
    if not isinstance(fd_raw, str) or not fd_raw.isdigit():
        return "refused", "control-invalid"
    fd = int(fd_raw)
    if fd < 2:
        return "refused", "control-invalid"
    if (
        not isinstance(source, str)
        or not source
        or any(ch in source for ch in ("\n", "\r", "\0"))
    ):
        close_control_fd(fd)
        return "refused", "control-invalid-source"

    line_out = f"go {source}\n".encode("utf-8")
    try:
        try:
            write_all(fd, line_out)
            raw_reply = read_control_line(fd)
        except OSError:
            return "refused", "control-closed"
    finally:
        close_control_fd(fd)

    if raw_reply is None:
        return "refused", "control-closed"
    try:
        reply_text = raw_reply.decode("utf-8").rstrip("\r\n")
    except UnicodeDecodeError:
        return "refused", "control-unreadable"
    if reply_text == "stop":
        return "refused", "control-stopped"
    try:
        peer_revision = strict_json_loads(reply_text)
    except ValueError:
        return "refused", "control-unreadable"
    # Equal as the host encodes it: 1 is not 1.0, and true is not 1.
    if not same_json(peer_revision, expected_revision):
        return "refused", "control-revision-mismatch"
    return "ok", "ok"


# ---------------------------------------------------------------------------
# Scoped oneiron CLI door client (ONLY ONEIRON_PROGRAM / ONEIRON_DOOR / ONEIRON_AS)
# ---------------------------------------------------------------------------


class Door:
    def __init__(self, program, door_path, as_folder):
        self.program = program
        self.door_path = door_path
        self.as_folder = as_folder
        self.server_time_ms = None
        self.actor_id = None
        self.machine = None
        self.first_person = None
        self.has_receipt = False

    def _child_env(self):
        env = {"ONEIRON_DOOR": self.door_path}
        for key in ("PATH", "HOME"):
            val = os.environ.get(key)
            if val is not None:
                env[key] = val
        return env

    def _run(self, argv, stdin_bytes=None):
        try:
            proc = subprocess.run(
                argv,
                env=self._child_env(),
                input=stdin_bytes,
                stdin=subprocess.DEVNULL if stdin_bytes is None else None,
                capture_output=True,
                close_fds=True,
                timeout=60,
            )
        except (OSError, subprocess.SubprocessError):
            raise DoorUnavailableError("door-unavailable") from None
        stdout = proc.stdout.decode("utf-8", errors="replace").strip()
        if not stdout:
            if proc.returncode != 0:
                stderr = proc.stderr.decode("utf-8", errors="replace")
                if (
                    "host.no_door" in stderr
                    or "host.door:" in stderr
                    or "Connection refused" in stderr
                    or "No such file" in stderr
                ):
                    raise DoorUnavailableError("door-unavailable")
            return False, None
        try:
            parsed = strict_json_loads(stdout)
        except ValueError:
            return False, None
        return proc.returncode == 0, parsed

    def verify_vault(self, expected_vault, place):
        if not isinstance(expected_vault, str) or not expected_vault:
            return False
        ok, data = self._run([self.program, "status"])
        if ok and isinstance(data, dict) and "vault" in data:
            if data.get("vault") != expected_vault:
                return False
            machine = data.get("machine")
            if isinstance(machine, str) and machine:
                self.machine = machine
            first_person = data.get("first_person")
            if isinstance(first_person, str) and first_person:
                self.first_person = first_person
            return True
        ok_vr, vr_out, _ = self.call("vault.read", place, None)
        if ok_vr and isinstance(vr_out, dict) and "vault" in vr_out:
            return vr_out.get("vault") == expected_vault
        return True

    def is_owner(self):
        return bool(self.actor_id and self.first_person and self.actor_id == self.first_person)

    def call(self, verb, place, args=None):
        argv = [self.program]
        if self.as_folder:
            argv.extend(["--as", self.as_folder])
        argv.extend(["call", verb, "--place", encode_json(place), "--args-stdin"])
        stdin_bytes = encode_canonical(args).encode("utf-8")
        ok, data = self._run(argv, stdin_bytes=stdin_bytes)
        if not ok or not isinstance(data, dict) or data.get("answer") != "done":
            return False, data, None
        receipt = data.get("receipt")
        if receipt is not None:
            if not isinstance(receipt, dict):
                return False, data, None
            if "verb" in receipt and receipt.get("verb") != verb:
                return False, data, None
            if "place" in receipt and normalize_place(receipt.get("place")) != place:
                return False, data, None
            if self.machine is not None and "machine" in receipt and receipt.get("machine") != self.machine:
                return False, data, None
            if "actor" in receipt:
                actor = receipt.get("actor")
                if (
                    not isinstance(actor, dict)
                    or actor.get("kind") != "Person"
                    or not isinstance(actor.get("id"), str)
                    or not actor["id"]
                ):
                    return False, data, None
                if self.actor_id is not None and self.actor_id != actor["id"]:
                    return False, data, None
                self.actor_id = actor["id"]
            at_ms = to_stamp(receipt.get("at"))
            if at_ms is not None:
                if self.server_time_ms is None or at_ms > self.server_time_ms:
                    self.server_time_ms = at_ms
            self.has_receipt = True
        elif self.has_receipt:
            return False, data, None
        return True, data.get("output"), receipt


# ---------------------------------------------------------------------------
# Scoped override & status derivation
# ---------------------------------------------------------------------------


def is_clock_key(key):
    return key in CLOCK_KEYS or CLOCK_KEY_SUFFIX_RE.search(key) is not None


def _parse_override_dict(obj):
    raw_line = None
    for field in ("line", "override_line", "override", "summary", "text", "reason", "message", "note", "detail", "body"):
        cand = obj.get(field)
        if isinstance(cand, str) and cand.strip():
            raw_line = cand
            break
    line = one_line(raw_line) if raw_line is not None else None
    raw_status = obj.get("status")
    status_str = raw_status.strip().lower() if isinstance(raw_status, str) and raw_status.strip() else ""
    label = None
    raw_label = obj.get("label")
    if isinstance(raw_label, str) and raw_label.strip():
        label = raw_label.strip().lower()
    elif obj.get("paused") is True or status_str == "paused":
        label = "paused"
    elif line and PAUSED_RE.search(line):
        label = "paused"
    if label == "paused" and line is None:
        line = "paused"
    override_status = (
        status_str if status_str in ("blocked", "waiting", "busy", "stale", "idle") else None
    )
    raw_blocks = obj.get("blocks")
    blocks = []
    if isinstance(raw_blocks, list):
        for item in raw_blocks:
            if isinstance(item, str) and item.strip():
                blocks.append(one_line(item))
    elif isinstance(raw_blocks, str) and raw_blocks.strip():
        blocks.append(one_line(raw_blocks))
    raw_who = obj.get("who")
    who = one_line(raw_who) if isinstance(raw_who, str) and raw_who.strip() else None
    raw_next = obj.get("next")
    next_text = one_line(raw_next) if isinstance(raw_next, str) and raw_next.strip() else None
    raw_room = obj.get("room")
    room = raw_room.strip() if isinstance(raw_room, str) and raw_room.strip() else None
    return {
        "line": line,
        "label": label,
        "override_status": override_status,
        "blocks": blocks,
        "who": who,
        "next": next_text,
        "room": room,
    }


def parse_override_body(text):
    """Parse override fields from note text; ignore all clock fields."""
    stripped = (text or "").strip()
    empty = {
        "line": None,
        "label": None,
        "override_status": None,
        "blocks": [],
        "who": None,
        "next": None,
        "room": None,
        "rooms": {},
    }
    if not stripped:
        return empty
    if stripped.startswith("{"):
        try:
            obj = strict_json_loads(stripped)
        except ValueError:
            obj = None
        if isinstance(obj, dict):
            rooms_map = {}
            raw_rooms = obj.get("rooms")
            if isinstance(raw_rooms, dict):
                for rid, entry in raw_rooms.items():
                    if isinstance(rid, str) and rid and isinstance(entry, dict):
                        parsed_entry = _parse_override_dict(entry)
                        parsed_entry["room"] = rid
                        rooms_map[rid] = parsed_entry
            elif obj and all(isinstance(v, dict) for v in obj.values()):
                for rid, entry in obj.items():
                    if isinstance(rid, str) and rid:
                        parsed_entry = _parse_override_dict(entry)
                        parsed_entry["room"] = rid
                        rooms_map[rid] = parsed_entry
            top = _parse_override_dict(obj)
            top["rooms"] = rooms_map
            return top

    line = None
    label = None
    override_status = None
    blocks = []
    who = None
    next_text = None
    room = None
    fallback_lines = []
    for raw in stripped.splitlines():
        entry = raw.strip()
        if not entry:
            continue
        sep = ":" if ":" in entry else ("=" if "=" in entry else None)
        if sep is not None:
            key_raw, _, val_raw = entry.partition(sep)
            key = key_raw.strip().lower()
            val = val_raw.strip()
            if is_clock_key(key):
                continue
            if key in ("line", "override_line", "summary", "override", "reason", "message"):
                if val:
                    line = one_line(val)
                continue
            if key == "label":
                if val:
                    label = val.lower()
                continue
            if key == "status":
                low = val.lower()
                if low == "paused":
                    label = "paused"
                elif low in ("blocked", "waiting", "busy", "stale", "idle"):
                    override_status = low
                continue
            if key in ("block", "blocks"):
                if val:
                    blocks.append(one_line(val))
                continue
            if key == "who":
                if val:
                    who = one_line(val)
                continue
            if key == "next":
                if val:
                    next_text = one_line(val)
                continue
            if key == "room":
                if val:
                    room = val
                continue
            if key == "paused":
                label = "paused"
                if val and line is None:
                    line = one_line(entry)
                continue
        fallback_lines.append(entry)

    if line is None and fallback_lines:
        line = one_line(fallback_lines[0])
    if label is None and line and PAUSED_RE.search(line):
        label = "paused"
    if label == "paused" and line is None:
        line = "paused"
    return {
        "line": line,
        "label": label,
        "override_status": override_status,
        "blocks": blocks,
        "who": who,
        "next": next_text,
        "room": room,
        "rooms": {},
    }


def unpack_note_response(out):
    """Accept `{note: {...}, text: ...}` (notes.brief.view) or flat note record `{note: id, ...}`."""
    if not isinstance(out, dict):
        return None
    if isinstance(out.get("note"), dict):
        return {
            "note": out["note"],
            "text": out.get("text") if isinstance(out.get("text"), str) else "",
        }
    if isinstance(out.get("note"), str):
        return {
            "note": out,
            "text": out.get("text") if isinstance(out.get("text"), str) else "",
        }
    return None


def read_note_via_memory(door, place, note_id, pin=None):
    """Scoped Memory fallback for seats (e.g. guest) holding memory.read without notes.brief.view."""
    parsed_key = normalize_row_key(note_id)
    if parsed_key is None:
        return None
    row_key, _ = parsed_key
    ok_row, row_out, _ = door.call("memory.read_row", place, row_key)
    if not ok_row or not isinstance(row_out, dict) or not isinstance(row_out.get("row"), dict):
        return None
    row = row_out["row"]
    if row.get("kind") not in ("notes.note", "notes.private_note"):
        return None
    stamp = row.get("stamp") if isinstance(row.get("stamp"), dict) else {}
    written_ms = stamp.get("when")
    ok_doc, doc_seen, _ = door.call(
        "memory.read_document_at",
        place,
        {"document": {"entity": note_id, "fork": None}, "at": pin},
    )
    if not ok_doc or not isinstance(doc_seen, dict):
        return None
    return {
        "note": {
            "note": note_id,
            "status": "Active",
            "written": written_ms,
            "edited": written_ms,
            "pin": doc_seen.get("pin"),
            "version": doc_seen.get("version"),
            "about": [],
            "key": row_key,
        },
        "text": doc_seen.get("text") if isinstance(doc_seen.get("text"), str) else "",
        "row_place": normalize_place(row.get("place")),
    }


def read_scoped_override(
    door, place, spec, visible_map, selected_ids, focus_room, can_place, is_installed, notes_list
):
    if not isinstance(spec, dict):
        return None
    note_id = spec.get("note")
    if not isinstance(note_id, str) or not note_id:
        return None
    brief = None
    note_call_place = place
    cand_places = dedup_places(
        place,
        visible_map.get(focus_room),
        world_room_place(place),
        *(visible_map.get(rid) for rid in selected_ids),
    )
    if is_installed("notes.brief.view"):
        for cplace in cand_places:
            ok, out, _ = door.call("notes.brief.view", cplace, {"note": note_id})
            unpacked = unpack_note_response(out) if ok else None
            if unpacked is not None:
                brief = unpacked
                note_call_place = cplace
                break
    if brief is None and is_installed("memory.read_row") and is_installed("memory.read_document_at"):
        for cplace in cand_places:
            out = read_note_via_memory(door, cplace, note_id, None)
            if out is not None:
                brief = out
                note_call_place = cplace
                break
    if brief is None:
        for entry in notes_list:
            if (
                isinstance(entry, dict)
                and entry.get("note") == note_id
                and isinstance(entry.get("text"), str)
            ):
                brief = {"note": entry, "text": entry["text"]}
                break
    if brief is None:
        return None
    note_seen = brief.get("note")
    if not isinstance(note_seen, dict) or note_seen.get("status") == "Archived":
        return None
    written_ms = to_stamp(note_seen.get("written"))
    edited_ms = to_stamp(note_seen.get("edited"))
    head_pin = note_seen.get("pin")
    pin = spec.get("pin")
    text = brief.get("text") if isinstance(brief.get("text"), str) else ""
    stamp_ms = edited_ms if edited_ms is not None else written_ms

    if isinstance(pin, str) and pin:
        if head_pin == pin:
            stamp_ms = edited_ms if edited_ms is not None else written_ms
        else:
            ok_doc, doc_seen, _ = door.call(
                "memory.read_document_at",
                note_call_place,
                {"document": {"entity": note_id, "fork": None}, "at": pin},
            )
            if not ok_doc or not isinstance(doc_seen, dict):
                return None
            text = doc_seen.get("text") if isinstance(doc_seen.get("text"), str) else ""
            stamp_ms = written_ms
    elif pin is not None:
        return None

    if stamp_ms is None:
        return None

    parsed = parse_override_body(text)
    explicit_room = parsed["room"]
    target_room = None
    if explicit_room:
        if explicit_room in visible_map:
            target_room = explicit_room
        else:
            target_room = None
    else:
        for about_id in note_seen.get("about") or []:
            if isinstance(about_id, str) and about_id in visible_map:
                target_room = about_id
                break
        if not target_room and is_installed("memory.read_row") and isinstance(note_seen.get("key"), dict):
            ok_row, row_out, _ = door.call("memory.read_row", note_call_place, note_seen["key"])
            if ok_row and isinstance(row_out, dict) and isinstance(row_out.get("row"), dict):
                note_place = normalize_place(row_out["row"].get("place"))
                if note_place is not None:
                    matching = [rid for rid, rpl in visible_map.items() if rpl == note_place]
                    if len(matching) == 1:
                        target_room = matching[0]
        if not target_room:
            target_room = focus_room

    visible_rooms_override = {
        rid: entry for rid, entry in parsed["rooms"].items() if rid in visible_map
    }
    return {
        "note": note_id,
        "pin": pin if isinstance(pin, str) and pin else head_pin,
        "line": parsed["line"],
        "label": parsed["label"],
        "override_status": parsed["override_status"],
        "blocks": parsed["blocks"],
        "who": parsed["who"],
        "next": parsed["next"],
        "room": target_room,
        "rooms": visible_rooms_override,
        "written_ms": written_ms if written_ms is not None else stamp_ms,
        "stamp_ms": stamp_ms,
    }


def override_for_room(override, room_id):
    if not isinstance(override, dict):
        return None
    rooms_map = override.get("rooms")
    if isinstance(rooms_map, dict) and room_id in rooms_map:
        entry = rooms_map[room_id]
        return {
            "line": entry["line"],
            "label": entry["label"],
            "override_status": entry["override_status"],
            "blocks": entry["blocks"],
            "who": entry["who"],
            "next": entry["next"],
            "written_ms": override["written_ms"],
            "stamp_ms": override["stamp_ms"],
        }
    if override.get("room") == room_id:
        return {
            "line": override["line"],
            "label": override["label"],
            "override_status": override["override_status"],
            "blocks": override["blocks"],
            "who": override["who"],
            "next": override["next"],
            "written_ms": override["written_ms"],
            "stamp_ms": override["stamp_ms"],
        }
    return None


def task_timestamps(task, tries_seen):
    stamps = []
    if is_int(task.get("done_at")):
        stamps.append(task["done_at"])
    if isinstance(tries_seen, dict):
        if is_int(tries_seen.get("made_at")):
            stamps.append(tries_seen["made_at"])
        for entry in tries_seen.get("tries") or []:
            if isinstance(entry, dict):
                if is_int(entry.get("at")):
                    stamps.append(entry["at"])
                ended = entry.get("ended")
                if isinstance(ended, dict) and is_int(ended.get("at")):
                    stamps.append(ended["at"])
        for bucket in ("results", "declined", "dispositions", "pauses"):
            for entry in tries_seen.get(bucket) or []:
                if isinstance(entry, dict) and is_int(entry.get("at")):
                    stamps.append(entry["at"])
    return stamps


def open_room_asks_from_turns(turns):
    answered_messages = set()
    for turn in turns:
        row = turn.get("row") if isinstance(turn, dict) else None
        if isinstance(row, dict) and isinstance(row.get("answers"), str):
            answered_messages.add(row["answers"])
    open_asks = []
    for turn in turns:
        if not isinstance(turn, dict):
            continue
        row = turn.get("row")
        if not isinstance(row, dict):
            continue
        addressed = row.get("addressed_to") or []
        asks_again = row.get("asks_again") is not None
        if (not addressed and not asks_again) or row.get("answers") is not None:
            continue
        messages = turn.get("messages") or []
        msg_ids = {
            m.get("message")
            for m in messages
            if isinstance(m, dict) and isinstance(m.get("message"), str)
        }
        if msg_ids & answered_messages:
            continue
        first_text = ""
        for m in messages:
            if isinstance(m, dict) and isinstance(m.get("text"), str) and m["text"].strip():
                first_text = one_line(m["text"])
                break
        open_asks.append(
            {
                "kind": "talk_ask",
                "id": turn.get("turn"),
                "at": row.get("at"),
                "asker": row.get("author"),
                "text": first_text,
            }
        )
    return open_asks


def member_label(who, roster_entry, people_labels):
    if isinstance(roster_entry, dict) and roster_entry.get("label"):
        return roster_entry["label"]
    if who in people_labels and people_labels[who]:
        return people_labels[who]
    return who


def derive_lane(
    room_id,
    room_place,
    focus_room,
    roster_members,
    turns,
    room_head,
    last_activity_at,
    place_asks,
    caller_asks,
    tasks,
    tries_by_task,
    questions,
    checkin_asks,
    override,
    now_ms,
    stale_hours,
    stale_ms,
    people_labels,
):
    current_members = [m for m in roster_members if isinstance(m, dict) and m.get("in_now")]
    live_tasks = [
        t
        for t in tasks
        if t.get("state") not in ("Done", "Failed", "Cancelled", "Settled", "Withdrawn")
    ]
    blocked_tasks = [
        t
        for t in live_tasks
        if t.get("state") in ("Blocked", "Forked", "Unconfirmed")
        or bool(t.get("blocked_on"))
        or (bool(t.get("waits_on")) and t.get("ready") is False)
    ]
    taken_tasks = [
        t for t in live_tasks if t.get("state") == "Taken" and t not in blocked_tasks
    ]
    waiting_tasks = [
        t
        for t in live_tasks
        if t.get("state") in ("Assigned", "Open", "Asked") and t not in blocked_tasks
    ]

    turn_asks = open_room_asks_from_turns(turns)
    all_open_asks = []
    seen_ask_ids = set()
    for item in list(place_asks) + turn_asks + list(caller_asks):
        aid = item.get("id") or item.get("turn")
        if aid and aid in seen_ask_ids:
            continue
        if aid:
            seen_ask_ids.add(aid)
        all_open_asks.append(item)
    for q in questions:
        if isinstance(q, dict):
            all_open_asks.append(
                {
                    "kind": "task_question",
                    "id": q.get("ask"),
                    "at": q.get("asked_at"),
                    "asker": q.get("asker"),
                    "text": one_line(q.get("question") or ""),
                }
            )
    for ask in checkin_asks:
        if isinstance(ask, dict):
            ask_place = normalize_place(ask.get("place"))
            if ask_place is not None and ask_place == room_place:
                all_open_asks.append(
                    {
                        "kind": "checkin_ask",
                        "id": ask.get("ask"),
                        "at": ask.get("opened_at"),
                        "asker": ask.get("asker"),
                        "text": one_line(ask.get("class") or "open ask"),
                    }
                )

    followed_turns = set()
    head_turn = None
    for turn in turns:
        if not isinstance(turn, dict):
            continue
        if room_head and turn.get("turn") == room_head:
            head_turn = turn
        row = turn.get("row")
        if isinstance(row, dict) and isinstance(row.get("follows"), str):
            followed_turns.add(row["follows"])
    if head_turn is None and turns:
        head_turn = next(
            (t for t in turns if isinstance(t, dict) and t.get("turn") not in followed_turns),
            turns[0],
        )
    latest_turn_incomplete = bool(
        isinstance(head_turn, dict) and head_turn.get("end") == "Incomplete"
    )

    work_stamps = []
    if last_activity_at is not None:
        work_stamps.append(last_activity_at)
    member_last_ms = {}
    member_turn_seen = set()
    member_active_state = {}

    # Order head_turn first, then remaining unfollowed turns, then older turns so same-ms
    # causal replies beat their parent turns.
    ordered_turns = []
    if isinstance(head_turn, dict):
        ordered_turns.append(head_turn)
    for turn in turns:
        if turn is not head_turn and isinstance(turn, dict) and turn.get("turn") not in followed_turns:
            ordered_turns.append(turn)
    for turn in turns:
        if turn is not head_turn and isinstance(turn, dict) and turn.get("turn") in followed_turns:
            ordered_turns.append(turn)

    for turn in ordered_turns:
        row = turn.get("row")
        if not isinstance(row, dict):
            continue
        at_ms = to_stamp(row.get("at"))
        author = row.get("author")
        if at_ms is not None:
            work_stamps.append(at_ms)
            if isinstance(author, str):
                prev = member_last_ms.get(author)
                if prev is None or at_ms > prev:
                    member_last_ms[author] = at_ms
        if isinstance(author, str) and author not in member_turn_seen:
            member_turn_seen.add(author)
            if turn.get("end") == "Incomplete":
                member_active_state.setdefault(author, "busy")

    for ask in place_asks:
        if isinstance(ask, dict):
            ask_at = to_stamp(ask.get("at"))
            if ask_at is not None:
                work_stamps.append(ask_at)
    for q in questions:
        if isinstance(q, dict):
            q_at = to_stamp(q.get("asked_at"))
            if q_at is not None:
                work_stamps.append(q_at)

    has_open_pause = False
    for task in tasks:
        tid = task.get("task")
        t_tries = tries_by_task.get(tid)
        stamps = task_timestamps(task, t_tries)
        work_stamps.extend(stamps)
        latest_t = max(stamps) if stamps else None
        if isinstance(t_tries, dict):
            for pause in t_tries.get("pauses") or []:
                if isinstance(pause, dict) and pause.get("resumes") is None:
                    has_open_pause = True
        for person_field in ("holder", "assignee"):
            pid = task.get(person_field)
            if isinstance(pid, str):
                if latest_t is not None:
                    prev = member_last_ms.get(pid)
                    if prev is None or latest_t > prev:
                        member_last_ms[pid] = latest_t
                if task in blocked_tasks:
                    member_active_state[pid] = "blocked"
                elif task in taken_tasks and member_active_state.get(pid) != "blocked":
                    member_active_state[pid] = "busy"
                elif task in waiting_tasks and pid not in member_active_state:
                    member_active_state[pid] = "waiting"

    last_visible_time_ms = max(work_stamps) if work_stamps else None

    # Scoped override check (server record numeric ms stamp only).
    lane_override = override_for_room(override, room_id)
    applies_override = lane_override is not None
    override_written_ms = lane_override["written_ms"] if applies_override else None
    override_stamp_ms = lane_override["stamp_ms"] if applies_override else None
    override_status = lane_override.get("override_status") if applies_override else None
    override_blocks = list(lane_override.get("blocks") or []) if applies_override else []
    override_is_blocked = applies_override and (
        override_status == "blocked" or bool(override_blocks)
    )
    override_active = False
    override_line = None
    override_label = None
    override_next = None
    override_who = None
    if applies_override:
        if (
            override_is_blocked
            or last_visible_time_ms is None
            or override_stamp_ms >= last_visible_time_ms
        ):
            override_active = True
            override_line = lane_override.get("line")
            override_label = lane_override.get("label")
            override_next = lane_override.get("next")
            override_who = lane_override.get("who")

    effective_last_ms = last_visible_time_ms
    if override_active and override_stamp_ms is not None:
        if effective_last_ms is None or override_stamp_ms > effective_last_ms:
            effective_last_ms = override_stamp_ms

    stale = bool(
        stale_ms is not None
        and effective_last_ms is not None
        and now_ms is not None
        and now_ms >= effective_last_ms
        and (now_ms - effective_last_ms) >= stale_ms
    )

    blocks = [
        {
            "task": task.get("task"),
            "state": task.get("state"),
            "line": safe_text(one_line(task.get("line") or "")),
            "blocked_on": list(task.get("blocked_on") or task.get("waits_on") or []),
        }
        for task in blocked_tasks
    ]
    if override_active:
        for blk_text in override_blocks:
            blocks.append(
                {
                    "task": None,
                    "state": "Blocked",
                    "line": safe_text(blk_text),
                    "blocked_on": [],
                }
            )

    if blocks or override_is_blocked:
        status = "blocked"
    elif stale:
        status = "stale"
    elif taken_tasks or latest_turn_incomplete:
        status = "busy"
    elif all_open_asks or waiting_tasks:
        status = "waiting"
    elif override_active and override_status in ("waiting", "busy", "stale", "idle"):
        status = override_status
    elif last_activity_at is not None:
        status = "busy"
    else:
        status = "idle"

    label = (
        override_label
        if (override_active and override_label)
        else ("paused" if has_open_pause else None)
    )
    paused = label == "paused"

    last_visible_work = None
    if blocked_tasks:
        t0 = blocked_tasks[0]
        last_visible_work = f"task {t0.get('task')}: {one_line(t0.get('line') or '')}"
    elif taken_tasks:
        t0 = taken_tasks[0]
        last_visible_work = f"task {t0.get('task')}: {one_line(t0.get('line') or '')}"
    elif isinstance(head_turn, dict):
        t0 = head_turn
        msg_txt = ""
        for m in t0.get("messages") or []:
            if isinstance(m, dict) and isinstance(m.get("text"), str) and m["text"].strip():
                msg_txt = one_line(m["text"])
                break
        last_visible_work = (
            f"turn {t0.get('turn')}: {msg_txt}" if msg_txt else f"turn {t0.get('turn')}"
        )
    elif waiting_tasks:
        t0 = waiting_tasks[0]
        last_visible_work = f"task {t0.get('task')}: {one_line(t0.get('line') or '')}"
    elif tasks:
        t0 = tasks[0]
        last_visible_work = f"task {t0.get('task')}: {one_line(t0.get('line') or '')}"
    elif last_activity_at is not None:
        last_visible_work = f"activity at {last_activity_at}"

    next_action = None
    if override_active and override_next:
        next_action = override_next
    elif blocks:
        next_action = f"unblock: {blocks[0]['line']}"
    elif all_open_asks:
        ask0 = all_open_asks[0]
        next_action = f"answer ask: {ask0.get('text') or ask0.get('id')}"
    elif taken_tasks:
        next_action = f"continue: {one_line(taken_tasks[0].get('line') or '')}"
    elif waiting_tasks:
        next_action = f"start: {one_line(waiting_tasks[0].get('line') or '')}"
    elif stale and last_visible_work:
        next_action = f"follow up stale: {last_visible_work}"

    if override_active and override_line:
        line = override_line
    elif blocks:
        line = f"blocked: {blocks[0]['line']}"
    elif override_is_blocked:
        line = "blocked"
    elif stale:
        line = f"stale: {last_visible_work or 'no recent progress'}"
    elif taken_tasks:
        line = f"busy: {one_line(taken_tasks[0].get('line') or '')}"
    elif latest_turn_incomplete:
        line = f"busy: {last_visible_work or 'turn in progress'}"
    elif all_open_asks:
        line = f"waiting: {all_open_asks[0].get('text') or 'open ask'}"
    elif waiting_tasks:
        line = f"waiting: {one_line(waiting_tasks[0].get('line') or '')}"
    elif last_activity_at is not None:
        line = f"busy: {last_visible_work or 'recent activity'}"
    else:
        line = "idle"

    roster_out = []
    who_out = []
    for member in sorted(current_members, key=lambda m: str(m.get("who") or "")):
        pid = member.get("who")
        if not isinstance(pid, str):
            continue
        m_last = member_last_ms.get(pid)
        m_stale = bool(
            stale_ms is not None
            and m_last is not None
            and now_ms is not None
            and now_ms >= m_last
            and (now_ms - m_last) >= stale_ms
        )
        m_state = member_active_state.get(pid)
        if m_state == "blocked":
            m_status = "blocked"
        elif m_stale:
            m_status = "stale"
        elif m_state in ("busy", "waiting"):
            m_status = m_state
        else:
            m_status = "idle"
        display = safe_text(member_label(pid, member, people_labels))
        who_out.append(display)
        roster_out.append(
            {
                "who": pid,
                "label": display,
                "agent": bool(member.get("agent")),
                "in_now": True,
                "role": member.get("role"),
                "state": m_status,
                "idle": m_status == "idle",
                "last_visible_time_ms": m_last,
            }
        )
    if override_active and override_who:
        safe_who = safe_text(override_who)
        if safe_who and safe_who not in who_out:
            who_out.append(safe_who)

    return {
        "room": room_id,
        "place": room_place,
        "focus": room_id == focus_room,
        "status": status,
        "label": label,
        "paused": paused,
        "line": safe_text(line),
        "override_line": safe_text(override_line) if override_line is not None else None,
        "who": who_out,
        "roster": roster_out,
        "last_visible_work": safe_text(last_visible_work) if last_visible_work else None,
        "last_activity_at": last_activity_at,
        "last_visible_time_ms": last_visible_time_ms,
        "override_written_ms": override_written_ms if applies_override else None,
        "override_stamp_ms": override_stamp_ms if applies_override else None,
        "override_active": override_active,
        "stamp_ms": effective_last_ms,
        "blocks": blocks,
        "stale": stale,
        "stale_hours": stale_hours,
        "next": safe_text(next_action) if next_action else None,
    }


def _section(entries, freshness_ms):
    present = bool(entries)
    return {
        "label": "present" if present else "absent",
        "freshness_ms": freshness_ms if present else None,
        "entries": strip_reserved_keys(entries),
    }


def _max_stamp(values, fallback=None):
    stamps = [to_stamp(v) for v in values]
    stamps = [s for s in stamps if s is not None]
    return max(stamps) if stamps else fallback


def build_directory(
    door,
    place,
    frame,
    can_place,
    tools,
    people_out,
    people_labels,
    lanes,
    notes_list,
    source_brief,
    source_stamp_ms,
    artifacts_list,
    checkin_asks,
    visible_places,
    all_room_tasks,
    all_room_asks,
    all_room_questions,
):
    # Timers from schedule.read_due
    timers = []
    if can_place("schedule.read_due"):
        ok, due_list, _ = door.call("schedule.read_due", place, None)
        if ok and isinstance(due_list, list):
            for due in due_list:
                if isinstance(due, dict):
                    timers.append(
                        {
                            "job": due.get("job"),
                            "subject": due.get("subject"),
                            "due_at_ms": due.get("due_at"),
                            "occurrence_ms": due.get("occurrence"),
                            "requested": bool(due.get("requested")),
                            "failures": due.get("failures", 0),
                            "lapses": bool(due.get("lapses")),
                        }
                    )

    # Owners: NEVER leak hidden room peers to a narrower seat via vault-wide people.read.
    rooms_by_person = {}
    for lane in lanes:
        for member in lane["roster"]:
            rooms_by_person.setdefault(member["who"], []).append(lane["room"])
    visible_people = set(rooms_by_person.keys())
    if door.actor_id:
        visible_people.add(door.actor_id)
    if isinstance(frame.get("lead"), str) and frame["lead"]:
        visible_people.add(frame["lead"])
    people_kinds = {}
    if isinstance(people_out, dict):
        for entry in people_out.get("people") or []:
            if isinstance(entry, list) and len(entry) >= 2 and isinstance(entry[0], str):
                people_kinds[entry[0]] = entry[1]
                if door.is_owner():
                    visible_people.add(entry[0])
    owners = [
        {
            "who": pid,
            "label": safe_text(people_labels.get(pid) or pid),
            "kind": people_kinds.get(pid, "Unknown"),
            "lanes": sorted(rooms_by_person.get(pid, [])),
        }
        for pid in sorted(visible_people)
    ]

    # Fleet (machine.read + gpu.machine.list)
    fleet_entries = []
    if can_place("machine.read"):
        ok, machines, _ = door.call("machine.read", place, None)
        if ok and isinstance(machines, list):
            for m in machines:
                if isinstance(m, dict):
                    fleet_entries.append(
                        {
                            "kind": "machine",
                            "machine": m.get("machine"),
                            "name": safe_text(m.get("name") or ""),
                            "class": m.get("class"),
                            "home": bool(m.get("home")),
                            "device": m.get("device"),
                        }
                    )
    if can_place("gpu.machine.list"):
        ok, gpu_machines, _ = door.call("gpu.machine.list", place, None)
        if ok and isinstance(gpu_machines, list):
            for gm in gpu_machines:
                if isinstance(gm, dict):
                    fleet_entries.append(
                        {
                            "kind": "gpu_machine",
                            "machine": gm.get("machine"),
                            "offer": gm.get("offer"),
                        }
                    )
    fleet_section = _section(fleet_entries, source_stamp_ms)

    # Usage (line.read for requested lines + usage / usage:* notes)
    usage_entries = []
    req_lines = (frame.get("input") or {}).get("lines")
    if isinstance(req_lines, list) and can_place("line.read"):
        for line_id in req_lines:
            if isinstance(line_id, str) and line_id:
                ok, line_seen, _ = door.call("line.read", place, {"line": line_id})
                if ok and isinstance(line_seen, dict):
                    usage_entries.append(
                        {
                            "kind": "line",
                            "line": line_id,
                            "held": line_seen.get("held"),
                            "spent": line_seen.get("spent"),
                        }
                    )
    for note in notes_list:
        tags = note.get("tags") or []
        is_usage = note.get("kind") == "usage" or any(
            isinstance(t, str) and (t == "usage" or t.startswith("usage:")) for t in tags
        )
        if is_usage:
            usage_entries.append(
                {
                    "kind": "usage_note",
                    "note": note.get("note"),
                    "title": safe_text(note.get("title") or ""),
                    "freshness_ms": first_stamp(note.get("edited"), note.get("written")),
                }
            )
    usage_fresh = _max_stamp([e.get("freshness_ms") for e in usage_entries], source_stamp_ms)
    usage_section = _section(usage_entries, usage_fresh)

    # Jobs (gpu.order.list + visible room tasks + timers)
    job_entries = []
    if can_place("gpu.order.list"):
        ok, orders, _ = door.call("gpu.order.list", place, None)
        if ok and isinstance(orders, list):
            for order in orders:
                if isinstance(order, dict):
                    job_entries.append(
                        {
                            "kind": "gpu_order",
                            "order": order.get("order"),
                            "class": order.get("class"),
                            "state": order.get("state"),
                        }
                    )
    for room_id, task in all_room_tasks:
        job_entries.append(
            {
                "kind": "task",
                "lane": room_id,
                "task": task.get("task"),
                "line": safe_text(task.get("line") or ""),
                "state": task.get("state"),
                "holder": task.get("holder"),
            }
        )
    for timer in timers:
        job_entries.append(
            {
                "kind": "timer",
                "job": timer["job"],
                "due_at_ms": timer["due_at_ms"],
            }
        )
    jobs_fresh = _max_stamp(
        [t.get("done_at") for _, t in all_room_tasks] + [t.get("due_at_ms") for t in timers],
        source_stamp_ms,
    )
    jobs_section = _section(job_entries, jobs_fresh)

    # Review (views.needs_you + scoped checkin.open_asks + tasks.questions + open talk asks)
    review_entries = []
    if can_place("views.needs_you"):
        ok, page, _ = door.call(
            "views.needs_you",
            place,
            {"page": None, "after": None, "show": None},
        )
        if ok and isinstance(page, dict):
            for group in page.get("groups") or []:
                for item in (group.get("items") if isinstance(group, dict) else []) or []:
                    if isinstance(item, dict):
                        review_entries.append(
                            {
                                "kind": "needs_you",
                                "sort": item.get("sort"),
                                "exception": item.get("exception"),
                                "at_ms": item.get("at"),
                            }
                        )
    for ask in checkin_asks:
        if isinstance(ask, dict):
            ask_place = normalize_place(ask.get("place"))
            if ask_place is None or ask_place not in visible_places:
                continue
            review_entries.append(
                {
                    "kind": "checkin_ask",
                    "ask": ask.get("ask"),
                    "class": ask.get("class"),
                    "asker": ask.get("asker"),
                    "at_ms": ask.get("opened_at"),
                }
            )
    for room_id, q in all_room_questions:
        review_entries.append(
            {
                "kind": "task_question",
                "lane": room_id,
                "ask": q.get("ask"),
                "asker": q.get("asker"),
                "at_ms": q.get("asked_at"),
                "question": safe_text(one_line(q.get("question") or "")),
            }
        )
    for room_id, ask in all_room_asks:
        review_entries.append(
            {
                "kind": "talk_ask",
                "lane": room_id,
                "id": ask.get("id"),
                "asker": ask.get("asker"),
                "at_ms": ask.get("at"),
                "text": safe_text(one_line(ask.get("text") or "")),
            }
        )
    review_fresh = _max_stamp([e.get("at_ms") for e in review_entries], source_stamp_ms)
    review_section = _section(review_entries, review_fresh)

    # Result handles (artifacts + result notes + finished tasks)
    results = []
    for art in artifacts_list:
        if isinstance(art, dict) and isinstance(art.get("file"), str):
            fid = art["file"]
            results.append(
                {
                    "kind": "artifact",
                    "id": fid,
                    "handle": f"{RESULT_LINK_PREFIX}artifact/{fid}",
                    "name": safe_text(art.get("name") or ""),
                    "version": art.get("head"),
                    "freshness_ms": source_stamp_ms,
                }
            )
    for note in notes_list:
        if note.get("kind") == "result" or "result" in (note.get("tags") or []):
            nid = note.get("note")
            if isinstance(nid, str):
                results.append(
                    {
                        "kind": "note_result",
                        "id": nid,
                        "handle": f"{PAGE_LINK_PREFIX}{nid}",
                        "name": safe_text(note.get("title") or ""),
                        "version": note.get("pin"),
                        "freshness_ms": first_stamp(note.get("edited"), note.get("written")),
                    }
                )
    for room_id, task in all_room_tasks:
        if task.get("state") == "Done":
            tid = task.get("task")
            results.append(
                {
                    "kind": "task_result",
                    "id": tid,
                    "lane": room_id,
                    "handle": f"{RESULT_LINK_PREFIX}task/{tid}",
                    "name": safe_text(task.get("line") or ""),
                    "version": None,
                    "freshness_ms": task.get("done_at"),
                }
            )

    # Named page links (visible notes + requested input.pages; missing/unauthorized labelled absent)
    notes_by_title = {}
    notes_by_id = {}
    notes_by_tag = {}
    for note in notes_list:
        if not isinstance(note, dict) or note.get("status") == "Archived":
            continue
        nid = note.get("note")
        title = note.get("title") or ""
        if isinstance(nid, str):
            notes_by_id[nid] = note
            if title:
                notes_by_title.setdefault(title, note)
                notes_by_title.setdefault(title.lower(), note)
            for tag in note.get("tags") or []:
                if isinstance(tag, str) and tag:
                    notes_by_tag.setdefault(tag.lower(), note)

    pages = []
    seen_page_names = set()

    def add_page_from_note(name, note):
        seen_page_names.add(name)
        nid = note.get("note")
        note_fresh = to_stamp(note.get("edited"))
        if note_fresh is None:
            note_fresh = to_stamp(note.get("written"))
        pages.append(
            {
                "name": safe_text(name),
                "label": "present",
                "link": f"{PAGE_LINK_PREFIX}{nid}",
                "note": nid,
                "pin": note.get("pin"),
                "freshness_ms": note_fresh,
            }
        )

    def add_absent_page(name):
        seen_page_names.add(name)
        pages.append(
            {
                "name": safe_text(name),
                "label": "absent",
                "link": None,
                "note": None,
                "pin": None,
                "freshness_ms": None,
            }
        )

    if isinstance(source_brief, dict) and isinstance(source_brief.get("note"), dict):
        add_page_from_note("status", source_brief["note"])
    else:
        add_absent_page("status")

    req_pages = (frame.get("input") or {}).get("pages")
    if isinstance(req_pages, list):
        for entry in req_pages:
            if isinstance(entry, str) and entry.strip():
                pname = entry.strip()
                if pname in seen_page_names:
                    continue
                found = (
                    notes_by_id.get(pname)
                    or notes_by_title.get(pname)
                    or notes_by_title.get(pname.lower())
                    or notes_by_tag.get(pname.lower())
                )
                if found is not None:
                    add_page_from_note(pname, found)
                else:
                    add_absent_page(pname)
            elif isinstance(entry, dict):
                pname = str(entry.get("name") or "").strip()
                pnote = entry.get("note")
                if not pname or pname in seen_page_names:
                    continue
                found = None
                if isinstance(pnote, str) and pnote:
                    found = notes_by_id.get(pnote)
                    if found is None and can_place("notes.brief.view"):
                        for pplace in dedup_places(place, world_room_place(place)):
                            ok, brief, _ = door.call("notes.brief.view", pplace, {"note": pnote})
                            unpacked = unpack_note_response(brief) if ok else None
                            if unpacked is not None and unpacked["note"].get("status") != "Archived":
                                found = unpacked["note"]
                                break
                else:
                    found = (
                        notes_by_title.get(pname)
                        or notes_by_title.get(pname.lower())
                        or notes_by_tag.get(pname.lower())
                    )
                if found is not None:
                    add_page_from_note(pname, found)
                else:
                    add_absent_page(pname)

    for note in notes_list:
        if not isinstance(note, dict) or note.get("status") == "Archived":
            continue
        title = (note.get("title") or "").strip()
        if title and title not in seen_page_names:
            add_page_from_note(title, note)

    dir_fresh = _max_stamp(
        [source_stamp_ms]
        + [lane.get("stamp_ms") for lane in lanes]
        + [p.get("freshness_ms") for p in pages]
        + [usage_fresh, jobs_fresh, review_fresh],
        source_stamp_ms,
    )
    return strip_reserved_keys(
        {
            "freshness_ms": dir_fresh,
            "tools": tools,
            "timers": timers,
            "owners": owners,
            "pages": pages,
            "results": results,
            "fleet": fleet_section,
            "usage": usage_section,
            "jobs": jobs_section,
            "review": review_section,
        }
    )


def render_views(frame, actor_id, lanes, directory, source_stamp_ms, stale_hours):
    counts = {"blocked": 0, "busy": 0, "waiting": 0, "stale": 0, "idle": 0}
    for lane in lanes:
        counts[lane["status"]] = counts.get(lane["status"], 0) + 1

    lane_tags = []
    for lane in lanes:
        tag = f"{lane['room'][:10]}:{lane['status']}"
        if lane["label"]:
            tag += f"[{lane['label']}]"
        lane_tags.append(tag)
    phone_line = safe_text(
        f"lanes={len(lanes)} blocked={counts['blocked']} busy={counts['busy']} "
        f"waiting={counts['waiting']} stale={counts['stale']} idle={counts['idle']}"
        + (f" | {' '.join(lane_tags)}" if lane_tags else "")
    )

    summary_lines = [
        f"lead={frame.get('lead') or actor_id or '-'} source_stamp_ms={source_stamp_ms} "
        f"stale_hours={stale_hours if stale_hours is not None else 'unset'}",
        phone_line,
    ]
    for lane in lanes:
        lbl = f" [{lane['label']}]" if lane["label"] else ""
        who = ", ".join(lane["who"]) if lane["who"] else "-"
        nxt = f" | next: {lane['next']}" if lane["next"] else ""
        summary_lines.append(
            f"- {lane['room']} {lane['status']}{lbl} ({who}): {lane['line']} "
            f"[stamp_ms={lane['stamp_ms']}]{nxt}"
        )
    for page in directory["pages"]:
        if page["label"] == "present":
            summary_lines.append(
                f"- page {page['name']}: {page['link']} (freshness_ms={page['freshness_ms']})"
            )
        else:
            summary_lines.append(f"- page {page['name']}: absent")
    opening_summary = safe_text("\n".join(summary_lines))

    md = [
        "# Status and Page Directory",
        "",
        "## Phone Line",
        phone_line,
        "",
        "## Opening Summary",
        opening_summary,
        "",
        "## Lanes",
    ]
    if not lanes:
        md.append("- none")
    for lane in lanes:
        lbl = f" label={lane['label']}" if lane["label"] else ""
        roster_desc = ", ".join(
            f"{m['label']}({m['state']})" for m in lane["roster"]
        ) or "-"
        md.append(
            f"- lane={lane['room']} state={lane['status']}{lbl} stale={lane['stale']} "
            f"who=[{roster_desc}] line={lane['line']} "
            f"last_activity_at={lane['last_activity_at']} "
            f"last_visible_time_ms={lane['last_visible_time_ms']} "
            f"override_written_ms={lane['override_written_ms']} "
            f"override_stamp_ms={lane['override_stamp_ms']}"
        )
        for blk in lane["blocks"]:
            md.append(f"  - block: {blk['line']} ({blk['state']})")
        if lane["next"]:
            md.append(f"  - next: {lane['next']}")

    md.extend(["", "## Pages"])
    for page in directory["pages"]:
        if page["label"] == "present":
            md.append(
                f"- {page['name']}: present link={page['link']} "
                f"freshness_ms={page['freshness_ms']}"
            )
        else:
            md.append(f"- {page['name']}: absent")

    md.extend(["", "## Directory"])
    md.append(f"- tools: {len(directory['tools'])}")
    md.append(f"- timers: {len(directory['timers'])}")
    md.append(f"- owners: {len(directory['owners'])}")
    md.append(f"- results: {len(directory['results'])}")
    for name in ("fleet", "usage", "jobs", "review"):
        sec = directory[name]
        if sec["label"] == "present":
            md.append(
                f"- {name}: present count={len(sec['entries'])} "
                f"freshness_ms={sec['freshness_ms']}"
            )
        else:
            md.append(f"- {name}: absent")
    private_page = safe_text("\n".join(md))

    surface = strip_reserved_keys(
        {
            "kind": "scoped_assistant",
            "actor": actor_id,
            "lead": frame.get("lead"),
            "focus_lane": frame.get("room"),
            "phone_line": phone_line,
            "opening_summary": opening_summary,
            "private_page": private_page,
            "lane_ids": [lane["room"] for lane in lanes],
            "pages": directory["pages"],
        }
    )
    return phone_line, opening_summary, private_page, surface


def _fetch_note_from_list(notes_list, note_id):
    for entry in notes_list:
        if isinstance(entry, dict) and entry.get("note") == note_id:
            return {"note": entry, "text": entry.get("text") if isinstance(entry.get("text"), str) else ""}
    return None


def _read_last_activity(door, room_id, candidate_places, try_all_for_non_null):
    """Call talk.read.last_activity({"rooms": [room_id]}) and return numeric ms or None."""
    found = None
    for cplace in candidate_places:
        ok_la, la_out, _ = door.call(
            "talk.read.last_activity",
            cplace,
            {"rooms": [room_id]},
        )
        if not ok_la or not isinstance(la_out, dict):
            continue
        la_rooms = la_out.get("rooms")
        if not isinstance(la_rooms, list):
            continue
        matched = None
        for item in la_rooms:
            if isinstance(item, dict) and item.get("room") == room_id:
                matched = item
                break
        if matched is None and len(la_rooms) == 1 and isinstance(la_rooms[0], dict):
            matched = la_rooms[0]
        if matched is not None:
            val = to_stamp(matched.get("last_activity_at"))
            if val is not None:
                return val
            if not try_all_for_non_null:
                return None
            found = None
    return found


def op_status(door, frame, place):
    if not door.verify_vault(frame.get("vault"), place):
        return {"state": "refused", "refs": [], "reason": "vault-mismatch"}

    focus_room = frame.get("room")
    lead_id = frame.get("lead")
    source_id = frame.get("source")
    revision = frame.get("revision")
    if not isinstance(focus_room, str) or not focus_room:
        return {"state": "refused", "refs": [], "reason": "invalid-room"}
    if not isinstance(lead_id, str) or not lead_id:
        return {"state": "refused", "refs": [], "reason": "invalid-lead"}
    if not isinstance(source_id, str) or not source_id:
        return {"state": "refused", "refs": [], "reason": "invalid-source"}
    if not isinstance(revision, str) or not revision:
        return {"state": "refused", "refs": [], "reason": "invalid-revision"}

    stale_ok, stale_hours, stale_ms = stale_threshold_from_settings(frame.get("settings"))
    if not stale_ok:
        return {"state": "refused", "refs": [], "reason": "invalid-stale-hours"}

    inp = frame.get("input")
    if not isinstance(inp, dict):
        return {"state": "refused", "refs": [], "reason": "invalid-input"}
    raw_candidates = inp.get("rooms")
    if raw_candidates is not None:
        if not isinstance(raw_candidates, list) or not all(
            isinstance(r, str) for r in raw_candidates
        ):
            return {"state": "refused", "refs": [], "reason": "invalid-rooms"}

    granted = set()
    installed = set()
    tools = []
    ok_verbs, verb_list, _ = door.call("pack.list_verbs", place, None)
    verbs_known = ok_verbs and isinstance(verb_list, list)
    if verbs_known:
        for entry in verb_list:
            if not isinstance(entry, dict) or entry.get("not_here") is not None:
                continue
            vname = entry.get("name")
            if not isinstance(vname, str):
                continue
            installed.add(vname)
            if entry.get("granted"):
                granted.add(vname)
                tools.append(
                    {
                        "name": vname,
                        "owner": entry.get("owner"),
                        "writes": bool(entry.get("writes")),
                    }
                )
        tools.sort(key=lambda t: t["name"])

    def can_place(verb):
        return (not verbs_known) or (verb in granted)

    def is_installed(verb):
        return (not verbs_known) or (verb in installed)

    # Real scoped room discovery (never trust input.rooms as visibility proof).
    w_room_place = world_room_place(place)
    rooms_out = None
    for scope_place in dedup_places(place, w_room_place):
        ok_rooms, cand_out, _ = door.call("scope.read_rooms", scope_place, None)
        if ok_rooms and isinstance(cand_out, list):
            rooms_out = cand_out
            break
    if rooms_out is None:
        return {"state": "refused", "refs": [], "reason": "scope-access-denied"}

    visible_map = {}
    room_has_explicit_place = {}
    for entry in rooms_out:
        if isinstance(entry, dict) and isinstance(entry.get("room"), str) and entry["room"]:
            rid = entry["room"]
            rplace = normalize_place(entry.get("place"))
            if rplace is not None:
                visible_map[rid] = rplace
                room_has_explicit_place[rid] = True
            else:
                visible_map[rid] = place
                room_has_explicit_place[rid] = False

    if focus_room not in visible_map:
        return {"state": "refused", "refs": [], "reason": "focus-room-not-visible"}

    notes_list = []
    if is_installed("notes.list"):
        for nplace in dedup_places(place, visible_map[focus_room], w_room_place):
            ok_notes, n_out, _ = door.call(
                "notes.list",
                nplace,
                {
                    "kind": None,
                    "tag": None,
                    "about": None,
                    "count": 256,
                    "order": "edited",
                    "since": None,
                },
            )
            if ok_notes and isinstance(n_out, list):
                notes_list = n_out
                break

    # Verify source Notes id and pin against the vault through the caller's scoped door.
    source_brief = None
    source_places = dedup_places(place, visible_map[focus_room], w_room_place)
    if is_installed("notes.brief.view"):
        for splace in source_places:
            ok_src, src_out, _ = door.call("notes.brief.view", splace, {"note": source_id})
            unpacked = unpack_note_response(src_out) if ok_src else None
            if unpacked is not None:
                source_brief = unpacked
                break
    if source_brief is None and is_installed("memory.read_row") and is_installed("memory.read_document_at"):
        for splace in source_places:
            src_out = read_note_via_memory(door, splace, source_id, None)
            if src_out is not None:
                source_brief = src_out
                break
    if source_brief is None:
        source_brief = _fetch_note_from_list(notes_list, source_id)
    if source_brief is None or not isinstance(source_brief.get("note"), dict):
        return {"state": "refused", "refs": [], "reason": "source-not-visible"}
    src_note = source_brief["note"]
    src_pin = src_note.get("pin")
    # `source` and `revision` are the Notes id and pin: the pin alone, never its version.
    if (
        src_note.get("note") != source_id
        or src_note.get("status") == "Archived"
        or src_pin is None
        or not same_json(src_pin, revision)
    ):
        return {"state": "refused", "refs": [], "reason": "source-revision-mismatch"}

    source_stamp_ms = to_stamp(src_note.get("edited"))
    if source_stamp_ms is None:
        source_stamp_ms = to_stamp(src_note.get("written"))

    if isinstance(raw_candidates, list) and raw_candidates:
        wanted = {r for r in raw_candidates if isinstance(r, str) and r}
        wanted.add(focus_room)
        selected_ids = sorted(r for r in wanted if r in visible_map)
    else:
        selected_ids = sorted(visible_map.keys())

    people_out = None
    people_labels = {}
    if can_place("people.read"):
        ok_people, p_out, _ = door.call("people.read", place, None)
        if ok_people and isinstance(p_out, dict):
            people_out = p_out
            for pair in p_out.get("labels") or []:
                if isinstance(pair, list) and len(pair) >= 2 and isinstance(pair[0], str):
                    people_labels[pair[0]] = pair[1]

    checkin_asks = []
    if can_place("checkin.open_asks"):
        ok_ck, ck_out, _ = door.call("checkin.open_asks", place, None)
        if ok_ck and isinstance(ck_out, list):
            checkin_asks = ck_out

    caller_asks_by_room = {}
    if can_place("talk.read.asks"):
        ok_asks, asks_out, _ = door.call("talk.read.asks", place, None)
        if ok_asks and isinstance(asks_out, dict):
            for item in asks_out.get("asks") or []:
                if isinstance(item, dict) and isinstance(item.get("room"), str):
                    caller_asks_by_room.setdefault(item["room"], []).append(
                        {
                            "kind": "talk_ask",
                            "id": item.get("turn"),
                            "at": item.get("at"),
                            "asker": item.get("asker"),
                            "text": one_line(item.get("text") or ""),
                        }
                    )

    artifacts_list = []
    if can_place("artifacts.list"):
        ok_art, a_out, _ = door.call("artifacts.list", place, {"after": None, "count": 64})
        if ok_art and isinstance(a_out, list):
            artifacts_list = a_out

    override = read_scoped_override(
        door,
        place,
        inp.get("override"),
        visible_map,
        selected_ids,
        focus_room,
        can_place,
        is_installed,
        notes_list,
    )

    # Read each visible room through its own place so narrower grants are honoured.
    room_data = {}
    for room_id in selected_ids:
        rplace = visible_map[room_id]
        explicit_place = room_has_explicit_place.get(room_id, False)
        room_places = (
            [rplace] if explicit_place else dedup_places(rplace, w_room_place)
        )
        la_places = (
            dedup_places(rplace, w_room_place if rplace == place else None)
            if explicit_place
            else dedup_places(rplace, w_room_place)
        )

        members = []
        if is_installed("scope.read_roster"):
            for cplace in room_places:
                ok_ros, roster_out, _ = door.call(
                    "scope.read_roster",
                    cplace,
                    {"of": room_id, "within": {"from": None, "until": None}, "labels": True},
                )
                if ok_ros and isinstance(roster_out, dict):
                    members = roster_out.get("members") or []
                    break

        last_activity_at = None
        if is_installed("talk.read.last_activity"):
            last_activity_at = _read_last_activity(
                door,
                room_id,
                la_places,
                try_all_for_non_null=(not explicit_place) or (rplace == place),
            )

        turns = []
        room_head = None
        if is_installed("talk.read.room"):
            for cplace in room_places:
                ok_rm, page, _ = door.call(
                    "talk.read.room",
                    cplace,
                    {
                        "room": room_id,
                        "after": None,
                        "rows": 16,
                        "order": "NewestFirst",
                        "limit": None,
                    },
                )
                if ok_rm and isinstance(page, dict):
                    turns = page.get("turns") or []
                    if isinstance(page.get("head"), str):
                        room_head = page["head"]
                    break

        place_asks = []
        if is_installed("talk.read.place_asks"):
            for cplace in room_places:
                ok_pa, pa_out, _ = door.call("talk.read.place_asks", cplace, {"room": room_id})
                if ok_pa and isinstance(pa_out, dict):
                    place_asks = pa_out.get("items") or []
                    break

        tasks = []
        if is_installed("tasks.list"):
            for cplace in room_places:
                ok_tl, tl_out, _ = door.call(
                    "tasks.list",
                    cplace,
                    {
                        "asked": None,
                        "origin": None,
                        "role": None,
                        "live_only": False,
                        "count": 64,
                        "after": None,
                    },
                )
                if ok_tl and isinstance(tl_out, dict):
                    for item in tl_out.get("tasks") or []:
                        if isinstance(item, list) and len(item) >= 2 and isinstance(item[1], dict):
                            tasks.append(item[1])
                    break

        questions = []
        if is_installed("tasks.questions"):
            for cplace in room_places:
                ok_tq, tq_out, _ = door.call(
                    "tasks.questions", cplace, {"asker": None, "open_only": True}
                )
                if ok_tq and isinstance(tq_out, dict):
                    questions = tq_out.get("questions") or []
                    break

        room_data[room_id] = {
            "place": rplace,
            "members": members,
            "turns": turns,
            "room_head": room_head,
            "last_activity_at": last_activity_at,
            "place_asks": place_asks,
            "tasks": tasks,
            "questions": questions,
        }

    # The lead's read is rendered in the focus room's lane: that lane must be readable.
    if focus_room not in room_data:
        return {"state": "refused", "refs": [], "reason": "focus-room-not-visible"}

    # Prevent parent-place rooms from inheriting tasks/questions from narrower sub-places.
    visible_room_ids = sorted(room_data.keys())
    task_place_cache = {}
    for parent_id in visible_room_ids:
        parent_place = room_data[parent_id]["place"]
        has_whole_axis = any(
            parent_place.get(ax, "Whole") == "Whole"
            for ax in ("facet", "relationship", "project")
        )
        child_task_ids = set()
        child_question_ids = set()
        for child_id in visible_room_ids:
            if child_id == parent_id:
                continue
            if place_strictly_contains(parent_place, room_data[child_id]["place"]):
                for task in room_data[child_id]["tasks"]:
                    if isinstance(task.get("task"), str):
                        child_task_ids.add(task["task"])
                for q in room_data[child_id]["questions"]:
                    if isinstance(q, dict) and isinstance(q.get("ask"), str):
                        child_question_ids.add(q["ask"])
        if has_whole_axis and room_data[parent_id]["tasks"] and is_installed("memory.read_row"):
            kept_tasks = []
            for task in room_data[parent_id]["tasks"]:
                tid = task.get("task")
                if tid in child_task_ids:
                    continue
                if tid not in task_place_cache and isinstance(task.get("key"), dict):
                    ok_row, row_out, _ = door.call("memory.read_row", parent_place, task["key"])
                    if ok_row and isinstance(row_out, dict) and isinstance(row_out.get("row"), dict):
                        task_place_cache[tid] = normalize_place(row_out["row"].get("place"))
                    else:
                        task_place_cache[tid] = None
                tplace = task_place_cache.get(tid)
                if tplace is not None and tplace != parent_place:
                    continue
                kept_tasks.append(task)
            room_data[parent_id]["tasks"] = kept_tasks
        elif child_task_ids:
            room_data[parent_id]["tasks"] = [
                t for t in room_data[parent_id]["tasks"] if t.get("task") not in child_task_ids
            ]
        if child_question_ids or (has_whole_axis and task_place_cache):
            kept_questions = []
            for q in room_data[parent_id]["questions"]:
                if not isinstance(q, dict) or q.get("ask") in child_question_ids:
                    continue
                q_row = q.get("row")
                if isinstance(q_row, str) and q_row in task_place_cache:
                    q_place = task_place_cache[q_row]
                    if q_place is not None and q_place != parent_place:
                        continue
                kept_questions.append(q)
            room_data[parent_id]["questions"] = kept_questions

    # Fetch server timestamps of tasks via tasks.tries.
    tries_by_room = {}
    for room_id in visible_room_ids:
        rplace = room_data[room_id]["place"]
        tmap = {}
        if is_installed("tasks.tries"):
            for task in room_data[room_id]["tasks"][:16]:
                tid = task.get("task")
                if isinstance(tid, str):
                    ok_tr, tr_out, _ = door.call("tasks.tries", rplace, {"task": tid})
                    if ok_tr and isinstance(tr_out, dict):
                        tmap[tid] = tr_out
        tries_by_room[room_id] = tmap

    # Internal reference clock for evaluating `stale` only; NEVER emitted into `refs`.
    if door.server_time_ms is not None:
        now_ms = door.server_time_ms
    else:
        record_stamps = []
        if source_stamp_ms is not None:
            record_stamps.append(source_stamp_ms)
        if isinstance(override, dict) and override.get("stamp_ms") is not None:
            record_stamps.append(override["stamp_ms"])
        for rd in room_data.values():
            if rd["last_activity_at"] is not None:
                record_stamps.append(rd["last_activity_at"])
        wall_ms = int(time.time() * 1000)
        if record_stamps:
            max_rec = max(record_stamps)
            if abs(wall_ms - max_rec) <= 30 * 24 * MS_PER_HOUR:
                now_ms = wall_ms
            else:
                now_ms = max_rec
        else:
            now_ms = wall_ms

    lanes = []
    all_room_tasks = []
    all_room_asks = []
    all_room_questions = []
    visible_places = dedup_places(*(room_data[rid]["place"] for rid in visible_room_ids))
    for room_id in visible_room_ids:
        rd = room_data[room_id]
        for task in rd["tasks"]:
            all_room_tasks.append((room_id, task))
        for ask in rd["place_asks"]:
            all_room_asks.append((room_id, ask))
        for q in rd["questions"]:
            all_room_questions.append((room_id, q))
        lanes.append(
            derive_lane(
                room_id=room_id,
                room_place=rd["place"],
                focus_room=focus_room,
                roster_members=rd["members"],
                turns=rd["turns"],
                room_head=rd["room_head"],
                last_activity_at=rd["last_activity_at"],
                place_asks=rd["place_asks"],
                caller_asks=caller_asks_by_room.get(room_id, []),
                tasks=rd["tasks"],
                tries_by_task=tries_by_room[room_id],
                questions=rd["questions"],
                checkin_asks=checkin_asks,
                override=override,
                now_ms=now_ms,
                stale_hours=stale_hours,
                stale_ms=stale_ms,
                people_labels=people_labels,
            )
        )

    # Blocked first, then stable lane id (room).
    lanes.sort(key=lambda lane: (0 if lane["status"] == "blocked" else 1, lane["room"]))

    directory = build_directory(
        door=door,
        place=place,
        frame=frame,
        can_place=can_place,
        tools=tools,
        people_out=people_out,
        people_labels=people_labels,
        lanes=lanes,
        notes_list=notes_list,
        source_brief=source_brief,
        source_stamp_ms=source_stamp_ms,
        artifacts_list=artifacts_list,
        checkin_asks=checkin_asks,
        visible_places=visible_places,
        all_room_tasks=all_room_tasks,
        all_room_asks=all_room_asks,
        all_room_questions=all_room_questions,
    )
    phone_line, opening_summary, private_page, surface = render_views(
        frame=frame,
        actor_id=door.actor_id,
        lanes=lanes,
        directory=directory,
        source_stamp_ms=source_stamp_ms,
        stale_hours=stale_hours,
    )
    # The wire answer is exactly {state, refs, reason}, and every ref is a lane, in order.
    # The lead's one read (phone line, opening summary, private page, directory and the
    # scoped assistant surface) is rendered in its focus room's lane.
    read = strip_reserved_keys(
        {
            "lead": lead_id,
            "phone_line": phone_line,
            "opening_summary": opening_summary,
            "private_page": private_page,
            "directory": directory,
            "surface": surface,
        }
    )
    for lane in lanes:
        if lane["focus"]:
            lane["read"] = read
    return {"state": "done", "refs": lanes, "reason": "ok"}


# ---------------------------------------------------------------------------
# Fixed-version private deliverable link & range operations
# ---------------------------------------------------------------------------


def deliverable_denied():
    return {"state": "refused", "refs": [], "reason": SAFE_DELIVERABLE_DENIAL}


def encode_deliverable_link(payload):
    raw = encode_canonical(payload).encode("utf-8")
    token = base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")
    return LINK_PREFIX + token


def decode_deliverable_link(link_value):
    if isinstance(link_value, dict):
        link_str = link_value.get("link")
    elif isinstance(link_value, str):
        link_str = link_value
    else:
        return None, None
    if not isinstance(link_str, str) or not link_str.startswith(LINK_PREFIX):
        return None, None
    token = link_str[len(LINK_PREFIX) :]
    if not token or len(token) > 16_384:
        return None, None
    padding = "=" * ((4 - len(token) % 4) % 4)
    try:
        raw = base64.urlsafe_b64decode(token + padding)
        payload = strict_json_loads(raw.decode("utf-8"))
    except (ValueError, UnicodeDecodeError):
        return None, None
    if not isinstance(payload, dict) or payload.get("v") != 1:
        return None, None
    return link_str, payload


def version_is_archived(door, place, row_key, version):
    """True when `artifacts.versions` reports `version` as archived."""
    ok_vers, versions, _ = door.call("artifacts.versions", place, {"artifact": row_key})
    if not ok_vers or not isinstance(versions, list):
        return False
    for entry in versions:
        if isinstance(entry, dict) and entry.get("number") == version:
            return bool(entry.get("archived"))
    return False


def probe_artifact_for_link(door, place, row_key, version, expected_hash):
    """Verify current access & pinned version via published pointer first, else scoped read."""
    for pointer in ("Published", "Preview"):
        ok, served, _ = door.call(
            "artifacts.serve",
            place,
            {
                "artifact": row_key,
                "pointer": pointer,
                "link": None,
                "path": "",
                "from": 0,
                "len": 0,
            },
        )
        if not ok or not isinstance(served, dict):
            continue
        served_hash = normalize_hash(served.get("hash"))
        if served.get("version") != version or served_hash is None:
            continue
        if expected_hash is not None and served_hash != expected_hash:
            continue
        if version_is_archived(door, place, row_key, version):
            continue
        return "pointer", pointer, served, served_hash

    ok, read_out, _ = door.call(
        "artifacts.read",
        place,
        {"artifact": row_key, "version": version, "from": 0, "len": 0},
    )
    if not ok or not isinstance(read_out, dict):
        return None
    if "version" in read_out and read_out.get("version") != version:
        return None
    if "hash" in read_out:
        read_hash = normalize_hash(read_out.get("hash"))
        if read_hash is None:
            return None
        if expected_hash is not None and read_hash != expected_hash:
            return None
        pinned_hash = read_hash
    else:
        raw_bytes = read_out.get("bytes")
        if not isinstance(raw_bytes, list) or expected_hash is None:
            return None
        pinned_hash = expected_hash
    if version_is_archived(door, place, row_key, version):
        return None
    return "version", None, read_out, pinned_hash


def op_link(door, frame, place):
    vault_expected = frame.get("vault")
    if not door.verify_vault(vault_expected, place):
        return deliverable_denied()

    inp = frame.get("input") if isinstance(frame.get("input"), dict) else {}
    norm_key = normalize_row_key(inp.get("artifact"))
    if norm_key is None:
        return deliverable_denied()
    row_key, key_hex = norm_key

    # `source` and `revision` are the file id and its version: the source must be the linked
    # artifact. The revision is an integer version >= pinned `input.version`.
    source = frame.get("source")
    if not isinstance(source, str) or source.lower() != key_hex:
        return deliverable_denied()

    version = inp.get("version")
    revision = frame.get("revision")
    if (
        not is_int(version)
        or version < 1
        or not is_int(revision)
        or revision < 1
        or revision < version
    ):
        return deliverable_denied()

    expected_hash = None
    if inp.get("hash") is not None:
        expected_hash = normalize_hash(inp.get("hash"))
        if expected_hash is None:
            return deliverable_denied()

    probed = probe_artifact_for_link(door, place, row_key, version, expected_hash)
    if probed is None:
        return deliverable_denied()
    mode, pointer, meta, pinned_hash = probed

    payload = {
        "v": 1,
        "vault": vault_expected,
        "place": place,
        "artifact": {"table": row_key["table"], "key": key_hex},
        "version": version,
        "hash": pinned_hash,
        "mode": mode,
        "pointer": pointer,
        "owner": door.actor_id,
        "as_hash": as_tag_hash(door.as_folder),
    }
    link_str = encode_deliverable_link(payload)
    ref = {
        "kind": "deliverable_link",
        "link": link_str,
        "artifact": row_key,
        "file": key_hex,
        "version": version,
        "hash": pinned_hash,
        "total": meta.get("total"),
        "media_type": safe_text(meta.get("media_type") or ""),
        "tier": "private",
        "mode": mode,
        "pointer": pointer,
    }
    return {"state": "done", "refs": [ref], "reason": "ok"}


def op_range(door, frame, place):
    vault_expected = frame.get("vault")
    if not door.verify_vault(vault_expected, place):
        return deliverable_denied()

    inp = frame.get("input") if isinstance(frame.get("input"), dict) else {}
    link_str, payload = decode_deliverable_link(inp.get("link"))
    if payload is None:
        return deliverable_denied()

    link_place = normalize_place(payload.get("place"))
    norm_key = normalize_row_key(payload.get("artifact"))
    version = payload.get("version")
    pinned_hash = normalize_hash(payload.get("hash"))
    mode = payload.get("mode")
    pointer = payload.get("pointer")
    owner = payload.get("owner")
    link_as_hash = payload.get("as_hash")
    link_vault = payload.get("vault")
    revision = frame.get("revision")

    if (
        link_place is None
        or norm_key is None
        or not is_int(version)
        or version < 1
        or not is_int(revision)
        or revision < 1
        or revision < version
        or pinned_hash is None
        or mode not in ("pointer", "version")
        or (owner is not None and (not isinstance(owner, str) or not owner))
        or not isinstance(link_vault, str)
        or link_vault != vault_expected
        or link_place != place
    ):
        return deliverable_denied()

    row_key, _ = norm_key

    source = frame.get("source")
    if isinstance(source, str) and source.startswith(LINK_PREFIX) and source != link_str:
        return deliverable_denied()

    start = inp.get("from", 0)
    length = inp.get("len", None)
    if not is_int(start) or start < 0:
        return deliverable_denied()
    if length is not None and (not is_int(length) or length < 0):
        return deliverable_denied()

    # Fresh access and pinned version check on EVERY range request.
    if mode == "pointer":
        if pointer not in ("Published", "Preview"):
            return deliverable_denied()
        ok, served, _ = door.call(
            "artifacts.serve",
            place,
            {
                "artifact": row_key,
                "pointer": pointer,
                "link": None,
                "path": "",
                "from": start,
                "len": length,
            },
        )
    else:
        ok, served, _ = door.call(
            "artifacts.read",
            place,
            {
                "artifact": row_key,
                "version": version,
                "from": start,
                "len": length,
            },
        )

    if not ok or not isinstance(served, dict):
        return deliverable_denied()

    # Private deliverable check: caller must be link creator or Owner.
    if owner is not None:
        if not door.actor_id:
            return deliverable_denied()
        allowed_actors = {owner}
        if door.first_person:
            allowed_actors.add(door.first_person)
        if door.actor_id not in allowed_actors:
            return deliverable_denied()
    else:
        if door.actor_id is not None or link_as_hash != as_tag_hash(door.as_folder):
            return deliverable_denied()

    if version_is_archived(door, place, row_key, version):
        return deliverable_denied()

    if "version" in served and served.get("version") != version:
        return deliverable_denied()
    if "hash" in served:
        served_hash = normalize_hash(served.get("hash"))
        if served_hash != pinned_hash:
            return deliverable_denied()

    raw_list = served.get("bytes")
    if not isinstance(raw_list, list) or not all(
        is_int(b) and 0 <= b <= 255 for b in raw_list
    ):
        return deliverable_denied()
    if length is not None and len(raw_list) > length:
        return deliverable_denied()

    ref = {
        "kind": "deliverable_range",
        "link": link_str,
        "artifact": row_key,
        "version": version,
        "hash": pinned_hash,
        "from": start,
        "len": len(raw_list),
        "total": served.get("total"),
        "bytes": raw_list,
        "media_type": safe_text(served.get("media_type") or ""),
    }
    return {"state": "done", "refs": [ref], "reason": "ok"}


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------


def emit(payload):
    sys.stdout.write(encode_json(payload) + "\n")
    sys.stdout.flush()


def run():
    if len(sys.argv) != 2 or sys.argv[1] not in VALID_OPS:
        return {"state": "refused", "refs": [], "reason": "unsupported-op"}
    op = sys.argv[1]

    # Strict launch environment: ONLY these four variables, each used exactly as it stands
    # (the program is run at that very path, never looked up on PATH).
    program = os.environ.get("ONEIRON_PROGRAM", "")
    door_path = os.environ.get("ONEIRON_DOOR", "")
    as_folder = os.environ.get("ONEIRON_AS", "")
    control_fd = os.environ.get("ONEIRON_CONTROL_FD", "")

    if (
        not program
        or not os.path.isabs(program)
        or not os.path.isfile(program)
        or not os.access(program, os.X_OK)
    ):
        return {"state": "refused", "refs": [], "reason": "invalid-program"}
    if not door_path:
        return {"state": "refused", "refs": [], "reason": "missing-door"}

    try:
        frame = strict_json_loads(sys.stdin.read())
    except ValueError:
        return {"state": "refused", "refs": [], "reason": "unreadable-frame"}
    if not isinstance(frame, dict) or not REQUIRED_FRAME_KEYS.issubset(frame.keys()):
        return {"state": "refused", "refs": [], "reason": "unreadable-frame"}
    if frame.get("phase") != "read":
        return {"state": "refused", "refs": [], "reason": "unsupported-phase"}
    for key in ("vault", "room", "lead", "source"):
        if not isinstance(frame.get(key), str) or not frame[key]:
            return {"state": "refused", "refs": [], "reason": "invalid-frame"}
    for key in ("settings", "input"):
        if not isinstance(frame.get(key), dict):
            return {"state": "refused", "refs": [], "reason": "invalid-frame"}

    place = normalize_place(frame.get("place"))
    if place is None:
        return {"state": "refused", "refs": [], "reason": "invalid-place"}

    # Control handshake before releasing any operation.
    outcome, why = control_handshake(control_fd, frame.get("source"), frame.get("revision"))
    if outcome != "ok":
        return {"state": outcome, "refs": [], "reason": why}

    door = Door(program, door_path, as_folder)
    if op == "status":
        return op_status(door, frame, place)
    if op == "link":
        return op_link(door, frame, place)
    return op_range(door, frame, place)


def main():
    try:
        emit(run())
    except DoorUnavailableError:
        emit({"state": "unknown", "refs": [], "reason": "door-unavailable"})
    except Exception:
        emit({"state": "refused", "refs": [], "reason": "not-authorized-or-invalid"})
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
