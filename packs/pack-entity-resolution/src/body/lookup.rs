//! The entry that hears a saved observation, and the lookup it shares with `resolve.read`'s decision for one
//! reader. Ported from the linking half of `T/save.rs` (the `Coref` of each mention, the arms that take an
//! antecedent's link, and `Linker::link` with its rungs).

use super::{ROWS_CEILING, ResolveBody, SEARCH_CEILING, done, link_of, shows, writer};
use crate::forms::{
    Binding, HearOutput, Link, LinkState, MentionAt, Provisional, Rung, provisional_id,
    provisional_key,
};
use crate::rungs::{self, Decided, Decision, Inherit, Lookup, Stored, same_name};
use crate::tag_forms::{
    ContextLink, Freshness, Mention, Observation, ReadArgs, ReadOutput, SpeakerTarget,
};
use crate::{TAG_READ, kinds};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::base::register::Name;
use core_pack_api::rows::conversation::{MessageBody, TABLE_MESSAGE, TABLE_TURN, TurnBody};
use core_pack_api::rows::memory::{
    EdgeBody, EntityBody, EntityId, Filter, Query, TABLE_EDGE, TABLE_ENTITY, WriterClass,
};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, InnerCall};
use std::cell::RefCell;
use std::collections::BTreeMap;

/// The word Memory refuses a put with at a key the act may not make a row at (a key an erase took, among others).
const MEMORY_NOT_SHOWN: &str = "memory.not_shown";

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
    /// The entity each provisional id was confirmed as (`confirmed`), read when the act makes its first row.
    confirmed: &'a mut Option<BTreeMap<Id, EntityId>>,
    observation: &'a RowKey,
    at: Moment,
}

/// The visible active entities of a kind by the normal form of each of their matched names, read
/// ONCE per `(kind, include_aliases)` for an act and kept for every later mention of the act, as
/// `made` is kept. Reads in pages of `page_size` (default [`ROWS_CEILING`]) via `read_rows_after`
/// until exhausted, so ambiguity is never truncated into uniqueness across a batch boundary.
pub(super) struct ByName {
    page_size: usize,
    kinds: RefCell<BTreeMap<(String, bool), BTreeMap<String, Vec<EntityId>>>>,
}

impl Default for ByName {
    fn default() -> Self {
        Self::with_page_size(ROWS_CEILING)
    }
}

impl ByName {
    pub(super) fn with_page_size(page_size: usize) -> Self {
        Self {
            page_size: page_size.max(1),
            kinds: RefCell::new(BTreeMap::new()),
        }
    }

    fn named(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        kind: Name,
        include_aliases: bool,
        name: &str,
    ) -> Vec<EntityId> {
        let mut kinds = self.kinds.borrow_mut();
        let cache_key = (kind.as_str().to_string(), include_aliases);
        let names = kinds.entry(cache_key).or_insert_with(|| {
            let mut names: BTreeMap<String, Vec<EntityId>> = BTreeMap::new();
            let filter = Filter {
                kinds: vec![kind.clone()],
                ..Filter::default()
            };
            let mut after: Option<Vec<u8>> = None;
            loop {
                let page = core.memory().read_rows_after(
                    view,
                    &TABLE_ENTITY,
                    &filter,
                    b"",
                    after.as_deref(),
                    self.page_size,
                );
                let Some(last) = page.last().map(|seen| seen.key.key.clone()) else {
                    break;
                };
                let full = page.len() == self.page_size;
                for seen in page {
                    let body = seen.row.read::<EntityBody>();
                    let id = seen.key.key.get(..33).and_then(Id::from_stored);
                    if let (Some(body), Some(id)) = (body, id) {
                        if include_aliases {
                            for own in rungs::names_of(&body) {
                                names
                                    .entry(rungs::normal_form(own))
                                    .or_default()
                                    .push(EntityId(id));
                            }
                        } else {
                            names
                                .entry(rungs::normal_form(&body.label))
                                .or_default()
                                .push(EntityId(id));
                        }
                    }
                }
                if !full {
                    break;
                }
                after = Some(last);
            }
            names
        });
        names
            .get(&rungs::normal_form(name))
            .cloned()
            .unwrap_or_default()
    }
}

