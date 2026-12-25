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

THE THIRD RUN, a second mend (five lines of a reading; the hand-in names each): the old claim door is whole again
(an agent with no name in the turn and no task claims no turn, the unnamed one included; a person still may); the
task ground asks `tasks` with the turn's own origin and for a task the agent holds, and the pack's Grant asks for
`tasks.list` (the read was refused inside every claim before); the line keeps one row for each agent and turn (taken back in the fourth run);
`room.who` answers its line part when the card read is over its bound. The test agents hold a real task of the
pack `tasks` (a dev-dependency of the tests). Its tests, 67 (54 in `src/`, 13 doors): 5.8 s in one run on the
builders' machine under a load of 13; the first run, which built `tasks` for the tests, 11.2 s. Lines this run
(`git diff --numstat` of the code commit): code 87 added and 55 taken out; tests 152 added and 25 taken out.

THE FOURTH RUN, the last mend (one MED and five LOW lines of a reading; the hand-in names each). The claim line is
rows that are NEVER CHANGED again: a claim and a release are each a new row with the generation in its key (the
third run's one row for each agent, written again, set aside two rules of the pack's brief and is taken back), and
the key is the published one to the byte. The task ground asks EVERY page of `tasks.list` (it read the first
only), and is an agent's alone (the old door gave a person none). A claim reads no row of its own from the view.
The hook's scope lookup scans the line once. A door on a paired second machine proves that both rows stay at
the meeting. Its tests, 72 (57 in `src/`, 15 doors): 3.9 and 3.4 s in two runs on the builders' machine under a load of 11; with 71 of them 2.3 s
in one run under a load of 13. Under load the same tests take far longer: 58.7 s once at a load of 123 (other
builds on the machine), and 33.4 s once (the doors' binary 32.1 s). Lines this run (`git diff --numstat` of the code commits): code 124 added and 54 taken out; tests 231 added and 35 taken out.

THE TURNS `talk` WRITES (the row the-room-pack-hears-the-turns-talk-writes: the reading of them, not yet the hearing).
A turn's row is the core's `TurnBody`, of the kind `memory.turn`, with `talk`'s own fields in its `kept`: `TurnKept` in the
stored form of `core_pack_api::rows::form` (not postcard: the form leaves out an absent field). ONE place reads it,
`body/turn.rs` (`stamped_turn`), for all four bodies that read a turn. A turn's key is its conversation's id and then its
own, so `id_of_key` takes the LAST id of a key: the first would give all turns of a room one claim line and hide a claim
from the hook. The entry passes over a row that is no posted turn (an imported session's turn keeps its source's own
words and addresses nobody). `Wakes::turns` counts every turn read, whether or not it wakes anyone. Tests on the rows of
the real `talk`: `tests/room/talk.rs`.
HEARING REAL TURNS AND WAKING NAMED AGENTS (the row `a-turn-in-a-room-wakes-the-agent-it-names`, Design 20261223-1233 + 1401).
The pack now hears `memory.turn` directly (`leans_on::TALK_TURN` removed), declares `scope.read_roster` in its own
Grant, and wires `body/hear.rs` (`room_values`) to ask `scope.read_roster` at each heard turn's place through the Gate.
Under the core's one hearing rule (ROOM-N3), the entry acts as each heard row's own writer (`row.stamp.who`, never body
or argument) for that row and its room/private-thread roster only (standing members with the agent mark now; no label,
no history, no role), with both the heard turn and the roster row counted in shown rows. Real `pack-talk` turns in rooms
and in private threads now run `room.heard` through the Gate and write `dispatch.cursor` wakes isolated to the turn's
readers (and the Owner). The stand-in kind in `tests/room/talk.rs` and `hosts/node/tests/start_turn_reactions.rs` is gone.

What this build is: the pack's declaration and body around the pure rules ported earlier (`PORTED.md`), now wired to real
`pack-talk` turns and `scope.read_roster` for named-agent waking in rooms and private threads. What still waits: the host
walk for unnamed turns (`host_walk::room_host`, line 3), the before-hook's `room.not_in_thread` ground (`CompiledBody::hook`
takes no `CoreCalls`), a pack's close hook of a try (G89), seat-acted claims/cards (G34), and subject controls (payer,
per-agent-in-room settings).

