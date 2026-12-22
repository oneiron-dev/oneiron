//! Integration tests for `agentdef.bind`: binding a live invited resident agent to a saved
//! definition version at the definition's own place without replacing it or altering its roster
//! entry, name, Grants, keys, rooms, or model pin.

use core_gate::core_body::part_a::scope as scope_verbs;
use core_gate::core_body::part_b::grant::Shown;
use core_gate::core_body::part_b::people::{self as people_verbs, InviteArgs, Invited, WhoIsIn};
use core_gate::types::CallAnswer;
use core_grant::{Holder, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::rows::memory::{TABLE_ENTITY, read_entity};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    Access, ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, ShownTo, Undo, VerbDecl, Version,
    read_input,
};
use core_vault::log::log_place;
use pack_agent_definitions::forms::{
    self, BindArgs, Bound, Definition, DefinitionSeen, GetArgs, MadeAs, MadeFromArgs, MadeSeen,
    SaveArgs, Saved, SeatOf, SeatOfArgs, SkillRef, SwitchArgs, Switched, VersionRef,
};
use pack_agent_definitions::{
    DEFAULT_SEAT, EFFECT_ROWS, PACK, admitted_agent_id, agent_name, body, declaration, powers,
    verbs, version_key, words,
};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde::ser::{
    self, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant,
};

const TEST: Purpose = Purpose::new("agentdef.bind_resident_test");

fn home_world() -> Id {
    Id::of(TEST, &[b"home world"])
}

fn home() -> Place {
    Place::whole_world(home_world())
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn lead_definition(name: &str, seat: Option<Name>) -> Definition {
    Definition {
        name: name.into(),
        description: "Company lead definition".into(),
        instructions: "coordinate the company work with care".into(),
        skills: vec![SkillRef {
            name: "work.plan".into(),
            min_version: Some("1.0".into()),
        }],
        connectors: vec!["board".into()],
        models: vec!["model-pinned-a".into(), "model-pinned-b".into()],
        voice: Some("calm".into()),
        persona_hole: Some("lead".into()),
        seat,
        bound: Bound {
            verbs: vec![Name::new("notes.note.put"), Name::new("notes.note.list")],
            places: Vec::new(),
            propose_only: false,
        },
        dials: Vec::new(),
    }
}

fn save_new(vault: &mut Vault, fields: Definition, place: Place) -> Saved {
    vault.owner(
        verbs::SAVE,
        &SaveArgs {
            definition: None,
            after: None,
            fields,
        },
        place,
    )
}

fn done_as<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("expected CallAnswer::Done, got {other:?}"),
    }
}

fn refusal_of(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("expected CallAnswer::Refused, got {other:?}"),
    }
}

fn roster_of(vault: &mut Vault) -> Vec<(PersonId, PersonKind)> {
    let who: WhoIsIn = vault.owner(people_verbs::READ, &(), log_place());
    who.people
}

fn person_label(vault: &mut Vault, person: PersonId) -> String {
    let key = RowKey::by_id(TABLE_ENTITY, person.0);
    let (_, row) = vault
        .stored_rows()
        .into_iter()
        .find(|(k, _)| k == &key)
        .expect("person entity row exists");
    vault.reopen();
    let entity = row
        .read::<core_pack_api::rows::memory::EntityBody>()
        .expect("person entity decodes");
    entity.label
}

fn grants_of(vault: &mut Vault) -> Shown {
    vault.owner(Name::new("grant.show"), &(), log_place())
}

fn rooms_of(vault: &mut Vault, place: Place) -> Vec<scope_verbs::ScopeRoom> {
    vault.owner(scope_verbs::READ_ROOMS, &(), place)
}

#[derive(Serialize)]
enum PutOutHow {
    #[allow(dead_code)]
    Leave,
    Remove,
}

#[derive(Serialize)]
struct PutOutArgs {
    person: PersonId,
    how: PutOutHow,
}

/// Captures the exact serde struct name and ordered field names produced by `Serialize`,
/// verifying the JSON object shape `{agent, definition, version}` without adding dev-dependencies.
struct StructFields {
    name: &'static str,
    fields: Vec<&'static str>,
}

#[derive(Debug)]
struct CaptureError(String);
impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for CaptureError {}
impl ser::Error for CaptureError {
    fn custom<T: std::fmt::Display>(msg: T) -> Self {
        CaptureError(msg.to_string())
    }
}

struct FieldCollector;
struct StructCollector(StructFields);
struct Ignore;

impl SerializeSeq for Ignore {
    type Ok = ();
    type Error = CaptureError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, _v: &T) -> Result<(), Self::Error> {
        Ok(())
    }
    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}
impl SerializeTuple for Ignore {
    type Ok = ();
    type Error = CaptureError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, _v: &T) -> Result<(), Self::Error> {
        Ok(())
    }
    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}
impl SerializeTupleStruct for Ignore {
    type Ok = ();
    type Error = CaptureError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, _v: &T) -> Result<(), Self::Error> {
        Ok(())
    }
    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}