impl ResolveBody {
    /// The entry that hears: for each observation written or changed, the mentions are linked again. An erase of an
    /// observation takes its links and provisional rows by their lineage; an archive keeps them.
    pub(super) fn hear(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        let mut out = HearOutput::default();
        let by_name = ByName::with_page_size(self.lookup_page_size);
        let (mut made, mut confirmed) = (BTreeMap::new(), None);
        for change in &heard.changes {
            if !matches!(change.how, HeardHow::Written | HeardHow::Changed) {
                continue;
            }
            // The observation's row, read in this act: its place is where the links are written.
            let Some(observed) = view.get(&change.key) else { continue };
            // Read through `tag.read` with the key told, at the observation's place; its answer names the turn.
            let Some((turn, observation, labels)) = tag_read(core, &change.key, observed.place)? else { continue };
            out.observations += 1;
            let mentions = mentions_of(&turn, &observation);
            // Existing stored links as this act is shown them. Any already-settled link is given to
            // `decide_turn` with its visible served binding, so dependent mentions inherit the
            // settled answer instead of triggering a fresh lookup on its antecedent, and a name
            // among them does not bring back by its own key whom the answer took out.
            let existing: Vec<(Option<Link>, Option<Link>)> = mentions
                .iter()
                .map(|mention| {
                    let (key, entry) = super::link_entry(view, mention);
                    let stored = entry.map(|(_, link)| link);
                    let narrow = cx.is_own_act_of(&crate::PACK)
                        && !self.source_withheld(view, core, &key);
                    let old = stored.clone().map(|link| {
                        if narrow {
                            rungs::served(link, |entity| shows(view, core, entity))
                        } else {
                            link
                        }
                    });
                    (stored, old)
                })
                .collect();
            let settled: Vec<Option<Stored>> = existing
                .iter()
                .map(|(_, old)| {
                    old.clone()
                        .filter(|link| link.state == LinkState::Settled)
                        .map(|link| as_shown(view, core, link))
                })
                .collect();
            // The job acts at the vault's level. A provisional row is its observation's place's own; the key searches
            // every entity this act is shown, and `resolve.read` cuts a link to what its reader reads.
            let mint = Mint {
                made: &mut made,
                confirmed: &mut confirmed,
                observation: &change.key,
                at: cx.at,
            };
            let decisions = self.decide_turn(
                view,
                core,
                observed.place,
                &turn,
                &observation,
                &labels,
                &settled,
                &by_name,
                Some(mint),
            );
            for ((mention, (stored, old)), decision) in
                mentions.into_iter().zip(existing).zip(decisions)
            {
                let Some((binding, rung, confidence)) = decision else {
                    continue;
                };
                let link = Link { mention: mention.clone(), observation: change.key.clone(), binding, rung, confidence, state: LinkState::Suggested, before: None, at: cx.at };
                // A settled link is a person's answer: a replay of the observation does not undo it. And a replay
                // finds the row the mention itself made: the same provisional id is the same link.
                let stands = old.as_ref().is_some_and(|old| old.state == LinkState::Settled || (old.binding == link.binding && (old.rung == link.rung || matches!(link.binding, Binding::Provisional(_)))));
                let write = if stands { old.filter(|old| Some(old) != stored.as_ref()) } else { Some(link) };
                if let Some(link) = write {
                    // A key an erase took is not written again: the erase of an entity the mention's earlier link
                    // named as a source took that link and closed its key for good. Memory refuses the put; the
                    // mention is passed over (it has no link, and no sender acts for it) and the rest of the
                    // stretch is linked: one refusal here would stop the whole stretch, at every replay.
                    match self.put_link(cx, view, core, &link, observed.place) {
                        Ok(put) => {
                            batch = batch.and(put);
                            out.links += 1;
                        }
                        Err(refusal) if [MEMORY_NOT_SHOWN, "memory.row_erased"].contains(&refusal.word.as_str()) => {}
                        Err(refusal) => return Err(refusal),
                    }
                }
            }
        }
        for (place, row) in made.values() {
            batch = batch.and(self.put_provisional(cx, view, core, *place, row)?);
            out.provisional += 1;
        }
        done(&out, batch)
    }

