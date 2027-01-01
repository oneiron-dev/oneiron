//! Pin rows override shipped rules only at their own place. A missing rule masks
//! a shipped pin until another put. Narrower drops leave enclosing pins intact.

use crate::declaration::declaration;
use crate::forms::{
    Move, Pin, PinDropped, PinOn, PinPut, PinShown, Pins, PinsAsked, Preview, PreviewAsked, Rule,
};
use crate::pins::{self, PlacedPin};
use crate::policy::{self, Failed, Knobs, PolicyProgram};
use crate::tiers::{Tiers, spot_word};
use crate::{SHIPPED_POLICY, keys, kinds, naming, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::tier_of::{Asked, PAGE_MOST};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin as PackPin, read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PinRow {
    on: PinOn,
    rule: Option<Rule>,
}

struct Standing {
    placed: PlacedPin,
    shipped: bool,
}

#[derive(Clone, Debug)]
pub struct TiersBody {
    declaration: Declaration,
    pin: PackPin,
}

impl Default for TiersBody {
    fn default() -> TiersBody {
        TiersBody::new()
    }
}

impl TiersBody {
    pub fn new() -> TiersBody {
        let declaration = declaration();
        let pin = declaration.pin();
        TiersBody { declaration, pin }
    }

    fn args_of<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| {
            unreadable(&format!(
                "the arguments of {verb} do not read as its input form"
            ))
        })
    }
}

fn put(cx: &ActContext, view: &dyn View, pin: Pin) -> Result<Answer, Refusal> {
    let tiers = tiers_of(cx);
    let tier = match &pin.rule {
        Rule::At(tier) | Rule::AtLeast(tier) | Rule::Never(tier) => tier,
    };
    if tiers.get(tier).is_none() {
        return Err(Refusal::new(
            words::NO_SUCH_TIER,
            format!(
                "the tier {tier:?} is not one of storage.tiers ({})",
                tiers.names().join(", ")
            ),
        ));
    }
    let (key, prior) = current_pin(view, &cx.place, &pin.on);
    let replaced = prior.map(|pin| pin.was);
    let row = PinRow {
        on: pin.on,
        rule: Some(pin.rule),
    };
    let batch = Batch::new().put(draft(key, cx, &row)?);
    Ok(Answer {
        output: encoded(&PinPut { replaced }),
        batch,
        ..Answer::default()
    })
}

fn take_out(cx: &ActContext, view: &dyn View, on: PinOn) -> Result<Answer, Refusal> {
    let (key, prior) = current_pin(view, &cx.place, &on);
    let dropped =
        prior.ok_or_else(|| Refusal::new(words::NO_PIN, "no pin stands on that subject"))?;
    let batch = if cx.place == pins::vault_place() && pins::is_shipped(&on) {
        Batch::new().put(draft(key, cx, &PinRow { on, rule: None })?)
    } else {
        Batch::new().delete(key)
    };
    Ok(Answer {
        output: encoded(&dropped),
        batch,
        ..Answer::default()
    })
}

fn current_pin(view: &dyn View, place: &Place, on: &PinOn) -> (RowKey, Option<PinDropped>) {
    let key = row_key(place, on);
    let prior = match view
        .get(&key)
        .and_then(|row| row.read_in_form::<PinRow>().ok())
    {
        Some(row) => row.rule.map(|was| PinDropped {
            was,
            shipped: false,
        }),
        None if *place == pins::vault_place() => {
            pins::shipped_rule(on).map(|was| PinDropped { was, shipped: true })
        }
        None => None,
    };
    (key, prior)
}

fn show_pins(cx: &ActContext, view: &dyn View) -> Answer {
    let pins = standing_at(view, &cx.place)
        .into_iter()
        .map(|s| PinShown {
            pin: s.placed.pin,
            shipped: s.shipped,
        })
        .collect();
    Answer {
        output: encoded(&Pins { pins }),
        ..Answer::default()
    }
}

