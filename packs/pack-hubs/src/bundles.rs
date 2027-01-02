//! Who owns a pack, and what a change of a bundle comes to. Ownership is a set of edges, one for each owner of each
//! pack; the count of a pack's owners is the size of its set and is kept nowhere. Every plan is made whole from the
//! edges as they stand, before a row is written, and a plan that cannot be made changes nothing.
//!
//! An error is the refusal's word, `: `, and the reason.

use crate::forms::{
    BundleManifest, BundleScanSummary, HubPin, PackKept, PackOwner, PackOwnerEdge, PackOwnerKind,
    PackRef, ScanCompleteness, ScanGovernance, ScanRisk, ScanVerdict,
};
use crate::ref_policy::{check_content_hash_hex, check_hub_pin, check_hub_text};
use crate::starter_bundles::{Canonical, OFFICIAL_ORIGIN, canonical_bundle_digest};
use core_pack_api::base::register::Name;
use std::collections::{BTreeMap, BTreeSet};

/// The owner of a pin a person made.
pub const USER_OWNER: &str = "user";
/// The owner of what the vault itself keeps.
pub const SYSTEM_OWNER: &str = "system";

pub const PIN_CONFLICT: &str = "hubs.pin_conflict: two owners ask for different pins of one pack";
pub const PLAN_CHANGED: &str = concat!(
    "hubs.plan_changed: the approval names another plan than the one that stands now: ",
    "look at the plan again",
);
pub const APPROVAL_REQUIRED: &str =
    "hubs.approval_required: this plan needs an approval that names its digest";
pub const SCAN_BLOCKED: &str =
    "hubs.scan_blocked: the static scan found a high risk or is not complete";
const DIGEST_DRIFT: &str =
    "hubs.pin_mismatch: the manifest's digest is not the digest of its content";
const MANIFEST_INVALID: &str =
    "hubs.row_invalid: a bundle needs an id, a publisher, a revision and at least one pack";
const PACK_INVALID: &str = "hubs.row_invalid: a pack of the bundle has no valid name, pin or hash";

/// The pin an owner really asks for: the hash of the content where one is named, else the pin.
#[must_use]
pub fn effective_pin(pack: &PackRef) -> HubPin {
    match &pack.integrity {
        Some(hash) => HubPin::ContentHash(hash.strip_prefix("sha256:").unwrap_or(hash).to_owned()),
        None => pack.pin.clone(),
    }
}

/// Two pins of one pack: no pin takes what the other names, and two that differ do not stand together.
fn joined_pin(a: &HubPin, b: &HubPin) -> Result<HubPin, &'static str> {
    match (a, b) {
        (HubPin::None, pin) | (pin, HubPin::None) => Ok(pin.clone()),
        (a, b) if a == b => Ok(a.clone()),
        _ => Err(PIN_CONFLICT),
    }
}

/// The packs a manifest names, each once and in name order, with its effective pin.
///
/// # Errors
/// No pack, a name that is none, a pin or a hash that breaks its rule, or one pack named twice with two pins.
pub fn resolved_packs(
    manifest: &BundleManifest,
) -> Result<BTreeMap<String, PackRef>, &'static str> {
    let mut packs: BTreeMap<String, PackRef> = BTreeMap::new();
    for pack in &manifest.packs {
        let pin = effective_pin(pack);
        Name::parse(&pack.pack_id).map_err(|_| PACK_INVALID)?;
        check_hub_pin(&pack.pin)
            .and_then(|()| check_hub_pin(&pin))
            .map_err(|_| PACK_INVALID)?;
        if matches!(&pack.pin, HubPin::ContentHash(_)) && pack.pin != pin {
            return Err(PIN_CONFLICT);
        }
        let mut next = PackRef {
            pin,
            ..pack.clone()
        };
        if let Some(earlier) = packs.get(&pack.pack_id) {
            next.pin = joined_pin(&earlier.pin, &next.pin)?;
            next.required |= earlier.required;
            next.integrity = next.integrity.or_else(|| earlier.integrity.clone());
            next.min_version = match (&earlier.min_version, next.min_version) {
                (Some(a), Some(b)) if *a != b => return Err(PIN_CONFLICT),
                (a, b) => b.or_else(|| a.clone()),
            };
        }
        packs.insert(pack.pack_id.clone(), next);
    }
    if packs.is_empty() {
        return Err(MANIFEST_INVALID);
    }
    Ok(packs)
}

