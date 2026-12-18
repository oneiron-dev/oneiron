//! Opening proposals use the ordinary Check-in store, index, markers and one-spend moves.

use core_base::fingerprint::{Id, Purpose};
use core_checkin::ask::opening::{Evidence, settle};
use core_checkin::ask::{Handover, KIND_HANDOVER, opening, settle_handover};
use core_checkin::*;
use core_decls::grant::roles;
use core_grant::Reach;
use core_people::{PersonId, PersonKind, Strength};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Stamp, View};
use core_scope::ParentChain;
use core_store::{Store, WriteHandle};

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.opening"), &[label.as_bytes()])
}

fn person(label: &str) -> PersonId {
    PersonId::of(&[label.as_bytes()])
}

fn here() -> Here {
    Here {
        machine: id("machine"),
        copy: id("copy"),
        now: Moment(10),
    }
}

fn act(label: &str) -> Act {
    let place = Place::whole_world(id("world"));
    Act {
        held_act: id(label),
        effect: id("frozen"),
        class: classes::REVERSIBLE_WORK,
        reaches: Default::default(),
        undo: Undo::Undoable,
        reach: Reach::At(place),
        place,
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    }
}

fn requester() -> Asker {
    Asker {
        person: person("requester"),
        kind: PersonKind::Agent,
        lineage: [person("parent").0].into(),
        fork: Some(person("fork").0),
        run: Some(id("run")),
        pack: None,
        slot: Some(id("slot")),
        longer_wait_ms: Some(100),
        cutoff: Some(Moment(1)),
    }
}

fn given(row: &AskRow, by: PersonId, reply: Reply) -> AnswerGiven {
    AnswerGiven {
        ask: row.id,
        effect: row.act.effect,
        by,
        reply,
        proof: ProofKind::ConfirmByHand,
        strength: Strength::Key,
    }
}

fn evidence(by: PersonId) -> Evidence {
    Evidence {
        verified: Some(by),
        live_owners: [
            (person("owner"), PersonKind::Human),
            (person("bot"), PersonKind::Agent),
        ]
        .into(),
        frozen_write: true,
        grant_decision: false,
    }
}

fn change(batch: Batch) -> Change {
    let stamp = Stamp {
        who: id("gate"),
        when: here().now,
        basis: id("call"),
        machine: here().machine,
    };
    Change::from_batch(batch, &stamp)
}

fn apply(write: &mut WriteHandle, batch: Batch) {
    write.apply(change(batch)).unwrap();
}

fn ordinary_right() -> AnswererNow {
    AnswererNow {
        may_answer: true,
        live_holders: Default::default(),
    }
}

