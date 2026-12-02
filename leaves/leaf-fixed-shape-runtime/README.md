# leaf-fixed-shape-runtime (`fixed_shape_runtime`)

A Rust runtime crate for executing Oneiron's fixed-shape models (such as OneiroNER and fixed-shape embedders) directly on the Apple Neural Engine, through Core ML, or through a caller-supplied native backend (such as Candle).

## Backends and Fallback Order

All backends implement one single-threaded trait, `FixedShapeRuntime` (neither `Send` nor `Sync` for Apple framework backends; each runtime stays on the thread that opened it):

1. **`AneDirect`** (`BackendKind::AneDirect`, Cargo feature `ane-direct`, **off by default**, macOS aarch64 only):
   Reads `<model>.mlmodelc/model.mil` and `weights/weight.bin`, rewrites eligible `int32` function inputs to `fp32` (only when every use is `cast(dtype = <const string "fp16">, x = name)`), compiles and loads all functions as one program with shared weights through Apple's private `AppleNeuralEngine.framework` (`_ANEInMemoryModelDescriptor`, `_ANEInMemoryModel`, `_ANERequest`, `_ANEIOSurfaceObject`), parses `modelAttributes` for each port's byte strides and each procedure's own symbol indices, and runs synchronous evaluations over reusable IOSurfaces.
2. **`CoreMl`** (`BackendKind::CoreMl`, macOS aarch64, always built on macOS aarch64):
   Opens the same `.mlmodelc` package with one `MLModel` per function (`MLModelConfiguration.functionName`, `MLComputeUnits::CPUAndNeuralEngine`).
3. **`Native`** (`BackendKind::Native`, all platforms):
   Accepts any caller-supplied `Box<dyn FixedShapeRuntime>` (or lazy loader) as the last backend so the host engine can plug in Candle without adding Candle as a dependency of this crate.

## Feature Flag

```toml
[features]
default = []
ane-direct = []
```

- With default features (`ane-direct` off), no private framework paths, private class names, or private selectors are compiled into the binary.
- `ane-direct` is never on in an App Store or Mac App Store build: with the feature on, the binary names a private framework. Off macOS aarch64 the feature compiles to nothing.
- Enable `--features ane-direct` on macOS aarch64 to include `AneDirectRuntime`.

## Probe

`probe_model(model_dir, options)` attempts `AneDirect`, then `CoreMl`, then the optional caller `Native` fallback. It falls back on any failure:

- disabled feature or unsupported platform
- missing `AppleNeuralEngine.framework`, private class, or selector
- MIL rewrite refusal (any `int32` input not exclusively cast to const `"fp16"`)
- per-process compile limit reached (configurable, default `100`; cached loads via `compiledModelExists` do not count)
- compile or load error
- unreadable `modelAttributes` or unsupported port layout (`Depth != 1`, `Interleave != 1`, unknown element type, invalid strides, or shape mismatch)
- Objective-C `NSException` (caught via `objc2`'s `exception` feature)
- Rust panic inside a backend (caught via `catch_unwind`)
- evaluation failure
- non-finite probe output (`NaN` / `Inf`)
- reference output mismatch beyond the caller's tolerance (`cosine >= min_cosine` and `max_abs <= max_abs`)

When no probe input or reference is provided for a function, the probe feeds zeros and checks that all outputs are finite. `probe_model` returns the selected runtime together with a `ProbeReport` containing one row per backend tried (fixed `ErrorCode`, detail message, load report, and timings) and never panics.

## Risks of `ane-direct`

- **Private API stability**: `AppleNeuralEngine.framework` and its `_ANE*` classes and selectors are undocumented private Apple APIs. Any macOS update can rename, remove, or change their semantics. Always open through `probe_model` so failures fall back to Core ML or the native engine.
- **App Store distribution**: binaries referencing private frameworks or `_ANE*` selectors are rejected by App Store review. Keep the `ane-direct` feature **off by default** and disabled in App Store builds.
- **Process compile ceiling**: `aned` is reported to stop compiling new in-memory programs near ~119 compiles per process. The crate caps cold compiles per process (default `100`) and reuses cached programs via `compiledModelExists`.
- **FP16 compute**: the Apple Neural Engine computes in float16. Numerical overflow inside a model is a model-export concern; this crate runs whatever compiled MIL program it is given.

## Measured on an Apple M4 (macOS 27.0, 2 Dec 2026)

- **Cold compile** happens once per model content, not per binary: OneiroNER (8 functions, 227 MB) 52-54 s, the 0.6B embedder (1 function, 881 MB) 6 s. A cached open takes 8-38 ms. Run the first open off the request path (serve through Core ML or the native backend until it returns).
- **Cache eviction**: when Core ML cold-compiles the same model (for example a probe that falls back to Core ML, or a test that opens both backends) after the direct compile, the direct path's cache entry is lost and the next process compiles again. In normal use one process opens one backend per model.
- **Memory**: the weight file is mapped (`NSDataReadingMappedIfSafe`), not read onto the heap; the descriptor keeps its `NSData` for the life of the loaded model. Physical footprint after open: embedder 6 MB, OneiroNER 31 MB (a heap copy cost 846 MB and 248 MB and was not returned on drop). `examples/ane_open_rss.rs` prints it.
- **Zero-input probe**: a model that divides by the attention-mask sum (masked mean pooling) returns NaN for an all-zero input, so the default probe rejects it. Give such a function a probe input with a non-zero mask.
- **Thread QoS**: the timings were taken on a user-interactive thread (`compare --thread-qos 0x21`, the default of the example); the crate leaves the thread's QoS to the caller.

## Testing and Comparison Example

Portable unit tests (run on any OS):

```sh
cargo test
```

macOS aarch64 integration tests against a compiled `.mlmodelc`:

```sh
FIXED_SHAPE_TEST_MLMODELC=/path/to/model.mlmodelc \
    cargo test --features ane-direct -- --ignored
```

Element-wise parity and latency comparison (`AneDirect` vs `CoreMl`), printing one JSON object per function:

```sh
cargo run --release --features ane-direct --example compare -- \
    /path/to/model.mlmodelc --iters 300 --warm 30 --qos 21
```

