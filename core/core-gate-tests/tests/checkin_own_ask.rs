//! `checkin.own_ask_state` reports the state or terminal end of the proved caller's own ask on this
//! machine and nothing about any other person's ask, without naming who answered, a vote, a
//! rung, or the held act's input.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{
    AskId, AskState, Here, ProofKind, Reply, SettledBy, Settlement, TABLE_ASK, WithdrawReason,
};
use core_decls::grant::{Holder, pack_holder, powers, roles};
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::{HandedValue, read_held};
use core_gate::commit::commit_at;
use core_gate::core_body::all as core_verbs;
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, AskArgs, LET_GO, OPEN_ASKS, OWN_ASK_STATE, OWN_HELD_ACTS, OpenAskSeen,
    OwnAskSeen, OwnHeldActSeen, WITHDRAW, WithdrawArgs,
};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::core_body::part_b::words;
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{
    ActHeader, CallAnswer, CallId, CallReq, CommitPlan, CoreAnswer, CoreFacts, Gate, HeldId,
    Origin, Ports, ReceiptEnd, Times,
};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place, ScopeValue, level};
use core_rows::store::{Batch, Draft, Expected, Row, RowIndex, RowKey, View};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use std::cell::RefCell;
use std::sync::Arc;

const P: Purpose = Purpose::new("test.checkin_own_ask");
const GATE_ASK_DENIED: Name = Name::new("gate.ask_denied");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(P, &[b"home"]))
}

fn frame(gate: &Gate, verb: &Name, args: Vec<u8>, place: Place) -> Vec<u8> {
    let from = gate.tables.verbs.get(verb).unwrap().decl.place;
    ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args,
        ..ActInput::default()
    }
    .encode()
}

fn request(
    gate: &Gate,
    ms: u64,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallReq {
    CallReq {
        call: CallId::of(&[name.as_bytes(), &ms.to_le_bytes()]),
        verb: verb.clone(),
        input: frame(gate, &verb, postcard::to_allocvec(args).unwrap(), place),
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    }
}

fn owner_call(
    gate: &mut Gate,
    ms: u64,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallAnswer {
    let mut req = request(gate, ms, name, verb, args, place);
    req.presented = gate.present_signing_key(req.call, at(ms)).unwrap();
    gate.call(req, at(ms))
}

struct Person {
    id: PersonId,
    device: Keystore,
    key: KeyHandle,
}

fn person_call(
    person: &Person,
    gate: &mut Gate,
    ms: u64,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallAnswer {
    let mut req = request(gate, ms, name, verb, args, place);
    let message = gate.challenge_for(req.call, at(ms)).message();
    let signature = person
        .device
        .sign(
            &person.key,
            core_people::proof::PURPOSE_CALLER_PROOF,
            &message,
        )
        .unwrap();
    req.presented = Presented::Key {
        key: person.device.public(&person.key).unwrap(),
        signature,
    };
    gate.call(req, at(ms))
}

fn done(answer: CallAnswer) -> Vec<u8> {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected done: {answer:?}")
    };
    output
}

fn held(answer: CallAnswer) -> HeldId {
    let CallAnswer::Held { held, .. } = answer else {
        panic!("expected held: {answer:?}")
    };
    held
}

fn refused(answer: CallAnswer) -> Refusal {
    let CallAnswer::Refused { refusal, .. } = answer else {
        panic!("expected refused: {answer:?}")
    };
    refusal
}

fn open_gate() -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1_000),
    })
    .unwrap()
}

fn member(gate: &mut Gate, ms: u64, label: &str) -> Person {
    let args = InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = done(owner_call(
        gate,
        ms,
        &format!("invite {label}"),
        Name::new("people.invite"),
        &args,
        vault_place(),
    ));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let joined = accept_on_own_proof(
        gate,
        &device,
        &key,
        invited.invitation,
        secret,
        &format!("join {label}"),
        vault_place(),
        at(ms + 100),
    )
    .unwrap();
    done(joined);
    let give = Give {
        holder: Holder::person(invited.person),
        role: Some(roles::MEMBER),
        powers: [powers::WORK, powers::ERASE, powers::READ]
            .into_iter()
            .collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(owner_call(
        gate,
        ms + 200,
        &format!("give {label}"),
        Name::new("grant.give"),
        &give,
        vault_place(),
    ));
    Person {
        id: invited.person,
        device,
        key,
    }
}

fn record(text: &str, ms: u64) -> memory::PutRecordInput {
    memory::PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: format!("checkin own ask {ms}").into_bytes(),
    }
}

fn open_held_erase(
    person: &Person,
    gate: &mut Gate,
    ms: u64,
    text: &str,
) -> (RowKey, HeldId, AskId) {
    let put_out = done(person_call(
        person,
        gate,
        ms,
        &format!("put {text}"),
        memory::PUT_RECORD,
        &record(text, ms),
        home(),
    ));
    let key: RowKey = postcard::from_bytes(&put_out).unwrap();
    let held_id = held(person_call(
        person,
        gate,
        ms + 100,
        &format!("erase {text}"),
        memory::ERASE,
        &key,
        home(),
    ));
    let listed_out = done(person_call(
        person,
        gate,
        ms + 150,
        &format!("own held {text}"),
        OWN_HELD_ACTS,
        &(),
        vault_place(),
    ));
    let listed: Vec<OwnHeldActSeen> = postcard::from_bytes(&listed_out).unwrap();
    let ask = listed
        .into_iter()
        .rev()
        .find(|h| h.verb == memory::ERASE)
        .expect("newly opened held ask")
        .ask;
    (key, held_id, ask)
}

