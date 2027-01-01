# tools/: the checks and the figures of the workspace

Bash and Python 3.11 or newer (standard library only; run the Python tools as `python3 -I tools/<tool>.py`). Each
script's header says what it does, its arguments and its exit codes; `--help` prints it. Nothing here keeps a list of
crates by hand: the members come from the manifests or from `cargo metadata`.

## The checks (exit 1 on a fault)

Before a merge: `test_change.py` (below) into a log, the name check on that log, the order check, the lint, the
probe of a shipped build and the budget check. After a merge: `test_change.py --after-merge` for the packs, and the whole workspace's tests into a log
with the name check on it, which then judges every baseline test.

| Command | What it holds |
|---|---|
| `python3 -I tools/check_order.py [--verbose]` | Which crate may name which. Every member says its own `layer` and `row` in `[package.metadata.order]`; a crate names only lower rows; values stand on values; a pack names `core-pack-api` and crates of published forms (`packs/forms-*`) alone and reaches no crate that holds rules (Cargo's resolved graph). |
| `python3 -I tools/check_forms.py [--packs A,B]` | A published form is written once: it finds, in the code of the packs named, every type that a crate of published forms holds, also one under another name or one that has drifted, and every name of a kind such a crate holds that is written out again. Without `--packs` it counts them. |
| `python3 -I tools/lint_boundaries.py` | The three rules of the architecture and the builders' rules, by a scan: the Store's write handle only at the Gate's commit door, no async crate and no network crate but in the host (`hosts/`, and the stand-in far side under `proofs/`), disk only in Store and Secret, no clock or random number below the host, nothing below the Gate starts a thread. |
| `bash tools/probe_opened_items.sh` | Rule (j) of the lint from the compiler's side: core-gate as a shipped build links it (`cargo build -p host-node`) refuses every line of `tools/probe_opened_items.rs`, one per item or field core-gate opens to core-gate-tests alone. A test run that builds core-gate-tests beside other members turns those items on for all of them, so only this build shows what a host, a proof or a pack reaches. |
| `python3 -I tools/check_budget.py` | Every crate under 40,000 non-test lines of Rust (its tests excluded: `#[cfg(test)]` items, `tests*.rs`, files under `tests/`, `benches/` or `examples/`) and its own check under 10 seconds (seconds from the last `crate_seconds.sh` run). A crate over either is cut before more code enters. |
| `python3 -I tools/check_test_names.py <log>` | Every test of the trial core (`tools/baselines/trial-tests.tsv`: 1,028 passing, 9 ignored since card T23 is joined; 1,027 and 10 before the join; 1,026 and 11 at the end of the core wave) is still there by name, in the same state, with the same ignore reason. The log is the output of `test_change.py` (its line `members run:` names the members that ran: the baseline tests of those members are held, and the check says how many of the others it did not look at) or of `cargo test --workspace --exclude leaf-crypto --no-fail-fast` (every baseline test is held). `--self-test` runs both modes over fixed lines. |
| `python3 -I tools/workspace_hack.py` | `workspace-hack/Cargo.toml` names, as dev- and build-dependencies, every outside crate that one member's selection would build with other features than the whole workspace, each with the workspace's features; `test_change.py` selects it in every build, so no selection builds an outside crate (and the crates above it) again. Exit 1 when stale; `--write` writes it (the land step, after any change of a `Cargo.toml` or of `Cargo.lock`, then `cargo metadata --offline` so that `Cargo.lock` holds it). A shipped build and `cargo check` never see it. |
| `python3 -I tools/price_proof/check.py` | The price of a quote (`checked_ceiling`), the room and whether a price fits it (`checked_room`, `fits_room`), and the count of the money when a hold is taken and closed (`LineCount::with_hold`, `LineCount::closed`) are proved for every input, by Lean's kernel, against the compiler's intermediate code of quote.rs and hold.rs as they stand. NOT a check before a merge: a job of its own (`tools/price_proof/job.sh`) runs it after a file of `tools/price_proof/paths` changed and tells the lead what is not proved. Exit 0 proved, 3 only the steps moved, 1 not proved, 2 not checked; `tools/price_proof/README.md`. |

`bash tools/m1/two_machines.sh --steps 2,4,5,6,8` is THE TEST OF M1 as the door's commands on two machines (host B by ssh at
`M1_HOST_B`, the program `M1_PROGRAM`): one line per step, `step N green: ...` or `step N red: <the first answer that was not
the expected one>`; `tools/m1/day.sh` is step 8's 24-hour loop, whose record step 8 reads. Their headers give the configuration.

A script that starts this tree's program takes it from `trees_program` of `tools/m1/trees_program.sh`, a Python tool from
`tools/m1/trees_program.py`: a program that is named is taken and told in one line, else cargo builds it and says where it lies.
No tool puts a path of the target folder together by hand. `bash tools/m1/trees_program_test.sh` proves the function.

`python3 -I tools/list_marks.py` lists every `TRIAL[...]`, `CHOICE[...]` and `OPEN[...]` mark; `tools/rust_workspace.py` is the
module the Python tools share (members, sources, which lines are test code).

