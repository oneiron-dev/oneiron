//! The parts of the brief's section 6 that can pass on the core as it is, through the base host and the real Gate.
//! Each test is named as what it proves; a sentence that needs more is NOT PASSED in `NOTES.md`, with its need.

use crate::harness::*;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::grant::roles::ADMIN;
use pack_training_share::declaration::defaults::LOOK_MS;
use pack_training_share::forms::{Assembled, BatchRef, Status};
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::decls::setting::Value;
use pack_training_share::{keys, verbs, words};

/// Sentence 9, the loss "a secret leaving": with `share.on` off the job runs and nothing is assembled; an Admin who
/// holds the core's `setting.set` (given by the Owner's own act) and no Grant of his that names `share.on` is refused
/// by the risky mark; the Owner turns it on. (A batch in preview retired AT the switch, not at the next tick, is NOT
/// DONE: see NOTES.md.)
#[test]
fn with_share_on_off_nothing_is_assembled_an_admin_cannot_turn_it_on_and_the_owner_can() {
    let mut vault = vault();
    let report = vault.tick_after(LOOK_MS);
    assert_eq!(job_words(&report), vec![None], "the job ran and said no receipt word of a share: {report:?}");
    let off: Assembled = vault.owner(verbs::ASSEMBLE, &(), home());
    assert_eq!((off.batch, off.word), (None, words::OFF), "off: nothing is assembled");
    assert_eq!(pack_rows(&mut vault), 0);
    let admin = vault.let_in("admin-2", Some(home()));
    vault.give(Holder::person(admin.person), Some(ADMIN), &[setting_verbs::SET], Reach::Vault);
    let refusal = refused(vault.set_signed(Some(admin.key), keys::ON, Value::Bool(true)));
    assert_eq!(refusal.word, core_pack_api::base::register::Name::new("setting.risky_needs_owner"), "{refusal:?}");
    let status: Status = vault.owner(verbs::STATUS, &(), home());
    assert!(!status.on, "the Admin's change did not land");
    owner_turns_it_on(&mut vault);
    let status: Status = vault.owner(verbs::STATUS, &(), home());
    assert!(status.on && status.line.is_some(), "the Owner can");
    let owner = vault.owner_person();
    assert_eq!(status.set_by, vec![Holder::person(owner)], "the status names the Owner who set it, not the admin");
    let on: Assembled = vault.owner(verbs::ASSEMBLE, &(), home());
    assert_ne!(on.word, words::OFF, "the job's act reads the value the Owner set");
}

/// Sentence 8, its first half: with `share.on` on and no filter there (the pack `model` is not installed), the job
/// runs, assembles nothing, and its receipt ends in `share.withheld_no_filter` (`Answer::ending_in`).
#[test]
fn with_no_filter_there_nothing_is_assembled() {
    let mut vault = vault();
    owner_turns_it_on(&mut vault);
    let report = vault.tick_after(LOOK_MS);
    assert_eq!(job_words(&report), vec![Some(words::WITHHELD_NO_FILTER)], "{report:?}");
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let withheld: Assembled = vault.owner(verbs::ASSEMBLE, &(), home());
    assert_eq!((withheld.batch, withheld.word), (None, words::WITHHELD_NO_FILTER));
    assert_eq!(pack_rows(&mut vault), 0);
}

/// Sentence 6, its first half: a Member reads `share.status` and no batch, no removal and no piece. The Admin's
/// preview of a real batch waits for the pack `talk`.
#[test]
fn a_member_reads_share_status_and_no_batch_no_removal_and_no_piece() {
    let mut vault = vault();
    owner_turns_it_on(&mut vault);
    let member = vault.let_in("member-1", Some(home()));
    let status: Status = decode(&done(vault.call_as(&member.key, verbs::STATUS, &(), home()), &verbs::STATUS).0);
    assert_eq!(status.line.as_deref(), Some(pack_training_share::STATUS_LINE));
    let any = BatchRef { batch: core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("share.gate_test"), &[b"a batch"]) };
    for verb in [verbs::PREVIEW, verbs::DROP, verbs::SKIP, verbs::SEND, verbs::WITHDRAW] {
        let word = match verb.clone() {
            v if v == verbs::PREVIEW || v == verbs::SKIP || v == verbs::SEND => refused(vault.call_as(&member.key, v, &any, home())).word,
            v => refused(vault.call_as(&member.key, v, &(any.batch, Vec::<Vec<u8>>::new()), home())).word,
        };
        assert_eq!(word, core_grant::words::MISSING_POWER, "{verb}");
    }
    let admin_person = vault.let_in("admin-1", None);
    vault.give(Holder::person(admin_person.person), Some(ADMIN), &[], Reach::Vault);
    assert_eq!(refused(vault.call_as(&admin_person.key, verbs::PREVIEW, &any, home())).word, words::NO_SUCH_BATCH, "the Admin holds the preview; no batch stands");
}
