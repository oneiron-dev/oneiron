# Core change requests of the correction pack

`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`

CORR-SETTLED-ASK | `core_pack_api` gives a pack the readable form of a settled ask (today `core_checkin::AskRow` with its `Settlement`: settled or not, the reply, by whom, when; the act's class, the asker and its run), or a read that answers it; and the act's view gives the body the ask's row (today a capture by the Owner at the ask's place is given none) | a capture proves an outcome only from the settlement's row | 2, 3, 4, 5, 6 (first half), 7, 8 (pairs), 9 through a door
CORR-OFF-RECORD | a body or its view can tell that its act runs in a stretch of talk off the record (or the core's page says a pack's rows written there are never committed) | "talk off the record has no pair" needs a mark to prove | 8
CORR-WITHHELD | a read through the act's view tells the body how many rows (and sources) the view withheld from it, by reason (the Owner's governed read), without the rows | pairs must count a withheld pair under its reason | 8

Needs the brief lists by id (not filed again): G28 (sentence 1, the measure of recorded edits at an earlier version), G2 (hearing is built for the core's kinds; `document-editing`'s kind is refused at the install until that pack is in the build), G62, G63, G15, G61, G10. MARK is built (`KeyDecl::risky()`).
CORR-MADE-WITH | a body reads what the RECEIPT of the act that wrote a row at a version says made its words: `CoreCalls::made_with_of_version(&self, view: &dyn View, row: &RowKey, version: u64) -> Option<core_rows::act::MadeWith>` (the receipt's `made_with`; None for a version no model's act wrote or a row the view does not show) | the model pin is the draft receipt's word, not the caller's | the model pin of every record read from the receipt (the tally by model): until then the caller gives it as a label
