# pack-voice: the pure modules ported ahead of the spine

Old paths are relative to the old repository at fc850abbb26. `C/` is `crates/oneiron/src/voice_cascade/`, `H/` is
`crates/oneiron-server/src/voice_host/`. Every module takes plain values and gives plain values: no clock, no random
number, no thread, no file, no socket. Every moment is an argument (milliseconds of the host's steady clock, or Unix
seconds where the old code used them). Every bound the old code had is a PARAMETER the spine reads from the Setting
section 2 of the brief names. The state types (`Floor`, `HeardLedger`, `EarlyRecall`, `UtteranceBuffer`,
`StreamMeter`, `RenderBuffer`) derive serde: the spine carries them between the parts of the act (`// CHOICE[VOICE-G1]`).

## The modules

- **speakable** (COPY) | `C/speakable.rs` 1-51, whole | `first_piece(text: &str, max_bytes: usize) -> usize`;
  `pieces(text: &str, max_bytes: usize) -> Vec<&str>`; `max_bytes` is `voice.clause.max_bytes` | kept all; tests new.

- **listen_words** (PORT) | `C/backchannel.rs` 1-130, whole | `SHIPPED_LISTEN_WORDS: &[(&str, &[&str])]` (the default
  of `voice.listen.words`, by language); `ListenWords::from_words<'a>(impl IntoIterator<Item = &'a str>) ->
  Result<ListenWords, ListenWordsRefusal>`; `ListenWords::shipped()`; `.is_listener_sound(&str) -> bool`;
  `.may_become_listener_sound(&str) -> bool`; `has_words(&str) -> bool` | not kept: the lexicon is one list for all
  languages at match time (as before); new: ceilings `MAX_LISTEN_WORDS` 4,096 (refused) and `MAX_HEARD_TEXT_CHARS`
  16,384 (a longer text is no listener's sound).

- **floor** (PORT) | `C/session.rs` 28-37, 66-70, 159-227, 272-333, 375-394, 435-478, 626-654, 660-863, 865-909,
  984-1027 (about 530 of 1,104) | `FloorHolds::new(cut_hold_ms: u64, sustained_ms: u64) -> Result<FloorHolds,
  FloorRefusal>` (`voice.cut.hold`, refused outside 100 to 150 ms as before; `voice.cut.sustained`);
  `Floor::default()`; `start_reply(&mut self, AudienceRead) -> Result<u64, FloorRefusal>` (after a final, or for the
  opening line); `admits_reply_text(&self, epoch) -> bool`; `reply_text_done(&mut self, epoch) -> bool`;
  `admits_sound(&self, epoch) -> bool`; `observe_speech(&mut self, now_ms: u64, speaking: bool, FloorHolds) ->
  Result<Option<StopPlan>, FloorRefusal>`; `observe_words(&mut self, WordsKind, text: &str, utterance_open: bool,
  &ListenWords) -> FloorWords` (`Prepare | Cut(StopPlan) | ListenerSound`); `playout_drained(&mut self, epoch,
  verdicts_out: bool) -> Result<bool, FloorRefusal>`; `output_failed(&mut self, epoch) -> Option<StopPlan>`;
  `verdict_stops(&mut self, epoch, cancel_reply: bool) -> Option<StopPlan>`; `roster_refreshed(&mut self,
  AudienceRead) -> Result<RosterChange, FloorRefusal>`; `someone_entered(&mut self, AudienceRead) ->
  Result<RosterChange, FloorRefusal>`; `end(&mut self) -> StopPlan`; `is_ended`, `live_reply`, `audience_revision`,
  `audience_was_read` | not kept: the session's id (a uuid) inside each epoch, which told two sessions' epochs apart:
  the act is the session now, so the epoch is a plain number within it; the comparison of two audiences (the spine
  compares and hands in `AudienceRead`); the container's output mark (`admits_sound` checks the reply only; who may
  hear is G119); the safeguard's pending set (the spine passes `verdicts_out`); tool events and taint (the reply's
  `model.generate`).

