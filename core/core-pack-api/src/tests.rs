//! One test for each seam of the pack contract that is a decision written as code. They test signatures and
//! encodings; what needs a running Gate is tested by the crates that hold the Gate.

use crate::*;

mod act_deadline;
mod declared_forms;
mod owners_and_verb_forms;
mod run_evidence;
use core_base::fingerprint::{Id, Purpose};
use core_base::hex;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_decls::schedule::{JobDecl, When};
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_rows::scope::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, Shape, View};
use std::cell::Cell;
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
fn context(reader: &str, scope: ScopeValue) -> ActContext {
    let who = Holder::person(id(reader));
    ActContext {
        actor: who,
        for_whom: who,
        place: world(),
        settings: Default::default(),
        at: Moment(100),
        act: id("act"),
        scope,
    }
}

const SEND: Name = Name::new("mail.send");
const SETTLE: Name = Name::new("mail.send.settle");
const WIRE: Name = Name::new("mail.wire");
const SENT: Name = Name::new("mail.sent");
const MESSAGE: Name = Name::new("mail.message");
const NOT_A_VERB: Name = Name::new("mail.no_such_verb");

fn send_verb() -> VerbDecl {
    let undo = Undo::ByVerbWithin {
        verb: n("mail.unsend"),
        window: n("gate.undo_send_window_ms"),
    };
    let verb = VerbDecl {
        reads_recipients: true,
        ..VerbDecl::write(
            SEND,
            n("mail.draft"),
            n("mail.queued"),
            n("checkin.outbound_send"),
            undo,
            &[n("mail.leaves")],
        )
    };
    VerbDecl {
        on_outcome: Some(OUTCOME),
        ..verb.calling(WIRE, WIRE_SEND)
    }
}

const WIRE_SEND: Name = Name::new("mail.wire.send");
const OUTCOME: Name = Name::new("mail.send.outcome");

/// The verb that hears the outcome of a send: only the core calls it (card T12).
fn outcome_verb() -> VerbDecl {
    let verb = VerbDecl::write(
        OUTCOME,
        n("mail.outcome"),
        MESSAGE,
        n("checkin.class.reversible_work"),
        Undo::Unstated,
        &[n("mail.marked")],
    );
    VerbDecl {
        callers: Callers::CoreOnly,
        ..verb
    }
}

