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
    ("seat-spend-can-be-added-up", "core/core-gate-tests/tests/seat_spend_can_be_added_up.rs",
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


# The same local Gate must witness the wakes, the lines and the receipts.
# The packet tests alone cannot establish that the host exposes the meter.
SCENARIO = r'''
set -uo pipefail
. tools/m3/carrier.sh || exit 1
. tools/m2/seat.sh || exit 1
m1_config
T=$HOME
trap m1_cleanup EXIT
export ONEIRON_TURN_TRACE=1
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
peer_grant=$CGRANT
attached audit && carrier_said audit || exit 1
[ "$COMPANY" != "$peer" ] || exit 1
audit_place=$COMPANY
audit_room=$ROOM
audit_lead=$LEAD
audit_ck=$CK

# Enrol audit in talk.wake.clock, verify initial pause, Owner resume with clock bounds,
# and Owner pause stopping audit without stopping its live peer.
/usr/bin/python3 -I - "$PA" "$DOOR_A" "$SEAT_A" "$OWNER" "$audit_place" "$audit_room" \
    "$audit_lead" "$audit_ck" "$CGRANT" "$peer" "$peer_room" "$peer_lead" "$peer_ck" "$peer_grant" \
    "$T" "$@" <<'JOIN_PY' || exit 1
import json
import os
import subprocess
import sys
import time
from pathlib import Path

(pa, door_a, seat_a, owner, audit_place, audit_room, audit_lead, audit_ck, audit_grant,
 peer_place, peer_room, peer_lead, peer_ck, peer_grant, work, dummy,
 lease_gap, hold_gap, totals_gap) = sys.argv[1:]
audit_p = json.loads(audit_place)
peer_p = json.loads(peer_place)
turn_log = Path(work) / "a.run.log"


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
        input=stdin_bytes or "",
        env=env,
        capture_output=True,
        text=True,
    )
    if dummy in proc.stdout or dummy in proc.stderr:
        sys.exit(1)
    data = json.loads(proc.stdout) if proc.stdout.strip() else {}
    return proc.returncode, data, data.get("receipt")


def owner_done(verb, place, args, call_name=None, stdin_flag=None, stdin_bytes=None):
    rc, data, receipt = run_call(door_a, None, verb, place, args, call_name, stdin_flag, stdin_bytes)
    if rc != 0 or data.get("answer") != "done":
        sys.exit(1)
    return data["output"], receipt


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
# Owner setup only: local resume notes, never a paid destination.
def resume_args(label):
    return {
        "kind": "observation",
        "title": "resumed",
        "text": "the Owner resumed " + label,
        "tags": ["wake-pause"],
        "about": [],
        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
        "source": "Observed",
        "written_from": [],
        "origin": None,
    }


resume_note = owner_done("notes.create", audit_place, resume_args("audit"),
                         call_name="clock-resume-audit")[0]["note"]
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
def open_line(place, unit, cap, name):
    spec = {"payer": owner, "place": json.loads(place), "issuer": None, "unit": unit}
    line, opened = owner_done("line.open", place, spec, call_name="open-" + name)
    if opened["place"] != spec["place"] or opened["end"] != "Applied":
        sys.exit(1)
    owner_done("setting.set", place,
               {"key": "line.cap", "place": {"Item": line}, "value": {"Int": cap}},
               call_name="cap-" + name)
    seen, _ = owner_done("line.read", place, {"line": line})
    if (seen["held"], seen["spent"]) != (0, 0) or seen["line"]["place"] != spec["place"]:
        sys.exit(1)
    return line, opened["id"]


seconds = {"class": "Credit", "name": "seconds"}
account_cap = 60
cash_line, _ = open_line(audit_place, {"class": "Cash", "name": "line.usd"}, 100, "audit-cash")
credit_line, audit_open = open_line(audit_place, seconds, account_cap, "audit-credit")
peer_line, peer_open = open_line(peer_place, seconds, account_cap, "peer-credit")
if credit_line == peer_line or audit_grant == peer_grant:
    sys.exit(1)
expect_denied(
    seat_a, audit_ck, "setting.set", audit_place,
    {"key": "line.cap", "place": {"Item": cash_line}, "value": {"Int": 50}}, "grant.missing_power",
)
for line_id in (cash_line, credit_line):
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
            "windows": [{"label": "hour", "from": 10, "until": 5000000000000, "cap": account_cap}],
            "cap": account_cap,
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
# A limit's place is part of its scope. Give the peer the same account
# ceiling, on its own line, not audit's cash authority.
ceiling = policy_change["limits"][1]
peer_limit = dict(ceiling, scope=dict(ceiling["scope"], place=peer_p))
peer_policy = dict(policy_change, place=peer_p, limits=[peer_limit], words="Share one account slot.")
peer_entry, _ = owner_done("budget.limits.change", peer_place, peer_policy, call_name="limits-peer-1")
snapshot, _ = owner_done("budget.limits.read", audit_place, None)
if peer_entry["change"] != peer_policy or snapshot["history"] != [entry, peer_entry]:
    sys.exit(1)
conflict = dict(policy_change, limits=[dict(policy_change["limits"][0], cap=50)])
expect_denied(
    door_a, None, "budget.limits.change", audit_place, conflict,
    "budget.limits_conflict", call_name="limits-house09-conflict",
)
expect_denied(seat_a, audit_ck, "budget.limits.read", audit_place, None, "grant.missing_power")
expect_denied(seat_a, audit_ck, "budget.limits.change", audit_place, policy_change, "grant.missing_power")

put_out, _ = owner_done(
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
expect_denied(
    seat_a, audit_ck, "secret.reveal", audit_place,
    {"secret": secret_id, "why": "audit", "basis": None}, "grant.missing_power",
)
expect_denied(
    seat_a, audit_ck, "secret.take_back", audit_place,
    {"secret": secret_id}, "grant.missing_power",
)

# 3. Resolve operations in the live table, not from the existence of test
# executables. Match the complete operation component; use the exact name the
# Gate supplied. An advertised but unusable operation is NOT a missing one.
verbs, _ = owner_done("pack.list_verbs", audit_place, None)
live = {v["name"]: v for v in verbs}
if not {"line.open", "line.read", "budget.limits.change", "vault.receipts"} <= live.keys():
    sys.exit(1)


def operation(op):
    matches = [name for name in live if name.rpartition(".")[2] == op]
    if not matches:
        return None
    name, = matches
    if live[name]["not_here"] is not None or not live[name]["granted"]:
        sys.exit(1)
    return name


# core-gate/src/meter.rs: the issuer admits both subscription jobs (including
# their account slot) and measured holds through the same three operations.
reserve = operation("reserve_metered")
start = operation("call_metered")
finish = operation("finish_metered")
totals = operation("scoped_totals")
lines = {audit_place: credit_line, peer_place: peer_line}
spent = {audit_place: 0, peer_place: 0}
settlements = {audit_place: [], peer_place: []}


def balance(place, held):
    seen, receipt = owner_done("line.read", place, {"line": lines[place]})
    if (seen["held"], seen["spent"]) != (held, spent[place]):
        sys.exit(1)
    return seen["line"], receipt


def carrier_receipt(place, verb, **more):
    key, room, lead, grant = (audit_ck, audit_room, audit_lead, audit_grant) if place == audit_place else (
        peer_ck, peer_room, peer_lead, peer_grant)
    rc, data, receipt = run_call(seat_a, key, verb, place,
                                 dict({"room": room, "lead": lead, "page": 64}, **more))
    if (rc or data.get("answer") != "done" or not data["output"]["line"].startswith("due now:")
            or data["output"]["taken"]
            or receipt["place"] != json.loads(place) or receipt["end"] != "Applied"
            or grant not in receipt["under"]):
        sys.exit(1)
    return receipt


def wake_receipt(place):
    return carrier_receipt(place, "talk.wake.read")


# A take is a write and keeps its receipt, this one too that takes nothing: no wake names its entry.
def take_receipt(place):
    return carrier_receipt(place, "talk.wake.take", expect_entry="house09-no-such-entry")


# Use the owner's local wake setup as the metered write. The carrier only
# signs its own wake reads. Both orders charge credit, never the cash line.
def order(place, mode):
    line, stamp = balance(place, 0)
    scope = (ceiling if place == audit_place else peer_limit)["scope"]
    act = "01" + os.urandom(32).hex()
    req = {"call": act, "place": line["place"], "verb": "notes.create",
           "args": resume_args("audit" if place == audit_place else "peer")}
    hold = {"line": line["line"], "held_for": {"Act": act}, "amount": maximum, "unit": seconds}
    quote = {
        "request": {"issuer": line["issuer"], "generation": line["generation"], "hold": hold},
        "effect": "01" + os.urandom(32).hex(), "client": stamp["machine"], "person": owner,
        "provider": scope["line"]["provider"], "account": scope["account"], "parents": [],
        "mode": mode, "quantum_ms": 1000, "units": 1, "restrictions": [],
    }
    return {"req": req, "quote": quote}


def exercise(place, request, contender=None):
    admission, _ = owner_done(reserve, place, request)
    lease = admission["lease"]
    if lease["line"] != lines[place] or lease["effect"] != request["quote"]["effect"] or not lease["hold"]:
        sys.exit(1)
    balance(place, maximum)
    owner_done(start, place, dict(request, admission=admission))
    _, began = balance(place, maximum)
    if contender is not None:
        # The peer has a fresh line with room. Only the common slot is busy.
        expect_denied(door_a, None, reserve, peer_place, contender, "gate.meter_no_room")
        balance(peer_place, 0)
        wake_receipt(peer_place)

    # Require two actual turns of A after admission, not two balance reads
    # merely separated by a delay. The host stamps both ends of the charge.
    with turn_log.open() as log:
        log.seek(0, 2)
        time.sleep(1.05)
        if sum(line.startswith("host.turn:") for line in log) < 2:
            sys.exit(1)
    evidence = wake_receipt(place)
    balance(place, maximum)
    end = {"evidence": evidence["id"], "start": began["at"], "empty": evidence["at"]}
    cost = (end["empty"] - end["start"] + 999) // 1000
    if not 0 < cost < maximum:
        sys.exit(1)
    settlement = {"lease": lease, "end": {"Measured": end}}
    receipt, _ = owner_done(finish, place, settlement)
    if receipt["place"] != json.loads(place) or receipt["end"] != "OutcomeRecorded":
        sys.exit(1)
    settlements[place].append(receipt["id"])
    spent[place] += cost
    balance(place, 0)
    replay, _ = owner_done(finish, place, settlement)
    if replay != receipt:
        sys.exit(1)
    balance(place, 0)


# 4. A Job consumes account seconds and a slot. The identical refused order
# must fit after release. Measured is a separate reservation across ticks.
maximum = 10
if reserve and start and finish:
    job = {"Job": {"maximum_ms": maximum * 1000, "slots": ceiling["slots"]}}
    peer_order = order(peer_place, job)
    exercise(audit_place, order(audit_place, job), peer_order)
    exercise(peer_place, peer_order)
    exercise(audit_place, order(audit_place, "Measured"))
    cash, _ = owner_done("line.read", audit_place, {"line": cash_line})
    if (cash["held"], cash["spent"]) != (0, 0):
        sys.exit(1)
else:
    print("join-gap:", lease_gap)
    print("join-gap:", hold_gap)

# 5. Match real receipts to both places. vault.receipts is vault-wide
# even with --place. Filter it by the carrier's one place-bound Grant.
# A wake's read is a plain read: its answer holds its receipt and the vault keeps none.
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


def under(place, grant):
    page, _ = owner_done("vault.receipts", place, dict(receipts_ask, under=grant, acts_only=False))
    ids = [r["receipt"] for r in page["receipts"]]
    if page["next"] is not None or len(set(ids)) != len(ids):
        sys.exit(1)
    return set(ids)


audit_before = under(audit_place, audit_grant)
peer_before = under(peer_place, peer_grant)
a = take_receipt(audit_place)
b = take_receipt(peer_place)
reads = {wake_receipt(audit_place)["id"], wake_receipt(peer_place)["id"]}
audit_after = under(audit_place, audit_grant)
peer_after = under(peer_place, peer_grant)
if (audit_after != audit_before | {a["id"]} or peer_after != peer_before | {b["id"]}
        or a["id"] in audit_before or b["id"] in peer_before or audit_after & peer_after
        or reads & (audit_after | peer_after)):
    sys.exit(1)
expect_denied(seat_a, peer_ck, "vault.receipts", peer_place, receipts_ask, "grant.missing_power")

# Header counts alone do not say how much was spent. Reconcile the settlement
# receipts with the Gate's totals by place, in seconds, not across the vault.
page, _ = owner_done("vault.receipts", audit_place, receipts_ask)
applied = {r["verb"] for r in page["receipts"] if r["end"] == "Applied"}
if not {"line.open", "setting.set", "budget.limits.change", "secret.put"} <= applied:
    sys.exit(1)
recorded = {r["receipt"]: r["end"] for r in page["receipts"]}
if any(recorded.get(r) != "Applied" for r in (audit_open, peer_open)):
    sys.exit(1)
for place in lines:
    if any(recorded.get(r) != "OutcomeRecorded" for r in settlements[place]):
        sys.exit(1)
if totals is None:
    print("join-gap:", totals_gap)
else:
    for place in lines:
        scope = json.loads(place)
        summary, _ = owner_done(totals, place, {"place": scope, "unit": seconds})
        if (summary["place"] != scope or summary["unit"] != seconds or summary["held"] != 0
                or summary["spent"] != spent[place]):
            sys.exit(1)
JOIN_PY

# Pause audit and confirm audit's carrier is blocked while peer's carrier still takes.
owner pause || exit 1
if wake "$CK" take "$ROOM" "$LEAD" > "$T/blocked"; then exit 1; fi
grep -qx paused "$T/blocked" || exit 1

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

echo 'join checked'
'''


def join():
    for path in ("tools/m1/lib.sh", "tools/m2/attach.sh", "tools/m2/seat.sh",
                 "tools/m3/move_company_in.sh", "tools/m3/carrier.sh", "tools/m3/company_wake.sh"):
        if not Path(path).is_file():
            fail("unrun", ROW)
    lines, _ = run(ROW, "/bin/bash", "-c", SCENARIO, "money", DUMMY, *JOIN_GAP_ORDER)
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
