//! Local verified-effect `Once` branch for Owner-access checks (`opening-run-once`).

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::ask::opening::{self, Evidence};
use core_checkin::{
    ASKS_BY_PERSON, Act, AnswerGiven, AskId, AskState, Asker, Here, ProofKind, Reply, Undo,
    classes, read_ask, spend,
};
use core_decls::grant::{OwnerAccess, owner_open_key};
use core_decls::setting::Value;
use core_gate::kinds::opening::{
    Binding as LocalBinding, approve as approve_local, join as join_local, reserve as reserve_local,
};
use core_gate::{HeldId, ReceiptId};
use core_grant::fold::{FirstGrants, Give, act_kinds, fold_act, payload};
use core_grant::judge::{OwnerAccessIn, owner_access};
use core_grant::{
    GrantId, GrantKind, GrantPart, Holder, Reach, default_role_table, owner_grants_naming,
    setting_key_power,
};
use core_people::{PeoplePart, PersonId, PersonKind, Strength};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Stamp, words};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore};
use core_store::{Store, WriteHandle};
use core_vault::{ActBody, ActId, SignedAct};
use std::collections::{BTreeMap, BTreeSet};

const P: Purpose = Purpose::new("test.gate.opening_run_once");
static VERB: Name = Name::new("vault.receipts");
static OTHER_VERB: Name = Name::new("memory.owner_access");

fn tid(label: &str) -> Id {
    Id::of(P, &[label.as_bytes()])
}

fn world(label: &str) -> Place {
    Place::whole_world(tid(label))
}

fn here() -> Here {
    Here {
        machine: tid("machine"),
        copy: tid("copy"),
        now: Moment(100),
    }
}

fn change(batch: Batch) -> Change {
    let h = here();
    let stamp = Stamp {
        who: tid("gate"),
        when: h.now,
        basis: tid("call"),
        machine: h.machine,
    };
    Change::from_batch(batch, &stamp)
}

fn apply(write: &mut WriteHandle, batch: Batch) {
    write.apply(change(batch)).expect("batch applies");
}

struct GrantBench {
    ks: Keystore,
    keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
    people: PeoplePart,
    grants: GrantPart,
    history: BTreeSet<ActId>,
    seq: u64,
}

impl GrantBench {
    fn new(humans: &[&'static str]) -> Self {
        let mut bench = Self {
            ks: Keystore::in_memory(),
            keys: BTreeMap::new(),
            people: PeoplePart::default(),
            grants: GrantPart::default(),
            history: BTreeSet::new(),
            seq: 0,
        };
        for &name in humans {
            let p = PersonId::of(&[name.as_bytes()]);
            let h = bench.ks.generate();
            bench.people.admit(p, PersonKind::Human);
            bench.people.bind_key(p, bench.ks.public(&h).expect("key"));
            bench.keys.insert(name, (p, h));
        }
        let first = bench.person(humans[0]);
        let fg = FirstGrants::of_build(first, vec![]);
        bench.fold(humans[0], act_kinds::FIRST_GRANTS, payload(&fg), 10);
        bench
    }

    fn person(&self, name: &str) -> PersonId {
        self.keys[name].0
    }

    fn fold(&mut self, by: &str, kind: Name, body_payload: Vec<u8>, at: u64) -> ActId {
        self.seq += 1;
        let h = self.keys[by].1;
        let body = ActBody {
            vault: None,
            kind,
            payload: body_payload,
            signer: self.ks.public(&h).expect("key"),
            seq: self.seq,
            parents: self.history.iter().copied().collect(),
            at: Moment(at),
            actor: None,
        };
        let act = SignedAct::sign(body, &self.ks, &h).expect("sign");
        let known = self.history.clone();
        fold_act(
            &mut self.grants,
            &act,
            &self.people,
            &default_role_table(),
            &ParentChain::default(),
            &known,
        )
        .expect("fold");
        self.history.insert(act.id());
        act.id()
    }

    fn give_named(&mut self, by: &str, to: &str, key: &Name, reach: Reach, at: u64) -> GrantId {
        let power = setting_key_power(key).expect("power");
        let powers: BTreeSet<Name> = [power].into_iter().collect();
        let give = Give::new(
            Holder::person(self.person(to)),
            None,
            powers,
            reach,
            GrantKind::Ordinary,
        );
        let act = self.fold(by, act_kinds::GIVE, payload(&give), at);
        GrantId::of(&[&act.0.to_stored()])
    }

    fn input<'a>(
        &'a self,
        caller: Option<PersonId>,
        direct_eligible: bool,
        verb: &'a Name,
        at: &'a Reach,
        chain: &'a ParentChain,
        pause_after: &'a Value,
        setting_open: bool,
    ) -> OwnerAccessIn<'a> {
        OwnerAccessIn {
            caller,
            direct_eligible,
            verb,
            at,
            grants: &self.grants,
            people: &self.people,
            chain,
            authority_now: Moment(100),
            recording_now: Moment(100),
            pause_after,
            setting_open,
        }
    }
}

