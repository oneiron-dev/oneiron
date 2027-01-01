//! The compiled body of the pack `consolidate`. Reads go through the act's view and Memory's reads; a strength row
//! and a marker are written by Memory's moves; an archive and a restore are Memory's own verbs, called nested.

use crate::declaration::declaration;
use crate::forms::*;
use crate::paging::page_in_windows;
use crate::plan::{PlanCandidate, PlanHead, PlanRules, SourceRead, plan_round, quote_at_span};
use crate::strength::{ArchiveCandidate, ArchivePolicy, StrengthScales, StrengthWeights, archive_fence, offered_to_archive, signals_from_evidence, strength_score};
use crate::trust::{TurnRole, source_meet, turn_trust_class};
use crate::{PACK, cohort, evidence, keys, kinds, lanes, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{MessageBody, TABLE_MESSAGE, TABLE_TURN, TurnBody};
use core_pack_api::rows::memory::{
    ApprovalState, BeliefState, ClaimBody, EntityBody, EntityId, Filter, NewClaim, RecordBody,
    Source, SourcesOf, Stake, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer,
    WriterClass, claim_of_key,
};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::rows::words::TABLE_LINEAGE;
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[path = "settlement.rs"]
mod settlement;

/// `entity-resolution`'s read of a name, and the kind of the entity its "someone new" answer puts, which says in its
/// field `kind` what it stands for. Another pack's, by name alone: this pack works without it.
pub(crate) const RESOLVE_BIND_NAME: Name = Name::new("resolve.bind_name");
const RESOLVE_SOMEONE: Name = Name::new("resolve.someone");

/// The purpose of a cohort by exact key, of the cursor's key and of a marker's origin.
const EXACT_COHORT: Purpose = Purpose::new("consolidate.cohort.exact");
const CURSOR_KEY: Purpose = Purpose::new("consolidate.cursor.key");
const MARKER_ORIGIN: Purpose = Purpose::new("consolidate.marker.origin");

/// The purposes of the ids this pack makes.
pub const PURPOSES: &[Purpose] = &[cohort::COHORT_PURPOSE, evidence::BUCKET_PURPOSE, EXACT_COHORT, CURSOR_KEY, MARKER_ORIGIN];

/// A page of a read when the caller names no size.
pub const PAGE: usize = 64;
/// Ceilings in code that keep the process alive (rule 5 of the core page), set high, not policy: the claims one run
/// of the upkeep counts (the next run goes on from the cursor); the claims one read takes in (those of one subject, or
/// those `consolidate.health` counts at one place: a person may be the subject of tens of thousands); the rows one
/// page answers.
pub const CLAIMS_PER_RUN_AT_MOST: usize = 4_096;
pub const CLAIMS_OF_ONE_READ_AT_MOST: usize = 65_536;
pub const PAGE_AT_MOST: usize = 2_048;
/// The citations of one candidate a round reads, each one read of a row (rule 5: a count the caller chose).
pub const CITATIONS_PER_CANDIDATE_AT_MOST: usize = 1_024;

/// The predicate of a marker that the upkeep opens where one claim has two live replacements.
pub const TWO_LIVE_REPLACEMENTS: Name = Name::new("consolidate.conflict.two_live_replacements");

// CHOICE[CONS-SCALES]: the old shipped scales (`strength_defaults.json`) are not in the old tree as read; until a
// Setting is ruled for them the prior of every predicate is one half, ten sources fill the frequency, five
// writers the variety, and the recency window is the archive's quiet time. One line for the lead.
fn scales(quiet_ms: u64) -> StrengthScales {
    StrengthScales { type_priors: BTreeMap::new(), default_type_prior: 0.5, frequency_scale: 10, diversity_scale: 5, recency_window_ms: quiet_ms.max(1) }
}

/// The key of the strength row of the claim at `claim`: the claim's stored key, then `/strength`.
pub fn strength_key(claim: &RowKey) -> RowKey {
    let mut key = Vec::with_capacity(claim.key.len() + 9);
    key.extend_from_slice(&claim.key);
    key.extend_from_slice(b"/strength");
    RowKey::new(kinds::TABLE_STRENGTH, key)
}

fn push_varint(out: &mut Vec<u8>, mut value: usize) {
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn lineage_key_for(key: &RowKey) -> RowKey {
    let table = key.table.as_str().as_bytes();
    let mut out = Vec::with_capacity(table.len() + key.key.len() + 2);
    push_varint(&mut out, table.len());
    out.extend_from_slice(table);
    push_varint(&mut out, key.key.len());
    out.extend_from_slice(&key.key);
    RowKey::new(TABLE_LINEAGE, out)
}

/// The key of the mark that a claim was restored: the claim's stored key, then `/restored`.
pub fn restored_key(claim: &RowKey) -> RowKey {
    RowKey::new(kinds::TABLE_RESTORED, [claim.key.as_slice(), b"/restored"].concat())
}

/// The key of the job's one cursor. Only the job's own act writes it (a manual upkeep reads and moves no cursor).
fn job_cursor_key() -> RowKey {
    RowKey::by_id(kinds::TABLE_CURSOR, Id::of(CURSOR_KEY, &[b"the upkeep's job"]))
}

/// The index among the claims a run read (in key order, so one subject's claims stand together) of the first claim
/// about `subject`: where a run stops before a subject it could not finish, a refused strength write and a refused
/// read of the subject's claims alike. `None` when no claim of it was read.
pub fn stop_before_subject<'a>(read: impl IntoIterator<Item = &'a RowKey>, subject: EntityId) -> Option<usize> {
    read.into_iter().position(|key| claim_of_key(key).is_some_and(|(of, _)| of == subject))
}

/// The claim a cursor row is written from: the one whose key it holds to go on after, if any.
pub fn cursor_written_from(cursor: &CursorRow) -> Option<RowKey> {
    cursor.after.as_ref().map(|after| RowKey::new(TABLE_CLAIM, after.clone()))
}

/// The claims one run of the upkeep counts: written from the cursor's moment (inclusive) until the moment its pass
/// began (exclusive). The cutoff is fixed when the pass begins and kept in the cursor row while the pass goes on, so
/// a claim written after the pass began is counted by the next pass, once, whatever its key.
pub fn pass_window(cursor: &CursorRow, at: u64) -> Window {
    Window { from: Some(Moment(cursor.counted_until)), until: Some(Moment(cursor.pass_began.unwrap_or(at))) }
}

/// The one moment from which a claim is quiet: its last activity plus the quiet time, or the end of a restore's
/// fresh quiet window when that is later. The strength page and the archive read this one deadline.
pub fn quiet_from(last_activity: u64, quiet_until: Option<u64>, quiet_ms: u64) -> u64 {
    last_activity.saturating_add(quiet_ms).max(quiet_until.unwrap_or(0))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms encode")
}

fn read_only<T: Serialize>(output: &T) -> Answer {
    Answer { output: encode(output), batch: Batch::new(), ..Answer::default() }
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::SETTING_UNREADABLE, format!("the value of {what} does not read as its type"))
}

/// The claims one call may name a head among: believed and approved, of no kind of this pack.
fn is_head(row: &Row, claim: &ClaimBody) -> bool {
    !row.kind.is_under(&PACK) && claim.belief == BeliefState::Believed && claim.approval == ApprovalState::Approved
}

fn cached_row<'c>(
    view: &dyn View,
    core: &dyn CoreCalls,
    row_cache: &'c mut HashMap<RowKey, Option<Row>>,
    key: &RowKey,
) -> Option<&'c Row> {
    row_cache
        .entry(key.clone())
        .or_insert_with(|| core.memory().read_row(view, key))
        .as_ref()
}

