//! The entry that hears a saved observation, and the lookup it shares with `resolve.read`'s decision for one
//! reader. Ported from the linking half of `T/save.rs` (the `Coref` of each mention, the arms that take an
//! antecedent's link, and `Linker::link` with its rungs).

use super::{ResolveBody, SEARCH_CEILING, done, entity_key, link_of, writer};
use crate::forms::{Binding, HearOutput, Link, LinkState, MentionAt, Provisional, Rung, link_key, provisional_key};
use crate::rungs::{self, Decided, Lookup, same_name};
use crate::tag_forms::{Freshness, Observation, ReadArgs, ReadOutput};
use crate::{TAG_READ, kinds};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, EntityId, Query, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, InnerCall};

/// The purpose a provisional row's id is made for: from its key, never from the mention's words.
const PROVISIONAL_ID: Purpose = Purpose::new("resolve.provisional");

use crate::rungs::Decision;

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
            let turn = turn_of(&change.key, &observed);
            let Some(observation) = tag_read(core, &turn) else { continue };
            out.observations += 1;
            // The job acts at the vault's level: the lookups are cut to the place of the observation it read.
            let decisions = self.decide_turn(view, core, observed.place, &turn, &observation);
            for (mention, decision) in mentions_of(&turn, &observation).into_iter().zip(decisions) {
                let Some((binding, rung, confidence)) = decision else { continue };
                let shown = link_of(view, &mention);
                // A settled link is a person's answer: a replay of the observation does not undo it.
                if shown.as_ref().is_some_and(|(_, link)| link.state == LinkState::Settled) {
                    continue;
                }
                let (binding, minted) = match binding {
                    _ if rung == Rung::Minted => {
                        let (id, made) = self.mint(cx, view, core, &mention, &change.key, &observation, observed.place)?;
                        batch = batch.and(made);
                        (Binding::Provisional(id), true)
                    }
                    binding => (binding, false),
                };
                out.provisional += u32::from(minted);
                let link = Link { mention: mention.clone(), observation: change.key.clone(), binding, rung, confidence, state: LinkState::Suggested, before: None, at: cx.at };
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
    pub(super) fn decide_turn(&self, view: &dyn View, core: &dyn CoreCalls, place: Place, turn: &RowKey, observation: &Observation) -> Vec<Decision> {
        let texts = message_texts(view, core, turn);
        let context: Vec<(u32, Option<Binding>)> = observation
            .context_links
            .iter()
            .map(|context| {
                let earlier = MentionAt { turn: context.turn.clone(), message: context.message, start: context.start, end: context.end };
                // An earlier turn's link, as this act's view gives it: none when that turn is not shown.
                (context.mention, (context.turn != *turn).then(|| link_of(view, &earlier)).flatten().filter(|(row, _)| row.place.is_inside(&place)).map(|(_, link)| link.binding))
            })
            .collect();
        // NAMES[talk]: the author of a message is not published; a speaker link names no one yet.
        let speakers: Vec<u32> = observation.speaker_links.iter().map(|speaker| speaker.mention).collect();
        let inherit = rungs::inherited_from(observation.mentions.iter().map(|m| m.antecedent.as_ref().map(|a| a.mention)).collect(), &context, &speakers);
        let names: Vec<Option<&str>> = observation.mentions.iter().map(|m| mention_text(&texts, m.message, m.start, m.end)).collect();
        let confidences: Vec<f32> = observation.mentions.iter().map(|m| m.confidence).collect();
        rungs::decide_mentions(&inherit, &names, &confidences, |name| keyed(view, core, turn, name), |name| self.decide_name(view, core, place, turn, name))
    }

    /// The rungs for one name, in the order of the setting `resolve.rungs` (the old order by default).
    fn decide_name(&self, view: &dyn View, core: &dyn CoreCalls, place: Place, turn: &RowKey, name: &str) -> (Binding, Rung, f32) {
        let lookup = Lookup {
            keyed: keyed(view, core, turn, name),
            provisional: provisional_named(view, core, place, name),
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
    #[allow(clippy::too_many_arguments)]
    fn mint(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, mention: &MentionAt, observed: &RowKey, observation: &Observation, place: Place) -> Result<(Id, Batch), Refusal> {
        let key = provisional_key(mention);
        let id = Id::of(PROVISIONAL_ID, &[&key.key]);
        let texts = message_texts(view, core, &mention.turn);
        let name = mention_text(&texts, mention.message, mention.start, mention.end).unwrap_or("").to_string();
        let label = observation.mentions.iter().find(|m| m.message == mention.message && m.start == mention.start).map(|m| m.label.clone()).unwrap_or_default();
        let row = Provisional { id, label, name, possessor: None, made_at: cx.at };
        let _over = view.get(&key);
        let draft = Draft::in_form(key, kinds::PROVISIONAL, place, &row).map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "the provisional row does not encode"))?;
        let batch = core.memory().put_table_row(view, self.kind(&kinds::PROVISIONAL), &writer(cx), draft, &[observed.clone()])?;
        Ok((id, batch))
    }

    /// A link written with its sources: the turn's observation and every entity it binds that this act is shown; an
    /// erase of any of them takes it. A provisional row is no row of Memory and is named by no lineage: it goes with
    /// the same observation.
    pub(super) fn put_link(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, link: &Link, place: Place) -> Result<Batch, Refusal> {
        let mut sources = vec![link.observation.clone()];
        sources.extend(rungs::entities(&link.binding).iter().map(entity_key).filter(|key| view.get(key).is_some()));
        let key = link_key(&link.mention);
        let _over = view.get(&key);
        let draft = Draft::in_form(key, kinds::LINK, place, link).map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "the link does not encode"))?;
        core.memory().put_table_row(view, self.kind(&kinds::LINK), &writer(cx), draft, &sources)
    }
}

