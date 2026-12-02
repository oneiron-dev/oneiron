# voice

The live spoken exchange. A person speaks with an agent: the sound becomes text, the text model answers, the answer
becomes sound, and the person may cut in at any moment. This pack decides who holds the floor and what a cut does.
It keeps no sound and no row of its own: the turns of a call are written through the pack `talk`, hearing and
speaking are calls of the pack `model`, and who may hear is the audience the Gate judges for each part.

- `voice.say`: a text as sound, in parts, with no call. Nothing is written and the answer is not kept.
- `voice.session`: one part of a call in (the start, sound, "I speak", what was played, who can hear, "I hang up"),
  the parts that follow from it out (the words heard, sound, "stop playing"), with the call's state for the next
  part. The caller keeps the state and the sound between two parts; this pack keeps nothing.
- `voice.sessions`: which calls are live, and where.

A cut: speech held for `voice.cut.hold` with a word that is not a listener's sound takes the floor, and speech held
for `voice.cut.sustained` takes it with no clear word. A listener's sound (`voice.listen.words`) starts no reply.
After a cut the agent's turn holds what was played, not what was written.
