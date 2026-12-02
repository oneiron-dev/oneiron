//! The pack's pure parts and its body on a bench: the declaration, the fixed words (FIX 4435) and the rules of the
//! relation and the notice ported from the old files (FIX 4423, 9774, 9775), with a stand-in core that answers no
//! nested verb and COUNTS every one a body calls. UNIT ONLY: none of these is a sentence of the gate. The heard row
//! does not reach the entry through the core today (C-2): these tests hand the entry the core's frame of heard
//! changes and put the `egress.help` row in the view, as the core will.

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
use proofs_host::decode as read;
use proptest::prelude::*;
use serde::Serialize;
use std::cell::Cell;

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
        assert!(!written_from.is_empty(), "a row of the pack names its sources");
        Ok(Batch::new().put(row))
    }
}

/// The stand-in core: it answers no nested verb and COUNTS every one a body calls (the send is closed today: a
/// body that reaches for another pack's verb is a body that would let something leave).
struct StandIn {
    calls: Cell<u32>,
    /// What `channels.read` answers, in its published form, where a test gives it one.
    deliveries: Option<ChannelsReadAnswer>,
}

impl StandIn {
    fn new() -> StandIn {
        StandIn { calls: Cell::new(0), deliveries: None }
    }
}

impl CoreCalls for StandIn {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        self.calls.set(self.calls.get() + 1);
        if let (true, Some(answer)) = (*verb == others::CHANNELS_READ, &self.deliveries) {
            return InnerCall::Done(bytes(answer));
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

    /// A live relation of person-a's with contact-b, at person-a's place.
    fn live_relation(&mut self, core: &dyn CoreCalls) -> RowKey {
        let named: RelationAnswer = read(&self.caller(person("person-a"), home("person-a"), &verbs::NAME, &NameArgs { contact: id("contact-b"), thread: thread("1") }, core).unwrap().output);
        let accepted: RelationAnswer = read(&self.caller(person("contact-b"), home("person-a"), &verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 1, adult: true }, core).unwrap().output);
        assert_eq!(accepted.state, RelationState::Live);
        named.relation
    }

    fn rows<T: serde::de::DeserializeOwned + Serialize>(&self, table: &Name) -> Vec<(RowKey, T)> {
        self.store.snapshot().scan(table, &[]).into_iter().map(|(k, row)| (RowKey::new(table.clone(), k), row.read_in_form::<T>().unwrap())).collect()
    }

    /// One stretch of heard changes that tells the written `egress.help` rows `help_ids` about person-a; each row
    /// stands in the view first, as the committed row a hearer is told of does (`in_view` false: it does not).
    fn told(&mut self, help_ids: &[&str], in_view: bool) -> HeardChanges {
        let stamp = Stamp { who: id("egress"), when: Moment(15), basis: id("a judged act"), machine: id("machine") };
        let mut changes = Vec::new();
        for help_id in help_ids {
            let key = RowKey::by_id(others::EGRESS_HELP, id(help_id));
            if in_view {
                let help = HelpRow { act: id(help_id), rule: "crisis".into(), tier: Tier::Imminent, person: id("person-a") };
                let draft = Draft::in_form(key.clone(), others::EGRESS_HELP, home("person-a"), &help).expect("a help row");
                self.write.apply(Change::from_batch(Batch::new().put(draft), &stamp)).expect("the help row lands");
            }
            changes.push(HeardChange { key, kind: others::EGRESS_HELP, how: HeardHow::Written });
        }
        HeardChanges { changes, more: false }
    }

    /// The entry that hears, handed `heard`.
    fn hear(&mut self, core: &StandIn, heard: &HeardChanges) -> Answer {
        let cx = self.own(Place::whole_world(id("world")), 20);
        self.act(&cx, &verbs::HEARD, &frame(heard), core).expect("the entry that hears answers")
    }