    /// Whether a source the mention's stored link names stands and is withheld from this act (sealed, a higher
    /// band): its entity is then not gone, and the link is left as it is.
    fn source_withheld(&self, view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> bool {
        core.memory()
            .sources_seen(view, key)
            .is_some_and(|seen| seen.withheld > 0)
    }

    /// The decision for every mention of an observation, IN ITS ORDER. With `mint` (the entry that hears) a name
    /// nothing names makes its provisional row, which the next mention of that name finds. Without it (a read) the
    /// mention is `Candidates([])` by the rung `Minted`: what a reader is served where nothing matched.
    ///
    /// `stored` carries each mention's already-known link with its visible binding (for
    /// `resolve.read`, each visible stored link; for `hear`, each existing settled link). Mentions
    /// present in `stored` are not looked up afresh (`rungs::owed`), and dependent mentions inherit
    /// their exact visible binding (`rungs::decide_mentions_with_stored`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn decide_turn(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        place: Place,
        turn: &RowKey,
        observation: &Observation,
        labels: &BTreeMap<String, String>,
        stored: &[Option<Stored>],
        by_name: &ByName,
        mut mint: Option<Mint<'_>>,
    ) -> Vec<Decision> {
        let texts = message_texts(view, core, &observation.messages);
        let context: Vec<(u32, Option<Stored>)> = observation
            .context_links
            .iter()
            .map(|context| {
                // An earlier turn's link, as this act's view gives it: none when that turn is not shown.
                let link = earlier(turn, context)
                    .and_then(|earlier| link_of(view, &earlier))
                    .filter(|(row, _)| row.place.is_inside(&place))
                    .map(|(_, link)| as_shown(view, core, link));
                (context.mention, link)
            })
            .collect();
        let people = std::cell::LazyCell::new(|| {
            turn_people(view, core, turn, labels).unwrap_or_default()
        });
        let inherit = inherit(observation, &context, |target| match target {
            SpeakerTarget::Speaker => people.author,
            SpeakerTarget::Addressee => people.addressee,
        });
        // Only a label of the label map names an entity, and the map says of which KIND (the old rule of the label
        // table): any other mention (a pronoun) has no name of its own and takes its antecedent's link.
        let names: Vec<Option<Named<'_>>> = observation
            .mentions
            .iter()
            .zip(rungs::owed(&inherit, stored))
            .map(|(m, owed)| {
                let kind = labels.get(&m.label).filter(|_| owed)?;
                let name = mention_text(&texts, m.message, m.start, m.end)?;
                Some(Named { name, kind, label: &m.label })
            })
            .collect();
        let confidences: Vec<f32> = observation.mentions.iter().map(|m| m.confidence).collect();
        rungs::decide_with_ranking(
            &inherit,
            stored,
            &context,
            &names,
            &confidences,
            |named| keyed(view, core, turn, named, by_name),
            |named| {
                self.decide_name(
                    view,
                    core,
                    place,
                    turn,
                    named,
                    if self.role_words.role_word(named.name).is_some() {
                        people.author
                    } else {
                        None
                    },
                    by_name,
                    mint.as_mut(),
                )
            },
            |hits, pick| {
                let binding = rungs::binding_of(hits);
                rank(view, core, turn, binding, Rung::ExactKey, 1.0, pick)
            },
        )
    }

