//! Source pins, evidence, writer authority and reversible settlement through the Gate.

use super::conversation::Turn;
use super::*;
use ItemOutcome::{
    ConflictOpen, CountedBefore, Held, NewClaim, Proposed, Refused, Replaced, Supported,
};
use core_gate::core_body::part_a::memory::{SUPERSEDE_CLAIM, SupersedeClaimInput};
use core_memory::{ApprovalState, BeliefState, Lineage, lineage_key};
use core_pack_api::rows::memory::claim_of_key;
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::store::Row;
use std::collections::BTreeMap;

fn row(v: &mut Vault, key: &RowKey) -> Row {
    v.rows_and_reopen()
        .into_iter()
        .find(|(k, _)| k == key)
        .unwrap()
        .1
}

pub(super) fn candidate(v: &mut Vault, who: EntityId, value: &str, source: &RowKey) -> Candidate {
    from_source(
        v,
        Subject::Entity {
            entity: core_memory::entity_key(who),
        },
        value,
        source,
    )
}

fn from_source(v: &mut Vault, subject: Subject, value: &str, source: &RowKey) -> Candidate {
    let at = SourceAt {
        key: source.clone(),
        version: row(v, source).version(),
    };
    let quote = ByteSpan { start: 0, end: 3 };
    test_notes::from_saved_tags(home(), at, quote, subject, "fact.drinks", value)
}

#[test]
fn settlement_enforces_fanout_tainted_width_cap_per_round() {
    let mut v = vault();
    v.put_setting(keys::FANOUT_TAINTED, Value::Int(1));
    single_valued(&mut v);
    // Each import can propose a change to a different person's stated head.
    let tea = v.keep_record("tea", home());
    let mut candidates = Vec::new();
    for name in ["ana", "bo"] {
        let who = entity(&mut v, name, home());
        claim(&mut v, who, "water", Source::UserStated, &[], name, home());
        let mut c = candidate(&mut v, who, "tea", &tea);
        c.imported = true;
        candidates.push(c);
    }
    let ask = SettleAsked { candidates };
    let first: Settled = v.owner(verbs::SETTLE, &ask, home());
    let mut deferred = Vec::new();
    for item in &first.items {
        match item.outcome {
            Proposed { .. } => {}
            Held { .. } => deferred.push(ask.candidates[item.candidate as usize].clone()),
            _ => panic!("{item:?}"),
        }
    }
    assert_eq!(first.items.len(), 2);
    assert_eq!(deferred.len(), 1);
    let rows = v.rows_and_reopen();
    assert_eq!(
        rows.iter().filter(|(k, _)| k.table == TABLE_CLAIM).count(),
        3
    );
    let second = settle(&mut v, deferred);
    assert!(matches!(second.items[0].outcome, Proposed { .. }));
}

fn observation(v: &mut Vault, place: Place, from: &[RowKey], origin: &[u8]) -> RowKey {
    let input = PutRecordInput {
        source: Source::Observed,
        written_from: from.to_vec(),
        ..memory::record_input(origin, "tea")
    };
    v.owner_at(PUT_RECORD, &input, place)
}

fn keeper_vault() -> Vault {
    let (keeper, writer) = conversation::keeper();
    installed(
        Build::default()
            .with_pack(keeper, writer)
            .with_pack(declaration(), body()),
    )
}

// Both alternatives name the same pinned bytes, including in a proposal.
fn alternatives(v: &mut Vault, who: EntityId, source: &RowKey) -> Vec<Candidate> {
    let tea = candidate(v, who, "tea", source);
    let coffee = Candidate {
        value: "coffee".into(),
        ..tea.clone()
    };
    vec![tea, coffee]
}

fn settle(v: &mut Vault, candidates: Vec<Candidate>) -> Settled {
    let place = candidates[0].place;
    let expected = candidates.len();
    let settled: Settled = v.owner(verbs::SETTLE, &SettleAsked { candidates }, place);
    assert_eq!(settled.items.len(), expected);
    for (i, item) in settled.items.iter().enumerate() {
        assert_eq!(item.candidate as usize, i);
    }
    settled
}

fn lineage(v: &mut Vault, key: &RowKey) -> Lineage {
    row(v, &lineage_key(key)).read().unwrap()
}

fn single_valued(v: &mut Vault) {
    v.put_setting(
        keys::SINGLE_VALUED_PREDICATES,
        Value::Text("fact.drinks".into()),
    );
}

