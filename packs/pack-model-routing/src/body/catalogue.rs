//! The rows of the catalogue: read for a call, put and removed by a steward, and the two jobs.

use super::{Act, bounded_name, encode, read, text_of, unreadable};
use crate::cooldown::{self, HealthBounds, LimitBounds, Try};
use crate::forms::{Bind, CallKind, Cooldown, CooldownWhy, Here, Locality, Model, Named, Offer, OfferAble, OffersAsked, OffersShown, PassedOver, Provider, RowsChanged, Season, SlotDescribed, Unable, bounds};
use crate::model_facts::{self, FactFault};
use crate::role_binding::{self, Binding, BindingFrom};
use crate::{PACK, keys, kinds, port, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use core_pack_api::{Answer, PortAnswer, PortCall};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

/// The key of a row of the pack as one place wrote it: its name, then the place. One writer a row: an act puts and
/// deletes the row of its own place alone, whatever name its input carries, and a reader chooses among the rows it
/// may count (the nearest place's for the catalogue, the longest for a rest, the latest for a filler's report).
pub(super) fn key_at(kind: &Name, name: &str, place: &Place) -> RowKey {
    let mut key = name.as_bytes().to_vec();
    key.push(0);
    key.extend(postcard::to_allocvec(place).expect("plain data"));
    RowKey::new(kind.clone(), key)
}

pub(super) fn cooldown_key(offer: &str, place: &Place) -> RowKey {
    key_at(&kinds::COOLDOWN, offer, place)
}

/// The rows of the catalogue that are in force for one act.
pub(super) struct Catalogue {
    pub providers: BTreeMap<String, Provider>,
    pub models: BTreeMap<String, Model>,
    pub offers: BTreeMap<String, Offer>,
    pub seasons: BTreeMap<String, Season>,
    /// What each filler serves on this machine, by the filler's name.
    pub here: BTreeMap<Name, Here>,
    pub cooldowns: BTreeMap<String, Cooldown>,
}

impl Act<'_> {
    /// A row of the catalogue counts for an act at the row's own place or inside it; the pack's own job, which runs
    /// at the vault's level, reads every row. The view does not narrow a pack's own tables: this cut does.
    fn in_force(&self, row: &Row) -> bool {
        self.cx.is_own_act_of(&PACK) || self.cx.place.is_inside(&row.place)
    }

    fn rows<T: Serialize + DeserializeOwned>(&self, kind: &Name, counts: impl Fn(&Row) -> bool) -> Vec<T> {
        self.view.scan(kind, &[]).into_iter().filter(|(_, row)| counts(row)).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect()
    }

    /// The rows of one kind of the catalogue that are in force, by name: of two rows with one name, the one whose
    /// place is nearer the act's (inside the other's) counts.
    fn nearest<T: Serialize + DeserializeOwned>(&self, kind: &Name, name_of: impl Fn(&T) -> String) -> BTreeMap<String, T> {
        let mut nearest: BTreeMap<String, (Place, T)> = BTreeMap::new();
        for (_, row) in self.view.scan(kind, &[]) {
            if !self.in_force(&row) {
                continue;
            }
            let Ok(value) = row.read_in_form::<T>() else { continue };
            let name = name_of(&value);
            if nearest.get(&name).is_none_or(|(place, _)| row.place.is_inside(place)) {
                nearest.insert(name, (row.place, value));
            }
        }
        nearest.into_iter().map(|(name, (_, value))| (name, value)).collect()
    }

    /// The catalogue for this act. What a filler serves on this machine is a fact of the machine, with no word of
    /// a person: it is read whatever the place it was written at, the latest report of a filler. An offer's rest
    /// counts when it was written at the act's place, above it or inside it; of several the longest holds.
    pub(super) fn catalogue(&self) -> Catalogue {
        let near = |row: &Row| self.in_force(row) || row.place.is_inside(&self.cx.place);
        let mut cooldowns: BTreeMap<String, Vec<Cooldown>> = BTreeMap::new();
        for row in self.rows::<Cooldown>(&kinds::COOLDOWN, near) {
            cooldowns.entry(row.offer.clone()).or_default().push(row);
        }
        let mut here: BTreeMap<Name, Here> = BTreeMap::new();
        for row in self.rows::<Here>(&kinds::HERE, |_| true) {
            if here.get(&row.filler).is_none_or(|known| known.seen_at < row.seen_at) {
                here.insert(row.filler.clone(), row);
            }
        }
        Catalogue {
            providers: self.nearest::<Provider>(&kinds::PROVIDER, |row| row.name.clone()),
            models: self.nearest::<Model>(&kinds::MODEL, |row| row.id.clone()),
            offers: self.nearest::<Offer>(&kinds::OFFER, |row| row.name.clone()),
            seasons: self.nearest::<Season>(&kinds::SEASON, |row| row.name.clone()),
            here,
            cooldowns: cooldowns.into_iter().filter_map(|(offer, rows)| Some((offer, cooldown::longest(&rows)?.clone()))).collect(),
        }
    }

    /// Until when an offer rests and why, as its rows say now: the longest of the rows this act counts.
    pub(super) fn rest_of(&self, offer: &str) -> Option<(core_pack_api::rows::scope::Moment, CooldownWhy)> {
        let near = |row: &Row| self.in_force(row) || row.place.is_inside(&self.cx.place);
        let rows: Vec<Cooldown> = self.rows::<Cooldown>(&kinds::COOLDOWN, near).into_iter().filter(|row| row.offer == offer).collect();
        cooldown::longest(&rows).map(|row| (row.until, row.why))
    }

    /// The cooldown row this act's own place holds for an offer: the one row this act may replace or delete.
    pub(super) fn own_cooldown(&self, offer: &str) -> Option<Cooldown> {
        self.view.get(&cooldown_key(offer, &self.cx.place)).and_then(|row| row.read_in_form::<Cooldown>().ok())
    }

    pub(super) fn health_bounds(&self) -> HealthBounds {
        let count = |key: &Name| self.body.count(self.cx, key);
        HealthBounds {
            rest_first_secs: count(&keys::HEALTH_REST_FIRST_SECS),
            rest_longest_secs: count(&keys::HEALTH_REST_LONGEST_SECS),
            stable_answers: count(&keys::HEALTH_STABLE_ANSWERS) as u32,
            stable_secs: count(&keys::HEALTH_STABLE_SECS),
            probe_hold_longest_secs: count(&keys::HEALTH_PROBE_HOLD_LONGEST_SECS),
        }
    }

    pub(super) fn limit_bounds(&self) -> LimitBounds {
        let count = |key: &Name| self.body.count(self.cx, key);
        // The old engine took a rest of one second to 31 days for these two values and no other.
        let rest = |key: &Name| count(key).clamp(1, crate::declaration::defaults::REST_CEILING_SECS);
        LimitBounds { first_secs: rest(&keys::COOLDOWN_FIRST_SECS), growth: count(&keys::COOLDOWN_GROWTH), longest_secs: rest(&keys::COOLDOWN_LONGEST_SECS) }
    }

    /// The binding of a bind for this act's caller: the Setting, then the season, then the caller's own list of
    /// models, and then what this machine and the cooldowns say of each offer. `None`: the bind names no role.
    pub(super) fn binding(&self, catalogue: &Catalogue, bind: &Bind, kind: CallKind) -> Option<Binding> {
        let purposes: BTreeMap<String, String> = self.body.value(self.cx, &keys::PURPOSES).as_map().map(|map| map.iter().filter_map(|(purpose, role)| Some((purpose.clone(), text_of(role)?))).collect()).unwrap_or_default();
        let roles = self.body.lists(self.cx, &keys::ROLES);
        let callers_models: Vec<String> = self.body.value(self.cx, &keys::AGENT_MODELS).as_list().map(|list| list.iter().filter_map(text_of).take(bounds::LIST_ENTRIES).collect()).unwrap_or_default();
        let localities: BTreeMap<String, Locality> = catalogue.offers.values().filter_map(|offer| Some((offer.name.clone(), catalogue.locality(offer)?))).collect();
        let from = BindingFrom {
            purposes: &purposes,
            roles: &roles,
            season: catalogue.seasons.get(&self.body.text(self.cx, &keys::SEASON)),
            callers_models: &callers_models,
            prefer_local: self.body.value(self.cx, &keys::PREFER_LOCAL).as_bool().unwrap_or(false),
            offers: &catalogue.offers,
            models: &catalogue.models,
            localities: &localities,
        };
        let mut binding = role_binding::bind(bind, kind, &from)?;
        let health = self.health_bounds();
        let (bound, mut unable) = (std::mem::take(&mut binding.able), std::mem::take(&mut binding.unable));
        for offer in bound.into_iter().take(bounds::LIST_ENTRIES) {
            match catalogue.unable(&offer, self.cx.at, &health) {
                Some(why) => unable.push(PassedOver { offer, why }),
                None => binding.able.push(offer),
            }
        }
        binding.unable = unable;
        Some(binding)
    }
}