fn checked_manifest(manifest: &BundleManifest) -> Result<BTreeMap<String, PackRef>, &'static str> {
    for text in [
        &manifest.id,
        &manifest.publisher,
        &manifest.revision,
        &manifest.origin_hub,
    ] {
        check_hub_text(text, MANIFEST_INVALID)?;
    }
    check_content_hash_hex(&manifest.manifest_digest).map_err(|_| DIGEST_DRIFT)?;
    if manifest.manifest_digest != canonical_bundle_digest(manifest) {
        return Err(DIGEST_DRIFT);
    }
    resolved_packs(manifest)
}

/// Whether the scan stops an install: a high risk, a malicious or forbidden word, or a scan that did not read all.
#[must_use]
pub fn scan_blocks(
    verdict: ScanVerdict,
    completeness: ScanCompleteness,
    risk: ScanRisk,
    governance: ScanGovernance,
) -> bool {
    risk >= ScanRisk::High
        || completeness != ScanCompleteness::Complete
        || verdict == ScanVerdict::Malicious
        || governance == ScanGovernance::Prohibited
}

/// A bundle as it stands installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledBundle<'a> {
    pub manifest: &'a BundleManifest,
    pub enabled: bool,
}

/// What is known of a bundle's content: the scan (none for a bundle that ships with the engine) and the powers its packs
/// say they ask for, each as `<pack>:<power>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanEvidence {
    pub summary: Option<BundleScanSummary>,
    pub requested_powers: Vec<String>,
}

/// What an install or an upgrade of a bundle comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleTransitionPlan {
    pub bundle_id: String,
    /// This revision is installed as it is: nothing is written.
    pub already_satisfied: bool,
    /// Packs the catalogue has to take in: those nobody owned before, and those that stay and are now asked for at another
    /// pin, integrity or least version than before.
    pub packs_to_install: Vec<PackRef>,
    /// Packs another owner holds already, with those owners. One of them that moves is in `packs_to_install` too.
    pub packs_already_shared: Vec<PackKept>,
    /// Packs the earlier revision named, the new one does not, and nobody else owns.
    pub packs_to_remove: Vec<String>,
    /// Packs the new revision no longer names and another owner keeps.
    pub packs_kept_shared: Vec<PackKept>,
    pub requested_powers: Vec<String>,
    /// The powers of `requested_powers` that were not approved with this bundle before.
    pub widening_powers: Vec<String>,
    pub requires_checkin: bool,
    pub scan_blocked: bool,
    pub plan_digest: String,
    /// The bundle's own edges after the change.
    pub edges_after: Vec<PackOwnerEdge>,
}

impl BundleTransitionPlan {
    /// Whether the change may be written with this approval. A blocked scan passes only when the risk is named with the
    /// plan's own digest as well.
    ///
    /// # Errors
    /// The approval or the risk names another plan, the scan stops it, or an approval is missing.
    pub fn admit(
        &self,
        approval: Option<&str>,
        risk_ack: Option<&str>,
    ) -> Result<(), &'static str> {
        if [approval, risk_ack]
            .into_iter()
            .flatten()
            .any(|named| named != self.plan_digest)
        {
            return Err(PLAN_CHANGED);
        }
        if self.already_satisfied {
            return Ok(());
        }
        if self.scan_blocked && risk_ack.is_none() {
            return Err(SCAN_BLOCKED);
        }
        if (self.requires_checkin || self.scan_blocked) && approval.is_none() {
            return Err(APPROVAL_REQUIRED);
        }
        Ok(())
    }
}

