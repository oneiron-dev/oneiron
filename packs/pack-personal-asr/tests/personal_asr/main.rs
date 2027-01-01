mod gate;
mod runtime;
#[path = "../../../test_trainer_scope.rs"]
mod scope;
#[path = "../../../test_model.rs"]
pub mod test_model;
#[path = "../../../test_slot.rs"]
pub mod test_slot;
mod tuning;

use core_pack_api::base::{fingerprint::Id, register::Name};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::store::{Row, RowKey};
use core_secret::KeyHandle;
use core_vault::log::log_place as place;
use pack_personal_asr::{body, declaration, forms::ClipKeepArgs, keys};
use proofs_host::{Build, Vault};

fn base() -> Build {
    Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(declaration(), body())
        .with_pack(runtime::declaration(), runtime::body())
}

fn installed(build: Build) -> Vault {
    let declarations = build.compiled.clone();
    let mut vault = Vault::open(build);
    for d in declarations {
        vault.install(&d);
    }
    vault.put_setting(
        keys::RUNTIME_FILLED_BY,
        Value::Text(runtime::PACK.as_str().into()),
    );
    vault
}

fn set_own(v: &mut Vault, key: Name, value: Value) {
    let owner = v.owner_person().id();
    v.put_setting_at(key, SettingPlace::Person(owner), value);
}

fn member_setting(v: &mut Vault, signer: KeyHandle, person: Id, key: Name, value: Value) {
    const SET: Name = Name::new("setting.set");
    v.never_ask_for_reversible_work();
    v.give(Holder::person(person), None, &[SET], core_grant::Reach::Vault);
    let answer = v.set_signed_at(Some(signer), key, SettingPlace::Person(person), value);
    v.done_or_confirmed(answer, &SET);
}

fn wave(rate: u32, claimed: u32, data: &[u8]) -> ClipKeepArgs {
    let rate = rate.to_le_bytes();
    let audio = [
        &b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0"[..],
        &rate,
        &rate,
        b"\x01\0\x08\0data",
        &claimed.to_le_bytes(),
        data,
    ]
    .concat();
    ClipKeepArgs {
        audio,
        media_type: "audio/wav".into(),
        microphone: "desk".into(),
    }
}

fn clip(marker: &str) -> ClipKeepArgs {
    let mut data = format!("made-up-audio-{marker}").into_bytes();
    data.resize(32_000, 0);
    wave(8_000, 32_000, &data)
}

fn rows_in(v: &mut Vault, table: &Name) -> Vec<(RowKey, Row)> {
    v.rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| &key.table == table)
        .collect()
}
