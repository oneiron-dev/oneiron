use super::{MAIL, Policy, renewing_for};
use crate::example_packs::{Act, Example, answer};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{Destination, RequestClass, RequestShape};
use core_pack_api::rows::store::Batch;
use core_pack_api::{
    ActInput, Answer, BodyForm, Declaration, EffectDecl, FarAnswer, LoginUse, PortAnswer, PortCall, PortDecl,
    PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version,
};
use proofs_host::Build;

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
    d.ports_offered = vec![
        PortDecl::new(PORT, FORM, FORM)
            .with(operation(STATUS))
            .with(operation(STATUS_ONCE)),
    ];
    d.never_sent_again = vec![(PORT, STATUS_ONCE)];
    let read = |name: Name, operation: Name| {
        VerbDecl::write(name.clone(), FORM, FORM, REVERSIBLE_WORK, Undo::ByVerb { verb: name }, &[KEEP])
            .calling(PORT, operation)
    };
    d.verbs = vec![read(READ, STATUS), read(READ_ONCE, STATUS_ONCE)];
    d.requests.shapes = vec![RequestShape {
        host: MAIL.into(),
        method: "GET".into(),
        path: "/status".into(),
        class: RequestClass::Read,
    }];
    d
}

fn call(Act { name, input, core, .. }: Act<'_>) -> Result<Answer, Refusal> {
    let bad = || Refusal::new(Name::new("statusreader.bad_input"), "the input does not read");
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
    let (login, account): (Id, Id) = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
    let login = LoginUse {
        login,
        account,
        destination: Destination { host: MAIL.into(), subdomains: false },
    };
    let request = RequestFrame {
        host: MAIL.into(),
        method: "GET".into(),
        path: "/status".into(),
        login: Some(login),
        ..RequestFrame::default()
    };
    let operation = if name == &READ {
        STATUS
    } else {
        assert_eq!(name, &READ_ONCE);
        STATUS_ONCE
    };
    match core.call_port(&PortCall::new(PORT, operation), &request.encode(), None) {
        PortAnswer::Answered(bytes) => {
            let status = FarAnswer::read(&bytes)
                .expect("the mock server returned a valid status response")
                .status;
            Ok(answer(&status, Batch::new()))
        }
        PortAnswer::Refused(refusal) => Err(refusal),
        other => Err(Refusal::new(Name::new("statusreader.not_answered"), format!("{other:?}"))),
    }
}
/// One read by the Owner through `verb`, in a vault of its own: the status the body got, and how many requests
/// reached the mail service and the issuer.
fn read_once_through(verb: Name) -> (u16, usize, usize) {
    let pack = declaration();
    let build = Build::default().with_pack(pack.clone(), Example(pack.clone(), call));
    let (mut vault, far, login) = renewing_for(build, &[READ, READ_ONCE], Policy::Renew);
    vault.install(&pack);
    let status = vault.owner(verb, &(login.secret, login.binding.account), crate::vault_place());
    (status, far.mail.seen().len(), far.issuer.seen().len())
}

#[test]
fn a_marked_read_refused_for_its_renewed_login_is_not_sent_once_more_and_an_unmarked_one_is() {
    assert_eq!(read_once_through(READ), (200, 2, 2), "the unmarked read: renewed and sent once more");
    assert_eq!(read_once_through(READ_ONCE), (401, 1, 1), "the marked read: it left once");
}
