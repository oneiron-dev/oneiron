# core-gate-bodies: notes of the cut (builder bgc-gate-cut, wave 0, Tue 1 Dec 2026)

Three numbers: `cargo check -p core-gate-bodies` after a warm one-line edit **0.71 s** | `cargo test -p core-gate-bodies` **1.73 s** after an edit (0.47 s with nothing to build) | **5,798** lines of Rust (4,057 without tests).
Measured by hand (`tools/crate_seconds.sh` is not there yet): nelly, 8 jobs, load 12 to 22 from other builders, median of 3, a private const appended to `src/core_body/memory.rs` before each run (the edit `price_cut.py` makes). `cargo check --workspace` after the same edit: 1.18 s (this crate, then `core-gate`). The uncut Gate, same machine, same way, same hour: check 0.99 to 1.04 s, `cargo check --workspace` 0.96 s, `cargo test -p core-gate` 8.84 to 10.22 s (6.5 s with nothing to build).

What this crate is: the core's own verbs, cut out of the trial's `core-gate` with no line of behaviour changed. `src/core_body/` as it was (17 files, the `#[path]` layout of `part_a.rs` and `part_b.rs` kept); new: `lib.rs`. It names `core-gate-read` and never `core-gate`, not as a dev-dependency either. Tests: 76 pass, names kept (`core_body::...`).

Where a meter would hang (not built): nowhere in this crate. A body's run is timed where it is called, `core-gate/src/call.rs` `run_body`.

bgc-b1 | CONTRACT-GAP | medium | The steps that are handed a key stay here and are `pub` (CHOICE[bgc-3]): `secret::put_with_keystore`, `rotate_with_keystore`, `retire_after_commit`, `replica::export_outside_body`, `seal_image_outside_body`, `hand_over_outside_body`. Astra's step 6 puts them in `core-gate`; their tests stand on this crate's bench (`part_b::testing`), which `core-gate` cannot reach without a public fixture. Each takes its keystore or key as an argument and holds none.
bgc-b2 | CROSS-NOTION | medium | Paths `crate::types::...`, `crate::judge::...`, `crate::verbs::...`, `crate::words::...` in the moved files resolve through `pub(crate) use core_gate_read::{judge, types, verbs, words}` in `lib.rs` (CHOICE[bgc-1]); rewriting them is mechanical once the lead's script has run.
bgc-b3 | DOCS-DIFFER | light | The crate has one module, `core_body` (`core_gate_bodies::core_body::part_a::...`): kept so that the 76 tests differ from before by the crate prefix only; making `core_body/mod.rs` the crate root is a rename.
bgc-b4 | SILENT | light | Refusal texts still name `core_body::part_b::secret::put_with_keystore` and the like; strings are behaviour, so they stand.
bgc-b5 | DOCS-DIFFER | light | The heads of `part_a.rs` and `part_b.rs` still say `pub(crate) fn verbs()` and "for the builders of `tables.rs`"; left as moved.
bgc-b6 | ORDER | light | 32 items became `pub` for `core-gate` (8 in `part_b.rs`, 8 in `secret.rs`, 5 in `replica.rs`, 4 in `people.rs`, 4 in `part_a.rs`, 2 in `pack.rs`, `all()` in `mod.rs`).
