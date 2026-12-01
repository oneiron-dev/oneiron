//! The pack's pure parts and its body on a bench: the declaration, the fixed words (FIX 4435) and the rules of the
//! relation and the notice ported from the old files (FIX 4423, 9774, 9775), with a stand-in core that answers
//! `egress.help.read`, `persona.expression.get`, `talk.turn.post` and `channels.send` in their published forms and
//! COUNTS the sends. The heard row cannot reach the entry through the core today (C-2): these tests hand the entry
//! the core's frame of heard changes, as the core will.

use crate::forms::*;
use crate::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind, pack_holder};
use core_pack_api::rows::memory::{Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, Change, Draft, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, HeardChange, HeardChanges, HeardHow, InnerCall, SettingsInForce};
use core_store::{Store, WriteHandle};
use proptest::prelude::*;
use serde::Serialize;
use std::cell::{Cell, RefCell};

const TEST: Purpose = Purpose::new("trust.test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

fn home(name: &str) -> Place {
    Place { world: id("world"), facet: Axis::Whole, relationship: Axis::Whole, project: Axis::One(id(name)) }
}

fn person(name: &str) -> Holder {
    Holder { kind: HolderKind::Person, id: id(name) }
}

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn read<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("the output reads as its form")
}

fn defaults() -> SettingsInForce {
    declaration().keys.into_iter().map(|k| (k.name, k.default)).collect()
}

/// A stand-in Memory: the moves a test reaches; a table row with its sources is put as drafted.
struct BenchMemory;

impl MemoryCalls for BenchMemory {
    fn put_record(&self, _: &dyn View, _: &KindDecl, _: &WriteContext, _: NewRecord) -> Result<(RecordId, Batch), Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "not on the bench"))
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "not on the bench"))
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        view.get(key)
    }
    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        Vec::new()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        Vec::new()
    }
    fn put_table_row(&self, _: &dyn View, _: &KindDecl, _: &WriteContext, row: Draft, written_from: &[RowKey]) -> Result<Batch, Refusal> {
        assert!(!written_from.is_empty(), "a notice names its sources");
        Ok(Batch::new().put(row))
    }
}

/// The far side of the stand-in: what each published verb answers, and how many sends it took.
struct StandIn {
    help: RefCell<Option<HelpRow>>,
    language: Option<String>,
    outcome: Cell<Option<DeliveryState>>,
    /// `channels.send` answers "done before in this act" (the act ran again).
    send_done_before: Cell<bool>,
    sends: Cell<u32>,
    texts: RefCell<Vec<String>>,
}

impl StandIn {
    fn new(outcome: DeliveryState) -> StandIn {
        StandIn { help: RefCell::new(None), language: None, outcome: Cell::new(Some(outcome)), send_done_before: Cell::new(false), sends: Cell::new(0), texts: RefCell::new(Vec::new()) }
    }
}

