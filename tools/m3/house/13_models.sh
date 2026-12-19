#!/usr/bin/env bash
# Check models by role for house need 13, using only the supplied program.
set -euo pipefail
export PATH=/usr/bin:/bin LC_ALL=C.UTF-8 LANG=C.UTF-8
unset CDPATH BASH_ENV ENV LC_CTYPE LC_MESSAGES LC_NUMERIC LC_TIME LC_COLLATE LC_MONETARY
umask 077

lacks() {
    printf 'house 13 models LACKS %s %s\n' "$1" "$2"
    exit 2
}

program=${M1_PROGRAM-}
[[ $# == 0 && $program == /* && $program != *$'\n'* && -f $program && -x $program ]] || lacks unrun M1_PROGRAM

row=m3-house-13-swap-one-lead
root=$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd) || lacks unrun "$row"

work=$(/usr/bin/mktemp -d /tmp/house13.XXXXXXXX) || lacks unrun "$row"
cleanup() {
    find "$work" -type d -exec chmod u+rwx -- {} + 2>/dev/null || true
    rm -rf -- "$work" 2>/dev/null || true
}
trap cleanup EXIT

cat > "$work/check.py" <<'PY'
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

LABEL = "house 13 models"
ROW_ID = "m3-house-13-swap-one-lead"
PROBE_ID = "m3-resident-carries-over"
PROBE_REL = "tools/m3/resident_carries_over.sh"
PROBE_PREFIX = "resident carries over: green:"
PROBE_EVIDENCE = ("4 harness: green (", "5 other: green (")

TARGETS = (
    (
        "m3-clock-place-limits-and-stop",
        "packs/pack-talk/tests/clock_controls.rs",
        "clock_controls",
        ("clock_controls",),
    ),
    (
        "m3-clock-one-claude-turn-by-kit",
        "hosts/node/tests/clock_kit_turn.rs",
        "clock_kit_turn",
        ("clock_kit_turn",),
    ),
    (
        "m3-clock-stops-and-reaps-the-whole-turn",
        "hosts/node/tests/clock_turn_guard.rs",
        "clock_turn_guard",
        ("clock_turn_guard",),
    ),
    (
        "m3-clock-one-attempt-and-refusals",
        "hosts/node/tests/clock_attempts.rs",
        "clock_attempts",
        ("clock_attempts",),
    ),
    (
        "m3-house-clock-wakes-and-obeys-pause",
        "hosts/node/tests/house_clock_one.rs",
        "house_clock_one",
        ("house_clock_one",),
    ),
    (
        "m3-wake-names-its-model-entry",
        "packs/pack-talk/tests/wake_entry_compat.rs",
        "wake_entry_compat",
        ("wake_entry_compat",),
    ),
    (
        "seat-difficulty-picks-an-offer",
        "packs/pack-model-routing/tests/seat_difficulty_picks_an_offer.rs",
        "seat_difficulty_picks_an_offer",
        ("settings_drive_order", "explicit_and_auto", "planned_and_reported"),
    ),
    (
        "seat-one-account-lease-before-the-harness",
        "hosts/home/tests/seat_one_account_lease_before_the_harness.rs",
        "seat_one_account_lease_before_the_harness",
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

HOLD = ()

DISCLOSURE_RE = re.compile(r"TALK-N10", re.IGNORECASE)
BAD_DIAG_RE = re.compile(
    r"\b(?:red|skip(?:s|ped|ping)?|unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only)\b",
    re.IGNORECASE,
)
SUMMARY_RE = re.compile(
    r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out; finished in [0-9]+(?:\.[0-9]+)?s$"
)
FAILED_SUMMARY_RE = re.compile(r"^test result: FAILED\.", re.MULTILINE)

JOIN_SCRIPT = r"""#!/usr/bin/env bash
set -uo pipefail
umask 077
T="$HOME/vault"
mkdir -p "$T/OLD" "$T/NEW" "$T/isolation"
printf '# Charter\nKeep every ruling dated and verified.\n' > "$T/OLD/CHARTER.md"
printf '# Handover\nNEXT: verify model swap.\n' > "$T/OLD/HANDOVER.md"

. tools/m1/lib.sh || exit 10
if [ -f tools/m2/seat.sh ]; then
    . tools/m2/seat.sh || exit 10
fi
m1_config
trap 'stop_b; stop_a' EXIT

need_a && need_pack notes && need_pack talk && need_pack model && need_b || exit 10

[ -f tools/m3/carrier.sh ] && [ -f tools/m3/move_resident_in.sh ] && [ -f tools/m3/company_wake.sh ] || exit 9
. tools/m3/carrier.sh || exit 11
. tools/m3/move_resident_in.sh || exit 11

PA=$M1_PROGRAM
DOOR_A=$T/a.keys/door
PB=$TB/o
DOOR_B=$TB/b.keys/door
FA=$T
SEAT_A=$T/a.seat
SEAT_B=$TB/b.seat

INTO="$T/NEW" HARNESS=claude-code move_resident_in P "$T/OLD" || exit 11
carrier_make P || exit 12
move_company_in Q "$T/isolation" || exit 13

PLACE_P=$(sed -n 's/^place=//p' "$FA/lead-P.made" | head -1)
ROOM_P=$(sed -n 's/^room=//p' "$FA/lead-P.made" | head -1)
LEAD_P=$(sed -n 's/^person=//p' "$FA/lead-P.made" | head -1)
KEY_P=$FA/lead-P
CKEY_P=$FA/carrier-P
[ -n "$PLACE_P" ] && [ -n "$ROOM_P" ] && [ -n "$LEAD_P" ] && [ -d "$KEY_P" ] && [ -d "$CKEY_P" ] || exit 14

# Record a dated ruling for P before any model switch.
RULING="2026-12-19: ruling-house-13-preserve"
ruling_json=$(/usr/bin/python3 -I -c 'import json,sys; print(json.dumps({"kind":"decision","title":"dated ruling 2026-12-19","text":sys.argv[1],"tags":[],"about":[],"overrides":{"extraction":None,"level":"writer_only","retention":None,"archive_after_days":None},"source":"Observed","written_from":[],"origin":None}))' "$RULING")
ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KEY_P" "$PA" --as "$KEY_P" call notes.create --place "$PLACE_P" "$ruling_json" > "$T/ruling.out" 2>&1 || exit 15

# A named room-only wake must remain invalid at set.
if ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KEY_P" ONEIRON_PROGRAM="$PA" \
    /bin/bash tools/m3/company_wake.sh set "$PLACE_P" - "room only named" "model-b" > "$T/room_only.out" 2>&1; then
    exit 16
fi

# Set a timed wake naming an entry with shell metacharacters in the reason (no shell parsing).
POISON_FILE="$T/shell-parsed-marker"
REASON="\$(touch $POISON_FILE) ; 'quoted' \$HOME"
ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KEY_P" ONEIRON_PROGRAM="$PA" \
    /bin/bash tools/m3/company_wake.sh set "$PLACE_P" 1 "$REASON" "model-b" > "$T/wake_named.out" 2>&1 || exit 17
[ ! -e "$POISON_FILE" ] || exit 18

# Verify talk.wake.read exposes the winning entry selector and clock controls.
ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$CKEY_P" "$PA" --as "$CKEY_P" call talk.wake.read --place "$PLACE_P" \
    "$(/usr/bin/python3 -I -c 'import json,sys; print(json.dumps({"room":sys.argv[1],"lead":sys.argv[2],"page":64}))' "$ROOM_P" "$LEAD_P")" \
    > "$T/wake_read.json" 2>&1 || exit 19
/usr/bin/python3 -I - "$T/wake_read.json" <<'CHECK' || exit 20
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done":
    sys.exit(1)
out = d.get("output") or {}
clock = out.get("clock") or {}
if not (out.get("entry") or clock.get("entry") or clock.get("selector")):
    sys.exit(1)
CHECK

# Full joined switch (switch model and back, stand-in argv vs selector/opening/start,
# account leases, C5 unlisted/invalid selector defaults, unchanged peer Q) requires the
# house clock and account-lease runtime; never credit an incomplete join.
exit 21
"""


def fail(reason: str, owner_id: str) -> None:
    print(f"{LABEL} LACKS {reason} {owner_id}")
    raise SystemExit(2)


def rmtree_force(path: Path) -> None:
    if not path.exists() and not path.is_symlink():
        return
    if path.is_symlink():
        path.unlink(missing_ok=True)
        return
    try:
        os.chmod(path, 0o700)
    except OSError:
        pass
    for dirpath, dirnames, _filenames in os.walk(path, topdown=True, followlinks=False):
        for name in dirnames:
            sub = os.path.join(dirpath, name)
            if not os.path.islink(sub):
                try:
                    os.chmod(sub, 0o700)
                except OSError:
                    pass
    shutil.rmtree(path, ignore_errors=True)


def run_clean(cmd: list[str], cwd: Path, program: str, work: Path, timeout_s: int):
    home = Path(tempfile.mkdtemp(prefix="home.", dir=work))
    env = {
        "PATH": "/usr/bin:/bin",
        "LC_ALL": "C.UTF-8",
        "LANG": "C.UTF-8",
        "HOME": str(home),
        "TMPDIR": str(home),
        "M1_PROGRAM": program,
        "M1_CONFIG": "/dev/null",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_ALLOW_PROTOCOL": "file",
    }
    proc = None
    try:
        proc = subprocess.Popen(
            cmd,
            cwd=str(cwd),
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        raw_out, raw_err = proc.communicate(timeout=timeout_s)
        return (
            "ok",
            proc.returncode,
            raw_out.decode("utf-8", errors="replace"),
            raw_err.decode("utf-8", errors="replace"),
        )
    except subprocess.TimeoutExpired:
        if proc is not None:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except OSError:
                pass
            try:
                proc.communicate(timeout=5)
            except Exception:
                pass
        return ("timeout", -1, "", "")
    except OSError:
        return ("oserror", -1, "", "")
    finally:
        rmtree_force(home)


def check_probe(root: Path, program: str, work: Path) -> None:
    probe = root / PROBE_REL
    if not probe.is_file():
        fail("missing", PROBE_ID)
    if not os.access(probe, os.R_OK):
        fail("unrun", PROBE_ID)
    status, rc, out, err = run_clean(["/bin/bash", str(probe)], root, program, work, 240)
    if status != "ok":
        fail("unrun", PROBE_ID)
    if rc != 0:
        fail("failed", PROBE_ID)
    if DISCLOSURE_RE.search(out) or DISCLOSURE_RE.search(err):
        fail("disclosure", PROBE_ID)
    if BAD_DIAG_RE.search(out) or BAD_DIAG_RE.search(err):
        fail("failed", PROBE_ID)
    if not out:
        fail("wrong end", PROBE_ID)
    last = out.removesuffix("\n").rpartition("\n")[2]
    if not last.startswith(PROBE_PREFIX):
        fail("wrong end", PROBE_ID)
    for evidence in PROBE_EVIDENCE:
        if evidence not in out:
            fail("lost evidence", PROBE_ID)


def check_target(
    root: Path, program: str, work: Path, target_id: str, target_name: str, cases: tuple[str, ...]
) -> None:
    prog_dir = Path(os.path.dirname(program))
    tests_dir = prog_dir / "house-tests"
    binary = tests_dir / target_name
    if not (
        tests_dir.is_dir()
        and not tests_dir.is_symlink()
        and binary.is_file()
        and os.access(binary, os.X_OK)
    ):
        fail("unrun", target_id)

    for case in cases:
        status, rc, out, err = run_clean(
            [str(binary), "--exact", "--test-threads=1", case], root, program, work, 240
        )
        if status != "ok":
            fail("unrun", target_id)
        if rc != 0:
            fail("failed", target_id)
        if DISCLOSURE_RE.search(out) or DISCLOSURE_RE.search(err):
            fail("disclosure", target_id)
        if BAD_DIAG_RE.search(out) or BAD_DIAG_RE.search(err):
            fail("failed", target_id)

        lines = out.splitlines()
        if FAILED_SUMMARY_RE.search(out) or any(
            ln == f"test {case} ... FAILED" or ln.endswith(" ... FAILED") for ln in lines
        ):
            fail("failed", target_id)

        ok_line = f"test {case} ... ok"
        ok_indices = [i for i, ln in enumerate(lines) if ln == ok_line]
        if not ok_indices:
            fail("lost case", target_id)
        if len(ok_indices) != 1:
            fail("incomplete", target_id)

        nonempty = [(i, ln) for i, ln in enumerate(lines) if ln.strip()]
        if not nonempty:
            fail("incomplete", target_id)
        sum_idx, sum_line = nonempty[-1]
        match = SUMMARY_RE.match(sum_line)
        if not match:
            fail("incomplete", target_id)
        passed, failed, ignored, measured, _filtered = map(int, match.groups())
        if passed != 1 or failed != 0 or ignored != 0 or measured != 0:
            fail("incomplete", target_id)

        run_indices = [i for i, ln in enumerate(lines) if ln == "running 1 test"]
        if len(run_indices) != 1 or not (run_indices[0] < ok_indices[0] < sum_idx):
            fail("incomplete", target_id)
        if any(ln.startswith("test ") and ln.endswith(" ... ignored") for ln in lines):
            fail("incomplete", target_id)


def run_joined(root: Path, program: str, work: Path) -> None:
    if not (root / "tools/m1/lib.sh").is_file():
        fail("unrun", ROW_ID)
    join_sh = work / "join.sh"
    join_sh.write_text(JOIN_SCRIPT, encoding="utf-8")
    os.chmod(join_sh, 0o700)
    status, rc, out, err = run_clean(["/bin/bash", str(join_sh)], root, program, work, 360)
    if status != "ok" or rc == 9:
        fail("unrun", ROW_ID)
    if rc != 0:
        fail("wrong join", ROW_ID)
    if DISCLOSURE_RE.search(out) or DISCLOSURE_RE.search(err):
        fail("disclosure", ROW_ID)
    if BAD_DIAG_RE.search(out) or BAD_DIAG_RE.search(err):
        fail("wrong join", ROW_ID)


def main() -> int:
    if len(sys.argv) != 4:
        fail("unrun", "M1_PROGRAM")
    root = Path(sys.argv[1])
    program = sys.argv[2]
    work = Path(sys.argv[3])

    check_probe(root, program, work)

    gaps: list[str] = []
    for target_id, source_rel, target_name, cases in TARGETS:
        if not (root / source_rel).is_file():
            gaps.append(target_id)
            continue
        check_target(root, program, work, target_id, target_name, cases)

    gaps.extend(HOLD)
    if gaps:
        print(f"{LABEL} LACKS {' '.join(gaps)}")
        return 1

    run_joined(root, program, work)
    print(f"{LABEL} green")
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

rc=0
env -i PATH=/usr/bin:/bin LC_ALL=C.UTF-8 LANG=C.UTF-8 HOME="$work" TMPDIR="$work" \
    /usr/bin/python3 -I "$work/check.py" "$root" "$program" "$work" </dev/null || rc=$?
exit "$rc"
