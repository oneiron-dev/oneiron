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

pub(crate) fn id(s: &str) -> Id {
    Id::of(T, &[s.as_bytes()])
}
pub(crate) fn person(s: &str) -> PersonId {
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
pub(crate) fn here_on(machine: &str, now: u64) -> Here {
    Here { machine: id(machine), copy: id("copy-a"), now: Moment(now) }
}
pub(crate) fn here(now: u64) -> Here {
    here_on("machine-a", now)
}
pub(crate) fn yes() -> Verdict {
    Verdict::Yes(Allowed { under: Vec::new(), line_maxima: BTreeMap::new() })
}
pub(crate) fn act(class: Name, reaches: &[Name], undo: Undo) -> Act {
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
pub(crate) fn asker(name: &str) -> Asker {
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
pub(crate) fn hk() -> BTreeSet<ProofKind> {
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
pub(crate) fn strict_plan() -> AskPlan {
    ladder_plan(Mode::AlwaysAsk, Silence::Hold)
}

pub(crate) fn rung(kind: RungKind, name: &str, waits_ms: Option<u64>) -> Rung {
    Rung { kind, people: vec![person(name)], waits_ms }
}

pub(crate) fn rungs(rungs: Vec<Rung>) -> Ladder {
    Ladder { rungs, skipped: Vec::new() }
}

fn ladder_values(candidates: &BTreeMap<PersonId, Candidate>) -> LadderValues<'_> {
    LadderValues {
        spawn_parent: None,
        companion_of: None,
        seats: None,
        pays: None,
        holders: vec![],
        owners: vec![],
        affected: vec![],
        candidates,
    }
}

fn send(tag: &str) -> Act {
    Act {
        held_act: id(&format!("held-{tag}")),
        effect: id(&format!("effect-{tag}")),
        ..act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent)
    }
}

pub(crate) fn approval(ask: AskId, by: &str, act: &Act) -> AnswerGiven {
    AnswerGiven { effect: act.effect, ..given(ask, by, Reply::ApproveOnce) }
}

fn row(about: Subject, at: Reach, whom: Whom, mode: Mode, author: Author) -> ModeRow {
    ModeRow { id: mode_row_id(&about, &at, &whom, &author), about, at, whom, mode, author }
}

fn policy_row(about: Subject, at: Reach, mode: Mode) -> ModeRow {
    row(about, at, Whom::Everyone, mode, Author::PolicyHolder(person("owner1")))
}

fn mode_rows<const N: usize>(rows: [ModeRow; N]) -> ModeRows {
    ModeRows { rows: rows.into(), unreadable: 0 }
}

fn two_rungs() -> Ladder {
    rungs(vec![
        Rung { kind: RungKind::Holders, people: vec![person("holder1"), person("holder2")], waits_ms: Some(1_000) },
        rung(RungKind::Owners, "owner1", Some(1_000)),
    ])
}

fn candidate(name: &str, kind: PersonKind, role: Name) -> (PersonId, Candidate) {
    let actor = actor(name, kind, role);
    (actor.person, Candidate { actor, holds_power: true })
}

fn ladder_for(to: AskTo, values: &LadderValues<'_>, act: &Act, by: &Asker) -> Ladder {
    ladder(
        to, values, act, &by.never_answers(), &ModeRows::default(),
        &shipped_role_defaults(), &chain_of("p1", None), 1_000,
    )
}

fn co_owners(to: AskTo, a: &Act, by: &Asker) -> Ladder {
    let candidates = BTreeMap::new();
    let owners = vec![person("owner1"), person("owner2")];
    let values = LadderValues { owners, ..ladder_values(&candidates) };
    ladder_for(to, &values, a, by)
}

pub(crate) fn given(ask: AskId, by: &str, reply: Reply) -> AnswerGiven {
    AnswerGiven { ask, by: person(by), reply, proof: ProofKind::ConfirmByHand, strength: Strength::Key, effect: id("effect-1") }
}
pub(crate) fn live() -> AnswererNow {
    AnswererNow { may_answer: true, live_holders: BTreeSet::new() }
}
pub(crate) fn mode_in(mode: Mode) -> ModeInForce {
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
fn decide_for(act: &Act, actor: &Actor, mode: &ModeInForce, model: Option<port::Sureness>, owners: usize) -> Decision {
    decide_under(act, actor, &yes(), mode, model, owners, &Guards::default())
}
fn decide_under(act: &Act, actor: &Actor, power: &Verdict, mode: &ModeInForce, model: Option<port::Sureness>, owners: usize, guards: &Guards) -> Decision {
    let classes = act_classes();
    let request = DecideIn {
        model,
        live_owners: owners,
        veto_window_ms: 7 * DAY_MS as u64,
        ..input(act, actor, power, mode, &classes)
    };
    decide_with_guards(&request, guards)
}

pub(crate) fn input<'a>(
    act: &'a Act,
    actor: &'a Actor,
    power: &'a Verdict,
    mode: &'a ModeInForce,
    classes: &'a [ActClassDecl],
) -> DecideIn<'a> {
    DecideIn {
        act, actor, power, mode,
        class: classes.iter().find(|c| c.class == act.class),
        standing: None,
        model: None,
        live_owners: 1,
        veto_window_ms: 0,
        quorum_holders: None,
    }
}

pub(crate) fn word(r: Result<impl std::fmt::Debug, Refusal>) -> Name {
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

pub(crate) struct Vault {
    store: Store,
    handle: WriteHandle,
    n: u64,
}

impl Vault {
    pub(crate) fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle, n: 0 }
    }
    pub(crate) fn apply(&mut self, batch: Batch) -> Result<(), Refusal> {
        self.n += 1;
        let stamp = Stamp { who: id("gate"), when: Moment(self.n), basis: id(&format!("act-{}", self.n)), machine: id("machine-a") };
        self.handle.apply(Change::from_batch(batch, &stamp)).map(|_| ())
    }
    pub(crate) fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    pub(crate) fn ask(&self, id: AskId) -> AskRow {
        read_ask(&self.view(), id).expect("the ask is there").0
    }
    pub(crate) fn open(&mut self, plan: &AskPlan, act: &Act, asker: &Asker, ladder: Ladder, now: u64) -> AskId {
        let (row, batch) = open(&self.view(), plan, act, asker, ladder, &here(now)).expect("the ask opens");
        self.apply(batch).expect("the open lands");
        row.id
    }
    fn advance(&mut self, id: AskId, at: u64) -> AskRow {
        let batch = on_due(&self.view(), id, &here(at)).unwrap();
        if !batch.is_empty() {
            self.apply(batch).unwrap();
        }
        self.ask(id)
    }

    fn listed(&self, who: PersonId) -> Vec<(AskId, bool)> {
        open_asks(&self.view(), who).into_iter().map(|a| (a.id, a.reached)).collect()
    }

    fn settled_markers(&self) -> usize {
        self.store.markers(&WORK_SETTLED).len()
    }
}

fn opened_send() -> (Vault, AskId, Act) {
    let mut v = Vault::new();
    let a = send("1");
    let ask = v.open(&strict_plan(), &a, &asker("ag"), two_rungs(), 0);
    (v, ask, a)
}

fn answered_send(by: &str, reply: Reply) -> (Vault, AskId, Act) {
    let (mut v, ask, a) = opened_send();
    let outcome = answer(&v.view(), &given(ask, by, reply), &live(), &here(1)).unwrap();
    v.apply(outcome.batch).unwrap();
    (v, ask, a)
}

fn an_agents_rung_climbs_to_the_owner_at(agent_rung_wait: &Value, climbs_at: u64) {
    let a = act(classes::DELETE_ITEMS, &[], Undo::OneWay);
    let (lead, owner) = (person("lead1"), person("owner1"));
    let candidates = [
        candidate("lead1", PersonKind::Agent, roles::MEMBER),
        candidate("owner1", PersonKind::Human, roles::OWNER),
    ].into();
    let seats = core_project::Seats { lead: Some(lead), ..Default::default() };
    let values = LadderValues { seats: Some(&seats), owners: vec![owner], ..ladder_values(&candidates) };
    let l = ladder_with_waits(
        AskTo::Ladder, &values, &a, &BTreeSet::new(), &ModeRows::default(),
        &shipped_role_defaults(), &chain_of("p1", None),
        RungWaits::in_force(1_000, agent_rung_wait),
    );
    assert_eq!(l.rungs, [
        rung(RungKind::Lead, "lead1", Some(climbs_at)),
        rung(RungKind::Owners, "owner1", Some(1_000)),
    ]);
    let mut v = Vault::new();
    let ask = v.open(&strict_plan(), &a, &asker("ag"), l, 0);
    assert_eq!(v.listed(owner), [(ask, false)]);
    let early = on_due(&v.view(), ask, &here(climbs_at - 1)).unwrap();
    assert!(early.is_empty(), "nothing before the wait ends");
    let climbed = v.advance(ask, climbs_at);
    let state = (climbed.state, climbed.rung, climbed.settlement.is_none());
    assert_eq!(state, (AskState::Open, 1, true), "the wait ran out: a climb, and no yes");
    assert_eq!(v.settled_markers(), 0, "a climb owes the Gate nothing to resume");
    assert_eq!(v.listed(owner), [(ask, true)]);
    let yes = given(ask, "owner1", Reply::ApproveOnce);
    assert!(answer(&v.view(), &yes, &live(), &here(climbs_at + 1)).is_ok(), "and may answer");
}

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
    assert!(matches!(decide_for(&a, &deputy, &m, None, 1), Decision::Ask(p) if p.silence == Silence::Hold));
    assert!(matches!(decide_for(&a, &deputy, &m, Some(reading), 1), Decision::Ask(_)));
    let sure = port::sureness(&port::TypedAnswer::Label { label: port::labels::GO, chance_permille: 960 }, 950);
    assert_eq!(decide_for(&a, &deputy, &m, Some(sure), 1), Decision::Go(GoBasis::ModelSure));
    let low = port::sureness(&port::TypedAnswer::Label { label: port::labels::GO, chance_permille: 900 }, 950);
    assert_eq!(low, port::Sureness::Unsure);
}

