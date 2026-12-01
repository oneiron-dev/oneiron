# clipboard

What a person copies on their machine is kept as clips, in a place of that person's own. A host's watcher calls
`clipboard.capture` as the person for each new text copy; a copy marked private by a password manager (the marks in
`clipboard.private_marks`) is refused with `clipboard.private_copy` and writes nothing. `clipboard.list` gives the
clips newest first; `clipboard.find` searches their words. `clipboard.remove` takes one clip, a span of copy times or
all. The job `clipboard.cleanup` removes the oldest clips by the person's switches: by total size, by age, and on low
disk. Two copies of the same text are two clips. A clip shows the time the copying machine said it was copied; the
order of the list is the core's order of the rows, not that clock.
