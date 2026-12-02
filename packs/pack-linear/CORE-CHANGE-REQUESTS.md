# Needs of the core (pack linear)

id | the signature or behaviour you need | why, in ten words | which sentence it blocks
---|---|---|---
LOOKUP-BODY | `LookUpFrame` with a body (and the method of the send): Linear's look-up of an issue is a GraphQL query, a `POST /graphql` with a JSON body | a pack cannot ask Linear what became of a mutation | 3 (an unknown push outcome is looked up by the host's own question only; the Owner is asked)
ISSUE-KEY-RELEASE | a row at a key that keeps one value unique (one task per Linear issue) whose release by its writer opens the key to a caller not shown the old source, and whose source's erase frees the key instead of closing it for good (page 18) | an unbound or erased task's issue cannot be linked again | none of the gate; the rebind of an issue after an unbind by someone not shown the old task, or after its erase

Known by the brief's ids, not filed again: G27 (one path, two classes told apart by the body: the pull's query cannot
leave as a read, so the pull is refused at `call_port` until it lands), G5 (a webhook's signature checked by the host
door), G82 (a power bound to rows: the mapping edit by the task's Owner; the body checks the owner from `tasks.get`
until then), MARK (built: `KeyDecl::risky`). NEW is answered (`tasks.revise` has landed and is called).
G1 (a filler's entry) and G7 (the answer of a read inside the act, of a send at the outcome entry) are in the core as
built; `tasks` is on this branch since the mend run (a dev-dependency of the tests).
