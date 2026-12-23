//! The commit of a read beside whose receipt a row stands (rows read-receipts-reach-disk-as-one-group and
//! plain-reads-leave-no-signed-receipt): a hook's note lets it wait for the disk, where it goes with the next record
//! that must be durable; a read that is recorded (`VerbDecl::logged_in`) is on the disk before its answer. The bench
//! of `bench`, on the journal in a folder: its last durable commit tells which wait.

use super::*;

const LEDGER: Name = Name::new("ledger");
const LOOK: Name = Name::new("ledger.look");
const GLANCE: Name = Name::new("ledger.glance");
const READ_LOG: Name = Name::new("ledger.read_log");
const FORM: Name = Name::new("ledger.form");

/// A pack with one read that is recorded, and one that its hook leaves a note on.
fn ledger() -> Declaration {
    let mut d = Declaration::new(LEDGER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(READ_LOG, READ_LOG, Shape::Table)];
    d.verbs = vec![
        VerbDecl::read(LOOK, FORM, FORM).logged_in(READ_LOG),
        VerbDecl::read(GLANCE, FORM, FORM),
    ];
    d.hooks = vec![core_pack_api::HookDecl {
        name: Name::new("ledger.noted"),
        at: core_pack_api::HookAt::Before(core_pack_api::VerbSelector {
            verbs: vec![core_pack_api::VerbPattern::Exact(GLANCE)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![core_pack_api::OutcomeKind::AddNote],
    }];
    d
}

/// The compiled body of `ledger`: its reads answer and write nothing, its hook leaves a note.
struct LedgerBody;

impl CompiledBody for LedgerBody {
    fn pin(&self) -> Pin {
        ledger().pin()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer {
            output: b"looked".to_vec(),
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::AddNote("glanced at".into())])
    }
}

#[test]
fn a_read_with_a_row_beside_its_receipt_keeps_it_and_waits_for_the_disk_only_with_a_hooks_note() {
    let dir = tempfile::tempdir().expect("a folder");
    let key = core_secret::FileKey::generate();
    let store = Store::open(dir.path(), key, "read group bench").expect("the journal opens");
    let mut gate = bench_on(store, Some((ledger(), Arc::new(LedgerBody))));
    let before = gate.seq();
    let what = || args_frame(&"what".to_string());

    let (_, first) = done(gate.call(req("glance one", GLANCE, what(), None), at(30)));
    let (_, second) = done(gate.call(req("glance two", GLANCE, what(), None), at(31)));
    assert_eq!(
        (gate.seq(), gate.durable_seq()),
        (before + 2, before),
        "both commits are published, neither is on the disk"
    );
    let kept: Vec<_> = receipts(&gate).into_iter().map(|r| r.id).collect();
    assert!(
        kept.contains(&first.id) && kept.contains(&second.id),
        "each read's receipt is in the vault at its answer"
    );
    assert!(
        gate.measure_for_receipt(&second.id).is_some(),
        "its measurement waits with it"
    );

    let write = req("write", NOTES_WRITE, text_frame("a note"), None);
    done(gate.call(write, at(32)));
    assert_eq!(
        (gate.seq(), gate.durable_seq()),
        (before + 3, before + 3),
        "the write takes the reads before it to the disk"
    );

    let (output, look) = done(gate.call(req("look", LOOK, what(), None), at(33)));
    assert_eq!(output, b"looked");
    assert_eq!(
        (gate.seq(), gate.durable_seq()),
        (before + 4, before + 4),
        "a read that is recorded is on the disk before its answer"
    );
    assert!(receipts(&gate).iter().any(|kept| kept.id == look.id));
}
