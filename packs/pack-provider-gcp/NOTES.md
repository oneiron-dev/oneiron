# pack-provider-gcp: notes

State: the declaration, the names and the table of requests are pinned; every body answers `provider.gcp.not_built`.

- No row of a box is kept here. What was asked and not told yet has a row, so that the word on it finds what it was
  about.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- This pack and `rented.gce` of `pack-rented-machine-providers` stand side by side: the labels differ
  (`oneiron-lease` here, `oneiron-key` there), so neither takes up a machine of the other.
- Nothing here can link a project to a billing account: no such request is in the table.
- The cost messages of Pub/Sub are taken by the job `provider.gcp.collect`, never by the meter: a pull changes what
  the next one gives, so it is no read.
- Moments (RFC 3339) are read and written by `forms_compute::kit::moment`: this crate needs no clock crate of its own.
