# neon-decode • Answer 18 (`execution` report, chips qualified by measurement, home-path guard, tuning variables off in release)

Built on top of `code/neon-decode-answer15-neon/` (`PACKAGE.sha256` `7c7be210...`) with **0 new
crates** (`Cargo.lock` byte-identical, external-stanza SHA-256 unchanged:
`a12a1907662f5bee8ab643f8783991fedc993ead2d63657456dc4f5f9a7b679d`, Apache-2.0). This cut holds the
four non-index items agreed with the Engine design seat in Answer 18. It has **no** `index.attach`
or `index.detach` code: that waits for the index layout page. One intentional wire addition: an
`execution` object beside `identity`. The identity pins and `backend_epoch` are unchanged.

## What Answer 18 adds

### 1. How a model runs: `execution` (Point 1)

Every `model.load` reply, live and `observe_only`, and every `model.list` entry (and so every
`hello.models` entry) carries an `execution` object beside `identity`. It says how the model runs
on this machine. It is not part of the identity pins, and it does not change them or
`backend_epoch`: a packed and an unpacked CPU load give the same pins. A host can read it as soon
as the load answers, before it runs a single token.

For a Qwen3.5 model on the CPU path:

```json
"execution": {"backend":"cpu","cpu_packed":false,"packed_bytes":0,"packed_bytes_needed":434765824,"packed_bytes_limit":67108864,"fallback_reason":null}
```

- `backend`: `"cpu"`.
- `cpu_packed`: `true` when the worker holds a panel copy of the weights (the fast path). `false`
  when every pass expands the weights from the file: the same bits, several times slower. Tell the
  person "this machine runs it slowly", or pick another machine.
- `packed_bytes`: bytes in the panel copy; `0` when unpacked.
- `packed_bytes_needed`: bytes a full panel copy needs. Unpacked because of the limit means
  `packed_bytes_needed > packed_bytes_limit`.
- `packed_bytes_limit`: the worker's `--packed-bytes-at-most`.
- `fallback_reason`: `null`, or the sentence saying why `backend: "auto"` could not use the Metal
  device it tried.

For a Qwen3.5 model on Metal: `backend: "metal"`, `packed_bytes: 0`, `packed_bytes_needed` (what
the CPU path would need), `packed_bytes_limit`, `fallback_reason: null`, `metal_device` (the device
name), `metal_family` (`"apple<N>"`, or `null` when the device reports no Apple family), and
`startup_check` (`passed`, `contract`, `max_abs_diff`, `max_scaled_diff`, `bound`,
`max_scaled_diff_quantised_batch`, `bound_quantised_batch`): the check that admitted the device.
There is no `cpu_packed` key on Metal.

A keepsake (`text_json`) model has no packed form and runs only on the exact CPU path; its object
is `{"backend":"cpu","fallback_reason":null}`.

**`observe --execution`.** `neon-decode observe CONFIG` prints the identity pins object exactly as
before; callers feed it back verbatim as `pins`. With `--execution` (accepted in any position, only
with `observe`, at most once) it prints one object instead:
`{"identity": <the same pins object>, "execution": {...}}`, the two keys of the `observe_only`
reply. `--execution` with `serve`, `qualify` or a self-check fails before anything starts.

### 2. A chip qualifies by measurement, not by name (Point 2)

**Backend choice.** `backend: "auto"` tries Metal where the build has it. If the device fails its
capability check, a pipeline, or its startup parity check, the model loads on the exact CPU path.
It is then a CPU model in every respect (CPU pins, `identity.backend: "cpu"`), and
`execution.fallback_reason` names the failure. On a build without Metal, `auto` runs on the CPU and
`fallback_reason` is `null`, since nothing was tried. `backend: "metal"` either runs on Metal or is
refused. `backend: "cpu"` never touches Metal. The CLI `observe` and single-model `serve` load with
`auto`, so on a Mac whose Metal device fails its checks they report and serve the CPU pins, and
print the reason on stderr (`neon-decode: backend auto runs this model on the exact CPU path: ...`).

**Refusals carry `detail`.** A refused backend keeps `code` and `message` `unsupported_backend`
and adds `detail`, a sentence fit to show to a person (the key `pin_mismatch` already uses): the
reason a Metal device failed; `this worker was built without Metal: Metal runs only in macOS
builds` (refused before the model file is read); `this worker has no CUDA backend`; and, for a
keepsake model asked to run on `metal` by a Metal build, `keepsake models run on the exact CPU path
only`. A name that is not a backend is `invalid_request`, without `detail`. Nothing is registered
after a refusal.

**Qwen3.5 Metal startup parity check.** Before the first Metal device of a process is created on a
chip, `neon-decode-qwen35-gguf` runs a fixed numerical check of the Metal path against the exact CPU
path (`src/startup_check.rs`, `src/metal.rs`).

- Inputs: two small synthetic Qwen3.5 models generated in memory (no file, no download), each with
  three gated-delta-net layers and one full-attention layer: `tiny` (F32 weights, F16 embedding)
  and `mixed` (Q4_K, Q5_K, Q6_K, Q8_0, BF16 and F16 blocks).
- Sequences: `tiny` has 7 token sequences and `mixed` 10: the five of the recorded Mac test, the
  mixture's own recorded sequence, and searched ones. Each is fed in one batch and one token at a
  time: 34 comparisons.
- Bounds: each path is held to the bound the Mac record used for it. `tiny` in both modes and
  `mixed` one token at a time: `2e-2 * (1 + |cpu|)` per logit (`startup_check::BOUND`,
  `crates/neon-decode-qwen35-gguf/tests/tiny.rs` lines 406, 699 and 706). `mixed` in one batch, the
  quantised GEMM path: `5e-2 * (1 + |cpu|)` (`startup_check::BOUND_QUANTISED_BATCH`, the same
  file, line 402).
- Pass rule: every Metal logit is finite and within its bound; where the CPU top-1 margin is too
  large for that bound to overturn, the greedy token must also be the same.
- The result is kept per device name and Metal library digest for the life of the process.
  `Device::startup_check()` and `metal::startup_check()` report it; `Device::info()` gives the
  device name and its Apple GPU family. A failing chip gets no Metal device: `Device::new` returns
  the reason as a sentence that names the bound applied.
- A result is kept only when the check ran to its end (a pass, or a completed comparison that
  missed a bound). A check that could not run (a fixture device that could not be built, a forward
  that returned an error) is reported with `incomplete` and tried again at the next load.
- A reason that reaches the wire names no filesystem path: when the Metal library is missing or
  has the wrong digest, the searched paths go to stderr only.
