use core_schedule::JobDeclRules;
use core_setting::KeyDeclRules;
use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_decls::grant::roles;
use core_grant::{Allowed, Reach, Verdict};
use core_people::{PersonId, PersonKind, Strength};
use core_base::register::Refusal;
use core_run::{SpawnParent, WorkId};
use core_schedule::ThisCopy;
use core_scope::stricter::stricter;
use core_rows::scope::{Axis, Moment, Place};
use core_scope::ParentChain;
use core_rows::store::{Batch, Change, Stamp, View};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};

const T: Purpose = Purpose::new("test.checkin");

fn id(s: &str) -> Id {
    Id::of(T, &[s.as_bytes()])
}
fn person(s: &str) -> PersonId {
    PersonId::of(&[s.as_bytes()])
}
fn project_place(p: &str) -> Place {
    Place { world: id("world"), facet: Axis::Whole, relationship: Axis::Whole, project: Axis::One(id(p)) }
}
fn chain_of(p: &str, parent: Option<&str>) -> ParentChain {
    let mut chain = ParentChain::alone(project_place(p));
    if let Some(parent) = parent {
        chain.ancestors.push((1, project_place(parent)));
    }
    chain
}
fn here_on(machine: &str, now: u64) -> Here {
    Here { machine: id(machine), copy: id("copy-a"), now: Moment(now) }
}
fn here(now: u64) -> Here {
    here_on("machine-a", now)
}
fn yes() -> Verdict {
    Verdict::Yes(Allowed { under: Vec::new(), line_maxima: BTreeMap::new() })
}
fn act(class: Name, reaches: &[Name], undo: Undo) -> Act {
    Act {
        held_act: id("held-1"),
        effect: id("effect-1"),
        class,
        reaches: reaches.iter().cloned().collect(),
        undo,
        reach: Reach::At(project_place("p1")),
        place: project_place("p1"),
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    }
}
fn actor(name: &str, kind: PersonKind, role: Name) -> Actor {
    let is_owner = role == roles::OWNER;
    Actor { person: person(name), kind, role: Some(role), is_owner }
}
fn asker(name: &str) -> Asker {
    Asker {
        person: person(name),
        kind: PersonKind::Agent,
        lineage: BTreeSet::new(),
        run: Some(id("run-1")),
        fork: None,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    }
}
fn hk() -> BTreeSet<ProofKind> {
    [ProofKind::ConfirmByHand, ProofKind::HolderKey].into_iter().collect()
}
fn ladder_plan(mode: Mode, silence: Silence) -> AskPlan {
    AskPlan {
        to: AskTo::Ladder,
        proof: ProofWanted { answer: Some(hk()), quorum: None, window_ms: None },
        silence,
        mode,
        bypassed_by: Vec::new(),
    }
}
fn two_rungs() -> Ladder {
    Ladder {
        rungs: vec![
            Rung { kind: RungKind::Holders, people: vec![person("holder1"), person("holder2")], waits_ms: Some(1_000) },
            Rung { kind: RungKind::Owners, people: vec![person("owner1")], waits_ms: Some(1_000) },
        ],
        skipped: Vec::new(),
    }
}
fn given(ask: AskId, by: &str, reply: Reply) -> AnswerGiven {
    AnswerGiven { ask, by: person(by), reply, proof: ProofKind::ConfirmByHand, strength: Strength::Key, effect: id("effect-1") }
}
fn live() -> AnswererNow {
    AnswererNow { may_answer: true, live_holders: BTreeSet::new() }
}
fn mode_in(mode: Mode) -> ModeInForce {
    ModeInForce {
        mode,
        start: Start::RoleDefault,
        narrowed_by: Vec::new(),
        bypassed_by: Vec::new(),
        floor: false,
        unreadable: false,
        without_widening: None,
    }
}
fn decide_for(act: &Act, actor: &Actor, power: &Verdict, mode: &ModeInForce, model: Option<port::Sureness>, owners: usize) -> Decision {
    // The design's rule (card T10): every guard on, none granted.
    decide_under(act, actor, power, mode, model, owners, &Guards::default())
}
/// The decision for one act of the crate's own classes, under the guards handed in.
fn decide_under(act: &Act, actor: &Actor, power: &Verdict, mode: &ModeInForce, model: Option<port::Sureness>, owners: usize, guards: &Guards) -> Decision {
    let classes = act_classes();
    let class = classes.iter().find(|c| c.class == act.class);
    decide_with_guards(
        &DecideIn {
            act,
            actor,
            power,
            mode,
            class,
            standing: None,
            model,
            live_owners: owners,
            veto_window_ms: 7 * DAY_MS as u64,
            quorum_holders: None,
        },
        guards,
    )
}
fn word(r: Result<impl std::fmt::Debug, Refusal>) -> Name {
    r.expect_err("a refusal was expected").word
}

#[path = "tests_second_pass.rs"]
mod second_pass;
#[path = "tests_payer.rs"]
mod payer;
#[path = "tests_row_change.rs"]
mod row_change;
#[path = "tests_erase_scrub.rs"]
mod erase_scrub;
#[path = "tests_opened.rs"]
mod opened;
#[path = "tests_standing_yes.rs"]
mod standing_yes;
#[path = "tests_room_add.rs"]
mod room_add_cases;
#[path = "tests_activity.rs"]
mod activity_entries;
#[path = "tests_sudo.rs"]
mod sudo_mode;
#[path = "tests_old_fix.rs"]
mod old_fix;
#[path = "tests_owner_export.rs"]
mod owner_export;

/// A store in memory and its one write handle, as the Gate would hold them.
struct Vault {
    store: Store,
    handle: WriteHandle,
    n: u64,
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle, n: 0 }
    }
    fn apply(&mut self, batch: Batch) -> Result<(), Refusal> {
        self.n += 1;
        let stamp = Stamp { who: id("gate"), when: Moment(self.n), basis: id(&format!("act-{}", self.n)), machine: id("machine-a") };
        self.handle.apply(Change::from_batch(batch, &stamp)).map(|_| ())
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn ask(&self, id: AskId) -> AskRow {
        read_ask(&self.view(), id).expect("the ask is there").0
    }
    fn open(&mut self, plan: &AskPlan, act: &Act, asker: &Asker, ladder: Ladder, now: u64) -> AskId {
        let (row, batch) = open(&self.view(), plan, act, asker, ladder, &here(now)).expect("the ask opens");
        self.apply(batch).expect("the open lands");
        row.id
    }
    fn settled_markers(&self) -> usize {
        self.store.markers(&WORK_SETTLED).len()
    }
}

/// The arm of agents only of a rung's wait (Design's ruling of 24 Dec, 2b): a project whose lead is
/// an agent who may answer (a member who holds the power, whose own deletes go with no ask) and
/// whose one Owner is a person. A delete held for an ask, on the ladder of the waits in force with
/// `agent_rung_wait` as `checkin.agent_rung_wait_ms` beside a person rung's wait of 1,000: silence
/// on the lead's rung climbs at `climbs_at` and not before, grants nothing, and the Owner then sees
/// the ask in his open asks and may answer it.
fn an_agents_rung_climbs_to_the_owner_at(agent_rung_wait: &Value, climbs_at: u64) {
    let a = act(classes::DELETE_ITEMS, &[], Undo::OneWay);
    let (lead, owner) = (person("lead1"), person("owner1"));
    let lead_agent = actor("lead1", PersonKind::Agent, roles::MEMBER);
    let owner_person = actor("owner1", PersonKind::Human, roles::OWNER);
    let candidates: BTreeMap<PersonId, Candidate> = [
        (lead, Candidate { actor: lead_agent, holds_power: true }),
        (owner, Candidate { actor: owner_person, holds_power: true }),
    ]
    .into_iter()
    .collect();
    let seats = core_project::Seats { lead: Some(lead), ..Default::default() };
    let values = LadderValues {
        spawn_parent: None,
        companion_of: None,
        seats: Some(&seats),
        pays: None,
        holders: Vec::new(),
        owners: vec![owner],
        affected: Vec::new(),
        candidates: &candidates,
    };
    let l = ladder_with_waits(
        AskTo::Ladder,
        &values,
        &a,
        &BTreeSet::new(),
        &ModeRows::default(),
        &shipped_role_defaults(),
        &chain_of("p1", None),
        RungWaits::in_force(1_000, agent_rung_wait),
    );
    let waited: Vec<_> = l.rungs.iter().map(|r| (r.kind, r.people.clone(), r.waits_ms)).collect();
    let lead_then_owner = vec![
        (RungKind::Lead, vec![lead], Some(climbs_at)),
        (RungKind::Owners, vec![owner], Some(1_000)),
    ];
    assert_eq!(waited, lead_then_owner, "an agents' rung, then a person's");
    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), l, 0);
    assert_eq!(
        open_asks(&v.view(), owner)
            .iter()
            .map(|o| (o.id, o.reached))
            .collect::<Vec<_>>(),
        vec![(ask, false)],
        "the Owner's rung is not reached yet"
    );
    let early = on_due(&v.view(), ask, &here(climbs_at - 1)).unwrap();
    assert!(early.is_empty(), "nothing before the wait ends");
    v.apply(on_due(&v.view(), ask, &here(climbs_at)).unwrap()).unwrap();
    let climbed = v.ask(ask);
    let state = (climbed.state, climbed.rung, climbed.settlement.is_none());
    assert_eq!(state, (AskState::Open, 1, true), "the wait ran out: a climb, and no yes");
    assert_eq!(v.settled_markers(), 0, "a climb owes the Gate nothing to resume");
    let seen: Vec<AskId> = open_asks(&v.view(), owner).iter().map(|o| o.id).collect();
    assert_eq!(seen, vec![ask], "the Owner sees it in his open asks");
    let yes = given(ask, "owner1", Reply::ApproveOnce);
    assert!(answer(&v.view(), &yes, &live(), &here(climbs_at + 1)).is_ok(), "and may answer");
}

// ---------------------------------------------------------------------------------------------
// The table and the declarations
// ---------------------------------------------------------------------------------------------

#[test]
fn the_table_has_no_faults_and_the_lists_are_closed() {
    assert!(ASK_LIFE.faults(INVARIANTS).is_empty(), "{:?}", ASK_LIFE.faults(INVARIANTS));
    let ids: BTreeSet<&str> = INVARIANTS.iter().map(|i| i.id).collect();
    assert_eq!(ids.len(), 12);
    let words = words();
    assert_eq!(words.iter().collect::<BTreeSet<_>>().len(), words.len(), "no word twice");
    assert!(words.iter().all(|w| w.first_segment() == "checkin"));
    let kinds = kinds();
    let ask = kinds.iter().find(|k| k.name == KIND_ASK).expect("the ask's kind");
    assert!(!ask.travels(), "CK-11: an ask keeps one machine");
    assert!(kinds.iter().find(|k| k.name == KIND_ANSWER_GIVEN).expect("declared").travels());
    for decl in setting_keys() {
        decl.check().expect("each key's declaration holds together");
    }
    assert_eq!(GuardedEffect::ALL.len(), 9);
    assert!(jobs().iter().all(|j| j.check().is_ok()));
}

#[test]
fn modes_as_a_setting_meet_at_the_stricter() {
    let all = [Mode::NeverAsk, Mode::AskWhenUnsure, Mode::AlwaysAsk];
    for a in all {
        assert_eq!(Mode::from_value(&a.to_value()), Some(a));
        for b in all {
            let met = core_setting::meet(core_decls::setting::CompareRule::LargerIsStricter, &a.to_value(), &b.to_value());
            assert_eq!(met, Some(stricter(a, b).to_value()), "the Setting's meet is the page's strictest for {a:?}, {b:?}");
        }
    }
    assert_eq!(Mode::from_value(&core_decls::setting::Value::Int(7)), None);
}

// ---------------------------------------------------------------------------------------------
// The decision
// ---------------------------------------------------------------------------------------------

/// CK14: the model's chance under the threshold is a reason to ask, never to refuse or clip the act.
#[test]
fn no_answer_from_the_model_is_unsure_which_asks() {
    let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::Unstated);
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let m = mode_in_force(&ModeRows::default(), &shipped_role_defaults(), &a, &deputy, &chain_of("p1", None));
    assert_eq!(m.mode, Mode::AskWhenUnsure);
    let model = port::NoDecisionModel;
    let reading = port::sureness(&port::DecisionModel::answer(&model, &port::sureness_question(&a, &deputy)), 950);
    assert_eq!(reading, port::Sureness::Unsure);
    assert!(matches!(decide_for(&a, &deputy, &yes(), &m, None, 1), Decision::Ask(p) if p.silence == Silence::Hold));
    assert!(matches!(decide_for(&a, &deputy, &yes(), &m, Some(reading), 1), Decision::Ask(_)));
    let sure = port::sureness(&port::TypedAnswer::Label { label: port::labels::GO, chance_permille: 960 }, 950);
    assert_eq!(decide_for(&a, &deputy, &yes(), &m, Some(sure), 1), Decision::Go(GoBasis::ModelSure));
    let low = port::sureness(&port::TypedAnswer::Label { label: port::labels::GO, chance_permille: 900 }, 950);
    assert_eq!(low, port::Sureness::Unsure);
}

/// CK29: a child stays within its parent's mode: the strictest row along the chain wins (a narrower ladder is a mode row now).
#[test]
fn the_strictest_mode_wins_along_the_chain() {
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let member = actor("member1", PersonKind::Human, roles::MEMBER);
    let owner = person("owner1");
    let row = |about: Subject, at: Reach, mode: Mode, author: Author| ModeRow {
        id: mode_row_id(&about, &at, &Whom::Role(roles::MEMBER), &author),
        about,
        at,
        whom: Whom::Role(roles::MEMBER),
        mode,
        author,
    };
    let send = || Subject::Class(classes::OUTBOUND_SEND);
    let chain = chain_of("p1", Some("p0"));
    // The vault's row takes the place of the role's default (AlwaysAsk for a Member).
    let mut rows = ModeRows { rows: vec![row(send(), Reach::Vault, Mode::NeverAsk, Author::PolicyHolder(owner))], unreadable: 0 };
    let m = mode_in_force(&rows, &shipped_role_defaults(), &a, &member, &chain);
    assert_eq!((m.mode, matches!(m.start, Start::VaultRow(_))), (Mode::NeverAsk, true));
    // A parent project's row narrows; the act's own project's looser row does not undo it.
    rows.rows.push(row(send(), Reach::At(project_place("p0")), Mode::AskWhenUnsure, Author::PolicyHolder(owner)));
    rows.rows.push(row(send(), Reach::At(project_place("p1")), Mode::NeverAsk, Author::PolicyHolder(owner)));
    assert_eq!(mode_in_force(&rows, &shipped_role_defaults(), &a, &member, &chain).mode, Mode::AskWhenUnsure);
    // A sibling project's row does not reach.
    let sibling = ModeRows {
        rows: vec![rows.rows[0].clone(), row(send(), Reach::At(project_place("p9")), Mode::AlwaysAsk, Author::PolicyHolder(owner))],
        unreadable: 0,
    };
    assert_eq!(mode_in_force(&sibling, &shipped_role_defaults(), &a, &member, &chain).mode, Mode::NeverAsk);
    // An unreadable row counts as AlwaysAsk.
    rows.unreadable = 1;
    let m = mode_in_force(&rows, &shipped_role_defaults(), &a, &member, &chain);
    assert_eq!((m.mode, m.unreadable), (Mode::AlwaysAsk, true));
    // A class nobody gave a default for this role asks.
    let steward = actor("steward1", PersonKind::Human, roles::STEWARD);
    let m = mode_in_force(&ModeRows::default(), &shipped_role_defaults(), &a, &steward, &chain);
    assert_eq!((m.mode, m.start), (Mode::AlwaysAsk, Start::NoDefault));
}

