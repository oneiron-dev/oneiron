# app: the server side of an agent-made page

An agent builds a page or a small app; its files are published through `artifacts`. This pack is the other half: a
server side for one artifact, off until a person turns it on (`app.enable`), the handler run as a guest through the
core's runner port when a request comes (`app.handle`), and the state the app keeps (`app.state`, keys and values).

- `app.enable` / `app.disable` (power `app.enable`, the brief's `app.admin`): turn the server side of one artifact on or off.
- `app.handle`: one request to the app; the guest sees no credential of the vault and no cookie of the host.
- `app.state.read`, `app.state.compare_and_set`, `app.state.clear` (power `app.enable`, the brief's `app.admin`): the app's own state.
- Errors: `app.no_backend` (no server side, or it is off), `app.handler_failed`, `app.state_changed` (a
  compare-and-set that lost).
