//! The entry that hears a saved observation, and the lookup it shares with `resolve.read`'s decision for one
//! reader. Ported from the linking half of `T/save.rs` (the `Coref` of each mention, the arms that take an
//! antecedent's link, and `Linker::link` with its rungs).

use super::{ResolveBody, SEARCH_CEILING, done, entity_key, link_of, writer};
use crate::forms::{Binding, HearOutput, Link, LinkState, MentionAt, Provisional, Rung, link_key, provisional_id, provisional_key};
use crate::rungs::{self, Decided, Decision, Lookup, same_name};
use crate::tag_forms::{Freshness, Observation, ReadArgs, ReadOutput};
use crate::{TAG_READ, kinds};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, EntityId, Query, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, InnerCall};
use std::collections::BTreeMap;

/// One mention that names an entity: its text, the kind the label map gives its label, and whose "my" it is.
#[derive(Clone, Copy)]
pub(super) struct Named<'a> {
    name: &'a str,
    kind: &'a str,
    label: &'a str,
}

/// The provisional rows ONE act makes, by id, each with its place: a later mention of the same act (in the same
/// observation, or in another observation of the same heard stretch) finds what an earlier one made, and the row
/// is written once (old `T/provisional.rs` lines 228 to 250: the first row is found by its hint inside the write).
pub(super) struct Mint<'a> {
    made: &'a mut BTreeMap<Id, (Place, Provisional)>,
    observation: &'a RowKey,
    at: Moment,
}

impl ResolveBody {
    /// The entry that hears: for each observation written or changed, the mentions are linked again. An erase of an
    /// observation takes its links and provisional rows by their lineage; an archive keeps them.
    pub(super) fn hear(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        let mut out = HearOutput::default();
        let mut made = BTreeMap::new();
        for change in &heard.changes {
            if !matches!(change.how, HeardHow::Written | HeardHow::Changed) {
                continue;
            }
            // The observation's row, read in this act: its place is where the links are written.
            let Some(observed) = view.get(&change.key) else { continue };
            // Read through `tag.read` with the key told, at the observation's place; its answer names the turn.
            let Some((turn, observation, labels)) = tag_read(core, &change.key, observed.place) else { continue };
            out.observations += 1;
            // The job acts at the vault's level. A provisional row is its observation's place's own; the key searches
            // every entity this act is shown, and `resolve.read` cuts a link to what its reader reads.
            let mint = Mint { made: &mut made, observation: &change.key, at: cx.at };
            let decisions = self.decide_turn(view, core, observed.place, &turn, &observation, &labels, Some(mint));
            for (mention, decision) in mentions_of(&turn, &observation).into_iter().zip(decisions) {
                let Some((binding, rung, confidence)) = decision else { continue };
                let shown = link_of(view, &mention);
                // A settled link is a person's answer: a replay of the observation does not undo it.
                if shown.as_ref().is_some_and(|(_, link)| link.state == LinkState::Settled) {
                    continue;
                }
                let link = Link { mention: mention.clone(), observation: change.key.clone(), binding, rung, confidence, state: LinkState::Suggested, before: None, at: cx.at };
                // A replay finds the row the mention itself made: the same provisional id is the same link.
                if shown.as_ref().is_some_and(|(_, old)| old.binding == link.binding && (old.rung == link.rung || matches!(link.binding, Binding::Provisional(_)))) {
                    continue;
                }
                batch = batch.and(self.put_link(cx, view, core, &link, observed.place)?);
                out.links += 1;
            }
        }
        for (place, row) in made.values() {
            batch = batch.and(self.put_provisional(cx, view, core, *place, row)?);
            out.provisional += 1;
        }
        done(&out, batch)
    }

