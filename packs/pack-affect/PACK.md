# affect

Turns the tagger's mood readings into kept, revisable facts about a person: a rating of a claim (the mean reading of
its evidence turns, with their count) and which way of coping helped. It decides no behaviour: it sets no agent's
mode and changes no confidence, access or Grant.

- `affect.read`: the live ratings of the claims you name, each with its age. Writes nothing.
- `affect.annotate` / `affect.annotate.remove`: a reading by hand on a turn or a message (valence -1 to +1, arousal
  and dominance 0 to 1), written as you. You hold one reading per turn: a second one replaces your first, and taking
  it away brings no earlier one back.
- WHOSE READING A TURN HAS: your own reading by hand when you gave one; else the newest reading by hand of anyone,
  as far as you are shown it; else the tagger's. So another person's reading never moves an outcome you record from
  your own.
- `affect.coping.record`, `.update`, `.withdraw`, `.lookup`: which way of coping helped, by the two turns around it
  (two different turns, the baseline read no later than the later one). An update names the claim's own baseline
  turn again. The lookup offers only approved, believed outcomes whose baseline turn still carries a reading.
- A coping claim's text, as a person reads it at an approval: `way=CogChg valence=0.75 arousal=-0.5 dominance=0.25
  confidence=700 helped=true seen=1 baseline=<the baseline turn's key in hex>`: the change of the mood (the later
  reading minus the baseline's, a running mean over `seen` outcomes) and the confidence in thousandths.
- `affect.processed.mark`: mark a claim as worked through.
- `affect.rate.pay`: rate one claim you are shown now, from the readings of its evidence turns (its sources): the
  receipt ends in `affect.rated`, or in `affect.no_evidence` when no turn carries a reading. A claim with a source
  you are not shown is not rated (`SourcesNotShown`). A claim that is no longer believed loses its ratings and the
  receipt ends in `affect.cleared`.
