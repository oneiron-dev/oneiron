//! The base's custody (the brief's section 3, "Custody of what comes back"; ported from old
//! `crates/oneiron/src/training_pack/custody.rs` lines 246 to 263 and `custody/stream.rs` lines 49 to 123): a
//! starting checkpoint arrives file by file, one act each, and is never held whole; each file is checked by its
//! length and hash before its bytes are kept; the manifest is kept once every file it names is; and before a
//! dispatch every file the run's base pin names is resolved from that manifest (old `connector.rs` line 269).

use super::{TrainBody, done, refuse};
use crate::forms::{BaseFileIn, BaseManifest, CheckpointPin, FilePin};
use crate::{kinds, pure, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, ByteRange, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeSet;

const PURPOSE_BASE: Purpose = Purpose::new("train.base");

pub(super) fn manifest_key(model: &str) -> RowKey {
    RowKey::by_id(kinds::TABLE_BASE, Id::of(PURPOSE_BASE, &[model.as_bytes()]))
}

fn file_key(model: &str, name: &str) -> RowKey {
    RowKey::by_id(kinds::TABLE_BASE, Id::of(PURPOSE_BASE, &[model.as_bytes(), name.as_bytes()]))
}

/// The kept file's bytes stand under its pin.
fn file_stands(view: &dyn View, core: &dyn CoreCalls, model: &str, file: &FilePin) -> bool {
    core.read_blob(view, &file_key(model, &file.name), &file.hash, ByteRange { from: 0, len: file.bytes.min(1) }).is_ok()
}

impl TrainBody {
    /// `train.base.keep_file`: one file, admitted by its kind, its bytes checked (old `stream.rs`: a file that ends
    /// early, runs past its length or holds other bytes keeps nothing), then staged under its own row. The old
    /// custody read each file through a bounded reader and never held it whole; the core stages large bytes whole
    /// (GPU-N2), so a file pinned or sent above the take's ceiling `FILE_BYTES_MAX` is refused before it is hashed.
    pub(crate) fn keep_base_file(&self, cx: &ActContext, core: &dyn CoreCalls, args: BaseFileIn) -> Result<Answer, Refusal> {
        use super::take::FILE_BYTES_MAX;
        if args.file.bytes.max(args.bytes.len() as u64) > FILE_BYTES_MAX {
            return refuse(words::TOO_LARGE, format!("{} is kept in one act: a file holds at most FILE_BYTES_MAX = {FILE_BYTES_MAX} bytes", args.file.name));
        }
        pure::source_immutable(&args.model).and_then(|()| pure::kind_admits(args.kind, &args.file.name)).or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        if !pure::file_matches(&args.file, &args.bytes) {
            return refuse(words::CUSTODY_FAILED, "the file's bytes end early, run past its length or differ from its pin: nothing is kept");
        }
        let hash = core.stage_blob(&args.bytes)?;
        let key = file_key(&args.model, &args.file.name);
        let draft = Draft::in_form(key.clone(), kinds::BASE_FILE, cx.place, &(args.kind, &args.file)).expect("a kept file encodes");
        done(&args.file, Batch::new().put(draft).use_blob(key, hash))
    }

    /// `train.base.keep`: the manifest, once every file it names is kept with that kind, length and hash.
    pub(crate) fn keep_base(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: BaseManifest) -> Result<Answer, Refusal> {
        let pin = CheckpointPin { model: args.model.clone(), files: args.files.iter().map(|(_, file)| file.clone()).collect() };
        pure::source_immutable(&pin.model).and_then(|()| pure::checkpoint_well_formed(&pin)).or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        for (kind, file) in &args.files {
            let kept = view.get(&file_key(&args.model, &file.name)).and_then(|row| row.read_in_form::<(crate::forms::FileKind, FilePin)>().ok());
            if kept.as_ref() != Some(&(*kind, file.clone())) || !file_stands(view, core, &args.model, file) {
                return refuse(words::BASE_NOT_KEPT, "a file the manifest names is not kept with that kind, length and hash: keep it first");
            }
        }
        let draft = Draft::in_form(manifest_key(&args.model), kinds::BASE, cx.place, &args).expect("a manifest encodes");
        done(&pin, Batch::new().put(draft))
    }

    /// Before a dispatch: the base pin names exactly the files of a kept manifest, each kept and standing.
    pub(crate) fn base_kept(view: &dyn View, core: &dyn CoreCalls, base: &CheckpointPin) -> Result<(), Refusal> {
        let manifest = view.get(&manifest_key(&base.model)).and_then(|row| row.read_in_form::<BaseManifest>().ok());
        let kept: Option<BTreeSet<&FilePin>> = manifest.as_ref().map(|m| m.files.iter().map(|(_, file)| file).collect());
        if kept != Some(base.files.iter().collect()) || !base.files.iter().all(|file| file_stands(view, core, &base.model, file)) {
            return refuse(words::BASE_NOT_KEPT, "the base pin is not a kept base, file for file: keep its files and its manifest first");
        }
        Ok(())
    }
}
