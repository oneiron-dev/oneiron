# pack-lens-adoption: notes after the second mend run

- Lines of Rust: 1,060 of code (`src/`, tests apart; 969 before this run), 116 of unit tests, 1,084 of gate tests
  (with the test pack in the place of `lens`, 289, and the test generator, 107). The old code it stands for: 1,238
  lines (table below).
- Seconds on the builders' machine (shared, 4 jobs): the check after a one-line edit 0.43 s; `tools/test_change.py`:
  build 0.3 s warm, run about 5 s, 28 tests.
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
| 1. select draws, clear draws the shipped file, a Member without select is refused | PASSED against a test pack in the place of lens, WITH THE DEFAULT KEYS: a regenerated version selected by another person who holds the select (the source, the version and the tree drawn, before and after a reopen; the member is refused `grant.missing_power`) | `after_select_render_draws_the_selected_version_after_clear_the_shipped_file_and_a_member_without_select_is_refused` |
| 2. layout only / reads more or other rows with the difference / unknown atom rolls back, nothing kept | PASSED against a test pack in the place of lens, with the default keys (the stored versions, proposer rows, slot rows and open offers are the same around each roll back) | `a_regeneration_offers_layout_only_and_reads_changed_with_the_difference_and_an_unknown_atom_rolls_back_with_nothing_kept` |
| 3. after an upgrade the slots read stale | NOT PASSED, LADOPT-N1 | none: no hook, work or stale row is declared until the core can tell an install |
| 4. no payer's line refused; a cap under the quote refused and the generator not called; a replay pays once | PASSED | `a_regeneration_that_names_no_payers_line_is_refused`, `on_a_line_whose_cap_is_under_the_quoted_maximum_a_regeneration_is_refused_and_the_generator_is_not_called`, `a_replay_of_a_regeneration_pays_once` |
| 5. a reader with no Grant at the slot's place gets no selection and no offer | PASSED (a member of another place, and a person with no Grant at the slot's own place) | `a_reader_with_no_grant_at_the_slots_place_gets_no_selection_and_no_offer` |
| 6. removing the pack's install removes its slot rows and its intents | NOT PASSED, LADOPT-N2 | none |
| 7. the proposer refused by default; layout only not live until someone else selects it; the adopt key on leaves a row in the list of changes, and the next layout-only version goes live | PASSED against a test pack in the place of lens, the last part too: with the key on `lensadopt.regenerate_and_adopt` makes the next layout-only version and it is live in that ONE act (the offer and the selection are one batch); a member, who holds `lensadopt.regen` only, is refused it `grant.missing_power`; a version that reads more, and any version with the key off, is offered and not selected | `with_the_defaults_the_proposer_is_refused_at_select_and_a_layout_only_version_is_not_live_until_someone_else_selects_it_or_adopt_layout_only_is_on` |
| 8. two selections written apart both stay, the newest by the core's stamp is live | PASSED against a test pack in the place of lens, on BOTH machines: the second machine holds a full copy (`give_a_full_copy`, its Grant reaches the vault); after the exchange both machines hold the same two rows with the same stamps and read the same live version, the one with the newest stamp | `two_selections_written_apart_on_two_machines_both_stand_on_both_and_the_newest_by_the_cores_stamp_is_live_on_both` |

