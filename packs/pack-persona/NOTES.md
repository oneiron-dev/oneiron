# pack-persona: notes after the mend run

`cargo check -p pack-persona` after a one-line edit: 0.45 to 0.58 s. `cargo test -p pack-persona`: 3.7 to 4.2 s (40 tests: 18 of
the pure parts and the declaration, 22 in a real vault). Lines of Rust: 1,546 of code and 869 of tests (2,415 in all).
Measured with `tools/crate_seconds.sh pack-persona`, twice, on the builders' machine while other builds ran.

The pack puts a subject into words for one reader: an agent's standing block, how a person wants to be spoken to, and a
person's card. Every write goes through one move of Memory's; every read decodes the claims the act's view gives, at
the place of the act.

## The gate (the pack brief, section 6)

| # | Sentence | State | Test or need |
| --- | --- | --- | --- |
| 1 | stated over observed; after a retract the observed stands | PART | `a_stated_value_stands_over_an_observed_one_and_after_its_retract_the_observed_one_stands_once_it_is_live`. PASSED: the stated value stands over the observed one, whatever their moments; when the agent observed FIRST (it went ahead), the observed value stands again after the person's retract. NOT PASSED as written, in the sentence's own order: an agent's value that differs from the person's word is HELD by Memory beside it, and the person's retract does not release it; it stands from the person's accept on. Releasing it at the retract is a ruling, not a mend (LEAD.md) |
| 2 | an agent's own standing claim waits; its own accept refused; the Owner's accept shows it; the Owner's set shows at once | PASSED | `an_agents_own_standing_claim_waits_its_own_accept_is_refused_and_an_owners_accept_shows_it` |
| 3 | a proposed style leaves the acting value until the person accepts | PASSED | `a_proposed_style_leaves_the_acting_value_unchanged_until_the_person_accepts_it` |
| 4 | a guest's room: a claim of a world the guest may not see is in neither the words nor the sources | PASSED, against the real board | `the_section_for_a_room_with_a_guest_holds_no_claim_of_a_world_the_guest_may_not_see` (the board builds the guest's frame and calls this pack's entry). Tried once without the body's own place filter: it passes on the view alone |
| 5 | preview, a source changes, export refused as stale; a struck row in neither rendering | PASSED | `an_export_after_a_source_changed_is_refused_as_stale_and_a_struck_row_is_in_neither_rendering` (the change: another value stands for a predicate). A changed NAME as the change: on the rule only, `a_name_changed_between_preview_and_export_is_another_stamp` (CARD-1) |
| 6 | a Member's export of another Member's card waits for that Member's own yes | NOT PASSED | G116. Today such an export is refused `persona.not_the_subject`; it does not wait |
| 7 | close, reopen, a tick owes nothing; a replay of an export writes no second record | PASSED | `after_a_close_and_a_reopen_the_claim_stands_and_a_tick_owes_nothing`, `a_replay_of_an_export_answers_the_first_result_and_writes_no_second_record` |
| 8 | an erase of a source seals the card; an erase of the person reaches their preferences and cards | PART | first part PASSED: `an_erase_of_a_source_seals_the_kept_card` (a member who read the card is shown none after the erase). Second part NOT PASSED: P1-CLAIM |
| 9 | the losses | PART | (a) a secret leaving, both keys off: PASSED on the rule (`with_both_risky_keys_off_no_claim_of_the_restricted_band_or_above_enters`, `the_top_band_key_alone_admits_no_restricted_claim_and_an_unclear_band_never_enters`); NOT PROVED in a vault: no verb of this pack states a claim above the private band, so a vault holds none to leave out, and the clamp reads "no live Owner" until CARD-1. (b) a Member cannot set either key, the Owner can: PASSED, `a_member_cannot_set_either_risky_key_and_the_owner_can`, the value in force read after each step. (c) money: the pack declares no port out and no request and calls no model. (d) the owner locked out: PASSED, `a_reserve_larger_than_a_session_is_cut_and_refuses_no_turn`, with both keys set |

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
`a_section_request_and_a_section_answer_are_byte_for_byte_the_boards_forms`.

In two tests the Owner gives a role or a power with the core's own verb, as he would in a vault: the agent of sentence
2 the delegate's role, the miner of sentence 3 the power `persona.expression.propose` (no preset holds it). An agent's
write is held for a person's confirm; the tests drive it to its end with the Owner's yes.

