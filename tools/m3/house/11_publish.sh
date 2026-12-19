#!/usr/bin/env bash
# House 11 (publishing gates): scan refusal, clean branch, guarded write, and release holds.
export PATH=/usr/bin:/bin
umask 077
exec </dev/null 2>/dev/null

if (( $# )) || [[ ${M1_PROGRAM-} != /* || ${M1_PROGRAM-} == *$'\n'* || ! -f ${M1_PROGRAM-} || ! -x ${M1_PROGRAM-} ]]; then
    printf 'house 11 publish LACKS unrun M1_PROGRAM\n'
    exit 2
fi

ROOT=$(CDPATH= cd -- "$(/usr/bin/dirname -- "${BASH_SOURCE[0]}")/../../.." && pwd -P) || {
    printf 'house 11 publish LACKS unrun m3-house-11-release-gates\n'
    exit 2
}

exec /usr/bin/env -i \
    PATH=/usr/bin:/bin \
    LC_ALL=C.UTF-8 \
    LANG=C.UTF-8 \
    /usr/bin/python3 -I - "$ROOT" "$M1_PROGRAM" <<'PY'
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile

LABEL = "house 11 publish"
ROW_ID = "m3-house-11-release-gates"
PROBE_ID = "inside-landing-scans-before-publish"
PROBE_REL = "tools/m2/inside_landing_scan.sh"
PROBE_PREFIX = b"inside landing scan: green ("
PROBE_EVIDENCE = (
    b"a hit is refused by name and nothing is published",
    b"a clean branch lands with its scan line",
)

# CHECK ALSO entries in printed order (ROW.md / TARGETS.md).
TARGETS = (
    (
        "m3-clock-hands-open-item-to-one-handler",
        "hosts/home/tests/m3_clock_hands_open_item_to_one_handler.rs",
        (
            "clock_hands_two_tickets_to_two_orders_once",
            "three_receiver_receipts_are_scoped",
            "owner_ask_stays_for_relay_read",
            "reopen_preserves_acceptances",
            "pause_then_resume_once",
            "removed_carrier_cannot_handoff",
        ),
    ),
    (
        "m3-carried-outcome-reaches-next-opening",
        "hosts/home/tests/m3_carried_outcome_reaches_next_opening.rs",
        (
            "job_outcome_returns_once_by_named_h7_call",
            "carried_answers_return_once_each_to_entry_lead",
            "relay_answer_is_not_mirrored",
            "owed_returns_delivered_once_after_resume",
            "answer_reappears_until_complete_lead_turn_ends",
        ),
    ),
    (
        "held-write-yes-lands",
        "hosts/node/tests/host.rs",
        (
            "door::caller_key::a_held_write_the_owner_approved_lands_once_when_its_seat_tells_it_again",
        ),
    ),
)

# Coverage debts that apply even when every CHECK ALSO target passes.
HOLD = (
    "seat-publish-needs-the-releases-form",
    "m3-publish-request-binds-its-held-act",
)

CHILD_TIMEOUT_S = 240

DISCLOSURE_CI = re.compile(rb"\b(?:TALK-N\d+|disclosure)\b", re.I)
DISCLOSURE_CS = re.compile(rb"\b(?:JOINT|OUTSIDE)\b")
BAD_DIAG_CI = re.compile(
    rb"\b(?:red|skip(?:s|ped|ping)?|unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only)\b",
    re.I,
)
BAD_DIAG_CS = re.compile(rb"\bCARRIER\b")


def fail(reason: str, owner: str) -> None:
    print(LABEL, "LACKS", reason, owner)
    raise SystemExit(2)


def rmtree_force(path: Path) -> None:
    if not path.exists() and not path.is_symlink():
        return
    for dirpath, dirnames, _filenames in os.walk(path, topdown=True, followlinks=False):
        try:
            os.chmod(dirpath, 0o700)
        except OSError:
            pass
        for name in dirnames:
            child = os.path.join(dirpath, name)
            if not os.path.islink(child):
                try:
                    os.chmod(child, 0o700)
                except OSError:
                    pass
    shutil.rmtree(path, ignore_errors=True)


def kill_group(proc: subprocess.Popen[bytes]) -> None:
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except OSError:
        pass
    try:
        proc.communicate(timeout=5)
    except Exception:
        pass


def child_env(program_raw: str, home: str) -> dict[str, str]:
    return {
        "PATH": "/usr/bin:/bin",
        "HOME": home,
        "TMPDIR": home,
        "LC_ALL": "C.UTF-8",
        "LANG": "C.UTF-8",
        "M1_PROGRAM": program_raw,
        "M1_CONFIG": "/dev/null",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_SYSTEM": "/dev/null",
        "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_ALLOW_PROTOCOL": "file",
    }


def check_streams(owner: str, out: bytes, err: bytes) -> None:
    for stream in (out, err):
        if DISCLOSURE_CI.search(stream) or DISCLOSURE_CS.search(stream):
            fail("disclosure", owner)
    for stream in (out, err):
        if BAD_DIAG_CI.search(stream) or BAD_DIAG_CS.search(stream):
            fail("failed", owner)


def run_child(owner: str, cmd: list[str], cwd: Path, program_raw: str) -> bytes:
    home = Path(tempfile.mkdtemp(prefix="h11.", dir="/tmp"))
    proc = None
    try:
        proc = subprocess.Popen(
            cmd,
            cwd=str(cwd),
            env=child_env(program_raw, str(home)),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        out, err = proc.communicate(timeout=CHILD_TIMEOUT_S)
        rc = proc.returncode
    except (OSError, subprocess.TimeoutExpired):
        if proc is not None:
            kill_group(proc)
        fail("unrun", owner)
    finally:
        if proc is not None and proc.poll() is None:
            kill_group(proc)
        rmtree_force(home)

    check_streams(owner, out, err)
    if rc != 0:
        fail("failed", owner)
    return out


def check_probe(root: Path, program_raw: str) -> None:
    probe = root / PROBE_REL
    if not probe.is_file():
        fail("missing", PROBE_ID)
    if not os.access(probe, os.R_OK):
        fail("unrun", PROBE_ID)
    out = run_child(PROBE_ID, ["/bin/bash", str(probe)], root, program_raw)
    if not out:
        fail("wrong end", PROBE_ID)
    last = out.removesuffix(b"\n").rpartition(b"\n")[2].removesuffix(b"\r")
    if not last.startswith(PROBE_PREFIX):
        fail("wrong end", PROBE_ID)
    for evidence in PROBE_EVIDENCE:
        if evidence not in out:
            fail("lost evidence", PROBE_ID)


def verify_libtest_output(owner: str, out: bytes, cases: tuple[str, ...]) -> None:
    lines = out.splitlines()
    for ln in lines:
        if ln.startswith(b"test result: FAILED.") or (
            ln.startswith(b"test ") and ln.endswith(b" ... FAILED")
        ):
            fail("failed", owner)

    ok_indices = []
    for case in cases:
        ok_line = b"test " + case.encode("ascii") + b" ... ok"
        hits = [i for i, ln in enumerate(lines) if ln == ok_line]
        if not hits:
            fail("lost case", owner)
        if len(hits) != 1:
            fail("incomplete", owner)
        ok_indices.append(hits[0])

    n = len(cases)
    run_indices = [i for i, ln in enumerate(lines) if ln.startswith(b"running ")]
    case_lines = [ln for ln in lines if ln.startswith(b"test ") and b" ... " in ln]
    sum_indices = [i for i, ln in enumerate(lines) if ln.startswith(b"test result:")]
    summary_re = (
        rb"test result: ok\. %d passed; 0 failed; 0 ignored; 0 measured; "
        rb"\d+ filtered out; finished in \d+(?:\.\d+)?s"
    ) % n
    if (
        len(run_indices) != 1
        or not re.fullmatch(rb"running %d tests?" % n, lines[run_indices[0]])
        or len(case_lines) != n
        or len(sum_indices) != 1
        or not re.fullmatch(summary_re, lines[sum_indices[0]])
        or not (run_indices[0] < min(ok_indices) and max(ok_indices) < sum_indices[0])
    ):
        fail("incomplete", owner)


def check_target(
    root: Path, program: Path, program_raw: str, owner: str, source_rel: str, cases: tuple[str, ...]
) -> bool:
    source = root / source_rel
    if not source.exists() and not source.is_symlink():
        return False
    if not source.is_file():
        fail("unrun", owner)
    # Look beside the supplied M1_PROGRAM path without resolving symlinks.
    binary = program.parent / "house-tests" / source.stem
    if not (binary.is_file() and os.access(binary, os.X_OK)):
        fail("unrun", owner)
    out = run_child(owner, [str(binary), "--exact", *cases], source.parents[1], program_raw)
    verify_libtest_output(owner, out, cases)
    return True


def main() -> int:
    if len(sys.argv) != 3:
        fail("unrun", "M1_PROGRAM")
    root = Path(sys.argv[1])
    program_raw = sys.argv[2]
    program = Path(program_raw)
    if not (program.is_absolute() and program.is_file() and os.access(program, os.X_OK)):
        fail("unrun", "M1_PROGRAM")

    check_probe(root, program_raw)

    missing_targets: list[str] = []
    for owner, source_rel, cases in TARGETS:
        if not check_target(root, program, program_raw, owner, source_rel, cases):
            missing_targets.append(owner)

    if not missing_targets and not (root / "tools/m1/lib.sh").is_file():
        fail("unrun", ROW_ID)

    gaps = [*missing_targets, *HOLD]
    if gaps:
        print(LABEL, "LACKS", *gaps)
        return 1
    print(LABEL, "green")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except SystemExit:
        raise
    except Exception:
        print(LABEL, "LACKS unrun", ROW_ID)
        raise SystemExit(2)
PY