#[test]
fn a_guarded_act_asks_whatever_verb_reaches_it() {
    let admin = actor("human1", PersonKind::Human, roles::ADMIN);
    let chain = chain_of("p1", None);
    for class in [classes::DELETE_ITEMS, classes::REVERSIBLE_WORK, Name::new("mail.thread.purge")] {
        let a = act(class.clone(), &[effects::ERASE], Undo::OneWay);
        let m = mode_in_force(&ModeRows::default(), &shipped_role_defaults(), &a, &admin, &chain);
        assert_eq!((m.mode, m.floor), (Mode::AlwaysAsk, true), "{class}");
        match decide_for(&a, &admin, &yes(), &m, Some(port::Sureness::Sure), 1) {
            Decision::Ask(plan) => assert_eq!((plan.to, plan.silence), (AskTo::Ladder, Silence::Hold)),
            other => panic!("{class} asks, not {other:?}"),
        }
        // A mode handed in that did not pass the composition cannot loosen it either.
        assert!(matches!(decide_for(&a, &admin, &yes(), &mode_in(Mode::NeverAsk), None, 1), Decision::Ask(_)));
    }
    let declared: BTreeSet<Name> = [effects::SECRETS_OUT_IN_BULK].into_iter().collect();
    let reached: BTreeSet<Name> = [effects::SECRETS_OUT_IN_BULK, effects::ERASE, Name::new("mail.message.put")].into_iter().collect();
    assert_eq!(undeclared_guarded(&declared, &reached), vec![GuardedEffect::Erase]);
}

#[test]
fn an_owner_row_loosens_a_guarded_act_for_one_project_never_the_vault() {
    let owner1 = person("owner1");
    let owner = Changer {
        person: owner1,
        kind: PersonKind::Human,
        is_owner: true,
        loosens_guard: true,
        policy_holder: true,
        parent_of: Vec::new(),
    };
    let admin = Changer {
        person: person("human1"),
        is_owner: false,
        loosens_guard: false,
        ..owner.clone()
    };
    let loosen = |at: Reach| {
        let about = Subject::Effect(effects::ERASE);
        let whom = Whom::Role(roles::DEPUTY);
        let author = Author::OwnerLoosening(owner1);
        ModeRow { id: mode_row_id(&about, &at, &whom, &author), about, at, whom, mode: Mode::NeverAsk, author }
    };
    let d = shipped_role_defaults();
    let at_vault = judge_row_change(&RowChange::Put(loosen(Reach::Vault)), None, &owner, &d);
    assert!(matches!(at_vault, ChangeVerdict::Refused(r) if r.word == words::NEVER_THE_VAULT));
    let by_admin = judge_row_change(&RowChange::Put(loosen(Reach::At(project_place("p1")))), None, &admin, &d);
    assert!(matches!(by_admin, ChangeVerdict::Refused(r) if r.word == words::OWNER_ONLY));
    let row = loosen(Reach::At(project_place("p1")));
    assert_eq!(judge_row_change(&RowChange::Put(row.clone()), None, &owner, &d), ChangeVerdict::Lands);

    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let rows = ModeRows { rows: vec![row.clone()], unreadable: 0 };
    let a = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let m = mode_in_force(&rows, &d, &a, &deputy, &chain_of("p1", None));
    assert_eq!((m.mode, m.bypassed_by.clone()), (Mode::NeverAsk, vec![row.id]));
    assert_eq!(decide_for(&a, &deputy, &yes(), &m, None, 1), Decision::Go(GoBasis::NeverAsk { bypassed_by: vec![row.id] }));
    // The same act in another project meets the floor.
    let mut elsewhere = a.clone();
    elsewhere.reach = Reach::At(project_place("p2"));
    assert_eq!(mode_in_force(&rows, &d, &elsewhere, &deputy, &chain_of("p2", None)).mode, Mode::AlwaysAsk);
    // A policy holder's row cannot loosen a guarded act at all.
    let about = Subject::Effect(effects::ERASE);
    let ph = ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &Author::PolicyHolder(person("human1"))),
        about,
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::AskWhenUnsure,
        author: Author::PolicyHolder(person("human1")),
    };
    assert!(matches!(judge_row_change(&RowChange::Put(ph), None, &admin, &d), ChangeVerdict::Refused(r) if r.word == words::FLOOR_NOT_LOOSENED));
}

#[test]
fn only_an_owner_can_loosen_world_widening_by_project_row() {
    let owner1 = person("owner1");
    let owner = Changer {
        person: owner1,
        kind: PersonKind::Human,
        is_owner: true,
        loosens_guard: true,
        policy_holder: true,
        parent_of: Vec::new(),
    };
    let about = Subject::Effect(effects::WORLD_WIDENING);
    let at = Reach::At(project_place("p1"));
    let row = ModeRow {
        id: mode_row_id(&about, &at, &Whom::Everyone, &Author::OwnerLoosening(owner1)),
        about,
        at,
        whom: Whom::Everyone,
        mode: Mode::NeverAsk,
        author: Author::OwnerLoosening(owner1),
    };
    let d = shipped_role_defaults();
    let change = RowChange::Put(row.clone());
    let not_owner = Changer {
        is_owner: false,
        loosens_guard: false,
        ..owner.clone()
    };
    assert!(matches!(
        judge_row_change(&change, None, &not_owner, &d),
        ChangeVerdict::Refused(r) if r.word == words::OWNER_ONLY
    ));
    assert_eq!(judge_row_change(&change, None, &owner, &d), ChangeVerdict::Lands);
    let rows = ModeRows { rows: vec![row.clone()], unreadable: 0 };
    let a = act(classes::WIDEN_OTHERS_GRANT, &[effects::WORLD_WIDENING], Undo::Undoable);
    let agent = actor("ag", PersonKind::Agent, roles::DEPUTY);
    let mode = mode_in_force(&rows, &d, &a, &agent, &chain_of("p1", None));
    assert_eq!(
        decide_for(&a, &agent, &yes(), &mode, None, 1),
        Decision::Go(GoBasis::NeverAsk { bypassed_by: vec![row.id] })
    );
}

#[test]
fn loosens_guard_alone_authorizes_only_single_place_owner_loosening_and_clears() {
    let d = shipped_role_defaults();
    let loosener_id = person("loosener");
    let owner_id = person("owner1");
    let child_id = person("child1");
    let other_id = person("other1");
    let loosener = Changer {
        person: loosener_id,
        kind: PersonKind::Agent,
        is_owner: false,
        loosens_guard: true,
        policy_holder: false,
        parent_of: vec![child_id],
    };
    let project = Reach::At(project_place("p1"));

    let erase = Subject::Effect(effects::ERASE);
    let own_author = Author::OwnerLoosening(loosener_id);
    let own_loosen = ModeRow {
        id: mode_row_id(&erase, &project, &Whom::Everyone, &own_author),
        about: erase.clone(),
        at: project,
        whom: Whom::Everyone,
        mode: Mode::AskWhenUnsure,
        author: own_author,
    };
    assert_eq!(
        judge_row_change(&RowChange::Put(own_loosen.clone()), None, &loosener, &d),
        ChangeVerdict::Lands
    );
    assert_eq!(
        judge_row_change(&RowChange::Clear(own_loosen.id), Some(&own_loosen), &loosener, &d),
        ChangeVerdict::Lands
    );
    let owner_author = Author::OwnerLoosening(owner_id);
    let owners_loosen = ModeRow {
        id: mode_row_id(&erase, &project, &Whom::Everyone, &owner_author),
        about: erase.clone(),
        at: project,
        whom: Whom::Everyone,
        mode: Mode::NeverAsk,
        author: owner_author,
    };
    assert_eq!(
        judge_row_change(&RowChange::Clear(owners_loosen.id), Some(&owners_loosen), &loosener, &d),
        ChangeVerdict::Lands
    );

    let vault_loosen = ModeRow {
        id: mode_row_id(&erase, &Reach::Vault, &Whom::Everyone, &own_author),
        about: erase.clone(),
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::AskWhenUnsure,
        author: own_author,
    };
    assert!(matches!(
        judge_row_change(&RowChange::Put(vault_loosen), None, &loosener, &d),
        ChangeVerdict::Refused(r) if r.word == words::NEVER_THE_VAULT
    ));

    let send = Subject::Class(classes::OUTBOUND_SEND);
    let ph_author = Author::PolicyHolder(loosener_id);
    for (about, at, mode) in [
        (send.clone(), Reach::Vault, Mode::NeverAsk),
        (send.clone(), project, Mode::NeverAsk),
        (erase.clone(), Reach::Vault, Mode::AlwaysAsk),
        (erase, project, Mode::AlwaysAsk),
    ] {
        let ph = ModeRow {
            id: mode_row_id(&about, &at, &Whom::Everyone, &ph_author),
            about,
            at,
            whom: Whom::Everyone,
            mode,
            author: ph_author,
        };
        assert!(matches!(
            judge_row_change(&RowChange::Put(ph), None, &loosener, &d),
            ChangeVerdict::Refused(r) if r.word == words::NOT_A_POLICY_HOLDER
        ));
    }

    for author in [
        Author::PolicyHolder(owner_id),
        Author::Parent(loosener_id),
        Author::Itself(other_id),
        Author::StopAsking(owner_id),
    ] {
        let whom = Whom::Person(child_id);
        let row = ModeRow {
            id: mode_row_id(&send, &Reach::Vault, &whom, &author),
            about: send.clone(),
            at: Reach::Vault,
            whom,
            mode: Mode::AlwaysAsk,
            author,
        };
        assert!(matches!(
            judge_row_change(&RowChange::Clear(row.id), Some(&row), &loosener, &d),
            ChangeVerdict::Asks(r) if r.word == words::LOOSENING_OWN_ROW
        ));
    }

    let parent_author = Author::Parent(loosener_id);
    let parent_tight = ModeRow {
        id: mode_row_id(&send, &Reach::Vault, &Whom::Person(child_id), &parent_author),
        about: send,
        at: Reach::Vault,
        whom: Whom::Person(child_id),
        mode: Mode::AlwaysAsk,
        author: parent_author,
    };
    let parent_loose = ModeRow {
        mode: Mode::NeverAsk,
        ..parent_tight.clone()
    };
    assert!(matches!(
        judge_row_change(&RowChange::Put(parent_loose), Some(&parent_tight), &loosener, &d),
        ChangeVerdict::Asks(r) if r.word == words::LOOSENING_OWN_ROW
    ));
}

#[test]
fn world_widening_by_agent_asks_affected_by_default() {
    let a = act(Name::new("memory.world.widen"), &[effects::WORLD_WIDENING], Undo::Undoable);
    let agent = actor("ag", PersonKind::Agent, roles::DEPUTY);
    let agent_owner = actor("ai-owner", PersonKind::Agent, roles::OWNER);
    for who in [&agent, &agent_owner] {
        match decide_for(&a, who, &yes(), &mode_in(Mode::NeverAsk), Some(port::Sureness::Sure), 1) {
            Decision::Ask(plan) => {
                assert_eq!(plan.to, AskTo::Affected);
                assert_eq!(plan.mode, Mode::AlwaysAsk);
                assert_eq!(plan.silence, Silence::Hold);
                assert_eq!(plan.proof.answer, Some(hk()));
                assert_eq!(plan.proof.window_ms, None);
            }
            other => panic!("an agent's widening asks the people it affects, not {other:?}"),
        }
    }
    // A person's widening is no guarded act.
    let human = actor("hal", PersonKind::Human, roles::OWNER);
    assert!(a.guarded(PersonKind::Human).is_empty());
    assert_eq!(decide_for(&a, &human, &yes(), &mode_in(Mode::NeverAsk), None, 1), Decision::Go(GoBasis::NeverAsk { bypassed_by: Vec::new() }));
}

#[test]
fn all_nine_guarded_effects_have_risky_switch_keys() {
    let declarations = setting_keys();
    let mut switches = BTreeSet::new();
    for guard in GuardedEffect::ALL {
        let key = guard.switch_key().expect("each guard has a switch");
        assert!(!guard.never_loosened(), "{guard:?}");
        assert!(key.as_str().starts_with("checkin.guard."));
        let decl = declarations.iter().find(|d| d.name == key).expect("declared switch");
        assert_eq!(decl.value_type, ValueType::Bool, "{key}");
        assert_eq!(decl.default, Value::Bool(true), "{key}");
        assert_eq!(decl.set_by, core_setting::SetBy::Risky, "{key}");
        switches.insert(key);
    }
    assert_eq!(switches.len(), 9);
}

#[test]
fn owner_can_switch_world_widening_guard_off_and_back_on() {
    use core_setting::{ChangeSigner, KeyTable, ReadAt, SettingPlace, set_as, value_in_force};

    let key = Name::new("checkin.guard.world_widening_by_agent");
    let declarations = setting_keys().into_iter().map(|d| (Name::new("checkin"), d));
    let keys = KeyTable::build(declarations).unwrap();
    let mut vault = Vault::new();
    vault.apply(core_setting::first_commit(&keys)).unwrap();
    let owner = actor("ai-owner", PersonKind::Agent, roles::OWNER);
    let agent = actor("ag", PersonKind::Agent, roles::DEPUTY);
    let a = act(classes::WIDEN_OTHERS_GRANT, &[effects::WORLD_WIDENING], Undo::OneWay);
    let mut both = a.clone();
    both.reaches.insert(effects::OWNERSHIP_TRANSFER);
    let defaults = shipped_role_defaults();
    let empty_rows = ModeRows::default();
    let about = Subject::Class(classes::WIDEN_OTHERS_GRANT);
    let author = Author::PolicyHolder(owner.person);
    let vault_never = ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &Whom::Role(roles::DEPUTY), &author),
        about,
        at: Reach::Vault,
        whom: Whom::Role(roles::DEPUTY),
        mode: Mode::NeverAsk,
        author,
    };
    let with_vault_row = ModeRows { rows: vec![vault_never.clone()], unreadable: 0 };
    let chain = chain_of("p1", None);
    for on in [false, true] {
        let write = set_as(
            &vault.view(),
            &keys,
            &key,
            SettingPlace::Vault,
            Value::Bool(on),
            ChangeSigner::Owner,
            None,
        );
        vault.apply(write.unwrap()).unwrap();
        let value = value_in_force(&vault.view(), &keys, &key, &ReadAt::vault()).unwrap();
        let off = guards_off_in(&BTreeMap::from([(key.clone(), value.value)]));
        let guards = Guards { off, ..Guards::default() };

        let owner_mode = mode_in_force(&empty_rows, &defaults, &a, &owner, &chain);
        let owner_mode_off = mode::mode_in_force_with_guards_off(
            &empty_rows, &defaults, &a, &owner, &chain, &guards.off,
        );
        let agent_mode = mode_in_force(&empty_rows, &defaults, &a, &agent, &chain);
        let agent_mode_off = mode::mode_in_force_with_guards_off(
            &empty_rows, &defaults, &a, &agent, &chain, &guards.off,
        );
        let agent_vault_mode = mode_in_force(&with_vault_row, &defaults, &a, &agent, &chain);
        let agent_vault_mode_off = mode::mode_in_force_with_guards_off(
            &with_vault_row,
            &defaults,
            &a,
            &agent,
            &chain,
            &guards.off,
        );

        if on {
            for (who, m) in [
                (&owner, &owner_mode),
                (&owner, &owner_mode_off),
                (&agent, &agent_mode),
                (&agent, &agent_mode_off),
                (&agent, &agent_vault_mode),
                (&agent, &agent_vault_mode_off),
            ] {
                assert!(matches!(
                    decide_under(&a, who, &yes(), m, Some(port::Sureness::Sure), 1, &guards),
                    Decision::Ask(p) if p.to == AskTo::Affected && p.mode == Mode::AlwaysAsk
                ));
            }
        } else {
            // Owner keeps GuardOff when the switch is off.
            for m in [&owner_mode, &owner_mode_off] {
                assert_eq!(
                    decide_under(&a, &owner, &yes(), m, None, 1, &guards),
                    Decision::Go(GoBasis::GuardOff(vec![GuardedEffect::WorldWideningByAgent]))
                );
            }
            // Deputy without a vault row keeps WIDEN_OTHERS_GRANT role default (AskWhenUnsure,
            // ModelUse::Never): asks AskTo::Ladder (not AskTo::Affected, not GuardOff).
            for m in [&agent_mode, &agent_mode_off] {
                assert!(matches!(
                    decide_under(&a, &agent, &yes(), m, Some(port::Sureness::Sure), 1, &guards),
                    Decision::Ask(p) if p.to == AskTo::Ladder && p.mode == Mode::AskWhenUnsure
                ));
            }
            // Deputy WITH a vault NeverAsk row goes on NeverAskByRow once widening is switched off.
            for m in [&agent_vault_mode, &agent_vault_mode_off] {
                assert_eq!(
                    decide_under(&a, &agent, &yes(), m, None, 1, &guards),
                    Decision::Go(GoBasis::NeverAskByRow(vec![vault_never.id]))
                );
            }
            // A second active guard still asks (OwnProof for Owner, Ladder AlwaysAsk for Deputy).
            for (who, other_ask, rows) in [
                (&owner, AskTo::OwnProof(owner.person), &empty_rows),
                (&agent, AskTo::Ladder, &with_vault_row),
            ] {
                let m = mode_in_force(rows, &defaults, &both, who, &chain);
                let m_off = mode::mode_in_force_with_guards_off(
                    rows, &defaults, &both, who, &chain, &guards.off,
                );
                for mode in [&m, &m_off] {
                    assert!(matches!(
                        decide_under(
                            &both,
                            who,
                            &yes(),
                            mode,
                            Some(port::Sureness::Sure),
                            1,
                            &guards,
                        ),
                        Decision::Ask(p) if p.to == other_ask && p.mode == Mode::AlwaysAsk
                    ));
                }
            }
        }
    }
}

