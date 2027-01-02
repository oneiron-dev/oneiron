//! Repositories outside: which address may be linked, which names a repository may publish under, and what a sync of one
//! must prove before a bundle of it is even offered. Nothing here installs anything, opens a socket or reads a file.
//!
//! What is checked of an address is its text. Where the name leads at the moment of a request (its address records, a
//! redirect) is the host's to check: it alone opens the connection.
//!
//! An error is the refusal's word, `: `, and the reason.

use crate::bundles::{effective_pin, resolved_packs, scan_blocks};
use crate::forms::{
    BundleManifest, BundleScanSummary, HubKind, HubPin, HubSyncPolicy, RepoRecord, RepoSourceClass,
    RepoSyncPayload, ScanCompleteness, ScanGovernance, ScanRisk, ScanVerdict, SignatureStanding,
};
use crate::package_tree::{check_tree_path, tree_hash};
use crate::ref_policy::{check_content_hash_hex, check_hub_text, check_policy_pin};
use crate::signal::static_input_digest;
use crate::starter_bundles::{
    Canonical, OFFICIAL_ORIGIN, OFFICIAL_PUBLISHER, canonical_bundle_bytes,
    canonical_bundle_digest, protected_official_bundle_ids, shipped_pack_names,
};
use crate::static_scan::{
    DeclaredSurface, ScanBudget, capability_surface, parse_declared_surface, static_pack_scan,
    static_skill_scan,
};
use core_pack_api::base::hex::{decode_vec, is_lower_hex};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::CORE_PREFIXES;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

pub const URL_REFUSED: &str = concat!(
    "hubs.repo_invalid: a repository is linked by an https:// address or as owner/repo, ",
    "with no login, query, fragment, escape or dot segment",
);
pub const HOST_REFUSED: &str =
    "hubs.repo_invalid: an address inside this machine or a private network is not linked";
pub const LOCAL_REFUSED: &str =
    "hubs.repo_invalid: an authorized folder is named by its plain path inside the host's own root";
pub const NAMESPACE_REFUSED: &str = concat!(
    "hubs.namespace_protected: that name belongs to Oneiron or to the core: ",
    "a repository from outside does not publish under it",
);
pub const NAME_REFUSED: &str =
    "hubs.repo_invalid: a bundle's id, its publisher or a pack's name is not written as one";
pub const SETTINGS_REFUSED: &str =
    "hubs.repo_invalid: the repository's transport, pin, policy and key do not fit together";
pub const DIGEST_MISMATCH: &str =
    "hubs.pin_mismatch: a stated digest is not the digest of what came";
pub const PIN_MISMATCH: &str =
    "hubs.pin_mismatch: what came is not what the repository is pinned to";
pub const PAYLOAD_REFUSED: &str = concat!(
    "hubs.repo_invalid: what came does not hold together: every bundle stands once, ",
    "and every pack is named by its bundle with the hash of its files",
);
pub const SIGNATURE_MISSING: &str =
    "hubs.repo_invalid: this repository takes signed content alone, and no signature came";
pub const SIGNATURE_REFUSED: &str =
    "hubs.repo_invalid: the signature is not one of the repository's trusted key over this content";
pub const SIGNATURE_UNCHECKED: &str = concat!(
    "hubs.repo_invalid: this repository takes signed content alone, ",
    "and this build has no way to check a signature",
);

/// An address that may be linked, in its one form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonicalRepoUrl {
    /// `owner/repo` at GitHub, `host/path` elsewhere, `local:path` for an authorized folder.
    pub repo_id: String,
    pub url: String,
    pub source_class: RepoSourceClass,
}

