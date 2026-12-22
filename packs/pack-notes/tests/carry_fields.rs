//! What the two views tell a note's own author beside it (`CarryFields`) and tell nobody else: in a rooted vault, and
//! as bytes beside the views' older answers and older readers.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::document::Version;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::{
    BriefView, CarryFields, CreateArgs, Created, KindArgs, KindNamed, NoteNamed, NoteSeen,
    NoteState, Overrides, RelayBriefView, RelayEvidence, RelayKind, RelaySource, Status,
};
use pack_notes::note_kinds::{Extraction, KindDefaults, Level, Retention};
use pack_notes::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("notes.carry_fields");

/// What the kind `memo` gives here: no value a kind without a registration would give.
const MEMO: KindDefaults = KindDefaults {
    extraction: Extraction::AfterSeal,
    level: Level::Relationship,
    retention: Retention::ArchiveAfterDays,
    archive_after_days: Some(30),
};

fn an_id(of: &str) -> Id {
    Id::of(TEST, &[of.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(an_id("home"))
}

fn key(note: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, note)
}

fn level(level: Level) -> Overrides {
    Overrides {
        level: Some(level),
        ..Overrides::default()
    }
}

/// A vault with the kind `memo`, and two members of the place.
fn vault() -> (Vault, LetIn, LetIn) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let memo = KindArgs {
        kind: "memo".into(),
        name: "Memo".into(),
        extraction: MEMO.extraction,
        level: MEMO.level,
        retention: MEMO.retention,
        archive_after_days: MEMO.archive_after_days,
    };
    let _: KindNamed = vault.owner(verbs::KIND_REGISTER, &memo, home());
    let bea = vault.let_in("Bea", Some(home()));
    let cal = vault.let_in("Cal", Some(home()));
    (vault, bea, cal)
}

fn memo(vault: &mut Vault, who: &LetIn, overrides: Overrides, from: &[Id]) -> Id {
    let args = CreateArgs {
        kind: "memo".into(),
        title: "The count".into(),
        text: "twelve crates of quince in the north shed".into(),
        tags: vec!["shed".into()],
        about: Vec::new(),
        overrides,
        source: Source::UserStated,
        written_from: from.iter().copied().map(key).collect(),
        origin: None,
    };
    let created: Created = vault.done_by(Some(who.key), verbs::CREATE, &args, home());
    created.note
}

/// The view as the Owner (`None`) or a member is given it.
fn view(vault: &mut Vault, who: Option<&LetIn>, verb: Name, note: Id) -> RelayBriefView {
    match who {
        Some(who) => vault.done_by(Some(who.key), verb, &NoteNamed { note }, home()),
        None => vault.owner(verb, &NoteNamed { note }, home()),
    }
}

/// A private or an explicit level is the note's own and is told apart from its kind's, so whoever carries the note
/// neither takes it for the kind's default nor loses it. The Owner and another member read the same note without it.
#[test]
fn a_notes_author_alone_is_told_its_own_overrides_apart_from_what_its_kind_gives() {
    let (mut vault, bea, cal) = vault();
    let source = memo(&mut vault, &bea, Overrides::default(), &[]);
    let aside = memo(&mut vault, &bea, level(Level::ExplicitOnly), &[source]);
    let private = memo(&mut vault, &bea, level(Level::WriterOnly), &[]);

    let told = view(&mut vault, Some(&bea), verbs::BRIEF_VIEW, aside);
    let carry = CarryFields {
        overrides: level(Level::ExplicitOnly),
        kind_defaults: MEMO,
        in_force: KindDefaults {
            level: Level::ExplicitOnly,
            ..MEMO
        },
        written_from: vec![key(source)],
        not_shown: 0,
        sealed: false,
    };
    assert_eq!(told.carry, Some(carry));
    for other in [None, Some(&cal)] {
        let seen = view(&mut vault, other, verbs::BRIEF_VIEW, aside);
        assert_eq!(seen.carry, None, "no other reader is told the overrides");
        assert_eq!(seen.view, told.view, "and all of them read one note");
    }

    let hers = view(&mut vault, Some(&bea), verbs::BRIEF_VIEW, private);
    let hers = hers.carry.expect("the author is told");
    assert_eq!(hers.overrides, level(Level::WriterOnly));
    assert_eq!(
        (hers.in_force.level, hers.kind_defaults),
        (Level::WriterOnly, MEMO),
        "a private note is private by itself, in a kind that is not"
    );
}

