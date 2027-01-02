//! The bundles and the owners of packs: `hubs.bundle.*`. Each call reads the edges as they stand, makes the whole plan
//! (`crate::bundles`) and only then answers a batch: a plan that is refused writes nothing, and a batch is applied
//! whole or not at all. Every change of an edge also moves one row, and expects it as it was read: of two changes made
//! from the same edges one is refused. That row goes with the last edge, so an empty vault holds nobody to a place.

use super::{done, draft, encode, in_reach, invalid, own_row, own_rows, refusal_of, repos, stored};
use crate::bundles::{
    BundleTransitionPlan, InstalledBundle, OwnershipGraph, ScanEvidence, resolved_packs,
};
use crate::forms::{
    BundleAct, BundleApprovalRow, BundleEnableArgs, BundleEnableOut, BundleInstallArgs,
    BundleInstallOut, BundleListArgs, BundleListOut, BundleManifest, BundlePlanOut,
    BundlePreviewArgs, BundleProvenance, BundleRemoveArgs, BundleRemoveOut, BundleRow, BundleSeen,
    HubPin, HubTrust, OwnershipRevision, PackOwner, PackOwnerEdge, PackOwnerKind, PackPinArgs,
    PackPinOut, PackSeen,
};
use crate::starter_bundles::{overlap_of, starter_bundle, starter_bundles, system_protected_packs};
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer};
use std::collections::BTreeSet;

const EDGES: &[u8] = b"edge/";

fn revision_key() -> RowKey {
    RowKey::new(kinds::BUNDLE_OWNER, b"revision".to_vec())
}

pub(super) fn bundle_key(bundle_id: &str) -> RowKey {
    RowKey::new(
        kinds::BUNDLE,
        Id::of(purposes::BUNDLE, &[bundle_id.as_bytes()])
            .to_stored()
            .to_vec(),
    )
}

fn edge_key(edge: &PackOwnerEdge) -> RowKey {
    let kind: &[u8] = match edge.owner_kind {
        PackOwnerKind::Bundle => b"bundle",
        PackOwnerKind::DirectPin => b"pin",
        PackOwnerKind::System => b"system",
    };
    let id = Id::of(
        purposes::BUNDLE_OWNER,
        &[edge.pack_id.as_bytes(), kind, edge.owner_id.as_bytes()],
    );
    RowKey::new(kinds::BUNDLE_OWNER, [EDGES, &id.to_stored()[..]].concat())
}

/// The edges the call may see.
fn shown_edges(view: &dyn View, cx: &ActContext) -> Result<OwnershipGraph, Refusal> {
    let edges = own_rows(view, cx, &kinds::BUNDLE_OWNER, EDGES)
        .map(|(_, row)| stored(&row))
        .collect::<Result<_, _>>()?;
    Ok(OwnershipGraph::from_edges(edges).protecting(system_protected_packs()))
}

/// Every edge of the vault. A plan made from a part of them could take away a pack that somebody elsewhere still owns:
/// where the call does not reach them all, it is refused. The row every change moves is asked for too: a change could not
/// write it where the call does not reach.
fn every_edge(view: &dyn View, cx: &ActContext) -> Result<OwnershipGraph, Refusal> {
    if view
        .scan(&kinds::BUNDLE_OWNER, b"")
        .iter()
        .any(|(_, row)| !in_reach(cx, &row.place))
    {
        return Err(invalid(
            "packs are owned at a place this call does not reach: change a bundle from the place that holds them all",
        ));
    }
    shown_edges(view, cx)
}

