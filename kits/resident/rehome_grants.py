"""Copy a resident's standing Grants from an exact source Place to a target Place.

Public entry point:
    copy_grants(call, owner, holders, old, new) -> {old_grant_id: new_grant_id}

Contract:
- `call(who, verb, place, args, *, once=None)` submits as Person id text `who`
  using existing door JSON shapes (`place` is a Place dict or None for default),
  passes optional `once` to `--call`, and returns a `done` answer's decoded
  `output` (never the envelope).
- Only `Standing` Grants in the direct Owner's `grant.show` `output.grants` pairs
  whose holder is `Person` in `holders` and whose reach is exact `At(old)` are
  selected. Vault/house reach, ancestor/child reach, unrelated table reach,
  unselected holders, and non-Standing (ended/taken-back) Grants are untouched.
- Effective terms (role, explicit no-role or extra powers, kind/expiry,
  proposal-only, line maxima, narrowings, and Delegate parent bounds) are
  replayed at `At(new)` through `grant.give` / `grant.give_role` as equivalent
  or narrower authority, never flattened to `member` and never resetting an
  expiry.
- Source Grants are never revoked or altered.
- Duplicate/similar Grants, pending holds, and restarts are resolved by
  id-keyed stable `--call` names, multiplicity matching, optional durable
  mapping, and verification against the actual standing Grants at `At(new)`.
"""

from __future__ import annotations

from collections import OrderedDict
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from typing import Any, Callable, Iterable


_PLACE_KEYS = frozenset(("world", "facet", "relationship", "project"))
_AXIS_NAMES = ("facet", "relationship", "project")
_MAX_DELEGATE_DEPTH = 8
_CALL_PREFIX = "rehome-grant-v1"
_OWNER_ROLE = "owner"
_SETTING_KEY_PREFIX = "setting.key."
_ROLE_SCOPE_KEY = "grant.role_scope"
_PERSON_ENDS_KEY = "grant.person_access_ends_after_ms"
_RECENT_LIMIT = 4096

# Bounded in-process tie-breaker for replayed identical-signature twins.
# Never skips vault calls; every candidate is re-verified against live `grant.show`.
_RECENT_MAPPINGS: OrderedDict[tuple[str, str, str, str], str] = OrderedDict()


class GrantTransferError(RuntimeError):
    """Raised when standing Grant transfer cannot be verified honestly."""


class CallHeldError(GrantTransferError):
    """Raised by `make_door_caller` when a door call answers `held`."""

    def __init__(
        self,
        verb: str,
        who: str,
        once: str | None,
        held: Any,
        receipt: Any,
        envelope: dict[str, Any],
    ) -> None:
        self.verb = verb
        self.who = who
        self.once = once
        self.held = held
        self.receipt = receipt
        self.envelope = envelope
        super().__init__(
            f"door call {verb} as {who} was held (once={once!r}, held={held!r})"
        )


class CallRefusedError(GrantTransferError):
    """Raised by `make_door_caller` when a door call is refused or fails."""

    def __init__(
        self,
        verb: str,
        who: str,
        once: str | None,
        returncode: int,
        stdout: str,
        stderr: str,
    ) -> None:
        self.verb = verb
        self.who = who
        self.once = once
        self.returncode = returncode
        self.stdout = stdout
        self.stderr = stderr
        detail = (stderr.strip() or stdout.strip() or f"exit {returncode}")[:400]
        super().__init__(f"door call {verb} as {who} failed: {detail}")


def _canonical_json(value: Any) -> str:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def _remember_mapping(
    owner: str, old_json: str, new_json: str, old_id: str, new_id: str
) -> None:
    key = (owner, old_json, new_json, old_id)
    _RECENT_MAPPINGS[key] = new_id
    _RECENT_MAPPINGS.move_to_end(key)
    while len(_RECENT_MAPPINGS) > _RECENT_LIMIT:
        _RECENT_MAPPINGS.popitem(last=False)


def _validate_person_id(value: Any, label: str) -> str:
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{label} must be a non-empty Person id string")
    return value


def _validate_place(place: Any, label: str) -> dict[str, Any]:
    if not isinstance(place, dict) or frozenset(place.keys()) != _PLACE_KEYS:
        raise ValueError(
            f"{label} must be an exact Place object with keys {sorted(_PLACE_KEYS)}"
        )
    world = place["world"]
    if not isinstance(world, str) or not world:
        raise ValueError(f"{label}.world must be a non-empty id string")
    out: dict[str, Any] = {"world": world}
    for axis_name in _AXIS_NAMES:
        axis = place[axis_name]
        if axis == "Whole":
            out[axis_name] = "Whole"
        elif (
            isinstance(axis, dict)
            and len(axis) == 1
            and "One" in axis
            and isinstance(axis["One"], str)
            and axis["One"]
        ):
            out[axis_name] = {"One": axis["One"]}
        else:
            raise ValueError(
                f"{label}.{axis_name} must be 'Whole' or {{'One': '<id>'}}"
            )
    return out


