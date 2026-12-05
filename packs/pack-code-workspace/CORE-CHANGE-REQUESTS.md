# Needs of the core (pack `workspace`)

Needs the brief lists by id (G38, G23, G89, G13, G179, G80, G37 of `code`) are not filed again; NOTES.md names the
sentence each blocks.

CWS-N1 | a job that fires when a machine starts (`When::MachineStart`, or a first-tick firing per machine with no cadence) | the salvage's default "only at a start" cannot be declared | none (a minute's cadence stands in: CHOICE[CWS-10])
CWS-N2 | the caller's try in `ActContext` (its task and try, proved), or a door that answers "the caller holds this try" | one person's two tries are not told apart | 6.4's holder clause and 6.8 (PART: until then save, close and adopt take the try as the caller's word, `acting_as`, marked NEED[CWS-N2])
CWS-N3 | an inner call repeated after its outer batch failed gives its first answer, or `code.change.open` taking an id the caller derives from the area (`area.area`); and a read of a change's state (open or withdrawn) | the change is opened apart from the area's row | "a repeated save names the same change" (6.2, 6.3), and a save after a withdrawn change (NEED[CWS-N3] in `save`)