#[test]
fn opening_checkin_moves() {
    for (reply, byte) in [
        (Reply::ApproveOnce, 0),
        (Reply::StopAsking, 1),
        (Reply::Deny, 2),
        (Reply::ApproveAlways, 3),
    ] {
        assert_eq!(postcard::to_allocvec(&reply).unwrap(), [byte]);
    }
    let (store, mut write) = Store::open_in_memory();
    write.keep_index(ASKS_BY_PERSON);
    let owner = person("owner");
    let bot = person("bot");
    let holder = person("holder");
    let target = act("attached");
    let owners = [bot, owner, bot];
    let (row, batch) = opening::open(
        &store.snapshot(),
        &target,
        &requester(),
        &owners,
        false,
        &here(),
    )
    .unwrap();
    apply(&mut write, batch);
    let view = store.snapshot();
    let mut expected = [owner, bot];
    expected.sort();
    assert_eq!(read_ask(&view, row.id).unwrap().0, row);
    assert!(opening::is_opening(&row));
    assert!(!row.is_handover());
    assert_eq!(row.id, ask_id(&target));
    assert_eq!(row.act.effect, target.effect);
    assert_eq!(row.mode, Mode::AlwaysAsk);
    assert_eq!(row.silence, Silence::Hold);
    assert_eq!(row.to, AskTo::Ladder);
    assert_eq!(
        row.rungs,
        [Rung {
            kind: RungKind::Owners,
            people: expected.to_vec(),
            waits_ms: None,
        }]
    );
    assert_eq!((row.slot, row.cutoff, row.window_ends), (None, None, None));
    assert_eq!(view.scan(&TABLE_ASK, &[]).len(), 1);
    assert_eq!(notice(&view, row.id).unwrap().to, expected);
    assert_eq!(view.markers(&WORK_NOTICE).len(), 1);
    assert!(view.markers(&WORK_SETTLED).is_empty());
    assert!(view.scan(&core_schedule::TABLE_DUE, &[]).is_empty());
    let late = Here {
        now: Moment(u64::MAX),
        ..here()
    };
    assert!(on_due(&view, row.id, &late).unwrap().is_empty());
    for p in expected {
        let indexed = view.indexed(&ASKS_BY_PERSON, &p.0.to_stored()).unwrap();
        assert_eq!(indexed.len(), 1);
        assert_eq!(open_asks(&view, p)[0].id, row.id);
    }
    assert!(open_asks(&view, requester().person).is_empty());
    assert!(open_asks(&view, holder).is_empty());
    let once = given(&row, owner, Reply::ApproveOnce);
    let facts = evidence(owner);
    let elsewhere = Here {
        machine: id("other"),
        ..here()
    };
    assert!(settle(&view, &once, &facts, &elsewhere).is_err());
    let changed = AnswerGiven {
        effect: id("other"),
        ..once.clone()
    };
    assert!(settle(&view, &changed, &facts, &here()).is_err());
    assert!(settle(&view, &once, &evidence(bot), &here()).is_err());
    let unverified = Evidence {
        verified: None,
        ..facts.clone()
    };
    assert!(settle(&view, &once, &unverified, &here()).is_err());
    let mut revoked = evidence(owner);
    revoked.live_owners.remove(&owner);
    assert!(settle(&view, &once, &revoked, &here()).is_err());
    let deny = given(&row, holder, Reply::Deny);
    assert!(settle(&view, &deny, &evidence(holder), &here()).is_err());
    // Acquiring the role after filing does not add the holder to the reached rung.
    let mut promoted = evidence(holder);
    promoted.live_owners.insert(holder, PersonKind::Human);
    assert!(settle(&view, &deny, &promoted, &here()).is_err());
    let mut other = given(&row, bot, Reply::Deny);
    assert!(settle(&view, &other, &evidence(bot), &here()).is_err());
    other.proof = ProofKind::HolderKey;
    let (competing, _) = settle(&view, &other, &evidence(bot), &here()).unwrap();

    apply(
        &mut write,
        pass_answer_on(&once, elsewhere.machine, target.place),
    );
    let passed = answers_passed_on(&store.snapshot()).pop().unwrap().1;
    assert!(answer(&view, &passed, &ordinary_right(), &here()).is_err());
    let (win, new) = settle(&view, &once, &facts, &here()).unwrap();
    assert!(new);
    apply(&mut write, win);
    assert!(write.apply(change(competing)).is_err());
    let answered = store.snapshot();
    assert_eq!(answered.markers(&WORK_SETTLED).len(), 1);
    assert!(open_asks(&answered, owner).is_empty());
    assert!(open_asks(&answered, bot).is_empty());
    assert!(settle(&answered, &other, &evidence(bot), &here()).is_err());
    assert_eq!(
        settle(&answered, &once, &facts, &here()).unwrap(),
        (Batch::new(), false)
    );
    let different = AnswerGiven {
        proof: ProofKind::HolderKey,
        ..once
    };
    assert!(settle(&answered, &different, &facts, &here()).is_err());
    let bind = bind(&answered, row.id, target.held_act, target.effect, &here()).unwrap();
    apply(&mut write, bind);
    let spend_once = || {
        spend(
            &store.snapshot(),
            row.id,
            target.held_act,
            target.effect,
            &here(),
        )
    };
    apply(&mut write, spend_once().unwrap());
    assert!(spend_once().is_err());
    assert_eq!(
        read_ask(&store.snapshot(), row.id).unwrap().0.state,
        AskState::Spent
    );

    grant_decision(&store, &mut write, owner);
    own_proof(&store, &mut write, owner);
    assert!(store.snapshot().scan(&TABLE_MODE_ROW, &[]).is_empty());
    ordinary_and_handover(&store, &mut write, holder);
}

