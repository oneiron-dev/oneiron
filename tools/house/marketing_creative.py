"""Build a worker's job-folder view and correlate its return on the host."""

import hashlib
import json
import re


def _check_ref(ref):
    if not isinstance(ref, str) or not ref:
        raise ValueError("expected a nonempty reference")


def _check_files(files):
    if not isinstance(files, dict):
        raise ValueError("expected a file map")
    for name, ref in files.items():
        if not isinstance(name, str) or name in ("", ".", ".."):
            raise ValueError("invalid file name")
        if re.search(r"^[A-Za-z]:|[/\\\x00]", name):
            raise ValueError("expected a single file name")
        _check_ref(ref)


def _check_names(names, files, *, unique=True):
    if not isinstance(names, list):
        raise ValueError("expected a list of names")
    for name in names:
        if not isinstance(name, str) or name not in files:
            raise ValueError("name not in file map")
    if unique and len(set(names)) != len(names):
        raise ValueError("duplicate file name")


def _ticket(binding, view):
    if not binding or isinstance(binding, bool):
        raise ValueError("missing acceptance identity")
    payload = [binding, view]
    try:
        wire = json.dumps(
            payload, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False
        )
        # Non-JSON keys or tuples could otherwise alias a different identity.
        if json.loads(wire) != payload:
            raise ValueError("expected a JSON binding")
    except (TypeError, OverflowError, RecursionError) as exc:
        raise ValueError("invalid binding") from exc
    return hashlib.sha256(wire.encode("utf-8")).hexdigest()


def prepare(binding, mode, brief, explicit, discovered, available, rules):
    """Only the view goes to the worker; the ticket correlates a host return."""
    if mode not in ("studio", "blind") or not isinstance(rules, dict):
        raise ValueError("invalid profile or rules")
    _check_ref(rules.get("studio"))
    _check_ref(rules.get("blind"))
    if rules["studio"] == rules["blind"]:
        raise ValueError("studio and blind rules must differ")

    _check_files(available)
    if not isinstance(explicit, list):
        raise ValueError("expected a list of explicit inputs")
    names = [brief, *explicit]
    _check_names(names, available)
    # A restarted blind job must not depend on which addenda still exist.
    if mode == "studio":
        _check_names(discovered, available, unique=False)
        names.extend(sorted(set(discovered).difference(names)))

    view = {
        "profile": mode,
        "rules": rules[mode],
        "inputs": [[name, available[name]] for name in names],
    }
    return {"ticket": _ticket(binding, view), "view": view}


def finish(ticket, receipt, chosen):
    """Return only the operator's selection from a verified completion."""
    if not isinstance(ticket, str) or not re.fullmatch(r"[0-9a-f]{64}", ticket):
        raise ValueError("invalid ticket digest")
    if not isinstance(receipt, dict) or receipt.get("ticket") != ticket:
        raise ValueError("receipt does not match ticket")
    end = receipt.get("end")
    if end in ("failed", "unknown"):
        return {"end": end, "files": {}}
    if end != "done" or receipt.get("verified") is not True:
        raise ValueError("expected verified completion")

    out = receipt.get("out")
    _check_files(out)
    _check_names(chosen, out)
    # Unselected extras (a run log, say) stay behind; the README always goes along.
    if "README.md" not in chosen:
        raise ValueError("selection must include README.md")
    return {"end": end, "files": {name: out[name] for name in chosen}}
