# The model wires

Each wire speaks one wire protocol of a remote model provider: it shapes one request, reads the answer and names
the class of a failure from the closed list of `model.slot`. A wire opens no connection and holds no key. It is
called only as the filler of `model.slot` (`serve`, `describe`), named by a `model.provider` row of the model pack;
the hosted speech wire also declares the entries of `agentvoice.cloner` (make, look, delete).

The cloner's make and delete leave at the commit: the make answers "making" with no id
(the look finds the voice later), and a delete answers `deleted: false`, which the offering pack reads as not known
yet. When the core tells how the request ended, the wire tells the offering pack: a make done with the provider's
voice id or not done with the word, a delete done or not done; an end nobody could confirm is told as nothing.
The Responses wire declares one row per run and provider (the provider's id of the earlier answer and its time,
no content) and writes none: the port's request carries no id of the run.

## Responses: provider retention

Responses requests send `store: false` by default. Use `models.responses_store` with
`setting.read` or `setting.set` at the door. Both refer to one risky Vault setting,
`wire_responses.store_at_provider`. While it is risky, only the Owner or someone with
an Owner Grant naming that key can change it.

Turning it on sends `store: true`. The provider may retain responses under its own terms,
allowing a conversation to resume by response id. Reconnecting a socket only restores the
connection; it does not enable retention. Turning the setting off changes future requests.
It does not delete responses already stored at the provider.
