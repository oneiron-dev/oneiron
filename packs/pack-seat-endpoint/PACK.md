# seatendpoint

A seat of `dispatch.seat`: an agent this vault does not host, reached at a model endpoint the Owner configured in
`model-routing` (a provider row, a model row and an offer row, the offer bound to the role `seat_endpoint`). One try of
the agent is ONE attempt at the one offer its definition names first in `models`. A free or plan offer goes to
`model.attempt.free.unkept`, an available pay-per-use offer to `model.attempt.paid.unkept`. The latter asks to hold
one micro-USD, the smallest positive hold, since the offer supplies no quote. If the hub reports
`model.paid_not_carried`, the seat passes that word on without trying another route. What comes back is data: it is handed
to `agent-dispatch` as the try's exhaust; the seat runs no program and calls no verb for the agent. A failed answer hands
on only its class's word, never the provider's own text.

A definition that names a persona hole is sent the kit of its agent (`persona.kit.compile`) as a second system part of
that one request, so the agent answers as the same person at whatever endpoint it sits. If the compiler is not
installed or unavailable here, or its kit serves no row, the try runs without its person and its receipt says so
(`seatendpoint.answered_without_person`). Other refusals and holds stop the try before anything is sent.
The seat tells the compiler where the request goes. An offer whose locality is not shown is treated as hosted.

The seat holds the core's power `read` for `persona.kit.compile` ALONE: the kit runs inside the try and is shown a row
only where every holder on the way may read. The seat's own body reads no row.

Today an Owner must not bind an agent's offer under any other role (`chat` or another): every walk of that role would
hand ordinary calls to the agent's endpoint. model-routing's mark of an offer for outside agents is coming
(`// NAMES-GAP[model-routing]`).
