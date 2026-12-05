# Needs of the core: pack `code` (crate `pack-code-history`)

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

Filed by the mend run after the second reading:

- CODEH-N1 | `MemoryCalls::read_rows` (or `read_rows_after`) that filters on one named field of an Entity, or an Entity's key under a prefix its pack chooses | the ingest reads one repository's symbols, not the project's | none (a cost: the reading's line on the ingest)
- CODEH-N2 | after the erase of a person, a row they wrote no longer names them: its `stamp.who` reads as an erased actor (or the body is told that the id is erased) | an erased author's id stays in every row they wrote | "no ROW names an erased author" (FIX 6258, 6868, 7348, 7390): NOT PASSED; `code.blame` and `code.read` name an actor only while their row is shown (today: to the Owner alone), and the versions entry still names them

Filed by the mend run after the third reading:

- CODEH-N3 | a receipt of a pack's act can carry ids the pack names (a field of the Receipt the body's answer fills, kept with the receipt's word) | the receipt of a pointer's move names no commit | 6.2, its half "its receipt names both commits": NOT PASSED (the answer names both)

Filed by the mend run of 6 Dec (the outside readings of the door half):

- CODEH-N7 | a pack rewrites the label and the fields of an Entity of its own kind in a batch (the old fields' history kept as Memory keeps it) | a renamed file document answers at its new path | sentence 5 (a rename by a commit leaves `code.file.open` at the new path making a second document)
- CODEH-N8 | the door gives the length in bytes of a document's text at a version without the text (`read_len_at(view, document, version) -> Option<u64>`) | a file past the ceiling is never read whole | none (the ceiling is kept; the read is not)
- CODEH-N9 | a body draws a value no reader can guess (a salt) that its batch keeps in a row it writes | a path's fingerprint that the file's erase makes unreadable | none (`code.verify` binds a name row's id, not its text)

The needs the pack's brief lists by their id, as they stand against the core today:

- G37 | a document with versions, cursors and forks, and a read of many documents each at a named version as one moment | a file as a document is the pack's second half | 6.1, 6.5, 6.7 (NOT PASSED)
- G86 | a kind declares its rule of merge: `code.pointer` has one writer, and the write that gives way comes back as a change | two machines move one pointer | 6.4 across machines (its part on one machine is passed)
- G20 | a Grant narrowed to a repository (a row) that carries paths | one project for each repository until then | none
- G192 | a kind says when its document is indexed again | the index at the tested version | none (waits for G37)
- G45 | edges between entities of the pack's own kinds in the batch that puts them | MET by the core as it stands (Memory's edge move): the ingest writes symbols and edges in one act | none
- G1, G2, G3, MARK, and "a body writes an Entity and a Claim" | MET: the filled port is called, the ingest hears the pointer's move, file bytes are large bytes, the key carries its mark, the repository is an Entity and the conflict a Claim | none
- CODEH-N4 | a step of the Gate that brings an upgrade candidate into force once its test run passed (and its ask, where it widens, settled): the caller of `core_pack::accept_upgrade_given` that core-gate-bodies `core_body/pack.rs` marks TRIAL[join-T17-upgrade] | a landed pack's next version never comes into force | the rule for every run on a landed pack (a vault of 0.1.0 takes 0.2.0)
- CODEH-N5 | `rows::memory::record_id(kind: &Name, origin: &[u8]) -> RecordId`, the one rule `put_record` uses, as `entity_id` is for an entity | a repeated change.open must find its change before the put | `code-workspace`'s CWS-N3: code.change.open with the caller's own id
- CODEH-N6 | a kind of the pack's own that declares `indexed: Indexed { graph: true, .. }` (the brief's section 2: `code.symbol` and `code.edge`, "indexed: graph") is written by its body through Memory's own moves: the graph index rows those moves carry (`memory.index.graph.edge`) are refused today, `gate.not_your_table` ("memory.index.graph.edge is core's"), so the ingest cannot run once the kinds declare it | symbols and edges join Memory's graph walk | 6.7's "their index entries" (no entry is made, so the erase has none to take)
- CODEH-N10 | a body adds a source to a row of its own kind already written (`MemoryCalls::add_source(view, kind, cx, row, source) -> Result<Batch, Refusal>`; the row's lineage names the new source, so that source's erase takes it) | a path given later to a file still copies it | none of the gate's sentences (the erase of a later file leaves a conflict's path; a capture's bytes do not take a name written before them)
