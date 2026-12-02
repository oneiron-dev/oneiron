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

It changes how an agent speaks, never what it may read.
