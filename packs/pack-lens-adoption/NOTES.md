# pack-lens-adoption: notes after the mend run

- Lines of Rust: 969 of code (`src/`, tests apart), 99 of unit tests, 885 of gate tests (with the test pack in the
  place of `lens`, 281, and the test generator, 96). The old code it stands for: 1,238 lines (table below).
- Seconds on the builders' machine (shared, 4 jobs): the check after a one-line edit 0.47 s; `tools/test_change.py`:
  build 2.4 s, run 4.6 s, 21 tests.
- Files of the core opened: none changed; one crate named, `core-pack-api`.

## What it is
For each slot (one view of one pack at one place) it keeps which version of a lens is live, and it makes a new version
when asked: the generator (a port of this pack, `lensadopt.generator`) writes a tree from the slot's intent, `lens.check`
checks it, it is compared with the live version, `lens.propose` keeps it, and it is offered with a true label of what it
reads. By default a person selects it. It fills `lens.live` of `lens` (the one filler).

## The gate (the brief's section 6)
`lens` has not landed: a test pack in its place (`tests/gate/lens_stand_in.rs`) answers as lens' published names say.
A version is an entity of Memory's of the kind `lens.lens` whose text document is the JSON of a `LensFile`;
`lens.export` takes `ExportArgs { version, with_intent }`; `lens.render` takes `RenderArgs` and answers `Rendered`
(source, version, fingerprint, render, reads, withheld, refs, lowered); `lens.live` is asked in `LiveRequest`. A tree
is JSON text modelled on the old wire's `GeneratedLens` (`kit_version`, `apps_contract_version`, `root`; a node's
`atom` names its `kind`, of the old kit's kinds): the stand-in reads the kinds, the handles and the two versions and
validates nothing else of the wire. It holds one shipped file, for the slot the tests use. No read verb of a file is
called (none is installed in the tests' vault).

| Sentence | Result | Test |
| --- | --- | --- |
| 1. select draws, clear draws the shipped file, a Member without select is refused | PASSED against a test pack in the place of lens (the source, the version and the tree drawn, before and after a reopen; the member is refused `grant.missing_power`) | `after_select_render_draws_the_selected_version_after_clear_the_shipped_file_and_a_member_without_select_is_refused` |
| 2. layout only / reads more or other rows with the difference / unknown atom rolls back, nothing kept | PASSED against a test pack in the place of lens (the stored versions, proposer rows, slot rows and open offers are the same around each roll back) | `a_regeneration_offers_layout_only_and_reads_changed_with_the_difference_and_an_unknown_atom_rolls_back_with_nothing_kept` |
| 3. after an upgrade the slots read stale | NOT PASSED, LADOPT-N1 | none: no hook, work or stale row is declared until the core can tell an install |
| 4. no payer's line refused; a cap under the quote refused and the generator not called; a replay pays once | PASSED | `a_regeneration_that_names_no_payers_line_is_refused`, `on_a_line_whose_cap_is_under_the_quoted_maximum_a_regeneration_is_refused_and_the_generator_is_not_called`, `a_replay_of_a_regeneration_pays_once` |
| 5. a reader with no Grant at the slot's place gets no selection and no offer | PASSED (a member of another place, and a person with no Grant at the slot's own place) | `a_reader_with_no_grant_at_the_slots_place_gets_no_selection_and_no_offer` |
| 6. removing the pack's install removes its slot rows and its intents | NOT PASSED, LADOPT-N2 | none |
| 7. the proposer refused by default; layout only not live until someone else selects it; the adopt key on leaves a row in the list of changes, and the next layout-only version goes live | PASSED against a test pack in the place of lens, EXCEPT the last part: with the key on the proposer's own layout-only version goes live at their NEXT call of `lensadopt.select`: two calls, NOT PASSED as one act (LADOPT-N5) | `with_the_defaults_the_proposer_is_refused_at_select_and_a_layout_only_version_is_not_live_until_someone_else_selects_it_or_adopt_layout_only_is_on` |
| 8. two selections written apart both stay, the newest by the core's stamp is live | NOT PASSED (the finding stands on the merged core: after exchanges in both directions the second machine reads the same live version but holds 1 of the 2 rows of this plain table); the half on the first machine is proved | `two_selections_written_apart_on_two_machines_both_stand_on_the_first_and_the_newest_by_the_cores_stamp_is_live_there` |

