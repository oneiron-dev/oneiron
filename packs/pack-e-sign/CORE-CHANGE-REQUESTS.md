# Needs of the core met by the e-sign pack

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

No need was found in this build that the pack's brief does not already list by its id. The listed ones this build
met, with the exact behaviour missing (none is filed again by this build; the lead filed the first as ESIGN-LINK):

- ESIGN-LINK: ANSWERED by `CoreCalls::act_random` (the pack now makes the link from it and keeps the hash; what is left of the sentences below waits for G16 and G8, and for the notice). As it was filed: (the brief's NEW, trial CR-signing-1) | a call that makes random bytes for a link and hands the body their hash only, the link itself only to the notice that leaves | a pack has no random number; a link is a secret | sentences 1, 2, 4, 7, 8, 9 (every link, and the code on a sealed copy)
- G16 | a caller from outside who proves a link and writes; the core's stamp names the link's recipient | a signer outside the vault holds no Grant | sentences 2, 8
- G8 | the audience "whoever holds this link" for a read | the sealed copy and the frozen version for a link's holder | sentences 2, 8, 9
- G12 | a later step judged under the yes of the one who placed it | a reminder and a notice after the seal leave later | sentences 1, 5
- G110 | an ask only a human may answer, and the act told that a human answered it | an agent's sign act a human allowed is another evidence | sentence 6
- G212 | a pack's verb naming a guarded effect of the core (`esign.binds_principal`), the Owner's row narrowed by a class | `esign.sign_as` binds the vault | sentence 6

Filed by the first mend run (each also a line for the lead; none blocks a sentence that would otherwise pass):

- ESIGN-RECORD-FROM-OWN-ROW | `MemoryCalls::put_record` taking as a source a row of the calling pack's own plain table (as `put_table_row_in_batch` takes one), also one put in the same batch | the request's row would be the events' stated source | none: an erase of the request reaches the events because the first event's record stands at the request's own id
- ESIGN-ROUTE-ASK | a call that tells a body whether a named pack fills an operation of a port here (`CoreCalls`, a value, no refusal) | `esign.no_sealer_here` is learned by an empty report today | sentence 3's last clause (it passes: the pack asks the filler an empty `VerifyRequest` and reads only the route's refusal)
- ESIGN-CIVIL-DATE | the civil date of a moment handed to a pack through `core-pack-api` (the core's own calendar) | a date field's day is computed twice in the tree | none (the pack's own `day_text` is held to a slow reference by a property test)

Filed by the second mend run (also a line for the lead; it blocks no sentence):

- ESIGN-DELETED-RECORD-WORD | `MemoryCalls`: a call that tells a body a record at a key was DELETED (Memory's mark stands), apart from "not shown to this act" and "never held here" (`read_row` answers none for all three) | a discarded draft is told from a withheld one by nothing | none (the read and the list treat a request whose first event's record does not stand in the act's view as one that is not there: one rule, and the discard's test on two copies passes by it)

Known by their filed ids and met again in this run: HOME-MACHINE-CLAIM (a verb that settles a fork of a request's
chain needs one machine to decide; the expiry fires only where it was armed) and CAL-N5 (the same for the armed
expiry); G72 and G32 (no organ seals a PDF: sentence 3 stays in part).
