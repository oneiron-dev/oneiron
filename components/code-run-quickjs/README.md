# The QuickJS component of Code Mode

QuickJS compiled to WebAssembly, as the component `oneiron:code-run/guest@1.0.0` (`artifacts/code-run.wit`). The host
(`hosts/node/src/fenced_js.rs`) runs each JavaScript or TypeScript program in a fresh instance of it. It links no WASI,
file, network, clock or random source: only the typed imports of the world.

## It is built booted

Setting up the interpreter and the SDK takes about 58 million instructions, thirteen times what a typical program takes. The build
does it once: `snapshot/` starts the finished component, calls `wizer-initialize` and writes the component again with
the memory that left. A run starts there. Two things are fixed in that memory and must be the host's own:

- `loader.js`, the program that loads every program. The host includes the same file.
- `loader-verbs.txt`, the names of the host verbs the loader calls. The host includes the same file.

The clock is not fixed there. The build answers it with one moment (`snapshot/src/main.rs`), and nothing that a program
can read is left of it in that memory. A program asks the host at each read (`Step` in `fenced_js.rs`), and every read of
one run is answered with the time of the act that runs it. Its random bytes are drawn from a seed of that act: the same
act's values draw the same bytes, another act's draw others. A program that no act runs, as the one that the host proves
the component with, is told constants.

An instance runs one step and is dropped. A second step of one instance, or a source that is not `loader.js`, boots or
compiles as it needs to.

## Build

Needs wasi-sdk 27 (`WASI_SDK_PATH`), wit-bindgen 0.46.0, wasm-tools 1.239.0, Python 3.11 and cargo:

    python3 components/code-run-quickjs/build.py --out target/code-run-quickjs

The one download is the QuickJS archive, pinned by its SHA-256 (`--source <archive>` for none). The same sources give the
same bytes. Copy the four files into `artifacts/` and put the component's SHA-256 (in `manifest.json`) into
`hosts/node/src/fenced_js/engine.rs`. The host's own build (`hosts/node/build.rs`) compiles it to native code for the
machine it builds for.

`answers.txt` holds 37 programs and the SHA-256 of everything each one said to the host. They were taken from the module
as it was before it was built booted; `hosts/node/tests/code_run_answers.rs` runs them.
