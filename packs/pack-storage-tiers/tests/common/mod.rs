mod vault;
pub use vault::storage;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::tier_of::Pair;
use pack_storage_tiers::forms::{Pin, PinOn, PinPut, Rule};
use pack_storage_tiers::tiers::Tiers;
use pack_storage_tiers::{keys, verbs};
use proofs_host::{Vault, log_place};

pub const KIB: u64 = 1024;
pub const MIB: u64 = 1024 * KIB;

pub fn at(tier: &str) -> Vec<Pair> {
    Tiers::shipped().pairs(tier, false)
}

pub fn pin(v: &mut Vault, on: PinOn, rule: Rule) -> PinPut {
    v.owner(verbs::PIN_PUT, &Pin { on, rule }, log_place())
}

pub fn policy(v: &mut Vault, text: &str, place: Place) {
    let key = v.keep_record(text, place);
    let record = Id::from_stored(&key.key).expect("record ID");
    v.put_setting(keys::POLICY, Value::Text(record.to_hex()));
}
