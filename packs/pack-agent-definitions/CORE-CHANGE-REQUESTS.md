# What this pack needs of the core

`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`

The needs the pack brief lists by id (G31, G140, G80, G145, G14, G1) are not filed again; the sentences they block are
NOT PASSED with that id in `NOTES.md`.

- ADEF-NEW-1 | a core verb `grant.narrow`, its input in `core_pack_api::decls::grant`: `NarrowArgs { grant: Id, powers_kept: BTreeSet<Name>, reach_kept: Option<Reach>, propose_only: bool }`, called by a body as `core.call_verb(&Name::new("grant.narrow"), &frame)`, judged for the giver, the holder or the holder's parent, a signed act; held (asked) when the caller is none of them | a tightening save narrows the living residents' Grants | sentence 4 (and the narrowing half of `set_off`)
- ADEF-NEW-2 | the input and output forms of `people.invite` (with `PersonKind::Agent`, the admitting `machine: Id` and the Grants to give), `people.accept` and `grant.give` named in `core_pack_api` (`decls::people::{InviteArgs, Invited, InvitationArgs}`, `decls::grant::Give`), so a body calls `core.call_verb(&people::INVITE, &frame)` | an admit is People's invitation of an agent with Grants | sentences 1, 2, 7 (its second half), 8
- ADEF-NEW-3 | `MemoryCalls::read_document(&self, view: &dyn View, entity: EntityId) -> Option<String>` (the core has `core_memory::narrowed::read_document`; a pack cannot reach it) | `get` reads instructions from the version's own document | none: the form row, erased with the version, carries the text meanwhile (a stand-in shaped to fit, so filed)
- ADEF-NEW-4 | `MemoryCalls::put_table_row` (or a derived row's draft) that may name as its source a row the same batch puts | a version's form row cannot take the reader rule of its version | none: the form row has no reader rule and is cut to the call's place by the body