#[test]
fn the_strictest_mode_wins_along_the_chain() {
    let a = send("1");
    let member = actor("member1", PersonKind::Human, roles::MEMBER);
    let member_row = |at, mode| row(
        Subject::Class(classes::OUTBOUND_SEND), at, Whom::Role(roles::MEMBER),
        mode, Author::PolicyHolder(person("owner1")),
    );
    let chain = chain_of("p1", Some("p0"));
    let resolve = |rows: &ModeRows, who: &Actor| mode_in_force(rows, &shipped_role_defaults(), &a, who, &chain);
    let vault = member_row(Reach::Vault, Mode::NeverAsk);
    let mut rows = mode_rows([vault.clone()]);
    let m = resolve(&rows, &member);
    assert_eq!((m.mode, m.start), (Mode::NeverAsk, Start::VaultRow(vec![vault.id])));
    rows.rows.extend([
        member_row(Reach::At(project_place("p0")), Mode::AskWhenUnsure),
        member_row(Reach::At(project_place("p1")), Mode::NeverAsk),
    ]);
    assert_eq!(resolve(&rows, &member).mode, Mode::AskWhenUnsure);
    let sibling = member_row(Reach::At(project_place("p9")), Mode::AlwaysAsk);
    assert_eq!(resolve(&mode_rows([vault, sibling]), &member).mode, Mode::NeverAsk);
    rows.unreadable = 1;
    let m = resolve(&rows, &member);
    assert_eq!((m.mode, m.unreadable), (Mode::AlwaysAsk, true));
    let steward = actor("steward1", PersonKind::Human, roles::STEWARD);
    let m = resolve(&ModeRows::default(), &steward);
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
        let sure = decide_for(&a, &admin, &m, Some(port::Sureness::Sure), 1);
        let unchecked = decide_for(&a, &admin, &mode_in(Mode::NeverAsk), None, 1);
        for verdict in [sure, unchecked] {
            let plan = asked(verdict, AskTo::Ladder, Mode::AlwaysAsk);
            assert_eq!(plan.silence, Silence::Hold);
        }
    }
    let declared: BTreeSet<Name> = [effects::SECRETS_OUT_IN_BULK].into_iter().collect();
    let reached: BTreeSet<Name> = [effects::SECRETS_OUT_IN_BULK, effects::ERASE, Name::new("mail.message.put")].into_iter().collect();
    assert_eq!(undeclared_guarded(&declared, &reached), vec![GuardedEffect::Erase]);
}

#[test]
fn an_owner_row_loosens_a_guarded_act_for_one_project_never_the_vault() {
    use ChangeVerdict::{Lands, Refused};
    let owner = Changer {
        person: person("owner1"), kind: PersonKind::Human, parent_of: vec![],
        is_owner: true, loosens_guard: true, policy_holder: true,
    };
    let former = Changer { is_owner: false, loosens_guard: false, ..owner.clone() };
    let admin = Changer { person: person("human1"), ..former.clone() };
    let d = shipped_role_defaults();
    let put = |r, by: &Changer| judge_row_change(&RowChange::Put(r), None, by, &d);
    let erase = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let wide = widening(classes::WIDEN_OTHERS_GRANT, Undo::Undoable);
    for (a, effect, whom, by, name) in [
        (erase, effects::ERASE, Whom::Role(roles::DEPUTY), &admin, "dep"),
        (wide, effects::WORLD_WIDENING, Whom::Everyone, &former, "ag"),
    ] {
        let loosen = |at| row(
            Subject::Effect(effect.clone()), at, whom.clone(), Mode::NeverAsk, Author::OwnerLoosening(owner.person),
        );
        let project = loosen(Reach::At(project_place("p1")));
        assert!(matches!(put(loosen(Reach::Vault), &owner), Refused(r) if r.word == words::NEVER_THE_VAULT));
        assert!(matches!(put(project.clone(), by), Refused(r) if r.word == words::OWNER_ONLY));
        assert_eq!(put(project.clone(), &owner), Lands);
        let rows = mode_rows([project.clone()]);
        let deputy = actor(name, PersonKind::Agent, roles::DEPUTY);
        let m = mode_in_force(&rows, &d, &a, &deputy, &chain_of("p1", None));
        assert_eq!(m.mode, Mode::NeverAsk);
        assert_eq!(m.bypassed_by, [project.id]);
        let go = GoBasis::NeverAsk { bypassed_by: vec![project.id] };
        assert_eq!(decide_for(&a, &deputy, &m, None, 1), Decision::Go(go));
        let elsewhere = Act { reach: Reach::At(project_place("p2")), ..a };
        assert_eq!(mode_in_force(&rows, &d, &elsewhere, &deputy, &chain_of("p2", None)).mode, Mode::AlwaysAsk);
    }
    let policy = row(
        Subject::Effect(effects::ERASE), Reach::Vault, Whom::Everyone,
        Mode::AskWhenUnsure, Author::PolicyHolder(admin.person),
    );
    assert!(matches!(put(policy, &admin), Refused(r) if r.word == words::FLOOR_NOT_LOOSENED));
}

#[test]
fn world_widening_by_agent_asks_affected_by_default() {
    let a = widening(Name::new("memory.world.widen"), Undo::Undoable);
    let m = mode_in(Mode::NeverAsk);
    for (name, role) in [("ag", roles::DEPUTY), ("ai-owner", roles::OWNER)] {
        let agent = actor(name, PersonKind::Agent, role);
        let decision = decide_for(&a, &agent, &m, Some(port::Sureness::Sure), 1);
        assert_eq!(decision, Decision::Ask(AskPlan { to: AskTo::Affected, ..strict_plan() }));
    }
    let human = actor("hal", PersonKind::Human, roles::OWNER);
    assert!(a.guarded(PersonKind::Human).is_empty());
    let go = Decision::Go(GoBasis::NeverAsk { bypassed_by: Vec::new() });
    assert_eq!(decide_for(&a, &human, &m, None, 1), go);
}

#[test]
fn all_nine_guarded_effects_have_risky_switch_keys() {
    use core_setting::{Caller, Direction, MayChange, OwnerGrant, direction, may_change};

    let declarations = setting_keys();
    let caller = Caller { is_owner: false, owner_grants: &[] };
    let mut switches = BTreeSet::new();
    for guard in GuardedEffect::ALL {
        let key = guard.switch_key().expect("each guard has a switch");
        assert!(!guard.never_loosened(), "{guard:?}");
        assert!(key.as_str().starts_with("checkin.guard."));
        let decl = declarations.iter().find(|d| d.name == key).expect("declared switch");
        assert_eq!(decl.value_type, ValueType::Bool, "{key}");
        assert_eq!(decl.default, Value::Bool(true), "{key}");
        assert_eq!(decl.set_by, core_setting::SetBy::Risky, "{key}");
        assert_eq!(direction(decl.rule, &decl.default, &Value::Bool(false)), Direction::Loosens);
        let denied = may_change(&key, decl.set_by, &caller);
        assert_eq!(word(denied), core_setting::words::RISKY_NEEDS_OWNER);
        let grant = OwnerGrant { grant: id("grant"), keys: vec![key.clone()] };
        let allowed = Caller { owner_grants: &[grant], ..caller };
        let via = MayChange::UnderOwnerGrant(id("grant"));
        assert_eq!(may_change(&key, decl.set_by, &allowed), Ok(via), "{key}");
        switches.insert(key);
    }
    assert_eq!(switches.len(), 9);
}

fn widening_off() -> Guards {
    Guards { off: [GuardedEffect::WorldWideningByAgent].into(), ..Guards::default() }
}

fn widening(class: Name, undo: Undo) -> Act {
    act(class, &[effects::WORLD_WIDENING], undo)
}

fn deputy_row(class: Name, at: Reach, mode: Mode, owner: PersonId) -> ModeRow {
    row(Subject::Class(class), at, Whom::Role(roles::DEPUTY), mode, Author::PolicyHolder(owner))
}

