//! The body: select, clear, the intent, the regeneration, the reads and the filler of `lens.live`.
//!
//! A slot's state is the set of its rows (PORT of the old `activation.rs`: one checked transaction that replaced a
//! slot row becomes rows that are not changed): the live version is the newest selection or clear by the core's
//! stamp; an offer is open until its version is selected. Rows hold ids and names, never a word of a lens.

use crate::compare::{compare, decide};
use crate::declaration::declaration;
use crate::forms::*;
use crate::{keys, kinds, lens, port, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The purpose of a slot's id: the pack and the view it names.
const SLOT_PURPOSE: Purpose = Purpose::new("lensadopt.slot");

/// The most bytes of a slot's view token this body takes in (a ceiling that keeps the process alive, not a
/// policy: lens' own `lens.token_max` is 128).
const VIEW_TOKEN_CEILING: usize = 4_096;

fn bounded(slot: &Slot) -> Result<(), Refusal> {
    if slot.view.len() > VIEW_TOKEN_CEILING {
        return Err(refused(words::INPUT_UNREADABLE, format!("a view token of {} bytes is over this pack's ceiling of {VIEW_TOKEN_CEILING}", slot.view.len())));
    }
    Ok(())
}

/// One row of a slot. It is never changed: the slot's state is the set of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SlotRow {
    pub slot: Slot,
    pub entry: SlotEntry,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum SlotEntry {
    Selected { version: Id, fingerprint: Id, replaces: Option<Id> },
    Cleared { replaces: Option<Id> },
    /// A regenerated version nobody selected yet, and the version it was compared with. Counts, not reads.
    Offered { version: Id, fingerprint: Id, against: Option<Id>, layout_only: bool },
    /// The entity of Memory's that holds the slot's intent.
    Intent { entity: Id },
}

/// The state the rows of one slot at one place give.
#[derive(Default)]
pub(crate) struct SlotState {
    pub live: Option<(Id, Id, Id)>,
    pub offers: Vec<(Id, Id, Option<Id>, Id)>,
    pub intent: Option<Id>,
}

pub(crate) fn slot_id(slot: &Slot) -> Id {
    Id::of(SLOT_PURPOSE, &[slot.pack.as_str().as_bytes(), slot.view.as_bytes()])
}

fn row_key(slot: &Slot, act: Id, tag: &str) -> RowKey {
    RowKey::new(kinds::SLOT, format!("{}/{}/{tag}", slot_id(slot).to_hex(), act.to_hex()))
}

/// The rows of a slot AT the call's place, in the order of the core's stamps (the moment, then the act's id).
fn rows_of(view: &dyn View, place: &Place, slot: &Slot) -> Vec<(Row, SlotRow)> {
    let prefix = format!("{}/", slot_id(slot).to_hex());
    let mut rows: Vec<(Row, SlotRow)> = view
        .scan(&kinds::SLOT, prefix.as_bytes())
        .into_iter()
        .filter(|(_, row)| &row.place == place)
        .filter_map(|(_, row)| row.read_in_form::<SlotRow>().ok().filter(|read| &read.slot == slot).map(|read| (row, read)))
        .collect();
    rows.sort_by(|(a, _), (b, _)| (a.stamp.when, a.stamp.basis).cmp(&(b.stamp.when, b.stamp.basis)));
    rows
}

pub(crate) fn fold(rows: &[(Row, SlotRow)]) -> SlotState {
    let mut state = SlotState::default();
    let mut selected = Vec::new();
    for (row, read) in rows {
        match &read.entry {
            SlotEntry::Selected { version, fingerprint, .. } => {
                state.live = Some((*version, *fingerprint, row.stamp.who));
                selected.push(*version);
            }
            SlotEntry::Cleared { .. } => state.live = None,
            SlotEntry::Offered { version, fingerprint, against, .. } => state.offers.push((*version, *fingerprint, *against, row.stamp.who)),
            SlotEntry::Intent { entity } => state.intent = Some(*entity),
        }
    }
    state.offers.retain(|(version, ..)| !selected.contains(version));
    state
}

fn refused(word: Name, text: impl Into<String>) -> Refusal {
    Refusal::new(word, text.into())
}

fn decode<T: DeserializeOwned>(bytes: &[u8], word: Name, what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| refused(word, format!("{what} does not read as its form")))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() })
}

/// An inner call that did not end in an answer at hand.
enum Inner {
    Held(HeldAct),
    Refused(Refusal),
}

impl From<Refusal> for Inner {
    fn from(refusal: Refusal) -> Inner {
        Inner::Refused(refusal)
    }
}

