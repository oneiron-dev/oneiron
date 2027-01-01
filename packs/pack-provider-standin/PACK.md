# provider.standin: boxes that do not exist, at a service the tests start on this machine

This pack fills the port `compute.rent` of the pack `compute` at one provider, the stand-in: `quote`, `up`, `down`,
`look_up`, `meter`, `exec`, `exec_read`. People order through `compute`; nobody calls these entries by hand.

The login: a key the tests make up, sent as a bearer token. The pack holds its handle and never its value.

How a box ends: The stand-in ends a box at the time it was made with.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`. What stands at the provider without them
is not this vault's, and is never used nor deleted.

One key makes one box: a create leaves once and never again, whatever became of it. That a box is gone, or was never
made, is said only when the stand-in says so; until then the answer is that nobody can tell.
