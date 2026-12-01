# speaker: telling a speaker by voice

The vault may keep a print of a person's voice, on that person's own yes, so that a speaker can be told in a call or
in a recording. A match is evidence: it names a speaker in a transcript and may narrow what is said; it proves nobody
and opens nothing.

Recognition works on the machine where a voice was enrolled: a print stays on that machine, so that a print a person
forgot never comes back from another one. The key `speaker.print.machines` and a delete that travels will widen it
later.

- `speaker.enroll`: a person enrols their own voice (samples of one embedding space); enrolling again replaces the
  print whole under a new generation. Where the Owner set the place's rule (`speaker.enroll.release_asked`), a
  third party's voice waits for a written release; the release is the caller's statement of a document.
- `speaker.match`: vectors of a session's speakers in; for each segment the subject told by a print, an attendee told
  by elimination, or an unknown speaker; never a score.
- `speaker.roster.put`: the heard vectors of one run in; the pack tells them and keeps how each speaker of the
  session was told. `depart` takes a speaker out of the roster.
- `speaker.roster.entered`: which speakers entered a room or a thread, and under which revision of the roster.
- Erasing a person takes that person's print and its samples.
- `speaker.forget`: deletes the caller's own print and its samples. `speaker.forget.other` deletes a print of
  another subject: the Owner's power until he gives it.
- `speaker.relationship.end`: sets or clears the end of the relationship a print is kept for; the keeping time
  counts from it.
- `speaker.expire`: the daily job that deletes prints whose keeping time ran out, at every place, on each machine.