/// Calls a verb of `lens` (or this pack's) with its input frame, and reads its answer as `T`.
fn inner<T: DeserializeOwned>(core: &dyn CoreCalls, verb: &Name, place: Option<Place>, args: Vec<u8>) -> Result<T, Inner> {
    match core.call_verb(verb, &ActInput { place, args, ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => Ok(decode(&bytes, words::ANSWER_UNREADABLE, &format!("the answer of {verb}"))?),
        InnerCall::Held(held) => Err(Inner::Held(held)),
        InnerCall::DoneNotAtHand(why) => Err(Inner::Refused(refused(words::ANSWER_UNREADABLE, format!("{verb} was done and its answer is not at hand: {why:?}")))),
        InnerCall::Refused(refusal) => Err(Inner::Refused(refusal)),
    }
}

/// Ends the act on an inner call that did not answer: a held one waits, a refusal is the caller's.
fn settle(end: Inner) -> Result<Answer, Refusal> {
    match end {
        Inner::Held(held) => Ok(Answer::waiting_on(held)),
        Inner::Refused(refusal) => Err(refusal),
    }
}

/// A version of `lens` as this caller is shown it: its file and what `lens.check` answers of it.
fn checked_version(core: &dyn CoreCalls, version: Id) -> Result<(LensFile, Checked), Inner> {
    let exported: Exported = inner(core, &lens::EXPORT, None, encode(&VersionArgs { version }))?;
    let file = exported.file.ok_or_else(|| refused(words::NO_SUCH_VERSION, format!("the version {} has no file this caller is shown", version.to_hex())))?;
    let checked: Checked = inner(core, &lens::CHECK, None, encode(&file))?;
    Ok((file, checked))
}

pub struct LensAdoptionBody(Declaration);

impl LensAdoptionBody {
    pub fn new() -> LensAdoptionBody {
        LensAdoptionBody(declaration())
    }

    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || self.0.keys.iter().find(|decl| &decl.name == key).map(|decl| decl.default.clone());
        cx.settings.get(key).cloned().or_else(declared).expect("a key the body reads is a key the pack declares")
    }

    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).expect("a declared verb");
        decode(&read_input(verb, &cx.place, input)?.args, words::INPUT_UNREADABLE, "the input")
    }

    fn slot_row(&self, cx: &ActContext, slot: &Slot, tag: &str, entry: SlotEntry) -> Result<Draft, Refusal> {
        bounded(slot)?;
        let row = SlotRow { slot: slot.clone(), entry };
        Draft::in_form(row_key(slot, cx.act, tag), kinds::SLOT, cx.place, &row).map_err(|_| refused(words::INPUT_UNREADABLE, "the slot row"))
    }

    /// `lensadopt.select`: the exact version, by its id and fingerprint, over the version the caller expects to
    /// replace. The version stays in `lens` whatever is selected after it.
    fn select(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, a: SelectArgs) -> Result<Answer, Refusal> {
        let state = fold(&rows_of(view, &cx.place, &a.slot));
        let live = state.live.map(|(version, ..)| version);
        if live != a.replaces {
            return Err(refused(words::NOT_EXPECTED, "the slot's live version is not the one this selection replaces"));
        }
        let (file, checked) = match checked_version(core, a.version) {
            Ok(found) => found,
            Err(end) => return settle(end),
        };
        if checked.fingerprint != a.fingerprint || file.slot != a.slot {
            return Err(refused(words::NO_SUCH_VERSION, "the version's fingerprint or slot is another than the one named"));
        }
        // G83: until the context names the run a call comes from, the proposer is the person whose act offered it.
        let own = state.offers.iter().any(|(version, .., proposer)| *version == a.version && *proposer == cx.actor.id);
        if own && self.setting(cx, &keys::SELECT_OWN_PROPOSAL) != Value::Bool(true) {
            return Err(refused(words::OWN_PROPOSAL, format!("the proposer of a version selects it only with {} on", keys::SELECT_OWN_PROPOSAL)));
        }
        let entry = SlotEntry::Selected { version: a.version, fingerprint: a.fingerprint, replaces: a.replaces };
        let draft = self.slot_row(cx, &a.slot, "select", entry)?;
        done(&SlotWritten { row: cx.act, live: Some(a.version) }, Batch::new().put(draft))
    }

    fn clear(&self, cx: &ActContext, view: &dyn View, a: ClearArgs) -> Result<Answer, Refusal> {
        let live = fold(&rows_of(view, &cx.place, &a.slot)).live.map(|(version, ..)| version);
        // The old `deactivate`: "that slot has no active lens" is refused, and so is another one than expected.
        if live.is_none() {
            return Err(refused(words::NOT_EXPECTED, "the slot has no live version to clear"));
        }
        if live != a.replaces {
            return Err(refused(words::NOT_EXPECTED, "the slot's live version is not the one this clear takes away"));
        }
        let draft = self.slot_row(cx, &a.slot, "clear", SlotEntry::Cleared { replaces: a.replaces })?;
        done(&SlotWritten { row: cx.act, live: None }, Batch::new().put(draft))
    }

    /// `lensadopt.intent.save`: one intent for each slot; its text is bounded and is the document of an entity, so an
    /// erase reaches it. The slot row names the entity by its id alone.
    fn intent_save(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, a: IntentArgs) -> Result<Answer, Refusal> {
        bounded(&a.slot)?;
        let max = match self.setting(cx, &keys::INTENT_TEXT_MAX) {
            Value::Int(max) => max,
            _ => crate::declaration::INTENT_TEXT_MAX,
        };
        if a.text.len() as i64 > max {
            return Err(refused(words::INTENT_TOO_LONG, format!("an intent of {} bytes is over {} ({max})", a.text.len(), keys::INTENT_TEXT_MAX)));
        }
        let kind = self.0.kinds.iter().find(|kind| kind.name == kinds::INTENT).expect("a declared kind");
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
        let origin = [b"lensadopt.intent/".as_slice(), slot_id(&a.slot).as_bytes()].concat();
        let new = NewEntity { origin, place: cx.place, label: a.slot.view.clone(), fields: Default::default(), level: level::PRIVATE, document: Some(a.text), source: Source::UserStated, written_from: Vec::new() };
        let (EntityId(entity), batch) = core.memory().put_entity(view, kind, &writer, new)?;
        let draft = self.slot_row(cx, &a.slot, "intent", SlotEntry::Intent { entity })?;
        done(&IntentSaved { intent: entity }, batch.put(draft))
    }

    /// `lensadopt.regen` (REWRITE of the old `regen.rs` over the decision of `genui_regen.rs`): the generator writes a
    /// tree from the slot's intent; `lens.check` checks it; it is compared with the live version; `lens.propose` keeps
    /// it; and it is offered. A tree that does not check, or two versions that cannot be compared, keep nothing.
    fn regen(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, a: RegenArgs) -> Result<Answer, Refusal> {
        bounded(&a.slot)?;
        let filler = match self.setting(cx, &keys::GENERATOR_FILLER) {
            Value::Text(text) if !text.is_empty() => Name::parse(&text).map_err(|_| refused(words::NO_GENERATOR, format!("{} does not name a pack", keys::GENERATOR_FILLER)))?,
            _ => return Err(refused(words::NO_GENERATOR, format!("no pack fills the generator: set {}", keys::GENERATOR_FILLER))),
        };
        let state = fold(&rows_of(view, &cx.place, &a.slot));
        let intent = state.intent.and_then(|entity| core.memory().read_document(view, EntityId(entity)));
        let Some(intent) = intent else { return Err(refused(words::NO_INTENT, format!("no intent is saved for this slot: {} first", verbs::INTENT_SAVE))) };
        let last_good = match state.live.map(|(version, ..)| checked_version(core, version).map(|(_, checked)| (version, checked))).transpose() {
            Ok(found) => found,
            Err(end) => return settle(end),
        };
        let target_kit = last_good.as_ref().map(|(_, checked)| checked.kit_version);
        let read_verbs = last_good.as_ref().map(|(_, checked)| checked.reads.iter().map(|read| read.verb.clone()).collect()).unwrap_or_default();
        let request = GenerateRequest { slot: a.slot.clone(), intent: intent.clone(), kit_version: target_kit.unwrap_or_default(), read_verbs };
        let generated: Generated = match core.call_port(&PortCall::new(port::GENERATOR, port::GENERATE).filled_by(filler), &encode(&request), None) {
            PortAnswer::Answered(bytes) => decode(&bytes, words::ANSWER_UNREADABLE, "the generator's answer")?,
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            other => return Err(other.answered().err().unwrap_or_else(|| refused(words::ANSWER_UNREADABLE, "the generator's answer is not at hand"))),
        };
        let rolled_back = |phase| done(&Regenerated::RolledBack { phase }, Batch::new());
        if generated.tree.is_empty() {
            return rolled_back(RegenPhase::Compile);
        }
        let file = LensFile { slot: a.slot.clone(), tree: generated.tree, reads: generated.reads, actions: generated.actions, intent };
        let checked: Checked = match inner(core, &lens::CHECK, None, encode(&file)) {
            Ok(checked) => checked,
            Err(Inner::Held(held)) => return Ok(Answer::waiting_on(held)),
            Err(Inner::Refused(_)) => return rolled_back(RegenPhase::Validate),
        };
        let comparison = match decide(last_good.as_ref().map(|(_, checked)| checked), &checked, target_kit) {
            Ok(comparison) => comparison,
            Err(phase) => return rolled_back(phase),
        };
        let against = last_good.as_ref().map(|(version, _)| *version);
        if let (Comparison::Same, Some(version)) = (&comparison, against) {
            return done(&Regenerated::Unchanged { version }, Batch::new());
        }
        let proposed: Proposed = match inner(core, &lens::PROPOSE, Some(cx.place), encode(&file)) {
            Ok(proposed) => proposed,
            Err(end) => return settle(end),
        };
        let (layout_only, added, removed) = match &comparison {
            Comparison::ReadsChanged { added, removed } => (false, added.len() as u32, removed.len() as u32),
            _ => (true, 0, 0),
        };
        let offered = SlotEntry::Offered { version: proposed.version, fingerprint: proposed.fingerprint, against, layout_only };
        let batch = Batch::new().put(self.slot_row(cx, &a.slot, "offer", offered)?);
        let mut answer = Regenerated::Offered { version: proposed.version, layout_only, added, removed };
        // CHOICE[adopt-key]: with the key on, a layout-only version goes live in this act as the CALLER's own
        // selection, judged by the Gate as a call of `lensadopt.select`: the pack selects nothing by itself. A caller
        // who may not select leaves an offer.
        if layout_only && self.setting(cx, &keys::ADOPT_LAYOUT_ONLY) == Value::Bool(true) {
            let select = SelectArgs { slot: a.slot.clone(), version: proposed.version, fingerprint: proposed.fingerprint, replaces: against };
            match inner::<SlotWritten>(core, &verbs::SELECT, Some(cx.place), encode(&select)) {
                Ok(_) => answer = Regenerated::Adopted { version: proposed.version },
                Err(Inner::Held(held)) => return Ok(Answer::waiting_on(held)),
                Err(Inner::Refused(_)) => {}
            }
        }
        done(&answer, batch)
    }

    fn live(&self, cx: &ActContext, view: &dyn View, slot: &Slot) -> Live {
        let state = fold(&rows_of(view, &cx.place, slot));
        Live { version: state.live.map(|l| l.0), fingerprint: state.live.map(|l| l.1), selected_by: state.live.map(|l| l.2), stale: false }
    }

    fn offers(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, slot: &Slot) -> Result<Answer, Refusal> {
        let state = fold(&rows_of(view, &cx.place, slot));
        let mut offers = Vec::new();
        for (version, fingerprint, against, proposer) in state.offers {
            // An offer whose version this caller is not shown (withdrawn, or another place's) is not listed.
            let Ok((_, to)) = checked_version(core, version) else { continue };
            let comparison = match against.map(|against| checked_version(core, against)) {
                Some(Ok((_, from))) => compare(&from, &to).unwrap_or(Comparison::ReadsChanged { added: to.reads.clone(), removed: Vec::new() }),
                Some(Err(_)) | None => Comparison::ReadsChanged { added: to.reads.clone(), removed: Vec::new() },
            };
            offers.push(Offer { version, fingerprint, against, comparison, proposer });
        }
        done(&Offers { offers }, Batch::new())
    }

    fn compare_versions(&self, core: &dyn CoreCalls, a: CompareArgs) -> Result<Answer, Refusal> {
        let (from, to) = match (checked_version(core, a.from), checked_version(core, a.to)) {
            (Ok((_, from)), Ok((_, to))) => (from, to),
            (Err(end), _) | (_, Err(end)) => return settle(end),
        };
        let comparison = compare(&from, &to).map_err(|_| refused(words::NOT_COMPARABLE, "the two versions are of another kit or contract"))?;
        done(&Compared { comparison }, Batch::new())
    }
}