The four every pack owes: installed and used with no step by hand (every gate test); close, reopen and tick with the
same result (sentence 1's test); a reader who must not see does not see (sentence 5's test); an erase reaches
everything: `an_erase_of_an_intent_after_a_regeneration_leaves_no_word_of_it_in_any_stored_row_with_the_pack_switched_off`
(it regenerates first, from the words it then erases, so a kept version stands; it switches the pack off with the
core's verb, erases, then scans every stored row). Four mends were taken out and put back, and each turned its test
red: the origin without the place, the prompt copied into the file, the guard without the unknown proposer,
"unchanged" by the fingerprints alone.

## The rules a second reading asked for (`tests/gate/rules.rs`, `src/tests.rs`)
- Who proposed a version lasts: one row of `lensadopt.proposer` for each version and proposer (the proposer's id and
  nothing else), written when a regeneration proposes. Every select reads it. `lens` publishes no proposer of a
  version, so one proposed directly through `lens.propose` has no such row and, with
  `lensadopt.select_own_proposal` off, NOBODY selects it (fail closed) until lens' names give its proposer.
  `a_version_proposed_directly_or_selected_before_is_still_its_proposers_to_be_refused`.
- The prompt lives in the intent's entity only: the proposed file's `intent` is empty and `lens.export` is asked
  without it. The intent's origin names the slot and the place: `the_same_view_at_two_places_keeps_two_intents`.
- An empty or whitespace intent is refused (`lensadopt.intent_empty`), and one over `lensadopt.intent_text_max`:
  `an_intent_that_is_empty_or_whitespace_or_over_the_bound_is_refused`.
- A regeneration selects nothing and the pack asks no power to select. CHOICE[adopt-key]: with
  `lensadopt.adopt_layout_only` on, the proposer's own layout-only version passes at their next
  `lensadopt.select`, when its offer was made against the version that selection replaces.
- The generator is targeted at the kit AND the apps contract of the last good version as lens checks it now, and a
  candidate of another pair rolls back at `Validate` (a property in `src/tests.rs`, and the case "another apps
  contract" of sentence 2's test). A FIRST version targets no pair: lens publishes its pair only inside `Checked`.
- What the generator may name is `RegenArgs::read_verbs`, the caller's list (a ceiling of 1,024 in code); it goes to
  the filler, and a generated file that names another verb rolls back (the case "a verb it may not name").
- "Unchanged" is the whole file again; the same reads and layout with other words is a new version, offered:
  `a_generated_file_with_the_same_reads_and_layout_and_other_words_is_offered_and_the_same_file_is_unchanged`.
- An offer answers the layout flag its regeneration stored; the reads are compared again for the caller, and a base
  the caller is not shown, or that cannot be compared, gives no base id and no comparison. NO TEST of that last
  branch: the stand-in cannot withdraw a version.
- `lensadopt.select` and `lensadopt.intent.save` name no undo (a first one has nothing before it); a clear is undone
  by a select; a regeneration by `lens.withdraw` of its version (a withdrawn version is no longer offered).
- The generator is named for each slot, in the slot's own row (`IntentArgs::generator`; none: no version is made):
  `each_slot_regenerates_with_the_generator_its_own_row_names_and_a_slot_that_names_none_makes_no_version`.
- A done write's receipt ends in `lensadopt.selected`, `cleared`, `offered`, `reads_more` or `rolled_back`.

## The old code
| Piece | Mark | Old file (lines) | New |
| --- | --- | --- | --- |
| The slot: select and clear | PORT | `crates/oneiron/src/lens/activation.rs` (525) | `src/body.rs` select, clear, fold of the slot rows |
| The intent | PORT | `crates/oneiron/src/lens/intent.rs` (141) | `src/body.rs` intent_save (an entity with a text document; the bound is the key `lensadopt.intent_text_max`, 16,384) |
| The regeneration and its outcome | REWRITE | `crates/oneiron/src/lens/regen.rs` (255) | `src/body.rs` regen |
| The decision over two fingerprints | PORT | `crates/oneiron-lens-wire/src/lens/generated_ui/genui_regen.rs` (240) | `src/compare.rs` (39) |
| The declaration, the slot as rows | REWRITE | `crates/oneiron/src/lens/tables.rs` (19), `genui_envelope.rs` lines 31 to 88 (58) | `src/declaration.rs`, `src/lib.rs` |

Rules of `genui_regen.rs` kept, each a property in `src/tests.rs`: a candidate of another kit than the request targeted
or another apps contract rolls back at `Validate` before any comparison; two versions that cannot be compared (another kit or contract) roll
back at `BehaviorDiff`; the decision is binary: the same bound reads are layout only, changed reads need a person;
the outcome names the version it was decided against (FIX 9897: an offer row keeps `against`, and a selection names the
version it `replaces`, refused `lensadopt.not_expected` when the live one is another). New rule: one fingerprint over two
other sets of reads is no comparison (`BehaviorDiff`). Rules of `activation.rs` kept: a selection names the exact
version by its id and fingerprint and the version it expects to replace; clearing leaves the version in `lens`; the last
selected version is drawn until another is selected; a clear of a slot with no live version is refused (the old
`deactivate`'s "that slot has no active lens"). The old `intent.rs` refusal of an empty or whitespace prompt is kept. DROPPED, with the need: the old `activate`
refused a lens whose pack is no longer installed Active at the content hash it was proposed against. The read of the
catalogue (`pack.list_catalogue`) answers a form that is not in `core-pack-api`, so a pack cannot read a pack's pin
without copying a type of the core (LADOPT-N3). A caller-chosen view token is held under a ceiling in code (4,096 bytes).

## Choices
- CHOICE[slot-rows]: the slot is rows of `lensadopt.slot` that are not changed (selected, cleared, offered, intent);
  the live version is the newest selection or clear by the core's stamp (moment, then act id). Until G88.
- CHOICE[agent-select]: the old switch `lens.slot.agent_select` is not carried; an agent selects when its Grant names
  `lensadopt.select`.
- CHOICE[adopt-key]: see the rules above. No nested select; no selection under the pack's own Grant.
- CHOICE[stale-only]: not built (LADOPT-N1). No hook, no work and no stale field is declared until the core can tell
  an install.
- G83: the proposer of a version is the person whose act proposed it (the proposer row), compared with the caller.
- The regeneration's money: `Quote::Input` in the unit `lensadopt.unit.model_credit` (the frame's amount is the
  maximum), `PayerLine::Input`. The Gate holds it before the body runs; the body does nothing with money.

## What stays after an erase
The intent's words are the document of a Memory entity (`lensadopt.intent`) and stand nowhere else: an erase takes
them (proved after a regeneration from those words, with the pack switched off). What stays: the slot's row that named the entity
(its id and the generator's pack name, no word). It cannot be written from the entity in the act that makes the
entity (`memory.source_not_shown`), so the erase does not take it (LADOPT-N4). The other rows hold ids, names, counts
and one flag. A write answers ids, counts and states.

## NOT done
- Sentence 3 (LADOPT-N1), sentence 6 (LADOPT-N2), sentence 8 on the second machine (the lead's finding), sentence 7
  as ONE act (LADOPT-N5), the check of the installed pack's content at select (LADOPT-N3), the slot's row erased with
  its intent (LADOPT-N4).
- Waiting for names of `lens`: the proposer of a version, and lens' current kit and apps contract outside `Checked`.
- No test of an offer whose base is not shown. A replay of a regeneration across a reopen with a count at a model
  service waits for a real filler. The fold reads every row of a slot for `lensadopt.live` too (one pass, a set).
- The second NEW need of the brief (a filler that is a service on this machine) waits, as the brief says.

## Names others lean on
The job folder's `NAMES.md`. Changed in this run: `RegenArgs` gained `read_verbs`; `IntentArgs` gained `generator`;
`GenerateRequest` gained `apps_contract_version`; `Regenerated` lost `Adopted`; `Offer` gained `layout_only` and its
`comparison` is an `Option`; `Live` lost `stale`; the key `lensadopt.generator.filler` is gone; new table
`lensadopt.proposer`; new error word `lensadopt.intent_empty`; receipt words. The forms of `lens` follow its names
as of its commit c573689f.
