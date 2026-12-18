"""Fingerprint one frozen outward edition. A clean scan is not permission to send."""

import hashlib
import json


def _is_json(value):
    if type(value) is dict:
        return all(type(k) is str and _is_json(v) for k, v in value.items())
    if type(value) is list:
        return all(_is_json(item) for item in value)
    return value is None or type(value) in (str, int, float, bool)


def _digest(value):
    try:
        if not _is_json(value):
            raise ValueError("expected JSON values")
        wire = json.dumps(
            value, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False
        )
    except RecursionError as exc:
        raise ValueError("invalid JSON nesting") from exc
    return hashlib.sha256(wire.encode("utf-8")).hexdigest()


def _record(value, fields):
    if type(value) is not dict or value.keys() != fields:
        raise ValueError("unexpected or missing fields")
    for key, item in value.items():
        if key == "version":
            if type(item) is not int or item <= 0:
                raise ValueError("expected a positive version")
        elif type(item) is not str or not item:
            raise ValueError(f"expected a nonempty {key} string")
    return value.copy()


def _check_payload(data, destination):
    # Only strings can match destination fields. Keep all object pairs so a
    # repeated key cannot hide a redirect; don't convert arbitrary digits to ints.
    try:
        payload = json.loads(data, object_pairs_hook=tuple, parse_int=float)
    except (UnicodeDecodeError, json.JSONDecodeError):
        return  # Opaque provider bytes are valid too.
    except RecursionError as exc:
        raise ValueError("invalid payload nesting") from exc
    if not isinstance(payload, tuple):
        return
    for key, value in payload:
        if key == "destination":
            if not isinstance(value, tuple) or len(value) != len(destination):
                raise ValueError("invalid payload destination")
            if dict(value) != destination:
                raise ValueError("payload overrides destination")
        if key in destination and value != destination[key]:
            raise ValueError(f"payload overrides {key}")


def edition(scope, destination, parts, read):
    """Bind the scope and destination to the ordered, versioned bytes read now."""
    scope = _record(scope, {"vault", "place", "request", "issuer"})
    destination = _record(destination, {"kind", "account", "target", "audience"})
    if destination["kind"] not in {"post", "mail", "upload"}:
        raise ValueError("unknown destination kind")
    if type(parts) is not list or not parts:
        raise ValueError("expected a nonempty list of parts")
    entries = [_record(part, {"name", "file", "version"}) for part in parts]
    if entries[0]["name"] != "payload":
        raise ValueError("payload must be first")
    if len({entry["name"] for entry in entries}) != len(entries):
        raise ValueError("duplicate part name")

    for entry in entries:
        try:
            data = read(scope["place"], entry["file"], entry["version"])
        except Exception as exc:
            raise ValueError("could not read part") from exc
        if type(data) is not bytes or not data:
            raise ValueError("expected nonempty bytes")
        if entry["name"] == "payload":
            _check_payload(data, destination)
        entry["length"] = len(data)
        entry["sha256"] = hashlib.sha256(data).hexdigest()
    return _digest([scope, destination, entries])


def checked(scope, destination, parts, read, scan):
    """Require a clean scan of the freshly recomputed manifest."""
    manifest = edition(scope, destination, parts, read)
    if type(scan) is not dict or scan.get("manifest") != manifest:
        raise ValueError("scan does not match this edition")
    if scan.get("verdict") != "clean":
        raise ValueError("expected a clean scan of this edition")
    return {"manifest": manifest, "scan": _digest(scan)}
