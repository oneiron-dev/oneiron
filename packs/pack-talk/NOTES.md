# pack-talk: notes of the first build and of its mend runs (a build ahead of the core's keeper)

## The third mend run (after the third reading)
A reader read the second mend; this run mended its five lines and the lead's rulings on them. What changed:
- A STREAM'S ROW NAMES ONE TURN FROM ITS BEGIN ON (`StreamRow::turn`): the turn the stream goes on with
  (`placing.continues`), else the turn its first hand-over writes, whose id is made from the STREAM's id
  (`stream_text::turn_of_stream`), never from the act of a flush or an end. Every flush and the end write into
  that turn (`StreamRead::turn`; `plan_post` writes a stream's turn under it). Before, a stream begun with
  `continues` recorded a turn that was never written, and the rest of its text could not be posted. Proved over a
  begin with and without `continues`, any number of flushes and each way to end:
  `every_byte_of_a_stream_lands_once_in_order_in_the_one_turn_its_row_names_from_the_begin_on`.
- EVERY VERB THAT CAN HAND A STREAM'S TEXT TO THE ROOM IS DECLARED AS A POST IS. `talk.stream.append`, `finish`
  and `cancel` are judged at the room's place their frame names (`PlaceFrom::Input`) and shown to the people of
  the room (`ShownTo::Input`); `talk.stream.end_idle` is shown to them too and is fired at its subject, the
  stream's row, which sits at the room's place. What today's Gate does with it, at the door, in a room with a
  second member: it binds the room's roster and takes a named member, the writer's append is done, both ends find
  the stream, and a frame that names no place is refused `pack.input_frame`
  (`the_gate_judges_an_append_and_both_ends_at_the_room_their_frame_names_and_binds_the_rooms_audience`).
- `talk.session.close` and `talk.head.move` are judged at the ROOM's place their frame names, as a post is
  (`a_rooms_session_is_closed_and_its_head_moved_only_by_an_act_judged_at_the_rooms_own_place`). A changed call
  form: published as a NAMES line.
- WHAT BECOMES OF A SAVED TEXT WHOSE WRITER LEFT THE ROOM (`turn_plan::plan_hand_over`; see "Data with no copy"):
  a cancel deletes the stream's rows and posts nothing; the idle firing arms the same deadline again; a finish
  and a flush are refused. The writer's leaving is read before every other check of the plan.
- A flush happens only when its cut is over 0 (`stream_text::flush_cut` answers `None` for a text that is one
  piece): with a split of 0 to 3 and a text one character longer, the part is saved as before, and no empty text
  is handed over.
- On a hand-over that goes on with a turn, the people addressed at the begin are not resolved again: such a post
  writes no turn's row, so it addresses nobody, and a person who left since refuses nothing.
- `talk.read.turn_models`: the core now writes the model on the receipt of an act, and a row names its act, but
  the contract hands a body no read of a receipt. Filed as TALK-N4; the marked place stays (`body/kept.rs`).
Each new test was seen failing with its mend taken out (four runs; the failing cases are kept in
`proptest-regressions/`).

Twins this run found and left, each for the lead:
- A stream whose post is refused for another reason than its writer's leaving keeps its text with no way to drop
  it: `once_for` answered by another person since the begin (`talk.already_answered`), the turn it goes on with
  completed or deleted since, a person addressed at the begin who left before the FIRST hand-over. A cancel is
  refused like a finish there, and a refused idle firing arms nothing. The ruling of this run covers the writer's
  leaving alone; no drop and no later look was added for the others.
- The six reads are judged at the caller's place; there Scope narrows the view (TALK-I4). The keeper's run proves
  it at the door.

## Data with no copy
A stream's saved text exists in ONE place: the `talk.stream.part` rows on the machine that took it, until its
turn is written. Two rules guard it when its writer is no longer on the room's roster:
- The writer may `talk.stream.cancel`: the batch deletes the stream's row and every part and posts nothing. This
  is the writer's own word to drop their own text; nobody else finds the row (its key begins with the writer's
  id), and the batch expects the stream's row as the cancel read it.