/// Applying guard switches at composition or decision time must yield the same receipt.
fn composed_decision(
    act: &Act,
    actor: &Actor,
    rows: &ModeRows,
    guards: &Guards,
    model: Option<port::Sureness>,
    owners: usize,
) -> (ModeInForce, Decision) {
    let defaults = shipped_role_defaults();
    let chain = chain_of("p1", None);
    let plain = mode_in_force(rows, &defaults, act, actor, &chain);
    let switched = mode::mode_in_force_with_guards_off(
        rows, &defaults, act, actor, &chain, &guards.off,
    );
    let decide = |mode| decide_under(act, actor, &yes(), mode, model, owners, guards);
    let decision = decide(&switched);
    assert_eq!(decide(&plain), decision, "{} {:?}", act.class, actor.role);
    (switched, decision)
}

pub(crate) fn asked(decision: Decision, to: AskTo, mode: Mode) -> AskPlan {
    let Decision::Ask(plan) = decision else { panic!("expected {to:?}, got {decision:?}") };
    assert_eq!((plan.to, plan.mode), (to, mode));
    plan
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
    let a = widening(classes::WIDEN_OTHERS_GRANT, Undo::OneWay);
    let mut both = a.clone();
    both.reaches.insert(effects::OWNERSHIP_TRANSFER);
    let empty = ModeRows::default();
    let never = deputy_row(a.class.clone(), Reach::Vault, Mode::NeverAsk, owner.person);
    let rows = mode_rows([never.clone()]);
    let sure = Some(port::Sureness::Sure);
    for on in [false, true] {
        let write = set_as(
            &vault.view(), &keys, &key, SettingPlace::Vault, Value::Bool(on), ChangeSigner::Owner, None,
        );
        vault.apply(write.unwrap()).unwrap();
        let value = value_in_force(&vault.view(), &keys, &key, &ReadAt::vault()).unwrap();
        let off = guards_off_in(&BTreeMap::from([(key.clone(), value.value)]));
        let guards = Guards { off, ..Guards::default() };
        let check = |act, who, rows, model| composed_decision(act, who, rows, &guards, model, 1).1;
        if on {
            for (who, policy) in [(&owner, &empty), (&agent, &empty), (&agent, &rows)] {
                asked(check(&a, who, policy, sure), AskTo::Affected, Mode::AlwaysAsk);
            }
        } else {
            let off = GoBasis::GuardOff(vec![GuardedEffect::WorldWideningByAgent]);
            assert_eq!(check(&a, &owner, &empty, None), Decision::Go(off));
            asked(check(&a, &agent, &empty, sure), AskTo::Ladder, Mode::AskWhenUnsure);
            let by_row = GoBasis::NeverAskByRow(vec![never.id]);
            assert_eq!(check(&a, &agent, &rows, None), Decision::Go(by_row));
            asked(check(&both, &owner, &empty, sure), AskTo::OwnProof(owner.person), Mode::AlwaysAsk);
            asked(check(&both, &agent, &rows, sure), AskTo::Ladder, Mode::AlwaysAsk);
        }
    }
}

#[test]
fn widening_off_keeps_member_add_model_check_for_deputy() {
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let a = widening(classes::MEMBER_ADD, Undo::Undoable);
    let rows = ModeRows::default();
    let check = |guards, model| composed_decision(&a, &deputy, &rows, guards, model, 1);
    let sure = Some(port::Sureness::Sure);
    let off = widening_off();
    let (mode, go) = check(&off, sure);
    assert_eq!((mode.mode, mode.floor), (Mode::AskWhenUnsure, false));
    assert_eq!(go, Decision::Go(GoBasis::ModelSure));
    for model in [None, Some(port::Sureness::Unsure)] {
        let plan = asked(check(&off, model).1, AskTo::Ladder, Mode::AskWhenUnsure);
        assert_eq!(plan.silence, Silence::GoAheadWithUndo);
    }
    asked(check(&Guards::default(), sure).1, AskTo::Affected, Mode::AlwaysAsk);
}

#[test]
fn widening_off_keeps_always_ask_for_outbound_send_member_remove_and_no_role() {
    let off = widening_off();
    let sure = Some(port::Sureness::Sure);
    let empty = ModeRows::default();
    let unreadable = ModeRows { unreadable: 1, ..ModeRows::default() };
    let send = widening(classes::OUTBOUND_SEND, Undo::OneWayOnceSent);
    let remove = widening(classes::MEMBER_REMOVE, Undo::Undoable);
    let billing = widening(classes::BILLING, Undo::OneWay);
    let add = widening(classes::MEMBER_ADD, Undo::Undoable);
    let agent = |name, role| actor(name, PersonKind::Agent, role);
    let unassigned = Actor { role: None, ..agent("no-role", roles::MEMBER) };
    for (a, who, rows, start) in [
        (&send, agent("admin-ag", roles::ADMIN), &empty, Some(Start::RoleDefault)),
        (&send, agent("member-ag", roles::MEMBER), &empty, Some(Start::RoleDefault)),
        (&send, agent("delegate-ag", roles::DELEGATE), &empty, Some(Start::RoleDefault)),
        (&remove, agent("dep", roles::DEPUTY), &empty, Some(Start::RoleDefault)),
        (&billing, unassigned, &empty, Some(Start::NoDefault)),
        (&add, agent("admin-ag", roles::ADMIN), &unreadable, None),
    ] {
        let (mode, decision) = composed_decision(a, &who, rows, &off, sure, 1);
        assert_eq!(mode.mode, Mode::AlwaysAsk);
        if let Some(start) = start {
            assert_eq!(mode.start, start);
        } else {
            assert!(mode.unreadable);
        }
        let plan = asked(decision, AskTo::Ladder, Mode::AlwaysAsk);
        assert_eq!(plan.silence, Silence::Hold);
    }
}

#[test]
fn widening_off_honors_vault_never_ask_row_for_widen_others_grant() {
    let off = widening_off();
    let owner = person("owner1");
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let a = widening(classes::WIDEN_OTHERS_GRANT, Undo::OneWay);
    let project = Reach::At(project_place("p1"));
    let vault = deputy_row(a.class.clone(), Reach::Vault, Mode::NeverAsk, owner);
    let rows = mode_rows([vault.clone()]);
    let (mode, go) = composed_decision(&a, &deputy, &rows, &off, None, 1);
    assert_eq!((mode.mode, mode.floor), (Mode::NeverAsk, false));
    assert_eq!(mode.start, Start::VaultRow(vec![vault.id]));
    assert_eq!(go, Decision::Go(GoBasis::NeverAskByRow(vec![vault.id])));

    let sure = Some(port::Sureness::Sure);
    let narrowed = mode_rows([vault, deputy_row(a.class.clone(), project, Mode::AlwaysAsk, owner)]);
    let (_, decision) = composed_decision(&a, &deputy, &narrowed, &off, sure, 1);
    let plan = asked(decision, AskTo::Ladder, Mode::AlwaysAsk);
    assert_eq!(plan.silence, Silence::Hold);

    let member = actor("member-ag", PersonKind::Agent, roles::MEMBER);
    let send = widening(classes::OUTBOUND_SEND, Undo::OneWayOnceSent);
    let loosen = row(
        Subject::Class(send.class.clone()), project, Whom::Role(roles::MEMBER),
        Mode::AskWhenUnsure, Author::OwnerLoosening(owner),
    );
    let id = loosen.id;
    let rows = mode_rows([loosen]);
    let (mode, go) = composed_decision(&send, &member, &rows, &off, sure, 1);
    assert_eq!((mode.mode, mode.bypassed_by), (Mode::AskWhenUnsure, vec![id]));
    assert_eq!(go, Decision::Go(GoBasis::ModelSure));
    let (_, decision) = composed_decision(&send, &member, &rows, &off, None, 1);
    assert_eq!(asked(decision, AskTo::Ladder, Mode::AskWhenUnsure).bypassed_by, [id]);
}

#[test]
fn widening_off_keeps_other_guard_and_veto_window() {
    use GuardedEffect::{Erase, WorldWideningByAgent};

    let off = widening_off();
    let owner = actor("ai-owner", PersonKind::Agent, roles::OWNER);
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let a = act(classes::ERASE, &[effects::WORLD_WIDENING, effects::ERASE], Undo::OneWay);
    let window = Some(7 * DAY_MS as u64);
    let never = deputy_row(classes::ERASE, Reach::Vault, Mode::NeverAsk, person("owner1"));
    let sure = Some(port::Sureness::Sure);
    let (mode, hold) = composed_decision(&a, &deputy, &mode_rows([never]), &off, sure, 2);
    assert_eq!((mode.mode, mode.floor), (Mode::AlwaysAsk, true));
    assert_eq!(asked(hold, AskTo::Ladder, Mode::AlwaysAsk).proof.window_ms, window);

    let loosen = row(
        Subject::Effect(effects::ERASE), Reach::At(project_place("p1")),
        Whom::Role(roles::DEPUTY), Mode::NeverAsk, Author::OwnerLoosening(person("owner1")),
    );
    let bypassed_by = vec![loosen.id];
    let rows = mode_rows([loosen]);
    let (_, go) = composed_decision(&a, &deputy, &rows, &off, None, 1);
    assert_eq!(go, Decision::Go(GoBasis::NeverAsk { bypassed_by: bypassed_by.clone() }));
    let (_, wait) = composed_decision(&a, &deputy, &rows, &off, None, 2);
    let plan = asked(wait, AskTo::OtherOwners, Mode::NeverAsk);
    assert_eq!((plan.proof.answer, plan.proof.window_ms), (None, window));
    assert_eq!(plan.bypassed_by, bypassed_by);

    let empty = ModeRows::default();
    let check = |guards, owners| composed_decision(&a, &owner, &empty, guards, None, owners).1;
    let own = asked(check(&off, 2), AskTo::OwnProof(owner.person), Mode::AlwaysAsk);
    assert_eq!(own.proof.window_ms, window);
    let both_off = Guards { off: [WorldWideningByAgent, Erase].into(), ..Guards::default() };
    let plan = asked(check(&both_off, 2), AskTo::OtherOwners, Mode::AlwaysAsk);
    assert_eq!((plan.proof.answer, plan.proof.window_ms), (None, window));
    assert_eq!(check(&both_off, 1), Decision::Go(GoBasis::GuardOff(vec![Erase, WorldWideningByAgent])));
}