impl SerializeTupleVariant for Ignore {
    type Ok = ();
    type Error = CaptureError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, _v: &T) -> Result<(), Self::Error> {
        Ok(())
    }
    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}
impl SerializeMap for Ignore {
    type Ok = ();
    type Error = CaptureError;
    fn serialize_key<T: ?Sized + Serialize>(&mut self, _k: &T) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, _v: &T) -> Result<(), Self::Error> {
        Ok(())
    }
    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}
impl SerializeStruct for Ignore {
    type Ok = ();
    type Error = CaptureError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        _k: &'static str,
        _v: &T,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}
impl SerializeStructVariant for Ignore {
    type Ok = ();
    type Error = CaptureError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        _k: &'static str,
        _v: &T,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

struct Discard;
impl ser::Serializer for Discard {
    type Ok = ();
    type Error = CaptureError;
    type SerializeSeq = Ignore;
    type SerializeTuple = Ignore;
    type SerializeTupleStruct = Ignore;
    type SerializeTupleVariant = Ignore;
    type SerializeMap = Ignore;
    type SerializeStruct = Ignore;
    type SerializeStructVariant = Ignore;
    fn serialize_bool(self, _: bool) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_i8(self, _: i8) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_i16(self, _: i16) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_i32(self, _: i32) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_i64(self, _: i64) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_u8(self, _: u8) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_u16(self, _: u16) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_u32(self, _: u32) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_u64(self, _: u64) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_f32(self, _: f32) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_f64(self, _: f64) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_char(self, _: char) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_str(self, _: &str) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_none(self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<(), Self::Error> {
        v.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        v: &T,
    ) -> Result<(), Self::Error> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        v: &T,
    ) -> Result<(), Self::Error> {
        v.serialize(self)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Ignore, Self::Error> {
        Ok(Ignore)
    }
    fn serialize_tuple(self, _: usize) -> Result<Ignore, Self::Error> {
        Ok(Ignore)
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Ignore, Self::Error> {
        Ok(Ignore)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Ignore, Self::Error> {
        Ok(Ignore)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Ignore, Self::Error> {
        Ok(Ignore)
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Ignore, Self::Error> {
        Ok(Ignore)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Ignore, Self::Error> {
        Ok(Ignore)
    }
}

impl SerializeStruct for StructCollector {
    type Ok = StructFields;
    type Error = CaptureError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(Discard)?;
        self.0.fields.push(key);
        Ok(())
    }
    fn end(self) -> Result<StructFields, Self::Error> {
        Ok(self.0)
    }
}

impl ser::Serializer for FieldCollector {
    type Ok = StructFields;
    type Error = CaptureError;
    type SerializeSeq = ser::Impossible<StructFields, CaptureError>;
    type SerializeTuple = ser::Impossible<StructFields, CaptureError>;
    type SerializeTupleStruct = ser::Impossible<StructFields, CaptureError>;
    type SerializeTupleVariant = ser::Impossible<StructFields, CaptureError>;
    type SerializeMap = ser::Impossible<StructFields, CaptureError>;
    type SerializeStruct = StructCollector;
    type SerializeStructVariant = ser::Impossible<StructFields, CaptureError>;
    fn serialize_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<StructCollector, Self::Error> {
        Ok(StructCollector(StructFields {
            name,
            fields: Vec::with_capacity(len),
        }))
    }
    fn serialize_bool(self, _: bool) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_i8(self, _: i8) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_i16(self, _: i16) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_i32(self, _: i32) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_i64(self, _: i64) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_u8(self, _: u8) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_u16(self, _: u16) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_u32(self, _: u32) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_u64(self, _: u64) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_f32(self, _: f32) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_f64(self, _: f64) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_char(self, _: char) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_str(self, _: &str) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: &T,
    ) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<Self::Ok, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Err(CaptureError("not struct".into()))
    }
}

/// Declaration and FormWalker verification: `agentdef.bind` has its own power, reversible-work
/// class, no role preset, exact argument form `{agent, definition, version}` in postcard and
/// named serde/JSON order, and reuses `made_from`'s `Vec<MadeSeen>` output form.
#[test]
fn declaration_and_forms_register_agentdef_bind_in_json_and_postcard_order() {
    let decl = declaration();
    let bind = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::BIND)
        .expect("agentdef.bind is declared");
    assert_eq!(bind.name, Name::new("agentdef.bind"));
    assert_eq!(bind.power, powers::BIND);
    assert_eq!(bind.power, Name::new("agentdef.bind"));
    assert_eq!(bind.input, forms::names::BIND_ARGS);
    assert_eq!(bind.output, forms::names::MADE_SEEN);
    assert_eq!(
        bind.access,
        Access::Write {
            class: classes::REVERSIBLE_WORK,
            undo: Undo::Unstated,
        }
    );
    assert_eq!(bind.effects, vec![EFFECT_ROWS]);
    assert_eq!(bind.place, PlaceFrom::Call);
    assert_eq!(bind.shows_to, ShownTo::Caller);
    assert_eq!(bind.callers, Callers::HoldersOfPower);
    assert!(
        decl.words
            .role_presets
            .iter()
            .all(|preset| !preset.powers.contains(&powers::BIND)),
        "agentdef.bind sits in no role preset (Owner by default)"
    );

    let mut walked = FormNames::default();
    pack_agent_definitions::forms(&mut walked);
    walked
        .against(&decl)
        .unwrap_or_else(|why| panic!("FormWalker mismatch: {why}"));
    let walked_kind = |name: &Name| -> Vec<Walked> {
        walked
            .0
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, how)| how.clone())
            .collect()
    };
    assert_eq!(
        walked_kind(&forms::names::BIND_ARGS),
        vec![Walked::Form(std::any::type_name::<BindArgs>())]
    );
    assert_eq!(
        walked_kind(&forms::names::MADE_SEEN),
        vec![Walked::Form(std::any::type_name::<Vec<MadeSeen>>())]
    );