#[test]
fn settlement_holds_observed_preference_below_bar_and_lands_above_bar() {
    let mut v = keeper_vault();
    let owner = EntityId(v.owner_person().0);
    let place = row(&mut v, &core_memory::entity_key(owner)).place;
    v.put_setting(keys::OBSERVED_MIN_OBSERVATIONS, Value::Int(4));
    v.put_setting(keys::OBSERVED_MIN_SESSIONS, Value::Int(3));
    let mut follows = None;
    let turns = [0, 1, 2, 3, 4].map(|i| {
        let turn = Turn {
            session: i / 2,
            follows,
            ..Turn::new(&format!("order-{i}"), "tea")
        };
        follows = Some(turn.id);
        turn.post(&mut v, None, place).turn
    });
    let source = observation(&mut v, place, &[], b"");
    let mut preference = candidate(&mut v, owner, "tea", &source);
    preference.place = place;
    preference.predicate = "preference.drinks".into();
    let snapshot: BTreeMap<_, _> = v.rows_and_reopen().into_iter().collect();
    let citations = turns.map(|key| {
        let version = snapshot[&key].version();
        Cited {
            text: SourceAt { key, version },
            quote: preference.quote,
            whitespace_folded: false,
        }
    });
    let observed = |v: &mut Vault, indices: [usize; 4]| {
        let mut c = preference.clone();
        c.evidence.extend(indices.map(|i| citations[i].clone()));
        settle(v, vec![c])
    };
    // Three turns in three sessions (one repeated), then four in just two.
    for indices in [[0, 2, 4, 4], [0, 1, 2, 3]] {
        let held = observed(&mut v, indices);
        assert!(held.round.is_none());
        assert_eq!(
            held.items[0].outcome,
            Held {
                why: HeldWhy::ObservedBelowBar
            }
        );
    }
    let landed = observed(&mut v, [0, 1, 2, 4]);
    assert!(landed.round.is_some());
    let NewClaim { claim } = &landed.items[0].outcome else {
        panic!("{landed:?}");
    };
    assert_eq!(body_of(&mut v, claim).belief, BeliefState::Believed);
}

#[test]
fn pinned_quotes_from_a_live_turn_and_its_later_message_both_settle() {
    let mut v = keeper_vault();
    let order = Turn::new("order", "tea");
    let turn = order.id;
    let posted = order.post(&mut v, None, home());
    let ana = entity(&mut v, "ana", home());
    let own = candidate(&mut v, ana, "tea", &posted.turn);
    let key = conversation::append(&mut v, home(), turn, level::PRIVATE, 0, "and ice");
    let mut later = candidate(&mut v, ana, "ice", &key);
    later.source = own.source.clone();
    later.predicate = "fact.adds".into();
    later.passage = ByteSpan { start: 0, end: 7 };
    later.quote = ByteSpan { start: 4, end: 7 };
    later.evidence[0].quote = later.quote;
    let settled = settle(&mut v, vec![own, later]);
    for item in settled.items {
        assert!(matches!(item.outcome, NewClaim { .. }), "{item:?}");
    }
}

#[test]
fn a_bad_marker_member_refuses_its_dependent_but_an_independent_claim_and_its_evidence_land() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let bo = entity(&mut v, "bo", home());
    let first = v.keep_record("tea", home());
    let more = v.keep_record("tea again", home());
    let mut bad = candidate(&mut v, ana, "coffee", &first);
    // Valid pinned row but not evidence: a proposed claim cannot be built on.
    single_valued(&mut v);
    let person = claim(&mut v, bo, "water", Source::UserStated, &[], "bo", home());
    let other = candidate(&mut v, bo, "tea", &first);
    let answer = settle(&mut v, vec![other]);
    let Proposed { head, proposed } = &answer.items[0].outcome else {
        panic!("{answer:?}");
    };
    assert_eq!(head, &person);
    assert_eq!(body_of(&mut v, head).belief, BeliefState::Believed);
    let proposal = row(&mut v, proposed);
    assert_eq!(
        proposal.read::<ClaimBody>().unwrap().approval,
        ApprovalState::Proposed
    );
    bad.witnesses.push(SourceAt {
        key: proposed.clone(),
        version: proposal.version(),
    });
    let dependent = candidate(&mut v, ana, "tea", &first);
    let mut good = candidate(&mut v, ana, "tea", &more);
    good.predicate = "fact.order".into();
    let mut stale = good.clone();
    stale.source.version = row(&mut v, &first).version();
    let result = settle(&mut v, vec![bad, dependent, stale, good.clone()]);
    let refused_pair = [RefusedWhy::SourceNotShown, RefusedWhy::DependsOnRefused];
    for (i, why) in refused_pair
        .into_iter()
        .chain([RefusedWhy::SourceMoved])
        .enumerate()
    {
        assert_eq!(result.items[i].outcome, Refused { why });
    }
    let NewClaim { claim } = &result.items[3].outcome else {
        panic!("{result:?}")
    };
    let round = result.round.unwrap();
    let bound = lineage(&mut v, &round);
    assert!(bound.sources.contains_key(&more) && !bound.sources.contains_key(&first));
    let before = body_of(&mut v, claim);
    v.put_setting(
        keys::NORMALIZED_TEXT_PREDICATES,
        Value::Text("fact.order".into()),
    );
    let mut support = candidate(&mut v, ana, "TEA", &first);
    support.predicate = good.predicate;
    let mut invalid = support.clone();
    invalid.witnesses.push(SourceAt {
        key: proposed.clone(),
        version: proposal.version(),
    });
    let denied = settle(&mut v, vec![invalid.clone(), invalid]);
    assert!(denied.round.is_none());
    for (item, why) in denied.items.iter().zip(refused_pair) {
        assert_eq!(item.outcome, Refused { why });
    }
    let candidates = vec![support.clone(), support];
    let ask = SettleAsked { candidates };
    let (bytes, receipt) = done(v.owner_answer(verbs::SETTLE, &ask, home()), &verbs::SETTLE);
    let supported: Settled = decode(&bytes);
    assert_eq!(receipt.word, Some(words::SUPPORTED));
    assert_eq!(
        supported.items[0].outcome,
        Supported {
            head: claim.clone()
        }
    );
    assert_eq!(
        supported.items[1].outcome,
        CountedBefore {
            head: claim.clone()
        }
    );
    assert_eq!(body_of(&mut v, claim), before);
    let lineage = lineage(&mut v, claim);
    assert!(lineage.written_from.contains(&more) && lineage.written_from.contains(&first));
}

