//! The rows of the catalogue: read for a call, put and removed by a steward, and the two jobs.

mod fork;

use super::{Act, bounded_name, encode, read, text_of, unreadable};
use crate::cooldown::{self, HealthBounds, LimitBounds, Try};
use crate::forms::OffersWithContexts;
use crate::forms::{
    Bind, Bound, CallKind, Cooldown, CooldownWhy, FailureClass, Here, Locality, Model, Named,
    Offer, OfferAble, OfferRoute, OfferRow, OffersAsked, OffersShown, OffersShownOnRoutes,
    PassedOver, Provider, RowsChanged, Season, SlotDescribed, Unable, WIRE_CHAT_PACK,
    WIRE_CHAT_SERVERS_KEY, bounds, is_attested_wire_chat_loopback, is_literal_loopback_endpoint,
    route_name_of,
};
use crate::model_facts::{self, FactFault};
use crate::role_binding::{self, Binding, BindingFrom};
use crate::{PACK, keys, kinds, port, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::ValueInForce;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use core_pack_api::{ActInput, Answer, InnerCall, PortAnswer, PortCall};

const SETTING_READ_VERB: Name = Name::new("setting.read");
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

/// The key of the row an Owner's clear of an offer puts at a place: beside that place's rest row, never over it, so
/// a later rest of the place does not take the clear away from the rows inside it.
fn cleared_key(offer: &str, place: &Place) -> RowKey {
    let mut key = cooldown_key(offer, place);
    key.key.extend(b"\0cleared");
    key
}

/// The key of the row a stable recovery puts at a place, beside that place's rest row: a put, so it travels.
pub(super) fn recovered_key(offer: &str, place: &Place) -> RowKey {
    let mut key = cooldown_key(offer, place);
    key.key.extend(b"\0recovered");
    key
}

/// The key of a place's fill turn: the kind, then the place's encoding. A caller that is held first writes this
/// very key in `ActInput::binds`.
pub(super) fn fill_turn_key(place: &Place) -> RowKey {
    RowKey::new(kinds::FILL, postcard::to_allocvec(place).expect("plain data"))
}

/// The rows of the catalogue that are in force for one act.
pub(super) struct Catalogue {
    pub providers: BTreeMap<String, Provider>,
    pub models: BTreeMap<String, Model>,
    pub offers: BTreeMap<String, Offer>,
    /// The offers whose row is marked as an outside agent, by name.
    pub outside_agents: BTreeSet<String>,
    pub seasons: BTreeMap<String, Season>,
    /// What each filler serves on this machine, by the filler's name.
    pub here: BTreeMap<Name, Here>,
    pub cooldowns: BTreeMap<String, Cooldown>,
    /// The vault's `wire_chat.servers` Setting in force, read live through `setting.read` only
    /// when at least one `wire_chat` provider names a literal loopback host (G109). `None`
    /// otherwise or when unreadable (fail closed).
    pub wire_chat_servers: Option<ValueInForce>,
}

impl Act<'_> {
    /// A row of the catalogue counts for an act at the row's own place or inside it; the pack's own job, which runs
    /// at the vault's level, reads every row. The view does not narrow a pack's own tables: this cut does.
    pub(super) fn in_force(&self, row: &Row) -> bool {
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
        let mut cooldowns: BTreeMap<String, Vec<Cooldown>> = BTreeMap::new();
        for (_, row) in self.rests() {
            cooldowns.entry(row.offer.clone()).or_default().push(row);
        }
        let mut here: BTreeMap<Name, Here> = BTreeMap::new();
        for row in self.rows::<Here>(&kinds::HERE, |_| true) {
            if here.get(&row.filler).is_none_or(|known| known.seen_at < row.seen_at) {
                here.insert(row.filler.clone(), row);
            }
        }
        let rows = self.nearest::<OfferRow>(&kinds::OFFER, |row| row.name.clone());
        let providers = self.nearest::<Provider>(&kinds::PROVIDER, |row| row.name.clone());
        let wire_chat_servers = self.wire_chat_servers_for(&providers);
        Catalogue {
            outside_agents: rows
                .iter()
                .filter(|(_, row)| row.outside_agent)
                .map(|(name, _)| name.clone())
                .collect(),
            providers,
            models: self.nearest::<Model>(&kinds::MODEL, |row| row.id.clone()),
            offers: rows
                .into_iter()
                .map(|(name, row)| (name, row.offer()))
                .collect(),
            seasons: self.nearest::<Season>(&kinds::SEASON, |row| row.name.clone()),
            here,
            cooldowns: cooldowns
                .into_iter()
                .filter_map(|(offer, rows)| Some((offer, cooldown::longest(&rows)?.clone())))
                .collect(),
            wire_chat_servers,
        }
    }

    /// Reads `wire_chat.servers` live via `setting.read` only when the catalogue holds at least
    /// one `wire_chat` provider with a literal loopback host. Any refusal or unreadable answer
    /// fails closed as `None`.
    fn wire_chat_servers_for(
        &self,
        providers: &BTreeMap<String, Provider>,
    ) -> Option<ValueInForce> {
        let has_loopback_wire_chat = providers.values().any(|provider| {
            provider.filler.as_str() == WIRE_CHAT_PACK
                && provider
                    .host
                    .as_deref()
                    .is_some_and(is_literal_loopback_endpoint)
        });
        if !has_loopback_wire_chat {
            return None;
        }
        let frame = ActInput {
            args: encode(&WIRE_CHAT_SERVERS_KEY),
            ..ActInput::default()
        }
        .encode();
        match self.core.call_verb(&SETTING_READ_VERB, &frame) {
            InnerCall::Done(bytes) => super::exactly::<ValueInForce>(&bytes).ok(),
            _ => None,
        }
    }

    /// The rests this act counts, each with the place that wrote it: the cooldown rows written at the act's place,
    /// above it or inside it, less those an Owner's clear ended. A clear (a row whose why is `Cleared`) ends every
    /// rest of its offer written at its own place or inside it up to the moment the clear was written; a rest
    /// written after it stands. A stable recovery (a row whose why is `Recovered`) ends every HEALTH rest of its
    /// offer written at its own place, above it or inside it up to its moment: the rows that counted toward it. The
    /// same rows give the same state on every machine: nothing is deleted, and a clear or a recovery counts
    /// wherever it was written.
    pub(super) fn rests(&self) -> Vec<(Place, Cooldown)> {
        let near = |place: &Place| self.cx.is_own_act_of(&PACK) || self.cx.place.is_inside(place) || place.is_inside(&self.cx.place);
        let rows: Vec<(Place, Moment, Cooldown)> = self.view.scan(&kinds::COOLDOWN, &[]).into_iter().filter_map(|(_, row)| Some((row.place, row.stamp.when, row.read_in_form::<Cooldown>().ok()?))).collect();
        let ends = |end: &Cooldown, at: &Place, place: &Place, rest: &Cooldown| match end.why {
            CooldownWhy::Cleared => place.is_inside(at),
            CooldownWhy::Recovered => rest.why == CooldownWhy::Unhealthy && (place.is_inside(at) || at.is_inside(place)),
            _ => false,
        };
        let is_rest = |row: &Cooldown| !matches!(row.why, CooldownWhy::Cleared | CooldownWhy::Recovered);
        // The clears and recoveries, grouped by their offer ONCE: a rest is held against the ends of its own offer
        // and no other row (old `cooldown/offer_core.rs` looked an offer's state up by its key).
        let mut ends_of: BTreeMap<&str, Vec<&(Place, Moment, Cooldown)>> = BTreeMap::new();
        for end in rows.iter().filter(|(_, _, row)| !is_rest(row)) {
            ends_of.entry(end.2.offer.as_str()).or_default().push(end);
        }
        let ended = |place: &Place, written: Moment, rest: &Cooldown| ends_of.get(rest.offer.as_str()).is_some_and(|of_offer| of_offer.iter().any(|(at, when, end)| written <= *when && ends(end, at, place, rest)));
        rows.iter().filter(|(place, written, row)| near(place) && is_rest(row) && !ended(place, *written, row)).map(|(place, _, row)| (*place, row.clone())).collect()
    }

    /// Every standing fill turn this act may write, put again in `batch`: the turns at the act's place and inside it
    /// (the places a row of this place is in force at), and for the pack's own job every turn. A fill bound to a turn
    /// and held is refused by the Gate from then on (`gate.envelope_changed`) and sends nothing: every verb that
    /// changes or removes a row a request is made from calls this.
    pub(super) fn with_turns_put_again(&self, batch: Batch) -> Batch {
        let mine = |row: &Row| self.cx.is_own_act_of(&PACK) || row.place.is_inside(&self.cx.place);
        self.view.scan(&kinds::FILL, &[]).into_iter().filter(|(_, row)| mine(row)).fold(batch, |batch, (key, row)| batch.put(Draft::of(RowKey::new(kinds::FILL, key), kinds::FILL, row.place, &self.cx.act)))
    }

    /// The row of an offer that is in force for this act (the nearest place's), by its key and the version read: what
    /// a fill is bound to where no fill turn stands at the act's place, so that a change, a remove or an erase of
    /// that very row ends a held fill refused.
    pub(super) fn offer_row(&self, name: &str) -> Option<(RowKey, Id)> {
        let mut nearest: Option<(RowKey, Row)> = None;
        for (key, row) in self.view.scan(&kinds::OFFER, &[]) {
            let named = self.in_force(&row) && row.read_in_form::<OfferRow>().is_ok_and(|row| row.name == name);
            if named && nearest.as_ref().is_none_or(|(_, known)| row.place.is_inside(&known.place)) {
                nearest = Some((RowKey::new(kinds::OFFER, key), row));
            }
        }
        nearest.map(|(key, row)| (key, row.version()))
    }

    /// Until when an offer rests and why, as its rows say now: the longest of the rests this act counts.
    pub(super) fn rest_of(&self, offer: &str) -> Option<(Moment, CooldownWhy)> {
        let rows: Vec<Cooldown> = self.rests().into_iter().map(|(_, row)| row).filter(|row| row.offer == offer).collect();
        cooldown::longest(&rows).map(|row| (row.until, row.why))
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
        // A rest lasts at least one second; its longest is what the Owner sets, and no number stands above it.
        let rest = |key: &Name| count(key).max(1);
        LimitBounds { first_secs: rest(&keys::COOLDOWN_FIRST_SECS), growth: count(&keys::COOLDOWN_GROWTH), longest_secs: rest(&keys::COOLDOWN_LONGEST_SECS) }
    }

    /// The binding of a bind for this act's caller: the Setting, then the season, then the caller's own list of
    /// models, and then what this machine and the cooldowns say of each offer. `None`: the bind names no role.
    pub(super) fn binding(&self, catalogue: &Catalogue, bind: &Bind, kind: CallKind) -> Option<Binding> {
        let (inner, call_on_device) = bind.peel_on_device()?;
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
        // A scoped bind's own models narrow and order what the role is bound to, before this machine's word on each
        // offer: what is able below is in the scope's order, and an offer outside it is never told as resting.
        let bound = role_binding::bind(inner, kind, &from)?;
        let mut binding = fork::scoped(bound, inner, &catalogue.offers);
        // A role kept on this machine, or a call carrying `Bind::OnDevice`, is bound to no offer whose provider names
        // a host: each is told as a refused route. Every attempt binds again, so a role or call kept on this machine
        // never sends a rung off-machine.
        if call_on_device
            || role_binding::kept_here(&self.body.value(self.cx, &keys::LOCAL_ONLY), &binding.role)
        {
            binding = role_binding::kept_on_device(binding, &localities);
        }
        let health = self.health_bounds();
        let (bound, mut unable) = (std::mem::take(&mut binding.able), std::mem::take(&mut binding.unable));
        for offer in bound.into_iter().take(bounds::LIST_ENTRIES) {
            match catalogue.unable(&offer, kind, self.cx.at, &health) {
                Some(why) => unable.push(PassedOver { offer, why }),
                None => binding.able.push(offer),
            }
        }
        binding.unable = unable;
        Some(binding)
    }
}

