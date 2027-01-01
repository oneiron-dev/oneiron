# provider.modal: sandboxes at Modal, through a small control app in each workspace

This pack fills the port `compute.rent` of the pack `compute` at one provider, Modal: `quote`, `up`, `down`,
`look_up`, `meter`, `exec`, `exec_read`. People order through `compute`; nobody calls these entries by hand.

The login: one bearer token for each workspace's control app, bound to that app's address. The pack holds its handle
and never its value.

How a box ends: Modal ends a sandbox at the time it was made with (`timeout`), which goes with the create.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`. What stands at the provider without them
is not this vault's, and is never used nor deleted.

This build declares the pack and answers nothing yet: every entry refuses with `provider.modal.not_built`.