impl CoreCalls for StandIn {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let frame: ActInput = postcard::from_bytes(input).expect("a frame");
        if *verb == others::EGRESS_HELP_READ {
            return InnerCall::Done(bytes(&self.help.borrow().clone().expect("a help row")));
        }
        if *verb == others::PERSONA_EXPRESSION_GET {
            let live = self.language.iter().map(|tag| ExpressionLive { value: ExpressionValue::Language(tag.clone()), said_by: SaidBy::Stated, claim: RowKey::new(Name::new("memory.claim"), b"c".to_vec()), since: Moment(0) }).collect();
            return InnerCall::Done(bytes(&ExpressionSet { live }));
        }
        if *verb == others::TALK_TURN_POST {
            let post: TurnPost = read(&frame.args);
            self.texts.borrow_mut().extend(post.parts);
            return InnerCall::Done(bytes(&TurnPosted { turn: RowKey::new(Name::new("talk.turn"), b"turn-1".to_vec()) }));
        }
        if *verb == others::CHANNELS_READ {
            let delivery = Delivery { turn: RowKey::new(Name::new("talk.turn"), b"turn-1".to_vec()), thread: RowKey::new(Name::new("memory.record"), b"thread-1".to_vec()), identity: id("identity"), platform: Name::new("stand_in_platform"), word: "message".into(), state: self.outcome.get().expect("an outcome"), service_id: (self.outcome.get() == Some(DeliveryState::Delivered)).then(|| "stand-in-service-0001".to_owned()), reason: None, sender: id("ana"), made_at: Moment(0), changed_at: Moment(0), about: None };
            return InnerCall::Done(bytes(&ChannelsReadAnswer::Deliveries(vec![(RowKey::new(Name::new("channels.delivery"), b"d-1".to_vec()), delivery)])));
        }
        if *verb == others::CHANNELS_SEND {
            if self.send_done_before.get() {
                return InnerCall::DoneNotAtHand(core_pack_api::AnswerNotAtHand::NotKept);
            }
            self.sends.set(self.sends.get() + 1);
            let state = self.outcome.get().expect("an outcome");
            let service_id = (state == DeliveryState::Delivered).then(|| "stand-in-service-0001".to_owned());
            return InnerCall::Done(bytes(&Sent { delivery: RowKey::new(Name::new("channels.delivery"), b"d-1".to_vec()), state, service_id }));
        }
        InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("the bench does not answer {verb}")))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "not on the bench"))
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &core_pack_api::rows::store::BlobHash, _: core_pack_api::rows::store::ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "not on the bench"))
    }
    fn call_port(&self, call: &core_pack_api::PortCall, _: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> core_pack_api::PortAnswer {
        core_pack_api::PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no port {}", call.port)))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &BenchMemory
    }
}

struct Bench {
    store: Store,
    write: WriteHandle,
    body: TrustBody,
    acts: u64,
}

impl Bench {
    fn new() -> Bench {
        let (store, write) = Store::open_in_memory();
        Bench { store, write, body: body(), acts: 0 }
    }

    fn cx(&mut self, actor: Holder, place: Place, at: u64) -> ActContext {
        self.acts += 1;
        ActContext { actor, for_whom: actor, place, settings: defaults(), at: Moment(at), act: id(&format!("act-{}", self.acts)), scope: ScopeValue::nothing(actor.id, Moment(at)) }
    }

    fn own(&mut self, place: Place, at: u64) -> ActContext {
        let holder = pack_holder(&PACK);
        self.cx(holder, place, at)
    }

    fn call(&self, cx: &ActContext, entry: &Name, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        self.body.call(entry, cx, &self.store.snapshot(), input, core)
    }

    fn act(&mut self, cx: &ActContext, entry: &Name, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let answer = self.call(cx, entry, input, core)?;
        let stamp = Stamp { who: cx.actor.id, when: cx.at, basis: cx.act, machine: id("machine") };
        self.write.apply(Change::from_batch(answer.batch.clone(), &stamp)).expect("the batch lands");
        Ok(answer)
    }

    fn caller(&mut self, who: Holder, place: Place, entry: &Name, args: &impl Serialize, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let cx = self.cx(who, place, 10);
        self.act(&cx, entry, &ActInput { args: bytes(args), ..ActInput::default() }.encode(), core)
    }

