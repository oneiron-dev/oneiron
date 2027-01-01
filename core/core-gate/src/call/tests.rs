//! Use a rootless bench for interrupted writes and an owner-key vault for signed calls.
use super::*;
use crate::call::nested::tests::admitted;
use crate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use crate::core_body::part_b::{checkin::AnswerArgs, grant::GIVE};
use crate::folded::{FoldContext, Folded};
use crate::kinds::TABLE_RECEIPT;
use crate::open::vault_place;
use crate::types::{CallAnswer, CallId, CallReq, Ports};
use crate::verbs::build_verb_table;
pub(crate) use crate::walk::bench::{at, done};
use crate::walk::verbs::{Call, verbs};
use core_base::fingerprint::Purpose;
use core_checkin::{AskId, ProofKind, Reply};
use core_decls::grant::powers::WORK;
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, Reach};
use core_pack::{PackState, Verdict};
use core_pack_api::{
    ActInput, Answer, BodyForm, CompiledBody, Declaration, EffectDecl, HookDecl, HookOutcome,
    HookPoint, OutcomeKind, PortOperation, Undo, VerbDecl, Version,
};
use core_people::person::{PersonRow, first_person, part_from_rows, person_draft};
use core_people::{PersonId, PersonKind, Presented, Standing};
use core_rows::memory::Source;
use core_rows::replica::CopyState;
use core_rows::scope::Moment;
use core_rows::scope::level;
use core_rows::store::{Change, Draft, KindDecl, Shape, Stamp};
use core_store::{Store, WriteHandle};
use rooted::{Caller, Device, Vault, open_args};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

mod line_of_calls;
mod plain_reads_leave_nothing;
mod read_group;
pub(crate) mod rooted;
mod step_profile;

const P: Purpose = Purpose::new("test.gate.call");

pub(super) const NOTES: Name = Name::new("notes");
pub(super) const NOTE: Name = Name::new("notes.note");
pub(super) const MEMO: Name = Name::new("notes.memo");
pub(super) const NOTES_WRITE: Name = Name::new("notes.write");
const NOTES_LIST: Name = Name::new("notes.list");
const NOTES_TRESPASS: Name = Name::new("notes.trespass");
const NOTES_RELAY: Name = Name::new("notes.relay");
const NOTES_QUIET: Name = Name::new("notes.quiet");
const NOTES_BAD_INPUT: Name = Name::new("notes.bad_input");
const OTHER: Name = Name::new("other");
const OTHER_THING: Name = Name::new("other.thing");

pub(super) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
pub(super) fn world() -> Place {
    Place::whole_world(id("world"))
}
pub(super) fn ann() -> PersonId {
    PersonId::of(&[b"ann"])
}
pub(super) fn bob() -> PersonId {
    PersonId::of(&[b"bob"])
}
pub(crate) fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("a test value encodes")
}

pub(super) fn before_hook(name: Name, verb: Name, outcomes: Vec<OutcomeKind>) -> HookDecl {
    HookDecl {
        name,
        at: core_pack_api::HookAt::Before(core_pack_api::VerbSelector {
            verbs: vec![core_pack_api::VerbPattern::Exact(verb)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes,
    }
}

fn notes() -> Declaration {
    let mut d = Declaration::new(NOTES, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let mut memo = KindDecl::new(MEMO, core_rows::memory::TABLE_RECORD, Shape::Record);
    memo.indexed = core_rows::store::Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table), memo];
    d.effects = vec![EffectDecl {
        name: Name::new("notes.keep"),
        guarded: false,
    }];
    let write = |name: Name| {
        VerbDecl::write(
            name,
            Name::new("notes.text"),
            Name::new("notes.done"),
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb: NOTES_WRITE },
            &[Name::new("notes.keep")],
        )
    };
    let mut quiet = write(NOTES_QUIET);
    quiet.answer_not_kept = true;
    d.verbs = vec![
        write(NOTES_WRITE),
        write(NOTES_TRESPASS),
        write(NOTES_RELAY),
        quiet,
        VerbDecl::read(
            NOTES_LIST,
            Name::new("notes.query"),
            Name::new("notes.count"),
        ),
    ];
    d.jobs = [NOTES_WRITE, NOTES_LIST, NOTES_QUIET]
        .map(|verb| core_decls::schedule::JobDecl::new(verb, core_decls::schedule::When::PerArming))
        .into();
    d.hooks = vec![before_hook(
        Name::new("notes.guard"),
        NOTES_WRITE,
        vec![
            OutcomeKind::Continue,
            OutcomeKind::Skip,
            OutcomeKind::Rewrite,
        ],
    )];
    d
}

fn other() -> Declaration {
    let mut d = Declaration::new(OTHER, Version::new(1, 0, 0));
    d.kinds = vec![KindDecl::new(OTHER_THING, OTHER_THING, Shape::Table).both_stand()];
    d
}

pub(super) fn text_of(input: &[u8], bad: Name) -> Result<String, Refusal> {
    let frame: ActInput =
        postcard::from_bytes(input).map_err(|_| Refusal::new(bad.clone(), "no frame"))?;
    postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(bad, "no text"))
}

fn run_notes(call: Call<'_>) -> Result<Answer, Refusal> {
    use core_pack_api::InnerCall;

    let write = |text: String| {
        let key = RowKey::new(NOTE, text.as_bytes().to_vec());
        Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::of(key, NOTE, call.context.place, &text))
    };
    let mut answer = Answer::default();
    match call.verb.as_str() {
        "notes.write" => {
            answer.output = b"written".to_vec();
            answer.batch = write(text_of(call.input, NOTES_BAD_INPUT)?);
        }
        "notes.quiet" => answer.output = b"off the record".to_vec(),
        "notes.list" => answer.output = encode(&(call.view.scan(&NOTE, b"").len() as u32)),
        "notes.trespass" => {
            let key = RowKey::new(OTHER_THING, b"t".to_vec());
            answer.batch = Batch::new().put(Draft::of(
                key,
                OTHER_THING,
                call.context.place,
                &"mine now".to_string(),
            ));
        }
        "notes.relay" => {
            let frame = put_record_frame("relayed words", b"relay");
            match call.core.call_verb(&PUT_RECORD, &frame) {
                InnerCall::Done(inner) => answer.output = inner,
                InnerCall::DoneNotAtHand(_) => {}
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Refused(refusal) => return Err(refusal),
            }
            answer.batch = write("relayed".into());
        }
        _ => {
            return Err(Refusal::new(
                Name::new("notes.no_such_verb"),
                "not a verb of notes",
            ));
        }
    }
    Ok(answer)
}

fn guard_note(point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
    Ok(match text_of(&point.args, NOTES_BAD_INPUT)?.as_str() {
        "skip me" => vec![HookOutcome::Skip {
            reason: "the guard keeps this one out".into(),
        }],
        "rewrite me" => vec![HookOutcome::Rewrite(text_frame("rewritten"))],
        _ => vec![HookOutcome::Continue],
    })
}

pub(crate) fn secret_args(
    account: Id,
    purpose: Name,
    value: &[u8],
) -> crate::core_body::part_b::secret::PutArgs {
    use core_secret::broker::{Binding, Destination, Placement};

    crate::core_body::part_b::secret::PutArgs {
        bindings: vec![Binding {
            account,
            destination: Destination {
                host: "api.example.com".into(),
                subdomains: false,
            },
            purpose,
        }],
        placement: Placement::BearerHeader,
        paid: false,
        value: value.to_vec(),
    }
}

pub(crate) fn record(text: &str, origin: &[u8]) -> PutRecordInput {
    PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: 0,
        written_from: vec![],
        origin: origin.to_vec(),
        occurred: None,
    }
}

