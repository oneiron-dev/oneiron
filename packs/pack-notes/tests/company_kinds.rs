//! One kind's name in two companies of one world (row company-local-note-kinds). A company's home is a project of
//! the vault: each keeps its own registration, and a listed note has the defaults of its own place, wherever the
//! list is asked. Both companies are born as the Owner starts one, by a card and a signed birth.

use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::{
    CreateArgs, Created, EditArgs, Edited, KindArgs, KindNamed, KindSeen, ListArgs, ListOrder,
    NoteSeen, Nothing, Overrides,
};
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, refused};

/// The kind both companies register: no shipped kind has this name.
const BRIEF: &str = "brief";

/// The vault's root: the whole of its own world, around every company.
fn root() -> Place {
    core_vault::log::log_place()
}

/// A rooted vault with the notes pack in force and two companies side by side in the root's world.
fn two_companies() -> (Vault, Place, Place) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    let acme = vault.start_project("Acme", root().world);
    let birch = vault.start_project("Birch", root().world);
    assert_eq!(acme.world, birch.world, "the two share one world");
    assert_ne!(acme.project, birch.project, "each is a project of its own");
    (vault, acme, birch)
}

fn brief(level: Level) -> KindArgs {
    KindArgs {
        kind: BRIEF.into(),
        name: "Brief".into(),
        extraction: Extraction::AfterSeal,
        level,
        retention: Retention::Durable,
        archive_after_days: None,
    }
}

/// The Owner registers the kind at a place.
fn register(vault: &mut Vault, level: Level, at: Place) {
    let named: KindNamed = vault.owner(verbs::KIND_REGISTER, &brief(level), at);
    assert_eq!(named.kind, BRIEF);
}

/// The kind's level as `notes.kind.list` gives it at a place, to the Owner (`None`) or a lead. `None`: not listed.
fn level_at(vault: &mut Vault, who: Option<&LetIn>, at: Place) -> Option<Level> {
    let who = who.map(|who| who.key);
    let kinds: Vec<KindSeen> = vault.done_by(who, verbs::KIND_LIST, &Nothing {}, at);
    let mut named = kinds.into_iter().filter(|kind| kind.kind == BRIEF);
    let level = named.next().map(|kind| kind.level);
    assert_eq!(named.count(), 0, "one name is listed once");
    level
}

fn a_brief(who: Option<&LetIn>, title: &str) -> CreateArgs {
    CreateArgs {
        kind: BRIEF.into(),
        title: title.into(),
        text: format!("{title}: the beds are watered at dawn"),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        // What an agent writes is a model's output: Memory refuses it under a person's label.
        source: who.map_or(Source::UserStated, |_| Source::Generated),
        written_from: Vec::new(),
        origin: None,
    }
}

