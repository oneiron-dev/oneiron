//! Public declaration and stored-form compatibility for packs compiled against the API.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::people::{Face, FaceSeen};
use core_pack_api::forms::Walked;
use core_pack_api::room_binding::{Ceiling, RoomBinding, RoomBindingRow, Watermark, binding_row_key};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::RowKey;
use core_pack_api::*;
use postcard::{from_bytes, to_allocvec};
use serde_json::{from_str, json, to_string};

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.pack_api"), &[tag.as_bytes()])
}

fn n(word: &'static str) -> Name {
    Name::new(word)
}

fn has_field(bytes: &[u8], field: &str) -> bool {
    bytes.windows(field.len()).any(|w| w == field.as_bytes())
}

fn read(decl: &Declaration) -> Declaration {
    let bytes = decl.encode();
    let back = Declaration::decode_pinned(&bytes, &decl.content_hash()).unwrap();
    assert_eq!(back, decl.canonical());
    assert_eq!(back.encode(), bytes);
    assert_eq!(back.pin(), decl.pin());
    back
}

#[test]
fn forms_walk_once_in_order_and_match_the_declared_inputs_and_outputs() {
    let mut decl = Declaration::new(n("sample"), Version::new(1, 0, 0));
    let (count, raw) = (n("sample.count"), n("sample.raw"));
    decl.verbs.push(VerbDecl::read(n("sample.read"), count.clone(), raw.clone()));
    let mut names = FormNames::default();
    names.form::<u64>(count.clone());
    assert!(names.against(&decl).is_err());
    names.bytes(raw.clone());
    assert_eq!(names.against(&decl), Ok(2));
    assert_eq!(names.0, [(count.clone(), Walked::Form("u64")), (raw.clone(), Walked::Bytes)]);
    names.form::<Vec<Name>>(count.clone());
    assert_eq!(names.names(), [count.clone(), raw].into());
    assert_eq!(names.0.len(), 3);
    assert_eq!(names.twice(), [count]);
    assert!(names.against(&decl).is_err());
}

#[test]
fn new_declaration_fields_are_absent_from_legacy_bytes_and_read_with_safe_defaults() {
    let mut decl = Declaration::new(n("sample"), Version::new(0, 1, 0));
    let verb = VerbDecl::read(n("sample.read"), n("sample.in"), n("sample.out"));
    let home = OutputPlacement::CallerHome { band: level::UNSTAMPED };
    assert_eq!(verb.output_placement, None);
    assert_eq!(verb.effective_output_placement(), home);
    decl.verbs.push(verb.clone());
    let legacy = read(&decl);
    assert_eq!(legacy.fence_policy, None);
    assert_eq!(legacy.verbs[0].effective_output_placement(), home);
    let bytes = decl.encode();
    for field in ["output_placement", "fence_policy", "room_bindings", "bound_verbs", "file_kinds"] {
        assert!(!has_field(&bytes, field), "{field}");
    }
    let unknown = OutputPlacement::from_tag("future.unknown.target");
    assert!(matches!(unknown, OutputPlacement::Unknown(_)));
    assert_eq!(unknown.effective(), home);
    let explicit = OutputPlacement::SourceSelector { selector: n("sample.source") };
    decl.verbs[0] = verb.with_output_placement(explicit.clone());
    assert_eq!(read(&decl).verbs[0].effective_output_placement(), explicit);

    let before = decl.pin();
    decl.fence_policy = Some(FencePolicyDecl {
        foreign_fence: n("sample.foreign.fence"),
        unproven_fence: n("sample.unproven_fence"),
        unproven_fence_payment_keys: n("sample.unproven_fence.payment_keys"),
        network: n("sample.network"),
        label_fence_unproven: n("sample.fence_unproven"),
        label_foreign_code_reaches_the_engine: n("sample.foreign_code_reaches_the_engine"),
    });
    assert_ne!(decl.pin(), before);
    assert_eq!(read(&decl), decl);
}

#[test]
fn g1_a_call_names_one_filler_and_a_verb_says_which_operation_it_fills() {
    const PORT: Name = Name::new("channels.platform");
    const OP: Name = Name::new("channels.platform.encode");
    let line = PortCall::new(PORT, OP);
    let call = line.clone().filled_by(n("postbox"));
    assert_eq!(call.filler, Some(n("postbox")));
    assert_eq!(call.line(), line);
    assert_ne!(call, line);

    let verb = VerbDecl::read(n("postbox.encode"), n("form.in"), n("form.out"));
    let mut pack = Declaration::new(n("postbox"), Version::new(1, 0, 0));
    pack.verbs.push(verb.clone().calling(PORT, OP));
    let before = pack.encode();
    assert!(!has_field(&before, "filler") && !has_field(&before, "fills"));

    pack.verbs[0] = verb.filling(PORT, OP);
    assert!(has_field(&pack.encode(), "fills"));
    let filled = read(&pack);
    assert_eq!(filled, pack);
    assert_eq!(filled.verbs[0].fills, Some(line));
    assert_eq!(filled.verbs[0].callers, Callers::CoreOnly);
    assert_eq!(filled.names_used().iter().filter(|used| used.name == PORT).count(), 1);
}