fn put_record_frame(text: &str, origin: &[u8]) -> Vec<u8> {
    let args = PutRecordInput {
        kind: MEMO,
        level: level::PRIVATE,
        ..record(text, origin)
    };
    proofs_host::openings::at(world(), &args).encode()
}

fn put(tag: &str, text: &str, origin: &[u8], for_whom: Option<PersonId>) -> CallReq {
    req(
        tag,
        PUT_RECORD,
        put_record_frame(text, origin),
        for_whom.map(Holder::person),
    )
}

fn stamp() -> Stamp {
    Stamp {
        who: ann().0,
        when: Moment(1),
        basis: id("the first commit"),
        machine: id("machine"),
    }
}

fn apply(w: &mut WriteHandle, b: Batch) {
    w.apply(Change::from_batch(b, &stamp()))
        .expect("a setup batch applies");
}

fn install_active(store: &Store, w: &mut WriteHandle, decl: &Declaration) {
    let (row, b) = core_pack::install(&store.snapshot(), decl, world()).expect("the pack installs");
    apply(w, b);
    if row.state == PackState::Candidate {
        let verdict = Verdict {
            hash: decl.content_hash(),
            passed: true,
        };
        apply(
            w,
            core_pack::record_verdict(&store.snapshot(), &decl.name, verdict, world())
                .expect("its test passed"),
        );
    }
}

/// The vault of start C, as `open` would leave it after the first commit (no root).
pub(super) fn bench() -> Gate {
    bench_on(Store::open_in_memory(), None)
}

/// [`bench`] on the store given, with the pack `more` and its body besides.
pub(super) fn bench_on(
    (store, mut w): (Store, WriteHandle),
    more: Option<(Declaration, Arc<dyn CompiledBody + Send + Sync>)>,
) -> Gate {
    let core_verbs = crate::core_body::all();
    let core = crate::tables::core_decl().expect("checked core");
    let decl = notes();
    let body = verbs(decl.pin(), run_notes).with_hook(|_, _, _, point| guard_note(point));
    let mut compiled = vec![decl, other()];
    let mut bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> = vec![Arc::new(body)];
    if let Some((decl, body)) = more {
        compiled.push(decl);
        bodies.push(body);
    }
    let tables = crate::tables::put_together(&core, &compiled)
        .expect("the core and the test packs put together");
    w.set_kinds(&tables.kinds)
        .expect("the kinds are handed to the Store");
    let copy = CopyState {
        storage: id("copy"),
        joined: true,
    };

    // The first commit, from the lower crates' own first-commit functions.
    apply(
        &mut w,
        Batch::new().put(core_rows::store::storage_id_draft(copy.storage, world())),
    );
    apply(
        &mut w,
        core_pack::first_commit(&core, world()).expect("the core's catalogue row"),
    );
    apply(&mut w, core_setting::first_commit(&tables.keys));
    apply(
        &mut w,
        first_person(ann(), PersonKind::Human, "ann", world()),
    );
    let people = part_from_rows(&store.snapshot());
    let (_, grants) = core_grant::rows::first_commit(
        ann(),
        Vec::new(),
        [1; 32],
        &core_vault::log::log_place(),
        id("receipt one"),
        &people,
    )
    .expect("the first Grants");
    apply(&mut w, grants);
    // A second person, admitted, with no Grant.
    let bob_row = PersonRow {
        person: bob(),
        kind: PersonKind::Human,
        standing: Standing::In,
        label: "bob".into(),
        first: false,
        face: None,
    };
    apply(&mut w, Batch::new().put(person_draft(&bob_row, world())));
    for decl in &compiled {
        install_active(&store, &mut w, decl);
    }

    let verbs = build_verb_table(&tables, &core_verbs, &bodies, &store.snapshot())
        .expect("the table of verbs");
    let snapshot = store.snapshot();
    let cx = FoldContext {
        tables: &tables,
        times: at(10),
        machine: id("machine"),
        copy: &copy,
    };
    let folded = Folded::from_rows(&snapshot, &cx).expect("no root: the parts from rows");
    let mut gate = Gate::from_parts(
        store,
        w,
        core_secret::Keystore::in_memory(),
        folded,
        Arc::new(tables),
        Arc::new(verbs),
        id("machine"),
        copy,
        Ports::default(),
    );
    gate.bodies = bodies;
    gate.compiled = compiled;
    gate
}

pub(super) fn req(call: &str, verb: Name, input: Vec<u8>, for_whom: Option<Holder>) -> CallReq {
    CallReq {
        call: CallId::of(&[call.as_bytes()]),
        verb,
        input,
        presented: Presented::OneMachine,
        for_whom,
        place: world(),
    }
}

pub(crate) fn args_frame<T: Serialize>(args: &T) -> Vec<u8> {
    proofs_host::openings::plain(args).encode()
}

pub(super) fn text_frame(text: &str) -> Vec<u8> {
    args_frame(&text)
}

pub(crate) fn refused(answer: CallAnswer) -> (Refusal, Option<Receipt>) {
    match answer {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("the act was not refused: {other:?}"),
    }
}

pub(crate) fn held_of(answer: CallAnswer) -> (HeldId, Receipt) {
    match answer {
        CallAnswer::Held { held, receipt } => (held, receipt),
        other => panic!("the act was not held: {other:?}"),
    }
}

fn record_key(origin: &[u8]) -> RowKey {
    RowKey::by_id(
        core_rows::memory::TABLE_RECORD,
        core_memory::record_id(&MEMO, origin).0,
    )
}

/// The Owner gives `holder` the powers at the world (Grant's rows: the vault has no root).
pub(super) fn give(gate: &mut Gate, call: &str, holder: Holder, powers: &[Name]) -> GrantId {
    // Jobs run at vault level even when a person would be judged at world level.
    let reach = if holder.kind == core_decls::grant::HolderKind::Pack {
        Reach::Vault
    } else {
        Reach::At(world())
    };
    let g = Give::new(
        holder,
        None,
        powers.iter().cloned().collect(),
        reach,
        GrantKind::Ordinary,
    );
    done(gate.call(req(call, GIVE, args_frame(&g), None), at(20)));
    let standing = gate.folded.grant.standing_of(&holder);
    standing
        .last()
        .map(|g| g.id)
        .expect("the Grant stands in the folded state made again from rows")
}

fn receipts(gate: &Gate) -> Vec<Receipt> {
    gate.store
        .snapshot()
        .scan(&TABLE_RECEIPT, b"")
        .into_iter()
        .map(|(_, row)| row.read_in_form().expect("valid receipt"))
        .collect()
}

/// The Owner answers the ask of a held act with a go for exactly its effect.
pub(super) fn approve(gate: &mut Gate, call: &str, held: &HeldId) {
    let (row, _) = read_held(&gate.store.snapshot(), held).expect("the held act is a row");
    let a = AnswerArgs {
        ask: row.ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::ConfirmByHand,
        effect: row.effect,
    };
    done(gate.call(
        req(call, Name::new("checkin.answer"), args_frame(&a), None),
        at(40),
    ));
}

pub(super) fn nested_as(outer: CallId, actor: Holder, ordinal: u32) -> Origin {
    Origin::Nested {
        outer,
        chain: vec![actor],
        fills: None,
        in_fill: 0,
        audience: vec![],
        bound: vec![],
        read: vec![],
        carried: None,
        ordinal,
    }
}

impl Vault {
    pub(super) fn grant_at(&mut self, holder: Holder, powers: &[Name], place: Place) -> GrantId {
        self.issue_grant(Give::new(
            holder,
            None,
            powers.iter().cloned().collect(),
            Reach::At(place),
            GrantKind::Ordinary,
        ))
    }