// Preview reports a policy failure in its output; the mover must instead be refused.
fn plan(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    page: &Asked,
    policy: Option<String>,
    pins: &[PlacedPin],
) -> Result<Vec<Move>, Failed> {
    let tiers = tiers_of(cx);
    let knobs = knobs_of(cx);
    let program = match policy {
        Some(text) => PolicyProgram::Inline(text),
        None => policy_of(cx, view, core)?,
    };
    let input = policy::input(page, &tiers, knobs);
    let named = policy::run(core, &program, &input, page.things.len())?;
    let smallest = u64::try_from(knobs.smallest_bytes).unwrap_or(0);
    Ok(naming::moves(page, &tiers, pins, &named, smallest))
}

fn named_for(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    page: Asked,
) -> Result<Answer, Refusal> {
    fits(&page)?;
    let pins: Vec<_> = standing_all(view).map(|s| s.placed).collect();
    let moves = plan(cx, view, core, &page, None, &pins).map_err(|failed| failed.refusal())?;
    Ok(Answer {
        output: encoded(&naming::told(&moves)),
        ..Answer::default()
    })
}

fn preview(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    asked: PreviewAsked,
) -> Result<Answer, Refusal> {
    let PreviewAsked {
        page,
        policy: asked_policy,
        pins: asked_pins,
    } = asked;
    fits(&page)?;
    let standing: Vec<PlacedPin> = match asked_pins {
        Some(pins) => pins
            .into_iter()
            .map(|pin| PlacedPin {
                place: cx.place,
                pin,
            })
            .collect(),
        None => standing_at(view, &cx.place)
            .into_iter()
            .map(|s| s.placed)
            .collect(),
    };
    let preview = match plan(cx, view, core, &page, asked_policy, &standing) {
        Ok(moves) => {
            let frees = naming::frees(&page, &moves).map_err(|spot| {
                unreadable(&format!(
                    "departing bytes at {} exceed the preview's u64 limit",
                    spot_word(spot)
                ))
            })?;
            Preview {
                moves,
                frees,
                failed: None,
            }
        }
        Err(failed) => Preview {
            moves: Vec::new(),
            frees: Vec::new(),
            failed: Some(failed.0),
        },
    };
    Ok(Answer {
        output: encoded(&preview),
        ..Answer::default()
    })
}