- **What a pass covers, and what it does not.** Both fixtures have head dimension 64, GDN state 32
  and at most 17 tokens per sequence. They execute 17 of the 21 pipelines: `q35_embed`,
  `q35_rmsnorm`, `q35_add`, `q35_swiglu`, the GDN kernels (`q35_conv1d`, `q35_conv_hist_update`,
  `q35_gdn_prepare`, `q35_gdn_step`, `q35_gated_rmsnorm`), the attention kernels
  `q35_qk_norm_rope_had`, `q35_kv_store`, `q35_attn_scores` and `q35_attn_softmax_v`, and the
  projections `q35_gemm`, `q35_gemm64`, `q35_matvec` and `q35_matvec8`. They never reach the four
  flash-attention kernels `q35_fa_vec`, `q35_fa_merge`, `q35_fa_stage` and `q35_fa_tile`, which
  run only for head dimension 256 (the tile pair only for chunks of 20 tokens or more) and are the
  only attention path of Recipe G (16 query and 4 KV heads of 256). Also not reached: the state-128
  instance of the GDN scan, the full 32-token tile store of `q35_gemm64`, prefill above 256 tokens,
  KV-cache growth past 1024 tokens, weight tensors above 128 MiB, cache cloning, the tied
  embedding head and the fused tensor forms. So a pass says that this chip computes the shared
  kernels at these small shapes as the M4 Max record did; it says nothing yet about the
  flash-attention kernels, the 128-state scan or long prefill. No Mac record gives a bound for
  those on a synthetic fixture; a fixture with head dimension 256 and a batch of 20 tokens or more
  is the next step, after one measurement on the M4 Max.
- The check has not yet run on any Mac. The first run on the M4 Max prints both measured maxima
  (`answer18_m4_check.sh`, step 2). If the quantised batch path measures under `2e-2` there, one
  constant (`BOUND_QUANTISED_BATCH`) tightens it. Of the 17 sequences only 6 have a Mac
  measurement (the five of `tiny`, and `mixed` on its own recorded sequence): a miss on one of the
  others, with `fixture mixed` or `searched` in the reason, is a bound to re-measure, not a broken
  chip.

**Keepsake bridge (`neon-metal-3abc`).** The live bridge admits a Mac by measurement, not by name:
the `Apple M4 Max` name comparison is gone. It needs macOS 15 or later, a GPU in
`MTLGPUFamilyApple7` or later, and the pipeline shapes the kernels require. It then passes a startup
parity check, once per process, before the first context is created. On 8 small score cases (K = 1
to 32, the legacy arm, the k1 register-page prefix, the wide and coop heads) and 10 decode cases
(W = 1 and 8, fp16 and q8, the v21 baseline and the production arms), the device and the compiled-in
C99 oracle must produce the same bits (`memcmp`, bound zero) in all 64 gating outputs. Those are the
outputs a caller receives: log-probs, non-finite flags, decode outputs, the complete caches after
append, and unchanged inputs and weights. The contract is `neon-metal-3abc-vs-c99/1: bit-exact
(memcmp) on log-probs, non-finite flags, decode outputs, appended caches and read-only inputs`; any
nonzero bound would be another contract and another `backend_epoch`. The three score intermediates
(final attention output, tile summaries, label logits) are compared too, 24 comparisons, but only
reported as advisory: a difference there is a finding, not a refusal. If the device is refused or a
gating bit differs, no context is created and the error names the case and the output.
`self-check-metal` prints the device, its Apple GPU family and the check, with its advisory counts,
as one JSON line. An oracle-only build (Linux) says that no device is live. The D = 128 score
pipelines (NM_FULL only) and `neon_coop_b16` (never dispatched) are compiled and shape-checked but
not compared. `model.load` never runs a keepsake model on Metal (`backend: "metal"` is refused for
`text_json`, and `auto` runs the exact CPU path), so this check cannot change a wire answer.

### 3. Records without home paths (Point 3)

Every record this package writes for hand-in names a file inside its record folder by its path
relative to that folder, and any other file by its file name, size and SHA-256. No record carries an
absolute path, because a path under a home directory names the user. Tool output copied into a
record (cargo and compiler messages, test logs, `strace` traces, `otool -L`) passes through
`redact_paths` from `record_paths.sh`, which writes the record folder as `<run>`, the package root
as `<package>` and the home directory as `<home>`. The `uname -a` line of `build.txt` has `<host>`
in place of the host name.

`check_no_home_paths.py` checks the records. It needs Python 3 and its standard library only:

    python3 -I check_no_home_paths.py [--allow REGEX]... [--quiet] FILE-OR-DIRECTORY...
    python3 -I check_no_home_paths.py --self-test

It reads each file, and every file below each directory, as UTF-8 text, line by line. A binary file
(a NUL byte in its first 8192 bytes) is skipped and listed as skipped. It prints one line per
finding, `path:line:column: rule: matched text`, then a count. It exits 0 when clean, 1 on any
finding, and 2 on a usage or read error.

It rejects:
- `/Users/<name>` or `/home/<name>` as a whole path component, and lower-case `/users/<name>` (a case-insensitive Mac volume) when `<name>` starts with a letter or an underscore (`unix-user-home`);
- `/root`, `/var/root` or `/private/var/root` followed by a slash (`root-home`);
- a drive letter and colon, `Users` and `<name>`, separated by a backslash, a slash or the JSON-escaped double backslash (`windows-user-home`);
- a URL whose scheme ends in `file` (`file:`, `git+file:` and the like) to any of these (`file-url-home`);
- a path token that starts with a tilde and a slash, or with a tilde, a user name and a slash (`tilde-home`);
- the literal values of `HOME` (`home-variable`) and of the user's home in the password database (`passwd-home`), when they are longer than one character.

It does not flag the bare words `/home` and `/Users`, the remap tokens `/builder`, `/src` and `/cargo`, placeholders such as `<name>`, `/Users/Shared` (in any letter case), the Windows `Public` and `Default` profiles, a numeric route such as `/users/42`, or anything inside a URL of another scheme such as `https:`. A URL ends at white space or at one of `,` `;` `"` `'` `)` `>`, so a home path joined to a URL by one of them is still found. The JSON-escaped slash counts as a slash. A path split across two lines is not detected. `--allow REGEX` drops a finding whose matched text the expression finds (for a deliberate fixture). `--quiet` prints only findings and errors.

Where it runs, and fails the run on a finding:
- as the last step of `answer18_m4_check.sh`, `answer15_m4_check.sh`, `answer13_talking_check.sh`,
  `answer11_talking_check.sh`, `answer10_check.sh`, `stage2_check.sh`, `measure.sh` and
  `m4_stage1.sh` (before the copy to `OUT_DIR`);
