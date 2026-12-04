# The pure rules ported ahead of the pack's first build

The first build has since been made: the declaration, the forms and the body are in `src/`, and `NOTES.md` says
what holds, what waits and where each numbered fix stands. This page stays as the record of the pure modules; its
last part, "Left for the spine", is answered in `NOTES.md` ("The old code, row by row" and "What is NOT done").

The pack `documents` waits for the core's document handles (need G37: an operation with an id, a version, a cursor,
a fork at a version, an import, a read at a version). What takes values and gives values is ported now, so that the
spine finds it done. Old paths are relative to the old repository at commit fc850abbb26. No module keeps state,
reads a clock, draws a random number, starts a thread or opens a file. Every scan is one pass over its input; no
function allocates more than its input holds.

## Modules

- `anchored_edit` | `crates/oneiron/src/entity_doc/verbs.rs` lines 14 to 58, 231 to 320, 393 to 436, 472 to 474,
  554 to 596 (about 230 old lines; 154 new, tests apart) | `quote_hash(quote: &str) -> [u8; 32]`;
  `SealedQuote<'a> { text: &'a str, hash: &'a [u8; 32] }` with `SealedQuote::still_reads(&self, current: &str) -> bool`;
  `quote_of_span(text: &str, start: usize, end: usize) -> Result<String, AnchorRefusal>`;
  `plan_anchored_edit<E: PartialEq>(placement: EditPlacement, (anchor_entity, entity): (&E, &E), (start, end): (usize, usize), quote: SealedQuote<'_>, live_text: &str, replacement: &str) -> Result<SplicePlan, AnchorRefusal>`;
  `route_whole_text(diff_wait_ms: u32, run_diff: impl FnOnce(u32) -> DiffRun, may_write_head: bool) -> WholeTextRoute`;
  `whole_text_says_new(text: &str, base_text: &str) -> bool`; the values `AnchorRefusal`, `EditPlacement`,
  `SplicePlan { delete: (usize, usize), insert_at: usize, landed_at: Option<usize> }`, `DiffRun`, `WholeTextRoute`.
  Not kept: the edit's actor (`validate_edits`, old lines 386 to 391): the actor is the act's, the Gate's; the
  masked reader's anchor and the lifted keys (lines 349 to 384, 593 to 616, FIX 2936, FIX 2371): a secret's handle in
  a text is the core's custody; a span past the end, which the old file read short and then found changed, is
  refused by `quote_of_span` and answers the same `QuotedSpanChanged`.
- `anchor_resolution` | `crates/oneiron/src/entity_doc/pins.rs` lines 19 to 68, 87 to 96, 244 to 262, 330 to 355
  (about 105 old lines; 66 new) | `resolve_anchor<E: PartialEq>((anchor_entity, entity): (&E, &E), resolved: Option<(usize, usize)>, text_at_version: &str, quote: &str) -> Result<AnchorResolution, AnchorRefusal>`;
  `check_quote_at_version(text_at_version: &str, (start, end): (usize, usize), quote: SealedQuote<'_>) -> Result<(), AnchorRefusal>`;
  `anchor_is_whole<E: PartialEq>((anchor_entity, cited_entity): (&E, &E), quote: SealedQuote<'_>) -> bool`;
  `anchors_are_twins<E: PartialEq>(a: (&E, SealedQuote<'_>), b: (&E, SealedQuote<'_>)) -> bool`;
  `AnchorResolution::{Live { start, end, quote }, Detached}`.
  Not kept: that the anchor's version and cursors decode (FIX 853, second half) and that a version holds the
  anchor's operations (`within`, FIX 3464): the core's handle answers both; the twins' citation and document
  fields: they were the pin row's, and an anchor is now a value in the citing pack's row; a span past the end is
  detached (the old cursors could not give one).
- `fork_settlement` | `crates/oneiron/src/entity_doc/forks.rs` lines 438 to 474 and 680 to 791 (149 old lines; 82
  new) | `plan_fork_settlement<D: PartialEq, V: PartialEq>(settlement: Settlement, fork_is_pending: bool, fork_base: HeadAt<&D, &V>, head_now: HeadAt<&D, &V>) -> Result<HeadChange, SettleRefusal>`;
  `settle_proposal<F, T>(proposal_is_settled: bool, pending_forks: impl IntoIterator<Item = F>, settle_one: impl FnMut(F) -> Result<T, SettleRefusal>) -> Result<Vec<T>, SettleRefusal>`;
  `Settlement::{Merge, Switch, Reject}`, `HeadChange::{Kept, ForkMergedIn, SwitchedToFork}`,
  `SettleRefusal::{AlreadySettled, BaseMoved}`, `HeadAt<D, V> { document: D, version: V }`.
  Not kept: the use restriction on merge and switch (old line 688: a held entity refuses all but a reject): the
  Gate's; the opener's own verdict (`refuse_opener_verdict`, CK-2) and the actor's standing: judged before a body
  runs (DROP row); the deletion of the fork's text at every settlement (old line 780): a reject now archives the fork
  (CHOICE[DOCED-4]), which is the spine's; the receipt rows: a `documents.head_move` row now.
