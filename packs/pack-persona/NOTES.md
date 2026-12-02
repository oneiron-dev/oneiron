# pack-persona: notes after the third mend run

`cargo check -p pack-persona` after a one-line edit: 0.29 s (0.32 s the run before). `cargo test -p pack-persona`:
1.63 s (47 tests: 21 of the pure parts and the declaration, 26 in a real vault).
Lines of Rust: 2,745 in the crate by `tools/check_budget.py`. Measured with `tools/crate_seconds.sh pack-persona` on the
builders' machine while other builds ran.

The pack puts a subject into words for one reader: an agent's standing block, how a person wants to be spoken to, and a
person's card. Every write goes through one move of Memory's; every read decodes the claims the act's view gives, at
the place of the act.

## The gate (the pack brief, section 6)

| # | Sentence | State | Test or need |
| --- | --- | --- | --- |
| 1 | stated over observed; after a retract the observed stands | PART | `a_stated_value_stands_over_an_observed_one_and_after_its_retract_the_observed_one_stands_once_it_is_live`. PASSED: the stated value stands over the observed one, whatever their moments; when the agent observed FIRST (it went ahead), the observed value stands again after the person's retract. NOT PASSED as written, in the sentence's own order: an agent's value that differs from the person's word is HELD by Memory beside it, and the person's retract does not release it; it stands from the person's accept on. Releasing it at the retract is a ruling, not a mend (LEAD.md) |
| 2 | an agent's own standing claim waits; its own accept refused; the Owner's accept shows it; the Owner's set shows at once | PASSED | `an_agents_own_standing_claim_waits_its_own_accept_is_refused_and_an_owners_accept_shows_it`: the agent is given `persona.standing.accept` by hand and its accept is refused by Memory, `memory.model_over_person` |
| 3 | a proposed style leaves the acting value until the person accepts | PART | PASSED: `a_proposed_style_leaves_the_acting_value_unchanged_until_the_person_accepts_it` (an agent proposes about a person with a value), `a_style_a_pack_proposed_acts_from_the_persons_accept_on_and_not_before` (a pack's job under its own Grant proposes about a person with no value yet). NOT PASSED: a pack's proposal about a person who HAS a value (P2-ENTITY-WITHHELD); the door as it stands today: `a_packs_proposal_about_a_person_with_a_value_is_refused_before_it_is_drafted_and_stores_nothing` (`gate.stale` on `memory.entity`) |
| 4 | a guest's room: a claim of a world the guest may not see is in neither the words nor the sources | PASSED, against the real board | `the_section_for_a_room_with_a_guest_holds_no_claim_of_a_world_the_guest_may_not_see`. VIEWS-N8 (the board is not given a filler's row of a table with a reader rule) does not reach it: the section's rows are Memory's claims, judged by the reader's scope, and the test reads them in the real board's frame |
| 5 | preview, a source changes, export refused as stale; a struck row in neither rendering | PASSED | `an_export_after_a_source_changed_is_refused_as_stale_and_a_struck_row_is_in_neither_rendering`, `a_struck_row_and_a_struck_identity_line_leave_no_word_in_the_kept_record_or_its_reads` (the stored bytes and the get as the Owner and as a Member). A changed NAME as the change: on the rule only, `a_name_changed_between_preview_and_export_is_another_stamp` (CARD-1) |
| 6 | a Member's export of another Member's card waits for that Member's own yes | NOT PASSED | G116. Today such an export is refused `persona.not_the_subject`; it does not wait |
| 7 | close, reopen, a tick owes nothing; a replay of an export writes no second record | PASSED | `after_a_close_and_a_reopen_the_claim_stands_and_a_tick_owes_nothing`, `a_replay_of_an_export_answers_the_first_result_and_writes_no_second_record` |
| 8 | an erase of a source seals the card; an erase of the person reaches their preferences and cards | PART | first part PASSED for other readers: `an_erase_of_a_source_seals_the_kept_card`. The Owner does not open the sealed card through `persona.snapshot.get` (SEALED-OPEN). Second part NOT PASSED: P1-CLAIM (three rows: the Claim, its Entity, the card's Record) |
| 9 | the losses | PART | (a) a secret leaving, both keys off: PASSED on the rule (`with_both_risky_keys_off_no_claim_of_the_restricted_band_or_above_enters`, `the_top_band_key_alone_admits_no_restricted_claim_and_an_unclear_band_never_enters`); NOT PROVED in a vault: no verb of this pack states a claim above the private band. The live Owner is now read from the core (landing 31). An unstamped claim reads band 2 (BAND-UNSTAMPED). (b) a Member cannot set either key, the Owner can: PASSED, `a_member_cannot_set_either_risky_key_and_the_owner_can`. (c) money: the pack declares no port out and no request and calls no model. (d) the owner locked out: PASSED, `a_reserve_larger_than_a_session_is_cut_and_refuses_no_turn` |

Through the base host: 2, 3 (but a pack's proposal about a person with a value), 4, 5, 7, 9 (b) and (d), and the first
part of 8 for other readers. Waiting: 3 for a pack and a person with a value (P2-ENTITY-WITHHELD), 6 (G116), 8's
second part (P1-CLAIM) and the Owner's side of its first (SEALED-OPEN), 9 (a) in a vault (no claim above the private
band is written by any verb of the pack), 1 in its own order (a ruling).

The four doors every pack owes: installed and used with no step by hand
(`the_pack_installed_by_the_cores_verb_states_a_persons_own_word_as_a_live_claim`, `a_members_own_word_about_themselves_lands_with_no_ask`);
close, reopen and tick (`after_a_close_and_a_reopen_the_claim_stands_and_a_tick_owes_nothing`); a second reader who
must not see or write does not (`a_person_without_the_power_and_a_member_of_another_world_cannot_state_a_preference`,
`a_reader_who_is_not_the_blocks_own_agent_is_refused_the_standing_block`,
`a_member_who_states_another_members_preference_is_refused_and_writes_nothing`); an erase with the body switched off
(`the_owners_erase_of_a_claim_with_the_pack_switched_off_leaves_no_row_holding_its_words`).
Also: `a_language_tag_past_its_bound_is_refused_and_writes_nothing`, `a_standing_proposal_about_anyone_but_the_caller_is_refused`,
`a_second_value_for_the_same_person_lands_beside_the_first`, `an_agents_standing_claims_at_two_worlds_land_each_at_its_world`,
`with_no_name_or_no_reserve_the_standing_block_is_empty_and_refuses_no_turn`,
`a_section_request_and_a_section_answer_are_byte_for_byte_the_boards_forms`,
`a_card_for_a_contact_is_refused_as_not_built_and_none_is_kept`,
`a_cut_never_drops_an_owners_stated_value_while_an_accepted_proposal_of_an_agent_stays`.

In three tests the Owner gives a role or a power with the core's own verb, as he would in a vault: the agent of sentence
2 the delegate's role and `persona.standing.accept`, the miner of sentence 3 the power `persona.expression.propose` (no
preset holds it). The pack of sentence 3 (a fixture in `tests/real_vault/proposing_pack.rs`, of the kind of
`proofs_host::calling_pack`) asks its powers at install, and the Owner's row "reversible work never asks" lets its job
run. An agent's write is held for a person's confirm; the tests drive it to its end with the Owner's yes.