The four every pack owes: installed and used with no step by hand (every gate test); close, reopen and tick with the
same result (sentence 1's test); a reader who must not see does not see (sentence 5's test); an erase reaches
everything: `an_erase_of_an_intent_after_a_regeneration_leaves_no_word_of_it_in_any_stored_row_with_the_pack_switched_off`
(it regenerates first, from the words it then erases, so a kept version stands; it switches the pack off with the
core's verb, erases, then scans every stored row); and while a fill is HELD:
`an_erase_of_the_intent_while_a_members_regeneration_is_held_takes_the_words_and_the_owners_yes_then_pays_nothing`
(the generator's request is bound to the intent's row; without the binding the Gate's held row keeps the words and
the test is red) with its twin for a changed intent. Four mends were taken out and put back, and each turned its test
red: the origin without the place, the prompt copied into the file, the guard without the unknown proposer,
"unchanged" by the fingerprints alone.

## The rules a second reading asked for (`tests/gate/rules.rs`, `src/tests.rs`)
- Who proposed a version: the writer `lens` exports for it (`Exported::proposer`, the writer the Gate proved for the
  act that proposed) and one row of `lensadopt.proposer` for each version a regeneration proposed. Every select
  reads both. With `lensadopt.select_own_proposal` off a version is refused for its proposer only; one with no
  proposer at all is refused for everyone (fail closed).
  `a_version_proposed_directly_is_refused_only_for_its_proposer_one_with_no_proposer_for_everyone_and_one_selected_before_is_still_its_proposers`.
- A clear's undo: the one who cleared puts back exactly the version their clear took away, while that clear is the
  slot's newest selection or clear, whoever proposed the version (it had passed the guard when it went live). Any
  other select is judged as before:
  `the_one_who_cleared_puts_back_the_version_the_clear_took_away_and_is_refused_another_version_of_their_own`.
- lens' fingerprint holds the actions. The comparison reads the actions of the two files: the same reads behind
  other actions is `Comparison::ActionsChanged` (the receipt ends in `lensadopt.actions_changed`), never layout
  only and never a roll back; it is selected by someone else than its proposer, as a version whose reads changed.
  One fingerprint over two sets of actions is no comparison (`BehaviorDiff`).
  `a_version_with_the_same_reads_and_another_action_is_offered_as_actions_changed_and_is_selected_by_someone_else`.
- The prompt lives in the intent's entity only: the proposed file's `intent` is empty and `lens.export` is asked
  without it. The intent's origin names the slot and the place: `the_same_view_at_two_places_keeps_two_intents`.
- An empty or whitespace intent is refused (`lensadopt.intent_empty`), and one over `lensadopt.intent_text_max`:
  `an_intent_that_is_empty_or_whitespace_or_over_the_bound_is_refused`.
- `lensadopt.regen` selects nothing and the pack asks no power to select. CHOICE[adopt-key]: with
  `lensadopt.adopt_layout_only` on, the proposer's own layout-only version passes at their next
  `lensadopt.select`, when its offer was made against the version that selection replaces; and
  `lensadopt.regenerate_and_adopt` (a power of its own, in the admin's preset) writes the offer and the selection
  of a layout-only version in its one batch. No nested call, no power the pack asks for itself.
- The generator is targeted at the kit AND the apps contract of the last good version as lens checks it now, and a
  candidate of another pair rolls back at `Validate` (a property in `src/tests.rs`, and the case "another apps
  contract" of sentence 2's test). With no live version the target is the pair the slot's newest offered version
  was generated for (as lens checks it now). A slot with NO version at all targets no pair: lens publishes its
  pair only inside `Checked` of a file (PART):
  `with_no_live_version_a_regeneration_is_held_to_the_pair_the_offered_version_was_generated_for`.
- What the generator may name is `RegenArgs::read_verbs`, the caller's list (a ceiling of 1,024 in code); it goes to
  the filler, and a generated file that names another verb rolls back (the case "a verb it may not name").
- "Unchanged" is the whole file again; the same reads and layout with other words is a new version, offered:
  `a_generated_file_with_the_same_reads_and_layout_and_other_words_is_offered_and_the_same_file_is_unchanged`.
- An offer answers the layout flag its regeneration stored; the reads are compared again for the caller, and a base
  the caller is not shown, or that cannot be compared, gives no base id and no comparison. NO TEST of that last
  branch: the stand-in cannot withdraw a version.
- `lensadopt.select` and `lensadopt.intent.save` name no undo (a first one has nothing before it); a clear is undone
  by a select; a regeneration by `lens.withdraw` of its version (a withdrawn version is no longer offered). That
  undo is an admin's: the presets of Member and Delegate lack `lens.withdraw`, lens refuses it once the version is
  live, and the offer and proposer rows of this pack stay. `lensadopt.regenerate_and_adopt` names no undo.
- `lens.propose` commits by itself before the outer act's batch: a regeneration that fails after it leaves a
  version in lens with no offer row; its proposer is the one lens exports, so the guard still holds.
- The generator is named for each slot by a verb of its own, `lensadopt.generator.set` (in the admin's preset; a
  row of its own in the slot's table; none: no version is made). `lensadopt.intent.save` takes the slot and the
  text and never changes it. The answer of a regeneration and every offer name the filler that was paid:
  `each_slot_regenerates_with_the_generator_that_generator_set_names_for_it_a_text_edit_never_changes_it_and_a_member_does_not_name_it`.
- A done write's receipt ends in `lensadopt.selected`, `cleared`, `offered`, `reads_more`, `actions_changed` or
  `rolled_back`.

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
them (proved after a regeneration from those words, with the pack switched off, and while the generator's fill is
held: the request is bound to the intent's row). What stays: the slot's row that named the entity (its id, no word). It cannot be written from the entity in the act that makes the
entity (`memory.source_not_shown`), so the erase does not take it (LADOPT-N4). The other rows hold ids, names, counts
and one flag. A write answers ids, counts and states.

## NOT done
- Sentence 3 (LADOPT-N1), sentence 6 (LADOPT-N2), the check of the installed pack's content at select (LADOPT-N3),
  the slot's row erased with its intent (LADOPT-N4; the derived-kind seam of the guide was not tried).
- Waiting for names of `lens`: its current kit and apps contract outside `Checked` (a slot's very first version).
- `lensadopt.offers` exports and checks each distinct base once for a call; an offer still closes only by its
  selection (no decline).
- No test of an offer whose base is not shown. A replay of a regeneration across a reopen with a count at a model
  service waits for a real filler. The fold reads every row of a slot for `lensadopt.live` too (one pass, a set).
- The second NEW need of the brief (a filler that is a service on this machine) waits, as the brief says.

## Names others lean on
The job folder's `NAMES.md`. Changed in this run: `IntentArgs` is `{ slot, text }` again; new verbs
`lensadopt.generator.set` (`GeneratorArgs`) and `lensadopt.regenerate_and_adopt`; `Comparison` gained
`ActionsChanged`; `Regenerated` names the `generator` in every outcome, `Offered` counts the actions, and `Adopted`
is back for the one verb that adopts; `Offer` gained `generator`; `ActionDecl` is ordered; lens' `Exported` is read
with its last field `proposer`; new receipt word `lensadopt.actions_changed`. Stored: `Offered` rows name the
generator, a `Generator` row names a slot's filler (the pack has not landed: no stored row of the earlier form
exists). The forms of `lens` follow its names as of its commit 0074b1b4, and `Exported::proposer`.