/// What the packs of a bundle do between two revisions, read from the edges after the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleUpgradePlan {
    pub added: BTreeSet<String>,
    pub dropped: BTreeSet<String>,
    pub kept: BTreeSet<String>,
    pub packs_to_install: Vec<PackRef>,
    pub packs_already_shared: Vec<PackKept>,
    pub packs_to_remove: Vec<String>,
    pub packs_kept_shared: Vec<PackKept>,
    pub edges_after: Vec<PackOwnerEdge>,
}

/// What a removal of a bundle comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleRemovePlan {
    pub bundle_id: String,
    /// False: the bundle owned nothing, and nothing changes.
    pub was_installed: bool,
    pub packs_to_remove: Vec<String>,
    pub packs_kept_shared: Vec<PackKept>,
}

/// What switching a bundle on or off comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleEnablePlan {
    pub bundle_id: String,
    pub enabled: bool,
    /// Packs nobody wanted on before and somebody does now; and the other way round.
    pub packs_enabled: Vec<String>,
    pub packs_disabled: Vec<String>,
    /// The bundle's own edges after the change: as many as before.
    pub edges_after: Vec<PackOwnerEdge>,
}

type OwnerKey = (PackOwnerKind, String);

/// The owners of every pack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnershipGraph {
    packs: BTreeMap<String, BTreeMap<OwnerKey, PackOwnerEdge>>,
    system: BTreeSet<String>,
}

impl OwnershipGraph {
    /// The graph of these edges. The order they come in changes nothing, and an edge that comes twice is one.
    #[must_use]
    pub fn from_edges(mut edges: Vec<PackOwnerEdge>) -> OwnershipGraph {
        edges.sort();
        let mut graph = OwnershipGraph::default();
        for edge in edges {
            graph.put(edge);
        }
        graph
    }

    /// The same graph, with the packs the vault itself keeps: they are never switched off. They add no edge.
    #[must_use]
    pub fn protecting(mut self, system: BTreeSet<String>) -> OwnershipGraph {
        self.system = system;
        self
    }

    fn put(&mut self, edge: PackOwnerEdge) {
        self.packs
            .entry(edge.pack_id.clone())
            .or_default()
            .insert((edge.owner_kind, edge.owner_id.clone()), edge);
    }

    fn without(&self, kind: PackOwnerKind, owner: &str) -> OwnershipGraph {
        let mut after = self.clone();
        for owners in after.packs.values_mut() {
            owners.remove(&(kind, owner.to_owned()));
        }
        after.packs.retain(|_, owners| !owners.is_empty());
        after
    }

    /// Every edge, by pack, then owner.
    pub fn edges(&self) -> impl Iterator<Item = &PackOwnerEdge> {
        self.packs.values().flat_map(BTreeMap::values)
    }

    #[must_use]
    pub fn owners_of(&self, pack_id: &str) -> Vec<&PackOwnerEdge> {
        self.packs
            .get(pack_id)
            .into_iter()
            .flat_map(BTreeMap::values)
            .collect()
    }

    /// How many owners a pack has.
    #[must_use]
    pub fn refcount(&self, pack_id: &str) -> u32 {
        self.packs
            .get(pack_id)
            .map_or(0, |owners| u32::try_from(owners.len()).unwrap_or(u32::MAX))
    }

