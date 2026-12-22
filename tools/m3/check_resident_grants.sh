#!/usr/bin/env bash
# check_resident_grants.sh: Verify kits/resident/rehome_grants.py against one disposable offline local vault.
# Prints `resident grant transfer green` as its last line only on success.
set -euo pipefail
umask 077

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
export CARGO_NET_OFFLINE=true CARGO_TERM_COLOR=never
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
if [[ $TARGET_DIR != /* ]]; then TARGET_DIR="$ROOT/$TARGET_DIR"; fi
export CARGO_TARGET_DIR="$TARGET_DIR"

BIN="${M1_PROGRAM:-$CARGO_TARGET_DIR/debug/oneiron}"
if [[ ! -x "$BIN" ]]; then
  ( cd "$ROOT" && PATH="$HOME/.cargo/bin:$PATH" cargo build --offline --locked -q -j 2 -p host-home --bin oneiron )
  BIN="$CARGO_TARGET_DIR/debug/oneiron"
fi
[[ -x "$BIN" ]] || { echo "missing oneiron binary at $BIN" >&2; exit 1; }

T=$(mktemp -d /tmp/m3-resident-grants.XXXXXX)
NODE_PID=""
stop_vault() {
  if [[ -n "$NODE_PID" ]] && kill -0 "$NODE_PID" 2>/dev/null; then
    ONEIRON_DOOR="$T/keys/door" "$BIN" stop >/dev/null 2>&1 || true
    kill "$NODE_PID" 2>/dev/null || true
    wait "$NODE_PID" 2>/dev/null || true
  fi
  NODE_PID=""
}
cleanup() {
  stop_vault
  rm -rf "$T"
}
trap cleanup EXIT

start_vault() {
  rm -f "$T/keys/door" "$T/seats.door"
  "$BIN" run "$T/data" "$T/keys" --seats "$T/seats.door" >"$T/run.log" 2>&1 &
  NODE_PID=$!
  for _ in $(seq 1 100); do
    if [[ -S "$T/keys/door" && -S "$T/seats.door" ]]; then
      return 0
    fi
    kill -0 "$NODE_PID" 2>/dev/null || { cat "$T/run.log" >&2; return 1; }
    sleep 0.1
  done
  cat "$T/run.log" >&2
  return 1
}

"$BIN" make "$T/data" "$T/keys" --first-person owner >"$T/make.out" 2>&1
start_vault

# Install talk pack offline so real Talk powers are in force.
ONEIRON_DOOR="$T/keys/door" "$BIN" install talk >"$T/install_talk.out" 2>&1

export CHECK_ROOT="$ROOT"
export CHECK_BIN="$BIN"
export CHECK_TMP="$T"

# Phase 1: Real disposable vault test (MUST PROVE, MEETING, taken-back, unrelated table & house reach,
# two similar Grants, real agent key proof, and initial durable-mapping check).
python3 -I - <<'PY'
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import time

root = Path(os.environ["CHECK_ROOT"])
sys.path.insert(0, str(root / "kits" / "resident"))
import rehome_grants  # noqa: E402

BIN = os.environ["CHECK_BIN"]
TMP = Path(os.environ["CHECK_TMP"])
OWNER_DOOR = str(TMP / "keys" / "door")
SEAT_DOOR = str(TMP / "seats.door")


def run_raw(door: str, args: list[str], stdin_data: str | None = None, as_key: str | None = None) -> dict:
    cmd = [BIN]
    if as_key is not None:
        cmd.extend(["--as", as_key])
    cmd.extend(args)
    env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "ONEIRON_DOOR": door}
    proc = subprocess.run(cmd, input=stdin_data, capture_output=True, text=True, env=env, timeout=60)
    if proc.returncode != 0:
        raise RuntimeError(f"cmd {cmd} failed ({proc.returncode}): {proc.stderr} {proc.stdout}")
    return json.loads(proc.stdout)


def owner_raw_call(verb: str, args_obj, *, place=None, once=None, args_raw=None) -> dict:
    cmd = ["call", verb]
    stdin_data = None
    if args_raw is not None:
        cmd.extend(["--args-raw", args_raw])
    else:
        cmd.append("--args-stdin")
        stdin_data = json.dumps(args_obj, separators=(",", ":"))
    if place is not None:
        cmd.extend(["--place", json.dumps(place, separators=(",", ":"))])
    if once is not None:
        cmd.extend(["--call", once])
    return run_raw(OWNER_DOOR, cmd, stdin_data=stdin_data)


def confirm_owner_hold(verb: str, args_obj, *, once: str, proof: str = "ConfirmByHand", args_raw: str | None = None) -> dict:
    res = owner_raw_call(verb, args_obj, once=once, args_raw=args_raw)
    if res["answer"] == "done":
        return res
    assert res["answer"] == "held", f"expected done or held for {verb}, got {res}"
    changed = res["receipt"]["changed"]
    ask_ids = [bytes(k["key"]).hex() for k in changed if k["table"] == "checkin.ask"]
    assert len(ask_ids) == 1, f"expected 1 checkin.ask, got {ask_ids}"
    ask_id = ask_ids[0]
    asks = owner_raw_call("checkin.open_asks", None)["output"]
    matched = [a for a in asks if a["ask"] == ask_id]
    assert len(matched) == 1, f"ask {ask_id} not in open_asks: {asks}"
    ans = owner_raw_call(
        "checkin.answer",
        {"ask": ask_id, "reply": "ApproveOnce", "proof": proof, "effect": matched[0]["effect"]},
    )
    assert ans["answer"] == "done", f"checkin.answer failed: {ans}"
    for _ in range(40):
        res = owner_raw_call(verb, args_obj, once=once, args_raw=args_raw)
        if res["answer"] == "done":
            return res
        time.sleep(0.15)
    raise AssertionError(f"{verb} stayed held after owner confirmation: {res}")


def make_person_with_key(kind: str, label: str, machine_id: str) -> tuple[str, str]:
    inv = owner_raw_call(
        "people.invite",
        {"kind": kind, "label": label, "lasts": 86_400_000, "by_link": False, "asks_account": False},
    )["output"]
    person_id = inv["person"]
    acc = owner_raw_call("people.accept", {"invitation": inv["invitation"]})
    assert acc["answer"] == "done"
    if kind == "Agent":
        named = owner_raw_call("machine.name_agent", {"agent": person_id, "machine": machine_id, "moved_from": None})
        assert named["answer"] == "done"
    key_dir = str(TMP / f"key-{label}")
    key_out = run_raw(OWNER_DOOR, ["key", "new", key_dir, "--person", person_id])
    os.chmod(key_dir, 0o700)
    confirm_owner_hold("people.enrol_key", None, once=f"enrol-{label}", args_raw=key_out["args_raw"])
    return person_id, key_dir


def make_room(place: dict) -> str:
    res = owner_raw_call("scope.make_room", None, place=place)
    assert res["answer"] == "done"
    out = res.get("output")
    if isinstance(out, str) and out:
        return out
    rooms = [bytes(k["key"]).hex() for k in res["receipt"]["changed"] if k["table"] == "scope.room"]
    assert len(rooms) == 1, f"could not extract room id from {res}"
    return rooms[0]


def draw_world_place() -> dict:
    proc = subprocess.run([BIN, "id"], capture_output=True, text=True, check=True)
    return json.loads(proc.stdout.strip())


def new_id() -> str:
    return "01" + secrets.token_hex(32)


status = run_raw(OWNER_DOOR, ["status"])
owner = status["first_person"]
machine_id = status["machine"]

# Default world read directly from the vault's default call receipt.
default_place = owner_raw_call("grant.show", None)["receipt"]["place"]
default_world = default_place["world"]

# Places:
# - OLD: resident's former company place (whole world)
# - NEW: a real narrower place (named relationship in the default world, NOT an invented project id)
# - NEW_HOLD: a second named relationship in the default world for the pending-hold + restart check
# - TABLE: unrelated table place
old_place = draw_world_place()
new_place = {
    "world": default_world,
    "facet": "Whole",
    "relationship": {"One": new_id()},
    "project": "Whole",
}
new_hold_place = {
    "world": default_world,
    "facet": "Whole",
    "relationship": {"One": new_id()},
    "project": "Whole",
}
table_place = draw_world_place()
assert old_place["world"] != default_world and table_place["world"] != old_place["world"]

lead, lead_key = make_person_with_key("Agent", "lead", machine_id)
carrier, carrier_key = make_person_with_key("Agent", "carrier", machine_id)
bystander, bystander_key = make_person_with_key("Agent", "bystander", machine_id)
owner2, owner2_key = make_person_with_key("Human", "owner2", machine_id)

# Make owner2 a second Owner so an AlwaysAsk hold on owner can be approved by owner2 with owner2's own key.
confirm_owner_hold(
    "grant.make_owner",
    {"kind": "Person", "id": owner2},
    once="make-owner2",
    proof="HolderKey",
)

key_folders = {
    lead: lead_key,
    carrier: carrier_key,
    bystander: bystander_key,
    owner2: owner2_key,
}
call = rehome_grants.make_door_caller(
    BIN, owner, OWNER_DOOR, SEAT_DOOR, key_folders=key_folders
)

# Verify adapter NEVER borrows Owner's identity for an unconfigured person.
try:
    call(new_id(), "grant.show", None, None)
    raise AssertionError("adapter must refuse unknown person instead of borrowing Owner")
except KeyError:
    pass


def grant_ids_now() -> set[str]:
    return {g["id"] for g, _ in call(owner, "grant.show", None, None)["grants"]}


def give_and_capture(verb: str, place: dict | None, args: dict) -> str:
    before = grant_ids_now()
    out = call(owner, verb, place, args)
    assert out is None, f"expected decoded output None for {verb}, got {out!r}"
    after = grant_ids_now()
    delta = sorted(after - before)
    assert len(delta) == 1, f"expected 1 fresh grant from {verb}, got {delta}"
    return delta[0]


# Make real rooms at OLD and NEW and add carrier so carrier's Talk authority can be exercised live!
old_room = make_room(old_place)
new_room = make_room(new_place)
call(owner, "scope.add_to_room", old_place, {"room": old_room, "who": carrier, "history": "Full", "role": None})
call(owner, "scope.add_to_room", new_place, {"room": new_room, "who": carrier, "history": "Full", "role": None})

now_ms = int(time.time() * 1000)
exp_talk = now_ms + 3_600_000
exp_prop = now_ms + 7_200_000
exp_del = now_ms + 5_400_000
line_id = new_id()
talk_powers = [
    "talk.read.place_asks",
    "talk.turn.carry_answer",
    "talk.turn.job_end",
    "talk.wake.read",
    "talk.wake.take",
]

# 1. MUST PROVE: carrier's standing no-role Talk Grant at OLD with explicit expiry and line maxima.
old_talk_id = give_and_capture(
    "grant.give",
    old_place,
    {
        "holder": {"kind": "Person", "id": carrier},
        "role": None,
        "powers": talk_powers,
        "reach": {"At": old_place},
        "kind": {"OrdinaryEnding": {"end": {"At": exp_talk}}},
        "line_maxima": {line_id: 2500},
        "widens": None,
    },
)

# 2. MEETING: lead's standing Grants at OLD (member role, proposal-only, and delegate).
old_lead_member_id = give_and_capture(
    "grant.give_role",
    old_place,
    {"holder": {"kind": "Person", "id": lead}, "role": "member", "reach": {"At": old_place}},
)
old_lead_prop_id = give_and_capture(
    "grant.give",
    old_place,
    {
        "holder": {"kind": "Person", "id": lead},
        "role": None,
        "powers": ["memory.write"],
        "reach": {"At": old_place},
        "kind": {"Proposal": {"end": {"At": exp_prop}}},
        "line_maxima": {},
        "widens": None,
    },
)
old_lead_del_id = give_and_capture(
    "grant.give",
    old_place,
    {
        "holder": {"kind": "Person", "id": lead},
        "role": None,
        "powers": ["memory.read"],
        "reach": {"At": old_place},
        "kind": {"Delegate": {"ends": exp_del}},
        "line_maxima": {},
        "widens": None,
    },
)

# 3. Taken-back Grant at OLD (must NOT be copied).
old_taken_back_id = give_and_capture(
    "grant.give",
    old_place,
    {
        "holder": {"kind": "Person", "id": carrier},
        "role": None,
        "powers": ["talk.wake.read"],
        "reach": {"At": old_place},
        "kind": "Ordinary",
        "line_maxima": {},
        "widens": None,
    },
)
call(owner, "grant.take_back", old_place, {"grant": old_taken_back_id})

# 4. Two similar Grants at OLD with identical terms and distinct ids.
sim_args = {
    "holder": {"kind": "Person", "id": carrier},
    "role": None,
    "powers": ["talk.wake.read"],
    "reach": {"At": old_place},
    "kind": "Ordinary",
    "line_maxima": {},
    "widens": None,
}
old_sim_1 = give_and_capture("grant.give", old_place, sim_args)
old_sim_2 = give_and_capture("grant.give", old_place, sim_args)
assert old_sim_1 != old_sim_2

# 5. Unrelated table reach, house/Vault reach, and unselected bystander at OLD.
table_grant_id = give_and_capture(
    "grant.give_role",
    table_place,
    {"holder": {"kind": "Person", "id": lead}, "role": "member", "reach": {"At": table_place}},
)
house_grant_id = give_and_capture(
    "grant.give_role",
    None,
    {"holder": {"kind": "Person", "id": lead}, "role": "guest", "reach": "Vault"},
)
bystander_grant_id = give_and_capture(
    "grant.give_role",
    old_place,
    {"holder": {"kind": "Person", "id": bystander}, "role": "member", "reach": {"At": old_place}},
)

# Before copy_grants: carrier works at OLD, refused at NEW using carrier's OWN key on seats door.
asks_old = call(carrier, "talk.read.place_asks", old_place, {"room": old_room})
assert isinstance(asks_old, dict) and "items" in asks_old
try:
    call(carrier, "talk.read.place_asks", new_place, {"room": new_room})
    raise AssertionError("carrier should not have Talk power at NEW before copy_grants")
except rehome_grants.CallRefusedError as exc:
    assert "grant.missing_power" in str(exc), f"unexpected refusal before copy: {exc}"

# Run copy_grants for BOTH lead and carrier in one call (MEETING).
mapping_file = TMP / "grant-map.json"
mapping = rehome_grants.copy_grants(
    call, owner, [lead, carrier], old_place, new_place, mapping_path=mapping_file
)

expected_old_ids = {
    old_talk_id,
    old_lead_member_id,
    old_lead_prop_id,
    old_lead_del_id,
    old_sim_1,
    old_sim_2,
}
assert set(mapping.keys()) == expected_old_ids, (
    f"mapping keys mismatch: got {set(mapping.keys())}, expected {expected_old_ids}"
)
assert len(set(mapping.values())) == len(mapping), "target Grant ids must be distinct"
assert set(mapping.values()).isdisjoint(expected_old_ids), "target ids must be fresh"
assert old_taken_back_id not in mapping
assert table_grant_id not in mapping
assert house_grant_id not in mapping
assert bystander_grant_id not in mapping

# Inspect actual standing Grants from direct Owner's grant.show.
shown = call(owner, "grant.show", None, None)["grants"]
by_id = {g["id"]: (g, st) for g, st in shown}

# MUST PROVE checks on carrier's no-role Talk Grant.
old_talk_g, old_talk_st = by_id[old_talk_id]
new_talk_id = mapping[old_talk_id]
new_talk_g, new_talk_st = by_id[new_talk_id]
assert old_talk_st == "Standing" and old_talk_g["reach"] == {"At": old_place}
assert new_talk_st == "Standing" and new_talk_g["reach"] == {"At": new_place}
assert new_talk_id != old_talk_id
assert new_talk_g["holder"] == old_talk_g["holder"] == {"kind": "Person", "id": carrier}
assert new_talk_g["role"] is None and old_talk_g["role"] is None
assert sorted(new_talk_g["powers"]) == sorted(talk_powers)
assert new_talk_g["kind"] == {"OrdinaryEnding": {"end": {"At": exp_talk}}}
assert new_talk_g["line_maxima"] == {line_id: 2500}

# MEETING checks: lead's Grants kept separate from carrier's, exact kinds & expiries preserved.
lm_g, lm_st = by_id[mapping[old_lead_member_id]]
assert lm_st == "Standing" and lm_g["holder"]["id"] == lead and lm_g["role"] == "member"
assert lm_g["powers"] == [] and lm_g["kind"] == "Ordinary" and lm_g["reach"] == {"At": new_place}

lp_g, lp_st = by_id[mapping[old_lead_prop_id]]
assert lp_st == "Standing" and lp_g["holder"]["id"] == lead and lp_g["role"] is None
assert lp_g["powers"] == ["memory.write"] and lp_g["kind"] == {"Proposal": {"end": {"At": exp_prop}}}

ld_g, ld_st = by_id[mapping[old_lead_del_id]]
assert ld_st == "Standing" and ld_g["holder"]["id"] == lead and ld_g["role"] is None
assert ld_g["powers"] == ["memory.read"] and ld_g["kind"] == {"Delegate": {"ends": exp_del}}

# Two similar Grants: distinct fresh Grants at NEW.
s1_g, s1_st = by_id[mapping[old_sim_1]]
s2_g, s2_st = by_id[mapping[old_sim_2]]
assert mapping[old_sim_1] != mapping[old_sim_2]
assert s1_st == "Standing" and s2_st == "Standing"
assert s1_g["holder"]["id"] == carrier and s2_g["holder"]["id"] == carrier
assert s1_g["powers"] == ["talk.wake.read"] and s2_g["powers"] == ["talk.wake.read"]

# Unrelated table, house/Vault, bystander, and all old Grants unchanged.
assert by_id[table_grant_id][1] == "Standing" and by_id[table_grant_id][0]["reach"] == {"At": table_place}
assert by_id[house_grant_id][1] == "Standing" and by_id[house_grant_id][0]["reach"] == "Vault"
assert by_id[bystander_grant_id][1] == "Standing" and by_id[bystander_grant_id][0]["reach"] == {"At": old_place}
assert by_id[old_taken_back_id][1] == "Ended"
standing_at_new = [g for g, st in shown if st == "Standing" and g["reach"] == {"At": new_place}]
assert len(standing_at_new) == len(expected_old_ids), (
    f"unexpected standing Grants at NEW: {len(standing_at_new)} vs {len(expected_old_ids)}"
)

# Live work authority proof with carrier's OWN key at NEW (and still at OLD, and still bounded!).
asks_new = call(carrier, "talk.read.place_asks", new_place, {"room": new_room})
assert isinstance(asks_new, dict) and "items" in asks_new
asks_old_after = call(carrier, "talk.read.place_asks", old_place, {"room": old_room})
assert isinstance(asks_old_after, dict) and "items" in asks_old_after
try:
    call(carrier, "grant.show", new_place, None)
    raise AssertionError("carrier must not have grant.show power at NEW")
except rehome_grants.CallRefusedError as exc:
    assert "grant.missing_power" in str(exc)
try:
    call(bystander, "people.read", new_place, None)
    raise AssertionError("bystander must not have access at NEW")
except rehome_grants.CallRefusedError as exc:
    assert "grant.missing_power" in str(exc)

# Persist fixture state for fresh-process restart & hold tests.
state = {
    "owner": owner,
    "owner2": owner2,
    "lead": lead,
    "carrier": carrier,
    "bystander": bystander,
    "old_place": old_place,
    "new_place": new_place,
    "new_hold_place": new_hold_place,
    "table_place": table_place,
    "key_folders": key_folders,
    "mapping": mapping,
    "mapping_file": str(mapping_file),
    "old_talk_id": old_talk_id,
    "old_sim_1": old_sim_1,
    "old_sim_2": old_sim_2,
    "exp_talk": exp_talk,
    "line_id": line_id,
    "talk_powers": talk_powers,
}
(TMP / "state.json").write_text(json.dumps(state, indent=2), encoding="utf-8")
print("phase 1 green: real vault transfer, multiplicity, isolation and live authority verified")
PY

# Phase 2: Fresh Python process restart check (both WITHOUT and WITH mapping_path — zero duplicates!).
python3 -I - <<'PY'
import json
import os
from pathlib import Path
import sys

root = Path(os.environ["CHECK_ROOT"])
sys.path.insert(0, str(root / "kits" / "resident"))
import rehome_grants  # noqa: E402

TMP = Path(os.environ["CHECK_TMP"])
st = json.loads((TMP / "state.json").read_text(encoding="utf-8"))
call = rehome_grants.make_door_caller(
    os.environ["CHECK_BIN"],
    st["owner"],
    str(TMP / "keys" / "door"),
    str(TMP / "seats.door"),
    key_folders=st["key_folders"],
)

# 2a: Restart WITHOUT mapping_path (pure 5-arg public callable, relies on engine --call idempotency).
m_restart_no_file = rehome_grants.copy_grants(
    call, st["owner"], [st["lead"], st["carrier"]], st["old_place"], st["new_place"]
)
assert set(m_restart_no_file.keys()) == set(st["mapping"].keys())
assert set(m_restart_no_file.values()) == set(st["mapping"].values())
assert m_restart_no_file[st["old_talk_id"]] == st["mapping"][st["old_talk_id"]]

# 2b: Restart WITH durable mapping_path (exact twin pairing preserved too!).
m_restart_with_file = rehome_grants.copy_grants(
    call,
    st["owner"],
    [st["lead"], st["carrier"]],
    st["old_place"],
    st["new_place"],
    mapping_path=st["mapping_file"],
)
assert m_restart_with_file == st["mapping"], (
    f"durable mapping mismatch: {m_restart_with_file} != {st['mapping']}"
)

# Confirm ZERO duplicate Grants were created at NEW.
shown = call(st["owner"], "grant.show", None, None)["grants"]
standing_new = [g for g, s in shown if s == "Standing" and g["reach"] == {"At": st["new_place"]}]
assert len(standing_new) == len(st["mapping"]), (
    f"restart duplicated Grants: {len(standing_new)} vs {len(st['mapping'])}"
)
print("phase 2 green: fresh-process restart produced zero duplicates and exact mapping")
PY

# Phase 3: Real pending hold at NEW_HOLD, retry while held (no duplicate ask), owner2 approval,
# vault daemon restart, and fresh-process completion!
python3 -I - <<'PY'
import json
import os
from pathlib import Path
import secrets
import sys
import time

root = Path(os.environ["CHECK_ROOT"])
sys.path.insert(0, str(root / "kits" / "resident"))
import rehome_grants  # noqa: E402

TMP = Path(os.environ["CHECK_TMP"])
st = json.loads((TMP / "state.json").read_text(encoding="utf-8"))
call = rehome_grants.make_door_caller(
    os.environ["CHECK_BIN"],
    st["owner"],
    str(TMP / "keys" / "door"),
    str(TMP / "seats.door"),
    key_folders=st["key_folders"],
)

# Put AlwaysAsk mode row at NEW_HOLD so grant.give as owner holds and asks owner2.
row_id = "01" + secrets.token_hex(32)
call(
    st["owner"],
    "checkin.write_mode_row",
    None,
    {
        "Put": {
            "id": row_id,
            "about": {"Class": "checkin.class.widen_others_grant"},
            "at": {"At": st["new_hold_place"]},
            "whom": {"Person": st["owner"]},
            "mode": "AlwaysAsk",
            "author": {"PolicyHolder": st["owner"]},
        }
    },
)

# First attempt MUST hold on carrier's first Grant.
try:
    rehome_grants.copy_grants(
        call, st["owner"], [st["carrier"]], st["old_place"], st["new_hold_place"]
    )
    raise AssertionError("expected CallHeldError under AlwaysAsk mode row")
except rehome_grants.CallHeldError as held1:
    first_once = held1.once
    assert first_once and first_once.startswith("rehome-grant-v1:")

asks_before = call(st["owner2"], "checkin.open_asks", None, None)
assert len(asks_before) == 1, f"expected exactly 1 open ask, got {asks_before}"

# Retry BEFORE approval: MUST hit the SAME held call and open NO second ask!
try:
    rehome_grants.copy_grants(
        call, st["owner"], [st["carrier"]], st["old_place"], st["new_hold_place"]
    )
    raise AssertionError("expected CallHeldError while still pending")
except rehome_grants.CallHeldError as held2:
    assert held2.once == first_once

asks_again = call(st["owner2"], "checkin.open_asks", None, None)
assert len(asks_again) == 1 and asks_again[0]["ask"] == asks_before[0]["ask"], (
    f"retry while held created duplicate ask: {asks_again}"
)

# Approve each of carrier's 3 held Grants as owner2 (with owner2's own key!) until all 3 land.
approved = 0
for _ in range(10):
    asks = call(st["owner2"], "checkin.open_asks", None, None)
    for ask in asks:
        call(
            st["owner2"],
            "checkin.answer",
            None,
            {
                "ask": ask["ask"],
                "reply": "ApproveOnce",
                "proof": "ConfirmByHand",
                "effect": ask["effect"],
            },
        )
        approved += 1
    # Wait briefly for parked act settlement before next attempt.
    time.sleep(0.35)
    try:
        m_hold = rehome_grants.copy_grants(
            call, st["owner"], [st["carrier"]], st["old_place"], st["new_hold_place"]
        )
        break
    except rehome_grants.CallHeldError:
        continue
else:
    raise AssertionError("held grants did not finish after owner2 approvals")

assert approved == 3, f"expected 3 approvals for carrier's 3 grants, got {approved}"
assert set(m_hold.keys()) == {st["old_talk_id"], st["old_sim_1"], st["old_sim_2"]}
assert len(set(m_hold.values())) == 3
(TMP / "hold_map.json").write_text(json.dumps(m_hold, indent=2), encoding="utf-8")
print("phase 3a green: pending hold held cleanly, deduped on retry, and completed on approval")
PY

# Restart the actual oneiron vault process to verify durability across daemon restart!
stop_vault
start_vault

python3 -I - <<'PY'
import json
import os
from pathlib import Path
import sys

root = Path(os.environ["CHECK_ROOT"])
sys.path.insert(0, str(root / "kits" / "resident"))
import rehome_grants  # noqa: E402

TMP = Path(os.environ["CHECK_TMP"])
st = json.loads((TMP / "state.json").read_text(encoding="utf-8"))
m_before_restart = json.loads((TMP / "hold_map.json").read_text(encoding="utf-8"))
call = rehome_grants.make_door_caller(
    os.environ["CHECK_BIN"],
    st["owner"],
    str(TMP / "keys" / "door"),
    str(TMP / "seats.door"),
    key_folders=st["key_folders"],
)

# Run copy_grants again after FULL vault daemon restart (fresh Python process, no mapping file!).
m_after_restart = rehome_grants.copy_grants(
    call, st["owner"], [st["carrier"]], st["old_place"], st["new_hold_place"]
)
assert set(m_after_restart.keys()) == set(m_before_restart.keys())
assert set(m_after_restart.values()) == set(m_before_restart.values())
assert m_after_restart[st["old_talk_id"]] == m_before_restart[st["old_talk_id"]]

shown = call(st["owner"], "grant.show", None, None)["grants"]
standing_hold = [g for g, s in shown if s == "Standing" and g["reach"] == {"At": st["new_hold_place"]}]
assert len(standing_hold) == 3, f"vault restart duplicated Grants: {len(standing_hold)}"
print("phase 3b green: post-vault-restart copy_grants preserved exact 3 Grants with zero duplicates")
PY

# Phase 4: Narrowed Grants (against real vault's grant.give + grant.role_scope!), Delegate parent
# narrowings/revocation/expiry bounds, non-Owner setting.key.* stripping, person_access_ends_after_ms,
# root rejection, and randomized property tests!
python3 -I - <<'PY'
import copy
import hashlib
import json
import os
from pathlib import Path
import random
import secrets
import sys

root = Path(os.environ["CHECK_ROOT"])
sys.path.insert(0, str(root / "kits" / "resident"))
import rehome_grants  # noqa: E402

TMP = Path(os.environ["CHECK_TMP"])
st = json.loads((TMP / "state.json").read_text(encoding="utf-8"))
real_call = rehome_grants.make_door_caller(
    os.environ["CHECK_BIN"],
    st["owner"],
    str(TMP / "keys" / "door"),
    str(TMP / "seats.door"),
    key_folders=st["key_folders"],
)


def new_id() -> str:
    return "01" + secrets.token_hex(32)


# 4a: Reject blanket root / invalid places / same place.
for bad_old, bad_new in [
    ("Vault", st["new_place"]),
    (st["old_place"], "Vault"),
    (st["old_place"], st["old_place"]),
    ({"world": st["old_place"]["world"]}, st["new_place"]),
]:
    try:
        rehome_grants.copy_grants(real_call, st["owner"], [st["carrier"]], bad_old, bad_new)
        raise AssertionError(f"expected ValueError for ({bad_old!r}, {bad_new!r})")
    except ValueError:
        pass

try:
    rehome_grants.copy_grants(real_call, st["owner"], st["carrier"], st["old_place"], st["new_place"])
    raise AssertionError("expected TypeError when holders is a bare str")
except TypeError:
    pass

# 4b: Test narrowed no-role Grant + narrowed role Grant + narrowed-to-empty Grant by wrapping
# the REAL vault's grant.show (injecting narrowings on OLD source grants) while executing REAL
# grant.give and REAL setting.read("grant.role_scope") against the live vault!
narrow_dest = {
    "world": st["new_place"]["world"],
    "facet": "Whole",
    "relationship": {"One": new_id()},
    "project": "Whole",
}
sub_inside_old = {
    "world": st["old_place"]["world"],
    "facet": {"One": new_id()},
    "relationship": "Whole",
    "project": "Whole",
}
unrelated_place = st["table_place"]


def wrapped_narrow_call(who, verb, place, args, *, once=None):
    out = real_call(who, verb, place, args, once=once)
    if verb == "grant.show":
        out = copy.deepcopy(out)
        for g, state in out["grants"]:
            if g["id"] == st["old_talk_id"]:
                # Remove talk.wake.take at OLD, talk.turn.job_end at sub-place inside OLD,
                # and talk.wake.read at an unrelated place (must NOT remove talk.wake.read!).
                g["narrowings"] = [
                    {"at": {"At": st["old_place"]}, "removes": ["talk.wake.take"]},
                    {"at": {"At": sub_inside_old}, "removes": ["talk.turn.job_end"]},
                    {"at": {"At": unrelated_place}, "removes": ["talk.wake.read"]},
                ]
            elif g["id"] == st["old_sim_1"]:
                # Narrowed down to completely empty at Vault -> MUST be skipped!
                g["narrowings"] = [{"at": "Vault", "removes": ["talk.wake.read"]}]
            elif (
                state == "Standing"
                and g["holder"]["id"] == st["lead"]
                and g["role"] == "member"
                and g["reach"] == {"At": st["old_place"]}
            ):
                # Narrowed role Grant: removes memory.write at Vault -> MUST drop role & replay
                # explicit core member powers minus memory.write!
                g["narrowings"] = [{"at": "Vault", "removes": ["memory.write"]}]
    return out


narrow_map = rehome_grants.copy_grants(
    wrapped_narrow_call,
    st["owner"],
    [st["lead"], st["carrier"]],
    st["old_place"],
    narrow_dest,
)
assert st["old_sim_1"] not in narrow_map, "narrowed-to-empty Grant must be skipped"
assert st["old_talk_id"] in narrow_map
assert st["old_sim_2"] in narrow_map

real_shown = real_call(st["owner"], "grant.show", None, None)["grants"]
real_by_id = {g["id"]: (g, s) for g, s in real_shown}

nt_g, nt_s = real_by_id[narrow_map[st["old_talk_id"]]]
assert nt_s == "Standing" and nt_g["role"] is None
assert nt_g["powers"] == ["talk.read.place_asks", "talk.turn.carry_answer", "talk.wake.read"], (
    f"unexpected narrowed talk powers: {nt_g['powers']}"
)
assert nt_g["kind"] == {"OrdinaryEnding": {"end": {"At": st["exp_talk"]}}}
assert nt_g["line_maxima"] == {st["line_id"]: 2500}

lead_member_old = [
    g["id"]
    for g, s in real_shown
    if s == "Standing"
    and g["holder"]["id"] == st["lead"]
    and g["role"] == "member"
    and g["reach"] == {"At": st["old_place"]}
][0]
nl_g, nl_s = real_by_id[narrow_map[lead_member_old]]
assert nl_s == "Standing" and nl_g["role"] is None, f"narrowed role must drop role: {nl_g}"
assert "memory.write" not in nl_g["powers"], "narrowed-away power must stay removed"
assert "memory.read" in nl_g["powers"], "remaining core member powers must be preserved"

# 4c: Test real vault with grant.person_access_ends_after_ms set:
# source OrdinaryEnding { At: exp_talk } MUST keep exact exp_talk (never reset expiry!),
# while source Ordinary obeys the Setting (narrower, never wider) and replays cleanly on restart!
setting_dest = {
    "world": st["new_place"]["world"],
    "facet": "Whole",
    "relationship": {"One": new_id()},
    "project": "Whole",
}
real_call(
    st["owner"],
    "setting.set",
    None,
    {
        "key": "grant.person_access_ends_after_ms",
        "place": "Vault",
        "value": {"Int": 900_000},
    },
)
m_set_1 = rehome_grants.copy_grants(
    real_call, st["owner"], [st["carrier"]], st["old_place"], setting_dest
)
m_set_2 = rehome_grants.copy_grants(
    real_call, st["owner"], [st["carrier"]], st["old_place"], setting_dest
)
assert set(m_set_1.keys()) == set(m_set_2.keys())
assert set(m_set_1.values()) == set(m_set_2.values())
assert m_set_1[st["old_talk_id"]] == m_set_2[st["old_talk_id"]]

after_set_by_id = {g["id"]: g for g, _ in real_call(st["owner"], "grant.show", None, None)["grants"]}
assert after_set_by_id[m_set_1[st["old_talk_id"]]]["kind"] == {
    "OrdinaryEnding": {"end": {"At": st["exp_talk"]}}
}, "explicit expiry must NEVER be reset by person_access_ends_after_ms"
sim_target_kind = after_set_by_id[m_set_1[st["old_sim_1"]]]["kind"]
assert "OrdinaryEnding" in sim_target_kind and "At" in sim_target_kind["OrdinaryEnding"]["end"]

# 4d: In-memory model tests for Delegate parent chains (ended parent, narrowed parent,
# earlier parent expiry, lower parent line_maxima, fail-closed unproven pack powers,
# cross-role flattening, non-owner setting.key.* stripping) + 200 randomized property checks!
ROLE_TABLE = {
    "owner": ["memory.read", "memory.write", "memory.delete", "grant.give", "grant.role.assign"],
    "admin": ["memory.read", "memory.write", "memory.delete", "grant.give", "grant.role.assign"],
    "member": ["memory.read", "memory.write"],
    "delegate": ["memory.read", "memory.write"],
    "guest": ["memory.read"],
}
ROLE_SETTING_OUT = {
    "key": "grant.role_scope",
    "value": {"Map": {r: {"List": [{"Name": p} for p in ps]} for r, ps in ROLE_TABLE.items()}},
}


class FakeVault:
    def __init__(self, owner_id: str, owner_grant_id: str, grants: list[tuple[dict, str]]):
        self.owner_id = owner_id
        self.owner_grant_id = owner_grant_id
        self.grants = copy.deepcopy(grants)
        self.applied_once: dict[str, str] = {}
        self.seq = 0

    def call(self, who, verb, place, args, *, once=None):
        assert who == self.owner_id
        if verb == "grant.show":
            return {"grants": copy.deepcopy(self.grants), "ends": [], "openings": []}
        if verb == "setting.read":
            if args == "grant.role_scope":
                return ROLE_SETTING_OUT
            if args == "grant.person_access_ends_after_ms":
                return {"key": args, "value": "Absent"}
            raise KeyError(args)
        if verb in ("grant.give", "grant.give_role"):
            req_digest = hashlib.sha256(
                json.dumps([who, verb, place, args], sort_keys=True).encode()
            ).hexdigest()
            if once is not None and once in self.applied_once:
                if self.applied_once[once] != req_digest:
                    raise RuntimeError("gate.call_id_reused")
                return None
            self.seq += 1
            gid = "01" + hashlib.sha256(f"{self.seq}:{req_digest}".encode()).hexdigest()
            if verb == "grant.give_role":
                g = {
                    "id": gid,
                    "holder": copy.deepcopy(args["holder"]),
                    "role": args["role"],
                    "powers": [],
                    "reach": copy.deepcopy(args["reach"]),
                    "giver": {"Person": who},
                    "parent": self.owner_grant_id,
                    "kind": "Ordinary",
                    "line_maxima": {},
                    "narrowings": [],
                }
            else:
                g = {
                    "id": gid,
                    "holder": copy.deepcopy(args["holder"]),
                    "role": args["role"],
                    "powers": sorted(set(args["powers"])),
                    "reach": copy.deepcopy(args["reach"]),
                    "giver": {"Person": who},
                    "parent": self.owner_grant_id,
                    "kind": copy.deepcopy(args["kind"]),
                    "line_maxima": dict(args["line_maxima"]),
                    "narrowings": [],
                }
            self.grants.append((g, "Standing"))
            if once is not None:
                self.applied_once[once] = req_digest
            return None
        raise KeyError(verb)


p_old = {"world": "01" + "a" * 64, "facet": "Whole", "relationship": "Whole", "project": "Whole"}
p_new = {"world": "01" + "b" * 64, "facet": "Whole", "relationship": {"One": "01" + "c" * 64}, "project": "Whole"}
p_other = {"world": "01" + "d" * 64, "facet": "Whole", "relationship": "Whole", "project": "Whole"}
o_id = "01" + "1" * 64
o_gid = "01" + "2" * 64
adm_id = "01" + "3" * 64
agt_id = "01" + "4" * 64
line_a = "01" + "5" * 64
line_b = "01" + "6" * 64

owner_root = {
    "id": o_gid,
    "holder": {"kind": "Person", "id": o_id},
    "role": "owner",
    "powers": [],
    "reach": "Vault",
    "giver": "Root",
    "parent": None,
    "kind": "Ordinary",
    "line_maxima": {},
    "narrowings": [],
}
ended_parent = {
    "id": "01" + "a1" * 32,
    "holder": {"kind": "Person", "id": adm_id},
    "role": "admin",
    "powers": [],
    "reach": {"At": p_old},
    "giver": {"Person": o_id},
    "parent": o_gid,
    "kind": "Ordinary",
    "line_maxima": {},
    "narrowings": [],
}
dead_delegate = {
    "id": "01" + "a2" * 32,
    "holder": {"kind": "Person", "id": agt_id},
    "role": None,
    "powers": ["memory.read"],
    "reach": {"At": p_old},
    "giver": {"Person": adm_id},
    "parent": ended_parent["id"],
    "kind": {"Delegate": {"ends": 9_000_000}},
    "line_maxima": {},
    "narrowings": [],
}
narrowed_parent = {
    "id": "01" + "b1" * 32,
    "holder": {"kind": "Person", "id": adm_id},
    "role": "admin",
    "powers": [],
    "reach": "Vault",
    "giver": {"Person": o_id},
    "parent": o_gid,
    "kind": {"OrdinaryEnding": {"end": {"At": 5_000_000}}},
    "line_maxima": {line_a: 100, line_b: 50},
    "narrowings": [{"at": {"At": p_old}, "removes": ["memory.write"]}],
}
bounded_delegate = {
    "id": "01" + "b2" * 32,
    "holder": {"kind": "Person", "id": agt_id},
    "role": None,
    "powers": ["memory.read", "memory.write", "talk.turn.post", "setting.key.vault.receipts"],
    "reach": {"At": p_old},
    "giver": {"Person": adm_id},
    "parent": narrowed_parent["id"],
    "kind": {"Delegate": {"ends": 9_000_000}},
    "line_maxima": {line_a: 200},
    "narrowings": [],
}
fv = FakeVault(
    o_id,
    o_gid,
    [
        (owner_root, "Standing"),
        (ended_parent, "Ended"),
        (dead_delegate, "Standing"),
        (narrowed_parent, "Standing"),
        (bounded_delegate, "Standing"),
    ],
)
dm = rehome_grants.copy_grants(fv.call, o_id, [agt_id], p_old, p_new)
assert dead_delegate["id"] not in dm, "Delegate with ended parent must be skipped"
assert set(dm.keys()) == {bounded_delegate["id"]}
copied = {g["id"]: g for g, _ in fv.grants}[dm[bounded_delegate["id"]]]
assert copied["role"] is None
assert copied["powers"] == ["memory.read"], f"got {copied['powers']}"
assert "talk.turn.post" not in copied["powers"], "unproven pack power must not pass under admin parent"
assert copied["kind"] == {"Delegate": {"ends": 5_000_000}}, f"got {copied['kind']}"
assert copied["line_maxima"] == {line_a: 100, line_b: 50}, f"got {copied['line_maxima']}"

# 4e: Explicit regression tests for fail-closed non-owner role parents (no unproven pack powers
# and no cross-role RolePreset escalation when replayed under owner at At(new)).
def _mk_grant(
    gid: str,
    holder_id: str,
    *,
    role: str | None,
    powers: list[str],
    reach: dict | str,
    giver_id: str,
    parent_id: str,
    kind: dict | str,
    line_maxima: dict | None = None,
    narrowings: list[dict] | None = None,
) -> dict:
    return {
        "id": gid,
        "holder": {"kind": "Person", "id": holder_id},
        "role": role,
        "powers": list(powers),
        "reach": reach,
        "giver": {"Person": giver_id},
        "parent": parent_id,
        "kind": kind,
        "line_maxima": dict(line_maxima or {}),
        "narrowings": list(narrowings or []),
    }


# Regression 1: Standing Delegate with pack power absent from parent.powers must NOT retain it.
p_member_plain = _mk_grant(
    "01" + "c1" * 32, adm_id, role="member", powers=[], reach="Vault",
    giver_id=o_id, parent_id=o_gid, kind="Ordinary",
)
p_guest_plain = _mk_grant(
    "01" + "c2" * 32, adm_id, role="guest", powers=[], reach="Vault",
    giver_id=o_id, parent_id=o_gid, kind="Ordinary",
)
p_delegate_plain = _mk_grant(
    "01" + "c3" * 32, adm_id, role="delegate", powers=[], reach="Vault",
    giver_id=o_id, parent_id=o_gid, kind="Ordinary",
)
p_admin_plain = _mk_grant(
    "01" + "c4" * 32, adm_id, role="admin", powers=[], reach="Vault",
    giver_id=o_id, parent_id=o_gid, kind="Ordinary",
)
p_admin_explicit_talk = _mk_grant(
    "01" + "c5" * 32, adm_id, role="admin", powers=["talk.turn.post"], reach="Vault",
    giver_id=o_id, parent_id=o_gid, kind="Ordinary",
)

d_member_web_connect = _mk_grant(
    "01" + "d1" * 32, agt_id, role=None, powers=["memory.read", "web.provider_connect"],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_member_plain["id"],
    kind={"Delegate": {"ends": 7_100_000}},
)
d_member_only_unproven = _mk_grant(
    "01" + "d2" * 32, agt_id, role=None, powers=["web.provider_connect"],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_member_plain["id"],
    kind={"Delegate": {"ends": 7_200_000}},
)
d_guest_web_fetch = _mk_grant(
    "01" + "d3" * 32, agt_id, role=None, powers=["memory.read", "web.fetch"],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_guest_plain["id"],
    kind={"Delegate": {"ends": 7_300_000}},
)
d_delegate_web_fetch = _mk_grant(
    "01" + "d4" * 32, agt_id, role=None, powers=["memory.read", "web.fetch"],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_delegate_plain["id"],
    kind={"Delegate": {"ends": 7_400_000}},
)
d_admin_talk_post = _mk_grant(
    "01" + "d5" * 32, agt_id, role=None, powers=["memory.read", "talk.turn.post"],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_admin_plain["id"],
    kind={"Delegate": {"ends": 7_500_000}},
)
d_admin_proven_talk_post = _mk_grant(
    "01" + "d6" * 32, agt_id, role=None, powers=["memory.read", "talk.turn.post", "web.provider_connect"],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_admin_explicit_talk["id"],
    kind={"Delegate": {"ends": 7_600_000}},
)
d_same_role_strips_unproven = _mk_grant(
    "01" + "d7" * 32, agt_id, role="member", powers=["web.provider_connect"],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_member_plain["id"],
    kind={"Delegate": {"ends": 7_700_000}},
)

# Regression 2: Delegate role="member" under parent role="delegate" must flatten role to None.
d_delegate_to_member = _mk_grant(
    "01" + "e1" * 32, agt_id, role="member", powers=[],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_delegate_plain["id"],
    kind={"Delegate": {"ends": 8_100_000}},
)
d_delegate_to_member_extra = _mk_grant(
    "01" + "e2" * 32, agt_id, role="member", powers=["web.fetch"],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_delegate_plain["id"],
    kind={"Delegate": {"ends": 8_200_000}},
)

# Regression 3: Delegate role="admin" under parent role="member" + explicit core powers
# ["memory.delete", "grant.give", "grant.role.assign"] must flatten role to None.
p_member_plus_core = _mk_grant(
    "01" + "c6" * 32, adm_id, role="member",
    powers=["memory.delete", "grant.give", "grant.role.assign"],
    reach="Vault", giver_id=o_id, parent_id=o_gid, kind="Ordinary",
)
d_member_plus_to_admin = _mk_grant(
    "01" + "e3" * 32, agt_id, role="admin", powers=[],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_member_plus_core["id"],
    kind={"Delegate": {"ends": 8_300_000}},
)
d_member_plus_to_admin_extra = _mk_grant(
    "01" + "e4" * 32, agt_id, role="admin", powers=["web.provider_connect"],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_member_plus_core["id"],
    kind={"Delegate": {"ends": 8_400_000}},
)

# Multi-hop & narrowed-parent same-role regressions:
p_mid_member_under_delegate = _mk_grant(
    "01" + "c7" * 32, adm_id, role="member", powers=[],
    reach="Vault", giver_id=adm_id, parent_id=p_delegate_plain["id"],
    kind={"Delegate": {"ends": 9_500_000}},
)
d_multihop_member = _mk_grant(
    "01" + "e5" * 32, agt_id, role="member", powers=[],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_mid_member_under_delegate["id"],
    kind={"Delegate": {"ends": 8_500_000}},
)
p_member_narrowed_pack = _mk_grant(
    "01" + "c8" * 32, adm_id, role="member", powers=[],
    reach="Vault", giver_id=o_id, parent_id=o_gid, kind="Ordinary",
    narrowings=[{"at": {"At": p_old}, "removes": ["talk.turn.post"]}],
)
d_narrowed_same_role = _mk_grant(
    "01" + "e6" * 32, agt_id, role="member", powers=[],
    reach={"At": p_old}, giver_id=adm_id, parent_id=p_member_narrowed_pack["id"],
    kind={"Delegate": {"ends": 8_600_000}},
)

fv_reg = FakeVault(
    o_id,
    o_gid,
    [
        (owner_root, "Standing"),
        (p_member_plain, "Standing"),
        (p_guest_plain, "Standing"),
        (p_delegate_plain, "Standing"),
        (p_admin_plain, "Standing"),
        (p_admin_explicit_talk, "Standing"),
        (p_member_plus_core, "Standing"),
        (p_mid_member_under_delegate, "Standing"),
        (p_member_narrowed_pack, "Standing"),
        (d_member_web_connect, "Standing"),
        (d_member_only_unproven, "Standing"),
        (d_guest_web_fetch, "Standing"),
        (d_delegate_web_fetch, "Standing"),
        (d_admin_talk_post, "Standing"),
        (d_admin_proven_talk_post, "Standing"),
        (d_same_role_strips_unproven, "Standing"),
        (d_delegate_to_member, "Standing"),
        (d_delegate_to_member_extra, "Standing"),
        (d_member_plus_to_admin, "Standing"),
        (d_member_plus_to_admin_extra, "Standing"),
        (d_multihop_member, "Standing"),
        (d_narrowed_same_role, "Standing"),
    ],
)
reg_map = rehome_grants.copy_grants(fv_reg.call, o_id, [agt_id], p_old, p_new)
reg_by_id = {g["id"]: g for g, _ in fv_reg.grants}

assert d_member_only_unproven["id"] not in reg_map, (
    "Delegate holding only unproven pack power under member parent must be skipped"
)
expected_reg_ids = {
    d_member_web_connect["id"],
    d_guest_web_fetch["id"],
    d_delegate_web_fetch["id"],
    d_admin_talk_post["id"],
    d_admin_proven_talk_post["id"],
    d_same_role_strips_unproven["id"],
    d_delegate_to_member["id"],
    d_delegate_to_member_extra["id"],
    d_member_plus_to_admin["id"],
    d_member_plus_to_admin_extra["id"],
    d_multihop_member["id"],
    d_narrowed_same_role["id"],
}
assert set(reg_map.keys()) == expected_reg_ids, f"unexpected reg_map keys: {set(reg_map.keys())}"

for gid, label in [
    (d_member_web_connect["id"], "web.provider_connect under member"),
    (d_guest_web_fetch["id"], "web.fetch under guest"),
    (d_delegate_web_fetch["id"], "web.fetch under delegate"),
    (d_admin_talk_post["id"], "talk.turn.post under admin(powers=[])"),
]:
    g_out = reg_by_id[reg_map[gid]]
    assert g_out["role"] is None, f"{label}: unexpected role {g_out['role']}"
    assert g_out["powers"] == ["memory.read"], f"{label}: leaked unproven pack power {g_out['powers']}"

g_proven = reg_by_id[reg_map[d_admin_proven_talk_post["id"]]]
assert g_proven["role"] is None
assert g_proven["powers"] == ["memory.read", "talk.turn.post"], (
    f"proven explicit pack power on parent should pass while unproven drops: {g_proven['powers']}"
)

g_same_role = reg_by_id[reg_map[d_same_role_strips_unproven["id"]]]
assert g_same_role["role"] == "member", f"un-narrowed same-role delegate should keep role: {g_same_role}"
assert g_same_role["powers"] == [], f"unproven pack power must drop on same-role delegate: {g_same_role['powers']}"

for gid, label in [
    (d_delegate_to_member["id"], "delegate->member"),
    (d_delegate_to_member_extra["id"], "delegate->member+web.fetch"),
    (d_multihop_member["id"], "delegate->member->member multihop"),
    (d_narrowed_same_role["id"], "narrowed member->member"),
]:
    g_out = reg_by_id[reg_map[gid]]
    assert g_out["role"] is None, f"{label}: must flatten role to None, got {g_out['role']}"
    assert g_out["powers"] == ["memory.read", "memory.write"], f"{label}: got {g_out['powers']}"

for gid, label in [
    (d_member_plus_to_admin["id"], "member+core->admin"),
    (d_member_plus_to_admin_extra["id"], "member+core->admin+web.provider_connect"),
]:
    g_out = reg_by_id[reg_map[gid]]
    assert g_out["role"] is None, f"{label}: must flatten role to None, got {g_out['role']}"
    assert g_out["powers"] == [
        "grant.give",
        "grant.role.assign",
        "memory.delete",
        "memory.read",
        "memory.write",
    ], f"{label}: got {g_out['powers']}"

# Randomized property suite (200 trials): fail-closed soundness (never wider under any pack
# RolePreset model), exact role/power/expiry/maxima matching, multiplicity, and idempotency!
rng = random.Random(20261222)
ALL_POWERS = [
    "memory.read",
    "memory.write",
    "memory.delete",
    "grant.give",
    "grant.role.assign",
    "talk.wake.read",
    "talk.wake.take",
    "talk.turn.post",
    "web.fetch",
    "web.search",
    "web.provider_connect",
]
NON_OWNER_ROLES = ["guest", "delegate", "member", "admin"]
HOLDERS = ["01" + f"{i:064x}" for i in range(10, 14)]
PACK_PRESET_MODELS = [
    {},
    {
        "admin": {"web.provider_connect", "web.fetch", "web.search", "talk.turn.post"},
        "member": {"web.fetch", "web.search", "talk.turn.post"},
        "delegate": set(),
        "guest": set(),
    },
    {
        "admin": {"preset.admin_only"},
        "member": {"preset.member_only"},
        "delegate": {"preset.delegate_only"},
        "guest": {"preset.guest_only"},
    },
]


def _oracle_parse_kind(kind):
    if kind == "Ordinary":
        return ("Ordinary", None, False, False)
    (variant, body), = kind.items()
    if variant == "OrdinaryEnding":
        end = None if body["end"] == "Never" else body["end"]["At"]
        return ("OrdinaryEnding", end, False, False)
    if variant == "Delegate":
        return ("Delegate", body["ends"], True, False)
    if variant == "DelegateEnding":
        end = None if body["end"] == "Never" else body["end"]["At"]
        return ("DelegateEnding", end, True, False)
    if variant == "Proposal":
        end = None if body["end"] == "Never" else body["end"]["At"]
        return ("Proposal", end, False, True)
    raise AssertionError(f"unexpected kind {kind!r}")


def _oracle_build_kind(family: str, end_ms: int | None):
    if family == "Ordinary":
        return {"OrdinaryEnding": {"end": {"At": end_ms}}} if end_ms is not None else "Ordinary"
    if family == "OrdinaryEnding":
        return {"OrdinaryEnding": {"end": {"At": end_ms} if end_ms is not None else "Never"}}
    if family == "Delegate":
        return {"Delegate": {"ends": end_ms}}
    if family == "DelegateEnding":
        return {"DelegateEnding": {"end": {"At": end_ms} if end_ms is not None else "Never"}}
    if family == "Proposal":
        return {"Proposal": {"end": {"At": end_ms} if end_ms is not None else "Never"}}
    raise AssertionError(f"unexpected family {family!r}")


def _oracle_removed(grant: dict) -> set[str]:
    removed: set[str] = set()
    for n in grant["narrowings"]:
        if n["at"] == "Vault" or n["at"] == {"At": p_old}:
            removed.update(n["removes"])
    return removed


def _oracle_min_end(a: int | None, b: int | None) -> int | None:
    if a is None:
        return b
    if b is None:
        return a
    return a if a <= b else b


def oracle_fail_closed(grant: dict, entries_by_id: dict):
    # Fail-closed oracle: returns (exp_role, exp_core_powers, exp_kind, exp_maxima) or None.
    family, eff_end, is_delegate, _ = _oracle_parse_kind(grant["kind"])
    own_removed = _oracle_removed(grant)
    role_preserved = grant["role"] if not own_removed else None
    base = set(grant["powers"])
    if grant["role"] is not None:
        base |= set(ROLE_TABLE[grant["role"]])
    core_powers = base - own_removed
    eff_maxima = dict(grant["line_maxima"])

    if is_delegate:
        pid = grant["parent"]
        seen = {grant["id"]}
        depth = 0
        while pid is not None:
            if depth >= 8 or pid in seen or pid not in entries_by_id:
                return None
            seen.add(pid)
            pg, pst = entries_by_id[pid]
            if pst != "Standing":
                return None
            _, p_end, p_is_del, p_is_prop = _oracle_parse_kind(pg["kind"])
            if p_is_prop or pg["reach"] not in ("Vault", {"At": p_old}):
                return None
            if pg["role"] == "owner" and pg["reach"] == "Vault" and pg["kind"] == "Ordinary":
                break
            eff_end = _oracle_min_end(eff_end, p_end)
            for lk, lv in pg["line_maxima"].items():
                eff_maxima[lk] = min(eff_maxima[lk], lv) if lk in eff_maxima else lv
            p_removed = _oracle_removed(pg)
            p_base = set(pg["powers"])
            if pg["role"] is not None:
                p_base |= set(ROLE_TABLE[pg["role"]])
            p_core = p_base - p_removed
            core_powers &= p_core
            if p_removed or pg["role"] != role_preserved:
                role_preserved = None
            if p_is_del:
                pid = pg["parent"]
                depth += 1
            else:
                break

    if role_preserved is None and not core_powers:
        return None
    return (role_preserved, core_powers, _oracle_build_kind(family, eff_end), eff_maxima)


def live_powers_under_presets(
    grant: dict, entries_by_id: dict, presets: dict[str, set[str]], depth: int = 0
) -> set[str] | None:
    # Exact Gate semantics at At(old) for arbitrary pack RolePreset map (None = universal owner).
    if grant["role"] == "owner" and grant["reach"] == "Vault" and grant["kind"] == "Ordinary":
        return None
    removed = _oracle_removed(grant)
    base = set(grant["powers"])
    if grant["role"] is not None:
        base |= set(ROLE_TABLE[grant["role"]]) | set(presets.get(grant["role"], ()))
    eff = base - removed
    _, _, is_delegate, _ = _oracle_parse_kind(grant["kind"])
    if is_delegate:
        if depth >= 8:
            return set()
        pid = grant["parent"]
        if pid not in entries_by_id or entries_by_id[pid][1] != "Standing":
            return set()
        pg = entries_by_id[pid][0]
        _, _, _, p_is_prop = _oracle_parse_kind(pg["kind"])
        if p_is_prop or pg["reach"] not in ("Vault", {"At": p_old}):
            return set()
        p_eff = live_powers_under_presets(pg, entries_by_id, presets, depth + 1)
        if p_eff is not None:
            eff &= p_eff
    return eff


for trial in range(200):
    grants = [(owner_root, "Standing")]
    selected = rng.sample(HOLDERS, rng.randint(1, 3))

    # Build 2..3 non-owner potential parent Grants (including occasional multi-hop Delegates).
    parent_pool = [owner_root]
    for pk in range(rng.randint(2, 3)):
        p_role = rng.choice([None, *NON_OWNER_ROLES])
        p_powers = sorted(rng.sample(ALL_POWERS, rng.randint(0 if p_role else 1, 3)))
        p_reach = rng.choice(["Vault", {"At": p_old}, {"At": p_old}, {"At": p_other}])
        p_state = rng.choice(["Standing", "Standing", "Standing", "Ended"])
        p_kind_choice = rng.choice(["Ordinary", "OrdinaryEnding", "Delegate"])
        if p_kind_choice == "Ordinary":
            p_kind = "Ordinary"
            p_parent = owner_root
        elif p_kind_choice == "OrdinaryEnding":
            p_kind = {"OrdinaryEnding": {"end": rng.choice(["Never", {"At": 10_000 + rng.randint(1, 5000)}])}}
            p_parent = owner_root
        else:
            p_kind = {"Delegate": {"ends": 10_000 + rng.randint(1, 5000)}}
            p_parent = rng.choice(parent_pool)
        p_narrowings = []
        if rng.random() < 0.35:
            p_narrowings.append(
                {
                    "at": rng.choice(["Vault", {"At": p_old}, {"At": p_other}]),
                    "removes": sorted(rng.sample(ALL_POWERS, rng.randint(1, 2))),
                }
            )
        p_maxima = {}
        if rng.random() < 0.3:
            p_maxima[line_a] = rng.choice([25, 100, 400])
        pg = {
            "id": f"01{trial:016x}{pk + 1000:048x}",
            "holder": {"kind": "Person", "id": adm_id},
            "role": p_role,
            "powers": p_powers,
            "reach": p_reach,
            "giver": {"Person": p_parent["holder"]["id"]},
            "parent": p_parent["id"],
            "kind": p_kind,
            "line_maxima": p_maxima,
            "narrowings": p_narrowings,
        }
        grants.append((pg, p_state))
        parent_pool.append(pg)

    for k in range(rng.randint(1, 8)):
        h = rng.choice(HOLDERS)
        reach = rng.choice([{"At": p_old}, {"At": p_old}, {"At": p_other}, "Vault"])
        state = rng.choice(["Standing", "Standing", "Standing", "Ended"])
        kind_choice = rng.choice(["Ordinary", "OrdinaryEnding", "Delegate", "Delegate", "DelegateEnding", "Proposal"])
        if kind_choice == "Proposal":
            role = None
            powers = sorted(rng.sample(ALL_POWERS, rng.randint(1, 3)))
            kind = {"Proposal": {"end": rng.choice(["Never", {"At": 10_000 + rng.randint(1, 5000)}])}}
            parent_g = owner_root
        else:
            role = rng.choice([None, None, *NON_OWNER_ROLES])
            powers = sorted(rng.sample(ALL_POWERS, rng.randint(0 if role else 1, 3)))
            if kind_choice == "Ordinary":
                kind = "Ordinary"
                parent_g = owner_root
            elif kind_choice == "OrdinaryEnding":
                kind = {"OrdinaryEnding": {"end": rng.choice(["Never", {"At": 10_000 + rng.randint(1, 5000)}])}}
                parent_g = owner_root
            elif kind_choice == "Delegate":
                kind = {"Delegate": {"ends": 10_000 + rng.randint(1, 5000)}}
                parent_g = rng.choice(parent_pool[1:]) if rng.random() < 0.75 else owner_root
            else:
                kind = {"DelegateEnding": {"end": rng.choice(["Never", {"At": 10_000 + rng.randint(1, 5000)}])}}
                parent_g = rng.choice(parent_pool[1:]) if rng.random() < 0.75 else owner_root
        narrowings = []
        if rng.random() < 0.35:
            narrowings.append(
                {
                    "at": rng.choice(["Vault", {"At": p_old}, {"At": p_other}]),
                    "removes": sorted(rng.sample(ALL_POWERS, rng.randint(1, 2))),
                }
            )
        maxima = {}
        if rng.random() < 0.3:
            maxima[line_a] = rng.choice([0, 50, 500])
        g = {
            "id": f"01{trial:016x}{k:048x}",
            "holder": {"kind": "Person", "id": h},
            "role": role,
            "powers": powers,
            "reach": reach,
            "giver": {"Person": parent_g["holder"]["id"]},
            "parent": parent_g["id"],
            "kind": kind,
            "line_maxima": maxima,
            "narrowings": narrowings,
        }
        grants.append((g, state))
        if rng.random() < 0.25:
            twin = copy.deepcopy(g)
            twin["id"] = f"01{trial:016x}{k + 100:048x}"
            grants.append((twin, state))

    fv_t = FakeVault(o_id, o_gid, grants)
    m1 = rehome_grants.copy_grants(fv_t.call, o_id, selected, p_old, p_new)
    m2 = rehome_grants.copy_grants(fv_t.call, o_id, selected, p_old, p_new)
    assert set(m1.keys()) == set(m2.keys())
    assert set(m1.values()) == set(m2.values())

    by_id_t = {g["id"]: (g, s) for g, s in fv_t.grants}
    expected_plans = {}
    for g, s in grants:
        if s == "Standing" and g["holder"]["id"] in selected and g["reach"] == {"At": p_old}:
            plan = oracle_fail_closed(g, by_id_t)
            if plan is not None:
                expected_plans[g["id"]] = (g, plan)

    assert set(m1.keys()) == set(expected_plans.keys()), f"trial {trial} keys mismatch"
    assert len(set(m1.values())) == len(m1)
    for src_id, (src, (exp_role, exp_core, exp_kind, exp_maxima)) in expected_plans.items():
        dst, dst_st = by_id_t[m1[src_id]]
        assert dst_st == "Standing" and dst["reach"] == {"At": p_new}
        assert dst["holder"] == src["holder"]
        assert dst["role"] == exp_role, f"trial {trial}: role {dst['role']!r} != {exp_role!r}"
        assert set(dst["powers"]).issubset(exp_core), (
            f"trial {trial}: unproven explicit power in {dst['powers']} vs {exp_core}"
        )
        dst_core = set(dst["powers"]) | (set(ROLE_TABLE[dst["role"]]) if dst["role"] else set())
        assert dst_core.issubset(exp_core), f"trial {trial}: widened {dst_core} > {exp_core}"
        assert dst_core == exp_core, f"trial {trial}: mismatch {dst_core} != {exp_core}"
        for presets in PACK_PRESET_MODELS:
            src_full = live_powers_under_presets(src, by_id_t, presets)
            assert src_full is not None
            dst_full = set(dst["powers"]) | (
                (set(ROLE_TABLE[dst["role"]]) | set(presets.get(dst["role"], ())))
                if dst["role"]
                else set()
            )
            assert dst_full.issubset(src_full), (
                f"trial {trial}: widened under pack presets {presets!r}: {dst_full} > {src_full}"
            )
        assert dst["line_maxima"] == exp_maxima, f"trial {trial}: maxima {dst['line_maxima']} != {exp_maxima}"
        assert dst["kind"] == exp_kind, f"trial {trial}: kind {dst['kind']} != {exp_kind}"

print("phase 4 green: narrowings, delegation bounds, setting expiry, root rejection and 200 property trials verified")
PY

echo "resident grant transfer green"
