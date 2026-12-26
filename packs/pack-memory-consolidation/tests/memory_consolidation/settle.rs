//! The doors of `consolidate.settle`'s intake (line 17 of the second reading): one place, a pinned text row, cited
//! spans and witnesses, each refused by name through the real reader.

use super::*;
use core_gate::core_body::part_a::memory::{SUPERSEDE_CLAIM, SupersedeClaimInput};
use core_memory::{ApprovalState, BeliefState, Lineage, lineage_key};
use core_pack_api::rows::memory::claim_of_key;
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::store::Row;

fn row(v: &mut Vault, key: &RowKey) -> Row {
    v.rows_and_reopen()
        .into_iter()
        .find(|(k, _)| k == key)
        .unwrap()
        .1
}

fn candidate(v: &mut Vault, who: EntityId, value: &str, source: &RowKey) -> Candidate {
    let at = SourceAt {
        key: source.clone(),
        version: row(v, source).version(),
    };
    let quote = ByteSpan { start: 0, end: 3 };
    Candidate {
        source: at.clone(),
        place: home(),
        text_row: source.clone(),
        passage: quote,
        quote,
        whitespace_folded: false,
        subject: Subject::Entity {
            entity: core_memory::entity_key(who),
        },
        predicate: "fact.drinks".into(),
        value: value.into(),
        confidence: 900,
        speaker: Speaker::Person,
        imported: false,
        made_from: MadeFrom::SavedTags,
        hints: Vec::new(),
        evidence: vec![Cited {
            text: at,
            quote,
            whitespace_folded: false,
        }],
        witnesses: Vec::new(),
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
    v.put_setting(
        keys::SINGLE_VALUED_PREDICATES,
        Value::Text("fact.drinks".into()),
    );
    let person = claim(&mut v, bo, "water", Source::UserStated, &[], "bo", home());
    let other = candidate(&mut v, bo, "tea", &first);
    let ask = SettleAsked {
        candidates: vec![other],
    };
    let answer: Settled = v.owner(verbs::SETTLE, &ask, home());
    let ItemOutcome::Proposed { head, proposed } = &answer.items[0].outcome else {
        panic!("{answer:?}");
    };
    assert_eq!(head, &person);
    assert_eq!(
        row(&mut v, head).read::<ClaimBody>().unwrap().belief,
        BeliefState::Believed
    );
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
    let candidates = vec![bad, dependent, stale, good.clone()];
    let result: Settled = v.owner(verbs::SETTLE, &SettleAsked { candidates }, home());
    assert_eq!(
        result.items[0].outcome,
        ItemOutcome::Refused {
            why: RefusedWhy::SourceNotShown
        }
    );
    assert_eq!(
        result.items[1].outcome,
        ItemOutcome::Refused {
            why: RefusedWhy::DependsOnRefused
        }
    );
    assert_eq!(
        result.items[2].outcome,
        ItemOutcome::Refused {
            why: RefusedWhy::SourceMoved
        }
    );
    let ItemOutcome::NewClaim { claim } = &result.items[3].outcome else {
        panic!("{result:?}")
    };
    let round = result.round.unwrap();
    let bound: Lineage = row(&mut v, &lineage_key(&round)).read().unwrap();
    assert!(bound.sources.contains_key(&more) && !bound.sources.contains_key(&first));
    let before = row(&mut v, claim).read::<ClaimBody>().unwrap();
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
    let denied: Settled = v.owner(
        verbs::SETTLE,
        &SettleAsked {
            candidates: vec![invalid.clone(), invalid],
        },
        home(),
    );
    assert!(denied.round.is_none());
    assert_eq!(
        denied.items[0].outcome,
        ItemOutcome::Refused {
            why: RefusedWhy::SourceNotShown
        }
    );
    assert_eq!(
        denied.items[1].outcome,
        ItemOutcome::Refused {
            why: RefusedWhy::DependsOnRefused
        }
    );
    let candidates = vec![support.clone(), support];
    let ask = SettleAsked { candidates };
    let (bytes, receipt) = done(v.owner_answer(verbs::SETTLE, &ask, home()), &verbs::SETTLE);
    let supported: Settled = decode(&bytes);
    assert_eq!(receipt.word, Some(words::SUPPORTED));
    assert_eq!(
        supported.items[0].outcome,
        ItemOutcome::Supported {
            head: claim.clone()
        }
    );
    assert_eq!(
        supported.items[1].outcome,
        ItemOutcome::CountedBefore {
            head: claim.clone()
        }
    );
    assert_eq!(row(&mut v, claim).read::<ClaimBody>().unwrap(), before);
    let lineage: Lineage = row(&mut v, &lineage_key(claim)).read().unwrap();
    assert!(lineage.written_from.contains(&more) && lineage.written_from.contains(&first));
}

#[test]
fn replacement_revert_keeps_the_original_writer_and_is_not_another_members_to_take() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let dreamer = dreamer(&mut v);
    let prior = generated_claim(&mut v, &dreamer, ana, "coffee", &[]);
    let original = row(&mut v, &prior).read::<ClaimBody>().unwrap();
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
    let ItemOutcome::Replaced { head, by } = &result.items[0].outcome else {
        panic!("{result:?}")
    };
    assert_eq!(*head, prior);
    let side: Lineage = row(&mut v, &lineage_key(by)).read().unwrap();
    assert!(side.written_from.contains(head) && side.written_from.contains(&tea));
    assert_eq!(
        row(&mut v, head).read::<ClaimBody>().unwrap().belief,
        BeliefState::Replaced
    );
    // The listener reads the now-closed head; its strength row must carry
    // the same historical source mark, not Unknown or a second vote.
    let run: UpkeepRun = v.owner(verbs::UPKEEP, &(), home());
    assert_eq!((run.strength_rows, run.refused), (1, 0));
    let strength = pack_memory_consolidation::body::strength_key(by);
    let counted = row(&mut v, &lineage_key(&strength))
        .read::<Lineage>()
        .unwrap();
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
    assert_eq!(row(&mut v, head).read::<ClaimBody>().unwrap(), original);
    assert_eq!(
        row(&mut v, &lineage_key(by)).read::<Lineage>().unwrap(),
        side
    );
    assert_eq!(
        row(&mut v, by).read::<ClaimBody>().unwrap().belief,
        BeliefState::Withdrawn
    );
    // Let the claim listener finish with the two revisions it heard before
    // erasing its input. Neither the listener nor the erase may refuse.
    v.ticks(8);
    v.erase(&tea, home());
    let now = v.rows_and_reopen();
    assert!(
        !now.iter()
            .any(|(k, _)| k == by || k == &undo.round || k == &strength)
    );
    assert_eq!(row(&mut v, head).read::<ClaimBody>().unwrap(), original);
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
    let ItemOutcome::ConflictOpen { marker } = &result.items[0].outcome else {
        panic!("{result:?}")
    };
    let mut answer = ConflictSettleAsked {
        marker: marker.clone(),
        answer: None,
    };
    let still: ConflictSettled = v.owner(verbs::CONFLICT_SETTLE, &answer, home());
    assert!(still.resolved.is_none());
    let page = ConflictPageAsked {
        subject: core_memory::entity_key(ana),
        after: None,
        limit: 0,
    };
    let open: ConflictPage = v.owner(verbs::CONFLICT_PAGE, &page, home());
    let other = open.markers[0]
        .members
        .iter()
        .find(|k| **k != head)
        .unwrap()
        .clone();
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
    let side: Lineage = row(&mut v, &lineage_key(&resolved.resolved.unwrap()))
        .read()
        .unwrap();
    assert!(side.written_from.contains(marker));
    let closed: ConflictPage = v.owner(verbs::CONFLICT_PAGE, &page, home());
    assert!(closed.markers.is_empty());
    assert_eq!(
        row(&mut v, &other).read::<ClaimBody>().unwrap().belief,
        BeliefState::Withdrawn
    );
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
    assert_eq!(
        row(&mut v, &head).read::<ClaimBody>().unwrap().belief,
        BeliefState::Withdrawn
    );
}

