//! The marked read's renewal door (need BROWSER-N6; c-gate-23's piece 2): a pack's read outside that carries a login
//! which renews itself, against the stand-ins of [`super`]. The far side answers "not authorized" to the value just
//! bought: an unmarked read is renewed and sent once more (`renewal::sends_once_more`); a read of an operation the pack
//! lists in `never_sent_again` leaves once, and the body gets the far side's first answer.

use super::{MAIL, renewing_for};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{Destination, RequestClass, RequestShape};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, FarAnswer, HookOutcome, HookPoint, LoginUse, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version};
use proofs_host::{Build, decode, done};

const PACK: Name = Name::new("statusreader");
const PORT: Name = Name::new("statusreader.wire");
const STATUS: Name = Name::new("statusreader.wire.status");
const STATUS_ONCE: Name = Name::new("statusreader.wire.status_once");
/// Reads the status through `STATUS`; answers the far side's status code.
const READ: Name = Name::new("statusreader.read");
/// The same through `STATUS_ONCE`, which the pack lists in `never_sent_again`.
const READ_ONCE: Name = Name::new("statusreader.read_once");
const KEEP: Name = Name::new("statusreader.keep");
const FORM: Name = Name::new("statusreader.form");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    let operation = |name: Name| PortOperation::new(name, Reach::ReadOutside, FORM, FORM);
    d.ports_offered = vec![PortDecl::new(PORT, FORM, FORM).with(operation(STATUS)).with(operation(STATUS_ONCE))];
    d.never_sent_again = vec![(PORT, STATUS_ONCE)];
    let read = |name: Name, operation: Name| VerbDecl::write(name.clone(), FORM, FORM, REVERSIBLE_WORK, Undo::ByVerb { verb: name }, &[KEEP]).calling(PORT, operation);
    d.verbs = vec![read(READ, STATUS), read(READ_ONCE, STATUS_ONCE)];
    d.requests.shapes = vec![RequestShape { host: MAIL.into(), method: "GET".into(), path: "/status".into(), class: RequestClass::Read }];
    d
}

struct Body;

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("statusreader.bad_input"), "the input does not read");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let (login, account): (Id, Id) = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let login = LoginUse { login, account, destination: Destination { host: MAIL.into(), subdomains: false } };
        let request = RequestFrame { host: MAIL.into(), method: "GET".into(), path: "/status".into(), login: Some(login), ..RequestFrame::default() };
        let operation = if name == &READ { STATUS } else { STATUS_ONCE };
        match core.call_port(&PortCall::new(PORT, operation), &request.encode(), None) {
            PortAnswer::Answered(answer) => {
                let status = FarAnswer::read(&answer).map_or(0, |far| far.status);
                Ok(Answer { output: postcard::to_allocvec(&status).expect("plain data"), ..Answer::default() })
            }
            PortAnswer::Refused(refusal) => Err(refusal),
            other => Err(Refusal::new(Name::new("statusreader.not_answered"), format!("{other:?}"))),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// One read by the Owner through `verb`, in a vault of its own: the status the body got, and how many requests
/// reached the mail service and the issuer.
fn read_once_through(verb: Name) -> (u16, usize, usize) {
    let (mut vault, far, login) = renewing_for(Build::default().with_pack(declaration(), Body), &[READ, READ_ONCE]);
    vault.install(&declaration());
    let status: u16 = decode(&done(vault.owner_answer(verb.clone(), &(login.secret, login.binding.account), crate::vault_place()), &verb).0);
    (status, far.mail.seen().len(), far.at_the_issuer.seen().len())
}

/// The other side of the marked read: refused for the value just bought, an unmarked read is renewed and leaves once
/// more (the body gets 200, two requests at the mail service, two renewals); a marked read is NOT sent once more, so
/// it leaves once whatever its renewal would allow (the body gets the 401, one request, one renewal).
#[test]
fn a_marked_read_refused_for_its_renewed_login_is_not_sent_once_more_and_an_unmarked_one_is() {
    assert_eq!(read_once_through(READ), (200, 2, 2), "the unmarked read: renewed and sent once more");
    assert_eq!(read_once_through(READ_ONCE), (401, 1, 1), "the marked read: it left once");
}
