//! The round planned on values: candidates and the heads they touch in, the list of derived items the round would
//! hand to Memory out. No row is read and none is written here: the body reads, this module decides, Memory writes.
//!
//! The rules (old `dreamer_consolidation/assembly.rs`, `conflict.rs`, `persistence.rs` and `dreamer_promotion.rs`,
//! behind the ported lanes): a candidate is refused alone when its source is not shown, moved, or its quote is not
//! at its span; equal value adds support, and the same source counts once; a lone candidate on a single-valued
//! predicate replaces a unique head that is not trusted more, with no model; a head a person stated is never
//! closed (the replacement waits as proposed); a head that restricts someone's access is not replaced while
//! `consolidate.conflict.may_lift_restriction` is false; every other disagreement is an open marker that keeps
//! every member.

use crate::forms::{ByteSpan, HeldWhy, RefusedWhy};
use crate::lanes::{ConflictIdentity, HeadFacts, LaneRefusal, PriorHead, SetMember, detect_conflicts, normalize_text, replaces_single_valued_head};
use crate::quote::{QuoteBinding, bind_quote};
use crate::trust::{evidence_taint_blocks_consolidation, evidence_trust_meet, replacement_evidence_source};
use core_pack_api::rows::memory::{ClaimId, EntityId, Source};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use std::collections::{BTreeMap, BTreeSet};

/// What the body found when it read a candidate's pinned source through the caller's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceRead {
    /// Not there, or not shown to the caller: one answer.
    NotShown,
    /// Not at the version the candidate names.
    Moved,
    /// Read at the pinned version; the quote is not at its span ([`quote_at_span`]).
    QuoteMissing,
    /// Read at the pinned version, the quote at its span.
    QuoteAtSpan,
    /// The candidate names another place than the round's, or its text row or a cited row stands at another place
    /// than the one it names.
    NotOnePlace,
}

/// The quote-at-span check on the text of a pinned source: both spans lie in the text on character boundaries, the
/// quote inside the passage, and the quoted bytes bind exactly once in the passage, at the quote's own span. (A
/// quote the extractor found only after folding whitespace names the source's own bytes: the same check holds.)
pub fn quote_at_span(text: &str, passage: ByteSpan, quote: ByteSpan) -> bool {
    let (ps, pe, qs, qe) = (passage.start as usize, passage.end as usize, quote.start as usize, quote.end as usize);
    if !(ps <= qs && qs < qe && qe <= pe && pe <= text.len()) || [ps, pe, qs, qe].iter().any(|at| !text.is_char_boundary(*at)) {
        return false;
    }
    bind_quote(&text[ps..pe], &text[qs..qe]) == QuoteBinding::Bound { start: qs - ps, end: qe - ps }
}

/// One candidate as the plan reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanCandidate {
    /// `None`: the subject is words only.
    pub subject: Option<EntityId>,
    pub predicate: String,
    pub value: String,
    pub place: Place,
    /// The pinned source's key: what "the same source" means.
    pub source: RowKey,
    /// The label the source's words carry as evidence (`trust::turn_trust_class`).
    pub evidence: Source,
    pub read: SourceRead,
    /// The act's moment less the moment the source was written.
    pub age_ms: u64,
}

/// One head the candidates may touch: a believed, approved claim the caller is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanHead {
    pub claim: ClaimId,
    pub subject: EntityId,
    pub predicate: String,
    pub value: String,
    pub place: Place,
    pub source: Source,
    /// A person wrote it as their own statement.
    pub stated_by_person: bool,
    /// The sources it already names.
    pub counted: BTreeSet<RowKey>,
    /// It restricts someone's access.
    pub restricts_access: bool,
    /// Approved by a person or a rule. An unvetted head (a generated claim still proposed) takes no evidence, is
    /// never replaced and joins no conflict: a candidate equal to it is already said (old FIX 12043).
    pub vetted: bool,
}

