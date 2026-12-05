# fed: federation between vaults

Two vaults that stay two. Each Owner may let the other vault read a named part; either Owner ends it alone.

What this pack does: it PREPARES AND SHOWS. An Owner prepares an offer (the terms of a pact, as data), makes or
revokes an invite, prepares a draft of terms from a link he was handed, and links one person of this vault with
the person of another vault they are.

Nothing about the other vault is verified in this build. A draft prepared from a link names that link as
unverified: nothing shows where the link came from or that its invite lives. A link between two persons is
provisional: the other vault's person is an id the Owner typed in, and his confirm records this vault's yes
alone. A link this vault made itself is not redeemed here, at whatever place its invite stands among those the
Owner's act is shown.

What can be offered in this build: terms in which every place is a project of this vault that the Owner's act is
shown. The offer goes with the erase of each such project. A room, a facet and any place of the other vault
cannot be offered yet (`fed.place_not_resolved`): nothing would erase them from the offer. Terms carry NO key
record here: terms with one are refused (`fed.key_record_not_kept`), and no row and no held call keeps key bytes.
A place keeps 64 open offers of its own at most.

A withdrawn offer forgets what it showed: withdrawing deletes the only copy of its shares, and the vault's policy
on deleting items governs it. No verb of this pack names an undo: the Owner takes an offer or a draft back by
withdrawing it, an invite by revoking it (making it again opens it again), a link by removing it.

What it never does: it signs nothing, makes no pact live and keeps no state of a pact. A pact with another vault
is the core's (Grant's): both Owners sign the same terms in Grant's own acts. An offer, an invite and a link
grant nothing.

In this build nothing leaves the vault: no offer is sent, nothing is delivered and nothing arrives.
`fed.accept` and `fed.end` are closed (`fed.pact_act_not_joined`) until the core offers Grant's signed acts.

Only an Owner calls these verbs, by his own call. A link between two persons pools no claims: it says only that
the two are one. It is proposed when put and confirmed, for this vault, only by the Owner; it goes with the erase
of the person here. This build offers no Setting: none of its verbs reads one yet.
