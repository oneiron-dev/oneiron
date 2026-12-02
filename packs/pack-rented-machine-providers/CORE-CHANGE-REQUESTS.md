# Needs of the core (`id | the signature or behaviour needed | why, in ten words | the sentence it blocks`)

Known by their ids in the pack's brief, not filed again: G103 and MW-1 (a paid request answered after the hold), G5
(a login that is a signed token), G17, G53. The lines below are new.

RP-1 | `OutsideOutcome::Failed` (or the outcome entry) carries the far side's status and its error's reason for a 4xx | a 403 quota must be told apart from other refusals | 7 (money: a quota answered at once leaves no operation to read; an operation's QUOTA_EXCEEDED is read since the mend run)
RP-2 | `ActContext` names the vault (an id a pack may fingerprint into a label at its provider) | one vault's boxes carry one tag across its worlds | 4 (the unknown box under the vault's tag; since the mend run the tag is the fingerprint of the account's row: its world and id)

G103/MW-1, known: also blocks Up's `Loss::MoneyLeaving` with `MoneyOut { Quote::Input, PayerLine::Input }`: a filler's
frame carries no amount, and the core refuses such an entry at its frame (`pack.input_frame`).