    /// A live relation of ana's with bo, at ana's place.
    fn live_relation(&mut self, core: &dyn CoreCalls) -> RowKey {
        let thread = RowKey::new(Name::new("memory.record"), b"thread-1".to_vec());
        let named: RelationAnswer = read(&self.caller(person("ana"), home("ana"), &verbs::NAME, &NameArgs { contact: id("bo"), thread }, core).unwrap().output);
        let accepted: RelationAnswer = read(&self.caller(person("bo"), home("ana"), &verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 1, adult: true }, core).unwrap().output);
        assert_eq!(accepted.state, RelationState::Live);
        named.relation
    }

    fn rows<T: serde::de::DeserializeOwned + Serialize>(&self, table: &Name) -> Vec<(RowKey, T)> {
        self.store.snapshot().scan(table, &[]).into_iter().map(|(k, row)| (RowKey::new(table.clone(), k), row.read_in_form::<T>().unwrap())).collect()
    }

    /// The entry that hears, handed one written `egress.help` row about ana at `tier`.
    fn hear(&mut self, core: &StandIn, help_id: &str, tier: Tier) -> Answer {
        *core.help.borrow_mut() = Some(HelpRow { act: id(help_id), rule: "crisis".into(), tier, person: id("ana") });
        let change = HeardChange { key: RowKey::by_id(others::EGRESS_HELP, id(help_id)), kind: others::EGRESS_HELP, how: HeardHow::Written };
        let input = ActInput { args: bytes(&HeardChanges { changes: vec![change], more: false }), ..ActInput::default() }.encode();
        let cx = self.own(Place::whole_world(id("world")), 20);
        self.act(&cx, &verbs::HEARD, &input, core).expect("the entry that hears answers")
    }

    fn fire(&mut self, core: &StandIn, entry: &Name, notice: &RowKey) -> Result<Answer, Refusal> {
        let input = ActInput { args: bytes(notice), ..ActInput::default() }.encode();
        let cx = self.own(home("ana"), 30);
        self.act(&cx, entry, &input, core)
    }
}

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    // That every name it uses resolves is proved by the install in a real vault beside the packs it leans on.
    core_pack::validate(&declaration()).expect("the declaration validates");
    assert_eq!(declaration().pin(), declaration().pin());
}

proptest! {
    /// Old FIX 4435: one line per language by the primary subtag, case apart, after `-` or `_`; English for any other.
    #[test]
    fn the_fixed_words_are_picked_by_the_primary_subtag(region in "[A-Za-z]{0,8}", sep in "[-_]", other in "[a-z]{2,3}") {
        let ja = fixed_words::line_for(Some(&format!("jA{sep}{region}")));
        prop_assert_eq!(ja, std::str::from_utf8(declaration::WORDS_JA).unwrap());
        let en = std::str::from_utf8(declaration::WORDS_EN).unwrap();
        if other != "ja" {
            prop_assert_eq!(fixed_words::line_for(Some(&other)), en);
        }
        prop_assert_eq!(fixed_words::line_for(None), en);
    }
}

#[test]
fn sent_is_only_a_delivered_outcome() {
    use DeliveryState::*;
    for state in [Waiting, Sending, Delivered, Failed, Unknown, Cancelled, Held, Suppressed] {
        assert_eq!(notice_state_of(state) == NoticeState::Sent, state == Delivered, "{state:?}");
        // Only a proved failure is tried again; a suppressed send is final, as the old file failed it.
        assert_eq!(notice_state_of(state) == NoticeState::NotDelivered, state == Failed, "{state:?}");
    }
    assert_eq!(notice_state_of(Suppressed), NoticeState::Withdrawn);
}

#[test]
fn a_new_reach_is_a_new_version_that_voids_the_acceptance() {
    let (mut bench, core) = (Bench::new(), StandIn::new(DeliveryState::Delivered));
    let relation = bench.live_relation(&core);
    let other = RowKey::new(Name::new("memory.record"), b"thread-2".to_vec());
    let again: RelationAnswer = read(&bench.caller(person("ana"), home("ana"), &verbs::NAME, &NameArgs { contact: id("bo"), thread: other }, &core).unwrap().output);
    assert_eq!((again.relation.clone(), again.version, again.state), (relation.clone(), 2, RelationState::Named));
    // The old version's acceptance does not stand for the new one.
    let stale = bench.caller(person("bo"), home("ana"), &verbs::ACCEPT, &AcceptArgs { relation, version: 1, adult: true }, &core).unwrap_err();
    assert_eq!(stale.word, words::NOT_THE_NAMING_SHOWN);
}