- on exit of `m4_stage2_g_smoke.sh` and `m4_stage2_g_diag.sh`, pass or fail. In these and in the
  `answer10`, `answer15` and `answer18` scripts, a record folder with a finding is never copied to
  `OUT_DIR`;
- at the end of `bench_above_pack.py`, on its JSON.

The test `tests/home_path_guard.rs` runs in every feature set. It runs `--self-test`, checks a clean
record and one record per rule, and checks the shipped package tree: exactly the files that
`PACKAGE.sha256` lists, and that list itself (in a development tree without `PACKAGE.sha256`:
everything under the package root except `target/` and `.git/`). So a file a runner leaves in the
package root does not fail it. It fails, and never skips, when `python3` or `bash` is missing.
Before the first run of this cut on a machine that ran an earlier cut, remove the old record folders
(`target/evidence`, `target/evidence-a1*`): a record of an earlier cut may still name the home
directory, and the check would fail the new run.

### 4. A release worker ignores the seven tuning variables (Point 5)

A release build ignores the seven `NEON_QWEN35_*` tuning and math variables:
`NEON_QWEN35_SCALAR_TILE`, `NEON_QWEN35_WIDE_D`, `NEON_QWEN35_METAL_GATHER`,
`NEON_QWEN35_SERIAL_ATTN`, `NEON_QWEN35_GEMM_F32`, `NEON_QWEN35_PREFILL_MV` and
`NEON_QWEN35_MATH_MODE`.

- They are read only when the Metal bridge is built with the non-default Cargo feature
  `metal-tuning-env` (root package and `neon-decode-qwen35-gguf`), which passes
  `-DNEON_QWEN35_ALLOW_TUNING_ENV=1` to `clang++`. Without the feature the six switches are off and
  the math mode is `fast`, exactly as with the variables unset, and no `getenv` is compiled in.
- A build whose bridge reads the variables names `metal-tuning-env` in `identity.features` and
  therefore in `identity.runtime`, whether the root feature or only the component crate's feature
  turned it on (the bridge that was built decides). Its pins can never equal a release build's
  pins: `identity::verify` refuses one against the other.
  `neon_decode_qwen35_gguf::METAL_TUNING_ENV` tells which build this is, and a bridge object built
  the other way is refused as stale.
- The diagnostic probes of `m4_stage2_g_diag.sh` therefore run a separate probe binary built with
  `metal-tuning-env` in `target/probe`; the script fails unless that binary's `features` name the
  feature, records its size and SHA-256 under `bisect/`, and checks that the primary binary is a
  default build. `s7_g` accepts `NEON_S7_WORKER` (the probe worker) only with `--bisect-builtin01`
  and refuses a `metal-tuning-env` worker for any strict or timed pass.
- Two other names are not tuning variables and remain. `NEON_QWEN35_METALLIB` is read at run time,
  only by a build without an embedded Metal library, as the path of the external library; its bytes
  are pinned by SHA-256. `NEON_QWEN35_EMBED_METALLIB` is read by the build script at build time;
  `0` ships the library as an external file.

### 5. Verification entry

`answer18_m4_check.sh` + `M4-TESTS.proposed.json` (`ne-decode-answer18-m4-r1`) run on Linux and on
the M4 Max. See "Exact commands & aggregates".

## What Answer 15 added (`--packed-bytes-at-most`, >64 MiB Q4_K_M bench, M4 ARM prep)

Answer 15 was built on the approved fast Linux package `code/neon-decode-cpu-fast-neon/`
(`fc08d95e...`, executable `31f721e1...`) with 0 new crates and, at that cut, 0 wire protocol
changes (all 76 recorded Answer 13 frames remain locked).

1. **Configurable weight-packing ceiling (`--packed-bytes-at-most BYTES`, Point 3):**
   - Worker start CLI flag `--packed-bytes-at-most <BYTES>` or `--packed-bytes-at-most=<BYTES>`
     for `serve` and `observe` (also accepted as optional `packed_bytes_at_most` in startup
     `CONFIG` JSON, with CLI overriding `CONFIG`).
   - Default: **`67108864` bytes (64 MiB)** (`PACKED_BYTES_AT_MOST`).
   - Passing **`0`** disables Qwen3.5 CPU F32 weight-panel packing completely (zero packed copy).
   - Invalid values (negative, signed, non-numeric, empty, overflow, duplicate, unknown `--*`
     flag, or passed to `qualify`/`self-check-*`) fail closed before socket bind.
   - **Wire protocol unchanged at Answer 15:** `hello`, `stats`, `model.load`, `model.list`,
     `generate`, and `eval.run` kept their exact schemas and `gpu_bytes` retains its meaning.
     Answer 18 is the intentional wire revision that reports packing: the `execution` object
     above (`model.load`, `model.list`, `hello.models`), beside `identity` and never inside it.
2. **Deterministic `>64 MiB` Qwen3.5 `Q4_K_M` benchmark fixture & harness (Point 2):**
   - `examples/make_qwen35_above_pack.rs` generates a deterministic valid GGUF v3 Qwen3.5
     hybrid model (`8` layers = 6 GDN + 2 full GQA attention, `embd=1024`, `ff=3072`, Recipe G
     `Q4_K`/`Q5_K`/`Q6_K`/`Q8_0`/`F16` mix; `~67.6 MiB` on disk, `~434 MiB` expanded F32
     panels — exceeding 64 MiB both on disk and in expanded matrices).
   - `bench_above_pack.py` interleaves live `AF_UNIX` device-mode workers (before locked
     `f2f1174d`, after default 64 MiB unpacked, after `--packed-bytes-at-most 0`, and after
     raised `--packed-bytes-at-most 536870912`), reporting decode tok/s, first-token latency,
     kernel `/proc/<pid>/status` `VmRSS`/`VmHWM`, and 0-diff full-F32 logit bit-identity.
3. **M4 Max ARM64 portable-path verification script & queue entry (Point 1 & 4):**
   - `answer15_m4_check.sh` (queue entry `ne-decode-answer15-m4-r1`; `M4-TESTS.proposed.json` now
     proposes the Answer 18 entry instead) runs all 5 offline Cargo test suites plus
     release-mode `neon-decode-keepsake-math` + `neon-decode-qwen35-gguf` tests on ARM64,
     builds the stripped Darwin release binary (`<= 2,500,000 B`) + external
     `qwen35_metal.metallib` + `RELEASE-RECORD-darwin.json`, and captures/verifies all 12 live
     Darwin `AF_UNIX` wire exchanges.

## What Answer 10 adds (backward-compatible with Stage 1.1 & Stage 2)

