//! People, Grant, Machine, Secret, Line, Check-in, Replica and Vault.
//!
//! The Gate signs, appends and folds drafts in the order a body returns them.
//! Operations needing a keystore, a whole snapshot or a signature before they
//! can prepare rows use a separate entry point. Their registered bodies return
//! [`words::BODY_NEEDS_HANDLE`] or [`words::BODY_NEEDS_SIGNED_ACT`].
//!
//! For use, lend and reveal the registered body discards the ticket. Only the
//! Gate can retain that ticket across the commit and deliver the bytes.

use crate::types::{ActDraft, CoreAnswer, CoreFacts, CoreVerb};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::Loss;
use core_grant::HolderPerson;
use core_pack_api::{Access, ActContext, EffectDecl, Undo, VerbDecl};
use core_people::PersonId;
use core_rows::scope::Place;
use core_rows::store::Batch;
use core_scope::ParentChain;
use serde::Serialize;

// Each slice lists its verbs and only the forms it introduces ("name" => Rust type).
macro_rules! grant_group {
    ([$($verb:expr),* $(,)?], [$($name:literal => $ty:ty),* $(,)?]) => {
        pub(crate) fn verbs() -> Vec<super::CoreVerb> {
            vec![$($verb),*]
        }

        pub(crate) fn forms(_w: &mut impl core_pack_api::forms::FormWalker) {
            $(
                _w.form::<$ty>(super::Name::new($name));
            )*
        }
    };
}

// The notions' files sit beside this one in `core_body/`.
#[path = "act_switch.rs"]
pub mod act_switch;
#[path = "checkin.rs"]
pub mod checkin;
#[path = "grant.rs"]
pub mod grant;
#[path = "grant_hosted_guests.rs"]
pub mod grant_hosted_guests;
#[path = "grant_pact_disconnect.rs"]
pub mod grant_pact_disconnect;
#[path = "grant_pact_resign.rs"]
pub mod grant_pact_resign;
#[path = "grant_pact_scoped.rs"]
pub mod grant_pact_scoped;
#[path = "line.rs"]
pub mod line;
#[path = "machine.rs"]
pub mod machine;
#[path = "oauth.rs"]
pub mod oauth;
#[path = "opening_request.rs"]
pub mod opening_request;
#[path = "pack_tap.rs"]
pub mod pack_tap;
#[path = "people.rs"]
pub mod people;
#[path = "replica.rs"]
pub mod replica;
#[path = "replica_versions.rs"]
pub mod replica_versions;
#[path = "secret.rs"]
pub mod secret;
#[path = "vault.rs"]
pub mod vault;

/// Every verb of part B, notion by notion.
pub(crate) fn verbs() -> Vec<CoreVerb> {
    let mut all = Vec::new();
    all.extend(people::verbs());
    all.extend(grant::verbs());
    all.extend(grant_pact_resign::verbs());
    all.extend(grant_pact_scoped::verbs());
    all.extend(grant_hosted_guests::verbs());
    all.extend(grant_pact_disconnect::verbs());
    all.extend(act_switch::verbs());
    all.extend(machine::verbs());
    all.extend(secret::verbs());
    all.extend(line::verbs());
    all.extend(checkin::verbs());
    all.extend(oauth::verbs());
    all.extend(opening_request::verbs());
    all.extend(replica::verbs());
    all.extend(replica_versions::verbs());
    all.extend(vault::verbs());
    all.extend(pack_tap::verbs());
    all
}

