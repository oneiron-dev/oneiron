//! A fetched package: `hubs.fetch`, `hubs.drop`, `hubs.origin`. Old rules: a package is kept only whole and by
//! its content hash (`package_tree`), under the bounds of a package (`skill_archive`); bytes that are not the
//! bytes a ref is pinned to are dropped before anything reads them; the same content through two hubs is one
//! set of bytes with two origin rows. A package's row is its source's (the hub and the ref it was fetched from);
//! an origin that was taken carries a durable link to its holder (old `source_custody`: kept rows hold holder
//! and hash, not source bytes).

use super::hub_rows::hub_shown;
use super::{
    HubsBody, cap, done, draft, encode, exactly, invalid, key_of_this_act, no_such_package,
    origin_prefix, own_row, own_rows, package_key, ref_key, stored, transport_not_built,
    under_hash,
};
use crate::forms::{FetchRequest, FetchedPackage, HubKind, HubPin, OriginKept, OriginRow, PackageArgs, PackageDone, PackageFile, PackageOfRef, PackageRow, RefArgs, RefRow};
use crate::package_tree::tree_hash;
use crate::ref_policy::{check_content_hash_hex, check_hub_text};
use crate::skill_archive::{PackageBounds, encoded_file_bytes};
use crate::{PACK, keys, kinds, ports, receipt_words, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, ByteRange, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, BoundEnvelope, CoreCalls, HeldAct, PortAnswer, PortCall};

/// The bounds of a package in force for this act: each one the Owner has set, and no other.
pub(super) fn bounds(cx: &ActContext) -> PackageBounds {
    PackageBounds {
        max_bytes: cap(cx, &keys::PACKAGE_MAX_BYTES),
        file_max_bytes: cap(cx, &keys::PACKAGE_FILE_MAX_BYTES),
        expanded_max_bytes: cap(cx, &keys::PACKAGE_EXPANDED_MAX_BYTES),
        max_files: cap(cx, &keys::PACKAGE_MAX_FILES),
    }
}

fn package_invalid(why: impl Into<String>) -> Refusal {
    Refusal::new(words::PACKAGE_INVALID, why.into())
}

/// The files a transport answered, as a package: under the bounds in force, every path by the tree's rule, in
/// path order, with the content hash. What a transport says is data; nothing of it is kept before this passes.
pub(crate) fn checked_package(mut files: Vec<PackageFile>, bounds: &PackageBounds) -> Result<(Vec<PackageFile>, String), Refusal> {
    if files.len() > bounds.max_files {
        return Err(package_invalid(format!("the package holds {} files, more than {} allows ({})", files.len(), keys::PACKAGE_MAX_FILES, bounds.max_files)));
    }
    let (mut encoded, mut raw) = (0usize, 0usize);
    for file in &files {
        if file.content.len() > bounds.file_max_bytes {
            return Err(package_invalid(format!("a file of the package is larger than {} allows ({} bytes)", keys::PACKAGE_FILE_MAX_BYTES, bounds.file_max_bytes)));
        }
        encoded = encoded.saturating_add(encoded_file_bytes(file.path.len(), file.content.len()));
        raw = raw.saturating_add(file.content.len());
    }
    // The old package's own bound ("hub package total size exceeds the maximum"), for every transport alike.
    if raw > bounds.max_bytes {
        return Err(package_invalid(format!("the package's files are larger in sum than {} allows ({} bytes)", keys::PACKAGE_MAX_BYTES, bounds.max_bytes)));
    }
    if encoded > bounds.expanded_max_bytes {
        return Err(package_invalid(format!("the package's files are larger than {} allows ({} bytes)", keys::PACKAGE_EXPANDED_MAX_BYTES, bounds.expanded_max_bytes)));
    }
    let hash = tree_hash(files.iter().map(|file| (file.path.as_str(), file.content.as_slice()))).map_err(package_invalid)?;
    files.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
    Ok((files, hash))
}

/// The pin against what was fetched. A content hash pins the bytes; a commit pins the revision the hub resolved;
/// a tag or a version names a ref that may move, and what moved is seen as an update, not as a mismatch.
pub(super) fn check_pin(pin: &HubPin, content_hash: &str, revision: &str) -> Result<(), Refusal> {
    let mismatch = |what: &str| Refusal::new(words::PIN_MISMATCH, format!("the fetched {what} is not the one the ref is pinned to: the bytes were dropped and nothing was kept"));
    match pin {
        HubPin::ContentHash(pinned) if pinned != content_hash => Err(mismatch("content hash")),
        HubPin::Commit(pinned) if pinned != revision => Err(mismatch("commit")),
        _ => Ok(()),
    }
}

