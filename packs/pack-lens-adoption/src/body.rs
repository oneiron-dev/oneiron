// PORTED FROM crates/oneiron/src/lens/activation.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/lens/intent.rs @ fc850abbb26
//! The body: select, clear, the intent, the regeneration, the reads and the filler of `lens.live`.
//!
//! PORT of `crates/oneiron/src/lens/activation.rs` and `intent.rs`, REWRITE of `regen.rs` (the old repository).
//! A slot's state is the set of its rows (one checked transaction that replaced a slot row becomes rows that are
//! not changed): the live version is the newest selection or clear by the core's stamp; an offer is open until its
//! version is selected. Rows hold ids and names, never a word of a lens or of an intent: the prompt lives in the
//! intent's entity only, and a proposed file carries no copy of it.

use crate::compare::{compare, decide};
use crate::declaration::declaration;
use crate::forms::*;
use crate::{keys, kinds, lens, port, receipts, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The purpose of a slot's id: the pack and the view it names.
const SLOT_PURPOSE: Purpose = Purpose::new("lensadopt.slot");

/// The most bytes of a slot's view token this body takes in (a ceiling that keeps the process alive, not a
/// policy: lens' own `lens.token_max` is 128).
const VIEW_TOKEN_CEILING: usize = 4_096;

/// The most read verbs a regeneration's caller names (a ceiling that keeps the process alive, not a policy).
const READ_VERBS_CEILING: usize = 1_024;

fn bounded(slot: &Slot) -> Result<(), Refusal> {
    if slot.view.len() > VIEW_TOKEN_CEILING {
        return Err(Refusal::new(words::INPUT_UNREADABLE, format!("a view token of {} bytes is over this pack's ceiling of {VIEW_TOKEN_CEILING}", slot.view.len())));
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
    /// A regenerated version nobody selected yet, the version it was compared with, and the pack that filled the
    /// generator for it. Counts and names, not reads.
    Offered { version: Id, fingerprint: Id, against: Option<Id>, layout_only: bool, generator: Name },
    /// The pack that fills the generator for THIS slot (none: no new version is made). The newest such row holds;
    /// a saved intent never changes it.
    Generator { generator: Option<Name> },
}

/// The state the rows of one slot at one place give.
#[derive(Default)]
pub(crate) struct SlotState {
    pub live: Option<(Id, Id, Id)>,
    /// The open offers: the version, its fingerprint, the version it was compared with, the stored layout flag,
    /// who proposed it, and the pack that filled the generator for it.
    pub offers: Vec<(Id, Id, Option<Id>, bool, Id, Name)>,
    pub generator: Option<Name>,
    /// While a clear is the slot's newest selection or clear: the version it took away, and who cleared.
    pub cleared: Option<(Id, Id)>,
}

pub(crate) fn slot_id(slot: &Slot) -> Id {
    Id::of(SLOT_PURPOSE, &[slot.pack.as_str().as_bytes(), slot.view.as_bytes()])
}

/// The row that says who proposed a version: keyed by the version and the proposer, it holds the proposer's id and
/// nothing else, and it lasts whatever is selected afterwards.
fn proposer_key(version: Id, proposer: Id) -> RowKey {
    RowKey::new(kinds::PROPOSER, format!("{}/{}", version.to_hex(), proposer.to_hex()))
}

/// The row that links a slot to its intent: keyed by the intent's stored id, then `/` and the slot's id, and written
/// in the batch that puts the intent, so an erase or a delete of the intent takes it (the guide's part 3, "rows that
/// go with an erase"). It holds the slot and the intent's id, no word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IntentLink {
    pub slot: Slot,
    pub intent: Id,
}

fn intent_link_key(intent: Id, slot: &Slot) -> RowKey {
    RowKey::new(kinds::INTENT_LINK, [intent.to_stored().as_slice(), b"/", slot_id(slot).to_hex().as_bytes()].concat())
}

/// The intent of a slot AT the call's place: one origin for each slot and place, so one entity (the first by its key).
/// BOUND: one scan of every link in the vault, once per regeneration. The link's key starts with the intent's id, and
/// that id is the core's rule of kind and origin, which `core-pack-api` does not give; a save reads its link by key.
fn intent_of(view: &dyn View, place: &Place, slot: &Slot) -> Option<Id> {
    let links = view.scan(&kinds::INTENT_LINK, b"").into_iter().filter(|(_, row)| &row.place == place);
    links.filter_map(|(_, row)| row.read_in_form::<IntentLink>().ok()).find(|link| &link.slot == slot).map(|link| link.intent)
}

/// A small fixed tree of lens' closed set (one section, no read): what `lens.check` is asked of a slot with no live
/// version, to learn the installed pair before the generator is called. Its own pair is the one lens' shipped file has.
const PAIR_PROBE_TREE: &str = r#"{"kit_version":3,"apps_contract_version":1,"root":{"id":"root","atom":{"kind":"dossier_section","props":{"title":"Views","lines":[]}},"fallbackText":"Views","bindings":[],"$bind":[],"children":[]}}"#;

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
    let mut selected = BTreeSet::new();
    for (row, read) in rows {
        match &read.entry {
            SlotEntry::Selected { version, fingerprint, .. } => {
                (state.live, state.cleared) = (Some((*version, *fingerprint, row.stamp.who)), None);
                selected.insert(*version);
            }
            SlotEntry::Cleared { replaces } => (state.live, state.cleared) = (None, replaces.map(|version| (version, row.stamp.who))),
            SlotEntry::Offered { version, fingerprint, against, layout_only, generator } => {
                state.offers.push((*version, *fingerprint, *against, *layout_only, row.stamp.who, generator.clone()))
            }
            SlotEntry::Generator { generator } => state.generator = generator.clone(),
        }
    }
    state.offers.retain(|(version, ..)| !selected.contains(version));
    state
}