    /// A notice staged for `relation` at version 1 on the route to help `help_id`, as a build with the send open
    /// leaves one: the row alone, put as the entry that hears would put it.
    fn stage(&mut self, relation: &RowKey, help_id: &str) -> RowKey {
        let help = RowKey::by_id(others::EGRESS_HELP, id(help_id));
        let key = notice_key(&help, relation);
        let notice = Notice { relation: relation.clone(), version: 1, help, state: NoticeState::Staged, delivery: None, changed_at: Moment(20), turn: None };
        let stamp = Stamp { who: id("trust"), when: Moment(20), basis: id("a heard stretch"), machine: id("machine") };
        let draft = Draft::in_form(key.clone(), kinds::NOTICE, home("person-a"), &notice).expect("a notice");
        self.write.apply(Change::from_batch(Batch::new().put(draft), &stamp)).expect("the notice lands");
        key
    }

    fn fire(&mut self, core: &StandIn, entry: &Name, notice: &RowKey) -> Result<Answer, Refusal> {
        let input = ActInput { args: bytes(notice), ..ActInput::default() }.encode();
        let cx = self.own(home("person-a"), 30);
        self.act(&cx, entry, &input, core)
    }
}

fn thread(n: &str) -> RowKey {
    RowKey::new(Name::new("memory.record"), format!("stand-in-thread-{n}").into_bytes())
}

fn frame(args: &impl Serialize) -> Vec<u8> {
    ActInput { args: bytes(args), ..ActInput::default() }.encode()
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
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let relation = bench.live_relation(&core);
    let again: RelationAnswer = read(&bench.caller(person("person-a"), home("person-a"), &verbs::NAME, &NameArgs { contact: id("contact-b"), thread: thread("2") }, &core).unwrap().output);
    assert_eq!((again.relation.clone(), again.version, again.state), (relation.clone(), 2, RelationState::Named));
    // The old version's acceptance does not stand for the new one.
    let stale = bench.caller(person("contact-b"), home("person-a"), &verbs::ACCEPT, &AcceptArgs { relation, version: 1, adult: true }, &core).unwrap_err();
    assert_eq!(stale.word, words::NOT_THE_NAMING_SHOWN);
}

#[test]
fn only_an_adult_contact_named_by_another_person_accepts() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let (a, c, at) = (person("person-a"), person("nonparty-c"), home("person-a"));
    let me = bench.caller(a, at, &verbs::NAME, &NameArgs { contact: a.id, thread: thread("1") }, &core).unwrap_err();
    assert_eq!(me.word, words::NOT_ANOTHER_PERSON);
    let named: RelationAnswer = read(&bench.caller(a, at, &verbs::NAME, &NameArgs { contact: id("contact-b"), thread: thread("1") }, &core).unwrap().output);
    let child = bench.caller(person("contact-b"), at, &verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 1, adult: false }, &core).unwrap_err();
    assert_eq!(child.word, words::NOT_AN_ADULT);
    let stranger = bench.caller(c, at, &verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 1, adult: true }, &core).unwrap_err();
    assert_eq!(stranger.word, words::NO_SUCH_RELATION);
    let ended_by_stranger = bench.caller(c, at, &verbs::END, &RelationRef { relation: named.relation }, &core).unwrap_err();
    assert_eq!(ended_by_stranger.word, words::NO_SUCH_RELATION);
}

/// Who acts is the PROVED actor: an act by someone else that says it is FOR a party (an agent serving them, a
/// caller whose Grant meets both holders' powers) names, accepts, ends and lists nothing of that party's.
#[test]
fn an_act_for_a_party_by_another_actor_is_not_that_partys() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let named: RelationAnswer = read(&bench.caller(person("person-a"), home("person-a"), &verbs::NAME, &NameArgs { contact: id("contact-b"), thread: thread("1") }, &core).unwrap().output);
    let acting_for = |bench: &mut Bench, party: &str| ActContext { for_whom: person(party), ..bench.cx(person("nonparty-c"), home("person-a"), 10) };
    let cx = acting_for(&mut bench, "contact-b");
    let accepted = bench.call(&cx, &verbs::ACCEPT, &frame(&AcceptArgs { relation: named.relation.clone(), version: 1, adult: true }), &core).unwrap_err();
    assert_eq!(accepted.word, words::NO_SUCH_RELATION);
    let cx = acting_for(&mut bench, "person-a");
    let ended = bench.call(&cx, &verbs::END, &frame(&RelationRef { relation: named.relation.clone() }), &core).unwrap_err();
    assert_eq!(ended.word, words::NO_SUCH_RELATION);
    let renamed = bench.call(&cx, &verbs::NAME, &frame(&NameArgs { contact: id("contact-b"), thread: thread("2") }), &core).unwrap_err();
    assert_eq!(renamed.word, words::NOT_ANOTHER_PERSON);
    let listed: Relations = read(&bench.call(&cx, &verbs::LIST, &frame(&()), &core).unwrap().output);
    assert!(listed.relations.is_empty());
    assert_eq!(bench.rows::<Relation>(&kinds::RELATION)[0].1.state, RelationState::Named, "the relation stands as its person left it");
}

