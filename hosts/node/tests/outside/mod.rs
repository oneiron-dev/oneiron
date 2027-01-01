//! What leaves the vault through the base host, against services on this machine's loopback. A pack `wire` sends what its
//! caller names (its destination is data): a read inside the act, an effect after its commit, and one whose act waits for
//! the answer. Every login is made up.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_b::secret::{
    LEND, LendArgs, PutArgs, PutDone, REVEAL, RevealArgs, RotateArgs, USE, UseArgs,
};
use core_gate::effect::words::{REQUEST_NOT_DECLARED, SEND_OUTCOME_UNKNOWN};
use core_gate::effect::{IntentOutcome, IntentRow, LookUp, OutsidePort, SendOutcome};
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{Answer as Done, *};
use core_rows::scope::{Moment, Place};
use core_secret::broker::{Binding, Destination, OutsideRequest, Placement};
use core_secret::custody::{LendBasis, LendTarget, RevealBasis};
use core_secret::{LendRecord, SecretId, words};
use core_vault::log::log_place;
use host_node::outside::{Address, CERTIFICATE_REFUSED, NO_TLS_SESSION, Reached, Resolver};
use proofs_harness::recording::Taken;
use proofs_host::{Answer, Authority, Build, Route, Service, Vault, decode, done, holds, refused};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

const ACCESS: &[u8] = b"stand-in-access-0001";
const REFRESH: &[u8] = b"stand-in-refresh-0001";
const MAIL: &str = "mail.example";
const OTHER: &str = "other.example";

const WIRE: Name = Name::new("wire");
const FORM: Name = Name::new("wire.form");
const MARK: Name = Name::new("wire.mark");
const FETCH: Name = Name::new("wire.fetch");
const SEND: Name = Name::new("wire.send");
const ASK: Name = Name::new("wire.ask");
const NESTED: Name = Name::new("wire.nested");
const OUTCOME: Name = Name::new("wire.outcome");
const BEFORE_USE: Name = Name::new("wire.before_use");

fn wire() -> Declaration {
    let mut d = Declaration::new(WIRE, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MARK, MARK, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: MARK,
        guarded: false,
    }];
    let operation = |name, reach| PortOperation::new(name, reach, FORM, FORM);
    let send = operation(SEND, Reach::EffectOutside);
    let port = PortDecl::new(WIRE, FORM, FORM).with(operation(FETCH, Reach::ReadOutside));
    let port = port.with(PortOperation {
        look_up: true,
        ..send
    });
    d.ports_offered = vec![port.with(operation(ASK, Reach::EffectOutside).awaited())];
    let write = |name| VerbDecl::write(name, FORM, FORM, REVERSIBLE_WORK, Undo::OneWay, &[MARK]);
    let calls = |name: Name| write(name.clone()).calling(WIRE, name);
    let mut send = calls(SEND);
    send.on_outcome = Some(OUTCOME);
    let mut outcome = write(OUTCOME);
    outcome.callers = Callers::CoreOnly;
    d.verbs = vec![calls(FETCH), send, calls(ASK), write(NESTED), outcome];
    d.grant_asked.powers = [FETCH, SEND, ASK, NESTED, OUTCOME, USE].into();
    let verbs = vec![VerbPattern::Exact(USE)];
    let at = HookAt::Before(VerbSelector {
        verbs,
        keys: Vec::new(),
    });
    let outcomes = vec![OutcomeKind::Continue, OutcomeKind::Rewrite];
    d.hooks = vec![HookDecl {
        name: BEFORE_USE,
        at,
        actors: Vec::new(),
        priority: 0,
        outcomes,
    }];
    let shape = |method: &str, path: &str, class| RequestShape {
        host: MAIL.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let at_the_login = RequestShape::at_the_bound_logins_destination;
    d.requests.shapes = vec![
        shape("GET", "/messages", RequestClass::Read),
        shape("POST", "/send", RequestClass::Send),
        shape("POST", "/pay", RequestClass::Pay),
        at_the_login("POST", "/in", RequestClass::Send),
    ];
    d
}

fn mark(what: &str) -> RowKey {
    RowKey::new(MARK, what.as_bytes().to_vec())
}

