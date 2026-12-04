# pack-talk: notes of the first build (a build ahead of the core's keeper)

## What a next run does first
1. When the core admits this pack as the writer of a conversation's kinds (need G50) and gives the scoped roster read
   (need ROSTER): fill ONE function, `body/kept.rs` `keep`. Its comment lists the steps. It reads what stands as
   `turn_plan::Standing`, calls the plans that are already proved (`plan_post`, `ask_again`, `plan_head_move`), and
   answers the batch. No verb changes. Then declare `talk.head` and `talk.line` with the code that writes them, add
   the two indexes of `once_for` as the keeper allows them, and take the forms of the four kinds from the core
   (`forms::Turn` and `forms::Message` are this pack's proposal of their fields).
2. Turn each sentence of the gate into its door through the base host. The plan-level tests in `src/tests.rs` are
   named after the sentences they hold and give the cases.
3. Then the two hooks (`talk.save_notice`, `talk.link_new_room`) and the content of the board's section.
4. For the author of a turn, ask the core for the act's proved writer and its class (`core.memory().writer()`: a
   human, an agent, or outside): the plan takes the writer as a value, and today the body hands in `cx.actor.id`.

## The three numbers (on the builders' machine, shared with other builds)
- Lines of Rust: 2,678 of code, tests apart (1,018 of them the six modules ported before this build, `PORTED.md`),
  and 1,190 of tests. This build added 1,660 lines of code and 712 of tests. The old code the whole crate
  stands for so far: about 8,900 lines (the table below); the brief's row is 25,015 lines, of which 9,902 are dropped.
- The check after a one-line edit, three runs: 0.97, 0.39, 0.39 s. The tests after a one-line edit
  (`tools/test_change.py pack-talk`), three runs: 61.1 s (the first, which built the test programs again), 7.1 s, 5.5 s.
  60 tests: 48 in the crate (properties and the declaration), 12 through the base host in ONE binary.
  `tools/crate_seconds.sh` was not run: it checks the whole workspace, on a machine seven builders share.
- Files opened outside the crate: about 75 (see the hand-in).

## The gate, sentence by sentence (brief, section 6)
Every sentence that ends in a turn waits for the keeper. What is listed as "held on values" is a property of the pure
plan, not a door: it does not pass the sentence.

