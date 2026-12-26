//! The compiled body of storage tiers. A body does not write: a write answers a batch the Gate applies.
//!
//! Each pin row is keyed by its keeping place and subject, and reaches only things inside its keeping place (the
//! vault's place contains every place). The shipped pins ([`crate::pins::shipped`]) stand at the vault's place: a row
//! at the vault's place replaces or takes out (`rule: None`) a shipped pin, and a drop at a narrower place never takes
//! out a wider place's pin. `storage.pins` and `storage.preview` (with `pins: None`) read the pins that really hold at
//! the call's place, the vault place's among them: the same set `storage.tier_for_the_core` uses for things there.

use crate::declaration::declaration;
use crate::forms::{
    Pin, PinDropped, PinOn, PinPut, PinShown, Pins, PinsAsked, Preview, PreviewAsked, Rule,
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

/// The row of one pin: its subject, and its rule. `None`: the shipped pin on that subject is taken out (at the vault's
/// place only).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PinRow {
    on: PinOn,
    rule: Option<Rule>,
}

/// One standing pin in force: its keeping place, its pin, and whether the pack shipped it.
struct Standing {
    placed: PlacedPin,
    shipped: bool,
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

    /// `storage.pin.put`: one pin on its subject at the call's place, in place of the one kept there.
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
        let key = row_key(&cx.place, &pin.on);
        let replaced = match view
            .get(&key)
            .and_then(|row| row.read_in_form::<PinRow>().ok())
        {
            Some(row) => row.rule,
            None if cx.place == pins::vault_place() => pins::shipped()
                .into_iter()
                .find(|shipped| shipped.on == pin.on)
                .map(|shipped| shipped.rule),
            None => None,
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

    /// `storage.pin.drop`: the pin on a subject kept at the call's place taken out (a shipped one at the vault's
    /// place only). A drop at a narrower place never takes out a wider place's pin.
    fn take_out(&self, cx: &ActContext, view: &dyn View, on: PinOn) -> Result<Answer, Refusal> {
        let at_vault = cx.place == pins::vault_place();
        let key = row_key(&cx.place, &on);
        let row = view
            .get(&key)
            .and_then(|row| row.read_in_form::<PinRow>().ok());
        let shipped = at_vault
            .then(|| pins::shipped().into_iter().find(|shipped| shipped.on == on))
            .flatten();
        let (was, from_the_pack) = match (row.map(|row| row.rule), shipped) {
            (Some(Some(rule)), _) => (rule, false),
            (None, Some(shipped)) => (shipped.rule, true),
            (Some(None), _) | (None, None) => {
                return Err(Refusal::new(words::NO_PIN, "no pin stands on that subject"));
            }
        };
        let batch = if at_vault && pins::is_shipped(&on) {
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

    /// `storage.pins`: the pins that hold at the call's place, the vault place's and the shipped ones among them.
    fn pins(&self, cx: &ActContext, view: &dyn View) -> Answer {
        let mut standing = standing_at(&all_rows(view), &cx.place);
        standing.sort_by(|a, b| {
            a.placed
                .pin
                .on
                .cmp(&b.placed.pin.on)
                .then(a.placed.place.cmp(&b.placed.place))
        });
        let shown: Vec<PinShown> = standing
            .into_iter()
            .map(|s| PinShown {
                pin: s.placed.pin,
                shipped: s.shipped,
            })
            .collect();
        Answer {
            output: encoded(&Pins { pins: shown }),
            ..Answer::default()
        }
    }

    /// `storage.tier_for_the_core`: the entry of the core's port. The policy in force names a tier for the things it
    /// wants moved, the pins stand over it, and the core is told the pairs of each thing that is to be kept at others.
    /// A policy that fails or never ends names nothing, and the core is refused: nothing moves.
    fn named_for(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        page: Asked,
    ) -> Result<Answer, Refusal> {
        fits(&page)?;
        let tiers = tiers_of(cx);
        let standing: Vec<PlacedPin> = standing_all(&all_rows(view))
            .into_iter()
            .map(|s| s.placed)
            .collect();
        let program = policy_of(cx, view, core).map_err(|failed| failed.refusal())?;
        let named = policy::run(
            core,
            &program,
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

    /// `storage.preview`: a page run dry, with the policy and the pins asked or those in force at the call's place.
    /// Nothing moves.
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
        let standing: Vec<PlacedPin> = match asked_pins {
            Some(pins) => pins
                .into_iter()
                .map(|pin| PlacedPin {
                    place: cx.place,
                    pin,
                })
                .collect(),
            None => standing_at(&all_rows(view), &cx.place)
                .into_iter()
                .map(|s| s.placed)
                .collect(),
        };
        let program = match asked_policy {
            Some(code) => Ok(PolicyProgram::Inline(code)),
            None => policy_of(cx, view, core),
        };
        let preview = match program.and_then(|program| {
            policy::run(
                core,
                &program,
                &policy::input(&page, &tiers, knobs_of(cx)),
                page.things.len(),
            )
        }) {
            Ok(named) => {
                let moves = naming::moves(&page, &tiers, &standing, &named, smallest_of(cx));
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
        } else if name == &verbs::TIER_FOR_THE_CORE {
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

/// Every pin row in the pack's table, keyed by its keeping place and subject.
fn all_rows(view: &dyn View) -> BTreeMap<(Place, PinOn), Option<Rule>> {
    view.scan(&kinds::TABLE_PIN, &[])
        .into_iter()
        .map(|(_, row)| row)
        .filter(|row| row.kind == kinds::PIN)
        .filter_map(|row| {
            let place = row.place;
            let pin = row.read_in_form::<PinRow>().ok()?;
            Some(((place, pin.on), pin.rule))
        })
        .collect()
}

/// Every pin in force across the whole vault: shipped pins (at the vault's place) unless replaced or dropped at the
/// vault's place, plus every active pin row with its keeping place.
fn standing_all(rows: &BTreeMap<(Place, PinOn), Option<Rule>>) -> Vec<Standing> {
    let vault = pins::vault_place();
    let mut out: Vec<Standing> = pins::shipped()
        .into_iter()
        .filter(|pin| !rows.contains_key(&(vault, pin.on.clone())))
        .map(|pin| Standing {
            placed: PlacedPin { place: vault, pin },
            shipped: true,
        })
        .collect();
    for ((place, on), rule) in rows {
        if let Some(rule) = rule {
            out.push(Standing {
                placed: PlacedPin {
                    place: *place,
                    pin: Pin {
                        on: on.clone(),
                        rule: rule.clone(),
                    },
                },
                shipped: false,
            });
        }
    }
    out
}

/// The pins in force that reach `at` (those enclosing `at` — vault and shipped included — plus any kept inside `at`),
/// omitting pins that can match nothing inside `at` and wider enclosing pins shadowed on the same subject by a
/// narrower enclosing pin.
fn standing_at(rows: &BTreeMap<(Place, PinOn), Option<Rule>>, at: &Place) -> Vec<Standing> {
    let reaching: Vec<Standing> = standing_all(rows)
        .into_iter()
        .filter(|s| pins::reaches(&s.placed, at))
        .collect();
    let mut narrowest_enclosing: BTreeMap<PinOn, (u8, Place)> = BTreeMap::new();
    for s in &reaching {
        if pins::within(at, &s.placed.place) {
            let rank = (pins::place_narrowness(&s.placed.place), s.placed.place);
            narrowest_enclosing
                .entry(s.placed.pin.on.clone())
                .and_modify(|best| {
                    if rank > *best {
                        *best = rank;
                    }
                })
                .or_insert(rank);
        }
    }
    reaching
        .into_iter()
        .filter(|s| {
            if pins::within(at, &s.placed.place) {
                let rank = (pins::place_narrowness(&s.placed.place), s.placed.place);
                narrowest_enclosing.get(&s.placed.pin.on) == Some(&rank)
            } else {
                true
            }
        })
        .collect()
}

/// The key of the pin on `on` at `place`: one pin a subject at a place.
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

fn smallest_of(cx: &ActContext) -> u64 {
    u64::try_from(knobs_of(cx).smallest_bytes).unwrap_or(0)
}

/// The policy in force: the shipped one where `storage.policy` is empty, otherwise the kept `memory.record` whose hex
/// id `storage.policy` names. A name that is no id, reads no record, sits outside the call's place (other than at the
/// vault's place), does not read as a record, or holds empty text gives [`Failed`] (`storage.policy_failed`).
fn policy_of(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
) -> Result<PolicyProgram, Failed> {
    let raw = match cx.settings.get(&keys::POLICY) {
        None => return Ok(PolicyProgram::Inline(SHIPPED_POLICY.to_owned())),
        Some(Value::Text(text)) if text.trim().is_empty() => {
            return Ok(PolicyProgram::Inline(SHIPPED_POLICY.to_owned()));
        }
        Some(Value::Text(text)) => text.trim(),
        Some(_) => return Err(Failed(words::POLICY_FAILED)),
    };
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
    // Hand Code Mode the record id directly whenever its place sits inside `cx.place` (as the board does); when a
    // vault-place record is previewed from a narrower World, or a World's record is read by the core's vault-place
    // ask, this body has already read the record through `view` and hands its text on.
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
