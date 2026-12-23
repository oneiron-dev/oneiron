# pack-voice: notes of the builder (the spine, and the first mend run after a second reading)

## The three numbers (measured on the builders' machine, three runs each, load about 14)

| what | figure |
|---|---|
| lines of Rust, tests apart | 4,547 (the 14 modules ported before the spine: 2,378; the spine: 1,791; the mend run: 378) |
| lines of tests | 2,735 (1,999 beside the code, 736 under `tests/voice/`); the mend run added 739 |
| `cargo check -p pack-voice` after a one-line edit | 0.71 s, 0.82 s, 0.79 s |
| `cargo test -p pack-voice` after a one-line edit, build and run | 4.5 s, 4.1 s, 4.8 s (111 tests: 98 beside the code in 0.7 s, 13 doors in 1.2 s) |
| after the second mend run | 93 lines of code more (net), 210 of tests; 119 tests (105 beside the code in 0.6 s, 14 doors in 0.7 s to 1.4 s); `cargo check` after a one-line edit 1.0 s, `cargo test` build and run 4.1 s (one run each, load about 5) |
| after the third mend run | 32 lines of code more (net: `body/session.rs` 19, `forms.rs` 10, `body/mod.rs` 3), 117 of tests; 123 tests (108 beside the code in 0.6 s, 15 doors in 1.2 s to 2.6 s); `cargo check` after a one-line edit 0.8 s, `cargo test` build and run 5.3 s (one run each, load about 14) |
| after the fifth mend run (the hub's follow-up) | 6 lines of code fewer (net: `body/say.rs` -6, `body/session.rs` +1, `called.rs` -1), 76 of tests more (`tests/voice/stand_ins.rs` +78, `gate.rs` +17, `spine_tests/voices.rs` -19); 126 tests (110 beside the code in 0.6 s, 16 doors in 0.9 s); `cargo check` after a one-line edit 4.6 s, `cargo test` build and run 3.2 s (one run each, load about 6) |
| after the fourth mend run | 34 lines of code more (net: `body/session.rs` 29, `lib.rs` 4, `body/mod.rs` 1); tests: 3 doors more, 3 tests and the property test changed by the rulings, the spine's tests split into six files; 125 tests (110 beside the code in 0.8 s, 15 doors in 1.5 s); `tools/test_change.py`: build 2.0 s, run 1.5 s (load about 46) |
| old lines the pack stands for | 21,190 (3,328 of them tests read as cases, 6,956 dropped) |

`tools/crate_seconds.sh` was not run: it checks the whole workspace, on a machine shared with eleven builders.

## The first mend run: the second reader's lines

A second reader read the first build and wrote 36 lines (11 heavy, 19 medium, 6 light). Each line was checked in the
code first; each mend has a test that was red before it. What changed for a caller is in the next part; the lines:

| line of the reading | what was wrong | the mend, and its test |
|---|---|---|
| the state a caller hands back was trusted (`body/session.rs`) | an older or a changed state was taken; a decoded sound format skipped its constructor | the state names its call, actor, place and sequence; ONE small row a live call names the last state handed out; any other state is refused. `a_state_is_taken_once_and_only_from_the_actor_and_at_the_place_it_was_handed_to_and_the_calls_row_holds_no_word_and_goes_with_the_call`, `no_bytes_handed_in_as_a_state_are_taken_or_make_the_body_panic`, and through the Gate `a_state_handed_in_a_second_time_or_at_another_place_is_refused_and_the_calls_one_row_holds_no_word_and_is_deleted_when_the_call_ends` |
| a part that waited left its sound in the Gate's waiting rows | the act answered "waiting on" an inner act | no act of the body waits: a held inner call ends the act refused, `voice.inner_act_held`. `a_part_of_a_call_and_a_say_whose_inner_call_is_held_end_refused_and_never_wait_and_the_same_part_sent_again_is_done`. The hold of the verb itself, before the body runs, is the core's: VOICE-N3 |
| the audience submitted was trusted; an empty roster was the Owner's private call | all sound of a reply left in one answer; a call with nobody named kept its turns whatever the switch said | one clause a part (`More`), and a join or a leave cuts first; no call is private without proof. `a_replys_sound_is_handed_out_one_clause_a_part_and_a_join_or_a_leave_before_the_next_clause_cuts_the_reply_first_and_speaks_no_more_of_it`, `no_call_is_private_without_proof_with_keeping_off_a_call_with_an_empty_roster_is_refused_like_any_other_and_a_call_does_not_become_private_when_its_guest_leaves` |
| a stop and the end of a call were lost when the same part failed afterwards | the whole part was refused | what stands at the last stop is answered, with `NotDone`. `a_join_told_with_a_sound_part_whose_hearing_is_refused_still_stops_the_player_and_the_part_sent_again_is_heard`, `a_cut_by_the_speaker_stands_when_the_reply_to_their_words_is_refused_and_an_ended_sound_of_no_bytes_asks_for_it_again_without_hearing_twice`, `the_end_of_a_call_is_told_when_its_turns_cannot_be_written_and_a_hang_up_again_writes_them_once_and_deletes_the_calls_row` |
| the egress check judged the pieces cut for speech | a pattern across a cut was never seen | each clause is judged whole, then cut. `a_pattern_that_lies_across_the_cut_of_a_long_clause_stops_the_reply_and_no_piece_of_it_is_spoken` |
| the hub's kept answers held the heard words and the clip with keeping off; the key's strictest value was "keep" | the outer flag alone said "off the record" | a call whose keeping is off does not start, hear or speak (`voice.keeping_off_not_served`) until the hub has twins that keep none; the strictest value is OFF. `with_keeping_off_a_call_does_not_start_hear_or_speak_and_the_refusal_names_the_key_and_a_live_call_is_still_stopped_and_ended`, `where_voice_transcripts_keep_cannot_be_read_the_settings_own_fold_hands_the_body_off_and_the_call_is_refused_and_the_default_stays_on`, and through the Gate `with_voice_transcripts_keep_off_a_call_does_not_start_or_hear_and_a_text_is_not_said_and_the_refusal_names_the_key_and_no_request_reaches_a_filler` |
| with no count from the player everything handed out was written down as said | at a stop and at a drain | only what the player confirmed. `with_no_count_from_the_player_nothing_of_a_reply_is_recorded_as_said_and_a_count_short_of_the_reply_records_the_clauses_it_confirms` |
| the two turns of an exchange could be posted twice | no once-key | a key from the call, the exchange and the turn's place. `a_part_refused_after_it_posted_turns_and_sent_again_posts_them_under_the_same_once_keys_and_every_turn_of_a_call_has_its_own`, and against the stand-in for `talk` `an_exchange_the_player_confirmed_is_two_turns_each_posted_once_under_its_own_once_key_through_the_stand_in_for_talk` |
| a voice's id went to a walk that may choose another provider | no check of the offer | `model.offers` before each clause; a sound of another provider's offer is dropped; `voice.voice_not_bound`. `a_voice_speaks_only_through_an_offer_of_its_own_provider_checked_before_each_clause_and_no_sound_of_another_offer_is_handed_out` |
| sound handed in in parts counted as speech before its words were known (medium) | a listener's sound cut the reply | `a_listeners_sound_handed_in_in_parts_before_its_end_takes_the_floor_by_no_hold` |
| a cancelled reply was spoken (medium) | | `a_reply_whose_model_call_was_cancelled_is_not_spoken_and_the_part_is_refused` |
| a refused speech call lost the clauses rendered; a final met a live reply and was dropped; no clause stayed pending (three medium lines) | mended by the clause a part and by the kept final | `a_clause_whose_speech_is_refused_stays_next_and_a_final_that_meets_a_live_reply_is_kept_for_the_next_ended_sound` |

The same faults elsewhere in the pack (the reader finds one place, the mend finds its twins): `voice.say` waited on a
held speech call as a part did (mended with it); the format inside the utterance buffer was read without its
constructor, as the start's was (both read through it now); the end of a call was lost to a refused turn as a stop
was to a refused hearing (one mechanism for both); a drain wrote the whole text on the caller's word as a stop wrote
what was handed out (both read the player's count now); the voice of `voice.say` went to the walk as a reply's did
(one speech call for both). NOT mended, the same kind of fault: recall for a reply is asked with the audience of the
frame, and an empty audience is the caller's own whole view, though a stranger nobody named may hear the reply (it
waits for G8 and G119, with the line on who speaks).

## The second mend run: the lines of the second reading

A second reader read the first mend and wrote of its eleven heavy lines: five mended, six half; one new heavy line
and three medium ones. This run took the five lines its lead named; each was checked in the code first.

| line of the reading | what was found | the mend, and its door (red before) |
|---|---|---|
| the verdict was asked for each CLAUSE (`body/session.rs`), and a clause ends at a comma or after six words | true: a card number after five words was in no clause, and was spoken | what is judged is the SENTENCE, whole, before anything of it reaches the cutter or a speech call; a sentence is judged when the clauses before it are out, and a "stop" cuts the reply there; a reply with no sentence end is judged whole (`clauses::first_sentence`). `a_pattern_across_a_six_word_cut_or_across_a_comma_is_judged_in_its_whole_sentence_and_is_not_spoken_and_the_clauses_before_that_sentence_are`; through the Gate `with_a_rule_of_egress_policy_in_force_a_verdict_stop_cuts_the_reply_with_voice_cut_by_verdict` |
| `voice.say` still spoke through the kept speech call with keeping off | true | one rule for both doors (`served_only_while_kept`): refused `voice.keeping_off_not_served` before any nested call. `with_keeping_off_voice_say_is_refused_with_the_word_and_the_reason_of_a_call_and_makes_no_nested_call`, and in the Gate's door of keeping off |
| a caller that crashes or never hangs up leaves its call's row for ever; `voice.sessions` was a constant empty list | true | a row is live for a day after its last part (`CALL_ROW_LIVE_MS`); `voice.sessions` lists the live ones; that person's next start at that place deletes the rest. `voice_sessions_lists_the_calls_whose_row_is_live_and_a_row_older_than_the_ceiling_is_not_listed_and_is_deleted_at_the_next_start_of_that_person`; through the Gate `voice_sessions_lists_a_live_call_and_today_still_after_a_close_a_reopen_and_a_tick_and_once_the_call_ended_no_call_no_ask_and_no_row_of_it_is_left` |
| a held inner call leaves its held row, with its input, when the outer part ends refused (`body/mod.rs`) | NOT SO for an act that ends refused: the Gate ends the held inner act and its ask with it, and the input is in no stored row (`a_say_whose_speech_call_is_held_ends_refused_and_the_held_inner_act_goes_with_it_no_ask_stands_and_the_text_is_in_no_stored_row`, through the Gate, with a filler that asks first). TRUE for a part that told a stop first: it is answered, so it ends DONE with `NotDone`, and an act that ends done keeps its held inner act | the pack cannot drop it: VOICE-N3 has the line; `a_part_that_told_a_stop_asks_no_nested_call_that_can_be_held_after_it_and_a_hold_in_the_part_sent_next_ends_that_part_refused` proves that, since the fourth mend run, a part that told a stop asks no such call. The refusal for an answer not at hand no longer says "ask again": `an_answer_not_at_hand_ends_the_act_and_its_refusal_says_that_sending_again_makes_the_calls_a_second_time` |
| the check of the voice's provider is an act of its own before the speech call (`body/say.rs`) | true: between the two the hub's walk can fail over, and the clause and the voice's id then reach another provider; only its sound is dropped | CLOSED by the fifth mend run: every speech call writes the voice as `<provider>/<voice>`, so the hub's walk asks only that provider's offers and never fails over to another; the pack's own check before each clause and its drop of another provider's sound are gone, and a door through the hub's real pack proves the rule (`a_voice_named_with_its_provider_is_said_by_its_offer_behind_a_paid_offer_of_another_and_never_reaches_the_other_provider_when_its_own_offer_fails`) |

The same faults elsewhere (the twins): a text is cut for speech in one more place, `voice.say`, and no verdict is
asked there at all (its text is the caller's own, said to the caller alone: CHOICE[VOICE-4]); the kept speech call
with keeping off had one more door, `voice.say` (mended above), and no third (the parts that stop and end a call
make no hearing and no speech call); a row left for ever: the call's row is the pack's only kind. NOT mended, the
same kind: a pattern that lies across a SENTENCE end is not seen (the old code judged sentences too); turns owed in
the state of a caller that never comes back are lost with it (they were never rows).

What the sentence rule changed for a caller: a reply that a rule stops is cut AT the stopped sentence. The sentences
before it were spoken (the old code spoke them too); the first mend spoke nothing of such a reply. A stop by a
verdict after sound was handed out waits, like every stop, for the player's count before the agent's turn is
written. The state's form is 3: a state of form 2 is refused as unreadable (a call in flight over the change starts
again).

NOT done of this line: a job of the pack's own that deletes the stale rows. It can be declared (one arming for each
call's row, due a day after its last part, reversible work with no ask: the guide's part on jobs); this run had no
time left for it, and that person's next start does the same work.

