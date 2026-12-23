//! The example of a pack that WRITES MEMORY from its body: `library` keeps pages (records), and from a page it is
//! shown it makes a card (a row of a plain table of its own, read by the readers of its sources), a topic (an
//! Entity with a text document) and a fact (a Claim with sources).
//!
//! What it shows: each move is ONE call of the door the body is handed (`core.memory()`), with the kind as the
//! pack declared it; the body gets a batch back and answers with it. The Gate judges "shown" over the view it made
//! for the act, so a source the caller is not shown refuses the move whatever view the body hands in. A card goes
//! with its page on an erase (`erased_with`), by the page's id at the start of the card's key.
//!
//! And a SETTING AT A ROW (need G80): the key `library.shelf.loan_days` takes a value at one shelf, a row of the
//! pack's own kind. The body reads the value in force at a shelf with one call of the contract
//! (`core.setting_at_row`); a person sets it with the core's verb `setting.set_at_row`. The value is kept on the
//! machine it was set on and leaves with its shelf.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, Filter, claim_key};
use core_pack_api::rows::memory::{EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewClaim, NewEntity, NewRecord, RecordBody, RecordId, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Batch, DocumentForm, Draft, KindDecl, ReaderRule, Row, RowKey, Shape, Stamp, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("library");
/// The library's import Setting (need CAL-N1): set `true` by the Owner at a page, the facts imported from that page
/// land settled.
pub const KEY_IMPORT_SETTLES: Name = Name::new("library.import.settles");

pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A page: a record of Memory's shape. A card made from it is erased with it.
    pub const PAGE: Name = Name::new("library.page");
    /// A card: a plain table of the pack's own, keyed `<the page's id>/card`, read by the readers of its sources.
    pub const CARD: Name = Name::new("library.card");
    /// A shelf: a plain table of the pack's own, read by anyone in its place, that goes with nothing.
    pub const SHELF: Name = Name::new("library.shelf");
    /// A crate: a second kind in the shelves' table, for the door of a row of another kind put over a shelf's key.
    pub const CRATE: Name = Name::new("library.crate");
    /// A topic: an Entity with a text document.
    pub const TOPIC: Name = Name::new("library.topic");
    /// A fact about a topic: a Claim.
    pub const FACT: Name = Name::new("library.fact");
    /// A leaflet: an Entity with a text document that is found by its words (the plain search indexes it).
    pub const LEAFLET: Name = Name::new("library.leaflet");
}

pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const ADD_PAGE: Name = Name::new("library.page.add");
    /// A page and a card written from it in ONE act (the card's source is put by the same batch). The input: the
    /// page's text and how the body answers ([`super::BesideItsPage`]).
    pub const ADD_PAGE_WITH_CARD: Name = Name::new("library.page.add_with_card");
    pub const MAKE_CARD: Name = Name::new("library.card.make");
    pub const READ_CARD: Name = Name::new("library.card.read");
    pub const PUT_SHELF: Name = Name::new("library.shelf.put");
    pub const PUT_TOPIC: Name = Name::new("library.topic.put");
    pub const STATE_FACT: Name = Name::new("library.fact.state");
    /// A page, or a fact about a topic, put with the origin the input names (the same origin is the same id). The
    /// input: the origin, and the topic of a fact (`None`: a page).
    pub const PUT_AT_ORIGIN: Name = Name::new("library.at_origin.put");
    /// A card made from a topic (an Entity), kept under the topic's id: a derived row over a row that is put again.
    pub const CARD_OF_TOPIC: Name = Name::new("library.card.of_topic");
    /// The read of a topic's whole text.
    pub const READ_TOPIC: Name = Name::new("library.topic.read");
    /// The read of a fact, decoded from the Claim's stored form: its predicate, its value, whether it is believed.
    pub const READ_FACT: Name = Name::new("library.fact.read");
    /// A fact brought in by an import: a Claim that waits for a person's approval.
    pub const IMPORT_FACT: Name = Name::new("library.fact.import");
    /// A person accepts a fact that waits for approval.
    pub const ACCEPT_FACT: Name = Name::new("library.fact.accept");
    /// A fact is withdrawn by its key.
    pub const WITHDRAW_FACT: Name = Name::new("library.fact.withdraw");
    /// The read of every fact about one topic that the caller is shown: its value and whether it is believed.
    pub const FACTS_ABOUT: Name = Name::new("library.fact.about");
    /// The read of how a card's sources stand to the caller: shown, withheld, gone.
    pub const CARD_SOURCES: Name = Name::new("library.card.sources");
    /// The read of the rows a card names as its sources: the key of each one the caller's act is given, and how
    /// many it is not given (`MemoryCalls::sources_of`).
    pub const CARD_SOURCES_OF: Name = Name::new("library.card.sources_of");
    /// The read of the pack's own rows that were written from one page (`MemoryCalls::rows_written_from`).
    pub const CARDS_FROM: Name = Name::new("library.card.from");
    /// Who writes in this act, as the Gate proved it: the answer of `MemoryCalls::writer`.
    pub const WHO_WRITES: Name = Name::new("library.who_writes");
    /// For the doors only: a draft of a card the body made by hand, with no move of Memory's.
    pub const BARE_CARD: Name = Name::new("library.card.bare");
    pub const DROP_SHELF: Name = Name::new("library.shelf.drop");
    /// A shelf, a row of the pack's own plain table, taken away by Memory's move (`MemoryCalls::delete_own_kind`).
    pub const DROP_SHELF_BY_MEMORY: Name = Name::new("library.shelf.drop_by_memory");
    /// For the doors only: puts a crate, a row of another kind, over a shelf's key.
    pub const CRATE_OVER_SHELF: Name = Name::new("library.shelf.crate_over");
    /// For the doors only: a topic put from no source at all (`written_from` empty), by its name and its text.
    pub const PUT_TOPIC_FROM_NOTHING: Name = Name::new("library.topic.put_from_nothing");
    /// For the doors only: a fact DRAFTED BY HAND, approved and believed as the body wrote it, with no move of Memory's.
    pub const DRAFT_FACT: Name = Name::new("library.fact.draft");
    /// For the doors only: a fact stated through Memory's move, whose draft the body then changes by hand.
    pub const STATE_FACT_CHANGED: Name = Name::new("library.fact.state_changed");
    /// For the doors only: a fact stated through Memory's move, of whose batch the body keeps the claim's draft
    /// alone (no lineage row, no index entry, no expectation of the move's).
    pub const STATE_FACT_ALONE: Name = Name::new("library.fact.state_alone");
    /// The fault of a body that takes a move's whole batch and adds a step of its own at a key the move wrote.
    pub const STATE_FACT_TOUCHED: Name = Name::new("library.fact.state_touched");
    /// The fault of a body that takes a person's accept or a withdrawal whole and adds a lineage row of its own
    /// making at the claim's lineage key, where those moves read the lineage and write none.
    pub const SETTLE_FACT_WITH_LINEAGE: Name = Name::new("library.fact.settle_with_lineage");
    /// A shelf put whose receipt ends in a word: the pack's declared receipt word, or (for the doors) another.
    pub const PUT_SHELF_SAYING: Name = Name::new("library.shelf.put_saying");
    /// The read of the Setting at one shelf.
    pub const LOAN_DAYS: Name = Name::new("library.shelf.loan_days_of");
    /// The read of ONE PERSON'S own value of the Setting at one shelf: the person is named in the input.
    pub const LOAN_DAYS_OF_PERSON: Name = Name::new("library.shelf.loan_days_of_person");
    /// The reads of the pack's key beside the values handed with the act: at a named place (0), of one person (1),
    /// with its origin (2), and of a key of the core's at a named place (3). The input: which, a place, a person.
    pub const LOAN_DAYS_BESIDE: Name = Name::new("library.loan_days_beside");
    /// One page of the keys of the pack's pages, in key order: after a key (`None`: from the first), at most a count.
    pub const PAGES_AFTER: Name = Name::new("library.page.list_after");
    /// Archive, restore, and read while archived, one topic of the pack's (the input: the topic's id).
    pub const ARCHIVE_TOPIC: Name = Name::new("library.topic.archive");
    pub const RESTORE_TOPIC: Name = Name::new("library.topic.restore");
    /// The archive mark of a topic, deleted BY HAND in the body's batch (no restore move): refused at the commit.
    pub const UNARCHIVE_BY_HAND: Name = Name::new("library.topic.unarchive_by_hand");
    pub const READ_ARCHIVED_TOPIC: Name = Name::new("library.topic.read_archived");
    /// Archive one fact of the pack's (the input: the topic's id and the fact's id).
    pub const ARCHIVE_FACT: Name = Name::new("library.fact.archive");
    /// A topic and one fact about it in ONE move (`put_entity_with_claims`), written from a page: [`super::TopicArgs`].
    pub const PUT_TOPIC_WITH_FACT: Name = Name::new("library.topic.put_with_fact");
    /// A page taken away by a person's act, whoever put it (`MemoryCalls::delete_own_kind`).
    pub const DROP_PAGE: Name = Name::new("library.page.drop");
}

/// How many days a book of one shelf is lent for: a value at the vault, and one at each shelf.
pub const KEY_LOAN_DAYS: Name = Name::new("library.shelf.loan_days");
/// The key of the card that `library.page.add_with_card` puts: it hangs on no page's id, so only its lineage ties it to its page.
pub const CARD_BESIDE_ITS_PAGE: &[u8] = b"beside-its-page";

