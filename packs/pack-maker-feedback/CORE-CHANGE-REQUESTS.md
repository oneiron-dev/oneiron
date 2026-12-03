# What this pack needs of the core

`id | the signature or behaviour | why | which sentence it blocks`

MAKER-N1 | an ask whose call NAMED a row (`ActInput::binds`) is withdrawn when that row is erased; today the ask of a send held before its body ran stays open until a person answers it, and the yes then runs nothing | the Owner is asked about bytes that are gone | no sentence fails (nothing leaves: `an_issue_erased_while_its_bundles_send_waits_for_the_yes_is_not_sent_by_a_later_yes`); sentence 7 says "the batch is retired", which for a held send would be the ask closing
MAKER-N2 | WITHDRAWN: answered without a change of the core. There is no closed list of edge relations any more: a pack declares an edge kind of its own in Memory's edge table, and a hop's relation is then one of the pack's own names (see `NOTES.md`, what is not done, 9)
MAKER-N3 | the receipt of a send that reads recipients says whom the Gate resolved each address to, readable by a test and by the Owner (or: a pack can make and read a contact of Memory's, need G87) | the maker is a contact by the design; today the pack keeps the address in an entity of its own and the receipt names no audience | sentence 1, the clause "the receipt's audience is the maker's contact"
MAKER-N4 | `OutsideOutcome::Failed` tells the far side's status when the far side answered (or: the Gate ends a 408 and a 409 "not confirmed", as it ends a 5xx) | a timeout or a conflict can follow an accepted send | sentence 4's rule beside it (old `crates/oneiron-server/src/feedback_delivery.rs`, `outcome`): the pack cannot tell a 408 or a 409 from a 404, so it holds every "failed" send as "uncertain" (no retry opens by itself; a 404 too needs the Owner's own retry that says so) and can prove no non-delivery through the Gate; and the outcome says whether the request was refused BEFORE anything left (the Gate knows it and the outcome told to the pack does not carry it), so that a send that surely never left ends "not delivered" and an Admin may retry it
MAKER-N5 | a record kind of Memory's whose rows are shown only to holders of a power the declaring pack names (a reader rule for `Shape::Record`, as `ReaderRule` is for a plain table) | an Admin is to read arrived notes and a Member is not | sentence 8, AN ADMIN'S SIGHT of `feedback.arrived`: the pack writes what arrives at the sealed band so that no Member of the inbox's place reads it (the clause "a Member who is no Admin does not read" passes), and until this lands an Admin reads no stranger's note either; a pack that leans on the kind (`coach`) is given its rows only in an act of the Owner's
MAKER-N6 | a held call that NAMED an entity's row (`ActInput::binds`) is not covered by the yes when the entity's DOCUMENT was edited between the ask and the yes (`gate.envelope_changed`), or a pack can name a document's rows; today `memory.edit_document` moves no version of the entity's row, so the Gate sees no change | a yes given to words must not cover other words | no sentence fails: the body compares the report's words itself (`feedback.note_changed`, sentence 1's "a changed note asks again"); the rule "a row changed between the ask and the yes asks again" does not hold for an entity's words

Known by their ids and not filed again (the brief's section 5 and the known stops of the build):
- G19 | a request whose host is read from a row | every send to a maker's own address WITHOUT a token (with a token the request leaves under the request table's row at the destination of the kept login; the code host's POST is declared and proved)
- G87, G178 | a maker is a contact of Memory's, and its address is proved | sentence 1 (the receipt's audience); the binding is an entity of this pack's kind until then
- G116 | an act names the person it is about | sentence 2
- G169 | a standing answer names its destination | sentence 6
- G10 | the pack's own act asks a person each time | sentence 3 (the batch is not declared in this build)
- G29, G71 | a derived row shown beyond its sources; the core checks a kind's fields | sentence 3 (counts from a private world, the invented example)
- G16 | a caller from outside with no Grant | sentence 8, its first clause
- MW-1 | a paid model call is carried inside its act | a filter bound to a paid offer does not run (the preview says `NotFiltered`); the invented example
- FOLD-HUB-BOUND-ROW | one yes for the hub's whole walk under a caller held first | a held preview may be asked twice for one text until the hub's next run

Not requests of the core: two read verbs asked of other packs (`self-heal`: the row key of a finding in
`heal.diagnostics.list`; `hubs`: origins by ref and by taken entity). They stand in `NOTES.md` under what is not done.
