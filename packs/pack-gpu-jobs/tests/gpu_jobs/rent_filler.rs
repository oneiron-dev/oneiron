//! A small pack that fills the port `gpu.rent`: one provider with one price, which counts what it was asked. It
//! ends a box by itself at the asked end, or says that it cannot (`ends_box`). It answers a start with `Asked`:
//! the box is not up yet, and what becomes of it is read by a look-up.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version};
use pack_gpu_jobs::forms::{RentDown, RentLookUp, RentQuoteAsk, RentReport, RentState, RentTerms, RentUp, UpTold, names as form};
use pack_gpu_jobs::ports;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const PROVIDER: &str = "rent-stand-in";
pub const BOXES: Name = Name::new("rent-stand-in.box");
const ROWS: Name = Name::new("rent-stand-in.rows");
const UNREADABLE: Name = Name::new("rent-stand-in.unreadable");
/// The provider's price: per second, in the unit of the payer's line.
pub const RATE: u64 = 3;
/// A class whose price the provider changes between its quote and the start: quoted at `RATE`, rented at one more.
pub const REPRICED: &str = "repriced-class";
/// A box the provider refuses to take down, by the provider's name of it.
pub const KEPT_BY_THE_PROVIDER: &str = "box-the-provider-keeps";
pub const DELETE_REFUSED: Name = Name::new("rent-stand-in.delete_refused");
/// The provider answers for a box only where its rows of the account stand, as a real provider does: an account
/// is connected at a place of the world, and a fill judged at the vault's level finds none.
pub const NO_ACCOUNT_HERE: Name = Name::new("rent-stand-in.no_account_here");
/// A box whose first delete the provider refuses and counts, and whose next it takes, by the provider's name of it.
pub const DELETE_REFUSED_ONCE: &str = "box-whose-first-delete-is-refused";
/// A box whose delete the provider takes and that it still shows afterwards, by the provider's name of it.
pub const DELETE_DOES_NOT_TAKE: &str = "box-whose-delete-does-not-take";

/// What the provider keeps of one key: how often a start and an end were asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Asked {
    pub ups: u32,
    pub downs: u32,
    pub ends_at: u64,
    pub class: String,
    /// What the provider says of the box at a look-up; `None`: it was asked for and is not up yet.
    pub told: Option<RentState>,
    /// The core's word on the create that the provider hands on at its next own act: `Some(true)` it was sent.
    pub word: Option<bool>,
    /// The word was handed on (`gpu.rent.up_told` answered).
    pub handed_on: bool,
    /// The `up_told` the last request to take the box down carried.
    pub down_told: Option<bool>,
    /// The core could not confirm the create: the word is handed on as a doubt (`not_confirmed`).
    pub doubt: bool,
    /// The provider's name of the box that the last request to take a box down carried.
    pub down_resource: Option<String>,
    /// The terms the last start was handed. The last field: the terms' own last field is left out when absent.
    pub terms: Option<RentTerms>,
}

/// The provider's side, which no order reaches: a test's verb says what became of the box of a key.
pub const BECOMES: Name = Name::new("rent-stand-in.becomes");

/// The input of `becomes`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Becomes {
    pub key: Id,
    pub state: RentState,
}

/// The provider's own act: a job that hands on, for every box, the word the core told of its create, as a real
/// provider does from the outcome entry of its create.
pub const TELL: Name = Name::new("rent-stand-in.tell");
const TELL_EVERY: Name = Name::new("rent-stand-in.tell.every");

/// A test's verb: what the core tells of the create of a key, in the port's form `UpTold` (and the word is handed
/// on again at the provider's next own act).
pub const CORE_TELLS: Name = Name::new("rent-stand-in.core_tells");

/// A test's verb: what the provider's sweep shows, in the port's form `RentReport`. It is handed on at the
/// provider's next own act, as a real provider's sweep job hands it on.
pub const SWEEP_SHOWS: Name = Name::new("rent-stand-in.sweep_shows");
const REPORTS: Name = Name::new("rent-stand-in.report");

pub fn entry(last: &str) -> Name {
    Name::parse(&format!("{PROVIDER}.{last}")).expect("a name under the pack's own")
}

/// A provider whose create is told as sent at once: the word is handed on at the provider's next own act.
pub fn provider(ends_box: bool) -> (Declaration, Provider) {
    provider_told(ends_box, Some(true))
}

/// A provider whose create is told `word` (`None`: the core has told nothing yet; a test says it with `core_tells`).
pub fn provider_told(ends_box: bool, word: Option<bool>) -> (Declaration, Provider) {
    provider_of(ends_box, word, None, false)
}

/// A provider whose entry that takes a box down ASKS (it deletes, one way): a call of it from a job is held for
/// the Owner's yes.
pub fn provider_whose_down_asks() -> (Declaration, Provider) {
    provider_of(true, Some(true), Some(classes::DELETE_ITEMS), false)
}