#[test]
fn widening_off_keeps_member_add_model_check_for_deputy() {
    let guards = Guards {
        off: [GuardedEffect::WorldWideningByAgent].into_iter().collect(),
        granted: BTreeSet::new(),
    };
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let a = act(classes::MEMBER_ADD, &[effects::WORLD_WIDENING], Undo::Undoable);
    let defaults = shipped_role_defaults();
    let rows = ModeRows::default();
    let chain = chain_of("p1", None);

    let plain = mode_in_force(&rows, &defaults, &a, &deputy, &chain);
    let off_aware = mode::mode_in_force_with_guards_off(
        &rows, &defaults, &a, &deputy, &chain, &guards.off,
    );
    assert_eq!((off_aware.mode, off_aware.floor), (Mode::AskWhenUnsure, false));

    for m in [&plain, &off_aware] {
        assert_eq!(
            decide_under(&a, &deputy, &yes(), m, Some(port::Sureness::Sure), 1, &guards),
            Decision::Go(GoBasis::ModelSure)
        );
        for unsure in [None, Some(port::Sureness::Unsure)] {
            assert!(matches!(
                decide_under(&a, &deputy, &yes(), m, unsure, 1, &guards),
                Decision::Ask(p)
                    if p.to == AskTo::Ladder
                        && p.mode == Mode::AskWhenUnsure
                        && p.silence == Silence::GoAheadWithUndo
            ));
        }
    }
    // With the guard on, even a sure model asks the affected people.
    assert!(matches!(
        decide_under(
            &a,
            &deputy,
            &yes(),
            &plain,
            Some(port::Sureness::Sure),
            1,
            &Guards::default(),
        ),
        Decision::Ask(p) if p.to == AskTo::Affected && p.mode == Mode::AlwaysAsk
    ));
}

#[test]
fn widening_off_keeps_always_ask_for_outbound_send_member_remove_and_no_role() {
    let guards = Guards {
        off: [GuardedEffect::WorldWideningByAgent].into_iter().collect(),
        granted: BTreeSet::new(),
    };
    let defaults = shipped_role_defaults();
    let rows = ModeRows::default();
    let chain = chain_of("p1", None);

    let outbound = act(classes::OUTBOUND_SEND, &[effects::WORLD_WIDENING], Undo::OneWayOnceSent);
    for (name, role) in [
        ("admin-ag", roles::ADMIN),
        ("member-ag", roles::MEMBER),
        ("delegate-ag", roles::DELEGATE),
    ] {
        let who = actor(name, PersonKind::Agent, role);
        let plain = mode_in_force(&rows, &defaults, &outbound, &who, &chain);
        let off_aware = mode::mode_in_force_with_guards_off(
            &rows, &defaults, &outbound, &who, &chain, &guards.off,
        );
        assert_eq!(
            (off_aware.mode, off_aware.start.clone()),
            (Mode::AlwaysAsk, Start::RoleDefault)
        );
        for m in [&plain, &off_aware] {
            assert!(matches!(
                decide_under(&outbound, &who, &yes(), m, Some(port::Sureness::Sure), 1, &guards),
                Decision::Ask(p)
                    if p.to == AskTo::Ladder
                        && p.mode == Mode::AlwaysAsk
                        && p.silence == Silence::Hold
            ));
        }
    }

    let remove = act(classes::MEMBER_REMOVE, &[effects::WORLD_WIDENING], Undo::Undoable);
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let plain_rm = mode_in_force(&rows, &defaults, &remove, &deputy, &chain);
    let off_rm = mode::mode_in_force_with_guards_off(
        &rows, &defaults, &remove, &deputy, &chain, &guards.off,
    );
    assert_eq!((off_rm.mode, off_rm.start.clone()), (Mode::AlwaysAsk, Start::RoleDefault));
    for m in [&plain_rm, &off_rm] {
        assert!(matches!(
            decide_under(&remove, &deputy, &yes(), m, Some(port::Sureness::Sure), 1, &guards),
            Decision::Ask(p)
                if p.to == AskTo::Ladder
                    && p.mode == Mode::AlwaysAsk
                    && p.silence == Silence::Hold
        ));
    }

    let billing = act(classes::BILLING, &[effects::WORLD_WIDENING], Undo::OneWay);
    let no_role = Actor {
        person: person("no-role"),
        kind: PersonKind::Agent,
        role: None,
        is_owner: false,
    };
    let plain_bill = mode_in_force(&rows, &defaults, &billing, &no_role, &chain);
    let off_bill = mode::mode_in_force_with_guards_off(
        &rows, &defaults, &billing, &no_role, &chain, &guards.off,
    );
    assert_eq!((off_bill.mode, off_bill.start.clone()), (Mode::AlwaysAsk, Start::NoDefault));
    for m in [&plain_bill, &off_bill] {
        assert!(matches!(
            decide_under(&billing, &no_role, &yes(), m, Some(port::Sureness::Sure), 1, &guards),
            Decision::Ask(p)
                if p.to == AskTo::Ladder
                    && p.mode == Mode::AlwaysAsk
                    && p.silence == Silence::Hold
        ));
    }

    // Unreadable mode rows still fail closed even when the role default would be NeverAsk.
    let admin = actor("admin-ag", PersonKind::Agent, roles::ADMIN);
    let add = act(classes::MEMBER_ADD, &[effects::WORLD_WIDENING], Undo::Undoable);
    let unreadable = ModeRows { rows: Vec::new(), unreadable: 1 };
    let plain_unr = mode_in_force(&unreadable, &defaults, &add, &admin, &chain);
    let off_unr = mode::mode_in_force_with_guards_off(
        &unreadable, &defaults, &add, &admin, &chain, &guards.off,
    );
    for m in [&plain_unr, &off_unr] {
        assert!(matches!(
            decide_under(&add, &admin, &yes(), m, Some(port::Sureness::Sure), 1, &guards),
            Decision::Ask(p) if p.to == AskTo::Ladder && p.mode == Mode::AlwaysAsk
        ));
    }
}

#[test]
fn widening_off_honors_vault_never_ask_row_for_widen_others_grant() {
    let guards = Guards {
        off: [GuardedEffect::WorldWideningByAgent].into_iter().collect(),
        granted: BTreeSet::new(),
    };
    let owner1 = person("owner1");
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let a = act(classes::WIDEN_OTHERS_GRANT, &[effects::WORLD_WIDENING], Undo::OneWay);
    let defaults = shipped_role_defaults();
    let chain = chain_of("p1", None);

    let about = Subject::Class(classes::WIDEN_OTHERS_GRANT);
    let vault_row = ModeRow {
        id: mode_row_id(
            &about,
            &Reach::Vault,
            &Whom::Role(roles::DEPUTY),
            &Author::PolicyHolder(owner1),
        ),
        about: about.clone(),
        at: Reach::Vault,
        whom: Whom::Role(roles::DEPUTY),
        mode: Mode::NeverAsk,
        author: Author::PolicyHolder(owner1),
    };
    let rows = ModeRows { rows: vec![vault_row.clone()], unreadable: 0 };
    let plain = mode_in_force(&rows, &defaults, &a, &deputy, &chain);
    let off_aware = mode::mode_in_force_with_guards_off(
        &rows, &defaults, &a, &deputy, &chain, &guards.off,
    );
    assert_eq!(
        (off_aware.mode, off_aware.floor, off_aware.start.clone()),
        (Mode::NeverAsk, false, Start::VaultRow(vec![vault_row.id]))
    );
    for m in [&plain, &off_aware] {
        assert_eq!(
            decide_under(&a, &deputy, &yes(), m, None, 1, &guards),
            Decision::Go(GoBasis::NeverAskByRow(vec![vault_row.id]))
        );
    }

    // A narrowing row at the project still holds over the vault NeverAsk row.
    let narrow_at = Reach::At(project_place("p1"));
    let narrow_row = ModeRow {
        id: mode_row_id(
            &about,
            &narrow_at,
            &Whom::Role(roles::DEPUTY),
            &Author::PolicyHolder(owner1),
        ),
        about: about.clone(),
        at: narrow_at.clone(),
        whom: Whom::Role(roles::DEPUTY),
        mode: Mode::AlwaysAsk,
        author: Author::PolicyHolder(owner1),
    };
    let narrowed = ModeRows { rows: vec![vault_row.clone(), narrow_row], unreadable: 0 };
    let plain_n = mode_in_force(&narrowed, &defaults, &a, &deputy, &chain);
    let off_n = mode::mode_in_force_with_guards_off(
        &narrowed, &defaults, &a, &deputy, &chain, &guards.off,
    );
    for m in [&plain_n, &off_n] {
        assert!(matches!(
            decide_under(&a, &deputy, &yes(), m, Some(port::Sureness::Sure), 1, &guards),
            Decision::Ask(p)
                if p.to == AskTo::Ladder
                    && p.mode == Mode::AlwaysAsk
                    && p.silence == Silence::Hold
        ));
    }

    // An Owner class loosening row (AskWhenUnsure with a sure model) is preserved when widening is off.
    let member = actor("member-ag", PersonKind::Agent, roles::MEMBER);
    let send = act(classes::OUTBOUND_SEND, &[effects::WORLD_WIDENING], Undo::OneWayOnceSent);
    let send_about = Subject::Class(classes::OUTBOUND_SEND);
    let class_loosen = ModeRow {
        id: mode_row_id(
            &send_about,
            &narrow_at,
            &Whom::Role(roles::MEMBER),
            &Author::OwnerLoosening(owner1),
        ),
        about: send_about,
        at: narrow_at,
        whom: Whom::Role(roles::MEMBER),
        mode: Mode::AskWhenUnsure,
        author: Author::OwnerLoosening(owner1),
    };
    let loosened = ModeRows { rows: vec![class_loosen.clone()], unreadable: 0 };
    let plain_l = mode_in_force(&loosened, &defaults, &send, &member, &chain);
    let off_l = mode::mode_in_force_with_guards_off(
        &loosened, &defaults, &send, &member, &chain, &guards.off,
    );
    assert_eq!(
        (off_l.mode, off_l.bypassed_by.clone()),
        (Mode::AskWhenUnsure, vec![class_loosen.id])
    );
    for m in [&plain_l, &off_l] {
        assert_eq!(
            decide_under(&send, &member, &yes(), m, Some(port::Sureness::Sure), 1, &guards),
            Decision::Go(GoBasis::ModelSure)
        );
        assert!(matches!(
            decide_under(&send, &member, &yes(), m, None, 1, &guards),
            Decision::Ask(p)
                if p.to == AskTo::Ladder
                    && p.mode == Mode::AskWhenUnsure
                    && p.bypassed_by == vec![class_loosen.id]
        ));
    }
}

