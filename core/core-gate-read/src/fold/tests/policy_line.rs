//! Each signed policy change must meet the signature line of the values it replaces.
use super::*;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::{SettingActPayload, SettingPlace, SlotWrite};

pub(super) fn policy_payload(value: &Policy, seen: &[ActId]) -> Vec<u8> {
    let heads = seen.iter().map(|s| s.0).collect();
    let slot = SlotWrite::set(
        KEY_CRYPTO_POLICY,
        SettingPlace::Vault,
        &value.to_value(),
        heads,
    );
    SettingActPayload { writes: vec![slot] }.encode()
}

pub(super) fn policy_act(
    a: &mut StartA,
    owner: &KeyHandle,
    value: &Policy,
    seen: &[ActId],
    parents: Vec<ActId>,
) -> SignedAct {
    a.s.sign(
        owner,
        a.vault,
        core_setting::ACT_SET,
        policy_payload(value, seen),
        parents,
    )
}

pub(super) fn defaults() -> Tables {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys = vec![core_secret::policy::key()];

    core_pack::put_together_with(
        &core,
        &[],
        &core_secret::policy::supplied_rules_by_verdict(),
    )
    .unwrap()
}

pub(super) fn policy_tables() -> Arc<Tables> {
    let mut tables = defaults();
    tables.line_raise_allowed = true;
    Arc::new(tables)
}

fn two_owners() -> (TestMachine, StartA, KeyHandle) {
    let (mut m, mut a) = rooted(&policy_tables());
    let owner = PersonId::of(&[b"the second owner"]);
    a.admit(&mut m, owner, PersonKind::Human);
    let (key, _, _) = made_an_owner_with_an_owner_key(&mut a, &mut m, owner);
    (m, a, key)
}

pub(super) fn dual_act(
    a: &mut StartA,
    key: &KeyHandle,
    value: &Policy,
    seen: &[ActId],
    parents: Vec<ActId>,
) -> SignedAct {
    let signer = a.s.ks.public(key).expect("a key of this test");

    let body = a.s.body(
        signer,
        a.vault,
        core_setting::ACT_SET,
        policy_payload(value, seen),
        parents,
    );
    SignedAct::sign_for_use(body, &a.s.ks, key, core_secret::SignatureUse::PolicyAct).unwrap()
}

pub(super) fn root_pinned(a: &mut StartA, m: &mut TestMachine) -> SignedAct {
    let root = a.owner;
    let pinned = super::enrolment_pins::own_pins(a, m, &root);
    assert_eq!(m.take(&pinned), FoldOutcome::Counted);
    pinned
}

pub(super) fn pinned_root_and_a_grant_holder() -> (TestMachine, StartA, KeyHandle, Vec<SignedAct>) {
    let (mut m, mut a) = rooted(&policy_tables());
    let mut acts = a.acts.clone();
    acts.push(root_pinned(&mut a, &mut m));
    let holder = PersonId::of(&[b"the holder of a Grant on the policy"]);

    let admit = a.admit(&mut m, holder, PersonKind::Human);
    let power = core_grant::setting_key_power(&KEY_CRYPTO_POLICY).unwrap();
    let give = a.give(&mut m, &give_of(Holder::person(holder), power));
    let (key, enrol) = a.enrol(&mut m, holder);
    acts.extend([admit, give, enrol]);
    (m, a, key, acts)
}

