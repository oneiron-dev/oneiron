# Core change requests of pack-code-mode

id | the signature or behaviour you need | why, in ten words | which sentence it blocks
--- | --- | --- | ---
CMODE-NESTED-ANSWER | the answer of an inner act applied before, for the outer act run again after a process stop and a reopen, keyed by the outer act and the call's number: `CoreCalls::inner_outcome(verb, input)` answering `Done(bytes)` (not `DoneNotAtHand`) for a write whose answer the Gate keeps | a stop between a nested write's commit and the run's journal row | 3 (its second half: the write's answer after such a stop; the brief's NEW line)
CMODE-CATALOG | a body's read of the core's catalogue for the act's caller: `CoreCalls::catalog(view) -> Vec<VerbOnScreen>` (the verbs the caller may call, with their forms and lines) | codemode.catalog reads the core's catalogue, never a list | none of section 6 (the verb `codemode.catalog` is not declared until then)
CMODE-READ-OR-WRITE | at a nested call, whether the called verb is a read (`VerbDecl::read`) or a write, from the core: e.g. `InnerCall::Done` carrying `read: bool`, or `CoreCalls::verb_is_read(&Name)` | a resume asks a read again; never a write | 3 (a read asked again at replay through the resuming caller's view)
CMODE-REFUSED-BY | `InnerCall::Refused` saying whose the refusal is: the Gate's (Grant, ask, Setting, frame) or the called body's own typed refusal | a Gate's word stops a replay; a verb's does not | 3 (today the words' prefix stands in)
CMODE-BODY-WROTE | a stored record saying whether a body chose its text: e.g. `RecordBody` (or `sources_seen`) telling that the write came from a nested call or a fill, not through the Gate's door for the proved writer | a body writing as the Owner buys the free lane | 7 (the free lane is the Owner's own hand only)