/// The package row of one source that the call may see, with its key.
pub(super) fn package_shown(view: &dyn View, cx: &ActContext, of: &PackageOfRef) -> Result<(RowKey, Row, PackageRow), Refusal> {
    check_content_hash_hex(&of.content_hash).map_err(invalid)?;
    let key = package_key(&of.content_hash, &of.hub, &of.ref_string);
    let row = own_row(view, cx, &key).ok_or_else(|| no_such_package(&of.content_hash))?;
    let package = stored(&row)?;
    Ok((key, row, package))
}

/// The files of a package, read from the large bytes its row uses.
pub(super) fn files_of(view: &dyn View, core: &dyn CoreCalls, key: &RowKey, package: &PackageRow) -> Result<Vec<PackageFile>, Refusal> {
    let bytes = core.read_blob(view, key, &package.blob, ByteRange { from: 0, len: package.bytes_len })?;
    exactly(&bytes).ok_or_else(|| package_invalid("the package's kept bytes do not read as its files"))
}

/// A new pin can resolve to identical bytes. Refresh the evidence for this source
/// without losing the holder that a previous take left on the origin.
fn keep_origin(
    view: &dyn View,
    cx: &ActContext,
    place: Place,
    fetched: OriginKept,
) -> Result<(RowKey, Batch), Refusal> {
    let prefix = origin_prefix(&fetched.content_hash, &fetched.hub, &fetched.ref_string);
    let existing_origins = own_rows(view, cx, &kinds::ORIGIN, &prefix);
    let mut previous = None;
    for (key, row) in existing_origins {
        let origin: OriginKept = stored(&row)?;
        if origin.revision == fetched.revision && origin.pin == fetched.pin {
            return Ok((key, Batch::new()));
        }
        previous = Some((key, row, origin));
    }
    if let Some((key, row, mut origin)) = previous {
        origin.pin = fetched.pin;
        origin.revision = fetched.revision;
        let batch = Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .put(draft(key.clone(), kinds::ORIGIN, row.place, &origin)?);
        Ok((key, batch))
    } else {
        let key = key_of_this_act(kinds::ORIGIN, &prefix, cx);
        let batch = Batch::new().put(draft(key.clone(), kinds::ORIGIN, place, &fetched)?);
        Ok((key, batch))
    }
}

/// A look can take these checked files before the fetch is committed. The view can
/// see an earlier package with this hash, but not a row or blob just staged here.
pub(super) struct FreshPackage {
    pub files: Vec<PackageFile>,
    pub staged: Option<PackageRow>,
    pub origin: (RowKey, OriginKept),
}

pub(super) enum Fetching {
    Waiting(HeldAct),
    /// The package batch always stands. A take writes the origin and ref with
    /// their holder and taken hash instead of the fetch's `seen` writes.
    Kept {
        kept: PackageDone,
        batch: Batch,
        seen: Batch,
        followed: RefRow,
        place: Place,
        fresh: FreshPackage,
    },
}

impl HubsBody {
    /// `hubs.fetch`: one followed ref, through the hub's transport. It keeps one package by its hash (none when
    /// the hash is held already), one origin row for this hub and ref, and what the ref's row saw.
    pub(super) fn fetch(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: RefArgs) -> Result<Answer, Refusal> {
        match self.fetch_ref(cx, view, core, &args)? {
            Fetching::Waiting(held) => Ok(Answer::waiting_on(held)),
            Fetching::Kept { kept, batch, seen, .. } => {
                Ok(done(&kept, batch.and(seen))?.ending_in(receipt_words::FETCHED))
            }
        }
    }

