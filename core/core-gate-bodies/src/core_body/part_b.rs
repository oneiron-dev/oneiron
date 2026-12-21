//! The core's own verbs, part B: People, Grant, Machine, Secret, Line, Check-in, Replica, Vault
//! (step 2, 4.1 rule 1: "The core's own verbs are declared like a pack's"; DESIGN.md "What a bare
//! node can do", items 1, 2, 4, 6, 7 and 9).
//!
//! Each notion's file gives `pub(crate) fn verbs() -> Vec<CoreVerb>`: a declaration of the same
//! form a pack's verb has, and a body of the form `CoreVerbFn`. A body decodes its arguments from
//! the frame (`core_pack_api::ActInput::args`, postcard), calls the lower notion's move with the view
//! and the values of `ActContext` and `CoreFacts`, and answers rows wanted (a `Batch`) and the
//! signed acts it wants appended (`ActDraft`s, in the order the Gate must sign, append and fold
//! them). It never writes, never signs, never judges a power.
//!
//! For the next wave (G6 `call`, G7 `tick`/`effect`), the functions a body cannot be, because the
//! lower move needs a handle the fixed `CoreVerbFn` does not hand (the keystore, a key, a file key,
//! a whole view), or a signed act before its rows:
//! - `people::invite_draft` (sign the admission WITHOUT appending, then `InviteDraft::batch`);
//! - `secret::put_deposited`, `secret::rotate_deposited`, `secret::erase_rows` with `finish_erase_witnessed`;
//! - `secret::use_outside_body`, `secret::lend_outside_body`, `secret::reveal_outside_body` (the answer AND
//!   Secret's ticket, consumed after the commit: `broker::place`, `custody::hand_over` against `ProofOfCommit`);
//! - `replica::export_outside_body`, `replica::import_outside_body`, `replica::seal_image_outside_body`,
//!   `replica::hand_over_outside_body`, `replica::joined_after_signing`.
//!
//! Each such verb is still declared here. Where the move needs a handle or a signed act first, its
//! `CoreVerbFn` refuses with [`words::BODY_NEEDS_HANDLE`] or [`words::BODY_NEEDS_SIGNED_ACT`] and
//! names the function above; where the move gives a ticket, its `CoreVerbFn` gives the same rows
//! and drops the ticket, so no byte can leave through it.
#![allow(
    dead_code,
    reason = "reached only through `verbs()`, `words()` and `effect_decls()`, which G2's tables call at the merge, and the functions for G6 and G7 above"
)]

use core_grant::HolderPerson;
use crate::types::{ActDraft, CoreFacts, CoreVerb};
use core_base::fingerprint::Id;
use core_pack_api::{Access, ActContext, EffectDecl, Undo, VerbDecl};
use core_people::PersonId;
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_scope::ParentChain;
use core_decls::setting::Loss;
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
#[path = "checkin.rs"]
pub mod checkin;
#[path = "opening_request.rs"]
pub mod opening_request;
#[path = "grant.rs"]
pub mod grant;
#[path = "grant_pact_resign.rs"]
pub mod grant_pact_resign;
#[path = "grant_pact_scoped.rs"]
pub mod grant_pact_scoped;
#[path = "grant_hosted_guests.rs"]
pub mod grant_hosted_guests;
#[path = "grant_pact_disconnect.rs"]
pub mod grant_pact_disconnect;
#[path = "line.rs"]
pub mod line;
#[path = "machine.rs"]
pub mod machine;
#[path = "pack_tap.rs"]
pub mod pack_tap;
#[path = "people.rs"]
pub mod people;
#[path = "replica.rs"]
pub mod replica;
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
    all.extend(machine::verbs());
    all.extend(secret::verbs());
    all.extend(line::verbs());
    all.extend(checkin::verbs());
    all.extend(opening_request::verbs());
    all.extend(replica::verbs());
    all.extend(vault::verbs());
    all.extend(pack_tap::verbs());
    all
}

