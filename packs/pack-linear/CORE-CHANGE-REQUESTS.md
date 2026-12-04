# Needs of the core (pack linear)

id | the signature or behaviour you need | why, in ten words | which sentence it blocks
---|---|---|---
LOOKUP-BODY | `LookUpFrame` with a body (and the method of the send): Linear's look-up of an issue is a GraphQL query, a `POST /graphql` with a JSON body | a pack cannot ask Linear what became of a mutation | 3 (an unknown push outcome is looked up by the host's own question only; the Owner is asked)
ISSUE-KEY-RELEASE | a row at a key that keeps one value unique (one task per Linear issue) whose release by its writer opens the key to a caller not shown the old source, and whose source's erase frees the key instead of closing it for good (page 18) | an unbound or erased task's issue cannot be linked again | none of the gate; the rebind of an issue after an unbind by someone not shown the old task, or after its erase
HOME-MACHINE-CLAIM | a verb (or a claim of a unique key) decided on the vault's home machine only: refused, or carried there, when called on a joined copy | two copies bind one issue twice or push twice | none of the gate's sentences by name; the one-issue rule and one send per link across two machines (the second reading's HIGH 9 and 11)
SETTING-CHANGE-AT | a Setting's change that calls an entry of the declaring pack (or clears a named row of its own) in the commit of the change | a team changed back keeps the old team's cursor | none by name; the pull's cursor across a team change between two firings (HIGH 6)
HEAR-WORK-AT-ROW-PLACE | a work a hearing entry enqueues runs at the heard row's place (or `EnqueueWork` names a place inside the act's reach); today it runs at the hearing act's place, where `tasks.get` and `linear.push` of a task at its world answer `gate.outside_the_place` | a missed fill's create cannot leave by the hearing | the last reading's MED (READY line 8): a bound task never pushed whose fill was missed leaves by the hearing

Known by the brief's ids, not filed again: G27 (one path, two classes told apart by the body: the pull's query cannot
leave as a read, so the pull is refused at `call_port` until it lands), G5 (a webhook's signature checked by the host
door), G82 (a power bound to rows: the mapping edit by the task's Owner; the body checks the owner from `tasks.get`
until then), MARK (built: `KeyDecl::risky`). NEW is answered (`tasks.revise` has landed and is called). Known by the
lead's ids: TASKS-CALLER-PACK (a tracker's moves in `tasks`), SHARE-REFUSAL-BODY and CHAN-R6 (a 429's body and its
`Retry-After` at the outcome entry).
G1 (a filler's entry) and G7 (the answer of a read inside the act, of a send at the outcome entry) are in the core as
built; `tasks` is on this branch since the mend run (a dev-dependency of the tests).