- **stop_plan** (PORT) | `C/cancellation.rs` 1-94, whole | `StopReason` (`Speaker | Verdict | RosterChanged |
  OutputFailed | Ended`) with `.word() -> &'static str` (the declaration's words `voice.cut_by_speaker`,
  `voice.cut_by_verdict`, `voice.cut_roster_changed`, `voice.cut_output_failed`, `voice.ended`); `StopPlan::epoch`,
  `::reason`, `::steps() -> Vec<StopStep>` (`DropQueuedSound`, `CancelReply`, `CancelRender`, `TellPlayerStop`,
  `TellCallEnded`, in that order) | not kept: the dispatch through the three handles: the spine runs the steps, each
  even when one before failed.

- **heard** (PORT) | `C/heard.rs` 1-203 whole; the forms of `crates/oneiron-records/src/voice_cascade/heard.rs` 1-61;
  `H/brain.rs` 888-956 (the heard note) | `HeardLedger::new(epoch)`; `.clause(&mut self, String) -> Result<u64,
  HeardRefusal>`; `.queued(&mut self, submission: u64, sample_rate: u32, samples: u64, Option<SpeechAlignment>) ->
  bool`; `.playback(self, played: Option<u64>) -> HeardPlayback`; `HeardPlayback::heard_text(&self) -> String`;
  `heard_note(&HeardPlayback, written: Option<&str>) -> Option<String>` | not kept: the session ref inside the record
  (the act names it); the warnings by log (`queued` answers `false` instead). New: `MAX_HEARD_CLAUSES` 65,536 (refused);
  `heard_text` for the interrupted turn of `// CHOICE[VOICE-2]`, by the note's rule.

- **early_recall** (PORT) | `C/retrieval.rs` 1-278 (its rules: revision, cleaning, promote or ask); with it
  `crates/oneiron/src/speculative.rs` 1-30, 55-88, 125-190, 220-275, 320-410, 515-529 | `EarlyRecallLimits { max_fires,
  early_rows, final_rows }` (`voice.early_recall.fires`, `voice.early_recall.rows`); `PartialTerms::cleaned(Vec<String>,
  Vec<String>) -> Result<PartialTerms, EarlyRecallRefusal>`; `.signature() -> BTreeSet<String>`;
  `EarlyRecall::<C>::default()`; `check_revision(&self, u64)`; `plan_fire(&mut self, revision, &PartialTerms,
  EarlyRecallLimits) -> Result<FireStep, EarlyRecallRefusal>`; `fired(&mut self, revision, signature, FireOutcome<C>)`;
  `plan_final(&self, revision, &PartialTerms, EarlyRecallLimits) -> Result<FinalStep, EarlyRecallRefusal>`;
  `promote(self) -> Option<RecallResult<C>>`; `merge_final<K: Ord>(self, fresh: Option<(Vec<C>, bool)>, final_rows:
  u32, key: impl Fn(&C) -> K) -> RecallResult<C>` | not kept: the runner, its thread, its deadline and the quarter of
  the reader slots (the spine's `recall.ask` with `voice.recall.deadline`); the query vector (recall's); the handle
  with its serial (the act). New: `MAX_SIGNATURE_TERMS` 4,096 (refused).

- **extraction_answer** (PORT) | `H/extraction.rs` 19-26, 57-70, 175-223 (of 223) | `extraction_schema(max_items: u32,
  max_item_bytes: u32) -> String` (`voice.early_recall.extract`); `extraction_input(text: &str) -> String`;
  `read_extraction_answer(finished: bool, parts: &[AnswerPart]) -> Result<PartialTerms, ExtractionRefusal>` | not kept:
  the backend, the budget lease, the five-second timer, the route (the spine's nested `model.generate`; the old
  "assistant role" check is folded into `finished`). New: `MAX_EXTRACTION_ANSWER_BYTES` 1 MiB (refused). Outside crate:
  `serde_json`, the workspace's, as the old file used it.

