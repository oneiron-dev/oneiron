# Set up the vault's own mail server for `nativemail`

For the Owner (both keys are RISKY: only the Owner, or a Grant of the Owner's that names the key, changes them).

1. Set `nativemail.server` to the server's host name, at the vault or at a machine (for example `mail.example.org`).
   While it is empty the pack offers no address.
2. Optionally set `nativemail.domain` at the same place to the mail domain mailboxes are made on (for example
   `example.org`). Set, a mailbox is made only on that domain, and only when the server's own list holds it by name.
   Empty, the server must list exactly one eligible domain (enabled, no catch-all, of no tenant).
3. Keep the server's key as a login (`secret.put`) bound to the account `pack_native_mail::server_login(<host>)`, for
   the destination `<host>` only (no subdomains), and set `nativemail.login` (RISKY, at the place of
   `nativemail.server`) to the id the put answered, in hex of its stored form. While it is empty, `provision` and
   `prove` send nothing. The key's login must manage accounts on the server: its session must name a
   management account for it (`primaryAccounts["urn:stalwart:jmap"]`); else every provision ends `not_manager`.
4. Bind that login once for EACH entry that sends with it: the broker admits a use only under a binding whose purpose
   is the sending entry's own name. Bind it for `nativemail.provision` (the session, the reads and the make) and for
   `nativemail.prove` (the session and the reads). `nativemail.signals` and `nativemail.release` send nothing today.
5. No mailbox password is made or handed out: the server's key acts for the accounts it makes.