/// Reads an address by the rule of its class. The two classes never meet: a folder is no remote address, and a remote
/// address never names a folder.
///
/// # Errors
/// The address breaks a rule of its class.
pub fn validate_external_repo_url(
    url: &str,
    source_class: RepoSourceClass,
) -> Result<CanonicalRepoUrl, &'static str> {
    match source_class {
        RepoSourceClass::RemoteHttps => remote(url),
        RepoSourceClass::LocalAuthorized => {
            check_tree_path(url).map_err(|_| LOCAL_REFUSED)?;
            if url.starts_with('~') || url.chars().any(|c| c.is_control() || c == '%') {
                return Err(LOCAL_REFUSED);
            }
            let id = format!("local:{url}");
            Ok(CanonicalRepoUrl {
                repo_id: id.clone(),
                url: id,
                source_class,
            })
        }
    }
}

fn github_part(part: &str, dots: bool) -> bool {
    !part.is_empty()
        && part.len() <= 100
        && !part.starts_with(['.', '-'])
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || (dots && b"._".contains(&b)))
}

fn remote(written: &str) -> Result<CanonicalRepoUrl, &'static str> {
    // Read before the parser makes it plain: it would resolve a dot segment and turn a backslash.
    if written.len() > 2048
        || written
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "\\%@?#".contains(c))
        || written.split('/').any(|part| part == "." || part == "..")
    {
        return Err(URL_REFUSED);
    }
    if let Some((owner, repo)) = written
        .split_once('/')
        .filter(|(_, repo)| !written.contains(':') && !repo.contains('/'))
    {
        let repo = repo.strip_suffix(".git").unwrap_or(repo);
        if owner.eq_ignore_ascii_case("localhost") {
            return Err(HOST_REFUSED);
        }
        return if github_part(owner, false) && github_part(repo, true) {
            Ok(at_github(owner, repo))
        } else {
            Err(URL_REFUSED)
        };
    }
    let url = url::Url::parse(written).map_err(|_| URL_REFUSED)?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(URL_REFUSED);
    }
    let host = match url.host().ok_or(URL_REFUSED)? {
        url::Host::Ipv4(ip) if !public_v4(ip.octets()) => return Err(HOST_REFUSED),
        url::Host::Ipv6(ip) if !public_v6(ip.segments()) => return Err(HOST_REFUSED),
        url::Host::Domain(name) if !public_name(name) => return Err(HOST_REFUSED),
        url::Host::Domain(name) => name.trim_end_matches('.').to_owned(),
        ip => ip.to_string(),
    };
    let path = url.path().trim_end_matches('/');
    let path = path
        .strip_suffix(".git")
        .unwrap_or(path)
        .trim_start_matches('/');
    if path.is_empty() || path.split('/').any(str::is_empty) {
        return Err(URL_REFUSED);
    }
    if host == "github.com" && url.port().is_none() {
        let (owner, repo) = path
            .split_once('/')
            .filter(|(owner, repo)| github_part(owner, false) && github_part(repo, true))
            .ok_or(URL_REFUSED)?;
        return Ok(at_github(owner, repo));
    }
    let at = url
        .port()
        .map_or(host.clone(), |port| format!("{host}:{port}"));
    Ok(CanonicalRepoUrl {
        repo_id: format!("{at}/{path}"),
        url: format!("https://{at}/{path}"),
        source_class: RepoSourceClass::RemoteHttps,
    })
}

/// GitHub reads the two parts in any case, so the id is written in one. An owner there has no dot and a host elsewhere
/// has one: the two forms of an id never meet.
fn at_github(owner: &str, repo: &str) -> CanonicalRepoUrl {
    CanonicalRepoUrl {
        repo_id: format!("{owner}/{repo}").to_ascii_lowercase(),
        url: format!("https://github.com/{owner}/{repo}"),
        source_class: RepoSourceClass::RemoteHttps,
    }
}

/// What is left of the old range when this host, private networks, links, tests, shared and reserved ranges are out.
fn public_v4([a, b, c, _]: [u8; 4]) -> bool {
    !matches!(
        (a, b, c),
        (0 | 10 | 127 | 224.., ..)
            | (100, 64..128, _)
            | (169, 254, _)
            | (172, 16..32, _)
            | (192, 168, _)
            | (192, 0, 0 | 2)
            | (198, 18 | 19, _)
            | (198, 51, 100)
            | (203, 0, 113)
    )
}

