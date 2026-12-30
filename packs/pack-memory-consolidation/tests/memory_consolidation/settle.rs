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
fn settlement_enforces_fanout_tainted_width_cap_per_round() {
    let mut v = vault();
    v.put_setting(keys::FANOUT_TAINTED, Value::Int(1));
    v.put_setting(
        keys::SINGLE_VALUED_PREDICATES,
        Value::Text("fact.drinks".into()),
    );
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
            ItemOutcome::Proposed { .. } => {}
            ItemOutcome::Held { .. } => {
                deferred.push(ask.candidates[item.candidate as usize].clone())
            }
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
    let next = SettleAsked {
        candidates: deferred,
    };
    let second: Settled = v.owner(verbs::SETTLE, &next, home());
    assert!(matches!(
        second.items[0].outcome,
        ItemOutcome::Proposed { .. }
    ));
}

#[test]
fn settlement_holds_observed_preference_below_bar_and_lands_above_bar() {
    use core_pack_api::Answer;
    use core_pack_api::rows::conversation::*;
    use core_pack_api::rows::store::{Batch, Draft, Expected};
    use proofs_host::{Steered, Steps, calling_pack};

    let (mut keeper, caller) = calling_pack::calling_any([]);
    keeper.ports_filled.push(PORT_CONVERSATION_KEEPER);
    let steps = Steps::default();
    let writer = Steered::pinned(keeper.pin(), caller, steps.clone());
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(keeper.clone(), writer);
    let mut v = Vault::open(build);
    v.install(&keeper);
    v.install(&declaration());
    let owner = EntityId(v.owner_person().0);
    let place = row(&mut v, &core_memory::entity_key(owner)).place;
    v.put_setting(keys::OBSERVED_MIN_OBSERVATIONS, Value::Int(4));
    v.put_setting(keys::OBSERVED_MIN_SESSIONS, Value::Int(3));

    let conversation = ConversationId::of(&[b"drinks"]);
    let turns = [0u8, 1, 2, 3, 4].map(|n| TurnId::of(&[&[n]]));
    steps.next(calling_pack::CALL, move |call| {
        let at = call.cx.at;
        let level = level::PRIVATE;
        let thread = ConversationBody {
            person: owner.0,
            at,
            level,
            within: None,
            kept: vec![],
        };
        let root = conversation_key(conversation);
        let mut rows = vec![Draft::in_form(root, TABLE_CONVERSATION, place, &thread)];
        let opened = SessionBody {
            conversation,
            at,
            anchor: None,
            seated: None,
            level,
            kept: vec![],
        };
        let sessions = [0u8, 1, 2].map(|n| SessionId::of(&[&[n]]));
        for session in sessions {
            let key = session_key(conversation, session);
            rows.push(Draft::in_form(key, TABLE_SESSION, place, &opened));
        }
        for (i, turn) in turns.into_iter().enumerate() {
            let said = TurnBody {
                conversation,
                session: sessions[i / 2],
                author: owner.0,
                at,
                follows: i.checked_sub(1).map(|j| turns[j]),
                thread: None,
                text: "tea".into(),
                level,
                kept: vec![],
            };
            let key = turn_key(conversation, turn);
            rows.push(Draft::in_form(key, TABLE_TURN, place, &said));
        }
        let mut batch = Batch::new();
        for draft in rows {
            let draft = draft.unwrap();
            batch = batch.expect(draft.key.clone(), Expected::Absent).put(draft);
        }
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    });
    let _: () = v.owner(calling_pack::CALL, &(), place);
    let observation = PutRecordInput {
        kind: Name::new("memory.record"),
        text: "tea".into(),
        fields: Default::default(),
        source: Source::Observed,
        level: level::PRIVATE,
        written_from: vec![],
        origin: vec![],
        occurred: None,
    };
    let source = core_verb(&mut v, PUT_RECORD, &observation, place);
    let mut preference = candidate(&mut v, owner, "tea", &source);
    preference.place = place;
    preference.predicate = "preference.drinks".into();
    let citations = turns.map(|turn| {
        let key = turn_key(conversation, turn);
        let version = row(&mut v, &key).version();
        Cited {
            text: SourceAt { key, version },
            quote: preference.quote,
            whitespace_folded: false,
        }
    });
    let settle = |v: &mut Vault, indices: [usize; 4]| -> Settled {
        let mut c = preference.clone();
        c.evidence.extend(indices.map(|i| citations[i].clone()));
        v.owner(
            verbs::SETTLE,
            &SettleAsked {
                candidates: vec![c],
            },
            place,
        )
    };
    // Three turns in three sessions (one repeated), then four in just two.
    for indices in [[0, 2, 4, 4], [0, 1, 2, 3]] {
        let held = settle(&mut v, indices);
        assert!(held.round.is_none());
        assert_eq!(
            held.items[0].outcome,
            ItemOutcome::Held {
                why: HeldWhy::ObservedBelowBar
            }
        );
    }
    let landed = settle(&mut v, [0, 1, 2, 4]);
    assert!(landed.round.is_some());
    let ItemOutcome::NewClaim { claim } = &landed.items[0].outcome else {
        panic!("{landed:?}");
    };
    assert_eq!(body_of(&mut v, claim).belief, BeliefState::Believed);
}

