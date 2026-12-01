# pack-persona: notes of the first build

`cargo check -p pack-persona` after a one-line edit: 0.24 to 0.29 s (0.51 to 0.82 s in a later run under heavier load). `cargo test -p pack-persona`: 1.5 to 1.7 s (3.4 to 4.4 s under that load; 27 tests).
Lines of Rust: 1,152 of code and 491 of tests (1,643 in all). Measured with `tools/crate_seconds.sh pack-persona`, three
times, on the builders' machine while other builds ran.

The pack puts a subject into words for one reader: an agent's standing block, how a person wants to be spoken to, and a
person's card. This first build holds the whole declaration and every name other packs lean on, the writes of both claim
kinds through Memory's move, every pure rule of the old code with properties, and the doors every pack owes. EVERY READ
of the pack waits for the core: a pack cannot decode a claim of Memory's (need C1), so `get`, the standing block with a
name, the card and the board's section are not built.

## The gate (the pack brief, section 6)

| # | Sentence | State | Test or need |
| --- | --- | --- | --- |
| 1 | stated over observed; after a retract the observed stands | NOT PASSED | C1 (the read), R1 (the retract), W1 (the writer class). The rule: `a_stated_value_stands_over_an_observed_one_and_that_over_an_inferred_one` (property) |
| 2 | an agent's own standing claim waits; its own accept refused; the Owner's accept shows it; the Owner's set shows at once | NOT PASSED | A1 (no accept of a held claim exists), C1 (the compile reads), W1, G99 |
| 3 | a proposed style leaves the acting value until the person accepts | NOT PASSED | A1, C1, W1 |
| 4 | a guest's room: a claim of a world the guest may not see is in neither the words nor the sources | NOT PASSED | C1 (the filler's entry reads the request and refuses: the board leaves the section out) |
| 5 | preview, a source changes, export refused as stale; a struck row in neither rendering | NOT PASSED | C1 (the preview reads the claims). The rules: `a_struck_row_is_in_neither_rendering_and_a_changed_source_is_a_new_stamp` (property) |
| 6 | a Member's export of another Member's card waits for that Member's own yes | NOT PASSED | C1, G116 |
| 7 | close, reopen, a tick owes nothing; a replay of an export writes no second record | NOT PASSED | C1 (no export). The door: `after_a_close_and_a_reopen_the_claim_stands_and_a_tick_owes_nothing` |
| 8 | an erase of a source seals the card; an erase of the person reaches their preferences and cards | NOT PASSED | the source half: C1 (a card is written only by export, which compiles from claims a pack cannot read; no card can stand to be sealed). The person half: P1 (nothing erases a pack's rows with a person) |
| 9 | the losses | NOT PASSED as a whole | (a) a secret leaving, both keys off: the rule `with_both_risky_keys_off_no_claim_of_the_restricted_band_or_above_enters` (property); in a preview: C1. (b) a Member cannot set either key, the Owner can: PASSED, `a_member_cannot_set_either_risky_key_and_the_owner_can` (the member holds `setting.set` and changes a normal key; both risky keys refuse `setting.risky_needs_owner`, naming the key). (c) money: the pack declares no port and no request and calls no verb. (d) the owner locked out: PASSED for the default, `with_no_name_or_no_reserve_the_standing_block_is_empty_and_refuses_no_turn`; a named block's cut is the property `a_reserve_larger_than_the_session_is_cut_to_it` and `whole_claims_are_cut_from_the_end_until_the_block_fits`; in a vault: C1 |

The four doors every pack owes: installed and used with no step by hand
(`the_pack_installed_by_the_cores_verb_states_a_persons_own_word_as_a_live_claim`, `a_members_own_word_about_themselves_lands_with_no_ask`);
close, reopen and tick (`after_a_close_and_a_reopen_the_claim_stands_and_a_tick_owes_nothing`); a second reader who
must not see (here: must not write) does not (`a_person_without_the_power_and_a_member_of_another_world_cannot_state_a_preference`);
an erase with the body switched off (`the_owners_erase_of_a_claim_with_the_pack_switched_off_leaves_no_row_holding_its_words`).
Also: `a_language_tag_past_its_bound_is_refused_and_writes_nothing`, `a_standing_proposal_about_anyone_but_the_caller_is_refused`,
`a_second_value_for_the_same_person_lands_beside_the_first`, `an_agents_standing_claims_at_two_worlds_land_each_at_its_world`.

## What the core lacks (CORE-CHANGE-REQUESTS.md)

- C1: a pack cannot read a claim (`ClaimBody`, its approval and belief states, `claim_key`, `entity_key` are core-memory's
  alone). Every read of this pack stops here. NO table of the pack's own mirrors a claim in its place (the lead's rule).
