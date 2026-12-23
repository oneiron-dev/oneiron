# Recipe G • b13468 Metal parity candidate

**Not an M4 result.** The target is exact greedy IDs and stop on all 20
frozen requests, not equality of every floating-point logit. No change to
the manifest, model, prompts, stop set, greedy policy or allowed error.
The original failure was the 18th output of `builtin-01` in
`M4-20261222-1453-02`. A sign change of the top-two margin is not a
measurement of the error in a particular logit. The eight old trials
varied math/staging/dispatch but *shared* the unfold, KV, normalization,
state and decode-dot implementations. They did not eliminate those paths.

Reference: [ggml-org/llama.cpp b13468](https://github.com/ggml-org/llama.cpp/tree/87a9305f08205364d0b1c3fcee77ef72f6477501)
(`87a9305f0` in `s7/v1/G/manifest.json`). This tag no longer has a single
`ggml-metal.metal`. Below `M/` is `ggml/src/ggml-metal/`, `K/` is
`M/kernels/`. References are to source lines in the pinned tag, not HEAD.
The candidate assumes default stock release math, text-only positions,
no draft/adapters, normal attention rotation, flash attention, Apple9 and
a fresh single sequence. These are **dispatch assumptions**, not a GPU trace.

## Operation audit

- **Input and data layout.** `src/llama-model.cpp:1986`,
  `src/llama-graph.cpp:2900–2915`, `M/ggml-metal.cpp:834–860,903` and
  `ggml/src/ggml-cpu/ops.cpp:5416–5455`: stock normally leaves the
  embedding on CPU. `q35_embed` still runs on GPU, using the GGML CPU
  unpack by default. The alternate Metal gather is diagnostic only.
  GGUF order, segmented offsets and the Q4_K/Q5_K 6-bit scale/min and
  Q6_K high-bit maps were correct. The real embedding is Q4_K and LM
  head Q6_K. No hidden weight transformation or +1 on any RMS weight.
- **Matrix dequant is not decode dequant.** `K/dequantize.h:359–378,501–579`,
  `K/mul_mm.metal:57–64,138–155,764–781`, `K/quantize.metal:443–472`.
  Q4_K high nibbles use a *half* `d/16.h` before expansion; Q5_K uses
  F32 `d/16.f`. Rounding a final matrix element to half does not implement
  this earlier rounding: d/16 is often a half subnormal. `q_stage_d`,
  `q_stage_elem` and `q_unpack16` separate these cases. Q6_K expansion
  subtracts `32*dl` after the unsigned product (including cancellation to
  zero). Q8_0 uses signed bytes times the widened stored scale. The
  independent CPU reader remains available for reference. A 16-element
  loader splits on the scale/code boundaries, before half matrix staging.
- **Packed width-one projections, including logits.**
  `M/ggml-metal-common.cpp:35–42,130–165`, `M/ggml-metal-ops.cpp:2834–3006`,
  `M/ggml-metal-impl.h:48–73`, `K/mul_mv.metal:169–209,513–586,1630–1975`.
  Replace scalar per-element dequant products by factored lane sums:
  Q4_K alternates byte positions and splits four superblocks among lane
  groups; Q5_K changes lane ownership and combines the high plane after
  accumulation; Q6_K computes four centered band dots before scale; Q8_0
  uses 8 codes per partial and four SIMD groups per row pair. Each K-quant
  row still has one simd_sum. `q_mv45/6/8` are shared with the C11 tests.
- **Residual stream and output crop.** `src/models/qwen35.cpp:162–255,354–374,514–527`,
  `src/llama-graph.h:1207`, `src/llama-graph.cpp:2049–2068,3106–3125`.
  Pre-attention RMS → GDN or GQA → residual → post RMS → parallel
  SiLU(gate)×up → down → residual, then final RMS and logits. `q35_add`
  and `q35_swiglu` keep ordinary F32 add and `x/(1+exp(-x))` as in
  `K/unary.metal:151–168,323–342`. **Stock selects output rows before
  the final WO**, not only before the LM head. A one-output prompt uses
  matvec for that WO and the final FFN. Gather the matching residual once,
  keep the original chunk length for history, KV and position, skip the
  stateless last-layer tail on intermediate chunks only after KV is stored.
- **RMS and GDN L2.** `K/norm.metal:110–174`, `M/ggml-metal-ops.cpp:4820–4952`,
  `src/models/models.h:14–18`. Stock uses dot(float4,float4), then two
  SIMD sum stages. `q_norm` follows this for residual/final, per-head Q/K,
  gated RMS and GDN Q/K. Scale before weight; GDN uses epsilon/n **inside**
  the RMS, then multiplies by the host's 1/sqrt(n). Do not fold into a
  single inverse L2. At width 4096 use up to 1024 threads subject to the
  pipeline limit; 128-wide state uses 32; the 256-wide Q/K epilogue has
  64 active float4s and zero other partials. GGUF epsilon remains 1e-6.
- **Linear attention.** `src/models/qwen35.cpp:378–510`,
  `src/models/delta-net-base.cpp:287ff`, `M/ggml-metal-device.cpp:611–659,760–790`,
  `K/ssm.metal:38–67,119–158`, `K/unary.metal:24–41,203–204`,
  `K/gated_delta_net.metal:35–53,136–204` (the active `#if 1` branch).
  Both prefill and decode now dot four oldest-to-newest taps as a float4
  then apply SiLU. The last three *raw* rows carry over, including short
  chunks. Normalize Q/K once per distinct group and token. Beta is sigmoid;
  alpha+dt uses precise exp, the odd series through degree 13 for log1p on
  [0,1], precise log above 1 and identity above input 20. Multiply by the
  already-negative `ssm_a` before exp. Decay transposed state rows before
  prediction; head `hv % groups` is unchanged. Each lane now accumulates
  four **adjacent** columns for state 128, then simd_sum, delta, rank-one
  update, readout and in-kernel 1/sqrt(dv). No inter-SIMD barriers in the
  token loop. Weighted RMS(core) × SiLU(z) precedes ssm_out.
- **Full attention front end.** `src/models/qwen35.cpp:301–374`,
  `K/rope.metal:169–236`: Q/gate are adjacent **per head**, not two
  slabs. Per-head Q and K weighted RMS precedes 64-dim NEOX pairs out of
  256. The first 11/11/10 sections have identical text positions. Use one
  pow per pair with `(-1/n_dims)*(2*i)`, base 1e7. Leave the tail alone.
  GQA head is `h*4/16`. No attention scale override; 1/sqrt(256) = 1/16.
- **Rotations and cache.** `src/llama-kv-cache.cpp:311–346`,
  `src/llama-graph.cpp:3586–3635`, `M/ggml-metal-ops.cpp:2834`,
  `K/misc.metal:544–597`, `K/quantize.h:178–197`. FWHT 256 on Q/K,
  64 on V and again on the post-attention output. Scale **before** the
  shuffle butterfly, use the difference-first expression for steps below
  32. Keep KV as 34-byte Q8_0 blocks, not a persistent F16 cache. The
  scale and reciprocal/code operations now request safe math even in
  fast mode; round half away from zero with unrounded d, store half(d).
- **Flash operand rounding, order and causality.**
  `M/ggml-metal-ops.cpp:3321–3329,3458–3505,4100–4245,4264–4511`,
  `K/fa_{f16,q8_0}.metal`, `K/fa_vec_q8_0.metal` (type lists),
  `K/fa_common.metal:141–163,308–346,414–531,633–656`,
  `K/fa_vec_common.metal:139–169,227,381–478,540–603,634–701`,
  `K/fa_aux.metal:393–428`. The old path used float Q/K/V, a flat
  softmax and serial V. Both new paths round Q and dequantized K/V to
  half, retain float scores, probabilities, running denominator and
  numerator, and divide **after** mixing. Prefill uses 8 queries × 64
  causal keys per stripe. Expand just the active layer, zero pad up to
  64, never read beyond its live prefix. For 20–31 queries stock expands
  inline; we stage the same half values. Below 20 queries partition by
  32 stripes, merge 1/2/4 SIMD groups and then 32 partial results via
  max-rescaling. `src/llama-kv-cache.cpp:1316–1326` pads to 256;
  `M/ggml-metal-tuning.h:14,27–28` and `.cpp:54–56,738–739,1141–1174`
  use NE=1 below 1024 **padded** rows (through 768 live), NE=4 thereafter
  on Apple9. Inverse V FWHT before sigmoid gate. The old serial kernel
  remains for non-256 heads and an explicit baseline probe, not a fallback
  on GPU failure.
- **Rust audit.** In `crates/neon-decode-qwen35-gguf/src/`, `gguf.rs`
  and `metal.rs::derived/resolve` carry the checked metadata, Q/KV widths,
  head count, split/concatenated projection offsets, interval, 4 taps,
  16 groups, 32 value heads, 128 state, epsilon and base. `metal.rs::forward`
  checks context and IDs, returns the last F32 logits, performs no model
  arithmetic. Only enlarged the device creation diagnostic buffer there.
  `quant.rs` and `cpu.rs` are the independent scalar semantics (including
  F64 dot, repeated-angle CPU RoPE, ordinary CPU butterfly and scalar
  softmax); they are **not** the Darwin Metal backend or a bit reference
  for its SIMD association. No change to those oracles. `src/qwen35.rs`
  retains the mapped model, verified payload, tokenizer, template and
  stop IDs. `src/backend.rs::greedy` takes the first maximum; the F64
  margin is reporting only. `src/server.rs` ingests the fresh prompt once
  then generation feeds single IDs. No rounding, re-ranking, teacher
  forcing, margin thresholds, or case-specific paths in the worker.

## Prefill and validation boundary

`q35_gemm64` keeps the ascending 8-wide MMA K order and half inputs of
`q35_gemm` but dispatches 128 rather than 256 threads, reuses fragments
across a 2×4 accumulator grid, and stores full aligned tiles directly.
Partial tiles duplicate valid inputs only into unused lanes, then scatter
bounded outputs. Short projections (including the 32-row beta/alpha)
and unaligned segment tails use the guarded store. The scratch reservation
is 8192 bytes per GEMM group. The cap is still 256 tokens. A remaining
1–19 after a full chunk borrows 32 from the previous chunk, avoiding a
separate tiny batch. A fresh single-token call still uses matvec. Recipe G
prefill shapes are not arbitrary small-batch llama.cpp MMA parity claims.
`q35_fa_stage` uses two grow-only half scratch buffers (32 MiB together
at capacity 8192 with 4×256 KV) reused across all layers. No permanent
unpacked weights or extra synchronization per layer.

`metal/qwen35_oracle_test.c` remains the original 97,044-check CPU suite.
`metal/qwen35_parity_test.c` tests shared stage readers, signed zero,
subnormal d/16, lane ownership and dots, RMS/L2, conv/recurrence, softplus,
FWHT, quantization, staged operands and online softmax. The separate Linux
`checks/` materials exercise actual shader bodies on synthetic arrays;
none of these substitute for Apple compilation, the model or S4.

## M4 decision and isolation

Install at the `code` path in `M4-TESTS.proposed.json`. Its entry runs the
release build, strict external lock and decimal 2,500,000-byte gate, S3,
strict ordered 20-case S4 and, **only after 20/20**, one warm timed pass.
`ms` is end-to-end UDS latency. `ttft_us` is the worker receipt from
accept to first sampled ID (includes admission and tokenization, not a
GPU kernel clock). `prompt_n` disambiguates synthetic case names.

For a prefix-only job pass `--bisect-builtin01` to the entry script or,
after its build with the same exported model and Metal payload paths, run
`target/release/examples/s7_g --bisect-builtin01`. This changes only the
supervisor request cap to 18; it compares all generated IDs through index
17 and writes `target/evidence/bisect/prefix.jsonl` including aligned gaps.
It cannot vote, emit a timed pass or send reference outputs to the worker.

The proposed job opts into `NEON_QWEN35_PROBES=1` on full-run failure with
S4 evidence. Six isolated prefixes: primary, 32×32 scalar loader
(`SCALAR_TILE`), F32 high-nibble d (`WIDE_D`), Metal rather than CPU-form
embedding (`METAL_GATHER`), old float serial attention (`SERIAL_ATTN`),
and safe math (`MATH_MODE=safe`, source builds only); all variables have
the `NEON_QWEN35_` prefix. Each is a separate process. A default build
ignores these variables (Answer 18): the probes run a separate probe binary
built with the Cargo feature `metal-tuning-env` in `target/probe`, whose
identity `features` name that feature and whose size and SHA-256 are
recorded under `bisect/`; the primary, timed and qualifying runs stay a
default build. The primary full
exit status is preserved, and prefix files are named by mode under
`bisect/`. Only a new, fixed, complete rerun can qualify any change.
No test here is the six-block paired preference measurement.
