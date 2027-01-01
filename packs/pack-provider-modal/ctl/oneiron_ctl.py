"""The control app of the pack `provider.modal`: the one address the pack asks in a Modal workspace.

Modal has no HTTP interface to its sandboxes, so the Owner deploys this file to each workspace (`modal deploy
oneiron_ctl.py`, SDK 1.7 or newer) and keeps the bearer token it checks as `ONEIRON_CTL_TOKEN` in the Modal secret
`oneiron-ctl-token`. The pack carries this same file and compares its digest with what `GET /v1/version` answers.

Nine fixed routes and no other. One container takes one request at a time, so no two creates race for the volume cap.
What was asked is written down before Modal is asked for it: a key makes one sandbox, and a refusal of a key is final.
"""
import base64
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
MIB = 1 << 20
CAP_BYTES = 1 << 40  # A workspace's volumes stay strictly under it: 2**40 - 1 fits and 2**40 does not.
CAP_MIB = CAP_BYTES // MIB - 1
SCRATCH = "oneiron-scratch-"

# The longest one call can hold a container: its start, the call, and the wait for another one.
START_S, CALL_S, LINGER_S = 30, 60, 2
WALK_S = 20  # of a call, for reading the sizes of volumes
SIZE_FRESH_S = 3600
OUT_MAX = 256 * 1024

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

# One command: once for an id, its output in a file, and its end in another that appears whole.
RUN = """
d=/tmp/.oneiron/$1; t=$2; w=$3; shift 3
mkdir -p /tmp/.oneiron && mkdir "$d" || exit 0
date +%s%3N > "$d/from"
( cd "${w:-.}" && exec timeout -k 5 "$t" "$@" ) > "$d/out" 2>&1 < /dev/null
echo "$? $(date +%s%3N)" > "$d/end.new" && mv "$d/end.new" "$d/end"
"""
READ = """
d=/tmp/.oneiron/$1
[ -f "$d/out" ] || { echo none; exit 0; }
echo "from $(cat "$d/from")"
[ -f "$d/end" ] && echo "end $(cat "$d/end")"
echo "size $(stat -c %s "$d/out")"
echo "data $(tail -c +$(($2 + 1)) "$d/out" | head -c "$3" | base64 -w0)"
"""

app = modal.App("oneiron-ctl")
image = modal.Image.debian_slim(python_version="3.12").pip_install("fastapi==0.115.6", "blake3==1.0.5")
BOXES = {
    "": modal.Image.debian_slim(python_version="3.12"),
    "rust-1.93": modal.Image.from_registry("rust:1.93-bookworm"),
}
kept = modal.Dict.from_name("oneiron-ctl", create_if_missing=True)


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
    }
    if status.state.value == "terminated":
        seen.update(reason=status.termination_reason_name or "unknown", ended_at=written(status.since))
        row and kept.put("s:" + key, {**row, "id": seen["id"], "ended": seen})
    elif row and not row.get("id"):
        kept.put("s:" + key, {**row, "id": seen["id"]})
    return seen


def checked(body):
    need(isinstance(body, dict), "body")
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
        need(whole(volume.get("growth_mib"), 1, CAP_MIB), "volumes.growth_mib")
    for field in ("name", "path"):
        need(len({volume[field] for volume in body["volumes"]}) == len(body["volumes"]), "volumes." + field)
    try:
        read_time(body["accept_by"])
    except (KeyError, TypeError, ValueError):
        need(False, "accept_by")


