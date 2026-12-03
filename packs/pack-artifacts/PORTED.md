# pack-artifacts: the pure rules ported ahead of the pack's build

These modules were ported ahead of the pack's first build. They hold what does not depend on the core: values in,
values out; no row, no call of the core, no clock, no random number, no thread, no file and no state kept by the
process. Old paths are relative to the old repository at commit fc850abbb26. The first build has been made since:
`NOTES.md` says which module the body calls, which it does not, and the two signatures that build changed
(`export_presentation_well_formed` takes its two bounds as values; the link token's purpose is named in `lib.rs`).
The list "Left for the spine" below is kept as it was written: `NOTES.md`, "NOT done", says what of it stands.

## The modules

- `block_pairing` (DONE): `anchored_annotation/recovery.rs` lines 131-155, 215-261, 328-371, 374-441 (184 old lines).
  `pub fn pair_block(before: &[Block], after: &[Block], block_id: &str, producer_ids: ProducerIds) -> Result<Option<usize>, PairingRefused>`;
  `Block { id, producer_id: Option<String>, text }`, `ProducerIds::{FallBackToText, Strict}`, `BLOCKS_CEILING`.
  Not kept: the span's remap inside the paired block (`remap_span` of `anchored_annotation/anchor_text.rs`, a file no
  row of the brief names; it is the kind's carry); the old code built the id index once per sweep, here once per call.
- `restored_anchor` (DONE): `anchored_annotation/recovery.rs` lines 780-833, 878-899 (76 old lines).
  `pub fn restore_carries_threads(restored_hash: &[u8; 32], new_hash: &[u8; 32]) -> bool`;
  `pub fn anchor_after_restore<L: Clone>(thread: &ThreadAnchor<L>, restored: u64, prior_at: impl Fn(u64) -> Option<PriorAnchor<L>>) -> Result<Option<RestoredAnchor<L>>, RestoreRefused>`;
  `pub fn locator_at_version<L>(anchor_version: u64, restored: u64, prior_at: impl Fn(u64) -> Option<PriorAnchor<L>>) -> Result<Option<L>, RestoreRefused>`;
  `PRIOR_STEPS_CEILING`. Not kept: the prior-anchor side table and the write of the reattached head (rows: the spine's).
- `reattach_rules` (DONE): `anchored_annotation/recovery.rs` lines 554-606, 664-755 and `anchored_annotation/setting_keys.rs`
  lines 1-71 (216 old lines).
  `pub fn check_offer_count(value: i64) -> Result<u32, OfferCountRefused>`; `pub fn offers_listed(value: Option<i64>) -> usize`;
  `pub fn take_offers<P>(places: impl IntoIterator<Item = P>, listed: usize) -> Vec<P>`;
  `pub fn any_words_kept<'a>(kept_words: impl IntoIterator<Item = Option<&'a str>>) -> bool`;
  `pub fn check_reattach(asked: &ReattachAsked<'_>) -> Result<(), ReattachRefused>`; `DEFAULT_MAX_OFFERS` (16), `FEWEST_OFFERS` (1).
  Not kept: the search for the exact words inside a version (`find_text` of `anchor_text.rs`: the kind's); a masked
  reader's check of secret marks over the two spans (the Gate's view masks: it is the input `shown_at_both`); the key's
  declaration (`artifacts.carry.offers`, NORMAL, a person's: the spine's declaration).
- `thread_text` (DONE): `anchored_annotation/threads.rs` lines 867-899 and `anchored_annotation/threads/brief_text.rs`
  lines 1-80 (113 old lines).
  `pub fn check_comment_text(text: &str) -> Result<(), CommentRefused>`; `pub fn comment_order<K: Ord>(a: (u64, K), b: (u64, K)) -> Ordering`;
  `pub fn thread_transcript(comments: &[&str]) -> Result<String, TranscriptRefused>`;
  `pub fn thread_briefing(head: &BriefingHead<'_>, transcript: &str, max_bytes: usize) -> String`;
  `BRIEFING_MAX_BYTES` (8,192, the old `CONTEXT_SPEC_MAX_TEXT_BYTES`), `TRANSCRIPT_BYTES_CEILING`.
  Not kept: the hold on the machine's memory budget that the old transcript and briefing returned to the caller (no
  state kept by the process: a code ceiling of 256 MiB instead); the name `brief:<thread>` of the task (the caller
  makes and names the task, CHOICE[ART-4]).
- `version_numbering` (DONE): `blob_artifact/versions/append.rs` lines 440-497 (the module of `blob_artifact/versions.rs`),
  `blob_artifact/versions.rs` lines 828-841, `blob_artifact/family.rs` lines 63-85, `anchored_annotation/threads.rs`
  lines 636-652, `artifact_hosting/publish.rs` lines 275-290 (128 old lines).
  `pub fn place_version(head: Option<&Head>, high_water: Option<u64>, fork_parent: Option<u64>, content_hash: &[u8; 32], recorded: impl Fn(u64) -> bool) -> Result<Placement, VersionRefused>`;
  `pub fn check_named_version(version: u64, recorded: bool) -> Result<(), NamedVersionRefused>`;
  `pub fn reconciliation(base: Option<u64>, replaced_head: Option<u64>) -> Option<Reconciliation>`.
  Not kept: the parent's ledger claim (claims become rows); the check that a stored record's number is its key's
  (`recorded(n)` answers it); a code artifact's single anchor version (code-history's versions member).
