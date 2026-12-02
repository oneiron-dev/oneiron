//! The asr pack in a real, rooted vault through the base host and the real Gate, with the real hub
//! (`pack-model-routing`) installed beside it: install, call, tick. One binary. Each sentence of the gate that holds
//! on the core as it is has a test named as the sentence; the others are NOT PASSED in NOTES.md with their need.

mod gate;
mod other_offer;
mod runtime;
mod scope;
mod slot;
mod tuning;

use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_personal_asr::forms::{ClipKeepArgs, ClipKept};
use pack_personal_asr::{body, declaration, keys};
use core_gate::types::CallAnswer;
use core_secret::KeyHandle;
use proofs_host::{Build, Vault, decode, done};

/// The core's verb that sets a Setting.
pub const SET: Name = Name::new("setting.set");

/// Where every act of these tests is called: the vault's own place, where the jobs fire too.
pub fn place() -> Place {
    core_vault::log::log_place()
}

/// A rooted vault with the hub, this pack and the runtime's stand-in, each installed with the core's verb and one
/// tick; the Owner names the stand-in as the runtime (`asr.runtime.filled_by`, a risky key: his own act).
pub fn installed() -> Vault {
    let build = Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(declaration(), body())
        .with_pack(runtime::declaration(), runtime::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_model_routing::declaration());
    vault.install(&declaration());
    vault.install(&runtime::declaration());
    done(vault.set(None, keys::RUNTIME_FILLED_BY, Value::Text(runtime::PACK.as_str().to_string())), &SET);
    vault
}

/// One person's own value of one of this pack's keys, set by that person (`None`: the Owner) at their own place
/// with the core's verb.
pub fn set_own(vault: &mut Vault, who: Option<(&KeyHandle, core_pack_api::base::fingerprint::Id)>, key: Name, value: Value) {
    let person = match who {
        Some((_, person)) => person,
        None => vault.owner_person().id(),
    };
    let slot = SlotValue { key, place: SettingPlace::Person(person), value };
    let answer = match who {
        Some((handle, _)) => {
            // The Owner gives the member the core's power to set Settings, and writes his row "reversible work never
            // asks", each with the core's own verb (a member's signed set is held for an ask without it: proofs-host
            // ph-19); the member's device signs the set.
            vault.never_ask_for_reversible_work();
            vault.give(core_pack_api::decls::grant::Holder::person(person), None, &[SET], core_grant::Reach::Vault);
            vault.call_signed(handle, SET, &slot, place())
        }
        None => vault.owner_answer(SET, &slot, place()),
    };
    vault.done_or_confirmed(answer, &SET);
}

/// Made-up audio: a RIFF/WAVE sound of four seconds at 8,000 bytes a second whose data begins with `marker`, so no
/// other row of a test holds its bytes.
pub fn clip(marker: &str) -> ClipKeepArgs {
    let data = [format!("made-up-audio-{marker}").into_bytes(), vec![0u8; 32_000]].concat()[..32_000].to_vec();
    let fmt = [&1u16.to_le_bytes()[..], &1u16.to_le_bytes(), &8_000u32.to_le_bytes(), &8_000u32.to_le_bytes(), &1u16.to_le_bytes(), &8u16.to_le_bytes()].concat();
    let audio = [&b"RIFF"[..], &0u32.to_le_bytes(), b"WAVE", b"fmt ", &16u32.to_le_bytes(), &fmt, b"data", &32_000u32.to_le_bytes(), &data].concat();
    ClipKeepArgs { audio, media_type: "audio/wav".into(), microphone: "desk".into() }
}

/// A clip kept by `who` (`None`: the Owner).
pub fn keep(vault: &mut Vault, who: Option<&KeyHandle>, marker: &str) -> CallAnswer {
    match who {
        Some(handle) => vault.call_as(handle, pack_personal_asr::verbs::CLIP_KEEP, &clip(marker), place()),
        None => vault.owner_answer(pack_personal_asr::verbs::CLIP_KEEP, &clip(marker), place()),
    }
}

pub fn kept(answer: CallAnswer) -> ClipKept {
    decode(&done(answer, &pack_personal_asr::verbs::CLIP_KEEP).0)
}

/// The stored rows of one of this pack's tables, after a close; the vault is opened again.
pub fn rows_in(vault: &mut Vault, table: &Name) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).collect();
    vault.reopen();
    rows
}
