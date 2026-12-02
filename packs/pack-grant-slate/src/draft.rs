// PORTED FROM crates/oneiron/src/connector_key/slate_draft.rs @ fc850abbb26
//! The drafter by rule. PORT of the old `connector_key/slate_draft.rs` (its rule rung; the model rungs wait for
//! `model-routing`): one row for each thing of the resolved description and one for elicitation, from the
//! description and from what the Owner answered before, counted by trait from the newest accepted slate of each
//! actor. A stricter mode is proposed when he chose it on at least `slate.rulings.min_actors` actors and in more
//! than half of his answers for that trait; "always allow" only with `slate.offer_never_ask` on and every trait of
//! the thing agreeing. Pure: no view, no clock.

use crate::forms::{DataClass, Description, Mode, RowAsk, SlateRow, Subject, Thing, Trait};
use std::collections::{BTreeMap, BTreeSet};

/// The Settings the drafter reads, as values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraftKeys {
    pub default_mode: Mode,
    pub offer_never_ask: bool,
    pub min_actors: u32,
    pub private_ceiling: DataClass,
}

impl Default for DraftKeys {
    fn default() -> Self {
        DraftKeys { default_mode: Mode::AskWhenUnsure, offer_never_ask: false, min_actors: 2, private_ceiling: DataClass::Public }
    }
}

/// The Owner's earlier answers: for each trait, on how many actors each mode was kept (`None`: the mode of its
/// class). Evidence for a proposal, never a widening on its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rulings {
    pub by_trait: BTreeMap<Trait, BTreeMap<Option<Mode>, u32>>,
}

/// The traits of a thing.
pub fn traits_of(thing: &Thing) -> BTreeSet<Trait> {
    let mut t = BTreeSet::new();
    for (on, tr) in [
        (thing.destroys, Trait::Destroys),
        (thing.spends, Trait::Spends),
        (thing.sends_outward, Trait::SendsOutward),
        (row_data_class(thing) == DataClass::Header, Trait::Header),
    ] {
        if on {
            t.insert(tr);
        }
    }
    if t.is_empty() {
        t.insert(Trait::Read);
    }
    match thing.data_class {
        DataClass::Personal => {
            t.insert(Trait::Personal);
        }
        DataClass::Secret => {
            t.insert(Trait::Secret);
        }
        DataClass::Public | DataClass::Header => {}
    }
    t
}

/// A parameter that reaches the wire as a header is its own data class.
pub fn row_data_class(thing: &Thing) -> DataClass {
    if thing.header_parameters.is_empty() { thing.data_class } else { DataClass::Header }
}

/// Irreversible or header-bearing: the row keeps the mode of its class.
pub fn keeps_class_mode(thing: &Thing) -> bool {
    thing.destroys || thing.spends || thing.sends_outward || row_data_class(thing) == DataClass::Header
}

fn label(t: Trait) -> &'static str {
    match t {
        Trait::Read => "read-only things",
        Trait::Destroys => "destructive things",
        Trait::Spends => "paying things",
        Trait::SendsOutward => "outward-sending things",
        Trait::Header => "header-bearing things",
        Trait::Elicitation => "elicitation",
        Trait::Personal => "things reaching personal data",
        Trait::Secret => "things reaching secret data",
    }
}

fn named(m: Mode) -> &'static str {
    match m {
        Mode::AlwaysAllow => "always allow",
        Mode::AskWhenUnsure => "ask when unsure",
        Mode::AlwaysAsk => "always ask",
        Mode::NeverAllow => "never allow",
    }
}

