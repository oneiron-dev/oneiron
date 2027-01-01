//! Memory, Scope, Setting, Pack, Project and Schedule.
//!
//! The Gate judges the declared power at the act's place. Moves on existing
//! rows must check that this judgement covers the row (`inside_act_place`).
//! Pack declares its own install verbs in `core_pack::declaration_part`, so
//! `verbs` supplies their bodies and `declarations` omits the duplicate names.
//! Check-in owns the guarded effects.

use core_grant::HolderPerson;
#[path = "memory.rs"]
pub mod memory;
#[path = "memory_edit.rs"]
pub mod memory_edit;
#[path = "memory_read.rs"]
pub mod memory_read;
#[path = "pack.rs"]
pub mod pack;
#[path = "project.rs"]
pub mod project;
#[path = "schedule.rs"]
pub mod schedule;
#[path = "scope.rs"]
pub mod scope;
#[path = "setting.rs"]
pub mod setting;

use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::register::{Name, Refusal};
use core_decls::grant::HolderKind;
use core_pack_api::{ActContext, EffectDecl, VerbDecl};
use core_people::{PersonId, PersonKind};
use core_rows::memory::{WriteContext, Writer, WriterClass};
use core_rows::scope::Place;
use core_rows::store::{Batch, KindDecl};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Every verb of part A, with its body.
pub(crate) fn verbs() -> Vec<CoreVerb> {
    [
        memory::verbs(),
        scope::verbs(),
        setting::verbs(),
        pack::verbs(),
        project::verbs(),
        schedule::verbs(),
    ]
    .concat()
}

/// Extend the test catalogue without declaring Pack's built-in verbs twice.
#[cfg(test)]
pub(crate) fn declarations() -> Vec<VerbDecl> {
    let packs: Vec<Name> = core_pack::declaration_part()
        .verbs
        .into_iter()
        .map(|v| v.name)
        .collect();
    verbs()
        .into_iter()
        .map(|v| v.decl)
        .filter(|d| !packs.contains(&d.name))
        .collect()
}

/// The effects part A's verbs reach that are named by a notion of part A. None of them is guarded;
/// the guarded ones are Check-in's.
pub fn effects() -> Vec<EffectDecl> {
    let plain = |name| EffectDecl {
        name,
        guarded: false,
    };
    vec![
        plain(memory::EFFECT_CONTENT),
        plain(scope::EFFECT_ROSTER),
        plain(scope::EFFECT_CONTACT_SCOPE),
        plain(setting::EFFECT_VALUE),
        plain(project::EFFECT_SEATS),
        plain(schedule::EFFECT_DUE),
    ]
}

/// The kinds of row part A writes that no notion gives as a `KindDecl`: Scope's.
pub fn kinds() -> Vec<KindDecl> {
    scope::kinds()
}

/// The purposes of the ids part A's bodies make.
pub fn purposes() -> Vec<Name> {
    vec![
        Name::new(scope::PURPOSE_ROOM.as_str()),
        Name::new(scope::PURPOSE_THREAD.as_str()),
    ]
}

/// The words a refusal of a body of part A can end in (besides the lower notions' own).
pub mod words {
    use core_base::register::Name;
    /// The verb's own form inside the frame does not decode.
    pub use core_gate_read::words::INPUT_UNREADABLE;
    /// The verb is made only by a person, and the proved actor is a machine or a pack.
    pub const ACTOR_NOT_A_PERSON: Name = Name::new("gate.actor_not_a_person");
    /// The proved person is not in the vault by People's part.
    pub const ACTOR_NOT_IN: Name = Name::new("gate.actor_not_in");
    /// The input names a kind of row this vault does not declare.
    pub const UNKNOWN_KIND: Name = Name::new("gate.unknown_kind");
    /// The row or the slot the input names sits outside the place the act was judged at.
    pub const OUTSIDE_THE_PLACE: Name = Name::new("gate.outside_the_place");
    /// A row of Scope's that the input names is not there.
    pub const NO_SUCH_ROSTER: Name = Name::new("gate.no_such_roster");
    /// A verb on one's own rows names a row someone else wrote.
    pub const NOT_OWN_ROW: Name = Name::new("gate.not_own_row");
    /// The core's delete, delete of one's own or archive names a row of a pack's own table: such a row is
    /// removed and archived by that pack's own verbs.
    pub const ROW_OF_A_PACKS_KIND: Name = Name::new("gate.row_of_a_packs_kind");
    /// A signed revision handed in names another signer than the proved actor.
    pub const SIGNER_NOT_ACTOR: Name = Name::new("gate.signer_not_actor");
    /// A key declared as an import admission (`core_decls::setting::is_import_settles_key`) is set or cleared only
    /// in the caller's own act: a body's call of the core's Setting verb there is refused.
    pub const ADMISSION_NOT_OWN_ACT: Name = Name::new("gate.admission_not_own_act");
    /// Grant names a pack by id and Setting by name; no value maps one to the other (TRIAL[verbs-a-9]).
    pub const PACK_ACTOR_UNNAMED: Name = Name::new("gate.pack_actor_unnamed");

    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        ACTOR_NOT_A_PERSON,
        ACTOR_NOT_IN,
        UNKNOWN_KIND,
        OUTSIDE_THE_PLACE,
        NO_SUCH_ROSTER,
        NOT_OWN_ROW,
        SIGNER_NOT_ACTOR,
        PACK_ACTOR_UNNAMED,
        ROW_OF_A_PACKS_KIND,
        ADMISSION_NOT_OWN_ACT,
    ];
}

