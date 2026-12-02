# speaker: telling a speaker by voice

The vault may keep a print of a person's voice, on that person's own yes, so that a speaker can be told in a call or
in a recording. A match is evidence: it names a speaker in a transcript and may narrow what is said; it proves nobody
and opens nothing.

A print travels with its vault. Today, on a vault with two machines, a print that was forgotten or that expired on
one machine comes back from the other at the next exchange: do not tell a person their print is gone from every
machine until a delete travels.

- `speaker.enroll`: a person enrols their own voice (samples of one embedding space); enrolling again replaces the
  print whole under a new generation. A third party's voice with no written release: with no rule row of the place
  (`speaker.enroll.release_asked`) the print is stored and owes a release; a rule row that asks makes the enrolment
  wait; a rule row that says none is asked owes nothing. The release is the caller's statement of a document.
- `speaker.release.owed`: the Owner's read of the subjects whose print still owes a written release.
- `speaker.match`: vectors of a session's speakers in; for each segment the subject told by a print, an attendee told
  by elimination, or an unknown speaker; never a score.
- `speaker.roster.put`: the heard vectors of one run in; the pack tells them and keeps how each speaker of the
  session was told. `depart` takes a speaker out of the roster.
- `speaker.roster.entered`: which speakers entered a room or a thread, and under which revision of the roster.
- Erasing a person or a contact takes the print enrolled for them and its samples.
- `speaker.forget`: deletes the caller's own print and its samples. `speaker.forget.other` deletes a print of
  another subject: the Owner's power until he gives it.
- `speaker.relationship.end`: sets or clears the end of the relationship a print is kept for; the keeping time
  counts from it.
- `speaker.expire`: the daily job that deletes prints whose keeping time ran out, at every place.