1. **One worker per device (`mode: "device"`, `src/device.rs`):**
   - Launch `neon-decode serve CONFIG SOCKET` with `{"mode":"device"}` and **no**
     inherited `model_fd`. Both `gpu_budget_bytes` and `pages` are optional at
     startup and in `model.load` (omitted = device memory / unbounded pages).
   - `hello` advertises `mode: "device"`, `models: []`,
     `capabilities.models = {"dynamic": true, "ops": ["model.load", "model.unload", "model.list"]}`,
     and `capabilities.eval`.
   - `model.load`: accepts one read-only sealed FD via `SCM_RIGHTS` (checked
     identically to `model_fd`), supports `backend: "auto" | "cpu" | "metal" | "cuda"`,
     verifies `pins` **before** publishing into the handle registry (`pin_mismatch`
     frees everything cleanly), supports `observe_only: true`, and refuses
     oversized loads with `insufficient_memory` carrying exact `asked`, `free`,
     `budget`, `used`, and `loaded_handles` (zero silent eviction).
   - `model.unload`: `{"handle": "...", "force": false|true}` (`force=false`
     refuses `model_busy` if in-flight calls or live sessions hold the handle;
     `force=true` cancels in-flight calls, drops live sessions, waits for clean
     unwind, and releases buffers/pages).
   - `model.list`: deterministic sorted list of loaded handles with `identity`,
     `worker`, `sessions`, `in_flight`, `gpu_bytes`, and `cache_pages`.
   - Call routing: `generate`, `session.*`, and `eval.run` accept `"model": "<handle>"`
     (optional when 1 model is loaded, required when `>= 2`).
   - **No hard caps** on `top_k`, loaded handles, sessions, probes, tasks, or `max_tokens`.
2. **Locked `eval.run` (`src/eval.rs`, identical on single-model and device workers):**
   - Request carries `input: {"encoding": "eval_json", ...}` via `SCM_RIGHTS` FD
     holding ordered `probes` (`token_ids` | `text_json` | `chat_json`,
     optional `teacher_force_ids`, per-probe `score_ids`, `max_tokens`,
     `temperature`, `top_k`, `top_p`, `seed`, `stop_ids`) and `tasks`
     (`text_json` | `chat_json`, `max_tokens`, `temperature`, `seed`, `stop_ids`).
   - `logits.mode == "top_k"` (default): exact pre-sampling `f32` `(token_id, logit)`
     pairs sorted descending with lowest-ID tie-break (`+0.0 == -0.0`), arbitrary
     `k` up to `vocab_size`, plus exact `score_ids` logits and `f64` `lse`.
   - `logits.mode == "full"`: exact `[total_positions, vocab_size]` little-endian
     `f32` matrix returned via one `SCM_RIGHTS` `logits_f32` FD with
     `{offset_rows, rows, vocab_size, sha256}` per probe and top-level `logits_sha256`.
   - Response includes exact `worker` verbatim from `hello` / `model.load` and
     `prompt_ids_sha256` on every probe and task.

## CPU arithmetic: rows side by side, same bits

Both CPU paths compute 32 weight rows at a time and send a prompt through the
layers in blocks (32 tokens for keepsakes, 48 for Qwen3.5). Every sum keeps
its left-to-right order inside its own SIMD lane, so **every logit has the bits
of the scalar code**, which stays in the tree as the definition
(`neon-decode-keepsake-math/src/lib.rs`, `neon-decode-qwen35-gguf/src/cpu.rs`).

* `crates/neon-decode-keepsake-math/src/simd.rs`: F32 panels, attention sums and
  a vector `exp` that follows glibc's `expf`. On a libm that answers ten witness
  inputs differently the scalar call is used instead. Every `unsafe` AVX2 call
  stands behind runtime feature detection (`wide()`) and a runtime `assert!` of
  the slice lengths its pointer reads require.
* `crates/neon-decode-qwen35-gguf/src/engine.rs`: `CpuPlan` (`new`,
  `with_packed_bytes_at_most`, `packed_bytes`, `total_matrix_packed_bytes`) and
  its `forward`. Every `unsafe` AVX2/FMA call stands behind runtime feature
  detection and a runtime `assert!` of all required buffer lengths.
* AVX2 + FMA are detected at run time. Other machines (including Apple Silicon
  ARM64) run the same loops in portable Rust; there is no build flag to set.
* A Qwen3.5 model whose matrices take at most `--packed-bytes-at-most` (default
  64 MiB = `67108864` bytes; `0` disables packing) as F32 gets a panel copy at
  load. `gpu_bytes` on the wire stays the file length and does not count it.
  Larger models are expanded panel by panel from the file on each pass.
* `[profile.release]` compiles these two crates and `sha2` at `opt-level = 3`,
  everything else at `z` as before, so `hot3` in `measure.sh` no longer differs
  from the shipping build.

```sh
cargo test --release -p neon-decode-keepsake-math -p neon-decode-qwen35-gguf
# exp on all 2^32 inputs against this machine's libm, half a minute:
cargo test --release -p neon-decode-keepsake-math -- --ignored
```

## Exact commands & aggregates

* **Answer 18 full offline verification (Linux, or the M4 Max where it drives the Metal device):**
  ```bash
  bash answer18_m4_check.sh
  ```
  Everything `answer15_m4_check.sh` does, and: on Darwin, first and alone, the Qwen3.5 Metal
  startup parity check with its measured numbers; the Qwen3.5 crate built with
  `metal-tuning-env` and the identity taint of that feature; `observe` and
  `observe --execution` of the release binary on the model of `make_qwen35_above_pack` (pins
  byte-identical with and without the option; on Linux `cpu_packed: false` with
  `packed_bytes_needed > packed_bytes_limit` at the default limit and `cpu_packed: true` at a
  raised one; on Darwin the Metal fields); on Darwin `self-check-metal` of the release binary
  (keepsake bridge: device, Apple GPU family, bit-exact startup check); last, the home-path check
  of the record folder. Aggregates written to `target/evidence-a18/` (or `$OUT_DIR`): the files of
  Answer 15 below and `qwen35-metal-startup-check.log` (Darwin), `qwen35-metal-tuning-env.log`,
  `metal-tuning-env-identity.log`, `above-pack-model.log`, `observe-config.json`,
  `observe-pins.json`, `observe-execution.json`, `observe-execution-raised-limit.json`,
  `observe-execution-check.log`, `self-check-metal.log`, `self-check-metal.stderr.log` and
  `self-check-metal-check.log` (Darwin). Remove `target/evidence*` of an earlier cut first.
