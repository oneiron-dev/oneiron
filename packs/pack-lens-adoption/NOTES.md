# pack-lens-adoption: notes after the fifth mend run

- Lines of Rust: 1,111 of code (`src/`, tests apart; 1,102 before the fifth run), 130 of unit tests, 1,097 of gate
  tests (the try of the catalogue hearing 124, the test generator 110, the trees of the real `lens` and the check of its forms 91). The old code it stands for: 1,238 lines (table below).
- Seconds on the builders' machine (shared, 4 jobs): the check after a one-line edit 3.6 s (fourth run, a second
  builders' machine), `cargo test -p pack-lens-adoption` about 3.3 s of run once built, 31 tests (9 unit, 22
  through the base host; fifth run: 1.8 s for the 22 on a builders' machine).
- Files of the core opened: none changed; one crate named, `core-pack-api`. `pack-lens` (landed) is a
  dev-dependency only.

## What it is
For each slot (one view of one pack at one place) it keeps which version of a lens is live, and it makes a new version
when asked: the generator (a port of this pack, `lensadopt.generator`) writes a tree from the slot's intent, `lens.check`
checks it, it is compared with the live version, `lens.propose` keeps it, and it is offered with a true label of what it
reads. By default a person selects it. It fills `lens.live` of `lens` (the one filler).

