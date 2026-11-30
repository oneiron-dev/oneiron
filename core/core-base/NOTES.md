# core-base: notes of builder b01 (wave 0)

Three numbers (nelly, 8 jobs, load average 29 from the other builders, median of 3, measured by hand with a
stopwatch around the command because `tools/crate_seconds.sh` is not there yet):

- `cargo check -p core-base` after a warm one-line edit: **0.22 s**
- `cargo test -p core-base` after a one-line edit, build and run: **1.92 s** (1.16 s with nothing to build; 70 tests)
- lines of Rust: **2,565** (source 1,398; tests 1,167). Budget 40,000 lines and 10 s: far under both.

The whole workspace checks again in 4.32 s after a one-line edit here (same machine, same load; the brief's
2.87 s was bel, idle, 16 threads). From nothing, `rmp`, `rmp-serde`, `rmpv`, `core-base-derive` and this crate
check in 0.8 to 1.0 s together.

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
- `canonical_bytes`: records encoded and their bytes. It encodes, reads the bytes into a tree, and writes again: three passes and one tree per record.
- `file_hash`, `FileHasher::update`: bytes hashed.
- `Register::get`, `RegisterBuilder::declare`: lookups and declarations. `Life::go`: moves checked (a scan of the rows).

## Points (id | kind | weight | one line)

B01-1 | DOCS-DIFFER | heavy | The id rule is not ARCH-0091's: old is BLAKE3 in derive-key mode with the purpose as context, each part as u64-LE length and bytes, 32 bytes out; rule 1 of the trial is plain BLAKE3 over `01, purpose length u16-LE, purpose, count u32-LE, parts`, stored as 33 bytes with the rule byte. The trial's form is kept (the lead's ruling) and pinned by six examples in `tests/fingerprint_rules.rs`.
B01-2 | TYPE-GAP | heavy | In the canonical record form an `Id` is written by its derived serde form: a map of `rule` and 32 numbers, 46 to 78 bytes, the length depending on the id's own bytes. Stored it is 33. One bin of 33 bytes would be 35 and fixed. Not changed here: it changes every stored form that holds an id.
B01-3 | FAULT | medium | Rule 1 is plain BLAKE3, so the `file_hash` of a body that spells rule 1's transcript equals the 32 bytes of that id. The old derive-key mode kept the two apart by construction; here only the type and the rule byte do. A rule 2 in derive-key mode closes it and leaves every stored rule-1 id valid.
B01-4 | DOCS-DIFFER | medium | Chapter 7 asks one Register row per form: purpose, version and a pinned example. The trial's purposes (124 written with `Purpose::new`, more with `typed_id!`) carry no version of the form (`vault.signed_act`, `gate.effect`); a change of what is hashed has only a new purpose text to go to. Not changed: it changes every id.
B01-5 | CONTRACT-GAP | medium | `#[derive(Words)]` admits any row spelling without white space (serde's default `PendingReview`). `Name` admits one alphabet (CF-14). A list whose rows must be names needs `rename_all = "snake_case"`; nothing refuses the build without it. One `Name::new` per row in the derive would; that changes the copied derive, so it waits for the lead.
B01-6 | CONTRACT-GAP | medium | This crate writes the canonical bytes and has no reader. Each crate above would call `rmp_serde::from_slice` itself, and a strict read (canonical bytes only, no trailing bytes, no key twice) would be written per site: the old engine's repeated mechanism a11.
B01-7 | CONTRACT-GAP | light | `Life::only` answers `register.no_such_move` also when a move has several ends, which is the caller's fault and not a missing row. RG1 wants each cause its own word; a second word is a seam change.
B01-8 | SILENT | light | `Id::of` casts the count of parts to u32 and the purpose length to u16 with no check. A purpose is at most 64 bytes and the frames stay prefix-free whatever the count.
B01-9 | TYPE-GAP | light | `canonical_value_bytes` takes an `rmpv::Value`, so `rmpv` is in this crate's public surface; a crate above that holds MessagePack values names `rmpv` at the same version.
B01-10 | DOCS-DIFFER | light | "No two Registers share a NAME" (the old trait's words) is checked nowhere: the old merge-check script did not come over. A `RegisterBuilder` over the lists' names at the join would hold it.
B01-11 | CROSS-NOTION | light | The pack byte map of ARCH-0058 (a local byte per installed pack kind, interned at install, remapped by name between vaults) needs the Store and a batch. It cannot sit here; if local bytes come back they belong to Pack.
B01-12 | DOCS-DIFFER | light | Three pieces marked COPY are ports: the old `lib.rs` (the trial's `Id` and `file_hash` stay), the derive's `lib.rs` (SideKey cut, the examples moved to the trait so that the derive names nothing above it), and the rule tests (the legacy recipes and the central list cut; `serde_json` replaced by a hand-written `Serialize`).

B01-13 | CONTRACT-GAP | medium | The derive writes the path `::core_base::register::Words`. A pack that names `core-pack-api` alone cannot use it: the path does not resolve there. serde's way is an attribute that names the crate (`#[serde(crate = "...")]`); `typed_id!` has no such limit because it uses `$crate`.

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
