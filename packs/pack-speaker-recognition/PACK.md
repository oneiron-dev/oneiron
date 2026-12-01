# speaker: telling a speaker by voice

The vault may keep a print of a person's voice, on that person's own yes, so that a speaker can be told in a call or
in a recording. A match is evidence: it names a speaker in a transcript and may narrow what is said; it proves nobody
and opens nothing.

- `speaker.enroll`: a person enrols their own voice (samples of one embedding space); enrolling again replaces the
  print whole with the next generation.
- `speaker.match`: vectors of a session's speakers in; for each segment the subject told by a print, an attendee told
  by elimination, or an unknown speaker; never a score.
- `speaker.roster.put`: keeps how each speaker of a session was told; a later put replaces the session's roster.
- `speaker.forget`: deletes a print and its samples.
- `speaker.expire`: the daily job that deletes prints whose keeping time ran out.