enum Body {
    Installed,
    // A different pin would wrongly accept even a failed lookup.
    AnotherPin,
}

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        let mut pin = wire().pin();
        if matches!(self, Self::AnotherPin) {
            pin.version = Version::new(9, 0, 0);
        }
        pin
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Done, Refusal> {
        assert!(
            matches!(self, Self::Installed),
            "{name} ran under the wrong pin"
        );
        let put =
            |what, value: &Vec<u8>| Batch::new().put(Draft::of(mark(what), MARK, cx.place, value));
        if *name == NESTED {
            return match core.call_verb(&USE, input) {
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Ok(Done::default()),
            };
        }
        let args = decode::<ActInput>(input).args;
        if *name == OUTCOME {
            let batch = match decode::<OutcomeTold>(&args).outcome {
                OutsideOutcome::Sent { answer } => put("outcome", &answer),
                _ => Batch::new(),
            };
            return Ok(Done {
                batch,
                ..Done::default()
            });
        }
        let request: Vec<u8> = decode(&args);
        match core.call_port(&PortCall::new(WIRE, name.clone()), &request, None) {
            PortAnswer::Held(held) => Ok(Done::waiting_on(held)),
            PortAnswer::Journalled(_) => Ok(Done::default()),
            PortAnswer::Refused(refusal) => Err(refusal),
            // The act that waited keeps no word of the answer.
            PortAnswer::Answered(answer) if *name == ASK => {
                let batch = put(
                    "asked",
                    &vec![FarAnswer::read(&answer).unwrap().body.len() as u8],
                );
                Ok(Done {
                    batch,
                    ..Done::default()
                })
            }
            PortAnswer::Answered(output) => Ok(Done {
                batch: put("fetched", &output),
                output,
                ..Done::default()
            }),
            other => panic!("{other:?}"),
        }
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        assert!(
            matches!(self, Self::Installed),
            "hook ran under the wrong pin"
        );
        let mut frame: ActInput = decode(&point.args);
        let mut args: UseArgs = decode(&frame.args);
        if args.request.path != "/rewrite-me" {
            return Ok(vec![HookOutcome::Continue]);
        }
        args.request.path = "/send".into();
        frame.args = postcard::to_allocvec(&args).unwrap();
        Ok(vec![HookOutcome::Rewrite(frame.encode())])
    }
    fn read_look_up(&self, _: &Name, answer: &FarAnswer) -> LookUpVerdict {
        if matches!(self, Self::AnotherPin) || answer.status == 200 {
            LookUpVerdict::Taken(answer.clone())
        } else {
            LookUpVerdict::CannotTell
        }
    }
}

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.outside"), &[b"world"]))
}

fn opened(build: Build) -> Vault {
    let mut vault = Vault::open(build.with_pack(wire(), Body::Installed));
    vault.install(&wire());
    vault
}

fn keep(vault: &mut Vault, host: &str, placement: Placement, value: &[u8]) -> LoginUse {
    let account = Id::of(Purpose::new("test.host.account"), &[host.as_bytes()]);
    let destination = Destination {
        host: host.into(),
        subdomains: false,
    };
    let bind = |purpose| Binding {
        account,
        destination: destination.clone(),
        purpose,
    };
    let bindings = [FETCH, SEND, USE].map(bind).to_vec();
    let put = PutArgs {
        bindings,
        placement,
        paid: false,
        value: value.to_vec(),
    };
    let kept: PutDone = vault.owner(Name::new("secret.put"), &put, log_place());
    LoginUse {
        login: kept.secret.0,
        account,
        destination,
    }
}

fn request(host: &str, method: &str, path: &str, login: Option<&LoginUse>) -> RequestFrame {
    RequestFrame {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        body: b"a private row".to_vec(),
        login: login.cloned(),
        ..RequestFrame::default()
    }
}

fn act(vault: &mut Vault, verb: Name, request: &RequestFrame) -> CallAnswer {
    vault.owner_answer(verb, &request.encode(), place())
}

fn use_of(login: &LoginUse, path: &str) -> UseArgs {
    UseArgs {
        secret: SecretId(login.login),
        binding: Binding {
            account: login.account,
            destination: login.destination.clone(),
            purpose: USE,
        },
        request: OutsideRequest {
            host: MAIL.into(),
            method: "POST".into(),
            path: path.into(),
        },
    }
}

