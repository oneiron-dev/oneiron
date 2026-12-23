//! What an outside pack takes with no limit set, and that a number the Owner sets still binds: a page of more than
//! 20 MB read through the program itself, and a mail whose body is 100,000 bytes sent from a vault with `mail`.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, Recipient, RecipientRole};
use host_home as _;
use host_node::door;
use pack_mail::forms::{
    AccountSeen, ConnectArgs, DraftArgs, DraftOutput, DraftView, OutgoingRef, OutgoingState,
    SendArgs,
};
use pack_mail::wire::gmail;
use pack_mail::{SERVICE_GMAIL, account_id, keys, parse, verbs, words};
use proofs_host::program::{Home, shown, tagged};
use proofs_host::{Answer, Build, Route, Service, Vault, done, refused};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAX_BYTES: &str = "web.fetch.max_bytes";
const FLOOR: &str = "web.destinations.floor";
const ADDRESS: &str = "ann@example.com";

/// The paragraphs of a page of more than 20 MB, each sentence with a number of its own.
fn long_page() -> Vec<String> {
    let sentence = |p: u32, s: u32| {
        format!("sentence {s} of part {p} counts the herons that stand at the weir this morning")
    };
    let paragraph = |p: u32| -> Vec<String> { (0..1_500).map(|s| sentence(p, s)).collect() };
    (0..200).map(|p| paragraph(p).join(", ")).collect()
}

/// `web.fetch.max_bytes` through the program: with nothing set neither the pack nor the host that reads the answer
/// holds the page to a number, and every word of it comes back in its order.
#[test]
fn a_page_of_20_megabytes_comes_back_whole_until_the_owner_sets_a_bound() {
    let written = long_page();
    let html = format!(
        "<html><head><title>Herons</title></head><body><article><p>{}</p></article></body></html>",
        written.join("</p><p>")
    );
    assert!(html.len() > 20 << 20, "{} bytes", html.len());
    let page = Route::new("GET", "/herons", move |_| Answer::new(200, html.clone()));
    let service = Service::start(vec![page]);
    let led = format!("pages.example.com={}", service.address());
    let home = Home::with_flags(&["web"], &["--reach", &led]);

    // The stand-in listens on this machine's loopback, which the floor holds: no limit, and the Owner takes it off.
    let floor = home.setting(FLOOR);
    let held = floor.as_array().expect("the floor is a list").iter();
    let kept: Vec<&Value> = held.filter(|entry| **entry != "127.0.0.0/8").collect();
    home.set(FLOOR, tagged(&json!(kept)));

    let fetch = json!({"address": "http://pages.example.com/herons"});
    let read = home.owner("web.fetch", fetch.clone());
    let text = read["text"].as_str().expect("the page's text");
    let words = written.iter().flat_map(|part| part.split_whitespace());
    assert!(
        text.split_whitespace().eq(words),
        "{} bytes came back",
        text.len()
    );

    home.set(MAX_BYTES, tagged(&json!(20_000_000)));
    let call = json!({
        "verb": "web.fetch",
        "args": fetch,
        "place": home.place,
        "call": door::fresh_name(),
    });
    let told = shown(&home.ask("call", call));
    assert!(
        told.contains("web.no_renderer_succeeded") && told.contains(MAX_BYTES),
        "{told}"
    );
}

/// A route of the stand-in mail service that always answers `answer`.
fn always(method: &str, path: &str, answer: Value) -> Route {
    let path = format!("/gmail/v1/users/me/{path}");
    Route::new(method, &path, move |_| Answer::new(200, answer.to_string()))
}

/// The world the mail account is connected in.
fn world() -> Place {
    Place::whole_world(Id::of(Purpose::new("home.limits_test"), &[b"a world"]))
}