def _validate_holders(holders: Iterable[str]) -> set[str]:
    if isinstance(holders, (str, bytes)):
        raise TypeError("holders must be an iterable of Person id strings, not str/bytes")
    out: set[str] = set()
    for item in holders:
        out.add(_validate_person_id(item, "holder"))
    return out


def _axis_inside(inner: Any, outer: Any) -> bool:
    if outer == "Whole":
        return True
    if inner == "Whole":
        return False
    return inner == outer


def _axis_meet(a: Any, b: Any) -> Any | None:
    if a == "Whole":
        return b
    if b == "Whole":
        return a
    return a if a == b else None


def _place_inside(inner: dict[str, Any], outer: dict[str, Any]) -> bool:
    return (
        inner["world"] == outer["world"]
        and _axis_inside(inner["facet"], outer["facet"])
        and _axis_inside(inner["relationship"], outer["relationship"])
        and _axis_inside(inner["project"], outer["project"])
    )


def _place_stricter(a: dict[str, Any], b: dict[str, Any]) -> dict[str, Any] | None:
    if a["world"] != b["world"]:
        return None
    facet = _axis_meet(a["facet"], b["facet"])
    rel = _axis_meet(a["relationship"], b["relationship"])
    proj = _axis_meet(a["project"], b["project"])
    if facet is None or rel is None or proj is None:
        return None
    return {"world": a["world"], "facet": facet, "relationship": rel, "project": proj}


def _reach_is_at(reach: Any, place: dict[str, Any]) -> bool:
    return isinstance(reach, dict) and len(reach) == 1 and reach.get("At") == place


def _reach_covers(reach: Any, place: dict[str, Any], ancestors: list[dict[str, Any]]) -> bool:
    if reach == "Vault":
        return True
    if isinstance(reach, dict) and len(reach) == 1 and isinstance(reach.get("At"), dict):
        outer = reach["At"]
        if _place_inside(place, outer):
            return True
        return any(_place_inside(anc, outer) for anc in ancestors)
    return False


def _narrowing_affects_place(
    narrow_reach: Any, place: dict[str, Any], ancestors: list[dict[str, Any]]
) -> bool:
    """True if a narrowing at `narrow_reach` covers or overlaps `place`."""
    if narrow_reach == "Vault":
        return True
    if (
        isinstance(narrow_reach, dict)
        and len(narrow_reach) == 1
        and isinstance(narrow_reach.get("At"), dict)
    ):
        np = narrow_reach["At"]
        if _place_stricter(place, np) is not None:
            return True
        return any(_place_inside(anc, np) for anc in ancestors)
    return False


def _parse_end_choice(end: Any) -> int | None:
    if end == "Never" or end == "Default":
        return None
    if isinstance(end, dict) and len(end) == 1 and "At" in end:
        at = end["At"]
        if isinstance(at, bool) or not isinstance(at, int) or at < 0:
            raise ValueError(f"invalid EndChoice::At moment: {at!r}")
        return at
    raise ValueError(f"unknown EndChoice: {end!r}")


def _parse_kind(kind: Any) -> tuple[str, int | None, bool, bool]:
    """Return (family, end_ms_or_none, is_delegate, is_proposal)."""
    if kind == "Ordinary":
        return ("Ordinary", None, False, False)
    if not isinstance(kind, dict) or len(kind) != 1:
        raise ValueError(f"unknown GrantKind: {kind!r}")
    (variant, body), = kind.items()
    if not isinstance(body, dict):
        raise ValueError(f"malformed GrantKind body for {variant}: {body!r}")
    if variant == "OrdinaryEnding":
        return ("OrdinaryEnding", _parse_end_choice(body["end"]), False, False)
    if variant == "Delegate":
        ends = body["ends"]
        if isinstance(ends, bool) or not isinstance(ends, int) or ends < 0:
            raise ValueError(f"invalid Delegate.ends: {ends!r}")
        return ("Delegate", ends, True, False)
    if variant == "DelegateEnding":
        return ("DelegateEnding", _parse_end_choice(body["end"]), True, False)
    if variant == "Proposal":
        return ("Proposal", _parse_end_choice(body["end"]), False, True)
    if variant == "Support":
        ends = body["ends"]
        if isinstance(ends, bool) or not isinstance(ends, int) or ends < 0:
            raise ValueError(f"invalid Support.ends: {ends!r}")
        return ("Support", ends, False, False)
    if variant == "ComputePermit":
        ends = body["ends"]
        if isinstance(ends, bool) or not isinstance(ends, int) or ends < 0:
            raise ValueError(f"invalid ComputePermit.ends: {ends!r}")
        return ("ComputePermit", ends, False, False)
    raise ValueError(f"unknown GrantKind variant: {variant!r}")


def _min_end(a: int | None, b: int | None) -> int | None:
    if a is None:
        return b
    if b is None:
        return a
    return a if a <= b else b


