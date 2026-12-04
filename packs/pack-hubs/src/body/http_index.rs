//! This pack's own first transport: the index over HTTP. The rules are the ported ones (`hub_index`): a bounded
//! static index in the engine's schema or as a discovery index, every URL under the hub's endpoint and of its
//! origin, a content hash pin and no other, each file read under what is left of the package's bounds, an
//! artifact checked against its digest. The broker makes each request and follows no redirect; an answer that is
//! not a 2xx is refused. Old flow: `fetch_tree`, `well_known_files` and `discover` of the old HTTP fetcher.
//!
//! The host of every request is the host of the hub's row. No row of a pack's declared requests can name a host an
//! Owner adds later (the core's need G19), so today the Gate refuses the first request (`gate.read_outside_not_a_read`)
//! and nothing leaves; a hub whose row names a pack that fills `hubs.transport` is fetched through that pack.

use crate::forms::{FetchedPackage, HubSeen, ListedEntry, Listing, PackageFile, RefRow};
use crate::hub_index::{FetchBudget, FilesToFetch, HubListing, WellKnownFetch, check_digest, checked_hub_url, content_hash_pin, native_files_to_fetch, read_bounded_answer, read_hub_index, well_known_to_fetch};
use crate::skill_archive::{PackageBounds, read_skill_archive};
use crate::{ports, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::{CoreCalls, FarAnswer, PortCall, RequestFrame};

fn hub_said(why: &'static str) -> Refusal {
    Refusal::new(words::HUB_ANSWER_UNREADABLE, why)
}

/// One GET under the hub's endpoint, read under `limit`.
fn get(core: &dyn CoreCalls, url: &url::Url, limit: usize) -> Result<Vec<u8>, Refusal> {
    let host = url.host_str().ok_or_else(|| hub_said("invalid HTTP hub URL"))?;
    let host = url.port().map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
    let frame = RequestFrame { host, method: "GET".into(), path: url.path().into(), ..RequestFrame::default() };
    let answer = core.call_port(&PortCall::new(ports::TRANSPORT, ports::TRANSPORT_GET), &frame.encode(), None).answered()?;
    let far = FarAnswer::read(&answer).ok_or_else(|| hub_said("the hub's answer does not read as a far answer"))?;
    read_bounded_answer(far.status, &far.body, limit).map(<[u8]>::to_vec).map_err(hub_said)
}

/// The hub's index, read under `index_max_bytes` (`hubs.index.max_bytes`).
fn listing(core: &dyn CoreCalls, endpoint: &url::Url, index_max_bytes: usize) -> Result<HubListing, Refusal> {
    read_hub_index(&get(core, endpoint, index_max_bytes)?, index_max_bytes).map_err(hub_said)
}

/// The listed files, each read under the smaller of the file bound and what is left of the package bound.
fn files(core: &dyn CoreCalls, to_fetch: FilesToFetch, bounds: &PackageBounds) -> Result<Vec<PackageFile>, Refusal> {
    let mut budget = FetchBudget { file_max_bytes: bounds.file_max_bytes, remaining: bounds.max_bytes };
    let mut files = Vec::with_capacity(to_fetch.len());
    for (path, url) in to_fetch {
        let content = get(core, &url, budget.next_limit())?;
        budget.took(content.len());
        files.push(PackageFile { path, content });
    }
    Ok(files)
}

/// One followed ref of a hub over HTTP: the package's files as the hub serves them, and what its index says the
/// package is. The caller checks the tree, the bounds and the pin against the bytes; here the index must already
/// name the pinned hash (a native index) and an artifact must be the one its digest names (a discovery index).
pub(crate) fn fetch(core: &dyn CoreCalls, hub: &HubSeen, followed: &RefRow, bounds: &PackageBounds, index_max_bytes: usize) -> Result<FetchedPackage, Refusal> {
    let endpoint = checked_hub_url(&hub.endpoint).map_err(hub_said)?;
    let pinned = content_hash_pin(&followed.pin).map_err(|why| Refusal::new(words::ROW_INVALID, why))?;
    let (expected, files) = match listing(core, &endpoint, index_max_bytes)? {
        HubListing::Native(index) => {
            let (expected, to_fetch) = native_files_to_fetch(&index, &endpoint, &followed.ref_string, pinned).map_err(hub_said)?;
            (expected, files(core, to_fetch, bounds)?)
        }
        HubListing::WellKnown(index) => {
            let (expected, fetch) = well_known_to_fetch(&index, &endpoint, &followed.ref_string).map_err(hub_said)?;
            let files = match fetch {
                WellKnownFetch::SkillMd { url, digest } => {
                    let content = get(core, &url, bounds.file_max_bytes)?;
                    check_digest(digest.as_deref(), &content).map_err(hub_said)?;
                    vec![PackageFile { path: "SKILL.md".into(), content }]
                }
                WellKnownFetch::Archive { url, digest } => {
                    let archive = get(core, &url, bounds.max_bytes)?;
                    check_digest(digest.as_deref(), &archive).map_err(hub_said)?;
                    read_skill_archive(&archive, bounds).map_err(|why| Refusal::new(words::PACKAGE_INVALID, why))?
                }
                WellKnownFetch::Files(to_fetch) => files(core, to_fetch, bounds)?,
            };
            (expected, files)
        }
    };
    Ok(FetchedPackage { files, revision: pinned.to_owned(), expected: Some(expected) })
}

/// What a hub over HTTP lists. A native index names each entry's version and hash; a discovery index names
/// neither, and its entries are listed by name alone (the old fetcher read every listed skill to learn them:
/// reading a skill's record is its taker's). The index is static: `query` sifts it here.
pub(crate) fn list(core: &dyn CoreCalls, hub: &HubSeen, query: Option<&str>, index_max_bytes: usize) -> Result<Listing, Refusal> {
    let endpoint = checked_hub_url(&hub.endpoint).map_err(hub_said)?;
    let entries: Vec<ListedEntry> = match listing(core, &endpoint, index_max_bytes)? {
        HubListing::Native(index) => index.packages.into_iter().map(|e| ListedEntry { ref_string: e.ref_string, name: e.name, version: e.version, content_hash: Some(e.content_hash) }).collect(),
        HubListing::WellKnown(index) => index.skills.into_iter().map(|e| ListedEntry { ref_string: e.name.clone(), name: e.name, version: String::new(), content_hash: None }).collect(),
    };
    Ok(sifted(Listing { entries }, query))
}

/// A listing sifted here by a person's words: the entries whose name holds them, whatever the case. No request.
pub(crate) fn sifted(mut listing: Listing, query: Option<&str>) -> Listing {
    if let Some(words) = query.map(str::to_ascii_lowercase) {
        listing.entries.retain(|entry| entry.name.to_ascii_lowercase().contains(&words));
    }
    listing
}