impl Catalogue {
    /// Where an offer's model runs: on this machine when its provider has no host (derived, never typed in), else
    /// what the provider's row says. `None`: the offer's provider is not in the catalogue.
    pub(super) fn locality(&self, offer: &Offer) -> Option<Locality> {
        let provider = self.providers.get(&offer.provider)?;
        Some(if provider.host.is_none() { Locality::OnDevice } else { provider.locality })
    }

    /// Why a bound offer cannot be tried now, by this machine's rows; `None` when it can.
    fn unable(&self, offer: &str, now: core_pack_api::rows::scope::Moment, health: &HealthBounds) -> Option<Unable> {
        let Some(row) = self.offers.get(offer) else { return Some(Unable::NotInCatalogue) };
        let Some(provider) = self.providers.get(&row.provider) else { return Some(Unable::NotInCatalogue) };
        // A model past the day it retires serves no call.
        if self.models.get(&row.model).and_then(|model| model.retires_at).is_some_and(|retires| retires <= now) {
            return Some(Unable::Retired);
        }
        if provider.host.is_none() {
            let ready = self.here.get(&provider.filler).is_some_and(|here| here.models.iter().any(|model| model.model == row.wire_model && model.ready));
            if !ready {
                return Some(Unable::NotReadyHere);
            }
        }
        match cooldown::may_try(self.cooldowns.get(offer), now, health) {
            Try::Resting { until, why } => Some(Unable::Cooling { until, why }),
            Try::Free | Try::Probe => None,
        }
    }
}