    pub(super) fn add_to_room(&mut self, room: Id, place: Place, who: Id) {
        use crate::core_body::part_a::scope::{ADD_TO_ROOM, RoomAdd};

        let add = RoomAdd {
            room,
            who,
            history: core_scope::log::History::Full,
            role: None,
        };
        let frame = proofs_host::openings::at(place, &add);
        done(self.call_at(ADD_TO_ROOM, frame, vault_place()));
    }

    pub(super) fn room_at(&mut self, place: Place, guest: Option<PersonId>) -> (Id, RowKey) {
        use crate::core_body::part_a::scope::{MAKE_ROOM, Nothing};
        let frame = proofs_host::openings::at(place, &Nothing);
        let answer = done(self.call_at(MAKE_ROOM, frame, vault_place())).0;
        let room = postcard::from_bytes(&answer).expect("room id");
        if let Some(guest) = guest {
            self.add_to_room(room, place, guest.0);
        }
        let key = RowKey::by_id(core_scope::TABLE_ROOM, room);
        assert!(self.gate.store.snapshot().get(&key).is_some());
        (room, key)
    }
}

fn job(verb: Name) -> Origin {
    Origin::Job {
        pack: NOTES,
        job: verb,
        work: id("work"),
    }
}

#[test]
fn ga_1_an_applied_act_and_its_receipt_land_at_one_commit_number() {
    let mut gate = bench();
    let before = gate.seq();
    let (_, receipt) = done(gate.call(put("put", "the first words", b"o1", None), at(30)));
    assert_eq!(gate.seq(), before + 1, "one commit");
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(receipt.actor, Holder::person(ann()));
    assert!(
        !receipt.under.is_empty(),
        "the receipt names the Grant the act ran under"
    );
    let snap = gate.store.snapshot();
    let row = snap.get(&record_key(b"o1")).expect("the record landed");
    assert_eq!(
        row.stamp.basis, receipt.id.0,
        "the row's basis is the receipt of the same commit"
    );
    assert_eq!(
        commit::read_receipt(&snap, &receipt.id),
        Some(receipt.clone())
    );
    assert!(receipt.changed.contains(&record_key(b"o1")));
}

#[test]
fn ga_1_a_refused_act_has_a_receipt_and_no_row_of_its_own() {
    let mut gate = bench();
    let before = gate.seq();

    let (refusal, receipt) =
        refused(gate.call(put("for bob", "words", b"o2", Some(bob())), at(30)));
    assert_eq!(
        refusal.word,
        core_grant::words::MISSING_POWER,
        "Grant's word"
    );
    let receipt = receipt.expect("a refusal leaves a receipt");
    assert_eq!(
        (receipt.end, receipt.word.clone()),
        (ReceiptEnd::Refused, Some(core_grant::words::MISSING_POWER))
    );
    assert!(receipt.changed.is_empty(), "nothing the act asked for");
    assert_eq!(gate.seq(), before + 1, "the receipt's commit alone");
    assert!(gate.store.snapshot().get(&record_key(b"o2")).is_none());
}

#[test]
fn ga_2_a_grant_taken_back_between_the_judgement_and_the_write_refuses_and_writes_nothing() {
    let mut gate = bench();
    let grant = give(&mut gate, "give bob", Holder::person(bob()), &[WORK]);
    let t = at(50);
    let flight = admitted(&gate, put("for bob", "words", b"o3", Some(bob())), t);
    let read = gate.read_state(t);
    let judged =
        judge_flight(&gate, &read, &flight, true).expect("bob holds the power at the call");

    done(gate.call(
        req(
            "take back",
            Name::new("grant.take_back"),
            args_frame(&TakeBack { grant }),
            None,
        ),
        at(51),
    ));
    let Ran::Answered(out) = run_body(&mut gate, &flight, &judged, t).expect("the body ran") else {
        panic!("the body waits on no inner act")
    };
    let (refusal, receipt) = refused(write(&mut gate, &flight, &judged, out, Vec::new(), t));
    assert_eq!(refusal.word, crate::words::POWER_ENDED);
    assert!(
        refusal
            .why
            .contains(core_grant::words::MISSING_POWER.as_str()),
        "Grant's word in the reason: {}",
        refusal.why
    );
    assert!(
        gate.store.snapshot().get(&record_key(b"o3")).is_none(),
        "nothing of the batch was written"
    );
    assert_eq!(receipt.expect("a receipt").end, ReceiptEnd::Refused);
}

#[test]
fn ga_3_the_same_request_gives_the_first_answer_another_is_refused_a_refusal_runs_again() {
    let mut gate = bench();

    let call = put("once", "words", b"o4", None);
    let (first, r1) = done(gate.call(call.clone(), at(30)));
    let seq = gate.seq();
    let (again, r2) = done(gate.call(call.clone(), at(31)));
    assert_eq!(
        (again, r2.id),
        (first, r1.id),
        "the first answer and its receipt"
    );
    assert_eq!(gate.seq(), seq, "writes nothing");

    let mut other = call.clone();
    other.input = put_record_frame("other words", b"o5");
    let (refusal, receipt) = refused(gate.call(other, at(32)));
    assert_eq!(
        (refusal.word, receipt),
        (crate::words::CALL_ID_REUSED, None)
    );
    assert_eq!(gate.seq(), seq);

    let for_bob = put("for bob", "bob's words", b"o6", Some(bob()));
    assert_eq!(
        refused(gate.call(for_bob.clone(), at(33))).0.word,
        core_grant::words::MISSING_POWER
    );
    give(&mut gate, "give bob", Holder::person(bob()), &[WORK]);
    done(gate.call(for_bob, at(34)));
    assert!(gate.store.snapshot().get(&record_key(b"o6")).is_some());
}

/// The notes pack, under its own Grant, as a due job. Its writes are reversible work, which the pack's standing
/// Grant covers with no ask (card T13); the Owner's row [`always_asks`] holds them, so that the held path is run.
fn pack_gate() -> Gate {
    let mut gate = bench();
    give(
        &mut gate,
        "give notes",
        judge::pack_holder(&NOTES),
        &[NOTES_WRITE, NOTES_LIST],
    );
    always_asks(&mut gate, &NOTES);
    gate
}

/// The Owner's policy row at the vault: the reversible work of this pack always asks.
pub(crate) fn always_asks(gate: &mut Gate, pack: &Name) {
    use core_checkin::{Author, Mode, ModeRow, Subject, Whom};
    let (about, whom, author) = (
        Subject::Class(core_checkin::classes::REVERSIBLE_WORK),
        Whom::Person(PersonId(judge::pack_holder(pack).id)),
        Author::PolicyHolder(ann()),
    );
    let row = ModeRow {
        id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author),
        about,
        at: Reach::Vault,
        whom,
        mode: Mode::AlwaysAsk,
        author,
    };
    let change = crate::core_body::part_b::checkin::ModeChange::Put(row);
    done(gate.call(
        req(
            &format!("{pack} always asks"),
            Name::new("checkin.write_mode_row"),
            args_frame(&change),
            None,
        ),
        at(20),
    ));
}

fn job_call(gate: &mut Gate, verb: Name, text: &str, binds: Vec<RowKey>, ms: u64) -> CallAnswer {
    let input = ActInput {
        args: encode(&text),
        binds,
        ..ActInput::default()
    };
    run(
        gate,
        req(text, verb.clone(), input.encode(), None),
        job(verb),
        at(ms),
    )
}

