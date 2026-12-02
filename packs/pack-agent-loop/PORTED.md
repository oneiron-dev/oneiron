# pack-agent-loop: the pure modules ported ahead of the pack's build

The pack cannot make its first build yet (its brief, section 5: needs of the core). What does not depend on the core
is ported now, so the spine builder finds the pure parts done. No declaration, body, verb, job or Gate test is here.
Old paths are in the old repository at commit fc850abbb26. Every function takes values and gives values: no clock,
no random number, no thread, no file, no socket, no state kept by the process.

Lines of Rust: 1,455 of code (doc comments included), 514 of tests, 41 tests. `cargo check -p pack-agent-loop` after a
one-line edit: 0.32 s; its tests: 1.05 s (on the builders' machine, `tools/crate_seconds.sh`, median of 3).

## One line per module

- `reply_heal` (509 code lines) stands for `crates/oneiron/src/engine_executor/wire.rs` 1-617 (617). Public:
  `heal_reply(finished_cleanly: bool, text_parts: &[&str]) -> HealOutcome`;
  `heal_reply_text(text: &str) -> HealOutcome` where `HealOutcome = (WireRepairs, Result<HealedReply, HealRefusal>)`;
  `discard_console_blocks(input: &str, region: ConsoleRegion) -> Result<(String, u32), HealRefusal>`;
  `WireRepairs::healed(self) -> bool`; `HealRefusal::reason(self) -> &'static str`. Kept: the eight steps in their
  order, each wrapper stripped at most once, the language token ignored, console blocks discarded and never merged
  (LOOP-I4), the speech split, every refusal word, the repairs counted before a refusal (FIX 4412), the source state
  of strings, templates and comments. Not kept: the reply's types (`LlmResponse`, its finish reason and parts are
  model-routing's: the caller passes `finished_cleanly` and the text parts); the old error type (the words are
  kept). Changed: the owned-line check stops at the first character that is not blank (the old scan to the newline was
  quadratic on a line of glued blocks); ADDED a ceiling `REPLY_BYTES_MAX` (4 MiB) whose refusal names it.
- `step_signals` (234) stands for `crates/oneiron/src/engine_executor/run_signals.rs` 64-170, 326-390, 448-480,
  563-595, 622-690 (about 330 of 713). Public: `take_step_signals(pending: &[PendingSignal], already_kept:
  &BTreeSet<String>) -> TakenSignals`; `take_turn_interrupts(pending: &[PendingSignal], already_kept:
  &BTreeSet<String>) -> Option<TakenSignals>`; `TakenSignals::join(&mut self, other: Self)`;
  `step_signals_text(step: u64, kept: Option<&[KeptSignal]>) -> String`;
  `turn_interrupts_text(step: u64, takes: &[Option<&[KeptSignal]>]) -> Option<String>`. Kept: steers and inbox lines
  taken, cancels and ask answers not the model's, the first pause taken as a control, keys kept before still
  acknowledged, interrupts by the class `interrupt`, room turns by `room` and `turn`, the digest line by `event_id`, the
  order interrupts, then arrival, then one digest, every text word for word. Not kept: the reads of the run's branch,
  the acknowledgement, the pause at the boundary, the race of the model call against the store's notice, the logging of
  a failed take, the output paths of kept signals (the spine keeps them in the step row; `KeptSignal` is serde). The
  reader's view decides a withholding: the caller passes `None`. Changed: the join de-duplicates through a set (the
  old `Vec::contains` was quadratic); ADDED a ceiling `SIGNALS_TAKEN_MAX` (4096) per take, the rest left pending.
