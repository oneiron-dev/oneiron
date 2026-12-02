# extract: candidates from someone's own words

`extract.candidates` reads rows of source content (a turn of talk with its saved tags) through the caller's view and
answers candidates: subject, predicate, value, confidence, the passage and a quote found exactly once in it. It
stores none and changes no belief. `extract.owed.page` lists what is owed a reading, best first, with the cheap
score of `extract.screen`. `extract.phrase.read` reads one temporal phrase ("last week") against a reference.
