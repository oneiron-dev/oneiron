//! The switch's piece 11 in the fold (the second readings of the switch's join 2, the HIGH): an act on
//! `vault.crypto_policy` meets the signature line of the heads it REPLACES, the latest acts on the policy among its own
//! ancestors, never the value in force when a machine happens to fold it. Each case runs in every order of arrival,
//! and until each act of the moment has come first in Vault's order once.

use super::*;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::{SettingActPayload, SettingPlace, SlotWrite};

/// An Owner's act signed by `owner` (format 1) that states `value` at the vault, naming `seen` as the heads it
/// replaces, after `parents`.
pub(super) fn policy_act(
    a: &mut StartA,
    owner: &KeyHandle,
    value: &Policy,
    seen: &[ActId],
    parents: Vec<ActId>,
) -> SignedAct {
    let write = SlotWrite::set(
        KEY_CRYPTO_POLICY,
        SettingPlace::Vault,
        &value.to_value(),
        seen.iter().map(|s| s.0).collect(),
    );
    a.s.sign(
        owner,
        a.vault,
        core_setting::ACT_SET,
        SettingActPayload {
            writes: vec![write],
        }
        .encode(),
        parents,
    )
}

/// The tables of a build that declares the policy's key with Secret's order and check, as the Gate's tables do
/// (`vault.crypto_policy`, the encryption switch's join line C1).
pub(super) fn policy_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys = vec![core_secret::policy::key()];
    let mut tables = core_pack::put_together_with(
        &core,
        &[],
        &core_secret::policy::supplied_rules_by_verdict(),
    )
    .expect("the core with the policy's key");
    // The pin line's tests build what the default build keeps closed: the raise of the line is allowed here.
    tables.line_raise_allowed = true;
    Arc::new(tables)
}

