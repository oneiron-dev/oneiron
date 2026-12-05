# pack-agent-loop: notes of the first build and its first mend

The pack `loop` is our own seat: it fills `dispatch.seat` of agent-dispatch. A step takes two tries: the first reads
the run's kept steps and the words of the row the step is written from, builds what the model reads and commits the
step's opened part (the request's digest and the one try that sends it); the second sends `model.generate.unkept`
once, heals the reply onto the bare wire and commits the closed part with it. Both parts (`loop.step`) are written
FROM the row that woke the run. ONE RULE: a request that may have left is never sent again by the loop. The program and the speech
do not go out yet: their calls must be the AGENT's own acts carried with a proved caller (G34, decided B on Sun 6 Dec
2026; the core builds it as c-carried-1). This pack makes no act of the agent's program under its own Grant, keeps no
stand-in for the carried call and no caller identity of its own: such a step is closed `NotCarried` and the run fails
with `loop.program_not_carried`. Every place the next run fills is marked `NEEDS[G34]`.

## The three numbers (on the builders' machine)
- Lines of Rust: the crate holds about 2,500 lines of code (doc comments included) and about 1,030 lines of tests.
  This run added about 1,050 lines of code (forms 374, body 335, lib 106, declaration 94, steps 82, replay 59) and
  519 lines of tests (src/tests.rs 144, tests/agent_loop 375); the pure modules of the fan-out (PORTED.md) are
  1,455 lines of code.
