# affect

Turns the tagger's mood readings into kept, revisable facts about a person: a rating of a claim (the mean reading of
its evidence turns, with their count), which way of coping helped, and one composite state per person and window.
It decides no behaviour: it sets no agent's mode and changes no confidence, access or Grant.

- `affect.read`: the live ratings of the claims you name, each with its age. Writes nothing.
- `affect.annotate` / `affect.annotate.remove`: a reading by hand on a turn or a message (valence -1 to +1, arousal
  and dominance 0 to 1), written as you.
- `affect.coping.record`, `.update`, `.withdraw`, `.lookup`: which way of coping helped, by the two turns around it.
- `affect.state.get`: a person's state, only for whoever may read every row it was made from.
- `affect.processed.mark`: mark a claim as worked through.