/// Caches are confined to one settlement view. A witness (e.g. the subject)
/// may live at a wider place, so only text and evidence request a scoped row.
struct RoundReads<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    rows: HashMap<RowKey, Option<Row>>,
    texts: HashMap<RowKey, Option<String>>,
    /// The entities at the round's place by each name they go by.
    entities: Option<HashMap<String, Vec<(Name, EntityId)>>>,
    /// What `resolve.bind_name` gave, by the kind, the name and the source it was read in.
    bound: HashMap<(String, String, RowKey), Option<EntityId>>,
}

impl RoundReads<'_> {
    fn at_place(&mut self, key: &RowKey) -> Option<&Row> {
        cached_row(self.view, self.core, &mut self.rows, key)
            .filter(|row| row.place.is_inside(&self.cx.place))
    }

    fn text(&mut self, key: &RowKey) -> Option<&str> {
        self.texts.entry(key.clone()).or_insert_with(|| {
            let row = cached_row(self.view, self.core, &mut self.rows, key)
                .filter(|row| row.place.is_inside(&self.cx.place))?;
            if key.table == TABLE_RECORD {
                row.read::<RecordBody>().map(|body| body.text)
            } else if key.table == TABLE_TURN {
                row.read_in_form::<TurnBody>().ok().map(|body| body.text)
            } else if key.table == TABLE_MESSAGE {
                row.read_in_form::<MessageBody>().ok().map(|body| body.text)
            } else if key.table == TABLE_ENTITY {
                let id = Id::from_stored(&key.key)?;
                self.core.memory().read_document(self.view, EntityId(id))
            } else {
                None
            }
        }).as_deref()
    }

    fn plan(&mut self, candidate: &Candidate) -> PlanCandidate {
        let same_place = candidate.place == self.cx.place;
        let (read, age_ms) = if same_place {
            self.source_read(candidate)
        } else {
            (SourceRead::NotOnePlace, 0)
        };
        let subject = match &candidate.subject {
            Subject::Entity { entity } if entity.table == TABLE_ENTITY => Id::from_stored(&entity.key).map(EntityId),
            // A name is looked for only for a candidate that stands on its quote: any other is refused whoever it is about.
            Subject::Named { kind, name } if same_place && read == SourceRead::QuoteAtSpan => self.named(kind, name, candidate),
            _ => None,
        };
        let labels: Vec<_> = [&candidate.source.key, &candidate.text_row]
            .into_iter()
            .chain(candidate.evidence.iter().map(|cited| &cited.text.key))
            .filter_map(|key| self.at_place(key)?.read::<RecordBody>().map(|body| body.source))
            .collect();
        PlanCandidate {
            subject,
            predicate: candidate.predicate.clone(),
            value: candidate.value.clone(),
            place: candidate.place,
            source: candidate.source.key.clone(),
            evidence: candidate_evidence(candidate.speaker, candidate.imported, &labels),
            read,
            age_ms,
        }
    }

    fn source_read(&mut self, candidate: &Candidate) -> (SourceRead, u64) {
        let now = self.cx.at.0;
        let Some(source) = self.at_place(&candidate.source.key) else {
            return (SourceRead::NotShown, 0);
        };
        let age_ms = now.saturating_sub(source.stamp.when.0);
        if source.place != candidate.place {
            return (SourceRead::NotOnePlace, age_ms);
        }
        if source.version() != candidate.source.version {
            return (SourceRead::Moved, age_ms);
        }
        for cited in &candidate.evidence {
            match self.at_place(&cited.text.key) {
                None => return (SourceRead::NotShown, age_ms),
                Some(row) if row.version() != cited.text.version => return (SourceRead::Moved, age_ms),
                Some(row) if row.place != candidate.place => return (SourceRead::NotOnePlace, age_ms),
                Some(_) => {}
            }
        }
        for witness in &candidate.witnesses {
            match cached_row(self.view, self.core, &mut self.rows, &witness.key) {
                None => return (SourceRead::NotShown, age_ms),
                Some(row) if row.version() != witness.version => return (SourceRead::Moved, age_ms),
                Some(_) => {}
            }
        }
        // The text must be one of the rows just checked for visibility, version and place.
        if candidate.text_row != candidate.source.key && !candidate.evidence.iter().any(|c| c.text.key == candidate.text_row) {
            return (SourceRead::Moved, age_ms);
        }
        for cited in &candidate.evidence {
            let span = cited.quote.start as usize..cited.quote.end as usize;
            if self.text(&cited.text.key).and_then(|text| text.get(span)).is_none_or(str::is_empty) {
                return (SourceRead::QuoteMissing, age_ms);
            }
        }
        let read = match self.text(&candidate.text_row) {
            None => SourceRead::NotShown,
            Some(text) if quote_at_span(text, candidate.passage, candidate.quote) => SourceRead::QuoteAtSpan,
            Some(_) => SourceRead::QuoteMissing,
        };
        (read, age_ms)
    }

    /// The one entity at the round's place a name stands for: by its own names, else as `entity-resolution` knows it,
    /// else the entity the words were written in. No entity is ever made here.
    fn named(&mut self, kind: &str, name: &str, candidate: &Candidate) -> Option<EntityId> {
        let source_key = &candidate.source.key;
        let folded = normal_form(name);
        if !folded.is_empty() {
            let by_name = self.entities.get_or_insert_with(|| {
                let filter = Filter {
                    inside: Some(self.cx.place),
                    ..Filter::default()
                };
                let mut map: HashMap<String, Vec<(Name, EntityId)>> = HashMap::new();
                for seen in self.core.memory().read_rows(self.view, &TABLE_ENTITY, &filter, 0) {
                    if seen.row.place != self.cx.place {
                        continue;
                    }
                    let Some(id) = Id::from_stored(&seen.key.key).map(EntityId) else {
                        continue;
                    };
                    let Some(body) = seen.row.read::<EntityBody>() else {
                        continue;
                    };
                    // One entity is one answer, by however many of its names it is found.
                    let names: BTreeSet<String> = names_of(&body).map(normal_form).filter(|name| !name.is_empty()).collect();
                    for name in names {
                        map.entry(name).or_default().push((body.kind.clone(), id));
                    }
                }
                map
            });
            let matched: BTreeSet<EntityId> = by_name
                .get(&folded)
                .into_iter()
                .flatten()
                .filter(|(entity_kind, _)| entity_kind_matches(entity_kind.as_str(), kind))
                .map(|(_, id)| *id)
                .collect();
            let found = match matched.len() {
                0 => self.bound_name(kind, &folded, candidate),
                1 => matched.first().copied(),
                // Two of one name here: nobody else's answer makes it one.
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        let place = self.cx.place;
        if source_key.table == TABLE_ENTITY
            && self.at_place(source_key)
                .is_some_and(|row| row.place == place && row.read::<EntityBody>().is_some())
        {
            return Id::from_stored(&source_key.key).map(EntityId);
        }
        None
    }

    /// The name as `entity-resolution` knows it (a name a person confirmed as someone new, which no label gives
    /// away). Asked once a round for each name and source. Without that pack, or without its power, nobody is known.
    fn bound_name(&mut self, kind: &str, name: &str, candidate: &Candidate) -> Option<EntityId> {
        let asked = (kind.trim().to_lowercase(), name.to_owned(), candidate.source.key.clone());
        if let Some(known) = self.bound.get(&asked) {
            return *known;
        }
        let found = self.ask_bound_name(kind, name, &candidate.source);
        self.bound.insert(asked, found);
        found
    }

    fn ask_bound_name(&self, kind: &str, name: &str, source: &SourceAt) -> Option<EntityId> {
        let args = encode(&BindNameArgs { kind: kind.into(), name: name.into(), witnesses: vec![source.clone()] });
        let InnerCall::Done(bytes) = self.core.call_verb(&RESOLVE_BIND_NAME, &ActInput { args, ..ActInput::default() }.encode()) else {
            return None;
        };
        let BindName::Known(entity) = postcard::from_bytes::<BindNameOutput>(&bytes).ok()?.bind else { return None };
        // Another pack's answer is taken as far as this act is itself shown it: the entity, here, of the kind asked.
        let row = self.core.memory().read_row(self.view, &RowKey::by_id(TABLE_ENTITY, entity.0))?;
        let body = row.read::<EntityBody>()?;
        let of_kind = if row.kind == RESOLVE_SOMEONE {
            body.fields.get("kind").is_some_and(|stood_for| entity_kind_matches(stood_for, kind))
        } else {
            entity_kind_matches(row.kind.as_str(), kind)
        };
        (row.place == self.cx.place && of_kind).then_some(entity)
    }
}

/// A name as two writings of it are compared: lower case, its parts joined by one space (as `entity-resolution`).
fn normal_form(name: &str) -> String {
    name.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// Whether a kind names a person: one whose other names (`alias.<decimal>`) are its own as its label is.
fn is_person_kind(kind: &str) -> bool {
    kind == "memory.contact" || kind.rsplit('.').next().is_some_and(|last| last.eq_ignore_ascii_case("person"))
}

/// The names an entity is found by: its label, and a person's aliases.
fn names_of(body: &EntityBody) -> impl Iterator<Item = &str> {
    let is_alias = |field: &str| {
        field.strip_prefix("alias.").is_some_and(|n| !n.is_empty() && n.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let person = is_person_kind(body.kind.as_str());
    let aliases = body.fields.iter().filter(move |(field, _)| person && is_alias(field)).map(|(_, name)| name.as_str());
    std::iter::once(body.label.as_str()).chain(aliases)
}

/// The compiled body. It holds its own declaration, so the defaults of its keys are read from the one source.
#[derive(Clone, Debug)]
pub struct ConsolidateBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for ConsolidateBody {
    fn default() -> Self {
        Self::new()
    }
}

impl ConsolidateBody {
    pub fn new() -> ConsolidateBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ConsolidateBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).expect("a declared verb");
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("the input of {verb} does not read as its form: {e}")))
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("a declared kind")
    }

    /// The value in force of a key, or its default.
    fn value(&self, cx: &ActContext, key: &Name) -> Value {
        cx.settings.get(key).cloned().or_else(|| self.declaration.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone())).expect("a declared key")
    }

    fn int(&self, cx: &ActContext, key: &Name) -> Result<u64, Refusal> {
        self.value(cx, key).as_int().and_then(|n| u64::try_from(n).ok()).ok_or_else(|| unreadable(key.as_str()))
    }

    fn archive_policy(&self, cx: &ActContext) -> Result<ArchivePolicy, Refusal> {
        Ok(ArchivePolicy { archive_below: self.int(cx, &keys::ARCHIVE_BELOW)?.min(1000) as f64 / 1000.0, quiet_ms: self.int(cx, &keys::ARCHIVE_QUIET_MS)?.max(1) })
    }

    fn weights(&self, cx: &ActContext) -> Result<StrengthWeights, Refusal> {
        let value = self.value(cx, &keys::STRENGTH_W);
        let map = value.as_map().ok_or_else(|| unreadable(keys::STRENGTH_W.as_str()))?;
        let part = |name: &str| map.get(name).and_then(Value::as_int).map(|n| n as f64 / 1000.0).ok_or_else(|| unreadable(keys::STRENGTH_W.as_str()));
        Ok(StrengthWeights { type_prior: part("type")?, frequency: part("frequency")?, recency: part("recency")?, diversity: part("variety")? })
    }

    /// The place an act is cut to: none for the pack's own job, which is judged for the whole vault; the call's
    /// place for every other caller (a row out of reach is a row that is not there).
    fn cut(&self, cx: &ActContext) -> Option<Place> {
        (!cx.is_own_act_of(&PACK)).then_some(cx.place)
    }

    fn reaches(&self, cx: &ActContext, place: &Place) -> bool {
        self.cut(cx).is_none_or(|cut| place.is_inside(&cut))
    }

    /// Every claim about `subject` that the act's view gives inside the act's reach, with its key.
    fn claims_about(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, subject: EntityId) -> Result<Vec<(RowKey, Row, ClaimBody)>, Refusal> {
        let filter = Filter { inside: self.cut(cx), ..Filter::default() };
        let seen = core.memory().read_rows_after(view, &TABLE_CLAIM, &filter, &subject.0.to_stored(), None, CLAIMS_OF_ONE_READ_AT_MOST + 1);
        if seen.len() > CLAIMS_OF_ONE_READ_AT_MOST {
            return Err(Refusal::new(words::OVER_CEILING, format!("at most {CLAIMS_OF_ONE_READ_AT_MOST} claims about one subject in one call")));
        }
        seen.into_iter().map(|s| {
            let body = s.row.read::<ClaimBody>()
                .ok_or_else(|| Refusal::new(words::NOT_SHOWN, "unreadable claim"))?;
            Ok((s.key, s.row, body))
        }).collect()
    }

    /// True when the act's view gives every source the row at `key` names, as it stands NOW (an archived source, or
    /// one at a place the reader is not shown, is a source not given).
    fn every_source_shown(&self, view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> bool {
        core.memory().sources_of(view, key).is_none_or(|sources| sources.not_shown == 0)
    }

    /// A claim the caller is shown inside the call's place; one answer for "not there" and "not shown".
    fn claim_shown(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Result<(Row, ClaimBody), Refusal> {
        let not_shown = || Refusal::new(words::NOT_SHOWN, "no claim stands at this key where the caller is shown it");
        claim_of_key(key).ok_or_else(not_shown)?;
        let row = core.memory().read_row(view, key).filter(|row| row.place.is_inside(&cx.place)).ok_or_else(not_shown)?;
        let claim = row.read::<ClaimBody>().ok_or_else(not_shown)?;
        Ok((row, claim))
    }

    /// `consolidate.cohorts`: the believed claims about one subject, grouped by the old partition key (old
    /// `memory/claim_cluster.rs` lines 166 to 200): one predicate root and ONE place, whatever the values; no group
    /// joins two worlds, two relationships or two projects. Its id is bound to its members. Likeness inside a
    /// partition needs the claims' vectors, which no read of the contract gives (G201).
    fn cohorts(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: CohortsAsked) -> Result<Answer, Refusal> {
        let subject = EntityId(Id::from_stored(&asked.subject.key).filter(|_| asked.subject.table == TABLE_ENTITY).ok_or_else(|| Refusal::new(words::NOT_SHOWN, "the subject is an entity's key"))?);
        let mut groups: BTreeMap<(String, Place), Vec<RowKey>> = BTreeMap::new();
        for (key, row, claim) in self.claims_about(cx, view, core, subject)?.into_iter().filter(|(_, row, claim)| is_head(row, claim)) {
            groups.entry((cohort::predicate_root(claim.predicate.as_str()).to_string(), row.place)).or_default().push(key);
        }
        let mut cohorts: Vec<CohortSeen> = groups
            .into_iter()
            .map(|((root, place), claims)| CohortSeen { id: Id::of(EXACT_COHORT, &[&subject.0.to_stored(), root.as_bytes(), &encode(&place), &encode(&claims)]), place, claims, by: CohortBy::ExactKey, cohesion: 1000 })
            .collect();
        cohorts.sort_by(|a, b| a.claims[0].cmp(&b.claims[0]));
        Ok(read_only(&CohortsFound { cohorts }))
    }

    /// `consolidate.settle`: reads every pinned source through the caller's view, finds each quote at its span, reads
    /// the heads the candidates touch and sends the plan to Memory in one nested call.
    fn settle(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: SettleAsked) -> Result<Answer, Refusal> {
        if asked.candidates.len() > lanes::CANDIDATES_AT_MOST {
            return Err(Refusal::new(words::OVER_CEILING, format!("at most {} candidates in one round", lanes::CANDIDATES_AT_MOST)));
        }
        if let Some(over) = asked.candidates.iter().position(|c| c.evidence.len() > CITATIONS_PER_CANDIDATE_AT_MOST) {
            return Err(Refusal::new(words::OVER_CEILING, format!("candidate {over} cites more than {CITATIONS_PER_CANDIDATE_AT_MOST} quotes: at most that many in one candidate")));
        }
        if let Some(apart) = asked.candidates.iter().position(|c| !c.place.is_inside(&cx.place)) {
            return Err(Refusal::new(words::NOT_ONE_PLACE, format!("candidate {apart} lies outside the place of the call: one place for the whole round")));
        }
        let planned: Vec<_> = {
            let mut reads = RoundReads {
                cx,
                view,
                core,
                rows: HashMap::new(),
                texts: HashMap::new(),
                entities: None,
                bound: HashMap::new(),
            };
            asked.candidates.iter().map(|c| reads.plan(c)).collect()
        };
        let subjects: BTreeSet<_> = planned.iter().filter_map(|c| c.subject).collect();
        let mut heads = Vec::new();
        let mut pins = BTreeMap::new();
        let restricted = self.predicates(cx, &keys::ACCESS_RESTRICTING_PREDICATES)?;
        for subject in subjects {
            for (key, row, claim) in self.claims_about(cx, view, core, subject)? {
                // A proposal can match a retry but cannot take evidence or stand as a vetted head.
                let vetted = is_head(&row, &claim);
                let unvetted = !row.kind.is_under(&PACK)
                    && claim.belief == BeliefState::Believed
                    && claim.approval == ApprovalState::Proposed
                    && matches!(
                        claim.source,
                        Source::Generated | Source::Inferred | Source::Imported | Source::ToolOutput
                    );
                let Some((_, id)) = claim_of_key(&key).filter(|_| vetted || unvetted) else { continue };
                let counted = core.memory().sources_of(view, &key)
                    .map(|s| s.shown.into_iter().collect()).unwrap_or_default();
                pins.insert(id, (key, row.version()));
                heads.push(PlanHead {
                    claim: id,
                    subject,
                    restricts_access: restricted.contains(claim.predicate.as_str()),
                    predicate: claim.predicate.as_str().to_string(),
                    value: claim.value,
                    place: row.place,
                    source: claim.source,
                    stated_by_person: claim.writer.class == WriterClass::Human
                        && claim.source == Source::UserStated,
                    counted,
                    vetted,
                });
            }
        }
        let rules = PlanRules {
            min_sources: self.int(cx, &keys::MIN_SOURCES)?.min(u64::from(u32::MAX)) as u32,
            soak_ms: self.int(cx, &keys::SOAK_MS)?,
            single_valued: self.predicates(cx, &keys::SINGLE_VALUED_PREDICATES)?,
            normalized_text: self.predicates(cx, &keys::NORMALIZED_TEXT_PREDICATES)?,
            may_lift_restriction: self.value(cx, &keys::MAY_LIFT_RESTRICTION).as_bool().ok_or_else(|| unreadable(keys::MAY_LIFT_RESTRICTION.as_str()))?,
            fanout_clean: self.int(cx, &keys::FANOUT_CLEAN)?.min(u64::from(u32::MAX)) as u32,
            fanout_tainted: self.int(cx, &keys::FANOUT_TAINTED)?.min(u64::from(u32::MAX)) as u32,
        };
        let resolved_subjects: Vec<Option<EntityId>> = planned.iter().map(|c| c.subject).collect();
        let plan = plan_round(&planned, &heads, &rules).map_err(|e| Refusal::new(words::OVER_CEILING, format!("the round was not planned: {e:?}")))?;
        self.execute(cx, view, core, asked, &resolved_subjects, plan, pins)
    }

    fn write_context(&self, cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
        WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at }
    }

    /// The strength row of one believed claim, written from the claim and every source it names: only a reader of
    /// all of them is given the row, and an erase of any of them takes it. `None` when the act's view does not give
    /// every source (a row over sources its writer cannot name would be read by people who may not read them).
    /// Memory's refusal of the row is the caller's to tell: it is never swallowed.
    #[allow(clippy::too_many_arguments)]
    fn strength_put(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        wcx: &WriteContext,
        key: &RowKey,
        row: &Row,
        claim: &ClaimBody,
        mut sources: SourcesOf,
        quiet_until: Option<u64>,
        source_meta: &mut HashMap<RowKey, Option<(Id, u64)>>,
    ) -> Result<Option<Batch>, Refusal> {
        if sources.not_shown > 0 {
            return Ok(None);
        }
        // A replaced head is history, not corroboration. Its pre-close mark
        // travels through the claim itself. Naming its post-close row too
        // would give Memory two readings of one key and an unproved lineage.
        if let Some(old) = claim.supersedes {
            sources.shown.retain(|k| claim_of_key(k) != Some((claim.subject, old)));
        }
        let mut writers: HashSet<Id> = HashSet::new();
        let mut last_activity = row.stamp.when.0;
        for source in &sources.shown {
            let meta = *source_meta.entry(source.clone()).or_insert_with(|| {
                core.memory()
                    .read_row(view, source)
                    .map(|r| (r.stamp.who, r.stamp.when.0))
            });
            if let Some((who, when)) = meta {
                writers.insert(who);
                last_activity = last_activity.max(when);
            }
        }
        let kept: Option<StrengthRow> = view.get(&strength_key(key)).and_then(|row| row.read_in_form().ok());
        let strength = StrengthRow {
            distinct_sources: sources.shown.len() as u32,
            // NAMES[talk]: a sitting and its speaker are a turn's own fields; until `talk` names them the variety is
            // the count of distinct proved writers of the sources.
            sittings_and_speakers: writers.len() as u32,
            last_activity,
            quiet_until: quiet_until.or(kept.and_then(|kept| kept.quiet_until)),
            generated: claim.source == Source::Generated,
        };
        let draft = Draft::in_form(strength_key(key), kinds::STRENGTH, row.place, &strength).map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("a strength row does not encode: {e}")))?;
        let from: Vec<RowKey> = [key.clone()].into_iter().chain(sources.shown.iter().cloned()).collect();
        core.memory().put_table_row(view, self.kind(&kinds::STRENGTH), wcx, draft, &from).map(Some)
    }

    /// Only the scheduled job owns a cursor. A refused strength write or incomplete
    /// subject read stops it before that subject, so the next pass retries the whole group.
    fn upkeep(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let job = cx.is_own_act_of(&PACK);
        let cursor: CursorRow = if job { view.get(&job_cursor_key()).and_then(|row| row.read_in_form().ok()).unwrap_or_default() } else { CursorRow::default() };
        let quiet_ms = self.archive_policy(cx)?.quiet_ms;
        let wcx = self.write_context(cx, core);
        let window = if job { pass_window(&cursor, cx.at.0) } else { Window::ALWAYS };
        let filter = Filter { inside: self.cut(cx), written: window, ..Filter::default() };
        let seen = core.memory().read_rows_after(view, &TABLE_CLAIM, &filter, &[], cursor.after.as_deref(), CLAIMS_PER_RUN_AT_MOST);
        // Scan TABLE_RESTORED once up front rather than doing up to 4,096 point `view.get` lookups in the loop.
        let mut restored_marks: Vec<(RowKey, RowKey, Place, RestoredRow)> = Vec::new();
        let mut restored_at: HashMap<RowKey, u64> = HashMap::new();
        for (stored, mark) in view.scan(&kinds::TABLE_RESTORED, &[]) {
            let (Some(claim_key), Ok(restored)) = (
                stored.strip_suffix(b"/restored").map(|k| RowKey::new(TABLE_CLAIM, k.to_vec())),
                mark.read_in_form::<RestoredRow>(),
            ) else {
                continue;
            };
            restored_at.insert(claim_key.clone(), restored.restored_at);
            let mark_key = RowKey::new(kinds::TABLE_RESTORED, stored);
            restored_marks.push((mark_key, claim_key, mark.place, restored));
        }
        let mut run = UpkeepRun::default();
        let mut batch = Batch::new();
        let mut replaced: BTreeMap<EntityId, BTreeSet<Id>> = BTreeMap::new();
        let mut folded = HashSet::new();
        let mut source_meta: HashMap<RowKey, Option<(Id, u64)>> = HashMap::new();
        let refused = |run: &mut UpkeepRun, refusal: Refusal| {
            run.refused += 1;
            run.refused_word.get_or_insert_with(|| refusal.word.as_str().to_string());
        };
        let mut stopped_at = None;
        for (i, s) in seen.iter().enumerate() {
            let Some(claim) = s.row.read::<ClaimBody>().filter(|_| !s.row.kind.is_under(&PACK)) else { continue };
            run.claims += 1;
            let sources = core.memory().sources_of(view, &s.key).unwrap_or_default();
            run.edges += sources.shown.len() as u32;
            if let Some(old) = claim.supersedes {
                replaced.entry(claim.subject).or_default().insert(old.0);
            }
            // Memory refuses writes based on proposed claims, which would stall the cursor.
            if !is_head(&s.row, &claim) {
                continue;
            }
            let fresh = restored_at.get(&s.key).map(|ts| ts.saturating_add(quiet_ms));
            match self.strength_put(view, core, &wcx, &s.key, &s.row, &claim, sources, fresh, &mut source_meta) {
                Ok(Some(put)) => {
                    batch = batch.and(put);
                    run.strength_rows += 1;
                    if fresh.is_some() {
                        folded.insert(&s.key);
                    }
                }
                Ok(None) => {}
                Err(refusal) => {
                    refused(&mut run, refusal);
                    if let Some((subject, _)) = claim_of_key(&s.key) {
                        replaced.remove(&subject);
                        stopped_at = stop_before_subject(seen[..=i].iter().map(|s| &s.key), subject);
                    }
                    break;
                }
            }
        }
        // Consume a restore mark only in the batch that writes its fresh quiet window.
        let seen_keys: HashSet<&RowKey> = seen.iter().map(|s| &s.key).collect();
        for (mark_key, claim_key, mark_place, restored) in restored_marks {
            if folded.contains(&claim_key) {
                batch = batch.delete(mark_key);
                continue;
            }
            if !self.reaches(cx, &mark_place) || seen_keys.contains(&claim_key) {
                continue;
            }
            let Some((row, claim)) = core.memory().read_row(view, &claim_key).and_then(|row| row.read::<ClaimBody>().map(|claim| (row, claim))) else { continue };
            let sources = core.memory().sources_of(view, &claim_key).unwrap_or_default();
            match self.strength_put(view, core, &wcx, &claim_key, &row, &claim, sources, Some(restored.restored_at.saturating_add(quiet_ms)), &mut source_meta) {
                Ok(Some(put)) => batch = batch.and(put).delete(mark_key),
                Ok(None) => {}
                Err(refusal) => refused(&mut run, refusal),
            }
        }
        for (subject, olds) in replaced {
            let about = match self.claims_about(cx, view, core, subject) {
                Ok(about) => about,
                Err(refusal) => {
                    refused(&mut run, refusal);
                    if let Some(first) = stop_before_subject(seen.iter().map(|s| &s.key), subject) {
                        stopped_at = Some(stopped_at.map_or(first, |at| at.min(first)));
                    }
                    continue;
                }
            };
            let by_old = live_replacements_by_old(about.iter().map(|(key, row, claim)| {
                let old = claim.supersedes.filter(|_| is_head(row, claim)).map(|c| c.0);
                (key, row.place, old)
            }));
            let metadata: HashMap<_, _> = about.iter()
                .map(|(key, row, claim)| (key, (row.place, claim.level)))
                .collect();
            // A partial marker may still be open. It blocks a duplicate, but only a
            // reader who sees every member may replace it with a wider group.
            let opened: Vec<_> = about.iter()
                .filter(|(_, row, _)| row.kind == kinds::CONFLICT_OPEN)
                .filter_map(|(key, _, claim)| {
                    let sources = core.memory().sources_of(view, key)?;
                    if sources.not_shown > 0 {
                        return Some((key, sources.shown, false));
                    }
                    if claim.belief != BeliefState::Believed {
                        return None;
                    }
                    let members = self.live_members(cx, view, core, sources)?;
                    Some((key, members, true))
                })
                .collect();
            for old in olds {
                let Some(live) = by_old.get(&old) else { continue };
                let keys = live.iter().map(|(key, place)| ((*key).clone(), *place));
                for members in two_live_replacements(keys) {
                    // Both the group and the visible lineage are in key order.
                    let existing = opened.iter().find(|(_, open, _)| {
                        members.iter().any(|key| open.binary_search(key).is_ok())
                    });
                    let joined = match existing {
                        Some((_, _, false)) => continue,
                        Some((_, open, _)) if members.iter().all(|key| open.binary_search(key).is_ok()) => continue,
                        Some((marker, _, _)) => Some(*marker),
                        None => None,
                    };
                    match self.marker(cx, view, core, subject, old, members, &metadata, joined) {
                        Ok(put) => {
                            batch = batch.and(put);
                            run.markers_opened += 1;
                        }
                        Err(refusal) => refused(&mut run, refusal),
                    }
                }
            }
        }
        let cutoff = window.until.map_or(cx.at.0, |until| until.0);
        let unfinished = stopped_at.is_some() || seen.len() == CLAIMS_PER_RUN_AT_MOST;
        run.cursor = Moment(if unfinished { cursor.counted_until } else { cutoff });
        if !job {
            return Ok(Answer { output: encode(&run), batch, ..Answer::default() });
        }
        let after = match stopped_at {
            Some(0) => cursor.after,
            Some(index) => Some(seen[index - 1].key.key.clone()),
            None => seen.last().filter(|_| unfinished).map(|last| last.key.key.clone()),
        };
        let mut next = CursorRow {
            counted_until: run.cursor.0,
            claims: run.claims,
            edges: run.edges,
            after,
            pass_began: unfinished.then_some(cutoff),
            refused: run.refused,
            refused_word: run.refused_word.clone(),
            markers_owed: 0,
        };
        let cursor_key = job_cursor_key();
        let draft = |row: &CursorRow| {
            Draft::in_form(cursor_key.clone(), kinds::CURSOR, cx.place, row)
                .map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("the cursor does not encode: {e}")))
        };
        // Retire the legacy per-place cursors.
        for (stored, _) in view.scan(&kinds::TABLE_CURSOR, &[]) {
            if stored != cursor_key.key {
                batch = batch.delete(RowKey::new(kinds::TABLE_CURSOR, stored));
            }
        }
        // An erase must take any cursor naming the erased claim. A proposed claim
        // can refuse lineage while still existing, so keep that position and report the refusal.
        let cursor = if let Some(claim) = cursor_written_from(&next) {
            let kind = self.kind(&kinds::CURSOR);
            match core.memory().put_table_row(view, kind, &wcx, draft(&next)?, std::slice::from_ref(&claim)) {
                Ok(put) => put,
                Err(refusal) => {
                    refused(&mut run, refusal);
                    if view.get(&claim).is_none() {
                        next.after = None;
                    }
                    next.refused = run.refused;
                    next.refused_word.clone_from(&run.refused_word);
                    Batch::new().put(draft(&next)?)
                }
            }
        } else {
            Batch::new().put(draft(&next)?)
        };
        Ok(Answer { output: encode(&run), batch: batch.and(cursor), ..Answer::default() })
    }

    #[allow(clippy::too_many_arguments)]
    fn marker(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        subject: EntityId,
        old: Id,
        members: Vec<RowKey>,
        metadata: &HashMap<&RowKey, (Place, u8)>,
        joined: Option<&RowKey>,
    ) -> Result<Batch, Refusal> {
        let stored: Vec<&[u8]> = members.iter().map(|m| m.key.as_slice()).collect();
        let origin = Id::of(MARKER_ORIGIN, &[&[old.to_stored().as_slice()], stored.as_slice()].concat()).to_stored().to_vec();
        let place = metadata[&members[0]].0;
        let level = members.iter().map(|key| metadata[key].1).max().expect("at least two replacements");
        let new = NewClaim {
            subject,
            predicate: TWO_LIVE_REPLACEMENTS,
            value: String::new(),
            holds: Window::ALWAYS,
            place,
            source: Source::Inferred,
            stake: Stake::Ordinary,
            level,
            written_from: members,
            origin,
        };
        let mut wcx = self.write_context(cx, core);
        if cx.is_own_act_of(&PACK) {
            wcx.writer.class = WriterClass::Agent;
        }
        let kind = self.kind(&kinds::CONFLICT_OPEN);
        match joined {
            Some(open) => core.supersede_own_claim(view, kind, &wcx, open, new),
            None => core.memory().state_claim(view, kind, &wcx, new),
        }
        .map(|(_, batch)| batch)
    }

    /// The score of a strength row at the act's moment, per mille, and whether the page offers it to the archive
    /// pass: weak by `consolidate.archive.below`, quiet for `consolidate.archive.quiet_ms`, past the fresh quiet
    /// window of a restore, and a GENERATED claim (a stated claim with the same score is not offered).
    #[allow(clippy::too_many_arguments)]
    fn scored_with(
        &self,
        cx: &ActContext,
        view: &dyn View,
        claim: &RowKey,
        predicate: &str,
        row: &StrengthRow,
        policy: &ArchivePolicy,
        weights: &StrengthWeights,
        scale: &StrengthScales,
    ) -> Result<(u16, bool), Refusal> {
        let signals = signals_from_evidence(
            predicate,
            u64::from(row.distinct_sources),
            row.last_activity,
            u64::from(row.sittings_and_speakers),
            cx.at.0,
            scale,
        );
        let score = signals.and_then(|s| strength_score(s, weights)).map_err(|e| {
            Refusal::new(
                words::SETTING_UNREADABLE,
                format!("the strength weights or scales are refused: {e:?}"),
            )
        })?;
        let quiet = cx.at.0 >= quiet_from(row.last_activity, row.quiet_until, policy.quiet_ms);
        let restored_since = view.get(&restored_key(claim)).is_some();
        Ok(((score * 1000.0).round() as u16, row.generated && quiet && !restored_since && offered_to_archive(score, policy)))
    }

    /// `consolidate.strength.page`: the strength rows the view gives inside the call's place (the reader rule has
    /// narrowed them to the readers of every source), each with its claim shown to the caller.
    fn strength_page(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: StrengthPageAsked) -> Result<Answer, Refusal> {
        let limit = if asked.limit == 0 { PAGE } else { (asked.limit as usize).min(PAGE_AT_MOST) };
        let policy = self.archive_policy(cx)?;
        let weights = self.weights(cx)?;
        let scale = scales(policy.quiet_ms);
        // A page goes on after the last key answered, read in bounded windows: never the rest of the table.
        let read = |after: Option<&[u8]>, window: usize| view.scan_range(&kinds::TABLE_STRENGTH, &after.map(|a| [a, &[0]].concat()).unwrap_or_default(), None, window);
        let (rows, more, _) = page_in_windows(read, asked.after.as_ref().map(|after| strength_key(after).key), limit, |stored, row: Row| -> Result<Option<StrengthSeen>, Refusal> {
            if row.kind != kinds::STRENGTH || !row.place.is_inside(&cx.place) {
                return Ok(None);
            }
            let (Some(claim_key), Ok(strength)) = (stored.strip_suffix(b"/strength").map(|k| RowKey::new(TABLE_CLAIM, k.to_vec())), row.read_in_form::<StrengthRow>()) else { return Ok(None) };
            // A strength row whose claim the caller is not shown (archived, closed to him) is not answered.
            let Ok((_, claim)) = self.claim_shown(cx, view, core, &claim_key) else { return Ok(None) };
            // Every source of the claim as it stands NOW (one archived since the row was written, or at a place the
            // reader is not shown, withholds the row).
            if !self.every_source_shown(view, core, &claim_key) {
                return Ok(None);
            }
            let (score, offered) = self.scored_with(
                cx, view, &claim_key, claim.predicate.as_str(), &strength, &policy, &weights, &scale,
            )?;
            if asked.offered_to_archive && !offered {
                return Ok(None);
            }
            Ok(Some(StrengthSeen { claim: claim_key, distinct_sources: strength.distinct_sources, sittings_and_speakers: strength.sittings_and_speakers, last_activity: Moment(strength.last_activity), quiet_until: strength.quiet_until.map(Moment), score, offered_to_archive: offered }))
        })?;
        let next = rows.last().filter(|_| more).map(|last| last.claim.clone());
        Ok(read_only(&StrengthPage { rows, next }))
    }

    /// `consolidate.conflict.page`: the open markers about one subject that the caller may read, each with its
    /// members. A marker with a settled answer is closed and leaves this page.
    fn conflict_page(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: ConflictPageAsked) -> Result<Answer, Refusal> {
        let subject = EntityId(Id::from_stored(&asked.subject.key).filter(|_| asked.subject.table == TABLE_ENTITY).ok_or_else(|| Refusal::new(words::NOT_SHOWN, "the subject is an entity's key"))?);
        let limit = if asked.limit == 0 { PAGE } else { (asked.limit as usize).min(PAGE_AT_MOST) };
        // The subject's claims after the last marker answered, in bounded windows (line 15 of the second reading).
        let filter = Filter { inside: self.cut(cx), ..Filter::default() };
        let prefix = subject.0.to_stored();
        let read = |after: Option<&[u8]>, window: usize| core.memory().read_rows_after(view, &TABLE_CLAIM, &filter, &prefix, after, window).into_iter().map(|s| (s.key.key.clone(), s)).collect();
        let (markers, more, _) = page_in_windows(read, asked.after.as_ref().map(|after| after.key.clone()), limit, |_, s: core_pack_api::rows::memory::Seen| {
            let members = s.row.read::<ClaimBody>().and_then(|claim| self.open_marker_members(cx, view, core, &s.key, &s.row, &claim));
            Ok::<_, Refusal>(members.map(|members| MarkerSeen { marker: s.key.clone(), members, opened_at: s.row.stamp.when, answer: None }))
        })?;
        let next = markers.last().filter(|_| more).map(|last| last.marker.clone());
        Ok(read_only(&ConflictPage { markers, next }))
    }

    /// The members of a marker while it is OPEN, for the page and the count alike: the marker believed, every member
    /// shown, and at least two members still standing (believed, not refused, still holding at the act's moment;
    /// old `settle/preference_pair.rs` lines 88 to 94, FIX 3079). A marker that fails any of these is not open.
    fn open_marker_members(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        key: &RowKey,
        row: &Row,
        claim: &ClaimBody,
    ) -> Option<Vec<RowKey>> {
        if row.kind != kinds::CONFLICT_OPEN || claim.belief != BeliefState::Believed {
            return None;
        }
        self.live_members(cx, view, core, core.memory().sources_of(view, key)?)
    }

    fn live_members(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        sources: SourcesOf,
    ) -> Option<Vec<RowKey>> {
        let (members, windows) = self.marker_windows(view, core, sources, &HashMap::new())?;
        Self::open_at(&windows, cx.at).then_some(members)
    }

    fn open_at(windows: &[Window], at: Moment) -> bool {
        windows.iter().filter(|w| w.contains(at)).nth(1).is_some()
    }

    fn member_window(claim: &ClaimBody) -> Option<Window> {
        (claim.belief == BeliefState::Believed && claim.approval != ApprovalState::Rejected)
            .then_some(claim.holds)
    }

    fn marker_windows(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        sources: SourcesOf,
        known: &HashMap<RowKey, Option<Window>>,
    ) -> Option<(Vec<RowKey>, Vec<Window>)> {
        if sources.not_shown > 0 {
            return None;
        }
        let members = sources.shown;
        let windows = members
            .iter()
            .filter_map(|member| {
                if let Some(window) = known.get(member) {
                    return *window;
                }
                let claim = core.memory().read_row(view, member)?.read::<ClaimBody>()?;
                Self::member_window(&claim)
            })
            .collect();
        Some((members, windows))
    }

    /// `consolidate.health`: counts over the claims the caller may read inside the call's place.
    fn health(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        struct WeighGuard<'a>(&'a dyn View);
        impl Drop for WeighGuard<'_> {
            fn drop(&mut self) {
                let _ = self.0.weighs(false);
            }
        }
        let _ = view.weighs(true);
        let _weigh = WeighGuard(view);
        let quiet_ms = self.archive_policy(cx)?.quiet_ms;
        // The count's evidence stands until a table it read changes. Time can move
        // without a write: always judge quiet and marker windows at this call's clock.
        let what = encode(&(verbs::HEALTH, cx.place));
        let counted = view.counted(&what, &mut || self.health_rows(cx, view, core))?;
        let (mut health, written, markers): (Health, Vec<Moment>, Vec<Vec<Window>>) =
            postcard::from_bytes(&counted).expect("the health count encodes");
        health.quiet = written
            .iter()
            .filter(|when| cx.at.0.saturating_sub(when.0) >= quiet_ms)
            .count() as u32;
        health.open_markers = markers
            .iter()
            .filter(|windows| Self::open_at(windows, cx.at))
            .count() as u32;
        Ok(read_only(&health))
    }

    fn health_rows(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
    ) -> Result<Vec<u8>, Refusal> {
        let filter = Filter {
            inside: Some(cx.place),
            ..Filter::default()
        };
        let seen = core.memory().read_rows_after(
            view,
            &TABLE_CLAIM,
            &filter,
            &[],
            None,
            CLAIMS_OF_ONE_READ_AT_MOST + 1,
        );
        if seen.len() > CLAIMS_OF_ONE_READ_AT_MOST {
            return Err(Refusal::new(
                words::OVER_CEILING,
                format!(
                    "at most {CLAIMS_OF_ONE_READ_AT_MOST} claims in one count: ask at a narrower place"
                ),
            ));
        }
        let mut health = Health::default();
        let mut claims = Vec::with_capacity(seen.len());
        let mut written = Vec::with_capacity(seen.len());
        // Cache the windows, not their current truth: the count can outlive this clock tick.
        let has_markers = seen.iter().any(|s| s.row.kind == kinds::CONFLICT_OPEN);
        let mut windows = HashMap::new();
        let mut open_candidates = Vec::new();
        for s in seen {
            let Some(claim) = s.row.read::<ClaimBody>() else {
                continue;
            };
            match &s.row.kind {
                kind if *kind == kinds::CONFLICT_OPEN => {
                    if claim.belief == BeliefState::Believed {
                        open_candidates.push(s.key.clone());
                    }
                }
                kind if *kind == kinds::CONFLICT_RESOLVED => health.answered_markers += 1,
                _ if is_head(&s.row, &claim) => {
                    health.believed += 1;
                    written.push(s.row.stamp.when);
                }
                _ => {}
            }
            if claim_of_key(&s.key).is_some() {
                if has_markers {
                    windows.insert(s.key.clone(), Self::member_window(&claim));
                }
                claims.push(s.key);
            }
        }
        let markers: Vec<_> = open_candidates
            .into_iter()
            .filter_map(|key| core.memory().sources_of(view, &key))
            .filter_map(|sources| self.marker_windows(view, core, sources, &windows).map(|(_, w)| w))
            .collect();
        // The claim scan already read its lineage. Bring in each strength with
        // the lineage needed to judge it. These are hints only: Memory still
        // checks and serves the claim's current sources through the act's view.
        let mut keys = Vec::with_capacity(256);
        let mut sides = Vec::with_capacity(256);
        for chunk in claims.chunks(256) {
            keys.clear();
            keys.extend(chunk.iter().map(strength_key));
            sides.clear();
            sides.extend(keys.iter().map(lineage_key_for));
            view.ahead(&keys);
            view.ahead(&sides);
            for (claim, key) in chunk.iter().zip(&keys) {
                if view.get(key).is_some_and(|row| {
                    row.kind == kinds::STRENGTH && row.place.is_inside(&cx.place)
                }) && self.every_source_shown(view, core, claim)
                {
                    health.strength_rows += 1;
                }
            }
        }
        if let Some(told) = view
            .get(&job_cursor_key())
            .and_then(|row| row.read_in_form::<CursorRow>().ok())
        {
            (
                health.upkeep_refused,
                health.upkeep_refused_word,
                health.markers_owed,
            ) = (told.refused, told.refused_word, told.markers_owed);
        }
        Ok(encode(&(health, written, markers)))
    }

    /// One of Memory's own verbs on the claim at `key`, called nested at the act's own place: the caller's own power
    /// is judged for it too.
    fn memorys_verb(&self, cx: &ActContext, core: &dyn CoreCalls, verb: &Name, key: &RowKey) -> Result<Option<Answer>, Refusal> {
        match core.call_verb(verb, &memorys_frame(cx, key)) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(None),
            InnerCall::Held(held) => Ok(Some(Answer::waiting_on(held))),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    /// `consolidate.archive`: Memory's archive, only for the caller's own generated claim that is live, approved,
    /// with nothing pending, and quiet (old `dreamer_consolidation/strength.rs`, lines 367 to 371). Nothing is deleted.
    /// A run cut can narrow even a core verb's scan. Such a run cannot establish absence.
    fn archive(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: ClaimNamed) -> Result<Answer, Refusal> {
        if core.agent_run().is_some() {
            return Err(Refusal::new(words::NOT_ARCHIVABLE, "archive needs an uncut store"));
        }
        let verb = Name::new("memory.archive_claim_checked");
        let frame = memorys_frame(cx, &asked.claim);
        let done = || read_only(&ArchiveDone {
            claim: asked.claim.clone(), state: ArchiveState::Archived,
        });
        // On resumption the claim may be invisible precisely because this act archived it.
        if let Some(outcome) = core.inner_outcome(&verb, &frame) {
            return match outcome {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(done()),
                InnerCall::Refused(r) => Err(settlement::pack_refusal(r)),
                InnerCall::Held(id) => Ok(Answer::waiting_on(id)),
            };
        }
        let (row, claim) = self.claim_shown(cx, view, core, &asked.claim)?;
        let (subject, id) = claim_of_key(&asked.claim).expect("a claim's key was read");
        let others = self.claims_about(cx, view, core, subject)?;
        // Pending, as far as the caller is shown: a replacement of it that waits as proposed, or an open marker
        // written from it.
        let proposed = others.iter().any(|(_, _, other)| {
            other.supersedes == Some(id) && other.approval == ApprovalState::Proposed
        });
        let in_marker = others.iter().any(|(key, other, c)| {
            other.kind == kinds::CONFLICT_OPEN && c.belief == BeliefState::Believed
                && core.memory().sources_of(view, key).is_none_or(|s| {
                    s.shown.contains(&asked.claim) || s.not_shown > 0
                })
        });
        let strength: Option<StrengthRow> = view.get(&strength_key(&asked.claim))
            .map(|row| row.read_in_form()).transpose()
            .map_err(|_| Refusal::new(words::NOT_ARCHIVABLE, "unreadable strength"))?;
        let policy = self.archive_policy(cx)?;
        let last_activity = strength.as_ref().map_or(row.stamp.when.0, |s| s.last_activity.max(row.stamp.when.0));
        let quiet = cx.at.0 >= quiet_from(last_activity, strength.as_ref().and_then(|s| s.quiet_until), policy.quiet_ms);
        let candidate = ArchiveCandidate {
            own_generated: claim.source == Source::Generated && claim.writer.id == cx.actor.id,
            active: claim.belief == BeliefState::Believed,
            approved: claim.approval == ApprovalState::Approved,
            // The old fence's "any critical confirmation settled": Memory holds a critical claim as proposed until it
            // is confirmed, so `approved` above already fences an open confirmation.
            confirmations_settled: true,
            ask_pending: proposed || in_marker,
            learned_at_ms: row.stamp.when.0,
            last_activity_ms: Some(last_activity),
        };
        let restored_since = view.get(&restored_key(&asked.claim)).is_some();
        if let Some(fence) = archive_fence(&candidate, cx.at.0, &policy).or((!quiet || restored_since).then_some(crate::strength::ArchiveFence::NotQuiet)) {
            return Err(Refusal::new(words::NOT_ARCHIVABLE, format!("the archive is only for the caller's own generated claim that is live, approved, with nothing pending and quiet for {}: {fence:?}", keys::ARCHIVE_QUIET_MS)));
        }
        Ok(self
            .memorys_verb(cx, core, &verb, &asked.claim)
            .map_err(settlement::pack_refusal)?
            .unwrap_or_else(done))
    }

    /// `consolidate.restore`: Memory's restore, and a mark of the moment, which the next run of the upkeep folds
    /// into the claim's strength row as a fresh quiet window (the act's view does not show the claim it restores).
    /// While the mark stands the claim is not offered to the archive pass and is not archived.
    fn restore(&self, cx: &ActContext, core: &dyn CoreCalls, asked: ClaimNamed) -> Result<Answer, Refusal> {
        claim_of_key(&asked.claim).ok_or_else(|| Refusal::new(words::NOT_SHOWN, "no claim stands at this key where the caller is shown it"))?;
        if let Some(waiting) = self.memorys_verb(cx, core, &Name::new("memory.restore"), &asked.claim)? {
            return Ok(waiting);
        }
        let mark = Draft::in_form(restored_key(&asked.claim), kinds::RESTORED, cx.place, &RestoredRow { restored_at: cx.at.0 }).map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("the mark does not encode: {e}")))?;
        Ok(Answer { output: encode(&ArchiveDone { claim: asked.claim, state: ArchiveState::Restored }), batch: Batch::new().put(mark), ..Answer::default() })
    }
}

