use crate::*;

mod act_deadline;
mod declared_forms;
mod run_evidence;
use core_base::fingerprint::{Id, Purpose};
use core_base::hex;
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, pack_holder};
use core_decls::schedule::{JobDecl, When};
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{BlobHash, KindDecl, RowKey, Shape};
use std::collections::BTreeSet;

const P: Purpose = Purpose::new("test.pack_api");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn n(s: &'static str) -> Name {
    Name::new(s)
}
fn world() -> Place {
    Place::whole_world(id("world"))
}

fn act_of(reader: &str) -> ActContext {
    let who = Holder::person(id(reader));
    ActContext {
        actor: who,
        for_whom: who,
        place: world(),
        settings: Default::default(),
        at: Moment(100),
        act: id("act"),
        scope: ScopeValue::nothing(id(reader), Moment(100)),
    }
}

const SEND: Name = Name::new("mail.send");
const SETTLE: Name = Name::new("mail.send.settle");
const WIRE: Name = Name::new("mail.wire");
const SENT: Name = Name::new("mail.sent");
const MESSAGE: Name = Name::new("mail.message");

const WIRE_SEND: Name = Name::new("mail.wire.send");
const OUTCOME: Name = Name::new("mail.send.outcome");

fn send_verb() -> VerbDecl {
    let undo = Undo::ByVerbWithin {
        verb: n("mail.unsend"),
        window: n("gate.undo_send_window_ms"),
    };
    let mut send = VerbDecl::write(
        SEND, n("mail.draft"), n("mail.queued"), n("checkin.outbound_send"), undo, &[n("mail.leaves")],
    );
    send.reads_recipients = true;
    send.on_outcome = Some(OUTCOME);
    send.calling(WIRE, WIRE_SEND)
}

#[test]
fn body_form_keeps_the_postcard_tags_of_installed_declarations() {
    let pin = ContentHash::of(b"body");
    for (tag, body) in [
        (0, BodyForm::None),
        (1, BodyForm::Sandboxed { code: pin }),
        (2, BodyForm::Organ { build: pin }),
        (3, BodyForm::Compiled),
        (4, BodyForm::Wasm { module: pin }),
    ] {
        let bytes = postcard::to_allocvec(&body).unwrap();
        assert_eq!(bytes[0], tag);
        assert_eq!(postcard::from_bytes::<BodyForm>(&bytes).unwrap(), body);
    }
}

fn golden_declaration() -> Declaration {
    let mut d = Declaration::new(n("mail"), Version::new(1, 2, 3));
    d.body = BodyForm::Sandboxed { code: ContentHash::of(b"the code of the body") };
    let mut outcome = VerbDecl::write(
        OUTCOME, n("mail.outcome"), MESSAGE, n("checkin.class.reversible_work"),
        Undo::Unstated, &[n("mail.marked")],
    );
    outcome.callers = Callers::CoreOnly;
    let mut send = PortOperation::new(WIRE_SEND, Reach::EffectOutside, n("mail.request"), SENT);
    send.look_up = true;
    d.ports_offered = vec![PortDecl::new(WIRE, n("mail.request"), SENT).with(send)];
    d.kinds = vec![KindDecl::new(MESSAGE, MESSAGE, Shape::Record)];
    d.verbs = vec![
        send_verb(),
        outcome,
        VerbDecl::read(n("mail.find"), n("mail.query"), n("mail.hits")),
    ];
    d.effects = vec![
        EffectDecl {
            name: n("mail.leaves"),
            guarded: true,
        },
        EffectDecl {
            name: n("mail.marked"),
            guarded: false,
        },
    ];
    d.keys = vec![KeyDecl::new(
        n("mail.fetch.every_ms"),
        Value::Int(300_000),
        Value::Int(3_600_000),
        CompareRule::LargerIsStricter,
    )];
    d.jobs = vec![
        JobDecl::new(n("mail.fetch"), When::Setting(n("mail.fetch.every_ms")))
            .under_power(n("mail.fetch.run"))
            .at_its_subject(),
    ];
    d.hooks = vec![HookDecl {
        name: n("mail.audit"),
        at: HookAt::After(VerbSelector {
            verbs: vec![VerbPattern::Under(n("mail"))],
            keys: Vec::new(),
        }),
        actors: vec![ActorClass::Agent],
        priority: -1,
        outcomes: vec![OutcomeKind::Annotate],
    }];
    d.words.receipt_words = vec![n("mail.queued")];
    d.grant_asked.powers = BTreeSet::from([n("mail.fetch.run")]);
    d.files = vec![FileDecl::of(
        "skills/triage/SKILL.md",
        b"how to sort the morning's mail",
    )];
    d.requests.shapes = vec![RequestShape {
        host: "gmail.googleapis.com".into(),
        method: "POST".into(),
        path: "/gmail/v1/users/*/messages/send".into(),
        class: RequestClass::Send,
    }];
    d.risky_asked = vec![RiskyAsked {
        key: n("gate.allow_send_without_undo_window"),
        why: "a calendar reply must leave at once".into(),
    }];
    d
}

