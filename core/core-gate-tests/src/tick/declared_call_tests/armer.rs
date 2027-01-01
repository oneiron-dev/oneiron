//! Need G22, "a firing acts with no more than its armer could": a person who arms a job is judged for the arming
//! power AND for the power the firing is judged under (a declared call's target's own), at the arming and at every
//! firing; the install refuses a declared call a person arms under any other power.

use super::*;

/// Bob arms the paid job under a Grant of `bell.pay` of its own; the Owner takes that Grant back before the due time
/// (bob stays a member): the firing lapses, nothing is called, held or spent, and the row is refused once and kept.
#[test]
fn g22_a_grant_ended_between_arming_and_firing_spends_nothing() {
    let mut v = installed(chime_calling(PAY).paid());
    v.line();
    v.allow_payment();
    v.arm(2_000, 5_000);
    take_back_bobs_grants_of(&mut v, &PAY, 2_100);
    for ms in [5_000, 5_100] {
        v.gate.tick(at(ms), TickBudget::default());
    }
    assert!(rung(&v.gate).is_empty(), "the verb was never called: {:?}", rung(&v.gate));
    assert_eq!(v.gate.store.snapshot().scan(&core_line::TABLE_HOLD, b"").len(), 0, "nothing held");
    assert_eq!(failures(&v.gate), [1], "refused once, the row kept");
}

/// "Not leaked to a caller that is not shown it", a proof that can fail: the firing's receipt, as a member who did
/// not set the Setting reads it, holds neither the Setting's value the call took nor the recipe's pin. And a reader
/// who holds `memory.read` but is no longer shown the subject (the Owner archived it) is listed the row with no
/// subject: the row stands (an archived entity still stands), and its key's id is not told.
#[test]
fn g22_the_firings_receipt_as_a_member_reads_it_holds_no_source() {
    let mut v = installed(chime());
    v.arm(2_000, 5_000);
    let large = core_decls::setting::SlotValue { key: MODEL, place: core_setting::SettingPlace::Vault, value: Value::Name(Name::new("clock.large")) };
    done(call(&mut v.gate, "the model", "setting.set", &large, vault_place(), at(2_100)));
    quiet_tick(&mut v.gate, 5_000);
    assert_eq!(rung(&v.gate), [Name::new("clock.large")], "the firing took the value");
    let read = v.gate.read_state(at(5_100));
    let receipt = crate::commit::every_receipt(&read.snapshot).into_iter().find(|r| r.verb == RING && r.actor == judge::pack_holder(&CLOCK)).expect("the firing's receipt");
    let bob = judge::reader_at(&read, &v.bob.holder(), &home()).expect("bob reads at home");
    let seen = crate::commit::receipt_as_seen(&read.snapshot, &receipt.id, &bob).expect("bob is shown the firing's receipt");
    drop(read);
    let bytes = postcard::to_allocvec(&seen).expect("a receipt encodes");
    for secret in [b"clock.large".as_slice(), &ContentHash::of(RECIPE_BYTES).0] {
        assert!(!bytes.windows(secret.len()).any(|w| w == secret), "the receipt bob is shown holds no source");
    }

    v.arm(6_000, 9_000);
    let read_due = |v: &mut Vault, ms: u64| -> Vec<crate::core_body::part_a::schedule::DueShown> {
        let args = crate::core_body::part_a::schedule::Nothing;
        done_as(call_on_at(&mut v.gate, &v.bob, Name::new("schedule.read_due"), &args, home(), ms))
    };
    assert_eq!(read_due(&mut v, 9_000).iter().map(|d| d.subject).collect::<Vec<_>>(), [Some(subject())], "shown the market, bob is told it");
    let key = core_memory::entity_key(core_rows::memory::EntityId(subject()));
    done(call(&mut v.gate, "the Owner archives the market", "memory.archive", &key, home(), at(9_050)));
    assert_eq!(read_due(&mut v, 9_100).iter().map(|d| d.subject).collect::<Vec<_>>(), [None], "not shown the market, bob is not told its id");
}
