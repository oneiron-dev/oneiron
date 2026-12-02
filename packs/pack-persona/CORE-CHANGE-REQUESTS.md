# What this pack needs from the core

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

## Open

P1-CLAIM | THREE rows go with the erase of the person they are about: the Claim, the Entity it is about (`persona.subject`, keyed by Memory from the person's id and the place), and the card's Record (`persona.snapshot`, keyed by Memory; it holds the subject's id, the identity line and the values). `goes_with` reaches a row keyed under the person's stored id or one that names the person's row as a source; Memory keys all three itself, and naming the person's row as a source refuses a member's own write (`memory.source_not_shown`: a member is not shown a person's row) | an erase of the person must reach their preferences and cards | 8 (its second part)
CARD-1 | a body is told the label People holds for a person the act is for, under the act's own view (`MemoryCalls` or `ActContext`). Its other half, whether the person is a live Owner, is answered by landing 31 (`CoreCalls::owners`) and built on | the card's identity line reads the label | 5 (a changed name makes the export stale)
BAND-UNSTAMPED | a claim's band tells "no band was stamped" from "stamped SENSITIVE" (both read 2 today, `core-rows` scope.rs) | an unclear band must never enter a card | 9 (a) in part
CONTACT-SCOPE | a declared read that answers a contact's Scope to a body (Memory's contact row, or a verb of the pack that holds contacts) | a card for a contact holds what its Scope admits | the card for a contact (refused `persona.contact_card_not_built` until then)
SEALED-OPEN | the Owner's read of a Record sealed by its lineage (a source erased) through a pack's own read verb: `persona.snapshot.get` run for the Owner is not shown it | the Owner opens a sealed card (ruling e) | 8 (first part, the Owner's side)
G116 | (known by its id in the pack's brief) an act names the person it is about and waits for that person's own yes | a Member's export of another Member's card must wait | 6

## Answered by the core since the first build (kept for the record)

C1 | a body decodes a claim it is shown (`ClaimBody`, `claim_key`, `claim_of_key`, `read_rows` by kind) | built on: every read of the pack
A1 | `MemoryCalls::accept_claim` | built on: `persona.standing.accept`, `persona.expression.accept`
R1 | `MemoryCalls::withdraw_claim` by the claim's key | built on: `persona.expression.retract`
W1 | `MemoryCalls::writer()`, the act's proved writer with its class | built on: every write of the pack
P1 | a kind's `goes_with`: answered for a row a pack keys itself; a Claim is not such a row (see P1-CLAIM)
