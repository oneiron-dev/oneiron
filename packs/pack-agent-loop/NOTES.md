# pack-agent-loop: notes of the first build, its three mends and the first parts of its window

The pack `loop` is our own seat: it fills `dispatch.seat` of agent-dispatch. The first try opens the step and
commits the request digest and the one try that sends it. The second sends `model.generate.unkept` once, heals
the reply and commits it in the closed part. Both parts are written FROM the row that woke the run. A request
that may have left is never sent again by the loop.

On a native `dispatch.advance` by the agent, the waiting reply can now progress without sending another model
request. A later try calls `codemode.execute` under the proved caller at the step's place. The agent, dispatcher
and seat must all hold the power of each guest call. With no proved agent or no Code Mode entry, a program still
ends `NotCarried` (`loop.program_not_carried`). This is not a carry session for unattended work.

`StepClosed.acts` keeps the Code Mode run id. A review wait resumes that journal, not the program from scratch.
A program ended on a held inner act is terminal: the next model step sees a notice, not a resume. A Gate hold of
the outer verb itself waits on the Gate. A finished program or a guest error gives the next step a bounded console.
A successful reply with room speech posts it under the step's speech key and keeps the turn id. A speech-only or
explicit rest ends the run. Only a waiting closed part can change, by version.

## The three numbers (on the builders' machine)
- The carried part's run (Sun 6 Dec, agent-loop-5): code +35 lines (`body/carry.rs` 32, one in `body/mod.rs`, two in `lib.rs`), comments
  re-marked from G34 to CARRY-SEAT; tests +225 lines (`tests/agent_loop/carried.rs`, five doors through the base host). After the merge of the carried call
  `tools/test_change.py pack-agent-loop` 83 passed in 379.8 s (build 195.2 s, run 184.6 s) with the load average
  near 63 (other builders' builds); a warm build of the test binary after adding one test file 11.7 s.
- The third mend (Sun 6 Dec): code +72 -34 lines (run.rs +32 -13, window.rs +33 -19, declaration.rs +5 -1, forms.rs
  +2 -1), tests +108 -17 (five doors new or renamed and sharpened). After a one-line touch `cargo check -p
  pack-agent-loop` 0.48 s; `tools/test_change.py pack-agent-loop` 83 passed (57 in the library, 26 doors through the
  base host) in 23.3 s, the doors 18.6 s, with the load average near 15.
- Lines of Rust: the second mend and the window's first parts added 614 lines of code and removed 101 (window.rs
  232, forms 236: the window's forms and the published forms of the four reads it makes; run.rs +84 -87), and 336
  lines of tests (removed 19). Earlier runs: about 2,500 lines of code and 1,030 of tests; `tools/check_budget.py`
  counts 4,702 and 1,553 now.
- After a one-line touch: `cargo check -p pack-agent-loop` 0.53 s, `cargo test -p pack-agent-loop` 19.9 s (load
  average near 13). `tools/test_change.py pack-agent-loop`: 79 passed (58 in the library, 21 doors through the base
  host), 122 s with the load average near 129 (other builders' builds), 14.5 s on an earlier run of this mend.
- The doors install the real `model-routing`, and where a window part is proved, the real `recall-ranking`,
  `agent-definitions` or `context-board` (dev-dependencies).

## The gate, sentence by sentence (the brief, part 6)
| # | Result | Test or need |
|---|--------|--------------|
| 1 | PART | Through a bridge of the tests, as the core allows it (ONE FORWARD A STEP): `two_independent_steps_each_forward_one_call_and_land_two_acts_of_the_member_carried_by_the_bridge` (two independent steps: nothing splits one program or journals between them; the loop's `carry::carried_step`; the caller a member). NOT PASSED on the seat: CARRY-SEAT (a seat reaches no carry session; `todays_limit_the_loops_step_in_a_seats_fill_reaches_no_carry_session_and_lands_nothing_carry_seat` pins it). The step row under the pack's own Grant is written (sentence 4's and 6's doors write it) |
| 2 | NOT PASSED | G60 (a call's stable id across tries) and CARRY-SEAT. The pure rule is built: `replay::{call_id, replayed}` (properties `a_calls_id_is_the_same_on_every_try_...`, `the_first_changed_call_cuts_the_step_...`) |
| 3 | NOT PASSED | G40 (a parked try woken with the held act's answer), CARRY-SEAT, and the carried call's run 2 (a held forward) |
| 4 | PART | `a_reply_inside_one_fence_with_a_made_up_console_block_keeps_its_program_and_the_block_is_in_no_row` proves the heal and that the block is in no row; `a_healed_reply_is_counted_once_against_its_model` and `a_healed_reply_the_write_time_scan_refuses_is_not_counted` prove the heal reported to model-routing 0.2.0 (`model.heal.report`). NOT PASSED: the program runs (CARRY-SEAT) |
| 5 | NOT PASSED | G60 and CARRY-SEAT. The pure post id is built: `replay::speech_id` |
| 6 | PASSED | `a_second_reader_with_no_grant_at_the_runs_place_gets_no_step_and_a_reader_at_that_place_gets_them` |
| 7 | PASSED as far as the sources are known | `erasing_the_message_a_step_was_made_from_erases_the_step_rows_with_the_reply_they_kept`. NOT PASSED: the erase of what the view served the step (NEED-NOW record_served) |
| 8 | NOT PASSED | G83 (the run's line and its holds); CARRY-SEAT for a paid act of the program |
| 9 | PART | Secret, step half: `a_reply_that_repeats_a_planted_secret_meets_the_cores_write_time_scan_at_loop_step`. Own-row half, on the declaration only: `the_packs_own_grant_lists_only_its_entries_its_moments_the_model_call_the_windows_reads_the_heal_report_and_read` (it lists powers; no own act of the pack exists yet to try through the base host). NOT PASSED: the turn's half and the actor half (CARRY-SEAT) |

The doors every pack owes: installed and used with no step by hand (every door: install and a tick); close, reopen and
tick (`a_try_made_again_after_a_close_a_reopen_and_a_tick_makes_no_second_step_and_no_second_model_call`); a second
reader (sentence 6); an erase (sentence 7, with the body in the build: an erase with the body switched off is not
tried in this run). And: `a_reply_that_does_not_heal_is_kept_as_a_step_and_the_try_parks_on_the_first_retry_wait`.

The mend's doors (`tests/agent_loop/tries.rs`, each failed on the unmended tip): the model is sent the waking
message's words and no row key or run id; a cause the view does not show makes no model call; a request not
confirmed is sent once over a close, a reopen and three ticks; a conclusive failure ends the run after one call; a
wake past its wrap time ends landed with no call; a rate limit parks on the first retry wait; a reply the core's
write-time scan refuses is not sent again by a later try.

The second mend's doors (each red on the unmended tip first: `before-mend.log` in the builder's job folder): an
outage or a sign-in the provider answered parks on the first retry wait; the opening try handed again leaves the step
open and the named try sends once; a task's wake sends its brief and a task with no brief makes no call; a healed
reply is counted once against its model, and a healed reply the write-time scan refuses is not counted; a memory
written between the opening and the sending try rides and does not reopen the step; a paid offer is never called; and the unit test `only_an_unknown_outcome_is_not_confirmed`
(the timeout that started no request: see below). The window's doors (`tests/agent_loop/window.rs`): recall serves
the new turn's memories by their words with no key; the window answers prefix, board, new turn, memories, opener and
the seat sends its very messages; the prefix keeps the claim rule and names only the wakes that exist; a child's
instructions lead its prefix and an unseen definition makes no call; the board's state rides and names the rows its
lines show.

The stand-ins of the tests: agent-dispatch's try (`dispatch.try`, the port's forms of agent-dispatch's newest names,
CHANGED-7), as seat-endpoint's tests build it; the model's filler of `model.slot` as model-routing's own test filler
answers (a served reply with a stop). No request leaves the machine.

## The old lines each piece stands for (old paths at commit fc850abbb26)
| Piece | New | Old |
|-------|-----|-----|
| The declaration (REWRITE) | `declaration.rs`, `lib.rs` | `engine_executor/mod.rs` 129, `types.rs` 603, `setting_keys.rs` 21 (753) |
| What is kept of a step (REWRITE) | `forms.rs` (own part), `steps.rs`, `body/steps.rs` | `code_run/storage/records.rs` 851, `engine_executor/record.rs` 578, `record/step_digests.rs` 37, `record/caller_task.rs` 80, `capture.rs` 256, `step_evidence.rs` 219, `reply_evidence.rs` 221, `checkpoint_read.rs` 209, `store.rs` 949, `store/` 216 (3,616) |
| The order of a step (PORT, its first half) | `body/run.rs` | `repl.rs` (the part not in `step_moves`), `repl/turn.rs` 233, `driver.rs` 511, `session_refusal.rs` 22 |
| The replay (DROP; its pure rule kept) | `replay.rs` | `host/deadline_replay.rs` 722 and its folder 395, `resume_divergence.rs` 300, `record/replay_hash.rs` 283 |
| The moments (REWRITE) | four verbs in `declaration.rs`, `body/mod.rs` | `turn_hooks.rs` 160 |
The pure modules are in PORTED.md.

## Rules kept, and choices made
- LOOP-I2 and the journal of a request (old `models/media/calls.rs`, FIX 2245): the opened part (the request's
  digest, `calls_at`: the `landed` of the one try that sends it) commits in a try of ITS OWN before the request
  leaves; that try sends nothing and parks with no wait. The sending try commits the closed part with the reply. Any
  other try that finds the step open and not closed closes it `NotConfirmed` and sends nothing: a stop between the
  answer and the commit never sends a request twice. The digest covers what the step is ABOUT: the row it is written
  from with its words, the prefix, the opener and the kept steps; never the parts a query reads (the board's state,
  MEMORIES), so a matching row that arrives between the two tries rides in what is sent and does not reopen the step
  (the third mend; before it a steady stream of rows could keep a step from ever sending). When what the step is
  about changed after it opened (the source redacted, a step erased) the step closes `Waits { on:
  loop.request_changed }` with nothing sent; the next try opens the next step from the rows as they stand. When G34 lands the program's acts run after the closed part's
  reply is kept (marked in `closed_after`).
- THE TASK the model reads is the words of the row the step is written from, as the view serves them: a message's or
  a child's prompt's text (a Memory record); for a task (an entity) its DOCUMENT, its brief, under its name, read with
  Memory's own read of a document (`CoreCalls::memory().read_document`: the view gives every edit or none; no power
  of the tasks pack's). No row key and no internal id is sent (the old request led with the run's id; it is
  dropped). A row the view does not show, a task with no brief shown, or a row with no words: no model call; the run
  fails `loop.cause_not_shown`.
- THE WINDOW (the person-window design, section b): `loop.window` is a read and the ONE builder of a person's window;
  `loop.seat.run` builds every request through it in the same act (`body/window.rs`), so the verb's answer and what is
  sent are the same bytes (a door proves it). Every part is read from rows the act's view gives, or is this pack's own
  text and Settings; nothing a caller hands in becomes text. The messages carry the parts in the order 1, 5, 3, 4, 6, 7
  (the new turn, then the run's own steps, then the board's state in the dynamic tail; the marked place
  `NEEDS[C1]` in `body/window.rs` says where the new turn moves when talk's log and the fold join land). Built today:
  1 the stable prefix (a child's definition's instructions by `agentdef.get` LEAD it; a version not shown makes no
  call, `loop.definition_not_shown`; then the wire's teaching, `loop.language` and the opener's grammar once, which
  keeps the old claim rule whole: `room.claim` first, HeldBy or NotAddressed means no ordinary room reply, and names
  only the wakes this pack opens; review and channel join when those wakes exist); 3 the log as the run's own kept steps; 4 the board, state
  only, by `board.frame.peek` (the read twin of `board.frame.build`: the window writes nothing, so no frame is kept;
  its rendered state part rides as the board renders it, row handles included, with the keys of the rows its lines
  name); 5 the new turn (after the board, before the run's own steps that answer it); 6
  MEMORIES by `recall.ask` for the new turn's words at the act's place (the source row left out; of the reply only
  its rows served are used, so recall's `withheld_by_floor` and the keys of rows cut never reach a message); 7 the opener `<turn wake="task|inbox|room" response="optional"/>` from the wake's class, on the opening
  request only, with no clock and no row key (old `engine_executor/repl/request.rs`, FIX 15011: the old line carried
  `now=`; a clock read would also change the request's digest between the try that opens and the try that sends).
  Marked places, never stand-ins: the kit (`NEEDS[persona.kit.compile]`: persona publishes no kit compile), the
  board's grammar (no read of it is published), the epoch and the talk log (`NEEDS[C1]`), an agent's own run's definition
  (`NEEDS[agent-definitions]`: the seat's input names a person, and no read leads from it to a definition), the
  left-out counts (`NEEDS[C2]`), the agent's fold tools (after the core's G82 run, C3: none built). The one exit to a
  model stays `NEEDS[R8-LEAVE-JUDGE]`. The request names the role it is bound to; model-routing chooses the OFFER
  and names its route in its answer; this pack judges no route and no level. A window whose MEMORIES change between
  the try that opens and the try that sends closes the step `Waits { on: loop.request_changed }` with nothing sent.
- The source of a step is the row agent-dispatch writes its wake from (its names, CHANGED-5): a child's prompt; for
  a cause of kind `tasks.fact` the task's entity (the first 33 bytes of the fact's key); else the cause row itself.
- LOOP-I3: a closed step is not run again: a try that finds the run's last step ended (`Rested`, `Declined`,
  `NotCarried`) answers as it ended and makes no model call (the reopen door).
- LOOP-I4: a console block the model wrote is in no row: the kept reply is the text the heal cleaned (the program,
  then the speech), so the kept reply and the kept program never disagree; a reply that did not heal keeps no word,
  and its refusal goes back to the model. The closed part keeps the model model-routing says served
  (`ServedBy.model`, read from the answer's head). The model is called with `model.generate.unkept`, so the Gate keeps
  no copy of the reply either.
- LOOP-I5 and LOOP-I6: no count of steps ends a try; a try opens a step or sends it, then parks. THE STRICT RULE IS
  FOR AN UNKNOWN OUTCOME ONLY (the lead's rulings A1 to A3 of the second mend; one function, `run::after_refusal`):
  a word that says nothing left (no offer, all cooling, the offer cooling, the offer changed, rate limited, quota
  spent, not sent, route refused) AND a failure the provider ANSWERED that a wait may change (an outage:
  `server_error`, `empty`; a sign-in: `auth`, `seat_signed_out`; `outside::MODEL_WAITED_OUT`) close the step waiting
  and park on `loop.retry_waits`; a `model.failure.timeout` whose sentence says it STARTED NO REQUEST (model-routing's
  `walk.rs` and `attempt.rs`: the deadline had passed at the bind or the attempt, or every offer rests past it;
  `outside::MODEL_TIMEOUT_SENT_NOTHING`) ends the run landed under a wrap (the call's deadline is the wrap) and parks
  with none; a word whose end is known and that no wait changes (invalid request, context exceeded, content filtered,
  unsupported; paid by use, unpaid, schema not met, ...) closes the step `Failed` with the word, as does a refusal
  of the core's; every other word (`model.not_confirmed`, a cut after the send, a timeout after a send, a word this
  build does not know) and an answer not at hand close it `NotConfirmed`, never sent again. On this bench the
  no-request timeout is not reached through the walk (the seat's own wrap check runs at the same moment and lands
  first), so it is proved on the rule itself. The opening try handed again (an earlier `landed` than `calls_at`) has
  sent nothing: the step stays open and the try parks; only a LATER try closes it not confirmed.
- PAID ROUTES (the chief's order B1): until a request is journalled before its send (the core's c-sendmark-1,
  LOOP-JOURNAL-BEFORE-SEND), this seat admits FREE AND PLAN ROUTES ONLY: its Grant asks neither
  `model.attempt.paid` nor `model.attempt.paid.unkept`, so no paid attempt runs in its call, and a door with only an
  offer paid by use proves no request leaves.
- THE HEAL REPORT (the chief's order B2): each healed reply is reported with `model.heal.report { model, repairs }`
  (model-routing 0.2.0; a seat's power) against the model that served it; `repairs` counts each cleaning once and
  each console block thrown away. It is made only AFTER the closed part stands: the try that closes a healed step parks
  with no wait, and the try right after it (its `landed` one past the sending try's) reports; a closed part the
  write-time scan refuses never stands and is not counted, and a later try does not count it again. A report refused
  leaves the step as it is. The same try handed twice with the same bytes would report twice (as it would send twice:
  what is not done).
- THE OWNER'S RULING OF 28 NOV (no limit on approved work): the last of `loop.retry_waits` repeats with no count that
  ends the run; a reply that does not heal parks on the same waits (never at once).
- LOOP-I5's wrap exception (the design's part 9): a job's wake at or past `wrap_at` ends the run `Ended` with the
  receipt `loop.landed`, no new work and no model call.
- CHOICE[LOOP-role]: our own agents' turns are bound to model-routing's role `chat` (the definition names no role).
- CHOICE[cycle-context-folding]: the log is sent unfolded (`fold.window` is not called: it folds talk's turns, C1).
  The board rides through `board.frame.peek`; agent-dispatch's Grant must hold it, with the window's other reads
  (DISP-N5; a line for the lead).
- WHAT A MODEL READS: the loop sends only what its view served it and the run's own kept steps; it chooses nothing of
  its own about which rows may leave the vault. It leans on the core's default for a hosted model reading an identity
  row (the continuity plan's R8; the owner's open card KIT-MAY-LEAVE-DEFAULT). The one place the window leaves is
  marked `NEEDS[R8-LEAVE-JUDGE]` in `body/run.rs`: no filter and no level check of the pack's own.
- The Grant the pack asks for itself: its three entries, its four moments, the model call's three powers (the call and
  the two calls of its walk, `model.bind` and `model.attempt.free.unkept`), the window's reads (`recall.ask`,
  `agentdef.get`, `board.frame.peek`), Code Mode's read `codemode.view`, the heal report (`model.heal.report`) and the
  core's read (to read the run's steps and the row a step is written from). `codemode.view` is for a plan of recall's
  that holds a program: it runs as the agent, agent-dispatch and this pack. The update that asks for it waits for the
  Owner's yes; while one of the three does not hold it the effort's own plan answers the window's recall, and the reply
  names `grant.missing_power`. Another pack's read in such a plan needs its own power of all three, which no Grant here
  names. The model powers are NEEDED TODAY: the core asks the filler's Grant for
  every onward call (`core/core-gate/src/call/nested.rs`, the nested call's narrowing); they are dropped when
  `CoreCalls::forward` exists. For native advances both packs also ask for `codemode.execute`, `codemode.resume`,
  `notes.create`, `notes.list` and `talk.turn.post` (in addition to reading the wake). LIMIT TODAY (agent-dispatch's DISP-N12,
  the core's c-workwait-1 piece 4): a try of the dispatcher's work has no person and the dispatcher holds READ at the
  vault's reach, so inside such a try this seat, holding READ, is shown a Memory row of ANY world, not only the run's
  place. READ stays (no run starts without it); the pack leans on no row outside the run's place.
- `loop.step` is a pack TABLE written FROM its source, not a Memory record as the brief's section 2 wrote: a step is
  the run's journal (which request was sent by which try, and what came back), not the vault's knowledge, so search
  owes it nothing; the erase of its source still takes it (the reader rule ReadersOfSources and the source named at
  the put, sentence 7's door).

## What stays after an erase, and why
- The erase of the message a step was made from takes both parts of the step (the reader rule ReadersOfSources and
  the source named at the put); the door scans every stored row for the reply's words after it.
- The Gate keeps the answer of the run entry (`SeatEnded`): an end and words of this pack, no content.
- What the view served the step (the board's frame, other messages) is not a source yet: NEED-NOW record_served.
  Since the third mend the opened part's digest holds no hash of a memory's or a board row's words (it covers only
  the source row, the prefix, the opener and the kept steps), so an erase of such a row leaves no fingerprint of it in
  a step it did not write.

## The carried part (run agent-loop-5, Sun 6 Dec 2026): what the core gives, why the seat cannot reach it, the plan
- WHAT THE CORE BUILT (c-carried-1, 1b; the shared core page "Carried calls"): a session opens in the commit of a
  PERSON's own call, through the door, of a verb its pack declares as a carry entry, whose answer enqueues the
  bridge's OWN run (core-gate `call/work.rs`, `carry_session_opened`: `ProvedActor::Person` and `Origin::Host` only);
  `CoreCalls::forward` serves an act whose origin is a try of that run (core-gate `call/nested.rs`, `live_session`:
  `Origin::Work` only).
- WHY THE SEAT CANNOT REACH IT: `loop.seat.run` is a fill of `dispatch.seat`, called inside agent-dispatch's try; a
  fill's act is `Origin::Nested`, so every forward of this entry is refused `gate.not_a_carry_entry`. And an agent's
  run is started by a wake (a hook's enqueue) or a child's start, never by the agent's own door call, so no session
  would open for it even in the dispatcher. Need CARRY-SEAT (CORE-CHANGE-REQUESTS.md): a session for an agent's run
  that the dispatcher starts, its caller the agent (the root G31 and G76 share), reached by the seat's fill, the fill
  still answering `SeatEnded`. A probe through the base host (three scratch packs, not kept in the tree) shows it: in
  a bridge's own run try `carry_session()` is live; a fill called inside that same try reads none, and its forward
  of the bridge's declared target is refused `gate.not_a_carry_entry`.
- NO `CarryDecl` IS DECLARED on this branch: one on `loop.seat.run` would be admitted (a fill entry is not
  direct-only) and would show the Owner a carry line at install that never opens. Its targets must also name packs
  in force at install (core-pack `build.rs`, `carries_admitted`), while an agent's program reaches whatever its agent
  holds: which packs a seat may carry for is part of CARRY-SEAT's answer.
- ONE FORWARD A STEP (the chief's word of 11:46: the Gate's code is right, the page's line was loose): after ANY
  answer of a forward, a write's Done included, the step forwards nothing more; a program of two calls runs as two
  steps, each its own act. A later core row (a forward whose answer is withheld sets no carried answer) may allow
  several withheld writes a step: marked NEEDS[CARRY-WITHHELD-WRITES] in `body/carry.rs`, nothing built for it.
- BUILT (this run): `body::carry::{CarriedCall, carried_step}`, the step's forward, written so it works the moment a
  try holds a session: a call of a verb of this pack's own gives the work up with `loop.carry_own_pack` and an empty
  answer before any forward (a work not taken again ends, it does not stand failed for a person); the
  one call is forwarded with no narrowing of its own and no caller named; whatever the forward answers (Done, a
  refusal read by nothing but its end, held, not at hand) the step ends `NextMove::Done` with nothing. The forward's
  id is the Gate's, so `replay::call_id` is not used by it (G60). Proved through the base host with a bridge pack of
  the tests (its entry a member calls; its run runs the step): two independent steps land two acts of the member
  with the bridge on the carriage; a call the member's Grant lacks is refused `grant.missing_power` as the member's
  own; the Owner's send is refused `gate.carry_would_hold`; a call of `loop.steps` gives its work up with the loop's
  word (Run's row of the work: cancelled, the word its try's cause), nothing waits, and no forward is made; the step run in a seat's fill inside the bridge's live run reaches no session and lands nothing
  (the `todays_limit_` door of CARRY-SEAT). The seat's entry does not call it yet: it has no program's calls until
  the runner is joined (G23) and no session until CARRY-SEAT.
- THE PLAN WHEN THEY LAND (the chief's lines of 11:20, (a) to (d)): the closed part with the reply is committed first,
  in a try of its own (the journal, as built); the program runs in the NEXT try as a guest of the in-program runner
  (G23, c-runner-join-2b), each of its imports answered by `CoreCalls::forward` under the session, never `call_verb`
  and never under this pack's Grant (it holds no power of the program's acts). A step handed an answer (any Done; after
  c-carried-1c any refusal, read by its word alone) forwards nothing more, calls no verb or port, stages nothing,
  writes no row, enqueues nothing, leaves nothing and answers nothing. READ THEN WRITE: this pack cannot tell before
  the first forward that a program reads then writes (the guest's imports arrive one at a time; code-mode's check is a
  type check, not a plan), so the step handed the read's answer ends there and the run's answer says why, with a word
  declared with that build. THE OWNER: the Owner's forward asks, so the Gate refuses it `gate.carry_would_hold`; the
  Owner calls the target directly, and the doors use a member as the agent's caller. THE ACTS' IDS: the forwarding try
  writes no row and the next try is handed no forward's id, so until the answer's way back (run 3) `StepClosed.acts`
  names none; the receipts name the carriage (bridge, pin, session, step).
- STILL SAID: FREE AND PLAN ROUTES ONLY until c-sendmark-1 (`a_paid_offer_is_never_called_and_the_seat_holds_no_paid_power`
  stands); DISP-N12 (the declaration's comment on READ).

## What is NOT done, each with its reason
- A STOP OF THE SENDING TRY ITSELF: when the try that sends is handed again with the SAME bytes (its entry's commit
  lost after the model answered), the pack cannot tell it from the first: the opened part names it as the sender.
  On the builders' bench the same try handed again sent a second request (the outer act is new each time there, and
  the Gate's record of the inner off-the-record call did not answer it as made before). What closes it: a mark
  committed before the send in an act of its own that the same try's rerun sees (NEED-NOW journal-before-send),
  or the Gate answering the rerun's inner call as not at hand (then it closes not confirmed, as the body reads it).
- Carrying programs from unattended dispatch work with no proved agent (CARRY-SEAT).
- A note to a parked run, and a steer or an interrupt between steps (G162: `CoreCalls` has no note-to-try):
  `loop.seat.note` answers `taken: false`; `step_signals` is ported and not applied.
- The four moments are declared and answer nothing; the loop does not call them around a step (G111, and the
  dispatcher holds no power for them: L2 in the first build's lines for the lead).
- The ported `model_request::resumed_reply_text` names a wait's id in hex; it is not called today (it comes with G40
  and CARRY-SEAT): when it is, the id must not ride to the model.
- The board's frame, the fold's window, the self brief, signals and interrupts (`step_signals`), continuations: the
  pure parts are ported (PORTED.md); the reads behind them are other packs' verbs the dispatcher does not hold for its
  seats yet (DISP-N5).

## Names other packs lean on
NAMES.md in the builder's job folder holds them all: the three entries of `dispatch.seat`, the kind `loop.step` and its
forms, the read `loop.steps`, the four moments, the six keys, the words.

## A child's recorded context (`body/window/fork.rs`, `body/window/offered.rs`)
- A child's start carries an anchor, never instructions. For a child's run every window asks `agentdef.resolve` for the
  context RECORDED for that child (`Run`, the id in the run's own reference), never for a new choice (`Select`). No
  recorded context, or an agent-definitions from before that read (`gate.no_such_verb`): the version the start names is
  read as before, and the request and its digest keep their bytes. Any other answer than the whole context is
  `loop.definition_not_shown`: nothing is sent, and no other definition takes its place.
- `RequestParts::assemble_fork` puts the rendered instructions once before the teaching. A `function` is given no board
  and no MEMORIES, and neither is read for it; every other kind is given both, as fresh as before.
- The models go as `Bind::Scoped` (a role and an ordered list, model-routing's own case): it narrows and orders what the
  role is bound to and lifts no check. A list asked for and empty admits none; no list at all is `Bind::Role`.
- The tools of the chosen connectors come from two places. A host may install its own (`AgentLoop::with_local_tools`):
  their actual specs ride in the request. Where the tools pack is installed, `tools.catalog` gives names and states:
  they are told by name in the teaching, and no spec is made of one. This pack's Grant does NOT ask for that read's
  power, nor does agent-dispatch's: until the Owner gives it to both, the read is refused and is no candidate. No host
  installs a tool today. A tool described is no Grant, and no native tool call of a reply is run.
- The opened part of such a step (`StepPart::OpenedInContext`, shown as `StepShown::InContext`) keeps the versions in
  order, the fingerprints of the system text as sent and of the last change, and the choices: no word of a definition.
  The digest covers them, so what the step opened with is what is sent, or the step closes `loop.request_changed`.
- The doors are `tests/fork_context.rs`. Their `agentdef.resolve` is a stand-in at its published wire, in the real
  agent-definitions' body: it goes when that pack answers the read itself.

- A run that an edit request woke settles THAT request, by the loop's own call (`body::note`, `program::settle_note`): the
  model rests with one JSON object of its words (`apply` or `suggest` by the request's mode, or `answer`), and the request,
  the note and the passage come from the delivery and a fresh `notes.edit_request.read`, never from the model. A field
  more, or the other mode's, calls nothing and is told as `notes.not_allowed`. The words stand on step rows alone, which
  are written from the note and go with it.
- A program of such a run only reads (`notes.edit_request.read`, `notes.brief.view`, `notes.suggestion.list`), and one that
  Code Mode kept goes on only where its record names no other verb. OPEN (track 8A, M16): `codemode.execute` has no field
  for what a program was written from, so the record of such an optional program is not sourced from the note. Its `input`
  holds two ids, and what the model wrote of the note in its code stays after an erase of the note.

## A run of a facet (`body/facet.rs`)

- `SeatRun.facet_id` (`lab` of `@mira:lab`) is resolved by `agentdef.facet.resolve` at each try: when a step opens, when
  it is sent, and before its reply is carried on. A facet that is missing, switched off, deleted or not shown, one with
  no model left, and a child's run that names one all end with `loop.definition_not_shown`. The agent's own prompt, role
  and memory never stand in for it. With no `facet_id` every call, byte and digest is as it was.
- The prompt is led by the definition and the facet together; the prefix names the version of the definition.
- The call is `Bind::Scoped`: `SeatRun.model_slot` (what the dispatcher kept with the try), else the facet's own, then the
  other models the definition and the facet both allow, by name. Where neither names any, the role alone.
- The board is asked with the facet as the last field of its view, and `recall.ask` inside the facet's own places. Each
  row recall serves is judged again by the place it is KEPT at: a sibling's place lies inside the person's.
- The request's digest is also of the facet's id, its revision and the bind: a facet that changed after the step opened
  sends nothing for that step.
- What it says is posted by the agent, and the next try signs it with `talk.turn.stamp_facet`. Between the two the step
  keeps the turn and waits by that verb's name (`StepEnd::Waits`), so a signing that is held never has the post made
  again. A talk with no such verb leaves the turn unsigned.
- NOT here: of a facet's ceiling this seat holds the models and the memory. Its verbs, places, lines and `propose_only`
  are the Gate's to judge (`core-gate`, `call/facet_gate.rs`), and no act is brought before that judgement yet: a program
  of a facet's run calls what its agent may. A turn such a program posts by itself is not signed.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: A model request that may have left is never sent again by the loop. Guard: `tests/agent_loop/main.rs::gate::a_request_that_may_have_left_is_never_sent_again`. Break: in `src/body/run.rs`, `send`, `if opened.calls_at < self.run.landed {` becomes `if false && opened.calls_at < self.run.landed {`.
