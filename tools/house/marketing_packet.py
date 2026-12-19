"""Host client for private Marketing handoff packets stored via the Artifacts door."""

import hashlib
import json
import os
import re
import subprocess
import sys

SLOT_RE = re.compile(r"\A[A-Za-z0-9][A-Za-z0-9_.-]*\Z")
ORIGIN_RE = re.compile(r"\A[A-Za-z0-9][A-Za-z0-9_.:-]*\Z")
SHA256_RE = re.compile(r"\A[0-9a-f]{64}\Z")
ID_HEX_RE = re.compile(r"\A[0-9a-f]{66}\Z")

INDEX_NAME = "index.json"
INDEX_MEDIA_TYPE = "application/json"
DEFAULT_MEDIA_TYPE = "application/octet-stream"
ENTITY_TABLE = "memory.entity"
MAX_NAME_BYTES = 512
MAX_MEDIA_TYPE_BYTES = 256

MANIFEST_KEYS = frozenset({"binding", "items"})
MANIFEST_ITEM_KEYS = frozenset({"source", "pin"})


class PacketError(ValueError):
    """Raised on any validation, verification, denial, or door error."""


def canonical_json(value) -> str:
    try:
        return json.dumps(
            value,
            ensure_ascii=False,
            allow_nan=False,
            sort_keys=True,
            separators=(",", ":"),
        )
    except (TypeError, ValueError, RecursionError) as exc:
        raise PacketError(f"cannot encode canonical JSON: {exc}") from exc


def json_equal(left, right) -> bool:
    return canonical_json(left) == canonical_json(right)


def _reject_constant(token: str):
    raise PacketError(f"non-standard JSON constant: {token}")


def _no_duplicate_keys(pairs):
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise PacketError(f"duplicate JSON key: {key}")
        obj[key] = value
    return obj


def loads_strict(raw: str):
    try:
        return json.loads(
            raw,
            parse_constant=_reject_constant,
            object_pairs_hook=_no_duplicate_keys,
        )
    except PacketError:
        raise
    except (json.JSONDecodeError, ValueError, TypeError, RecursionError) as exc:
        raise PacketError(f"invalid JSON: {exc}") from exc


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def parse_version(value, label: str = "version") -> int:
    if type(value) is not int or value < 1:
        raise PacketError(f"{label} must be a positive integer")
    return value


def parse_u64(value, label: str = "bytes") -> int:
    if type(value) is not int or value < 0:
        raise PacketError(f"{label} must be a non-negative integer")
    return value


def parse_bytes(value, label: str = "bytes") -> bytes:
    if not isinstance(value, list):
        raise PacketError(f"{label} must be a list of byte integers")
    for octet in value:
        if type(octet) is not int or octet < 0 or octet > 255:
            raise PacketError(f"{label} contains non-byte element")
    return bytes(value)


def parse_blob_hash(value, label: str = "hash") -> list[int]:
    raw = parse_bytes(value, label)
    if len(raw) != 32:
        raise PacketError(f"{label} must be 32 bytes")
    return list(raw)


def parse_file_id(value, label: str = "file") -> str:
    if not isinstance(value, str) or not ID_HEX_RE.fullmatch(value):
        raise PacketError(f"{label} must be a 66-char lowercase hex id")
    return value


def artifact_key(file_id: str) -> dict:
    return {"table": ENTITY_TABLE, "key": list(bytes.fromhex(parse_file_id(file_id)))}