fn owner_answers(gate: &mut Gate, ms: u64, ask: AskId, reply: Reply) {
    let open_out = done(owner_call(
        gate,
        ms - 10,
        &format!("open asks {ms}"),
        OPEN_ASKS,
        &(),
        vault_place(),
    ));
    let open: Vec<OpenAskSeen> = postcard::from_bytes(&open_out).unwrap();
    let effect = open
        .into_iter()
        .find(|a| a.ask == ask)
        .expect("ask listed for Owner")
        .effect;
    let args = AnswerArgs {
        ask,
        reply,
        proof: ProofKind::HolderKey,
        effect,
    };
    done(owner_call(
        gate,
        ms,
        &format!("answer {ms}"),
        ANSWER,
        &args,
        home(),
    ));
}

fn drain_ticks(gate: &mut Gate, start_ms: u64, held_id: &HeldId) {
    for n in 0..8 {
        if read_held(&gate.store.snapshot(), held_id).is_none() {
            break;
        }
        let report = gate.tick(at(start_ms + n), TickBudget { max_steps: 1 });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert!(
        read_held(&gate.store.snapshot(), held_id).is_none(),
        "tick finished the settled held act"
    );
}

fn rewrite_ask_row(
    gate: &mut Gate,
    owner: PersonId,
    ms: u64,
    label: &str,
    ask: AskId,
    mutate: impl FnOnce(&mut core_checkin::AskRow),
) {
    let (mut row, stored) = core_checkin::read_ask(&gate.store.snapshot(), ask).unwrap();
    let place = row.act.place;
    mutate(&mut row);
    commit_at(
        gate,
        CommitPlan {
            header: ActHeader {
                call: CallId::of(&[label.as_bytes(), &ms.to_le_bytes()]),
                verb: Name::new("test.rewrite_ask"),
                actor: Holder::person(owner),
                for_whom: Holder::person(owner),
                origin: Origin::Host,
                place,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: Batch::new()
                .expect(
                    core_checkin::ask_key(ask),
                    Expected::Version(stored.version()),
                )
                .put(Draft::of(
                    core_checkin::ask_key(ask),
                    core_checkin::KIND_ASK,
                    place,
                    &row,
                )),
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        },
        at(ms),
    )
    .expect("rewrite ask commits");
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

struct RecordingView<'a, V: View> {
    inner: &'a V,
    get_tables: RefCell<Vec<Name>>,
    scans: RefCell<usize>,
    indexed: RefCell<usize>,
    indexed_ranges: RefCell<usize>,
}

impl<'a, V: View> RecordingView<'a, V> {
    fn new(inner: &'a V) -> Self {
        Self {
            inner,
            get_tables: RefCell::new(Vec::new()),
            scans: RefCell::new(0),
            indexed: RefCell::new(0),
            indexed_ranges: RefCell::new(0),
        }
    }
}

impl<V: View> View for RecordingView<'_, V> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.get_tables.borrow_mut().push(key.table.clone());
        self.inner.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        *self.scans.borrow_mut() += 1;
        self.inner.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        *self.indexed.borrow_mut() += 1;
        self.inner.indexed(index, key)
    }
    fn indexed_range(
        &self,
        index: &Name,
        lo: &[u8],
        hi: Option<&[u8]>,
        limit: usize,
        newest: bool,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        *self.indexed_ranges.borrow_mut() += 1;
        self.inner.indexed_range(index, lo, hi, limit, newest)
    }
}

fn run_own_ask_body(
    gate: &Gate,
    actor: Holder,
    for_whom: Holder,
    called_by: Option<&Name>,
    ask: AskId,
    ms: u64,
) -> (Result<CoreAnswer, Refusal>, Vec<Name>, usize, usize, usize) {
    let verb = core_verbs()
        .into_iter()
        .find(|v| v.decl.name == OWN_ASK_STATE)
        .expect("checkin.own_ask_state is registered");
    let snap = gate.store.snapshot();
    let recorded = RecordingView::new(&snap);
    let input = frame(
        gate,
        &OWN_ASK_STATE,
        postcard::to_allocvec(&ask).unwrap(),
        home(),
    );
    let cx = ActContext {
        act: Id::of(P, &[b"body call", &ms.to_le_bytes()]),
        actor,
        for_whom,
        place: home(),
        settings: Default::default(),
        at: Moment(ms),
        scope: ScopeValue::nothing(actor.id, Moment(ms)),
    };
    let facts = CoreFacts {
        folded: &gate.folded,
        tables: &gate.tables,
        machine: gate.machine,
        copy: gate.copy,
        times: at(ms),
        signer: None,
        large_bytes_of: &|key| snap.blobs_of_row(key),
        called_by,
        parent_fields: &[],
        children_in_vault: &|key, field| core_memory::children_of(&snap, key, field),
        owner_access_of: &|| core_decls::grant::OwnerAccess::Closed,
    };
    let res = (verb.run)(&cx, &recorded, &input, &facts);
    let tables = recorded.get_tables.into_inner();
    let scans = recorded.scans.into_inner();
    let indexed = recorded.indexed.into_inner();
    let indexed_ranges = recorded.indexed_ranges.into_inner();
    (res, tables, scans, indexed, indexed_ranges)
}

