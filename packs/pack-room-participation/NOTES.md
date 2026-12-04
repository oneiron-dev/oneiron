# pack-room-participation: notes of the first build

The three numbers, on the builders' machine, three runs each while other builds ran:
- `cargo check -p pack-room-participation` after a one-line edit: 0.35 s (0.34 to 0.40).
- its tests (`python3 -I tools/test_change.py pack-room-participation`), after a one-line edit: 5.1 s (4.2 to 7.7)
  with 59 tests; 4.9 s in one run with the 60 of the tip (48 in `src/`, 12 doors through the base host in one
  binary). With 57 tests, before three of the doors: 2.6 s (2.5 to 2.7). Once 60.5 s under a load of 226.
- lines of Rust: 4,665 (code 2,771: 1,108 ported before this build, 1,663 of this build; tests 1,894: 1,123 beside the
  ported modules, 771 of this build).

THE MEND RUN after the second reading (twelve lines; the hand-in names each): the line and the card act for the
PROVED ACTOR alone; the hook fails closed; a turn that names others admits only the named and a task's holder; a
card carries no share; a thread's card is written from its thread's trunk turn; `room.who` refuses a read it would
have cut; three keys no code reads left the declaration. Its tests, 63 (51 in `src/`, 12 doors): 5.8, 3.6 and 3.6 s
in three runs on the builders' machine under a load of 13 to 16; the check after a one-line edit was not measured
again. Lines this run (`git diff --numstat` over the three code commits): code 202 added and 74 taken out; tests 220 added
and 105 taken out (44 and 4 of them in `src/tests.rs`).

What this build is: the pack's declaration and body around the pure rules ported earlier (`PORTED.md`). It builds
everything that needs neither the core's scoped roster read (ROSTER), nor a pack's close hook of a try (G89), nor a
real turn of `talk` (G50), and it guesses none of the three: the roster's values enter at ONE marked place
(`body/hear.rs`, `room_values`, `NEED[ROSTER]`), which answers "nobody is known" today.

## The gate, sentence by sentence (the brief, section 6)

