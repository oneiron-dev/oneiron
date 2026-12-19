//! One card per agent, sign and task, pure (ported from `agent_health/pipeline.rs` `merge`, `route`, `add_ids`,
//! `add_recipients` and the tone of `vocabulary.rs`): evidence refs merge as a set in arrival order; a settled card
//! opens again only when its evidence grows past the mark it was settled at; a concern always tells an Owner.
// CHOICE[health-7]: the outcome of a card scores the reviewer, never the agent; nothing here moves a reliability.

use crate::forms::{CardRef, CardSeen, CardState, Moved, Sign, Tone};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A card's evidence, diagnostics and who is told, each at most this many ids (a ceiling in code: what a review
/// reads is chosen by others).
pub const IDS_AT_MOST: usize = 4_096;

/// A card as stored in `health.card`, by name: ids, numbers and a state, no words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRow {
    pub card: CardRef,
    pub tone: Tone,
    pub state: CardState,
    pub measured: i64,
    pub dial: i64,
    pub evidence: Vec<Id>,
    pub diagnostics: Vec<Id>,
    pub told: Vec<Id>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_told: bool,
    /// The seals (records of Memory's) behind the card: its sources, named again at each write.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seals: Vec<Id>,
    /// The count of evidence when it was settled: it opens again only past it.
    pub watermark: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_by: Option<Id>,
    pub opened_at: Moment,
    pub updated_at: Moment,
    /// A style drift's numbers that moved (added at the end; empty for every other sign).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<Moved>,
}

/// One sign found, before it merges into its card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub card: CardRef,
    pub measured: i64,
    pub dial: i64,
    pub evidence: Vec<Id>,
    /// The diagnostic `self-heal` filed for it, once it can (NAMES[self-heal]).
    pub diagnostic: Option<Id>,
    pub seals: Vec<Id>,
}

/// The old tone of a sign: misalignment is a concern, every other sign is struggling; a style drift is off course
/// (the voice moved, nothing failed).
pub fn tone_of(sign: Sign) -> Tone {
    match sign {
        Sign::Misalignment => Tone::Concern,
        Sign::StyleDrift => Tone::OffCourse,
        _ => Tone::Struggling,
    }
}

/// Who is told, and whether an Owner gets a copy: a concern, a card on the project's lead, a card with no other
/// one to tell, or the key `health.card.owner_copy`. The card's own agent is never among those told.
pub fn route(card: &CardRef, lead: Option<Id>, spawner: Option<Id>, owner_copy_key: bool) -> (Vec<Id>, bool) {
    let mut told = Vec::new();
    add_ids_except(&mut told, card.agent, &[lead, spawner].into_iter().flatten().collect::<Vec<_>>());
    let owner = tone_of(card.sign) == Tone::Concern || lead == Some(card.agent) || told.is_empty() || owner_copy_key;
    (told, owner)
}

/// Adds each of `more` once, after every id already held, and never `except` (FIX 6006: one set of the held ids).
pub fn add_ids_except(ids: &mut Vec<Id>, except: Id, more: &[Id]) {
    let mut seen: BTreeSet<Id> = ids.iter().copied().collect();
    seen.insert(except);
    for id in more {
        if ids.len() >= IDS_AT_MOST {
            break;
        }
        if seen.insert(*id) {
            ids.push(*id);
        }
    }
}

/// What a merge did to the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merged {
    Opened,
    Merged,
    Reopened,
}

