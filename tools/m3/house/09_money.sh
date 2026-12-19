#!/usr/bin/env bash
# Money, secrets and access. The build host denies network access; both hosts are local.
umask 077
exec /usr/bin/env -i PATH=/usr/bin:/bin LC_ALL=C.UTF-8 LANG=C.UTF-8 M1_CONFIG=/dev/null \
    GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_ALLOW_PROTOCOL=file \
    M1_PROGRAM="${M1_PROGRAM-}" /usr/bin/python3 -I - "$@" <<'PY'
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROW = "m3-house-09-money-and-access"
PROBE = "m3-carrier-seat-reads-what-is-due"
PROGRAM = Path(os.environ["M1_PROGRAM"])
DUMMY = "house09-local-dummy-value"
TARGETS = [
    ("m3-clock-place-limits-and-stop", "packs/pack-talk/tests/clock_controls.rs",
     "clock_controls"),
    ("m3-clock-stops-and-reaps-the-whole-turn", "hosts/node/tests/clock_turn_guard.rs",
     "clock_turn_guard"),
    ("m3-house-clock-wakes-and-obeys-pause", "hosts/node/tests/house_clock_one.rs",
     "house_clock_one"),
    ("seat-one-account-lease-before-the-harness",
     "hosts/home/tests/seat_one_account_lease_before_the_harness.rs",
     "slot_blocks_second_place_on_same_account other_account_runs_while_first_holds_slot "
     "measured_occupancy_charges_rounded_up_seconds_and_returns_rest end_replay_does_not_charge_again "
     "short_time_cap_refuses_and_keeps_wake_due default_entry_uses_its_account"),
    ("seat-provider-limits-keep-the-owners-word",
     "packs/pack-budget-presets/tests/seat_provider_limits_keep_the_owners_word.rs",
     "policy_round_trip authority_and_room account_time_and_slots"),
    ("seat-one-hold-through-the-paid-effect",
     "core/core-gate/tests/seat_one_hold_through_the_paid_effect.rs",
     "issuer_race_and_commit_fault metered_reopen_chain subscription_start_and_end "
     "measured_hold_survives_all_settlers"),
    ("seat-spend-can-be-added-up", "core/core-gate/tests/seat_spend_can_be_added_up.rs",
     "pages_order_by_time_and_id scoped_totals_match_receipts actual_exposure_slots_and_room "
     "evidence_survives_text_removal"),
]
# Independent coverage debts, even with every target green. Credit is not cash assent.
HOLDS = ["seat-yes-is-for-this-quote", "seat-no-unpriced-way-out",
         "seat-money-survives-a-bad-day", "m3-clock-keeps-the-carriers-key-from-the-resident"]


def fail(reason, owner):
    print("house 09 money LACKS", reason, owner)
    sys.exit(2)


def executable(path):
    return path.is_file() and os.access(path, os.X_OK)


def run(owner, *command):
    try:
        with tempfile.TemporaryDirectory(prefix="h9.", dir="/tmp") as home:
            env = dict(os.environ, HOME=home, TMPDIR=home)
            child = subprocess.run(["/usr/bin/timeout", "-k", "15", "600", *command],
                                   env=env, stdin=subprocess.DEVNULL, capture_output=True,
                                   text=True, errors="replace")
    except OSError:
        fail("unrun", owner)
    if child.returncode in (124, 125, 126, 127, 137):
        fail("unrun", owner)
    if child.returncode:
        fail("wrong join" if owner == ROW else "failed", owner)
    text = child.stdout + "\n" + child.stderr
    if re.search(r"\b(red|skip(?:s|ped|ping)?|unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only)\b",
                 text, re.I):
        fail("failed", owner)
    disclosure = False
    for line in text.splitlines():
        if re.search(r"\b(JOINT|(?i:TALK-N\d+|disclosure))\b", line):
            if owner != PROBE or not re.search(r"\bheld ask\b.*\bTALK-N10\b", line):
                fail("disclosure", owner)
            disclosure = True
    if owner == ROW and DUMMY in text:
        fail("wrong join", ROW)
    return child.stdout.splitlines(), disclosure


def carrier():
    probe = Path("tools/m3/carrier_seat.sh")
    if not probe.is_file():
        fail("missing", PROBE)
    lines, disclosure = run(PROBE, "/bin/bash", probe)
    if not lines or not lines[-1].startswith("carrier seat: green:"):
        fail("wrong end", PROBE)
    for evidence in ("removed: green (", "refused: green ("):
        if not any(line.startswith(evidence) for line in lines[:-1]):
            fail("lost evidence", PROBE)
    return disclosure


def target(owner, source, cases):
    binary = PROGRAM.parent / "house-tests" / source.stem
    if not executable(binary):
        fail("unrun", owner)
    lines, _ = run(owner, binary, "--exact", "--test-threads=1", *cases)
    for name in cases:
        if lines.count(f"test {name} ... ok") != 1:
            fail("lost case", owner)
    # Check the whole run, not just isolated ok lines or a zero exit code.
    count = len(cases)
    starts = [line for line in lines if line.startswith("running ")]
    results = [line for line in lines if line.startswith("test ") and " ... " in line]
    summaries = [line for line in lines if line.startswith("test result:")]
    summary = (rf"test result: ok\. {count} passed; 0 failed; 0 ignored; 0 measured; "
               r"\d+ filtered out; finished in \d+(?:\.\d+)?s")
    if (len(starts) != 1 or not re.fullmatch(rf"running {count} tests?", starts[0])
            or len(results) != count or len(summaries) != 1 or not re.fullmatch(summary, summaries[0])):
        fail("incomplete", owner)