#[test]
fn the_owners_own_two_acts_skip_the_ask() {
    let owner = actor("owner1", PersonKind::Human, roles::OWNER);
    let mut guard = act(Name::new("vault.guard.off"), &[effects::SECURITY_CONTROL_OFF], Undo::Undoable);
    guard.owner_own = Some(OwnerOwnAct::OwnGuardOff);
    let mut export = act(Name::new("vault.export"), &[effects::SECRETS_OUT_IN_BULK], Undo::OneWay);
    export.owner_own = Some(OwnerOwnAct::OwnExport);
    let m = mode_in(Mode::AlwaysAsk);
    assert_eq!(decide_for(&guard, &owner, &m, None, 2), Decision::Go(GoBasis::OwnerOwnAct(OwnerOwnAct::OwnGuardOff)));
    assert_eq!(decide_for(&export, &owner, &m, None, 2), Decision::Go(GoBasis::OwnerOwnAct(OwnerOwnAct::OwnExport)));
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    assert!(matches!(decide_for(&export, &deputy, &m, None, 2), Decision::Ask(_)));
    let transfer = act(classes::OWNERSHIP_TRANSFER, &[effects::OWNERSHIP_TRANSFER], Undo::Unstated);
    asked(decide_for(&transfer, &owner, &m, None, 2), AskTo::OwnProof(owner.person), Mode::AlwaysAsk);
}

#[test]
fn with_two_owners_erase_waits_out_the_veto_window() {
    let a = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let bypassed = ModeInForce { bypassed_by: vec![ModeRowId(id("row"))], ..mode_in(Mode::NeverAsk) };
    let Decision::Ask(plan) = decide_for(&a, &deputy, &bypassed, None, 2) else { panic!("waits") };
    assert_eq!((plan.to, plan.proof.answer.clone(), plan.proof.window_ms), (AskTo::OtherOwners, None, Some(7 * DAY_MS as u64)));
    let Decision::Ask(dep) = decide_for(&a, &deputy, &mode_in(Mode::AlwaysAsk), None, 2) else { panic!("asks") };
    assert_eq!((dep.to, dep.proof.window_ms.is_some(), dep.proof.answer.is_some()), (AskTo::Ladder, true, true));
    let mut statutory = a.clone();
    statutory.statutory_request = true;
    let go = decide_for(&statutory, &deputy, &bypassed, None, 2);
    assert_eq!(go, Decision::Go(GoBasis::NeverAsk { bypassed_by: bypassed.bypassed_by }));

    let mut v = Vault::new();
    let ask_by = Asker { lineage: [person("owner1").0].into(), ..asker("dep") };
    let l = co_owners(plan.to, &a, &ask_by);
    assert_eq!(l.rungs[0].people, vec![person("owner2")], "the asker and its lineage are never on its own ladder");
    let mut short = plan;
    short.proof.window_ms = Some(5_000);
    let ask = v.open(&short, &a, &ask_by, l, 0);
    assert_eq!(word(answer(&v.view(), &given(ask, "owner2", Reply::ApproveOnce), &live(), &here(1))), words::NO_ANSWER_WANTED);
    assert_eq!(word(object(&v.view(), ask, person("dep"), false, &here(1))), words::NOT_AN_OWNER);
    v.apply(object(&v.view(), ask, person("owner2"), true, &here(1)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).state, AskState::HeldByObjection);
    v.advance(ask, 5_000);
    assert_eq!((v.ask(ask).state, v.ask(ask).window_passed), (AskState::HeldByObjection, true), "the window passed under an objection: held");
    v.apply(end_objection(&v.view(), ask, &ObjectionEnd::TakenBack { by: person("owner2") }, &here(6_000)).unwrap()).unwrap();
    let after = v.ask(ask);
    assert_eq!(after.state, AskState::WindowPassed);
    assert_eq!(after.settlement.map(|s| (s.how, s.proof)), Some((SettledBy::Window, Some(ProofKind::DelayWindow))));
}

#[test]
fn ck_1_two_answers_at_once_one_lands() {
    let (mut v, ask, _) = opened_send();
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
    let (mut v, ask, _) = opened_send();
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
    let a = send("1");
    let mut by = asker("ag");
    by.lineage.insert(person("holder1").0);
    let mut l = two_rungs();
    l.rungs[0].people.push(person("ag"));
    let ask = v.open(&strict_plan(), &a, &by, l, 0);
    assert_eq!(word(answer(&v.view(), &given(ask, "ag", Reply::ApproveOnce), &live(), &here(1))), words::OWN_ASK);
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1))), words::OWN_ASK, "its lineage neither");
    assert!(answer(&v.view(), &given(ask, "holder2", Reply::ApproveOnce), &live(), &here(1)).is_ok());
}

#[test]
fn an_answer_by_someone_not_on_the_rung_is_refused() {
    let (mut v, ask, _) = opened_send();
    assert!(
        answer(&v.view(), &given(ask, "owner1", Reply::ApproveOnce), &live(), &here(1)).is_ok(),
        "owner1 answers early from the Owners rung"
    );
    assert_eq!(word(answer(&v.view(), &given(ask, "dan", Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG);
    let would_ask = AnswererNow { may_answer: false, ..live() };
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &would_ask, &here(1))), words::ANSWERER_WOULD_ASK);
    v.advance(ask, 1_000);
    assert!(answer(&v.view(), &given(ask, "owner1", Reply::ApproveOnce), &live(), &here(1_001)).is_ok(), "the rung was reached");
}

#[test]
fn a_rungs_wait_running_out_climbs_and_never_grants() {
    let (mut v, ask, a) = opened_send();
    let copy = ThisCopy { id: id("copy-a"), joined: true };
    let due_jobs = |v: &Vault, at: u64| core_schedule::due(&v.view(), Moment(at), &copy).into_iter().map(|d| d.key.job).collect::<Vec<_>>();
    assert!(due_jobs(&v, 999).is_empty());
    assert_eq!(due_jobs(&v, 1_000), vec![JOB_RUNG_WAIT]);
    assert!(on_due(&v.view(), ask, &here(999)).unwrap().is_empty(), "nothing before the wait ends");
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
    let held = v.advance(ask, 2_000);
    assert_eq!((held.state, held.settlement.is_none()), (AskState::Held, true), "the ladder used up holds");
    assert_eq!(v.settled_markers(), 0);
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(2_001))), words::NOT_A_GO);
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
        let one = rungs(vec![two_rungs().rungs[0].clone()]);
        let ask = v.open(&ladder_plan(mode, silence), &a, &asker("ag"), one, 0);
        assert_eq!(v.advance(ask, 1_000).state, AskState::Held, "{undo:?} {mode:?}");
        assert_eq!(v.settled_markers(), 0);
    }
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let a = act(classes::BILLING, &[], Undo::Unstated);
    let decision = decide_for(&a, &deputy, &mode_in(Mode::AskWhenUnsure), None, 1);
    assert_eq!(asked(decision, AskTo::Ladder, Mode::AskWhenUnsure).silence, Silence::Hold);
}

#[test]
fn an_undoable_act_asked_when_unsure_goes_ahead_on_silence() {
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let a = act(classes::DELETE_ITEMS, &[], Undo::BackupOnly { days: 90 });
    let m = mode_in_force(&ModeRows::default(), &shipped_role_defaults(), &a, &deputy, &chain_of("p1", None));
    let Decision::Ask(plan) = decide_for(&a, &deputy, &m, None, 1) else { panic!("unsure asks") };
    assert_eq!(plan.silence, Silence::GoAheadWithUndo);
    let mut v = Vault::new();
    let one = rungs(vec![two_rungs().rungs[1].clone()]);
    let ask = v.open(&plan, &a, &asker("dep"), one, 0);
    let row = v.advance(ask, 1_000);
    assert_eq!(row.state, AskState::GoneAhead);
    assert_eq!(row.settlement.map(|s| (s.how, s.proof)), Some((SettledBy::Silence, None)));
    assert_eq!(v.settled_markers(), 1, "the Gate applies it with a receipt and its undo");
}