#[test]
fn widening_off_keeps_other_guard_and_veto_window() {
    let widening_off = Guards {
        off: [GuardedEffect::WorldWideningByAgent].into_iter().collect(),
        granted: BTreeSet::new(),
    };
    let owner1 = person("owner1");
    let owner = actor("ai-owner", PersonKind::Agent, roles::OWNER);
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let defaults = shipped_role_defaults();
    let chain = chain_of("p1", None);

    // Another active guard (Erase) still holds even with a vault NeverAsk row and widening off.
    let about = Subject::Class(classes::ERASE);
    let vault_never = ModeRow {
        id: mode_row_id(
            &about,
            &Reach::Vault,
            &Whom::Role(roles::DEPUTY),
            &Author::PolicyHolder(owner1),
        ),
        about,
        at: Reach::Vault,
        whom: Whom::Role(roles::DEPUTY),
        mode: Mode::NeverAsk,
        author: Author::PolicyHolder(owner1),
    };
    let erase_and_widen =
        act(classes::ERASE, &[effects::WORLD_WIDENING, effects::ERASE], Undo::OneWay);
    let vault_rows = ModeRows { rows: vec![vault_never], unreadable: 0 };
    let plain = mode_in_force(&vault_rows, &defaults, &erase_and_widen, &deputy, &chain);
    let off_aware = mode::mode_in_force_with_guards_off(
        &vault_rows,
        &defaults,
        &erase_and_widen,
        &deputy,
        &chain,
        &widening_off.off,
    );
    assert_eq!((off_aware.mode, off_aware.floor), (Mode::AlwaysAsk, true));
    for m in [&plain, &off_aware] {
        assert!(matches!(
            decide_under(
                &erase_and_widen,
                &deputy,
                &yes(),
                m,
                Some(port::Sureness::Sure),
                2,
                &widening_off,
            ),
            Decision::Ask(p)
                if p.to == AskTo::Ladder
                    && p.mode == Mode::AlwaysAsk
                    && p.proof.window_ms == Some(7 * DAY_MS as u64)
        ));
    }

    // With an Owner loosening row covering Erase (and widening off), one Owner lets it go under
    // that row, while two Owners still hold the veto window.
    let erase_about = Subject::Effect(effects::ERASE);
    let erase_at = Reach::At(project_place("p1"));
    let erase_row = ModeRow {
        id: mode_row_id(
            &erase_about,
            &erase_at,
            &Whom::Role(roles::DEPUTY),
            &Author::OwnerLoosening(owner1),
        ),
        about: erase_about,
        at: erase_at,
        whom: Whom::Role(roles::DEPUTY),
        mode: Mode::NeverAsk,
        author: Author::OwnerLoosening(owner1),
    };
    let loosened = ModeRows { rows: vec![erase_row.clone()], unreadable: 0 };
    let plain_l = mode_in_force(&loosened, &defaults, &erase_and_widen, &deputy, &chain);
    let off_l = mode::mode_in_force_with_guards_off(
        &loosened,
        &defaults,
        &erase_and_widen,
        &deputy,
        &chain,
        &widening_off.off,
    );
    for m in [&plain_l, &off_l] {
        assert_eq!(
            decide_under(&erase_and_widen, &deputy, &yes(), m, None, 1, &widening_off),
            Decision::Go(GoBasis::NeverAsk { bypassed_by: vec![erase_row.id] })
        );
        assert!(matches!(
            decide_under(&erase_and_widen, &deputy, &yes(), m, None, 2, &widening_off),
            Decision::Ask(p)
                if p.to == AskTo::OtherOwners
                    && p.proof.answer.is_none()
                    && p.proof.window_ms == Some(7 * DAY_MS as u64)
                    && p.bypassed_by == vec![erase_row.id]
        ));
    }

    // Owner acts keep existing GuardOff / OwnProof / two-Owner veto-window behavior unchanged.
    let both_off = Guards {
        off: [GuardedEffect::WorldWideningByAgent, GuardedEffect::Erase].into_iter().collect(),
        granted: BTreeSet::new(),
    };
    let owner_mode =
        mode_in_force(&ModeRows::default(), &defaults, &erase_and_widen, &owner, &chain);
    assert!(matches!(
        decide_under(&erase_and_widen, &owner, &yes(), &owner_mode, None, 2, &widening_off),
        Decision::Ask(p)
            if p.to == AskTo::OwnProof(owner.person)
                && p.proof.window_ms == Some(7 * DAY_MS as u64)
    ));
    assert!(matches!(
        decide_under(&erase_and_widen, &owner, &yes(), &owner_mode, None, 2, &both_off),
        Decision::Ask(p)
            if p.to == AskTo::OtherOwners
                && p.proof.answer.is_none()
                && p.proof.window_ms == Some(7 * DAY_MS as u64)
    ));
    assert_eq!(
        decide_under(&erase_and_widen, &owner, &yes(), &owner_mode, None, 1, &both_off),
        Decision::Go(GoBasis::GuardOff(vec![
            GuardedEffect::Erase,
            GuardedEffect::WorldWideningByAgent,
        ]))
    );
}

#[test]
fn non_owner_cannot_loosen_world_widening_guard() {
    use core_setting::{Caller, MayChange, OwnerGrant, SetBy, may_change};

    let key = GuardedEffect::WorldWideningByAgent.switch_key().unwrap();
    let decl = setting_keys().into_iter().find(|d| d.name == key).unwrap();
    assert_eq!(decl.set_by, SetBy::Risky);
    let off = core_setting::direction(decl.rule, &decl.default, &Value::Bool(false));
    assert_eq!(off, core_setting::Direction::Loosens);
    let caller = Caller { is_owner: false, owner_grants: &[] };
    assert_eq!(
        word(may_change(&key, decl.set_by, &caller)),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    let grant = OwnerGrant { grant: id("grant"), keys: vec![key.clone()] };
    let allowed = Caller { owner_grants: &[grant], ..caller };
    assert_eq!(
        may_change(&key, decl.set_by, &allowed),
        Ok(MayChange::UnderOwnerGrant(id("grant")))
    );
}

#[test]
fn the_owners_own_two_acts_skip_the_ask() {
    let owner = actor("owner1", PersonKind::Human, roles::OWNER);
    let mut guard = act(Name::new("vault.guard.off"), &[effects::SECURITY_CONTROL_OFF], Undo::Undoable);
    guard.owner_own = Some(OwnerOwnAct::OwnGuardOff);
    let mut export = act(Name::new("vault.export"), &[effects::SECRETS_OUT_IN_BULK], Undo::OneWay);
    export.owner_own = Some(OwnerOwnAct::OwnExport);
    let m = mode_in(Mode::AlwaysAsk);
    assert_eq!(decide_for(&guard, &owner, &yes(), &m, None, 2), Decision::Go(GoBasis::OwnerOwnAct(OwnerOwnAct::OwnGuardOff)));
    assert_eq!(decide_for(&export, &owner, &yes(), &m, None, 2), Decision::Go(GoBasis::OwnerOwnAct(OwnerOwnAct::OwnExport)));
    // The ask stays for everyone else and for agents.
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    assert!(matches!(decide_for(&export, &deputy, &yes(), &m, None, 2), Decision::Ask(_)));
    // Another guarded act is held for the Owner's one confirm on his own proof (card T10).
    let transfer = act(classes::OWNERSHIP_TRANSFER, &[effects::OWNERSHIP_TRANSFER], Undo::Unstated);
    assert!(matches!(decide_for(&transfer, &owner, &yes(), &m, None, 2), Decision::Ask(p) if p.to == AskTo::OwnProof(person("owner1"))));
}

#[test]
fn a_policy_holders_loosening_of_a_row_lands_for_agent_and_human_alike() {
    let d = shipped_role_defaults();
    let send = Subject::Class(classes::OUTBOUND_SEND);
    let vault_row = |author: Author, mode: Mode| ModeRow {
        id: mode_row_id(&send, &Reach::Vault, &Whom::Role(roles::MEMBER), &author),
        about: send.clone(),
        at: Reach::Vault,
        whom: Whom::Role(roles::MEMBER),
        mode,
        author,
    };
    let agent = Changer {
        person: person("dep"),
        kind: PersonKind::Agent,
        is_owner: false,
        loosens_guard: false,
        policy_holder: true,
        parent_of: Vec::new(),
    };
    let human = Changer {
        person: person("human1"),
        kind: PersonKind::Human,
        ..agent.clone()
    };
    let by_agent = judge_row_change(&RowChange::Put(vault_row(Author::PolicyHolder(agent.person), Mode::NeverAsk)), None, &agent, &d);
    assert_eq!(by_agent, ChangeVerdict::Lands);
    let tighter = judge_row_change(&RowChange::Put(vault_row(Author::PolicyHolder(agent.person), Mode::AlwaysAsk)), None, &agent, &d);
    assert_eq!(tighter, ChangeVerdict::Lands, "tightening is free");
    let by_human = judge_row_change(&RowChange::Put(vault_row(Author::PolicyHolder(human.person), Mode::NeverAsk)), None, &human, &d);
    assert_eq!(by_human, ChangeVerdict::Lands);
    // One's own row: tightening lands, loosening is a proposal to a holder.
    let member1 = Changer {
        person: person("member1"),
        kind: PersonKind::Human,
        is_owner: false,
        loosens_guard: false,
        policy_holder: false,
        parent_of: Vec::new(),
    };
    let own = |mode| {
        let author = Author::Itself(member1.person);
        let whom = Whom::Person(member1.person);
        ModeRow { id: mode_row_id(&send, &Reach::Vault, &whom, &author), about: send.clone(), at: Reach::Vault, whom, mode, author }
    };
    assert_eq!(judge_row_change(&RowChange::Put(own(Mode::AlwaysAsk)), None, &member1, &d), ChangeVerdict::Lands);
    let looser = judge_row_change(&RowChange::Put(own(Mode::NeverAsk)), Some(&own(Mode::AlwaysAsk)), &member1, &d);
    assert!(matches!(looser, ChangeVerdict::Asks(r) if r.word == words::LOOSENING_OWN_ROW));
    // A row that lands is written by a batch that expects the row as it was read.
    let mut v = Vault::new();
    let row = own(Mode::AlwaysAsk);
    v.apply(write_row(&v.view(), &RowChange::Put(row.clone()), project_place("p1")).unwrap()).unwrap();
    assert_eq!(read_mode_rows(&v.view()).rows, vec![row.clone()]);
    v.apply(write_row(&v.view(), &RowChange::Clear(row.id), project_place("p1")).unwrap()).unwrap();
    assert!(read_mode_rows(&v.view()).rows.is_empty());
}

#[test]
fn with_two_owners_erase_waits_out_the_veto_window() {
    // The Owner's own erase (its confirm and its window) is in `second_pass`; here a Deputy's.
    let a = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    // A Deputy under an Owner's loosening row still waits out the window; without one it also asks.
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let bypassed = ModeInForce { bypassed_by: vec![ModeRowId(id("row"))], ..mode_in(Mode::NeverAsk) };
    let Decision::Ask(plan) = decide_for(&a, &deputy, &yes(), &bypassed, None, 2) else { panic!("waits") };
    assert_eq!((plan.to, plan.proof.answer.clone(), plan.proof.window_ms), (AskTo::OtherOwners, None, Some(7 * DAY_MS as u64)));
    let Decision::Ask(dep) = decide_for(&a, &deputy, &yes(), &mode_in(Mode::AlwaysAsk), None, 2) else { panic!("asks") };
    assert_eq!((dep.to, dep.proof.window_ms.is_some(), dep.proof.answer.is_some()), (AskTo::Ladder, true, true));
    let mut statutory = a.clone();
    statutory.statutory_request = true;
    assert_eq!(decide_for(&statutory, &deputy, &yes(), &bypassed, None, 2), Decision::Go(GoBasis::NeverAsk { bypassed_by: vec![ModeRowId(id("row"))] }));

    // The life of the window: silence at its end is the proof; an objection holds it.
    let mut v = Vault::new();
    let values = LadderValues {
        spawn_parent: None,
        companion_of: None,
        seats: None,
        pays: None,
        holders: Vec::new(),
        owners: vec![person("owner1"), person("owner2")],
        affected: Vec::new(),
        candidates: &BTreeMap::new(),
    };
    let ask_by = Asker { lineage: [person("owner1").0].into_iter().collect(), ..asker("dep") };
    let l = ladder(plan.to, &values, &a, &ask_by.never_answers(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), 1_000);
    assert_eq!(l.rungs[0].people, vec![person("owner2")], "the asker and its lineage are never on its own ladder");
    let mut short = plan.clone();
    short.proof.window_ms = Some(5_000);
    let ask = v.open(&short, &a, &ask_by, l, 0);
    assert_eq!(word(answer(&v.view(), &given(ask, "owner2", Reply::ApproveOnce), &live(), &here(1))), words::NO_ANSWER_WANTED);
    assert_eq!(word(object(&v.view(), ask, person("dep"), false, &here(1))), words::NOT_AN_OWNER);
    v.apply(object(&v.view(), ask, person("owner2"), true, &here(1)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::HeldByObjection);
    v.apply(on_due(&v.view(), ask, &here(5_000)).unwrap()).unwrap();
    assert_eq!((v.ask(ask).state, v.ask(ask).window_passed), (AskState::HeldByObjection, true), "the window passed under an objection: held");
    v.apply(end_objection(&v.view(), ask, &ObjectionEnd::TakenBack { by: person("owner2") }, &here(6_000)).unwrap()).unwrap();
    let after = v.ask(ask);
    assert_eq!(after.state, AskState::WindowPassed);
    assert_eq!(after.settlement.map(|s| (s.how, s.proof)), Some((SettledBy::Window, Some(ProofKind::DelayWindow))));
}

// ---------------------------------------------------------------------------------------------
// The ladder
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// The ask
// ---------------------------------------------------------------------------------------------

#[test]
fn ck_1_two_answers_at_once_one_lands() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    let moment = v.view();
    let by_holder1 = answer(&moment, &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(10)).unwrap();
    let by_holder2 = answer(&moment, &given(ask, "holder2", Reply::Deny), &live(), &here(10)).unwrap();
    assert!(by_holder1.settlement.is_some() && by_holder2.settlement.is_some());
    v.apply(by_holder1.batch).unwrap();
    assert_eq!(v.apply(by_holder2.batch).unwrap_err().word, core_rows::store::words::STALE);
    let row = v.ask(ask);
    assert_eq!(row.state, AskState::Answered);
    let s = row.settlement.expect("exactly one settlement");
    assert_eq!((s.reply, s.by), (Reply::ApproveOnce, vec![person("holder1")]));
    assert_eq!(v.settled_markers(), 1, "the settlement commits one marker for the Gate");
}

#[test]
fn ck_10_a_second_answer_changes_nothing() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    let first = answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(10)).unwrap();
    v.apply(first.batch).unwrap();
    let again = answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(20)).unwrap();
    assert!(again.batch.is_empty());
    assert_eq!(again.settlement, first.settlement, "the same answer sent again returns the first settlement");
    assert_eq!(word(answer(&v.view(), &given(ask, "holder2", Reply::Deny), &live(), &here(20))), words::ALREADY_SETTLED);
}

#[test]
fn ck_2_nobody_settles_their_own_ask() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let mut by = asker("ag");
    by.lineage.insert(person("holder1").0);
    let mut l = two_rungs();
    l.rungs[0].people.push(person("ag"));
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &by, l, 0);
    assert_eq!(word(answer(&v.view(), &given(ask, "ag", Reply::ApproveOnce), &live(), &here(1))), words::OWN_ASK);
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1))), words::OWN_ASK, "its lineage neither");
    assert!(answer(&v.view(), &given(ask, "holder2", Reply::ApproveOnce), &live(), &here(1)).is_ok());
}

#[test]
fn an_answer_by_someone_not_on_the_rung_is_refused() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    assert!(
        answer(&v.view(), &given(ask, "owner1", Reply::ApproveOnce), &live(), &here(1)).is_ok(),
        "owner1 answers early from the Owners rung"
    );
    assert_eq!(word(answer(&v.view(), &given(ask, "dan", Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG);
    let would_ask = AnswererNow { may_answer: false, live_holders: BTreeSet::new() };
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &would_ask, &here(1))), words::ANSWERER_WOULD_ASK);
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    assert!(answer(&v.view(), &given(ask, "owner1", Reply::ApproveOnce), &live(), &here(1_001)).is_ok(), "the rung was reached");
}

#[test]
fn a_rungs_wait_running_out_climbs_and_never_grants() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    let copy = ThisCopy { id: id("copy-a"), joined: true };
    let due_jobs = |v: &Vault, at: u64| core_schedule::due(&v.view(), Moment(at), &copy).into_iter().map(|d| d.key.job).collect::<Vec<_>>();
    assert!(due_jobs(&v, 999).is_empty());
    assert_eq!(due_jobs(&v, 1_000), vec![JOB_RUNG_WAIT]);
    assert!(on_due(&v.view(), ask, &here(999)).unwrap().is_empty(), "nothing before the wait ends");
    // The Gate's tick: what is due, its start, the ask it is about, the move, then the finish.
    let item = core_schedule::due(&v.view(), Moment(1_000), &copy).remove(0);
    v.apply(core_schedule::start(&v.view(), &item.key, Moment(1_000), &copy).unwrap()).unwrap();
    assert_eq!(ask_of_due(&v.view(), &item.key), Some(ask));
    let moved = on_due(&v.view(), ask, &here(1_000)).unwrap();
    v.apply(moved).unwrap();
    v.apply(core_schedule::finish(&v.view(), &item.key, Moment(1_000)).unwrap()).unwrap();
    assert_eq!(due_jobs(&v, 2_000), vec![JOB_RUNG_WAIT], "the next rung's wait is armed under its own key");
    let climbed = v.ask(ask);
    assert_eq!((climbed.state, climbed.rung, climbed.settlement.is_none()), (AskState::Open, 1, true));
    assert_eq!(v.settled_markers(), 0, "a climb owes the Gate nothing to resume");
    v.apply(on_due(&v.view(), ask, &here(2_000)).unwrap()).unwrap();
    let held = v.ask(ask);
    assert_eq!((held.state, held.settlement.is_none()), (AskState::Held, true), "the ladder used up holds");
    assert_eq!(v.settled_markers(), 0);
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(2_001))), words::NOT_A_GO);
    // An arm of agents only (Design's ruling of 24 Dec, 2b): with nothing set, the lead's rung
    // waits as a person rung does and the ask reaches the Owner, who sees it and may answer; set,
    // its length holds.
    an_agents_rung_climbs_to_the_owner_at(&Value::Absent, 1_000);
    an_agents_rung_climbs_to_the_owner_at(&Value::Int(50), 50);
}

