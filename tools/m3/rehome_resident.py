#!/usr/bin/env python3
"""Change a resident's or company's live address in one Owner command.

Usage:
    python3 -I tools/m3/rehome_resident.py --record PATH [--root]

Environment (required, Owner's machine, single local host):
    ONEIRON_PROGRAM   Path to the `oneiron` binary
    ONEIRON_DOOR      Owner's door socket (used for Owner acts only)
    ONEIRON_SEATS     Seats' door socket (used for every non-Owner Person with `--as <key_dir>`)

Prints one final JSON line on success:
    {"before":{"notes":N,"turns":M,"grants":K},"after":{"notes":N,"turns":M,"grants":K}}
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import time
from typing import Any, Callable


REPO_ROOT = Path(__file__).resolve().parent.parent.parent
KIT_DIR = REPO_ROOT / "kits" / "resident"
if str(KIT_DIR) not in sys.path:
    sys.path.insert(0, str(KIT_DIR))

import address  # noqa: E402
import rehome_grants  # noqa: E402
import rehome_notes  # noqa: E402
import rehome_talk  # noqa: E402


NOTE_ROW_KINDS = ("notes.note", "notes.private_note")
DEFAULT_ROOM_ROLE = "scope.room_role.member"
MAX_CONVERGENCE_PASSES = 5
CALL_TIMEOUT_SECS = 120


class CutoverError(RuntimeError):
    """Raised when cutover cannot be reconciled honestly; working old address is retained."""


class DoorCallError(CutoverError):
    """Raised on any non-done door call, preserving the door's exact refusal words."""

    def __init__(self, word: str, why: str, raw: str = "", *, held: bool = False) -> None:
        self.word = word
        self.why = why
        self.raw = raw
        self.held = held
        detail = f"{word}: {why}" if why else word
        if raw and word not in detail:
            detail = f"{detail} ({raw[:200]})"
        super().__init__(detail)


# --- Door client and strict identity isolation ------------------------------------------------


def _clean_env(door_path: str) -> dict[str, str]:
    return {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "ONEIRON_DOOR": door_path,
    }


def _extract_refusal(stdout: str, stderr: str) -> tuple[str, str]:
    for text in (stdout, stderr):
        for line in text.splitlines():
            s = line.strip()
            if not s:
                continue
            try:
                parsed = json.loads(s)
            except ValueError:
                continue
            if isinstance(parsed, dict):
                data = parsed.get("data") if isinstance(parsed.get("data"), dict) else {}
                word = data.get("word") or parsed.get("word")
                why = data.get("why") or parsed.get("why") or parsed.get("message") or ""
                if isinstance(word, str) and word:
                    return word, str(why)
                err = parsed.get("error")
                if isinstance(err, dict):
                    edata = err.get("data") if isinstance(err.get("data"), dict) else {}
                    word = edata.get("word") or err.get("word")
                    why = edata.get("why") or err.get("why") or err.get("message") or ""
                    if isinstance(word, str) and word:
                        return word, str(why)
    msg = (stderr.strip() or stdout.strip() or "door call failed")
    first = msg.splitlines()[0]
    if ": " in first and "." in first.split(": ", 1)[0]:
        word, why = first.split(": ", 1)
        return word.strip(), why.strip()
    return "door.error", first


class VaultDoor:
    """Single-host door bridge enforcing strict Owner vs Seat socket separation."""

    def __init__(
        self,
        program: str,
        owner_door: str,
        seats_door: str,
        *,
        timeout: int = CALL_TIMEOUT_SECS,
    ) -> None:
        if not program or not os.path.isfile(program) or not os.access(program, os.X_OK):
            raise CutoverError(f"ONEIRON_PROGRAM is not an executable file: {program!r}")
        if not owner_door:
            raise CutoverError("ONEIRON_DOOR is required")
        if not seats_door:
            raise CutoverError("ONEIRON_SEATS is required")
        if os.path.realpath(owner_door) == os.path.realpath(seats_door):
            raise CutoverError(
                "ONEIRON_SEATS must be distinct from ONEIRON_DOOR; refusing to let non-Owner persons use the Owner socket"
            )
        self.program = program
        self.owner_door = owner_door
        self.seats_door = seats_door
        self.timeout = timeout
        self.status = self._read_status()
        if self.status.get("rooted") is not True:
            raise CutoverError(f"vault at {owner_door} is not rooted: {self.status!r}")
        self.owner = self._resolve_owner()
        self.vault_short = str(self.status.get("vault") or "")[:12]
        self.key_folders: dict[str, str] = {}
        self._last_wake_pause_monotonic: float = 0.0

    def _run(
        self,
        argv: list[str],
        *,
        door_path: str,
        stdin_text: str | None = None,
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            argv,
            input=stdin_text,
            env=_clean_env(door_path),
            capture_output=True,
            text=True,
            timeout=self.timeout,
            check=False,
        )

    def _read_status(self) -> dict[str, Any]:
        proc = self._run([self.program, "status"], door_path=self.owner_door)
        if proc.returncode != 0:
            word, why = _extract_refusal(proc.stdout, proc.stderr)
            raise DoorCallError(word, why, raw=(proc.stderr + "\n" + proc.stdout).strip())
        try:
            data = json.loads(proc.stdout)
        except ValueError as exc:
            raise CutoverError(f"`oneiron status` returned non-JSON: {proc.stdout[:200]!r}") from exc
        if not isinstance(data, dict):
            raise CutoverError(f"`oneiron status` returned non-object: {data!r}")
        return data

    def _resolve_owner(self) -> str:
        for key in ("owner", "first_person", "person"):
            val = self.status.get(key)
            if isinstance(val, str) and val:
                return val
        raise CutoverError(f"`oneiron status` named no owner person id: {self.status!r}")

    def register_key(self, person: str, key_dir: str | os.PathLike[str]) -> None:
        if person == self.owner:
            return
        p = str(Path(key_dir).resolve())
        if not os.path.isdir(p):
            raise CutoverError(f"key folder for person {person} does not exist: {p}")
        self.key_folders[person] = p

    def owner_project_frame(self, request: dict[str, Any]) -> dict[str, Any]:
        payload = json.dumps(request, separators=(",", ":"), ensure_ascii=False)
        proc = self._run(
            [self.program, "project-frame", payload],
            door_path=self.owner_door,
        )
        if proc.returncode != 0:
            word, why = _extract_refusal(proc.stdout, proc.stderr)
            raise DoorCallError(word, why, raw=(proc.stderr + "\n" + proc.stdout).strip())
        try:
            data = json.loads(proc.stdout)
        except ValueError as exc:
            raise CutoverError(f"project-frame returned non-JSON: {proc.stdout[:200]!r}") from exc
        if not isinstance(data, dict):
            raise CutoverError(f"project-frame returned non-object: {data!r}")
        return data

    def owner_call_raw(
        self,
        verb: str,
        args_raw: str,
        *,
        place: dict[str, Any] | None = None,
        once: str | None = None,
    ) -> Any:
        cmd = [self.program, "call", verb]
        if place is not None:
            cmd.extend(["--place", address.canonical_place_json(place)])
        if once is not None:
            cmd.extend(["--call", once])
        cmd.extend(["--args-raw", args_raw])
        proc = self._run(cmd, door_path=self.owner_door)
        return self._decode_answer(proc, verb, self.owner)

    def probe_key_owner(self, key_dir: Path, place: dict[str, Any]) -> str | None:
        """Identify which Person a seat key folder speaks for at `place`, via `ONEIRON_SEATS` only."""
        cmd = [
            self.program,
            "--as",
            str(key_dir),
            "call",
            "people.read_own",
            "--place",
            address.canonical_place_json(place),
            "--args-stdin",
        ]
        proc = self._run(cmd, door_path=self.seats_door, stdin_text="null")
        if proc.returncode != 0:
            return None
        try:
            env_doc = json.loads(proc.stdout)
        except ValueError:
            return None
        if isinstance(env_doc, dict) and env_doc.get("answer") == "done":
            out = env_doc.get("output")
            if isinstance(out, str) and out:
                return out
        return None

    def _decode_answer(self, proc: subprocess.CompletedProcess[str], verb: str, expected_who: str) -> Any:
        raw_out = proc.stdout.strip()
        parsed: Any = None
        if raw_out:
            try:
                parsed = json.loads(raw_out)
            except ValueError:
                parsed = None
        if proc.returncode != 0:
            word, why = _extract_refusal(proc.stdout, proc.stderr)
            raise DoorCallError(word, why, raw=(proc.stderr + "\n" + proc.stdout).strip())
        if not isinstance(parsed, dict):
            raise DoorCallError("door.non_json", f"{verb} returned non-object: {raw_out[:200]!r}")
        answer = parsed.get("answer")
        if answer == "done":
            receipt = parsed.get("receipt")
            if isinstance(receipt, dict) and isinstance(receipt.get("actor"), dict):
                actor = receipt["actor"]
                if actor.get("kind") != "Person" or actor.get("id") != expected_who:
                    raise DoorCallError(
                        "door.actor_mismatch",
                        f"{verb} answered as {actor!r}, expected Person {expected_who}",
                    )
            return parsed.get("output")
        if answer == "held":
            raise DoorCallError(
                "checkin.held",
                f"{verb} as {expected_who} was held by Check-in",
                raw=raw_out[:400],
                held=True,
            )
        word, why = _extract_refusal(proc.stdout, proc.stderr)
        raise DoorCallError(word, why, raw=raw_out[:400])

    def call(
        self,
        who: str,
        verb: str,
        place: dict[str, Any] | str | None,
        args: Any,
        *,
        once: str | None = None,
    ) -> Any:
        """Documented `call(who, verb, place, args, *, once=None)` adapter for all kit modules.

        - Owner calls go to `ONEIRON_DOOR` with no `--as`.
        - Non-Owner calls MUST have a registered key folder and ALWAYS go to `ONEIRON_SEATS`
          with `--as <key_dir>`; another person NEVER uses `ONEIRON_DOOR`.
        """
        if not isinstance(who, str) or not who:
            raise ValueError(f"invalid caller Person id: {who!r}")

        # Ensure consecutive wake-pause notes have strictly increasing millisecond stamps
        # so core-gate's `last_wake_pause` sees strict `earlier` ordering.
        if (
            verb == "notes.create"
            and isinstance(args, dict)
            and "wake-pause" in (args.get("tags") or ())
        ):
            now_mono = time.monotonic()
            if now_mono - self._last_wake_pause_monotonic < 0.005:
                time.sleep(0.005)
            self._last_wake_pause_monotonic = time.monotonic()

        if who == self.owner:
            door_path = self.owner_door
            cmd = [self.program, "call", verb]
        elif who in self.key_folders:
            door_path = self.seats_door
            cmd = [self.program, "--as", self.key_folders[who], "call", verb]
        else:
            raise CutoverError(
                f"no key folder available for Person {who}; refusing to use Owner socket for {verb}"
            )

        if place is not None:
            cmd.extend(["--place", address.canonical_place_json(place)])
        if once is not None:
            if not isinstance(once, str) or not once:
                raise ValueError("once must be a non-empty string when provided")
            cmd.extend(["--call", once])
        cmd.append("--args-stdin")

        payload = json.dumps(args, separators=(",", ":"), ensure_ascii=False)
        proc = self._run(cmd, door_path=door_path, stdin_text=payload)
        return self._decode_answer(proc, verb, who)