## What the core lacks (CORE-CHANGE-REQUESTS.md)

- P1-CLAIM: three rows about a person do not go with that person's erase: the Claim, its Entity, the card's Record.
  The landed `goes_with` reaches only a row keyed under the person's id or one naming the person's row as a source;
  Memory keys all three, and naming the person's row as a source refuses a member's own write
  (`memory.source_not_shown`). Nothing of a way round is in the code.
- CARD-1: a body is not told the label People holds for a person; the identity line names the person by a short id.
  Whether the person is a live Owner is now told (landing 31, `CoreCalls::owners`) and the clamp reads it.
- BAND-UNSTAMPED: a claim nobody stamped a band on reads band 2 (`level::SENSITIVE`) and enters a card by default; the
  core gives no way to tell it from a claim stamped 2. No rule changed for it.
- CONTACT-SCOPE: no declared read answers a contact's Scope to a body (not Memory's contact row; `trusted-contact`'s
  `trust.list` answers relations only). Until one does, a card for a contact is refused.
- SEALED-OPEN: `persona.snapshot.get` run for the Owner is not shown a card sealed by the erase of its source.
- P2-ENTITY-WITHHELD: a pack's job proposing about a person who has a value is refused `gate.stale` on `memory.entity`.
  The job's view does not give her entity (her own act wrote it at the private band), so Memory's move puts it again
  expecting its key absent; `state_claim` refuses a subject not shown. The pack cannot state the claim beside it.
