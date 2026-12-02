# agentdef: saved agents

A definition is a saved recipe for an agent: a name, a description, its instructions, the skills and tool connectors
it uses, the models it may use, a voice, the name of its persona hole, the seat that runs it, its bound (the verbs and
places it may use, and whether its writes land or wait as proposals) and values for dials of other packs.

- `agentdef.save` makes a new version; no version is changed in place. A save gives nobody anything.
- `agentdef.fork` copies a version under a new name; the copy names the version it came from.
- `agentdef.set_off` stops anything new being made from a definition; `agentdef.set_on` (power `agentdef.enable`,
  the Owner's) switches it back on. `agentdef.retire` archives it.
- `agentdef.admit` invites a resident made from a version into a project; its Grant is the bound, cut to what the
  one who admits it holds.
- `agentdef.get`, `agentdef.list`, `agentdef.made_from` read definitions and who was made from them.

Fetched definitions (from a hub) land as a version that is off.