def check_cap(volumes, growth_mib):
    """Strictly under the cap, with every volume at the most it was seen at or may grow to."""
    if any(volume["size_mib"] is None for volume in volumes):
        raise Refused(409, "volumes_unread")
    total = sum(max(volume["size_mib"], volume["peak_mib"]) for volume in volumes) * MIB + growth_mib * MIB
    if total >= CAP_BYTES:
        raise Refused(409, "volume_cap", total_mib=total // MIB, cap_mib=CAP_MIB)


def create(body):
    checked(body)
    key, digest = body["key"], digest_of(body)
    row = {"digest": digest, "vault": body["vault"], "asked_at": written(now()), "cpu": body["cpu"],
           "memory_mib": body["memory_mib"], "gpu": body["gpu"], "timeout_s": body["timeout_s"],
           "idle_timeout_s": body["idle_timeout_s"], "volumes": [volume["name"] for volume in body["volumes"]]}
    if not kept.put("s:" + key, row, skip_if_exists=True):
        before = kept.get("s:" + key)
        if before["digest"] != digest:
            raise Refused(409, "key_conflict")
        if before.get("refused"):
            status, said = before["refused"]
            raise Refused(status, said["error"], **{k: v for k, v in said.items() if k != "error"})
        return {**described(key), "created": False}
    try:
        made = make(key, body)
    except Refused as refused:
        kept.put("s:" + key, {**row, "refused": [refused.status, refused.body]})
        raise
    kept.put("s:" + key, {**row, "id": made.object_id})
    return {"id": made.object_id, "tags": {VAULT: body["vault"], LEASE: key}, "state": "created",
            "created_at": row["asked_at"], "created": True}


def make(key, body):
    """The one paid call, with every bound in it. It raises `Refused` only when nothing was made."""
    if body["volumes"]:
        standing = volumes_seen(time.monotonic() + WALK_S)
        names = {volume["name"] for volume in standing}
        if any(volume["name"] in names for volume in body["volumes"]):
            raise Refused(409, "volume_exists")
        check_cap(standing, sum(volume["growth_mib"] for volume in body["volumes"]))
    # A create that comes late would end after the moment its price was made for.
    if now() > read_time(body["accept_by"]):
        raise Refused(409, "too_late")
    for volume in body["volumes"]:
        kept.put("v:" + volume["name"], {"vault": body["vault"], "lease": key, "peak_mib": volume["growth_mib"],
                                         "size_mib": 0, "sized_at": written(now())})
    cores = body["cpu"] / 2
    try:
        return modal.Sandbox.create(
            "sleep", "infinity",
            name=key,
            tags={VAULT: body["vault"], LEASE: key},
            image=BOXES[body["image"]],
            # The limit is the request: what it may use is what it was priced at.
            cpu=(cores, cores),
            memory=(body["memory_mib"], body["memory_mib"]),
            gpu=GPUS[body["gpu"]] if body["gpu"] else None,
            timeout=body["timeout_s"],
            idle_timeout=body["idle_timeout_s"],
            volumes={v["path"]: modal.Volume.from_name(v["name"], create_if_missing=True) for v in body["volumes"]},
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
    if kept.put(name, digest, skip_if_exists=True):
        sandbox.exec("bash", "-c", RUN, "oneiron", body["exec"], str(body["timeout_s"]), body["cwd"], *command,
                     stdout=modal.stream_type.StreamType.DEVNULL, stderr=modal.stream_type.StreamType.DEVNULL,
                     timeout=body["timeout_s"] + 10)
    elif kept.get(name) != digest:
        raise Refused(409, "key_conflict")
    return {"exec": body["exec"], "state": "running"}


def read_exec(key, one, start, length):
    need(plain(one), "exec")
    need(start >= 0 and length >= 0, "from")
    length = min(length, OUT_MAX)
    asked = f"x:{key}:{one}" in kept
    process = standing(key).exec("bash", "-c", READ, "oneiron", one, str(start), str(length), timeout=CALL_S // 2)
    said = dict(line.partition(" ")[::2] for line in process.stdout.read().splitlines())
    if "data" not in said:
        # Asked for, and it has not written its first line.
        if asked:
            return {"exec": one, "state": "running", "exit_code": None, "timed_out": False, "took_ms": None,
                    "out_len": 0, "out": "", "truncated": False}
        raise Refused(404, "not_found")
    size, got = int(said["size"]), len(base64.b64decode(said["data"]))
    code, ended = map(int, said["end"].split()) if "end" in said else (None, None)
    return {"exec": one, "state": "running" if code is None else "ended", "exit_code": code,
            "timed_out": code in (124, 137), "took_ms": None if ended is None else ended - int(said["from"]),
            "out_len": max(size, start + got), "out": said["data"], "truncated": start + got < size}


# ---- Volumes ----


def volumes_seen(until):
    """Every volume with its size. Modal names none, so the files are added up, and the sum is kept for an hour."""
    rows = {name[2:]: row for name, row in kept.items() if name.startswith("v:")}
    mounted = {volume for name, row in kept.items() if name.startswith("s:") and not row.get("refused")
               and not row.get("ended") for volume in row["volumes"]}
    seen = []
    for volume in modal.Volume.objects.list():
        name, row = volume.name, rows.get(volume.name, {})
        ours = bool(row.get("lease")) and name.startswith(SCRATCH)
        fresh = row.get("sized_at") and now() - read_time(row["sized_at"]) < timedelta(seconds=SIZE_FRESH_S)
        if not fresh or name in mounted:
            size = walked(volume, until)
            if size is not None:
                row = {**row, "size_mib": size[0], "last_used_at": size[1], "sized_at": written(now())}
                kept.put("v:" + name, row)
        seen.append({
            "name": name, "scratch": ours, "mounted": name in mounted if ours else None,
            "tags": {VAULT: row["vault"], LEASE: row["lease"]} if ours else {},
            "size_mib": row.get("size_mib"), "peak_mib": row.get("peak_mib", 0), "sized_at": row.get("sized_at"),
            "created_at": written(volume.info().created_at), "last_used_at": row.get("last_used_at"),
        })
    return seen


def walked(volume, until):
    """The MiB its files take, rounded up, and its last write; `None` when the time for it ran out."""
    total, last = 0, None
    for entry in volume.iterdir("/", recursive=True):
        if time.monotonic() > until:
            return None
        total, last = total + entry.size, max(last or 0, entry.mtime)
    return -(-total // MIB), written(datetime.fromtimestamp(last, timezone.utc)) if last else None


def delete_volume(name):
    need(plain(name), "name")
    row = kept.get("v:" + name) or {}
    if not name.startswith(SCRATCH) or not row.get("lease"):
        raise Refused(403, "not_scratch")
    lease = described(row["lease"])
    if lease and lease["state"] not in ("terminated", "refused"):
        raise Refused(409, "mounted")
    modal.Volume.objects.delete(name, allow_missing=True)
    kept.pop("v:" + name, None)
    return {"state": "deleted"}


# ---- The meter ----


def spent(start, through):
    """What each lease cost until `through`, by whole days and then whole hours."""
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
    # Modal certifies no moment; it asks for a buffer behind the end of a report. This is the hour before the last whole.
    through = max(month, at.replace(minute=0, second=0, microsecond=0) - timedelta(hours=1))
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
    costs = spent(start, through)
    volumes = volumes_seen(time.monotonic() + WALK_S)
    summary = modal.Workspace.from_context().billing.summary()
    return {
        "workspace": workspace(), "as_of": written(at),
        "cycle": {"start": written(month), "end": written(following)},
        "billing": {
            "metered_usd": format(summary.metered_cost, "f"),
            "credits_applied_usd": format(max(summary.metered_cost - summary.billed_cost, Decimal(0)), "f"),
            "billed_usd": format(max(summary.billed_cost, Decimal(0)), "f"),
            "through": written(through),
        },
        "by_lease": [{LEASE: lease, "cost_usd": format(costs.get(lease, Decimal(0)), "f"), "ended_at": leases.get(lease)}
                     for lease in sorted(leases.keys() | costs.keys())],
        "sandboxes": sandboxes, "volumes": volumes,
        "whole": all(volume["size_mib"] is not None for volume in volumes),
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
    def end_volume(name: str):
        return delete_volume(name)

    return web