- G116 (the brief's): an act that names the person it is about and waits for that person's own yes.
- Token counting for a pack: filed by the lead for this pack and the board. Until then the rule below.
- C1, A1, R1, W1 are answered and built on; P1 is answered for a row a pack keys itself.

## The rules a reader should know

- THE TOKEN COUNT (`standing::tokens`): one token for every character outside ASCII and one for every four bytes of
  ASCII, rounded up. It names no tokenizer; it is replaced when the core counts tokens for a pack.
- WHO WRITES: the act's proved writer, from the Gate's door (`MemoryCalls::writer`): its id and its class. A person
  states; an agent observes, or generates what it says about itself; anything else (a pack under its own Grant, a
  machine) is labelled a tool's output and Memory holds it. A person who is not the subject neither states nor proposes
  a preference about another (`persona.not_the_subject`): a person's claim is approved at birth.
- THE STATE A WRITE ANSWERS is read from the claim Memory's move drafted (approved: `Live`; else `Proposed`, and the
  receipt ends in `persona.proposed`).
- WHICH VALUE STANDS: stated over observed over inferred, then the later `from`, then the later learned, then the
  larger key. CHOICE[persona-accepted-proposal]: a claim a model or a pack wrote that waited is live only by a person's
  accept; from that moment it ranks as the person's word and is answered `inferred`, whoever proposed it (a pack's
  tool output included). An unaccepted one never acts. "Accepted" is told by the Gate's stamp of the row (another than
  the writer stamped it).
- THE STANDING BLOCK'S ORDER (`standing::rank`): old `standing.rs` line 402 ranked by the claim's `salience`, a number
  the writer set on the old claim, then by id, and cut the least salient first. The core's claim holds no salience.
  CHOICE[persona-standing-order] (lead 2's ruling): a person's own statement before an accepted proposal, then the newer
  `believed.from`, then the key; the cut drops from the end.
- THE CLAMP, the old rule exactly: an unclear band never enters (`None`); the restricted band and every band above enter
  only a card whose Owner decided the call (`cx.actor_is_owner(&core.owners()?)` and no other body called the verb)
  with `persona.snapshot.restricted` on. CHOICE[persona-top-band]: the
  new key only narrows: a band above the restricted one needs it on as well.
- A STRUCK ROW in the kept card keeps its claim's key and predicate only, no value and no sources (old `types.rs` 143 to
  144); a struck identity line (named by `card::identity_key(subject)` in `strike`) is kept and rendered as
  `(identity struck)` (old `types.rs` 47 to 50). Neither rendering, no field of the record, no `rows[].value` of the get
  and no receipt holds a struck word.
- A CARD FOR A CONTACT is refused, preview and export, `persona.contact_card_not_built`, until a read answers that
  contact's Scope (CONTACT-SCOPE): a card that says it is for a contact and was narrowed by nothing must not exist.
- THE STAMP binds a schema version, the person, the identity line as rendered, whom the card is for, the stale age, and
  every row as four parts (table, key, version, strike).
- THE GRANT THE PACK ASKS FOR ITSELF: the brief says "none". By the chief's ruling of 2 December it asks its entry's
  power `persona.board_section` and the core's `memory.read`: the filler's entry reads the room's expression claims
  under the pack's own power narrowed by the caller's audience. Not tried without `memory.read`.

## Where each piece stands