/// The Settings in force and the predicate rules, as values.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PlanRules {
    pub min_sources: u32,
    pub soak_ms: u64,
    /// The predicates that hold one value at a time. A predicate not named here is never replaced with no verdict.
    pub single_valued: BTreeSet<String>,
    /// The predicates whose text values are compared folded (case, spacing, punctuation; old `PredicateKeyRules`'
    /// `normalize_text`). Every other predicate compares its value's exact bytes.
    pub normalized_text: BTreeSet<String>,
    pub may_lift_restriction: bool,
    pub fanout_clean: u32,
    pub fanout_tainted: u32,
}

/// One derived item the round would hand to Memory. `candidates` are indexes into the round's input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DerivedItem {
    /// A new claim written from the distinct sources of its candidates.
    Claim { candidates: Vec<usize>, sources: Vec<RowKey>, source: Source },
    /// One evidence edge more on a head; nothing of the head changes.
    Evidence { head: ClaimId, source: RowKey },
    /// The head is closed and the new claim believed.
    Replace { head: ClaimId, candidates: Vec<usize>, sources: Vec<RowKey>, source: Source },
    /// The new claim waits as proposed; the head stays as it is.
    Propose { head: ClaimId, candidates: Vec<usize>, sources: Vec<RowKey>, source: Source },
    /// An open marker over every member: the heads and the candidates that disagree. Nothing is closed.
    Marker { heads: Vec<ClaimId>, candidates: Vec<usize> },
}

/// What the plan says of one candidate. `item` indexes [`RoundPlan::items`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Planned {
    NewClaim { item: usize },
    Supported { head: ClaimId, item: usize },
    CountedBefore { head: ClaimId },
    /// Equal to an unvetted head of the same identity: nothing is written and nothing attaches (old FIX 12043).
    AlreadySaid { head: ClaimId },
    Replaced { head: ClaimId, item: usize },
    Proposed { head: ClaimId, item: usize },
    ConflictOpen { item: usize },
    Held(HeldWhy),
    Refused(RefusedWhy),
}

/// The plan of one round: the items in the order they would be handed over, one line per candidate in input
/// order, and how wide the work on these candidates may fan out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoundPlan {
    pub items: Vec<DerivedItem>,
    pub outcomes: Vec<Planned>,
    pub width: u32,
    /// Candidate index and subject, before the group's evidence meet caps trust at Generated.
    pub observed_preferences: Vec<(usize, EntityId)>,
}

fn before_the_lanes(candidate: &PlanCandidate, rules: &PlanRules) -> Option<Planned> {
    Some(match candidate.read {
        SourceRead::NotShown => Planned::Refused(RefusedWhy::SourceNotShown),
        SourceRead::Moved => Planned::Refused(RefusedWhy::SourceMoved),
        SourceRead::QuoteMissing => Planned::Refused(RefusedWhy::QuoteNotFound),
        SourceRead::NotOnePlace => Planned::Refused(RefusedWhy::NotOnePlace),
        SourceRead::QuoteAtSpan if candidate.subject.is_none() => Planned::Refused(RefusedWhy::SubjectNotAnEntity),
        SourceRead::QuoteAtSpan if candidate.predicate.trim().is_empty() || candidate.value.trim().is_empty() => Planned::Refused(RefusedWhy::Unstated),
        SourceRead::QuoteAtSpan if candidate.age_ms < rules.soak_ms => Planned::Held(HeldWhy::Soaking),
        SourceRead::QuoteAtSpan => return None,
    })
}

/// The distinct sources of a group of candidates, in key order, and the meet of their evidence.
fn sources_and_meet(candidates: &[PlanCandidate], group: &[usize]) -> (Vec<RowKey>, Source) {
    let sources: BTreeSet<RowKey> = group.iter().map(|i| candidates[*i].source.clone()).collect();
    (sources.into_iter().collect(), evidence_trust_meet(group.iter().map(|i| candidates[*i].evidence)))
}

