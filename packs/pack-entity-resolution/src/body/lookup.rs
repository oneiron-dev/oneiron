//! The entry that hears a saved observation, and the lookup it shares with `resolve.read`'s decision for one
//! reader. Ported from the linking half of `T/save.rs` (the `Coref` of each mention, the arms that take an
//! antecedent's link, and `Linker::link` with its rungs).

use super::{ResolveBody, SEARCH_CEILING, done, entity_key, link_of, observation_key, writer};
use crate::forms::{Binding, HearOutput, Link, LinkState, MentionAt, Provisional, Rung, link_key, provisional_key};
use crate::rungs::{self, Decided, Lookup};
use crate::tag_forms::{Freshness, Observation, ReadArgs, ReadOutput};
use crate::{TAG_READ, kinds};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, Query, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, InnerCall};

/// The purpose a provisional row's id is made for: from its key, never from the mention's words.
const PROVISIONAL_ID: Purpose = Purpose::new("resolve.provisional");

/// One mention's decision: its binding, the rung, how sure. `None`: the mention names nothing to link (no text).
pub(super) type Decision = Option<(Binding, Rung, f32)>;

impl ResolveBody {
    /// The entry that hears: for each observation written or changed, the mentions are linked again. An erase of an
    /// observation takes its links and provisional rows by their lineage; an archive keeps them.
    pub(super) fn hear(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        let mut out = HearOutput::default();
        for change in &heard.changes {
            if !matches!(change.how, HeardHow::Written | HeardHow::Changed) {
                continue;
            }
            // The observation's row, read in this act: its place is where the links are written.
            let Some(observed) = view.get(&change.key) else { continue };
            let turn = turn_of(&change.key);
            let Some(observation) = tag_read(core, &turn) else { continue };
            out.observations += 1;
            let decisions = self.decide_turn(view, core, &turn, &observation);
            for (mention, decision) in mentions_of(&turn, &observation).into_iter().zip(decisions) {
                let Some((binding, rung, confidence)) = decision else { continue };
                let shown = link_of(view, &mention);
                // A settled link is a person's answer: a replay of the observation does not undo it.
                if shown.as_ref().is_some_and(|(_, link)| link.state == LinkState::Settled) {
                    continue;
                }
                let (binding, minted) = match binding {
                    _ if rung == Rung::Minted => {
                        let (id, made) = self.mint(cx, view, core, &mention, &observation, observed.place)?;
                        batch = batch.and(made);
                        (Binding::Provisional(id), true)
                    }
                    binding => (binding, false),
                };
                out.provisional += u32::from(minted);
                let link = Link { mention: mention.clone(), binding, rung, confidence, state: LinkState::Suggested, before: None, at: cx.at };
                if shown.as_ref().is_some_and(|(_, old)| old.binding == link.binding && old.rung == link.rung) {
                    continue;
                }
                batch = batch.and(self.put_link(cx, view, core, &link, observed.place)?);
                out.links += 1;
            }
        }
        done(&out, batch)
    }

