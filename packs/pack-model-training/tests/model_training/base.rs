use crate::harness::{Vault, home};
use core_pack_api::rows::store::BlobHash;
use pack_model_training::forms::{BaseFileIn, BaseManifest, CheckpointPin, FileKind, FilePin};
use pack_model_training::verbs;

pub fn pin_of(name: &str, bytes: &[u8]) -> FilePin {
    FilePin { name: name.into(), bytes: bytes.len() as u64, hash: BlobHash::of(bytes) }
}

pub fn kept_base(vault: &mut Vault) -> CheckpointPin {
    keep(vault, true)
}

pub fn weights(vault: &mut Vault) -> CheckpointPin {
    keep(vault, false)
}

fn keep(vault: &mut Vault, config: bool) -> CheckpointPin {
    let model = "base/small@1".to_owned();
    let mut files = Vec::new();
    let mut put = |kind, name: &str, bytes: &[u8]| {
        let file = pin_of(name, bytes);
        let upload = BaseFileIn { model: model.clone(), kind, file: file.clone(), bytes: bytes.to_vec() };
        assert_eq!(vault.owner::<_, FilePin>(verbs::BASE_KEEP_FILE, &upload, home()), file);
        files.push((kind, file));
    };
    put(FileKind::Weights, "model.safetensors", b"a base model");
    if config {
        put(FileKind::Config, "config.json", br#"{"layers":2}"#);
    }
    vault.owner(verbs::BASE_KEEP, &BaseManifest { model, files }, home())
}
