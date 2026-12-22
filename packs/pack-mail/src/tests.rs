//! The pack's own tests, run alone: the declaration, the table of request classes against the requests the wire
//! shapes, the keys with their marks, and the reading of the mail service's answers. The pack in a real vault is
//! `tests/mail/gate_g2.rs` and `tests/mail/real_vault.rs`.

use crate::declaration::defaults;
use crate::wire::gmail;
use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::decls::setting::{SetBy, Value};
use core_pack_api::{Access, Callers, CompiledBody, Declaration, FarAnswer, NameTable, NameTables, Reach, RequestFrame};

/// The names the core owns that the pack uses: Check-in's classes and Grant's read power.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => [core_pack_api::decls::grant::powers::READ, core_pack_api::decls::grant::powers::DELETE].contains(name),
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the mail pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ERROR_WORDS {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// The promises the Gate's door holds a sending pack to, read off the declaration: every operation a verb calls
/// is one the port offers; the reads are reads outside; the send is an effect outside that declares a look-up,
/// reads its recipients from the frame, asks as an outbound send and names an entry only the core calls; the job
/// is a verb of its own name that is reversible work and not one-way, so it runs with no ask.
#[test]
fn the_port_its_operations_and_the_verbs_that_call_them_are_declared_as_the_gate_reads_them() {
    let decl = declaration();
    let port = &decl.ports_offered[0];
    for verb in &decl.verbs {
        for call in &verb.ports {
            assert!(call.port == ports::SERVICE && port.operation(&call.operation).is_some(), "{} calls {}", verb.name, call.operation);
        }
    }
    let reach = |operation: &Name| port.operation(operation).expect("declared").reach;
    assert!([ports::ANCHOR, ports::LIST, ports::GET, ports::HISTORY].iter().all(|operation| reach(operation) == Reach::ReadOutside));
    let send_operation = port.operation(&ports::SEND).expect("declared");
    assert!(send_operation.reach == Reach::EffectOutside && send_operation.look_up && !send_operation.safe_to_repeat);
    let verb = |name: &Name| decl.verbs.iter().find(|v| &v.name == name).expect("declared");
    let send = verb(&verbs::MESSAGE_SEND);
    assert!(send.reads_recipients && send.on_outcome == Some(verbs::MESSAGE_OUTCOME) && send.holds_on_silence());
    assert!(matches!(&send.access, Access::Write { class, .. } if class == &classes::OUTBOUND_SEND));
    let outcome = verb(&verbs::MESSAGE_OUTCOME);
    assert!(outcome.callers == Callers::CoreOnly && matches!(&outcome.access, Access::Write { class, .. } if class == &classes::STANDING_GRANT_WORK), "the outcome entry is an entry only the core calls, of that class");
    let job = verb(&JOB_FETCH);
    assert!(matches!(&job.access, Access::Write { class, undo } if class == &classes::REVERSIBLE_WORK && *undo != core_pack_api::Undo::OneWay));
    assert!(decl.jobs.iter().any(|j| j.name == JOB_FETCH) && decl.grant_asked.powers.contains(&JOB_FETCH) && decl.grant_asked.powers.contains(&verbs::MESSAGE_OUTCOME));
    assert!(decl.effects.iter().all(|effect| !effect.guarded), "the outcome entry and the job reach no guarded effect");
}

/// The door "a read outside leaves only as a read": every request the wire shapes is taken by exactly one row of
/// the table, with its class; no row covers another.
#[test]
fn every_request_the_wire_shapes_is_listed_once_with_its_class() {
    let table = gmail::requests();
    let shaped: Vec<(RequestFrame, RequestClass)> = vec![
        (gmail::profile(), RequestClass::Read),
        (gmail::list(100, Some(1_796_000_000), Some("2")), RequestClass::Read),
        (gmail::message("18c2f0a1b3d4e5f6").expect("a plain id"), RequestClass::Read),
        (gmail::history("100", None).expect("a history id"), RequestClass::Read),
        (gmail::search("from:bob (herons OR egrets)", 20, None).expect("a balanced query"), RequestClass::Read),
        (gmail::send(b"From: a@example.com\r\n\r\nhello", Some("t1"), "abc@example.com"), RequestClass::Send),
    ];
    // The look-up a send carries is asked as a request of its own: the search of the sent mail, class read.
    let look_up = shaped.last().and_then(|(send, _)| send.look_up_request()).expect("a send carries its look-up");
    assert_eq!((look_up.method.as_str(), look_up.query[0].1.as_str(), look_up.body.len()), ("GET", "rfc822msgid:abc@example.com", 0));
    let shaped: Vec<(RequestFrame, RequestClass)> = shaped.into_iter().chain([(look_up, RequestClass::Read)]).collect();
    for (request, class) in &shaped {
        let rows: Vec<_> = table.shapes.iter().filter(|row| row.host == request.host && row.method == request.method && core_secret::broker::path_matches(&row.path, &request.path)).collect();
        assert_eq!(rows.iter().map(|row| row.class).collect::<Vec<_>>(), [*class], "{} {}", request.method, request.path);
        assert!(request.login.is_none() && !request.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("authorization")), "the wire names no login and writes no login header");
    }
    assert!(table.shapes.iter().all(|row| shaped.iter().any(|(request, _)| row.method == request.method && core_secret::broker::path_matches(&row.path, &request.path))), "no row of the table is for a request the wire does not shape");
    assert!(gmail::message("../profile").is_none() && gmail::history("abc", None).is_none(), "an id that is not plain is not put in a path");
    assert!(gmail::search("herons) OR (in:trash", 20, None).is_none() && gmail::search("(herons", 20, None).is_none(), "a query that would close the wire's group is not asked");
}