## The third mend run: the lines of the third reading

A third reader read the second mend: two new heavy lines that came in with the mends, and one medium line. This run
took those three and nothing else; each was checked in the code first, and each was true.

| line of the reading | what was found | the mend, and its door (red before) |
|---|---|---|
| one sentence was judged a part, and the state answered after every part held the WHOLE reply in plain bytes (`body/session.rs`) | true: a sentence a rule would stop left the body inside the state one part before its verdict, and after a stop it stayed in the state with what followed it | NOTHING UNJUDGED LEAVES THE BODY, in sound or in state: every sentence is judged, each whole, by the part that makes the reply, before the reply is in a state (`judged`); the state takes only the sentences that passed; the stopped sentence and everything after it is dropped in that act and asked about no further. `every_sentence_of_a_reply_is_judged_before_any_state_is_answered_and_no_state_answer_or_turn_holds_a_stopped_sentence_or_what_follows_it` (the whole answer of every part, before the stop and after it, and every turn, speech call and later reply), and through the Gate with the real `egress-policy` the state answered before the stop and the state answered with it: `with_a_rule_of_egress_policy_in_force_a_verdict_stop_cuts_the_reply_with_voice_cut_by_verdict` |
| `voice.sessions` listed every call row the view gave, and the kind has no reader rule (`body/mod.rs`) | true: a member let in at another place was answered the Owner's live call at home, its place and its start | a live call is its person's: the verb reads the rows by the key of the proved actor alone, so nobody lists another person's call. `a_member_at_another_place_and_a_member_at_its_place_list_nothing_of_the_owners_live_call_and_the_owner_lists_his_own` (through the Gate); the bench test that pinned the fault is turned round. The kind stays WITHOUT a reader rule: the rule that names the subject of a key (`ReaderRule::SubjectAndOwner`) is refused at the install today (VOICE-N4), and with no rule no read of another pack is given the rows |
| the sweep of stale rows deleted a row by its age alone (`body/session.rs`) | true: an ended call that still owed turns lost its row at that person's next start after a day; the hang-up again was refused `voice.call_ended` and the turns were lost | the row says whether turns are owed (`CallRow::turns_owed`: a flag, no word), and the sweep spares such a row. `a_stale_call_that_ended_owing_turns_keeps_its_row_through_that_persons_next_start_and_a_hang_up_again_writes_the_turns` |

