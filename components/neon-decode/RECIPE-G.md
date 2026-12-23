# Recipe G — Qwen3.5-9B plain, GGUF v3

**Target.** `unsloth/Qwen3.5-9B-GGUF`, revision and SHA-256 in
`s7/v1/G/MODEL.json`, `Qwen3.5-9B-Q4_K_M.gguf`. The file is not shipped.
The matching b13468 stock manifest is a byte-for-byte copy from
`M4-20261222-1036-02`. The draft fields are part of the frozen manifest,
not a drafter for this worker. This package is a candidate, not a measured
speed win or a declaration of S4 parity.

## Build and launch

Rust 1.85+, edition 2021. A populated offline Cargo cache is required.
`qwen35` enables `lean`, `mini`, and the local `neon-decode-qwen35-gguf`
crate. It does not pull in HF, an inference runtime or a new registry
package. The existing `metal` feature is the separate Stage 1.1 3abc
self-check, not a switch for the model. The backend for this model is
chosen at build time: CPU F32 on Linux; **only Metal** on macOS. Device,
pipeline or library failure is an error, not a CPU fallback.

```sh
cargo build --frozen --offline --release --features qwen35 --bin neon-decode
```

On macOS the build uses `xcrun metal` (MSL 3.2, `-O3`) and `metallib`
when both are present. With Command Line Tools only, the payload is instead
UTF-8 MSL with `qwen35_blocks.h` inlined, compiled by the Apple driver at
device creation. Both payloads use the file name `qwen35_metal.metallib`.
The Objective-C++/ARC encoder is built with clang++ and ar. Normal builds
embed the payload. `NEON_QWEN35_EMBED_METALLIB=0` makes it external for
shipping z: put it next to `neon-decode` or set `NEON_QWEN35_METALLIB`.
The executable checks the build-time SHA-256 before device creation. The
size gate counts the executable; evidence reports payload bytes and both
hashes separately. Do not count only the executable for A8.

One config file, e.g. `g.json`:

```json
{"pages":32,"input_encoding":"chat_json","model_fd":0,"renderer":"mini","tokenizer":"lean"}
```

The launcher supplies the complete **immutable, regular, read-only file**
as fd 0 separately for `observe` and `serve`. Keep the file unchanged and
untruncated while mapped; Linux memfds need write/grow/shrink seals.
No external tokenizer, template, BOS override or draft is accepted here.
`observe` reports computed identity. Compare it with the deployment seal
before adding it to the config as `pins`. For a local smoke on trusted
files, from the package root with `GGUF` pointing to the model:

```sh
umask 077
D=$(mktemp -d)
B=target/release/neon-decode
"$B" observe g.json < "$GGUF" > "$D/observed.json"
jq --slurpfile pins "$D/observed.json" '.pins=$pins[0]' g.json > "$D/sealed.json"
"$B" serve "$D/sealed.json" "$D/s" < "$GGUF" &
# After the worker prints ready:
"$B" qualify "$D/sealed.json" "$D/s"
```

Use `Client::generate` as in `examples/s7_g.rs`; it sends messages and
optional tools in a `chat_json` FD, **not** prompt IDs. Temperature zero,
no penalties, generation prompt on, thinking off, `max_tokens=128`,
`return_token_ids=true`. The first maximum wins, including signed-zero ties.
The worker returns `token_ids` (including an EOS), `prompt_ids_sha256`
(u32 little endian) and `top_two_gaps` (winner minus runner-up before
sampling). `finish_reason=stop` denotes an EOS; `length` denotes the cap.
The worker does not parse generated tool XML into calls. The parity test
compares the stock **stop**, not the OpenAI presentation of `tool_calls`.
The full S7 stop set is derived from EOS and the vocabulary strings and
checked against the manifest. `update`, speculation and generation on a
retained room are not the benchmark. Snapshot v1 uses token replay instead
of exporting opaque GPU buffers; do not assume replay across different
prefill partitions gives identical floating point values.

## Implementation and numerical contract

* `Model::parse` consumes a complete mapped byte slice. Tensor dimensions
  are in GGML order (input contiguous). `Tensor::bytes` returns a packed
  view; no whole dequantized model exists. Shape, alignment, overflow,
  row granularity, duplicate, overlap, span and architecture checks happen
  before inference. Block types 0/1/30/8/12/13/14 are F32/F16/BF16/Q8_0/
  Q4_K/Q5_K/Q6_K respectively. The real file uses 0, 8, 12, 13 and 14.
* `Prompt::gguf` hashes raw tokenizer records in file order excluding
  `tokenizer.chat_template*`; the template's UTF-8 bytes are separately
  bound. Lean uses the Qwen mark-aware split, one digit per piece, GPT-2
  byte mapping and ordered BPE merges, with control and user-defined tokens
  atomic. Only controls are suppressed on display. MiniJinja sees the
  llama.cpp function envelope order (`type`, `function`; `name`,
  `description`, `parameters`), retaining argument and schema insertion order.
