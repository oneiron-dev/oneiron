# persona

Puts a subject into words for one reader.

- The standing block: what an agent holds about itself in a world. An agent proposes a claim about itself with
  `persona.standing.propose`; it waits until a person accepts it with `persona.standing.accept`. An Owner or Admin
  writes one with `persona.standing.set`; it is live at once. `persona.standing.compile` gives the block to its own
  agent at the world of the call, whole claims cut to the room kept for it.
- How a person wants to be spoken to: language, register, formality and style. A person's own word lands as stated
  (`persona.expression.set`); what an agent notices while it talks with that person lands as observed, and waits when
  it differs from the person's word; a style inferred from measured corrections is a proposal
  (`persona.expression.propose`). The person accepts a value that waits with `persona.expression.accept`. What a
  person stated stands over what was observed, and that over what was inferred; then the later one.
  `persona.expression.retract` takes a value back and the value before stands again. `persona.expression.get` gives
  the values that stand.
- A card of a person: `persona.snapshot.preview` shows its rows with their sources and a stamp;
  `persona.snapshot.export` keeps a copy bound to that stamp, and a changed source means a new preview;
  `persona.snapshot.get` renders a kept card with its refs and without them.

- The records a person keeps across a change of the model under them. An exchange (`persona.exchange.add`,
  `persona.exchange.list`) is what the owner asked, what the person said and the owner's next message: three
  references to turns of a landed document, with the model and the session. It holds no words; a read takes them from
  the document. A case (`persona.case.propose`, `persona.case.accept`, `persona.case.strike`, `persona.case.list`) is
  one worked case: the situation first, then the tempting move, the call, the owner's words, why, and the rule as its
  last line. The owner's words are quotes: each must be a byte-for-byte part of the turn it names, or the call is
  refused (`persona.quote_not_verbatim`). Who makes a case live is the Setting `persona.case.accept_by`. A ruling
  (`persona.ruling.add`, `persona.ruling.list`) is what the person was told, in the words it was said in: written
  once; a later ruling names the one it stands in for; no verb changes one or takes one back.
  `persona.turn.list` gives the turns of a landed document with the references these verbs take.

It changes how an agent speaks, never what it may read.