| # | Sentence | State | Test, or the need |
| --- | --- | --- | --- |
| 1 | two named agents, two wakes; the speaker none; the same feed entry twice, no third | NOT PASSED | ROSTER, G50. The rule is proved on plain values: `a_turn_that_names_two_agents_gives_two_wakes_the_speaker_none_and_the_same_entry_heard_twice_no_third`, `a_stretch_wakes_no_speaker_nobody_twice_for_one_turn_and_one_agent_once_for_a_burst` |
| 2 | two named agents answer one after the other; a second post is not written | NOT PASSED | G50 (a real post and `talk.already_answered`), ROSTER (the hook's ground), G34 (an agent that acts through a seat is not the proved actor: its claim is refused today). Through the Gate today, the line alone, each agent calling AS ITSELF: `an_agent_takes_the_line_of_a_turn_a_second_finds_it_held_cannot_free_it_and_takes_it_after_the_release` (a second agent and the Owner fail to free the first agent's live claim; the line stays held); the hook's rule on plain values: `the_hook_lets_only_the_holder_of_the_line_post_and_only_in_the_scope_of_its_claim`, `with_the_guard_on_an_agents_post_with_no_once_for_or_that_cannot_be_read_is_skipped`; "not addressed" on plain values: `a_turn_that_names_others_admits_only_the_named_and_a_holder_of_an_open_task` |
| 3 | a burst of three human turns wakes the host once; `asked_only` and `nobody` wake nobody | NOT PASSED | ROSTER, G50. On plain values: `a_burst_of_three_human_turns_that_name_nobody_wakes_the_host_once_and_nobody_under_asked_only_or_nobody` |
| 4a | when the holder's try ends, the line is free in that commit | NOT PASSED | G89 |
| 4b | after a close, a reopen and a tick no claim comes back held | PASSED | `after_a_close_a_reopen_and_a_tick_no_released_claim_comes_back_held_and_a_held_one_stays_held_once` |
| 4c | a card's age deadline fires once | PASSED | `a_cards_age_deadline_fires_once_after_a_close_a_reopen_and_a_tick` |
| 5 | the payer says yes before the card is shown; a yes adds through Scope's verb; the first turn after the add | NOT PASSED | the plan's subject controls (the payer), ROSTER (Scope's add), G50 |
| 5, last clause | a reply on a room-wide card moves its age deadline | PASSED for a vote, the engagement this pack owns | `a_vote_on_a_room_wide_card_moves_its_age_deadline`. A reply and a mention are turns: G50 |
| 6 | an agent not part of a thread is skipped with `room.not_in_thread` | NOT PASSED | ROSTER, G50 |
| 7 | a reader outside a private thread gets none of its cards, claims, participants | NOT PASSED | ROSTER (a private thread's members). What holds today, with a claim AND a card standing before the outsider reads: `a_reader_with_no_power_is_refused_and_a_member_of_another_place_is_told_nothing_of_this_rooms_line`; every row is read by the readers of the row it is written from |
| 8 | erasing a turn erases its claim rows; erasing a thread or an agent erases its cards, answers, votes | PASSED on this pack's rows, the body switched off; a note stands where `talk`'s turn will (G50 for the turn itself) | `erasing_a_turn_erases_its_claim_rows_with_the_packs_body_switched_off`, `erasing_a_thread_or_an_agent_erases_its_cards_with_their_answers_and_votes` |
| 9a | with `room.nudge_after` off no wake is made without a new turn | NOT PASSED | ROSTER: the job `room.nudge` is not built and its key is not declared, so no test can speak of it. (The first build reported it PASSED by a test that could not fail.) |
| 9b | an accepted card's share is a maximum on the payer's line that Line holds | NOT PASSED | the plan's subject controls (the payer), ROOM-N2 (a share of a line as a verb's money). A card carries NO share today: a share above 0 is refused, `a_card_takes_one_line_a_future_deadline_on_a_room_wide_card_only_and_one_answer_of_each_person` |
| 9c | no verb leaves the Store; under its own Grant no roster row, no Grant, no row of `talk` | PASSED for a Grant and the rows of People, Setting and Scope; "no row of `talk`" is NOT PASSED (G50: `talk` is not installed in the test, so the clause could not fail) | `a_yes_on_a_card_and_the_packs_own_job_write_no_grant_and_no_row_of_people_setting_or_scope`, and `the_declaration_is_true_and_its_pin_is_stable` |

The four every pack owes, on the pack's own rows: installed and used with no step by hand (2's test); close, reopen
and tick with the same result once (4b, 4c); a second reader (7's test: no power in the same place, the power in
another place; and a reader who is not shown an agent's row is told no holder); an erase with the body switched off (8).

## Old lines each piece stands for (old paths in the old repository, `crates/oneiron/src/`)

| Piece of this crate | Lines | Old code it stands for | Old lines |
| --- | --- | --- | --- |
| the seven ported modules (`PORTED.md`) | 1,108 | the five PORT rows | 4,067 |
| `claim_line.rs`, `body/claim.rs` | 243 | `workspace_roster/rooms/mod.rs` (the claim door), `retry_claim.rs` | 931 |
| `body/hear.rs` (the hook), `claim_line::guard_post` | about 60 | `rooms/witness.rs`, `rooms/witness/` | 1,034 |
| `card.rs`, `body/offer.rs` | 342 | `rooms/offers.rs`, `offer_settle.rs`, `offer_activity.rs`, `offer_reopen.rs`, `offer_history.rs`, `offer_erase.rs`, `context_board/room_offer.rs`, `genui/offer_card.rs` | 2,701 |
| `wake_plan.rs`, `body/hear.rs` (the entry) | about 115 | the staging in `rooms/wake.rs` and `witness.rs` (FIX 15647) | counted above |
| `body/who.rs` | 49 | `context_board/room_verbs/projection.rs` | 583 |
| `lib.rs`, `declaration.rs`, `forms.rs`, `body/mod.rs` | 845 | the declaration (no old file) | 0 |
| not built: the nudge | 0 | `rooms/upkeep.rs`, `upkeep_voice.rs`, `upkeep_voice_guard.rs`, `context_board/room_verbs/upkeep_posture.rs` | 1,013 |

Rules of the old card kept, each with a case (but a reopen's new deadline and a fixed deadline's firing, for which
the tests hold no clock): what it offers is one line, trimmed, not empty, no line break (read up to a ceiling
in code of 65,536 bytes: the old card had no cap); a
fixed deadline is a future moment on a room-wide card only; only an open room-wide card ages, at its deadline or
an idle time after its last engagement; a vote on a card that ended is answered with the card as it stands and
never reopens it; the same ballot again changes nothing; a changed ballot is stamped past the one it replaces (FIX
3323); votes are shown as counts, never who (FIX 2091); a reopen is of an aged-out room-wide card, takes a new
deadline and never the old one, and a second click renews nothing; an answer of a replaced epoch is refused (FIX
3322); an answer "the other way" by the same person is refused. Rules of the old claim kept: a claim is told its
holder; of two live claims the higher generation, then the lower row; an answer seals its claim (`claim_settle`).

Numbered fixes of the REWRITE files that fall away with the code they guarded, one line each: FIX 1794 (a row
reaches its room's live window: no live window, no cache); FIX 3149 and the claim a Retry takes (`retry_claim.rs`: a
regeneration is `talk`'s `regenerates`, and this pack takes no claim for it); FIX 2027, 2028, 5636, 9771 (quotes:
`talk`'s); FIX 2951, 5545, 5653, 3123 (a turn's thread and its audience: `talk`'s and Scope's); FIX 6543 and 5639
(an erased actor's name out of turn rows: Memory's erase); FIX 3520 and 4870 (an erased actor's name out of claims:
NOT kept for an agent's claim rows, need ROOM-N1). FIX 15647 (only the write that mints a turn stages its wakes) is
kept in the entry, which wakes for a row told as newly written and for no change of it; no door can drive the entry
before G50.

## What stays after an erase, and why

- After the erase of a turn (the row a claim is written from): no claim row of it.
- After the erase of the row a card is written from, or of the card's agent: no card, answer or vote of it. Before
  the erase the card's line sits in ONE stored row of the whole Store (the card); after it, in none (the test scans
  every stored row).
- After the erase of an agent no ANSWER names it: `room.who`, the refusal `room.line_held` and the hook's reason
  name the holder of a line only while the act's view shows that agent's own row (an existence check; the old claim
  scrub, FIX 3520 and FIX 4870, as far as a read can keep it):
  `after_an_agents_erase_no_answer_names_it_as_the_holder_of_a_line`. The same check tells a reader who is not shown
  agents' rows no holder: in the tests' set-up a member of the room's world is such a reader (an agent's row stands
  at the vault's place), and `room.who` lists no held turn to them.
- STAYS: after the erase of an AGENT, its claim rows on turns that still stand, which hold the agent's id in key and
  body (an id, no name and no word). A claim is written from its turn alone: naming the agent's own row as a second
  source was tried and hides the line from every member, who is not shown that row. Need ROOM-N1.
- STAYS: the id of a person who answered or voted, in that answer or vote row, until the card goes.
- The Gate keeps the answers of this pack's writes: ids, epochs, generations and states, never a card's line.

## What is NOT done, each with its reason

- Whom a real turn wakes (the entry `room.heard` wakes nobody today): ROSTER for who is on the roster, who is an
  agent, a private thread's members, the host and the companion; G50 for a turn to hear. The entry is built and
  asks `dispatch.wake` for what `wake_plan` gives; no door proves it.
- The hook's "may not speak there" (`room.not_in_thread`, ROOM-I2): ROSTER. The hook guards the line and the
  slot's scope today, for a post whose proved actor is the agent, and FAILS CLOSED: with
  `room.claim_before_speaking` on, a post with no `once_for`, with arguments that do not decode, or on a line over
  its ceiling is skipped. The old guard's one exception (the first turn of an agent whose card was accepted) waits
  for ROSTER: that turn takes a claim today. A seat's post under another pack's holder is no agent's act to the Gate
  (the hook is run for agents only) and names no agent (G34).
- WHOSE ACT IT IS (G34): `room.claim`, `room.release`, `room.offer.post` and `room.offer.withdraw` act for the
  proved actor alone (`body/mod.rs`, `acts_for`, the one place marked `NEED[G34]`); an input that names another
  agent is refused `room.not_the_actor`, the Owner's call included. An agent that acts through a seat is not the
  proved actor today, so its claim and its card are REFUSED until G34: no agent id is read from the input "for a
  seat". The old door's "or its principal" for a card waits for People's read of an agent's principal.
- "Not addressed": a turn that names others admits the named and a holder of an open task of its thread
  (`tasks.list` as the actor's own call: `asked` the actor, `origin` the turn's thread, or its room for a trunk
  turn; a refused or held read admits nobody). "It leads the room", and which of the named are agents, wait for
  ROSTER (one marked place, `claim_line::addressed_admits`): a turn that names only people admits no unnamed agent
  today. No door proves it before G50 (no real turn names anybody); the rule is proved on plain values.
- A line freed because its holder's try ended, parked or lost its lease, and a takeover of a holder that left the
  roster: G89, ROSTER (one marked place in `body/claim.rs`). Only a row that frees a line frees it.
- "An answer seals its claim" and "an answered turn waits for nobody" in `room.who`: read from `talk`'s turns that
  carry `once_for` (G50); no answer is known today.
- One holder of a line is exact per agent and generation (the batch expects its row absent). Two AGENTS that claim
  one free line in the same instant both write; every reader settles them the same way and the hook lets one post
  (G186 would make it exact at the claim).
- The money of `room.offer.post` (ROOM-I8) is NOT declared: the payer and Line's hold wait for the plan's subject
  controls and need ROOM-N2. A card carries NO share: a share above 0 is refused (`room.over_bound`, the text names
  the need), and none is stored or shown (`OfferStored` and `CardSeen` have no such field).
- A card's source: a thread's card is written from the trunk turn of the thread it names (the source's key begins
  with the thread's id), a turn of `talk` must say the card's room, else `room.not_in_thread`. A row that is no
  turn of `talk` says no room: until G50 the room of a card whose source is such a row is the caller's word (one
  marked place, `body/offer.rs`, `source_is_the_threads`). A room-wide card's source waits for the room's own row.
- After a yes: Scope's add of the agent (the answerer's own call; ROSTER) and the wake of the agent with the card
  as its cause (`dispatch.wake` takes a row of Memory as a cause, and a card is a plain row).