    /// The decision for every mention of an observation, IN ITS ORDER. With `mint` (the entry that hears) a name
    /// nothing names makes its provisional row, which the next mention of that name finds. Without it (a read) the
    /// mention is `Candidates([])` by the rung `Minted`: what a reader is served where nothing matched.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn decide_turn(&self, view: &dyn View, core: &dyn CoreCalls, place: Place, turn: &RowKey, observation: &Observation, labels: &BTreeMap<String, String>, mut mint: Option<Mint<'_>>) -> Vec<Decision> {
        let texts = message_texts(view, core, &observation.messages);
        let context: Vec<(u32, Option<Binding>)> = observation
            .context_links
            .iter()
            .map(|context| {
                let earlier = MentionAt { turn: context.turn.clone(), message: context.message, start: context.start, end: context.end };
                // An earlier turn's link, as this act's view gives it: none when that turn is not shown.
                (context.mention, (context.turn != *turn).then(|| link_of(view, &earlier)).flatten().filter(|(row, _)| row.place.is_inside(&place)).map(|(_, link)| link.binding))
            })
            .collect();
        // NAMES[talk]: a speaker link names the turn's author or addressee, which no names file publishes yet.
        let speakers: Vec<u32> = observation.speaker_links.iter().map(|speaker| speaker.mention).collect();
        let inherit = rungs::inherited_from(observation.mentions.iter().map(|m| m.antecedent.as_ref().map(|a| a.mention)).collect(), &context, &speakers);
        // Only a label of the label map names an entity, and the map says of which KIND (the old rule of the label
        // table): any other mention (a pronoun) has no name of its own and takes its antecedent's link.
        let names: Vec<Option<Named<'_>>> = observation
            .mentions
            .iter()
            .map(|m| labels.get(&m.label).and_then(|kind| mention_text(&texts, m.message, m.start, m.end).map(|name| Named { name, kind, label: &m.label })))
            .collect();
        let confidences: Vec<f32> = observation.mentions.iter().map(|m| m.confidence).collect();
        let possessor = author_of(view, core, turn);
        rungs::decide_mentions(&inherit, &names, &confidences, |named| keyed(view, core, turn, named), |named| self.decide_name(view, core, place, turn, named, possessor, mint.as_mut()))
    }

    /// The rungs for one name, in the old order (`rungs::decide`).
    #[allow(clippy::too_many_arguments)]
    fn decide_name(&self, view: &dyn View, core: &dyn CoreCalls, place: Place, turn: &RowKey, named: Named<'_>, author: Option<EntityId>, mint: Option<&mut Mint<'_>>) -> (Binding, Rung, f32) {
        let role_word = self.role_words.role_word(named.name).is_some();
        // FIX LINKER-ROLE-PROVISIONAL-PER-SPEAKER (old `T/provisional.rs` lines 184 to 221): a role phrase's
        // provisional row is its possessor's alone, and any other name's is nobody's. A role phrase whose turn names
        // no author finds no row and makes none: it never takes another speaker's.
        let possessor = author.filter(|_| role_word);
        let own = !role_word || possessor.is_some();
        let id = provisional_id(&place, named.kind, named.name, possessor.as_ref());
        let made = mint.as_ref().and_then(|mint| mint.made.get(&id).map(|(_, row)| row.clone()));
        // The index is checked against the row it points at, as the old lookup did (`lookup_where_in_txn`).
        let found = made.or_else(|| provisional_row(view, &id).map(|(_, row)| row)).filter(|row| own && row.kind == named.kind && row.possessor == possessor && same_name(&row.name, named.name));
        let mut keyed = keyed(view, core, turn, named);
        // The entity a "someone new" answer put for this name is found through its provisional row alone.
        keyed.extend(found.as_ref().and_then(|row| row.someone).filter(|entity| core.memory().read_row(view, &entity_key(entity)).is_some()));
        let lookup = Lookup {
            keyed,
            provisional: found.iter().map(|row| row.id).collect(),
            role_word,
            // NAMES[talk]: the role edges of the author are read when the pack that keeps them publishes them.
            role_hits: Default::default(),
            // Need G11: the sounds-like field is not searchable by a body.
            sounds_like: Vec::new(),
        };
        match (rungs::decide(&lookup), mint) {
            (Decided::Bound(binding @ Binding::Known(_), Rung::ExactKey), _) => (binding, Rung::ExactKey, 1.0),
            (Decided::Bound(binding, rung), _) => (binding, rung, 0.5),
            (Decided::Mint, Some(mint)) if own => {
                let row = Provisional { id, kind: named.kind.into(), label: named.label.into(), name: named.name.into(), possessor, observation: mint.observation.clone(), someone: None, made_at: mint.at };
                mint.made.insert(id, (place, row));
                (Binding::Provisional(id), Rung::Minted, 0.0)
            }
            (Decided::Mint, _) => (Binding::Candidates(Vec::new()), Rung::Minted, 0.0),
        }
    }

    /// A provisional row written from its observation: its one source, so the erase of the turn (which takes the
    /// observation) takes the row and the name in it.
    pub(super) fn put_provisional(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, place: Place, row: &Provisional) -> Result<Batch, Refusal> {
        let key = provisional_key(&row.id);
        let _over = view.get(&key);
        let draft = Draft::in_form(key, kinds::PROVISIONAL, place, row).map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "the provisional row does not encode"))?;
        core.memory().put_table_row(view, self.kind(&kinds::PROVISIONAL), &writer(cx, core), draft, std::slice::from_ref(&row.observation))
    }

    /// A link written with its sources: the turn's observation and every entity it binds that this act is shown; an
    /// erase of any of them takes it. A provisional row is no row of Memory and is named by no lineage: the link
    /// names it by id.
    pub(super) fn put_link(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, link: &Link, place: Place) -> Result<Batch, Refusal> {
        let mut sources = vec![link.observation.clone()];
        sources.extend(rungs::entities(&link.binding).iter().map(entity_key).filter(|key| view.get(key).is_some()));
        let key = link_key(&link.mention);
        let _over = view.get(&key);
        let draft = Draft::in_form(key, kinds::LINK, place, link).map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "the link does not encode"))?;
        core.memory().put_table_row(view, self.kind(&kinds::LINK), &writer(cx, core), draft, &sources)
    }
}