#[test]
fn pinned_quotes_from_a_live_turn_and_its_later_message_both_settle() {
    use core_pack_api::Answer;
    use core_pack_api::rows::conversation::*;
    use core_pack_api::rows::store::{Batch, Draft, Expected};
    use proofs_host::{Steered, Steps, calling_pack};

    // Let the laboratory pack keep one conversation through the core's keeper port.
    let (mut keeper, caller) = calling_pack::calling_any([]);
    keeper.ports_filled.push(PORT_CONVERSATION_KEEPER);
    let steps = Steps::default();
    let body_of_keeper = Steered::pinned(keeper.pin(), caller, steps.clone());
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(keeper.clone(), body_of_keeper);
    let mut v = Vault::open(build);
    v.install(&keeper);
    v.install(&declaration());
    let conversation = ConversationId::of(&[b"drinks"]);
    let session = SessionId::of(&[b"today"]);
    let turn = TurnId::of(&[b"order"]);
    let message = MessageId::of(&[b"extra"]);
    steps.next(calling_pack::CALL, move |call| {
        let at = call.cx.at;
        let level = level::PRIVATE;
        let person = call.cx.actor.id;
        let thread = ConversationBody {
            person,
            at,
            level,
            within: None,
            kept: vec![],
        };
        let opened = SessionBody {
            conversation,
            at,
            anchor: None,
            seated: None,
            level,
            kept: vec![],
        };
        let first = TurnBody {
            conversation,
            session,
            author: person,
            at,
            follows: None,
            thread: None,
            text: "tea".into(),
            level,
            kept: vec![],
        };
        let later = MessageBody {
            conversation,
            turn,
            order: 0,
            text: "and ice".into(),
            level,
            kept: vec![],
        };
        let root = conversation_key(conversation);
        let start = session_key(conversation, session);
        let extra = message_key(conversation, turn, message);
        let rows = [
            Draft::in_form(root, TABLE_CONVERSATION, home(), &thread),
            Draft::in_form(start, TABLE_SESSION, home(), &opened),
            Draft::in_form(turn_key(conversation, turn), TABLE_TURN, home(), &first),
            Draft::in_form(extra, TABLE_MESSAGE, home(), &later),
        ];
        let mut batch = Batch::new();
        for draft in rows {
            let draft = draft.unwrap();
            batch = batch.expect(draft.key.clone(), Expected::Absent).put(draft);
        }
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    });
    let _: () = v.owner(calling_pack::CALL, &(), home());

    let ana = entity(&mut v, "ana", home());
    let own = candidate(&mut v, ana, "tea", &turn_key(conversation, turn));
    let key = message_key(conversation, turn, message);
    let mut later = candidate(&mut v, ana, "ice", &key);
    later.source = own.source.clone();
    later.predicate = "fact.adds".into();
    later.passage = ByteSpan { start: 0, end: 7 };
    later.quote = ByteSpan { start: 4, end: 7 };
    later.evidence[0].quote = later.quote;
    let ask = SettleAsked {
        candidates: vec![own, later],
    };
    let settled: Settled = v.owner(verbs::SETTLE, &ask, home());
    assert_eq!(settled.items.len(), 2);
    for item in settled.items {
        assert!(
            matches!(item.outcome, ItemOutcome::NewClaim { .. }),
            "{item:?}"
        );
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
    assert!(still.resolved.is_none() && still.round.is_none());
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

fn body_of(v: &mut Vault, key: &RowKey) -> ClaimBody {
    row(v, key).read().unwrap()
}

fn revert(v: &mut Vault, round: RowKey) -> Reverted {
    v.owner(verbs::REVERT, &RevertAsked { round, item: None }, home())
}

fn conflicts(v: &mut Vault, subject: EntityId) -> Vec<MarkerSeen> {
    let ask = ConflictPageAsked {
        subject: core_memory::entity_key(subject),
        after: None,
        limit: 0,
    };
    v.owner::<_, ConflictPage>(verbs::CONFLICT_PAGE, &ask, home())
        .markers
}

#[test]
fn agent_round_opens_conflict_marker_against_persons_stated_head() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let agent = dreamer(&mut v);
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
        candidates: vec![
            candidate(&mut v, ana, "tea", &source),
            candidate(&mut v, ana, "coffee", &source),
        ],
    };
    agent_does(&mut v, &agent, verbs::SETTLE, &ask);
    let mut open = conflicts(&mut v, ana);
    assert_eq!(open.len(), 1);
    let marker = open.remove(0);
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
        agent_is_refused(&mut v, &agent, verbs::CONFLICT_SETTLE, &decide),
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
fn replace_honors_hold_outside_claims_and_reports_proposed() {
    let mut v = vault();
    let machine = v.this_machine();
    v.give(
        machine,
        Some(core_pack_api::decls::grant::roles::STEWARD),
        &[],
        core_grant::Reach::At(home()),
    );
    v.never_ask_for_reversible_work();
    v.put_setting(core_memory::KEY_HOLD_OUTSIDE_CLAIMS, Value::Bool(true));
    v.put_setting(
        keys::SINGLE_VALUED_PREDICATES,
        Value::Text("fact.drinks".into()),
    );
    let ana = entity(&mut v, "ana", home());
    // Clean evidence plans a replacement, but it inherits the head's Imported label.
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
    let ItemOutcome::Proposed { head, proposed } = &result.items[0].outcome else {
        panic!("{result:?}")
    };
    assert_eq!(receipt.word, Some(words::HELD));
    assert_eq!(head, &prior);
    let c = body_of(&mut v, proposed);
    assert_eq!(c.writer.class, core_memory::WriterClass::Outside);
    assert_eq!(c.approval, ApprovalState::Proposed);
    assert_eq!(c.supersedes, Some(claim_of_key(head).unwrap().1));
    assert_eq!(body_of(&mut v, head).belief, BeliefState::Believed);
    assert_eq!(row(&mut v, head).version(), before);
    let undo = RevertAsked {
        round: result.round.unwrap(),
        item: None,
    };
    let (bytes, _) = done(
        v.as_the_machine(verbs::REVERT, &undo, home()),
        &verbs::REVERT,
    );
    assert_eq!(decode::<Reverted>(&bytes).reverted, vec![0]);
    assert_eq!(body_of(&mut v, proposed).approval, ApprovalState::Rejected);
}

#[test]
fn revert_marker_stays_when_later_claim_or_marker_rests_on_a_member() {
    let mut v = vault();
    let ana = entity(&mut v, "ana", home());
    let tea = v.keep_record("tea", home());
    let candidates = vec![
        candidate(&mut v, ana, "coffee", &tea),
        candidate(&mut v, ana, "tea", &tea),
    ];
    let first: Settled = v.owner(verbs::SETTLE, &SettleAsked { candidates }, home());
    let marker = conflicts(&mut v, ana).remove(0);
    let more = v.keep_record("water", home());
    let candidates = vec![candidate(&mut v, ana, "water", &more)];
    let later: Settled = v.owner(verbs::SETTLE, &SettleAsked { candidates }, home());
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
    let agent = dreamer(&mut v);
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
    let candidates = vec![
        candidate(&mut v, ana, "tea", &tea),
        candidate(&mut v, ana, "coffee", &tea),
    ];
    let _: Settled = v.owner(verbs::SETTLE, &SettleAsked { candidates }, home());
    let open = conflicts(&mut v, ana).remove(0);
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
    assert_eq!(conflicts(&mut v, ana)[0].members, open.members);
    assert_eq!(body_of(&mut v, &head), original);
}

#[test]
fn marker_with_two_new_members_indexes_and_reverts_cleanly() {
    use core_memory::index::{RowEntries, TABLE_ROW, encode_row_key};

    let mut v = vault();
    let agent = dreamer(&mut v);
    v.name_agent(agent.person);
    let ana = entity(&mut v, "ana", home());
    let bo = entity(&mut v, "bo", home());
    let person = claim(&mut v, bo, "water", Source::UserStated, &[], "bo", home());
    let tea = v.keep_record("tea", home());
    let ask = SettleAsked {
        candidates: vec![
            candidate(&mut v, ana, "tea", &tea),
            candidate(&mut v, ana, "coffee", &tea),
            candidate(&mut v, bo, "tea", &tea),
        ],
    };
    let result: Settled = v.done_by(Some(agent.key), verbs::SETTLE, &ask, home());
    let marker = conflicts(&mut v, ana).remove(0);
    assert_eq!(marker.members.len(), 2);
    let other = conflicts(&mut v, bo).remove(0);
    let proposed = other.members.iter().find(|k| **k != person).unwrap();
    let indexed = |v: &mut Vault, key: &RowKey, state| {
        let claim = row(v, key);
        assert_eq!(claim.read::<ClaimBody>().unwrap().belief, state);
        let index = row(v, &RowKey::new(TABLE_ROW, encode_row_key(key)));
        let entries = index.read::<RowEntries>().unwrap();
        assert!(!entries.terms.is_empty());
        assert_eq!(entries.of.row, *key);
        assert_eq!(entries.of.written, claim.stamp.when);
        assert_eq!(index.stamp.basis, claim.stamp.basis);
    };
    for member in &marker.members {
        indexed(&mut v, member, BeliefState::Believed);
    }
    let undo = RevertAsked {
        round: result.round.unwrap(),
        item: None,
    };
    let back: Reverted = v.done_by(Some(agent.key), verbs::REVERT, &undo, home());
    assert_eq!(back.reverted, vec![0, 1, 2]);
    assert!(back.stayed.is_empty());
    // Withdrawals keep the historical words under the new stamp, not stale entries.
    for member in &marker.members {
        indexed(&mut v, member, BeliefState::Withdrawn);
    }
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
    v.put_setting(
        keys::SINGLE_VALUED_PREDICATES,
        Value::Text("fact.drinks".into()),
    );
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
        let ItemOutcome::Proposed { proposed, .. } = &first.items[0].outcome else {
            panic!("{first:?}")
        };
        let proposal = body_of(&mut v, proposed);
        assert_eq!(proposal.source, source);
        assert_eq!(proposal.approval, ApprovalState::Proposed);
        let retry: Settled = v.owner(verbs::SETTLE, &ask, home());
        assert!(retry.round.is_none());
        assert_eq!(
            retry.items[0].outcome,
            ItemOutcome::CountedBefore {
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
        v.put_setting(
            keys::SINGLE_VALUED_PREDICATES,
            Value::Text("fact.drinks".into()),
        );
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
            (ItemOutcome::Replaced { head, by }, false) => {
                assert_eq!(head, &prior);
                assert_eq!(body_of(&mut v, head).belief, BeliefState::Replaced);
                (by, ApprovalState::Approved)
            }
            (ItemOutcome::Proposed { head, proposed }, true) => {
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
    }
}

#[test]
fn outside_writer_settles_and_reverts_conflict_under_hold_outside_claims() {
    let mut v = vault_with_outside_steward(true);
    let ana = entity(&mut v, "ana", home());
    let source = v.keep_record("tea or coffee", home());
    let candidates = vec![
        candidate(&mut v, ana, "tea", &source),
        candidate(&mut v, ana, "coffee", &source),
    ];
    let _: Settled = v.owner(verbs::SETTLE, &SettleAsked { candidates }, home());
    let open = conflicts(&mut v, ana).remove(0);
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
    let reopened = conflicts(&mut v, ana).remove(0);
    assert_eq!(reopened.marker, open.marker);
    assert_eq!(reopened.members, open.members);
}
