# nativemail: the vault's own mail service

What it is for: an address that is the vault's own, on a mail server the vault names (`nativemail.server`). This
pack makes the mailbox on that server, reads it back, closes it, and tells what the server knows of the address. It
fills the port `identity.provider` of the pack `identity` and does nothing else: no verb a person calls, no row,
no job. The mail itself (fetch and send) is the `mail` pack's.

- `describe`: with `nativemail.server` empty it offers no address (no shape). With a server named: a mailbox
  (`own_address`) on the platform `email`, no rotate, no price in the vault.
- `provision`: the server's session is read (the interface's address is taken from it, only on the same origin),
  the domain of the address is found and checked (enabled, the exact name, no catch-all, not a tenant's), the
  account is looked for by its name, and made only when there is none. Its answer is `unknown` until `prove`
  reads it back: a lost answer to the make is settled by `prove`, and no second mailbox is made.
- `prove`: the account is read back by its name on the domain, and held only when it is a user account of that
  domain and of no tenant.
- `release`: the account is closed (disabled). No request that deletes is ever built.
- `signals`: what the server recorded of the address (deliveries, bounces, complaints, replies), each with the
  server's own id.

The interface spoken: the JMAP session resource (`/.well-known/jmap`) and the server's management methods over
JMAP (`x:Domain/query`, `x:Domain/get`, `x:Account/query`, `x:Account/get`, `x:Account/set`), as the old engine's
driver for the server's 0.16 interface spoke them. The server's key is a kept login placed by the broker; it is in
no body, no answer and no row of this pack.

The setting `nativemail.server` is RISKY: only the Owner (or a Grant of his that names it) changes it.