/// The global range alone, without the parts of it that carry another address inside.
fn public_v6([a, b, ..]: [u16; 8]) -> bool {
    (0x2000..0x4000).contains(&a) && a != 0x2002 && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
}

fn public_name(name: &str) -> bool {
    let name = name.trim_end_matches('.');
    let last = name.rsplit('.').next().unwrap_or_default();
    name.contains('.')
        && ![
            "localhost",
            "local",
            "localdomain",
            "internal",
            "intranet",
            "lan",
            "home",
            "corp",
            "arpa",
        ]
        .contains(&last)
}

/// Whether a repository's settings fit together: a folder is read as a folder and a remote address is not; a pin fits its
/// policy, and a commit is a whole one; a repository that takes signed content alone names the key.
///
/// # Errors
/// They do not.
pub fn check_repo_settings(repo: &RepoRecord) -> Result<(), &'static str> {
    let local = repo.source_class == RepoSourceClass::LocalAuthorized;
    let pinned = match (repo.policy, &repo.pin) {
        (HubSyncPolicy::MirrorOfHub, pin) => *pin == HubPin::None,
        (policy, pin) => {
            check_policy_pin(policy, pin).is_ok() && crate::ref_policy::check_hub_pin(pin).is_ok()
        }
    };
    let commit = match &repo.pin {
        HubPin::Commit(commit) => exact_commit(commit),
        _ => true,
    };
    let key = match &repo.trusted_pubkey_hex {
        Some(key) => is_lower_hex(key, Some(64)),
        None => !repo.require_signed,
    };
    if local != (repo.kind == HubKind::LocalDir)
        || !pinned
        || !commit
        || !key
        || check_hub_text(&repo.display_name, "").is_err()
    {
        return Err(SETTINGS_REFUSED);
    }
    Ok(())
}

fn exact_commit(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64) && is_lower_hex(commit, None)
}

/// The id a repository's bundle has in this vault: the repository's id, `/`, and the publisher's own.
#[must_use]
pub fn qualified_bundle_id(repo_id: &str, bundle_id: &str) -> String {
    let local = own_bundle_id(repo_id, bundle_id);
    format!("{repo_id}/{local}")
}

fn own_bundle_id<'a>(repo_id: &str, bundle_id: &'a str) -> &'a str {
    bundle_id
        .strip_prefix(repo_id)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(bundle_id)
}

fn plain_word(word: &str, more: &[u8]) -> bool {
    !word.is_empty()
        && word.len() <= 64
        && !word.starts_with(['-', '.', '_'])
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || more.contains(&b))
}

/// Whether a repository may publish under these names. Oneiron's publisher, its bundles, its packs and the core's own
/// names are taken. The names are lowercase ASCII, so none only looks like another.
///
/// # Errors
/// A name is protected, or is not written as a name.
pub fn check_namespace_ownership<'a>(
    repo_id: &str,
    publisher: &str,
    bundle_id: &str,
    pack_ids: impl IntoIterator<Item = &'a str>,
) -> Result<(), &'static str> {
    let claimed = publisher.trim().to_ascii_lowercase();
    let own = own_bundle_id(repo_id, bundle_id);
    if repo_id == OFFICIAL_ORIGIN
        || claimed == OFFICIAL_PUBLISHER
        || claimed.split('.').next() == Some("oneiron")
        || protected_official_bundle_ids().contains(own.trim().to_ascii_lowercase().as_str())
    {
        return Err(NAMESPACE_REFUSED);
    }
    if !plain_word(publisher, b"._") || !plain_word(own, b"") {
        return Err(NAME_REFUSED);
    }
    let shipped = shipped_pack_names();
    for pack in pack_ids {
        let name = Name::parse(pack).map_err(|_| NAME_REFUSED)?;
        if shipped
            .iter()
            .any(|taken| name.is_under(&Name::new(*taken)))
            || CORE_PREFIXES.iter().any(|core| name.is_under(core))
        {
            return Err(NAMESPACE_REFUSED);
        }
    }
    Ok(())
}

