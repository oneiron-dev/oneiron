//! The Dreamer in the engine, end to end, each phase in one rooted vault with the real packs. Every model is a scripted
//! filler of `model.slot` that keeps what it was sent: no host, no network and no live model; every word is made up.
//!
//! 1. Where the words of a pass may go: private ones to a model on this machine and to no other, and a pass that cannot
//!    be proved to stay here is refused before anything is sent.
//! 2. The wake: the Owner installs the pack, admits the Dreamer and sets the switch, and the vault's own clock wakes it.
//! 3. The cycle: a wake, what is owed, the claims settled, the pass over an imported conversation with its findings, and
//!    the erase that takes all of it. Nothing of it asks recall.

#[allow(dead_code)]
#[path = "session_claims/bed.rs"]
mod bed;
#[allow(dead_code)]
#[path = "../../test_model.rs"]
mod test_model;

use core_gate::core_body::part_a::memory::{PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput};
use core_gate::core_body::part_b::people::{ENROL_KEY, EnrolKeyArgs};
use core_gate::types::{CallAnswer, CallId, CallReq, Receipt};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{ClaimBody, EntityBody, EntityId, Source, TABLE_CLAIM, TABLE_ENTITY, claim_of_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, RowKey};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_secret::{KeyHandle, Keystore};
use forms_claim_extraction::{SourceAt, Speaker, Subject};
use forms_dispatch::{InboxArgs, InboxShown, WakeArgs, WakeShown};
use forms_model_call::{WIRE_CHAT_PACK, WIRE_CHAT_SERVERS_KEY};
use pack_claim_extraction::forms::{CandidatesAsked, CandidatesFound, OwedPage, OwedPageAsked, OwedState, SpansChanged, SpansNamed};
use pack_agent_dispatch::forms::Woken;
use pack_dreamer::forms::{Admitted, PassAsked, PassDone};
use pack_dreamer::{RECIPE_PATH, agent, files, jobs, keys, kinds, model as switch, model_switch, recipe_row, words};
use pack_memory_consolidation::forms::{HeldWhy, ItemOutcome, SettleAsked, Settled};
use pack_model_routing::forms::{CallKind, Locality, Part, Provider, RowsChanged, SlotRequest};
use pack_model_routing::{keys as routing_keys, verbs as routing};
use pack_notes::forms::{CreateArgs, Created, EditArgs, Edited, NoteNamed, NoteState, Overrides, RelayBriefView};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const MARKER: &str = "PRIVATE-MARKER-42";
const HALF_AN_HOUR: u64 = 30 * 60 * 1_000;

fn home() -> Place {
    bed::home()
}

fn vault_place() -> Place {
    core_vault::log::log_place()
}

fn record(v: &mut Vault, origin: &str, text: &str, level: u8) -> RowKey {
    let new = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level,
        written_from: vec![],
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    v.owner_at(PUT_RECORD, &new, home())
}

// ---- Phase 1: where the words may go ----

const EMBER: &str = "muse-ember-1.1";
const LOOPBACK: &str = "127.0.0.1:11434";

/// Everything one filler was sent, request by request.
type Sent = Arc<Mutex<Vec<String>>>;

fn words_of(request: &SlotRequest) -> String {
    let parts = request.messages.iter().flat_map(|message| &message.parts);
    parts.filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
}

/// A filler that answers one line and keeps what it was sent.
fn filler(build: Build, pack: &str, wire_model: &'static str, more: impl FnOnce(&mut core_pack_api::Declaration)) -> (Build, Sent) {
    let sent = Sent::default();
    let kept = sent.clone();
    let mut slot = test_model::slot(pack, CallKind::Generate, &[wire_model], false, move |_, _, request| {
        assert_eq!(request.model, wire_model);
        kept.lock().unwrap().push(words_of(&request));
        (test_model::served("curlew-line: one thing was said", None), Batch::new())
    });
    more(&mut slot.declaration);
    (build.with_pack(slot.declaration.clone(), slot), sent)
}

struct Routes {
    v: Vault,
    here: Sent,
    cloud: Sent,
    relay: Sent,
}

const HERE: &str = "offer-here";
const CLOUD: &str = "offer-ember";
const RELAY: &str = "offer-relay";

