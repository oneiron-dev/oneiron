#!/usr/bin/env bash
# House 12: both status views. Run from candidate root against supplied binaries.
umask 077
if (( $# != 0 )); then
    printf "house 12 views LACKS unrun M1_PROGRAM\n"
    exit 2
fi
program=${M1_PROGRAM-}
if [[ $program != /* || $program == *$'\n'* || ! -f $program || ! -x $program ]]; then
    printf "house 12 views LACKS unrun M1_PROGRAM\n"
    exit 2
fi
exec /usr/bin/env -i \
    PATH=/usr/bin:/bin \
    LC_ALL=C.UTF-8 \
    LANG=C.UTF-8 \
    M1_PROGRAM="$program" \
    M1_CONFIG=/dev/null \
    GIT_CONFIG_NOSYSTEM=1 \
    GIT_CONFIG_SYSTEM=/dev/null \
    GIT_CONFIG_GLOBAL=/dev/null \
    GIT_ALLOW_PROTOCOL=file \
    /usr/bin/python3 -I - <<'PY'
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile

LABEL = "house 12 views"
ROW_ID = "m3-house-12-both-views"
PROBE_ID = "m3-table-views-inside"
PROBE_REL = "tools/m3/views_inside.sh"
PROBE_PREFIX = "views inside: green ("
PROBE_EVIDENCE = ("no-write: green (", "no-lock: green (")
CHILD_TIMEOUT_S = 240

TARGETS = (
    (
        "m3-clock-one-attempt-and-refusals",
        "hosts/node/tests/clock_attempts.rs",
        ("clock_attempts",),
    ),
    (
        "m3-house-clock-wakes-and-obeys-pause",
        "hosts/node/tests/house_clock_one.rs",
        ("house_clock_one",),
    ),
    (
        "seat-lead-receives-once-and-can-see-why",
        "hosts/home/tests/seat_lead_receives_once_and_can_see_why.rs",
        (
            "waiting_reads_show_machine_reason_time_and_reservation",
            "result_readable_by_order_after_reopen",
            "one_counted_wake_and_one_unread_until_intake",
            "keyed_ack_clears_unread_to_zero",
            "pages_newest_first_with_id_tiebreak",
            "other_seat_sees_no_ids_amounts_or_handles",
        ),
    ),
    (
        "seat-spend-can-be-added-up",
        "core/core-gate-tests/tests/seat_spend_can_be_added_up.rs",
        (
            "pages_order_by_time_and_id",
            "scoped_totals_match_receipts",
            "actual_exposure_slots_and_room",
            "evidence_survives_text_removal",
        ),
    ),
)

# Coverage debt for the missing fleet read; remains explicit even if every gate target passes.
HOLD = ("seat-machines-and-jobs-in-one-read",)

DISCLOSURE_CI_RE = re.compile(r"\bTALK-N\d+\b", re.IGNORECASE)
DISCLOSURE_CS_RE = re.compile(r"\b(?:JOINT|OUTSIDE)\b")
BAD_DIAG_RE = re.compile(
    r"\b(?:red|skip(?:s|ped|ping)?|unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only)\b",
    re.IGNORECASE,
)
RUNNING_RE = re.compile(r"running (\d+) tests?")
CASE_LINE_RE = re.compile(r"test .+ \.\.\. .+")
SUMMARY_RE = re.compile(
    r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; "
    r"(\d+) measured; (\d+) filtered out; finished in [0-9]+(?:\.[0-9]+)?s"
)

PROGRAM_RAW = os.environ["M1_PROGRAM"]
PROGRAM = Path(PROGRAM_RAW)
ROOT = Path.cwd()

_active_pgid = None
_active_home = None


def fail(reason, owner):
    print(f"{LABEL} LACKS {reason} {owner}")
    sys.exit(2)


def executable(path):
    return path.is_file() and os.access(path, os.X_OK)


def rmtree_force(path):
    if path is None or not path.exists():
        return
    for walk_root, dirs, _files in os.walk(path):
        try:
            os.chmod(walk_root, 0o700)
        except OSError:
            pass
        for name in dirs:
            try:
                os.chmod(os.path.join(walk_root, name), 0o700)
            except OSError:
                pass
    shutil.rmtree(path, ignore_errors=True)


def _handle_signal(_signum, _frame):
    if _active_pgid is not None:
        try:
            os.killpg(_active_pgid, signal.SIGKILL)
        except OSError:
            pass
    rmtree_force(_active_home)
    sys.exit(2)


def clean_env(home):
    return {
        "PATH": "/usr/bin:/bin",
        "HOME": home,
        "TMPDIR": home,
        "LC_ALL": "C.UTF-8",
        "LANG": "C.UTF-8",
        "M1_PROGRAM": PROGRAM_RAW,
        "M1_CONFIG": "/dev/null",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_SYSTEM": "/dev/null",
        "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_ALLOW_PROTOCOL": "file",
    }


def split_lines(text):
    if not text:
        return []
    return text.removesuffix("\n").split("\n")


def check_streams(owner, out, err):
    for stream in (out, err):
        if DISCLOSURE_CI_RE.search(stream) or DISCLOSURE_CS_RE.search(stream):
            fail("disclosure", owner)
    for stream in (out, err):
        if BAD_DIAG_RE.search(stream):
            fail("failed", owner)


def run_child(owner, command, *, cwd=None, timeout=CHILD_TIMEOUT_S):
    global _active_pgid, _active_home
    home_str = tempfile.mkdtemp(prefix="house12.", dir="/tmp")
    home = Path(home_str)
    _active_home = home
    proc = None
    try:
        try:
            proc = subprocess.Popen(
                command,
                cwd=cwd,
                env=clean_env(home_str),
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                start_new_session=True,
            )
            _active_pgid = proc.pid
        except OSError:
            fail("unrun", owner)

        try:
            raw_out, raw_err = proc.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except OSError:
                pass
            try:
                proc.communicate(timeout=5)
            except Exception:
                pass
            fail("unrun", owner)
        finally:
            if proc is not None and proc.poll() is None:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except OSError:
                    pass
                try:
                    proc.wait(timeout=5)
                except Exception:
                    pass
            _active_pgid = None
        rc = proc.returncode
    finally:
        _active_home = None
        rmtree_force(home)

    if rc in (124, 125, 126, 127):
        fail("unrun", owner)

    out = raw_out.decode("utf-8", errors="replace")
    err = raw_err.decode("utf-8", errors="replace")
    check_streams(owner, out, err)
    if rc != 0:
        fail("failed", owner)
    return split_lines(out)


def check_probe():
    probe = ROOT / PROBE_REL
    if not probe.is_file():
        fail("missing", PROBE_ID)
    if not os.access(probe, os.R_OK):
        fail("unrun", PROBE_ID)
    lines = run_child(PROBE_ID, ["/bin/bash", PROBE_REL], cwd=ROOT)
    if not lines or not lines[-1].startswith(PROBE_PREFIX):
        fail("wrong end", PROBE_ID)
    for prefix in PROBE_EVIDENCE:
        if not any(line.startswith(prefix) for line in lines[:-1]):
            fail("lost evidence", PROBE_ID)


def check_target(owner, source, cases):
    binary = PROGRAM.parent / "house-tests" / source.stem
    if not executable(binary):
        fail("unrun", owner)
    lines = run_child(owner, [str(binary), "--exact", *cases], cwd=source.parents[1])

    if any(
        line.endswith(" ... FAILED") or line.startswith("test result: FAILED.")
        for line in lines
    ):
        fail("failed", owner)

    ok_indices = []
    for case in cases:
        matches = [i for i, line in enumerate(lines) if line == f"test {case} ... ok"]
        if not matches:
            fail("lost case", owner)
        if len(matches) != 1:
            fail("incomplete", owner)
        ok_indices.append(matches[0])

    expected_count = len(cases)
    run_matches = [
        (i, int(m.group(1)))
        for i, line in enumerate(lines)
        if (m := RUNNING_RE.fullmatch(line)) is not None
    ]
    case_indices = [i for i, line in enumerate(lines) if CASE_LINE_RE.fullmatch(line)]
    summary_matches = [
        (i, line) for i, line in enumerate(lines) if line.startswith("test result:")
    ]
    nonempty = [i for i, line in enumerate(lines) if line.strip()]

    if (
        len(run_matches) != 1
        or len(summary_matches) != 1
        or not nonempty
        or summary_matches[0][0] != nonempty[-1]
    ):
        fail("incomplete", owner)

    run_idx, run_count = run_matches[0]
    sum_idx, sum_line = summary_matches[0]
    match = SUMMARY_RE.fullmatch(sum_line)
    if not match:
        fail("incomplete", owner)

    passed, failed, ignored, measured, _filtered = map(int, match.groups())
    if (
        run_count != expected_count
        or passed != expected_count
        or failed != 0
        or ignored != 0
        or measured != 0
        or len(case_indices) != expected_count
        or not (run_idx < min(ok_indices) and max(ok_indices) < sum_idx)
    ):
        fail("incomplete", owner)


def main():
    os.umask(0o077)
    signal.signal(signal.SIGTERM, _handle_signal)
    signal.signal(signal.SIGINT, _handle_signal)

    if not executable(PROGRAM) or not executable(PROGRAM.with_name("host-node")):
        fail("unrun", "M1_PROGRAM")

    check_probe()

    gaps = []
    for owner, source_rel, cases in TARGETS:
        source = ROOT / source_rel
        if not source.is_file():
            gaps.append(owner)
            continue
        check_target(owner, source, cases)

    gaps.extend(HOLD)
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
        print(f"{LABEL} LACKS unrun {ROW_ID}")
        raise SystemExit(2)
PY