#[test]
fn replacement_revert_keeps_the_original_writer_and_is_not_another_members_to_take() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let dreamer = steward_agent(&mut v);
    let prior = generated_claim(&mut v, &dreamer, ana, "coffee", &[]);
    let original = body_of(&mut v, &prior);
    let tea = v.keep_record("tea", home());
    v.put_setting(
        keys::SINGLE_VALUED_PREDICATES,
        Value::Text("fact.other, fact.drinks".into()),
    );
    let ask = SettleAsked {
        candidates: vec![candidate(&mut v, ana, "tea", &tea)],
    };
    let (bytes, receipt) = done(v.owner_answer(verbs::SETTLE, &ask, home()), &verbs::SETTLE);
    let result: Settled = decode(&bytes);
    assert_eq!(receipt.word, Some(words::REPLACED));
    let Replaced { head, by } = &result.items[0].outcome else {
        panic!("{result:?}")
    };
    assert_eq!(*head, prior);
    let side = lineage(&mut v, by);
    assert!(side.written_from.contains(head) && side.written_from.contains(&tea));
    assert_eq!(body_of(&mut v, head).belief, BeliefState::Replaced);
    // The listener reads the now-closed head; its strength row must carry
    // the same historical source mark, not Unknown or a second vote.
    let run: UpkeepRun = v.owner(verbs::UPKEEP, &(), home());
    assert_eq!((run.strength_rows, run.refused), (1, 0));
    let strength = pack_memory_consolidation::body::strength_key(by);
    let counted = lineage(&mut v, &strength);
    assert!(!counted.written_from.contains(head));
    assert_eq!(counted.sources[head], side.sources[head]);
    assert!(page(&mut v, false).iter().any(|s| s.claim == *by));
    let undo = RevertAsked {
        round: result.round.unwrap(),
        item: Some(0),
    };
    let bea = v.let_in("Bea", Some(home()));
    let denied = refused(v.call_as(&bea.key, verbs::REVERT, &undo, home()));
    assert_eq!(denied.word, words::NOT_SHOWN);
    let (bytes, receipt) = done(v.owner_answer(verbs::REVERT, &undo, home()), &verbs::REVERT);
    assert_eq!(receipt.word, Some(words::REVERTED));
    let back: Reverted = decode(&bytes);
    assert_eq!(back.reverted, vec![0]);
    assert_eq!(body_of(&mut v, head), original);
    assert_eq!(lineage(&mut v, by), side);
    assert_eq!(body_of(&mut v, by).belief, BeliefState::Withdrawn);
    // Let the claim listener finish with the two revisions it heard before
    // erasing its input. Neither the listener nor the erase may refuse.
    v.ticks(8);
    v.erase(&tea, home());
    let now = v.rows_and_reopen();
    assert!(
        !now.iter()
            .any(|(k, _)| k == by || k == &undo.round || k == &strength)
    );
    assert_eq!(body_of(&mut v, head), original);
    assert_eq!(
        refused(v.owner_answer(verbs::REVERT, &undo, home())).word,
        words::NOT_SHOWN
    );
}