/// A draft of these words to Bob, as it stands.
fn drafted(vault: &mut Vault, text: &str) -> DraftView {
    let draft = DraftArgs {
        outgoing: None,
        account: account_id(&SERVICE_GMAIL, ADDRESS),
        recipients: vec![Recipient {
            role: RecipientRole::To,
            address: "bob@example.org".into(),
        }],
        subject: "The count at the weir".into(),
        text: text.into(),
        answers: None,
    };
    let put: DraftOutput = vault.owner(verbs::DRAFT_PUT, &draft, world());
    read(vault, put.outgoing)
}

fn read(vault: &mut Vault, outgoing: Id) -> DraftView {
    vault.owner(verbs::DRAFT_READ, &OutgoingRef { outgoing }, world())
}

/// The Owner sends the draft as he read it.
fn send(vault: &mut Vault, draft: &DraftView) -> CallAnswer {
    let approved = SendArgs {
        outgoing: draft.outgoing,
        version: draft.version,
        draft_version: draft.draft_version,
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&approved).expect("plain data"),
        recipients: draft.recipients.clone(),
        ..ActInput::default()
    };
    vault.owner_frame(verbs::MESSAGE_SEND, frame, world())
}

/// The messages the service took for sending, as mail reads them.
fn taken(service: &Service) -> Vec<parse::ParsedMessage> {
    let seen = service.seen().into_iter();
    seen.filter(|request| request.method == "POST")
        .map(|request| {
            let sent: Value = serde_json::from_slice(&request.body).expect("JSON");
            let raw = parse::base64_bytes(sent["raw"].as_str().expect("the message"));
            parse::parse_message_within(&raw.expect("base64"), &parse::ParseBounds::DEFAULT)
                .expect("mail")
        })
        .collect()
}

/// `mail.send.bounds`: with nothing set a body of 100,000 bytes leaves as any other does, and a bound the Owner sets
/// on the body refuses the same words.
#[test]
fn a_mail_of_100000_bytes_goes_out_until_the_owner_sets_a_bound() {
    let profile = json!({
        "emailAddress": ADDRESS,
        "messagesTotal": 0,
        "threadsTotal": 0,
        "historyId": "1",
    });
    let sent = json!({"id": "sent1", "threadId": "t1", "labelIds": ["SENT"]});
    let service = Service::start(vec![
        always("GET", "profile", profile),
        always("POST", "messages/send", sent),
    ]);
    let build = Build::default()
        .with_pack(pack_mail::declaration(), pack_mail::body())
        .reaching(gmail::HOST, &service);
    let mut vault = Vault::open(build);
    vault.install(&pack_mail::declaration());
    let account = account_id(&SERVICE_GMAIL, ADDRESS);
    let used_by = [verbs::MESSAGE_SEND];
    let login = vault.keep_login(account, gmail::HOST, &used_by, b"stand-in-token-0001");
    let connect = ConnectArgs {
        address: ADDRESS.into(),
        service: SERVICE_GMAIL,
        login,
    };
    let account: AccountSeen = vault.owner(verbs::ACCOUNT_CONNECT, &connect, world());
    assert!(account.connected);

    let line = "Fourteen herons stood at the weir this morning.\n";
    let body: String = line.chars().cycle().take(100_000).collect();
    let draft = drafted(&mut vault, &body);
    done(send(&mut vault, &draft), &verbs::MESSAGE_SEND);
    vault.ticks(6);
    let took = taken(&service);
    let [message] = took.as_slice() else {
        panic!("one message left: {}", took.len())
    };
    assert!(message.text == body, "{} bytes left", message.text.len());
    assert_eq!(read(&mut vault, draft.outgoing).state, OutgoingState::Sent);

    let bounds = BTreeMap::from([("body".to_owned(), Setting::Int(65_536))]);
    vault.put_setting(keys::SEND_BOUNDS, Setting::Map(bounds));
    let draft = drafted(&mut vault, &body);
    let refusal = refused(send(&mut vault, &draft));
    assert_eq!(refusal.word, words::MESSAGE_UNREADABLE);
    assert!(refusal.why.contains("the body is too long"), "{refusal}");
    assert_eq!(taken(&service).len(), 1, "nothing more left");
}
