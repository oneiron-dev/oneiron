check_s 0.91 | test_s 39.89 | rust_lines 3499 (tools/crate_seconds.sh import-old, JOBS=5, on the builders' host under load; test_s is the build and the run of `cargo test -p import-old` after a one-line edit)

# import-old: notes (brief 25), one line per point: id | kind | weight | one line

io-1 | CONTRACT-GAP | heavy | 37 of the 49 kinds of the old signed log are refused by name (NotCheckedYet): their payloads (slip_mint and its slip_wire.rs, owner_root, owner_work_*, world_*, federation_*, setting_*, ...) are each a codec of their own file in crates/oneiron-authority/src/authority; twelve are read (CHECKED_LOG_KINDS)
io-2 | CONTRACT-GAP | medium | a P-256 key or signature of the old signed log is refused by name: its verifier (the outside crate p256, and the passkey assertion of webauthn_assertion.rs) is not in this workspace
io-3 | CONTRACT-GAP | medium | the archive's signed log rows are not located yet: check_identity takes the genesis bytes from its caller; the join finds them (which records/entity/<type>.jsonl, and how its ExportBody carries the MessagePack bytes)
io-4 | TYPE-GAP | medium | the archive's rows are ExportBody JSON; the claim and Grant bodies here are read from MessagePack (the old store's and the old sync's bytes); the JSON readers of each record kind are not built
io-5 | SILENT | medium | the manifest is held to its old key set, but only records, files, format, version and source_vault are read; serializer, storage, the omissions and the withheld lists are copied as they are and read by nobody yet
io-6 | SILENT | light | a copy cut short by a crash leaves a folder that exists; a later read into it is refused (the folder exists), and a reader of that folder must check it against its manifest again (each member's length and BLAKE3 are in it)
io-7 | SILENT | light | a removal that fails after a fault of the copy is not reported beside the refusal: the folder (owner-only) stays
io-8 | DOCS-DIFFER | light | the old reader allowed a type byte followed by fifteen 0xFF as an entity id when the type had no short prefix; this reader refuses it for every type byte (stricter, never wider)
io-9 | DOCS-DIFFER | light | the old six-axis Scope was read through serde from MessagePack, which also accepts a struct as an array; this reader takes the named map the encoder wrote and refuses the array form
io-10 | CONTRACT-GAP | light | the map's properties FP2, SC15, SC18, SC22, VA7, GR29 and GR30 are proved here by example tests, not yet as proptest properties under their ids
