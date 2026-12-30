# fed: federation between vaults

This pack prepares and shows local offers, invites and person links. None grants access. It signs nothing,
sends nothing to the other vault and makes no pact live. There are no Settings.

## Who can call
The nine live verbs require a direct call. Each has a `fed.power.*` act power that suffices for entry;
the ordinary verb power alone does not. The Owner holds all nine act powers. A caller missing an act
power can be held for approval. Another pack cannot exercise it through a nested call (`fed.owner_only`),
even inside an Owner's act.

The Admin (`ADMIN`) role preset supplies these four open act powers:

| Act power | Verb and result |
| --- | --- |
| `fed.power.read` | `fed.read` lists visible offers, invites, person links and guest actors at and inside the call's place. |
| `fed.power.offer.withdraw` | `fed.offer.withdraw` withdraws an offer or draft and deletes its shares. The vault's policy on deleting items applies. |
| `fed.power.invite.revoke` | `fed.invite.revoke` marks an invite revoked. Making it again reopens it. |
| `fed.power.link.remove` | `fed.link.remove` marks a link removed. The row remains visible until erased. |

The other five act powers are risky (`SecretLeaving`), not granted by a shipped role preset:

- `fed.offer.make` (`fed.power.offer.make`) opens an unsigned offer of pact terms.
- `fed.invite.make` (`fed.power.invite.make`) keeps the hash of an invite token and the invite's state.
- `fed.invite.redeem` (`fed.power.invite.redeem`) prepares a local draft from an unverified link. It cannot
  verify the link's source or standing. It refuses a visible invite made here, even a revoked one.
- `fed.link.put` (`fed.power.link.put`) proposes that a person here and a person in the other vault are one.
- `fed.link.confirm` (`fed.power.link.confirm`) records this vault's yes alone. The link stays provisional,
  pools no claims and goes with the erase of either local person it names.

`fed.accept` and `fed.end` are closed even to a direct Owner call (`fed.pact_act_not_joined`). Signing
and ending a pact are Grant's acts, not this pack's.

## What can be offered
A place keeps at most 64 open offers. Each share must name a project of this vault visible to the act;
a room, a facet or a place of another vault is refused (`fed.place_not_resolved`). Terms showing nothing
(`fed.terms_show_nothing`) or carrying a key record (`fed.key_record_not_kept`) are refused. An opening,
party vault or invite link cannot use the id of a visible local project or person (`fed.id_of_this_vault`).

Erasing a named project takes the offer with it. An invite made at a project goes with that project's erase.
A held make or redeem keeps its whole input until the ask ends. No verb declares an undo.
