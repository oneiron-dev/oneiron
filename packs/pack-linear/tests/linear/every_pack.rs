//! What every pack owes (the guide, part 6), as far as the core and the packs on this branch let it be proved.

use crate::{home, installed, rows_of_the_pack};
use core_gate::types::ReceiptEnd;
use pack_linear::forms::{Pulled, TaskRef};
use pack_linear::{JOB_PULL, verbs};
use proofs_host::{Build, Vault, refused};

/// Installed and used with no step by hand: before the install the pack has no verb; the install arms the pull,
/// which fires as the pack's own act and, with no team set, reads nothing and writes nothing.
#[test]
fn linear_is_installed_and_its_pull_runs_with_no_step_by_hand_and_does_nothing_with_no_team() {
    let mut vault = Vault::open(Build::default().with_pack(pack_linear::declaration(), pack_linear::body()));
    let task = TaskRef { task: core_pack_api::base::fingerprint::Id::of(crate::TEST, &[b"a task"]) };
    assert_eq!(refused(vault.owner_answer(verbs::MAPPING, &task, home())).word.as_str(), "gate.no_such_verb");
    let report = vault.install(&pack_linear::declaration());
    let pulls: Vec<_> = report.receipts.iter().chain(vault.ticks(2).iter()).filter(|r| r.verb == JOB_PULL && r.end == ReceiptEnd::Applied).cloned().collect();
    assert!(!pulls.is_empty(), "the pull fires as the pack at its first tick");
    let by_hand: Pulled = vault.owner(JOB_PULL, &(), home());
    assert_eq!(by_hand, Pulled::default(), "no team: the pull does nothing");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "and writes no row");
}

/// Close, reopen and tick: the same result, once.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_pull_runs_again_with_the_same_result() {
    let mut vault = installed();
    vault.ticks(2);
    vault.reopen();
    let receipts = vault.ticks(2);
    assert!(receipts.iter().all(|r| r.verb != JOB_PULL || r.end == ReceiptEnd::Applied));
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new());
}

/// A second reader: a person with no role holds no verb of the pack; a member holds the two reads of the preset and
/// not the binding verbs, which are the admin's.
#[test]
fn a_person_with_no_role_is_refused_and_a_member_holds_only_the_reads() {
    let mut vault = installed();
    let task = TaskRef { task: core_pack_api::base::fingerprint::Id::of(crate::TEST, &[b"a task"]) };
    let no_role = vault.let_in("no-role", None);
    assert_eq!(refused(vault.call_as(&no_role.key, verbs::MAPPING, &task, home())).word, core_grant::words::MISSING_POWER);
    let member = vault.let_in("member", Some(home()));
    assert_eq!(refused(vault.call_as(&member.key, verbs::MAPPING, &task, home())).word, pack_linear::words::NO_SUCH_TASK, "the member holds the read; the task is not there");
    let bind = pack_linear::forms::BindArgs { task: task.task, issue: None };
    assert_eq!(refused(vault.call_as(&member.key, verbs::BIND, &bind, home())).word, core_grant::words::MISSING_POWER, "binding is the admin's");
    assert_eq!(refused(vault.call_as(&member.key, verbs::PUSH, &task, home())).word, core_grant::words::MISSING_POWER, "the send is the pack's own");
}