impl Default for LensAdoptionBody {
    fn default() -> Self {
        LensAdoptionBody::new()
    }
}

impl CompiledBody for LensAdoptionBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::SELECT => self.select(cx, view, core, self.args(name, cx, input)?),
            n if n == &verbs::CLEAR => self.clear(cx, view, self.args(name, cx, input)?),
            n if n == &verbs::INTENT_SAVE => self.intent_save(cx, view, core, self.args(name, cx, input)?),
            n if n == &verbs::REGEN => self.regen(cx, view, core, self.args(name, cx, input)?),
            n if n == &verbs::LIVE => done(&self.live(cx, view, &self.args::<SlotArgs>(name, cx, input)?.slot), Batch::new()),
            n if n == &verbs::OFFERS => self.offers(cx, view, core, &self.args::<SlotArgs>(name, cx, input)?.slot),
            n if n == &verbs::COMPARE => self.compare_versions(core, self.args(name, cx, input)?),
            n if n == &verbs::FILL_LENS_LIVE => {
                let LiveRequest { slot } = self.args(name, cx, input)?;
                done(&LiveAnswer { version: self.live(cx, view, &slot).version }, Batch::new())
            }
            _ => Err(refused(words::NO_SUCH_ENTRY, format!("the lens-adoption pack has no entry {name}"))),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(refused(words::NO_SUCH_ENTRY, format!("the lens-adoption pack has no hook {hook}")))
    }
}
