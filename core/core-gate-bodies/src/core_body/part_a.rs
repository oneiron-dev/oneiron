//! The core's own verbs, part A: Memory, Scope, Setting, Pack, Project and Schedule (step 2, 4.1
//! rule 1: "A verb's body does not write ... The core's own verbs are declared like a pack's";
//! DESIGN.md "What a bare node can do", items 3, 5, 8 and 10; DESIGN.md 4.2 item 2).
//!
//! One file per notion. Each verb is a `core_pack_api::VerbDecl`, the form a pack's verb has, and a
//! body of the form [`CoreVerbFn`]: it reads the frame of its input as its declaration says
//! (`core_pack_api::read_input`), decodes its own form from the frame's arguments with postcard, calls
//! the lower notion's move with the view and the values of `ActContext` and `CoreFacts`, and answers
//! with a [`CoreAnswer`]. It never writes, never signs (a signed act is an `ActDraft`), never judges
//! a power: the Gate judged the declared power at the act's place before the body ran.
//!
//! Every row a body writes lands at the act's place; a move on a row that is already there names a
//! row inside the act's place, so the Gate's judgement at that place covers the row
//! ([`inside_act_place`]).
//!
//! For the builders of `tables.rs`, `verbs.rs` and `call.rs` (G2, G6), the functions of part A:
//! - [`verbs`]: every verb of part A with its body, for the table of verbs;
//! - [`declarations`]: the declarations to put into the core's own declaration `core`. Pack's seven
//!   install verbs are left out: `core_pack::declaration_part()` declares them, and [`verbs`] gives
//!   them bodies under that same declaration;
//! - [`effects`]: the effects part A's verbs reach that a notion of part A names. The guarded
//!   effects they reach are Check-in's names (`core_checkin::effects`); nobody below the Gate gives
//!   them as `EffectDecl`s, so G2 declares those (see `NOTES-VERBS-A.md`);
//! - [`kinds`]: Scope's three kinds as the Store's `KindDecl` (Scope cannot name the Store);
//! - [`words`] and [`purposes`]: the words a body of part A ends in, and the purposes of the ids it makes.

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
// Called by `tables.rs` and `verbs.rs` (G2) at the merge; until then only the tests call it.
#[allow(dead_code)]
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

/// The declarations part A adds to the core's own declaration: every verb of [`verbs`] but the
/// seven that `core_pack::declaration_part()` declares already.
#[allow(dead_code)]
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
#[allow(dead_code)]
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
#[allow(dead_code)]
pub fn kinds() -> Vec<KindDecl> {
    scope::kinds()
}

/// The purposes of the ids part A's bodies make.
#[allow(dead_code)]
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
    pub const INPUT_UNREADABLE: Name = Name::new("gate.input_unreadable");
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

/// Every word of [`words`], for the merge into the Gate's `words()`.
#[allow(dead_code)]
pub fn words() -> Vec<Name> {
    words::ALL.to_vec()
}

// ---------------------------------------------------------------------------------------------
// What every body of part A does the same way
// ---------------------------------------------------------------------------------------------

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