fn wire_port() -> PortDecl {
    let mut port = PortDecl::new(WIRE, n("mail.request"), SENT);
    port.operations = vec![PortOperation {
        name: WIRE_SEND,
        reach: Reach::EffectOutside,
        request: n("mail.request"),
        answer: SENT,
        look_up: true,
        safe_to_repeat: false,
        awaited: false,
        host_filled: false,
    }];
    port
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

/// A declaration with one of everything a pack may declare.
fn golden_declaration() -> Declaration {
    let mut d = Declaration::new(n("mail"), Version::new(1, 2, 3));
    d.body = BodyForm::Sandboxed {
        code: ContentHash::of(b"the code of the body"),
    };
    d.kinds = vec![KindDecl::new(MESSAGE, MESSAGE, Shape::Record)];
    d.verbs = vec![
        send_verb(),
        outcome_verb(),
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
    d.ports_offered = vec![wire_port()];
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
    let bytes = decl.encode();
    assert_eq!(
        hex::encode(&bytes),
        GOLDEN_DECLARATION_V1,
        "the stored form of a declaration changed: that is a new version, beside this one"
    );
    let frozen = hex::decode_vec(GOLDEN_DECLARATION_V1).unwrap();
    assert_eq!(hex::encode(&decl.content_hash().0), GOLDEN_DECLARATION_HASH);
    let pin = ContentHash(hex::decode::<32>(GOLDEN_DECLARATION_HASH).unwrap());
    assert_eq!(
        Declaration::decode_pinned(&frozen, &pin),
        Ok(decl.canonical()),
        "the frozen bytes read back under the frozen pin"
    );
    // A changed declared value is another pin, and the old pin no longer opens the new bytes.
    let mut changed = decl.clone();
    changed.keys[0].default = Value::Int(600_000);
    assert_ne!(changed.content_hash(), pin);
    assert_eq!(
        Declaration::decode_pinned(&changed.encode(), &pin)
            .unwrap_err()
            .word,
        words::DECLARATION_UNREADABLE
    );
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
    // The items added in wave 0 (an effect outside, recipients, a job's power, place and "paid", a switch asked)
    // carry a default and are left out when they say nothing: a declaration written before they existed has the
    // bytes this one has, reads back, and keeps its pin.
    let mut plain = Declaration::new(n("notes"), Version::new(1, 0, 0));
    plain.verbs = vec![VerbDecl::read(
        n("notes.list"),
        n("notes.nothing"),
        n("notes.list_of_notes"),
    )];
    plain.jobs = vec![JobDecl::new(
        n("notes.digest"),
        When::Every { period_ms: 60_000 },
    )];
    let bytes = plain.encode();
    for item in [
        "reads_recipients",
        "switches_asked",
        "paid",
        "operations",
        "on_outcome",
        "callers",
    ] {
        assert!(
            !bytes.windows(item.len()).any(|w| w == item.as_bytes()),
            "{item:?} is in the bytes of a declaration that does not say it"
        );
    }
    assert_eq!(
        Declaration::decode_pinned(&bytes, &plain.content_hash()),
        Ok(plain.canonical())
    );
    // Lists in another order are the same declaration; bytes that hold them out of order are not its form.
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

/// A body of the mail pack for these tests: one verb for callers, one entry for the answer from outside.
struct MailBody;

impl CompiledBody for MailBody {
    fn pin(&self) -> Pin {
        golden_declaration().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name.as_str() {
            "mail.send" => {
                let request = core
                    .call_port(&PortCall::new(WIRE, WIRE_SEND), input, None)
                    .journalled()?;
                Ok(Answer {
                    output: request.number.to_le_bytes().to_vec(),
                    ..Answer::default()
                })
            }
            "mail.relay" => match core.call_verb(&n("memory.put_record"), input) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
                InnerCall::Refused(refusal) => Err(refusal),
            },
            "mail.who_reads" => Ok(Answer {
                output: vec![
                    cx.scope.sights.len() as u8,
                    cx.scope.sights.iter().map(|s| s.floor).max().unwrap_or(0),
                ],
                ..Answer::default()
            }),
            "mail.attach" => {
                let hash = core.stage_blob(input)?;
                let key = RowKey::by_id(MESSAGE, cx.act);
                let batch = Batch::new()
                    .put(Draft::of(
                        key.clone(),
                        MESSAGE,
                        cx.place,
                        &"with a file".to_string(),
                    ))
                    .use_blob(key, hash);
                Ok(Answer {
                    output: hash.0.to_vec(),
                    batch,
                    ..Answer::default()
                })
            }
            _ => Err(Refusal::new(
                NOT_A_VERB,
                format!("{name} is no verb of mail"),
            )),
        }
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct NoRows;
impl View for NoRows {
    fn get(&self, _: &RowKey) -> Option<Row> {
        None
    }
    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

struct NoMemory;
impl MemoryCalls for NoMemory {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        Err(Refusal::new(NOT_A_VERB, "no Memory in this test"))
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        Err(Refusal::new(NOT_A_VERB, "no Memory in this test"))
    }
    fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
        None
    }
    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        Vec::new()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        Vec::new()
    }
}

/// The core as these tests need it: an inner act that is held until it is decided, requests that are numbered,
/// bytes that are staged and read back only through a row that uses them.
#[derive(Default)]
struct TestCore {
    inner_decided: Cell<bool>,
    inner_acts_started: Cell<u32>,
    requests: Cell<u32>,
    staged: Cell<Option<(BlobHash, &'static [u8])>>,
    row_using_the_bytes: Option<RowKey>,
}

impl CoreCalls for TestCore {
    fn call_verb(&self, _verb: &Name, input: &[u8]) -> InnerCall {
        if input.is_empty() {
            return InnerCall::Refused(Refusal::new(NOT_A_VERB, "nothing to put"));
        }
        if !self.inner_decided.get() {
            // One inner act, however often the outer body asks: its id is made from the outer act alone.
            self.inner_acts_started.set(1);
            return InnerCall::Held(HeldAct(id("the inner act")));
        }
        InnerCall::Done(b"put".to_vec())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        _bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        if call.operation != WIRE_SEND {
            return PortAnswer::Answered(request.to_vec());
        }
        self.requests.set(self.requests.get() + 1);
        PortAnswer::Journalled(RequestKey {
            act: id("act"),
            number: self.requests.get() - 1,
        })
    }
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        let hash = BlobHash::of(bytes);
        self.staged.set(Some((hash, b"a scanned page")));
        Ok(hash)
    }
    fn read_blob(
        &self,
        _view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        let staged = self.staged.get().filter(|(h, _)| h == hash);
        match (staged, self.row_using_the_bytes.as_ref() == Some(row)) {
            (Some((_, bytes)), true) => Ok(bytes
                .iter()
                .skip(range.from as usize)
                .take(range.len as usize)
                .copied()
                .collect()),
            _ => Err(Refusal::new(
                NOT_A_VERB,
                "no row the view shows uses these bytes",
            )),
        }
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &NoMemory
    }
}

fn nobody() -> ActContext {
    context("ann", ScopeValue::nothing(id("ann"), Moment(100)))
}

#[test]
fn t12_an_effect_outside_is_declared_on_the_verb_and_its_answer_is_no_verb_a_caller_can_name() {
    let decl = golden_declaration();
    // Card T12, "Declared": the verb lists the port operations it may call, and that its effect leaves the vault is
    // read from the operation's reach, said once, on the port. The verb carries no field of its own for it.
    let send = decl.verbs.iter().find(|v| v.name == SEND).unwrap();
    assert_eq!(send.ports, [PortCall::new(WIRE, WIRE_SEND)]);
    let operation = decl
        .ports_offered
        .iter()
        .find(|p| p.name == WIRE)
        .and_then(|p| p.operation(&WIRE_SEND))
        .expect("the port declares the operation");
    assert_eq!(
        (operation.reach, &operation.answer, operation.leaves_vault()),
        (Reach::EffectOutside, &SENT, true)
    );
    assert!(
        decl.verbs.iter().all(|v| v.name != SETTLE),
        "no verb settles a send: the outcome is told at the entry the verb names in `on_outcome`"
    );

    let core = TestCore::default();
    let cx = nobody();
    let sent = MailBody
        .call(&SEND, &cx, &NoRows, b"to: bob", &core)
        .unwrap();
    assert_eq!(
        sent.output,
        0u32.to_le_bytes(),
        "the request has a number of its own within the act"
    );
    // A caller who names an entry that is no verb, with an answer of its own making as input, reaches nothing:
    // the outcome is told only by the core, at the entry the verb names in `on_outcome`.
    let forged = MailBody.call(&SETTLE, &cx, &NoRows, b"it arrived, trust me", &core);
    assert_eq!(forged.unwrap_err().word, NOT_A_VERB);
    // A verb that leaves nothing says nothing of it.
    assert!(
        VerbDecl::read(n("mail.find"), n("mail.query"), n("mail.hits"))
            .ports
            .is_empty()
    );
}

#[test]
fn an_inner_call_ends_done_held_or_refused_and_a_held_act_is_no_refusal() {
    let core = TestCore::default();
    let cx = nobody();
    let waiting = MailBody
        .call(&n("mail.relay"), &cx, &NoRows, b"words", &core)
        .expect("a held inner act is not a refusal");
    let held = waiting
        .waits_on
        .expect("the body says which act it waits on");
    assert_eq!(held, HeldAct(id("the inner act")));
    assert!(
        waiting.batch.is_empty() && waiting.output.is_empty(),
        "nothing is applied while the act waits"
    );
    // Asked again before the decision, the body gets the same waiting act, not a second one.
    assert_eq!(
        MailBody
            .call(&n("mail.relay"), &cx, &NoRows, b"words", &core)
            .unwrap()
            .waits_on,
        Some(held)
    );
    assert_eq!(core.inner_acts_started.get(), 1);
    // Decided: the same call now gives the inner act's output.
    core.inner_decided.set(true);
    let done = MailBody
        .call(&n("mail.relay"), &cx, &NoRows, b"words", &core)
        .unwrap();
    assert_eq!((done.output.as_slice(), done.waits_on), (&b"put"[..], None));
    // A refusal is the third result, apart from both.
    assert_eq!(
        MailBody
            .call(&n("mail.relay"), &cx, &NoRows, b"", &core)
            .unwrap_err()
            .word,
        NOT_A_VERB
    );
    assert_ne!(
        InnerCall::Held(held),
        InnerCall::Refused(Refusal::new(NOT_A_VERB, "held"))
    );
}

#[test]
fn t13_two_readers_at_the_same_act_place_are_handed_their_own_sight() {
    let room = Place {
        relationship: Axis::One(id("room")),
        ..world()
    };
    let whole_history = ScopeValue {
        reader: id("ann"),
        at: Moment(100),
        sights: vec![Sight {
            place: room,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }],
    };
    let since_joining = ScopeValue {
        reader: id("bob"),
        at: Moment(100),
        sights: vec![Sight {
            place: room,
            window: Window {
                from: Some(Moment(90)),
                until: None,
            },
            floor: level::PRIVATE,
        }],
    };
    let (ann, bob) = (
        context("ann", whole_history.clone()),
        context("bob", since_joining),
    );
    let core = TestCore::default();
    // The same input from both: what a body is told of the reader comes from the context, not from the input.
    let seen_by = |cx: &ActContext| {
        MailBody
            .call(&n("mail.who_reads"), cx, &NoRows, b"the same input", &core)
            .unwrap()
            .output
    };
    assert_eq!(seen_by(&ann), vec![1, level::RESTRICTED]);
    assert_eq!(seen_by(&bob), vec![1, level::PRIVATE]);
    assert_eq!(
        seen_by(&nobody()),
        vec![0, 0],
        "a reader with no sight is handed an empty scope, not a wide one"
    );
    assert_eq!(ann.scope, whole_history);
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
        assert!(
            used.contains(&NameUsed {
                table,
                name: name.clone(),
                by
            }),
            "{name} of {table:?} is listed"
        );
    }
    assert_eq!(
        decl.unresolved(&CoreTables),
        Vec::new(),
        "its own effect, port and verbs' powers, and the core's names"
    );
    // The fault the trial found four times by hand: a class Check-in does not have, an effect nobody declared.
    let mut wrong = decl.clone();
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
            (
                NameTable::CheckinClass,
                "checkin.reversible_wrk",
                "mail.purge"
            ),
            (NameTable::Effect, "mail.destroys", "mail.purge"),
            (NameTable::Power, "mail.fetch.all_worlds", "mail.fetch"),
        ]
    );
}

