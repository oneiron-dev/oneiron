#!/usr/bin/env bash
# House 05 (jobs): dispatch, one-host CPU order path, target checks, and placement holds.
umask 077
PATH=/usr/bin:/bin
TMPDIR=/tmp
export PATH TMPDIR
exec </dev/null 2>/dev/null

if (( $# != 0 )); then
    printf 'house 05 jobs LACKS unrun M1_PROGRAM\n'
    exit 2
fi

program=${M1_PROGRAM-}
if [[ -z $program || $program != /* || $program == *$'\n'* || ! -f $program || ! -x $program ]]; then
    printf 'house 05 jobs LACKS unrun M1_PROGRAM\n'
    exit 2
fi

exec /usr/bin/env -i \
    PATH=/usr/bin:/bin \
    TMPDIR=/tmp \
    LC_ALL=C.UTF-8 \
    LANG=C.UTF-8 \
    M1_PROGRAM="$program" \
    /usr/bin/python3 -I - <<'PY'
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile

LABEL = "house 05 jobs"
ROW_ID = "m3-house-05-one-job-return"
PROBE_ID = "m3-dispatch-to-seat"
PROBE_REL = "tools/m3/dispatch_to_seat.sh"
PROBE_PREFIX = b"dispatch to seat: green ("
PROBE_EVIDENCE = (
    b"hand-in: green (",
    b"read: green (",
)

SYSTEM_PATH = "/usr/bin:/bin"
CHILD_TIMEOUT_S = 240

# CHECK ALSO entries in printed order (ROW.md / TARGETS.md).
TARGETS = (
    (
        "seat-gpu-at-the-door",
        "hosts/home/tests/seat_gpu_at_the_door.rs",
        (
            "inert_link_and_forms",
            "keyed_seat_round_trip",
        ),
    ),
    (
        "seat-order-binds-the-dispatch",
        "packs/pack-gpu-jobs/tests/seat_order_binds_the_dispatch.rs",
        (
            "dispatch_before_try",
            "redeem_once_across_turns",
            "frozen_after_revision",
            "local_cpu_order",
        ),
    ),
    (
        "seat-scope-journals-before-start",
        "packs/pack-linux-scope/tests/seat_scope_journals_before_start.rs",
        (
            "seven_scope_operations",
            "nothing_before_commit",
            "recover_requested_key",
        ),
    ),
    (
        "seat-one-key-one-device",
        "hosts/node/tests/seat_one_key_one_device.rs",
        (
            "restart_reuses_unit",
            "stop_before_start",
            "lease_before_manager",
            "cpu_without_device",
        ),
    ),
    (
        "seat-unit-dies-at-its-own-bound",
        "hosts/job-unit/tests/seat_unit_dies_at_its_own_bound.rs",
        (
            "pinned_launch_plan",
            "enforce_before_exec",
            "whole_tree_deadline",
            "durable_single_end",
        ),
    ),
    (
        "seat-one-result-and-home-cost",
        "packs/pack-gpu-jobs/tests/seat_one_result_and_home_cost.rs",
        (
            "cost_before_return",
            "one_terminal_result",
            "nonzero_exit_counts",
            "post_replay_one_turn",
        ),
    ),
    (
        "seat-gpu-loop-reaches-the-unit",
        "hosts/home/tests/seat_gpu_loop_reaches_the_unit.rs",
        (
            "local_order_reaches_unit_through_normal_loop_passes",
            "placed_without_attempt_is_not_running_in_reads",
            "measured_end_verified_with_same_attempt_key",
            "race_for_last_allowance_has_one_winner",
            "ample_home_short_person_room_suspends_visibly_without_send",
            "loop_pass_alone_buys_nothing",
        ),
    ),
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
        "seat-difficulty-picks-an-offer",
        "packs/pack-model-routing/tests/seat_difficulty_picks_an_offer.rs",
        (
            "settings_drive_order",
            "explicit_and_auto",
            "planned_and_reported",
        ),
    ),
    (
        "seat-detached-builder-returns-to-its-lead",
        "hosts/home/tests/seat_detached_builder_returns_to_its_lead.rs",
        (
            "selection_record_names_offer_route_effort_account_maximum",
            "later_house_order_change_keeps_dispatched_choice",
            "builder_runs_boxed_after_parent_turn_ends",
            "fresh_session_reads_verified_bounded_result",
            "one_final_job_end_with_one_cost_per_resource",
            "review_wake_summary_lists_only_must_fix",
        ),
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
        "seat-one-account-lease-before-the-harness",
        "hosts/home/tests/seat_one_account_lease_before_the_harness.rs",
        (
            "slot_blocks_second_place_on_same_account",
            "other_account_runs_while_first_holds_slot",
            "measured_occupancy_charges_rounded_up_seconds_and_returns_rest",
            "end_replay_does_not_charge_again",
            "short_time_cap_refuses_and_keeps_wake_due",
            "default_entry_uses_its_account",
        ),
    ),
)

# Coverage debts retained even when every CHECK ALSO target passes.
HOLD = (
    "seat-freeze-before-joining-the-queue",
    "seat-home-first-and-borrow-idle-cards",
    "seat-only-the-paired-box-can-answer",
    "seat-two-hosts-one-return",
    "seat-first-real-mel-result",
    "seat-runpod-finite-public-check",
    "seat-nebius-spot-keeps-its-price-and-disk",
    "seat-rent-only-after-home-and-a-booking",
    "seat-rented-work-home-before-cleanup",
    "seat-cloud-rehearsal-and-live-readback",
)

DISCLOSURE_CI = re.compile(rb"\b(?:TALK-N\d+|disclosure)\b", re.I)
DISCLOSURE_CS = re.compile(rb"\b(?:JOINT|OUTSIDE)\b")
BAD_DIAG_CI = re.compile(
    rb"\b(?:red|skip(?:s|ped|ping)?|unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only)\b",
    re.I,
)
BAD_DIAG_CS = re.compile(rb"\bCARRIER\b")

PROGRAM_RAW = os.environ.get("M1_PROGRAM", "")
PROGRAM = Path(PROGRAM_RAW)
ROOT = Path.cwd()

_active_pgid = None
_active_home = None


def fail(reason: str, owner: str) -> None:
    print(f"{LABEL} LACKS {reason} {owner}")
    raise SystemExit(2)


def rmtree_force(path: Path | None) -> None:
    if path is None or (not path.exists() and not path.is_symlink()):
        return
    if path.is_symlink():
        try:
            path.unlink()
        except OSError:
            pass
        return
    try:
        os.chmod(path, 0o700)
    except OSError:
        pass
    for dirpath, dirnames, filenames in os.walk(path, topdown=True, followlinks=False):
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
        for name in filenames:
            child = os.path.join(dirpath, name)
            if not os.path.islink(child):
                try:
                    os.chmod(child, 0o600)
                except OSError:
                    pass
    shutil.rmtree(path, ignore_errors=True)


def kill_group(pgid: int) -> None:
    try:
        os.killpg(pgid, signal.SIGKILL)
    except OSError:
        pass


def _handle_signal(_signum: int, _frame: object) -> None:
    if _active_pgid is not None:
        kill_group(_active_pgid)
    rmtree_force(_active_home)
    raise SystemExit(2)


def child_env(home: str) -> dict[str, str]:
    return {
        "PATH": SYSTEM_PATH,
        "HOME": home,
        "TMPDIR": home,
        "LANG": "C.UTF-8",
        "LC_ALL": "C.UTF-8",
        "M1_PROGRAM": PROGRAM_RAW,
        "M1_CONFIG": "/dev/null",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_SYSTEM": "/dev/null",
        "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_ALLOW_PROTOCOL": "file",
    }


def check_disclosure(owner: str, out: bytes, err: bytes) -> None:
    for stream in (out, err):
        if DISCLOSURE_CI.search(stream) or DISCLOSURE_CS.search(stream):
            fail("disclosure", owner)


def check_bad_diag(owner: str, out: bytes, err: bytes) -> None:
    for stream in (out, err):
        if BAD_DIAG_CI.search(stream) or BAD_DIAG_CS.search(stream):
            fail("failed", owner)


def run_child(owner: str, cmd: list[str], *, cwd: Path, timeout: int = CHILD_TIMEOUT_S) -> bytes:
    global _active_pgid, _active_home
    home_str = tempfile.mkdtemp(prefix="h05.", dir="/tmp")
    os.chmod(home_str, 0o700)
    home = Path(home_str)
    _active_home = home
    proc = None
    failure = None
    out = b""
    err = b""
    rc = 0
    try:
        try:
            proc = subprocess.Popen(
                cmd,
                cwd=str(cwd),
                env=child_env(home_str),
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                start_new_session=True,
            )
            _active_pgid = proc.pid
        except OSError:
            failure = "unrun"
        else:
            try:
                out, err = proc.communicate(timeout=timeout)
                rc = proc.returncode
            except subprocess.TimeoutExpired:
                failure = "unrun"
            finally:
                kill_group(proc.pid)
                try:
                    proc.wait(timeout=5)
                except Exception:
                    pass
                _active_pgid = None
    finally:
        _active_home = None
        rmtree_force(home)

    if failure is not None:
        fail(failure, owner)
    check_disclosure(owner, out, err)
    if rc in (124, 125, 126, 127):
        fail("unrun", owner)
    check_bad_diag(owner, out, err)
    if rc != 0:
        fail("failed", owner)
    return out


def split_stdout_lines(out: bytes) -> list[bytes]:
    if not out:
        return []
    return [ln.removesuffix(b"\r") for ln in out.removesuffix(b"\n").split(b"\n")]


def check_probe() -> None:
    probe = ROOT / PROBE_REL
    if not probe.is_file():
        fail("missing", PROBE_ID)
    if not os.access(probe, os.R_OK):
        fail("unrun", PROBE_ID)
    out = run_child(PROBE_ID, ["/bin/bash", str(probe)], cwd=ROOT)
    lines = split_stdout_lines(out)
    if not lines or not lines[-1].startswith(PROBE_PREFIX):
        fail("wrong end", PROBE_ID)
    for prefix in PROBE_EVIDENCE:
        if not any(prefix in line for line in lines[:-1]):
            fail("lost evidence", PROBE_ID)


def verify_libtest_output(owner: str, out: bytes, cases: tuple[str, ...]) -> None:
    lines = [ln.removesuffix(b"\r") for ln in out.splitlines()]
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


def check_target(owner: str, source_rel: str, cases: tuple[str, ...]) -> bool:
    source = ROOT / source_rel
    if not source.exists() and not source.is_symlink():
        return False
    if not source.is_file():
        fail("unrun", owner)
    # Derive house-tests/<NAME> from M1_PROGRAM's directory without resolving symlinks.
    binary = PROGRAM.parent / "house-tests" / source.stem
    if not (binary.is_file() and os.access(binary, os.X_OK)):
        fail("unrun", owner)
    out = run_child(owner, [str(binary), "--exact", *cases], cwd=source.parents[1])
    verify_libtest_output(owner, out, cases)
    return True


def main() -> int:
    os.umask(0o077)
    signal.signal(signal.SIGTERM, _handle_signal)
    signal.signal(signal.SIGINT, _handle_signal)

    if (
        not PROGRAM_RAW
        or "\n" in PROGRAM_RAW
        or not PROGRAM.is_absolute()
        or not PROGRAM.is_file()
        or not os.access(PROGRAM, os.X_OK)
    ):
        fail("unrun", "M1_PROGRAM")

    check_probe()

    missing_targets: list[str] = []
    for owner, source_rel, cases in TARGETS:
        if not check_target(owner, source_rel, cases):
            missing_targets.append(owner)

    if not missing_targets:
        lib_sh = ROOT / "tools/m1/lib.sh"
        if not (lib_sh.is_file() and os.access(lib_sh, os.R_OK)):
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
        print(f"{LABEL} LACKS unrun {ROW_ID}")
        raise SystemExit(2)
PY
