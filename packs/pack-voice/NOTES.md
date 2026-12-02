# pack-voice: notes of the builder (first build of the spine, over the modules ported before it)

## The three numbers (measured on the builders' machine, three runs each, load about 30)

| what | figure |
|---|---|
| lines of Rust, tests apart | 4,169 (the 14 modules ported before this run: 2,378; this run: 1,791) |
| lines of tests | 1,996 (1,469 beside the code, 527 under `tests/voice/`) |
| `cargo check -p pack-voice` after a one-line edit | 0.95 s, 0.98 s, 1.28 s |
| `cargo test -p pack-voice` after a one-line edit, build and run | 4.2 s, 4.5 s, 4.8 s (88 tests: 80 beside the code in 0.7 s, 8 doors in 1.4 s) |
| old lines the pack stands for | 21,190 (3,328 of them tests read as cases, 6,956 dropped) |

`tools/crate_seconds.sh` was not run: it checks the whole workspace, on a machine shared with eleven builders.

## What is built

Two functions, `declaration()` and `body()`. Three verbs, nine keys, five receipt words, eleven refusal words, one
unguarded effect, no kind, no job, no hook, no port, no request outside the vault.

- **`voice.say`**: a text as sound. One `model.speak` for each piece of at most `voice.clause.max_bytes` (the copied
  `speakable`), in order; the agent's own voice through `agentvoice.voice_for` when one is asked (a voice that cannot be bound refuses); the
  answer is the sound, mono, 16 bits a sample, and is not kept.
- **`voice.session`**: ONE PART of a call in, the parts that follow from it out, and the call's state handed out and in
  (`// CHOICE[VOICE-G1]`: the contract has no verb whose input stays open for the length of a call). The parts in:
  the start, sound (with "I stopped speaking"), "I speak" with the words heard so far, what was played, "all was
  played", "the roster changed", "the player failed", "I hang up". The parts out: the words heard, sound, "no more
  sound of this reply", "stop playing" with its word, "the call ended". WHO CAN HEAR is the audience of the frame of
  each part, which the Gate judges.
- **`voice.sessions`**: a read. It lists no call today: a call lives for the length of one act, and a read is an act of
  its own. It fills when an act can stay open (need G75).