## What the core lacks (CORE-CHANGE-REQUESTS.md)

- P1-CLAIM: a Claim about a person does not go with that person's erase. Tried: the kinds declared `goes_with`
  `people.person` and every write named the person's row as a source. A member's and an agent's own write then
  refused `memory.source_not_shown` (a member is not shown the row of a person), and the guest's frame of sentence 4
  held no section. Taken out again; nothing of it is in the code.
- CARD-1: a body is not told whether a person is a live Owner, nor the label People holds for them. Until then the
  clamp reads "no live Owner" (no claim of the restricted band or above enters a card, whatever the two keys say) and
  the identity line names the person by a short id.
- G116 (the brief's): an act that names the person it is about and waits for that person's own yes.
- Token counting for a pack: filed by the lead for this pack and the board. Until then the rule below.
- C1, A1, R1, W1 are answered and built on; P1 is answered for a row a pack keys itself.

## The rules a reader should know

- THE TOKEN COUNT (`standing::tokens`): one token for every character outside ASCII and one for every four bytes of
  ASCII, rounded up. It is made not to count too few: a block cut by it is inside its reserve by this count. It names
  no tokenizer; it is replaced when the core counts tokens for a pack.
- WHO WRITES: the act's proved writer, from the Gate's door (`MemoryCalls::writer`): its id and its class. A person
  states; an agent observes, or generates what it says about itself; anything else is labelled a tool's output and
  Memory holds it. A person who is not the subject does not write a preference about another (`persona.not_the_subject`).
- THE STATE A WRITE ANSWERS is read from the claim Memory's move drafted (approved: `Live`; else `Proposed`, and the
  receipt ends in `persona.proposed`).
- WHICH VALUE STANDS: stated over observed over inferred, then the later `from`, then the later learned, then the
  larger key. CHOICE[persona-accepted-proposal]: a claim a model wrote that waited is live only by a person's accept;
  from that moment it ranks as the person's word. It is told by the Gate's stamp of the row (another than the writer
  stamped it), never by a moment the claim says.
- THE CLAMP, the old rule exactly: an unclear band never enters (`None`; the unstamped band is a band); the restricted
  band and every band above enter only a card of a live Owner with `persona.snapshot.restricted` on.
  CHOICE[persona-top-band]: the new key only narrows: a band above the restricted one needs it on as well.
- THE STAMP binds a schema version, the person, the identity line, whom the card is for, the stale age, and every row
  as four parts (table, key, version, strike).
- THE STANDING BLOCK is compiled for its own agent alone, from the claims at the place of the call (one agent in one
  world), in the order of their keys: the core's claim holds no salience to rank by.
- THE GRANT THE PACK ASKS FOR ITSELF: the brief says "none". By the chief's ruling of 2 December it asks its entry's
  power `persona.board_section` and the core's `memory.read`: the filler's entry reads the room's expression claims,
  rows of Memory's, under the pack's own power narrowed by the caller's audience. Not tried without `memory.read`.

## Where each piece stands

