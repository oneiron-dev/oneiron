# offer

Words and skills for the offer of the owner's product: its price and tiers, its guarantee and trial, its paywall,
its positioning, and one note that gathers them for whoever plans ads and campaigns.

This pack has no code. It writes nothing, runs nothing, sends nothing and holds no row. A price, a trial or a
paywall it helps to write is words in a note: no payment is set up, changed or taken by it. A payment is set up by
the owner through a payment connector.

## Its skills
- `offer-price-and-tiers`: set the price and the tiers of one product.
- `offer-guarantees-and-trials`: choose a guarantee and a trial, and what each costs when used.
- `offer-paywall`: decide what is open, what sits behind the paywall, and where it shows.
- `offer-positioning`: say who the product is for, against what, and why it wins there.
- `offer-brief-section`: gather the offer of one product in one ordinary note of the project.

## What the skills write today
An ordinary note of the `notes` pack, put with `notes.note.put`. It is not a brief: `notes` has no kind for a
brief yet, and this pack makes none. This is a temporary way: when `notes` has a brief, the skill writes that.

## What an agent that uses them needs
The skills read and write notes of the `notes` pack at the project's place. This pack asks for no power itself;
the owner gives the agent these, at that place, with the core's verb `grant.give`:
- `notes.note.find` and `notes.note.list`, to call the reads;
- `memory.read`, the sight: without it the reads are let through and show no note. It is not needed where the
  notes of that place are already shown to the agent;
- `notes.note.put`, to write the note.
