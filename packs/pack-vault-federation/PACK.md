# fed: federation between vaults

Two vaults that stay two. Each Owner may let the other vault read a named part; either Owner ends it alone.

What this pack does: it PREPARES AND SHOWS. An Owner prepares an offer (the terms of a pact, as data), makes or
revokes an invite, prepares a draft of terms from a link he was handed, and links one person of this vault with
the person of another vault they are.

Nothing about the other vault is verified in this build. A draft prepared from a link names that link as
unverified: nothing shows where the link came from or that its invite lives. A link between two persons is
provisional: the other vault's person is an id the Owner typed in, and his confirm records this vault's consent
alone. A withdrawn offer forgets what it showed: withdrawing deletes the only copy of its shares and key records,
and the vault's policy on deleting items governs it. An open offer keeps the key records as they were handed in,
unchecked, and goes with the erase of a project of this vault that it shows.

What it never does: it signs nothing, makes no pact live and keeps no state of a pact. A pact with another vault
is the core's (Grant's): both Owners sign the same terms in Grant's own acts. An offer, an invite and a link
grant nothing.

In this build nothing leaves the vault: no offer is sent, nothing is delivered and nothing arrives.
`fed.accept` and `fed.end` are closed (`fed.pact_act_not_joined`) until the core offers Grant's signed acts.

Only an Owner calls these verbs, by his own call. A link between two persons pools no claims: it says only that
the two are one. It is proposed when put and confirmed, for this vault, only by the Owner; it goes with the erase
of the person here. This build offers no Setting: none of its verbs reads one yet.