#[test]
fn a_pending_replacement_blocks_the_archive_even_hidden_from_the_writer() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let agent = dreamer(&mut v);
    let source = v.keep_record("tea", home());
    let claim = generated_claim(&mut v, &agent, ana, "tea", &[source]);
    let (_, old) = claim_of_key(&claim).unwrap();
    let proposal = SupersedeClaimInput {
        old,
        claim: StateClaimInput {
            kind: Name::new("memory.claim"),
            subject: ana,
            predicate: Name::new("fact.drinks"),
            value: "juice".into(),
            holds: Window::ALWAYS,
            source: Source::Generated,
            stake: Stake::Critical,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"suggestion/1".to_vec(),
        },
    };
    let frame = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&proposal).unwrap(),
        ..ActInput::default()
    };
    let result = v.call(Some(agent.key.clone()), SUPERSEDE_CLAIM, frame, home());
    applied(&mut v, result, &SUPERSEDE_CLAIM);
    let proposed = core_memory::claim_key(
        ana,
        core_memory::claim_id(ana, &proposal.claim.predicate, &proposal.claim.origin),
    );
    let c = row(&mut v, &proposed).read::<ClaimBody>().unwrap();
    assert_eq!(c.approval, ApprovalState::Proposed);
    v.tick_after(quiet_ms() + DAY);
    let ask = ClaimNamed { claim };
    assert_eq!(
        agent_is_refused(&mut v, &agent, verbs::ARCHIVE, &ask),
        words::NOT_ARCHIVABLE
    );
    let owner = v.owner_person().0;
    v.hold_rows(&[proposed], Readers::named([owner]));
    assert_eq!(
        agent_is_refused(&mut v, &agent, verbs::ARCHIVE, &ask),
        words::NOT_ARCHIVABLE
    );
    assert!(
        !v.rows_and_reopen()
            .iter()
            .any(|(k, _)| k == &core_memory::archive_key_of(&ask.claim))
    );
}