/// The Owner (`None`) or a lead writes a note of the kind at a place: its id. A lead is an agent: the Gate holds
/// what it writes for the Owner's confirm, and the note stands in its own list once it lands.
fn write(vault: &mut Vault, who: Option<&LetIn>, title: &str, at: Place) -> Id {
    let note = a_brief(who, title);
    let Some(lead) = who else {
        let made: Created = vault.owner(verbs::CREATE, &note, at);
        return made.note;
    };
    let held = vault.call_as(&lead.key, verbs::CREATE, &note, at);
    assert!(matches!(held, CallAnswer::Held { .. }), "{held:?}");
    let (_, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    let ask = ListArgs::default();
    let seen: Vec<NoteSeen> = vault.done_by(Some(lead.key), verbs::LIST, &ask, at);
    let landed = seen.into_iter().find(|note| note.title == title);
    landed.expect("the lead's note landed").note
}

/// `notes.list` asked plainly: any kind, any tag, at most `count`, in `order`.
fn listed_in(
    vault: &mut Vault,
    who: Option<&LetIn>,
    at: Place,
    count: Option<u32>,
    order: Option<ListOrder>,
) -> Vec<Id> {
    let ask = ListArgs {
        count,
        order,
        ..ListArgs::default()
    };
    let seen: Vec<NoteSeen> = vault.done_by(who.map(|who| who.key), verbs::LIST, &ask, at);
    seen.into_iter().map(|note| note.note).collect()
}

/// The same in the order a list has when none is named: the newest first.
fn listed(vault: &mut Vault, who: Option<&LetIn>, at: Place, count: Option<u32>) -> Vec<Id> {
    listed_in(vault, who, at, count, None)
}

/// The key of the one row the kind is registered in at exactly this place, from the rows as they are stored.
fn row_at(vault: &mut Vault, at: Place) -> RowKey {
    let rows = vault.stored_rows().into_iter();
    let keys: Vec<RowKey> = rows
        .filter(|(key, row)| key.table == kinds::KIND && row.place == at)
        .map(|(key, _)| key)
        .collect();
    vault.reopen();
    let [key] = keys.as_slice() else {
        panic!("one registration stands at the place: {keys:?}")
    };
    key.clone()
}

/// The Owner sets the kind's level at the row of one registration.
fn set_level_at_row(vault: &mut Vault, level: &str, at: Place) {
    let slot = RowSlot {
        key: keys::KIND_LEVEL,
        kind: kinds::KIND,
        row: row_at(vault, at),
        person: None,
    };
    let value = Value::Text(level.into());
    let set = vault.owner_answer(SET_AT_ROW, &RowSlotValue { at: slot, value }, at);
    done(set, &SET_AT_ROW);
}

/// The acceptance case: one name, two visibility defaults, a note in each, three lists.
#[test]
fn two_companies_keep_their_own_defaults_of_one_kind_and_the_owners_bounded_list_has_both_his_notes()
 {
    let (mut vault, acme, birch) = two_companies();
    register(&mut vault, Level::Vault, acme);
    register(&mut vault, Level::WriterOnly, birch);
    let at_acme = write(&mut vault, None, "Acme plan", acme);
    let at_birch = write(&mut vault, None, "Birch plan", birch);

    assert_eq!(level_at(&mut vault, None, acme), Some(Level::Vault));
    assert_eq!(level_at(&mut vault, None, birch), Some(Level::WriterOnly));
    for count in [None, Some(1), Some(8)] {
        assert_eq!(listed(&mut vault, None, acme, count), [at_acme]);
        assert_eq!(listed(&mut vault, None, birch, count), [at_birch]);
    }
    for count in [None, Some(2), Some(8)] {
        let both = listed(&mut vault, None, root(), count);
        assert_eq!(
            both,
            [at_birch, at_acme],
            "the Owner's list, count {count:?}"
        );
    }
    let first = listed(&mut vault, None, root(), Some(1));
    assert_eq!(first, [at_birch], "the page is cut after the newest");
}

/// The same defaults in both: the second registration still writes a row its own lead is shown.
#[test]
fn a_second_company_registers_the_same_defaults_and_its_own_narrowly_granted_lead_writes_the_kind()
{
    let (mut vault, acme, birch) = two_companies();
    register(&mut vault, Level::Vault, acme);
    // A person let in at Birch alone, who may register there: the sibling's row is not shown to them, and it does
    // not stand in their way.
    let bea = vault.let_in("Bea", Some(birch));
    let (holder, reach) = (Holder::person(bea.person), Reach::At(birch));
    vault.give(holder, None, &[verbs::KIND_REGISTER], reach);
    assert_eq!(level_at(&mut vault, Some(&bea), birch), None);
    let same = brief(Level::Vault);
    let _: KindNamed = vault.done_by(Some(bea.key), verbs::KIND_REGISTER, &same, birch);
    // Asked again it writes nothing, by whoever asks; with other defaults it is refused, there as in one company.
    register(&mut vault, Level::Vault, birch);
    let other = brief(Level::WriterOnly);
    let again = refused(vault.owner_answer(verbs::KIND_REGISTER, &other, birch));
    assert_eq!(again.word, words::REFUSED_BY_RULE, "{again}");
    assert_ne!(row_at(&mut vault, acme), row_at(&mut vault, birch));

    let ada = vault.let_in_agent("Ada", Some(acme));
    let bob = vault.let_in_agent("Bob", Some(birch));
    let hers = write(&mut vault, Some(&ada), "Acme plan", acme);
    let his = write(&mut vault, Some(&bob), "Birch plan", birch);
    assert_eq!(listed(&mut vault, Some(&ada), acme, Some(8)), [hers]);
    assert_eq!(listed(&mut vault, Some(&bob), birch, Some(8)), [his]);
    // The name they share lets neither read the other's place.
    for (who, away) in [(&ada, birch), (&bob, acme)] {
        refused(vault.call_as(&who.key, verbs::KIND_LIST, &Nothing {}, away));
        refused(vault.call_as(&who.key, verbs::LIST, &ListArgs::default(), away));
        refused(vault.call_as(&who.key, verbs::CREATE, &a_brief(Some(who), "Away"), away));
    }
}

/// A sibling's registration is nobody else's; the root's own, keyed as it always was, is everybody's until a company
/// makes its own.
#[test]
fn a_registration_at_the_root_keeps_its_key_and_stands_for_a_company_that_made_none() {
    let (mut vault, acme, birch) = two_companies();
    register(&mut vault, Level::WriterOnly, acme);
    for away in [birch, root()] {
        assert_eq!(level_at(&mut vault, None, away), None, "Acme's alone");
        let unknown = refused(vault.owner_answer(verbs::CREATE, &a_brief(None, "Plan"), away));
        assert_eq!(unknown.word, words::KIND_UNKNOWN, "{unknown}");
    }

    register(&mut vault, Level::Vault, root());
    let key = row_at(&mut vault, root());
    assert_eq!(key, RowKey::new(kinds::KIND, BRIEF.as_bytes().to_vec()));
    assert_eq!(level_at(&mut vault, None, root()), Some(Level::Vault));
    assert_eq!(level_at(&mut vault, None, birch), Some(Level::Vault));
    assert_eq!(level_at(&mut vault, None, acme), Some(Level::WriterOnly));
    let at_root = write(&mut vault, None, "House plan", root());
    let at_birch = write(&mut vault, None, "Birch plan", birch);

    // A Setting at the root's row reaches the company that leans on it, and not the one with its own.
    set_level_at_row(&mut vault, "explicit_only", root());
    assert_eq!(level_at(&mut vault, None, birch), Some(Level::ExplicitOnly));
    assert_eq!(level_at(&mut vault, None, acme), Some(Level::WriterOnly));
    assert_eq!(listed(&mut vault, None, root(), Some(8)), [] as [Id; 0]);

    // Birch registers its own: its notes are read by it at once, and the root's stay as they were.
    register(&mut vault, Level::Relationship, birch);
    assert_eq!(level_at(&mut vault, None, birch), Some(Level::Relationship));
    assert_eq!(
        level_at(&mut vault, None, root()),
        Some(Level::ExplicitOnly)
    );
    assert_eq!(listed(&mut vault, None, birch, Some(8)), [at_birch]);
    assert_eq!(listed(&mut vault, None, root(), Some(8)), [at_birch]);
    let named = ListArgs {
        kind: Some(BRIEF.into()),
        count: Some(8),
        ..ListArgs::default()
    };
    let by_name: Vec<NoteSeen> = vault.owner(verbs::LIST, &named, root());
    let ids: Vec<Id> = by_name.iter().map(|note| note.note).collect();
    assert_eq!(ids, [at_birch, at_root], "a list that names the kind");
}

/// Birch's lead writes for himself alone, by a Setting at Birch's own row made after the notes were born (the core
/// keeps a note BORN private; here the pack's own answer is what is read). Acme's level is another.
#[test]
fn the_owners_page_leaves_out_what_a_second_lead_keeps_for_himself_and_is_filled_from_older_notes()
{
    let (mut vault, acme, birch) = two_companies();
    register(&mut vault, Level::Vault, acme);
    register(&mut vault, Level::Vault, birch);
    let ada = vault.let_in_agent("Ada", Some(acme));
    let bob = vault.let_in_agent("Bob", Some(birch));
    let cal = vault.let_in_agent("Cal", Some(birch));
    vault.seat_on_project(acme, ada.person);
    vault.seat_on_project(birch, bob.person);
    vault.seat_on_project(birch, cal.person);

    let owners = write(&mut vault, None, "The Owner's at Birch", birch);
    let first = write(&mut vault, Some(&ada), "Acme one", acme);
    let second = write(&mut vault, Some(&ada), "Acme two", acme);
    let mut his: Vec<Id> = Vec::new();
    for title in ["Birch one", "Birch two", "Birch three"] {
        his.insert(0, write(&mut vault, Some(&bob), title, birch));
    }
    let all: Vec<Id> = his.iter().copied().chain([second, first, owners]).collect();
    assert_eq!(listed(&mut vault, None, root(), Some(8)), all);

    set_level_at_row(&mut vault, "writer_only", birch);
    for order in [ListOrder::Written, ListOrder::Edited] {
        for (count, page) in [
            (None, vec![second, first, owners]),
            (Some(1), vec![second]),
            (Some(2), vec![second, first]),
            (Some(8), vec![second, first, owners]),
        ] {
            let seen = listed_in(&mut vault, None, root(), count, Some(order));
            assert_eq!(seen, page, "the Owner's page of {count:?}, {order:?}");
        }
    }
    assert_eq!(listed(&mut vault, None, birch, Some(8)), [owners]);
    assert_eq!(listed(&mut vault, Some(&bob), birch, Some(8)), his);
    assert_eq!(
        listed(&mut vault, Some(&cal), birch, Some(8)),
        [] as [Id; 0]
    );
    let hers = listed(&mut vault, Some(&ada), acme, Some(8));
    assert_eq!(hers, [second, first]);
}

/// Archiving is one company's act, and its archived kind is not answered from the root's registration either.
#[test]
fn an_archived_kind_takes_no_new_note_in_its_own_company_alone_and_comes_back_with_new_defaults() {
    let (mut vault, acme, birch) = two_companies();
    register(&mut vault, Level::Relationship, root());
    register(&mut vault, Level::Vault, acme);
    register(&mut vault, Level::Vault, birch);
    let before = write(&mut vault, None, "Acme plan", acme);
    let kind = KindNamed { kind: BRIEF.into() };
    let _: KindNamed = vault.owner(verbs::KIND_ARCHIVE, &kind, acme);

    assert_eq!(level_at(&mut vault, None, acme), None);
    let unknown = refused(vault.owner_answer(verbs::CREATE, &a_brief(None, "Late"), acme));
    assert_eq!(unknown.word, words::KIND_UNKNOWN, "{unknown}");
    assert_eq!(level_at(&mut vault, None, birch), Some(Level::Vault));
    let at_birch = write(&mut vault, None, "Birch plan", birch);
    assert_eq!(
        level_at(&mut vault, None, root()),
        Some(Level::Relationship)
    );

    let key = row_at(&mut vault, acme);
    register(&mut vault, Level::WriterOnly, acme);
    assert_eq!(
        row_at(&mut vault, acme),
        key,
        "taken back in at its own row"
    );
    assert_eq!(level_at(&mut vault, None, acme), Some(Level::WriterOnly));
    let after = write(&mut vault, None, "Acme again", acme);
    let page = listed(&mut vault, None, root(), Some(8));
    assert_eq!(page, [after, at_birch, before]);
}

/// The newest edit comes first across the companies, and the cut falls after it.
#[test]
fn the_owners_list_by_edit_orders_the_notes_of_both_companies_together() {
    let (mut vault, acme, birch) = two_companies();
    register(&mut vault, Level::Vault, acme);
    register(&mut vault, Level::WriterOnly, birch);
    let at_acme = write(&mut vault, None, "Acme plan", acme);
    let at_birch = write(&mut vault, None, "Birch plan", birch);
    let anew = EditArgs {
        note: at_acme,
        text: "the beds are watered at dusk".into(),
    };
    let _: Edited = vault.owner(verbs::EDIT, &anew, acme);

    let (written, edited) = (Some(ListOrder::Written), Some(ListOrder::Edited));
    for (order, all) in [
        (written, [at_birch, at_acme]),
        (edited, [at_acme, at_birch]),
    ] {
        for (count, page) in [(None, &all[..]), (Some(1), &all[..1]), (Some(2), &all[..])] {
            let seen = listed_in(&mut vault, None, root(), count, order);
            assert_eq!(seen, page, "{order:?}, at most {count:?}");
        }
    }
}