pub fn words() -> Vec<Name> {
    words::ALL.to_vec()
}

/// The arguments inside the frame of an input, read as the verb's declaration says: a frame that
/// lacks what the declaration reads, or carries what it does not, is refused (`pack.input_frame`).
pub(crate) fn frame_args(
    decl: &VerbDecl,
    cx: &ActContext,
    input: &[u8],
) -> Result<Vec<u8>, Refusal> {
    Ok(core_pack_api::read_input(decl, &cx.place, input)?.args)
}

/// The verb's own form, decoded with postcard from the frame's arguments.
pub(crate) fn args<T: DeserializeOwned>(
    decl: &VerbDecl,
    cx: &ActContext,
    input: &[u8],
) -> Result<T, Refusal> {
    let bytes = frame_args(decl, cx, input)?;
    postcard::from_bytes(&bytes).map_err(|_| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            format!(
                "the input of {} is not of its form {}",
                decl.name, decl.input
            ),
        )
    })
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value)
        .expect("an output form holds ids, names, numbers, text and lists, which always encode")
}

pub(crate) fn answer<T: Serialize>(output: &T, batch: Batch) -> CoreAnswer {
    CoreAnswer {
        output: encode(output),
        batch,
        acts: Vec::new(),
    }
}

/// The answer of a read: its output and an empty batch (the Gate refuses a read that wrote,
/// `gate.read_wrote`).
pub(crate) fn read_answer<T: Serialize>(output: &T) -> CoreAnswer {
    answer(output, Batch::new())
}

/// The proved actor as a person of the vault, with People's kind for it.
pub(crate) fn person_of(
    cx: &ActContext,
    facts: &CoreFacts<'_>,
) -> Result<(PersonId, PersonKind), Refusal> {
    let person = cx.actor.as_person().ok_or_else(|| {
        Refusal::new(
            words::ACTOR_NOT_A_PERSON,
            "only a person of the vault makes this move",
        )
    })?;
    let people = &facts.folded.people;
    match people.kind(&person) {
        Some(kind) if people.is_in(&person) => Ok((person, kind)),
        _ => Err(Refusal::new(
            words::ACTOR_NOT_IN,
            "the proved person is not in the vault",
        )),
    }
}

/// Who writes a row, as Memory's content trust needs it: the proved actor's id (the id the Gate
/// stamps), and its class from People's part, never from the input (memory-1).
// TRIAL[verbs-a-2]: a machine or a pack acting under its own Grant writes as "outside the vault's people"; the design names only humans, agents and outside writers.
pub(crate) fn writer_of(cx: &ActContext, facts: &CoreFacts<'_>) -> Result<Writer, Refusal> {
    let class = match cx.actor.kind {
        HolderKind::Person => match person_of(cx, facts)?.1 {
            PersonKind::Human => WriterClass::Human,
            PersonKind::Agent => WriterClass::Agent,
        },
        HolderKind::Machine | HolderKind::Pack => WriterClass::Outside,
    };
    Ok(Writer {
        id: cx.actor.id,
        class,
    })
}