#[test]
fn checkin_own_ask_state_name_and_refusal_unchanged() {
    let verbs = core_verbs();
    let count = |name: Name| verbs.iter().filter(|v| v.decl.name == name).count();

    assert_eq!(OWN_ASK_STATE, Name::new("checkin.own_ask_state"));
    assert_eq!(count(OWN_ASK_STATE), 1);
    assert_eq!(count(Name::new("checkin.own_ask")), 0);
    assert_eq!(core_checkin::words::OWN_ASK, Name::new("checkin.own_ask"));
}

#[test]
fn checkin_own_ask() {
    // Verify declaration metadata.
    let all = core_verbs();
    let own_ask_verbs: Vec<_> = all
        .iter()
        .filter(|v| v.decl.name == OWN_ASK_STATE)
        .collect();
    assert_eq!(own_ask_verbs.len(), 1);
    let decl = &own_ask_verbs[0].decl;
    assert!(!decl.is_write());
    assert_eq!(decl.input, Name::new("checkin.ask_id"));
    assert_eq!(decl.output, Name::new("checkin.own_ask_seen"));
    assert_eq!(decl.power, powers::READ);

    let mut gate = open_gate();
    let owner = gate.folded.owners()[0];
    let requester = member(&mut gate, 2_000, "Requester");
    let bystander = member(&mut gate, 3_000, "Bystander");

    // 1. Waits: an open held ask returns OwnAskSeen::Waits.
    let (key_go, held_go, ask_go) =
        open_held_erase(&requester, &mut gate, 4_000, "secret-input-for-go");
    assert_eq!(
        core_checkin::read_ask(&gate.store.snapshot(), ask_go)
            .unwrap()
            .0
            .state,
        AskState::Open
    );
    let waits_out = done(person_call(
        &requester,
        &mut gate,
        4_500,
        "read waiting ask",
        OWN_ASK_STATE,
        &ask_go,
        home(),
    ));
    assert_eq!(
        waits_out,
        postcard::to_allocvec(&OwnAskSeen::Waits).unwrap()
    );
    let waits: OwnAskSeen = postcard::from_bytes(&waits_out).unwrap();
    assert_eq!(waits, OwnAskSeen::Waits);

    // 2. A go: approved ask returns OwnAskSeen::Went { at } with settlement moment and no leak.
    let go_at = 5_000;
    owner_answers(&mut gate, go_at, ask_go, Reply::ApproveOnce);
    let go_out = done(person_call(
        &requester,
        &mut gate,
        5_100,
        "read approved ask",
        OWN_ASK_STATE,
        &ask_go,
        home(),
    ));
    let expected_go = OwnAskSeen::Went { at: Moment(go_at) };
    assert_eq!(go_out, postcard::to_allocvec(&expected_go).unwrap());
    assert_eq!(
        postcard::from_bytes::<OwnAskSeen>(&go_out).unwrap(),
        expected_go
    );
    assert!(!contains_bytes(&go_out, &owner.0.to_stored()));
    assert!(!contains_bytes(&go_out, b"secret-input-for-go"));
    assert!(!contains_bytes(&go_out, &key_go.key));

    // After tick spends the go, checkin.own_ask_state still returns OwnAskSeen::Went { at }.
    drain_ticks(&mut gate, 5_200, &held_go);
    assert_eq!(
        core_checkin::read_ask(&gate.store.snapshot(), ask_go)
            .unwrap()
            .0
            .state,
        AskState::Spent
    );
    let spent_out = done(person_call(
        &requester,
        &mut gate,
        5_300,
        "read spent ask",
        OWN_ASK_STATE,
        &ask_go,
        home(),
    ));
    assert_eq!(spent_out, go_out);

    // 3. A no: denied ask returns OwnAskSeen::Ended { word: gate.ask_denied, at } with no leak.
    let (key_no, held_no, ask_no) =
        open_held_erase(&requester, &mut gate, 6_000, "secret-input-for-deny");
    let no_at = 7_000;
    owner_answers(&mut gate, no_at, ask_no, Reply::Deny);
    let no_out = done(person_call(
        &requester,
        &mut gate,
        7_100,
        "read denied ask",
        OWN_ASK_STATE,
        &ask_no,
        home(),
    ));
    let expected_no = OwnAskSeen::Ended {
        word: GATE_ASK_DENIED,
        at: Moment(no_at),
    };
    assert_eq!(no_out, postcard::to_allocvec(&expected_no).unwrap());
    assert_eq!(
        postcard::from_bytes::<OwnAskSeen>(&no_out).unwrap(),
        expected_no
    );
    assert!(!contains_bytes(&no_out, &owner.0.to_stored()));
    assert!(!contains_bytes(&no_out, b"secret-input-for-deny"));
    assert!(!contains_bytes(&no_out, &key_no.key));

    drain_ticks(&mut gate, 7_200, &held_no);
    let no_after_tick = done(person_call(
        &requester,
        &mut gate,
        7_300,
        "read denied ask after tick",
        OWN_ASK_STATE,
        &ask_no,
        home(),
    ));
    assert_eq!(no_after_tick, no_out);

    // 4. Asker's cutoff: LetGo returns OwnAskSeen::Ended { word: checkin.let_go, at }.
    let (_key_cut, held_cut, ask_cut) =
        open_held_erase(&requester, &mut gate, 8_000, "secret-input-for-cutoff");
    let cutoff_at = 9_000;
    rewrite_ask_row(&mut gate, owner, 8_500, "set cutoff", ask_cut, |row| {
        row.cutoff = Some(Moment(cutoff_at));
    });
    done(owner_call(
        &mut gate,
        cutoff_at,
        "let go at cutoff",
        LET_GO,
        &AskArgs { ask: ask_cut },
        home(),
    ));
    assert_eq!(
        core_checkin::read_ask(&gate.store.snapshot(), ask_cut)
            .unwrap()
            .0
            .state,
        AskState::LetGo
    );
    let cut_out = done(person_call(
        &requester,
        &mut gate,
        9_100,
        "read let-go ask",
        OWN_ASK_STATE,
        &ask_cut,
        home(),
    ));
    let expected_cut = OwnAskSeen::Ended {
        word: core_checkin::words::LET_GO,
        at: Moment(cutoff_at),
    };
    assert_eq!(cut_out, postcard::to_allocvec(&expected_cut).unwrap());
    assert_eq!(
        postcard::from_bytes::<OwnAskSeen>(&cut_out).unwrap(),
        expected_cut
    );
    drain_ticks(&mut gate, 9_200, &held_cut);
    let cut_after_tick = done(person_call(
        &requester,
        &mut gate,
        9_300,
        "read let-go ask after tick",
        OWN_ASK_STATE,
        &ask_cut,
        home(),
    ));
    assert_eq!(cut_after_tick, cut_out);

    // Open one still-waiting ask and one ask decided on another machine for refusal parity checks.
    let (_key_wait, _held_wait, ask_waiting) =
        open_held_erase(&requester, &mut gate, 10_000, "still-waiting");
    let (_key_other_m, _held_other_m, ask_other_machine) =
        open_held_erase(&requester, &mut gate, 11_000, "other-machine");
    rewrite_ask_row(
        &mut gate,
        owner,
        11_500,
        "set other decides_on",
        ask_other_machine,
        |row| {
            row.decides_on = Id::of(P, &[b"another deciding machine"]);
        },
    );

    // 5 & 6. Absent id, another person (and Owner!), and different decides_on produce identical bytes.
    let absent_ask = AskId::of(&[b"absent ask id"]);
    let ref_absent = refused(person_call(
        &requester,
        &mut gate,
        12_000,
        "absent ask",
        OWN_ASK_STATE,
        &absent_ask,
        home(),
    ));
    assert_eq!(ref_absent.word, core_checkin::words::NO_SUCH_ASK);
    assert_eq!(ref_absent.why, "no ask under this id");
    let absent_bytes = postcard::to_allocvec(&ref_absent).unwrap();

    for (label, ask) in [
        ("bystander waiting", ask_waiting),
        ("bystander approved", ask_go),
        ("bystander denied", ask_no),
    ] {
        let r = refused(person_call(
            &bystander,
            &mut gate,
            12_100,
            label,
            OWN_ASK_STATE,
            &ask,
            home(),
        ));
        assert_eq!(r, ref_absent, "{label}");
        assert_eq!(postcard::to_allocvec(&r).unwrap(), absent_bytes, "{label}");
    }

    for (label, ask) in [("owner waiting", ask_waiting), ("owner approved", ask_go)] {
        let r = refused(owner_call(
            &mut gate,
            12_200,
            label,
            OWN_ASK_STATE,
            &ask,
            home(),
        ));
        assert_eq!(r, ref_absent, "{label}");
        assert_eq!(postcard::to_allocvec(&r).unwrap(), absent_bytes, "{label}");
    }

    let ref_other_machine = refused(person_call(
        &requester,
        &mut gate,
        12_300,
        "other decides_on",
        OWN_ASK_STATE,
        &ask_other_machine,
        home(),
    ));
    assert_eq!(ref_other_machine, ref_absent);
    assert_eq!(
        postcard::to_allocvec(&ref_other_machine).unwrap(),
        absent_bytes
    );

    // Plain body checks via CoreVerb.run: single View::get on TABLE_ASK, empty batch/acts,
    // identical refusal for actor != for_whom and nested called_by, ACTOR_NOT_A_PERSON for non-person.
    let (res_ok, get_tables, scans, indexed, indexed_ranges) = run_own_ask_body(
        &gate,
        Holder::person(requester.id),
        Holder::person(requester.id),
        None,
        ask_go,
        13_000,
    );
    let body_answer = res_ok.expect("direct CoreVerb.run succeeds for asker");
    assert_eq!(body_answer.output, go_out);
    assert!(body_answer.batch.expects.is_empty());
    assert!(body_answer.batch.wants.is_empty());
    assert!(body_answer.batch.uses.is_empty());
    assert!(body_answer.acts.is_empty());
    assert_eq!(get_tables, vec![TABLE_ASK]);
    assert_eq!((scans, indexed, indexed_ranges), (0, 0, 0));

    let (res_for_other, ..) = run_own_ask_body(
        &gate,
        Holder::person(requester.id),
        Holder::person(bystander.id),
        None,
        ask_go,
        13_100,
    );
    let ref_for_other = res_for_other.expect_err("acting for another is refused");
    assert_eq!(ref_for_other, ref_absent);
    assert_eq!(postcard::to_allocvec(&ref_for_other).unwrap(), absent_bytes);

    let caller_pack = Name::new("some.pack");
    let (res_nested, ..) = run_own_ask_body(
        &gate,
        Holder::person(requester.id),
        Holder::person(requester.id),
        Some(&caller_pack),
        ask_go,
        13_200,
    );
    let ref_nested = res_nested.expect_err("nested pack call is refused");
    assert_eq!(ref_nested, ref_absent);
    assert_eq!(postcard::to_allocvec(&ref_nested).unwrap(), absent_bytes);

    let (res_non_person, ..) = run_own_ask_body(
        &gate,
        Holder::machine(gate.machine),
        Holder::machine(gate.machine),
        None,
        ask_go,
        13_300,
    );
    let ref_non_person = res_non_person.expect_err("non-person actor is refused");
    assert_eq!(ref_non_person.word, words::ACTOR_NOT_A_PERSON);
}