    let sample = BindArgs {
        agent: Id::of(TEST, &[b"agent"]),
        definition: Id::of(TEST, &[b"definition"]),
        version: 3,
    };
    let as_struct = postcard::to_allocvec(&sample).expect("BindArgs encodes");
    let as_tuple = postcard::to_allocvec(&(sample.agent, sample.definition, sample.version))
        .expect("tuple encodes");
    assert_eq!(
        as_struct, as_tuple,
        "postcard field order is (agent: Id, definition: Id, version: u32)"
    );
    let roundtrip: BindArgs = postcard::from_bytes(&as_struct).expect("BindArgs decodes");
    assert_eq!(roundtrip, sample);

    let captured = sample.serialize(FieldCollector).expect("struct serializes");
    assert_eq!(captured.name, "BindArgs");
    assert_eq!(captured.fields, vec!["agent", "definition", "version"]);
}

/// MUST PROVE: The Owner binds a live invited agent to a saved version at COMPANY in one call.
/// The roster, person label, Grants, keys, rooms, and model pin stay identical. `made_from` lists
/// the invited id as a Resident of that version with the Owner as giver; `seat_of` by that id
/// returns the same version and seat. Also checks provenance is distinct from digest-derived
/// native resident identity, and binding a second agent returns only its own row.
#[test]
fn owner_binds_live_invited_agent_in_one_call_preserving_roster_name_grants_keys_rooms_and_model_pin()
 {
    let mut vault = installed();
    let company = vault.start_project("COMPANY", home_world());

    // Invite a live agent with its own key, a custom Grant, and membership in a room at COMPANY.
    let invited = vault.let_in_agent("Lead Heron", Some(company));
    vault.give(
        Holder::person(invited.person),
        None,
        &[Name::new("notes.note.list")],
        Reach::At(company),
    );
    let room: Id = done_as(vault.owner_frame(
        scope_verbs::MAKE_ROOM,
        ActInput {
            place: Some(company),
            args: postcard::to_allocvec(&()).expect("unit encodes"),
            ..ActInput::default()
        },
        company,
    ));
    done(
        vault.owner_frame(
            scope_verbs::ADD_TO_ROOM,
            ActInput {
                place: Some(company),
                args: postcard::to_allocvec(&scope_verbs::RoomAdd {
                    room,
                    who: invited.person.0,
                    history: scope_verbs::History::Full,
                    role: None,
                })
                .expect("RoomAdd encodes"),
                ..ActInput::default()
            },
            company,
        ),
        &scope_verbs::ADD_TO_ROOM,
    );

    let custom_seat = Name::new("company.lead_seat");
    let saved_custom = save_new(
        &mut vault,
        lead_definition("Company Lead", Some(custom_seat.clone())),
        company,
    );
    let saved_default = save_new(&mut vault, lead_definition("Default Lead", None), company);

    // Snapshot roster, person label, Grants, speaking keys, rooms, and definition (model pin).
    let roster_before = roster_of(&mut vault);
    let label_before = person_label(&mut vault, invited.person);
    assert_eq!(label_before, "Lead Heron");
    let grants_before = grants_of(&mut vault);
    let keys_before = vault.host().gate().speaking_keys();
    let rooms_before = rooms_of(&mut vault, company);
    let room_rows_before: Vec<_> = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table.as_str() == "scope.room")
        .collect();
    vault.reopen();
    let def_before: DefinitionSeen = vault.owner(
        verbs::GET,
        &GetArgs {
            definition: saved_custom.made.definition,
            version: Some(1),
        },
        company,
    );