# --- `company_home` invocation via `tools/m2/attach.sh` ---------------------------------------


def run_company_home(
    door: VaultDoor,
    record_dir: Path,
    company: str,
    lead: str,
    helpers: list[str],
) -> tuple[str, dict[str, Any], str, Path]:
    """Source `tools/m2/attach.sh` and invoke `company_home` (never `attach`)."""
    attach_sh = REPO_ROOT / "tools" / "m2" / "attach.sh"
    if not attach_sh.is_file():
        raise CutoverError(f"missing attachment library: {attach_sh}")

    with tempfile.TemporaryDirectory(prefix="rehome-company-home.") as tmpdir:
        script = r"""
set -uo pipefail
attach_sh=$1; tmpdir=$2; record_dir=$3; owner_id=$4; program=$5; owner_door=$6
shift 6
# shellcheck source=/dev/null
. "$attach_sh"
T="$tmpdir"
FA="$record_dir"
OWNER="$owner_id"
PA="$program"
DOOR_A="$owner_door"
oa() {
  ( cd "$T" && env -i PATH="$PATH" ONEIRON_DOOR="$DOOR_A" timeout "${M1_CALL_SECS:-120}" "$PA" "$@" )
}
WHY=""
company_home "$@" || { echo "${WHY:-company_home failed}" >&2; exit 1; }
python3 -I -c 'import json, sys; print(json.dumps({"project": sys.argv[1], "place": json.loads(sys.argv[2]), "room": sys.argv[3], "stages": sys.argv[4]}))' \
  "$PROJECT" "$COMPANY" "$ROOM" "$HOME_STAGES"
"""
        env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "M1_CALL_SECS": str(door.timeout),
        }
        argv = [
            "bash",
            "-c",
            script,
            "rehome_company_home",
            str(attach_sh),
            tmpdir,
            str(record_dir),
            door.owner,
            door.program,
            door.owner_door,
            company,
            lead,
            *helpers,
        ]
        proc = subprocess.run(
            argv,
            env=env,
            capture_output=True,
            text=True,
            timeout=door.timeout * 2,
            check=False,
        )
        if proc.returncode != 0:
            err = (proc.stderr.strip() or proc.stdout.strip() or f"exit {proc.returncode}")
            raise CutoverError(f"company_home failed for {company}: {err}")
        lines = [l.strip() for l in proc.stdout.splitlines() if l.strip()]
        if not lines:
            raise CutoverError(f"company_home produced no output for {company}")
        try:
            out = json.loads(lines[-1])
        except ValueError as exc:
            raise CutoverError(f"company_home returned non-JSON: {lines[-1]!r}") from exc
        project = out.get("project")
        place = address.normalize_place(out.get("place"))
        room = out.get("room")
        stages = out.get("stages") or str(record_dir / ".stages" / f"{company}.stages")
        if not isinstance(project, str) or not project or not isinstance(room, str) or not room:
            raise CutoverError(f"company_home returned incomplete home: {out!r}")
        return project, place, room, Path(stages)


# --- Independent inventories ------------------------------------------------------------------


def read_all_turns(
    call: Callable[..., Any],
    reader: str,
    place: dict[str, Any],
    room: str,
) -> dict[str, dict[str, Any]]:
    """Read EVERY page of a room's turns oldest-first."""
    turns: dict[str, dict[str, Any]] = {}
    after = None
    while True:
        page = call(
            reader,
            "talk.read.room",
            place,
            {"room": room, "after": after, "rows": None},
        )
        if not isinstance(page, dict) or not isinstance(page.get("turns"), list):
            raise CutoverError(f"talk.read.room returned unexpected shape: {page!r}")
        for seen in page["turns"]:
            turns[seen["turn"]] = seen
        after = page.get("next_after")
        if after is None:
            return turns


def read_room_roster(
    call: Callable[..., Any],
    who: str,
    place: dict[str, Any],
    room: str,
) -> dict[str, Any]:
    roster = call(
        who,
        "scope.read_roster",
        place,
        {"of": room, "within": {"from": None, "until": None}, "labels": False},
    )
    if not isinstance(roster, dict) or not isinstance(roster.get("members"), list):
        raise CutoverError(f"scope.read_roster for room {room} returned unexpected shape: {roster!r}")
    return roster


def inventory_grants(
    call: Callable[..., Any],
    owner: str,
    holders: set[str],
    place: dict[str, Any],
) -> dict[str, dict[str, Any]]:
    """Independent inventory of exact-place Standing Grants for `holders` at `place`."""
    if not holders:
        return {}
    shown = call(owner, "grant.show", None, None)
    if not isinstance(shown, dict) or not isinstance(shown.get("grants"), list):
        raise CutoverError(f"grant.show returned unexpected shape: {shown!r}")
    norm_place = address.normalize_place(place)
    found: dict[str, dict[str, Any]] = {}
    for entry in shown["grants"]:
        if not (isinstance(entry, (list, tuple)) and len(entry) == 2):
            continue
        grant, state = entry
        if state != "Standing" or not isinstance(grant, dict):
            continue
        holder = grant.get("holder")
        if not isinstance(holder, dict) or holder.get("kind") != "Person":
            continue
        if holder.get("id") not in holders:
            continue
        reach = grant.get("reach")
        if not (isinstance(reach, dict) and set(reach.keys()) == {"At"}):
            continue
        if address.same_place(reach["At"], norm_place):
            found[grant["id"]] = grant
    return found


def all_exact_standing_grants(
    call: Callable[..., Any],
    owner: str,
    place: dict[str, Any],
) -> list[dict[str, Any]]:
    """Return every Standing Grant with exact reach `At(place)` regardless of holder."""
    shown = call(owner, "grant.show", None, None)
    if not isinstance(shown, dict) or not isinstance(shown.get("grants"), list):
        raise CutoverError(f"grant.show returned unexpected shape: {shown!r}")
    norm_place = address.normalize_place(place)
    out: list[dict[str, Any]] = []
    for entry in shown["grants"]:
        if not (isinstance(entry, (list, tuple)) and len(entry) == 2):
            continue
        grant, state = entry
        if state != "Standing" or not isinstance(grant, dict):
            continue
        reach = grant.get("reach")
        if isinstance(reach, dict) and set(reach.keys()) == {"At"} and address.same_place(reach["At"], norm_place):
            out.append(grant)
    return out


def _note_id_of_key(key: dict[str, Any]) -> str | None:
    if isinstance(key, dict) and key.get("table") == "memory.entity":
        raw = key.get("key")
        if isinstance(raw, list):
            return bytes(raw).hex()
    return None


def inventory_notes(
    call: Callable[..., Any],
    readers: list[str],
    place: dict[str, Any],
    *,
    exclude_place: dict[str, Any] | None = None,
    exact_place_only: bool = False,
    strict_writers: bool = True,
) -> dict[str, dict[str, Any]]:
    """Independent inventory of distinct live notes across all participating readers, kinds, and tags."""
    norm_place = address.normalize_place(place)
    names: set[tuple[str, str | None]] = set()
    entity_rows: dict[str, tuple[str, dict[str, Any], dict[str, Any]]] = {}

    for who in readers:
        for row in call(who, "notes.kind.list", norm_place, {}):
            if isinstance(row, dict) and isinstance(row.get("kind"), str):
                names.add((row["kind"], None))
        for seen in call(who, "memory.read_by_place", norm_place, {"table": "memory.entity", "limit": 0}):
            row = seen["row"]
            if row.get("kind") not in NOTE_ROW_KINDS:
                continue
            rplace = address.normalize_place(row["place"])
            if exclude_place is not None and address.place_inside(rplace, exclude_place):
                continue
            if exact_place_only and not address.same_place(rplace, norm_place):
                continue
            nid = _note_id_of_key(seen["key"])
            if nid:
                fields = row["body"]["fields"]
                entity_rows[nid] = (row["stamp"]["who"], fields, rplace)
                if isinstance(fields.get("kind"), str):
                    names.add((fields["kind"], None))
                for tag in str(fields.get("tags") or "").splitlines():
                    if tag:
                        names.add((fields["kind"], tag))

    listed: dict[str, dict[str, Any]] = {}
    for who in readers:
        for row in call(who, "notes.list", norm_place, {}):
            nid = row["note"]
            if nid in entity_rows or not exact_place_only:
                if exclude_place is None or nid in entity_rows or not address.place_inside(exclude_place, norm_place):
                    listed.setdefault(nid, row)
                    if listed[nid].get("version") is None and row.get("version") is not None:
                        listed[nid] = row
        for kind, tag in sorted(names, key=lambda pair: (pair[0], pair[1] or "")):
            for row in call(who, "notes.list", norm_place, {"kind": kind, "tag": tag}):
                nid = row["note"]
                if nid in entity_rows or not exact_place_only:
                    if exclude_place is None or nid in entity_rows or not address.place_inside(exclude_place, norm_place):
                        listed.setdefault(nid, row)
                        if listed[nid].get("version") is None and row.get("version") is not None:
                            listed[nid] = row

    if exclude_place is not None and address.place_inside(exclude_place, norm_place):
        # Exclude notes that live inside `exclude_place`.
        excluded_ids = set(
            inventory_notes(
                call,
                readers,
                exclude_place,
                exclude_place=None,
                exact_place_only=False,
                strict_writers=False,
            ).keys()
        )
        listed = {nid: row for nid, row in listed.items() if nid not in excluded_ids}

    if exact_place_only:
        listed = {nid: row for nid, row in listed.items() if nid in entity_rows}

    if strict_writers:
        reader_set = set(readers)
        for nid, (writer, _, _) in entity_rows.items():
            if nid not in listed:
                raise CutoverError(
                    f"source note {nid} (writer {writer}) is present in memory but not readable by any participating reader"
                )
            if writer not in reader_set:
                raise CutoverError(
                    f"source note {nid} has writer {writer} who is not among participating readers with keys; retaining old address"
                )
        for nid, row in listed.items():
            writer = row.get("writer")
            if writer not in reader_set:
                raise CutoverError(
                    f"source note {nid} has writer {writer} who is not among participating readers with keys; retaining old address"
                )

    return listed


def discover_archived_notes(
    call: Callable[..., Any],
    readers: list[str],
    place: dict[str, Any],
    candidate_ids: list[str],
    live_note_ids: set[str],
    turn_ids: set[str],
) -> dict[str, str]:
    """Discover archived notes at `place` from known candidate ids and `notes.tombstone.proposed`."""
    candidates: list[str] = []
    seen: set[str] = set()

    def add_cand(cid: str) -> None:
        if (
            isinstance(cid, str)
            and address.HEX_ID_RE.match(cid)
            and cid not in live_note_ids
            and cid not in turn_ids
            and cid not in seen
        ):
            seen.add(cid)
            candidates.append(cid)

    for cid in candidate_ids:
        add_cand(cid)

    for who in readers:
        try:
            proposed = call(who, "notes.tombstone.proposed", place, None)
        except DoorCallError:
            continue
        if isinstance(proposed, list):
            for entry in proposed:
                if isinstance(entry, dict) and isinstance(entry.get("note"), str):
                    add_cand(entry["note"])
                elif isinstance(entry, str):
                    add_cand(entry)

    archived: dict[str, str] = {}
    reader_set = set(readers)
    for cid in candidates:
        for who in readers:
            try:
                view = call(who, "notes.archived.view", place, {"note": cid})
            except DoorCallError as exc:
                if exc.held:
                    raise
                continue
            if isinstance(view, dict) and isinstance(view.get("note"), dict):
                note = view["note"]
                if note.get("note") == cid:
                    writer = note.get("writer")
                    if not isinstance(writer, str) or writer not in reader_set:
                        raise CutoverError(
                            f"archived note {cid} has writer {writer!r} without key access; retaining old address"
                        )
                    archived[cid] = writer
                    break
    return archived


