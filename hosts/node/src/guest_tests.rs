//! File-backed test packs using the real Gate.

use core_base::register::Name;
use core_gate::types::CallAnswer;
use core_pack_api::{ActInput, BodyForm, ContentHash, Declaration, Version};
use core_vault::log::log_place;
use proofs_host::{Build, Vault, large_files::filing};

pub(crate) fn open(build: Build) -> Vault {
    let (files, body) = filing();
    let mut vault = Vault::open(build.with_pack(files.clone(), body));
    vault.install(&files);
    vault
}

pub(crate) fn call(vault: &mut Vault, verb: Name, args: impl Into<Vec<u8>>) -> CallAnswer {
    let frame = ActInput {
        args: args.into(),
        ..Default::default()
    };
    vault.owner_frame(verb, frame, log_place())
}

pub(crate) fn sandbox(
    name: &'static str,
    pin: &str,
    grants: impl IntoIterator<Item = Name>,
) -> Declaration {
    let mut pack = Declaration::new(Name::new(name), Version::new(1, 0, 0));
    pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(pin.as_bytes()),
    };
    pack.grant_asked.powers.extend(grants);
    pack
}
