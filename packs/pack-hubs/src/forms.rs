//! The pack's forms: the arguments inside the core's frame, the output bytes of each verb, the request and the
//! answer of each port's operation, and the bodies of its rows. Postcard, fields in the order written here. A
//! filler of a port spells the port's forms again in its own crate and compares the bytes. The forms another pack
//! asks with (a hash's origins, a pin, the input of a verb that takes nothing) are in the crate `forms-hubs`.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
pub use core_pack_api::declaration::{BundleMember, PackageRow, ResolvedMember};
use serde::{Deserialize, Serialize};

pub use crate::hub_index::ExpectedPackage;
pub use crate::ref_policy::{HubKind, HubPin, HubSyncPolicy};
pub use crate::signal::{ScanCompleteness, ScanGovernance, ScanRisk, ScanVerdict};
pub use crate::skill_archive::PackageFile;
pub use forms_hubs::{
    BundleManifest, Nothing, OriginRow, PackOwnerEdge, PackOwnerKind, PackRef, PackageArgs, RepoRecord, RepoSourceClass,
};

pub mod names {
    use core_pack_api::base::register::Name;
    pub const HUB_PUT: Name = Name::new("hubs.form.hub_put");
    pub const HUB_ARGS: Name = Name::new("hubs.form.hub_args");
    pub const HUB_DONE: Name = Name::new("hubs.form.hub_done");
    pub const REF_SET: Name = Name::new("hubs.form.ref_set");
    pub const REF_ARGS: Name = Name::new("hubs.form.ref_args");
    pub const PACKAGE_ARGS: Name = Name::new("hubs.form.package_args");
    pub const PACKAGE_OF_REF: Name = Name::new("hubs.form.package_of_ref");
    pub const PACKAGE_DONE: Name = Name::new("hubs.form.package_done");
    pub const SCANNED: Name = Name::new("hubs.form.scanned");
    pub const SHIPPED_MEMBER_TAKE: Name = Name::new("hubs.form.shipped_member_take");
    pub const TAKE_DONE: Name = Name::new("hubs.form.take_done");
    pub const DISCOVER: Name = Name::new("hubs.form.discover");
    pub const UPDATE_SETTLE: Name = Name::new("hubs.form.update_settle");
    pub const UPDATE_SETTLED: Name = Name::new("hubs.form.update_settled");
    pub const UPDATES_CHECKED: Name = Name::new("hubs.form.updates_checked");
    pub const UPDATES: Name = Name::new("hubs.form.updates");
    pub const NOTHING: Name = Name::new("hubs.form.nothing");
    pub const HUBS: Name = Name::new("hubs.form.hubs");
    pub const ORIGINS: Name = Name::new("hubs.form.origins");
    pub const SIGNALS: Name = Name::new("hubs.form.signals");
    /// The port `hubs.transport`.
    pub const LIST_REQUEST: Name = Name::new("hubs.form.list_request");
    pub const LISTING: Name = Name::new("hubs.form.listing");
    pub const FETCH_REQUEST: Name = Name::new("hubs.form.fetch_request");
    pub const FETCHED_PACKAGE: Name = Name::new("hubs.form.fetched_package");
    /// The port `hubs.scanner`.
    pub const SCAN_REQUEST: Name = Name::new("hubs.form.scan_request");
    pub const SIGNAL: Name = Name::new("hubs.form.signal");
    /// The port `hubs.taker`.
    pub const FETCHED: Name = Name::new("hubs.form.fetched");
    pub const TAKEN: Name = Name::new("hubs.form.taken");
    /// A request that leaves the vault and its answer: the contract's `RequestFrame` and `FarAnswer`.
    pub const REQUEST_FRAME: Name = Name::new("hubs.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("hubs.form.far_answer");
    /// The verbs `hubs.repo.*` and `hubs.bundle.*`.
    pub const REPO_ADD: Name = Name::new("hubs.form.repo_add");
    pub const REPO_SEEN: Name = Name::new("hubs.form.repo_seen");
    pub const REPO_LIST: Name = Name::new("hubs.form.repo_list");
    pub const REPO_REMOVE: Name = Name::new("hubs.form.repo_remove");
    pub const REPO_REMOVED: Name = Name::new("hubs.form.repo_removed");
    pub const REPO_SYNC: Name = Name::new("hubs.form.repo_sync");
    pub const REPO_SYNCED: Name = Name::new("hubs.form.repo_synced");
    pub const BUNDLE_LIST_ARGS: Name = Name::new("hubs.form.bundle_list_args");
    pub const BUNDLE_LIST: Name = Name::new("hubs.form.bundle_list");
    pub const BUNDLE_PREVIEW: Name = Name::new("hubs.form.bundle_preview");
    pub const BUNDLE_PLAN: Name = Name::new("hubs.form.bundle_plan");
    pub const BUNDLE_INSTALL: Name = Name::new("hubs.form.bundle_install");
    pub const BUNDLE_INSTALLED: Name = Name::new("hubs.form.bundle_installed");
    pub const BUNDLE_ENABLE: Name = Name::new("hubs.form.bundle_enable");
    pub const BUNDLE_ENABLED: Name = Name::new("hubs.form.bundle_enabled");
    pub const BUNDLE_REMOVE: Name = Name::new("hubs.form.bundle_remove");
    pub const BUNDLE_REMOVED: Name = Name::new("hubs.form.bundle_removed");
    pub const PACK_PIN: Name = Name::new("hubs.form.pack_pin");
    pub const PACK_PINNED: Name = Name::new("hubs.form.pack_pinned");
}

/// The label an Owner gave a hub. It changes how a card reads and decides nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HubTrust {
    Verified,
    Community,
    Untrusted,
}

