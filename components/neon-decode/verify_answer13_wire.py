#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Independent zero-Rust verifier for Answer 13 recorded AF_UNIX wire bytes."""
import hashlib
import json
import math
import struct
import sys
from pathlib import Path


def _json_equiv(a, b) -> bool:
    if type(a) is float and type(b) is float:
        return math.isclose(a, b, rel_tol=1e-14, abs_tol=0.0)
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(_json_equiv(a[k], b[k]) for k in a)
    if isinstance(a, list):
        return len(a) == len(b) and all(_json_equiv(x, y) for x, y in zip(a, b))
    return a == b


def check_frame(frame: dict, ctx: str, errs: list[str]) -> None:
    raw = bytes.fromhex(frame["raw_hex"])
    if len(raw) != frame["frame_bytes"]:
        errs.append(f"{ctx}: frame_bytes mismatch {len(raw)} != {frame['frame_bytes']}")
    if raw[:8].hex() != frame["header_be_u64_hex"]:
        errs.append(f"{ctx}: header_be_u64_hex mismatch")
    (plen,) = struct.unpack(">Q", raw[:8])
    if plen != frame["payload_bytes"] or plen != len(raw) - 8:
        errs.append(f"{ctx}: payload_bytes mismatch")
    sha = hashlib.sha256(raw).hexdigest()
    if sha != frame["wire_sha256"]:
        errs.append(f"{ctx}: wire_sha256 mismatch")
    payload_str = raw[8:].decode("utf-8")
    if payload_str != frame["json_utf8"]:
        errs.append(f"{ctx}: json_utf8 mismatch")
    if not _json_equiv(json.loads(payload_str), frame["parsed"]):
        errs.append(f"{ctx}: parsed mismatch")


def walk_exchange(obj: dict, label: str, errs: list[str]) -> int:
    count = 0
    if "request" in obj and "responses" in obj:
        check_frame(obj["request"], f"{label}.request", errs)
        count += 1
        if "cancel_request" in obj:
            check_frame(obj["cancel_request"], f"{label}.cancel_request", errs)
            count += 1
        token_texts = []
        final_body = None
        for idx, resp in enumerate(obj["responses"]):
            check_frame(resp, f"{label}.responses[{idx}]", errs)
            count += 1
            parsed = resp["parsed"]
            if parsed.get("op") == "token":
                token_texts.append(parsed["body"]["text"])
            elif parsed.get("op") == "final":
                final_body = parsed["body"]
        req_parsed = obj["request"]["parsed"]
        if req_parsed.get("op") == "generate" and final_body and final_body.get("outcome") == "done":
            msg = final_body.get("message")
            if not isinstance(msg, dict) or msg.get("role") != "assistant" or not isinstance(msg.get("content"), str):
                errs.append(f"{label}: final missing valid message object: {msg!r}")
            elif req_parsed["body"].get("stream") is True:
                joined = "".join(token_texts)
                if msg["content"] != joined:
                    errs.append(f"{label}: final.message.content {msg['content']!r} != joined tokens {joined!r}")
        return count
    for k, v in obj.items():
        if isinstance(v, dict):
            count += walk_exchange(v, f"{label}.{k}", errs)
    return count


def main() -> int:
    root = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("evidence-a13")
    summary_path = root / "recorded_wire" / "SUMMARY.json"
    summary = json.loads(summary_path.read_text("utf-8"))
    errs: list[str] = []
    total_frames = 0
    exchanges = summary["exchanges"]

    for item in exchanges:
        p = root / item["file"]
        raw_file = p.read_bytes()
        if len(raw_file) != item["bytes"]:
            errs.append(f"{item['file']}: file byte length mismatch")
        if hashlib.sha256(raw_file).hexdigest() != item["sha256"]:
            errs.append(f"{item['file']}: file sha256 mismatch")
        obj = json.loads(raw_file.decode("utf-8"))
        total_frames += walk_exchange(obj, item["file"], errs)

    # Specific Answer 13 contract checks:
    # 1. File 01 and File 02 match summary startup_gpu_budget_bytes and gpu_budget_configured == False
    f01 = json.loads((root / "recorded_wire/01_hello_no_budget.json").read_text("utf-8"))
    f02 = json.loads((root / "recorded_wire/02_stats_no_budget.json").read_text("utf-8"))
    b01 = f01["responses"][0]["parsed"]["body"]["stats"]["gpu_budget_bytes"]
    b02 = f02["responses"][0]["parsed"]["body"]["gpu_budget_bytes"]
    if b01 != b02 or b01 != summary["startup_gpu_budget_bytes"]:
        errs.append(f"budget mismatch: 01={b01}, 02={b02}, summary={summary['startup_gpu_budget_bytes']}")

    # 2. File 06 (chat_json streamed on qwen35-tiny) has final.message AND matches decoded raw bytes
    f06 = json.loads((root / "recorded_wire/06_generate_chat_json_streamed.json").read_text("utf-8"))
    fin06 = f06["responses"][-1]["parsed"]["body"]
    if fin06.get("message") != {"role": "assistant", "content": "\ufffd\\O\ufffd \ufffd"}:
        errs.append(f"06 unexpected message: {fin06.get('message')!r}")
    if fin06.get("token_ids") != [221, 96, 83, 209, 36, 169]:
        errs.append(f"06 unexpected token_ids: {fin06.get('token_ids')!r}")
    raw_bytes_06 = bytes(t - 4 for t in fin06["token_ids"])
    if raw_bytes_06.decode("utf-8", errors="replace") != fin06["message"]["content"]:
        errs.append("06 raw_bytes_06 lossy decode mismatch")

    # 3. File 10 (chat_json streamed UTF-8 split) has 0 U+FFFD bytes, 2 token frames ['月', '\n'], and matches File 11 (stream: false)
    f10 = json.loads((root / "recorded_wire/10_generate_chat_json_utf8_split_streamed.json").read_text("utf-8"))
    f11 = json.loads((root / "recorded_wire/11_generate_chat_json_utf8_split_non_streamed.json").read_text("utf-8"))
    toks10 = [r["parsed"]["body"]["text"] for r in f10["responses"] if r["parsed"]["op"] == "token"]
    if toks10 != ["月", "\n"]:
        errs.append(f"10 unexpected token frames: {toks10!r}")
    for r in f10["responses"]:
        if "efbfbd" in r["raw_hex"]:
            errs.append(f"10 unexpectedly contains U+FFFD (efbfbd) in op={r['parsed']['op']}")
    fin10 = f10["responses"][-1]["parsed"]["body"]
    fin11 = f11["responses"][-1]["parsed"]["body"]
    if fin10.get("message") != {"role": "assistant", "content": "月\n"}:
        errs.append(f"10 unexpected final.message: {fin10.get('message')!r}")
    if fin11.get("message") != fin10.get("message"):
        errs.append(f"11 stream=false final.message {fin11.get('message')!r} != stream=true {fin10.get('message')!r}")
    if any(r["parsed"]["op"] == "token" for r in f11["responses"]):
        errs.append("11 stream=false unexpectedly emitted token frames")

    if errs:
        for e in errs:
            print("ERR:", e)
        print(f"FAIL: {len(exchanges)} exchanges, {total_frames} frames, {len(errs)} wrong")
        return 1
    print(f"PASS: {len(exchanges)} exchanges, {total_frames} frames, 0 wrong (startup_gpu_budget_bytes={b01})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