fn journalled(answer: CallAnswer) {
    assert!(
        matches!(&answer,CallAnswer::Done{receipt,..} if receipt.end == ReceiptEnd::IntentWritten),
        "{answer:?}"
    );
}

fn outcomes(vault: &mut Vault) -> (Vec<FarAnswer>, Vec<(Name, String)>) {
    let (mut sent, mut failed) = (vec![], vec![]);
    let intents = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == core_gate::kinds::TABLE_INTENT);
    for (_, row) in intents {
        match row.read_in_form::<IntentRow>().unwrap().outcome {
            Some(IntentOutcome::Sent { answer }) => sent.push(FarAnswer::read(&answer).unwrap()),
            Some(IntentOutcome::Failed { word, why, .. }) => failed.push((word, why)),
            Some(IntentOutcome::NotConfirmed) => panic!("unexpected unconfirmed intent"),
            None => {}
        }
    }
    (sent, failed)
}

#[test]
fn an_effect_that_names_a_login_leaves_only_to_the_destination_its_binding_names() {
    let said = std::str::from_utf8(ACCESS).unwrap();
    let head = format!(
        "HTTP/1.1 429 Slow\r\n\
        Retry-After: 30\r\nSet-Cookie: a-cookie\r\nLocation: /next?echo={said}\r\n\
        X-RateLimit-{said}: 1\r\nServer: made-up\r\nContent-Length: 9\r\n\r\nslow down"
    );
    let slow = Route::new("GET", "/messages", move |_| {
        Answer::as_written(head.clone())
    });
    let queued = Route::new("POST", "/send", |_| Answer::new(202, "queued"));
    let taken = Route::new("POST", "/in", |_| Answer::new(200, "taken"));
    let (mail, other) = (
        Service::start(vec![slow, queued]),
        Service::start(vec![taken]),
    );
    let mut vault = opened(
        Build::default()
            .reaching(MAIL, &mail)
            .reaching(OTHER, &other),
    );
    let to_mail = keep(&mut vault, MAIL, Placement::BearerHeader, ACCESS);
    let to_other = keep(&mut vault, OTHER, Placement::BearerHeader, ACCESS);

    let fetch = RequestFrame {
        query: vec![("q".into(), "is new".into())],
        ..request(MAIL, "GET", "/messages", Some(&to_mail))
    };
    let output = done(act(&mut vault, FETCH, &fetch), &FETCH).0;
    let answer = FarAnswer::read(&output).unwrap();
    assert_eq!(
        (answer.status, answer.body.as_slice()),
        (429, &b"slow down"[..])
    );
    assert_eq!(answer.headers.len(), 2, "{answer:?}");
    assert_eq!(answer.header("retry-after"), Some("30"));
    assert!(answer.header("location").is_some());
    assert!(!holds(&output, ACCESS));
    let seen = mail.seen().remove(0);
    assert_eq!(
        (seen.path.as_str(), seen.header("authorization")),
        (
            "/messages?q=is%20new",
            Some(format!("Bearer {said}").as_str())
        )
    );

    // Refused at the call: a path that is not declared, and the login of one host at another.
    for (host, path, login) in [(MAIL, "/drafts", &to_mail), (OTHER, "/in", &to_mail)] {
        let answer = act(&mut vault, SEND, &request(host, "POST", path, Some(login)));
        assert_eq!(refused(answer).word, REQUEST_NOT_DECLARED);
    }
    let paid = refused(vault.owner_answer(NESTED, &use_of(&to_mail, "/pay"), place()));
    assert_eq!(paid.word, words::PAID_WITHOUT_HOLD);
    let rewritten = refused(vault.owner_answer(USE, &use_of(&to_mail, "/rewrite-me"), log_place()));
    assert_eq!(rewritten.word, core_gate::words::HOOK_REWROTE_OUT_OF_REACH);
    // Refused before the send: a binding the value does not have, and a host the binding does not name.
    let forged = LoginUse {
        destination: to_other.destination.clone(),
        ..to_mail.clone()
    };
    for (host, path, login) in [(OTHER, "/in", &forged), (MAIL, "/send", &to_other)] {
        journalled(act(
            &mut vault,
            SEND,
            &request(host, "POST", path, Some(login)),
        ));
    }
    vault.ticks_and_refusals(3);
    assert_eq!((mail.seen().len(), other.seen().len()), (1, 0));

    journalled(act(
        &mut vault,
        SEND,
        &request(MAIL, "POST", "/send", Some(&to_mail)),
    ));
    assert_eq!(mail.seen().len(), 1);
    vault.tick_after(100);
    vault.reopen();
    vault.ticks_and_refusals(5);
    assert_eq!((mail.seen().len(), other.seen().len()), (2, 0));
    assert_eq!(mail.seen()[1].body, b"a private row");
    let (sent, failed) = outcomes(&mut vault);
    assert_eq!(
        sent,
        [FarAnswer {
            status: 202,
            ..FarAnswer::default()
        }]
    );
    assert_eq!(failed.len(), 2, "{failed:?}");
    for word in [words::BINDING_NOT_ON_RECORD, words::WRONG_DESTINATION] {
        assert!(failed.iter().any(|(w, _)| *w == word), "{failed:?}");
    }
    let marks = vault.rows_of::<Vec<u8>>(&MARK);
    let heard = marks.iter().filter_map(|mark| FarAnswer::read(mark));
    assert_eq!(heard.filter(|answer| answer.body == b"queued").count(), 1);
    assert!(
        vault.tables_holding(ACCESS).is_empty() && vault.tables_holding(b"a-cookie").is_empty()
    );
}