* **Answer 15 full offline verification (Linux or M4 Max Darwin, 0 GPU):**
  ```bash
  bash answer15_m4_check.sh
  ```
  Verifies `PACKAGE.sha256`, `Cargo.lock` external SHA-256, `cargo-deny`, all 5
  offline `cargo test --frozen --offline` suites plus release-mode portable-path
  tests (`neon-decode-keepsake-math`, `neon-decode-qwen35-gguf`), builds the
  stripped release binary (`<= 2,500,000 B`, plus external `qwen35_metal.metallib`
  on Darwin), archives `neon-decode` + `RELEASE-RECORD-<os>.json`, and runs +
  verifies all 12 live `AF_UNIX` + `SCM_RIGHTS` Answer 13 wire exchanges.
  Aggregates written to `target/evidence-a15/` (or `$OUT_DIR`):
  `build.txt`, `package-check.log`, `external.lock`, `deny.log`, `workspace.log`,
  `all-features.log`, `keepsake-device.log`, `qwen35-device.log`,
  `co-residency-device.log`, `portable-release-tests.log`, `neon-decode`,
  `RELEASE-RECORD-<os>.json`, `RECORDED-WIRE-BYTES.md`, `recorded_wire/*.json`,
  `recorded_wire/SUMMARY.json`, `record-wire.log`, `verify_answer13_wire.log`.
* **Answer 15 Point 2 `>64 MiB` Q4_K_M before-vs-after benchmark (Linux):**
  ```bash
  cargo run --frozen --offline --release --no-default-features --features qwen35 \
    --example make_qwen35_above_pack -- /tmp/qwen35-above-pack-q4km.gguf
  python3 -I bench_above_pack.py BEFORE_BIN AFTER_BIN /tmp/qwen35-above-pack-q4km.gguf \
    --rounds 7 --gen-tokens 16 --json target/evidence-a15/bench-above-pack.json
  ```
* **Answer 10 / 13 legacy scripts (kept intact):** `answer13_talking_check.sh`, `answer10_check.sh`, `verify_answer13_wire.py`, `verify_answer10_offline.py`.

---

## Stage 2 / Recipe G (inherited)

This workspace extends the approved Stage 1.1 code with an opt-in **plain
Qwen3.5 GGUF** backend. No draft, MTP, MLX, sampled decoding, vision input
or remote resolver. The frozen plain stock comparison is under `s7/v1/G/`.
Read [RECIPE-G.md](RECIPE-G.md) for the fd-0 launch, math, gates and limits.
[PARITY-AUDIT.md](PARITY-AUDIT.md) maps the parity candidate to b13468
kernels, describes the fast prefix diagnostic and lists unverified items.

* Fleet Linux: `bash stage2_check.sh` (offline Cargo, no GPU). Set
  `NEON_QWEN35_GGUF` to include the real-header and 20-prompt Rust gate.
* Sealed M4 Max: `M4-TESTS.proposed.json` → `answer18_m4_check.sh` (or
  `m4_stage2_g_diag.sh` for 9B parity).
* Stage 1.1 entry points/configs remain supported. In particular, chat
  **without** a model descriptor still uses the reference fixture. The notes
  below describe that inherited path, not the new Recipe G launch.

## Stage 1.1 reference and keepsake paths

Apache-2.0, Rust 2021, Linux x86_64 and macOS arm64. One Unix worker,
Codec v1.3 (`v=1`, `worker.kind="neon-decode"`). The production executable
has no model resolver, downloader, Python runtime, network client, or external
inference service. No new registry packages relative to seam-v2. `crates/`
and `metal/` are the 3abc engine and native sources; Answer 18 changed the
bridge files `metal/neon_3abc_host.mm`, `metal/neon_3abc_cpu_oracle.c`,
`metal/neon_3abc_abi.h`, `metal/bridge_internal.h` and the `neon-metal-3abc`
crate (chip gate and startup check, above); the oracles and shaders are unchanged.

* **Whole:** `--no-default-features --features mini,lean,keepsake,room-turn,metal`.
  `mini` + `lean` are the shipping chat renderer and tokenizer; `hf` is the
  offline test oracle. Default features are empty for the bare size baseline.
* **`text_json`** runs actual F32 Llama weights on `cpu` on either platform.
  **`chat_json`** still runs `ref-stub` synthetic logits, with the existing
  `snapshot_v1` and session operations. No chat fallback on a keepsake launch.
* `self-check-room-turn` exercises paged KV, forks, snapshots, score, suffix
  batching and 50 turns of plain vs ngram-copy replay. `self-check-metal`
  checks SDPA edges and q8_0 score matrices against the component oracles.
  The latter runs live Metal on Darwin and the C99 CPU bridge on Linux.
  The live bridge admits a Mac by measurement, not by name: macOS 15+, a GPU in
  `MTLGPUFamilyApple7` or later, the pipeline shapes, and a bit-exact startup
  check against the C99 oracle (see "What Answer 18 adds", 2). Only the M4 Max
  has a record so far. Use the targeted member/default-feature test in `measure.sh`:
  `--workspace --all-features` alone selects the member's CPU oracle as well,
  which disables live Metal and is not evidence of GPU parity.
  These CLI paths keep the engines and embedded shader sources reachable
  under full LTO. They are conformance workloads, **not** GPU model loading or
  a wire `session.score` implementation. Neither is invoked on startup.

## Launching a keepsake

```json
{"pages":2,"input_encoding":"text_json","model_fd":0}
```

Pass this JSON as a **config file**, not via stdin. Supply the complete plain
GGUF v3 file by value on inherited fd 0 separately to `observe CONFIG` and
`serve CONFIG SOCKET`. Use a sealed Linux memfd reopened read-only or a private
0600 file closed writable, reopened read-only and unlinked on Darwin. A regular
read-only file is accepted; Linux seal checks apply when F_GET_SEALS succeeds.
The worker reads from offset zero with pread, checks size and EOF, hashes and
parses that same copy, then closes fd 0. No model path, template, tokenizer
sidecar or drafting. No Metal device initialization in observe or serve.

`observe` returns pins. For `serve`, add `pins` to the same config. Model and
tokenizer must both be the same `blake3:<lowercase hex>` (default) or both
`sha256:<lowercase hex>`; template is `none`. The tagged digest is also the
model ID in hello and optional generate `params.model`. Kernel SHA-256 is the
executable SHA-256 (static CPU kernel). Use the approved release record for
runtime trust and the vault digest for content trust, **not** a worker's own
claims. Pin failure precedes bind and `ready`. `qualify CONFIG SOCKET` uses
only the expected pins and wire; it does not need a model descriptor.

`hello.capabilities.input_encodings` contains just `text_json`. Send one
`generate` at its epoch with the usual region descriptor, encoding `text_json`,
and exactly one string field in UTF-8 JSON: `{"text":"moon"}` (15 bytes).
The embedded SPM table maps each normal scalar to one ID; space uses `▁`, LF
uses normal LF or `<0x0A>`. Always one initial BOS, no added EOS, template,
special-token parsing, normalization or escape expansion beyond JSON decoding.
No literal `▁`, unknown characters, invalid UTF-8, duplicate keys or extra keys.
`prompt_ids + max_tokens` must fit both the model context and `pages * 256`.
No chat limit, rollover or retry. Invalid input fails before `accepted` with
only `invalid_input`; encoding mismatch is `unsupported_encoding`. The probe
uses `{"text":""}` (11 bytes), `{"temperature":0,"max_tokens":1}` and no
stream. A matching receipt for one sampled ID qualifies even when it is EOS.

