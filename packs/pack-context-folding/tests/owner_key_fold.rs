//! End-to-end Gate proofs for Objective 20 (`owner-key-fold`):
//! each of the seven run-write verbs of `pack-context-folding` gets its own risky
//! `fold.owner_open.<rest>` Setting key and authorizes run-write dispatch through
//! `CoreCalls::owner_access()`, preserving the pack's own work/job routes, band limits,
//! view narrowing, and read paths.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::grant;
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId, Receipt, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, Holder, HolderKind, Reach, owner_open_key, owner_open_setting_basis,
    pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use core_vault::log::log_place;
use pack_context_folding::forms::{
    CompactArgs, CompactAsked, FoldDescription, FoldKind, FoldList, FoldRef, FoldedTurn,
    IdleNoteArgs, IdleNoted, ListArgs, MarkArgs, Marked, PacketArgs, PacketPut, StubArgs, StubPut,
    UnfoldArgs, Unfolded, Unmarked, Window, WindowArgs,
};
use pack_context_folding::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, done, setting_key_power};
use serde::Serialize;

const TEST: Purpose = Purpose::new("fold.owner_key_test");
const IDLE_LEAD_MS: u64 = 60_000;

const RUN_WRITE_VERBS: [Name; 7] = [
    verbs::MARK,
    verbs::UNMARK,
    verbs::STUB_PUT,
    verbs::UNFOLD,
    verbs::COMPACT,
    verbs::IDLE_NOTE,
    verbs::PACKET_PUT,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Mark,
    Unmark,
    StubPut,
    Unfold,
    Compact,
    IdleNote,
    PacketPut,
}

const ALL_OPS: [Op; 7] = [
    Op::Mark,
    Op::Unmark,
    Op::StubPut,
    Op::Unfold,
    Op::Compact,
    Op::IdleNote,
    Op::PacketPut,
];

impl Op {
    fn verb(self) -> Name {
        match self {
            Op::Mark => verbs::MARK,
            Op::Unmark => verbs::UNMARK,
            Op::StubPut => verbs::STUB_PUT,
            Op::Unfold => verbs::UNFOLD,
            Op::Compact => verbs::COMPACT,
            Op::IdleNote => verbs::IDLE_NOTE,
            Op::PacketPut => verbs::PACKET_PUT,
        }
    }

    fn key(self) -> Name {
        owner_open_key(self.verb().as_str()).expect("each run-write verb has an owner_open key")
    }

    fn power(self) -> Name {
        setting_key_power(&self.key()).expect("each owner_open key has a setting.key power")
    }

    fn sibling(self) -> Op {
        match self {
            Op::Mark => Op::Unmark,
            Op::Unmark => Op::Mark,
            Op::StubPut => Op::Unfold,
            Op::Unfold => Op::StubPut,
            Op::Compact => Op::PacketPut,
            Op::IdleNote => Op::Compact,
            Op::PacketPut => Op::IdleNote,
        }
    }
}

#[derive(Serialize)]
struct TakeBack {
    grant: GrantId,
}

struct Fixture {
    op: Op,
    run: Id,
    turns: Vec<RowKey>,
    fold: u64,
    expires: u64,
    note: String,
    args: Vec<u8>,
}

fn shared_place() -> Place {
    Place::whole_world(Id::of(TEST, &[b"shared world"]))
}

fn run_id(tag: &str) -> Id {
    Id::of(TEST, &[b"run", tag.as_bytes()])
}

fn open_vault(relay: Option<Name>, never_ask: bool) -> Vault {
    let mut build = Build::default()
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
        .with_pack(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .with_pack(declaration(), body());
    let mut decls = vec![
        pack_context_board::declaration(),
        proofs_test_client::declaration(),
        declaration(),
    ];
    if let Some(verb) = relay {
        let (caller_decl, caller_body) = calling_pack::calling(verb);
        build = build.with_pack(caller_decl.clone(), caller_body);
        decls.push(caller_decl);
    }
    let mut v = Vault::open(build);
    for decl in &decls {
        v.install(decl);
    }
    if never_ask {
        v.never_ask_for_reversible_work();
    }
    v
}

fn put_turn(v: &mut Vault, who: Option<&LetIn>, text: &str, place: Place, band: u8) -> RowKey {
    let input = PutRecordInput {
        kind: proofs_test_client::kinds::NOTE,
        text: text.to_string(),
        fields: Default::default(),
        source: Source::UserStated,
        level: band,
        written_from: Vec::new(),
        origin: Vec::new(),
    };
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&input).expect("encodes PutRecordInput"),
        ..ActInput::default()
    };
    let answer = match who {
        None => v.owner_frame(PUT_RECORD, frame, place),
        Some(person) => v.call(Some(person.key), PUT_RECORD, frame, place),
    };
    decode(&done(answer, &PUT_RECORD).0)
}

