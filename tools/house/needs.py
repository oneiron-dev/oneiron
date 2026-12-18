"""Count the house needs from reviewed claims and fresh evidence."""

import os
import re
import subprocess
import tempfile
from collections import Counter
from pathlib import Path
from typing import NamedTuple


HOUSE = Path(__file__).resolve().parent
ROOT = HOUSE.parent.parent
SLUGS = "tiers chats decisions design jobs referee memory index money wakes publish views models"
NEEDS = [(f"{n:02}", slug) for n, slug in enumerate(SLUGS.split(), 1)]
BAD_EVIDENCE = re.compile(
    rb"\b(?:unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only|skip(?:ped)?|red)\b",
    re.IGNORECASE,
)


class Check(NamedTuple):
    script: str
    prefix: str | None
    verdict: str


def parse_check(script, tail):
    if re.fullmatch(r"tools/house/[a-z0-9_-]+\.sh", script):
        if not tail:
            return Check(script, None, "green")
        if len(tail) == 1 and re.fullmatch(r"OUTSIDE \s*\S.*", tail[0]):
            return Check(script, None, tail[0])
    elif re.fullmatch(r"tools/m[23]/[a-z0-9_-]+\.sh", script):
        prefix, gap = tail
        if prefix.strip() and "OUTSIDE" not in prefix.upper() and re.fullmatch(r"LACKS \s*\S.*", gap):
            return Check(script, prefix, gap)
    raise ValueError("invalid check")


def read_checks():
    path = HOUSE / "needs.tsv"
    if not path.is_file() or path.is_symlink():
        raise ValueError("missing local list")
    lines = path.read_text(encoding="utf-8").splitlines()
    seen = set()
    checks = []
    for expected, line in zip(NEEDS, lines, strict=True):
        number, slug, script, *tail = line.split("\t")
        if (number, slug) != expected or script in seen or "\0" in line:
            raise ValueError("invalid list")
        seen.add(script)
        checks.append(parse_check(script, tail))
    return checks


def run(script, program):
    with tempfile.TemporaryDirectory(dir="/tmp") as home:
        env = {
            "HOME": home,
            "TMPDIR": home,
            "PATH": "/usr/bin:/bin",
            "LC_ALL": "C.UTF-8",
            "LANG": "C.UTF-8",
            "M1_PROGRAM": program,
            "M1_CONFIG": "/dev/null",
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_ALLOW_PROTOCOL": "file",
        }
        return subprocess.run(
            ["bash", script], cwd=ROOT, env=env, stdin=subprocess.DEVNULL, capture_output=True
        )


def failure(check, label, program):
    script = ROOT / check.script
    try:
        if not script.is_file():
            return "missing script"
        if script.resolve() != script:
            return "nonlocal script"
        result = run(check.script, program)
    except OSError:
        return "could not run check"
    if result.returncode:
        return f"exit {result.returncode}"
    for stream in (result.stdout, result.stderr):
        if BAD_EVIDENCE.search(stream):
            return "failure or unrun marker"
        if check.prefix is None and b"TALK-N10" in stream.upper():
            return "held-ask gap"
    if not result.stdout:
        return "empty stdout"
    # Remove just one line ending: a trailing blank line is not evidence.
    last = result.stdout.removesuffix(b"\n").rpartition(b"\n")[2]
    if check.prefix is None:
        if last != f"house {label} green".encode():
            return "wrong final line"
    elif not last.startswith(check.prefix.encode()):
        return "wrong final prefix"
    return None


def report(verdicts, failed):
    counts = Counter()
    for (number, slug), verdict in zip(NEEDS, verdicts, strict=True):
        print(number, slug, verdict)
        counts[verdict.partition(" ")[0]] += 1
    print(f"house: {counts['green']} green / {counts['LACKS']} LACKS / {counts['OUTSIDE']} OUTSIDE")
    return 2 if failed else int(counts["LACKS"] > 0)


def main():
    try:
        checks = read_checks()
    except (OSError, ValueError):
        return report(["LACKS invalid list"] * len(NEEDS), failed=True)
    program = os.environ.get("M1_PROGRAM", "")
    if not (os.path.isabs(program) and os.path.isfile(program) and os.access(program, os.X_OK)):
        return report(["LACKS M1_PROGRAM must be an absolute executable file"] * len(NEEDS), failed=True)

    # Publish only a complete count. A child can invalidate a claim, never upgrade it.
    verdicts = []
    failed = False
    for (number, slug), check in zip(NEEDS, checks):
        reason = failure(check, f"{number} {slug}", program)
        if reason:
            failed = True
            gap = check.verdict if check.prefix else "LACKS"
            verdicts.append(f"{gap} ({check.script}: {reason})")
        else:
            verdicts.append(check.verdict)
    return report(verdicts, failed)


if __name__ == "__main__":
    raise SystemExit(main())
