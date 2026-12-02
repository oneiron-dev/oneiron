# channels

An exchange with people over a service the vault does not run: a chat platform, a professional network, a phone line.
Each platform is a pack of its own that fills this pack's port; this pack holds the form every platform shares.

- `channels.thread.bind` ties one outside conversation (a platform, its own id of the conversation, and the
  addresses of the people in it) to the place you call it at. `channels.read` lists the threads bound here, the
  deliveries of a turn, the deliveries that rest in one state, and what an installed platform can carry.
- `channels.send` sends one word of the vocabulary (`send`, `reply`, `react`, `edit`, `retract` and the others a
  platform lists) about one turn into a thread. Name the thread's contacts, exactly, as the recipients of the call:
  any other list is refused. A reply, an edit and a retraction name the turn they are about; a reaction carries
  its mark. The person is asked before it leaves, every time, unless they said otherwise. A word the thread's
  platform does not carry is refused with the words it does carry. Who speaks in the thread is not yours to say:
  the identity pack answers it, and where no identity fits nothing is sent.
- Every send has one delivery row. It is `delivered` only when the service named the message; `failed` with the
  service's reason; `unknown` when no answer came. An unknown send is looked up, never sent again: if it stays
  unknown, tell the person and let them decide. A new send is a new message. Where a service took a send and its
  answer was lost, and the platform cannot find the message again, the person is asked: until they answer, the
  delivery rests `sending` (its look-up is asked again every `channels.lookup.after_ms`; no count and no age ends
  it); on "send again" one more request leaves, on "leave it" the delivery rests `unknown`.
- A send that left cannot be taken back here: there is no cancel and no undo window in this pack.
- Nothing comes in through this pack yet: it sends, and it does not receive.
