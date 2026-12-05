//! Need G22, "a firing acts with no more than its armer could": a person who arms a job is judged for the arming
//! power AND for the power the firing is judged under (a declared call's target's own), at the arming and at every
//! firing; the install refuses a declared call a person arms under any other power.

use super::*;

/// The job as the earlier slice let a pack declare it: armed by a holder of `memory.write`, its call to the paid
/// `bell.pay` judged under the target's power from the pack's own Grant.
fn paid_under_work() -> JobDecl {
    JobDecl::new(CHIME, When::PerArming).at_its_subject().armed_under(powers::WORK).calls(PAY, vec![ArgSource::Subject]).paid()
}

/// Bob is a member with no `bell.pay`. The declaration by which he spent through it before is refused at the install;
/// declared under the target's power, his arming is refused and nothing is held or spent.
#[test]
fn g22_bob_without_the_paid_verbs_power_neither_arms_nor_spends_through_it() {
    let hole = core_pack::validate(&clock_with(paid_under_work())).expect_err("a call armed under a power that is not its own");
    assert_eq!(hole.word, core_pack::words::JOB_CALL, "{hole}");
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime_calling(PAY).paid());
    let unit = core_line::Unit::new(core_line::UnitClass::Credit, Name::new("bell.credit"));
    let spec = core_line::LineSpec { payer: judge::pack_holder(&CLOCK).id, unit, place: home(), issuer: Some(core_machine::MachineId(v.gate.machine)) };
    done(call(&mut v.gate, "the clock's line", "line.open", &spec, vault_place(), at(1_700)));
    let no = refused(bobs_call(&mut v, "bob arms the paid job", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    assert_eq!(no.word, core_schedule::words::NOT_ARMABLE, "{no}");
    for ms in [5_000, 5_100] {
        v.gate.tick(at(ms), TickBudget::default());
    }
    assert_eq!(due_rows(&v.gate), 0);
    assert!(rung(&v.gate).is_empty());
    assert_eq!(v.gate.store.snapshot().scan(&core_line::TABLE_HOLD, b"").len(), 0, "nothing held");
}

/// A pack's own job with no declared call, armed under `memory.write`, fires its verb `bell.ring` under that verb's
/// power: a member the Owner took `bell.ring` from may not arm it, though he holds the arming power; he still ends
/// the arming he made before.
#[test]
fn g22_a_write_verb_whose_power_the_armer_lacks_is_not_armed() {
    let mut rings = bell();
    rings.jobs = vec![JobDecl::new(RING, When::PerArming).at_its_subject().armed_under(powers::WORK)];
    rings.grant_asked.powers.insert(RING);
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed_carrying(&dir, vec![rings, clock_with(chime())]);
    let ring = crate::core_body::part_a::schedule::ArmJob { job: RING, subject: Some(subject()), trigger: Some(Trigger::At(Moment(5_000))) };
    // With `bell.ring` the job is armable; bob ends that arming again.
    done(bobs_call(&mut v, "bob arms the ring", "schedule.arm", &ring, home(), 1_800));
    let ends = crate::core_body::part_a::schedule::JobRef { job: RING, subject: Some(subject()) };
    member_without(&mut v.gate, RING, 1_900);
    // An end of an arming asks the arming power alone: bob, who lost the verb's power, still ends his row.
    done(bobs_call(&mut v, "bob disarms the ring", "schedule.disarm", &ends, home(), 1_950));
    let no = refused(bobs_call(&mut v, "bob arms the ring without its power", "schedule.arm", &ring, home(), 2_000));
    assert_eq!(no.word, core_schedule::words::NOT_ARMABLE, "{no}");
    // The declared call's target too: without `bell.ring` bob does not arm the chime.
    let no = refused(bobs_call(&mut v, "bob arms the chime", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_010));
    assert_eq!(no.word, core_schedule::words::NOT_ARMABLE, "{no}");
    assert_eq!(due_rows(&v.gate), 0);
}

/// Bob arms the paid job under a Grant of `bell.pay` of its own; the Owner takes that Grant back before the due time
/// (bob stays a member): the firing lapses, nothing is called, held or spent, and the row is refused once and kept.
#[test]
fn g22_a_grant_ended_between_arming_and_firing_spends_nothing() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime_calling(PAY).paid());
    let unit = core_line::Unit::new(core_line::UnitClass::Credit, Name::new("bell.credit"));
    let spec = core_line::LineSpec { payer: judge::pack_holder(&CLOCK).id, unit, place: home(), issuer: Some(core_machine::MachineId(v.gate.machine)) };
    done(call(&mut v.gate, "the clock's line", "line.open", &spec, vault_place(), at(1_700)));
    give_bob(&mut v, &[PAY], 1_900);
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    take_back_bobs_grants_of(&mut v, &PAY, 2_100);
    for ms in [5_000, 5_100] {
        v.gate.tick(at(ms), TickBudget::default());
    }
    assert!(rung(&v.gate).is_empty(), "the verb was never called: {:?}", rung(&v.gate));
    assert_eq!(v.gate.store.snapshot().scan(&core_line::TABLE_HOLD, b"").len(), 0, "nothing held");
    assert_eq!(failures(&v.gate), [1], "refused once, the row kept");
}

