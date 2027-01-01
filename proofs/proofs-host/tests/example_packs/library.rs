//! Memory and row settings, through a pack whose cards are erased with their source page.

use super::{Act, Example, answer};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, claim_key};
use core_pack_api::rows::memory::{
    EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewClaim, NewEntity, NewRecord, RecordBody, RecordId, Source, Stake,
    TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Batch, DocumentForm, Draft, KindDecl, ReaderRule, Row, RowKey, Shape, Stamp, View};
use core_pack_api::{ActContext, Answer, BodyForm, Declaration, EffectDecl, RolePreset, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("library");
/// The library's import Setting (need CAL-N1): set `true` by the Owner at a page, the facts imported from that page
/// land settled.
pub const KEY_IMPORT_SETTLES: Name = Name::new("library.import.settles");

pub mod kinds {
    use core_pack_api::base::register::Name;
    pub const PAGE: Name = Name::new("library.page");
    pub const CARD: Name = Name::new("library.card");
    pub const SHELF: Name = Name::new("library.shelf");
    pub const CRATE: Name = Name::new("library.crate");
    pub const TOPIC: Name = Name::new("library.topic");
    pub const FACT: Name = Name::new("library.fact");
    pub const LEAFLET: Name = Name::new("library.leaflet");
}

pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const ADD_PAGE: Name = Name::new("library.page.add");
    pub const MAKE_CARD: Name = Name::new("library.card.make");
    pub const PUT_SHELF: Name = Name::new("library.shelf.put");
    pub const PUT_TOPIC: Name = Name::new("library.topic.put");
    pub const STATE_FACT: Name = Name::new("library.fact.state");
    pub const READ_FACT: Name = Name::new("library.fact.read");
    pub const IMPORT_FACT: Name = Name::new("library.fact.import");
    pub const BARE_CARD: Name = Name::new("library.card.bare");
    pub const LOAN_DAYS: Name = Name::new("library.shelf.loan_days_of");
    pub const LOAN_DAYS_OF_PERSON: Name = Name::new("library.shelf.loan_days_of_person");
}

/// How many days a book of one shelf is lent for: a value at the vault, and one at each shelf.
pub const KEY_LOAN_DAYS: Name = Name::new("library.shelf.loan_days");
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
    let write =
        |name: Name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]);
    use verbs::*;
    let writes = [
        ADD_PAGE,
        Name::new("library.at_origin.put"),
        Name::new("library.topic.unarchive_by_hand"),
        Name::new("library.page.add_with_card"),
        Name::new("library.topic.archive"),
        Name::new("library.topic.restore"),
        Name::new("library.topic.put_with_fact"),
        MAKE_CARD,
        PUT_SHELF,
        PUT_TOPIC,
        STATE_FACT,
        BARE_CARD,
        Name::new("library.shelf.drop"),
        Name::new("library.shelf.drop_by_memory"),
        Name::new("library.shelf.crate_over"),
        Name::new("library.card.of_topic"),
        Name::new("library.topic.put_from_nothing"),
        Name::new("library.fact.draft"),
        Name::new("library.fact.state_changed"),
        Name::new("library.fact.state_alone"),
        Name::new("library.fact.state_touched"),
        Name::new("library.shelf.put_saying"),
        IMPORT_FACT,
        Name::new("library.fact.accept"),
        Name::new("library.fact.withdraw"),
        Name::new("library.fact.settle_with_lineage"),
        Name::new("library.fact.archive"),
        Name::new("library.page.drop"),
    ];
    let reads = [
        Name::new("library.card.read"),
        LOAN_DAYS,
        LOAN_DAYS_OF_PERSON,
        Name::new("library.loan_days_beside"),
        Name::new("library.page.list_after"),
        Name::new("library.topic.read_archived"),
        Name::new("library.topic.read"),
        READ_FACT,
        Name::new("library.card.sources"),
        Name::new("library.fact.about"),
        Name::new("library.who_writes"),
        Name::new("library.card.sources_of"),
        Name::new("library.card.from"),
    ];
    d.verbs = writes
        .iter()
        .cloned()
        .map(write)
        .chain(reads.iter().cloned().map(|name| VerbDecl::read(name, FORM, FORM)))
        .collect();
    // Shelf settings stay on the machine where they were set.
    d.keys = vec![
        KeyDecl::new(KEY_LOAN_DAYS, Value::Int(LOAN_DAYS_DEFAULT), Value::Int(0), CompareRule::NotComparable)
            .at(&[PlaceKind::Vault, PlaceKind::Row, PlaceKind::PersonAtRow])
            .rows_of(&[kinds::SHELF])
            .sync(Sync::Install),
        core_pack_api::decls::setting::import_settles_key(KEY_IMPORT_SETTLES, &[kinds::PAGE]),
    ];
    d.words.error_words = vec![UNREADABLE];
    d.words.receipt_words = vec![SHELVED];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: writes.into_iter().chain(reads).collect() }];
    d
}

pub(super) fn body_of(declaration: Declaration) -> Example {
    Example(declaration, call)
}

pub(super) fn body() -> Example {
    body_of(declaration())
}

/// The key of a page's card: the page's stored id, then a part.
pub fn card_key(page: Id) -> RowKey {
    RowKey::new(kinds::CARD, [page.to_stored().as_slice(), b"/card"].concat())
}

/// A view of the body's own making: the view it was handed, and one row more at a key of its choosing.
struct MadeUp<'a>(&'a dyn View, RowKey, Row);