fn decode<T: DeserializeOwned>(bytes: &[u8], word: Name, what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| Refusal::new(word, format!("{what} does not read as its form")))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() })
}

/// A done write whose receipt ends in a word of this pack.
fn done_as<T: Serialize>(word: Name, output: &T, batch: Batch) -> Result<Answer, Refusal> {
    done(output, batch).map(|answer| answer.ending_in(word))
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
        InnerCall::DoneNotAtHand(why) => Err(Inner::Refused(Refusal::new(words::ANSWER_UNREADABLE, format!("{verb} was done and its answer is not at hand: {why:?}")))),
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

/// A version of `lens` as this caller is shown it: its file (without the intent it was compiled from), what
/// `lens.check` answers of it, and its proposer as lens publishes it.
fn checked_version(core: &dyn CoreCalls, version: Id) -> Result<(LensFile, Checked, Option<Id>), Inner> {
    let exported: Exported = inner(core, &lens::EXPORT, None, encode(&ExportArgs { version, with_intent: false }))?;
    let file = exported.file.ok_or_else(|| Refusal::new(words::NO_SUCH_VERSION, format!("the version {} has no file this caller is shown", version.to_hex())))?;
    let checked: Checked = inner(core, &lens::CHECK, None, encode(&file))?;
    Ok((file, checked, exported.proposer))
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
        Draft::in_form(row_key(slot, cx.act, tag), kinds::SLOT, cx.place, &row).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the slot row"))
    }

    /// `lensadopt.select`: the exact version, by its id and fingerprint, over the version the caller expects to
    /// replace. The version stays in `lens` whatever is selected after it.
    fn select(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, a: SelectArgs) -> Result<Answer, Refusal> {
        let state = fold(&rows_of(view, &cx.place, &a.slot));
        if state.live.map(|(version, ..)| version) != a.replaces {
            return Err(Refusal::new(words::NOT_EXPECTED, "the slot's live version is not the one this selection replaces"));
        }
        let (file, checked, lens_proposer) = match checked_version(core, a.version) {
            Ok(found) => found,
            Err(end) => return settle(end),
        };
        if checked.fingerprint != a.fingerprint || file.slot != a.slot {
            return Err(Refusal::new(words::NO_SUCH_VERSION, "the version's fingerprint or slot is another than the one named"));
        }
        // The old `refuse_own_lineage`: who proposed a version is the writer `lens` publishes for it (the Gate
        // proved them for the act that proposed) and every row that lasts of a regeneration that proposed it,
        // never an open offer. A version with neither is refused for everyone (fail closed). G83: until the
        // context names the run, the proposer is the person whose act proposed.
        let mut proposers: Vec<Id> = view.scan(&kinds::PROPOSER, format!("{}/", a.version.to_hex()).as_bytes()).into_iter().filter_map(|(_, row)| row.read()).collect();
        proposers.extend(lens_proposer);
        let own = proposers.contains(&cx.actor.id);
        // The undo of a clear: the one who cleared puts back EXACTLY the version their clear took away, while that
        // clear is the slot's newest selection or clear. The version had passed this guard when it went live.
        let puts_back = state.cleared == Some((a.version, cx.actor.id));
        if !puts_back && (own || proposers.is_empty()) && self.setting(cx, &keys::SELECT_OWN_PROPOSAL) != Value::Bool(true) {
            // CHOICE[adopt-key] (ADOPT-TWO-WAYS, the lead's ruling): with the key on, the proposer's own version passes
            // when it is LAYOUT-ONLY against the version live NOW, compared again here: no flag stored at the proposal
            // is trusted (the guide's mistake 9). A slot with no live version has nothing to be layout-only against.
            // The key is read first: with it off the act can only be refused, so the live version is not exported
            // and checked again (no inner call spent, and no held export waited on for a refusal).
            let adopt = self.setting(cx, &keys::ADOPT_LAYOUT_ONLY) == Value::Bool(true);
            let live_now = match state.live.filter(|_| own && adopt).map(|(version, ..)| checked_version(core, version)).transpose() {
                Ok(found) => found,
                Err(end) => return settle(end),
            };
            let layout_only = live_now.is_some_and(|(live, live_checked, _)| {
                matches!(decide(Some((&live.actions, &live_checked)), (&file.actions, &checked)), Ok(Comparison::LayoutOnly | Comparison::Same))
            });
            if !(own && layout_only) {
                let also = if own && !adopt && state.live.is_some() {
                    format!(", or with {} on when this version is layout-only against the live one", keys::ADOPT_LAYOUT_ONLY)
                } else {
                    String::new()
                };
                return Err(Refusal::new(words::OWN_PROPOSAL, format!("the proposer of a version (or anyone, of a version whose proposer is not known) selects it only with {} on{also}", keys::SELECT_OWN_PROPOSAL)));
            }
        }
        let entry = SlotEntry::Selected { version: a.version, fingerprint: a.fingerprint, replaces: a.replaces };
        let draft = self.slot_row(cx, &a.slot, "select", entry)?;
        done_as(receipts::SELECTED, &SlotWritten { row: cx.act, live: Some(a.version) }, Batch::new().put(draft))
    }

    fn clear(&self, cx: &ActContext, view: &dyn View, a: ClearArgs) -> Result<Answer, Refusal> {
        let live = fold(&rows_of(view, &cx.place, &a.slot)).live.map(|(version, ..)| version);
        // The old `deactivate`: "that slot has no active lens" is refused, and so is another one than expected.
        if live.is_none() {
            return Err(Refusal::new(words::NOT_EXPECTED, "the slot has no live version to clear"));
        }
        if live != a.replaces {
            return Err(Refusal::new(words::NOT_EXPECTED, "the slot's live version is not the one this clear takes away"));
        }
        let draft = self.slot_row(cx, &a.slot, "clear", SlotEntry::Cleared { replaces: a.replaces })?;
        done_as(receipts::CLEARED, &SlotWritten { row: cx.act, live: None }, Batch::new().put(draft))
    }

    /// `lensadopt.generator.set`: the pack that fills the generator for this slot at this place, or none.
    fn generator_set(&self, cx: &ActContext, view: &dyn View, a: GeneratorArgs) -> Result<Answer, Refusal> {
        let state = fold(&rows_of(view, &cx.place, &a.slot));
        let live = state.live.map(|(version, ..)| version);
        // A set to the value that holds writes no row.
        if state.generator == a.generator {
            return done(&SlotWritten { row: cx.act, live }, Batch::new());
        }
        let draft = self.slot_row(cx, &a.slot, "generator", SlotEntry::Generator { generator: a.generator })?;
        done(&SlotWritten { row: cx.act, live }, Batch::new().put(draft))
    }

    /// `lensadopt.intent.save`: one intent for each slot AT each place; its text holds a word, and is the
    /// document of an entity, so an erase reaches it. The slot's link names the entity by its id alone, keyed under it.
    fn intent_save(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, a: IntentArgs) -> Result<Answer, Refusal> {
        bounded(&a.slot)?;
        // The old `intent.rs`: an empty or whitespace-only prompt is refused, and one over the bound.
        if a.text.trim().is_empty() {
            return Err(Refusal::new(words::INTENT_EMPTY, "an intent with no word in it is not saved"));
        }
        let set = self.setting(cx, &keys::INTENT_TEXT_MAX);
        let max = set
            .as_int()
            .and_then(|max| usize::try_from(max).ok())
            .unwrap_or(0);
        if set != Value::Absent && a.text.len() > max {
            return Err(Refusal::new(words::INTENT_TOO_LONG, format!("an intent of {} bytes is over {} ({max})", a.text.len(), keys::INTENT_TEXT_MAX)));
        }
        let kind = self.0.kinds.iter().find(|kind| kind.name == kinds::INTENT).expect("a declared kind");
        // The proved writer: a person's words are stated by them, an agent's are generated, a machine's come from
        // outside.
        let proved = core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Human });
        let source = match proved.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let writer = WriteContext { writer: proved, at: cx.at };
        // The origin names the slot AND the place: the same view at two places keeps two texts.
        let origin = [b"lensadopt.intent/".as_slice(), slot_id(&a.slot).as_bytes(), &encode(&cx.place)].concat();
        let new = NewEntity { origin, place: cx.place, label: a.slot.view.clone(), fields: Default::default(), level: level::PRIVATE, document: Some(a.text), source, written_from: Vec::new() };
        let (EntityId(entity), batch) = core.memory().put_entity(view, kind, &writer, new)?;
        // A save of the entity the slot already names writes no link again: its link is read by its exact key.
        if view.get(&intent_link_key(entity, &a.slot)).is_some() {
            return done(&IntentSaved { intent: entity }, batch);
        }
        let link = IntentLink { slot: a.slot.clone(), intent: entity };
        let link = Draft::in_form(intent_link_key(entity, &a.slot), kinds::INTENT_LINK, cx.place, &link).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the intent's link"))?;
        done(&IntentSaved { intent: entity }, batch.put(link))
    }

    /// `lensadopt.regen` and `lensadopt.regenerate_and_adopt` (REWRITE of the old `regen.rs` over the decision of
    /// `genui_regen.rs`): the slot's generator writes a tree from the slot's intent; `lens.check` checks it; it is
    /// compared with the live version; `lens.propose` keeps it; and it is offered. A tree that does not check, that
    /// names a read verb the caller did not allow, or two versions that cannot be compared, keep nothing.
    /// `lensadopt.regen` selects nothing. With `adopt` (the other verb, a power of its own that the Gate judged for
    /// this caller) a LAYOUT-ONLY version is also selected, in the same batch, when `lensadopt.adopt_layout_only`
    /// is on; every other outcome is offered and nothing is selected.
    fn regen(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, a: RegenArgs, adopt: bool) -> Result<Answer, Refusal> {
        bounded(&a.slot)?;
        if a.read_verbs.len() > READ_VERBS_CEILING {
            return Err(Refusal::new(words::INPUT_UNREADABLE, format!("{} read verbs are over this pack's ceiling of {READ_VERBS_CEILING}", a.read_verbs.len())));
        }
        let state = fold(&rows_of(view, &cx.place, &a.slot));
        let no_intent = || Refusal::new(words::NO_INTENT, format!("no intent is saved for this slot: {} first", verbs::INTENT_SAVE));
        let entity = intent_of(view, &cx.place, &a.slot).ok_or_else(no_intent)?;
        let intent_key = RowKey::by_id(TABLE_ENTITY, entity);
        let intent_row = view.get(&intent_key).ok_or_else(no_intent)?;
        let intent = core.memory().read_document(view, EntityId(entity)).ok_or_else(no_intent)?;
        let Some(filler) = state.generator else { return Err(Refusal::new(words::NO_GENERATOR, format!("no pack fills the generator for this slot: name one with {}", verbs::GENERATOR_SET))) };
        let last_good = match state.live.map(|(version, ..)| checked_version(core, version).map(|(file, checked, _)| (version, file, checked))).transpose() {
            Ok(found) => found,
            Err(end) => return settle(end),
        };
        // The old `regenerate_lens` targets the engine's CURRENT kit AND apps contract, and a stale target is refused
        // BEFORE the generator runs (old `genui_regen.rs:187-197`): the pair of the installed lens, which `lens.check`
        // answers beside every file's own pair. It is read from the check of the live version, else from the check of
        // a small fixed tree: a read, nothing is paid. The candidate is held to that pair by its own check (`decide`).
        let probed = match &last_good {
            Some(_) => None,
            None => match inner::<Checked>(core, &lens::CHECK, None, encode(&LensFile { slot: a.slot.clone(), tree: PAIR_PROBE_TREE.into(), reads: Vec::new(), actions: Vec::new(), intent: String::new() })) {
                Ok(checked) => Some(checked),
                Err(end) => return settle(end),
            },
        };
        let installed = last_good.as_ref().map(|(_, _, checked)| checked).or(probed.as_ref()).expect("one of the two is read");
        let (kit_version, apps_contract_version) = (installed.current_kit_version, installed.current_apps_contract_version);
        let request = GenerateRequest { slot: a.slot.clone(), intent, kit_version, apps_contract_version, read_verbs: a.read_verbs.clone() };
        // The request holds the intent's words: it is BOUND to the intent's row at the revision read here, so an
        // erase or a change of the intent while the filler's entry is held ends the fill and takes the words.
        let bound = BoundEnvelope::of_row(intent_key, intent_row.version(), cx.actor.id);
        let generated: Generated = match core.call_port(&PortCall::new(port::GENERATOR, port::GENERATE).filled_by(filler.clone()), &encode(&request), Some(&bound)) {
            PortAnswer::Answered(bytes) => decode(&bytes, words::ANSWER_UNREADABLE, "the generator's answer")?,
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            other => return Err(other.answered().err().unwrap_or_else(|| Refusal::new(words::ANSWER_UNREADABLE, "the generator's answer is not at hand"))),
        };
        let rolled_back = |phase| done_as(receipts::ROLLED_BACK, &Regenerated::RolledBack { phase, generator: filler.clone() }, Batch::new());
        if generated.tree.is_empty() {
            return rolled_back(RegenPhase::Compile);
        }
        // What the generator may name is what the caller allowed, whatever the filler did with the request.
        if generated.reads.iter().any(|read| !a.read_verbs.contains(&read.verb)) {
            return rolled_back(RegenPhase::Validate);
        }
        let file = LensFile { slot: a.slot.clone(), tree: generated.tree, reads: generated.reads, actions: generated.actions, intent: String::new() };
        let checked: Checked = match inner(core, &lens::CHECK, None, encode(&file)) {
            Ok(checked) => checked,
            Err(Inner::Held(held)) => return Ok(Answer::waiting_on(held)),
            Err(Inner::Refused(_)) => return rolled_back(RegenPhase::Validate),
        };
        let comparison = match decide(last_good.as_ref().map(|(_, last, checked)| (last.actions.as_slice(), checked)), (&file.actions, &checked)) {
            Ok(comparison) => comparison,
            Err(phase) => return rolled_back(phase),
        };
        let against = last_good.as_ref().map(|(version, ..)| *version);
        // Unchanged is the WHOLE file again, not two equal fingerprints: a copy edit is a new version, offered.
        if let Some((version, _, _)) = last_good.as_ref().filter(|(_, last, _)| *last == file) {
            return done(&Regenerated::Unchanged { version: *version, generator: filler }, Batch::new());
        }
        let proposed: Proposed = match inner(core, &lens::PROPOSE, Some(cx.place), encode(&file)) {
            Ok(proposed) => proposed,
            Err(end) => return settle(end),
        };
        // The counts of the outcome: the actions are counted when the reads are the same.
        let (layout_only, word, [added, removed, actions_added, actions_removed]) = match &comparison {
            Comparison::ReadsChanged { added, removed } => (false, receipts::READS_MORE, [added.len() as u32, removed.len() as u32, 0, 0]),
            Comparison::ActionsChanged { added, removed } => (false, receipts::ACTIONS_CHANGED, [0, 0, added.len() as u32, removed.len() as u32]),
            Comparison::LayoutOnly | Comparison::Same => (true, receipts::OFFERED, [0; 4]),
        };
        let offered = SlotEntry::Offered { version: proposed.version, fingerprint: proposed.fingerprint, against, layout_only, generator: filler.clone() };
        let proposer = Draft::of(proposer_key(proposed.version, cx.actor.id), kinds::PROPOSER, cx.place, &cx.actor.id);
        let batch = Batch::new().put(self.slot_row(cx, &a.slot, "offer", offered)?).put(proposer);
        if adopt && layout_only && self.setting(cx, &keys::ADOPT_LAYOUT_ONLY) == Value::Bool(true) {
            let selected = SlotEntry::Selected { version: proposed.version, fingerprint: proposed.fingerprint, replaces: against };
            let batch = batch.put(self.slot_row(cx, &a.slot, "select", selected)?);
            return done_as(receipts::SELECTED, &Regenerated::Adopted { version: proposed.version, generator: filler }, batch);
        }
        done_as(word, &Regenerated::Offered { version: proposed.version, layout_only, added, removed, actions_added, actions_removed, generator: filler }, batch)
    }

    fn live(&self, cx: &ActContext, view: &dyn View, slot: &Slot) -> Live {
        let live = fold(&rows_of(view, &cx.place, slot)).live;
        Live { version: live.map(|l| l.0), fingerprint: live.map(|l| l.1), selected_by: live.map(|l| l.2) }
    }

    fn offers(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, slot: &Slot) -> Result<Answer, Refusal> {
        let state = fold(&rows_of(view, &cx.place, slot));
        // Each distinct base is exported and checked once for the call, however many offers were made against it.
        let (mut offers, mut bases) = (Vec::new(), BTreeMap::new());
        for (version, fingerprint, against, layout_only, proposer, generator) in state.offers {
            // An offer whose version this caller is not shown (withdrawn, or another place's) is not listed.
            let Ok((file, to, _)) = checked_version(core, version) else { continue };
            // The layout flag is the one the regeneration stored. The reads are compared again for this caller; a
            // base this caller is not shown, or that cannot be compared, gives no base id and no comparison.
            let (against, comparison) = match against {
                None => (None, Some(Comparison::ReadsChanged { added: to.reads.clone(), removed: Vec::new() })),
                Some(base) => match bases.entry(base).or_insert_with(|| checked_version(core, base).ok()).as_ref().and_then(|(base, from, _)| compare((&base.actions, from), (&file.actions, &to)).ok()) {
                    Some(comparison) => (Some(base), Some(comparison)),
                    None => (None, None),
                },
            };
            offers.push(Offer { version, fingerprint, layout_only, against, comparison, proposer, generator });
        }
        done(&Offers { offers }, Batch::new())
    }

    fn compare_versions(&self, core: &dyn CoreCalls, a: CompareArgs) -> Result<Answer, Refusal> {
        let (from, to) = match (checked_version(core, a.from), checked_version(core, a.to)) {
            (Ok((from_file, from, _)), Ok((to_file, to, _))) => ((from_file.actions, from), (to_file.actions, to)),
            (Err(end), _) | (_, Err(end)) => return settle(end),
        };
        let comparison = compare((&from.0, &from.1), (&to.0, &to.1)).map_err(|_| Refusal::new(words::NOT_COMPARABLE, "lens' fingerprint and the reads or actions of the two versions disagree"))?;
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
            n if n == &verbs::REGEN => self.regen(cx, view, core, self.args(name, cx, input)?, false),
            n if n == &verbs::REGEN_AND_ADOPT => self.regen(cx, view, core, self.args(name, cx, input)?, true),
            n if n == &verbs::GENERATOR_SET => self.generator_set(cx, view, self.args(name, cx, input)?),
            n if n == &verbs::LIVE => done(&self.live(cx, view, &self.args::<SlotArgs>(name, cx, input)?.slot), Batch::new()),
            n if n == &verbs::OFFERS => self.offers(cx, view, core, &self.args::<SlotArgs>(name, cx, input)?.slot),
            n if n == &verbs::COMPARE => self.compare_versions(core, self.args(name, cx, input)?),
            n if n == &verbs::FILL_LENS_LIVE => {
                let LiveRequest { slot } = self.args(name, cx, input)?;
                done(&LiveAnswer { version: self.live(cx, view, &slot).version }, Batch::new())
            }
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the lens-adoption pack has no entry {name}"))),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the lens-adoption pack has no hook {hook}")))
    }
}