impl Rulings {
    /// Counts the rows of accepted slates: each slate is the newest accepted one of its actor, and counts once per
    /// trait and mode.
    pub fn count<'a>(accepted: impl IntoIterator<Item = (&'a Description, &'a [SlateRow])>) -> Rulings {
        let mut r = Rulings::default();
        for (description, rows) in accepted {
            let things: BTreeMap<&str, &Thing> = description.things.iter().map(|t| (t.name.as_str(), t)).collect();
            let mut seen = BTreeSet::new();
            for row in rows {
                let traits = match &row.subject {
                    Subject::Elicitation => BTreeSet::from([Trait::Elicitation]),
                    Subject::Thing(name) => match things.get(name.as_str()) {
                        Some(thing) => traits_of(thing),
                        None => continue,
                    },
                };
                for t in traits {
                    seen.insert((t, row.mode));
                }
            }
            for (t, mode) in seen {
                *r.by_trait.entry(t).or_default().entry(mode).or_default() += 1;
            }
        }
        r
    }

    /// The strictest mode the answers show he wants for these traits, with the line that says why.
    fn stricter(&self, traits: &BTreeSet<Trait>, min_actors: u32) -> Option<(Mode, String)> {
        let mut best: Option<(Mode, String)> = None;
        for &t in traits {
            let Some(counts) = self.by_trait.get(&t) else { continue };
            let count = |m: Option<Mode>| counts.get(&m).copied().unwrap_or(0);
            let ask = count(Some(Mode::AlwaysAsk));
            let never = count(Some(Mode::NeverAllow));
            let strict = ask + never;
            let total: u32 = counts.values().sum();
            if strict < min_actors || strict * 2 <= total {
                continue;
            }
            let (mode, n) = if never > ask { (Mode::NeverAllow, never) } else { (Mode::AlwaysAsk, ask) };
            if best.as_ref().is_none_or(|(held, _)| mode > *held) {
                best = Some((mode, format!("you chose {} for {} on {n} of {total} actors", named(mode), label(t))));
            }
        }
        best
    }

    /// "Always allow" when he chose it for every trait of the thing, on `min_actors` actors or more and in more than
    /// half of his answers for that trait. A trait he never answered keeps the rule's row.
    fn always_allow(&self, traits: &BTreeSet<Trait>, min_actors: u32) -> Option<(Mode, String)> {
        let mut weakest: Option<(u32, u32, Trait)> = None;
        for &t in traits {
            let counts = self.by_trait.get(&t)?;
            let total: u32 = counts.values().sum();
            let allow = counts.get(&Some(Mode::AlwaysAllow)).copied().unwrap_or(0);
            if allow < min_actors || allow * 2 <= total {
                return None;
            }
            if weakest.is_none_or(|(held, of, _)| u64::from(allow) * u64::from(of) < u64::from(held) * u64::from(total)) {
                weakest = Some((allow, total, t));
            }
        }
        let (allow, total, t) = weakest?;
        Some((Mode::AlwaysAllow, format!("you chose always allow for {} on {allow} of {total} actors", label(t))))
    }

    /// The proposal for one row's traits: his stricter choice, else (with the key on) his "always allow".
    fn proposal(&self, traits: &BTreeSet<Trait>, keys: &DraftKeys) -> Option<(Mode, String)> {
        self.stricter(traits, keys.min_actors)
            .or_else(|| if keys.offer_never_ask { self.always_allow(traits, keys.min_actors) } else { None })
    }
}

impl DraftKeys {
    /// The mode proposed where no rule says more. "Always allow" there is "never ask" all the same: with
    /// `slate.offer_never_ask` off, a value of the normal key `slate.default_mode` does not open it.
    fn fallback(&self) -> Mode {
        if self.default_mode == Mode::AlwaysAllow && !self.offer_never_ask { Mode::AskWhenUnsure } else { self.default_mode }
    }
}

/// The reason stored with a row that the Owner's earlier answers shaped. The line that restates them (which mode,
/// on how many actors) is never stored: a slate's words are a record that Memory's readers read. [`why_now`] works
/// it out at a read under `slate.read`.
pub const BY_EARLIER_ANSWERS: &str = "your earlier answers for things like this";

/// The line that says which of his earlier answers shape a row about `subject` today, if any still do.
pub fn why_now(description: &Description, subject: &Subject, rulings: &Rulings, keys: &DraftKeys) -> Option<String> {
    let traits = match subject {
        Subject::Elicitation => BTreeSet::from([Trait::Elicitation]),
        Subject::Thing(name) => traits_of(description.things.iter().find(|t| &t.name == name)?),
    };
    rulings.proposal(&traits, keys).map(|(_, why)| why)
}

/// The row of one thing by rule.
pub fn thing_row(thing: &Thing, rulings: &Rulings, keys: &DraftKeys) -> SlateRow {
    let (mode, reason) = match rulings.proposal(&traits_of(thing), keys) {
        Some((m, _)) => (Some(m), BY_EARLIER_ANSWERS.into()),
        None if keeps_class_mode(thing) => (None, "the mode of its class: an irreversible or header-bearing call keeps its ask".into()),
        None => (Some(keys.fallback()), format!("{}: a scoped read", named(keys.fallback()))),
    };
    // A row about a private class of data starts at the ceiling.
    let shown = match thing.data_class {
        DataClass::Personal | DataClass::Secret => keys.private_ceiling.min(thing.data_class),
        _ => row_data_class(thing),
    };
    let admitted_shape = thing.admitted_by_hand.then_some(thing.shape);
    SlateRow { subject: Subject::Thing(thing.name.clone()), mode, shown, reason, changed_by_owner: false, admitted_shape, ask: RowAsk::New }
}

/// The elicitation row: by rule only, never a model's.
pub fn elicitation_row(rulings: &Rulings, keys: &DraftKeys) -> SlateRow {
    let (mode, reason) = rulings
        .proposal(&BTreeSet::from([Trait::Elicitation]), keys)
        .map(|(m, _)| (Some(m), BY_EARLIER_ANSWERS.into()))
        .unwrap_or((Some(keys.fallback()), format!("{}: each answer meets the verdict of its call", named(keys.fallback()))));
    SlateRow { subject: Subject::Elicitation, mode, shown: DataClass::Personal.min(keys.private_ceiling), reason, changed_by_owner: false, admitted_shape: None, ask: RowAsk::New }
}

/// The whole draft: one row for each thing, in the description's order, and the elicitation row.
pub fn draft(description: &Description, rulings: &Rulings, keys: &DraftKeys) -> Vec<SlateRow> {
    let mut rows: Vec<SlateRow> = description.things.iter().map(|t| thing_row(t, rulings, keys)).collect();
    if description.elicitation {
        rows.push(elicitation_row(rulings, keys));
    }
    rows
}