- The idle firing that finds its writer off the roster posts nothing and drops nothing: it arms the SAME deadline
  again at `talk.stream.idle_after` (no new key, no expiry). So the text is posted, incomplete, at the first
  firing after the writer is of the room again; until then it stays saved under its writer, and it goes with the
  writer's erase.
A `talk.stream.finish` and a flush by a writer who left are refused `talk.not_in_room` and change nothing.
The plan's side is proved on values
(`a_streams_saved_text_is_posted_only_while_its_writer_is_of_the_room_on_every_path_that_hands_it_over`,
`a_stream_ended_with_no_turn_deletes_every_row_of_it_expects_its_row_as_read_and_posts_nothing`). The batch of
the firing that waits is built in `body/stream.rs` (`waiting_on`) and is proved at the door by the keeper's run:
the roster is read only there (ROSTER), behind `talk.keeper_missing` today.

## The second mend run (after the reading of the first mend)
A second reader read the mend below; this run mended its eight lines. What changed:
- A STREAM'S SAVED TEXT IS POSTED ONLY WHILE ITS WRITER IS OF THE ROOM. A post by hand is judged by the Gate at the
  room's place, and the plan judges no writer there. A stream's text is handed over on other paths: by
  `talk.stream.finish` and `cancel` (judged at the caller's place, which may be wider than the room), by the idle
  firing (the pack's own act: no writer is judged at all) and by a flush. On these the plan reads the roster as a
  value (`// NEED[ROSTER]` in `turn_plan::plan_post`) and refuses `talk.not_in_room`.
  WHAT BECOMES OF THE TEXT THEN was ruled in the third mend run: see "Data with no copy" above.
- An end and a flush write at the stream ROW's own place (`kept::StreamRows::place`), where `talk.stream.begin`
  was judged, never at a caller's wider place. A caller whose act's place does not hold the row was already
  answered as if there were no stream (`open_stream`); the door now proves it for `finish` and `cancel` too.
- TWO POSTS THAT GO ON WITH ONE TURN MEET IN ONE ROW: the turn's tail, kind `talk.turn.tail`, key
  `turn_plan::tail_key` (the turn's stored key, then `/tail`: it goes with the turn's erase). It is derived and
  holds the order of the turn's last message as a number, no word of content. Every post that continues a turn
  puts it (`PostPlan::tail`) and expects it at the version it read, or absent (`ExpectedRow::Tail`). The kind is
  declared with the code that writes it, in the keeper's run, as `talk.head` and `talk.line` are. If the keeper's
  forms (G50) give the turn row a count of its own, that row replaces this one.
- Every planned expectation maps to the Store's own form in one place, `ExpectedRow::in_the_store`: a key, and
  `Expected::Version` or `Expected::Absent`. The head's expectation is the head ROW's version (`Standing::
  head_version`), for a post and for `talk.head.move` (`HeadMovePlan::head_version_read`: a twin this run found).
- NOTHING IS REFUSED FOR SIZE, AND NO ACT HOLDS MORE THAN IT CAN STAGE. An append that brings a stream's saved
  text past `talk.message.split_at` plans a FLUSH (`body/stream.rs` `flush`, cut by `stream_text::flush_cut`): the
  text up to the last piece is posted as the next messages of the stream's turn (incomplete; the first flush
  writes the turn, later ones go on with it through the tail row), every saved part is dropped in that batch, and
  the last piece (never empty, never over the split) is saved again as the stream's one part. One piece stays so
  that the stream's end always has a message to carry the end, and so that the messages of a stream flushed along
  the way are exactly the pieces of its whole text split once (a property). The state between two flushes is
  rows only, so a close and a reopen loses nothing. `talk.stream.parts_max` stays a key.
  TODAY'S HONEST STATE: the flush's write is the keeper's (G50). Until then an append past the split is refused
  `talk.keeper_missing` and changes nothing; the stream goes on below the split. So today one stream saves at most
  `talk.message.split_at` bytes, by a refusal that names the missing keeper and not a size.
- A ceiling set to 0 or below reads as 1 (`declaration::ceiling_in_force`). The Setting layer takes a negative
  number for these keys (seen through the base host), and the pack read it as the default, the loosest value.
- The mark on `talk.turn.ask_again` is its own need, TALK-N3. The agent's door asserts the one answer today's core
  gives: `CallAnswer::Held`, then the yes.

The twin this run found and left (`talk.session.close` and `talk.head.move` judged at the caller's place) was
mended in the third mend run, by the lead's ruling.

## The mend run after the second reading
A second reader read the first build; this run mended its lines. What changed, in one place:
- Sentence 9 is NOT PASSED (G50). An act the body refuses proves no "no hold": its door is named for what it proves
  today, the declaration and a refusal before any row.
- No verb declares a loss, and that is the true declaration (the lead's ruling): in the core a loss mark is a rule.
  `SecretLeaving` is the hand-over of a kept value and `MoneyLeaving` asks a quote and a payer; a post hands over no
  kept value and `talk.turn.ask_again` pays nothing itself. The guard of "a secret leaving" on a post is the core's
  write-time scan at the put (sentence 7; proved on a stream's part today). The mark the brief's losses would need
  is filed as TALK-N2 and marked `// NEED[TALK-N2]` at the four verbs.
- `talk.turn.post`, `talk.stream.begin` and `talk.room.link_origin` declare `ShownTo::Input { people, contacts }`
  (the third mend run added the four other stream verbs).
  The Gate fills the audience itself, from the roster of the room (or private thread) whose place is the act's
  place; people a caller's frame names are added to it. The pack reads no roster for it.
- The plan judges no permission for a post by hand: its refusal of a writer the roster does not list is gone
  there (the second mend run put it back for a stream's saved text). The Gate judges the
  power `talk.turn.post` at the room's place and Scope narrows the view. ROSTER stays the need of
  `resolve_addressed` (typed handles, a person addressed by id) and of the reader's side of sentence 5.
- A plan names the rows its batch expects exactly as it read them (`PostPlan::expects_rows`): the stream's row at
  the version its end read (two finishes, or a finish and the deadline's firing, write one turn), the tail row
  of a turn gone on with (two posts that continue one turn never take one order; the second mend run gave it a
  row), and the head row a post moves. An
  end of a stream that saved no text expects the row's version in its batch today.
- A retry is a sibling of the old turn at ITS parent (in a thread: a reply to the old turn, in that thread) and
  never moves the head; another parent is refused `talk.link_refused`. The request turn of `talk.turn.ask_again`
  moves no head either: the old `conversation/turn_actions.rs` queued an attempt and wrote no turn, so the head
  stayed where it was. The request turn follows the head its caller's machine reads (in a thread: the thread's
  tip) as a child off the main line; the reader moves the head with `talk.head.move`.
- The four ceilings are Setting keys, NORMAL, at the old numbers, and a refusal names its key and the value:
  `talk.turn.addressed_max` 4096, `talk.turn.parts_max` 4096, `talk.stream.parts_max` 1048576 (all three refuse
  `talk.too_many`), `talk.read.room_page_max` 256 (a larger ask is served that many, the rest by the cursor).
  The old 1 MiB on one stream's saved text is the key `talk.message.split_at` (default 1048576): past it the text
  is split at the turn and nothing is refused (the brief's choice).
- An Int key whose value does not read as a number of 0 or more reads at its declared default, never at 0.
- `talk.stream.begin` refuses a machine's and a pack's own act (an author is never taken from the input; the saved
  text is kept under its writer and goes with that person's erase), and its text says so. `// NEED[G34]`: an
  agent's reply that arrives in parts through a seat's bridge is a carried call; nothing is built for it. An agent
  that is the proved actor of its own act begins a stream today (proved through the base host).
- `talk.read.turn_models` answers `model: None` behind one marked place, `// NEED[MADE-WITH]` in `body/kept.rs`.
- NOT built, by the lead's ruling: turns as Records of kinds of this pack's own. The pack waits for G50.

Code that no verb reaches until the keeper lands (kept, with its tests, for that run): `quote_strips` (170 lines),
`turn_preview` (109 lines), the cuts of `room_pages` other than `served_page_rows`, and in `turn_plan` everything
but `check_ask`. `#[allow(dead_code)]` sits on `Call::core` and on `Ask` for the same reason.

Twins of the reading's lines that this run found and left, each for the keeper's run or the lead:
- `room_pages::THREAD_LIST_ROWS` (64, an old bound) is a constant that no code reads; it becomes a key with the
  read that uses it. `turn_preview::SNIPPET_SCALARS` (50) is the ported preview's length, no refusal.
- `conversation_shape::SHAPE_RECORDS_MAX` (1,000,000) is a ceiling in code; its refusal now names it.
- Two first posts planned from one reading both open the conversation and a session each: the keeper's batch must
  expect the conversation's record absent, and a row that changes with the room's latest turn.

## What a next run does first
1. When the core admits this pack as the writer of a conversation's kinds (need G50) and gives the scoped roster read
   (need ROSTER): fill ONE function, `body/kept.rs` `keep`. Its comment lists the steps. It reads what stands as
   `turn_plan::Standing`, calls the plans that are already proved (`plan_post`, `ask_again`, `plan_head_move`), and
   answers the batch, with every expectation of `PostPlan::expects_rows` and `expects_no_answer`. No verb changes. Then declare `talk.head`, `talk.line` and `talk.turn.tail` with the code that writes them, add
   the two indexes of `once_for` as the keeper allows them, and take the forms of the four kinds from the core
   (`forms::Turn` and `forms::Message` are this pack's proposal of their fields).
2. Turn each sentence of the gate into its door through the base host. The plan-level tests in `src/tests.rs` are
   named after the sentences they hold and give the cases.
3. Then the two hooks (`talk.save_notice`, `talk.link_new_room`) and the content of the board's section.
4. For the author of a turn, ask the core for the act's proved writer and its class (`core.memory().writer()`: a
   human, an agent, or outside): the plan takes the writer as a value, and today the body hands in `cx.actor.id`.

## The three numbers (on the builders' machine, shared with other builds)
- Lines of Rust: 2,781 of code, tests apart (1,018 of them the six modules ported before this build, `PORTED.md`),
  and 1,307 of tests. The first build added 1,660 lines of code and 712 of tests; the mend run added 103 of code
  (180 in, 77 out) and 117 of tests. The old code the whole crate
  stands for so far: about 8,900 lines (the table below); the brief's row is 25,015 lines, of which 9,902 are dropped.
- The check after a one-line edit, three runs: 0.97, 0.39, 0.39 s. The tests after a one-line edit
  (`tools/test_change.py pack-talk`), three runs: 61.1 s (the first, which built the test programs again), 7.1 s, 5.5 s.
  After the mend run: the check 0.5 s, the tests 6.9 s. 65 tests: 51 in the crate (properties and the
  declaration), 14 through the base host in ONE binary. After the second mend run: 70 tests, 54 in the crate and
  16 through the base host; that run added 162 lines of code (208 in, 46 out) and 144 of tests. After the third
  mend run: 73 tests, 56 in the crate and 17 through the base host; the check 0.6 s, the tests 4.1 s.
  `tools/crate_seconds.sh` was not run: it checks the whole workspace, on a machine seven builders share.
- Files opened outside the crate: about 75 (see the hand-in).

## The gate, sentence by sentence (brief, section 6)
Every sentence that ends in a turn waits for the keeper. What is listed as "held on values" is a property of the pure
plan, not a door: it does not pass the sentence.

| # | sentence | state | test, or the need |
|---|---|---|---|
| 1 | a member posts and reads back; two posts on one head both show, in time order, the head moved once | NOT PASSED | G50. Held on values: `two_posts_on_the_same_head_both_stand_in_time_order_and_the_head_moves_once` |
| 2 | `once_for`: a second answer is refused with `talk.already_answered`, naming the first; scope all too | NOT PASSED | G50. Held on values: `once_for_refuses_a_second_answer_and_names_the_first` |
| 3 | a stream, three parts, a stop; after the reopen and a tick the turn is written, incomplete; `continues` adds messages | NOT PASSED | G50 (the turn's write), ROSTER (the writer is still of the room when the text is posted). Held on values: `every_byte_of_a_stream_lands_once_in_order_in_the_one_turn_its_row_names_from_the_begin_on`, `a_streams_saved_text_is_posted_only_while_its_writer_is_of_the_room_on_every_path_that_hands_it_over`, `of_two_posts_that_go_on_with_one_turn_from_one_reading_the_stores_rule_lets_one_land`. Through the base host today: `after_a_close_and_a_reopen_the_three_saved_parts_stand_and_the_streams_deadline_still_fires`. Held on values: `a_post_that_continues_an_incomplete_turn_adds_messages_to_that_turn_and_writes_no_turn` |
| 4 | a turn that `regenerates` leaves the old one readable; `talk.read.replies` gives both | NOT PASSED | G50. Held on values: `a_turn_that_regenerates_another_is_a_new_turn_and_the_old_one_stays` |
| 5 | a member who joined later does not read the older quoted message; a reader off the roster reads no turn | NOT PASSED | G50, ROSTER (the reader's side, and typed handles). Held on values (the people addressed only): `the_plan_judges_no_writer_and_the_people_addressed_are_resolved_under_the_roster` |
| 6 | erasing a turn erases its messages, its rows in `talk.line` and its place in the strips | NOT PASSED | G50 |
| 7 | a turn with a planted secret meets the scan before it is stored; a stream's saved text is in no change that travels | NOT PASSED | G50 for a turn's text. The second clause PASSES: `the_saved_text_of_a_stream_stays_on_the_machine_that_takes_it_while_a_note_at_the_same_place_travels`. The scan meets a stream's part today: `a_part_whose_text_holds_a_planted_secret_meets_the_cores_scan_before_it_is_stored` |
| 8 | a stream's saved text exists on one machine until the turn is written; the job writes it at the latest `talk.stream.idle_after` after the last part | NOT PASSED | G50 (the job's write), ROSTER (the job posts for no writer who left the room; the text then stays saved and the same deadline is armed again). The first clause as in 7. No stream holds more than one message's bound: `a_stream_flushed_along_the_way_posts_every_byte_once_in_order_as_the_pieces_of_its_whole_text` (values), `an_append_that_brings_the_saved_text_past_the_split_plans_a_flush_and_until_the_keeper_changes_nothing` (the door, today's refusal). The deadline itself: `an_open_streams_one_deadline_is_armed_at_the_begin_moved_by_each_append_and_fires_idle_after_the_last_part` |
| 9 | `talk.turn.ask_again` takes no hold and makes no paid call; no verb touches a Grant, a key or a roster | NOT PASSED | G50. Held on the declaration (no verb names money, a port, a loss or a guarded effect, and none is a Grant's, a key's or a roster's): `no_verb_declares_money_a_port_a_loss_or_a_guarded_effect_and_ask_again_is_refused_keeper_missing_before_any_row`. Through the Gate the act is refused before any row, which proves no "no hold"; the keeper's run proves it after a request turn that is written, in a vault with an open line. Held on values: `ask_again_plans_a_turn_with_no_text_that_addresses_the_author_and_names_the_old_turn` |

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
- The mark of a key: BUILT; the eleven keys are NORMAL.
- G50: missing; it blocks sentences 1 to 9. The roster read: missing; it blocks typed handles and the reader's
  side of sentence 5.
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
- The counts a caller chooses meet a Setting, and the refusal (`talk.too_many`) names the key and its value: people
  addressed, parts of a post, parts of a stream
  (`a_count_the_caller_chose_meets_the_value_of_a_setting_and_the_refusal_names_the_key_that_lets_it_through`).
  One ceiling in code, named in its refusal: `SHAPE_RECORDS_MAX`, the records one conversation's shape is built from.

## What stays after an erase, and why
- Of the pack's rows: nothing. `talk.stream` and `talk.stream.part` are keyed under their writer's id and go with
  an erase of that person; they are dropped when the stream ends. They stay on one machine.
- A stream's row holds the typed handles of the people its turn addresses (`TurnPlacing::addressed`) until the
  stream ends. It goes with its WRITER's erase, not with an erase of a person so addressed.
- A stream whose writer left the room stays saved until that writer cancels it, is of the room again at a firing,
  or is erased ("Data with no copy").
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
- Five keys are declared and read by no code until the keeper: `talk.session.idle_after` (the plan takes it as
  `turn_plan::Limits`), `talk.thread.fresh_for`, `talk.reply_strips.page_max`, `talk.read.turn_models_max`,
  `talk.stream.default`. They are declared now because other packs build against the names. Six are read today:
  `talk.stream.idle_after`, `talk.message.split_at` (an append reads it to plan a flush) and the four ceilings.
- Receipt words: `talk.arriving` is the one word an act ends in today. `talk.posted`, `talk.incomplete`,
  `talk.continued`, `talk.regenerated` and `talk.asked_again` are chosen by the plan and written by the keeper's
  run; `talk.complete` (a stream finished) and `talk.head_moved` are ended in by no code yet. All eight are declared
  because other packs read receipts by these names.
- The board's section holds no row: its rows are turns (G50).
- One act that stays open while parts pass (G42): not built in the core.
- An idle end refused for another reason than its writer's leaving is not tried again: that deadline fires once,
  and the stream's rows stay until its writer ends it (a twin named under the third mend run).
- `PACK.md` (text for models): not written; the brief lists no file.
- `CHOICE` marks carried: `CHOICE[S1-Q1]` A, `CHOICE[TALK-Q1]` A, `CHOICE[TALK-split]`, `CHOICE[TALK-session-age]`.

- The reads' pages: the rules are ported (`room_pages`, `quote_strips`, `conversation_shape`, `turn_preview`); the
  code that turns stored turns into a page is NOT STARTED. Which ported rule binds which of the six reads is read
  from `workspace_roster/rooms/history/pages.rs` with turns to read; it is the keeper's run's.
- `talk.read.turn_models` answers no model's name (`// NEED[MADE-WITH]`). It names the model of a TURN, so it
  waits for the turn (G50). The core writes the model on the receipt of the act that wrote a row, and the row
  names that act (its stamp's basis), but the contract hands a body no read of a receipt: TALK-N4. The keeper's
  run answers, for each turn of the page, what that read says of the act that wrote the turn's first message. A
  stream's part is no turn and has no model of its own (a person's or an agent's own act saves it), so no door
  was built on it. This pack reads no row of another pack for it.
- The refusal of `talk.stream.begin` for a machine's or a pack's own act is NOT proved through the base host: the
  set-up's calling pack names no place in its inner call, so it cannot reach a verb whose place is read from the
  input. The agent's door is proved:
  `an_agent_that_is_the_proved_actor_of_its_own_act_begins_a_stream_and_its_row_is_kept_under_the_agent`.

## Doubts for the second reader
- RULED by the lead (see the mend run above): no verb declares a loss (TALK-N2 is filed); `talk.stream.begin`
  refuses a machine's and a pack's own act (`// NEED[G34]`).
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
- A frame of `talk.turn.post`, `talk.room.link_origin` and the stream's `begin`, `append`, `finish` and `cancel`
  may name an audience of people and contacts (`ActInput::audience`); every other verb refuses one
  (`pack.input_frame`).
- Every write that names a room, and the stream's `append`, `finish` and `cancel`, name the ROOM's place in their
  frame (`ActInput::place`) and are judged there; a frame of theirs that names no place is refused
  `pack.input_frame`. The six reads act at the call's place.
- The four ceilings: `talk.turn.addressed_max`, `talk.turn.parts_max`, `talk.stream.parts_max`,
  `talk.read.room_page_max`; `talk.too_many` names the key. A post that `regenerates` names the old turn's parent
  as its `head` (in a thread: the old turn) or is refused `talk.link_refused`.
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
