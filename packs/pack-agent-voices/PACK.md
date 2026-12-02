# agentvoice: an agent's own voice

An agent speaks with one voice, whoever renders it. The vault keeps the voice as packs of reference clips, one per
voice and register (`agentvoice.ref.add`, `agentvoice.ref.remove`). A provider's copy of a voice is a pointer that can
be dropped and made again (`agentvoice.target.make`, `agentvoice.target.drop`); making one may cost money, from the
line of the place, once per pointer. `agentvoice.target.look` asks the provider what became of a make, at no cost;
of a dropped pointer it answers the end of its delete: deleted, not deleted with the provider's word, or not known yet
(the filler tells the end of a request that left after the act through `agentvoice.cloner.told`). A make the filler
tells was refused after its commit lets the voice be made again; one told made is verified at the next look, with no
request to the provider. The price held for a make the provider refused after the commit is not given back today. The Owner's own drop
clears a pointer no provider can tell of, with nothing sent. A call
to speak asks `agentvoice.voice_for`: the provider's id of a made voice whose clips still stand as they were sent, or the
clips to send with the call; with neither, the designed fallback voice the Owner named, or the refusal
`agentvoice.no_voice`. A generated pack is optional, never a voice's only source.

A pack captured from a person of the vault is read only by whoever may read that person, and goes when that person is
erased, with every pointer made from it. Designed and generated packs belong to their place.

The pack sends nothing outside itself: a speech wire fills the port `agentvoice.cloner` for its provider.
