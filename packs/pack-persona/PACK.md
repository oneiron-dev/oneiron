# persona

Puts a subject into words for one reader.

- The standing block: what an agent holds about itself in a world. An agent proposes a claim about itself with
  `persona.standing.propose`; it waits for a person's accept. An Owner or Admin writes one with `persona.standing.set`;
  it is live at once. `persona.standing.compile` gives the block for one agent at the world of the call, cut to the
  room kept for it.
- How a person wants to be spoken to: language, register, formality and style. A person's own word lands as stated
  (`persona.expression.set`); what an agent notices while it talks with that person lands as observed; a style
  inferred from measured corrections is a proposal (`persona.expression.propose`) that the person accepts. What a
  person stated stands over what was observed, and that over what was inferred; then the later one.
  `persona.expression.retract` brings the value before back. `persona.expression.get` gives the live values.
- A card of a person: `persona.snapshot.preview` shows its rows with their sources and a stamp; `persona.snapshot.export`
  keeps a copy bound to that stamp; a changed source means a new preview.

It changes how an agent speaks, never what it may read.
