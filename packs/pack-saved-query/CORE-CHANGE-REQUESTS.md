# Needs of the core (pack saved-query)

id | the signature or behaviour you need | why, in ten words | which sentence it blocks
---|---|---|---
SQ-N1 | ANSWERED by the core (`ClaimBody`, `claim_key`, `claim_of_key` in the contract): the claim term is built on it and sentences 1, 3 and 8 are proved for a claim | - | none
SQ-N2 | ANSWERED in part by the core (`EdgeBody`, `edge_key`, `TABLE_EDGE`): the edge_exists and task_owner terms read the edges the view gives. Still needed: a way to PUT an edge through the Gate (no call of the contract and no verb of the core puts one), so no door can show a term that an edge witnesses | an edge cannot be made in a real vault | none of the gate's; the two edge terms are proved only for "no edge"
SQ-N3 | a read of an entity's vector and of an example's, in one space, through the view | likeness to an example cannot be scored by a pack | none of the gate's; the matcher "by likeness"
SQ-N5 | a view that says a row was withheld from the reader (a count or a flag per table and prefix) | a hidden row looks absent; a negation would pass | 6 (SQ-I4: fail closed on a hidden dependency)
SQ-N6 | WITHDRAWN for this pack. A verdict is keyed by the query, the entity and the evidence (the brief, section 2), so changed evidence is a new row and no derived row is written again in place; on the core as merged, sentence 3's door passes with the person's evidence changed twice | - | none
