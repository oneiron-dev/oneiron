# pack-entity-resolution (`resolve`): notes of the first build

- SMALL CODE: 1,312 lines of Rust, tests apart (tests: 637). The pieces built stand for about 3,450 old lines (table
  below); the whole brief is 6,628.
- GOOD FOR CI: `cargo check -p pack-entity-resolution` after a one-line edit 0.28 to 0.33 s; its tests 1.7 to 3.5 s
  (28 tests; `tools/crate_seconds.sh`, three runs on the builders' machine while other builds ran). 1,949 lines in all.
- UNTANGLED: the crate names `core-pack-api` (and `serde`, `postcard`); its tests name `proofs-host`, `proptest`,
  `core-vault` (the vault's own place). `check_order.py` 0 faults; `lint_boundaries.py` nothing for this crate;
  `check_budget.py` ok.

## The gate (the brief's section 6)
A stand-in in the place of `tag` (`tests/real_vault/tag_stand_in.rs`) keeps an observation in exactly the form `tag`
publishes (its names file; forms as of its commit 76815538) and answers `tag.read` as that file says. On the lead's
answer of 2 Dec it keeps the observation as a derived Record of Memory's (a body is given Memory's rows and its own
plain tables only, so a hearer of `tag`'s first plain table was told nothing): "PASSED (stand-in)" below means
"PASSED against a test pack in the place of tagging (a Record of Memory's)".

| # | Sentence | State |
| --- | --- | --- |
| 1 | known name: a link known by the exact-key rung after a tick; an archived one found and restored, no second entity | NOT PASSED: G11 (archived rows are not found by the core's search). First half PASSED (stand-in): `an_observation_with_a_known_name_yields_after_a_tick_a_link_known_by_the_exact_key_rung` |
| 2 | unknown name: one provisional row; someone new puts one entity and the links that named the provisional id name it; unsettle restores where it still matches | PASSED (stand-in): `an_unknown_name_yields_one_provisional_row_and_someone_new_puts_one_entity_the_links_name_and_unsettle_restores`; FIX 3327 as a property |
| 3 | two people share a name: ordered by public descriptions; a private line does not tilt; no description outranks nobody; under the margin nobody first | NOT PASSED: ENTRES-N2. Both stay candidates and nobody is put first with no vector (stand-in): `two_people_who_share_a_name_stay_both_candidates_and_with_no_public_description_neither_is_put_first`; the margin, tie and NaN rules as properties |
| 4 | two candidates and a send calling `resolve.need`: one question on the Owner's list, "asked", the send waits; the answer settles and the send goes; an ask let go leaves it unsure | NOT PASSED: G9 (no question is put; `CHOICE[JUDGE-G1]`). "Asked", the link left unsure, and a settle that lets the sender go ahead (stand-in): `two_candidates_and_a_need_answer_asked_the_link_is_left_unsure_and_a_settle_lets_the_sender_go_ahead` |
| 5 | "my manager" after the owner answered: linked by the saved hint, no second question | NOT PASSED: G9 (no answer, so no hint), NAMES[talk] (the author whose role edges a role phrase reads) |
| 6 | close, reopen, tick: the late pass goes on; a replayed link writes the same; a matching context settles with one hint | NOT PASSED: G9. The same link after a close, a reopen and ticks is in sentence 1's test |
| 7 | `resolve.read` by a reader who may not read a contact answers as if absent, and writes nothing | PASSED (stand-in): `resolve_read_by_a_reader_who_may_not_read_a_contact_answers_as_if_that_contact_were_absent_and_writes_nothing` |
| 8 | erase the turn: its links, provisional rows and hints gone; erase an entity: no link names it as known | PASSED (stand-in): `erase_the_turn_and_its_links_and_provisional_rows_are_gone_and_erase_an_entity_and_no_link_names_it_as_known` (no hint is made while G9 stands) |
| 9 | the four losses: a batch merging two entities or writing a claim is refused; the paid rung refused, the question still reaches the person | NOT PASSED: G9; this pack writes no claim and merges nothing (no code does); the refusal is not tried |

The four every pack owes: installed and used with no step by hand, and close/reopen/tick
(`resolve_read_decides_a_known_name_by_the_exact_key_rung_writes_nothing_and_reads_the_same_after_a_reopen`, and
sentence 1's test); a second reader who must not see (sentence 7's test and
`a_person_without_the_power_is_refused_and_a_member_of_another_place_reads_nothing_here`); an erase with the body
switched off (`erase_the_turn_with_the_pack_switched_off_and_no_row_holds_its_words`).

## The old lines (OLD at fc850abbb26)
| Piece | Old | New | State |
| --- | --- | --- | --- |
| rungs of the lookup: `T/save.rs` 216-350, 416-468, 511-1259; `T/role.rs`; `T/vector.rs` | 937 + 379 + 109 | `rungs.rs` 230, `body/lookup.rs` 236 | PART: the order of the rungs, the arms of `Coref`, role words, role rung, hint narrowing, vector rung (pure) kept. Not built: the sound rung (G11), role edges (NAMES[talk]), the vector's input (ENTRES-N2), worlds (the view does it) |
| provisional entities: `T/provisional.rs` | 932 | in `body/lookup.rs` (mint, found again by name), `body/verbs.rs` (someone new) | PART: per-possessor rows wait for NAMES[talk]; FIX 10168 (the entity is born at the turn's place) is kept in `settle` |
| the link for one reader: `T/save/lane.rs` | 350 | `rungs::for_reader`, `verbs::read` | DONE |
| settle and take back: `I/settlement.rs`, `I/settle_undo.rs`, `I/settle_undo/erase.rs`, `I/erase.rs` | 1,147 | `rungs::settled`, `rungs::unsettled`, `verbs::{settle, unsettle}` | DONE as values; the erase is the core's (lineage) |
| before an act: `I/act_now.rs` | 197 | `verbs::need` | PART: no question (G9, `CHOICE[JUDGE-G1]`) |
| declaration: `I/setting_keys.rs`, `identity.rs` | 730 | `declaration.rs`, `lib.rs` | DONE for what code reads |
| the late pass: `I/recheck.rs`, `I/hints.rs`, `I/evidence.rs` | 1,033 | `verbs::recheck` (counts) | NOT BUILT: G9 |
| a doubt as a question: `I/presentation.rs`, `I/proposal.rs` | 349 | none | NOT BUILT: G9 |
| index by entity: `T/tags.rs` `MENTION_REF` | (part of 997) | `resolve.read` by entity | DONE as a scan of the links the reader is shown; the core's read by a field's value is G11 |
| import lookup: `ingest/identity_key.rs`, `ingest/resolution.rs` | 547 | none | NOT STARTED |

## What stays after an erase, and why
Nothing of this pack's. A link names its observation and every entity it binds as sources (`put_table_row`), a
provisional row names its observation, and the entity a "someone new" answer puts names the observation too (its
label is words of the turn): an erase of the turn (which takes the observation) or of an entity takes them by
lineage. A provisional row is no row of Memory and cannot be named as a source. LIMIT (brief's NEW): the links
written again to name an entity put in the same act cannot name it as a source (it is not shown to the act yet), so an
erase of that entity alone leaves those links until they are written again.

## What is NOT done, and why
- The heard observation's turn is read from the record's field `turn` (NAMES[tag]: `tag` has not published its
  Record shape yet); one line to change when it does.
- A pack's own plain table is read with the view's `scan_range` (Memory's `read_rows` gives none of its rows).
- Keys not declared until code reads them: `resolve.rungs` (the order of `rungs::decide`), `resolve.vector.margin`
  (50 thousandths, old `linker.vector.margin` 0.05) with ENTRES-N2, `resolve.recheck.open_asks` (64) and
  `resolve.recheck.retry` (3600 s; unreadable: 86,400 s) with G9. The kind `resolve.hint` waits for G9 (no answer, no
  hint). `resolve.recheck.every` is one day from the install, not "at night" (ENTRES-N3).
- The sound rung (G11), the archived lookup and its restore through `memory.restore` (G11, G129), the role rung's
  edges and the speaker links (NAMES[talk]: the author of a message), a message after the first (NAMES[talk]).
- The vector floor of the old rung (the vault's evidence floor for a person) has no key in the brief:
  `rank_by_vector` takes it as an argument.
- The import lookup (`ingest/`) is not started. The brief declares no verb for it. Its candidates need G11 and the
  provider reliability claims of `claim-extraction` (no names published). Its bands today: 0.50, 0.70 and 0.90 (old
  `gate/entity_resolution_bands.rs`).
- DOUBT of the brief, a limit: a link stays on the machine that made it; a binding settled on one machine is known on
  another only when the entity put travels and the lookup there finds it.

## Names others lean on
`NAMES.md` in the job folder: `resolve.need` (a sender goes ahead only on `Need::Settled`), the kind `resolve.link`
(its key and `Link` form), `resolve.read` (`Turns` or `Entity`).
