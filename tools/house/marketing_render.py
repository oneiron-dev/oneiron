"""Plan a packed render and check its authenticated terminal record."""

import hashlib
import json
import math
import re
from collections.abc import Mapping


def _mapping(value):
    if not isinstance(value, Mapping):
        raise ValueError("expected a mapping")
    return value


def _text(value):
    if not isinstance(value, str) or not value.strip():
        raise ValueError("expected non-blank text")
    return value


def _integer(value, minimum=0):
    if type(value) is not int or value < minimum:
        raise ValueError(f"expected an integer >= {minimum}")
    return value


def _finite(value):
    if type(value) is int or (type(value) is float and math.isfinite(value)):
        return value
    raise ValueError("expected a finite number")


def _key(order, spec, pack):
    if not order or isinstance(order, bool):
        raise ValueError("missing order identity")
    if isinstance(order, str):
        _text(order)
    inputs = [order, spec, pack]
    try:
        wire = json.dumps(
            inputs, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False
        )
        # Don't silently turn e.g. integer object keys into string identities.
        if json.loads(wire) != inputs:
            raise ValueError("expected JSON values")
    except (TypeError, OverflowError, RecursionError) as exc:
        raise ValueError("invalid render identity") from exc
    return hashlib.sha256(wire.encode("utf-8")).hexdigest()


def _frame_list(value):
    if not isinstance(value, list) or not value:
        raise ValueError("expected a non-empty frame list")
    for frame in value:
        _integer(frame)
    return value


def _frames(request, start, end):
    if request is None:
        return range(start, end + 1)
    if isinstance(request, list):
        return _frame_list(request)
    if not isinstance(request, str):
        return [_integer(request)]

    match = re.fullmatch(r"([0-9]+)(?:-([0-9]+)(?:/([0-9]+))?)?", request)
    if not match:
        raise ValueError("invalid frame expression")
    first, last, step = match.groups()
    return range(int(first), int(last or first) + 1, int(step or 1))


def _deadline(quota, minutes, frames, frame_bytes):
    fields = (
        "min", "max", "used", "daily", "pending", "slots",
        "frames", "bytes", "free", "floor", "grace",
    )
    q = {field: _finite(quota.get(field)) for field in fields}
    try:
        count = len(frames)
        total = _finite(q["used"] + minutes)
        deadline = _finite(minutes + q["grace"])
    except OverflowError as exc:
        raise ValueError("unrepresentable frame count or duration") from exc

    if not q["min"] <= minutes <= q["max"] or total > q["daily"]:
        raise ValueError("render exceeds time quota")
    if q["pending"] >= q["slots"]:
        raise ValueError("no pending slot available")
    if not 0 < count <= q["frames"] or count * frame_bytes > q["bytes"]:
        raise ValueError("invalid frame count or byte budget")
    if q["free"] < q["floor"]:
        raise ValueError("insufficient free space")
    if q["grace"] < 0:
        raise ValueError("negative grace")
    return deadline


def plan(order, spec, pack, quota):
    """Bind the original request to its key; expand ranges only after quota checks."""
    minutes = _finite(_mapping(spec).get("est_minutes"))
    _text(_mapping(pack).get("scene"))
    if pack.get("complete") is not True or pack.get("missing") != []:
        raise ValueError("incomplete pack")
    start = _integer(pack.get("start"))
    end = _integer(pack.get("end"), start)
    frame_bytes = _integer(pack.get("frame_bytes"), 1)
    frames = _frames(spec.get("frames"), start, end)
    deadline = _deadline(_mapping(quota), minutes, frames, frame_bytes)
    return {
        "key": _key(order, spec, pack),
        "frames": list(frames),
        "minutes": minutes,
        "deadline": deadline,
    }


def _reference(entry):
    _integer(_mapping(entry).get("bytes"), 1)
    return _text(entry.get("ref"))


def returned(plan_result, outcome):
    """Expose files only for a matching, complete GPU render, in request order."""
    key = _text(_mapping(plan_result).get("key"))
    if not re.fullmatch(r"[0-9a-f]{64}", key) or _mapping(outcome).get("key") != key:
        raise ValueError("invalid or mismatched render key")
    frames = _frame_list(plan_result.get("frames"))
    end = outcome.get("end")
    if end in ("unknown", "failed"):
        return {"end": end, "files": []}
    if end != "done" or outcome.get("gpu") is not True or outcome.get("ended") is not True:
        raise ValueError("expected a completed GPU render")

    files = _mapping(outcome.get("files"))
    names = [str(frame) for frame in frames]
    if set(files) != set(names):
        raise ValueError("files do not match the requested frames")
    return {"end": end, "files": [_reference(files[name]) for name in names]}
