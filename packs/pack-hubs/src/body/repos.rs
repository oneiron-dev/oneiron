//! Linked repositories: `hubs.repo.*`. A link is an address and its trust. A sync checks what the host read there
//! (`crate::repos`) and stages the bundles; it installs none, and taking a link away takes no installed bundle along.

use super::package::{bounds, checked_package};
use super::{bundles, done, draft, encode, invalid, own_row, own_rows, refusal_of, stored};
use crate::forms::{
    BundleStaged, HubKind, HubPin, HubSyncPolicy, HubTrust, RepoAddArgs, RepoBundleRow,
    RepoListOut, RepoRecord, RepoRemoveArgs, RepoRemoveOut, RepoRow, RepoSeen, RepoSourceClass,
    RepoSyncArgs, RepoSyncOut, SignatureStanding,
};
use crate::ref_policy::policy_of_pin;
use crate::repos::{check_repo_settings, validate_external_repo_url, verify_repo_sync_payload};
use crate::starter_bundles::{OFFICIAL_ORIGIN, STARTER_REVISION, starter_bundles};
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

fn repo_key(repo_id: &str) -> RowKey {
    RowKey::new(
        kinds::REPO,
        Id::of(purposes::REPO, &[repo_id.as_bytes()])
            .to_stored()
            .to_vec(),
    )
}

/// The prefix of the bundles one repository offers.
fn under_repo(repo_id: &str) -> Vec<u8> {
    [
        &Id::of(purposes::REPO, &[repo_id.as_bytes()]).to_stored()[..],
        b"/",
    ]
    .concat()
}

fn staged_key(repo_id: &str, bundle_id: &str) -> RowKey {
    RowKey::new(
        kinds::REPO_BUNDLE,
        [
            &under_repo(repo_id)[..],
            &Id::of(purposes::REPO_BUNDLE, &[bundle_id.as_bytes()]).to_stored()[..],
        ]
        .concat(),
    )
}

/// The repository as the call may see it.
pub(super) fn shown(
    view: &dyn View,
    cx: &ActContext,
    repo_id: &str,
) -> Result<(RowKey, Row, RepoRow), Refusal> {
    let key = repo_key(repo_id);
    let row = own_row(view, cx, &key).ok_or_else(|| {
        Refusal::new(
            words::NO_SUCH_REPO,
            format!("no repository {repo_id} is linked at the call's place"),
        )
    })?;
    let kept = stored(&row)?;
    Ok((key, row, kept))
}

/// Every bundle a repository offers, as the call may see them.
pub(super) fn staged(
    view: &dyn View,
    cx: &ActContext,
) -> Result<Vec<(RowKey, Row, RepoBundleRow)>, Refusal> {
    staged_under(view, cx, b"")
}

fn staged_under(
    view: &dyn View,
    cx: &ActContext,
    prefix: &[u8],
) -> Result<Vec<(RowKey, Row, RepoBundleRow)>, Refusal> {
    own_rows(view, cx, &kinds::REPO_BUNDLE, prefix)
        .map(|(key, row)| {
            let kept = stored(&row)?;
            Ok((key, row, kept))
        })
        .collect()
}

/// A repository outside is trusted for what its key proved and for nothing it says.
pub(super) fn trust_of(signature: SignatureStanding) -> HubTrust {
    match signature {
        SignatureStanding::Verified => HubTrust::Verified,
        SignatureStanding::Absent | SignatureStanding::Unchecked => HubTrust::Untrusted,
    }
}