/// What the Gate hands every write of Memory: the writer and the act's moment on the recording clock.
pub(crate) fn write_context(
    cx: &ActContext,
    facts: &CoreFacts<'_>,
) -> Result<WriteContext, Refusal> {
    Ok(WriteContext {
        writer: writer_of(cx, facts)?,
        at: cx.at,
    })
}

/// A move on a row that is there: the row must sit inside the place the act was judged at, so the
/// power judged there covers it.
// TRIAL[verbs-a-3]: `PlaceFrom` cannot say "the place of the row the input names"; the verb reads its place from the frame and the body checks the row sits inside it.
pub(crate) fn inside_act_place(cx: &ActContext, row_place: &Place) -> Result<(), Refusal> {
    if row_place.is_inside(&cx.place) {
        Ok(())
    } else {
        Err(Refusal::new(
            words::OUTSIDE_THE_PLACE,
            "the row named sits outside the place the act was judged at",
        ))
    }
}

/// The declaration of a kind of row in force in this vault.
pub(crate) fn kind_decl<'f>(facts: &CoreFacts<'f>, kind: &Name) -> Result<&'f KindDecl, Refusal> {
    facts.tables.kinds.get(kind).ok_or_else(|| {
        Refusal::new(
            words::UNKNOWN_KIND,
            format!("no kind {kind} is declared in this vault"),
        )
    })
}

// ---------------------------------------------------------------------------------------------
// Tests: the declarations pass a pack's checks; a test bench for the bodies
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
pub(crate) mod testing {
    //! Build real tables and run registered bodies on an in-memory Store.

