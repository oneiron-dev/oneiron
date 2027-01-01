# provider.agent37: instances at Agent37

This pack fills the port `compute.rent` of the pack `compute` at one provider, Agent37: `quote`, `up`, `down`,
`look_up`, `meter`. People order through `compute`; nobody calls these entries by hand.

The login: one API key for each workspace, sent as a bearer token to `api.agent37.com`. The second host takes the same
key in another header (`X-Agent37-Key`) and needs a binding of its own once a command is run there. The pack holds its
handle and never its value.

How a box ends: Agent37 ends no instance at a moment of ours. `auto_delete_seconds` deletes an instance that has been
asleep or stopped for that long, an hour at the least, so the scheduler's own armed end stands beside it.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`. What stands at the provider without them
is not this vault's, and is never used nor deleted.

This build declares the pack and answers nothing yet: every entry refuses with `provider.agent37.not_built`.