fn hold_note(gate: &mut Gate, text: &str, binds: Vec<RowKey>, ms: u64) -> HeldId {
    let (held, receipt) = held_of(job_call(gate, NOTES_WRITE, text, binds, ms));
    assert_eq!(receipt.end, ReceiptEnd::Held);
    held
}

fn note(text: &str) -> RowKey {
    RowKey::new(NOTE, text.as_bytes().to_vec())
}

fn rewrite_held(gate: &mut Gate, row: &HeldAct, version: Id) {
    let key = held_key(&row.id);
    let batch = Batch::new()
        .expect(key.clone(), Expected::Version(version))
        .put(Draft::of(key, crate::kinds::KIND_HELD, world(), row));
    let mut plan = crate::open::plan_of(
        CallId(id("tamper")),
        NOTES_WRITE,
        Holder::person(ann()),
        Origin::Host,
        ReceiptEnd::Applied,
        batch,
    );
    plan.header.place = world();
    commit::commit_at(gate, plan, at(41)).expect("replace held row");
}

#[test]
fn ga_4_a_held_act_is_admitted_once_and_the_second_resume_is_refused() {
    let mut gate = pack_gate();
    let held = hold_note(&mut gate, "by the job", vec![], 30);
    let snap = gate.store.snapshot();
    let (row, _) = read_held(&snap, &held).expect("the held act is a row");
    assert!(
        core_checkin::read_ask(&snap, row.ask).is_ok(),
        "its ask is a row of the same commit"
    );
    assert!(
        snap.get(&note("by the job")).is_none(),
        "nothing of the act yet"
    );

    assert_eq!(
        refused(resume_held(&mut gate, held, at(35))).0.word,
        core_checkin::words::NOT_A_GO
    );
    approve(&mut gate, "approve", &held);
    let (output, applied) = done(resume_held(&mut gate, held, at(50)));
    assert_eq!(
        (output, applied.end),
        (b"written".to_vec(), ReceiptEnd::Applied)
    );
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&note("by the job")).is_some(),
        "the effect landed with the spend"
    );
    assert!(
        read_held(&snap, &held).is_none(),
        "the held row went in the same commit"
    );
    let (ask, _) = core_checkin::read_ask(&snap, row.ask).expect("the ask");
    assert_eq!(ask.state, core_checkin::AskState::Spent);

    let (refusal, receipt) = refused(resume_held(&mut gate, held, at(51)));
    assert_eq!((refusal.word, receipt), (crate::words::HELD_ACT_GONE, None));
    // GA-3 for the host: the key of the call now gives the applied answer.
    let (again, replayed) = done(job_call(&mut gate, NOTES_WRITE, "by the job", vec![], 52));
    assert_eq!(replayed.id, applied.id);
    assert_eq!(again, b"written".to_vec());
}

#[test]
fn an_unkept_answer_is_not_kept_for_a_repeat_of_its_call() {
    let mut gate = bench();
    give(
        &mut gate,
        "give notes",
        judge::pack_holder(&NOTES),
        &[NOTES_QUIET],
    );
    let (first, receipt) = done(job_call(&mut gate, NOTES_QUIET, "quiet", vec![], 30));
    assert_eq!(first, b"off the record");
    let kept =
        commit::find_call(&gate.store.snapshot(), &CallId::of(&[b"quiet"])).expect("call recorded");
    assert_eq!(kept.answer, None);
    let before = gate.seq();
    let (again, replayed) = done(job_call(&mut gate, NOTES_QUIET, "quiet", vec![], 31));
    assert!(again.is_empty());
    assert_eq!(replayed.id, receipt.id);
    assert_eq!(gate.seq(), before);
}

#[test]
fn a_held_act_is_not_admitted_for_another_frozen_input_than_the_one_asked_about() {
    let mut gate = pack_gate();
    let held = hold_note(&mut gate, "by the job", vec![], 30);
    approve(&mut gate, "approve", &held);

    let snap = gate.store.snapshot();
    let (mut row, version) = read_held(&snap, &held).expect("the held act is a row");
    row.input = text_frame("another job");
    rewrite_held(&mut gate, &row, version);
    let (refusal, _) = refused(resume_held(&mut gate, held, at(50)));
    assert_eq!(refusal.word, core_checkin::words::OTHER_EFFECT, "{refusal}");
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&note("another job")).is_none(),
        "the other effect never landed"
    );
    assert!(
        snap.get(&note("by the job")).is_none(),
        "nothing of the act landed"
    );
}

#[test]
fn a_resumed_held_act_whose_row_changed_under_it_lands_nothing() {
    let mut gate = pack_gate();
    let held = hold_note(&mut gate, "by the job", vec![], 30);
    approve(&mut gate, "approve", &held);
    let (row, version) = read_held(&gate.store.snapshot(), &held).expect("the held act is a row");
    let read = gate.read_state(at(42));
    let verb = read
        .verbs
        .get(&row.verb)
        .cloned()
        .expect("the verb is in force");
    let mut flight = Flight::from_held(&row, verb, FromOuter::of_row_in(&row.origin, &read));
    flight.resumed = Some((row.clone(), version));
    let judged = judge_flight(&gate, &read, &flight, false).expect("the resumed act judges");
    let Ran::Answered(out) = run_body(&mut gate, &flight, &judged, at(42)).expect("the body ran")
    else {
        panic!("the body waits on no inner act");
    };

    rewrite_held(&mut gate, &row, version);
    let (refusal, _) = refused(write(&mut gate, &flight, &judged, out, Vec::new(), at(43)));
    assert_eq!(refusal.word, crate::words::STALE, "{refusal}");
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&note("by the job")).is_none(),
        "nothing of the act landed"
    );
    assert!(
        read_held(&snap, &held).is_some(),
        "the changed held row stands"
    );
}

#[test]
fn a_held_act_whose_named_row_was_put_after_the_ask_ends_at_the_seams_resume() {
    let mut gate = pack_gate();
    let named = note("the named note");
    let held = hold_note(&mut gate, "by the job", vec![named.clone()], 30);
    let other = hold_note(&mut gate, "the named note", vec![], 31);
    approve(&mut gate, "approve the other write", &other);
    done(resume_held(&mut gate, other, at(45)));
    assert!(
        gate.store.snapshot().get(&named).is_some(),
        "another act put the named row after the ask"
    );
    approve(&mut gate, "approve the naming write", &held);
    let (refusal, receipt) = refused(resume_held(&mut gate, held, at(50)));
    assert_eq!(
        refusal.word,
        crate::effect::words::ENVELOPE_CHANGED,
        "{refusal}"
    );
    assert_eq!(receipt.map(|r| r.end), Some(ReceiptEnd::Dropped));
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&note("by the job")).is_none(),
        "nothing of the act landed"
    );
    assert!(
        read_held(&snap, &held).is_none(),
        "the held act ended with its word"
    );
}

#[test]
fn a_call_naming_a_row_the_callers_view_does_not_give_is_held_and_answered_as_for_a_row_not_there()
{
    let mut gate = pack_gate();
    let first = hold_note(&mut gate, "first", vec![], 30);
    let hidden = held_key(&first);
    let second = hold_note(&mut gate, "second", vec![hidden.clone()], 31);
    let (row, _) = read_held(&gate.store.snapshot(), &second).expect("the second act is held");
    assert_eq!(
        row.origin.named_rows(),
        vec![(hidden.clone(), None)],
        "frozen as a row not there"
    );
    approve(&mut gate, "approve the first", &first);
    done(resume_held(&mut gate, first, at(40)));
    assert!(
        gate.store.snapshot().get(&hidden).is_none(),
        "the hidden row went between the ask and the yes"
    );
    approve(&mut gate, "approve the second", &second);
    let (_, applied) = done(resume_held(&mut gate, second, at(50)));
    assert_eq!(
        applied.end,
        ReceiptEnd::Applied,
        "the hidden row's change tells nothing at the yes"
    );
}

