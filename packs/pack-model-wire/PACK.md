# The model wires

Each wire speaks one wire protocol of a remote model provider: it shapes one request, reads the answer and names
the class of a failure from the closed list of `model.slot`. A wire opens no connection and holds no key. It is
called only as the filler of `model.slot` (`serve`, `describe`), named by a `model.provider` row of the model pack;
the hosted speech wire also declares the entries of `agentvoice.cloner` (make, look, delete).

Not carried yet: a request that reaches the send ends refused and nothing leaves, until the core hands a send's
answer back inside the act. The cloner's make and delete leave at the commit: the make answers "making" with no id
(the look finds the voice later), and a delete answers `deleted: false`, which the offering pack reads as not known
yet, never "the provider did not delete". A make the provider refuses after the commit leaves the offering pack's
pointer "making" until the Owner drops it (nothing sent): the wire does not tell the offering pack a make's or a
delete's end yet. The Responses
wire declares one row per run and provider (the provider's id of the earlier answer and its time, no content) and
writes none: the port's request carries no id of the run.
