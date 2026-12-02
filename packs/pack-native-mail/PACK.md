# nativemail: the vault's own mail service

What it is for: an address that is the vault's own, on a mail server the vault names (`nativemail.server`). This
pack makes the mailbox on that server and reads it back. It
fills the port `identity.provider` of the pack `identity` and does nothing else: no verb a person calls, no row,
no job. The mail itself (fetch and send) is the `mail` pack's.

- `describe`: with `nativemail.server` empty it offers no address (no shape). With a server named: a mailbox
  (`own_address`) on the platform `email`, no rotate, no price in the vault.
- `provision`: only the mailbox this pack derives for the identity (`mail-` and 32 hex digits) is made; another
  name is refused before anything is sent (`nativemail.name_not_derived`). The server's session is read at its own
  session path (the interface's address and the signed-in login's management account are taken from it, the
  address only on the same origin; a login with no management account fails `not_manager`), the server's whole list
  of domains is read and the address's domain is taken only when it is the Owner's `nativemail.domain` held by name,
  or, with that key empty, the server's ONE eligible domain (enabled, no catch-all, not a tenant's); the account is
  looked for by its name, and made only when there is none (its creation id made from the request's key). Its answer is `unknown`
  until `prove` reads it back, and carries a reference that names the server it went to. A standing account of
  the derived name is taken, with a reference: the server and the server's id of the account. The make has no way
  back today (one-way, of the class `outbound_send`): an agent's make waits for a person's yes.
- `prove`: a reference of another server than the one named now is refused before anything is sent
  (`nativemail.other_mailbox`); with no reference nothing is read and it cannot tell. The account is read back by
  its name on the domain, and held only when it is a user account of that domain and of no tenant, and the
  reference's account (another one: `nativemail.other_mailbox`: the mailbox at this address is not the one that was
  made); a reference from `unknown` holds the derived mailbox only. `held` hands back the reference of the account
  checked, to be kept and handed in at every later `prove`.
- The make's answer is read at `nativemail.make_outcome`, an entry only the core calls: `created` or not. A 200 that
  says `notCreated` made nothing. Nothing is kept: the address stays unknown until `prove`.
- `release`: not offered (`identity.not_offered`), and nothing is sent: the old engine had no close, and no close
  that keeps the mailbox is known for this server. No request that deletes is ever built.
- `signals`: not read yet; it answers `identity.not_offered`. The old engine took delivery reports from a report
  the server's host handed in, never from a request to the server, so there is no request to port (NOTES.md).

The interface spoken: the server's JMAP session resource (`/jmap/session`, asked directly: no redirect is followed)
and the server's management methods over
JMAP (`x:Domain/query`, `x:Domain/get`, `x:Account/query`, `x:Account/get`, `x:Account/set`), as the old engine's
driver for the server's 0.16 interface spoke them. The server's key is a kept login placed by the broker; it is in
no body, no answer and no row of this pack.

The settings `nativemail.server` and `nativemail.domain` are RISKY: only the Owner (or a Grant of the Owner's that
names one) changes them. How to set them up and bind the server's key: `skills/setup/SKILL.md`.

Requests: every request goes to the host `nativemail.server` names, on the session resource or the one path of the
interface the session answers, with the server's kept login. The table of outside requests cannot name a host known
only while the vault runs (need G19), so no row is written and the Gate sends nothing yet. Once it can, the one
interface path carries reads and the make alike, all POSTs, so no row can class them (need G27): it stops the reads
of this wire as well as the make. No method that deletes or updates is built.

The stand-in server of the tests answers as the server's release 0.16.0 does: `/.well-known/jmap` redirects, the
session names the signed-in account and carries the management capability on it, `x:Domain/query`, `x:Domain/get`, `x:Account/query`, `x:Account/get`,
`x:Account/set` with `create` (queries in the initial state `n` and within `limit`, gets with the asked properties
only, a create checked for its type and domain, a second account of one name and domain `primaryKeyViolation`); it
checks the bearer, the `using` list and the management account (another: `forbidden`). An update or a destroy is not
one of its routes. Where a shape is only the second reader's citation of the server's source, NOTES.md says so.