#[test]
fn a_row_of_the_called_packs_kind_is_refused_unless_marked_and_a_marked_row_not_given_is_held_as_absent_alike()
 {
    let mut gate = pack_gate();
    let hidden = held_key(&hold_note(&mut gate, "hidden", vec![], 30));
    let absent = RowKey::new(hidden.table.clone(), b"absent".to_vec());
    let vault = gate.store.snapshot();
    let empty = core_store::Store::open_in_memory().0.snapshot();
    let pack = Name::new("gate");
    for key in [hidden, absent] {
        let frame = ActInput {
            binds: vec![key.clone()],
            ..ActInput::default()
        }
        .encode();
        let naming = |nameable| {
            let sight = held::CalleeSight {
                pack: pack.clone(),
                nameable,
                others_refused: true,
                view: &empty,
            };
            held::FrozenOrigin::Host.naming(&frame, &vault, false, Some(sight))
        };
        assert_eq!(
            naming(vec![]).unwrap_err().word,
            words::NAMED_ROW_NOT_NAMEABLE
        );
        let origin = naming(vec![key.table.clone()]).expect("nameable");
        let (by, rows) = origin.callee_rows().expect("frozen in the callee's view");
        assert_eq!(by, &pack);
        assert_eq!(rows, [(key.clone(), None)]);
        assert!(origin.named_rows_stand(&empty, &empty));
        // Revealing a formerly hidden row must invalidate only the call that named it.
        assert_eq!(
            origin.named_rows_stand(&empty, &vault),
            vault.get(&key).is_none()
        );
    }
}

/// Need BROWSER-N6, read from the declarations: an operation the SENDING pack lists in `Declaration::never_sent_again`
/// is frozen as never sent again on its intent; another operation, or the same one sent by another pack, is not.
#[test]
fn an_operation_the_sending_pack_lists_never_sent_again_is_frozen_so_and_no_other() {
    let mut gate = pack_gate();
    let (port, press) = (Name::new("notes.driver"), Name::new("notes.driver.press"));
    let marked = gate
        .compiled
        .iter_mut()
        .find(|d| d.name == NOTES)
        .expect("the notes pack is compiled");
    marked.never_sent_again = vec![(port.clone(), press.clone())];
    for (sender, operation, never) in [
        (NOTES, press.clone(), true),
        (NOTES, Name::new("notes.driver.look"), false),
        (OTHER, press, false),
    ] {
        let call = core_pack_api::PortCall::new(port.clone(), operation);
        assert_eq!(
            nested::never_sent_again(&gate, &sender, &call),
            never,
            "{sender}"
        );
    }
}

#[test]
fn ga_9_an_answer_bound_to_one_act_is_spent_by_no_other() {
    let mut gate = pack_gate();
    let a = hold_note(&mut gate, "a", vec![], 30);
    let b = hold_note(&mut gate, "b", vec![], 31);
    approve(&mut gate, "approve a", &a);
    // B's held row made to name A's settled ask: Check-in refuses to spend it for B.
    let snap = gate.store.snapshot();
    let (row_a, _) = read_held(&snap, &a).expect("a");
    let (mut row_b, version_b) = read_held(&snap, &b).expect("b");
    row_b.ask = row_a.ask;
    rewrite_held(&mut gate, &row_b, version_b);
    assert_eq!(
        refused(resume_held(&mut gate, b, at(42))).0.word,
        core_checkin::words::OTHER_ACT
    );

    done(resume_held(&mut gate, a, at(43)));
    assert_eq!(
        refused(resume_held(&mut gate, b, at(44))).0.word,
        core_checkin::words::OTHER_ACT
    );
    let snap = gate.store.snapshot();
    assert!(snap.get(&note("b")).is_none(), "B never took effect");
}

#[test]
fn a_dropped_held_act_leaves_a_receipt_its_row_gone_and_its_ask_closed() {
    let mut gate = pack_gate();
    let held = hold_note(&mut gate, "d", vec![], 30);
    let (row, _) = read_held(&gate.store.snapshot(), &held).expect("held");
    let receipt = drop_held(&mut gate, held, core_checkin::words::CLOSED, at(31)).expect("dropped");
    assert_eq!(
        (receipt.end, receipt.word.clone()),
        (ReceiptEnd::Dropped, Some(core_checkin::words::CLOSED))
    );
    let snap = gate.store.snapshot();
    assert!(read_held(&snap, &held).is_none());
    assert!(
        core_checkin::read_ask(&snap, row.ask)
            .expect("the ask")
            .0
            .state
            .is_closed()
    );
    assert_eq!(
        drop_held(&mut gate, held, core_checkin::words::CLOSED, at(32))
            .expect_err("gone")
            .word,
        crate::words::HELD_ACT_GONE
    );
}

#[test]
fn ga_6_a_stale_batch_lands_nothing_and_its_refusals_receipt_does() {
    let mut gate = bench();
    let t = at(30);
    let flight = admitted(&gate, put("first", "first words", b"same", None), t);
    let read = gate.read_state(t);
    let judged = judge_flight(&gate, &read, &flight, true).expect("judged");
    let Ran::Answered(out) =
        run_body(&mut gate, &flight, &judged, t).expect("the body ran on the old state")
    else {
        panic!("the body waits on no inner act")
    };

    let (_, second) = done(gate.call(put("second", "second words", b"same", None), at(31)));
    let (refusal, receipt) = refused(write(&mut gate, &flight, &judged, out, Vec::new(), t));
    assert_eq!(refusal.word, crate::words::STALE);
    let receipt = receipt.expect("the refusal's receipt, in a second commit");
    assert_eq!(
        (receipt.end, receipt.word.clone()),
        (ReceiptEnd::Refused, Some(crate::words::STALE))
    );
    assert!(receipt.changed.is_empty());
    let row = gate
        .store
        .snapshot()
        .get(&record_key(b"same"))
        .expect("the second act's record");
    assert_eq!(
        row.stamp.basis, second.id.0,
        "nothing of the stale batch landed"
    );
    // A stale refusal is not kept: the caller may call again (and is refused again, now by the row itself).
    assert!(commit::find_call(&gate.store.snapshot(), &flight.call).is_none());
}

#[test]
fn a_packs_body_cannot_write_another_packs_table() {
    let mut gate = bench();
    let (refusal, receipt) = refused(gate.call(
        req("trespass", NOTES_TRESPASS, text_frame("t"), None),
        at(30),
    ));
    assert_eq!(refusal.word, crate::words::NOT_YOUR_TABLE);
    assert!(receipt.is_some());
    assert!(
        gate.store
            .snapshot()
            .get(&RowKey::new(OTHER_THING, b"t".to_vec()))
            .is_none()
    );
    // Its own table it may write.
    done(gate.call(req("write", NOTES_WRITE, text_frame("mine"), None), at(31)));
    assert!(gate.store.snapshot().get(&note("mine")).is_some());
}