def _build_kind(family: str, end_ms: int | None) -> Any:
    if family == "Ordinary":
        if end_ms is not None:
            return {"OrdinaryEnding": {"end": {"At": end_ms}}}
        return "Ordinary"
    if family == "OrdinaryEnding":
        return {"OrdinaryEnding": {"end": {"At": end_ms} if end_ms is not None else "Never"}}
    if family == "Delegate":
        if end_ms is None:
            raise ValueError("Delegate kind requires a concrete ends moment")
        return {"Delegate": {"ends": end_ms}}
    if family == "DelegateEnding":
        return {"DelegateEnding": {"end": {"At": end_ms} if end_ms is not None else "Never"}}
    if family == "Proposal":
        return {"Proposal": {"end": {"At": end_ms} if end_ms is not None else "Never"}}
    if family == "Support":
        if end_ms is None:
            raise ValueError("Support kind requires a concrete ends moment")
        return {"Support": {"ends": end_ms}}
    if family == "ComputePermit":
        if end_ms is None:
            raise ValueError("ComputePermit kind requires a concrete ends moment")
        return {"ComputePermit": {"ends": end_ms}}
    raise ValueError(f"unknown GrantKind family: {family!r}")


def _kind_signature(kind: Any) -> tuple[str, int | None]:
    family, end_ms, _, _ = _parse_kind(kind)
    return (family, end_ms)


def _is_owner_grant(grant: dict[str, Any]) -> bool:
    holder = grant.get("holder")
    return (
        grant.get("role") == _OWNER_ROLE
        and grant.get("reach") == "Vault"
        and grant.get("kind") == "Ordinary"
        and isinstance(holder, dict)
        and holder.get("kind") == "Person"
    )


def _giver_is_owner(giver: Any, owner_persons: set[str]) -> bool:
    if giver == "Root":
        return True
    if isinstance(giver, dict) and len(giver) == 1 and "Person" in giver:
        return giver["Person"] in owner_persons
    return False


def _standing_signature(grant: dict[str, Any]) -> tuple[Any, ...]:
    holder = grant["holder"]
    role = grant.get("role")
    powers = tuple(sorted(grant.get("powers") or ()))
    kind_sig = _kind_signature(grant["kind"])
    raw_maxima = grant.get("line_maxima") or {}
    maxima = tuple(sorted((str(k), int(v)) for k, v in raw_maxima.items()))
    narrowings = tuple(
        sorted(
            (_canonical_json(n["at"]), tuple(sorted(n.get("removes") or ())))
            for n in (grant.get("narrowings") or ())
            if n.get("removes")
        )
    )
    return (holder["kind"], holder["id"], role, powers, kind_sig, maxima, narrowings)


def _signature_matches(
    actual_sig: tuple[Any, ...],
    expected_sig: tuple[Any, ...],
    ctx: _VaultContext,
) -> bool:
    """Compare actual standing Grant signature to expected target signature.

    Requires exact match, except when an `Ordinary` give (no source expiry) is
    narrowed to `OrdinaryEnding { At: ... }` by an active vault Setting
    `grant.person_access_ends_after_ms`.
    """
    if actual_sig == expected_sig:
        return True
    if (
        expected_sig[4] == ("Ordinary", None)
        and actual_sig[4][0] == "OrdinaryEnding"
        and actual_sig[4][1] is not None
        and actual_sig[:4] == expected_sig[:4]
        and actual_sig[5:] == expected_sig[5:]
    ):
        return ctx.person_default_ends()
    return False


def _parse_shown_grants(shown: Any) -> list[tuple[dict[str, Any], str]]:
    if not isinstance(shown, dict) or not isinstance(shown.get("grants"), list):
        raise GrantTransferError(
            "grant.show must return decoded output with a 'grants' list, not an envelope"
        )
    out: list[tuple[dict[str, Any], str]] = []
    for entry in shown["grants"]:
        if not isinstance(entry, (list, tuple)) or len(entry) != 2:
            raise GrantTransferError(f"malformed grant.show entry: {entry!r}")
        grant, state = entry
        if not isinstance(grant, dict) or not isinstance(state, str):
            raise GrantTransferError(f"malformed grant.show pair: {entry!r}")
        if not isinstance(grant.get("id"), str) or not grant["id"]:
            raise GrantTransferError(f"grant missing id: {grant!r}")
        out.append((grant, state))
    return out


def _standing_at_place(
    entries: list[tuple[dict[str, Any], str]], place: dict[str, Any]
) -> dict[str, dict[str, Any]]:
    return {
        grant["id"]: grant
        for grant, state in entries
        if state == "Standing" and _reach_is_at(grant.get("reach"), place)
    }