impl Routes {
    /// Three offers the Dreamer's role may be bound to: a model in this process, a cloud, and a server on this machine's
    /// loopback, each through a filler of its own.
    fn open() -> Routes {
        let build = Build::default().with_pack(pack_model_routing::declaration(), pack_model_routing::body());
        let (build, here) = filler(build, "inprocess", "here-model", |_| ());
        let (build, cloud) = filler(build, "ember", EMBER, |_| ());
        // The declaration of the pack `model-wire` for its servers: the Owner's alone to set, with his confirm.
        let (build, relay) = filler(build, WIRE_CHAT_PACK, "relay-model", |d| {
            let empty = Value::Map(BTreeMap::new());
            let servers = KeyDecl::new(WIRE_CHAT_SERVERS_KEY, empty.clone(), empty, CompareRule::NotComparable);
            d.keys.push(servers.at(&[PlaceKind::Vault]).risky());
        });
        let build = build.with_pack(pack_dreamer::declaration(), pack_dreamer::body());
        let declarations = build.compiled.clone();
        let mut v = Vault::open(build);
        for declaration in &declarations {
            v.install(declaration);
        }
        let position = switch::row(&model_switch::FIRST).expect("the first position has its row");
        let own = test_model::model(&format!("family/{}", position.model), CallKind::Generate);
        let ember = test_model::model(&format!("family/{EMBER}"), CallKind::Generate);
        let relayed = Provider { name: "relay".into(), locality: Locality::OwnServer, ..test_model::provider(WIRE_CHAT_PACK, Some(LOOPBACK)) };
        for model in [&own, &ember] {
            test_model::put(&mut v, home(), routing::MODEL_PUT, model);
        }
        for (provider, offer) in [
            (test_model::provider("inprocess", None), test_model::offer(HERE, "inprocess", &own, "here-model")),
            (test_model::provider("ember", Some("ember.example.com")), test_model::offer(CLOUD, "ember", &ember, EMBER)),
            (relayed, test_model::offer(RELAY, "relay", &own, "relay-model")),
        ] {
            test_model::put(&mut v, home(), routing::PROVIDER_PUT, &provider);
            test_model::put(&mut v, home(), routing::OFFER_PUT, &offer);
        }
        let _: RowsChanged = v.owner(routing::HERE_REPORT, &(), home());
        Routes { v, here, cloud, relay }
    }

    fn bind(&mut self, offers: &[&str]) {
        let offers = offers.iter().map(|offer| Value::Text((*offer).into())).collect();
        let roles = BTreeMap::from([(model_switch::FIRST.to_string(), Value::List(offers))]);
        self.v.put_setting(routing_keys::ROLES, Value::Map(roles));
    }

    fn pass(&mut self, rows: &[&RowKey]) -> CallAnswer {
        let rows = rows.iter().copied().cloned().collect();
        self.v.owner_answer(pack_dreamer::verbs::PASS, &PassAsked { rows }, home())
    }

    /// The pass is done; its note has the band of the highest row it read.
    #[track_caller]
    fn passes(&mut self, rows: &[&RowKey], band: u8) {
        let answer = self.pass(rows);
        let passed: PassDone = decode(&done(answer, &pack_dreamer::verbs::PASS).0);
        let note = RowKey::by_id(TABLE_ENTITY, passed.note.0);
        let (_, row) = self.v.rows_and_reopen().into_iter().find(|(key, _)| *key == note).expect("the note stands");
        assert_eq!(row.read::<EntityBody>().unwrap().level, band);
    }

    /// How many requests each filler has had: here, the cloud, the loopback server.
    fn counts(&self) -> [usize; 3] {
        [&self.here, &self.cloud, &self.relay].map(|sent| sent.lock().unwrap().len())
    }

    /// The pass is refused at the fence and no filler was sent a thing.
    #[track_caller]
    fn refuses(&mut self, rows: &[&RowKey]) {
        let before = self.counts();
        assert_eq!(refused(self.pass(rows)).word, words::ROUTE_NOT_PROVED);
        assert_eq!(self.counts(), before, "refused before any request");
    }
}

fn attested(on_device: bool) -> Value {
    let server = BTreeMap::from([
        ("url".to_string(), Value::Text(format!("http://{LOOPBACK}/v1"))),
        ("transport".to_string(), Value::Text("json".into())),
        ("on_device".to_string(), Value::Bool(on_device)),
    ]);
    Value::Map(BTreeMap::from([("relay".to_string(), Value::Map(server))]))
}

