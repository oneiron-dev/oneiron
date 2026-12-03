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
- NOT CALLED YET, each refused with a word that says what it waits for: a tool accepted under "always ask" or "ask
  when unsure" (`tools.mode_not_honoured`); a tool whose data ceiling is below `Header`
  (`tools.ceiling_not_enforced`); every write, send and destructive call (`tools.outcome_not_taken`). Today only a
  read of a tool that takes a header argument is made.
- A destructive tool shows what it would do first; it runs on a call that says `explicit`.
- A server is called only after its probes passed or the Owner attested it.
