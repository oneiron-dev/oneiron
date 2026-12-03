//! The declaration: it validates, its pin is stable, and what it says of each verb is true.

use crate::declaration;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the booking pack's declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

/// What the declaration says of the invitation, of a link and of an undo. THE INVITATION IS CLOSED: no entry arms
/// its job today, and the declaration keeps, for the code kept in the tree, the armed send on the four entries
/// that would arm it and the guarded send on the job, an outbound send that is one-way. What the body does today:
/// the three answers that carry a bearer link are kept nowhere, and a verb that nothing undoes says no undo.
#[test]
fn the_declaration_keeps_the_armed_send_on_the_four_entries_of_the_closed_invitation_and_the_guarded_send_on_its_job_an_answer_with_a_link_is_kept_nowhere_and_a_verb_nothing_undoes_says_no_undo() {
    use crate::{effects, jobs, verbs};
    use core_pack_api::decls::checkin::classes::OUTBOUND_SEND;
    use core_pack_api::{Access, Undo};
    let d = declaration();
    let verb = |name: &core_pack_api::base::register::Name| d.verbs.iter().find(|verb| &verb.name == name).expect("a verb the pack declares");
    for arming in [verbs::CONFIRM, verbs::RESCHEDULE, verbs::CANCEL, jobs::HEARD] {
        assert!(verb(&arming).effects.contains(&effects::INVITATION_ARMED), "{arming} declares the armed send of the kept code");
    }
    let job = verb(&jobs::INVITE_SEND);
    assert!(job.effects.contains(&effects::SENT_OUTSIDE));
    assert_eq!(job.access, Access::Write { class: OUTBOUND_SEND, undo: Undo::OneWay });
    assert!(d.effects.iter().any(|effect| effect.name == effects::SENT_OUTSIDE && effect.guarded), "the send is guarded");
    assert!(d.effects.iter().any(|effect| effect.name == effects::INVITATION_ARMED && !effect.guarded), "the arming is not: the armed job asks");
    for with_a_link in [verbs::PAGE_PUBLISH, verbs::HOLD, verbs::CONFIRM] {
        assert!(verb(&with_a_link).answer_not_kept, "the answer of {with_a_link} carries a link");
    }
    for nothing_undoes in [verbs::HOLD, verbs::EVENT_TYPE_PUT, verbs::PAGE_PUT, verbs::PAYMENT_FILLER_SET] {
        assert!(matches!(verb(&nothing_undoes).access, Access::Write { undo: Undo::Unstated, .. }), "{nothing_undoes}");
    }
}