- **The spine** (`src/body/session.rs`) calls the ported modules and reaches every other pack by a nested call:
  `model.transcribe` hears an utterance in the part that ends it (cut at `voice.utterance.max_seconds` into several
  calls); the floor decides; `recall.ask` is asked at the call's place with the roster as its audience and the deadline
  `voice.recall.deadline`; `model.generate.unkept` writes the reply, off the record (the lead's ruling: the Gate keeps
  no answer of it, so the reply's words stand in no kept answer; the hub serves it only by an offer whose filler has
  REPORTED, through the hub's `model.here.report`, that it keeps no answer of its entry, and before that report a
  reply ends `model.no_offer` inside `voice.call_refused`); the reply is cut into clauses in the old cadence;
  `egress.judge` is asked about every clause before any is spoken; `model.speak` renders each; `talk.turn.post` writes
  the turns. The caller's own call keeps its turns; a call with other people (someone is in the roster of the part)
  reads `voice.transcripts.keep` again at each part, a value that does not read keeps none, and a turn made while the
  keeping was off is not written later (the old record's `keeps_turns`).
- **Rules kept from the old drivers**, each with a test beside the code: one floor; a cut retires the reply and tells
  the player; late parts of a retired reply change nothing wherever they arrive (VOICE-I3, also as a property over
  random orders of parts); a listener's sound of any length changes nothing (VOICE-I5); the record of a cut reply holds
  what was played, not what was written (VOICE-I6); a reply whose model call ended without a stop is an incomplete turn
  (FIX 7808); someone who enters stops a live reply and nothing said to the old audience is carried to the next reply
  (FIX 1389); the next reply's model is told what the person heard of the reply before, and what was heard of a stopped reply
  settles on the player's acknowledgement of the stop, or on the count known when the next reply starts or the call
  ends (FIX 4899); a hold outside 100
  to 150 ms is refused, and the refusal names `voice.cut.hold`.
- **The Grant the pack asks for itself** names the verbs its body calls (and the two the hub's walk calls inside
  them): a call a body makes runs with the pack in the chain of holders beside the caller. The pack starts nothing of
  its own.

## Choices of this run

- `// CHOICE[VOICE-sustained]`: the old session cut on ANY speech held to the sustained hold, whatever it said; the
  brief says a listener's sound does not take the floor however long. The brief's reading is built, in the spine: a run
  of speech whose words so far are only a listener's sound is not counted as speech. The ported floor is unchanged.
- **A reply a rule stops says nothing.** All the sound of a reply is handed out by one act, so every clause is judged
  before any is spoken; the old stream could have played the clauses before the stopped one. A detection only narrows.
- **Both turns of an exchange are written when its reply is over**, as the old record wrote them once the answer had
  stopped: at the reply's drain, at its cut, or with the next part that settles. The act that MAKES a reply writes no
  turn, so a reply whose model call fails leaves none behind and the same part handed in again writes none twice.
  Each turn leaves the owed list when its write is done or held for an ask; a refused write keeps it owed.
- **A cut waits on nothing and fails for nothing.** It tries the turns owed and goes on whatever they answer. Only a
  part that settles (the drain, the next utterance, the hang-up) is refused by a write that is refused, and only
  when that act has written no turn yet.
- **A reply that ended without a stop is kept as an incomplete turn** (CHOICE[VOICE-2] carried to it; the old record
  kept nothing of a turn whose answer never stopped).
- **A key is declared when code reads it.** Not declared in this run, each with the piece that will read it:
  `voice.early_recall.fires` and `voice.early_recall.extract` (recall on unfinished words), `voice.render.check` and
  `voice.render.rerolls` (hearing a rendered clause back), `voice.stream.max_audio_ms` and `voice.playout.queue` (live
  hearing and the player's queue, needs G25 and G75), `voice.transcripts.announce` (the announcement's turn needs the
  names of the agent and the Owner, which no read gives this pack), `voice.identity_ask.seconds`,
  `voice.room.candidates`, `voice.offer.lifetime`, `voice.room.offer_idle` (the offer and the question about an unknown
  speaker). The old tree names no value for a room offer's idle time; the nearest fixed idle wait in it is 60 s.
- `// CHOICE[VOICE-mismatch]`: the narrowing on a voice that matches nobody is one Bool, `voice.mismatch.narrows`, on by
  default, NORMAL, at the vault and a project. It is NOT declared yet: nothing settles a speaker in this run
  (`speaker.match` takes vectors in an embedding space that nothing hands this pack, and a stranger has no audience
  form, need G8), and a switch that changes nothing would be untrue.
- Two keys the brief does not list, because the old chunker held them as numbers: `voice.clause.punctuation` and
  `voice.clause.min_words`.
- The brief said "effects: none" and "the Grant it asks for itself: none". The install refuses a write that names no
  effect, so the two writes name `voice.sound_handed_out` (unguarded); and the Grant is as said above.

## The gate, sentence by sentence (the brief's section 6)

| # | state | what holds, and the test | what does not, and why |
|---|---|---|---|
| 1 | NOT PASSED | Sound in parts, in the text's order; no row of the pack and no kept answer of a `voice.*` verb holds it; one receipt of `model.speak` under the act for each part: `voice_say_with_a_filler_of_the_speech_slot_returns_sound_in_parts_and_no_row_and_no_kept_answer_of_a_voice_verb_holds_sound_and_each_part_is_one_speech_receipt_under_the_act` | "No kept answer of the Store holds sound", for exactly one call: the hub keeps the answers of `model.speak` and of its attempt, and has no twin off the record for speech (NAMES-GAP[model-routing]: `model.speak.unkept`); the test pins today's kept answers as today's. "The receipt counts the parts": a receipt carries one word and no number: VOICE-N1. |
| 2 | NOT PASSED | On the bench: `an_answered_exchange_is_two_turns_in_the_calls_thread_and_the_agents_turn_is_written_when_its_sound_was_played`, `with_the_pack_talk_not_installed_the_reply_is_spoken_a_cut_still_stops_the_player_and_the_part_that_settles_the_turns_is_refused_and_names_them`, `with_voice_transcripts_keep_off_no_turn_of_a_call_with_other_people_is_written_and_the_callers_own_call_keeps_its_turns`. Through the Gate, a call with a member in its roster and the turns switched off: `one_spoken_question_is_heard_answered_and_spoken_a_cut_stops_the_player_and_with_voice_transcripts_keep_off_no_turn_is_written` | G75 (the call is one act with one receipt); the pack `talk` is not built. |
| 3 | NOT PASSED | On the bench: `speech_held_for_the_cut_hold_with_a_word_stops_the_player_and_the_agents_turn_holds_only_what_was_played`, `a_stop_the_player_never_acknowledges_settles_on_the_count_known_when_the_next_reply_starts_or_the_call_ends`, `a_listeners_sound_of_any_length_changes_nothing`, `speech_held_for_the_sustained_hold_takes_the_floor_with_no_clear_word`. Through the Gate: the cut and its receipt word, in the test of the whole path | G75, G42, G25: "nothing of the old reply is played after it" is the caller's player until an act stays open; the pack `talk` is not built. |
| 4 | NOT PASSED | Through the Gate, with a member who joins in the frame's audience: `someone_who_joins_while_a_reply_plays_stops_it_and_the_receipt_ends_in_voice_cut_roster_changed`. On the bench: `someone_who_enters_during_a_reply_stops_it_and_the_receipt_ends_in_the_roster_word`, `a_reply_is_made_from_what_recall_found_for_the_roster_of_that_moment_and_then_the_transcript` | G119, G75; the pack of recall has not landed, so the guest's row is not proved through the Gate. |
| 5 | NOT PASSED | `after_a_close_a_reopen_and_a_tick_voice_sessions_lists_no_call_and_nothing_of_the_call_is_left_open` | "The turns written before are whole": the pack `talk` is not built. No hold of money exists to be left open: a paid offer is not served (MW-1). |
| 6 | NOT PASSED | No row of the pack and no kept answer of a `voice.*` verb holds words or sound (tests of sentences 1 and of the whole path: the sound as this pack hands it out is in no stored row) | The call's turns are the pack `talk`'s. For exactly two calls the words stay kept: the words heard, in the hub's kept answers of `model.transcribe` and its attempt, and the clip, in those of `model.speak` (NAMES-GAP[model-routing]: `model.transcribe.unkept`, `model.speak.unkept`); the test of the whole path pins the heard words there as today's. The reply's words are in no stored row (the same test). An erase of a turn that reaches the kept answers of the acts that made it is VOICE-N2. |
| 7 | PASSED | `a_member_with_no_grant_that_names_voice_session_is_refused_by_the_gate_and_the_body_is_not_called_and_the_owners_call_starts` (the Gate's word `grant.missing_power`) | |
| 8 | NOT PASSED | A refused nested call ends the part with `voice.call_refused`, which carries the inner word and sentence; the caller's state is as before, so the call goes on with the next part | MW-1: a paid offer is not served, so Line takes and refuses no hold; G21. |
| 9 | NOT PASSED | No socket, no outside request, no delete: `the_declaration_names_three_verbs_and_no_kind_job_hook_port_or_outside_request`, and every call on the bench answers an empty batch. A verdict "stop" cuts the reply: `with_a_rule_of_egress_policy_in_force_a_verdict_stop_cuts_the_reply_with_voice_cut_by_verdict` (the real pack, a pattern the Owner wrote, and the same question answered in sound once the pattern is gone) | "With no rule no call of `egress.judge` is made": this body cannot know whether a rule of another pack is in force; it waits for a read verb of `egress-policy`. Today: no call when that pack is not installed, one call a clause when it is. |

The four every pack owes: installed and used with no step by hand (every door test: the core's verb and one tick); a
close, a reopen and a tick (sentence 5's test); a second reader who must not see (sentence 7's test: the same place
without the power, and another place with the role's powers); an erase with the body switched off has no row of this
pack to reach (below).

## What stays after an erase, and why

Of this pack: nothing. It declares no kind and writes no row; the answers of `voice.say` and `voice.session` are not
kept; no refusal carries a word of content. The state of a call is handed to the caller and kept nowhere.

Not of this pack, and still there: the Gate's kept answers of two of the hub's verbs this body calls hold the words
heard (`model.transcribe`) and the clip (`model.speak`), and of each their attempt. An erase of a turn does not reach
them. The hub has a twin off the record for `model.generate` alone, and the reply is asked through it: the reply's
words are in no stored row (proved by a scan in the test of the whole path).

## What is NOT done, each with its reason

- **The live act** (sentences 2 to 4): needs G75, G42, G25, G119. Until then a repeat of the SAME part is told "done,
  the answer is not at hand" (the answer is not kept), and the caller has lost that part's state: it starts a new call.
- **Turns through `talk`**: the form of `talk.turn.post` is spelt from section 2 of that pack's brief and is a guess of
  its fields' order; the call's earlier turns in a reply's request (`reply_marks`) wait for it. With `talk` not
  installed a reply is still spoken and a cut still stops the player; the part that settles the turns is refused, and
  the refusal names the turn it could not write.
- **The dividers of a call with other people** (old `voice_host/record.rs`, `open` and `close`: a row where the call
  starts and one where it ends with its length, written whatever the keep switch says; none for the caller's own
  call), the line a call opens with and the announcement that a transcript is kept: not built. They are rows of the
  conversation for which the brief of `talk` names no verb, and their wording (`call_wording`, ported) needs the
  caller's number or the names of the people in the room, which nothing hands this pack.
- **A stranger on a line** who is no contact has no audience form (G8), so a call with such a stranger and nobody
  else in the roster counts as the caller's own call and keeps its turns whatever the switch says. The caller names
  the stranger as a contact in the frame's audience, or the start of a call gains a field for it.
- **Recall on unfinished speech** (`early_recall`, `extraction_answer`, ported and not called): the words heard so far
  arrive with "I speak"; firing recall on them is the next piece. `recall.ask`'s forms are spelt from its names file and
  not compared byte for byte: that pack has not landed.
- **Who speaks** (`speaker.match`, the mismatch Setting): see CHOICE[VOICE-mismatch].
- **The agent's instructions** in a reply's request: they are a row of another pack; no read verb is named for them.
- **What a reply's recall found and withheld, told to the caller's client** (the old first event of a turn): no part
  of the answer carries it. What recall found goes into the reply's request as a message of the user's side before the
  transcript, never as an instruction, in the text form the recall pack writes; the old fence around it is that pack's.
- **A room that a missing entry holds starts no turn** (FIX 3342 of the old reply builder) and the entry barrier
  before a chunk is played: they read who is present now (need G119). Today the roster is what the frame of each
  part names.
- **Clips with each call**: when `agentvoice.voice_for` answers clips, the hub's speech call has no field for them:
  the text or the reply is refused, and the refusal says so. Nothing is said in another voice than the one asked
  for: a voice that is withdrawn, evicted or stale (`agentvoice.no_voice`) refuses too, before the reply's model is
  asked (the old render bound the voice before the first word). Only with the pack `agent-voices` not installed
  does the speech offer's own voice speak.
- **A voice's id and the offer that speaks**: the id `agentvoice.voice_for` hands out is the provider's own, and the
  hub's walk may serve a speech call by an offer of ANOTHER provider, where that id names nothing or another voice.
  This pack cannot name the offer of the voice's provider: it would read the hub's offers and make one attempt at
  the right one. Until then a voice is right only where the role for speech is bound to offers of its provider.
  (The old code let a voice made from the owner's clips fall back to other speech routes only where the leave to
  render it reached, FIX 3195; that rule is the binding's, in the pack `agent-voices`.) The voice is bound once for each
  reply; the old render checked it again before each sentence, and here all clauses of a reply are rendered by one
  act.
- **The offer to say more than a listener may hear** (the old `genui/voice_offer.rs`): not started.
- **Live words while the person speaks** (`live_words`), the stream meter of `pcm`, the playout queue and the render
  buffer: ported and not called; they belong to an act that stays open.
- **After a hold**: a nested call whose answer is not kept (`egress.judge`, `model.generate.unkept`) is "done, not at
  hand" when the act runs again for another call that was held, and the part is refused `voice.answer_not_at_hand`;
  a reply whose own filler asked first is handed its answer once.
- **A second machine**: nothing of a call is on any machine but the caller's.

## Old lines each piece stands for

| piece | old files (lines) | new files (lines of code) |
|---|---|---|
| the floor and its states | `voice_cascade/session.rs` (1,104), `cancellation.rs` (94), `backchannel.rs` (130) | `floor.rs` 437, `stop_plan.rs` 104, `listen_words.rs` 150 |
| what was heard, the clauses of a reply | `voice_cascade/heard.rs` (203), `stream.rs` (113), `voice_host/speech.rs` (797); the chunker of the old model crate, `llm/subscribers.rs` 50 to 125 (76) | `heard.rs` 317, `clauses.rs` 69, a part of `body/session.rs` |
| the reply | `voice_host/brain.rs` (1,211) | `reply_marks.rs` 50, a part of `body/session.rs` |
| what a call keeps | `voice_host/record.rs` (980), `call_wording.rs` (202) | `call_wording.rs` 111, a part of `body/session.rs` |
| the check before sound is played | `voice_host/playout_queue.rs` (109), `entry_barrier.rs` (129), `phone.rs` (246) | `playout.rs` 89, the roster of each part in `body/session.rs` |
| recall on unfinished speech | `voice_cascade/retrieval.rs` (278), `preparation.rs` (216), `voice_host/extraction.rs` (223) | `early_recall.rs` 276, `extraction_answer.rs` 113 |
| speech in and out | `voice_host/media_bridge.rs` (968), `voice_cascade/media/` (1,362) | `pcm.rs` 232, `live_words.rs` 132, `render_buffer.rs` 182, `speech_answer.rs` 132, `body/say.rs` 85 |
| a long text as several calls (COPY) | `voice_cascade/speakable.rs` (51) | `speakable.rs` 53 |
| the declaration and the forms | `voice_host/mod.rs` (560), `voice_cascade/protocol.rs` (297) | `lib.rs` 138, `declaration.rs` 104, `forms.rs` 153, `settings.rs` 82 |
| the live act | `voice_host/connection.rs` (878), `wire.rs` (215), `public_loop.rs` (448) | `body/mod.rs` 147, `body/session.rs` 536 |
| the forms of the packs called | none (each was a call inside one process) | `called.rs` 477 |

## The names other packs lean on

`phone-line` calls `voice.session`: its forms, words and the rule of the state are in `src/forms.rs` and `src/lib.rs`.
The stand-in of the door tests answers as a speech wire does in the hub's forms (`tests/voice/stand_ins.rs`): a speech
call with ONE audio part, a RIFF/WAVE clip in standard base64; a hearing call and a reply with one text part. The
shapes are read from the hub's forms and from the old `voice_cascade/media/mod.rs`; no provider is reached.
