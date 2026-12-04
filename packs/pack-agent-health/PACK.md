# agent-health (`health`)

Checks agents from the record they leave and tells people what it found. A finding is advice: nothing here stops,
slows, narrows or refuses another actor's act.

- `health.review` (also a job): runs the eight closed-form signs (loop, failed check repeat, cost spike, long wait,
  silent, duplicate work, unsupported done, misalignment) for one agent over the window `health.review.window`;
  writes or merges one card per agent, sign and task; a card it may not write (a seal it names is not shown to it)
  is left as it stood and counted `left`. A card holds ids, numbers and a state; its reader opens the refs under
  their own Grant.
- `health.cards`, `health.card.get`: read cards at the call's place. `health.card.settle`: one who was told says
  confirmed, dismissed or unresolved; a settled card opens again on new evidence only.
- `health.card.ask`: wakes the agent `health.card.drafter` names, with the card as the cause; changes no card.
- `health.seal.confess`: an agent, when its try ends, writes once what it aimed at, what it met and what it doubts.
- `health.seal.draw` (also a job): a check for every seal that names a doubt and for a random part of the rest, each
  stamped with the rate `health.audit.rate` in force in that act.
- `health.check.complete`: someone other than the doer records the hidden flaws found. `health.findings`: each found
  flaw counts 1 over the rate stamped on its check, also after the rate changed.
- `health.style` (also a job): the style numbers of an agent's own replies in imported histories, one row per agent,
  model and window (turns, median characters, share with bold, share with lists, hedges per 10,000 words); a card
  `StyleDrift` names each number that moved past `health.style.drift_per_mille` between the rows of two models. Only
  histories the agent imported itself count as its own (`health.history_not_proved` otherwise).
  A row written again counts every history that made it: the stored row's histories are read again beside the
  call's, at most 256 histories in all. A row that could only be written by dropping a history the act is not shown
  is left as it stood (`rows_left`); so is the drift card, standing or new (`card_left`), and the call's other rows
  are written. A left card reaches nobody: only the caller's answer names its drifts by their models (`drifts_left`).
  The rows are the word of whoever imported the history about its own replies; once someone else runs the agent's
  source again, that history no longer counts as the agent's.