/// The batch that brings the kept edges from `before` to `after`. New ones land at `place`. The row every change moves
/// stays where the first of them put it, and is deleted with the last edge: the next change starts it at its own place.
fn moved(
    batch: Batch,
    view: &dyn View,
    place: Place,
    before: &OwnershipGraph,
    after: &OwnershipGraph,
) -> Result<Batch, Refusal> {
    let key = revision_key();
    let row = view.get(&key);
    let expected = row
        .as_ref()
        .map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let mut batch = batch.expect(key.clone(), expected);
    if after.edges().next().is_some() {
        let (revision, at) = match &row {
            Some(row) => (stored::<OwnershipRevision>(row)?.revision, row.place),
            None => (0, place),
        };
        let next = OwnershipRevision {
            revision: revision.saturating_add(1),
        };
        batch = batch.put(draft(key, kinds::BUNDLE_OWNER, at, &next)?);
    } else if row.is_some() {
        batch = batch.delete(key);
    }
    let (old, new): (BTreeSet<_>, BTreeSet<_>) =
        (before.edges().collect(), after.edges().collect());
    let standing: BTreeSet<RowKey> = new.iter().map(|edge| edge_key(edge)).collect();
    for edge in old.difference(&new) {
        let key = edge_key(edge);
        if !standing.contains(&key) {
            batch = batch.delete(key);
        }
    }
    for edge in new.difference(&old) {
        let key = edge_key(edge);
        let at = view.get(&key).map_or(place, |row| row.place);
        batch = batch.put(draft(key, kinds::BUNDLE_OWNER, at, *edge)?);
    }
    Ok(batch)
}

/// The installed bundle of this id, as the call may see it.
pub(super) fn installed(
    view: &dyn View,
    cx: &ActContext,
    bundle_id: &str,
) -> Result<Option<(Row, BundleRow)>, Refusal> {
    own_row(view, cx, &bundle_key(bundle_id))
        .map(|row| Ok((row.clone(), stored(&row)?)))
        .transpose()
}

pub(super) fn all_installed(view: &dyn View, cx: &ActContext) -> Vec<BundleRow> {
    own_rows(view, cx, &kinds::BUNDLE, b"")
        .filter_map(|(_, row)| stored(&row).ok())
        .collect()
}

/// A bundle that could be installed now, with what is known of it.
struct Offer {
    manifest: BundleManifest,
    evidence: ScanEvidence,
    provenance: Option<BundleProvenance>,
    /// The rows it was read from: an install expects them unchanged.
    read: Vec<(RowKey, Id)>,
}

impl Offer {
    fn shipped(manifest: BundleManifest) -> Offer {
        Offer {
            manifest,
            evidence: ScanEvidence::default(),
            provenance: None,
            read: Vec::new(),
        }
    }

    /// An installed bundle nobody offers any more, as it stands.
    fn standing(row: BundleRow) -> Offer {
        Offer {
            manifest: row.manifest,
            evidence: ScanEvidence {
                summary: row.scan,
                requested_powers: row.approved_powers,
            },
            provenance: row.provenance,
            read: Vec::new(),
        }
    }

    fn trust(&self) -> HubTrust {
        match &self.provenance {
            None => HubTrust::Verified,
            Some(from) => repos::trust_of(from.signature),
        }
    }

    fn plan(
        &self,
        graph: &OwnershipGraph,
        standing: Option<&BundleRow>,
        approval: Option<&str>,
    ) -> Result<BundleTransitionPlan, Refusal> {
        let approved: BTreeSet<String> = standing
            .into_iter()
            .flat_map(|row| row.approved_powers.iter().cloned())
            .collect();
        let installed = standing.map(|row| InstalledBundle {
            manifest: &row.manifest,
            enabled: row.enabled,
        });
        graph
            .plan_install(
                &self.manifest,
                installed.as_ref(),
                &approved,
                &self.evidence,
                approval,
            )
            .map_err(refusal_of)
    }
}