/// The bytes of [`golden_declaration`], frozen again on 1 Dec 2026 when card T12 took `idempotent_outside` and
/// `leaves_store` out of a verb and gave a port its operations (no vault held a declaration yet): the stored form, version 1.
const GOLDEN_DECLARATION_V1: &str = concat!(
    "01de0013a4626f647981a953616e64626f78656481a4636f6465c420faaf8d9d2e1369c6506679f49b85bde7c85245da68b5f672ff8a523aa57e0ebda46a6f6273918aa46c617465a35275",
    "6ea46e616d65aa6d61696c2e6665746368a47768656e81a753657474696e67b36d61696c2e66657463682e65766572795f6d73a5706c616365a75375626a656374a5706f776572ae6d6169",
    "6c2e66657463682e72756ea661726d5f6279a4436f7265a76261636b6f666682a66361705f6d73c0a866697273745f6d73cdea60a772756e735f6f6eac45766572794d616368696e65b26d",
    "61795f62655f74616b656e5f616761696ec2b377616b65735f73746f707065645f7661756c74c2a46b657973918aa46e616d65b36d61696c2e66657463682e65766572795f6d73a472756c",
    "65b04c617267657249735374726963746572a473796e63a55661756c74a6706c6163657391a55661756c74a764656661756c7481a3496e74ce000493e0a7726573746f7265a44c697665a9",
    "6f6e5f6368616e676582ad77616974735f636c656172656490b06a6f62735f61726d65645f616761696e90a973747269637465737481a3496e74ce0036ee80aa76616c75655f74797065a3",
    "496e74ac726566757365735f776f726bc0a46e616d65a46d61696ca566696c65739183a36c656e1ea468617368c420533fad5efbe7056efe3b647cf940cfe6228012b7ce9ab09d8a3289a8",
    "c3cfb60da470617468b6736b696c6c732f7472696167652f534b494c4c2e6d64a5686561727390a5686f6f6b739185a2617481a5416674657282a46b65797390a576657262739181a5556e",
    "646572a46d61696ca46e616d65aa6d61696c2e6175646974a66163746f727391a54167656e74a86f7574636f6d657391a8416e6e6f74617465a87072696f72697479ffa56b696e64739189",
    "a46e616d65ac6d61696c2e6d657373616765a57368617065a65265636f7264a57461626c65ac6d61696c2e6d657373616765a674726176656ca754726176656c73a7696e646578656483a5",
    "6772617068c2a5776f726473c2a6766563746f72c2a96f70656e5f666f726da46a736f6ea96f7665725f6c697665a7436f6e74656e74ab6572617365645f7769746890b066726f6d5f6f77",
    "6e5f61726368697665a94c697665416761696ea57665726273938ba46e616d65a96d61696c2e66696e64a5696e707574aa6d61696c2e7175657279a56d6f6e6579c0a5706c616365a44361",
    "6c6ca5706f776572a96d61696c2e66696e64a6616363657373a452656164a66c6f7373657390a66f7574707574a96d61696c2e68697473a76566666563747390a873686f77735f746fa643",
    "616c6c6572af616e737765725f6e6f745f6b657074c28ea46e616d65a96d61696c2e73656e64a5696e707574aa6d61696c2e6472616674a56d6f6e6579c0a5706c616365a443616c6ca570",
    "6f7274739182a4706f7274a96d61696c2e77697265a96f7065726174696f6eae6d61696c2e776972652e73656e64a5706f776572a96d61696c2e73656e64a661636365737381a557726974",
    "6582a4756e646f81ac42795665726257697468696e82a476657262ab6d61696c2e756e73656e64a677696e646f77b8676174652e756e646f5f73656e645f77696e646f775f6d73a5636c61",
    "7373b5636865636b696e2e6f7574626f756e645f73656e64a66c6f7373657390a66f7574707574ab6d61696c2e717565756564a76566666563747391ab6d61696c2e6c6561766573a87368",
    "6f77735f746fa643616c6c6572aa6f6e5f6f7574636f6d65b16d61696c2e73656e642e6f7574636f6d65af616e737765725f6e6f745f6b657074c2b072656164735f726563697069656e74",
    "73c38ca46e616d65b16d61696c2e73656e642e6f7574636f6d65a5696e707574ac6d61696c2e6f7574636f6d65a56d6f6e6579c0a5706c616365a443616c6ca5706f776572b16d61696c2e",
    "73656e642e6f7574636f6d65a661636365737381a5577269746582a4756e646fa8556e737461746564a5636c617373bd636865636b696e2e636c6173732e72657665727369626c655f776f",
    "726ba66c6f7373657390a66f7574707574ac6d61696c2e6d657373616765a763616c6c657273a8436f72654f6e6c79a76566666563747391ab6d61696c2e6d61726b6564a873686f77735f",
    "746fa643616c6c6572af616e737765725f6e6f745f6b657074c2a5776f72647384a8707572706f73657390ab6572726f725f776f72647390ac726f6c655f7072657365747390ad72656365",
    "6970745f776f72647391ab6d61696c2e717565756564a676616c75657390a7656666656374739282a46e616d65ab6d61696c2e6c6561766573a767756172646564c382a46e616d65ab6d61",
    "696c2e6d61726b6564a767756172646564c2a776657273696f6e83a56d616a6f7201a56d696e6f7202a5706174636803a8726571756573747381a67368617065739184a4686f7374b4676d",
    "61696c2e676f6f676c65617069732e636f6da470617468bf2f676d61696c2f76312f75736572732f2a2f6d657373616765732f73656e64a5636c617373a453656e64a66d6574686f64a450",
    "4f5354ab6772616e745f61736b656481a6706f7765727391ae6d61696c2e66657463682e72756eab74727573745f61736b656481af73657474696e675f636c617373657390ac706f727473",
    "5f66696c6c656490ad706f7274735f6f6666657265649184a46e616d65a96d61696c2e77697265a5696e707574ac6d61696c2e72657175657374a66f7574707574a96d61696c2e73656e74",
    "aa6f7065726174696f6e739185a46e616d65ae6d61696c2e776972652e73656e64a57265616368ad4566666563744f757473696465a6616e73776572a96d61696c2e73656e74a76c6f6f6b",
    "5f7570c3a772657175657374ac6d61696c2e72657175657374ae73776974636865735f61736b65649182a3776879d923612063616c656e646172207265706c79206d757374206c65617665",
    "206174206f6e6365a6737769746368d923676174652e616c6c6f775f73656e645f776974686f75745f756e646f5f77696e646f77",
);
/// Its pin: the plain hash of exactly those bytes.
const GOLDEN_DECLARATION_HASH: &str =
    "0c2d6851fe2e74caec3e14f200685745e5e8fc0d927c0a61a4c3813d2bd4503d";