/// After start A on [`policy_tables`]: a second person made an Owner with a key of owner grade, so two keys of Owners
/// may sign acts of one moment (one key signs a chain). Gives the machine, the signers, that key and every act in order.
fn two_owners() -> (TestMachine, StartA, KeyHandle, Vec<SignedAct>) {
    let mut m = TestMachine::new(&policy_tables(), false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    let mut acts = a.acts.clone();
    let owner = PersonId::of(&[b"the second owner"]);
    let admitted = Admitted {
        person: owner,
        kind: PersonKind::Human,
        invitation: None,
        rooting: false,
        first: false,
    };
    let admit = a.s.next(
        &m,
        &a.owner,
        a.vault,
        KIND_PERSON_ADMITTED,
        bytes(&admitted),
    );
    assert_eq!(m.take(&admit), FoldOutcome::Counted);
    acts.push(admit);
    let (key, _, made) = made_an_owner_with_an_owner_key(&mut a, &mut m, owner);
    acts.extend(made);
    (m, a, key, acts)
}

/// An act of `key` in the policy act's format (2), after `parents`: a dual record under the rule of acts on the policy.
pub(super) fn dual_act(
    a: &mut StartA,
    key: &KeyHandle,
    value: &Policy,
    seen: &[ActId],
    mut parents: Vec<ActId>,
) -> SignedAct {
    let signer = a.s.ks.public(key).expect("a key of this test");
    let seq = a.s.seq.entry(signer).or_insert(0);
    *seq += 1;
    parents.sort();
    let write = SlotWrite::set(
        KEY_CRYPTO_POLICY,
        SettingPlace::Vault,
        &value.to_value(),
        seen.iter().map(|s| s.0).collect(),
    );
    let body = ActBody {
        vault: Some(a.vault),
        kind: core_setting::ACT_SET,
        payload: SettingActPayload {
            writes: vec![write],
        }
        .encode(),
        signer,
        seq: *seq,
        parents,
        at: Moment(10 + *seq),
        actor: None,
    };
    SignedAct::sign_for_use(body, &a.s.ks, key, core_secret::SignatureUse::PolicyAct)
        .expect("the keystore signs")
}

/// The root's pin act after every head of `m`'s log, folded.
pub(super) fn root_pinned(a: &mut StartA, m: &mut TestMachine) -> SignedAct {
    let owner = a.owner;
    let pins = core_vault::signer_pinned(&a.s.ks, &owner, a.vault).expect("the root's keys");
    let pinned = a.s.next(
        m,
        &owner,
        a.vault,
        core_vault::part::KIND_SIGNER_PINNED,
        postcard::to_allocvec(&pins).expect("a pin encodes"),
    );
    assert_eq!(
        m.take(&pinned),
        FoldOutcome::Counted,
        "the root pins its keys"
    );
    pinned
}

/// After start A on [`policy_tables`]: the root (the one Owner's key) pins its keys, and a second person holds a
/// Grant of the Owner's that names the policy's key, with a key of their own (no pins: it signs format 1). Gives
/// the machine, the signers, that key and every act in order.
pub(super) fn pinned_root_and_a_grant_holder() -> (TestMachine, StartA, KeyHandle, Vec<SignedAct>) {
    let mut m = TestMachine::new(&policy_tables(), false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    let mut acts = a.acts.clone();
    acts.push(root_pinned(&mut a, &mut m));
    let holder = PersonId::of(&[b"the holder of a Grant on the policy"]);
    let admitted = Admitted {
        person: holder,
        kind: PersonKind::Human,
        invitation: None,
        rooting: false,
        first: false,
    };
    let admit = a.s.next(
        &m,
        &a.owner,
        a.vault,
        KIND_PERSON_ADMITTED,
        bytes(&admitted),
    );
    assert_eq!(m.take(&admit), FoldOutcome::Counted);
    let power =
        core_grant::setting_key_power(&KEY_CRYPTO_POLICY).expect("the policy's key names a power");
    let give = a.s.next(
        &m,
        &a.owner,
        a.vault,
        grant_kinds::GIVE,
        grant_payload(&give_of(Holder::person(holder), power)),
    );
    assert_eq!(m.take(&give), FoldOutcome::Counted);
    let (key, key_pub) = a.s.key();
    let possession =
        a.s.ks
            .sign(
                &key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(a.vault), holder, key_pub, KeyClass::Device),
            )
            .expect("sign");
    let enrolment = KeyEnrolment {
        person: holder,
        key: key_pub,
        class: KeyClass::Device,
        possession: Some(possession),
    };
    let enrol =
        a.s.next(&m, &a.owner, a.vault, KIND_KEY_ENROLLED, bytes(&enrolment));
    assert_eq!(m.take(&enrol), FoldOutcome::Counted);
    acts.extend([admit, give, enrol]);
    (m, a, key, acts)
}

/// Vault's order breaks a tie of one moment by act id, and the ids are new with each run: a case runs until each of
/// the two acts it names has come first in that order once (the rule of `owner_reach::in_both_orders_of`).
pub(super) fn in_both_orders_of(case: impl Fn() -> (ActId, ActId)) {
    let (mut first, mut second) = (false, false);
    for _ in 0..64 {
        let (a, b) = case();
        (first, second) = (first || a < b, second || b < a);
        if first && second {
            return;
        }
    }
    panic!("64 runs with new keys met only one order of the two acts");
}

/// The switch review's first HIGH, its sequence: an Owner whose key holds no pins (here a second Owner's; on a
/// hosted vault the Owner's own once his first key is bound) states revision 2 asking format 2 of the next act, and
/// the act is signed format 1. Before the mend it counted, and every later act of his on the policy was refused
/// below the line, for good. The promise: nobody raises a line they cannot themselves meet; the raise counts for
/// nothing and the same Owner's next act at line 1 counts.
#[test]
fn an_owner_without_pins_cannot_raise_the_line_and_keeps_his_say_over_the_policy() {
    let (mut m, mut a, second, _) = two_owners();
    let revision_1 = Policy::default_of_the_build();
    let raise = policy_act(
        &mut a,
        &second,
        &Policy {
            signed_as: 2,
            ..revision_1.next_revision()
        },
        &[],
        log::heads(&m.view()),
    );
    m.take(&raise);
    assert_eq!(
        log::verdict(&m.view(), &raise.id()),
        Some(Verdict::CountsForNothing(
            core_secret::words::POLICY_LINE_ABOVE_ITS_OWN
        )),
        "a format-1 act asks format 2"
    );
    let next = policy_act(
        &mut a,
        &second,
        &revision_1.next_revision(),
        &[raise.id()],
        log::heads(&m.view()),
    );
    m.take(&next);
    assert_eq!(
        log::verdict(&m.view(), &next.id()),
        Some(Verdict::Counted),
        "the same Owner states the policy again at line 1"
    );
}