/// What linked repositories offer.
fn offers_from_outside(view: &dyn View, cx: &ActContext) -> Result<Vec<Offer>, Refusal> {
    repos::staged(view, cx)?
        .into_iter()
        .filter_map(|(key, row, kept)| {
            // A staged bundle whose repository is not shown is not offered.
            let (repo_key, repo_row, repo) = repos::shown(view, cx, &kept.repo_id).ok()?;
            let provenance = BundleProvenance {
                repo_id: repo.repo.repo_id,
                canonical_url: repo.repo.canonical_url,
                pin: repo.repo.pin,
                revision: repo.repo.last_synced_revision,
                index_digest: repo.repo.last_manifest_digest,
                signature: repo.signature,
            };
            Some(Ok(Offer {
                manifest: kept.manifest,
                evidence: ScanEvidence {
                    summary: Some(kept.scan),
                    requested_powers: kept.requested_powers,
                },
                provenance: Some(provenance),
                read: vec![(key, row.version()), (repo_key, repo_row.version())],
            }))
        })
        .collect()
}

fn offer_of(
    view: &dyn View,
    cx: &ActContext,
    bundle_id: &str,
    standing: Option<&BundleRow>,
) -> Result<Offer, Refusal> {
    if let Some(manifest) = starter_bundle(bundle_id) {
        return Ok(Offer::shipped(manifest));
    }
    let outside = offers_from_outside(view, cx)?
        .into_iter()
        .find(|offer| offer.manifest.id == bundle_id);
    outside
        .or_else(|| standing.cloned().map(Offer::standing))
        .ok_or_else(|| no_such_bundle(bundle_id))
}

fn no_such_bundle(bundle_id: &str) -> Refusal {
    Refusal::new(
        words::NO_SUCH_BUNDLE,
        format!("no bundle {bundle_id} ships, is offered by a linked repository or is installed"),
    )
}

/// The edges with a person's own pin on each pack of the manifest that the catalogue holds already and nobody owns.
fn with_present(
    graph: &OwnershipGraph,
    manifest: &BundleManifest,
    present: Option<Vec<String>>,
) -> Result<OwnershipGraph, Refusal> {
    let mut after = graph.clone();
    for pack in present.unwrap_or_default() {
        if graph.refcount(&pack) == 0 && manifest.packs.iter().any(|named| named.pack_id == pack) {
            after = after.with([graph.plan_pin(&pack, HubPin::None).map_err(refusal_of)?]);
        }
    }
    Ok(after)
}

/// `hubs.bundle.list`: the shipped bundles, what linked repositories offer, and what is installed and offered no more.
pub(super) fn list(
    cx: &ActContext,
    view: &dyn View,
    args: BundleListArgs,
) -> Result<Answer, Refusal> {
    let graph = shown_edges(view, cx)?;
    let standing = all_installed(view, cx);
    let mut offers: Vec<Offer> = starter_bundles().into_iter().map(Offer::shipped).collect();
    offers.extend(offers_from_outside(view, cx)?);
    for row in &standing {
        if offers
            .iter()
            .all(|offer| offer.manifest.id != row.manifest.id)
        {
            offers.push(Offer::standing(row.clone()));
        }
    }
    let overlap = overlap_of(offers.iter().map(|offer| &offer.manifest));
    let system = system_protected_packs();
    let seen = |offer: &Offer| {
        let manifest = &offer.manifest;
        let row = standing.iter().find(|row| row.manifest.id == manifest.id);
        let pack = |pack: &crate::forms::PackRef| PackSeen {
            pack_id: pack.pack_id.clone(),
            pin: crate::bundles::effective_pin(pack),
            ref_count: graph.refcount(&pack.pack_id),
            shared_with: overlap
                .get(&pack.pack_id)
                .into_iter()
                .flatten()
                .filter(|id| **id != manifest.id)
                .cloned()
                .collect(),
            direct_pinned: graph
                .owners_of(&pack.pack_id)
                .iter()
                .any(|edge| edge.owner_kind == PackOwnerKind::DirectPin),
            wanted_on: graph.pack_wanted_on(&pack.pack_id),
            system_protected: system.contains(&pack.pack_id),
        };
        BundleSeen {
            bundle_id: manifest.id.clone(),
            name: manifest.name.clone(),
            description: manifest.description.clone(),
            publisher: manifest.publisher.clone(),
            revision: manifest.revision.clone(),
            // As a plan reads them, each pack once. A manifest no plan can be made of is shown as it was written.
            packs: match resolved_packs(manifest) {
                Ok(packs) => packs.values().map(pack).collect(),
                Err(_) => manifest.packs.iter().map(pack).collect(),
            },
            tags: manifest.tags.clone(),
            requested_powers: offer.evidence.requested_powers.clone(),
            manifest_digest: manifest.manifest_digest.clone(),
            origin_hub: manifest.origin_hub.clone(),
            trust: offer.trust(),
            installed: row.is_some(),
            enabled: row.is_some_and(|row| row.enabled),
            installed_revision: row.map(|row| row.manifest.revision.clone()),
            scan_summary: offer.evidence.summary.clone(),
            // A plan that cannot be made now is no plan that needs no approval.
            approval_required: offer.plan(&graph, row, None).map_or(true, |plan| {
                !plan.already_satisfied && plan.requires_checkin
            }),
        }
    };
    let only_installed = args.installed_only == Some(true);
    let bundles = offers
        .iter()
        .map(seen)
        .filter(|bundle| bundle.installed || !only_installed)
        .collect();
    Ok(Answer {
        output: encode(&BundleListOut { bundles }),
        ..Answer::default()
    })
}

