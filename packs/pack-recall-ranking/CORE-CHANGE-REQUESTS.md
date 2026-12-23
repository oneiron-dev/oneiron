# Needs of the core (pack-recall-ranking)

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

RANK-N1 (ANSWERED by the core, landing 70; the run row is built on it) | a hook AFTER A READ verb may answer `HookOutcome::Enqueue` of its own pack's work, made in the read's commit (today `core-gate` `call/work.rs` `batch_of_hooks` notes "a hook after the read enqueues nothing") | a run row is written after the answer, as its own act | 5, 6, 9 (and `recall.explain`, `recall.outcome.*`, `recall.prune`, `recall.run.drop`)
RANK-N2 (its time half ANSWERED, `CoreCalls::act_spent_micros`, and built; the deadline in the act's frame stays) | the act's deadline and the time it has spent, readable by a body: e.g. `ActContext::deadline: Option<Moment>` and `CoreCalls::spent_ms(&self) -> u64` (a body may read no clock) | a ranked search cuts its plan at the caller's deadline | 4 (first half)
RANK-N3 | whether a claim is critical, readable by a body: e.g. the claim's `Stake` kept on `ClaimBody` (it is an input of `state_claim` and not stored), or a read of the vault's critical predicates | the reader's budget offers critical rows first (old FIX 9760) | none of section 6; the PORT rule "critical rows first" (and the affect signal's availability floor)
RANK-N4 | the keys of the rows a read served, handed to the work a hook after the read enqueues, as sources an erase follows into the row the work writes (or an erase of a row sealing the pack rows that name it) | an erase of a served row seals its run row | 6 (and `recall.explain`)

Known needs of the brief (section 5), not filed again: G11 (its read by time on a claim's two clocks is ANSWERED, `MemoryCalls::read_by_clocks`, and built; sounds and each index read's own score stay), NEW (a graph walk from a pack's seat: ANSWERED, `MemoryCalls::graph_walk`, and built on), G41 (a nested call that refuses where it would be held), G184, G109, G83, G141, G155, G98, G9, G82, G113.