/// The owner's ruling: every Setting carries one mark. What is copied, how far back, how often and at what pace
/// are normal; the two keys that widen who may read a mailbox start risky, and both are off. Every default is
/// today's value of the old code.
#[test]
fn every_key_has_todays_value_as_its_default_and_the_two_that_widen_who_reads_a_mailbox_start_risky() {
    let decl = declaration();
    let risky: Vec<&Name> = decl.keys.iter().filter(|key| key.set_by == SetBy::Risky).map(|key| &key.name).collect();
    assert_eq!(
        risky,
        [
            &keys::COPY_FORGET_WHEN_SERVICE_DELETES,
            &keys::EXPORT_MEMBERS_MAILBOXES,
            &keys::SEARCH_ORGANISATION_WIDE,
        ]
    );
    let default = |name: &Name| decl.keys.iter().find(|key| &key.name == name).expect("declared").default.clone();
    assert_eq!((default(&keys::EXPORT_MEMBERS_MAILBOXES), default(&keys::SEARCH_ORGANISATION_WIDE)), (Value::Bool(false), Value::Bool(false)));
    assert_eq!(default(&keys::COPY_SKIP_LABELS), Value::List(vec![Value::Text("SPAM".into()), Value::Text("TRASH".into())]), "Trash and spam are not copied");
    assert_eq!(default(&keys::COPY_FORGET_WHEN_SERVICE_DELETES), Value::Bool(false), "a copy the service deleted is kept");
    for (key, value) in [(keys::REPLY_MAX_RECIPIENTS, 50), (keys::COPY_PAGE_SIZE, defaults::PAGE_SIZE), (keys::PACE_UNITS_A_MINUTE, 6_000), (keys::PACE_COPY_UNITS_A_MINUTE, 4_500), (keys::PACE_MEGABYTES_A_DAY, 2_500), (keys::PACE_UNITS_A_DAY, 6_480_000), (keys::PACE_REST_AFTER_RATE_LIMIT_MS, 60_000)] {
        assert_eq!(default(&key), Value::Int(value), "{key}");
    }
    let ceiling = decl.keys.iter().find(|key| key.name == keys::REPLY_MAX_RECIPIENTS).expect("declared");
    assert_eq!((&ceiling.strictest, ceiling.rule), (&Value::Int(1), core_pack_api::decls::setting::CompareRule::SmallerIsStricter), "fewer recipients is stricter, down to a reply to one");
    assert!(decl.keys.iter().all(|key| key.name.is_under(&PACK) && !key.name.as_str().contains("undo_window")), "mail owns no send window: undo send is one Setting of the core's");
}

