//! The hand-over's seal and open under the encryption policy the Gate hands in (the encryption switch's design,
//! version 2, part 8: "Secret seals to a public key only on `Settled`"; the revision is the object epoch).

use super::super::testing::*;
use super::*;
use core_secret::PolicyStanding;
use core_secret::policy::{Policy, Span};

/// No state of key records is handed: the recipient's receiving key stands in its signed profile alone.
const NO_RECORDS: CapsuleContext<'static> = CapsuleContext::between_machines(Protects::Payload);

/// The next revision of a policy that changes nothing: each class's written list read one revision on.
fn next(before: &Policy) -> Policy {
    let mut after = Policy { revision: before.revision + 1, closes: None, ..before.clone() };
    for class in &mut after.classes {
        class.read.push(Span { list: class.written.clone(), from: after.revision, to: after.revision });
    }
    after
}

/// A seal that must wait seals nothing and says so in Secret's word, on which the Gate parks the act; a settled
/// policy stamps its revision as the capsule's object epoch; the open reads the coverage of the policy handed in.
#[test]
fn the_hand_overs_seal_waits_for_the_policy_and_stamps_the_revision_in_force() {
    let mut next_home = Keystore::in_memory();
    let receives = next_home.receiving_key().expect("the next home's receiving key");
    let default = Policy::default_of_the_build();
    let standing_at = |standing| PolicyRead { value: default.to_value(), standing, restored_copy: false, heads: Vec::new() };
    let a_restored_copy = PolicyRead { restored_copy: true, ..PolicyRead::never_changed() };
    for waits in [standing_at(PolicyStanding::Pending), standing_at(PolicyStanding::Held), standing_at(PolicyStanding::Conflict), standing_at(PolicyStanding::Unreadable), a_restored_copy] {
        assert_eq!(word(seal_under(&waits, &NO_RECORDS, &receives, b"this hand-over", b"the image")), core_secret::words::SEAL_WAITS_FOR_POLICY, "{waits:?}");
    }
    let never_changed = PolicyRead::never_changed();
    let second = PolicyRead { value: next(&default).to_value(), standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };
    let (at_two, registration) = seal_under(&second, &NO_RECORDS, &receives, b"this hand-over", b"the image").expect("sealed under revision 2");
    assert_eq!(registration.epoch, 2, "the revision is the object epoch");
    let no_records = core_machine::MachinePart::default();
    let opens = |policy: &PolicyRead, sealed: &[u8]| OpenedByThisMachine { keystore: &next_home, policy, machines: &no_records, this: MachineId(receives.id()) }.open_sealed(b"this hand-over", sealed);
    assert_eq!(opens(&second, &at_two).as_deref(), Some(&b"the image"[..]));
    assert_eq!(opens(&never_changed, &at_two), None, "revision 1 reads no capsule of epoch 2");
    let (at_one, _) = seal_under(&never_changed, &NO_RECORDS, &receives, b"this hand-over", b"the image").expect("sealed under revision 1");
    assert_eq!(opens(&second, &at_one).as_deref(), Some(&b"the image"[..]), "revision 2 still reads epoch 1");
    let no_policy = PolicyRead { value: core_decls::setting::Value::Absent, standing: PolicyStanding::Unreadable, restored_copy: false, heads: Vec::new() };
    assert_eq!(opens(&no_policy, &at_one), None, "under a value that is no policy no capsule opens");
}