def _parse_role_table(setting_out: Any) -> dict[str, set[str]]:
    if not isinstance(setting_out, dict):
        raise GrantTransferError(
            f"unexpected setting.read output for {_ROLE_SCOPE_KEY}: {setting_out!r}"
        )
    val = setting_out.get("value")
    if not isinstance(val, dict) or "Map" not in val or not isinstance(val["Map"], dict):
        raise GrantTransferError(f"role table setting {_ROLE_SCOPE_KEY} is missing or unreadable")
    table: dict[str, set[str]] = {}
    for role_name, list_val in val["Map"].items():
        if (
            not isinstance(list_val, dict)
            or "List" not in list_val
            or not isinstance(list_val["List"], list)
        ):
            raise GrantTransferError(f"role table row {role_name!r} is unreadable")
        powers: set[str] = set()
        for elem in list_val["List"]:
            if isinstance(elem, dict) and isinstance(elem.get("Name"), str):
                powers.add(elem["Name"])
            elif isinstance(elem, str):
                powers.add(elem)
            else:
                raise GrantTransferError(
                    f"role table power entry in {role_name!r} is unreadable: {elem!r}"
                )
        table[role_name] = powers
    return table


def _parse_person_ends_set(setting_out: Any) -> bool:
    if not isinstance(setting_out, dict):
        return False
    val = setting_out.get("value")
    return (
        isinstance(val, dict)
        and isinstance(val.get("Int"), int)
        and not isinstance(val.get("Int"), bool)
    )


def _stable_once_name(
    owner: str,
    old: dict[str, Any],
    new: dict[str, Any],
    source_id: str,
    verb: str,
    args: dict[str, Any],
) -> str:
    payload = _canonical_json(
        {
            "v": 1,
            "owner": owner,
            "old": old,
            "new": new,
            "source_id": source_id,
            "verb": verb,
            "args": args,
        }
    ).encode("utf-8")
    return f"{_CALL_PREFIX}:{hashlib.sha256(payload).hexdigest()[:32]}"


@dataclass(frozen=True)
class _TransferPlan:
    old_id: str
    holder_id: str
    verb: str
    args: dict[str, Any]
    once: str
    expected_sig: tuple[Any, ...]