#[test]
fn b19_declaration_parents_omits_empty_bytes_and_round_trips_two_parents() {
    let version = Version::new(1, 0, 0);
    let mut inbox = Declaration::new(n("inbox"), version);
    inbox.intent = Some("Read incoming mail.".into());
    let mut split = inbox.clone();
    split.parents.push(Declaration::new(n("mail"), version).pin());

    // This fixture has no binary fields once the parent pin is removed.
    let mut old = serde_json::to_value(&split).unwrap();
    old.as_object_mut().unwrap().remove("parents").unwrap();
    let before = rows::form::encode(&old).unwrap();
    assert_eq!(inbox.encode(), before);
    assert!(!has_field(&before, "parents"));
    let pin = Pin { name: n("inbox"), version, hash: ContentHash::of(&before) };
    assert_eq!(inbox.pin(), pin);
    assert_eq!(Declaration::decode(&before).unwrap(), inbox);

    read(&split);
    split.parents.push(Declaration::new(n("alerts"), version).pin());
    let merged = read(&split);
    split.parents.reverse();
    assert_eq!(split.pin(), merged.pin());
    assert_eq!(read(&split), merged);
}

#[test]
fn files_bindings_and_bound_verbs_have_one_stored_order() {
    let mut decl = Declaration::new(n("porch"), Version::new(0, 1, 0));
    let plain = decl.pin();
    for (kind, bind, version) in [("porch.a", "porch.bind_a", "porch.av"), ("porch.b", "porch.bind_b", "porch.bv")] {
        decl.room_bindings.push(RoomBindingDecl {
            kind: n(kind), bind_verb: n(bind), conversation_purpose: n("porch.conv"),
        });
        decl.file_kinds.push(FileKindDecl {
            kind: n(kind),
            version_kind: n(version),
            number_field: "rev".into(),
            bytes_field: "digest".into(),
            archived_field: "retired".into(),
            read_verb: n("porch.look"),
        });
    }
    for (verb, event) in [("porch.read", None), ("porch.say", Some(EventShape::Text))] {
        decl.bound_verbs.push(BoundVerbDecl { verb: n(verb), binding_kind: n("porch.a"), event });
    }
    let mut reversed = decl.clone();
    reversed.file_kinds.reverse();
    reversed.room_bindings.reverse();
    reversed.bound_verbs.reverse();
    assert_ne!(decl.pin(), plain);
    assert_eq!(reversed.encode(), decl.encode());
    assert_eq!(read(&reversed), decl);
}

#[test]
fn binding_reads_distinguish_legacy_absence_from_invalid_ceiling_bytes() {
    let binding = RoomBinding {
        binding: id("binding"),
        grant: id("grant"),
        place: Place::whole_world(id("world")),
        room: id("room"),
        lead: id("lead"),
        giver: id("giver"),
        route: "phone".into(),
        bound_watermark: Watermark { at: Moment(1_001), at_ids: vec![id("last")] },
    };
    let legacy = to_allocvec(&binding).unwrap();
    let old = RoomBindingRow::decode(&legacy).unwrap();
    assert_eq!(old.binding, binding);
    assert_eq!(old.ceiling.band(), level::SENSITIVE);
    assert_eq!(RoomBindingRow::decode_new(&legacy), None);
    assert_eq!(RoomBindingRow::decode_prefix(&legacy).unwrap(), binding);
    for band in 0..=255u8 {
        let bytes = [legacy.as_slice(), &[band]].concat();
        let expected = Ceiling::try_from(band).ok().map(|ceiling| {
            assert_eq!(ceiling.band(), band);
            RoomBindingRow { binding: binding.clone(), ceiling }
        });
        assert_eq!(expected.is_some(), band <= level::RESTRICTED);
        assert_eq!(RoomBindingRow::decode(&bytes), expected);
        assert_eq!(RoomBindingRow::decode_new(&bytes), expected);
        assert_eq!(RoomBindingRow::decode_prefix(&bytes).unwrap(), binding);
        if let Some(row) = expected {
            assert_eq!(row.encode(), bytes);
        }
    }
    for tail in [&[0u8, 0][..], &[2, 2], &[3, 0, 1]] {
        let bytes = [legacy.as_slice(), tail].concat();
        assert_eq!(RoomBindingRow::decode(&bytes), None);
        assert_eq!(RoomBindingRow::decode_new(&bytes), None);
    }
}

