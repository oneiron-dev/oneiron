# pack-mail: notes of the build

Three numbers (not measured yet): check after a one-line edit | tests | lines of Rust.

## The names others lean on

Fixed with the skeleton; a pack that leans on mail names these and nothing else of it.

- The send verb: `mail.message.send`. Its input names the outgoing row and the revision that was approved; the
  recipients are in the frame (`ActInput::recipients`).
- The entry that hears a send's outcome (only the core calls it): `mail.message.outcome`.
- The outgoing row: kind `mail.outgoing`, table `mail.outgoing`, keyed by the outgoing id. Its delivery fields:
  `state` (drafted, sending, sent, failed, not confirmed, cancelled), `message_id` (the RFC Message-ID the send
  carries), `provider_id` and `provider_thread` (what the mail service named the sent message), `settled_at`.
- The kinds others hear: `mail.message` (a message landed: a record of Memory's), `mail.message_state` (the labelled
  state of a copy: present, deleted at the service), `mail.outgoing` (a send and its settlement), `mail.account`.
- The port a request to the mail service leaves through: `mail.service`, operations `mail.service.anchor`,
  `mail.service.list`, `mail.service.get`, `mail.service.history` (reads outside) and `mail.service.send` (an effect
  outside, looked up by its Message-ID).