- W1: a body is not told whether its caller is a person or an agent (`ActContext.actor` is a `Holder`), and builds the
  `Writer` itself; the commit checks the writer's id, not its class. Memory's birth rule and ME-2 read the class. Until
  W1, `body/writes.rs` `stance()` takes the class from the verb (propose: an agent; set by the subject: a person; set
  about another: an agent observing). That is the verb's word, not a proved fact: an Owner calling `standing.propose`
  about himself is written as an agent. Built that way and filed, never as a fact.
- A1: no move or verb accepts a claim held for approval (`core_memory::accept_claim` is reached by nothing).
- R1: no move withdraws a claim of the body's own kind by its key (the core verb `memory.withdraw_claim` takes
  `ClaimRef { subject, id }`, which a pack can make only by copying `claim_key`'s layout).
- P1: nothing erases a pack's rows with a person.
- Known by id in the brief: G99 (a claim's stake declared with the kind), G116, G137 (the ranking stays in the body),
  G80 (the standing keys sit at the vault and the project), G1 (`board.section` is filled by one named pack per frame).
- The brief's MARK need is met: `KeyDecl::risky()` exists and both keys carry it.

## Where each piece stands

| Piece (brief, section 3) | Old lines | New lines | State |
| --- | --- | --- | --- |
| The declaration (REWRITE): `PS/types.rs`, `mod.rs`, `setting_keys.rs`, `tables.rs`, `codec.rs` | 288 | 572 (`lib.rs` 119, `declaration.rs` 108, `forms.rs` 345, of which the board's forms spelt again 85) | DONE |
| The standing block (PORT): `PS/standing.rs`, server `context_board/standing.rs` | 734 | 44 (`standing.rs`) + 18 (compile body) + the shared writes | PART: the writes, the rules, "no name or no reserve: no block"; the compile of a named block waits for C1 |
| The card's clamp, strikes and stamp (PORT): `PS/compile.rs` | 782 | 159 (`card.rs`, with the renderings below) | PART: the rules; the read of the candidates waits for C1 |
| Preview, export, renderings (PORT): `PS/export.rs`, `export_omit.rs`, `copy.rs` | 839 | (in `card.rs`) | PART: the renderings, the copy line, the stale hint; the verbs wait for C1 |
| Expression preferences (PORT): `claim/expression_preference.rs` | 683 | 153 (`expression.rs`) + 132 (`body/writes.rs`, shared with standing) | PART: set and propose, the bounds, the order; get and retract wait for C1 and R1 |
| One door per kind of caller (DROP) | 873 | 0 | the invariant kept: the writer is the proved caller (`the_pack_installed_by_the_cores_verb_...` asserts the stamp's `who`) |
| Tests (`PS/tests.rs`, cases) | 1,006 | 491 | the pure parts; the vault doors above |

Rules ported, by old file and line: the order of precedence (`expression_preference.rs` 56 to 85), the refusal of a later
`valid_from` (113 to 121), the language tag and the style token (`predicate_validators.rs` 16 to 60, as properties), the
block's name (`standing.rs` 90 to 93), the whole-claim cut (412 to 425), the clamp (`compile.rs` 24 to 34), third-person
rows struck by default (515 to 540), the fingerprint over every row and strike (136 to 172), one line per row (255 to
285), the code span (287 to 303). Dropped by the brief's design choice 6: the refusal when the reserve does not fit the
session (`standing.rs` 346 to 350). Dropped with C1, to be written when a claim can be read: the filter of live claims
(`standing.rs` 370 to 383: approved, active, not stale, critical confirm settled), the salience order (395 to 400).
NOT carried and a point for the lead: the old block was compiled only for its own agent (346 to 347).

## Choices

- CHOICE[persona-top-band]: the restricted band (3) enters for a live Owner with `persona.snapshot.restricted` on; any band
  above it, and a band no table names, only with `persona.snapshot.top_band` on; both keys RISKY and off.
- CHOICE[persona-token-count]: a pack names no tokenizer: four bytes a token, rounded up, for the block's cut.
- CHOICE[persona-4], CHOICE[persona-5] as the brief rules them (`body/writes.rs`).
- `persona.expression.set` is declared undo `Unstated`, not the brief's `ByVerb(persona.expression.retract)`, until R1:
  a retract that cannot run undoes nothing.
- A claim is about an entity of the pack's kind `persona.subject`, made from the person's or agent's id AND the act's
  place (Memory's `put_entity_with_claims` puts it again with each claim): a write stays at the place it was judged at
  (one entity per person or agent at one place; with an entity per subject alone, an agent's standing claim at a second
  world was refused `gate.outside_the_place`). It holds no word: an empty label, no fields. A read (C1) finds the
  claims of a subject at the call's place.
- `SOURCES_MAX` (4,096): a ceiling in code on the sources one claim names, set high, no policy (the core's rule 5).

## What stays after an erase

- The Owner's erase of a claim, with the pack switched off, leaves no row holding its words (the door above).
- The entity `persona.subject` stays: it holds the person's id as its origin and nothing else. It goes with the person
  only when P1 lands.
- A write's kept answer holds the claim's key and its state, never a word.

## What is NOT done, and what a next run writes once a claim can be read (C1)

1. `persona.expression.get`: read the claims of `persona.expression` about the subject's entity through the view, keep the
   approved and believed ones, map each to `expression::Candidate` (`said_by(source)`, `holds.from`, `believed.from`,
   key), answer `expression::live_values` as `ExpressionSet` (`from_claim` gives the value).
2. `persona.standing.compile` with a name and room: the live claims of `persona.standing` about the agent's entity at
   `cx.place` (approved, believed, holding now), ranked, lines `predicate: words`, `standing::compile(&ranked, room)`.
3. `persona.snapshot.preview`: the subject's claims as `card::Candidate` (key, row version, predicate, value, sources from
   the lineage, `level`, third person), `card::rows` under `Clamp` from `cx.settings`, `card::stamp`, `CardPreview` with
   `card::COPY_LINE`. Narrowed to `for_contact`'s Scope by the frame's audience.
4. `persona.snapshot.export`: the same compile, `stamp` compared with `CardExportArgs::stamp` (else
   `persona.stale_stamp`), then a Record of `persona.snapshot` (`put_record`, `written_from` the claims, origin
   `cx.act`) holding the rows; answer `CardWritten`. `edit`: a new record from a kept one with other strikes. `get`:
   `RecordBody` read through the view, rendered with `card::render` both ways, `card::stale`.
5. `persona.board_section`: the expression values of each person in the room as typed rows (`board::TypedRow`, one row
   per live claim, cells `language`, `register`, `formality`, `style`, `said_by`).
6. `persona.expression.retract` (R1) and the accepts (A1); then `expression.set`'s undo goes back to `ByVerb(retract)`.

## The names other packs lean on

Frozen since commit 3fcc04c6 (the job folder's `NAMES.md` has them written out):
`persona.standing.compile` (`StandingCompileArgs { agent: Id, room_tokens: Option<u32> }` → `StandingBlock { name,
text, claims, cut, tokens }`), `persona.expression.propose` (`ExpressionChange { subject: Id, value: ExpressionValue,
from: Option<Moment>, sources: Vec<RowKey> }` → `ExpressionWritten { claim: RowKey, state: ClaimState }`),
`persona.expression.get` (`ExpressionGetArgs { subject: Id }` → `ExpressionSet { live: Vec<ExpressionLive> }`). The pack
fills `board.section` (`board.section.fill`) with the entry `persona.board_section`; it offers no port and hears nothing.
