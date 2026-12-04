# Needs of the core (pack `workspace`)

Needs the brief lists by id (G38, G23, G89, G13, G179, G80, G37 of `code`) are not filed again; NOTES.md names the
sentence each blocks.

CWS-N1 | a job that fires when a machine starts (`When::MachineStart`, or a first-tick firing per machine with no cadence) | the salvage's default "only at a start" cannot be declared | none (a minute's cadence stands in: CHOICE[CWS-10])
CWS-N2 | the caller's try in `ActContext` (its task and try, proved), or a door that answers "the caller holds this try" | each act asks `tasks.get` for the holder | none (the call through `tasks.get` holds today; one inner call per act and per area of the salvage)