| # | sentence | state | test, or the need |
|---|---|---|---|
| 1 | a member posts and reads back; two posts on one head both show, in time order, the head moved once | NOT PASSED | G50, ROSTER. Held on values: `two_posts_on_the_same_head_both_stand_in_time_order_and_the_head_moves_once` |
| 2 | `once_for`: a second answer is refused with `talk.already_answered`, naming the first; scope all too | NOT PASSED | G50. Held on values: `once_for_refuses_a_second_answer_and_names_the_first` |
| 3 | a stream, three parts, a stop; after the reopen and a tick the turn is written, incomplete; `continues` adds messages | NOT PASSED | G50 (the turn's write). Through the base host today: `after_a_close_and_a_reopen_the_three_saved_parts_stand_and_the_streams_deadline_still_fires`. Held on values: `a_post_that_continues_an_incomplete_turn_adds_messages_to_that_turn_and_writes_no_turn` |
| 4 | a turn that `regenerates` leaves the old one readable; `talk.read.replies` gives both | NOT PASSED | G50. Held on values: `a_turn_that_regenerates_another_is_a_new_turn_and_the_old_one_stays` |
| 5 | a member who joined later does not read the older quoted message; a reader off the roster reads no turn | NOT PASSED | G50, ROSTER. Held on values (the writer's side only): `a_writer_off_the_roster_posts_nothing_and_the_people_addressed_are_resolved_under_the_roster` |
| 6 | erasing a turn erases its messages, its rows in `talk.line` and its place in the strips | NOT PASSED | G50 |
| 7 | a turn with a planted secret meets the scan before it is stored; a stream's saved text is in no change that travels | NOT PASSED | G50 for a turn's text. The second clause PASSES: `the_saved_text_of_a_stream_stays_on_the_machine_that_takes_it_while_a_note_at_the_same_place_travels`. The scan meets a stream's part today: `a_part_whose_text_holds_a_planted_secret_meets_the_cores_scan_before_it_is_stored` |
| 8 | a stream's saved text exists on one machine until the turn is written; the job writes it at the latest `talk.stream.idle_after` after the last part | NOT PASSED | G50 (the job's write). The first clause as in 7. The deadline itself: `an_open_streams_one_deadline_is_armed_at_the_begin_moved_by_each_append_and_fires_idle_after_the_last_part` |
| 9 | `talk.turn.ask_again` takes no hold and makes no paid call; no verb touches a Grant, a key or a roster | PASSED, as far as its turn's write | `talk_turn_ask_again_takes_no_hold_and_makes_no_paid_call_and_no_verb_touches_a_grant_a_key_or_a_roster` (the declaration, and the act through the Gate: judged, run, nothing reserved, no work after it). LIMIT: no line is open in the test's vault, so "no hold" rests on the declaration (no verb names a quote or a payer) and on the act not being held. The request turn is planned and NOT written (G50); on values: `ask_again_plans_a_turn_with_no_text_that_addresses_the_author_and_names_the_old_turn` |

The four every pack owes, for the rows this build writes (a stream's):
1. Installed and used with no step by hand: `installed_with_no_step_by_hand_a_stream_is_begun_and_each_part_is_saved_in_order_before_it_is_shown`.
2. Close, reopen, tick: `after_a_close_and_a_reopen_the_three_saved_parts_stand_and_the_streams_deadline_still_fires` (it fires once).
3. A second reader: `nobody_but_its_writer_at_its_room_appends_to_or_ends_a_stream_and_a_person_without_the_power_begins_none`
   (a member with the power in the same place, a person without it, another person and the writer in another
   place, and the job's verb called by hand with the stream's own key).
4. An erase: `an_erase_of_the_person_whose_turn_arrives_takes_the_stream_and_its_saved_text`. The body was not
   switched off in the test; no entry of the pack runs in an erase (it hears nothing and declares no hook).

Also through the base host: `a_stream_that_saved_no_text_ends_with_no_turn_its_row_is_dropped_and_its_deadline_never_fires`,
`until_the_core_admits_the_keeper_a_post_and_a_read_run_their_own_checks_then_refuse_with_one_word_and_write_nothing`,
and against the real context board `the_forms_of_the_boards_port_spelt_in_this_pack_are_the_boards_own_byte_for_byte`
and `the_real_board_builds_a_frame_through_this_packs_entry_and_the_rooms_section_holds_no_row_while_no_turn_exists`.

## What the core has today of the brief's section 5
- G81 (a deadline for one subject) and G44 (armed again in the commit of an append): BUILT, used and proved
  (`Answer::arming`; the append's batch and the new deadline are one commit).
- The write-time scan: BUILT for a pack's put, proved on a stream's part. G1 (a port filled): BUILT, used.
- The mark of a key: BUILT; the seven keys are NORMAL.
- G50 and the roster read: missing; they block sentences 1 to 8.
- G10 (the mode a pack's own act meets): the deadline's firing ran with no ask. G42 (one act that stays open):
  not there; a stream is four verbs, each an act with its own receipt. G126, G197, G203: not met by this build.

## Old lines
| piece | new lines (code) | old code it stands for | old lines |
|---|---|---|---|
| the six ported modules (`PORTED.md`) | 1,018 | stretches of `conversation_dag/` and `workspace_roster/rooms/` (listed there) | about 1,980 |
| `declaration.rs`, `lib.rs`, `forms.rs` | 733 | `conversation_dag/{mod,tables,types,setting_keys}.rs`, `conversation/{mod,tables,closed}.rs` | 372 |
| `stream_text.rs`, `body/stream.rs` | 199 | `memory/witness/stream/` (18 files) | 5,144 |
| `turn_plan.rs` | 441 | `conversation/turn_actions.rs` and `turn_actions/`, `conversation/session.rs` | 1,397 |
| `body/mod.rs`, `body/kept.rs` | 195 | the edge of the old doors (no single file) | - |
| `board_section.rs` | 92 | the board's forms, spelt again (no old code) | - |

The declaration with its forms is larger than the old files named for it: the forms of seventeen verbs sat in other
crates of the old tree.

Rules of the old stream code, case by case:
- KEPT: an empty part is a keep-alive (`session.rs`, "Empty delta is a keepalive"); a stream an erase reached ends
  with no write (FIX 9973: the rows go with the writer and the deadline ends with its row); a stream that never
  started leaves nothing (FIX 3152: an end with no saved text writes no turn); one quote for a message (FIX 2028),
  proved when the turn is written; a refused end is that stream's alone and its rows stay (FIX 9974); a turn is
  made again only from a live turn of the same writer in the same room, and a post that goes on makes nothing
  again (FIX 3152, FIX 5972); the idle end after a time that is a Setting (30 s today).
- CHANGED by the design: a text over 1 MiB is split, not refused (`MAX_MESSAGE_STREAM_BYTES`); the idle end is one
  armed deadline, not a pump every second; the text is saved part by part in rows, not kept in memory with a
  checkpoint.
- KEPT from the old turn actions (`conversation/turn_actions.rs`), in `turn_plan::ask_again` and `plan_post`: a
  reply that is complete is not gone on with, only made again ("the reply is complete; only Retry acts on it"); the
  turn asked about holds a reply; only a retry makes a new turn (a post that `continues` writes none); the source of
  a turn made again is a live turn of the room. NOT KEPT there, with the reason: "no user turn comes before this
  turn" and the agent's definition being readable (the answering seat's own checks, in its own act); "the room no
  longer lets its agent answer this turn again" (the pack of a room's participation); "the reply is being generated
  now" (a turn exists only once its stream has ended); the queue of attempts, its worker and its hook wait (the
  design: a request turn, and the Gate's held act).
- NOT KEPT here, with the reason: the finish reason of a model (FIX 8617): the caller ends a reply cut by its
  length or a filter with `talk.stream.cancel`, a full one with `finish`. The evidence a model's stream read
  (FIX 3416): it is the step row of the pack that runs the model. The refusal of a recovery kept for the owner to
  read (FIX 11933): the Gate's receipt of the refused firing holds it. Presence frames to live readers (FIX 9537,
  FIX 161): showing a part is the caller's and the host's; this pack saves it first. The inherited audience of a
  retried private thread root (FIX 3149): the audience is Scope's. The check of `regenerates` at a stream's
  opening as well as at its end: it needs turns to read (G50); noted in `keep`.

## The five rules every pack is asked (the shared page of the core's readers)
- An erase leaves nothing: the saved text sits only in `talk.stream.part` rows that go with their writer (proved by a
  scan of every stored row, before and after). A write answers ids, counts, moments and states.
- What arrives is data: a stream's rows stay on one machine; the writer of its turn is the proved actor of the begin.
- The same rows give the same state: the ids of a turn, a message, a session and a stream are made from the act that
  wrote them (`two_machines_that_go_on_with_the_same_turn_make_two_messages_with_two_ids`). A part's key holds its
  order in its stream: the row stays on one machine, and the append expects the version of the stream's row it read.
- An act stays where it was judged: every put and delete is at `cx.place` or at the place of a row inside it.
- Ceilings in code, each named in its refusal (`talk.too_many`): 4,096 people addressed, 4,096 parts of a post,
  1,048,576 parts of a stream (`a_count_the_caller_chose_meets_a_ceiling_in_code_that_the_refusal_names`).

## What stays after an erase, and why
- Of the pack's rows: nothing. `talk.stream` and `talk.stream.part` are keyed under their writer's id and go with
  an erase of that person; they are dropped when the stream ends. They stay on one machine.
- A stream's row holds the typed handles of the people its turn addresses (`TurnPlacing::addressed`) until the
  stream ends. It goes with its WRITER's erase, not with an erase of a person so addressed.
- The Gate keeps a write's answer: `StreamSeen`, `StreamEnded` and `Posted` hold ids, counts, moments and states,
  no word of text. A refusal's text names rules and ids.

## What is NOT done, each with its reason
- Every write and read of a turn, a message, a session and a conversation; `talk.head.move`, `talk.session.close`,
  `talk.room.link_origin`; the kinds `talk.head` and `talk.line`; the two indexes of `once_for`: need G50. The verbs
  are declared and refuse with `talk.keeper_missing` after their own checks.
- Typed handles resolved through the Gate, `talk.not_in_room` through the Gate: need ROSTER.
- The two hooks: not declared. Each ends in a turn's write (G50); the notice also needs the frame of an off-record
  session (G126).
- Shared pins: no home in this build (the lead's ruling); none is declared.
- `talk.stream.default` stays NORMAL (the lead's ruling: nothing is stored before the scan, and the readers are
  the room's roster). No code of this pack reads it yet: a caller chooses by the verb it calls.
- Six keys are declared and read by no code until the keeper: `talk.session.idle_after`,
  `talk.message.split_at` (the plan takes both as `turn_plan::Limits`), `talk.thread.fresh_for`,
  `talk.reply_strips.page_max`, `talk.read.turn_models_max`, `talk.stream.default`. They are declared now because
  other packs build against the seven names.
- Receipt words: `talk.arriving` is the one word an act ends in today. `talk.posted`, `talk.incomplete`,
  `talk.continued`, `talk.regenerated` and `talk.asked_again` are chosen by the plan and written by the keeper's
  run; `talk.complete` (a stream finished) and `talk.head_moved` are ended in by no code yet. All eight are declared
  because other packs read receipts by these names.
- The board's section holds no row: its rows are turns (G50).
- One act that stays open while parts pass (G42): not built in the core.
- A refused idle end is not tried again: the deadline fires once. The stream's rows stay until its writer ends it.
- `PACK.md` (text for models): not written; the brief lists no file.
- `CHOICE` marks carried: `CHOICE[S1-Q1]` A, `CHOICE[TALK-Q1]` A, `CHOICE[TALK-split]`, `CHOICE[TALK-session-age]`.

- The reads' pages: the rules are ported (`room_pages`, `quote_strips`, `conversation_shape`, `turn_preview`); the
  code that turns stored turns into a page is NOT STARTED. Which ported rule binds which of the six reads is read
  from `workspace_roster/rooms/history/pages.rs` with turns to read; it is the keeper's run's.
- Where `talk.read.turn_models` reads a model's name from is not settled (a line for the lead): a turn's row holds
  none.
- The guard of `talk.stream.begin` against an actor that is no person is NOT proved through the base host: the
  set-up's calling pack names no place in its inner call, so it cannot reach a verb whose place is read from the
  input.

## Doubts for the second reader
- NO verb declares a loss, against the brief (a secret leaving on the post and the stream; money leaving, by one
  step, on `talk.turn.ask_again`). The core as built reads `SecretLeaving` as "this verb hands a kept value over"
  and refuses such a verb on a copy that has not joined, where a post must go on; and a verb that can make money
  leave must name a quote and a payer, while sentence 9 says this one takes no hold. A pasted secret meets the scan
  at the put (proved on a part); the paid run is the answering seat's own act.
- `talk.stream.begin` refuses an act whose proved actor is no person (a machine's call, a pack's own job) with
  `talk.not_in_room`: its saved text would be keyed under an id that no person's erase reaches. So a pack that
  streams an agent's reply from its OWN job cannot begin a stream today; how such an act proves the agent it writes
  as is open (a line for the lead).
- The room named in the arguments (`TurnPlacing::room`) is not yet compared with the place the Gate judged the act
  at. The keeper's run reads the roster AT THE ACT'S PLACE and refuses a room that is not that place's.
- The verb's arguments are positional: a field added to a form changes the bytes a caller sends. Three changes were
  published as NAMES lines during this build (the powers; the stream's begin and ends).
- The saved text of a stream is content in a plain table with NO reader rule (TALK-N1 in
  `CORE-CHANGE-REQUESTS.md`). No verb of this pack answers it, and only its writer's own call or the pack's own
  deadline finds the row. By the core's news pages for pack builders, a plain row with no reader rule is given to
  no other pack's entry that hears and to no other pack's hook; whether a door of the core's own hands such a row
  to a person at that place was not checked in code.
- The author of a turn is the proved actor of the act (`cx.actor`), so an agent that acts for a person writes as
  itself.
- `once_for`: an answer of the same author to the same turn stands in the way in both scopes; an answer of another
  author only when both were posted with scope all (the design's carrier, TALK-I5).
- The brief asked for the powers `talk.post` and `talk.read` and for the addressed people in the frame's
  recipients. The core refuses a power that is no verb's name, and reads a frame's recipients as a send that
  leaves the vault. So the powers are `talk.turn.post` and `talk.read.room`, and the people addressed are a field
  of the arguments.

## The names other packs lean on
- The power of a post: `talk.turn.post`. The power of a read: `talk.read.room`.
- `talk.turn.post`: `PostArgs { placing: TurnPlacing, parts: Vec<PartArgs>, end: End }` to `Posted { turn,
  messages, session, head, head_moved, end }`. `TurnPlacing { room, thread, head, answers, addressed, once_for,
  continues, regenerates, started_session }`; every form is in `src/forms.rs`, postcard, fields in that order.
- The kind others hear: `talk.turn` (form `Turn`), and `talk.message` (form `Message`); no row of them exists
  before the keeper.
- The stream: `talk.stream.begin` (`StreamBeginArgs { placing, quote }` to `StreamSeen`), `talk.stream.append`
  (`StreamAppendArgs { stream, text }` to `StreamSeen`), `talk.stream.finish` and `talk.stream.cancel`
  (`StreamEndArgs { stream }` to `StreamEnded { posted: Option<Posted> }`).
- The refusal `talk.already_answered` names the first answer: its hex id is the text after the last space.
- The word every verb that ends in a turn refuses with today: `talk.keeper_missing`.
