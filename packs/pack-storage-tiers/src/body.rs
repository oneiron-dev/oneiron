//! The compiled body of storage tiers. A body does not write: a write answers a batch the Gate applies.
//!
//! The pins in force are the shipped ones ([`crate::pins::shipped`]) and the rows of the pack's one table: a row on a
//! subject replaces the shipped pin there, and a row with no rule takes it out. The core's ask (`storage.where`,
//! the pack's own act) reads every row; a person's read and a dry run read those of the call's place.

use crate::declaration::declaration;
use crate::forms::{
    Pin, PinDropped, PinOn, PinPut, PinShown, Pins, PinsAsked, Preview, PreviewAsked, Rule,
};
use crate::policy::{self, Knobs};
use crate::tiers::Tiers;
use crate::{PACK, SHIPPED_POLICY, keys, kinds, naming, pins, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::tier_of::{Asked, PAGE_MOST};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin as PackPin, read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The row of one pin: its subject, and its rule. `None`: the shipped pin on that subject is taken out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PinRow {
    on: PinOn,
    rule: Option<Rule>,
}

/// The compiled body; it holds its own declaration.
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

    /// `storage.pin.put`: one pin on its subject, in place of the one there.
    fn put(&self, cx: &ActContext, view: &dyn View, pin: Pin) -> Result<Answer, Refusal> {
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
        let key = row_key(&pin.on);
        let replaced = match view
            .get(&key)
            .and_then(|row| row.read_in_form::<PinRow>().ok())
        {
            Some(row) => row.rule,
            None => pins::shipped()
                .into_iter()
                .find(|shipped| shipped.on == pin.on)
                .map(|shipped| shipped.rule),
        };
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

    /// `storage.pin.drop`: the pin on a subject taken out, a shipped one too.
    fn take_out(&self, cx: &ActContext, view: &dyn View, on: PinOn) -> Result<Answer, Refusal> {
        let key = row_key(&on);
        let row = view
            .get(&key)
            .and_then(|row| row.read_in_form::<PinRow>().ok());
        let shipped = pins::shipped().into_iter().find(|shipped| shipped.on == on);
        let (was, from_the_pack) = match (row.map(|row| row.rule), shipped) {
            (Some(Some(rule)), _) => (rule, false),
            (None, Some(shipped)) => (shipped.rule, true),
            (Some(None), _) | (None, None) => {
                return Err(Refusal::new(words::NO_PIN, "no pin stands on that subject"));
            }
        };
        let batch = if pins::is_shipped(&on) {
            Batch::new().put(draft(key, cx, &PinRow { on, rule: None })?)
        } else {
            Batch::new().delete(key)
        };
        Ok(Answer {
            output: encoded(&PinDropped {
                was,
                shipped: from_the_pack,
            }),
            batch,
            ..Answer::default()
        })
    }

    /// `storage.pins`: the pins in force at the call's place.
    fn pins(&self, cx: &ActContext, view: &dyn View) -> Answer {
        let rows = rows_of(cx, view);
        let shipped = pins::shipped()
            .into_iter()
            .filter(|pin| !rows.contains_key(&pin.on));
        let mut shown: Vec<PinShown> = shipped.map(|pin| PinShown { pin, shipped: true }).collect();
        let put = rows
            .into_iter()
            .filter_map(|(on, rule)| Some(Pin { on, rule: rule? }));
        shown.extend(put.map(|pin| PinShown {
            pin,
            shipped: false,
        }));
        shown.sort_by(|a, b| a.pin.on.cmp(&b.pin.on));
        Answer {
            output: encoded(&Pins { pins: shown }),
            ..Answer::default()
        }
    }

    /// `storage.where`: the entry of the core's port. The policy in force names a tier for the things it wants moved,
    /// the pins stand over it, and the core is told the pairs of each thing that is to be kept at others. A policy
    /// that fails or never ends names nothing, and the core is refused: nothing moves.
    fn named_for(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        page: Asked,
    ) -> Result<Answer, Refusal> {
        fits(&page)?;
        let tiers = tiers_of(cx);
        let standing = in_force(rows_of(cx, view));
        let code = policy_of(cx);
        let named = policy::run(
            core,
            &code,
            &policy::input(&page, &tiers, knobs_of(cx)),
            page.things.len(),
        )
        .map_err(|failed| failed.refusal())?;
        let moves = naming::moves(&page, &tiers, &standing, &named, smallest_of(cx));
        Ok(Answer {
            output: encoded(&naming::told(&moves)),
            ..Answer::default()
        })
    }

    /// `storage.preview`: a page run dry, with the policy and the pins asked or those in force. Nothing moves.
    fn preview(
        &self,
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
        let tiers = tiers_of(cx);
        let standing = asked_pins.unwrap_or_else(|| in_force(rows_of(cx, view)));
        let code = asked_policy.unwrap_or_else(|| policy_of(cx));
        let preview = match policy::run(
            core,
            &code,
            &policy::input(&page, &tiers, knobs_of(cx)),
            page.things.len(),
        ) {
            Ok(named) => {
                let moves = naming::moves(&page, &tiers, &standing, &named, smallest_of(cx));
                let frees = naming::frees(&page, &moves);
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
            self.put(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::PIN_DROP {
            self.take_out(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::PINS {
            let PinsAsked {} = self.args_of(name, cx, input)?;
            Ok(self.pins(cx, view))
        } else if name == &verbs::WHERE {
            self.named_for(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::PREVIEW {
            self.preview(cx, view, core, self.args_of(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    /// The pack declares no hook.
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

/// The pin rows of the place, by subject: those inside the call's place, or every one in the pack's own act (the
/// core's ask, which stands at the vault's own place).
fn rows_of(cx: &ActContext, view: &dyn View) -> BTreeMap<PinOn, Option<Rule>> {
    let own = cx.is_own_act_of(&PACK);
    let rows = view
        .scan(&kinds::TABLE_PIN, &[])
        .into_iter()
        .map(|(_, row)| row);
    let rows = rows.filter(|row| row.kind == kinds::PIN && (own || row.place.is_inside(&cx.place)));
    let rows = rows.filter_map(|row| row.read_in_form::<PinRow>().ok());
    rows.map(|row| (row.on, row.rule)).collect()
}

/// The pins in force: the shipped ones each row has not replaced or taken out, and those the rows put.
fn in_force(rows: BTreeMap<PinOn, Option<Rule>>) -> Vec<Pin> {
    let mut standing: Vec<Pin> = pins::shipped()
        .into_iter()
        .filter(|pin| !rows.contains_key(&pin.on))
        .collect();
    standing.extend(
        rows.into_iter()
            .filter_map(|(on, rule)| Some(Pin { on, rule: rule? })),
    );
    standing
}

/// The key of the pin on `on`: one pin a subject.
fn row_key(on: &PinOn) -> RowKey {
    let subject = encoded(on);
    RowKey::new(
        kinds::TABLE_PIN,
        Id::of(purposes::PIN, &[subject.as_slice()])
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

fn smallest_of(cx: &ActContext) -> u64 {
    u64::try_from(knobs_of(cx).smallest_bytes).unwrap_or(0)
}

/// The policy in force: the Owner's, or the shipped one where `storage.policy` is empty.
fn policy_of(cx: &ActContext) -> String {
    match cx.settings.get(&keys::POLICY).and_then(Value::as_text) {
        Some(code) if !code.trim().is_empty() => code.to_owned(),
        _ => SHIPPED_POLICY.to_owned(),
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