    // Owner binds the live invited agent in ONE call (no Held, no never_ask_for_reversible_work).
    let bind_answer = vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: invited.person.0,
            definition: saved_custom.made.definition,
            version: saved_custom.made.version,
        },
        company,
    );
    let bound: Vec<MadeSeen> = done_as(bind_answer);
    let owner = vault.owner_person().0;
    assert_eq!(bound.len(), 1, "bind returns just the associated row");
    assert_eq!(bound[0].from, saved_custom.made);
    assert_eq!(bound[0].made, invited.person.0);
    assert_eq!(bound[0].made_as, MadeAs::Resident);
    assert_eq!(bound[0].by, owner);

    // made_from lists the invited id as a Resident of that version with the Owner as giver.
    let made_from: Vec<MadeSeen> = vault.owner(
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: saved_custom.made.definition,
        },
        company,
    );
    assert_eq!(made_from, bound);

    // seat_of by that id returns the same version and resolved seat.
    let seat: SeatOf = vault.owner(
        verbs::SEAT_OF,
        &SeatOfArgs {
            agent: invited.person.0,
        },
        company,
    );
    assert_eq!(
        seat,
        SeatOf {
            definition: saved_custom.made.definition,
            version: saved_custom.made.version,
            on: true,
            retired: false,
            seat: custom_seat,
        }
    );

    // Roster, person name, Grants, keys, rooms, and model pin did not change behind the binding.
    assert_eq!(roster_of(&mut vault), roster_before, "roster unchanged");
    assert_eq!(
        person_label(&mut vault, invited.person),
        label_before,
        "person label unchanged"
    );
    assert_eq!(grants_of(&mut vault), grants_before, "Grants unchanged");
    assert_eq!(
        vault.host().gate().speaking_keys(),
        keys_before,
        "enrolled keys unchanged"
    );
    assert_eq!(
        rooms_of(&mut vault, company),
        rooms_before,
        "rooms unchanged"
    );
    let room_rows_after: Vec<_> = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table.as_str() == "scope.room")
        .collect();
    vault.reopen();
    assert_eq!(
        room_rows_after, room_rows_before,
        "stored room roster rows unchanged"
    );
    let def_after: DefinitionSeen = vault.owner(
        verbs::GET,
        &GetArgs {
            definition: saved_custom.made.definition,
            version: Some(1),
        },
        company,
    );
    assert_eq!(def_after, def_before, "definition and model pin unchanged");

    // The invited agent's existing key still authenticates its own calls unchanged.
    let own_seat: SeatOf = done_as(vault.call_as(
        &invited.key,
        verbs::SEAT_OF,
        &SeatOfArgs {
            agent: invited.person.0,
        },
        company,
    ));
    assert_eq!(own_seat, seat);

    // Provenance only: the invited id is NOT a digest-derived admitted_agent_id.
    let asked = core_pack_api::AdmitOfActArgs {
        agent: agent_name(&saved_custom.made.definition),
        digest: core_pack_api::ContentHash::of(
            &postcard::to_allocvec(&def_after.fields).expect("definition encodes"),
        ),
        label: def_after.fields.name.clone(),
        grant: core_pack_api::GrantAsked::default(),
    };
    assert_ne!(
        admitted_agent_id(&asked),
        invited.person,
        "binding keeps the invited PersonId rather than forging a digest-derived admitted id"
    );

    // A definition with seat: None resolves DEFAULT_SEAT through seat_of.
    let second = vault.let_in_agent("Second Invited", Some(company));
    let second_bound: Vec<MadeSeen> = vault.owner(
        verbs::BIND,
        &BindArgs {
            agent: second.person.0,
            definition: saved_default.made.definition,
            version: 1,
        },
        company,
    );
    assert_eq!(second_bound.len(), 1);
    let second_seat: SeatOf = vault.owner(
        verbs::SEAT_OF,
        &SeatOfArgs {
            agent: second.person.0,
        },
        company,
    );
    assert_eq!(second_seat.seat, DEFAULT_SEAT);

    // Binding another live agent to the same definition returns ONLY that agent's row, while
    // made_from lists both residents.
    let third = vault.let_in_agent("Third Invited", Some(company));
    let third_bound: Vec<MadeSeen> = vault.owner(
        verbs::BIND,
        &BindArgs {
            agent: third.person.0,
            definition: saved_custom.made.definition,
            version: 1,
        },
        company,
    );
    assert_eq!(
        third_bound.len(),
        1,
        "bind returns just the associated row even when other residents share the definition"
    );
    assert_eq!(third_bound[0].made, third.person.0);
    let both: Vec<MadeSeen> = vault.owner(
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: saved_custom.made.definition,
        },
        company,
    );
    assert_eq!(both.len(), 2);
    assert!(both.contains(&bound[0]) && both.contains(&third_bound[0]));
}

