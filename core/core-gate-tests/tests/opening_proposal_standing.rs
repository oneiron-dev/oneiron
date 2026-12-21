//! Integration tests for `opening-proposal-standing`: request-only holder-itself admission
//! and write-time recheck for core `checkin.request_opening` through the real power judge.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{GoBasis, classes};
use core_decls::grant::{Holder, owner_open_key, powers};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value};
use core_gate::tables::{core_declaration as gate_core_declaration, owner_open};
use core_gate_read::folded::Folded;
use core_gate_read::judge::{
    Audience, Judged, Money, Power, ProvedActor, Waits, copy_may_act, judge_again, judge_power,
    judge_power_of_call, powers_at, scope_of,
};
use core_gate_read::opening::{OpeningRequest, OpeningTarget, REQUEST_OPENING};
use core_gate_read::types::{CallId, CoreAnswer, CoreFacts, CoreVerb, ReadState, Times};
use core_gate_read::verbs::{VerbTable, build_verb_table};
use core_grant::fold::{FirstGrants, Give, TakeBack, act_kinds, payload};
use core_grant::{
    Allowed, Basis, GrantId, GrantKind, GrantPart, KEY_ROLE_TABLE, Reach, Under,
    default_role_table, fold_act,
};
use core_machine::{AgentReach, MachineId, MachinePart};
use core_pack::{CORE, Tables, put_together};
use core_pack_api::{
    ActContext, BodyForm, Declaration, EffectDecl, InputRead, PortDecl, PortOperation,
    Reach as PortReach, SettingsInForce, Undo, VerbDecl, Version,
};
use core_people::acts::KeyClass;
use core_people::whom::SIGN_IN_CHANGES_RISKY_SETTINGS;
use core_people::{InvitationId, PeoplePart, PersonId, PersonKind, ProofKind, Proved, Strength};
use core_project::{InForce, ProjectId, ProjectState, Seats, Slice};
use core_rows::replica::CopyState;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Change, Draft, KindDecl, Shape, Stamp, View};
use core_scope::{ParentChain, Roster};
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_store::Store;
use core_vault::{ActBody, ActId, Ancestry, Handed, SignedAct, VaultPart};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const TEST_P: Purpose = Purpose::new("test.opening_proposal_standing");

fn tid(label: &str) -> Id {
    Id::of(TEST_P, &[label.as_bytes()])
}

fn world(label: &str) -> Place {
    Place::whole_world(tid(label))
}

fn project_place(world_label: &str, project_label: &str) -> Place {
    Place {
        project: Axis::One(tid(project_label)),
        ..world(world_label)
    }
}

fn dummy_core_body(
    _cx: &ActContext,
    _view: &dyn View,
    _input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    Ok(CoreAnswer::default())
}

fn encode_req(req: &OpeningRequest) -> Vec<u8> {
    postcard::to_allocvec(req).expect("OpeningRequest encodes")
}

fn input_read(place: Place, args: Vec<u8>) -> InputRead {
    InputRead {
        place,
        audience: Vec::new(),
        money: None,
        args,
        recipients: Vec::new(),
    }
}

fn request_opening_verb() -> VerbDecl {
    VerbDecl::write(
        REQUEST_OPENING,
        Name::new("checkin.opening_request"),
        Name::new("checkin.opening_queued"),
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[Name::new("checkin.effect.opening_request")],
    )
}

fn request_opening_wrong_power_verb() -> VerbDecl {
    let mut verb = request_opening_verb();
    verb.power = powers::GIVE;
    verb
}

fn take_back_verb() -> VerbDecl {
    VerbDecl::write(
        powers::TAKE_BACK,
        Name::new("grant.take_back_in"),
        Name::new("grant.take_back_out"),
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[Name::new("grant.effect.take_back")],
    )
}

fn checkin_answer_verb() -> VerbDecl {
    VerbDecl::write(
        powers::ANSWER,
        Name::new("checkin.answer_in"),
        Name::new("checkin.answer_out"),
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[Name::new("checkin.effect.answer")],
    )
}

fn vault_receipts_verb() -> VerbDecl {
    VerbDecl::read(
        Name::new("vault.receipts"),
        Name::new("vault.receipts_in"),
        Name::new("vault.receipts_out"),
    )
}