#[test]
fn t16_the_golden_declaration_of_version_1_keeps_its_bytes_and_its_pin() {
    let decl = golden_declaration();
    let frozen = hex::decode_vec(GOLDEN_DECLARATION_V1).unwrap();
    let pin = ContentHash(hex::decode::<32>(GOLDEN_DECLARATION_HASH).unwrap());
    assert_eq!(decl.encode(), frozen);
    assert_eq!(decl.content_hash(), pin);
    let mut old = Declaration::decode_pinned(&frozen, &pin).unwrap();
    assert_eq!(old, decl.canonical());
    assert!(old.forms.is_empty());
    assert_eq!(old.encode(), frozen);
    assert_eq!(old.content_hash(), pin);
    old.forms.push(FormDecl { name: n("mail.sent"), shape: FormShape::Bytes });
    assert_ne!(old.content_hash(), pin);
    old.forms.clear();
    assert_eq!(old.encode(), frozen);
    assert_eq!(old.content_hash(), pin);

    old.keys[0].default = Value::Int(600_000);
    assert_ne!(old.content_hash(), pin);
    let err = Declaration::decode_pinned(&old.encode(), &pin).unwrap_err();
    assert_eq!(err.word, words::DECLARATION_UNREADABLE);
}

#[test]
fn override_asks_pin_one_unambiguous_diff_and_removing_them_restores_the_old_bytes() {
    use declaration::{ReplaceTarget, SwitchOffAsk};
    let old = hex::decode_vec(GOLDEN_DECLARATION_V1).unwrap();
    let mut d = Declaration::decode(&old).unwrap();
    d.replaces.push(ReplaceTarget {
        target: n("lens.live.filler"),
        purpose: "render mail".into(),
        compatibility: Value::Text(String::new()),
        value: Value::Text("mail".into()),
    });
    for target in ["checkin.guard.erase", "checkin.guard.vault_delete"] {
        d.switches_off.push(SwitchOffAsk {
            target: n(target),
            purpose: "local cleanup".into(),
        });
    }
    let bytes = d.encode();
    d.switches_off.reverse();
    assert_eq!(Declaration::decode(&bytes).unwrap(), d.canonical());
    assert_eq!(bytes, d.encode());
    d.switches_off.push(d.switches_off[0].clone());
    assert!(Declaration::decode(&d.encode()).is_err());
    d.switches_off.clear();
    d.replaces[0].purpose.clear();
    assert!(Declaration::decode(&d.encode()).is_err());
    d.replaces.clear();
    assert_eq!(d.encode(), old);
}