#[test]
fn a_hidden_open_conflict_also_blocks_the_checked_archive() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let agent = dreamer(&mut v);
    let source = v.keep_record("tea", home());
    let claim = generated_claim(&mut v, &agent, ana, "coffee", &[]);
    let ask = SettleAsked {
        candidates: vec![candidate(&mut v, ana, "tea", &source)],
    };
    let result: Settled = v.owner(verbs::SETTLE, &ask, home());
    let ItemOutcome::ConflictOpen { marker } = &result.items[0].outcome else {
        panic!("{result:?}")
    };
    v.tick_after(quiet_ms() + DAY);
    let ask = ClaimNamed { claim };
    assert_eq!(
        agent_is_refused(&mut v, &agent, verbs::ARCHIVE, &ask),
        words::NOT_ARCHIVABLE
    );
    let owner = v.owner_person().0;
    v.hold_rows(std::slice::from_ref(marker), Readers::named([owner]));
    let page = ConflictPageAsked {
        subject: core_memory::entity_key(ana),
        after: None,
        limit: 0,
    };
    let hidden: ConflictPage =
        v.done_by(Some(agent.key.clone()), verbs::CONFLICT_PAGE, &page, home());
    assert!(hidden.markers.is_empty());
    assert_eq!(
        agent_is_refused(&mut v, &agent, verbs::ARCHIVE, &ask),
        words::NOT_ARCHIVABLE
    );
}

#[test]
fn restoring_a_settled_claim_does_not_break_transitive_erase() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let root = v.keep_record("first", home());
    let derived = PutRecordInput {
        kind: Name::new("memory.record"),
        text: "tea".into(),
        fields: Default::default(),
        source: Source::Observed,
        level: level::PRIVATE,
        written_from: vec![root.clone()],
        origin: b"observation/1".to_vec(),
        occurred: None,
    };
    let source = core_verb(&mut v, PUT_RECORD, &derived, home());
    let ask = SettleAsked {
        candidates: vec![candidate(&mut v, ana, "tea", &source)],
    };
    let agent = dreamer(&mut v);
    agent_does(&mut v, &agent, verbs::SETTLE, &ask);
    let rows = v.rows_and_reopen();
    let (claim, stored) = rows.iter().find(|(k, _)| k.table == TABLE_CLAIM).unwrap();
    assert_eq!(
        stored.read::<ClaimBody>().unwrap().writer.id,
        agent.person.0
    );
    let (round, _) = rows.iter().find(|(k, _)| k.table == kinds::ROUND).unwrap();
    for k in [claim, round] {
        let l = row(&mut v, &lineage_key(k)).read::<Lineage>().unwrap();
        assert!(l.sources.contains_key(&root));
    }
    v.tick_after(quiet_ms() + DAY);
    let named = ClaimNamed {
        claim: claim.clone(),
    };
    agent_does(&mut v, &agent, verbs::ARCHIVE, &named);
    agent_does(&mut v, &agent, verbs::RESTORE, &named);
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
