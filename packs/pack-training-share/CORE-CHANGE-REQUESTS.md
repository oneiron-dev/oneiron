# What this pack needs of the core

`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`

Filed by this pack:

SHARE-SEAL | `CoreCalls::seal_to_published(&self, purpose: &Name, recipient: &PublishedKey, bytes: &[u8]) -> Result<Vec<u8>, Refusal>` and `CoreCalls::check_published_signature(&self, key: &PublishedKey, purpose: &Name, message: &[u8], signature: &[u8]) -> Result<(), Refusal>`, where `PublishedKey` is a key record Secret took whole from the intake's answer to `share.intake.keys` (the set whole or not at all; never "the newest"; queued while the policy is not settled) | a piece is a capsule to the intake's published key | 2, 7 (and every send and receipt)
SHARE-PERSON-KEY | `CoreCalls::setting_of_person(&self, key: &Name, person: Id) -> Result<Value, Refusal>`: a job of the pack reads one person's value of its own key declared at `PlaceKind::Person` | the job must apply each person's own choice to leave | 5
SHARE-DELAY-WINDOW | a held send whose proof is a delay window read from a key of the pack (`share.preview.days`), where silence sends, and `CoreCalls::withdraw_held(&self, held: HeldAct) -> Result<(), Refusal>` for the pack's own held act (brief section 5, "NEW", CK-3) | the preview window is the send's held proof | 1, 3, 4
SHARE-SWITCH-RUN | a key's change hook that RUNS a declared job in the commit after the change (`ChangeHook::jobs_run_now: Vec<Name>`), not only arms it again from the change | off must retire a preview at the switch | 9 (data with no copy; the switch off retires within a day today)
SHARE-SETTER | `ActContext::set_by(&self, key: &Name) -> Option<SetBy>` (Owner, or a holder of a Grant naming the key) for a value in force | the status line says who set training on | 6 (the status line's "Set by the admin")
SHARE-ERASE-COPY | `EraseReport` gains `copies_given_away: Vec<(Name /*the pack*/, u32 /*pieces*/)>`, told by a body that hears the erase (a pack names the pieces of the erased source it sent) | the erase must say a copy left the vault | 7
SHARE-LOOKUP-BODY | `LookUpFrame { body: Vec<u8>, .. }`: a look-up that asks with a body (the intake's receipts ask is `POST /feedback/training/v1/receipts` with a JSON list of codes) | an unknown send cannot be looked up without its codes | 2, 7 (an unknown outcome goes to the Owner)

Known by the brief's ids, not filed again: G29 (ground (c), sentence 2), G5 (the keyed digest behind the codes, sentence 7), G10 (the monthly assemble as the pack's own act), G82 (a person's own key set by that person only, sentence 5), G208 (one key allows another), G3 (the purge of staged bytes), G2 (a delete of talk reaches no body).

Answered by the core since: SHARE-RECEIPT-WORD (`Answer::ending_in`, landing 7: the job, the skip and an uncertain settle say their words); PROOFS-SIGNED-SET (`Vault::call_signed`, `set_signed`: the Admin's refusal of sentence 9 is proved).

Seen built since the brief: G19 (a declared request with no secret: `d.requests.shapes` without a login); MARK (`KeyDecl::risky()`); the brief's NEW line on reaching a controlled intake under the host's name (`proofs_host::Build::reaching`).
