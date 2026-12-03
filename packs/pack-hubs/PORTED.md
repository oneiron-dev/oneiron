# pack-hubs: the pure modules ported ahead of the first build

Old paths are relative to the old repository at fc850abbb26. Every function takes plain values and gives plain values;
a refusal is `Err(&'static str)` with the old file's words. No clock, random number, thread, file, socket or state.

## One line per module

- `signal` <- `crates/oneiron/src/skill_hub/verdict.rs` (769; lines 26-186 the axes and the receipt, 254-370 clamp and
  newest-wins, 371-435 when the static pass is current, 586-598 the clamp, 741-769 the check and the input digest) |
  `ScanVerdict`, `ScanRisk`, `ScanCompleteness`, `ScanGovernance` (`as_str`, `parse`); `SignalReceipt::new(&str, u64,
  ScanVerdict, ScanRisk, ScanCompleteness, ScanGovernance) -> Result<SignalReceipt>`; `check_provider(&str) -> Result<()>`;
  `receipt_for_keeping(SignalReceipt, kept_at: u64, future_skew_seconds: u64) -> SignalReceipt`;
  `standing_after(&[u64], u64) -> SignalStanding`; `static_scan_is_current(impl IntoIterator<Item=&SignalReceipt>, &str,
  Option<&str>) -> bool`; `static_input_digest(&[&[u8]]) -> String` | not kept: the switch `RESCAN_RECORD_CHANGES` (its `true`
  behaviour is the code; no switch changes what a crate does); the close time of a superseded row (the store's).
- `static_scan` <- `crates/oneiron/src/skill_scan.rs` (385; lines 34-46, 70-90, 120-245) | `static_skill_scan(&[&[u8]], record:
  &[u8], DeclaredSurface, ScanBudget, u64, impl Fn(&[u8]) -> bool) -> SignalReceipt`; `static_pack_scan(&[&[u8]], u64, impl
  Fn(&[u8]) -> bool) -> SignalReceipt` | not kept: the activation posture and its risk dial (lines 47-70, 91-118, 256-384): a
  signal holds no take (design choice 8; the fit step of `skills` decides); the credential detector is handed in.
- `advisory` <- `crates/oneiron/src/skill_hub/osv.rs` (362; lines 12-48, 117-166, 169-248, 300-360) | `DependencyCoordinate::check`;
  `dependency_inventory(&[(&str, &[u8])]) -> Result<Vec<DependencyCoordinate>>`; `advisory_request_bodies(&[DependencyCoordinate],
  batch: usize) -> Result<Vec<Vec<u8>>>`; `read_advisory_answer(status: u16, &[u8], count: usize, max_bytes: usize) ->
  Result<Vec<Vec<String>>>`; `advisory_outcome(usize, Option<Result<Vec<Vec<String>>>>, bool, u64) -> (DependencyScanStatus,
  Vec<String>, Option<SignalReceipt>)` | not kept: the HTTP client and its 3 and 5 s limits (the broker's); the query that sends
  nothing for a local hub (the brief: not carried).
- `package_tree` <- `crates/oneiron-store/src/write_envelope/skill_record/identity.rs` (lines 15, 70-107, 121-139) |
  `check_tree_path(&str) -> Result<()>`; `check_tree_paths(impl IntoIterator<Item=&str>) -> Result<()>` | not kept: the tree hash
  itself (the core's fingerprint).
- `skill_archive` <- `crates/oneiron/src/skill_hub/skill_archive.rs` (304, whole) with `package_work.rs` (33) and
  `encoded_file_bytes` of the old package codec | `PackageBounds::DEFAULT`; `read_skill_archive(&[u8], &PackageBounds) ->
  Result<Vec<PackageFile>>`; `encoded_file_bytes(usize, usize) -> usize` | changed: FIX 10100 read every file in 1,000-file steps
  under the host's deadline and refused no count; a body has no deadline, so the count has the ceiling `max_files`
  (`hubs.package.max_files`), and tar headers and padding count against the expanded bound (before, only the deadline ended a
  gzip of endless empty headers). A link finds its target in an index (the old scanned the files once per link). The paths' check the old fetcher
  made right after an archive (`package_tree`) is made by the reader.
- `hub_index` <- `crates/oneiron/src/skill_hub/http_fetch.rs` (435; lines 18-75, 99-195, 252-265, 286-435) |
  `read_bounded_answer(u16, &[u8], usize) -> Result<&[u8]>`; `checked_hub_url(&str) -> Result<url::Url>`;
  `same_origin_url(&url::Url, &str) -> Result<url::Url>`; `read_hub_index(&[u8], max_bytes: usize) -> Result<HubListing>`;
  `content_hash_pin(&HubPin) -> Result<&str>`; `native_files_to_fetch(&NativeIndex, &url::Url, &str, &str) ->
  Result<(ExpectedPackage, FilesToFetch)>`; `well_known_to_fetch(&WellKnownIndex, &url::Url, &str) ->
  Result<(ExpectedPackage, WellKnownFetch)>`; `check_digest(Option<&str>, &[u8]) -> Result<()>`; `FetchBudget::{next_limit,
  took}`; `check_identity(&ExpectedPackage, &str, &str, &str) -> Result<()>` | not kept: the client, its 5 and 20 s limits and the
  60 and 120 s deadlines (the broker's); the hub id of a fetch (the body compares the row's).
- `ref_policy` <- `crates/oneiron/src/skill_hub/ref_sync.rs` (317; lines 21-63, 184-222) with `HubPin`, `HubSyncPolicy`,
  `HubRef`, the kind and the text check of `crates/oneiron-store/src/write_envelope/skill_source/hub_record.rs` |
  `check_hub_text(&str, &'static str) -> Result<()>`; `check_content_hash_hex(&str) -> Result<()>`; `HubPin::{pin_type, check}`;
  `HubSyncPolicy::allows_automatic_update`; `check_policy_pin(HubSyncPolicy, &HubPin) -> Result<()>`; `policy_of_pin(&HubPin) ->
  Result<HubSyncPolicy>`; `FollowedRef::{check, after_seen, after_taken}` (the old `latest_trusted` is `latest_taken`) | not kept: `same_hub_ref` and `same_hub_alias` of
  `index.rs` (equality of (hub, ref) and (hub, ref, pin): the key of the rows); the trust tier (the label decides nothing).
- `update_proposal` <- `crates/oneiron/src/skill_hub/doors/sync_query.rs` (182; the decision of lines 19-180) with
  `check_proposed_package` of `doors/update_settlement.rs` (lines 310-328) and `is_same_or_narrower_than` of the old package
  form | `CapabilitySurface::is_same_or_narrower_than`; `UpdateProposal::same_update`; `plan_update(HubSyncPolicy, Option<bool>,
  bool, bool, bool) -> UpdatePlan`; `job_may_take(HubSyncPolicy, bool) -> bool`; `check_refetched_package(&UpdateProposal, &str,
  &str, &CapabilitySurface) -> Result<()>` | not kept: the advisory lookup made for a local hub (the brief's lines 74 to 96).
- `first_hub` <- `crates/oneiron/src/skill_hub/default_hub.rs` (662; lines 24, 293-326, 600-662) with the seed rule of
  `crates/oneiron/src/store/default_skill_hub.rs` (lines 18-27) and `default_skill_present_in_txn` of the old `bootstrap.rs` |
  `FIRST_HUB_COMMIT`, `FIRST_HUB_KIND`, `FIRST_HUB_POLICY`; `first_hub_needs_seed(bool, bool) -> bool`;
  `restore_candidates(impl IntoIterator<Item=&str>) -> impl Iterator<Item=&str>`; `default_is_present(impl IntoIterator<Item=
  &HeldSkill>, &str, &str, (&str, &str, &HubPin)) -> bool` | not kept: the first hub's endpoint (an address the commit hook
  refuses in this repository; the spine takes it from its lead); the library and first-party pack constants (data of the packs
  that use them).

## What the spine of the first build did with what was left

- `adapter.rs`: the trait is the port `hubs.transport` (operations `fetch` and `list`, filled by the pack a hub's row
  names); the pack's own index over HTTP is `body/http_index.rs`, on the functions of `hub_index`.
- `http_fetch.rs`: `fetch_tree` and `well_known_files` are `body/http_index.rs`; `discover` lists a discovery index by
  name alone and sifts every listing in the pack (the words of `hubs.search` alone go to a filler); `check_identity` is the taker's to call: what the index says is handed on as `Fetched::expected`.
- `ref_sync.rs`: the row `hubs.ref` and the verb `hubs.ref.set` (`body/hub_rows.rs`); "seen" and "taken" hold content
  hashes. `HubPin` became a plain enum: a port's form is postcard, which reads no tag by name.
- `index.rs`, `source_carrier.rs`, `source_custody.rs`: the keys of `hubs.package` (under its hub, by ref and hash) and
  `hubs.origin` (by hash, hub and ref) in `body/mod.rs`, written by `body/package.rs`; the bytes are the core's large
  bytes, shared by their hash; a take writes its holder on the origin row (`body/take.rs`).
- `git_fetch.rs` (`normalize_endpoint`, `github_shorthand`, `normalize_local_endpoint`): the endpoint rules alone, as
  `hub_index::checked_git_endpoint` and `checked_local_endpoint`, called by `hubs.put`. Not kept: making a path
  canonical and asking whether the folder exists (a pack opens no file: the host's reader, when it is built).
- `verdict.rs`: the keeping of a receipt (`body/scan.rs`, `keep`), one row per hash and scanner.
- `package_codec.rs`: a package's stored form is the postcard of its files in large bytes; its content hash is the old
  tree hash (`package_tree::tree_hash`, pinned by the old kept vectors).
- `doors/update_settlement.rs`: `body/update.rs`. The settlement names its proposal and its ref and is refused when
  either changed (the old door's "proposal pin changed", "proposal changed during its fetch", "ref policy changed").
  `check_refetched_package` is not called: the proposed package is kept, for its ref, at the look.
- `archive.rs`, `store/default_skill_hub.rs`: not started (the first hub; NOTES.md).
- `static_scan`: the credential detector is the core's, in a crate a pack cannot name: need HUB-N1.