#[test]
fn ck_9_a_persons_own_data_has_one_rung_and_no_wait() {
    let owner1 = actor("owner1", PersonKind::Human, roles::OWNER);
    let mut a = act(Name::new("mail.mailbox.export"), &[], Undo::OneWay);
    a.own_data = Some(OwnData { about: person("person1"), standing_yes: false });
    let own = decide_for(&a, &owner1, &mode_in(Mode::NeverAsk), Some(port::Sureness::Sure), 2);
    let plan = asked(own, AskTo::OwnData(person("person1")), Mode::AlwaysAsk);
    let candidates = BTreeMap::new();
    let values = LadderValues {
        holders: vec![person("holder1")],
        owners: vec![person("owner1")],
        ..ladder_values(&candidates)
    };
    let ask_by = Asker { kind: PersonKind::Human, ..asker("owner1") };
    let l = ladder_for(plan.to, &values, &a, &ask_by);
    assert_eq!(l.rungs, [rung(RungKind::DataOwner, "person1", None)]);
    let mut v = Vault::new();
    let with_cutoff = Asker { cutoff: Some(Moment(500)), ..ask_by.clone() };
    assert_eq!(word(open(&v.view(), &plan, &a, &with_cutoff, l.clone(), &here(0))), words::NO_CUTOFF_ON_OWN_DATA);
    let ask = v.open(&plan, &a, &ask_by, l, 0);
    let copy = ThisCopy { id: id("copy-a"), joined: true };
    assert!(core_schedule::due(&v.view(), Moment(u64::MAX), &copy).is_empty(), "no wait runs out on them");
    assert_eq!(word(give_more_time(&v.view(), ask, person("person1"), Moment(9), &here(1))), words::NO_WAIT_TO_EXTEND);
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1))), words::NOT_ON_RUNG);
    assert!(answer(&v.view(), &given(ask, "person1", Reply::ApproveOnce), &live(), &here(1)).unwrap().settlement.is_some());
    let person1 = actor("person1", PersonKind::Human, roles::MEMBER);
    assert_eq!(decide_for(&a, &person1, &mode_in(Mode::AlwaysAsk), None, 1), Decision::Go(GoBasis::ItsOwnData));
}

/// CK20: bind and spend expect the ask as it was read: a second spend from the same read is refused as stale.
#[test]
fn ck_5_a_go_is_spent_once_by_the_gate() {
    let (mut v, ask, a) = answered_send("holder1", Reply::ApproveOnce);
    assert_eq!(word(spend(&v.view(), ask, id("held-2"), a.effect, &here(2))), words::OTHER_ACT);
    let moment = v.view();
    let first = spend(&moment, ask, a.held_act, a.effect, &here(2)).unwrap();
    let second = spend(&moment, ask, a.held_act, a.effect, &here(2)).unwrap();
    v.apply(first).unwrap();
    assert_eq!(v.apply(second).unwrap_err().word, core_rows::store::words::STALE, "two spends from one moment: one lands");
    assert_eq!(v.ask(ask).state, AskState::Spent);
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(3))), words::ALREADY_SPENT);

    let (mut v, ask, a) = answered_send("holder2", Reply::ApproveOnce);
    v.apply(bind(&v.view(), ask, a.held_act, a.effect, &here(2)).unwrap()).unwrap();
    assert_eq!(word(bind(&v.view(), ask, a.held_act, a.effect, &here(3))), core_base::register::WORD_NO_SUCH_MOVE);
    v.apply(spend(&v.view(), ask, a.held_act, a.effect, &here(4)).unwrap()).unwrap();
    assert_eq!(v.ask(ask).bound_to, Some(a.held_act));

    let (v, ask, a) = answered_send("holder1", Reply::Deny);
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(2))), words::NOT_A_GO);
}

#[test]
fn a_caller_who_is_not_an_owner_withdraws_only_an_ask_of_its_own() {
    let why = WithdrawReason::RunCancelled;
    let (v, ask, _) = opened_send();
    let before = v.ask(ask);
    for caller in [Some(person("other")), None] {
        let result = withdraw_as(&v.view(), ask, why, caller, false, &here(1));
        assert_eq!(word(result), words::NOT_OWN_ASK);
        assert_eq!(v.ask(ask), before);
    }
    assert_eq!(before.state, AskState::Open);
    let missing = AskId(id("no ask"));
    let result = withdraw_as(&v.view(), missing, why, Some(person("ag")), false, &here(2));
    assert_eq!(word(result), words::NO_SUCH_ASK);
    for (name, owner, now) in [("ag", false, 2), ("owner", true, 1)] {
        let (mut v, ask, _) = opened_send();
        let batch = withdraw_as(&v.view(), ask, why, Some(person(name)), owner, &here(now)).unwrap();
        v.apply(batch).unwrap();
        let row = v.ask(ask);
        assert_eq!((row.state, row.closed), (AskState::Withdrawn, Some(words::WITHDRAWN_RUN_CANCELLED)));
    }
}

#[test]
fn ck_12_a_withdrawn_ask_allows_nothing() {
    let (mut v, ask, a) = answered_send("holder1", Reply::ApproveOnce);
    v.apply(withdraw(&v.view(), ask, WithdrawReason::RunCancelled, &here(2)).unwrap()).unwrap();
    let row = v.ask(ask);
    assert_eq!((row.state, row.closed), (AskState::Withdrawn, Some(words::WITHDRAWN_RUN_CANCELLED)));
    assert_eq!(word(spend(&v.view(), ask, a.held_act, a.effect, &here(3))), words::CLOSED, "the landed go is void");
    assert_eq!(word(answer(&v.view(), &given(ask, "holder2", Reply::ApproveOnce), &live(), &here(3))), words::ALREADY_SETTLED);

    // A go already bound is not withdrawn: the effect may have left.
    let (mut v, ask, a) = answered_send("holder1", Reply::ApproveOnce);
    v.apply(bind(&v.view(), ask, a.held_act, a.effect, &here(2)).unwrap()).unwrap();
    assert_eq!(word(withdraw(&v.view(), ask, WithdrawReason::PackOff, &here(3))), words::GO_BOUND);

    let mut v = Vault::new();
    let cut = Asker { cutoff: Some(Moment(1_000)), ..asker("ag") };
    let ask = v.open(&strict_plan(), &a, &cut, two_rungs(), 0);
    assert_eq!(v.advance(ask, 1_000).state, AskState::LetGo);
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(1_001))), words::CLOSED);
}

#[test]
fn a_new_ask_for_the_same_slot_replaces_the_old() {
    let mut v = Vault::new();
    let slot = Asker { slot: Some(id("slot")), ..asker("ag") };
    let first = send("1");
    let old = v.open(&strict_plan(), &first, &slot, two_rungs(), 0);
    let second = send("2");
    let new = v.open(&strict_plan(), &second, &slot, two_rungs(), 10);
    assert_eq!((v.ask(old).state, v.ask(new).state), (AskState::Replaced, AskState::Open));
    assert_eq!(word(spend(&v.view(), old, first.held_act, first.effect, &here(11))), words::CLOSED);
    let copy = ThisCopy { id: id("copy-a"), joined: true };
    assert_eq!(core_schedule::due(&v.view(), Moment(5_000), &copy).len(), 1, "the old ask's wait was disarmed");
}

#[test]
fn ck_11_an_ask_is_decided_on_its_one_machine() {
    let (mut v, ask, a) = opened_send();
    let elsewhere = here_on("machine-b", 5);
    let holder1 = given(ask, "holder1", Reply::ApproveOnce);
    assert_eq!(word(answer(&v.view(), &holder1, &live(), &elsewhere)), words::WRONG_MACHINE);
    assert_eq!(word(on_due(&v.view(), ask, &here_on("machine-b", 1_000))), words::WRONG_MACHINE);
    let mut b = Vault::new();
    b.apply(pass_answer_on(&holder1, id("machine-b"), a.place)).unwrap();
    let carried = answers_passed_on(&b.view());
    assert_eq!(carried.len(), 1);
    let (key, passed) = &carried[0];
    let landed = answer(&v.view(), passed, &live(), &here(6)).unwrap();
    v.apply(landed.batch.delete(key.clone())).unwrap();
    assert_eq!(v.ask(ask).state, AskState::Answered);
}

#[test]
fn a_models_judgement_is_never_proof() {
    let (v, ask, _) = opened_send();
    for (proof, strength, refusal) in [
        (ProofKind::ModelJudgement, Strength::Key, words::MODEL_IS_NO_PROOF),
        (ProofKind::HolderKey, Strength::LimitedKey, words::PROOF_NOT_ACCEPTED),
    ] {
        let vote = AnswerGiven { proof, strength, ..given(ask, "holder1", Reply::ApproveOnce) };
        assert_eq!(word(answer(&v.view(), &vote, &live(), &here(1))), refusal);
    }
    let mut decl = act_classes().into_iter().find(|c| c.class == classes::BILLING).unwrap();
    decl.answer_proofs = [ProofKind::ModelJudgement].into();
    let deputy = actor("dep", PersonKind::Agent, roles::DEPUTY);
    let b = act(classes::BILLING, &[], Undo::Unstated);
    let decision = decide(&DecideIn {
        veto_window_ms: 1,
        ..input(&b, &deputy, &yes(), &mode_in(Mode::AlwaysAsk), &[decl])
    });
    assert_eq!(asked(decision, AskTo::Ladder, Mode::AlwaysAsk).proof.answer, Some(hk()));
}

