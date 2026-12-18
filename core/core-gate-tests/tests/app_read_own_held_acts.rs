//! `checkin.own_held_acts` answers the proved caller's own waiting held acts and nothing of any
//! other caller's (row app-read-own-held-acts). Through a real Gate: X holds two guarded acts and
//! Y one between them, each a member's erase held on the ladder for the Owner. X is shown X's two
//! and Y Y's one, each with its verb, its place, the moment its ask opened and the ask, oldest
//! first. The Owner, whom each of those asks reaches, is shown none of them: an Owner's view of
//! the asks put to them stays `checkin.open_asks`, and this verb shows the Owner's own act alone.
//! An act whose ask ends (a deny, a withdrawal, a yes) leaves the list at once; one the ladder's
//! silence holds still waits and stays. The verb's body, run outside the Gate, is refused: only
//! the Gate's step is handed the table of held acts. The answer's form is walked once.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{AskId, AskState, ProofKind, Reply, WithdrawReason};
use core_decls::grant::{Holder, powers, roles};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof, read_held};
use core_gate::core_body::all as core_verbs;
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, AskArgs, LET_GO, OPEN_ASKS, OWN_HELD_ACTS, OpenAskSeen, OwnHeldActSeen,
    WITHDRAW, WithdrawArgs,
};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::core_body::part_b::words;
use core_gate::kinds::TABLE_HELD;
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, CoreAnswer, CoreFacts, Gate, HeldId, Ports};
use core_gate::{Receipt, Times};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::forms::{FormNames, FormWalker, Walked};
use core_pack_api::{ActContext, ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place, ScopeValue, level};
use core_rows::store::RowKey;
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

const P: Purpose = Purpose::new("test.app_read_own_held_acts");
const DAY: u64 = core_checkin::DAY_MS as u64;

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

/// The Owner's call, proved by the key this machine keeps.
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

/// Another person's call, proved by the key of their own device.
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

fn done_with_receipt(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    let CallAnswer::Done { output, receipt } = answer else {
        panic!("expected done: {answer:?}")
    };
    (output, receipt)
}

fn done(answer: CallAnswer) -> Vec<u8> {
    done_with_receipt(answer).0
}

fn held(answer: CallAnswer) -> HeldId {
    let CallAnswer::Held { held, .. } = answer else {
        panic!("expected held: {answer:?}")
    };
    held
}