#[test]
fn phase_1_private_words_reach_a_model_on_this_machine_alone_and_public_words_may_go_to_the_cloud() {
    let mut r = Routes::open();
    let private = record(&mut r.v, "said/private", &format!("The code of the boathouse is {MARKER}."), level::PRIVATE);
    let public = record(&mut r.v, "said/public", "The ferry leaves at nine.", level::PUBLIC);
    let sensitive = record(&mut r.v, "said/sensitive", "The heron has a fever.", level::SENSITIVE);
    let restricted = record(&mut r.v, "said/restricted", "Nobody is told of this.", level::RESTRICTED);

    // The role is bound to the cloud first and to this machine second: a private row leaves by neither order nor luck.
    r.bind(&[CLOUD, HERE]);
    r.passes(&[&private], level::PRIVATE);
    r.passes(&[&public, &private], level::PRIVATE);
    r.passes(&[&sensitive], level::SENSITIVE);
    assert_eq!(r.counts(), [3, 0, 0], "the cloud was sent nothing");
    assert!(r.here.lock().unwrap()[..2].iter().all(|sent| sent.contains(MARKER)));
    // Public words take the binding as the Owner made it.
    r.passes(&[&public], level::PUBLIC);
    assert_eq!(r.counts(), [3, 1, 0]);
    // What is restricted is handed to no model at all.
    r.refuses(&[&restricted]);

    // The cloud alone: refused before any request, whole or in pages, and public words still go.
    r.bind(&[CLOUD]);
    r.refuses(&[&private]);
    r.v.put_setting(keys::PASS_ROWS_MAX, Value::Int(1));
    r.refuses(&[&public, &private]);
    r.passes(&[&public], level::PUBLIC);
    assert_eq!(r.counts(), [3, 2, 0]);

    // A server on loopback may relay to anybody: it is a third party until the Owner says it is not, and again at once
    // when he takes that back.
    r.bind(&[RELAY]);
    r.refuses(&[&private]);
    r.v.put_setting(WIRE_CHAT_SERVERS_KEY, attested(false));
    r.refuses(&[&private]);
    r.v.put_setting(WIRE_CHAT_SERVERS_KEY, attested(true));
    r.passes(&[&private], level::PRIVATE);
    assert_eq!(r.counts(), [3, 2, 1]);
    assert!(r.relay.lock().unwrap()[0].contains(MARKER));
    r.v.clear_setting(WIRE_CHAT_SERVERS_KEY);
    r.refuses(&[&private]);

    let cloud = r.cloud.lock().unwrap().clone();
    assert!(cloud.iter().all(|sent| !sent.contains(MARKER) && sent.contains("The ferry leaves at nine.")));
}

// ---- The Dreamer's seat ----

/// The Dreamer as it acts: an agent of the vault with a key of its own seat, which the Owner enrolled.
struct Dreamer {
    person: PersonId,
    keystore: Keystore,
    key: KeyHandle,
    calls: u64,
}

impl Dreamer {
    /// What the Owner does once after the install: admit it, give its seat a key, and switch the wakes on.
    fn admitted(v: &mut Vault) -> Dreamer {
        let admitted: Admitted = v.owner(pack_dreamer::verbs::ADMIT, &(), vault_place());
        let person = admitted.agent;
        let mut keystore = Keystore::in_memory();
        let key = keystore.generate();
        let public = keystore.public(&key).unwrap();
        let vault = v.host().gate().open_report().unwrap().vault;
        let class = KeyClass::Device;
        let held = possession_message(vault, person, public, class);
        let possession = keystore.sign(&key, PURPOSE_KEY_POSSESSION, &held);
        let enrolled = v.owner_answer(ENROL_KEY, &EnrolKeyArgs { person, key: public, class, possession }, vault_place());
        v.done_or_confirmed(enrolled, &ENROL_KEY);
        v.name_agent(person);
        Dreamer { person, keystore, key, calls: 0 }
    }

    fn answer<T: Serialize>(&mut self, v: &mut Vault, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.calls += 1;
        let call = CallId::of(&[b"the Dreamer's call", &self.calls.to_le_bytes()]);
        v.machine.later(10);
        let message = v.host().challenge(call).message();
        let signature = self.keystore.sign(&self.key, core_people::proof::PURPOSE_CALLER_PROOF, &message).unwrap();
        let presented = core_people::Presented::Key { key: self.keystore.public(&self.key).unwrap(), signature };
        let input = ActInput { args: postcard::to_allocvec(args).unwrap(), ..ActInput::default() }.encode();
        v.host().call(CallReq { call, verb, input, presented, for_whom: None, place })
    }