/// The words a refusal of a part-B body can end in (joined into `crate::words::words()` at the merge).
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
    pub const ANSWER_CANNOT_CARRY_SIGNED_ACT: Name = Name::new("gate.answer_cannot_carry_signed_act");
    /// The act is a signed act of the authority log, and the vault has no root.
    pub const NEEDS_ROOT: Name = Name::new("gate.needs_root");
    /// The verb acts for a person, and the actor is a machine or a pack.
    pub const ACTOR_NOT_A_PERSON: Name = Name::new("gate.actor_not_a_person");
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
        INPUT_UNREADABLE, BODY_NEEDS_HANDLE, BODY_NEEDS_SIGNED_ACT, ANSWER_CANNOT_CARRY_SIGNED_ACT, NEEDS_ROOT,
        ACTOR_NOT_A_PERSON, ROW_MISSING, LEAVE_IS_OWN, CUTOFF_NOT_COME, MACHINE_NOT_IN, OWNER_ROLE_OWN_VERB, OWNERS_ONLY,
    ];
}

pub fn words() -> Vec<Name> {
    let mut all = words::ALL.to_vec();
    all.extend(opening_request::words::ALL.iter().cloned());
    all
}

/// The effects part B's verbs reach that are no guarded act. Each write names at least one (a
/// write that names none would meet no guarded row: `pack.write_without_effect`). The nine guarded
/// effects are Check-in's names (`core_checkin::effects`), declared once for the core by G2.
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
    pub const ASKS: Name = Name::new("checkin.asks");
    pub const COPIES: Name = Name::new("replica.copies");
    /// The vault's rows leave as an archive. Both exports name it, so the door knows an export by what it reaches
    /// and can hand Check-in the Owner's own export (card T10) before a mode row is read. Not guarded.
    // The name is the seam's (`core_decls::checkin::effects::EXPORT`): an export's verb declares it; it is no guarded effect.
    pub const EXPORT: Name = core_decls::checkin::effects::EXPORT;
    pub const END: Name = Name::new("vault.end");
    pub const ROOT: Name = Name::new("vault.root");

    pub const ALL: &[Name] = &[ROSTER, KEYS, GRANTS, MACHINES, CUSTODY, OUTSIDE_USE, LINES, ASKS, COPIES, EXPORT, END, ROOT];
}

/// Part B's own effects as declarations (none of them guarded).
pub fn effect_decls() -> Vec<EffectDecl> {
    effects::ALL.iter().map(|n| EffectDecl { name: n.clone(), guarded: false }).collect()
}

// ---------------------------------------------------------------------------------------------
// Declarations
// ---------------------------------------------------------------------------------------------

