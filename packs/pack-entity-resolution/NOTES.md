# pack-entity-resolution (`resolve`): notes of the first build and of its three mend runs

- SMALL CODE: 1,685 lines of Rust, tests apart (tests: 1,267; `tools/check_budget.py`). The pieces built stand for
  about 3,450 old lines (table below); the whole brief is 6,628. The first mend run added 149 lines of code and 183
  of tests; the second 123 of code (229 added, 106 removed) and 270 of tests (278 added, 8 removed); the third 113
  of code (166 added, 53 removed) and 157 of tests (162 added, 5 removed).
- GOOD FOR CI: `cargo check -p pack-entity-resolution` after a one-line edit 0.8 s; its tests 5.7 s (measured with 44 tests; 46 at the tip,
  `tools/test_change.py` on the builders' machine while other builds ran). 2,952 lines in all.
- UNTANGLED: the crate names `core-pack-api` (and `serde`, `postcard`); its tests name `proofs-host`, `proptest`,
  `core-vault` (the vault's own place). `check_order.py` 0 faults; `lint_boundaries.py` nothing for this crate;
  `check_budget.py` ok.

## What the row `resolve-person-fix-hold-2` changed
- A PERSON'S ANSWER STANDS OVER THE KEY FOR A NAME THAT GOES BACK TO IT (`rungs::took_out`, `rungs::Stored`,
  `rungs::decide_mentions_with_stored`). "Robin Vale now goes by Robin Marsh", with "Robin Vale" settled as not A:
  "Robin Marsh" takes that answer though the key finds A by it, in a read before any tick as in the link the entry that
  hears writes. A name keeps its own hits only where the answer took none of them out. An "apart" took out everyone it
  does not leave; a choice among candidates, the others; a confirm or "someone new", nobody (a pair is no merge). One
  hit taken out makes all of them give way: a name with two hits is not made known as the second by inference. The
  tagger names the NEAREST earlier mention, so the answer is handed on by every mention that took its link from there;
  and it reaches a name from an earlier turn by a context link.
- THE TAKE-BACK OF A CONFIRM ASKS OF EACH LINK WHAT IT STANDS ON (`verbs::TakeBack`). A link taken from another mention
  (a pronoun, a name the key misses) shares the fate of that mention's link, followed back as far as it goes, into
  earlier turns too: "it" stays with "Crag" when the confirm of "Ridge" is taken back, and goes back with "Ridge" where
  it stood on that. Before, a pronoun gave no row's id and counted as the row's. Where what it stood on is not told (its
  reading is not shown; the mention it goes back to has no link that names the entity; two turns go back to each other)
  the link is left UNSURE with its binding, and not sent to a row it may not be of.
- THE KEY'S RULE IS ASKED BY THE LABEL OF THE MENTION WEIGHED (`rungs::finds`, one question for the lookup and the
  take-back), not by the label of the row. Where the label map gives `place` and `person` one kind, their mentions of a
  name share one provisional row but not one rule: a person "Ridge" that is R's by an alias stays on R when the confirm
  of a place "Ridge" is taken back, and a place "Ridge" goes back, also where the confirm was a person's.
- A TAKE-BACK READS A TURN ONCE (`verbs::TurnsRead`), however many links it holds; the answered mention's turn is one of
  the 256, for its reading gives the label map. Where the key finds the entity by the row's name under every label of
  the kind (`rungs::finds_under_every_label`) no link the key made has its turn read, as before.
- THE LAW'S HOME IS A PROPERTY: `a_persons_answer_stands_over_the_key_for_every_mention_that_goes_back_to_it` (any
  answers and take-backs, then any chain of mentions, in the turn and from an earlier one, before a tick and after),
  and `the_key_finds_by_the_rule_of_the_mentions_own_label_and_under_every_label_means_under_each` over every map of
  three labels. The take-back is held by `undo_place_confirmation_preserves_independent_name_and_pronoun` in `tests/real_vault/former_person_name.rs`.
- OPEN: an answer is not followed THROUGH a mention of an earlier turn that itself took it from another ("Robin Vale",
  answered, and "he" in one turn; "Robin Marsh" in the next, going back to "he"): the name keeps its own hits. It would
  take a `tag.read` of every turn on the way, each time a turn is heard. And, older than this row, a link stored before
  the mention it goes back to was answered stays as it is until its observation is heard again.

## What the row `resolve-person-fix-hold-defects` changed
- VISIBLE STORED/SETTLED BINDINGS ARE INHERITED BEFORE DECIDING DEPENDENT MENTIONS (`rungs::owed`,
  `rungs::decide_mentions_with_stored`, `lookup::decide_turn`, `lookup::hear`, `verbs::read`). `resolve.read` passes
  each visible stored link's `served` binding and `hear` passes each existing settled link's visible `served` binding
  into `decide_turn`. When an antecedent already has a visible stored/settled binding (such as a settled `Apart(A)`),
  `rungs::owed` does not mark it for fresh lookup and dependent mentions inherit that exact visible binding instead of
  re-matching the rejected entity.
