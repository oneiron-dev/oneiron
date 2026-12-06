# app: the server side of an agent-made page

An agent builds a page or a small app; its files are a pinned tree published through `artifacts`. This pack is the
other half: a server side for one artifact, off until a person turns it on (`app.enable`), the handler that the
tree's manifest `oneiron.backend.json` names run as a guest through the core's runner port when a request comes
(`app.handle`), and the state the app keeps (`app.state`, keys and values).

- `app.enable` / `app.disable` (power `app.enable`, the brief's `app.admin`): turn the server side of one artifact on or
  off. An enable pins the tree the artifact's published pointer pins now (its version, and the hashes of its manifest
  and of the handler the manifest names: `{"handler": "<path>"}`); it takes no handler from you. An enable while it is
  on is refused `app.backend_on`: disable first. Off keeps the pin; a disable of a server side that is off writes
  nothing and answers `changed: false`; an enable turns it on again at the tree published then. Neither verb has an
  undo: an enable pins the tree published now, not the one an earlier pin held.
- `app.handle`: one request to the app, answered only to a caller the artifact's published pointer admits
  (`artifacts.admits`); anyone else is answered `app.no_such_artifact`, as one not shown the artifact. Each request
  runs the handler of the tree the enable pinned, read at the published pointer, and only while that pointer still
  pins it: else `app.pin_not_published`; disable and enable again. The path is app-relative (`/` then URI path
  characters: no query, fragment, scheme or host; the query goes in `query`), and headers read as HTTP headers: else
  `app.input_unreadable`. The guest sees no credential of the vault and no cookie of the host. A retry of the same
  call gets empty output, not the response: the response is not kept; send a new request. A request has no undo.
- One machine serves an app's state until the core gives a single writer (G86): two machines serving the same app
  could each land the same compare-and-set.
- The pack must hold three read powers for `app.handle` and `app.enable`: `artifacts.admits`, `artifacts.tree.read`
  and `memory.read`. Without one, every request is answered `app.no_such_artifact`, as to a caller not admitted.
- `app.state.read`, `app.state.clear` (power `app.enable`, the brief's `app.admin`): the app's own state. The handler
  reads, writes and compares-and-sets it through its imports.
- Errors: `app.no_backend` (no server side, or it is off), `app.no_such_artifact`, `app.backend_on`,
  `app.manifest_unreadable` (the tree's manifest does not read or names no handler), `app.pin_not_published`,
  `app.input_unreadable`, `app.handler_failed`, `app.state_changed` (a compare-and-set that lost).