/// What the static pass says of a package: three of a signal's axes, as a taker's fit step reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaticScan {
    pub verdict: ScanVerdict,
    pub risk: ScanRisk,
    pub governance: ScanGovernance,
}

/// What a hub's row says, as a transport is handed it. The body of a `hubs.hub` row's fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubSeen {
    pub hub: Id,
    pub name: String,
    pub kind: HubKind,
    pub endpoint: String,
    pub trust: HubTrust,
    /// The pack that fills `hubs.transport` for this hub; none: this pack's own transport of `kind`.
    pub filler: Option<Name>,
}

// ---- the port `hubs.transport` (operations `list` and `fetch`, filled by the pack a hub's row names) ----

/// The request of `hubs.transport.list`: the hub and, for a search, the words the caller typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListRequest {
    pub hub: HubSeen,
    pub query: Option<String>,
}

/// One entry a hub lists: a locator, not a pinned package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedEntry {
    pub ref_string: String,
    pub name: String,
    pub version: String,
    /// The lowercase hex of the content hash the hub states for it, when it states one.
    pub content_hash: Option<String>,
}

/// The answer of `hubs.transport.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub entries: Vec<ListedEntry>,
}

/// The request of `hubs.transport.fetch`: one ref of the hub, with the pin the ref's row holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchRequest {
    pub hub: HubSeen,
    pub ref_string: String,
    pub pin: HubPin,
}

/// The answer of `hubs.transport.fetch`: the package's files, each path once, and the commit or hash the hub
/// resolved the ref to. What a transport answers is data: this pack checks the paths, the bounds and the pin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchedPackage {
    pub files: Vec<PackageFile>,
    pub revision: String,
    /// What the hub's listing says the package is (its name, its description, its version when it names one);
    /// none when the transport's listing says nothing of it.
    pub expected: Option<ExpectedPackage>,
}

// ---- the port `hubs.scanner` (operation `scan`) ----

/// The request of `hubs.scanner.scan`: a package's kind and files. It names no hub and no hash, so bytes saved by
/// hand are scanned the same way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanRequest {
    pub kind: Name,
    pub files: Vec<PackageFile>,
}

/// The answer of `hubs.scanner.scan`, and the body of a `hubs.signal` row: what one scanner said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signal {
    /// The scanner's own name.
    pub provider: String,
    /// The scan's time in seconds since 1 January 1970, as the scanner states it.
    pub scanned_at: u64,
    pub verdict: ScanVerdict,
    pub risk: ScanRisk,
    pub completeness: ScanCompleteness,
    pub governance: ScanGovernance,
    /// The ids of the advisories found for the package's dependencies; empty for a scanner that looks up none.
    pub advisory_ids: Vec<String>,
}

