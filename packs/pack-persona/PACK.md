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

- The records a person keeps across a change of the model under them. An exchange (`persona.exchange.add`, or
  `persona.exchange.add_all` for the exchanges of a whole session in one call; `persona.exchange.list`) is what the
  owner asked, what the person said and the owner's next message: three references to turns of a landed document, with
  the model and the session. It holds no words; a read takes them from the document. Its signal (approved, corrected)
  is an Owner's word about the owner's next message; anyone else adds it unmarked. A case (`persona.case.propose`,
  `persona.case.accept`, `persona.case.strike`, `persona.case.list`) is one worked case: the situation first, then the
  tempting move, the call, the owner's words, why, and the rule as its last line. The owner's words are quotes: each
  must be a byte-for-byte part of the turn it names, or the call is refused (`persona.quote_not_verbatim`). Who makes a
  case live is the Setting `persona.case.accept_by`: by default any person who holds the accept. A ruling (`persona.ruling.add`, `persona.ruling.list`) is what the
  person was told, in the words it was said in, with the turn that holds them: written once; a later ruling names the
  one it stands in for; no verb changes one or takes one back. `persona.turn.list` gives the turns of a landed
  document with the references these verbs take.
- A person's book is theirs: an exchange and a ruling are written by the person they are of, or by an Owner; a case is
  proposed by anyone who holds the verb and waits, and is made live, or struck, by an Owner (or, where the Setting
  says `person`, stated by the person about themself).
- The kit: `persona.kit.compile` gives the text the next model is handed so that the person stays the same person: the
  facts the person holds about itself, the rulings that stand, the cases nearest the situation named, then exchanges,
  the approved ones first. It writes the rows' own words under four headings and nothing else, cuts whole rows to
  the room, and answers `kit`, the fingerprint of every row served: the same rows give the same text and the same
  `kit`, whichever model reads it. A case that waits and a corrected exchange are never in it.
- The seat: the models a person is admitted on. A change of the model under a person is one act,
  `persona.seat.admit`, and an Owner makes it. An admit that names no verdict goes through and its receipt says so. One
  that names a verdict of the experiment loop is refused (`persona.seat_needs_verdict`) unless it is of this person's
  seat, for this model and kit, compared with the seat in use now, and says better; with the risky Setting
  `persona.seat.admit_without_verdict` off every admit needs one. `persona.seat.propose` writes a candidate (a model, the offer it is asked at, the role that binds the offer)
  and admits nothing; it may name a choice of a kit (how many cases and exchanges, what room), and the same model
  with another choice is another candidate, so a campaign can tune the kit for one model without changing a word of
  the person's records; `persona.seat.thing` gives what a campaign of the experiment loop is opened with;
  `persona.seat.list` gives the seats, the oldest first. This pack fills the experiment loop's target for a seat: a
  candidate is a proposed version, and a run asks one probe at the candidate's offer with the kit compiled for it.
- The probes: `persona.probe.add` and `persona.probe.list` are an Owner's. A probe is a question with the lines an
  answer must hold and must not hold. It is held out of the casebook: a question that is a case is refused
  (`persona.probe_is_a_case`), and no kit holds a probe. Cut the probes as a sealed cohort of the experiment loop.
- The comparator: `persona.answer.check` is told the model a receipt names for an act of a person. A model the
  person is not admitted on is an unadmitted answer: it is marked once (`persona.unadmitted.list` gives the marks)
  and the check's receipt says so; nothing is held and the person goes on.

It changes how an agent speaks, never what it may read.