`tools/law-ledger.json` is the law ledger: one row `{id, home, check}` for each of the 301 laws of the formal core (home
`type`, `property_test`, `model_check` or `runtime`); a check is `none` or `<path>.rs::<test function>`. A law is held when
that test function exists (nothing is run). The landing's ledger step counts them (`laws held: <n> of 301`) and refuses a
change that takes a held law's check away. Every row starts at `none`; rows bind laws one at a time.

## The tests a change runs: the canary rule

1. A change of the core, a leaf, a host or the proofs runs the tests of every changed crate and of every member that depends on it, except packs.
2. Of the packs that depend on it, it runs the canary packs alone: every pack's tests open the Gate and the host, so by the graph every core change would reach every pack.
3. A change inside a pack runs that pack's tests, and those of every member that is no pack and depends on it: a proof that names a pack as its example is such a member, and its tests prove that pack through the Gate. The graph decides, not a list (a change of the notes pack also runs `proofs-gate`).
4. Every pack's tests run after the merge. They report and never block ("Tests prove a promise or a door. They run after merge and never block one.").

| When | Command |
|---|---|
| Before a hand-in or a merge | `python3 -I tools/test_change.py <crate> [<crate> ...] > <log> 2>&1`, or `--since <commit>` to read the changed crates from git, then `python3 -I tools/check_test_names.py <log>`. It builds once (`cargo test --no-run`), runs the test programs side by side (`--jobs N`, by default half the machine's threads; `--jobs 1` is one after another, in cargo's order) and the doc tests through one `cargo test --doc`; each program's output is printed whole, in cargo's order. It prints the cargo commands, the members it runs, the seconds of the build and of the run, the slowest programs, the counts and the seconds; exit 1 when a test failed, and the member is named. With `--since`, a change of the root `Cargo.toml`, of `Cargo.lock` or of `rust-toolchain.toml` rebuilds every member, so it counts as a change of every member that is no pack. A shared Rust source outside member folders counts for every member that names it directly with a literal `#[path]` or `include!`. The command lists files it left out. `--print` shows the commands only; `--every-dependent` is the old reading (every pack that depends on the change). |
| After a merge | `python3 -I tools/test_change.py --after-merge`: every pack's tests; a failing pack is printed and the exit code stays 0. Then each member's program after a merge (a test target named `after_merge` with `test = false`: a long run or a tail that no change waits for; today the store pilot's main run with `CASES_AFTER_MERGE` cases), reported the same way. Then `cargo test --workspace --exclude leaf-crypto --no-fail-fast > <log> 2>&1` and `python3 -I tools/check_test_names.py <log>`: every baseline test by name. |
| The rule itself | `python3 -I tools/test_change.py --self-test`: the rule, the files `--since` counts, the verdict of `--after-merge`, the `members run:` line and the run side by side (two members of which one fails: the exit code and the name; a bound of 1 runs in order; a bound of 2 runs two at once and keeps each output whole), over made-up members and fixed lines; no cargo. |

The canary packs are named in one place, `canary_packs` in `[workspace.metadata.tests]` of the root `Cargo.toml`, with the
reason for the choice; a person changes that line on purpose. `price_cut.py` measures by running `test_change.py` itself
for each change (one place for the rule and for the way the tests run); `--test-jobs N` sets the bound, and its last
line and `price_report.py` say the bound used.

One selection per run: Cargo unifies features over the members ONE command selects, so the build and the doc tests of
`test_change.py` select the members whose tests run, every member that turns a feature of a built member on
(core-gate-tests opens core-gate's steps to its tests) and the member `unify_features_with` names in
`[workspace.metadata.tests]` (workspace-hack). Only the reached members' programs run. A plain `cargo test -p <member>`
selects none of them and builds the flipped crates, and every crate above them, in a second variant: loop with
`test_change.py <member>` instead (measured on the builders' host for pack-mail: 6.8 s against 44.5 s).

Side by side, two members' tests run at the same time. A test that opens a fixed port, a fixed folder or a fixed file
name that another member's test also opens passes one after another and fails side by side: it takes a free port and
a folder of its own (`tempfile`). `--jobs 1` tells such a pair from a real fault.

## The figures that exist from day one, and the one command that reads each

Every figure is a measurement that is switched on by running a command. None needs a special build: no feature, no
`cfg`, no environment variable changes what a crate compiles to.

| Figure | One command | Where it lands |
|---|---|---|
| Seconds to check one crate after a one-line edit; seconds the same edit costs the whole workspace; seconds of the crate's tests; its lines | `tools/crate_seconds.sh <crate>` (or `--all`) | printed, and `target/figures/crate_seconds.tsv` |
| Lines of Rust per crate: total, test and non-test (the 40,000-line budget counts the non-test lines alone) | `python3 -I tools/check_budget.py` | printed (`--tsv` for a table) |
| Seconds per real change: the 118 changes of 14 to 28 Nov 2026 that touched the core, replayed as edits on this cut: check per change, the tests a change can reach (packs as canaries; `--every-dependent` measures the old reading as well), the core from nothing, what a pack pays, and after which changes a pack is checked again | `python3 -I tools/price_cut.py . tools/timing/changes_core_sets.tsv <out.json>` on the booked measuring machine (idle, 16 threads; about 25 minutes) | `<out.json>` and `<out.json>.cargo.log`; `python3 -I tools/price_report.py <out.json>` prints the gate's numbers, one line for each reading that was measured |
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
