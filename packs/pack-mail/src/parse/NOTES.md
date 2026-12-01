# pack-mail parsers: what is not theirs

Each line names a rule of the old mail code that the parsers under `src/parse/` do not hold, and whose it is.

- Files in a send (old `crates/oneiron/src/mail_pack/reply_mime.rs`, files under `multipart/mixed`, FIX row 17645): not rendered. The core hands a verb's body no large bytes yet; the renderer takes them when it does.
- The hygiene headers of a dispatch and the content reference an approval names (old `reply_mime.rs`): the spine's, through the core's fingerprint over the frozen fields. The renderer writes neither.
- The thread key's namespace: `thread_key` writes `service:<id>` where the old engine wrote `provider:<id>`. Keys of old bytes are a matter for the reader of old bytes, not for this function.
- The zipped archive an mbox export comes in (old `mbox_import/takeout.rs`): not read. `MboxReader` and `mbox_messages` read the mbox stream inside it.
- An empty service id for a message: `thread_key` cannot refuse (it answers a key); the wire refuses an empty id before it asks for a key, as the old Gmail wire did.
- A ceiling above `ParseBounds`: the depth, part and field bounds are the values handed in; nothing in the parser caps a Setting that raises them.
- The purposes `mail.message_id` and `mail.body_boundary` (`parse::MESSAGE_ID`, `parse::BODY_BOUNDARY`) are declared by the pack's list of purposes, which is the spine's file.
- The case of a local part: `addr_spec` writes both sides of an address in ASCII lower case, as the old validator did (old `channel_identity_provider/shared_validate.rs`, `split_email_address`). Two mailboxes that differ only in the case of the local part are one address to the pack. The change, if it is wanted, is one expression in `addr_spec`.
