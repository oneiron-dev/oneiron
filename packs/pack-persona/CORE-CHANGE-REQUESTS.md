# What this pack needs from the core

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

W1 | `ActContext::writer: Writer` (the proved writer class from People, as the core's own Memory verbs make it), and the commit check of a Memory row's writer comparing the class as well as the id | a body cannot tell an agent from a person | 1, 2, 3
C1 | a pack reads a claim: `ClaimBody`, `ApprovalState`, `BeliefState`, `claim_key`, `entity_key` in `core_pack_api::rows::memory`, or `MemoryCalls::read_claims(view, kind, subject) -> Vec<(RowKey, ClaimBody)>` through the view | no body can read a claim's value, source or state | 1 to 9
A1 | `MemoryCalls::accept_claim(view, kind, cx, subject: EntityId, id: ClaimId) -> Result<Batch, Refusal>`, judged under a power a person holds | nothing accepts a claim held for approval today | 2, 3
R1 | `MemoryCalls::withdraw_claim(view, cx, key: &RowKey) -> Result<Batch, Refusal>` for a claim of the body's own kind | a body cannot retract its own claim by its key | 1
P1 | a kind whose rows stand for a person (`persona.subject`, and the claims about it) is erased with that person: a declaration line such as `KindDecl::erased_with_person` read by the erase of a person | an erase of the person must reach their preferences | 8