    use super::memory::{PUT_ENTITY, PutEntityInput, PutRecordInput, SearchQuery};
    use crate::types::{CoreAnswer, CoreFacts, CoreVerb, ReadState, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::{Name, Refusal};
    use core_checkin::GuardedEffect;
    use core_decls::grant::{GrantBasis, Holder};
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};
    use core_gate_read::folded::Folded;
    use core_grant::HolderPerson;
    use core_pack::Tables;
    use core_pack_api::{ActContext, ActInput, Declaration, EffectDecl, PlaceFrom};
    use core_people::{PersonId, PersonKind};
    use core_rows::memory::{Source, TABLE_RECORD};
    use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window};
    use core_rows::store::{Batch, Change, DocumentForm, KindDecl, Shape, Stamp};
    use core_store::{Snapshot, Store, WriteHandle};
    use serde::Serialize;
    use serde::de::DeserializeOwned;

    const P: Purpose = Purpose::new("test.verbs_a");
    pub(crate) fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    pub(crate) fn world() -> Place {
        Place::whole_world(id("world"))
    }

    pub(crate) fn text_query(text: &str, limit: u32) -> SearchQuery {
        SearchQuery {
            words: Some(text.into()),
            vector: None,
            tables: vec![TABLE_RECORD],
            limit,
            inside: Vec::new(),
        }
    }

    pub(crate) fn entity_input(kind: Name, label: &str) -> PutEntityInput {
        PutEntityInput {
            kind,
            origin: Vec::new(),
            label: label.into(),
            fields: Default::default(),
            level: 0,
            written_from: Vec::new(),
        }
    }

    pub(crate) fn record_input(text: &str, source: Source) -> PutRecordInput {
        PutRecordInput {
            kind: core_memory::shapes::KIND_RECORD,
            text: text.into(),
            fields: Default::default(),
            source,
            level: 0,
            written_from: Vec::new(),
            origin: Vec::new(),
            occurred: None,
        }
    }

    pub(crate) fn project(name: &str) -> Place {
        Place {
            project: core_rows::scope::Axis::One(id(name)),
            ..world()
        }
    }

    pub(crate) fn project_birth(
        view: &dyn core_rows::store::View,
        folded: &Folded,
        owner: PersonId,
        project: core_project::ProjectId,
        world: Id,
        seats: core_project::Seats,
    ) -> (Place, Batch) {
        use core_project::{Handed, Revision, RevisionKind, SignedRevision, Slice};
        let place = core_project::revision::place_of(project, world);
        let birth = Revision {
            project,
            kind: RevisionKind::Birth,
            follows: None,
            seats: core_project::normalized(&seats),
            goal: None,
            home_room: core_project::revision::home_room_of(project),
            place,
            slice: Slice::whole(),
            at: Moment(1),
        };
        let revision = SignedRevision::unsigned(birth, owner);
        let handed = Handed::new(&folded.people, [owner], false);
        let rows = core_project::moves::receive(view, &revision, &handed).unwrap();
        (place, rows)
    }

    pub(crate) fn direct_basis(folded: &Folded, actor: &Holder) -> GrantBasis {
        if !actor
            .as_person()
            .is_some_and(|p| core_grant::is_owner(p, &folded.grant, &folded.people))
        {
            return GrantBasis::None;
        }
        let standing = folded.grant.standing_of(actor);
        let grant = standing
            .into_iter()
            .find(|g| core_grant::judge::is_owner_grant(g))
            .unwrap();
        GrantBasis::Owner { grant: grant.id }
    }

    pub(crate) fn registered(verb: &Name) -> CoreVerb {
        crate::core_body::all()
            .into_iter()
            .find(|v| &v.decl.name == verb)
            .unwrap_or_else(|| panic!("unregistered core verb {verb}"))
    }

    pub(crate) const KIND_NOTE: Name = Name::new("memory.trial_note");
    pub(crate) const KEY_CAP: Name = Name::new("setting.trial_cap");
    pub(crate) const KEY_LOCAL: Name = Name::new("setting.trial_local");

    pub(crate) fn put_together(
        core: &Declaration,
        compiled: &[Declaration],
    ) -> Result<Tables, Refusal> {
        core_pack::put_together_with(
            core,
            compiled,
            &core_machine::settings::supplied_rules(core_pack::CORE),
        )
    }

    pub(crate) fn core_declaration() -> Declaration {
        let mut d = core_pack::declaration_part();
        d.verbs.extend(super::declarations());
        d.effects.extend(super::effects());
        d.effects
            .extend(GuardedEffect::ALL.iter().map(|g| EffectDecl {
                name: g.name(),
                guarded: true,
            }));
        // pack.give_grant uses the Grant effect and undo verb from part B.
        d.effects.push(EffectDecl {
            name: crate::core_body::part_b::effects::GRANTS,
            guarded: false,
        });
        d.verbs.extend(
            crate::core_body::part_b::grant::verbs()
                .into_iter()
                .map(|v| v.decl)
                .filter(|v| v.name == crate::core_body::part_b::grant::TAKE_BACK),
        );
        d.kinds.extend(core_memory::kinds());
        d.kinds.extend(super::kinds());
        let mut note = KindDecl::new(
            KIND_NOTE,
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        );
        note.indexed.words = true;
        d.kinds.push(note);
        d.words.error_words.extend(super::words());
        d.words.purposes.extend(super::purposes());
        d.keys.push(
            KeyDecl::new(
                KEY_CAP,
                Value::Int(10),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]),
        );
        d.keys.extend(core_machine::settings::setting_keys());
        d.keys.extend(core_project::setting_keys());
        d.keys.push(
            KeyDecl::new(
                KEY_LOCAL,
                Value::Bool(true),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Machine])
            .sync(Sync::Install),
        );
        d
    }

    pub(crate) struct Bench {
        pub(crate) store: Store,
        handle: WriteHandle,
        pub(crate) folded: Folded,
        pub(crate) tables: Tables,
        pub(crate) machine: Id,
        pub(crate) copy: Id,
        pub(crate) signer: Option<core_secret::PublicKey>,
        pub(crate) called_by: Option<Name>,
        /// Override the Gate’s computed scope only for explicit visibility cases.
        pub(crate) scope: Option<core_rows::scope::ScopeValue>,
        pub(crate) large_bytes_of:
            Box<dyn Fn(&core_rows::store::RowKey) -> Vec<core_rows::store::BlobHash>>,
        person_labels_of:
            Box<dyn Fn(&core_people::PersonId) -> Option<(Option<String>, Vec<String>)>>,
        pub(crate) n: u64,
    }

    impl Bench {
        pub(crate) fn new() -> Bench {
            Bench::of(&core_declaration())
        }

        pub(crate) fn of(declaration: &Declaration) -> Bench {
            let tables = put_together(declaration, &[])
                .expect("the core's declaration for the tests puts together");
            let (store, handle) = Store::open_in_memory();
            let store_for_labels = store.clone();
            let mut b = Bench {
                store,
                handle,
                folded: Folded::empty(),
                tables,
                machine: id("machine"),
                copy: id("copy"),
                signer: None,
                called_by: None,
                scope: None,
                large_bytes_of: Box::new(|_| Vec::new()),
                person_labels_of: Box::new(move |person| {
                    core_gate_read::types::person_labels_of(&store_for_labels.snapshot(), person)
                }),
                n: 1,
            };
            let defaults = core_setting::first_commit(&b.tables.keys);
            b.apply(id("core"), defaults)
                .expect("the defaults land on an empty store");
            b
        }

        pub(crate) fn with_owner(mut self) -> (Self, Holder) {
            let owner = self.person("owner", PersonKind::Human);
            self.owner(owner);
            (self, owner)
        }

        pub(crate) fn person(&mut self, name: &str, kind: PersonKind) -> Holder {
            let p = PersonId(id(name));
            self.folded.people.admit(p, kind);
            Holder::person(p)
        }

        pub(crate) fn owner(&mut self, owner: Holder) {
            let person = owner.as_person().expect("an Owner is a person");
            let (part, _) = core_grant::rows::first_commit(
                person,
                Vec::new(),
                [0; 32],
                &world(),
                id("receipt"),
                &self.folded.people,
            )
            .expect("the first Grants are made");
            self.folded.grant = part.into();
        }

        pub(crate) fn view(&self) -> Snapshot {
            self.store.snapshot()
        }

        pub(crate) fn now(&self) -> Moment {
            Moment(self.n)
        }

        pub(crate) fn visible_to(&self, who: Holder, place: Place, floor: u8) -> ScopeValue {
            ScopeValue {
                reader: who.id,
                at: self.now(),
                sights: vec![Sight {
                    place,
                    window: Window::ALWAYS,
                    floor,
                }],
            }
        }

        pub(crate) fn vault_value(&self, key: &Name) -> Value {
            core_setting::value_in_force(
                &self.view(),
                &self.tables.keys,
                key,
                &core_setting::ReadAt::vault(),
            )
            .unwrap()
            .value
        }

        pub(crate) fn give(
            &mut self,
            by: Holder,
            holder: Holder,
            powers: impl IntoIterator<Item = Name>,
            reach: core_grant::Reach,
        ) {
            let give = core_grant::fold::Give::new(
                holder,
                None,
                powers.into_iter().collect(),
                reach,
                core_grant::GrantKind::Ordinary,
            );
            self.change_grants(by, &crate::core_body::part_b::grant::GIVE, &give);
        }

        pub(crate) fn change_grants(&mut self, by: Holder, verb: &Name, args: &impl Serialize) {
            self.call(verb, by, world(), args).unwrap();
            let (grants, unreadable) = core_grant::rows::part_from_rows(&self.view());
            assert!(unreadable.is_empty());
            self.folded.grant = grants.into();
        }

        pub(crate) fn apply(&mut self, who: Id, batch: Batch) -> Result<(), Refusal> {
            if batch.is_empty() && batch.expects.is_empty() {
                return Ok(());
            }
            let stamp = Stamp {
                who,
                when: Moment(self.n),
                basis: id(&format!("act {}", self.n)),
                machine: self.machine,
            };
            self.handle
                .apply(Change::from_batch(batch, &stamp))
                .map(|_| ())
        }

        #[track_caller]
        pub(crate) fn ask<T: DeserializeOwned>(
            &mut self,
            verb: &Name,
            actor: Holder,
            place: Place,
            args: &impl Serialize,
        ) -> T {
            output(&self.call(verb, actor, place, args).unwrap())
        }

        pub(crate) fn note(
            &mut self,
            owner: Holder,
            origin: &[u8],
            label: &str,
        ) -> core_rows::memory::EntityId {
            let args = PutEntityInput {
                origin: origin.to_vec(),
                ..entity_input(KIND_NOTE, label)
            };
            let key: core_rows::store::RowKey = self.ask(&PUT_ENTITY, owner, world(), &args);
            let entity = core_memory::entity_id(&KIND_NOTE, origin);
            assert_eq!(key, core_memory::entity_key(entity));
            entity
        }

        pub(crate) fn call<A: Serialize>(
            &mut self,
            verb: &Name,
            actor: Holder,
            place: Place,
            args: &A,
        ) -> Result<CoreAnswer, Refusal> {
            self.call_raw(
                verb,
                actor,
                place,
                postcard::to_allocvec(args).expect("test arguments encode"),
            )
        }

        pub(crate) fn framed(
            &self,
            v: &crate::types::CoreVerb,
            actor: Holder,
            place: Place,
            args: Vec<u8>,
        ) -> (Vec<u8>, ActContext) {
            let frame = ActInput {
                place: (v.decl.place == PlaceFrom::Input).then_some(place),
                args,
                ..ActInput::default()
            };
            let cx = ActContext {
                actor,
                for_whom: actor,
                place,
                settings: [(core_grant::KEY_ROLE_TABLE, core_grant::default_role_table())]
                    .into_iter()
                    .collect(),
                at: Moment(self.n),
                act: id(&format!("act {}", self.n)),
                scope: self
                    .scope
                    .clone()
                    .unwrap_or_else(|| self.scope_the_gate_hands(&actor, &place)),
            };
            (frame.encode(), cx)
        }

        pub(crate) fn indexed(mut self) -> Self {
            self.handle.set_kinds(&self.tables.kinds).unwrap();
            self
        }

        pub(crate) fn read_state(&self) -> ReadState {
            let facts = self.facts();
            ReadState {
                snapshot: self.view(),
                folded: self.folded.clone().into(),
                tables: self.tables.clone().into(),
                verbs: Default::default(),
                copy: facts.copy,
                machine: self.machine,
                times: facts.times,
            }
        }

        pub(crate) fn scope_the_gate_hands(
            &self,
            actor: &Holder,
            place: &Place,
        ) -> core_rows::scope::ScopeValue {
            let read = self.read_state();
            crate::judge::scope_of(&read, actor, &core_grant::default_role_table())
                .value_over(&[place.world].into_iter().collect())
        }

        pub(crate) fn facts(&self) -> CoreFacts<'_> {
            CoreFacts {
                folded: &self.folded,
                tables: &self.tables,
                machine: self.machine,
                copy: core_rows::replica::CopyState {
                    storage: self.copy,
                    joined: true,
                },
                times: Times {
                    recording: Moment(self.n),
                    authority: Moment(self.n),
                },
                signer: self.signer,
                large_bytes_of: &*self.large_bytes_of,
                parent_fields: &[],
                called_by: self.called_by.as_ref(),
                children_in_vault: &|_, _| Vec::new(),
                live_held_of: &|_| Ok(std::collections::BTreeSet::new()),
                grant_basis: GrantBasis::None,
                heard_rows: None,
                person_labels_of: &*self.person_labels_of,
            }
        }

        pub(crate) fn grant_basis(&self, actor: &Holder) -> GrantBasis {
            direct_basis(&self.folded, actor)
        }

        pub(crate) fn reaches<A: Serialize>(
            &self,
            verb: &Name,
            actor: Holder,
            place: Place,
            args: &A,
        ) -> Vec<Name> {
            self.reaches_raw(
                verb,
                actor,
                place,
                postcard::to_allocvec(args).expect("test arguments encode"),
            )
        }

        pub(crate) fn reaches_raw(
            &self,
            verb: &Name,
            actor: Holder,
            place: Place,
            args: Vec<u8>,
        ) -> Vec<Name> {
            let v = registered(verb);
            let (frame, cx) = self.framed(&v, actor, place, args);
            let snap = self.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let facts = CoreFacts {
                grant_basis: self.grant_basis(&actor),
                live_held_of: &live_held_of,
                ..self.facts()
            };
            crate::core_body::reaches(verb, &cx, &snap, &frame, &facts)
                .expect("the reach is answered")
                .into_iter()
                .collect()
        }

        pub(crate) fn call_raw(
            &mut self,
            verb: &Name,
            actor: Holder,
            place: Place,
            args: Vec<u8>,
        ) -> Result<CoreAnswer, Refusal> {
            self.call_raw_as(verb, actor, place, args, self.grant_basis(&actor))
        }

        pub(crate) fn call_raw_as(
            &mut self,
            verb: &Name,
            actor: Holder,
            place: Place,
            args: Vec<u8>,
            grant_basis: GrantBasis,
        ) -> Result<CoreAnswer, Refusal> {
            self.n += 1;
            let v = registered(verb);
            let (frame, cx) = self.framed(&v, actor, place, args);
            let snap = self.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let facts = CoreFacts {
                grant_basis,
                live_held_of: &live_held_of,
                ..self.facts()
            };
            let out = (v.run)(&cx, &snap, &frame, &facts)?;
            if !v.decl.is_write() {
                assert_eq!(
                    out.batch,
                    Batch::new(),
                    "the read {verb} answers with an empty batch"
                );
                assert!(
                    out.acts.is_empty(),
                    "the read {verb} asks for no signed act"
                );
            }
            self.apply(actor.id, out.batch.clone())?;
            Ok(out)
        }
    }

    pub(crate) fn output<T: DeserializeOwned>(answer: &CoreAnswer) -> T {
        postcard::from_bytes(&answer.output).expect("the output decodes as its form")
    }

    /// The refusal of an answer that must be one, with exactly this word.
    #[track_caller]
    pub(crate) fn refused_with<T: std::fmt::Debug>(r: Result<T, Refusal>, word: Name) -> Refusal {
        let refusal = r.unwrap_err();
        assert_eq!(refusal.word, word);
        refusal
    }
}

