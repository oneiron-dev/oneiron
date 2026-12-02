---
name: agent-buyers-payment-plan
description: Plans how an AI agent pays for the owner's product for its user, who pays, by which means, within which limits and with which receipt, and keeps the plan as a note; it sets up no payment.
version: 0.1.0
allowed-tools: ["notes.note.find", "notes.note.list", "notes.note.put"]
---
# How an agent pays

1. Read the offer of the product (price, tiers, trial) in the project's notes. If there is none, stop: write the
   offer first, or ask the owner.
2. Who pays: the agent's user with the user's own means; an account of the user's that the owner bills; or a
   balance bought ahead. Write each choice with what it costs the owner and the buyer.
3. By which means: a card or a bank payment through the owner's payment provider, an invoice, a balance, or a
   payment network made for agents. A provider's or a network's terms are written as defaults, each with its
   reason in one line. The owner chooses.
4. Limits: an agent pays only within what its user allowed, and the provider or the network holds that limit.
   Write what the product does when a payment would pass it: it tells the agent to ask its user. Screen no buyer:
   the provider and the network check their own users.
5. Receipts and refunds: what the agent and its user get after each payment, how a refund is asked for, and who is
   told.
6. A payment that failed, or whose result is not known: the agent asks for the payment's state and never pays
   again blindly.
7. Put the plan as one note with notes.note.put at the project's place. Answer with the note's id.

This skill sets up, offers and takes no payment, and holds no card, key or account. A payment is set up by the
owner through a payment connector, outside this pack. Where a step needs the owner's choice (a price, a provider,
a refund rule), write the choices and stop. You need the power notes.note.put at the project's place; the owner
gives it through the core's verb grant.give. If the put is refused or waits for the owner's word, stop and tell
the owner.