#[test]
fn a_forced_renewal_leaves_neither_value_in_a_row_in_the_bodys_answer_or_in_a_receipt() {
    let issued = std::sync::atomic::AtomicUsize::new(1);
    let token = Route::new("POST", "/token", move |_| {
        let nth = issued.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Answer::new(
            200,
            format!("{{\"access_token\": \"stand-in-access-{nth:04}\", \"expires_in\": 3599}}"),
        )
    });
    let messages = Route::new("GET", "/messages", |seen| {
        match seen.header("authorization") {
            Some("Bearer stand-in-access-0001") => Answer::new(401, "no"),
            said => Answer::new(200, format!("two new for {said:?}")),
        }
    });
    let service = Service::start(vec![token, messages]);
    let mut vault = opened(
        Build::default()
            .reaching(MAIL, &service)
            .reaching(OTHER, &service),
    );
    let issuer = Destination {
        host: OTHER.into(),
        subdomains: false,
    };
    let placement = Placement::BearerRenewed {
        issuer,
        path: "/token".into(),
    };
    let login = keep(&mut vault, MAIL, placement, REFRESH);
    let fetch = |vault: &mut Vault| {
        let answer = act(
            vault,
            FETCH,
            &request(MAIL, "GET", "/messages", Some(&login)),
        );
        let told = format!("{answer:?}");
        let output = done(answer, &FETCH).0;
        assert_eq!(FarAnswer::read(&output).unwrap().status, 200);
        assert!(!holds(&output, b"stand-in-") && !told.contains("stand-in-"));
    };
    fetch(&mut vault);
    let rotate = RotateArgs {
        secret: SecretId(login.login),
        value: b"stand-in-refresh-0002".to_vec(),
    };
    let verb = Name::new("secret.rotate");
    done(
        vault.owner_answer(verb.clone(), &rotate, log_place()),
        &verb,
    );
    fetch(&mut vault);
    let seen = service
        .seen()
        .into_iter()
        .map(|seen| match seen.header("authorization") {
            Some(login) => login.to_owned(),
            None => String::from_utf8(seen.body.clone()).unwrap(),
        });
    let bought = "grant_type=refresh_token&refresh_token=stand-in-refresh-000";
    let used = "Bearer stand-in-access-000";
    let expected = [
        (bought, 1),
        (used, 1),
        (bought, 1),
        (used, 2),
        (bought, 2),
        (used, 3),
    ];
    assert!(seen.eq(expected.map(|(what, n)| format!("{what}{n}"))));
    assert!(vault.tables_holding(b"stand-in-").is_empty());
}