impl Catalogue {
    /// Where an offer's model runs: on this machine when its provider's row has no host, OR
    /// (G109) when its `wire_chat` provider names a literal loopback endpoint (`127.0.0.1:<port>`
    /// or `[::1]:<port>`) explicitly attested with `"on_device": true` in a matching entry of the
    /// vault's settled risky Setting `wire_chat.servers`. Every other provider with a host —
    /// including every loopback `wire_chat` entry without `"on_device": true` (such as a local
    /// relay or reverse proxy) — classifies strictly as [`Locality::ThirdParty`], whatever the row
    /// says of itself. The schema re-ask and the parameters kept for an own server continue to
    /// read [`ATTESTED_ROUTE`]. `None`: the offer's provider is not in the catalogue.
    pub(super) fn locality(&self, offer: &Offer) -> Option<Locality> {
        let provider = self.providers.get(&offer.provider)?;
        if provider.host.is_none() {
            return Some(Locality::OnDevice);
        }
        let route_name = route_name_of(&offer.name);
        let attested_loopback = is_attested_wire_chat_loopback(
            &provider.filler,
            &provider.name,
            Some(route_name.as_str()),
            provider.host.as_deref(),
            &provider.base_path,
            provider.login.map(|handle| (handle.login, handle.account)),
            self.wire_chat_servers.as_ref(),
        );
        Some(if attested_loopback {
            Locality::OnDevice
        } else {
            Locality::ThirdParty
        })
    }

