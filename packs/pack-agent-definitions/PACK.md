# agentdef: saved agents

A definition is a saved recipe for an agent: a name, a description, its instructions, the skills and tool connectors
it uses, the models it may use, a voice, the name of its persona hole, the seat that runs it, its bound (the verbs and
places it may use, and whether its writes land or wait as proposals) and values for dials of other packs.

- `agentdef.save` makes a new version; no version is changed in place. A save gives nobody anything. It says one of:
  - `fields`, all of it, the instructions as one text; with `entries`, the instructions as named blocks and zones; with
    `blocks`, blocks of every kind (text, a query, a program, a reference to a definition or a view) with how each is
    shown. Nothing a block asks for is run by a save, a read or an admission;
  - `name` and `template`, only what it changes of another definition: it follows that one's newest version, or with
    `pin` stays on the version named;
  - `name` and `from_child`, the change a run was started with, kept on the very version it ran on;
  - `definition` and `context`, what a start from that definition changes of the view of the context board its child is
    given. All else of the definition stays, and an empty change is none.
- A person or an agent who may read a definition and not save it sends the same call: it waits for a holder of the
  power, nothing changes until one says yes, and then it lands once, joined to what was saved meanwhile.
- `agentdef.fork` copies a version under a new name; the copy names the version it came from.
- `agentdef.set_off` stops anything new being made from a definition; `agentdef.set_on` (power `agentdef.enable`,
  the Owner's) switches it back on. `agentdef.retire` archives it.
- `agentdef.admit` invites a resident made from a version into a project; its Grant is the bound, cut to what the
  one who admits it holds.
- `agentdef.get`, `agentdef.list`, `agentdef.made_from` read definitions and who was made from them. `agentdef.list`
  with `usable` gives those a launch can take its content from here; one whose name another has too is named by `@` and
  its id.
- `agentdef.resolve` reads what a launch runs on, from the root of a fork to its leaf, what a run was started on, and
  any exact version, as text or as blocks.

Two machines that each save a definition before they meet keep both saves: the newest version reads as both together,
and each stays readable by itself.

Fetched definitions (from a hub) land as a version that is off.
