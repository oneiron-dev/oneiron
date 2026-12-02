# nativemail: the vault's own mail service

What it is for: an address that is the vault's own, on a mail server the vault names (`nativemail.server`). This
pack makes the mailbox on that server and reads it back. It
fills the port `identity.provider` of the pack `identity` and does nothing else: no verb a person calls, no row,
no job. The mail itself (fetch and send) is the `mail` pack's.

- `describe`: with `nativemail.server` empty it offers no address (no shape). With a server named: a mailbox
  (`own_address`) on the platform `email`, no rotate, no price in the vault.
- `provision`: the server's session is read (the interface's address is taken from it, only on the same origin),
  the domain of the address is found and checked (enabled, the exact name, no catch-all, not a tenant's), the
  account is looked for by its name, and made only when there is none. Its answer is `unknown` until `prove`
  reads it back: a lost answer to the make is settled by `prove`, and no second mailbox is made. A standing
  account is taken only when its name is the one this pack derives for the identity (`mail-` and 32 hex digits);
  any other standing account of the name is `address_taken`. A taken account's answer carries a reference: the
  server and the server's id of the account.
- `prove`: the account is read back by its name on the domain, and held only when it is a user account of that
  domain and of no tenant, and, with a reference, the same server and the same account (else
  `nativemail.other_mailbox`, and for another server nothing is sent). With no reference only the derived
  mailbox is held; another name cannot tell.
- `release`: not offered (`identity.not_offered`), and nothing is sent: the old engine had no close, and no close
  that keeps the mailbox is known for this server. No request that deletes is ever built.
- `signals`: not read yet; it answers `identity.not_offered`. The old engine took delivery reports from a report
  the server's host handed in, never from a request to the server, so there is no request to port (NOTES.md).

The interface spoken: the JMAP session resource (`/.well-known/jmap`) and the server's management methods over
JMAP (`x:Domain/query`, `x:Domain/get`, `x:Account/query`, `x:Account/get`, `x:Account/set`), as the old engine's
driver for the server's 0.16 interface spoke them. The server's key is a kept login placed by the broker; it is in
no body, no answer and no row of this pack.

The setting `nativemail.server` is RISKY: only the Owner (or a Grant of his that names it) changes it.

Requests: every request goes to the host `nativemail.server` names, on the session resource or the one path of the
interface the session answers, with the server's kept login. The table of outside requests cannot name a host known
only while the vault runs (need G19), so no row is written and the Gate sends nothing yet. Once it can, the one
interface path carries reads and the make alike, all POSTs, so no row can class them (need G27): it stops the reads
of this wire as well as the make. No method that deletes or updates is built.

The stand-in server of the tests speaks: the session resource, `x:Domain/query`, `x:Domain/get`, `x:Account/query`,
`x:Account/get`, `x:Account/set` with `create`; it checks the path, the method in the body and the bearer, answers in
the envelopes of RFC 8620, `notCreated` for a second create of a name and `notUpdated` for an unknown property.