/// `model.offers`: the offers that can serve a role here for this caller, and for each that cannot, why. It is made
/// from this act's own Settings: no other caller's list of models is read.
pub(super) fn offers(act: &Act<'_>) -> Result<Answer, Refusal> {
    let asked: OffersAsked = read(&act.input.args, "the question")?;
    let catalogue = act.catalogue();
    let binding = act.binding(&catalogue, &asked.bind, asked.kind).ok_or_else(|| no_role(&asked.bind))?;
    let able = binding.able.iter().filter_map(|name| {
        let offer = catalogue.offers.get(name)?;
        Some(OfferAble { offer: name.clone(), model: offer.model.clone(), provider: offer.provider.clone(), locality: catalogue.locality(offer)?, paid: offer.paid })
    });
    Ok(Answer { output: encode(&OffersShown { role: binding.role.clone(), able: able.collect(), unable: binding.unable }), ..Answer::default() })
}

pub(super) fn no_role(bind: &Bind) -> Refusal {
    let (what, name) = match bind {
        Bind::Role(role) => ("role", role),
        Bind::Purpose(purpose) => ("purpose", purpose),
    };
    let shown: String = name.chars().take(64).collect();
    Refusal::new(words::NO_OFFER, format!("the {what} {shown} is bound to no offer here: set it in {} or put a season that names it", keys::ROLES))
}

