//! A Setting set at any place of Setting's, signed by whoever sets it (need PROOFS-SIGNED-SET): a person's own
//! value at their own place, which `Vault::set_signed` (the vault's level only) does not reach.

use crate::Vault;
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_secret::KeyHandle;
use core_setting::SettingPlace;

impl Vault {
    /// [`Vault::set_signed`] at the place `at` (a person's own `SettingPlace::Person(person.0)`, a project's, a
    /// row's): the Owner (`None`) or a person whose device signs their own `setting.set` ([`Vault::call_signed`]).
    /// The Gate's answer as it is: done, held for an ask, or its refusal. It proves who signed the change; it does
    /// NOT make the change allowed (the Gate judges the key, the place and the Grant), and it does NOT prove what a
    /// pack reads of it or that another machine holds it.
    pub fn set_signed_at(&mut self, who: Option<KeyHandle>, key: Name, at: SettingPlace, value: Value) -> CallAnswer {
        let slot = SlotValue { key, place: at, value };
        match who {
            None => self.owner_answer(setting_verbs::SET, &slot, core_vault::log::log_place()),
            Some(person) => self.call_signed(&person, setting_verbs::SET, &slot, core_vault::log::log_place()),
        }
    }
}