    /// The decision for every mention of an observation, in its order. A provisional row still to be made is the
    /// rung `Minted` with no entity (`Candidates([])`), which is also what a reader is served where nothing matched.
    pub(super) fn decide_turn(&self, view: &dyn View, core: &dyn CoreCalls, turn: &RowKey, observation: &Observation) -> Vec<Decision> {
        let text = message_text(view, core, turn);
        // Old `Coref`: the antecedent in the turn first, then a link to an earlier turn, then a speaker link; a
        // later one of them stands over an earlier one for the same mention.
        let mut inherited_from: Vec<Option<Inherit>> = vec![None; observation.mentions.len()];
        for (index, mention) in observation.mentions.iter().enumerate() {
            if let Some(antecedent) = mention.antecedent.as_ref().filter(|a| (a.mention as usize) < index) {
                inherited_from[index] = Some(Inherit::InTurn(antecedent.mention as usize));
            }
        }
        for context in &observation.context_links {
            if let Some(slot) = inherited_from.get_mut(context.mention as usize) {
                let earlier = MentionAt { turn: context.turn.clone(), message: context.message, start: context.start, end: context.end };
                // An earlier turn's link, as this act's view gives it: none when that turn is not shown.
                *slot = (context.turn != *turn).then(|| link_of(view, &earlier)).flatten().map(|(_, link)| Inherit::Link(link.binding));
            }
        }
        for speaker in &observation.speaker_links {
            if let Some(slot) = inherited_from.get_mut(speaker.mention as usize) {
                // NAMES[talk]: the author of a message is not published; a speaker link names no one yet.
                *slot = Some(Inherit::Nobody);
            }
        }
        let mut decisions: Vec<Decision> = Vec::with_capacity(observation.mentions.len());
        for (index, mention) in observation.mentions.iter().enumerate() {
            let name = text.as_deref().filter(|_| mention.message == 0).and_then(|text| text.get(mention.start as usize..mention.end as usize)).map(str::trim).filter(|name| !name.is_empty());
            let inherited: Option<Binding> = match &inherited_from[index] {
                Some(Inherit::InTurn(at)) => decisions[*at].as_ref().map(|(binding, _, _)| binding.clone()),
                Some(Inherit::Link(binding)) => Some(binding.clone()),
                Some(Inherit::Nobody) | None => None,
            };
            let decision = match (inherited, name) {
                (None, None) => None,
                (None, Some(name)) => Some(self.decide_name(view, core, turn, name)),
                // A pronoun, or a mention with no text, takes its antecedent's link.
                (Some(inherited), None) => Some((inherited, Rung::Context, mention.confidence)),
                (Some(inherited), Some(name)) => {
                    let keyed = keyed(view, core, turn, name);
                    if keyed.is_empty() {
                        // A name the key misses takes its antecedent's link and never makes a twin of it.
                        Some((inherited, Rung::Context, mention.confidence))
                    } else {
                        Some((rungs::binding_of(keyed), Rung::ExactKey, 1.0))
                    }
                }
            };
            decisions.push(decision);
        }
        decisions
    }

    /// The rungs for one name, in the order of the setting `resolve.rungs` (the old order by default).
    fn decide_name(&self, view: &dyn View, core: &dyn CoreCalls, turn: &RowKey, name: &str) -> (Binding, Rung, f32) {
        let lookup = Lookup {
            keyed: keyed(view, core, turn, name),
            provisional: provisional_named(view, core, name),
            role_word: self.role_words.role_word(name).is_some(),
            // NAMES[talk]: the speaker whose role edges a role phrase reads is a message's author, not published yet.
            role_hits: Default::default(),
            // Need G11: the sounds-like field is not searchable by a body.
            sounds_like: Vec::new(),
        };
        match rungs::decide(&lookup) {
            Decided::Bound(binding, Rung::ExactKey) if matches!(binding, Binding::Known(_)) => (binding, Rung::ExactKey, 1.0),
            Decided::Bound(binding, rung) => (rungs::hinted(binding, None).0, rung, 0.5),
            Decided::Mint => (Binding::Candidates(Vec::new()), Rung::Minted, 0.0),
        }
    }

    /// One provisional row for a mention whose key named nothing, from its observation.
    fn mint(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, mention: &MentionAt, observation: &Observation, place: Place) -> Result<(Id, Batch), Refusal> {
        let key = provisional_key(mention);
        let id = Id::of(PROVISIONAL_ID, &[&key.key]);
        let text = message_text(view, core, &mention.turn).unwrap_or_default();
        let name = text.get(mention.start as usize..mention.end as usize).unwrap_or("").trim().to_string();
        let label = observation.mentions.iter().find(|m| m.message == mention.message && m.start == mention.start).map(|m| m.label.clone()).unwrap_or_default();
        let row = Provisional { id, label, name, possessor: None, made_at: cx.at };
        let _over = view.get(&key);
        let draft = Draft::in_form(key, kinds::PROVISIONAL, place, &row).map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "the provisional row does not encode"))?;
        let batch = core.memory().put_table_row(view, self.kind(&kinds::PROVISIONAL), &writer(cx), draft, &[observation_key(&mention.turn)])?;
        Ok((id, batch))
    }

    /// A link written with its sources: the turn's observation and every entity (or provisional row) it binds that
    /// this act is shown. A reader then reads it only when he reads them all; an erase of any of them takes it.
    pub(super) fn put_link(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, link: &Link, place: Place) -> Result<Batch, Refusal> {
        let mut sources = vec![observation_key(&link.mention.turn)];
        match &link.binding {
            Binding::Provisional(id) => sources.extend(provisional_by_id(view, core, id).filter(|key| view.get(key).is_some())),
            binding => sources.extend(rungs::entities(binding).iter().map(entity_key).filter(|key| view.get(key).is_some())),
        }
        let key = link_key(&link.mention);
        let _over = view.get(&key);
        let draft = Draft::in_form(key, kinds::LINK, place, link).map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "the link does not encode"))?;
        core.memory().put_table_row(view, self.kind(&kinds::LINK), &writer(cx), draft, &sources)
    }
}