The same faults elsewhere (the twins). Text that leaves the body unjudged: the note for the next reply's model was
made from the whole written reply, and is now made from what passed (one mark stands for the text a verdict cut
away, so the model is still told that the person did not hear the rest: the old rule of the note, FIX 4899); a
whole turn at a drain is the passed text, and a reply a verdict cut never drains; `voice.say` speaks the caller's
own text to the caller alone and asks no verdict (CHOICE[VOICE-4]). Rows read for another person: the state handed
back and the sweep read by the proved actor's key already; the pack has no other read. A delete by age alone: the
sweep is the only one. FOUND AND MENDED as a twin of both lines: `voice.sessions` and the sweep took that person's
rows at EVERY place, so a caller at one place was answered their call at another, and a start at one place deleted
their stale row at another (a delete outside the place the act was judged at, which the core is about to refuse).
Both take only the rows at the place of the act, as the check of a state handed back did:
`a_callers_own_call_at_another_place_is_not_listed_here_and_its_stale_row_is_not_cleared_by_a_start_here`.

What changed for a caller: `voice.sessions` answers the caller's OWN live calls at the place it is called at. A reply's sentences are all judged
in the part that makes the reply (one call of `egress.judge` a sentence, up to the first that is stopped), where
the second mend judged one sentence a part; the sound still comes one clause a part, and the stop is still told
when the clauses before the stopped sentence are out. The state's form is 4: a state of form 3 is refused as
unreadable (a call in flight over the change starts again). The call's row gains `turns_owed`.