- `room.who`: `host` and `taking_part` are `None` (ROSTER); the caller names the turns it asks about (no read of
  `talk` gives a room's newest turns yet); it reads the whole card table (need ROOM-N1).
- The job `room.nudge` is not declared (ROSTER for the host, G50, `tasks.list`); `room.nudge_after`,
  `room.unnamed_wake` and `room.host` are NOT declared: the run that reads them declares them (the lead's ruling:
  declare nothing no code reads). They stay published names.
- `room.offer.age` may be called today by the core, at the firing of the age it armed (the pack's own act), and by
  hand by a holder of the power `room.offer.age`: no role preset gives it, so the Owner alone. A call by hand is
  cut to the call's place and ages nothing that is not due. (An armed job's entry declared for the core alone is
  refused at its firing: with the chief.)
- PORTED MODULES NO VERB REACHES YET, waiting for ROSTER (kept; lines with their own tests): `thread_liveness.rs`
  (579; the nudge and `talk.thread.fresh_for`), `host_walk.rs` (380; the host of a room), `speech_grounds.rs`
  (440; `ground_to_speak`, `participants`, `claim_holder_released`), and of `claim_settle.rs` (239)
  `answer_that_holds` and `settle_slot` (G50). `wake_rule.rs` (325) and `wake_plan.rs` (80) are reached by the
  entry that hears, which knows nobody of a room until ROSTER.
- A Setting at a room, and for one agent in one room (`room.posture`, `room.host`): the plan's subject controls.
  The keys sit at the vault, a project and a person today.
- The fill of `board.section`, the lens file of the card, the text about speaking as a file of its own (it is in
  `PACK.md`): not built in this run.
- Shared pins: in no design; none is declared (the lead's ruling).
- The receipt word `held` of the brief is not declared: a line that is held is a refusal (`room.line_held`), and a
  refusal carries its own word.
- A key an erase closed stays closed (Memory's rule): after the erase of the row a card was written from, that
  agent's card for that thread cannot be posted again (`memory.row_erased`). Right for a thread's card, whose source
  is the thread's trunk turn. For a room-wide card the caller names the source: it should be a row that stands as
  long as the room does (the room's own row, once ROSTER gives one to read); a passing row there closes the agent's
  room-wide card in that room with its erase.
- `room.who` reads the whole card table and REFUSES (`room.over_bound`) when it holds more than 4,096 cards: it
  never cuts in silence (need ROOM-N1 for cards read by room).
- A line held by an erased agent stays held: nobody may take it over before the roster's read says who stands
  there (ROSTER), and the erased agent cannot free it.
- Two machines: nothing is proved on a second machine.

## The names other packs lean on

- `room.claim` (in `ClaimArgs { room, thread, turn: RowKey, agent }`, out `Claimed { once_for, generation }`) and
  `room.release` (in `ReleaseArgs { room, thread, turn, agent, generation }`, out `Released { turn, generation }`),
  both under the power `room.claim`, place from the input's frame. `agent` MUST be the proved actor of the call
  (`room.not_the_actor` otherwise). `agent-loop` puts `Claimed::once_for` into its post unchanged. Refusals:
  `room.not_the_actor`, `room.not_addressed`, `room.line_held` (the holder's hex id is the text after the last
  space), `room.not_in_thread`, `room.posture_holds`, `room.slot_scope`.
- `room.who`, the card's five verbs, the kinds, the five keys and every form: `src/forms.rs` and `src/lib.rs`.
- It leans on: `talk` (the kind `talk.turn` and its form `Turn`; the first fields of `TurnPlacing`; the verbs
  `talk.turn.post`, `talk.stream.begin`), `agent-dispatch` (`dispatch.wake`, `WakeArgs`), `tasks` (`tasks.list`, `ListArgs`, the head of `TasksSeen`), each spelt again in
  `src/forms.rs` and marked `NAMES[...]`. No test compares their bytes with those packs yet.