fn seen(
    view: &dyn View,
    cx: &ActContext,
    row: RepoRow,
    offered: &[RepoBundleRow],
) -> Result<RepoSeen, Refusal> {
    let mut waiting = false;
    for bundle in offered {
        let standing = bundles::installed(view, cx, &bundle.manifest.id)?;
        waiting |= bundles::waits(standing.as_ref().map(|(_, row)| row), bundle);
    }
    let repo = row.repo;
    Ok(RepoSeen {
        repo_id: repo.repo_id,
        name: repo.display_name,
        url: repo.canonical_url,
        pin: repo.pin,
        policy: repo.policy,
        trust: trust_of(row.signature),
        protected: false,
        require_signed: repo.require_signed,
        signature: row.signature,
        revision: repo.last_synced_revision,
        index_digest: repo.last_manifest_digest,
        synced_at: row.synced_at,
        bundle_count: count(offered.len()),
        blocked_bundles: count(offered.iter().filter(|bundle| bundle.scan.blocked).count()),
        approval_required: waiting,
    })
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The shipped catalogue, which came with the engine and is read from nowhere.
fn shipped_catalogue() -> RepoSeen {
    RepoSeen {
        repo_id: OFFICIAL_ORIGIN.to_owned(),
        name: "Oneiron".to_owned(),
        url: String::new(),
        pin: HubPin::None,
        policy: HubSyncPolicy::ContentHashFrozen,
        trust: HubTrust::Verified,
        protected: true,
        require_signed: false,
        signature: SignatureStanding::Absent,
        revision: Some(STARTER_REVISION.to_owned()),
        index_digest: None,
        synced_at: None,
        bundle_count: count(starter_bundles().len()),
        blocked_bundles: 0,
        approval_required: false,
    }
}

/// `hubs.repo.add`: one repository has one link. The same link again changes nothing; other settings are another trust,
/// so the old link goes first.
pub(super) fn add(cx: &ActContext, view: &dyn View, args: RepoAddArgs) -> Result<Answer, Refusal> {
    let source_class = args.source_class.unwrap_or(RepoSourceClass::RemoteHttps);
    let address = validate_external_repo_url(&args.url, source_class).map_err(refusal_of)?;
    let pin = args.pin.unwrap_or(HubPin::None);
    let implied = match &pin {
        HubPin::None => HubSyncPolicy::MirrorOfHub,
        pin => policy_of_pin(pin).map_err(invalid)?,
    };
    let of_class = match source_class {
        RepoSourceClass::RemoteHttps => HubKind::Git,
        RepoSourceClass::LocalAuthorized => HubKind::LocalDir,
    };
    let repo = RepoRecord {
        display_name: args.display_name.unwrap_or_else(|| address.repo_id.clone()),
        repo_id: address.repo_id,
        canonical_url: address.url,
        kind: args.kind.unwrap_or(of_class),
        source_class,
        pin,
        policy: args.policy.unwrap_or(implied),
        trusted_pubkey_hex: args.trusted_pubkey_hex,
        require_signed: args.require_signed.unwrap_or(false),
        last_synced_revision: None,
        last_manifest_digest: None,
        synced_bundle_ids: Vec::new(),
    };
    check_repo_settings(&repo).map_err(refusal_of)?;
    let key = repo_key(&repo.repo_id);
    if let Some(row) = own_row(view, cx, &key) {
        let kept: RepoRow = stored(&row)?;
        let settings = RepoRecord {
            last_synced_revision: None,
            last_manifest_digest: None,
            synced_bundle_ids: Vec::new(),
            ..kept.repo.clone()
        };
        if settings != repo {
            return Err(Refusal::new(
                words::REPO_INVALID,
                format!(
                    "the repository {} is linked with other settings: remove the link, then add it again",
                    repo.repo_id
                ),
            ));
        }
        let offered = offered_by(view, cx, &repo.repo_id)?;
        return Ok(done(&seen(view, cx, kept, &offered)?, Batch::new()));
    }
    let row = RepoRow {
        repo,
        signature: SignatureStanding::Absent,
        synced_at: None,
    };
    let batch = Batch::new()
        .expect(key.clone(), Expected::Absent)
        .put(draft(key, kinds::REPO, cx.place, &row)?);
    Ok(done(&seen(view, cx, row, &[])?, batch))
}

fn offered_by(
    view: &dyn View,
    cx: &ActContext,
    repo_id: &str,
) -> Result<Vec<RepoBundleRow>, Refusal> {
    Ok(staged_under(view, cx, &under_repo(repo_id))?
        .into_iter()
        .map(|(_, _, kept)| kept)
        .collect())
}

/// `hubs.repo.list`: the shipped catalogue, then every linked repository.
pub(super) fn list(cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
    let mut repos = vec![shipped_catalogue()];
    for (_, row) in own_rows(view, cx, &kinds::REPO, b"") {
        let kept: RepoRow = stored(&row)?;
        let offered = offered_by(view, cx, &kept.repo.repo_id)?;
        repos.push(seen(view, cx, kept, &offered)?);
    }
    Ok(Answer {
        output: encode(&RepoListOut { repos }),
        ..Answer::default()
    })
}

/// `hubs.repo.remove`: the link and what it offers go. What was installed from it stays, with where it came from.
pub(super) fn remove(
    cx: &ActContext,
    view: &dyn View,
    args: RepoRemoveArgs,
) -> Result<Answer, Refusal> {
    let key = repo_key(&args.repo_id);
    let mut batch = Batch::new();
    let row = own_row(view, cx, &key);
    if let Some(row) = &row {
        batch = batch
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key);
        for (staged, _, _) in staged_under(view, cx, &under_repo(&args.repo_id))? {
            batch = batch.delete(staged);
        }
    }
    let kept_bundles = bundles::installed_from(view, cx, &args.repo_id);
    Ok(done(
        &RepoRemoveOut {
            repo_id: args.repo_id,
            removed: row.is_some(),
            kept_bundles,
        },
        batch,
    ))
}

