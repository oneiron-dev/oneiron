# app: the server side of an agent-made page

An agent builds a page or a small app; its files are published through `artifacts`. This pack is the other half: a
server side for one artifact, off until a person turns it on (`app.enable`), the handler run as a guest through the
core's runner port when a request comes (`app.handle`), and the state the app keeps (`app.state`, keys and values).

- `app.enable` / `app.disable` (power `app.enable`, the brief's `app.admin`): turn the server side of one artifact on or
  off. An enable while it is on is refused `app.backend_on`: disable first. Off keeps the handler; an enable with no
  handler turns the same one on again.
- `app.handle`: one request to the app; the guest sees no credential of the vault and no cookie of the host. A private
  app (every app until the pointer's tiers are built) answers its artifact's owner alone. A retry of the same call
  gets empty output, not the response: the response is not kept; send a new request.
- `app.state.read`, `app.state.clear` (power `app.enable`, the brief's `app.admin`): the app's own state. The handler
  reads, writes and compares-and-sets it through its imports.
- Errors: `app.no_backend` (no server side, it is off, or the app does not answer you), `app.backend_on`,
  `app.handler_failed`, `app.state_changed` (a compare-and-set that lost).
