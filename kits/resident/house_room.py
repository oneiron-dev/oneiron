"""Seat the Owner, Orchestrator, and leads in the one house room at the default place."""

from __future__ import annotations

import json
import os
import subprocess
import sys


TALK_REQUIRED_VERBS = ("talk.read.room", "talk.turn.post")
PLACE_AXES = ("world", "facet", "relationship", "project")


class DoorError(RuntimeError):
    """Base error for a door call that did not finish cleanly as done."""


class DoorRefusedError(DoorError):
    """A door call refused by the vault."""

    def __init__(self, word: str, why: str, raw: str = "") -> None:
        self.word = word
        self.why = why
        self.raw = raw
        super().__init__(f"{word}: {why}" if why else word)


class DoorHeldError(DoorError):
    """A door call held by Check-in, carrying its receipt and ask id."""

    def __init__(
        self,
        envelope: dict,
        *,
        verb: str,
        ask_id: str | None = None,
        once: str | None = None,
    ) -> None:
        self.envelope = envelope
        self.verb = verb
        self.ask_id = ask_id
        self.once = once
        super().__init__(f"{verb} held (ask={ask_id or 'unknown'})")


def _normalize_axis(axis: object, name: str) -> str | dict[str, str]:
    if axis == "Whole":
        return "Whole"
    if isinstance(axis, dict) and set(axis.keys()) == {"One"}:
        val = axis["One"]
        if isinstance(val, str) and val:
            return {"One": val}
    raise ValueError(f"invalid Place axis {name!r}: {axis!r}")


def _normalize_place(root: object) -> dict[str, object]:
    if isinstance(root, str):
        try:
            root = json.loads(root)
        except json.JSONDecodeError as exc:
            raise ValueError(f"root Place JSON does not decode: {exc}") from exc
    if not isinstance(root, dict) or set(root.keys()) != set(PLACE_AXES):
        raise ValueError(f"expected Place object with keys {PLACE_AXES}, got {root!r}")
    world = root["world"]
    if not isinstance(world, str) or not world:
        raise ValueError(f"invalid Place world: {world!r}")
    return {
        "world": world,
        "facet": _normalize_axis(root["facet"], "facet"),
        "relationship": _normalize_axis(root["relationship"], "relationship"),
        "project": _normalize_axis(root["project"], "project"),
    }


def _same_place(a: object, b: dict[str, object]) -> bool:
    if not isinstance(a, dict) or set(a.keys()) != set(PLACE_AXES):
        return False
    return (
        a.get("world") == b["world"]
        and a.get("facet") == b["facet"]
        and a.get("relationship") == b["relationship"]
        and a.get("project") == b["project"]
    )


def _axis_inside(inner: object, outer: object) -> bool:
    if outer == "Whole":
        return True
    return inner == outer


def _place_inside(inner: dict[str, object], outer: object) -> bool:
    if not isinstance(outer, dict) or set(outer.keys()) != set(PLACE_AXES):
        return False
    return (
        inner["world"] == outer.get("world")
        and _axis_inside(inner["facet"], outer.get("facet"))
        and _axis_inside(inner["relationship"], outer.get("relationship"))
        and _axis_inside(inner["project"], outer.get("project"))
    )


def _reach_is_exact_place(reach: object, place: dict[str, object]) -> bool:
    return (
        isinstance(reach, dict)
        and set(reach.keys()) == {"At"}
        and _same_place(reach["At"], place)
    )


def _reach_covers_place(reach: object, place: dict[str, object]) -> bool:
    if reach == "Vault":
        return True
    if isinstance(reach, dict) and set(reach.keys()) == {"At"}:
        return _place_inside(place, reach["At"])
    return False


def _is_ordinary_standing_kind(kind: object) -> bool:
    return kind == "Ordinary"


def _standing_role_free_powers_at(
    shown: object,
    person: str,
    root: dict[str, object],
) -> set[str]:
    if not isinstance(shown, dict) or not isinstance(shown.get("grants"), list):
        raise RuntimeError(f"grant.show returned unexpected shape: {shown!r}")
    covered: set[str] = set()
    want_holder = {"kind": "Person", "id": person}
    for entry in shown["grants"]:
        if not (isinstance(entry, (list, tuple)) and len(entry) == 2):
            continue
        grant, state = entry
        if state != "Standing" or not isinstance(grant, dict):
            continue
        if grant.get("holder") != want_holder:
            continue
        if grant.get("role") is not None:
            continue
        if not _is_ordinary_standing_kind(grant.get("kind")):
            continue
        if not _reach_is_exact_place(grant.get("reach"), root):
            continue
        narrowed: set[str] = set()
        for narrowing in grant.get("narrowings") or []:
            if not isinstance(narrowing, dict):
                continue
            if _reach_covers_place(narrowing.get("at"), root):
                for power in narrowing.get("removes") or []:
                    if isinstance(power, str):
                        narrowed.add(power)
        for power in grant.get("powers") or []:
            if isinstance(power, str) and power not in narrowed:
                covered.add(power)
    return covered


