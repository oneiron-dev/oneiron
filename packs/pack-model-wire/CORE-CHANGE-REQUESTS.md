# Needs of the core

id | the signature or behaviour you need | why, in ten words | which sentence it blocks
MW-1 | an outside request of class send whose answer is handed back inside the act that made it (a filler's entry of a port inside), e.g. an operation of reach `EffectOutside` that the Gate sends inside the act and answers `Answered(FarAnswer)`, recorded as leaving before it leaves; today a send is only journalled and its answer reaches `on_outcome` after the commit | a model call's answer is its product; the caller waits inside | 1, 3, 4, 6 (the brief's G7 names it for the answer of a read; a send is not covered)
MW-2 | `FarAnswer` carries the far side's response headers (at least `retry-after` and the providers' rate-limit reset headers), stripped of secrets as the body is | the 429's reset is a header, not the body | 4
MW-10 | a multipart/form-data body writer in the contract (boundary from the act's id), or a request frame whose body the host encodes from named fields and files | an image edit, a transcription and a voice clone are forms | none of the gate's sentences; the edit, transcription and clone requests (sentence 8's make)