#[test]
fn ck_3_silence_is_never_a_yes() {
    for (undo, mode, silence) in [
        (Undo::Unstated, Mode::AskWhenUnsure, Silence::Hold),
        (Undo::OneWay, Mode::AskWhenUnsure, Silence::Hold),
        (Undo::Undoable, Mode::AlwaysAsk, Silence::Hold),
        // A plan that says "go ahead" is not enough: the act must be undoable and asked only when unsure.
        (Undo::Undoable, Mode::AlwaysAsk, Silence::GoAheadWithUndo),
    ] {
        let mut v = Vault::new();
        let a = act(classes::DELETE_ITEMS, &[], undo);
        let one = Ladder { rungs: vec![two_rungs().rungs[0].clone()], skipped: Vec::new() };
        let ask = v.open(&ladder_plan(mode, silence), &a, &asker("ag"), one, 0);
        v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
        assert_eq!(v.ask(ask).state, AskState::Held, "{undo:?} {mode:?}");
        assert_eq!(v.settled_markers(), 0);
    }
    // The decision gives "hold" to anything but an undoable act asked when unsure.
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let a = act(classes::BILLING, &[], Undo::Unstated);
    assert!(matches!(decide_for(&a, &deputy, &yes(), &mode_in(Mode::AskWhenUnsure), None, 1), Decision::Ask(p) if p.silence == Silence::Hold));
}

#[test]
fn an_undoable_act_asked_when_unsure_goes_ahead_on_silence() {
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let a = act(classes::DELETE_ITEMS, &[], Undo::BackupOnly { days: 90 });
    let m = mode_in_force(&ModeRows::default(), &shipped_role_defaults(), &a, &deputy, &chain_of("p1", None));
    let Decision::Ask(plan) = decide_for(&a, &deputy, &yes(), &m, None, 1) else { panic!("unsure asks") };
    assert_eq!(plan.silence, Silence::GoAheadWithUndo);
    let mut v = Vault::new();
    let one = Ladder { rungs: vec![two_rungs().rungs[1].clone()], skipped: Vec::new() };
    let ask = v.open(&plan, &a, &asker("dep"), one, 0);
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    let row = v.ask(ask);
    assert_eq!(row.state, AskState::GoneAhead);
    assert_eq!(row.settlement.map(|s| (s.how, s.proof)), Some((SettledBy::Silence, None)));
    assert_eq!(v.settled_markers(), 1, "the Gate applies it with a receipt and its undo");
}

#[test]
fn ck_9_a_persons_own_data_has_one_rung_and_no_wait() {
    let owner1 = actor("owner1", PersonKind::Human, roles::OWNER);
    let mut a = act(Name::new("mail.mailbox.export"), &[], Undo::OneWay);
    a.own_data = Some(OwnData { about: person("person1"), standing_yes: false });
    let Decision::Ask(plan) = decide_for(&a, &owner1, &yes(), &mode_in(Mode::NeverAsk), Some(port::Sureness::Sure), 2) else {
        panic!("an Owner asks the person whose data it is")
    };
    assert_eq!(plan.to, AskTo::OwnData(person("person1")));
    let values = LadderValues {
        spawn_parent: None,
        companion_of: None,
        seats: None,
        pays: None,
        holders: vec![person("holder1")],
        owners: vec![person("owner1")],
        affected: Vec::new(),
        candidates: &BTreeMap::new(),
    };
    let ask_by = Asker { kind: PersonKind::Human, ..asker("owner1") };
    let l = ladder(plan.to, &values, &a, &ask_by.never_answers(), &ModeRows::default(), &shipped_role_defaults(), &chain_of("p1", None), 1_000);
    assert_eq!(l.rungs, vec![Rung { kind: RungKind::DataOwner, people: vec![person("person1")], waits_ms: None }]);
    let mut v = Vault::new();
    let with_cutoff = Asker { cutoff: Some(Moment(500)), ..ask_by.clone() };
    assert_eq!(word(open(&v.view(), &plan, &a, &with_cutoff, l.clone(), &here(0))), words::NO_CUTOFF_ON_OWN_DATA);
    let ask = v.open(&plan, &a, &ask_by, l, 0);
    let copy = ThisCopy { id: id("copy-a"), joined: true };
    assert!(core_schedule::due(&v.view(), Moment(u64::MAX), &copy).is_empty(), "no wait runs out on them");
    assert_eq!(word(give_more_time(&v.view(), ask, person("person1"), Moment(9), &here(1))), words::NO_WAIT_TO_EXTEND);
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG);
    assert!(answer(&v.view(), &given(ask, "person1", Reply::ApproveOnce), &live(), &here(1)).unwrap().settlement.is_some());
    // The person themselves, or their standing yes, goes.
    let person1 = actor("person1", PersonKind::Human, roles::MEMBER);
    let mut own = a.clone();
    own.own_data = Some(OwnData { about: person("person1"), standing_yes: false });
    assert_eq!(decide_for(&own, &person1, &yes(), &mode_in(Mode::AlwaysAsk), None, 1), Decision::Go(GoBasis::ItsOwnData));
}

/// CK20: bind and spend expect the ask as it was read: a second spend from the same read is refused as stale.
#[test]
fn ck_5_a_go_is_spent_once_by_the_gate() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    assert_eq!(word(spend(&v.view(), ask, id("held-2"), a.effect, &here(2))), words::OTHER_ACT);
    let moment = v.view();
    let first = spend(&moment, ask, a.held_act, a.effect, &here(2)).unwrap();
    let second = spend(&moment, ask, a.held_act, a.effect, &here(2)).unwrap();
    v.apply(first).unwrap();
    assert_eq!(v.apply(second).unwrap_err().word, core_rows::store::words::STALE, "two spends from one moment: one lands");
    assert_eq!(v.ask(ask).state, AskState::Spent);
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(3))), words::ALREADY_SPENT);

    // The effect that leaves the Store: bound first, then spent only by that act.
    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "holder2", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    v.apply(bind(&v.view(), ask, a.held_act, a.effect, &here(2)).unwrap()).unwrap();
    assert_eq!(word(bind(&v.view(), ask, a.held_act, a.effect, &here(3))), core_base::register::WORD_NO_SUCH_MOVE);
    v.apply(spend(&v.view(), ask, a.held_act, a.effect, &here(4)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).bound_to, Some(a.held_act));

    // A deny holds nothing to spend.
    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::Deny), &live(), &here(1)).unwrap().batch).unwrap();
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(2))), words::NOT_A_GO);
}

/// `checkin.withdraw` at a caller's word: the asker withdraws its own ask; a caller who is not an Owner is refused on
/// another person's ask, and the ask still waits; an Owner withdraws anyone's.
#[test]
fn a_caller_who_is_not_an_owner_withdraws_only_an_ask_of_its_own() {
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let why = WithdrawReason::RunCancelled;
    let mut v = Vault::new();
    let plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    let ask = v.open(&plan, &a, &asker("ag"), two_rungs(), 0);
    assert_eq!(
        word(withdraw_as(&v.view(), ask, why, Some(person("other")), false, &here(1))),
        words::NOT_OWN_ASK
    );
    assert_eq!(
        word(withdraw_as(&v.view(), ask, why, None, false, &here(1))),
        words::NOT_OWN_ASK,
        "a caller that is no person"
    );
    assert_eq!(v.ask(ask).state, AskState::Open, "the ask still waits");
    let own = withdraw_as(&v.view(), ask, why, Some(person("ag")), false, &here(2)).unwrap();
    v.apply(own).unwrap();
    assert_eq!(
        (v.ask(ask).state, v.ask(ask).closed),
        (AskState::Withdrawn, Some(words::WITHDRAWN_RUN_CANCELLED))
    );
    // An Owner withdraws an ask another person made.
    let mut v = Vault::new();
    let ask = v.open(&plan, &a, &asker("ag"), two_rungs(), 0);
    let by_owner = withdraw_as(&v.view(), ask, why, Some(person("owner")), true, &here(1)).unwrap();
    v.apply(by_owner).unwrap();
    assert_eq!(v.ask(ask).state, AskState::Withdrawn);
    let missing = AskId(id("no ask"));
    assert_eq!(
        word(withdraw_as(&v.view(), missing, why, Some(person("ag")), false, &here(2))),
        words::NO_SUCH_ASK
    );
}

#[test]
fn ck_12_a_withdrawn_ask_allows_nothing() {
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    v.apply(withdraw(&v.view(), ask, WithdrawReason::RunCancelled, &here(2)).unwrap()).unwrap();
    let row = v.ask(ask);
    assert_eq!((row.state, row.closed), (AskState::Withdrawn, Some(words::WITHDRAWN_RUN_CANCELLED)));
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(3))), words::CLOSED, "the landed go is void");
    assert_eq!(word(answer(&v.view(), &given(ask, "holder2", Reply::ApproveOnce), &live(), &here(3))), words::ALREADY_SETTLED);

    // A go already bound is not withdrawn: the effect may have left.
    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    v.apply(bind(&v.view(), ask, a.held_act, a.effect, &here(2)).unwrap()).unwrap();
    assert_eq!(word(withdraw(&v.view(), ask, WithdrawReason::PackOff, &here(3))), words::GO_BOUND);

    // Let go at the cutoff, which is looked at before the end of the rung at the same moment.
    let mut v = Vault::new();
    let cut = Asker { cutoff: Some(Moment(1_000)), ..asker("ag") };
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &cut, two_rungs(), 0);
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::LetGo);
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1_001))), words::CLOSED);
}

#[test]
fn a_new_ask_for_the_same_slot_replaces_the_old() {
    let mut v = Vault::new();
    let slot = Asker { slot: Some(id("slot")), ..asker("ag") };
    let first = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let old = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &first, &slot, two_rungs(), 0);
    let mut second = first.clone();
    second.held_act = id("held-2");
    second.effect = id("effect-2");
    let new = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &second, &slot, two_rungs(), 10);
    assert_eq!((v.ask(old).state, v.ask(new).state), (AskState::Replaced, AskState::Open));
    assert_eq!(word(spend(&v.view(), old, first.held_act, first.effect, &here(11))), words::CLOSED);
    let copy = ThisCopy { id: id("copy-a"), joined: true };
    assert_eq!(core_schedule::due(&v.view(), Moment(5_000), &copy).len(), 1, "the old ask's wait was disarmed");
}

#[test]
fn ck_11_an_ask_is_decided_on_its_one_machine() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    let elsewhere = here_on("machine-b", 5);
    let holder1 = given(ask, "holder1", Reply::ApproveOnce);
    assert_eq!(word(answer(&v.view(), &holder1, &live(), &elsewhere)), words::WRONG_MACHINE);
    assert_eq!(word(on_due(&v.view(), ask, &here_on("machine-b", 1_000))), words::WRONG_MACHINE);
    // On the other machine the answer is written as data that travels to the deciding machine.
    let mut b = Vault::new();
    b.apply(pass_answer_on(&holder1, id("machine-b"), a.place)).unwrap();
    let carried = answers_passed_on(&b.view());
    assert_eq!(carried.len(), 1);
    // There it is judged again, and its row goes in the same batch.
    let (key, passed) = &carried[0];
    let landed = answer(&v.view(), passed, &live(), &here(6)).unwrap();
    v.apply(landed.batch.delete(key.clone())).unwrap();
    assert_eq!(v.ask(ask).state, AskState::Answered);
}

#[test]
fn a_models_judgement_is_never_proof() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    let mut by_model = given(ask, "holder1", Reply::ApproveOnce);
    by_model.proof = ProofKind::ModelJudgement;
    assert_eq!(word(answer(&v.view(), &by_model, &live(), &here(1))), words::MODEL_IS_NO_PROOF);
    let mut weak_key = given(ask, "holder1", Reply::ApproveOnce);
    weak_key.proof = ProofKind::HolderKey;
    weak_key.strength = Strength::LimitedKey;
    assert_eq!(word(answer(&v.view(), &weak_key, &live(), &here(1))), words::PROOF_NOT_ACCEPTED);
    // A class that names the model among its answer proofs still asks for a person's proof.
    let mut decl = act_classes().into_iter().find(|c| c.class == classes::BILLING).unwrap();
    decl.answer_proofs = [ProofKind::ModelJudgement].into_iter().collect();
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let b = act(classes::BILLING, &[], Undo::Unstated);
    let m = mode_in(Mode::AlwaysAsk);
    let input = DecideIn {
        act: &b,
        actor: &deputy,
        power: &yes(),
        mode: &m,
        class: Some(&decl),
        standing: None,
        model: None,
        live_owners: 1,
        veto_window_ms: 1,
        quorum_holders: None,
    };
    let Decision::Ask(plan) = decide(&input) else { panic!("asks") };
    assert_eq!(plan.proof.answer, Some(hk()));
}

#[test]
fn stop_asking_writes_a_rung_0_row() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::StopAsking), &live(), &here(1)).unwrap().batch).unwrap();
    let rows = read_mode_rows(&v.view());
    let agent = Actor { person: person("ag"), kind: PersonKind::Agent, role: Some(roles::MEMBER), is_owner: false };
    let chain = chain_of("p1", None);
    let standing = standing_row(&rows, &a, &agent, &chain).expect("rung 0 covers this act now");
    let m = mode_in_force(&rows, &shipped_role_defaults(), &a, &agent, &chain);
    assert_eq!(m.mode, Mode::AlwaysAsk, "the standing row is no mode");
    let classes = act_classes();
    let class = classes.iter().find(|c| c.class == a.class);
    let input = DecideIn {
        act: &a,
        actor: &agent,
        power: &yes(),
        mode: &m,
        class,
        standing: Some(standing),
        model: None,
        live_owners: 1,
        veto_window_ms: 1,
        quorum_holders: None,
    };
    assert_eq!(decide(&input), Decision::Go(GoBasis::StandingRow(standing)));
    // No stop-asking reaches a guarded act.
    let mut v = Vault::new();
    let g = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &g, &asker("ag"), two_rungs(), 0);
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::StopAsking), &live(), &here(1))), words::FLOOR_NOT_LOOSENED);
}