fn fault(fault: FactFault) -> Refusal {
    match fault {
        FactFault::OverBound(what) => Refusal::new(words::OVER_BOUND, what),
        FactFault::Invalid(what) => Refusal::new(words::ROW_INVALID, what),
    }
}

/// Puts one catalogue row at the act's place: the row of this name that this place wrote, and no other place's.
fn put<T: Serialize + DeserializeOwned>(act: &Act<'_>, kind: Name, name_of: impl Fn(&T) -> &str, check: impl Fn(&T) -> Result<(), FactFault>) -> Result<Answer, Refusal> {
    let row: T = read(&act.input.args, "the row")?;
    bounded_name(name_of(&row), "the row's name")?;
    check(&row).map_err(fault)?;
    let draft = Draft::in_form(key_at(&kind, name_of(&row), &act.cx.place), kind, act.cx.place, &row).map_err(|_| unreadable("the row"))?;
    Ok(Answer { output: encode(&RowsChanged { put: 1, removed: 0 }), batch: Batch::new().put(draft), ..Answer::default() })
}

/// Removes the catalogue row of this name that the act's place wrote.
fn remove(act: &Act<'_>, kind: Name) -> Result<Answer, Refusal> {
    let Named { name } = read(&act.input.args, "the row's name")?;
    bounded_name(&name, "the row's name")?;
    let key = key_at(&kind, &name, &act.cx.place);
    if act.view.get(&key).is_none() {
        return Err(Refusal::new(words::NO_SUCH_ROW, format!("no row of {kind} with this name stands at this place")));
    }
    Ok(Answer { output: encode(&RowsChanged { put: 0, removed: 1 }), batch: Batch::new().delete(key), ..Answer::default() })
}

pub(super) fn put_or_remove(act: &Act<'_>) -> Result<Answer, Refusal> {
    match act.name {
        n if n == &verbs::PROVIDER_PUT => put::<Provider>(act, kinds::PROVIDER, |row| &row.name, model_facts::check_provider),
        n if n == &verbs::MODEL_PUT => put::<Model>(act, kinds::MODEL, |row| &row.id, model_facts::check_model),
        n if n == &verbs::OFFER_PUT => put::<Offer>(act, kinds::OFFER, |row| &row.name, model_facts::check_offer),
        n if n == &verbs::SEASON_PUT => put::<Season>(act, kinds::SEASON, |row| &row.name, model_facts::check_season),
        n if n == &verbs::PROVIDER_REMOVE => remove(act, kinds::PROVIDER),
        n if n == &verbs::MODEL_REMOVE => remove(act, kinds::MODEL),
        n if n == &verbs::OFFER_REMOVE => remove(act, kinds::OFFER),
        n if n == &verbs::SEASON_REMOVE => remove(act, kinds::SEASON),
        other => Err(Refusal::new(words::NO_SUCH_VERB, format!("the model pack has no verb {other}"))),
    }
}

/// `model.cooldown.clear`: an Owner puts a resting offer back: its rows at the act's place and inside it go. When
/// the offer rested for spent prepaid credit, every offer of the same provider that rests for it is put back with it
/// (the old `unpark` of an account). A row written at another place is not this act's to delete.
pub(super) fn cooldown_clear(act: &Act<'_>) -> Result<Answer, Refusal> {
    let Named { name } = read(&act.input.args, "the offer's name")?;
    bounded_name(&name, "the offer's name")?;
    let catalogue = act.catalogue();
    let here: Vec<(RowKey, Cooldown)> = act.view.scan(&kinds::COOLDOWN, &[]).into_iter().filter(|(_, row)| row.place.is_inside(&act.cx.place)).filter_map(|(key, row)| Some((RowKey::new(kinds::COOLDOWN, key), row.read_in_form::<Cooldown>().ok()?))).collect();
    let Some((_, rest)) = here.iter().find(|(_, rest)| rest.offer == name) else { return Err(Refusal::new(words::NO_SUCH_ROW, "this offer does not rest at this place")) };
    let provider = catalogue.offers.get(&name).map(|offer| offer.provider.clone());
    let account = rest.why == CooldownWhy::SpentCredit && cooldown::parks_account(rest);
    let same_account = |other: &Cooldown| account && other.why == CooldownWhy::SpentCredit && catalogue.offers.get(&other.offer).map(|offer| &offer.provider) == provider.as_ref();
    let cleared: Vec<RowKey> = here.iter().filter(|(_, other)| other.offer == name || same_account(other)).map(|(key, _)| key.clone()).collect();
    let removed = cleared.len() as u32;
    Ok(Answer { output: encode(&RowsChanged { put: 0, removed }), batch: cleared.into_iter().fold(Batch::new(), Batch::delete), ..Answer::default() })
}

