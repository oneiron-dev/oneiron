# leaf-analyzer: notes

Measured by hand with `time` on the builders' host at 8 jobs (`tools/crate_seconds.sh` is not in NEW yet):
- `cargo check -p leaf-analyzer` after a warm one-line edit: 0.3 s (from nothing, with its 154 outside crates: 13.5 s)
- `cargo test -p leaf-analyzer`: 12.4 s with the build, 0.2 s for the tests alone (51 tests)
- lines of Rust: 5,369 (source 5,183 in 22 files, of them `lib.rs` 8 lines new; tests 186 in 1 file)

Copied from `crates/oneiron-retrieval/` @ fc850abbb26: the 21 files of `src/analyzer/` (5,152 lines), `tests/fingerprint_keep_analyzer_manifest.rs` (185 lines) and, byte for byte, `vendor/myanmar-tools/` (the Zawgyi model that `zawgyi.rs` embeds, its licence and provenance). Each copied `*.rs` file's first line names the old file. `src/lib.rs` is new: it declares `pub mod analyzer`, so every `crate::analyzer::` path in the folder stands unchanged.
Edits (14 lines): in `analyzer/manifest.rs` the two imports from `oneiron_contracts` (hex is `core_base::hex::encode`; the hash body, A-2); the test names `leaf_analyzer`.
Outside crates: `icu_normalizer`, `icu_casemap`, `icu_segmenter`, `icu_properties` (2.3.0, compiled data), `unicode-script`, `unicode-segmentation`, `whichlang`, `rust-stemmers`, `regex`, `sudachi` (the org's git fork), `jieba-rs`, `lindera` (both without an embedded dictionary), `sha2` 0.10, `serde`, `serde_json`, `thiserror`. 154 crates build on Linux. The old crate's `rmpv` is not needed (fusion's).
Where a meter of the engine will hang: `MultilingualAnalyzer::analyze` (one text to tokens), `MultilingualAnalyzer::discover` (the dictionaries' load: seconds and RAM), `normalize::normalize_with_offset_map` (the fold before the split).

`id | kind | weight | one line`

A-1 | CONTRACT-GAP | heavy | `distance/prepared.rs` (476 lines, the cosine distance of the brief) is not here: it is `use super::*` of `crates/oneiron-retrieval/src/distance.rs` (277 lines: `normalize_prepared` and the scalar, AVX2 and NEON kernels), which no brief names; the lead rules (LEAD.md L-1).
A-2 | CONTRADICTION | medium | `CHOICE[analyzer-manifest-hash]`: `canonical_hash` takes SHA-256 of the manifest's JSON directly; the old body went through the old fingerprint crate's legacy door (purpose `oneiron.retrieval.analyzer_manifest.v1`: SHA-256, tag not hashed), which NEW does not have; same bytes, held by `tests/fingerprint_keep_analyzer_manifest.rs`; more than an import changed, so by the common rules this one body is a PORT.
A-3 | SILENT | medium | The Unicode data is fixed by `Cargo.lock` alone: the manifest asks `icu_* = "2.2"`, the lock holds 2.3.0 (the old lock's); a `cargo update` to 2.4 can change tokens while `ANALYZER_VERSION` stays "v4", and then an index built before does not fail closed at the handshake.
A-4 | SILENT | medium | Six tests of the dictionary engines read `ONEIRON_TEST_SUDACHI_DICT`, `ONEIRON_TEST_JIEBA_DICT`, `ONEIRON_TEST_KODIC_DIR` and return at once when unset: on the builders' host they pass and the Japanese, Chinese and Korean morphological paths are not exercised.
A-5 | CONTRACT-GAP | medium | `sudachi` is a git source (`github.com/oneiron-dev/sudachi.rs`, rev `d8cba36`), as in the old manifest: a host without cargo's git cache needs GitHub access; it also brings `thiserror` 1.0.69 beside 2.0.21.
A-6 | TYPE-GAP | light | The brief expected the folder to import error and id types of `oneiron_contracts` and to get a small error type of its own; it imports neither (its errors are its own `DiscoverError` and the three engines' errors already), so no type was written.
A-7 | DOCS-DIFFER | light | Doc comments and `vendor/myanmar-tools/PROVENANCE.md` are the old ones: they name `crates/oneiron-retrieval/...`, `oneiron`'s `VaultConfig::dict_search_paths`, plan sections and the old repository's root `LICENSE` and `THIRD-PARTY-NOTICES.md`.
A-8 | CROSS-NOTION | light | The public path is `leaf_analyzer::analyzer::MultilingualAnalyzer` (the folder kept as a module); `core-memory` wraps it and must not write a second tokenisation rule in ranking (Astra's note on MAP row 83).

Added in the core wave: the cosine distance, copied from `crates/oneiron-retrieval/` @ fc850abbb26 with no edit: `src/distance.rs` (277 lines), `src/distance/prepared.rs` (476 lines) and the one cosine test of `tests/widened_seams.rs` as `tests/cosine_kernels.rs`. The parent file `distance.rs` is named by no row of the map; the child needs it (`use super::*`). No outside crate. Where a meter will hang: `PreparedCosine::distance` (one query against many candidates).