Parameters default to `temperature=0`, `top_k=0`, `top_p=1`, `max_tokens=1`,
`seed=0`, `return_token_ids=false`; `min_p` may only be absent or zero. No `n`.
Zero temperature uses exact lowest-ID greedy. Otherwise sort by descending
logit, breaking ties by lowest ID; apply top-k (zero disables), the smallest
prefix reaching top-p under the unscaled, renormalized softmax, then temperature
and a categorical draw in that order. MT19937 uses `seed as u32`; two tempered
words, low then high, form a fraction `(lo + 2^32 * hi) / 2^64` in f64, clamped
below 1. No promise of bit-identical floating-point behavior across libm or
llama.cpp builds.

Output is only the untrimmed suffix, including when streaming. EOS counts in
all token totals and optional IDs but produces no text. The first ID always
causes `first_token`; on EOS the reason is `stop`, otherwise `length`. Because
even an invalid **output** byte sequence must be refused before acceptance,
the worker samples once, validates the whole suffix, then publishes sequenced
events. Thus streams are buffered, not low-latency live display. TTFT measures
the first sample from request processing, not delivery. The socket reader can
process cancel independently. A text worker offers no chat sessions.

## Reproduction and evidence

```sh
# On the build worker with a populated Cargo cache, from this directory:
bash measure.sh
bash run_specimen.sh --fixture target/evidence/neon-decode
bash run_specimen.sh /absolute/path/to/sample/model.gguf target/evidence/neon-decode
```

`run_specimen.sh` accepts the **public moon case only** (not private prompts).
With no binary argument it prefers the measured artifact or builds the whole
release. It runs a Rust supervisor and writes `SPECIMEN-REPORT.json` in the
invoking directory (override `SPECIMEN_REPORT`). `--fixture` generates a new
synthetic file in memory: 360 IDs, D128/F480, four heads, two blocks, context
512, frozen SplitMix64 blocks, independent f64 forward and a ridge-fit head.
It is **not** the designers' file. The report distinguishes the published
SHA-256, validates exact greedy IDs including EOS and records seeds 35/36/35.
Negative cases check the first frame, file pins, fd mode, EOS-only qualification,
invalid output bytes and page limits. No real weights ship here.

When installed, `llama-tokenize` and `llama-cli` (`llama-completion` on new
releases) on PATH or under `$LLAMA_CPP`
provide separate tokenizer and CPU greedy checks. Both raw logits and generation
use F32 KV with Flash Attention **off**, not the CLI's default auto/half
path. Record seed matches separately; ranking nearly tied alternatives is
sensitive to this setting even on the same CPU. With headers
and a shared libllama, `oracle/prepare.sh` also builds `oracle/llama_logits.cpp`
as a **separate test tool** to compare 23 full rows (tolerance 0.0005 × (1 +
absolute reference logit), exact argmax); or set `NEON_LLAMA_LOGITS` to that
executable. Missing comparisons are reported, never counted as passes. The
worker itself does not link to llama.cpp or invoke another decoder.

`measure.sh` uses `SPECIMEN_GGUF` or `sample/model.gguf`, otherwise the fixture.
A file supplied here triggers the additional `official_moon_wire` child test
and **must** have SHA-256
`dce6ed012afd265b235debe829403760082fe992ad6046569a3b1d218678f3e6`.
Its plain BLAKE3 is `afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a`.
Expect the greedy `moon` suffix `" over water.\n月夜猫。\n"` and IDs
`[259,338,345,328,341,259,346,324,343,328,341,273,13,354,355,356,359,13,2]`.
This gate is specific to the public test asset, not a worker restriction.
`target/evidence/` gets the stripped whole `neon-decode`, release record (and OS
copy), package ID, test logs, `SPECIMEN-REPORT.json`, companion `specimen-3.json`,
`trade.tsv` and `SIZE.md`. The speed comparison is the median of seven warm
wire calls including prefill and EOS, not a kernel-only or cold-start rate.
Only `opt-level="z"` ships. The receipt is taken from that copied binary and
checked against the external hash. Use `M4-TESTS.example.json` and `m4_stage1.sh`
for the live Darwin line. No benchmark claims are made by the source package.

## Fleet run

Use a clean path without spaces on a CPU build worker. Also run natively on Apple
silicon to exercise the non-Linux descriptors. Use a current stable Rust (manifest
floor 1.85), Bash, jq, cc, ar, ps (Linux), cargo-deny, cargo-bloat, and the platform's size tools
(GNU binutils and sha256sum on Linux; Command Line Tools and shasum on macOS).
The dependency cache must already contain the reviewed `Cargo.lock` closure,
including optional dependencies and transitive manifests. Do not regenerate the
lock. `measure.sh` uses frozen offline builds; a missing dependency is a hard
failure. No Python is needed for the Rust suite or the size probe.

The integration suite starts **real child processes**. The external asset gates
and supervisor are ignored by ordinary `cargo test`; the script always runs the
supervisor. It runs the asset gates if any asset variable is set, requiring all
six and checking that one test actually executed for each gate. With none set
the skip is explicit. Set `Q3`, `Q35` and `G4` to
absolute, read-only snapshot directories containing the files below. The last
column names the template source; the Qwen3 template is extracted from the JSON
string by the worker. No weight shards are needed or read.

| Variable | Repo | Revision | Files |
|---|---|---|---|
| Q3 | Qwen/Qwen3-0.6B | `c1899de289a04d12100db370d81485cdf75e47ca` | tokenizer.json, tokenizer_config.json |
| Q35 | Qwen/Qwen3.5-0.8B | `2fc06364715b967f1860aea9cf38778875588b17` | tokenizer.json, chat_template.jinja |
| G4 | mlx-community/gemma-4-26B-A4B-it-qat-4bit | `0e3cbab38ce568cf6e23543010d08d03b731910c` | tokenizer.json, chat_template.jinja |

```sh
export NEON_QWEN3_TOKENIZER="$Q3/tokenizer.json" NEON_QWEN3_TEMPLATE="$Q3/tokenizer_config.json"
export NEON_QWEN35_TOKENIZER="$Q35/tokenizer.json" NEON_QWEN35_TEMPLATE="$Q35/chat_template.jinja"
export NEON_GEMMA4_TOKENIZER="$G4/tokenizer.json" NEON_GEMMA4_TEMPLATE="$G4/chat_template.jinja"
bash measure.sh
```

