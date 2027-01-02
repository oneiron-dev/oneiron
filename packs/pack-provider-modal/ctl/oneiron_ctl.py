"""The control app of the pack `provider.modal`: the one address the pack asks in a Modal workspace.

Modal has no HTTP interface to its sandboxes, so the Owner deploys this file to each workspace (`modal deploy
oneiron_ctl.py`, SDK 1.7 or newer) and keeps the bearer token it checks as `ONEIRON_CTL_TOKEN` in the Modal secret
`oneiron-ctl-token`. The pack carries this same file and compares its digest with what `GET /v1/version` answers.

Nine fixed routes and no other. One container takes one request at a time, so no two creates race for the volume cap.
What was asked is written down before Modal is asked for it: a key makes one sandbox, and a refusal of a key is final.

What it keeps in its Dict, by the first letter of the key:
  s:<lease>         the create of a lease: what was asked, its sandbox, its volumes by their ids, and how it ended
  p:<volume name>   bytes held for a volume that was asked for and is not confirmed yet
  v:<volume id>     a volume that this app made itself, by the id Modal gave it, and the bytes its box is held to
  z:<volume id>     the size of any volume, added up within the last hour
  x:<lease>:<command>   a command: its process, and its end
The output of a command stands in a Dict of its own, so that no reading of the first one carries it.
"""
import hashlib
import hmac
import json
import os
import re
import time
from datetime import datetime, timedelta, timezone
from decimal import Decimal
from pathlib import Path

import modal

API_VERSION = 1
VAULT, LEASE = "oneiron-vault", "oneiron-lease"
CAP_BYTES = 1 << 40  # A workspace's volumes stay strictly under it: 2**40 - 1 fits and 2**40 does not.
SCRATCH = "oneiron-scratch-"
ENDED = ("terminated", "refused")

# The longest one call can hold a container: its start, the call, and the wait for another one.
START_S, CALL_S, LINGER_S = 30, 60, 2
WALK_S = 20  # of a call, for reading the sizes of volumes
SIZE_FRESH_S = 3600
OUT_MAX = 256 * 1024  # of a command's output, in one answer
OUT_KEPT = 4 << 20  # of a command's output, in all: what comes after it is dropped

# Modal's price page of 2 Jan 2027, in dollars an hour. A sandbox costs three times the base rate; one core is two vCPUs.
TARIFF = {
    "tariff": "modal-2027-01",
    "dated": "2027-01-02",
    "currency": "USD",
    "quantum_s": 1,
    "cpu_per_vcpu_hour_usd": "0.070956",
    "ram_per_gib_hour_usd": "0.024012",
    "gpu_per_hour_usd": {
        "t4": "1.620000", "l4": "2.224800", "a10g": "2.970000", "l40s": "5.972400",
        "a100": "6.566400", "h100": "12.873600", "h200": "14.968800", "b200": "22.474800",
    },
    "control_app_per_container_hour_usd": "0.0500",
    "control_app_bound_s_per_call": START_S + CALL_S + LINGER_S,
}
GPUS = {
    "t4": "T4", "l4": "L4", "a10g": "A10", "l40s": "L40S",
    "a100": "A100-40GB", "h100": "H100", "h200": "H200", "b200": "B200",
}

# The main process of a sandbox with volumes: Modal holds a volume to no size, so this ends the sandbox once one holds
# more than it was made for, or can not be read. Its arguments are paths and bytes, in pairs.
WATCH = """
while :; do
  for (( i = 1; i < $#; i += 2 )); do
    most=$((i + 1))
    used=$(du -sb -- "${!i}" 2> /dev/null | cut -f1)
    [ -n "$used" ] && [ "$used" -le "${!most}" ] || exit 3
  done
  sleep 1
done
"""
# One command: what it writes goes to the one stream, and the moments of its start and its end to the other.
RUN = """
w=$1; t=$2; shift 2
date +%s%3N >&2
( cd "${w:-.}" && exec timeout -k 5 "$t" "$@" ) 2>&1 < /dev/null
code=$?
date +%s%3N >&2
exit $code
"""

