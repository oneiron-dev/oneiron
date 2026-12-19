"""Project authenticated Posts records into protected Marketing inputs."""

import hashlib
import json


def _digest(value):
    wire = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False)
    return hashlib.sha256(wire.encode("utf-8")).hexdigest()


def _common(route, kind, record):
    if type(record["route"]) is not type(route) or record["route"] != route:
        raise ValueError("wrong Posts route")
    if not isinstance(record["id"], str) or not record["id"]:
        raise ValueError("invalid source id")
    if type(record["at"]) is not int:
        raise ValueError("invalid clock instant")
    if not isinstance(record["text"], str):
        raise ValueError("invalid Posts text")
    return dict(route=route, kind=kind, id=record["id"], at=record["at"], text=record["text"])


def _proposal(route, record):
    data = _common(route, "proposal", record)
    proposal, sender = record["proposal"], record["sender"]
    state, review = record["state"], record["review"]
    if not (isinstance(proposal, str) and isinstance(sender, str) and isinstance(state, str)):
        raise ValueError("invalid proposal metadata")
    if state not in ("sent", "unconfirmed"):
        return None
    if not isinstance(review, str) or review not in ("clean", "withheld"):
        raise ValueError("proposal review unavailable")
    if review == "withheld":
        data["text"] = None
    data.update(proposal=proposal, sender=sender, state=state, review=review)
    return data


def _owner_words(route, record):
    data = _common(route, "owner-words", record)
    source = record["source"]
    if not isinstance(source, str):
        raise ValueError("invalid Posts source")
    if source != "owner":
        return None
    part, total = record["part"], record["of"]
    if type(part) is not int or type(total) is not int or not 1 <= part <= total:
        raise ValueError("invalid Owner words part")
    # The source resolves reply links. This batch alone cannot rule out historical matches.
    matches = record["matches"]
    if not isinstance(matches, list) or not all(isinstance(match, str) for match in matches):
        raise ValueError("invalid reply matches")
    candidates = sorted(set(matches))
    proposal = candidates[0] if len(candidates) == 1 else None
    data.update(part=part, of=total, candidates=candidates, proposal=proposal)
    return data


def _records(route, proposals, words):
    try:
        for record in proposals:
            data = _proposal(route, record)
            if data is not None:
                yield data
        for record in words:
            data = _owner_words(route, record)
            if data is not None:
                yield data
    except (KeyError, TypeError) as error:
        raise ValueError("malformed Posts record") from error


def _order(item):
    data = item["data"]
    return data["at"], data["kind"], data["id"], data.get("part", 0)


def project(route, proposals, words, filed) -> list:
    """Return only new inputs, rejecting the whole batch on an identity conflict."""
    pending = {}
    for data in _records(route, proposals, words):
        key = _digest([route, data["kind"], data["id"], data.get("part")])
        digest = _digest(data)
        if key in filed:
            previous = filed[key]
        elif key in pending:
            previous = pending[key]["sha256"]
        else:
            pending[key] = {"key": key, "sha256": digest, "data": data}
            continue
        if previous != digest:
            raise ValueError("conflicting Posts data")
    return sorted(pending.values(), key=_order)