#[test]
fn a_lends_bytes_reach_the_sandbox_only_and_its_clean_up_is_seen_done_through_it() {
    let (sandbox, recipient) = (Taken::default(), Taken::default());
    let (lent, revealed) = (sandbox.clone(), recipient.clone());
    let mut vault = opened(Build::default().opening_with(move |opening| {
        opening.ports.sandbox = Some(Box::new(lent.clone()));
        opening.ports.reveal_recipient = Some(Box::new(revealed.clone()));
    }));
    let secret = SecretId(keep(&mut vault, MAIL, Placement::BearerHeader, ACCESS).login);
    let id = |what: &str| Id::of(Purpose::new("test.host.outside"), &[what.as_bytes()]);
    let (yes, until) = (id("the Owner's yes"), Moment(vault.now() + 50_000));
    let (holder, target) = (id("the holder"), LendTarget::Sandbox(id("the sandbox")));
    let lend = LendArgs {
        secret,
        holder,
        target,
        until,
        basis: LendBasis::OwnerYes(yes),
    };
    let reveal = RevealArgs {
        secret,
        why: "the Owner reads it".into(),
        basis: RevealBasis::OwnerYes(yes),
    };
    let lent = done(vault.owner_answer(LEND, &lend, log_place()), &LEND).0;
    let revealed = done(vault.owner_answer(REVEAL, &reveal, log_place()), &REVEAL).0;
    assert_eq!(
        (sandbox.bytes(), recipient.bytes()),
        (vec![ACCESS.to_vec()], vec![ACCESS.to_vec()])
    );
    assert!(!holds(&lent, ACCESS) && !holds(&revealed, ACCESS));
    vault.tick_after(60_000);
    vault.tick_after(1);
    assert_eq!(sandbox.asked_about_cleanup(), 1);
    for cleaned in [false, true] {
        if cleaned {
            sandbox.see_cleanup_done();
            vault.tick_after(1);
        }
        let lends = vault.rows_of::<LendRecord>(&core_secret::custody::TABLE_LEND);
        assert!(
            lends.len() == 1
                && lends[0].cleaned_up == cleaned
                && lends[0].cleanup_owed() != cleaned,
            "{lends:?}"
        );
        assert!(vault.tables_holding(ACCESS).is_empty());
        vault.reopen();
    }
    assert_eq!(sandbox.bytes().len(), 1);
}

#[test]
fn t5_a_second_machine_that_receives_the_intent_sends_nothing_and_holds_only_its_digest_and_its_status()
 {
    let service = Service::start(vec![Route::new("POST", "/send", |_| {
        Answer::new(200, "a word of the answer")
    })]);
    let mut first = opened(Build::default().reaching(MAIL, &service));
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let answer = act(&mut first, ASK, &request(MAIL, "POST", "/send", None));
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    first.exchange_with(&mut second);
    second.ticks(3);
    assert_eq!(service.seen().len(), 0);
    first.machine.later(1_000);
    let report = first.host().tick(TickBudget { max_steps: 1 });
    assert!(
        report
            .receipts
            .iter()
            .any(|receipt| receipt.end == ReceiptEnd::OutcomeRecorded),
        "{report:?}"
    );
    first.reopen();
    first.ticks(5);
    first.exchange_with(&mut second);
    second.ticks(3);
    assert_eq!(service.seen().len(), 1);
    assert_eq!(
        first.rows_of::<Vec<u8>>(&MARK),
        [vec![b"a word of the answer".len() as u8]]
    );
    for vault in [&mut first, &mut second] {
        assert!(
            vault.tables_holding(b"a word of the answer").is_empty()
                && vault.tables_holding(b"a private row").is_empty()
        );
    }
}

struct StopsAtTheSend;

impl OutsidePort for StopsAtTheSend {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        std::panic::resume_unwind(Box::new("the machine stopped"))
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

fn stopped_at_the_send(service: &Service) -> Vault {
    let build = Build::default()
        .reaching(MAIL, service)
        .with_outside(WIRE, Arc::new(StopsAtTheSend));
    let mut vault = opened(build);
    vault.keep_what_was_sent();
    let look_up = LookUpFrame {
        method: "GET".into(),
        path: "/messages".into(),
        query: vec![("q".into(), "id:7".into())],
        headers: Vec::new(),
    };
    let send = RequestFrame {
        look_up: Some(look_up),
        ..request(MAIL, "POST", "/send", None)
    };
    journalled(act(&mut vault, SEND, &send));
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| vault.ticks(1)));
    assert_eq!(
        stopped.unwrap_err().downcast_ref::<&str>(),
        Some(&"the machine stopped")
    );
    vault.build.outside.clear();
    vault
}