/// The Gate's refusal words from part B. The core verbs declare the OAuth refusal separately.
pub mod words {
    use core_base::register::Name;
    /// The input's frame or its arguments do not decode as the verb's input form.
    pub use core_gate_read::judge::words::INPUT_UNREADABLE;
    /// The lower move needs a handle the body form does not hand (the keystore, a key, a file key,
    /// a whole view): the Gate runs it as a step of its own (see the module head).
    pub const BODY_NEEDS_HANDLE: Name = Name::new("gate.body_needs_handle");
    /// The rows of this act need a signed act the Gate has not made yet (signed, not appended).
    pub const BODY_NEEDS_SIGNED_ACT: Name = Name::new("gate.body_needs_signed_act");
    /// The answer would carry an act already signed by someone else, which `CoreAnswer` cannot.
    pub const ANSWER_CANNOT_CARRY_SIGNED_ACT: Name =
        Name::new("gate.answer_cannot_carry_signed_act");
    /// The act is a signed act of the authority log, and the vault has no root.
    pub const NEEDS_ROOT: Name = Name::new("gate.needs_root");
    /// The verb acts for a person, and the actor is a machine or a pack.
    pub use crate::core_body::part_a::words::ACTOR_NOT_A_PERSON;
    /// The row the input names is not on this machine, or does not read.
    pub const ROW_MISSING: Name = Name::new("gate.row_missing");
    /// Only the person themself leaves.
    pub const LEAVE_IS_OWN: Name = Name::new("gate.leave_is_own");
    /// An ask is let go only once the cutoff its asker set has come.
    pub const CUTOFF_NOT_COME: Name = Name::new("gate.cutoff_not_come");
    /// The machine the input names is not a machine of the vault.
    pub const MACHINE_NOT_IN: Name = Name::new("gate.machine_not_in");
    /// The Owner role is given only by `grant.make_owner`, which declares the hand-over of ownership.
    pub const OWNER_ROLE_OWN_VERB: Name = Name::new("gate.owner_role_by_its_own_verb");
    /// A read the vault's Owner alone is given, asked by someone else (`vault.receipts` gives others an empty page).
    pub const OWNERS_ONLY: Name = Name::new("gate.owners_only");

    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        BODY_NEEDS_HANDLE,
        BODY_NEEDS_SIGNED_ACT,
        ANSWER_CANNOT_CARRY_SIGNED_ACT,
        NEEDS_ROOT,
        ACTOR_NOT_A_PERSON,
        ROW_MISSING,
        LEAVE_IS_OWN,
        CUTOFF_NOT_COME,
        MACHINE_NOT_IN,
        OWNER_ROLE_OWN_VERB,
        OWNERS_ONLY,
    ];
}

pub fn words() -> Vec<Name> {
    words::ALL.to_vec()
}

/// Every write must name an effect (`pack.write_without_effect`). Check-in
/// supplies guarded effects separately.
pub mod effects {
    use core_base::register::Name;
    pub const ROSTER: Name = Name::new("people.roster");
    pub const KEYS: Name = Name::new("people.keys");
    pub const GRANTS: Name = Name::new("grant.grants");
    pub const MACHINES: Name = Name::new("machine.machines");
    pub const CUSTODY: Name = Name::new("secret.custody");
    /// A request that leaves the vault with a kept value placed in it.
    pub const OUTSIDE_USE: Name = Name::new("secret.outside_use");
    pub const LINES: Name = Name::new("line.lines");
    pub const OAUTH: Name = Name::new("mcp.connections");
    pub const ASKS: Name = Name::new("checkin.asks");
    pub const COPIES: Name = Name::new("replica.copies");
    /// The vault's rows leave as an archive. Both exports name it, so the door knows an export by what it reaches
    /// and can hand Check-in the Owner's own export (card T10) before a mode row is read. Not guarded.
    // The name is the seam's (`core_decls::checkin::effects::EXPORT`): an export's verb declares it; it is no guarded effect.
    pub const EXPORT: Name = core_decls::checkin::effects::EXPORT;
    pub const END: Name = Name::new("vault.end");
    pub const ROOT: Name = Name::new("vault.root");

    pub const ALL: &[Name] = &[
        ROSTER,
        KEYS,
        GRANTS,
        MACHINES,
        CUSTODY,
        OUTSIDE_USE,
        LINES,
        ASKS,
        OAUTH,
        COPIES,
        EXPORT,
        END,
        ROOT,
    ];
}

