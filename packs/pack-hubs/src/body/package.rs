//! A fetched package: `hubs.fetch`, `hubs.drop`, `hubs.origin`. Old rules: a package is kept only whole and by
//! its content hash (`package_tree`), under the bounds of a package (`skill_archive`); bytes that are not the
//! bytes a ref is pinned to are dropped before anything reads them; the same content through two hubs is one
//! package with two origin rows.

use super::hub_rows::hub_shown;
use super::{HubsBody, bound, done, draft, encode, exactly, invalid, no_such_package, origin_key, own_row, own_rows, package_key, ref_key, signal_key, stored, under_hash};
use crate::declaration::defaults;
use crate::forms::{FetchRequest, FetchedPackage, HubKind, HubPin, OriginRow, PackageArgs, PackageDone, PackageFile, PackageRow, RefArgs, RefRow};
use crate::package_tree::tree_hash;
use crate::ref_policy::check_content_hash_hex;
use crate::skill_archive::{PackageBounds, encoded_file_bytes};
use crate::{keys, kinds, ports, receipt_words, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, ByteRange, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, PortAnswer, PortCall};

/// The bounds of a package in force for this act.
pub(super) fn bounds(cx: &ActContext) -> PackageBounds {
    PackageBounds {
        max_bytes: bound(cx, &keys::PACKAGE_MAX_BYTES, defaults::PACKAGE_MAX_BYTES),
        file_max_bytes: bound(cx, &keys::PACKAGE_FILE_MAX_BYTES, defaults::PACKAGE_FILE_MAX_BYTES),
        expanded_max_bytes: bound(cx, &keys::PACKAGE_EXPANDED_MAX_BYTES, defaults::PACKAGE_EXPANDED_MAX_BYTES),
        max_files: bound(cx, &keys::PACKAGE_MAX_FILES, defaults::PACKAGE_MAX_FILES),
    }
}

fn package_invalid(why: impl Into<String>) -> Refusal {
    Refusal::new(words::PACKAGE_INVALID, why.into())
}