#[test]
fn a_send_names_its_recipients_in_the_frame_and_leaves_bound_to_the_envelope_that_was_admitted() {
    let to = Recipient {
        role: RecipientRole::To,
        address: "bob@example.com".into(),
    };
    let bcc = Recipient {
        role: RecipientRole::Bcc,
        address: "audit@example.com".into(),
    };
    let frame = ActInput {
        recipients: vec![to.clone(), bcc.clone()],
        args: b"draft 7".to_vec(),
        ..ActInput::default()
    };
    let read =
        read_input(&send_verb(), &world(), &frame.encode()).expect("the send reads recipients");
    assert_eq!(
        read.recipients,
        vec![to.clone(), bcc.clone()],
        "the core reads every address, Bcc too"
    );
    // A verb that reads no recipients is not handed any in passing.
    let find = VerbDecl::read(n("mail.find"), n("mail.query"), n("mail.hits"));
    assert_eq!(
        read_input(&find, &world(), &frame.encode())
            .unwrap_err()
            .word,
        words::INPUT_FRAME
    );

    let attachment = AttachmentEvidence {
        hash: BlobHash::of(b"a scanned page"),
        len: 14,
    };
    let envelope = BoundEnvelope {
        row: RowKey::by_id(MESSAGE, id("draft 7")),
        revision: id("revision 3"),
        recipients: vec![to.clone(), bcc.clone()],
        account: id("ann's login"),
        attachments: vec![attachment],
    };
    let bound = envelope.binding();
    assert_eq!(
        BoundEnvelope {
            recipients: vec![bcc.clone(), to.clone()],
            ..envelope.clone()
        }
        .binding(),
        bound,
        "the order of the recipients changes nothing"
    );
    let changed = [
        BoundEnvelope {
            revision: id("revision 4"),
            ..envelope.clone()
        },
        BoundEnvelope {
            recipients: vec![to.clone()],
            ..envelope.clone()
        },
        BoundEnvelope {
            recipients: vec![
                to.clone(),
                bcc,
                Recipient {
                    role: RecipientRole::Bcc,
                    address: "eve@example.com".into(),
                },
            ],
            ..envelope.clone()
        },
        BoundEnvelope {
            account: id("bob's login"),
            ..envelope.clone()
        },
        BoundEnvelope {
            attachments: Vec::new(),
            ..envelope.clone()
        },
    ];
    for other in &changed {
        assert_ne!(
            other.binding(),
            bound,
            "a changed envelope is not the one that was admitted"
        );
    }
    // The request is handed over with its envelope and gets its number; nothing is answered from outside here.
    let core = TestCore::default();
    let send = PortCall::new(WIRE, WIRE_SEND);
    assert_eq!(
        core.call_port(&send, b"the message", Some(&envelope))
            .journalled()
            .map(|key| key.number),
        Ok(0)
    );
    assert_eq!(
        core.call_port(&send, b"another", Some(&envelope))
            .journalled()
            .map(|key| key.number),
        Ok(1)
    );
}

