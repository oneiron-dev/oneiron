# pack-voice: what it needs of the core

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

- VOICE-N1 | a number a body states for its done act's receipt, beside the word (`Answer::counting(n)`), kept as a number and never as text | "the receipt counts the parts" has no carrier today | sentence 1 (today the count is read from the receipts of the nested speech calls, one a part)
- VOICE-N2 | an erase of a turn reaches the Gate's kept answers of the acts that made it (the nested calls whose answers became the turn's words) | words of an erased turn stay in kept answers | sentence 6 (and sentence 1 for the clip); narrowed by the lead: the reply is asked off the record through the hub's own twin, and hearing and speech wait for twins of the hub, not for the core
  - VOICE-N2, the fifth mend run: NO LONGER NEEDED by this pack. Hearing and speech call `model.transcribe.unkept` and `model.speak.unkept`, and the reply `model.generate.unkept`: no kept answer of a call of the hub holds the words or the clip.
- VOICE-N3 | a verb says of its INPUT that the Gate keeps it nowhere for an act it holds or parks (`input_not_kept: true` beside `answer_not_kept`): a held or waiting act of such a verb keeps no copy of its input, and its caller is told to send it again at the yes | a held act's kept input holds sound and words | sentences 2, 5 and 6 (the hold of `voice.session` and `voice.say` before the body runs; the body's own waits are gone: an inner hold ends the act refused with `voice.inner_act_held`)
  - VOICE-N3, added by the second mend run | a body that ends DONE says of a held inner act it was told of (`InnerCall::Held(h)`) that nobody waits for it (`Answer::dropping(h)`, or the Gate's own rule for an act that ends done and does not wait): the Gate then ends that held act and its ask as it does for an outer act that ends refused, and its input is kept nowhere | a stop must be answered; its held inner act then stands | sentences 2, 5 and 6. What holds today, by the door `a_say_whose_speech_call_is_held_ends_refused_and_the_held_inner_act_goes_with_it_no_ask_stands_and_the_text_is_in_no_stored_row`: an outer act that ends REFUSED takes its held inner act and its ask with it, and the input is in no stored row. A part of a call that told a stop (a join, a cut, the end) is answered, so it ends done; since the fourth mend run it asks no hearing, recall, reply, verdict or speech call after the stop and leaves that work to the part sent next (`a_part_that_told_a_stop_asks_no_nested_call_that_can_be_held_after_it_and_a_hold_in_the_part_sent_next_ends_that_part_refused`): with this need the part could go on after the stop in one act
- VOICE-N4 | `KindDecl::read_by(ReaderRule::SubjectAndOwner)` is taken at the install for a plain table whose key starts with the stored id of the person the Gate proves (the need the core's pages name BUDGET-N1) | a call's row is narrowed to its person by the view | none of the gate; the third reading's line on `voice.sessions` (today the body reads the rows by the proved actor's key alone, and the kind declares no rule, so no read of another pack is given them)

Known by their ids in the pack's brief, not filed again; each with the sentence it blocks:

- G75 (a verb's input in parts, open for the length of a call) | sentences 2, 3, 4; `voice.sessions` lists no call
- G42 (an answer in parts that is not kept, with a cut that reaches the far side) | sentences 2, 3
- G25 (a socket held by the broker for live speech) | sentences 2, 3
- G119 (who is present now in a place) | sentence 4
- G8 (a listener who is no contact has no audience form) | the narrowing on a voice that matches nobody
- G21 (what a cut reply cost) | sentence 8
- MW-1 (a paid request carried inside its act; the hub's need) | sentence 8
