# Needs of the core (`id | the signature or behaviour needed | why, in ten words | the sentence it blocks`)

Known by their ids in the pack's brief, not filed again: G103 and MW-1 (a paid request answered after the hold), G5
(a login that is a signed token), G17, G53. The lines below are new.

RP-1 | `OutsideOutcome::Failed` (or the outcome entry) carries whether the request left (`before_send`) and, when it left, the far side's status and its error's reason | a 409 alreadyExists is a doubt, a 403 quota is proof | 3 and 7 (the word on a create: today every 4xx after the request left is `gate.send_failed` with no status, so this pack tells each a doubt and none as GCE's refusal; a quota answered at once leaves no operation to read)
RP-2 | `ActContext` names the vault (an id a pack may fingerprint into a label at its provider) | one vault's boxes carry one tag across its worlds | 4 (the unknown box under the vault's tag; since the mend run the tag is the fingerprint of the account's row: its world and id)

G103/MW-1, known: also blocks Up's `Loss::MoneyLeaving` with `MoneyOut { Quote::Input, PayerLine::Input }`: a filler's
frame carries no amount, and the core refuses such an entry at its frame (`pack.input_frame`).