def read_wake_state(
    call: Callable[..., Any],
    owner: str,
    place: dict[str, Any],
    room: str,
    lead: str,
) -> dict[str, Any] | None:
    try:
        out = call(owner, "talk.wake.read", place, {"room": room, "lead": lead, "page": 64})
    except DoorCallError as exc:
        if "gate.no_such_verb" in str(exc):
            return None
        raise
    return out if isinstance(out, dict) else None


_TALK_LIVE_VERBS = ("talk.read.room", "talk.turn.post")
_CARRIED_WORDS_RE = re.compile(
    r"answer to (?:ask|request) [0-9a-f]+ \([^)]*\):\s*(?P<words>.*)",
    re.S,
)


def _carried_words(seen: dict[str, Any]) -> str | None:
    msgs = seen.get("messages") or []
    if not msgs:
        return None
    m = _CARRIED_WORDS_RE.fullmatch(msgs[0].get("text") or "")
    return m.group("words") if m else None


def _talk_live_powers(call: Callable[..., Any], owner: str) -> set[str]:
    verbs = call(owner, "pack.list_verbs", None, None)
    if not isinstance(verbs, list):
        raise CutoverError(f"pack.list_verbs returned unexpected shape: {verbs!r}")
    by_name = {
        e["name"]: e["power"]
        for e in verbs
        if isinstance(e, dict) and isinstance(e.get("name"), str) and isinstance(e.get("power"), str)
    }
    return {by_name[v] for v in _TALK_LIVE_VERBS if v in by_name}


def _people_in_vault(call: Callable[..., Any], owner: str) -> set[str]:
    out = call(owner, "people.read", None, None)
    if not isinstance(out, dict) or not isinstance(out.get("people"), list):
        raise CutoverError(f"people.read returned unexpected shape: {out!r}")
    return {pair[0] for pair in out["people"] if isinstance(pair, (list, tuple)) and pair and isinstance(pair[0], str)}


def _can_read_notes(call: Callable[..., Any], who: str, place: dict[str, Any]) -> bool:
    try:
        call(who, "notes.kind.list", place, {})
        return True
    except DoorCallError as exc:
        if exc.held:
            raise
        return False


def _can_read_room(call: Callable[..., Any], who: str, place: dict[str, Any], room: str) -> bool:
    try:
        call(who, "talk.read.room", place, {"room": room, "after": None, "rows": 1})
        return True
    except DoorCallError as exc:
        if exc.held:
            raise
        return False


def _discover_sibling_keys(
    door: VaultDoor,
    record_path: Path,
    lead: str,
    company: str,
    carrier_rec: address.MadeRecord | None,
    probe_places: list[dict[str, Any]],
) -> None:
    """Register existing key folders beside the record without reading private key bytes."""
    base = record_path.parent
    lead_key = base / f"lead-{company}"
    if not lead_key.is_dir():
        raise CutoverError(f"missing lead key folder beside {record_path}: {lead_key}")
    door.register_key(lead, lead_key)

    if carrier_rec is not None:
        carrier_key = base / f"carrier-{company}"
        if not carrier_key.is_dir():
            raise CutoverError(f"missing carrier key folder beside {carrier_rec.path}: {carrier_key}")
        door.register_key(carrier_rec.person, carrier_key)

    owner_keys_dir = Path(door.owner_door).resolve().parent
    known_dirs = {Path(p).resolve() for p in door.key_folders.values()}
    known_dirs.add(owner_keys_dir)

    # Match other `*.made` files beside the record to their sibling key folder.
    for made_file in sorted(base.glob("*.made")):
        if made_file.resolve() == record_path.resolve():
            continue
        try:
            other = address.parse_made(made_file)
        except (address.AddressError, ValueError, OSError):
            continue
        stem_dir = base / made_file.stem
        if stem_dir.is_dir() and stem_dir.resolve() not in known_dirs and other.person != door.owner:
            door.register_key(other.person, stem_dir)
            known_dirs.add(stem_dir.resolve())

    # Probe any other key directory beside the record (containing `key.public`) via ONEIRON_SEATS.
    for entry in sorted(base.iterdir()):
        if entry.name.startswith(".") or not entry.is_dir():
            continue
        resolved = entry.resolve()
        if resolved in known_dirs:
            continue
        if not (entry / "key.public").is_file():
            continue
        for place in probe_places:
            who = door.probe_key_owner(entry, place)
            if who and who != door.owner and who not in door.key_folders:
                door.register_key(who, entry)
                known_dirs.add(resolved)
                break


def _classify_roster(
    door: VaultDoor,
    old_place: dict[str, Any],
    old_room: str,
    old_roster: dict[str, Any],
    old_turns: dict[str, dict[str, Any]],
    lead: str,
    carrier_person: str | None,
) -> tuple[list[str], list[dict[str, Any]], dict[str, str], str, str | None]:
    """Classify active non-owner room members (including lead and carrier) without broadening sight."""
    members = old_roster["members"]
    owner_member = next((m for m in members if m["who"] == door.owner), None)
    owner_starts = [
        s["from"]
        for s in (owner_member or {}).get("stretches", [])
        if isinstance(s, dict) and isinstance(s.get("from"), int)
    ]
    owner_start = min(owner_starts) if owner_starts else None

    word_turns = {tid: t for tid, t in old_turns.items() if t.get("messages")}
    turn_times = [t["row"]["at"] for t in word_turns.values() if isinstance(t.get("row", {}).get("at"), int)]
    earliest_turn_at = min(turn_times) if turn_times else None
    all_turn_ids = set(word_turns.keys())
    turn_authors = {t["row"]["author"] for t in word_turns.values()}

    full_helpers: list[str] = []
    from_now_members: list[dict[str, Any]] = []
    custom_roles: dict[str, str] = {}
    lead_history = "Full"
    lead_seen_in_roster = False
    carrier_history: str | None = None

    for m in members:
        who = m["who"]
        if not m.get("in_now") or who == door.owner:
            continue
        role = m.get("role")
        if isinstance(role, str) and role and role != DEFAULT_ROOM_ROLE:
            custom_roles[who] = role

        stretches = [s for s in m.get("stretches", []) if isinstance(s, dict)]

        if who in door.key_folders and _can_read_room(door.call, who, old_place, old_room):
            m_turns = read_all_turns(door.call, who, old_place, old_room)
            seen_ids = {tid for tid, t in m_turns.items() if t.get("messages")}
            sight_cut = False
            try:
                m_roster = read_room_roster(door.call, who, old_place, old_room)
            except DoorCallError as exc:
                if exc.held:
                    raise
                m_roster = None
            if m_roster is not None:
                m_owner = next((x for x in m_roster["members"] if x["who"] == door.owner), None)
                m_owner_starts = [
                    s["from"]
                    for s in (m_owner or {}).get("stretches", [])
                    if isinstance(s, dict) and isinstance(s.get("from"), int)
                ]
                m_owner_start = min(m_owner_starts) if m_owner_starts else None
                sight_cut = (
                    owner_start is not None
                    and m_owner_start is not None
                    and m_owner_start > owner_start
                )

            if seen_ids == all_turn_ids:
                if sight_cut and not all_turn_ids:
                    classification = "FromNow"
                else:
                    classification = "Full"
            elif len(seen_ids) == 0 and who not in turn_authors:
                classification = "FromNow"
            else:
                raise CutoverError(
                    f"room member {who} has a partial history window ({len(seen_ids)}/{len(all_turn_ids)} turns visible); "
                    "cannot reconcile without broadening access or dropping visible history; retaining old address"
                )
        else:
            if earliest_turn_at is None:
                classification = "Full"
            elif len(stretches) != 1:
                raise CutoverError(
                    f"room member {who} has a multi-stretch roster history ({len(stretches)} stretches) "
                    "and cannot verify Full vs FromNow sight across gaps; refusing to broaden access; retaining old address"
                )
            else:
                s0 = stretches[0]
                s_from = s0.get("from")
                s_until = s0.get("until")
                if isinstance(s_from, int) and s_until is None and s_from <= earliest_turn_at:
                    classification = "Full"
                else:
                    raise CutoverError(
                        f"room member {who} joined after existing turns and has no key or talk.read.room access "
                        "to verify Full vs FromNow sight; refusing to broaden access; retaining old address"
                    )

        if who == lead:
            lead_seen_in_roster = True
            lead_history = classification
            if classification == "FromNow":
                from_now_members.append({"who": who, "role": role})
        elif who == carrier_person:
            carrier_history = classification
            if classification == "FromNow":
                from_now_members.append({"who": who, "role": role})
        else:
            if classification == "Full":
                full_helpers.append(who)
            else:
                from_now_members.append({"who": who, "role": role})

    if not lead_seen_in_roster and all_turn_ids:
        raise CutoverError(
            f"lead {lead} is not an active member of source room {old_room}; "
            "refusing to broaden access to existing turns; retaining old address"
        )

    return full_helpers, from_now_members, custom_roles, lead_history, carrier_history


def _note_fingerprint(
    call: Callable[..., Any],
    notes: dict[str, dict[str, Any]],
    place: dict[str, Any],
) -> dict[str, Any]:
    fp: dict[str, Any] = {}
    for nid, row in sorted(notes.items()):
        ver = row.get("version")
        heads = sorted(ver["heads"]) if isinstance(ver, dict) and isinstance(ver.get("heads"), list) else None
        fp[nid] = (
            row.get("writer"),
            row.get("kind"),
            row.get("title"),
            tuple(row.get("tags") or ()),
            row.get("edited"),
            heads,
        )
    return fp


def _turn_fingerprint(turns: dict[str, dict[str, Any]]) -> dict[str, Any]:
    fp: dict[str, Any] = {}
    for tid, seen in sorted(turns.items()):
        msgs = seen.get("messages") or []
        if not msgs:
            continue
        fp[tid] = (
            seen["row"]["author"],
            seen["row"].get("mark"),
            seen.get("end"),
            tuple((m["message"], m.get("text"), m["row"].get("end")) for m in msgs),
        )
    return fp


def _ensure_room_member(
    call: Callable[..., Any],
    owner: str,
    place: dict[str, Any],
    room: str,
    who: str,
    *,
    history: str = "Full",
    role: str | None = None,
) -> None:
    roster = read_room_roster(call, owner, place, room)
    existing = next((m for m in roster["members"] if m["who"] == who), None)
    if existing is None or not existing.get("in_now"):
        call(
            owner,
            "scope.add_to_room",
            place,
            {"room": room, "who": who, "history": history, "role": None},
        )
    if role and role != DEFAULT_ROOM_ROLE:
        roster2 = read_room_roster(call, owner, place, room)
        now = next((m for m in roster2["members"] if m["who"] == who), None)
        if now is not None and now.get("role") != role:
            call(owner, "scope.set_room_role", place, {"room": room, "who": who, "role": role})


