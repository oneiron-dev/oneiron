# agent-buyers

Words and skills that help the owner make the product usable and payable by AI agents that act for their own
users: what an agent reads to understand the product, how it calls it, how it pays for it, and how the product
looks to an agent that meets it for the first time.

This pack has no code. It writes nothing, runs nothing, sends nothing, publishes nothing and holds no row. A
description or a plan it helps to write is words in a note. No payment is set up, offered or taken by it. It
screens no buyer and polices no one: the payment skill writes the terms of a payment provider or network as
defaults, each with its reason.

## Its skills
- `agent-buyers-product-description`: write one description of the product for AI agents, kept as a note.
- `agent-buyers-call-interface`: plan how an agent calls the product (actions, inputs, answers, errors, sign-in),
  kept as a note.
- `agent-buyers-payment-plan`: plan how an agent pays for its user (who pays, by which means, within which limits),
  kept as a note; it sets up no payment.
- `agent-buyers-readiness-check`: check the product as an agent sees it, from its public pages and its description,
  kept as a note.

## What an agent that uses them needs
The skills read and write notes of the `notes` pack at the project's place: `notes.note.find` and
`notes.note.list` to read, `notes.note.put` to write. The readiness check also names `web.fetch` of the pack
`web-access` to read pages. This pack asks for no power itself; the owner gives these through the core's verb
`grant.give`.

## Not in this pack
Serving the description to agents, an interface of the product for agents, and a payment taken from an agent are
not built in this pack.