#[cfg(test)]
mod tests {
    use super::testing::core_declaration;
    use core_base::register::Name;
    use core_checkin::{GuardedEffect, act_classes};
    use core_decls::setting::Loss;
    use core_pack::validate;
    use core_pack_api::Access;
    use std::collections::BTreeSet;

    #[test]
    fn every_declaration_of_part_a_passes_the_checks_a_packs_would() {
        let core = core_declaration();
        validate(&core).expect("the core's declaration with part A's verbs validates");
        let tables = crate::core_body::part_a::testing::put_together(&core, &[])
            .expect("and puts together: every undo verb and effect it names is declared");
        for v in super::verbs() {
            let entry = tables
                .verbs
                .get(&v.decl.name)
                .expect("every verb of part A is in the table of verbs");
            assert_eq!(
                entry.decl, v.decl,
                "the table holds the declaration the body is run under"
            );
            assert_eq!(tables.verbs.owner_of(&v.decl.name), Some(&core_pack::CORE));
        }
    }

    #[test]
    fn packs_own_part_names_only_classes_check_in_declares() {
        // TRIAL[verbs-a-4]: Pack's install verbs named `checkin.reversible_work`, a class Check-in does not have (its class is `checkin.class.reversible_work`); nothing in the build checked it. Three builders found it; the lead mended the name. A class is still a bare name the build does not check.
        let known: BTreeSet<Name> = act_classes().into_iter().map(|c| c.class).collect();
        let named: Vec<Name> = core_pack::declaration_part()
            .verbs
            .into_iter()
            .filter_map(|v| match v.access {
                Access::Write { class, .. } => Some(class),
                Access::Read => None,
            })
            .collect();
        assert!(!named.is_empty() && named.iter().all(|c| known.contains(c)));
    }

