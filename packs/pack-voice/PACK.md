# voice

The live spoken exchange. A person speaks with an agent: the sound becomes text, the text model answers, the answer
becomes sound, and the person may cut in at any moment. This pack decides who holds the floor and what a cut does.
It keeps no sound and no word: the turns of a call are written through the pack `talk`, hearing and speaking are
calls of the pack `model`, and who may hear is the audience the Gate judges for each part. Its one row for each
live call holds ids, a number and a digest, and is deleted when the call ends.

- `voice.say`: a text as sound, in parts, with no call. Nothing is written and the answer is not kept.
- `voice.session`: one part of a call in (the start, sound, "I speak", what was played, who can hear, "I hang up",
  "the next clause"), the parts that follow from it out (the words heard, one clause of sound, "stop playing", "not
  done"), with the call's state for the next
  part. The caller keeps the state and the sound between two parts, and hands the state back once: a state that
  is not the one last handed out to that caller at that place is refused (`voice.state_unreadable`).
- `voice.sessions`: which calls OF THE CALLER are live, and where: their own calls a part was done of within the
  last day. Nobody lists another person's call. A call whose caller went without an end is listed no longer after
  that, and that person's next start clears its row.

A cut: speech held for `voice.cut.hold` with a word that is not a listener's sound takes the floor, and speech held
for `voice.cut.sustained` takes it with no clear word. A listener's sound (`voice.listen.words`) starts no reply.
After a cut the agent's turn holds what was played, not what was written: what the player confirmed by its count,
and nothing where it confirmed none.

A reply's sound is handed out one clause a part, and only while the roster of the part is the roster the reply was
made for: someone who joins or leaves cuts the reply first. No call is taken for the caller's own: nothing proves
that nobody else hears. `voice.transcripts.keep` is read for every call; off, nothing of the call may be kept, and
until the pack `model` can hear and speak without keeping an answer such a call is refused, and so is `voice.say`
(`voice.keeping_off_not_served`). A reply is checked by the Owner's rules (`egress-policy`) a SENTENCE at a time,
whole, before anything of it is spoken: a verdict "stop" cuts the reply at that sentence, after the ones before it. A voice that was asked for speaks only through an offer of its own provider; where
that cannot be, nothing is said in another voice (`voice.voice_not_bound`).

No act of this pack waits for a yes. Where a call it makes inside is held for a person's answer, the act ends
refused with `voice.inner_act_held`, nothing of it is kept (the held call and its ask end with it), and the caller
sends it again once the ask is answered.
One thing the pack cannot do: when the Gate holds `voice.session` or `voice.say` ITSELF for a yes before the body
runs (a member's call under an asking policy), the Gate keeps the held act's input, which is the person's sound
and the call's state, until the answer. Until the core can hold an act without keeping its input (the pack's need
VOICE-N3), let no asking policy stand over these two verbs for a caller whose sound must be kept nowhere.
