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
    Overrides, RelayBriefView, RelayEvidence, RelayKind, RelaySource, Status,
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

proptest! {}