def _translate_wake_taken_text(
    old_text: str,
    id_map: dict[str, str],
    extra_new_ids: list[str],
) -> str:
    sep = "\n" if "\n" in old_text else " "
    out: list[str] = []
    seen: set[str] = set()
    for tok in old_text.split():
        if tok in id_map:
            mapped = id_map[tok]
            if mapped not in seen:
                seen.add(mapped)
                out.append(mapped)
        elif address.HEX_ID_RE.match(tok):
            # Drop unmapped wordless turn id that has no copy at destination.
            continue
        else:
            if tok not in seen:
                seen.add(tok)
                out.append(tok)
    for nid in extra_new_ids:
        if nid not in seen:
            seen.add(nid)
            out.append(nid)
    return sep.join(out)


def _reconcile_wake(
    door: VaultDoor,
    old_place: dict[str, Any],
    old_room: str,
    target_place: dict[str, Any],
    target_room: str,
    lead: str,
    src_notes: dict[str, dict[str, Any]],
    src_turns: dict[str, dict[str, Any]],
    note_map: dict[str, str],
    archived_note_map: dict[str, str],
    turn_map: dict[str, str],
    old_wake: dict[str, Any] | None,
) -> dict[str, str]:
    """Translate copied `wake-taken` control notes and reconcile migrated taken-history.

    Returns `{new_wake_taken_note_id: expected_translated_text}` for verification.
    Never creates a fake extra user note or double-counts an acknowledgement.
    """
    expected_texts: dict[str, str] = {}
    all_id_map = {**note_map, **archived_note_map, **turn_map}

    wake_taken_old_ids = sorted(
        (nid for nid, row in src_notes.items() if "wake-taken" in (row.get("tags") or ())),
        key=lambda nid: (src_notes[nid].get("written", 0), nid),
    )

    old_all_taken = (
        old_wake is not None
        and int(old_wake.get("takes") or 0) > 0
        and not str(old_wake.get("line") or "").startswith("due now:")
        and old_wake.get("line") != "paused"
    )

    extra_taken_new_ids: list[str] = []
    if old_all_taken:
        for tid, seen in src_turns.items():
            if (
                seen.get("messages")
                and seen["row"]["author"] != lead
                and seen.get("end") == "Complete"
                and tid in turn_map
            ):
                extra_taken_new_ids.append(turn_map[tid])
        if old_wake.get("line") == "nothing due":
            # Any wake note at old_place that was already consumed by old_place's mark.
            wake_notes = sorted(
                (nid for nid, row in src_notes.items() if "wake" in (row.get("tags") or ())),
                key=lambda nid: (src_notes[nid].get("written", 0), nid),
            )
            if wake_notes and wake_notes[-1] in note_map:
                extra_taken_new_ids.append(note_map[wake_notes[-1]])

    if wake_taken_old_ids:
        for idx, old_nid in enumerate(wake_taken_old_ids):
            new_nid = note_map[old_nid]
            writer = src_notes[old_nid]["writer"]
            old_view = door.call(writer, "notes.brief.view", old_place, {"note": old_nid})
            extras = extra_taken_new_ids if idx == len(wake_taken_old_ids) - 1 else []
            translated = _translate_wake_taken_text(old_view["text"], all_id_map, extras)
            new_view = door.call(writer, "notes.brief.view", target_place, {"note": new_nid})
            if new_view["text"] != translated:
                pin = new_view["note"]["pin"]
                digest = hashlib.sha256(
                    json.dumps([new_nid, target_place, pin, translated], sort_keys=True).encode()
                ).hexdigest()[:24]
                door.call(
                    writer,
                    "memory.edit_document",
                    target_place,
                    {
                        "entity": new_nid,
                        "at": pin,
                        "replace": translated,
                        "source": "Imported",
                        "written_from": [],
                    },
                    once=f"rehome-wake-taken/{new_nid}/{digest}",
                )
            expected_texts[new_nid] = translated
    elif old_all_taken:
        # No source wake-taken note existed; use the existing WakeMark mechanism via talk.wake.take
        # when migrated turns/wakes would otherwise re-fire before the first poll, creating 0 extra notes.
        dest_wake = read_wake_state(door.call, door.owner, target_place, target_room, lead)
        if dest_wake is not None and str(dest_wake.get("line") or "").startswith("due now:"):
            wake_note_new_ids = sorted(
                note_map[nid]
                for nid, row in src_notes.items()
                if "wake" in (row.get("tags") or ()) and nid in note_map
            )
            digest = hashlib.sha256(
                json.dumps(
                    [
                        target_room,
                        lead,
                        sorted(turn_map.values()),
                        wake_note_new_ids,
                        dest_wake.get("takes"),
                        dest_wake.get("line"),
                    ],
                    sort_keys=True,
                ).encode()
            ).hexdigest()[:24]
            door.call(
                door.owner,
                "talk.wake.take",
                target_place,
                {"room": target_room, "lead": lead, "page": 64},
                once=f"rehome-wake-mark/{target_room}/{digest}",
            )

    return expected_texts


def _verify_words_and_turns(
    door: VaultDoor,
    old_place: dict[str, Any],
    target_place: dict[str, Any],
    src_notes: dict[str, dict[str, Any]],
    note_map: dict[str, str],
    src_archived: dict[str, str],
    archived_note_map: dict[str, str],
    src_word_turns: dict[str, dict[str, Any]],
    dest_turns: dict[str, dict[str, Any]],
    turn_map: dict[str, str],
    expected_wake_taken_texts: dict[str, str],
) -> None:
    """Independently verify that actual words and metadata survive at both addresses."""
    for old_nid, new_nid in note_map.items():
        writer = src_notes[old_nid]["writer"]
        old_view = door.call(writer, "notes.brief.view", old_place, {"note": old_nid})
        new_view = door.call(writer, "notes.brief.view", target_place, {"note": new_nid})
        for fld in ("kind", "title", "tags", "about", "writer"):
            if old_view["note"][fld] != new_view["note"][fld]:
                raise CutoverError(
                    f"copied note {new_nid} metadata mismatch on {fld} against source {old_nid}"
                )
        expected_text = expected_wake_taken_texts.get(new_nid, old_view["text"])
        if new_view["text"] != expected_text:
            raise CutoverError(
                f"copied note {new_nid} text mismatch against source {old_nid}"
            )

    for old_aid, new_aid in archived_note_map.items():
        writer = src_archived[old_aid]
        old_view = door.call(writer, "notes.archived.view", old_place, {"note": old_aid})
        new_view = door.call(writer, "notes.archived.view", target_place, {"note": new_aid})
        if old_view["text"] != new_view["text"] or old_view["note"]["title"] != new_view["note"]["title"]:
            raise CutoverError(
                f"copied archived note {new_aid} mismatch against source {old_aid}"
            )

    for old_tid, new_tid in turn_map.items():
        old_t = src_word_turns[old_tid]
        new_t = dest_turns.get(new_tid)
        if new_t is None:
            raise CutoverError(f"copied turn {new_tid} missing from destination room")
        if old_t["row"]["author"] != new_t["row"]["author"]:
            raise CutoverError(f"copied turn {new_tid} author mismatch against {old_tid}")
        if old_t["row"].get("mark") != new_t["row"].get("mark"):
            raise CutoverError(f"copied turn {new_tid} mark mismatch against {old_tid}")
        old_texts = [m["text"] for m in old_t["messages"]]
        new_texts = [m["text"] for m in new_t["messages"]]
        if old_t["row"].get("mark") == "Carried":
            # Carried answers rewrite the ask turn id in the header line via copy_turns.
            old_w = _carried_words(old_t)
            new_w = _carried_words(new_t)
            if old_w is None or new_w is None or old_w != new_w:
                raise CutoverError(f"copied carried turn {new_tid} words mismatch against {old_tid}")
        elif old_texts != new_texts:
            raise CutoverError(f"copied turn {new_tid} words mismatch against {old_tid}")


def _ensure_house_room(door: VaultDoor, root_place: dict[str, Any]) -> str:
    """Return the one house room at exact `root_place`, creating it if absent.

    Admitted agents join the house room with role-free Talk read/post powers automatically,
    so no per-agent `house_room.join` act is needed.
    """
    rooms = door.call(door.owner, "scope.read_rooms", root_place, None)
    if not isinstance(rooms, list):
        raise CutoverError(f"scope.read_rooms returned unexpected shape: {rooms!r}")
    exact = [
        entry["room"]
        for entry in rooms
        if isinstance(entry, dict)
        and isinstance(entry.get("room"), str)
        and address.same_place(entry.get("place"), root_place)
    ]
    if len(exact) > 1:
        raise CutoverError(f"multiple rooms stand at exact root place: {', '.join(exact)}")
    if len(exact) == 1:
        return exact[0]
    room_id = door.call(door.owner, "scope.make_room", root_place, None)
    if not isinstance(room_id, str) or not room_id:
        raise CutoverError(f"scope.make_room returned invalid house room id: {room_id!r}")
    return room_id


def _ensure_root_lead(
    door: VaultDoor,
    root_id: str,
    root_place: dict[str, Any],
    lead: str,
) -> None:
    """Name `lead` on the root project's lead seat via signed lead frame and `project.revise`, keeping board."""
    root_seats_before = door.call(door.owner, "project.read_seats", None, root_id)
    if not isinstance(root_seats_before, dict):
        raise CutoverError(f"could not read root project seats: {root_seats_before!r}")
    board_before = list(root_seats_before.get("board") or [])
    current_root_lead = door.call(door.owner, "project.read_root_lead", None, None)
    if current_root_lead != lead:
        draft = door.call(door.owner, "project.draft_revision", None, root_id)
        head_id = draft.get("follows") if isinstance(draft, dict) else None
        lead_frame = door.owner_project_frame({"lead": lead})
        if lead_frame.get("project") != root_id or not address.same_place(lead_frame.get("place"), root_place):
            raise CutoverError(f"signed lead frame did not match root project: {lead_frame!r}")
        args_raw = lead_frame.get("args_raw")
        if not isinstance(args_raw, str) or not args_raw:
            raise CutoverError(f"signed lead frame lacked args_raw: {lead_frame!r}")
        args_digest = hashlib.sha256(args_raw.encode("ascii")).hexdigest()
        rev_digest = hashlib.sha256(
            json.dumps([root_id, head_id, lead, args_digest], sort_keys=True).encode("utf-8")
        ).hexdigest()[:24]
        try:
            door.owner_call_raw(
                "project.revise",
                args_raw,
                place=root_place,
                once=f"rehome-root-lead-{root_id}-{lead}-{rev_digest}",
            )
        except DoorCallError as exc:
            if "project.not_on_head" not in str(exc) or door.call(door.owner, "project.read_root_lead", None, None) != lead:
                raise

    if door.call(door.owner, "project.read_root_lead", None, None) != lead:
        raise CutoverError(f"project.read_root_lead did not report {lead} after project.revise")
    root_seats_after = door.call(door.owner, "project.read_seats", None, root_id)
    if (
        not isinstance(root_seats_after, dict)
        or root_seats_after.get("lead") != lead
        or door.owner not in (root_seats_after.get("board") or ())
        or not set(board_before).issubset(set(root_seats_after.get("board") or ()))
    ):
        raise CutoverError(f"root project board or lead verification failed: {root_seats_after!r}")