#[test]
fn binding_and_version_keys_stay_under_their_conversation_and_file() {
    let (room, binding) = (id("room"), id("binding"));
    let table = n("talk.relay.binding");
    let key = binding_row_key(table.clone(), &n("talk.conversation"), room, binding);
    let conv = Id::of(Purpose::new("talk.conversation"), &[&room.to_stored()]).to_stored();
    let expected = [conv.as_slice(), b"/relay/", &binding.to_stored()].concat();
    assert_eq!(key, RowKey::new(table, expected));

    let (table, file) = (n("cabinet.edition"), id("picture"));
    for version in [0, 42, 256, u64::MAX] {
        let key = file_version_key(table.clone(), file, version);
        let expected = [file.to_stored().as_slice(), b"/v/", &version.to_be_bytes()].concat();
        assert_eq!(key, RowKey::new(table.clone(), expected));
    }
}

#[test]
fn a_version_accepts_one_pin_or_heads_and_writes_heads() {
    use document::{OpId, Version};
    let [a, b] = [b"a", b"b"].map(|part| OpId::of(&[part]));
    let one = Version::of([a]);
    let pin = to_string(&a).unwrap();
    let heads = to_string(&one).unwrap();
    assert_eq!(heads, format!("{{\"heads\":[{pin}]}}"));
    assert_eq!(from_str::<Version>(&pin).unwrap(), one);
    assert_eq!(from_str::<Option<Version>>("null").unwrap(), None);
    assert_eq!(one.pin(), Some(a));
    assert_eq!(to_allocvec(&one).unwrap(), to_allocvec(&vec![a]).unwrap());
    let two = Version::of([a, b]);
    assert_eq!(two.pin(), None);
    for version in [one, two] {
        assert_eq!(from_str::<Version>(&to_string(&version).unwrap()).unwrap(), version);
        assert_eq!(from_bytes::<Version>(&to_allocvec(&version).unwrap()).unwrap(), version);
    }
}

#[test]
fn face_text_is_a_number_or_a_strict_file_map_and_binary_keeps_its_tags() {
    let (file, version, place) = (id("file"), 42, Place::whole_world(id("world")));
    let face = Face::File { file, version };
    let seen = FaceSeen::File { file, version, place };
    let (plain, shown) = (to_string(&face).unwrap(), to_string(&seen).unwrap());
    let file_json = to_string(&file).unwrap();
    let place_json = to_string(&place).unwrap();
    assert_eq!(plain, format!("{{\"file\":{file_json},\"version\":42}}"));
    assert_eq!(shown, format!("{{\"file\":{file_json},\"version\":42,\"place\":{place_json}}}"));
    assert_eq!(from_str::<Face>(&plain).unwrap(), face);
    assert_eq!(from_str::<FaceSeen>(&shown).unwrap(), seen);
    assert!(from_str::<FaceSeen>(&plain).is_err());
    assert!(from_str::<Face>(&shown).is_err());
    let extra = json!({"file": file, "version": 42, "place": place, "extra": true});
    for bad in ["-1", "4294967296", "1.5", "{}", &extra.to_string()] {
        assert!(from_str::<Face>(bad).is_err());
        assert!(from_str::<FaceSeen>(bad).is_err());
    }
    for n in [0, 42, u32::MAX] {
        assert_eq!(from_str::<Face>(&n.to_string()).unwrap(), Face::Number(n));
        assert_eq!(from_str::<FaceSeen>(&n.to_string()).unwrap(), FaceSeen::Number(n));
        let bytes = to_allocvec(&(0u8, n)).unwrap();
        assert_eq!(to_allocvec(&Face::Number(n)).unwrap(), bytes);
        assert_eq!(to_allocvec(&FaceSeen::Number(n)).unwrap(), bytes);
    }
    let bytes = to_allocvec(&(1u8, file, version)).unwrap();
    assert_eq!(to_allocvec(&face).unwrap(), bytes);
    assert_eq!(from_bytes::<Face>(&bytes).unwrap(), face);
    let bytes = to_allocvec(&(1u8, file, version, place)).unwrap();
    assert_eq!(to_allocvec(&seen).unwrap(), bytes);
    assert_eq!(from_bytes::<FaceSeen>(&bytes).unwrap(), seen);
}

#[test]
fn the_facts_port_pairs_each_internal_operation_with_its_two_forms() {
    use gate_facts::{MeterShortageRequest, PORT, form_decls, port_decl};
    use std::collections::BTreeSet;
    let port = port_decl();
    assert_eq!(port.name, PORT);
    assert_eq!(port.operations.len(), 9);
    let mut names: BTreeSet<_> = form_decls().into_iter().map(|f| f.name).collect();
    assert_eq!(names.len(), 18);
    for op in &port.operations {
        assert_eq!(op.reach, Reach::Inside);
        assert!(names.remove(&op.request), "{}", op.name);
        assert!(names.remove(&op.answer), "{}", op.name);
    }
    let request = MeterShortageRequest {
        effect: id("effect"),
        ticket_key: RowKey::new(n("test.ticket"), b"k".to_vec()),
        operation: n("test.host.run"),
        frame: RequestFrame {
            host: "test.host".into(),
            method: "POST".into(),
            path: "/run".into(),
            body: vec![1, 2, 3],
            ..RequestFrame::default()
        },
    };
    assert_eq!(MeterShortageRequest::read(&request.encode()), Some(request));
}