// Guards against a stop-asking row letting a guarded act go with no ask.
#[test]
fn a_standing_row_never_covers_a_guarded_act() {
    let about = Subject::Class(classes::REVERSIBLE_WORK);
    let at = Reach::At(project_place("p1"));
    let whom = Whom::Everyone;
    let author = Author::StopAsking(person("holder1"));
    let row = ModeRow { id: mode_row_id(&about, &at, &whom, &author), about, at, whom, mode: Mode::NeverAsk, author };
    let rows = ModeRows { rows: vec![row.clone()], unreadable: 0 };
    let agent = actor("ag", PersonKind::Agent, roles::MEMBER);
    let chain = chain_of("p1", None);
    let plain = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    assert_eq!(standing_row(&rows, &plain, &agent, &chain), Some(row.id), "the standing row covers this unguarded act");
    // The same act now reaches a guarded effect, as after a pack upgrade binds a new effect to it.
    let guarded = act(classes::REVERSIBLE_WORK, &[effects::ERASE], Undo::Undoable);
    assert_eq!(standing_row(&rows, &guarded, &agent, &chain), None, "a standing row covers no guarded act");
    let declared = act_classes();
    let class = declared.iter().find(|c| c.class == guarded.class);
    let m = mode_in(Mode::AlwaysAsk);
    let standing = standing_row(&rows, &guarded, &agent, &chain);
    let input = DecideIn {
        act: &guarded,
        actor: &agent,
        power: &yes(),
        mode: &m,
        class,
        standing,
        model: None,
        live_owners: 1,
        veto_window_ms: 1,
        quorum_holders: None,
    };
    assert!(matches!(decide_with_guards(&input, &Guards::default()), Decision::Ask(_)), "a guarded act under a standing row still asks");
}

#[test]
fn a_go_inside_its_window_waits_for_the_window_and_stops_the_climb() {
    let mut v = Vault::new();
    let a = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let mut plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    plan.proof.window_ms = Some(5_000);
    let ask = v.open(&plan, &a, &asker("dep"), two_rungs(), 0);
    let early = answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(10)).unwrap();
    assert!(early.settlement.is_none(), "the window has not passed");
    v.apply(early.batch).unwrap();
    assert!(on_due(&v.view(), ask, &here(1_000)).unwrap().is_empty(), "the go landed: the ladder does not climb");
    assert_eq!(v.ask(ask).rung, 0);
    v.apply(on_due(&v.view(), ask, &here(5_000)).unwrap()).unwrap();
    let passed = v.ask(ask);
    assert_eq!(passed.state, AskState::WindowPassed);
    assert_eq!(passed.settlement.map(|s| s.by), Some(vec![person("holder1")]));
    v.apply(spend(&v.view(), ask, a.held_act, a.effect, &here(5_001)).unwrap()).unwrap();
    // A deny inside the window settles at once.
    let mut v = Vault::new();
    let ask = v.open(&plan, &a, &asker("dep"), two_rungs(), 0);
    let no = answer(&v.view(), &given(ask, "holder2", Reply::Deny), &live(), &here(10)).unwrap();
    assert_eq!(no.settlement.map(|s| s.reply), Some(Reply::Deny));
}

#[test]
fn the_empty_notifier_sends_nothing_and_the_host_lists_the_open_asks() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    let n = notice(&v.view(), ask).expect("a notice is owed");
    assert_eq!((n.to.clone(), n.held), (vec![person("holder1"), person("holder2")], false));
    assert_eq!(port::Notifier::send(&port::NoNotifier, &n), port::Delivery::NotSent);
    assert_eq!(v.store.markers(&WORK_NOTICE).len(), 1);
    assert_eq!(open_asks(&v.view(), person("holder2")).len(), 1);
    assert_eq!(
        open_asks(&v.view(), person("owner1"))
            .iter()
            .map(|a| (a.id, a.reached))
            .collect::<Vec<_>>(),
        vec![(ask, false)],
        "owner1 sees the ask early, marked not reached"
    );
    v.apply(give_more_time(&v.view(), ask, person("holder2"), Moment(5_000), &here(10)).unwrap()).unwrap();
    assert_eq!(word(give_more_time(&v.view(), ask, person("holder2"), Moment(4_000), &here(11))), words::SHORTER_WAIT);
    assert!(on_due(&v.view(), ask, &here(1_000)).unwrap().is_empty(), "the rung waits until the time it was given");
    v.apply(on_due(&v.view(), ask, &here(5_000)).unwrap()).unwrap();
    assert_eq!(open_asks(&v.view(), person("owner1")).len(), 1);
}

/// Card T13 ("A job under the pack's Grant does reversible work with no ask, and tells"; ruling B50): the standing
/// Grant is the default mode of a pack's reversible work and nothing more. Without it a pack has no default; with
/// it reversible work goes on a basis of its own, also when its verb names no way back (as a Member's does); a
/// send, a verb that declares its work one-way, and a guarded effect ask as before; and a policy holder's row at the
/// vault takes the default's place, either way.
#[test]
fn t13_a_packs_standing_grant_is_the_default_of_its_reversible_work_and_a_row_still_decides() {
    let pack = Actor { person: person("pack1"), kind: PersonKind::Agent, role: None, is_owner: false };
    let (owner, chain, d, none) = (person("owner1"), chain_of("p1", None), shipped_role_defaults(), ModeRows::default());
    let work = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    let start = mode_in_force_by_row_or_role(&none, &d, &work, &pack, &chain).start;
    assert_eq!(start, Start::NoDefault, "no standing Grant handed in: no default");
    let m = mode_in_force_under_standing_grant(&none, &d, &work, &pack, &chain);
    assert_eq!((m.mode, m.start.clone()), (Mode::NeverAsk, Start::StandingGrant));
    assert_eq!(decide_for(&work, &pack, &yes(), &m, None, 1), Decision::Go(GoBasis::StandingGrant));
    for covered in [Undo::Unstated, Undo::BackupOnly { days: 90 }] {
        let silent = act(classes::REVERSIBLE_WORK, &[], covered);
        let m = mode_in_force_under_standing_grant(&none, &d, &silent, &pack, &chain);
        assert_eq!(decide_for(&silent, &pack, &yes(), &m, None, 1), Decision::Go(GoBasis::StandingGrant), "{covered:?}");
    }
    let others = [
        act(classes::OUTBOUND_SEND, &[], Undo::Undoable),
        act(classes::REVERSIBLE_WORK, &[], Undo::OneWay),
        act(classes::REVERSIBLE_WORK, &[], Undo::OneWayOnceSent),
        act(classes::REVERSIBLE_WORK, &[effects::ERASE], Undo::Undoable),
    ];
    for other in others {
        let m = mode_in_force_under_standing_grant(&none, &d, &other, &pack, &chain);
        assert_eq!(m.mode, Mode::AlwaysAsk, "{other:?}");
        assert!(matches!(decide_for(&other, &pack, &yes(), &m, None, 1), Decision::Ask(_)), "{other:?}");
    }
    let row = |mode: Mode, whom: Whom| {
        let (about, author) = (Subject::Class(classes::REVERSIBLE_WORK), Author::PolicyHolder(owner));
        ModeRow { id: mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode, author }
    };
    for whom in [Whom::Person(pack.person), Whom::Everyone] {
        let rows = ModeRows { rows: vec![row(Mode::AlwaysAsk, whom)], unreadable: 0 };
        let m = mode_in_force_under_standing_grant(&rows, &d, &work, &pack, &chain);
        assert_eq!((m.mode, matches!(m.start, Start::VaultRow(_))), (Mode::AlwaysAsk, true), "the Owner's row holds the work");
        assert!(matches!(decide_for(&work, &pack, &yes(), &m, None, 1), Decision::Ask(_)));
    }
    let never = row(Mode::NeverAsk, Whom::Person(pack.person));
    let m = mode_in_force_under_standing_grant(&ModeRows { rows: vec![never.clone()], unreadable: 0 }, &d, &work, &pack, &chain);
    assert_eq!(decide_for(&work, &pack, &yes(), &m, None, 1), Decision::Go(GoBasis::NeverAskByRow(vec![never.id])), "the row is the reason and is named, not the default");
}


#[test]
fn an_owners_open_asks_hold_every_ask_he_may_answer_and_say_whether_it_reached_him() {
    let mut v = Vault::new();
    v.handle.keep_index(ASKS_BY_PERSON);
    let mut unindexed = Vault::new();

    let a1 = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask1 = v.open(
        &ladder_plan(Mode::AlwaysAsk, Silence::Hold),
        &a1,
        &asker("ag"),
        two_rungs(),
        0,
    );
    unindexed.open(
        &ladder_plan(Mode::AlwaysAsk, Silence::Hold),
        &a1,
        &asker("ag"),
        two_rungs(),
        0,
    );

    // Ask 2: Owner stands on Lead behind Grantor (Owners rung skipped by `seen`).
    let a2 = Act {
        held_act: id("held-lead"),
        effect: id("effect-lead"),
        ..a1.clone()
    };
    let lead_ladder = Ladder {
        rungs: vec![
            Rung {
                kind: RungKind::Grantor,
                people: vec![person("grantor")],
                waits_ms: Some(1_000),
            },
            Rung {
                kind: RungKind::Lead,
                people: vec![person("owner1")],
                waits_ms: Some(1_000),
            },
        ],
        skipped: vec![RungKind::Owners],
    };
    let ask2 = v.open(
        &ladder_plan(Mode::AlwaysAsk, Silence::Hold),
        &a2,
        &asker("ag"),
        lead_ladder.clone(),
        0,
    );
    unindexed.open(
        &ladder_plan(Mode::AlwaysAsk, Silence::Hold),
        &a2,
        &asker("ag"),
        lead_ladder,
        0,
    );

    // Ask 3: Payer rung ahead -> Owner must NOT see it.
    let a3 = Act {
        held_act: id("held-payer"),
        effect: id("effect-payer"),
        ..a1.clone()
    };
    let payer_ladder = Ladder {
        rungs: vec![
            Rung {
                kind: RungKind::Payer,
                people: vec![person("payer")],
                waits_ms: None,
            },
            Rung {
                kind: RungKind::Owners,
                people: vec![person("owner1")],
                waits_ms: Some(1_000),
            },
        ],
        skipped: Vec::new(),
    };
    v.open(
        &ladder_plan(Mode::AlwaysAsk, Silence::Hold),
        &a3,
        &asker("ag"),
        payer_ladder.clone(),
        0,
    );
    unindexed.open(
        &ladder_plan(Mode::AlwaysAsk, Silence::Hold),
        &a3,
        &asker("ag"),
        payer_ladder,
        0,
    );

    // Ask 4: OwnData -> Owner must NOT see it.
    let mut a4 = Act {
        held_act: id("held-own-data"),
        effect: id("effect-own-data"),
        ..a1.clone()
    };
    a4.own_data = Some(OwnData {
        about: person("person1"),
        standing_yes: false,
    });
    let own_data_plan = AskPlan {
        to: AskTo::OwnData(person("person1")),
        ..ladder_plan(Mode::AlwaysAsk, Silence::Hold)
    };
    let own_data_ladder = Ladder {
        rungs: vec![Rung {
            kind: RungKind::DataOwner,
            people: vec![person("person1")],
            waits_ms: None,
        }],
        skipped: Vec::new(),
    };
    v.open(
        &own_data_plan,
        &a4,
        &asker("ag"),
        own_data_ladder.clone(),
        0,
    );
    unindexed.open(&own_data_plan, &a4, &asker("ag"), own_data_ladder, 0);

    // Indexed and scan views agree for every caller and both live-Owner verdicts.
    for (who, is_owner) in [
        ("owner1", true),
        ("owner1", false),
        ("holder1", false),
        ("grantor", false),
        ("payer", false),
        ("dan", false),
    ] {
        assert_eq!(
            open_asks_for(&v.view(), person(who), is_owner),
            open_asks_for(&unindexed.view(), person(who), is_owner),
            "index matches scan for {who} (is_owner={is_owner})"
        );
    }

    // Live Owner sees ask1 (Owners rung) and ask2 (Lead rung), both marked not yet reached, with rung & rung_ends.
    let owner_list = open_asks_for(&v.view(), person("owner1"), true);
    let mut summary: Vec<(AskId, bool, u32, bool)> = owner_list
        .iter()
        .map(|a| (a.id, a.reached, a.rung, a.rung_ends.is_some()))
        .collect();
    summary.sort_by_key(|(id, _, _, _)| id.0);
    let mut expected = vec![(ask1, false, 0, true), (ask2, false, 0, true)];
    expected.sort_by_key(|(id, _, _, _)| id.0);
    assert_eq!(summary, expected);

    // Demoted ex-Owner (is_owner = false) sees neither unreached ask.
    assert!(open_asks_for(&v.view(), person("owner1"), false).is_empty());

    // Reached rungs see only their own ask, marked reached = true.
    let h1 = open_asks_for(&v.view(), person("holder1"), false);
    assert_eq!(
        h1.iter().map(|a| (a.id, a.reached)).collect::<Vec<_>>(),
        vec![(ask1, true)]
    );
    let g = open_asks_for(&v.view(), person("grantor"), false);
    assert_eq!(
        g.iter().map(|a| (a.id, a.reached)).collect::<Vec<_>>(),
        vec![(ask2, true)]
    );

    // Once ask1 climbs to rung 1, owner1 sees ask1 as reached = true while ask2 stays reached = false.
    v.apply(on_due(&v.view(), ask1, &here(1_000)).unwrap())
        .unwrap();
    let after_climb: BTreeMap<AskId, bool> = open_asks_for(&v.view(), person("owner1"), true)
        .into_iter()
        .map(|a| (a.id, a.reached))
        .collect();
    assert_eq!(after_climb.get(&ask1), Some(&true));
    assert_eq!(after_climb.get(&ask2), Some(&false));
}

#[test]
fn a_person_on_no_rung_or_on_a_later_rung_not_the_owners_is_refused_as_today() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let mut plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    plan.proof.answer = Some([ProofKind::ConfirmByHand].into_iter().collect());
    let l = Ladder {
        rungs: vec![
            Rung {
                kind: RungKind::Grantor,
                people: vec![person("grantor")],
                waits_ms: Some(1_000),
            },
            Rung {
                kind: RungKind::Holders,
                people: vec![person("holder1")],
                waits_ms: Some(1_000),
            },
            Rung {
                kind: RungKind::Owners,
                people: vec![person("owner1")],
                waits_ms: Some(1_000),
            },
        ],
        skipped: Vec::new(),
    };
    let ask = v.open(&plan, &a, &asker("ag"), l, 0);

    // Outsider on no rung is refused (even if marked Owner: not on the ask's ladder).
    assert_eq!(
        word(answer(
            &v.view(),
            &given(ask, "dan", Reply::ApproveOnce),
            &live(),
            &here(1)
        )),
        words::NOT_ON_RUNG
    );
    assert_eq!(
        word(answer_for(
            &v.view(),
            &given(ask, "dan", Reply::ApproveOnce),
            &live(),
            true,
            &here(1)
        )),
        words::NOT_ON_RUNG
    );

    // Non-Owner on a later rung (Holders, not reached) is refused and sees nothing.
    assert_eq!(
        word(answer(
            &v.view(),
            &given(ask, "holder1", Reply::ApproveOnce),
            &live(),
            &here(1)
        )),
        words::NOT_ON_RUNG
    );
    assert_eq!(
        word(answer_for(
            &v.view(),
            &given(ask, "holder1", Reply::ApproveOnce),
            &live(),
            false,
            &here(1)
        )),
        words::NOT_ON_RUNG
    );
    assert!(open_asks(&v.view(), person("holder1")).is_empty());

    // Early Owner still obeys every answer_with check: proof, may_answer, exact effect.
    let key_proof = AnswerGiven {
        proof: ProofKind::HolderKey,
        ..given(ask, "owner1", Reply::ApproveOnce)
    };
    assert_eq!(
        word(answer_for(&v.view(), &key_proof, &live(), true, &here(1))),
        words::PROOF_NOT_ACCEPTED
    );
    let would_ask = AnswererNow {
        may_answer: false,
        live_holders: BTreeSet::new(),
    };
    assert_eq!(
        word(answer_for(
            &v.view(),
            &given(ask, "owner1", Reply::ApproveOnce),
            &would_ask,
            true,
            &here(1)
        )),
        words::ANSWERER_WOULD_ASK
    );
    let wrong_effect = AnswerGiven {
        effect: id("other-effect"),
        ..given(ask, "owner1", Reply::ApproveOnce)
    };
    assert_eq!(
        word(answer_for(
            &v.view(),
            &wrong_effect,
            &live(),
            true,
            &here(1)
        )),
        words::OTHER_EFFECT
    );

    // Quorum is still counted when an Owner votes early.
    let mut q_plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    q_plan.proof.quorum = Some(2);
    let qa = Act {
        held_act: id("held-q"),
        effect: id("effect-q"),
        ..a
    };
    let q_ask = v.open(&q_plan, &qa, &asker("ag"), two_rungs(), 0);
    let live_both = AnswererNow {
        may_answer: true,
        live_holders: [person("holder1"), person("owner1")].into_iter().collect(),
    };
    let q_given = |by: &str| AnswerGiven {
        effect: qa.effect,
        ..given(q_ask, by, Reply::ApproveOnce)
    };
    let first = answer_for(&v.view(), &q_given("owner1"), &live_both, true, &here(1)).unwrap();
    assert!(
        first.settlement.is_none(),
        "one early Owner vote does not bypass a quorum of 2"
    );
    v.apply(first.batch).unwrap();
    let second = answer_for(&v.view(), &q_given("holder1"), &live_both, false, &here(2)).unwrap();
    assert!(second.settlement.is_some());
}

