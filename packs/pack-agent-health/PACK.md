# agent-health (`health`)

Checks agents from the record they leave and tells people what it found. A finding is advice: nothing here stops,
slows, narrows or refuses another actor's act.

- `health.review` (also a job): runs the eight closed-form signs (loop, failed check repeat, cost spike, long wait,
  silent, duplicate work, unsupported done, misalignment) for one agent over the window `health.review.window`;
  writes or merges one card per agent, sign and task; a card the core does not let it write (a seal it names, or
  the card, is not shown to it, or an erase closed the card's key) is left as it stood and its reference answered in
  `left`. A left card of tone concern is still asked of the Owners, with a text that says the card could not be
  written; nothing records it, so the review asks again each time it leaves it. A card holds ids, numbers and a state; its reader opens the refs under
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
  call's, at most 256 histories in all: a row whose re-read would pass that, or that could only be written by dropping
  a history the act is not shown, is left as it stood (`rows_left`); a call whose own histories pass 256 is refused.
  The drift card the core does not let the act write (not shown, deleted, or its key closed by an erase) is left too,
  standing or new (`card_left`), whoever calls, and the call's other rows are written. The answer then lists the
  left drifts that touch this call's rows by the ids of their two rows (`drifts_left`, at most 64) and counts the
  rest (`drifts_left_unlisted`): ids and counts only, never a model's name, since the Gate keeps a write's answer.
  The rows are the word of whoever imported the history about its own replies; once someone else runs the agent's
  source again, that history no longer counts as the agent's.
