# tools/: the checks and the figures of the workspace

Bash and Python 3.11 or newer (standard library only; run the Python tools as `python3 -I tools/<tool>.py`). Each
script's header says what it does, its arguments and its exit codes; `--help` prints it. Nothing here keeps a list of
crates by hand: the members come from the manifests or from `cargo metadata`.

## The checks (exit 1 on a fault; run all four before a merge)

| Command | What it holds |
|---|---|
| `python3 -I tools/check_order.py [--verbose]` | Which crate may name which. Every member says its own `layer` and `row` in `[package.metadata.order]`; a crate names only lower rows; values stand on values; a pack names `core-pack-api` alone and reaches no crate that holds rules (Cargo's resolved graph). |
| `python3 -I tools/lint_boundaries.py` | The three rules of the architecture and the builders' rules, by a scan: the Store's write handle only at the Gate's commit door, no network or async crate, disk only in Store and Secret, no clock or random number below the host, nothing below the Gate starts a thread. |
| `python3 -I tools/check_budget.py` | Every crate under 40,000 lines of Rust and its own check under 10 seconds (seconds from the last `crate_seconds.sh` run). A crate over either is cut before more code enters. |
| `python3 -I tools/check_test_names.py <log of cargo test --workspace --no-fail-fast>` | Every test of the trial core (`tools/baselines/trial-tests.tsv`: 1,026 passing, 11 ignored at the end of the core wave) is still there by name, in the same state, with the same ignore reason. |

`python3 -I tools/list_marks.py` lists every `TRIAL[...]`, `CHOICE[...]` and `OPEN[...]` mark; `tools/rust_workspace.py` is the
module the Python tools share (members, sources, which lines are test code).

## The figures that exist from day one, and the one command that reads each

Every figure is a measurement that is switched on by running a command. None needs a special build: no feature, no
`cfg`, no environment variable changes what a crate compiles to.

| Figure | One command | Where it lands |
|---|---|---|
| Seconds to check one crate after a one-line edit; seconds the same edit costs the whole workspace; seconds of the crate's tests; its lines | `tools/crate_seconds.sh <crate>` (or `--all`) | printed, and `target/figures/crate_seconds.tsv` |
| Lines of Rust per crate, tests apart | `python3 -I tools/check_budget.py` | printed (`--tsv` for a table) |
| Seconds per real change: the 118 changes of 14 to 28 Nov 2026 that touched the core, replayed as edits on this cut: check per change, the tests a change can reach, the core from nothing, what a pack pays, and after which changes a pack is checked again | `python3 -I tools/price_cut.py . tools/timing/changes_core_sets.tsv <out.json>` on the booked measuring machine (idle, 16 threads; about 25 minutes) | `<out.json>` and `<out.json>.cargo.log`; `python3 -I tools/price_report.py <out.json>` prints the gate's numbers |
| Megabytes of the built workspace; peak memory of the test run | `tools/build_size.sh` | printed |

Where the engine's own stopwatch and counters will hang (named now, built when the core's crates are filled; each
is a value handed in at the host, read at the Gate, never a global and never a build flag):

| Place | Figure |
|---|---|
| `core-gate`: `open`, `call`, `tick`, `receive` (the four entries) | seconds per entry, by verb; calls refused, held, done |
| `core-gate`: `commit` (the one write) | seconds per commit, rows and bytes per change, stale refusals |
| `core-gate-read`: `judge_call`, `fold_one`, `fold_run`, `refold` | seconds per judgement and per fold step; acts folded at `open` |
| `core-gate-read`: `view` (the narrowed view) | rows read and rows withheld per call |
| `core-store`: `WriteHandle::apply_proved`, `compact`, `Store::open` | seconds and bytes per commit (the fsync), log bytes, seconds to open by log length |
| `core-memory`: `put_record` and the index upkeep; `plain_search` | seconds and index entries per write; milliseconds to retrieve, rows scored |
| `core-base`: `Id::of`, `canonical_bytes`, `file_hash` | ids made, bytes hashed, records encoded |
| `core-secret`: seal, open, sign, verify | calls and seconds per key use |

The trial's two measurements that already run by hand are kept as ignored tests (`open_cost_by_the_number_of_acts_in_the_log`,
`measure_the_open_time_of_10000_small_commits_before_and_after_a_compaction`): `cargo test -p <crate> --release -- --ignored <name> --nocapture`.
