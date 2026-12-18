//! Positional v1 forms. The fixed-size prefix carries no postcard length field.
use super::{Statement, refuse};
use crate::rent_port as rent;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, FormWalker, OutcomeTold, RequestFrame};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub(super) const FRAME: Name = Name::new("rented.nebius.form.frame");
pub(super) const FAR: Name = Name::new("rented.nebius.form.far");
pub(super) const NOTHING: Name = Name::new("rented.nebius.form.nothing");
pub(super) const OUTCOME: Name = Name::new("rented.nebius.form.outcome");
pub(super) const REPORT: Name = Name::new("rented.nebius.form.statement");

const HEADER: &[u8] = b"all-in\x01";

pub(super) fn walk(w: &mut impl FormWalker) {
    w.form::<([u8; HEADER.len()], Ask)>(rent::FORM_QUOTE_ASK);
    w.form::<([u8; HEADER.len()], Offer)>(rent::FORM_TERMS);
    w.form::<([u8; HEADER.len()], Id, Offer)>(rent::FORM_UP);
    w.form::<rent::RentState>(rent::FORM_STATE);
    w.form::<rent::RentLookUp>(rent::FORM_LOOK_UP);
    w.form::<rent::RentDown>(rent::FORM_DOWN);
    w.form::<OutcomeTold>(OUTCOME);
    w.form::<()>(NOTHING);
    w.form::<Statement>(REPORT);
    w.form::<RequestFrame>(FRAME);
    w.form::<FarAnswer>(FAR);
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Ask {
    pub rent: rent::RentQuoteAsk,
    pub order: Id,
    pub count: u16,
    pub span: u64,
    pub currency: Name,
    pub limit: Moment,
    pub scope: Id,
    pub job: Id,
    pub candidates: Vec<String>,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Offer {
    pub ask: Ask,
    pub pack: Name,
    pub class: String,
    pub region: String,
    pub read_at: Moment,
    pub expires: Moment,
    pub ends_at: Moment,
    pub tariff: Id,
    pub opening: u64,
    pub maximum: u64,
    pub supported: bool,
    pub custody_until: Moment,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub terms: Vec<u8>,
}

pub(super) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain postcard data")
}

pub(super) fn checked<T: Serialize>(raw: &[u8], value: Option<T>) -> Result<T, Refusal> {
    value
        .filter(|v| encode(v) == raw)
        .ok_or_else(|| refuse("noncanonical rent form"))
}

pub(super) fn decode<T: Serialize + DeserializeOwned>(args: &[u8]) -> Result<T, Refusal> {
    let raw = args
        .strip_prefix(HEADER)
        .ok_or_else(|| refuse("expected all-in v1"))?;
    checked(raw, postcard::from_bytes(raw).ok())
}

pub(super) fn quoted(offer: &Offer) -> Vec<u8> {
    [HEADER, &encode(offer)].concat()
}