def _talk_live_powers(verbs: object) -> list[str]:
    if not isinstance(verbs, list):
        raise RuntimeError(f"pack.list_verbs returned unexpected shape: {verbs!r}")
    by_name: dict[str, str] = {}
    for entry in verbs:
        if (
            isinstance(entry, dict)
            and isinstance(entry.get("name"), str)
            and isinstance(entry.get("power"), str)
        ):
            by_name[entry["name"]] = entry["power"]
    missing = [name for name in TALK_REQUIRED_VERBS if name not in by_name]
    if missing:
        raise RuntimeError(f"Talk verbs not installed: {', '.join(missing)}")
    return sorted({by_name[name] for name in TALK_REQUIRED_VERBS})


def join(call, owner: str, root: dict[str, object] | str, people) -> str:
    """Seat `people` alongside `owner` in the one room at `root` with role-free Talk powers.

    `call(who, verb, place, args, *, once=None)` submits as `who` (Person id text) using
    existing door JSON shapes (`place` is a Place dict or None for default) and returns the
    decoded `output` of a `done` answer, not the outer envelope.
    """
    if not isinstance(owner, str) or not owner:
        raise ValueError(f"invalid owner Person id: {owner!r}")
    root_place = _normalize_place(root)

    seen_people: list[str] = []
    for person in people:
        if not isinstance(person, str) or not person:
            raise ValueError(f"invalid Person id: {person!r}")
        if person not in seen_people:
            seen_people.append(person)

    verbs = call(owner, "pack.list_verbs", None, None)
    talk_powers = _talk_live_powers(verbs)

    rooms = call(owner, "scope.read_rooms", root_place, None)
    if not isinstance(rooms, list):
        raise RuntimeError(f"scope.read_rooms returned unexpected shape: {rooms!r}")
    exact_rooms = [
        entry
        for entry in rooms
        if isinstance(entry, dict)
        and isinstance(entry.get("room"), str)
        and _same_place(entry.get("place"), root_place)
    ]
    if len(exact_rooms) > 1:
        ids = ", ".join(entry["room"] for entry in exact_rooms)
        raise RuntimeError(f"multiple rooms stand at exact root place: {ids}")
    if len(exact_rooms) == 1:
        room_id = exact_rooms[0]["room"]
    else:
        room_id = call(owner, "scope.make_room", root_place, None)
        if not isinstance(room_id, str) or not room_id:
            raise RuntimeError(f"scope.make_room returned no room id: {room_id!r}")

    roster = call(
        owner,
        "scope.read_roster",
        root_place,
        {"of": room_id, "within": {"from": None, "until": None}, "labels": False},
    )
    if not isinstance(roster, dict) or not isinstance(roster.get("members"), list):
        raise RuntimeError(f"scope.read_roster returned unexpected shape: {roster!r}")
    current = {
        member["who"]
        for member in roster["members"]
        if isinstance(member, dict)
        and member.get("in_now") is True
        and isinstance(member.get("who"), str)
    }

    for person in [owner, *seen_people]:
        if person not in current:
            call(
                owner,
                "scope.add_to_room",
                root_place,
                {"room": room_id, "who": person, "history": "Full", "role": None},
            )
            current.add(person)

    non_owners = [person for person in seen_people if person != owner]
    if non_owners:
        shown = call(owner, "grant.show", None, None)
        for person in non_owners:
            covered = _standing_role_free_powers_at(shown, person, root_place)
            missing_powers = [p for p in talk_powers if p not in covered]
            if missing_powers:
                call(
                    owner,
                    "grant.give",
                    None,
                    {
                        "holder": {"kind": "Person", "id": person},
                        "role": None,
                        "powers": missing_powers,
                        "reach": {"At": root_place},
                        "kind": "Ordinary",
                        "line_maxima": {},
                        "widens": None,
                    },
                )

    return room_id


def _extract_refusal(stderr: str, stdout: str) -> tuple[str, str]:
    for text in (stdout, stderr):
        for line in text.splitlines():
            line = line.strip()
            if not line:
                continue
            try:
                parsed = json.loads(line)
            except json.JSONDecodeError:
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


def _extract_held_ask_id(envelope: dict) -> str | None:
    receipt = envelope.get("receipt")
    if not isinstance(receipt, dict):
        return None
    ids = []
    for entry in receipt.get("changed") or []:
        if isinstance(entry, dict) and entry.get("table") == "checkin.ask":
            key = entry.get("key")
            if isinstance(key, list) and all(isinstance(b, int) for b in key):
                ids.append(bytes(key).hex())
    return ids[0] if len(ids) == 1 else None