For disjoint mounted files set the six environment variables individually. The
script checks PACKAGE.sha256, sets `CARGO_NET_OFFLINE`, enforces the license/feature
checks, runs tests and builds the **same executable** in six configurations:
`bare`, `mini,lean`, + `keepsake`, + `room-turn`, + `metal`, then that same
whole build at opt-level 3.
The default release profile is `opt-level="z"`, full LTO, one codegen unit, stripped, panic abort.
No fixture or constant-only benchmark entry point replaces the worker. The local
asset options in `serve` and `observe` keep the actual renderer, encoder and decoder reachable
under LTO. The bare reference renders `role:content` lines and tokenizes UTF-8 bytes.
Renderer-only and tokenizer-only builds keep the respective other half at this baseline.

* `target/evidence/SIZE.md` and `sizes.tsv`: on-disk bytes from `wc -c`, differences
  relative to bare, hashes, toolchain, dynamic library names and platform sections.
  This is the program size, not the size of the OS, model files, Cargo target tree or
  unstripped binaries. Compare only like platforms/toolchains. Inspect any non-system
  library separately before claiming a shipped footprint.
* `*.crates.json`, `*.crates.tsv`: `cargo bloat --crates -n 0` on a separate
  unstripped companion with the same features. Symbol attribution is approximate
  under LTO. Do not sum it to infer stripped bytes. Report unknown symbols too.
* `licenses-features.tsv` and `Cargo.lock`: resolved audit inputs. Review all entries,
  not just the deny list. The HF arm uses `tokenizers` 0.22.2, no defaults, only
  `fancy-regex`; no hub, HTTP, onig, esaxx C++ or progress-bar features.
* `supervisor.txt`: outside-process spawn-to-first-**token** on a new process, RSS
  after that call and after repeated calls, paired whole-call median/p95 and repeat
  noise, and 32K/128K snapshot export/import times. New process does **not** mean
  flushed OS file caches. These are mock measurements only. No timing/size gate is
  computed in the worker. The paired order alternates A/B/A and B/A/B, with the
  absolute difference of repeats as the noise sample; durations are microseconds.
* `*.identity.json`: `observe` on each measured binary. The script checks the
  canonical compiled features and executable digest against the row.
* `*.gates.txt`: the pinned corpus (`lean,hf`), prompt (`mini,lean` and `mini,hf`),
  and decode/stream (`mini,lean` and `lean,hf`) tests. The supervisor uses the
  mini,lean seam with the reference fixture pipeline.

For focused reruns, with the six file variables set:

```sh
cargo test --frozen --offline --release --no-default-features --features lean,hf \
  --test corpus_gate lean_vs_hf_corpus_gate -- --ignored --exact --nocapture
NEON_RENDERER=mini NEON_TOKENIZER=lean cargo test --frozen --offline --release \
  --no-default-features --features mini,lean --test worker stock_prompt_gates -- --ignored --exact --nocapture
cargo test --frozen --offline --release --no-default-features --features mini,lean \
  --test worker decode_and_stream_gates -- --ignored --exact --nocapture
```

## Chat worker and protocol (reference path)

`observe CONFIG` reports **observations**, not trust. The supervisor must independently
verify the chosen build/assets, then supply the complete expected identity in `pins`.
`serve CONFIG SOCKET` validates every pin before binding. An absent/mismatched version,
compiled feature set, backend, kernel SHA-256, model, template, tokenizer or draft
identity keeps it down. `features` is `bare` or a comma-joined subset in canonical
`mini,lean,hf,keepsake,room-turn,metal` order; it is part of `runtime` and snapshot compatibility too.
Re-observe and independently verify pins after changing builds.
The executable itself is the library for the statically linked reference kernel. The
reference model and optional mock MTP manifest are deterministic fixtures, not verified
external artifacts; build evidence stays `unknown`. The process incarnation is separate.

```sh
# Demo ONLY: self-pinning is not production artifact verification.
cargo build --release --frozen --offline --no-default-features --features mini,lean
exe=target/release/neon-decode
d=$(mktemp -d /tmp/nd.XXXXXX); chmod 700 "$d"
printf '%s\n' '{"pages":512,"drafting":true}' > "$d/config"
"$exe" observe "$d/config" > "$d/observed"
jq --slurpfile pins "$d/observed" '.pins=$pins[0]' "$d/config" > "$d/launch"
"$exe" serve "$d/launch" "$d/s" & pid=$!
# After the worker prints ready:
"$exe" qualify "$d/launch" "$d/s"
# The supervisor normally sends drain then shutdown. To end this manual demo:
kill "$pid"; wait "$pid" || :
rm -f "$d/config" "$d/observed" "$d/launch" "$d/s"; rmdir "$d"
```

An asset configuration adds `renderer` (`mini`), `template_file`,
`tokenizer` (`lean` or `hf`), `tokenizer_file`, and `bos_token` (`<bos>` for Gemma,
empty otherwise). Compile with the corresponding features. Assets are local,
trusted, pinned files; the template interpreter is **not** a sandbox for untrusted
programs. Jinja must never be supplied in a generation frame. Input is a single
SCM_RIGHTS descriptor for `{messages,tools?}` JSON. The envelope stays v=1; optional
fields and ops are capabilities. `src/client.rs` exposes a sync client, a streamed
callback with top-level scheduling fields, and a thread-backed Future. Raw frames and
FD send/receive are public for testing cancellation. No token-ID input is accepted.

1. `hello` supplies a 32-hex epoch. Echo it on calls/session ops. `qualify` sends
   the fixed one-token, temperature-zero, thinking-off request and checks the receipt.
2. `generate` returns `accepted`, `admitted`, `first_token`, optional `token` events
   and `final` or `released`, numbered from zero. `params.return_token_ids` defaults
   off. When on, all sampled IDs (before display filtering) and SHA-256 of the prompt
   IDs as u32 LE are in the final. The reference stops at `max_tokens`, not a model EOS.
3. Do not export a speculative branch. Use `session.create`, `session.append`
   (canonical chat), `session.suffix_commit`, and `session.checkpoint` to publish.
   Export the **exact** checkpoint; check the output descriptor, length, SHA-256
   and epoch. The checkpoint digest is separately personalized BLAKE2b-256 of i64 LE.
4. In the new process create an empty session, import the region, validate `staged`,
   then publish, fork and `session.generate` the full new chat. Only a matching
   complete recurrent frontier may attach. The fork is single-use. `session.drop`
   cancels claimed branches and waits for release. See `tests/worker.rs` for bodies.

## Chat token display and stream boundaries