/// How the body of `library.page.add_with_card` answers, after the move read the page from the batch it handed.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum BesideItsPage {
    /// The page and the card, as handed and answered.
    AsHanded,
    /// The card alone: the page the move read is not in the batch.
    WithoutThePage,
    /// The card with another draft of the page at the same key.
    WithAnotherPage,
    /// The page and the card, both written at a moment the Gate does not stamp.
    AtAnotherMoment,
}
pub const LOAN_DAYS_DEFAULT: i64 = 14;

const UNREADABLE: Name = Name::new("library.unreadable");
/// The receipt word of a shelf that was put: declared in `words.receipt_words`.
pub const SHELVED: Name = Name::new("library.shelved");
const EFFECT_ROWS: Name = Name::new("library.rows");
const FORM: Name = Name::new("library.form.any");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageArgs {
    pub text: String,
}

/// A card of a page. `made_up_view`: the body hands Memory a view of its own making that gives a row at the
/// page's key (what a body that kept an id from an earlier act could do).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardArgs {
    pub page: Id,
    pub note: String,
    pub made_up_view: bool,
    /// A scan kept with the card as large bytes; empty: none.
    pub scan: Vec<u8>,
    /// The card's key, when it is not filed under its own page: a card written from one page and kept under another.
    pub filed_under: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicArgs {
    pub name: String,
    pub text: String,
    pub page: Id,
    pub made_up_view: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactArgs {
    pub topic: Id,
    pub value: String,
    pub page: Id,
}

/// A draft made by hand at a key of the card table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BareArgs {
    pub key: Vec<u8>,
    pub note: String,
}

pub fn declared_kinds() -> Vec<KindDecl> {
    let mut page = KindDecl::new(kinds::PAGE, TABLE_RECORD, Shape::Record);
    // The derived table that goes with an erase: a card is erased with the page its key starts with.
    page.erased_with = vec![kinds::CARD, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let card = KindDecl::new(kinds::CARD, kinds::CARD, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let shelf = KindDecl::new(kinds::SHELF, kinds::SHELF, Shape::Table).read_by(ReaderRule::AnyoneInThePlace);
    let topic = KindDecl::new(kinds::TOPIC, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    let fact = KindDecl::new(kinds::FACT, TABLE_CLAIM, Shape::Claim);
    let crate_ = KindDecl::new(kinds::CRATE, kinds::SHELF, Shape::Table).read_by(ReaderRule::AnyoneInThePlace);
    let mut leaflet = KindDecl::new(kinds::LEAFLET, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    leaflet.indexed.words = true;
    vec![page, card, shelf, crate_, topic, fact, leaflet]
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    let write = |name: Name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]);
    let writes = [verbs::ADD_PAGE, verbs::PUT_AT_ORIGIN, verbs::UNARCHIVE_BY_HAND, verbs::ADD_PAGE_WITH_CARD, verbs::ARCHIVE_TOPIC, verbs::RESTORE_TOPIC, verbs::PUT_TOPIC_WITH_FACT, verbs::MAKE_CARD, verbs::PUT_SHELF, verbs::PUT_TOPIC, verbs::STATE_FACT, verbs::BARE_CARD, verbs::DROP_SHELF, verbs::DROP_SHELF_BY_MEMORY, verbs::CRATE_OVER_SHELF, verbs::CARD_OF_TOPIC, verbs::PUT_TOPIC_FROM_NOTHING, verbs::DRAFT_FACT, verbs::STATE_FACT_CHANGED, verbs::STATE_FACT_ALONE, verbs::STATE_FACT_TOUCHED, verbs::PUT_SHELF_SAYING, verbs::IMPORT_FACT, verbs::ACCEPT_FACT, verbs::WITHDRAW_FACT, verbs::SETTLE_FACT_WITH_LINEAGE, verbs::ARCHIVE_FACT, verbs::DROP_PAGE];
    let reads = [verbs::READ_CARD, verbs::LOAN_DAYS, verbs::LOAN_DAYS_OF_PERSON, verbs::LOAN_DAYS_BESIDE, verbs::PAGES_AFTER, verbs::READ_ARCHIVED_TOPIC, verbs::READ_TOPIC, verbs::READ_FACT, verbs::CARD_SOURCES, verbs::FACTS_ABOUT, verbs::WHO_WRITES, verbs::CARD_SOURCES_OF, verbs::CARDS_FROM];
    d.verbs = writes.iter().cloned().map(write).chain(reads.iter().cloned().map(|name| VerbDecl::read(name, FORM, FORM))).collect();
    // A Setting at a row: the key names the kind of its rows, a kind of this pack, and says `sync: install`: a
    // value at a pack's row is kept on the machine it was set on (so is this key's value at the vault).
    d.keys = vec![KeyDecl::new(KEY_LOAN_DAYS, Value::Int(LOAN_DAYS_DEFAULT), Value::Int(0), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Row, PlaceKind::PersonAtRow]).rows_of(&[kinds::SHELF]).sync(Sync::Install), core_pack_api::decls::setting::import_settles_key(KEY_IMPORT_SETTLES, &[kinds::PAGE])];
    d.words.error_words = vec![UNREADABLE];
    d.words.receipt_words = vec![SHELVED];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: writes.into_iter().chain(reads).collect() }];
    d
}

