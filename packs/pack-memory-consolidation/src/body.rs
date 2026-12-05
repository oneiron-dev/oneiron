//! The compiled body of the pack `consolidate`. Reads go through the act's view and Memory's reads; a strength row
//! and a marker are written by Memory's moves; an archive and a restore are Memory's own verbs, called nested.

use crate::declaration::declaration;
use crate::forms::*;
use crate::plan::{PlanCandidate, PlanHead, PlanRules, SourceRead, plan_round, quote_at_span};
use crate::strength::{ArchiveCandidate, ArchivePolicy, StrengthScales, StrengthWeights, archive_fence, offered_to_archive, signals_from_evidence, strength_score};
use crate::trust::{TurnRole, source_meet, turn_trust_class};
use crate::{PACK, cohort, evidence, keys, kinds, lanes, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, EntityId, Filter, NewClaim, RecordBody, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass, claim_of_key};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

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
    RowKey::new(kinds::TABLE_STRENGTH, [claim.key.as_slice(), b"/strength"].concat())
}

/// The key of the mark that a claim was restored: the claim's stored key, then `/restored`.
pub fn restored_key(claim: &RowKey) -> RowKey {
    RowKey::new(kinds::TABLE_RESTORED, [claim.key.as_slice(), b"/restored"].concat())
}

