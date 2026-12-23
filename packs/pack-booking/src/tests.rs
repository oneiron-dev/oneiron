//! The declaration: it validates, its pin is stable, and what it says of each verb is true.

use crate::declaration;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the booking pack's declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

/// What the declaration says of the invitation, of a link and of an undo. THE INVITATION IS CLOSED: the Grant asks
/// none of its powers (the pack's job, calendar's send, mail's six verbs), no job of it is declared, and no verb
/// declares the armed send or the send outside, which nothing does today; the four entries that would arm it say
/// their rows alone. What the body does today: the three answers that carry a bearer link are kept nowhere, and a
/// verb that nothing undoes says no undo.
#[test]
fn while_the_invitation_is_closed_the_grant_asks_none_of_its_powers_and_no_verb_declares_its_send_an_answer_with_a_link_is_kept_nowhere_and_a_verb_nothing_undoes_says_no_undo() {
    use crate::{calendar, effects, jobs, mail, verbs};
    use core_pack_api::{Access, Undo};
    let d = declaration();
    let verb = |name: &core_pack_api::base::register::Name| d.verbs.iter().find(|verb| &verb.name == name).expect("a verb the pack declares");
    let invitation: Vec<_> = [jobs::INVITE_SEND, calendar::INVITE_SEND].into_iter().chain(mail::CALLED_BY_THE_INVITATION).collect();
    assert!(invitation.iter().all(|power| !d.grant_asked.powers.contains(power)), "the Grant asks none of the invitation's powers: {:?}", d.grant_asked.powers);
    assert!(d.jobs.iter().all(|job| job.name != jobs::INVITE_SEND) && d.verbs.iter().all(|verb| verb.name != jobs::INVITE_SEND), "no job of the invitation");
    let unsaid = [effects::INVITATION_ARMED, effects::SENT_OUTSIDE];
    assert!(d.effects.iter().all(|effect| !unsaid.contains(&effect.name)), "the pack declares neither effect");
    assert!(d.verbs.iter().all(|verb| verb.effects.iter().all(|effect| !unsaid.contains(effect))), "no verb declares the armed send or the send outside");
    for arming in [verbs::CONFIRM, verbs::RESCHEDULE, verbs::CANCEL, jobs::HEARD] {
        assert_eq!(verb(&arming).effects, vec![effects::ROWS], "{arming} says its rows alone");
    }
    for with_a_link in [verbs::PAGE_PUBLISH, verbs::HOLD, verbs::CONFIRM] {
        assert!(verb(&with_a_link).answer_not_kept, "the answer of {with_a_link} carries a link");
    }
    for nothing_undoes in [verbs::HOLD, verbs::EVENT_TYPE_PUT, verbs::PAGE_PUT, verbs::PAYMENT_FILLER_SET] {
        assert!(matches!(verb(&nothing_undoes).access, Access::Write { undo: Undo::Unstated, .. }), "{nothing_undoes}");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.4.0 1f502c20fa0e2f1c8524b5f353d768437198d29e72d3bbd34cae5dcbb9b9984b",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