class _VaultContext:
    """Lazy, cached reads for role table, default expiry setting, and parent chain."""

    def __init__(
        self,
        call: Callable[..., Any],
        owner: str,
        old: dict[str, Any],
        entries: list[tuple[dict[str, Any], str]],
    ) -> None:
        self.call = call
        self.owner = owner
        self.old = old
        self.entries = entries
        self.by_id: dict[str, tuple[dict[str, Any], str]] = {
            g["id"]: (g, s) for g, s in entries
        }
        self.owner_persons: set[str] = {
            g["holder"]["id"]
            for g, s in entries
            if s == "Standing" and _is_owner_grant(g)
        }
        self._role_table: dict[str, set[str]] | None = None
        self._all_core_powers: set[str] | None = None
        self._person_default_ends: bool | None = None
        self._old_ancestors: list[dict[str, Any]] | None = None

    def role_table(self) -> dict[str, set[str]]:
        if self._role_table is None:
            out = self.call(self.owner, "setting.read", None, _ROLE_SCOPE_KEY)
            self._role_table = _parse_role_table(out)
            self._all_core_powers = (
                set().union(*self._role_table.values()) if self._role_table else set()
            )
        return self._role_table

    def all_core_powers(self) -> set[str]:
        self.role_table()
        assert self._all_core_powers is not None
        return self._all_core_powers

    def person_default_ends(self) -> bool:
        if self._person_default_ends is None:
            try:
                out = self.call(self.owner, "setting.read", None, _PERSON_ENDS_KEY)
                self._person_default_ends = _parse_person_ends_set(out)
            except (KeyError, NotImplementedError):
                self._person_default_ends = False
        return self._person_default_ends

    def old_ancestors(self) -> list[dict[str, Any]]:
        if self._old_ancestors is None:
            proj = self.old["project"]
            if proj == "Whole":
                self._old_ancestors = []
            else:
                try:
                    chain = self.call(
                        self.owner, "project.read_parent_chain", self.old, proj["One"]
                    )
                    ancs = []
                    if isinstance(chain, dict) and isinstance(chain.get("ancestors"), list):
                        for pair in chain["ancestors"]:
                            if (
                                isinstance(pair, (list, tuple))
                                and len(pair) == 2
                                and isinstance(pair[1], dict)
                            ):
                                ancs.append(pair[1])
                    self._old_ancestors = ancs
                except (KeyError, NotImplementedError):
                    self._old_ancestors = []
        return self._old_ancestors

    def removed_at_old(self, grant: dict[str, Any]) -> set[str]:
        removed: set[str] = set()
        narrowings = grant.get("narrowings") or ()
        if not narrowings:
            return removed
        need_ancestors = any(
            isinstance(n.get("at"), dict)
            and isinstance(n["at"].get("At"), dict)
            and n["at"]["At"].get("project") != "Whole"
            for n in narrowings
        )
        ancs = self.old_ancestors() if (need_ancestors and self.old["project"] != "Whole") else []
        for n in narrowings:
            rems = n.get("removes") or ()
            if not rems:
                continue
            if _narrowing_affects_place(n["at"], self.old, ancs):
                removed.update(rems)
        return removed

    def reach_covers_old(self, reach: Any) -> bool:
        if reach == "Vault":
            return True
        if isinstance(reach, dict) and isinstance(reach.get("At"), dict):
            if _place_inside(self.old, reach["At"]):
                return True
            if self.old["project"] != "Whole" and reach["At"].get("project") != "Whole":
                return _reach_covers(reach, self.old, self.old_ancestors())
        return False

    def plan_for(self, grant: dict[str, Any], new: dict[str, Any]) -> _TransferPlan | None:
        """Compute equivalent-or-narrower transfer plan at `At(new)`, or None if dead/empty."""
        holder_id = grant["holder"]["id"]
        role = grant.get("role")
        if role == _OWNER_ROLE:
            raise ValueError(f"refusing to copy blanket owner role Grant {grant['id']}")
        if holder_id == self.owner:
            raise ValueError(
                f"cannot re-give Grant {grant['id']} to owner {self.owner} as self"
            )

        family, eff_end, is_delegate, is_proposal = _parse_kind(grant["kind"])
        if is_proposal and role is not None:
            raise ValueError(f"proposal Grant {grant['id']} cannot carry role {role!r}")

        own_powers = set(grant.get("powers") or ())
        own_removed = self.removed_at_old(grant)

        if role is None:
            eff_role: str | None = None
            eff_powers = own_powers - own_removed
        elif not own_removed:
            eff_role = role
            eff_powers = own_powers
        else:
            table = self.role_table()
            if role not in table:
                raise GrantTransferError(
                    f"cannot expand narrowed role {role!r} of Grant {grant['id']}: "
                    f"role not in {_ROLE_SCOPE_KEY}"
                )
            eff_role = None
            eff_powers = (set(table[role]) | own_powers) - own_removed

        raw_maxima = grant.get("line_maxima") or {}
        eff_maxima: dict[str, int] = {str(k): int(v) for k, v in raw_maxima.items()}

        if not _giver_is_owner(grant.get("giver"), self.owner_persons):
            eff_powers = {p for p in eff_powers if not p.startswith(_SETTING_KEY_PREFIX)}

        if is_delegate:
            parent_id = grant.get("parent")
            if not isinstance(parent_id, str) or not parent_id:
                return None
            seen_ids = {grant["id"]}
            depth = 0
            while parent_id is not None:
                if depth >= _MAX_DELEGATE_DEPTH or parent_id in seen_ids:
                    return None
                seen_ids.add(parent_id)
                parent_entry = self.by_id.get(parent_id)
                if parent_entry is None:
                    return None
                parent_grant, parent_state = parent_entry
                if parent_state != "Standing":
                    return None
                _, p_end, p_is_delegate, p_is_proposal = _parse_kind(parent_grant["kind"])
                if p_is_proposal:
                    return None
                if not self.reach_covers_old(parent_grant.get("reach")):
                    return None
                if _is_owner_grant(parent_grant):
                    break

                eff_end = _min_end(eff_end, p_end)
                for line_id, p_limit in (parent_grant.get("line_maxima") or {}).items():
                    line_key = str(line_id)
                    limit_int = int(p_limit)
                    if line_key in eff_maxima:
                        eff_maxima[line_key] = min(eff_maxima[line_key], limit_int)
                    else:
                        eff_maxima[line_key] = limit_int

                p_removed = self.removed_at_old(parent_grant)
                p_role = parent_grant.get("role")
                p_own_powers = set(parent_grant.get("powers") or ())

                if p_role is None:
                    p_exact = p_own_powers - p_removed
                    if eff_role is not None:
                        table = self.role_table()
                        if eff_role not in table:
                            raise GrantTransferError(
                                f"cannot evaluate Delegate role {eff_role!r} of Grant {grant['id']}"
                            )
                        eff_powers = (set(table[eff_role]) | eff_powers) & p_exact
                        eff_role = None
                    else:
                        eff_powers = eff_powers & p_exact
                else:
                    table = self.role_table()
                    if p_role not in table:
                        # A role removed from grant.role_scope grants nothing (not even pack presets).
                        p_exact = p_own_powers - p_removed
                        if eff_role is not None:
                            if eff_role not in table:
                                return None
                            eff_powers = (set(table[eff_role]) | eff_powers) & p_exact
                            eff_role = None
                        else:
                            eff_powers = eff_powers & p_exact
                    else:
                        p_core = (set(table[p_role]) | p_own_powers) - p_removed
                        all_core = self.all_core_powers()

                        def _parent_allows(power: str) -> bool:
                            if power in p_removed:
                                return False
                            if power in p_core:
                                return True
                            # Pack preset power (not a core power in grant.role_scope)
                            # remains allowed unless narrowed away on the parent.
                            return power not in all_core

                        if eff_role is not None:
                            if eff_role not in table:
                                raise GrantTransferError(
                                    f"cannot evaluate Delegate role {eff_role!r} of Grant {grant['id']}"
                                )
                            r_powers = set(table[eff_role])
                            if not p_removed and (p_role == eff_role or r_powers.issubset(p_core)):
                                eff_powers = {p for p in eff_powers if _parent_allows(p)}
                            else:
                                eff_powers = {
                                    p for p in (r_powers | eff_powers) if _parent_allows(p)
                                }
                                eff_role = None
                        else:
                            eff_powers = {p for p in eff_powers if _parent_allows(p)}

                if p_is_delegate:
                    parent_id = parent_grant.get("parent")
                    if not isinstance(parent_id, str) or not parent_id:
                        return None
                    depth += 1
                else:
                    break

        if eff_role is None and not eff_powers:
            return None

        target_kind = _build_kind(family, eff_end)
        sorted_powers = sorted(eff_powers)
        sorted_maxima = dict(sorted(eff_maxima.items()))

        if (
            eff_role is not None
            and not sorted_powers
            and target_kind == "Ordinary"
            and not sorted_maxima
        ):
            verb = "grant.give_role"
            args: dict[str, Any] = {
                "holder": {"kind": "Person", "id": holder_id},
                "role": eff_role,
                "reach": {"At": new},
            }
        else:
            verb = "grant.give"
            args = {
                "holder": {"kind": "Person", "id": holder_id},
                "role": eff_role,
                "powers": sorted_powers,
                "reach": {"At": new},
                "kind": target_kind,
                "line_maxima": sorted_maxima,
                "widens": None,
            }

        once = _stable_once_name(self.owner, self.old, new, grant["id"], verb, args)
        expected_sig = (
            "Person",
            holder_id,
            eff_role,
            tuple(sorted_powers),
            _kind_signature(target_kind),
            tuple(sorted(sorted_maxima.items())),
            (),
        )
        return _TransferPlan(
            old_id=grant["id"],
            holder_id=holder_id,
            verb=verb,
            args=args,
            once=once,
            expected_sig=expected_sig,
        )