- COMPLETE PAGED SCAN ACROSS BATCH BOUNDARIES (`lookup::ByName`, `ResolveBody::with_lookup_page_size`). `ByName`
  reads every visible active entity of a kind in pages via `core.memory().read_rows_after` (defaulting to
  `ROWS_CEILING` per page) until exhausted, never truncating ambiguity into uniqueness or minting a duplicate
  provisional past the first batch cut.
- `Filter.kinds` APPLIED BEFORE `memory.owner_access` RECORDING (`core/core-gate-read/src/view.rs`,
  `core/core-gate-read/src/memory_door.rs`). `ActMemory::read_rows` and `read_rows_after` evaluate `Filter` on the
  underlying table rows before checking reader visibility and recording served rows, so an Owner's before-tick
  `resolve.read` for a person kind never triggers `memory.owner_access` on unrelated private entities (such as
  `diary.page`), while rows of the requested kind keep their full visibility and `owner_access` auditing unchanged.
- ALIAS MATCHING SCOPED TO PERSON MENTIONS ONLY (`rungs::matches_aliases`, `rungs::matches_name`, `lookup::ByName`,
  `lookup::keyed`, `verbs::unsettle`). `alias.<decimal ordinal>` matching applies only when the mention/provisional
  label is `"person"` or the mapped kind is `"people.person"`; non-person kinds (such as `place`) preserve strict
  label-only matching in lookup, `ByName` (cached per `(kind, include_aliases)`), and take-back.

## What the row `resolve-person-by-former-name` changed
- AN ALIAS IS AN EXACT KEY (`rungs::names_of`, `rungs::is_called`). A person entity goes by its label and by the values
  of its fields `alias.<decimal ordinal>` (a former name), each compared as a label always was: case and runs of white
  space set aside, no part of a name, no sound (scoped to person mentions in `resolve-person-fix-hold-defects`). The
  take-back of a confirm asks the same question, so it leaves a person link the key made by an alias while checking
  label-only for non-person kinds. The tests are in `tests/real_vault/former_person_name.rs`.
- EVERY LOOKUP READS THE ENTITIES OF THE KIND (`lookup::keyed`), once per `(kind, include_aliases)` for an act, in
  pages via `read_rows_after`, and joins them to what the word search finds; before, only when the search came back
  full. The index does not hold every entity: `people.person` declares no words, and a row back from the archive is
  indexed at a later tick. One it does hold must not pass for the only one of the name, or the mention is known where
  there are two candidates.
- A READ LOOKS UP ONLY THE NAMES IT MUST (`rungs::owed`): those of mentions with no visible stored/settled binding,
  never re-looking up an antecedent that already carries a visible stored/settled binding. Before, one mention that
  never gets a link (a date) had every name of its turn looked up at each read, for answers the read then dropped.
- THE COST AND AUDIT BEHAVIOR. The core still scans `TABLE_ENTITY` when reading by kind until G11 adds an exact-field
  index, so lookup cost scales with the table size, while `NarrowedView::read_rows_after` now applies `Filter` before
  recording served rows so unrelated private kinds (e.g. `diary.page`) never appear in `memory.owner_access` on a
  before-tick `resolve.read`.
- NOT PROVED BY A TEST: that the word search's own hits are kept by an alias too (the paged read of the kind finds
  all visible entities of the kind).

## What the third mend run changed (the reading after the second: 1 heavy line, 5 medium)
- ONE TAKE-BACK GOES ONE STEP BACK (`rungs::settled`). A link that already holds a person's answer is itself what
  the next answer keeps as `before`; before this run the FIRST `before` was kept, so the take-back of a later answer
  restored what the lookup had bound: an entity the person had rejected ("not Ann") was known again and
  `resolve.need` answered `Settled` for it. The old take-back undid one settle (old `identity/settle_undo.rs`: each
  settle records its own inverse). The same answer given again keeps what the first kept.
- A CONFIRM IS CARRIED ONTO A ROW MADE ANEW (`body/mod.rs`, `confirmed`). A confirm is named on the provisional row,
  which goes with the first turn that said the name. A row made anew (by the entry that hears; for a settle or a
  take-back) now takes the entity from a stored link a person's answer settled as it, with the row's id kept as
  what it was before. The links are read once for the act. An entity the act is not shown is not carried.
