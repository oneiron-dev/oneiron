//! A device can receive pins at binding. Later offers cannot retroactively change its identity.
use super::policy_line::{dual_act, policy_act, policy_tables, root_pinned};
use super::*;
use core_secret::policy::Policy;

pub(super) fn own_pins(a: &mut StartA, m: &TestMachine, key: &KeyHandle) -> SignedAct {
    let pins =
        core_vault::signer_pinned(&a.s.ks, key, a.vault).expect("the key's post-quantum keys");
    a.s.next(
        m,
        key,
        a.vault,
        core_vault::part::KIND_SIGNER_PINNED,
        bytes(&pins),
    )
}

pub(super) fn offered(a: &StartA, key: &KeyHandle) -> Vec<u8> {
    let pinned =
        core_vault::signer_pinned(&a.s.ks, key, a.vault).expect("the key's post-quantum keys");
    bytes(&core_vault::part::PinOffered {
        pinned,
        key: a.s.ks.public(key).expect("a key of this test"),
    })
}

pub(super) fn raise() -> Policy {
    Policy {
        signed_as: 2,
        ..Policy::default_of_the_build().next_revision()
    }
}

fn verdict_of(m: &TestMachine, act: &SignedAct) -> Option<Verdict> {
    log::verdict(&m.view(), &act.id())
}

pub(super) fn raised_by_the_pinned_root() -> (TestMachine, StartA, SignedAct) {
    let (mut m, mut a) = rooted(&policy_tables());
    root_pinned(&mut a, &mut m);
    let root = a.owner;
    let raised = dual_act(&mut a, &root, &raise(), &[], log::heads(&m.view()));
    assert_eq!(
        m.take(&raised),
        FoldOutcome::Counted,
        "the pinned root, the one Owner's key, raises the line"
    );

    (m, a, raised)
}

#[test]
fn a_pin_the_binding_did_not_build_on_counts_for_nothing_in_both_orders() {
    in_both_orders_of(|| {
        let (mut m, mut a) = rooted(&policy_tables());
        let mut base = a.acts.clone();
        let (key, key_pub, enrol) = enrolment(&mut a, first_person());
        let enrol = as_the_kit(&mut a, KIND_KEY_ENROLLED, enrol, log::heads(&m.view()));
        assert_eq!(
            m.take(&enrol),
            FoldOutcome::Counted,
            "the kit enrols a key that offered no pins"
        );
        base.push(enrol.clone());
        let forged = own_pins(&mut a, &m, &key);
        a.s.seq.insert(key_pub, 0);
        let genuine = policy_act(
            &mut a,
            &key,
            &Policy::default_of_the_build().next_revision(),
            &[],
            vec![enrol.id()],
        );
        for late in [[&forged, &genuine], [&genuine, &forged]] {
            let mut m = TestMachine::new(&policy_tables(), false);
            m.take_all(&base);

            m.take(late[0]);
            let reused = fold_one(&m.read(), late[1])
                .err()
                .expect("the second number 1 must fail");
            assert_eq!(reused.word, core_vault::words::SEQUENCE_REUSED);
            assert!(
                m.folded.vault.pins_of(&key_pub).is_none(),
                "no pin the binding did not build on stands"
            );
            assert_ne!(
                verdict_of(&m, &forged),
                Some(Verdict::Counted),
                "the forged pin counts in no order"
            );
        }
        (forged.id(), genuine.id())
    });

    let (mut m, mut a, _) = raised_by_the_pinned_root();

    let (fresh, _) = a.kit().pinned_device(&mut a, &mut m, first_person());
    let again = own_pins(&mut a, &m, &fresh);
    m.take(&again);
    assert_eq!(
        verdict_of(&m, &again),
        Some(Verdict::CountsForNothing(
            core_vault::words::SIGNER_ALREADY_PINNED
        ))
    );
}

#[test]
fn a_lost_root_device_does_not_lock_the_owner_out_of_the_policy() {
    let (mut m, mut a, raised) = raised_by_the_pinned_root();

    let (new_device, _) = a.kit().pinned_device(&mut a, &mut m, first_person());
    let act = dual_act(
        &mut a,
        &new_device,
        &raise().next_revision(),
        &[raised.id()],
        log::heads(&m.view()),
    );
    m.take(&act);
    assert_eq!(
        verdict_of(&m, &act),
        Some(Verdict::Counted),
        "the Owner states the policy at line 2 without the root"
    );
}

#[test]
fn a_pin_proved_by_another_key_counts_for_nothing() {
    let mut m = TestMachine::new(&policy_tables(), false);
    let mut a = rooted_chain(&m, RootedBy::OurHost);
    assert_eq!(m.take_all(&a.acts), vec![FoldOutcome::Counted; 3]);
    let (device, _) = a.enrol(&mut m, first_person());
    let host = a.owner;
    let others =
        core_vault::signer_pinned(&a.s.ks, &host, a.vault).expect("the host's keys and its proof");
    let forged = a.s.next(
        &m,
        &device,
        a.vault,
        core_vault::part::KIND_SIGNER_PINNED,
        bytes(&others),
    );
    m.take(&forged);
    assert_eq!(
        verdict_of(&m, &forged),
        Some(Verdict::CountsForNothing(core_vault::words::BAD_SIGNATURE))
    );
    assert!(
        m.folded
            .vault
            .pins_of(&a.s.ks.public(&device).expect("a key of this test"))
            .is_none(),
        "the device holds no pins"
    );
}