- `tools/crate_seconds.sh pack-agent-loop` (median of 3, load average near 120 on the builders' machine): the check
  after a one-line edit 0.88 s, the workspace check 1.02 s, the tests 11.41 s; 3,541 lines of Rust in the crate by
  the tool's count. `tools/test_change.py pack-agent-loop` after a one-line edit: 3.3 to 12.6 s across this run's
  runs (the same load).
- Tests: 59 (53 in the library, 6 doors through the base host), all passing.

## The gate, sentence by sentence (the brief, part 6)
| # | Result | Test or need |
|---|--------|--------------|
| 1 | NOT PASSED | G34 (c-carried-1): the program's two calls cannot be made as the agent's acts. The step row under the pack's own Grant is written (sentence 4's and 6's doors write it) |
| 2 | NOT PASSED | G60 (a call's stable id across tries) and G34. The pure rule is built: `replay::{call_id, replayed}` (properties `a_calls_id_is_the_same_on_every_try_...`, `the_first_changed_call_cuts_the_step_...`) |
| 3 | NOT PASSED | G40 (a parked try woken with the held act's answer) and G34 |
| 4 | PART | `a_reply_inside_one_fence_with_a_made_up_console_block_keeps_its_program_and_the_block_is_in_no_row` proves the heal and that the block is in no row. NOT PASSED: the program runs (G34); one heal reported to model-routing (L1: model-routing publishes no verb for it) |
| 5 | NOT PASSED | G60 and G34. The pure post id is built: `replay::speech_id` |
| 6 | PASSED | `a_second_reader_with_no_grant_at_the_runs_place_gets_no_step_and_a_reader_at_that_place_gets_them` |
| 7 | PASSED as far as the sources are known | `erasing_the_message_a_step_was_made_from_erases_the_step_rows_with_the_reply_they_kept`. NOT PASSED: the erase of what the view served the step (NEED-NOW record_served) |
| 8 | NOT PASSED | G83 (the run's line and its holds); G34 for a paid act of the program |
| 9 | PART | Secret, step half: `a_reply_that_repeats_a_planted_secret_meets_the_cores_write_time_scan_at_loop_step`. Own-row half, on the declaration only: `the_packs_own_grant_lists_only_its_entries_its_moments_the_seats_model_call_and_read` (it lists powers; no own act of the pack exists yet to try through the base host). NOT PASSED: the turn's half and the actor half (G34) |

The doors every pack owes: installed and used with no step by hand (every door: install and a tick); close, reopen and
tick (`a_try_made_again_after_a_close_a_reopen_and_a_tick_makes_no_second_step_and_no_second_model_call`); a second
reader (sentence 6); an erase (sentence 7, with the body in the build: an erase with the body switched off is not
tried in this run). And: `a_reply_that_does_not_heal_is_kept_as_a_step_and_the_try_parks_on_the_first_retry_wait`.

The mend's doors (`tests/agent_loop/tries.rs`, each failed on the unmended tip): the model is sent the waking
message's words and no row key or run id; a cause the view does not show makes no model call; a request not
confirmed is sent once over a close, a reopen and three ticks; a conclusive failure ends the run after one call; a
wake past its wrap time ends landed with no call; a rate limit parks on the first retry wait; a stop after the answer
and before the commit sends nothing again (the core's write-time scan refuses the closed part: the bench's stop).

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
  answer and the commit never sends a request twice. A row the request is made from that changed after the step
  opened (its digest differs) closes the step `Waits { on: loop.request_changed }` with nothing sent; the next try
  opens the next step from the rows as they stand. When G34 lands the program's acts run after the closed part's
  reply is kept (marked in `closed_after`).
- THE TASK the model reads is the words of the row the step is written from, as the view serves them: a message's or
  a child's prompt's text (a Memory record), a task's name (its entity's label). No row key and no internal id is
  sent (the old request led with the run's id; it is dropped). A row the view does not show, or shows with no
  words: no model call; the run fails `loop.cause_not_shown`.
- The source of a step is the row agent-dispatch writes its wake from (its names, CHANGED-5): a child's prompt; for
  a cause of kind `tasks.fact` the task's entity (the first 33 bytes of the fact's key); else the cause row itself.
- LOOP-I3: a closed step is not run again: a try that finds the run's last step ended (`Rested`, `Declined`,
  `NotCarried`) answers as it ended and makes no model call (the reopen door).
- LOOP-I4: a console block the model wrote is in no row: the kept reply is the text the heal cleaned (the program,
  then the speech), so the kept reply and the kept program never disagree; a reply that did not heal keeps no word,
  and its refusal goes back to the model. The closed part keeps the model model-routing says served
  (`ServedBy.model`, read from the answer's head). The model is called with `model.generate.unkept`, so the Gate keeps
  no copy of the reply either.
- LOOP-I5 and LOOP-I6: no count of steps ends a try; a try opens a step or sends it, then parks. What the sending
  try does with model-routing's end (the words of its names, `outside::MODEL_LEFT_NOTHING` and `MODEL_FAILED`):
  ONLY a word that says nothing left (no offer, all cooling, the offer cooling, the offer changed, rate limited,
  quota spent, not sent, route refused) closes the step waiting and parks on `loop.retry_waits`; a word whose end is
  known (the request itself failed: invalid request, context exceeded, content filtered, unsupported; the provider
  failed: server error, auth, signed out, empty; the call cannot be made as asked: paid by use, unpaid, schema not
  met, ...) closes the step `Failed` with the word; a refusal of the core's (a missing power, the hub not installed,
  an answer withheld) likewise; every other word (`model.not_confirmed`, a cut after the send, a timeout, a word
  this build does not know) and an answer not at hand close it `NotConfirmed`. A closed `Failed` or `NotConfirmed`
  step ends the run: no later try sends its request. A model-routing timeout is read as not known: the word does not
  tell a rest past the deadline from a provider's own timeout.
- THE OWNER'S RULING OF 28 NOV (no limit on approved work): the last of `loop.retry_waits` repeats with no count that
  ends the run; a reply that does not heal parks on the same waits (never at once).
- LOOP-I5's wrap exception (the design's part 9): a job's wake at or past `wrap_at` ends the run `Ended` with the
  receipt `loop.landed`, no new work and no model call.
- CHOICE[LOOP-role]: our own agents' turns are bound to model-routing's role `chat` (the definition names no role).
- CHOICE[cycle-context-folding]: the log is sent unfolded (`fold.window` is not called); NAMES[context-board]: no
  board frame rides yet. Both are powers the dispatcher does not hold for its seats (DISP-N5).
- WHAT A MODEL READS: the loop sends only what its view served it and the run's own kept steps; it chooses nothing of
  its own about which rows may leave the vault. It leans on the core's default for a hosted model reading an identity
  row (the continuity plan's R8; the owner's open card KIT-MAY-LEAVE-DEFAULT). The one place the window leaves is
  marked `NEEDS[R8-LEAVE-JUDGE]` in `body/run.rs`: no filter and no level check of the pack's own.
- The Grant the pack asks for itself: its three entries, its four moments, the model call's three powers (the call and
  the two calls of its walk, `model.bind` and `model.attempt.free.unkept`) and the core's read (to read the run's
  steps and the row a step is written from). The model powers are NEEDED TODAY: the core asks the filler's Grant for
  every onward call (`core/core-gate/src/call/nested.rs`, the nested call's narrowing); they are dropped when
  `CoreCalls::forward` exists. No further power is asked. No write beyond `loop.*`. agent-dispatch's Grant must hold
  the same four (NAMES.md; a line for the lead).
- `loop.step` is a pack TABLE written FROM its source, not a Memory record as the brief's section 2 wrote: a step is
  the run's journal (which request was sent by which try, and what came back), not the vault's knowledge, so search
  owes it nothing; the erase of its source still takes it (the reader rule ReadersOfSources and the source named at
  the put, sentence 7's door).

## What stays after an erase, and why
- The erase of the message a step was made from takes both parts of the step (the reader rule ReadersOfSources and
  the source named at the put); the door scans every stored row for the reply's words after it.
- The Gate keeps the answer of the run entry (`SeatEnded`): an end and words of this pack, no content.
- What the view served the step (the board's frame, other messages) is not a source yet: NEED-NOW record_served.

## What is NOT done, each with its reason
- A STOP OF THE SENDING TRY ITSELF: when the try that sends is handed again with the SAME bytes (its entry's commit
  lost after the model answered), the pack cannot tell it from the first: the opened part names it as the sender.
  On the builders' bench the same try handed again sent a second request (the outer act is new each time there, and
  the Gate's record of the inner off-the-record call did not answer it as made before). What closes it: a mark
  committed before the send in an act of its own that the same try's rerun sees (NEED-NOW journal-before-send),
  or the Gate answering the rerun's inner call as not at hand (then it closes not confirmed, as the body reads it).
- The program's calls and the speech's post (G34, c-carried-1); the step's `acts` and `turn` stay empty.
- A note to a parked run, and a steer or an interrupt between steps (G162: `CoreCalls` has no note-to-try):
  `loop.seat.note` answers `taken: false`; `step_signals` is ported and not applied.
- The four moments are declared and answer nothing; the loop does not call them around a step (G111, and the
  dispatcher holds no power for them: L2 in the first build's lines for the lead).
- The ported `model_request::resumed_reply_text` names a wait's id in hex; it is not called today (it comes with G40
  and G34): when it is, the id must not ride to the model.
- The heal's report to model-routing (L1: no verb published).
- `loop.console.inline_bytes` is declared and read nowhere yet: the console is the sandbox's, after G34.
- The board's frame, the fold's window, the self brief, signals and interrupts (`step_signals`), continuations: the
  pure parts are ported (PORTED.md); the reads behind them are other packs' verbs the dispatcher does not hold for its
  seats yet (DISP-N5).

## Names other packs lean on
NAMES.md in the builder's job folder holds them all: the three entries of `dispatch.seat`, the kind `loop.step` and its
forms, the read `loop.steps`, the four moments, the six keys, the words.