    #[track_caller]
    fn does<T: Serialize, O: DeserializeOwned>(&mut self, v: &mut Vault, verb: Name, args: &T) -> O {
        let answer = self.answer(v, verb.clone(), args, home());
        decode(&done(answer, &verb).0)
    }

    fn inbox(&mut self, v: &mut Vault) -> Vec<WakeShown> {
        let args = InboxArgs { agent: self.person.0, cursor: vec![], size: None };
        let answer = self.answer(v, pack_agent_dispatch::verbs::INBOX, &args, vault_place());
        decode::<InboxShown>(&done(answer, &pack_agent_dispatch::verbs::INBOX).0).wakes
    }
}

// ---- Phase 2: the wake ----

#[test]
fn phase_2_the_vaults_own_clock_wakes_the_admitted_dreamer_once_for_each_occurrence() {
    let build = Build::default()
        .with_pack(pack_agent_dispatch::declaration(), pack_agent_dispatch::body())
        .with_pack(pack_dreamer::declaration(), pack_dreamer::body());
    let mut v = Vault::open(build);
    v.install(&pack_agent_dispatch::declaration());
    v.install(&pack_dreamer::declaration());
    let mut dreamer = Dreamer::admitted(&mut v);
    v.tick_after(10 * HALF_AN_HOUR);
    assert!(dreamer.inbox(&mut v).is_empty(), "no wake before the Owner sets the switch");
    // Admitted once: the second call finds the same agent and makes nothing.
    let again: Admitted = v.owner(pack_dreamer::verbs::ADMIT, &(), vault_place());
    assert_eq!(again.agent, dreamer.person);

    v.put_setting(keys::WAKES_ON, Value::Bool(true));
    v.tick_after(1_000);
    v.ticks(2);
    let first = dreamer.inbox(&mut v);
    let handed: Vec<Option<RowKey>> = first.iter().map(|wake| wake.from.clone()).collect();
    assert_eq!(handed.len(), 2, "one wake for each job: {first:?}");
    for path in [files::CONTINUOUS, files::SUGGEST] {
        assert!(handed.contains(&Some(recipe_row(path))), "{path}");
    }
    assert!(first.iter().all(|wake| wake.cause.kind == jobs::OCCURRENCE));
    // The recipe a wake hands on is a row the Dreamer reads, and it names the file.
    for wake in &first {
        let stored = v.rows_and_reopen();
        let (_, row) = stored.iter().find(|(key, _)| Some(key) == wake.from.as_ref()).expect("the recipe's row stands");
        let path = row.read::<EntityBody>().unwrap().fields.remove(RECIPE_PATH).unwrap();
        assert!([files::CONTINUOUS, files::SUGGEST].contains(&path.as_str()));
    }

    // Ticks inside the cadence make no wake; past it the continuous job makes one more, of its own occurrence.
    v.ticks(4);
    v.reopen();
    v.ticks(4);
    assert_eq!(dreamer.inbox(&mut v), first);
    v.tick_after(HALF_AN_HOUR);
    let second = dreamer.inbox(&mut v);
    assert_eq!((second.len(), &second[..2]), (3, &first[..]));
    let last = second[2].clone();
    assert_eq!(last.from, Some(recipe_row(files::CONTINUOUS)));
    assert!(first.iter().all(|wake| wake.cause != last.cause && wake.wake != last.wake));

    // The id of a wake is its agent and its cause: telling the same wake again answers it and keeps one.
    assert_eq!(last.wake, pack_agent_dispatch::wake_id(&dreamer.person.0, &last.cause));
    let told = WakeArgs { agent: dreamer.person.0, cause: last.cause.clone(), line: None, class: Some(2), job: None, from: last.from.clone() };
    for _ in 0..2 {
        let woken: Woken = v.owner(pack_agent_dispatch::verbs::WAKE, &told, vault_place());
        assert_eq!(woken.wake, last.wake);
    }
    assert_eq!(dreamer.inbox(&mut v), second);

    // Switched off, the clock is silent again.
    v.put_setting(keys::WAKES_ON, Value::Bool(false));
    v.tick_after(4 * HALF_AN_HOUR);
    assert_eq!(dreamer.inbox(&mut v), second);
}