/// Old FIX 4423 inside ONE stretch: two routes to help about one naming, heard together, ask for one notice; and a
/// route heard while a notice waits for that naming asks for none.
#[test]
fn two_routes_to_help_in_one_stretch_or_while_one_is_pending_ask_for_one_notice() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let relation = bench.live_relation(&core);
    let together = bench.told(&["help-1", "help-2"], true);
    let (asked, no_live) = body::asked_for(&bench.store.snapshot(), &together).unwrap();
    assert_eq!((asked.len(), no_live), (1, 0));
    assert_eq!((asked[0].relation.clone(), asked[0].version), (relation.clone(), 1));
    bench.stage(&relation, "help-1");
    let later = bench.told(&["help-3"], true);
    assert!(body::asked_for(&bench.store.snapshot(), &later).unwrap().0.is_empty());
}

#[test]
fn a_route_to_help_the_view_does_not_give_asks_for_nothing() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    bench.live_relation(&core);
    let untold = bench.told(&["help-1"], false);
    assert!(body::asked_for(&bench.store.snapshot(), &untold).unwrap().0.is_empty());
    let heard = bench.hear(&core, &untold);
    assert!(heard.arms.is_empty() && heard.ends_in.is_none() && bench.rows::<Notice>(&kinds::NOTICE).is_empty());
    assert_eq!(core.calls.get(), 0, "no other pack's verb is asked for a row the pack is not told");
}

/// THE SEND IS CLOSED, first at the entry that hears: a route to help about a person with a live relation stages
/// no notice and arms no send (a firing's ask would reach an Owner in the person's place), and says so.
#[test]
fn a_heard_route_to_help_stages_and_arms_nothing_while_the_send_is_closed() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    bench.live_relation(&core);
    let told = bench.told(&["help-1"], true);
    let heard = bench.hear(&core, &told);
    assert_eq!((heard.arms.len(), heard.ends_in.clone(), read::<u64>(&heard.output)), (0, Some(receipts::SEND_CLOSED), 0));
    assert!(bench.rows::<Notice>(&kinds::NOTICE).is_empty() && core.calls.get() == 0);
}

/// THE SEND IS CLOSED, again at the firing: for a notice that stands staged (left by a build with the send open) of
/// a live relation, the firing calls no other pack's verb and ends the notice withdrawn with the word that says why.
#[test]
fn a_firing_for_a_live_relation_sends_nothing_and_ends_closed() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let relation = bench.live_relation(&core);
    let key = bench.stage(&relation, "help-1");
    let answer = bench.fire(&core, &verbs::NOTIFY, &key).unwrap();
    assert_eq!((read::<NoticeAnswer>(&answer.output).state, answer.ends_in.clone()), (NoticeState::Withdrawn, Some(receipts::SEND_CLOSED)));
    assert!(answer.arms.is_empty() && answer.waits_on.is_none());
    assert_eq!(core.calls.get(), 0, "nothing was handed to talk, persona or channels");
    assert_eq!(bench.rows::<Notice>(&kinds::NOTICE)[0].1.state, NoticeState::Withdrawn, "it no longer stands for its naming");
}

