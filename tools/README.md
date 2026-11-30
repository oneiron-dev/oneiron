# tools/ of the trial core

Five tools that check and measure the workspace of the trial build (job core-trial-build, Sun 29 Nov 2026). They need
Bash, Python 3.11 or newer (standard library only; run them with `python3 -I`) and, for two of them, cargo. Each one reads
the workspace that holds this `tools/` folder unless `--workspace DIR` names another, and works on any state of it: a
crate that is still a placeholder is counted as it stands. Each script's header says what it does, its arguments, its exit
codes and the limits of its text scan; `--help` prints it. `rust_workspace.py` is the module the four Python tools share:
it reads the manifests with `tomllib`, cuts comments and string literals out of the Rust code, and finds the test parts
(items under `#[cfg(test)]` or `cfg(all(test, ...))`, the files a `#[cfg(test)] mod x;` pulls in, files named
`tests*.rs`, and `tests/`, `benches/` and `examples/` folders). It reads text, not the compiler's view: code made by a
macro or a build script, `include!`, and a re-export under another name are not seen, and `cfg(any(test, feature = ...))`
counts as code that ships.

## check_notion_order.py

`python3 -I tools/check_notion_order.py [--json]`

Checks the order of the nineteen notions against step 2, part 4.2, the table "The order after step 2"
(STEP-2-DESIGN-MATRIX.md lines 1238 to 1260), which the script holds as data: each notion, its number and what its
definitions lean on. It reads the dependencies from `cargo metadata --format-version 1 --no-deps --offline` (from the
manifests, with a note, when cargo fails). A fault is a normal or build dependency of a `core-*` crate on a `core-*` crate
whose number is not lower, a `core-*` crate the table does not have, or a `pack-*` crate with a normal dependency on
`core-gate`. It then compares what the code uses (a crate's name in code outside the test parts) with the table's "leans
on": (a) leans the table does not list, each marked "implied" when it is reachable through a listed lean (People uses
Register through Vault) or "new" when the build needed more than the design drew; (b) leans the table lists that the code
does not use. Dev-dependencies, normal dependencies only tests use, and declared dependencies no code uses are listed
apart and are no fault. Pack (18) counts any lower crate as listed ("the declaration types of the notions above it"); the
Gate (19) lists all lower crates. Exit 0 with no fault, 1 with a fault, 2 when the workspace cannot be read.

## lint_boundaries.py

`python3 -I tools/lint_boundaries.py [--json]`

The checks the design asks of a build (DESIGN.md 4.4, the paragraph on compiled code; step 2, 4.1 rule 1; the Store's
notes store-15 and store-17; Secret's secret-5; the builders' rules), as a table of findings with file and line. Hard
rules: (a) outside `crates/gate/src/commit.rs`, the Store's own crate, tests, `proofs/` and `hosts/`, no code names
`WriteHandle`, `Store::open*`, `open_in_memory`, `open_lmdb`, `apply_proved(` or `.apply(` on a write handle; (b)
`impl ... CommitProof for` only in the Store's crate (in tests it is listed as info); (c) no crate of `Cargo.lock` on the
deny list of network clients, async runtimes and payment or cloud billing clients (the script lists them; each hit names
the path from a workspace member), no `std::net` in core or pack code, and only Store and Secret touch the disk
(`std::fs`, `File::`, `OpenOptions`, ... in code, or a disk crate such as `tempfile` or `heed` as a normal dependency);
(e) no `todo!()`, `unimplemented!()` or `dbg!(`, tests included; (f) the one word that BUILDERS.md bans by name (part
"Code") nowhere in `crates/`, `packs/`, `proofs/`, `tools/` or any `*.md` file, in any case and inside other words. Soft
rules, reported but no fault: (d) `unsafe` only inside an item under `#[allow(unsafe_code)]` with a reason (a comment on or
just above the attribute, or a `SAFETY:` comment just above the `unsafe`); (g) no `HashMap` or `HashSet` in an item that
derives `Serialize` or in an `impl Serialize`; (h) no clock (`SystemTime::now`, `Instant::now`, ...) and no random numbers
(`getrandom`, `rand::`, ...) in core or pack code outside tests, except random numbers in Secret; (i), added from rule 3 of
ARCHITECTURE.md, no thread or process started below the Gate. Info lines name the core crates that touch the disk. The
limits of the scan are in the header: it sees names, not types, so a write handle behind an alias or an inferred type
escapes (a), and (g) sees only the item that carries the derive. Exit 1 when a hard rule (a, b, c, e, f) is broken, else 0;
2 when the workspace cannot be read.