const COURIER_PACK: Name = Name::new("courier");
const COURIER_RELAY: Name = Name::new("courier.relay");
const COURIER_FINISH: Name = Name::new("courier.finish");
const COURIER_KEY: Name = Name::new("courier.key");
const COURIER_MARK: Name = Name::new("courier.mark");

fn courier_decl() -> Declaration {
    let mut d = Declaration::new(COURIER_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: COURIER_MARK,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl::write(
            COURIER_RELAY,
            COURIER_KEY,
            COURIER_KEY,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[COURIER_MARK],
        ),
        VerbDecl::write(
            COURIER_FINISH,
            COURIER_KEY,
            COURIER_KEY,
            core_checkin::classes::ERASE,
            Undo::OneWay,
            &[COURIER_MARK],
        ),
    ];
    d
}

struct CourierBody;

impl CompiledBody for CourierBody {
    fn pin(&self) -> Pin {
        courier_decl().pin()
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    fn call(
        &self,
        verb: &Name,
        _cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        calls: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let act_input: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(Name::new("courier.bad_input"), "bad input"))?;
        if *verb == COURIER_RELAY {
            let key: RowKey = postcard::from_bytes(&act_input.args)
                .map_err(|_| Refusal::new(Name::new("courier.bad_input"), "bad key"))?;
            let _ = view
                .get(&key)
                .ok_or_else(|| Refusal::new(Name::new("courier.missing"), "record not visible"))?;
            return match calls.call_verb(&COURIER_FINISH, input) {
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
            };
        }
        Ok(Answer {
            output: act_input.args,
            ..Answer::default()
        })
    }
}