#[test]
fn on_a_payers_waiting_rung_an_owner_who_is_not_the_payer_is_refused() {
    let mut v = Vault::new();
    let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::OneWay);

    // 1. AskTo::Payer stays payer-only.
    let payer_only_plan = ask_the_payer(person("payer"), None);
    let payer_only_ladder = Ladder {
        rungs: vec![Rung {
            kind: RungKind::Payer,
            people: vec![person("payer")],
            waits_ms: None,
        }],
        skipped: Vec::new(),
    };
    let ask_payer_only = v.open(&payer_only_plan, &a, &asker("ag"), payer_only_ladder, 0);
    assert_eq!(
        word(answer_for(
            &v.view(),
            &given(ask_payer_only, "owner1", Reply::ApproveOnce),
            &live(),
            true,
            &here(1)
        )),
        words::NOT_ON_RUNG
    );
    assert!(open_asks_for(&v.view(), person("owner1"), true).is_empty());

    // 2. AskTo::Ladder starting with Payer -> Grantor -> Owners: blocked while Payer waits, open after Payer says yes.
    let a2 = Act {
        held_act: id("held-pay-2"),
        effect: id("effect-pay-2"),
        ..a.clone()
    };
    let l2 = Ladder {
        rungs: vec![
            Rung {
                kind: RungKind::Payer,
                people: vec![person("payer")],
                waits_ms: None,
            },
            Rung {
                kind: RungKind::Grantor,
                people: vec![person("grantor")],
                waits_ms: Some(1_000),
            },
            Rung {
                kind: RungKind::Owners,
                people: vec![person("owner1")],
                waits_ms: Some(1_000),
            },
        ],
        skipped: Vec::new(),
    };
    let ask2 = v.open(
        &ladder_plan(Mode::AlwaysAsk, Silence::Hold),
        &a2,
        &asker("ag"),
        l2,
        0,
    );
    let g2 = |by: &str| AnswerGiven {
        effect: a2.effect,
        ..given(ask2, by, Reply::ApproveOnce)
    };
    assert_eq!(
        word(answer_for(
            &v.view(),
            &g2("owner1"),
            &live(),
            true,
            &here(1)
        )),
        words::NOT_ON_RUNG
    );
    assert!(open_asks_for(&v.view(), person("owner1"), true).is_empty());

    // Once the payer says yes, the ask climbs to Grantor and the Owner can now see and answer early.
    let payer_now = AnswererNow {
        may_answer: false,
        live_holders: BTreeSet::new(),
    };
    let paid = answer_for(&v.view(), &g2("payer"), &payer_now, false, &here(2)).unwrap();
    assert!(paid.settlement.is_none());
    v.apply(paid.batch).unwrap();
    assert_eq!(
        open_asks_for(&v.view(), person("owner1"), true)
            .iter()
            .map(|o| (o.id, o.reached))
            .collect::<Vec<_>>(),
        vec![(ask2, false)]
    );
    let settled = answer_for(&v.view(), &g2("owner1"), &live(), true, &here(3)).unwrap();
    assert!(settled.settlement.is_some());
    v.apply(settled.batch).unwrap();
    let rec = receipt_of(&v.ask(ask2));
    assert_eq!((rec.reached, rec.answered_on), (1, vec![RungKind::Owners]));

    // 3. Custom ladder with an unanswered Payer rung ahead of the current rung: still blocked.
    let a3 = Act {
        held_act: id("held-pay-3"),
        effect: id("effect-pay-3"),
        ..a
    };
    let l3 = Ladder {
        rungs: vec![
            Rung {
                kind: RungKind::Grantor,
                people: vec![person("grantor")],
                waits_ms: Some(1_000),
            },
            Rung {
                kind: RungKind::Payer,
                people: vec![person("payer")],
                waits_ms: None,
            },
            Rung {
                kind: RungKind::Owners,
                people: vec![person("owner1")],
                waits_ms: Some(1_000),
            },
        ],
        skipped: Vec::new(),
    };
    let ask3 = v.open(
        &ladder_plan(Mode::AlwaysAsk, Silence::Hold),
        &a3,
        &asker("ag"),
        l3,
        0,
    );
    let g3 = |by: &str| AnswerGiven {
        effect: a3.effect,
        ..given(ask3, by, Reply::ApproveOnce)
    };
    assert_eq!(
        word(answer_for(
            &v.view(),
            &g3("owner1"),
            &live(),
            true,
            &here(1)
        )),
        words::NOT_ON_RUNG
    );
    assert!(open_asks_for(&v.view(), person("owner1"), true).is_empty());
}

#[test]
fn an_act_on_an_owners_own_proof_and_an_owners_own_ask_are_as_today() {
    let mut v = Vault::new();

    // 1. OwnProof: only the acting Owner may confirm; another Owner is refused NOT_ON_RUNG (may only object).
    let erase = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let owner1 = actor("owner1", PersonKind::Human, roles::OWNER);
    let Decision::Ask(own_plan) =
        decide_for(&erase, &owner1, &yes(), &mode_in(Mode::NeverAsk), None, 2)
    else {
        panic!("two-Owner erase asks OwnProof");
    };
    assert_eq!(own_plan.to, AskTo::OwnProof(person("owner1")));
    let none = BTreeMap::new();
    let values = LadderValues {
        spawn_parent: None,
        companion_of: None,
        seats: None,
        pays: None,
        holders: Vec::new(),
        owners: vec![person("owner1"), person("owner2")],
        affected: Vec::new(),
        candidates: &none,
    };
    let by_owner1 = Asker {
        kind: PersonKind::Human,
        ..asker("owner1")
    };
    let own_ladder = ladder(
        own_plan.to,
        &values,
        &erase,
        &by_owner1.never_answers(),
        &ModeRows::default(),
        &shipped_role_defaults(),
        &chain_of("p1", None),
        1_000,
    );
    let own_ask = v.open(&own_plan, &erase, &by_owner1, own_ladder, 0);
    assert_eq!(
        word(answer_for(
            &v.view(),
            &given(own_ask, "owner2", Reply::ApproveOnce),
            &live(),
            true,
            &here(1)
        )),
        words::NOT_ON_RUNG
    );
    let owner2_seen = open_asks_for(&v.view(), person("owner2"), true);
    assert_eq!(owner2_seen.len(), 1);
    assert!(owner2_seen[0].may_object);
    assert!(
        answer_for(
            &v.view(),
            &given(own_ask, "owner1", Reply::ApproveOnce),
            &live(),
            true,
            &here(1)
        )
        .is_ok()
    );

    // 2. Owner's own ask (CK-2): owner1 is refused OWN_ASK even when standing on a later rung, and sees nothing.
    let send = Act {
        held_act: id("held-own-ask"),
        effect: id("effect-own-ask"),
        ..act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent)
    };
    let ask_own = v.open(
        &ladder_plan(Mode::AlwaysAsk, Silence::Hold),
        &send,
        &by_owner1,
        two_rungs(),
        0,
    );
    let own_given = AnswerGiven {
        effect: send.effect,
        ..given(ask_own, "owner1", Reply::ApproveOnce)
    };
    assert_eq!(
        word(answer_for(&v.view(), &own_given, &live(), true, &here(1))),
        words::OWN_ASK
    );
    assert!(
        open_asks_for(&v.view(), person("owner1"), true)
            .iter()
            .all(|o| o.id != ask_own)
    );

    // 3. Non-Ladder asks (OwnData, Affected, OtherOwners) do not widen to an Owner.
    let mut own_data_act = Act {
        held_act: id("held-od"),
        effect: id("effect-od"),
        ..send.clone()
    };
    own_data_act.own_data = Some(OwnData {
        about: person("member1"),
        standing_yes: false,
    });
    let od_plan = AskPlan {
        to: AskTo::OwnData(person("member1")),
        ..ladder_plan(Mode::AlwaysAsk, Silence::Hold)
    };
    let od_ladder = Ladder {
        rungs: vec![
            Rung {
                kind: RungKind::DataOwner,
                people: vec![person("member1")],
                waits_ms: None,
            },
            Rung {
                kind: RungKind::Owners,
                people: vec![person("owner1")],
                waits_ms: None,
            },
        ],
        skipped: Vec::new(),
    };
    let od_ask = v.open(&od_plan, &own_data_act, &asker("ag"), od_ladder, 0);
    let od_given = AnswerGiven {
        effect: own_data_act.effect,
        ..given(od_ask, "owner1", Reply::ApproveOnce)
    };
    assert_eq!(
        word(answer_for(&v.view(), &od_given, &live(), true, &here(1))),
        words::NOT_ON_RUNG
    );

    let aff_act = Act {
        held_act: id("held-aff"),
        effect: id("effect-aff"),
        ..send
    };
    let aff_plan = AskPlan {
        to: AskTo::Affected,
        ..ladder_plan(Mode::AlwaysAsk, Silence::Hold)
    };
    let aff_ladder = Ladder {
        rungs: vec![
            Rung {
                kind: RungKind::Affected,
                people: vec![person("member1")],
                waits_ms: None,
            },
            Rung {
                kind: RungKind::Owners,
                people: vec![person("owner1")],
                waits_ms: None,
            },
        ],
        skipped: Vec::new(),
    };
    let aff_ask = v.open(&aff_plan, &aff_act, &asker("ag"), aff_ladder, 0);
    let aff_given = AnswerGiven {
        effect: aff_act.effect,
        ..given(aff_ask, "owner1", Reply::ApproveOnce)
    };
    assert_eq!(
        word(answer_for(&v.view(), &aff_given, &live(), true, &here(1))),
        words::NOT_ON_RUNG
    );
}

#[test]
fn a_person_on_a_later_rung_who_is_not_an_owner_is_refused_before_the_reach() {
    let mut v = Vault::new();
    v.handle.keep_index(ASKS_BY_PERSON);
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let member_cand = |name: &str| {
        (
            person(name),
            Candidate {
                actor: actor(name, PersonKind::Human, roles::MEMBER),
                holds_power: true,
            },
        )
    };
    let owner_cand = |name: &str| {
        (
            person(name),
            Candidate {
                actor: actor(name, PersonKind::Human, roles::OWNER),
                holds_power: true,
            },
        )
    };
    let candidates: BTreeMap<PersonId, Candidate> = [
        member_cand("grantor"),
        member_cand("lead_m"),
        member_cand("board_m"),
        member_cand("holder_m"),
        owner_cand("owner1"),
    ]
    .into_iter()
    .collect();
    let seats = core_project::Seats {
        lead: Some(person("lead_m")),
        board: vec![person("board_m")],
        members: Vec::new(),
        parents: Vec::new(),
    };
    let rows = ModeRows {
        rows: [ModeRow {
            id: mode_row_id(
                &Subject::Class(classes::OUTBOUND_SEND),
                &Reach::Vault,
                &Whom::Everyone,
                &Author::PolicyHolder(person("owner1")),
            ),
            about: Subject::Class(classes::OUTBOUND_SEND),
            at: Reach::Vault,
            whom: Whom::Everyone,
            mode: Mode::NeverAsk,
            author: Author::PolicyHolder(person("owner1")),
        }]
        .into_iter()
        .collect(),
        unreadable: 0,
    };
    let values = LadderValues {
        spawn_parent: None,
        companion_of: Some(person("grantor")),
        seats: Some(&seats),
        pays: None,
        holders: vec![person("holder_m")],
        owners: vec![person("owner1")],
        affected: Vec::new(),
        candidates: &candidates,
    };
    let by = asker("ag");
    let l = ladder(
        AskTo::Ladder,
        &values,
        &a,
        &by.never_answers(),
        &rows,
        &shipped_role_defaults(),
        &chain_of("p1", None),
        1_000,
    );
    assert_eq!(
        l.rungs.iter().map(|r| r.kind).collect::<Vec<_>>(),
        vec![
            RungKind::Grantor,
            RungKind::Lead,
            RungKind::Board,
            RungKind::Holders,
            RungKind::Owners
        ]
    );
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &by, l, 0);

    // Every non-Owner on a later rung is refused NOT_ON_RUNG and sees no ask while Grantor waits.
    for later_non_owner in ["lead_m", "board_m", "holder_m"] {
        assert_eq!(
            word(answer(
                &v.view(),
                &given(ask, later_non_owner, Reply::ApproveOnce),
                &live(),
                &here(1)
            )),
            words::NOT_ON_RUNG,
            "{later_non_owner}"
        );
        assert_eq!(
            word(answer_for(
                &v.view(),
                &given(ask, later_non_owner, Reply::ApproveOnce),
                &live(),
                false,
                &here(1)
            )),
            words::NOT_ON_RUNG,
            "{later_non_owner}"
        );
        assert!(
            open_asks(&v.view(), person(later_non_owner)).is_empty(),
            "{later_non_owner}"
        );
        assert!(
            open_asks_for(&v.view(), person(later_non_owner), false).is_empty(),
            "{later_non_owner}"
        );
    }

    // Even a demoted ex-Owner standing on RungKind::Owners is refused when live is_owner is false.
    assert_eq!(
        word(answer_for(
            &v.view(),
            &given(ask, "owner1", Reply::ApproveOnce),
            &live(),
            false,
            &here(1)
        )),
        words::NOT_ON_RUNG
    );
    assert!(open_asks_for(&v.view(), person("owner1"), false).is_empty());

    // Once the ask climbs to Lead, lead_m may answer and board_m/holder_m are still refused.
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap())
        .unwrap();
    assert_eq!(
        word(answer_for(
            &v.view(),
            &given(ask, "board_m", Reply::ApproveOnce),
            &live(),
            false,
            &here(1_001)
        )),
        words::NOT_ON_RUNG
    );
    assert!(
        answer_for(
            &v.view(),
            &given(ask, "lead_m", Reply::ApproveOnce),
            &live(),
            false,
            &here(1_001)
        )
        .is_ok()
    );
}