def _effective_grant_powers_at(grant: dict[str, Any], place: dict[str, Any]) -> set[str]:
    removed: set[str] = set()
    for n in grant.get("narrowings") or ():
        if not isinstance(n, dict):
            continue
        at = n.get("at")
        if at == "Vault" or (
            isinstance(at, dict)
            and set(at.keys()) == {"At"}
            and address.place_inside(place, address.normalize_place(at["At"]))
        ):
            for p in n.get("removes") or ():
                if isinstance(p, str):
                    removed.add(p)
    return {p for p in (grant.get("powers") or ()) if isinstance(p, str) and p not in removed}


def _is_plain_talk_grant_for_lead(
    grant: dict[str, Any],
    lead: str,
    talk_powers: set[str],
) -> bool:
    has_narrowings = any(
        isinstance(n, dict) and bool(n.get("removes"))
        for n in (grant.get("narrowings") or ())
    )
    return (
        grant.get("role") is None
        and grant.get("kind") == "Ordinary"
        and (grant.get("holder") or {}) == {"kind": "Person", "id": lead}
        and not grant.get("line_maxima")
        and not has_narrowings
        and set(grant.get("powers") or ()).issubset(talk_powers)
    )


def _match_house_talk_grants(
    src_grants: dict[str, dict[str, Any]],
    dest_lead_grants: dict[str, dict[str, Any]],
    lead: str,
    root_place: dict[str, Any],
    talk_powers: set[str],
) -> dict[str, str]:
    """Map source Talk-only Grants of `lead` onto existing standing Talk Grant(s) at `root_place`."""
    role_free_dest = {
        gid: _effective_grant_powers_at(g, root_place)
        for gid, g in sorted(dest_lead_grants.items())
        if g.get("role") is None
        and g.get("kind") == "Ordinary"
        and (g.get("holder") or {}) == {"kind": "Person", "id": lead}
    }
    union_dest_powers: set[str] = set().union(*role_free_dest.values()) if role_free_dest else set()
    matched: dict[str, str] = {}
    for src_gid, g in sorted(src_grants.items()):
        if not _is_plain_talk_grant_for_lead(g, lead, talk_powers):
            raise CutoverError(
                f"non-Talk grant {src_gid} appeared at source during clean --root cutover; "
                "refusing to broaden root grants; rerun to establish a private work slice"
            )
        need = set(g.get("powers") or ())
        exact = [gid for gid, powers in role_free_dest.items() if powers == need]
        if exact:
            matched[src_gid] = exact[0]
            continue
        superset = [gid for gid, powers in role_free_dest.items() if need.issubset(powers)]
        if superset:
            matched[src_gid] = superset[0]
            continue
        if need.issubset(union_dest_powers):
            overlapping = [gid for gid, powers in role_free_dest.items() if need & powers]
            if overlapping:
                matched[src_gid] = overlapping[0]
                continue
        raise CutoverError(
            f"source Talk grant {src_gid} for {lead} is not covered by standing house Talk grant at root"
        )
    return matched


# --- Main orchestration -----------------------------------------------------------------------


