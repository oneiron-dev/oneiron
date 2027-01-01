use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{CompiledBody, Declaration};
use pack_context_folding::forms::{
    CompactArgs, CompactAsked, FoldKind, FoldList, FoldedTurn, ListArgs, MarkArgs, Marked,
    StubArgs, Window, WindowArgs, WindowWithPlan,
};
use pack_context_folding::{body, declaration, verbs};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("fold.real_vault_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}
pub fn run() -> Id {
    Id::of(TEST, &[b"run"])
}

pub fn vault() -> Vault {
    open(Build::default(), declaration(), body())
}

pub fn open(
    build: Build,
    fold: Declaration,
    body: impl CompiledBody + Send + Sync + 'static,
) -> Vault {
    let build = build
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
        .with_pack(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .with_pack(fold, body);
    crate::support::installed(build)
}

pub fn turn_at(v: &mut Vault, text: &str, place: Place, level: u8) -> RowKey {
    let input = PutRecordInput {
        kind: proofs_test_client::kinds::NOTE,
        level,
        ..crate::memory::record_input("", text)
    };
    v.owner_at(PUT_RECORD, &input, place)
}

pub fn log(v: &mut Vault, texts: &[&str], place: Place) -> Vec<RowKey> {
    texts
        .iter()
        .map(|s| turn_at(v, s, place, level::PUBLIC))
        .collect()
}

pub fn mark(turns: &[RowKey], turn: u64, kind: Option<FoldKind>, note: &str) -> MarkArgs {
    MarkArgs {
        run: run(),
        turns: turns.to_vec(),
        from: turn,
        through: turn,
        kind,
        note: Some(note.into()),
        step: turns.len() as u64 - 1,
        fence_generation: None,
    }
}

pub fn stub(v: &mut Vault, args: MarkArgs) -> StubArgs {
    let marked: Marked = v.owner(verbs::MARK, &args, home());
    let turn = args.from;
    StubArgs {
        run: args.run,
        fold: marked.fold,
        turns: args.turns,
        outputs: vec![FoldedTurn {
            turn,
            handles: vec![format!("output:{turn}")],
            ids: vec![format!("id-{turn}")],
        }],
        fence_generation: None,
    }
}

pub fn list(v: &mut Vault, run: Id) -> FoldList {
    v.owner(verbs::LIST, &ListArgs { run }, home())
}

pub fn entities(v: &mut Vault, kind: Name) -> usize {
    v.rows_and_reopen()
        .iter()
        .filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == kind)
        .count()
}

pub fn window_args(turns: Vec<RowKey>, step: u64) -> WindowArgs {
    WindowArgs {
        run: run(),
        turns,
        step,
        used_tokens: 10,
        window_tokens: 1000,
    }
}

pub fn window(v: &mut Vault, turns: &[RowKey], step: u64) -> WindowWithPlan {
    let args = window_args(turns.to_vec(), step);
    let (bytes, _) =
        proofs_host::done(v.owner_answer(verbs::WINDOW, &args, home()), &verbs::WINDOW);
    let full: WindowWithPlan = proofs_host::decode(&bytes);
    let legacy: Window = proofs_host::decode(&bytes);
    assert_eq!(legacy, full.window);
    assert!(bytes.starts_with(&proofs_host::models::encode(&legacy)));
    assert_eq!(proofs_host::models::encode(&full), bytes);
    full
}

pub fn compact(v: &mut Vault, run: Id, turns: &[RowKey], note: Option<&str>) {
    let args = CompactArgs {
        run,
        turns: turns.to_vec(),
        note: note.map(String::from),
        fence_generation: None,
    };
    let _: CompactAsked = v.owner(verbs::COMPACT, &args, home());
}