/// `hubs.bundle.preview`: the whole plan of an install or a removal. It writes nothing.
pub(super) fn preview(
    cx: &ActContext,
    view: &dyn View,
    args: BundlePreviewArgs,
) -> Result<Answer, Refusal> {
    let graph = every_edge(view, cx)?;
    let standing = installed(view, cx, &args.bundle_id)?.map(|(_, row)| row);
    let offer = offer_of(view, cx, &args.bundle_id, standing.as_ref())?;
    let out = match args.act {
        BundleAct::Install => {
            let graph = with_present(&graph, &offer.manifest, args.packs_already_present)?;
            let plan = offer.plan(&graph, standing.as_ref(), None)?;
            BundlePlanOut {
                bundle_id: args.bundle_id,
                act: args.act,
                already_satisfied: plan.already_satisfied,
                packs_to_install: plan
                    .packs_to_install
                    .into_iter()
                    .map(|pack| pack.pack_id)
                    .collect(),
                packs_already_shared: plan.packs_already_shared,
                packs_to_remove: plan.packs_to_remove,
                packs_kept_by_others: plan.packs_kept_shared,
                requested_powers: plan.requested_powers,
                widening_powers: plan.widening_powers,
                scan_summary: offer.evidence.summary,
                scan_blocked: plan.scan_blocked,
                requires_checkin: plan.requires_checkin,
                plan_digest: plan.plan_digest,
            }
        }
        BundleAct::Remove => {
            let plan = graph.plan_remove(&args.bundle_id, &system_protected_packs());
            BundlePlanOut {
                bundle_id: args.bundle_id,
                act: args.act,
                already_satisfied: !plan.was_installed,
                packs_to_install: Vec::new(),
                packs_already_shared: Vec::new(),
                packs_to_remove: plan.packs_to_remove,
                packs_kept_by_others: plan.packs_kept_shared,
                requested_powers: Vec::new(),
                widening_powers: Vec::new(),
                scan_summary: None,
                scan_blocked: false,
                requires_checkin: false,
                plan_digest: String::new(),
            }
        }
    };
    Ok(Answer {
        output: encode(&out),
        ..Answer::default()
    })
}

