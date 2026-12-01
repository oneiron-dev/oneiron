# pack-artifacts: the pure rules ported ahead of the pack's build

The pack's first build waits on the core (its brief, section 5: G1, G8, G16 and the risky mark of a Setting). These
modules hold what does not depend on the core: values in, values out; no row, no call of the core, no clock, no random
number, no thread, no file and no state kept by the process. Old paths are relative to the old repository at commit
fc850abbb26. The spine builder writes the declaration, the forms, the body and the tests through a real vault, and
calls these functions.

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

Ceilings added in code (each keeps the process alive and refuses naming itself; none is a policy): `BLOCKS_CEILING`
(1,048,576 blocks), `PRIOR_STEPS_CEILING` (1,048,576 steps), `TRANSCRIPT_BYTES_CEILING` (256 MiB), `PATH_BYTES_CEILING`
(65,536 bytes). Kept old bounds the spine must place (a Setting with today's number, or a code ceiling): the briefing's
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
