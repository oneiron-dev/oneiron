//! Compatibility with earlier person rows and postcard calls through the public People API.

use core_base::fingerprint::{Id, Purpose};
use core_people::acts::PutOutHow;
use core_people::person::*;
use core_people::{PeoplePart, PersonId, PersonKind, Standing, words};
use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY, entity_draft, read_entity};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp};
use core_secret::Keystore;
use core_store::{Snapshot, Store};

fn id(name: &[u8]) -> Id {
    Id::of(Purpose::new("test.people"), &[name])
}

fn place() -> Place {
    Place::whole_world(id(b"world"))
}

fn roster() -> impl FnMut(Batch) -> Snapshot {
    let (store, mut write) = Store::open_in_memory();
    let mut stamp = Stamp { who: id(b"writer"), when: Moment(0), basis: id(b"basis"), machine: id(b"here") };
    move |batch| {
        stamp.when.0 += 1;
        write.apply(Change::from_batch(batch, &stamp)).unwrap();
        store.snapshot()
    }
}

fn store_row(person: PersonId, body: &EntityBody) -> Batch {
    Batch::new().put(entity_draft(EntityId(person.0), place(), body))
}

#[test]
fn name_face_and_standing_updates_preserve_the_key_aliases_and_unknown_fields() {
    let mut commit = roster();
    let mut keys = Keystore::in_memory();
    let handle = keys.generate();
    let key = keys.public(&handle).unwrap();
    let p = PersonId::of(&[b"agent"]);
    let owner = PersonId::of(&[b"owner"]);
    let legacy = EntityBody::new(KIND_PERSON, "Pip")
        .with("kind", "agent")
        .with("standing", "in")
        .with("key", core_base::hex::encode(&key.to_stored()))
        .with("face", "42")
        .with("custom", "kept");
    let first = first_person(owner, PersonKind::Human, "Orla", place());
    let mut view = commit(first.and(store_row(p, &legacy)));
    let part = part_from_rows(&view);
    assert_eq!(part.person_of_key(&key), Some(p));
    assert_eq!(read_person(&view, &p).unwrap().face, Some(42));
    assert_eq!(read_face(&view, &p), Some(Face::Number(42)));
    let verify = |view: &Snapshot, face: Option<Face>, number| {
        let (row, picture, aliases) = read_person_with_face_and_aliases(view, &p).unwrap();
        assert_eq!((picture, row.face), (face, number));
        assert_eq!(read_face(view, &p), face);
        assert_eq!(row.label, "Scout");
        assert_eq!(aliases, ["Pip"]);
        assert_eq!(part_from_rows(view).person_of_key(&key), Some(p));
        let (source, body) = read_entity(view, &EntityId(p.0)).unwrap();
        assert_eq!(source.place, place());
        assert_eq!(body.fields["custom"], "kept");
    };
    let elsewhere = Place::whole_world(id(b"other"));
    view = commit(rename(&view, &part, p, "Scout", elsewhere).unwrap());
    verify(&view, Some(Face::Number(42)), Some(42));
    view = commit(set_face(&view, &part, p, Some(12), place()).unwrap());
    verify(&view, Some(Face::Number(12)), Some(12));
    let movement = put_out(&view, &part, p, PutOutHow::Remove, place(), false).unwrap();
    view = commit(movement.batch);
    let out = part_from_rows(&view);
    assert!(!out.is_in(&p));
    assert_eq!(rename(&view, &out, p, "Out", place()).unwrap_err().word, words::PERSON_NOT_IN);
    view = commit(let_back_in(&view, &out, p, place(), false).unwrap().batch);
    verify(&view, Some(Face::Number(12)), Some(12));

    let file = id(b"avatar.png");
    let picture = Face::File { file, version: 3 };
    view = commit(set_person_face(&view, &part, p, Some(picture), place()).unwrap());
    let (_, body) = read_entity(&view, &EntityId(p.0)).unwrap();
    assert_eq!(body.fields["face"], format!("file:{}:3", file.to_hex()));
    for standing in [Standing::Out, Standing::In] {
        view = commit(set_standing_batch(&view, p, standing).unwrap());
        assert_eq!(read_person(&view, &p).unwrap().standing, standing);
        assert!(set_standing_batch(&view, p, standing).is_none());
        assert_eq!(read_face(&view, &p), Some(picture));
    }
    verify(&view, Some(picture), None);
    let bad = Some(Face::File { file, version: 0 });
    assert_eq!(set_person_face(&view, &part, p, bad, place()).unwrap_err().word, words::BAD_PAYLOAD);
    verify(&commit(set_person_face(&view, &part, p, None, place()).unwrap()), None, None);
    let malformed = commit(store_row(p, &legacy.with("face", "file:not-hex:1")));
    assert_eq!(read_person(&malformed, &p).unwrap().face, None);
    assert_eq!(read_face(&malformed, &p), None);
}