/// A read under the named power.
pub(crate) fn read(name: Name, input: &'static str, output: &'static str, power: Name) -> VerbDecl {
    VerbDecl { power, ..VerbDecl::read(name, Name::new(input), Name::new(output)) }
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

/// A lower crate's draft of a signed act (People's form, which Machine uses too) as the Gate's.
pub fn act(d: core_people::ActDraft) -> ActDraft {
    ActDraft { kind: d.kind, payload: d.payload }
}

/// A draft of a signed act of the given kind.
pub(crate) fn draft<T: Serialize>(kind: Name, payload: &T) -> ActDraft {
    ActDraft { kind, payload: postcard::to_allocvec(payload).expect("a payload of plain data encodes") }
}

/// The proved actor as a person.
pub fn person_of(cx: &ActContext) -> Result<PersonId, Refusal> {
    cx.actor
        .as_person()
        .ok_or_else(|| Refusal::new(words::ACTOR_NOT_A_PERSON, "this verb is a person's act, and the actor is a machine or a pack"))
}

/// Pact and guest decisions require a direct call for self with Owner access (as well as the
/// verb's ordinary power).
fn pact_owner(cx: &ActContext, facts: &CoreFacts<'_>) -> Result<(), Refusal> {
    let _ = person_of(cx)?;
    if cx.actor == cx.for_whom
        && facts.called_by.is_none()
        && facts.owner_access().is_open()
    {
        Ok(())
    } else {
        Err(Refusal::new(
            words::OWNERS_ONLY,
            "only a vault Owner acting directly for themself may decide a pact or guest change",
        ))
    }
}

/// Direct-self Owner check for pact write verbs (`grant.pact_disconnect`, `grant.pact_resign`):
/// signals its terminal `Closed` branch via `facts.deny_opening` only for a live person acting
/// directly for themself outside any nested pack call.
fn pact_owner_write(cx: &ActContext, facts: &CoreFacts<'_>) -> Result<(), Refusal> {
    let _ = person_of(cx)?;
    if cx.actor != cx.for_whom || facts.called_by.is_some() {
        return Err(Refusal::new(
            words::OWNERS_ONLY,
            "only a vault Owner acting directly for themself may decide a pact or guest change",
        ));
    }
    if facts.owner_access().is_open() {
        Ok(())
    } else {
        Err(facts.deny_opening(Refusal::new(
            words::OWNERS_ONLY,
            "only a vault Owner acting directly for themself may decide a pact or guest change",
        )))
    }
}

/// Refuses an act that is only a signed act when the vault has no root (step 2, 4.5 start C: with
/// no root nothing is signed and the parts are made from rows).
pub(crate) fn needs_root(verb: &Name, facts: &CoreFacts<'_>) -> Result<(), Refusal> {
    if facts.folded.rooted {
        Ok(())
    } else {
        Err(Refusal::new(words::NEEDS_ROOT, format!("{verb} is a signed act of the authority log, and this vault has no root yet")))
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

/// How the vault is rooted, as People and Machine take it, from Vault's part.
pub(crate) fn rooting(facts: &CoreFacts<'_>) -> core_people::Rooting {
    use core_vault::RootedBy;
    match (facts.folded.vault.rooted_by(), facts.folded.vault.root()) {
        (Some(RootedBy::OwnerKey), Some(root)) => core_people::Rooting::SelfHosted { root: root.key },
        (Some(RootedBy::OurHost), Some(root)) => core_people::Rooting::Hosted { host: root.key },
        _ => core_people::Rooting::None,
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
        format!("{verb} needs {handle}, which a core verb's body is not handed; the Gate runs {instead} instead"),
    )
}

/// The id of an act's receipt-to-be, for a lower move that keys a row by the act.
pub(crate) fn act_id(cx: &ActContext) -> Id {
    cx.act
}

#[cfg(test)]
pub(crate) mod testing {
    //! What the tests of part B share: a store, a hand-made folded state, a context, and the
    //! declaration named `core` with part B's verbs.
    use core_gate_read::folded::Folded;
    use crate::types::{CoreAnswer, CoreFacts, CoreVerb, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::Holder;
    use core_pack_api::{ActContext, ActInput, BodyForm, Declaration, EffectDecl, Version};
    use core_pack::Tables;
    use core_people::{PersonId, PersonKind};
    use core_base::register::{Name, Refusal};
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

    /// The core's declaration with part B's verbs and the effects they reach.
    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(core_pack::CORE, Version::new(0, 0, 1));
        d.body = BodyForm::Compiled;
        d.verbs = super::verbs().into_iter().map(|v| v.decl).collect();
        d.effects = super::effect_decls();
        d.effects.extend(core_checkin::GuardedEffect::ALL.iter().map(|g| EffectDecl { name: g.name(), guarded: true }));
        d.words.error_words = super::words();
        // People's two deadlines, which the core declares for People (`tables::jobs`).
        d.jobs = [core_gate_read::jobs::INVITATION_END, core_gate_read::jobs::WAY_BACK_LANDING]
            .into_iter()
            .map(|name| core_decls::schedule::JobDecl::new(name, core_decls::schedule::When::Deadline))
            .collect();
        d
    }

    pub fn tables() -> Tables {
        let mut core = declaration();
        core.keys = core_machine::settings::setting_keys();
        core_pack::put_together(&core, &[]).expect("part B's declaration puts together alone")
    }

    pub struct Bed {
        pub store: Store,
        pub handle: WriteHandle,
        pub folded: Folded,
        pub tables: Tables,
        pub machine: Id,
        pub at: u64,
    }

    impl Bed {
        pub fn new() -> Bed {
            let (store, handle) = Store::open_in_memory();
            Bed { store, handle, folded: Folded::empty(), tables: tables(), machine: id("machine one"), at: 100 }
        }
        /// A vault with no root whose first person (an Owner) is `ann`, as the first commit makes it.
        pub fn with_owner(name: &str) -> Bed {
            let mut bed = Bed::new();
            bed.apply(Batch::new().put(core_rows::store::storage_id_draft(id("copy"), place())));
            let ann = person(name);
            let first = core_people::person::first_person(ann, PersonKind::Human, name, place());
            bed.apply(first);
            bed.folded.people = core_people::person::part_from_rows(&bed.store.snapshot());
            let (grant, batch) =
                core_grant::rows::first_commit(ann, Vec::new(), [0; 32], &super::vault_place(), id("first"), &bed.folded.people)
                    .expect("the first commit's Grants");
            bed.apply(batch);
            bed.folded.grant = grant;
            bed
        }
        pub fn facts(&self) -> CoreFacts<'_> {
            CoreFacts {
                folded: &self.folded,
                tables: &self.tables,
                machine: self.machine,
                copy: core_rows::replica::CopyState { storage: id("copy"), joined: true },
                times: Times { recording: Moment(self.at), authority: Moment(self.at) },
                signer: None,
                large_bytes_of: &|_| Vec::new(),
                called_by: None,
                parent_fields: &[],
                children_in_vault: &|_, _| Vec::new(),
                owner_access_of: &|| core_decls::grant::OwnerAccess::Closed,
            }
        }
        pub fn owner_access(&self, actor: PersonId) -> core_decls::grant::OwnerAccess {
            if core_grant::is_owner(actor, &self.folded.grant, &self.folded.people) {
                core_decls::grant::OwnerAccess::Direct
            } else {
                core_decls::grant::OwnerAccess::Closed
            }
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
        /// Runs a verb's body against the newest snapshot.
        pub fn run<T: Serialize>(&self, verb: &CoreVerb, actor: PersonId, act: &str, a: &T) -> Result<CoreAnswer, Refusal> {
            let snapshot = self.store.snapshot();
            let access = self.owner_access(actor);
            let owner_access_of = move || access;
            let facts = CoreFacts {
                owner_access_of: &owner_access_of,
                ..self.facts()
            };
            (verb.run)(&self.cx(actor, act), &snapshot, &frame(a), &facts)
        }
        pub fn apply(&mut self, batch: Batch) -> Committed {
            self.at += 1;
            let stamp = Stamp { who: id("who"), when: Moment(self.at), basis: id("basis"), machine: self.machine };
            self.handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies")
        }
    }

    pub fn frame<T: Serialize>(a: &T) -> Vec<u8> {
        ActInput { args: postcard::to_allocvec(a).expect("test arguments encode"), ..ActInput::default() }.encode()
    }

    pub fn verb(name: &str) -> CoreVerb {
        super::verbs().into_iter().find(|v| v.decl.name.as_str() == name).unwrap_or_else(|| panic!("no verb {name}"))
    }

    pub fn word<T: std::fmt::Debug>(r: Result<T, Refusal>) -> Name {
        r.expect_err("a refusal").word
    }
}

#[cfg(test)]
mod pact_owner_tests {
    use super::testing::*;
    use super::{pact_owner, words};
    use core_base::register::Name;
    use core_decls::grant::Holder;
    use core_people::PersonKind;

    #[test]
    fn only_a_live_owner_can_decide() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.people.admit(person("bob"), PersonKind::Human);
        let ann = bed.cx(person("ann"), "pact");
        let bob = bed.cx(person("bob"), "pact");
        let direct = || core_decls::grant::OwnerAccess::Direct;
        let setting_open = || core_decls::grant::OwnerAccess::SettingOpen;
        let ann_facts = crate::types::CoreFacts { owner_access_of: &direct, ..bed.facts() };
        let bob_open = crate::types::CoreFacts { owner_access_of: &setting_open, ..bed.facts() };
        pact_owner(&ann, &ann_facts).expect("the Owner acting for self");
        pact_owner(&bob, &bob_open).expect("a direct call with an Owner opening");
        assert_eq!(word(pact_owner(&bob, &bed.facts())), words::OWNERS_ONLY);

        bed.folded.people.put_out(&person("ann"));
        assert_eq!(word(pact_owner(&ann, &bed.facts())), words::OWNERS_ONLY);
    }

    #[test]
    fn the_owner_must_act_in_person_and_for_self() {
        let bed = Bed::with_owner("ann");
        let direct = || core_decls::grant::OwnerAccess::Direct;
        let open_facts = crate::types::CoreFacts { owner_access_of: &direct, ..bed.facts() };
        let mut cx = bed.cx(person("ann"), "pact");
        cx.for_whom = Holder::person(person("bob"));
        assert_eq!(word(pact_owner(&cx, &bed.facts())), words::OWNERS_ONLY);
        assert_eq!(word(pact_owner(&cx, &open_facts)), words::OWNERS_ONLY);

        cx.actor = Holder::machine(cx.actor.id);
        cx.for_whom = cx.actor;
        assert_eq!(word(pact_owner(&cx, &bed.facts())), words::ACTOR_NOT_A_PERSON);
        assert_eq!(word(pact_owner(&cx, &open_facts)), words::ACTOR_NOT_A_PERSON);
    }

    #[test]
    fn a_pack_body_cannot_decide_inside_an_owners_call() {
        let bed = Bed::with_owner("ann");
        let cx = bed.cx(person("ann"), "pact");
        let pack = Name::new("test.pack");
        let mut facts = bed.facts();
        facts.called_by = Some(&pack);
        assert_eq!(word(pact_owner(&cx, &facts)), words::OWNERS_ONLY);
        let setting_open = || core_decls::grant::OwnerAccess::SettingOpen;
        facts.owner_access_of = &setting_open;
        assert_eq!(word(pact_owner(&cx, &facts)), words::OWNERS_ONLY);
    }

    struct SpyAccess {
        decision: core_decls::grant::OwnerAccess,
        checks: std::cell::Cell<usize>,
        denials: std::cell::Cell<usize>,
        last_denied: std::cell::RefCell<Option<core_base::register::Refusal>>,
    }

    impl SpyAccess {
        fn new(decision: core_decls::grant::OwnerAccess) -> Self {
            Self {
                decision,
                checks: std::cell::Cell::new(0),
                denials: std::cell::Cell::new(0),
                last_denied: std::cell::RefCell::new(None),
            }
        }
    }

    impl crate::types::OwnerAccessHandle for SpyAccess {
        fn check(&self) -> core_decls::grant::OwnerAccess {
            self.checks.set(self.checks.get() + 1);
            self.decision
        }

        fn deny_opening(
            &self,
            family: core_base::register::Refusal,
        ) -> core_base::register::Refusal {
            self.denials.set(self.denials.get() + 1);
            *self.last_denied.borrow_mut() = Some(family.clone());
            family
        }
    }

    #[test]
    fn pact_owner_write_signals_only_direct_self_closed_person_and_read_never_signals() {
        use super::pact_owner_write;
        use core_base::register::Refusal;
        use core_decls::grant::{GrantId, OwnerAccess, pack_holder};

        let bed = Bed::with_owner("ann");
        let pack = Name::new("test.pack");
        let actors = [
            ("person", Holder::person(person("bob")), true),
            ("machine", Holder::machine(id("m1")), false),
            ("pack", pack_holder(&pack), false),
        ];
        let decisions = [
            OwnerAccess::Closed,
            OwnerAccess::Direct,
            OwnerAccess::Named {
                grant: GrantId(id("g1")),
                giver: person("ann"),
            },
            OwnerAccess::SettingOpen,
        ];
        let expected_owners_only = Refusal::new(
            words::OWNERS_ONLY,
            "only a vault Owner acting directly for themself may decide a pact or guest change",
        );

        for (actor_kind, actor, is_person) in actors {
            for same_for_whom in [true, false] {
                for nested in [false, true] {
                    for decision in decisions {
                        let mut cx = bed.cx(person("ann"), "pact");
                        cx.actor = actor;
                        cx.for_whom = if same_for_whom {
                            actor
                        } else {
                            Holder::person(person("carol"))
                        };

                        // Masked-read helper `pact_owner` never signals `deny_opening`.
                        let read_spy = SpyAccess::new(decision);
                        let mut read_facts = bed.facts();
                        read_facts.called_by = nested.then_some(&pack);
                        read_facts.owner_access_of = &read_spy;
                        let read_res = pact_owner(&cx, &read_facts);
                        assert_eq!(
                            read_spy.denials.get(),
                            0,
                            "pact_owner must never signal ({actor_kind}, {same_for_whom}, {nested})"
                        );
                        if !is_person {
                            assert_eq!(word(read_res), words::ACTOR_NOT_A_PERSON);
                        } else if same_for_whom && !nested && decision.is_open() {
                            read_res.expect("direct self open pact_owner");
                        } else {
                            assert_eq!(read_res.unwrap_err(), expected_owners_only);
                        }

                        // `pact_owner_write` signals ONLY on direct-self person Closed.
                        let write_spy = SpyAccess::new(decision);
                        let mut write_facts = bed.facts();
                        write_facts.called_by = nested.then_some(&pack);
                        write_facts.owner_access_of = &write_spy;
                        let write_res = pact_owner_write(&cx, &write_facts);
                        if !is_person {
                            assert_eq!(word(write_res), words::ACTOR_NOT_A_PERSON);
                            assert_eq!(write_spy.checks.get(), 0);
                            assert_eq!(write_spy.denials.get(), 0);
                        } else if !same_for_whom || nested {
                            assert_eq!(write_res.unwrap_err(), expected_owners_only);
                            assert_eq!(write_spy.checks.get(), 0);
                            assert_eq!(write_spy.denials.get(), 0);
                        } else if decision.is_open() {
                            write_res.expect("direct self open pact_owner_write");
                            assert_eq!(write_spy.checks.get(), 1);
                            assert_eq!(write_spy.denials.get(), 0);
                        } else {
                            let err = write_res.unwrap_err();
                            assert_eq!(err, expected_owners_only);
                            assert_eq!(write_spy.checks.get(), 1);
                            assert_eq!(write_spy.denials.get(), 1);
                            assert_eq!(write_spy.last_denied.borrow().as_ref(), Some(&err));
                        }
                    }
                }
            }
        }

        // Closure bench without a Gate returns `gate.owners_only` verbatim.
        let bob = bed.cx(person("bob"), "pact");
        let err = pact_owner_write(&bob, &bed.facts()).unwrap_err();
        assert_eq!(err, expected_owners_only);
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use core_checkin::effects as guarded;
    use core_pack_api::Access;
    use core_base::register::Name;
    use std::collections::BTreeSet;

    #[test]
    fn part_b_declares_like_a_pack_and_passes_the_packs_checks() {
        core_pack::validate(&declaration()).expect("the core's declaration with part B's verbs passes validate");
        let names: BTreeSet<Name> = super::verbs().into_iter().map(|v| v.decl.name).collect();
        assert_eq!(names.len(), super::verbs().len(), "no verb is declared twice");
    }

    #[test]
    fn every_class_is_one_of_checkins_classes() {
        for v in super::verbs() {
            if let Access::Write { class, .. } = &v.decl.access {
                assert!(core_checkin::classes::ALL.contains(class), "{} names the class {class}, which Check-in does not declare", v.decl.name);
            }
        }
    }

    #[test]
    fn every_verb_that_reaches_a_guarded_effect_names_it() {
        let expected: &[(&str, Name)] = &[
            ("people.enrol_key", guarded::KEYS_OR_RECOVERY_CHANGE),
            ("people.bind_own_key", guarded::KEYS_OR_RECOVERY_CHANGE),
            ("people.remove_key", guarded::KEYS_OR_RECOVERY_CHANGE),
            ("people.set_recovery_root", guarded::KEYS_OR_RECOVERY_CHANGE),
            ("people.cancel_way_back", guarded::KEYS_OR_RECOVERY_CHANGE),
            ("grant.give", guarded::WORLD_WIDENING),
            ("grant.give_role", guarded::WORLD_WIDENING),
            ("grant.make_owner", guarded::OWNERSHIP_TRANSFER),
            ("secret.erase", guarded::ERASE),
            ("checkin.write_mode_row", guarded::SECURITY_CONTROL_OFF),
            ("replica.export_with_secrets", guarded::SECRETS_OUT_IN_BULK),
            ("vault.delete", guarded::VAULT_DELETE),
            ("vault.erase", guarded::ERASE),
            ("vault.hand_root_on", guarded::OWNERSHIP_TRANSFER),
            ("vault.hand_root_on", guarded::KEYS_OR_RECOVERY_CHANGE),
        ];
        for (name, effect) in expected {
            let v = verb(name);
            assert!(v.decl.effects.contains(effect), "{name} does not name {effect}");
        }
        // The two that arrive with a pack (signing; the protected ref) are named by no core verb.
        for v in super::verbs() {
            assert!(!v.decl.effects.contains(&guarded::SIGN_AS_VAULT));
            assert!(!v.decl.effects.contains(&guarded::PROTECTED_REF_MOVE_OR_DELETE));
        }
        // A verb that reaches a guarded effect only for some inputs is split (verbs-b-28): a role
        // that is not the Owner's, and an export without secrets, reach no guard of their own.
        for name in ["replica.export", "grant.give_role", "grant.give"] {
            assert!(!verb(name).decl.effects.contains(&guarded::OWNERSHIP_TRANSFER), "{name}");
            assert!(!verb(name).decl.effects.contains(&guarded::SECRETS_OUT_IN_BULK), "{name}");
        }
        assert!(verb("replica.export").decl.losses.is_empty());
    }

    #[test]
    fn a_read_answers_no_batch() {
        let bed = Bed::with_owner("ann");
        for name in ["people.read", "grant.show", "machine.read", "vault.read"] {
            let v = verb(name);
            assert!(!v.decl.is_write());
            let a = bed.run(&v, person("ann"), "read", &()).expect("the read answers");
            assert!(a.batch.is_empty() && a.acts.is_empty(), "{name} wrote");
        }
    }
}