// ---- Phase 3: the cycle ----

const NOTED: &str = "Mira keeps the heron survey in the boathouse. PRIVATE-MARKER-42";

fn new_note(kind: &str, text: &str, source: Option<Source>) -> CreateArgs {
    CreateArgs {
        kind: kind.into(),
        title: "Survey".into(),
        text: text.into(),
        tags: vec![],
        about: vec![],
        overrides: Overrides::default(),
        source,
        written_from: vec![],
        origin: None,
    }
}

/// The receipt of every act the vault keeps one of.
fn acts(v: &mut Vault) -> Vec<Receipt> {
    let rows = v.rows_and_reopen().into_iter().filter(|(key, _)| key.table == core_gate::kinds::TABLE_RECEIPT);
    rows.map(|(_, row)| row.read_in_form::<Receipt>().expect("a receipt's form")).collect()
}

fn stands(v: &mut Vault, key: &RowKey) -> bool {
    v.rows_and_reopen().iter().any(|(at, _)| at == key)
}

fn owed(dreamer: &mut Dreamer, v: &mut Vault) -> Vec<SourceAt> {
    let asked = OwedPageAsked { state: Some(OwedState::Owed), after: None, limit: 100 };
    let page: OwedPage = dreamer.does(v, pack_claim_extraction::verbs::OWED_PAGE, &asked);
    page.spans.into_iter().map(|span| span.source).collect()
}