- `earliest_opening` | `crates/oneiron/src/edit_distance/proposal_text.rs` lines 308 to 317 and 485 to 531 (57 old
  lines; 38 new) | `earliest_opening<V>(openings: &[V], compare: impl FnMut(&V, &V) -> Option<Ordering>) -> Result<usize, OpeningRefusal>`;
  `OpeningRefusal::{NoOpening, Incomparable}`. Not kept: the old scan compared every opening with every other
  (quadratic); two linear passes give the same index. A comparison the core cannot make is incomparable (the old
  file refused it with another word).
- `change_attribution` | `crates/oneiron/src/edit_distance/proposal_text.rs` lines 364 to 381 and 411 to 439 (47
  old lines; 54 new) | `attribute_change<A>(stamp: ChangeStamp<A>, writer_binding: Option<A>) -> ChangeAuthor<A>`;
  `sources_in_first_seen_order<I: Ord + Copy>(per_change: impl IntoIterator<Item = impl IntoIterator<Item = I>>) -> Vec<I>`;
  `ChangeStamp::{Absent, NamesNoOne, Resolved { actor, honored }}`,
  `ChangeAuthor::{Stamped, Registered, NamesNoOne, DevicePeer}`. Not kept: reading the stamp out of a commit
  message and resolving its token: the stamp is the operation's, from the core's handle (REWRITE row).

## The numbered fixes of the ported lines
- Tested as named cases: FIX 1227 (`anchored_edit`), FIX 853 and FIX 3464 (`anchor_resolution`), FIX 8822
  (`fork_settlement`), FIX 10930, FIX 10933 and FIX 11350 (`change_attribution`).
- FIX 3520 (`pins.rs` line 34, a pin whose actor was erased is whole): an anchor carries no actor, so no erase can
  make it less than whole; `anchor_is_whole` takes none.
- FIX 5132 (`forks.rs` line 760, a switched head reaches the other machines after the commit): the Replica's, not a
  rule over values.

## Left for the spine

- `verbs.rs` lines 99 to 347 (`edit_entity_text`, `update_entity_text`): the transaction, the registry, the actor's
  binding to a machine, the stamp, the secret scan of prose, the persist and the receipts: the body and the core's
  handle (G37, G45). Applying several edits as one (FIX 9848) is the batch's.
- A ceiling on the text of one edit and on the number of edits in one call, where the verb's input is decoded: a
  process-safety ceiling only, set high (FIX 9848 and FIX 9844 removed the old count; the brief carries no bound).
- `forks.rs` lines 368 to 437 (opening a proposal, reading a fork and its text): rows and the core's fork at a
  version. The fork's life (pending, merged, switched, rejected, withdrawn, archived, reopened) is the REWRITE row
  of the declaration and the three kinds; `plan_fork_settlement` takes only whether the fork is pending.
- `pins.rs` lines 263 to 329 (oldest pin, the floor of history, the purge check): causal comparisons of the core's
  versions, and the pin tables and the purge door are a DROP row (the Store keeps a cited version readable).
- `proposal_text.rs`: the commit message's stamp and its codec (`stamp`, `parse_stamp`, lines 452 to 483) and
  `receipts.rs` (`receipted_message`, `cut_receipted_message` FIX 6479, `made_by_inputs_from_message`): a stamp is no
  longer a commit message, so a codec of the old message would be code no one calls. The window of changes and its
  replay (lines 319 to 409, 533 to 548): Loro's change metadata; the core's handle gives operations with their stamps.
  The opening of an artifact, its snapshot, its meta map and `finalize` (lines 117 to 306): a proposal's text is a
  fork of the core's. The receipt's admission (`receipts.rs` lines 60 to 171: the moment matches the commit, the token
  names the process, a generated birth names a prompt and a trigger, FIX 9810) and `birth_process`: the provenance
  forms are the core's; the spine decides how a fork's writer and inputs are read from them.
- `proposal_text/tests.rs` (569 lines): its cases for attribution and the earliest opening stand in
  `change_attribution` and `earliest_opening`; its replay and reopen cases need the core's handle.