- `model_request` (379) stands for `crates/oneiron/src/engine_executor/repl/request.rs` 95-673 (579 of 673),
  `crates/oneiron/src/engine_executor/host/prompt.rs` 10-45 (36), `crates/oneiron/src/engine_executor/continuation.rs`
  52-55 and 306-330 (29), `crates/oneiron/src/code_run/replay.rs` 80-144 (65). Public:
  `assemble_request(parts: RequestParts<'_>) -> AssembledRequest`;
  `continuation_turn_note(note: Option<&ContinuationNote>, completed_steps: u64) -> Option<RequestMessage>`;
  `system_prompt(wire: &str, wake_grammar: &str, catalog_revision: &str, declarations: &str) -> String`;
  `turn_instruction(step: u64, wire: &str) -> String`; `framed_program(program: &str) -> String`;
  `framed_console(step: u64, console: &str) -> String`; `bindings_brief(bound_oldest_first: &[BoundResult<'_>]) ->
  Option<String>`; `grouped(n: u64) -> String`; `result_memory_note(share_bytes: u64, held_bytes: u64, held:
  &[HeldBody<'_>], left: &[LeftBody<'_>], past_window: Option<(u64, &[LeftBody<'_>])>) -> Option<String>`;
  `resumed_reply_inline(byte_len: u64, visible: bool) -> bool`; `resumed_reply_text(step: u64, effect: &str, wait_hex:
  &str, shown: ResumedReplyShown<'_>) -> String`. Kept: the order of the request (system; run and task; self brief
  inside the cached prefix, FIX 17594; per step its fold tail, then its frame or its turn with interrupts, program,
  console, feedback, board frames, signals, resumed reply; the last fold tail; after a swap the results brief and no
  console slot, FIX 3608; the memory note; the continuation note from its step on, FIX 3694; the turn's interrupts; the
  instruction; the wake line on the opening request only, FIX 15011); the console slot only for the last step shown
  whole; the four frame marks escaped; the brief's 64 lines and 120 characters (FIX 9843); the 60% rule and the three
  biggest; the inline bound of a resumed reply; every text word for word. Not kept: the reads behind the parts (the
  output tiers and holds, the token count against the window, the fold's frames and stubs, the masking of known
  values, the board frames, the type feedback, the re-expansion of an observation) are other packs' or the spine's; the
  request's envelope (purpose and fallback names, tier, seat, the prefix boundary of FIX 4930) is model-routing's; the
  refusal of a binding with no output is the spine's read. The memory note still names the old limit keys and
  `sandbox.fs.read_file`, word for word: the spine renames them when those Settings land. Old bounds kept as constants
  (`BRIEF_BINDINGS`, `BRIEF_PREVIEW_CHARS`, `RESULT_REPLY_INLINE_BYTES`): the brief names no Setting for them. The
  number of past steps has no ceiling here: the fold's window bounds it, and no count ends a try (LOOP-I5).
