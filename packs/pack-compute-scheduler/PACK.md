# compute: a place to run, paid from credit first

One order says what a piece of work needs: threads, memory, devices, a fence, a network, the class of its data and the
moment it must end. The pack finds where it runs. An owned machine comes first, then credit that would end unused,
then other credit, and never cash by itself.

An owned machine takes only work that asks for no fence (`Host`), names no image and no volume, and was ordered by the
Owner in person: nobody else's code runs there unfenced. Its order is one of the pack `gpu`, which alone gives out its own
machines.

What you can ask:
- `compute.plan`: where it would run now, what is blocked and why, and what it could cost. It places nothing.
- `compute.order.submit`, `.status`, `.cancel`: an order, by a key of your own; the same key is the same order.
- `compute.leases.list`, `compute.lease.read`: what is rented, and how it stands.
- `compute.lease.done`: say that a box is finished with. It is deleted soon after; `compute.lease.undo_done` takes the
  word back until then. Say it as soon as you are done: a box nobody ends costs until its end.
- `compute.credits.status`: which buckets of credit you may draw on, until when, and why one is shut. What is left in
  each is told to the Owner alone.
- `compute.volumes.audit`, `compute.providers.list`: what is stored, and what stands at each provider. The first is for
  the Owner.

Cash is the Owner's alone. When nothing free fits, the plan shows what cash would buy. An agent that was given the one
power to ask may ask for ONE exact offer (`compute.cash.request`); nothing is held and nothing is paid. The Owner reads
what it is and why nothing free fits (`compute.cash.explain`), says yes once, and pays in an act of their own. A
cheaper offer is another offer, and is asked again.

The pack is off until the Owner sets `compute.enabled`, names the providers in `compute.providers.allowed`, and enrols
an account, a bucket and its bounds. `compute.setup.draft` writes those steps out and does none of them.

When a provider asks for more than was held, or for what cannot be added up, nothing more is paid by itself: nothing new
starts on that balance, and the Owner is told. A create nobody can vouch for is looked up, and no other place is asked
for the same work until it surely never was.

It deletes only what it made: a box at its end, and a scratch volume nobody uses when the Owner set a time for that.
A volume that is not scratch, and a thing at a provider that no row knows, is the Owner's to delete.
