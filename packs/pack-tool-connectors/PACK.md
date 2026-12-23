# tools: tools that somebody else declares

A tool server, an API with a description file or a typed module of a platform is registered as a SERVER. Each of its
tools is resolved and screened on its own: a clean tool waits for the Owner's yes on a slate; a tool whose text
tries to steer its reader is kept out as `flagged` and its text is shown to nobody until the Owner admits it by its
hash.

- `tools.catalog` lists the servers and tools shown at this place, with each tool's hash, class and state.
- `tools.describe` gives one tool's arguments as a TypeScript type.
- Call a tool with the verb of its class: `tools.call.read`, `tools.call.write`, `tools.call.send` (a write that
  reaches a person or the public outside the vault, or whose server did not say) or `tools.call.destructive`. Name
  the tool's hash from the catalog: a call planned against an older hash is refused with the current one.
- NOT CALLED YET, each refused with a word that says what it waits for: a tool whose slate row does not say "always
  allow" (`tools.mode_not_honoured`); a tool whose data ceiling is below `Header`
  (`tools.ceiling_not_enforced`); every write, send and destructive call (`tools.outcome_not_taken`). Today only a
  read of a tool that takes a header argument is made.
- A destructive tool shows what it would do first; it runs on a call that says `explicit`.
- A server is called only after its probes passed or the Owner attested it.
- A server's listing is read to its last page and each text of it whole, until the Owner names a most of either in
  `tools.mcp.bounds` (`list_pages`, `screen_text_bytes`).
- A bound event type (`tools.events.bind`) is polled every five minutes: `tools.events.every_ms`, where 0 polls nothing.
- A `2026-07-28` MCP tool server is registered directly by the Owner after live `server/discover` confirms the pin.
  Each `tools.call.read` sends one stateless POST without pre-call discovery, refusing version errors and mid-call
  server asks without storing or releasing anything. Protocol drift detected during registration or refresh commits a
  disabled hold; `tools.mcp.status` shows redacted live or held status to the Owner.
- The July local writer (`tools.ask.call`) sends one stateless read POST and intercepts `InputRequiredResult`
  before tool content, resolving and screening every form schema and foreign field with the Owner patterns and core
  secret scan, quarantining the batch as inert foreign data in a private server-child row, and returning only an
  opaque pending or flagged notice. Direct human Owner `tools.ask.read` and `tools.ask.admit` review and lift
  flagged batches by exact digest and standing bindings with zero outgoing calls.
- The screen looks for the phrases of two lists, `phrases/hidden_instructions.txt` and `phrases/parameter_injection.txt`.
  Only an Owner changes what they say in this vault (`documents.edit` with `file`: pack `tools` and the path): what
  anyone else writes, and what an upgrade of the pack brings, waits until an Owner accepts it.
