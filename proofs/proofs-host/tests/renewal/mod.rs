//! A login that renews itself, through the base host against a stand-in issuer and a stand-in mail service, both
//! over TLS: the Gate's renewal step on Secret's own functions. Every value is made up.

use crate::vault_place;
use core_gate::core_body::part_b::secret::{self as secret_verbs, PutArgs, PutDone, UseArgs};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_secret::broker::{Binding, Destination, OutsideRequest, Placement};
use core_secret::custody::Handle;
use core_secret::renewal::RenewalClient;
use proofs_host::{Answer, Authority, Build, Route, Service, Vault, done, holds};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

mod marked_read;

const ISSUER: &str = "issuer.example";
const MAIL: &str = "mail.example";
const REFRESH: &[u8] = b"stand-in-refresh-0001";
const CLIENT_SECRET: &[u8] = b"stand-in-client-secret-0001";
/// What the issuer is asked with by a confidential client: the kept value, the client's id and its secret.
const ASKED: &[u8] = b"grant_type=refresh_token&refresh_token=stand-in-refresh-0001&client_id=stand-in-client&client_secret=stand-in-client-secret-0001";

/// The same asking with the value the issuer gave in place of the first.
const ASKED_WITH_THE_NEW: &[u8] = b"grant_type=refresh_token&refresh_token=stand-in-refresh-0002&client_id=stand-in-client&client_secret=stand-in-client-secret-0001";

/// The issuer: each asking that names the kept value and the client buys the next short-lived value, which lives
/// 100 seconds, until the issuer is told that it ended the login. Told to replace the kept value, it gives a new
/// one with its next answer and from then on ends a login that is asked with the old one.
#[derive(Default)]
struct Issuer {
    issued: AtomicUsize,
    ended: AtomicBool,
    replaces: AtomicBool,
    replaced: AtomicBool,
}

struct Far {
    issuer: Arc<Issuer>,
    at_the_issuer: Service,
    mail: Service,
}

/// A rooted vault that reaches the two stand-ins over TLS, with the client's secret and the refresh value kept:
/// the login renews itself at the issuer as a CONFIDENTIAL client. Gives the login's use, ready to be asked.
fn renewing() -> (Vault, Far, UseArgs) {
    renewing_for(Build::default(), &[secret_verbs::USE])
}

