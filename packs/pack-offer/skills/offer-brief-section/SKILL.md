---
name: offer-brief-section
description: Writes the offer section of a brief as one note of the project, from the price, tiers, guarantee, trial, paywall and positioning already written.
version: 0.1.0
allowed-tools: ["notes.note.find", "notes.note.list", "notes.note.put"]
---
# The offer section of a brief

The brief is a note of the project, written with the verb notes.note.put at the project's place. The packs that
plan ads and campaigns read it there. Write it once; a later change is a new note that says which note it
follows.

1. Find what is already written for the product: positioning, price and tiers, guarantee and trial, paywall. A
   part that is missing: use its skill first, or write "not decided" for it.
2. Write the section under the heading "Offer", in this order: for whom and instead of what; each tier with its
   name and price; the guarantee; the trial; what is open and what is behind the paywall.
3. Every price is a number with its currency and its period. Every guess stays marked as a guess.
4. Write no name of a person, no account, no address and nothing private about a buyer.
5. Put it as one note with notes.note.put. Answer with the note's id; the text is read from the note.

You need the power notes.note.put at the project's place; the owner gives it through the core's grant verb. If
the put is refused or waits for his word, stop and tell him; do not try another way.
