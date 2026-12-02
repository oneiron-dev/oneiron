# rented.gce: boxes at Google Compute Engine for gpu-jobs

This pack fills the port `gpu.rent` of `gpu-jobs` at one provider, GCE. It quotes a class at a region from the rows of
`rented.gce.classes` (the quote names the ZONE the box is then made in), creates a box under the key gpu-jobs hands
it (a box's name and its create's request id are made from that key, so one key makes at most one box), finds it again
by that key, and deletes it when gpu-jobs asks. It keeps no row of a box: the box's state is gpu-jobs'. A box is this
vault's only when it carries two labels, the account's tag and the key's label; a box without them is reported as
`rented.gce.unknown_box` and is never adopted nor deleted. People place orders through gpu-jobs; nobody calls this
pack's entries by hand.

GCE's own terms, as defaults with their reasons (the pack refuses nothing for GCE's sake; GCE carries its own checks):
- Every box is asked with an end GCE enforces itself (`scheduling.terminationTime`, no later than the attempt's end),
  and that end STOPS the box and keeps its disk: a box whose output was not copied home keeps it for the kept time.
- A disk kept by a stop bills at the provider until the vault lets it go.
- A spot box (a class row with `spot`) may be stopped by GCE at any time; gpu-jobs then sees it taken away.
- A GPU machine type cannot move at GCE's maintenance: such a box stops at it (`onHostMaintenance: TERMINATE`).
- What may run on a box, in which regions, and the spot terms are GCE's terms of service, not a rule of this pack.

The login: a GCE account is a project and the handle of a kept login that renews itself at its issuer. The value is
never in this pack's hands. A service account key that signs its own token is not built (need G5).

A delete GCE failed is asked again: the look-up then answers gpu-jobs' word `gpu.rent_delete_failed`, and gpu-jobs
sends the next Down at once; a box GCE stopped is deleted with its boot disk. The sweep (every `rented.gce.sweep_every`)
lists every account's boxes under the vault's tag and reports them to gpu-jobs; an account it cannot list or report is
named in its answer with the refusal's word, and the sweep goes on to the next. The kept login of an account connected
BEFORE the sweep existed has no binding for `rented.gce.box.sweep`: connect that account again (with the login bound
for it) or the sweep cannot list it.