fn answer(status: u16, body: &str) -> FarAnswer {
    FarAnswer { status, body: body.as_bytes().to_vec(), ..Default::default() }
}

/// The door "an answer is read by the pack whatever its status": Gmail's shapes read as values, a message that is
/// gone reads as none, an anchor too old, a refused login and "too many requests" each end in the pack's own word.
#[test]
fn the_mail_services_answers_read_as_values_and_its_refusals_end_in_the_packs_words() {
    assert_eq!(gmail::read_profile(&answer(200, r#"{"emailAddress":"ann@example.com","historyId":"100"}"#)).map(|p| p.anchor), Ok("100".to_string()));
    let listed = gmail::read_list(&answer(200, r#"{"messages":[{"id":"m1","threadId":"t1"},{"id":"m2"}],"nextPageToken":"2"}"#)).expect("a listing");
    assert_eq!((listed.ids, listed.next), (vec!["m1".to_string(), "m2".to_string()], Some("2".to_string())));
    assert_eq!(gmail::read_list(&answer(200, r#"{"resultSizeEstimate":0}"#)).map(|l| l.ids.len()), Ok(0), "an empty mailbox lists nothing");
    let message = gmail::read_message(&answer(200, &format!(r#"{{"id":"m1","threadId":"t1","labelIds":["INBOX"],"raw":"{}"}}"#, parse::base64_url(b"Subject: hi\r\n\r\nhello")))).expect("reads").expect("there");
    assert_eq!((message.id.as_str(), message.thread.as_deref(), message.raw.as_slice()), ("m1", Some("t1"), b"Subject: hi\r\n\r\nhello".as_slice()));
    assert_eq!(gmail::read_message(&answer(404, "{}")), Ok(None), "a message that is gone");
    let changes = gmail::read_history(&answer(200, r#"{"history":[{"id":"101","messagesAdded":[{"message":{"id":"m4"}}]},{"id":"102","messagesDeleted":[{"message":{"id":"m2"}}],"labelsAdded":[{"message":{"id":"m3"},"labelIds":["TRASH"]}]}],"historyId":102}"#)).expect("a page of changes");
    assert_eq!((changes.added, changes.deleted, changes.relabelled, changes.anchor), (vec!["m4".to_string()], vec!["m2".to_string()], vec!["m3".to_string()], Some("102".to_string())));
    let word = |refused: Result<gmail::Changes, core_pack_api::base::register::Refusal>| refused.expect_err("refused").word;
    assert_eq!(word(gmail::read_history(&answer(404, "{}"))), words::ANCHOR_TOO_OLD);
    assert_eq!(word(gmail::read_history(&answer(401, "{}"))), words::LOGIN_REFUSED);
    assert_eq!(word(gmail::read_history(&answer(429, "{}"))), words::RATE_LIMITED);
    assert_eq!(word(gmail::read_history(&answer(200, "not json"))), words::ANSWER_UNREADABLE);
    assert_eq!(gmail::read_sent(&answer(200, r#"{"id":"s1","threadId":"t9","labelIds":["SENT"]}"#)).map(|sent| (sent.id, sent.thread)), Some(("s1".to_string(), Some("t9".to_string()))));
    for unnamed in [r#"{}"#, r#"{"id":""}"#, r#"{"id":"../s1"}"#, r#"{"id":7}"#] {
        assert_eq!(gmail::read_sent(&answer(200, unnamed)), None, "a send's answer whose id is no message id names no message: {unnamed}");
    }
    assert_eq!(gmail::read_found_sent(&answer(200, r#"{"messages":[{"id":"s1","threadId":"t9"}]}"#)), Some(gmail::Sent { id: "s1".into(), thread: Some("t9".into()) }));
    assert_eq!(gmail::read_found_sent(&answer(200, r#"{"resultSizeEstimate":0}"#)), None, "a search that finds nothing names no message");
    assert_eq!(gmail::read_found_sent(&answer(503, "")), None, "an answer that does not say");
    let malformed = [r#"{"history":[7],"historyId":"103"}"#, r#"{"history":[{"messagesAdded":[{}]}],"historyId":"103"}"#, r#"{"history":[{"labelsAdded":["m3"]}],"historyId":"103"}"#, r#"{"history":[{"messagesDeleted":[{"message":{"id":""}}]}],"historyId":"103"}"#, r#"{"history":[],"nextPageToken":7}"#];
    for page in malformed {
        assert_eq!(word(gmail::read_history(&answer(200, page))), words::ANSWER_UNREADABLE, "a malformed entry of the change feed is refused, so no cursor moves past it: {page}");
    }
}

/// The look-up of a send: "taken" only for a match that names the message with a valid id, and the answer that
/// names it stands as the send's. Everything else is "cannot tell" (an empty list, no list, an estimate with no
/// message, a body that is no object, a status that is not 2xx): a search that does not find a message is no proof
/// that the service did not take it, so mail's reading never answers "not there" and the Gate never sends again on it.
#[test]
fn the_look_up_of_a_send_reads_a_named_match_as_taken_and_everything_else_as_cannot_tell() {
    use core_pack_api::{CompiledBody, LookUpVerdict};
    let read = |status: u16, body: &str| crate::body().read_look_up(&crate::ports::SEND, &answer(status, body));
    let found = answer(200, r#"{"messages":[{"id":"s1","threadId":"t9"}],"resultSizeEstimate":1}"#);
    assert_eq!(read(200, r#"{"messages":[{"id":"s1","threadId":"t9"}],"resultSizeEstimate":1}"#), LookUpVerdict::Taken(found.clone()));
    let misses = [(200, r#"{"resultSizeEstimate":0}"#), (200, r#"{"messages":[]}"#), (200, "{}"), (200, "7"), (200, "null"), (200, r#"{"resultSizeEstimate":1,"nextPageToken":"p2"}"#)];
    let broken = [(503, ""), (401, r#"{"error":{"code":401}}"#), (404, "{}"), (200, "not json"), (200, r#"{"messages":"many"}"#), (200, r#"{"messages":[{"threadId":"t9"}]}"#), (200, r#"{"messages":[{"id":""}]}"#), (200, r#"{"messages":[{"id":"../s1"}]}"#)];
    for (status, body) in misses.into_iter().chain(broken) {
        assert_eq!(read(status, body), LookUpVerdict::CannotTell, "{status} {body}");
    }
    assert_eq!(crate::body().read_look_up(&crate::ports::LIST, &found), LookUpVerdict::CannotTell, "only the send is looked up");
}

/// The rule behind "an erase leaves no message content in answer rows": the Gate keeps a write verb's answer, so
/// no write of mail answers with a form that holds mail's words unless its answer is declared "not kept"; and the
/// bytes of an attachment are never kept, whatever the verb.
#[test]
fn no_write_verb_answers_with_mails_words_unless_its_answer_is_not_kept() {
    use crate::forms::names as form;
    let words_of_mail = [form::FOUND, form::MESSAGES, form::THREADS, form::DRAFT_VIEW, form::ATTACHMENT_BYTES];
    for verb in declaration().verbs {
        let answers_words = words_of_mail.contains(&verb.output);
        assert!(!(verb.is_write() && answers_words) || verb.answer_not_kept, "{} is a write that answers {}: declare its answer not kept, or answer ids and counts", verb.name, verb.output);
        assert!(verb.output != form::ATTACHMENT_BYTES || verb.answer_not_kept, "{} answers an attachment's bytes", verb.name);
    }
}

/// One account is copied by one rule. The one fetch job reads these four from its own act's context for every
/// account, so a value set at a person's place was applied to that person's calls by hand and NOT by the job:
/// they are offered at the vault alone until a Setting can be set at an account.
#[test]
fn the_copy_keys_the_one_fetch_job_reads_are_offered_at_the_vault_alone() {
    use core_pack_api::decls::setting::PlaceKind;
    let decl = declaration();
    for name in [keys::COPY_KEEP, keys::COPY_RECENT_DAYS, keys::COPY_SKIP_LABELS, keys::COPY_FORGET_WHEN_SERVICE_DELETES] {
        let key = decl.keys.iter().find(|key| key.name == name).expect("declared");
        assert_eq!(key.places, [PlaceKind::Vault], "{name}");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.3.0 eb11a8fdc08f79d54118a7a05ad6168845acb3dcfeec995d012812d31793f54c");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
