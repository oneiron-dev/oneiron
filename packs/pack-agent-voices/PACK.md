# agentvoice: an agent's own voice

An agent speaks with one voice, whoever renders it. The vault keeps the voice as packs of reference clips, one per
voice and register (`agentvoice.ref.add`, `agentvoice.ref.remove`). A provider's copy of a voice is a pointer that can
be dropped and made again (`agentvoice.target.make`, `agentvoice.target.drop`); making one may cost money, from the
line of the place. A call to speak asks `agentvoice.voice_for`: the provider's id of a made voice, or the clips to send
with the call; with neither, the fallback voice the Owner named, or the refusal `agentvoice.no_voice`.

A pack captured from a person of the vault is read only by whoever may read that person, and goes when that person is
erased, with every pointer made from it. Designed and generated packs belong to their place.

The pack sends nothing outside itself: a speech wire fills the port `agentvoice.cloner` for its provider.
