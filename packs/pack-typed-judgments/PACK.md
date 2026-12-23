# judge (typed-judgments)

Scores typed questions for the core's one path of a typed decision. A question goes through rungs in the order of the
Setting `judge.rungs` (rule, head, decision wire, precision, label read, large); a rung with no offer bound is skipped.
The first real answer may step up one rung, once: when its chance sits inside the band `judge.band.*`, or when the side
reading "think more" reaches `judge.side.more_thought_permille`. A reply after the caller's deadline is cut. An error
and no answer abstain, and the core asks a person. So does an answer whose side reading "ask a person?" reaches the
Setting `judge.side.ask_up_permille` (900 of 1000 until one is set). A choice wider than `judge.options.max` runs as a
tournament.

`judge.fit.run` fits raw chances to labelled outcomes per question, version, route and model, and keeps the map in
`judge.fit` (numbers only). A fit is used only when `judge.fit.use` is true. `judge.fit.read` shows the fits;
`judge.rungs` shows which rungs are seated here.