`lean::Tokenizer::decode` and `stream_decoder` use the same validated chain.
A null/absent decoder space-joins surviving tokens as in tokenizers 0.22.2.
Explicit identity and a terminal Fuse concatenate. Supported stages are
ByteLevel, ByteFallback, Fuse, literal Replace (no Regex), Strip, Metaspace and
nested Sequence. Unknown types, fields or malformed options fail at load.
ByteLevel encoding options never remove a decoded space. Strip counts characters
per token, not bytes. Metaspace respects the first-token rule; the legacy
`add_prefix_space` flag is also accepted. Intermediate Fuse or ByteLevel stages
must pass **one** token to a following transform and may buffer until the end.

* ByteLevel inverts the GPT-2 alphabet, falling back to the entire original token
  if any character is unmapped. An incomplete UTF-8 suffix waits across IDs.
* Gemma's ByteFallback must wait for the end of a contiguous `<0xNN>` run:
  stock rejects the **entire run** if any part is invalid, producing one U+FFFD
  per byte. Even a valid scalar cannot safely be committed sooner. This differs
  from ByteLevel's lossy UTF-8 rule. Call `finish()` on every successful stream.
* Unknown IDs are errors in lean and the Prompt wrapper; raw stock decode would
  silently drop them. `skip_special_tokens=true` skips only marked specials,
  before decoding. The HF oracle streams stock decode at safe boundaries for
  the admitted chains; unknown HF exception chains wait for `finish()`.
* `generate` uses the real stream decoder for real tokenizers, even for the
  non-streamed response. It skips specials for display. `first_token` measures
  the first sampled ID, not the first nonempty piece. A `token` event is a text
  chunk, not an ID count; no empty chunks are sent. The byte fixture alone maps
  reference picks to letters. No model-specific phase/tool parser is implied.

## Chat guarantees and limits to check on target

* `DecodeBackend` owns the device-specific cache and its portable tensor layout.
  The Rust verifier commits target picks only. Exact ties go to the lowest ID;
  `compare` rejects unequal widths and reports every flip, including unmatched tails,
  with both available top-two margins. The fixture verifier is sequential at width 4,
  not a batched speculative GPU kernel. The chat path does not initialize an accelerator.
* FIFO scheduling (minor 3, **update=false**, no `schedule` op), four call slots,
  one prefill at a time, grant revision checks. Each logical page covers 256 tokens.
  The `pages` bound covers retained, staged and working cache reservations, not
  process RSS, transient serialized copies, input text, template/tokenizer tables,
  queue metadata or socket buffers. No eviction policy. Insufficient capacity fails
  rather than overcommitting. The reference region limit is 16 bytes/token of page
  capacity plus 1 MiB of metadata, separate from the 64 MiB envelope cap. A generation
  asks for 1 through 1,048,576 output tokens and must still fit the page budget.
* Snapshot v1 uses canonical compact sorted UTF-8, integer metadata only (i64/u64,
  depth at most 120), contiguous checked LE tensors and exact compatibility. The
  reference stores `int32` KV/recurrent bit patterns plus `int64` IDs. It checks state
  against replay on import and continues with the **deserialized** state. Optional
  tags are codec-tested but not declared by this backend. No cross-worker import.
* Linux requires write/grow/shrink seals and also sets SEAL when creating. Elsewhere
  a 0600 file in the private socket directory is closed writable, reopened read-only,
  checked and unlinked. Read-only is not proof against another writer. The host hashes
  the single copy it actually uses. The trusted sender must not truncate a mapped
  object. Only Linux and macOS are intended targets.
* MiniJinja covers the pinned chat/tool subset, not all Jinja. `tojson` preserves
  Unicode and insertion order by default, without HTML escaping. It supports
  `ensure_ascii`, integer `indent` and `sort_keys=`; custom separators are not
  supported. For exotic floats, arbitrary Python object printing or alternative
  normalizers, run new stock gates before use. The lean loader accepts selected BPE
  and Unigram pipelines, no offsets, postprocessor, dropout or precompiled charsmap.
  All three stock assets here are BPE; Unigram coverage uses synthetic vocabularies.
  The reference backend picks IDs 0–25, not actual model tool calls or reasoning.
* The chat gates use no GPUs or network. The Metal checks do run on the GPU on macOS.

## Reference fixture provenance

* `tests/fixtures/corpus.json` pins the three digests, multi-domain texts,
  SplitMix64 seeds, edge atoms, two-sided contexts and stock ID hashes. Rust
  checks the generated input hash too. All real added tokens have `single_word`,
  `lstrip`, `rstrip` off; a separate tiny overlapping vocabulary tests them on.
* `chat.json`: Transformers 5.5.0 `render_jinja_template`, Jinja2 3.1.6,
  `add_generation_prompt=true`, per-case `enable_thinking` and `add_vision_id`,
  BOS as above; tokenizers 0.22.2 `encode(add_special_tokens=False)`. The 13
  ordered cases per model include the three original prompts, histories, nested
  and parallel calls, role:tool responses with and without system, thinking,
  media placeholders, pending calls and model-specific continuations. Rust
  checks bytes, IDs, u32-LE SHA-256, and final UDS prompt digest. `chat_refusals.json`
  covers the eight explicit Qwen3.5 template errors.
* `decode.json`: stock 0.22.2 whole decodes, including all added tokens, byte
  runs and broken/truncated UTF-8. Invalid IDs are separate negative inputs.
  A deterministic UDS probe also forces real split-byte tokens and EOF flush.

The optional Python `oracle/` scripts are **development tools only**, never invoked by
Cargo or the worker. Use the same six read-only file variables. Python 3.11 with
Transformers 5.5.0, Jinja2 3.1.6, tokenizers 0.22.2 and the MiniJinja 2.12.0 wheel:

```sh
export HF_HUB_OFFLINE=1
python -B oracle/corpus.py
python -B oracle/chat_audit.py
python -B oracle/lean.py
# Optional syntax checks with tree-sitter + tree-sitter-rust (not a build):
python -B oracle/static_check.py --baseline /path/to/original/neon-decode-seam-v2 --bridge /path/to/tm-neon-decode-3abc
```

`chat_generate.py` and `lean.py --write-decode` regenerate the respective goldens
from stock. Review changes and regenerate the package manifest after editing.
The Python MiniJinja binding conflates undefined and null in a finalizer; the
adapter audit distinguishes them with two renders. It does not run Rust.
The stock templates and vocabularies are not redistributed. `generate.frame` was emitted by the house
`exl3_ipc.py` encoder. `snapshot_golden_1` uses the house `snapshot.py` writer with
synthetic in-memory tensor buffers; `_2` uses that same writer with only the four
optional dtype widths enabled. The unextended house reader rejects `_2` by design.
