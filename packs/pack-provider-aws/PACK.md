# provider.aws: machines at Amazon EC2

This pack fills the port `compute.rent` of the pack `compute` at one provider, AWS: `quote`, `up`, `down`, `look_up`,
`meter`. People order through `compute`; nobody calls these entries by hand.

It is not for use with a real account. AWS takes no request without a signature, and the core signs none yet. So this pack
works with a stand-in of AWS and nothing else: an account whose number is not a stand-in's (`acct-0001`) is
refused with `provider.aws.not_signed`, when it is connected and at each use, and so is a far side that does not say that it
is a stand-in.

An account is one account of AWS, by its number, in the one region its machines are made in. The pack holds the handle of
its login and never its value. AWS must answer with that number as the owner of every instance; an answer with another one is
refused (`provider.aws.wrong_account`).

What an instance costs is the Owner's copy of Amazon's price list, the Setting `provider.aws.classes`: instance type, then
region, then the size, the rates of an hour in millionths of a US dollar (on demand, Spot, and the volume), and when and
where they were read. A Spot instance is a class of its own (`c7i.2xlarge/spot`). Its rate is the most it may be charged and
goes with its create as `MaxPrice`; a Spot rate above the rate on demand is not offered.

How a box ends: Amazon ends no machine at a moment that goes with its create: a schedule made after it is a second
request, and may fail alone. The scheduler's own armed end stands alone, so such a box needs the Owner's yes for the account.
Its volume is deleted with it. A volume that was left behind all the same is shown by the meter, and can be deleted when no
instance holds it and it carries `oneiron-scratch`, which each create puts on its own volume, or when the ask names the row
that lets its data go.

Before an offer, before a create and with each page of the meter, two budgets the Owner makes at AWS are read:
`oneiron-gross` (before credits) and `oneiron-net` (after them). A cost that no credit covers (`compute.uncovered_cost`), or
a budget that is missing or set otherwise (`compute.partial_reading`), starts nothing new.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`. What stands at the provider without them
is not this vault's, and is never used nor deleted. One key makes one instance: a create leaves once and never again, and one
that AWS does not show stays in doubt. No pairing link is taken yet: an ask with one is refused (`compute.unsupported`).
