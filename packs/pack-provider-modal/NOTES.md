# pack-provider-modal: notes

State: the declaration, the names and the table of requests are pinned; every body answers `provider.modal.not_built`.

- No row of a box is kept here. What was asked and not told yet has a row, so that the word on it finds what it was
  about.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- Modal has no HTTP interface to its sandboxes. `ctl/oneiron_ctl.py` is the app the Owner deploys to each workspace;
  the pack carries the file and compares its digest with what `GET /v1/version` says before it asks for anything.
- The app answers every path `501 not_built` in this build, `GET /v1/version` apart.
- The app itself runs in the workspace and costs: its seconds are a consumer of the bucket beside the sandboxes.