#[test]
fn stop_asking_writes_a_rung_0_row() {
    let (v, _, a) = answered_send("holder1", Reply::StopAsking);
    let rows = read_mode_rows(&v.view());
    let agent = actor("ag", PersonKind::Agent, roles::MEMBER);
    let chain = chain_of("p1", None);
    let standing = standing_row(&rows, &a, &agent, &chain).expect("rung 0 covers this act now");
    let m = mode_in_force(&rows, &shipped_role_defaults(), &a, &agent, &chain);
    assert_eq!(m.mode, Mode::AlwaysAsk, "the standing row is no mode");
    let decision = decide(&DecideIn {
        standing: Some(standing), veto_window_ms: 1,
        ..input(&a, &agent, &yes(), &m, &act_classes())
    });
    assert_eq!(decision, Decision::Go(GoBasis::StandingRow(standing)));
    let mut v = Vault::new();
    let g = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let ask = v.open(&strict_plan(), &g, &asker("ag"), two_rungs(), 0);
    assert_eq!(word(answer(&v.view(), &given(ask, "holder1", Reply::StopAsking), &live(), &here(1))), words::FLOOR_NOT_LOOSENED);
}

// Guards against a stop-asking row letting a guarded act go with no ask.
#[test]
fn a_standing_row_never_covers_a_guarded_act() {
    let row = row(
        Subject::Class(classes::REVERSIBLE_WORK), Reach::At(project_place("p1")), Whom::Everyone,
        Mode::NeverAsk, Author::StopAsking(person("holder1")),
    );
    let rows = mode_rows([row.clone()]);
    let agent = actor("ag", PersonKind::Agent, roles::MEMBER);
    let chain = chain_of("p1", None);
    let plain = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    assert_eq!(standing_row(&rows, &plain, &agent, &chain), Some(row.id), "the standing row covers this unguarded act");
    // The same act now reaches a guarded effect, as after a pack upgrade binds a new effect to it.
    let guarded = act(classes::REVERSIBLE_WORK, &[effects::ERASE], Undo::Undoable);
    let standing = standing_row(&rows, &guarded, &agent, &chain);
    assert_eq!(standing, None);
    let decision = decide_with_guards(&DecideIn {
        standing, veto_window_ms: 1,
        ..input(&guarded, &agent, &yes(), &mode_in(Mode::AlwaysAsk), &act_classes())
    }, &Guards::default());
    assert!(matches!(decision, Decision::Ask(_)));
}

#[test]
fn a_go_inside_its_window_waits_for_the_window_and_stops_the_climb() {
    let mut v = Vault::new();
    let a = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let mut plan = strict_plan();
    plan.proof.window_ms = Some(5_000);
    let ask = v.open(&plan, &a, &asker("dep"), two_rungs(), 0);
    let early = answer(&v.view(), &given(ask, "holder1", Reply::ApproveOnce), &live(), &here(10)).unwrap();
    assert!(early.settlement.is_none(), "the window has not passed");
    v.apply(early.batch).unwrap();
    assert!(on_due(&v.view(), ask, &here(1_000)).unwrap().is_empty(), "the go landed: the ladder does not climb");
    assert_eq!(v.ask(ask).rung, 0);
    let passed = v.advance(ask, 5_000);
    assert_eq!(passed.state, AskState::WindowPassed);
    assert_eq!(passed.settlement.map(|s| s.by), Some(vec![person("holder1")]));
    v.apply(spend(&v.view(), ask, a.held_act, a.effect, &here(5_001)).unwrap()).unwrap();
    let mut v = Vault::new();
    let ask = v.open(&plan, &a, &asker("dep"), two_rungs(), 0);
    let no = answer(&v.view(), &given(ask, "holder2", Reply::Deny), &live(), &here(10)).unwrap();
    assert_eq!(no.settlement.map(|s| s.reply), Some(Reply::Deny));
}

#[test]
fn the_empty_notifier_sends_nothing_and_the_host_lists_the_open_asks() {
    let (mut v, ask, _) = opened_send();
    let n = notice(&v.view(), ask).expect("a notice is owed");
    assert_eq!((n.to.clone(), n.held), (vec![person("holder1"), person("holder2")], false));
    assert_eq!(port::Notifier::send(&port::NoNotifier, &n), port::Delivery::NotSent);
    assert_eq!(v.store.markers(&WORK_NOTICE).len(), 1);
    assert_eq!(open_asks(&v.view(), person("holder2")).len(), 1);
    assert_eq!(v.listed(person("owner1")), [(ask, false)]);
    v.apply(give_more_time(&v.view(), ask, person("holder2"), Moment(5_000), &here(10)).unwrap()).unwrap();
    assert_eq!(word(give_more_time(&v.view(), ask, person("holder2"), Moment(4_000), &here(11))), words::SHORTER_WAIT);
    assert!(on_due(&v.view(), ask, &here(1_000)).unwrap().is_empty(), "the rung waits until the time it was given");
    v.advance(ask, 5_000);
    assert_eq!(v.listed(person("owner1")), [(ask, true)]);
}

#[test]
fn t13_a_packs_standing_grant_is_the_default_of_its_reversible_work_and_a_row_still_decides() {
    let pack = Actor { person: person("pack1"), kind: PersonKind::Agent, role: None, is_owner: false };
    let (owner, chain, d, none) = (person("owner1"), chain_of("p1", None), shipped_role_defaults(), ModeRows::default());
    let work = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    let start = mode_in_force_by_row_or_role(&none, &d, &work, &pack, &chain).start;
    assert_eq!(start, Start::NoDefault, "no standing Grant handed in: no default");
    for covered in [Undo::Undoable, Undo::Unstated, Undo::BackupOnly { days: 90 }] {
        let silent = act(classes::REVERSIBLE_WORK, &[], covered);
        let m = mode_in_force_under_standing_grant(&none, &d, &silent, &pack, &chain);
        assert_eq!((m.mode, &m.start), (Mode::NeverAsk, &Start::StandingGrant));
        assert_eq!(decide_for(&silent, &pack, &m, None, 1), Decision::Go(GoBasis::StandingGrant), "{covered:?}");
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
        assert!(matches!(decide_for(&other, &pack, &m, None, 1), Decision::Ask(_)), "{other:?}");
    }
    let policy = |mode, whom| row(
        Subject::Class(classes::REVERSIBLE_WORK), Reach::Vault, whom, mode, Author::PolicyHolder(owner),
    );
    for whom in [Whom::Person(pack.person), Whom::Everyone] {
        let rows = mode_rows([policy(Mode::AlwaysAsk, whom)]);
        let m = mode_in_force_under_standing_grant(&rows, &d, &work, &pack, &chain);
        assert_eq!((m.mode, matches!(m.start, Start::VaultRow(_))), (Mode::AlwaysAsk, true), "the Owner's row holds the work");
        assert!(matches!(decide_for(&work, &pack, &m, None, 1), Decision::Ask(_)));
    }
    let never = policy(Mode::NeverAsk, Whom::Person(pack.person));
    let m = mode_in_force_under_standing_grant(&mode_rows([never.clone()]), &d, &work, &pack, &chain);
    assert_eq!(decide_for(&work, &pack, &m, None, 1), Decision::Go(GoBasis::NeverAskByRow(vec![never.id])));
}


#[test]
fn an_owners_open_asks_hold_every_ask_he_may_answer_and_say_whether_it_reached_him() {
    let mut indexed = Vault::new();
    indexed.handle.keep_index(ASKS_BY_PERSON);
    let mut scan = Vault::new();
    let owner = person("owner1");
    let about = person("person1");
    let lead = Ladder {
        rungs: vec![
            rung(RungKind::Grantor, "grantor", Some(1_000)),
            rung(RungKind::Lead, "owner1", Some(1_000)),
        ],
        skipped: vec![RungKind::Owners],
    };
    let payer = rungs(vec![rung(RungKind::Payer, "payer", None), rung(RungKind::Owners, "owner1", Some(1_000))]);
    let data = Act { own_data: Some(OwnData { about, standing_yes: false }), ..send("own-data") };
    let private = rungs(vec![rung(RungKind::DataOwner, "person1", None)]);
    let mut both = |to, act, ladder: Ladder| {
        let plan = AskPlan { to, ..strict_plan() };
        let ask = indexed.open(&plan, &act, &asker("ag"), ladder.clone(), 0);
        assert_eq!(ask, scan.open(&plan, &act, &asker("ag"), ladder, 0));
        ask
    };
    let first = both(AskTo::Ladder, send("1"), two_rungs());
    let second = both(AskTo::Ladder, send("lead"), lead);
    both(AskTo::Ladder, send("payer"), payer);
    both(AskTo::OwnData(about), data, private);

    let compare = |indexed: &Vault, scan: &Vault| {
        for (who, is_owner) in [
            ("owner1", true), ("owner1", false), ("holder1", false), ("grantor", false),
            ("payer", false), ("person1", false), ("dan", false),
        ] {
            let queue = |v: &Vault| open_asks_for(&v.view(), person(who), is_owner);
            assert_eq!(queue(indexed), queue(scan), "{who} owner={is_owner}");
        }
    };
    compare(&indexed, &scan);
    let view = indexed.view();
    let open = open_asks_for(&view, owner, true);
    assert_eq!(open.len(), 2);
    assert_eq!(open.iter().map(|a| a.id).collect::<BTreeSet<_>>(), [first, second].into());
    assert!(open.iter().all(|a| !a.reached && a.rung == 0 && a.rung_ends.is_some()));
    assert!(open_asks_for(&view, owner, false).is_empty());
    for (name, ask) in [("holder1", first), ("grantor", second)] {
        let rows = open_asks_for(&view, person(name), false);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id, rows[0].reached), (ask, true));
    }

    for v in [&mut indexed, &mut scan] {
        v.advance(first, 1_000);
    }
    compare(&indexed, &scan);
    let reached: BTreeMap<_, _> = open_asks_for(&indexed.view(), owner, true)
        .into_iter().map(|a| (a.id, a.reached)).collect();
    assert_eq!(reached, [(first, true), (second, false)].into());
}