// ---- the port `hubs.taker` (operation `take`, filled by the pack whose rows the package becomes) ----

/// The request of `hubs.taker.take`: fetched bytes of one kind, with what this pack knows of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fetched {
    /// The kind of the taker's rows the package becomes (`skills.skill`, `agentdef.definition`).
    pub kind: Name,
    /// The package's main file: `SKILL.md` of a skill, the one file of a definition.
    pub bytes: Vec<u8>,
    /// Every other file of the package, in path order; empty for a package of one file.
    pub files: Vec<PackageFile>,
    /// The lowercase hex of the package's content hash.
    pub content_hash: String,
    /// Where the bytes came from, `<the hub's name>:<the ref>`.
    pub hub_ref: String,
    pub trust: HubTrust,
    /// With `SCAN_ON_TAKE` (`hubs.scan.on_take`) off, a take skips a new scan but still supplies
    /// the standing static scan result for this hash. `None` means the selected provider has no
    /// standing result for this hash.
    pub scan: Option<StaticScan>,
    /// The ids of the advisories that stand for this hash.
    pub advisory_ids: Vec<String>,
    /// What the hub's listing said the package is. The taker reads the package's own record and refuses a package
    /// whose name, description or named version is another ("package identity or index metadata drift").
    pub expected: Option<ExpectedPackage>,
}

/// The answer of `hubs.taker.take`: the taker's new version and the state it landed in, by the taker's own word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub version: Id,
    pub state: Name,
}

// ---- the verbs ----

/// The input of `hubs.put`: a hub by the name an Owner gives it. Every put makes a new hub (its id comes from the
/// act); a hub is changed by `hubs.remove` and a new `hubs.put`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubPut {
    pub name: String,
    pub kind: HubKind,
    pub endpoint: String,
    pub trust: HubTrust,
    pub filler: Option<Name>,
}

/// The input of `hubs.remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubArgs {
    pub hub: Id,
}

/// The output of `hubs.put`, `hubs.remove` and `hubs.ref.set`: the hub and how many refs it has after the act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubDone {
    pub hub: Id,
    pub refs: u32,
}

/// The input of `hubs.ref.set`: what is followed and how. `kind` is the kind of the taker's rows it becomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefSet {
    pub hub: Id,
    pub ref_string: String,
    pub pin: HubPin,
    pub policy: HubSyncPolicy,
    /// Whether an update that needs nothing more is taken without a person.
    pub take_updates: bool,
    pub kind: Name,
    /// The pack that fills `hubs.taker` for this ref's packages.
    pub taker: Name,
}

/// The input of `hubs.fetch` and `hubs.update.check`: one followed ref.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefArgs {
    pub hub: Id,
    pub ref_string: String,
}

impl FetchedPackage {
    /// Resolve the same member whether the transport fetched the repository here or elsewhere.
    /// Hashing and the taker both see paths relative to the selected tree, not its neighbours.
    pub(crate) fn resolve_member(&mut self, member: &BundleMember) -> Result<(), &'static str> {
        crate::package_tree::check_tree_paths(self.files.iter().map(|file| file.path.as_str()))?;
        self.files.retain_mut(|file| {
            let Some(path) = crate::hub_index::member_file(member, &file.path) else {
                return false;
            };
            file.path = path.to_owned();
            true
        });
        if !self
            .files
            .iter()
            .any(|file| file.path == member.member_path)
        {
            return Err("bundle member missing at the resolved commit");
        }
        Ok(())
    }
}

/// The input of `hubs.take`, `hubs.drop` and `hubs.scan`: ONE fetched package, by the hub and the ref it was
/// fetched from and its hash. The same bytes fetched from two refs are two packages: each has its own kind and
/// taker, and a take or a drop of one leaves the other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageOfRef {
    pub hub: Id,
    pub ref_string: String,
    pub content_hash: String,
}

/// `hubs.take_shipped`: one declared member, with paths relative to its root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShippedMemberTake {
    pub pack: Name,
    pub folder: String,
    pub member: String,
    pub files: Vec<PackageFile>,
}