    /// The fetch itself, for `hubs.fetch` and for a look for updates.
    pub(super) fn fetch_ref(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &RefArgs) -> Result<Fetching, Refusal> {
        let (_, hub) = hub_shown(view, cx, &args.hub)?;
        let ref_key = ref_key(&args.hub, &args.ref_string);
        let ref_row = own_row(view, cx, &ref_key).ok_or_else(|| Refusal::new(words::NO_SUCH_REF, format!("the hub {} follows no ref of that name: hubs.ref.set first", hub.hub.short())))?;
        let followed: RefRow = stored(&ref_row)?;
        let bounds = bounds(cx);
        let mut member = crate::hub_index::bundle_member(&followed.ref_string).map_err(invalid)?;
        let mut fetched: FetchedPackage = match (hub.filler.clone(), hub.kind) {
            // A pack that brings a protocol of its own, named by the hub's row.
            (Some(filler), _) => {
                let request = FetchRequest { hub: hub.clone(), ref_string: followed.ref_string.clone(), pin: followed.pin.clone() };
                // The request is made from the ref's row: the fill is bound to it at the version read, so a held
                // entry of the transport ends when the ref (its pin) is changed or erased before its yes. The pack's
                // own job runs at the vault's level and names the place of the ref it read.
                let bound_to_the_ref = BoundEnvelope::of_row(ref_key.clone(), ref_row.version(), cx.actor.id);
                let call = PortCall::new(ports::TRANSPORT, ports::TRANSPORT_FETCH).filled_by(filler);
                let call = if cx.is_own_act_of(&PACK) { call.at(ref_row.place) } else { call };
                match core.call_port(&call, &encode(&request), Some(&bound_to_the_ref)) {
                    PortAnswer::Answered(bytes) if bytes.len() > bounds.expanded_max_bytes => return Err(package_invalid(format!("the transport's answer is larger than {} allows ({} bytes)", keys::PACKAGE_EXPANDED_MAX_BYTES, bounds.expanded_max_bytes))),
                    PortAnswer::Answered(bytes) => exactly(&bytes).ok_or_else(|| Refusal::new(words::HUB_ANSWER_UNREADABLE, "the transport's answer does not read as a fetched package"))?,
                    PortAnswer::Held(held) => return Ok(Fetching::Waiting(held)),
                    PortAnswer::Refused(refusal) => return Err(refusal),
                    PortAnswer::DoneNotAtHand(_) | PortAnswer::Journalled(_) => return Err(Refusal::new(words::HUB_ANSWER_UNREADABLE, "the transport's answer is not at hand: fetch again")),
                }
            }
            (None, HubKind::HttpIndex) => super::http_index::fetch(
                core,
                &hub,
                &followed,
                &bounds,
                cap(cx, &keys::INDEX_MAX_BYTES),
            )?,
            (None, HubKind::Git | HubKind::LocalDir) => return Err(transport_not_built()),
        };
        // What a transport says of the package is text from outside: each part a hub text, under its bound.
        let said = |why| Refusal::new(words::HUB_ANSWER_UNREADABLE, why);
        check_hub_text(&fetched.revision, "latest seen revision must be non-empty").map_err(said)?;
        if let Some(expected) = &fetched.expected {
            check_hub_text(&expected.name, "package name must be non-empty").map_err(said)?;
            [Some(&expected.description), expected.version.as_ref()].into_iter().flatten().filter(|text| !text.is_empty()).try_for_each(|text| check_hub_text(text, "package metadata is too long")).map_err(said)?;
        }
        if let Some(address) = &mut member {
            // HTTP proves the independently pinned tree; a Git transport must prove the revision too.
            if hub.filler.is_some() && fetched.revision != address.commit {
                return Err(Refusal::new(
                    words::PIN_MISMATCH,
                    format!(
                        "{} moved from {} to {}; review a fresh diff",
                        address.reference, address.commit, fetched.revision
                    ),
                ));
            }
            address.repo.get_or_insert_with(|| hub.endpoint.clone());
            fetched.resolve_member(address).map_err(package_invalid)?;
        }
        let (files, content_hash) = checked_package(fetched.files, &bounds)?;
        check_pin(&followed.pin, &content_hash, &fetched.revision)?;

        // What a fetch keeps lands at the place of the ref's row: where the hub lives, whoever asked. The package's
        // row is this source's own (its kind, its taker): the same bytes held for another source, here or at a
        // place this call does not reach, change nothing of this answer; the Store keeps the bytes once.
        let mut batch = Batch::new();
        let package_key = package_key(&content_hash, &hub.hub, &followed.ref_string);
        let resolved = member
            .map(|member| {
                let main = files
                    .iter()
                    .find(|file| file.path == member.member_path)
                    .expect("resolved member");
                if member.integrity.as_deref().is_some_and(|hash| {
                    hash.strip_prefix("sha256:").unwrap_or(hash) != content_hash
                }) {
                    return Err(Refusal::new(
                        words::PIN_MISMATCH,
                        "the resolved tree differs from the member's integrity hash",
                    ));
                }
                Ok(crate::forms::ResolvedMember {
                    member,
                    member_hash: core_pack_api::ContentHash::of(&main.content),
                    content_hash: content_hash.clone(),
                    reference: ref_key.clone(),
                })
            })
            .transpose()?;
        let package_changed = own_row(view, cx, &package_key)
            .is_none_or(|old| resolved.is_some() && old.stamp != ref_row.stamp);
        let bind_member = resolved.is_some() && package_changed;
        let staged = if package_changed {
            let bytes = encode(&files);
            let blob = core.stage_blob(&bytes)?;
            let row = PackageRow {
                kind: followed.kind.clone(),
                taker: followed.taker.clone(),
                blob,
                bytes_len: bytes.len() as u64,
                files: u32::try_from(files.len()).unwrap_or(u32::MAX),
                hub: hub.hub,
                ref_string: followed.ref_string.clone(),
                expected: fetched.expected,
                resolved,
            };
            batch = batch
                .put(draft(
                    package_key.clone(),
                    kinds::PACKAGE,
                    ref_row.place,
                    &row,
                )?)
                .use_blob(package_key, blob);
            Some(row)
        } else {
            None
        };
        let origin = OriginKept {
            content_hash: content_hash.clone(),
            hub: hub.hub,
            ref_string: followed.ref_string.clone(),
            pin: followed.pin.clone(),
            revision: fetched.revision,
            holder: None,
        };
        let (origin_key, mut seen) = keep_origin(view, cx, ref_row.place, origin.clone())?;
        let origin_written = !seen.is_empty();
        // A holder write must respect the same origin version as a plain refresh.
        batch.expects.append(&mut seen.expects);
        let mut followed = followed;
        if bind_member || followed.latest_seen.as_deref() != Some(content_hash.as_str()) {
            followed.latest_seen = followed.followed().after_seen(&content_hash)
                .map_err(invalid)?.latest_seen;
            seen = seen.put(draft(ref_key, kinds::REF, ref_row.place, &followed)?);
        }
        Ok(Fetching::Kept {
            kept: PackageDone { content_hash, package_changed, origin_written },
            batch,
            seen,
            followed,
            place: ref_row.place,
            fresh: FreshPackage { files, staged, origin: (origin_key, origin) },
        })
    }