#[test]
fn t16_an_item_that_says_nothing_is_not_in_the_bytes_so_older_bytes_keep_their_pin() {
    let mut plain = Declaration::new(n("notes"), Version::new(1, 0, 0));
    plain.verbs.push(VerbDecl::read(n("notes.list"), n("notes.nothing"), n("notes.list_of_notes")));
    plain.jobs.push(JobDecl::new(n("notes.digest"), When::Every { period_ms: 60_000 }));
    let bytes = plain.encode();
    for item in ["reads_recipients", "switches_asked", "paid", "operations", "on_outcome", "callers"] {
        assert!(!bytes.windows(item.len()).any(|w| w == item.as_bytes()), "{item}");
    }
    assert_eq!(Declaration::decode_pinned(&bytes, &plain.content_hash()), Ok(plain.canonical()));

    let mut reordered = golden_declaration();
    reordered.verbs.reverse();
    assert_eq!(reordered.encode(), golden_declaration().encode());
    let mut out_of_order = golden_declaration().canonical();
    out_of_order.verbs.swap(0, 1);
    let loose = core_rows::form::encode(&out_of_order).unwrap();
    assert_eq!(
        Declaration::decode(&loose).unwrap_err().word,
        words::DECLARATION_UNREADABLE
    );
}

#[test]
fn t12_an_effect_outside_is_declared_on_the_verb_and_its_answer_is_no_verb_a_caller_can_name() {
    let decl = Declaration::decode(&golden_declaration().encode()).unwrap();
    let send = decl.verbs.iter().find(|v| v.name == SEND).unwrap();
    assert_eq!(send.ports, [PortCall::new(WIRE, WIRE_SEND)]);
    let port = decl.ports_offered.iter().find(|p| p.name == WIRE).unwrap();
    let op = port.operation(&WIRE_SEND).unwrap();
    assert!(op.look_up && !op.repeats_safely());
    assert_eq!((op.reach, &op.answer, op.leaves_vault()), (Reach::EffectOutside, &SENT, true));
    assert_eq!(send.on_outcome, Some(OUTCOME));
    let outcome = decl.verbs.iter().find(|v| v.name == OUTCOME).unwrap();
    assert_eq!(outcome.callers, Callers::CoreOnly);
    assert!(decl.verbs.iter().all(|v| v.name != SETTLE));
    let find = decl.verbs.iter().find(|v| v.name == n("mail.find")).unwrap();
    assert!(find.ports.is_empty() && find.callers.is_holders_of_power());
}