/// `model.probe.out`: the one probe of an offer whose health rest ended goes out (old `cooldown/offer_core.rs`,
/// `try_probe`). The row of the act's own place is marked, expecting it as read: of two that would probe, one lands.
/// While the mark stands (at most `model.health.probe_hold_longest_secs`) the offer rests for every other call.
pub(super) fn probe_out(act: &Act<'_>) -> Result<Answer, Refusal> {
    let Named { name } = read(&act.input.args, "the offer's name")?;
    bounded_name(&name, "the offer's name")?;
    let key = cooldown_key(&name, &act.cx.place);
    let resting = act.view.get(&key).and_then(|row| Some((row.version(), row.read_in_form::<Cooldown>().ok()?)));
    match resting {
        Some((version, row)) if cooldown::may_try(Some(&row), act.cx.at, &act.health_bounds()) == Try::Probe => {
            let draft = Draft::in_form(key.clone(), kinds::COOLDOWN, act.cx.place, &cooldown::with_probe_out(&row, act.cx.at)).map_err(|_| unreadable("the cooldown row"))?;
            Ok(Answer { output: encode(&RowsChanged { put: 1, removed: 0 }), batch: Batch::new().expect(key, Expected::Version(version)).put(draft), ..Answer::default() })
        }
        _ => Err(Refusal::new(words::OFFER_COOLING, format!("this offer's one probe after its health rest is out, or it does not rest for its health here ({} is the longest a probe holds it)", keys::HEALTH_PROBE_HOLD_LONGEST_SECS))),
    }
}

/// `model.here.report`: asks each filler a provider row names what it serves on this machine, and replaces that
/// filler's row. A filler that is not installed or is switched off serves nothing here: its row goes.
pub(super) fn here_report(act: &Act<'_>) -> Result<Answer, Refusal> {
    let fillers: BTreeSet<Name> = act.rows::<Provider>(&kinds::PROVIDER, |row| act.in_force(row)).into_iter().map(|provider| provider.filler).take(bounds::LIST_ENTRIES).collect();
    let (mut batch, mut changed) = (Batch::new(), RowsChanged::default());
    for filler in fillers {
        let row_key = key_at(&kinds::HERE, filler.as_str(), &act.cx.place);
        match act.core.call_port(&PortCall::new(port::SLOT, port::DESCRIBE).filled_by(filler.clone()), &[], None) {
            PortAnswer::Answered(bytes) => {
                let mut described: SlotDescribed = read(&bytes, "the filler's description")?;
                described.models.truncate(bounds::PARTS);
                let here = Here { filler, models: described.models, seen_at: act.cx.at };
                batch = batch.put(Draft::in_form(row_key, kinds::HERE, act.cx.place, &here).map_err(|_| unreadable("the here row"))?);
                changed.put += 1;
            }
            PortAnswer::Refused(_) if act.view.get(&row_key).is_some() => {
                batch = batch.delete(row_key);
                changed.removed += 1;
            }
            _ => {}
        }
    }
    Ok(Answer { output: encode(&changed), batch, ..Answer::default() })
}

/// `model.retire.notify`: tells nobody and writes no row yet, and answers so. A pack has no way to leave a notice
/// for a person (request MR-2); the rule of which notices are due is `model_facts::notices_due`, kept for that day.
pub(super) fn retire_notify(_act: &Act<'_>) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(&RowsChanged::default()), ..Answer::default() })
}