fn owner_call_raw(
    gate: &mut Gate,
    ms: u64,
    name: &str,
    verb: Name,
    args: Vec<u8>,
    place: Place,
) -> CallAnswer {
    let mut req = CallReq {
        call: CallId::of(&[name.as_bytes(), &ms.to_le_bytes()]),
        verb: verb.clone(),
        input: frame(gate, &verb, args, place),
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    };
    req.presented = gate.present_signing_key(req.call, at(ms)).unwrap();
    gate.call(req, at(ms))
}

fn open_courier_vault() -> (Gate, PersonId, Person) {
    let decl = courier_decl();
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![decl.clone()],
        bodies: vec![Arc::new(CourierBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1_000),
    })
    .unwrap();
    done(owner_call_raw(
        &mut gate,
        1_100,
        "install courier",
        core_pack::verbs::INSTALL,
        decl.encode(),
        vault_place(),
    ));
    let report = gate.tick(at(1_150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(gate.verbs.runs_here(&COURIER_PACK));

    let owner = gate.folded.owners()[0];
    let requester = member(&mut gate, 2_000, "Requester");
    for (label, holder, role, verb_powers, ms) in [
        (
            "grant pack",
            pack_holder(&COURIER_PACK),
            None,
            vec![powers::READ, COURIER_FINISH],
            2_400,
        ),
        (
            "grant requester pack",
            Holder::person(requester.id),
            Some(roles::MEMBER),
            vec![COURIER_RELAY, COURIER_FINISH],
            2_500,
        ),
    ] {
        let give = Give {
            holder,
            role,
            powers: verb_powers.into_iter().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        done(owner_call(
            &mut gate,
            ms,
            label,
            Name::new("grant.give"),
            &give,
            vault_place(),
        ));
    }
    (gate, owner, requester)
}

fn own_ask_state(person: &Person, gate: &mut Gate, ms: u64, ask: AskId) -> OwnAskSeen {
    let out = done(person_call(
        person,
        gate,
        ms,
        &format!("own ask state {ms}"),
        OWN_ASK_STATE,
        &ask,
        home(),
    ));
    postcard::from_bytes(&out).unwrap()
}

fn open_held_courier(
    person: &Person,
    gate: &mut Gate,
    ms: u64,
    text: &str,
) -> (RowKey, HeldId, AskId) {
    let put_out = done(person_call(
        person,
        gate,
        ms,
        &format!("put {text}"),
        memory::PUT_RECORD,
        &record(text, ms),
        home(),
    ));
    let key: RowKey = postcard::from_bytes(&put_out).unwrap();
    let held_id = held(person_call(
        person,
        gate,
        ms + 100,
        &format!("relay {text}"),
        COURIER_RELAY,
        &key,
        home(),
    ));
    let listed_out = done(person_call(
        person,
        gate,
        ms + 150,
        &format!("own held {text}"),
        OWN_HELD_ACTS,
        &(),
        vault_place(),
    ));
    let listed: Vec<OwnHeldActSeen> = postcard::from_bytes(&listed_out).unwrap();
    let ask = listed
        .into_iter()
        .rev()
        .find(|h| h.verb == COURIER_FINISH)
        .expect("newly opened held courier ask")
        .ask;
    let (ask_row, _) = core_checkin::read_ask(&gate.store.snapshot(), ask).unwrap();
    let inner_held = HeldId(ask_row.act.held_act);
    assert!(
        read_held(&gate.store.snapshot(), &inner_held).is_some(),
        "inner held act exists (outer returned {held_id:?})"
    );
    (key, inner_held, ask)
}

#[test]
fn ended_ask_time_and_dropped_word() {
    let (mut gate, owner, requester) = open_courier_vault();

    // 1. Go granted at T1 (not yet bound), withdrawn at T2: checkin.own_ask_state reports
    //    OwnAskSeen::Ended { word, at: T2 } (not T1), while denied and Went asks keep settlement.at.
    let (_key_wd, held_wd, ask_wd) = open_held_erase(&requester, &mut gate, 4_000, "go-then-wd");
    let t1 = 5_000;
    let t2 = 6_000;
    assert_ne!(t1, t2);
    owner_answers(&mut gate, t1, ask_wd, Reply::ApproveOnce);
    assert_eq!(
        own_ask_state(&requester, &mut gate, 5_100, ask_wd),
        OwnAskSeen::Went { at: Moment(t1) }
    );
    done(owner_call(
        &mut gate,
        t2,
        "withdraw unbound go",
        WITHDRAW,
        &WithdrawArgs {
            ask: ask_wd,
            why: WithdrawReason::RunCancelled,
        },
        home(),
    ));
    let (wd_row, wd_stored) = core_checkin::read_ask(&gate.store.snapshot(), ask_wd).unwrap();
    assert_eq!(wd_row.state, AskState::Withdrawn);
    assert_eq!(
        wd_row.closed,
        Some(core_checkin::words::WITHDRAWN_RUN_CANCELLED)
    );
    assert_eq!(
        wd_row.settlement.as_ref().map(|s| s.at),
        Some(Moment(t1)),
        "prior settlement moment remains T1"
    );
    assert_eq!(wd_stored.stamp.when, Moment(t2));
    assert_eq!(
        own_ask_state(&requester, &mut gate, 6_100, ask_wd),
        OwnAskSeen::Ended {
            word: core_checkin::words::WITHDRAWN_RUN_CANCELLED,
            at: Moment(t2),
        }
    );
    drain_ticks(&mut gate, 6_200, &held_wd);
    assert_eq!(
        own_ask_state(&requester, &mut gate, 6_300, ask_wd),
        OwnAskSeen::Ended {
            word: core_checkin::words::WITHDRAWN_RUN_CANCELLED,
            at: Moment(t2),
        }
    );

    // Denied ask keeps the denial's moment; Went ask keeps the go's moment after spending.
    let (_key_deny, held_deny, ask_deny) = open_held_erase(&requester, &mut gate, 7_000, "deny-at");
    let t_deny = 8_000;
    owner_answers(&mut gate, t_deny, ask_deny, Reply::Deny);
    drain_ticks(&mut gate, 8_200, &held_deny);
    assert_eq!(
        own_ask_state(&requester, &mut gate, 8_300, ask_deny),
        OwnAskSeen::Ended {
            word: GATE_ASK_DENIED,
            at: Moment(t_deny),
        }
    );

    let (_key_went, held_went, ask_went) = open_held_erase(&requester, &mut gate, 9_000, "went-at");
    let t_went = 10_000;
    owner_answers(&mut gate, t_went, ask_went, Reply::ApproveOnce);
    drain_ticks(&mut gate, 10_500, &held_went);
    let (went_row, went_stored) = core_checkin::read_ask(&gate.store.snapshot(), ask_went).unwrap();
    assert_eq!(went_row.state, AskState::Spent);
    assert_ne!(went_stored.stamp.when, Moment(t_went));
    assert_eq!(
        own_ask_state(&requester, &mut gate, 10_600, ask_went),
        OwnAskSeen::Went { at: Moment(t_went) }
    );

    // LetGo and Replaced also report stamped_at rather than any earlier settlement moment.
    let (_key_rep, _held_rep, ask_rep) = open_held_erase(&requester, &mut gate, 11_000, "rep-at");
    let t_prior = 11_400;
    let t_rep = 11_800;
    rewrite_ask_row(
        &mut gate,
        owner,
        t_rep,
        "mark replaced with earlier settlement",
        ask_rep,
        |row| {
            row.settlement = Some(Settlement {
                reply: Reply::ApproveOnce,
                by: vec![owner],
                proof: Some(ProofKind::HolderKey),
                how: SettledBy::Answer,
                effect: row.act.effect,
                at: Moment(t_prior),
            });
            row.state = AskState::Replaced;
            row.closed = Some(core_checkin::words::REPLACED);
        },
    );
    assert_eq!(
        own_ask_state(&requester, &mut gate, 11_900, ask_rep),
        OwnAskSeen::Ended {
            word: core_checkin::words::REPLACED,
            at: Moment(t_rep),
        }
    );

    let (_key_lg, _held_lg, ask_lg) = open_held_erase(&requester, &mut gate, 12_000, "letgo-at");
    let t_lg = 12_800;
    rewrite_ask_row(
        &mut gate,
        owner,
        t_lg,
        "mark let_go with earlier settlement",
        ask_lg,
        |row| {
            row.settlement = Some(Settlement {
                reply: Reply::ApproveOnce,
                by: vec![owner],
                proof: Some(ProofKind::HolderKey),
                how: SettledBy::Answer,
                effect: row.act.effect,
                at: Moment(12_400),
            });
            row.state = AskState::LetGo;
            row.closed = Some(core_checkin::words::LET_GO);
        },
    );
    assert_eq!(
        own_ask_state(&requester, &mut gate, 12_900, ask_lg),
        OwnAskSeen::Ended {
            word: core_checkin::words::LET_GO,
            at: Moment(t_lg),
        }
    );

    // 2. Held act dropped while its ask waits and its pack runs here: closes with
    //    checkin.withdrawn.held_act_dropped and reports that word at the drop's moment.
    assert!(gate.verbs.runs_here(&COURIER_PACK));
    let (key_on, held_on, ask_on) = open_held_courier(&requester, &mut gate, 20_000, "pack-on");
    assert_eq!(
        core_checkin::read_ask(&gate.store.snapshot(), ask_on)
            .unwrap()
            .0
            .state,
        AskState::Open
    );
    assert_eq!(
        own_ask_state(&requester, &mut gate, 20_200, ask_on),
        OwnAskSeen::Waits
    );
    done(owner_call(
        &mut gate,
        20_500,
        "redact pack-on",
        memory::REDACT,
        &memory::Redaction {
            key: key_on,
            text: "redacted".into(),
        },
        home(),
    ));
    let t_drop_on = 21_000;
    let report_on = gate.tick(at(t_drop_on), TickBudget::default());
    assert!(report_on.refused.is_empty(), "{:?}", report_on.refused);
    assert!(read_held(&gate.store.snapshot(), &held_on).is_none());
    let (on_row, on_stored) = core_checkin::read_ask(&gate.store.snapshot(), ask_on).unwrap();
    assert_eq!(on_row.state, AskState::Withdrawn);
    assert_eq!(
        on_row.closed,
        Some(core_checkin::words::WITHDRAWN_HELD_ACT_DROPPED)
    );
    assert_eq!(on_stored.stamp.when, Moment(t_drop_on));
    assert_eq!(
        own_ask_state(&requester, &mut gate, 21_100, ask_on),
        OwnAskSeen::Ended {
            word: core_checkin::words::WITHDRAWN_HELD_ACT_DROPPED,
            at: Moment(t_drop_on),
        }
    );

    // Same drop while holding an unbound go granted at T1 != T_drop: ends with held_act_dropped at T_drop.
    let (key_go_drop, held_go_drop, ask_go_drop) =
        open_held_courier(&requester, &mut gate, 22_000, "pack-on-unbound-go");
    let t_go_unbound = 22_500;
    owner_answers(&mut gate, t_go_unbound, ask_go_drop, Reply::ApproveOnce);
    done(owner_call(
        &mut gate,
        22_700,
        "redact unbound go",
        memory::REDACT,
        &memory::Redaction {
            key: key_go_drop,
            text: "redacted".into(),
        },
        home(),
    ));
    let t_drop_go = 23_000;
    let report_go = gate.tick(at(t_drop_go), TickBudget::default());
    assert!(
        report_go
            .refused
            .iter()
            .all(|r| r.word == Name::new("gate.envelope_changed")),
        "only outer waiting acts ending after inner drop may refuse: {:?}",
        report_go.refused
    );
    assert!(read_held(&gate.store.snapshot(), &held_go_drop).is_none());
    let (go_drop_row, _) = core_checkin::read_ask(&gate.store.snapshot(), ask_go_drop).unwrap();
    assert_eq!(go_drop_row.state, AskState::Withdrawn);
    assert_eq!(
        go_drop_row.closed,
        Some(core_checkin::words::WITHDRAWN_HELD_ACT_DROPPED)
    );
    assert_eq!(
        own_ask_state(&requester, &mut gate, 23_100, ask_go_drop),
        OwnAskSeen::Ended {
            word: core_checkin::words::WITHDRAWN_HELD_ACT_DROPPED,
            at: Moment(t_drop_go),
        }
    );

    // 3. Same held act dropped when its pack is switched off: closes with
    //    checkin.withdrawn.pack_off and reports checkin.withdrawn.pack_off.
    let (key_off, held_off, ask_off) = open_held_courier(&requester, &mut gate, 30_000, "pack-off");
    done(owner_call(
        &mut gate,
        30_200,
        "switch off courier",
        core_pack::verbs::SWITCH_OFF,
        &COURIER_PACK,
        vault_place(),
    ));
    let report_sw = gate.tick(at(30_300), TickBudget::default());
    assert!(report_sw.refused.is_empty(), "{:?}", report_sw.refused);
    assert!(!gate.verbs.runs_here(&COURIER_PACK));
    assert_eq!(
        core_checkin::read_ask(&gate.store.snapshot(), ask_off)
            .unwrap()
            .0
            .state,
        AskState::Open
    );
    done(owner_call(
        &mut gate,
        30_500,
        "redact pack-off",
        memory::REDACT,
        &memory::Redaction {
            key: key_off,
            text: "redacted".into(),
        },
        home(),
    ));
    let t_drop_off = 31_000;
    let report_off = gate.tick(at(t_drop_off), TickBudget::default());
    assert!(report_off.refused.is_empty(), "{:?}", report_off.refused);
    assert!(read_held(&gate.store.snapshot(), &held_off).is_none());
    let (off_row, off_stored) = core_checkin::read_ask(&gate.store.snapshot(), ask_off).unwrap();
    assert_eq!(off_row.state, AskState::Withdrawn);
    assert_eq!(
        off_row.closed,
        Some(core_checkin::words::WITHDRAWN_PACK_OFF)
    );
    assert_eq!(off_stored.stamp.when, Moment(t_drop_off));
    assert_eq!(
        own_ask_state(&requester, &mut gate, 31_100, ask_off),
        OwnAskSeen::Ended {
            word: core_checkin::words::WITHDRAWN_PACK_OFF,
            at: Moment(t_drop_off),
        }
    );

    // 4. A go already bound is still not withdrawn: refused with GO_BOUND and stays Went at go's moment.
    let (mut gate4, owner4, requester4) = open_courier_vault();
    let (key_bound, held_bound, ask_bound) =
        open_held_courier(&requester4, &mut gate4, 40_000, "bound-go");
    let t_go_bound = 41_000;
    owner_answers(&mut gate4, t_go_bound, ask_bound, Reply::ApproveOnce);
    let (bound_pre, _) = core_checkin::read_ask(&gate4.store.snapshot(), ask_bound).unwrap();
    let t_bind = 41_200;
    let bind_batch = core_checkin::bind(
        &gate4.store.snapshot(),
        ask_bound,
        held_bound.0,
        bound_pre.act.effect,
        &Here {
            machine: gate4.machine,
            copy: gate4.copy.storage,
            now: Moment(t_bind),
        },
    )
    .expect("bind approved ask");
    commit_at(
        &mut gate4,
        CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"bind go for test"]),
                verb: Name::new("test.bind_go"),
                actor: Holder::person(owner4),
                for_whom: Holder::person(owner4),
                origin: Origin::Host,
                place: bound_pre.act.place,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: bind_batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        },
        at(t_bind),
    )
    .expect("commit bind");
    assert_eq!(
        core_checkin::read_ask(&gate4.store.snapshot(), ask_bound)
            .unwrap()
            .0
            .state,
        AskState::Bound
    );
    assert_eq!(
        own_ask_state(&requester4, &mut gate4, 41_300, ask_bound),
        OwnAskSeen::Went {
            at: Moment(t_go_bound)
        }
    );

    let wd_bound_refusal = refused(owner_call(
        &mut gate4,
        41_400,
        "withdraw bound go",
        WITHDRAW,
        &WithdrawArgs {
            ask: ask_bound,
            why: WithdrawReason::RunCancelled,
        },
        home(),
    ));
    assert_eq!(wd_bound_refusal.word, core_checkin::words::GO_BOUND);

    done(owner_call(
        &mut gate4,
        41_500,
        "redact bound go",
        memory::REDACT,
        &memory::Redaction {
            key: key_bound,
            text: "redacted".into(),
        },
        home(),
    ));
    let report_bound = gate4.tick(at(42_000), TickBudget::default());
    assert!(
        report_bound
            .refused
            .iter()
            .any(|r| r.word == core_checkin::words::GO_BOUND),
        "dropping a bound go must refuse with GO_BOUND: {:?}",
        report_bound.refused
    );
    assert!(read_held(&gate4.store.snapshot(), &held_bound).is_some());
    let (after_bound, _) = core_checkin::read_ask(&gate4.store.snapshot(), ask_bound).unwrap();
    assert_eq!(after_bound.state, AskState::Bound);
    assert_eq!(after_bound.closed, None);
    assert_eq!(
        own_ask_state(&requester4, &mut gate4, 42_100, ask_bound),
        OwnAskSeen::Went {
            at: Moment(t_go_bound)
        }
    );
}