A ROOM'S THREADS WITH THEIR STATE (the row `a-room-lists-its-threads-with-their-state-and-counts`, Design 25 Dec 2026).
`room.threads` answers a room's threads, the newest activity first and a page at a time: each one's root turn, state,
last message, replies, open tasks, waits and project, and over the whole room how many are not quiet. The state is
`thread_liveness`'s and nobody else's. `body/threads.rs` gathers what it is told: the links and moments from `talk`, the
tasks made from the threads (`CreateArgs::origin`) from `tasks`. A trunk turn is a thread once it has a reply, a task
made from it or a project; a bare one is not listed, though the rule would call a fresh one active.
- NO ROOM IS TOO LARGE: the rule reads one thread from its root, its newest reply and its own tasks, so `one_thread.rs`
  asks it for one thread at a time and no room meets `LIVENESS_FOLD_CEILING`. Nothing is kept, so nothing is made again.
  A proptest holds that reading to the fold of the whole room.
- WHAT WAITS: a wait begins where `tasks` says so (an ask, a blocked or paused task, a review), and an open task with a
  PERSON of the room waits since it was given. A person who is not of the room is not known here as one: a private
  thread's task that such a one has counts as work.
- WHAT A READER SEES: only what a point read of the turn gives them. A private thread is in the list and the count of
  those who may read it alone. A reader who is not shown the project's home room sees its thread as not turned into one.
- TIME ALONE PUSHES NOTHING: a subscription is told at the next commit that changes its answer, so a thread whose
  freshness runs out reads quiet at the next read or push.

## The gate, sentence by sentence (the brief, section 6)