/// The same, with the entry declared in the class of the offerer's own let-go (reversible work, one way): it asks
/// when a job calls it, and one yes to a let-go of that class may cover it.
pub fn provider_whose_down_asks_in_the_class_of_the_let_go() -> (Declaration, Provider) {
    provider_of(true, Some(true), Some(classes::REVERSIBLE_WORK), false)
}

/// A provider whose entry that makes a box ASKS (declared one way, in a class that asks): a rent's call of it is
/// held for the Owner's yes.
pub fn provider_whose_up_asks() -> (Declaration, Provider) {
    provider_of(true, Some(true), None, true)
}

fn provider_of(ends_box: bool, word: Option<bool>, down_asks: Option<Name>, up_asks: bool) -> (Declaration, Provider) {
    let mut d = Declaration::new(Name::new(PROVIDER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(BOXES, BOXES, Shape::Table), KindDecl::new(REPORTS, REPORTS, Shape::Table)];
    let sweep_shows = VerbDecl::write(SWEEP_SHOWS, form::RENT_REPORT, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let read = |last: &str, operation: Name, request: Name, answer: Name| VerbDecl::read(entry(last), request, answer).filling(ports::RENT, operation);
    let write = |last: &str, operation: Name, request: Name| VerbDecl::write(entry(last), request, form::RENT_STATE, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]).filling(ports::RENT, operation);
    let down = match down_asks {
        Some(class) => VerbDecl::write(entry("down"), form::RENT_DOWN, form::RENT_STATE, class, Undo::OneWay, &[ROWS]).filling(ports::RENT, ports::RENT_DOWN),
        None => write("down", ports::RENT_DOWN, form::RENT_DOWN),
    };
    let up = if up_asks { VerbDecl::write(entry("up"), form::RENT_UP, form::RENT_STATE, classes::DELETE_ITEMS, Undo::OneWay, &[ROWS]).filling(ports::RENT, ports::RENT_UP) } else { write("up", ports::RENT_UP, form::RENT_UP) };
    let becomes = VerbDecl::write(BECOMES, form::RENT_STATE, form::RENT_STATE, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    let core_tells = VerbDecl::write(CORE_TELLS, form::UP_TOLD, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    let tell = VerbDecl::write(TELL, form::NOTHING, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]).calling(ports::RENT, ports::RENT_UP_TOLD).calling(ports::RENT, ports::RENT_REPORT);
    let cadence = Trigger::Every { period_ms: 30_000, first: None }.to_value();
    d.keys = vec![KeyDecl::new(TELL_EVERY, cadence.clone(), cadence, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![TELL], waits_cleared: Vec::new() })];
    d.jobs = vec![JobDecl::new(TELL, When::Setting(TELL_EVERY)).may_be_taken_again().under_power(TELL)];
    d.verbs = vec![sweep_shows, core_tells, tell, becomes, read("quote", ports::RENT_QUOTE, form::RENT_QUOTE_ASK, form::RENT_TERMS), up, down, read("look_up", ports::RENT_LOOK_UP, form::RENT_LOOK_UP, form::RENT_STATE)];
    d.ports_filled = vec![ports::RENT];
    d.grant_asked.powers = ["quote", "up", "down", "look_up", "tell"].into_iter().map(entry).collect();
    d.words.error_words = vec![UNREADABLE, DELETE_REFUSED, NO_ACCOUNT_HERE];
    (d.clone(), Provider { declaration: d, ends_box, word })
}

pub struct Provider {
    declaration: Declaration,
    ends_box: bool,
    word: Option<bool>,
}

fn read<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let unreadable = || Refusal::new(UNREADABLE, "the request does not read as the port's form");
    postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())
}

fn answer<T: Serialize>(value: &T) -> Answer {
    Answer { output: postcard::to_allocvec(value).expect("plain data"), ..Answer::default() }
}

