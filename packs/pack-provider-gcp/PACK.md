# provider.gcp: machines at Google Compute Engine

This pack fills the port `compute.rent` of the pack `compute` at one provider, Google Cloud: `quote`, `up`, `down`,
`look_up`, `meter`. People order through `compute`; nobody calls these entries by hand.

The login: an OAuth login that renews itself by its client. A service account key that signs its own token waits for
need G5. The pack holds its handle and never its value.

How a box ends: Google deletes the machine at the end of its run (`maxRunDuration` with `instanceTerminationAction:
DELETE`), its disk with it; both go with the create.

Everything it makes carries two labels, `oneiron-vault` and `oneiron-lease`. What stands at the provider without them
is not this vault's, and is never used nor deleted.

What a machine costs is the Owner's copy of Google's price list, the Setting `provider.gcp.classes`: class, then region,
then the zone, the size, the rates of an hour in US dollars, in yen or in both, and when and where they were read. An
offer's maximum is its start, its run, its disk and its end, each rounded up. No currency is turned into another: a class
with no rate in the currency asked for is not offered.

An account is one project on one billing account, with what its credit pays for. `gcp_free_trial` pays for no device,
nothing Google may take back, and only for small machines of three families in a region marked as covered; `gcp_credit`
pays for whatever is listed.

Before an offer, before a create and with each page of the meter, Google is asked for the project's billing. Billing that
is off (`compute.billing_off`) ends everything. Another billing account (`provider.gcp.billing_account_changed`), or
a cost that no credit covers (`compute.uncovered_cost`), starts nothing new. Nothing here can change a project's
billing.

The costs come from two budgets the Owner makes at Google, `oneiron-readout` (before credits) and `oneiron-stop` (after
them). Both tell one Pub/Sub topic, and the project has one subscription of it, `oneiron-budgets`. The job
`provider.gcp.collect` takes the messages, keeps the last figure of each budget for the billing account the message names,
and acknowledges only what it kept. A budget's amount is a bound and no credit: what was granted and what is left is not
known here, and no offer is said to be free of cash.

One key makes one machine: a create leaves once and never again. That a machine or a disk is gone, or was taken back by
Google, is said only on Google's own word about that very thing. A create that Google does not show stays in doubt.

A disk is deleted only when nothing holds it and it carries `oneiron-scratch`, which each create puts on its own disk, or
when the ask names the row that lets its data go. No pairing link is taken yet: an ask with one is refused
(`compute.unsupported`).
