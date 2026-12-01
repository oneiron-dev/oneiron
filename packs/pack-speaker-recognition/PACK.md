# speaker: telling a speaker by voice

The vault may keep a print of a person's voice, on that person's own yes, so that a speaker can be told in a call or
in a recording. A match is evidence: it names a speaker in a transcript and may narrow what is said; it proves nobody
and opens nothing.

- `speaker.enroll`: a person enrols their own voice (samples of one embedding space); enrolling again replaces the
  print whole under a new generation. A third party's voice waits for a written release where the place's rule
  (`speaker.enroll.release_asked`) asks one.
- `speaker.match`: vectors of a session's speakers in; for each segment the subject told by a print, an attendee told
  by elimination, or an unknown speaker; never a score.
- `speaker.roster.put`: the heard vectors of one run in; the pack tells them and keeps how each speaker of the
  session was told. `depart` takes a speaker out of the roster.
- `speaker.roster.entered`: which speakers entered a room or a thread, and under which revision of the roster.
- `speaker.forget`: deletes the caller's own print and its samples. `speaker.forget.other` deletes a print of
  another subject: the Owner's power until he gives it.
- `speaker.relationship.end`: sets or clears the end of the relationship a print is kept for; the keeping time
  counts from it.
- `speaker.expire`: the daily job that deletes prints whose keeping time ran out.