    /// Why a bound offer cannot be tried now, by this machine's rows; `None` when it can. `OutsideAgent` is said
    /// last: of an offer that nothing else stops.
    fn unable(&self, offer: &str, kind: CallKind, now: Moment, health: &HealthBounds) -> Option<Unable> {
        let Some(row) = self.offers.get(offer) else { return Some(Unable::NotInCatalogue) };
        let Some(provider) = self.providers.get(&row.provider) else { return Some(Unable::NotInCatalogue) };
        // Its provider's row names no codec for this kind of call: no request can be made of it.
        if !provider.codecs.contains_key(&kind) {
            return Some(Unable::KindNotServed);
        }
        // A model past the day it retires serves no call.
        if self.models.get(&row.model).and_then(|model| model.retires_at).is_some_and(|retires| retires <= now) {
            return Some(Unable::Retired);
        }
        if provider.host.is_none() {
            // Ready for THIS kind of call: a model its filler serves here for other kinds only is not ready for it.
            let ready = self.here.get(&provider.filler).is_some_and(|here| here.models.iter().any(|model| model.model == row.wire_model && model.ready && model.kinds.contains(&kind)));
            if !ready {
                return Some(Unable::NotReadyHere);
            }
        }
        match cooldown::may_try(self.cooldowns.get(offer), now, health) {
            Try::Resting { until, why } => Some(Unable::Cooling { until, why }),
            // It could serve, and its row is marked as an outside agent: no walk hands a call to it. An attempt that
            // names it reads this very reason as its leave to go on.
            Try::Free | Try::Probe => self.outside_agents.contains(offer).then_some(Unable::OutsideAgent),
        }
    }
}

