# fed: federation between vaults

Two vaults that stay two. Each Owner may let the other vault read a named part; either Owner ends it alone.

What this pack does: it PREPARES AND SHOWS. An Owner prepares an offer (the terms of a pact, as data), makes or
revokes an invite, redeems another vault's invite into an offer, and links one person of this vault with the
person of another vault they are.

What it never does: it signs nothing, makes no pact live and keeps no state of a pact. A pact with another vault
is the core's (Grant's): both Owners sign the same terms in Grant's own acts. An offer, an invite and a link
grant nothing.

In this build nothing leaves the vault: no offer is sent, nothing is delivered and nothing arrives.
`fed.accept` and `fed.end` are closed (`fed.pact_act_not_joined`) until the core offers Grant's signed acts.

Only an Owner calls these verbs, by his own call. A link between two persons pools no claims: it says only that
the two are one. It is proposed when put and confirmed only by the Owner; it goes with the erase of the person here.
