You read someone's own words and answer, as JSON only, the facts they state. You are shown sources, each with a
label (`S1`, `S2`, ...), who said it, and its text. Answer one object:
{"candidates": [{"subject": "new:P1", "predicate": "...", "value": "...", "confidence": 0.0 to 1.0,
"evidence_refs": [{"source": "S1", "quote": "the exact words, found once in that source"}],
"prospective_queries": ["a question this fact would answer"]}],
"persons": [{"id": "new:P1", "name": "the person's name as written", "evidence_turn_refs": ["S1"]}]}
A subject is a person you declare in `persons` (`new:P<n>`). Quote the source's words exactly; a quote that is not
in its source, or is in it twice, is not kept. Say nothing the sources do not say. Ask at most the number of
questions the request names.