- "SOMEONE NEW" AFTER THE ERASE OF THE ENTITY IT PUT (`verbs::settle`). Found by running it: a put at the origin an
  erase closed is NOT refused; it answers the old id and a row is stored at it that no act is shown (run with the
  mend switched off: one stored row of the kind, and the need answered `Asked` for the id the settle had just
  answered as known). When the row names an entity the act is not shown, the entity is put at the row's key and the act's
  moment, and the row names the new one. The core's part is filed (ENTRES-N6).
- A STALE LINK IS WRITTEN AGAIN WHEN ITS OBSERVATION IS HEARD (`lookup::hear`). The entry that hears reads the
  stored link as its act is shown the entities: one that names an entity that is gone is decided again, or (where
  a person's answer still stands in it) written again without the id. Before this run it skipped every settled
  link, and the notes said otherwise. Only the pack's own act does it, and not while a source of the link stands
  and is withheld (`sources_seen`). `resolve.need` does NOT: see "open".
- THE ENTRY THAT HEARS IS NOT REFUSED FOR A LINK KEY AN ERASE CLOSED (`lookup::hear`). A twin of the closed origin,
  found by running it, and older than this run: erase an entity a link names as a source (the link goes with it),
  then let the tagger read the turn again: the put of the link was refused `memory.not_shown` and the refusal
  stopped the whole heard stretch, at every replay. The mention is now passed over and the rest of the stretch is
  linked: `a_replay_of_a_turn_whose_link_went_with_an_erased_entity_does_not_refuse_the_entry_that_hears`.
- THE ENTITIES OF A KIND ARE READ ONCE FOR AN ACT (`lookup::ByName`), at its first lookup of a name of the kind (until
  the row above: when the search came back full), and kept in a map by the normal form of their names.
- THE TAKE-BACK OF A CONFIRM READS AT MOST 256 TURNS (`verbs::TAKE_BACK_TURNS_CEILING`), and only of links that
  could be the row's by their own fields (`rungs::could_be_through_the_row`: not a person's answer; made by the key
  or taken from an antecedent). Past the ceiling a link is left unsure with its binding.

## What the second mend run changed (the reading after the first: 2 heavy lines, 5 medium, 7 light)
- NO DOOR ANSWERS AN ENTITY THE CALLER'S VIEW DOES NOT SHOW (`body/mod.rs`, `shows`; `rungs::served`). `resolve.read`
  by turn serves a stored link with its binding AND the binding it keeps from before a settle narrowed to what the
  reader is shown; a settled link whose entity is gone is served `Candidates([])`, unsure, never settled.
  `resolve.read` by the id of an entity the caller is not shown lists nothing. `resolve.need` answers `Asked`. A link
  an earlier turn hands a pronoun is narrowed the same way before it is written. What stays STORED when the entity a
  "someone new" answer put is erased is the core's (ENTRES-N3, below under the erase).
- THE TAKE-BACK OF A CONFIRM CLOSES THE SEND. `resolve.unsettle` clears the row and sets back to the provisional id
  every link that names the entity AND whose own mention gives this row's id (read from the link's own observation;
  an observation not shown counts as this row's), unless the entity is of the row's kind and goes by the row's name,
  by its label or an alias (then the key finds it by itself; by the rule of which label, and what becomes of a link taken
  from another mention: the row `resolve-person-fix-hold-2` above). So a "Bobby" confirmed as a person who does not go by
  it, taken back, leaves no later "Bobby" settled, and a mention of the person's own name stays known.
