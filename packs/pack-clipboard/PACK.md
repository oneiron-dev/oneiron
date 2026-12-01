# clipboard

What a person copies on their machine is kept as clips, in a place of that person's own. A clip is sealed from
everyone else: the Owner opens it, and no Grant, seat or room reads it. A host's watcher calls `clipboard.capture` as
the person for each new text copy; a copy marked private by a password manager (the marks in
`clipboard.private_marks`) is refused with `clipboard.private_copy` and writes nothing. `clipboard.list` gives the
clips newest first; `clipboard.find` searches their words. `clipboard.remove` takes one clip, a span of copy times or
all, and answers the clips it removed and the clips whose delete waits on the Owner's word. The job
`clipboard.cleanup` removes the oldest clips by the person's switches, by total size and by age, each through the
core's delete; its low-disk switch does nothing until the core hands a job the machine's free room. Two copies of the
same text are two clips. A clip shows the time the copying machine said it was copied; the list is ordered by the
recording clock of the machine each capture was applied on, not by that time.
