# What this pack needs of the core

`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`

Filed by this pack:

SHARE-SEAL | `CoreCalls::seal_to_published(&self, purpose: &Name, recipient: &PublishedKey, bytes: &[u8]) -> Result<Vec<u8>, Refusal>` and `CoreCalls::check_published_signature(&self, key: &PublishedKey, purpose: &Name, message: &[u8], signature: &[u8]) -> Result<(), Refusal>`, where `PublishedKey` is a key record Secret took whole from the intake's answer to `share.intake.keys` (the set whole or not at all; never "the newest"; queued while the policy is not settled) | a piece is a capsule to the intake's published key | 2, 7 (and every send and receipt)
SHARE-DELAY-WINDOW | a held send whose proof is a delay window read from a key of the pack (`share.preview.days`), where silence sends, and `CoreCalls::withdraw_held(&self, held: HeldAct) -> Result<(), Refusal>` for the pack's own held act (brief section 5, "NEW", CK-3) | the preview window is the send's held proof | 1, 3, 4
SHARE-SWITCH-RUN | a key's change hook that RUNS a declared job in the commit after the change (`ChangeHook::jobs_run_now: Vec<Name>`), not only arms it again from the change | off must retire a preview at the switch | 9 (data with no copy; the switch off retires within a day today)
SHARE-ADMIN-READ | a way to write a record whose lineage names its sources (erased with them) that the holders of a power at the place read (`share.preview`: Admin, Owner) and a Member of the same place does NOT, through every read of the core (`memory.read_by_kind` included): e.g. `ReaderRule::ReadersOfSourcesHolding(power)` for a record | a staged piece is the Admin's preview alone (brief, sections 2, 6) | 6, and 1, 3, 9 (no piece is staged before it)
SHARE-PIECE-PURGE | an act of the pack's verb called by an Admin (`share.drop`, `share.redact`, `share.skip`, `share.withdraw`) deletes a record the pack's own job wrote, in the act's own commit, judged for that act (today `memory.delete_own` refuses a row another wrote, `gate.not_own_row`, and its inner act commits apart) | a piece taken out must be gone, not owed | 3, 9 (a piece taken out stands until the job's next daily look)
SHARE-OWN-KEY | a person's power to set the pack's key declared at `PlaceKind::Person` at their OWN place (a role preset naming the key, or the core's rule that a person sets their own person-place keys), and no other person's: today a Member's own signed `setting.set` of `share.member.out` at their own place is refused `grant.missing_power` (seen through the base host), and a role preset names only the pack's verbs | a member leaves training by their own act | 5
SHARE-ERASE-COPY | `EraseReport` gains `copies_given_away: Vec<(Name /*the pack*/, u32 /*pieces*/)>`, told by a body that hears the erase (a pack names the pieces of the erased source it sent) | the erase must say a copy left the vault | 7
SHARE-REFUSAL-BODY | `OutsideOutcome::Failed` carries the far side's answer (status and a bounded body) for a 4xx of an effect: today the Gate reduces it to "the far side answered with status N" (`core-gate/src/effect/step.rs`, `far_sides_word`), so a 413's bounds and a 429's wait never reach `share.send.settle` | the cut learns bounds from the intake's size refusal | 2 (a batch over the intake's bounds is never cut smaller)
SHARE-LOOKUP-BODY | `LookUpFrame { body: Vec<u8>, .. }`: a look-up that asks with a body (the intake's receipts ask is `POST /feedback/training/v1/receipts` with a JSON list of codes) | an unknown send cannot be looked up without its codes | 2, 7 (an unknown outcome goes to the Owner)

Known by another pack's id, not filed again: G35 (model-routing's names page: the Gate attests where a fill goes; until then no tag call is bound to a local route, and nothing is assembled).

Known by the brief's ids, not filed again: G29 (ground (c), sentence 2), G5 (the keyed digest behind the codes, sentence 7), G10 (the monthly assemble as the pack's own act), G82 (a person's own key set by that person only, sentence 5), G208 (one key allows another), G3 (the purge of staged bytes), G2 (a delete of talk reaches no body).

Withdrawn: SHARE-SETTER (the core's `CoreCalls::setting_origin` names the signers of the act that decided a value on a signed vault: `share.status` answers `set_by`, proved through the base host).

Answered by the core since: SHARE-PERSON-KEY (`CoreCalls::setting_of_person`, the core's page 17; not used before the pack `talk`); SHARE-RECEIPT-WORD (`Answer::ending_in`, landing 7: the job, the skip and an uncertain settle say their words); PROOFS-SIGNED-SET (`Vault::call_signed`, `set_signed`: the Admin's refusal of sentence 9 is proved).

Seen built since the brief: G19 (a declared request with no secret: `d.requests.shapes` without a login); MARK (`KeyDecl::risky()`); the brief's NEW line on reaching a controlled intake under the host's name (`proofs_host::Build::reaching`).