    /// The rungs for one name, in the old order (`rungs::decide`).
    #[allow(clippy::too_many_arguments)]
    fn decide_name(&self, view: &dyn View, core: &dyn CoreCalls, place: Place, turn: &RowKey, named: Named<'_>, author: Option<EntityId>, by_name: &ByName, mint: Option<&mut Mint<'_>>) -> (Binding, Rung, f32) {
        let role = self.role_words.role_word(named.name);
        let role_word = role.is_some();
        // FIX LINKER-ROLE-PROVISIONAL-PER-SPEAKER (old `T/provisional.rs` lines 184 to 221): a role phrase's
        // provisional row is its possessor's alone, and any other name's is nobody's. A role phrase whose turn names
        // no author finds no row and makes none: it never takes another speaker's.
        let possessor = author.filter(|_| role_word);
        let own = !role_word || possessor.is_some();
        let id = provisional_id(&place, named.kind, named.name, possessor.as_ref());
        let made = mint.as_ref().and_then(|mint| mint.made.get(&id).map(|(_, row)| row.clone()));
        // The index is checked against the row it points at, as the old lookup did (`lookup_where_in_txn`).
        let found = made.or_else(|| provisional_row(view, &id).map(|(_, row)| row)).filter(|row| own && row.kind == named.kind && row.possessor == possessor && same_name(&row.name, named.name));
        let mut keyed = keyed(view, core, turn, named, by_name);
        // The entity a "someone new" answer put for this name is found through its provisional row alone.
        let pick = found.as_ref().and_then(|row| row.someone).filter(|id| shows(view, core, id));
        keyed.extend(pick);
        // An entity the key finds and the row names is one candidate, in the key's order.
        keyed.sort();
        keyed.dedup();
        let role_hits = match (keyed.is_empty(), possessor, role) {
            (true, Some(from), Some(word)) => role_hits(view, core, from, &word, named.kind),
            _ => BTreeMap::new(),
        };
        let lookup = Lookup {
            keyed,
            provisional: found.iter().map(|row| row.id).collect(),
            role_word,
            role_hits,
            // Need G11: the sounds-like field is not searchable by a body.
            sounds_like: Vec::new(),
        };
        match (rungs::decide(&lookup), mint) {
            (Decided::Bound(binding @ Binding::Known(_), Rung::ExactKey), _) => (binding, Rung::ExactKey, 1.0),
            (Decided::Bound(binding, rung), _) => rank(view, core, turn, binding, rung, 0.5, pick),
            (Decided::Mint, Some(mint)) if own => {
                // The row of the name went with the turn that first said it: the one made anew carries the entity a
                // person confirmed the name as, and the mention is known through it as it was through the first.
                let someone = mint.confirmed.get_or_insert_with(|| super::confirmed(view, &place)).get(&id).copied().filter(|entity| shows(view, core, entity));
                let row = Provisional { id, kind: named.kind.into(), label: named.label.into(), name: named.name.into(), possessor, observation: mint.observation.clone(), someone, made_at: mint.at };
                mint.made.insert(id, (place, row));
                someone.map_or((Binding::Provisional(id), Rung::Minted, 0.0), |entity| (Binding::Known(entity), Rung::ExactKey, 1.0))
            }
            (Decided::Mint, _) => (Binding::Candidates(Vec::new()), Rung::Minted, 0.0),
        }
    }

    /// A provisional row written from its observation: its one source, so the erase of the turn (which takes the
    /// observation) takes the row and the name in it.
    pub(super) fn put_provisional(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, place: Place, row: &Provisional) -> Result<Batch, Refusal> {
        let key = provisional_key(&row.id, &row.observation);
        let draft = Draft::in_form(key, kinds::PROVISIONAL, place, row).map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "the provisional row does not encode"))?;
        core.memory().put_table_row(view, self.kind(&kinds::PROVISIONAL), &writer(cx, core), draft, std::slice::from_ref(&row.observation))
    }

    /// A link written with its sources: the turn's observation and every entity it binds that this act is shown; an
    /// erase of any of them takes it. A provisional row is no row of Memory and is named by no lineage: the link
    /// names it by id.
    pub(super) fn put_link(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, link: &Link, place: Place) -> Result<Batch, Refusal> {
        let mut sources = vec![link.observation.clone()];
        sources.extend(rungs::entities(&link.binding).iter().map(super::entity_key).filter(|key| view.get(key).is_some()));
        let (key, _) = super::link_entry(view, &link.mention);
        let draft = Draft::in_form(key, kinds::LINK, place, link).map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "the link does not encode"))?;
        core.memory().put_table_row(view, self.kind(&kinds::LINK), &writer(cx, core), draft, &sources)
    }
}

impl ResolveBody {
    /// The provisional row of a link's mention, made anew from the mention's OWN observation as `tag.read` gives it
    /// now (old `T/provisional.rs` lines 278 to 343: a provisional entity whose origin turn went moves to a turn
    /// that still names it). `None` when the observation is not shown, is stale, or no longer holds the mention.
    pub(super) fn row_anew(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, link: &Link, place: Place) -> Result<Option<Provisional>, Refusal> {
        let read = tag_read(core, &link.mention.turn, place)?;
        Ok(read.and_then(|read| self.row_of(cx, view, core, &read, link, place)))
    }