def rehome_resident(
    record_arg: str | os.PathLike[str],
    *,
    root_mode: bool = False,
    program: str | None = None,
    owner_door: str | None = None,
    seats_door: str | None = None,
    after_copy_hook: Callable[[dict[str, Any]], None] | None = None,
) -> dict[str, dict[str, int]]:
    """Run one full idempotent, crash-recoverable resident/company cutover."""
    record_path = Path(record_arg).resolve()
    if not record_path.is_file():
        raise CutoverError(f"record file not found: {record_path}")

    prog = program or os.environ.get("ONEIRON_PROGRAM", "").strip()
    odoor = owner_door or os.environ.get("ONEIRON_DOOR", "").strip()
    sdoor = seats_door or os.environ.get("ONEIRON_SEATS", "").strip()
    door = VaultDoor(prog, odoor, sdoor)

    manifest_path = address.publish_manifest_path(record_path)
    move_path = address.move_record_path(record_path)
    gmap_path = address.grants_map_path(record_path)

    # 0. Recover any interrupted publication BEFORE reading the record.
    recovered = address.recover_interrupted_publication(manifest_path)
    move_rec = address.load_json_file(move_path)
    if recovered and move_rec is not None and move_rec.get("stage") != "published":
        move_rec["stage"] = "published"
        address.save_json_file(move_path, move_rec)

    rec = address.parse_made(record_path)
    lead = rec.person
    company = rec.company
    mode = "root" if root_mode else "company"

    # Resolve vault root project and root place.
    root_frame = door.owner_project_frame({})
    root_id = root_frame.get("project")
    root_place = address.normalize_place(root_frame.get("place"))
    if not isinstance(root_id, str) or not root_id:
        raise CutoverError(f"project-frame {{}} named no root project: {root_frame!r}")

    # Check affiliated carrier record if present.
    carrier_path = record_path.parent / f"carrier-{company}.made"
    carrier_removed = record_path.parent / f"carrier-{company}.removed"
    carrier_rec: address.MadeRecord | None = None
    if carrier_path.is_file() and not carrier_removed.exists():
        carrier_rec = address.parse_made(carrier_path)
        if carrier_rec.company != company:
            raise CutoverError(f"carrier record {carrier_path} company mismatch: {carrier_rec.company!r} != {company!r}")
        if carrier_rec.person in (lead, door.owner):
            raise CutoverError(f"carrier record {carrier_path} has invalid person {carrier_rec.person}")

    # Completed repeat check: if already published in this exact mode and matching live record.
    if (
        move_rec is not None
        and move_rec.get("stage") == "published"
        and move_rec.get("mode") == mode
        and move_rec.get("person") == lead
        and address.same_place(rec.place, move_rec["new"]["place"])
        and rec.room == move_rec["new"]["room"]
        and rec.project == move_rec["new"]["project"]
    ):
        if mode == "root" and door.call(door.owner, "project.read_root_lead", None, None) != lead:
            _ensure_root_lead(door, root_id, root_place, lead)
        return _verify_completed_repeat(door, record_path, rec, carrier_rec, move_rec, root_id, root_place)

    # Already-at-target check when no prior move_rec exists.
    if not root_mode and rec.project:
        if (
            rec.place["world"] == root_place["world"]
            and rec.place["project"] == {"One": rec.project}
            and rec.project != root_id
        ):
            seats = door.call(door.owner, "project.read_seats", None, rec.project)
            if isinstance(seats, dict) and seats.get("lead") == lead and root_id in (seats.get("parents") or ()):
                _discover_sibling_keys(door, record_path, lead, company, carrier_rec, [rec.place])
                return _verify_already_homed(door, rec, carrier_rec)

    old_place = rec.place
    old_room = rec.room
    old_project = rec.project

    if carrier_rec is not None:
        if not address.same_place(carrier_rec.place, old_place) or carrier_rec.room != old_room:
            raise CutoverError(
                f"affiliated carrier record {carrier_path} points to ({carrier_rec.place}, {carrier_rec.room}), "
                f"which disagrees with lead record ({old_place}, {old_room}); retaining old address"
            )

    # Verify person is in the vault.
    in_vault = _people_in_vault(door.call, door.owner)
    if lead not in in_vault:
        raise CutoverError(f"lead Person {lead} is not in the vault; refusing to invite anew")

    # Guard --root when old_place == root_place BEFORE any vault mutation or root-wide note scan:
    # never copy a non-house private room into the public house room or drop root-level notes.
    already_at_root_house = False
    if root_mode and address.same_place(old_place, root_place):
        root_rooms = door.call(door.owner, "scope.read_rooms", root_place, None) or []
        exact_root_rooms = [
            entry["room"]
            for entry in root_rooms
            if isinstance(entry, dict)
            and isinstance(entry.get("room"), str)
            and address.same_place(entry.get("place"), root_place)
        ]
        if len(exact_root_rooms) > 1:
            raise CutoverError(
                f"multiple rooms stand at exact root place ({', '.join(exact_root_rooms)}); "
                "refusing --root cutover; retaining old address"
            )
        if len(exact_root_rooms) == 1 and exact_root_rooms[0] == old_room:
            already_at_root_house = True
        else:
            house_desc = exact_root_rooms[0] if exact_root_rooms else "none"
            raise CutoverError(
                f"source record stands at root place with non-house room {old_room} (house room is {house_desc}); "
                "refusing to copy private room into house room or drop root-level notes; retaining old address"
            )

    # Discover existing key folders beside the record (never reading private key bytes).
    probe_places = [old_place]
    if move_rec and isinstance(move_rec.get("target"), dict) and move_rec["target"].get("place"):
        probe_places.append(address.normalize_place(move_rec["target"]["place"]))
    _discover_sibling_keys(door, record_path, lead, company, carrier_rec, probe_places)

    # Extract kit metadata BEFORE any change (preserving harness, model, ssh vault_host, table).
    kit_probe_paths: list[Path] = []
    if rec.new_seat:
        kit_probe_paths.append(Path(rec.new_seat) / ".oneiron" / "kit.txt")
    for suffix in ("", ".antigravity", ".codex", ".codex.ssh", ".grok", ".grok.ssh", ".sol", ".sol.ssh"):
        kit_probe_paths.append(record_path.parent / f"attach-{company}{suffix}.txt")
    kit_meta = address.extract_kit_metadata(
        kit_probe_paths,
        fallback_table=rec.table or "",
        fallback_harness=rec.harness,
        fallback_model=rec.model,
        fallback_key=str(record_path.parent / f"lead-{company}"),
    )

    carrier_person = carrier_rec.person if carrier_rec is not None else None
    if already_at_root_house:
        in_now_set: set[str] = set()
        old_turns: dict[str, dict[str, Any]] = {}
        full_helpers: list[str] = []
        from_now_members: list[dict[str, Any]] = []
        custom_roles: dict[str, str] = {}
        lead_history = "Full"
        carrier_history: str | None = None
        grant_holders: set[str] = {lead}
        note_readers: list[str] = [door.owner]
        src_grants_0: dict[str, dict[str, Any]] = {}
        src_notes_0: dict[str, dict[str, Any]] = {}
        src_archived_0: dict[str, str] = {}
    else:
        # Read source room roster, turns, grants, and readers.
        old_roster = read_room_roster(door.call, door.owner, old_place, old_room)
        in_now_set = {m["who"] for m in old_roster["members"] if m.get("in_now")}
        old_turns = read_all_turns(door.call, door.owner, old_place, old_room)

        # Validate every turn author has key access and is in the active room roster (or Owner).
        for tid, seen in old_turns.items():
            if not seen.get("messages"):
                continue
            author = seen["row"]["author"]
            if author != door.owner:
                if author not in door.key_folders:
                    raise CutoverError(
                        f"source turn {tid} author {author} has no key folder available; retaining old address"
                    )
                if author not in in_now_set:
                    raise CutoverError(
                        f"source turn {tid} author {author} is no longer in the source room; "
                        "cannot replay without broadening room access; retaining old address"
                    )

        # Classify roster members (Full helpers, FromNow members, custom roles, lead & carrier history).
        full_helpers, from_now_members, custom_roles, lead_history, carrier_history = _classify_roster(
            door, old_place, old_room, old_roster, old_turns, lead, carrier_person
        )

        # In company mode, `company_home` always seats `lead` with Full history before `copy_turns`.
        # Refuse before creating any child company if `lead` had a narrower FromNow window hiding prior turns.
        has_word_turns_0 = any(t.get("messages") for t in old_turns.values())
        if not root_mode and lead_history != "Full" and has_word_turns_0:
            raise CutoverError(
                f"lead {lead} has a narrower FromNow history window in source room {old_room}; "
                "company_home seats the lead with Full history so cutover would broaden access; retaining old address"
            )

        # Determine participating standing Grant holders at exact `At(old_place)`.
        exact_old_grants = all_exact_standing_grants(door.call, door.owner, old_place)
        grant_holders = {lead}
        if carrier_person is not None:
            grant_holders.add(carrier_person)
        for who in in_now_set:
            if who != door.owner:
                grant_holders.add(who)
        for g in exact_old_grants:
            h = g.get("holder")
            if isinstance(h, dict) and h.get("kind") == "Person":
                pid = h.get("id")
                if isinstance(pid, str) and pid != door.owner and pid in in_vault:
                    grant_holders.add(pid)
            elif isinstance(h, dict) and h.get("kind") != "Person":
                raise CutoverError(
                    f"exact-place standing Grant {g.get('id')} has non-Person holder {h!r}; retaining old address"
                )

        # Determine participating note readers (Owner + lead/helpers who have keys & note read access; never carrier).
        note_readers = [door.owner]
        for who in [lead, *full_helpers, *(m["who"] for m in from_now_members), *sorted(grant_holders)]:
            if who in note_readers or who == carrier_person:
                continue
            if who in door.key_folders and _can_read_notes(door.call, who, old_place):
                note_readers.append(who)

        # Initial source inventories.
        src_grants_0 = inventory_grants(door.call, door.owner, grant_holders, old_place)
        src_notes_0 = inventory_notes(door.call, note_readers, old_place, strict_writers=True)
        extra_cands = list(rec.referenced_ids)
        for n in src_notes_0.values():
            for ab in n.get("about") or ():
                if isinstance(ab, str):
                    extra_cands.append(ab)
        src_archived_0 = discover_archived_notes(
            door.call,
            note_readers,
            old_place,
            extra_cands,
            set(src_notes_0.keys()),
            set(old_turns.keys()),
        )

    # Check whether an in-progress move journal matches this exact source & mode.
    reusable_journal = (
        move_rec is not None
        and move_rec.get("stage") != "published"
        and move_rec.get("mode") == mode
        and move_rec.get("person") == lead
        and address.same_place(move_rec.get("old", {}).get("place"), old_place)
        and move_rec.get("old", {}).get("room") == old_room
    )
    journal: dict[str, Any] = (
        dict(move_rec)
        if reusable_journal
        else {
            "version": 1,
            "company": company,
            "mode": mode,
            "person": lead,
            "owner": door.owner,
            "old": {"place": old_place, "room": old_room, "project": old_project},
            "new": None,
            "work": None,
            "target": None,
            "helpers": full_helpers,
            "from_now_members": from_now_members,
            "carrier": (
                {
                    "person": carrier_rec.person,
                    "old_grant": carrier_rec.grant,
                    "new_grant": None,
                    "record_path": str(carrier_rec.path),
                }
                if carrier_rec is not None
                else None
            ),
            "preexisting": None,
            "maps": {"notes": {}, "archived_notes": {}, "turns": {}, "grants": {}},
            "counts": None,
            "stage": "planned",
        }
    )
    address.save_json_file(move_path, journal)

    stages_to_clean: list[Path] = []
    work_place: dict[str, Any] | None = None
    work_room: str | None = None
    needs_work_slice = False
    talk_powers: set[str] = set()

    # --- Establish destination ---
    if not root_mode:
        # Company mode: source attachment library and call `company_home` (never `attach`).
        new_project, new_place, new_room, stages_path = run_company_home(
            door, record_path.parent, company, lead, full_helpers
        )
        if address.same_place(new_place, old_place):
            raise CutoverError(f"company_home returned the old place {old_place}; refusing to overwrite in place")
        if new_place["world"] != root_place["world"] or new_place["project"] != {"One": new_project}:
            raise CutoverError(f"company_home returned invalid child project place: {new_place!r}")
        if journal.get("new") is not None:
            prev = journal["new"]
            if (
                prev.get("project") != new_project
                or not address.same_place(prev.get("place"), new_place)
                or prev.get("room") != new_room
            ):
                raise CutoverError(
                    f"journaled destination {prev!r} disagrees with company_home ({new_project}, {new_place}, {new_room})"
                )

        # Verify child project seats.
        child_seats = door.call(door.owner, "project.read_seats", None, new_project)
        if (
            not isinstance(child_seats, dict)
            or child_seats.get("lead") != lead
            or root_id not in (child_seats.get("parents") or ())
            or door.owner not in (child_seats.get("board") or ())
        ):
            raise CutoverError(f"child project seats verification failed: {child_seats!r}")

        # Seat affiliated carrier (only if Full in old room; FromNow carrier is seated after copy_turns)
        # and restore any custom room roles.
        if carrier_person is not None and carrier_person in in_now_set and carrier_history == "Full":
            _ensure_room_member(
                door.call, door.owner, new_place, new_room, carrier_person,
                history="Full", role=custom_roles.get(carrier_person),
            )
        for who in [lead, *full_helpers]:
            if who in custom_roles:
                _ensure_room_member(
                    door.call, door.owner, new_place, new_room, who,
                    history="Full", role=custom_roles[who],
                )

        target_place, target_room, target_project = new_place, new_room, new_project
        stages_to_clean.append(stages_path)
    else:
        # Root mode (--root): never launch a child company.
        talk_powers = _talk_live_powers(door.call, door.owner)
        has_non_talk_grant = any(
            not _is_plain_talk_grant_for_lead(g, lead, talk_powers)
            for g in src_grants_0.values()
        )
        has_extra_audience = any(who not in (door.owner, lead) for who in in_now_set)
        has_word_turns = any(t.get("messages") for t in old_turns.values())
        needs_work_slice = (
            journal.get("work") is not None
            or (
                not already_at_root_house
                and (
                    bool(src_notes_0)
                    or bool(src_archived_0)
                    or has_word_turns
                    or carrier_rec is not None
                    or has_extra_audience
                    or has_non_talk_grant
                )
            )
        )

        # 2a. Name this Person on the root lead seat via signed lead frame and project.revise, keeping board.
        _ensure_root_lead(door, root_id, root_place, lead)

        # 2b. Ensure the one house room exists at exact `root_place` (every admitted agent is
        # automatically on its roster with role-free Talk read/post powers, no per-agent join needed).
        house_room_id = _ensure_house_room(door, root_place)
        new_project, new_place, new_room = root_id, root_place, house_room_id

        # 2c. If private history exists, establish a distinct relationship slice under root.
        if needs_work_slice:
            existing_work = journal.get("work") if isinstance(journal.get("work"), dict) else None
            if existing_work and existing_work.get("place"):
                work_place = address.normalize_place(existing_work["place"])
                work_room = existing_work.get("room")
            else:
                rel_id = "01" + secrets.token_hex(32)
                work_place = {
                    "world": root_place["world"],
                    "facet": "Whole",
                    "relationship": {"One": rel_id},
                    "project": "Whole",
                }
                work_room = None
                journal["work"] = {"place": work_place, "room": None, "project": root_id}
                address.save_json_file(move_path, journal)

            if not work_room:
                existing_rooms = door.call(door.owner, "scope.read_rooms", work_place, None)
                exact = [
                    r["room"]
                    for r in (existing_rooms or [])
                    if isinstance(r, dict)
                    and isinstance(r.get("room"), str)
                    and address.same_place(r.get("place"), work_place)
                ]
                if len(exact) > 1:
                    raise CutoverError(f"multiple rooms stand at working slice {work_place}: {exact}")
                if len(exact) == 1:
                    work_room = exact[0]
                else:
                    work_room = door.call(door.owner, "scope.make_room", work_place, None)
                    if not isinstance(work_room, str) or not work_room:
                        raise CutoverError(f"scope.make_room returned invalid room: {work_room!r}")
                journal["work"] = {"place": work_place, "room": work_room, "project": root_id}
                address.save_json_file(move_path, journal)

            # Link working room to the root project through Scope.
            linked = door.call(
                door.owner,
                "scope.link_room_project",
                work_place,
                {"room": work_room, "project": root_id},
            )
            if not isinstance(linked, dict) or linked.get("room") != work_room or linked.get("project") != root_id:
                raise CutoverError(f"scope.link_room_project failed for working room: {linked!r}")

            # Seat ONLY Full former audience members before copy_turns; FromNow lead/carrier/helpers
            # are seated with history="FromNow" only after copy_turns converges.
            pre_seat = ([lead] if lead_history == "Full" else []) + list(full_helpers)
            for who in pre_seat:
                _ensure_room_member(
                    door.call, door.owner, work_place, work_room, who,
                    history="Full", role=custom_roles.get(who),
                )
            if carrier_person is not None and carrier_person in in_now_set and carrier_history == "Full":
                _ensure_room_member(
                    door.call, door.owner, work_place, work_room, carrier_person,
                    history="Full", role=custom_roles.get(carrier_person),
                )

            target_place, target_room, target_project = work_place, work_room, root_id
        else:
            target_place, target_room, target_project = new_place, new_room, root_id

    # Capture pre-existing rows at target ONCE before our first copy pass.
    if journal.get("preexisting") is None:
        if address.same_place(old_place, target_place) and old_room == target_room:
            preexisting = {"notes": [], "turns": [], "grants": []}
        else:
            pre_grants = sorted(inventory_grants(door.call, door.owner, grant_holders, target_place).keys())
            pre_notes = sorted(
                inventory_notes(
                    door.call, [door.owner], target_place, exact_place_only=True, strict_writers=False
                ).keys()
            )
            pre_turns = sorted(
                tid
                for tid, seen in read_all_turns(door.call, door.owner, target_place, target_room).items()
                if seen.get("messages")
            )
            preexisting = {"notes": pre_notes, "turns": pre_turns, "grants": pre_grants}
        journal["preexisting"] = preexisting
    else:
        preexisting = journal["preexisting"]

    journal["new"] = {"place": new_place, "room": new_room, "project": new_project}
    journal["work"] = (
        {"place": work_place, "room": work_room, "project": root_id}
        if work_place is not None and work_room is not None
        else None
    )
    journal["target"] = {"place": target_place, "room": target_room, "project": target_project}
    journal["stage"] = "destination_ready"
    address.save_json_file(move_path, journal)

    # --- Copy, reconcile, and verify ---
    grant_map: dict[str, str] = {}
    note_map: dict[str, str] = {}
    archived_note_map: dict[str, str] = {}
    turn_map: dict[str, str] = {}
    counts: dict[str, dict[str, int]]

    if address.same_place(old_place, target_place) and old_room == target_room:
        counts = {
            "before": {"notes": 0, "turns": 0, "grants": 0},
            "after": {"notes": 0, "turns": 0, "grants": 0},
        }
    else:
        exclude_from_old = target_place if address.place_inside(target_place, old_place) else None
        converged = False
        final_before: dict[str, int] = {}
        final_after: dict[str, int] = {}

        for pass_num in range(1, MAX_CONVERGENCE_PASSES + 1):
            src_grants = inventory_grants(door.call, door.owner, grant_holders, old_place)
            src_notes = inventory_notes(
                door.call, note_readers, old_place, exclude_place=exclude_from_old, strict_writers=True
            )
            src_turns = read_all_turns(door.call, door.owner, old_place, old_room)
            src_word_turns = {tid: s for tid, s in src_turns.items() if s.get("messages")}
            cands = list(rec.referenced_ids)
            for n in src_notes.values():
                for ab in n.get("about") or ():
                    if isinstance(ab, str):
                        cands.append(ab)
            src_archived = discover_archived_notes(
                door.call,
                note_readers,
                old_place,
                cands,
                set(src_notes.keys()),
                set(src_turns.keys()),
            )
            src_wake = read_wake_state(door.call, door.owner, old_place, old_room, lead)

            # Re-verify turn authors on every pass in case new turns arrived mid-copy.
            for tid, seen in src_word_turns.items():
                author = seen["row"]["author"]
                if author != door.owner and (author not in door.key_folders or author not in in_now_set):
                    raise CutoverError(
                        f"source turn {tid} author {author} cannot be reconciled; retaining old address"
                    )

            if root_mode and not needs_work_slice and (src_notes or src_archived or src_word_turns):
                raise CutoverError(
                    "private notes or turns arrived at source during clean --root cutover; "
                    "refusing to copy into root house room; rerun to establish a private work slice"
                )

            snap_grants = set(src_grants.keys())
            snap_notes = _note_fingerprint(door.call, src_notes, old_place)
            snap_archived = dict(src_archived)
            snap_turns = _turn_fingerprint(src_turns)

            # 1) Copy Grants BEFORE any resident writes at destination.
            # In clean --root mode (`target_place == root_place`), source Talk-only Grants for `lead`
            # are already satisfied by the automatic standing house-room Talk Grant at root_place:
            # account for them directly without minting duplicate identical Talk Grants.
            house_satisfied_grants = False
            if root_mode and not needs_work_slice:
                if src_grants:
                    dest_lead_grants = inventory_grants(door.call, door.owner, {lead}, target_place)
                    grant_map = _match_house_talk_grants(
                        src_grants, dest_lead_grants, lead, target_place, talk_powers
                    )
                    house_satisfied_grants = True
                else:
                    grant_map = {}
            elif src_grants:
                grant_map = rehome_grants.copy_grants(
                    door.call,
                    door.owner,
                    sorted(grant_holders),
                    old_place,
                    target_place,
                    mapping_path=gmap_path,
                )
            else:
                grant_map = {}
            journal["maps"]["grants"] = grant_map
            journal["stage"] = "grants_copied"
            address.save_json_file(move_path, journal)

            # 2) Copy Notes (live + archived).
            if src_notes or src_archived:
                carried_notes = rehome_notes.copy_notes(
                    door.call,
                    note_readers,
                    old_place,
                    target_place,
                    archived=src_archived or None,
                )
                note_map = dict(carried_notes)
                archived_note_map = dict(carried_notes.archived)
            else:
                note_map = {}
                archived_note_map = {}
            journal["maps"]["notes"] = note_map
            journal["maps"]["archived_notes"] = archived_note_map
            journal["stage"] = "notes_copied"
            address.save_json_file(move_path, journal)

            # 3) Copy Turns.
            if src_word_turns:
                turn_map = rehome_talk.copy_turns(
                    door.call,
                    door.owner,
                    old_place,
                    old_room,
                    target_place,
                    target_room,
                )
            else:
                turn_map = {}
            journal["maps"]["turns"] = turn_map
            journal["stage"] = "turns_copied"
            address.save_json_file(move_path, journal)

            # 4) Reconcile wake-taken control notes and taken-history before first poll.
            expected_wt_texts = _reconcile_wake(
                door,
                old_place,
                old_room,
                target_place,
                target_room,
                lead,
                src_notes,
                src_turns,
                note_map,
                archived_note_map,
                turn_map,
                src_wake,
            )
            journal["stage"] = "wake_reconciled"
            address.save_json_file(move_path, journal)

            # Optional test hook invoked after copy pass before source recheck.
            if after_copy_hook is not None:
                after_copy_hook(
                    {
                        "pass": pass_num,
                        "old_place": old_place,
                        "old_room": old_room,
                        "target_place": target_place,
                        "target_room": target_room,
                        "new_place": new_place,
                        "new_room": new_room,
                        "note_map": dict(note_map),
                        "turn_map": dict(turn_map),
                        "grant_map": dict(grant_map),
                    }
                )

            # 5) Recheck the original for any mid-copy mutation.
            recheck_grants = inventory_grants(door.call, door.owner, grant_holders, old_place)
            recheck_notes = inventory_notes(
                door.call, note_readers, old_place, exclude_place=exclude_from_old, strict_writers=True
            )
            recheck_turns = read_all_turns(door.call, door.owner, old_place, old_room)
            rcands = list(rec.referenced_ids)
            for n in recheck_notes.values():
                for ab in n.get("about") or ():
                    if isinstance(ab, str):
                        rcands.append(ab)
            recheck_archived = discover_archived_notes(
                door.call,
                note_readers,
                old_place,
                rcands,
                set(recheck_notes.keys()),
                set(recheck_turns.keys()),
            )
            if (
                set(recheck_grants.keys()) != snap_grants
                or _note_fingerprint(door.call, recheck_notes, old_place) != snap_notes
                or recheck_archived != snap_archived
                or _turn_fingerprint(recheck_turns) != snap_turns
            ):
                continue

            # 6) Independent materialized destination inventories and 1-to-1 verification.
            dest_readers = [door.owner] + [
                who for who in note_readers if who != door.owner and _can_read_notes(door.call, who, target_place)
            ]
            dest_grants = inventory_grants(door.call, door.owner, grant_holders, target_place)
            dest_notes = inventory_notes(
                door.call, dest_readers, target_place, exact_place_only=True, strict_writers=False
            )
            dest_turns = read_all_turns(door.call, door.owner, target_place, target_room)

            moved_grants = set(dest_grants.keys()) - set(preexisting["grants"])
            moved_notes = set(dest_notes.keys()) - set(preexisting["notes"])
            moved_turns = {
                tid for tid, s in dest_turns.items() if s.get("messages")
            } - set(preexisting["turns"])

            if house_satisfied_grants:
                _match_house_talk_grants(recheck_grants, dest_grants, lead, target_place, talk_powers)
                if (
                    set(grant_map.keys()) != set(recheck_grants.keys())
                    or not set(grant_map.values()).issubset(set(dest_grants.keys()))
                    or moved_grants
                ):
                    raise CutoverError(
                        f"grant inventory mismatch: before={len(recheck_grants)} mapped={len(grant_map)} moved={len(moved_grants)}"
                    )
                after_grants_count = len(recheck_grants)
            else:
                if (
                    set(grant_map.keys()) != set(recheck_grants.keys())
                    or len(set(grant_map.values())) != len(grant_map)
                    or moved_grants != set(grant_map.values())
                ):
                    raise CutoverError(
                        f"grant inventory mismatch: before={len(recheck_grants)} mapped={len(grant_map)} moved={len(moved_grants)}"
                    )
                after_grants_count = len(moved_grants)
            if (
                set(note_map.keys()) != set(recheck_notes.keys())
                or len(set(note_map.values())) != len(note_map)
                or moved_notes != set(note_map.values())
            ):
                raise CutoverError(
                    f"note inventory mismatch: before={len(recheck_notes)} mapped={len(note_map)} moved={len(moved_notes)}"
                )
            if (
                set(archived_note_map.keys()) != set(recheck_archived.keys())
                or len(set(archived_note_map.values())) != len(archived_note_map)
                or (set(archived_note_map.values()) & set(dest_notes.keys()))
            ):
                raise CutoverError(
                    "archived note mapping failed or leaked into live destination list; retaining old address"
                )
            if (
                set(turn_map.keys()) != set(src_word_turns.keys())
                or len(set(turn_map.values())) != len(turn_map)
                or moved_turns != set(turn_map.values())
            ):
                raise CutoverError(
                    f"turn inventory mismatch: before={len(src_word_turns)} mapped={len(turn_map)} moved={len(moved_turns)}"
                )

            _verify_words_and_turns(
                door,
                old_place,
                target_place,
                recheck_notes,
                note_map,
                recheck_archived,
                archived_note_map,
                src_word_turns,
                dest_turns,
                turn_map,
                expected_wt_texts,
            )

            # Verify pause stays effective when source was paused.
            if src_wake is not None and src_wake.get("line") == "paused":
                dest_wake = read_wake_state(door.call, door.owner, target_place, target_room, lead)
                if dest_wake is None or dest_wake.get("line") != "paused":
                    raise CutoverError(
                        f"pause did not remain effective at destination (got {dest_wake!r}); retaining old address"
                    )

            # Verify Owner sees new room by default when inside root_place.
            if address.place_inside(target_place, root_place):
                default_rooms = door.call(door.owner, "scope.read_rooms", None, None)
                if not any(isinstance(r, dict) and r.get("room") == target_room for r in (default_rooms or [])):
                    raise CutoverError(
                        f"Owner default scope.read_rooms does not show destination room {target_room}"
                    )

            # Final original stability check right before staging publication.
            final_grants = inventory_grants(door.call, door.owner, grant_holders, old_place)
            final_notes = inventory_notes(
                door.call, note_readers, old_place, exclude_place=exclude_from_old, strict_writers=True
            )
            final_turns = read_all_turns(door.call, door.owner, old_place, old_room)
            if (
                set(final_grants.keys()) != snap_grants
                or _note_fingerprint(door.call, final_notes, old_place) != snap_notes
                or _turn_fingerprint(final_turns) != snap_turns
            ):
                continue

            final_before = {
                "notes": len(recheck_notes),
                "turns": len(src_word_turns),
                "grants": len(recheck_grants),
            }
            final_after = {
                "notes": len(moved_notes),
                "turns": len(moved_turns),
                "grants": after_grants_count,
            }
            if final_before != final_after:
                raise CutoverError(f"before/after count mismatch: {final_before} != {final_after}")
            converged = True
            break

        if not converged:
            raise CutoverError(
                f"source continued changing across {MAX_CONVERGENCE_PASSES} passes; "
                "retaining working old address; rerun once source writes pause"
            )
        counts = {"before": final_before, "after": final_after}

        # Seat FromNow members ONLY after all copies and rechecks converge so their
        # sight window starts strictly after migrated turns and never narrows copy_turns.
        if from_now_members and not (root_mode and not needs_work_slice):
            time.sleep(0.005)
            for fm in from_now_members:
                _ensure_room_member(
                    door.call,
                    door.owner,
                    target_place,
                    target_room,
                    fm["who"],
                    history="FromNow",
                    role=fm.get("role"),
                )

    # --- Stage and commit replacement record, kits, indexes, and carrier record ---
    new_carrier_grant: str | None = None
    if carrier_rec is not None:
        if carrier_rec.grant and carrier_rec.grant in grant_map:
            new_carrier_grant = grant_map[carrier_rec.grant]
        elif carrier_rec.grant:
            # Verify whether carrier's old grant was standing at old_place; if so, it must have mapped.
            if carrier_rec.grant in src_grants_0:
                raise CutoverError(
                    f"affiliated carrier Grant {carrier_rec.grant} was not mapped at destination; retaining old address"
                )
            new_carrier_grant = carrier_rec.grant
        if journal.get("carrier") is not None:
            journal["carrier"]["new_grant"] = new_carrier_grant

    journal["maps"] = {
        "notes": note_map,
        "archived_notes": archived_note_map,
        "turns": turn_map,
        "grants": grant_map,
    }
    journal["counts"] = counts
    journal["stage"] = "verified"
    address.save_json_file(move_path, journal)

    pub = address.StagedPublication(manifest_path)

    # 1) places and rooms indexes beside the record.
    places_path = record_path.parent / "places"
    rooms_path = record_path.parent / "rooms"
    places_to_add = [new_place] + ([work_place] if work_place is not None else [])
    rooms_to_add = [(new_room, new_place)] + (
        [(work_room, work_place)] if work_place is not None and work_room is not None else []
    )
    old_places_txt = places_path.read_text(encoding="utf-8") if places_path.is_file() else ""
    old_rooms_txt = rooms_path.read_text(encoding="utf-8") if rooms_path.is_file() else ""
    pub.stage(places_path, address.update_places_index(old_places_txt, places_to_add))
    pub.stage(rooms_path, address.update_rooms_index(old_rooms_txt, rooms_to_add))

    # 2) Applicable kits (regenerated preserving harness and model; no model call).
    lead_key_str = str((record_path.parent / f"lead-{company}").resolve())
    for kit_path, part, harness, vhost in address.discover_kit_targets(rec, kit_meta):
        rendered = address.render_kit(
            name=company,
            program=door.program,
            key=lead_key_str,
            seat_door=door.seats_door,
            place=new_place,
            room=new_room,
            lead=lead,
            owner=door.owner,
            vault_short=door.vault_short,
            owner_door=door.owner_door if part == "owner" else "",
            part=part,
            harness=harness,
            model=kit_meta.model,
            table=rec.table or kit_meta.table,
            vault_host=vhost,
            exports=kit_meta.exports,
            host_a=kit_meta.host_a,
            host_b=kit_meta.host_b,
            key_b=kit_meta.key_b or lead_key_str,
            work_place=work_place if part == "company" else None,
            work_room=work_room if part == "company" else None,
        )
        pub.stage(kit_path, rendered)

    # Companion limited work-address kit alongside default kit when --root carried private history.
    if work_place is not None and work_room is not None:
        work_kit_path = (
            Path(rec.new_seat) / ".oneiron" / "work-kit.txt"
            if rec.new_seat
            else record_path.parent / f"attach-{company}.work.txt"
        )
        work_rendered = address.render_kit(
            name=company,
            program=door.program,
            key=lead_key_str,
            seat_door=door.seats_door,
            place=work_place,
            room=work_room,
            lead=lead,
            owner=door.owner,
            vault_short=door.vault_short,
            part="company",
            harness=kit_meta.harness,
            model=kit_meta.model,
            table=rec.table or kit_meta.table,
            vault_host=kit_meta.vault_host,
            exports=kit_meta.exports,
            host_a=kit_meta.host_a,
            host_b=kit_meta.host_b,
            key_b=kit_meta.key_b or lead_key_str,
        )
        pub.stage(work_kit_path, work_rendered)

    # 3) Affiliated carrier record (if present).
    if carrier_rec is not None:
        carrier_lines = address.translate_carrier_lines(
            carrier_rec.lines,
            new_place=target_place,
            new_room=target_room,
            new_grant=new_carrier_grant,
        )
        pub.stage(carrier_rec.path, address.render_lines(carrier_lines))

    # 4) Replacement lead-<name>.made record LAST.
    all_id_map = {**note_map, **archived_note_map, **turn_map}
    new_made_lines = address.translate_made_lines(
        rec.lines,
        new_place=new_place,
        new_room=new_room,
        new_project=new_project,
        id_map=all_id_map,
        work_place=work_place,
        work_room=work_room,
    )
    pub.stage(record_path, address.render_lines(new_made_lines))

    journal["stage"] = "publishing"
    address.save_json_file(move_path, journal)
    pub.commit(cleanup_after=stages_to_clean)

    journal["stage"] = "published"
    address.save_json_file(move_path, journal)
    return counts