NOT done, and said plainly: a row that says turns are owed is spared whatever its age, also the row of a call that
never ended (its caller went while a reply played, with the person's turn owed): such a row stands until its
caller comes back with the state or the person is erased. No job of the pack clears stale rows (as after the second
mend run).

## The fourth mend run: the lines of the second reading of the third mend run

The second reading of the third mend run gave one medium line (V4-1), the old half line on a held inner act of a
done act, and two low lines. This run took them, after the merge of landing 93; each was checked in the code first,
and each was true.

| line of the reading | what was found | the mend, and its door (red before) |
|---|---|---|
| V4-1: `turns_owed` was set whenever turns were owed (`body/session.rs`) | true: a live call owes the person's turn for the whole length of every reply, so the row of a call whose caller left mid-reply was spared by every later start, for ever, and its state could be handed back days later | the ruling: the flag is set only for an ENDED call that still owes turns (`state.floor.is_ended() && !state.owed.is_empty()`); a state whose row no part touched for the ceiling, and that owes no turns, is refused `voice.call_ended`, as the sweep of a start would take it. `a_call_left_while_a_reply_played_is_not_resumed_after_the_ceiling_and_loses_its_row_at_that_persons_next_start` |
| the half line on a held inner act of a done act (`body/mod.rs`, `held`) | true: a part that told a stop is answered and ends done, and after the stop it heard, recalled, asked the reply, judged every sentence and spoke; a hold of any of those calls stood with its input at an ask resumed for nobody | the ruling: after a told stop the part starts no nested call that can be held (`Run::holds_nothing_after_a_stop`). The hearing (after a stop of a roster change) or the reply (after a cut) is refused beside the stop with the new word `voice.left_for_the_next_part`; the caller sends the same sound again, or an ended sound of no bytes for words already heard. A turn's post is not stopped: its hold is taken as the turn written, and its input is the turn. `a_part_that_told_a_stop_asks_no_nested_call_that_can_be_held_after_it_and_a_hold_in_the_part_sent_next_ends_that_part_refused` (the pin of today turned round), `a_join_told_with_a_sound_part_whose_hearing_is_refused_still_stops_the_player_and_the_part_sent_again_is_heard`; the property test plays the caller and sends the part on |
| LOW: a refused verdict on any sentence refused the part that heard the person (`body/session.rs`, `judged`) | true: the resend heard and generated again, paid twice, and the reply could come out different | a refusal of the verdict on a LATER sentence stops the reply there, as a verdict stop: the sentences that passed are spoken and the part is done; only a refusal on the first sentence refuses the part. A held verdict still ends the part refused, so the Gate ends the held act with it. `a_refused_verdict_on_a_later_sentence_keeps_the_sentences_before_it_and_stops_the_reply_there` (the stand-in for `egress-policy` answers its published word `egress.source_required`) |
| LOW: `spine_tests.rs` was 1,156 lines | true | the bench stays in `spine_tests.rs` (349 lines); the 36 tests moved whole into `spine_tests/{replies,turns,floor,state,keeping,voices}.rs`, none over 263 lines; no test changed its name or its body (the sorted lines of the old file equal those of the new files, module lines apart); the property seeds moved beside `floor.rs` |

THE CALLER LINE OF THE HUB'S SECTION 0a, on landing 70. Every call of the hub's kinds that this body makes
(`model.transcribe.unkept`, `model.generate.unkept`, `model.speak.unkept`, `model.offers`) writes the line of the hub's names page,
section 0a, exactly: `binds: vec![RowKey::new(Name::new("model.fill"), postcard::to_allocvec(&cx.place))]`, the fill
turn of the act's own place (`body/mod.rs`, `call`). On landing 70 the hub declares `model.fill` as a kind its
callers may name, so a part or a `voice.say` that is held first is asked ONCE, and the one yes carries the hub's walk
below it, a failover's second attempt too. No other nested call names a row: `every_call_of_the_hub_names_the_fill_turn_of_the_acts_place_and_no_other_nested_call_names_a_row`.
What the hub's page still names as a gap (its need MR-10): the turn is one machine's row, so a change of the catalogue
made on another machine does not end a fill of ours held here.

THE HUB'S FOLLOW-UP, on landing 104 (the fifth mend run): hearing and speech call `model.transcribe.unkept` and
`model.speak.unkept`, and the Grant asks those powers in place of the kept verbs and of the kept attempt: the Gate
keeps no answer of any call of the hub this body makes. Every speech call writes the bound voice as
`<provider>/<voice>`; a reply in a bound voice is still stopped before its model is asked when no offer of the
voice's provider can speak (`model.offers`). STILL OPEN: with keeping off a call does not start, hear or speak; the
hub keeps nothing of it now, but no door yet proves that recall and the verdict keep nothing of it either, so the
refusal stays (a next run: prove it and serve such a call).

MR-12 (`CoreCalls::inner_outcome`, landing 90): no note, pin or need of this pack names it; nothing to build.

## What a caller meets after the mend run

- A part more: `More { epoch }`, at the end of `PartIn`. A reply's sound comes ONE clause a part; ask for the next
  with `More` until `ReplyRendered`. A `More` whose frame names another roster than the part before cuts the reply.
- A part out more: `NotDone { word, why }`, at the end of `PartOut`: work after a stop or after the end of the call
  was refused; the stop stands; send again as the form's comment says.
- The state is taken ONCE, from the actor and at the place it was handed to. Never send a part twice with one state;
  after a refusal the state of the part before is still the one to send.
- Three refusal words more: `voice.inner_act_held`, `voice.keeping_off_not_served`, `voice.voice_not_bound`.
- `voice.transcripts.keep` is read for EVERY call (no call is taken for the caller's own). Off: the call is refused.
  Its strictest value is off; where the vault and a project differ, off holds (`FalseIsStricter`).
- After `StopPlaying` and before `Drained`, send `Played` with the player's count: with no count nothing of the
  reply is recorded as said.
- One kind of row, `voice.call`: the call's id, a sequence and a digest. One verb more is called: `model.offers`.
- SINCE THE SECOND MEND RUN: `voice.say` is refused with keeping off, with the word of a call. `voice.sessions`
  lists the calls whose row is live (a part within the last day), each with its place and its start. A reply that a
  rule stops is cut at the stopped sentence: the sentences before it come as sound first, then `StopPlaying`. A
  state whose call's row was cleared (no part for a day, then a start of the same person) is refused
  `voice.call_ended`. The row gains the moment the call started.
- SINCE THE THIRD MEND RUN: `voice.sessions` lists the CALLER'S OWN live calls at the place of the act and nobody
  else's; a start clears that person's stale rows at its own place only. Every sentence of
  a reply is judged before the first state of that reply is answered, and a state holds only sentences that
  passed. The state's form is 4. The row gains `turns_owed`, and a stale row that owes turns is not cleared.

## What is built

Two functions, `declaration()` and `body()`. Three verbs, ten keys, five receipt words, fifteen refusal words, one
unguarded effect, one kind of row (a live call's: ids, a number, a digest), no job, no hook, no port, no request
outside the vault.

- **`voice.say`**: a text as sound. One `model.speak.unkept` for each piece of at most `voice.clause.max_bytes` (the copied
  `speakable`), in order; the agent's own voice through `agentvoice.voice_for` when one is asked (a voice that cannot be bound refuses); the
  answer is the sound, mono, 16 bits a sample, and is not kept.
- **`voice.session`**: ONE PART of a call in, the parts that follow from it out, and the call's state handed out and in
  (`// CHOICE[VOICE-G1]`: the contract has no verb whose input stays open for the length of a call). The parts in:
  the start, sound (with "I stopped speaking"), "I speak" with the words heard so far, what was played, "all was
  played", "the roster changed", "the player failed", "I hang up", "the next clause". The parts out: the words
  heard, one clause of sound, "no more sound of this reply", "stop playing" with its word, "the call ended", "not
  done". WHO CAN HEAR is the audience of the frame of
  each part, which the Gate judges.
- **`voice.sessions`**: a read. It lists the CALLER'S OWN calls whose row is live (read by the key of the proved
  actor alone; nobody lists another person's call): a row is put again by every part, and one no
  part has touched for a day (`CALL_ROW_LIVE_MS`) is of a caller that is gone. A call that ends with its process
  waits for an act that stays open (need G75).
- **The spine** (`src/body/session.rs`) calls the ported modules and reaches every other pack by a nested call:
  `model.transcribe.unkept` hears an utterance in the part that ends it (cut at `voice.utterance.max_seconds` into several
  calls); the floor decides; `recall.ask` is asked at the call's place with the roster as its audience and the deadline
  `voice.recall.deadline`; `model.generate.unkept` writes the reply, off the record (the lead's ruling: the Gate keeps
  no answer of it, so the reply's words stand in no kept answer; the hub serves it only by an offer whose filler has
  REPORTED, through the hub's `model.here.report`, that it keeps no answer of its entry, and before that report a
  reply ends `model.no_offer` inside `voice.call_refused`); the reply is cut into clauses in the old cadence;
  `egress.judge` is asked about every clause, whole, before any is spoken; `model.speak.unkept` renders one clause a part, in the voice named with its provider;
  `talk.turn.post` writes the turns, each under its once-key. `voice.transcripts.keep` is read again at each part
  for every call; a value that does not read keeps none, a turn made while the keeping was off is not written
  later (the old record's `keeps_turns`), and with keeping off a call does not start, hear or speak.
- **Rules kept from the old drivers**, each with a test beside the code: one floor; a cut retires the reply and tells
  the player; late parts of a retired reply change nothing wherever they arrive (VOICE-I3, also as a property over
  random orders of parts); a listener's sound of any length changes nothing (VOICE-I5); the record of a cut reply holds
  what was played, not what was written (VOICE-I6); a reply whose model call ended without a stop is an incomplete turn
  (FIX 7808); someone who enters stops a live reply and nothing said to the old audience is carried to the next reply
  (FIX 1389); the next reply's model is told what the person heard of the reply before, and what was heard of a stopped reply
  settles on the player's acknowledgement of the stop, or on the count it reported before when the next reply starts
  or the call ends (FIX 4899; with no count at all nothing is recorded as said); a hold outside 100
  to 150 ms is refused, and the refusal names `voice.cut.hold`.
- **The Grant the pack asks for itself** names the verbs its body calls (and the two the hub's walk calls inside
  them): a call a body makes runs with the pack in the chain of holders beside the caller. The pack starts nothing of
  its own. It names `codemode.view` too, which the body does not call: a plan of recall's that holds a program runs it
  as everybody on the way of the ask. The update that asks for it waits for the Owner's yes; while the pack does not
  hold it the effort's own plan answers, and recall's reply names `grant.missing_power`.

## Choices of this run

- `// CHOICE[VOICE-sustained]`: the old session cut on ANY speech held to the sustained hold, whatever it said; the
  brief says a listener's sound does not take the floor however long. The brief's reading is built, in the spine: a run
  of speech whose words so far are only a listener's sound is not counted as speech. The ported floor is unchanged.
- **A reply a rule stops is cut at the stopped sentence, and nothing unjudged leaves the body.** Every sentence is
  judged, whole, by the act that makes the reply, before any is spoken and before any state is answered (the third
  mend run; the lead's ruling); the sentences before the stopped one are spoken, as the old stream spoke them. A
  detection only narrows.
- **No call is private without proof** (the mend run; the lead's ruling). The old record kept the turns of the
  Owner's own call whatever the switch said, and the host fixed at a call's start which kind it was. Nothing proves
  a call private here (an empty audience proves nobody absent), so the switch is read for every call. The old rule
  for the Owner's own call comes back with a roster a host proves (G119).
- **A state is taken once.** The call's row names the last state handed out; the row is put with every part that is
  done and deleted by the part that ends the call (a call whose end left turns owed keeps it until a `HangUp` again
  wrote them). A caller who never hangs up leaves the row: ids, a number and a digest, no word.
- **The end of a call waits on no turn.** `Ended` is told first; turns that cannot be written stay owed with the
  row, `NotDone` says so, and a `HangUp` again writes them.
- **A ceiling in code**: `MAX_FINALS_KEPT` (16 stretches of words kept while a live reply keeps them from being
  answered; the oldest go first), beside the three of the first build.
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
| 1 | NOT PASSED | Sound in parts, in the text's order; no row of the pack and no kept answer of a `voice.*` verb holds it; one receipt of `model.speak` under the act for each part: `voice_say_with_a_filler_of_the_speech_slot_returns_sound_in_parts_and_no_row_and_no_kept_answer_of_a_voice_verb_holds_sound_and_each_part_is_one_speech_receipt_under_the_act` | "No kept answer of the Store holds sound" now holds: the speech call is `model.speak.unkept`, and the door proves that no stored row holds the clip. Left: "the receipt counts the parts": VOICE-N1 (the count is read from the receipts of the nested speech calls, one a part); a hold of `voice.say` before its body runs keeps its text: VOICE-N3. With keeping off `voice.say` is still refused (the hub keeps nothing of it now; the refusal stays until a door proves the rest). A bound voice stays at its provider by the hub's walk (the door of the hub's rule). |
| 2 | NOT PASSED | On the bench: `an_answered_exchange_is_two_turns_in_the_calls_thread_and_the_agents_turn_is_written_when_its_sound_was_played`, `with_the_pack_talk_not_installed_the_reply_is_spoken_a_cut_still_stops_the_player_and_the_part_that_settles_the_turns_is_refused_and_names_them`, `keeping_switched_off_during_a_call_drops_the_turns_owed_and_writes_none_and_a_value_that_does_not_read_keeps_none`. Through the Gate, against a STAND-IN for `talk`: `one_spoken_question_is_heard_answered_and_spoken_a_cut_stops_the_player_and_the_end_of_the_call_leaves_no_row_of_the_pack`, `an_exchange_the_player_confirmed_is_two_turns_each_posted_once_under_its_own_once_key_through_the_stand_in_for_talk`; keeping off: `with_voice_transcripts_keep_off_a_call_does_not_start_or_hear_and_a_text_is_not_said_and_the_refusal_names_the_key_and_no_request_reaches_a_filler` | Waits for `talk` (NAMES-GAP[talk]: the stand-in proves what this pack sends, not what `talk` writes; the form of the once-key, `once_for`, is this pack's reading of its brief, and no real `talk` proves that a turn posted twice is written once). G75 (the call is one act with one receipt). With keeping off the call is refused, not served off the record: NAMES-GAP[model-routing] (`model.transcribe.unkept`, `model.speak.unkept`). VOICE-N3. |
| 3 | NOT PASSED | On the bench: `speech_held_for_the_cut_hold_with_a_word_stops_the_player_and_the_agents_turn_holds_only_what_was_played`, `with_no_count_from_the_player_nothing_of_a_reply_is_recorded_as_said_and_a_count_short_of_the_reply_records_the_clauses_it_confirms`, `a_listeners_sound_of_any_length_changes_nothing`, `a_listeners_sound_handed_in_in_parts_before_its_end_takes_the_floor_by_no_hold`, `speech_held_for_the_sustained_hold_takes_the_floor_with_no_clear_word`. Through the Gate: the cut and its receipt word, in the test of the whole path | G75, G42, G25: "nothing of the old reply is played after it" is the caller's player until an act stays open; one clause at most is with the player when a cut comes. Waits for talk's names. |
| 4 | NOT PASSED | The cut is pinned: `a_replys_sound_is_handed_out_one_clause_a_part_and_a_join_or_a_leave_before_the_next_clause_cuts_the_reply_first_and_speaks_no_more_of_it`; through the Gate, with a member who joins in the frame's audience: `a_join_between_two_clauses_cuts_the_reply_before_the_next_is_spoken_and_a_stop_told_with_a_part_that_is_then_refused_is_still_answered` (the second clause never reaches a filler), `someone_who_joins_while_a_reply_plays_stops_it_and_the_receipt_ends_in_voice_cut_roster_changed`. On the bench: `someone_who_enters_during_a_reply_stops_it_and_the_receipt_ends_in_the_roster_word`, `a_reply_is_made_from_what_recall_found_for_the_roster_of_that_moment_and_then_the_transcript` | Waits for the core, G119: the roster is what the frame of each part names, not what a host proves at the moment of playing; the clause already with the player can still be played after a join. G75. The pack of recall has not landed, so the guest's row is not proved through the Gate. |
| 5 | NOT PASSED | `voice.sessions` reads the calls' rows, so the door can fail: `voice_sessions_lists_a_live_call_and_today_still_after_a_close_a_reopen_and_a_tick_and_once_the_call_ended_no_call_no_ask_and_no_row_of_it_is_left` (an ENDED call: no call listed, no ask, no row, after a close, a reopen and a tick), `voice_sessions_lists_the_callers_own_calls_whose_row_is_live_and_a_row_older_than_the_ceiling_is_not_listed_and_is_deleted_at_the_next_start_of_that_person`; a caller is answered only their own calls, through the Gate: `a_member_at_another_place_and_a_member_at_its_place_list_nothing_of_the_owners_live_call_and_the_owner_lists_his_own`; a stale call that ended owing turns keeps them: `a_stale_call_that_ended_owing_turns_keeps_its_row_through_that_persons_next_start_and_a_hang_up_again_writes_the_turns`; the list and the sweep stay at the act's place: `a_callers_own_call_at_another_place_is_not_listed_here_and_its_stale_row_is_not_cleared_by_a_start_here`; the call's row and its state after a reopen: `a_state_handed_in_a_second_time_or_at_another_place_is_refused_and_the_calls_one_row_holds_no_word_and_is_deleted_when_the_call_ends`; a held inner act goes with an act that ends refused: `a_say_whose_speech_call_is_held_ends_refused_and_the_held_inner_act_goes_with_it_no_ask_stands_and_the_text_is_in_no_stored_row` | "`voice.sessions` lists no call" after a crash: a call that was live at the close IS listed after it, until it ends or a day passes (its state is with its caller, who goes on): it waits for the core, G75 (an act open for the length of a call ends with its process). "The turns written before are whole": waits for `talk` (NAMES-GAP[talk]). No hold of money exists to be left open (MW-1). A hold of the verb itself keeps its input, and a part that told a stop keeps its held inner act: both wait for the core, VOICE-N3. |
| 6 | NOT PASSED | No row of the pack holds a word or a sound (the call's row: ids, a number, a digest, the moment it started and a flag), and no kept answer of a `voice.*` verb does; with nothing confirmed as played the reply's words are in no stored row (the test of the whole path scans) | The call's turns are the pack `talk`'s. With keeping ON the words heard and the clip are in no kept answer now (`model.transcribe.unkept`, `model.speak.unkept`; the door of sentence 7 proves that the words heard stand in the turn alone); so this pack no longer needs VOICE-N2 (an erase of a turn has no kept answer of ours to reach). With keeping off nothing is heard at all. |
| 7 | PASSED | `a_member_with_no_grant_that_names_voice_session_is_refused_by_the_gate_and_the_body_is_not_called_and_the_owners_call_starts` (the Gate's word `grant.missing_power`) | |
| 8 | NOT PASSED | A refused nested call ends the part with `voice.call_refused`, which carries the inner word and sentence; the call's row has not moved, so the call goes on with the same state; a stop told before the refusal stands (`NotDone`) | MW-1: a paid offer is not served, so Line takes and refuses no hold; G21. |
| 9 | NOT PASSED | No socket, no outside request: `the_declaration_names_three_verbs_one_kind_of_row_that_goes_with_a_person_and_no_job_hook_port_or_outside_request`. A verdict "stop" cuts the reply at its sentence: `with_a_rule_of_egress_policy_in_force_a_verdict_stop_cuts_the_reply_with_voice_cut_by_verdict` (the real pack, a pattern the Owner wrote; the state answered before the stop and the state answered with it hold no byte of the stopped sentence), on the bench the whole answer of every part: `every_sentence_of_a_reply_is_judged_before_any_state_is_answered_and_no_state_answer_or_turn_holds_a_stopped_sentence_or_what_follows_it`, a pattern across a cut of the cadence: `a_pattern_across_a_six_word_cut_or_across_a_comma_is_judged_in_its_whole_sentence_and_is_not_spoken_and_the_clauses_before_that_sentence_are`, and across the cut of a long clause: `a_pattern_that_lies_across_the_cut_of_a_long_clause_stops_the_reply_and_no_piece_of_it_is_spoken` | "With no rule no call of `egress.judge` is made": this body cannot know whether a rule of another pack is in force; it waits for a read verb of `egress-policy`. Today: no call when that pack is not installed, one call a sentence when it is (every sentence of a reply up to the first that is stopped, in the part that makes the reply). |

The four every pack owes: installed and used with no step by hand (every door test: the core's verb and one tick); a
close, a reopen and a tick (sentence 5's test); a second reader who must not see (sentence 7's test: the same place
without the power, and another place with the role's powers; another actor and another place with a call's state:
the test of the state); an erase: the Owner erases the person whose call it is and the call's row goes with them,
`an_erase_of_the_person_whose_call_it_is_takes_the_calls_row_and_no_row_of_the_pack_is_left` (the row is taken by
the core's erase through the declaration's `goes_with`, with no code of this body; the door fails when the
declaration does not say it).

## What stays after an erase, and why

Of this pack: one small row for each call that was started and not ended, `voice.call`: the call's id, the sequence
of the last state handed out and a digest of it. No word, no sound, no name, no address. It is keyed by the person
whose call it is and declared to go with that person (`goes_with` the core's `people.person`), it stays on the
machine the call runs on, and the part that ends the call deletes it. A caller who never hangs up leaves it until
that person's next start at that place, a day or more after its last part, or until the person goes: the Owner's
erase of the person takes it (the door
`an_erase_of_the_person_whose_call_it_is_takes_the_calls_row_and_no_row_of_the_pack_is_left`). The answers of `voice.say` and `voice.session` are not kept; no refusal carries a word
of content. The state of a call is handed to the caller.

Gone with the fifth mend run: the Gate's kept answers of the hub's hearing and speech calls (now
`model.transcribe.unkept` and `model.speak.unkept`, which keep none). The reply is asked through the hub's twin off the record: its words are in a stored
row only as the agent's turn, once the player confirmed them. With keeping off nothing is heard or spoken.

One thing the Gate keeps that the pack cannot stop: the input of a HELD act. No act of this body waits, and a held
inner call ends with an act of this body that ends refused (its ask too; proved through the Gate). But when the
Gate holds `voice.session` or `voice.say` itself before the body runs, the held act's input (sound, text, the
state) stays in the Gate's held rows until the answer; and a part that told a stop ends done, so it asks no hearing,
recall, reply, verdict or speech call after the stop (the fourth mend run): the first waits for VOICE-N3.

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
- **A stranger on a line** who is no contact has no audience form (G8). Since the mend run this no longer makes a
  call private: no call is, and the keep switch is read for every call. What still waits: recall for a reply is asked
  with the audience of the frame, so a stranger nobody named narrows nothing; the caller names the stranger as a
  contact in the frame's audience.
- **Recall on unfinished speech** (`early_recall`, `extraction_answer`, ported and not called): the words heard so far
  arrive with "I speak"; firing recall on them is the next piece. `recall.ask`'s forms are those `recall-ranking`
  publishes (the crate `forms-recall-ranking`).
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
- **A voice's id and the offer that speaks**: mended as far as this pack can (the mend run): before each clause the
  hub is asked which offers would speak, the clause is sent only while the first is of the voice's provider, and a
  sound another provider's offer served is dropped. What it cannot stop: a failover INSIDE the hub's walk sends the
  clause's text and the voice's id to another provider before this pack sees the answer; the hub has no way to
  keep a walk at one provider (a line for its builder). (The old code let a voice made from the owner's clips fall
  back to other speech routes only where the leave to render it reached, FIX 3195; that rule is the binding's, in
  the pack `agent-voices`.)
- **The offer to say more than a listener may hear** (the old `genui/voice_offer.rs`): not started.
- **Live words while the person speaks** (`live_words`), the stream meter of `pcm`, the playout queue and the render
  buffer: ported and not called; they belong to an act that stays open.
- **After a hold**: no act of this body waits any more, so none runs again after one. An inner call that is held
  ends the act refused (`voice.inner_act_held`); under a policy that asks every time the part sent again is held
  again, and such a caller is served only where the Owner's row lets the inner call through (VOICE-N3 names what
  would mend it).
- **Typed choices in a refusal** (the reading's line on a refused speech call): a refusal carries a word and a
  sentence; `NotDone` carries the same two. No list of choices is built.
- **The reader's medium lines not built**, each with why: the agent's instructions and a bounded history before
  recall (no read verb names them; `talk` has no names); the dividers, the announcement and a room's stretch with no
  record (above); recall on unfinished words (below); who speaks and the narrowing of an unknown voice (G8, G119, the
  space of a speaker's vector); WAV asked of a hosted speech wire that answers MP3 by default (the wire's and the
  hub's: a line for the lead); "no rule, no call of `egress.judge`" (a read verb of `egress-policy`).
- **The reader's light lines not built**: the clause cutter scans its pending text again for each part (one call
  today); seven ported modules have no caller yet (`call_wording`, `early_recall`, `extraction_answer`, `live_words`,
  `playout`, `render_buffer`, `reply_marks`: each waits for the piece named beside it here; whether they leave the
  crate until then is the lead's); the ceiling of 65,536 pieces on one `voice.say` stays (a ceiling in code on a loop
  a caller chose, as the core's five rules ask; the refusal names it).
- **A second machine**: a call's row stays on the machine the call runs on (`stays_on_one_machine`); a part handed
  in on another machine finds no row and is refused `voice.call_ended`.

## Old lines each piece stands for

| piece | old files (lines) | new files (lines of code) |
|---|---|---|
| the floor and its states | `voice_cascade/session.rs` (1,104), `cancellation.rs` (94), `backchannel.rs` (130) | `floor.rs` 437, `stop_plan.rs` 104, `listen_words.rs` 150 |
| what was heard, the clauses of a reply | `voice_cascade/heard.rs` (203), `stream.rs` (113), `voice_host/speech.rs` (797); the chunker of the old model crate, `llm/subscribers.rs` 50 to 125 (76) | `heard.rs` 317, `clauses.rs` 69, a part of `body/session.rs` |
| the reply | `voice_host/brain.rs` (1,211) | `reply_marks.rs` 50, a part of `body/session.rs` |
| what a call keeps | `voice_host/record.rs` (980), `call_wording.rs` (202) | `call_wording.rs` 111, a part of `body/session.rs` |
| the check before sound is played | `voice_host/playout_queue.rs` (109), `entry_barrier.rs` (129), `phone.rs` (246) | `playout.rs` 89, the roster of each part in `body/session.rs` |
| recall on unfinished speech | `voice_cascade/retrieval.rs` (278), `preparation.rs` (216), `voice_host/extraction.rs` (223) | `early_recall.rs` 276, `extraction_answer.rs` 113 |
| speech in and out | `voice_host/media_bridge.rs` (968), `voice_cascade/media/` (1,362) | `pcm.rs` 254, `live_words.rs` 132, `render_buffer.rs` 182, `speech_answer.rs` 132, `body/say.rs` 110 |
| a long text as several calls (COPY) | `voice_cascade/speakable.rs` (51) | `speakable.rs` 53 |
| the declaration and the forms | `voice_host/mod.rs` (560), `voice_cascade/protocol.rs` (297) | `lib.rs` 172, `declaration.rs` 110, `forms.rs` 184, `settings.rs` 83 |
| the live act | `voice_host/connection.rs` (878), `wire.rs` (215), `public_loop.rs` (448) | `body/mod.rs` 160, `body/session.rs` 729 |
| the forms of the packs called | none (each was a call inside one process) | `called.rs` 325; model-routing's from its crate `forms-model-call` |

## The names other packs lean on

Changed by the fourth mend run: one refusal word more, `voice.left_for_the_next_part` (beside a stop, in
`NotDone`: the part told a stop and left its hearing or its reply for the part sent next; send the same sound again,
or an ended sound of no bytes for words already heard); a state handed back for a call no part touched for the
ceiling is refused `voice.call_ended`; a refused verdict on a later sentence ends the reply there, cut by verdict.

Changed by the third mend run (no verb, form of a verb or word changed): `voice.sessions` answers the caller's own
calls at the place of the act only; the stored row `CallRow` gains `turns_owed` (a flag, absent when false); the state's form is 4 (the
state is opaque bytes to a caller: hand back what the part before answered).

`phone-line` and `personal-asr` build against `voice.session`: its forms, words and the rule of the state are in
`src/forms.rs` and `src/lib.rs`, and "What a caller meets after the mend run" above says what changed. The door
tests install a STAND-IN for the pack `talk`, named as one (`TalkStandIn`): it keeps one row a turn, keyed by the
turn's `once_for`.
The stand-in of the door tests answers as a speech wire does in the hub's forms (`tests/voice/stand_ins.rs`): a speech
call with ONE audio part, a RIFF/WAVE clip in standard base64; a hearing call and a reply with one text part. The
shapes are read from the hub's forms and from the old `voice_cascade/media/mod.rs`; no provider is reached.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: When voice.transcripts.keep is switched off during a call, turns owed are dropped and never written. Guard: `spine_tests::keeping::keeping_switched_off_during_a_call_drops_the_turns_owed`. Break: in `src/body/session.rs`, `post_owed`, `state.owed.clear();` becomes `let _ = &state.owed;`.
- **read/write beyond grant**: A handed-back call state is taken only from the actor it was handed to, at the place it was handed to. Guard: `spine_tests::state::a_state_handed_back_by_another_actor_is_not_taken`. Break: in `src/body/session.rs`, `state_handed_back`, `if state.actor != self.cx.actor.id || state.place != self.cx.place {` becomes `if false && state.actor != self.cx.actor.id || state.place != self.cx.place {`.