/// An unpaid job's cadence a person chooses has a floor: one shorter is refused with the trigger's word.
#[test]
fn g22_a_cadence_a_person_arms_is_no_shorter_than_the_floor() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    let floor = crate::core_body::part_a::schedule::SHORTEST_PERIOD_A_PERSON_ARMS_MS;
    let fast = refused(bobs_call(&mut v, "bob arms every ms", "schedule.arm", &arming(Trigger::Every { period_ms: floor - 1, first: None }), home(), 2_000));
    assert_eq!(fast.word, core_schedule::words::WRONG_TRIGGER, "{fast}");
    assert_eq!(due_rows(&v.gate), 0);
    done(bobs_call(&mut v, "bob arms at the floor", "schedule.arm", &arming(Trigger::Every { period_ms: floor, first: None }), home(), 2_010));
    assert_eq!(due_rows(&v.gate), 1);
}

/// "Not leaked to a caller that is not shown it", a proof that can fail: the firing's receipt, as a member who did
/// not set the Setting reads it, holds neither the Setting's value the call took nor the recipe's pin. And a reader
/// who holds `memory.read` but is no longer shown the subject (the Owner archived it) is listed the row with no
/// subject: the row stands (an archived entity still stands), and its key's id is not told.
#[test]
fn g22_the_firings_receipt_as_a_member_reads_it_holds_no_source() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    let large = core_decls::setting::SlotValue { key: MODEL, place: core_setting::SettingPlace::Vault, value: Value::Name(Name::new("clock.large")) };
    done(call(&mut v.gate, "the model", "setting.set", &large, vault_place(), at(2_100)));
    quiet_tick(&mut v.gate, 5_000);
    assert_eq!(rung(&v.gate), ["about=true model=clock.large pin=true clock=true here=true"], "the firing took the value");
    let read = v.gate.read_state(at(5_100));
    let receipt = crate::commit::every_receipt(&read.snapshot).into_iter().find(|r| r.verb == RING && r.actor == judge::pack_holder(&CLOCK)).expect("the firing's receipt");
    let bob = judge::reader_at(&read, &core_decls::grant::Holder::person(v.who), &home()).expect("bob reads at home");
    let seen = crate::commit::receipt_as_seen(&read.snapshot, &receipt.id, &bob).expect("bob is shown the firing's receipt");
    drop(read);
    let bytes = postcard::to_allocvec(&seen).expect("a receipt encodes");
    for secret in [b"clock.large".as_slice(), &ContentHash::of(RECIPE_BYTES).0] {
        assert!(!bytes.windows(secret.len()).any(|w| w == secret), "the receipt bob is shown holds no source");
    }

    done(bobs_call(&mut v, "bob arms again", "schedule.arm", &arming(Trigger::At(Moment(9_000))), home(), 6_000));
    let read_due = |v: &mut Vault, ms: u64| -> Vec<crate::core_body::part_a::schedule::DueShown> {
        let frame = ActInput { args: postcard::to_allocvec(&crate::core_body::part_a::schedule::Nothing).expect("encodes"), ..ActInput::default() };
        let (output, _) = done(call_signed_at(&mut v.gate, &v.bob.0, &v.bob.1, "bob reads what is due", &Name::new("schedule.read_due"), frame, home(), at(ms)));
        postcard::from_bytes(&output).expect("the due list")
    };
    assert_eq!(read_due(&mut v, 9_000).iter().map(|d| d.subject).collect::<Vec<_>>(), [Some(subject())], "shown the market, bob is told it");
    let key = core_memory::entity_key(core_rows::memory::EntityId(subject()));
    done(call(&mut v.gate, "the Owner archives the market", "memory.archive", &key, home(), at(9_050)));
    assert_eq!(read_due(&mut v, 9_100).iter().map(|d| d.subject).collect::<Vec<_>>(), [None], "not shown the market, bob is not told its id");
}