#[test]
fn only_an_adult_contact_named_by_another_person_accepts() {
    let (mut bench, core) = (Bench::new(), StandIn::new(DeliveryState::Delivered));
    let thread = RowKey::new(Name::new("memory.record"), b"thread-1".to_vec());
    let me = bench.caller(person("ana"), home("ana"), &verbs::NAME, &NameArgs { contact: id("ana"), thread: thread.clone() }, &core).unwrap_err();
    assert_eq!(me.word, words::NOT_ANOTHER_PERSON);
    let named: RelationAnswer = read(&bench.caller(person("ana"), home("ana"), &verbs::NAME, &NameArgs { contact: id("bo"), thread }, &core).unwrap().output);
    let child = bench.caller(person("bo"), home("ana"), &verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 1, adult: false }, &core).unwrap_err();
    assert_eq!(child.word, words::NOT_AN_ADULT);
    let stranger = bench.caller(person("cy"), home("ana"), &verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 1, adult: true }, &core).unwrap_err();
    assert_eq!(stranger.word, words::NO_SUCH_RELATION);
    let ended_by_stranger = bench.caller(person("cy"), home("ana"), &verbs::END, &RelationRef { relation: named.relation }, &core).unwrap_err();
    assert_eq!(ended_by_stranger.word, words::NO_SUCH_RELATION);
}

#[test]
fn a_heard_route_to_help_makes_exactly_one_send_of_the_fixed_words_counted_at_the_far_side() {
    let (mut bench, mut core) = (Bench::new(), StandIn::new(DeliveryState::Delivered));
    core.language = Some("ja-JP".into());
    bench.live_relation(&core);
    let heard = bench.hear(&core, "help-1", Tier::Imminent);
    assert_eq!(heard.arms.len(), 1, "the send is armed, not made, by the entry that hears");
    assert_eq!(core.sends.get(), 0);
    let notices = bench.rows::<Notice>(&kinds::NOTICE);
    assert_eq!(notices.len(), 1);
    let key = notices[0].0.clone();
    let sent: NoticeAnswer = read(&bench.fire(&core, &verbs::NOTIFY, &key).unwrap().output);
    assert_eq!(sent.state, NoticeState::Sent);
    assert_eq!(core.sends.get(), 1);
    assert_eq!(*core.texts.borrow(), vec![std::str::from_utf8(declaration::WORDS_JA).unwrap().to_owned()]);
    // A replay of the firing sends nothing more, nor does the same route to help told again.
    let again: NoticeAnswer = read(&bench.fire(&core, &verbs::NOTIFY, &key).unwrap().output);
    assert_eq!((again.state, core.sends.get()), (NoticeState::Sent, 1));
    assert!(bench.hear(&core, "help-1", Tier::Imminent).arms.is_empty());
    assert_eq!((bench.rows::<Notice>(&kinds::NOTICE).len(), core.sends.get()), (1, 1));
}

#[test]
fn two_routes_to_help_while_a_notice_is_pending_make_one_notice() {
    let (mut bench, core) = (Bench::new(), StandIn::new(DeliveryState::Delivered));
    bench.live_relation(&core);
    bench.hear(&core, "help-1", Tier::Concern);
    let second = bench.hear(&core, "help-2", Tier::Imminent);
    assert!(second.arms.is_empty());
    assert_eq!(bench.rows::<Notice>(&kinds::NOTICE).len(), 1);
}

#[test]
fn an_ended_relation_withdraws_the_staged_notice_and_nothing_leaves() {
    let (mut bench, core) = (Bench::new(), StandIn::new(DeliveryState::Delivered));
    let relation = bench.live_relation(&core);
    bench.hear(&core, "help-1", Tier::Imminent);
    bench.caller(person("bo"), home("ana"), &verbs::END, &RelationRef { relation }, &core).unwrap();
    let key = bench.rows::<Notice>(&kinds::NOTICE)[0].0.clone();
    let answer = bench.fire(&core, &verbs::NOTIFY, &key).unwrap();
    assert_eq!(read::<NoticeAnswer>(&answer.output).state, NoticeState::Withdrawn);
    assert_eq!(answer.ends_in, Some(receipts::WITHDRAWN));
    assert_eq!(core.sends.get(), 0);
}

#[test]
fn a_route_to_help_with_no_live_relation_stages_nothing() {
    let (mut bench, core) = (Bench::new(), StandIn::new(DeliveryState::Delivered));
    let heard = bench.hear(&core, "help-1", Tier::Imminent);
    assert_eq!(heard.ends_in, Some(receipts::NO_LIVE_RELATION));
    assert!(bench.rows::<Notice>(&kinds::NOTICE).is_empty());
}

