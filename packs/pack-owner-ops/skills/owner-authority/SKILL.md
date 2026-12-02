---
name: owner-authority
description: Reads who holds which power where and proposes a narrower or a wider Grant, which the Owner gives or takes back.
---
# Review authority

Use this when the Owner asks who can do what, or whether someone holds too much or too little.

1. Read the Grants at the place with `grant.grants`. You see only what your own Grant lets you read; say so when
   the list may be partial.
2. For each holder, list the powers and the place, and when the Grant ends if it ends.
3. Mark a power that was never used, or one wider than the work needs. Mark a power the work needs and nobody holds.
4. Propose, in a note with `notes.note.put`: which Grant to narrow, which to give, which to take back. Name the
   verbs: `grant.give` to give, `grant.take_back` to take back.

Then stop. You change no Grant and you take none back. An Owner is never removed through this skill. If a holder
or a power is unclear to you, ask the Owner before you propose.
