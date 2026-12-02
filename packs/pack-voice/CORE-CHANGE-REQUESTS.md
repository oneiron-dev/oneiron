# pack-voice: what it needs of the core

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

- VOICE-N1 | a number a body states for its done act's receipt, beside the word (`Answer::counting(n)`), kept as a number and never as text | "the receipt counts the parts" has no carrier today | sentence 1 (today the count is read from the receipts of the nested speech calls, one a part)
- VOICE-N2 | an erase of a turn reaches the Gate's kept answers of the acts that made it (the nested calls whose answers became the turn's words) | words of an erased turn stay in kept answers | sentence 6 (and sentence 1 for the clip); narrowed by the lead: the reply is asked off the record through the hub's own twin, and hearing and speech wait for twins of the hub, not for the core
- VOICE-N3 | a verb says of its INPUT that the Gate keeps it nowhere for an act it holds or parks (`input_not_kept: true` beside `answer_not_kept`): a held or waiting act of such a verb keeps no copy of its input, and its caller is told to send it again at the yes | a held act's kept input holds sound and words | sentences 2, 5 and 6 (the hold of `voice.session` and `voice.say` before the body runs; the body's own waits are gone: an inner hold ends the act refused with `voice.inner_act_held`)
  - VOICE-N3, added by the second mend run | a body that ends DONE says of a held inner act it was told of (`InnerCall::Held(h)`) that nobody waits for it (`Answer::dropping(h)`, or the Gate's own rule for an act that ends done and does not wait): the Gate then ends that held act and its ask as it does for an outer act that ends refused, and its input is kept nowhere | a stop must be answered; its held inner act then stands | sentences 2, 5 and 6. What holds today, by the door `a_say_whose_speech_call_is_held_ends_refused_and_the_held_inner_act_goes_with_it_no_ask_stands_and_the_text_is_in_no_stored_row`: an outer act that ends REFUSED takes its held inner act and its ask with it, and the input is in no stored row. What does not: a part of a call that told a stop (a join, a cut, the end) is answered, so it ends done with `NotDone`; when the work after the stop met a held hearing, recall, reply, verdict or speech call, that inner act stands with its input (the person's sound, the transcript or the reply's text) at an ask it is resumed for nobody (`today_a_part_that_told_a_stop_and_then_met_a_held_speech_call_ends_done_with_not_done_and_drops_no_held_inner_act`)

Known by their ids in the pack's brief, not filed again; each with the sentence it blocks:

- G75 (a verb's input in parts, open for the length of a call) | sentences 2, 3, 4; `voice.sessions` lists no call
- G42 (an answer in parts that is not kept, with a cut that reaches the far side) | sentences 2, 3
- G25 (a socket held by the broker for live speech) | sentences 2, 3
- G119 (who is present now in a place) | sentence 4
- G8 (a listener who is no contact has no audience form) | the narrowing on a voice that matches nobody
- G21 (what a cut reply cost) | sentence 8
- MW-1 (a paid request carried inside its act; the hub's need) | sentence 8