#[test]
fn port_answers_distinguish_held_journalled_and_refused_calls() {
    let held = HeldAct(id("inner"));
    let waiting = Answer::waiting_on(held);
    assert_eq!(waiting.waits_on, Some(held));
    assert!(waiting.output.is_empty() && waiting.batch.is_empty());
    for number in [0, 1] {
        let key = RequestKey { act: id("act"), number };
        assert_eq!(PortAnswer::Journalled(key).journalled(), Ok(key));
        assert_eq!(PortAnswer::Journalled(key).answered().unwrap_err().word, words::PORT_ANSWERED_OTHERWISE);
    }
    for reply in [
        PortAnswer::Held(held),
        PortAnswer::DoneNotAtHand(AnswerNotAtHand::NotKept),
        PortAnswer::DoneNotAtHand(AnswerNotAtHand::Withheld),
    ] {
        assert_eq!(reply.clone().answered().unwrap_err().word, words::PORT_ANSWERED_OTHERWISE);
        assert_eq!(reply.journalled().unwrap_err().word, words::PORT_ANSWERED_OTHERWISE);
    }
    let reply = PortAnswer::Answered(b"done".to_vec());
    assert_eq!(reply.clone().answered().unwrap(), b"done");
    assert_eq!(reply.journalled().unwrap_err().word, words::PORT_ANSWERED_OTHERWISE);
    let refusal = Refusal::new(n("mail.closed"), "closed");
    assert_eq!(PortAnswer::Refused(refusal.clone()).answered(), Err(refusal.clone()));
    assert_eq!(PortAnswer::Refused(refusal.clone()).journalled(), Err(refusal));
}

#[test]
fn the_proved_actor_is_an_owner_only_as_a_person_on_the_list_the_core_hands() {
    let ann = id("ann");
    let owners = [ann, id("cleo")];
    assert!(act_of("ann").actor_is_owner(&owners));
    assert!(act_of("cleo").actor_is_owner(&owners));
    assert!(!act_of("ann").actor_is_owner(&[]));
    assert!(!act_of("bob").actor_is_owner(&owners));
    let pack = n("postbox");
    let mut act = act_of("ann");
    for actor in [Holder::person(id("bob")), Holder::machine(ann), Holder::pack(ann), pack_holder(&pack)] {
        act.actor = actor;
        assert!(!act.actor_is_owner(&owners), "{actor:?} acting for Ann");
        assert_eq!(act.is_own_act_of(&pack), actor == pack_holder(&pack));
    }
}

struct CoreTables;
impl NameTables for CoreTables {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => {
                name == &n("checkin.outbound_send") || name == &n("checkin.class.reversible_work")
            }
            NameTable::Power => {
                core_decls::grant::powers::CORE.contains(name) || name == &n("mail.fetch.run")
            }
            NameTable::SettingKey => name == &n("gate.allow_send_without_undo_window"),
            NameTable::Effect | NameTable::Port | NameTable::Verb | NameTable::Kind => false,
        }
    }
}