def validate_selection(selection) -> list[dict]:
    if not isinstance(selection, list) or not selection:
        raise PacketError("selection must be a non-empty list")
    seen_slots = set()
    for item in selection:
        if not isinstance(item, dict):
            raise PacketError("selection item must be an object")
        slot = item.get("slot")
        if not isinstance(slot, str) or not SLOT_RE.fullmatch(slot):
            raise PacketError("invalid selection slot")
        if len(slot.encode("utf-8")) > MAX_NAME_BYTES:
            raise PacketError("selection slot exceeds name bound")
        if slot in seen_slots:
            raise PacketError(f"duplicate selection slot: {slot}")
        seen_slots.add(slot)
        origin = item.get("origin")
        if not isinstance(origin, str) or not ORIGIN_RE.fullmatch(origin):
            raise PacketError("invalid selection origin")
        digest = item.get("sha256")
        if not isinstance(digest, str) or not SHA256_RE.fullmatch(digest):
            raise PacketError("invalid selection sha256")
        if "bytes" in item:
            parse_u64(item["bytes"], "selection bytes")
        if item.get("media_type") is not None:
            mt = item["media_type"]
            if not isinstance(mt, str) or not mt or len(mt.encode("utf-8")) > MAX_MEDIA_TYPE_BYTES:
                raise PacketError("invalid selection media_type")
    return selection


def extract_part(item: dict, raw_part) -> tuple[bytes, str]:
    media_type = item.get("media_type")
    if isinstance(raw_part, dict):
        if "bytes" not in raw_part:
            raise PacketError("part object missing bytes")
        for key, expected in item.items():
            if key != "bytes" and key in raw_part and not json_equal(raw_part[key], expected):
                raise PacketError(f"part {key} mismatch")
        if media_type is None and raw_part.get("media_type") is not None:
            mt = raw_part["media_type"]
            if not isinstance(mt, str) or not mt or len(mt.encode("utf-8")) > MAX_MEDIA_TYPE_BYTES:
                raise PacketError("invalid part media_type")
            media_type = mt
        data = parse_bytes(raw_part["bytes"], "part bytes")
    else:
        data = parse_bytes(raw_part, "part")
    if "bytes" in item and len(data) != item["bytes"]:
        raise PacketError("part byte length mismatch")
    if sha256_hex(data) != item["sha256"]:
        raise PacketError("part sha256 mismatch")
    return data, media_type or DEFAULT_MEDIA_TYPE


def check_previous_binding(binding: dict, prev_binding) -> None:
    if not isinstance(prev_binding, dict):
        raise PacketError("previous binding must be an object")
    if "revision" not in binding or "revision" not in prev_binding:
        raise PacketError("both current and previous binding must carry revision")
    cur_rev = binding["revision"]
    prev_rev = prev_binding["revision"]
    for rev in (cur_rev, prev_rev):
        if rev is None or rev == "" or type(rev) is bool:
            raise PacketError("binding revision must be a non-empty value")
    if json_equal(cur_rev, prev_rev):
        raise PacketError("previous revision must differ from current revision")
    cur_rest = {k: v for k, v in binding.items() if k != "revision"}
    prev_rest = {k: v for k, v in prev_binding.items() if k != "revision"}
    if not json_equal(cur_rest, prev_rest):
        raise PacketError("previous binding must match current binding except revision")