def _base_env(door_path: str) -> dict[str, str]:
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith("ONEIRON_")
    }
    env["ONEIRON_DOOR"] = door_path
    return env


def owner_id_from_door(program: str, owner_door: str, *, timeout: int = 60) -> str:
    """Resolve the vault Owner's Person id from the Owner's door."""
    env = _base_env(owner_door)
    res = subprocess.run(
        [program, "status"],
        env=env,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    if res.returncode == 0:
        try:
            status = json.loads(res.stdout)
        except json.JSONDecodeError:
            status = None
        if isinstance(status, dict):
            for key in ("owner", "first_person", "person"):
                val = status.get(key)
                if isinstance(val, str) and val:
                    return val
    res = subprocess.run(
        [program, "call", "people.read", "null"],
        env=env,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    if res.returncode == 0:
        try:
            env_doc = json.loads(res.stdout)
        except json.JSONDecodeError:
            env_doc = None
        if isinstance(env_doc, dict) and env_doc.get("answer") == "done":
            out = env_doc.get("output")
            if isinstance(out, dict):
                for key in ("person", "id"):
                    val = out.get(key)
                    if isinstance(val, str) and val:
                        return val
    raise DoorError(f"could not determine Owner id from {owner_door}: {res.stderr.strip() or res.stdout.strip()}")


def make_door_call(
    program: str,
    owner_door: str,
    owner: str,
    *,
    seat_door: str | None = None,
    keys: dict[str, str] | None = None,
    timeout: int = 60,
):
    """Build a `call(who, verb, place, args, *, once=None)` adapter over one local vault's door.

    Non-Owner writers must have their own key directory in `keys` and submit through `seat_door`
    (when provided) with `--as <key_dir>`. The Owner's identity is never borrowed for another writer.
    Returns the decoded `output` of a `done` answer, raises `DoorHeldError` on `held`, and raises
    `DoorRefusedError` on refusal.
    """
    key_map = dict(keys or {})

    def call(who: str, verb: str, place, args, *, once: str | None = None):
        if not isinstance(who, str) or not who:
            raise ValueError(f"invalid caller Person id: {who!r}")
        if who in key_map:
            door_path = seat_door or owner_door
            cmd = [program, "--as", key_map[who], "call", verb]
        elif who == owner:
            door_path = owner_door
            cmd = [program, "call", verb]
        else:
            raise ValueError(
                f"no key configured for person {who}; refusing to borrow Owner identity"
            )

        if place is not None:
            norm_place = _normalize_place(place)
            cmd.extend(["--place", json.dumps(norm_place, separators=(",", ":"))])
        if once is not None:
            cmd.extend(["--call", once])
        cmd.append("--args-stdin")

        payload = json.dumps(args, separators=(",", ":"))
        res = subprocess.run(
            cmd,
            input=payload,
            env=_base_env(door_path),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
        if res.returncode != 0:
            word, why = _extract_refusal(res.stderr, res.stdout)
            raise DoorRefusedError(word, why, raw=(res.stderr + "\n" + res.stdout).strip())
        try:
            envelope = json.loads(res.stdout)
        except json.JSONDecodeError as exc:
            raise DoorError(f"{verb} returned non-JSON: {res.stdout[:200]!r}") from exc
        if not isinstance(envelope, dict):
            raise DoorError(f"{verb} returned non-object envelope: {envelope!r}")

        answer = envelope.get("answer")
        if answer == "done":
            receipt = envelope.get("receipt")
            if isinstance(receipt, dict) and isinstance(receipt.get("actor"), dict):
                actor = receipt["actor"]
                if actor.get("kind") != "Person" or actor.get("id") != who:
                    raise DoorError(
                        f"{verb} receipt actor mismatch: expected Person {who}, got {actor!r}"
                    )
            return envelope.get("output")
        if answer == "held":
            raise DoorHeldError(
                envelope,
                verb=verb,
                ask_id=_extract_held_ask_id(envelope),
                once=once,
            )
        raise DoorError(f"{verb} answered {answer!r}: {envelope!r}")

    return call


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else list(argv)
    if len(args) < 1:
        print(
            "usage: python3 -I kits/resident/house_room.py ROOT_JSON [PERSON...]",
            file=sys.stderr,
        )
        return 2
    program = os.environ.get("ONEIRON_PROGRAM", "").strip()
    door = os.environ.get("ONEIRON_DOOR", "").strip()
    if not program or not door:
        print(
            "house_room.py requires ONEIRON_PROGRAM and ONEIRON_DOOR of the Owner",
            file=sys.stderr,
        )
        return 2
    try:
        root = _normalize_place(args[0])
        people = args[1:]
        owner = owner_id_from_door(program, door)
        call = make_door_call(program, door, owner)
        room_id = join(call, owner, root, people)
    except Exception as exc:
        print(f"house_room: {exc}", file=sys.stderr)
        return 1
    print(room_id)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
