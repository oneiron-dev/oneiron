//! Translate the plan to positional Memory forms without importing Gate or
//! changing core-pack-api. The vault tests exercise both ends of this wire.
use super::*;
use crate::plan::{DerivedItem, Planned, RoundPlan};
use crate::preference::{ObservationTurn, ObservedPreferenceBar, observed_preference_supported};
use core_pack_api::rows::conversation::session_key;
use core_pack_api::rows::memory::ClaimId;
use serde::Deserialize;
use std::cell::RefCell;

const DERIVE: Name = Name::new("memory.derive_batch");
const REVERT: Name = Name::new("memory.revert_claim");

// The positional forms of the three nested calls. Only keys, ids and results
// cross back; no text from the request is stored in the round.
#[derive(Clone, Serialize, Deserialize)]
struct At {
    key: RowKey,
    version: Id,
}

#[derive(Serialize, Deserialize)]
struct Fact {
    subject: At,
    predicate: String,
    value: String,
    evidence: Source,
    sources: Vec<At>,
}

#[derive(Serialize, Deserialize)]
enum Item {
    Claim(Fact),
    Evidence(At, Vec<At>),
    Replace(At, Fact),
    Propose(At, Fact),
    Marker(Vec<At>, Vec<Fact>),
    Demote(At),
    Resolve(At, Option<RowKey>, String),
}

#[derive(Serialize, Deserialize)]
struct Derive {
    round: Id,
    count: u32,
    items: Vec<(Vec<u32>, Item)>,
}

#[derive(Clone, Serialize, Deserialize)]
enum Landed {
    Claim(RowKey),
    Evidence(RowKey),
    Replaced(RowKey, RowKey),
    Proposed(RowKey, RowKey),
    Marker(RowKey, Vec<RowKey>),
    Demoted(RowKey),
    // Answer, open marker, withdrawn losers, and any irreversible approval change.
    Resolved(RowKey, RowKey, Vec<RowKey>, bool),
}

type ItemResult = Result<Landed, (u32, Name)>;

#[derive(Serialize, Deserialize)]
struct Round {
    record: Id,
    count: u32,
    items: Vec<(Vec<u32>, ItemResult)>,
}

type Heads = BTreeMap<ClaimId, (RowKey, Id)>;

// Translate both fresh answers and errors read back from a journal. Older
// journals already carry the pack's words; unrelated refusals pass through.
fn pack_word(word: Name) -> Name {
    match word.as_str() {
        "memory.not_shown" => words::NOT_SHOWN,
        "memory.source_moved" => words::SOURCE_MOVED,
        "memory.changed_since" => words::CHANGED_SINCE,
        "memory.not_one_place" => words::NOT_ONE_PLACE,
        "memory.input_unreadable" => words::INPUT_UNREADABLE,
        "memory.not_archivable" => words::NOT_ARCHIVABLE,
        "memory.setting_unreadable" => words::SETTING_UNREADABLE,
        _ => word,
    }
}

pub(super) fn pack_refusal(mut refusal: Refusal) -> Refusal {
    refusal.word = pack_word(refusal.word);
    refusal
}

fn changed() -> Refusal {
    Refusal::new(words::CHANGED_SINCE, "the claim or the round has changed")
}
fn absent() -> Refusal {
    Refusal::new(words::NOT_SHOWN, "no such claim or round is shown")
}
fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| changed())
}
fn call<T: Serialize>(cx: &ActContext, core: &dyn CoreCalls, verb: &Name, args: &T) -> InnerCall {
    let frame = ActInput {
        place: Some(cx.place),
        args: encode(args),
        ..ActInput::default()
    };
    core.call_verb(verb, &frame.encode())
}
fn journal(cx: &ActContext, view: &dyn View) -> Result<Option<Round>, Refusal> {
    view.get(&RowKey::by_id(kinds::ROUND, cx.act))
        .map(|r| r.read_in_form().map_err(|_| changed()))
        .transpose()
}