#[test]
fn a_nested_call_leaves_two_receipts_the_inner_naming_the_outer() {
    let mut gate = bench();
    // Without a Grant of its own the pack on the way cannot carry the inner act (A16).
    let (refusal, _) = refused(gate.call(
        req("relay early", NOTES_RELAY, text_frame("r"), None),
        at(25),
    ));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
    give(&mut gate, "give notes", judge::pack_holder(&NOTES), &[WORK]);
    let call = req("relay", NOTES_RELAY, text_frame("r"), None);
    let (output, outer) = done(gate.call(call.clone(), at(30)));
    assert_eq!(outer.end, ReceiptEnd::Applied);
    let inner: Vec<Receipt> = receipts(&gate)
        .into_iter()
        .filter(|r| r.outer == Some(call.call))
        .collect();
    assert_eq!(
        inner.len(),
        1,
        "the inner act's own receipt names the outer act"
    );
    assert_eq!(inner[0].verb, PUT_RECORD);
    assert_eq!(
        inner[0].actor,
        Holder::person(ann()),
        "the first caller acts"
    );
    assert_ne!(inner[0].id, outer.id);
    assert_eq!(
        postcard::from_bytes::<RowKey>(&output).expect("the inner answer reached the body"),
        record_key(b"relay")
    );
    let snap = gate.store.snapshot();
    assert!(snap.get(&record_key(b"relay")).is_some() && snap.get(&note("relayed")).is_some());
}

#[test]
fn the_verbs_that_need_the_gates_hands_are_routed() {
    let gate = bench();
    assert_eq!(hands::ROUTES.len(), 24);
    let names: BTreeSet<&Name> = hands::ROUTES.iter().map(|r| &r.verb).collect();
    assert_eq!(names.len(), 24, "each once");
    for r in hands::ROUTES {
        let row = gate
            .verbs
            .get(&r.verb)
            .unwrap_or_else(|| panic!("{} is a declared core verb", r.verb));
        assert!(
            matches!(row.body, VerbBody::Core(_)),
            "{} has a core body",
            r.verb
        );
    }
    // Link invitations need the Gate's secret even in a rootless vault.
    assert!(hands::route_of(&Name::new("people.invite"), false).is_some());
    assert!(hands::route_of(&Name::new("people.accept"), false).is_none());
    assert!(hands::route_of(&Name::new("people.accept_invite"), false).is_some());
}

#[test]
fn a_verb_that_needs_the_keystore_runs_with_the_gates_keystore_and_no_row_holds_the_value() {
    use super::tests_joins::no_row_holds;
    use crate::core_body::part_b::secret::{PUT, PutDone, USE};
    let mut gate = bench();
    let value = b"sk-trialfake-start-c-0001";
    let args = secret_args(id("account"), USE, value);
    let request = req("put a secret", PUT, args_frame(&args), None);
    let (output, receipt) = done(gate.call(request, at(30)));
    let put: PutDone = postcard::from_bytes(&output).expect("put");
    assert!(put.handle.starts_with("[secret:"));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert!(gate.keystore.is_saved());
    let key = RowKey::by_id(core_secret::custody::TABLE_CUSTODY, put.secret.0);
    assert!(gate.store.snapshot().get(&key).is_some());
    no_row_holds(&gate, value);
}

#[test]
fn the_words_of_this_module_are_declared_under_the_gate() {
    let w = words::words();
    assert_eq!(w.iter().collect::<BTreeSet<_>>().len(), w.len());
    assert!(w.iter().all(|x| x.is_under(&Name::new("gate"))));
}

fn work_grant() -> (Gate, core_secret::KeyHandle, Give) {
    let mut vault = Vault::open(open_args(vec![], vec![]));
    let bob = vault.admit(PersonKind::Human, "Bob");
    assert!(vault.gate.folded.rooted);
    assert!(vault.gate.folded.people.is_in(&bob));
    let owner = vault.gate.signing_key.expect("owner key");
    let grant = Give::new(
        Holder::person(bob),
        None,
        [WORK].into(),
        Reach::At(vault_place()),
        GrantKind::Ordinary,
    );
    (vault.gate, owner, grant)
}

#[test]
fn a_core_verbs_draft_is_signed_with_the_acting_key_and_folded_in_the_acts_one_commit() {
    let (mut gate, owner, g) = work_grant();
    let before = gate.folded.grant.standing_of(&g.holder).len();
    let t = at(1_200);
    let call = Caller::Owner.request(
        &gate,
        CallId::of(&[b"give, rooted"]),
        GIVE,
        args_frame(&g),
        t,
    );
    let (_, receipt) = done(gate.call(call, t));
    assert_eq!(
        receipt.acts.len(),
        1,
        "one signed act appended in the act's commit"
    );
    let snap = gate.store.snapshot();
    let act = core_vault::log::act(&snap, &receipt.acts[0]).expect("in the log");
    assert_eq!(
        act.body.signer,
        gate.keystore.public(&owner).expect("the owner's key")
    );
    assert_eq!(act.body.kind, core_grant::fold::act_kinds::GIVE);
    assert_eq!(
        core_vault::log::verdict(&snap, &act.id()),
        Some(core_vault::log::Verdict::Counted)
    );
    assert_eq!(
        gate.folded.grant.standing_of(&g.holder).len(),
        before + 1,
        "the fold moved with the commit"
    );
    // With no key for the actor here, the draft cannot be signed.
    gate.signing_key = None;
    let t = at(1_201);
    let call = Caller::Device(&gate.keystore, &owner).request(
        &gate,
        CallId::of(&[b"give again"]),
        GIVE,
        args_frame(&g),
        t,
    );
    assert_eq!(
        refused(gate.call(call, t)).0.word,
        crate::words::NO_KEY_HERE
    );
}
#[test]
fn a_call_asked_before_its_dispatch_is_proved_at_its_challenge_and_dated_at_its_dispatch() {
    let (mut gate, _, g) = work_grant();
    let (asked, now) = (at(1_200), at(1_209));
    let call = Caller::Owner.request(
        &gate,
        CallId::of(&[b"asked before its dispatch"]),
        GIVE,
        args_frame(&g),
        asked,
    );
    assert_eq!(
        refused(gate.call(call.clone(), now)).0.word,
        core_people::words::BAD_PROOF
    );
    let (_, receipt) = done(gate.call_asked_at(call, asked, now));
    assert_eq!(receipt.at, now.recording);
    assert_eq!(gate.asked_at, None);
}

#[test]
fn a_hook_before_the_verb_may_skip_it_or_rewrite_its_arguments_which_are_then_judged_again() {
    let mut gate = bench();
    let (refusal, receipt) = refused(gate.call(
        req("skip", NOTES_WRITE, text_frame("skip me"), None),
        at(30),
    ));
    assert_eq!(refusal.word, words::SKIPPED_BY_HOOK);
    assert!(receipt.is_some());
    assert!(gate.store.snapshot().get(&note("skip me")).is_none());
    done(gate.call(
        req("rewrite", NOTES_WRITE, text_frame("rewrite me"), None),
        at(31),
    ));
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&note("rewritten")).is_some(),
        "the body ran with the rewritten arguments"
    );
    assert!(snap.get(&note("rewrite me")).is_none());
}