/// The digest of everything a sync brings: the revision, and of each bundle its manifest's digest and the powers its
/// packs ask for. The files are in it through the hash each pack is named with.
#[must_use]
pub fn repo_payload_digest(payload: &RepoSyncPayload) -> String {
    let mut to = Canonical::of("oneiron.repo.payload.v1");
    to.text(&payload.revision);
    let bundles: BTreeMap<String, BTreeSet<String>> = payload
        .bundles
        .iter()
        .map(|bundle| {
            (
                canonical_bundle_digest(&bundle.manifest),
                stated_powers(bundle),
            )
        })
        .collect();
    to.count(bundles.len());
    for (digest, powers) in &bundles {
        to.text(digest);
        to.texts(powers.iter().map(String::as_str));
    }
    to.digest()
}

/// The bytes a publisher signs.
#[must_use]
pub fn repo_signing_message(payload_digest: &str) -> Vec<u8> {
    format!("oneiron.repo.signature.v1\n{payload_digest}").into_bytes()
}

fn stated_powers(bundle: &crate::forms::RepoBundlePayload) -> BTreeSet<String> {
    bundle
        .packs
        .iter()
        .flat_map(|pack| {
            pack.requested_powers
                .iter()
                .map(|power| format!("{}:{power}", pack.pack_id))
        })
        .collect()
}

/// Asks whether a signature of this key stands over this message (key, message, signature). None: it cannot be checked
/// here.
pub type SignatureCheck<'a> = &'a dyn Fn(&[u8], &[u8], &[u8]) -> Option<bool>;

/// The secret detector of the core: whether these bytes carry a credential. An error is its own failure.
pub type Detector<'a> = &'a dyn Fn(&[u8]) -> Result<bool, ()>;

/// One bundle that passed a sync, under the id it has in this vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedBundle {
    pub manifest: BundleManifest,
    pub scan: BundleScanSummary,
    /// Each as `<pack>:<power>`: what the packs say they ask for, and the needs their skills declare.
    pub requested_powers: Vec<String>,
    /// Always true: a sync installs nothing.
    pub approval_required: bool,
}

/// A sync that passed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedSync {
    pub payload_digest: String,
    pub signature: SignatureStanding,
    pub bundles: Vec<StagedBundle>,
}

/// Checks what a repository brought: the names, every digest (computed again, never believed), the pin, the signature;
/// and scans every file. One fault refuses the whole sync. A bundle whose scan is bad is staged and marked: it is
/// shown, and an install of it is stopped.
///
/// # Errors
/// The first fault found.
pub fn verify_repo_sync_payload(
    repo: &RepoRecord,
    payload: &RepoSyncPayload,
    detector: Detector<'_>,
    signature: SignatureCheck<'_>,
) -> Result<VerifiedSync, &'static str> {
    check_repo_settings(repo)?;
    check_hub_text(&payload.revision, PAYLOAD_REFUSED)?;
    let mut bundles: BTreeMap<String, StagedBundle> = BTreeMap::new();
    for bundle in &payload.bundles {
        let staged = verified_bundle(repo, &payload.revision, bundle, detector)?;
        if bundles.insert(staged.manifest.id.clone(), staged).is_some() {
            return Err(PAYLOAD_REFUSED);
        }
    }
    let payload_digest = repo_payload_digest(payload);
    let pinned = match &repo.pin {
        HubPin::Commit(commit) => payload.revision == *commit,
        HubPin::ContentHash(hash) => payload_digest == *hash,
        HubPin::Semver(_) | HubPin::Tag(_) | HubPin::None => true,
    };
    if !pinned {
        return Err(PIN_MISMATCH);
    }
    let signature = checked_signature(repo, payload, &payload_digest, signature)?;
    Ok(VerifiedSync {
        payload_digest,
        signature,
        bundles: bundles.into_values().collect(),
    })
}

