---
name: agent-buyers-product-description
description: Writes one description of the owner's product for AI agents that act for their users, saying what it does, for whom, what it costs and how it is called and paid, kept as a note of the project.
version: 0.1.0
allowed-tools: ["notes.note.find", "notes.note.list", "notes.note.put"]
---
# A description of the product for agents

An agent that acts for its user reads this description to decide whether the product fits the task, what it will
cost, and how to use it. It takes every word literally. This is not a page for people and not a page for search
engines.

1. Find what is already written for the product in the project's notes: the offer (price, tiers, trial), the plan
   of its calls, the plan of its payment. A part that is missing: use its skill first, or write "not decided".
2. Write the description in plain sentences, in this order:
   - what the product does, in one sentence, and the tasks an agent would use it for;
   - what it does not do, so that an agent stops instead of guessing;
   - who may use it, and what an agent needs first (an account of its user, a sign-in);
   - each price as a number with its currency and its period, and what is free;
   - how it is called: the address of its interface for agents and its actions, from the plan of its calls;
   - how an agent pays, from the plan of its payment;
   - the terms the agent's user agrees to, as the address of the owner's own terms;
   - where a person can be reached when an agent cannot go on.
3. Say only what the product does today. A planned feature is marked as planned, with no date unless the owner
   gave one.
4. Write no name of a person, no account, no key, no private address and nothing about a buyer.
5. Put it as one note with notes.note.put at the project's place. Answer with the note's id; the text is read from
   the note. A later change is a new note that says which note it follows.

This skill publishes nothing. Putting the description on the owner's site, or serving it to agents, is the
owner's own act, outside this pack. You need the power notes.note.put at the project's place; the owner gives it
through the core's verb grant.give. If the put is refused or waits for the owner's word, stop and tell the owner;
do not try another way.
