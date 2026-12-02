# identity: which outside address or number speaks for whom

Use this pack to learn which address speaks on a thread, and to get, bind, rotate or release an address.

- `identity.select`: before a send, ask which address speaks on this thread at this platform. The thread's passport
  wins; else the rule rows pick a face for what the thread is about and the live address of that face is given.
  When none fits the answer is `identity.none_fits`: do not send under another address.
- `identity.pin`: at the first send on a thread, write its passport. It never changes a passport that stands;
  `identity.repin` is the owner's change.
- `identity.bind` and `identity.unbind`: an account a person already has, under a login they gave.
- `identity.request`, `identity.rotate`, `identity.release`: an address of the vault's own, for an agent, through
  the pack that provides that kind of address. A request and a rotate are sends with no way back: asked by an agent
  or a member, they wait for the Owner's yes. A released address is held back from everyone else for
  `identity.release.hold`. A person's own account is bound (`identity.bind`), never requested.
- `identity.read`: the addresses of a place, one address with its standing, its signals, a thread's passport, and
  who is handed what arrives at an address.

An identity is a mask: it gives no power. The Grant is the person's.