#[test]
fn current_names_and_aliases_resolve_only_to_distinct_people_in_the_vault() {
    let mut commit = roster();
    let a = PersonId::of(&[b"a"]);
    let b = PersonId::of(&[b"b"]);
    let first = first_person(a, PersonKind::Agent, "Shared", place());
    let row = EntityBody::new(KIND_PERSON, "Bravo").with("kind", "agent").with("standing", "in");
    let mut view = commit(first.and(store_row(b, &row)));
    let part = part_from_rows(&view);
    view = commit(rename(&view, &part, a, "Alpha", place()).unwrap());
    for name in ["Alpha", "Shared"] {
        assert_eq!(find_in_view(&view, &part, name), NameMatch::One(a));
    }
    assert_eq!(find_in_view(&view, &part, "Missing"), NameMatch::None);
    view = commit(rename(&view, &part, b, "Shared", place()).unwrap());
    let mut both = vec![a, b];
    both.sort();
    let shared = find_in_view(&view, &part, "Shared");
    assert_eq!(shared.candidates(), both);
    assert_eq!(shared.resolved(), None);
    assert_eq!(find_in_view(&view, &part, "Bravo"), NameMatch::One(b));
    let repeated = [(a, "Alpha".to_owned())];
    assert_eq!(find_in_pairs("Alpha", &repeated, &repeated), NameMatch::One(a));
    assert_eq!(find_in_pairs("Shared", &[(b, "Shared".into())], &[(a, "Shared".into())]), shared);
    view = commit(put_out(&view, &part, a, PutOutHow::Leave, place(), false).unwrap().batch);
    assert_eq!(find_in_view(&view, &part_from_rows(&view), "Shared"), NameMatch::One(b));
}

