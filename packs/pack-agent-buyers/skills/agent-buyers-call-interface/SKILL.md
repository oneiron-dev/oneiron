---
name: agent-buyers-call-interface
description: Plans how an AI agent calls the owner's product, its actions with their inputs, answers, errors, limits and sign-in, and keeps the plan as a note of the project.
version: 0.1.0
allowed-tools: ["notes.note.find", "notes.note.list", "notes.note.put"]
---
# How an agent calls the product

The plan says what an agent may do with the product, and how, so that the owner can build it and the description
for agents can point to it.

1. List what a person does with the product today. Each is an action an agent may want. Mark the actions that
   need a person's yes every time: a payment, a deletion, a message sent to other people.
2. For each action write: a name (a verb and an object); each input with its type and its bounds; the answer;
   each error, with what the agent should do next (try again later, ask its user, stop); and whether a repeat of the
   same call is safe, and how the agent makes it safe (a key of its own sent with each call).
3. Sign-in: how an agent shows whom it acts for. Prefer the user's own sign-in, handed to the agent by the user,
   naming only the actions the task needs, and that the user can take back. Write what an agent may do with no
   sign-in; when unsure, less.
4. Limits: how many calls, how large, how often. Each limit is a default with its reason in one line, and the plan
   says what the agent is answered when it passes one.
5. Say what the product records of an agent's calls, and for how long.
6. Put the plan as one note with notes.note.put at the project's place. Answer with the note's id.

This skill builds, opens and serves nothing: the interface is built by the owner, in the product. Where a step
needs the owner's choice (what an agent may do without a person, what is free), write the choices and stop: the
owner decides. You need the power notes.note.put at the project's place; the owner gives it through the core's
verb grant.give. If the put is refused or waits for the owner's word, stop and tell the owner.
