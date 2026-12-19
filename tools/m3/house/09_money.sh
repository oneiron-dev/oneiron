#!/usr/bin/env bash
# Money, secrets and access. The build host denies network access; both hosts are local.
umask 077
exec /usr/bin/env -i PATH=/usr/bin:/bin LC_ALL=C.UTF-8 LANG=C.UTF-8 M1_CONFIG=/dev/null \
    GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_SYSTEM=/dev/null GIT_CONFIG_GLOBAL=/dev/null \
    GIT_ALLOW_PROTOCOL=file M1_PROGRAM="${M1_PROGRAM-}" /usr/bin/python3 -I - "$@" <<'PY'
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile

ROW = "m3-house-09-money-and-access"
PROBE = "m3-carrier-seat-reads-what-is-due"
RAW_PROGRAM = os.environ.get("M1_PROGRAM", "")
PROGRAM = Path(RAW_PROGRAM)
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
JOIN_GAP_ORDER = (
    "seat-one-account-lease-before-the-harness",
    "seat-one-hold-through-the-paid-effect",
    "seat-spend-can-be-added-up",
)
# Independent coverage debts, even with every target green. Credit is not cash assent.
HOLDS = ["seat-yes-is-for-this-quote", "seat-no-unpriced-way-out",
         "seat-money-survives-a-bad-day", "m3-clock-keeps-the-carriers-key-from-the-resident"]


def fail(reason, owner):
    print("house 09 money LACKS", reason, owner)
    sys.exit(2)


def executable(path):
    return path.is_file() and os.access(path, os.X_OK)


def rmtree_force(path):
    if not os.path.exists(path):
        return
    for root, dirs, files in os.walk(path, topdown=False, followlinks=False):
        for name in files:
            target_path = os.path.join(root, name)
            if not os.path.islink(target_path):
                try:
                    os.chmod(target_path, 0o600)
                except OSError:
                    pass
        for name in dirs:
            target_path = os.path.join(root, name)
            if not os.path.islink(target_path):
                try:
                    os.chmod(target_path, 0o700)
                except OSError:
                    pass
    try:
        os.chmod(path, 0o700)
    except OSError:
        pass
    shutil.rmtree(path, ignore_errors=True)


