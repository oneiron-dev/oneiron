//! A login that renews itself, through the base host against a stand-in issuer and a stand-in mail service, both
//! over TLS: the Gate's renewal step on Secret's own functions. Every value is made up.

use crate::{MAIL, mail_binding, send_mail, vault_place};
use core_gate::core_body::part_b::secret::{self as secret_verbs, PutArgs, PutDone, UseArgs};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_secret::broker::{Destination, Placement};
use core_secret::custody::Handle;
use core_secret::renewal::RenewalClient;
use proofs_host::{Answer, Authority, Build, Route, Service, Vault, done};
use std::cell::Cell;

mod marked_read;

const ISSUER: &str = "issuer.example";
const REFRESH: &[u8] = b"stand-in-refresh-0001";
const CLIENT_SECRET: &[u8] = b"stand-in-client-secret-0001";
/// What the issuer is asked with by a confidential client: the kept value, the client's id and its secret.
const ASKED: &[u8] = b"grant_type=refresh_token&refresh_token=stand-in-refresh-0001&client_id=stand-in-client&client_secret=stand-in-client-secret-0001";

/// The same asking with the value the issuer gave in place of the first.
const ASKED_WITH_THE_NEW: &[u8] = b"grant_type=refresh_token&refresh_token=stand-in-refresh-0002&client_id=stand-in-client&client_secret=stand-in-client-secret-0001";

#[derive(Clone, Copy, PartialEq)]
enum Policy {
    Renew,
    RotateOnFirstUse,
    EndAfterFirstUse,
}

struct Services {
    issuer: Service,
    mail: Service,
}

impl Services {
    fn counts(&self) -> (usize, usize) {
        (self.issuer.seen().len(), self.mail.seen().len())
    }
}

fn renewing_for(build: Build, purposes: &[Name], policy: Policy) -> (Vault, Services, UseArgs) {
    let authority = Authority::new();
    let issued = Cell::new(0);
    let token = Route::new("POST", "/token", move |seen| {
        let n = issued.get() + 1;
        let rotated = n > 1 && policy == Policy::RotateOnFirstUse;
        if (n > 1 && policy == Policy::EndAfterFirstUse) || (rotated && seen.body == ASKED) {
            return Answer::new(400, r#"{"error":"invalid_grant"}"#);
        }
        let expected = if rotated { ASKED_WITH_THE_NEW } else { ASKED };
        if seen.body != expected {
            return Answer::new(401, r#"{"error":"invalid_client"}"#);
        }
        issued.set(n);
        let new = if n == 1 && policy == Policy::RotateOnFirstUse {
            r#","refresh_token":"stand-in-refresh-0002""#
        } else {
            ""
        };
        let body = format!(r#"{{"access_token":"stand-in-access-{n:04}","expires_in":100{new}}}"#);
        Answer::new(200, body)
    });
    let send = Route::new("POST", "/send", |seen| match seen.header("authorization") {
        Some(login) if login.starts_with("Bearer stand-in-access-") => Answer::new(200, "queued"),
        _ => Answer::new(401, "not authorized"),
    });
    let issuer = Service::start_over_tls(vec![token], authority.certificate_for(ISSUER));
    let status = Route::new("GET", "/status", |seen| match seen.header("authorization") {
        Some(login) if login.starts_with("Bearer stand-in-access-") && login != "Bearer stand-in-access-0001" => {
            Answer::new(200, "fine")
        }
        _ => Answer::new(401, "not authorized"),
    });
    let mail = Service::start_over_tls(vec![send, status], authority.certificate_for(MAIL));
    let mut vault = Vault::open(
        build
            .reaching_over_tls(MAIL, &mail, &authority)
            .reaching_over_tls(ISSUER, &issuer, &authority),
    );
    let at_issuer = Destination { host: ISSUER.into(), subdomains: false };
    let client: PutDone = vault.owner(
        secret_verbs::PUT,
        &PutArgs {
            bindings: Vec::new(),
            placement: Placement::ClientSecret { issuer: at_issuer.clone() },
            paid: false,
            value: CLIENT_SECRET.to_vec(),
        },
        vault_place(),
    );
    let placement = Placement::BearerRenewedByClient {
        issuer: at_issuer,
        path: "/token".into(),
        client: RenewalClient::Confidential { id: "stand-in-client".into(), secret: Handle(client.secret) },
    };
    let login: PutDone = vault.owner(
        secret_verbs::PUT,
        &PutArgs {
            bindings: purposes.iter().map(mail_binding).collect(),
            placement,
            paid: false,
            value: REFRESH.to_vec(),
        },
        vault_place(),
    );
    let services = Services { issuer, mail };
    (vault, services, send_mail(login.secret, mail_binding(&purposes[0])))
}

/// One use of the login: asked, and sent by the ticks that follow.
fn use_once(vault: &mut Vault, login: &UseArgs) -> CallAnswer {
    let answer = vault.owner_answer(secret_verbs::USE, login, vault_place());
    vault.ticks(4);
    answer
}

#[test]
fn after_the_issuer_refuses_the_kept_value_no_further_request_leaves() {
    let (mut vault, far, login) = renewing_for(Build::default(), &[secret_verbs::USE], Policy::EndAfterFirstUse);
    done(use_once(&mut vault, &login), &secret_verbs::USE);
    assert_eq!(far.counts(), (1, 1));
    vault.machine.later(90_000);
    let _ = use_once(&mut vault, &login);
    assert_eq!(far.counts(), (2, 1), "the refused renewal reached only the issuer");

    for _ in 0..2 {
        vault.machine.later(1_000);
        let again = use_once(&mut vault, &login);
        assert!(!matches!(again, CallAnswer::Held { .. }), "{again:?}");
    }
    assert_eq!(far.counts(), (2, 1), "no further request leaves for an ended login");
    vault.reopen();
    let _ = use_once(&mut vault, &login);
    assert_eq!(far.counts(), (2, 1), "nor after a close and an open");
    assert!(
        vault.tables_holding(REFRESH).is_empty() && vault.tables_holding(b"stand-in-access-").is_empty(),
        "no row holds a value of the login"
    );
}

#[test]
fn a_rotated_refresh_value_is_kept_and_the_old_one_is_not_sent_again() {
    let (mut vault, far, login) = renewing_for(Build::default(), &[secret_verbs::USE], Policy::RotateOnFirstUse);

    done(use_once(&mut vault, &login), &secret_verbs::USE);
    assert_eq!(far.counts(), (1, 1));
    vault.machine.later(90_000);
    done(use_once(&mut vault, &login), &secret_verbs::USE);

    vault.reopen();
    done(use_once(&mut vault, &login), &secret_verbs::USE);
    let asked: Vec<Vec<u8>> = far.issuer.seen().into_iter().map(|seen| seen.body).collect();
    assert_eq!(
        asked,
        [ASKED, ASKED_WITH_THE_NEW, ASKED_WITH_THE_NEW],
        "the old value was sent once, before the issuer replaced it"
    );
    assert_eq!(far.mail.seen().len(), 3, "each use left once, with a value the mail service took");
    assert!(
        vault.tables_holding(REFRESH).is_empty() && vault.tables_holding(b"stand-in-refresh-0002").is_empty(),
        "no row holds either kept value in the clear"
    );
}