def _load_durable_mapping(
    mapping: dict[str, str] | None, mapping_path: str | os.PathLike[str] | None
) -> dict[str, str]:
    loaded: dict[str, str] = {}
    if mapping_path is not None:
        path = Path(mapping_path)
        if path.exists():
            raw = json.loads(path.read_text(encoding="utf-8"))
            if not isinstance(raw, dict):
                raise ValueError(f"durable mapping file {path} must hold a JSON object")
            for k, v in raw.items():
                if isinstance(k, str) and isinstance(v, str) and k and v:
                    loaded[k] = v
    if mapping is not None:
        if not isinstance(mapping, dict):
            raise TypeError("mapping must be a dict[str, str]")
        for k, v in mapping.items():
            if isinstance(k, str) and isinstance(v, str) and k and v:
                loaded[k] = v
    return loaded


def _save_durable_mapping(
    data: dict[str, str],
    mapping: dict[str, str] | None,
    mapping_path: str | os.PathLike[str] | None,
) -> None:
    if mapping is not None:
        mapping.update(data)
    if mapping_path is not None:
        path = Path(mapping_path)
        path.parent.mkdir(parents=True, exist_ok=True)
        existing: dict[str, str] = {}
        if path.exists():
            try:
                raw = json.loads(path.read_text(encoding="utf-8"))
                if isinstance(raw, dict):
                    existing = {str(k): str(v) for k, v in raw.items()}
            except ValueError:
                existing = {}
        existing.update(data)
        fd, tmp = tempfile.mkstemp(prefix=".rehome-grants.", dir=str(path.parent))
        try:
            os.fchmod(fd, 0o600)
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                json.dump(existing, fh, indent=2, sort_keys=True)
                fh.write("\n")
                fh.flush()
                os.fsync(fh.fileno())
            os.replace(tmp, path)
        except Exception:
            try:
                os.unlink(tmp)
            except OSError:
                pass
            raise


def _assign_replayed_group(
    group: list[_TransferPlan],
    final_new: dict[str, dict[str, Any]],
    claimed_new_ids: set[str],
    prior_map: dict[str, str],
    recent_hints: dict[str, str],
    resolved: dict[str, str],
    matcher: Callable[[tuple[Any, ...], tuple[Any, ...]], bool],
) -> None:
    sig = group[0].expected_sig
    pool = [
        gid
        for gid in sorted(final_new.keys())
        if gid not in claimed_new_ids and matcher(_standing_signature(final_new[gid]), sig)
    ]
    remaining: list[_TransferPlan] = []
    for plan in group:
        hint = prior_map.get(plan.old_id) or recent_hints.get(plan.old_id)
        if hint and hint != plan.old_id and hint in pool:
            pool.remove(hint)
            claimed_new_ids.add(hint)
            resolved[plan.old_id] = hint
        else:
            remaining.append(plan)
    if len(pool) < len(remaining):
        raise GrantTransferError(
            f"replayed {len(remaining)} Grants with signature {sig!r} but only "
            f"{len(pool)} unclaimed standing Grants exist at destination"
        )
    for plan, new_id in zip(remaining, pool):
        if new_id == plan.old_id:
            raise GrantTransferError(
                f"target Grant id unexpectedly equals source id {plan.old_id}"
            )
        claimed_new_ids.add(new_id)
        resolved[plan.old_id] = new_id