pub fn body() -> LibraryBody {
    LibraryBody(declaration())
}

pub struct LibraryBody(Declaration);

/// The library pack with its key declared risky: for the doors of a risky Setting at a row.
pub fn with_a_risky_key() -> (Declaration, LibraryBody) {
    let mut d = declaration();
    d.keys = d.keys.into_iter().map(KeyDecl::risky).collect();
    (d.clone(), LibraryBody(d))
}

/// The library pack's body for a declaration a test changed (the body's pin is its declaration's).
pub fn body_of(declaration: Declaration) -> LibraryBody {
    LibraryBody(declaration)
}

/// The key of a page's card: the page's stored id, then a part.
pub fn card_key(page: Id) -> RowKey {
    RowKey::new(kinds::CARD, [page.to_stored().as_slice(), b"/card"].concat())
}

fn args<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let unreadable = || Refusal::new(UNREADABLE, "the arguments do not read as the verb's form");
    postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

/// A view of the body's own making: the view it was handed, and one row more at a key of its choosing.
struct MadeUp<'a>(&'a dyn View, RowKey, Row);

impl View for MadeUp<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if *key == self.1 { Some(self.2.clone()) } else { self.0.get(key) }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

impl LibraryBody {
    fn kind(&self, name: &Name) -> &KindDecl {
        self.0.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// A view of the body's own making that also "gives" a page at `page`'s key.
    fn made_up<'a>(&self, cx: &ActContext, view: &'a dyn View, page: Id) -> MadeUp<'a> {
        let stamp = Stamp { who: cx.actor.id, when: cx.at, basis: cx.act, machine: cx.act };
        let fake = RecordBody {
            text: "a page of the body's own making".into(),
            fields: Default::default(),
            writer: Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            },
            source: Source::UserStated,
            level: level::PRIVATE,
            occurred: None,
        };
        MadeUp(view, record_key(RecordId(page)), Row::new(kinds::PAGE, cx.place, stamp, postcard::to_allocvec(&fake).expect("plain data")))
    }
}