fn owner_turns(v: &mut Vault, texts: &[&str], place: Place) -> Vec<RowKey> {
    texts
        .iter()
        .map(|text| put_turn(v, None, text, place, level::PUBLIC))
        .collect()
}

fn give(
    v: &mut Vault,
    holder: Holder,
    role: Option<Name>,
    powers: &[Name],
    reach: Reach,
) -> GrantId {
    let args = Give::new(
        holder,
        role,
        powers.iter().cloned().collect(),
        reach,
        GrantKind::Ordinary,
    );
    let answer = v.owner_answer(grant::GIVE, &args, log_place());
    let receipt = match answer {
        CallAnswer::Done { receipt, .. } => {
            assert_eq!(receipt.verb, grant::GIVE);
            receipt
        }
        CallAnswer::Held { held, receipt } => {
            assert_eq!(receipt.verb, grant::GIVE);
            v.answer_the_ask_of(held);
            let receipts = v.ticks(8);
            receipts
                .into_iter()
                .find(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied)
                .expect("held grant.give applies after Owner confirmation")
        }
        other => panic!("unexpected grant.give answer: {other:?}"),
    };
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn give_ordinary(v: &mut Vault, who: LetIn, with_relay: bool) -> Id {
    let mut list = vec![
        verbs::MARK,
        verbs::UNMARK,
        verbs::STUB_PUT,
        verbs::UNFOLD,
        verbs::COMPACT,
        verbs::IDLE_NOTE,
        verbs::PACKET_PUT,
        verbs::LIST,
        verbs::DESCRIBE,
        verbs::WINDOW,
        powers::READ,
        powers::WORK,
    ];
    if with_relay {
        list.push(calling_pack::CALL);
    }
    give(
        v,
        Holder::person(who.person),
        None,
        &list,
        Reach::At(shared_place()),
    )
    .0
}

fn take_back(v: &mut Vault, grant: GrantId) {
    let answer = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant }, log_place());
    v.done_or_confirmed(answer, &grant::TAKE_BACK);
}

