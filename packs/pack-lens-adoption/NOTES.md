# pack-lens-adoption: notes of the first build

- Lines of Rust: 889 of code (`src/`, tests apart), 85 of unit tests, 565 of gate tests (with the test pack in the place
  of `lens` and the test generator). The old code it stands for: 1,238 lines (table below).
- Seconds on the builders' machine (shared, `tools/crate_seconds.sh`, 4 jobs, median of 3): the check after a one-line
  edit 0.34 s, the workspace's check after it 0.50 s, the tests 2.87 s (build and run); `tools/test_change.py`: build
  0.3 s, run 0.6 s, 16 tests.
- Files of the core opened: none changed; one crate named, `core-pack-api`.

## What it is
For each slot (one view of one pack at one place) it keeps which version of a lens is live, and it makes a new version
when asked: the generator (a port of this pack, `lensadopt.generator`) writes a tree from the slot's intent, `lens.check`
checks it, it is compared with the live version, `lens.propose` keeps it, and it is offered with a true label of what it
reads. By default a person selects it. It fills `lens.live` of `lens` (the one filler).

## The gate (the brief's section 6)
`lens` has not landed: a test pack in its place (`tests/gate/lens_stand_in.rs`) offers `lens.live` and calls this pack's
filler in the published forms (`LiveRequest`, `LiveAnswer`); it answers `lens.check`, `lens.propose`, `lens.export` in
lens' published forms (its tree is a test's: atom names split by spaces). Its `lens.render` answers only where it drew
from and which version (the rest of lens' `Rendered` is lens' own).

| Sentence | Result | Test |
| --- | --- | --- |
| 1. select draws, clear draws the shipped file, a Member without select is refused | PASSED against a test pack in the place of lens | `after_select_render_draws_the_selected_version_after_clear_the_shipped_file_and_a_member_without_select_is_refused` |
| 2. layout only / reads more or other rows with the difference / unknown atom rolls back, nothing kept | PASSED against a test pack in the place of lens | `a_regeneration_offers_layout_only_and_reads_changed_with_the_difference_and_an_unknown_atom_rolls_back_with_nothing_kept` |
| 3. after an upgrade the slots read stale, no model call, no line held; after close, reopen, tick still "live, stale" | NOT PASSED, LADOPT-N1 | none: no hook, work or stale row is declared until the core can tell an install |
| 4. no payer's line refused; a cap under the quote refused and the generator not called; a replay pays once | PASSED | `a_regeneration_that_names_no_payers_line_is_refused`, `on_a_line_whose_cap_is_under_the_quoted_maximum_a_regeneration_is_refused_and_the_generator_is_not_called`, `a_replay_of_a_regeneration_pays_once` |
| 5. a reader with no Grant at the slot's place gets no selection and no offer | PASSED | `a_reader_with_no_grant_at_the_slots_place_gets_no_selection_and_no_offer` |
| 6. removing the pack's install removes its slot rows and its intents | NOT PASSED, LADOPT-N2 | none: written and run; the rows stay after `pack.remove` |
| 7. the proposer refused by default; layout only not live until another selects; adopt key on (a row of Setting's on the switch's receipt), the next goes live | PASSED | `with_the_defaults_the_proposer_is_refused_at_select_and_a_layout_only_version_is_not_live_until_switching_adopt_layout_only_on` |
| 8. two selections written apart both stay, the newest by the core's stamp is live | NOT PASSED (finding for the lead: the first machine's plain-table row does not reach the second at the exchange); the half on the first machine is proved | `two_selections_written_apart_on_two_machines_both_stand_on_the_first_and_the_newest_by_the_cores_stamp_is_live_there` |

The four every pack owes: installed and used with no step by hand (every gate test); close, reopen and tick with the
same result (sentence 1's test); a reader who must not see does not see (sentence 5's test, in the place without the
power and in another place with it); an erase reaches everything: `an_erase_of_an_intent_leaves_no_word_of_it_in_any_stored_row`
(asserts the words are stored first, then scans every stored row). NOT DONE: the erase with the body switched off.

