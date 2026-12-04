# extract: candidates from someone's own words

`extract.candidates` reads rows of source content (a turn of talk, a note) through the caller's view and answers
candidates: subject, predicate, value, confidence, the passage and a quote found exactly once in it. A turn's saved
tags are mapped with no model; a row with no tags is read by the extractor's model (`EXTRACTOR.md`), which is shown
call-local labels only. It stores no candidate and changes no belief. `extract.owed.page` lists what is owed a
reading, best first, with the cheap score of `extract.screen` and the flags of the sieve's rules.
`extract.phrase.read` reads one temporal phrase ("last week") against a reference.
`extract.hint.put` keeps a question a landed claim would answer as a hint, a search aid only; `extract.hint.drop`
deletes hints and is ONE WAY: the dropped words are kept in no row and no answer, so nothing can put them back but a
new `extract.hint.put` with the words in hand. A hint put is undone by its drop.