/// The turn of a heard observation. By `tag`'s published rule its key bytes are the turn's key bytes; NAMES[tag]: an
/// observation kept as a Record of Memory's (the lead's answer of 2 Dec; not yet published by `tag`) names its turn
/// in its field `turn`, in hex, as talk's message does. Nothing else of the row is read: the observation is read
/// through `tag.read`.
pub(super) fn turn_of(observation: &RowKey, row: &core_pack_api::rows::store::Row) -> RowKey {
    let named = row.read::<core_pack_api::rows::memory::RecordBody>().and_then(|body| body.fields.get("turn").and_then(|hex| bytes_of_hex(hex)));
    RowKey::new(TABLE_ENTITY, named.unwrap_or_else(|| observation.key.clone()))
}

/// The mentions of an observation, as places in the turn.
pub(super) fn mentions_of(turn: &RowKey, observation: &Observation) -> Vec<MentionAt> {
    observation.mentions.iter().map(|m| MentionAt { turn: turn.clone(), message: m.message, start: m.start, end: m.end }).collect()
}

/// The most messages of one turn this code reads (a ceiling in code; a turn naming more is read as having none).
pub const MESSAGES_CEILING: usize = 4_096;

/// The texts of a turn's messages, in order. NAMES[talk], read as `tag` publishes it (its names file): a turn is an
/// entity of Memory whose field `messages` holds the keys of its messages in hex, separated by one space; a message
/// is an entity whose document is its text. A message the act is not shown reads as no text.
pub(super) fn message_texts(view: &dyn View, core: &dyn CoreCalls, turn: &RowKey) -> Vec<Option<String>> {
    let Some(body) = view.get(turn).and_then(|row| row.read::<EntityBody>()) else { return Vec::new() };
    let named: Vec<&str> = body.fields.get("messages").map(|all| all.split(' ').collect()).unwrap_or_default();
    if named.len() > MESSAGES_CEILING {
        return Vec::new();
    }
    named.into_iter().map(|hex| id_of_hex(hex).and_then(|id| core.memory().read_document(view, EntityId(id)))).collect()
}

fn id_of_hex(hex: &str) -> Option<Id> {
    Id::from_stored(&bytes_of_hex(hex)?)
}

fn bytes_of_hex(hex: &str) -> Option<Vec<u8>> {
    let digit = |byte: u8| (byte as char).to_digit(16).map(|d| d as u8);
    hex.as_bytes().chunks(2).map(|pair| Some(digit(pair[0])? << 4 | digit(*pair.get(1)?)?)).collect()
}

/// The text of one mention: its message's text at its byte offsets, trimmed; `None` when there is none.
pub(super) fn mention_text(texts: &[Option<String>], message: u32, start: u32, end: u32) -> Option<&str> {
    texts.get(message as usize)?.as_deref()?.get(start as usize..end as usize).map(str::trim).filter(|name| !name.is_empty())
}

/// The tagger's current observation of a turn, through `tag.read` (never the row): `None` when there is none the
/// act is shown, when it is stale, or when the answer does not read as the published form.
pub(super) fn tag_read(core: &dyn CoreCalls, turn: &RowKey) -> Option<Observation> {
    let args = postcard::to_allocvec(&ReadArgs { turns: vec![turn.clone()] }).expect("plain data");
    let InnerCall::Done(bytes) = core.call_verb(&TAG_READ, &ActInput { args, ..ActInput::default() }.encode()) else { return None };
    let read: ReadOutput = postcard::from_bytes(&bytes).ok()?;
    read.turns.into_iter().find(|seen| seen.turn == *turn && seen.state == Freshness::Current).map(|seen| seen.observation)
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
fn provisional_named(view: &dyn View, core: &dyn CoreCalls, place: Place, name: &str) -> Vec<Id> {
    provisional_rows(view, core, place).into_iter().filter(|(_, row)| row.possessor.is_none() && same_name(&row.name, name)).map(|(_, row)| row.id).collect()
}

/// The provisional rows inside `place` (a row of this pack's own table is cut to the act's place here).
pub(super) fn provisional_rows(view: &dyn View, core: &dyn CoreCalls, place: Place) -> Vec<(RowKey, Provisional)> {
    let _ = core;
    view.scan_range(&kinds::PROVISIONAL, &[], None, super::ROWS_CEILING)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::PROVISIONAL && row.place.is_inside(&place))
        .filter_map(|(key, row)| row.read_in_form::<Provisional>().ok().map(|form| (RowKey::new(kinds::PROVISIONAL, key), form)))
        .collect()
}