fn entity_kind_matches(entity_kind: &str, named_kind: &str) -> bool {
    let asked = named_kind.trim();
    if asked.is_empty() {
        return false;
    }
    if entity_kind.eq_ignore_ascii_case(asked) {
        return true;
    }
    if !asked.contains('.') {
        if let Some((_, short)) = entity_kind.rsplit_once('.')
            && short.eq_ignore_ascii_case(asked)
        {
            return true;
        }
        if asked.eq_ignore_ascii_case("person") && entity_kind == "memory.contact" {
            return true;
        }
    }
    false
}

/// The frame of a call of one of Memory's verbs on the row at `key`, at the act's own place.
fn memorys_frame(cx: &ActContext, key: &RowKey) -> Vec<u8> {
    ActInput { place: Some(cx.place), args: encode(key), ..ActInput::default() }.encode()
}

/// The trust a candidate's words carry as evidence: the class of its speaker (words of a tool, of the system or of an
/// unknown speaker are a tool's output, the least trust), never above the label of ANY record it cites (what arrives
/// is data: a caller who names a person as the speaker of a tool's output, or who points at a trusted record beside
/// a tool's, gains nothing). A source that is no record (a document) has no label to bound it until the core's read
/// of a row's trust (need G131).
pub fn candidate_evidence(speaker: Speaker, imported: bool, labels: &[Source]) -> Source {
    let role = match speaker {
        Speaker::Person => TurnRole::User,
        Speaker::Agent => TurnRole::Assistant,
        Speaker::Counterparty => TurnRole::Counterparty,
        Speaker::System | Speaker::Tool | Speaker::Injected | Speaker::Unknown => TurnRole::Other,
    };
    let spoken = turn_trust_class(role, imported).unwrap_or(Source::ToolOutput);
    labels.iter().fold(spoken, |trust, label| source_meet(trust, *label))
}

