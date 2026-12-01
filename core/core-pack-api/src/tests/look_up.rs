//! The reading of a look-up's answer as the contract hands it to a pack ([`CompiledBody::read_look_up`]).

use super::*;

/// The door: a body that writes no reading of its own says "cannot tell" of every answer, so a search answered
/// "200, empty list" is never recorded as its send's answer; the reading by the status stays a pack's to call.
#[test]
fn a_body_with_no_reading_of_its_own_cannot_tell_what_a_look_up_found() {
    let empty_list = FarAnswer { status: 200, body: b"[]".to_vec(), ..Default::default() };
    assert_eq!(MailBody.read_look_up(&n("mail.smtp.send"), &empty_list), LookUpVerdict::CannotTell);
    assert_eq!(LookUpVerdict::by_status(&empty_list), LookUpVerdict::Taken(empty_list.clone()), "by choice, the status alone");
}
