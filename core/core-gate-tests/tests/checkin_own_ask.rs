//! `checkin.own_ask_state` reports the state or terminal end of the proved caller's own ask on this
//! machine and nothing about any other person's ask, without naming who answered, a vote, a
//! rung, or the held act's input.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{AskId, AskState, ProofKind, Reply, TABLE_ASK};
use core_decls::grant::{Holder, powers, roles};
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::{HandedValue, read_held};
use core_gate::commit::commit_at;
use core_gate::core_body::all as core_verbs;
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, AskArgs, LET_GO, OPEN_ASKS, OWN_ASK_STATE, OWN_HELD_ACTS, OpenAskSeen,
    OwnAskSeen, OwnHeldActSeen,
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
use core_pack_api::{ActContext, ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place, ScopeValue, level};
use core_rows::store::{Batch, Draft, Expected, Row, RowIndex, RowKey, View};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use std::cell::RefCell;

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