/// The live replacements of each replaced claim, in ONE pass over a subject's claims: each claim that is a head and
/// replaces `old` is listed under `old` with its place, in the order given. A claim given with no replaced claim
/// (none, or not a head) is in no list.
pub fn live_replacements_by_old<'a>(claims: impl IntoIterator<Item = (&'a RowKey, Place, Option<Id>)>) -> BTreeMap<Id, Vec<(&'a RowKey, Place)>> {
    let mut by_old: BTreeMap<Id, Vec<(&'a RowKey, Place)>> = BTreeMap::new();
    for (key, place, old) in claims {
        if let Some(old) = old {
            by_old.entry(old).or_default().push((key, place));
        }
    }
    by_old
}

/// The members of each marker over the live replacements of one claim: grouped by place first, one group for each
/// place at which two or more are live (a marker sits at the place of its members; it never joins two). Each group
/// in key order, the groups in the order of their first key.
pub fn two_live_replacements(live: impl IntoIterator<Item = (RowKey, Place)>) -> Vec<Vec<RowKey>> {
    let mut by_place: BTreeMap<Place, BTreeSet<RowKey>> = BTreeMap::new();
    for (key, place) in live {
        by_place.entry(place).or_default().insert(key);
    }
    let mut groups: Vec<Vec<RowKey>> = by_place.into_values().filter(|keys| keys.len() >= 2).map(|keys| keys.into_iter().collect()).collect();
    groups.sort();
    groups
}

impl CompiledBody for ConsolidateBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if *n == verbs::COHORTS => self.cohorts(cx, view, core, self.args(n, cx, input)?),
            n if *n == verbs::SETTLE => self.settle(cx, view, core, self.args(n, cx, input)?),
            n if *n == verbs::STRENGTH_PAGE => self.strength_page(cx, view, core, self.args(n, cx, input)?),
            n if *n == verbs::ARCHIVE => self.archive(cx, view, core, self.args(n, cx, input)?),
            n if *n == verbs::RESTORE => self.restore(cx, core, self.args(n, cx, input)?),
            n if *n == verbs::UPKEEP || *n == verbs::UPKEEP_HEARD => self.upkeep(cx, view, core),
            n if *n == verbs::CONFLICT_PAGE => self.conflict_page(cx, view, core, self.args(n, cx, input)?),
            n if *n == verbs::HEALTH => self.health(cx, view, core),
            n if *n == verbs::REVERT => self.revert(cx, view, core, self.args(n, cx, input)?),
            n if *n == verbs::CONFLICT_SETTLE => {
                self.resolve(cx, view, core, self.args(n, cx, input)?)
            }
            n if *n == verbs::DEMOTE => self.demote(cx, view, core, self.args(n, cx, input)?),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not a verb or a job of this pack"))),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{hook} is not a hook of this pack")))
    }
}