fn cursor_key(place: &Place) -> RowKey {
    RowKey::by_id(kinds::TABLE_CURSOR, Id::of(CURSOR_KEY, &[&encode(place)]))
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
        Ok(seen.into_iter().filter_map(|s| s.row.read::<ClaimBody>().map(|claim| (s.key, s.row, claim))).collect())
    }

    /// A claim the caller is shown inside the call's place; one answer for "not there" and "not shown".
    fn claim_shown(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Result<(Row, ClaimBody), Refusal> {
        let not_shown = || Refusal::new(words::NOT_SHOWN, "no claim stands at this key where the caller is shown it");
        claim_of_key(key).ok_or_else(not_shown)?;
        let row = core.memory().read_row(view, key).filter(|row| row.place.is_inside(&cx.place)).ok_or_else(not_shown)?;
        let claim = row.read::<ClaimBody>().ok_or_else(not_shown)?;
        Ok((row, claim))
    }

    /// `consolidate.cohorts`: the believed claims about one subject, grouped by exact key. One group holds claims of
    /// one predicate root and ONE place: the place is part of the group's key, so no group joins two worlds, two
    /// relationships or two projects. Likeness needs the claims' vectors, which no read of the contract gives.
    fn cohorts(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: CohortsAsked) -> Result<Answer, Refusal> {
        let subject = EntityId(Id::from_stored(&asked.subject.key).filter(|_| asked.subject.table == TABLE_ENTITY).ok_or_else(|| Refusal::new(words::NOT_SHOWN, "the subject is an entity's key"))?);
        let mut groups: BTreeMap<(String, Place, String), Vec<RowKey>> = BTreeMap::new();
        for (key, row, claim) in self.claims_about(cx, view, core, subject)?.into_iter().filter(|(_, row, claim)| is_head(row, claim)) {
            groups.entry((cohort::predicate_root(claim.predicate.as_str()).to_string(), row.place, lanes::normalize_text(&claim.value))).or_default().push(key);
        }
        let mut cohorts: Vec<CohortSeen> = groups
            .into_iter()
            .map(|((root, place, value), claims)| CohortSeen { id: Id::of(EXACT_COHORT, &[&subject.0.to_stored(), root.as_bytes(), &encode(&place), value.as_bytes()]), place, claims, by: CohortBy::ExactKey, cohesion: 1000 })
            .collect();
        cohorts.sort_by(|a, b| a.claims[0].cmp(&b.claims[0]));
        Ok(read_only(&CohortsFound { cohorts }))
    }

    /// `consolidate.settle`: reads every pinned source through the caller's view, finds each quote at its span, reads
    /// the heads the candidates touch and plans the round on values. The hand-over of the planned items is Memory's
    /// write of several derived items, which the core does not offer yet.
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
        let mut planned = Vec::with_capacity(asked.candidates.len());
        let mut subjects = BTreeSet::new();
        for candidate in &asked.candidates {
            let subject = match &candidate.subject {
                Subject::Entity { entity } if entity.table == TABLE_ENTITY => Id::from_stored(&entity.key).map(EntityId),
                _ => None,
            };
            subjects.extend(subject);
            let (read, age_ms) = self.source_read(cx, view, core, candidate);
            // The speaker is the caller's word; the pinned record's own label bounds it (need G131 until then).
            let label = core.memory().read_row(view, &candidate.source.key).filter(|row| row.place.is_inside(&cx.place)).and_then(|row| row.read::<RecordBody>()).map(|body| body.source);
            let evidence = candidate_evidence(candidate.speaker, candidate.imported, label);
            planned.push(PlanCandidate { subject, predicate: candidate.predicate.clone(), value: candidate.value.clone(), place: candidate.place, source: candidate.source.key.clone(), evidence, read, age_ms });
        }
        let mut heads = Vec::new();
        for subject in subjects {
            for (key, row, claim) in self.claims_about(cx, view, core, subject)?.into_iter().filter(|(_, row, claim)| is_head(row, claim)) {
                let Some((_, id)) = claim_of_key(&key) else { continue };
                let counted = core.memory().sources_of(view, &key).map(|s| s.shown.into_iter().collect()).unwrap_or_default();
                // CHOICE[CONS-RESTRICTS]: no kind or Setting says yet which claims restrict someone's access (need
                // G99: a claim's stake declared with its kind); until then a claim of critical standing is not known
                // here, so no head is marked, and the plan's rule is held by its own tests.
                heads.push(PlanHead { claim: id, subject, predicate: claim.predicate.as_str().to_string(), value: claim.value, place: row.place, source: claim.source, stated_by_person: claim.writer.class == WriterClass::Human && claim.source == Source::UserStated, counted, restricts_access: false });
            }
        }
        let rules = PlanRules {
            min_sources: self.int(cx, &keys::MIN_SOURCES)?.min(u64::from(u32::MAX)) as u32,
            soak_ms: self.int(cx, &keys::SOAK_MS)?,
            // The predicate rules are not a Setting yet: with none named, no head is replaced with no verdict.
            single_valued: BTreeSet::new(),
            may_lift_restriction: self.value(cx, &keys::MAY_LIFT_RESTRICTION).as_bool().ok_or_else(|| unreadable(keys::MAY_LIFT_RESTRICTION.as_str()))?,
            fanout_clean: self.int(cx, &keys::FANOUT_CLEAN)?.min(u64::from(u32::MAX)) as u32,
            fanout_tainted: self.int(cx, &keys::FANOUT_TAINTED)?.min(u64::from(u32::MAX)) as u32,
        };
        let plan = plan_round(&planned, &heads, &rules).map_err(|e| Refusal::new(words::OVER_CEILING, format!("the round was not planned: {e:?}")))?;
        // NEED[G49]: the hand-over. `plan.items` is the list of derived items (claim, evidence, replace, propose,
        // marker) that Memory's write of several derived items takes in ONE act, each landed or refused alone, with
        // one record and the round's row bound to its sources. The core names no such call today, and nothing else
        // stands in its place here: no item is written.
        Err(Refusal::new(words::NOT_BUILT, format!("the round is planned ({} items for {} candidates) and not written: Memory's write of several derived items is not offered yet; nothing was changed", plan.items.len(), plan.outcomes.len())))
    }

    /// What reading a candidate's pinned source and text row through the caller's view gives, and the source's age.
    fn source_read(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, candidate: &Candidate) -> (SourceRead, u64) {
        let shown = |key: &RowKey| core.memory().read_row(view, key).filter(|row| row.place.is_inside(&cx.place));
        let Some(source) = shown(&candidate.source.key) else { return (SourceRead::NotShown, 0) };
        let age_ms = cx.at.0.saturating_sub(source.stamp.when.0);
        if source.version() != candidate.source.version {
            return (SourceRead::Moved, age_ms);
        }
        // Every cited row stands at the version named; the first citation is the text row and its quote.
        for cited in &candidate.evidence {
            match shown(&cited.text.key) {
                None => return (SourceRead::NotShown, age_ms),
                Some(row) if row.version() != cited.text.version => return (SourceRead::Moved, age_ms),
                Some(_) => {}
            }
        }
        let text = match shown(&candidate.text_row) {
            Some(row) if candidate.text_row.table == TABLE_RECORD => row.read::<RecordBody>().map(|body| body.text),
            Some(_) if candidate.text_row.table == TABLE_ENTITY => Id::from_stored(&candidate.text_row.key).and_then(|id| core.memory().read_document(view, EntityId(id))),
            _ => None,
        };
        match text {
            None => (SourceRead::NotShown, age_ms),
            Some(text) if quote_at_span(&text, candidate.passage, candidate.quote) => (SourceRead::QuoteAtSpan, age_ms),
            Some(_) => (SourceRead::QuoteMissing, age_ms),
        }
    }

    fn write_context(&self, cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
        WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at }
    }

    /// The strength row of one believed claim, written from the claim and every source it names: only a reader of
    /// all of them is given the row, and an erase of any of them takes it. `None` when the act's view does not give
    /// every source (a row over sources its writer cannot name would be read by people who may not read them), and
    /// when Memory does not take the row.
    fn strength_put(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey, row: &Row, claim: &ClaimBody, quiet_until: Option<u64>) -> Result<Option<(Batch, usize)>, Refusal> {
        let sources = core.memory().sources_of(view, key).unwrap_or_default();
        if sources.not_shown > 0 {
            return Ok(None);
        }
        let seen: Vec<Row> = sources.shown.iter().filter_map(|source| core.memory().read_row(view, source)).collect();
        let kept: Option<StrengthRow> = view.get(&strength_key(key)).and_then(|row| row.read_in_form().ok());
        let strength = StrengthRow {
            distinct_sources: sources.shown.len() as u32,
            // NAMES[talk]: a sitting and its speaker are a turn's own fields; until `talk` names them the variety is
            // the count of distinct proved writers of the sources.
            sittings_and_speakers: seen.iter().map(|row| row.stamp.who).collect::<BTreeSet<_>>().len() as u32,
            last_activity: seen.iter().map(|row| row.stamp.when.0).chain([row.stamp.when.0]).max().unwrap_or(0),
            quiet_until: quiet_until.or(kept.and_then(|kept| kept.quiet_until)),
            generated: claim.source == Source::Generated,
        };
        let draft = Draft::in_form(strength_key(key), kinds::STRENGTH, row.place, &strength).map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("a strength row does not encode: {e}")))?;
        let from: Vec<RowKey> = [key.clone()].into_iter().chain(sources.shown.iter().cloned()).collect();
        // A row Memory does not take (a source that is no row of Memory's) is left out: one claim's refusal does not
        // stop the run for every other claim.
        Ok(core.memory().put_table_row(view, self.kind(&kinds::STRENGTH), &self.write_context(cx, core), draft, &from).ok().map(|batch| (batch, sources.shown.len())))
    }

    /// `consolidate.upkeep`: counts the claims written since the cursor of the act's place and the sources they name,
    /// keeps a strength row for each believed one, folds in the restores since the last run, and opens a marker
    /// where one claim has two live replacements. No model. With no cursor row it is a full pass.
    fn upkeep(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let cursor: CursorRow = view.get(&cursor_key(&cx.place)).and_then(|row| row.read_in_form().ok()).unwrap_or_default();
        let quiet_ms = self.archive_policy(cx)?.quiet_ms;
        let filter = Filter { inside: self.cut(cx), written: Window { from: Some(Moment(cursor.counted_until)), until: None }, ..Filter::default() };
        let seen = core.memory().read_rows_after(view, &TABLE_CLAIM, &filter, &[], cursor.after.as_deref(), CLAIMS_PER_RUN_AT_MOST);
        let mut run = UpkeepRun::default();
        let mut batch = Batch::new();
        let mut replaced: BTreeSet<(EntityId, Id)> = BTreeSet::new();
        for s in &seen {
            let Some(claim) = s.row.read::<ClaimBody>().filter(|_| !s.row.kind.is_under(&PACK)) else { continue };
            run.claims += 1;
            run.edges += core.memory().sources_of(view, &s.key).map_or(0, |sources| sources.shown.len() as u32);
            replaced.extend(claim.supersedes.map(|old| (claim.subject, old.0)));
            if claim.belief != BeliefState::Believed {
                continue;
            }
            // A claim restored since the last run and counted in this one starts its fresh quiet window here: the
            // loop over the marks below leaves it to this one and deletes the mark.
            let fresh = view.get(&restored_key(&s.key)).and_then(|mark| mark.read_in_form::<RestoredRow>().ok()).map(|mark| mark.restored_at.saturating_add(quiet_ms));
            if let Some((put, _)) = self.strength_put(cx, view, core, &s.key, &s.row, &claim, fresh)? {
                batch = batch.and(put);
                run.strength_rows += 1;
            }
        }
        // A claim restored since the last run starts a fresh quiet window; the mark of the restore goes either way.
        for (stored, mark) in view.scan(&kinds::TABLE_RESTORED, &[]) {
            let (Some(claim_key), Ok(restored)) = (stored.strip_suffix(b"/restored").map(|k| RowKey::new(TABLE_CLAIM, k.to_vec())), mark.read_in_form::<RestoredRow>()) else { continue };
            if !self.reaches(cx, &mark.place) {
                continue;
            }
            if let Some(row) = core.memory().read_row(view, &claim_key) {
                if let (Some(claim), false) = (row.read::<ClaimBody>(), seen.iter().any(|s| s.key == claim_key)) {
                    if let Some((put, _)) = self.strength_put(cx, view, core, &claim_key, &row, &claim, Some(restored.restored_at.saturating_add(quiet_ms)))? {
                        batch = batch.and(put);
                    }
                }
            }
            batch = batch.delete(RowKey::new(kinds::TABLE_RESTORED, stored));
        }
        // A subject with more claims than one read takes opens no marker here; it does not stop the run (a refusal
        // here would refuse every later run too: the cursor would never move).
        for (subject, old) in replaced {
            let Ok(about) = self.claims_about(cx, view, core, subject) else { continue };
            let live: Vec<(RowKey, Row)> = about.into_iter().filter(|(_, row, claim)| claim.supersedes.map(|c| c.0) == Some(old) && is_head(row, claim)).map(|(key, row, _)| (key, row)).collect();
            if let Some(marker) = self.marker_for_two_live(cx, view, core, subject, old, &live) {
                batch = batch.and(marker);
                run.markers_opened += 1;
            }
        }
        // More claims than one run counts: the pass goes on after the last key at the next run, and the cursor moves
        // only when the pass ends, to the moment it began (rows are read in key order, not in the order written).
        let unfinished = seen.len() == CLAIMS_PER_RUN_AT_MOST;
        let began = cursor.pass_began.unwrap_or(cx.at.0);
        let next = CursorRow {
            counted_until: if unfinished { cursor.counted_until } else { began },
            claims: run.claims,
            edges: run.edges,
            after: seen.last().filter(|_| unfinished).map(|last| last.key.key.clone()),
            pass_began: unfinished.then_some(began),
        };
        let draft = Draft::in_form(cursor_key(&cx.place), kinds::CURSOR, cx.place, &next).map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("the cursor does not encode: {e}")))?;
        run.cursor = Moment(next.counted_until);
        Ok(Answer { output: encode(&run), batch: batch.put(draft), ..Answer::default() })
    }

    /// The marker over the live replacements of one claim, when there are two or more, they sit at one place and no
    /// marker over the same members stands. `None` also where Memory does not take the claim from this writer: the
    /// run goes on, and a later run looks again only when another replacement of the same claim is written since its
    /// cursor (a full pass, with no cursor row, looks at every claim again).
    fn marker_for_two_live(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, subject: EntityId, old: Id, live: &[(RowKey, Row)]) -> Option<Batch> {
        let members: Vec<RowKey> = two_live_replacements(live.iter().map(|(key, row)| (key.clone(), row.place)))?;
        let stands = self.claims_about(cx, view, core, subject).ok()?.into_iter().any(|(key, row, _)| row.kind == kinds::CONFLICT_OPEN && core.memory().sources_of(view, &key).is_some_and(|s| s.shown == members));
        if stands {
            return None;
        }
        let stored: Vec<&[u8]> = members.iter().map(|m| m.key.as_slice()).collect();
        let origin = Id::of(MARKER_ORIGIN, &[&[old.to_stored().as_slice()], stored.as_slice()].concat()).to_stored().to_vec();
        let level = live.iter().filter_map(|(_, row)| row.read::<ClaimBody>()).map(|c| c.level).max().unwrap_or(0);
        let new = NewClaim { subject, predicate: TWO_LIVE_REPLACEMENTS, value: String::new(), holds: Window::ALWAYS, place: live[0].1.place, source: Source::Inferred, stake: Stake::Ordinary, level, written_from: members, origin };
        core.memory().state_claim(view, self.kind(&kinds::CONFLICT_OPEN), &self.write_context(cx, core), new).ok().map(|(_, batch)| batch)
    }

    /// The score of a strength row at the act's moment, per mille, and whether the page offers it to the archive
    /// pass: weak by `consolidate.archive.below`, quiet for `consolidate.archive.quiet_ms`, past the fresh quiet
    /// window of a restore, and a GENERATED claim (a stated claim with the same score is not offered).
    fn scored(&self, cx: &ActContext, view: &dyn View, claim: &RowKey, predicate: &str, row: &StrengthRow) -> Result<(u16, bool), Refusal> {
        let policy = self.archive_policy(cx)?;
        let signals = signals_from_evidence(predicate, u64::from(row.distinct_sources), row.last_activity, u64::from(row.sittings_and_speakers), cx.at.0, &scales(policy.quiet_ms));
        let weights = self.weights(cx)?;
        let score = signals.and_then(|s| strength_score(s, &weights)).map_err(|e| Refusal::new(words::SETTING_UNREADABLE, format!("the strength weights or scales are refused: {e:?}")))?;
        let quiet = cx.at.0.saturating_sub(row.last_activity) >= policy.quiet_ms && row.quiet_until.is_none_or(|until| cx.at.0 >= until);
        let restored_since = view.get(&restored_key(claim)).is_some();
        Ok(((score * 1000.0).round() as u16, row.generated && quiet && !restored_since && offered_to_archive(score, &policy)))
    }

    /// `consolidate.strength.page`: the strength rows the view gives inside the call's place (the reader rule has
    /// narrowed them to the readers of every source), each with its claim shown to the caller.
    fn strength_page(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: StrengthPageAsked) -> Result<Answer, Refusal> {
        let limit = if asked.limit == 0 { PAGE } else { (asked.limit as usize).min(PAGE_AT_MOST) };
        // A page goes on from the first key after the last one answered: a range read, not the table again per page.
        let from = asked.after.as_ref().map(|after| [strength_key(after).key, vec![0]].concat()).unwrap_or_default();
        let mut page = StrengthPage { rows: Vec::new(), next: None };
        for (stored, row) in view.scan_range(&kinds::TABLE_STRENGTH, &from, None, usize::MAX) {
            if row.kind != kinds::STRENGTH || !row.place.is_inside(&cx.place) {
                continue;
            }
            let (Some(claim_key), Ok(strength)) = (stored.strip_suffix(b"/strength").map(|k| RowKey::new(TABLE_CLAIM, k.to_vec())), row.read_in_form::<StrengthRow>()) else { continue };
            // A strength row whose claim the caller is not shown (archived, closed to him) is not answered.
            let Ok((_, claim)) = self.claim_shown(cx, view, core, &claim_key) else { continue };
            let (score, offered) = self.scored(cx, view, &claim_key, claim.predicate.as_str(), &strength)?;
            if asked.offered_to_archive && !offered {
                continue;
            }
            if page.rows.len() == limit {
                page.next = page.rows.last().map(|last: &StrengthSeen| last.claim.clone());
                break;
            }
            page.rows.push(StrengthSeen { claim: claim_key, distinct_sources: strength.distinct_sources, sittings_and_speakers: strength.sittings_and_speakers, last_activity: Moment(strength.last_activity), quiet_until: strength.quiet_until.map(Moment), score, offered_to_archive: offered });
        }
        Ok(read_only(&page))
    }

    /// `consolidate.conflict.page`: the open markers about one subject that the caller may read, each with its
    /// members. A marker one of whose members the caller is not shown is not answered. No answer is appended yet
    /// (the settlement waits for the core), so every marker's answer is none.
    fn conflict_page(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: ConflictPageAsked) -> Result<Answer, Refusal> {
        let subject = EntityId(Id::from_stored(&asked.subject.key).filter(|_| asked.subject.table == TABLE_ENTITY).ok_or_else(|| Refusal::new(words::NOT_SHOWN, "the subject is an entity's key"))?);
        let limit = if asked.limit == 0 { PAGE } else { (asked.limit as usize).min(PAGE_AT_MOST) };
        let mut page = ConflictPage { markers: Vec::new(), next: None };
        for (key, row, claim) in self.claims_about(cx, view, core, subject)? {
            if row.kind != kinds::CONFLICT_OPEN || claim.belief != BeliefState::Believed || asked.after.as_ref().is_some_and(|after| key <= *after) {
                continue;
            }
            let Some(members) = core.memory().sources_of(view, &key).filter(|s| s.not_shown == 0).map(|s| s.shown) else { continue };
            if page.markers.len() == limit {
                page.next = page.markers.last().map(|last: &MarkerSeen| last.marker.clone());
                break;
            }
            page.markers.push(MarkerSeen { marker: key, members, opened_at: row.stamp.when, answer: None });
        }
        Ok(read_only(&page))
    }

    /// `consolidate.health`: counts over the claims the caller may read inside the call's place.
    fn health(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let quiet_ms = self.archive_policy(cx)?.quiet_ms;
        let filter = Filter { inside: Some(cx.place), ..Filter::default() };
        let seen = core.memory().read_rows_after(view, &TABLE_CLAIM, &filter, &[], None, CLAIMS_OF_ONE_READ_AT_MOST + 1);
        if seen.len() > CLAIMS_OF_ONE_READ_AT_MOST {
            return Err(Refusal::new(words::OVER_CEILING, format!("at most {CLAIMS_OF_ONE_READ_AT_MOST} claims in one count: ask at a narrower place")));
        }
        let mut health = Health::default();
        for s in &seen {
            let Some(claim) = s.row.read::<ClaimBody>() else { continue };
            match &s.row.kind {
                kind if *kind == kinds::CONFLICT_OPEN => health.open_markers += u32::from(claim.belief == BeliefState::Believed),
                kind if *kind == kinds::CONFLICT_RESOLVED => health.answered_markers += 1,
                _ if is_head(&s.row, &claim) => {
                    health.believed += 1;
                    health.quiet += u32::from(cx.at.0.saturating_sub(s.row.stamp.when.0) >= quiet_ms);
                }
                _ => {}
            }
        }
        health.strength_rows = view.scan(&kinds::TABLE_STRENGTH, &[]).into_iter().filter(|(_, row)| row.kind == kinds::STRENGTH && row.place.is_inside(&cx.place)).count() as u32;
        Ok(read_only(&health))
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
    fn archive(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: ClaimNamed) -> Result<Answer, Refusal> {
        // A run again after a hold: the archive this act started before is asked first, since the claim it archived
        // is no longer shown to the reads below.
        match core.inner_outcome(&powers::ARCHIVE, &memorys_frame(cx, &asked.claim)) {
            Some(InnerCall::Done(_) | InnerCall::DoneNotAtHand(_)) => return Ok(read_only(&ArchiveDone { claim: asked.claim, state: ArchiveState::Archived })),
            Some(InnerCall::Held(held)) => return Ok(Answer::waiting_on(held)),
            Some(InnerCall::Refused(_)) | None => {}
        }
        let (row, claim) = self.claim_shown(cx, view, core, &asked.claim)?;
        let (subject, id) = claim_of_key(&asked.claim).expect("a claim's key was read");
        let others = self.claims_about(cx, view, core, subject)?;
        // Pending: a replacement of it that waits as proposed, or an open marker written from it.
        let proposed = others.iter().any(|(_, _, other)| other.supersedes == Some(id) && other.approval == ApprovalState::Proposed);
        let in_marker = others.iter().any(|(key, other, _)| other.kind == kinds::CONFLICT_OPEN && core.memory().sources_of(view, key).is_some_and(|s| s.shown.contains(&asked.claim) || s.not_shown > 0));
        let strength: Option<StrengthRow> = view.get(&strength_key(&asked.claim)).and_then(|row| row.read_in_form().ok());
        let candidate = ArchiveCandidate {
            own_generated: claim.source == Source::Generated && claim.writer.id == cx.actor.id,
            active: claim.belief == BeliefState::Believed,
            approved: claim.approval == ApprovalState::Approved,
            // The old fence's "any critical confirmation settled": Memory holds a critical claim as proposed until it
            // is confirmed, so `approved` above already fences an open confirmation.
            confirmations_settled: true,
            ask_pending: proposed || in_marker,
            learned_at_ms: row.stamp.when.0,
            last_activity_ms: strength.as_ref().map(|s| s.last_activity.max(s.quiet_until.unwrap_or(0))),
        };
        let restored_since = view.get(&restored_key(&asked.claim)).is_some();
        if let Some(fence) = archive_fence(&candidate, cx.at.0, &self.archive_policy(cx)?).or(restored_since.then_some(crate::strength::ArchiveFence::NotQuiet)) {
            return Err(Refusal::new(words::NOT_ARCHIVABLE, format!("the archive is only for the caller's own generated claim that is live, approved, with nothing pending and quiet for {}: {fence:?}", keys::ARCHIVE_QUIET_MS)));
        }
        if let Some(waiting) = self.memorys_verb(cx, core, &powers::ARCHIVE, &asked.claim)? {
            return Ok(waiting);
        }
        Ok(read_only(&ArchiveDone { claim: asked.claim, state: ArchiveState::Archived }))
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

/// The frame of a call of one of Memory's verbs on the row at `key`, at the act's own place.
fn memorys_frame(cx: &ActContext, key: &RowKey) -> Vec<u8> {
    encode(&ActInput { place: Some(cx.place), args: encode(key), ..ActInput::default() })
}

/// The trust a candidate's words carry as evidence: the class of its speaker (words of a tool, of the system or of an
/// unknown speaker are a tool's output, the least trust), never above the label of the record it was read from when
/// that is a record (what arrives is data: a caller who names a person as the speaker of a tool's output gains
/// nothing). A source that is no record (a document) has no label to bound it until the core's read of a row's
/// trust (need G131).
pub fn candidate_evidence(speaker: Speaker, imported: bool, label: Option<Source>) -> Source {
    let role = match speaker {
        Speaker::Person => TurnRole::User,
        Speaker::Agent => TurnRole::Assistant,
        Speaker::Counterparty => TurnRole::Counterparty,
        Speaker::System | Speaker::Tool | Speaker::Injected | Speaker::Unknown => TurnRole::Other,
    };
    let spoken = turn_trust_class(role, imported).unwrap_or(Source::ToolOutput);
    label.map_or(spoken, |label| source_meet(spoken, label))
}

/// The members of a marker over the live replacements of one claim: `None` unless two or more are live and all sit
/// at one place (a marker sits at the place of its members; it never joins two). In key order.
pub fn two_live_replacements(live: impl IntoIterator<Item = (RowKey, Place)>) -> Option<Vec<RowKey>> {
    let live: BTreeMap<RowKey, Place> = live.into_iter().collect();
    let place = *live.values().next()?;
    (live.len() >= 2 && live.values().all(|p| *p == place)).then(|| live.into_keys().collect())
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
            n if *n == verbs::UPKEEP => self.upkeep(cx, view, core),
            n if *n == verbs::CONFLICT_PAGE => self.conflict_page(cx, view, core, self.args(n, cx, input)?),
            n if *n == verbs::HEALTH => self.health(cx, view, core),
            // NEED[G130]: a revert takes a replacement back and keeps the first author; no move of Memory does.
            n if *n == verbs::REVERT => Err(Refusal::new(words::NOT_BUILT, "a revert waits for Memory's move that takes a replacement back and keeps the first author; nothing was changed")),
            // A marker's answer and the demotion wait for Memory's write of several derived items (NEED[G49]: an
            // answer that keeps one member closes the other; a demotion weakens or withdraws a claim of another
            // kind) and, for a verdict, for the typed decision (need G9).
            n if self.declaration.verbs.iter().any(|v| &v.name == n) => Err(Refusal::new(words::NOT_BUILT, format!("{n} is declared and its body waits for Memory's write of several derived items; nothing was changed"))),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not a verb or a job of this pack"))),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{hook} is not a hook of this pack")))
    }
}