app = modal.App("oneiron-ctl")
image = modal.Image.debian_slim(python_version="3.12").pip_install("fastapi==0.115.6", "blake3==1.0.5")
BOXES = {
    "": modal.Image.debian_slim(python_version="3.12"),
    "rust-1.93": modal.Image.from_registry("rust:1.93-bookworm"),
}
kept = modal.Dict.from_name("oneiron-ctl", create_if_missing=True)
outputs = modal.Dict.from_name("oneiron-ctl-out", create_if_missing=True)


@app.function(image=BOXES[""])
def image_plain():
    """Never called: a deploy builds the images of its functions, so that no create waits for a build."""


@app.function(image=BOXES["rust-1.93"])
def image_rust():
    """Never called, as `image_plain`."""


class Refused(Exception):
    """An answer that is no success: its status, its word and what belongs to it."""

    def __init__(self, status, word, **more):
        super().__init__(word)
        self.status, self.body = status, {"error": word, **more}


def now():
    return datetime.now(timezone.utc)


def written(at):
    return at.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z" if at else None


def read_time(text):
    at = datetime.fromisoformat(text)
    if at.tzinfo is None:
        raise ValueError("a time names its zone")
    return at.astimezone(timezone.utc)


def source_digest():
    """The digest of this file as the pack declares it."""
    from blake3 import blake3

    return "blake3:" + blake3(Path(__file__).read_bytes()).hexdigest()


def digest_of(body):
    return hashlib.sha256(json.dumps(body, sort_keys=True).encode()).hexdigest()


def need(holds, what):
    if not holds:
        raise Refused(400, "bad_request", field=what)


def plain(text, longest=63):
    return isinstance(text, str) and re.fullmatch(r"[a-z0-9][a-z0-9-]{0,%d}" % (longest - 1), text) is not None


def whole(number, least, most):
    return type(number) is int and least <= number <= most


# ---- Sandboxes ----


def sandbox_of(key, row):
    """The sandbox of a key: by the id written down, or by its name when the answer to its create was lost."""
    try:
        if row and row.get("id"):
            return modal.Sandbox.from_id(row["id"])
        return modal.Sandbox.from_name("oneiron-ctl", key, include_terminated=True)
    except modal.exception.NotFoundError:
        return None


def described(key):
    """What became of the create of a key. `None`: nothing is written of it and nothing of its name was found."""
    row = kept.get("s:" + key)
    if row and row.get("refused"):
        return {"state": "refused", "reason": row["refused"][1]["error"]}
    if row and row.get("ended"):
        return row["ended"]
    sandbox = sandbox_of(key, row)
    if sandbox is None:
        return {"state": "asked"} if row else None
    status = sandbox.status()
    seen = {
        "id": sandbox.object_id,
        "tags": {VAULT: row["vault"], LEASE: key} if row else sandbox.get_tags(),
        "state": status.state.value,
        "created_at": row["asked_at"] if row else None,
        "volumes": row["volumes"] if row else {},
    }
    if status.state.value == "terminated":
        seen.update(reason=status.termination_reason_name or "unknown", ended_at=written(status.since))
        row and kept.put("s:" + key, {**row, "id": seen["id"], "ended": seen})
    elif row and not row.get("id"):
        kept.put("s:" + key, {**row, "id": seen["id"]})
    return seen


def has_ended(key):
    """Whether the sandbox of a key is proved to hold nothing any more. That nobody knows of it proves nothing."""
    seen = described(key)
    return seen is not None and seen["state"] in ENDED