* Match b13468 `src/models/qwen35.cpp` and the shared graph helpers. GGUF
  stores ordinary RMS multipliers; **no +1**. Pre-attention RMS and
  residual, post-attention RMS, parallel gate/up SwiGLU and down residual,
  final RMS and output (or tied token embedding). Real dimensions:
  32 layers, 4096 residual, 12288 FFN; full attention on zero-based
  3,7,...,31; the other 24 are recurrent. CPU dot products accumulate in
  f64 and round to f32; matrix weights are read one row at a time.
* GDN: split or concatenated QKV/Z and beta/alpha projections. Four-tap
  causal convolution, oldest tap first, then SiLU. The b13468
  `src/models/models.h` helper is RMS with `eps/n` then `1/sqrt(n)`,
  equivalent to `x/sqrt(sum(x²)+eps)`. For value head `h`, Q/K use
  `h % groups`. `ssm_a` is already negative. Decay the previous state by
  `exp(softplus(alpha+dt)*a)` **before** predicting `S*k`, add the outer
  product of `sigmoid(beta)*(v-S*k)` with `k`, read `S*q / sqrt(dv)`,
  then per-head weighted RMS times `silu(z)` and `ssm_out`.
* GQA: 16 Q heads and 4 KV heads of 256. Split query and gate **per head**.
  Q/K RMS → partial NEOX rotary (`64` dimensions, `[11,11,10,0]` pairs;
  all used axes have the same textual position). As in b13468
  `llama-kv-cache.cpp`/`llama-graph.cpp` with default attention rotation,
  apply normalized Hadamard to Q/K (256) and V (64) before quantization,
  invert the V transform after causal attention, then sigmoid gate and WO.
  A Q8_0 block is two bytes of binary16 scale and 32 signed codes. Compute
  the codes with the unrounded scale; consume the stored half on read.
* Model context is additionally capped at 8192 tokens by this worker.
  Apple kernels target 32-lane SIMD groups, state ≤256, head dimension
  ≤2048 and divisible by 32. Recipe G uses up to 256 tokens per chunk,
  a 32-token × 64-output packed GEMM, half matrix operands and F32
  accumulators. Decode uses factored packed matvecs. GDN prepares the
  shared normalized channels and gates once before the register scan.
  Full attention keeps packed Q8_0 KV and stages half operands. The last
  layer crops before WO, not after its FFN. GPU byte stats count uniquely
  registered weights, not total RSS. See [PARITY-AUDIT.md](PARITY-AUDIT.md)
  for CPU vs Metal rounding and the distinct roles of the two C11 suites.
  Numerical unit tolerances never relax S4 token equality.

## Fleet gates

* `bash stage2_check.sh`: verify the package and Stage 1 external lock
  digest, build and execute C11 tests, run workspace and root all-features
  suites plus targeted keepsake/wire tests, optionally check all 20 real
  prompt hashes (`NEON_QWEN35_GGUF`), build shipping z and record size.
  Darwin includes the existing live 3abc member, not the `cpu-oracle`
  feature. Full Stage 1.1 external chat corpus/size ledger remains in
  `measure.sh` and `m4_stage1.sh` with its original asset environment.
* For the sealed M4, use `M4-TESTS.proposed.json` after installing this
  package at the named code path. `m4_stage2_g_diag.sh` checks Darwin arm64,
  hashes and both C11 suites, builds offline and enforces z ≤ 2,500,000 B.
  It does **not** run the wider Rust regression suites from `stage2_check.sh`.
  It checks
  full model, suite, tokenizer and template pins, qualifies via S3, then
  runs the 20 ordered chat calls as the **discarded S4 pass**. Every
  prompt digest and length, every output ID including EOS, completion
  length and stop must match before one warm timed pass. Each timed
  pair also must match. No tie allowance. Evidence: `target/evidence/`,
  notably `build.txt`, `pins.json`, `s3.json`, `s4.jsonl`, `timed.jsonl`,
  `smoke.json` (the latter two only after the prerequisite gate).
* This is a **diagnostic** single pass, nearest ranks 10 and 19. Historical
  reference: M4-20261222-0928-01 S p50 3103.06 ms (void twin controls),
  not an eligible bar. Answer 7 still requires six quiet paired blocks,
  each unchanged twin within 3%, every block p50 ≤0.97 and p95 ≤1.05 of
  the fastest eligible unmodified equal-token stock. Do not substitute T,
  claim a preference, or waive a mismatch. Logs include differing positions
  and both available gaps at the first flip on the common prefix. Stock
  gaps come from `width1_gaps.json`, the frozen run’s S4b `floor-1`
  `/completion` pre-sampling logprob differences, aligned against the
  exact cold IDs (1789/1804; 15 missing records stay null). No design-
  approved exception here. The sidecar is never a worker input.