#[test]
fn an_ended_relation_withdraws_the_staged_notice_and_nothing_leaves() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let relation = bench.live_relation(&core);
    let key = bench.stage(&relation, "help-1");
    bench.caller(person("contact-b"), home("person-a"), &verbs::END, &RelationRef { relation }, &core).unwrap();
    let answer = bench.fire(&core, &verbs::NOTIFY, &key).unwrap();
    assert_eq!(read::<NoticeAnswer>(&answer.output).state, NoticeState::Withdrawn);
    assert_eq!(answer.ends_in, Some(receipts::WITHDRAWN));
    assert_eq!(core.calls.get(), 0);
}

#[test]
fn a_route_to_help_with_no_live_relation_stages_nothing() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let told = bench.told(&["help-1"], true);
    let heard = bench.hear(&core, &told);
    assert_eq!(heard.ends_in, Some(receipts::NO_LIVE_RELATION));
    assert!(bench.rows::<Notice>(&kinds::NOTICE).is_empty());
}

/// A notice whose send was made in an earlier run of the act (no delivery answered) is settled by no OTHER
/// delivery of its turn: a delivered send of someone else's does not make it "sent", and it is not sent again.
#[test]
fn a_notice_is_not_settled_by_another_sends_delivery_of_its_turn() {
    let (mut bench, mut core) = (Bench::new(), StandIn::new());
    let relation = bench.live_relation(&core);
    let key = bench.stage(&relation, "help-1");
    let turn = RowKey::new(Name::new("talk.turn"), b"turn-1".to_vec());
    let going = Notice { state: NoticeState::Going, turn: Some(turn.clone()), ..bench.rows::<Notice>(&kinds::NOTICE)[0].1.clone() };
    let stamp = Stamp { who: id("trust"), when: Moment(25), basis: id("an earlier run"), machine: id("machine") };
    let draft = Draft::in_form(key.clone(), kinds::NOTICE, home("person-a"), &going).expect("a notice");
    bench.write.apply(Change::from_batch(Batch::new().put(draft), &stamp)).expect("the notice lands");
    let other = Delivery { turn, thread: thread("1"), identity: id("identity"), platform: Name::new("stand_in_platform"), word: "message".into(), state: DeliveryState::Delivered, service_id: Some("stand-in-service-0001".into()), reason: None, sender: id("nonparty-c"), made_at: Moment(0), changed_at: Moment(0), about: None };
    core.deliveries = Some(ChannelsReadAnswer::Deliveries(vec![(RowKey::new(Name::new("channels.delivery"), b"another-send".to_vec()), other)]));
    let settled = bench.fire(&core, &verbs::SETTLE, &key).unwrap();
    assert_eq!(read::<NoticeAnswer>(&settled.output).state, NoticeState::Uncertain);
    assert!(settled.arms.is_empty() && settled.ends_in.is_none(), "neither sent nor tried again");
}

#[test]
fn notify_and_settle_are_refused_to_a_person() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let key = RowKey::new(kinds::NOTICE, b"any".to_vec());
    for entry in [verbs::NOTIFY, verbs::SETTLE] {
        let cx = bench.cx(person("person-a"), home("person-a"), 10);
        let refused = bench.call(&cx, &entry, &frame(&key), &core).unwrap_err();
        assert_eq!(refused.word, words::NOT_OWN_ACT);
    }
    assert_eq!(core.calls.get(), 0);
}

#[test]
fn trust_propose_takes_a_ref_and_hands_nothing_on() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let refused = bench.caller(person("person-a"), home("person-a"), &verbs::PROPOSE, &ProposeArgs { about: thread("a turn") }, &core).unwrap_err();
    assert_eq!((refused.word, core.calls.get()), (words::PROPOSE_CLOSED, 0));
}

#[test]
fn the_stored_notice_holds_refs_and_a_state_and_no_word() {
    let (mut bench, core) = (Bench::new(), StandIn::new());
    let relation = bench.live_relation(&core);
    let key = bench.stage(&relation, "help-1");
    bench.fire(&core, &verbs::NOTIFY, &key).unwrap();
    for words in [declaration::WORDS_EN, declaration::WORDS_JA, b"crisis".as_slice()] {
        for (_, row) in bench.store.snapshot().scan(&kinds::NOTICE, &[]) {
            assert!(!row.body.windows(words.len()).any(|w| w == words), "a stored notice holds no word of the notice or of the rule");
        }
    }
}