#[test]
fn a_look_up_of_the_packs_own_is_asked_after_a_stop_and_a_reopen() {
    let found = Route::new("GET", "/messages", |_| Answer::new(200, "found"));
    let service = Service::start(vec![found]);
    let mut vault = stopped_at_the_send(&service);
    vault.reopen();
    let receipts = vault.ticks(4);
    let unknown = Some(SEND_OUTCOME_UNKNOWN);
    assert!(!receipts.iter().any(|receipt| receipt.word == unknown));
    let seen = service.seen();
    assert_eq!(
        (seen.len(), seen[0].path.as_str()),
        (1, "/messages?q=id%3A7")
    );
    let found = FarAnswer {
        status: 200,
        body: b"found".to_vec(),
        ..FarAnswer::default()
    };
    assert_eq!(outcomes(&mut vault), (vec![found], vec![]));
}

#[test]
fn a_look_up_is_read_by_the_body_that_sent_alone() {
    for (status, switched_off) in [(503, false), (200, true)] {
        let answer = Route::new("GET", "/messages", move |_| Answer::new(status, "words"));
        let service = Service::start(vec![answer]);
        let mut vault = stopped_at_the_send(&service);
        vault.build.bodies.insert(0, Arc::new(Body::AnotherPin));
        vault.reopen();
        if switched_off {
            let off = Name::new("pack.switch_off");
            let answer = vault.owner_answer(off.clone(), &WIRE, log_place());
            vault.done_or_confirmed(answer, &off);
        }
        let receipts = vault.ticks(4);
        let asked = |receipt: &Receipt| {
            receipt.end == ReceiptEnd::Held && receipt.word == Some(SEND_OUTCOME_UNKNOWN)
        };
        assert!(receipts.iter().any(asked), "{receipts:?}");
        assert!(service.seen().iter().all(|seen| seen.method == "GET"));
        assert_eq!(outcomes(&mut vault), (vec![], vec![]));
    }
}

#[test]
fn b5_notifier_and_secret_hands_ask_reaches_owner_sink_and_retries_on_failure() {
    use core_checkin::port::Notifier;
    use core_pack_api::decls::grant::Holder;
    use host_node::ask_notifier::{AskNotifier, AskSink};
    use proofs_host::{CheckinNotice, NoticeDelivery, WORK_NOTICE};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Chat(Mutex<Vec<CheckinNotice>>);

    impl AskSink for Chat {
        fn deliver(&self, notice: &CheckinNotice) -> NoticeDelivery {
            let mut attempts = self.0.lock().unwrap();
            attempts.push(notice.clone());
            if attempts.len() == 1 {
                NoticeDelivery::NotSent
            } else {
                NoticeDelivery::Sent
            }
        }
    }

    let mut vault = Vault::open(Build::default());
    let owner = vault.owner_person();
    let secret = SecretId(vault.keep_login(owner.0, MAIL, &[USE], ACCESS));
    let reader = vault.let_in("Reader", None);
    let grant = vault.grant(
        Holder::person(reader.person),
        None,
        &[REVEAL],
        proofs_host::Reach::Vault,
    );
    vault.always_ask_for(core_checkin::classes::OUTBOUND_SEND, reader.person);
    let chat = Arc::new(Chat::default());
    let notifier = Arc::new(AskNotifier::with_sink(chat.clone()));
    let port = notifier.clone();
    vault.build = Build::default().opening_with(move |opening| {
        opening.ports.notifier = Some(port.clone());
    });
    vault.reopen();
    assert!(vault.host().ask_notifier().is_none());
    let reveal = RevealArgs {
        secret,
        why: "private request text".into(),
        basis: RevealBasis::CoveringGrant(grant.0),
    };
    let answer = vault.call_as(&reader.key, REVEAL, &reveal, log_place());
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1);
    let ask = &asks[0];
    let owed = |vault: &mut Vault| {
        vault
            .host()
            .gate()
            .store_snapshot()
            .markers(&WORK_NOTICE)
            .len()
    };
    vault.tick_after(1);
    assert_eq!(owed(&mut vault), 1);
    assert!(notifier.recent().is_empty());
    vault.tick_after(1);
    assert_eq!(owed(&mut vault), 0);
    vault.tick_after(1);
    let attempts = chat.0.lock().unwrap();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0], attempts[1]);
    let notice = &attempts[1];
    assert_eq!(notice.to, [owner]);
    assert_eq!(
        (notice.ask, notice.rung, notice.effect),
        (ask.ask, ask.rung, ask.effect)
    );
    assert_eq!(notice.class, ask.class);
    assert_eq!(notifier.recent(), [notice.clone()]);
    assert_eq!(notifier.drain(), [notice.clone()]);
    assert!(notifier.recent().is_empty());
    let sent = postcard::to_allocvec(notice).unwrap();
    assert!(!holds(&sent, ACCESS) && !holds(&sent, reveal.why.as_bytes()));

    let local = AskNotifier::new();
    let mut notice = notice.clone();
    for rung in 0..=256 {
        notice.rung = rung;
        assert_eq!(local.send(&notice), NoticeDelivery::Sent);
    }
    let recent = local.recent();
    assert!(recent.iter().map(|n| n.rung).eq(1..=256));
    assert_eq!(local.drain(), recent);
    assert!(local.recent().is_empty());
}