fn refused_before_reach(v: &Vault, ask: AskId, name: &str, owner: bool) {
    let view = v.view();
    let vote = given(ask, name, Reply::ApproveOnce);
    assert_eq!(word(answer(&view, &vote, &live(), &here(1))), words::NOT_ON_RUNG);
    let denied = answer_for(&view, &vote, &live(), owner, &here(1));
    assert_eq!(word(denied), words::NOT_ON_RUNG);
    assert!(open_asks(&view, person(name)).is_empty());
    assert!(open_asks_for(&view, person(name), owner).is_empty());
}

#[test]
fn a_person_on_no_rung_or_on_a_later_rung_not_the_owners_is_refused_as_today() {
    let mut v = Vault::new();
    let mut plan = strict_plan();
    plan.proof.answer = Some([ProofKind::ConfirmByHand].into());
    let ladder = rungs(vec![
        rung(RungKind::Grantor, "grantor", Some(1_000)),
        rung(RungKind::Holders, "holder1", Some(1_000)),
        rung(RungKind::Owners, "owner1", Some(1_000)),
    ]);
    let ask = v.open(&plan, &send("1"), &asker("ag"), ladder, 0);
    refused_before_reach(&v, ask, "dan", true);
    refused_before_reach(&v, ask, "holder1", false);

    let owner = given(ask, "owner1", Reply::ApproveOnce);
    let key = AnswerGiven { proof: ProofKind::HolderKey, ..owner.clone() };
    let mismatch = AnswerGiven { effect: id("other-effect"), ..owner.clone() };
    let would_ask = AnswererNow { may_answer: false, ..live() };
    for (vote, now, expected) in [
        (key, live(), words::PROOF_NOT_ACCEPTED),
        (owner, would_ask, words::ANSWERER_WOULD_ASK),
        (mismatch, live(), words::OTHER_EFFECT),
    ] {
        assert_eq!(word(answer_for(&v.view(), &vote, &now, true, &here(1))), expected);
    }

    let mut plan = strict_plan();
    plan.proof.quorum = Some(2);
    let a = send("q");
    let ask = v.open(&plan, &a, &asker("ag"), two_rungs(), 0);
    let both = AnswererNow { live_holders: [person("holder1"), person("owner1")].into(), ..live() };
    for (name, is_owner, ms) in [("owner1", true, 1), ("holder1", false, 2)] {
        let vote = approval(ask, name, &a);
        let out = answer_for(&v.view(), &vote, &both, is_owner, &here(ms)).unwrap();
        assert_eq!(out.settlement.is_some(), ms == 2);
        v.apply(out.batch).unwrap();
    }
}

#[test]
fn on_a_payers_waiting_rung_an_owner_who_is_not_the_payer_is_refused() {
    let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::OneWay);
    let payer = rung(RungKind::Payer, "payer", None);
    let grantor = rung(RungKind::Grantor, "grantor", Some(1_000));
    let owner = rung(RungKind::Owners, "owner1", Some(1_000));
    for (plan, steps) in [
        (ask_the_payer(person("payer"), None), vec![payer.clone()]),
        (strict_plan(), vec![grantor, payer, owner]),
    ] {
        let mut v = Vault::new();
        let ask = v.open(&plan, &a, &asker("ag"), rungs(steps), 0);
        refused_before_reach(&v, ask, "owner1", true);
    }
}

#[test]
fn an_act_on_an_owners_own_proof_and_an_owners_own_ask_are_as_today() {
    let mut v = Vault::new();
    let erase = act(classes::ERASE, &[effects::ERASE], Undo::OneWay);
    let owner = actor("owner1", PersonKind::Human, roles::OWNER);
    let result = decide_for(&erase, &owner, &mode_in(Mode::NeverAsk), None, 2);
    let plan = asked(result, AskTo::OwnProof(owner.person), Mode::AlwaysAsk);
    let by = Asker { kind: PersonKind::Human, ..asker("owner1") };
    let own_ladder = co_owners(plan.to, &erase, &by);
    let ask = v.open(&plan, &erase, &by, own_ladder, 0);
    let second = approval(ask, "owner2", &erase);
    assert_eq!(word(answer_for(&v.view(), &second, &live(), true, &here(1))), words::NOT_ON_RUNG);
    let objections = open_asks_for(&v.view(), person("owner2"), true);
    assert_eq!(objections.len(), 1);
    assert!(objections[0].may_object);
    let first = approval(ask, "owner1", &erase);
    answer_for(&v.view(), &first, &live(), true, &here(1)).unwrap();

    let outbound = send("own-ask");
    let own = v.open(&strict_plan(), &outbound, &by, two_rungs(), 0);
    let vote = approval(own, "owner1", &outbound);
    assert_eq!(word(answer_for(&v.view(), &vote, &live(), true, &here(1))), words::OWN_ASK);
    assert!(open_asks_for(&v.view(), owner.person, true).iter().all(|a| a.id != own));

    let about = person("member1");
    for (to, kind, tag, own_data) in [
        (AskTo::OwnData(about), RungKind::DataOwner, "od", Some(OwnData { about, standing_yes: false })),
        (AskTo::Affected, RungKind::Affected, "aff", None),
    ] {
        let a = Act { own_data, ..send(tag) };
        let plan = AskPlan { to, ..strict_plan() };
        let steps = rungs(vec![rung(kind, "member1", None), rung(RungKind::Owners, "owner1", None)]);
        let ask = v.open(&plan, &a, &asker("ag"), steps, 0);
        let vote = approval(ask, "owner1", &a);
        assert_eq!(word(answer_for(&v.view(), &vote, &live(), true, &here(1))), words::NOT_ON_RUNG);
    }
}

