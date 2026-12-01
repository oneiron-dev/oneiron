# clipboard

What a person copies on their machine is kept as clips, in a place of that person's own. A clip is sealed from
everyone else: the Owner opens it, and no Grant, seat or room reads it. A host's watcher calls `clipboard.capture` as
the person for each new text copy; a copy marked private by a password manager (the marks in
`clipboard.private_marks`) is refused with `clipboard.private_copy` and writes nothing. `clipboard.list` gives the
clips newest first; `clipboard.find` searches their words. `clipboard.remove` takes one clip, a span of copy times or
all, and answers the clips it removed, the clips whose delete waits on the Owner's word and the clips whose delete
was refused. `clipboard.cleanup` removes the oldest clips by the person's switches, by total size and by age, each
through the core's delete; its low-disk switch does nothing until the core hands a job the machine's free room.
WHAT HOLDS TODAY, until the core seals a row to its person (need CLIP-N4): the job is given no sealed clip, so at its
own firing it cleans nothing, and the switches act only when the Owner calls `clipboard.cleanup`; and a member who is
not the Owner can capture, but lists, finds and removes none of her own clips: the Owner alone reads and removes
them. Do not tell a member that her clips are listed or cleaned for her. Two copies of the
same text are two clips. A clip shows the time the copying machine said it was copied; the list is ordered by the
recording clock of the machine each capture was applied on, not by that time.