| # | Sentence | State | Test, or the need |
| --- | --- | --- | --- |
| 1 | two named agents, two wakes; the speaker none; the same feed entry twice, no third | PASSED | Through the Gate on real `pack-talk` turns in rooms and private threads (and an agent not in the room/thread is not woken, and private-thread wake rows are readable only by thread members and Owner): `real_talk_turn_in_room_wakes_named_agents_skips_speaker_and_outsider_and_never_wakes_twice`, `real_talk_turn_in_private_thread_wakes_named_agents_and_isolates_wake_rows`. Plain-value rules: `a_turn_that_names_two_agents_gives_two_wakes_the_speaker_none_and_the_same_entry_heard_twice_no_third`, `a_stretch_wakes_no_speaker_nobody_twice_for_one_turn_and_one_agent_once_for_a_burst` |
| 2 | two named agents answer one after the other; a second post is not written | NOT PASSED | G50 (a real post and `talk.already_answered`), ROSTER (the hook's ground), G34 (an agent that acts through a seat is not the proved actor: its claim is refused today). Through the Gate today, the line alone, each agent calling AS ITSELF: `an_agent_takes_the_line_of_a_turn_a_second_finds_it_held_cannot_free_it_and_takes_it_after_the_release` (a second agent and the Owner fail to free the first agent's live claim; the line stays held); the hook's rule on plain values: `the_hook_lets_only_the_holder_of_the_line_post_and_only_in_the_scope_of_its_claim`, `with_the_guard_on_an_agents_post_with_no_once_for_or_that_cannot_be_read_is_skipped`; "not addressed": through the Gate on a turn that names nobody, an agent with no task is refused, a person may, and the holder of a task made from the turn may (`an_agent_with_no_task_claims_no_turn_that_names_nobody_a_person_may_and_the_holder_of_its_task_may`); the door of a turn that NAMES an agent, on `talk`'s real turns: `the_agent_a_real_turn_names_takes_the_line_of_that_turn_alone_and_answers_it`; the whole rule on plain values: `an_agent_claims_only_a_turn_that_names_it_or_whose_task_it_holds_and_a_person_also_one_that_names_nobody`, `an_agent_with_no_name_and_no_task_claims_no_turn_and_a_person_claims_one_that_names_nobody`; a line cannot grow by repeating: `a_line_holds_one_row_for_each_agent_however_often_it_claims_and_releases` |
| 3 | a burst of three human turns wakes the host once; `asked_only` and `nobody` wake nobody | NOT PASSED | `host_walk::room_host` still needs: subject controls for per-agent-in-room `room.posture`, `room.unnamed_wake`, and `room.host`; agent-definitions `enabled`/`active`/pen/upkeep; arrival order; and room-to-project lookup (`project.read_seats`, `project.read_parent_chain`). On plain values: `a_burst_of_three_human_turns_that_name_nobody_wakes_the_host_once_and_nobody_under_asked_only_or_nobody` |
| 4a | when the holder's try ends, the line is free in that commit | NOT PASSED | G89 |
| 4b | after a close, a reopen and a tick no claim comes back held | PASSED | `after_a_close_a_reopen_and_a_tick_no_released_claim_comes_back_held_and_a_held_one_stays_held_once` |
| 4c | a card's age deadline fires once | PASSED | `a_cards_age_deadline_fires_once_after_a_close_a_reopen_and_a_tick` |
| 5 | the payer says yes before the card is shown; a yes adds through Scope's verb; the first turn after the add | NOT PASSED | the plan's subject controls (the payer), ROSTER (Scope's add), G50 |
| 5, last clause | a reply on a room-wide card moves its age deadline | PASSED for a vote, the engagement this pack owns | `a_vote_on_a_room_wide_card_moves_its_age_deadline`. A reply and a mention are turns: G50 |
| 6 | an agent not part of a thread is skipped with `room.not_in_thread` | NOT PASSED | Waking skips any agent outside the room or private thread (`real_talk_turn_in_room_wakes_named_agents_skips_speaker_and_outsider_and_never_wakes_twice`, `real_talk_turn_in_private_thread_wakes_named_agents_and_isolates_wake_rows`), and `room.claim` refuses an outsider with `room.not_in_thread`; the `room.guard_speech` hook itself still cannot check `speech_grounds::ground_to_speak` (`room.not_in_thread`) because `CompiledBody::hook` takes no `CoreCalls` (cannot call `scope.read_roster`, `tasks.list`, or `project.read_seats`) |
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
kept in the entry, which wakes for a row told as newly written and for no change of it; the core runs the entry for no
turn of a room before ROOM-N3.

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

- Unnamed turns and task-holder/answer wakes in `room.heard`: named agents in rooms and private threads now wake through
  the Gate via `scope.read_roster` (ROOM-N3 landed). `host_walk::room_host` (unnamed turns, `room.unnamed_wake`,
  `room.host`, per-agent-in-room `room.posture`), writer's companion, `answers_turn_of`, and thread task-holder wakes
  still wait for subject controls, agent-definitions, arrival order, and room-to-project lookup.
- The hook's "may not speak there" (`room.not_in_thread`, ROOM-I2): ROSTER. The hook guards the line and the
  slot's scope today, for a post whose proved actor is the agent, and FAILS CLOSED: with
  `room.claim_before_speaking` on (off by default since 23 Dec 2026), a post with no `once_for`, with arguments that do not decode, or on a line over
  its ceiling is skipped. The old guard's one exception (the first turn of an agent whose card was accepted) waits
  for ROSTER: that turn takes a claim today. A seat's post under another pack's holder is no agent's act to the Gate
  (the hook is run for agents only) and names no agent (G34).
- WHOSE ACT IT IS (G34): `room.claim`, `room.release`, `room.offer.post` and `room.offer.withdraw` act for the
  proved actor alone (`body/mod.rs`, `acts_for`, the one place marked `NEED[G34]`); an input that names another
  agent is refused `room.not_the_actor`, the Owner's call included. An agent that acts through a seat is not the
  proved actor today, so its claim and its card are REFUSED until G34: no agent id is read from the input "for a
  seat". The old door's "or its principal" for a card waits for People's read of an agent's principal.
- "Not addressed" (the old claim door, ARCH-0006a, kept whole): an agent claims a turn only when the turn names
  it or it holds an open task of the turn's thread; so it claims no turn that names others and none that names
  nobody. A person (the PROVED class of the act's actor, `MemoryCalls::writer`; a class that is not proved is no
  person) still may claim a turn that names nobody; on a turn that names others a person is admitted only when it
  is named: the task ground is an AGENT's alone and is never asked for a person (the old door gave a person none,
  old `workspace_roster/rooms/participation.rs`, `held_task_in_txn`; the third run asked it for a person too). The
  task ground is `tasks.list` as the actor's own call at the claim's place: `asked` the actor, `origin` the turn's
  thread, or the turn's own id where it opens one, `role` Task: a task it HOLDS. `tasks` walks at most 4,096 of
  the place's tasks in one call and filters after, so EVERY page is asked, from `next` to `next`, until one holds
  a task or none is left: a holder is never refused because other tasks sort first
  (`the_task_ground_follows_next_through_every_page_of_tasks_list_so_a_holder_behind_other_tasks_is_found`, with a
  stand-in answer in two pages spelt as `tasks`' own `TasksSeen`). The walk has a ceiling in code, set high (4,096
  pages: 16.7 million tasks at one place); past it a claim answers `room.over_bound` with that ceiling, never
  `room.not_addressed`. THE COST: one read of `tasks` for each 4,096
  tasks at the claim's place, ended ones included, inside a claim of an agent the turn does not name; a lookup by
  origin in `tasks`' names would make it one read (a line for the lead, no need of the core). An open ask that names it is no
  ground, and neither is a goal, a milestone or a habit assigned to it (`ListArgs` filters by one role). A
  refused or held read admits nobody, and the Gate lets the read through only where the actor's Grant AND the
  pack's own give `tasks.list`: the declaration asks for it since the third run (before it, the read was refused
  inside every claim and the ground admitted nobody). "It leads the room" (a project's leader answers a person's
  turn that names no agent), and which of the named are agents, wait for ROSTER (one marked place,
  `claim_line::addressed_admits`): until then a leader with no name and no task is refused `room.not_addressed` on
  an unnamed turn, and a turn that names only people admits no unnamed agent and no unnamed person. Doors today:
  the unnamed turn and the task ground, through the Gate with a real task of `tasks`
  (`an_agent_with_no_task_claims_no_turn_that_names_nobody_a_person_may_and_the_holder_of_its_task_may`). The door
  of a turn that NAMES an agent, on `talk`'s real turns:
  `the_agent_a_real_turn_names_takes_the_line_of_that_turn_alone_and_answers_it`.