#[test]
fn an_owner_without_pins_cannot_raise_the_line_and_keeps_his_say_over_the_policy() {
    let (mut m, mut a, second) = two_owners();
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

#[test]
fn an_act_signed_below_the_line_of_the_values_it_replaces_counts_for_nothing() {
    let (mut m, mut a, _holder, _base) = pinned_root_and_a_grant_holder();
    let root = a.owner;
    let raise = super::enrolment_pins::raise();
    let raised = dual_act(&mut a, &root, &raise, &[], log::heads(&m.view()));
    assert_eq!(
        m.take(&raised),
        FoldOutcome::Counted,
        "the raise counts on a build that allows it"
    );
    let below_value = Policy {
        signed_as: 1,
        ..raise.next_revision()
    };
    let below = policy_act(
        &mut a,
        &root,
        &below_value,
        &[raised.id()],
        vec![raised.id()],
    );
    m.take(&below);
    assert_eq!(
        log::verdict(&m.view(), &below.id()),
        Some(Verdict::CountsForNothing(
            core_secret::words::POLICY_SIGNED_BELOW
        )),
        "a format-1 act replacing the line-2 head counts for nothing"
    );
}

#[test]
fn a_point_closed_by_one_head_of_a_conflicted_policy_does_not_open() {
    use core_base::fingerprint::Purpose;
    use core_secret::policy::Span;
    let (mut m, mut a, second) = two_owners();
    let root = a.owner;
    let at_fork = log::heads(&m.view());
    let opener_policy = Policy::default_of_the_build().next_revision();
    let mut window_policy = opener_policy.clone();
    let written = window_policy.classes[1].written.clone();
    window_policy.classes[1].read = vec![Span {
        list: written.clone(),
        from: 2,
        to: 2,
    }];
    window_policy.classes[1].leaving = vec![Span {
        list: written,
        from: 1,
        to: 1,
    }];
    let mut close_policy = window_policy.next_revision();
    close_policy.classes[1].leaving = Vec::new();
    close_policy.closes = Some(core_secret::policy::Close::Anyway);
    let opener = policy_act(&mut a, &root, &opener_policy, &[], at_fork.clone());
    let window = policy_act(&mut a, &second, &window_policy, &[], at_fork);
    assert_eq!(m.take(&opener), FoldOutcome::Counted, "the opener counts");
    assert_eq!(m.take(&window), FoldOutcome::Counted, "the window counts");
    let close = policy_act(
        &mut a,
        &second,
        &close_policy,
        &[window.id()],
        vec![window.id()],
    );
    assert_eq!(m.take(&close), FoldOutcome::Counted, "the close counts");
    let read = m.read().crypto_policy();
    assert_eq!(
        read.standing,
        core_secret::PolicyStanding::Conflict,
        "the fork stands"
    );
    assert!(
        read.heads.contains(&opener_policy.to_value()),
        "the opener head is handed to the coverage"
    );
    assert!(
        read.heads.contains(&close_policy.to_value()),
        "the closing head is handed to the coverage"
    );
    let to = core_secret::Keystore::in_memory()
        .receiving_key()
        .expect("a receiving key");
    let purpose = Purpose::new("test.gate.policy_conflict");
    let registration = core_secret::seal_for_machine(
        &core_secret::PolicyRead::never_changed(),
        &to,
        purpose,
        b"bound",
        b"plain",
    )
    .and_then(core_secret::Sealing::sealed)
    .expect("sealed under revision 1")
    .into_parts()
    .1;
    let opener_alone = core_secret::PolicyRead {
        value: opener_policy.to_value(),
        standing: core_secret::PolicyStanding::Settled,
        restored_copy: false,
        heads: Vec::new(),
    };
    assert!(
        opener_alone.reads_under_read_alone(&registration),
        "the opener alone still reads the point"
    );
    assert!(
        !read.reads_under_read_alone(&registration),
        "one head closed the point, so it does not open while the fork stands"
    );
}

#[test]
fn an_act_of_the_same_moment_as_a_raise_of_the_line_at_a_lower_line_reads_as_not_there_in_every_order()
 {
    in_both_orders_of(|| {
        let (mut m, mut a) = rooted(&policy_tables());
        let mut acts = a.acts.clone();
        acts.push(root_pinned(&mut a, &mut m));
        let second_person = PersonId::of(&[b"the second owner"]);

        acts.push(a.admit(&mut m, second_person, PersonKind::Human));
        let (first, first_key) = a.enrol(&mut m, second_person);
        acts.push(first_key);
        acts.push(a.give(&mut m, &owner_role(second_person)));
        let (kit, set) = Kit::install(&mut a, &mut m, second_person, first);
        acts.push(set);
        let (second, device) = kit.pinned_device(&mut a, &mut m, second_person);
        acts.extend(device);
        let (root, heads) = (a.owner, log::heads(&m.view()));
        let revision_1 = Policy::default_of_the_build();
        let raise = Policy {
            signed_as: 2,
            ..revision_1.next_revision()
        };
        let raised = dual_act(&mut a, &root, &raise, &[], heads.clone());
        let beside = policy_act(&mut a, &second, &revision_1.next_revision(), &[], heads);

        let pair = (raised.id(), beside.id());
        let m = every_arrival_order_on(&policy_tables(), &acts, &[raised.clone(), beside.clone()]);
        assert_eq!(
            log::verdict(&m.view(), &raised.id()),
            Some(Verdict::Counted),
            "the raise"
        );
        let slot = core_setting::SlotId {
            key: KEY_CRYPTO_POLICY,
            place: SettingPlace::Vault,
        };
        let read = m
            .folded
            .setting
            .read(&slot, &m.tables.keys, &core_setting::SlotRead::NoRow)
            .expect("a key of the table");
        assert_eq!(
            read,
            (
                core_setting::SlotRead::Value(raise.to_value()),
                core_decls::setting::SlotStanding::Settled
            ),
            "the act beside it is not there"
        );

        let watched = a.s.ks.public(&second).unwrap();
        super::order_machine::check_raise(acts, raised, beside, watched);
        pair
    });
}
