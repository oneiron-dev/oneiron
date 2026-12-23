//! The base's custody (the brief's section 3, "Custody of what comes back"; ported from old
//! `crates/oneiron/src/training_pack/custody.rs` lines 246 to 263 and `custody/stream.rs` lines 49 to 123): a
//! starting checkpoint arrives file by file, one act each, and is never held whole; each file is checked by its
//! length and hash before its bytes are kept; the manifest is kept once every file it names is; and before a
//! dispatch every file the run's base pin names is resolved from that manifest (old `connector.rs` line 269).

use super::{TrainBody, done, refuse, stage_in_parts};
use crate::formats::{self, KeptFile};
use crate::forms::{BaseFileIn, BaseManifest, CheckpointPin, FileKind, FilePin};
use crate::{kinds, pure, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeSet;

const PURPOSE_BASE: Purpose = Purpose::new("train.base");

pub(super) fn manifest_key(model: &str) -> RowKey {
    RowKey::by_id(kinds::TABLE_BASE, Id::of(PURPOSE_BASE, &[model.as_bytes()]))
}

fn file_key(model: &str, name: &str) -> RowKey {
    RowKey::by_id(
        kinds::TABLE_BASE,
        Id::of(PURPOSE_BASE, &[model.as_bytes(), name.as_bytes()]),
    )
}

/// The kept file's row. A row kept before files were staged in parts holds (kind, pin): its bytes are one part,
/// under the pin's hash.
fn kept_file(view: &dyn View, model: &str, name: &str) -> Option<KeptFile> {
    let row = view.get(&file_key(model, name))?;
    row.read_in_form().ok().or_else(|| {
        let (kind, pin): (FileKind, FilePin) = row.read_in_form().ok()?;
        let whole = pin.hash;
        Some(KeptFile(kind, pin, vec![whole]))
    })
}

/// The row of a file kept under this pin, and the parts of its bytes, in order.
pub(super) fn parts_of(
    view: &dyn View,
    model: &str,
    file: &FilePin,
) -> Option<(RowKey, Vec<BlobHash>)> {
    let KeptFile(_, pin, parts) = kept_file(view, model, &file.name)?;
    (&pin == file).then(|| (file_key(model, &file.name), parts))
}

/// The kept file stands under this pin, and every part of its bytes stands under its row.
fn file_stands(view: &dyn View, core: &dyn CoreCalls, model: &str, file: &FilePin) -> bool {
    let key = file_key(model, &file.name);
    kept_file(view, model, &file.name).is_some_and(|KeptFile(_, pin, parts)| {
        &pin == file
            && !parts.is_empty()
            && parts.iter().all(|hash| {
                core.read_blob(
                    view,
                    &key,
                    hash,
                    ByteRange {
                        from: 0,
                        len: file.bytes.min(1),
                    },
                )
                .is_ok()
            })
    })
}

impl TrainBody {
    /// `train.base.keep_file`: one file, admitted by its kind, its bytes checked (old `stream.rs`: a file that ends
    /// early, runs past its length or holds other bytes keeps nothing), then staged in parts of at most
    /// `PART_BYTES`, one staging call each, all used by the file's own row (the owner's ruling S71: the pack sets no
    /// ceiling of its own on a file's size; a disk that cannot take a part is the core's `store.staging_not_written`).
    pub(crate) fn keep_base_file(
        &self,
        cx: &ActContext,
        core: &dyn CoreCalls,
        args: BaseFileIn,
    ) -> Result<Answer, Refusal> {
        pure::source_immutable(&args.model)
            .and_then(|()| formats::kind_admits(args.kind, &args.file.name))
            .or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        if !pure::file_matches(&args.file, &args.bytes) {
            return refuse(
                words::CUSTODY_FAILED,
                "the file's bytes end early, run past its length or differ from its pin: nothing is kept",
            );
        }
        let key = file_key(&args.model, &args.file.name);
        let parts = stage_in_parts(core, &args.bytes)?;
        let file = KeptFile(args.kind, args.file, parts);
        let batch = file.put(Batch::new(), key, kinds::BASE_FILE, cx.place);
        done(&file.1, batch)
    }

    /// `train.base.keep`: the manifest, once every file it names is kept with that kind, length and hash.
    pub(crate) fn keep_base(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: BaseManifest,
    ) -> Result<Answer, Refusal> {
        let pin = CheckpointPin {
            model: args.model.clone(),
            files: args.files.iter().map(|(_, file)| file.clone()).collect(),
        };
        let files = args
            .files
            .iter()
            .map(|(kind, file)| (*kind, file.name.as_str()));
        pure::source_immutable(&pin.model)
            .and_then(|()| formats::files_well_formed(files, pure::CHECKPOINT_FILES_MAX))
            .or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        for (kind, file) in &args.files {
            let kept = kept_file(view, &args.model, &file.name);
            let kept = kept.map(|KeptFile(kind, pin, _)| (kind, pin));
            if kept.as_ref() != Some(&(*kind, file.clone()))
                || !file_stands(view, core, &args.model, file)
            {
                return refuse(
                    words::BASE_NOT_KEPT,
                    "a file the manifest names is not kept with that kind, length and hash: keep it first",
                );
            }
        }
        let draft = Draft::in_form(manifest_key(&args.model), kinds::BASE, cx.place, &args)
            .expect("a manifest encodes");
        done(&pin, Batch::new().put(draft))
    }

    /// Before a dispatch: the base pin names exactly the files of a kept manifest, each kept and standing.
    pub(crate) fn base_kept(
        view: &dyn View,
        core: &dyn CoreCalls,
        base: &CheckpointPin,
    ) -> Result<(), Refusal> {
        let manifest = view
            .get(&manifest_key(&base.model))
            .and_then(|row| row.read_in_form::<BaseManifest>().ok());
        let kept: Option<BTreeSet<&FilePin>> = manifest
            .as_ref()
            .map(|m| m.files.iter().map(|(_, file)| file).collect());
        if kept != Some(base.files.iter().collect())
            || !base
                .files
                .iter()
                .all(|file| file_stands(view, core, &base.model, file))
        {
            return refuse(
                words::BASE_NOT_KEPT,
                "the base pin is not a kept base, file for file: keep its files and its manifest first",
            );
        }
        Ok(())
    }
}
