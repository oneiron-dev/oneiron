# Needs of the core (pack-grant-slate)

Needs the brief already names (G6, G172, G147, G152, G15, the trial's CR-agents-at-work-3) are not filed again; the
sentences they block are NOT PASSED in `NOTES.md`.

id | the signature or behaviour you need | why, in ten words | which sentence it blocks
---|---|---|---
SLATE-CR-1 | `MemoryCalls::read_document(view, entity) -> Option<String>` on the contract (today only inside the core's memory crate) | a body cannot read the text of its own entity's document | 5 (the stamp is checked against hashes kept at the compile, not the document as it reads now; `slate.read` answers no charter text)
SLATE-CR-2 | a pack's entity may name as its source the row of a person of kind agent (or: an erase of an agent reaches the rows a pack keyed under that agent's id) | a charter must go with its agent's erase | 7 (an erase of an agent removes its charter)
SLATE-CR-3 | `Answer` carries a receipt word of the pack's declared `receipt_words` (`slate.drafted`, `slate.carried`, `slate.asked_again` ...) | a receipt cannot say what the act did | none (the brief's words are not declared)
