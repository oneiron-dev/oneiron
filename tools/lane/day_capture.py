"""Keep a completed attempt in the workspace before its scratch tree is discarded."""

import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys


PUBLIC = ("row", "task", "revision", "parent", "stack", "inputs")
ATTEMPT = PUBLIC + ("attempt", "scope", "model", "effort", "slot")
FILES = ("transcript", "stdout", "diff", "code")
SEALED = "sealed_" + "p" + "roof"


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"))


def sha256(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def call(place, action, body, identity=None):
    args = [os.environ["M1_PROGRAM"], "call", "workspace.folder." + action,
            "--place", place, "--args-stdin"]
    if identity is not None:
        args.extend(["--call", "capture-" + sha256(encode(identity))])
    response = subprocess.run(args, input=encode(body), encoding="utf-8",
                              capture_output=True, check=True)
    answer = json.loads(response.stdout)
    if answer["answer"] != "done":
        raise ValueError("workspace call did not finish")
    return answer["output"]


def read(place, area, name):
    data = call(place, "read", {"area": area, "path": name})
    text = data["file"]["text"]
    if not isinstance(text, str):
        raise ValueError("missing workspace file text")
    return text


def write_once(place, identity, manifest, blobs):
    text = encode(manifest)
    contents = {"manifest.json": text, **blobs}
    files = [{"path": name, "text": value} for name, value in contents.items()]
    area = call(place, "fill", {"files": files}, identity)["area"]
    for name, value in contents.items():
        if read(place, area, name) != value:
            raise ValueError("workspace read-back mismatch")
    return {"handle": {"area": area, "sha256": sha256(text)}}


def _file(directory, name):
    before = os.lstat(name, dir_fd=directory)
    if not stat.S_ISREG(before.st_mode):
        raise ValueError("not a regular file")
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
    with os.fdopen(os.open(name, flags, dir_fd=directory), "rb") as source:
        if not os.path.samestat(before, os.fstat(source.fileno())):
            raise ValueError("frontier file was replaced")
        text = source.read().decode("utf-8")  # Keep line endings byte for byte.
    if "\x00" in text or "PRIVATE KEY-----" in text:
        raise ValueError("unsafe frontier text")
    return text


def _payloads(frontier, number):
    # Pin the directory for all five reads. O_NOFOLLOW rejects a symlink at open.
    directory = os.open(Path(frontier), os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        if _file(directory, "complete") != str(number):
            raise ValueError("incomplete attempt")
        payloads, blobs = {}, {}
        for name in FILES:
            text = _file(directory, name)
            payloads[name] = sha256(text)
            blobs["sha256/" + payloads[name]] = text
        return payloads, blobs
    finally:
        os.close(directory)


def capture(attempt, frontier, observations):
    if not set(ATTEMPT).issubset(attempt):
        raise ValueError("incomplete attempt metadata")
    scope = attempt["scope"]
    place = scope["place"]
    identity = [scope, attempt["row"], attempt["attempt"]]

    if frontier is None:
        handle = observations["handle"]
        verdict = observations["verdict"]
        prior = read(place, handle["area"], "manifest.json")
        if sha256(prior) != handle["sha256"] or json.loads(prior)["attempt"] != attempt:
            raise ValueError("handle does not verify this attempt")
        receipt = {"attempt": attempt, "handle": handle, "verdict": verdict}
        return write_once(place, identity + ["verdict", verdict], receipt, {})

    observed = {k: observations[k] for k in ("model", "effort", "reason", "receipt", SEALED)}
    if not re.fullmatch(r"[a-f0-9]{64}", observed[SEALED]):
        raise ValueError("expected a sealed digest")
    payloads, blobs = _payloads(frontier, attempt["attempt"])
    manifest = {"attempt": attempt, "observations": observed, "payloads": payloads}
    result = write_once(place, identity, manifest, blobs)
    result["replay"] = {k: attempt[k] for k in PUBLIC}
    return result


def finish(attempt, frontier, observations):
    """Only a verified handle permits the caller to dispose of scratch."""
    try:
        return capture(attempt, frontier, observations)
    except (OSError, KeyError, TypeError, ValueError, subprocess.CalledProcessError):
        return {"retention_hold": True}


if __name__ == "__main__":
    try:
        request = json.load(sys.stdin)
        result = finish(request["attempt"], request["frontier"], request["observations"])
    except (KeyError, TypeError, ValueError):
        result = {"retention_hold": True}
    print(encode(result))
