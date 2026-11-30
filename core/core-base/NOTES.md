# core-base: notes (builder b01 in wave 0, builder bcb in the core wave)

Three numbers after the core wave's change (`tools/crate_seconds.sh core-base core-base-derive`, 4 jobs, load average 51
from the other builders):

- `cargo check -p core-base` after a warm one-line edit: **0.25 s** (the derive: 0.32 s)
- `cargo test -p core-base` after a one-line edit, build and run: **2.90 s** (76 tests; the derive: 0.40 s)
- lines of Rust: **2,791** (source 1,503; tests 1,288), and 411 in `core-base-derive`. Budget 40,000 lines and 10 s: far under both.

Wave 0 measured 0.22 s, 1.92 s and 2,565 lines (371 in the derive). The whole workspace checks again in 14.4 s after a
one-line edit here, at that load.

## What the core wave changed (builder bcb)

- **The id's stored form.** `Id` writes itself: ONE binary of 33 bytes (the rule byte, then the hash) in a binary form,
  its lowercase hex text of 66 characters in a form people read (`is_human_readable`). A typed id is a newtype over it
  and follows. The reader takes the binary, the hex text and a list of 33 numbers (bytes written before the id had a
  form of its own); nothing else, and no rule this build does not know. The adapter `core_rows::form::id33` is gone.
- **The strict reader.** `fingerprint::read_canonical` beside `canonical_bytes` (`src/fingerprint/reader.rs`, 48
  lines): only the bytes `canonical_bytes` writes for the value are read. `core_rows::form::decode` calls it.
- **`#[derive(Words)]` in a pack.** `#[words(crate = "core_pack_api::base")]` tells the derive where `core-base` is;
  without the line it is `::core_base`.
- **A row is a `Name`.** The derive writes one `Name::new` per row and makes every row once while the crate is built
  (`as_name`), so a spelling outside a name's alphabet fails the build.

## What stands for what (lines at fc850abbb26 against lines here)

