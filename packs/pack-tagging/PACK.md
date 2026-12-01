# tag: what a tagger observed in a turn

After a turn of talk lands, a small tagger model reads it. This pack keeps what the model saw as the ONE current
observation of that turn: spans with labels, links between mentions inside the turn, mood, candidate relations,
and the identity of what made it (the hash of the input read, the model, the label map).

- `tag.read`: the observations of the turns you name. One whose input changed since is answered as stale.
- `tag.status`: which turns are armed for a reading on this machine.
- `tag.turn`: tag this turn now. `tag.forget`: drop a turn's observation and disarm it; the pack's own job then leaves the turn alone until it is written again or `tag.turn` is called for it.

An observation is no claim, no entity and no edge: it says what a model saw, not what is true.