fn checked_signature(
    repo: &RepoRecord,
    payload: &RepoSyncPayload,
    payload_digest: &str,
    check: SignatureCheck<'_>,
) -> Result<SignatureStanding, &'static str> {
    let (signature, key) = match (&payload.signature_hex, &payload.publisher_pubkey_hex) {
        (None, None) if repo.require_signed => return Err(SIGNATURE_MISSING),
        (None, None) => return Ok(SignatureStanding::Absent),
        (Some(signature), Some(key)) => (signature, key),
        _ => return Err(SIGNATURE_REFUSED),
    };
    // A key the payload brings proves nothing by itself: only the one this vault was told to trust counts.
    let trusted = repo.trusted_pubkey_hex.as_ref();
    if trusted.is_some_and(|trusted| trusted != key)
        || !is_lower_hex(key, Some(64))
        || !is_lower_hex(signature, Some(128))
    {
        return Err(SIGNATURE_REFUSED);
    }
    let (Some(key), Some(signature)) = (decode_vec(key), decode_vec(signature)) else {
        return Err(SIGNATURE_REFUSED);
    };
    match check(&key, &repo_signing_message(payload_digest), &signature) {
        Some(false) => Err(SIGNATURE_REFUSED),
        Some(true) if trusted.is_some() => Ok(SignatureStanding::Verified),
        // No key was trusted, so nothing that came can meet the rule (`check_repo_settings` keeps no such link).
        Some(true) if repo.require_signed => Err(SIGNATURE_REFUSED),
        None if repo.require_signed => Err(SIGNATURE_UNCHECKED),
        Some(true) | None => Ok(SignatureStanding::Unchecked),
    }
}

fn verified_bundle(
    repo: &RepoRecord,
    revision: &str,
    bundle: &crate::forms::RepoBundlePayload,
    detector: Detector<'_>,
) -> Result<StagedBundle, &'static str> {
    let stated = &bundle.manifest;
    check_namespace_ownership(
        &repo.repo_id,
        &stated.publisher,
        &stated.id,
        stated.packs.iter().map(|pack| pack.pack_id.as_str()),
    )?;
    if stated.origin_hub != repo.repo_id {
        return Err(NAMESPACE_REFUSED);
    }
    if stated.manifest_digest != canonical_bundle_digest(stated) {
        return Err(DIGEST_MISMATCH);
    }
    for text in [&stated.name, &stated.revision] {
        check_hub_text(text, PAYLOAD_REFUSED)?;
    }
    let named = resolved_packs(stated)?;
    for pack in &stated.packs {
        let Some(integrity) = &pack.integrity else {
            return Err(PAYLOAD_REFUSED);
        };
        check_content_hash_hex(integrity.strip_prefix("sha256:").unwrap_or(integrity))
            .map_err(|_| PAYLOAD_REFUSED)?;
        if matches!(&pack.pin, HubPin::Commit(commit) if !exact_commit(commit) || commit != revision)
        {
            return Err(PIN_MISMATCH);
        }
    }
    let mut brought = BTreeMap::new();
    for pack in &bundle.packs {
        let Some(name) = named.get(&pack.pack_id) else {
            return Err(PAYLOAD_REFUSED);
        };
        if brought.insert(pack.pack_id.as_str(), pack).is_some()
            || pack
                .requested_powers
                .iter()
                .any(|power| Name::parse(power).is_err())
        {
            return Err(PAYLOAD_REFUSED);
        }
        // A pack that came without files is no mismatch: its scan is not complete.
        if !pack.files.is_empty() {
            let hash = tree_hash(
                pack.files
                    .iter()
                    .map(|file| (file.path.as_str(), file.content.as_slice())),
            )
            .map_err(|_| PAYLOAD_REFUSED)?;
            if HubPin::ContentHash(hash) != effective_pin(name) {
                return Err(DIGEST_MISMATCH);
            }
        }
    }
    let mut powers = stated_powers(bundle);
    let (mut files, mut surfaces) = (BTreeMap::new(), Vec::new());
    for pack_id in named.keys() {
        let mut of_pack: Vec<_> = brought
            .get(pack_id.as_str())
            .map(|pack| pack.files.iter().collect())
            .unwrap_or_default();
        of_pack.sort_by(|a, b| a.path.cmp(&b.path));
        for file in &of_pack {
            if file.path.rsplit('/').next() != Some("SKILL.md") {
                continue;
            }
            surfaces.push((
                file.content.as_slice(),
                parse_declared_surface(&file.content),
            ));
            if let Some(needs) = capability_surface(&file.content) {
                for (sort, needs) in [
                    ("bin", needs.bins),
                    ("env", needs.env),
                    ("mcp", needs.mcp),
                    ("tool", needs.allowed_tools),
                ] {
                    powers.extend(
                        needs
                            .into_iter()
                            .map(|need| format!("{pack_id}:{sort}:{need}")),
                    );
                }
            }
        }
        files.insert(pack_id.as_str(), of_pack);
    }
    let scan = scanned(stated, &files, &surfaces, &powers, detector);
    let manifest = BundleManifest {
        id: qualified_bundle_id(&repo.repo_id, &stated.id),
        ..stated.clone()
    };
    Ok(StagedBundle {
        manifest,
        scan,
        requested_powers: powers.into_iter().collect(),
        approval_required: true,
    })
}