fn pin(heads: &Heads, id: ClaimId) -> Result<At, Refusal> {
    let (key, version) = heads.get(&id).ok_or_else(changed)?;
    Ok(At {
        key: key.clone(),
        version: *version,
    })
}

struct Planner<'a> {
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    asked: &'a SettleAsked,
    resolved_subjects: &'a [Option<EntityId>],
    heads: &'a Heads,
    entity_versions: RefCell<HashMap<RowKey, Option<Id>>>,
}

impl Planner<'_> {
    // Intake already checked the pins, places and quotes against this same view.
    fn observation(
        &self,
        key: &RowKey,
        subject: EntityId,
        rows: &mut HashMap<RowKey, Option<Row>>,
    ) -> Option<ObservationTurn> {
        if key.table != TABLE_TURN {
            return None;
        }
        let turn = cached_row(self.view, self.core, rows, key)?
            .read_in_form::<TurnBody>()
            .ok()?;
        let prefix = turn.conversation.0.to_stored();
        let id = Id::from_stored(key.key.strip_prefix(prefix.as_slice())?)?;
        let session = session_key(turn.conversation, turn.session);
        Some(ObservationTurn {
            turn: EntityId(id),
            own_live_turn: turn.author == subject.0,
            live_session: cached_row(self.view, self.core, rows, &session)
                .map(|_| EntityId(turn.session.0)),
        })
    }

    fn below_bar(
        &self,
        cx: &ActContext,
        observed: &[(usize, EntityId)],
    ) -> Result<HashSet<u32>, Refusal> {
        let mut held = HashSet::new();
        if observed.is_empty() {
            return Ok(held);
        }
        let owners = self.core.owners()?;
        let minimum = |key: &Name, default| {
            cx.settings
                .get(key)
                .and_then(|v| v.as_int())
                .and_then(|n| u64::try_from(n).ok())
                .unwrap_or(default)
        };
        let canon = ObservedPreferenceBar::CANON;
        let configured = ObservedPreferenceBar {
            observations: minimum(&keys::OBSERVED_MIN_OBSERVATIONS, canon.observations),
            sessions: minimum(&keys::OBSERVED_MIN_SESSIONS, canon.sessions),
        };
        let mut rows = HashMap::new();
        for &(i, subject) in observed {
            let bar = ObservedPreferenceBar::for_subject(configured, owners.contains(&subject.0));
            let turns: Vec<_> = self.asked.candidates[i]
                .evidence
                .iter()
                .filter_map(|q| self.observation(&q.text.key, subject, &mut rows))
                .collect();
            if bar.and_then(|bar| observed_preference_supported(&turns, bar)) != Some(true) {
                held.insert(i as u32);
            }
        }
        Ok(held)
    }

    fn sources(&self, indices: &[usize]) -> Vec<At> {
        let mut seen = BTreeSet::new();
        let mut sources = Vec::new();
        for i in indices {
            let c = &self.asked.candidates[*i];
            let pins = std::iter::once(&c.source)
                .chain(c.evidence.iter().map(|q| &q.text))
                .chain(&c.witnesses);
            for p in pins {
                if seen.insert(p) {
                    sources.push(At {
                        key: p.key.clone(),
                        version: p.version,
                    });
                }
            }
        }
        sources
    }

    fn fact(&self, indices: &[usize], evidence: Source) -> Result<Fact, Refusal> {
        let candidate = &self.asked.candidates[indices[0]];
        let entity = match &candidate.subject {
            Subject::Entity { entity } => entity.clone(),
            Subject::Named { .. } => {
                let subject = self
                    .resolved_subjects
                    .get(indices[0])
                    .copied()
                    .flatten()
                    .ok_or_else(absent)?;
                RowKey::by_id(TABLE_ENTITY, subject.0)
            }
        };
        let version = (*self
            .entity_versions
            .borrow_mut()
            .entry(entity.clone())
            .or_insert_with(|| {
                self.core
                    .memory()
                    .read_row(self.view, &entity)
                    .map(|r| r.version())
            }))
        .ok_or_else(absent)?;
        Ok(Fact {
            subject: At {
                key: entity,
                version,
            },
            predicate: candidate.predicate.clone(),
            value: candidate.value.clone(),
            evidence,
            sources: self.sources(indices),
        })
    }

    fn translate(&self, item: DerivedItem, first: usize) -> Result<Item, Refusal> {
        use DerivedItem::*;
        let head = |id| pin(self.heads, id);
        Ok(match item {
            Claim {
                candidates, source, ..
            } => Item::Claim(self.fact(&candidates, source)?),
            Evidence { head: id, .. } => Item::Evidence(head(id)?, self.sources(&[first])),
            Replace {
                head: id,
                candidates,
                source,
                ..
            } => Item::Replace(head(id)?, self.fact(&candidates, source)?),
            Propose {
                head: id,
                candidates,
                source,
                ..
            } => Item::Propose(head(id)?, self.fact(&candidates, source)?),
            Marker { heads, candidates } => {
                let mut members = candidates;
                members.sort();
                Item::Marker(
                    heads.into_iter().map(head).collect::<Result<_, _>>()?,
                    members
                        .into_iter()
                        .map(|i| self.fact(&[i], Source::Generated))
                        .collect::<Result<_, _>>()?,
                )
            }
        })
    }
}