| Piece (brief, section 3) | Old lines | New lines | State |
| --- | --- | --- | --- |
| The declaration (REWRITE): `PS/types.rs`, `mod.rs`, `setting_keys.rs`, `tables.rs`, `codec.rs` | 288 | 586 (`lib.rs` 125, `declaration.rs` 109, `forms.rs` 352, of which the board's forms spelt again 85) | DONE but `persona.snapshot.edit`, which is not declared |
| The standing block (PORT): `PS/standing.rs`, server `context_board/standing.rs` | 734 | 48 (`standing.rs`) + the compile in `body/mod.rs` + the shared writes | DONE: propose, set, accept, compile. Not carried: the ranking by salience |
| The card's clamp, strikes and stamp (PORT): `PS/compile.rs` | 782 | 188 (`card.rs`, with the renderings) + 147 (`body/cards.rs`) | PART: the rules; in a vault a card holds the expression values that stand. No row about a third person, no relation, no claim of another pack reaches it |
| Preview, export, renderings (PORT): `PS/export.rs`, `export_omit.rs`, `copy.rs` | 839 | (in `card.rs` and `body/cards.rs`) | PART: preview, export with the stale check, get with both renderings and the stale hint. Not built: edit; the narrowing to a contact's Scope |
| Expression preferences (PORT): `claim/expression_preference.rs` | 683 | 153 (`expression.rs`) + 173 (`body/writes.rs`) + 67 (`body/claims.rs`) | DONE: set, propose, accept, retract, get |
| The filler's entry of `board.section` | none | (in `body/mod.rs`, 184 with the compile and the dispatch) | DONE against the real board |
| One door per kind of caller (DROP) | 873 | 0 | the invariant kept: the writer is the proved caller |
| Tests (`PS/tests.rs`, cases) | 1,006 | 869 | the pure parts; the vault doors above |

Code that stands for the 3,326 old lines of the five ported and rewritten pieces: 1,546 lines.

Rules ported, by old file and line: the order of precedence (`expression_preference.rs` 56 to 85), the refusal of a later
`valid_from` (113 to 121), the language tag and the style token (`predicate_validators.rs` 16 to 60), the block's name
(`standing.rs` 90 to 93), the block for its own agent alone (346 to 347), the live claims of that agent in that world
(370 to 383: approved, believed, holding now), the whole-claim cut (412 to 425), the clamp (`compile.rs` 24 to 34), a
card is of a person (327 to 329), third-person rows struck by default (515 to 540), the fingerprint (136 to 172), one
line per row (255 to 285), the code span (287 to 303). Dropped by the brief's design choice 6: the refusal when the
reserve does not fit the session (`standing.rs` 348 to 349). Changed from the old code: `expression_preference.rs` 90
to 110 refused a write that would wait ("this family does not park"); here Memory holds it and the person accepts it
(the brief's sentences 1 and 3 ask for the proposal).

## What stays after an erase

- The Owner's erase of a claim, with the pack switched off, leaves no row holding its words (the door above).
- A kept card is one record, written from every claim a row of it holds: the erase of such a claim seals the card from
  other readers (proved for a member). Whether the sealed record still holds the words was NOT read back; by the
  brief's ruling (e) the Owner opens a sealed card.
- The entity `persona.subject` holds the id of the person or agent (its origin and one field) and no word. It and the
  claims about it do NOT go with the erase of that person (P1-CLAIM).
- A write's kept answer holds a key and a state; an export's a key and a stamp. Never a word.

## What is NOT done

1. `persona.snapshot.edit` (a new record of a kept card with other strikes). Its name and forms stand; it is not
   declared and no preset holds it.
2. Sentence 6 (G116), the second part of sentence 8 (P1-CLAIM), the vault proof of 9 (a) and the live Owner's
   restricted band (CARD-1), and sentence 1 in its own order (a ruling).
3. A card for a contact: `for_contact` is bound by the stamp and stored; the rows are not narrowed to that contact's
   Scope by any code of this pack, and no test proves what the Gate's audience does for it.
4. The standing block "narrowed to the audience named": left to the view the Gate gives the read; no test.
5. A member's export driven to its end (the Owner's is); a refusal of a card previewed by another than its person is
   in the code (`persona.not_the_subject`) with no test of its own.
6. Not checked: whether a verb of the core can state a claim of this pack's kinds at another band or for another
   subject than the pack's own verbs allow (the old rule: the generic claim verbs do not write this family).

## The names other packs lean on

The forms of the first build stand unchanged (the job folder's `NAMES.md` has the changes of this run written out).
Two things a caller meets that it did not before:
- `persona.standing.compile` refuses a caller who is not `StandingCompileArgs::agent` (`persona.not_the_subject`): the
  pack that reads the block at the start of a session calls it as that agent.
- A claim is about a person or agent AT A PLACE: `persona.expression.get` and `persona.standing.compile` read at the
  place of the call and give what was stated at that place.
New verbs: `persona.standing.accept` (`StandingRef { claim: RowKey }` → `StandingWritten`), `persona.expression.accept`
(`ExpressionRef { claim: RowKey }` → `ExpressionWritten`). New word: `persona.not_the_subject`; gone: `persona.not_built`.
The pack fills `board.section` (`board.section.fill`) with the entry `persona.board_section`: one typed row for each
value that stands of each person the reader is shown at the place (cells `person`, then `language`, `register`,
`formality` or `style`, then `said_by`); the row's key is the claim. It offers no port and hears nothing.
