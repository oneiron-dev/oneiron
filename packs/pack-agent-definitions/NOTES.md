# pack-agent-definitions: notes of the first build

- Lines of Rust: 1,051 of code (`src/` without `src/tests.rs`), 407 of tests; the pieces marked DONE below stand for
  2,939 old lines, the pieces marked PART for 3,202 more; 11,821 old lines for the whole brief.
- `cargo check -p pack-agent-definitions` after a one-line edit: 0.50, 0.78, 1.24 s; `cargo test -p
  pack-agent-definitions` after a one-line edit (build and run): 3.34, 3.58, 3.61 s. Three runs each on the builders'
  machine, shared with other builders (load about 39 on 32 threads).
- Tests: 16 (7 of the declaration and the pure rules, 4 of them properties; 9 through the base host in a rooted vault).

## What the pack is
A definition is a saved recipe for an agent (the pack brief, section 1). Each version is an entity of Memory's
(`agentdef.definition`, in Memory's entity table, its instructions as the text document, indexed by words). A new save
makes a new version that names the version before as its source, so an erase of earlier words reaches the later ones
(the chief's rule 1); no version is changed in place (ADEF-I4). Beside each version, a derived row `agentdef.form`
(keyed `<the version's stored id>/form`, in the version kind's `erased_with`) holds its fields. One row per definition in
`agentdef.state` holds ids, numbers and states only: the newest version, on or off, retired, the origin of a fork.

CHOICE[ADEF-Q1] A is built: the Gate reads no row of this pack; the bound is to become a Grant at an admit and a run's
narrowing at a spawn. Neither is built yet (see the gate below).

## The gate (the pack brief, section 6)
| # | sentence | state | test or need |
|---|----------|-------|--------------|
| 1 | save and admit a resident; its Grant is the bound cut to the giver's; one `made` row | NOT PASSED | ADEF-NEW-2 (People's forms from a pack); G140 |
| 2 | with the hold not lifted, the Gate judges the resident as before | NOT PASSED | ADEF-NEW-2 (no resident can be admitted) |
| 3 | a child spawned from a definition is refused a verb its bound leaves out | NOT PASSED | G31 |
| 4 | a tightening save narrows the resident's Grant in the same act, once | NOT PASSED | ADEF-NEW-1 (a Grant's narrow), G31 |
| 5 | spawn from an off definition refused `agentdef.off`; Member cannot switch on, Owner can; an arriving copy leaves it off | NOT PASSED (part proved) | the spawn: G31; the arriving copy: not provable without a row written by hand. Proved: `a_member_cannot_switch_a_definition_on_and_an_owner_can` |
| 6 | a second reader with no Grant at the place gets nothing from get, list, made_from | PASSED | `a_second_reader_with_no_grant_at_the_definitions_place_gets_nothing_from_get_list_or_made_from` |
| 7 | erasing a version erases its document; agents made from it keep their rows; removing a resident erases its `made` row | NOT PASSED (first half proved) | the second half: ADEF-NEW-2. Proved: `erasing_a_version_erases_its_instructions_document_with_the_pack_switched_off` |
| 8 | an admit over the caller's reach is cut or asked once; the last Owner stays | NOT PASSED | ADEF-NEW-2 |
| 9 | no verb leaves the Store, no money, no secret, no Grant asked for itself | PASSED (with a note) | `the_declaration_has_no_verb_that_leaves_the_store_no_money_no_secret_and_asks_no_grant_but_its_fillers_entry`: the one power asked is the filler entry's, which the guide (part 3, THE FILLER) requires; a line for the lead |

The four every pack owes: installed and used with no step by hand
(`installed_and_used_with_no_step_by_hand_a_saved_definition_reads_back_whole`); close, reopen and tick
(`close_reopen_and_tick_give_the_same_definition_once`); a second reader (sentence 6); an erase with the body switched
off, proved by a scan of every stored row for the instructions, the name and the persona hole's name, after asserting
where the instructions sat before (sentence 7's test).

## The old code, piece by piece
| piece (brief, section 3) | mark | old lines | new | state |
|---|---|---|---|---|
| save, fork, what a save may change (`agent_def/doors.rs`, `widening.rs`) | PORT | 1,579 | `body/write.rs`, `rules.rs` | DONE for save and fork; the check of the author's slice moves to the give (not built, ADEF-NEW-2) |
| three powers (`powers.rs`) | PORT | 432 | the declaration's powers and presets | DONE; powers are verb names (`agentdef.set_on` is the brief's enable, `agentdef.get` its read): the core resolves a power only to a verb |
| the models a definition may use (`models.rs`) | PORT | 313 | `rules.rs::models_within`, `compare` | DONE: checked at a save; a list that leaves the one before (FIX 4472, 9558) switches the definition off until `set_on` (#8850) |
| whether its writes land or wait (`plan_mode.rs`) | PORT | 292 | `Bound::propose_only` | PART: carried as the bound's line; applied by the Gate through a Grant or a run's narrowing (G31, ADEF-NEW-2) |
| the portable form (`portable.rs`, `portable_knowledge.rs`, `agent_facets.rs`) | PORT | 557 | `take_fetched` | PART: fetched bytes land as a definition that is off; they are read as this pack's own `Definition` form, NOT yet the old canonical facets |
| the declaration and the fields (`store/agent_definition.rs`, `types.rs`, `tables.rs`, `mod.rs`) | REWRITE | 615 | `lib.rs`, `forms.rs`, `declaration.rs` | DONE |
| admit a resident (`setup_plan.rs`) | REWRITE | 324 | `agentdef.admit` refuses `agentdef.not_built` | NOT STARTED: ADEF-NEW-2 |
| who was made from what, a fork's origin (`made_by.rs`, `creating_*.rs`, `portable_binding.rs`, `portable_source.rs`) | REWRITE | 1,274 | `MadeSeen`, `made_from`, `forked_from` | PART: the fork's origin and the read are built; no verb writes a `made` row yet (admit: ADEF-NEW-2; spawn: agent-dispatch's, a line for the lead) |
| off, a tightening and the living (`tree_pause.rs`) | REWRITE | 686 | `set_off`, `Saved::still_to_narrow` | PART: the answer names those made from it as still to narrow; the narrowing itself is ADEF-NEW-1 and G31 |
| shipped definitions as files (`manifest.rs`) | REWRITE | 385 | none | NOT STARTED: G14 |
| a fetched definition taken in (`agent_admission.rs`, `import_notice.rs`) | REWRITE | 393 | `take_fetched` | PART: lands off; the notice of a place that does not cover the install's machine is not built; built against the brief of `hubs` (NAMES[hubs]) |

## Rules kept, and rules changed by a ruling
- The byte bounds of the old agent record (`crates/oneiron-store/src/agent_record.rs`: 256, 4,096, 128, 16,384, 256,
  256 and 64 entries) are NORMAL keys at the vault and a project. The old record ASKED past a bound and kept any
  length; the lead's ruling refuses, naming the key (`agentdef.over_bound`).
- A save names the newest version it read (`after`); a save after another save is refused `agentdef.not_the_newest`.
- A fork starts as its origin stands (off if the origin is off); a fetched definition lands off.
- Retire is Memory's archive of every version; a retired definition is not saved again and not switched on.

## The refusals of the old `agent_def/doors.rs`, one by one
- "agents.put creates a new definition; use the update door for an existing row", "agent definition id is already
  occupied": KEPT. A new definition's id is made from the act; the state row is put expecting it absent.
- "agent definition revision changed" (a concurrent write): KEPT as `after` (`agentdef.not_the_newest`) and the batch's
  expectation of the state row's version.
- "author cannot replace its own definition through agents.put": KEPT BY THE DESIGN, no code. Under ADEF-Q1 A a save
  gives nobody anything; an agent that saves the definition it was made from changes no Grant of its own. Its powers
  are the Gate's to judge. A second reader should check this reading against the old intent.
- "agent authoring requires a leased attempt", "authoring lease is no longer held by this worker": DROPPED (the brief:
  the author's lease is one place, a1 and a20, the core's).
- "setup requires the author's live credential", "author definition is not active and approved": the Gate's judgement
  of the caller's Grant; under A an off definition's residents are narrowed (ADEF-NEW-1, not built).
- "only the vault owner brings back a proposed change it answered", the charter revision: DROPPED with
  `proposed_change.rs` and the acting revisions of another pack.
- A version's fields are read only when the view gives the version itself (its place and its level), because the form
  row has no reader rule of its own (ADEF-NEW-4).

## What stays after an erase, and why
- An erase of a version takes its entity, its document, its index entries, its lineage and its `agentdef.form` row, and
  every later version that names it as a source.
- The `agentdef.state` row of the definition stays: it holds ids, numbers and states only (no word). A read of the
  definition after its versions are erased answers `agentdef.no_such_definition`.
- `agentdef.made` rows stay (agents keep their rows, the brief's sentence 7); they hold ids and a moment only.
- The instructions are kept a second time in the form row (ADEF-NEW-3: a pack cannot read an entity's document). The
  row is erased with its version. It goes when `MemoryCalls::read_document` exists.

## What is NOT done
- The admit (ADEF-NEW-2), the narrowing of the living at `set_off` and a tightening save (ADEF-NEW-1, G31), the spawn's
  narrowing (G31), shipped definitions as files (G14), dial values at the new person (G140, G80).
- No count of definitions or of versions is carried (the design's choice 4; the lead's ruling).
- Two machines that each save the same definition before an exchange make two versions of one number with one entity
  key (the origin `<definition>/v<n>`); the version number is a count. To be settled with the second machine's tests.
- The chief's rule 5 asks a ceiling in code no NORMAL Setting lifts; the bounds are NORMAL Settings by the lead's ruling.
- `agentdef.made` is written by no verb yet: a spawn is `agent-dispatch`'s act.

## Names other packs lean on
`agentdef.get` answers `DefinitionSeen` (in `src/forms.rs`, field order fixed); the ids: a definition's is
`Id::of(Purpose "agentdef.definition", &[the first act's stored id])`, a version's is Memory's entity id of the kind
`agentdef.definition` with the origin `<definition id, hex>/v<number>`. Powers: `agentdef.save`, `agentdef.set_on`,
`agentdef.admit`, `agentdef.get`. It fills `hubs.taker` (operation `hubs.taker.take`) with `agentdef.take_fetched`.