fn writer(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

impl CompiledBody for LibraryBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &verbs::ADD_PAGE {
            let page: PageArgs = args(input)?;
            let new = NewRecord {
                place: cx.place,
                text: page.text,
                fields: Default::default(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
                occurred: None,
            };
            let (RecordId(id), batch) = memory.put_record(view, self.kind(&kinds::PAGE), &writer(cx), new)?;
            done(&id, batch)
        } else if name == &verbs::DROP_PAGE {
            let page: Id = args(input)?;
            done(&(), memory.delete_own_kind(view, &writer(cx), &record_key(RecordId(page)))?)
        } else if name == &verbs::ADD_PAGE_WITH_CARD {
            // The card names the page this very batch puts: Memory reads the page from the batch, and the two land in one commit.
            let (text, answer): (String, BesideItsPage) = args(input)?;
            let wcx = match answer {
                BesideItsPage::AtAnotherMoment => WriteContext { at: core_pack_api::rows::scope::Moment(cx.at.0 + 1), ..writer(cx) },
                _ => writer(cx),
            };
            let page = |text: String| NewRecord {
                place: cx.place,
                text,
                fields: Default::default(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
                occurred: None,
            };
            let (RecordId(id), batch) = memory.put_record(view, self.kind(&kinds::PAGE), &wcx, page(text.clone()))?;
            let draft = Draft::of(RowKey::new(kinds::CARD, CARD_BESIDE_ITS_PAGE.to_vec()), kinds::CARD, cx.place, &Card { note: text.clone() });
            let beside = memory.put_table_row_in_batch(view, self.kind(&kinds::CARD), &wcx, draft, &[record_key(RecordId(id))], &batch)?;
            let answered = match answer {
                BesideItsPage::AsHanded | BesideItsPage::AtAnotherMoment => batch.and(beside),
                BesideItsPage::WithoutThePage => beside,
                BesideItsPage::WithAnotherPage => memory.put_record(view, self.kind(&kinds::PAGE), &wcx, page(format!("{text}, changed")))?.1.and(beside),
            };
            done(&id, answered)
        } else if name == &verbs::MAKE_CARD {
            // A plain row from a shown source: the row as the body drafted it, and the rows it was written from.
            let card: CardArgs = args(input)?;
            let key = card.filed_under.map_or(card_key(card.page), |key| RowKey::new(kinds::CARD, key));
            let draft = Draft::of(key.clone(), kinds::CARD, cx.place, &Card { note: card.note });
            let made_up = self.made_up(cx, view, card.page);
            let handed: &dyn View = if card.made_up_view { &made_up } else { view };
            let batch = memory.put_table_row(handed, self.kind(&kinds::CARD), &writer(cx), draft, &[record_key(RecordId(card.page))])?;
            // Large bytes are staged through the contract and bound to a row this batch puts: they go when the row goes.
            let batch = if card.scan.is_empty() { batch } else { batch.use_blob(key, core.stage_blob(&card.scan)?) };
            done(&(), batch)
        } else if name == &verbs::PUT_SHELF {
            // A plain row of a kind with no reader rule and no source: a draft of the body's own is enough.
            let shelf: BareArgs = args(input)?;
            done(&(), Batch::new().put(Draft::of(RowKey::new(kinds::SHELF, shelf.key), kinds::SHELF, cx.place, &Card { note: shelf.note })))
        } else if name == &verbs::PUT_SHELF_SAYING {
            // A done act names the declared word its receipt ends in. The word is the caller's here, for the doors.
            let (shelf, word): (BareArgs, String) = args(input)?;
            let word = Name::parse(&word).map_err(|_| Refusal::new(UNREADABLE, "the word is no name"))?;
            let batch = Batch::new().put(Draft::of(RowKey::new(kinds::SHELF, shelf.key), kinds::SHELF, cx.place, &Card { note: shelf.note }));
            done(&(), batch).map(|answer| answer.ending_in(word))
        } else if name == &verbs::PUT_TOPIC {
            // An Entity with a document: the whole text after this write, and the rows its words came from.
            let topic: TopicArgs = args(input)?;
            let new = NewEntity { origin: format!("topic/{}", topic.name).into_bytes(), place: cx.place, label: topic.name, fields: Default::default(), level: level::PRIVATE, document: Some(topic.text), source: Source::UserStated, written_from: vec![record_key(RecordId(topic.page))] };
            let made_up = self.made_up(cx, view, topic.page);
            let handed: &dyn View = if topic.made_up_view { &made_up } else { view };
            let (EntityId(id), batch) = memory.put_entity(handed, self.kind(&kinds::TOPIC), &writer(cx), new)?;
            done(&id, batch)
        } else if name == &verbs::PUT_AT_ORIGIN {
            let (origin, topic): (String, Option<Id>) = args(input)?;
            if let Some(topic) = topic {
                let new = NewClaim { subject: EntityId(topic), predicate: Name::new("library.says"), value: "a fact at a named origin".into(), holds: Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: origin.into_bytes() };
                let (claim, batch) = memory.state_claim(view, self.kind(&kinds::FACT), &writer(cx), new)?;
                return done(&claim.0, batch);
            }
            let new = NewRecord {
                place: cx.place,
                text: "a page at a named origin".into(),
                fields: Default::default(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: origin.into_bytes(),
                occurred: None,
            };
            let (RecordId(id), batch) = memory.put_record(view, self.kind(&kinds::PAGE), &writer(cx), new)?;
            done(&id, batch)
        } else if name == &verbs::STATE_FACT {
            // A Claim with sources, about an entity the caller is shown.
            let fact: FactArgs = args(input)?;
            let new = NewClaim { subject: EntityId(fact.topic), predicate: Name::new("library.says"), value: fact.value, holds: Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: vec![record_key(RecordId(fact.page))], origin: cx.act.to_stored().to_vec() };
            let (claim, batch) = memory.state_claim(view, self.kind(&kinds::FACT), &writer(cx), new)?;
            done(&claim.0, batch)
        } else if name == &verbs::PUT_TOPIC_FROM_NOTHING {
            // An Entity with a document and no source: put again, Memory's move expects the entity's lineage row itself.
            let (name, text): (String, String) = args(input)?;
            let new = NewEntity { origin: format!("topic/{name}").into_bytes(), place: cx.place, label: name, fields: Default::default(), level: level::PRIVATE, document: Some(text), source: Source::UserStated, written_from: Vec::new() };
            let (EntityId(id), batch) = memory.put_entity(view, self.kind(&kinds::TOPIC), &writer(cx), new)?;
            done(&id, batch)
        } else if name == &verbs::DRAFT_FACT || name == &verbs::STATE_FACT_CHANGED || name == &verbs::STATE_FACT_ALONE {
            // The fault of a body that writes a Claim itself: by a draft of its own, by changing the draft a move
            // made, or by keeping the move's draft and dropping what the move answered beside it.
            use core_pack_api::rows::store::Want;
            let (topic, value): (Id, String) = args(input)?;
            let new = NewClaim { subject: EntityId(topic), predicate: Name::new("library.says"), value: "what the move was told".into(), holds: Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: cx.act.to_stored().to_vec() };
            let (claim, mut batch) = memory.state_claim(view, self.kind(&kinds::FACT), &writer(cx), new)?;
            let key = claim_key(EntityId(topic), claim);
            let made = batch.wants.iter().find_map(|want| match want {
                Want::Put(draft) if draft.key == key => Some(draft.clone()),
                _ => None,
            }).expect("the move drafted the claim");
            if name == &verbs::STATE_FACT_ALONE {
                return done(&claim.0, Batch::new().put(made));
            }
            let mut body: ClaimBody = postcard::from_bytes(&made.body).expect("the claim's stored form");
            body.value = value;
            let by_hand = Draft::of(key.clone(), kinds::FACT, cx.place, &body);
            if name == &verbs::DRAFT_FACT {
                return done(&claim.0, Batch::new().put(by_hand));
            }
            for want in &mut batch.wants {
                if matches!(want, Want::Put(draft) if draft.key == key) {
                    *want = Want::Put(by_hand.clone());
                }
            }
            done(&claim.0, batch)
        } else if name == &verbs::STATE_FACT_TOUCHED {
            // The fault of a body that answers with the move's WHOLE batch and, after it, a step of its own at a key
            // the move wrote beside the claim: a delete of that row, or a row of the body's own making in its place
            // (the Store applies a change's steps in order, so the later step would stand).
            use core_pack_api::rows::store::Want;
            let (topic, page, which, replace): (Id, Id, usize, bool) = args(input)?;
            let new = NewClaim { subject: EntityId(topic), predicate: Name::new("library.says"), value: "what the move was told".into(), holds: Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: vec![record_key(RecordId(page))], origin: cx.act.to_stored().to_vec() };
            let (claim, batch) = memory.state_claim(view, self.kind(&kinds::FACT), &writer(cx), new)?;
            let key = claim_key(EntityId(topic), claim);
            let beside = batch.wants.iter().filter_map(|want| match want {
                Want::Put(draft) if draft.key != key => Some(draft.clone()),
                _ => None,
            }).nth(which).ok_or_else(|| Refusal::new(UNREADABLE, "the move wrote no such row beside its claim"))?;
            let touched = if replace { batch.put(Draft { body: b"a row of the body's own making".to_vec(), ..beside }) } else { batch.delete(beside.key) };
            done(&claim.0, touched)
        } else if name == &verbs::IMPORT_FACT {
            // A Claim that waits for approval at birth: what an import brings is held for a person's look.
            let fact: FactArgs = args(input)?;
            let new = NewClaim { subject: EntityId(fact.topic), predicate: Name::new("library.says"), value: fact.value, holds: Window::ALWAYS, place: cx.place, source: Source::Imported, stake: Stake::Ordinary, level: level::PRIVATE, written_from: vec![record_key(RecordId(fact.page))], origin: cx.act.to_stored().to_vec() };
            let (claim, batch) = memory.state_claim(view, self.kind(&kinds::FACT), &writer(cx), new)?;
            done(&claim.0, batch)
        } else if name == &verbs::ACCEPT_FACT {
            // A person accepts a proposed Claim of my kind: one call, judged over what this act is shown.
            let (topic, fact): (Id, Id) = args(input)?;
            done(&(), memory.accept_claim(view, self.kind(&kinds::FACT), &writer(cx), EntityId(topic), ClaimId(fact))?)
        } else if name == &verbs::SETTLE_FACT_WITH_LINEAGE {
            // The fault of a body that takes the move's WHOLE batch and drafts, at the claim's lineage key (handed in
            // as bytes), a lineage that names no source: the claim would then read as ground truth.
            let (topic, fact, withdraw, lineage_key): (Id, Id, bool, Vec<u8>) = args(input)?;
            let settled = match withdraw {
                true => memory.withdraw_claim(view, &writer(cx), &claim_key(EntityId(topic), ClaimId(fact)))?,
                false => memory.accept_claim(view, self.kind(&kinds::FACT), &writer(cx), EntityId(topic), ClaimId(fact))?,
            };
            let no_source = (Vec::<RowKey>::new(), Vec::<(RowKey, u8)>::new(), None::<u8>);
            done(&(), settled.put(Draft::of(RowKey::new(Name::new("memory.lineage"), lineage_key), KIND_LINEAGE, cx.place, &no_source)))
        } else if name == &verbs::WITHDRAW_FACT {
            // A Claim is withdrawn by its key: it is closed and stays as history.
            let (topic, fact): (Id, Id) = args(input)?;
            done(&(), memory.withdraw_claim(view, &writer(cx), &claim_key(EntityId(topic), ClaimId(fact)))?)
        } else if name == &verbs::FACTS_ABOUT {
            // The claims of my kind about one subject, as this act's view shows them: one read by kind, kept by subject.
            let topic: Id = args(input)?;
            let of_my_kind = Filter { kinds: vec![kinds::FACT], ..Filter::default() };
            let facts = memory.read_rows(view, &TABLE_CLAIM, &of_my_kind, 0).into_iter().filter_map(|seen| seen.row.read::<ClaimBody>());
            let about: Vec<(String, bool)> = facts.filter(|claim| claim.subject == EntityId(topic)).map(|claim| (claim.value.clone(), claim.believed_at(cx.at))).collect();
            done(&about, Batch::new())
        } else if name == &verbs::WHO_WRITES {
            // The proved writer of this act: what a body puts into a `WriteContext` in place of a class of its choosing.
            done(&memory.writer(), Batch::new())
        } else if name == &verbs::CARD_SOURCES {
            // How the sources of my own row stand to this caller: three counts, so "out of reach" is not "no more".
            let of: Id = args(input)?;
            done(&memory.sources_seen(view, &card_key(of)).map(|seen| (seen.shown, seen.withheld, seen.gone)), Batch::new())
        } else if name == &verbs::CARD_SOURCES_OF {
            // Which rows my card was written from, as far as this act is given them: keys, and a count of the rest.
            let of: Id = args(input)?;
            done(&memory.sources_of(view, &card_key(of)).map(|sources| (sources.shown, sources.not_shown as u64)), Batch::new())
        } else if name == &verbs::CARDS_FROM {
            // The other way round: the rows of this pack's own kinds that were written from one page.
            let page: Id = args(input)?;
            done(&memory.rows_written_from(view, &record_key(RecordId(page))), Batch::new())
        } else if name == &verbs::CARD_OF_TOPIC {
            // A plain row whose source is an Entity: written again whenever the topic was put again.
            let (topic, note): (Id, String) = args(input)?;
            let draft = Draft::of(card_key(topic), kinds::CARD, cx.place, &Card { note });
            done(&(), memory.put_table_row(view, self.kind(&kinds::CARD), &writer(cx), draft, &[RowKey::by_id(TABLE_ENTITY, topic)])?)
        } else if name == &verbs::READ_TOPIC {
            // The whole text of an Entity's document, as this act's view shows it: one call.
            let topic: Id = args(input)?;
            done(&memory.read_document(view, EntityId(topic)), Batch::new())
        } else if name == &verbs::READ_FACT {
            // A Claim read back from a pack's seat: the row by its key, its body by the stored form of the contract.
            let (topic, fact): (Id, Id) = args(input)?;
            let claim = memory.read_row(view, &claim_key(EntityId(topic), ClaimId(fact))).and_then(|row| row.read::<ClaimBody>());
            done(&claim.map(|claim| (claim.predicate.as_str().to_string(), claim.value, claim.belief == BeliefState::Believed)), Batch::new())
        } else if name == &verbs::DROP_SHELF_BY_MEMORY {
            let shelf: BareArgs = args(input)?;
            done(&(), memory.delete_own_kind(view, &writer(cx), &RowKey::new(kinds::SHELF, shelf.key))?)
        } else if name == &verbs::DROP_SHELF {
            // A delete of the body's own making: the row is read first, since the commit takes a bare delete of a
            // row of a kind with a reader rule only where this act's view gave the row.
            let shelf: BareArgs = args(input)?;
            let key = RowKey::new(kinds::SHELF, shelf.key);
            let _shown = view.get(&key);
            done(&(), Batch::new().delete(key))
        } else if name == &verbs::LOAN_DAYS {
            // A Setting at a row: the value in force of my key at this row of my kind, in one call. A shelf this
            // act's view does not give is refused as a row that is not there.
            let shelf: Vec<u8> = args(input)?;
            let days = core.setting_at_row(&KEY_LOAN_DAYS, &kinds::SHELF, &RowKey::new(kinds::SHELF, shelf), None)?;
            done(&days.as_int().unwrap_or(LOAN_DAYS_DEFAULT), Batch::new())
        } else if name == &verbs::LOAN_DAYS_OF_PERSON {
            let (shelf, person): (Vec<u8>, core_pack_api::base::fingerprint::Id) = args(input)?;
            let days = core.setting_at_row(&KEY_LOAN_DAYS, &kinds::SHELF, &RowKey::new(kinds::SHELF, shelf), Some(person))?;
            done(&days.as_int().unwrap_or(LOAN_DAYS_DEFAULT), Batch::new())
        } else if name == &verbs::PUT_TOPIC_WITH_FACT {
            let topic: TopicArgs = args(input)?;
            let from = vec![record_key(RecordId(topic.page))];
            let new = NewEntity { origin: format!("topic/{}", topic.name).into_bytes(), place: cx.place, label: topic.name, fields: Default::default(), level: level::PRIVATE, document: Some(topic.text.clone()), source: Source::UserStated, written_from: from.clone() };
            let fact = NewClaim { subject: EntityId(Id::of(core_pack_api::base::fingerprint::Purpose::new("library.unset"), &[])), predicate: Name::new("library.says"), value: topic.text, holds: Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: from, origin: cx.act.to_stored().to_vec() };
            let (EntityId(id), _, batch) = memory.put_entity_with_claims(view, self.kind(&kinds::TOPIC), &writer(cx), new, vec![(self.kind(&kinds::FACT), fact)])?;
            done(&id, batch)
        } else if name == &verbs::ARCHIVE_TOPIC || name == &verbs::RESTORE_TOPIC {
            let topic: Id = args(input)?;
            let key = RowKey::by_id(TABLE_ENTITY, topic);
            let batch = if name == &verbs::ARCHIVE_TOPIC { memory.archive(view, &writer(cx), &key)? } else { memory.restore(view, &writer(cx), &key)? };
            done(&(), batch)
        } else if name == &verbs::ARCHIVE_FACT {
            let (topic, fact): (Id, Id) = args(input)?;
            done(&(), memory.archive(view, &writer(cx), &claim_key(EntityId(topic), ClaimId(fact)))?)
        } else if name == &verbs::UNARCHIVE_BY_HAND {
            let topic: Id = args(input)?;
            let archived = RowKey::new(Name::new("memory.archived"), postcard::to_allocvec(&RowKey::by_id(TABLE_ENTITY, topic)).expect("a row key encodes"));
            done(&(), Batch::new().delete(archived))
        } else if name == &verbs::READ_ARCHIVED_TOPIC {
            let topic: Id = args(input)?;
            let row = memory.read_archived_row(view, &RowKey::by_id(TABLE_ENTITY, topic));
            done(&(row.is_some(), memory.read_archived_document(view, EntityId(topic))), Batch::new())
        } else if name == &verbs::PAGES_AFTER {
            let (after, limit): (Option<Vec<u8>>, u64) = args(input)?;
            let pages = Filter { kinds: vec![kinds::PAGE], ..Filter::default() };
            let keys: Vec<Vec<u8>> = memory.read_rows_after(view, &TABLE_RECORD, &pages, b"", after.as_deref(), limit as usize).into_iter().map(|seen| seen.key.key).collect();
            done(&keys, Batch::new())
        } else if name == &verbs::LOAN_DAYS_BESIDE {
            // The reads beside the values handed with the act: each is one call, and each refusal is the core's own.
            let (which, place, person): (u8, core_pack_api::rows::scope::Place, Id) = args(input)?;
            let days = |value: Value| value.as_int().unwrap_or(LOAN_DAYS_DEFAULT);
            let read: (i64, bool, u64) = match which {
                0 => (days(core.setting_at(&KEY_LOAN_DAYS, &place)?), false, 0),
                1 => (days(core.setting_of_person(&KEY_LOAN_DAYS, person)?), false, 0),
                2 => {
                    let origin = core.setting_origin(&KEY_LOAN_DAYS)?;
                    (days(origin.value), origin.mark == core_pack_api::decls::setting::SetBy::Risky, origin.acts.len() as u64)
                }
                _ => (days(core.setting_at(&Name::new("gate.undo_send_window_ms"), &place)?), false, 0),
            };
            done(&read, Batch::new())
        } else if name == &verbs::CRATE_OVER_SHELF {
            // The shelf is read first, as for the delete above: a put over a row is taken only where this act's view gave it.
            let over: BareArgs = args(input)?;
            let key = RowKey::new(kinds::SHELF, over.key);
            let _shown = view.get(&key);
            done(&(), Batch::new().put(Draft::of(key, kinds::CRATE, cx.place, &Card { note: over.note })))
        } else if name == &verbs::BARE_CARD {
            let bare: BareArgs = args(input)?;
            done(&(), Batch::new().put(Draft::of(RowKey::new(kinds::CARD, bare.key), kinds::CARD, cx.place, &Card { note: bare.note })))
        } else {
            // The read: the card as this act's view gives it.
            let page: Id = args(input)?;
            done(&view.get(&card_key(page)).and_then(|row| row.read::<Card>()), Batch::new())
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