fn scanned(
    manifest: &BundleManifest,
    files: &BTreeMap<&str, Vec<&crate::forms::PackageFile>>,
    skills: &[(&[u8], DeclaredSurface)],
    powers: &BTreeSet<String>,
    detector: Detector<'_>,
) -> BundleScanSummary {
    let failed = Cell::new(false);
    // A detector that fails is a hit and an incomplete scan, as in the scan of one package.
    let carries = |bytes: &[u8]| {
        detector(bytes).unwrap_or_else(|()| {
            failed.set(true);
            true
        })
    };
    let text = canonical_bundle_bytes(manifest);
    let budget = ScanBudget {
        file_max_bytes: usize::MAX,
        package_max_bytes: usize::MAX,
    };
    let mut receipts = vec![static_pack_scan(&[&text], 0, carries)];
    for of_pack in files.values() {
        let contents: Vec<&[u8]> = of_pack.iter().map(|file| file.content.as_slice()).collect();
        receipts.push(static_pack_scan(&contents, 0, carries));
    }
    receipts.extend(skills.iter().map(|(record, surface)| {
        static_skill_scan(&[record], record, *surface, budget, 0, carries)
    }));

    let asks = if powers.is_empty() {
        ScanRisk::None
    } else {
        ScanRisk::Low
    };
    let risk = receipts
        .iter()
        .map(|receipt| receipt.risk)
        .max()
        .unwrap_or(ScanRisk::None)
        .max(asks);
    let complete = !failed.get()
        && receipts
            .iter()
            .all(|receipt| receipt.completeness == ScanCompleteness::Complete);
    let completeness = if complete {
        ScanCompleteness::Complete
    } else {
        ScanCompleteness::Partial
    };
    let (verdict, governance) = if risk >= ScanRisk::High {
        (ScanVerdict::Suspicious, ScanGovernance::Discouraged)
    } else {
        (ScanVerdict::Unknown, ScanGovernance::Recommended)
    };

    let mut parts: Vec<&[u8]> = vec![&text];
    for (pack, of_pack) in files {
        parts.push(pack.as_bytes());
        parts.extend(
            of_pack
                .iter()
                .flat_map(|file| [file.path.as_bytes(), file.content.as_slice()]),
        );
    }
    parts.extend(powers.iter().map(String::as_bytes));
    let blocked = scan_blocks(verdict, completeness, risk, governance);
    let reason = match (risk >= ScanRisk::High, complete) {
        (_, false) => "the scan did not read everything",
        (true, true) => "a file carries a credential",
        (false, true) => "",
    };
    BundleScanSummary {
        verdict,
        completeness,
        risk,
        governance,
        scan_input_digest: static_input_digest(&parts),
        blocked,
        blocked_reason: blocked.then(|| reason.to_owned()),
    }
}

#[cfg(test)]
mod sync_tests;