/// Where the Gate attests that the fill of an attempt goes: nowhere yet (need G35). Until it does, NO offer is
/// "on this machine" or "the owner's own server" for the two privileges of such a route: no reply is asked again
/// for its schema and no own-server-only parameter is handed to any filler.
pub(super) const ATTESTED_ROUTE: Option<Locality> = None;

/// `model.offers`: the offers that can serve a role here for this caller, and for each that cannot, why. It is made
/// from this act's own Settings: no other caller's list of models is read. `model.bind` is the same answer with the
/// moment of the bind (`Bound`), as an act of its own (the first call of a walk; an attempt makes no nested call),
/// kept by the Gate with the act that bound: it writes no row.
pub(super) fn offers(act: &Act<'_>) -> Result<Answer, Refusal> {
    let asked: OffersAsked = read(&act.input.args, "the question")?;
    if asked.bind.peel_on_device().is_none() {
        return Err(Refusal::new(
            FailureClass::InvalidRequest.word(),
            "nested Bind::OnDevice is not allowed",
        ));
    }
    let catalogue = act.catalogue();
    let binding = act.binding(&catalogue, &asked.bind, asked.kind).ok_or_else(|| no_role(&asked.bind))?;
    let able = binding.able.iter().filter_map(|name| {
        let offer = catalogue.offers.get(name)?;
        Some(OfferAble { offer: name.clone(), model: offer.model.clone(), provider: offer.provider.clone(), locality: catalogue.locality(offer)?, paid: offer.paid })
    });
    let offers = OffersShown { role: binding.role.clone(), able: able.collect(), unable: binding.unable };
    if act.name != &verbs::BIND {
        // Each able offer's route and the host its requests go to, after the bytes of what was shown before 0.3.0.
        let route = |able: &OfferAble| OfferRoute { offer: able.offer.clone(), route_name: route_name_of(&able.offer), host: catalogue.providers.get(&able.provider).and_then(|provider| provider.host.clone()) };
        let routes = offers.able.iter().map(route).collect();
        // Then the context room of each able offer's model, as its row in force says it: the number an attempt at the
        // offer hands its filler (`attempt.rs`, the request's limits). A row that states none shows 0, never a guess.
        let context = |able: &OfferAble| {
            let model = catalogue.models.get(&able.model);
            model.map_or(0, |model| model.context_tokens)
        };
        let contexts = offers.able.iter().map(context).collect();
        let answer = OffersWithContexts {
            offers: OffersShownOnRoutes { offers, routes },
            contexts,
        };
        return Ok(Answer {
            output: encode(&answer),
            ..Answer::default()
        });
    }
    // The bind's answer is kept with the act that bound: it carries the moment of that first run, and whose the role's
    // first bound offer is, whatever this machine says of that offer now. A bind also puts the place's fill turn
    // where none stands yet: the row the fills of this walk's attempts are bound to.
    let first_provider = binding.first.as_ref().and_then(|first| catalogue.offers.get(first)).map(|offer| offer.provider.clone());
    let turn = fill_turn_key(&act.cx.place);
    let batch = if act.view.get(&turn).is_none() { Batch::new().put(Draft::of(turn, kinds::FILL, act.cx.place, &act.cx.act)) } else { Batch::new() };
    Ok(Answer { output: encode(&Bound { at: act.cx.at, offers, first_provider }), batch, ..Answer::default() })
}