def _verify_completed_repeat(
    door: VaultDoor,
    record_path: Path,
    rec: address.MadeRecord,
    carrier_rec: address.MadeRecord | None,
    move_rec: dict[str, Any],
    root_id: str,
    root_place: dict[str, Any],
) -> dict[str, dict[str, int]]:
    """Verify an already-published cutover on repeat and compute independent counts."""
    lead = rec.person
    mode = move_rec["mode"]
    old_place = address.normalize_place(move_rec["old"]["place"])
    old_room = move_rec["old"]["room"]
    new_place = address.normalize_place(move_rec["new"]["place"])
    new_room = move_rec["new"]["room"]
    new_project = move_rec["new"]["project"]
    target_place = address.normalize_place(move_rec["target"]["place"])
    target_room = move_rec["target"]["room"]

    if mode == "root":
        if door.call(door.owner, "project.read_root_lead", None, None) != lead:
            raise CutoverError(f"completed repeat check failed: root lead is no longer {lead}")
        seats = door.call(door.owner, "project.read_seats", None, root_id)
        if not isinstance(seats, dict) or seats.get("lead") != lead or door.owner not in (seats.get("board") or ()):
            raise CutoverError(f"completed repeat check failed on root seats: {seats!r}")
        roster = read_room_roster(door.call, door.owner, root_place, new_room)
        if not any(m["who"] == lead and m.get("in_now") for m in roster["members"]):
            raise CutoverError(f"completed repeat check failed: {lead} is no longer in root room {new_room}")
    else:
        seats = door.call(door.owner, "project.read_seats", None, new_project)
        if (
            not isinstance(seats, dict)
            or seats.get("lead") != lead
            or root_id not in (seats.get("parents") or ())
            or door.owner not in (seats.get("board") or ())
        ):
            raise CutoverError(f"completed repeat check failed on child project seats: {seats!r}")
        roster = read_room_roster(door.call, door.owner, new_place, new_room)
        if not any(m["who"] == lead and m.get("in_now") for m in roster["members"]):
            raise CutoverError(f"completed repeat check failed: {lead} is no longer in project room {new_room}")

    if carrier_rec is not None:
        if not address.same_place(carrier_rec.place, target_place) or carrier_rec.room != target_room:
            raise CutoverError("completed repeat check failed: carrier record disagrees with target address")

    if address.same_place(old_place, target_place) and old_room == target_room:
        return {
            "before": {"notes": 0, "turns": 0, "grants": 0},
            "after": {"notes": 0, "turns": 0, "grants": 0},
        }

    _discover_sibling_keys(door, record_path, lead, rec.company, carrier_rec, [old_place, target_place])

    maps = move_rec.get("maps") or {}
    note_map: dict[str, str] = maps.get("notes") or {}
    turn_map: dict[str, str] = maps.get("turns") or {}
    grant_map: dict[str, str] = maps.get("grants") or {}

    old_roster = read_room_roster(door.call, door.owner, old_place, old_room)
    in_vault = _people_in_vault(door.call, door.owner)
    grant_holders: set[str] = {lead}
    if carrier_rec is not None:
        grant_holders.add(carrier_rec.person)
    for m in old_roster["members"]:
        if m.get("in_now") and m["who"] != door.owner:
            grant_holders.add(m["who"])
    for g in all_exact_standing_grants(door.call, door.owner, old_place):
        h = g.get("holder")
        if isinstance(h, dict) and h.get("kind") == "Person" and h.get("id") in in_vault and h.get("id") != door.owner:
            grant_holders.add(h["id"])

    carrier_person = carrier_rec.person if carrier_rec is not None else None
    old_readers = [door.owner]
    for who in [lead, *sorted(grant_holders)]:
        if who not in old_readers and who != carrier_person and who in door.key_folders and _can_read_notes(door.call, who, old_place):
            old_readers.append(who)
    dest_readers = [door.owner]
    for who in [lead, *sorted(grant_holders)]:
        if who not in dest_readers and who != carrier_person and who in door.key_folders and _can_read_notes(door.call, who, target_place):
            dest_readers.append(who)

    exclude_from_old = target_place if address.place_inside(target_place, old_place) else None
    old_grants = inventory_grants(door.call, door.owner, grant_holders, old_place)
    old_notes = inventory_notes(door.call, old_readers, old_place, exclude_place=exclude_from_old, strict_writers=False)
    old_turns = {
        tid: s for tid, s in read_all_turns(door.call, door.owner, old_place, old_room).items() if s.get("messages")
    }

    dest_grants = inventory_grants(door.call, door.owner, grant_holders, target_place)
    dest_notes = inventory_notes(door.call, dest_readers, target_place, exact_place_only=True, strict_writers=False)
    dest_turns = {
        tid: s for tid, s in read_all_turns(door.call, door.owner, target_place, target_room).items() if s.get("messages")
    }

    if not set(grant_map.values()).issubset(set(dest_grants.keys())):
        raise CutoverError("completed repeat verification failed: mapped destination grant missing")
    if not set(note_map.values()).issubset(set(dest_notes.keys())):
        raise CutoverError("completed repeat verification failed: mapped destination note missing")
    if not set(turn_map.values()).issubset(set(dest_turns.keys())):
        raise CutoverError("completed repeat verification failed: mapped destination turn missing")

    return {
        "before": {
            "notes": len(old_notes),
            "turns": len(old_turns),
            "grants": len(old_grants),
        },
        "after": {
            "notes": len(set(dest_notes.keys()) & set(note_map.values())),
            "turns": len(set(dest_turns.keys()) & set(turn_map.values())),
            "grants": sum(1 for new_gid in grant_map.values() if new_gid in dest_grants),
        },
    }