    /// The pin all owners of a pack ask for together; `None`: nobody owns it.
    fn pin_held(&self, pack_id: &str) -> Option<Result<HubPin, &'static str>> {
        let owners = self.packs.get(pack_id)?;
        Some(owners.values().try_fold(HubPin::None, |pin, owner| {
            joined_pin(&pin, &owner.requested_pin)
        }))
    }

    /// Whether any owner wants the pack on, or the vault itself keeps it.
    #[must_use]
    pub fn pack_wanted_on(&self, pack_id: &str) -> bool {
        self.system.contains(pack_id)
            || self
                .owners_of(pack_id)
                .iter()
                .any(|edge| edge.enabled_intent)
    }

    /// The edges a bundle holds.
    #[must_use]
    pub fn edges_of_bundle(&self, bundle_id: &str) -> Vec<PackOwnerEdge> {
        self.edges()
            .filter(|edge| edge.owner_kind == PackOwnerKind::Bundle && edge.owner_id == bundle_id)
            .cloned()
            .collect()
    }

    /// Who keeps a pack, as it is shown. A pack of `system` is kept by the vault beside its other owners.
    fn kept(&self, pack_id: &str, system: &BTreeSet<String>) -> PackKept {
        let mut owners: Vec<_> = self
            .owners_of(pack_id)
            .into_iter()
            .map(PackOwner::of)
            .collect();
        let vault = PackOwner {
            owner_kind: PackOwnerKind::System,
            owner_id: SYSTEM_OWNER.to_owned(),
        };
        if system.contains(pack_id) && !owners.contains(&vault) {
            owners.push(vault);
        }
        PackKept {
            pack_id: pack_id.to_owned(),
            owners,
        }
    }

    /// The packs of `gone`, read after their edge went: those nobody owns, and those somebody keeps.
    fn settled<'p>(
        &self,
        gone: impl IntoIterator<Item = &'p String>,
        system: &BTreeSet<String>,
    ) -> (Vec<String>, Vec<PackKept>) {
        let (mut removed, mut kept) = (Vec::new(), Vec::new());
        for pack in gone {
            if self.refcount(pack) == 0 && !system.contains(pack) {
                removed.push(pack.clone());
            } else {
                kept.push(self.kept(pack, system));
            }
        }
        (removed, kept)
    }

    /// The plan to install a bundle, or to bring an installed one to this manifest.
    ///
    /// `existing_grants` are the powers that were approved with this bundle before. With `external_approval` the
    /// approval must name this very plan.
    ///
    /// # Errors
    /// The manifest breaks a rule, its digest is not its content's, a pin stands against another owner's, or the
    /// approval names another plan.
    pub fn plan_install(
        &self,
        manifest: &BundleManifest,
        already_installed: Option<&InstalledBundle<'_>>,
        existing_grants: &BTreeSet<String>,
        scan: &ScanEvidence,
        external_approval: Option<&str>,
    ) -> Result<BundleTransitionPlan, &'static str> {
        checked_manifest(manifest)?;
        let enabled = already_installed.is_none_or(|installed| installed.enabled);
        let change = self.plan_upgrade(
            already_installed.map(|installed| installed.manifest),
            manifest,
            enabled,
            &self.system,
        )?;
        let requested: BTreeSet<String> = scan.requested_powers.iter().cloned().collect();
        let widening: Vec<String> = requested.difference(existing_grants).cloned().collect();
        let same_source = already_installed.is_some_and(|installed| {
            let before = installed.manifest;
            (
                &before.publisher,
                &before.origin_hub,
                &before.revision,
                &before.manifest_digest,
            ) == (
                &manifest.publisher,
                &manifest.origin_hub,
                &manifest.revision,
                &manifest.manifest_digest,
            )
        });
        let first_from_outside =
            already_installed.is_none() && manifest.origin_hub != OFFICIAL_ORIGIN;
        let summary = scan.summary.as_ref();
        let requested: Vec<String> = requested.into_iter().collect();
        let plan = BundleTransitionPlan {
            bundle_id: manifest.id.clone(),
            already_satisfied: same_source
                && widening.is_empty()
                && change.edges_after == self.edges_of_bundle(&manifest.id),
            packs_to_install: change.packs_to_install,
            packs_already_shared: change.packs_already_shared,
            packs_to_remove: change.packs_to_remove,
            packs_kept_shared: change.packs_kept_shared,
            requires_checkin: first_from_outside
                || !widening.is_empty()
                || (already_installed.is_some() && !same_source),
            // A bundle from outside that nobody scanned is as blocked as one that was not read whole.
            scan_blocked: summary.map_or(manifest.origin_hub != OFFICIAL_ORIGIN, |scan| {
                scan.blocked
                    || scan_blocks(scan.verdict, scan.completeness, scan.risk, scan.governance)
            }),
            plan_digest: plan_digest(
                manifest,
                summary.map_or("", |scan| &scan.scan_input_digest),
                &requested,
            ),
            requested_powers: requested,
            widening_powers: widening,
            edges_after: change.edges_after,
        };
        if external_approval.is_some_and(|named| named != plan.plan_digest) {
            return Err(PLAN_CHANGED);
        }
        Ok(plan)
    }

    /// What goes, what comes and what stays when a bundle moves from `old` (none: it is not installed) to `new`. What
    /// is removed is read from the edges after the whole change, never from a count on the way.
    ///
    /// # Errors
    /// The new manifest names a pack twice with two pins, or a pin stands against another owner's.
    pub fn plan_upgrade(
        &self,
        old: Option<&BundleManifest>,
        new: &BundleManifest,
        enabled: bool,
        system_packs: &BTreeSet<String>,
    ) -> Result<BundleUpgradePlan, &'static str> {
        let packs = resolved_packs(new)?;
        // An edge holds no least version: what the bundle asked for before is read from its old manifest.
        let asked = old
            .and_then(|old| resolved_packs(old).ok())
            .unwrap_or_default();
        // The bundle's own edges are the truth of what it held; the old manifest adds a pack whose edge is missing.
        let mut before: BTreeSet<String> = self
            .edges_of_bundle(&new.id)
            .into_iter()
            .map(|edge| edge.pack_id)
            .collect();
        before.extend(
            old.into_iter()
                .flat_map(|old| &old.packs)
                .map(|pack| pack.pack_id.clone()),
        );
        let others = self.without(PackOwnerKind::Bundle, &new.id);
        let mut after = others.clone();
        let (mut to_install, mut shared) = (Vec::new(), Vec::new());
        for (pack_id, pack) in &packs {
            for owner in others.owners_of(pack_id) {
                joined_pin(&owner.requested_pin, &pack.pin)?;
            }
            if others.refcount(pack_id) > 0 {
                shared.push(others.kept(pack_id, &BTreeSet::new()));
            }
            after.put(PackOwnerEdge {
                pack_id: pack_id.clone(),
                owner_kind: PackOwnerKind::Bundle,
                owner_id: new.id.clone(),
                requested_pin: pack.pin.clone(),
                enabled_intent: enabled,
            });
            // Whether the bundle is on says nothing here: a pack that is off is still in the catalogue.
            let another_version = asked
                .get(pack_id)
                .is_some_and(|before| before.min_version != pack.min_version);
            if self.pin_held(pack_id) != after.pin_held(pack_id) || another_version {
                to_install.push(pack.clone());
            }
        }
        let now: BTreeSet<String> = packs.into_keys().collect();
        let dropped: BTreeSet<String> = before.difference(&now).cloned().collect();
        let (packs_to_remove, packs_kept_shared) = after.settled(&dropped, system_packs);
        Ok(BundleUpgradePlan {
            added: now.difference(&before).cloned().collect(),
            kept: now.intersection(&before).cloned().collect(),
            dropped,
            packs_to_install: to_install,
            packs_already_shared: shared,
            packs_to_remove,
            packs_kept_shared,
            edges_after: after.edges_of_bundle(&new.id),
        })
    }

    /// The plan to remove a bundle: its own edges go and no other. A pack goes when nobody owns it after that and the
    /// vault does not keep it itself.
    #[must_use]
    pub fn plan_remove(
        &self,
        bundle_id: &str,
        system_packs: &BTreeSet<String>,
    ) -> BundleRemovePlan {
        let owned: Vec<String> = self
            .edges_of_bundle(bundle_id)
            .into_iter()
            .map(|edge| edge.pack_id)
            .collect();
        let (packs_to_remove, packs_kept_shared) = self
            .without(PackOwnerKind::Bundle, bundle_id)
            .settled(&owned, system_packs);
        BundleRemovePlan {
            bundle_id: bundle_id.to_owned(),
            was_installed: !owned.is_empty(),
            packs_to_remove,
            packs_kept_shared,
        }
    }

    /// The plan to switch a bundle on or off. Its edges stay; a pack another owner wants on stays on.
    #[must_use]
    pub fn plan_set_enabled(&self, bundle_id: &str, enabled: bool) -> BundleEnablePlan {
        let mut edges_after = self.edges_of_bundle(bundle_id);
        let mut after = self.clone();
        for edge in &mut edges_after {
            edge.enabled_intent = enabled;
            after.put(edge.clone());
        }
        let turned = |on: bool| {
            let moved = |edge: &&PackOwnerEdge| {
                self.pack_wanted_on(&edge.pack_id) != on
                    && after.pack_wanted_on(&edge.pack_id) == on
            };
            edges_after
                .iter()
                .filter(moved)
                .map(|edge| edge.pack_id.clone())
                .collect()
        };
        BundleEnablePlan {
            bundle_id: bundle_id.to_owned(),
            enabled,
            packs_enabled: turned(true),
            packs_disabled: turned(false),
            edges_after,
        }
    }

    /// The edge of a person's own pin of a pack.
    ///
    /// # Errors
    /// The name or the pin is none, or the pin stands against another owner's.
    pub fn plan_pin(&self, pack_id: &str, pin: HubPin) -> Result<PackOwnerEdge, &'static str> {
        Name::parse(pack_id).map_err(|_| PACK_INVALID)?;
        check_hub_pin(&pin).map_err(|_| PACK_INVALID)?;
        for owner in self
            .owners_of(pack_id)
            .into_iter()
            .filter(|owner| owner.owner_kind != PackOwnerKind::DirectPin)
        {
            joined_pin(&owner.requested_pin, &pin)?;
        }
        Ok(PackOwnerEdge {
            pack_id: pack_id.to_owned(),
            owner_kind: PackOwnerKind::DirectPin,
            owner_id: USER_OWNER.to_owned(),
            requested_pin: pin,
            enabled_intent: true,
        })
    }

    /// The graph after a bundle's own edges went.
    #[must_use]
    pub fn without_bundle(&self, bundle_id: &str) -> OwnershipGraph {
        self.without(PackOwnerKind::Bundle, bundle_id)
    }

    /// The graph after these edges came.
    #[must_use]
    pub fn with(&self, edges: impl IntoIterator<Item = PackOwnerEdge>) -> OwnershipGraph {
        let mut after = self.clone();
        for edge in edges {
            after.put(edge);
        }
        after
    }

    /// The graph after a person's pin of a pack went.
    #[must_use]
    pub fn without_pin(&self, pack_id: &str) -> OwnershipGraph {
        let mut after = self.clone();
        if let Some(owners) = after.packs.get_mut(pack_id) {
            owners.retain(|(kind, _), _| *kind != PackOwnerKind::DirectPin);
        }
        after.packs.retain(|_, owners| !owners.is_empty());
        after
    }
}

/// The digest an approval names: SHA-256 over the bundle, its publisher, its revision, the digest of its manifest, the
/// digest of what the scan read, and the powers it asks for.
#[must_use]
pub fn plan_digest(
    manifest: &BundleManifest,
    scan_input_digest: &str,
    requested_powers: &[String],
) -> String {
    let mut to = Canonical::of("oneiron.bundle.plan.v1");
    for text in [
        &manifest.id,
        &manifest.publisher,
        &manifest.revision,
        &manifest.manifest_digest,
    ] {
        to.text(text);
    }
    to.text(scan_input_digest);
    let powers: BTreeSet<&str> = requested_powers.iter().map(String::as_str).collect();
    to.texts(powers.into_iter());
    to.digest()
}

#[cfg(test)]
mod plan_tests;