fn refused(word: &Name) -> RefusedWhy {
    match word {
        w if *w == words::SOURCE_MOVED || *w == words::CHANGED_SINCE => RefusedWhy::SourceMoved,
        w if *w == words::NOT_ONE_PLACE => RefusedWhy::NotOnePlace,
        w if *w == words::INPUT_UNREADABLE => RefusedWhy::Unstated,
        _ => RefusedWhy::SourceNotShown,
    }
}

fn outcome(result: &ItemResult, candidate: u32) -> Result<ItemOutcome, Refusal> {
    use ItemOutcome::*;
    Ok(match result {
        Err((bad, word)) => Refused {
            why: if candidate == *bad {
                refused(word)
            } else {
                RefusedWhy::DependsOnRefused
            },
        },
        Ok(Landed::Claim(key)) => NewClaim { claim: key.clone() },
        Ok(Landed::Evidence(key)) => Supported { head: key.clone() },
        Ok(Landed::Replaced(old, key)) => Replaced {
            head: old.clone(),
            by: key.clone(),
        },
        Ok(Landed::Proposed(old, key)) => Proposed {
            head: old.clone(),
            proposed: key.clone(),
        },
        Ok(Landed::Marker(key, _)) => ConflictOpen {
            marker: key.clone(),
        },
        _ => return Err(changed()),
    })
}

fn settled(cx: &ActContext, mut items: Vec<ItemSettled>, report: Round) -> Result<Answer, Refusal> {
    if report.count as usize != items.len() {
        return Err(changed());
    }
    let mut round = None;
    for (indices, result) in report.items {
        let result = result.map_err(|(bad, word)| (bad, pack_word(word)));
        if result.is_ok() {
            round = Some(RowKey::by_id(kinds::ROUND, cx.act));
        }
        for (position, i) in indices.into_iter().enumerate() {
            let item = items.get_mut(i as usize).ok_or_else(changed)?;
            item.outcome = match &result {
                Ok(Landed::Evidence(key)) if position != 0 => {
                    ItemOutcome::CountedBefore { head: key.clone() }
                }
                _ => outcome(&result, i)?,
            };
        }
    }
    let word = items.iter().find_map(|item| match item.outcome {
        ItemOutcome::Supported { .. } => Some(words::SUPPORTED),
        ItemOutcome::Replaced { .. } => Some(words::REPLACED),
        ItemOutcome::ConflictOpen { .. } => Some(words::CONFLICT_OPEN),
        ItemOutcome::Held { .. } | ItemOutcome::Proposed { .. } => Some(words::HELD),
        _ => None,
    });
    let mut answer = read_only(&Settled { round, items });
    answer.ends_in = word;
    Ok(answer)
}