| Piece (brief, section 3) | Old lines | New lines | State |
| --- | --- | --- | --- |
| The declaration (REWRITE): `PS/types.rs`, `mod.rs`, `setting_keys.rs`, `tables.rs`, `codec.rs` | 288 | 590 (`lib.rs` 129, `declaration.rs` 109, `forms.rs` 352, of which the board's forms spelt again 85) | DONE but `persona.snapshot.edit`, which is not declared |
| The standing block (PORT): `PS/standing.rs`, server `context_board/standing.rs` | 734 | 70 (`standing.rs`) + the compile in `body/mod.rs` + the shared writes | DONE: propose, set, accept, compile, the order (salience replaced by the ruling's order) |
| The card's clamp, strikes and stamp (PORT): `PS/compile.rs` | 782 | 206 (`card.rs`, with the renderings) + 156 (`body/cards.rs`) | PART: the rules; in a vault a card holds the expression values that stand. No row about a third person, no relation, no claim of another pack reaches it |
| Preview, export, renderings (PORT): `PS/export.rs`, `export_omit.rs`, `copy.rs` | 839 | (in `card.rs` and `body/cards.rs`) | PART: preview, export with the stale check, get with both renderings and the stale hint, struck rows and identity kept as ids and a placeholder. Not built: edit; a card for a contact (refused) |
| Expression preferences (PORT): `claim/expression_preference.rs` | 683 | 144 (`expression.rs`) + 176 (`body/writes.rs`) + 67 (`body/claims.rs`) | DONE: set, propose, accept, retract, get |
| The filler's entry of `board.section` | none | (in `body/mod.rs`, 193 with the compile and the dispatch) | DONE against the real board |
| One door per kind of caller (DROP) | 873 | 0 | the invariant kept: the writer is the proved caller |
| Tests (`PS/tests.rs`, cases) | 1,006 | 1,046 | the pure parts; the vault doors above |

Code that stands for the 3,326 old lines of the five ported and rewritten pieces: 1,602 lines.

Rules ported, by old file and line: the order of precedence (`expression_preference.rs` 56 to 85), the refusal of a later
`valid_from` (113 to 121), the language tag and the style token (`predicate_validators.rs` 16 to 60), the block's name
(`standing.rs` 90 to 93), the block for its own agent alone (346 to 347), the live claims of that agent in that world
(370 to 383), the ranking and the cut of the least salient first (402 to 425, salience replaced as above), the clamp
(`compile.rs` 24 to 34, the live Owner told by the core), a card is of a person (327 to 329), third-person rows struck by
default (515 to 540), the fingerprint (136 to 172), one line per row (255 to 285), the code span (287 to 303), struck
rows as ids and the struck identity placeholder (`types.rs` 47 to 50, 143 to 144; `export.rs` 176 to 183). Dropped by
the brief's design choice 6: the refusal when the reserve does not fit the session (`standing.rs` 348 to 349). Changed
from the old code: `expression_preference.rs` 90 to 110 refused a write that would wait; here Memory holds it and the
person accepts it (the brief's sentences 1 and 3 ask for the proposal).

## What stays after an erase

- The Owner's erase of a claim, with the pack switched off, leaves no row holding its words (the door above).
- A kept card is one record, written from every claim a row of it holds: the erase of such a claim seals the card from
  other readers (proved for a member); the Owner is not shown it through `persona.snapshot.get` either (SEALED-OPEN).
  The sealed record still holds the words of its rows that were not struck (not read back).
- AFTER THE ERASE OF A PERSON, today, row by row (read from the code; P1-CLAIM): (1) every Claim of `persona.expression`
  and `persona.standing` about them stays (table `memory.claim`: predicate, value, sources); (2) the Entity
  `persona.subject` of each place they were written at stays (table `memory.entity`: the person's id, no word); (3)
  every kept card of theirs stays (table `memory.record`, kind `persona.snapshot`: the person's id, the identity line,
  the values of the rows not struck, the keys and predicates of the struck rows, the rendering without refs); (4) the
  Gate's kept answers of their writes and exports (keys, states and stamps, no word).
- A write's kept answer holds a key and a state; an export's a key and a stamp. Never a word.

## What is NOT done

1. `persona.snapshot.edit` (a new record of a kept card with other strikes). Its name and forms stand; it is not
   declared and no preset holds it.
2. Sentence 6 (G116), the second part of sentence 8 (P1-CLAIM) and the Owner's side of its first (SEALED-OPEN), the
   vault proof of 9 (a), and sentence 1 in its own order (a ruling).
3. A card for a contact: refused until CONTACT-SCOPE.
4. The standing block "narrowed to the audience named": left to the view the Gate gives the read; no test.
5. A pack's proposal about a person who already has a value at that place: refused `gate.stale` on `memory.entity`,
   the core's (P2-ENTITY-WITHHELD); a vault test proves the refusal as it stands today.
6. The card's record is written at the private band whatever the highest band of its rows: no test can be red before
   it through the base host while every claim is written private, and Memory reads a row written from sources at the
   higher band.

## The names other packs lean on

`NAMES.md` in the job folder of this run is the whole page. No form changed. A caller meets three new things: a card
for a contact is refused `persona.contact_card_not_built`; a struck row in a kept card answers its key and predicate
with an empty value and no sources; the identity line is struck by `card::identity_key(subject)` in `strike`. A person
proposing a preference about another is refused `persona.not_the_subject`; a pack's accepted proposal acts and is
answered `inferred`. The standing block is ordered by whose word, then by moment, then by key.