#[test]
fn a_pack_says_in_its_declaration_which_switch_it_asks_to_have_off_and_why() {
    let mut decl = golden_declaration();
    decl.risky_asked.push(RiskyAsked {
        key: n("gate.allow_code_outside_the_sandbox"),
        why: "the provider's library is native code".into(),
    });
    let read = Declaration::decode(&decl.encode()).unwrap();
    assert_eq!(
        read.risky_asked
            .iter()
            .map(|s| s.key.as_str())
            .collect::<Vec<_>>(),
        vec![
            "gate.allow_code_outside_the_sandbox",
            "gate.allow_send_without_undo_window"
        ],
        "one order, by the switch's name"
    );
    assert!(
        read.risky_asked.iter().all(|s| !s.why.is_empty()),
        "each with its reason"
    );
    assert_ne!(
        decl.content_hash(),
        golden_declaration().content_hash(),
        "asking for one more switch is another declaration: the owner is asked again"
    );
    assert!(decl.names_used().contains(&NameUsed {
        table: NameTable::SettingKey,
        name: n("gate.allow_code_outside_the_sandbox"),
        by: n("mail")
    }));
}

#[test]
fn t12_a_port_operation_says_its_reach_and_only_an_effect_outside_can_be_unsafe_to_repeat() {
    // Card T12: the reach is said once, on the port's operation; "leaves the vault" and "safe to repeat" are read
    // from it, and a verb names the operations it may call, which the build resolves against the ports (card T15).
    let op = |reach: Reach, safe_to_repeat: bool| {
        let mut op = PortOperation::new(WIRE_SEND, reach, n("mail.request"), SENT);
        op.safe_to_repeat = safe_to_repeat;
        op
    };
    assert!(op(Reach::Inside, false).repeats_safely() && !op(Reach::Inside, false).leaves_vault());
    assert!(
        !op(Reach::ReadOutside, false).repeats_safely()
            && op(Reach::ReadOutside, false).leaves_vault()
    );
    assert!(
        op(Reach::ReadOutside, true).repeats_safely()
            && op(Reach::ReadOutside, true).leaves_vault()
    );
    assert!(!op(Reach::EffectOutside, false).repeats_safely());
    assert!(op(Reach::EffectOutside, true).repeats_safely());
    assert_eq!(
        wire_port().operation(&WIRE_SEND).map(|o| o.reach),
        Some(Reach::EffectOutside)
    );
    let used = golden_declaration().names_used();
    assert!(
        used.iter()
            .any(|u| u.table == NameTable::Port && u.name == WIRE && u.by == SEND),
        "a verb's port call is a name the build resolves"
    );
    assert_eq!(outcome_verb().callers, Callers::CoreOnly);
    assert!(
        VerbDecl::read(n("mail.find"), n("mail.query"), n("mail.hits"))
            .callers
            .is_holders_of_power()
    );
}