impl ConsolidateBody {
    pub(super) fn predicates(
        &self,
        cx: &ActContext,
        key: &Name,
    ) -> Result<BTreeSet<String>, Refusal> {
        let value = self.value(cx, key);
        let bad = || unreadable(key.as_str());
        value
            .as_text()
            .ok_or_else(bad)?
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| Name::parse(s).map(String::from).map_err(|_| bad()))
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        asked: SettleAsked,
        resolved_subjects: &[Option<EntityId>],
        plan: RoundPlan,
        heads: Heads,
    ) -> Result<Answer, Refusal> {
        let planner = Planner {
            view,
            core,
            asked: &asked,
            resolved_subjects,
            heads: &heads,
            entity_versions: RefCell::new(HashMap::new()),
        };
        // A repeated source can count on the first support only if that
        // support lands. Keep its dependents on the same item in the journal.
        let mut supports = BTreeMap::new();
        for (i, item) in plan.items.iter().enumerate() {
            if let DerivedItem::Evidence { head, source } = item {
                supports.insert((*head, source), i);
            }
        }
        let mut groups = vec![Vec::new(); plan.items.len()];
        let mut items = Vec::new();
        for (i, planned) in plan.outcomes.into_iter().enumerate() {
            let candidate = i as u32;
            let outcome = match planned {
                Planned::Held(why) => ItemOutcome::Held { why },
                Planned::Refused(why) => ItemOutcome::Refused { why },
                Planned::CountedBefore { head } | Planned::AlreadySaid { head } => {
                    if let Some(index) = supports.get(&(head, &asked.candidates[i].source.key)) {
                        groups[*index].push(candidate);
                    }
                    ItemOutcome::CountedBefore {
                        head: pin(&heads, head)?.key,
                    }
                }
                Planned::NewClaim { item }
                | Planned::Supported { item, .. }
                | Planned::Replaced { item, .. }
                | Planned::Proposed { item, .. }
                | Planned::ConflictOpen { item } => {
                    groups[item].push(candidate);
                    ItemOutcome::Refused {
                        why: RefusedWhy::DependsOnRefused,
                    }
                }
            };
            items.push(ItemSettled { candidate, outcome });
        }
        // A held inner call can have landed before this re-read. Its atomic
        // journal wins over a second plan made against the new heads.
        let prior = journal(cx, view)?;
        let below_bar = planner.below_bar(cx, &plan.observed_preferences)?;
        let count = items.len() as u32;
        let mut request = Derive {
            round: cx.act,
            count,
            items: Vec::new(),
        };
        for (indices, item) in groups.into_iter().zip(plan.items) {
            // The unit of both the write and the width is a whole item. Never
            // send part of a marker, or credit a duplicate of a held support.
            let hold = if indices.iter().any(|i| below_bar.contains(i)) {
                Some(HeldWhy::ObservedBelowBar)
            } else if prior.is_some() || request.items.len() >= plan.width as usize {
                // Soaking is the wire's wait-until-a-later-round hold. On
                // replay, settled overwrites it for every journalled item.
                Some(HeldWhy::Soaking)
            } else {
                None
            };
            if let Some(why) = hold {
                for i in indices {
                    items[i as usize].outcome = ItemOutcome::Held { why };
                }
                continue;
            }
            let first = indices[0] as usize;
            match planner.translate(item, first) {
                Ok(move_) => request.items.push((indices, move_)),
                Err(r) => {
                    items[first].outcome = ItemOutcome::Refused {
                        why: refused(&r.word),
                    }
                }
            }
        }
        if let Some(report) = prior {
            return settled(cx, items, report);
        }
        if request.items.is_empty() {
            return Ok(read_only(&Settled { round: None, items }));
        }
        let report = match call(cx, core, &DERIVE, &request) {
            InnerCall::Held(id) => return Ok(Answer::waiting_on(id)),
            InnerCall::Refused(r) => return Err(pack_refusal(r)),
            InnerCall::Done(bytes) => decode(&bytes)?,
            InnerCall::DoneNotAtHand(_) => journal(cx, view)?.ok_or_else(changed)?,
        };
        settled(cx, items, report)
    }

    pub(super) fn revert(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        asked: RevertAsked,
    ) -> Result<Answer, Refusal> {
        if asked.round.table != kinds::ROUND || view.get(&asked.round).is_none() {
            return Err(absent());
        }
        match call(cx, core, &REVERT, &asked) {
            InnerCall::Held(id) => Ok(Answer::waiting_on(id)),
            InnerCall::Refused(r) => Err(pack_refusal(r)),
            InnerCall::Done(bytes) => {
                let result: Reverted = decode(&bytes)?;
                let answer = read_only(&result);
                Ok(if result.reverted.is_empty() {
                    answer
                } else {
                    answer.ending_in(words::REVERTED)
                })
            }
            InnerCall::DoneNotAtHand(_) => Err(changed()),
        }
    }

    pub(super) fn demote(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        asked: DemoteAsked,
    ) -> Result<Answer, Refusal> {
        let (row, _) = self.claim_shown(cx, view, core, &asked.claim)?;
        if journal(cx, view)?.is_none() && row.version() != asked.seen {
            return Err(changed());
        }
        one(
            cx,
            view,
            core,
            Item::Demote(At {
                key: asked.claim,
                version: asked.seen,
            }),
        )
    }

    pub(super) fn resolve(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        asked: ConflictSettleAsked,
    ) -> Result<Answer, Refusal> {
        let (row, body) = self.claim_shown(cx, view, core, &asked.marker)?;
        if let Some(report) = journal(cx, view)? {
            return single_answer(cx, report, &asked.marker);
        }
        let members = self
            .open_marker_members(cx, view, core, &asked.marker, &row, &body)
            .ok_or_else(absent)?;
        let (keep, value) = match asked.answer {
            None | Some(ConflictAnswer::LeftToAPerson) => {
                return Ok(read_only(&ConflictSettled {
                    marker: asked.marker,
                    resolved: None,
                    round: None,
                }));
            }
            Some(ConflictAnswer::Dismissed) => (None, "dismissed".into()),
            Some(ConflictAnswer::KeepBoth) => (None, "keep_both".into()),
            Some(ConflictAnswer::KeepOne { keep }) => {
                if !members.contains(&keep) {
                    return Err(absent());
                }
                let key = core_pack_api::base::hex::encode(&keep.key);
                (Some(keep), format!("keep_one:{key}"))
            }
        };
        let at = At {
            key: asked.marker,
            version: row.version(),
        };
        one(cx, view, core, Item::Resolve(at, keep, value))
    }
}