- A LINK WITH NO CANDIDATE LEFT TAKES AN ANSWER: nothing found, a role phrase of a turn with no author, an entity
  that is gone, an "apart" of the only one. "Someone new" makes the provisional row from the mention's OWN
  observation (`row_anew`) and puts the entity; an entity of the label's kind may be chosen (`rungs::settled`,
  `of_its_kind`). `resolve.unsettle` takes back a KNOWN link the lookup made, as the brief says: it is written as
  "not that entity" (a person's answer: it stands over a replay; a second take-back restores the known link).
- A PROVISIONAL ROW'S KEY IS ITS ID, THEN ITS OBSERVATION'S KEY (`forms::provisional_key`), read by the id's prefix.
  Found by the test of the old rule "a provisional entity moves to a turn that still names it" (old
  `tagging/provisional.rs` lines 278 to 343): a key an erase took is not written again (`memory.not_shown`), so with
  the key = the id alone, the erase of the first turn that said a name left the name's row unwritable; "someone new"
  on another turn's link was refused, and SO WAS THE ENTRY THAT HEARS on the next mention of the name. The entity a
  "someone new" answer puts has the row's key as its origin, for the same reason.
- THE ENTITY "SOMEONE NEW" PUTS carries the kind its mention named in its field `kind` (a kind's name, no word of the
  talk) and is accepted as the choice for another provisional mention of that kind (a nickname): no twin is made.
- THE LINKS ARE READ IN PAGES (`links_where`: `scan_range` from the key after the last; only the links a caller's
  test keeps are held): no number of links refuses an act. `resolve.input_too_large` is left for a read of more
  than 4,096 turns.
- THE KEY'S SEARCH: the core's query takes no kind (`Query` has words, vector, tables and a limit), so the cut at
  256 hits comes before the filter by kind. So the entities of the kind are read too (in pages via `read_rows_after`
  with `Filter.kinds`, `ROWS_CEILING` per page until exhausted) and their names compared. G11 stays the need.
- An answer of `tag.read` that does not decode refuses the act with `resolve.observation_unreadable`.
- The candidates are sorted and deduplicated after the row's entity is added to the key's hits.

## What the first mend run changed (a second reading: 1 heavy line, 10 medium, 8 light)
- ONE PROVISIONAL ROW FOR ONE NAME, INSIDE ONE ACT TOO. The row's key begins with its id, made from what makes it one: the
  place, the kind the label map names, the name in its normal form (lower case, one space between its parts) and,
  for a role phrase, its possessor (`forms::provisional_id`). The mentions of an act are decided in order, and a
  later mention finds what an earlier one made in the same act (`body/lookup.rs`, `Mint`): two mentions in one
  observation, and mentions in two observations of one heard stretch, name one row, written once. One read by the
  id's prefix finds the row: no scan of the table (the old lookup was a prefix read of the hint index).
- THE LOOKUPS ARE BY KIND, as the old ones: the key keeps only entities of the kind the label map gives the
  mention's label; a provisional row is of one kind. A person's mention is not known by a place's label.
- A ROLE PHRASE'S PROVISIONAL ROW IS ITS POSSESSOR'S ALONE (the old fix LINKER-ROLE-PROVISIONAL-PER-SPEAKER). The
  possessor is the author of the turn (`// NAMES[talk]`: read as the turn entity's field `author`, the author's
  stored id in lowercase hex; `talk` has published no names). A role phrase of a turn with no author finds no row
  and makes none: its link is `Candidates([])`.
- `resolve.settle` with an entity takes only one of the ask's candidates (those the link names, and those it named
  before its last answer; "before its first settle" until the third mend run). A provisional mention is confirmed only as an entity of its row's kind; that entity is
  then named on the provisional row, so every link that named the row is settled as it and a later mention of the
  name finds it (the old `resolve_provisional_entity`: every tag set redirected, the row retired).
- "SOMEONE NEW" AND ITS TAKE-BACK. The entity put (kind `resolve.someone`) is named on the provisional row
  (`Provisional.someone`) and is found by a later mention THROUGH THAT ROW ALONE: the key never finds an entity of
  the kind `resolve.someone` by its label. Every link that named the provisional id is settled through
  `rungs::settled` and keeps what it was. `resolve.unsettle` takes all of it back: each of those links is restored,
  a link the lookup made in between names the provisional row again, and the row names no entity. After it the next
  mention of the name finds the provisional row and nobody known. The entity put stays in Memory, named by nothing,
  until its turn is erased (it is not archived: need ENTRES-N5), and the same answer given again names it again.
- `resolve.need` leaves a link a person settled as it is, "apart" too (only the lookup's own suggestion is marked
  unsure). It answers `Asked` while ANOTHER link the caller is shown still weighs the entity among several
  candidates. The old rule read the newest saved mention of the name; a link holds no word and no moment of its
  turn, so this rule is the stricter one (any open link of the entity, not only the newest).
- `resolve.read` looks at the stored links first and runs the rungs only for a turn with a mention that has no link
  the reader is shown. A mention's text is read once per observation.