- **pcm** (PORT) | `C/media/asr.rs` 1-102 whole; `C/media/stream.rs` 10-90; `crates/oneiron-model/src/llm/media/wav.rs`
  80-108 | `PcmFormat::new(sample_rate: u32, channels: u16) -> Result<PcmFormat, PcmRefusal>`; `.played_ms(bytes) ->
  u64`; `UtteranceBuffer::new(PcmFormat)`; `.accept_audio(&mut self, pcm: &[u8], max_seconds: u32) ->
  Result<Vec<CutUtterance>, PcmRefusal>` (`voice.utterance.max_seconds`); `.cut(&mut self)`; `.end(&mut self)`;
  `StreamMeter::new(PcmFormat)`; `.admit(&mut self, len: usize, max_audio_ms: u64) -> Result<(), PcmRefusal>`
  (`voice.stream.max_audio_ms`); `.carried_ms`, `.remaining_ms(max_audio_ms)`; `pcm16_wav(sample_rate, channels,
  samples: &[u8]) -> Option<Vec<u8>>`; `WAV_MEDIA_TYPE` | not kept: the queue submit inside `cut` (a cut clip is
  handed back; a clip the spine could not send is the spine's to keep and send again, where the old buffer kept the
  bytes); the stream lease (Line's hold). New: an utterance is at least one frame, so a bound of 0 cannot loop.

- **playout** (PORT) | `H/playout_queue.rs` 1-109 whole | `PlayoutQueue::<F, C>::default()`; `.push_sound(&mut self,
  epoch, impl IntoIterator<Item = C>)`; `.push_parts`, `.push_parts_first`; `.next_to_play(&mut self, still_plays:
  impl Fn(u64) -> bool) -> Option<Queued<F, C>>`; `.has_room(&self, capacity: usize) -> bool` (`voice.playout.queue`) |
  not kept: the split of a frame into wire chunks (`H/wire.rs`, a REWRITE row).

- **render_buffer** (PORT) | `C/media/tts.rs` 50-200 (of 233), without the voice binding | `RenderBuffer::default()`;
  `.start(epoch)`; `.text(epoch, &str)`; `.flush(&self, epoch) -> Result<Option<Clause>, RenderRefusal>`;
  `.clause_sent(submission)`; `.end(&mut self, epoch) -> Result<Option<Clause>, RenderRefusal>` (send it, then end
  again); `.cancel(epoch) -> Result<bool, RenderRefusal>`; `.voice_withdrawn() -> bool`; `.cancel_sent()` | not kept:
  the binding and its fallbacks (`agent-voices`); the queue submit (the spine sends, then reports).

- **live_words** (PORT) | `H/media_bridge.rs` 368-381, 753-866 (of 968) | `LiveWords::default()`; `.take_updates(&mut
  self, impl IntoIterator<Item = LiveUpdate>, final_pending: bool, on_final: impl FnMut(String) -> bool, on_partial:
  impl FnMut(String)) -> Result<LiveTaken, LiveWordsRefusal>`; `.resume(&mut self, on_final, on_partial) ->
  LiveTaken`; `.failed(&mut self)`; `LiveUpdate` (`Partial | Final | Finalized | Closed`, the live hearing's updates
  in a form of their own, not the old provider's) | not kept: the utterance handles and revisions of `live_partial`
  and `live_final` (the spine's, with `EarlyRecall::check_revision` and `Floor::observe_words`). New:
  `MAX_WAITING_FINALS` 1,024 (refused).

- **speech_answer** (PORT) | `C/media/mod.rs` 272-325 (of 413); `crates/oneiron-model/src/llm/media/wav.rs` 1-80 (the
  WAV reader) | `WavClip::parse(&[u8]) -> Option<WavClip>`; `.duration_ms`, `.is_pcm16`; `spoken_sound(audio:
  Option<&[u8]>) -> Result<SpokenSound, SpokenRefusal>` (the first audio part of a `model.speak` answer, its bytes
  already decoded from base64 by the spine); `heard_words<'a>(impl IntoIterator<Item = &'a str>) -> HeardWords`
  (`Final(String) | Endpoint`, the text parts of a `model.transcribe` answer) | not kept: the latency and token fields
  of the old event (the spine's). New: `MAX_SPOKEN_CLIP_BYTES` 256 MiB (refused).

- **call_wording** (PORT) | `H/call_wording.rs` 1-202 whole | `call_started(caller: Option<&str>, started_at: u64) ->
  String`; `call_ended(seconds: u64)`; `answered_announcement(agent: &str, owner: Option<&str>)`;
  `another_speaker(ordinal: usize)`; `room_call_started(names: &[String], started_at: u64)`; the constants are the
  shipped words of the declaration's files | not kept: the old stamp helper (a 13-line civil-date step stands in; the
  core's own is in `core-schedule`, which a pack cannot name).

- **reply_marks** (PORT) | `H/brain.rs` 59-69, 666-677, 1012-1021, 1150-1160 | `interrupted_entry(said: &str) ->
  Option<String>`; `ended_entry(said: Option<String>, ReplyEnd) -> Option<String>`; `announced_entry(line: &str) ->
  String`.

- **clauses** (PORT, by the run of the spine) | the old model crate's `src/llm/subscribers.rs` 50-125 (the voice
  chunker) | `Cadence::new(punctuation: &str, min_words: usize) -> Option<Cadence>` (`voice.clause.punctuation`,
  `voice.clause.min_words`; `None` for no words, as before); `ClauseCutter::new(Cadence)`; `.text(&mut self, &str) ->
  Vec<String>`; `.done(&mut self) -> Option<String>` | not kept: the flush after `max_wait_ms` with no new text, a
  timer of the host (a caller with a clock asks `done`).

## What the spine calls, and what waits

Called by `src/body/`: `speakable`, `listen_words`, `floor`, `stop_plan`, `heard`, `pcm` (the format and the utterance
buffer), `speech_answer`, `clauses`. Ported and not called yet, each with what it waits for (`NOTES.md`):
`early_recall` and `extraction_answer` (recall on unfinished words), `live_words`, `playout`, `render_buffer` and the
stream meter of `pcm` (an act that stays open for the length of a call), `call_wording` and `reply_marks` (the turns
and the thread of the pack `talk`).

## A rule of the old code that the brief reads otherwise

- The sustained hold: old `C/session.rs` lines 33 to 37 cut on ANY speech held to 600 ms, whatever it says; the brief
  (`voice.cut.sustained` and gate sentence 3) says a listener's sound does not take the floor however long. The port
  keeps the old rule (`floor::tests::fix_4899_words_settle_a_pending_cut`). The spine built the brief's reading
  (`// CHOICE[VOICE-sustained]`): a run whose words so far are only a listener's sound is handed to the floor as no
  speech, and the floor itself is unchanged.

## Left for the spine

- `C/session.rs`, the rest: the session with its vault, the speakers' entries into the place, the output mark, the
  identity questions, the budget reservation, the tools, the safeguard requests: they read or write rows or call the
  core.
- `C/preparation.rs` (216): the single-use hand-off of a prepared observation across the spine's own waits; it is the
  session's fencing (session id, serial, handle), not a rule over values. Its rule "a newer revision or an audience
  change makes a prepared observation stale" is `EarlyRecall::check_revision` and `Floor::audience_revision`.
- `C/stream.rs` (113): the driver from the model's stream to the render; its chunker (`crates/oneiron/src/llm`) is no
  row of this brief.
- `H/speech.rs` (797): the driver of speech, heard ledgers and verdicts over the handles; its rules are in `floor`,
  `heard`, `render_buffer`, `playout`.
- `H/brain.rs`, the rest: the reply's history, its memories and its tasks (a nested `model.generate`).
- `H/record.rs` (980): the turns through `talk`; the home thread's id (lines 79 to 93) is an id derived by the core.
- `H/entry_barrier.rs` (129) and `H/phone.rs` (246): they read committed rows and wakes, and hold a timer (G119).
- `H/media_bridge.rs` (968, but for `live_words`), `C/media/mod.rs` (413), `C/media/worker.rs` (308), `C/media/routes.rs` (200): the queue,
  its worker, its poll loops and the routes; the speech pieces of `C/media/mod.rs` 250-270 are `speakable::pieces`, its
  answers' reading is `speech_answer`.
- `C/retrieval.rs`'s handle and serial, and the runner of `crates/oneiron/src/speculative.rs`: `recall.ask`.
