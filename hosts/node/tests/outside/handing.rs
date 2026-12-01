//! Where a lend's and a reveal's bytes go through the base host: to the sandbox and to the recipient the opener
//! handed in (`Opening::ports`), and nowhere else; with neither, the honest empty state refuses.

use super::*;
use core_gate::core_body::part_b::secret::{LendArgs, RevealArgs};
use core_rows::scope::Moment;
use core_rows::store::View;
use core_secret::LendRecord;
use core_secret::custody::{LendBasis, LendTarget, RevealBasis, TABLE_LEND, WORK_LEND_CLEANUP};
use core_secret::words::{NO_RECIPIENT, NO_SANDBOX};
use proofs_harness::recording::Taken;

fn made_up(what: &str) -> Id {
    Id::of(Purpose::new("test.host.handing"), &[what.as_bytes()])
}

fn lend(secret: SecretId) -> LendArgs<LendBasis> {
    LendArgs { secret, holder: made_up("the sandbox's holder"), target: LendTarget::Sandbox(made_up("the sandbox")), until: Moment(50_000), basis: LendBasis::OwnerYes(made_up("the Owner's yes")) }
}

fn reveal(secret: SecretId) -> RevealArgs<RevealBasis> {
    RevealArgs { secret, why: "the Owner reads it".into(), basis: RevealBasis::OwnerYes(made_up("the Owner's yes")) }
}

/// The lends of the closed vault, and the number of clean-ups still owed.
fn lends(m: &Machine) -> (Vec<LendRecord>, usize) {
    let store = m.closed_store();
    let lends = store.snapshot().scan(&TABLE_LEND, &[]).into_iter().filter_map(|(_, row)| row.read::<LendRecord>()).collect();
    (lends, store.markers(&WORK_LEND_CLEANUP).len())
}

/// The honest empty state of the base host: with no sandbox and no recipient handed in, a lend and a reveal are
/// refused with Secret's words, and no row says that a lend is open.
#[test]
fn a_lend_with_no_sandbox_and_a_reveal_with_no_recipient_are_refused_with_secrets_words() {
    let m = Machine::new();
    let mut host = open(m.opening());
    let secret = keep(&mut host);
    for (answer, word) in [(owner_answer_on_host(&mut host, "lend", "secret.lend", &lend(secret)), NO_SANDBOX), (owner_answer_on_host(&mut host, "reveal", "secret.reveal", &reveal(secret)), NO_RECIPIENT)] {
        let CallAnswer::Refused { refusal, .. } = answer else { panic!("refused: {answer:?}") };
        assert_eq!(refusal.word, word);
    }
    host.close();
    assert_eq!(lends(&m), (Vec::new(), 0));
}

/// The door of a lend: its bytes reach the sandbox the opener handed in and nothing else (not the call's answer, no
/// row); after its cutoff the lend ends, its clean-up is asked of the sandbox at each tick that has budget left
/// until the sandbox has seen it done, and then the lend's row says so and the marker is drained.
#[test]
fn a_lends_bytes_reach_the_sandbox_only_and_its_clean_up_is_seen_done_through_it() {
    let (m, sandbox) = (Machine::new(), Taken::default());
    let mut opening = m.opening();
    opening.ports.sandbox = Some(Box::new(sandbox.clone()));
    let mut host = open(opening);
    let secret = keep(&mut host);
    let (output, _) = owner_call(&mut host, "lend", "secret.lend", &lend(secret));
    assert_eq!(sandbox.bytes(), [ACCESS.to_vec()], "the bytes reach the sandbox");
    assert!(!holds(&output, ACCESS), "the call's answer holds no byte of them");
    tick(&m, &mut host, 60_000);
    tick(&m, &mut host, 60_001);
    let asked = sandbox.asked_about_cleanup();
    m.at(60_002);
    host.tick(TickBudget { max_steps: 0 });
    assert_eq!((asked, sandbox.asked_about_cleanup()), (1, 1), "asked by the tick after the one that ended the lend, and not by a tick whose budget is spent");
    host.close();
    let (ended, owed) = lends(&m);
    assert!(matches!(ended.as_slice(), [lend] if lend.cleanup_owed()) && owed == 1, "ended, its clean-up not yet seen: {ended:?}, {owed} owed");
    assert!(!m.a_stored_row_holds(ACCESS), "a row holds the login");

    let mut opening = m.opening();
    opening.ports.sandbox = Some(Box::new(sandbox.clone()));
    let mut host = open(opening);
    sandbox.see_cleanup_done();
    tick(&m, &mut host, 60_003);
    host.close();
    let (ended, owed) = lends(&m);
    assert!(matches!(ended.as_slice(), [lend] if lend.cleaned_up) && owed == 0, "seen done and drained: {ended:?}, {owed} owed");
    assert_eq!(sandbox.bytes().len(), 1, "handed over once");
}

/// The door of a reveal: its bytes reach the recipient the opener handed in and nothing else.
#[test]
fn a_reveals_bytes_reach_the_recipient_only() {
    let (m, recipient) = (Machine::new(), Taken::default());
    let mut opening = m.opening();
    opening.ports.reveal_recipient = Some(Box::new(recipient.clone()));
    let mut host = open(opening);
    let secret = keep(&mut host);
    let (output, _) = owner_call(&mut host, "reveal", "secret.reveal", &reveal(secret));
    assert_eq!(recipient.bytes(), [ACCESS.to_vec()], "the bytes reach the recipient");
    assert!(!holds(&output, ACCESS), "the call's answer holds no byte of them");
    host.close();
    assert!(!m.a_stored_row_holds(ACCESS), "a row holds the login");
}
