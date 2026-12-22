use core_schedule::JobDeclRules;
use core_setting::KeyDeclRules;
use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_decls::grant::roles;
use core_grant::{Allowed, Reach, Verdict};
use core_people::{PersonId, PersonKind, Strength};
use core_project::Seats;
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
    ModeInForce { mode, start: Start::RoleDefault, narrowed_by: Vec::new(), bypassed_by: Vec::new(), floor: false, unreadable: false }
}
fn decide_for(act: &Act, actor: &Actor, power: &Verdict, mode: &ModeInForce, model: Option<port::Sureness>, owners: usize) -> Decision {
    // The design's rule (card T10): every guard on, none granted.
    decide_under(act, actor, power, mode, model, owners, &Guards::default())
}
/// The decision for one act of the crate's own classes, under the guards handed in.
fn decide_under(act: &Act, actor: &Actor, power: &Verdict, mode: &ModeInForce, model: Option<port::Sureness>, owners: usize, guards: &Guards) -> Decision {
    let classes = act_classes();
    let class = classes.iter().find(|c| c.class == act.class);
    decide_with_guards(&DecideIn { act, actor, power, mode, class, standing: None, model, live_owners: owners, veto_window_ms: 7 * DAY_MS as u64 }, guards)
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
#[path = "tests_gate_stand_in.rs"]
mod gate_stand_in;
#[path = "tests_open_asks.rs"]
mod open_asks_list;
#[path = "tests_asks_by_person.rs"]
mod asks_by_person;
#[path = "tests_notice.rs"]
mod notice_to_whom;
#[path = "tests_erase_wait.rs"]
mod erase_wait;
#[path = "tests_activity.rs"]
mod activity_entries;
#[path = "tests_sudo.rs"]
mod sudo_mode;
#[path = "tests_standing_grant_work.rs"]
mod standing_grant_work;
#[path = "tests_old_fix.rs"]
mod old_fix;
#[path = "tests_owner_export.rs"]
mod owner_export;
#[path = "tests_reversible_work.rs"]
mod reversible_work;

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

#[test]
fn ck_7_an_ask_does_not_supply_a_missing_power() {
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let member = actor("member1", PersonKind::Human, roles::MEMBER);
    let no = Verdict::No(Refusal::new(core_grant::words::MISSING_POWER, "no power"));
    match decide_for(&a, &member, &no, &mode_in(Mode::AlwaysAsk), None, 1) {
        Decision::Refuse(r) => assert_eq!(r.word, core_grant::words::MISSING_POWER),
        other => panic!("refused, not {other:?}"),
    }
}

#[test]
fn ga_8_a_read_never_waits() {
    let mut a = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    a.reads_only = true;
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    assert_eq!(decide_for(&a, &deputy, &yes(), &mode_in(Mode::AlwaysAsk), None, 2), Decision::Go(GoBasis::Read));
}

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
    let owner = Changer { person: owner1, kind: PersonKind::Human, is_owner: true, policy_holder: true, parent_of: Vec::new() };
    let admin = Changer { person: person("human1"), is_owner: false, ..owner.clone() };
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
fn nothing_loosens_an_agents_widening_of_a_world() {
    let owner1 = person("owner1");
    let owner = Changer { person: owner1, kind: PersonKind::Human, is_owner: true, policy_holder: true, parent_of: Vec::new() };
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
    assert!(matches!(
        judge_row_change(&RowChange::Put(row.clone()), None, &owner, &d),
        ChangeVerdict::Refused(r) if r.word == words::WIDENING_NEVER_LOOSENED
    ));
    // Even a row that got in by another path does not loosen it.
    let rows = ModeRows { rows: vec![row], unreadable: 0 };
    let a = act(Name::new("memory.world.widen"), &[effects::WORLD_WIDENING], Undo::Undoable);
    let agent = actor("ag", PersonKind::Agent, roles::DEPUTY);
    assert_eq!(mode_in_force(&rows, &d, &a, &agent, &chain_of("p1", None)).mode, Mode::AlwaysAsk);
    let agent_owner = actor("ai-owner", PersonKind::Agent, roles::OWNER);
    for who in [&agent, &agent_owner] {
        match decide_for(&a, who, &yes(), &mode_in(Mode::NeverAsk), Some(port::Sureness::Sure), 1) {
            Decision::Ask(plan) => assert_eq!((plan.to, plan.silence), (AskTo::Affected, Silence::Hold)),
            other => panic!("an agent's widening asks the people it affects, not {other:?}"),
        }
    }
    // A person's widening is no guarded act.
    let human = actor("hal", PersonKind::Human, roles::OWNER);
    assert!(a.guarded(PersonKind::Human).is_empty());
    assert_eq!(decide_for(&a, &human, &yes(), &mode_in(Mode::NeverAsk), None, 1), Decision::Go(GoBasis::NeverAsk { bypassed_by: Vec::new() }));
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
fn an_agents_loosening_of_a_row_asks() {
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
    let agent = Changer { person: person("dep"), kind: PersonKind::Agent, is_owner: false, policy_holder: true, parent_of: Vec::new() };
    let human = Changer { person: person("human1"), kind: PersonKind::Human, ..agent.clone() };
    let by_agent = judge_row_change(&RowChange::Put(vault_row(Author::PolicyHolder(agent.person), Mode::NeverAsk)), None, &agent, &d);
    assert!(matches!(by_agent, ChangeVerdict::Asks(r) if r.word == words::AGENT_LOOSENING_ASKS));
    let tighter = judge_row_change(&RowChange::Put(vault_row(Author::PolicyHolder(agent.person), Mode::AlwaysAsk)), None, &agent, &d);
    assert_eq!(tighter, ChangeVerdict::Lands, "tightening is free");
    let by_human = judge_row_change(&RowChange::Put(vault_row(Author::PolicyHolder(human.person), Mode::NeverAsk)), None, &human, &d);
    assert_eq!(by_human, ChangeVerdict::Lands);
    // One's own row: tightening lands, loosening is a proposal to a holder.
    let member1 = Changer { person: person("member1"), kind: PersonKind::Human, is_owner: false, policy_holder: false, parent_of: Vec::new() };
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

/// CK28: a rung left out is named in `skipped`, never dropped in silence; every other rung keeps its people.
#[test]
fn the_ladder_goes_in_order_and_skips_who_would_ask() {
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let candidate = |name: &str, role: Name, holds: bool| (person(name), Candidate { actor: actor(name, PersonKind::Human, role), holds_power: holds });
    let candidates: BTreeMap<PersonId, Candidate> = [
        candidate("parent1", roles::ADMIN, true),
        candidate("lead1", roles::ADMIN, true),
        candidate("board1", roles::MEMBER, true),
        candidate("board2", roles::ADMIN, true),
        candidate("hol", roles::ADMIN, false),
        candidate("owner1", roles::OWNER, true),
        candidate("kid", roles::DEPUTY, true),
    ]
    .into_iter()
    .collect();
    // An Admin's own send is AlwaysAsk by default; a vault row makes Admins NeverAsk, so they may answer.
    let about = Subject::Class(classes::OUTBOUND_SEND);
    let author = Author::PolicyHolder(person("owner1"));
    let rows = ModeRows {
        rows: vec![ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Role(roles::ADMIN), &author),
            about,
            at: Reach::Vault,
            whom: Whom::Role(roles::ADMIN),
            mode: Mode::NeverAsk,
            author,
        }],
        unreadable: 0,
    };
    let seats = Seats { lead: Some(person("lead1")), board: vec![person("board1"), person("board2")], members: Vec::new(), parents: Vec::new() };
    let values = LadderValues {
        spawn_parent: Some(SpawnParent { agent: person("kid").0, parent: person("parent1").0, work: WorkId(id("work")) }),
        companion_of: None,
        seats: Some(&seats),
        pays: None,
        holders: vec![person("hol"), person("lead1"), person("kid")],
        owners: vec![person("owner1")],
        affected: Vec::new(),
        candidates: &candidates,
    };
    let never: BTreeSet<Id> = [person("kid").0].into_iter().collect();
    let l = ladder(AskTo::Ladder, &values, &a, &never, &rows, &shipped_role_defaults(), &chain_of("p1", None), 1_000);
    let kinds: Vec<RungKind> = l.rungs.iter().map(|r| r.kind).collect();
    assert_eq!(kinds, vec![RungKind::Grantor, RungKind::Lead, RungKind::Board, RungKind::Owners]);
    assert_eq!(l.rungs[2].people, vec![person("board2")], "a Member would ask for its own send: it passes up");
    assert_eq!(l.skipped, vec![RungKind::Holders], "lead1 is on a lower rung; hol lacks the power; the asker never answers");
    assert!(l.rungs.iter().all(|r| r.waits_ms == Some(1_000)));
}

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

/// CK20: an answer is pinned to the ask by its id and the exact effect, never by a place in a list.
#[test]
fn ck_4_an_answer_for_another_effect_is_refused() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    let mut other = given(ask, "holder1", Reply::ApproveOnce);
    other.effect = id("effect-2");
    assert_eq!(word(answer(&v.view(), &other, &live(), &here(1))), words::OTHER_EFFECT);
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    assert_eq!(word(spend(&v.view(), ask, a.held_act, id("effect-2"), &here(2))), words::OTHER_EFFECT);
    // A changed act is a new ask.
    let mut changed = a.clone();
    changed.effect = id("effect-2");
    assert_ne!(ask_id(&changed), ask);
}