#[test]
fn an_ask_row_depends_on_both_the_held_act_and_the_effect() {
    let a = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    let key = ask_key(ask_id(&a));
    let same = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    assert_eq!(key, ask_key(ask_id(&same)));
    let other_effect = Act { effect: id("effect-2"), ..a.clone() };
    let other_act = Act { held_act: id("held-2"), ..a };
    assert_ne!(key, ask_key(ask_id(&other_effect)));
    assert_ne!(key, ask_key(ask_id(&other_act)));
}

#[test]
fn silence_counts_only_the_remaining_climbs_up_to_the_first_rung_without_a_wait() {
    let mut v = Vault::new();
    let mut ladder = two_rungs();
    ladder.rungs.insert(1, Rung { kind: RungKind::Lead, people: vec![person("lead1")], waits_ms: Some(1_000) });
    let a = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("agent"), ladder, 0);
    let mut row = v.ask(ask);
    for (rung, left) in [(0, 2), (1, 1), (2, 0)] {
        row.rung = rung;
        assert_eq!(end_of_silence(&row).climbs, left, "from rung {rung}");
    }
    row.rungs[1].waits_ms = None;
    row.rung = 0;
    assert_eq!(end_of_silence(&row).climbs, 1);
    row.rung = 1;
    assert_eq!(end_of_silence(&row).climbs, 0);
}

mod replay_properties {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::RngSeed;

    fn ladder_with_waits(first: u64, second: u64) -> Ladder {
        let mut ladder = two_rungs();
        ladder.rungs[0].waits_ms = Some(first);
        ladder.rungs[1].waits_ms = Some(second);
        ladder
    }

    fn window_only(ms: u64) -> AskPlan {
        AskPlan {
            to: AskTo::OtherOwners,
            proof: ProofWanted { answer: None, quorum: None, window_ms: Some(ms) },
            silence: Silence::Hold,
            mode: Mode::AlwaysAsk,
            bypassed_by: Vec::new(),
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: RngSeed::Fixed(0xC11E_2301),
            ..ProptestConfig::default()
        })]

        #[test]
        fn distinct_votes_reach_quorum_unless_denied_first(
            quorum in 1usize..=3, rotation in 0usize..3,
            deny_at in prop::option::of(0usize..3), repeats in 1u64..4,
        ) {
            let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
            let mut plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
            plan.proof.quorum = Some(quorum as u32);
            let mut v = Vault::new();
            let ask = v.open(&plan, &a, &asker("ag"), two_rungs(), 0);
            let mut pool = ["holder1", "holder2", "owner1"];
            pool.rotate_left(rotation);
            let voters = AnswererNow { may_answer: true, live_holders: pool.map(person).into_iter().collect() };
            let mut approvals = BTreeSet::new();
            for (i, who) in pool.into_iter().enumerate().take(quorum) {
                let deny = deny_at == Some(i);
                let reply = if deny { Reply::Deny } else { Reply::ApproveOnce };
                let vote = given(ask, who, reply);
                let owner = who == "owner1";
                let at = 10 * (i as u64 + 1);
                let out = answer_for(&v.view(), &vote, &voters, owner, &here(at)).unwrap();
                v.apply(out.batch).unwrap();
                if !deny { approvals.insert(person(who)); }
                if !deny && approvals.len() < quorum {
                    prop_assert!(out.settlement.is_none());
                    for retry in 1..=repeats {
                        let dup = answer_for(&v.view(), &vote, &voters, owner, &here(at + retry)).unwrap();
                        prop_assert!(dup.settlement.is_none());
                        v.apply(dup.batch).unwrap();
                    }
                    prop_assert_eq!(v.ask(ask).votes.len(), approvals.len());
                    prop_assert_eq!(v.settled_markers(), 0);
                    continue;
                }
                let settled = out.settlement.unwrap();
                let (by, proof) = if deny {
                    (vec![person(who)], ProofKind::ConfirmByHand)
                } else {
                    (approvals.iter().copied().collect(), ProofKind::Quorum)
                };
                prop_assert_eq!(&settled.by, &by);
                prop_assert_eq!(settled.proof, Some(proof));
                prop_assert_eq!(settled.reply, reply);
                let again = answer_for(&v.view(), &vote, &voters, owner, &here(at + 1)).unwrap();
                prop_assert!(again.batch.is_empty());
                prop_assert_eq!(again.settlement, Some(settled));
                let opposite = given(ask, who, if deny { Reply::ApproveOnce } else { Reply::Deny });
                prop_assert_eq!(word(answer_for(&v.view(), &opposite, &voters, owner, &here(at + 2))), words::ALREADY_SETTLED);
                break;
            }
            prop_assert_eq!(v.ask(ask).state, AskState::Answered);
            prop_assert_eq!(v.settled_markers(), 1);
        }

        #[test]
        fn objection_and_window_must_both_end_before_settlement(
            window in 100u64..10_000, ends_early in any::<bool>(), owner_leaves in any::<bool>(),
        ) {
            let a = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
            let mut v = Vault::new();
            let owner = person("owner2");
            let ladder = Ladder {
                rungs: vec![Rung { kind: RungKind::Owners, people: vec![owner], waits_ms: None }],
                skipped: Vec::new(),
            };
            let ask = v.open(&window_only(window), &a, &asker("dep"), ladder, 0);
            prop_assert_eq!(word(object(&v.view(), ask, person("dep"), true, &here(1))), words::NOT_AN_OWNER);
            v.apply(object(&v.view(), ask, owner, true, &here(10)).unwrap()).unwrap();
            let keep = ObjectionEnd::OwnersNow { live_owners: [owner].into() };
            v.apply(end_objection(&v.view(), ask, &keep, &here(20)).unwrap()).unwrap();
            prop_assert_eq!(v.ask(ask).state, AskState::HeldByObjection);
            let end = if owner_leaves {
                ObjectionEnd::OwnersNow { live_owners: [person("owner1")].into() }
            } else {
                ObjectionEnd::TakenBack { by: owner }
            };
            for first in [true, false] {
                let batch = if first == ends_early {
                    let at = if ends_early { window / 2 } else { window + 1 };
                    end_objection(&v.view(), ask, &end, &here(at)).unwrap()
                } else {
                    on_due(&v.view(), ask, &here(window)).unwrap()
                };
                v.apply(batch).unwrap();
                if first {
                    let row = v.ask(ask);
                    prop_assert_eq!(row.state, if ends_early { AskState::Open } else { AskState::HeldByObjection });
                    prop_assert_eq!(row.window_passed, !ends_early);
                    prop_assert!(row.settlement.is_none());
                    prop_assert_eq!(v.settled_markers(), 0);
                }
            }
            let row = v.ask(ask);
            prop_assert_eq!(row.state, AskState::WindowPassed);
            let s = row.settlement.unwrap();
            prop_assert_eq!((s.reply, s.proof, s.how), (Reply::ApproveOnce, Some(ProofKind::DelayWindow), SettledBy::Window));
            prop_assert_eq!(v.settled_markers(), 1);
            prop_assert_eq!(word(object(&v.view(), ask, owner, true, &here(window + 2))), words::NO_WINDOW);
        }

        #[test]
        fn give_more_time_only_extends_the_current_rung_monotonically(
            w0 in 100u64..3_000,
            w1 in 100u64..3_000,
            top_delta in 1u64..3_000,
            deltas in proptest::collection::vec(1u64..3_000, 0..5),
        ) {
            let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
            let l = ladder_with_waits(w0, w1);
            let mut v = Vault::new();
            let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), l, 0);
            prop_assert_eq!(
                word(give_more_time(&v.view(), ask, person("owner1"), Moment(w0 + 100), &here(10))),
                words::NOT_ON_RUNG
            );
            prop_assert_eq!(v.ask(ask).rung_ends, Some(Moment(w0)));
            let mut ends = w0;
            for (i, delta) in deltas.iter().enumerate() {
                prop_assert_eq!(
                    word(give_more_time(&v.view(), ask, person("holder1"), Moment(ends), &here(10))),
                    words::SHORTER_WAIT
                );
                prop_assert_eq!(v.ask(ask).rung_ends, Some(Moment(ends)));
                let until = ends + delta;
                let by = if i % 2 == 0 { person("holder1") } else { person("holder2") };
                v.apply(give_more_time(&v.view(), ask, by, Moment(until), &here(10)).unwrap()).unwrap();
                ends = until;
                let row = v.ask(ask);
                prop_assert_eq!((row.state, row.rung, row.rung_ends), (AskState::Open, 0, Some(Moment(ends))));
            }
            prop_assert!(on_due(&v.view(), ask, &here(ends - 1)).unwrap().is_empty());
            v.apply(on_due(&v.view(), ask, &here(ends)).unwrap()).unwrap();
            let row = v.ask(ask);
            prop_assert_eq!((row.state, row.rung, row.rung_ends), (AskState::Open, 1, Some(Moment(ends + w1))));
            prop_assert_eq!(v.settled_markers(), 0);
            prop_assert_eq!(
                word(give_more_time(&v.view(), ask, person("holder1"), Moment(ends + w1 + 10), &here(ends + 1))),
                words::NOT_ON_RUNG
            );
            let top_end = ends + w1 + top_delta;
            v.apply(give_more_time(&v.view(), ask, person("owner1"), Moment(top_end), &here(ends + 2)).unwrap()).unwrap();
            prop_assert_eq!(v.ask(ask).rung_ends, Some(Moment(top_end)));
            prop_assert!(on_due(&v.view(), ask, &here(top_end - 1)).unwrap().is_empty());
            v.apply(on_due(&v.view(), ask, &here(top_end)).unwrap()).unwrap();
            let row = v.ask(ask);
            prop_assert_eq!((row.state, row.rung_ends, row.settlement.is_none()), (AskState::Held, None, true));
            prop_assert_eq!(v.settled_markers(), 0);
            prop_assert_eq!(
                word(give_more_time(&v.view(), ask, person("owner1"), Moment(top_end + 1), &here(top_end + 1))),
                words::NO_WAIT_TO_EXTEND
            );
        }

        // C54: exercise both exact ties, not just deadlines strictly between rungs.
        #[test]
        fn cutoff_precedes_rung_ends_and_climbs_never_grant(
            w0 in 100u64..3_000, w1 in 100u64..3_000, slot in 0u8..5,
        ) {
            let cutoff = [w0 / 2, w0, w0 + w1 / 2, w0 + w1, w0 + w1 + 1][slot as usize];
            let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
            let by = Asker { cutoff: Some(Moment(cutoff)), ..asker("ag") };
            let mut v = Vault::new();
            let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &by, ladder_with_waits(w0, w1), 0);
            for due in [w0, w0 + w1, cutoff] {
                let at = due.min(cutoff);
                prop_assert!(on_due(&v.view(), ask, &here(at - 1)).unwrap().is_empty());
                v.apply(on_due(&v.view(), ask, &here(at)).unwrap()).unwrap();
                let row = v.ask(ask);
                prop_assert!(row.settlement.is_none());
                if at == cutoff {
                    prop_assert_eq!((row.state, row.closed), (AskState::LetGo, Some(words::LET_GO)));
                    break;
                }
                prop_assert_eq!(v.settled_markers(), 0);
                if due == w0 {
                    prop_assert_eq!((row.state, row.rung, row.rung_ends), (AskState::Open, 1, Some(Moment(w0 + w1))));
                } else {
                    prop_assert_eq!((row.state, row.rung_ends), (AskState::Held, None));
                }
            }
            prop_assert_eq!(v.settled_markers(), 1);
            prop_assert!(on_due(&v.view(), ask, &here(cutoff + 1)).unwrap().is_empty());
            prop_assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(cutoff + 2))), words::CLOSED);
        }

        #[test]
        fn bind_spend_matrix_across_settlement_kinds(
            kind in 0u8..7,
            bind_first in any::<bool>(),
            wrong_act in any::<bool>(),
            wrong_effect in any::<bool>(),
        ) {
            let a = if kind == 3 {
                act(classes::DELETE_ITEMS, &[], Undo::Undoable)
            } else {
                act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent)
            };
            let mut v = Vault::new();
            let ask = match kind {
                0 => {
                    let id = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
                    v.apply(answer(&v.view(), &given(id, "holder1", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
                    id
                }
                1 => {
                    let id = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
                    v.apply(answer(&v.view(), &given(id, "holder1", Reply::Deny), &live(), &here(1)).unwrap().batch).unwrap();
                    id
                }
                2 => {
                    let plan = window_only(1_000);
                    let l = Ladder {
                        rungs: vec![Rung { kind: RungKind::Owners, people: vec![person("owner2")], waits_ms: None }],
                        skipped: Vec::new(),
                    };
                    let id = v.open(&plan, &a, &asker("ag"), l, 0);
                    v.apply(on_due(&v.view(), id, &here(1_000)).unwrap()).unwrap();
                    id
                }
                3 => {
                    let plan = ladder_plan(Mode::AskWhenUnsure, Silence::GoAheadWithUndo);
                    let l = Ladder { rungs: Vec::new(), skipped: Vec::new() };
                    v.open(&plan, &a, &asker("ag"), l, 0)
                }
                4 => {
                    let l = Ladder { rungs: vec![two_rungs().rungs[0].clone()], skipped: Vec::new() };
                    let id = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), l, 0);
                    v.apply(on_due(&v.view(), id, &here(1_000)).unwrap()).unwrap();
                    id
                }
                5 => {
                    let id = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
                    v.apply(answer(&v.view(), &given(id, "holder1", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
                    v.apply(withdraw(&v.view(), id, WithdrawReason::RunCancelled, &here(2)).unwrap()).unwrap();
                    id
                }
                _ => v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0),
            };
            let before_row = v.ask(ask);

            let expected_word: Option<Name> = if kind == 5 {
                Some(words::CLOSED)
            } else if wrong_act {
                Some(words::OTHER_ACT)
            } else if wrong_effect {
                Some(words::OTHER_EFFECT)
            } else if matches!(kind, 0 | 2 | 3) {
                None
            } else {
                Some(words::NOT_A_GO)
            };
            let act_arg = if wrong_act { id("held-other") } else { a.held_act };
            let effect_arg = if wrong_effect { id("effect-other") } else { a.effect };
            let result = if bind_first {
                bind(&v.view(), ask, act_arg, effect_arg, &here(1_050))
            } else {
                spend(&v.view(), ask, act_arg, effect_arg, &here(1_050))
            };
            match expected_word {
                Some(w) => {
                    prop_assert_eq!(word(result), w);
                    prop_assert_eq!(v.ask(ask), before_row);
                }
                None => {
                    v.apply(result.unwrap()).unwrap();
                    if bind_first {
                        let row = v.ask(ask);
                        prop_assert_eq!((row.state, row.bound_to), (AskState::Bound, Some(a.held_act)));
                        prop_assert_eq!(
                            word(bind(&v.view(), ask, a.held_act, a.effect, &here(1_051))),
                            core_base::register::WORD_NO_SUCH_MOVE
                        );
                        v.apply(spend(&v.view(), ask, a.held_act, a.effect, &here(1_052)).unwrap()).unwrap();
                    }
                    let row = v.ask(ask);
                    prop_assert_eq!((row.state, row.bound_to), (AskState::Spent, Some(a.held_act)));
                    prop_assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(1_053))), words::ALREADY_SPENT);
                    prop_assert_eq!(word(bind(&v.view(), ask, a.held_act, a.effect, &here(1_054))), words::ALREADY_SPENT);
                }
            }
        }
    }
}
