# Needs of the core (`id | the signature or behaviour needed | why, in ten words | the sentence it blocks`)

Known by their ids in the pack's brief, not filed again: G103 and MW-1 (a paid request answered after the hold), G5
(a login that is a signed token), G17, G53. The lines below are new.

RP-1 | `OutsideOutcome::Failed` (or the outcome entry) carries the far side's status and its error's reason for a 4xx | a 403 quota must be told apart from other refusals | 7 (money: the quota's word `rented.gce.quota` at `on_outcome`; today the core's word is told on)
RP-2 | `ActContext` names the vault (an id a pack may fingerprint into a label at its provider) | one vault's boxes carry one tag across its worlds | 4 (the unknown box under the vault's tag; today the tag is made from the place's world)