fn grant_decision(store: &Store, write: &mut WriteHandle, owner: PersonId) {
    let mut target = act("key only");
    target.reads_only = true;
    let file = |act: &Act| {
        opening::open(
            &store.snapshot(),
            act,
            &requester(),
            &[owner],
            false,
            &here(),
        )
    };
    assert!(file(&target).is_err());
    target.reads_only = false;
    target.reaches.insert(effects::ERASE);
    let (row, batch) = file(&target).unwrap();
    assert_eq!(
        row.act.guarded(requester().kind),
        target.guarded(requester().kind)
    );
    apply(write, batch);
    let view = store.snapshot();
    let mut facts = evidence(owner);
    facts.frozen_write = false;
    for reply in [Reply::ApproveOnce, Reply::ApproveAlways, Reply::StopAsking] {
        assert!(settle(&view, &given(&row, owner, reply), &facts, &here()).is_err());
    }
    facts.grant_decision = true;
    let always = given(&row, owner, Reply::ApproveAlways);
    let (batch, new) = settle(&view, &always, &facts, &here()).unwrap();
    assert!(new);
    apply(write, batch);
    let after = store.snapshot();
    assert_eq!(after.raw_rows().count(), view.raw_rows().count());
    let settled = read_ask(&after, row.id).unwrap().0.settlement.unwrap();
    assert_eq!(settled.reply, Reply::ApproveAlways);
    assert_eq!(
        settle(&after, &always, &facts, &here()).unwrap(),
        (Batch::new(), false)
    );
}

fn own_proof(store: &Store, write: &mut WriteHandle, owner: PersonId) {
    let asker = Asker {
        person: owner,
        kind: PersonKind::Human,
        ..requester()
    };
    let excluded = [owner, person("fork"), person("parent")];
    let (held, batch) = opening::open(
        &store.snapshot(),
        &act("held"),
        &asker,
        &excluded,
        false,
        &here(),
    )
    .unwrap();
    assert_eq!(held.state, AskState::Held);
    assert!(held.reached().is_empty());
    apply(write, batch);
    for p in excluded {
        let mut facts = evidence(p);
        facts.live_owners.insert(p, PersonKind::Human);
        let deny = given(&held, p, Reply::Deny);
        assert!(settle(&store.snapshot(), &deny, &facts, &here()).is_err());
    }
    let file = |owners: &[PersonId]| {
        opening::open(
            &store.snapshot(),
            &act("program"),
            &asker,
            owners,
            true,
            &here(),
        )
    };
    assert!(file(&[owner, person("bot")]).is_err());
    let (row, batch) = file(&[owner]).unwrap();
    assert!(opening::is_opening(&row));
    assert_eq!(row.to, AskTo::OwnProof(owner));
    assert_eq!(row.reached(), [owner]);
    apply(write, batch);
    let view = store.snapshot();
    let mut facts = evidence(owner);
    facts.live_owners.remove(&person("bot"));
    facts.grant_decision = true;
    let mut reply = given(&row, owner, Reply::ApproveOnce);
    assert!(settle(&view, &reply, &facts, &here()).is_err());
    reply.proof = ProofKind::HolderKey;
    reply.strength = Strength::LimitedKey;
    assert!(settle(&view, &reply, &facts, &here()).is_err());
    reply.strength = Strength::Key;
    reply.reply = Reply::ApproveAlways;
    assert!(settle(&view, &reply, &facts, &here()).is_err());
    reply.reply = Reply::ApproveOnce;
    assert!(answer(&view, &reply, &ordinary_right(), &here()).is_err());
    apply(write, settle(&view, &reply, &facts, &here()).unwrap().0);

    let target = act("declined");
    let (row, batch) =
        opening::open(&store.snapshot(), &target, &asker, &[owner], true, &here()).unwrap();
    apply(write, batch);
    let mut deny = given(&row, owner, Reply::Deny);
    facts.frozen_write = false;
    facts.grant_decision = false;
    assert!(settle(&store.snapshot(), &deny, &facts, &here()).is_err());
    deny.proof = ProofKind::HolderKey;
    let (batch, new) = settle(&store.snapshot(), &deny, &facts, &here()).unwrap();
    assert!(new);
    apply(write, batch);
    let denied = store.snapshot();
    assert!(spend(&denied, row.id, target.held_act, target.effect, &here()).is_err());
    assert_eq!(
        settle(&denied, &deny, &facts, &here()).unwrap(),
        (Batch::new(), false)
    );
}