/// The output of `hubs.fetch` and `hubs.drop`: the hash, and what the act changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageDone {
    pub content_hash: String,
    /// `fetch`: a package row was written (false: this hub and ref held these bytes already). `drop`: a row was dropped.
    pub package_changed: bool,
    /// `fetch`: an origin row was written (false: this hub and ref were known for the hash).
    pub origin_written: bool,
}

/// The stored form of a `hubs.signal` row: the signal, and what the old receipt kept beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalRow {
    pub signal: Signal,
    /// What the scanner declared when the clamp of a stamp from the future changed it.
    pub scanned_at_declared: Option<u64>,
    /// The static pass's input digest: the pass is current while the bytes it read are these.
    pub static_input_digest: Option<String>,
}

/// The output of `hubs.take`: the hash taken and the taker's answer; `taken` is none when the taker's act is done
/// and its answer is not at hand (the take ran again after a hold).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeDone {
    pub content_hash: String,
    pub taken: Option<Taken>,
}

/// The output of `hubs.scan`: how many signals stand for the hash after the act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scanned {
    pub signals: u32,
}

/// The input of `hubs.discover`: a hub and, for a search, the words the caller typed. The output is a [`Listing`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discover {
    pub hub: Id,
    pub query: Option<String>,
}

/// Where a proposed update stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateState {
    Proposed,
    Taken,
    Declined,
}

/// The body of a `hubs.update` row: a newer hash seen at a followed ref for something that was taken from it.
/// One row per ref.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateRow {
    pub hub: Id,
    pub ref_string: String,
    /// The hash in use (the latest taken) when the newer one was seen, and the newer one.
    pub in_use: String,
    pub content_hash: String,
    pub state: UpdateState,
}

/// The input of `hubs.update.settle`: the answer to ONE proposed update, named exactly as `hubs.updates` showed
/// it. A proposal that replaced the one shown, or a ref whose row changed since (its pin, its policy, what was
/// taken from it), refuses the settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSettle {
    pub hub: Id,
    pub ref_string: String,
    pub take: bool,
    /// The proposal that was shown ([`UpdateSeen::proposal`]) and the followed ref's row as it stood then.
    pub proposal: Id,
    pub ref_version: Id,
}

/// One entry of the output of `hubs.updates` (`Vec<UpdateSeen>`): an update row, and what a settlement of it names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSeen {
    pub update: UpdateRow,
    /// The version of the proposal's row: another proposal, or this one in another state, is another id.
    pub proposal: Id,
    /// The version of the followed ref's row.
    pub ref_version: Id,
}

/// The output of `hubs.update.settle`: where the update stands, and the taker's answer when it was taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSettled {
    pub state: UpdateState,
    pub taken: Option<Taken>,
}

/// The output of `hubs.update.check` (one ref) and of the job `hubs.update` (every followed ref the act may see).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatesChecked {
    /// The refs looked at, the proposals written, and the refs whose look was refused (a hub that did not
    /// answer, a pin the bytes did not match).
    pub refs: u32,
    pub proposed: u32,
    pub refused: u32,
}

/// One hub in the output of `hubs.list` (`Vec<HubListed>`), with the refs followed under it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubListed {
    pub hub: HubSeen,
    pub refs: Vec<RefRow>,
}

/// The body of a `hubs.ref` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefRow {
    pub ref_string: String,
    pub pin: HubPin,
    pub policy: HubSyncPolicy,
    pub take_updates: bool,
    pub kind: Name,
    pub taker: Name,
    /// The latest content hash a fetch saw, and the latest one taken: kept apart.
    pub latest_seen: Option<String>,
    pub latest_taken: Option<String>,
}

/// The body of a `hubs.origin` row: the origin, and the durable link a take leaves to its holder. The link
/// outlives the hub's ref row: an origin with a holder is what was taken, and a drop does not delete it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginKept {
    pub content_hash: String,
    pub hub: Id,
    pub ref_string: String,
    pub pin: HubPin,
    pub revision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<OriginHolder>,
}