#[test]
fn b5_notifier_and_secret_hands_default_host_lends_cleans_up_and_reveals_with_zero_output_leak() {
    use core_gate::core_body::part_b::secret::LendMade;
    use core_secret::custody::{TABLE_LEND, WORK_LEND_CLEANUP};
    use std::fs;

    let mut vault = Vault::open(Build::default());
    let owner = vault.owner_person().0;
    let secret = SecretId(vault.keep_login(owner, MAIL, &[USE], ACCESS));
    let hands = vault.host().secret_hands().clone();
    let sandbox = proofs_host::host_account("sandbox");
    let path = vault.machine.keys().join("lent-secrets/login");
    let until = Moment(vault.now() + 50_000);
    let checked = |answer, verb: Name| {
        let (output, receipt) = done(answer, &verb);
        assert!(!holds(&output, ACCESS));
        assert!(!holds(&postcard::to_allocvec(&receipt).unwrap(), ACCESS));
        output
    };
    let mut lend = |target| {
        let args = LendArgs {
            secret,
            holder: owner,
            target,
            until,
            basis: LendBasis::OwnerYes(owner),
        };
        let output = checked(vault.owner_answer(LEND, &args, log_place()), LEND);
        decode::<LendMade>(&output)
    };
    let made = lend(LendTarget::Sandbox(sandbox));
    assert_eq!(
        hands
            .read_sandbox_lend(sandbox, made.lend)
            .unwrap()
            .as_slice(),
        ACCESS
    );
    assert!(!path.exists());
    lend(LendTarget::File(path.to_str().unwrap().into()));
    assert_eq!(fs::read(&path).unwrap(), ACCESS);
    let reveal = RevealArgs {
        secret,
        why: "read once".into(),
        basis: RevealBasis::OwnerYes(owner),
    };
    checked(vault.owner_answer(REVEAL, &reveal, log_place()), REVEAL);
    assert_eq!(
        hands
            .take_revealed(secret, made.version)
            .unwrap()
            .as_slice(),
        ACCESS
    );
    assert!(hands.take_revealed(secret, made.version).is_none());
    assert!(vault.host().ask_notifier().unwrap().recent().is_empty());

    // An extra link prevents safe erasure. Only the memory lend may be marked clean yet.
    let alias = path.with_extension("alias");
    fs::hard_link(&path, &alias).unwrap();
    vault.tick_after(60_000);
    vault.tick_after(1);
    assert!(!hands.drop_sandbox_lend(made.lend));
    assert_eq!(fs::read(&path).unwrap(), ACCESS);
    assert_eq!(vault.markers_and_reopen(&WORK_LEND_CLEANUP), 1);
    fs::remove_file(alias).unwrap();
    let receipts = vault.ticks(3);
    assert!(!holds(&postcard::to_allocvec(&receipts).unwrap(), ACCESS));
    assert_eq!(
        fs::symlink_metadata(&path).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    let records = vault.rows_of::<LendRecord>(&TABLE_LEND);
    assert_eq!(records.len(), 2);
    assert!(records.iter().all(|row| row.cleaned_up));
    assert!(vault.tables_holding(ACCESS).is_empty());
}

#[test]
fn a_certificate_of_an_unknown_authority_for_another_name_or_out_of_its_time_fails_the_send_and_no_byte_of_the_request_leaves()
 {
    let (trusted, unknown) = (Authority::new(), Authority::new());
    let chunks = "HTTP/1.1 200 -\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nque\r\n3;made-up=1\r\nued\r\n0\r\nX-Made-Up: one\r\n\r\n";
    let sends = || {
        vec![Route::new("POST", "/send", move |_| {
            Answer::as_written(chunks)
        })]
    };
    let over_tls = |shows| Service::start_over_tls(sends(), shows);
    let mut vault = opened(Build::default());
    vault.keep_what_was_sent();
    let login = keep(&mut vault, MAIL, Placement::BearerHeader, ACCESS);
    let far_sides = [
        (
            "no authority this host trusts",
            over_tls(unknown.certificate_for(MAIL)),
        ),
        (
            "not for the destination's name",
            over_tls(trusted.certificate_for(OTHER)),
        ),
        (
            "not for the destination's name",
            over_tls(trusted.certificate_for("127.0.0.1")),
        ),
        (
            "out of its time",
            over_tls(trusted.expired_certificate_for(MAIL)),
        ),
        (NO_TLS_SESSION, Service::start(sends())),
    ];
    let good = over_tls(trusted.certificate_for(MAIL));
    vault.build.network.more_trusted_roots = vec![trusted.root()];
    // Nothing listens at the first address of the name.
    let addresses = vec![
        IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
    ];
    vault.build.network.resolver = Resolver::Fixed([(MAIL.into(), addresses)].into());
    let beyond = Address::Fixed("192.0.2.1:443".parse().unwrap());
    let resolved = |service: &Service| Address::ResolvedAtPort(service.address().port());
    let led = far_sides
        .iter()
        .map(|(_, service)| (resolved(service), true))
        .chain([(beyond, false), (resolved(&good), true)]);
    for (address, over_tls) in led {
        let reached = Reached {
            address,
            look_up: None,
            over_tls,
            leaves_in_the_clear_beyond_this_machine: false,
        };
        vault.build.network.leads_to = [(MAIL.into(), reached)].into();
        vault.build.network.deadline = Duration::from_secs(2);
        vault.reopen();
        journalled(vault.owner_answer(USE, &use_of(&login, "/send"), log_place()));
        vault.ticks(3);
    }
    let (sent, failed) = outcomes(&mut vault);
    let mut whys: Vec<_> = failed.into_iter().map(|(_, why)| why).collect();
    assert_eq!(whys.len(), far_sides.len() + 1, "{whys:?}");
    assert_eq!(
        whys.iter()
            .filter(|why| why.contains(CERTIFICATE_REFUSED))
            .count(),
        4
    );
    for (reason, service) in &far_sides {
        let i = whys
            .iter()
            .position(|why| why.contains(reason))
            .unwrap_or_else(|| panic!("{reason}: {whys:?}"));
        whys.swap_remove(i);
        let heard = service.heard_without_a_session();
        assert!(service.seen().is_empty() && heard.len() <= 1);
        assert!(
            !heard
                .iter()
                .any(|heard| holds(heard, ACCESS) || holds(heard, b"/send"))
        );
    }
    assert!(
        matches!(&whys[..], [why] if why.contains("`over_tls`")),
        "{whys:?}"
    );
    let queued = FarAnswer {
        status: 200,
        body: b"queued".to_vec(),
        ..FarAnswer::default()
    };
    assert_eq!(sent, [queued]);
    assert_eq!(
        (good.seen().len(), good.seen()[0].header("host")),
        (1, Some(MAIL))
    );
}
