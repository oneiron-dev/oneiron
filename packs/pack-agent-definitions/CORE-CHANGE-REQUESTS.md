# What this pack needs of the core

`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`

The needs the pack brief lists by id (G31, G140, G80, G145, G14, G1) and the ids the core named since (G6-15) are not
filed again; the sentences they block are NOT PASSED with that id in `NOTES.md`.

- ADEF-NEW-1 | a core verb `grant.narrow`, its input in `core_pack_api::decls::grant`: `NarrowArgs { grant: Id, powers_kept: BTreeSet<Name>, reach_kept: Option<Reach>, propose_only: bool }`, called by a body as `core.call_verb(&Name::new("grant.narrow"), &frame)`, judged for the giver, the holder or the holder's parent, a signed act; held (asked) when the caller is none of them | a tightening save narrows the living residents' Grants | sentence 4 (and the narrowing half of `set_off`)
- ADEF-NEW-2 | ANSWERED BY THE OWNER'S RULING, the PACK TAP (id PACK-TAP): one Owner act at a pack's admission names every agent the pack brings and its one signature admits them; the Gate builds it, nothing is changed here until it lands. Before: ANSWERED in part by the core's landing 31 (the forms of `people.invite`, `people.accept`, `grant.give` in `core_pack_api::decls`); the nested calls themselves are G6-15 (`gate.no_key_here`) | an admit is People's invitation of an agent with Grants | sentences 1, 2, 7 (its second half), 8: NOT PASSED with PACK-TAP
- ADEF-NEW-3 | ANSWERED by the core's landing 4 (`MemoryCalls::read_document`): the instructions stand in the version's document only | — | none
- ADEF-NEW-4 | LANDED AND USED (the core's landing 41; pages 14 and 17): `MemoryCalls::put_table_row_in_batch`; the form row of a version names its version's entity as its source, put in the same batch, looked up by its form key (test `a_versions_form_row_is_written_from_the_version_and_goes_with_its_erase_and_the_next_lands_at_a_new_key`) | a version's form row takes the reader rule of its version | none
- ADEF-NEW-5 | a body reads the slice of the act's agent: the powers, places and tools its Grant holds at the act's place (`ActContext` or `CoreCalls`, read-only) | an agent's new definition inside its slice lands on | none of the nine (the old agent-authored create, FIX 4472: until then an agent's new definition that names skills, connectors or verbs is saved off)