/// [`renewing`] over `build`, the login bound for each verb of `purposes` (the first is the binding handed back).
/// The mail service also answers `GET /status`: "not authorized" to the first value bought, and 200 to a later one.
fn renewing_for(build: Build, purposes: &[core_pack_api::base::register::Name]) -> (Vault, Far, UseArgs) {
    let (authority, issuer) = (Authority::new(), Arc::new(Issuer::default()));
    let says = issuer.clone();
    let token = Route::new("POST", "/token", move |seen| {
        let replaced = says.replaced.load(Ordering::SeqCst);
        let kept = if replaced { ASKED_WITH_THE_NEW } else { ASKED };
        if says.ended.load(Ordering::SeqCst) || (replaced && seen.body == ASKED) {
            return Answer::new(400, r#"{"error":"invalid_grant"}"#);
        }
        if seen.body != kept {
            return Answer::new(401, r#"{"error":"invalid_client"}"#);
        }
        let nth = says.issued.fetch_add(1, Ordering::SeqCst) + 1;
        let new = if says.replaces.swap(false, Ordering::SeqCst) {
            says.replaced.store(true, Ordering::SeqCst);
            r#","refresh_token":"stand-in-refresh-0002""#
        } else {
            ""
        };
        Answer::new(200, format!("{{\"access_token\":\"stand-in-access-{nth:04}\",\"expires_in\":100{new}}}"))
    });
    let send = Route::new("POST", "/send", |seen| match seen.header("authorization") {
        Some(login) if login.starts_with("Bearer stand-in-access-") => Answer::new(200, "queued"),
        _ => Answer::new(401, "not authorized"),
    });
    let at_the_issuer = Service::start_over_tls(vec![token], authority.certificate_for(ISSUER));
    let status = Route::new("GET", "/status", |seen| match seen.header("authorization") {
        Some(login) if login.starts_with("Bearer stand-in-access-") && login != "Bearer stand-in-access-0001" => Answer::new(200, "fine"),
        _ => Answer::new(401, "not authorized"),
    });
    let mail = Service::start_over_tls(vec![send, status], authority.certificate_for(MAIL));
    let mut vault = Vault::open(build.reaching_over_tls(MAIL, &mail, &authority).reaching_over_tls(ISSUER, &at_the_issuer, &authority));
    let at_issuer = Destination { host: ISSUER.into(), subdomains: false };
    let client: PutDone = vault.owner(secret_verbs::PUT, &PutArgs { bindings: Vec::new(), placement: Placement::ClientSecret { issuer: at_issuer.clone() }, paid: false, value: CLIENT_SECRET.to_vec() }, vault_place());
    let bound = |purpose: &core_pack_api::base::register::Name| Binding { account: Id::of(Purpose::new("proofs.host_test"), &[b"an account"]), destination: Destination { host: MAIL.into(), subdomains: false }, purpose: purpose.clone() };
    let binding = bound(&purposes[0]);
    let placement = Placement::BearerRenewedByClient { issuer: at_issuer, path: "/token".into(), client: RenewalClient::Confidential { id: "stand-in-client".into(), secret: Handle(client.secret) } };
    let login: PutDone = vault.owner(secret_verbs::PUT, &PutArgs { bindings: purposes.iter().map(bound).collect(), placement, paid: false, value: REFRESH.to_vec() }, vault_place());
    let request = OutsideRequest { host: MAIL.into(), method: "POST".into(), path: "/send".into() };
    (vault, Far { issuer, at_the_issuer, mail }, UseArgs { secret: login.secret, binding, request })
}

/// One use of the login: asked, and sent by the ticks that follow.
fn use_once(vault: &mut Vault, login: &UseArgs) -> CallAnswer {
    let answer = vault.owner_answer(secret_verbs::USE, login, vault_place());
    vault.ticks(4);
    answer
}

#[test]
fn a_confidential_client_renews_ahead_of_expiry() {
    let (mut vault, far, login) = renewing();
    done(use_once(&mut vault, &login), &secret_verbs::USE);
    done(use_once(&mut vault, &login), &secret_verbs::USE);
    let asked = far.at_the_issuer.seen();
    assert_eq!(asked.len(), 1, "bought once, with the client's id and secret in the body, and held for the second use");
    assert_eq!(asked[0].body, ASKED, "the issuer is handed the kept value and the client's secret, in the body alone");
    // 50 seconds on, the value of 100 seconds ends within the 60 seconds in force: it is bought again BEFORE the
    // request leaves, and the mail service never had to refuse an old one.
    vault.machine.later(50_000);
    done(use_once(&mut vault, &login), &secret_verbs::USE);
    assert_eq!(far.at_the_issuer.seen().len(), 2, "renewed ahead of its end");
    let sent: Vec<String> = far.mail.seen().iter().map(|seen| seen.header("authorization").unwrap_or("-").to_string()).collect();
    assert_eq!(sent, ["Bearer stand-in-access-0001", "Bearer stand-in-access-0001", "Bearer stand-in-access-0002"], "no request left with a value at its end");
    assert!(far.mail.seen().iter().all(|seen| !holds(&seen.body, CLIENT_SECRET) && seen.headers.iter().all(|(_, value)| !holds(value.as_bytes(), CLIENT_SECRET))), "the client's secret reaches the issuer alone");
}

#[test]
fn after_the_issuer_refuses_the_kept_value_no_further_request_leaves() {
    let (mut vault, far, login) = renewing();
    done(use_once(&mut vault, &login), &secret_verbs::USE);
    far.issuer.ended.store(true, Ordering::SeqCst);
    // The value it holds is due: the renewal is asked, and the issuer says that it ended the login.
    vault.machine.later(90_000);
    let _ = use_once(&mut vault, &login);
    let (asked, sent) = (far.at_the_issuer.seen().len(), far.mail.seen().len());
    assert_eq!((asked, sent), (2, 1), "one renewal was refused, and the request it served did not leave");
    // From the commit that ended the login on, nothing is sent for it: not to the issuer, not to the mail service.
    for _ in 0..2 {
        vault.machine.later(1_000);
        let again = use_once(&mut vault, &login);
        assert!(!matches!(again, CallAnswer::Held { .. }), "{again:?}");
    }
    assert_eq!((far.at_the_issuer.seen().len(), far.mail.seen().len()), (asked, sent), "no further request leaves for an ended login");
    vault.reopen();
    let _ = use_once(&mut vault, &login);
    assert_eq!((far.at_the_issuer.seen().len(), far.mail.seen().len()), (asked, sent), "nor after a close and an open");
    assert!(vault.tables_holding(REFRESH).is_empty() && vault.tables_holding(b"stand-in-access-").is_empty(), "no row holds a value of the login");
}

#[test]
fn a_rotated_refresh_value_is_kept_and_the_old_one_is_not_sent_again() {
    let (mut vault, far, login) = renewing();
    far.issuer.replaces.store(true, Ordering::SeqCst);
    // The first renewal's answer names a new kept value: it is deposited and committed right after the send.
    done(use_once(&mut vault, &login), &secret_verbs::USE);
    // The value it bought is due: the next renewal sends the NEW kept value, and the issuer takes it.
    vault.machine.later(90_000);
    done(use_once(&mut vault, &login), &secret_verbs::USE);
    // After a close and an open the short-lived value is bought again, with the new kept value read from custody.
    vault.reopen();
    done(use_once(&mut vault, &login), &secret_verbs::USE);
    let asked: Vec<Vec<u8>> = far.at_the_issuer.seen().into_iter().map(|seen| seen.body).collect();
    assert_eq!(asked, [ASKED, ASKED_WITH_THE_NEW, ASKED_WITH_THE_NEW], "the old value was sent once, before the issuer replaced it");
    assert_eq!(far.mail.seen().len(), 3, "each use left once, with a value the mail service took");
    assert!(vault.tables_holding(REFRESH).is_empty() && vault.tables_holding(b"stand-in-refresh-0002").is_empty(), "no row holds either kept value in the clear");
}