def copy_grants(
    call: Callable[..., Any],
    owner: str,
    holders: Iterable[str],
    old: dict[str, Any],
    new: dict[str, Any],
    *,
    mapping: dict[str, str] | None = None,
    mapping_path: str | os.PathLike[str] | None = None,
) -> dict[str, str]:
    """Copy standing `At(old)` Grants of `holders` to `At(new)` via `call`.

    Returns `{old_grant_id: new_grant_id}` for every live source Grant copied.
    """
    if not callable(call):
        raise TypeError("call must be callable")
    owner_id = _validate_person_id(owner, "owner")
    holder_set = _validate_holders(holders)
    old_place = _validate_place(old, "old")
    new_place = _validate_place(new, "new")
    if old_place == new_place:
        raise ValueError("old and new places must differ")

    old_json = _canonical_json(old_place)
    new_json = _canonical_json(new_place)
    prior_map = _load_durable_mapping(mapping, mapping_path)
    if not holder_set:
        return {}

    current_entries = _parse_shown_grants(call(owner_id, "grant.show", None, None))
    ctx = _VaultContext(call, owner_id, old_place, current_entries)

    sources = sorted(
        (
            grant
            for grant, state in current_entries
            if state == "Standing"
            and isinstance(grant.get("holder"), dict)
            and grant["holder"].get("kind") == "Person"
            and grant["holder"].get("id") in holder_set
            and _reach_is_at(grant.get("reach"), old_place)
        ),
        key=lambda g: g["id"],
    )
    if not sources:
        return {}

    plans: list[_TransferPlan] = []
    for grant in sources:
        plan = ctx.plan_for(grant, new_place)
        if plan is not None:
            plans.append(plan)
    if not plans:
        return {}

    resolved: dict[str, str] = {}
    claimed_new_ids: set[str] = set()
    replayed: list[_TransferPlan] = []

    for plan in plans:
        standing_new = _standing_at_place(current_entries, new_place)
        prior_id = prior_map.get(plan.old_id)
        if (
            prior_id
            and prior_id != plan.old_id
            and prior_id not in claimed_new_ids
            and prior_id in standing_new
            and _signature_matches(
                _standing_signature(standing_new[prior_id]), plan.expected_sig, ctx
            )
        ):
            resolved[plan.old_id] = prior_id
            claimed_new_ids.add(prior_id)
            _remember_mapping(owner_id, old_json, new_json, plan.old_id, prior_id)
            _save_durable_mapping({plan.old_id: prior_id}, mapping, mapping_path)
            continue

        before_ids = set(standing_new.keys())
        call(owner_id, plan.verb, new_place, plan.args, once=plan.once)
        current_entries = _parse_shown_grants(call(owner_id, "grant.show", None, None))
        after_new = _standing_at_place(current_entries, new_place)
        delta_ids = sorted(set(after_new.keys()) - before_ids)

        if delta_ids:
            matched = [
                gid
                for gid in delta_ids
                if gid != plan.old_id
                and gid not in claimed_new_ids
                and _signature_matches(
                    _standing_signature(after_new[gid]), plan.expected_sig, ctx
                )
            ]
            if len(matched) != 1:
                raise GrantTransferError(
                    f"source Grant {plan.old_id} produced {len(matched)} matching standing "
                    f"Grants at destination (delta={delta_ids!r})"
                )
            new_id = matched[0]
            resolved[plan.old_id] = new_id
            claimed_new_ids.add(new_id)
            _remember_mapping(owner_id, old_json, new_json, plan.old_id, new_id)
            _save_durable_mapping({plan.old_id: new_id}, mapping, mapping_path)
        else:
            replayed.append(plan)

    if replayed:
        final_new = _standing_at_place(current_entries, new_place)
        recent_hints = {
            plan.old_id: _RECENT_MAPPINGS[(owner_id, old_json, new_json, plan.old_id)]
            for plan in replayed
            if (owner_id, old_json, new_json, plan.old_id) in _RECENT_MAPPINGS
        }
        by_sig: dict[tuple[Any, ...], list[_TransferPlan]] = {}
        for plan in replayed:
            by_sig.setdefault(plan.expected_sig, []).append(plan)

        # Resolve exact-signature groups before any Ordinary-with-vault-default group,
        # so an Ordinary group can never steal a specific OrdinaryEnding Grant.
        exact_groups = [
            group for sig, group in by_sig.items() if sig[4] != ("Ordinary", None)
        ]
        ordinary_groups = [
            group for sig, group in by_sig.items() if sig[4] == ("Ordinary", None)
        ]
        for group in exact_groups:
            _assign_replayed_group(
                group,
                final_new,
                claimed_new_ids,
                prior_map,
                recent_hints,
                resolved,
                lambda a, e: a == e,
            )
        for group in ordinary_groups:
            _assign_replayed_group(
                group,
                final_new,
                claimed_new_ids,
                prior_map,
                recent_hints,
                resolved,
                lambda a, e: _signature_matches(a, e, ctx),
            )

        for old_id, new_id in resolved.items():
            _remember_mapping(owner_id, old_json, new_json, old_id, new_id)
        _save_durable_mapping(resolved, mapping, mapping_path)

    # Final verification against actual standing Grants at both old and new places.
    standing_old = _standing_at_place(current_entries, old_place)
    standing_new = _standing_at_place(current_entries, new_place)
    if len(resolved) != len(plans) or len(set(resolved.values())) != len(resolved):
        raise GrantTransferError("grant transfer mapping is not a 1-to-1 bijection")
    for plan in plans:
        new_id = resolved.get(plan.old_id)
        if not new_id or new_id == plan.old_id:
            raise GrantTransferError(f"missing fresh target Grant for {plan.old_id}")
        if plan.old_id not in standing_old:
            raise GrantTransferError(
                f"source Grant {plan.old_id} is no longer standing at old place"
            )
        target = standing_new.get(new_id)
        if target is None or not _signature_matches(
            _standing_signature(target), plan.expected_sig, ctx
        ):
            raise GrantTransferError(
                f"actual standing Grant {new_id} at destination does not match "
                f"expected terms for {plan.old_id}"
            )

    return resolved