fn set_key(v: &mut Vault, key: &Name, open: bool) {
    let answer = v.set(None, key.clone(), Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

fn run_prefix(run: Id) -> Vec<u8> {
    let mut prefix = run.to_stored().to_vec();
    prefix.push(b'/');
    prefix
}

fn run_rows(v: &mut Vault, run: Id) -> Vec<(RowKey, Vec<u8>)> {
    let prefix = run_prefix(run);
    let note_prefix = [b"note/".as_slice(), &prefix].concat();
    let rows = v.stored_rows();
    v.reopen();
    let mut kept: Vec<(RowKey, Vec<u8>)> = rows
        .into_iter()
        .filter(|(key, row)| {
            let in_run_table = [kinds::PENDING, kinds::STUB, kinds::WAIT, kinds::RUN_STATE]
                .contains(&key.table)
                && key.key.starts_with(&prefix);
            let ask_note = key.table == kinds::PENDING && key.key.starts_with(&note_prefix);
            let packet_or_epoch = key.table == TABLE_ENTITY
                && (row.kind == kinds::PACKET || row.kind == kinds::EPOCH);
            in_run_table || ask_note || packet_or_epoch
        })
        .map(|(key, row)| (key, row.to_stored()))
        .collect();
    kept.sort();
    kept
}

fn count_run_table(v: &mut Vault, run: Id, table: &Name) -> usize {
    let prefix = run_prefix(run);
    let rows = v.stored_rows();
    v.reopen();
    rows.into_iter()
        .filter(|(key, _)| &key.table == table && key.key.starts_with(&prefix))
        .count()
}

struct ExpectedReceipt {
    call: CallId,
    verb: Name,
    actor: Holder,
    under: Vec<Id>,
}

fn verify_stored_receipts(v: &mut Vault, expected: &[ExpectedReceipt]) {
    let rows = v.stored_rows();
    v.reopen();
    let applied: Vec<Receipt> = rows
        .into_iter()
        .filter(|(key, _)| key.table == TABLE_RECEIPT)
        .filter_map(|(_, row)| row.read_in_form::<Receipt>().ok())
        .filter(|r| r.end == ReceiptEnd::Applied)
        .collect();
    for want in expected {
        let matches: Vec<&Receipt> = applied.iter().filter(|r| r.call == want.call).collect();
        let [stored] = matches.as_slice() else {
            panic!(
                "expected one applied receipt for call {:?}, got {matches:?}",
                want.call
            );
        };
        assert_eq!(stored.call, want.call);
        assert_eq!(stored.verb, want.verb);
        assert_eq!(stored.actor, want.actor);
        assert_eq!(stored.for_whom, want.actor);
        assert_eq!(stored.under, want.under);
        assert_eq!(stored.end, ReceiptEnd::Applied);
    }
}

fn frame_bytes(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..ActInput::default()
    }
}

fn prepare(v: &mut Vault, op: Op, tag: &str) -> Fixture {
    let place = shared_place();
    let run = run_id(tag);
    let note = format!("fold note {tag}");
    match op {
        Op::Mark => {
            let turns = owner_turns(v, &["turn zero", "turn one", "turn two"], place);
            let args = MarkArgs {
                run,
                turns: turns.clone(),
                from: 0,
                through: 1,
                kind: None,
                note: Some(note.clone()),
                step: 2,
            };
            Fixture {
                op,
                run,
                turns,
                fold: 1,
                expires: 0,
                note,
                args: postcard::to_allocvec(&args).expect("encodes MarkArgs"),
            }
        }
        Op::Unmark => {
            let turns = owner_turns(v, &["turn zero", "turn one", "turn two"], place);
            let m: Marked = v.owner(
                verbs::MARK,
                &MarkArgs {
                    run,
                    turns: turns.clone(),
                    from: 0,
                    through: 1,
                    kind: None,
                    note: Some(note.clone()),
                    step: 2,
                },
                place,
            );
            let args = FoldRef { run, fold: m.fold };
            Fixture {
                op,
                run,
                turns,
                fold: m.fold,
                expires: 0,
                note,
                args: postcard::to_allocvec(&args).expect("encodes FoldRef"),
            }
        }
        Op::StubPut => {
            let turns = owner_turns(v, &["turn zero", "repl output", "turn two"], place);
            let m: Marked = v.owner(
                verbs::MARK,
                &MarkArgs {
                    run,
                    turns: turns.clone(),
                    from: 1,
                    through: 1,
                    kind: Some(FoldKind::ReplOutput),
                    note: Some(note.clone()),
                    step: 2,
                },
                place,
            );
            let args = StubArgs {
                run,
                fold: m.fold,
                turns: turns.clone(),
                outputs: vec![FoldedTurn {
                    turn: 1,
                    handles: vec![format!("output:handle-{tag}")],
                    ids: vec![format!("id-{tag}")],
                }],
            };
            Fixture {
                op,
                run,
                turns,
                fold: m.fold,
                expires: 0,
                note,
                args: postcard::to_allocvec(&args).expect("encodes StubArgs"),
            }
        }
        Op::Unfold => {
            let turns = owner_turns(v, &["turn zero", "repl output", "turn two"], place);
            let m: Marked = v.owner(
                verbs::MARK,
                &MarkArgs {
                    run,
                    turns: turns.clone(),
                    from: 1,
                    through: 1,
                    kind: Some(FoldKind::ReplOutput),
                    note: Some(note.clone()),
                    step: 2,
                },
                place,
            );
            let _: StubPut = v.owner(
                verbs::STUB_PUT,
                &StubArgs {
                    run,
                    fold: m.fold,
                    turns: turns.clone(),
                    outputs: vec![FoldedTurn {
                        turn: 1,
                        handles: vec![format!("output:unfold-{tag}")],
                        ids: vec![format!("id-{tag}")],
                    }],
                },
                place,
            );
            let args = UnfoldArgs {
                run,
                fold: m.fold,
                step: 2,
            };
            Fixture {
                op,
                run,
                turns,
                fold: m.fold,
                expires: 0,
                note,
                args: postcard::to_allocvec(&args).expect("encodes UnfoldArgs"),
            }
        }
        Op::Compact => {
            let turns = owner_turns(
                v,
                &[
                    "step zero",
                    "step one",
                    "step two",
                    "step three",
                    "step four",
                ],
                place,
            );
            let args = CompactArgs {
                run,
                turns: turns.clone(),
                note: Some(note.clone()),
            };
            Fixture {
                op,
                run,
                turns,
                fold: 0,
                expires: 0,
                note,
                args: postcard::to_allocvec(&args).expect("encodes CompactArgs"),
            }
        }
        Op::IdleNote => {
            let expires = v.now() + 300_000;
            let args = IdleNoteArgs {
                run,
                parked: true,
                class: "user".into(),
                session: "connected".into(),
                cache_expires_ms: expires,
            };
            Fixture {
                op,
                run,
                turns: Vec::new(),
                fold: 0,
                expires,
                note,
                args: postcard::to_allocvec(&args).expect("encodes IdleNoteArgs"),
            }
        }
        Op::PacketPut => {
            let turns = owner_turns(v, &["packet turn zero", "packet turn one"], place);
            let args = PacketArgs {
                run,
                text: note.clone(),
                read: turns.clone(),
            };
            Fixture {
                op,
                run,
                turns,
                fold: 0,
                expires: 0,
                note,
                args: postcard::to_allocvec(&args).expect("encodes PacketArgs"),
            }
        }
    }
}

fn assert_mutation_persisted(v: &mut Vault, fx: &Fixture, output: &[u8]) {
    let place = shared_place();
    match fx.op {
        Op::Mark => {
            let out: Marked = decode(output);
            assert_eq!((out.fold, out.from, out.through), (1, 0, 1));
            assert_eq!(count_run_table(v, fx.run, &kinds::PENDING), 1);
            let listed: FoldList = v.owner(verbs::LIST, &ListArgs { run: fx.run }, place);
            assert_eq!(listed.folds.len(), 1);
            assert!(listed.folds[0].pending);
            let desc: FoldDescription = v.owner(
                verbs::DESCRIBE,
                &FoldRef {
                    run: fx.run,
                    fold: out.fold,
                },
                place,
            );
            assert_eq!(desc.note.as_deref(), Some(fx.note.as_str()));
            assert_eq!(desc.sources, fx.turns[0..=1]);
        }
        Op::Unmark => {
            let out: Unmarked = decode(output);
            assert_eq!((out.fold, out.from, out.through), (fx.fold, 0, 1));
            assert_eq!(count_run_table(v, fx.run, &kinds::PENDING), 0);
            let listed: FoldList = v.owner(verbs::LIST, &ListArgs { run: fx.run }, place);
            assert!(listed.folds.is_empty());
        }
        Op::StubPut => {
            let out: StubPut = decode(output);
            assert_eq!(out.fold, fx.fold);
            assert_eq!(out.key.table, kinds::STUB);
            assert_eq!(count_run_table(v, fx.run, &kinds::PENDING), 0);
            assert_eq!(count_run_table(v, fx.run, &kinds::STUB), 1);
            let win: Window = v.owner(
                verbs::WINDOW,
                &WindowArgs {
                    run: fx.run,
                    turns: fx.turns.clone(),
                    step: 3,
                    used_tokens: 10,
                    window_tokens: 1000,
                },
                place,
            );
            assert_eq!(win.stubs.len(), 1);
            assert_eq!(win.stubs[0].fold, fx.fold);
        }
        Op::Unfold => {
            let out: Unfolded = decode(output);
            assert_eq!(
                (out.fold, out.from, out.through, out.at),
                (fx.fold, 1, 1, 3)
            );
            let listed: FoldList = v.owner(verbs::LIST, &ListArgs { run: fx.run }, place);
            assert_eq!(listed.folds.len(), 1);
            assert!(listed.folds[0].unfolded);
            let win: Window = v.owner(
                verbs::WINDOW,
                &WindowArgs {
                    run: fx.run,
                    turns: fx.turns.clone(),
                    step: 3,
                    used_tokens: 10,
                    window_tokens: 1000,
                },
                place,
            );
            assert_eq!(win.unfolded, vec![(fx.fold, 3)]);
        }
        Op::Compact => {
            let out: CompactAsked = decode(output);
            assert!(out.folds.is_empty());
            assert_eq!(count_run_table(v, fx.run, &kinds::RUN_STATE), 1);
        }
        Op::IdleNote => {
            let out: IdleNoted = decode(output);
            assert_eq!(out.armed_for_ms, Some(fx.expires - IDLE_LEAD_MS));
            assert_eq!(count_run_table(v, fx.run, &kinds::WAIT), 1);
        }
        Op::PacketPut => {
            let out: PacketPut = decode(output);
            assert_eq!(out.key.table, TABLE_ENTITY);
            let rows = v.stored_rows();
            v.reopen();
            assert!(
                rows.iter()
                    .any(|(key, row)| key == &out.key && row.kind == kinds::PACKET),
                "packet entity persisted at {:?}",
                out.key
            );
        }
    }
}

fn assert_closed(v: &mut Vault, who: LetIn, fx: &Fixture) {
    let before = run_rows(v, fx.run);
    let answer = v.call(
        Some(who.key),
        fx.op.verb(),
        frame_bytes(fx.args.clone()),
        shared_place(),
    );
    match answer {
        CallAnswer::Refused { refusal, receipt } => {
            assert_eq!(refusal.word, words::NOT_YOUR_RUN, "{refusal}");
            if let Some(receipt) = receipt {
                assert!(
                    receipt.changed.is_empty(),
                    "closed refusal wrote rows: {:?}",
                    receipt.changed
                );
            }
        }
        other => panic!("expected closed refusal for {:?}, got {other:?}", fx.op),
    }
    assert_eq!(
        run_rows(v, fx.run),
        before,
        "closed {:?} must leave run rows unchanged",
        fx.op
    );
}

fn assert_applied(
    v: &mut Vault,
    who: Option<LetIn>,
    fx: &Fixture,
    expected_under: &[Id],
    recorded: &mut Vec<ExpectedReceipt>,
) -> Receipt {
    let expected_actor = match who {
        None => Holder::person(v.owner_person()),
        Some(person) => Holder::person(person.person),
    };
    let answer = v.call(
        who.map(|p| p.key),
        fx.op.verb(),
        frame_bytes(fx.args.clone()),
        shared_place(),
    );
    let (output, receipt) = done(answer, &fx.op.verb());
    assert_eq!(receipt.verb, fx.op.verb());
    assert_eq!(receipt.actor, expected_actor);
    assert_eq!(receipt.for_whom, expected_actor);
    assert_eq!(receipt.under, expected_under);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert!(!receipt.changed.is_empty());
    recorded.push(ExpectedReceipt {
        call: receipt.call,
        verb: fx.op.verb(),
        actor: expected_actor,
        under: expected_under.to_vec(),
    });
    assert_mutation_persisted(v, fx, &output);
    receipt
}

fn assert_nested_closed(v: &mut Vault, who: Option<LetIn>, fx: &Fixture) {
    let before = run_rows(v, fx.run);
    let answer = v.call(
        who.map(|p| p.key),
        calling_pack::CALL,
        frame_bytes(fx.args.clone()),
        shared_place(),
    );
    let (bytes, _) = done(answer, &calling_pack::CALL);
    let called: calling_pack::Called = decode(&bytes);
    assert_eq!(called.verb, fx.op.verb());
    assert_eq!(called.done, None);
    assert_eq!(
        called.refused.as_deref(),
        Some(words::NOT_YOUR_RUN.as_str())
    );
    assert_eq!(run_rows(v, fx.run), before);
}

fn check_declaration() {
    let decl = declaration();
    assert_eq!(body().pin(), decl.pin());

    let expected_keys: Vec<Name> = RUN_WRITE_VERBS
        .iter()
        .map(|verb| owner_open_key(verb.as_str()).expect("run-write verb has owner_open key"))
        .collect();
    assert_eq!(
        expected_keys,
        vec![
            Name::new("fold.owner_open.mark"),
            Name::new("fold.owner_open.unmark"),
            Name::new("fold.owner_open.stub.put"),
            Name::new("fold.owner_open.unfold"),
            Name::new("fold.owner_open.compact"),
            Name::new("fold.owner_open.idle.note"),
            Name::new("fold.owner_open.packet.put"),
        ]
    );

    let owner_open_decls: Vec<_> = decl
        .keys
        .iter()
        .filter(|k| k.name.as_str().contains("owner_open"))
        .collect();
    assert_eq!(owner_open_decls.len(), expected_keys.len());

    for key in &expected_keys {
        let matches: Vec<_> = decl.keys.iter().filter(|k| &k.name == key).collect();
        assert_eq!(matches.len(), 1, "key {key} declared exactly once");
        let k = matches[0];
        assert_eq!(k.value_type, ValueType::Bool);
        assert_eq!(k.default, Value::Bool(false));
        assert_eq!(k.strictest, Value::Bool(false));
        assert_eq!(k.rule, CompareRule::FalseIsStricter);
        assert_eq!(k.set_by, SetBy::Risky);
        assert_eq!(k.places, [PlaceKind::Vault]);
    }

    for preset in &decl.words.role_presets {
        for power in &preset.powers {
            assert!(!power.as_str().contains("owner_open"));
            assert!(!power.as_str().starts_with("setting.key."));
        }
    }
    for power in &decl.grant_asked.powers {
        assert!(!power.as_str().contains("owner_open"));
        assert!(!power.as_str().starts_with("setting.key."));
    }
}

fn run_matrix_for(op: Op) {
    let verb = op.verb();
    let key = op.key();
    let power = op.power();
    let mut v = open_vault(Some(verb.clone()), true);
    give(
        &mut v,
        pack_holder(&calling_pack::PACK),
        None,
        &[calling_pack::CALL, verb.clone(), powers::READ],
        Reach::Vault,
    );

    let (_, owner_read) = done(
        v.owner_answer(
            verbs::LIST,
            &ListArgs {
                run: run_id("baseline"),
            },
            shared_place(),
        ),
        &verbs::LIST,
    );
    let owner_under = owner_read.under;

    let mina = v.let_in("Mina", None);
    let mina_base = give_ordinary(&mut v, mina, true);
    let mut recorded = Vec::new();

    // 1. Owner direct write: succeeds with original identity and no opening basis slot.
    let fx_owner = prepare(&mut v, op, &format!("{verb}-owner"));
    assert_applied(&mut v, None, &fx_owner, &owner_under, &mut recorded);
    // Nested Owner call stays closed when K == false.
    let fx_owner_nested = prepare(&mut v, op, &format!("{verb}-owner-nested"));
    assert_nested_closed(&mut v, None, &fx_owner_nested);

    // 2. Eligible non-Owner with ordinary power only, no K -> closed; read paths still work.
    let fx_closed = prepare(&mut v, op, &format!("{verb}-closed"));
    assert_closed(&mut v, mina, &fx_closed);
    let (_, mina_read) = done(
        v.call_as(
            &mina.key,
            verbs::LIST,
            &ListArgs { run: fx_closed.run },
            shared_place(),
        ),
        &verbs::LIST,
    );
    assert_eq!(mina_read.under, vec![mina_base]);

    // 4. Distinct non-Owner attempting to grant setting.key.<K> -> closed.
    let nori = v.let_in("Nori", None);
    let sora = v.let_in("Sora", None);
    let _sora_base = give_ordinary(&mut v, sora, false);
    give(
        &mut v,
        Holder::person(nori.person),
        Some(roles::MEMBER),
        &[powers::GIVE, power.clone()],
        Reach::Vault,
    );
    let indirect = Give::new(
        Holder::person(sora.person),
        None,
        [power.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, passed) = done(
        v.call_signed(&nori.key, grant::GIVE, &indirect, log_place()),
        &grant::GIVE,
    );
    assert_eq!(passed.actor, Holder::person(nori.person));
    assert_closed(&mut v, sora, &fx_closed);

    // 3. Separate direct Owner Grant naming setting.key.<K> -> opens ONLY this verb directly.
    let opening = give(
        &mut v,
        Holder::person(mina.person),
        None,
        std::slice::from_ref(&power),
        Reach::At(shared_place()),
    );
    // Nested call isolation under Named Grant: calling_pack must stay closed.
    assert_nested_closed(&mut v, Some(mina), &fx_closed);
    // Sibling verb must remain closed while only this verb's key is granted.
    let fx_sibling_grant = prepare(&mut v, op.sibling(), &format!("{verb}-sib-grant"));
    assert_closed(&mut v, mina, &fx_sibling_grant);
    // Direct write succeeds with [ordinary, opening] basis.
    assert_applied(
        &mut v,
        Some(mina),
        &fx_closed,
        &[mina_base, opening.0],
        &mut recorded,
    );

    // 5. Owner takes back the Grant once -> fresh call closes while ordinary power stands.
    take_back(&mut v, opening);
    let fx_revoked = prepare(&mut v, op, &format!("{verb}-revoked"));
    assert_closed(&mut v, mina, &fx_revoked);
    let (_, still_reads) = done(
        v.call_as(
            &mina.key,
            verbs::LIST,
            &ListArgs {
                run: fx_revoked.run,
            },
            shared_place(),
        ),
        &verbs::LIST,
    );
    assert_eq!(still_reads.under, vec![mina_base]);

    // 6. Setting K = true (Change One) -> opens with Setting basis; K = false closes again.
    set_key(&mut v, &key, true);
    let fx_sibling_setting = prepare(&mut v, op.sibling(), &format!("{verb}-sib-setting"));
    assert_closed(&mut v, mina, &fx_sibling_setting);
    assert_applied(
        &mut v,
        Some(mina),
        &fx_revoked,
        &[mina_base, owner_open_setting_basis(&key)],
        &mut recorded,
    );
    // Direct Owner still uses no opening slot even while K == true.
    let fx_owner_while_open = prepare(&mut v, op, &format!("{verb}-owner-while-open"));
    assert_applied(
        &mut v,
        None,
        &fx_owner_while_open,
        &owner_under,
        &mut recorded,
    );

    set_key(&mut v, &key, false);
    let fx_reclosed = prepare(&mut v, op, &format!("{verb}-reclosed"));
    assert_closed(&mut v, mina, &fx_reclosed);
    verify_stored_receipts(&mut v, &recorded);
}

fn check_mark_sibling_separation_all_six() {
    let mut v = open_vault(None, true);
    let rowan = v.let_in("Rowan", None);
    let rowan_base = give_ordinary(&mut v, rowan, false);
    let mut recorded = Vec::new();

    // Open ONLY fold.mark via Named Grant, then verify every single one of the 6 siblings stays closed.
    let mark_grant = give(
        &mut v,
        Holder::person(rowan.person),
        None,
        &[Op::Mark.power()],
        Reach::Vault,
    );
    for sibling in ALL_OPS.into_iter().filter(|op| *op != Op::Mark) {
        let fx = prepare(
            &mut v,
            sibling,
            &format!("only-mark-grant-{}", sibling.verb()),
        );
        assert_closed(&mut v, rowan, &fx);
    }
    let fx_mark_g = prepare(&mut v, Op::Mark, "only-mark-grant-ok");
    assert_applied(
        &mut v,
        Some(rowan),
        &fx_mark_g,
        &[rowan_base, mark_grant.0],
        &mut recorded,
    );
    take_back(&mut v, mark_grant);

    // Open ONLY fold.mark via Setting K = true, then verify all 6 siblings stay closed.
    let mark_key = Op::Mark.key();
    set_key(&mut v, &mark_key, true);
    for sibling in ALL_OPS.into_iter().filter(|op| *op != Op::Mark) {
        let fx = prepare(
            &mut v,
            sibling,
            &format!("only-mark-setting-{}", sibling.verb()),
        );
        assert_closed(&mut v, rowan, &fx);
    }
    let fx_mark_s = prepare(&mut v, Op::Mark, "only-mark-setting-ok");
    assert_applied(
        &mut v,
        Some(rowan),
        &fx_mark_s,
        &[rowan_base, owner_open_setting_basis(&mark_key)],
        &mut recorded,
    );
    set_key(&mut v, &mark_key, false);
    verify_stored_receipts(&mut v, &recorded);
}

fn check_sealed_spans_and_pack_routes() {
    let mut v = open_vault(None, true);
    let place = shared_place();
    let kestrel = v.let_in("Kestrel", None);
    let kestrel_base = give_ordinary(&mut v, kestrel, false);
    let mut recorded = Vec::new();

    // Open mark, compact, packet.put, and idle.note for Kestrel via Named Grants.
    let g_mark = give(
        &mut v,
        Holder::person(kestrel.person),
        None,
        &[Op::Mark.power()],
        Reach::Vault,
    );
    let g_compact = give(
        &mut v,
        Holder::person(kestrel.person),
        None,
        &[Op::Compact.power()],
        Reach::Vault,
    );
    let g_packet = give(
        &mut v,
        Holder::person(kestrel.person),
        None,
        &[Op::PacketPut.power()],
        Reach::Vault,
    );
    let g_idle = give(
        &mut v,
        Holder::person(kestrel.person),
        None,
        &[Op::IdleNote.power()],
        Reach::Vault,
    );
    let _ = (g_mark, g_packet);

    // Sealed span visible to Kestrel (Kestrel's own SEALED record) -> fold.span_sealed on mark, compact, packet.put.
    let sealed_run = run_id("sealed-own");
    let pub_turn = put_turn(&mut v, None, "public turn", place, level::PUBLIC);
    let own_sealed = put_turn(
        &mut v,
        Some(&kestrel),
        "sealed secret",
        place,
        level::SEALED,
    );
    let turns = vec![
        pub_turn.clone(),
        own_sealed.clone(),
        put_turn(&mut v, None, "tail", place, level::PUBLIC),
    ];
    let before_sealed = run_rows(&mut v, sealed_run);

    let mark_sealed = v.call_as(
        &kestrel.key,
        verbs::MARK,
        &MarkArgs {
            run: sealed_run,
            turns: turns.clone(),
            from: 0,
            through: 1,
            kind: None,
            note: Some("note over sealed".into()),
            step: 2,
        },
        place,
    );
    assert!(
        matches!(&mark_sealed, CallAnswer::Refused { refusal, .. } if refusal.word == words::SPAN_SEALED),
        "opened mark must still refuse SEALED span: {mark_sealed:?}"
    );

    let compact_sealed = v.call_as(
        &kestrel.key,
        verbs::COMPACT,
        &CompactArgs {
            run: sealed_run,
            turns: turns.clone(),
            note: Some("compact note over sealed".into()),
        },
        place,
    );
    assert!(
        matches!(&compact_sealed, CallAnswer::Refused { refusal, .. } if refusal.word == words::SPAN_SEALED),
        "opened compact must still refuse SEALED span: {compact_sealed:?}"
    );

    let packet_sealed = v.call_as(
        &kestrel.key,
        verbs::PACKET_PUT,
        &PacketArgs {
            run: sealed_run,
            text: "packet over sealed".into(),
            read: vec![pub_turn.clone(), own_sealed],
        },
        place,
    );
    assert!(
        matches!(&packet_sealed, CallAnswer::Refused { refusal, .. } if refusal.word == words::SPAN_SEALED),
        "opened packet.put must still refuse SEALED span: {packet_sealed:?}"
    );
    assert_eq!(run_rows(&mut v, sealed_run), before_sealed);

    // Owner's SEALED record (not shown to Kestrel) -> opened packet.put is refused and writes nothing.
    let owner_sealed = put_turn(&mut v, None, "owner sealed", place, level::SEALED);
    let hidden_packet = v.call_as(
        &kestrel.key,
        verbs::PACKET_PUT,
        &PacketArgs {
            run: sealed_run,
            text: "packet over hidden sealed".into(),
            read: vec![pub_turn, owner_sealed],
        },
        place,
    );
    assert!(
        matches!(hidden_packet, CallAnswer::Refused { .. }),
        "opened packet.put over hidden SEALED turn must refuse: {hidden_packet:?}"
    );
    assert_eq!(run_rows(&mut v, sealed_run), before_sealed);

    // Pack's own owed work (`fold.write`) still executes as HolderKind::Pack after opened `fold.compact`.
    let fx_compact = prepare(&mut v, Op::Compact, "pack-work-route");
    assert_applied(
        &mut v,
        Some(kestrel),
        &fx_compact,
        &[kestrel_base, g_compact.0],
        &mut recorded,
    );
    let work_receipts = v.ticks(6);
    assert!(
        work_receipts
            .iter()
            .any(|r| r.verb == verbs::WRITE && r.actor.kind == HolderKind::Pack),
        "fold.write must run as the pack's own owed work: {work_receipts:?}"
    );

    // Pack's own armed job (`fold.idle.check`) still fires as HolderKind::Pack after opened `fold.idle.note`.
    let fx_idle = prepare(&mut v, Op::IdleNote, "pack-job-route");
    assert_applied(
        &mut v,
        Some(kestrel),
        &fx_idle,
        &[kestrel_base, g_idle.0],
        &mut recorded,
    );
    v.machine.later(250_000);
    let report = v.host().tick(TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        report
            .receipts
            .iter()
            .any(|r| r.verb == verbs::IDLE_CHECK && r.actor.kind == HolderKind::Pack),
        "fold.idle.check must fire as the pack's own armed job: {:?}",
        report.receipts
    );
    verify_stored_receipts(&mut v, &recorded);
}

fn check_agent_eligibility_and_hold() {
    let mut v = open_vault(None, false);
    let agent = v.let_in_agent("Tamsin", None);
    let agent_base = give_ordinary(&mut v, agent, false);

    // Named Grant for agent: agent's write is held for a person's yes; Owner confirms -> applies on ticks.
    let agent_grant = give(
        &mut v,
        Holder::person(agent.person),
        None,
        &[Op::Mark.power()],
        Reach::Vault,
    );
    let fx_grant = prepare(&mut v, Op::Mark, "agent-named");
    let answer = v.call(
        Some(agent.key),
        verbs::MARK,
        frame_bytes(fx_grant.args.clone()),
        shared_place(),
    );
    let CallAnswer::Held { held, receipt } = answer else {
        panic!("expected agent write to be held for a person's yes, got {answer:?}");
    };
    assert_eq!(receipt.verb, verbs::MARK);
    assert_eq!(receipt.end, ReceiptEnd::Held);
    assert_eq!(receipt.actor, Holder::person(agent.person));
    assert!(!v.open_asks().is_empty());
    v.answer_the_ask_of(held);
    let receipts = v.ticks(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied),
        "held agent write must apply after Owner confirmation: {receipts:?}"
    );
    let mut recorded = vec![ExpectedReceipt {
        call: receipt.call,
        verb: verbs::MARK,
        actor: Holder::person(agent.person),
        under: vec![agent_base, agent_grant.0],
    }];
    assert_eq!(count_run_table(&mut v, fx_grant.run, &kinds::PENDING), 1);

    // Revoke Grant -> agent's write closes after confirmation (not applied, run rows unchanged).
    take_back(&mut v, agent_grant);
    let fx_closed = prepare(&mut v, Op::Mark, "agent-closed");
    let before_closed = run_rows(&mut v, fx_closed.run);
    let closed_answer = v.call(
        Some(agent.key),
        verbs::MARK,
        frame_bytes(fx_closed.args.clone()),
        shared_place(),
    );
    match closed_answer {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, words::NOT_YOUR_RUN);
        }
        CallAnswer::Held { held, .. } => {
            v.answer_the_ask_of(held);
            let (_, refused_list) = v.confirm_every_open_ask();
            assert!(
                refused_list.iter().any(|r| r.word == words::NOT_YOUR_RUN),
                "expected fold.not_your_run after confirm: {refused_list:?}"
            );
        }
        other => panic!("unexpected closed agent answer: {other:?}"),
    }
    assert_eq!(run_rows(&mut v, fx_closed.run), before_closed);

    // Setting K = true for agent: held, confirmed by Owner -> applies with Setting basis.
    let mark_key = Op::Mark.key();
    set_key(&mut v, &mark_key, true);
    let fx_setting = prepare(&mut v, Op::Mark, "agent-setting");
    let answer = v.call(
        Some(agent.key),
        verbs::MARK,
        frame_bytes(fx_setting.args.clone()),
        shared_place(),
    );
    let CallAnswer::Held { held, receipt } = answer else {
        panic!("expected agent Setting-opened write to be held, got {answer:?}");
    };
    assert_eq!(receipt.end, ReceiptEnd::Held);
    v.answer_the_ask_of(held);
    let receipts = v.ticks(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied),
        "held agent Setting-opened write must apply: {receipts:?}"
    );
    recorded.push(ExpectedReceipt {
        call: receipt.call,
        verb: verbs::MARK,
        actor: Holder::person(agent.person),
        under: vec![agent_base, owner_open_setting_basis(&mark_key)],
    });
    assert_eq!(count_run_table(&mut v, fx_setting.run, &kinds::PENDING), 1);
    set_key(&mut v, &mark_key, false);
    verify_stored_receipts(&mut v, &recorded);
}

#[test]
fn owner_key_fold() {
    check_declaration();
    for op in ALL_OPS {
        run_matrix_for(op);
    }
    check_mark_sibling_separation_all_six();
    check_sealed_spans_and_pack_routes();
    check_agent_eligibility_and_hold();
}