## list_marks.py

`python3 -I tools/list_marks.py [--tsv] [--strict] [--choices FILE]`

Collects every `OPEN[...]`, `CHOICE[...]` and `TRIAL[...]` mark in the `*.rs` files and manifests of the members (several
ids in one pair of brackets are several marks; placeholders such as `OPEN[...]` or `TRIAL[vault-n]` are skipped) and every
TRIAL point of the `NOTES*.md` files: each `TRIAL[<id>]` in them, each list item that starts with a bold id such as
`- **store-15**`, and, under a heading "Not built as designed" or "... trial points ...", each top-level list item in bold
without an id (counted as "no id"). It prints the totals, a table per crate, the marks per id with the crates that carry
them, and the checks: CHOICE ids that `CHOICES.tsv` (the design's `page/CHOICES.tsv`, or `--choices`) does not have, the
choices no code marks, OPEN ids that are not among the open points ARCHITECTURE.md names, TRIAL ids of the code with no
point in any NOTES file, and points of the NOTES files that no code marks. `--tsv` prints one line per mark and per NOTES
point instead: kind (`OPEN`, `CHOICE`, `TRIAL`, `NOTES_TRIAL`), id, crate, file, line, text. Exit 0; with `--strict`, 1
when an id is unknown or a TRIAL id of the code has no NOTES point; 2 when the workspace cannot be read.

## count_invariants.py

`python3 -I tools/count_invariants.py [--json] [--step3 FILE]`

For each crate: the invariants it declares (`Invariant { id: "..." }` outside the test parts), its tests (functions under
`#[test]`), and which declared invariants have a test in the same crate, a test naming an invariant when its name starts
with the id in lower case with underscores and then an underscore (`st_2_...` for ST-2; `pe_1_...` is not PE-10). From
STEP-3-STATE-MACHINES.md it takes the ids in bold (`**ST-1**`) with the heading each stands under, and lists the step 3
invariants that no crate declares, those that no test of any crate names (marked when no crate declares them, and when a
NOTES file explains them under "Invariants not tested here"), the declared ones with no test and no such explanation,
invariants declared but not in step 3, ids declared in more than one crate, and tests named after an invariant their own
crate does not declare. A match by name says nothing of what the test checks. Exit 0, or 2 when a file cannot be read.

## measure_check_times.sh

`bash tools/measure_check_times.sh [--jobs N] [--runs N] [--out FILE.json] [--workspace DIR] [--tmp-root DIR]`

The first measured numbers of the rebuild. It runs cargo in the workspace with `--offline --jobs N` (default 8; it
overrides the job count of `.cargo/config.toml` and of `~/.cargo/config.toml`), with no compiler wrapper and without
`nice` (run the script itself under `nice` if the machine is shared, and the niceness is recorded), against a fresh target
folder under `--tmp-root` (default `/var/tmp`, on disk; `/tmp` on sel is RAM, which would make the numbers faster than a
real disk) that it removes at the end: the workspace's own `target/` is never used. Each measure is wall seconds of one
cargo command, including cargo's start and any wait for a lock; with `--runs N` (default 3) the median is reported and
every run is kept in the JSON with the load average before it. It records `nproc`, the CPU model, the memory, rustc and
cargo versions, the number of crates and of lines of Rust. The one-line changes append
`#[allow(dead_code)] const MEASURE_CHECK_TIMES_EDIT: u32 = <run>;` to a crate's `src/lib.rs` (another value each run, so
every run is a one-line change from the last state); each file is put back byte for byte, with its old modification time,
after its measure and also from a trap when the run is interrupted, and the restore is checked against a checksum. Because
it changes sources it refuses to start, and to change a file, while another cargo, rustc or rust-analyzer works in the
same workspace. With `--out` the JSON goes to that file and cargo's output to `FILE.json.cargo.log`; without it the JSON is
printed after the table. Exit 0 when every command succeeded, 1 when a cargo command failed (that measure is marked failed,
the others run), 2 on wrong arguments, 3 when it refused or could not restore a source.