def checked(body):
    need(plain(body.get("key")), "key")
    need(plain(body.get("vault")), "vault")
    need(body.get("image") in BOXES, "image")
    need(whole(body.get("cpu"), 1, 128), "cpu")
    need(whole(body.get("memory_mib"), 128, 336 * 1024), "memory_mib")
    need("gpu" in body and (body["gpu"] is None or body["gpu"] in GPUS), "gpu")
    need(whole(body.get("timeout_s"), 1, 86_400), "timeout_s")
    need(whole(body.get("idle_timeout_s"), 1, 86_400), "idle_timeout_s")
    need(type(body.get("block_network")) is bool, "block_network")
    cidrs = body.get("cidr_allowlist")
    need(cidrs is None or (isinstance(cidrs, list) and cidrs and all(isinstance(c, str) for c in cidrs)), "cidr_allowlist")
    need(not (cidrs and body["block_network"]), "cidr_allowlist")
    need(isinstance(body.get("volumes"), list), "volumes")
    for volume in body["volumes"]:
        need(isinstance(volume, dict) and plain(volume.get("name")), "volumes.name")
        need(volume["name"].startswith(SCRATCH) and volume.get("create") is True, "volumes.create")
        need(re.fullmatch(r"(/[A-Za-z0-9._-]+)+", str(volume.get("path"))) is not None, "volumes.path")
        need(whole(volume.get("growth_bytes"), 1, CAP_BYTES - 1), "volumes.growth_bytes")
    for field in ("name", "path"):
        need(len({volume[field] for volume in body["volumes"]}) == len(body["volumes"]), "volumes." + field)
    need(whole(body.get("owner_cap_bytes"), 0, (1 << 64) - 1), "owner_cap_bytes")
    need(whole(body.get("margin_bytes"), 0, CAP_BYTES), "margin_bytes")
    pending = body.get("pending_bytes")
    need(isinstance(pending, dict), "pending_bytes")
    need(all(plain(name) and whole(size, 0, (1 << 64) - 1) for name, size in pending.items()), "pending_bytes")
    try:
        read_time(body["accept_by"])
    except (KeyError, TypeError, ValueError):
        need(False, "accept_by")


def check_cap(volumes, pending, growth, margin, owner_cap):
    """Strictly under the cap, with every volume at the most it was seen at or may grow to, what was asked for and is
    not confirmed, what is asked for now, and the margin. It is the same sum as the pack's own."""
    if any(volume["size_bytes"] is None for volume in volumes):
        raise Refused(409, "volumes_unread")
    cap = min(CAP_BYTES, owner_cap)
    total = sum(max(volume["size_bytes"], volume["max_bytes"]) for volume in volumes)
    total += sum(pending.values()) + growth + margin
    if total >= cap:
        raise Refused(409, "volume_cap", total_bytes=total, cap_bytes=cap)


def create(body):
    need(isinstance(body, dict), "body")
    # The pack speaks to one exact app. Another one does nothing for it, and writes nothing down.
    if body.get("expected_ctl_digest") != source_digest():
        raise Refused(409, "version_mismatch")
    checked(body)
    key, digest = body["key"], digest_of(body)
    row = {"digest": digest, "vault": body["vault"], "asked_at": written(now()), "cpu": body["cpu"],
           "memory_mib": body["memory_mib"], "gpu": body["gpu"], "timeout_s": body["timeout_s"],
           "idle_timeout_s": body["idle_timeout_s"], "volumes": {}}
    if not kept.put("s:" + key, row, skip_if_exists=True):
        before = kept.get("s:" + key)
        if before["digest"] != digest:
            raise Refused(409, "key_conflict")
        if before.get("refused"):
            status, said = before["refused"]
            raise Refused(status, said["error"], **{k: v for k, v in said.items() if k != "error"})
        return {**described(key), "created": False}
    try:
        reserve(key, body)
        make_volumes(key, row, body)
        made = make(key, row, body)
    except Refused as refused:
        kept.put("s:" + key, {**row, "refused": [refused.status, refused.body]})
        raise
    kept.put("s:" + key, {**row, "id": made.object_id})
    return {"id": made.object_id, "tags": {VAULT: body["vault"], LEASE: key}, "state": "created",
            "created_at": row["asked_at"], "volumes": row["volumes"], "created": True}


