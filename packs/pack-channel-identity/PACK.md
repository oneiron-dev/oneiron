# identity: which outside address or number speaks for whom

Use this pack to learn which address speaks on a thread, and to get, bind or release an address.

- `identity.select`: before a send, ask which address speaks on this thread at this platform. The thread's passport
  wins; else the rule rows pick a face for what the thread is about and the live address of that face is given.
  When none fits the answer is `identity.none_fits`: do not send under another address.
  The call's frame names the place the thread's row sits at; another place is refused. With no relationship
  named, only the thread's passport answers.
- `identity.pin`: at the first send on a thread, write its passport. It never changes a passport that stands;
  `identity.repin` is the owner's change.
- `identity.bind` and `identity.unbind`: an account a person already has, under a login they gave.
- `identity.request`, `identity.release`: an address of the vault's own, for an agent, through the pack that
  provides that kind of address. A request reserves the address first (`identity.reserve`), writes that its make is asked
  (`identity.make.open`), then asks its one make (`identity.make`); it is a send with no way back and waits for the Owner's yes when an agent asks. A
  reservation whose make was never opened is given up with `identity.withdraw`; one whose make was opened is given
  up only when its provider proves that it holds nothing. Name
  the whole address, or the domain alone for a provider that derives the local part. A new address for the same
  agent is a new request; the old one is released by a call of its own. A released address is held back from
  everyone else for `identity.release.hold`, and a release is one-way. A person's own account is bound
  (`identity.bind`), never requested. A provider that names a price is not asked yet.
- `identity.read.own`: your own addresses, one of them with its standing, its signals, a thread's passport, and who
  is handed what arrives at an address of yours. `identity.read` (an admin's) gives every address of the place.
  An address shown as `Unresolved` waits for its provider to say what became of its make; `NotMade` is over.

An identity is a mask: it gives no power. The Grant is the person's.