fn refused_word(answer: CallAnswer) -> Name {
    let CallAnswer::Refused { refusal, .. } = answer else {
        panic!("expected refused: {answer:?}")
    };
    refusal.word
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

/// A person invited by link at `ms`, joined on their own key at `ms + 100`, and given at
/// `ms + 200` the Member role with the powers to keep a record, to erase it and to read.
fn member(gate: &mut Gate, ms: u64, label: &str) -> Person {
    let args = InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let invite = Name::new("people.invite");
    let out = done(owner_call(
        gate,
        ms,
        &format!("invite {label}"),
        invite,
        &args,
        vault_place(),
    ));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let join = format!("join {label}");
    let joined = accept_on_own_proof(
        gate,
        &device,
        &key,
        invited.invitation,
        secret,
        &join,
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
    let grant = Name::new("grant.give");
    done(owner_call(
        gate,
        ms + 200,
        &format!("give {label}"),
        grant,
        &give,
        vault_place(),
    ));
    Person {
        id: invited.person,
        device,
        key,
    }
}

/// A record put at `ms`. Its id is made from its origin, which names no word of its content: one
/// origin for each moment a record is put at.
fn record(text: &str, ms: u64) -> memory::PutRecordInput {
    memory::PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: format!("own held acts {ms}").into_bytes(),
    }
}

/// `person` keeps a record at home at `ms` and asks to erase it at `ms + 100`: a guarded act of
/// someone who is no Owner, held on the ladder for the Owner. The held act's id.
fn held_erase(person: &Person, gate: &mut Gate, ms: u64, text: &str) -> HeldId {
    let put = memory::PUT_RECORD;
    let out = done(person_call(
        person,
        gate,
        ms,
        &format!("put {text}"),
        put,
        &record(text, ms),
        home(),
    ));
    let rec: RowKey = postcard::from_bytes(&out).unwrap();
    let erase = format!("erase {text}");
    held(person_call(
        person,
        gate,
        ms + 100,
        &erase,
        memory::ERASE,
        &rec,
        home(),
    ))
}

/// What the verb must show of `held`: its verb and place from the held row, and the moment its
/// ask opened and the ask from the ask's own row, each as it stands in the store.
fn seen_of(gate: &Gate, held: &HeldId) -> OwnHeldActSeen {
    let snapshot = gate.store.snapshot();
    let (row, _) = read_held(&snapshot, held).unwrap();
    let (ask, _) = core_checkin::read_ask(&snapshot, row.ask).unwrap();
    OwnHeldActSeen {
        verb: row.verb,
        place: row.place,
        since: ask.opened_at,
        ask: row.ask,
    }
}

fn ask_state(gate: &Gate, ask: AskId) -> AskState {
    core_checkin::read_ask(&gate.store.snapshot(), ask)
        .unwrap()
        .0
        .state
}

fn listed(output: &[u8]) -> Vec<OwnHeldActSeen> {
    postcard::from_bytes(output).unwrap()
}

/// `checkin.own_held_acts` called by `person` at `ms`.
fn own_held_acts(person: &Person, gate: &mut Gate, ms: u64) -> Vec<OwnHeldActSeen> {
    let name = format!("own held acts {ms}");
    listed(&done(person_call(
        person,
        gate,
        ms,
        &name,
        OWN_HELD_ACTS,
        &(),
        vault_place(),
    )))
}

/// `checkin.own_held_acts` called by the Owner at `ms`.
fn owners_own_held_acts(gate: &mut Gate, ms: u64) -> Vec<OwnHeldActSeen> {
    let name = format!("the owner's own held acts {ms}");
    listed(&done(owner_call(
        gate,
        ms,
        &name,
        OWN_HELD_ACTS,
        &(),
        vault_place(),
    )))
}

/// The Owner answers the ask `ask` by hand at `ms`.
fn owner_answers(gate: &mut Gate, ms: u64, ask: AskId, reply: Reply) {
    let effect = core_checkin::read_ask(&gate.store.snapshot(), ask)
        .unwrap()
        .0
        .act
        .effect;
    let args = AnswerArgs {
        ask,
        reply,
        proof: ProofKind::ConfirmByHand,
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

/// A vault where X holds two acts and Y one between them.
struct Bench {
    gate: Gate,
    x: Person,
    y: Person,
    /// X's two held acts, the older first, with what the verb shows of each.
    x_held: [HeldId; 2],
    x_seen: [OwnHeldActSeen; 2],
    y_seen: OwnHeldActSeen,
}

fn bench() -> Bench {
    let mut gate = open_gate();
    let x = member(&mut gate, 2_000, "X");
    let y = member(&mut gate, 2_400, "Y");
    let x_first = held_erase(&x, &mut gate, 3_000, "x first");
    let y_only = held_erase(&y, &mut gate, 3_200, "y only");
    let x_second = held_erase(&x, &mut gate, 3_400, "x second");
    let x_seen = [seen_of(&gate, &x_first), seen_of(&gate, &x_second)];
    let y_seen = seen_of(&gate, &y_only);
    Bench {
        gate,
        x,
        y,
        x_held: [x_first, x_second],
        x_seen,
        y_seen,
    }
}

/// What a read must leave as it was: every row outside the Gate's own tables, and every held act.
fn left_as_it_was(gate: &Gate) -> BTreeMap<RowKey, Vec<u8>> {
    let gates_own = Name::new("gate");
    let view = gate.store.snapshot();
    view.raw_rows()
        .filter(|(key, _)| !key.table.is_under(&gates_own) || key.table == TABLE_HELD)
        .map(|(key, row)| (key.clone(), row.to_stored()))
        .collect()
}

/// X is shown X's two waiting held acts, oldest first, and none of Y's; Y is shown Y's one and
/// none of X's. Each shows the held act's verb and place, the moment its ask opened and the ask.
/// The read appends no act and leaves every row and every held act as it stood.
#[test]
fn each_caller_is_shown_their_own_waiting_held_acts_and_none_of_anothers() {
    let Bench {
        mut gate,
        x,
        y,
        x_seen,
        y_seen,
        ..
    } = bench();
    let [x_first, x_second] = x_seen;
    assert!(x_first.since < y_seen.since && y_seen.since < x_second.since);
    for seen in [&x_first, &x_second, &y_seen] {
        assert_eq!(seen.verb, memory::ERASE);
        assert_eq!(seen.place, home());
        assert_eq!(ask_state(&gate, seen.ask), AskState::Open, "each ask waits");
    }

    let before = left_as_it_was(&gate);
    let call = person_call(
        &x,
        &mut gate,
        4_000,
        "x's list",
        OWN_HELD_ACTS,
        &(),
        vault_place(),
    );
    let (output, receipt) = done_with_receipt(call);
    let xs = listed(&output);
    assert_eq!(
        xs,
        vec![x_first.clone(), x_second.clone()],
        "X's two, oldest first"
    );
    assert!(
        xs.iter().all(|seen| seen.ask != y_seen.ask),
        "and none of Y's"
    );
    assert_eq!(receipt.actor, Holder::person(x.id));
    assert!(receipt.acts.is_empty(), "the read appends no act");
    assert!(left_as_it_was(&gate) == before, "and changes no row");

    let ys = own_held_acts(&y, &mut gate, 4_100);
    assert_eq!(ys, vec![y_seen.clone()], "Y's one");
    let xs_asks = [x_first.ask, x_second.ask];
    assert!(
        ys.iter().all(|seen| !xs_asks.contains(&seen.ask)),
        "and none of X's"
    );
}

/// The Owner, whom each of X's and Y's asks reaches, is shown none of those acts: the asks put to
/// the Owner stay `checkin.open_asks`. Once the Owner holds an act of their own, that one alone is
/// shown, and X and Y are still shown their own alone.
#[test]
fn the_owner_is_shown_only_their_own_held_act_never_the_asks_put_to_them() {
    let Bench {
        mut gate,
        x,
        y,
        x_seen,
        y_seen,
        ..
    } = bench();
    let open = owner_call(
        &mut gate,
        4_000,
        "the owner's asks",
        OPEN_ASKS,
        &(),
        vault_place(),
    );
    let open: Vec<OpenAskSeen> = postcard::from_bytes(&done(open)).unwrap();
    let put_to_the_owner: BTreeSet<AskId> = open.iter().map(|seen| seen.ask).collect();
    let others: BTreeSet<AskId> = [x_seen[0].ask, x_seen[1].ask, y_seen.ask].into();
    assert_eq!(
        put_to_the_owner, others,
        "the Owner is asked about each act of X and Y"
    );
    let none = Vec::<OwnHeldActSeen>::new();
    assert_eq!(
        owners_own_held_acts(&mut gate, 4_100),
        none,
        "and is shown none of them"
    );

    // The Owner's own erase, held for the Owner's own confirm.
    let put = owner_call(
        &mut gate,
        4_200,
        "owner put",
        memory::PUT_RECORD,
        &record("owner", 4_200),
        home(),
    );
    let rec: RowKey = postcard::from_bytes(&done(put)).unwrap();
    let erase = owner_call(&mut gate, 4_300, "owner erase", memory::ERASE, &rec, home());
    let owners = seen_of(&gate, &held(erase));
    assert_eq!(owners_own_held_acts(&mut gate, 4_400), vec![owners]);
    assert_eq!(own_held_acts(&x, &mut gate, 4_500), x_seen.to_vec());
    assert_eq!(own_held_acts(&y, &mut gate, 4_600), vec![y_seen]);
}

/// The Owner denies X's older act: its ask is answered with a no and the act leaves X's list at
/// once, while X's other act still waits and stays.
#[test]
fn a_denied_ask_leaves_the_list_at_once() {
    let Bench {
        mut gate,
        x,
        x_seen,
        ..
    } = bench();
    let [first, second] = x_seen;
    owner_answers(&mut gate, 5_000, first.ask, Reply::Deny);
    assert_eq!(ask_state(&gate, first.ask), AskState::Answered);
    assert_eq!(own_held_acts(&x, &mut gate, 5_100), vec![second]);
}

/// The Owner withdraws the ask of X's older act: the act leaves X's list at once.
#[test]
fn a_withdrawn_ask_leaves_the_list_at_once() {
    let Bench {
        mut gate,
        x,
        x_seen,
        ..
    } = bench();
    let [first, second] = x_seen;
    let why = WithdrawReason::RunCancelled;
    let args = WithdrawArgs {
        ask: first.ask,
        why,
    };
    done(owner_call(
        &mut gate,
        5_000,
        "withdraw",
        WITHDRAW,
        &args,
        home(),
    ));
    assert_eq!(ask_state(&gate, first.ask), AskState::Withdrawn);
    assert_eq!(own_held_acts(&x, &mut gate, 5_100), vec![second]);
}

/// The Owner's yes ends the ask at once: the act leaves X's list before it has run, while its
/// held row still stands, and stays gone once a tick ran it and its held row left.
#[test]
fn an_approved_ask_leaves_the_list_at_once_and_after_its_act_ran() {
    let Bench {
        mut gate,
        x,
        x_held,
        x_seen,
        ..
    } = bench();
    let [first, second] = x_seen;
    owner_answers(&mut gate, 5_000, first.ask, Reply::ApproveOnce);
    assert_eq!(ask_state(&gate, first.ask), AskState::Answered);
    assert!(
        read_held(&gate.store.snapshot(), &x_held[0]).is_some(),
        "not run yet"
    );
    assert_eq!(own_held_acts(&x, &mut gate, 5_100), vec![second.clone()]);

    for n in 0..8 {
        if read_held(&gate.store.snapshot(), &x_held[0]).is_none() {
            break;
        }
        let report = gate.tick(at(5_200 + n), TickBudget { max_steps: 1 });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert!(
        read_held(&gate.store.snapshot(), &x_held[0]).is_none(),
        "the yes ran the act"
    );
    assert_eq!(own_held_acts(&x, &mut gate, 5_300), vec![second]);
}

/// Silence lets no held act go: the asker set no cutoff, so `checkin.let_go` is refused, and the
/// ladder used up in silence holds each ask, which still waits. X's two acts stay listed as they
/// were.
#[test]
fn an_ask_the_ladders_silence_holds_still_waits_and_stays_listed() {
    let Bench {
        mut gate,
        x,
        x_seen,
        ..
    } = bench();
    let let_go = AskArgs { ask: x_seen[0].ask };
    let answer = owner_call(&mut gate, 5_000, "let go", LET_GO, &let_go, home());
    assert_eq!(refused_word(answer), words::CUTOFF_NOT_COME);

    let after_the_ladder = x_seen[1].since.0 + DAY + 1_000;
    gate.tick(at(after_the_ladder), TickBudget::default());
    for seen in &x_seen {
        let state = ask_state(&gate, seen.ask);
        assert_eq!(state, AskState::Held, "the used-up ladder holds the ask");
        assert!(state.is_waiting(), "a held ask still waits");
    }
    let xs = own_held_acts(&x, &mut gate, after_the_ladder + 1_000);
    assert_eq!(xs, x_seen.to_vec());
}

/// Two acts held at one moment are shown in the order of their asks.
#[test]
fn acts_held_at_one_moment_are_shown_in_the_order_of_their_asks() {
    let mut gate = open_gate();
    let x = member(&mut gate, 2_000, "X");
    let put = |gate: &mut Gate, ms: u64, text: &str| -> RowKey {
        let put = memory::PUT_RECORD;
        let out = done(person_call(
            &x,
            gate,
            ms,
            text,
            put,
            &record(text, ms),
            home(),
        ));
        postcard::from_bytes(&out).unwrap()
    };
    let (one, other) = (put(&mut gate, 3_000, "one"), put(&mut gate, 3_100, "other"));
    let erase = |gate: &mut Gate, rec: &RowKey, name: &str| {
        held(person_call(
            &x,
            gate,
            3_500,
            name,
            memory::ERASE,
            rec,
            home(),
        ))
    };
    let one = erase(&mut gate, &one, "erase one");
    let other = erase(&mut gate, &other, "erase other");
    let mut seen = vec![seen_of(&gate, &one), seen_of(&gate, &other)];
    assert_eq!(seen[0].since, seen[1].since, "asked at one moment");
    seen.sort_by_key(|seen| seen.ask);
    assert_eq!(own_held_acts(&x, &mut gate, 4_000), seen);
}

/// The registered body of `checkin.own_held_acts`, run as the Gate runs a body once a call is
/// proved and judged, as `actor`.
fn run_body(gate: &Gate, actor: Holder, input: &[u8]) -> Result<CoreAnswer, Refusal> {
    let verb = core_verbs()
        .into_iter()
        .find(|verb| verb.decl.name == OWN_HELD_ACTS);
    let verb = verb.expect("checkin.own_held_acts is a verb of the core");
    let times = at(5_000);
    let view = gate.store.snapshot();
    let cx = ActContext {
        actor,
        for_whom: actor,
        place: vault_place(),
        settings: Default::default(),
        at: times.recording,
        act: Id::of(P, &[&actor.id.to_stored(), input]),
        scope: ScopeValue::nothing(actor.id, times.authority),
    };
    let facts = CoreFacts {
        folded: &gate.folded,
        tables: &gate.tables,
        machine: gate.machine,
        copy: gate.copy,
        times,
        signer: None,
        large_bytes_of: &|key| view.blobs_of_row(key),
        called_by: None,
        parent_fields: &[],
        children_in_vault: &|key, field| core_memory::children_of(&view, key, field),
        owner_access_of: &|| core_decls::grant::OwnerAccess::Closed,
    };
    (verb.run)(&cx, &view, input, &facts)
}

/// The verb's body, run outside the Gate, is refused with the word of a body that is not handed
/// what its move needs, for a caller with held acts and for the Owner alike: never an empty list.
/// Through the Gate the same caller is answered with their acts.
#[test]
fn the_body_run_outside_the_gate_is_refused_never_answered_with_an_empty_list() {
    let Bench {
        mut gate,
        x,
        x_seen,
        ..
    } = bench();
    let owner = gate.folded.owners()[0];
    let input = frame(
        &gate,
        &OWN_HELD_ACTS,
        postcard::to_allocvec(&()).unwrap(),
        vault_place(),
    );
    for actor in [Holder::person(x.id), Holder::person(owner)] {
        let answer = run_body(&gate, actor, &input);
        let refusal = answer.expect_err("the body is refused outside the Gate");
        assert_eq!(refusal.word, words::BODY_NEEDS_HANDLE);
        assert!(
            refusal.why.contains("checkin.own_held_acts"),
            "{}",
            refusal.why
        );
    }
    assert_eq!(own_held_acts(&x, &mut gate, 5_100), x_seen.to_vec());
}

/// A walker that reads the bytes of one form as the type the walk names for it and writes them
/// again, as the door reads a call's answer through the form its verb names.
struct Trip {
    name: Name,
    bytes: Vec<u8>,
    back: Option<Vec<u8>>,
}

impl FormWalker for Trip {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        if name == self.name {
            let value: T = postcard::from_bytes(&self.bytes).expect("the bytes read as the form");
            self.back = Some(postcard::to_allocvec(&value).expect("the form writes"));
        }
    }

    fn bytes(&mut self, _name: Name) {}
}

/// Every form a core verb names is walked once and no other, the verb's answer among them as the
/// list of what it shows. The Gate's answer, read through the walk as that form (as the door reads
/// it before it writes the form's JSON), writes back to the same bytes.
#[test]
fn the_answer_form_is_walked_once_and_reads_the_gates_answer() {
    let verbs = core_verbs();
    let decl = &verbs
        .iter()
        .find(|verb| verb.decl.name == OWN_HELD_ACTS)
        .expect("declared")
        .decl;
    let forms = (decl.input.as_str(), decl.output.as_str());
    assert_eq!(forms, ("checkin.nothing", "checkin.own_held_acts_seen"));
    assert_eq!(decl.power, powers::READ);
    assert!(!decl.is_write(), "a read");

    let named: BTreeSet<Name> = verbs
        .iter()
        .flat_map(|verb| [verb.decl.input.clone(), verb.decl.output.clone()])
        .collect();
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    assert_eq!(
        walked.twice(),
        Vec::<Name>::new(),
        "no form is walked twice"
    );
    assert_eq!(
        walked.names(),
        named,
        "every form a core verb names is walked, and no other"
    );
    let how: Vec<&Walked> = walked
        .0
        .iter()
        .filter(|(name, _)| *name == decl.output)
        .map(|(_, how)| how)
        .collect();
    let list = Walked::Form(std::any::type_name::<Vec<OwnHeldActSeen>>());
    assert_eq!(how, vec![&list]);

    let Bench {
        mut gate,
        x,
        x_seen,
        ..
    } = bench();
    let call = person_call(
        &x,
        &mut gate,
        5_000,
        "x's list",
        OWN_HELD_ACTS,
        &(),
        vault_place(),
    );
    let bytes = done(call);
    assert_eq!(listed(&bytes), x_seen.to_vec());
    let mut trip = Trip {
        name: decl.output.clone(),
        bytes: bytes.clone(),
        back: None,
    };
    core_gate_bodies::forms::all(&mut trip);
    assert_eq!(
        trip.back,
        Some(bytes),
        "the answer goes through its form and back unchanged"
    );
}