class PacketPort:
    """Verified Artifacts door client for one seat at one private place."""

    def __init__(
        self,
        program: str,
        seat_dir: str,
        door_socket: str,
        place: dict,
        person: str,
        vault: str,
    ):
        for label, value in (
            ("program", program),
            ("seat_dir", seat_dir),
            ("door_socket", door_socket),
            ("person_id", person),
            ("vault_id", vault),
        ):
            if not isinstance(value, str) or not value:
                raise PacketError(f"PACKET_PORT {label} must be a non-empty string")
        if not isinstance(place, dict) or not place:
            raise PacketError("PACKET_PORT place_obj must be a non-empty JSON object")
        self.program = program
        self.seat_dir = seat_dir
        self.door_socket = door_socket
        self.place = place
        self.place_json = canonical_json(place)
        self.person = person
        self.vault = vault

    @classmethod
    def from_env(cls) -> "PacketPort":
        raw = os.environ.get("PACKET_PORT")
        if not raw:
            raise PacketError("PACKET_PORT is not set")
        spec = loads_strict(raw)
        if not isinstance(spec, list) or len(spec) != 6:
            raise PacketError("PACKET_PORT must be a 6-element JSON list")
        return cls(*spec)

    def call(self, verb: str, args: dict):
        argv = [
            self.program,
            "--as",
            self.seat_dir,
            "call",
            verb,
            "--place",
            self.place_json,
            "--args-stdin",
        ]
        payload = canonical_json(args).encode("utf-8")
        try:
            proc = subprocess.run(
                argv,
                input=payload,
                env={"ONEIRON_DOOR": self.door_socket},
                capture_output=True,
                check=False,
            )
        except (OSError, subprocess.SubprocessError) as exc:
            raise PacketError(f"door call {verb} failed to execute: {exc}") from exc
        if proc.returncode != 0:
            raise PacketError(f"door call {verb} exited {proc.returncode}")
        try:
            stdout_text = proc.stdout.decode("utf-8")
        except UnicodeDecodeError as exc:
            raise PacketError(f"door call {verb} stdout is not UTF-8") from exc
        reply = loads_strict(stdout_text)
        if not isinstance(reply, dict) or reply.get("answer") != "done" or "output" not in reply:
            raise PacketError(f"door call {verb} was not done")
        if "receipt" in reply:
            receipt = reply["receipt"]
            if not isinstance(receipt, dict):
                raise PacketError(f"door call {verb} receipt invalid")
            if "verb" in receipt and receipt["verb"] != verb:
                raise PacketError(f"door call {verb} receipt verb mismatch")
            if "place" in receipt and not json_equal(receipt["place"], self.place):
                raise PacketError(f"door call {verb} receipt place mismatch")
            if "actor" in receipt:
                actor = receipt["actor"]
                if (
                    not isinstance(actor, dict)
                    or actor.get("kind") != "Person"
                    or actor.get("id") != self.person
                ):
                    raise PacketError(f"door call {verb} receipt actor mismatch")
        return reply["output"]

    def validate_binding(self, binding) -> dict:
        if not isinstance(binding, dict):
            raise PacketError("binding must be an object")
        if binding.get("vault") != self.vault or not isinstance(binding.get("vault"), str):
            raise PacketError("binding vault mismatch")
        if not isinstance(binding.get("place"), dict) or not json_equal(binding["place"], self.place):
            raise PacketError("binding place mismatch")
        writer = binding.get("writer")
        if not isinstance(writer, str) or not writer:
            raise PacketError("binding writer must be a non-empty string")
        return binding

    def validate_common(self, binding, selection) -> tuple[dict, list[dict]]:
        return self.validate_binding(binding), validate_selection(selection)

    def validate_pin(self, pin, *, require_place: bool) -> dict:
        if not isinstance(pin, dict):
            raise PacketError("pin must be an object")
        parsed = {
            "file": parse_file_id(pin.get("file"), "pin file"),
            "version": parse_version(pin.get("version"), "pin version"),
            "hash": parse_blob_hash(pin.get("hash"), "pin hash"),
        }
        if "bytes" in pin:
            parsed["bytes"] = parse_u64(pin["bytes"], "pin bytes")
        elif "total" in pin:
            parsed["bytes"] = parse_u64(pin["total"], "pin total")
        if "new_version" in pin and type(pin["new_version"]) is not bool:
            raise PacketError("pin new_version must be bool")
        if require_place:
            place = pin.get("place")
            if not isinstance(place, dict) or not json_equal(place, self.place):
                raise PacketError("pin place mismatch")
            parsed["place"] = place
        return parsed

    def read_artifact(self, file_id: str, version: int) -> tuple[dict, bytes]:
        out = self.call(
            "artifacts.read",
            {
                "artifact": artifact_key(file_id),
                "version": version,
                "from": 0,
                "len": None,
            },
        )
        if not isinstance(out, dict):
            raise PacketError("invalid artifacts.read output")
        read_version = parse_version(out.get("version"), "read version")
        read_hash = parse_blob_hash(out.get("hash"), "read hash")
        read_total = parse_u64(out.get("total"), "read total")
        read_bytes = parse_bytes(out.get("bytes"), "read bytes")
        if read_version != version:
            raise PacketError("read version mismatch")
        if len(read_bytes) != read_total:
            raise PacketError("read byte length mismatch")
        meta = {
            "version": read_version,
            "hash": read_hash,
            "total": read_total,
            "has_name": "name" in out,
            "name": out.get("name"),
            "has_media_type": "media_type" in out,
            "media_type": out.get("media_type"),
        }
        return meta, read_bytes

    def versions_of(self, file_id: str) -> list:
        out = self.call("artifacts.versions", {"artifact": artifact_key(file_id)})
        if not isinstance(out, list):
            raise PacketError("invalid artifacts.versions output")
        return out

    def verify_manifest_version(self, pin: dict, writer: str, expected_bytes: int) -> None:
        versions = self.versions_of(pin["file"])
        matched = [
            entry
            for entry in versions
            if isinstance(entry, dict)
            and type(entry.get("number")) is int
            and entry["number"] == pin["version"]
            and entry.get("archived") is False
            and isinstance(entry.get("writer"), str)
            and entry["writer"] == writer
            and json_equal(entry.get("hash"), pin["hash"])
            and (
                "bytes" not in entry
                or (type(entry["bytes"]) is int and entry["bytes"] == expected_bytes)
            )
            and ("name" not in entry or entry["name"] == INDEX_NAME)
        ]
        if len(matched) != 1:
            raise PacketError("manifest version history mismatch")

    def read_manifest(self, expected_binding: dict, raw_pin) -> dict:
        pin = self.validate_pin(raw_pin, require_place=True)
        meta, raw_bytes = self.read_artifact(pin["file"], pin["version"])
        if meta["version"] != pin["version"]:
            raise PacketError("manifest version mismatch")
        if not json_equal(meta["hash"], pin["hash"]):
            raise PacketError("manifest hash mismatch")
        if "bytes" in pin and (meta["total"] != pin["bytes"] or len(raw_bytes) != pin["bytes"]):
            raise PacketError("manifest length mismatch")
        if meta["has_name"] and meta["name"] != INDEX_NAME:
            raise PacketError("manifest presentation mismatch")
        if meta["has_media_type"] and meta["media_type"] != INDEX_MEDIA_TYPE:
            raise PacketError("manifest presentation mismatch")
        try:
            text = raw_bytes.decode("utf-8")
        except UnicodeDecodeError as exc:
            raise PacketError("manifest is not UTF-8") from exc
        manifest = loads_strict(text)
        if not isinstance(manifest, dict) or set(manifest.keys()) != MANIFEST_KEYS:
            raise PacketError("manifest structure invalid")
        if raw_bytes != canonical_json(manifest).encode("utf-8"):
            raise PacketError("manifest bytes are not canonical")
        if not json_equal(manifest["binding"], expected_binding):
            raise PacketError("manifest binding mismatch")
        self.verify_manifest_version(pin, expected_binding["writer"], meta["total"])
        items = manifest["items"]
        if not isinstance(items, list) or not items:
            raise PacketError("manifest items must be a non-empty list")
        sources = []
        for entry in items:
            if not isinstance(entry, dict) or set(entry.keys()) != MANIFEST_ITEM_KEYS:
                raise PacketError("manifest item structure invalid")
            self.validate_pin(entry["pin"], require_place=False)
            sources.append(entry["source"])
        validate_selection(sources)
        return manifest

    def upload_verified(
        self,
        file_id: str | None,
        name: str,
        media_type: str,
        data: bytes,
        expected_sha256: str,
    ) -> tuple[dict, bool | None]:
        uploaded = self.call(
            "artifacts.upload",
            {
                "file": file_id,
                "name": name,
                "media_type": media_type,
                "bytes": list(data),
                "fork_from": None,
                "made_from": None,
            },
        )
        if not isinstance(uploaded, dict):
            raise PacketError("invalid artifacts.upload output")
        out_file = parse_file_id(uploaded.get("file"), "uploaded file")
        if file_id is not None and out_file != file_id:
            raise PacketError("uploaded file id does not match target")
        version = parse_version(uploaded.get("version"), "uploaded version")
        blob_hash = parse_blob_hash(uploaded.get("hash"), "uploaded hash")
        length = parse_u64(uploaded.get("bytes"), "uploaded bytes")
        if length != len(data):
            raise PacketError("uploaded byte length mismatch")
        if "new_version" in uploaded and type(uploaded["new_version"]) is not bool:
            raise PacketError("uploaded new_version must be bool")

        meta, read_bytes = self.read_artifact(out_file, version)
        if meta["version"] != version:
            raise PacketError("read-back version mismatch")
        if not json_equal(meta["hash"], blob_hash):
            raise PacketError("read-back hash mismatch")
        if meta["total"] != length or len(read_bytes) != length:
            raise PacketError("read-back length mismatch")
        if sha256_hex(read_bytes) != expected_sha256 or read_bytes != data:
            raise PacketError("read-back content mismatch")

        pin = {
            "bytes": length,
            "file": out_file,
            "hash": blob_hash,
            "version": version,
        }
        return pin, uploaded.get("new_version")

    def validate_previous_meta(self, binding: dict, previous) -> tuple[dict, dict]:
        if not isinstance(previous, dict) or "binding" not in previous or "pin" not in previous:
            raise PacketError("previous must carry binding and pin")
        prev_binding = self.validate_binding(previous["binding"])
        check_previous_binding(binding, prev_binding)
        prev_pin = self.validate_pin(previous["pin"], require_place=True)
        return prev_binding, prev_pin

    def resolve_previous(self, binding: dict, previous) -> tuple[str, dict[str, str], int]:
        prev_binding, prev_pin = self.validate_previous_meta(binding, previous)
        prior_manifest = self.read_manifest(prev_binding, prev_pin)
        prior_index_file = prev_pin["file"]
        prior_slot_files: dict[str, str] = {}
        seen_files = {prior_index_file}
        for entry in prior_manifest["items"]:
            slot = entry["source"]["slot"]
            slot_file = entry["pin"]["file"]
            if slot_file in seen_files:
                raise PacketError("prior manifest reuses a file id across slots or index")
            seen_files.add(slot_file)
            prior_slot_files[slot] = slot_file
        return prior_index_file, prior_slot_files, prev_pin["version"]

    def put(self, request: dict) -> dict:
        if not isinstance(request, dict):
            raise PacketError("put request must be an object")
        if os.environ.get("PACKET_HOLD") == "paused":
            raise PacketError("packet writes are paused")
        binding, selection = self.validate_common(
            request.get("binding"), request.get("selection")
        )
        if binding["writer"] != self.person:
            raise PacketError("binding writer does not match seat person")
        parts = request.get("parts")
        if isinstance(parts, list):
            if len(parts) != len(selection):
                raise PacketError("parts length must match selection length")
            extracted = [extract_part(item, raw_part) for item, raw_part in zip(selection, parts)]
        elif isinstance(parts, dict):
            if len(parts) != len(selection):
                raise PacketError("parts length must match selection length")
            extracted = []
            for item in selection:
                slot = item["slot"]
                if slot not in parts:
                    raise PacketError(f"missing part for slot: {slot}")
                extracted.append(extract_part(item, parts[slot]))
        else:
            raise PacketError("parts must be a list or slot mapping")

        previous = request.get("previous")
        committed = request.get("committed")
        if committed is not None:
            if previous is not None:
                _, prev_pin = self.validate_previous_meta(binding, previous)
                committed_pin = self.validate_pin(committed, require_place=True)
                if (
                    committed_pin["file"] != prev_pin["file"]
                    or committed_pin["version"] <= prev_pin["version"]
                ):
                    raise PacketError("committed pin does not chain from previous")
            recovered = self.get(binding, selection, committed)
            if [bytes(item["bytes"]) for item in recovered] != [data for data, _ in extracted]:
                raise PacketError("committed bytes do not match parts")
            return committed

        if request.get("accepted") != "fresh":
            raise PacketError("fresh put requires accepted == fresh")

        prior_index_file = None
        prior_slot_files: dict[str, str] = {}
        if previous is not None:
            prior_index_file, prior_slot_files, _ = self.resolve_previous(binding, previous)

        items = []
        for item, (data, media_type) in zip(selection, extracted):
            part_pin, _ = self.upload_verified(
                prior_slot_files.get(item["slot"]),
                item["slot"],
                media_type,
                data,
                item["sha256"],
            )
            items.append({"source": item, "pin": part_pin})

        manifest = {"binding": binding, "items": items}
        manifest_bytes = canonical_json(manifest).encode("utf-8")
        index_pin, index_new = self.upload_verified(
            prior_index_file,
            INDEX_NAME,
            INDEX_MEDIA_TYPE,
            manifest_bytes,
            sha256_hex(manifest_bytes),
        )
        result_pin = {**index_pin, "place": self.place}
        if index_new is False:
            self.verify_manifest_version(result_pin, binding["writer"], len(manifest_bytes))
        return result_pin

    def get(self, binding, selection, pin) -> list[dict]:
        binding, selection = self.validate_common(binding, selection)
        manifest = self.read_manifest(binding, pin)
        items = manifest["items"]
        if not json_equal([part["source"] for part in items], selection):
            raise PacketError("manifest selection mismatch")
        recovered = []
        for part in items:
            source = part["source"]
            part_pin = self.validate_pin(part["pin"], require_place=False)
            meta, data = self.read_artifact(part_pin["file"], part_pin["version"])
            if meta["version"] != part_pin["version"]:
                raise PacketError("part version mismatch")
            if not json_equal(meta["hash"], part_pin["hash"]):
                raise PacketError("part hash mismatch")
            if "bytes" in part_pin and (
                meta["total"] != part_pin["bytes"] or len(data) != part_pin["bytes"]
            ):
                raise PacketError("part length mismatch")
            if "bytes" in source and len(data) != source["bytes"]:
                raise PacketError("part source byte length mismatch")
            if sha256_hex(data) != source["sha256"]:
                raise PacketError("part sha256 mismatch")
            recovered.append({**source, "bytes": list(data)})
        return recovered


def run_cli(argv: list[str], stdin_bytes: bytes) -> bytes:
    if len(argv) != 2 or argv[1] not in ("put", "get"):
        raise PacketError("usage: marketing_packet.py <put|get>")
    port = PacketPort.from_env()
    try:
        raw_text = stdin_bytes.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise PacketError("stdin is not UTF-8") from exc
    request = loads_strict(raw_text)
    if argv[1] == "put":
        result = port.put(request)
    else:
        if not isinstance(request, dict) or not {"binding", "selection", "pin"}.issubset(
            request.keys()
        ):
            raise PacketError("invalid get request keys")
        result = port.get(request["binding"], request["selection"], request["pin"])
    return (canonical_json(result) + "\n").encode("utf-8")


def main(argv: list[str] | None = None) -> int:
    try:
        output = run_cli(sys.argv if argv is None else argv, sys.stdin.buffer.read())
    except PacketError as exc:
        sys.stderr.write(f"marketing_packet: {exc}\n")
        return 1
    sys.stdout.buffer.write(output)
    sys.stdout.buffer.flush()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