fn notes_pack_decl() -> Declaration {
    let mut d = Declaration::new(Name::new("notes"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds.push(KindDecl::new(
        Name::new("notes.item"),
        Name::new("notes.item"),
        Shape::Table,
    ));
    d.effects.push(EffectDecl {
        name: Name::new("notes.write_effect"),
        guarded: false,
    });
    let carry = PortOperation::new(
        Name::new("notes.wire.carry"),
        PortReach::EffectOutside,
        Name::new("notes.in"),
        Name::new("notes.out"),
    );
    d.ports_offered.push(
        PortDecl::new(
            Name::new("notes.wire"),
            Name::new("notes.in"),
            Name::new("notes.out"),
        )
        .with(carry),
    );
    let homonym = VerbDecl::write(
        Name::new("notes.request_opening"),
        Name::new("notes.in"),
        Name::new("notes.out"),
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[Name::new("notes.write_effect")],
    );
    let target = VerbDecl::write(
        Name::new("notes.secret"),
        Name::new("notes.in"),
        Name::new("notes.out"),
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[Name::new("notes.write_effect")],
    );
    d.verbs = vec![homonym, target];
    // Valid pack owner_open key.
    d.keys.push(
        KeyDecl::new(
            owner_open_key("notes.secret").expect("valid owner_open key"),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    );
    // Invalid shape 1: normal (non-risky) owner_open-named key.
    d.keys.push(
        KeyDecl::new(
            owner_open_key("notes.normal_flag").expect("valid name"),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault]),
    );
    // Invalid shape 2: risky Bool key allowed at Project too (not Vault-only).
    d.keys.push(
        KeyDecl::new(
            owner_open_key("notes.project_scoped").expect("valid name"),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
    );
    // Invalid shape 3: risky Bool key with TrueIsStricter / default true.
    d.keys.push(
        KeyDecl::new(
            owner_open_key("notes.default_true").expect("valid name"),
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    );
    // Invalid shape 4: risky Int key with owner_open-like name.
    d.keys.push(
        KeyDecl::new(
            owner_open_key("notes.int_key").expect("valid name"),
            Value::Int(0),
            Value::Int(10),
            CompareRule::LargerIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    );
    d
}

fn local_core_decl(core_verbs: &[VerbDecl], include_vault_receipts_key: bool) -> Declaration {
    let mut d = core_pack::declaration_part();
    d.kinds.extend(core_setting::kinds());
    d.kinds.extend(core_project::kinds());
    d.kinds.extend(core_grant::kinds());
    d.effects.extend([
        EffectDecl {
            name: Name::new("checkin.effect.opening_request"),
            guarded: false,
        },
        EffectDecl {
            name: Name::new("checkin.effect.answer"),
            guarded: false,
        },
        EffectDecl {
            name: Name::new("grant.effect.take_back"),
            guarded: false,
        },
    ]);
    d.keys.push(
        KeyDecl::new(
            KEY_ROLE_TABLE,
            default_role_table(),
            Value::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
    );
    d.keys.extend(core_checkin::setting_keys());
    d.keys.extend(core_grant::access::setting_keys());
    // Real non-owner_open risky vault-only FalseIsStricter Bool key (must NOT qualify as K).
    d.keys.push(
        KeyDecl::new(
            SIGN_IN_CHANGES_RISKY_SETTINGS,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    );
    if include_vault_receipts_key {
        d.keys.push(owner_open::key_decl("vault.receipts"));
    }
    d.verbs = core_verbs.to_vec();
    d
}

struct Actors {
    ks: Keystore,
    entries: BTreeMap<&'static str, (PersonId, KeyHandle, PublicKey)>,
    people: PeoplePart,
    grants: GrantPart,
    history: BTreeSet<ActId>,
    seq: u64,
    owner: &'static str,
}

impl Actors {
    fn new(humans: &[&'static str], agents: &[&'static str]) -> Self {
        let mut s = Self {
            ks: Keystore::in_memory(),
            entries: BTreeMap::new(),
            people: PeoplePart::default(),
            grants: GrantPart::default(),
            history: BTreeSet::new(),
            seq: 0,
            owner: humans[0],
        };
        for (name, kind) in humans
            .iter()
            .map(|h| (*h, PersonKind::Human))
            .chain(agents.iter().map(|a| (*a, PersonKind::Agent)))
        {
            let person = PersonId::of(&[name.as_bytes()]);
            let handle = s.ks.generate();
            let pubkey = s.ks.public(&handle).expect("generated key");
            s.people.admit(person, kind);
            s.people.bind_key(person, pubkey);
            s.entries.insert(name, (person, handle, pubkey));
        }
        let first = s.person(humans[0]);
        s.fold(
            humans[0],
            act_kinds::FIRST_GRANTS,
            payload(&FirstGrants {
                first_person: first,
                defaults: vec![],
                build_table: [9; 32],
            }),
        )
        .expect("first grants fold");
        s
    }

    fn person(&self, name: &str) -> PersonId {
        self.entries[name].0
    }

    fn handle(&self, name: &str) -> KeyHandle {
        self.entries[name].1
    }

    fn key(&self, name: &str) -> PublicKey {
        self.entries[name].2
    }

    fn holder(&self, name: &str) -> Holder {
        Holder::person(self.person(name))
    }

    fn rooted_vault(&self) -> VaultPart {
        let chain =
            core_vault::start::start_a(&self.ks, &self.handle(self.owner), [7; 32], Moment(10))
                .expect("start_a signs first act");
        let mut vault = VaultPart::made();
        let ancestry = Ancestry::default();
        core_vault::fold_act(
            &mut vault,
            chain.first(),
            &Handed {
                ancestry: &ancestry,
                kit_anchor: None,
            },
        )
        .expect("first act folds");
        vault
    }

    fn proved_key(&self, name: &str, owner_grade: bool) -> Proved {
        Proved {
            person: self.person(name),
            kind: ProofKind::Key {
                key: self.key(name),
                class: KeyClass::Device,
            },
            strength: Strength::Key,
            owner_grade,
        }
    }

    fn proved_sign_in(&self, name: &str) -> Proved {
        Proved {
            person: self.person(name),
            kind: ProofKind::SignIn,
            strength: Strength::HostWord,
            owner_grade: false,
        }
    }

    fn fold(&mut self, by: &str, kind: Name, payload: Vec<u8>) -> Result<ActId, Refusal> {
        self.seq += 1;
        let handle = self.entries[by].1;
        let body = ActBody {
            vault: None,
            kind,
            payload,
            signer: self.key(by),
            seq: self.seq,
            parents: vec![],
            at: Moment(50),
            actor: None,
        };
        let act = SignedAct::sign(body, &self.ks, &handle).expect("signs");
        let known = self.history.clone();
        fold_act(
            &mut self.grants,
            &act,
            &self.people,
            &default_role_table(),
            &ParentChain::default(),
            &known,
        )?;
        self.history.insert(act.id());
        Ok(act.id())
    }

    fn give(&mut self, to: Holder, powers: &[Name], reach: Reach) -> GrantId {
        let g = Give {
            holder: to,
            role: None,
            powers: powers.iter().cloned().collect(),
            reach,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let act = self
            .fold(self.owner, act_kinds::GIVE, payload(&g))
            .expect("owner gives");
        GrantId::of(&[&act.0.to_stored()])
    }
}

struct Env {
    store: Store,
    write: core_store::WriteHandle,
    tables: Arc<Tables>,
    verbs: Arc<VerbTable>,
    machine: Id,
}

impl Env {
    fn build(core_verbs: &[VerbDecl], include_vault_receipts_key: bool) -> Self {
        let core_decl = local_core_decl(core_verbs, include_vault_receipts_key);
        let notes = notes_pack_decl();
        let tables = put_together(&core_decl, &[notes.clone()]).expect("tables put together");
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");
        let stamp = Stamp {
            who: tid("ann"),
            when: Moment(10),
            basis: tid("init"),
            machine: tid("machine"),
        };
        let apply = |w: &mut core_store::WriteHandle, batch: Batch| {
            w.apply(Change::from_batch(batch, &stamp))
                .expect("batch applies");
        };
        apply(&mut write, core_setting::first_commit(&tables.keys));
        let (_, install_batch) =
            core_pack::install(&store.snapshot(), &notes, world("a")).expect("notes installs");
        apply(&mut write, install_batch);
        apply(
            &mut write,
            core_pack::lift_hold(&store.snapshot(), &notes.name, world("a")).expect("hold lifted"),
        );

        let core_verb_entries: Vec<CoreVerb> = core_verbs
            .iter()
            .cloned()
            .map(|decl| CoreVerb {
                decl,
                run: dummy_core_body,
            })
            .collect();
        let verbs = build_verb_table(&tables, &core_verb_entries, &[], &store.snapshot())
            .expect("verb table builds");
        Self {
            store,
            write,
            tables: Arc::new(tables),
            verbs: Arc::new(verbs),
            machine: tid("machine"),
        }
    }

    fn apply(&mut self, batch: Batch) {
        let stamp = Stamp {
            who: tid("ann"),
            when: Moment(20),
            basis: tid("step"),
            machine: self.machine,
        };
        self.write
            .apply(Change::from_batch(batch, &stamp))
            .expect("batch applies");
    }

    fn add_project(&mut self, world_label: &str, project_label: &str) -> Place {
        let proj = ProjectId(tid(project_label));
        let place = project_place(world_label, project_label);
        let in_force = InForce {
            project: proj,
            state: ProjectState::Started,
            head: None,
            seats: Seats::default(),
            goal: None,
            home_room: tid("home_room"),
            place,
            slice: Slice::whole(),
            fork: None,
            folded: core_project::revision::folded_digest(&BTreeSet::new()),
            quarantined: Vec::new(),
            held_aside: Vec::new(),
        };
        self.apply(Batch::new().put(Draft::of(
            core_project::read::in_force_key(proj),
            core_project::KIND_IN_FORCE,
            place,
            &in_force,
        )));
        place
    }

    fn delete_project(&mut self, project_label: &str) {
        let proj = ProjectId(tid(project_label));
        self.apply(Batch::new().delete(core_project::read::in_force_key(proj)));
    }

    fn downgrade_key_mark_to_normal(&mut self, key: &Name) {
        let caller = core_setting::Caller {
            is_owner: true,
            owner_grants: &[],
        };
        let batch = core_setting::move_mark(
            &self.store.snapshot(),
            &self.tables.keys,
            key,
            SetBy::Normal,
            &caller,
        )
        .expect("mark moves to normal");
        self.apply(batch);
    }

    fn read_state(
        &self,
        actors: &Actors,
        machines: MachinePart,
        vault: VaultPart,
        joined: bool,
        now: Moment,
    ) -> ReadState {
        let snapshot = self.store.snapshot();
        let mut folded = Folded::empty();
        folded.people = actors.people.clone();
        folded.grant = actors.grants.clone();
        folded.machine = machines;
        folded.vault = vault;
        folded.store_seq = snapshot.seq();
        ReadState {
            snapshot,
            folded,
            tables: self.tables.clone(),
            verbs: self.verbs.clone(),
            copy: CopyState {
                storage: tid("copy"),
                joined,
            },
            machine: self.machine,
            times: Times {
                recording: now,
                authority: now,
            },
        }
    }
}

fn make_judged(
    read: &ReadState,
    verb: VerbDecl,
    owner: Name,
    actor: ProvedActor,
    for_whom: Holder,
    input: InputRead,
    power: Power,
) -> Judged {
    Judged {
        call: CallId::of(&[verb.name.as_str().as_bytes(), b"call"]),
        verb,
        owner,
        actor,
        for_whom,
        input,
        power,
        settings: SettingsInForce::new(),
        readers: Vec::new(),
        audience: Audience {
            destination: Roster {
                of: tid("dest"),
                members: Vec::new(),
            },
            contacts: Vec::new(),
            readers: Vec::new(),
            route: None,
        },
        wait: Waits::Go(GoBasis::Read),
        money: Money::None,
        times: read.times,
        seq: read.snapshot.seq(),
    }
}

fn assert_itself_power(power: &Power, expected_holder: Holder, expected_place: Place) {
    assert_eq!(power.power, REQUEST_OPENING);
    assert_eq!(power.holders, vec![expected_holder]);
    assert_eq!(power.asked, vec![expected_holder]);
    assert!(power.on_the_way.is_none());
    assert_eq!(power.place, expected_place);
    assert_eq!(power.reach, Reach::At(expected_place));
    assert_eq!(
        power.allowed,
        Allowed {
            under: vec![Under {
                holder: expected_holder,
                basis: Basis::Itself,
            }],
            line_maxima: BTreeMap::new(),
        }
    );
}

fn check_default_build_registers_no_callable_verb() {
    let core_verbs: Vec<VerbDecl> = core_gate::core_body::all()
        .into_iter()
        .map(|v| v.decl)
        .collect();
    let real_core = gate_core_declaration(&core_verbs);
    assert!(
        real_core
            .verbs
            .iter()
            .any(|v| v.name == REQUEST_OPENING && v.power == REQUEST_OPENING),
        "default core declaration must register checkin.request_opening with its own power"
    );

    let env = Env::build(
        &[
            take_back_verb(),
            checkin_answer_verb(),
            vault_receipts_verb(),
        ],
        true,
    );
    let actors = Actors::new(&["ann", "bob"], &[]);
    let read = env.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(100),
    );
    assert!(read.verbs.get(&REQUEST_OPENING).is_none());
    let bob = ProvedActor::Person(actors.proved_key("bob", false));
    let req = OpeningRequest {
        key: owner_open_key("vault.receipts").expect("key"),
        requester_reason: "need receipts".into(),
        target: None,
    };
    let res = judge_power_of_call(
        &read,
        &request_opening_verb(),
        &bob,
        None,
        &input_read(world("a"), encode_req(&req)),
    );
    assert!(
        res.is_err(),
        "unregistered checkin.request_opening must receive no standing"
    );
}

fn check_positive_direct_human_and_agent_and_not_a_grant() {
    let mut env = Env::build(
        &[
            request_opening_verb(),
            take_back_verb(),
            checkin_answer_verb(),
            vault_receipts_verb(),
        ],
        true,
    );
    let proj_place = env.add_project("a", "proj1");
    let actors = Actors::new(&["ann", "bob"], &["scribe"]);

    // Rooted vault with unnamed machine for agent: agent still has AgentReach::Proposes.
    let vault = actors.rooted_vault();
    let read = env.read_state(&actors, MachinePart::default(), vault, true, Moment(100));

    let verb = request_opening_verb();
    let core_key = owner_open_key("vault.receipts").expect("core key");
    let pack_key = owner_open_key("notes.secret").expect("pack key");

    // 1. Direct non-Owner human (key-proved and sign-in-proved), NO Grants at all.
    let bob_key = ProvedActor::Person(actors.proved_key("bob", false));
    let bob_sign_in = ProvedActor::Person(actors.proved_sign_in("bob"));
    let bob_holder = actors.holder("bob");

    let key_only_req = OpeningRequest {
        key: core_key,
        requester_reason: "inspect receipts".into(),
        target: None,
    };
    let with_target_req = OpeningRequest {
        key: pack_key,
        requester_reason: "run secret note op".into(),
        target: Some(OpeningTarget {
            verb: Name::new("notes.secret"),
            frame: b"opaque-target-frame".to_vec(),
        }),
    };

    for (label, actor, for_whom, place, req) in [
        (
            "bob key-only at world",
            &bob_key,
            None,
            world("a"),
            &key_only_req,
        ),
        (
            "bob explicit self for_whom at project",
            &bob_key,
            Some(bob_holder),
            proj_place,
            &with_target_req,
        ),
        (
            "bob sign-in at world",
            &bob_sign_in,
            None,
            world("a"),
            &key_only_req,
        ),
    ] {
        let input = input_read(place, encode_req(req));
        let power = judge_power_of_call(&read, &verb, actor, for_whom, &input)
            .unwrap_or_else(|e| panic!("{label} should be admitted: {e}"));
        assert_itself_power(&power, bob_holder, place);
        assert_eq!(power.agent, AgentReach::Acts);

        let judged = make_judged(
            &read,
            verb.clone(),
            CORE,
            actor.clone(),
            bob_holder,
            input,
            power.clone(),
        );
        let again = judge_again(&read, &judged)
            .unwrap_or_else(|e| panic!("{label} judge_again should pass: {e}"));
        assert_eq!(again, power.allowed);
    }

    // 2. Direct non-Owner agent with NO Grants at all, unnamed on rooted vault (Proposes).
    let scribe = ProvedActor::Person(actors.proved_key("scribe", false));
    let scribe_holder = actors.holder("scribe");
    let scribe_input = input_read(world("a"), encode_req(&with_target_req));
    let scribe_power = judge_power_of_call(&read, &verb, &scribe, None, &scribe_input)
        .expect("direct live agent is eligible to file opening proposal");
    assert_itself_power(&scribe_power, scribe_holder, world("a"));
    assert_eq!(scribe_power.agent, AgentReach::Proposes);
    let scribe_judged = make_judged(
        &read,
        verb.clone(),
        CORE,
        scribe.clone(),
        scribe_holder,
        scribe_input,
        scribe_power.clone(),
    );
    assert_eq!(
        judge_again(&read, &scribe_judged).expect("agent write-time recheck holds"),
        scribe_power.allowed
    );

    // 3. NOT a Grant of checkin.request_opening: powers_at (judge.rs:668) and judge_power report Grants only.
    assert!(!powers_at(&read, &bob_key, &world("a")).gives(&verb));
    assert!(!powers_at(&read, &scribe, &world("a")).gives(&verb));
    assert_eq!(
        judge_power(&read, &verb, &bob_key, None, &world("a"))
            .unwrap_err()
            .word,
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        judge_power(&read, &verb, &scribe, None, &world("a"))
            .unwrap_err()
            .word,
        core_grant::words::MISSING_POWER
    );

    // Owner still shows true in powers_at via Owner Grant, and scope_of grants Bob nothing new.
    let ann = ProvedActor::Person(actors.proved_key("ann", true));
    assert!(powers_at(&read, &ann, &world("a")).gives(&verb));
    let bob_scope = scope_of(&read, &bob_holder, &default_role_table());
    let val = bob_scope.value_over(&[tid("a")].into_iter().collect());
    assert!(
        val.sights.is_empty(),
        "proposal standing gives no read scope"
    );
}

fn check_negative_entries_identities_and_keys() {
    let env = Env::build(
        &[
            request_opening_verb(),
            take_back_verb(),
            checkin_answer_verb(),
            vault_receipts_verb(),
        ],
        true,
    );
    let mut actors = Actors::new(&["ann", "bob", "carol"], &["scribe"]);
    let bob_grant = actors.give(
        actors.holder("bob"),
        &[Name::new("notes.secret")],
        Reach::At(world("a")),
    );
    let read = env.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(100),
    );

    let verb = request_opening_verb();
    let bob = ProvedActor::Person(actors.proved_key("bob", false));
    let valid_req = OpeningRequest {
        key: owner_open_key("vault.receipts").expect("key"),
        requester_reason: "please open".into(),
        target: Some(OpeningTarget {
            verb: Name::new("vault.receipts"),
            frame: b"frame".to_vec(),
        }),
    };
    let valid_input = input_read(world("a"), encode_req(&valid_req));

    // Pack homonym verb (`notes.request_opening`) must be refused.
    let pack_homonym = read
        .verbs
        .get(&Name::new("notes.request_opening"))
        .expect("pack homonym installed")
        .entry
        .decl
        .clone();
    assert!(
        judge_power_of_call(&read, &pack_homonym, &bob, None, &valid_input).is_err(),
        "pack homonym must not get holder-itself standing"
    );

    // Core verb with different power (or mutated VerbDecl) must be refused.
    assert!(
        judge_power_of_call(
            &read,
            &request_opening_wrong_power_verb(),
            &bob,
            None,
            &valid_input,
        )
        .is_err(),
        "wrong power on checkin.request_opening must be refused"
    );
    let mut mutated_verb = verb.clone();
    mutated_verb.answer_not_kept = true;
    assert!(
        judge_power_of_call(&read, &mutated_verb, &bob, None, &valid_input).is_err(),
        "mismatched VerbDecl must be refused"
    );

    // Core `checkin.request_opening` registered with wrong power in the table must also be refused.
    let wrong_power_env = Env::build(&[request_opening_wrong_power_verb()], true);
    let wrong_power_read = wrong_power_env.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(100),
    );
    assert!(
        judge_power_of_call(
            &wrong_power_read,
            &request_opening_wrong_power_verb(),
            &bob,
            None,
            &valid_input,
        )
        .is_err(),
        "core checkin.request_opening registered with another power must be refused"
    );

    // `checkin.answer` and target operations must get NO exception.
    assert!(
        judge_power_of_call(&read, &checkin_answer_verb(), &bob, None, &valid_input).is_err(),
        "checkin.answer must not get holder-itself standing"
    );
    assert!(
        judge_power_of_call(&read, &vault_receipts_verb(), &bob, None, &valid_input).is_err(),
        "target operation vault.receipts must not get holder-itself standing"
    );

    // Disallowed actor shapes: Invitee, Carried (1-element and multi-element), Machine, Pack.
    let invitee = ProvedActor::Invitee {
        proved: actors.proved_key("bob", false),
        invitation: InvitationId(tid("inv")),
        kind: PersonKind::Human,
    };
    let carried_single = ProvedActor::Carried {
        outer: CallId::of(&[b"outer"]),
        first: actors.holder("bob"),
        chain: vec![actors.holder("bob")],
        owner_grade: false,
        sign_in_alone: false,
    };
    let carried_multi = ProvedActor::Carried {
        outer: CallId::of(&[b"outer2"]),
        first: actors.holder("bob"),
        chain: vec![
            actors.holder("bob"),
            core_decls::grant::pack_holder(&Name::new("notes")),
        ],
        owner_grade: true,
        sign_in_alone: false,
    };
    let machine = ProvedActor::Machine(MachineId(tid("m1")));
    let pack_actor = ProvedActor::Pack(Name::new("notes"));
    // Borrowed identity: Person(bob) carrying Ann's key.
    let borrowed_key = ProvedActor::Person(Proved {
        person: actors.person("bob"),
        kind: ProofKind::Key {
            key: actors.key("ann"),
            class: KeyClass::Device,
        },
        strength: Strength::Key,
        owner_grade: false,
    });
    for (label, actor) in [
        ("invitee", invitee),
        ("carried single", carried_single),
        ("carried multi", carried_multi),
        ("machine", machine),
        ("pack", pack_actor),
        ("borrowed key", borrowed_key),
    ] {
        assert!(
            judge_power_of_call(&read, &verb, &actor, None, &valid_input).is_err(),
            "{label} must be refused"
        );
    }

    // `for_whom` naming another person must be refused (never overrides beneficiary).
    for (actor_name, for_whom_name) in [("bob", "ann"), ("bob", "carol"), ("ann", "bob")] {
        let actor = ProvedActor::Person(actors.proved_key(actor_name, actor_name == "ann"));
        let res = judge_power_of_call(
            &read,
            &verb,
            &actor,
            Some(actors.holder(for_whom_name)),
            &valid_input,
        );
        assert!(
            res.is_err(),
            "{actor_name} calling for_whom={for_whom_name} must be refused"
        );
    }

    // Malformed / non-canonical / TakeBack proposal args must be refused.
    let mut with_trailing = encode_req(&valid_req);
    with_trailing.push(0x00);
    let take_back_bytes = postcard::to_allocvec(&TakeBack { grant: bob_grant }).expect("enc");
    for (label, bad_args) in [
        ("empty", Vec::new()),
        ("garbage", b"not-an-opening-request".to_vec()),
        ("trailing byte", with_trailing),
        ("take_back payload", take_back_bytes),
    ] {
        let res = judge_power_of_call(&read, &verb, &bob, None, &input_read(world("a"), bad_args));
        assert!(res.is_err(), "malformed args ({label}) must be refused");
    }

    // Invalid / unregistered / non-owner-access keys K must be refused.
    for (label, bad_key) in [
        (
            "unregistered owner_open key",
            owner_open_key("vault.nonexistent").expect("name"),
        ),
        (
            "non-owner_open risky vault false bool (sign_in_changes_risky_settings)",
            SIGN_IN_CHANGES_RISKY_SETTINGS,
        ),
        (
            "non-risky normal owner_open key",
            owner_open_key("notes.normal_flag").expect("name"),
        ),
        (
            "non-vault-only risky owner_open key",
            owner_open_key("notes.project_scoped").expect("name"),
        ),
        (
            "default-true TrueIsStricter owner_open key",
            owner_open_key("notes.default_true").expect("name"),
        ),
        (
            "non-bool risky owner_open key",
            owner_open_key("notes.int_key").expect("name"),
        ),
        (
            "non-bool core risky key (opening_reask_ms)",
            core_checkin::keys::OPENING_REASK_MS,
        ),
    ] {
        let req = OpeningRequest {
            key: bad_key,
            requester_reason: "attempt".into(),
            target: None,
        };
        let res = judge_power_of_call(
            &read,
            &verb,
            &bob,
            None,
            &input_read(world("a"), encode_req(&req)),
        );
        assert!(res.is_err(), "invalid key ({label}) must be refused");
    }

    // Invalid place (unknown project) must be refused.
    let bad_place = project_place("a", "no_such_project");
    assert!(
        judge_power_of_call(
            &read,
            &verb,
            &bob,
            None,
            &input_read(bad_place, encode_req(&valid_req)),
        )
        .is_err(),
        "unknown project place must be refused"
    );
}

fn check_write_time_rescission_and_tampered_judged() {
    let mut env = Env::build(
        &[
            request_opening_verb(),
            take_back_verb(),
            checkin_answer_verb(),
            vault_receipts_verb(),
        ],
        true,
    );
    let proj_place = env.add_project("a", "proj_live");
    let actors = Actors::new(&["ann", "bob", "carol"], &["scribe"]);

    let verb = request_opening_verb();
    let core_key = owner_open_key("vault.receipts").expect("key");
    let req = OpeningRequest {
        key: core_key.clone(),
        requester_reason: "temporary access".into(),
        target: None,
    };
    let input = input_read(proj_place, encode_req(&req));

    let read1 = env.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(100),
    );
    let bob = ProvedActor::Person(actors.proved_key("bob", false));
    let bob_holder = actors.holder("bob");
    let power = judge_power_of_call(&read1, &verb, &bob, None, &input)
        .expect("bob admitted at live project");
    let judged = make_judged(
        &read1,
        verb.clone(),
        CORE,
        bob.clone(),
        bob_holder,
        input.clone(),
        power.clone(),
    );
    assert_eq!(
        judge_again(&read1, &judged).expect("fresh recheck passes"),
        power.allowed
    );

    // 1. Actor removed before commit -> rescinded with POWER_ENDED.
    let mut actors_removed = Actors::new(&["ann", "bob", "carol"], &["scribe"]);
    actors_removed.people = actors.people.clone();
    actors_removed.grants = actors.grants.clone();
    actors_removed.people.put_out(&actors.person("bob"));
    let read_removed = env.read_state(
        &actors_removed,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(110),
    );
    assert_eq!(
        judge_again(&read_removed, &judged).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    // 2. Actor's signing key unbound before commit -> rescinded with POWER_ENDED.
    let mut actors_unbound = Actors::new(&["ann", "bob", "carol"], &["scribe"]);
    actors_unbound.people = actors.people.clone();
    actors_unbound.grants = actors.grants.clone();
    actors_unbound.people.unbind_key(&actors.key("bob"));
    let read_unbound = env.read_state(
        &actors_unbound,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(110),
    );
    assert_eq!(
        judge_again(&read_unbound, &judged).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );
    // And direct call with unbound key is also refused at call time.
    assert!(judge_power_of_call(&read_unbound, &verb, &bob, None, &input).is_err());

    // 3. Agent with `Acts` at call (unrooted one-machine) loses naming before commit (rooted,
    // unnamed machine -> `Proposes`) -> rescinded with POWER_ENDED.
    let scribe = ProvedActor::Person(actors.proved_key("scribe", false));
    let scribe_holder = actors.holder("scribe");
    let scribe_power = judge_power_of_call(&read1, &verb, &scribe, None, &input)
        .expect("agent admitted as Acts on unrooted vault");
    assert_eq!(scribe_power.agent, AgentReach::Acts);
    let scribe_judged = make_judged(
        &read1,
        verb.clone(),
        CORE,
        scribe,
        scribe_holder,
        input,
        scribe_power,
    );
    let read_unnamed = env.read_state(
        &actors,
        MachinePart::default(),
        actors.rooted_vault(),
        true,
        Moment(110),
    );
    assert_eq!(
        judge_again(&read_unnamed, &scribe_judged).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    // 4. Copy check preserved on unjoined copy when a verb leaves the vault.
    let sending_verb = verb
        .clone()
        .calling(Name::new("notes.wire"), Name::new("notes.wire.carry"));
    let read_unjoined = env.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        false,
        Moment(110),
    );
    assert_eq!(
        copy_may_act(&read_unjoined, &sending_verb)
            .unwrap_err()
            .word,
        core_gate_read::words::COPY_NOT_JOINED
    );
    let mut judged_sending = judged.clone();
    judged_sending.verb = sending_verb;
    assert_eq!(
        judge_again(&read_unjoined, &judged_sending)
            .unwrap_err()
            .word,
        core_gate_read::words::COPY_NOT_JOINED
    );

    // 5. Tampered Judged fields must all be refused at judge_again.
    let mut tampered_owner = judged.clone();
    tampered_owner.owner = Name::new("notes");
    assert_eq!(
        judge_again(&read1, &tampered_owner).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    let mut tampered_for_whom = judged.clone();
    tampered_for_whom.for_whom = actors.holder("carol");
    assert_eq!(
        judge_again(&read1, &tampered_for_whom).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    let mut tampered_allowed_holder = judged.clone();
    tampered_allowed_holder.power.allowed.under[0].holder = actors.holder("carol");
    assert_eq!(
        judge_again(&read1, &tampered_allowed_holder)
            .unwrap_err()
            .word,
        core_gate_read::words::POWER_ENDED
    );

    let mut tampered_holders = judged.clone();
    tampered_holders.power.holders.push(actors.holder("ann"));
    assert_eq!(
        judge_again(&read1, &tampered_holders).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    let mut tampered_power_name = judged.clone();
    tampered_power_name.power.power = powers::GIVE;
    assert_eq!(
        judge_again(&read1, &tampered_power_name).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    let mut tampered_reach = judged.clone();
    tampered_reach.power.reach = Reach::Vault;
    assert_eq!(
        judge_again(&read1, &tampered_reach).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    let mut tampered_place_mismatch = judged.clone();
    tampered_place_mismatch.input.place = world("a");
    assert_eq!(
        judge_again(&read1, &tampered_place_mismatch)
            .unwrap_err()
            .word,
        core_gate_read::words::POWER_ENDED
    );

    let mut tampered_carried = judged.clone();
    tampered_carried.actor = ProvedActor::Carried {
        outer: CallId::of(&[b"c"]),
        first: bob_holder,
        chain: vec![bob_holder],
        owner_grade: false,
        sign_in_alone: false,
    };
    assert_eq!(
        judge_again(&read1, &tampered_carried).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    let mut tampered_args = judged.clone();
    tampered_args.input.args = b"corrupt".to_vec();
    assert_eq!(
        judge_again(&read1, &tampered_args).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    // Forging Basis::Itself on other verbs (checkin.answer, vault.receipts) must NOT pass.
    for other_verb in [checkin_answer_verb(), vault_receipts_verb()] {
        let mut forged = judged.clone();
        forged.verb = other_verb.clone();
        forged.power.power = other_verb.power;
        assert_eq!(
            judge_again(&read1, &forged).unwrap_err().word,
            core_gate_read::words::POWER_ENDED,
            "generic stands_on_its_holder must not admit {}",
            forged.verb.name
        );
    }

    // 6. Key K downgraded from Risky to Normal before commit -> rescinded.
    let mut env_mark = Env::build(&[request_opening_verb()], true);
    let world_input = input_read(world("a"), encode_req(&req));
    let read_mark1 = env_mark.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(100),
    );
    let mark_power = judge_power_of_call(&read_mark1, &verb, &bob, None, &world_input)
        .expect("admitted while key is risky");
    let mark_judged = make_judged(
        &read_mark1,
        verb.clone(),
        CORE,
        bob.clone(),
        bob_holder,
        world_input.clone(),
        mark_power,
    );
    env_mark.downgrade_key_mark_to_normal(&core_key);
    let read_mark2 = env_mark.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(120),
    );
    assert_eq!(
        judge_again(&read_mark2, &mark_judged).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );
    assert!(judge_power_of_call(&read_mark2, &verb, &bob, None, &world_input).is_err());

    // 7. Key K missing from joined table at write time -> rescinded.
    let env_no_key = Env::build(&[request_opening_verb()], false);
    let read_no_key = env_no_key.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(130),
    );
    let mut world_judged = mark_judged.clone();
    world_judged.seq = read_no_key.snapshot.seq();
    assert_eq!(
        judge_again(&read_no_key, &world_judged).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    // 8. Place invalidated (project deleted) before commit -> rescinded.
    env.delete_project("proj_live");
    let read_deleted_proj = env.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(140),
    );
    assert!(
        judge_again(&read_deleted_proj, &judged).is_err(),
        "deleted project place must rescind admission before commit"
    );

    // 9. Stale/older read state still rejected with READ_STATE_OLDER.
    let mut future_judged = mark_judged;
    future_judged.seq = read_mark2.snapshot.seq() + 10;
    assert_eq!(
        judge_again(&read_mark2, &future_judged).unwrap_err().word,
        core_gate_read::judge::words::READ_STATE_OLDER
    );
}

fn check_renounce_and_pause_preserved() {
    let mut env = Env::build(
        &[
            request_opening_verb(),
            take_back_verb(),
            checkin_answer_verb(),
            vault_receipts_verb(),
        ],
        true,
    );
    let mut actors = Actors::new(&["ann", "bob", "carol"], &["scribe"]);
    let bob_holder = actors.holder("bob");
    let carol_holder = actors.holder("carol");
    let scribe_holder = actors.holder("scribe");

    let bob_grant = actors.give(
        bob_holder,
        &[Name::new("notes.secret")],
        Reach::At(world("a")),
    );
    let carol_grant = actors.give(
        carol_holder,
        &[Name::new("notes.secret")],
        Reach::At(world("a")),
    );
    let scribe_grant = actors.give(
        scribe_holder,
        &[Name::new("notes.secret")],
        Reach::At(world("a")),
    );
    // Record old last_use for scribe's Grant so it is paused once recording passes threshold.
    env.apply(Batch::new().put(core_grant::access::last_use_row(
        scribe_grant,
        Moment(10),
        &world("a"),
    )));

    let read = env.read_state(
        &actors,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        Moment(10 + core_decls::grant::AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS as u64 + 1),
    );
    let bob = ProvedActor::Person(actors.proved_key("bob", false));
    let scribe = ProvedActor::Person(actors.proved_key("scribe", false));

    // Existing renounce/give-up branch still works for own Grant, and still refuses another's Grant.
    let tb_verb = take_back_verb();
    let own_tb_input = input_read(
        world("a"),
        postcard::to_allocvec(&TakeBack { grant: bob_grant }).expect("enc"),
    );
    let tb_power = judge_power_of_call(&read, &tb_verb, &bob, None, &own_tb_input)
        .expect("bob may renounce own grant");
    assert_eq!(
        tb_power.allowed.under,
        vec![Under {
            holder: bob_holder,
            basis: Basis::Itself,
        }]
    );
    let tb_judged = make_judged(
        &read,
        tb_verb.clone(),
        CORE,
        bob.clone(),
        bob_holder,
        own_tb_input,
        tb_power,
    );
    assert!(judge_again(&read, &tb_judged).is_ok());

    let other_tb_input = input_read(
        world("a"),
        postcard::to_allocvec(&TakeBack { grant: carol_grant }).expect("enc"),
    );
    assert!(
        judge_power_of_call(&read, &tb_verb, &bob, None, &other_tb_input).is_err(),
        "bob cannot renounce carol's grant"
    );

    // Tampering a renounce Judged to target Carol's Grant or removing Bob still fails at write.
    let mut tb_for_carol = tb_judged.clone();
    tb_for_carol.input.args = postcard::to_allocvec(&TakeBack { grant: carol_grant }).expect("enc");
    assert_eq!(
        judge_again(&read, &tb_for_carol).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );
    let mut actors_out = Actors::new(&["ann", "bob", "carol"], &["scribe"]);
    actors_out.people = actors.people.clone();
    actors_out.grants = actors.grants.clone();
    actors_out.people.put_out(&actors.person("bob"));
    let read_bob_out = env.read_state(
        &actors_out,
        MachinePart::default(),
        VaultPart::empty(),
        true,
        read.times.recording,
    );
    assert_eq!(
        judge_again(&read_bob_out, &tb_judged).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    // Normal pause check still refuses scribe's paused Grant on `notes.secret`.
    let notes_secret = read
        .verbs
        .get(&Name::new("notes.secret"))
        .expect("notes.secret installed")
        .entry
        .decl
        .clone();
    assert_eq!(
        judge_power_of_call(
            &read,
            &notes_secret,
            &scribe,
            None,
            &input_read(world("a"), vec![]),
        )
        .unwrap_err()
        .word,
        core_grant::words::PAUSED
    );
    assert!(!powers_at(&read, &scribe, &world("a")).gives(&notes_secret));

    // Meanwhile scribe's opening proposal stands on Basis::Itself (not on the paused Grant).
    let open_req = OpeningRequest {
        key: owner_open_key("vault.receipts").expect("key"),
        requester_reason: "need opening".into(),
        target: None,
    };
    assert!(
        judge_power_of_call(
            &read,
            &request_opening_verb(),
            &scribe,
            None,
            &input_read(world("a"), encode_req(&open_req)),
        )
        .is_ok()
    );
}

#[test]
fn opening_proposal_standing() {
    check_default_build_registers_no_callable_verb();
    check_positive_direct_human_and_agent_and_not_a_grant();
    check_negative_entries_identities_and_keys();
    check_write_time_rescission_and_tampered_judged();
    check_renounce_and_pause_preserved();
}