/// Repeat is idempotent (returns the existing row unchanged, no overwrite or duplicate), and two
/// competing links (different version of same definition, different definition at same place, or
/// overlapping parent/child place) are refused without altering the standing link.
#[test]
fn repeat_bind_is_idempotent_and_competing_links_refuse_without_overwrite_or_duplicate() {
    let mut vault = installed();
    let company = vault.start_project("COMPANY", home_world());
    let agent = vault.let_in_agent("Lead Heron", Some(company));

    let def1_v1 = save_new(&mut vault, lead_definition("Lead A", None), company);
    let def1_v2: Saved = vault.owner(
        verbs::SAVE,
        &SaveArgs {
            definition: Some(def1_v1.made.definition),
            after: Some(1),
            fields: lead_definition("Lead A v2", None),
        },
        company,
    );
    let def2 = save_new(&mut vault, lead_definition("Lead B", None), company);
    let def_world = save_new(&mut vault, lead_definition("World Lead", None), home());

    let first: Vec<MadeSeen> = vault.owner(
        verbs::BIND,
        &BindArgs {
            agent: agent.person.0,
            definition: def1_v1.made.definition,
            version: 1,
        },
        company,
    );
    assert_eq!(first.len(), 1);

    // Advance clock and repeat the exact same bind: returns the exact existing row (same `at`).
    vault.tick_after(5_000);
    let repeat: Vec<MadeSeen> = vault.owner(
        verbs::BIND,
        &BindArgs {
            agent: agent.person.0,
            definition: def1_v1.made.definition,
            version: 1,
        },
        company,
    );
    assert_eq!(
        repeat, first,
        "repeat returns the standing row without overwriting its timestamp or giver"
    );
    let rows_after_repeat: Vec<MadeSeen> = vault.owner(
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: def1_v1.made.definition,
        },
        company,
    );
    assert_eq!(rows_after_repeat, first, "no duplicate row written");

    // Competing link 1: same definition, different version (v2).
    let diff_ver = refusal_of(vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: agent.person.0,
            definition: def1_v2.made.definition,
            version: def1_v2.made.version,
        },
        company,
    ));
    assert_eq!(diff_ver.word, words::ALREADY_BOUND, "{diff_ver:?}");

    // Competing link 2: different definition at the same place.
    let diff_def = refusal_of(vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: agent.person.0,
            definition: def2.made.definition,
            version: 1,
        },
        company,
    ));
    assert_eq!(diff_def.word, words::ALREADY_BOUND, "{diff_def:?}");

    // Competing link 3: definition in enclosing parent place (home_world contains company).
    let parent_def = refusal_of(vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: agent.person.0,
            definition: def_world.made.definition,
            version: 1,
        },
        home(),
    ));
    assert_eq!(parent_def.word, words::ALREADY_BOUND, "{parent_def:?}");

    // Standing link is untouched and no competing `made` row was written anywhere.
    let still_first: Vec<MadeSeen> = vault.owner(
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: def1_v1.made.definition,
        },
        company,
    );
    assert_eq!(still_first, first);
    let def2_made: Vec<MadeSeen> = vault.owner(
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: def2.made.definition,
        },
        company,
    );
    assert!(def2_made.is_empty());
    let world_made: Vec<MadeSeen> = vault.owner(
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: def_world.made.definition,
        },
        home(),
    );
    assert!(world_made.is_empty());
    let seat: SeatOf = vault.owner(
        verbs::SEAT_OF,
        &SeatOfArgs {
            agent: agent.person.0,
        },
        company,
    );
    assert_eq!(
        (seat.definition, seat.version),
        (def1_v1.made.definition, 1)
    );

    // Reverse overlapping direction: bound at parent world, refused at child project.
    let world_agent = vault.let_in_agent("World Resident", Some(home()));
    let world_bound: Vec<MadeSeen> = vault.owner(
        verbs::BIND,
        &BindArgs {
            agent: world_agent.person.0,
            definition: def_world.made.definition,
            version: 1,
        },
        home(),
    );
    assert_eq!(world_bound.len(), 1);
    let child_compete = refusal_of(vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: world_agent.person.0,
            definition: def2.made.definition,
            version: 1,
        },
        company,
    ));
    assert_eq!(
        child_compete.word,
        words::ALREADY_BOUND,
        "{child_compete:?}"
    );
}

