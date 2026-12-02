# Needs of the core, from the pack `identity` (`pack-channel-identity`)

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

CHID-N1 | `CoreCalls::kind_of_person(&self, person: Id) -> Result<Option<PersonKind>, Refusal>` (human or agent), for a person the act's view reaches | "an address of the vault's own is an agent's" needs proof | no sentence of the gate; the offerer's rule before `provision` (old `channel_identity_provider/shared_validate.rs`, "requires agent-scoped identities") is kept only for the act's own writer: a request that names ANOTHER person goes unproved
CHID-N2 | a nested `call_verb` of ANOTHER pack's reversible-work verb from a pack's own act (a job's firing, an outcome entry, the entry that hears) goes with no ask, as a fill inside own work does; today its mode starts at always-ask and the calling entry cannot wait | a provider's or a platform's own act tells what it saw | sentence 6 (a pack's own act cannot call `identity.signal.note`); the telling of a make is built as an operation this pack fills itself (`identity.provider.make_told`), which the gate passes without the need
CHID-N3 | a firing of an armed job that arms the same job and row again for the very moment it was due at is fired again (today that arming is lost: no firing at the next ticks, none after a close and a reopen) | a job that settles in two steps arms itself "now" | none (sentence 4 passes: the body arms one millisecond after the firing's own moment)
CHID-N4 | a change of a plain table read by `ReaderRule::ReadersOfSources` is told to a hearer whose own Grant reaches the row's sources (today: a row of Memory's shapes, or a table read by anyone in the place) | `channels.delivery` is read by its turn's readers | sentence 6 (hearing the deliveries of `channels`)

## Known by the brief's id (not filed again)

- G20 (a Grant at the row of one address): sentence 3.
- G18 (a login put into custody through a pack's verb, renewed while the binding stands): sentences 1 and 9.
- G172 (the start mode of one address as a mode row about that row): sentence 9, "a send under the owner's own name asks by default"; the row records the mode, no send reads it.
- G73 and G105 (the provider's quote held on the payer's line; a charge that repeats): sentence 9, the money half. Not built.

## Built on what the core gained since the brief was written

- G1 (a port between packs, one filler per call): the port `identity.provider`, sentence 4.
- G7 with G81 (an unknown outcome is looked up; a job armed for one row and time): `identity.settle` asks the filler's `prove`, sentence 4.
- MARK (`KeyDecl::risky()`): the two risky keys, sentence 5.
- NEW of the brief (one passport for a thread, a second writer's stale batch refused): a plain table read by the readers of its source, one row per thread, sentence 2 on two machines.
- The Gate's held acts in depth (one yes covers the held act's own chain): an agent's request and the filler's own send, one ask.
