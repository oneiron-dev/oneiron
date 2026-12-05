# pack-agent-loop: notes of the first build

The pack `loop` is our own seat: it fills `dispatch.seat` of agent-dispatch. One try of a run makes ONE step: it reads
the run's kept steps, builds what the model reads, calls `model.generate.unkept`, heals the reply onto the bare wire,
and keeps the step in two parts (`loop.step`), written FROM the message that woke the run. The program and the speech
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
| 9 | PART | Secret, step half: `a_reply_that_repeats_a_planted_secret_meets_the_cores_write_time_scan_at_loop_step`. Own-row half, on the declaration only: `the_packs_own_grant_holds_nothing_that_deletes_another_packs_row_or_gives_a_grant` (no own act of the pack exists yet to try through the base host). NOT PASSED: the turn's half and the actor half (G34) |

The doors every pack owes: installed and used with no step by hand (every door: install and a tick); close, reopen and
tick (`a_try_made_again_after_a_close_a_reopen_and_a_tick_makes_no_second_step_and_no_second_model_call`); a second
reader (sentence 6); an erase (sentence 7, with the body in the build: an erase with the body switched off is not
tried in this run). And: `a_reply_that_does_not_heal_is_kept_as_a_step_and_the_try_parks_for_the_next`.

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
- LOOP-I2: the opened part holds the reply before anything of it runs. In this issue nothing of the program runs, so
  the two parts are written in ONE batch; when G34 lands the opened part commits first (marked in `closed_after`).
- The source of a step is the row agent-dispatch writes its wake from (its names, CHANGED-5): a child's prompt; for
  a cause of kind `tasks.fact` the task's entity (the first 33 bytes of the fact's key); else the cause row itself.
- LOOP-I3: a closed step is not run again: a try that finds the run's last step ended (`Rested`, `Declined`,
  `NotCarried`) answers as it ended and makes no model call (the reopen door).
- LOOP-I4: a console block the model wrote is in no row: the kept reply is the reply with every block thrown away
  (`reply_heal::discard_console_blocks`, the trailing region); a reply whose blocks cannot be told apart is kept
  empty, and its refusal goes back to the model. The model is called with `model.generate.unkept`, so the Gate keeps
  no copy of the reply either.
- LOOP-I5 and LOOP-I6: no count of steps and no time ends a try; one try makes one step and then parks (`after_ms` 0
  for the next step, a wait of `loop.retry_waits` after a model-routing refusal, the last wait again past the end).
  A refusal no wait can change (a missing power, an unreadable form) fails the run with its own word.
- CHOICE[LOOP-role]: our own agents' turns are bound to model-routing's role `chat` (the definition names no role).
- CHOICE[cycle-context-folding]: the log is sent unfolded (`fold.window` is not called); NAMES[context-board]: no
  board frame rides yet. Both are powers the dispatcher does not hold for its seats (DISP-N5).
- WHAT A MODEL READS: the loop sends only what its view served it and the run's own kept steps; it chooses nothing of
  its own about which rows may leave the vault. It leans on the core's default for a hosted model reading an identity
  row (the continuity plan's R8; the owner's open card KIT-MAY-LEAVE-DEFAULT). The one place the window leaves is
  marked `NEEDS[R8-LEAVE-JUDGE]` in `body/run.rs`: no filter and no level check of the pack's own.
- The Grant the pack asks for itself: its three entries, its four moments, the model call's three powers (the call and
  the two calls of its walk, `model.bind` and `model.attempt.free.unkept`: every holder on the way narrows them) and
  the core's read (to read the run's steps and name the waking message). No write beyond `loop.*`. agent-dispatch's
  Grant must hold the same four (NAMES.md; a line for the lead).

## What stays after an erase, and why
- The erase of the message a step was made from takes both parts of the step (the reader rule ReadersOfSources and
  the source named at the put); the door scans every stored row for the reply's words after it.
- The Gate keeps the answer of the run entry (`SeatEnded`): an end and words of this pack, no content.
- What the view served the step (the board's frame, other messages) is not a source yet: NEED-NOW record_served.

## What is NOT done, each with its reason
- The program's calls and the speech's post (G34, c-carried-1); the step's `acts` and `turn` stay empty.
- A note to a parked run (G162): `loop.seat.note` answers `taken: false`.
- The moments are declared and answer nothing; the loop does not call them yet (G111, and the dispatcher would have
  to hold their powers).
- The heal's report to model-routing (L1: no verb published).
- `loop.console.inline_bytes` is declared and read nowhere yet: the console is the sandbox's, after G34.
- The board's frame, the fold's window, the self brief, signals and interrupts (`step_signals`), continuations: the
  pure parts are ported (PORTED.md); the reads behind them are other packs' verbs the dispatcher does not hold for its
  seats yet (DISP-N5).

## Names other packs lean on
NAMES.md in the builder's job folder holds them all: the three entries of `dispatch.seat`, the kind `loop.step` and its
forms, the read `loop.steps`, the four moments, the six keys, the words.
