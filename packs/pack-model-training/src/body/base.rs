//! A checkpoint manifest is admitted only after every file is kept under
//! the declared kind and pin. Dispatch rechecks the manifest and each blob.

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

/// Legacy base files stored just the kind and pin, with one blob under the file hash.
fn pinned(view: &dyn View, model: &str, file: &FilePin) -> Option<(RowKey, KeptFile)> {
    let key = file_key(model, &file.name);
    let row = view.get(&key)?;
    let kept = row.read_in_form().ok().or_else(|| {
        let (kind, pin): (FileKind, FilePin) = row.read_in_form().ok()?;
        let whole = pin.hash;
        Some(KeptFile(kind, pin, vec![whole]))
    })?;
    (&kept.1 == file).then_some((key, kept))
}

pub(super) fn parts_of(
    view: &dyn View,
    model: &str,
    file: &FilePin,
) -> Option<(RowKey, Vec<BlobHash>)> {
    let (key, kept) = pinned(view, model, file)?;
    Some((key, kept.2))
}

fn file_stands(
    view: &dyn View,
    core: &dyn CoreCalls,
    model: &str,
    file: &FilePin,
    expected: Option<FileKind>,
) -> bool {
    let Some((key, KeptFile(kind, _, parts))) = pinned(view, model, file) else {
        return false;
    };
    let probe = ByteRange {
        from: 0,
        len: file.bytes.min(1),
    };
    expected.is_none_or(|declared| declared == kind)
        && !parts.is_empty()
        && parts
            .iter()
            .all(|part| core.read_blob(view, &key, part, probe).is_ok())
}

impl TrainBody {
    /// Stage one verified file per act. The store bounds each staging
    /// call, not the total size of a file.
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
            if !file_stands(view, core, &args.model, file, Some(*kind)) {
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
                .all(|file| file_stands(view, core, &base.model, file, None))
        {
            return refuse(
                words::BASE_NOT_KEPT,
                "the base pin is not a kept base, file for file: keep its files and its manifest first",
            );
        }
        Ok(())
    }
}