#[test]
fn phase_3_a_wake_settles_what_is_owed_passes_over_the_import_and_an_erase_takes_all_that_was_made() {
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_agent_dispatch::declaration(), pack_agent_dispatch::body())
        .with_pack(pack_entity_resolution::declaration(), pack_entity_resolution::body())
        .with_pack(pack_memory_consolidation::declaration(), pack_memory_consolidation::body());
    let mut bed = bed::Bed::beside(build);
    // The person the note is about, at the note's own place, who goes by another name there.
    let fields = BTreeMap::from([("alias.0".to_string(), "Mira".to_string())]);
    let person = PutEntityInput {
        kind: Name::new("memory.contact"),
        origin: b"contact/one".to_vec(),
        label: "Miriam Vale".into(),
        fields,
        level: level::PRIVATE,
        written_from: vec![],
    };
    let miriam: RowKey = bed.vault.owner_at(PUT_ENTITY, &person, home());
    let mut dreamer = Dreamer::admitted(&mut bed.vault);

    // A research note the Dreamer wrote, of a kind that is read once it is sealed, and a conversation the keeper
    // brought in.
    let created: Created = dreamer.does(&mut bed.vault, pack_notes::verbs::CREATE, &new_note("research", NOTED, Some(Source::Generated)));
    let note = RowKey::by_id(TABLE_ENTITY, created.note);
    let brief: RelayBriefView = bed.vault.owner(pack_notes::verbs::BRIEF_VIEW, &NoteNamed { note: created.note }, home());
    let version = brief.row_version.expect("the note's own read gives the version of its row");
    let said = json!([{"kind": "text", "text": "Mira moves to Osaka in March."}]);
    let kept = bed.ingest(&bed::session("one", vec![bed::message("m-1", "assistant", said)]));
    let (turn, message) = kept[0].clone();
    bed.settle();
    let v = &mut bed.vault;
    let before = owed(&mut dreamer, v);
    assert_eq!(before.iter().map(|source| &source.key).collect::<Vec<_>>(), [&turn], "the note is not owed unsealed");
    let asked = |source: SourceAt| CandidatesAsked { sources: vec![source] };
    let unsealed: CandidatesFound = dreamer.does(v, pack_claim_extraction::verbs::CANDIDATES, &asked(SourceAt { key: note.clone(), version }));
    assert_eq!(unsealed.unread[0].why, pack_claim_extraction::forms::UnreadWhy::ExcludedByNotePolicy);
    let _: NoteState = v.owner(pack_notes::verbs::SEAL, &NoteNamed { note: created.note }, home());
    let rowing = new_note("observation", "Mira rows on Sundays.", Some(Source::UserStated));
    let of_the_owner: Created = v.owner(pack_notes::verbs::CREATE, &rowing, home());
    bed.settle();

    // The wake: the clock's, for the continuous recipe.
    let v = &mut bed.vault;
    v.put_setting(keys::WAKES_ON, Value::Bool(true));
    v.tick_after(1_000);
    v.ticks(2);
    assert!(dreamer.inbox(v).iter().any(|wake| wake.from == Some(recipe_row(files::CONTINUOUS))));

    // What is owed, by the version the note's own read gave.
    let sources = owed(&mut dreamer, v);
    assert!(sources.contains(&SourceAt { key: note.clone(), version }), "sealed, it is owed at the version its brief gave: {sources:?}");

    // The Owner's own note, read by the Dreamer: Memory proves that every operation of its text is the Owner's, a
    // person's own statement, whoever reads it. So its words are a person's, and what they say of Mira settles at once
    // as a new claim; nothing waits for a person, and its span is done.
    let of_the_owner = RowKey::by_id(TABLE_ENTITY, of_the_owner.note);
    let his: Vec<SourceAt> = sources.iter().filter(|source| source.key == of_the_owner).cloned().collect();
    let found: CandidatesFound = dreamer.does(v, pack_claim_extraction::verbs::CANDIDATES, &CandidatesAsked { sources: his.clone() });
    assert!(found.unread.is_empty() && found.candidates.len() == 1, "{found:?}");
    assert_eq!(found.candidates[0].speaker, Speaker::Person, "the Owner wrote every word of it, and said so");
    assert!(matches!(&found.candidates[0].subject, Subject::Named { name, .. } if name == "Mira"));
    let settled: Settled = dreamer.does(v, pack_memory_consolidation::verbs::SETTLE, &SettleAsked { candidates: found.candidates });
    let ItemOutcome::NewClaim { claim } = &settled.items[0].outcome else { panic!("{settled:?}") };
    assert_eq!(claim_of_key(claim).map(|(subject, _)| RowKey::by_id(TABLE_ENTITY, subject.0)), Some(miriam), "the name is hers by her alias");
    let marked: SpansChanged = dreamer.does(v, pack_claim_extraction::verbs::OWED_DONE, &SpansNamed { spans: his });
    assert_eq!(marked.changed, 1);
    assert!(!owed(&mut dreamer, v).iter().any(|source| source.key == of_the_owner), "settled, its span is owed no more");

    // The Dreamer's own sealed note says the same of her: the candidates, the settlement and the marks. It is an
    // agent's word beside the Owner's, so the claim keeps its author and gains one source.
    let of_the_note: Vec<SourceAt> = sources.iter().filter(|source| source.key == note).cloned().collect();
    let found: CandidatesFound = dreamer.does(v, pack_claim_extraction::verbs::CANDIDATES, &CandidatesAsked { sources: of_the_note.clone() });
    assert!(found.unread.is_empty() && found.candidates.len() == 1, "{found:?}");
    assert_eq!(found.candidates[0].speaker, Speaker::Agent, "the Dreamer wrote every word of its own note");
    let beside: Settled = dreamer.does(v, pack_memory_consolidation::verbs::SETTLE, &SettleAsked { candidates: found.candidates });
    assert_eq!(beside.items[0].outcome, ItemOutcome::Supported { head: claim.clone() }, "{beside:?}");
    let marked: SpansChanged = dreamer.does(v, pack_claim_extraction::verbs::OWED_DONE, &SpansNamed { spans: of_the_note });
    assert_eq!(marked.changed, 1);

    // The pass over the import, with the note beside it: one note and one finding, both the pack's own writing.
    let finding = json!({"about": "Mira", "word": "dreamer.finding.change", "finding": "She moves to Osaka.",
        "evidence": [{"kind": "text", "quote": "moves to Osaka"}]});
    bed.script(&json!({"note": "Mira is on the move.", "findings": [finding]}));
    let rows = vec![turn.clone(), note.clone(), bed.mira.clone()];
    let v = &mut bed.vault;
    let passed: PassDone = dreamer.does(v, pack_dreamer::verbs::PASS, &PassAsked { rows });
    let [found] = passed.findings.as_slice() else { panic!("{passed:?}") };
    let dreamt = RowKey::by_id(TABLE_ENTITY, passed.note.0);
    let stored = bed.stored();
    assert!([&turn, &note].iter().all(|source| stored.written_from(&dreamt).contains(source)));
    assert!(stored.written_from(found).contains(&message));
    assert_eq!(found.table, TABLE_CLAIM);
    let row = core_pack_api::rows::store::View::get(&stored, found).unwrap();
    assert_eq!((row.kind.clone(), row.read::<ClaimBody>().unwrap().predicate), (kinds::FINDING, Name::new("dreamer.finding.change")));
    assert!(bed.lines(EntityId(passed.note.0)).contains("on the move"));

    // The erases: the private note takes every row that names it as a source, the claim it stood behind and the
    // Dreamer's note among them; the message its finding.
    let v = &mut bed.vault;
    assert!([claim, found, &dreamt].iter().all(|key| stands(v, key)));
    v.erase(&note, home());
    assert!(![claim, &dreamt].iter().any(|key| stands(v, key)), "what was made from the note went with it");
    assert!(stands(v, &of_the_owner), "the Owner's own note is no row of it");
    assert!(stands(v, found));
    v.erase(&message, home());
    assert!(!stands(v, found), "and the finding with its message");

    // All of it by the reads that name their rows: recall was asked nothing.
    let acts = acts(v);
    for verb in [pack_dreamer::verbs::PASS, pack_memory_consolidation::verbs::SETTLE, pack_agent_dispatch::verbs::WAKE] {
        assert!(acts.iter().any(|receipt| receipt.verb == verb), "{verb}");
    }
    assert_eq!(acts.iter().filter(|receipt| receipt.verb.as_str() == "recall.ask").count(), 0);
    assert!(!agent::powers().contains(&Name::new("recall.ask")));
}