def make_door_caller(
    program: str | os.PathLike[str],
    owner: str,
    owner_door: str | os.PathLike[str],
    seat_door: str | os.PathLike[str] | None = None,
    key_folders: dict[str, str | os.PathLike[str]] | None = None,
    *,
    timeout: float = 60.0,
) -> Callable[..., Any]:
    """Create a door-backed `call(who, verb, place, args, *, once=None)` adapter.

    Submits strictly as Person `who`:
    - `who == owner` uses `owner_door` (or `key_folders[owner]` on `seat_door` if
      `owner_door` is omitted).
    - Any other Person `who` MUST appear in `key_folders` and runs with
      `--as <key_folder>` on `seat_door`, never borrowing `owner_door`.
    Returns the decoded `output` of a `done` answer; raises `CallHeldError` on
    `held` and `CallRefusedError` on refusal or process failure.
    """
    prog = str(program)
    owner_id = _validate_person_id(owner, "owner")
    owner_sock = str(owner_door) if owner_door is not None else None
    seat_sock = str(seat_door) if seat_door is not None else None
    keys = {k: str(v) for k, v in (key_folders or {}).items()}

    def call(
        who: str,
        verb: str,
        place: dict[str, Any] | None,
        args: Any,
        *,
        once: str | None = None,
    ) -> Any:
        actor = _validate_person_id(who, "who")
        cmd = [prog]
        env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin")}
        if actor == owner_id and owner_sock is not None:
            env["ONEIRON_DOOR"] = owner_sock
        elif actor in keys:
            if not seat_sock:
                raise ValueError(f"seat_door required to submit as person {actor}")
            env["ONEIRON_DOOR"] = seat_sock
            cmd.extend(["--as", keys[actor]])
        else:
            raise KeyError(
                f"no key folder for person {actor}; refusing to borrow Owner identity"
            )

        cmd.extend(["call", verb, "--args-stdin"])
        if place is not None:
            cmd.extend(["--place", _canonical_json(_validate_place(place, "place"))])
        if once is not None:
            if not isinstance(once, str) or not once:
                raise ValueError("once must be a non-empty string when provided")
            cmd.extend(["--call", once])

        proc = subprocess.run(
            cmd,
            input=json.dumps(args, separators=(",", ":"), ensure_ascii=False),
            capture_output=True,
            text=True,
            env=env,
            timeout=timeout,
            check=False,
        )
        raw_out = proc.stdout.strip()
        parsed: Any = None
        if raw_out:
            try:
                parsed = json.loads(raw_out)
            except ValueError:
                parsed = None

        if isinstance(parsed, dict):
            answer = parsed.get("answer")
            if answer == "done" and proc.returncode == 0:
                return parsed.get("output")
            if answer == "held":
                raise CallHeldError(
                    verb,
                    actor,
                    once,
                    parsed.get("held"),
                    parsed.get("receipt"),
                    parsed,
                )
        raise CallRefusedError(verb, actor, once, proc.returncode, proc.stdout, proc.stderr)

    return call