    /// The same from a reading of the link's turn that is at hand. `None` also for a mention with
    /// no name of its own (a pronoun: no label of the map is its label), which has no row.
    pub(super) fn row_of(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        (turn, observation, labels): &TagRead,
        link: &Link,
        place: Place,
    ) -> Option<Provisional> {
        let texts = message_texts(view, core, &observation.messages);
        let said = &observation.mentions[position(observation, &link.mention)?];
        let kind = labels.get(&said.label)?;
        let name = mention_text(&texts, said.message, said.start, said.end)?;
        let role = self.role_words.role_word(name).is_some();
        let possessor = if role {
            turn_people(view, core, turn, labels).and_then(|people| people.author)
        } else {
            None
        };
        let mut id = provisional_id(&place, kind, name, possessor.as_ref());
        if role && possessor.is_none() {
            id = crate::forms::authorless_role_id(id, &link.observation);
        }
        Some(Provisional {
            id,
            kind: kind.clone(),
            label: said.label.clone(),
            name: name.into(),
            possessor,
            observation: link.observation.clone(),
            someone: None,
            made_at: cx.at,
        })
    }
}

/// A stored link as the mentions that go back to it take it: its binding as this act is shown it.
pub(super) fn as_shown(view: &dyn View, core: &dyn CoreCalls, link: Link) -> Stored {
    let shown = rungs::for_reader(&link.binding, |entity| shows(view, core, entity));
    Stored { shown, link }
}

/// The mention of an earlier turn a context link of `turn` names; none when it names `turn` itself.
fn earlier(turn: &RowKey, context: &ContextLink) -> Option<MentionAt> {
    (context.turn != *turn).then(|| MentionAt {
        turn: context.turn.clone(),
        message: context.message,
        start: context.start,
        end: context.end,
    })
}

/// Where each mention of an observation takes its link from, in the one order of
/// `rungs::inherited_from`; `context` holds the link of the mention each context link names.
fn inherit(
    observation: &Observation,
    context: &[(u32, Option<Stored>)],
    speaker: impl Fn(SpeakerTarget) -> Option<EntityId>,
) -> Vec<Option<Inherit>> {
    let antecedent = |mention: &Mention| mention.antecedent.as_ref().map(|back| back.mention);
    let shown = |link: &Stored| link.shown.clone();
    let context: Vec<(u32, Option<Binding>)> = context
        .iter()
        .map(|(mention, link)| (*mention, link.as_ref().map(shown)))
        .collect();
    let antecedents = observation.mentions.iter().map(antecedent).collect();
    let mut slots = rungs::inherited_from(antecedents, &context, &[]);
    for link in &observation.speaker_links {
        if let Some(slot) = slots.get_mut(link.mention as usize) {
            let who = speaker(link.target);
            *slot = Some(who.map_or(Inherit::Nobody, |id| Inherit::Speaker(id, link.confidence)));
        }
    }
    slots
}

/// The place of a mention among those of an observation of its turn. `None`: it holds no such one.
pub(super) fn position(observation: &Observation, mention: &MentionAt) -> Option<usize> {
    let at = (mention.message, mention.start, mention.end);
    observation
        .mentions
        .iter()
        .position(|m| (m.message, m.start, m.end) == at)
}

/// The mention that a mention of a reading goes back to, in the same order: an earlier one of its
/// turn, or one of an earlier turn. `None` when it goes back to none, or to the turn's speaker.
pub(super) fn antecedent_of(
    (turn, observation, _): &TagRead,
    mention: &MentionAt,
) -> Option<MentionAt> {
    let at = position(observation, mention)?;
    let links = &observation.context_links;
    let context: Vec<(u32, Option<Stored>)> =
        links.iter().map(|link| (link.mention, None)).collect();
    match inherit(observation, &context, |_| None).into_iter().nth(at)?? {
        Inherit::InTurn(from) => {
            let Mention {
                message,
                start,
                end,
                ..
            } = observation.mentions[from];
            Some(MentionAt {
                turn: turn.clone(),
                message,
                start,
                end,
            })
        }
        Inherit::Link(_) => earlier(
            turn,
            links.iter().rfind(|link| link.mention as usize == at)?,
        ),
        Inherit::Nobody | Inherit::Speaker(..) => None,
    }
}

/// The mentions of an observation, as places in the turn.
pub(super) fn mentions_of(turn: &RowKey, observation: &Observation) -> Vec<MentionAt> {
    observation.mentions.iter().map(|m| MentionAt { turn: turn.clone(), message: m.message, start: m.start, end: m.end }).collect()
}

/// The most messages of one turn this code reads (a ceiling in code; a turn naming more is read as having none).
pub const MESSAGES_CEILING: usize = 4_096;

