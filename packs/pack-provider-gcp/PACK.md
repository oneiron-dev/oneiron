# provider.gcp: machines at Google Compute Engine

This pack fills the port `compute.rent` of the pack `compute` at one provider, Google Cloud: `quote`, `up`, `down`,
`look_up`, `meter`. People order through `compute`; nobody calls these entries by hand.

The login: an OAuth login that renews itself by its client. A service account key that signs its own token waits for
need G5. The pack holds its handle and never its value.

How a box ends: Google deletes the machine at the end of its run (`maxRunDuration` with `instanceTerminationAction:
DELETE`), its disk with it; both go with the create.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`. What stands at the provider without them
is not this vault's, and is never used nor deleted.

This build declares the pack and answers nothing yet: every entry refuses with `provider.gcp.not_built`.
