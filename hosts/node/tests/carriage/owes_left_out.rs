//! What a hand-over of changes only left out is owed to the other machine and goes again with no restart
//! (tools/m3/replica_owes_left_out.sh runs this test and reads its lines).

use super::*;
use core_pack::verbs::{ACCEPT_UPGRADE, INSTALL};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, Shape, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, Undo, VerbDecl, Version,
};

const FILE: Name = Name::new("hostowes.file");
const LOCAL: Name = Name::new("hostowes.local");
const KEEP: Name = Name::new("hostowes.keep");
const NOTE: Name = Name::new("hostowes.note");

/// `keep` keeps a row that uses the large bytes it is handed; `note` a row of a kind that stays on one machine at version 1
/// and travels at version 2.
fn declaration(version: u32) -> Declaration {
    let mut d = Declaration::new(Name::new("hostowes"), Version::new(version, 0, 0));
    d.body = BodyForm::Compiled;
    let local = KindDecl::new(LOCAL, LOCAL, Shape::Table);
    let local = if version == 1 {
        local.stays_on_one_machine("until the upgrade")
    } else {
        local
    };
    d.kinds = vec![KindDecl::new(FILE, FILE, Shape::Table), local];
    d.effects = vec![EffectDecl {
        name: KEEP,
        guarded: false,
    }];
    let form = Name::new("hostowes.form");
    d.verbs = [KEEP, NOTE]
        .map(|verb| {
            VerbDecl::write(
                verb,
                form.clone(),
                form.clone(),
                REVERSIBLE_WORK,
                Undo::OneWay,
                &[KEEP],
            )
        })
        .into();
    d.grant_asked.powers = [core_pack_api::decls::grant::powers::WORK, KEEP, NOTE].into();
    d
}

struct Keeper;

impl CompiledBody for Keeper {
    fn pin(&self) -> Pin {
        declaration(1).pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let table = if *name == NOTE { LOCAL } else { FILE };
        let key = RowKey::new(table.clone(), args[..8].to_vec());
        let mut batch = Batch::new().put(Draft::of(
            key.clone(),
            table,
            cx.place,
            &(args.len() as u64),
        ));
        if *name == KEEP {
            batch = batch.use_blob(key, core.stage_blob(&args)?);
        }
        Ok(Answer {
            batch,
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
        Ok(Vec::new())
    }
}

/// Commits, each handed over, until the hand-overs are of changes only again: those on the way.
fn until_steady(two: &mut Two) -> Vec<Pass> {
    let mut passes = Vec::new();
    for nth in 0..4 {
        two.write(&format!("a commit after it {nth}"));
        passes.extend(two.settle(4).0);
    }
    two.write("a steady commit");
    let steady = two.hand_over();
    assert!(
        steady.len() == 1 && only_changes(&steady) && steady[0].looked() < 60,
        "{steady:?}"
    );
    passes
}

/// The rows of `table` in the whole pass to the second machine.
fn rows_of(two: &Two, table: &Name) -> usize {
    let units = two
        .owners
        .gate()
        .units_for(two.b_id(), two.times())
        .into_iter();
    let of_table = |unit: &Vec<u8>| matches!(core_replica::decode(unit), Ok(Unit::Row(sent)) if sent.key.table == *table);
    units.filter(of_table).count()
}

/// A row whose large bytes could not be read at its commit, a unit the other machine refused, and the old rows of a kind
/// that starts to travel: each goes with the commits that follow, which then hand over changes only again.
#[test]
fn what_a_hand_over_of_changes_left_out_goes_again_with_no_restart() {
    // Linked, the pack's kinds are the program's; else they are the catalogue's, which an upgrade moves with no restart.
    let two_with = |linked: bool| {
        let compiled = if linked {
            vec![declaration(1)]
        } else {
            Vec::new()
        };
        let mut two = Two::paired(|opening| Opening {
            compiled: compiled.clone(),
            bodies: vec![Arc::new(Keeper)],
            ..opening
        });
        two.act(INSTALL, declaration(1).encode(), false);
        two.rest();
        two
    };
    let mut two = two_with(true);
    let scan = vec![7; 3_000];
    two.act(KEEP, scan.clone(), false);
    let blob = two
        .a
        .data()
        .join("blobs")
        .join(BlobHash::of(&scan).to_hex());
    std::fs::rename(&blob, blob.with_extension("away")).unwrap();
    assert!(only_changes(&two.settle(4).0));
    std::fs::rename(blob.with_extension("away"), &blob).unwrap();
    assert!(whole_because(&until_steady(&mut two), "left rows out"));
    assert_eq!(rows_of(&two, &FILE), 1);
    let marker = "a record spoiled on the way";
    two.line.wire().spoil = Some(marker.into());
    two.write(marker);
    let (mut passes, refused) = two.settle(3);
    assert!(refused > 0);
    passes.extend(until_steady(&mut two));
    assert!(whole_because(&passes, "refused units"), "{passes:?}");
    two.rest();
    let units = b_equals_the_full_pass(two);

    let mut two = two_with(false);
    two.act(NOTE, b"a note of before the upgrade".to_vec(), false);
    two.settle(4);
    assert_eq!(rows_of(&two, &LOCAL), 0);
    two.act(ACCEPT_UPGRADE, declaration(2).encode(), false);
    assert!(whole_because(
        &until_steady(&mut two),
        "kind started to travel"
    ));
    assert_eq!(rows_of(&two, &LOCAL), 1);
    two.rest();
    println!(
        "steady: after each case; the second machine holds all {units} and {} units",
        b_equals_the_full_pass(two)
    );
}