/// The answer of a write: its output and its batch.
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
    //! A bench for the bodies: a store in memory, a folded state and the tables of a core
    //! declaration put together as `tables.rs` would, and a call that frames the input, runs the
    //! body and applies its batch as the commit door would (`Change::from_batch`).

    use crate::types::{CoreAnswer, CoreFacts, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::{Name, Refusal};
    use core_checkin::GuardedEffect;
    use core_decls::grant::Holder;
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};
    use core_gate_read::folded::Folded;
    use core_grant::HolderPerson;
    use core_pack::Tables;
    use core_pack_api::{ActContext, ActInput, Declaration, EffectDecl, PlaceFrom};
    use core_people::{PersonId, PersonKind};
    use core_rows::scope::{Moment, Place};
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

    /// A kind of entity with a text document, declared by the core for the tests.
    pub(crate) const KIND_NOTE: Name = Name::new("memory.trial_note");
    /// A key of the vault that holds a cap (a smaller value is stricter), and one about a machine.
    pub(crate) const KEY_CAP: Name = Name::new("setting.trial_cap");
    pub(crate) const KEY_LOCAL: Name = Name::new("setting.trial_local");

    /// `core_pack::put_together` with the rules the notions below the Gate supply for the keys a test declaration
    /// takes (Machine's, `core_machine::settings::supplied_rules`), handed in as the core's as `tables.rs` hands them.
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

    /// The core's own declaration as `tables.rs` (G2) would put it together for part A: Pack's part,
    /// part A's verbs and effects, the nine guarded effects as Check-in names them, Memory's and
    /// Scope's kinds, part A's words, and two keys for the tests.
    pub(crate) fn core_declaration() -> Declaration {
        let mut d = core_pack::declaration_part();
        d.verbs.extend(super::declarations());
        d.effects.extend(super::effects());
        d.effects
            .extend(GuardedEffect::ALL.iter().map(|g| EffectDecl {
                name: g.name(),
                guarded: true,
            }));
        // The effect on Grant's rows that `pack.give_grant` reaches and the verb that undoes it:
        // part B declares both.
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
        // Machine's keys: a machine's level is set through `setting.set` too.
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
        /// The reader's scope the next contexts carry. None: the scope the Gate hands this actor at the place of the
        /// call, made by the Gate's own rule from the bench's folded state and rows ([`Bench::scope_the_gate_hands`]).
        pub(crate) scope: Option<core_rows::scope::ScopeValue>,
        /// The large bytes each row uses, as the Store would say (`blobs_of_row`): none, until a test names some.
        pub(crate) large_bytes:
            std::collections::BTreeMap<core_rows::store::RowKey, Vec<core_rows::store::BlobHash>>,
        large_bytes_of: Box<dyn Fn(&core_rows::store::RowKey) -> Vec<core_rows::store::BlobHash>>,
        person_labels_of:
            Box<dyn Fn(&core_people::PersonId) -> Option<(Option<String>, Vec<String>)>>,
        n: u64,
    }

    impl Bench {
        /// A vault with the core's tables and the accepted defaults of its keys (Setting's share of
        /// the first commit), and nobody in it yet.
        pub(crate) fn new() -> Bench {
            Bench::of(&core_declaration())
        }

        /// The same vault under a declaration a test extends (a key more).
        pub(crate) fn of(declaration: &Declaration) -> Bench {
            let tables = crate::core_body::part_a::testing::put_together(declaration, &[])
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
                scope: None,
                large_bytes: Default::default(),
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

        /// The row at `key` uses large bytes of this hash from now on, as the Store would say.
        pub(crate) fn uses_large_bytes(
            &mut self,
            key: &core_rows::store::RowKey,
            hash: core_rows::store::BlobHash,
        ) {
            self.large_bytes.entry(key.clone()).or_default().push(hash);
            let held = self.large_bytes.clone();
            self.large_bytes_of = Box::new(move |key| held.get(key).cloned().unwrap_or_default());
        }

        /// A person of the vault, admitted into People's part.
        pub(crate) fn person(&mut self, name: &str, kind: PersonKind) -> Holder {
            let p = PersonId(id(name));
            self.folded.people.admit(p, kind);
            Holder::person(p)
        }

        /// Makes `owner` the Owner of the vault in Grant's part (Grant's share of the first commit).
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

        /// Applies a batch as the commit door would: stamped with who and when.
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

        /// Calls a verb of part A with its arguments encoded with postcard.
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

        /// The input framed as the verb's declaration reads it, and the context of a call now.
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

        /// The scope the Gate's context carries for a call of `actor` alone at `place`, made by the Gate's own rule and
        /// not by one of the bench's: the reader the Gate's judgement makes of each holder (`judge::scope_of`: the Owner,
        /// the holder's standing Grants that give the read power, its rooms, threads and project seats) under the role
        /// table of the call (the one this bench puts in the context's settings), as a value over the world of the
        /// act's place. A holder with none of these is shown nothing, as at the Gate, so a body test cannot pass on a
        /// scope no caller is handed.
        // TRIAL[join-bench-context]: the step from the readers to the context's value (`Judged::reader_value`) is private to the Gate's judgement, so its two public halves are called here (`scope_of`, `Reader::value_over`); with one holder and no audience the meet (`met_into_one`) changes nothing. It goes when the judgement gives that step as one public function.
        pub(crate) fn scope_the_gate_hands(
            &self,
            actor: &Holder,
            place: &Place,
        ) -> core_rows::scope::ScopeValue {
            let read = crate::types::ReadState {
                snapshot: self.store.snapshot(),
                folded: std::sync::Arc::new(self.folded.clone()),
                tables: std::sync::Arc::new(self.tables.clone()),
                verbs: std::sync::Arc::default(),
                copy: core_rows::replica::CopyState {
                    storage: self.copy,
                    joined: true,
                },
                machine: self.machine,
                times: Times {
                    recording: Moment(self.n),
                    authority: Moment(self.n),
                },
            };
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
                called_by: None,
                children_in_vault: &|_, _| Vec::new(),
                live_held_of: &|_| Ok(std::collections::BTreeSet::new()),
                grant_basis: core_decls::grant::GrantBasis::None,
                heard_rows: None,
                person_labels_of: &*self.person_labels_of,
            }
        }

        pub(crate) fn grant_basis(&self, actor: &Holder) -> core_decls::grant::GrantBasis {
            if let Some(p) = actor.as_person()
                && core_grant::is_owner(p, &self.folded.grant, &self.folded.people)
            {
                let grant = self
                    .folded
                    .grant
                    .standing_of(actor)
                    .into_iter()
                    .find(|g| core_grant::judge::is_owner_grant(g))
                    .map(|g| g.id)
                    .unwrap_or_else(|| core_decls::grant::GrantId::of(&[b"bench-owner"]));
                core_decls::grant::GrantBasis::Owner { grant }
            } else {
                core_decls::grant::GrantBasis::None
            }
        }

        /// What a call of a verb of part A would reach beyond its declared effects, asked as the Gate's door asks.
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
            let v = super::verbs()
                .into_iter()
                .find(|v| &v.decl.name == verb)
                .expect("the verb is one of part A");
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

        /// Calls a verb of the core (part A's, or one of part B's that a test of part A needs, such as a give):
        /// frames the input as its declaration reads it, runs the body, and applies its batch. The answer comes
        /// back whole.
        pub(crate) fn call_raw(
            &mut self,
            verb: &Name,
            actor: Holder,
            place: Place,
            args: Vec<u8>,
        ) -> Result<CoreAnswer, Refusal> {
            self.n += 1;
            let v = crate::core_body::all()
                .into_iter()
                .find(|v| &v.decl.name == verb)
                .expect("the verb is one of the core's");
            let (frame, cx) = self.framed(&v, actor, place, args);
            let snap = self.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let facts = CoreFacts {
                grant_basis: self.grant_basis(&actor),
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

    #[test]
    fn bench_gives_direct_owner_access_only_to_owners() {
        use super::scope::{ContactSights, GIVE_CONTACT_SCOPE, MAKE_ROOM, Nothing};
        use super::testing::{Bench, id, output, world};
        use core_decls::grant::{GrantBasis, Holder};
        use core_pack_api::roster::{READ_ROSTER, ScopeRoster, ScopeRosterQuery};
        use core_people::PersonKind;
        use core_rows::scope::Window;

        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        let member = b.person("member", PersonKind::Human);
        b.owner(owner);
        let pack = Holder::pack(id("a pack"));
        let machine = Holder::machine(id("a machine"));

        assert_eq!(b.facts().grant_basis(), &GrantBasis::None);
        assert!(b.grant_basis(&owner).is_direct_owner());
        assert_eq!(b.grant_basis(&member), GrantBasis::None);
        assert_eq!(b.grant_basis(&pack), GrantBasis::None);
        assert_eq!(b.grant_basis(&machine), GrantBasis::None);

        let room: core_base::fingerprint::Id = output(
            &b.call(&MAKE_ROOM, member, world(), &Nothing)
                .expect("member makes a room"),
        );
        let roster: Option<ScopeRoster> = output(
            &b.call(
                &READ_ROSTER,
                owner,
                world(),
                &ScopeRosterQuery {
                    of: room,
                    within: Window::ALWAYS,
                    labels: false,
                },
            )
            .expect("owner reads roster from outside"),
        );
        assert_eq!(roster.expect("owner sees the room roster").members.len(), 1);

        let sights = ContactSights {
            contact: id("a contact"),
            sights: Vec::new(),
        };
        let refusal = b
            .call(&GIVE_CONTACT_SCOPE, member, world(), &sights)
            .expect_err("non-owner cannot give contact scope");
        assert_eq!(refusal.word, core_scope::words::NOT_THE_OWNER);
        b.call(&GIVE_CONTACT_SCOPE, owner, world(), &sights)
            .expect("owner gives contact scope when unrooted");
    }
}