impl View for MadeUp<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if *key == self.1 {
            Some(self.2.clone())
        } else {
            self.0.get(key)
        }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

/// A view of the body's own making that also "gives" a page at `page`'s key.
fn made_up<'a>(cx: &ActContext, view: &'a dyn View, page: Id) -> MadeUp<'a> {
    let stamp = Stamp { who: cx.actor.id, when: cx.at, basis: cx.act, machine: cx.act };
    let fake = RecordBody {
        text: "a page of the body's own making".into(),
        fields: Default::default(),
        writer: Writer { id: cx.actor.id, class: WriterClass::Human },
        source: Source::UserStated,
        level: level::PRIVATE,
        occurred: None,
    };
    MadeUp(
        view,
        record_key(RecordId(page)),
        Row::new(kinds::PAGE, cx.place, stamp, postcard::to_allocvec(&fake).expect("plain data")),
    )
}

fn call(act: Act<'_>) -> Result<Answer, Refusal> {
    let Act { name, cx, view, core, .. } = act;
    let memory = core.memory();
    let writer = act.writer();
    let output = if name == &verbs::ADD_PAGE {
        let page: PageArgs = act.args(UNREADABLE)?;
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
        let (RecordId(id), batch) = memory.put_record(view, act.kind(&kinds::PAGE), &writer, new)?;
        answer(&id, batch)
    } else if name == &verbs::MAKE_CARD {
        let card: CardArgs = act.args(UNREADABLE)?;
        let key = card
            .filed_under
            .map_or(card_key(card.page), |key| RowKey::new(kinds::CARD, key));
        let draft = Draft::of(key.clone(), kinds::CARD, cx.place, &Card { note: card.note });
        let made_up = made_up(cx, view, card.page);
        let handed: &dyn View = if card.made_up_view { &made_up } else { view };
        let batch =
            memory.put_table_row(handed, act.kind(&kinds::CARD), &writer, draft, &[record_key(RecordId(card.page))])?;
        // Large bytes are staged through the contract and bound to a row this batch puts: they go when the row goes.
        let batch = if card.scan.is_empty() {
            batch
        } else {
            batch.use_blob(key, core.stage_blob(&card.scan)?)
        };
        answer(&(), batch)
    } else if name == &verbs::PUT_SHELF || name == &verbs::BARE_CARD {
        let bare: BareArgs = act.args(UNREADABLE)?;
        let table = if name == &verbs::PUT_SHELF {
            kinds::SHELF
        } else {
            kinds::CARD
        };
        let draft = Draft::of(RowKey::new(table.clone(), bare.key), table, cx.place, &Card { note: bare.note });
        answer(&(), Batch::new().put(draft))
    } else if name == &verbs::PUT_TOPIC {
        let topic: TopicArgs = act.args(UNREADABLE)?;
        let new = NewEntity {
            origin: format!("topic/{}", topic.name).into_bytes(),
            place: cx.place,
            label: topic.name,
            fields: Default::default(),
            level: level::PRIVATE,
            document: Some(topic.text),
            source: Source::UserStated,
            written_from: vec![record_key(RecordId(topic.page))],
        };
        let made_up = made_up(cx, view, topic.page);
        let handed: &dyn View = if topic.made_up_view { &made_up } else { view };
        let (EntityId(id), batch) = memory.put_entity(handed, act.kind(&kinds::TOPIC), &writer, new)?;
        answer(&id, batch)
    } else if name == &verbs::STATE_FACT || name == &verbs::IMPORT_FACT {
        let fact: FactArgs = act.args(UNREADABLE)?;
        let new = NewClaim {
            subject: EntityId(fact.topic),
            predicate: Name::new("library.says"),
            value: fact.value,
            holds: Window::ALWAYS,
            place: cx.place,
            source: if name == &verbs::IMPORT_FACT {
                Source::Imported
            } else {
                Source::UserStated
            },
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: vec![record_key(RecordId(fact.page))],
            origin: cx.act.to_stored().to_vec(),
        };
        let (claim, batch) = memory.state_claim(view, act.kind(&kinds::FACT), &writer, new)?;
        answer(&claim.0, batch)
    } else if name == &verbs::READ_FACT {
        let (topic, fact): (Id, Id) = act.args(UNREADABLE)?;
        let claim = memory
            .read_row(view, &claim_key(EntityId(topic), ClaimId(fact)))
            .and_then(|row| row.read::<ClaimBody>());
        answer(
            &claim.map(|claim| {
                (claim.predicate.as_str().to_string(), claim.value, claim.belief == BeliefState::Believed)
            }),
            Batch::new(),
        )
    } else if name == &verbs::LOAN_DAYS || name == &verbs::LOAN_DAYS_OF_PERSON {
        let (shelf, person) = if name == &verbs::LOAN_DAYS {
            (act.args::<Vec<u8>>(UNREADABLE)?, None)
        } else {
            let (shelf, person): (Vec<u8>, Id) = act.args(UNREADABLE)?;
            (shelf, Some(person))
        };
        let days = core.setting_at_row(&KEY_LOAN_DAYS, &kinds::SHELF, &RowKey::new(kinds::SHELF, shelf), person)?;
        answer(&days.as_int().unwrap_or(LOAN_DAYS_DEFAULT), Batch::new())
    } else {
        panic!("unexpected library call: {name}")
    };
    Ok(output)
}