/// Out-of-scope definitions, wrong call place, missing/erased versions, off/retired definitions,
/// and non-agent targets (humans, unknown ids, Memory entities with labels, unaccepted
/// invitations, and removed agents) are all refused and create no `made` row. Another pack cannot
/// query the Gate's narrow live-agent roster fact.
#[test]
fn out_of_scope_version_invalid_states_and_non_agent_targets_create_nothing() {
    let probe_pack = Name::new("probe");
    let probe_verb = Name::new("probe.check_agent");
    let probe_in = Name::new("probe.form.id");
    let probe_out = Name::new("probe.form.bool");
    let mut probe_decl = Declaration::new(probe_pack.clone(), Version::new(0, 1, 0));
    probe_decl.body = BodyForm::Compiled;
    probe_decl.effects = vec![EffectDecl {
        name: Name::new("probe.none"),
        guarded: false,
    }];
    probe_decl.verbs = vec![VerbDecl::read(probe_verb.clone(), probe_in, probe_out)];

    struct ProbeBody(Declaration, Pin);
    impl CompiledBody for ProbeBody {
        fn pin(&self) -> Pin {
            self.1.clone()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let decl = self
                .0
                .verbs
                .iter()
                .find(|v| &v.name == name)
                .expect("probe verb");
            let frame = read_input(decl, &cx.place, input)?;
            let target: Id = postcard::from_bytes(&frame.args).expect("id decodes");
            let live = core.person_is_live_agent(target);
            Ok(Answer {
                output: postcard::to_allocvec(&live).expect("bool encodes"),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    let probe_pin = probe_decl.pin();
    let mut vault = Vault::open(
        Build::default()
            .with_pack(declaration(), body())
            .with_pack(probe_decl.clone(), ProbeBody(probe_decl.clone(), probe_pin)),
    );
    vault.install(&declaration());
    vault.install(&probe_decl);

    let company = vault.start_project("COMPANY", home_world());
    let live_agent = vault.let_in_agent("Live Agent", Some(company));
    let human_member = vault.let_in("Human Member", Some(company));
    let owner = vault.owner_person();

    // Unaccepted invitation for an agent: not yet live in the folded People roster.
    let pending_invite: Invited = vault.owner(
        people_verbs::INVITE,
        &InviteArgs {
            kind: PersonKind::Agent,
            label: "Unaccepted Agent".into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        },
        log_place(),
    );

    // Put-out (removed) agent: no longer Standing::In.
    let removed_agent = vault.let_in_agent("Removed Agent", Some(company));
    let put_out = vault.owner_answer(
        people_verbs::PUT_OUT,
        &PutOutArgs {
            person: removed_agent.person,
            how: PutOutHow::Remove,
        },
        log_place(),
    );
    vault.done_or_confirmed(put_out, &people_verbs::PUT_OUT);

    // Another pack calling CoreCalls::person_is_live_agent gets false (roster not opened to packs).
    let probe_seen: bool = vault.owner(probe_verb, &live_agent.person.0, company);
    assert!(
        !probe_seen,
        "other packs must not observe the live-agent roster fact"
    );

    let def_company = save_new(&mut vault, lead_definition("Company Def", None), company);
    let def_company_v2: Saved = vault.owner(
        verbs::SAVE,
        &SaveArgs {
            definition: Some(def_company.made.definition),
            after: Some(1),
            fields: lead_definition("Company Def v2", None),
        },
        company,
    );
    let def_elsewhere = save_new(
        &mut vault,
        lead_definition("Elsewhere Def", None),
        elsewhere(),
    );
    let def_off = save_new(&mut vault, lead_definition("Off Def", None), company);
    let _: Switched = vault.owner(
        verbs::SET_OFF,
        &SwitchArgs {
            definition: def_off.made.definition,
        },
        company,
    );
    let def_retired = save_new(&mut vault, lead_definition("Retired Def", None), company);
    let _: Switched = vault.owner(
        verbs::RETIRE,
        &SwitchArgs {
            definition: def_retired.made.definition,
        },
        company,
    );

    // 1. Out-of-scope definition (lives in elsewhere, called at company).
    let r = refusal_of(vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: live_agent.person.0,
            definition: def_elsewhere.made.definition,
            version: 1,
        },
        company,
    ));
    assert_eq!(r.word, words::NO_SUCH_DEFINITION, "{r:?}");

    // 2. Wrong place (definition lives in company, called at parent home_world).
    let r = refusal_of(vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: live_agent.person.0,
            definition: def_company.made.definition,
            version: 1,
        },
        home(),
    ));
    assert_eq!(r.word, words::NOT_AT_ITS_PLACE, "{r:?}");

    // 3. Out-of-range version numbers (0 and 99).
    for bad_ver in [0u32, 99u32] {
        let r = refusal_of(vault.owner_answer(
            verbs::BIND,
            &BindArgs {
                agent: live_agent.person.0,
                definition: def_company.made.definition,
                version: bad_ver,
            },
            company,
        ));
        assert_eq!(
            r.word,
            words::NO_SUCH_DEFINITION,
            "version {bad_ver}: {r:?}"
        );
    }

    // 4. Erased version: erase v2 while v1 stands, then refuse binding to v2.
    done(
        vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, log_place()),
        &core_pack::verbs::SWITCH_OFF,
    );
    vault.erase(
        &version_key(&VersionRef {
            definition: def_company_v2.made.definition,
            version: 2,
        }),
        company,
    );
    done(
        vault.owner_answer(core_pack::verbs::SWITCH_ON, &PACK, log_place()),
        &core_pack::verbs::SWITCH_ON,
    );
    let r = refusal_of(vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: live_agent.person.0,
            definition: def_company_v2.made.definition,
            version: 2,
        },
        company,
    ));
    assert_eq!(r.word, words::NO_SUCH_DEFINITION, "{r:?}");

    // 5. Off definition and retired definition.
    let r = refusal_of(vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: live_agent.person.0,
            definition: def_off.made.definition,
            version: 1,
        },
        company,
    ));
    assert_eq!(r.word, words::OFF, "{r:?}");

    let r = refusal_of(vault.owner_answer(
        verbs::BIND,
        &BindArgs {
            agent: live_agent.person.0,
            definition: def_retired.made.definition,
            version: 1,
        },
        company,
    ));
    assert_eq!(r.word, words::RETIRED, "{r:?}");

    // 6. Non-agent targets: Owner (human), human member, random unknown id, Memory entity id
    // (a labeled entity row, not in folded People), unaccepted agent invite, and removed agent.
    let memory_entity_id = def_company.version_id;
    let non_targets = [
        ("owner human", owner.0),
        ("member human", human_member.person.0),
        ("random id", Id::of(TEST, &[b"not anyone"])),
        ("memory entity with label", memory_entity_id),
        ("unaccepted agent invite", pending_invite.person.0),
        ("removed agent", removed_agent.person.0),
    ];
    for (label, target) in non_targets {
        let r = refusal_of(vault.owner_answer(
            verbs::BIND,
            &BindArgs {
                agent: target,
                definition: def_company.made.definition,
                version: 1,
            },
            company,
        ));
        assert_eq!(r.word, words::NO_SUCH_AGENT, "{label}: {r:?}");
    }

    // Confirm none of the rejected calls wrote any `agentdef.made` row.
    for def in [
        def_company.made.definition,
        def_off.made.definition,
        def_retired.made.definition,
    ] {
        let made: Vec<MadeSeen> =
            vault.owner(verbs::MADE_FROM, &MadeFromArgs { definition: def }, company);
        assert!(made.is_empty(), "no made row created for {def:?}");
    }
    let seat_refusal = refusal_of(vault.owner_answer(
        verbs::SEAT_OF,
        &SeatOfArgs {
            agent: live_agent.person.0,
        },
        company,
    ));
    assert_eq!(seat_refusal.word, words::NO_SUCH_AGENT);

    // Sanity check: the Memory entity used above really exists as a labeled entity row.
    let entity_key = RowKey::by_id(TABLE_ENTITY, memory_entity_id);
    assert!(
        vault.stored_rows().iter().any(|(k, _)| k == &entity_key),
        "decoy Memory entity row really exists"
    );
    vault.reopen();
    let _ = read_entity; // keep import documented as entity check
}

