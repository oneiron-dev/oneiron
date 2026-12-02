# What this pack needs from the core

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

## Open

P1-CLAIM | a Claim (and the Entity it is about) that goes with the erase of the person it is about: `goes_with` reaches a row keyed under the person's stored id or a row that names the person's row as a source; a claim's key is Memory's (its entity, its id) and the person's row is not shown to a member, so naming it as a source refuses the member's own write (`memory.source_not_shown`) | an erase of the person must reach their preferences | 8 (its second part)
CARD-1 | a body is told two facts of a person the act is for: whether they are a live Owner, and the label People holds for them (`MemoryCalls` or `ActContext`), under the act's own view | the card's clamp and its identity line read both | 9 (its first part, the restricted band for a live Owner); 5 (a changed name makes the export stale)
G116 | (known by its id in the pack's brief) an act names the person it is about and waits for that person's own yes | a Member's export of another Member's card must wait | 6

## Answered by the core since the first build (kept for the record)

C1 | a body decodes a claim it is shown (`ClaimBody`, `claim_key`, `claim_of_key`, `read_rows` by kind) | built on: every read of the pack
A1 | `MemoryCalls::accept_claim` | built on: `persona.standing.accept`, `persona.expression.accept`
R1 | `MemoryCalls::withdraw_claim` by the claim's key | built on: `persona.expression.retract`
W1 | `MemoryCalls::writer()`, the act's proved writer with its class | built on: every write of the pack
P1 | a kind's `goes_with`: answered for a row a pack keys itself; a Claim is not such a row (see P1-CLAIM)
