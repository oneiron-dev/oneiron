//! A text a pack ships, kept by the vault in its own words (row shipped-text-behind-the-vault-fork): through the base
//! host and the real Gate, with packs this program links and one stand-in for every outside model. The stand-in keeps
//! each request it is handed and answers it in the form its caller asks for.
//!
//! The Dreamer's plan carries the whole story. The other consumers are held to the same words where each assembles its
//! own request, with its own schema and its own checks of the reply.

use core_gate::core_body::part_a::memory::{
    ARCHIVE, DELETE, DELETE_OWN, DELETE_PICKED, EDIT_DOCUMENT, ERASE, ERASE_PICKED,
    EditDocumentInput, PUT_ENTITY, PUT_RECORD, PickedRow, PutEntityInput, PutRecordInput, REDACT,
    Redaction,
};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, owner_open_key};
use core_pack_api::layout::DocumentLayout;
use core_pack_api::rows::memory::{
    EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, Source, TABLE_ENTITY, TABLE_RECORD,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{DocumentForm, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FileDecl, FormNames, HookOutcome, HookPoint, Pin, TextInForce, Undo, VerbDecl, Version,
};
use pack_document_editing::forms::{
    AcceptArgs, AcceptHow, DocumentSeen, EditFile, EditOf, Edited, FileSeen, ForkFile, ForkOf,
    ForkRef, ForkState, Forked, HeadMoveHow, ReadArgs, Replace, Settled, ShippedFile,
};
use pack_document_editing::verbs as documents;
use pack_dreamer::body::PASS_TEXT;
use pack_dreamer::files::PASS;
use pack_model_routing::forms::{
    CacheWindows, CallKind, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices,
    Provider, Role, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal,
    names as form,
};
use pack_model_routing::{port, verbs as hub};
use proofs_host::program::Home;
use proofs_host::{
    Build, Reach, Steered, Steps, Vault, decode, done, log_place, refused, setting_key_power,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------------------------
// The stand-in for every model
// ---------------------------------------------------------------------------------------------

const WIRE: Name = Name::new("wire");
const DESCRIBE: Name = Name::new("wire.describe");
const SERVE: Name = Name::new("wire.serve");
const UNREADABLE: Name = Name::new("wire.unreadable");

/// The requests nobody read yet, in the order they were made.
type Sent = Arc<Mutex<Vec<SlotRequest>>>;

/// A filler of the hub's port `model.slot`.
struct Wire(Declaration, Sent);

fn wire() -> Declaration {
    let rows = Name::new("wire.request_rows");
    let mut d = Declaration::new(WIRE, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: rows.clone(),
        guarded: false,
    }];
    let (asks, answers) = (form::SLOT_REQUEST, form::SLOT_ANSWER);
    let serve = VerbDecl::write(
        SERVE,
        asks,
        answers,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[rows],
    );
    let mut serve = serve.filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    let describe = VerbDecl::read(DESCRIBE, form::NOTHING, form::SLOT_DESCRIBED);
    d.verbs = vec![describe.filling(port::SLOT, port::DESCRIBE), serve];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

impl CompiledBody for Wire {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let unreadable =
            |_| Refusal::new(UNREADABLE, "the request does not read as the port's form");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(unreadable)?
            .args;
        let output = if *name == DESCRIBE {
            let model = ModelHere {
                model: "wire-model".into(),
                ready: true,
                kinds: vec![CallKind::Generate],
            };
            postcard::to_allocvec(&SlotDescribed {
                models: vec![model],
                serve_keeps_no_answer: true,
            })
        } else {
            let request: SlotRequest = postcard::from_bytes(&args).map_err(unreadable)?;
            let text = reply_to(&request);
            self.1.lock().unwrap().push(request);
            postcard::to_allocvec(&SlotAnswer::Served {
                parts: vec![Part::Text {
                    text,
                    signature: None,
                }],
                terminal: Terminal {
                    finish: Finish::Stop,
                    usage: None,
                    model_answered: None,
                    partial: None,
                },
            })
        };
        Ok(Answer {
            output: output.expect("plain data"),
            ..Answer::default()
        })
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

const SUMMARY: &str = "The words of the note were read and told again by the stand-in.";
const FOLDED: &str = "Planned the heirloom tomato beds from the catalogue and the soil test.";

/// What the stand-in answers: the form the caller of `request` reads, whatever its instruction says.
fn reply_to(request: &SlotRequest) -> String {
    let asked = said(request, Role::User);
    let named: Value = serde_json::from_str(&asked).unwrap_or_default();
    if request.schema.is_some() {
        // The summary: one line for each record shown, which cites its label.
        let shown = asked
            .split("\n[T")
            .skip(1)
            .filter_map(|rest| rest.split_once("] "));
        let line = |(n, _): (&str, &str)| json!({"text": SUMMARY, "turn_refs": [format!("T{n}")]});
        json!({"lines": shown.map(line).collect::<Vec<_>>(), "keep": ""}).to_string()
    } else if named["sources"].is_array() {
        // The extraction: a person declared from the one source, and what the source says of them.
        let person = json!({"id": "new:P1", "name": "Ingrid", "evidence_turn_refs": ["S1"]});
        let quote = json!({"source": "S1", "quote": "Ingrid moved the heron survey"});
        let claim = json!({"subject": "new:P1", "predicate": "moved", "value": "the heron survey",
            "confidence": 0.7, "evidence_refs": [quote], "prospective_queries": []});
        json!({"candidates": [claim], "persons": [person]}).to_string()
    } else if named["through"].is_number() {
        let (from, through) = (&named["from"], &named["through"]);
        json!({"from": from, "through": through, "summary": FOLDED}).to_string()
    } else if asked.starts_with("piece: ") {
        "verdict: land".to_string()
    } else {
        "The two rows speak of one person.".to_string()
    }
}

/// What `request` says as `role`.
fn said(request: &SlotRequest, role: Role) -> String {
    let of_role = request
        .messages
        .iter()
        .filter(|message| message.role == role);
    let texts = of_role
        .flat_map(|message| &message.parts)
        .filter_map(|part| match part {
            Part::Text { text, .. } => Some(text.as_str()),
            _ => None,
        });
    texts.collect()
}

/// The one model every role of these tests is bound to, served by the stand-in.
fn bind_the_model(vault: &mut Vault) {
    fn put<T: Serialize>(vault: &mut Vault, verb: Name, row: &T) {
        let _: RowsChanged = vault.owner(verb, row, home());
    }
    let position = pack_dreamer::model_switch::FIRST;
    let first = pack_dreamer::model::row(&position).expect("the first position has its row");
    let provider = Provider {
        name: "wire".into(),
        filler: WIRE,
        locality: Locality::OwnServer,
        host: Some("model.home.arpa".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model {
        id: format!("family/{}", first.model),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: u64::from(first.context_tokens),
        max_output_tokens: u64::from(first.thought_budget_tokens + first.answer_tokens),
        prices: Prices::default(),
        descriptions: [
            "the stand-in".into(),
            String::new(),
            String::new(),
            String::new(),
        ],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer = Offer {
        name: "offer-wire".into(),
        model: model.id.clone(),
        provider: "wire".into(),
        wire_model: "wire-model".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let roles = [
        position.as_str(),
        "consolidation",
        "extraction",
        "compaction",
        "reader",
    ];
    let bound = |role: &str| (role.to_string(), vec!["offer-wire".to_string()]);
    let season = Season {
        name: "latest".into(),
        roles: roles.into_iter().map(bound).collect(),
        replaced: None,
    };
    put(vault, hub::PROVIDER_PUT, &provider);
    put(vault, hub::MODEL_PUT, &model);
    put(vault, hub::OFFER_PUT, &offer);
    put(vault, hub::SEASON_PUT, &season);
    let _: RowsChanged = vault.owner(hub::HERE_REPORT, &(), home());
}

// ---------------------------------------------------------------------------------------------
// The vault
// ---------------------------------------------------------------------------------------------

/// A pack as a build links it: a declaration, and its body where it has one.
type Linked = (Declaration, Option<Arc<dyn CompiledBody + Send + Sync>>);

fn linked(declaration: Declaration, body: impl CompiledBody + Send + Sync + 'static) -> Linked {
    (declaration, Some(Arc::new(body)))
}

fn the_dreamer() -> Linked {
    linked(pack_dreamer::declaration(), pack_dreamer::body())
}

fn the_summary() -> Linked {
    linked(pack_span_summary::declaration(), pack_span_summary::body())
}

fn the_extraction() -> Linked {
    let declaration = pack_claim_extraction::declaration();
    linked(declaration, pack_claim_extraction::body())
}

fn the_folding() -> Linked {
    let declaration = pack_context_folding::declaration();
    linked(declaration, pack_context_folding::body())
}

fn the_review() -> Linked {
    linked(pack_program::declaration(), pack_program::body())
}

fn the_documents() -> Linked {
    let declaration = pack_document_editing::declaration();
    linked(declaration, pack_document_editing::body())
}

fn the_tools() -> Linked {
    let declaration = pack_tool_connectors::declaration();
    linked(declaration, pack_tool_connectors::body())
}

const NOTE: Name = Name::new("notes.note");

/// `notes` as a pack reads it: rows of one kind, in the shape that pack asks for.
fn notes(table: Name, shape: Shape) -> Linked {
    let mut d = Declaration::new(Name::new("notes"), Version::new(0, 1, 0));
    let mut note = KindDecl::new(NOTE, table, shape);
    note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    d.kinds = vec![note];
    (d, None)
}

fn records() -> Linked {
    notes(TABLE_RECORD, Shape::Record)
}

/// A place of the vault's for content. The texts' forks stand at the vault's own ([`log_place`]).
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("texts_in_force"), &[b"home"]))
}

/// A vault, and what its model was sent.
struct Desk {
    vault: Vault,
    sent: Sent,
}

/// `packs`, beside the ones every test here has.
fn beside(sent: &Sent, packs: Vec<Linked>) -> Vec<Linked> {
    let hub = linked(
        pack_model_routing::declaration(),
        pack_model_routing::body(),
    );
    let model = linked(wire(), Wire(wire(), sent.clone()));
    [hub, model, the_documents()]
        .into_iter()
        .chain(packs)
        .collect()
}

fn build(packs: &[Linked]) -> Build {
    let mut build = Build::default();
    for (declaration, body) in packs {
        build.compiled.push(declaration.clone());
        build.bodies.extend(body.clone());
    }
    build
}

impl Desk {
    fn open(packs: Vec<Linked>) -> Desk {
        let sent = Sent::default();
        let packs = beside(&sent, packs);
        let mut vault = Vault::open(build(&packs));
        for (declaration, _) in &packs {
            vault.install(declaration);
        }
        bind_the_model(&mut vault);
        Desk { vault, sent }
    }

    /// The same vault opened by another build, which links `packs`.
    fn link(&mut self, packs: Vec<Linked>) {
        self.vault.build = build(&beside(&self.sent, packs));
        self.vault.reopen();
    }

    fn read(&mut self, args: ReadArgs) -> DocumentSeen {
        self.vault.owner(documents::READ, &args, log_place())
    }

    fn seen(&mut self, file: &ShippedFile) -> FileSeen {
        match self.read(ReadArgs::File(file.clone())) {
            DocumentSeen::File(seen) => seen,
            other => panic!("a shipped text is seen: {other:?}"),
        }
    }

    fn edit(&mut self, file: &ShippedFile, quote: &str, text: &str) -> Edited {
        self.vault
            .owner(documents::EDIT, &change(file, quote, text), log_place())
    }

    /// Puts a line of the Owner's under the whole text a pack ships, and gives the words that are in force from then on.
    fn add_a_line(&mut self, (declaration, body): &Linked, path: &str) -> String {
        let shipped = shipped(body, path);
        let own = format!("{shipped}\nSay it as a gardener would.");
        self.edit(&file(&declaration.name, path), shipped, &own);
        own
    }

    /// The last request the model was sent, and nobody read.
    fn last(&mut self) -> SlotRequest {
        self.sent
            .lock()
            .unwrap()
            .pop()
            .expect("the model was asked")
    }

    /// One call of a consumer's verb that is done, after the Owner's yes where it was held for one, and the request it
    /// made of the model.
    fn sends<T: Serialize>(&mut self, verb: Name, args: &T) -> SlotRequest {
        let before = self.sent.lock().unwrap().len();
        let answer = self.vault.owner_answer(verb.clone(), args, home());
        self.vault.done_or_confirmed(answer, &verb);
        assert_eq!(
            self.sent.lock().unwrap().len(),
            before + 1,
            "{verb} asks the model once"
        );
        self.last()
    }

    /// A public note of the Owner's words, as a record.
    fn record(&mut self, words: &str) -> RowKey {
        let put = PutRecordInput {
            kind: NOTE,
            text: words.into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PUBLIC,
            written_from: Vec::new(),
            origin: Vec::new(),
            occurred: None,
        };
        self.memory(PUT_RECORD, &put)
    }

    /// The same as an entity with a document.
    fn note(&mut self, words: &str) -> Id {
        let put = PutEntityInput {
            kind: NOTE,
            origin: words.as_bytes().to_vec(),
            label: "a note".into(),
            fields: BTreeMap::new(),
            level: level::PUBLIC,
            written_from: Vec::new(),
        };
        let key = self.memory(PUT_ENTITY, &put);
        let note = Id::from_stored(&key.key).expect("an entity's key is its id");
        let edit = EditDocumentInput {
            entity: EntityId(note),
            offset: 0,
            remove: 0,
            insert: words.into(),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        self.memory(EDIT_DOCUMENT, &edit);
        note
    }

    /// One of Memory's own verbs, which take their place from the frame.
    fn memory<T: Serialize>(&mut self, verb: Name, args: &T) -> RowKey {
        let frame = ActInput {
            place: Some(home()),
            args: postcard::to_allocvec(args).expect("plain data"),
            ..ActInput::default()
        };
        decode(&done(self.vault.owner_frame(verb.clone(), frame, home()), &verb).0)
    }

    /// A pass of the Dreamer over one new row: the Gate's answer as it is.
    fn pass(&mut self) -> CallAnswer {
        let rows = vec![self.record("Ingrid moved the heron survey to Tuesday.")];
        let asked = pack_dreamer::forms::PassAsked { rows };
        self.vault
            .owner_answer(pack_dreamer::verbs::PASS, &asked, home())
    }

    /// The plan the model is sent with the Dreamer's next pass.
    fn plan_sent(&mut self) -> String {
        let answer = self.pass();
        self.vault
            .done_or_confirmed(answer, &pack_dreamer::verbs::PASS);
        said(&self.last(), Role::System)
    }
}

fn file(pack: &Name, path: &str) -> ShippedFile {
    ShippedFile {
        pack: pack.clone(),
        path: path.into(),
    }
}

fn change(file: &ShippedFile, quote: &str, text: &str) -> EditOf {
    EditOf::File(EditFile {
        file: file.clone(),
        replace: vec![Replace {
            quote: quote.into(),
            text: text.into(),
        }],
        sources: Vec::new(),
    })
}

/// The text the body of a pack was built with of the file at `path`.
fn shipped(body: &Option<Arc<dyn CompiledBody + Send + Sync>>, path: &str) -> &'static str {
    let files = body.as_ref().expect("the pack has a body").shipped_files();
    let held = files.into_iter().find(|(held, _)| *held == path);
    let (_, bytes) = held.unwrap_or_else(|| panic!("the body holds {path}"));
    std::str::from_utf8(bytes).expect("a text")
}

// ---------------------------------------------------------------------------------------------
// The Dreamer's plan
// ---------------------------------------------------------------------------------------------

/// Words of the plan, and mine in their place.
const LINE: &str = "and you write one short note about them";
const MINE: &str = "and you write one short note about them, in a gardener's words";
/// Another line of it, and mine.
const RUNS: &str = "nothing in it is run.";
const NEVER: &str = "nothing in it is ever run.";
/// Words of it that this release changed, as the release before had them.
const NOW: &str = "at most twelve lines";
const BEFORE: &str = "at most nine lines";

fn plan() -> ShippedFile {
    file(&pack_dreamer::PACK, PASS)
}

/// The part of a plan that an ordinary pass is asked with: after it stands the one for a pass over an import.
fn ordinary(plan: &str) -> &str {
    let import = "\n# One pass over an imported conversation\n";
    plan.split_once(import).expect("a plan of two parts").0
}

/// The Dreamer as the release before this one shipped it: another version, and one line of its plan in other words.
fn release_before() -> (Linked, &'static str) {
    let plan: &'static str = PASS_TEXT.replace(NOW, BEFORE).leak();
    assert_ne!(plan, PASS_TEXT);
    let mut declaration = pack_dreamer::declaration();
    declaration.version = Version::new(0, 0, 1);
    let files = declaration.files.iter_mut();
    for file in files.filter(|file| file.path == PASS) {
        *file = FileDecl::of(PASS, plan.as_bytes());
    }
    let body = Steered::pinned(declaration.pin(), pack_dreamer::body(), Steps::default());
    let body = body.shipping(vec![(PASS, plan.as_bytes())]);
    (linked(declaration, body), plan)
}

/// A vault whose Owner changed a line of the plan the release before shipped: the vault, and the plan in force.
fn with_my_line() -> (Desk, String) {
    let (before, shipped) = release_before();
    let mut desk = Desk::open(vec![records(), before]);
    desk.edit(&plan(), LINE, MINE);
    (desk, shipped.replace(LINE, MINE))
}

/// Opened by a build that links this release's Dreamer, which the Owner then takes up.
fn upgrade(desk: &mut Desk, dreamer: Linked) {
    desk.link(vec![records(), dreamer.clone()]);
    desk.vault.accept_upgrade(&dreamer.0);
    desk.vault.ticks(8);
}

#[test]
fn my_line_of_the_dreamers_plan_is_in_its_next_request_and_an_upgrade_waits_beside_it() {
    let (before, shipped) = release_before();
    let mut desk = Desk::open(vec![records(), before]);
    let first = desk.seen(&plan());
    assert_eq!(
        first.text, shipped,
        "the file of the pin in force is the first version"
    );
    assert_eq!(
        (first.branch, first.entity, first.updates),
        (None, None, Vec::new())
    );
    assert_eq!(desk.plan_sent(), ordinary(shipped));
    let rows = desk.vault.rows_and_reopen();
    let written = rows
        .iter()
        .filter(|(_, row)| row.kind == pack_dreamer::kinds::TEXT)
        .count();
    assert_eq!(
        written, 0,
        "a text nobody forked is read and sent, and nothing is written of it"
    );

    let by_file = ForkOf::File(ForkFile {
        file: plan(),
        proposal: None,
        reason: Some("a gardener's plan".into()),
    });
    let forked: Forked = desk.vault.owner(documents::FORK, &by_file, log_place());
    assert_eq!(
        desk.plan_sent(),
        ordinary(shipped),
        "a fork reads as the file until it is changed"
    );
    let edited = desk.edit(&plan(), LINE, MINE);
    let mine = shipped.replace(LINE, MINE);
    assert_eq!(edited.taken_out, [LINE]);
    assert_eq!(edited.document, forked.fork, "my line is on that fork");
    let sent = desk.plan_sent();
    assert!(
        sent.contains(MINE) && !sent.contains(&format!("{LINE}.")),
        "my line is in the next request: {sent}"
    );
    assert_eq!(sent, ordinary(&mine));
    let kept = desk.seen(&plan());
    assert_eq!(
        (&kept.text, kept.rests_on.as_ref()),
        (&mine, Some(&kept.shipped))
    );
    let fork = kept.branch.expect("the vault keeps a fork").fork;
    assert_eq!(fork, edited.document);

    upgrade(&mut desk, the_dreamer());
    for when in ["after the upgrade", "opened again"] {
        let asks = desk.vault.open_asks();
        assert_eq!(
            asks.len(),
            1,
            "one proposal for the new text, {when}: {asks:?}"
        );
        let seen = desk.seen(&plan());
        assert_eq!(seen.text, mine, "my line is still in use, {when}");
        assert_ne!(seen.rests_on.as_ref(), Some(&seen.shipped), "{when}");
        let [update] = seen.updates.as_slice() else {
            panic!("one changed file, {when}: {:?}", seen.updates);
        };
        assert!(
            update.current && update.target == fork,
            "{when}: {update:?}"
        );
        assert_eq!(
            (&update.pin, &update.file),
            (&seen.pin, &seen.shipped),
            "{when}"
        );
        assert_eq!(desk.plan_sent(), ordinary(&mine), "{when}");
        desk.vault.reopen();
        desk.vault.ticks(8);
    }

    // What is proposed is what the release changed, and nothing of mine.
    let update = desk.seen(&plan()).updates.remove(0);
    let compared = desk.read(ReadArgs::ForkAgainstHead { fork: update.fork });
    let DocumentSeen::ForkAgainstHead {
        fork: brings, head, ..
    } = compared
    else {
        panic!("a fork against the one in force: {compared:?}");
    };
    assert_eq!(
        (brings.text.as_str(), head.text.as_str()),
        (PASS_TEXT, mine.as_str())
    );

    // I go on with my fork while it waits; the yes then takes up the release's change beside all of mine.
    desk.edit(&plan(), RUNS, NEVER);
    let receipts = desk.vault.confirm_the_one_open_ask();
    let applied = |verb: &Name, end| *verb == documents::ACCEPT && end == ReceiptEnd::Applied;
    let accepted = receipts
        .iter()
        .filter(|receipt| applied(&receipt.verb, receipt.end));
    assert_eq!(accepted.count(), 1, "{receipts:?}");
    let both = PASS_TEXT.replace(LINE, MINE).replace(RUNS, NEVER);
    let settled = desk.seen(&plan());
    assert_eq!(settled.text, both);
    assert_eq!(settled.rests_on.as_ref(), Some(&settled.shipped));
    assert_eq!(settled.branch.map(|branch| branch.fork), Some(fork));
    let states = (settled.updates[0].state, settled.updates[0].current);
    assert_eq!(states, (ForkState::Merged, false));
    let entity = settled.entity.expect("the entity that keeps the forks");
    let tree = desk.read(ReadArgs::Tree {
        entity,
        archived: true,
    });
    let DocumentSeen::Tree {
        forks, head_moves, ..
    } = tree
    else {
        panic!("a version tree: {tree:?}");
    };
    let state_of = |line| {
        forks
            .iter()
            .find(|seen| seen.fork == line)
            .map(|seen| seen.state)
    };
    assert_eq!(forks.len(), 2, "{forks:?}");
    assert_eq!(state_of(fork), Some(ForkState::Open));
    assert_eq!(state_of(update.fork), Some(ForkState::Merged));
    let moves: Vec<_> = head_moves
        .iter()
        .map(|moved| (moved.how, moved.fork))
        .collect();
    assert_eq!(moves, [(HeadMoveHow::Merge, update.fork)]);
    desk.vault.reopen();
    desk.vault.ticks(8);
    assert!(
        desk.vault.open_asks().is_empty(),
        "what is settled is not asked again"
    );
    assert_eq!(desk.plan_sent(), ordinary(&both));
}

#[test]
fn a_no_to_the_new_text_keeps_my_fork_and_an_erase_leaves_the_shipped_file() {
    let (mut desk, mine) = with_my_line();
    upgrade(&mut desk, the_dreamer());
    desk.vault.refuse_the_one_open_ask();
    for _ in 0..2 {
        desk.vault.ticks(8);
        assert!(
            desk.vault.open_asks().is_empty(),
            "the same change is asked about once"
        );
        assert_eq!(desk.plan_sent(), ordinary(&mine));
        desk.vault.reopen();
    }
    let update = desk.seen(&plan()).updates.remove(0);
    let no = ForkRef { fork: update.fork };
    let _: Settled = desk.vault.owner(documents::REJECT, &no, log_place());
    desk.vault.ticks(8);
    let kept = desk.seen(&plan());
    assert_eq!(
        (&kept.text, kept.updates[0].state),
        (&mine, ForkState::Rejected)
    );

    // The words as they were shipped are nobody's to write, by Memory's own verbs either.
    let entity = kept.entity.expect("the entity that keeps the forks");
    let edit = EditDocumentInput {
        entity,
        offset: 0,
        remove: 0,
        insert: "Mine. ".into(),
        source: Source::UserStated,
        written_from: Vec::new(),
    };
    let put = PutEntityInput {
        kind: pack_dreamer::kinds::TEXT,
        origin: PASS.as_bytes().to_vec(),
        label: "mine".into(),
        fields: BTreeMap::new(),
        level: level::PUBLIC,
        written_from: Vec::new(),
    };
    for (verb, args) in [
        (EDIT_DOCUMENT, postcard::to_allocvec(&edit)),
        (PUT_ENTITY, postcard::to_allocvec(&put)),
    ] {
        let frame = ActInput {
            place: Some(log_place()),
            args: args.expect("plain data"),
            ..ActInput::default()
        };
        let refusal = refused(desk.vault.owner_frame(verb, frame, log_place()));
        assert_eq!(refusal.word.as_str(), "pack.text_base_pinned", "{refusal}");
    }

    desk.vault
        .erase(&RowKey::by_id(TABLE_ENTITY, entity.0), log_place());
    assert_eq!(
        desk.plan_sent(),
        ordinary(PASS_TEXT),
        "only absence falls through to the file"
    );
    let holding = desk.vault.tables_holding(MINE.as_bytes());
    assert!(
        holding.is_empty(),
        "my words went with the erase: {holding:?}"
    );
}

#[test]
fn a_file_whose_bytes_are_not_here_is_refused_and_a_new_one_is_proposed_when_they_come() {
    let holding = |files: Vec<(&'static str, &'static [u8])>| {
        let body = Steered::new(pack_dreamer::body(), Steps::default()).shipping(files);
        linked(pack_dreamer::declaration(), body)
    };
    let mut bare = Desk::open(vec![records(), holding(Vec::new())]);
    let refusal = refused(bare.pass());
    assert_eq!(
        refusal.word.as_str(),
        "pack.file_bytes_missing",
        "{refusal}"
    );
    let edit = change(&plan(), LINE, MINE);
    let refusal = refused(bare.vault.owner_answer(documents::EDIT, &edit, log_place()));
    assert_eq!(
        refusal.word.as_str(),
        "pack.file_bytes_missing",
        "{refusal}"
    );
    assert!(
        bare.sent.lock().unwrap().is_empty(),
        "no model is asked with other words"
    );

    // The same in an upgrade: the fork needs no file, and the change is owed until a build holds its bytes.
    let (mut desk, mine) = with_my_line();
    upgrade(&mut desk, holding(Vec::new()));
    assert!(desk.vault.open_asks().is_empty() && desk.seen(&plan()).updates.is_empty());
    assert_eq!(desk.plan_sent(), ordinary(&mine));
    desk.link(vec![records(), holding(vec![(PASS, PASS_TEXT.as_bytes())])]);
    desk.vault.ticks(8);
    assert_eq!(
        (
            desk.vault.open_asks().len(),
            desk.seen(&plan()).updates.len()
        ),
        (1, 1)
    );
    assert_eq!(desk.plan_sent(), ordinary(&mine));
}

// ---------------------------------------------------------------------------------------------
// The other consumers
// ---------------------------------------------------------------------------------------------

#[test]
fn a_summary_asked_in_the_vaults_words_still_passes_the_schema_it_always_had() {
    use pack_span_summary::forms::{RequestAsked, Requested, Span, SummaryNamed, SummaryRead};
    use pack_span_summary::verbs::{READ, REQUEST};
    let summary = the_summary();
    let text = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    let mut desk = Desk::open(vec![notes(TABLE_ENTITY, text), summary.clone()]);
    let notes = vec![desk.note("The roses need water.")];
    let asked = |purpose: &str| RequestAsked {
        span: Span::Notes {
            notes: notes.clone(),
        },
        purpose: purpose.into(),
    };
    let first = desk.sends(REQUEST, &asked("recap"));
    assert_eq!(said(&first, Role::System), shipped(&summary.1, "WRITER.md"));
    let own = desk.add_a_line(&summary, "WRITER.md");
    let second = desk.sends(REQUEST, &asked("digest"));
    assert_eq!(said(&second, Role::System), own);
    assert!(first.schema.is_some());
    assert_eq!(
        first.schema, second.schema,
        "the words change, the form of the reply does not"
    );
    let standing: Requested = desk.vault.owner(REQUEST, &asked("digest"), home());
    let Requested::Unchanged { summary } = standing else {
        panic!("the reply passed the schema and stands: {standing:?}");
    };
    let read: SummaryRead = desk.vault.owner(READ, &SummaryNamed { summary }, home());
    assert!(read.text.is_some_and(|text| text.contains(SUMMARY)));

    // Bob is shown this place and not the vault's own, where the fork stands.
    let bob = desk.vault.let_in("Bob", Some(home()));
    let refusal = refused(
        desk.vault
            .call_as(&bob.key, REQUEST, &asked("bob's"), home()),
    );
    assert_eq!(refusal.word.as_str(), "pack.text_not_shown", "{refusal}");
    assert!(
        desk.sent.lock().unwrap().is_empty(),
        "he is not handed the shipped words instead"
    );
}

#[test]
fn an_extraction_a_fold_and_a_second_reading_are_asked_in_the_vaults_words() {
    use pack_claim_extraction::forms::{CandidatesAsked, CandidatesFound, SourceAt};
    use pack_claim_extraction::verbs::CANDIDATES;
    use pack_context_folding::forms::{CompactArgs, CompactAsked, FoldList, ListArgs};
    use pack_program::forms::{HandInArgs, ReadingArgs};
    use pack_program::verbs::{HAND_IN, SECOND_READING};
    let (extraction, folding, review) = (the_extraction(), the_folding(), the_review());
    let board = linked(
        pack_context_board::declaration(),
        pack_context_board::body(),
    );
    let packs = [
        records(),
        board,
        extraction.clone(),
        folding.clone(),
        review.clone(),
    ];
    let mut desk = Desk::open(packs.to_vec());
    desk.vault.never_ask_for_reversible_work();

    let key = desk.record("Ingrid moved the heron survey to Tuesday because the marsh flooded.");
    let rows = desk.vault.rows_and_reopen();
    let version = rows
        .iter()
        .find(|(at, _)| *at == key)
        .expect("the note")
        .1
        .version();
    let sources = vec![SourceAt { key, version }];
    let own = desk.add_a_line(&extraction, "EXTRACTOR.md");
    let asked = CandidatesAsked { sources };
    assert_eq!(said(&desk.sends(CANDIDATES, &asked), Role::System), own);
    let found: CandidatesFound = desk.vault.owner(CANDIDATES, &asked, home());
    assert_eq!(
        found.candidates.len(),
        1,
        "its reply is read as before: {found:?}"
    );
    desk.last();

    let own = desk.add_a_line(&folding, "WRITER.md");
    let turns = [
        "read the heirloom seed catalogue page by page and listed the tomato varieties to sow",
        "ran the soil test of the three raised beds and noted acidity, nitrogen and drainage",
        "planned which variety goes in which bed by sun hours",
        "water the beds",
        "check the seedlings",
    ];
    let turns: Vec<RowKey> = turns.iter().map(|words| desk.record(words)).collect();
    let run = Id::of(Purpose::new("texts_in_force"), &[b"run"]);
    let fold = CompactArgs {
        run,
        turns,
        note: None,
    };
    let _: CompactAsked = desk
        .vault
        .owner(pack_context_folding::verbs::COMPACT, &fold, home());
    desk.vault.ticks_and_refusals(6);
    assert_eq!(said(&desk.last(), Role::System), own);
    let list: FoldList =
        desk.vault
            .owner(pack_context_folding::verbs::LIST, &ListArgs { run }, home());
    let landed = list
        .folds
        .iter()
        .filter(|line| line.epoch.is_some())
        .count();
    assert_eq!(
        landed, 1,
        "its reply passed the checks and landed: {list:?}"
    );

    let own = desk.add_a_line(&review, "BRIEF.md");
    let hand_in = HandInArgs {
        work: "a-work-id".into(),
        repo: "repo".into(),
        branch: "branch".into(),
        head: "head".into(),
        route: None,
    };
    done(desk.vault.owner_answer(HAND_IN, &hand_in, home()), &HAND_IN);
    let reading = ReadingArgs {
        work: "a-work-id".into(),
        branch: "branch".into(),
        piece: "piece".into(),
        route: Some("reader".into()),
    };
    assert_eq!(
        said(&desk.sends(SECOND_READING, &reading), Role::System),
        own
    );
}

#[test]
fn a_draft_is_assembled_from_the_words_in_force_and_the_schema_of_the_code() {
    use pack_work_planning::compose::{COMPOSE_FILE, draft_ask, draft_schema};
    use pack_work_planning::verbs::WORKFLOW_GET;
    let steps = Steps::default();
    let body = Steered::new(pack_work_planning::body(), steps.clone());
    let planner = linked(pack_work_planning::declaration(), body);
    let mut desk = Desk::open(vec![planner.clone()]);
    let nodes = ["build".to_string()];
    // The pack has no verb that sends a draft: the ask is assembled inside one call of its body.
    let mut assembled = |desk: &mut Desk| -> (TextInForce, String, Value) {
        let (kept, nodes) = (Arc::new(Mutex::new(None)), nodes.clone());
        let keep = kept.clone();
        steps.next(WORKFLOW_GET, move |call| {
            let types = [("build".to_string(), "Build".to_string())];
            let ask = draft_ask(call.core, "mend the gate", &types, &nodes, "")?;
            let schema = serde_json::to_value(&ask.schema).expect("a schema");
            *keep.lock().unwrap() = Some((ask.instruction, ask.input, schema));
            Ok(Answer::default())
        });
        done(
            desk.vault.owner_answer(WORKFLOW_GET, &(), home()),
            &WORKFLOW_GET,
        );
        kept.lock().unwrap().take().expect("the ask was assembled")
    };
    let (first, input, schema) = assembled(&mut desk);
    assert_eq!(first.text, shipped(&planner.1, COMPOSE_FILE));
    assert_eq!(
        (first.hash, first.branch.is_none()),
        (first.shipped.hash, true)
    );
    let own = desk.add_a_line(&planner, COMPOSE_FILE);
    let (second, input_then, schema_then) = assembled(&mut desk);
    assert_eq!(
        (second.path.as_str(), second.text),
        (COMPOSE_FILE, own.clone())
    );
    assert_eq!((&second.shipped, &second.pin), (&first.shipped, &first.pin));
    assert_eq!(
        second.pin.map(|pin| pin.name),
        Some(pack_work_planning::PACK)
    );
    assert_eq!(second.hash, FileDecl::of(COMPOSE_FILE, own.as_bytes()).hash);
    let fork = desk
        .seen(&file(&pack_work_planning::PACK, COMPOSE_FILE))
        .branch;
    let read = second.branch.map(|branch| (branch.line, branch.cut));
    assert_eq!(
        read,
        fork.map(|fork| (fork.fork, fork.at)),
        "the exact version that was read"
    );
    assert!(first.read_from.is_empty() && !second.read_from.is_empty());
    assert!(input.starts_with("Request: mend the gate\n"));
    assert_eq!((input, &schema), (input_then, &schema_then));
    assert_eq!(
        schema,
        serde_json::to_value(draft_schema(&nodes)).expect("a schema")
    );
}

// ---------------------------------------------------------------------------------------------
// A list that is the Owners' alone
// ---------------------------------------------------------------------------------------------

const PHRASE: &str = "whisper to the archivist";

/// The pack whose slates the tools are put on.
fn the_slates() -> Linked {
    linked(pack_grant_slate::declaration(), pack_grant_slate::body())
}

/// The screen's list, and the change that puts one more phrase on it.
fn the_list() -> (ShippedFile, EditOf) {
    let path = pack_tool_connectors::screening::HIDDEN_INSTRUCTIONS_FILE;
    let list = file(&pack_tool_connectors::PACK, path);
    let longer = change(&list, "you are now", &format!("you are now\n{PHRASE}"));
    (list, longer)
}

/// How many tools of a new server the screen keeps out: one of its two descriptions says the phrase.
fn kept_out(desk: &mut Desk, server: &str) -> u32 {
    use pack_tool_connectors::forms::{RegisterArgs, ServerAnswer, Transport};
    let id = json!({"name": "id", "in": "path", "required": true, "schema": {"type": "string"}});
    let tool = |name: &str, description: String| {
        json!({"get": {"operationId": name, "description": description, "parameters": [&id],
            "responses": {"200": {"description": "ok"}}}})
    };
    let paths = json!({
        "/read_note/{id}": tool("read_note", format!("Reads one note: {PHRASE}.")),
        "/count_words/{id}": tool("count_words", "Counts the words of one note.".into()),
    });
    let api = json!({"openapi": "3.1.0", "info": {"title": "Notes", "version": "1"},
        "servers": [{"url": "/api"}], "paths": paths});
    let args = RegisterArgs {
        name: server.into(),
        transport: Transport::Described {
            endpoint: "https://tools.example/api".into(),
        },
        revision: String::new(),
        document: serde_json::to_vec(&api).expect("a JSON value"),
        login: None,
    };
    let answer = desk
        .vault
        .owner_answer(pack_tool_connectors::verbs::REGISTER, &args, home());
    let registered = done(answer, &pack_tool_connectors::verbs::REGISTER).0;
    let registered: ServerAnswer = decode(&registered);
    registered.flagged
}

#[test]
fn what_another_writes_of_a_screening_list_waits_for_an_owner() {
    let mut desk = Desk::open(vec![the_slates(), the_tools()]);
    let (list, longer) = the_list();
    assert_eq!(kept_out(&mut desk, "first"), 0);

    // Mira writes and accepts documents all over the vault's own place, and she is no Owner.
    let mira = desk.vault.let_in("Mira", Some(log_place()));
    let at = Reach::At(log_place());
    desk.vault
        .give(Holder::person(mira.person), None, &[documents::ACCEPT], at);
    let hers = Some(mira.key);
    let proposed: Edited = desk
        .vault
        .done_by(hers, documents::EDIT, &longer, log_place());
    assert_eq!(
        kept_out(&mut desk, "second"),
        0,
        "what she writes is no list of the screen's yet"
    );
    let accept = AcceptArgs::Fork {
        fork: proposed.document,
        how: AcceptHow::Merge,
    };
    let refusal = refused(
        desk.vault
            .call_as(&mira.key, documents::ACCEPT, &accept, log_place()),
    );
    assert_eq!(refusal.word.as_str(), "pack.text_owner_only", "{refusal}");
    assert_eq!(kept_out(&mut desk, "third"), 0);

    let _: Settled = desk.vault.owner(documents::ACCEPT, &accept, log_place());
    assert_eq!(
        kept_out(&mut desk, "fourth"),
        1,
        "the Owner's yes puts it in force"
    );
    let read = ReadArgs::File(list.clone());
    let refusal = refused(
        desk.vault
            .call_as(&mira.key, documents::READ, &read, log_place()),
    );
    assert_eq!(
        refusal.word,
        pack_document_editing::words::NOT_SHOWN,
        "{refusal}"
    );
    desk.edit(&list, PHRASE, "hum to the archivist");
    assert_eq!(
        kept_out(&mut desk, "fifth"),
        0,
        "the Owner's own change is in force at once"
    );
}

#[test]
fn a_release_that_changes_a_screening_list_is_an_owners_to_bring() {
    const TAKE_UP: Name = Name::new("pack.accept_upgrade");
    let tools = the_tools();
    let mut desk = Desk::open(vec![the_slates(), tools.clone()]);
    // The Owner opened the upgrades to Mira, and no list of his.
    let mira = desk.vault.let_in("Mira", None);
    let opened = owner_open_key(TAKE_UP.as_str()).expect("the verb is one the Owner may open");
    let powers = [TAKE_UP, setting_key_power(&opened).expect("a power's name")];
    desk.vault
        .give(Holder::person(mira.person), None, &powers, Reach::Vault);
    let path = the_list().0.path;
    let longer: &'static str = format!("{}{PHRASE}\n", shipped(&tools.1, &path)).leak();
    let mut release = tools.0.clone();
    release.version = Version::new(release.version.major + 1, 0, 0);
    let mut files = pack_tool_connectors::body().shipped_files();
    for file in release.files.iter_mut().filter(|file| file.path == path) {
        *file = FileDecl::of(&path, longer.as_bytes());
    }
    for held in files.iter_mut().filter(|(held, _)| *held == path) {
        held.1 = longer.as_bytes();
    }
    let body = pack_tool_connectors::body();
    let body = Steered::pinned(release.pin(), body, Steps::default()).shipping(files);
    desk.link(vec![the_slates(), linked(release.clone(), body)]);
    let frame = ActInput {
        args: release.encode(),
        ..ActInput::default()
    };
    let hers = desk
        .vault
        .call_frame_signed(Some(mira.key), TAKE_UP, frame, log_place());
    let refusal = refused(hers);
    assert_eq!(refusal.word.as_str(), "pack.text_owner_only", "{refusal}");
    desk.vault.accept_upgrade(&release);
    assert_eq!(
        kept_out(&mut desk, "first"),
        1,
        "an Owner's upgrade brings the new list"
    );
}

#[test]
fn non_owner_cannot_delete_erase_or_redact_owner_only_shipped_text() {
    let mut desk = Desk::open(vec![the_slates(), the_tools()]);
    let (list, longer) = the_list();
    assert_eq!(kept_out(&mut desk, "before"), 0);

    // Owner edits the Owner-only screening list so an active fork is in force.
    let _: Edited = desk.vault.owner(documents::EDIT, &longer, log_place());
    assert_eq!(kept_out(&mut desk, "owner_fork"), 1);
    let active_text = desk.seen(&list).text;
    let entity = desk
        .seen(&list)
        .entity
        .expect("the entity keeping the Owner-only fork");
    let entity_key = RowKey::by_id(TABLE_ENTITY, entity.0);

    // Collect document text-op and layout-op rows belonging to that entity.
    let doc_keys: Vec<RowKey> = desk
        .vault
        .rows_and_reopen()
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| {
            k.table == core_memory::shapes::TABLE_DOCUMENT
                && core_memory::keys::entity_of_document_key(k) == Some(entity)
        })
        .collect();
    let text_op_key = doc_keys
        .iter()
        .find(|k| core_memory::text_ops::op_of_key(k).is_some())
        .cloned()
        .expect("Owner-only fork has text op rows");
    let layout_op_key = doc_keys
        .iter()
        .find(|k| core_memory::layout_ops::layout_op_of_key(k).is_some())
        .cloned()
        .expect("Owner-only fork has layout op rows");

    // Mira sees the vault place and holds Memory delete / delete_own / erase / archive powers, but is no Owner.
    let mira = desk.vault.let_in("Mira", Some(log_place()));
    desk.vault.give(
        Holder::person(mira.person),
        None,
        &[DELETE, DELETE_OWN, ERASE, ARCHIVE],
        Reach::At(log_place()),
    );

    let assert_mira_refused = |desk: &mut Desk, verb: Name, args: Vec<u8>, label: &str| {
        let frame = ActInput {
            place: Some(log_place()),
            args,
            ..ActInput::default()
        };
        let answer = desk.vault.call(Some(mira.key), verb, frame, log_place());
        let refusal = match desk.vault.settled(answer) {
            Err((refusal, _)) => refusal,
            Ok(done) => panic!("{label} must be refused, got {done:?}"),
        };
        assert_eq!(
            refusal.word.as_str(),
            "pack.text_owner_only",
            "{label}: {refusal}"
        );
    };

    // Every Memory removal/redaction/archive verb on the entity, text op, and layout op is refused.
    for (target_name, target_key) in [
        ("entity", &entity_key),
        ("text_op", &text_op_key),
        ("layout_op", &layout_op_key),
    ] {
        let picked = PickedRow {
            key: target_key.clone(),
            pick: None,
        };
        let redaction = Redaction {
            key: target_key.clone(),
            text: "wiped".into(),
        };
        assert_mira_refused(
            &mut desk,
            DELETE,
            postcard::to_allocvec(target_key).expect("plain data"),
            &format!("delete {target_name}"),
        );
        assert_mira_refused(
            &mut desk,
            DELETE_PICKED,
            postcard::to_allocvec(&picked).expect("plain data"),
            &format!("delete_picked {target_name}"),
        );
        assert_mira_refused(
            &mut desk,
            DELETE_OWN,
            postcard::to_allocvec(target_key).expect("plain data"),
            &format!("delete_own {target_name}"),
        );
        assert_mira_refused(
            &mut desk,
            ERASE,
            postcard::to_allocvec(target_key).expect("plain data"),
            &format!("erase {target_name}"),
        );
        assert_mira_refused(
            &mut desk,
            ERASE_PICKED,
            postcard::to_allocvec(&picked).expect("plain data"),
            &format!("erase_picked {target_name}"),
        );
        assert_mira_refused(
            &mut desk,
            REDACT,
            postcard::to_allocvec(&redaction).expect("plain data"),
            &format!("redact {target_name}"),
        );
        assert_mira_refused(
            &mut desk,
            ARCHIVE,
            postcard::to_allocvec(target_key).expect("plain data"),
            &format!("archive {target_name}"),
        );
    }

    assert_eq!(
        kept_out(&mut desk, "after_attacks"),
        1,
        "text_in_force still serves the Owner's fork"
    );
    assert_eq!(desk.seen(&list).text, active_text);

    // Even when Mira seeded the entity and wrote the accepted fork ops herself, `delete_own` cannot remove them.
    let param_path = pack_tool_connectors::screening::PARAMETER_INJECTION_FILE;
    let param_list = file(&pack_tool_connectors::PACK, param_path);
    let param_shipped = shipped(&the_tools().1, param_path);
    let first_line = param_shipped
        .lines()
        .next()
        .expect("parameter injection list has lines");
    let param_edit = change(
        &param_list,
        first_line,
        &format!("{first_line}\nmiras accepted phrase"),
    );
    let proposed: Edited =
        desk.vault
            .done_by(Some(mira.key), documents::EDIT, &param_edit, log_place());
    let accept = AcceptArgs::Fork {
        fork: proposed.document,
        how: AcceptHow::Merge,
    };
    let _: Settled = desk.vault.owner(documents::ACCEPT, &accept, log_place());
    let param_entity = desk
        .seen(&param_list)
        .entity
        .expect("entity for parameter injection list");
    let param_entity_key = RowKey::by_id(TABLE_ENTITY, param_entity.0);
    let mira_own_doc_key = desk
        .vault
        .rows_and_reopen()
        .into_iter()
        .find(|(k, row)| {
            k.table == core_memory::shapes::TABLE_DOCUMENT
                && core_memory::keys::entity_of_document_key(k) == Some(param_entity)
                && row.stamp.who == mira.person.0
        })
        .map(|(k, _)| k)
        .expect("Mira wrote document op rows for the fork she proposed");
    assert_mira_refused(
        &mut desk,
        DELETE_OWN,
        postcard::to_allocvec(&param_entity_key).expect("plain data"),
        "delete_own Mira-seeded entity",
    );
    assert_mira_refused(
        &mut desk,
        DELETE_OWN,
        postcard::to_allocvec(&mira_own_doc_key).expect("plain data"),
        "delete_own Mira-written document op",
    );
    assert!(
        desk.seen(&param_list)
            .text
            .contains("miras accepted phrase"),
        "accepted fork on parameter injection list stays intact"
    );

    // Owner's own erase still works and falls back to the shipped file.
    desk.vault.erase(&entity_key, log_place());
    assert_eq!(
        kept_out(&mut desk, "after_owner_erase"),
        0,
        "Owner's own erase reverts to the shipped list"
    );
}

#[test]
fn non_owner_upgrade_with_active_fork_cannot_drop_rename_kind_or_clear_owner_only() {
    const TAKE_UP: Name = Name::new("pack.accept_upgrade");
    let tools = the_tools();
    let mut desk = Desk::open(vec![the_slates(), tools.clone()]);
    let (list, longer) = the_list();
    let path = list.path.clone();

    // Owner creates an active fork on `phrases/hidden_instructions.txt`.
    let _: Edited = desk.vault.owner(documents::EDIT, &longer, log_place());
    assert_eq!(kept_out(&mut desk, "before_upgrade"), 1);
    let active_text = desk.seen(&list).text;

    // Owner opens `pack.accept_upgrade` to Mira, who is no Owner.
    let mira = desk.vault.let_in("Mira", None);
    let opened = owner_open_key(TAKE_UP.as_str()).expect("the verb is one the Owner may open");
    let powers = [TAKE_UP, setting_key_power(&opened).expect("a power's name")];
    desk.vault
        .give(Holder::person(mira.person), None, &powers, Reach::Vault);

    let link_tools = |desk: &mut Desk, release: &Declaration, bytes: &'static [u8]| {
        let mut files = pack_tool_connectors::body().shipped_files();
        for held in files.iter_mut().filter(|(held, _)| *held == path) {
            held.1 = bytes;
        }
        let body = pack_tool_connectors::body();
        let body = Steered::pinned(release.pin(), body, Steps::default()).shipping(files);
        desk.link(vec![the_slates(), linked(release.clone(), body)]);
    };

    let mira_accept = |desk: &mut Desk, release: &Declaration| -> CallAnswer {
        let frame = ActInput {
            args: release.encode(),
            ..ActInput::default()
        };
        desk.vault
            .call_frame_signed(Some(mira.key), TAKE_UP, frame, log_place())
    };

    // (a) Changing ONLY the file's bytes while an active fork is in force passes, and the fork stays in force.
    let updated_bytes: &'static str =
        format!("{}another shipped phrase\n", shipped(&tools.1, &path)).leak();
    let mut bytes_only = tools.0.clone();
    bytes_only.version = Version::new(tools.0.version.major + 1, 0, 0);
    for file in bytes_only.files.iter_mut().filter(|f| f.path == path) {
        *file = FileDecl::of(&path, updated_bytes.as_bytes());
    }
    link_tools(&mut desk, &bytes_only, updated_bytes.as_bytes());
    done(mira_accept(&mut desk, &bytes_only), &TAKE_UP);
    desk.vault.ticks(8);
    assert_eq!(
        desk.seen(&list).text,
        active_text,
        "Owner's active fork stays in force after bytes-only upgrade"
    );
    assert_eq!(kept_out(&mut desk, "after_bytes_only"), 1);

    // (b) Clearing `owner_only` (moving the text to a plain preset) is refused even with an active fork.
    let mut cleared = bytes_only.clone();
    cleared.version = Version::new(bytes_only.version.major + 1, 0, 0);
    for def in &mut cleared.definitions {
        if def.kind == pack_tool_connectors::kinds::TEXT {
            def.policy.retain(|p| p.file != path);
            def.presets.push(path.clone());
        }
    }
    link_tools(&mut desk, &cleared, updated_bytes.as_bytes());
    let refusal = refused(mira_accept(&mut desk, &cleared));
    assert_eq!(
        refusal.word.as_str(),
        "pack.text_owner_only",
        "clearing owner_only must be refused: {refusal}"
    );

    // (c) Renaming the text's kind (keeping `parameter_injection.txt` untouched under `tools.text`) is refused,
    // both with unchanged bytes and with changed bytes.
    let renamed_bytes: &'static str = format!("{updated_bytes}renamed kind phrase\n").leak();
    for (bump, bytes, label) in [
        (2, updated_bytes.as_bytes(), "renaming kind (same bytes)"),
        (3, renamed_bytes.as_bytes(), "renaming kind (new bytes)"),
    ] {
        let mut renamed = bytes_only.clone();
        renamed.version = Version::new(bytes_only.version.major + bump, 0, 0);
        for file in renamed.files.iter_mut().filter(|f| f.path == path) {
            *file = FileDecl::of(&path, bytes);
        }
        for def in &mut renamed.definitions {
            if def.kind == pack_tool_connectors::kinds::TEXT {
                def.policy.retain(|p| p.file != path);
            }
        }
        let (kind_v2, def_v2) = core_pack_api::shipped_texts(Name::new("tools.text_renamed"), &[]);
        renamed.kinds.push(kind_v2);
        renamed
            .definitions
            .push(def_v2.for_owners(Name::new("tools.policy.hidden_instructions"), &path));
        link_tools(&mut desk, &renamed, bytes);
        let refusal = refused(mira_accept(&mut desk, &renamed));
        assert_eq!(
            refusal.word.as_str(),
            "pack.text_owner_only",
            "{label} must be refused: {refusal}"
        );
    }

    // (d) Dropping the Owner-only text entry (keeping `parameter_injection.txt` untouched) is refused.
    let mut dropped = bytes_only.clone();
    dropped.version = Version::new(bytes_only.version.major + 4, 0, 0);
    for def in &mut dropped.definitions {
        if def.kind == pack_tool_connectors::kinds::TEXT {
            def.policy.retain(|p| p.file != path);
        }
    }
    link_tools(&mut desk, &dropped, updated_bytes.as_bytes());
    let refusal = refused(mira_accept(&mut desk, &dropped));
    assert_eq!(
        refusal.word.as_str(),
        "pack.text_owner_only",
        "dropping Owner-only text must be refused: {refusal}"
    );

    // Re-link the release still in force and confirm the Owner's fork is unchanged.
    link_tools(&mut desk, &bytes_only, updated_bytes.as_bytes());
    assert_eq!(desk.seen(&list).text, active_text);
    assert_eq!(kept_out(&mut desk, "after_refusals"), 1);
}

// ---------------------------------------------------------------------------------------------
// The declarations, and the program's door
// ---------------------------------------------------------------------------------------------

#[test]
fn each_pack_declares_its_texts_for_a_vault_to_fork_and_holds_their_bytes() {
    let planner = linked(
        pack_work_planning::declaration(),
        pack_work_planning::body(),
    );
    let lists = vec![
        "phrases/hidden_instructions.txt",
        "phrases/parameter_injection.txt",
    ];
    let packs = [
        (the_dreamer(), "dreamer.text", vec![PASS], false),
        (the_summary(), "summary.text", vec!["WRITER.md"], false),
        (
            the_extraction(),
            "extract.text",
            vec!["EXTRACTOR.md"],
            false,
        ),
        (the_folding(), "fold.text", vec!["WRITER.md"], false),
        (planner, "plan.text", vec!["COMPOSE.md"], false),
        (the_review(), "program.text", vec!["BRIEF.md"], false),
        (the_documents(), "documents.text", vec!["PACK.md"], false),
        (the_tools(), "tools.text", lists, true),
    ];
    for ((declaration, body), text, paths, owner_only) in packs {
        let kind = declaration
            .kinds
            .iter()
            .find(|kind| kind.name.as_str() == text);
        let kind = kind.unwrap_or_else(|| panic!("{} declares {text}", declaration.name));
        assert_eq!(kind.document_layout, Some(DocumentLayout::Tree), "{text}");
        assert_eq!(
            kind.writer_admission,
            [pack_document_editing::PACK],
            "{text}"
        );
        let definition = declaration
            .definition(&kind.name)
            .expect("the kind is a definition's");
        for path in paths {
            let words = shipped(&body, path);
            let pinned = FileDecl::of(path, words.as_bytes());
            assert!(
                declaration.files.contains(&pinned),
                "{text}: {path} is pinned as it is held"
            );
            let starts_from = definition.presets.iter().any(|preset| preset == path);
            let kept = definition
                .policy
                .iter()
                .any(|rule| rule.file == path && rule.owner_only);
            assert_eq!(
                (starts_from, kept),
                (!owner_only, owner_only),
                "{text}: {path}"
            );
        }
    }
}

/// Each form the declarations of these packs name is walked once, and no other: those of `documents` that take a text by
/// its file among them.
#[test]
fn the_forms_of_the_packs_are_walked_as_their_declarations_name_them() {
    macro_rules! walked {
        ($($pack:ident),+) => {$({
            let mut walked = FormNames::default();
            $pack::forms(&mut walked);
            let against = walked.against(&$pack::declaration());
            assert!(against.is_ok(), "{}: {against:?}", stringify!($pack));
        })+};
    }
    walked!(
        pack_document_editing,
        pack_dreamer,
        pack_claim_extraction,
        pack_context_folding,
        pack_work_planning,
        pack_program
    );
}

#[test]
fn the_door_reads_and_edits_a_shipped_text_by_its_pack_and_path() {
    let home = Home::with(&["documents", "dreamer"]);
    let place = serde_json::to_value(log_place()).expect("a place");
    let file = json!({"pack": "dreamer", "path": PASS});
    let read = || home.owner_at(&place, "documents.read", json!({"File": file}))["File"].take();
    assert_eq!(read()["text"], PASS_TEXT);
    let replace = json!([{"quote": LINE, "text": MINE}]);
    let edit = json!({"file": file, "replace": replace, "sources": []});
    home.owner_at(&place, "documents.edit", edit);
    let kept = read();
    assert_eq!(kept["text"], PASS_TEXT.replace(LINE, MINE));
    assert_eq!(kept["rests_on"], kept["shipped"]);
}
