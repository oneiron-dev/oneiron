# google: bringing the module into use

The module is called through the pack `tools`. Nothing here keeps a login: the Owner keeps the Google login with
the vault's custody, and the pack `tools` names its handle on the module's server.

1. The Owner keeps one Google login whose access covers the files to be read and edited. Its requests go to four
   hosts: `sheets.googleapis.com`, `docs.googleapis.com`, `slides.googleapis.com`, `www.googleapis.com`.
2. `tools.register` with the transport "module" and the pack name `google`, the listing's revision, and the handle
   of that login. The answer holds the server's id.
3. The Owner accepts the slate that waits for the server; `tools.admit` then brings the tools it names into force.
   The slate shows each tool's class and whether it sends: eight tools read; four write into a Google file and are
   listed as sends.
4. `tools.attest` by the Owner, for the declaration in force.
5. A call: `tools.call.read` for a tool that reads; `tools.call.send` for a batch that only writes;
   `tools.call.destructive` for a batch that erases or overwrites more than it names. A call under another verb is refused and told the
   right one.

Three Settings bound a call, each with Google's own number as its default: `google.batch.requests` (500),
`google.sheets.ranges` (100), `google.drive.page_size` (1000).