/// `hubs.bundle.install`: the plan is made again from what stands now and held against the approval; then the bundle, its
/// edges and the approval are written together.
pub(super) fn install(
    cx: &ActContext,
    view: &dyn View,
    args: BundleInstallArgs,
) -> Result<Answer, Refusal> {
    let before = every_edge(view, cx)?;
    let standing = installed(view, cx, &args.bundle_id)?;
    let row = standing.as_ref().map(|(_, row)| row);
    let offer = offer_of(view, cx, &args.bundle_id, row)?;
    let graph = with_present(&before, &offer.manifest, args.packs_already_present)?;
    let plan = offer.plan(&graph, row, args.approval_plan_digest.as_deref())?;
    plan.admit(
        args.approval_plan_digest.as_deref(),
        args.risk_ack_digest.as_deref(),
    )
    .map_err(refusal_of)?;
    let mut batch = Batch::new();
    if !plan.already_satisfied {
        let key = bundle_key(&args.bundle_id);
        let (expected, place) = standing
            .as_ref()
            .map_or((Expected::Absent, cx.place), |(row, _)| {
                (Expected::Version(row.version()), row.place)
            });
        for (key, version) in offer.read {
            batch = batch.expect(key, Expected::Version(version));
        }
        let kept = BundleRow {
            manifest: offer.manifest.clone(),
            enabled: row.is_none_or(|row| row.enabled),
            approved_powers: plan.requested_powers.clone(),
            scan: offer.evidence.summary,
            plan_digest: plan.plan_digest.clone(),
            provenance: offer.provenance,
            installed_at: cx.at.0,
        };
        batch = batch
            .expect(key.clone(), expected)
            .put(draft(key, kinds::BUNDLE, place, &kept)?);
        let after = graph.without_bundle(&args.bundle_id).with(plan.edges_after);
        batch = moved(batch, view, place, &before, &after)?;
        if plan.requires_checkin || plan.scan_blocked {
            let approval = BundleApprovalRow {
                bundle_id: args.bundle_id.clone(),
                plan_digest: plan.plan_digest.clone(),
                revision: offer.manifest.revision.clone(),
                manifest_digest: offer.manifest.manifest_digest.clone(),
                requested_powers: plan.requested_powers,
                risk_taken: plan.scan_blocked,
                approved_by: cx.actor.id,
                approved_at: cx.at.0,
            };
            let of_bundle =
                Id::of(purposes::BUNDLE_APPROVAL, &[args.bundle_id.as_bytes()]).to_stored();
            let key = RowKey::new(
                kinds::BUNDLE_APPROVAL,
                [&of_bundle[..], b"/", &cx.act.to_stored()[..]].concat(),
            );
            batch = batch.put(draft(key, kinds::BUNDLE_APPROVAL, place, &approval)?);
        }
    }
    let out = BundleInstallOut {
        bundle_id: args.bundle_id,
        revision: offer.manifest.revision,
        plan_digest: plan.plan_digest,
        already_installed: plan.already_satisfied,
        packs_to_install: plan.packs_to_install,
        packs_already_shared: plan.packs_already_shared,
        packs_to_remove: plan.packs_to_remove,
        kept_shared_packs: plan.packs_kept_shared,
    };
    Ok(done(&out, batch))
}

/// `hubs.bundle.set_enabled`: the bundle's wish turns and its edges stay.
pub(super) fn set_enabled(
    cx: &ActContext,
    view: &dyn View,
    args: BundleEnableArgs,
) -> Result<Answer, Refusal> {
    let before = every_edge(view, cx)?;
    let (row, kept) =
        installed(view, cx, &args.bundle_id)?.ok_or_else(|| no_such_bundle(&args.bundle_id))?;
    let plan = before.plan_set_enabled(&args.bundle_id, args.enabled);
    let mut batch = Batch::new();
    if kept.enabled != args.enabled {
        let key = bundle_key(&args.bundle_id);
        batch = batch
            .expect(key.clone(), Expected::Version(row.version()))
            .put(draft(
                key,
                kinds::BUNDLE,
                row.place,
                &BundleRow {
                    enabled: args.enabled,
                    ..kept
                },
            )?);
        batch = moved(
            batch,
            view,
            row.place,
            &before,
            &before.with(plan.edges_after),
        )?;
    }
    Ok(done(
        &BundleEnableOut {
            bundle_id: plan.bundle_id,
            enabled: plan.enabled,
            packs_enabled: plan.packs_enabled,
            packs_disabled: plan.packs_disabled,
        },
        batch,
    ))
}