#[test]
fn a_protected_head_stays_under_a_marker_until_an_answer_and_a_stale_demotion_is_refused() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let head = claim(&mut v, ana, "water", Source::Inferred, &[], "first", home());
    let tea = v.keep_record("tea", home());
    for name in [
        keys::SINGLE_VALUED_PREDICATES,
        keys::ACCESS_RESTRICTING_PREDICATES,
    ] {
        v.put_setting(name, Value::Text("fact.drinks".into()));
    }
    let ask = SettleAsked {
        candidates: vec![candidate(&mut v, ana, "tea", &tea)],
    };
    let result: Settled = v.owner(verbs::SETTLE, &ask, home());
    let ConflictOpen { marker } = &result.items[0].outcome else {
        panic!("{result:?}")
    };
    let mut answer = ConflictSettleAsked {
        marker: marker.clone(),
        answer: None,
    };
    let still: ConflictSettled = v.owner(verbs::CONFLICT_SETTLE, &answer, home());
    assert!(still.resolved.is_none() && still.round.is_none());
    let other = sole_conflict(&mut v, ana)
        .members
        .into_iter()
        .find(|k| *k != head)
        .unwrap();
    answer.answer = Some(ConflictAnswer::KeepOne { keep: head.clone() });
    assert_eq!(
        refused(v.owner_answer(verbs::CONFLICT_SETTLE, &answer, home())).word,
        words::CHANGED_SINCE
    );
    let protected = DemoteAsked {
        claim: head.clone(),
        seen: row(&mut v, &head).version(),
    };
    assert_eq!(
        refused(v.owner_answer(verbs::DEMOTE, &protected, home())).word,
        words::CHANGED_SINCE
    );
    v.put_setting(keys::MAY_LIFT_RESTRICTION, Value::Bool(true));
    let resolved: ConflictSettled = v.owner(verbs::CONFLICT_SETTLE, &answer, home());
    let side = lineage(&mut v, &resolved.resolved.unwrap());
    assert!(side.written_from.contains(marker));
    assert!(conflicts(&mut v, ana).is_empty());
    assert_eq!(body_of(&mut v, &other).belief, BeliefState::Withdrawn);
    let mut demote = DemoteAsked {
        claim: head.clone(),
        seen: row(&mut v, &other).version(),
    };
    assert_eq!(
        refused(v.owner_answer(verbs::DEMOTE, &demote, home())).word,
        words::CHANGED_SINCE
    );
    demote.seen = row(&mut v, &head).version();
    let demoted: Demoted = v.owner(verbs::DEMOTE, &demote, home());
    assert_eq!(demoted.lever, DemoteLever::Withdraw);
    assert_eq!(body_of(&mut v, &head).belief, BeliefState::Withdrawn);
}

#[test]
fn a_replacement_or_open_conflict_blocks_archive_even_when_hidden_from_the_writer() {
    enum Blocker {
        Proposal,
        Conflict,
    }
    for blocker in [Blocker::Proposal, Blocker::Conflict] {
        let mut v = vault();
        let ana = entity(&mut v, "ana", home());
        let agent = steward_agent(&mut v);
        let source = v.keep_record("tea", home());
        let (claim, hidden) = match blocker {
            Blocker::Proposal => {
                let claim = generated_claim(&mut v, &agent, ana, "tea", &[source]);
                let mut replacement = statement(ana, "juice", Source::Generated, &[], "suggestion");
                replacement.stake = Stake::Critical;
                let proposal = SupersedeClaimInput {
                    old: claim_of_key(&claim).unwrap().1,
                    claim: replacement,
                };
                agent_act(&mut v, agent, SUPERSEDE_CLAIM, &proposal).unwrap();
                let new = &proposal.claim;
                let id = core_memory::claim_id(ana, &new.predicate, &new.origin);
                let proposed = core_memory::claim_key(ana, id);
                assert_eq!(body_of(&mut v, &proposed).approval, ApprovalState::Proposed);
                (claim, proposed)
            }
            Blocker::Conflict => {
                let claim = generated_claim(&mut v, &agent, ana, "coffee", &[]);
                let c = candidate(&mut v, ana, "tea", &source);
                let result = settle(&mut v, vec![c]);
                let ConflictOpen { marker } = &result.items[0].outcome else {
                    panic!("{result:?}")
                };
                (claim, marker.clone())
            }
        };
        v.tick_after(quiet_ms() + DAY);
        let ask = ClaimNamed { claim };
        let archive = |v: &mut Vault| agent_act(v, agent, verbs::ARCHIVE, &ask);
        assert_eq!(archive(&mut v), Err(words::NOT_ARCHIVABLE));
        let owner = v.owner_person().0;
        v.hold_rows(&[hidden], Readers::named([owner]));
        if matches!(blocker, Blocker::Conflict) {
            let page = ConflictPageAsked {
                subject: core_memory::entity_key(ana),
                after: None,
                limit: 0,
            };
            let hidden: ConflictPage =
                v.done_by(Some(agent.key), verbs::CONFLICT_PAGE, &page, home());
            assert!(hidden.markers.is_empty());
        }
        assert_eq!(archive(&mut v), Err(words::NOT_ARCHIVABLE));
        let mark = core_memory::archive_key_of(&ask.claim);
        assert!(v.rows_and_reopen().iter().all(|(key, _)| *key != mark));
    }
}

#[test]
fn restoring_a_settled_claim_does_not_break_transitive_erase() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let root = v.keep_record("first", home());
    let source = observation(
        &mut v,
        home(),
        std::slice::from_ref(&root),
        b"observation/1",
    );
    let ask = SettleAsked {
        candidates: vec![candidate(&mut v, ana, "tea", &source)],
    };
    let agent = steward_agent(&mut v);
    agent_act(&mut v, agent, verbs::SETTLE, &ask).unwrap();
    let rows = v.rows_and_reopen();
    let (claim, stored) = rows.iter().find(|(k, _)| k.table == TABLE_CLAIM).unwrap();
    assert_eq!(
        stored.read::<ClaimBody>().unwrap().writer.id,
        agent.person.0
    );
    let (round, _) = rows.iter().find(|(k, _)| k.table == kinds::ROUND).unwrap();
    for k in [claim, round] {
        let l = lineage(&mut v, k);
        assert!(l.sources.contains_key(&root));
    }
    v.tick_after(quiet_ms() + DAY);
    let named = ClaimNamed {
        claim: claim.clone(),
    };
    agent_act(&mut v, agent, verbs::ARCHIVE, &named).unwrap();
    agent_act(&mut v, agent, verbs::RESTORE, &named).unwrap();
    assert!(row(&mut v, claim).read::<ClaimBody>().is_some());
    v.erase(&root, home());
    let now = v.rows_and_reopen();
    for k in [claim, round, &source] {
        assert!(
            !now.iter().any(|(key, _)| key == k),
            "{k:?} survived its source"
        );
    }
}

