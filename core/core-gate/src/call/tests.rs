//! Tests of `call`, named after the invariants of step 3, 1.17. The bench is a vault with no root
//! (start C) over `Store::open_in_memory()`: the first commit written with the lower crates' own
//! first-commit functions (what `open` would write), the first person its Owner, a second person
//! with no Grant, the core's 103 verbs and a compiled pack `notes` with a body, and `other`, a
//! pack of one kind. The folded state is made from the rows (`Folded::from_rows`), as `open` makes
//! it for start C.

use super::*;
use crate::core_body::part_a::memory::PutRecordInput;
use crate::folded::{FoldContext, Folded};
use crate::kinds::TABLE_RECEIPT;
use crate::types::{CallAnswer, CallId, CallReq, Ports};
use crate::verbs::build_verb_table;
use core_base::fingerprint::Purpose;
use core_checkin::{AskId, ProofKind, Reply};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, Reach};
use core_pack::{PackState, Verdict};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use core_people::person::{PersonRow, first_person, part_from_rows, person_draft};
use core_people::{PersonId, PersonKind, Presented, Standing};
use core_rows::memory::Source;
use core_rows::replica::CopyState;
use core_rows::scope::Moment;
use core_rows::scope::level;
use core_rows::store::{Change, Draft, KindDecl, Shape, Stamp};
use core_store::{Store, WriteHandle};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

mod line_of_calls;
mod plain_reads_leave_nothing;
mod read_group;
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
const OTHER: Name = Name::new("other");
const OTHER_THING: Name = Name::new("other.thing");

pub(super) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
pub(super) fn world() -> Place {
    Place::whole_world(id("world"))
}
pub(super) fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}
pub(super) fn ann() -> PersonId {
    PersonId::of(&[b"ann"])
}
pub(super) fn bob() -> PersonId {
    PersonId::of(&[b"bob"])
}
pub(super) fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("a test value encodes")
}

// ---------------------------------------------------------------------------------------------
// The test packs
// ---------------------------------------------------------------------------------------------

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
    // The jobs `tick` fires as the verbs of the same names (gate-j1-1).
    d.jobs = vec![
        core_decls::schedule::JobDecl::new(NOTES_WRITE, core_decls::schedule::When::PerArming),
        core_decls::schedule::JobDecl::new(NOTES_LIST, core_decls::schedule::When::PerArming),
        core_decls::schedule::JobDecl::new(NOTES_QUIET, core_decls::schedule::When::PerArming),
    ];
    d.hooks = vec![core_pack_api::HookDecl {
        name: Name::new("notes.guard"),
        at: core_pack_api::HookAt::Before(core_pack_api::VerbSelector {
            verbs: vec![core_pack_api::VerbPattern::Exact(NOTES_WRITE)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![
            core_pack_api::OutcomeKind::Continue,
            core_pack_api::OutcomeKind::Skip,
            core_pack_api::OutcomeKind::Rewrite,
        ],
    }];
    d
}

fn other() -> Declaration {
    let mut d = Declaration::new(OTHER, Version::new(1, 0, 0));
    d.kinds = vec![KindDecl::new(OTHER_THING, OTHER_THING, Shape::Table).both_stand()];
    d
}

/// The compiled body of `notes`.
struct NotesBody;

fn text_of(input: &[u8]) -> Result<String, Refusal> {
    let frame: ActInput = postcard::from_bytes(input)
        .map_err(|_| Refusal::new(Name::new("notes.bad_input"), "no frame"))?;
    postcard::from_bytes(&frame.args)
        .map_err(|_| Refusal::new(Name::new("notes.bad_input"), "no text"))
}

impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        notes().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let note = |text: &str| {
            let key = RowKey::new(NOTE, text.as_bytes().to_vec());
            Batch::new()
                .expect(key.clone(), Expected::Absent)
                .put(Draft::of(key, NOTE, cx.place, &text.to_string()))
        };
        match name.as_str() {
            "notes.write" => Ok(Answer {
                output: b"written".to_vec(),
                batch: note(&text_of(input)?),
                waits_on: None,
                ..Answer::default()
            }),
            "notes.quiet" => Ok(Answer {
                output: b"off the record".to_vec(),
                batch: Batch::new(),
                waits_on: None,
                ..Answer::default()
            }),
            "notes.list" => Ok(Answer {
                output: encode(&(view.scan(&NOTE, b"").len() as u32)),
                batch: Batch::new(),
                waits_on: None,
                ..Answer::default()
            }),
            "notes.trespass" => {
                let key = RowKey::new(OTHER_THING, b"t".to_vec());
                Ok(Answer {
                    output: Vec::new(),
                    batch: Batch::new().put(Draft::of(
                        key,
                        OTHER_THING,
                        cx.place,
                        &"mine now".to_string(),
                    )),
                    waits_on: None,
                    ..Answer::default()
                })
            }
            "notes.relay" => {
                // Another verb, through the Gate: the core's own put of a record.
                match core.call_verb(
                    &core_memory_put(),
                    &put_record_frame("relayed words", b"relay"),
                ) {
                    core_pack_api::InnerCall::Done(inner) => Ok(Answer {
                        output: inner,
                        batch: note("relayed"),
                        waits_on: None,
                        ..Answer::default()
                    }),
                    core_pack_api::InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                    core_pack_api::InnerCall::DoneNotAtHand(_) => Ok(Answer {
                        batch: note("relayed"),
                        ..Answer::default()
                    }),
                    core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
                }
            }
            _ => Err(Refusal::new(
                Name::new("notes.no_such_verb"),
                "not a verb of notes",
            )),
        }
    }
    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(match text_of(&point.args)?.as_str() {
            "skip me" => vec![HookOutcome::Skip {
                reason: "the guard keeps this one out".into(),
            }],
            "rewrite me" => vec![HookOutcome::Rewrite(text_frame("rewritten"))],
            _ => vec![HookOutcome::Continue],
        })
    }
}

fn core_memory_put() -> Name {
    Name::new("memory.put_record")
}

fn put_record_frame(text: &str, origin: &[u8]) -> Vec<u8> {
    let args = PutRecordInput {
        kind: MEMO,
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.to_vec(),
        occurred: None,
    };
    ActInput {
        place: Some(world()),
        args: encode(&args),
        ..ActInput::default()
    }
    .encode()
}

// ---------------------------------------------------------------------------------------------
// The bench
// ---------------------------------------------------------------------------------------------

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

/// The core's declaration as the merge will make it: G2's `core_declaration` with what the two
/// builders of the core's verbs and the Gate's modules give for it (their notes, "For the lead").
fn merged_core(decls: &[VerbDecl]) -> Declaration {
    let mut core = crate::tables::core_declaration(decls);
    let effects = [
        crate::core_body::part_a::effects(),
        crate::core_body::part_b::effect_decls(),
    ]
    .concat();
    for e in effects {
        if !core.effects.iter().any(|x| x.name == e.name) {
            core.effects.push(e);
        }
    }
    for k in crate::core_body::part_a::kinds() {
        if !core.kinds.iter().any(|x| x.name == k.name) {
            core.kinds.push(k);
        }
    }
    let words = [
        crate::core_body::part_a::words(),
        crate::core_body::part_b::words(),
        judge::words::words(),
        commit::words::words(),
        crate::fold::words(),
        words::words(),
    ]
    .concat();
    for w in words {
        if !core.words.error_words.contains(&w) && !core.words.receipt_words.contains(&w) {
            core.words.error_words.push(w);
        }
    }
    for p in crate::core_body::part_a::purposes() {
        if !core.words.purposes.contains(&p) {
            core.words.purposes.push(p);
        }
    }
    core
}

/// The vault of start C, as `open` would leave it after the first commit (no root).
fn bench() -> Gate {
    bench_on(Store::open_in_memory(), None)
}

/// [`bench`] on the store given, with the pack `more` and its body besides.
pub(super) fn bench_on(
    (store, mut w): (Store, WriteHandle),
    more: Option<(Declaration, Arc<dyn CompiledBody + Send + Sync>)>,
) -> Gate {
    let core_verbs = crate::core_body::all();
    let decls: Vec<VerbDecl> = core_verbs.iter().map(|v| v.decl.clone()).collect();
    let core = merged_core(&decls);
    let mut compiled = vec![notes(), other()];
    let mut bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> = vec![Arc::new(NotesBody)];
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

pub(super) fn args_frame<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput {
        args: encode(args),
        ..ActInput::default()
    }
    .encode()
}

pub(super) fn text_frame(text: &str) -> Vec<u8> {
    args_frame(&text.to_string())
}

pub(super) fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the act was not applied: {other:?}"),
    }
}

pub(super) fn refused(answer: CallAnswer) -> (Refusal, Option<Receipt>) {
    match answer {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("the act was not refused: {other:?}"),
    }
}

