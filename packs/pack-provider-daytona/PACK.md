# provider.daytona: sandboxes at Daytona

This pack fills the port `compute.rent` of the pack `compute` at one provider, Daytona: `quote`, `up`, `down`,
`look_up`, `meter`, `exec`, `exec_read`. People order through `compute`; nobody calls these entries by hand.

The login: one API key for each organization, sent as a bearer token to the three hosts of Daytona. The pack holds its
handle and never its value.

How a box ends: Daytona ends no sandbox at a moment of ours: it stops an idle one and deletes a stopped one at once.
The scheduler's own armed end stands beside it, and the offer's maximum covers the whole idle time and the disk.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`. What stands at the provider without them
is not this vault's, and is never used nor deleted.

This build declares the pack and answers nothing yet: every entry refuses with `provider.daytona.not_built`.