fn body_of(v: &mut Vault, key: &RowKey) -> ClaimBody {
    row(v, key).read().unwrap()
}

fn revert(v: &mut Vault, round: RowKey) -> Reverted {
    v.owner(verbs::REVERT, &RevertAsked { round, item: None }, home())
}

pub(super) fn conflicts(v: &mut Vault, subject: EntityId) -> Vec<MarkerSeen> {
    let ask = ConflictPageAsked {
        subject: core_memory::entity_key(subject),
        after: None,
        limit: 0,
    };
    v.owner::<_, ConflictPage>(verbs::CONFLICT_PAGE, &ask, home())
        .markers
}

fn sole_conflict(v: &mut Vault, subject: EntityId) -> MarkerSeen {
    let mut open = conflicts(v, subject);
    assert_eq!(open.len(), 1, "{open:?}");
    open.remove(0)
}

#[test]
fn agent_round_opens_conflict_marker_against_persons_stated_head() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let agent = steward_agent(&mut v);
    let head = claim(
        &mut v,
        ana,
        "water",
        Source::UserStated,
        &[],
        "first",
        home(),
    );
    let source = v.keep_record("tea or coffee", home());
    let ask = SettleAsked {
        candidates: alternatives(&mut v, ana, &source),
    };
    agent_act(&mut v, agent, verbs::SETTLE, &ask).unwrap();
    let marker = sole_conflict(&mut v, ana);
    assert!(marker.members.contains(&head));
    let proposals: Vec<_> = marker.members.iter().filter(|k| **k != head).collect();
    assert_eq!(proposals.len(), 2);
    for key in &proposals {
        let c = body_of(&mut v, key);
        assert_eq!(c.writer.id, agent.person.0);
        assert_eq!(c.approval, ApprovalState::Proposed);
    }
    let mut decide = ConflictSettleAsked {
        marker: marker.marker,
        answer: Some(ConflictAnswer::KeepOne {
            keep: proposals[0].clone(),
        }),
    };
    assert_eq!(
        agent_act(&mut v, agent, verbs::CONFLICT_SETTLE, &decide).unwrap_err(),
        words::CHANGED_SINCE
    );
    assert_eq!(body_of(&mut v, &head).belief, BeliefState::Believed);
    let keep_one = decide.answer.replace(ConflictAnswer::KeepBoth);
    let both: ConflictSettled = v.owner(verbs::CONFLICT_SETTLE, &decide, home());
    assert!(conflicts(&mut v, ana).is_empty());
    assert_eq!(
        body_of(&mut v, proposals[0]).approval,
        ApprovalState::Proposed
    );
    assert_eq!(revert(&mut v, both.round.unwrap()).reverted, vec![0]);
    decide.answer = keep_one;
    let chosen: ConflictSettled = v.owner(verbs::CONFLICT_SETTLE, &decide, home());
    let undo = revert(&mut v, chosen.round.unwrap());
    assert!(undo.reverted.is_empty());
    assert_eq!(undo.stayed[0].why, StayedWhy::LaterClaimRestsOnIt);
    assert_eq!(
        body_of(&mut v, proposals[0]).approval,
        ApprovalState::Approved
    );
    assert_eq!(
        body_of(&mut v, proposals[1]).approval,
        ApprovalState::Rejected
    );
    assert_eq!(body_of(&mut v, &head).belief, BeliefState::Withdrawn);
    assert_eq!(
        body_of(&mut v, &chosen.resolved.unwrap()).belief,
        BeliefState::Believed
    );
}

#[test]
fn revert_marker_stays_when_later_claim_or_marker_rests_on_a_member() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let tea = v.keep_record("tea", home());
    let mut candidates = alternatives(&mut v, ana, &tea);
    candidates.reverse();
    let first = settle(&mut v, candidates);
    let marker = sole_conflict(&mut v, ana);
    let more = v.keep_record("water", home());
    let candidates = vec![candidate(&mut v, ana, "water", &more)];
    let later = settle(&mut v, candidates);
    assert_eq!(conflicts(&mut v, ana).len(), 2);
    let round = first.round.unwrap();
    let blocked = revert(&mut v, round.clone());
    assert!(blocked.reverted.is_empty());
    assert_eq!(blocked.stayed.len(), 2);
    assert!(
        blocked
            .stayed
            .iter()
            .all(|s| s.why == StayedWhy::LaterClaimRestsOnIt)
    );
    for key in marker.members.iter().chain([&marker.marker]) {
        assert_eq!(body_of(&mut v, key).belief, BeliefState::Believed);
    }
    assert_eq!(revert(&mut v, later.round.unwrap()).reverted, vec![0]);
    assert_eq!(revert(&mut v, round).reverted, vec![0, 1]);
}

