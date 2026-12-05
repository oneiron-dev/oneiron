# app: the server side of an agent-made page

An agent builds a page or a small app; its files are a pinned tree published through `artifacts`. This pack is the
other half: a server side for one artifact, off until a person turns it on (`app.enable`), the handler that the
tree's manifest `oneiron.backend.json` names run as a guest through the core's runner port when a request comes
(`app.handle`), and the state the app keeps (`app.state`, keys and values).

- `app.enable` / `app.disable` (power `app.enable`, the brief's `app.admin`): turn the server side of one artifact on or
  off. An enable pins the version of the tree the artifact's published pointer pins now, once its manifest names a
  handler in that tree (`{"handler": "<path>"}`); it takes no handler from you. An enable while it is on is refused
  `app.backend_on`: disable first. Off keeps the pinned version; an enable turns it on again at the version the
  pointer pins then.
- `app.handle`: one request to the app, answered only to a caller the artifact's published pointer admits
  (`artifacts.admits`); anyone else is answered `app.no_such_artifact`, as one not shown the artifact. Each request
  runs the handler of the tree the enable pinned; once no pointer pins that version, disable and enable again. The
  guest sees no credential of the vault and no cookie of the host. A retry of the same call gets empty output, not
  the response: the response is not kept; send a new request.
- `app.state.read`, `app.state.clear` (power `app.enable`, the brief's `app.admin`): the app's own state. The handler
  reads, writes and compares-and-sets it through its imports.
- Errors: `app.no_backend` (no server side, or it is off), `app.no_such_artifact`, `app.backend_on`,
  `app.manifest_unreadable` (the tree's manifest does not read or names no handler), `app.handler_failed`,
  `app.state_changed` (a compare-and-set that lost).