def reserve(key, body):
    """Holds the bytes of the volumes asked for, before they are counted and before one is made. A crash after this
    leaves them held. It raises `Refused`, and holds nothing, when they do not fit or the create comes too late."""
    asked, held = {volume["name"]: volume["growth_bytes"] for volume in body["volumes"]}, []
    try:
        for name, size in asked.items():
            if not kept.put("p:" + name, {"vault": body["vault"], "lease": key, "bytes": size}, skip_if_exists=True):
                raise Refused(409, "volume_exists")
            held.append(name)
        if asked:
            standing = volumes_seen(time.monotonic() + WALK_S, fresh=True)
            if any(volume["name"] in asked for volume in standing):
                raise Refused(409, "volume_exists")
            # The vault's own list and this one, each name once: what either of them knows of is held.
            confirmed, pending = {volume["name"] for volume in standing if volume["scratch"]}, pending_seen(standing)
            for name, size in body["pending_bytes"].items():
                if name not in confirmed:
                    pending[name] = max(size, pending.get(name, 0))
            others = {name: size for name, size in pending.items() if name not in asked}
            check_cap(standing, others, sum(asked.values()), body["margin_bytes"], body["owner_cap_bytes"])
        # A create that comes late would end after the moment its price was made for.
        if now() > read_time(body["accept_by"]):
            raise Refused(409, "too_late")
    except Refused:
        for name in held:
            kept.pop("p:" + name, None)
        raise


def make_volumes(key, row, body):
    """Makes each volume, and only where none of its name stands. It is ours from the moment its id is written down,
    and is mounted and deleted by that id alone."""
    left = [volume["name"] for volume in body["volumes"]]
    for volume in body["volumes"]:
        name = volume["name"]
        try:
            modal.Volume.objects.create(name)
        except modal.exception.AlreadyExistsError:
            for unmade in left:
                kept.pop("p:" + unmade, None)
            raise Refused(409, "volume_exists") from None
        one = modal.Volume.from_name(name).hydrate().object_id
        kept.put("v:" + one, {"name": name, "vault": body["vault"], "lease": key, "max_bytes": volume["growth_bytes"]})
        row["volumes"][name] = one
        kept.put("s:" + key, row)
        kept.pop("p:" + name, None)
        left.remove(name)


def make(key, row, body):
    """The one paid call, with every bound in it. It raises `Refused` only when no sandbox was made."""
    held = [str(part) for volume in body["volumes"] for part in (volume["path"], volume["growth_bytes"])]
    cores = body["cpu"] / 2
    try:
        return modal.Sandbox.create(
            *(("bash", "-c", WATCH, "oneiron", *held) if held else ("sleep", "infinity")),
            name=key,
            tags={VAULT: body["vault"], LEASE: key},
            image=BOXES[body["image"]],
            # The limit is the request: what it may use is what it was priced at.
            cpu=(cores, cores),
            memory=(body["memory_mib"], body["memory_mib"]),
            gpu=GPUS[body["gpu"]] if body["gpu"] else None,
            timeout=body["timeout_s"],
            idle_timeout=body["idle_timeout_s"],
            volumes={v["path"]: modal.Volume.from_id(row["volumes"][v["name"]]) for v in body["volumes"]},
            block_network=body["block_network"],
            outbound_cidr_allowlist=body["cidr_allowlist"],
        )
    except modal.exception.ResourceExhaustedError:
        raise Refused(402, "usage_limit", message="Workspace usage limit reached") from None
    except modal.exception.InvalidError:
        raise Refused(400, "not_accepted") from None


def delete_sandbox(key):
    seen = described(key)
    if seen is None or "id" not in seen:
        raise Refused(404, "not_found")
    if seen["state"] != "terminated":
        if seen["tags"].get(LEASE) != key:
            raise Refused(403, "not_ours")
        modal.Sandbox.from_id(seen["id"]).terminate()
        seen = described(key)
    return seen


# ---- Commands ----


def standing(key):
    seen = described(key)
    if seen is None or "id" not in seen or seen["state"] == "terminated":
        raise Refused(404, "not_found")
    return modal.Sandbox.from_id(seen["id"])