/// Who holds what was taken from an origin: the pack that took it, and the version its answer named (none when
/// the taker's answer was not at hand).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginHolder {
    pub taker: Name,
    pub version: Option<Id>,
}

impl OriginKept {
    /// The origin as `hubs.origin` answers it.
    pub fn origin(self) -> OriginRow {
        OriginRow { content_hash: self.content_hash, hub: self.hub, ref_string: self.ref_string, pin: self.pin, revision: self.revision }
    }
}

impl RefRow {
    /// The row as the ported rules of a followed ref read it.
    pub fn followed(&self) -> crate::ref_policy::FollowedRef {
        crate::ref_policy::FollowedRef { ref_string: self.ref_string.clone(), pin: self.pin.clone(), policy: self.policy, latest_seen: self.latest_seen.clone(), latest_taken: self.latest_taken.clone() }
    }
}

impl SignalRow {
    /// The stored row of a receipt, with the advisories it found.
    pub fn of(receipt: crate::signal::SignalReceipt, advisory_ids: Vec<String>) -> SignalRow {
        let signal = Signal { provider: receipt.provider, scanned_at: receipt.scanned_at, verdict: receipt.verdict, risk: receipt.risk, completeness: receipt.completeness, governance: receipt.governance, advisory_ids };
        SignalRow { signal, scanned_at_declared: receipt.scanned_at_declared, static_input_digest: receipt.static_input_digest }
    }

    /// The receipt the ported rules read.
    pub fn receipt(&self) -> crate::signal::SignalReceipt {
        let s = &self.signal;
        crate::signal::SignalReceipt { provider: s.provider.clone(), scanned_at: s.scanned_at, verdict: s.verdict, risk: s.risk, completeness: s.completeness, governance: s.governance, scanned_at_declared: self.scanned_at_declared, static_input_digest: self.static_input_digest.clone() }
    }
}

// ---- bundles of packs, their owners, and the repositories they come from ----

/// What a static scan of a whole bundle said, and whether an install is stopped by it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleScanSummary {
    pub verdict: ScanVerdict,
    pub completeness: ScanCompleteness,
    pub risk: ScanRisk,
    pub governance: ScanGovernance,
    /// The digest of what was read: other content is another digest, and another plan.
    pub scan_input_digest: String,
    pub blocked: bool,
    pub blocked_reason: Option<String>,
}

/// What is known of the signature over a sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignatureStanding {
    Absent,
    /// A signature came whose key is not one this vault was told to trust, or that this build could not check. It proves
    /// nothing. One that was checked and does not stand refuses the sync.
    Unchecked,
    /// The repository's trusted key signed this content.
    Verified,
}

/// One owner of a pack, as it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackOwner {
    pub owner_kind: PackOwnerKind,
    pub owner_id: String,
}

impl PackOwner {
    pub fn of(edge: &PackOwnerEdge) -> PackOwner {
        PackOwner { owner_kind: edge.owner_kind, owner_id: edge.owner_id.clone() }
    }
}

/// A pack that stays, and who keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackKept {
    pub pack_id: String,
    pub owners: Vec<PackOwner>,
}

/// The input of `hubs.repo.add`. What is left out follows from the rest: a remote address is read over git, a folder as a
/// folder, and the policy is the one the pin implies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoAddArgs {
    pub url: String,
    pub pin: Option<HubPin>,
    pub display_name: Option<String>,
    pub kind: Option<HubKind>,
    pub source_class: Option<RepoSourceClass>,
    pub policy: Option<HubSyncPolicy>,
    pub trusted_pubkey_hex: Option<String>,
    pub require_signed: Option<bool>,
}

/// One repository as it is shown. The shipped catalogue stands in the list too, as `protected`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoSeen {
    pub repo_id: String,
    pub name: String,
    pub url: String,
    pub pin: HubPin,
    pub policy: HubSyncPolicy,
    pub trust: HubTrust,
    pub protected: bool,
    pub require_signed: bool,
    pub signature: SignatureStanding,
    /// The revision and the digest of the last sync, and its moment in milliseconds since 1 January 1970.
    pub revision: Option<String>,
    pub index_digest: Option<String>,
    pub synced_at: Option<u64>,
    pub bundle_count: u32,
    pub blocked_bundles: u32,
    /// Whether a bundle of it waits for an approval.
    pub approval_required: bool,
}

