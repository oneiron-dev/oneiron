//! Piece 2: a row that names large bytes is on the second machine WITH its bytes after the two loops ran. The
//! joining machine's loop asks the machine that sent the row for the pieces through the path, the sender's loop
//! answers in its next turn, and the row lands with its bytes in the turn after.

use super::{Two, home, turns};
use core_base::register::{Name, Refusal};
use core_gate::types::{CallAnswer, CallId};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use host_node::Opening;
use std::sync::Arc;

const PACK: Name = Name::new("hostbytes");
const FILE: Name = Name::new("hostbytes.file");
const KEEP: Name = Name::new("hostbytes.keep");
const FORM: Name = Name::new("hostbytes.form");

/// A pack of one verb: it stages the bytes it is handed and keeps a row of its own table that uses them.
fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(FILE, FILE, Shape::Table)];
    d.grant_asked.powers.insert(core_pack_api::decls::grant::powers::WORK);
    d.grant_asked.powers.insert(KEEP);
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.verbs = vec![VerbDecl::write(KEEP, FORM, FORM, REVERSIBLE_WORK, Undo::ByVerb { verb: KEEP }, &[KEEP])];
    d
}

struct Keeper;

impl CompiledBody for Keeper {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(&self, _name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(Name::new("hostbytes.bad_input"), "no frame"))?;
        let hash = core.stage_blob(&frame.args)?;
        let key = RowKey::new(FILE, b"the scan".to_vec());
        let row = Draft::of(key.clone(), FILE, cx.place, &(hash, frame.args.len() as u64));
        Ok(Answer { batch: Batch::new().put(row).use_blob(key, hash), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[test]
fn a_row_that_names_large_bytes_is_on_the_second_machine_with_them_after_the_loops_ran() {
    let with_pack = |opening: Opening| Opening { compiled: vec![declaration()], bodies: vec![Arc::new(Keeper)], ..opening };
    let mut two = Two::paired(with_pack);
    two.rounds(4);
    let installed = two.owners.call_with_this_machines_key(CallId::of(&[b"install"]), Name::new("pack.install"), proofs_host::frame(declaration().encode()), core_vault::log::log_place());
    assert!(matches!(installed, Some(CallAnswer::Done { .. })), "the Owner's install is done: {installed:?}");
    two.a.later(100);
    turns(&mut two.owners, 2);
    two.give_b_a_full_copy();
    two.rounds(3);

    let scan: Vec<u8> = b"the scan of a page, carried by the two loops ".iter().copied().cycle().take(3_000).collect();
    two.a.later(100);
    let input = ActInput { args: scan.clone(), ..ActInput::default() };
    let kept = two.owners.call_with_this_machines_key(CallId::of(&[b"keep the scan"]), KEEP, input.encode(), home()).expect("the Owner's machine");
    assert!(matches!(kept, CallAnswer::Done { .. }), "the Owner keeps the scan: {kept:?}");
    let (mut waited, mut took) = (0, 0);
    for _ in 0..4 {
        turns(&mut two.owners, 1);
        for (_, report) in turns(&mut two.joining, 1).iter().flat_map(|turn| &turn.received) {
            assert!(report.refused.is_empty(), "nothing is refused: {report:?}");
            (waited, took) = (waited + report.waiting, took + report.taken);
        }
    }
    assert!(waited > 0 && took > 0, "the row waited for the piece its loop asked for, then was taken in: waited {waited}, took {took}");

    two.joining.close();
    let stretch = two.b.closed_store().blob_range(&BlobHash::of(&scan), ByteRange { from: 100, len: 64 }).expect("the Store reads");
    assert_eq!(stretch.as_deref(), Some(&scan[100..164]), "the scan's bytes are on the second machine");
}
