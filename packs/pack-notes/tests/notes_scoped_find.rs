//! A cut uses the word walk; the uncut answer uses the original narrowed search.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Place};
use pack_notes::forms::{CreateArgs, Created, FindArgs, NoteFound, Overrides};
use pack_notes::note_kinds::Level;
use pack_notes::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, refused};

fn id(label: &str) -> Id {
    Id::of(Purpose::new("notes.scoped_find"), &[label.as_bytes()])
}

fn create(v: &mut Vault, by: LetIn, at: Place, kind: &str, text: &str) -> Id {
    let args = CreateArgs {
        kind: kind.into(),
        title: "orchard".into(),
        text: text.into(),
        tags: vec![],
        about: vec![],
        overrides: Overrides {
            level: match kind {
                "research" => Some(Level::ExplicitOnly),
                "diary" => Some(Level::WriterOnly),
                _ => None,
            },
            ..Overrides::default()
        },
        source: Source::UserStated,
        written_from: vec![],
        origin: None,
    };
    let created: Created = v.done_by(Some(by.key), verbs::CREATE, &args, at);
    created.note
}

fn ask(kind: Option<&str>, count: Option<u32>) -> FindArgs {
    FindArgs {
        words: "orchard plum".into(),
        kind: kind.map(str::to_owned),
        count,
    }
}

fn compare(v: &mut Vault, reader: LetIn, at: Place, kind: Option<&str>) -> Vec<(Id, u32)> {
    let mut find = |count| {
        let hits: Vec<NoteFound> = v.done_by(Some(reader.key), verbs::FIND, &ask(kind, count), at);
        hits.into_iter()
            .map(|h| (h.note.note, h.score.to_bits()))
            .collect::<Vec<_>>()
    };
    let all = find(None);
    for count in [0, 1, 2, 20] {
        assert_eq!(find(Some(count)), all[..all.len().min(count as usize)]);
    }
    all
}

#[test]
fn a_place_limits_the_answer_but_all_granted_places_contribute_to_the_score() {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v.never_ask_for_reversible_work();
    let a = Place::whole_world(id("a"));
    let nested = Place {
        facet: Axis::One(id("nested")),
        ..a
    };
    let b = Place::whole_world(id("b"));
    let lee = v.let_in("Lee", Some(a));
    let kai = v.let_in("Kai", Some(nested));
    let bo = v.let_in("Bo", Some(b));
    let root = create(&mut v, lee, a, "observation", "pear");
    let inside = create(&mut v, lee, nested, "observation", "plum");
    let named = create(&mut v, lee, nested, "research", "plum");
    let private = create(&mut v, lee, nested, "diary", "plum");
    let before = compare(&mut v, lee, a, None);
    assert_eq!(before.len(), 3);
    assert!(before.contains(&(private, 1.0f32.to_bits())));
    assert!(before.iter().any(|h| h.0 == root));
    assert!(before.iter().any(|h| h.0 == inside));
    let other = create(&mut v, bo, b, "observation", "plum plum");
    assert_eq!(compare(&mut v, lee, a, None), before);
    let partial = compare(&mut v, kai, nested, None);
    assert_eq!(partial.len(), 1);
    assert_eq!(partial[0].0, inside);
    let explicit = compare(&mut v, kai, nested, Some("research"));
    assert_eq!(explicit.len(), 1);
    assert_eq!(explicit[0].0, named);
    let mut refusal = |count| refused(v.call_as(&lee.key, verbs::FIND, &ask(None, count), b)).word;
    assert_eq!(refusal(Some(1)), refusal(None));
    v.give(
        Holder::person(lee.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(b),
    );
    let both = compare(&mut v, lee, a, None);
    assert_ne!(both, before);
    assert_eq!(both.len(), 3);
    assert!(!both.iter().any(|h| h.0 == other));
    let foreign = compare(&mut v, lee, b, None);
    assert_eq!(foreign.len(), 1);
    assert_eq!(foreign[0].0, other);
}
