# experiment

The experiment loop is the one improver: it tries a candidate of a target (a skill, a model seat, a claim's value)
against the measures of a goal and writes a verdict for one candidate hash, one incumbent hash and one revision of
the goal. It admits nothing: the pack that owns the thing reads the verdict (`experiment.verdict.get`) and admits.

- Open a campaign for a thing with `experiment.open`: it names the pack that makes and runs the candidates (the
  filler of the port `experiment.target`), the goal's record with its revision and axes, and the incumbent's hash.
- Make a candidate with `experiment.fork` (one parent) or `experiment.weave` (two). A candidate that lost, was
  pruned or was invalid is kept and can be a parent.
- Cut cases with `experiment.cases.author` for a thing you are shown. Development cases are shown; a sealed cohort's
  cases are shown to nobody. A source keeps one family and a family is cut once, whole. What a cut's audit found
  across the seal is read with `experiment.cases.audit`, by an assessor: not by the cut's author nor by a writer.
- `experiment.measure` runs a candidate and the incumbent on development cases; `experiment.ready` marks it ready.
- `experiment.expose` records the serving of a sealed cohort before any case is opened; `experiment.confirm` then
  scores and writes the verdict: better, not better, trade-off or unknown. A tie on every axis is not better. A
  case passes by the output a run kept, never by what its filler says of it. A served cohort stays sealed until its
  verdict is written. Nothing is measured, confirmed or picked once the goal's record moved: open a new campaign.
- The writer of a candidate neither exposes nor confirms it.
- A verdict "trade-off" (a gain on one axis against a loss on another, no floor lost) goes to `experiment.tradeoff`:
  a preference the goal already holds answers it; else the vault's Owners are asked once. The answer of one asked
  IS the pick: `experiment.tradeoff` said again (or `experiment.pick.record` naming the same choice) records it
  from the ask's settlement, and it becomes a preference of the goal. No caller names a pick of their own, and no
  pick changes a goal.
- A weave waits for a held-out win in its campaign and takes two distinct, measured parents.
- A target's run is a call the loop makes under a measure or a confirm, so the loop's own Grant stands on its way.
  It asks for two verbs of the pack `model` that such a run may need: the read `model.offers` and the free attempt
  whose answer is not kept, `model.attempt.free.unkept`, so a campaign over a model seat can run its probes. That
  attempt SENDS the run's request (the case) to the model's filler, outside the vault when the filler is a
  provider's. It asks for no paid attempt, no kept answer and no walk (`model.generate` and its kin): a run that
  needs one is refused. Of the pack `train` it asks for two reads, `train.list` and `train.read`, by which a run over a
  trained version finds what its test measured. Of the pack `codemode` it asks for the read `codemode.view`, by which a
  run over a search plan (the pack `recall`) runs the programs in it. Any other read a run makes the Owner gives to the
  loop, and to the filler (`grant.give`); without it the run is refused.
- An output sealed from others is scored in the act of a person who may open it, its writer or the Owner. The pack's
  own job is given none: confirm such a candidate by hand.