#[test]
fn a_failed_send_is_tried_again_after_the_key_and_an_unknown_one_is_not_sent_again() {
    let (mut bench, core) = (Bench::new(), StandIn::new(DeliveryState::Failed));
    bench.live_relation(&core);
    bench.hear(&core, "help-1", Tier::Imminent);
    let key = bench.rows::<Notice>(&kinds::NOTICE)[0].0.clone();
    let failed = bench.fire(&core, &verbs::NOTIFY, &key).unwrap();
    assert_eq!(read::<NoticeAnswer>(&failed.output).state, NoticeState::NotDelivered);
    let due = Moment(30 + declaration::RETRY_AFTER_SECONDS as u64 * 1_000);
    assert_eq!(format!("{:?}", failed.arms), format!("{:?}", Answer::default().arming(verbs::NOTIFY, key.clone(), due).arms));
    core.outcome.set(Some(DeliveryState::Unknown));
    let unknown = bench.fire(&core, &verbs::NOTIFY, &key).unwrap();
    assert_eq!(read::<NoticeAnswer>(&unknown.output).state, NoticeState::Uncertain);
    assert!(unknown.arms.is_empty(), "an outcome no one can tell is not tried again by itself");
    assert_eq!(core.sends.get(), 2);
    let after: NoticeAnswer = read(&bench.fire(&core, &verbs::NOTIFY, &key).unwrap().output);
    assert_eq!((after.state, core.sends.get()), (NoticeState::Uncertain, 2));
}

#[test]
fn a_send_made_in_an_earlier_run_of_the_act_is_not_made_again() {
    let (mut bench, core) = (Bench::new(), StandIn::new(DeliveryState::Delivered));
    bench.live_relation(&core);
    bench.hear(&core, "help-1", Tier::Imminent);
    core.send_done_before.set(true);
    let key = bench.rows::<Notice>(&kinds::NOTICE)[0].0.clone();
    let answer = bench.fire(&core, &verbs::NOTIFY, &key).unwrap();
    assert_eq!(read::<NoticeAnswer>(&answer.output).state, NoticeState::Going);
    assert_eq!(core.sends.get(), 0);
    assert_eq!(answer.arms.len(), 1, "its delivery is read by trust.settle");
    // The settling job finds the delivery by the notice's own turn and settles it from the channel's state.
    let settled: NoticeAnswer = read(&bench.fire(&core, &verbs::SETTLE, &key).unwrap().output);
    assert_eq!((settled.state, core.sends.get()), (NoticeState::Sent, 0));
}

#[test]
fn notify_and_settle_are_refused_to_a_person() {
    let (mut bench, core) = (Bench::new(), StandIn::new(DeliveryState::Delivered));
    let key = RowKey::new(kinds::NOTICE, b"any".to_vec());
    for entry in [verbs::NOTIFY, verbs::SETTLE] {
        let cx = bench.cx(person("ana"), home("ana"), 10);
        let refused = bench.call(&cx, &entry, &ActInput { args: bytes(&key), ..ActInput::default() }.encode(), &core).unwrap_err();
        assert_eq!(refused.word, words::NOT_OWN_ACT);
    }
    assert_eq!(core.sends.get(), 0);
}

#[test]
fn the_stored_notice_holds_refs_and_a_state_and_no_word() {
    let (mut bench, core) = (Bench::new(), StandIn::new(DeliveryState::Delivered));
    bench.live_relation(&core);
    bench.hear(&core, "help-1", Tier::Imminent);
    let key = bench.rows::<Notice>(&kinds::NOTICE)[0].0.clone();
    bench.fire(&core, &verbs::NOTIFY, &key).unwrap();
    let en = declaration::WORDS_EN;
    assert!(!core.texts.borrow().is_empty() && core.texts.borrow()[0].as_bytes() == en, "the words went out");
    for table in [kinds::NOTICE, kinds::RELATION] {
        for (_, row) in bench.store.snapshot().scan(&table, &[]) {
            assert!(!row.body.windows(en.len()).any(|w| w == en), "a stored row holds no word of the notice");
        }
    }
}

