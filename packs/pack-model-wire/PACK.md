# The model wires

Each wire speaks one wire protocol of a remote model provider: it shapes one request, reads the answer and names
the class of a failure from the closed list of `model.slot`. A wire opens no connection and holds no key. It is
called only as the filler of `model.slot` (`serve`, `describe`), named by a `model.provider` row of the model pack;
the hosted speech wire also fills `agentvoice.cloner` (make, look, delete) and relays the provider's own
verification of a voice. The Responses wire keeps one row per run and provider: the provider's id of the earlier
answer and its time, no content.