/// The mentions of an observation, as places in the turn.
pub(super) fn mentions_of(turn: &RowKey, observation: &Observation) -> Vec<MentionAt> {
    observation.mentions.iter().map(|m| MentionAt { turn: turn.clone(), message: m.message, start: m.start, end: m.end }).collect()
}

/// The most messages of one turn this code reads (a ceiling in code; a turn naming more is read as having none).
pub const MESSAGES_CEILING: usize = 4_096;

/// The texts of the messages the tagger read, in the observation's order (`Mention.message` indexes them): each the
/// document of the message's entity, as this act's view gives it (`None`: not shown). A list past the ceiling reads
/// as no text.
pub(super) fn message_texts(view: &dyn View, core: &dyn CoreCalls, messages: &[RowKey]) -> Vec<Option<String>> {
    if messages.len() > MESSAGES_CEILING {
        return Vec::new();
    }
    messages.iter().map(|key| Id::from_stored(key.key.get(..33)?).and_then(|id| core.memory().read_document(view, EntityId(id)))).collect()
}

/// The text of one mention: its message's text at its byte offsets, trimmed; `None` when there is none.
pub(super) fn mention_text(texts: &[Option<String>], message: u32, start: u32, end: u32) -> Option<&str> {
    texts.get(message as usize)?.as_deref()?.get(start as usize..end as usize).map(str::trim).filter(|name| !name.is_empty())
}

/// The tagger's current observation of a turn, through `tag.read` (never the record), asked at `place` with a
/// turn's key or an observation's key as heard: the turn, the observation and the label map in force. `None` when
/// there is none the act is shown, when it is stale, or when the answer does not read as the published form.
pub(super) fn tag_read(core: &dyn CoreCalls, key: &RowKey, place: Place) -> Option<(RowKey, Observation, BTreeMap<String, String>)> {
    let args = postcard::to_allocvec(&ReadArgs { turns: vec![key.clone()] }).expect("plain data");
    let InnerCall::Done(bytes) = core.call_verb(&TAG_READ, &ActInput { place: Some(place), args, ..ActInput::default() }.encode()) else { return None };
    let read: ReadOutput = postcard::from_bytes(&bytes).ok()?;
    let seen = read.turns.into_iter().next().filter(|seen| seen.state == Freshness::Current)?;
    Some((seen.turn, seen.observation, read.labels))
}


/// The key's real entities for a name: what the core's search finds by the name's words, kept to entities OF THE
/// KIND the label map names whose label is that name (old `T/provisional.rs` line 141: the lookups are by kind; a
/// person's mention is not known by a place's or a message's label). Need G11: the core's read by a field's exact
/// value, with archived rows, is not built; the word search stands for the key until it is, and an archived entity
/// is not found.
fn keyed(view: &dyn View, core: &dyn CoreCalls, turn: &RowKey, named: Named<'_>) -> Vec<EntityId> {
    let query = Query { words: Some(named.name.to_string()), tables: vec![TABLE_ENTITY], limit: SEARCH_CEILING, ..Query::default() };
    let mut found: Vec<EntityId> = core
        .memory()
        .plain_search(view, &query)
        .into_iter()
        .filter(|found| found.hit.row != *turn && found.row.kind.as_str() == named.kind && found.row.read::<EntityBody>().is_some_and(|body| same_name(&body.label, named.name)))
        .filter_map(|found| Id::from_stored(found.hit.row.key.get(..33)?).map(EntityId))
        .collect();
    found.sort();
    found.dedup();
    found
}

/// The provisional row of an id as this act's view gives it, with its place: one read by its key.
pub(super) fn provisional_row(view: &dyn View, id: &Id) -> Option<(Place, Provisional)> {
    let row = view.get(&provisional_key(id)).filter(|row| row.kind == kinds::PROVISIONAL)?;
    Some((row.place, row.read_in_form::<Provisional>().ok().filter(|form| form.id == *id)?))
}

/// NAMES[talk]: the author of a turn, whose "my ..." a role phrase of the turn is. The brief of `talk` says a turn
/// holds its author; read here as the turn entity's field `author`, the author's stored id in lowercase hex.
fn author_of(view: &dyn View, core: &dyn CoreCalls, turn: &RowKey) -> Option<EntityId> {
    let hex = core.memory().read_row(view, turn)?.read::<EntityBody>()?.fields.get("author")?.clone();
    let digit = |byte: u8| (byte as char).to_digit(16).map(|d| d as u8);
    let bytes: Option<Vec<u8>> = (hex.len() == 66).then(|| hex.as_bytes().chunks(2).map(|pair| Some(digit(pair[0])? << 4 | digit(pair[1])?)).collect()).flatten();
    Id::from_stored(&bytes?).map(EntityId)
}