/// `hubs.repo.sync`: all of what came is checked before a row is written. The bundles it brings take the place of the ones
/// staged before.
pub(super) fn sync(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: RepoSyncArgs,
) -> Result<Answer, Refusal> {
    let (key, row, mut kept) = shown(view, cx, &args.repo_id)?;
    let Some(mut payload) = args.payload else {
        return Err(Refusal::new(
            words::TRANSPORT_NOT_BUILT,
            "this pack opens no repository itself: the host reads it and hands the bundles in `payload`",
        ));
    };
    let bounds = bounds(cx);
    for pack in payload
        .bundles
        .iter_mut()
        .flat_map(|bundle| &mut bundle.packs)
        .filter(|pack| !pack.files.is_empty())
    {
        (pack.files, _) = checked_package(std::mem::take(&mut pack.files), &bounds)?;
    }
    let detector = |bytes: &[u8]| {
        core.first_secret_pattern(bytes)
            .map(|found| found.is_some())
            .map_err(drop)
    };
    let stands = |key: &[u8], message: &[u8], signature: &[u8]| {
        core.signature_stands(key, message, signature)
    };
    let verified =
        verify_repo_sync_payload(&kept.repo, &payload, &detector, &stands).map_err(refusal_of)?;

    let mut batch = Batch::new().expect(key.clone(), Expected::Version(row.version()));
    let (mut offered, mut staged) = (Vec::new(), Vec::new());
    for bundle in verified.bundles {
        let row = RepoBundleRow {
            repo_id: args.repo_id.clone(),
            manifest: bundle.manifest,
            scan: bundle.scan,
            requested_powers: bundle.requested_powers,
            approval_required: bundle.approval_required,
        };
        let standing = bundles::installed(view, cx, &row.manifest.id)?;
        staged.push(BundleStaged {
            bundle_id: row.manifest.id.clone(),
            manifest_digest: row.manifest.manifest_digest.clone(),
            scan_summary: row.scan.clone(),
            requested_powers: row.requested_powers.clone(),
            approval_required: bundles::waits(standing.as_ref().map(|(_, row)| row), &row),
        });
        offered.push(row);
    }
    let mut dropped = Vec::new();
    for (key, _, earlier) in staged_under(view, cx, &under_repo(&args.repo_id))? {
        if offered
            .iter()
            .all(|row| row.manifest.id != earlier.manifest.id)
        {
            dropped.push(earlier.manifest.id);
            batch = batch.delete(key);
        }
    }
    for bundle in &offered {
        batch = batch.put(draft(
            staged_key(&args.repo_id, &bundle.manifest.id),
            kinds::REPO_BUNDLE,
            row.place,
            bundle,
        )?);
    }
    kept.repo.last_synced_revision = Some(payload.revision);
    kept.repo.last_manifest_digest = Some(verified.payload_digest);
    kept.repo.synced_bundle_ids = offered.iter().map(|row| row.manifest.id.clone()).collect();
    kept.signature = verified.signature;
    kept.synced_at = Some(cx.at.0);
    batch = batch.put(draft(key, kinds::REPO, row.place, &kept)?);
    Ok(done(
        &RepoSyncOut {
            repo: seen(view, cx, kept, &offered)?,
            staged,
            dropped,
        },
        batch,
    ))
}