## The gate (the brief's section 6)
Every sentence below is proved against the REAL pack `lens`, installed in the tests' vault beside this pack (the
stand-in is gone). The Owner names this pack in lens' own Setting `lens.live.filler`, so lens asks this pack's port
filler which version is live. With no selection the real lens draws its DEFAULT view (the slot's pack ships no
file); the default view lists what the vault holds, so it is compared by its source. The forms of lens this pack
calls with are written once, in `forms-lens`; one test reads the last fields of real answers (`Exported`'s `proposer`,
`Checked`'s `current_kit_version` and `current_apps_contract_version`):
`lens_checks_proposes_and_exports_a_file_of_this_pack_and_names_the_installed_pair_and_the_proposer`.

| Sentence | Result | Test |
| --- | --- | --- |
| 1. select draws, clear draws the shipped file, a Member without select is refused | PASSED against the real lens, WITH THE DEFAULT KEYS: a regenerated version selected by another person who holds the select is drawn by lens (`RenderSource::Live`, that version, the same drawing as the version named; before and after a reopen); the member is refused `grant.missing_power`; on the slot (lens, about), for which the real lens ships a file, after a clear lens draws `RenderSource::Shipped` with the same tree it drew before any selection (fourth run); a slot whose pack ships no file draws the default view | `after_select_render_draws_the_selected_version_after_clear_the_shipped_file_or_the_default_view_and_a_member_without_select_is_refused` |
| 2. layout only / reads more or other rows with the difference / unknown atom rolls back, nothing kept | PASSED against the real lens, with the default keys (the stored versions, proposer rows, slot rows and open offers are the same around each roll back; the real lens refuses the unknown atom; a candidate of a newer apps contract or of an older kit than the installed lens's rolls back) | `a_regeneration_offers_layout_only_and_reads_changed_with_the_difference_and_an_unknown_atom_rolls_back_with_nothing_kept` |
| 3. after an upgrade the slots read stale | NOT PASSED, LADOPT-N1 (the guide's door was tried in the fifth run: the core's catalogue kind in `hears` installs, the real lens is upgraded by `pack.upgrade` and its catalogue row changes, and the entry that hears is told NOTHING: the Gate tells only a row the pack's own act's view gives, and the catalogue is a plain table with no reader rule) | `ladopt_n1_stands_an_entry_that_hears_the_cores_catalogue_kind_is_not_told_of_an_upgrade_of_lens` (it pins today's answer and turns red the day the core tells it) |
| 4. no payer's line refused; a cap under the quote refused and the generator not called; a replay pays once | PASSED against the real lens | `a_regeneration_that_names_no_payers_line_is_refused`, `on_a_line_whose_cap_is_under_the_quoted_maximum_a_regeneration_is_refused_and_the_generator_is_not_called`, `a_replay_of_a_regeneration_pays_once` |
| 5. a reader with no Grant at the slot's place gets no selection and no offer | PASSED against the real lens (a member of another place, and a person with no Grant at the slot's own place) | `a_reader_with_no_grant_at_the_slots_place_gets_no_selection_and_no_offer` |
| 6. removing the pack's install removes its slot rows and its intents | NOT PASSED, LADOPT-N2 | none |
| 7. the proposer refused by default; layout only not live until someone else selects it; the adopt key on leaves a row in the list of changes, and the next layout-only version goes live | PASSED against the real lens, the last part too: with the key on `lensadopt.regenerate_and_adopt` makes the next layout-only version and it is live in that ONE act (the offer and the selection are one batch); a member, who holds `lensadopt.regen` only, is refused it `grant.missing_power`; a version that reads more, and any version with the key off, is offered and not selected | `with_the_defaults_the_proposer_is_refused_at_select_and_a_layout_only_version_is_not_live_until_someone_else_selects_it_or_adopt_layout_only_is_on` |
| 8. two selections written apart both stay, the newest by the core's stamp is live | PASSED against the real lens, on BOTH machines (under a Grant of `Reach::Vault` given to the second machine and the Owner's row `never_ask_for_reversible_work` for the vault): the second machine holds a full copy (`give_a_full_copy`, its Grant reaches the vault); after the exchange both machines hold the same two rows with the same stamps and read the same live version, the one with the newest stamp | `two_selections_written_apart_on_two_machines_both_stand_on_both_and_the_newest_by_the_cores_stamp_is_live_on_both` |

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
  proposer at all is refused for everyone (fail closed, in src; the real lens always names a proposer, so no vault
  reaches that branch and it has no test now). Proved with the real `Exported.proposer` and the default keys, for a
  version the Owner proposed directly (no row of this pack names its proposer):
  `a_version_proposed_directly_is_refused_only_for_its_proposer_and_one_selected_before_is_still_its_proposers`.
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
- An empty or whitespace intent is refused (`lensadopt.intent_empty`), and one over `lensadopt.intent_text_max`,
  where that is set (it is not by default):
  `an_intent_that_is_empty_or_whitespace_or_over_the_bound_is_refused`.
- `lensadopt.regen` selects nothing and the pack asks no power to select. CHOICE[adopt-key], on by default: with
  `lensadopt.adopt_layout_only` on, the proposer's own version passes at their next `lensadopt.select` when it is
  layout-only against the version live AT THAT SELECT, compared again there (ADOPT-TWO-WAYS, the lead's ruling of
  the fourth run: no flag stored at the proposal is trusted; the guide's mistake 9):
  `with_adopt_layout_only_on_the_proposers_select_is_judged_against_the_version_live_at_that_select`; and
  `lensadopt.regenerate_and_adopt` (a power of its own, in the admin's preset) writes the offer and the selection
  of a layout-only version in its one batch. No nested call, no power the pack asks for itself.
- THE PAIR (mended in the third run): a regeneration targets the kit AND the apps contract of the INSTALLED lens,
  which `lens.check` answers in the two last fields of `Checked` (read from the check of the live version, else from
  the check of a small fixed tree, `PAIR_PROBE_TREE`: a read, nothing paid; fourth run: the generator is never sent
  (0, 0), and a refused check ends the act before the generator is called, the old `genui_regen.rs:187-197`). The candidate is held to the installed
  pair by its OWN check, whatever the request named: another pair rolls back at `Validate`, nothing kept. A last good
  version of an OLDER pair is compared with the candidate by its reads and its actions, so after an upgrade of the
  kit or the apps contract a regeneration moves the slot to the new pair (the old `regenerate_lens` targets
  `LensVersionStamp::current()`; its `LensBehaviorDiff::between` refused two different fixture sets, not two pairs).
  Through the base host: `a_regeneration_holds_its_candidate_to_the_installed_lens_pair_and_rolls_back_any_other_with_nothing_kept`.
  A live version of an older pair cannot be made through the real lens (it proposes at its own pair only), so that
  case is a property in `src/tests.rs`: `a_last_good_version_of_an_older_pair_is_compared_by_its_reads_and_actions`
  and `a_candidate_of_another_kit_or_contract_than_the_installed_lens_rolls_back_at_validate` (both turned round
  from the earlier rule, and red on the code before the mend).
- What the generator may name is `RegenArgs::read_verbs`, the caller's list (a ceiling of 1,024 in code); it goes to
  the filler, and a generated file that names another verb rolls back (the case "a verb it may not name").
- "Unchanged" is the whole file again; the same reads and layout with other words is a new version, offered:
  `a_generated_file_with_the_same_reads_and_layout_and_other_words_is_offered_and_the_same_file_is_unchanged`.
- An offer answers the layout flag its regeneration stored; the reads are compared again for the caller, and a base
  the caller is not shown, or that cannot be compared, gives no base id and no comparison. NO TEST of that last
  branch (not built in this run).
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
- A set of the generator that holds, and a save of the intent into the entity the slot already names, write no row
  of the slot (sentence 2's test counts the slot's rows around each try).

## The old code
| Piece | Mark | Old file (lines) | New |
| --- | --- | --- | --- |
| The slot: select and clear | PORT | `crates/oneiron/src/lens/activation.rs` (525) | `src/body.rs` select, clear, fold of the slot rows |
| The intent | PORT | `crates/oneiron/src/lens/intent.rs` (141) | `src/body.rs` intent_save (an entity with a text document; the bound is the key `lensadopt.intent_text_max`, not set by default) |
| The regeneration and its outcome | REWRITE | `crates/oneiron/src/lens/regen.rs` (255) | `src/body.rs` regen |
| The decision over two fingerprints | PORT | `crates/oneiron-lens-wire/src/lens/generated_ui/genui_regen.rs` (240) | `src/compare.rs` (39) |
| The declaration, the slot as rows | REWRITE | `crates/oneiron/src/lens/tables.rs` (19), `genui_envelope.rs` lines 31 to 88 (58) | `src/declaration.rs`, `src/lib.rs` |

Rules of `genui_regen.rs` kept, each a property in `src/tests.rs`: a candidate of another kit or another apps contract
than the installed lens's (the old `LensVersionStamp::current()`) rolls back at `Validate` before any comparison; two
versions of two pairs are compared by their reads and actions; the decision is binary: the same bound reads are layout only, changed reads need a person;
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
- `lensadopt.select_own_proposal` is ON by default since the design ruling of 23 Dec 2026: a proposer who holds
  `lensadopt.select` selects their own version. Where these notes say that the proposer is refused "by default" or
  "with the default keys", read: with that key switched off. Proved by the three tests on it in `tests/gate/rules.rs`.
- CHOICE[stale-only]: not built (LADOPT-N1). No hook, no work and no stale field is declared until the core can tell
  an install. The hearing of the core's catalogue kind is declared only in the test that tries it, not in the pack.
- BOUND: `lensadopt.regen` finds the slot's intent by one scan of every intent link in the vault (the link's key starts
  with the intent's id, the core's rule of kind and origin, which `core-pack-api` does not give); `lensadopt.intent_save`
  reads its link by its exact key. With `lensadopt.adopt_layout_only` off, a proposer's select reads the key first and
  exports and checks no live version (fifth run).
- G83: the proposer of a version is the person whose act proposed it (the proposer row), compared with the caller.
- The regeneration's money: `Quote::Input` in the unit `lensadopt.unit.model_credit` (the frame's amount is the
  maximum), `PayerLine::Input`. The Gate holds it before the body runs; the body does nothing with money.

## What stays after an erase
The intent's words are the document of a Memory entity (`lensadopt.intent`) and stand nowhere else: an erase takes
them (proved after a regeneration from those words, with the pack switched off, and while the generator's fill is
held: the request is bound to the intent's row). The slot's link to its intent is a row of the pack's own table
`lensadopt.intent_link`, keyed `<intent's stored id>/<slot id>`, listed in the intent kind's `erased_with` and
written in the batch that puts the intent (the guide's part 3, "rows that go with an erase"): the erase takes it
(fourth run; the test asserts the link is there before the erase and that no row of the pack names the intent after
it, with the pack switched off). LADOPT-N4 is withdrawn. The other rows hold ids, names, counts and one flag. A
write answers ids, counts and states.

## NOT done
- Sentence 3 (LADOPT-N1), sentence 6 (LADOPT-N2), the check of the installed pack's content at select (LADOPT-N3).
- `lensadopt.offers` exports and checks each distinct base once for a call; an offer still closes only by its
  selection (no decline). No test of an offer whose base is not shown.
- The second NEW need of the brief (a filler that is a service on this machine) waits, as the brief says.

## Names others lean on
The job folder's `NAMES.md` of the fourth mend run. It added the table `lensadopt.intent_link` (read by this pack
alone; no other pack leans on it), dropped the slot row's `Made` entry, and `GenerateRequest`'s pair is now always
the installed lens's (never (0, 0)). The forms of
lens it calls with are those of `forms-lens`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A regeneration is rolled back when the generator names a read verb the caller did not allow. Guard: `tests/gate/main.rs::rules::a_regeneration_naming_a_read_verb_the_caller_did_not_allow_is_rolled_back_with_nothing_kept`. Break: in `src/body.rs`, `regen`, `if generated.reads.iter().any(|read| !a.read_verbs.contains(&read.verb)) {` becomes `if generated.reads.iter().any(|read| !a.read_verbs.contains(&read.verb)) && false {`.