fn ordinary_and_handover(store: &Store, write: &mut WriteHandle, holder: PersonId) {
    let target = act("ordinary");
    let candidate = Candidate {
        actor: Actor {
            person: holder,
            kind: PersonKind::Human,
            role: Some(roles::MEMBER),
            is_owner: false,
        },
        holds_power: true,
    };
    // This non-Owner's shipped mode for the very same class is NeverAsk.
    let chain = ParentChain::alone(target.place);
    let rows = read_mode_rows(&store.snapshot());
    let defaults = shipped_role_defaults();
    assert_eq!(
        mode_in_force(&rows, &defaults, &target, &candidate.actor, &chain).mode,
        Mode::NeverAsk
    );
    assert!(may_answer(&candidate, &target, &rows, &defaults, &chain));
    let asker = Asker {
        cutoff: None,
        ..requester()
    };
    let mut plan = AskPlan {
        to: AskTo::Ladder,
        proof: ProofWanted {
            answer: Some(own_proofs(PersonKind::Human)),
            quorum: None,
            window_ms: None,
        },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let mut ladder = Ladder {
        rungs: vec![Rung {
            kind: RungKind::Holders,
            people: vec![holder],
            waits_ms: None,
        }],
        skipped: Vec::new(),
    };
    let (row, batch) = open(
        &store.snapshot(),
        &plan,
        &target,
        &asker,
        ladder.clone(),
        &here(),
    )
    .unwrap();
    apply(write, batch);
    let view = store.snapshot();
    assert!(!opening::is_opening(&row));
    let always = given(&row, holder, Reply::ApproveAlways);
    assert!(answer(&view, &always, &ordinary_right(), &here()).is_err());
    let once = given(&row, holder, Reply::ApproveOnce);
    assert!(settle(&view, &once, &evidence(holder), &here()).is_err());
    apply(
        write,
        answer(&view, &once, &ordinary_right(), &here())
            .unwrap()
            .batch,
    );

    // As in a device hand-over, even the acting Owner's key cannot release this by answer.
    let owner = person("owner");
    let asker = Asker {
        person: owner,
        kind: PersonKind::Human,
        ..asker
    };
    let mut handover = act("hand-over");
    handover.reaches.insert(KIND_HANDOVER);
    plan.to = AskTo::OwnProof(owner);
    plan.proof.answer = Some([ProofKind::HolderKey].into());
    ladder.rungs[0] = Rung {
        kind: RungKind::Owners,
        people: vec![owner],
        waits_ms: None,
    };
    let (row, batch) = open(&store.snapshot(), &plan, &handover, &asker, ladder, &here()).unwrap();
    let request = Handover {
        ask: row.id,
        call: id("file"),
        owner,
        requester: core_people::ProofKind::SignIn,
        verb: core_base::register::Name::new("people.enrol_key"),
        place: handover.place,
        frame: vec![1, 2, 3],
        effect: handover.effect,
    };
    apply(write, batch.and(request.file()));
    assert!(row.is_handover());
    assert!(!opening::is_opening(&row));
    let mut reply = given(&row, owner, Reply::ApproveOnce);
    reply.proof = ProofKind::HolderKey;
    let view = store.snapshot();
    assert!(answer(&view, &reply, &ordinary_right(), &here()).is_err());
    assert!(settle(&view, &reply, &evidence(owner), &here()).is_err());
    let call = id("answer");
    for standing in [Reply::StopAsking, Reply::ApproveAlways] {
        let given = AnswerGiven {
            reply: standing,
            ..reply.clone()
        };
        assert_eq!(
            settle_handover(&view, &given, call, &here())
                .unwrap_err()
                .word,
            words::FLOOR_NOT_LOOSENED
        );
    }
    apply(
        write,
        settle_handover(&view, &reply, call, &here()).unwrap().batch,
    );
    assert_eq!(
        read_ask(&store.snapshot(), row.id).unwrap().0.state,
        AskState::Spent
    );
}