/// The files a transport answered, as a package: under the bounds in force, every path by the tree's rule, in
/// path order, with the content hash. What a transport says is data; nothing of it is kept before this passes.
pub(super) fn checked_package(mut files: Vec<PackageFile>, bounds: &PackageBounds) -> Result<(Vec<PackageFile>, String), Refusal> {
    if files.len() > bounds.max_files {
        return Err(package_invalid(format!("the package holds {} files, more than {} allows ({})", files.len(), keys::PACKAGE_MAX_FILES, bounds.max_files)));
    }
    let mut encoded = 0usize;
    for file in &files {
        if file.content.len() > bounds.file_max_bytes {
            return Err(package_invalid(format!("a file of the package is larger than {} allows ({} bytes)", keys::PACKAGE_FILE_MAX_BYTES, bounds.file_max_bytes)));
        }
        encoded = encoded.saturating_add(encoded_file_bytes(file.path.len(), file.content.len()));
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
fn check_pin(pin: &HubPin, content_hash: &str, revision: &str) -> Result<(), Refusal> {
    let mismatch = |what: &str| Refusal::new(words::PIN_MISMATCH, format!("the fetched {what} is not the one the ref is pinned to: the bytes were dropped and nothing was kept"));
    match pin {
        HubPin::ContentHash(pinned) if pinned != content_hash => Err(mismatch("content hash")),
        HubPin::Commit(pinned) if pinned != revision => Err(mismatch("commit")),
        _ => Ok(()),
    }
}

/// A package row the call may see, with its key.
pub(super) fn package_shown(view: &dyn View, cx: &ActContext, content_hash: &str) -> Result<(RowKey, Row, PackageRow), Refusal> {
    check_content_hash_hex(content_hash).map_err(invalid)?;
    let key = package_key(content_hash);
    let row = own_row(view, &cx.place, &key).ok_or_else(|| no_such_package(content_hash))?;
    let package = stored(&row)?;
    Ok((key, row, package))
}

/// The files of a package, read from the large bytes its row uses.
pub(super) fn files_of(view: &dyn View, core: &dyn CoreCalls, key: &RowKey, package: &PackageRow) -> Result<Vec<PackageFile>, Refusal> {
    let bytes = core.read_blob(view, key, &package.blob, ByteRange { from: 0, len: package.bytes_len })?;
    exactly(&bytes).ok_or_else(|| package_invalid("the package's kept bytes do not read as its files"))
}

impl HubsBody {
    /// `hubs.fetch`: one followed ref, through the hub's transport. It keeps one package by its hash (none when
    /// the hash is held already), one origin row for this hub and ref, and what the ref's row saw.
    pub(super) fn fetch(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: RefArgs) -> Result<Answer, Refusal> {
        let (_, hub) = hub_shown(view, cx, &args.hub)?;
        let ref_key = ref_key(&args.hub, &args.ref_string);
        let ref_row = own_row(view, &cx.place, &ref_key).ok_or_else(|| Refusal::new(words::NO_SUCH_REF, format!("the hub {} follows no ref of that name: hubs.ref.set first", hub.hub.short())))?;
        let followed: RefRow = stored(&ref_row)?;
        let bounds = bounds(cx);
        let request = FetchRequest { hub: hub.clone(), ref_string: followed.ref_string.clone(), pin: followed.pin.clone() };
        let Some(filler) = hub.filler.clone() else {
            // This pack's own transports. The index over HTTP sends its requests to the host of the hub's row, and
            // no row of a pack's declared requests can name a host an Owner adds later (the core's need G19); git
            // and a local folder wait for a read with no process and a bounded reader of a folder (the brief's NEW).
            let need = match hub.kind {
                HubKind::HttpIndex => "a request whose host comes from the hub's row (G19)",
                HubKind::Git | HubKind::LocalDir => "a git read with no process, or a bounded reader of a local folder",
            };
            return Err(Refusal::new(words::TRANSPORT_NOT_BUILT, format!("this hub's own transport waits for the core: {need}; a hub whose row names a pack that fills {} is fetched today", ports::TRANSPORT)));
        };
        let fetched: FetchedPackage = match core.call_port(&PortCall::new(ports::TRANSPORT, ports::TRANSPORT_FETCH).filled_by(filler), &encode(&request), None) {
            PortAnswer::Answered(bytes) if bytes.len() > bounds.expanded_max_bytes => return Err(package_invalid(format!("the transport's answer is larger than {} allows ({} bytes)", keys::PACKAGE_EXPANDED_MAX_BYTES, bounds.expanded_max_bytes))),
            PortAnswer::Answered(bytes) => exactly(&bytes).ok_or_else(|| Refusal::new(words::HUB_ANSWER_UNREADABLE, "the transport's answer does not read as a fetched package"))?,
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            PortAnswer::Refused(refusal) => return Err(refusal),
            PortAnswer::DoneNotAtHand(_) | PortAnswer::Journalled(_) => return Err(Refusal::new(words::HUB_ANSWER_UNREADABLE, "the transport's answer is not at hand: fetch again")),
        };
        crate::ref_policy::check_hub_text(&fetched.revision, "latest seen revision must be non-empty").map_err(|why| Refusal::new(words::HUB_ANSWER_UNREADABLE, why))?;
        let (files, content_hash) = checked_package(fetched.files, &bounds)?;
        check_pin(&followed.pin, &content_hash, &fetched.revision)?;

        let mut batch = Batch::new();
        let package_key = package_key(&content_hash);
        let package_changed = own_row(view, &cx.place, &package_key).is_none();
        if package_changed {
            let bytes = encode(&files);
            let blob = core.stage_blob(&bytes)?;
            let row = PackageRow { kind: followed.kind.clone(), taker: followed.taker.clone(), blob, bytes_len: bytes.len() as u64, files: u32::try_from(files.len()).unwrap_or(u32::MAX), hub: hub.hub, ref_string: followed.ref_string.clone() };
            batch = batch.put(draft(package_key.clone(), kinds::PACKAGE, cx.place, &row)?).use_blob(package_key, blob);
        }
        let origin_key = origin_key(&content_hash, &hub.hub, &followed.ref_string);
        let origin_written = own_row(view, &cx.place, &origin_key).is_none();
        if origin_written {
            let origin = OriginRow { content_hash: content_hash.clone(), hub: hub.hub, ref_string: followed.ref_string.clone(), pin: followed.pin.clone(), revision: fetched.revision };
            batch = batch.put(draft(origin_key, kinds::ORIGIN, cx.place, &origin)?);
        }
        if followed.latest_seen.as_deref() != Some(content_hash.as_str()) {
            let seen = followed.followed().after_seen(&content_hash).map_err(invalid)?;
            batch = batch.put(draft(ref_key, kinds::REF, ref_row.place, &RefRow { latest_seen: seen.latest_seen, ..followed })?);
        }
        Ok(done(&PackageDone { content_hash, package_changed, origin_written }, batch)?.ending_in(receipt_words::FETCHED))
    }

    /// `hubs.drop`: the package's row goes, and its bytes with it. An origin row stays only where its ref says
    /// the hash was taken; the signals stay while an origin does.
    pub(super) fn drop_package(&self, cx: &ActContext, view: &dyn View, args: PackageArgs) -> Result<Answer, Refusal> {
        let (key, _, _) = package_shown(view, cx, &args.content_hash)?;
        let mut batch = Batch::new().delete(key);
        let mut origin_stays = false;
        for (origin_key, row) in own_rows(view, &cx.place, &kinds::ORIGIN, &under_hash(&args.content_hash)) {
            let origin: OriginRow = stored(&row)?;
            let taken = own_row(view, &cx.place, &ref_key(&origin.hub, &origin.ref_string)).and_then(|row| stored::<RefRow>(&row).ok()).is_some_and(|followed| followed.latest_taken.as_deref() == Some(args.content_hash.as_str()));
            if taken {
                origin_stays = true;
            } else {
                batch = batch.delete(origin_key);
            }
        }
        if !origin_stays {
            for (signal_key, _) in own_rows(view, &cx.place, &kinds::SIGNAL, &under_hash(&args.content_hash)) {
                batch = batch.delete(signal_key);
            }
        }
        done(&PackageDone { content_hash: args.content_hash, package_changed: true, origin_written: false }, batch)
    }

    /// `hubs.origin`: where a hash came from, one row per hub and ref.
    pub(super) fn origins(&self, cx: &ActContext, view: &dyn View, args: PackageArgs) -> Result<Answer, Refusal> {
        check_content_hash_hex(&args.content_hash).map_err(invalid)?;
        let origins: Vec<OriginRow> = own_rows(view, &cx.place, &kinds::ORIGIN, &under_hash(&args.content_hash)).iter().filter_map(|(_, row)| stored(row).ok()).collect();
        Ok(Answer { output: encode(&origins), ..Answer::default() })
    }
}

/// The key of the signal row a scanner's word for a hash is kept at (for the modules beside this one).
pub(super) fn signal_row_key(content_hash: &str, provider: &str) -> RowKey {
    signal_key(content_hash, provider)
}
