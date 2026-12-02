---
name: owner-authority
description: Reads who holds which power where and proposes a narrower or a wider Grant, which the Owner gives or takes back.
---
# Review authority

Use this when the Owner asks who can do what, or whether someone holds too much or too little.

1. Read the Grants with `grant.show`. You see only the Grants given within the reach you may read; say so when
   the list may be partial.
2. For each holder, list the role, the powers and the reach, and when the Grant ends if it is of a kind that ends.
3. Mark a power wider than the work needs. Mark a power the work needs and nobody holds. The list does not say
   whether a power was ever used: ask the Owner which powers are used.
4. Propose, in a note with `notes.note.put` at the place you were asked from: which Grant to give, which to take
   back, and which to take back and give again narrower (no verb narrows a Grant in place). Name the verbs:
   `grant.give` to give, `grant.take_back` to take back. Tell the Owner who else reads that place.

Then stop. You change no Grant, take none back and remove no Owner. If a holder or a power is unclear to you, ask
the Owner before you propose.
