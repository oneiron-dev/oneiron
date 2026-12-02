# offer

Words and skills for the offer of the owner's product: its price and tiers, its guarantee and trial, its paywall,
its positioning, and the offer section of the brief that the packs for ads and campaigns read.

This pack has no code. It writes nothing, runs nothing, sends nothing and holds no row. A price, a trial or a
paywall it helps to write is words in a note: no payment is set up, changed or taken by it. A payment is set up by
the owner through a payment connector.

## Its skills
- `offer-price-and-tiers`: set the price and the tiers of one product.
- `offer-guarantees-and-trials`: choose a guarantee and a trial, and what each costs when used.
- `offer-paywall`: decide what is open, what sits behind the paywall, and where it shows.
- `offer-positioning`: say who the product is for, against what, and why it wins there.
- `offer-brief-section`: write the offer section of a brief as one note of the project.

## What an agent that uses them needs
The skills read and write notes of the `notes` pack at the project's place. The agent needs, at that place:
`notes.note.find` and `notes.note.list` to read, and `notes.note.put` to write the brief. This pack asks for no
power itself; the owner gives these with the core's verb
`grant.give`.