impl CompiledBody for Provider {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let kept = |key: &RowKey| view.get(key).and_then(|row| row.read::<Asked>());
        // A fill for a box whose row stands outside the place it is judged at is refused before any read.
        let here = |key: &RowKey| match view.get(key) {
            Some(row) if !row.place.is_inside(&cx.place) => Err(Refusal::new(NO_ACCOUNT_HERE, "the provider has no account at the place this fill is judged at")),
            _ => Ok(()),
        };
        if name == &TELL {
            // The provider's own act: every word not handed on yet is handed to the offerer, at the box's place.
            let mut batch = Batch::new();
            for (key, row) in view.scan(&BOXES, &[]) {
                let (Some(asked), Some(id)) = (row.read::<Asked>(), Id::from_stored(&key)) else { continue };
                let Some(sent) = asked.word.filter(|_| !asked.handed_on) else { continue };
                let told = PortCall::new(ports::RENT, ports::RENT_UP_TOLD).filled_by(pack_gpu_jobs::PACK).at(row.place);
                let request = postcard::to_allocvec(&UpTold { key: id, sent, word: String::new(), not_confirmed: asked.doubt }).expect("plain data");
                if matches!(core.call_port(&told, &request, None), PortAnswer::Answered(_)) {
                    batch = batch.put(Draft::of(RowKey::by_id(BOXES, id), BOXES, row.place, &Asked { handed_on: true, ..asked }));
                }
            }
            // And what the sweep showed, when it was not handed on yet.
            for (key, row) in view.scan(&REPORTS, &[]) {
                let Some((report, false)) = row.read::<(RentReport, bool)>() else { continue };
                let shown = PortCall::new(ports::RENT, ports::RENT_REPORT).filled_by(pack_gpu_jobs::PACK).at(row.place);
                if matches!(core.call_port(&shown, &postcard::to_allocvec(&report).expect("plain data"), None), PortAnswer::Answered(_)) {
                    batch = batch.put(Draft::of(RowKey::new(REPORTS, key), REPORTS, row.place, &(report, true)));
                }
            }
            return Ok(Answer { batch, ..Answer::default() });
        }
        if name == &SWEEP_SHOWS {
            let report: RentReport = read(input)?;
            return Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(REPORTS, b"last".to_vec()), REPORTS, cx.place, &(report, false))), ..Answer::default() });
        }
        if name == &CORE_TELLS {
            let UpTold { key, sent, not_confirmed, .. } = read(input)?;
            let key = RowKey::by_id(BOXES, key);
            let Some(before) = kept(&key) else { return Err(Refusal::new(UNREADABLE, "the provider has no box under this key")) };
            let place = view.get(&key).map_or(cx.place, |row| row.place);
            return Ok(Answer { batch: Batch::new().put(Draft::of(key, BOXES, place, &Asked { word: Some(sent), doubt: not_confirmed, handed_on: false, ..before })), ..Answer::default() });
        }
        if name == &entry("quote") {
            let ask: RentQuoteAsk = read(input)?;
            let pick = |asked: String, own: &str| if asked.is_empty() { own.to_string() } else { asked };
            return Ok(answer(&RentTerms { class: pick(ask.class, "one-card"), region: pick(ask.region, "region-one"), rate: RATE, startup_ms: 60_000, teardown_ms: 30_000, rounding_ms: 1_000, provider_ends_box: self.ends_box, quoted_at: Moment(cx.at.0), kept_disk_rate: None }));
        }
        if name == &entry("up") {
            let up: RentUp = read(input)?;
            // The provider rents by the terms it is handed, and makes no box when its own price no longer gives them.
            let own_rate = if up.class == REPRICED { RATE + 1 } else { RATE };
            if up.terms.as_ref().is_some_and(|terms| terms.rate != own_rate) {
                return Ok(answer(&RentState::Refused { word: pack_gpu_jobs::words::RENT_TERMS_CHANGED }));
            }
            let key = RowKey::by_id(BOXES, up.key);
            let before = kept(&key).unwrap_or_default();
            let row = Draft::of(key, BOXES, cx.place, &Asked { ups: before.ups + 1, ends_at: up.ends_at.0, class: up.class, terms: up.terms, word: before.word.or(self.word), ..before });
            return Ok(Answer { batch: Batch::new().put(row), ..answer(&RentState::Asked) });
        }
        if name == &entry("down") {
            let down: RentDown = read(input)?;
            if down.resource.as_deref() == Some(KEPT_BY_THE_PROVIDER) {
                return Ok(answer(&RentState::Refused { word: DELETE_REFUSED }));
            }
            let key = RowKey::by_id(BOXES, down.key);
            here(&key)?;
            let before = kept(&key).unwrap_or_default();
            let row_resource = down.resource.clone();
            let row = Draft::of(key, BOXES, cx.place, &Asked { downs: before.downs + 1, down_told: down.up_told, down_resource: down.resource, ..before });
            let told = match row_resource.as_deref() {
                Some(DELETE_REFUSED_ONCE) if before.downs == 0 => RentState::Refused { word: DELETE_REFUSED },
                Some(DELETE_DOES_NOT_TAKE) => RentState::Asked,
                _ => RentState::Gone { billed_ms: None },
            };
            return Ok(Answer { batch: Batch::new().put(row), ..answer(&told) });
        }
        if name == &BECOMES {
            let Becomes { key, state } = read(input)?;
            let key = RowKey::by_id(BOXES, key);
            let Some(before) = kept(&key) else { return Err(Refusal::new(UNREADABLE, "the provider has no box under this key")) };
            let place = view.get(&key).map_or(cx.place, |row| row.place);
            return Ok(Answer { batch: Batch::new().put(Draft::of(key, BOXES, place, &Asked { told: Some(state.clone()), ..before })), ..answer(&state) });
        }
        let look: RentLookUp = read(input)?;
        here(&RowKey::by_id(BOXES, look.key))?;
        Ok(answer(&kept(&RowKey::by_id(BOXES, look.key)).map_or(RentState::NotThere, |asked| asked.told.unwrap_or(RentState::Asked))))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
