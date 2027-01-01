# core-rows: notes of builder b02 (wave 0)

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `level_band`, `named_persons`, `version_of_stored`, `time_read`. A line below that names one tells how it was; the code stands in the history at 461504815.

Three numbers (the builders' host, 8 jobs, load average 3 to 5, median of 3, measured by hand with a script of mine because
`tools/crate_seconds.sh` is not there yet: `measure_crate_seconds.py` in my job folder):

- `cargo check -p core-rows` after a warm one-line edit: **0.25 s**
- `cargo test -p core-rows` after a one-line edit, build and run: **0.53 s** (9 tests)
- lines of Rust: **1,548** (source 1,292; tests 256). Budget 40,000 lines and 10 s: far under both.

The whole workspace checks again in 2.57 s after a one-line edit here (same machine, same load).

Second core wave, after the reader rule of a plain kind and a body's moves entered the seam (`tools/crate_seconds.sh core-rows`,
the builders' host at 5 jobs, beside other builders): check 0.25 s, tests 0.50 s, 1,958 lines of Rust.

Fan-out, after the stored forms of a claim and of an edge entered the seam (`tools/crate_seconds.sh core-rows`, the builders'
host at 5 jobs, beside other builders): check 0.51 s, tests 1.17 s, 2,243 lines of Rust; the workspace checks again in 7.66 s.