pub(super) fn outbound(
    pack: Name,
    verbs: &[Name],
    input: Name,
    output: Name,
    effect: Name,
    undo: Undo,
) -> Declaration {
    let mut d = Declaration::new(pack, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    for verb in verbs {
        d.verbs.push(VerbDecl::write(
            verb.clone(),
            input.clone(),
            output.clone(),
            core_checkin::classes::OUTBOUND_SEND,
            undo.clone(),
            std::slice::from_ref(&effect),
        ));
    }
    d
}

pub(super) struct Post {
    host: &'static str,
    path: &'static str,
}

pub(super) const MAIL_POST: Post = Post {
    host: "smtp.example",
    path: "/send",
};
pub(super) const MODEL_POST: Post = Post {
    host: "model.example",
    path: "/generate",
};

impl Post {
    pub(super) fn offer(&self, d: &mut Declaration, port: Name, send: PortOperation) {
        let offered = core_pack_api::PortDecl::new(port, send.request.clone(), send.answer.clone());
        d.ports_offered.push(offered.with(send));
        d.requests.shapes.push(core_decls::secret::RequestShape {
            host: self.host.into(),
            method: "POST".into(),
            path: self.path.into(),
            class: core_decls::secret::RequestClass::Send,
        });
    }

    pub(super) fn request(&self, body: Vec<u8>) -> core_pack_api::RequestFrame {
        core_pack_api::RequestFrame {
            host: self.host.into(),
            method: "POST".into(),
            path: self.path.into(),
            body,
            ..Default::default()
        }
    }
}

mod checkin_asker_target_fixtures {
    use super::*;
    use crate::core_body::part_b::checkin::{ANSWER, OPEN_ASKS, OpenAskSeen};
    use core_checkin::{AskRow, AskTo};

    pub const WIRE_CHAT: Name = Name::new("wire_chat");
    pub const WIRE_CHAT_SERVE: Name = Name::new("wire_chat.serve");
    pub const MAIL_PACK: Name = Name::new("mail");
    pub const MAIL_SEND: Name = Name::new("mail.send");
    pub const MAIL_SMTP: Name = Name::new("mail.smtp");

    pub fn wire_chat_decl() -> Declaration {
        outbound(
            WIRE_CHAT,
            &[WIRE_CHAT_SERVE],
            Name::new("wire_chat.request"),
            Name::new("wire_chat.answer"),
            Name::new("wire_chat.sent"),
            Undo::OneWay,
        )
    }

    pub fn mail_decl() -> Declaration {
        let request = Name::new("mail.message");
        let answer = Name::new("mail.done");
        let mut d = outbound(
            MAIL_PACK,
            &[MAIL_SEND],
            request.clone(),
            answer.clone(),
            Name::new("mail.sent"),
            Undo::OneWay,
        );
        let send = PortOperation::new(
            Name::new("mail.smtp.send"),
            core_pack_api::Reach::EffectOutside,
            request,
            answer,
        );
        MAIL_POST.offer(&mut d, MAIL_SMTP, send);
        d
    }

    pub enum Hold<'a> {
        Checkin,
        Policy,
        NamedSend { provider: &'a str, account: &'a str },
    }

    pub struct Fixture {
        pub vault: Vault,
        pub agent: Device,
    }

    impl Fixture {
        pub fn open(decl: Declaration, power: Name, ports: Ports) -> Self {
            let body = verbs(decl.pin(), |_| Ok(Answer::default()))
                .with_hook(|_, _, _, _| Ok(vec![HookOutcome::Continue]));
            let mut args = open_args(vec![decl], vec![Arc::new(body)]);
            args.ports = ports;
            let mut vault = Vault::installed(args);
            let agent = vault.device(PersonKind::Agent, "Agent");
            done(vault.call(
                GIVE,
                &Give::new(
                    Holder::person(agent.person),
                    None,
                    [power].into(),
                    Reach::At(vault_place()),
                    GrantKind::Ordinary,
                ),
            ));
            Self { vault, agent }
        }

        pub fn actors(&self) -> [(PersonId, AskTo); 2] {
            let owner = self.vault.owner;
            [
                (self.agent.person, AskTo::Ladder),
                (owner, AskTo::OwnProof(owner)),
            ]
        }

        pub fn hold(
            &mut self,
            actor: PersonId,
            tag: &str,
            input: Vec<u8>,
            kind: Hold<'_>,
        ) -> AskId {
            let caller = if actor == self.agent.person {
                Caller::Device(&self.agent.keys, &self.agent.key)
            } else {
                assert_eq!(actor, self.vault.owner);
                Caller::Owner
            };
            let read = self.vault.read_state();
            let t = read.times;
            let call = CallId::of(&[tag.as_bytes()]);
            let gate = &mut self.vault.gate;
            let req = caller.request(gate, call, WIRE_CHAT_SERVE, input, t);
            let answer = match kind {
                Hold::Checkin => gate.call(req, t),
                policy => {
                    let flight = admitted(gate, req, t);
                    let judged =
                        judge_flight(gate, &read, &flight, false).expect("judge wire_chat");
                    let decision = if let Hold::NamedSend { provider, account } = policy {
                        let mut decision = crate::meter::decision::Assessment::new(
                            gate,
                            &read,
                            crate::effect::IntentKey { call, number: 0 },
                            &WIRE_CHAT_SERVE,
                            vault_place(),
                            Some(actor.0),
                            None,
                        )
                        .decision(crate::meter::EgressOutcome::Held, None);
                        decision.provider = Some(provider.into());
                        decision.account = Some(account.into());
                        Some(decision)
                    } else {
                        None
                    };
                    held::policy_hold_with_decision(
                        gate,
                        &flight,
                        &judged,
                        Name::new("gate.egress_policy"),
                        decision,
                        t,
                    )
                }
            };
            let (held, _) = held_of(answer);
            read_held(&gate.store.snapshot(), &held)
                .expect("held")
                .0
                .ask
        }

        pub fn visible(&mut self, id: AskId, person: PersonId, to: AskTo) -> (AskRow, OpenAskSeen) {
            let gate = &self.vault.gate;
            let (ask, _) = core_checkin::read_ask(&gate.store.snapshot(), id).expect("open ask");
            assert_eq!(ask.asker, person);
            assert_ne!(ask.asker, PersonId(gate.machine));
            assert_eq!(ask.to, to);
            let (raw, _) = done(self.vault.call(OPEN_ASKS, &()));
            let open: Vec<OpenAskSeen> = postcard::from_bytes(&raw).expect("decode open asks");
            let seen = open
                .into_iter()
                .find(|a| a.ask == id)
                .expect("owner sees ask");
            assert_eq!(seen.asker, person);
            (ask, seen)
        }

        pub fn resolve(&mut self, ask: AskRow, reply: Reply) {
            done(self.vault.call(
                ANSWER,
                &AnswerArgs {
                    ask: ask.id,
                    reply,
                    proof: ProofKind::ConfirmByHand,
                    effect: ask.act.effect,
                },
            ));
            let (updated, _) = core_checkin::read_ask(&self.vault.gate.store.snapshot(), ask.id)
                .expect("answered ask");
            assert!(updated.settlement.is_some());
        }
    }
}

#[test]
fn checkin_asker_target_policy_hold_attributes_agent_and_owner_without_machine_id() {
    use checkin_asker_target_fixtures::*;
    let mut fx = Fixture::open(wire_chat_decl(), WIRE_CHAT_SERVE, Ports::default());
    for (actor, to) in fx.actors() {
        let (tag, kind) = if actor == fx.agent.person {
            (
                "agent-policy-hold",
                Hold::NamedSend {
                    provider: "anthropic",
                    account: "acct-agent",
                },
            )
        } else {
            ("owner-policy-hold", Hold::Policy)
        };
        let id = fx.hold(actor, tag, args_frame(&()), kind);
        let (ask, _) = fx.visible(id, actor, to);
        fx.resolve(ask, Reply::ApproveOnce);
    }
}