    #[test]
    fn erase_reaches_the_guarded_effect_and_the_loss_of_data_with_no_copy() {
        let tables = crate::core_body::part_a::testing::put_together(&core_declaration(), &[])
            .expect("puts together");
        let erase = tables
            .verbs
            .get(&super::memory::ERASE)
            .expect("the erase is declared");
        assert!(
            erase
                .decl
                .effects
                .iter()
                .any(|e| GuardedEffect::of_name(e) == Some(GuardedEffect::Erase))
        );
        assert!(erase.decl.losses.contains(&Loss::DataWithNoCopy));
        assert!(
            erase.holds_on_silence,
            "an erase says it cannot be undone, so it holds on silence"
        );
        let effect = tables
            .effects
            .get(&core_checkin::effects::ERASE)
            .expect("the guarded effect is declared");
        assert!(effect.guarded);
        let Access::Write { class, .. } = &erase.decl.access else {
            panic!("an erase writes")
        };
        assert_eq!(class, &core_checkin::classes::ERASE);
    }

    #[test]
    fn every_read_of_part_a_shows_only_to_the_caller_and_reaches_nothing() {
        for d in super::declarations().into_iter().filter(|d| !d.is_write()) {
            assert!(
                d.effects.is_empty() && d.losses.is_empty() && d.money.is_none(),
                "{}",
                d.name
            );
            assert_eq!(d.shows_to, core_pack_api::ShownTo::Caller);
        }
    }
}
