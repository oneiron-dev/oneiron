# Requests to the core

`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`

LENS-N1 | `CoreCalls::call_read(&self, verb: &Name, input: &[u8]) -> InnerCall`: an inner call that is refused unless the verb is declared a read, and that is judged under the first caller's Grant alone (the calling pack is no holder of it) | a view must read whatever its viewer may read | sentence 1 for a read verb of another pack; sentence 8, third part
LENS-N2 | the input and output forms of the core's Memory reads (`memory.read_by_kind`, `memory.read_by_place`, `memory.read_by_time`, `memory.search`: the selections, the seen row, the query, the hit) as values of `core_pack_api::rows::memory` | a shipped lens file cannot spell a core read's arguments | sentence 1 for a BUILT-IN file; the default view's ledger, dossier and thread
LENS-N3 | a way for a pack's body to be told that a pack's rows went (a heard kind for a removed pack, or `erased_with` across packs by a declared slot) | versions made for a removed pack's slots stay | sentence 7, second part
LENS-N4 | Memory's moves for a document of the form `Tree` (`put_entity` and `read_document` refuse every form but `Text`) | a lens version is declared a text document meanwhile | none (the brief's shape of `lens.lens`)
LENS-N5 | a pack's body is given an ARCHIVED row of its own kind by its key, and its document (`MemoryCalls::read_archived_row(view, key) -> Option<Row>`, and `read_document` for it), under the reader's own view | an archived version cannot be read by its id | sentence 7, third part
LENS-N6 | `ActContext` says whether the proved person is a human or an agent (the core's own bodies read it from People) | a pack stamps every person's row as an agent's | none (a version and a card are written as an agent's, the lower trust)
LENS-N7 | a pack's body can ask whether an act with a given id was applied, by which verb and for whom | a card's response names a receipt nobody checks | none (`lens.card.respond` keeps the receipt as data; the card's tree is checked)
LENS-N8 | a position in an entity's document that survives edits elsewhere (a cursor, or the document's revision) readable by a pack | an insert before a span makes its reference stale | none of the gate (the old rule "an edit outside a quote keeps it live" is kept only for edits after the span)
