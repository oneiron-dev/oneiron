# provider.agent37: instances at Agent37

This pack fills the port `compute.rent` of the pack `compute` at one provider, Agent37: `quote`, `up`, `down`,
`look_up`, `meter`. People order through `compute`; nobody calls these entries by hand.

An account is one workspace with its one wallet. It holds two logins of the same key, because each of Agent37's hosts reads
it from another header: a bearer token for `api.agent37.com`, and `X-Agent37-Key` for `sandbox.agent37.app`. The pack holds
their handles and never their values. Nothing here runs a command in an instance yet, so the second login waits.

How a box ends: Agent37 ends no instance at a moment of ours. One on which nothing is done sleeps after 15 minutes and is
deleted after an hour asleep, and one that is kept busy is never ended by it, so the scheduler's own armed end stands beside
it. Such a box is for credit, never for cash.

Before an offer, and again before a create, Agent37 is asked for the wallet and for every instance. Nothing is made while
the wallet buys more credit by itself (`provider.agent37.auto_top_up_on`), while it owes (`provider.agent37.past_due`),
when Agent37 does not say plainly that it does neither, when what is left is not known or does not cover the most the box
may cost (`provider.agent37.balance_too_low`), or when the box does not fit beside the memory that is awake
(`compute.quota_exhausted`).

What a box costs is worked out from Agent37's published rates for a month of 730 hours: 0.80 US dollars for a vCPU, 0.70
for a GB of memory, 0.08 for a GB of disk. The type `vm` costs two and a half times as much for its vCPUs and memory, and
the same for its disk. An offer's maximum and its last moment hold the start, the run, and the 75 minutes a box takes
to end that nobody ends.

Both types are offered as `container`. Agent37 calls a `vm` a machine with a kernel of its own; until that is proved, an
ask for a microVM or for a machine of its own is refused.

One key makes one instance: a create leaves once and never again, and is found by its two labels, `oneiron-vault` and
`oneiron-lease`, or by the id it was answered with. One that Agent37 does not show stays in doubt. No pairing link is taken. What another create made is never used nor deleted.

`provider.agent37.template` names the template an instance starts from; empty, it is Agent37's own.