/// The output of `hubs.repo.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoListOut {
    pub repos: Vec<RepoSeen>,
}

/// The input of `hubs.repo.remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRemoveArgs {
    pub repo_id: String,
}

/// The output of `hubs.repo.remove`: the bundles of it that stay installed, with where they came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRemoveOut {
    pub repo_id: String,
    /// False: no such repository was linked, and nothing changed.
    pub removed: bool,
    pub kept_bundles: Vec<String>,
}

/// One pack a repository brings: its files, and the powers it says it will ask for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoPackPayload {
    pub pack_id: String,
    pub files: Vec<PackageFile>,
    pub requested_powers: Vec<String>,
}

/// One bundle a repository brings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoBundlePayload {
    pub manifest: BundleManifest,
    pub packs: Vec<RepoPackPayload>,
}

/// Everything one sync brings. `revision` is the word of whoever read the repository: a commit pin is held against it,
/// and every file against the hash its manifest names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoSyncPayload {
    pub revision: String,
    pub bundles: Vec<RepoBundlePayload>,
    /// An Ed25519 signature over the sync's digest, and the key that made it.
    pub signature_hex: Option<String>,
    pub publisher_pubkey_hex: Option<String>,
}

/// The input of `hubs.repo.sync`: the repository, and what the host read of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoSyncArgs {
    pub repo_id: String,
    pub payload: Option<RepoSyncPayload>,
}

/// One bundle a sync staged. It is offered and not installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleStaged {
    pub bundle_id: String,
    pub manifest_digest: String,
    pub scan_summary: BundleScanSummary,
    pub requested_powers: Vec<String>,
    /// Whether an install of it needs an approval: always so for one that is not installed.
    pub approval_required: bool,
}

/// The output of `hubs.repo.sync`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoSyncOut {
    pub repo: RepoSeen,
    pub staged: Vec<BundleStaged>,
    /// Bundles an earlier sync staged and this one does not bring. One that is installed stays installed.
    pub dropped: Vec<String>,
}

/// The input of `hubs.bundle.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleListArgs {
    pub installed_only: Option<bool>,
}

/// One pack of a bundle as it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSeen {
    pub pack_id: String,
    pub pin: HubPin,
    /// Its owners now.
    pub ref_count: u32,
    /// The other bundles that name it, installed or not.
    pub shared_with: Vec<String>,
    pub direct_pinned: bool,
    /// Whether an owner wants it on.
    pub wanted_on: bool,
    /// The vault keeps it whatever bundle goes.
    pub system_protected: bool,
}

/// One bundle as it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleSeen {
    pub bundle_id: String,
    pub name: String,
    pub description: String,
    pub publisher: String,
    pub revision: String,
    pub packs: Vec<PackSeen>,
    pub tags: Vec<String>,
    pub requested_powers: Vec<String>,
    pub manifest_digest: String,
    pub origin_hub: String,
    pub trust: HubTrust,
    pub installed: bool,
    pub enabled: bool,
    pub installed_revision: Option<String>,
    /// None for a bundle that ships with the engine: nothing of it came from outside.
    pub scan_summary: Option<BundleScanSummary>,
    pub approval_required: bool,
}

/// The output of `hubs.bundle.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleListOut {
    pub bundles: Vec<BundleSeen>,
}

/// What a plan is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BundleAct {
    /// An install, or an upgrade of what is installed.
    Install,
    Remove,
}

/// The input of `hubs.bundle.preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundlePreviewArgs {
    pub bundle_id: String,
    pub act: BundleAct,
    /// See [`BundleInstallArgs::packs_already_present`].
    pub packs_already_present: Option<Vec<String>>,
}