/// Where a mention takes its link from, before its own name is looked up.
#[derive(Clone, Debug)]
enum Inherit {
    InTurn(usize),
    Link(Binding),
    Nobody,
}

/// The turn of an observation: NAMES[talk] a turn is an entity of Memory; the observation's key bytes are its key's.
pub(super) fn turn_of(observation: &RowKey) -> RowKey {
    RowKey::new(TABLE_ENTITY, observation.key.clone())
}

/// The mentions of an observation, as places in the turn.
pub(super) fn mentions_of(turn: &RowKey, observation: &Observation) -> Vec<MentionAt> {
    observation.mentions.iter().map(|m| MentionAt { turn: turn.clone(), message: m.message, start: m.start, end: m.end }).collect()
}

/// The text of the turn's message 0. NAMES[talk]: the form of a turn's messages is not published; this reads the
/// turn's entity document as its one message. A mention in a later message has no text here and is not linked.
pub(super) fn message_text(view: &dyn View, core: &dyn CoreCalls, turn: &RowKey) -> Option<String> {
    let id = Id::from_stored(turn.key.get(..33)?)?;
    core.memory().read_document(view, EntityId(id))
}

/// The tagger's current observation of a turn, through `tag.read` (never the row): `None` when there is none the
/// act is shown, when it is stale, or when the answer does not read as the published form.
pub(super) fn tag_read(core: &dyn CoreCalls, turn: &RowKey) -> Option<Observation> {
    let args = postcard::to_allocvec(&ReadArgs { turns: vec![turn.clone()] }).expect("plain data");
    let InnerCall::Done(bytes) = core.call_verb(&TAG_READ, &ActInput { args, ..ActInput::default() }.encode()) else { return None };
    let read: ReadOutput = postcard::from_bytes(&bytes).ok()?;
    read.turns.into_iter().find(|seen| seen.turn == *turn && seen.state == Freshness::Current).map(|seen| seen.observation)
}

/// Two names are one key when they are equal with case and runs of white space set aside.
pub fn same_name(a: &str, b: &str) -> bool {
    let fold = |s: &str| s.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>();
    fold(a) == fold(b)
}

/// The key's real entities for a name: what the core's search finds by the name's words, kept to entities whose
/// label is that name. Need G11: the core's read by a field's exact value, with archived rows, is not built; the
/// word search stands for the key until it is, and an archived entity is not found.
fn keyed(view: &dyn View, core: &dyn CoreCalls, turn: &RowKey, name: &str) -> Vec<EntityId> {
    let query = Query { words: Some(name.to_string()), tables: vec![TABLE_ENTITY], limit: SEARCH_CEILING, ..Query::default() };
    let mut found: Vec<EntityId> = core
        .memory()
        .plain_search(view, &query)
        .into_iter()
        .filter(|found| found.hit.row != *turn && found.row.read::<EntityBody>().is_some_and(|body| same_name(&body.label, name)))
        .filter_map(|found| Id::from_stored(found.hit.row.key.get(..33)?).map(EntityId))
        .collect();
    found.sort();
    found.dedup();
    found
}

/// The provisional rows of this name this act is shown, found again by the same name.
fn provisional_named(view: &dyn View, core: &dyn CoreCalls, name: &str) -> Vec<Id> {
    provisional_rows(view, core).into_iter().filter(|(_, row)| row.possessor.is_none() && same_name(&row.name, name)).map(|(_, row)| row.id).collect()
}

/// The key of the provisional row of an id, when this act is shown it.
pub(super) fn provisional_by_id(view: &dyn View, core: &dyn CoreCalls, id: &Id) -> Option<RowKey> {
    provisional_rows(view, core).into_iter().find(|(_, row)| row.id == *id).map(|(key, _)| key)
}

pub(super) fn provisional_rows(view: &dyn View, core: &dyn CoreCalls) -> Vec<(RowKey, Provisional)> {
    let filter = Filter { kinds: vec![kinds::PROVISIONAL], ..Filter::default() };
    core.memory()
        .read_rows(view, &kinds::PROVISIONAL, &filter, super::ROWS_CEILING)
        .into_iter()
        .filter_map(|seen| seen.row.read_in_form::<Provisional>().ok().map(|row| (seen.key, row)))
        .collect()
}