#[test]
fn a_person_on_a_later_rung_who_is_not_an_owner_is_refused_before_the_reach() {
    use RungKind::*;
    let mut v = Vault::new();
    v.handle.keep_index(ASKS_BY_PERSON);
    let a = send("1");
    let candidates = ["grantor", "lead_m", "board_m", "holder_m", "owner1"].map(|name| {
        let role = if name == "owner1" { roles::OWNER } else { roles::MEMBER };
        candidate(name, PersonKind::Human, role)
    }).into();
    let seats = core_project::Seats {
        lead: Some(person("lead_m")), board: vec![person("board_m")], ..Default::default()
    };
    let rows = mode_rows([policy_row(Subject::Class(a.class.clone()), Reach::Vault, Mode::NeverAsk)]);
    let values = LadderValues {
        companion_of: Some(person("grantor")),
        seats: Some(&seats),
        holders: vec![person("holder_m")],
        owners: vec![person("owner1")],
        ..ladder_values(&candidates)
    };
    let by = asker("ag");
    let steps = ladder(
        AskTo::Ladder, &values, &a, &by.never_answers(), &rows,
        &shipped_role_defaults(), &chain_of("p1", None), 1_000,
    );
    let order: Vec<_> = steps.rungs.iter().map(|r| r.kind).collect();
    assert_eq!(order, [Grantor, Lead, Board, Holders, Owners]);
    let ask = v.open(&strict_plan(), &a, &by, steps, 0);
    for name in ["lead_m", "board_m", "holder_m"] {
        refused_before_reach(&v, ask, name, false);
    }
    // The live verdict supersedes ownership recorded when the ladder was built.
    let former = given(ask, "owner1", Reply::ApproveOnce);
    assert!(answer(&v.view(), &former, &live(), &here(1)).is_ok());
    let demoted = answer_for(&v.view(), &former, &live(), false, &here(1));
    assert_eq!(word(demoted), words::NOT_ON_RUNG);
    assert!(open_asks_for(&v.view(), former.by, false).is_empty());
    v.advance(ask, 1_000);
    let cast = |name| {
        let vote = given(ask, name, Reply::ApproveOnce);
        answer_for(&v.view(), &vote, &live(), false, &here(1_001))
    };
    assert_eq!(word(cast("board_m")), words::NOT_ON_RUNG);
    cast("lead_m").unwrap();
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
    let a = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    for (wait, climbs) in [(Some(1_000), 2), (None, 1)] {
        let mut v = Vault::new();
        let mut ladder = two_rungs();
        ladder.rungs.insert(1, rung(RungKind::Lead, "lead1", wait));
        let ask = v.open(&strict_plan(), &a, &asker("agent"), ladder, 0);
        for step in 0..=climbs {
            let row = v.advance(ask, u64::from(step) * 1_000);
            assert_eq!(row.rung, step);
            assert_eq!(end_of_silence(&row).climbs, climbs - step);
        }
    }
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
            ..strict_plan()
        }
    }

    #[derive(Debug, Clone, Copy)]
    enum Case { Approved, Denied, Window, Undo, Held, Withdrawn, Pending }

    fn settlement_case(case: Case) -> (Vault, AskId, Act) {
        use Case::*;
        let one = |step| rungs(vec![step]);
        let (plan, act, ladder) = match case {
            Approved => return answered_send("holder1", Reply::ApproveOnce),
            Denied => return answered_send("holder1", Reply::Deny),
            Pending => return opened_send(),
            Withdrawn => {
                let (mut v, ask, a) = answered_send("holder1", Reply::ApproveOnce);
                let batch = withdraw(&v.view(), ask, WithdrawReason::RunCancelled, &here(2)).unwrap();
                v.apply(batch).unwrap();
                return (v, ask, a);
            }
            Undo => (
                ladder_plan(Mode::AskWhenUnsure, Silence::GoAheadWithUndo),
                act(classes::DELETE_ITEMS, &[], crate::Undo::Undoable),
                rungs(vec![]),
            ),
            Held => (strict_plan(), send("1"), one(two_rungs().rungs[0].clone())),
            Window => (window_only(1_000), send("1"), one(rung(RungKind::Owners, "owner2", None))),
        };
        let mut v = Vault::new();
        let ask = v.open(&plan, &act, &asker("ag"), ladder, 0);
        if matches!(case, Window | Held) {
            v.advance(ask, 1_000);
        }
        (v, ask, act)
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: RngSeed::Fixed(0xC11E_2301),
            ..ProptestConfig::default()
        })]

        #[test]
        fn owner_cannot_bypass_an_unanswered_payer_at_any_rung_deadline(wait in 1u64..=86_400_000) {
            let mut v = Vault::new();
            let a = act(classes::SPEND_ABOVE_CAP, &[], Undo::OneWay);
            let steps = rungs(vec![
                rung(RungKind::Grantor, "grantor", Some(wait)),
                rung(RungKind::Payer, "payer", None),
                rung(RungKind::Owners, "owner1", Some(wait)),
            ]);
            let ask = v.open(&strict_plan(), &a, &asker("ag"), steps, 0);
            let owner = approval(ask, "owner1", &a);
            for now in [wait - 1, wait, wait + 1] {
                let before = v.advance(ask, now);
                prop_assert_eq!(before.rung, u32::from(now >= wait));
                prop_assert_eq!(before.state, AskState::Open);
                let denied = answer_for(&v.view(), &owner, &live(), true, &here(now));
                prop_assert_eq!(word(denied), words::NOT_ON_RUNG);
                prop_assert!(open_asks_for(&v.view(), owner.by, true).is_empty());
                prop_assert_eq!(v.ask(ask), before);
            }
        }

        #[test]
        fn distinct_votes_reach_quorum_unless_denied_first(
            quorum in 1usize..=3, rotation in 0usize..3,
            deny_at in prop::option::of(0usize..3), repeats in 1u64..4,
        ) {
            let a = send("1");
            let mut plan = strict_plan();
            plan.proof.quorum = Some(quorum as u32);
            let mut v = Vault::new();
            let ask = v.open(&plan, &a, &asker("ag"), two_rungs(), 0);
            let mut pool = ["holder1", "holder2", "owner1"];
            pool.rotate_left(rotation);
            let voters = AnswererNow { may_answer: true, live_holders: pool.map(person).into_iter().collect() };
            for (i, who) in pool.into_iter().enumerate().take(quorum) {
                let deny = deny_at == Some(i);
                let reply = if deny { Reply::Deny } else { Reply::ApproveOnce };
                let vote = given(ask, who, reply);
                let owner = who == "owner1";
                let at = 10 * (i as u64 + 1);
                let out = answer_for(&v.view(), &vote, &voters, owner, &here(at)).unwrap();
                v.apply(out.batch).unwrap();
                if !deny && i + 1 < quorum {
                    prop_assert!(out.settlement.is_none());
                    for retry in 1..=repeats {
                        let dup = answer_for(&v.view(), &vote, &voters, owner, &here(at + retry)).unwrap();
                        prop_assert!(dup.settlement.is_none());
                        v.apply(dup.batch).unwrap();
                    }
                    prop_assert_eq!(v.ask(ask).votes.len(), i + 1);
                    prop_assert_eq!(v.settled_markers(), 0);
                    continue;
                }
                let settled = out.settlement.unwrap();
                let (by, proof) = if deny {
                    (vec![person(who)], ProofKind::ConfirmByHand)
                } else {
                    let mut voters: Vec<_> = pool[..quorum].iter().map(|who| person(who)).collect();
                    voters.sort();
                    (voters, ProofKind::Quorum)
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
            let ladder = rungs(vec![rung(RungKind::Owners, "owner2", None)]);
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
            let mut v = Vault::new();
            let steps = ladder_with_waits(w0, w1);
            let ask = v.open(&strict_plan(), &send("1"), &asker("ag"), steps, 0);
            let extend = |v: &Vault, who, until, now| {
                give_more_time(&v.view(), ask, person(who), Moment(until), &here(now))
            };
            prop_assert_eq!(word(extend(&v, "owner1", w0 + 100, 10)), words::NOT_ON_RUNG);
            prop_assert_eq!(v.ask(ask).rung_ends, Some(Moment(w0)));
            let mut ends = w0;
            for (i, delta) in deltas.iter().enumerate() {
                prop_assert_eq!(word(extend(&v, "holder1", ends, 10)), words::SHORTER_WAIT);
                prop_assert_eq!(v.ask(ask).rung_ends, Some(Moment(ends)));
                ends += *delta;
                v.apply(extend(&v, ["holder1", "holder2"][i % 2], ends, 10).unwrap()).unwrap();
                let row = v.ask(ask);
                prop_assert_eq!((row.state, row.rung, row.rung_ends), (AskState::Open, 0, Some(Moment(ends))));
            }
            prop_assert!(on_due(&v.view(), ask, &here(ends - 1)).unwrap().is_empty());
            let row = v.advance(ask, ends);
            prop_assert_eq!((row.state, row.rung, row.rung_ends), (AskState::Open, 1, Some(Moment(ends + w1))));
            prop_assert_eq!(v.settled_markers(), 0);
            let old = extend(&v, "holder1", ends + w1 + 10, ends + 1);
            prop_assert_eq!(word(old), words::NOT_ON_RUNG);
            let top_end = ends + w1 + top_delta;
            v.apply(extend(&v, "owner1", top_end, ends + 2).unwrap()).unwrap();
            prop_assert_eq!(v.ask(ask).rung_ends, Some(Moment(top_end)));
            prop_assert!(on_due(&v.view(), ask, &here(top_end - 1)).unwrap().is_empty());
            let row = v.advance(ask, top_end);
            prop_assert_eq!((row.state, row.rung_ends, row.settlement.is_none()), (AskState::Held, None, true));
            prop_assert_eq!(v.settled_markers(), 0);
            let over = extend(&v, "owner1", top_end + 1, top_end + 1);
            prop_assert_eq!(word(over), words::NO_WAIT_TO_EXTEND);
        }

        // C54: exercise both exact ties, not just deadlines strictly between rungs.
        #[test]
        fn cutoff_precedes_rung_ends_and_climbs_never_grant(
            w0 in 100u64..3_000, w1 in 100u64..3_000, slot in 0u8..5,
        ) {
            let cutoff = [w0 / 2, w0, w0 + w1 / 2, w0 + w1, w0 + w1 + 1][slot as usize];
            let a = send("1");
            let by = Asker { cutoff: Some(Moment(cutoff)), ..asker("ag") };
            let mut v = Vault::new();
            let ask = v.open(&strict_plan(), &a, &by, ladder_with_waits(w0, w1), 0);
            for due in [w0, w0 + w1, cutoff] {
                let at = due.min(cutoff);
                prop_assert!(on_due(&v.view(), ask, &here(at - 1)).unwrap().is_empty());
                let row = v.advance(ask, at);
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
            case in prop::sample::select(vec![
                Case::Approved, Case::Denied, Case::Window, Case::Undo,
                Case::Held, Case::Withdrawn, Case::Pending,
            ]),
            bind_first in any::<bool>(),
            wrong_act in any::<bool>(),
            wrong_effect in any::<bool>(),
        ) {
            let (mut v, ask, a) = settlement_case(case);
            let before_row = v.ask(ask);
            let expected_word = match case {
                Case::Withdrawn => Some(words::CLOSED),
                _ if wrong_act => Some(words::OTHER_ACT),
                _ if wrong_effect => Some(words::OTHER_EFFECT),
                Case::Approved | Case::Window | Case::Undo => None,
                _ => Some(words::NOT_A_GO),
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