#[test]
fn an_answer_by_someone_not_on_the_rung_is_refused() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    assert_eq!(word(answer(&v.view(), &given(ask, "owner1", Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG);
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

/// CK14: an ask that runs past every wait is held and stays answerable; no threshold expires it.
#[test]
fn ck_8_a_held_ask_stays_answerable_and_ends_nothing() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), Ladder { rungs: Vec::new(), skipped: vec![RungKind::Holders] }, 0);
    let held = v.ask(ask);
    assert_eq!(held.state, AskState::Held, "nobody to ask: held at once");
    assert_eq!(held.run, Some(id("run-1")), "the run that waits is not ended");
    assert_eq!(v.settled_markers(), 0, "the Gate is owed nothing that would drop the act");

    let mut v = Vault::new();
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    v.apply(on_due(&v.view(), ask, &here(2_000)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::Held);
    let late = answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(3_000)).unwrap();
    v.apply(late.batch).unwrap();
    assert_eq!(v.ask(ask).state, AskState::Answered, "a held ask is answered by the people fixed at opening");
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
fn ck_6_a_settlement_copied_to_another_machine_is_never_spent_there() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("ag"), two_rungs(), 0);
    v.apply(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1)).unwrap().batch).unwrap();
    // A copy of the settled row on machine B (were it carried there) is data: no move takes it.
    let stored = v.view().get(&ask_key(ask)).unwrap();
    let mut b = Vault::new();
    b.apply(Batch::new().put(core_rows::store::Draft { key: ask_key(ask), kind: KIND_ASK, place: a.place, body: stored.body, readers: None })).unwrap();
    let there = here_on("machine-b", 2);
    assert_eq!(word(spend(&b.view(), ask, a.held_act, a.effect, &there)), words::WRONG_MACHINE);
    assert_eq!(word(bind(&b.view(), ask, a.held_act, a.effect, &there)), words::WRONG_MACHINE);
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
    let input = DecideIn { act: &b, actor: &deputy, power: &yes(), mode: &m, class: Some(&decl), standing: None, model: None, live_owners: 1, veto_window_ms: 1 };
    let Decision::Ask(plan) = decide(&input) else { panic!("asks") };
    assert_eq!(plan.proof.answer, Some(hk()));
}