/// The output of `hubs.bundle.preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundlePlanOut {
    pub bundle_id: String,
    pub act: BundleAct,
    /// The act would change nothing.
    pub already_satisfied: bool,
    /// Packs to take into the catalogue, those included that are there at another pin or version than is asked for now.
    pub packs_to_install: Vec<String>,
    pub packs_already_shared: Vec<PackKept>,
    pub packs_to_remove: Vec<String>,
    pub packs_kept_by_others: Vec<PackKept>,
    pub requested_powers: Vec<String>,
    pub widening_powers: Vec<String>,
    pub scan_summary: Option<BundleScanSummary>,
    pub scan_blocked: bool,
    pub requires_checkin: bool,
    /// What an approval names. Empty for a removal, which asks for none.
    pub plan_digest: String,
}

/// The input of `hubs.bundle.install`, which also brings an installed bundle to the revision that is offered now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleInstallArgs {
    pub bundle_id: String,
    /// The digest of the plan that was approved.
    pub approval_plan_digest: Option<String>,
    /// The same digest again, from a person who saw that the scan stops this plan and takes the risk.
    pub risk_ack_digest: Option<String>,
    /// The packs the vault's catalogue holds already, from the host. One of them that no bundle and no pin owned is kept
    /// by a pin of the person's own from now on, so that a later removal of the bundle does not name it.
    pub packs_already_present: Option<Vec<String>>,
}

/// The output of `hubs.bundle.install`: what the bundle owns from now on. This pack keeps who owns what; to put the packs
/// of `packs_to_install` into the catalogue, and to take those of `packs_to_remove` out, is the host's, by the core's
/// own verbs and their own asks. A pack of `packs_to_install` may be there already, at another pin or version: it is
/// then replaced by the one named here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleInstallOut {
    pub bundle_id: String,
    pub revision: String,
    pub plan_digest: String,
    /// Nothing was written: this revision stood already.
    pub already_installed: bool,
    pub packs_to_install: Vec<PackRef>,
    pub packs_already_shared: Vec<PackKept>,
    pub packs_to_remove: Vec<String>,
    pub kept_shared_packs: Vec<PackKept>,
}

/// The input of `hubs.bundle.set_enabled`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleEnableArgs {
    pub bundle_id: String,
    pub enabled: bool,
}

/// The output of `hubs.bundle.set_enabled`: the packs whose last wish turned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleEnableOut {
    pub bundle_id: String,
    pub enabled: bool,
    pub packs_enabled: Vec<String>,
    pub packs_disabled: Vec<String>,
}

/// The input of `hubs.bundle.remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleRemoveArgs {
    pub bundle_id: String,
}

/// The output of `hubs.bundle.remove`: the packs nobody owns any more, and those somebody keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleRemoveOut {
    pub bundle_id: String,
    /// False: it was not installed, and nothing changed.
    pub was_installed: bool,
    pub removed_packs: Vec<String>,
    pub kept_shared_packs: Vec<PackKept>,
}

/// The input of `hubs.bundle.pin_pack` and `hubs.bundle.unpin_pack`, which reads no pin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackPinArgs {
    pub pack_id: String,
    pub pin: Option<HubPin>,
}

/// The output of both: who owns the pack after the act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackPinOut {
    pub pack_id: String,
    pub direct_pinned: bool,
    pub owners: Vec<PackOwner>,
    /// The pack, when nobody owns it after an unpin.
    pub removed_packs: Vec<String>,
}

/// The body of a `hubs.repo` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRow {
    pub repo: RepoRecord,
    pub signature: SignatureStanding,
    pub synced_at: Option<u64>,
}

/// The body of a `hubs.repo_bundle` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoBundleRow {
    pub repo_id: String,
    pub manifest: BundleManifest,
    pub scan: BundleScanSummary,
    pub requested_powers: Vec<String>,
    pub approval_required: bool,
}

/// Where an installed bundle came from. It stays when the repository's link goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleProvenance {
    pub repo_id: String,
    pub canonical_url: String,
    pub pin: HubPin,
    pub revision: Option<String>,
    pub index_digest: Option<String>,
    pub signature: SignatureStanding,
}

/// The body of a `hubs.bundle` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleRow {
    pub manifest: BundleManifest,
    pub enabled: bool,
    /// The powers that were approved with it.
    pub approved_powers: Vec<String>,
    pub scan: Option<BundleScanSummary>,
    pub plan_digest: String,
    /// None for a bundle that ships with the engine.
    pub provenance: Option<BundleProvenance>,
    pub installed_at: u64,
}

