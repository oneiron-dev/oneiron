//! What the pack says of a checkpoint's file, the same at every step: for a base it keeps, for the files a recipe
//! writes, and for the files that came back from a run, here or outside. A file is what it was declared to be (its
//! kind) under a name; its pin adds its length and hash; and once the pack keeps it, its row adds the parts its bytes
//! were staged in ([`KeptFile`]).

use crate::forms::{FileKind, FilePin};
use crate::pure::{self, CHECKPOINT_FILES_MAX, FILE_NAME_BYTES_MAX};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How the name of a file of weights ends, by the format they are stored in: safetensors, or GGUF. The pack reads no
/// byte of either: the format is its maker's word, and the pin says which bytes they are.
pub const WEIGHTS: [&str; 2] = [".safetensors", ".gguf"];

/// A file the pack keeps, of a base or of a run's result: the kind it was declared with, its pin, and the hash of each
/// part its bytes were staged in, in order. It is the body of the file's row, and that row uses the bytes of every part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptFile(pub FileKind, pub FilePin, pub Vec<BlobHash>);

impl KeptFile {
    /// Writes the file's row at `key`.
    pub fn put(&self, batch: Batch, key: RowKey, kind: Name, place: Place) -> Batch {
        let draft = Draft::in_form(key.clone(), kind, place, self).expect("a kept file encodes");
        let parts = self.2.iter();
        parts.fold(batch.put(draft), |batch, part| {
            batch.use_blob(key.clone(), *part)
        })
    }
}

/// The name says which format of weights the file holds.
pub fn is_weights(name: &str) -> bool {
    WEIGHTS.iter().any(|end| name.ends_with(end))
}

/// A load file admitted by the kind it is declared with (old `custody.rs` `file_name`): a plain relative name; a file
/// of weights names its format.
pub fn kind_admits(kind: FileKind, name: &str) -> Result<(), String> {
    let plain = pure::file_name_plain(name) && pure::pin_shaped(name, FILE_NAME_BYTES_MAX);
    if !plain || (kind == FileKind::Weights && !is_weights(name)) {
        return Err(format!(
            "a checkpoint file is named by a plain relative path of at most {FILE_NAME_BYTES_MAX} letters, digits and `._-/`; a weight shard is safetensors or GGUF"
        ));
    }
    Ok(())
}

/// The files of a checkpoint by the kinds they are declared with: at most `most`, each admitted by its kind and named
/// once, at least one of them weights. A file is weights because it was declared so, whatever its name ends in.
pub fn files_well_formed<'a>(
    files: impl IntoIterator<Item = (FileKind, &'a str)>,
    most: usize,
) -> Result<(), String> {
    let (mut names, mut weights, mut twice) = (BTreeSet::new(), false, false);
    for (kind, name) in files {
        kind_admits(kind, name)?;
        weights |= kind == FileKind::Weights;
        twice |= !names.insert(name);
    }
    if !weights || twice || names.len() > most {
        return Err(format!(
            "a checkpoint is between 1 and {most} files, each named once, at least one declared as weights"
        ));
    }
    Ok(())
}

/// The files a recipe writes (a run's outputs): a checkpoint of no more files than one pins, for more would not
/// come home. How many outputs an order names is gpu-jobs' to bound, where its `gpu.workload.outputs_max` is set.
pub fn writes_well_formed(writes: &[(FileKind, String)]) -> Result<(), String> {
    let named = writes.iter().map(|(kind, name)| (*kind, name.as_str()));
    files_well_formed(named, CHECKPOINT_FILES_MAX)
}

/// The files that came back, each with the kind its recipe declared it with (old `CheckpointFileKind`). `None` unless
/// they are exactly the declared files, each once.
pub fn as_declared(
    writes: &[(FileKind, String)],
    back: Vec<FilePin>,
) -> Option<Vec<(FileKind, FilePin)>> {
    if back.len() != writes.len() || writes_well_formed(writes).is_err() {
        return None;
    }
    let mut back: BTreeMap<String, FilePin> = back
        .into_iter()
        .map(|file| (file.name.clone(), file))
        .collect();
    let declared = |(kind, name): &(FileKind, String)| Some((*kind, back.remove(name)?));
    writes.iter().map(declared).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(name: &str) -> FilePin {
        FilePin {
            name: name.into(),
            bytes: name.len() as u64,
            hash: BlobHash::of(name.as_bytes()),
        }
    }

    #[test]
    fn a_file_is_weights_by_its_declared_kind_in_either_format() {
        for name in ["model.safetensors", "model.gguf"] {
            assert_eq!(files_well_formed([(FileKind::Weights, name)], 1), Ok(()));
            let as_config = files_well_formed([(FileKind::Config, name)], 1);
            assert!(as_config.is_err(), "{name} is not declared as weights");
        }
        assert!(files_well_formed([(FileKind::Weights, "model.bin")], 1).is_err());
    }

    #[test]
    fn what_came_back_is_the_declared_files_each_once_or_nothing() {
        let writes = [
            (FileKind::Weights, "model.gguf".to_string()),
            (FileKind::Tokenizer, "tokenizer.json".to_string()),
        ];
        let [model, tokenizer, other] = ["model.gguf", "tokenizer.json", "notes.txt"].map(pin);
        let back = |files: &[&FilePin]| {
            let files = files.iter().map(|file| (*file).clone()).collect();
            as_declared(&writes, files)
        };
        let whole = vec![
            (FileKind::Weights, model.clone()),
            (FileKind::Tokenizer, tokenizer.clone()),
        ];
        assert_eq!(back(&[&tokenizer, &model]), Some(whole));
        let others: [&[&FilePin]; 4] = [
            &[&model],
            &[&model, &other],
            &[&model, &model],
            &[&model, &tokenizer, &other],
        ];
        for files in others {
            assert_eq!(back(files), None, "{files:?}");
        }
    }
}