#[test]
fn a_quorum_is_counted_against_the_live_holders() {
    let mut v = Vault::new();
    let a = act(classes::MEMBER_REMOVE, &[], Undo::Unstated);
    let mut plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    plan.proof.quorum = Some(2);
    let ask = v.open(&plan, &a, &asker("ag"), two_rungs(), 0);
    let carol_only = AnswererNow { may_answer: true, live_holders: [person("holder2")].into_iter().collect() };
    let one = answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &carol_only, &here(1)).unwrap();
    assert!(one.settlement.is_none());
    v.apply(one.batch).unwrap();
    let two = answer(&v.view(), &given(ask, "holder2", Reply::ApproveOnce), &carol_only, &here(2)).unwrap();
    assert!(two.settlement.is_none(), "holder1 is no longer a live holder: his vote does not count");
    v.apply(two.batch).unwrap();
    let both = AnswererNow { may_answer: true, live_holders: [person("holder1"), person("holder2")].into_iter().collect() };
    let three = answer(&v.view(), &given(ask, "holder2", Reply::ApproveOnce), &both, &here(3)).unwrap();
    let s = three.settlement.expect("the quorum is met");
    assert_eq!((s.proof, s.by.len()), (Some(ProofKind::Quorum), 2));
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
    let input = DecideIn { act: &a, actor: &agent, power: &yes(), mode: &m, class, standing: Some(standing), model: None, live_owners: 1, veto_window_ms: 1 };
    assert_eq!(decide(&input), Decision::Go(GoBasis::StandingRow(standing)));
    // No stop-asking reaches a guarded act.
    let mut v = Vault::new();
    let g = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &g, &asker("ag"), two_rungs(), 0);
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::StopAsking), &live(), &here(1))), words::FLOOR_NOT_LOOSENED);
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
    assert!(open_asks(&v.view(), person("owner1")).is_empty(), "owner1's rung is not reached yet");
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
