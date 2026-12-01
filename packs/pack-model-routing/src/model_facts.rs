//! The facts of the catalogue, checked before a row is put, and the typed question of the choice: values in,
//! values out.
//!
//! PORT of old `crates/oneiron/src/llm/manifest.rs`, `llm/registry.rs` and `llm/routing.rs`. Kept: routing is by
//! description; the route for a purpose; a row that contradicts itself is refused whole; a model's retirement is
//! told at the notice days, once each. Replaced: the engine's own modules; the vendor name lists are rows of
//! `model.provider`.

use crate::forms::{Chosen, Message, Model, ModelDescribed, Offer, Provider, Season};
use core_pack_api::rows::scope::Moment;

/// Why a catalogue row is refused; the text names the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactFault {
    /// A name or a list is over a bound of [`crate::forms::bounds`].
    OverBound(String),
    /// A field is empty or contradicts another.
    Invalid(String),
}

/// Checks a provider row (old `ModelManifest::validate`, as it bound a provider).
pub fn check_provider(provider: &Provider) -> Result<(), FactFault> {
    let _ = provider;
    todo!("port of old llm/manifest.rs: validate")
}

/// Checks a model row (old `put_model_registry_row`, `CatalogSeed::from_json`).
pub fn check_model(model: &Model) -> Result<(), FactFault> {
    let _ = model;
    todo!("port of old llm/registry.rs: put_model_registry_row, CatalogSeed::from_json")
}

/// Checks an offer row.
pub fn check_offer(offer: &Offer) -> Result<(), FactFault> {
    let _ = offer;
    todo!("port of old llm/manifest.rs: validate, validate_families")
}

/// Checks a season row (old `ModelManifest::validate`, as it bound roles).
pub fn check_season(season: &Season) -> Result<(), FactFault> {
    let _ = season;
    todo!("port of old llm/manifest.rs: validate")
}

/// The description of a model at a rank, 0 the shortest; a rank it does not have gives the nearest shorter one.
pub fn description(model: &Model, rank: usize) -> &str {
    let _ = (model, rank);
    todo!("port of old llm/routing.rs: description_policy, the four ranks")
}

/// The typed question of `model.choose`, as messages for a model (old `verdict_messages`, `route_seat`).
pub fn choice_messages(task: &str, models: &[ModelDescribed]) -> Vec<Message> {
    let _ = (task, models);
    todo!("port of old llm/routing.rs: route_seat, verdict_messages")
}

/// The choice a reply names: a model of the list and its effort; `None` when the reply names none of them (old
/// `RoutedVerdictOutcome`).
pub fn read_choice(reply: &str, models: &[ModelDescribed]) -> Option<Chosen> {
    let _ = (reply, models);
    todo!("port of old llm/routing.rs: RoutedVerdictOutcome, RoutedSeat::bind")
}

/// The models whose retirement is told at `now`: for each the model's id and the notice day (of `notice_days`, days
/// before it retires) that was reached and is the smallest reached. `told` holds the pairs already told.
pub fn notices_due(models: &[Model], notice_days: &[u64], now: Moment, told: &[(String, u64)]) -> Vec<(String, u64)> {
    let _ = (models, notice_days, now, told);
    todo!("port of old agent_def/models.rs: note_stale_listed_models; llm/model_pack.rs: SECONDS_PER_DAY")
}