#[test]
fn demote_and_conflict_settle_return_round_and_revert_restores_withdrawn_claims() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let agent = steward_agent(&mut v);
    let water = v.keep_record("water", home());
    let head = generated_claim(&mut v, &agent, ana, "water", &[water]);
    let original = body_of(&mut v, &head);
    let lineage = row(&mut v, &lineage_key(&head));
    let ask = DemoteAsked {
        claim: head.clone(),
        seen: row(&mut v, &head).version(),
    };
    let demoted: Demoted = v.owner(verbs::DEMOTE, &ask, home());
    assert_eq!(body_of(&mut v, &head).belief, BeliefState::Withdrawn);
    assert_eq!(revert(&mut v, demoted.round.clone()).reverted, vec![0]);
    assert_eq!(body_of(&mut v, &head), original);
    assert_eq!(row(&mut v, &lineage_key(&head)), lineage);
    let again = revert(&mut v, demoted.round);
    assert_eq!(again.stayed[0].why, StayedWhy::LaterClaimRestsOnIt);

    let tea = v.keep_record("tea", home());
    let candidates = alternatives(&mut v, ana, &tea);
    settle(&mut v, candidates);
    let open = sole_conflict(&mut v, ana);
    let losers: Vec<_> = open
        .members
        .iter()
        .filter(|k| **k != head)
        .map(|k| (k, body_of(&mut v, k)))
        .collect();
    assert_eq!(losers.len(), 2);
    let before = body_of(&mut v, &open.marker);
    let ask = ConflictSettleAsked {
        marker: open.marker.clone(),
        answer: Some(ConflictAnswer::KeepOne { keep: head.clone() }),
    };
    let closed: ConflictSettled = v.owner(verbs::CONFLICT_SETTLE, &ask, home());
    assert!(conflicts(&mut v, ana).is_empty());
    for (key, _) in &losers {
        assert_eq!(body_of(&mut v, key).belief, BeliefState::Withdrawn);
    }
    assert_eq!(revert(&mut v, closed.round.unwrap()).reverted, vec![0]);
    assert_eq!(
        body_of(&mut v, &closed.resolved.unwrap()).belief,
        BeliefState::Withdrawn
    );
    assert_eq!(body_of(&mut v, &open.marker), before);
    for (key, claim) in losers {
        assert_eq!(body_of(&mut v, key), claim);
    }
    assert_eq!(sole_conflict(&mut v, ana).members, open.members);
    assert_eq!(body_of(&mut v, &head), original);
}

#[test]
fn marker_with_two_new_members_indexes_and_reverts_cleanly() {
    use core_memory::index::{RowEntries, TABLE_ROW, encode_row_key};

    let mut v = vault();
    let agent = steward_agent(&mut v);
    v.name_agent(agent.person);
    let ana = entity(&mut v, "ana", home());
    let bo = entity(&mut v, "bo", home());
    let person = claim(&mut v, bo, "water", Source::UserStated, &[], "bo", home());
    let tea = v.keep_record("tea", home());
    let mut candidates = alternatives(&mut v, ana, &tea);
    candidates.push(candidate(&mut v, bo, "tea", &tea));
    let ask = SettleAsked { candidates };
    let result: Settled = v.done_by(Some(agent.key), verbs::SETTLE, &ask, home());
    let marker = sole_conflict(&mut v, ana);
    assert_eq!(marker.members.len(), 2);
    let other = sole_conflict(&mut v, bo);
    let proposed = other.members.iter().find(|k| **k != person).unwrap();
    let indexed = |v: &mut Vault, state| {
        let snapshot: BTreeMap<_, _> = v.rows_and_reopen().into_iter().collect();
        for key in &marker.members {
            let claim = &snapshot[key];
            assert_eq!(claim.read::<ClaimBody>().unwrap().belief, state);
            let index = &snapshot[&RowKey::new(TABLE_ROW, encode_row_key(key))];
            let entries = index.read::<RowEntries>().unwrap();
            assert!(!entries.terms.is_empty());
            assert_eq!(entries.of.row, *key);
            assert_eq!(entries.of.written, claim.stamp.when);
            assert_eq!(index.stamp.basis, claim.stamp.basis);
        }
    };
    indexed(&mut v, BeliefState::Believed);
    let undo = RevertAsked {
        round: result.round.unwrap(),
        item: None,
    };
    let back: Reverted = v.done_by(Some(agent.key), verbs::REVERT, &undo, home());
    assert_eq!(back.reverted, vec![0, 1, 2]);
    assert!(back.stayed.is_empty());
    // Withdrawals must reindex the historical words under the new stamp.
    indexed(&mut v, BeliefState::Withdrawn);
    assert_eq!(body_of(&mut v, proposed).approval, ApprovalState::Rejected);
    assert_eq!(body_of(&mut v, &person).belief, BeliefState::Believed);
    for key in [&marker.marker, &other.marker] {
        assert_eq!(body_of(&mut v, key).belief, BeliefState::Withdrawn);
    }
}