def start_exec(key, body):
    need(isinstance(body, dict) and plain(body.get("exec")), "exec")
    command = body.get("command")
    need(isinstance(command, list) and command and all(isinstance(part, str) for part in command), "command")
    need(isinstance(body.get("cwd"), str), "cwd")
    need(whole(body.get("timeout_s"), 1, 86_400), "timeout_s")
    sandbox, digest = standing(key), digest_of(body)
    name = f"x:{key}:{body['exec']}"
    if kept.put(name, {"digest": digest}, skip_if_exists=True):
        process = sandbox.exec("bash", "-c", RUN, "oneiron", body["cwd"], str(body["timeout_s"]), *command,
                               timeout=body["timeout_s"] + 10, text=False)
        kept.put(name, {"digest": digest, "process": process.object_id})
    elif kept.get(name)["digest"] != digest:
        raise Refused(409, "key_conflict")
    return {"exec": body["exec"], "state": "running"}


def read_exec(key, one, start, length):
    """The state of a command and a stretch of its output. It starts nothing in the sandbox: it asks Modal for the
    process that was started, and keeps its end. While a command runs nothing of its output is served."""
    need(plain(one), "exec")
    need(start >= 0 and length >= 0, "from")
    name = f"{key}:{one}"
    row = kept.get("x:" + name)
    if row is None:
        raise Refused(404, "not_found")
    state = "ended" if row.get("end") else ended_exec(key, name, row)
    end = row.get("end") or {}
    out = outputs.get(name) if end else b""
    if out is None:
        state, end, out = "unknown", {}, b""
    part = out[start:start + min(length, OUT_MAX)]
    code = end.get("code")
    return {"exec": one, "state": state, "exit_code": code, "timed_out": code in (124, 137),
            "took_ms": end.get("took_ms"), "out_len": len(out), "out": part.hex(),
            "truncated": start + len(part) < len(out), "cut": end.get("cut", False)}


def ended_exec(key, name, row):
    """Writes down how a command ended, when it did. `unknown`: its start was not confirmed, or Modal no longer has
    it, which is so 600 seconds after its end and after the sandbox's own."""
    if not row.get("process"):
        return "unknown"
    try:
        process = standing(key).processes.get(row["process"], text=False)
        code = process.poll()
        if code is None:
            return "running"
        out = bytearray()
        for chunk in process.stdout:
            out += chunk
            if len(out) > OUT_KEPT:
                break
        times = process.stderr.read().split()
    except modal.exception.NotFoundError:
        return "unknown"
    took = int(times[1]) - int(times[0]) if len(times) == 2 and all(one.isdigit() for one in times) else None
    row["end"] = {"code": code, "took_ms": took, "cut": len(out) > OUT_KEPT}
    outputs.put(name, bytes(out[:OUT_KEPT]))
    kept.put("x:" + name, row)
    return "ended"


# ---- Volumes ----


def volumes_seen(until, fresh=False):
    """Every volume of the environment, by its id, with its size. Modal names none, so the files are added up. A sum is
    good for an hour, and for no time when a box holds the volume or a create is to be counted (`fresh`). One that can
    not be added up now has no size: an older sum is not taken for it."""
    rows = dict(kept.items())
    seen = []
    for volume in modal.Volume.objects.list():
        one, name = volume.object_id, volume.name
        row, size = rows.get("v:" + one) or {}, rows.get("z:" + one)
        ours = row.get("name") == name
        mounted = not has_ended(row["lease"]) if ours else None
        if fresh or mounted or not size or now() - read_time(size["sized_at"]) >= timedelta(seconds=SIZE_FRESH_S):
            size = walked(volume, until)
            if size is not None:
                kept.put("z:" + one, size)
        seen.append({
            "name": name, "incarnation": one, "scratch": ours, "mounted": mounted,
            "tags": {VAULT: row["vault"], LEASE: row["lease"]} if ours else {},
            "max_bytes": row["max_bytes"] if ours else 0,
            **(size or {"size_bytes": None, "sized_at": None, "last_used_at": None}),
            "created_at": written(volume.info().created_at),
        })
    return seen