/// The body of a `hubs.bundle_approval` row: who let which exact plan through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleApprovalRow {
    pub bundle_id: String,
    pub plan_digest: String,
    pub revision: String,
    pub manifest_digest: String,
    pub requested_powers: Vec<String>,
    /// Whether the risk a scan found was taken with it.
    pub risk_taken: bool,
    pub approved_by: Id,
    pub approved_at: u64,
}

/// The one row every change of ownership moves, so that two changes at once are never both made from the same edges.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnershipRevision {
    pub revision: u64,
}

/// Each declared form once, including forms shared by verbs and port operations.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<HubPut>(names::HUB_PUT);
    w.form::<HubArgs>(names::HUB_ARGS);
    w.form::<HubDone>(names::HUB_DONE);
    w.form::<RefSet>(names::REF_SET);
    w.form::<RefArgs>(names::REF_ARGS);
    w.form::<PackageArgs>(names::PACKAGE_ARGS);
    w.form::<PackageOfRef>(names::PACKAGE_OF_REF);
    w.form::<PackageDone>(names::PACKAGE_DONE);
    w.form::<Scanned>(names::SCANNED);
    w.form::<ShippedMemberTake>(names::SHIPPED_MEMBER_TAKE);
    w.form::<TakeDone>(names::TAKE_DONE);
    w.form::<Discover>(names::DISCOVER);
    w.form::<UpdateSettle>(names::UPDATE_SETTLE);
    w.form::<UpdateSettled>(names::UPDATE_SETTLED);
    w.form::<UpdatesChecked>(names::UPDATES_CHECKED);
    w.form::<Vec<UpdateSeen>>(names::UPDATES);
    w.form::<Nothing>(names::NOTHING);
    w.form::<Vec<HubListed>>(names::HUBS);
    w.form::<Vec<OriginRow>>(names::ORIGINS);
    w.form::<Vec<Signal>>(names::SIGNALS);

    w.form::<ListRequest>(names::LIST_REQUEST);
    w.form::<Listing>(names::LISTING);
    w.form::<FetchRequest>(names::FETCH_REQUEST);
    w.form::<FetchedPackage>(names::FETCHED_PACKAGE);
    w.form::<ScanRequest>(names::SCAN_REQUEST);
    w.form::<Signal>(names::SIGNAL);
    w.form::<Fetched>(names::FETCHED);
    w.form::<Taken>(names::TAKEN);
    w.form::<core_pack_api::RequestFrame>(names::REQUEST_FRAME);
    w.form::<core_pack_api::FarAnswer>(names::FAR_ANSWER);

    w.form::<RepoAddArgs>(names::REPO_ADD);
    w.form::<RepoSeen>(names::REPO_SEEN);
    w.form::<RepoListOut>(names::REPO_LIST);
    w.form::<RepoRemoveArgs>(names::REPO_REMOVE);
    w.form::<RepoRemoveOut>(names::REPO_REMOVED);
    w.form::<RepoSyncArgs>(names::REPO_SYNC);
    w.form::<RepoSyncOut>(names::REPO_SYNCED);
    w.form::<BundleListArgs>(names::BUNDLE_LIST_ARGS);
    w.form::<BundleListOut>(names::BUNDLE_LIST);
    w.form::<BundlePreviewArgs>(names::BUNDLE_PREVIEW);
    w.form::<BundlePlanOut>(names::BUNDLE_PLAN);
    w.form::<BundleInstallArgs>(names::BUNDLE_INSTALL);
    w.form::<BundleInstallOut>(names::BUNDLE_INSTALLED);
    w.form::<BundleEnableArgs>(names::BUNDLE_ENABLE);
    w.form::<BundleEnableOut>(names::BUNDLE_ENABLED);
    w.form::<BundleRemoveArgs>(names::BUNDLE_REMOVE);
    w.form::<BundleRemoveOut>(names::BUNDLE_REMOVED);
    w.form::<PackPinArgs>(names::PACK_PIN);
    w.form::<PackPinOut>(names::PACK_PINNED);
}