/// The seam of read coverage: a body's answer says what its try was asked to read, and by default
/// it says nothing. An entry for a whole row is stored without `parts`, and bytes written without
/// that field read as the whole row.
#[test]
fn a_bodys_answer_names_nothing_asked_by_default_and_a_whole_source_is_stored_without_its_parts() {
    assert!(
        Answer::default().asked.is_empty(),
        "nothing asked unless the body says so"
    );
    let source = RowKey::new(n("notes.note"), b"a note".to_vec());
    let whole = AskedToRead::whole(source.clone(), id("version"));
    let part = AskedToRead {
        parts: Some(vec![(0, 10), (20, 30)]),
        ..whole.clone()
    };
    let (stored_whole, stored_part) = (
        core_rows::form::encode(&whole).unwrap(),
        core_rows::form::encode(&part).unwrap(),
    );
    assert!(
        stored_whole.len() < stored_part.len(),
        "no parts: the field is not written"
    );
    assert_eq!(
        core_rows::form::decode::<AskedToRead>(&stored_whole).unwrap(),
        whole
    );
    assert_eq!(
        core_rows::form::decode::<AskedToRead>(&stored_part).unwrap(),
        part
    );
    let answer = Answer {
        asked: vec![whole.clone()],
        ..Answer::default()
    };
    assert_eq!(answer.asked, [whole]);
}