def walked(volume, until):
    """The bytes of its files and its last write; `None` when they can not be read, or not in time."""
    total, last = 0, None
    try:
        for entry in volume.iterdir("/", recursive=True):
            if time.monotonic() > until:
                return None
            total, last = total + entry.size, max(last or 0, entry.mtime)
    except (modal.exception.Error, OSError):
        return None
    last = written(datetime.fromtimestamp(last, timezone.utc)) if last else None
    return {"size_bytes": total, "sized_at": written(now()), "last_used_at": last}


def pending_seen(standing):
    """The bytes held for volumes that are not confirmed, by name. They are let go when the volume stands under an id
    of ours, or when it is proved that none was made: its create was refused or its box ended, and no volume has the
    name. No time that passes lets them go."""
    listed, pending = {volume["name"]: volume for volume in standing}, {}
    for key, row in list(kept.items()):
        if key.startswith("p:"):
            volume = listed.get(key[2:])
            confirmed = volume is not None and volume["tags"].get(LEASE) == row["lease"]
            if confirmed or (volume is None and has_ended(row["lease"])):
                kept.pop(key, None)
            else:
                pending[key[2:]] = row["bytes"]
    return pending


def delete_volume(name, incarnation):
    """Deletes the one volume this app made under this id, once its box is proved to have ended."""
    need(plain(name), "name")
    need(isinstance(incarnation, str) and re.fullmatch(r"[A-Za-z0-9_-]{1,64}", incarnation) is not None, "incarnation")
    row = kept.get("v:" + incarnation)
    try:
        standing_one = modal.Volume.from_name(name).hydrate().object_id
    except modal.exception.NotFoundError:
        standing_one = None
    if standing_one not in (None, incarnation):
        raise Refused(409, "incarnation_mismatch")
    if not name.startswith(SCRATCH) or not row or row["name"] != name:
        raise Refused(403, "not_scratch")
    if standing_one:
        if not has_ended(row["lease"]):
            raise Refused(409, "mounted")
        # By its id: another volume that takes the name in between is not touched.
        modal.Volume.from_id(incarnation)._instance_delete()
    kept.pop("v:" + incarnation, None)
    kept.pop("z:" + incarnation, None)
    return {"state": "deleted"}


# ---- The meter ----


def spent(start, through):
    """What the report says each lease cost until `through`, by whole days and then whole hours."""
    billing, costs = modal.Workspace.from_context().billing, {}
    day = through.replace(hour=0, minute=0, second=0, microsecond=0)
    start = start.replace(hour=0, minute=0, second=0, microsecond=0)
    for first, last, resolution in ((start, day, "d"), (max(start, day), through, "h")):
        if first < last:
            for row in billing.report(start=first, end=last, resolution=resolution, tag_names=[LEASE]):
                lease = row.tags.get(LEASE)
                if lease:
                    costs[lease] = costs.get(lease, Decimal(0)) + row.cost
    return costs