/// Part B's own effects as declarations (none of them guarded).
pub fn effect_decls() -> Vec<EffectDecl> {
    effects::ALL
        .iter()
        .map(|n| EffectDecl {
            name: n.clone(),
            guarded: false,
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Declarations
// ---------------------------------------------------------------------------------------------

/// A read under the named power.
pub(crate) fn read(name: Name, input: &'static str, output: &'static str, power: Name) -> VerbDecl {
    VerbDecl {
        power,
        ..VerbDecl::read(name, Name::new(input), Name::new(output))
    }
}

/// A write of a Check-in class, undone as said, reaching the effects and the losses given, under
/// the named power.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write(
    name: Name,
    input: &'static str,
    output: &'static str,
    class: Name,
    undo: Undo,
    effects: &[Name],
    losses: &[Loss],
    power: Name,
) -> VerbDecl {
    VerbDecl {
        access: Access::Write { class, undo },
        effects: effects.to_vec(),
        losses: losses.to_vec(),
        power,
        ..VerbDecl::read(name, Name::new(input), Name::new(output))
    }
}

// ---------------------------------------------------------------------------------------------
// What every body uses
// ---------------------------------------------------------------------------------------------

/// The verb's arguments: the frame's `args`, in the verb's own input form (postcard). The Gate
/// read the frame's place, audience and amount before the body ran (`core_pack_api::read_input`).
pub use core_gate_read::judge::args;

/// The output bytes of a body: its output form, in postcard.
pub fn output<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("an output of plain data encodes")
}

fn rows_only(batch: Batch) -> CoreAnswer {
    CoreAnswer {
        output: Vec::new(),
        batch,
        acts: Vec::new(),
    }
}

/// A lower crate's draft of a signed act (People's form, which Machine uses too) as the Gate's.
pub fn act(d: core_people::ActDraft) -> ActDraft {
    ActDraft {
        kind: d.kind,
        payload: d.payload,
    }
}

/// A draft of a signed act of the given kind.
pub(crate) fn draft<T: Serialize>(kind: Name, payload: &T) -> ActDraft {
    ActDraft {
        kind,
        payload: postcard::to_allocvec(payload).expect("a payload of plain data encodes"),
    }
}

/// The proved actor as a person.
pub fn person_of(cx: &ActContext) -> Result<PersonId, Refusal> {
    cx.actor.as_person().ok_or_else(|| {
        Refusal::new(
            words::ACTOR_NOT_A_PERSON,
            "this verb is a person's act, and the actor is a machine or a pack",
        )
    })
}

/// Pact and guest decisions require a direct call for self with Owner access (as well as the
/// verb's ordinary power).
fn pact_owner(cx: &ActContext, facts: &CoreFacts<'_>) -> Result<(), Refusal> {
    let _ = person_of(cx)?;
    if cx.actor == cx.for_whom && facts.called_by.is_none() && facts.grant_basis().is_granted() {
        Ok(())
    } else {
        Err(Refusal::new(
            words::OWNERS_ONLY,
            "only a vault Owner acting directly for themself may decide a pact or guest change",
        ))
    }
}

/// Refuses an act that is only a signed act when the vault has no root (step 2, 4.5 start C: with
/// no root nothing is signed and the parts are made from rows).
pub(crate) fn needs_root(verb: &Name, facts: &CoreFacts<'_>) -> Result<(), Refusal> {
    if facts.folded.rooted {
        Ok(())
    } else {
        Err(Refusal::new(
            words::NEEDS_ROOT,
            format!("{verb} is a signed act of the authority log, and this vault has no root yet"),
        ))
    }
}

/// The 32 bytes a move wants as a nonce or a challenge, from the act's own id.
// TRIAL[verbs-b-1]: a body has no randomness (rule 3); a nonce or a pairing challenge is taken from the act's id, which the host makes and which is unique per act (GA-3), but not secret.
pub fn bytes_of_act(cx: &ActContext) -> [u8; 32] {
    let stored = cx.act.to_stored();
    let mut out = [0u8; 32];
    out.copy_from_slice(&stored[1..]);
    out
}

/// The place of the rows of the whole vault.
// TRIAL[verbs-b-2]: `CoreFacts` hands no place for the whole vault (grant-2, vault-7, machine-12); Vault's log place stands in for it.
pub(crate) fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The chain of parents of a Grant's reach, for Grant's rule on one machine.
// TRIAL[verbs-b-3]: `CoreFacts` hands no `ParentChain`; the chain is the place alone, so a Grant at a parent project does not reach into a sub-project in a body's judgement.
pub(crate) fn chain_of(reach: &core_grant::Reach) -> ParentChain {
    match reach {
        core_grant::Reach::Vault => ParentChain::alone(vault_place()),
        core_grant::Reach::At(place) => ParentChain::alone(*place),
    }
}

/// The machine this body runs on, as Machine names it.
pub(crate) fn this_machine(facts: &CoreFacts<'_>) -> core_machine::MachineId {
    core_machine::MachineId(facts.machine)
}

/// The refusal of a declared verb whose body must run outside the `CoreVerbFn` form.
pub(crate) fn needs_handle(verb: &Name, handle: &str, instead: &str) -> Refusal {
    Refusal::new(
        words::BODY_NEEDS_HANDLE,
        format!(
            "{verb} needs {handle}, which a core verb's body is not handed; the Gate runs {instead} instead"
        ),
    )
}

/// The id of an act's receipt-to-be, for a lower move that keys a row by the act.
pub(crate) fn act_id(cx: &ActContext) -> Id {
    cx.act
}

#[cfg(test)]
pub(crate) mod testing {
    //! Run registered verbs without committing their answers automatically.
    use crate::types::{CoreAnswer, CoreFacts, CoreVerb, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::{Name, Refusal};
    use core_decls::grant::Holder;
    use core_gate_read::folded::Folded;
    use core_pack::Tables;
    use core_pack_api::{ActContext, BodyForm, Declaration, EffectDecl, Version};
    use core_people::{PersonId, PersonKind};
    use core_rows::scope::{Moment, Place};
    use core_rows::store::{Batch, Change, Committed, Stamp};
    use core_store::{Store, WriteHandle};
    use serde::Serialize;

    pub const P: Purpose = Purpose::new("gate.test");

    pub fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    pub fn person(s: &str) -> PersonId {
        PersonId(id(s))
    }
    pub fn place() -> Place {
        Place::whole_world(id("world"))
    }

    pub fn legacy_switch(verb: &str) -> core_decls::setting::KeyDecl {
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
        let key = core_decls::grant::owner_open_key(verb).unwrap();
        KeyDecl::new(
            key,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky()
    }

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(core_pack::CORE, Version::new(0, 0, 1));
        d.body = BodyForm::Compiled;
        d.verbs = super::verbs().into_iter().map(|v| v.decl).collect();
        d.effects = super::effect_decls();
        d.effects
            .extend(core_checkin::GuardedEffect::ALL.iter().map(|g| EffectDecl {
                name: g.name(),
                guarded: true,
            }));
        d.words.error_words = super::words();
        d.jobs = [
            core_gate_read::jobs::INVITATION_END,
            core_gate_read::jobs::WAY_BACK_LANDING,
        ]
        .into_iter()
        .map(|name| core_decls::schedule::JobDecl::new(name, core_decls::schedule::When::Deadline))
        .collect();
        d
    }

    pub fn tables() -> Tables {
        let mut core = declaration();
        core.keys = core_machine::settings::setting_keys();
        crate::core_body::part_a::testing::put_together(&core, &[])
            .expect("part B's declaration puts together alone")
    }

    type PersonLabelsOf = dyn Fn(&PersonId) -> Option<(Option<String>, Vec<String>)>;

    pub struct Bed {
        pub store: Store,
        pub handle: WriteHandle,
        pub folded: Folded,
        pub tables: Tables,
        pub machine: Id,
        pub at: u64,
        person_labels_of: Box<PersonLabelsOf>,
    }

    impl Bed {
        pub fn new() -> Bed {
            let (store, handle) = Store::open_in_memory();
            let store_for_labels = store.clone();
            Bed {
                store,
                handle,
                folded: Folded::empty(),
                tables: tables(),
                machine: id("machine one"),
                at: 100,
                person_labels_of: Box::new(move |person| {
                    core_gate_read::types::person_labels_of(&store_for_labels.snapshot(), person)
                }),
            }
        }
        pub fn with_owner(name: &str) -> Bed {
            let mut bed = Bed::new();
            bed.apply(Batch::new().put(core_rows::store::storage_id_draft(id("copy"), place())));
            let ann = person(name);
            let first = core_people::person::first_person(ann, PersonKind::Human, name, place());
            bed.apply(first);
            bed.folded.people = core_people::person::part_from_rows(&bed.store.snapshot()).into();
            let (grant, batch) = core_grant::rows::first_commit(
                ann,
                Vec::new(),
                [0; 32],
                &super::vault_place(),
                id("first"),
                &bed.folded.people,
            )
            .expect("the first commit's Grants");
            bed.apply(batch);
            bed.folded.grant = grant.into();
            bed
        }
        pub fn facts(&self) -> CoreFacts<'_> {
            CoreFacts {
                folded: &self.folded,
                tables: &self.tables,
                machine: self.machine,
                copy: core_rows::replica::CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                times: Times {
                    recording: Moment(self.at),
                    authority: Moment(self.at),
                },
                signer: None,
                large_bytes_of: &|_| Vec::new(),
                called_by: None,
                parent_fields: &[],
                children_in_vault: &|_, _| Vec::new(),
                live_held_of: &|_| Ok(std::collections::BTreeSet::new()),
                grant_basis: core_decls::grant::GrantBasis::None,
                heard_rows: None,
                person_labels_of: &*self.person_labels_of,
            }
        }
        pub fn grant_basis(&self, actor: PersonId) -> core_decls::grant::GrantBasis {
            crate::core_body::part_a::testing::direct_basis(&self.folded, &Holder::person(actor))
        }
        pub fn cx(&self, actor: PersonId, act: &str) -> ActContext {
            let mut settings = std::collections::BTreeMap::new();
            settings.insert(core_grant::KEY_ROLE_TABLE, core_grant::default_role_table());
            ActContext {
                actor: Holder::person(actor),
                for_whom: Holder::person(actor),
                place: place(),
                settings,
                at: Moment(self.at),
                act: id(act),
                // TRIAL[seam-T13]: this bench hands a body no scope, as the trial did; brief 21.
                scope: core_rows::scope::ScopeValue::nothing(actor.into(), Moment(self.at)),
            }
        }
        pub fn run<T: Serialize>(
            &self,
            verb: &CoreVerb,
            actor: PersonId,
            act: &str,
            a: &T,
        ) -> Result<CoreAnswer, Refusal> {
            let snapshot = self.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snapshot, row);
            let facts = CoreFacts {
                grant_basis: self.grant_basis(actor),
                live_held_of: &live_held_of,
                ..self.facts()
            };
            (verb.run)(&self.cx(actor, act), &snapshot, &frame(a), &facts)
        }
        pub fn apply(&mut self, batch: Batch) -> Committed {
            self.at += 1;
            let stamp = Stamp {
                who: id("who"),
                when: Moment(self.at),
                basis: id("basis"),
                machine: self.machine,
            };
            self.handle
                .apply(Change::from_batch(batch, &stamp))
                .expect("the batch applies")
        }
        pub fn give(&mut self, by: PersonId, holder: Holder, powers: &[Name], act: &str) {
            let give = core_grant::fold::Give::new(
                holder,
                None,
                powers.iter().cloned().collect(),
                core_grant::Reach::Vault,
                core_grant::GrantKind::Ordinary,
            );
            self.give_as(by, act, &give);
        }

        pub fn give_as(&mut self, by: PersonId, act: &str, give: &core_grant::fold::Give) {
            let given = self.run(&verb("grant.give"), by, act, give).unwrap();
            self.apply_grants(given.batch);
            self.folded
                .grant
                .import_role_table(&core_grant::default_role_table());
        }

        pub fn apply_grants(&mut self, batch: Batch) {
            self.apply(batch);
            let (part, unreadable) = core_grant::rows::part_from_rows(&self.store.snapshot());
            assert!(unreadable.is_empty());
            self.folded.grant = part.into();
        }

        pub fn owner_setting(&self, key: &Name, value: core_decls::setting::Value) -> Batch {
            core_setting::set_as(
                &self.store.snapshot(),
                &self.tables.keys,
                key,
                core_setting::SettingPlace::Vault,
                value,
                core_decls::setting::ChangeSigner::Owner,
                None,
            )
            .unwrap()
        }
    }

    pub fn frame<T: Serialize>(a: &T) -> Vec<u8> {
        proofs_host::openings::plain(a).encode()
    }

    pub fn verb(name: &str) -> CoreVerb {
        super::verbs()
            .into_iter()
            .find(|v| v.decl.name.as_str() == name)
            .unwrap_or_else(|| panic!("no verb {name}"))
    }

    pub fn word<T: std::fmt::Debug>(r: Result<T, Refusal>) -> Name {
        r.expect_err("a refusal").word
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;

    use core_pack_api::Access;

    #[test]
    fn every_class_is_one_of_checkins_classes() {
        for v in super::verbs() {
            if let Access::Write { class, .. } = &v.decl.access {
                assert!(
                    core_checkin::classes::ALL.contains(class),
                    "{} names the class {class}, which Check-in does not declare",
                    v.decl.name
                );
            }
        }
    }

    #[test]
    fn a_read_answers_no_batch() {
        let bed = Bed::with_owner("ann");
        for name in ["people.read", "grant.show", "machine.read", "vault.read"] {
            let v = verb(name);
            assert!(!v.decl.is_write());
            let a = bed
                .run(&v, person("ann"), "read", &())
                .expect("the read answers");
            assert!(a.batch.is_empty() && a.acts.is_empty(), "{name} wrote");
        }
    }
}