/// Join line C8 of the encryption switch: a pack's sealed formats are an item that says nothing when empty. The
/// golden bytes above hold that a stored declaration keeps its bytes and its pin; here, a declaration that names
/// formats is another pin, reads back, and holds its formats in one order whatever order they were written in.
#[test]
fn a_declaration_that_names_no_sealed_format_keeps_its_bytes_and_one_that_names_some_reads_back_in_one_order()
 {
    use core_decls::secret::{CapsuleClass, SealedFormatDecl};
    let plain = golden_declaration();
    assert!(
        !plain.encode().windows(14).any(|w| w == b"sealed_formats"),
        "the item is in the bytes of a declaration that does not say it"
    );
    let format = |purpose: &'static str, class| SealedFormatDecl {
        purpose: n(purpose),
        class,
    };
    let mut sealing = golden_declaration();
    sealing.sealed_formats = vec![
        format("mail.sealed_draft", CapsuleClass::BetweenYourMachines),
        format("mail.kept_copy", CapsuleClass::KeptForYears),
    ];
    assert_ne!(
        sealing.content_hash(),
        plain.content_hash(),
        "a declaration that names a sealed format is another declaration"
    );
    let back = Declaration::decode_pinned(&sealing.encode(), &sealing.content_hash())
        .expect("it reads back under its own pin");
    assert_eq!(
        back.sealed_formats,
        vec![
            format("mail.kept_copy", CapsuleClass::KeptForYears),
            format("mail.sealed_draft", CapsuleClass::BetweenYourMachines)
        ]
    );
    let mut reordered = sealing.clone();
    reordered.sealed_formats.reverse();
    assert_eq!(reordered.encode(), sealing.encode());
}

/// The plain facts a pack says of its verbs and its kinds are items that say nothing when empty, so a declaration that
/// says none keeps its bytes and its pin (the golden bytes above); one that says some reads back in one order, whatever
/// order they were written in.
#[test]
fn a_declaration_that_says_no_plain_fact_keeps_its_bytes_and_one_that_says_some_reads_back_in_one_order() {
    let plain = golden_declaration().encode();
    for item in [&b"verb_marks"[..], b"kind_marks", b"cited"] {
        let says = plain.windows(item.len()).any(|w| w == item);
        assert!(!says, "an item is in the bytes of a declaration that does not say it");
    }
    let marks = [
        (n("mail.find"), VerbMark::WatchedLive),
        (n("mail.list"), VerbMark::ListsRows),
        (n("mail.list"), VerbMark::ReadBeside),
    ];
    let kind_marks = [(n("mail.handle"), KindMark::ArmersProgramSkill)];
    let cited = [
        (n("mail.handle"), Citation::NotAThing),
        (n("mail.message"), Citation::As("ml".into())),
    ];
    let mut says = golden_declaration();
    (says.verb_marks, says.kind_marks, says.cited) =
        (marks.to_vec(), kind_marks.to_vec(), cited.to_vec());
    let mut reordered = says.clone();
    reordered.verb_marks.reverse();
    reordered.kind_marks.reverse();
    reordered.cited.reverse();
    assert_eq!(reordered.encode(), says.encode());
    let back = Declaration::decode_pinned(&reordered.encode(), &says.content_hash());
    let back = back.expect("it reads back under its own pin");
    assert_eq!(
        (&back.verb_marks[..], &back.kind_marks[..], &back.cited[..]),
        (&marks[..], &kind_marks[..], &cited[..])
    );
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
    assert!(read_input(&verb, &place, &bad.encode()).is_err());
}

#[test]
fn requires_read_sight_mark_and_default_readers_cover_place_fail_closed() {
    let mut decl = golden_declaration();
    decl.verb_marks = vec![(n("mail.list"), VerbMark::RequiresReadSight)];
    let back = Declaration::decode_pinned(&decl.encode(), &decl.content_hash())
        .expect("declaration with RequiresReadSight round-trips");
    assert_eq!(back.verb_marks, vec![(n("mail.list"), VerbMark::RequiresReadSight)]);
    let core = TestCore::default();
    assert!(!core.readers_cover_place(&Place::whole_world(id("home"))));
}