#[test]
fn checkin_asker_target_effect_unknown_send_attributes_originating_person() {
    use checkin_asker_target_fixtures::*;
    let mut ports = Ports::default();
    use crate::effect::{SendOutcome::Unknown, tests::Script};
    let script = Script::new().on_send(vec![Unknown, Unknown]);
    ports.outside.insert(MAIL_SMTP, script.clone());
    let mut fx = Fixture::open(mail_decl(), MAIL_SEND, ports);

    let journal_and_trigger = |fx: &mut Fixture, tag: &str, actor: Holder, req_bytes: Vec<u8>| {
        let t_j = fx.vault.next_time();
        let call = CallId::of(&[tag.as_bytes()]);
        let mut plan = crate::open::plan_of(
            call,
            MAIL_SEND,
            actor,
            Origin::Host,
            ReceiptEnd::IntentWritten,
            Batch::new(),
        );
        let req = crate::effect::OutsideRequest::new(MAIL_SMTP, req_bytes);
        plan.batch = crate::effect::journal_with(
            &fx.vault.gate.store.snapshot(),
            &plan.header,
            &[req],
            None,
            &crate::effect::JournalFacts::default(),
            t_j,
        )
        .expect("journal");
        crate::commit::commit_call_at(&mut fx.vault.gate, plan, t_j, id(tag))
            .expect("commit intent");
        let t_w = fx.vault.next_time();
        crate::effect::work(&mut fx.vault.gate, t_w);
        let row = fx.vault.only_intent(call);
        assert_eq!(row.state, crate::effect::IntentState::Unknown);
        let ask_ref = row.ask.expect("unknown-send ask opened");
        ask_ref.ask
    };

    for (actor, to) in fx.actors() {
        let (tag, headers, body) = if actor == fx.agent.person {
            (
                "unknown-agent",
                vec![("authorization".into(), "Bearer SECRET_MAIL_TOKEN_42".into())],
                b"PRIVATE_EMAIL_BODY_SECRET_99".as_slice(),
            )
        } else {
            ("unknown-owner", vec![], b"OWNER_SECRET_BODY".as_slice())
        };
        let req = core_pack_api::RequestFrame {
            headers,
            ..MAIL_POST.request(body.to_vec())
        }
        .encode();
        let id = journal_and_trigger(&mut fx, tag, Holder::person(actor), req);
        let (ask, seen) = fx.visible(id, actor, to);
        assert_eq!(seen.verb, Some(MAIL_SEND));
        assert_eq!(seen.place, Some(vault_place()));
        assert!(
            seen.named
                .iter()
                .any(|n| n.key.table == MAIL_SMTP && n.key.key == b"smtp.example")
        );
        let bytes = encode(&seen);
        for needle in [
            b"SECRET_MAIL_TOKEN_".as_slice(),
            b"PRIVATE_EMAIL_BODY_S",
            b"OWNER_SECRET_BODY",
        ] {
            assert!(!proofs_harness::recording::holds(&bytes, needle));
        }
        fx.resolve(ask, Reply::Deny);
    }
    assert_eq!(script.sends(), 2);
}

#[test]
fn checkin_asker_target_wire_chat_serve_populates_named_provider_model_and_route() {
    use checkin_asker_target_fixtures::*;
    use forms_model_call::{CallKind, Message, Part, Role, ToolSpec};
    use forms_model_slot::{LoginHandle, Route, SlotRequest, SlotRequestOnRoute};

    let mut fx = Fixture::open(wire_chat_decl(), WIRE_CHAT_SERVE, Ports::default());
    fx.vault.set_mode(
        core_checkin::classes::OUTBOUND_SEND,
        core_checkin::Whom::Person(fx.agent.person),
        core_checkin::Mode::AlwaysAsk,
    );
    let request = |provider: &str, model: &str, route_name: &str| SlotRequestOnRoute {
        request: SlotRequest {
            kind: CallKind::Generate,
            model: model.into(),
            route: Route {
                provider: provider.into(),
                codec: "anthropic.messages".into(),
                host: Some("api.anthropic.com".into()),
                base_path: "/v1".into(),
                login: Some(LoginHandle {
                    login: id("SECRET_LOGIN_HANDLE"),
                    account: id("SECRET_ACCOUNT_HANDLE"),
                }),
            },
            messages: [Role::System, Role::User]
                .map(|role| Message {
                    role,
                    parts: vec![Part::Text {
                        text: "TOP_SECRET_PROMPT_DO_NOT_LEAK".into(),
                        signature: Some("SECRET_SIG".into()),
                    }],
                })
                .into(),
            tools: vec![ToolSpec {
                name: "secret_tool".into(),
                description: "SECRET_TOOL_DESC".into(),
                input_schema: "{\"secret\":true}".into(),
            }],
            params: [("temperature".into(), "SECRET_PARAM_0.7".into())].into(),
            provider_options: [("secret_opt".into(), "SECRET_PROVIDER_OPT".into())].into(),
            schema: Some("SECRET_SCHEMA".into()),
            deadline: Some(Moment(99_999)),
            limits: Default::default(),
            voice: Some("SECRET_VOICE".into()),
            raw_controls: vec!["SECRET_RAW_CONTROL".into()],
        },
        route_name: route_name.into(),
    };

    let assert_no_secrets = |seen: &crate::core_body::part_b::checkin::OpenAskSeen,
                             login: &LoginHandle| {
        let bytes = encode(seen);
        for needle in [
            b"TOP_SECRET_PROMPT_DO_NOT_LEAK".as_slice(),
            b"SECRET_SIG".as_slice(),
            b"SECRET_TOOL_DESC".as_slice(),
            b"SECRET_PARAM_0.7".as_slice(),
            b"SECRET_PROVIDER_OPT".as_slice(),
            b"SECRET_SCHEMA".as_slice(),
            b"SECRET_VOICE".as_slice(),
            b"SECRET_RAW_CONTROL".as_slice(),
            b"input_schema",
            b"provider_options_value",
            b"params_value",
            b"raw_controls",
            &login.login.to_stored(),
            &login.account.to_stored(),
        ] {
            assert!(
                !proofs_harness::recording::holds(&bytes, needle),
                "leaked secret bytes in OpenAskSeen"
            );
        }
    };

    // Include the publisher's stored wire sample, which exercises every message part.
    let sample = include_str!("../../../../packs/forms-model-slot/kept_bytes.tsv")
        .lines()
        .find_map(|row| row.strip_prefix("SlotRequestOnRoute\t")?.split('\t').next())
        .expect("published route");
    let bytes = core_base::hex::decode_vec(sample).expect("postcard hex");
    let published: SlotRequestOnRoute = postcard::from_bytes(&bytes).expect("published request");
    assert_eq!(encode(&published), bytes);
    let openrouter = "openrouter";
    let route = "model.route.openrouter-chat";
    for (tag, input, kind) in [
        ("published", published, Hold::Checkin),
        (
            "ordinary-wire-chat-hold",
            request(
                "anthropic",
                "claude-sonnet-4-6",
                "model.route.anthropic-primary",
            ),
            Hold::Checkin,
        ),
        (
            "policy-wire-chat-hold",
            request(openrouter, "openai/gpt-5", route),
            Hold::NamedSend {
                provider: openrouter,
                account: route,
            },
        ),
    ] {
        let id = fx.hold(fx.agent.person, tag, args_frame(&input), kind);
        let (_, seen) = fx.visible(id, fx.agent.person, core_checkin::AskTo::Ladder);
        assert_eq!(seen.verb, Some(WIRE_CHAT_SERVE));
        for (table, value) in [
            (
                Name::new("checkin.target.provider"),
                input.request.route.provider,
            ),
            (Name::new("checkin.target.model"), input.request.model),
            (Name::new("checkin.target.route"), input.route_name),
        ] {
            let key = RowKey::new(table, value.as_bytes().to_vec());
            assert!(
                seen.named
                    .iter()
                    .any(|n| n.key == key && n.shown.is_none() && n.through.is_none()),
                "missing {value}"
            );
        }
        assert_no_secrets(&seen, input.request.route.login.as_ref().expect("login"));
    }
}
