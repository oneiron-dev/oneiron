# channels

An exchange with people over a service the vault does not run: a chat platform, a professional network, a phone line.
Each platform is a pack of its own that fills this pack's port; this pack holds the form every platform shares.

- `channels.thread.bind` ties one outside conversation (a platform, its own id of the conversation, and the
  addresses of the people in it) to the place you call it at. The addresses belong to the conversation: bind a
  thread to another conversation and you name the people of THAT conversation in the same call, or it is refused;
  unbind a thread and its addresses go with the binding. `channels.read` lists the threads bound here, the
  deliveries of a turn, the deliveries that rest in one state, and what an installed platform can carry.
- `channels.send` sends one word of the vocabulary (`send`, `reply`, `react`, `edit`, `retract` and the others a
  platform lists) about one turn into a thread. Name the thread's contacts, exactly, as the recipients of the call:
  any other list is refused. A reply, an edit and a retraction name the turn they are about; a reaction carries
  its mark. The person is asked before it leaves, every time, unless they said otherwise. A word the thread's
  platform does not carry is refused with the words it does carry. Who speaks in the thread is not yours to say:
  the identity pack answers it, and where no identity fits nothing is sent.
- A send answers the key of its delivery row and the row's state. The platform's own id of the message is in the
  row: read it with `channels.read`.
- An edit, a reply or a reaction is about a message that was delivered under the thread's binding as it stands
  now. If the thread was bound to another conversation since, or another account speaks in it, the word is refused
  (`channels.target_elsewhere`): send the turn again first.
- Every send has one delivery row. It is `delivered` only when the service named the message; `failed` with the
  service's reason; `unknown` when no answer came. An unknown send is looked up, never sent again: if it stays
  unknown, tell the person and let them decide. A new send is a new message. Where a service took a send and its
  answer was lost, and the platform cannot find the message again, the person is asked: until they answer, the
  delivery rests `sending` (its look-up is asked again every `channels.lookup.after_ms`; no count and no age ends
  it); on "send again" one more request leaves, on "leave it" the delivery rests `unknown`.
- Where a platform says its own act waits for a person's answer, the delivery is `held` and is asked again every
  `channels.lookup.held_after_ms`.
- If a thread is bound again or unbound while a send waits for the person's yes, nothing leaves under that yes; a
  thread bound again makes the send ask again. If the turn is erased meanwhile, nothing leaves.
- OPEN: if the turn is EDITED while a send waits for the person's yes, the send is not stopped. Tell the person
  when a turn was edited after they were asked.
- An unbound thread stays unbound on every machine of the vault: the unbind is kept as a state of the thread
  (unbound, and when), and a send into it is refused (`channels.not_bound`) until it is bound again.
- A turn is sent only when everyone at the thread's place may read it. A turn kept at a narrower place inside
  it (a person's own, a room's), a turn at a higher level than a row with no stamp has (restricted, sealed), and
  a turn written from a row that is not itself a record at the thread's place at such a level (words made from a
  person's own note) may have fewer readers than the thread has contacts, and is refused
  (`channels.narrower_turn`): keep the words at the thread's place, at a plain level, to send them. This stands
  until the vault itself judges what each contact of a thread may be shown.
- A word a platform says costs money for each send is refused for now (`channels.metered_word`): nothing here
  holds money for a send yet.
- A send that left cannot be taken back here: there is no cancel and no undo window in this pack.
- Nothing comes in through this pack yet: it sends, and it does not receive.

## For a platform pack: the port `channels.platform`

- One verb for each operation you fill (`describe`, `encode`, `lookup`; `decode`, `sender_check` and `pull_plan`
  are declared and not called yet). Your `encode` entry is a write of the class of a send: it sends once under the
  request's key, binds its request outside to the request's `source` at `source_revision`, and keeps what became
  of it for `lookup`.
- YOUR `encode` ENTRY DECLARES `answer_not_kept: true`. Its answer holds the service's id of the message, and that
  id may hold the conversation's id. An answer the vault kept for a repeat of the call would outlive the erase of
  the thread; the delivery row holds the id, and the thread's erase takes that row.
- A word that costs money for each send says so in `describe` (`metered`): it is refused here until money can be
  held for a send.