## The old code
| Piece | Mark | Old file (lines) | New |
| --- | --- | --- | --- |
| The slot: select and clear | PORT | `crates/oneiron/src/lens/activation.rs` (525) | `src/body.rs` select, clear, fold of the slot rows |
| The intent | PORT | `crates/oneiron/src/lens/intent.rs` (141) | `src/body.rs` intent_save (an entity with a text document; the bound is the key `lensadopt.intent_text_max`, 16,384) |
| The regeneration and its outcome | REWRITE | `crates/oneiron/src/lens/regen.rs` (255) | `src/body.rs` regen |
| The decision over two fingerprints | PORT | `crates/oneiron-lens-wire/src/lens/generated_ui/genui_regen.rs` (240) | `src/compare.rs` (39) |
| The declaration, the slot as rows | REWRITE | `crates/oneiron/src/lens/tables.rs` (19), `genui_envelope.rs` lines 31 to 88 (58) | `src/declaration.rs`, `src/lib.rs` |

Rules of `genui_regen.rs` kept, each a property in `src/tests.rs`: a candidate of another kit than the request targeted
rolls back at `Validate` before any comparison; two versions that cannot be compared (another kit or contract) roll
back at `BehaviorDiff`; the decision is binary: the same bound reads are layout only, changed reads need a person;
the outcome names the version it was decided against (FIX 9897: an offer row keeps `against`, and a selection names the
version it `replaces`, refused `lensadopt.not_expected` when the live one is another). New rule: one fingerprint over two
other sets of reads is no comparison (`BehaviorDiff`). Rules of `activation.rs` kept: a selection names the exact
version by its id and fingerprint and the version it expects to replace; clearing leaves the version in `lens`; the last
selected version is drawn until another is selected; a clear of a slot with no live version is refused (the old
`deactivate`'s "that slot has no active lens"). DROPPED, with the need: the old `activate` refused a lens whose pack is
no longer installed Active at the content hash it was proposed against; a pack cannot read the catalogue (LADOPT-N1, and
G14 for the lens files of installed packs). A caller-chosen view token is held under a ceiling in code (4,096 bytes).

## Choices
- CHOICE[slot-rows]: the slot is rows of `lensadopt.slot` that are not changed (selected, cleared, offered, intent);
  the live version is the newest selection or clear by the core's stamp (moment, then act id). Until G88.
- CHOICE[agent-select]: the old switch `lens.slot.agent_select` is not carried; an agent selects when its Grant names
  `lensadopt.select`.
- CHOICE[adopt-key]: with `lensadopt.adopt_layout_only` on, the regeneration selects by a nested call of
  `lensadopt.select`, judged under the caller and the pack: the pack's own Grant names `lensadopt.select` for that
  reason only; no entry selects as the pack's own act. A caller who may not select leaves an offer.
- CHOICE[stale-only]: not built (LADOPT-N1). No hook and no work is declared until the core can tell an install.
- G83: the proposer of a version is the person whose act wrote the offer (the row's stamp), compared with the caller.
- The generator's filler is the Setting `lensadopt.generator.filler` (a pack's name; empty: no new version is made).
- The regeneration's money: `Quote::Input` in the unit `lensadopt.unit.model_credit` (the frame's amount is the
  maximum), `PayerLine::Input`. The Gate holds it before the body runs; the body does nothing with money.

## What stays after an erase
The intent's words are the document of a Memory entity (`lensadopt.intent`): an erase takes them (proved). The slot
rows hold ids and names only (the slot's pack and view token, version ids, fingerprints, counts, the entity's id): no
word of a lens or an intent. An offer row keeps counts, not the reads; the comparison is made again at `lensadopt.offers`.
A write answers ids, counts and states.

## NOT done
- Sentence 3 (LADOPT-N1), sentence 6 (LADOPT-N2), sentence 8 on the second machine (lead finding), the old rule
  "the pack is still installed at the content proposed against" (LADOPT-N1), the erase with the body switched off,
  `PACK.md`.
- The second NEW need of the brief (a filler that is a service on this machine) waits, as the brief says.

## Names others lean on
See the job folder's `NAMES.md`: the port `lensadopt.generator` (`GenerateRequest` in, `Generated` out), the verbs and
their forms. `ReadDecl` follows lens' NAMES line 6c7f716e (`place_in_frame: bool` last).