- A CLAIM IS ROWS THAT ARE NEVER CHANGED AND MEET AS A SET (the brief's REWRITE row; restored in the fourth run,
  which takes back the third run's one row for each agent). A claim and a release are each ONE NEW ROW, written
  at the act's place and expecting no row at its key: the turn's stored id, `/claim/`, the agent's stored id, the
  generation in 8 big-endian bytes, then `/h` (holds) or `/f` (frees). On two machines nothing is written at the
  meeting and both rows stay; the line's winner is the pure rule over the set, the same on every machine
  (`a_claim_and_a_release_each_add_one_row_none_is_changed_and_two_machines_rows_meet_to_one_line`,
  `the_line_reads_the_same_in_whatever_order_its_rows_arrive`, and the door on a paired second machine below). A release of a generation the agent freed before
  answers "freed already" again, whatever it took since. No vault holds rows of the third run's keys.
- THE COST, WRITTEN DOWN: a turn's line grows by one row for each claim and each release, and no row of it goes
  before the turn's erase. What bounds it in practice: an agent's write waits for a person's yes, so a line grows
  no faster than a person confirms. At 4,096 rows the line's ceiling refuses with its key: a claim and a release
  answer `room.over_bound` and name `room.claim_before_speaking`, the Setting that lets a post through without a
  claim, and the hook skips a post with the same word and key (on plain values; a door would take 4,097 writes).
- A claim reads no row of its own: it is judged on the line cut to the act's place and writes one new row there.
  Where the key it would write stands OUT of that cut (the agent took that generation with its frame at a wider
  place), the Gate refuses the write (`gate.outside_the_place`), no row changes and no generation goes back; the
  agent claims at the place its line stands at
  (`a_claim_judged_at_a_narrower_place_writes_over_no_row_out_of_its_cut_and_no_generation_goes_back`).
- A line freed because its holder's try ended, parked or lost its lease, and a takeover of a holder that left the
  roster: G89, ROSTER (one marked place in `body/claim.rs`). Only a row that frees a line frees it.
- "An answer seals its claim" and "an answered turn waits for nobody" in `room.who`: read from `talk`'s turns that
  carry `once_for` (G50); no answer is known today.
- One holder of a line is exact per agent and generation (a claim and a release each expect no row at their
  key: of two writes of one agent and generation one commits). Two AGENTS that claim
  one free line in the same instant both write; every reader settles them the same way and the hook lets one post
  (G186 would make it exact at the claim).
- The money of `room.offer.post` (ROOM-I8) is NOT declared: the payer and Line's hold wait for the plan's subject
  controls and need ROOM-N2. A card carries NO share: a share above 0 is refused (`room.over_bound`, the text names
  the need), and none is stored or shown (`OfferStored` and `CardSeen` have no such field).
- A card's source: a thread's card is written from the trunk turn of the thread it names (the source's key ends in the
  thread's id), a turn of `talk` must say the card's room, else `room.not_in_thread`
  (`a_threads_card_is_refused_on_another_rooms_turn_and_on_a_turn_in_a_thread`). A row that is no turn of `talk` says no room:
  the room of a card whose source is such a row is the caller's word (`body/offer.rs`, `source_is_the_threads`). A
  room-wide card's source waits for the room's own row.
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
- PORTED MODULES NO VERB REACHES YET, waiting for ROSTER (kept; lines with their own tests): `host_walk.rs` (380; the
  host of a room), `speech_grounds.rs` (440; `ground_to_speak`, `participants`, `claim_holder_released`), and of
  `claim_settle.rs` (239) `answer_that_holds` and `settle_slot` (G50). `thread_liveness.rs` is reached by
  `room.threads`; the nudge of a waiting thread (`room.nudge`) is not built. `wake_rule.rs` (325) and `wake_plan.rs` (80) are reached by the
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
- `room.who` reads the whole card table (need ROOM-N1: cards read by room). THE COST IS VAULT-WIDE: this pack
  never erases a withdrawn or an aged-out card (a card goes with its source row or its agent), so once the vault
  holds more than 4,096 cards, in all rooms together, the cards part of `room.who` gives no card in ANY room:
  `Who::cards_refused` carries `room.over_bound` and `cards` is empty, never a cut list. The line part
  (`awaiting`) still answers. Until ROOM-N1 the way back under the bound is the erase of old cards' source rows.
  Proved on plain values (`the_cards_part_of_who_carries_the_word_of_the_bound_alone_when_the_card_read_is_over_its_ceiling`):
  a door would take 4,097 posts, each held for a person's yes. One line over its ceiling still refuses the whole
  answer (`AwaitedSeen` carries no word); that takes 4,097 claims and releases on one turn.
- A line held by an erased agent stays held: nobody may take it over before the roster's read says who stands
  there (ROSTER), and the erased agent cannot free it.
- Two machines, the claim line: proved through the base host with a paired second machine
  (`two_machines_each_take_one_free_line_both_rows_stay_at_the_meeting_and_both_read_the_same_holder`: two people
  each take one free line on their own machine; after the exchange both machines hold the same two rows, the
  meeting wrote none, and both settle to one holder), and on plain values over any moves of two machines. NOT
  proved: ONE agent that takes the same generation on two machines before they meet writes one key twice (the two
  copies differ in `at` alone); which copy stays is Replica's rule for a row put on two machines. The cards, the
  entry that hears and the hook: nothing is proved on a second machine.

## The names other packs lean on

- `room.claim` (in `ClaimArgs { room, thread, turn: RowKey, agent }`, out `Claimed { once_for, generation }`) and
  `room.release` (in `ReleaseArgs { room, thread, turn, agent, generation }`, out `Released { turn, generation }`),
  both under the power `room.claim`, place from the input's frame. `agent` MUST be the proved actor of the call
  (`room.not_the_actor` otherwise). `agent-loop` puts `Claimed::once_for` into its post unchanged. Refusals:
  `room.not_the_actor`, `room.not_addressed`, `room.line_held` (the holder's hex id is the text after the last
  space), `room.not_in_thread`, `room.posture_holds`, `room.slot_scope`. An AGENT's claim is refused
  `room.not_addressed` unless the turn names it or it holds an open task (`tasks`, role Task) whose `origin` is the
  turn's thread, or the turn's own id where it opens one; the caller needs `tasks.list` at the claim's place.
- `Who` gained `cards_refused: Option<Name>` AT ITS END (third run): `Some(room.over_bound)` when the vault holds
  more cards than one read takes; `cards` is then empty. The pack's own Grant asks for `tasks.list` (third run).
- `room.who`, the card's five verbs, the kinds, the six keys and every form: `src/forms.rs` and `src/lib.rs`.
- `room.threads` (`ThreadsArgs { room, after, rows }` to `Threads { threads, not_quiet, next, tasks_unreadable }`), at
  the room's place, under the power `room.who`. It asks `talk.read.threads` (power `talk.read.room`), `tasks.by_origin`
  (power `tasks.list`) and, for an open task somebody has, `scope.read_roster` (power `memory.read`) inside its caller's
  own act: the caller holds those powers too, and a refusal of one is this read's.
- It leans on: `talk` (the turns it writes, rows of the core's kind `memory.turn`, which this pack hears directly: the core's `TurnBody` and in it `talk`'s
  `TurnKept`; `TurnPlacing`, which both posts begin with; the verbs
  `talk.turn.post`, `talk.stream.begin`) and
  `agent-dispatch` (`dispatch.wake`, `WakeArgs`), whose forms are the types of the crates `forms-talk` and
  `forms-dispatch`; and on `tasks` (`tasks.list`, `ListArgs` with its cursor `after`; of
  `TasksSeen` the length of its list and, where it is empty, `next`), whose two forms the crate `forms-tasks` does not
  hold yet: they are spelt again in `src/forms.rs`, marked `NAMES[tasks]`, and the bytes of `ListArgs` and of an empty
  `TasksSeen` are compared with `tasks`' own forms in the tests. The forms of `talk.read.threads` and `tasks.by_origin`
  are those crates' own types.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: An agent whose posture at the place is silent takes no line in the room. Guard: `tests/room/main.rs::line::an_agent_whose_posture_is_silent_takes_no_line`. Break: in `src/body/claim.rs`, `claim`, `if body.posture(cx, core, agent).mode == PostureMode::Silent {` becomes `if false && body.posture(cx, core, agent).mode == PostureMode::Silent {`.
- **read/write beyond grant**: Claim, release, offer post and card withdraw act only for the proved actor: the input must name the actor themselves. Guard: `tests::acts_for_the_proved_actor::an_input_naming_another_agent_is_refused_on_claim_release_post_and_withdraw`. Break: in `src/body/mod.rs`, `acts_for`, `if cx.actor.kind == HolderKind::Person && cx.actor.id == named {` becomes `if true || (cx.actor.kind == HolderKind::Person && cx.actor.id == named) {`.