    /// `hubs.drop`: the package's row of this source goes, and the bytes with their last row. Of the origins only
    /// this source's go, and only where nothing was taken from it (no holder link). The signals of the hash go
    /// when nothing of it is left in reach: no origin and no other package. Whether a holder still lives is its
    /// taker's to know: an origin with a holder is deleted with its last holder only once the core does it (G85).
    pub(super) fn drop_package(&self, cx: &ActContext, view: &dyn View, args: PackageOfRef) -> Result<Answer, Refusal> {
        let (key, _, _) = package_shown(view, cx, &args)?;
        let mut batch = Batch::new().delete(key.clone());
        let of_this_source = origin_prefix(&args.content_hash, &args.hub, &args.ref_string);
        let mut origins_left = 0usize;
        for (origin_key, row) in own_rows(view, cx, &kinds::ORIGIN, &under_hash(&args.content_hash)) {
            if origin_key.key.starts_with(&of_this_source) && stored::<OriginKept>(&row)?.holder.is_none() {
                batch = batch.delete(origin_key);
            } else {
                origins_left += 1;
            }
        }
        let other_packages = own_rows(view, cx, &kinds::PACKAGE, &[]).iter().filter(|(other, _)| *other != key && other.key.ends_with(args.content_hash.as_bytes())).count();
        if origins_left == 0 && other_packages == 0 {
            for (signal_key, _) in own_rows(view, cx, &kinds::SIGNAL, &under_hash(&args.content_hash)) {
                batch = batch.delete(signal_key);
            }
        }
        done(&PackageDone { content_hash: args.content_hash, package_changed: true, origin_written: false }, batch)
    }

    /// `hubs.origin`: where a hash came from, one row per hub and ref.
    pub(super) fn origins(&self, cx: &ActContext, view: &dyn View, args: PackageArgs) -> Result<Answer, Refusal> {
        check_content_hash_hex(&args.content_hash).map_err(invalid)?;
        let origins: Vec<OriginRow> = own_rows(view, cx, &kinds::ORIGIN, &under_hash(&args.content_hash)).iter().filter_map(|(_, row)| stored::<OriginKept>(row).ok()).map(OriginKept::origin).collect();
        Ok(Answer { output: encode(&origins), ..Answer::default() })
    }
}