/// Visibility to other readers: a reader with a Grant at COMPANY (including a human member and the
/// bound agent itself) sees the binding via `made_from` and `seat_of`; a reader with no Grant at
/// COMPANY or only at another place sees nothing.
#[test]
fn visibility_to_other_readers_matches_made_from_and_seat_of() {
    let mut vault = installed();
    let company = vault.start_project("COMPANY", home_world());
    let agent = vault.let_in_agent("Lead Heron", Some(company));
    let member_company = vault.let_in("Company Member", Some(company));
    let member_elsewhere = vault.let_in("Elsewhere Member", Some(elsewhere()));
    let no_grant = vault.let_in("No Grant", None);

    let saved = save_new(&mut vault, lead_definition("Lead", None), company);
    let bound: Vec<MadeSeen> = vault.owner(
        verbs::BIND,
        &BindArgs {
            agent: agent.person.0,
            definition: saved.made.definition,
            version: 1,
        },
        company,
    );

    // Member at COMPANY reads made_from and seat_of.
    let seen_made: Vec<MadeSeen> = done_as(vault.call_as(
        &member_company.key,
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: saved.made.definition,
        },
        company,
    ));
    assert_eq!(seen_made, bound);
    let seen_seat: SeatOf = done_as(vault.call_as(
        &member_company.key,
        verbs::SEAT_OF,
        &SeatOfArgs {
            agent: agent.person.0,
        },
        company,
    ));
    assert_eq!(
        (seen_seat.definition, seen_seat.version, seen_seat.seat),
        (saved.made.definition, 1, DEFAULT_SEAT)
    );

    // The bound agent itself (holding MEMBER at COMPANY) reads made_from and seat_of.
    let self_made: Vec<MadeSeen> = done_as(vault.call_as(
        &agent.key,
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: saved.made.definition,
        },
        company,
    ));
    assert_eq!(self_made, bound);

    // Elsewhere member and no-grant reader are refused at COMPANY, and see nothing at elsewhere.
    for key in [&member_elsewhere.key, &no_grant.key] {
        let made = vault.call_as(
            key,
            verbs::MADE_FROM,
            &MadeFromArgs {
                definition: saved.made.definition,
            },
            company,
        );
        assert!(matches!(made, CallAnswer::Refused { .. }), "{made:?}");
        let seat = vault.call_as(
            key,
            verbs::SEAT_OF,
            &SeatOfArgs {
                agent: agent.person.0,
            },
            company,
        );
        assert!(matches!(seat, CallAnswer::Refused { .. }), "{seat:?}");
    }
    let elsewhere_made = refusal_of(vault.call_as(
        &member_elsewhere.key,
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: saved.made.definition,
        },
        elsewhere(),
    ));
    assert_eq!(elsewhere_made.word, words::NO_SUCH_DEFINITION);
    let elsewhere_seat = refusal_of(vault.call_as(
        &member_elsewhere.key,
        verbs::SEAT_OF,
        &SeatOfArgs {
            agent: agent.person.0,
        },
        elsewhere(),
    ));
    assert_eq!(elsewhere_seat.word, words::NO_SUCH_AGENT);
}