- THE LINK STAYS A TABLE OF THE PACK'S OWN (the brief says a Record; the lead's ruling of 2 Dec): a link is replaced
  in place by a settle and a take-back, which a Record is not. It holds ids, offsets, states and moments and NO
  word; the name's text is in the provisional row, which the link names by id. Its reader rule is
  ReadersOfSources; it goes with an erase of its observation, of its turn and of an entity it binds (proved on the
  scan of every stored row in sentence 8's test, which also asserts that no stored link holds the name).
- `resolve.someone` is not in the brief. The brief has "someone new" put one entity of Memory; Memory's put of an
  entity needs a kind the putting pack declares, and no pack has published the kind of a person. It is this pack's
  kind for that entity: label = the name, indexed by words, erased with its lineage.
- RECEIPT WORDS (the brief's section 2): `resolve.known`, `resolve.candidates`, `resolve.new`, `resolve.asked`,
  set with `Answer::ending_in` on a done `resolve.need`, `resolve.settle` and `resolve.unsettle`.
- The light lines: a scan past its ceiling refused `resolve.input_too_large` (the second run reads in pages); a replayed
  observation writes the same link for a minted mention (the same provisional id is the same link); the writer is
  the act's proved writer (`MemoryCalls::writer`) and the entity put is `UserStated` only for a person; a link
  decided for a reader carries the key `tag.read` was asked with (`TABLE_OBSERVATION` is gone); the comment on the
  job's lookups says what the code does; sentence 2's test counts the stored entity and reads the stored links.
- The stored form `Provisional` changed outright (fields `kind`, `observation`, `someone`; the key): the pack has
  not landed and no vault holds a row of it.

## The gate (the brief's section 6)
A stand-in in the place of `tag` (`tests/real_vault/tag_stand_in.rs`) keeps an observation as `tag` publishes it
(its names file as of its commit f607acda; the forms a hearer reads are those of d60e3ae4): a derived Record of Memory's naming its turn in the field `turn`, read
only through `tag.read` (place from the frame, the key heard, the label map in its answer). "PASSED (stand-in)" below
means "PASSED against a test pack in the place of tagging (a Record of Memory's)".

| # | Sentence | State |
| --- | --- | --- |
| 1 | known name: a link known by the exact-key rung after a tick; an archived one found and restored, no second entity | NOT PASSED: G11 (archived rows are not found by the core's search). First half PASSED (stand-in): `an_observation_with_a_known_name_yields_after_a_tick_a_link_known_by_the_exact_key_rung` |
| 2 | unknown name: one provisional row; someone new puts one entity and the links that named the provisional id name it; unsettle restores where it still matches | PASSED (stand-in), with no tick between the mentions: `an_unknown_name_yields_one_provisional_row_inside_one_act_and_someone_new_puts_one_entity_and_unsettle_takes_every_link_back` (the rows are counted on the stored rows; the answer given again after the take-back stands); the take-back of a confirm: `the_take_back_of_a_confirm_under_another_label_leaves_no_later_mention_settled_as_that_person`; one take-back goes one step back, never past a rejection: `the_take_back_of_a_later_answer_goes_one_step_back_and_never_restores_the_entity_the_person_rejected`; a confirm over the erase of the first turn: `a_confirm_stands_when_the_first_turn_that_said_the_name_is_erased_and_its_take_back_takes_every_link_back`; FIX 3327 as a property |
| 3 | two people share a name: ordered by public descriptions; a private line does not tilt; no description outranks nobody; under the margin nobody first | NOT PASSED: ENTRES-N2. Both stay candidates and nobody is put first with no vector (stand-in): `two_people_who_share_a_name_stay_both_candidates_and_with_no_public_description_neither_is_put_first`; the margin, tie and NaN rules as properties |
| 4 | two candidates and a send calling `resolve.need`: one question on the Owner's list, "asked", the send waits; the answer settles and the send goes; an ask let go leaves it unsure | NOT PASSED: G9 (no question is put; `CHOICE[JUDGE-G1]`). "Asked", the link left unsure, and a settle that lets the sender go ahead, and a later undecided mention of the name that stops the sender again (stand-in): `two_candidates_and_a_need_answer_asked_the_link_is_left_unsure_and_a_settle_lets_the_sender_go_ahead`; only a candidate is taken and a settled link is left: `a_settle_takes_only_one_of_the_asks_candidates_and_a_need_does_not_rewrite_an_apart_a_person_settled` |
| 5 | "my manager" after the owner answered: linked by the saved hint, no second question | NOT PASSED: G9 (no answer, so no hint), NAMES[talk] (the role edges of the author). The per-possessor provisional row is proved (stand-in, a turn that names its author): `linker_role_provisional_per_speaker_a_role_phrases_provisional_row_is_its_possessors_alone` |
| 6 | close, reopen, tick: the late pass goes on; a replayed link writes the same; a matching context settles with one hint | NOT PASSED: G9. The same link after a close, a reopen and ticks is in sentence 1's test; a replayed observation (a second reading) of a minted mention writes the same link in sentence 2's test |
| 7 | `resolve.read` by a reader who may not read a contact answers as if absent, and writes nothing | PASSED (stand-in), after a tick, so the stored link that names the contact is what is hidden: `resolve_read_by_a_reader_who_may_not_read_a_contact_answers_as_if_that_contact_were_absent_and_writes_nothing` |
| 8 | erase the turn: its links, provisional rows and hints gone; erase an entity: no link names it as known | PART, ENTRES-N3. PASSED (stand-in) for links and provisional rows only (no kind `resolve.hint` is declared: G9), for an entity that stood before the link was written: `erase_the_turn_and_its_links_and_provisional_rows_are_gone_and_erase_an_entity_and_no_link_names_it_as_known`; two turns of one name, the first erased, the second still takes "someone new", and nothing is left after the second is erased: `erase_the_first_of_two_turns_of_one_name_and_the_second_turns_link_still_takes_someone_new`. For the entity a "someone new" answer puts, the STORED links keep its id after its erase (ENTRES-N3: a move cannot name as a source a row its own batch puts) UNTIL THEIR OBSERVATION IS HEARD AGAIN, when the entry that hears writes them again without it; no door answers it before that either: `someone_new_then_erase_that_entity_and_no_door_answers_it_as_known_or_settled` (what is stored, marked ENTRES-N3; "someone new" given again is put anew), `someone_new_then_erase_the_first_turn_that_said_the_name_and_no_door_answers_the_entity` (the replay: no stored link names the id) |
| 9 | the four losses: a batch merging two entities or writing a claim is refused; the paid rung refused, the question still reaches the person | PART, G9. First half PASSED: a test body under this pack's declaration answers a claim drafted by hand, then a merge (one entity of another pack's kind written over, the other deleted); the Gate refuses both `gate.not_your_table`, no claim is stored and both entities stand: `a_batch_of_this_pack_that_writes_a_claim_or_merges_two_entities_is_refused_by_the_gate` (`tests/real_vault/main.rs`). Second half: G9. This pack's own body writes no claim and merges nothing |

The four every pack owes: installed and used with no step by hand, and close/reopen/tick
(`resolve_read_decides_a_known_name_by_the_exact_key_rung_writes_nothing_and_reads_the_same_after_a_reopen`, and
sentence 1's test); a second reader who must not see (sentence 7's test and
`a_person_without_the_power_is_refused_and_a_member_of_another_place_reads_nothing_here`); an erase with the body
switched off (`erase_the_turn_with_the_pack_switched_off_and_no_row_holds_its_words`).

## The old lines (OLD at fc850abbb26)
| Piece | Old | New | State |
| --- | --- | --- | --- |
| rungs of the lookup: `T/save.rs` 216-350, 416-468, 511-1259; `T/role.rs`; `T/vector.rs` | 937 + 379 + 109 | `rungs.rs` 304, `body/lookup.rs` 235 | PART: the order of the rungs, the arms of `Coref`, role words, role rung, hint narrowing, vector rung (pure) kept. Not built: the sound rung (G11), role edges (NAMES[talk]), the vector's input (ENTRES-N2), worlds (the view does it) |
| provisional entities: `T/provisional.rs` | 932 | `forms::provisional_id`, `body/lookup.rs` (one row for a kind, a name and a possessor, found by its id's prefix, made once in an act, made anew from a mention's own observation), `body/verbs.rs` (someone new, a confirmed entity, the take-back) | PART: by kind, per possessor (FIX LINKER-ROLE-PROVISIONAL-PER-SPEAKER), the confirm into an entity of its kind and the move to a turn that still names it (lines 278 to 343) are kept; the possessor is read as NAMES[talk] says above; FIX 10168 (the entity is born at the turn's place) is kept in `settle`. Not kept: the restore of an archived entity on a confirm (G11, G129) |
| the link for one reader: `T/save/lane.rs` | 350 | `rungs::for_reader`, `verbs::read` | DONE |
| settle and take back: `I/settlement.rs`, `I/settle_undo.rs`, `I/settle_undo/erase.rs`, `I/erase.rs` | 1,147 | `rungs::settled`, `rungs::unsettled`, `verbs::{settle, unsettle}` | DONE as values; the erase is the core's (lineage) |
| before an act: `I/act_now.rs` | 197 | `verbs::need` | PART: no question (G9, `CHOICE[JUDGE-G1]`); "the newest mention of the name is read" is kept as the stricter rule above |
| declaration: `I/setting_keys.rs`, `identity.rs` | 730 | `declaration.rs`, `lib.rs` | DONE for what code reads |
| the late pass: `I/recheck.rs`, `I/hints.rs`, `I/evidence.rs` | 1,033 | `verbs::recheck` (counts) | NOT BUILT: G9 |
| a doubt as a question: `I/presentation.rs`, `I/proposal.rs` | 349 | none | NOT BUILT: G9 |
| index by entity: `T/tags.rs` `MENTION_REF` | (part of 997) | `resolve.read` by entity | DONE as a scan of the links the reader is shown; the core's read by a field's value is G11 |
| import lookup: `ingest/identity_key.rs`, `ingest/resolution.rs` | 547 | none | NOT STARTED |

## What stays after an erase, and why
Nothing of this pack's that holds a word. A link names its observation and every entity it binds as sources
(`put_table_row`); a provisional row names the observation it was made from; the entity a "someone new" answer puts
names that same observation (its label is words of that turn): an erase of the turn (which takes the observation) or
of an entity takes them by lineage. A provisional row is no row of Memory and cannot be named as a source: a link
names it by id. When the turn a row was made from is erased, the row and its name go; a link of ANOTHER turn keeps
the id (an id, no word), and the next mention heard, or a "someone new" on that link, makes the row anew from its own
observation at a new key.
WHAT STAYS, ENTRES-N3: the links written in the act that puts an entity ("someone new": the settled link and every
other link of the name) cannot name that entity as a source (a move cannot name a row its own batch puts). Erase that
entity, or the turn it was written from: those links stay stored with its id, in `binding` or in `before` (ids,
offsets, states, moments; no word), until their observation is heard again: the entry that hears then decides the
link again or writes it again without the id (since the third mend run; before it a settled link was skipped and
kept the id until its turn was erased). A link whose observation is never heard again keeps the id until its turn
is erased. `resolve.need` does not write it again (open, below). The pack's doors answer none of them as known or
settled (above); the stored row is the core's to take.

## What is NOT done, and why
- FIRST FOR A NEXT RUN: `packs/pack-tagging/` did not stand in the merged tree of the mend run. Name it as a
  dev-dependency and check with it what a link keeps when the tagger REPLACES a reading: a link whose binding is
  unchanged is left as it is, so it keeps the earlier observation's key as its source, and so does the provisional
  row. The forms of `tag.read` need no test of a copy: `src/tag_forms.rs` names the crate of the forms `tagging`
  publishes (`forms-tag`), and their bytes are kept there (`kept_bytes.tsv`).
- OPEN after the third mend run, each with what it would take:
  - ONE step is kept. After a take-back the answer restored has no step behind it: a second `resolve.unsettle`
    answers `restored: false`, and the person answers again with `resolve.settle` (`Apart`, then a choice). After a
    second answer the entities one may choose are those of the link and of the answer before it, no longer all of
    the first ask's candidates. It would take a list of earlier links in the stored form `Link` (a change of a
    published form).
  - `resolve.need` does not write a stale link again, though the lead's line asked for it: no call tells a body an
    entity that is gone from one its caller may not read (`sources_seen` counts only the sources a row names, and
    these links do not name the entity: that is ENTRES-N3), so a caller who may not read a contact would strip it
    from the stored link for every reader. It would take ENTRES-N3, or a call that says "gone" of a key.
  - A confirm is carried only by links the confirm itself wrote. A confirm given while no other mention of the name
    stood is lost with its first turn: later mentions are provisional again, and a link the lookup made through the
    row stays known (suggested, not settled) until its observation is heard again. To carry it, the answer would
    need a row of its own that holds the name, which the erase of the turn must take.
  - The take-back of a confirm leaves the links past 256 turns read UNSURE and does not tell the caller how many
    (`UnsettleOutput` has no field for it: a change of a published form). The lead's line asked for a refusal that
    may be given again: a refusal carries no batch, so the call given again would read the same turns and refuse
    again; not built. The link's moment is not asked before the read (it would leave a send open where a row named
    the entity before the answer taken back), so every link of the person's own name the key made is still read,
    up to the ceiling.
  - A lookup reads all visible active entities of the kind in pages of `ROWS_CEILING` (`read_rows_after`) until
    exhausted; G11 ends the full-kind scan.
  - The entry that hears reads every link at the observation's place once in an act that makes a provisional row
    (for the carry of a confirm); a settle or a take-back that makes a row anew reads them once more.
  - A MENTION WHOSE LINK KEY AN ERASE TOOK HAS NO LINK ANY MORE (the erase of an entity its link named as a source
    takes the link, and Memory refuses every later put at that key, `memory.not_shown`). The entry that hears now
    passes it over (above); `resolve.need` answers `NoLink` for it and a settle `resolve.no_such_mention`: nobody can
    answer for that mention again. It would take the core (ENTRES-N7), or a link key with a part that changes, which
    is a published key.
  - NOT PROVED BY A TEST in this run: the ceiling of the take-back (needs more than 256 links).
  - AN ARCHIVE OF A PERSON KEEPS THE STORED LINK AND THE PERSON'S ANSWER OVER A REPLAY
    (`an_archive_of_the_person_keeps_the_stored_link_and_the_persons_answer_over_a_replay_of_the_observation`), by
    two parts of which each alone is enough (run with each switched off, and with both): the entry that hears leaves
    a link as it is while a source of it stands and is withheld (`source_withheld`; the core counts the archived
    person as withheld), and where it would write, Memory refuses the put at that key and the mention is passed
    over. With both switched off the entry that hears is refused. Before the third mend run the lookup's own link
    (not settled) of an archived person made the entry that hears refuse at every replay of its turn.
  - NOT TOLD APART: an entity a "someone new" answer put that is ARCHIVED and one that is erased (the links of that
    answer do not name it as a source, ENTRES-N3). If the entry that hears is not shown an archived one, a replay
    writes those links again without it, as after an erase; the doors serve them so already.
  - `proptest-regressions/tests.txt` holds one saved case of FIX 3327's property (the same answer given twice).
- OPEN, A COST: every `resolve.need` that would answer `Settled`, every settle and take-back of a provisional
  mention and the read by entity DECODE EVERY LINK shown at the place (in pages). A link's key is the turn's key and
  the mention's offsets (it goes with the turn "by its parts"); a key that began with an id of the name would make
  "the other links of this name" one range read, but a link is also read by its mention in every verb, so that needs
  a second table or the core's read by a field's value (G11). It did not fit the second mend run.
- A COST, bounded in the third mend run: the take-back of a settle that named an entity on a provisional row calls
  `tag.read` once for each TURN of the other links that name that entity and could be the row's, of the mentions they go
  back to and of the answered one, at most 256 times.
- NOT PROVED BY A TEST (built, read, not run through a door): the second page of the links (a test needs 100,001
  links); the refusal `resolve.observation_unreadable` (a test needs a tagger that answers another form).
- NOT DONE: the take-back of "someone new" does not archive the entity it had put (need ENTRES-N5: an archive passes
  the Gate, but no call restores an archived row and a put at its key is refused, so the same answer could not be
  given again; tried in the second mend run and taken out; not built in the third either: the row would have to
  remember that its origin is used, so that the answer given again is put at a new one).
- From the second reading, not in the second run's list: two readings of one turn heard in one stretch build two
  puts of one link key in one batch. (A second settle kept the first `before`: mended in the third run.)
- THE RUNGS THE BODY DOES NOT REACH YET stay in the tree by the lead's ruling, each with the need it waits for:
  `Rung::Hint` and `rungs::hinted` (G9: no answer, so no hint is made); `Rung::SoundsLike` (G11: the sounds-like
  field is not searchable); `Rung::Role` with hits and `rungs::role_rung` (NAMES[talk]: the role edges of the
  author; fed no hits); `Rung::Vector`, `rungs::rank_by_vector` and `rungs::cosine` (ENTRES-N2); `Rung::Speaker`
  (NAMES[talk]: the author and addressee of a message). The three counts of `RecheckOutput` that are always 0 wait
  for G9.
- A provisional row is found at ITS place alone (the place is in its id). The first build found a row of a narrower
  place from a wider one; no rule of the old code asked for that.
- An agent's "someone new" is proved through the Gate as far as: held for a person, then one entity put and the
  link settled (`an_agents_someone_new_is_held_for_a_person_and_puts_one_entity_after_the_yes`). That its source is
  `Inferred` and not a person's own word is by reading only: the test passes under either label (Memory's put of an
  entity does not refuse the label, and the stored entity's body does not carry it).
- A pack's own plain table is read with the view's `scan_range` (Memory's `read_rows` gives none of its rows).
- Keys not declared until code reads them: `resolve.rungs` (the order of `rungs::decide`), `resolve.vector.margin`
  (50 thousandths, old `linker.vector.margin` 0.05) with ENTRES-N2, `resolve.recheck.open_asks` (64) and
  `resolve.recheck.retry` (3600 s; unreadable: 86,400 s) with G9. The kind `resolve.hint` waits for G9 (no answer, no
  hint). `resolve.recheck.every` is one day from the install, not "at night" (the need of the cadence in `CORE-CHANGE-REQUESTS.md`).
- The sound rung (G11), the archived lookup and its restore through `memory.restore` (G11, G129), the role rung's
  edges and the speaker links (NAMES[talk]: the author of a message). A mention's text is read from the messages the
  observation names (`Observation.messages`), each the document of the message's entity.
- The vector floor of the old rung (the vault's evidence floor for a person) has no key in the brief:
  `rank_by_vector` takes it as an argument.
- The import lookup (`ingest/`) is not started. The brief declares no verb for it. Its candidates need G11 and the
  provider reliability claims of `claim-extraction` (no names published). Its bands today: 0.50, 0.70 and 0.90 (old
  `gate/entity_resolution_bands.rs`).
- DOUBT of the brief, a limit: a link stays on the machine that made it; a binding settled on one machine is known on
  another only when the entity put travels and the lookup there finds it.

## Names others lean on
`NAMES.md` in the job folder: `resolve.need` (a sender goes ahead only on `Need::Settled`), the kind `resolve.link`
(a plain table of this pack's own; its key and `Link` form), `resolve.read` (`Turns` or `Entity`), the four receipt
words, and what `resolve.someone` is.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: Resolve answers name only entities the caller is shown; an entity not shown counts as absent. Guard: `tests/real_vault/main.rs::resolve_read_names_no_entity_the_reader_is_not_shown`. Break: in `src/body/mod.rs`, `shows`, `core.memory().read_row(view, &entity_key(entity)).is_some()` becomes `{ let _ = (view, core, entity); true }`.