#[test]
fn t15_every_class_effect_power_port_and_switch_resolves_against_the_table_that_owns_it() {
    let decl = golden_declaration();
    let used = decl.names_used();
    for (table, name, by) in [
        (NameTable::CheckinClass, n("checkin.outbound_send"), SEND),
        (NameTable::Effect, n("mail.leaves"), SEND),
        (NameTable::Power, SEND, SEND),
        (NameTable::Port, WIRE, SEND),
        (NameTable::Power, n("mail.fetch.run"), n("mail.fetch")),
        (
            NameTable::SettingKey,
            n("gate.allow_send_without_undo_window"),
            n("mail"),
        ),
    ] {
        assert!(used.contains(&NameUsed { table, name, by }));
    }
    assert!(decl.unresolved(&CoreTables).is_empty());
    let mut wrong = decl;
    wrong.verbs.push(VerbDecl::write(
        n("mail.purge"),
        n("mail.query"),
        n("mail.nothing"),
        n("checkin.reversible_wrk"),
        Undo::OneWay,
        &[n("mail.destroys")],
    ));
    wrong.jobs[0].power = Some(n("mail.fetch.all_worlds"));
    let unresolved = wrong.unresolved(&CoreTables);
    assert_eq!(
        unresolved
            .iter()
            .map(|u| (u.table, u.name.as_str(), u.by.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (NameTable::CheckinClass, "checkin.reversible_wrk", "mail.purge"),
            (NameTable::Effect, "mail.destroys", "mail.purge"),
            (NameTable::Power, "mail.fetch.all_worlds", "mail.fetch"),
        ]
    );
}

#[test]
fn a_send_names_its_recipients_in_the_frame_and_leaves_bound_to_the_envelope_that_was_admitted() {
    use RecipientRole::{Bcc, Cc, To};

    fn named(role: RecipientRole, address: &str) -> Recipient {
        Recipient { role, address: address.into() }
    }
    let recipients = vec![named(To, "bob@example.com"), named(Bcc, "copy@example.com")];
    let message = ActInput {
        recipients: recipients.clone(),
        args: b"draft 7".to_vec(),
        ..ActInput::default()
    }
    .encode();
    assert_eq!(read_input(&send_verb(), &world(), &message).unwrap().recipients, recipients);
    let find = VerbDecl::read(n("mail.find"), n("mail.query"), n("mail.hits"));
    assert_eq!(read_input(&find, &world(), &message).unwrap_err().word, words::INPUT_FRAME);

    let attachment = |bytes: &[u8]| AttachmentEvidence {
        hash: BlobHash::of(bytes),
        len: bytes.len() as u64,
    };
    let envelope = BoundEnvelope {
        row: RowKey::by_id(MESSAGE, id("draft 7")),
        revision: id("revision 3"),
        recipients,
        account: id("ann"),
        attachments: vec![attachment(b"first"), attachment(b"second")],
    };
    let bound = envelope.binding();
    let mut reordered = envelope.clone();
    reordered.recipients.reverse();
    assert_eq!(reordered.binding(), bound);
    reordered.attachments.reverse();
    assert_eq!(reordered.binding(), bound);

    let changes: [fn(&mut BoundEnvelope); 10] = [
        |e| e.row = RowKey::by_id(MESSAGE, id("draft 8")),
        |e| e.revision = id("revision 4"),
        |e| e.account = id("bob"),
        |e| e.recipients.truncate(1),
        |e| e.recipients.push(named(Bcc, "new@example.com")),
        |e| e.recipients[1].role = Cc,
        |e| e.recipients[1].address = "next@example.com".into(),
        |e| e.attachments.clear(),
        |e| e.attachments[0].len += 1,
        |e| e.attachments[0].hash = BlobHash::of(b"other"),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let mut changed = envelope.clone();
        change(&mut changed);
        assert_ne!(changed.binding(), bound, "change {i}");
    }
}

#[test]
fn a_pack_says_in_its_declaration_which_switch_it_asks_to_have_off_and_why() {
    let mut decl = golden_declaration();
    let before = decl.content_hash();
    let key = n("gate.allow_code_outside_the_sandbox");
    let request = RiskyAsked { key: key.clone(), why: "the provider's library is native code".into() };
    let existing = decl.risky_asked[0].clone();
    decl.risky_asked.push(request.clone());
    let read = Declaration::decode(&decl.encode()).unwrap();
    assert_eq!(read.risky_asked, [request, existing]);
    assert!(read.risky_asked.iter().all(|s| !s.why.is_empty()));
    assert_ne!(decl.content_hash(), before);
    assert!(decl.names_used().contains(&NameUsed { table: NameTable::SettingKey, name: key, by: n("mail") }));
}

#[test]
fn an_outside_operation_repeats_only_when_it_is_declared_safe() {
    for (reach, outside, repeats) in [
        (Reach::Inside, false, [true, true]),
        (Reach::ReadOutside, true, [false, true]),
        (Reach::EffectOutside, true, [false, true]),
    ] {
        let mut op = PortOperation::new(WIRE_SEND, reach, n("mail.request"), SENT);
        for (safe, expected) in [false, true].into_iter().zip(repeats) {
            op.safe_to_repeat = safe;
            assert_eq!(op.repeats_safely(), expected);
            assert_eq!(op.leaves_vault(), outside);
        }
    }
}

#[test]
fn whole_sources_omit_parts_and_partial_sources_record_them() {
    assert!(Answer::default().asked.is_empty());
    let source = RowKey::new(n("notes.note"), b"a note".to_vec());
    let whole = AskedToRead::whole(source, id("version"));
    let part = AskedToRead { parts: Some(vec![(0, 10), (20, 30)]), ..whole.clone() };
    for asked in [whole, part] {
        let bytes = core_rows::form::encode(&asked).unwrap();
        assert_eq!(bytes.windows(5).any(|w| w == b"parts"), asked.parts.is_some());
        assert_eq!(core_rows::form::decode::<AskedToRead>(&bytes), Ok(asked));
    }
}

#[test]
fn sealed_formats_and_marks_have_one_order_and_move_the_pin() {
    use core_decls::secret::{CapsuleClass, SealedFormatDecl};
    let mut decl = golden_declaration();
    let plain = decl.encode();
    for key in ["sealed_formats", "verb_marks", "kind_marks", "cited"] {
        assert!(!plain.windows(key.len()).any(|w| w == key.as_bytes()));
    }
    let original = decl.content_hash();
    decl.sealed_formats = vec![
        SealedFormatDecl { purpose: n("mail.kept_copy"), class: CapsuleClass::KeptForYears },
        SealedFormatDecl { purpose: n("mail.sealed_draft"), class: CapsuleClass::BetweenYourMachines },
    ];
    let sealed_bytes = decl.encode();
    let sealing = decl.content_hash();
    assert_ne!(sealing, original);
    let formats = decl.sealed_formats.clone();
    decl.sealed_formats.reverse();
    assert_eq!(decl.encode(), sealed_bytes);
    assert_eq!(decl.content_hash(), sealing);
    assert_eq!(Declaration::decode_pinned(&decl.encode(), &sealing).unwrap().sealed_formats, formats);

    let marks = vec![
        (n("mail.find"), VerbMark::WatchedLive),
        (n("mail.list"), VerbMark::ListsRows),
        (n("mail.list"), VerbMark::ReadBeside),
        (n("mail.list"), VerbMark::RequiresReadSight),
    ];
    let kinds = vec![(n("mail.handle"), KindMark::ArmersProgramSkill), (MESSAGE, KindMark::ArmersProgramSkill)];
    let cited = vec![
        (n("mail.handle"), Citation::NotAThing),
        (n("mail.message"), Citation::As("ml".into())),
    ];
    decl.verb_marks = marks.clone();
    decl.kind_marks = kinds.clone();
    decl.cited = cited.clone();
    let hash = decl.content_hash();
    assert_ne!(hash, sealing);
    let bytes = decl.encode();
    decl.verb_marks.reverse();
    decl.kind_marks.reverse();
    decl.cited.reverse();
    assert_eq!(decl.encode(), bytes);
    let back = Declaration::decode_pinned(&bytes, &hash).unwrap();
    assert_eq!((back.verb_marks, back.kind_marks, back.cited), (marks, kinds, cited));
}

#[test]
fn payer_line_of_place_if_present_reads_without_input_payer_and_rejects_explicit_payer() {
    let mut verb = VerbDecl::write(
        n("web.search"),
        n("web.args"),
        n("web.hits"),
        core_decls::checkin::classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[n("web.search_request")],
    );
    verb.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    verb.money = Some(MoneyOut {
        quote: Quote::Setting {
            key: n("web.price"),
            unit: n("web.unit.micro_usd"),
        },
        payer: PayerLine::OfPlaceIfPresent,
    });
    let place = Place::whole_world(id("home"));
    let ok = read_input(&verb, &place, &ActInput::default().encode()).expect("no input payer");
    assert_eq!(
        ok.money,
        Some(MoneyRead {
            amount: Amount::Setting(n("web.price")),
            unit: n("web.unit.micro_usd"),
            line: LineRead::OfPlaceIfPresent,
        })
    );
    let bad = ActInput {
        payer: Some(id("explicit-line")),
        ..ActInput::default()
    };
    let err = read_input(&verb, &place, &bad.encode()).unwrap_err();
    assert_eq!(err.word, words::INPUT_FRAME);
}
