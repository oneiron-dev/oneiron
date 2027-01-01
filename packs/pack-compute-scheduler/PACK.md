# compute: a place to run, paid from credit first

One order says what a piece of work needs: threads, memory, devices, a fence, a network, the class of its data and the
moment it must end. The pack finds where it runs. An owned machine comes first, then credit that would end unused,
then other credit, and never cash by itself.

What you can ask:
- `compute.plan`: where it would run now, what is blocked and why, and what it could cost. It places nothing.
- `compute.order.submit`, `.status`, `.cancel`: an order, by a key of your own; the same key is the same order.
- `compute.leases.list`, `compute.lease.read`: what is rented, and how it stands.
- `compute.lease.done`: say that a box is finished with. It is deleted soon after; `compute.lease.undo_done` takes the
  word back until then. Say it as soon as you are done: a box nobody ends costs until its end.
- `compute.credits.status`: what each bucket of credit has left for you, and until when.

Cash is the Owner's alone. When nothing free fits, the plan shows what cash would buy. An agent that was given the one
power to ask may ask for ONE exact offer (`compute.cash.request`); nothing is held and nothing is paid. The Owner reads
what it is and why nothing free fits (`compute.cash.explain`), says yes once, and pays in an act of their own. A
cheaper offer is another offer, and is asked again.

The pack is off until the Owner sets `compute.enabled`, names the providers in `compute.providers.allowed`, and enrols
an account, a bucket and its bounds. `compute.setup.draft` writes those steps out and does none of them.

It deletes only what it made: a box at its end, and a scratch volume nobody uses when the Owner set a time for that.
A volume that is not scratch, and a thing at a provider that no row knows, is the Owner's to delete.
