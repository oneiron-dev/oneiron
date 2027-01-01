# provider.aws: machines at Amazon EC2

This pack fills the port `compute.rent` of the pack `compute` at one provider, AWS: `quote`, `up`, `down`, `look_up`,
`meter`. People order through `compute`; nobody calls these entries by hand.

The login: an access key that signs each request. The core signs no request yet, so this pack reaches a stand-in of
AWS on this machine and nothing else. The pack holds its handle and never its value.

How a box ends: Amazon ends no machine at a moment that goes with its create: a schedule made after it is a second
request, and may fail alone.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`. What stands at the provider without them
is not this vault's, and is never used nor deleted.

This build declares the pack and answers nothing yet: every entry refuses with `provider.aws.not_built`.
