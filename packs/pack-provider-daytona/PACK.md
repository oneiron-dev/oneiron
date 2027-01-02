# provider.daytona: sandboxes at Daytona

This pack fills the port `compute.rent` of the pack `compute` at one provider, Daytona: `quote`, `up`, `down`,
`look_up`, `meter`, `exec`, `exec_read`. People order through `compute`; nobody calls these entries by hand.

The Owner names an organization and the kept key that reads it with `provider.daytona.account.bind`, and lets it go with
`provider.daytona.account.unbind` once no box of it can still stand. One account is one organization and one key, sent
as a bearer token to the three hosts of Daytona. The pack holds the key's handle and never its value. A key that turns
out to be of another organization reads and makes nothing.

How a box ends: Daytona ends no sandbox at a moment of ours: it stops one that nobody touched from outside for 15
minutes, and deletes a stopped one at once. The scheduler's own armed end stands beside it, and the offer's maximum
covers the whole idle time and, for a delete that comes late, a day of the stopped box's disk. A process that runs inside is no touch: a run that nobody touches is stopped
after 15 minutes. A `stop` here also deletes, and everything on the box's disk goes with it.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`, and is shown to nobody (`public: false`).
What stands at the provider without the labels is not this vault's, and is never used nor deleted.

One key makes one box: a create leaves once and never again, whatever became of it. A box is called gone only when a
whole listing does not show it; of a create that nobody can confirm the answer stays that nobody can tell.

Not done here: `exec` and `exec_read` refuse with `compute.unsupported`, no volume and no snapshot is made, and nothing
is paid in cash.