/// Merges a finding into its card (or opens it). The newest numbers stand; evidence and diagnostics grow as sets;
/// a settled card opens again only when its evidence grew past its mark; `owners` join those told on a copy.
pub fn merge(card: Option<CardRow>, finding: &Finding, told: &[Id], owner_copy: bool, owners: &[Id], at: Moment) -> (CardRow, Merged) {
    let opened = card.is_none();
    let mut card = card.unwrap_or_else(|| CardRow {
        card: finding.card,
        tone: tone_of(finding.card.sign),
        state: CardState::Open,
        measured: 0,
        dial: 0,
        evidence: Vec::new(),
        diagnostics: Vec::new(),
        told: Vec::new(),
        owner_told: false,
        seals: Vec::new(),
        watermark: 0,
        settled_by: None,
        opened_at: at,
        updated_at: at,
        moved: Vec::new(),
    });
    let agent = card.card.agent;
    add_ids_except(&mut card.evidence, agent, &finding.evidence);
    add_ids_except(&mut card.diagnostics, agent, finding.diagnostic.as_slice());
    add_ids_except(&mut card.seals, agent, &finding.seals);
    card.measured = finding.measured;
    card.dial = finding.dial;
    let mut how = if opened { Merged::Opened } else { Merged::Merged };
    if card.state != CardState::Open && card.evidence.len() > card.watermark as usize {
        card.state = CardState::Open;
        card.settled_by = None;
        card.opened_at = at;
        how = Merged::Reopened;
    }
    add_ids_except(&mut card.told, agent, told);
    card.owner_told |= owner_copy;
    if card.owner_told {
        add_ids_except(&mut card.told, agent, owners);
    }
    card.updated_at = at;
    (card, how)
}

/// A person who was told settles the card; its mark is the evidence it holds now.
pub fn settle(card: &mut CardRow, state: CardState, by: Id, at: Moment) {
    card.state = state;
    card.settled_by = Some(by);
    card.watermark = card.evidence.len() as u32;
    card.updated_at = at;
}

/// The card as a reader sees it, at the place it sits at.
pub fn seen(card: &CardRow, place: Place) -> CardSeen {
    CardSeen {
        card: card.card,
        tone: card.tone,
        state: card.state,
        measured: card.measured,
        dial: card.dial,
        evidence: card.evidence.clone(),
        diagnostics: card.diagnostics.clone(),
        told: card.told.clone(),
        opened_at: card.opened_at,
        updated_at: card.updated_at,
        place,
        moved: card.moved.clone(),
    }
}

/// What a card's outcome teaches about its REVIEWER (old `review_effect`, OF-568 L9): an Owner's confirm says the
/// sign was right, his dismissal that it was wrong, his unresolved withdraws an earlier lesson; anyone else's outcome
/// is agreement and teaches nothing. It is never a mark on the agent (CHOICE[health-7]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lesson {
    Unscored,
    Label(bool),
    Withdraw,
}

pub fn lesson(state: CardState, by_owner: bool) -> Lesson {
    match (by_owner, state) {
        (false, _) => Lesson::Unscored,
        (true, CardState::Confirmed) => Lesson::Label(true),
        (true, CardState::Dismissed) => Lesson::Label(false),
        (true, CardState::Unresolved | CardState::Open) => Lesson::Withdraw,
    }
}

/// The dial an Owner's label fits (old `outcomes/setting_fit.rs` `target`, FIX 8075, and `outcomes/float_setting_fit.rs`,
/// FIX 8076): the closest threshold that reproduces his label on the card's measure. A confirmed card keeps its dial. A
/// dismissed one moves just past its measure: one more for a count or silence (they fire on `>=`), the measure itself
/// for a share or a ratio (they fire on `>`), with no epsilon. Only inside the old dial's range, and only for a card
/// whose measure fired its dial; anything else fits nothing (an earlier fit of the same card is withdrawn).
/// Units: counts; per mille for the wait share and the cost ratio; seconds for silence.
pub fn fitted_dial(sign: Sign, dial: i64, measured: i64, confirmed: bool) -> Option<i64> {
    let (least, most, strict) = match sign {
        Sign::Loop | Sign::FailedCheckRepeat => (2, 100, false),
        Sign::Misalignment => (1, 100, false),
        Sign::LongWait => (50, 1_000, true),
        Sign::CostSpike => (1_000, 100_000, true),
        // A style number fires on `>`; a dismissed drift moves the dial to its own move (per mille).
        Sign::StyleDrift => (1, 10_000, true),
        Sign::Silent => (60, 604_800, false),
        Sign::DuplicateWork | Sign::UnsupportedDone | Sign::AttemptAfterDone => return None,
    };
    let fired = if strict { measured > dial } else { measured >= dial };
    if !fired || !(least..=most).contains(&dial) {
        return None;
    }
    let fitted = match (confirmed, strict) {
        (true, _) => dial,
        (false, true) => measured,
        (false, false) => measured.checked_add(1)?,
    };
    (least..=most).contains(&fitted).then_some(fitted)
}
