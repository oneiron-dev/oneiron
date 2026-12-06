//! Need CORR-MADE-WITH on two machines of one vault: a row written in a try on one machine, whose receipt that
//! machine signed with its pinned keys (format 2), is read on the other machine through the door
//! `CoreCalls::made_with_of_version`, which names the model the signed receipt names.

use super::bench::*;
use super::item_04_machines::bench_b::*;
use crate::commit::{ReceiptJudged, every_receipt, receipt_verdict};
use crate::open::{Start, StoreAt};
use crate::tick::made_with_tests::model_reads::{MADE_WITH_OF, ReadingForger, ReadingScribe, reading_forger, reading_scribe};
use crate::tick::TickBudget;
use core_base::register::Name;
use core_grant::Reach;
use core_machine::ResidenceLevel;
use core_rows::act::MadeWith;
use core_rows::store::{RowKey, View};
use core_secret::{DualSuite, Keystore, SignatureVerdict};
use std::sync::Arc;

fn with_reading_packs(a: &mut crate::open::OpenArgs) {
    a.compiled = vec![reading_forger(), reading_scribe()];
    a.bodies = vec![Arc::new(ReadingForger), Arc::new(ReadingScribe)];
}

#[test]
fn corr_made_with_a_row_written_and_signed_on_another_machine_names_its_model_here() {
    let f = Folders::new();
    let mut a = opened(open_with(&f, Start::OwnersKey, at(1_000), with_reading_packs));
    let folders = Folders::new();
    let ks = Keystore::open(&folders.keys()).expect("the joining machine's keystore");
    let mut join_args = args(StoreAt::Folder(folders.store()), ks, Start::Joining, at(2_900));
    with_reading_packs(&mut join_args);
    let mut b = Joined { gate: opened(crate::Gate::open(join_args)), folders };
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    in_step(&mut a, &mut b.gate, 3_200);
    let me = owner(&a);
    for (n, pack) in [reading_forger(), reading_scribe()].into_iter().enumerate() {
        done(call_raw(&mut a, me, &format!("install {}", pack.name), "pack.install", pack.encode(), vault_place(), at(3_300 + n as u64)));
    }
    a.tick(at(3_400), TickBudget::default());
    a.state_this_machines_keys(at(3_450)).unwrap_or_else(|r| panic!("A states its keys: {r}"));
    b.gate.state_this_machines_keys(at(3_460)).unwrap_or_else(|r| panic!("B states its keys: {r}"));
    in_step(&mut a, &mut b.gate, 3_500);
    b.gate.tick(at(3_600), TickBudget::default());

    // On A: the offer names model A, and a turn writes the note `far` after asking it.
    done(call(&mut a, me, "offer a", "model.offer_moves", &("stand-in/a@1".to_string(), None::<String>), home(), at(4_000)));
    done(call(&mut a, me, "order far", "model.order", &("far".to_string(), "ask note:far".to_string()), home(), at(4_100)));
    a.tick(at(4_200), TickBudget::default());
    // B reads by its own machine's word, under a Grant of the Owner's that names the read.
    let read = core_grant::fold::Give { holder: core_decls::grant::Holder::machine(m.0), role: None, powers: [MADE_WITH_OF].into_iter().collect(), reach: Reach::Vault, kind: core_grant::GrantKind::Ordinary, line_maxima: Default::default(), widens: None };
    done(call(&mut a, me, "give b the read", "grant.give", &read, vault_place(), at(4_250)));
    in_step(&mut a, &mut b.gate, 4_300);

    let note = RowKey::new(Name::new("model.note"), b"far".to_vec());
    let stored = b.gate.store.snapshot().get(&note).expect("the note reached B");
    let view = b.gate.store.snapshot();
    let receipt = every_receipt(&view).into_iter().find(|r| r.id.0 == stored.stamp.basis).expect("the writer's receipt reached B");
    assert_eq!(receipt.machine, a.machine, "the note was written on A");
    assert_eq!(receipt_verdict(&view, &b.gate.folded, &receipt), ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87)), "signed on A in format 2, judged on B");
    let by_b = owner(&b.gate);
    let (output, _) = done(call(&mut b.gate, by_b, "read far on b", MADE_WITH_OF.as_str(), &("far".to_string(), stored.version()), home(), at(4_400)));
    let said: Option<MadeWith> = core_rows::form::decode(&output).expect("the door's answer reads");
    assert_eq!(said, Some(MadeWith { model: "stand-in/a@1".to_string(), answered: None, kit: None }));
}