#[test]
fn former_spellings_and_manual_aliases_share_dense_numeric_slots() {
    let mut commit = roster();
    let p = PersonId::of(&[b"ariadne"]);
    let mut keys = Keystore::in_memory();
    let handle = keys.generate();
    let key = keys.public(&handle).unwrap();
    let legacy = EntityBody::new(KIND_PERSON, "Ariadne")
        .with("kind", "human")
        .with("standing", "in")
        .with("face", "7")
        .with("key", core_base::hex::encode(&key.to_stored()))
        .with("alias.0", "Ariadne")
        .with("alias.00", "unrelated");
    let mut view = commit(store_row(p, &legacy));
    let part = part_from_rows(&view);
    let edit = |view: &Snapshot, add: &[String], remove: &[String]| {
        edit_aliases(view, &part, p, add, remove, place())
    };
    let add = ["Ari".into(), "Ariadne".into(), "Ari".into()];
    view = commit(edit(&view, &add, &[]).unwrap());
    let row = read_person(&view, &p).unwrap();
    assert_eq!((row.label.as_str(), row.face), ("Ariadne", Some(7)));
    assert_eq!(read_aliases(&view, &p), ["Ari"]);
    view = commit(rename(&view, &part, p, "Ariadne II", place()).unwrap());
    assert_eq!(read_aliases(&view, &p), ["Ari", "Ariadne"]);
    view = commit(edit(&view, &["Naxos".into()], &["Ariadne".into(), "Absent".into()]).unwrap());
    assert_eq!(read_person(&view, &p).unwrap().label, "Ariadne II");
    assert_eq!(read_aliases(&view, &p), ["Ari", "Naxos"]);

    let mut names: Vec<_> = (0..12).map(|i| format!("nick-{i}")).collect();
    view = commit(edit(&view, &names, &[]).unwrap());
    assert_eq!(read_aliases(&view, &p).len(), 14);
    let (_, stored) = read_entity(&view, &EntityId(p.0)).unwrap();
    assert_eq!(stored.fields["alias.10"], "nick-8");
    names.splice(..0, ["Ari".into(), "Naxos".into()]);
    names.push("Ariadne II".into());
    for i in 1..=12 {
        let label = format!("name-{i}");
        view = commit(rename(&view, &part, p, &label, place()).unwrap());
        let (_, stored) = read_entity(&view, &EntityId(p.0)).unwrap();
        assert_eq!(stored.label, label);
        assert_eq!(stored.fields["alias.00"], "unrelated");
        for (index, alias) in names.iter().enumerate() {
            assert_eq!(&stored.fields[&format!("alias.{index}")], alias);
        }
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(read_aliases(&view, &p), sorted);
        names.push(label);
    }
    assert_eq!(part_from_rows(&view).person_of_key(&key), Some(p));
    assert_eq!(edit(&view, &[" ".into()], &[]).unwrap_err().word, words::BAD_PAYLOAD);
    assert_eq!(edit(&view, &add[..1], &add[..1]).unwrap_err().word, words::BAD_PAYLOAD);
    assert_eq!(rename(&view, &part, p, " ", place()).unwrap_err().word, words::BAD_PAYLOAD);
    view = commit(rename(&view, &part, p, "Ari", place()).unwrap());
    let previous = read_aliases(&view, &p);
    assert!(!previous.iter().any(|name| name == "Ari"));
    assert!(previous.iter().any(|name| name == "name-12"));
    let missing = edit_aliases(&view, &PeoplePart::default(), p, &add, &[], place());
    assert_eq!(missing.unwrap_err().word, words::PERSON_NOT_IN);
    let bad = Draft::new(RowKey::by_id(TABLE_ENTITY, p.0), KIND_PERSON, place(), vec![0xff]);
    assert!(read_aliases(&commit(Batch::new().put(bad)), &p).is_empty());
}

#[test]
fn set_face_args_postcard_matches_legacy_and_rejects_non_canonical() {
    let p = PersonId::of(&[b"pip"]);
    let file = id(b"pip.png");
    for face in [None, Some(0), Some(7), Some(42), Some(u32::MAX)] {
        let legacy = postcard::to_allocvec(&face).unwrap();
        let args = SetFaceArgs { person: None, face: face.map(Face::Number) };
        assert_eq!(postcard::to_allocvec(&args).unwrap(), legacy);
        assert_eq!(postcard::from_bytes::<SetFaceArgs>(&legacy).unwrap(), args);
    }
    for (person, face) in [
        (None, Some(Face::File { file, version: 1 })),
        (Some(p), None),
        (Some(p), Some(Face::Number(11))),
        (Some(p), Some(Face::File { file, version: 2 })),
    ] {
        let extended = SetFaceArgs { person, face };
        let wire = postcard::to_allocvec(&(2u8, person, face)).unwrap();
        assert_eq!(postcard::to_allocvec(&extended).unwrap(), wire);
        assert_eq!(postcard::from_bytes::<SetFaceArgs>(&wire).unwrap(), extended);
    }
    for face in [None, Some(Face::Number(5))] {
        let wire = postcard::to_allocvec(&(2u8, None::<PersonId>, face)).unwrap();
        assert!(postcard::from_bytes::<SetFaceArgs>(&wire).is_err());
    }
}