def run(owner, *command):
    home = None
    proc = None
    try:
        home = tempfile.mkdtemp(prefix="h9.", dir="/tmp")
        os.chmod(home, 0o700)
        env = dict(os.environ, HOME=home, TMPDIR=home)
        proc = subprocess.Popen(
            [str(part) for part in command],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        raw_out, raw_err = proc.communicate(timeout=600)
        returncode = proc.returncode
        stdout = raw_out.decode("utf-8", errors="replace")
        stderr = raw_err.decode("utf-8", errors="replace")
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
        fail("unrun", owner)
    except OSError:
        fail("unrun", owner)
    finally:
        if home is not None:
            rmtree_force(home)
    if returncode in (124, 125, 126, 127, 137, -9):
        fail("unrun", owner)
    if returncode:
        fail("wrong join" if owner == ROW else "failed", owner)
    text = stdout + "\n" + stderr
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
    return stdout.splitlines(), disclosure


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


# One local vault pair: narrow carrier, peer and removed key, place stop with clock
# limits, signed provider limits, cash/credit lines, dummy secret custody, and receipts
# at the same Gate and places as the wakes. For the three joined-scenario surfaces not
# yet exposed as live Gate/host commands on this head (account time & slot contention,
# measured reservation across ticks, scoped receipt totals), inspect the live Gate and
# report each absent surface as an exit-1 gap rather than falsely certifying the join.
SCENARIO = r'''
set -uo pipefail
. tools/m3/carrier.sh || exit 1
. tools/m2/seat.sh || exit 1
m1_config
T=$HOME
trap m1_cleanup EXIT
need_a && need_pack notes && need_pack talk && need_pack budget && need_b || exit 1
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
peer_room=$ROOM
peer_lead=$LEAD
peer_ck=$CK
attached audit && carrier_said audit || exit 1
[ "$COMPANY" != "$peer" ] || exit 1
audit_place=$COMPANY
audit_room=$ROOM
audit_lead=$LEAD
audit_ck=$CK

# Enrol audit in talk.wake.clock, verify initial pause, Owner resume with clock bounds,
# and Owner pause stopping audit without stopping its live peer.
/usr/bin/python3 -I - "$PA" "$DOOR_A" "$SEAT_A" "$OWNER" "$audit_place" "$audit_room" \
    "$audit_lead" "$audit_ck" "$peer" "$peer_room" "$peer_lead" "$peer_ck" "$1" "$T" <<'JOIN_PY' || exit 1
import json
import os
import subprocess
import sys
from pathlib import Path

(pa, door_a, seat_a, owner, audit_place, audit_room, audit_lead, audit_ck,
 peer_place, peer_room, peer_lead, peer_ck, dummy, work) = sys.argv[1:]
audit_p = json.loads(audit_place)
work_dir = Path(work)


def run_call(door, as_key, verb, place, args, call_name=None, stdin_flag=None, stdin_bytes=None):
    cmd = [pa]
    if as_key is not None:
        cmd += ["--as", as_key]
    cmd += ["call", verb, "--place", place]
    if call_name is not None:
        cmd += ["--call", call_name]
    cmd.append(json.dumps(args))
    if stdin_flag is not None:
        cmd += ["--stdin", stdin_flag]
    env = dict(os.environ, ONEIRON_DOOR=door)
    proc = subprocess.run(
        cmd,
        input=stdin_bytes,
        env=env,
        capture_output=True,
        text=True,
    )
    if dummy in proc.stdout or dummy in proc.stderr:
        sys.exit(1)
    data = json.loads(proc.stdout) if proc.stdout.strip() else {}
    return proc.returncode, data, proc.stdout


def owner_done(verb, place, args, call_name=None, stdin_flag=None, stdin_bytes=None):
    rc, data, raw = run_call(door_a, None, verb, place, args, call_name, stdin_flag, stdin_bytes)
    if rc != 0 or data.get("answer") != "done":
        sys.exit(1)
    return data["output"], raw


def expect_denied(door, as_key, verb, place, args, expected_word, call_name=None):
    rc, data, _ = run_call(door, as_key, verb, place, args, call_name)
    if rc == 0 or data.get("data", {}).get("word") != expected_word:
        sys.exit(1)


# 1. Clock controls on audit: newly enrolled place starts paused; Owner resume exposes
#    the configured bounds and stop_revision; cross-place carrier read is refused.
limits_cfg = {"gap_s": 30, "per_hour": 6, "deadline_s": 120}
owner_done(
    "setting.set",
    audit_place,
    {
        "key": "talk.wake.clock",
        "place": "Vault",
        "value": {"Map": {audit_p["world"]: {"Map": {k: {"Int": v} for k, v in limits_cfg.items()}}}},
    },
    call_name="clock-enrol-audit",
)
rc, paused_out, _ = run_call(
    seat_a, audit_ck, "talk.wake.read", audit_place, {"room": audit_room, "lead": audit_lead, "page": 64}
)
if rc != 0 or paused_out.get("answer") != "done" or paused_out["output"].get("line") != "paused":
    sys.exit(1)
if paused_out["output"].get("clock") is not None:
    sys.exit(1)
expect_denied(
    seat_a, audit_ck, "talk.wake.read", peer_place,
    {"room": peer_room, "lead": peer_lead, "page": 64}, "grant.missing_power",
)
resume_note = owner_done(
    "notes.create",
    audit_place,
    {
        "kind": "observation",
        "title": "resumed",
        "text": "the Owner resumed audit",
        "tags": ["wake-pause"],
        "about": [],
        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
        "source": "Observed",
        "written_from": [],
        "origin": None,
    },
    call_name="clock-resume-audit",
)[0]["note"]
rc, resumed_out, _ = run_call(
    seat_a, audit_ck, "talk.wake.read", audit_place, {"room": audit_room, "lead": audit_lead, "page": 64}
)
if rc != 0 or resumed_out.get("answer") != "done":
    sys.exit(1)
clock_info = resumed_out["output"].get("clock")
if (not clock_info or clock_info.get("stop_revision") != resume_note
        or any(clock_info.get(k) != v for k, v in limits_cfg.items())):
    sys.exit(1)

# 2. Cash and AccountTime lines, line.cap, signed Owner provider limits (Cash Authority
#    and shared 1-slot AccountTime Ceiling), and dummy secret custody separation.
cash_line, _ = owner_done(
    "line.open",
    audit_place,
    {"payer": owner, "place": audit_p, "issuer": None, "unit": {"class": "Cash", "name": "line.usd"}},
    call_name="open-audit-cash",
)
credit_line, _ = owner_done(
    "line.open",
    audit_place,
    {"payer": owner, "place": audit_p, "issuer": None, "unit": {"class": "Credit", "name": "seconds"}},
    call_name="open-audit-credit",
)
owner_done(
    "setting.set",
    audit_place,
    {"key": "line.cap", "place": {"Item": cash_line}, "value": {"Int": 100}},
    call_name="cap-audit-cash",
)
expect_denied(
    seat_a, audit_ck, "setting.set", audit_place,
    {"key": "line.cap", "place": {"Item": cash_line}, "value": {"Int": 50}}, "grant.missing_power",
)
for line_id, out_name in ((cash_line, "read_cash"), (credit_line, "read_credit")):
    seen, raw_seen = owner_done("line.read", audit_place, {"line": line_id})
    if seen.get("held") != 0 or seen.get("spent") != 0:
        sys.exit(1)
    (work_dir / out_name).write_text(raw_seen, encoding="utf-8")
    expect_denied(seat_a, audit_ck, "line.read", audit_place, {"line": line_id}, "grant.missing_power")

policy_change = {
    "source": "house09",
    "place": audit_p,
    "revision": 1,
    "replaces": None,
    "words": "Keep cash within authority and share one account slot.",
    "spoken_at": 9,
    "limits": [
        {
            "scope": {
                "line": {"provider": "LocalStandIn", "payer": owner, "class": "Cash", "unit": "line.usd"},
                "place": audit_p,
                "account": None,
                "person": None,
                "tree": None,
                "project": None,
                "purpose": None,
            },
            "aliases": ["lsi"],
            "owner": owner,
            "kind": "Authority",
            "from": 10,
            "until": 5000000000000,
            "zone": "UTC",
            "windows": [],
            "cap": 100,
            "max_price": {"quantum_ms": 1000, "units": 5},
            "slots": None,
            "permission": owner,
        },
        {
            "scope": {
                "line": {"provider": "LocalStandIn", "payer": owner, "class": "Credit", "unit": "seconds"},
                "place": audit_p,
                "account": "acct-shared",
                "person": None,
                "tree": None,
                "project": None,
                "purpose": None,
            },
            "aliases": ["lsi"],
            "owner": owner,
            "kind": "Ceiling",
            "from": 10,
            "until": 5000000000000,
            "zone": "UTC",
            "windows": [{"label": "hour", "from": 10, "until": 5000000000000, "cap": 60}],
            "cap": 60,
            "max_price": None,
            "slots": 1,
            "permission": owner,
        },
    ],
}
entry, _ = owner_done("budget.limits.change", audit_place, policy_change, call_name="limits-house09-1")
replay, _ = owner_done("budget.limits.change", audit_place, policy_change, call_name="limits-house09-1")
if entry != replay or entry.get("change") != policy_change:
    sys.exit(1)
snapshot, raw_limits = owner_done("budget.limits.read", audit_place, None)
if snapshot.get("history") != [entry]:
    sys.exit(1)
(work_dir / "limits_read").write_text(raw_limits, encoding="utf-8")
conflict = dict(policy_change, limits=[dict(policy_change["limits"][0], cap=50)])
expect_denied(
    door_a, None, "budget.limits.change", audit_place, conflict,
    "budget.limits_conflict", call_name="limits-house09-conflict",
)
expect_denied(seat_a, audit_ck, "budget.limits.read", audit_place, None, "grant.missing_power")
expect_denied(seat_a, audit_ck, "budget.limits.change", audit_place, policy_change, "grant.missing_power")

put_out, raw_put = owner_done(
    "secret.put",
    audit_place,
    {"bindings": [], "placement": "BearerHeader", "paid": False},
    call_name="put-dummy-secret",
    stdin_flag="value",
    stdin_bytes=dummy,
)
secret_id = put_out.get("secret")
if not secret_id:
    sys.exit(1)
(work_dir / "put").write_text(raw_put, encoding="utf-8")
expect_denied(
    seat_a, audit_ck, "secret.reveal", audit_place,
    {"secret": secret_id, "why": "audit", "basis": None}, "grant.missing_power",
)
expect_denied(
    seat_a, audit_ck, "secret.take_back", audit_place,
    {"secret": secret_id}, "grant.missing_power",
)

# 3. Verify real receipts recorded on this Gate and carrier denial on vault.receipts.
receipts_ask = {
    "from": 0,
    "to": 9999999999999999,
    "after": None,
    "under": None,
    "order": "newest",
    "size": 64,
    "acts_only": True,
    "actor": None,
    "non_applied": None,
}
rec_page, _ = owner_done("vault.receipts", audit_place, receipts_ask)
rec_verbs = {item.get("verb") for item in rec_page.get("receipts", []) if item.get("end") == "Applied"}
for required_verb in ("line.open", "setting.set", "budget.limits.change", "secret.put"):
    if required_verb not in rec_verbs:
        sys.exit(1)
expect_denied(seat_a, peer_ck, "vault.receipts", peer_place, receipts_ask, "grant.missing_power")

# 4. Inspect the live Gate's verb catalogue (never calling an unbuilt command) to verify
#    whether the three remaining joined-scenario runtime surfaces exist on this head:
#    - account time & slot contention across two places (seat-one-account-lease-before-the-harness)
#    - measured reservation surviving across ticks (seat-one-hold-through-the-paid-effect)
#    - scoped receipt totals per place (seat-spend-can-be-added-up)
verbs_out, _ = owner_done("pack.list_verbs", audit_place, None)
live_verbs = {item.get("name") for item in verbs_out if isinstance(item, dict)}
if "line.open" not in live_verbs or "budget.limits.change" not in live_verbs or "vault.receipts" not in live_verbs:
    sys.exit(1)
# On this head:
# - no live verb/command acquires or contends an account lease slot between two places;
# - core-gate::meter (reserve_metered/call_metered/finish_metered) has no door/verb surface;
# - vault.receipts returns vault-wide ReceiptListed headers without place-scoped spend totals.
(work_dir / "join_gaps").write_text(
    "\n".join([
        "join-gap: seat-one-account-lease-before-the-harness",
        "join-gap: seat-one-hold-through-the-paid-effect",
        "join-gap: seat-spend-can-be-added-up",
    ]) + "\n",
    encoding="utf-8",
)
JOIN_PY

# Pause audit and confirm audit's carrier is blocked while peer's carrier still takes.
owner pause || exit 1
if wake "$CK" take "$ROOM" "$LEAD" > "$T/blocked"; then exit 1; fi
grep -qx paused "$T/blocked" || exit 1
cat "$T/put" "$T/read_cash" "$T/read_credit" "$T/limits_read" || exit 1

attached peer && carrier_said peer || exit 1
wake "$CK" take "$ROOM" "$LEAD" | grep -Fxq 'taken: the wake the lead set: review peer' || exit 1

# Remove audit's carrier key and resume audit: removed key fails people.key_not_bound
# while Owner reads audit's wake and peer's carrier still reads cleanly.
attached audit && carrier_said audit || exit 1
carrier_remove audit && owner resume || exit 1
denied talk.wake.take "{\"room\":\"$ROOM\",\"lead\":\"$LEAD\",\"page\":64}" people.key_not_bound || exit 1
owner read "$ROOM" "$LEAD" | grep -Fxq 'due now: the wake the lead set: review audit' || exit 1
attached peer && carrier_said peer || exit 1
wake "$CK" read "$ROOM" "$LEAD" | grep -Fxq 'nothing due' || exit 1

cat "$T/join_gaps" || exit 1
echo 'join checked'
'''


def join():
    for path in ("tools/m1/lib.sh", "tools/m2/attach.sh", "tools/m2/seat.sh",
                 "tools/m3/move_company_in.sh", "tools/m3/carrier.sh", "tools/m3/company_wake.sh"):
        if not Path(path).is_file():
            fail("unrun", ROW)
    lines, _ = run(ROW, "/bin/bash", "-c", SCENARIO, "money", DUMMY)
    if not lines or lines[-1] != "join checked":
        fail("wrong join", ROW)
    seen_gaps = []
    for line in lines[:-1]:
        if line.startswith("join-gap: "):
            gap_id = line.removeprefix("join-gap: ").strip()
            if gap_id not in JOIN_GAP_ORDER:
                fail("wrong join", ROW)
            if gap_id not in seen_gaps:
                seen_gaps.append(gap_id)
    return [gap_id for gap_id in JOIN_GAP_ORDER if gap_id in seen_gaps]


def main():
    if (len(sys.argv) != 1 or not RAW_PROGRAM or not PROGRAM.is_absolute()
            or PROGRAM.name != "oneiron" or not executable(PROGRAM)
            or not executable(PROGRAM.parent / "host-node")):
        fail("unrun", "M1_PROGRAM")
    disclosed = carrier()
    missing = []
    for owner, path, cases in TARGETS:
        source = Path(path)
        if not source.is_file():
            missing.append(owner)
        else:
            target(owner, source, cases.split())
    join_gaps = join() if not missing else []
    gaps = [PROBE + "(TALK-N10)"] if disclosed else []
    for item in missing + join_gaps + HOLDS:
        if item not in gaps:
            gaps.append(item)
    if gaps:
        print("house 09 money LACKS", *gaps)
        sys.exit(1)
    print("house 09 money green")


try:
    main()
except SystemExit:
    raise
except Exception:
    fail("unrun", ROW)
PY