- `step_moves` (185) stands for `crates/oneiron/src/engine_executor/repl.rs` 100-200, 565-584, 690-740 (about 190 of
  815) and `crates/oneiron/src/engine_executor/repl/deadline.rs` 24-26, 126-160 (38 of 406). Public:
  `entry_move(standing: RunStanding) -> Result<EntryMove, EntryRefusal>`; `check_kept_program(check:
  &KeptProgramCheck<'_>) -> Result<(), EntryRefusal>`; `step_ending(end: ProgramEnd) -> StepEnding`;
  `posts_trailing_speech(ending: StepEnding) -> bool`; `step_move(ending: StepEnding, pause_taken: bool,
  reply_delivered: bool) -> StepMove`; `EntryRefusal::reason(self) -> &'static str`. Kept: a complete run runs nothing
  again; a parked run takes a pending pause before a delivered reply and resumes only under the teaching it committed
  to; an opened step runs its kept program before any model call (LOOP-I3); the kept program's checks in their order
  (place, moment and seed, bytes) with the old words; a wait wins over done; a decline completes and speaks nothing;
  the step-end precedence. Not kept: the soft step limit (`Yielded` after `limits.soft_steps`) and `executor_run_steps`
  (LOOP-I5, the brief's DROP row 5); the bridge log's frontier checks (the bridge log is dropped: the Gate's replay by
  the act's id, DROP row 2); the guest boundary's digest (code-mode's); the check that an erase took the replies (FIX
  5718: a read of the spine); the full window (context-folding's, DROP row 3).
- `speech` (73) stands for `crates/oneiron/src/engine_executor/repl/speech.rs` 1-140, 214-222, 266-285 (about 170 of
  285) and `crates/oneiron/src/engine_executor/host/say_result.rs` 14-40 (27 of 68). Public:
  `last_word_source(has_trailing_speech: bool, console_said_as_result: bool, console_bytes: u64) -> LastWordSource`;
  `last_word(text: &str, posted_speech: impl IntoIterator<Item = &str>) -> Option<&str>`;
  `last_word_moment_seconds(frozen_unix_ms: u64, order: u32) -> u64`; `say_result_refusal(names_a_range: bool,
  resolves: bool) -> Option<&'static str>`. Kept: the speech before the console; a console already said by
  `say(result)` says nothing more (only with no speech of its own, L8-25); the console as prose within 256 KiB, else as
  a typed result (FIX 365); the skip per TEXT over every speech the run posted; the moment from the frozen moment and
  the order; the two refusal codes in their order. Not kept: the reader child's skip and the witness question (FIX
  23049) decide who may: the spine and the Gate; the resolution of a `say(result)` reference (a read); the
  at-most-once marker (the act's id is the repeat-safe key, a18); the post itself.
- `continuation` (63) stands for `crates/oneiron/src/engine_executor/continuation.rs` 108-147, 374-404 (71 of 707).
  Public: `latest_start(starts: &[CapturedStart]) -> Option<CapturedStart>`; `effect_check_needed(latest:
  Option<CapturedStart>, closed_steps: u64) -> bool`; `continuation_step(latest: Option<CapturedStart>, closed_steps:
  u64, effect_after_latest: bool) -> u64`; `ContinuationRefusal::code(self) -> &'static str`. Kept: the latest start by
  lease generation then step; the effect check only past it; the cut after the failed step when an effect may follow
  (FIX 4199, FIX 3694); the four refusal codes. Not kept: `continuation_storage` (no storage here); the digests and
  derived ids (the core's fingerprint); the proofs of the start, `effect_after` and `write_receipt_after` (reads);
  `continuation_tail_effect`'s table by the old effects (a call is now an act of another pack's verb, whose declared
  class says whether it writes).

## Left for the spine (every PORT row, or part of one, not taken), with the reason

- The order of a step: `engine_executor/driver.rs` (511): executor state, witness turns, storage binding, all writes
  and reads; `engine_executor/repl/turn.rs` (233): hooks, the fold feed, the model call and its race, evidence writes;
  the rest of `engine_executor/repl.rs`: the run loop itself, which writes; `engine_executor/session_refusal.rs` (22):
  the off-record session is not carried (the brief's replace list).
- What the model is sent: `engine_executor/self_brief.rs` (297): a holder with a port and state kept across requests
  (replaced by context-board's frame); `engine_executor/board_frames.rs` (115): reads and writes rows; in
  `repl/request.rs` `reexpand_observation`, `sync_output_context`, `observation_refs`: reads.
- The split of program and speech, and the heal: nothing left (the whole file is `reply_heal`).
- Speech: the post of the last word and its marker (sends and writes); `say(result)`'s resolution (reads).
- Going on after a stop: `repl/persistence.rs` (430): writes the failed step and the refused reply's correction (its
  reason is `HealRefusal::reason`); the rest of `repl/deadline.rs`: the park of a step, the end of a slice, the guest
  digest (writes, hashing); `engine_executor/history.rs` (224) and `engine_executor/run_position.rs` (44): reads; the
  rest of `continuation.rs` and `continuation/seed.rs` (361): reads, writes, proofs and the frozen config.
- A steer and an interrupt between steps: the reads of the branch, the acknowledgement, the pause at a boundary, the
  park the note to a try wakes (G162), the cut of the model call.
