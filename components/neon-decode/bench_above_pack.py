#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Answer 15 Point 2 & 3 live-wire benchmark: before (locked f2f1174d) vs after
on a >64 MiB Qwen3.5 Q4_K_M GGUF model (default 64 MiB unpacked, --packed-bytes-at-most 0,
and raised --packed-bytes-at-most), plus small-model knob check on qwen35-tiny.

Measures decode tok/s, first-token latency (short + long prompt), kernel-reported
VmRSS / VmHWM from /proc/<pid>/status, wire stats.gpu_bytes, and 0-diff bit-identity
across full F32 teacher-forced logits and every generated response.

The JSON names a file inside its own folder by its relative path and any other file by its
file name, size and SHA-256 (never an absolute path, which would name a home directory); the
last step runs check_no_home_paths.py on it.
"""
import argparse
import array
import fcntl
import hashlib
import json
import os
import random
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time

SEALS = 0x2 | 0x4 | 0x8


def sha256_file(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def recorded_path(path: str, run_dir: str) -> str:
    """How a record names a file: relative to the run folder when inside it, else by file name only."""
    full = os.path.realpath(path)
    run = os.path.realpath(run_dir)
    if os.path.commonpath([full, run]) == run:
        return os.path.relpath(full, run)
    return os.path.basename(full)


def region(data: bytes, readonly: bool = False) -> int:
    fd = os.memfd_create("bench-a15", os.MFD_CLOEXEC | os.MFD_ALLOW_SEALING)
    view = memoryview(data)
    while view:
        view = view[os.write(fd, view) :]
    fcntl.fcntl(fd, 1033, SEALS)
    if not readonly:
        return fd
    ro = os.open(f"/proc/self/fd/{fd}", os.O_RDONLY | os.O_CLOEXEC)
    os.close(fd)
    return ro


def read_proc_mem_kib(pid: int) -> dict:
    out = {}
    with open(f"/proc/{pid}/status", "r", encoding="utf-8") as f:
        for line in f:
            if line.startswith(("VmHWM:", "VmRSS:", "RssAnon:", "RssFile:", "RssShmem:")):
                parts = line.split()
                out[parts[0].rstrip(":")] = int(parts[1])
    return out


class Worker:
    def __init__(self, label: str, binary: str, extra_args: list[str], model_path: str, handle: str, cpu: int | None):
        self.label = label
        self.dir = tempfile.mkdtemp(prefix=f"nd-a15-{label}-")
        os.chmod(self.dir, 0o700)
        cfg = os.path.join(self.dir, "c.json")
        with open(cfg, "w", encoding="utf-8") as f:
            json.dump({"mode": "device"}, f)
        self.path = os.path.join(self.dir, "s")
        cmd = [binary] + list(extra_args) + ["serve", cfg, self.path]
        if cpu is not None:
            cmd = ["taskset", "-c", str(cpu)] + cmd
        self.proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        ready = self.proc.stdout.readline().strip()
        if ready != b"ready":
            err = self.proc.stderr.read().decode("utf-8", errors="replace")
            raise RuntimeError(f"worker {label} failed to start: ready={ready!r} err={err}")
        self.epoch = None
        hello_body, _ = self.ask("hello", {})
        self.epoch = hello_body["epoch"]
        self.mem_idle_kib = read_proc_mem_kib(self.proc.pid)

        data = open(model_path, "rb").read()
        self.file_bytes = len(data)
        fd = region(data, True)
        try:
            obs_body, _ = self.ask(
                "model.load",
                {"input_encoding": "chat_json", "backend": "cpu", "observe_only": True},
                fd,
            )
            pins = obs_body["identity"]
            t0 = time.perf_counter()
            load_body, _ = self.ask(
                "model.load",
                {"handle": handle, "input_encoding": "chat_json", "backend": "cpu", "pins": pins},
                fd,
            )
            self.load_ms = (time.perf_counter() - t0) * 1e3
        finally:
            os.close(fd)
        self.handle = handle
        self.wire_gpu_bytes = load_body["gpu_bytes"]
        assert "packed_bytes" not in load_body, f"wire changed unexpectedly: {load_body}"
        self.mem_loaded_kib = read_proc_mem_kib(self.proc.pid)

    def _send(self, s, op, body, fd):
        f = {"v": 1, "op": op, "request_id": 9}
        if self.epoch:
            f["epoch"] = self.epoch
        f["body"] = body
        raw = json.dumps(f, separators=(",", ":")).encode()
        raw = struct.pack(">Q", len(raw)) + raw
        if fd is None:
            s.sendall(raw)
        else:
            s.sendmsg([raw[:1]], [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", [fd]))])
            s.sendall(raw[1:])

    def _recv(self, s):
        fds, buf = [], b""
        need = 8
        size = None
        while len(buf) < need:
            part, anc, _, _ = s.recvmsg(min(1 << 18, need - len(buf)), 64)
            if not part:
                raise EOFError
            for level, kind, data in anc:
                if level == socket.SOL_SOCKET and kind == socket.SCM_RIGHTS:
                    a = array.array("i")
                    a.frombytes(data[: len(data) // 4 * 4])
                    fds += a
            buf += part
            if size is None and len(buf) == 8:
                size = struct.unpack(">Q", buf)[0]
                need = 8 + size
        f = json.loads(buf[8:])
        if f["op"] == "refused":
            raise RuntimeError(f)
        return f, fds

    def ask(self, op, body, fd=None):
        with socket.socket(socket.AF_UNIX) as s:
            s.connect(self.path)
            self._send(s, op, body, fd)
            f, _ = self._recv(s)
            return f["body"], f

    def call(self, op, enc, payload, extra):
        data = json.dumps(payload).encode()
        fd = region(data)
        body = {
            "model": self.handle,
            "input": {"buffer_id": 9, "fd_index": 0, "offset": 0, "length": len(data), "encoding": enc},
        }
        body.update(extra)
        with socket.socket(socket.AF_UNIX) as s:
            s.connect(self.path)
            t0 = time.perf_counter()
            self._send(s, op, body, fd)
            texts, fds = [], []
            while True:
                f, got = self._recv(s)
                fds += got
                if f["op"] == "token":
                    texts.append(f["body"]["text"])
                if f["op"] in ("final", "released"):
                    break
            wall = time.perf_counter() - t0
        os.close(fd)
        if f["op"] != "final" or f["body"]["outcome"] != "done":
            raise RuntimeError(f)
        return f["body"], texts, fds, wall

    def snapshot_mem_and_stop(self) -> tuple[dict, dict]:
        stats_body, _ = self.ask("stats", {})
        assert "packed_bytes" not in stats_body, f"wire changed unexpectedly: {stats_body}"
        mem_final = read_proc_mem_kib(self.proc.pid)
        try:
            self.ask("shutdown", {})
            self.proc.wait(timeout=15)
        except Exception:
            self.proc.kill()
            self.proc.wait()
        shutil.rmtree(self.dir, ignore_errors=True)
        return mem_final, stats_body


def pct(vals: list[float], p: float) -> float:
    s = sorted(vals)
    return s[min(len(s) - 1, int(p * len(s)))]


def run_suite(
    suite_name: str,
    model_path: str,
    arms: list[tuple[str, str, list[str]]],
    rounds: int,
    gen_tokens: int,
    long_prompt_repeats: int,
    eval_shapes: list[tuple[int, int]],
    cpu: int | None,
    run_dir: str,
) -> dict:
    model_name = recorded_path(model_path, run_dir)
    print(f"\n================ {suite_name} ================")
    print(f"model={model_name} bytes={os.path.getsize(model_path)} sha256={sha256_file(model_path)}")
    workers = [Worker(lbl, b, extra, model_path, "m", cpu) for lbl, b, extra in arms]
    bad = 0
    result = {
        "suite": suite_name,
        "model_path": model_name,
        "model_bytes": os.path.getsize(model_path),
        "model_sha256": sha256_file(model_path),
        "rounds": rounds,
        "arms": {},
        "identity": {},
        "workloads": {},
    }
    try:
        # 1. Full F32 logit bit-identity across all arms.
        rng = random.Random(20261223)
        vocab = 260
        id_checks = []
        for plen, flen in eval_shapes:
            probe = {
                "id": "p",
                "input_encoding": "token_ids",
                "tokens": [rng.randrange(vocab) for _ in range(plen)],
                "teacher_force_ids": [rng.randrange(vocab) for _ in range(flen)],
            }
            shas = {}
            for w in workers:
                body, _, fds, _ = w.call("eval.run", "eval_json", {"probes": [probe], "tasks": []}, {"logits": {"mode": "full"}})
                raw = os.pread(fds[0], 1 << 30, 0)
                os.close(fds[0])
                assert len(raw) == flen * vocab * 4
                got_sha = hashlib.sha256(raw).hexdigest()
                assert got_sha == body["logits_sha256"]
                shas[w.label] = got_sha
            unique = set(shas.values())
            if len(unique) != 1:
                bad += 1
                print(f"LOGITS DIFFER shape=({plen},{flen}): {shas}")
            id_checks.append({"plen": plen, "flen": flen, "sha256": next(iter(unique)), "all_equal": len(unique) == 1})
        result["identity"] = {"checks": len(id_checks), "diffs": bad, "probes": id_checks}
        print(f"identity: {len(id_checks)} full-F32 teacher-forced probes across {len(workers)} arms, {bad} differ")

        # 2. Interleaved timed workloads across all arms.
        short_chat = {"messages": [{"role": "user", "content": "hi"}]}
        long_chat = {"messages": [{"role": "user", "content": "The quick brown fox jumps over the lazy dog. " * long_prompt_repeats}]}
        cases = [
            (f"short_chat_{gen_tokens}g", short_chat, {"max_tokens": gen_tokens, "temperature": 0.0, "return_token_ids": True}),
            ("long_prompt_1g", long_chat, {"max_tokens": 1, "temperature": 0.0, "return_token_ids": True}),
        ]
        n_arms = len(workers)
        for case_name, payload, params in cases:
            tt = {w.label: [] for w in workers}
            wl = {w.label: [] for w in workers}
            dec = {w.label: [] for w in workers}
            prompt_n = 0
            gen_n = 0
            case_diffs = 0
            warmup = 1
            for r in range(rounds + warmup):
                order = [(r + k) % n_arms for k in range(n_arms)]
                answers = {}
                for idx in order:
                    w = workers[idx]
                    body, texts, _, wall = w.call("generate", "chat_json", payload, {"params": params, "stream": True})
                    ttft = body["usage"]["inference_calls"][0]["ttft_us"]
                    prompt_n = body["usage"]["prompt_tokens"]
                    gen_n = body["usage"]["completion_tokens"]
                    answers[w.label] = (
                        body["token_ids"],
                        body.get("top_two_gaps"),
                        body["prompt_ids_sha256"],
                        body["message"],
                        body["finish_reason"],
                        texts,
                    )
                    if r >= warmup:
                        tt[w.label].append(float(ttft))
                        wl[w.label].append(wall * 1e6)
                        if gen_n > 1:
                            dec[w.label].append((wall * 1e6 - ttft) / (gen_n - 1))
                ref_ans = answers[workers[0].label]
                for lbl, ans in answers.items():
                    if ans != ref_ans:
                        case_diffs += 1
                        bad += 1
                        print(f"ANSWER DIFFERS {case_name} round={r} arm={lbl}")

            w_out = {"prompt_tokens": prompt_n, "generated_tokens": gen_n, "rounds": rounds, "diffs": case_diffs, "arms": {}}
            print(f"\n[{case_name}] prompt={prompt_n}, generated={gen_n}, rounds={rounds}, diffs={case_diffs}")
            for w in workers:
                lbl = w.label
                tt_p10, tt_med = pct(tt[lbl], 0.1), pct(tt[lbl], 0.5)
                wl_p10, wl_med = pct(wl[lbl], 0.1), pct(wl[lbl], 0.5)
                entry = {
                    "first_token_ms_median": round(tt_med / 1e3, 3),
                    "first_token_ms_p10": round(tt_p10 / 1e3, 3),
                    "first_token_us_median": round(tt_med, 1),
                    "first_token_us_p10": round(tt_p10, 1),
                    "whole_call_ms_median": round(wl_med / 1e3, 3),
                    "whole_call_ms_p10": round(wl_p10 / 1e3, 3),
                }
                if dec[lbl]:
                    d_p10, d_med = pct(dec[lbl], 0.1), pct(dec[lbl], 0.5)
                    entry["decode_us_per_tok_median"] = round(d_med, 1)
                    entry["decode_us_per_tok_p10"] = round(d_p10, 1)
                    entry["decode_tok_s_median"] = round(1e6 / d_med, 2)
                    entry["decode_tok_s_p10"] = round(1e6 / d_p10, 2)
                    print(
                        f"  {lbl:22s} | decode {entry['decode_tok_s_median']:8.2f} tok/s med ({entry['decode_tok_s_p10']:8.2f} p10)"
                        f" | ttft {entry['first_token_ms_median']:8.2f} ms med ({entry['first_token_ms_p10']:8.2f} p10)"
                    )
                else:
                    print(
                        f"  {lbl:22s} | ttft {entry['first_token_ms_median']:8.2f} ms med ({entry['first_token_ms_p10']:8.2f} p10)"
                        f" | wall {entry['whole_call_ms_median']:8.2f} ms med"
                    )
                w_out["arms"][lbl] = entry
            result["workloads"][case_name] = w_out
    finally:
        print("\nResident memory (/proc/<pid>/status) & wire stats:")
        for w in workers:
            mem_final, stats_body = w.snapshot_mem_and_stop()
            result["arms"][w.label] = {
                "load_ms": round(w.load_ms, 2),
                "wire_gpu_bytes": w.wire_gpu_bytes,
                "stats_gpu_bytes": stats_body["gpu_bytes"],
                "mem_idle_kib": w.mem_idle_kib,
                "mem_loaded_kib": w.mem_loaded_kib,
                "mem_final_kib": mem_final,
                "vm_rss_mib": round(mem_final.get("VmRSS", 0) / 1024.0, 2),
                "vm_hwm_mib": round(mem_final.get("VmHWM", 0) / 1024.0, 2),
                "rss_anon_mib": round(mem_final.get("RssAnon", 0) / 1024.0, 2),
                "rss_file_mib": round(mem_final.get("RssFile", 0) / 1024.0, 2),
            }
            a = result["arms"][w.label]
            print(
                f"  {w.label:22s} | load {a['load_ms']:7.1f} ms | VmRSS {a['vm_rss_mib']:7.2f} MiB | VmHWM {a['vm_hwm_mib']:7.2f} MiB"
                f" (Anon {a['rss_anon_mib']:6.2f}, File {a['rss_file_mib']:6.2f}) | wire gpu_bytes={a['stats_gpu_bytes']}"
            )
    result["total_diffs"] = bad
    assert bad == 0, f"{suite_name}: {bad} bit-identity differences!"
    print(f"SUITE_IDENTICAL_OUTPUT {suite_name} (0 diffs)")
    return result


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("before_bin")
    ap.add_argument("after_bin")
    ap.add_argument("large_gguf")
    ap.add_argument("--tiny-gguf", default=None)
    ap.add_argument("--rounds", type=int, default=7)
    ap.add_argument("--tiny-rounds", type=int, default=20)
    ap.add_argument("--gen-tokens", type=int, default=16)
    ap.add_argument("--raised-bound", type=int, default=536870912, help="bytes for raised --packed-bytes-at-most arm")
    ap.add_argument("--cpu", type=int, default=None)
    ap.add_argument("--json", required=True)
    args = ap.parse_args()
    run_dir = os.path.dirname(os.path.abspath(args.json))

    out = {
        "before_bin": recorded_path(args.before_bin, run_dir),
        "before_bytes": os.path.getsize(args.before_bin),
        "before_sha256": sha256_file(args.before_bin),
        "after_bin": recorded_path(args.after_bin, run_dir),
        "after_bytes": os.path.getsize(args.after_bin),
        "after_sha256": sha256_file(args.after_bin),
        "suites": {},
    }

    large_arms = [
        ("before_f2f1174d", os.path.abspath(args.before_bin), []),
        ("after_default_64m", os.path.abspath(args.after_bin), []),
        ("after_pack_0", os.path.abspath(args.after_bin), ["--packed-bytes-at-most", "0"]),
        ("after_pack_512m", os.path.abspath(args.after_bin), ["--packed-bytes-at-most", str(args.raised_bound)]),
    ]
    out["suites"]["above_64mib_q4km"] = run_suite(
        "above_64mib_q4km",
        os.path.abspath(args.large_gguf),
        large_arms,
        rounds=args.rounds,
        gen_tokens=args.gen_tokens,
        long_prompt_repeats=3,
        eval_shapes=[(1, 1), (3, 8), (17, 4), (53, 4)],
        cpu=args.cpu,
        run_dir=run_dir,
    )

    if args.tiny_gguf:
        tiny_arms = [
            ("before_f2f1174d", os.path.abspath(args.before_bin), []),
            ("after_default_64m", os.path.abspath(args.after_bin), []),
            ("after_pack_0", os.path.abspath(args.after_bin), ["--packed-bytes-at-most", "0"]),
        ]
        out["suites"]["tiny_knob_check"] = run_suite(
            "tiny_knob_check",
            os.path.abspath(args.tiny_gguf),
            tiny_arms,
            rounds=args.tiny_rounds,
            gen_tokens=64,
            long_prompt_repeats=8,
            eval_shapes=[(1, 1), (17, 9), (53, 8)],
            cpu=args.cpu,
            run_dir=run_dir,
        )

    with open(args.json, "w", encoding="utf-8") as f:
        json.dump(out, f, indent=2)
    # Hand-in check: the record names no home directory (run from its folder, so findings name it relatively).
    json_name = recorded_path(args.json, run_dir)
    checker = os.path.join(os.path.dirname(os.path.abspath(__file__)), "check_no_home_paths.py")
    if subprocess.run([sys.executable, "-I", checker, "--quiet", json_name], cwd=run_dir).returncode != 0:
        print(f"FAIL: {json_name} names a home directory (findings above)", file=sys.stderr)
        return 1
    print(f"\nWROTE {json_name} — ALL SUITES 0 DIFFS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
