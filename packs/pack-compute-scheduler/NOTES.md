# pack-compute-scheduler: notes

State: the declaration, the names and the forms are whole and pinned; every body answers `compute.not_built`.

- NO BALANCE IN A ROW. A bucket names a line of the core; what is left is worked out from the line and the provider's
  readings each time. `ledger` holds the arithmetic and no row holds its result.
- FOUR PAID VERBS, ONE UNIT EACH. The core compares the unit of a hold with the unit the verb declares, by name, so a
  verb that took its unit from the input could not be declared. Two amounts in two units are never compared.
- THE YES. The row of the Owner's one yes is `compute.cash_yes` and the phase that waits for it is `AwaitYes`.
- `compute.lease.expire` is of the class of deleting items and runs with nobody there to ask: it passes only under a
  row of the Owner's for this pack alone on that class. Without that row it is held, and the box costs until its end.
- The order is `gpu`'s on an owned machine. This pack asks that pack's own verbs (`crate::gpu`) and fills none of its
  ports. The Grant for them is asked at the install.
- `compute.rent.warm_claim` and `.snapshot` are offered and no pack in the tree fills them yet.
- The words of a blocked candidate that are a provider's own stand in that provider's pack.