fn open_and_settle_once(
    store: &Store,
    write: &mut WriteHandle,
    owner: PersonId,
    requester: PersonId,
    reach: Reach,
    place: Place,
    held_act: Id,
    effect: Id,
    program: bool,
    reply: Reply,
) -> AskId {
    let act = Act {
        held_act,
        effect,
        class: classes::REVERSIBLE_WORK,
        reaches: BTreeSet::new(),
        undo: Undo::Undoable,
        reach,
        place,
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    };
    let asker = Asker {
        person: requester,
        kind: PersonKind::Human,
        lineage: BTreeSet::new(),
        fork: None,
        run: None,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let (row, open_batch) =
        opening::open(&store.snapshot(), &act, &asker, &[owner], program, &here())
            .expect("open ask");
    apply(write, open_batch);
    let proof = if program {
        ProofKind::HolderKey
    } else {
        ProofKind::ConfirmByHand
    };
    let given = AnswerGiven {
        ask: row.id,
        by: owner,
        reply,
        proof,
        strength: Strength::Key,
        effect,
    };
    let facts = Evidence {
        verified: Some(owner),
        live_owners: [(owner, PersonKind::Human)].into_iter().collect(),
        frozen_write: true,
        grant_decision: false,
    };
    let (settle_batch, settled) =
        opening::settle(&store.snapshot(), &given, &facts, &here()).expect("settle ask");
    assert!(settled);
    apply(write, settle_batch);
    row.id
}

fn check_mismatches_and_isolation(
    bench: &GrantBench,
    store: &Store,
    ask: AskId,
    bob: PersonId,
    carol: PersonId,
    key: &Name,
    scope: Reach,
    held_act: Id,
    effect: Id,
) {
    let chain = ParentChain::default();
    let pause_after = Value::Absent;
    let ghost = PersonId::of(&[b"ghost"]);
    let other_key = owner_open_key(OTHER_VERB.as_str()).expect("other key");
    let power_name = setting_key_power(key).expect("power");
    let bad_verb = Name::new("nodot");
    let child_place = world("child");
    let child_scope = Reach::At(child_place);
    let child_chain = ParentChain {
        ancestors: vec![(0, child_place), (1, world("a"))],
    };
    let vault_scope = Reach::Vault;
    let resume = Some((ask, held_act, effect));
    let opening = Some((ask, bob, key.clone(), scope, held_act, effect));

    let make = |caller, verb, at, c| bench.input(caller, true, verb, at, c, &pause_after, false);
    let cases = vec![
        (make(None, &VERB, &scope, &chain), resume, opening.clone()),
        (
            make(Some(ghost), &VERB, &scope, &chain),
            resume,
            opening.clone(),
        ),
        (
            make(Some(bob), &bad_verb, &scope, &chain),
            resume,
            opening.clone(),
        ),
        // Inner / fresh call has no resume.
        (
            make(Some(bob), &VERB, &scope, &chain),
            None,
            opening.clone(),
        ),
        // Missing Gate opening record.
        (make(Some(bob), &VERB, &scope, &chain), resume, None),
        // Mismatched ask / held_act / effect / actor / key / scope.
        (
            make(Some(bob), &VERB, &scope, &chain),
            Some((AskId::of(&[b"other-ask"]), held_act, effect)),
            opening.clone(),
        ),
        (
            make(Some(bob), &VERB, &scope, &chain),
            Some((ask, tid("other-held"), effect)),
            opening.clone(),
        ),
        (
            make(Some(bob), &VERB, &scope, &chain),
            Some((ask, held_act, tid("other-effect"))),
            opening.clone(),
        ),
        (
            make(Some(bob), &VERB, &scope, &chain),
            resume,
            Some((ask, carol, key.clone(), scope, held_act, effect)),
        ),
        (
            make(Some(bob), &VERB, &scope, &chain),
            resume,
            Some((ask, bob, other_key, scope, held_act, effect)),
        ),
        (
            make(Some(bob), &VERB, &scope, &chain),
            resume,
            Some((ask, bob, VERB.clone(), scope, held_act, effect)),
        ),
        (
            make(Some(bob), &VERB, &scope, &chain),
            resume,
            Some((ask, bob, power_name, scope, held_act, effect)),
        ),
        (
            make(Some(bob), &VERB, &scope, &chain),
            resume,
            Some((
                ask,
                bob,
                key.clone(),
                Reach::At(world("b")),
                held_act,
                effect,
            )),
        ),
        (
            make(Some(bob), &VERB, &scope, &chain),
            resume,
            Some((ask, bob, key.clone(), vault_scope, held_act, effect)),
        ),
        // Child place under ParentChain must NOT inherit parent Once opening.
        (
            make(Some(bob), &VERB, &child_scope, &child_chain),
            resume,
            opening.clone(),
        ),
        (
            make(Some(bob), &VERB, &vault_scope, &chain),
            resume,
            opening.clone(),
        ),
    ];

    for (input, res, open) in cases {
        let mut called = false;
        let bound = input.owner_access_bound(
            |_| None,
            res,
            open,
            |a, h, e| {
                called = true;
                spend(&store.snapshot(), a, h, e, &here()).ok()
            },
        );
        assert!(!called, "mismatched case must not invoke verify_spend");
        assert_eq!(bound.ordinary(), OwnerAccess::Closed);
        assert_eq!(bound.once(), None);
        assert!(!bound.is_open());
        assert_eq!(bound.into_spend(), Batch::new());
    }

    // Empty spend batch or failed verification stays Closed.
    let live_bob = make(Some(bob), &VERB, &scope, &chain);
    let empty_spend = live_bob.owner_access_bound(
        |_| None,
        resume,
        opening.clone(),
        |_, _, _| Some(Batch::new()),
    );
    assert!(!empty_spend.is_open());
    assert_eq!(empty_spend.once(), None);
    assert_eq!(empty_spend.into_spend(), Batch::new());

    let no_spend = live_bob.owner_access_bound(|_| None, resume, opening, |_, _, _| None);
    assert!(!no_spend.is_open());
    assert_eq!(no_spend.once(), None);
    assert_eq!(no_spend.into_spend(), Batch::new());
}

fn check_ordinary_precedence(
    bench: &GrantBench,
    store: &Store,
    ann: PersonId,
    bob: PersonId,
    carol: PersonId,
    carol_grant: GrantId,
    ask: AskId,
    key: &Name,
    scope: Reach,
    held_act: Id,
    effect: Id,
) {
    let chain = ParentChain::default();
    let pause_after = Value::Absent;
    let resume = Some((ask, held_act, effect));

    // Direct Owner keeps Direct and does not call verify_spend.
    let mut called = false;
    let direct_in = bench.input(Some(ann), true, &VERB, &scope, &chain, &pause_after, false);
    let direct = direct_in.owner_access_bound(
        |_| None,
        resume,
        Some((ask, ann, key.clone(), scope, held_act, effect)),
        |a, h, e| {
            called = true;
            spend(&store.snapshot(), a, h, e, &here()).ok()
        },
    );
    assert!(!called);
    assert_eq!(direct.ordinary(), OwnerAccess::Direct);
    assert_eq!(direct.once(), None);
    assert!(direct.is_open());
    assert_eq!(direct.ordinary().grant(), None);
    assert_eq!(direct.into_spend(), Batch::new());

    // Named Grant keeps Named (and Named-specific grant id) and does not call verify_spend.
    let named_in = bench.input(
        Some(carol),
        true,
        &VERB,
        &scope,
        &chain,
        &pause_after,
        false,
    );
    let named = named_in.owner_access_bound(
        |_| None,
        resume,
        Some((ask, carol, key.clone(), scope, held_act, effect)),
        |a, h, e| {
            called = true;
            spend(&store.snapshot(), a, h, e, &here()).ok()
        },
    );
    assert!(!called);
    assert_eq!(
        named.ordinary(),
        OwnerAccess::Named {
            grant: carol_grant,
            giver: ann,
        }
    );
    assert_eq!(named.ordinary().grant(), Some(carol_grant));
    assert_eq!(named.once(), None);
    assert!(named.is_open());
    assert_eq!(named.into_spend(), Batch::new());

    // SettingOpen keeps SettingOpen and does not call verify_spend.
    let setting_in = bench.input(Some(bob), true, &VERB, &scope, &chain, &pause_after, true);
    let setting = setting_in.owner_access_bound(
        |_| None,
        resume,
        Some((ask, bob, key.clone(), scope, held_act, effect)),
        |a, h, e| {
            called = true;
            spend(&store.snapshot(), a, h, e, &here()).ok()
        },
    );
    assert!(!called);
    assert_eq!(setting.ordinary(), OwnerAccess::SettingOpen);
    assert_eq!(setting.ordinary().grant(), None);
    assert_eq!(setting.once(), None);
    assert!(setting.is_open());
    assert_eq!(setting.into_spend(), Batch::new());
}

fn check_vault_program_and_denied(
    bench: &GrantBench,
    store: &Store,
    write: &mut WriteHandle,
    ann: PersonId,
    bob: PersonId,
    key: &Name,
) {
    let chain = ParentChain::default();
    let pause_after = Value::Absent;

    // Vault-scoped opening matches Reach::Vault and rejects Reach::At(world("a")).
    let (v_held, v_eff) = (tid("vault-held"), tid("vault-eff"));
    let v_ask = open_and_settle_once(
        store,
        write,
        ann,
        bob,
        Reach::Vault,
        world("a"),
        v_held,
        v_eff,
        false,
        Reply::ApproveOnce,
    );
    let vault_scope = Reach::Vault;
    let world_scope = Reach::At(world("a"));
    let v_in = bench.input(
        Some(bob),
        true,
        &VERB,
        &vault_scope,
        &chain,
        &pause_after,
        false,
    );
    let v_out = v_in.owner_access_bound(
        |_| None,
        Some((v_ask, v_held, v_eff)),
        Some((v_ask, bob, key.clone(), vault_scope, v_held, v_eff)),
        |a, h, e| spend(&store.snapshot(), a, h, e, &here()).ok(),
    );
    assert_eq!(v_out.ordinary(), OwnerAccess::Closed);
    assert_eq!(v_out.once(), Some(v_ask));
    assert!(v_out.is_open());
    let v_spend = v_out.into_spend();
    assert!(!v_spend.is_empty());

    let world_in = bench.input(
        Some(bob),
        true,
        &VERB,
        &world_scope,
        &chain,
        &pause_after,
        false,
    );
    let mut called = false;
    let world_out = world_in.owner_access_bound(
        |_| None,
        Some((v_ask, v_held, v_eff)),
        Some((v_ask, bob, key.clone(), vault_scope, v_held, v_eff)),
        |a, h, e| {
            called = true;
            spend(&store.snapshot(), a, h, e, &here()).ok()
        },
    );
    assert!(!called);
    assert!(!world_out.is_open());

    // Sole Owner's program (direct_eligible = false) opens Once via OwnProof Ask.
    let (p_held, p_eff) = (tid("prog-held"), tid("prog-eff"));
    let p_ask = open_and_settle_once(
        store,
        write,
        ann,
        ann,
        world_scope,
        world("a"),
        p_held,
        p_eff,
        true,
        Reply::ApproveOnce,
    );
    let prog_in = bench.input(
        Some(ann),
        false,
        &VERB,
        &world_scope,
        &chain,
        &pause_after,
        false,
    );
    let prog_out = prog_in.owner_access_bound(
        |_| None,
        Some((p_ask, p_held, p_eff)),
        Some((p_ask, ann, key.clone(), world_scope, p_held, p_eff)),
        |a, h, e| spend(&store.snapshot(), a, h, e, &here()).ok(),
    );
    assert_eq!(prog_out.ordinary(), OwnerAccess::Closed);
    assert_eq!(prog_out.once(), Some(p_ask));
    assert!(prog_out.is_open());
    apply(write, prog_out.into_spend());
    assert_eq!(
        read_ask(&store.snapshot(), p_ask).unwrap().0.state,
        AskState::Spent
    );

    // Denied opening ask cannot be spent and keeps Once closed.
    let (d_held, d_eff) = (tid("deny-held"), tid("deny-eff"));
    let d_ask = open_and_settle_once(
        store,
        write,
        ann,
        bob,
        world_scope,
        world("a"),
        d_held,
        d_eff,
        false,
        Reply::Deny,
    );
    let deny_out = world_in.owner_access_bound(
        |_| None,
        Some((d_ask, d_held, d_eff)),
        Some((d_ask, bob, key.clone(), world_scope, d_held, d_eff)),
        |a, h, e| spend(&store.snapshot(), a, h, e, &here()).ok(),
    );
    assert_eq!(deny_out.ordinary(), OwnerAccess::Closed);
    assert_eq!(deny_out.once(), None);
    assert!(!deny_out.is_open());
    assert_eq!(deny_out.into_spend(), Batch::new());
}

#[test]
fn opening_run_once() {
    let mut bench = GrantBench::new(&["ann", "bob", "carol"]);
    let (ann, bob, carol) = (
        bench.person("ann"),
        bench.person("bob"),
        bench.person("carol"),
    );
    let key = owner_open_key(VERB.as_str()).expect("owner open key");
    let place = world("a");
    let scope = Reach::At(place);
    let carol_grant = bench.give_named("ann", "carol", &key, Reach::Vault, 20);

    let (store, mut write) = Store::open_in_memory();
    write.keep_index(ASKS_BY_PERSON);
    let (held_act, effect) = (tid("held-1"), tid("effect-1"));
    let ask = open_and_settle_once(
        &store,
        &mut write,
        ann,
        bob,
        scope,
        place,
        held_act,
        effect,
        false,
        Reply::ApproveOnce,
    );

    // Pair with a local Gate opening record carrying grant: None (ApproveOnce).
    let local_binding = LocalBinding {
        requester: bob,
        key: key.clone(),
        reach: scope,
        ask,
        held: HeldId(held_act),
        request: effect,
        attached: true,
    };
    apply(
        &mut write,
        reserve_local(
            &store.snapshot(),
            &local_binding,
            place,
            None,
            Moment(100),
            Some(0),
        )
        .expect("reserve"),
    );
    apply(
        &mut write,
        approve_local(
            &store.snapshot(),
            &local_binding,
            ReceiptId(tid("rcpt")),
            None,
        )
        .expect("approve once"),
    );
    assert_eq!(
        join_local(&store.snapshot(), &local_binding)
            .expect("join")
            .approval,
        Some((ReceiptId(tid("rcpt")), None))
    );

    let chain = ParentChain::default();
    let pause_after = Value::Absent;
    let live_bob = bench.input(Some(bob), true, &VERB, &scope, &chain, &pause_after, false);

    // No-evidence entry and (None, None) bound entry stay Closed.
    assert_eq!(owner_access(&live_bob, |_| None), OwnerAccess::Closed);
    let no_evidence = live_bob.owner_access_bound::<AskId>(
        |_| None,
        None,
        None,
        |_, _, _| panic!("must not call verify_spend without evidence"),
    );
    assert_eq!(no_evidence.ordinary(), OwnerAccess::Closed);
    assert_eq!(no_evidence.once(), None);
    assert!(!no_evidence.is_open());
    assert_eq!(no_evidence.into_spend(), Batch::new());

    // Exact match on closed branch opens Once; repeated checks within the same act agree.
    let resume = Some((ask, held_act, effect));
    let opening = Some((ask, bob, key.clone(), scope, held_act, effect));
    let snap = store.snapshot();
    let first = live_bob.owner_access_bound(
        |_| None,
        resume,
        opening.clone(),
        |a, h, e| {
            assert_eq!((a, h, e), (ask, held_act, effect));
            spend(&snap, a, h, e, &here()).ok()
        },
    );
    let second = live_bob.owner_access_bound(
        |_| None,
        resume,
        opening.clone(),
        |a, h, e| spend(&snap, a, h, e, &here()).ok(),
    );
    assert_eq!(first.ordinary(), OwnerAccess::Closed);
    assert_eq!(first.ordinary().grant(), None);
    assert_eq!(first.once(), Some(ask));
    assert!(first.is_open());
    assert_eq!(second.ordinary(), OwnerAccess::Closed);
    assert_eq!(second.once(), Some(ask));
    assert!(second.is_open());
    let spend_first = first.into_spend();
    let spend_second = second.into_spend();
    assert!(!spend_first.is_empty());
    assert_eq!(spend_first, spend_second);

    check_mismatches_and_isolation(
        &bench, &store, ask, bob, carol, &key, scope, held_act, effect,
    );
    check_ordinary_precedence(
        &bench,
        &store,
        ann,
        bob,
        carol,
        carol_grant,
        ask,
        &key,
        scope,
        held_act,
        effect,
    );

    // Commit Check-in spend once: competing spend is stale, post-spend check closes.
    apply(&mut write, spend_first);
    assert_eq!(
        write.apply(change(spend_second)).unwrap_err().word,
        words::STALE
    );
    assert_eq!(
        read_ask(&store.snapshot(), ask).expect("ask").0.state,
        AskState::Spent
    );
    let after_spend = live_bob.owner_access_bound(
        |_| None,
        resume,
        opening,
        |a, h, e| spend(&store.snapshot(), a, h, e, &here()).ok(),
    );
    assert_eq!(after_spend.ordinary(), OwnerAccess::Closed);
    assert_eq!(after_spend.once(), None);
    assert!(!after_spend.is_open());
    assert_eq!(after_spend.into_spend(), Batch::new());

    // Never creates a Grant in grant.show, never discoverable via owner_grants_naming, and never
    // creates or spends a Grant Pass.
    let bob_holder = Holder::person(bob);
    assert!(bench.grants.all().all(|(g, _)| g.holder != bob_holder));
    assert!(
        owner_grants_naming(
            &bob_holder,
            &key,
            &scope,
            &bench.grants,
            &bench.people,
            &chain,
            Moment(100),
        )
        .is_empty()
    );
    assert!(bench.grants.pass_of_ask(ask.0).is_none());

    check_vault_program_and_denied(&bench, &store, &mut write, ann, bob, &key);
}
