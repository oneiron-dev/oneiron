# pack-git-bridge: the pure modules ported ahead of the pack's first build

The pack cannot make its first build yet (its brief, section 5: G3 large bytes both ways, and no host that starts a
`BodyForm::Organ`). This crate holds what does not lean on the core: values in, values out, no clock, random number,
thread, file, socket or state kept by the process. No declaration, body, verb, job or Gate test is here; the spine
builder writes them and calls these functions. Old paths are relative to the old repository at commit fc850abbb26;
`SH/` is `crates/oneiron/src/origin/smart_http/`, `LF/` is `crates/oneiron/src/origin/lfs/`.

Lines: 2,039 of Rust code and 682 of tests in 13 modules, and the hook script `src/pre_receive_hook.sh` (305 lines of
shell, the old text unchanged). The PORT rows of section 3 hold 4,943 old lines; these modules take the pure part of
each (see "left for the spine"). Two outside crates for parsing and encoding the old code used: `serde_json` (the LFS
batch API and the conflict manifest) and `sha2` 0.10.9 (Git LFS's SHA-256); one more for git's C-quoted path,
`gix-quote` 0.7.2 with `bstr` 1 (no default feature). `gix-quote` 0.7.2 links `gix-utils`, which holds a back-off
with `fastrand`; nothing here calls it.

## One line per module

- `push_ref_requests` | `SH/door_window/ref_requests.rs` 1-137, with the ref grammar of
  `crates/oneiron-store/src/git_wire/ids.rs` 17-90 and the kept reasons of
  `crates/oneiron-store/src/origin/smart_http/retained_reasons.rs` 26-60 | `parse_hook_request(&[u8]) -> Result<HookRequest, RefRequestRefusal>`,
  `parse_ref_update(&str) -> Result<RefUpdate, _>`, `parse_optional_oid(&str) -> Result<Option<String>, _>`,
  `parse_git_oid(&str) -> Result<String, _>`, `check_full_ref_name(&str) -> Result<(), _>`,
  `unlandable_ref_reasons(&[RefUpdate]) -> Vec<String>`, `printable_ref_name(&str) -> String` | not kept: the
  quarantine path is a `String` (the host makes it a path); a `HashSet` became a `BTreeSet` (no random seed). Added: the
  ceiling `HOOK_REQUEST_MAX_BYTES` (64 MiB).
- `advertisement_rewrite` | `SH/advertise.rs` 1-425 | `take_pkt_line(&[u8]) -> Result<Option<(PktLine, usize)>, AdvertisementRefusal>`,
  `write_pkt_line(&[u8], &mut Vec<u8>) -> Result<(), _>`, `AdvertisementRewrite::new(Option<PublishedRefs>) -> Self`,
  `AdvertisementRewrite::feed(&mut self, &[u8], &mut Vec<u8>) -> Result<(), _>`, `split_advertised_ref(&[u8]) -> Option<(&[u8], &[u8])>`,
  `split_capabilities(&[u8]) -> (&[u8], Option<&[u8]>)`, `is_gated_advertisement(u16, &[(String, String)]) -> bool`,
  `gated_advertisement_headers(&[(String, String)]) -> Vec<(String, String)>` | not kept: resolving what is published
  (vault reads, once, from the first id the backend prints; the wait for room to check large files; holding the idle
  clock still meanwhile) is the spine's: it hands `PublishedRefs { published, managed }`, or `None` when it cannot tell
  (no ref shown); when that wait ran out (`LfsReadRoomWaitedOut`) the spine ends the exchange instead, as the old did.
  A masked copy's frozen refs (`frozen_copy`) are handed the same way. The old carry was drained once per line
  (quadratic in a chunk); it is drained once per chunk.
- `lfs_batch_wire` | `LF/batch_client.rs` 1-334, `LF/store.rs` 105-147 (the digest check), `LF/upload.rs` 55-104 (the
  size refused while it streams), the oid of `crates/oneiron-store/src/origin/lfs/oid.rs` 43-77 |
  `LfsOid::parse_hex(&str) -> Result<LfsOid, LfsWireRefusal>`, `LfsOid::to_hex(self) -> String`, `LfsOid::digest(&[u8]) -> LfsOid`,
  `LfsBodyDigest::expecting(Option<u64>) -> Self`, `LfsBodyDigest::update(&mut self, &[u8]) -> Result<(), _>`,
  `LfsBodyDigest::finish(self) -> (LfsOid, u64)`, `check_lfs_digest(LfsOid, Option<u64>, LfsOid, u64) -> Result<(), _>`,
  `batches(&[(LfsOid, u64)], usize) -> Result<Chunks<(LfsOid, u64)>, _>`, `batch_request_body(LfsOperation, &[(LfsOid, u64)]) -> Result<Vec<u8>, _>`,
  `verify_request_body(LfsOid, u64) -> Result<Vec<u8>, _>`, `read_batch_answer(&[u8]) -> Result<BatchAnswer, _>`,
  `plan_upload(&[(LfsOid, u64)], BatchAnswer) -> UploadPlan`, `plan_download(&[(LfsOid, u64)], BatchAnswer) -> Vec<DownloadStep>` |
  not kept: the exchanges (batch, upload, verify, download) are the broker's requests and their loop the spine's: a
  step whose send or verify fails is missing, a download that does not arrive is missing; the 2 GiB object cap is not
  carried (brief section 9); "validation still runs for a duplicate" is an order for the spine (check, then look up);
  the log line of a failed transfer (measurement is the core's). Kept as the old: an id answered twice gives two steps.
  Added: `LFS_BATCH_OBJECTS_CEILING` (10,000) on the Setting `git.lfs.batch_objects`, whose default is 100.
- `lfs_path_rules` | `LF/path_policy.rs` 1-94, with `crates/oneiron-store/src/code_snapshot/validation.rs` 28-53 |
  `check_rule_path(&str) -> Result<(), LfsPathRuleRefusal>`, `check_rules(&[LfsPathRule]) -> Result<(), _>`,
  `classify_lfs_path(&[LfsPathRule], &[u8]) -> LfsAssetClass` | not kept: the revision compare-and-set of the
  Owner's set (the rules are the Setting `git.lfs.needed_to_build`; the Setting keeps its revision); the archive
  landing and its hold-backs (lines 95-271: rows and the restore); a rule text in git wire's byte escape for a path
  outside UTF-8 is matched as its UTF-8 bytes (git wire's path text is not in this pack's rows). Added: `RULES_CEILING`.
- `http_backend_invocation` | `SH/serve_cmd.rs` 1-377 and its store half `crates/oneiron-store/src/origin/smart_http/serve_cmd.rs` 1-126 |
  `http_backend_argv(&str, &str) -> Vec<String>`, `http_backend_read_only_argv(&str) -> Vec<String>`,
  `serve_base_env(&str, &str, &str) -> BTreeMap<String, String>`, `ServeRequest::{is_receive_pack, is_push, is_ref_advertisement}(&self) -> bool`,
  `ServeRequest::advertised_service(&self) -> Option<&'static str>`, `ServeRequest::env_pairs(&self) -> Vec<(String, String)>`,
  `child_env(&BTreeMap<String, String>, &ServeRequest) -> BTreeMap<String, String>`,
  `quarantines_to_sweep(&BTreeSet<Vec<u8>>, &[Vec<u8>], bool) -> Vec<&[u8]>` | not kept: the spawn with a cleared
  environment as a process group leader, the end, the reap and its 30 s, listing and removing the quarantine folders
  (`SH/serve_cmd.rs` 222-377): the organ's host's; a path that is not UTF-8 is refused by the host before it calls.
- `cgi_response_head` | `SH/cgi_finish.rs` 1-174, with `landing_pin` of `SH/evidence.rs` 140-145 |
  `CgiHeadReader::feed(&mut self, &[u8]) -> Result<Option<CgiHead>, CgiRefusal>`, `CgiHeadReader::end(&self) -> CgiRefusal`,
  `parse_cgi_headers(&[u8]) -> Result<(u16, Vec<(String, String)>), _>`, `landing_pin(&[RefUpdate]) -> Option<&str>`,
  `realized_updates(&[RefUpdate], &[Option<String>]) -> Vec<RefUpdate>` | not kept: reading the child's output, opening
  the repository and reading the refs after the exchange (64 at a time) are the organ's; `finish_serve` (174-235) is
  the landing, a REWRITE row. The old search for the block's end ran again over the whole block at each read; it
  searches each byte once.
- `exchange_idle_clock` | `SH/exchange_idle.rs` 1-154 | `ExchangeIdleClock::started_at(u64) -> Self`, `touch(&mut self, u64)`,
  `hold_still(&mut self)`, `release(&mut self, u64)`, `quiet_for_ms(&self, u64) -> u64`, `watch_step(&self, u64, u64) -> IdleWatchStep` |
  not kept: the clock shared by threads, the watch thread with its channel and the kill, and the mapping of a stall to
  "idle" are the host's; the moments are arguments; the 300 s limit is the host's (brief section 9).
- `door_window_records` | `SH/door_window.rs` 1-675 (the parts below) and `SH/door_window/blob_header.rs` 1-94, with
  `bounded_verdict_line` of `retained_reasons.rs` 64-124 | `FramedMove::is(&self, &RefUpdate) -> bool`,
  `parse_framed_move(&str) -> Result<FramedMove, RecordRefusal>`, `take_framed_record(&[u8], bool, bool, u64) -> Result<FramedStep, _>`,
  `framed_stream_end(&[u8]) -> Result<(), _>`, `parse_blob_record_header(&[u8]) -> Result<(String, u64, String), _>`,
  `decode_tip_path(&[u8]) -> Result<Vec<u8>, _>`, `held_by_ref<T>(&[T], Option<&[usize]>) -> Option<Vec<&T>>`,
  `moved_ref(&[(String, String)], &str) -> &str`, `door_verdict_line(&DoorVerdict) -> String`,
  `bounded_verdict_line(&str, &[String]) -> String`, `pointers_held_by_refs(&[RefUpdate], &[Option<FramedMove>]) -> Vec<Vec<usize>>`,
  `window_verdict(Vec<String>, Option<DoorVerdict>) -> DoorVerdict` | not kept: waiting for the hook, its 300 s and its poll (the host's);
  the scan of the blobs, the marks and `AdmitMarked` (Secret's, G97: here `DoorVerdict::Admitted`); the report's LFS
  pointers (the pointer form of `crates/oneiron-store/src/origin/` is not brought, brief section 8). The stream is
  read from a buffer the host fills, one record at a time; a blob is held whole as before.
- `export_tree_plan` | `crates/oneiron/src/origin/export.rs` 56-92 and 376-458, `crates/oneiron/src/origin/export_parent.rs` 1-144 |
  `plan_export_tree(&BTreeMap<String, (u32, usize)>) -> Result<Vec<PlannedTree>, ExportRefusal>`, `opaque_git_author(&str) -> (String, String)`,
  `commit_parents(&[u8]) -> Result<Vec<String>, _>`, `push_boundary(&[ReceivedPush]) -> Option<&str>`,
  `import_parent_candidates(&str, Option<&str>, &[AncestorExport]) -> Result<ImportParentCandidates, _>`,
  `import_projection_parents(&str, ImportParentCandidates, Option<Vec<String>>, bool) -> Result<Vec<String>, _>` | not
  kept: writing the objects, the keep ref, the `git.map` row, the publication and its intent id (the organ's and the
  spine's); the pseudonym's hash (the core's fingerprint; the spine hands its hex); the rebuilt tree compared with the
  checked tree (the spine compares the written id); the scan row counter (measurement is the core's); a part in git
  wire's byte escape is refused (a part holding NUL). Added: `EXPORT_PATH_MAX_BYTES` (4,096).
- `conflict_tree_drawing` | `crates/oneiron/src/origin/conflict_tree.rs` 18-27, 64-80, 142-212 |
  `draw_conflict_tree(&ConflictClaim, &BTreeMap<String, TreeFile>, &BTreeMap<..>, &BTreeMap<..>) -> Result<BTreeMap<String, TreeFile>, ConflictDrawingRefusal>`,
  `conflict_commit_message(&str) -> String` | not kept: reading the three trees, writing, the keep rows and the
  publication. The old scanned every file of each side for each conflicted path and again to take them out
  (quadratic); here a range of the map. The manifest is written from structs in the old field order.
- `pre_receive_hook` | `SH/hooks.rs` 1-122 and its store half `crates/oneiron-store/src/origin/smart_http/hooks.rs` 1-364 (the
  script, unchanged, in `src/pre_receive_hook.sh`) | `render_pre_receive_hook(u64, u64, bool, bool) -> String`, and the
  names of the hook's files | not kept: making the folder for one request, the mode 0700, publishing the verdict by a
  rename, and removing the folder at the request's end (the organ's host's).
- `served_repository_name` | `SH/paths.rs` 1-56 with `validate_repo_name` of the store half's `paths.rs` 186-211 |
  `check_repo_name(&str) -> Result<(), RepoNameRefusal>`, `repo_dir_name(&str) -> Result<String, _>`,
  `repo_name_of_dir(&str) -> Option<&str>` | not kept: the serving and door roots, resolving and canonicalizing the
  folder, refusing one that escapes the root, "a miss, never an implicit `git init`" (the host's, on the workdir, G38).
- `repository_maintenance` | `SH/maintain.rs` 1-125 and its store half `crates/oneiron-store/src/origin/smart_http/maintain.rs` 1-199 |
  `maintenance_argv(&[&str]) -> Vec<String>`, `config_check_argv() -> Vec<String>`, `gc_argv() -> Vec<String>`,
  `maintenance_env(&str, &str) -> Vec<(String, String)>`, `after_config_check(GitRunEnd) -> Option<GcOutcome>`,
  `after_gc(GitRunEnd) -> GcOutcome`, `MaintenanceTally::count(&mut self, GcOutcome)` | not kept: the repository's
  lock and "a push comes before it", the host's room, the stop, the run as a process group, the 600 s, the 50 ms poll
  and the 5 s grace (the host's and the job `git.maintain`'s).

## Left for the spine

- `SH/mod.rs` (229): module lines and the text of the serve invariants only; each invariant is kept by the module
  named above, or is the spine's: the refusal of a receive-pack whose command section carries `push-cert`, before the
  backend reads a byte, lives in `SH/serve.rs` (a REWRITE row); `take_pkt_line` reads that section.
- `LF/store.rs` (all but 105-147): the objects table, attaching and detaching large files to a ref, the repository's id
  by the core's hash: rows and the Store's large bytes.
- `LF/upload.rs` (all but the size rule): chunks, manifests and the scan are the Store's and Secret's (DROP rows); the
  object cap is not carried.
- `LF/batch_client.rs` 85-334, the loops of upload and download: the broker's requests (G7) around `plan_upload` and
  `plan_download`.
- `LF/path_policy.rs` 95-271: the stored policy, its revision, and the archive's landing.
- `SH/advertise.rs` 365-383: resolving what is published (reads; G3).
- `SH/door_window.rs` 169-420: the window's service and the scan (the host's and Secret's).
- `crates/oneiron/src/origin/export.rs` 97-375: eligibility of a revision (only a finished, verified commit), its
  files and the publication (`code.read`, rows). Its rules for the spine: a revision with no file map is refused, a
  file of another repository is refused, a path twice is refused, a file with no mode takes the default mode; an
  author erased before the seal holds the export (FIX 7348); a mapped revision keeps its stored commit (FIX 5020).
- `crates/oneiron/src/origin/conflict_tree.rs` 29-141: reading, pinning, publishing.