/// Texts in the tagger's order. Keeper offsets refer to the message's unmodified text; its key
/// starts with a conversation id, not an entity id. An unseen or unreadable row keeps its slot.
pub(super) fn message_texts(
    view: &dyn View,
    core: &dyn CoreCalls,
    messages: &[RowKey],
) -> Vec<Option<String>> {
    if messages.len() > MESSAGES_CEILING {
        return Vec::new();
    }
    messages
        .iter()
        .map(|key| {
            if key.table == TABLE_TURN {
                return Some(view.get(key)?.read_in_form::<TurnBody>().ok()?.text);
            }
            if key.table == TABLE_MESSAGE {
                let row = view.get(key)?;
                return Some(row.read_in_form::<MessageBody>().ok()?.text);
            }
            Id::from_stored(key.key.get(..33)?)
                .and_then(|id| core.memory().read_document(view, EntityId(id)))
        })
        .collect()
}

/// The text of one mention: its message's text at its byte offsets, trimmed; `None` when there is none.
pub(super) fn mention_text(texts: &[Option<String>], message: u32, start: u32, end: u32) -> Option<&str> {
    texts.get(message as usize)?.as_deref()?.get(start as usize..end as usize).map(str::trim).filter(|name| !name.is_empty())
}

/// What `tag.read` gave for one turn: the turn, its observation and the label map in force.
pub(super) type TagRead = (RowKey, Observation, BTreeMap<String, String>);

/// The tagger's current observation of a turn, through `tag.read` (never the record), asked at `place` with a
/// turn's key or an observation's key as heard. `Ok(None)` when there is none the act is shown or it is stale. An
/// answer that does not read as the published form is REFUSED with `resolve.observation_unreadable`, never passed
/// over: a drift of the forms must not look like work done.
pub(super) fn tag_read(core: &dyn CoreCalls, key: &RowKey, place: Place) -> Result<Option<TagRead>, Refusal> {
    let args = postcard::to_allocvec(&ReadArgs { turns: vec![key.clone()] }).expect("plain data");
    let InnerCall::Done(bytes) = core.call_verb(&TAG_READ, &ActInput { place: Some(place), args, ..ActInput::default() }.encode()) else { return Ok(None) };
    let read: ReadOutput = postcard::from_bytes(&bytes).map_err(|_| Refusal::new(crate::words::OBSERVATION_UNREADABLE, "the answer of tag.read does not read as the form tag publishes"))?;
    Ok(read.turns.into_iter().next().filter(|seen| seen.state == Freshness::Current).map(|seen| (seen.turn, seen.observation, read.labels)))
}


/// The key's real entities for a name: the entities OF THE KIND the label map names that go by that name, by their
/// label or an alias (`rungs::is_called`; old `T/provisional.rs` line 141: the lookups are by kind; a person's
/// mention is not known by a place's or a message's label). Need G11: the core's read by a field's exact value, with
/// archived rows, is not built; the word search and the read of the kind's entities, joined, stand for the key until
/// it is, and an archived entity is not found.
fn keyed(view: &dyn View, core: &dyn CoreCalls, turn: &RowKey, named: Named<'_>, by_name: &ByName) -> Vec<EntityId> {
    let include_aliases = rungs::matches_aliases(named.label, named.kind);
    let query = Query {
        words: Some(named.name.to_string()),
        tables: vec![TABLE_ENTITY],
        limit: SEARCH_CEILING,
        ..Query::default()
    };
    let hits = core.memory().plain_search(view, &query);
    let mut found: Vec<EntityId> = hits
        .into_iter()
        .filter(|found| rungs::finds(&found.row, named.label, named.kind, named.name))
        .filter_map(|found| Id::from_stored(found.hit.row.key.get(..33)?).map(EntityId))
        .collect();
    // The search alone may miss an entity of the name. It takes no kind, so its cut comes BEFORE the filter by kind:
    // one that came back full may have lost the entity among turns and messages that say the name. And the word
    // index does not hold every entity: a kind may declare no words, and a row back from the archive is indexed at a
    // later tick. One the search does find must not pass for the only one, so the entities of the kind are always
    // read too, once for the act (until need G11 gives the read by a field's exact value).
    if let Ok(kind) = Name::parse(named.kind) {
        found.extend(by_name.named(view, core, kind, include_aliases, named.name));
    }
    found.retain(|entity| super::entity_key(entity) != *turn);
    found.sort();
    found.dedup();
    found
}