/// Plans one round. Refuses only where a ported lane does (more candidates than its ceiling).
pub fn plan_round(candidates: &[PlanCandidate], heads: &[PlanHead], rules: &PlanRules) -> Result<RoundPlan, LaneRefusal> {
    let mut outcomes: Vec<Option<Planned>> = candidates.iter().map(|c| before_the_lanes(c, rules)).collect();
    let mut items: Vec<DerivedItem> = Vec::new();
    let identity_of = |subject: EntityId, predicate: &str, place: Place| ConflictIdentity { subject, predicate: predicate.to_string(), place, topic: None };
    // PORT of old `routing.rs` lines 43 to 65: only a predicate whose rule says so folds its text.
    let value_key = |predicate: &str, value: &str| if rules.normalized_text.contains(predicate) { normalize_text(value).into_bytes() } else { value.as_bytes().to_vec() };

    // The candidates that reach the lanes, grouped by identity and value: one group is one restatement.
    let mut groups: BTreeMap<(ConflictIdentity, Vec<u8>), Vec<usize>> = BTreeMap::new();
    let mut observed_preferences = Vec::new();
    for (i, c) in candidates.iter().enumerate().filter(|(i, _)| outcomes[*i].is_none()) {
        let subject = c.subject.expect("a candidate with no entity was refused above");
        if crate::preference::is_observed_preference(Some(c.evidence), &c.predicate) {
            observed_preferences.push((i, subject));
        }
        groups.entry((identity_of(subject, &c.predicate, c.place), value_key(&c.predicate, &c.value))).or_default().push(i);
    }
    // A restatement with fewer distinct sources than the floor is held and named.
    groups.retain(|_, group| {
        let enough = sources_and_meet(candidates, group).0.len() as u64 >= u64::from(rules.min_sources);
        if !enough {
            group.iter().for_each(|i| outcomes[*i] = Some(Planned::Held(HeldWhy::BelowMinSources)));
        }
        enough
    });

    let head_of: BTreeMap<ClaimId, &PlanHead> = heads.iter().filter(|h| h.vetted).map(|h| (h.claim, h)).collect();
    let mut unvetted: BTreeMap<(ConflictIdentity, Vec<u8>), ClaimId> = BTreeMap::new();
    for head in heads.iter().filter(|h| !h.vetted) {
        unvetted.entry((identity_of(head.subject, &head.predicate, head.place), value_key(&head.predicate, &head.value))).or_insert(head.claim);
    }
    let mut heads_by_identity: BTreeMap<ConflictIdentity, Vec<&PlanHead>> = BTreeMap::new();
    for head in head_of.values() {
        heads_by_identity.entry(identity_of(head.subject, &head.predicate, head.place)).or_default().push(head);
    }
    // A retry may meet several heads (the very members of its marker), or a
    // proposal beside the original. Do not mint those members a second time.
    let mut credited = BTreeMap::new();
    for h in heads {
        let identity = identity_of(h.subject, &h.predicate, h.place);
        if !h.vetted || heads_by_identity.get(&identity).is_some_and(|v| v.len() > 1) {
            let value = value_key(&h.predicate, &h.value);
            for source in &h.counted {
                credited.insert((identity.clone(), value.clone(), source), h.claim);
            }
        }
    }
    groups.retain(|(identity, value), group| {
        group.retain(|i| {
            let key = (identity.clone(), value.clone(), &candidates[*i].source);
            let Some(&head) = credited.get(&key) else { return true };
            outcomes[*i] = Some(Planned::CountedBefore { head });
            false
        });
        !group.is_empty()
    });
    let live: Vec<(ConflictIdentity, Vec<u8>)> = groups.iter()
        .flat_map(|((identity, value), group)| {
            group.iter().map(move |_| (identity.clone(), value.clone()))
        }).collect();
    let priors: Vec<PriorHead> = head_of.values().map(|h| PriorHead { claim: h.claim, identity: identity_of(h.subject, &h.predicate, h.place), value: value_key(&h.predicate, &h.value), consolidatable: true }).collect();
    let contested: BTreeMap<ConflictIdentity, crate::lanes::ConflictSet> = detect_conflicts(&live, &priors)?.into_iter().map(|set| (set.identity.clone(), set)).collect();

    // Identity by identity, in identity order; inside one, the groups in value order.
    let mut by_identity: BTreeMap<ConflictIdentity, Vec<(Vec<u8>, Vec<usize>)>> = BTreeMap::new();
    for ((identity, value), group) in groups {
        by_identity.entry(identity).or_default().push((value, group));
    }
    for (identity, value_groups) in by_identity {
        let stored = heads_by_identity.get(&identity).cloned().unwrap_or_default();
        let mut contesting = Vec::new();
        for (value, group) in value_groups {
            // An exact restatement only beside ONE head of its identity (old `prior.rs` lines 178 to 201): beside a
            // competing head the candidate is a member of the conflict and supports neither.
            match stored.as_slice() {
                // Equal to the one head: support, each distinct source once; the head keeps its author and value.
                [head] if value_key(&head.predicate, &head.value) == value => {
                    let mut counted = head.counted.clone();
                    for i in &group {
                        outcomes[*i] = Some(if evidence_taint_blocks_consolidation(candidates[*i].evidence) {
                            Planned::Held(HeldWhy::TaintedEvidence)
                        } else if counted.insert(candidates[*i].source.clone()) {
                            items.push(DerivedItem::Evidence { head: head.claim, source: candidates[*i].source.clone() });
                            Planned::Supported { head: head.claim, item: items.len() - 1 }
                        } else {
                            Planned::CountedBefore { head: head.claim }
                        });
                    }
                }
                _ => contesting.push((value, group)),
            }
        }
        if contesting.is_empty() {
            continue;
        }
        let set = contested.get(&identity);
        let prior = set.and_then(|s| s.prior_head).and_then(|id| head_of.get(&id));
        let lone = match (contesting.as_slice(), prior) {
            ([(_, group)], Some(head)) if rules.single_valued.contains(&identity.predicate) => {
                Some((group, *head))
            }
            _ => None,
        };
        let decided = lone.and_then(|(group, head)| {
            let (sources, meet) = sources_and_meet(candidates, group);
            let propose = |source: Source| DerivedItem::Propose { head: head.claim, candidates: group.clone(), sources: sources.clone(), source };
            if head.stated_by_person {
                // A person's statement is not closed by a round, whatever the evidence.
                return Some((propose(meet), true));
            }
            let member = SetMember { claim: head.claim, evidence_meet: meet, corrects: None };
            let facts = HeadFacts { claim: head.claim, subject: head.subject, predicate: head.predicate.clone(), source: Some(head.source) };
            if !replaces_single_valued_head(&[member], Some(&facts), true) || (head.restricts_access && !rules.may_lift_restriction) {
                return None;
            }
            let source = replacement_evidence_source(meet, Some(head.source));
            if evidence_taint_blocks_consolidation(meet) {
                // A tool's output or an import does not launder itself into belief: it waits for a person.
                return Some((propose(source), true));
            }
            Some((DerivedItem::Replace { head: head.claim, candidates: group.clone(), sources, source }, false))
        });
        if let (Some((item, proposed)), Some((group, head))) = (decided, lone) {
            let index = items.len();
            items.push(item);
            for &i in group {
                outcomes[i] = Some(if proposed {
                    Planned::Proposed { head: head.claim, item: index }
                } else {
                    Planned::Replaced { head: head.claim, item: index }
                });
            }
            continue;
        }
        if let Some(set) = set {
            // Count contesting values *after* holding tainted evidence. Several clean
            // restatements of one value cannot open a marker without a prior head.
            contesting.retain_mut(|(_, group)| {
                group.retain(|&i| {
                    let tainted = evidence_taint_blocks_consolidation(candidates[i].evidence);
                    if tainted {
                        outcomes[i] = Some(Planned::Held(HeldWhy::TaintedEvidence));
                    }
                    !tainted
                });
                !group.is_empty()
            });
            if contesting.is_empty() {
                continue;
            }
            if !set.prior_heads.is_empty() || contesting.len() > 1 {
                let members: Vec<_> = contesting
                    .into_iter()
                    .flat_map(|(_, group)| group)
                    .collect();
                for &i in &members {
                    outcomes[i] = Some(Planned::ConflictOpen { item: items.len() });
                }
                items.push(DerivedItem::Marker {
                    heads: set.prior_heads.clone(),
                    candidates: members,
                });
                continue;
            }
        }
        // One uncontested value, including the survivor of a sibling conflict. Only
        // sources still in the group count towards the floor and the evidence meet.
        // A restatement of an unvetted head is already said (old FIX 12043), but
        // an import keeps its review (old `admission.rs` lines 27 to 53).
        for (value, group) in contesting {
            let (sources, source) = sources_and_meet(candidates, &group);
            let said = unvetted
                .get(&(identity.clone(), value))
                .filter(|_| source != Source::Imported);
            let outcome = match said {
                _ if set.is_some() && (sources.len() as u64) < u64::from(rules.min_sources) => {
                    Planned::Held(HeldWhy::BelowMinSources)
                }
                Some(head) => Planned::AlreadySaid { head: *head },
                None if evidence_taint_blocks_consolidation(source) => {
                    Planned::Held(HeldWhy::TaintedEvidence)
                }
                None => {
                    items.push(DerivedItem::Claim { candidates: group.clone(), sources, source });
                    Planned::NewClaim { item: items.len() - 1 }
                }
            };
            group.iter().for_each(|i| outcomes[*i] = Some(outcome.clone()));
        }
    }
    // One tainted candidate makes the whole round's work serial (the Setting's width for tainted content).
    let tainted = candidates.iter().any(|c| evidence_taint_blocks_consolidation(c.evidence));
    let width = if tainted { rules.fanout_tainted } else { rules.fanout_clean };
    Ok(RoundPlan {
        items,
        outcomes: outcomes
            .into_iter()
            .map(|o| o.expect("every candidate is answered"))
            .collect(),
        width,
        observed_preferences,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Id;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    const TEST_ID: Purpose = Purpose::new("consolidate.test");
    fn id(n: u8) -> Id {
        Id::of(TEST_ID, &[&[n]])
    }
    fn row(n: u8) -> RowKey {
        RowKey::by_id(core_pack_api::rows::memory::TABLE_RECORD, id(n))
    }
    fn place(n: u8) -> Place {
        Place::whole_world(id(200 + n))
    }
    fn candidate(value: &str, source: u8, evidence: Source) -> PlanCandidate {
        PlanCandidate { subject: Some(EntityId(id(1))), predicate: "lives_in".into(), value: value.into(), place: place(0), source: row(source), evidence, read: SourceRead::QuoteAtSpan, age_ms: 0 }
    }
    fn head(n: u8, value: &str, source: Source) -> PlanHead {
        PlanHead { claim: ClaimId(id(100 + n)), subject: EntityId(id(1)), predicate: "lives_in".into(), value: value.into(), place: place(0), source, stated_by_person: false, counted: BTreeSet::new(), restricts_access: false, vetted: true }
    }
    fn rules() -> PlanRules {
        PlanRules { min_sources: 1, soak_ms: 0, single_valued: ["lives_in".to_string()].into(), normalized_text: ["lives_in".to_string()].into(), may_lift_restriction: false, fanout_clean: 8, fanout_tainted: 1 }
    }
    fn closes(plan: &RoundPlan, claim: ClaimId) -> bool {
        plan.items.iter().any(|item| matches!(item, DerivedItem::Replace { head, .. } if *head == claim))
    }

    #[test]
    fn a_tainted_sibling_leaves_one_clean_value_to_plan_as_a_claim() {
        let siblings = [
            candidate("Porto", 7, Source::UserStated),
            candidate("Lisbon", 8, Source::Imported),
            candidate(" PORTO ", 9, Source::Observed),
        ];
        // One clean member, or two restatements of the same value.
        for candidates in [&siblings[..2], &siblings[..]] {
            let plan = plan_round(candidates, &[], &rules()).unwrap();
            assert_eq!(plan.outcomes[1], Planned::Held(HeldWhy::TaintedEvidence));
            let [DerivedItem::Claim { candidates: members, sources, .. }] = plan.items.as_slice()
            else {
                panic!("expected one claim, not a marker: {plan:?}");
            };
            assert_eq!(members.len(), candidates.len() - 1);
            assert!(!sources.contains(&row(8)));
            for &i in members {
                assert_eq!(plan.outcomes[i], Planned::NewClaim { item: 0 });
            }
        }
    }

    #[test]
    fn holding_a_tainted_sibling_keeps_disagreements_with_a_clean_value_or_head_open() {
        let siblings = [
            candidate("Lisbon", 7, Source::UserStated),
            candidate("Faro", 8, Source::ToolOutput),
            candidate("Porto", 9, Source::Observed),
        ];
        let h = head(1, "Porto", Source::Generated);
        let clean = plan_round(&siblings, &[], &rules()).unwrap();
        let prior = plan_round(&siblings[..2], &[h.clone()], &rules()).unwrap();
        let cases = [(clean, vec![], vec![0, 2]), (prior, vec![h.claim], vec![0])];
        for (plan, heads, members) in cases {
            assert_eq!(plan.outcomes[1], Planned::Held(HeldWhy::TaintedEvidence));
            for &i in &members {
                assert_eq!(plan.outcomes[i], Planned::ConflictOpen { item: 0 });
            }
            assert_eq!(plan.items, [DerivedItem::Marker { heads, candidates: members }]);
        }
    }

    /// A tool's output or an import never replaces: it waits as proposed, and makes the round's work serial.
    #[test]
    fn tainted_evidence_waits_as_proposed_and_makes_the_round_serial() {
        let h = head(1, "Porto", Source::Imported);
        let plan = plan_round(&[candidate("Lisbon", 7, Source::Imported)], &[h.clone()], &rules()).unwrap();
        assert_eq!(plan.outcomes, vec![Planned::Proposed { head: h.claim, item: 0 }]);
        assert_eq!(plan.width, 1);
        assert_eq!(plan_round(&[candidate("Lisbon", 7, Source::UserStated)], &[], &rules()).unwrap().width, 8);
    }

    /// PORT of old `dreamer_consolidation/resources/prior.rs` lines 178 to 201: a candidate is an exact restatement
    /// only when EXACTLY ONE head matches its identity and that head's value equals it; beside a competing head it is
    /// a member of the conflict, with both heads, and adds no evidence to either.
    #[test]
    fn a_candidate_equal_to_one_of_two_competing_heads_adds_no_evidence_and_both_heads_stand_under_one_marker() {
        let (a, b) = (head(1, "Porto", Source::Generated), head(2, "Faro", Source::Generated));
        let plan = plan_round(&[candidate("Porto", 7, Source::UserStated)], &[a.clone(), b.clone()], &rules()).unwrap();
        assert!(!plan.items.iter().any(|i| matches!(i, DerivedItem::Evidence { .. })), "no support beside a competing head");
        assert_eq!(plan.items, vec![DerivedItem::Marker { heads: vec![a.claim, b.claim], candidates: vec![0] }]);
        assert!(!closes(&plan, a.claim) && !closes(&plan, b.claim));
    }

    #[test]
    fn the_quote_is_at_its_span_only_inside_the_passage_and_exactly_once() {
        let text = "Ana said: I live in Porto. Then: I live in Porto too.";
        let span = |start: usize, end: usize| ByteSpan { start: start as u32, end: end as u32 };
        let at = text.find("I live in Porto").unwrap();
        assert!(quote_at_span(text, span(0, 26), span(at, at + 15)));
        assert!(!quote_at_span(text, span(0, text.len()), span(at, at + 15)), "twice in the passage");
        assert!(!quote_at_span(text, span(0, 26), span(at, at + 15 + 40)), "the quote leaves the passage");
        assert!(!quote_at_span(text, span(0, 26), span(at, at)), "an empty quote");
        assert!(!quote_at_span("é", span(0, 2), span(1, 2)), "not on a character boundary");
        assert!(!quote_at_span(text, span(0, 999), span(at, at + 15)), "the passage leaves the text");
    }

    fn arb_source() -> impl Strategy<Value = Source> {
        prop_oneof![Just(Source::UserStated), Just(Source::Observed), Just(Source::Generated), Just(Source::Imported), Just(Source::ToolOutput)]
    }
    fn arb_read() -> impl Strategy<Value = SourceRead> {
        prop_oneof![6 => Just(SourceRead::QuoteAtSpan), 1 => Just(SourceRead::NotShown), 1 => Just(SourceRead::Moved), 1 => Just(SourceRead::QuoteMissing), 1 => Just(SourceRead::NotOnePlace)]
    }
    fn arb_candidate() -> impl Strategy<Value = PlanCandidate> {
        (0u8..3, 0u8..4, arb_source(), arb_read(), 0u8..2, 0u8..2).prop_map(|(value, source, evidence, read, where_, what)| PlanCandidate {
            predicate: ["lives_in", "likes"][what as usize].into(),
            place: place(where_),
            read,
            ..candidate(["Porto", "Lisbon", "Faro"][value as usize], source, evidence)
        })
    }
    fn arb_head() -> impl Strategy<Value = PlanHead> {
        (0u8..3, 0u8..3, arb_source(), any::<bool>(), any::<bool>(), 0u8..2, 0u8..2, 0u8..4).prop_map(|(n, value, source, person, restricts, where_, what, vetting)| PlanHead {
            predicate: ["lives_in", "likes"][what as usize].into(),
            vetted: vetting != 0,
            place: place(where_),
            stated_by_person: person,
            restricts_access: restricts,
            ..head(n, ["Porto", "Lisbon", "Faro"][value as usize], source)
        })
    }
    fn arb_round() -> impl Strategy<Value = (Vec<PlanCandidate>, Vec<PlanHead>)> {
        // Every head is a claim of its own: the id follows its position.
        (proptest::collection::vec(arb_candidate(), 0..7), proptest::collection::vec(arb_head(), 0..4))
            .prop_map(|(candidates, heads)| (candidates, heads.into_iter().enumerate().map(|(n, h)| PlanHead { claim: ClaimId(id(100 + n as u8)), ..h }).collect()))
    }

    proptest! {
        /// A person's statement is never closed, and no restriction is lifted while the key is false.
        #[test]
        fn no_round_closes_a_persons_head_or_lifts_a_restriction((candidates, heads) in arb_round()) {
            let plan = plan_round(&candidates, &heads, &rules()).unwrap();
            for head in heads.iter().filter(|h| h.stated_by_person || h.restricts_access) {
                prop_assert!(!closes(&plan, head.claim));
            }
        }

        /// Gate sentence 1, third part: the same source handed in twice counts once.
        #[test]
        fn the_same_source_handed_in_twice_counts_once((candidates, heads) in arb_round()) {
            let once = plan_round(&candidates, &heads, &rules()).unwrap();
            let twice: Vec<PlanCandidate> = candidates.iter().chain(candidates.iter()).cloned().collect();
            let again = plan_round(&twice, &heads, &rules()).unwrap();
            let edges = |plan: &RoundPlan| plan.items.iter().filter(|i| matches!(i, DerivedItem::Evidence { .. })).cloned().collect::<Vec<_>>();
            prop_assert_eq!(edges(&once), edges(&again));
            let sources = |plan: &RoundPlan| plan.items.iter().filter_map(|i| match i {
                DerivedItem::Claim { sources, .. } | DerivedItem::Replace { sources, .. } | DerivedItem::Propose { sources, .. } => Some(sources.clone()),
                _ => None,
            }).collect::<Vec<_>>();
            prop_assert_eq!(sources(&once), sources(&again));
            for (i, _) in candidates.iter().enumerate() {
                if let Planned::Supported { head, .. } = &once.outcomes[i] {
                    prop_assert_eq!(&again.outcomes[candidates.len() + i], &Planned::CountedBefore { head: *head });
                }
            }
        }

        /// Gate sentence 2, first part: a candidate whose source is not shown, moved, or whose quote is not at its
        /// span is refused alone and named; every other candidate is planned as if it had not been handed in.
        #[test]
        fn a_refused_candidate_is_named_and_changes_nothing_for_the_others((candidates, heads) in arb_round()) {
            let plan = plan_round(&candidates, &heads, &rules()).unwrap();
            let read: Vec<PlanCandidate> = candidates.iter().filter(|c| c.read == SourceRead::QuoteAtSpan).cloned().collect();
            let without = plan_round(&read, &heads, &rules()).unwrap();
            prop_assert_eq!(plan.items.len(), without.items.len());
            for (c, outcome) in candidates.iter().zip(&plan.outcomes) {
                let named = match c.read {
                    SourceRead::NotShown => Some(RefusedWhy::SourceNotShown),
                    SourceRead::Moved => Some(RefusedWhy::SourceMoved),
                    SourceRead::QuoteMissing => Some(RefusedWhy::QuoteNotFound),
                    SourceRead::NotOnePlace => Some(RefusedWhy::NotOnePlace),
                    SourceRead::QuoteAtSpan => None,
                };
                if let Some(why) = named {
                    prop_assert_eq!(outcome, &Planned::Refused(why));
                }
            }
            let only_read_candidates = plan.items.iter().all(|item| match item {
                DerivedItem::Claim { candidates: c, .. } | DerivedItem::Replace { candidates: c, .. } | DerivedItem::Propose { candidates: c, .. } | DerivedItem::Marker { candidates: c, .. } => c.iter().all(|i| candidates[*i].read == SourceRead::QuoteAtSpan),
                DerivedItem::Evidence { .. } => true,
            });
            prop_assert!(only_read_candidates);
        }

        /// No item joins candidates of two places or two predicates, and a head is touched only by a candidate of
        /// its own place.
        #[test]
        fn no_item_joins_two_places((candidates, heads) in arb_round()) {
            let plan = plan_round(&candidates, &heads, &rules()).unwrap();
            for item in &plan.items {
                let (members, touched): (&[usize], Vec<ClaimId>) = match item {
                    DerivedItem::Claim { candidates, .. } => (candidates, Vec::new()),
                    DerivedItem::Replace { candidates, head, .. } | DerivedItem::Propose { candidates, head, .. } => (candidates, vec![*head]),
                    DerivedItem::Marker { candidates, heads } => (candidates, heads.clone()),
                    DerivedItem::Evidence { .. } => continue,
                };
                let first = &candidates[members[0]];
                prop_assert!(members.iter().all(|i| candidates[*i].place == first.place && candidates[*i].predicate == first.predicate));
                for claim in touched {
                    let head = heads.iter().find(|h| h.claim == claim).unwrap();
                    prop_assert!(head.place == first.place && head.predicate == first.predicate);
                }
            }
        }
    }
}