- `serve_check` (DONE): `artifact_hosting/access.rs` lines 10-55, 154-209, 342-355, 421; `artifact_hosting/pointer_rows.rs`
  lines 140-186; `artifact_hosting/vocabulary.rs` lines 12-49; `artifact_hosting/serving_blob.rs` lines 47-65;
  `artifact_hosting/mod.rs` lines 341-369 (250 old lines).
  `PointerName::{as_str, parse}`; `pub fn link_token_digest(secret: &[u8; 32]) -> [u8; 32]`;
  `pub fn link_tier_from_secret(secret: &[u8; 32]) -> (ServeTier, String)`;
  `pub fn link_token_matches(digest: &[u8; 32], offered: Option<&str>) -> bool`;
  `pub fn tier_admits(tier: &ServeTier, reader: &ReaderProof<'_>) -> bool`;
  `pub fn pointers_looked_at<V>(selector: &ServeSelector<V>) -> &'static [PointerName]`;
  `pub fn pointer_served<V: PartialEq>(selector: &ServeSelector<V>, reader: &ReaderProof<'_>, pointer: impl Fn(PointerName) -> Option<(V, ServeTier)>) -> Option<(PointerName, V)>`;
  `pub fn publish_taint_stamp(state: TaintState, stale_publish_allowed: bool) -> Result<bool, TaintRefused>`;
  `pub fn serve_passes_taint(state: TaintState, pointer_stamped: bool, stale_publish_allowed: bool) -> bool`;
  `pub fn check_artifact_path(path: &str) -> Result<(), PathRefused>`; `pub fn export_path_answers(path: &str, export_name: &str) -> bool`;
  `pub fn export_presentation_well_formed(name: &str, media_type: &str) -> bool`; `LINK_TOKEN_PURPOSE`, `PATH_BYTES_CEILING`,
  `EXPORT_NAME_MAX_BYTES` (512), `EXPORT_MEDIA_TYPE_MAX_BYTES` (256).
  Not kept: the old link digest (`blake3::derive_key("oneiron artifact link token v1", token)`, in
  `oneiron-verb-wire`): the core's one fingerprint, `Id::of_secret` with the purpose `artifacts.link_token`, takes its
  place (a1), so an old link's token does not match a new digest (no old link is carried); the 4,096-byte bound of a
  path (the brief does not carry it: a code ceiling of 65,536 instead); the rules of an artifact's id as text (256
  bytes, no outer white space: an artifact is a row's id); the world id inside the members' tier (the place is the
  pointer's, and membership is the Gate's audience, G8); the owner's proof, the membership walk over federation
  Grants and the masking of what is served (the Gate's view and audience: inputs `owner_proved`, `place_member`).
  The purpose `artifacts.link_token` is declared in this module because `lib.rs` names only modules in this part;
  the spine moves it beside the pack's other names.

- `anchor_text` and `anchor_text::text` (DONE): `anchored_annotation/anchor_text.rs` lines 193-201, 217-219, 299-302,
  321-477, 683-724, 849-871, 999 (the plain-text part, 238 old lines) and `anchored_annotation/anchor_text/text.rs`
  lines 1-167 and 210-229 (187 old lines); 425 old lines in all.
  In `anchor_text`: `pub fn char_span_byte_range(text: &str, start: u64, end: u64) -> Option<Range<usize>>`;
  `pub fn char_slice(text: &str, start: u64, end: u64) -> Option<String>`;
  `pub fn char_occurrences(haystack: &str, needle: &str, max: usize) -> Vec<CharSpan>`;
  `CharSpan { start: u64, end: u64 }`, `CarryRefused::OverDiffUnitsCeiling { ceiling }`, `DIFF_UNITS_CEILING` (16,384);
  the carry's rule (`span_after_edits`, `words_survive`,
  `keeps_most_letters`, `words`, `word_extent`, `inside_word`, `joins_word`) is private to the module.
  In `anchor_text::text`: `pub fn is_text_media_type(media_type: &str) -> bool`; `pub fn decoded(bytes: &[u8]) -> Option<&str>`;
  `pub fn text_span(bytes: &[u8], span: CharSpan) -> Option<String>` (the old `anchor_text` for a text locator);
  `pub fn text_raw_span_byte_range(bytes: &[u8], span: CharSpan) -> Option<Range<usize>>`;
  `pub fn text_units(bytes: &[u8]) -> Option<Vec<(CharSpan, Option<String>)>>` (the old `unit_texts` for text);
  `pub fn find_in_text(bytes: &[u8], words: &str, max_offers: usize) -> Vec<CharSpan>` (the old `find_text` for text:
  blank words find nothing, at most `max_offers` places);
  `pub fn remap_text_span(before: &str, after: &str, span: CharSpan) -> Result<Option<CharSpan>, CarryRefused>`;
  `pub fn carry_text_span(before: &[u8], after: &[u8], span: CharSpan) -> Result<Option<CharSpan>, CarryRefused>` (the
  old `TextReanchor::rebind`: `Ok(None)` is a detach).
  Not kept: (1) the old diffs had no ceiling (a Myers diff of lines, then of the characters of each changed run the
  span meets, then of words and of letters: quadratic on a full rewrite). One carry now compares at most 16,384 units
  between the common head and tail of its diffs and refuses past that by `OverDiffUnitsCeiling`; so two edits far
  apart in a file of more than about 8,000 lines refuse where the old code carried; the worst carry the ceiling admits
  took about half a second on the builders' machine (65,536 took 7.7 s). (2) `char_occurrences` counts characters in one pass
  (the old counted from the text's start at each match), finds nothing for an empty needle (the old stepped byte by
  byte and could cut a character; its callers refused blank words first) and nothing for `max` 0 (the old returned one
  and its caller cut the list). (3) A place is a `CharSpan`, not the old `Locator::Text` (the locator form is the
  spine's; the old constructor refused only an inverted span, which no function here makes). (4) The old bound
  `ANNOTATION_LOCATOR_TEXT_MAX_BYTES` (1,024) bounds a part id, a sheet name, a paragraph path or a code path: no
  plain-text rule uses it, so nothing takes it as a value. Lines and words are compared as numbers (same diff).
  The diff is the crate `similar` 2.7.0 (the old manifest's `2.7`), without default features; the workspace held no diff.

Ceilings added in code (each keeps the process alive and refuses naming itself; none is a policy): `BLOCKS_CEILING`
(1,048,576 blocks), `PRIOR_STEPS_CEILING` (1,048,576 steps), `TRANSCRIPT_BYTES_CEILING` (256 MiB), `PATH_BYTES_CEILING`
(65,536 bytes), `DIFF_UNITS_CEILING` (16,384 units compared per carry). Kept old bounds the spine must place (a Setting with today's number, or a code ceiling): the briefing's
8,192 bytes, an export's name 512 bytes and media type 256 bytes.

## Left for the spine (every PORT row's part not taken here, with the reason)

- `artifact_hosting/mod.rs`: the publish, unpublish and pointer doors, the admissions and the pins (they write rows and
  land the judged send, the taint and the pointer in one commit: a body's batch, FIX 10436, 1195, 12156, 11921);
  `parse_codebase_fork_hash_hex` (a code export's name: code-history's versions member; the core's `hex`); the
  pointer row's byte frame (rows are forms the spine writes).
- `artifact_hosting/publish.rs`: the dispatch of the publish as an outbound send, its pacing (FIX 12156), its approval
  digest, its receipt and the run it is written for (the Gate's send, ask, receipt and stamp); the replay binding of a
  publish id (the core's repeat-safe key, `cx.act`); the artifact binding of an admission (row keys).
- `artifact_hosting/vocabulary.rs`, `artifact_hosting/door_types.rs`: the request, view and outcome forms (the spine's
  forms); a code snapshot's fork hash as a selector (code-history's versions).
- `artifact_hosting/pointer_rows.rs`: the put and the removal of pointers when a file goes (rows; the erase is
  Memory's); a code snapshot's file entry (code-history's tree).
- `artifact_hosting/access.rs`: the read of the served bytes, their masking (FIX 6507, the core's Secret and view), a
  Word copy's default author (FIX 4513, office-documents' filler), the hash of the served copy (FIX 5491, the read
  verb hashes what it answers with the core's `file_hash`), a quarantined path (OF-067) and a repo-marked copy (FIX
  7608) of a code snapshot (code-history).
- `artifact_hosting/serving.rs`: the reads of a pointer, of the published ids and of a file (a read verb's body).
- `artifact_hosting/serving_blob.rs`: the serving descriptor of a replica (FIX 1195) and its retirement on a release
  or an unpublish (FIX 8504): Replica carries rows and bytes (G108), and bytes go with their last user (the Store).
- `blob_artifact/versions.rs` and `versions/`: the append doors (staging bytes is `core.stage_blob`; FIX 12091, 20812,
  22074, 3171, 12562, 8208, 4818, 5977, 6021, 5399 are the Gate's and the Store's); a sheet's calculator stamp
  (office-documents; its secret scan is the core's); the 13 record keys (the spine's forms); the archive's tables
  (FIX 2768, Replica); a seal job's fresh target (e-sign).
- `blob_artifact/family.rs`: the version view and the artifact view (forms), their projection after an erase (FIX
  9619, Memory), the admitted and the reader's views (FIX 7645, 9340, 7227: the Gate's view), the export of a version
  (FIX 6507, 4513, 5491) and its download receipt (a read verb, the core's receipt).
- `blob_artifact/version_rows.rs`: the rows one version is (FIX 5455, 7645, 8063, 8245, 6183): Memory's rows.
- `anchored_annotation/threads.rs`: open, comment, set state, assign, the sub-session of a plan's run (rows of the
  thread entity and the comment record; the task is the caller's); the newest brief and the newest head of a torn
  supersede (FIX 8063: a thread is one entity row now); a plan document's anchor (notes' filler).
- `anchored_annotation/conversation.rs`: the binding of a thread to a turn of a conversation (`conversation_dag` is
  replaced, the brief; nothing pure is left beyond a claim's codec).
- `anchored_annotation/recovery.rs`: the load of both versions' blocks from a Word document or an HTML body (FIX 10651,
  10587: the kind's filler reads its bytes), the words kept when a thread is detached (the kind's `anchor_text`; FIX
  7905 a code span through the masked text: code-history), the Unattached list and its discard (FIX 14534: rows and the
  erase), the write of a reattach and the resume of the task's held attempts (rows; the task is the caller's).
- `anchored_annotation/recovery/code.rs`: offers and words on a code artifact (FIX 7905, 22109, 5399): code-history's
  carry member.
- `anchored_annotation/recovery/scoped.rs`: the lists and offers for a narrowed reader (FIX 8063, 22109, 5399, 10587):
  the Gate's view (ART-I3).
- `anchored_annotation/recovery/stories.rs`: Word's stories (headers, notes): office-documents' carry member.
- `anchored_annotation/anchor_text.rs` lines 660-681, 726-801 (`text_layout_for_sight`, `text_quote_for_sight`,
  `text_units_for_sight`, `text_find_text_for_sight`): a masked reader's quote and search on a plain text, read through
  a copy masked with the old filler byte (`file_secret_marks::FILLER`). The masked copy is the Gate's view; whether it
  keeps the raw layout decides the rule. (The old search counted characters from the start at each match.)
- `anchored_annotation/anchor_text.rs` lines 44-71 (`UnitFormat::from_media_type`): the choice of a kind by media type is
  the port `artifact.kind`'s dispatch; the plain-text test is `anchor_text::text::is_text_media_type`.
- `anchored_annotation/anchor_text/text.rs` lines 169-208 (`TextReanchor::load`): reads the artifact's row and two
  versions' bytes, only when a live, attached thread at the old version holds a text span (rows: the spine's).

## Left for office-documents

Of `crates/oneiron/src/anchored_annotation/anchor_text.rs` and its folder, every part that reads HTML, a sheet, a Word
document, a deck or a story, and every use of the old office crates:
- `PARAGRAPH_SEPARATOR` (line 33), `TextLimits` (35-42: the package and Word archive limits; its `max_offers` is a value
  of `find_in_text` here), `HTML_READ_WHOLE`, `HTML_BLOCK_TAGS`, `HTML_LEAF_CONTAINERS`, `HTML_IGNORED_SUBTREES` (73-95).
- `anchor_text` (100-205): the sheet, Word, story, deck and HTML branches (106-192); an image locator names no words
  (202-203: the image kind's).
- `find_text` (211-303): the sheet, Word, story, deck and HTML branches (220-298).
- `remap_span` (305-319): a Word or HTML span carried by a character diff. Its rule (`span_after_edits` and the word
  rule, 321-477) is ported here in `anchor_text`, private; office-documents carries its own copy or asks for the rule to
  be shared.
- `docx_blocks` (479-508), `HtmlBlock` and `html_blocks` (510-610), `html_ignored` (612-615), `html_block_candidate`
  (617-641), `html_text` (643-658), `deck_view` (803-831), `shape_text` (833-842), `guid_key` (844-847).
- `unit_texts` (873-1001): the Word, story, sheet, deck and HTML branches (882-998).
- `anchor_text/stories.rs` (47 lines, whole) and `anchor_text/xlsx.rs` (180 lines, whole: `find_in_sheets`,
  `xlsx_range_text`).

## Waiting: ported, and called by no body

These are ported and tested by their own unit tests, and no verb of the pack calls them. Their lines are NOT counted
as ported until a body calls them:
- `block_pairing` (172 lines, for 184 old lines): the pairing of the blocks of two versions of a Word or HTML body is
  the office kinds' carry. It waits for the pack that fills the port for those kinds, and moves there.
- The link token of `serve_check` (`link_token_digest`, `link_tier_from_secret`, `link_token_matches`, 22 lines; their
  old lines are inside `serve_check`'s 250 and are not told apart): they wait for the link tier, which waits for the
  core's wider audiences (G8, G16). `artifacts.publish` and `artifacts.serve` answer `artifacts.tier_not_built` until
  then.