def _verify_already_homed(
    door: VaultDoor,
    rec: address.MadeRecord,
    carrier_rec: address.MadeRecord | None,
) -> dict[str, dict[str, int]]:
    lead = rec.person
    place = rec.place
    room = rec.room
    roster = read_room_roster(door.call, door.owner, place, room)
    in_vault = _people_in_vault(door.call, door.owner)
    holders: set[str] = {lead}
    if carrier_rec is not None:
        holders.add(carrier_rec.person)
    for m in roster["members"]:
        if m.get("in_now") and m["who"] != door.owner:
            holders.add(m["who"])
    for g in all_exact_standing_grants(door.call, door.owner, place):
        h = g.get("holder")
        if isinstance(h, dict) and h.get("kind") == "Person" and h.get("id") in in_vault and h.get("id") != door.owner:
            holders.add(h["id"])
    carrier_person = carrier_rec.person if carrier_rec is not None else None
    readers = [door.owner]
    for who in [lead, *sorted(holders)]:
        if who not in readers and who != carrier_person and who in door.key_folders and _can_read_notes(door.call, who, place):
            readers.append(who)
    grants = inventory_grants(door.call, door.owner, holders, place)
    notes = inventory_notes(door.call, readers, place, exact_place_only=True, strict_writers=False)
    turns = {tid: s for tid, s in read_all_turns(door.call, door.owner, place, room).items() if s.get("messages")}
    counts = {"notes": len(notes), "turns": len(turns), "grants": len(grants)}
    return {"before": counts, "after": dict(counts)}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="rehome_resident.py",
        description="Change a resident's or company's live address in one Owner command.",
    )
    parser.add_argument("--record", required=True, help="Path to existing lead-<name>.made")
    parser.add_argument(
        "--root",
        action="store_true",
        help="Orchestrator mode: bind root lead seat and join house room instead of founding a child company",
    )
    args = parser.parse_args(argv)

    try:
        result = rehome_resident(args.record, root_mode=args.root)
    except Exception as exc:
        print(f"rehome_resident: {exc}", file=sys.stderr)
        return 1

    print(json.dumps(result, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