What each number means:
- `core_cold_all`: `cargo check -p core-gate` from an empty target folder. Core-gate pulls in all nineteen core crates, so
  this is the whole core checked once, with every outside crate (blake3, ed25519-dalek, chacha20poly1305, serde, postcard,
  ...) built first.
- `core_cold_own`: the same with the outside crates already built: `cargo clean -p` of every workspace member, then the
  check again. The difference to `core_cold_all` is the outside crates' share.
- `core_one_line_bottom`, `core_one_line_middle`, `core_one_line_top`: after a full check, one line appended to
  core-fingerprint (notion 1), core-grant (notion 10) or core-gate (notion 19), then `cargo check -p core-gate`. A change at
  the bottom checks every crate above it again (cargo has no early stop when a crate's interface did not change); at the
  top only the Gate. The three together show what the order of the notions costs a change.
- `pack_cold_all`, `pack_cold_own`: `cargo check -p pack-notes` from an empty target folder, and with everything else built
  and only the pack's artifacts removed: what a pack costs on its own.
- `pack_one_line`: one line changed in the pack, `cargo check -p pack-notes`: the plan's promise that a pack is added
  without touching the core, as time.
- `pack_test_alone`: one line changed in the pack, `cargo test -p pack-notes`: the pack's own check run alone (it builds
  the pack's test binary with code generation and links it, then runs the tests).
- `workspace_test_all`: `cargo test --workspace` from an empty target folder, once (not a median): every test binary built
  and every test run, the outside crates included. `workspace_test_warm` (added) runs the same command again at once:
  nothing is left to build, so it is mostly the time the tests and the doc tests take (doc tests are compiled at every
  run). The JSON holds the passed and failed counts from cargo's "test result" lines.

What the numbers do not mean:
- A check is not a build: `cargo check` stops before code generation and linking, so it says nothing of the time to a
  binary; only the two test measures and `pack_test_alone` build code.
- The first cold number includes the outside crates; compare the core with `core_cold_own`.
- The numbers move with the machine's load and its job count: sel is also the fleet coordinator and other builders
  compile there, so read each run beside its `load_before`, and compare numbers only between runs with the same `--jobs`.
- One run (`--runs 1`) is a trial of the tool, not a measurement; the medians of three or more runs are.
- The lines of Rust are `wc -l` of every `*.rs` file under `crates/`, `packs/` and `proofs/`, tests and comments included.

## measurements/

`check_times-trial-w3-tools.json` and `.out`: the trial run of `measure_check_times.sh` on the copy `build/w3/tools/core`
on Sun 29 Nov 2026, 20:1x, with `--runs 1 --jobs 4` under `nice -n 10`, load average about 4 to 5.5 while other builders
compiled (cargo's own output, 140 KB of it the Gate skeleton's warnings, was not kept). It shows that the tool works; it is
not the measurement of record. Wall seconds: core_cold_all 16.2, core_cold_own 10.1, core_one_line_bottom 3.5,
core_one_line_middle 1.9, core_one_line_top 0.3, pack_cold_all 12.3, pack_cold_own 0.2, pack_one_line 0.2,
pack_test_alone 0.3 (the pack is still a one-line placeholder), workspace_test_all 45.0 (480 tests passed, 0 failed),
workspace_test_warm 7.6. The workspace then held 52,352 lines of Rust (crates 50,710, packs 1, proofs 1,641) and the Gate
was a skeleton, so the numbers at the top of the order will grow.