/// A note of kind `observation`, which is read unsealed, as `who` writes it (`None`: the Owner).
fn observed(v: &mut Vault, who: Option<&proofs_host::LetIn>, text: &str, source: Option<Source>) -> RowKey {
    let args = new_note("observation", text, source);
    let created: Created = v.done_by(who.map(|who| who.key), pack_notes::verbs::CREATE, &args, home());
    RowKey::by_id(TABLE_ENTITY, created.note)
}

fn edits(v: &mut Vault, who: Option<&proofs_host::LetIn>, note: &RowKey, text: &str) {
    let note = core_pack_api::base::fingerprint::Id::from_stored(&note.key).expect("a note's key is its id");
    let args = EditArgs { note, text: text.into() };
    let edited: Edited = v.done_by(who.map(|who| who.key), pack_notes::verbs::EDIT, &args, home());
    assert_eq!(edited.note, note);
}

/// The other side of the Owner's note of phase 3 (child 2 §8.6, phase 2, failing closed): a note whose text Memory
/// cannot prove to be ONE person's own statement names no person to the Dreamer, whoever put its row and whatever a
/// body says. Each is read as an unknown speaker's words (or a tool's), held as tainted evidence, and makes no claim.
#[test]
fn phase_3_a_note_that_is_not_proved_to_be_one_persons_own_statement_waits_for_a_person() {
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_agent_dispatch::declaration(), pack_agent_dispatch::body())
        .with_pack(pack_entity_resolution::declaration(), pack_entity_resolution::body())
        .with_pack(pack_memory_consolidation::declaration(), pack_memory_consolidation::body());
    let mut bed = bed::Bed::beside(build);
    let fields = BTreeMap::from([("alias.0".to_string(), "Mira".to_string())]);
    let person = PutEntityInput {
        kind: Name::new("memory.contact"),
        origin: b"contact/one".to_vec(),
        label: "Miriam Vale".into(),
        fields,
        level: level::PRIVATE,
        written_from: vec![],
    };
    let miriam: RowKey = bed.vault.owner_at(PUT_ENTITY, &person, home());
    let mut dreamer = Dreamer::admitted(&mut bed.vault);
    // A second agent of the vault, a member at the notes' place: it may edit a note it reads there.
    let v = &mut bed.vault;
    let scribe = v.let_in_agent("Scribe", Some(home()));
    v.name_agent(scribe.person);

    // The Owner wrote it and an agent edited it: the row is still the Owner's, and the text is of two writers' making.
    let edited = observed(v, None, "Mira rows on Sundays.", Some(Source::UserStated));
    edits(v, Some(&scribe), &edited, "Mira rows on Sundays. Mira owes the club a year of fees.");
    // The other way round: an agent wrote it and the Owner edited it.
    let corrected = observed(v, Some(&scribe), "Mira rows on Mondays, as far as the log shows.", Some(Source::Generated));
    edits(v, None, &corrected, "Mira rows on Tuesdays, as far as the log shows.");
    // The Owner's own hand, and not the Owner's own statement: what a tool answered, and what was reasoned or brought in.
    let fetched = observed(v, None, "Fetched from the club's page: Mira won the regatta.", Some(Source::ToolOutput));
    let inferred = observed(v, None, "Mira is probably the one who keeps the oars.", Some(Source::Inferred));
    let imported = observed(v, None, "From the old archive: Mira joined in the spring.", Some(Source::Imported));
    // The Owner's own hand, and the Owner says in so many words that it was observed: no statement of a person.
    let witnessed = observed(v, None, "Seen from the jetty: Mira rows on Sundays.", Some(Source::Observed));
    // An agent's hand under a label that is not its own statement either.
    let relayed = observed(v, Some(&scribe), "A page says that Mira sold her boat to the club.", Some(Source::ToolOutput));
    let noticed = observed(v, Some(&scribe), "Seen in the log: Mira rows on Mondays.", Some(Source::Observed));
    bed.settle();

    let v = &mut bed.vault;
    let sources = owed(&mut dreamer, v);
    let unproved = [
        (&edited, Speaker::Unknown, "a person's note an agent edited"),
        (&corrected, Speaker::Unknown, "an agent's note a person edited"),
        (&fetched, Speaker::Tool, "a tool's output in a person's hand"),
        (&inferred, Speaker::Unknown, "what a person inferred"),
        (&imported, Speaker::Unknown, "what a person brought in"),
        (&witnessed, Speaker::Unknown, "what a person labels observed"),
        (&relayed, Speaker::Tool, "a tool's output in an agent's hand"),
        (&noticed, Speaker::Unknown, "what an agent labels observed"),
    ];
    for (note, speaker, what) in &unproved {
        let of_it: Vec<SourceAt> = sources.iter().filter(|source| source.key == **note).cloned().collect();
        assert_eq!(of_it.len(), 1, "{what} is owed: {sources:?}");
        let found: CandidatesFound = dreamer.does(v, pack_claim_extraction::verbs::CANDIDATES, &CandidatesAsked { sources: of_it });
        assert!(found.unread.is_empty() && found.candidates.len() == 1, "{what}: {found:?}");
        assert_eq!(found.candidates[0].speaker, *speaker, "{what}");
        let waits: Settled = dreamer.does(v, pack_memory_consolidation::verbs::SETTLE, &SettleAsked { candidates: found.candidates });
        assert_eq!(waits.items[0].outcome, ItemOutcome::Held { why: HeldWhy::TaintedEvidence }, "{what}");
        assert!(owed(&mut dreamer, v).iter().any(|source| source.key == **note), "{what} stays owed");
    }
    let claims = |v: &mut Vault| v.rows_and_reopen().into_iter().filter(|(key, _)| key.table == TABLE_CLAIM).count();
    assert_eq!(claims(v), 0, "none of them made a claim");

    // Beside them, a note the Owner alone wrote, with no label named: a person's own statement, and a claim at once.
    let plain = observed(v, None, "Mira rows on Sundays.", None);
    bed.settle();
    let v = &mut bed.vault;
    let of_it: Vec<SourceAt> = owed(&mut dreamer, v).into_iter().filter(|source| source.key == plain).collect();
    let found: CandidatesFound = dreamer.does(v, pack_claim_extraction::verbs::CANDIDATES, &CandidatesAsked { sources: of_it });
    assert_eq!(found.candidates[0].speaker, Speaker::Person);
    let settled: Settled = dreamer.does(v, pack_memory_consolidation::verbs::SETTLE, &SettleAsked { candidates: found.candidates });
    let ItemOutcome::NewClaim { claim } = &settled.items[0].outcome else { panic!("{settled:?}") };
    assert_eq!(claim_of_key(claim).map(|(subject, _)| RowKey::by_id(TABLE_ENTITY, subject.0)), Some(miriam));
    assert_eq!(claims(v), 1);

    // An agent's note with no label named is the agent's own word.
    let own = observed(v, Some(&scribe), "Mira rows on Sundays, the log shows.", None);
    bed.settle();
    let v = &mut bed.vault;
    let of_it: Vec<SourceAt> = owed(&mut dreamer, v).into_iter().filter(|source| source.key == own).collect();
    let found: CandidatesFound = dreamer.does(v, pack_claim_extraction::verbs::CANDIDATES, &CandidatesAsked { sources: of_it });
    assert_eq!(found.candidates[0].speaker, Speaker::Agent);
}