#[test]
fn retrying_imported_or_tool_output_proposal_writes_no_duplicate() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    single_valued(&mut v);
    let head = claim(
        &mut v,
        ana,
        "water",
        Source::UserStated,
        &[],
        "first",
        home(),
    );
    for (text, source) in [("tea", Source::Imported), ("coffee", Source::ToolOutput)] {
        let record = v.keep_record(text, home());
        let mut c = candidate(&mut v, ana, text, &record);
        c.imported = source == Source::Imported;
        if source == Source::ToolOutput {
            c.speaker = Speaker::Tool;
        }
        let ask = SettleAsked {
            candidates: vec![c],
        };
        let first: Settled = v.owner(verbs::SETTLE, &ask, home());
        let Proposed { proposed, .. } = &first.items[0].outcome else {
            panic!("{first:?}")
        };
        let proposal = body_of(&mut v, proposed);
        assert_eq!(proposal.source, source);
        assert_eq!(proposal.approval, ApprovalState::Proposed);
        let retry: Settled = v.owner(verbs::SETTLE, &ask, home());
        assert!(retry.round.is_none());
        assert_eq!(
            retry.items[0].outcome,
            CountedBefore {
                head: proposed.clone()
            }
        );
    }
    assert_eq!(body_of(&mut v, &head).belief, BeliefState::Believed);
    let rows = v.rows_and_reopen();
    assert_eq!(
        rows.iter().filter(|(k, _)| k.table == TABLE_CLAIM).count(),
        3
    );
}

fn vault_with_outside_steward(hold: bool) -> Vault {
    let mut v = vault();
    let machine = v.this_machine();
    v.give(
        machine,
        Some(core_pack_api::decls::grant::roles::STEWARD),
        &[],
        core_grant::Reach::At(home()),
    );
    v.never_ask_for_reversible_work();
    v.put_setting(core_memory::KEY_HOLD_OUTSIDE_CLAIMS, Value::Bool(hold));
    v
}

#[test]
fn replace_honors_hold_outside_claims_both_false_and_true() {
    for hold in [false, true] {
        let mut v = vault_with_outside_steward(hold);
        single_valued(&mut v);
        let ana = entity(&mut v, "ana", home());
        let prior = claim(&mut v, ana, "water", Source::Imported, &[], "first", home());
        let before = row(&mut v, &prior).version();
        let tea = v.keep_record("tea", home());
        let ask = SettleAsked {
            candidates: vec![candidate(&mut v, ana, "tea", &tea)],
        };
        let (bytes, receipt) = done(
            v.as_the_machine(verbs::SETTLE, &ask, home()),
            &verbs::SETTLE,
        );
        let result: Settled = decode(&bytes);
        let (key, approval) = match (&result.items[0].outcome, hold) {
            (Replaced { head, by }, false) => {
                assert_eq!(head, &prior);
                assert_eq!(body_of(&mut v, head).belief, BeliefState::Replaced);
                (by, ApprovalState::Approved)
            }
            (Proposed { head, proposed }, true) => {
                assert_eq!(head, &prior);
                assert_eq!(receipt.word, Some(words::HELD));
                assert_eq!(body_of(&mut v, head).belief, BeliefState::Believed);
                assert_eq!(row(&mut v, head).version(), before);
                (proposed, ApprovalState::Proposed)
            }
            _ => panic!("hold_outside_claims={hold}: {result:?}"),
        };
        let replacement = body_of(&mut v, key);
        assert_eq!(replacement.writer.class, core_memory::WriterClass::Outside);
        assert_eq!(replacement.source, Source::Imported);
        assert_eq!(replacement.approval, approval);
        assert_eq!(
            replacement.supersedes,
            Some(claim_of_key(&prior).unwrap().1)
        );
        if hold {
            let undo = RevertAsked {
                round: result.round.unwrap(),
                item: None,
            };
            let reply = v.as_the_machine(verbs::REVERT, &undo, home());
            let back: Reverted = decode(&done(reply, &verbs::REVERT).0);
            assert_eq!(back.reverted, vec![0]);
            assert_eq!(body_of(&mut v, key).approval, ApprovalState::Rejected);
        }
    }
}