| old piece | old lines | here | lines here |
|---|---:|---|---:|
| `oneiron-fingerprint/src/record.rs` | 174 | `src/fingerprint/record.rs`, copied | 175 |
| `oneiron-fingerprint/src/lib.rs` | 257 | `src/fingerprint/running.rs` (ported) and `Id::of_record`; the rest is the trial's `Id`, `Purpose`, `file_hash` | 93 + 13 |
| `oneiron-hex/src/lib.rs` | 255 | `src/hex.rs`, copied by the lead | 256 |
| `oneiron-fingerprint/tests/fingerprint_rules.rs` | 544 | `tests/fingerprint_rules.rs`, ported (the legacy recipes, 122 lines, are brief 25's) | 449 |
| `oneiron-contracts/src/register.rs` | 36 | `src/register/words.rs`: the trait, and the derive's examples | 135 |
| `oneiron-derive/src/register.rs`, `lib.rs` | 475 | `core/core-base-derive/` | 371 |
| `oneiron-contracts/tests/register_derive.rs` | 246 | `tests/words_derive.rs`, ported | 245 |
| `oneiron-fingerprint/src/purposes/` (57 files) | 2,039 | nothing new: the trial's `Purpose::new` and `check_purposes_distinct` | 0 |
| kind bytes and the pack byte map (4 files) | 891 | nothing new: a kind is its `Name`, stored as spelled | 0 |
| `registry_table.rs` (the closed list) | 645 | nothing new: the trial's `RegisterBuilder` and `Register` | 0 |
| namespaces (3 files) | 207 | nothing new: `Name::first_segment`, `Name::is_under` | 0 |
| the structural kind registry (2 files) | 695 | nothing new: the trial's `Register` | 0 |

6,464 old lines stand behind 2,936 lines here (both crates, tests included); 1,769 of them are source.

## Where a meter of the engine will hang (none is built)

- `Id::of`: ids made, bytes hashed.
- `read_canonical`: records read, their bytes, and refusals by cause. It decodes, encodes again and compares: the price of a strict read is one encode per record.
- `canonical_bytes`: records encoded and their bytes. It encodes, reads the bytes into a tree, and writes again: three passes and one tree per record.
- `file_hash`, `FileHasher::update`: bytes hashed.
- `Register::get`, `RegisterBuilder::declare`: lookups and declarations. `Life::go`: moves checked (a scan of the rows).

## Points (id | kind | weight | one line)

B01-1 | DOCS-DIFFER | heavy | The id rule is not ARCH-0091's: old is BLAKE3 in derive-key mode with the purpose as context, each part as u64-LE length and bytes, 32 bytes out; rule 1 of the trial is plain BLAKE3 over `01, purpose length u16-LE, purpose, count u32-LE, parts`, stored as 33 bytes with the rule byte. The trial's form is kept (the lead's ruling) and pinned by six examples in `tests/fingerprint_rules.rs`.
B01-2 | TYPE-GAP | heavy | RESOLVED in the core wave: an `Id` writes itself as one binary of 33 bytes (35 in the canonical record form, fixed), a typed id with it. Before, the derive wrote a map of `rule` and 32 numbers, 46 to 78 bytes.
B01-3 | FAULT | medium | Rule 1 is plain BLAKE3, so the `file_hash` of a body that spells rule 1's transcript equals the 32 bytes of that id. The old derive-key mode kept the two apart by construction; here only the type and the rule byte do. A rule 2 in derive-key mode closes it and leaves every stored rule-1 id valid.
B01-4 | DOCS-DIFFER | medium | Chapter 7 asks one Register row per form: purpose, version and a pinned example. The trial's purposes (124 written with `Purpose::new`, more with `typed_id!`) carry no version of the form (`vault.signed_act`, `gate.effect`); a change of what is hashed has only a new purpose text to go to. Not changed: it changes every id.
B01-5 | CONTRACT-GAP | medium | RESOLVED in the core wave: the derive writes one `Name::new` per row, so a row that is no `Name` (serde's default `PendingReview`) fails the build; a list states `rename_all = "snake_case"` or names its rows.
B01-6 | CONTRACT-GAP | medium | RESOLVED in the core wave: `read_canonical` is the one strict reader. The forms above that still call `rmp_serde::from_slice` or `postcard::from_bytes` by hand are counted in the builder's hand-in, not changed.
B01-7 | CONTRACT-GAP | light | `Life::only` answers `register.no_such_move` also when a move has several ends, which is the caller's fault and not a missing row. RG1 wants each cause its own word; a second word is a seam change.
B01-8 | SILENT | light | `Id::of` casts the count of parts to u32 and the purpose length to u16 with no check. A purpose is at most 64 bytes and the frames stay prefix-free whatever the count.
B01-9 | TYPE-GAP | light | `canonical_value_bytes` takes an `rmpv::Value`, so `rmpv` is in this crate's public surface; a crate above that holds MessagePack values names `rmpv` at the same version.
B01-10 | DOCS-DIFFER | light | "No two Registers share a NAME" (the old trait's words) is checked nowhere: the old merge-check script did not come over. A `RegisterBuilder` over the lists' names at the join would hold it.
B01-11 | CROSS-NOTION | light | The pack byte map of ARCH-0058 (a local byte per installed pack kind, interned at install, remapped by name between vaults) needs the Store and a batch. It cannot sit here; if local bytes come back they belong to Pack.
B01-12 | DOCS-DIFFER | light | Three pieces marked COPY are ports: the old `lib.rs` (the trial's `Id` and `file_hash` stay), the derive's `lib.rs` (SideKey cut, the examples moved to the trait so that the derive names nothing above it), and the rule tests (the legacy recipes and the central list cut; `serde_json` replaced by a hand-written `Serialize`).

B01-13 | CONTRACT-GAP | medium | RESOLVED in the core wave: `#[words(crate = "...")]`, as serde's `#[serde(crate = "...")]`; a pack gives `core_pack_api::base`.

BCB-1 | DOCS-DIFFER | medium | In a positional binary form (postcard) an id is now a length byte and 33 bytes, where the derive wrote 33 with no length. Every positional row body that holds an id, and every id made over such bytes, differs from the trial's. No test pinned one and no golden byte of the seam crates moved.
BCB-2 | CONTRACT-GAP | medium | In JSON (an archive's open form and its manifest) an id is hex text, where the adapter wrote a list of 33 numbers. The reader still takes the list; but a signed manifest that is written again before its signature is checked would be written as hex, so an archive signed with lists would not verify. None exists outside tests.
BCB-3 | CONTRACT-GAP | medium | `read_canonical` is strict by writing the value again and comparing (`CHOICE[strict-by-writing-again]`). A walk over the bytes alone cannot hold "whatever reads writes back": a defaulted field spelled out, or a field the type does not know, would read, and one value would have two pins. The cost is one encode per read; a byte walk in front of it would only name the cause more finely.
BCB-4 | SILENT | light | One visitor reads an id from all three spellings, so a self-describing binary form (MessagePack) read without the strict reader also takes hex text and a list. `read_canonical` refuses both: they do not write back as the binary.
BCB-5 | TYPE-GAP | light | `read_canonical` asks `T: Serialize`: a type that is read and never written cannot be read strictly.
BCB-6 | CONTRACT-GAP | light | Five of serde's eight `rename_all` rules (UPPERCASE, PascalCase, camelCase, the two SCREAMING ones) can no longer spell a row. The derive still knows them, to work out the name serde writes before `Name::new` refuses it; the refusal is `Name::new`'s panic at const evaluation and points at the derive, not at the variant.
BCB-7 | CONTRACT-GAP | light | The trait `Words` gained a required method, `as_name`. A hand-written `impl Words` (none in the workspace) must write it.

## Properties with no test here, one line each

- FP2: which inputs an id keeps across a retry or a reimport is the caller's choice of parts; no code of it is here.
- FP7: no counter search came over. The counter's encoding is `Fingerprinter::u64`: 8 bytes, low byte first, one framed part (`number_and_flag_are_framed_parts`).
- FP8: a derived id has no reserved range. Every `Id::of` reads back from its stored form; rule byte 0 is refused (`rg7_a_stored_id_reads_only_a_declared_rule`).
- FP9: no session key and no process key below the host.
- RG7 for a list of words: a stored word is its name, not a number; a row that is retired stays in the enum, so its name is never given to another meaning. The one numeric table here is the rule byte of an id, and that is tested.
- RG5, the part on pack bytes as decimal text: there are no kind bytes; a kind is its `Name`, and a decimal text is a valid name (`rg5_rg6_a_name_has_one_spelling_in_every_form`).

## Marks

No `TRIAL[...]` mark. Three `CHOICE[...]` marks here, one in `core-base-derive`: `running-keeps-parts`, `file-hasher-name`,
`words-name`, `derive-examples-on-the-trait`.