pub(super) fn held_of(answer: CallAnswer) -> (HeldId, Receipt) {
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
    let g = Give {
        holder,
        role: None,
        powers: powers.iter().cloned().collect(),
        // A pack's job about nothing is judged at the vault's own level (card T5), so a pack's own
        // Grant reaches the vault; a person's reaches the world.
        reach: if holder.kind == core_decls::grant::HolderKind::Pack {
            Reach::Vault
        } else {
            Reach::At(world())
        },
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    done(gate.call(
        req(call, Name::new("grant.give"), args_frame(&g), None),
        at(20),
    ));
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
        .filter_map(|(_, row)| row.read_in_form().ok())
        .collect()
}

/// The arguments of `checkin.answer`, in the layout of part B's own (private) form.
#[derive(Serialize, Deserialize)]
struct AnswerArgs {
    ask: AskId,
    reply: Reply,
    proof: ProofKind,
    effect: Id,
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

/// A due job of `notes`, fired by `tick`: the job's name is the verb `notes` declares under it.
fn job(verb: Name) -> Origin {
    Origin::Job {
        pack: NOTES,
        job: verb,
        work: id("work"),
    }
}

// ---------------------------------------------------------------------------------------------
// GA-1
// ---------------------------------------------------------------------------------------------

/// Old fix GA1: each effect on the store lands with its receipt in one commit.
#[test]
fn ga_1_an_applied_act_and_its_receipt_land_at_one_commit_number() {
    let mut gate = bench();
    let before = gate.seq();
    let (_, receipt) = done(gate.call(
        req(
            "put",
            core_memory_put(),
            put_record_frame("the first words", b"o1"),
            None,
        ),
        at(30),
    ));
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

/// Old fix GA1: a refusal has its own receipt and applies none of the changes asked for.
#[test]
fn ga_1_a_refused_act_has_a_receipt_and_no_row_of_its_own() {
    let mut gate = bench();
    let before = gate.seq();
    // A person without the power: the Owner acts for bob, who holds no Grant (the stricter of two).
    let (refusal, receipt) = refused(gate.call(
        req(
            "for bob",
            core_memory_put(),
            put_record_frame("words", b"o2"),
            Some(Holder::person(bob())),
        ),
        at(30),
    ));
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

// ---------------------------------------------------------------------------------------------
// GA-2
// ---------------------------------------------------------------------------------------------

/// Old fix GA2: the caller's live power is checked again inside the committing write.
#[test]
fn ga_2_a_grant_taken_back_between_the_judgement_and_the_write_refuses_and_writes_nothing() {
    let mut gate = bench();
    let grant = give(
        &mut gate,
        "give bob",
        Holder::person(bob()),
        &[core_decls::grant::powers::WORK],
    );
    let t = at(50);
    let flight = admit(
        &gate,
        req(
            "for bob",
            core_memory_put(),
            put_record_frame("words", b"o3"),
            Some(Holder::person(bob())),
        ),
        Origin::Host,
        FirstProof::default(),
        t,
    )
    .unwrap_or_else(|a| panic!("admitted: {a:?}"));
    let read = gate.read_state(t);
    let judged =
        judge_flight(&gate, &read, &flight, true).expect("bob holds the power at the call");
    // Between the judgement and the write, the Owner takes the Grant back.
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

// ---------------------------------------------------------------------------------------------
// GA-3
// ---------------------------------------------------------------------------------------------

/// Old fix GA3: an exact repeat gets the recorded answer and writes nothing; the same act id with another request is refused.
#[test]
fn ga_3_the_same_request_gives_the_first_answer_another_is_refused_a_refusal_runs_again() {
    let mut gate = bench();
    // 1. The same id and the same request after "applied": the first answer, nothing written.
    let call = req(
        "once",
        core_memory_put(),
        put_record_frame("words", b"o4"),
        None,
    );
    let (first, r1) = done(gate.call(call.clone(), at(30)));
    let seq = gate.seq();
    let (again, r2) = done(gate.call(call.clone(), at(31)));
    assert_eq!(
        (again, r2.id),
        (first, r1.id),
        "the first answer and its receipt"
    );
    assert_eq!(gate.seq(), seq, "writes nothing");
    // 2. The same id with another request: refused, nothing written.
    let mut other = call.clone();
    other.input = put_record_frame("other words", b"o5");
    let (refusal, receipt) = refused(gate.call(other, at(32)));
    assert_eq!(
        (refusal.word, receipt),
        (crate::words::CALL_ID_REUSED, None)
    );
    assert_eq!(gate.seq(), seq);
    // 3. A refusal is not kept: the same request runs again once the power is there.
    let for_bob = req(
        "for bob",
        core_memory_put(),
        put_record_frame("bob's words", b"o6"),
        Some(Holder::person(bob())),
    );
    assert_eq!(
        refused(gate.call(for_bob.clone(), at(33))).0.word,
        core_grant::words::MISSING_POWER
    );
    give(
        &mut gate,
        "give bob",
        Holder::person(bob()),
        &[core_decls::grant::powers::WORK],
    );
    done(gate.call(for_bob, at(34)));
    assert!(gate.store.snapshot().get(&record_key(b"o6")).is_some());
}

// ---------------------------------------------------------------------------------------------
// GA-4, GA-8, GA-9: the held act
// ---------------------------------------------------------------------------------------------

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

/// Old fix GA4: a held act is admitted at most once, and only for the effect that was approved.
#[test]
fn ga_4_a_held_act_is_admitted_once_and_the_second_resume_is_refused() {
    let mut gate = pack_gate();
    let (held, receipt) = held_of(run(
        &mut gate,
        req("job write", NOTES_WRITE, text_frame("by the job"), None),
        job(NOTES_WRITE),
        at(30),
    ));
    assert_eq!(receipt.end, ReceiptEnd::Held);
    let snap = gate.store.snapshot();
    let (row, _) = read_held(&snap, &held).expect("the held act is a row");
    assert!(
        core_checkin::read_ask(&snap, row.ask).is_ok(),
        "its ask is a row of the same commit"
    );
    assert!(
        snap.get(&RowKey::new(NOTE, b"by the job".to_vec()))
            .is_none(),
        "nothing of the act yet"
    );
    // Before an answer the act is not admitted.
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
        snap.get(&RowKey::new(NOTE, b"by the job".to_vec()))
            .is_some(),
        "the effect landed with the spend"
    );
    assert!(
        read_held(&snap, &held).is_none(),
        "the held row went in the same commit"
    );
    let (ask, _) = core_checkin::read_ask(&snap, row.ask).expect("the ask");
    assert_eq!(ask.state, core_checkin::AskState::Spent);
    // The second resume.
    let (refusal, receipt) = refused(resume_held(&mut gate, held, at(51)));
    assert_eq!((refusal.word, receipt), (crate::words::HELD_ACT_GONE, None));
    // GA-3 for the host: the key of the call now gives the applied answer.
    let (again, _) = done(run(
        &mut gate,
        req("job write", NOTES_WRITE, text_frame("by the job"), None),
        job(NOTES_WRITE),
        at(52),
    ));
    assert_eq!(again, b"written".to_vec());
}

/// Guards an answer declared not kept being stored for a repeat of its call.
#[test]
fn an_unkept_answer_is_not_kept_for_a_repeat_of_its_call() {
    let mut gate = bench();
    give(
        &mut gate,
        "give notes",
        judge::pack_holder(&NOTES),
        &[NOTES_QUIET],
    );
    let (output, _) = done(run(
        &mut gate,
        req("quiet write", NOTES_QUIET, text_frame("words"), None),
        job(NOTES_QUIET),
        at(30),
    ));
    assert_eq!(
        output,
        b"off the record".to_vec(),
        "the answer is handed back once"
    );
    let kept = commit::find_call(&gate.store.snapshot(), &CallId::of(&[b"quiet write"]))
        .expect("the key of the call");
    assert_eq!(kept.answer, None, "and stored nowhere");
    let (again, _) = done(run(
        &mut gate,
        req("quiet write", NOTES_QUIET, text_frame("words"), None),
        job(NOTES_QUIET),
        at(31),
    ));
    assert!(
        again.is_empty(),
        "a repeat is given no kept answer: {again:?}"
    );
}

/// Guards a held act being admitted for a different frozen input than was asked about.
#[test]
fn a_held_act_is_not_admitted_for_another_frozen_input_than_the_one_asked_about() {
    let mut gate = pack_gate();
    let (held, _) = held_of(run(
        &mut gate,
        req("job write", NOTES_WRITE, text_frame("by the job"), None),
        job(NOTES_WRITE),
        at(30),
    ));
    approve(&mut gate, "approve", &held);
    // The held row's frozen input rewritten to another text, its asked-about effect unchanged.
    let snap = gate.store.snapshot();
    let (mut row, version) = read_held(&snap, &held).expect("the held act is a row");
    row.input = text_frame("another job");
    let key = held_key(&held);
    let plan = CommitPlan {
        header: ActHeader {
            call: CallId(id("tamper")),
            verb: NOTES_WRITE,
            actor: Holder::person(ann()),
            for_whom: Holder::person(ann()),
            place: world(),
            under: Vec::new(),
            origin: Origin::Host,
            proved: None,
        },
        end: ReceiptEnd::Applied,
        word: None,
        batch: Batch::new()
            .expect(key.clone(), Expected::Version(version))
            .put(Draft::of(key, crate::kinds::KIND_HELD, world(), &row)),
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_at(&mut gate, plan, at(41)).expect("the test rewrites the held row");
    let (refusal, _) = refused(resume_held(&mut gate, held, at(50)));
    assert_eq!(refusal.word, core_checkin::words::OTHER_EFFECT, "{refusal}");
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&RowKey::new(NOTE, b"another job".to_vec()))
            .is_none(),
        "the other effect never landed"
    );
    assert!(
        snap.get(&RowKey::new(NOTE, b"by the job".to_vec()))
            .is_none(),
        "nothing of the act landed"
    );
}

/// Guards two admissions of one held act through a held row changed under the resume.
#[test]
fn a_resumed_held_act_whose_row_changed_under_it_lands_nothing() {
    let mut gate = pack_gate();
    let (held, _) = held_of(run(
        &mut gate,
        req("job write", NOTES_WRITE, text_frame("by the job"), None),
        job(NOTES_WRITE),
        at(30),
    ));
    approve(&mut gate, "approve", &held);
    let (row, version) = read_held(&gate.store.snapshot(), &held).expect("the held act is a row");
    let read = gate.read_state(at(42));
    let verb = read
        .verbs
        .get(&row.verb)
        .cloned()
        .expect("the verb is in force");
    let flight = Flight {
        call: row.call,
        row: verb,
        origin: row.origin.thaw(),
        actor: row.actor.thaw(),
        request: row.request,
        input: row.input.clone(),
        place: row.place,
        for_whom: row.for_whom,
        resumed: Some((row.clone(), version)),
        hold: None,
        clear: Vec::new(),
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter::of_row(&row.origin),
        heard: None,
        hooks_floor: None,
    };
    let judged = judge_flight(&gate, &read, &flight, false).expect("the resumed act judges");
    let Ran::Answered(out) = run_body(&mut gate, &flight, &judged, at(42)).expect("the body ran")
    else {
        panic!("the body waits on no inner act");
    };
    // The held row is written again between the body and the commit: a second admission's row.
    let key = held_key(&held);
    let plan = CommitPlan {
        header: ActHeader {
            call: CallId(id("tamper")),
            verb: NOTES_WRITE,
            actor: Holder::person(ann()),
            for_whom: Holder::person(ann()),
            place: world(),
            under: Vec::new(),
            origin: Origin::Host,
            proved: None,
        },
        end: ReceiptEnd::Applied,
        word: None,
        batch: Batch::new()
            .expect(key.clone(), Expected::Version(version))
            .put(Draft::of(key, crate::kinds::KIND_HELD, world(), &row)),
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_at(&mut gate, plan, at(41)).expect("the test rewrites the held row");
    let (refusal, _) = refused(write(&mut gate, &flight, &judged, out, Vec::new(), at(43)));
    assert_eq!(refusal.word, crate::words::STALE, "{refusal}");
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&RowKey::new(NOTE, b"by the job".to_vec()))
            .is_none(),
        "nothing of the act landed"
    );
    assert!(
        read_held(&snap, &held).is_some(),
        "the changed held row stands"
    );
}

/// Need MQ-N9 on every resume path: a row the held call named (`ActInput::binds`), put by another act between the
/// ask and the yes, ends the act at the resume of the fixed seam too, not only on the tick's path: the word of a
/// changed envelope, nothing of the act lands, and its held row leaves (it does not wait for a second yes).
#[test]
fn a_held_act_whose_named_row_was_put_after_the_ask_ends_at_the_seams_resume() {
    let mut gate = pack_gate();
    let named = RowKey::new(NOTE, b"the named note".to_vec());
    let frame = ActInput {
        args: encode(&"by the job".to_string()),
        binds: vec![named.clone()],
        ..ActInput::default()
    }
    .encode();
    let (held, _) = held_of(run(
        &mut gate,
        req("job write naming a note", NOTES_WRITE, frame, None),
        job(NOTES_WRITE),
        at(30),
    ));
    let (other, _) = held_of(run(
        &mut gate,
        req(
            "job write of the named note",
            NOTES_WRITE,
            text_frame("the named note"),
            None,
        ),
        job(NOTES_WRITE),
        at(31),
    ));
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
        snap.get(&RowKey::new(NOTE, b"by the job".to_vec()))
            .is_none(),
        "nothing of the act landed"
    );
    assert!(
        read_held(&snap, &held).is_none(),
        "the held act ended with its word"
    );
}

/// The cover's rows are the caller's: a call that names among the rows its run binds a
/// row the vault holds and the caller's view does not give (here the Gate's own row of another held act) is held as
/// for a row not there, with no word of its own; its ask shows the row as not there for the caller. That row's
/// delete between the ask and the yes tells nothing either: the yes runs the act.
#[test]
fn a_call_naming_a_row_the_callers_view_does_not_give_is_held_and_answered_as_for_a_row_not_there()
{
    let mut gate = pack_gate();
    let (first, _) = held_of(run(
        &mut gate,
        req("job write first", NOTES_WRITE, text_frame("first"), None),
        job(NOTES_WRITE),
        at(30),
    ));
    let hidden = held_key(&first);
    let frame = ActInput {
        args: encode(&"second".to_string()),
        binds: vec![hidden.clone()],
        ..ActInput::default()
    }
    .encode();
    let (second, _) = held_of(run(
        &mut gate,
        req("job write naming a hidden row", NOTES_WRITE, frame, None),
        job(NOTES_WRITE),
        at(31),
    ));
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

/// A view that gives no row: the called verb's view where it is given none of the rows named.
struct GivesNone;

impl View for GivesNone {
    fn get(&self, _key: &RowKey) -> Option<core_rows::store::Row> {
        None
    }
    fn scan(&self, _table: &Name, _prefix: &[u8]) -> Vec<(Vec<u8>, core_rows::store::Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

/// Need MR-11: a row of the CALLED pack's own kind that a body of another pack names is judged through the called
/// verb's view. A row of a kind the pack does not mark nameable is refused at the ask with
/// `gate.named_row_not_nameable`. A marked row that view does not give is frozen as absent whether the vault holds
/// it or not (the reading of c-gate-17, MED 10: the caller learns nothing of a row it may not read), and stands at
/// the yes only while that view still gives no row there.
#[test]
fn a_row_of_the_called_packs_kind_is_refused_unless_marked_and_a_marked_row_not_given_is_held_as_absent_alike()
 {
    let mut gate = pack_gate();
    let (first, _) = held_of(run(
        &mut gate,
        req("job write first", NOTES_WRITE, text_frame("first"), None),
        job(NOTES_WRITE),
        at(30),
    ));
    let hidden = held_key(&first);
    let absent = RowKey::new(hidden.table.clone(), b"no act of this key".to_vec());
    let vault = gate.store.snapshot();
    let pack = Name::new("gate");
    let sight = |nameable: Vec<Name>| held::CalleeSight {
        pack: pack.clone(),
        nameable,
        others_refused: true,
        view: &GivesNone,
    };
    let naming = |row: &RowKey, nameable: Vec<Name>| {
        let frame = ActInput {
            binds: vec![row.clone()],
            ..ActInput::default()
        }
        .encode();
        held::FrozenOrigin::Host.naming(&frame, &vault, false, Some(sight(nameable)))
    };
    let word = |named: Result<held::FrozenOrigin, Refusal>| named.err().map(|refusal| refusal.word);
    assert_eq!(
        word(naming(&hidden, Vec::new())),
        Some(super::words::NAMED_ROW_NOT_NAMEABLE),
        "a kind not marked"
    );
    let frozen = |row: &RowKey| {
        naming(row, vec![hidden.table.clone()])
            .expect("marked: held")
            .callee_rows()
            .map(|(by, rows)| (by.clone(), rows.to_vec()))
    };
    assert_eq!(
        frozen(&hidden),
        Some((pack.clone(), vec![(hidden.clone(), None)])),
        "held by the vault, not given: frozen as an absent one, no tell"
    );
    assert_eq!(
        frozen(&absent),
        Some((pack.clone(), vec![(absent.clone(), None)])),
        "absent: the same"
    );
    let origin = naming(&absent, vec![hidden.table.clone()]).expect("marked and absent: held");
    assert!(
        origin.named_rows_stand(&GivesNone, &GivesNone),
        "still absent at the yes"
    );
    let put_since = held::FrozenOrigin::CalleeRows {
        act: Box::new(held::FrozenOrigin::Host),
        pack,
        rows: vec![(hidden, None)],
    };
    assert!(
        put_since.named_rows_stand(&GivesNone, &GivesNone),
        "a row the called verb's view still does not give stands as absent"
    );
    assert!(
        !put_since.named_rows_stand(&GivesNone, &vault),
        "a row that view now gives ends the act"
    );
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
    let call = |operation: &Name| core_pack_api::PortCall::new(port.clone(), operation.clone());
    assert!(
        nested::never_sent_again(&gate, &NOTES, &call(&press)),
        "the press the sending pack lists"
    );
    assert!(
        !nested::never_sent_again(&gate, &NOTES, &call(&Name::new("notes.driver.look"))),
        "another operation of the port"
    );
    assert!(
        !nested::never_sent_again(&gate, &Name::new("other"), &call(&press)),
        "the same operation sent by a pack that lists nothing"
    );
}

/// Old fix GA9: an answer is bound to its original act and spent only for it.
#[test]
fn ga_9_an_answer_bound_to_one_act_is_spent_by_no_other() {
    let mut gate = pack_gate();
    let (a, _) = held_of(run(
        &mut gate,
        req("job a", NOTES_WRITE, text_frame("a"), None),
        job(NOTES_WRITE),
        at(30),
    ));
    let (b, _) = held_of(run(
        &mut gate,
        req("job b", NOTES_WRITE, text_frame("b"), None),
        job(NOTES_WRITE),
        at(31),
    ));
    approve(&mut gate, "approve a", &a);
    // B's held row made to name A's settled ask: Check-in refuses to spend it for B.
    let snap = gate.store.snapshot();
    let (row_a, _) = read_held(&snap, &a).expect("a");
    let (mut row_b, version_b) = read_held(&snap, &b).expect("b");
    row_b.ask = row_a.ask;
    let key = held_key(&b);
    let plan = CommitPlan {
        header: ActHeader {
            call: CallId(id("tamper")),
            verb: NOTES_WRITE,
            actor: Holder::person(ann()),
            for_whom: Holder::person(ann()),
            place: world(),
            under: Vec::new(),
            origin: Origin::Host,
            proved: None,
        },
        end: ReceiptEnd::Applied,
        word: None,
        batch: Batch::new()
            .expect(key.clone(), Expected::Version(version_b))
            .put(Draft::of(key, crate::kinds::KIND_HELD, world(), &row_b)),
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_at(&mut gate, plan, at(41)).expect("the test rewrites B's held row");
    assert_eq!(
        refused(resume_held(&mut gate, b, at(42))).0.word,
        core_checkin::words::OTHER_ACT
    );
    // A spends its own answer, once.
    done(resume_held(&mut gate, a, at(43)));
    assert_eq!(
        refused(resume_held(&mut gate, b, at(44))).0.word,
        core_checkin::words::OTHER_ACT
    );
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&RowKey::new(NOTE, b"b".to_vec())).is_none(),
        "B never took effect"
    );
}

/// Old fix GA17: a held act is parked with its own wait, and the wait is closed when the act is dropped. Old fix GA1: the drop has its own receipt.
#[test]
fn a_dropped_held_act_leaves_a_receipt_its_row_gone_and_its_ask_closed() {
    let mut gate = pack_gate();
    let (held, _) = held_of(run(
        &mut gate,
        req("job drop", NOTES_WRITE, text_frame("d"), None),
        job(NOTES_WRITE),
        at(30),
    ));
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

// ---------------------------------------------------------------------------------------------
// GA-6
// ---------------------------------------------------------------------------------------------

/// Old fix GA6: a write whose expectations no longer match the state is refused whole; no part of it is applied.
#[test]
fn ga_6_a_stale_batch_lands_nothing_and_its_refusals_receipt_does() {
    let mut gate = bench();
    let t = at(30);
    let flight = admit(
        &gate,
        req(
            "first",
            core_memory_put(),
            put_record_frame("first words", b"same"),
            None,
        ),
        Origin::Host,
        FirstProof::default(),
        t,
    )
    .unwrap_or_else(|a| panic!("admitted: {a:?}"));
    let read = gate.read_state(t);
    let judged = judge_flight(&gate, &read, &flight, true).expect("judged");
    let Ran::Answered(out) =
        run_body(&mut gate, &flight, &judged, t).expect("the body ran on the old state")
    else {
        panic!("the body waits on no inner act")
    };
    // Another act lands the same row first.
    let (_, second) = done(gate.call(
        req(
            "second",
            core_memory_put(),
            put_record_frame("second words", b"same"),
            None,
        ),
        at(31),
    ));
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

// ---------------------------------------------------------------------------------------------
// The body: a pack's own tables, a nested call, the core's search
// ---------------------------------------------------------------------------------------------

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
    assert!(
        gate.store
            .snapshot()
            .get(&RowKey::new(NOTE, b"mine".to_vec()))
            .is_some()
    );
}

/// Old fix GA15: each stage's receipt records its own act and outcome; the inner call's receipt is its own and names the outer.
#[test]
fn a_nested_call_leaves_two_receipts_the_inner_naming_the_outer() {
    let mut gate = bench();
    // Without a Grant of its own the pack on the way cannot carry the inner act (A16).
    let (refusal, _) = refused(gate.call(
        req("relay early", NOTES_RELAY, text_frame("r"), None),
        at(25),
    ));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
    give(
        &mut gate,
        "give notes",
        judge::pack_holder(&NOTES),
        &[core_decls::grant::powers::WORK],
    );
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
    assert_eq!(inner[0].verb, core_memory_put());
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
    assert!(
        snap.get(&record_key(b"relay")).is_some()
            && snap.get(&RowKey::new(NOTE, b"relayed".to_vec())).is_some()
    );
}

// ---------------------------------------------------------------------------------------------
// The verbs that need the Gate's hands
// ---------------------------------------------------------------------------------------------

#[test]
fn the_verbs_that_need_the_gates_hands_are_routed() {
    let gate = bench();
    // Part B's fifteen, People's way back in, part A's two listings (join A), the invitee's
    // own accept (A2), the pack tap's admission (signed with the installer's key), the admission inside a person's
    // own act (signed with that person's key, need ADEF-NEW-6), and the open asks with the rows each held call names.
    assert_eq!(hands::ROUTES.len(), 23);
    let names: BTreeSet<&Name> = hands::ROUTES.iter().map(|r| &r.verb).collect();
    assert_eq!(names.len(), 23, "each once");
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
    // With no root, too, the invite is the Gate's step: an invitation by a link needs the secret
    // only the Gate draws (a first-pass invitation runs its body as it is there).
    assert!(hands::route_of(&Name::new("people.invite"), false).is_some());
    assert!(hands::route_of(&Name::new("people.accept"), false).is_none());
    assert!(hands::route_of(&Name::new("people.accept_invite"), false).is_some());
}

#[test]
fn a_verb_that_needs_the_keystore_runs_with_the_gates_keystore_and_no_row_holds_the_value() {
    use crate::core_body::part_b::secret::{PutArgs, PutDone};
    let mut gate = bench();
    let binding = core_secret::broker::Binding {
        account: id("account"),
        destination: core_secret::broker::Destination {
            host: "api.example.com".into(),
            subdomains: false,
        },
        purpose: Name::new("secret.use"),
    };
    let value = b"sk-trialfake-start-c-0001".to_vec();
    let a = PutArgs {
        bindings: vec![binding],
        placement: core_secret::broker::Placement::BearerHeader,
        paid: false,
        value: value.clone(),
    };
    let (output, receipt) = done(gate.call(
        req(
            "put a secret",
            Name::new("secret.put"),
            args_frame(&a),
            None,
        ),
        at(30),
    ));
    let put: PutDone = postcard::from_bytes(&output).expect("the put's answer");
    assert!(put.handle.starts_with("[secret:"));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert!(gate.keystore.is_saved());
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&RowKey::by_id(
            core_secret::custody::TABLE_CUSTODY,
            put.secret.0
        ))
        .is_some(),
        "the custody record landed"
    );
    // The kept answer is the handle; the value is in no row (the input is not kept, only its digest).
    for (_, row) in snap.raw_rows() {
        assert!(
            !row.body.windows(value.len()).any(|w| w == value.as_slice()),
            "a row of {} holds the value",
            row.kind
        );
    }
}

#[test]
fn the_words_of_this_module_are_declared_under_the_gate() {
    let w = words::words();
    assert_eq!(w.iter().collect::<BTreeSet<_>>().len(), w.len());
    assert!(w.iter().all(|x| x.is_under(&Name::new("gate"))));
    let _ = PlaceFrom::Call;
}

// ---------------------------------------------------------------------------------------------
// A rooted vault (start A): the drafts of a core verb, signed with the acting key
// ---------------------------------------------------------------------------------------------

/// The vault of start A: the first commit's rows, then the rooting commit folded through the
/// fold step (the first act by the owner's key; on its chain the admission of the first person,
/// the first Grants, the owner key's enrolment, the recovery root, this machine's profile), as
/// NOTES-G4 says `open` must build it. The owner's key is the key this machine signs with.
fn rooted_bench() -> (Gate, core_secret::KeyHandle) {
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    let core_verbs = crate::core_body::all();
    let decls: Vec<VerbDecl> = core_verbs.iter().map(|v| v.decl.clone()).collect();
    let core = merged_core(&decls);
    let tables = crate::tables::put_together(&core, &[]).expect("the core alone");
    let (store, mut w) = Store::open_in_memory();
    w.set_kinds(&tables.kinds).expect("kinds");
    let copy = CopyState {
        storage: id("copy"),
        joined: true,
    };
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

    let mut ks = core_secret::Keystore::in_memory();
    let owner = ks.generate();
    let recovery = ks.generate();
    let machine_key = ks.generate();
    let owner_pub = ks.public(&owner).expect("the owner's key");
    let recovery_pub = ks.public(&recovery).expect("the recovery root");
    let body = core_vault::start::first_act_body(
        owner_pub,
        [3; 32],
        core_vault::RootedBy::OwnerKey,
        Moment(1),
    );
    let first_act = SignedAct::sign(body, &ks, &owner).expect("the first act");
    let vault = core_vault::vault_id_of(&first_act);
    let rows = part_from_rows(&store.snapshot());
    let admit = core_people::person::rooting_admissions(&rows).remove(0);
    let enrol = core_people::keys::enrol_key(&rows, ann(), owner_pub, KeyClass::Device, None)
        .expect("enrol");
    let possession = ks
        .sign(
            &recovery,
            PURPOSE_KEY_POSSESSION,
            &possession_message(Some(vault), ann(), recovery_pub, KeyClass::RecoveryRoot),
        )
        .expect("the root signs its possession");
    let root = core_people::keys::set_recovery_root_unheld_anchor_for_tests(
        &rows,
        ann(),
        recovery_pub,
        Some(possession),
    )
    .expect("recovery root");
    let profile = core_machine::pairing::first_machine_draft(
        &ks,
        &machine_key,
        vault,
        ann(),
        core_machine::MachineClass::Yours,
    )
    .expect("the machine's profile");
    let grants = core_grant::fold::payload(&core_grant::fold::FirstGrants {
        first_person: ann(),
        defaults: Vec::new(),
        build_table: [9; 32],
    });
    // After the rooting, the Owner admits a second person.
    let bob_in = core_people::acts::Admitted {
        person: bob(),
        kind: PersonKind::Human,
        invitation: None,
        rooting: false,
        first: false,
    };
    let drafts = vec![
        (admit.kind, admit.payload),
        (core_grant::fold::act_kinds::FIRST_GRANTS, grants),
        (enrol.kind, enrol.payload),
        (root.kind, root.payload),
        (profile.kind, profile.payload),
        (core_people::acts::KIND_PERSON_ADMITTED, encode(&bob_in)),
    ];
    let mut acts = vec![first_act];
    for (n, (kind, payload)) in drafts.into_iter().enumerate() {
        let parent = acts.last().expect("the first act").id();
        let body = core_vault::ActBody {
            vault: Some(vault),
            kind,
            payload,
            signer: owner_pub,
            seq: n as u64 + 2,
            parents: vec![parent],
            at: Moment(2),
            actor: None,
        };
        acts.push(SignedAct::sign(body, &ks, &owner).expect("signed"));
    }
    let empty = crate::types::ReadState {
        snapshot: store.snapshot(),
        folded: std::sync::Arc::new(Folded::empty()),
        tables: Arc::new(tables.clone()),
        verbs: Arc::new(crate::verbs::VerbTable::default()),
        copy,
        machine: id("machine"),
        times: at(5),
    };
    let base = Folded::from_rows(&empty.snapshot, &FoldContext::of(&empty))
        .expect("rows before the rooting");
    let read = crate::types::ReadState {
        folded: std::sync::Arc::new(base),
        ..empty
    };
    let steps = crate::fold::fold_run(&read, &acts).expect("the rooting folds");
    assert!(
        steps
            .iter()
            .all(|s| s.outcome == crate::fold::FoldOutcome::Counted),
        "the rooting counts whole"
    );
    apply(
        &mut w,
        steps.into_iter().fold(Batch::new(), |b, s| b.and(s.batch)),
    );

    let verbs =
        build_verb_table(&tables, &core_verbs, &[], &store.snapshot()).expect("the table of verbs");
    let snapshot = store.snapshot();
    let cx = FoldContext {
        tables: &tables,
        times: at(10),
        machine: id("machine"),
        copy: &copy,
    };
    let folded = Folded::at_open(&snapshot, &cx).expect("a rooted vault folds from its log");
    assert!(folded.rooted);
    let mut gate = Gate::from_parts(
        store,
        w,
        ks,
        folded,
        Arc::new(tables),
        Arc::new(verbs),
        id("machine"),
        copy,
        Ports::default(),
    );
    gate.signing_key = Some(owner);
    (gate, owner)
}

fn by_key(
    gate: &Gate,
    key: &core_secret::KeyHandle,
    call: &str,
    verb: Name,
    input: Vec<u8>,
    t: Times,
) -> CallReq {
    let call = CallId::of(&[call.as_bytes()]);
    let message = gate.challenge_for(call, t).message();
    let presented = Presented::Key {
        key: gate.keystore.public(key).expect("a key of the bench"),
        signature: gate
            .keystore
            .sign(key, core_people::proof::PURPOSE_CALLER_PROOF, &message)
            .expect("it signs"),
    };
    CallReq {
        call,
        verb,
        input,
        presented,
        for_whom: None,
        place: world(),
    }
}

#[test]
fn a_core_verbs_draft_is_signed_with_the_acting_key_and_folded_in_the_acts_one_commit() {
    let (mut gate, owner) = rooted_bench();
    let t = at(200);
    let g = Give {
        holder: Holder::person(bob()),
        role: None,
        powers: [core_decls::grant::powers::WORK].into_iter().collect(),
        reach: Reach::At(world()),
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    assert!(
        gate.folded.people.is_in(&bob()),
        "bob was admitted by a signed act"
    );
    let before = gate.folded.grant.standing_of(&Holder::person(bob())).len();
    let call = by_key(
        &gate,
        &owner,
        "give, rooted",
        Name::new("grant.give"),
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
        gate.folded.grant.standing_of(&Holder::person(bob())).len(),
        before + 1,
        "the fold moved with the commit"
    );
    // With no key for the actor here, the draft cannot be signed.
    gate.signing_key = None;
    let call = by_key(
        &gate,
        &owner,
        "give again",
        Name::new("grant.give"),
        args_frame(&g),
        at(201),
    );
    assert_eq!(
        refused(gate.call(call, at(201))).0.word,
        crate::words::NO_KEY_HERE
    );
}

/// Finding F16 of the batch read of M1: a call whose challenge was handed out before its dispatch is proved against
/// that challenge, and its receipt is of the dispatch.
#[test]
fn a_call_asked_before_its_dispatch_is_proved_at_its_challenge_and_dated_at_its_dispatch() {
    let (mut gate, owner) = rooted_bench();
    let (asked, now) = (at(200), at(209));
    let g = Give {
        holder: Holder::person(bob()),
        role: None,
        powers: [core_decls::grant::powers::WORK].into_iter().collect(),
        reach: Reach::At(world()),
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let call = by_key(
        &gate,
        &owner,
        "asked before its dispatch",
        Name::new("grant.give"),
        args_frame(&g),
        asked,
    );
    assert_eq!(
        refused(gate.call(call.clone(), now)).0.word,
        core_people::words::BAD_PROOF,
        "the proof is of the challenge made at 200, not of one made at 209"
    );
    let (_, receipt) = done(gate.call_asked_at(call, asked, now));
    assert_eq!(receipt.at, now.recording);
    assert_eq!(gate.asked_at, None);
}

/// Old fix GA16: a rewritten input is taken only if it passes the judgement the original passed, under the caller's own power. Old fix GA12: a hook runs once, at its declared point.
#[test]
fn a_hook_before_the_verb_may_skip_it_or_rewrite_its_arguments_which_are_then_judged_again() {
    let mut gate = bench();
    let (refusal, receipt) = refused(gate.call(
        req("skip", NOTES_WRITE, text_frame("skip me"), None),
        at(30),
    ));
    assert_eq!(refusal.word, words::SKIPPED_BY_HOOK);
    assert!(receipt.is_some());
    assert!(
        gate.store
            .snapshot()
            .get(&RowKey::new(NOTE, b"skip me".to_vec()))
            .is_none()
    );
    done(gate.call(
        req("rewrite", NOTES_WRITE, text_frame("rewrite me"), None),
        at(31),
    ));
    let snap = gate.store.snapshot();
    assert!(
        snap.get(&RowKey::new(NOTE, b"rewritten".to_vec()))
            .is_some(),
        "the body ran with the rewritten arguments"
    );
    assert!(
        snap.get(&RowKey::new(NOTE, b"rewrite me".to_vec()))
            .is_none()
    );
}

// ---------------------------------------------------------------------------------------------
// Row fix-checkin-asker-and-wire-chat-target regression tests (K=20)
// ---------------------------------------------------------------------------------------------

mod checkin_asker_target_fixtures {
    use super::*;
    use crate::call::invitee::accept_on_own_proof;
    use crate::core_body::part_b::checkin::{
        ANSWER, AnswerArgs as CheckinAnswerArgs, OPEN_ASKS, OpenAskSeen,
    };
    use crate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tick::TickBudget;
    use core_pack_api::{PortDecl, PortOperation};

    pub const WIRE_CHAT: Name = Name::new("wire_chat");
    pub const WIRE_CHAT_SERVE: Name = Name::new("wire_chat.serve");
    pub const MAIL_PACK: Name = Name::new("mail");
    pub const MAIL_SEND: Name = Name::new("mail.send");
    pub const MAIL_SMTP: Name = Name::new("mail.smtp");

    pub struct WireChatBody {
        pub pin: Pin,
    }

    impl CompiledBody for WireChatBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }

        fn call(
            &self,
            _verb: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }

        fn reads_input(&self, _verb: &Name, _input: &[u8]) -> bool {
            true
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    pub fn wire_chat_decl() -> Declaration {
        let mut d = Declaration::new(WIRE_CHAT, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        let eff = Name::new("wire_chat.sent");
        d.effects = vec![EffectDecl {
            name: eff.clone(),
            guarded: false,
        }];
        d.verbs = vec![VerbDecl::write(
            WIRE_CHAT_SERVE,
            Name::new("wire_chat.request"),
            Name::new("wire_chat.answer"),
            core_checkin::classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[eff],
        )];
        d
    }

    pub fn mail_decl() -> Declaration {
        let mut d = Declaration::new(MAIL_PACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        let eff = Name::new("mail.sent");
        d.effects = vec![EffectDecl {
            name: eff.clone(),
            guarded: false,
        }];
        d.verbs = vec![VerbDecl::write(
            MAIL_SEND,
            Name::new("mail.message"),
            Name::new("mail.done"),
            core_checkin::classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[eff],
        )];
        let mut smtp = PortDecl::new(MAIL_SMTP, Name::new("mail.message"), Name::new("mail.done"));
        smtp.operations = vec![PortOperation {
            name: Name::new("mail.smtp.send"),
            reach: core_pack_api::Reach::EffectOutside,
            request: Name::new("mail.message"),
            answer: Name::new("mail.done"),
            look_up: false,
            safe_to_repeat: false,
            awaited: false,
            host_filled: false,
        }];
        d.ports_offered = vec![smtp];
        d.requests.shapes = vec![core_decls::secret::RequestShape {
            host: "smtp.example".into(),
            method: "POST".into(),
            path: "/send".into(),
            class: core_decls::secret::RequestClass::Send,
        }];
        d
    }

    pub struct UnknownSendPort;

    impl crate::effect::OutsidePort for UnknownSendPort {
        fn send(&self, _act: Id, _request: &[u8]) -> crate::effect::SendOutcome {
            crate::effect::SendOutcome::Unknown
        }

        fn look_up(&self, _act: Id, _request: &[u8]) -> crate::effect::LookUp {
            crate::effect::LookUp::CannotTell
        }
    }

    pub struct AgentDev {
        pub id: PersonId,
        pub keys: core_secret::Keystore,
        pub handle: core_secret::KeyHandle,
    }

    impl AgentDev {
        pub fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
            let msg = gate.challenge_for(call, t).message();
            Presented::Key {
                key: self.keys.public(&self.handle).expect("agent pub"),
                signature: self
                    .keys
                    .sign(&self.handle, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                    .expect("agent sign"),
            }
        }
    }

    pub struct Fixture {
        pub gate: Gate,
        pub owner: PersonId,
        pub agent: AgentDev,
        pub place: Place,
        clock: u64,
    }

    impl Fixture {
        pub fn open(
            compiled: Vec<Declaration>,
            bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
            ports: Ports,
        ) -> Self {
            let mut clock = 1_000u64;
            let t0 = Times {
                recording: Moment(clock),
                authority: Moment(clock),
            };
            let gate = Gate::open(OpenArgs {
                store: StoreAt::InMemory,
                keystore: core_secret::Keystore::in_memory(),
                compiled: compiled.clone(),
                bodies,
                ports,
                start: Start::OwnersKey,
                first_person: "Owner".into(),
                times: t0,
            })
            .expect("gate opens");
            let owner = gate.first_person().expect("owner");
            let place = vault_place();
            let mut this = Self {
                gate,
                owner,
                agent: AgentDev {
                    id: owner,
                    keys: core_secret::Keystore::in_memory(),
                    handle: core_secret::Keystore::in_memory().generate(),
                },
                place,
                clock,
            };
            for decl in &compiled {
                let install_frame = ActInput {
                    args: decl.encode(),
                    ..ActInput::default()
                }
                .encode();
                this.owner_done(
                    &format!("install-{}", decl.name),
                    Name::new("pack.install"),
                    install_frame,
                );
            }
            let t = this.next_time();
            let rep = this.gate.tick(t, TickBudget::default());
            assert!(rep.refused.is_empty(), "install tick: {:?}", rep.refused);

            // Invite & accept a real Agent person.
            let inv_out = this.owner_done(
                "invite-agent",
                INVITE,
                args_frame(&InviteArgs {
                    kind: PersonKind::Agent,
                    label: "Agent".into(),
                    lasts: 86_400_000,
                    by_link: true,
                    asks_account: false,
                }),
            );
            let handed: crate::call::HandedValue = postcard::from_bytes(&inv_out).expect("handed");
            let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
            let mut keys = core_secret::Keystore::in_memory();
            let handle = keys.generate();
            let t = this.next_time();
            let ans = accept_on_own_proof(
                &mut this.gate,
                &keys,
                &handle,
                invited.invitation,
                handed.value.as_slice().try_into().expect("32 bytes"),
                "Agent",
                place,
                t,
            )
            .expect("accept");
            assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
            this.agent = AgentDev {
                id: invited.person,
                keys,
                handle,
            };
            clock = this.clock;
            this.clock = clock;
            this
        }

        pub fn next_time(&mut self) -> Times {
            self.clock += 10;
            Times {
                recording: Moment(self.clock),
                authority: Moment(self.clock),
            }
        }

        pub fn owner_done(&mut self, label: &str, verb: Name, input: Vec<u8>) -> Vec<u8> {
            let t = self.next_time();
            let call = CallId::of(&[label.as_bytes(), &t.recording.0.to_le_bytes()]);
            let presented = self.gate.present_signing_key(call, t).expect("owner key");
            match self.gate.call(
                CallReq {
                    call,
                    verb,
                    input,
                    presented,
                    for_whom: None,
                    place: self.place,
                },
                t,
            ) {
                CallAnswer::Done { output, .. } => output,
                other => panic!("{label}: expected Done, got {other:?}"),
            }
        }

        pub fn grant_agent(&mut self, powers: &[Name]) {
            let g = Give {
                holder: Holder::person(self.agent.id),
                role: None,
                powers: powers.iter().cloned().collect(),
                reach: Reach::At(self.place),
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            self.owner_done("grant-agent", Name::new("grant.give"), args_frame(&g));
        }

        pub fn owner_open_asks(&mut self) -> Vec<OpenAskSeen> {
            let raw = self.owner_done("open-asks", OPEN_ASKS, args_frame(&()));
            postcard::from_bytes(&raw).expect("open asks decode")
        }

        pub fn owner_answer(&mut self, label: &str, ask: AskId, effect: Id, reply: Reply) {
            self.owner_done(
                label,
                ANSWER,
                args_frame(&CheckinAnswerArgs {
                    ask,
                    reply,
                    proof: ProofKind::ConfirmByHand,
                    effect,
                }),
            );
        }
    }

    // Wire-compatible mirror of `forms-model-slot`'s `SlotRequestOnRoute` / `SlotRequest`
    // postcard layout for testing non-secret target extraction without touching Cargo.toml.
    #[derive(Serialize)]
    pub enum WireCallKind {
        Generate,
    }

    #[derive(Serialize)]
    pub struct WireLoginHandle {
        pub login: Id,
        pub account: Id,
    }

    #[derive(Serialize)]
    pub struct WireRoute {
        pub provider: String,
        pub codec: String,
        pub host: Option<String>,
        pub base_path: String,
        pub login: Option<WireLoginHandle>,
    }

    #[derive(Serialize)]
    pub enum WireRole {
        User,
    }

    #[derive(Serialize)]
    pub enum WirePart {
        Text {
            text: String,
            signature: Option<String>,
        },
    }

    #[derive(Serialize)]
    pub struct WireMessage {
        pub role: WireRole,
        pub parts: Vec<WirePart>,
    }

    #[derive(Serialize)]
    pub struct WireToolSpec {
        pub name: String,
        pub description: String,
        pub input_schema: String,
    }

    #[derive(Serialize, Default)]
    pub struct WireModelLimits {
        pub streaming: bool,
        pub tool_calling: bool,
        pub tool_results: bool,
        pub image_input: bool,
        pub audio_input: bool,
        pub json_response: bool,
        pub reasoning: bool,
        pub context_tokens: u64,
        pub max_output_tokens: u64,
        pub prefill: bool,
        pub reasoning_history: bool,
        pub provider_max_output_tokens: u64,
    }

    #[derive(Serialize)]
    pub struct WireSlotRequest {
        pub kind: WireCallKind,
        pub model: String,
        pub route: WireRoute,
        pub messages: Vec<WireMessage>,
        pub tools: Vec<WireToolSpec>,
        pub params: BTreeMap<String, String>,
        pub provider_options: BTreeMap<String, String>,
        pub schema: Option<String>,
        pub deadline: Option<Moment>,
        pub limits: WireModelLimits,
        pub voice: Option<String>,
        pub raw_controls: Vec<String>,
    }

    #[derive(Serialize)]
    pub struct WireSlotRequestOnRoute {
        pub request: WireSlotRequest,
        pub route_name: String,
    }
}

#[test]
fn checkin_asker_target_policy_hold_attributes_agent_and_owner_without_machine_id() {
    use checkin_asker_target_fixtures::*;
    let decl = wire_chat_decl();
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(WireChatBody { pin: decl.pin() });
    let mut fx = Fixture::open(vec![decl], vec![body], Ports::default());
    fx.grant_agent(&[WIRE_CHAT_SERVE]);

    let machine_person = PersonId(fx.gate.machine);
    assert_ne!(fx.agent.id, machine_person);
    assert_ne!(fx.owner, machine_person);

    // 1. Agent calling wire_chat.serve hitting policy hold -> asker == agent, AskTo::Ladder.
    let t = fx.next_time();
    let agent_call_id = CallId::of(&[b"agent-policy-hold"]);
    let agent_req = CallReq {
        call: agent_call_id,
        verb: WIRE_CHAT_SERVE,
        input: args_frame(&()),
        presented: fx.agent.present(&fx.gate, agent_call_id, t),
        for_whom: None,
        place: fx.place,
    };
    let read = fx.gate.read_state(t);
    let f = flight_of(
        &fx.gate,
        &read,
        agent_req,
        Origin::Host,
        judge::FirstProof::default(),
        t,
    )
    .expect("agent flight");
    let judged = judge_flight(&fx.gate, &read, &f, false).expect("agent judged");
    let (agent_held_id, _) = held_of(held::policy_hold_with_decision(
        &mut fx.gate,
        &f,
        &judged,
        Name::new("gate.egress_policy"),
        Some(crate::meter::EgressDecision {
            effect: id("eff-agent"),
            call: agent_call_id,
            verb: WIRE_CHAT_SERVE,
            place: fx.place,
            person: Some(fx.agent.id.0),
            provider: Some("anthropic".into()),
            account: Some("acct-agent".into()),
            line: None,
            hold: None,
            quote_amount: None,
            room: None,
            shortfall: None,
            policy_version: 1,
            policy_digest: id("pol-1"),
            outcome: crate::meter::EgressOutcome::Held,
            word: None,
            at: t.authority,
        }),
        t,
    ));
    let (agent_held, _) = read_held(&fx.gate.store.snapshot(), &agent_held_id).expect("held");
    let (agent_ask, _) =
        core_checkin::read_ask(&fx.gate.store.snapshot(), agent_held.ask).expect("ask");
    assert_eq!(agent_ask.asker, fx.agent.id);
    assert_ne!(agent_ask.asker, machine_person);
    assert_eq!(agent_ask.to, core_checkin::AskTo::Ladder);

    let open = fx.owner_open_asks();
    let seen = open
        .iter()
        .find(|a| a.ask == agent_ask.id)
        .expect("owner sees agent policy hold");
    assert_eq!(seen.asker, fx.agent.id);
    fx.owner_answer(
        "approve-agent-policy",
        agent_ask.id,
        agent_ask.act.effect,
        Reply::ApproveOnce,
    );
    assert!(
        core_checkin::read_ask(&fx.gate.store.snapshot(), agent_ask.id)
            .expect("read")
            .0
            .settlement
            .is_some()
    );

    // 2. Owner calling wire_chat.serve hitting policy hold -> asker == owner, AskTo::OwnProof(owner).
    let t = fx.next_time();
    let owner_call_id = CallId::of(&[b"owner-policy-hold"]);
    let owner_req = CallReq {
        call: owner_call_id,
        verb: WIRE_CHAT_SERVE,
        input: args_frame(&()),
        presented: fx
            .gate
            .present_signing_key(owner_call_id, t)
            .expect("owner key"),
        for_whom: None,
        place: fx.place,
    };
    let read = fx.gate.read_state(t);
    let f = flight_of(
        &fx.gate,
        &read,
        owner_req,
        Origin::Host,
        judge::FirstProof::default(),
        t,
    )
    .expect("owner flight");
    let judged = judge_flight(&fx.gate, &read, &f, false).expect("owner judged");
    let (owner_held_id, _) = held_of(held::policy_hold_with_decision(
        &mut fx.gate,
        &f,
        &judged,
        Name::new("gate.egress_policy"),
        None,
        t,
    ));
    let (owner_held, _) = read_held(&fx.gate.store.snapshot(), &owner_held_id).expect("held");
    let (owner_ask, _) =
        core_checkin::read_ask(&fx.gate.store.snapshot(), owner_held.ask).expect("ask");
    assert_eq!(owner_ask.asker, fx.owner);
    assert_ne!(owner_ask.asker, machine_person);
    assert_eq!(owner_ask.to, core_checkin::AskTo::OwnProof(fx.owner));

    let open = fx.owner_open_asks();
    let seen = open
        .iter()
        .find(|a| a.ask == owner_ask.id)
        .expect("owner sees own policy hold");
    assert_eq!(seen.asker, fx.owner);
    fx.owner_answer(
        "approve-owner-policy",
        owner_ask.id,
        owner_ask.act.effect,
        Reply::ApproveOnce,
    );
    assert!(
        core_checkin::read_ask(&fx.gate.store.snapshot(), owner_ask.id)
            .expect("read")
            .0
            .settlement
            .is_some(),
        "owner confirms own policy hold by hand under CK-2"
    );
}

#[test]
fn checkin_asker_target_effect_unknown_send_attributes_originating_person() {
    use checkin_asker_target_fixtures::*;
    let decl = mail_decl();
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(WireChatBody { pin: decl.pin() });
    let mut ports = Ports::default();
    ports.outside.insert(MAIL_SMTP, Arc::new(UnknownSendPort));
    let mut fx = Fixture::open(vec![decl], vec![body], ports);
    fx.grant_agent(&[MAIL_SEND]);

    let machine_person = PersonId(fx.gate.machine);
    let journal_and_trigger = |fx: &mut Fixture, tag: &str, actor: Holder, req_bytes: Vec<u8>| {
        let t_j = fx.next_time();
        let call = CallId::of(&[tag.as_bytes()]);
        let header = crate::types::ActHeader {
            call,
            verb: MAIL_SEND,
            actor,
            for_whom: actor,
            place: fx.place,
            under: Vec::new(),
            origin: Origin::Host,
            proved: None,
        };
        let req = crate::effect::OutsideRequest::new(MAIL_SMTP, req_bytes);
        let batch = crate::effect::journal_with(
            &fx.gate.store.snapshot(),
            &header,
            &[req],
            None,
            &crate::effect::JournalFacts::default(),
            t_j,
        )
        .expect("journal");
        let plan = CommitPlan {
            header,
            end: ReceiptEnd::IntentWritten,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        crate::commit::commit_call_at(&mut fx.gate, plan, t_j, id(tag)).expect("commit intent");
        let t_w = fx.next_time();
        crate::effect::work(&mut fx.gate, t_w);
        let key = crate::effect::IntentKey { call, number: 0 };
        let row = crate::effect::rows::read_intent(&fx.gate.store.snapshot(), &key)
            .expect("read intent")
            .expect("intent exists");
        assert_eq!(row.state, crate::effect::IntentState::Unknown);
        let ask_ref = row.ask.expect("unknown-send ask opened");
        let (ask, _) = core_checkin::read_ask(&fx.gate.store.snapshot(), ask_ref.ask).expect("ask");
        ask
    };

    // 1. Agent IntentRow -> asker == agent, AskTo::Ladder; open_asks fills verb, place, named (no secrets).
    let secret_req = core_pack_api::RequestFrame {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/send".into(),
        headers: vec![("authorization".into(), "Bearer SECRET_MAIL_TOKEN_42".into())],
        body: b"PRIVATE_EMAIL_BODY_SECRET_99".to_vec(),
        ..core_pack_api::RequestFrame::default()
    }
    .encode();
    let agent_id = fx.agent.id;
    let agent_ask = journal_and_trigger(
        &mut fx,
        "unknown-agent",
        Holder::person(agent_id),
        secret_req,
    );
    assert_eq!(agent_ask.asker, fx.agent.id);
    assert_ne!(agent_ask.asker, machine_person);
    assert_eq!(agent_ask.to, core_checkin::AskTo::Ladder);

    let open = fx.owner_open_asks();
    let seen = open
        .iter()
        .find(|a| a.ask == agent_ask.id)
        .expect("owner sees agent unknown-send ask");
    assert_eq!(seen.asker, fx.agent.id);
    assert_eq!(seen.verb, Some(MAIL_SEND));
    assert_eq!(seen.place, Some(fx.place));
    assert!(
        seen.named
            .iter()
            .any(|n| n.key.table == MAIL_SMTP && n.key.key == b"smtp.example"),
        "named should identify smtp.example: {:?}",
        seen.named
    );
    let seen_bytes = encode(seen);
    assert!(!seen_bytes.windows(18).any(|w| w == b"SECRET_MAIL_TOKEN_"));
    assert!(!seen_bytes.windows(20).any(|w| w == b"PRIVATE_EMAIL_BODY_S"));

    fx.owner_answer(
        "resolve-agent-unknown",
        agent_ask.id,
        agent_ask.act.effect,
        Reply::Deny,
    );
    assert!(
        core_checkin::read_ask(&fx.gate.store.snapshot(), agent_ask.id)
            .expect("read")
            .0
            .settlement
            .is_some()
    );

    // 2. Owner IntentRow -> asker == owner, AskTo::OwnProof(owner), Owner resolves under CK-2.
    let owner_req = core_pack_api::RequestFrame {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/send".into(),
        body: b"OWNER_SECRET_BODY".to_vec(),
        ..core_pack_api::RequestFrame::default()
    }
    .encode();
    let owner_id = fx.owner;
    let owner_ask = journal_and_trigger(
        &mut fx,
        "unknown-owner",
        Holder::person(owner_id),
        owner_req,
    );
    assert_eq!(owner_ask.asker, fx.owner);
    assert_ne!(owner_ask.asker, machine_person);
    assert_eq!(owner_ask.to, core_checkin::AskTo::OwnProof(fx.owner));

    let open = fx.owner_open_asks();
    let seen = open
        .iter()
        .find(|a| a.ask == owner_ask.id)
        .expect("owner sees own unknown-send ask");
    assert_eq!(seen.asker, fx.owner);
    assert_eq!(seen.verb, Some(MAIL_SEND));
    assert_eq!(seen.place, Some(fx.place));
    assert!(!seen.named.is_empty());

    fx.owner_answer(
        "resolve-owner-unknown",
        owner_ask.id,
        owner_ask.act.effect,
        Reply::Deny,
    );
    assert!(
        core_checkin::read_ask(&fx.gate.store.snapshot(), owner_ask.id)
            .expect("read")
            .0
            .settlement
            .is_some(),
        "owner resolves own unknown-send ask cleanly under CK-2"
    );
}

#[test]
fn checkin_asker_target_wire_chat_serve_populates_named_provider_model_and_route() {
    use checkin_asker_target_fixtures::*;
    let decl = wire_chat_decl();
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(WireChatBody { pin: decl.pin() });
    let mut fx = Fixture::open(vec![decl], vec![body], Ports::default());
    fx.grant_agent(&[WIRE_CHAT_SERVE]);

    let make_slot_input = |provider: &str, model: &str, route_name: &str| {
        let mut params = BTreeMap::new();
        params.insert("temperature".into(), "SECRET_PARAM_0.7".into());
        let mut provider_options = BTreeMap::new();
        provider_options.insert("secret_opt".into(), "SECRET_PROVIDER_OPT".into());
        let slot_on_route = WireSlotRequestOnRoute {
            request: WireSlotRequest {
                kind: WireCallKind::Generate,
                model: model.into(),
                route: WireRoute {
                    provider: provider.into(),
                    codec: "anthropic.messages".into(),
                    host: Some("api.anthropic.com".into()),
                    base_path: "/v1".into(),
                    login: Some(WireLoginHandle {
                        login: id("SECRET_LOGIN_HANDLE"),
                        account: id("SECRET_ACCOUNT_HANDLE"),
                    }),
                },
                messages: vec![WireMessage {
                    role: WireRole::User,
                    parts: vec![WirePart::Text {
                        text: "TOP_SECRET_PROMPT_DO_NOT_LEAK".into(),
                        signature: Some("SECRET_SIG".into()),
                    }],
                }],
                tools: vec![WireToolSpec {
                    name: "secret_tool".into(),
                    description: "SECRET_TOOL_DESC".into(),
                    input_schema: "{\"secret\":true}".into(),
                }],
                params,
                provider_options,
                schema: Some("SECRET_SCHEMA".into()),
                deadline: Some(Moment(99_999)),
                limits: WireModelLimits::default(),
                voice: Some("SECRET_VOICE".into()),
                raw_controls: vec!["SECRET_RAW_CONTROL".into()],
            },
            route_name: route_name.into(),
        };
        ActInput {
            args: encode(&slot_on_route),
            ..ActInput::default()
        }
        .encode()
    };

    let assert_no_secrets = |seen: &crate::core_body::part_b::checkin::OpenAskSeen| {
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
            &id("SECRET_LOGIN_HANDLE").to_stored(),
            &id("SECRET_ACCOUNT_HANDLE").to_stored(),
        ] {
            assert!(
                !bytes.windows(needle.len()).any(|w| w == needle),
                "leaked secret bytes in OpenAskSeen"
            );
        }
    };

    // 1. Ordinary Check-in hold on a model.slot.serve / wire_chat.serve call.
    let t = fx.next_time();
    let ord_call_id = CallId::of(&[b"ordinary-wire-chat-hold"]);
    let ord_req = CallReq {
        call: ord_call_id,
        verb: WIRE_CHAT_SERVE,
        input: make_slot_input(
            "anthropic",
            "claude-sonnet-4-6",
            "model.route.anthropic-primary",
        ),
        presented: fx.agent.present(&fx.gate, ord_call_id, t),
        for_whom: None,
        place: fx.place,
    };
    let read = fx.gate.read_state(t);
    let f = flight_of(
        &fx.gate,
        &read,
        ord_req,
        Origin::Host,
        judge::FirstProof::default(),
        t,
    )
    .expect("ord flight");
    let judged = judge_flight(&fx.gate, &read, &f, false).expect("ord judged");
    let plan = core_checkin::AskPlan {
        to: core_checkin::AskTo::Ladder,
        proof: core_checkin::ProofWanted {
            answer: Some([ProofKind::ConfirmByHand].into_iter().collect()),
            quorum: None,
            window_ms: None,
        },
        silence: core_checkin::Silence::Hold,
        mode: core_checkin::Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let ladder = core_checkin::Ladder {
        rungs: vec![core_checkin::Rung {
            kind: core_checkin::RungKind::Owners,
            people: vec![fx.owner],
            waits_ms: None,
        }],
        skipped: Vec::new(),
    };
    let (ord_held_id, _) = held_of(held::hold_act(
        &mut fx.gate,
        &read,
        &f,
        &judged,
        &plan,
        ladder,
        t,
    ));
    let (ord_held, _) = read_held(&fx.gate.store.snapshot(), &ord_held_id).expect("ord held");

    let open = fx.owner_open_asks();
    let ord_seen = open
        .iter()
        .find(|a| a.ask == ord_held.ask)
        .expect("owner sees ordinary wire_chat.serve ask");
    assert_eq!(ord_seen.asker, fx.agent.id);
    assert_eq!(ord_seen.verb, Some(WIRE_CHAT_SERVE));
    assert!(ord_seen.named.iter().any(|n| {
        n.key == RowKey::new(Name::new("checkin.target.provider"), b"anthropic".to_vec())
            && n.shown.is_none()
            && n.through.is_none()
    }));
    assert!(ord_seen.named.iter().any(|n| {
        n.key
            == RowKey::new(
                Name::new("checkin.target.model"),
                b"claude-sonnet-4-6".to_vec(),
            )
            && n.shown.is_none()
            && n.through.is_none()
    }));
    assert!(ord_seen.named.iter().any(|n| {
        n.key
            == RowKey::new(
                Name::new("checkin.target.route"),
                b"model.route.anthropic-primary".to_vec(),
            )
            && n.shown.is_none()
            && n.through.is_none()
    }));
    assert_no_secrets(ord_seen);

    // 2. Named-send policy hold on wire_chat.serve.
    let t = fx.next_time();
    let pol_call_id = CallId::of(&[b"policy-wire-chat-hold"]);
    let pol_req = CallReq {
        call: pol_call_id,
        verb: WIRE_CHAT_SERVE,
        input: make_slot_input("openrouter", "openai/gpt-5", "model.route.openrouter-chat"),
        presented: fx.agent.present(&fx.gate, pol_call_id, t),
        for_whom: None,
        place: fx.place,
    };
    let read = fx.gate.read_state(t);
    let f = flight_of(
        &fx.gate,
        &read,
        pol_req,
        Origin::Host,
        judge::FirstProof::default(),
        t,
    )
    .expect("pol flight");
    let judged = judge_flight(&fx.gate, &read, &f, false).expect("pol judged");
    let (pol_held_id, _) = held_of(held::policy_hold_with_decision(
        &mut fx.gate,
        &f,
        &judged,
        Name::new("gate.egress_policy"),
        Some(crate::meter::EgressDecision {
            effect: id("eff-pol"),
            call: pol_call_id,
            verb: WIRE_CHAT_SERVE,
            place: fx.place,
            person: Some(fx.agent.id.0),
            provider: Some("openrouter".into()),
            account: Some("model.route.openrouter-chat".into()),
            line: None,
            hold: None,
            quote_amount: None,
            room: None,
            shortfall: None,
            policy_version: 1,
            policy_digest: id("pol-2"),
            outcome: crate::meter::EgressOutcome::Held,
            word: None,
            at: t.authority,
        }),
        t,
    ));
    let (pol_held, _) = read_held(&fx.gate.store.snapshot(), &pol_held_id).expect("pol held");

    let open = fx.owner_open_asks();
    let pol_seen = open
        .iter()
        .find(|a| a.ask == pol_held.ask)
        .expect("owner sees policy-held wire_chat.serve ask");
    assert_eq!(pol_seen.asker, fx.agent.id);
    assert_eq!(pol_seen.verb, Some(WIRE_CHAT_SERVE));
    assert!(pol_seen.named.iter().any(|n| {
        n.key == RowKey::new(Name::new("checkin.target.provider"), b"openrouter".to_vec())
            && n.shown.is_none()
            && n.through.is_none()
    }));
    assert!(pol_seen.named.iter().any(|n| {
        n.key == RowKey::new(Name::new("checkin.target.model"), b"openai/gpt-5".to_vec())
            && n.shown.is_none()
            && n.through.is_none()
    }));
    assert!(pol_seen.named.iter().any(|n| {
        n.key
            == RowKey::new(
                Name::new("checkin.target.route"),
                b"model.route.openrouter-chat".to_vec(),
            )
            && n.shown.is_none()
            && n.through.is_none()
    }));
    assert_no_secrets(pol_seen);
}