/// The provisional row of an id as this act's view gives it, with its place: one read by the prefix of its id (the
/// first in key order, should two acts that were not shown each other's row each have made one).
pub(super) fn provisional_row(view: &dyn View, id: &Id) -> Option<(Place, Provisional)> {
    view.scan(&kinds::PROVISIONAL, &id.to_stored()).into_iter().filter(|(_, row)| row.kind == kinds::PROVISIONAL).find_map(|(_, row)| Some((row.place, row.read_in_form::<Provisional>().ok().filter(|form| form.id == *id)?)))
}

/// Role relations are outgoing from the possessor. Only the role word itself (the last
/// segment of a qualified relation) counts. An edge has no approval field: only a full
/// weight relationship stated by a human suffices by itself, never a model's suggestion.
fn role_hits(
    view: &dyn View,
    core: &dyn CoreCalls,
    from: EntityId,
    word: &str,
    kind: &str,
) -> BTreeMap<EntityId, bool> {
    let edges = core.memory().read_rows_after(
        view,
        &TABLE_EDGE,
        &Filter::default(),
        &from.0.to_stored(),
        None,
        0,
    );
    let mut hits = BTreeMap::new();
    for edge in edges.iter().filter_map(|seen| seen.row.read::<EdgeBody>()) {
        if edge.from != from || edge.relation.as_str().rsplit('.').next() != Some(word)
            || !edge.weight.is_finite() || edge.weight <= 0.0
        {
            continue;
        }
        let person = core.memory().read_row(view, &super::entity_key(&edge.to));
        if person.is_some_and(|row| row.kind.as_str() == kind) {
            let sure = edge.writer.class == WriterClass::Human && edge.weight >= 1.0;
            *hits.entry(edge.to).or_default() |= sure;
        }
    }
    hits
}

/// The old vector evidence floor and linker's lead in thousandths (NOTES.md).
const VECTOR_FLOOR: f32 = 0.3;
const VECTOR_MARGIN_MILLI: i64 = 50;

/// A saved choice may narrow the candidates. A vector may only reorder them.
fn rank(
    view: &dyn View,
    core: &dyn CoreCalls,
    turn: &RowKey,
    binding: Binding,
    rung: Rung,
    confidence: f32,
    pick: Option<EntityId>,
) -> (Binding, Rung, f32) {
    let (binding, picked) = rungs::hinted(binding, pick);
    if picked {
        return (binding, Rung::Hint, 1.0);
    }
    if let Binding::Candidates(ids) = &binding
        && let Some(ranked) = vector_order(view, core, turn, ids)
    {
        return (Binding::Candidates(ranked), Rung::Vector, confidence);
    }
    (binding, rung, confidence)
}

/// A private description, even one this reader can see, cannot tilt a public order.
/// Memory checks the view for both the query and every candidate's stored vector.
pub(super) fn vector_order(
    view: &dyn View,
    core: &dyn CoreCalls,
    turn: &RowKey,
    ids: &[EntityId],
) -> Option<Vec<EntityId>> {
    if ids.len() < 2 {
        return None;
    }
    let memory = core.memory();
    let (query, space) = memory.stored_vector(view, turn)?;
    let mut candidates = Vec::with_capacity(ids.len());
    for entity in ids {
        let key = super::entity_key(entity);
        if memory.read_row(view, &key)?.read::<EntityBody>()?.level != level::PUBLIC {
            return None;
        }
        let (vector, own_space) = memory.stored_vector(view, &key)?;
        if own_space != space || vector.len() != query.len() {
            return None;
        }
        candidates.push((*entity, Some(vector)));
    }
    rungs::rank_by_vector(&query, &candidates, VECTOR_FLOOR, VECTOR_MARGIN_MILLI)
}

#[derive(Default)]
struct TurnPeople {
    author: Option<EntityId>,
    addressee: Option<EntityId>,
}