pub(super) fn no_role(bind: &Bind) -> Refusal {
    let Some((inner, _)) = bind.peel_on_device() else {
        return Refusal::new(
            FailureClass::InvalidRequest.word(),
            "nested Bind::OnDevice is not allowed",
        );
    };
    let (what, name) = match inner {
        Bind::Role(role) | Bind::Scoped { role, .. } => ("role", role),
        Bind::Purpose(purpose) => ("purpose", purpose),
        Bind::OnDevice(_) => unreachable!("peel_on_device rejects nested OnDevice"),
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

/// The offer a caller puts, in exactly one of the four lengths of an [`OfferRow`]: a caller that writes an [`Offer`]
/// puts a row that states nothing more. Bytes that end within a prefix or a set of body fields are refused, never
/// filled up.
fn read_offer(bytes: &[u8]) -> Result<OfferRow, Refusal> {
    read(bytes, "the row")
}

/// Puts one catalogue row at the act's place: the row of this name that this place wrote, and no other place's.
fn put<T: Serialize + DeserializeOwned>(act: &Act<'_>, kind: Name, read_row: impl Fn(&[u8]) -> Result<T, Refusal>, name_of: impl Fn(&T) -> &str, check: impl Fn(&T) -> Result<(), FactFault>) -> Result<Answer, Refusal> {
    let row: T = read_row(&act.input.args)?;
    bounded_name(name_of(&row), "the row's name")?;
    check(&row).map_err(fault)?;
    // A request is made from a provider's, a model's and an offer's row: a fill held under the row as it was sends nothing.
    let batch = if kind == kinds::SEASON { Batch::new() } else { act.with_turns_put_again(Batch::new()) };
    let draft = Draft::in_form(key_at(&kind, name_of(&row), &act.cx.place), kind, act.cx.place, &row).map_err(|_| unreadable("the row"))?;
    Ok(Answer { output: encode(&RowsChanged { put: 1, removed: 0 }), batch: batch.put(draft), ..Answer::default() })
}

/// Removes the catalogue row of this name that the act's place wrote; a model's row takes its heal counts with it.
fn remove(act: &Act<'_>, kind: Name) -> Result<Answer, Refusal> {
    let Named { name } = read(&act.input.args, "the row's name")?;
    bounded_name(&name, "the row's name")?;
    let key = key_at(&kind, &name, &act.cx.place);
    let Some(row) = act.view.get(&key) else {
        return Err(Refusal::new(words::NO_SUCH_ROW, format!("no row of {kind} with this name stands at this place")));
    };
    let batch = if kind == kinds::SEASON { Batch::new() } else { act.with_turns_put_again(Batch::new()) };
    // The row goes as it was read; a model's heal counts go with it, each as it was read (a report beside the remove
    // refuses the later of the two: `heal::counts_going_with`).
    let batch = batch.expect(key.clone(), Expected::Version(row.version())).delete(key.clone());
    let (batch, counts) = if kind == kinds::MODEL { super::heal::counts_going_with(act, &name, &key, batch) } else { (batch, 0) };
    Ok(Answer { output: encode(&RowsChanged { put: 0, removed: 1 + counts }), batch, ..Answer::default() })
}

pub(super) fn put_or_remove(act: &Act<'_>) -> Result<Answer, Refusal> {
    fn as_it_is<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
        read(bytes, "the row")
    }
    match act.name {
        n if n == &verbs::PROVIDER_PUT => put::<Provider>(act, kinds::PROVIDER, as_it_is, |row| &row.name, model_facts::check_provider),
        n if n == &verbs::MODEL_PUT => put::<Model>(act, kinds::MODEL, as_it_is, |row| &row.id, model_facts::check_model),
        n if n == &verbs::OFFER_PUT => put::<OfferRow>(act, kinds::OFFER, read_offer, |row| &row.name, model_facts::check_offer_row),
        n if n == &verbs::SEASON_PUT => put::<Season>(act, kinds::SEASON, as_it_is, |row| &row.name, model_facts::check_season),
        n if n == &verbs::PROVIDER_REMOVE => remove(act, kinds::PROVIDER),
        n if n == &verbs::MODEL_REMOVE => remove(act, kinds::MODEL),
        n if n == &verbs::OFFER_REMOVE => remove(act, kinds::OFFER),
        n if n == &verbs::SEASON_REMOVE => remove(act, kinds::SEASON),
        other => Err(Refusal::new(words::NO_SUCH_VERB, format!("the model pack has no verb {other}"))),
    }
}

/// `model.cooldown.clear`: an Owner puts a resting offer back. It PUTS one row in the cleared state at the act's own
/// place (a put travels to every machine; a delete would come back from another one): the rests of the offer written
/// at this place or inside it up to now count no more (`Act::rests`). When the offer rested for spent prepaid credit,
/// every offer of the same provider that rests for it here is put back with it (the old `unpark` of an account).
pub(super) fn cooldown_clear(act: &Act<'_>) -> Result<Answer, Refusal> {
    let Named { name } = read(&act.input.args, "the offer's name")?;
    bounded_name(&name, "the offer's name")?;
    let catalogue = act.catalogue();
    let here: Vec<Cooldown> = act.rests().into_iter().filter(|(place, _)| place.is_inside(&act.cx.place)).map(|(_, rest)| rest).collect();
    let Some(rest) = here.iter().find(|rest| rest.offer == name) else { return Err(Refusal::new(words::NO_SUCH_ROW, "this offer does not rest at this place")) };
    let provider = catalogue.offers.get(&name).map(|offer| offer.provider.as_str());
    let account = rest.why == CooldownWhy::SpentCredit && cooldown::parks_account(rest);
    let same_account = |other: &Cooldown| {
        account
            && other.why == CooldownWhy::SpentCredit
            && provider.is_some_and(|known| {
                catalogue
                    .offers
                    .get(&other.offer)
                    .is_some_and(|offer| offer.provider == known)
            })
    };
    let cleared: BTreeSet<&str> = here.iter().filter(|other| other.offer == name || same_account(other)).map(|other| other.offer.as_str()).collect();
    let mut batch = Batch::new();
    for offer in &cleared {
        let row = Cooldown { offer: offer.to_string(), until: act.cx.at, why: CooldownWhy::Cleared, strikes: 0, answers: 0, first_answer_at: None, probe_since: None };
        batch = batch.put(Draft::in_form(cleared_key(offer, &act.cx.place), kinds::COOLDOWN, act.cx.place, &row).map_err(|_| unreadable("the cooldown row"))?);
    }
    Ok(Answer { output: encode(&RowsChanged { put: cleared.len() as u32, removed: 0 }), batch, ..Answer::default() })
}

/// `model.here.report`: asks each filler a provider row names what it serves on this machine, and replaces that
/// filler's row. A filler that is not installed or is switched off serves nothing here: its row goes.
pub(super) fn here_report(act: &Act<'_>) -> Result<Answer, Refusal> {
    // The fillers are told apart BEFORE the bound: many providers' rows of one filler take no other filler's place.
    let named: BTreeSet<Name> = act.rows::<Provider>(&kinds::PROVIDER, |row| act.in_force(row)).into_iter().map(|provider| provider.filler).collect();
    let (mut batch, mut changed) = (Batch::new(), RowsChanged::default());
    // Whether a filler's report SAYS something else than its row said (its moment apart): then the turns are put again.
    let mut says_else = false;
    // A filler no provider's row names any more serves nothing here: its report of this place is withdrawn (old
    // `models/discovered.rs`: a stale discovery is withdrawn). EVERY named filler counts, asked at this report or not.
    for (key, row) in act.view.scan(&kinds::HERE, &[]) {
        if row.place == act.cx.place && row.read_in_form::<Here>().is_ok_and(|here| !named.contains(&here.filler)) {
            batch = batch.delete(RowKey::new(kinds::HERE, key));
            changed.removed += 1;
            says_else = true;
        }
    }
    // The bound is on the ASKS alone: a named filler past it is not asked at this report and keeps its earlier row.
    for filler in named.into_iter().take(bounds::LIST_ENTRIES) {
        let row_key = key_at(&kinds::HERE, filler.as_str(), &act.cx.place);
        match act.core.call_port(&PortCall::new(port::SLOT, port::DESCRIBE).filled_by(filler.clone()), &[], None) {
            PortAnswer::Answered(bytes) => {
                let mut described: SlotDescribed = read(&bytes, "the filler's description")?;
                described.models.truncate(bounds::PARTS);
                let here = Here { filler, models: described.models, seen_at: act.cx.at, serve_keeps_no_answer: described.serve_keeps_no_answer };
                let said = act.view.get(&row_key).and_then(|row| row.read_in_form::<Here>().ok());
                says_else |= said.is_none_or(|said| Here { seen_at: here.seen_at, ..said } != here);
                batch = batch.put(Draft::in_form(row_key, kinds::HERE, act.cx.place, &here).map_err(|_| unreadable("the here row"))?);
                changed.put += 1;
            }
            PortAnswer::Refused(_) if act.view.get(&row_key).is_some() => {
                batch = batch.delete(row_key);
                changed.removed += 1;
                says_else = true;
            }
            _ => {}
        }
    }
    let batch = if says_else { act.with_turns_put_again(batch) } else { batch };
    Ok(Answer { output: encode(&changed), batch, ..Answer::default() })
}