# One local vault: a stopped place and a live peer, with billing and custody
# at the same Gate as the wakes. No provider or purchase is involved.
SCENARIO = r'''
set -uo pipefail
. tools/m3/carrier.sh || exit 1
. tools/m2/seat.sh || exit 1
m1_config
T=$HOME
trap m1_cleanup EXIT
need_a && need_pack notes && need_pack talk && need_b || exit 1
PA=$M1_PROGRAM DOOR_A=$T/a.keys/door PB=$TB/o DOOR_B=$TB/b.keys/door
FA=$T SEAT_A=$T/a.seat SEAT_B=$TB/b.seat
wake() { ONEIRON_DOOR=$SEAT_A ONEIRON_AS=$1 bash tools/m3/company_wake.sh "$2" "$COMPANY" "${@:3}"; }
owner() { ONEIRON_DOOR=$DOOR_A bash tools/m3/company_wake.sh "$1" "$COMPANY" "${@:2}"; }
denied() {
    ONEIRON_DOOR=$SEAT_A "$PA" --as "$CK" call "$1" --place "$COMPANY" "$2" > "$T/answer" && return 1
    [ "$(jget "$T/answer" word)" = "$3" ] && cat "$T/answer"
}
for name in audit peer; do
    mkdir "$T/$name" && move_company_in "$name" "$T/$name" && carrier_make "$name" || exit 1
    wake "$KA" set 1 "review $name" || exit 1
    wake "$CK" read "$ROOM" "$LEAD" | grep -Fxq "due now: the wake the lead set: review $name" || exit 1
done
peer=$COMPANY
attached audit && carrier_said audit || exit 1
[ "$COMPANY" != "$peer" ] && owner pause || exit 1
if wake "$CK" take "$ROOM" "$LEAD" > "$T/blocked"; then exit 1; fi
grep -qx paused "$T/blocked" || exit 1

# The Owner can see the cash line and deposit a dummy. The scoped key can do neither
# billing reads nor disclosure or revocation of the value, even at its own place.
spec='{"payer":"@P@","place":@C@,"issuer":null,"unit":{"class":"Cash","name":"line.usd"}}'
owner_told "$T/open" line.open open-audit "$(fill "$spec" P "$OWNER" C "$COMPANY")" || exit 1
line=$(jget "$T/open" output) || exit 1
args="{\"line\":\"$line\"}"
balance() {
    oa call line.read --place "$COMPANY" "$args" > "$T/read" &&
        [ "$(jget "$T/read" answer)" = done ] && [ "$(jget "$T/read" held)" = 0 ] &&
        [ "$(jget "$T/read" spent)" = 0 ]
}
balance && denied line.read "$args" grant.missing_power || exit 1
put='{"bindings":[],"placement":"BearerHeader","paid":false}'
printf %s "$1" | oa call secret.put "$put" --stdin value > "$T/put" || exit 1
[ "$(jget "$T/put" answer)" = done ] && secret=$(jget "$T/put" secret) || exit 1
denied secret.reveal "{\"secret\":\"$secret\",\"why\":\"audit\",\"basis\":null}" grant.missing_power || exit 1
denied secret.take_back "{\"secret\":\"$secret\"}" grant.missing_power || exit 1
cat "$T/put" "$T/read" || exit 1

attached peer && carrier_said peer || exit 1
wake "$CK" take "$ROOM" "$LEAD" | grep -Fxq 'taken: the wake the lead set: review peer' || exit 1
carrier_remove audit && owner resume || exit 1
denied talk.wake.take "{\"room\":\"$ROOM\",\"lead\":\"$LEAD\",\"page\":64}" people.key_not_bound || exit 1
owner read "$ROOM" "$LEAD" | grep -Fxq 'due now: the wake the lead set: review audit' || exit 1
balance && attached peer && carrier_said peer || exit 1
wake "$CK" read "$ROOM" "$LEAD" | grep -Fxq 'nothing due' || exit 1
echo 'access checked'
'''


def join():
    for path in ("tools/m1/lib.sh", "tools/m2/attach.sh", "tools/m2/seat.sh",
                 "tools/m3/move_company_in.sh", "tools/m3/carrier.sh", "tools/m3/company_wake.sh"):
        if not Path(path).is_file():
            fail("unrun", ROW)
    lines, _ = run(ROW, "/bin/bash", "-c", SCENARIO, "money", DUMMY)
    if not lines or lines[-1] != "access checked":
        fail("wrong join", ROW)


def main():
    if (len(sys.argv) != 1 or not PROGRAM.is_absolute() or PROGRAM.name != "oneiron"
            or not executable(PROGRAM) or not executable(PROGRAM.parent / "host-node")):
        fail("unrun", "M1_PROGRAM")
    disclosed = carrier()
    missing = []
    for owner, path, cases in TARGETS:
        source = Path(path)
        if not source.is_file():
            missing.append(owner)
        else:
            target(owner, source, cases.split())
    if not missing:
        join()
    gaps = ([PROBE + "(TALK-N10)"] if disclosed else []) + missing + HOLDS
    if gaps:
        print("house 09 money LACKS", *gaps)
        sys.exit(1)
    print("house 09 money green")


main()
PY