/// The one read of an archived note tells its author the same. Its seal, which its status no longer says, is told, and
/// the rows it was written from, which Memory does not name there, are counted: it never reads as a note with none.
#[test]
fn an_archived_notes_author_is_told_its_overrides_its_seal_and_that_it_had_sources() {
    let (mut vault, bea, _) = vault();
    let source = memo(&mut vault, &bea, Overrides::default(), &[]);
    let note = memo(&mut vault, &bea, level(Level::ExplicitOnly), &[source]);
    for verb in [verbs::SEAL, verbs::ARCHIVE] {
        let _: NoteState = vault.done_by(Some(bea.key), verb, &NoteNamed { note }, home());
    }

    let told = view(&mut vault, Some(&bea), verbs::ARCHIVED_VIEW, note);
    assert_eq!(told.view.note.status, Status::Archived);
    let carry = told.carry.expect("the author is told");
    assert_eq!(carry.overrides, level(Level::ExplicitOnly));
    assert_eq!(carry.kind_defaults, MEMO);
    assert!(carry.sealed);
    assert_eq!((carry.written_from, carry.not_shown), (Vec::new(), 1));

    let seen = view(&mut vault, None, verbs::ARCHIVED_VIEW, note);
    assert_eq!(seen.carry, None, "the Owner is not its author");
}

prop_compose! {
    fn a_view()(
        text in ".{0,40}",
        tags in proptest::collection::vec("[a-z]{0,8}", 0..3),
        at in any::<u32>(),
        versioned in any::<bool>(),
    ) -> BriefView {
        let version = versioned.then(|| Version { heads: Vec::new() });
        BriefView {
            note: NoteSeen {
                note: an_id("note"),
                kind: "memo".into(),
                title: text.clone(),
                tags,
                about: Vec::new(),
                status: Status::Active,
                written: Moment(at.into()),
                writer: an_id("writer"),
                edited: Moment(at.into()),
                editor: an_id("writer"),
                version: version.clone(),
                pin: None,
                key: key(an_id("note")),
            },
            text,
            version,
            citations: Vec::new(),
        }
    }
}

prop_compose! {
    fn a_relay()(route in ".{0,20}", at in any::<u32>()) -> RelayEvidence {
        RelayEvidence {
            kind: RelayKind::Stop,
            actor: an_id("actor"),
            owner: an_id("owner"),
            binding: an_id("binding"),
            grant: an_id("grant"),
            call: an_id("call"),
            source: RelaySource {
                id: route.clone(),
                route,
                at: Moment(at.into()),
            },
        }
    }
}

prop_compose! {
    fn some_carry()(
        private in any::<bool>(),
        days in proptest::option::of(1..900_u32),
        sources in 0..3_usize,
        not_shown in any::<u32>(),
        sealed in any::<bool>(),
    ) -> CarryFields {
        let in_force = KindDefaults {
            level: if private { Level::WriterOnly } else { MEMO.level },
            ..MEMO
        };
        CarryFields {
            overrides: Overrides {
                level: private.then_some(Level::WriterOnly),
                retention: days.map(|_| Retention::ArchiveAfterDays),
                archive_after_days: days,
                extraction: None,
            },
            kind_defaults: MEMO,
            in_force,
            written_from: vec![key(an_id("source")); sources],
            not_shown,
            sealed,
        }
    }
}

proptest! {
    /// The form's law: every answer reads back as it was told; an answer made before a field was added reads as one
    /// without it; a reader made before takes the view it knows and leaves the rest; and an answer that says nothing
    /// new has the very bytes it had.
    #[test]
    fn a_field_after_the_view_changes_no_older_answer_and_no_older_reader(
        view in a_view(),
        relay in proptest::option::of(a_relay()),
        carry in proptest::option::of(some_carry()),
    ) {
        let told = |relay: &Option<RelayEvidence>, carry: &Option<CarryFields>| RelayBriefView {
            view: view.clone(),
            relay: relay.clone(),
            carry: carry.clone(),
        };
        let bytes = postcard::to_allocvec(&told(&relay, &carry)).expect("plain data");
        let read = postcard::from_bytes::<RelayBriefView>(&bytes).expect("it reads back");
        prop_assert_eq!(read, told(&relay, &carry));
        let by_an_older_reader = postcard::from_bytes::<BriefView>(&bytes).expect("a prefix");
        prop_assert_eq!(&by_an_older_reader, &view);

        let before = match &relay {
            None => postcard::to_allocvec(&view).expect("plain data"),
            Some(_) => postcard::to_allocvec(&(&view, &relay)).expect("plain data"),
        };
        let older = postcard::from_bytes::<RelayBriefView>(&before).expect("an older answer reads");
        prop_assert_eq!(older, told(&relay, &None));
        if carry.is_none() {
            prop_assert_eq!(bytes, before);
        }
    }
}