#[test]
fn outside_writer_settles_and_reverts_conflict_under_hold_outside_claims() {
    let mut v = vault_with_outside_steward(true);
    let ana = entity(&mut v, "ana", home());
    let source = v.keep_record("tea or coffee", home());
    let candidates = alternatives(&mut v, ana, &source);
    settle(&mut v, candidates);
    let open = sole_conflict(&mut v, ana);
    let [winner, loser] = open.members.as_slice() else {
        panic!("expected two members")
    };
    for member in [winner, loser] {
        assert_ne!(body_of(&mut v, member).source, Source::UserStated);
    }
    let ask = ConflictSettleAsked {
        marker: open.marker.clone(),
        answer: Some(ConflictAnswer::KeepOne {
            keep: winner.clone(),
        }),
    };
    let (bytes, _) = done(
        v.as_the_machine(verbs::CONFLICT_SETTLE, &ask, home()),
        &verbs::CONFLICT_SETTLE,
    );
    let closed: ConflictSettled = decode(&bytes);
    let resolved = closed.resolved.unwrap();
    let answer = body_of(&mut v, &resolved);
    assert_eq!(answer.predicate, kinds::CONFLICT_RESOLVED);
    assert_eq!(answer.writer.class, core_memory::WriterClass::Outside);
    assert_eq!(answer.source, Source::ToolOutput);
    assert_eq!(answer.approval, ApprovalState::Approved);
    assert_eq!(answer.belief, BeliefState::Believed);
    assert_eq!(body_of(&mut v, &open.marker).belief, BeliefState::Withdrawn);
    assert_eq!(body_of(&mut v, loser).belief, BeliefState::Withdrawn);
    assert_eq!(body_of(&mut v, winner).belief, BeliefState::Believed);
    assert!(conflicts(&mut v, ana).is_empty());

    let undo = RevertAsked {
        round: closed.round.unwrap(),
        item: None,
    };
    let (bytes, _) = done(
        v.as_the_machine(verbs::REVERT, &undo, home()),
        &verbs::REVERT,
    );
    assert_eq!(decode::<Reverted>(&bytes).reverted, vec![0]);
    assert_eq!(body_of(&mut v, &resolved).belief, BeliefState::Withdrawn);
    assert_eq!(body_of(&mut v, loser).belief, BeliefState::Believed);
    let reopened = sole_conflict(&mut v, ana);
    assert_eq!(reopened.marker, open.marker);
    assert_eq!(reopened.members, open.members);
}

fn named(
    v: &mut Vault,
    key: &RowKey,
    text: &str,
    name: &str,
    predicate: &str,
    value: &str,
) -> Candidate {
    let subject = Subject::Named {
        kind: "person".into(),
        name: name.into(),
    };
    let mut c = from_source(v, subject, value, key);
    c.made_from = MadeFrom::Model;
    c.predicate = predicate.into();
    c.passage.end = text.len() as u32;
    c.quote = c.passage;
    c.evidence[0].quote = c.passage;
    c
}

#[test]
fn settle_resolves_named_subject_to_matching_or_source_entity() {
    let mut v = installed(test_notes::notes().with_pack(declaration(), body()));
    let ingrid = contact(&mut v, "ingrid-1", "Ingrid", home());
    let record = "Ingrid moved the heron survey to Tuesday.";
    let key = v.keep_record(record, home());
    let matched = named(
        &mut v,
        &key,
        record,
        "ingrid",
        "fact.moved",
        "the heron survey",
    );
    let mut note = |origin, label, text, name, predicate, value| {
        let key = test_notes::put(&mut v, home(), test_notes::NOTE, origin, label, &[]);
        test_notes::edit(&mut v, home(), &key, 0, text);
        named(&mut v, &key, text, name, predicate, value)
    };
    let fallback = note(
        1,
        "Field Log",
        "Astrid scheduled the marsh inspection for Wednesday.",
        "Astrid",
        "fact.scheduled",
        "marsh inspection",
    );
    let preferred = note(
        2,
        "Boat Log",
        "Ingrid confirmed the boat booking.",
        "INGRID",
        "fact.confirmed",
        "boat booking",
    );
    let note_id = EntityId(Id::from_stored(&fallback.source.key.key).unwrap());
    let results = settle(&mut v, vec![matched, fallback, preferred]);
    assert_eq!(results.items.len(), 3);
    for (item, subject) in results.items.iter().zip([ingrid, note_id, ingrid]) {
        let NewClaim { claim } = &item.outcome else {
            panic!("{item:?}")
        };
        assert_eq!(claim_of_key(claim).unwrap().0, subject);
    }
}

#[test]
fn settle_still_refuses_named_subject_when_no_entity_exists_at_place() {
    let mut v = vault();
    contact(&mut v, "maren-elsewhere", "Maren", elsewhere());
    contact(&mut v, "soren-a", "Soren", home());
    contact(&mut v, "soren-b", "Soren", home());
    let candidates = [
        (
            "Maren",
            "Maren prefers dark roast coffee.",
            "fact.prefers",
            "dark roast coffee",
        ),
        ("soren", "Soren lives in Bergen.", "fact.lives_in", "Bergen"),
    ]
    .map(|(name, text, predicate, value)| {
        let key = v.keep_record(text, home());
        named(&mut v, &key, text, name, predicate, value)
    });
    let result = settle(&mut v, candidates.into());
    assert!(result.round.is_none());
    for item in result.items {
        assert_eq!(
            item.outcome,
            Refused {
                why: RefusedWhy::SubjectNotAnEntity
            }
        );
    }
}