def meter(since):
    at = now()
    month = at.replace(day=1, hour=0, minute=0, second=0, microsecond=0)
    following = (month + timedelta(days=32)).replace(day=1)
    # Where the report is cut off: Modal asks for a buffer behind its end. This is the hour before the last whole one.
    report_end = max(month, at.replace(minute=0, second=0, microsecond=0) - timedelta(hours=1))
    sandboxes, standing_keys = [], set()
    for sandbox in modal.Sandbox.list():
        tags = sandbox.get_tags()
        row = (kept.get("s:" + tags[LEASE]) if tags.get(LEASE) else None) or {}
        standing_keys.add(tags.get(LEASE))
        sandboxes.append({
            "id": sandbox.object_id, "tags": tags, "state": sandbox.status().state.value,
            "created_at": row.get("asked_at"), "last_exec_at": None,
            **{field: row.get(field) for field in ("cpu", "memory_mib", "gpu", "timeout_s", "idle_timeout_s")},
        })
    leases, start = {}, since
    for name, row in list(kept.items()):
        if name.startswith("s:") and not row.get("refused"):
            ended = row.get("ended") or (None if name[2:] in standing_keys else described(name[2:]))
            ended_at = ended.get("ended_at") if ended else None
            if ended_at is None or read_time(ended_at) >= since:
                leases[name[2:]] = ended_at
                start = min(start, read_time(row["asked_at"]))
    costs = spent(start, report_end)
    volumes = volumes_seen(time.monotonic() + WALK_S)
    summary = modal.Workspace.from_context().billing.summary()
    return {
        "workspace": workspace(), "as_of": written(at),
        "cycle": {"start": written(month), "end": written(following)},
        "billing": {
            "metered_usd": format(summary.metered_cost, "f"),
            "credits_applied_usd": format(max(summary.metered_cost - summary.billed_cost, Decimal(0)), "f"),
            "billed_usd": format(max(summary.billed_cost, Decimal(0)), "f"),
            "report_end": written(report_end),
            # The moment up to which Modal says that no charge will change. It says so of none.
            "through": None,
        },
        "by_lease": [{LEASE: lease, "cost_usd": format(costs.get(lease, Decimal(0)), "f"), "ended_at": leases.get(lease),
                      "final": False}
                     for lease in sorted(leases.keys() | costs.keys())],
        "sandboxes": sandboxes, "volumes": volumes, "pending_bytes": pending_seen(volumes),
        "whole": all(volume["size_bytes"] is not None for volume in volumes),
        "tariff": TARIFF["tariff"],
    }


def workspace():
    return modal.Workspace.from_context().hydrate().name


@app.function(
    image=image, secrets=[modal.Secret.from_name("oneiron-ctl-token")], cpu=(0.5, 0.5), memory=(512, 512),
    max_containers=1, scaledown_window=LINGER_S, timeout=CALL_S, startup_timeout=START_S,
)
@modal.asgi_app(label="oneiron-ctl-api")
def api():
    from fastapi import FastAPI, Request
    from fastapi.responses import JSONResponse

    token = os.environ["ONEIRON_CTL_TOKEN"]
    if not token:
        raise RuntimeError("the secret oneiron-ctl-token holds no token")
    expected, digest = ("Bearer " + token).encode(), source_digest()
    web = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)

    @web.middleware("http")
    async def only_the_vault(request: Request, answer):
        given = request.headers.get("authorization", "").encode()
        if not hmac.compare_digest(given, expected):
            return JSONResponse({"error": "unauthorized"}, status_code=401)
        return await answer(request)

    @web.exception_handler(Refused)
    def refused(_request: Request, why: Refused):
        return JSONResponse(why.body, status_code=why.status)

    @web.get("/v1/version")
    def version():
        return {"digest": digest, "tariff": TARIFF["tariff"], "api_version": API_VERSION, "workspace": workspace()}

    @web.get("/v1/tariff")
    def tariff():
        return TARIFF

    @web.get("/v1/meter")
    def read_meter(since: str):
        try:
            return meter(read_time(since))
        except ValueError:
            raise Refused(400, "bad_request", field="since") from None

    @web.post("/v1/sandboxes")
    def post_sandbox(body: dict):
        return create(body)

    @web.get("/v1/sandboxes/{key}")
    def get_sandbox(key: str):
        need(plain(key), "key")
        seen = described(key)
        if seen is None:
            raise Refused(404, "not_found")
        return seen

    @web.delete("/v1/sandboxes/{key}")
    def end_sandbox(key: str):
        need(plain(key), "key")
        return delete_sandbox(key)

    @web.post("/v1/sandboxes/{key}/exec", status_code=202)
    def post_exec(key: str, body: dict):
        need(plain(key), "key")
        return start_exec(key, body)

    @web.get("/v1/sandboxes/{key}/exec/{one}")
    def get_exec(key: str, one: str, request: Request):
        need(plain(key), "key")
        asked = request.query_params
        try:
            start, length = int(asked.get("from", 0)), int(asked.get("len", 8192))
        except ValueError:
            raise Refused(400, "bad_request", field="from") from None
        return read_exec(key, one, start, length)

    @web.delete("/v1/volumes/{name}")
    def end_volume(name: str, incarnation: str = ""):
        return delete_volume(name, incarnation)

    return web