/// Authority: `agentdef.bind` has no role preset (Owner by default). Admin, Member, Delegate,
/// no-Grant holders, and holders with `agentdef.bind` only at another place are all refused by
/// the Gate and create nothing. An explicit Owner Grant of `agentdef.bind` at COMPANY allows a
/// human holder to bind under normal Gate authority.
#[test]
fn holder_without_authority_is_refused_and_explicit_grant_works_under_normal_gate_authority() {
    let mut vault = installed();
    let company = vault.start_project("COMPANY", home_world());
    let target = vault.let_in_agent("Target Resident", Some(company));
    let saved = save_new(&mut vault, lead_definition("Lead", None), company);
    let args = BindArgs {
        agent: target.person.0,
        definition: saved.made.definition,
        version: 1,
    };

    let admin = vault.let_in("Company Admin", None);
    vault.give(
        Holder::person(admin.person),
        Some(roles::ADMIN),
        &[],
        Reach::At(company),
    );
    let member = vault.let_in("Company Member", Some(company));
    let delegate_agent = vault.let_in_agent("Delegate Agent", None);
    vault.give(
        Holder::person(delegate_agent.person),
        Some(roles::DELEGATE),
        &[],
        Reach::At(company),
    );
    let no_grant = vault.let_in("No Grant", None);
    let wrong_place = vault.let_in("Elsewhere Binder", None);
    vault.give(
        Holder::person(wrong_place.person),
        None,
        &[powers::BIND, powers::READ],
        Reach::At(elsewhere()),
    );

    for (label, key) in [
        ("admin preset", &admin.key),
        ("member preset", &member.key),
        ("delegate preset", &delegate_agent.key),
        ("no grant", &no_grant.key),
        ("bind only at elsewhere", &wrong_place.key),
    ] {
        let refused = refusal_of(vault.call_as(key, verbs::BIND, &args, company));
        assert!(
            refused.why.contains(powers::BIND.as_str())
                || refused.word == Name::new("grant.missing_power")
                || refused.word == Name::new("gate.outside_the_place"),
            "{label}: unexpected refusal {refused:?}"
        );
    }

    let made_before: Vec<MadeSeen> = vault.owner(
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: saved.made.definition,
        },
        company,
    );
    assert!(
        made_before.is_empty(),
        "no unauthorized call created a binding"
    );

    // Explicit Owner Grant for `agentdef.bind` at COMPANY (on a role Grant) allows the human
    // holder under normal Gate authority without any new approval or delegation machinery.
    vault.give(
        Holder::person(member.person),
        Some(roles::MEMBER),
        &[powers::BIND],
        Reach::At(company),
    );
    let delegated: Vec<MadeSeen> = done_as(vault.call_as(&member.key, verbs::BIND, &args, company));
    assert_eq!(delegated.len(), 1);
    assert_eq!(delegated[0].made, target.person.0);
    assert_eq!(delegated[0].by, member.person.0);
    assert_eq!(delegated[0].made_as, MadeAs::Resident);
}

/// Persistence: closing, reopening, and ticking the vault preserves the bound `made` row,
/// `made_from`, `seat_of`, and idempotent repeat behavior.
#[test]
fn binding_persists_across_vault_reopen_and_ticks() {
    let mut vault = installed();
    let company = vault.start_project("COMPANY", home_world());
    let agent = vault.let_in_agent("Persistent Lead", Some(company));
    let seat_name = Name::new("loop");
    let saved = save_new(
        &mut vault,
        lead_definition("Persistent Def", Some(seat_name.clone())),
        company,
    );

    let bound: Vec<MadeSeen> = vault.owner(
        verbs::BIND,
        &BindArgs {
            agent: agent.person.0,
            definition: saved.made.definition,
            version: 1,
        },
        company,
    );
    assert_eq!(bound.len(), 1);

    vault.reopen();
    vault.ticks(3);

    let made_after: Vec<MadeSeen> = vault.owner(
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: saved.made.definition,
        },
        company,
    );
    assert_eq!(made_after, bound, "made_from survives reopen and ticks");

    let seat_after: SeatOf = vault.owner(
        verbs::SEAT_OF,
        &SeatOfArgs {
            agent: agent.person.0,
        },
        company,
    );
    assert_eq!(
        seat_after,
        SeatOf {
            definition: saved.made.definition,
            version: 1,
            on: true,
            retired: false,
            seat: seat_name,
        }
    );

    // Repeat after reopen returns the exact persisted row without overwriting it.
    let repeat_after: Vec<MadeSeen> = vault.owner(
        verbs::BIND,
        &BindArgs {
            agent: agent.person.0,
            definition: saved.made.definition,
            version: 1,
        },
        company,
    );
    assert_eq!(repeat_after, bound);
}
