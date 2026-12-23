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

Three Settings bound a call. `google.batch.requests` and `google.sheets.ranges` are not set: a batch holds as many
requests and a Sheets call as many ranges as its caller asks, and Google refuses what is past its own bound (500
requests in one batch). `google.drive.page_size` holds Google's largest page, 1000.
