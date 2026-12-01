# Needs of the core (pack saved-query)

id | the signature or behaviour you need | why, in ten words | which sentence it blocks
---|---|---|---
SQ-N1 | `MemoryCalls::claims_about(view, subject: EntityId) -> (Vec<ClaimSeen { predicate: Name, value: String, holds: Window, believed: bool }>, withheld: bool)`, or Memory's claim body in `core_rows::memory` | a claim's body lives in core-memory; a pack cannot read it | the claim term of every sentence (1, 3, 4, 6, 7, 8 pass on the entity's own facts only)
SQ-N2 | the same for edges: `MemoryCalls::edges_from(view, from: EntityId) -> (Vec<(Name, EntityId)>, withheld_kinds)` | an edge's body lives in core-memory; `edge_exists`, `task_owner` undecided | none of the gate's; the grammar's two edge terms
SQ-N3 | a read of an entity's vector and of an example's, in one space, through the view | likeness to an example cannot be scored by a pack | none of the gate's; the matcher "by likeness"
SQ-N5 | a view that says a row was withheld from the reader (a count or a flag per table and prefix) | a hidden row looks absent; a negation would pass | 6 (SQ-I4: fail closed on a hidden dependency)
SQ-N6 | WITHDRAWN for this pack. A verdict is keyed by the query, the entity and the evidence (the brief, section 2), so changed evidence is a new row and no derived row is written again in place; on the core as merged, sentence 3's door passes with the person's evidence changed twice | - | none
