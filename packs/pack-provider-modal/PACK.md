# provider.modal: sandboxes at Modal, through a small control app in each workspace

This pack fills the port `compute.rent` of the pack `compute` at one provider, Modal: `quote`, `up`, `down`,
`look_up`, `meter`, `exec`, `exec_read`. People order through `compute`; nobody calls these entries by hand.

The Owner deploys the pack's control app (`ctl/oneiron_ctl.py`) to a workspace, and then names the workspace and the
kept token its app takes with `provider.modal.account.bind`. `provider.modal.account.unbind` lets it go, and refuses
while a box of it may stand or a request of it has no end yet. One account is one workspace, one address and one token.
The pack holds the token's handle and never its value. Nothing is made through an app that is not the one this pack
carries, or that answers for another workspace: the create itself names the app it is for.

How a box ends: Modal ends a sandbox at the time it was made with (`timeout`), which goes with the create, and after
15 minutes in which nothing runs in it. The offer's maximum covers the start, the whole run and the end. A box keeps
nothing when it ends: a `stop` here is its end too. What must stay goes to a volume before that.

The fence of a box is a container, and no small machine of its own.

Volumes: a box may have new scratch volumes, each with the most it may grow to. Modal holds a volume to no size, so a
box whose volume holds more than that is ended. All volumes of a workspace, those asked for and not seen yet, and 16 GiB
beside them stay strictly under 2^40 bytes, or under the Owner's own cap where that is less. Exactly the cap is refused,
and so is every new volume while the size of one is not known. Only a scratch volume that this vault made is ever
deleted, by the id Modal gave it, once its box is proved to have ended.

Money: it is for a workspace that lives on its credits. Once Modal bills a workspace anything, its meter asks for the
end of every box on it, and nothing new is offered there. An order that pays cash is refused. What a box cost is read
from Modal's report and is final only when Modal says so: no time that passes makes it final.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`. What stands at the provider without them
is not this vault's, and is never used nor deleted. One key makes one box: a create leaves once and never again,
whatever became of it.

A command (`exec`) is a list of words and runs once. Its output, errors included, is read in stretches with `exec_read`
once it ended and while the box stands. A read starts nothing in the box.