Second core wave, after the personal line of a kind entered the seam (`KindDecl::personal_export_setting`, the mail pack's
request R3; `tools/crate_seconds.sh core-rows`, the builders' host at 5 jobs, beside other builders): check 0.32 s, tests
0.61 s, 2,028 lines of Rust. The whole workspace checks again in 4.35 s after a one-line edit here.

Second core wave, after the mend that followed the second reading of the memory piece (`KindDecl::reader_rule_fits`
answers false for `ReaderRule::SubjectAndOwner` until the subject's id is settled; `memory::MEMORY`; `store::KEY_PART` and
`store::key_in_parts`; `tools/crate_seconds.sh core-rows`, the builders' host at 5 jobs, beside other builders): check
0.42 s, tests 0.84 s, 2,097 lines of Rust. The whole workspace checks again in 4.62 s after a one-line edit here.

## What stands for what

The crate started as the trial's values, cut out by the lead (931 lines: `scope` 145, `store` 520, `memory` 231,
`replica` 19, the root 16). Brief 02 names no old file for this crate: the old engine has no crate of row values.
Added in wave 0, 617 lines (361 source, 256 tests):

| piece | lines here | what it stands for |
|---|---:|---|
| `src/form.rs` | 224 | the trial's two positional encoders (`Declaration::encode`, `Draft::of`) and the strict read each site would write (core-base note B01-6) |
| `src/act.rs` | 120 | the six shapes of fold rule in seven notions and Secret's local `ActParts` (card T1) |
| `scope.rs`: `Sight`, `ScopeValue`, `Location` | 129 added | 22 lines moved from `core-scope`; nine builders' stand-ins for "at the vault" (card T5) |
| `store/mod.rs`: the stored row, `Batch::uses` | 138 added | the Gate's `UseBlob` step for a pack's bytes (store-10) |

## Where a meter of the engine will hang (none is built)

- `form::encode`, `form::decode`: values written and read, their bytes. `decode` writes the value again to compare: two encodes per read.
- `Row::to_stored`, `Row::from_stored`, `Row::version_of_stored`: rows written, read and pinned.
- `Change::from_batch`: batches stamped, their ops.
- `View::scan_range` (the default body): rows read to answer a range.

## Marks

`CHOICE[T16]` (`form.rs`, `store/mod.rs`), `CHOICE[T16-id]` (`form.rs`), `CHOICE[T13]`, `CHOICE[T5]` (`scope.rs`),
`CHOICE[T1]` (`act.rs`), `CHOICE[large-bytes]` (`store/mod.rs`). Old forms kept beside them: `TRIAL[seam-T16]` on
`Row::version`, `Row::read`, `Draft::of`; `TRIAL[seam-T5]` on `Place`. (`TRIAL[seam-T16-reader]` went in the core wave.)

## Points (id | kind | weight | one line)
- cw2r-1 | CHOICE | medium | `KindDecl::readers` (`ReaderRule`, need G95) is left out of the stored form when undeclared (`store/tests_reader_rule.rs` holds the bytes); `KindDecl::reader_rule_fits` says that only a `Table` declares one; nothing calls it yet (the pack's validation is the place).
- cw2r-2 | CHOICE | medium | `MemoryCalls::{put_entity, state_claim, put_table_row}` have bodies that refuse (`memory.move_not_made`), so an implementor outside Memory compiles unchanged; Memory's two doors implement all three.
- cw2r-3 | CHOICE | light | `NewClaim`, `ClaimId` and `Stake` moved here from `core-memory` (which names them as before), beside `NewRecord`: a method of the contract takes them.

R02-1 | TYPE-GAP | heavy | RESOLVED in the core wave: an id is one binary of 33 bytes in a stored form (CHOICE[T16-id]) because `Id` writes itself so in core-base, a typed id with it. The adapter `form::id33` is deleted and no golden byte moved.
R02-2 | CONTRACT-GAP | heavy | RESOLVED in the core wave: `form::decode` calls the strict reader of core-base (`fingerprint::read_canonical`), which is strict by writing the value again and comparing.
R02-3 | TYPE-GAP | heavy | Only the new functions use the stored form. `Row::version`, `Row::read` and `Draft::of` stay positional, and about 80 files of the notions write and read row bodies with postcard by hand. Each notion's brief moves its rows; the Store's brief moves the row.
R02-4 | TYPE-GAP | medium | `Location` is defined and tested and nothing carries it yet: `Row::place` is a `Place`, Setting keeps its stand-in place, the Gate its "log's place". Scope's judgement over a `Location` (a sight at the vault's level) is brief 04's and 20's.
R02-5 | CROSS-NOTION | medium | `ActParts::signer` is an id, not a key: Secret needs one id rule for a public key, and Vault one function from its `SignedAct` to `ActParts`. No notion's fold rule is moved onto `FoldRule` here.
R02-6 | SILENT | medium | `Change::from_batch` turns `Batch::uses` into `Op::UseBlobFor` with no check of its own. The Gate's `check_batch` refuses a batch with uses until brief 22 checks that the bytes were staged by that act.
R02-7 | DOCS-DIFFER | light | An archive's open form (JSON) now writes an id as a list of 33 numbers where it wrote a map of rule and bytes; the adapters read a binary and a list. All archive tests pass; a reader outside the engine would see the change.
R02-8 | CONTRACT-GAP | light | `Op::UseBlob` and `Op::DropBlob` (a use that names no row) stay for the Gate's own bytes; a pack's bytes always name their row.
- fo-m2-1 | CHOICE | medium | the stored forms of a claim and of an edge (`memory::ClaimBody`, `EdgeBody`, with `BeliefState`, `ApprovalState`, `TABLE_EDGE`, `claim_key`, `edge_key` and the new `claim_of_key`) moved here from `core-memory`, which names them as before: a pack's body decodes a claim or an edge row its view gives (needs SQ-N1 and SQ-N2 of saved-query). A test holds the body bytes and the keys `core-memory` wrote before the move. The forms write nothing: a claim is stated through `MemoryCalls::state_claim`.
- fo-m2-2 | CHOICE | medium | `MemoryCalls::read_document(view, entity) -> Option<String>` has a body that answers `None`, so a holder of the trait outside Memory compiles unchanged; Memory's two doors and the Gate's door of an act answer it.
- fo-m4-1 | CHOICE | medium | two more reads on `MemoryCalls`, each with a body that answers nothing (`None`, an empty list), so a holder of the trait outside Memory compiles unchanged: `sources_of(view, row) -> Option<SourcesOf>` (the direct sources of a row the act's view gives: `SourcesOf { shown: Vec<RowKey>, not_shown: usize }`, a source the view does not give is counted and never named) and `rows_written_from(view, source) -> Vec<RowKey>` (the rows of the calling pack's own kinds that name a shown source directly). The fan-out's needs AFFECT-N2 and AFFECT-N3. No signature that stood was changed.

## Trial points audited for Wave 0 strict marks gate

- **TRIAL[cw-c-personband-1]** `core/core-rows/src/memory.rs:163`: a `Power` holder reads nothing until the run that judges powers.
- **TRIAL[cw2-m1-memory-2]** `core/core-rows/src/store/kinds.rs:355`: `SubjectAndOwner` fits a plain table again once subject id mapping in the Gate is settled.
- **TRIAL[fo-c-memory-3]** `core/core-rows/src/store/kinds.rs:163`: lower layers can check reserved names through `core_rows::store::CORE_PREFIXES`. Pack re-exports the same constant as `core_pack::CORE_PREFIXES`.

## Five-Loss Guard List

- **sole-copy data lost**: A stored version 1 row from before the readers field still reads with its original body and stamp. Guard: `store::tests::t16_the_golden_row_of_version_1_keeps_its_bytes_and_its_version`. Break: in `src/store/mod.rs`, `Row::from_stored`, `crate::form::decode(stored)` becomes `crate::form::decode(&stored[1..])`.