/// A turn may name somebody the reader cannot see. Check each person independently, and
/// require a single addressee *before* narrowing: a group never becomes one person's "you".
fn turn_people(
    view: &dyn View,
    core: &dyn CoreCalls,
    turn: &RowKey,
    labels: &BTreeMap<String, String>,
) -> Option<TurnPeople> {
    let row = core.memory().read_row(view, turn)?;
    let visible = |id| {
        let entity = EntityId(id);
        let row = core.memory().read_row(view, &super::entity_key(&entity))?;
        let kind = row.kind.as_str();
        let person = kind == rungs::PEOPLE_PERSON_KIND
            || kind == "memory.contact"
            || labels.get(rungs::PERSON_LABEL).is_some_and(|mapped| mapped == kind);
        person.then_some(entity)
    };
    if turn.table == TABLE_TURN {
        let body = row.read_in_form::<TurnBody>().ok()?;
        // Talk's TurnKept.addressed_to is omitted when empty. Never infer it from the caller.
        let addressed = core_pack_api::rows::form::field::<Vec<Id>>(&body.kept, "addressed_to");
        let addressee = match addressed.as_deref() {
            Ok([one]) => visible(*one),
            _ => None,
        };
        return Some(TurnPeople { author: visible(body.author), addressee });
    }
    // Older turns are entities with the author's stored id in hex.
    let body = row.read::<EntityBody>()?;
    let hex = body.fields.get("author")?;
    let bytes = core_pack_api::base::hex::decode_any_case::<33>(hex)?;
    Some(TurnPeople { author: visible(Id::from_stored(&bytes)?), addressee: None })
}

#[test]
fn message_texts_reads_keeper_conversation_message_body_and_preserves_entity_fixture() {
    use crate::forms::{ReadArgs, ReadOutput};
    use crate::{tag_stand_in as tag, verbs};
    use core_pack_api::rows::conversation::{
        ConversationId, MessageBody, MessageId, TABLE_MESSAGE, TurnId, message_key, turn_key,
    };
    use proofs_host::models::{Rows, id, stamp};
    use proofs_host::{Build, Steered, Steps, Vault};

    let home = Place::whole_world(id("home"));
    let steps = Steps::default();
    let build = Build::default()
        .with_pack(tag::declaration(), tag::body())
        .with_pack(
            crate::declaration(),
            Steered::new(crate::body(), steps.clone()),
        );
    let mut vault = Vault::open(build);
    vault.install(&tag::declaration());
    vault.install(&crate::declaration());
    let legacy = "the entity document";
    let (_, document): (Id, Id) = vault.owner(tag::PUT_TURN, &tag::Text(legacy.into()), home);
    let person = "Zoë Li";
    let who: Id = vault.owner(tag::PUT_PERSON, &tag::Text(person.into()), home);

    // Give the conversation the document's id: even a hidden message must not read that document.
    let conversation = ConversationId(document);
    let turn = TurnId::of(&[b"turn"]);
    let message = message_key(conversation, turn, MessageId::of(&[b"message"]));
    let text = "  Café: Zoë Li!\n";
    let body = MessageBody {
        conversation,
        turn,
        order: 0,
        text: text.into(),
        level: core_pack_api::rows::scope::level::PRIVATE,
        kept: Vec::new(),
    };
    let draft = Draft::in_form(message.clone(), TABLE_MESSAGE, home, &body).unwrap();
    let unreadable = message_key(conversation, turn, MessageId::of(&[b"unreadable"]));
    let bad = Draft::new(unreadable.clone(), TABLE_MESSAGE, home, Vec::new());
    let shown = Rows([bad.stamped(&stamp("bad")), draft.stamped(&stamp("message"))].into());

    steps.next(verbs::READ, move |call| {
        let texts = message_texts(&shown, call.core, &[unreadable, message.clone()]);
        assert_eq!(texts, [None, Some(text.to_owned())]);
        let start = text.find(person).unwrap() as u32;
        let name = mention_text(&texts, 1, start, start + person.len() as u32).unwrap();
        assert_eq!(name, person);
        let (binding, rung, _) = crate::body().decide_name(
            call.view,
            call.core,
            home,
            &turn_key(conversation, turn),
            Named {
                name,
                kind: tag::PERSON.as_str(),
                label: "person",
            },
            None,
            &ByName::default(),
            None,
        );
        assert_eq!(
            (binding, rung),
            (Binding::Known(EntityId(who)), Rung::ExactKey)
        );

        let keys = [message, RowKey::by_id(TABLE_ENTITY, document)];
        let narrowed = message_texts(call.view, call.core, &keys);
        assert_eq!(narrowed, [None, Some(legacy.to_owned())]);
        call.answer()
    });
    let _: ReadOutput = vault.owner(verbs::READ, &ReadArgs::Turns(vec![]), home);
}