fn one(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    item: Item,
) -> Result<Answer, Refusal> {
    let target = match &item {
        Item::Demote(at) | Item::Resolve(at, ..) => at.key.clone(),
        _ => return Err(changed()),
    };
    let request = Derive {
        round: cx.act,
        count: 1,
        items: vec![(vec![0], item)],
    };
    let report = match call(cx, core, &DERIVE, &request) {
        InnerCall::Held(id) => return Ok(Answer::waiting_on(id)),
        InnerCall::Refused(r) => return Err(pack_refusal(r)),
        InnerCall::Done(bytes) => decode(&bytes)?,
        InnerCall::DoneNotAtHand(_) => journal(cx, view)?.ok_or_else(changed)?,
    };
    single_answer(cx, report, &target)
}

fn single_answer(cx: &ActContext, report: Round, target: &RowKey) -> Result<Answer, Refusal> {
    let round = RowKey::by_id(kinds::ROUND, cx.act);
    match report.items.into_iter().next().ok_or_else(changed)?.1 {
        // ClaimBody has no weight, confidence or stale slot. Withdrawal is
        // the only applicable lever; never report a change to a missing field.
        Ok(Landed::Demoted(claim)) if claim == *target => Ok(read_only(&Demoted {
            claim,
            lever: DemoteLever::Withdraw,
            round,
        })),
        Ok(Landed::Resolved(key, marker, ..)) if marker == *target => {
            Ok(read_only(&ConflictSettled {
                marker,
                resolved: Some(key),
                round: Some(round),
            }))
        }
        Err((_, word)) => Err(Refusal::new(pack_word(word), "Memory refused the change")),
        _ => Err(changed()),
    }
}