/// `hubs.bundle.remove`: the bundle and its own edges go. What was approved with it stays on record.
pub(super) fn remove(
    cx: &ActContext,
    view: &dyn View,
    args: BundleRemoveArgs,
) -> Result<Answer, Refusal> {
    let before = every_edge(view, cx)?;
    let plan = before.plan_remove(&args.bundle_id, &system_protected_packs());
    let standing = installed(view, cx, &args.bundle_id)?;
    let was_installed = plan.was_installed || standing.is_some();
    let mut batch = Batch::new();
    if was_installed {
        let key = bundle_key(&args.bundle_id);
        let place = standing.as_ref().map_or(cx.place, |(row, _)| row.place);
        if let Some((row, _)) = &standing {
            batch = batch
                .expect(key.clone(), Expected::Version(row.version()))
                .delete(key);
        }
        batch = moved(
            batch,
            view,
            place,
            &before,
            &before.without_bundle(&args.bundle_id),
        )?;
    }
    Ok(done(
        &BundleRemoveOut {
            bundle_id: plan.bundle_id,
            was_installed,
            removed_packs: plan.packs_to_remove,
            kept_shared_packs: plan.packs_kept_shared,
        },
        batch,
    ))
}

/// `hubs.bundle.pin_pack`: a person's own pin keeps the pack whatever bundle goes.
pub(super) fn pin_pack(
    cx: &ActContext,
    view: &dyn View,
    args: PackPinArgs,
) -> Result<Answer, Refusal> {
    let before = every_edge(view, cx)?;
    let edge = before
        .plan_pin(&args.pack_id, args.pin.unwrap_or(HubPin::None))
        .map_err(refusal_of)?;
    let after = before.with([edge]);
    pinned(cx, view, args.pack_id, &before, &after)
}

/// `hubs.bundle.unpin_pack`: the pin goes, and the pack with it when nobody else owns it.
pub(super) fn unpin_pack(
    cx: &ActContext,
    view: &dyn View,
    args: PackPinArgs,
) -> Result<Answer, Refusal> {
    let before = every_edge(view, cx)?;
    let after = before.without_pin(&args.pack_id);
    pinned(cx, view, args.pack_id, &before, &after)
}

fn pinned(
    cx: &ActContext,
    view: &dyn View,
    pack_id: String,
    before: &OwnershipGraph,
    after: &OwnershipGraph,
) -> Result<Answer, Refusal> {
    let batch = if before == after {
        Batch::new()
    } else {
        moved(Batch::new(), view, cx.place, before, after)?
    };
    let owners: Vec<PackOwner> = after
        .owners_of(&pack_id)
        .into_iter()
        .map(PackOwner::of)
        .collect();
    let gone = before.refcount(&pack_id) > 0
        && owners.is_empty()
        && !system_protected_packs().contains(&pack_id);
    let out = PackPinOut {
        direct_pinned: owners
            .iter()
            .any(|owner| owner.owner_kind == PackOwnerKind::DirectPin),
        owners,
        removed_packs: gone.then(|| pack_id.clone()).into_iter().collect(),
        pack_id,
    };
    Ok(done(&out, batch))
}

/// Whether the bundle a repository offers waits for an approval: it is not installed as it is offered.
pub(super) fn waits(standing: Option<&BundleRow>, offered: &crate::forms::RepoBundleRow) -> bool {
    standing.is_none_or(|row| {
        row.manifest.manifest_digest != offered.manifest.manifest_digest
            || offered
                .requested_powers
                .iter()
                .any(|power| !row.approved_powers.contains(power))
    })
}

/// The bundles that are installed from a repository.
pub(super) fn installed_from(view: &dyn View, cx: &ActContext, repo_id: &str) -> Vec<String> {
    all_installed(view, cx)
        .into_iter()
        .filter(|row| {
            row.provenance
                .as_ref()
                .is_some_and(|from| from.repo_id == repo_id)
        })
        .map(|row| row.manifest.id)
        .collect()
}