impl CompiledBody for TiersBody {
    fn pin(&self) -> PackPin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &verbs::PIN_PUT {
            put(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::PIN_DROP {
            take_out(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::PINS {
            let PinsAsked {} = self.args_of(name, cx, input)?;
            Ok(show_pins(cx, view))
        } else if name == &verbs::TIER_FOR_THE_CORE {
            named_for(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::PREVIEW {
            preview(cx, view, core, self.args_of(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

// Public listing order is subject, then keeping place. Only a row at the
// vault place can replace a shipped pin.
fn standing_all(view: &dyn View) -> impl Iterator<Item = Standing> {
    let vault = pins::vault_place();
    let mut rules: BTreeMap<_, _> = pins::shipped()
        .into_iter()
        .map(|pin| ((pin.on, vault), (pin.rule, true)))
        .collect();
    for (_, row) in view.scan(&kinds::TABLE_PIN, &[]) {
        if row.kind != kinds::PIN {
            continue;
        }
        let Ok(pin) = row.read_in_form::<PinRow>() else {
            continue;
        };
        let key = (pin.on, row.place);
        if let Some(rule) = pin.rule {
            rules.insert(key, (rule, false));
        } else {
            rules.remove(&key);
        }
    }
    rules
        .into_iter()
        .map(|((on, place), (rule, shipped))| Standing {
            placed: PlacedPin {
                place,
                pin: Pin { on, rule },
            },
            shipped,
        })
}

// Of enclosing pins on the same subject only the narrowest can win. A pin
// covering just part of the requested place must stay visible alongside it.
fn standing_at(view: &dyn View, at: &Place) -> Vec<Standing> {
    let mut reaching: Vec<_> = standing_all(view)
        .filter(|s| pins::reaches(&s.placed, at))
        .collect();
    let mut enclosing = BTreeMap::new();
    for s in &reaching {
        if pins::within(at, &s.placed.place) {
            let rank = s.placed.place_rank();
            let best = enclosing.entry(s.placed.pin.on.clone()).or_insert(rank);
            *best = rank.max(*best);
        }
    }
    reaching.retain(|s| {
        !pins::within(at, &s.placed.place)
            || enclosing.get(&s.placed.pin.on) == Some(&s.placed.place_rank())
    });
    reaching
}

fn row_key(place: &Place, on: &PinOn) -> RowKey {
    let place = encoded(place);
    let subject = encoded(on);
    RowKey::new(
        kinds::TABLE_PIN,
        Id::of(purposes::PIN, &[place.as_slice(), subject.as_slice()])
            .to_stored()
            .to_vec(),
    )
}

fn draft(key: RowKey, cx: &ActContext, row: &PinRow) -> Result<Draft, Refusal> {
    Draft::in_form(key, kinds::PIN, cx.place, row).map_err(|_| unreadable("a pin's row"))
}

fn fits(page: &Asked) -> Result<(), Refusal> {
    if page.fits() {
        return Ok(());
    }
    Err(unreadable(&format!(
        "a page holds at most {PAGE_MOST} things and names each once; this one holds {}",
        page.things.len()
    )))
}

fn tiers_of(cx: &ActContext) -> Tiers {
    Tiers::in_force(cx.settings.get(&keys::TIERS))
}

fn int_of(cx: &ActContext, key: &Name, default: i64) -> i64 {
    cx.settings
        .get(key)
        .and_then(Value::as_int)
        .unwrap_or(default)
}

fn knobs_of(cx: &ActContext) -> Knobs {
    use crate::declaration::{COOL_AFTER_DAYS, EARLY_SHARE_PERCENT, SMALLEST_BYTES};
    Knobs {
        cool_after_days: int_of(cx, &keys::COOL_AFTER_DAYS, COOL_AFTER_DAYS),
        smallest_bytes: int_of(cx, &keys::SMALLEST_BYTES, SMALLEST_BYTES),
        early_share: int_of(cx, &keys::EARLY_SHARE, EARLY_SHARE_PERCENT),
    }
}

fn policy_of(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
) -> Result<PolicyProgram, Failed> {
    let raw = match cx.settings.get(&keys::POLICY) {
        None => "",
        Some(Value::Text(text)) => text.trim(),
        Some(_) => return Err(Failed(words::POLICY_FAILED)),
    };
    if raw.is_empty() {
        return Ok(PolicyProgram::Inline(SHIPPED_POLICY.to_owned()));
    }
    let id = hex::decode::<33>(raw)
        .and_then(|bytes| Id::from_stored(&bytes))
        .ok_or(Failed(words::POLICY_FAILED))?;
    let row = core
        .memory()
        .read_row(view, &record_key(RecordId(id)))
        .filter(|row| pins::within(&row.place, &cx.place) || pins::within(&cx.place, &row.place))
        .ok_or(Failed(words::POLICY_FAILED))?;
    let body = row
        .read::<RecordBody>()
        .ok_or(Failed(words::POLICY_FAILED))?;
    if body.text.trim().is_empty() {
        return Err(Failed(words::POLICY_FAILED));
    }
    // Code Mode can resolve ids only inside the call's place. For an enclosing
    // record, pass the text that was already authorized by the view.
    if row.place.is_inside(&cx.place) {
        Ok(PolicyProgram::Record(id))
    } else {
        Ok(PolicyProgram::Inline(body.text))
    }
}

fn encoded<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of the pack encodes")
}

fn unreadable(why: &str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, why.to_owned())
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("storage has no entry {name}"))
}
