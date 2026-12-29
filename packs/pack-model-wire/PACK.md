# The model wires

Each wire speaks one wire protocol of a remote model provider: it shapes one request, reads the answer and names
the class of a failure from the closed list of `model.slot`. A wire opens no connection and holds no key. It is
called only as the filler of `model.slot` (`serve`, `describe`), named by a `model.provider` row of the model pack;
the hosted speech wire also declares the entries of `agentvoice.cloner` (make, look, delete).

The slot waits for one provider answer. An embedding request carries a whole batch of text
parts, one vector per part. A named route selects its entry in `<pack>.servers` before the
provider-wide entry; the host, base and login must still match the selected endpoint.

System One takes one JSON text part (questions and shared state) and returns the JSON answer
as text. Supply images already within `wire_system_one.image_edge_max`. For ComfyUI, give the
`ComfyWorkflow` object as the provider's JSON options, keyed by the route's provider. Its
graph, prompt, width, height, optional params and references, and output_node describe the
workflow. The image call supplies the prompt, size, parameters and reference images. Both
servers require the route's bound login.

The cloner's make and delete leave at the commit: the make answers "making" with no id and
a delete answers `deleted: false` (not known yet). A failed operation is reported with its
failure word. An unconfirmed end keeps its pending request; it proves neither outcome.

## Responses: provider retention

Responses requests send `store: false` by default. Use `models.responses_store` with
`setting.read` or `setting.set` at the door. Both refer to one risky Vault setting,
`wire_responses.store_at_provider`. While it is risky, only the Owner or someone with
an Owner Grant naming that key can change it.

Turning it on sends `store: true`. The provider may retain responses under its own terms,
allowing a conversation to resume by response id. The wire saves the id, time and item
fingerprints, not the conversation. It sends only new items for an exact continuation on
the same run, route and model. Direct calls without a shared run are isolated by act.
Reconnecting a socket only restores the
connection; it does not enable retention. Turning the setting off changes future requests.
It does not delete responses already stored at the provider.
