//! G3: fetching the values a judgement needs and judging one call, in the order of step 2, 4.4
//! `call` (Replica, People, Grant, Setting, Scope, Check-in, Line, Secret) and step 3, 1.17 "prove
//! and judge". Each step takes the read state and values, fetches what the lower notion wants,
//! calls that notion's rule, and answers with a value or a `Refusal` in a declared word. No step
//! adds a rule of its own (ARCHITECTURE-GATE.md, rule 5); where a lower value had to be made or
//! read by the Gate, the line says so with a TRIAL mark.
//!
//! For the builders of `call`, `tick` and `effect` (next wave), in the order `call` runs them:
//! - (a) [`copy_may_act`]: GA-10, no send leaves a copy that has not joined ([`leaves_store`]);
//! - (b) [`prove_actor`] with a [`core_people::Challenge`] the Gate made: a [`ProvedActor`];
//! - (c) [`read_input`]: the place, the audience and the money, from the frame around the input;
//! - (d) [`judge_power`]: a [`Power`] (the holders on the way, the chain of parents, the role
//!   table, Grant's `Allowed`, GR-8's [`AgentReach`]);
//! - (e) [`settings_in_force`]: the values of the keys the verb's pack declared;
//! - (f) [`scope_of`]: a [`Reader`] for any holder; [`contact_reader`] for a contact;
//! - (g) [`audience_and_route`] before the body: an [`Audience`]; after the body,
//!   [`Audience::bind`] over `NarrowedView::shown` (the audience rule and the route check);
//! - (h) [`wait_facts`], the model's answer to `core_checkin::port::sureness_question` (the port is
//!   the Gate's), then [`does_it_wait`]: a [`Waits`] (GA-8: a read never waits);
//! - (i) [`money`]: whether a hold is needed and the values it needs;
//! - [`judge_call`] runs (a) to (i) in that order and gives one [`Judged`]; [`Judged::view`] makes
//!   the body's narrowed view and [`Judged::context`] its `ActContext`;
//! - [`judge_again`] just before the commit, on a newer read state (GA-2).
//!
//! The Secret step of step 2's list (lend a key to the broker) is not here: the broker's lend
//! happens at the effect, against the commit's proof (Secret's SE-7), which is `effect.rs`'s.

// The seams above are used by `call.rs` (next wave) and by the tests below; until then nothing
// else in the crate calls them.
#![allow(dead_code)]

use crate::types::{CallId, CallReq, HeldId, Origin, ReadState, Times};
use crate::view::{BodyOf, NarrowedView, Reader};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::mode::{
    mode_in_force_by_row_or_role_with_guards_off,
    mode_in_force_under_standing_grant_with_guards_off, mode_in_force_with_guards_off,
};
use core_checkin::port::{DecisionModel, TypedAnswer, sureness, sureness_question};
use core_checkin::{
    Act, AskPlan, Candidate, DecideIn, Decision, GoBasis, GuardedEffect, Guards, Ladder,
    LadderValues, Mode, ModeInForce, ModeRows, OwnerOwnAct, RoleDefaults, RungWaits, act_classes,
    guards_off_in, ladder_with_waits, read_mode_rows, shipped_role_defaults, standing_row,
};
use core_decls::grant::powers;
use core_decls::grant::{Holder, HolderKind};
use core_decls::setting::Value;
use core_grant::HolderPerson;
use core_grant::{
    Allowed, KEY_ROLE_TABLE, Reach, ReachRule, Verdict, is_owner, judge, judge_all, owners,
};
use core_line::{
    Caller, Cap, Charged, HoldNeed, LineId, LineRow, NoHoldBecause, PayerPermission, cap_in_force,
    judge_payer, line_of_place, needs_hold, read_line,
};
use core_machine::{AgentReach, MachineId, agent_reach};
use core_pack_api::{
    Access, ActContext, Amount, Audience as Named, InputRead, LineRead, SettingsInForce, ShownTo,
    VerbDecl,
};
use core_people::acts::{BIND_COMPANION, BindCompanionArgs, UNBIND_COMPANION, UnbindCompanionArgs};
use core_people::{Challenge, InvitationId, PersonId, PersonKind, Presented, Proved, Rooting};
use core_project::ProjectId;
use core_rows::scope::level;
use core_rows::scope::{Axis, Moment, Place, Window};
use core_rows::store::{Row, RowIndex, RowKey, View};
use core_scope::audience::{AudienceBound, Shown, judge_audience};
use core_scope::contact::{ContactScope, contact_scope_value};
use core_scope::reader::{Proved as ProvedReader, Source, Sources, reader_scope};
use core_scope::room::RoomRoster;
use core_scope::route::Route;
use core_scope::thread::PrivateThread;
use core_scope::{Member, ParentChain, Roster, ScopeValue, Sight};
use core_setting::{ReadAt, value_in_force};
use core_vault::{RootedBy, VaultPart};
use std::collections::{BTreeMap, BTreeSet};

pub mod definition_proposal;
mod fork_choice;
pub mod proposal;
pub use proposal::resolve_requested_act_power;
mod proposal_grant;
mod read_own;
mod rename;
pub mod setting_proposal;
mod settle_versions;

/// The words a refusal of this module can end in (joined into `crate::words::words()` at the merge).
pub mod words {
    use core_base::register::Name;
    /// A machine acts, or is a holder on the way, and is not in the vault (any more).
    pub const MACHINE_NOT_STANDING: Name = Name::new("gate.machine_not_standing");
    /// A job names a pack that is not installed here.
    pub const PACK_NOT_INSTALLED: Name = Name::new("gate.pack_not_installed");
    /// The origin carries no caller to prove at this step (a held act, the first commit, the rooting).
    pub const NOT_PROVED_HERE: Name = Name::new("gate.not_proved_here");
    /// A nested call names no holder on the way.
    pub const NESTED_WITHOUT_CHAIN: Name = Name::new("gate.nested_without_chain");
    /// The verb pays from the line of its place, and no notion finds that line.
    pub const NO_LINE_OF_PLACE: Name = Name::new("gate.no_line_of_place");
    /// The payer's line the input names is not on this machine.
    pub const LINE_UNKNOWN: Name = Name::new("gate.line_unknown");
    /// The amount the verb quotes from a Setting is not a whole number.
    pub const AMOUNT_UNREADABLE: Name = Name::new("gate.amount_unreadable");
    /// The second judgement was handed a read state older than the first.
    pub const READ_STATE_OLDER: Name = Name::new("gate.read_state_older");
    /// The input's frame or its arguments do not decode as the verb's input form ([`super::args`]).
    /// Not in [`words`] below: the list of the bodies of part B declares it, where it stood before
    /// the decode moved down here, so the order of the core's words is the same.
    pub const INPUT_UNREADABLE: Name = Name::new("gate.verb_input_unreadable");
    /// A row the view served, or a source of its words, could not be found: the answer is bound for nobody.
    pub const SOURCE_UNPROVED: Name = Name::new("gate.source_unproved");

    pub fn words() -> Vec<Name> {
        vec![
            MACHINE_NOT_STANDING,
            PACK_NOT_INSTALLED,
            NOT_PROVED_HERE,
            NESTED_WITHOUT_CHAIN,
            NO_LINE_OF_PLACE,
            LINE_UNKNOWN,
            AMOUNT_UNREADABLE,
            READ_STATE_OLDER,
            SOURCE_UNPROVED,
        ]
    }
}

/// A pack as the holder of its own Grant, and the purpose of its id: the rule is Grant's declared form, the same
/// one a body's "is this act my pack's own" reads (`core_pack_api::ActContext::is_own_act_of`).
pub use core_decls::grant::{PURPOSE_PACK_HOLDER, pack_holder};
/// The purpose of the fingerprint of the exact effect an act asks about (CK-4, GA-4).
pub const PURPOSE_EFFECT: Purpose = Purpose::new("gate.effect");
/// The purpose of the id of a destination that is no room and no private thread.
pub const PURPOSE_DESTINATION: Purpose = Purpose::new("gate.destination");

fn refuse<T>(word: Name, why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal::new(word, why))
}

// ---------------------------------------------------------------------------------------------
// (a) Replica: has this copy joined
// ---------------------------------------------------------------------------------------------

/// True when the verb's effect leaves the vault (card T12: "'Leaves the vault' is worked out from these lines; it is
/// not a field"): one of the port operations it declares reaches outside the vault's machines.
pub fn leaves_store(tables: &core_pack::Tables, verb: &VerbDecl) -> bool {
    let reaches_outside = |call: &core_pack_api::PortCall| {
        tables
            .ports
            .get(&call.port)
            .and_then(|port| port.operation(&call.operation))
            .is_some_and(|op| op.leaves_vault())
    };
    verb.ports.iter().any(reaches_outside)
}

/// GA-10 (step 2, seam 11): on a copy that has not joined, no send leaves; reads and writes inside
/// the Store go on ("The owner's live chat on the copy stays open, because it only reads").
pub fn copy_may_act(read: &ReadState, verb: &VerbDecl) -> Result<(), Refusal> {
    // The core's own hand-overs of a kept value (`secret.lend`, `secret.reveal`) declare no port: they say what
    // leaves by their loss, and on a copy that has not joined they are held back like a send.
    let hands_a_secret_over = verb
        .losses
        .contains(&core_decls::setting::Loss::SecretLeaving);
    if read.copy.joined || !(leaves_store(&read.tables, verb) || hands_a_secret_over) {
        return Ok(());
    }
    refuse(
        crate::words::COPY_NOT_JOINED,
        format!(
            "this copy has not joined a live machine, so {} may not send",
            verb.name
        ),
    )
}

// ---------------------------------------------------------------------------------------------
// (b) People: prove the caller
// ---------------------------------------------------------------------------------------------

/// Who acts, as proved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProvedActor {
    /// A person of the vault, proved by People.
    Person(Proved),
    /// A machine of the vault: its key signed the challenge and it is in.
    Machine(MachineId),
    /// A pack under its own Grant, for a job (only from `Origin::Job`).
    Pack(Name),
    /// A body's call of another verb: proved by the outer act; `chain` holds every holder on the
    /// way, the first caller first. `owner_grade`: the first caller's proof of the outer call was at owner grade
    /// ([`ProvedActor::carries_owner_grade`]); `sign_in_alone`: the first caller is a person proved by a sign-in
    /// alone (card T23). The Gate's door hands both on ([`ProvedActor::carries`]), a judgement only reads them.
    Carried {
        outer: CallId,
        first: Holder,
        chain: Vec<Holder>,
        owner_grade: bool,
        sign_in_alone: bool,
    },
    /// The person an invitation names, not in yet, proved as its holder (step 3, 1.6 row
    /// "accept": "the invited person"); only for the verbs of [`INVITEE_VERBS`] on that invitation.
    Invitee {
        proved: Proved,
        invitation: InvitationId,
        kind: PersonKind,
    },
}

impl ProvedActor {
    /// HOW People proved the actor (card T23), for the act's receipt: a person's proof, or an invitee's.
    pub fn how(&self) -> Option<core_people::HowProved> {
        match self {
            ProvedActor::Person(p) | ProvedActor::Invitee { proved: p, .. } => Some(p.how()),
            ProvedActor::Machine(_) | ProvedActor::Pack(_) | ProvedActor::Carried { .. } => None,
        }
    }
    pub fn holder(&self) -> Holder {
        match self {
            ProvedActor::Person(p) => Holder::person(p.person),
            ProvedActor::Machine(m) => Holder::machine(m.0),
            ProvedActor::Pack(name) => pack_holder(name),
            ProvedActor::Carried { first, .. } => *first,
            ProvedActor::Invitee { proved, .. } => Holder::person(proved.person),
        }
    }

    /// The grade a call of this actor's hands to the calls a body makes inside it: a person's own proof at owner
    /// grade, or the grade a body's call was itself handed. Whether that person is an Owner is Grant's word, asked
    /// where the grade is read ([`may_change_key`]).
    pub fn carries_owner_grade(&self) -> bool {
        match self {
            ProvedActor::Person(proved) => proved.owner_grade,
            ProvedActor::Carried { owner_grade, .. } => *owner_grade,
            ProvedActor::Machine(_) | ProvedActor::Pack(_) | ProvedActor::Invitee { .. } => false,
        }
    }

    /// What a call of this actor's hands to the calls a body makes inside it of its FIRST caller's proof: the grade
    /// ([`ProvedActor::carries_owner_grade`]), and whether that caller is a person proved by a sign-in alone, so
    /// that what card T23 asks of a person's own call is asked of a body's call inside it too.
    pub fn carries(&self) -> FirstProof {
        let sign_in_alone = match self {
            ProvedActor::Person(proved) => !proved.how().more_than_a_sign_in(),
            ProvedActor::Carried { sign_in_alone, .. } => *sign_in_alone,
            ProvedActor::Machine(_) | ProvedActor::Pack(_) | ProvedActor::Invitee { .. } => false,
        };
        FirstProof {
            owner_grade: self.carries_owner_grade(),
            sign_in_alone,
        }
    }

    /// A body's call with what its first caller's proof hands on, which the door knows from the outer act
    /// (`Origin::Nested` names the holders on the way only). Every other actor is left as it is.
    pub fn carrying(mut self, of_first: FirstProof) -> ProvedActor {
        if let ProvedActor::Carried {
            owner_grade,
            sign_in_alone,
            ..
        } = &mut self
        {
            (*owner_grade, *sign_in_alone) = (of_first.owner_grade, of_first.sign_in_alone);
        }
        self
    }
}

/// What a body's call carries of its first caller's proof of the outer act ([`ProvedActor::carries`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FirstProof {
    pub owner_grade: bool,
    pub sign_in_alone: bool,
}

/// The verbs a person not in yet may call on their own invitation: its accept on their own proof
/// (step 3, 1.6, row "accept": "the invited person"). The decline is not among them: its form
/// carries no link's secret, so People cannot prove its caller (see NOTES-A2).
pub(crate) const INVITEE_VERBS: &[Name] = &[core_people::invitee::ACCEPT_INVITE];

/// People's proved invitee, from the actor the proof step gave (its key is the proof's key).
pub fn invitee_of(actor: &ProvedActor) -> Option<core_people::ProvedInvitee> {
    match actor {
        ProvedActor::Invitee {
            proved:
                Proved {
                    person,
                    kind: core_people::ProofKind::Key { key, .. },
                    ..
                },
            invitation,
            kind,
        } => Some(core_people::ProvedInvitee {
            invitation: *invitation,
            person: *person,
            kind: *kind,
            key: *key,
        }),
        _ => None,
    }
}

/// People's invitee proved by their account (card T23), from the actor the proof step gave and the account's
/// subject the accept's arguments carry (`core_people::invitee::AcceptWith::Account`), which our host's vouch
/// signed. `None` for every actor but an invitee proved by a sign-in.
pub fn account_invitee_of(
    actor: &ProvedActor,
    account: Id,
) -> Option<core_people::invitee::ProvedAccountInvitee> {
    match actor {
        ProvedActor::Invitee {
            proved:
                Proved {
                    person,
                    kind: core_people::ProofKind::SignIn,
                    ..
                },
            invitation,
            kind,
        } => Some(core_people::invitee::ProvedAccountInvitee {
            invitation: *invitation,
            person: *person,
            kind: *kind,
            subject: account,
        }),
        _ => None,
    }
}

/// People's `Rooting`, from Vault's part (an adapter: Vault gives `rooted_by` and the root key).
pub fn rooting_of(vault: &VaultPart) -> Rooting {
    match (vault.rooted_by(), vault.root()) {
        (Some(RootedBy::OwnerKey), Some(root)) => Rooting::SelfHosted { root: root.key },
        (Some(RootedBy::OurHost), Some(root)) => Rooting::Hosted { host: root.key },
        _ => Rooting::None,
    }
}

/// Proves the caller of one call. From a host: People's one proof, or a machine's key; from a job:
/// the pack under its own Grant (a host can never present itself as a pack); from a body: the
/// outer act's holders. `challenge` is the one the Gate handed out for this call; the Gate spends it.
pub fn prove_actor(
    read: &ReadState,
    req: &CallReq,
    origin: &Origin,
    challenge: &Challenge,
) -> Result<ProvedActor, Refusal> {
    match origin {
        // A key that speaks for nobody, on an invitee's verb: the caller may be the invitation's
        // holder, and their key signed the challenge with the invitation (People's own message).
        Origin::Host
            if INVITEE_VERBS.contains(&req.verb) && speaks_for_nobody(read, &req.presented) =>
        {
            prove_invitee(read, req, challenge)
        }
        Origin::Host => prove_presented(read, &req.presented, challenge),
        Origin::Job { pack, .. }
        | Origin::Outcome { pack }
        | Origin::Work { pack, .. }
        | Origin::Asked { pack, .. } => {
            if !read.tables.pins.iter().any(|p| &p.name == pack) {
                return refuse(
                    words::PACK_NOT_INSTALLED,
                    format!("no pack {pack} is installed here"),
                );
            }
            Ok(ProvedActor::Pack(pack.clone()))
        }
        // Need G34: the forward itself is proved for the session's caller alone; an act nested under it keeps the
        // mark: no owner grade, the session's sign-in standing, and no direct-only verb at any depth.
        Origin::Nested {
            outer,
            carried: Some(carried),
            ..
        } if *outer == carried.step => crate::carry::prove_forwarded(
            read,
            carried,
            *outer,
            &req.verb,
            core_run::WorkId(carried.work),
        ),
        Origin::Nested {
            outer,
            chain,
            carried: Some(carried),
            ..
        } => {
            let session = crate::carry::live_session(read, core_run::WorkId(carried.work))?;
            if session.id != carried.session {
                return refuse(
                    crate::carry::words::CARRY_SESSION_ENDED,
                    "the forward this act is under went over another session than the live one of its run",
                );
            }
            crate::carry::direct_only_refused(read, &req.verb, &carried.bridge)?;
            crate::carry::reads_only_refused(read, &session, &req.verb)?;
            // One rule with the forward's own proof: the actor is the session's caller, never a holder the chain names
            // first; the packs on the way after it stay in the chain, so a target's body still calls within its own Grant.
            match chain.first() {
                Some(first) if *first == session.caller => Ok(ProvedActor::Carried {
                    outer: *outer,
                    first: session.caller,
                    chain: chain.clone(),
                    owner_grade: false,
                    sign_in_alone: session.sign_in_alone,
                }),
                _ => refuse(
                    crate::carry::words::CARRY_SESSION_ENDED,
                    "an act under a forward names a first holder other than its session's caller",
                ),
            }
        }
        Origin::Nested { outer, chain, .. } => match chain.first() {
            Some(first) => Ok(ProvedActor::Carried {
                outer: *outer,
                first: *first,
                chain: chain.clone(),
                owner_grade: false,
                sign_in_alone: false,
            }),
            None => refuse(
                words::NESTED_WITHOUT_CHAIN,
                "a nested call names no holder on the way",
            ),
        },
        Origin::HeldResume(_) | Origin::FirstCommit | Origin::Rooting => refuse(
            words::NOT_PROVED_HERE,
            "a held act keeps its proved actor in its row; the first commit and the rooting have no caller",
        ),
    }
}

/// True for a key bound to no person and to no machine of the vault, and for a sign-in vouched for a
/// person who is not in (an invitee by account, card T23).
fn speaks_for_nobody(read: &ReadState, presented: &Presented) -> bool {
    match presented {
        Presented::Key { key, .. } | Presented::SealedKey { key, .. } => {
            read.folded.people.person_of_key(key).is_none()
                && read.folded.machine.machine_of_key(key).is_none()
        }
        Presented::SignIn { person, .. } => !read.folded.people.is_in(person),
        _ => false,
    }
}

fn prove_presented(
    read: &ReadState,
    presented: &Presented,
    challenge: &Challenge,
) -> Result<ProvedActor, Refusal> {
    let machine_key_sig = match presented {
        Presented::Key { key, signature } => Some((
            key,
            core_people::proof::PURPOSE_CALLER_PROOF,
            challenge.message(),
            signature,
        )),
        Presented::SealedKey {
            key,
            signature,
            channel_binding,
        } => Some((
            key,
            core_people::proof::PURPOSE_SEALED_CALLER_PROOF,
            challenge.sealed_message(channel_binding),
            signature,
        )),
        _ => None,
    };
    if let Some((key, purpose, message, signature)) = machine_key_sig
        && let Some(machine) = read.folded.machine.machine_of_key(key)
    {
        // TRIAL[gate-g3-6]: Machine has no proof of a caller; a machine's key signs the Gate's challenge under People's caller-proof purpose (plain or sealed), and the Gate checks it.
        if !core_secret::verify(key, purpose, &message, signature) {
            return refuse(
                core_people::words::BAD_PROOF,
                "the machine's signature over the challenge does not verify",
            );
        }
        if !core_machine::pairing::holder_stands(&read.folded.machine, &Holder::machine(machine.0))
        {
            return refuse(
                words::MACHINE_NOT_STANDING,
                "the machine that signed is not in the vault",
            );
        }
        return Ok(ProvedActor::Machine(machine));
    }
    let rooting = rooting_of(&read.folded.vault);
    core_people::prove(&read.folded.people, &rooting, challenge, presented).map(ProvedActor::Person)
}

/// The verb's arguments: the frame's `args`, in the verb's own input form (postcard). The Gate
/// read the frame's place, audience and amount before the body ran (`core_pack_api::read_input`).
/// One decode for the judgement of an invitee and for the bodies of the core's verbs above it.
pub fn args<T: serde::de::DeserializeOwned>(verb: &Name, input: &[u8]) -> Result<T, Refusal> {
    let frame: core_pack_api::ActInput = postcard::from_bytes(input).map_err(|_| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            format!("the input of {verb} is not a frame"),
        )
    })?;
    postcard::from_bytes(&frame.args).map_err(|_| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            format!("the arguments of {verb} do not decode as its input form"),
        )
    })
}

/// The caller of the invitee's accept, proved by People as the holder of the invitation the call names, in the
/// way the accept's ONE form of arguments says (`core_people::invitee::AcceptArgs`):
/// - with a key of their own (`core_people::prove_invitee`): the link's secret in the input, and the key that
///   signed the Gate's challenge with the invitation (`invitee_message`, `PURPOSE_INVITEE_PROOF`). The key speaks
///   for nobody yet; it is the key the accept binds.
/// - with their account at our host (card T23, `core_people::invitee::prove_invitee_by_vouch`): our host vouches
///   that the invited person signed in to that account to accept this invitation.
///
/// Either proves the right to accept this invitation and nothing else. Arguments and a proof that do not go
/// together prove nobody.
fn prove_invitee(
    read: &ReadState,
    req: &CallReq,
    challenge: &Challenge,
) -> Result<ProvedActor, Refusal> {
    use core_people::invitee::{AcceptArgs, AcceptWith, PresentedAccount};
    let a: AcceptArgs = args(&req.verb, &req.input)?;
    let (proved, invitation, kind) = match (a.with, &req.presented) {
        (
            AcceptWith::Key { class, .. },
            Presented::Key { key, signature } | Presented::SealedKey { key, signature, .. },
        ) => {
            let presented = core_people::PresentedInvitee {
                invitation: a.invitation,
                secret: a.secret,
                key: *key,
                signature: signature.clone(),
            };
            let proved = match &req.presented {
                Presented::SealedKey {
                    channel_binding, ..
                } => core_people::prove_invitee_sealed(
                    &read.snapshot,
                    &presented,
                    challenge,
                    channel_binding,
                )?,
                _ => core_people::prove_invitee(&read.snapshot, &presented, challenge)?,
            };
            // TRIAL[gate-a2-1]: `ProvedActor::Invitee` (frozen in `gate.held`) keeps People's first-pass `Proved`; built: People's `ProvedInvitee` carried in it as the proof of its key (strength Key, never owner grade), and read back by `invitee_of`.
            let as_proved = Proved {
                person: proved.person,
                kind: core_people::ProofKind::Key {
                    key: proved.key,
                    class,
                },
                strength: core_people::Strength::Key,
                owner_grade: false,
            };
            (as_proved, proved.invitation, proved.kind)
        }
        (AcceptWith::Account { subject }, Presented::SignIn { person, vouch }) => {
            let presented = PresentedAccount {
                invitation: a.invitation,
                secret: a.secret,
                subject,
            };
            let proved = core_people::invitee::prove_invitee_by_vouch(
                &read.snapshot,
                &rooting_of(&read.folded.vault),
                challenge,
                &presented,
                *person,
                vouch,
            )?;
            let as_proved = Proved {
                person: proved.person,
                kind: core_people::ProofKind::SignIn,
                strength: core_people::Strength::HostWord,
                owner_grade: false,
            };
            (as_proved, proved.invitation, proved.kind)
        }
        _ => {
            return refuse(
                core_people::words::KEY_NOT_BOUND,
                "an invitee presents the key they made, signed over the challenge and the invitation, or our host's vouch for their sign-in, as the accept's arguments say",
            );
        }
    };
    Ok(ProvedActor::Invitee {
        proved,
        invitation,
        kind,
    })
}

/// The invitation an invitee acts on stands as the power of its own answer: it still waits.
// TRIAL[gate-ja-3]: Grant has no basis "the holder of this invitation" (no power of a Grant can stand for it, verbs-b-6); built: Grant's `Basis::Itself` (the person the invitation is about acts on it), checked against the invitation's row, with no Grant cited.
fn invitation_power(
    read: &ReadState,
    verb: &VerbDecl,
    invitation: &InvitationId,
    holder: Holder,
) -> Result<Allowed, Refusal> {
    if !INVITEE_VERBS.contains(&verb.name) {
        return refuse(
            core_grant::words::MISSING_POWER,
            format!(
                "a person not in yet may answer their invitation and call nothing else ({})",
                verb.name
            ),
        );
    }
    match core_people::invitation::read_invitation(&read.snapshot, invitation) {
        Some((inv, _))
            if inv.state == core_people::InvitationState::Waiting
                && Holder::person(inv.person) == holder =>
        {
            Ok(Allowed {
                under: vec![core_grant::Under {
                    holder,
                    basis: core_grant::Basis::Itself,
                }],
                line_maxima: BTreeMap::new(),
            })
        }
        _ => refuse(
            core_people::words::INVITATION_CLOSED,
            "the invitation no longer waits for this person",
        ),
    }
}

// ---------------------------------------------------------------------------------------------
// (c) the frame around the input
// ---------------------------------------------------------------------------------------------

/// The place, the audience and the money of this call, as the verb's declaration reads them.
// TRIAL[gate-g3-7]: step 2's order has no step for this; the place comes from the input's frame, so it is read before Grant judges the power at it.
pub fn read_input(verb: &VerbDecl, req: &CallReq) -> Result<InputRead, Refusal> {
    core_pack_api::read_input(verb, &req.place, &req.input)
}

// ---------------------------------------------------------------------------------------------
// (d) Grant: judge the power
// ---------------------------------------------------------------------------------------------

/// What the judgement of the power found, kept for the receipt, Check-in, Line and GA-2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Power {
    /// The power the verb declares.
    pub power: Name,
    /// Every holder the act runs under: the actor, who it is for, every holder on the way.
    pub holders: Vec<Holder>,
    /// The holders whose Grants must give the power: all of them, or, for the entry of a port's filler (need G1),
    /// the filler pack alone. The declared port line lets the others reach that ONE entry; they stay in `holders`,
    /// so their sights narrow its view and every onward call of its body is judged under each of them.
    pub asked: Vec<Holder>,
    /// For a filler's entry: who was asked, and for what, when the port was called (`types::OnTheWay`). Their yes,
    /// judged again now, is kept beside the filler's own in `allowed`: the Grants on the way are cited and the
    /// lowest line maximum holds.
    pub on_the_way: Option<crate::types::OnTheWay>,
    pub place: Place,
    /// Where the power must reach: the act's place, or the vault's own level for a firing of a job
    /// about nothing (the two are disjoint: a Grant at one place does not cover the vault's level).
    pub reach: Reach,
    pub chain: ParentChain,
    /// The value of `grant.role_scope` in force at the place.
    pub role_table: Value,
    /// Grant's yes: under which Grants, and the strictest maximum on each line.
    pub allowed: Allowed,
    /// GR-8 on this machine, the strictest over the agents on the way.
    pub agent: AgentReach,
    /// True when any cited Grant basis under this power is a `GrantKind::Proposal`.
    proposal_grant: bool,
    /// The single chosen Grant basis decided before execution (`Owner`, `Role`, `Explicit`,
    /// `LegacyOpening`, `Once`, or `None`).
    pub grant_basis: core_decls::grant::GrantBasis,
    /// Route classification when this power was judged via `Folded::act_power_at` (for GA-2
    /// commit-time re-judgement).
    pub act_power_route: Option<ActPowerJudgedRoute>,
    /// Row versions observed during branch selection; re-checked and pinned at commit.
    pub bound_selection: Vec<(RowKey, Id)>,
    /// Validated claim-setting proposal standing when this call must wait as an independent ask.
    setting_proposal: Option<Box<setting_proposal::SettingProposalStanding>>,
    /// Validated direct-self or own-program standing for core `people.read_own`.
    read_own: Option<read_own::ReadOwnStanding>,
}

/// Route classification recorded when a call is judged via `Folded::act_power_at`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActPowerJudgedRoute {
    Direct { direct_owner_eligible: bool },
    NestedNonForwarded { for_self: bool },
    Forwarded,
    CarriedOrForAnother,
}

impl Power {
    /// True when any cited Grant basis under this power is a `GrantKind::Proposal`.
    pub fn is_proposal_grant(&self) -> bool {
        self.proposal_grant
    }

    /// Constructs a `Power` judged via `Folded::act_power_at` for a registered act power.
    #[allow(clippy::too_many_arguments)]
    pub fn from_act_power(
        power: Name,
        holders: Vec<Holder>,
        place: Place,
        reach: Reach,
        chain: ParentChain,
        role_table: Value,
        allowed: Allowed,
        agent: AgentReach,
        proposal_grant: bool,
        grant_basis: core_decls::grant::GrantBasis,
        act_power_route: ActPowerJudgedRoute,
        bound_selection: Vec<(RowKey, Id)>,
    ) -> Self {
        Self {
            power,
            asked: holders.clone(),
            holders,
            on_the_way: None,
            place,
            reach,
            chain,
            role_table,
            allowed,
            agent,
            proposal_grant,
            grant_basis,
            act_power_route: Some(act_power_route),
            bound_selection,
            setting_proposal: None,
            read_own: None,
        }
    }

    /// Validated claim-setting proposal standing for this call, if any.
    pub fn setting_proposal(&self) -> Option<&setting_proposal::SettingProposalStanding> {
        self.setting_proposal.as_deref()
    }

    /// True when this call stands on claim-setting proposal authority and cannot commit directly.
    pub fn is_setting_proposal(&self) -> bool {
        self.setting_proposal.is_some()
    }

    /// Constructs a single-use `Power` standing on a verified local `ApproveOnce` missing-power
    /// settlement for `holder` alone (never impersonating the answering holder or Owner).
    #[allow(clippy::too_many_arguments)]
    pub fn single_use_once(
        power: Name,
        holder: Holder,
        place: Place,
        chain: ParentChain,
        role_table: Value,
        allowed: Allowed,
        agent: AgentReach,
        ask: Id,
    ) -> Self {
        Self {
            power,
            asked: vec![holder],
            holders: vec![holder],
            on_the_way: None,
            place,
            reach: Reach::At(place),
            chain,
            role_table,
            allowed,
            agent,
            proposal_grant: false,
            grant_basis: core_decls::grant::GrantBasis::Once { ask },
            act_power_route: None,
            bound_selection: Vec::new(),
            setting_proposal: None,
            read_own: None,
        }
    }
}

/// The holders an act runs under: the actor; who it is for, when that is someone else (the
/// stricter of the two Grants); for a nested call, every holder on the way (DESIGN.md 4.3 item 11).
pub fn holders_of(actor: &ProvedActor, for_whom: Option<Holder>) -> Vec<Holder> {
    let mut out = match actor {
        ProvedActor::Carried { chain, .. } => chain.clone(),
        other => vec![other.holder()],
    };
    if let Some(f) = for_whom
        && !out.contains(&f)
    {
        out.push(f);
    }
    out
}

/// Resolves `project`'s parent chain from `links`, preserving project identity on the project axis
/// for every project on the walk whose `link.place.project` is `Axis::Whole` (such as
/// `root_project` at `vault_place()` or a world-scoped project) so Setting reads
/// `SettingPlace::Project(p.0)` for every ancestor in the project DAG.
fn project_chain_from_links(
    project: ProjectId,
    links: &core_project::graph::Links,
) -> Result<ParentChain, Refusal> {
    let mut chain = core_project::graph::chain_from_links(project, links)?;
    if chain
        .ancestors
        .iter()
        .any(|(_, p)| p.project == Axis::Whole)
    {
        let reached = core_project::graph::walk_up(
            &[project],
            links,
            core_project::graph::WalkOrder::Nearest,
            |_, _| Ok(()),
        )?;
        for (p, d) in reached {
            if let Some(link) = links.get(&p)
                && link.place.project == Axis::Whole
            {
                let project_axis = Place {
                    project: Axis::One(p.0),
                    ..link.place
                };
                if !chain.ancestors.contains(&(d, project_axis)) {
                    chain.ancestors.push((d, project_axis));
                }
            }
        }
        chain.ancestors.sort();
    }
    Ok(chain)
}

/// The chain of parents of a place (Scope's value, made from Project's links): a place in a
/// project gets the project's chain; any other place stands alone.
pub fn parent_chain_of(read: &ReadState, place: &Place) -> Result<ParentChain, Refusal> {
    #[cfg(test)]
    reads::one(reads::CHAIN);
    match place.project {
        Axis::One(project) => {
            let links = core_project::read::links(&read.snapshot);
            project_chain_from_links(ProjectId(project), &links)
        }
        Axis::Whole => Ok(ParentChain::alone(*place)),
    }
}

/// The role table in force along the chain: Setting's value of `grant.role_scope`, with the role presets of the
/// packs in force joined to its rows (`VerbTable::role_presets`: a pack's own verbs, none that reaches a guarded
/// effect). A pack that is a candidate, switched off or removed has no verb in force and adds nothing.
// TRIAL[gate-g3-8]: Grant's judgement needs this Setting (and Project's chain) before step 2's step "Setting (the values in force)"; it is read here, from the same snapshot, so SG-3 still holds.
// CHOICE[role-presets-at-the-judgement]: the presets join where a call's power is judged, and the Setting's own value stays what the Owner set: the fold of Grants and `setting.read` show the Setting, so no pack's install changes a stored value or what a Grant given earlier folds to.
pub fn role_table_in_force(read: &ReadState, chain: &ParentChain) -> Result<Value, Refusal> {
    #[cfg(test)]
    reads::one(reads::ROLE_TABLE);
    let at = ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    let what = kept_name(b"gate.role_table", &at);
    kept_setting(read, &what, |now| {
        value_in_force(now, &read.tables.keys, &KEY_ROLE_TABLE, &at)
            .map(|f| core_grant::with_presets_ordinary(f.value, read.verbs.ordinary_role_presets()))
    })
}

/// Effective `grant.delegation.max_hops` along `chain`: in a rooted vault (`read.folded.rooted`),
/// evaluated strictly from folded signed acts in `read.folded.setting` plus the immutable
/// accepted default (`VA-12`, matching [`crate::folded::Folded::max_hops_in_force`] without
/// reading raw `TABLE_VALUE`/`\0pin\0` store rows); in an unrooted vault, evaluated via Setting's
/// `value_in_force` (cached beside the store).
/// Falls back to `read.folded.grant.policy().max_hops` only when `MAX_HOPS` is undeclared in
/// `read.tables.keys`; fails closed to `0` on unreadable or refused Setting rows.
pub fn max_hops_in_force(read: &ReadState, chain: &ParentChain) -> usize {
    let key = core_decls::grant::keys::MAX_HOPS;
    let Some(decl) = read.tables.keys.get(&key) else {
        return read.folded.grant.policy().max_hops;
    };
    if read.folded.rooted {
        if read.folded.values.max_hops_default.is_some() {
            return read.folded.max_hops_in_force(&read.tables.keys, chain);
        }
        let default = core_setting::read_default(&read.snapshot, decl);
        let at = ReadAt {
            chain: chain.clone(),
            person: None,
            machine: None,
            item: None,
            row: None,
        };
        return core_setting::value_in_force_in_part(
            &read.folded.setting,
            default,
            &read.tables.keys,
            &key,
            &at,
        )
        .map(|f| f.value.as_int().unwrap_or(0).max(0) as usize)
        .unwrap_or(0);
    }
    let at = ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    let what = kept_name(b"gate.max_hops", &at);
    kept_setting(read, &what, |now| {
        value_in_force(now, &read.tables.keys, &key, &at)
            .map(|f| f.value.as_int().unwrap_or(0).max(0) as usize)
    })
    .unwrap_or(0)
}

fn grant_part_for_hops(base: &core_grant::GrantPart, hops: usize) -> core_grant::GrantPart {
    let mut cloned = base.clone();
    let mut policy = cloned.policy().clone();
    policy.max_hops = hops;
    cloned.resolve_policy(policy);
    cloned
}

pub fn grant_with_max_hops<'a>(
    read: &'a ReadState,
    chain: &ParentChain,
) -> std::borrow::Cow<'a, core_grant::GrantPart> {
    let base: &core_grant::GrantPart = &read.folded.grant;
    let hops = max_hops_in_force(read, chain);
    if hops == base.policy().max_hops {
        std::borrow::Cow::Borrowed(base)
    } else {
        std::borrow::Cow::Owned(grant_part_for_hops(base, hops))
    }
}

fn grant_with_max_hops_cached<'a>(
    read: &'a ReadState,
    chain: &ParentChain,
    cache: &'a mut BTreeMap<usize, core_grant::GrantPart>,
) -> &'a core_grant::GrantPart {
    let base: &core_grant::GrantPart = &read.folded.grant;
    let hops = max_hops_in_force(read, chain);
    if hops == base.policy().max_hops {
        base
    } else {
        cache
            .entry(hops)
            .or_insert_with(|| grant_part_for_hops(base, hops))
    }
}

pub fn judge_with_max_hops(
    read: &ReadState,
    holder: &Holder,
    power: &Name,
    reach: &Reach,
    role_table: &Value,
    chain: &ParentChain,
) -> Verdict {
    let effective = grant_with_max_hops(read, chain);
    judge(
        holder,
        power,
        reach,
        &effective,
        role_table,
        &read.folded.people,
        chain,
        read.times.authority,
    )
}

pub fn judge_with_table_max_hops(
    read: &ReadState,
    holder: &Holder,
    power: &Name,
    reach: &Reach,
    table: Result<&core_grant::RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Verdict {
    let effective = grant_with_max_hops(read, chain);
    core_grant::judge_with(
        holder,
        power,
        reach,
        &effective,
        table,
        &read.folded.people,
        chain,
        read.times.authority,
    )
}

#[allow(clippy::too_many_arguments)]
fn judge_all_with_effective_grant(
    read: &ReadState,
    holders: &[Holder],
    power: &Name,
    reach: &Reach,
    effective_grant: &core_grant::GrantPart,
    role_table: &Value,
    chain: &ParentChain,
) -> Verdict {
    judge_all(
        holders,
        power,
        reach,
        effective_grant,
        role_table,
        &read.folded.people,
        chain,
        read.times.authority,
    )
}

pub fn judge_all_with_max_hops(
    read: &ReadState,
    holders: &[Holder],
    power: &Name,
    reach: &Reach,
    role_table: &Value,
    chain: &ParentChain,
) -> Verdict {
    let effective = grant_with_max_hops(read, chain);
    judge_all_with_effective_grant(read, holders, power, reach, &effective, role_table, chain)
}

#[allow(clippy::too_many_arguments)]
fn judge_all_with_table_effective_grant(
    read: &ReadState,
    holders: &[Holder],
    power: &Name,
    reach: &Reach,
    effective_grant: &core_grant::GrantPart,
    table: Result<&core_grant::RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Verdict {
    core_grant::judge_all_with(
        holders,
        power,
        reach,
        effective_grant,
        table,
        &read.folded.people,
        chain,
        read.times.authority,
    )
}

pub fn judge_all_with_table_max_hops(
    read: &ReadState,
    holders: &[Holder],
    power: &Name,
    reach: &Reach,
    table: Result<&core_grant::RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Verdict {
    let effective = grant_with_max_hops(read, chain);
    judge_all_with_table_effective_grant(read, holders, power, reach, &effective, table, chain)
}

#[allow(clippy::too_many_arguments)]
fn judge_under_with_effective_grant(
    read: &ReadState,
    grant_id: core_grant::GrantId,
    holder: &Holder,
    power: &Name,
    reach: &Reach,
    effective_grant: &core_grant::GrantPart,
    table: Result<&core_grant::RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Verdict {
    core_grant::judge::judge_under(
        grant_id,
        holder,
        power,
        reach,
        effective_grant,
        table,
        &read.folded.people,
        chain,
        read.times.authority,
    )
}

pub fn judge_under_with_max_hops(
    read: &ReadState,
    grant_id: core_grant::GrantId,
    holder: &Holder,
    power: &Name,
    reach: &Reach,
    table: Result<&core_grant::RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Verdict {
    let effective = grant_with_max_hops(read, chain);
    judge_under_with_effective_grant(
        read, grant_id, holder, power, reach, &effective, table, chain,
    )
}

fn judge_act_power_with_effective_grant(
    read: &ReadState,
    effective_grant: &core_grant::GrantPart,
    query: &core_grant::ActPowerQuery<'_>,
) -> core_grant::ActPowerJudgement {
    core_grant::judge_act_power(
        effective_grant,
        &read.folded.people,
        read.folded.role_table(),
        query,
        true,
        None,
    )
}

pub fn judge_act_power_with_max_hops(
    read: &ReadState,
    chain: &ParentChain,
    query: &core_grant::ActPowerQuery<'_>,
) -> core_grant::ActPowerJudgement {
    let effective = grant_with_max_hops(read, chain);
    judge_act_power_with_effective_grant(read, &effective, query)
}

/// Live `GrantPart` with `grant.delegation.max_hops` resolved from `folded`'s folded
/// `SettingPart` plus immutable accepted default (zero `NarrowedView` reads and zero `served()`
/// pollution).
pub fn grant_with_max_hops_folded<'a>(
    folded: &'a crate::folded::Folded,
    keys: &core_setting::KeyTable,
    chain: &ParentChain,
) -> std::borrow::Cow<'a, core_grant::GrantPart> {
    let base: &core_grant::GrantPart = &folded.grant;
    let hops = folded.max_hops_in_force(keys, chain);
    if hops == base.policy().max_hops {
        std::borrow::Cow::Borrowed(base)
    } else {
        std::borrow::Cow::Owned(grant_part_for_hops(base, hops))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn judge_with_max_hops_folded(
    folded: &crate::folded::Folded,
    keys: &core_setting::KeyTable,
    holder: &Holder,
    power: &Name,
    reach: &Reach,
    role_table: &Value,
    chain: &ParentChain,
    authority: Moment,
) -> Verdict {
    let effective = grant_with_max_hops_folded(folded, keys, chain);
    judge(
        holder,
        power,
        reach,
        &effective,
        role_table,
        &folded.people,
        chain,
        authority,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn judge_with_table_max_hops_folded(
    folded: &crate::folded::Folded,
    keys: &core_setting::KeyTable,
    holder: &Holder,
    power: &Name,
    reach: &Reach,
    table: Result<&core_grant::RoleTable, &Refusal>,
    chain: &ParentChain,
    authority: Moment,
) -> Verdict {
    let effective = grant_with_max_hops_folded(folded, keys, chain);
    core_grant::judge_with(
        holder,
        power,
        reach,
        &effective,
        table,
        &folded.people,
        chain,
        authority,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn judge_all_with_table_max_hops_folded(
    folded: &crate::folded::Folded,
    keys: &core_setting::KeyTable,
    holders: &[Holder],
    power: &Name,
    reach: &Reach,
    table: Result<&core_grant::RoleTable, &Refusal>,
    chain: &ParentChain,
    authority: Moment,
) -> Verdict {
    let effective = grant_with_max_hops_folded(folded, keys, chain);
    core_grant::judge_all_with(
        holders,
        power,
        reach,
        &effective,
        table,
        &folded.people,
        chain,
        authority,
    )
}

pub fn judge_act_power_with_max_hops_folded(
    folded: &crate::folded::Folded,
    keys: &core_setting::KeyTable,
    chain: &ParentChain,
    query: &core_grant::ActPowerQuery<'_>,
) -> core_grant::ActPowerJudgement {
    let effective = grant_with_max_hops_folded(folded, keys, chain);
    core_grant::judge_act_power(
        &effective,
        &folded.people,
        folded.role_table(),
        query,
        true,
        None,
    )
}

/// Every project with a stored value or pin row for `grant.delegation.max_hops` (empty whenever
/// `MAX_HOPS` is undeclared or does not admit `PlaceKind::Project`). In a rooted vault, reads
/// strictly from folded signed slots and pins in `read.folded.setting` (`VA-12`).
fn max_hops_override_projects(read: &ReadState) -> Vec<ProjectId> {
    let key = core_decls::grant::keys::MAX_HOPS;
    let Some(decl) = read.tables.keys.get(&key) else {
        return Vec::new();
    };
    if !decl.admits(core_setting::PlaceKind::Project) {
        return Vec::new();
    }
    if read.folded.rooted {
        let mut out = BTreeSet::new();
        for slot in read
            .folded
            .setting
            .slots()
            .chain(read.folded.setting.pins())
        {
            if slot.key == key
                && let core_setting::SettingPlace::Project(pid) = slot.place
            {
                out.insert(ProjectId(pid));
            }
        }
        return out.into_iter().collect();
    }
    let table = if decl.retired {
        core_setting::TABLE_SHAPE
    } else {
        core_setting::TABLE_VALUE
    };
    let val_prefix = [key.as_str().as_bytes(), &[0, 1]].concat();
    let pin_prefix = [b"\0pin\0".as_slice(), key.as_str().as_bytes(), &[0, 1]].concat();
    let mut out = BTreeSet::new();
    for (raw_key, _) in read.snapshot.scan(&table, &val_prefix) {
        if let Some(slot) = core_setting::slot_of_row_key(&RowKey::new(table.clone(), raw_key))
            && let core_setting::SettingPlace::Project(pid) = slot.place
        {
            out.insert(ProjectId(pid));
        }
    }
    for (raw_key, _) in read.snapshot.scan(&table, &pin_prefix) {
        if let Some(slot) = core_setting::pin_of_row_key(&RowKey::new(table.clone(), raw_key))
            && let core_setting::SettingPlace::Project(pid) = slot.place
        {
            out.insert(ProjectId(pid));
        }
    }
    out.into_iter().collect()
}

/// The name a value read from Setting is kept under: what it is, and where, for whom and on which machine it is read.
fn kept_name(what: &[u8], at: &ReadAt) -> Vec<u8> {
    let read_at =
        postcard::to_allocvec(&(&at.chain, at.person, at.machine)).expect("a read's place encodes");
    [what, &[0], &read_at].concat()
}

/// A value made of the Settings in force, kept beside the store: every act asks for it and few change a row of
/// Setting. It is made again once a table it was read from changed, or with other tables of declarations or verbs.
fn kept_setting<T: Clone + Send + Sync + 'static>(
    read: &ReadState,
    what: &[u8],
    make: impl FnOnce(&core_store::Snapshot) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    struct Of<T>(
        std::sync::Arc<core_pack::Tables>,
        std::sync::Arc<crate::verbs::VerbTable>,
        T,
    );
    let fits = |of: &Of<T>| {
        std::sync::Arc::ptr_eq(&of.0, &read.tables) && std::sync::Arc::ptr_eq(&of.1, &read.verbs)
    };
    let made = read.snapshot.kept_or_made(what, fits, |now| {
        Ok::<_, Refusal>(Of(read.tables.clone(), read.verbs.clone(), make(now)?))
    })?;
    Ok(made.2.clone())
}

/// GR-8 for every agent among the holders, on this machine, under the vault's
/// `machine.agent_reach_default` (`core_machine::agent_reach_default`): the strictest wins.
pub fn agent_reach_of(read: &ReadState, holders: &[Holder]) -> AgentReach {
    let rooting = rooting_of(&read.folded.vault);
    let default = core_machine::agent_reach_default(&read.folded.setting);
    let here = MachineId(read.machine);
    let proposes = holders.iter().filter_map(Holder::as_person).any(|p| {
        agent_reach(
            &read.folded.machine,
            &read.folded.people,
            &rooting,
            default,
            &p,
            Some(here),
        ) == AgentReach::Proposes
    });
    if proposes {
        AgentReach::Proposes
    } else {
        AgentReach::Acts
    }
}

/// The power the verb declares, found in a live Grant of every holder on the way (Grant's
/// `judge_all`: yes only when each holder says yes, the lowest maximum per line). A machine holder
/// counts only while it is in (Machine's `holder_stands`; grant-1).
// OPEN[C-07]: the act is judged at `Reach::At(place)`; an act on the whole vault would need `Reach::Vault`, which no verb declaration can say.
pub fn judge_power(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    place: &Place,
) -> Result<Power, Refusal> {
    judge_power_under(
        read,
        verb,
        &verb.power,
        Reach::At(*place),
        actor,
        for_whom,
        place,
    )
}

/// [`judge_power`] for one call, its input read. A holder may stand on itself to give up its own
/// Grant (DEC-0006 invariant 9, P-GATE-010; M2-20): the core's `grant.take_back` of a Grant whose holder is the
/// person calling, for itself alone, stands on the holder itself (Grant's `Basis::Itself`, no Grant cited) and asks
/// no power over anyone else's. [`judge_again`] asks the same at the write, and Grant's fold judges the act again
/// (`may_restrict`: the holder restricts its own); the act is signed and recorded as every take-back is.
/// An opening proposal may also stand on its holder, and so may a bind or an unbind of a companion that is the
/// caller's own to make. Renaming, editing aliases and setting a face follow the rename rule alone
/// (`rename::judge_call`): self, the person behind an agent, a proved Owner acting directly, or a person who
/// holds `people.rename_others` by a Grant an Owner gave; no Grant of the verbs' own powers substitutes for it.
pub fn judge_power_of_call(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    input: &InputRead,
) -> Result<Power, Refusal> {
    judge_power_of_call_inner(read, verb, actor, None, for_whom, input)
}

/// [`judge_power_of_call`] with the call's [`Origin`], so core `people.read_own` can also stand
/// on a live person calling from their own program while leaving carried sessions on Grants.
pub fn judge_power_of_call_at(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    origin: &Origin,
    for_whom: Option<Holder>,
    input: &InputRead,
) -> Result<Power, Refusal> {
    judge_power_of_call_inner(read, verb, actor, Some(origin), for_whom, input)
}

fn judge_power_of_call_inner(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    origin: Option<&Origin>,
    for_whom: Option<Holder>,
    input: &InputRead,
) -> Result<Power, Refusal> {
    if rename::is_rename_rule_verb(&verb.name) {
        return rename::judge_call(read, verb, actor, for_whom, input);
    }
    if verb.name == settle_versions::SETTLE_VERSIONS {
        return settle_versions::judge_call(read, verb, actor, for_whom, input);
    }
    if let Some(power) = read_own::judge_call(read, verb, actor, origin, for_whom, &input.place) {
        return power;
    }
    let power = match holder_itself_standing(read, verb, actor, for_whom, &input.args) {
        Some(holder) => own_grant_given_up(read, verb, holder, &input.place)?,
        None => {
            if setting_proposal::is_setting_value_verb(read, verb)
                && let Some((key, slot_place)) = setting_pin_target(&verb.name, &input.args)
            {
                let power = judge_power_under(
                    read,
                    verb,
                    &verb.power,
                    Reach::Vault,
                    actor,
                    for_whom,
                    &input.place,
                )?;
                if power.is_proposal_grant() {
                    return Err(Refusal::new(
                        core_grant::words::MISSING_POWER,
                        "a proposal Grant never authorizes a Setting Pin override",
                    ));
                }
                let auth = crate::setting_authority::SettingAuthority::live(
                    &read.folded,
                    &read.tables.keys,
                    &read.snapshot,
                    read.times.authority,
                );
                if power.holders.iter().any(|h| {
                    auth.pin_write_suppressed(
                        *h,
                        &core_setting::ACT_SET,
                        &key,
                        &slot_place,
                        Some(input.place),
                        true,
                    )
                }) {
                    return Err(Refusal::new(
                        core_grant::words::MISSING_POWER,
                        format!("an active Limit suppresses Setting Pin changes on {key}"),
                    ));
                }
                if matches!(slot_place, core_setting::SettingPlace::Circle(_)) {
                    let context = setting_proposal::setting_context(
                        &read.folded,
                        input.place,
                        actor.holder().person_id(),
                    );
                    setting_proposal::check_circle(&context, &read.tables.keys, &key, &slot_place)?;
                }
                power
            } else {
                let ordinary = judge_power(read, verb, actor, for_whom, &input.place);
                if setting_proposal::is_setting_value_verb_name(&verb.name) {
                    setting_proposal::judge_call(read, verb, actor, for_whom, input, ordinary)?
                } else if verb.name == BIND_COMPANION || verb.name == UNBIND_COMPANION {
                    ordinary.map_err(may_not_bind_companion)?
                } else {
                    ordinary?
                }
            }
        }
    };
    proposal_grant::forbid_proposal_pass_on(read, verb, input, &power)?;
    Ok(power)
}

fn holder_itself_standing(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    args: &[u8],
) -> Option<Holder> {
    renounced_by_its_holder(read, verb, actor, for_whom, args)
        .or_else(|| {
            proposal::OpeningProposalStanding::check(read, verb, actor, for_whom, args)
                .map(proposal::OpeningProposalStanding::holder)
        })
        .or_else(|| own_companion_standing(read, verb, actor, for_whom, args))
}

/// The person calling, for itself alone, when the core's bind or unbind of a companion it calls is its own to make
/// and needs no power: People says which are (`is_their_own`), here and in the fold of the act.
fn own_companion_standing(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    args: &[u8],
) -> Option<Holder> {
    let binds = proposal::is_core_verb(read, verb, BIND_COMPANION);
    if !binds && !proposal::is_core_verb(read, verb, UNBIND_COMPANION) {
        return None;
    }
    let holder = proposal::direct_self_person(read, actor, for_whom)?;
    let (people, me) = (&read.folded.people, holder.as_person()?);
    let own = if binds {
        postcard::from_bytes::<BindCompanionArgs>(args).is_ok_and(|a| a.is_their_own(people, me))
    } else {
        postcard::from_bytes::<UnbindCompanionArgs>(args).is_ok_and(|a| a.is_their_own(people, me))
    };
    own.then_some(holder)
}

/// A caller for whom a bind or an unbind of a companion is not their own to make, and who holds no power for it, is
/// none of those who may: People's word for that, and Grant's reason.
fn may_not_bind_companion(refusal: Refusal) -> Refusal {
    if refusal.word != core_grant::words::MISSING_POWER {
        return refusal;
    }
    Refusal::new(core_people::words::MAY_NOT_BIND_COMPANION, refusal.why)
}

/// The holder of the Grant a call takes back (`args`: its arguments), when that holder is the person calling for
/// itself alone, the Grant is the holder's in `read`, and the verb is the core's take-back.
fn renounced_by_its_holder(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    args: &[u8],
) -> Option<Holder> {
    let core_take_back = verb.name == powers::TAKE_BACK
        && verb.power == powers::TAKE_BACK
        && read
            .verbs
            .get(&verb.name)
            .is_some_and(|row| row.owner == core_pack::CORE);
    if !core_take_back || matches!(actor, ProvedActor::Invitee { .. }) {
        return None;
    }
    let holder = actor.holder();
    holder.as_person()?;
    if holders_of(actor, for_whom) != [holder] {
        return None;
    }
    let taken: core_grant::fold::TakeBack = postcard::from_bytes(args).ok()?;
    read.folded
        .grant
        .grant(&taken.grant)
        .filter(|(g, _)| g.holder == holder)
        .map(|_| holder)
}

/// A yes that stands on its one holder itself and on no Grant ([`judge_power_of_call`]).
fn stands_on_its_holder(power: &Power) -> bool {
    power.on_the_way.is_none()
        && matches!(
            power.allowed.under.as_slice(),
            [core_grant::Under {
                basis: core_grant::Basis::Itself,
                ..
            }]
        )
}

fn holder_itself_allowed(holder: Holder) -> Allowed {
    Allowed {
        under: vec![core_grant::Under {
            holder,
            basis: core_grant::Basis::Itself,
        }],
        line_maxima: BTreeMap::new(),
    }
}

/// The act runs under the holder alone, on the holder itself.
fn own_grant_given_up(
    read: &ReadState,
    verb: &VerbDecl,
    holder: Holder,
    place: &Place,
) -> Result<Power, Refusal> {
    let chain = parent_chain_of(read, place)?;
    let role_table = role_table_in_force(read, &chain)?;
    let holders = vec![holder];
    let allowed = holder_itself_allowed(holder);
    let agent = agent_reach_of(read, &holders);
    Ok(Power {
        power: verb.power.clone(),
        asked: holders.clone(),
        holders,
        on_the_way: None,
        place: *place,
        reach: Reach::At(*place),
        chain,
        role_table,
        allowed,
        agent,
        proposal_grant: false,
        grant_basis: core_decls::grant::GrantBasis::None,
        act_power_route: None,
        bound_selection: Vec::new(),
        setting_proposal: None,
        read_own: None,
    })
}

/// Compare every part of the direct person's standing with the power recorded at the call.
fn recheck_direct_power(judged: &Judged, holder: Holder) -> Option<Allowed> {
    let expected_allowed = holder_itself_allowed(holder);
    let power = &judged.power;
    let power_matches = judged.owner == core_pack::CORE
        && power.on_the_way.is_none()
        && power.power == judged.verb.name
        && power.holders == [holder]
        && power.asked == [holder]
        && power.place == judged.input.place
        && power.reach == Reach::At(power.place)
        && power.allowed == expected_allowed;
    power_matches.then_some(expected_allowed)
}

fn recheck_holder_itself(
    read: &ReadState,
    judged: &Judged,
    ended: &dyn Fn(String) -> Refusal,
) -> Result<Allowed, Refusal> {
    if judged.verb.name == read_own::READ_OWN {
        return read_own::recheck_at_write(read, judged).ok_or_else(|| {
            ended("the caller no longer stands for their own people.read_own at the write".into())
        });
    }
    if judged.verb.name == crate::opening::REQUEST_OPENING {
        return proposal::recheck_at_write(read, judged).ok_or_else(|| {
            ended("the opening proposal standing no longer holds at the write".into())
        });
    }
    if judged.verb.name == BIND_COMPANION || judged.verb.name == UNBIND_COMPANION {
        return own_companion_standing(
            read,
            &judged.verb,
            &judged.actor,
            Some(judged.for_whom),
            &judged.input.args,
        )
        .and_then(|holder| recheck_direct_power(judged, holder))
        .ok_or_else(|| ended("the companion is no longer the caller's own at the write".into()));
    }
    renounced_by_its_holder(
        read,
        &judged.verb,
        &judged.actor,
        Some(judged.for_whom),
        &judged.input.args,
    )
    .map(|_| judged.power.allowed.clone())
    .ok_or_else(|| ended("the Grant given up is no longer the caller's own at the write".into()))
}

/// What a pack's firing is judged under (card T17): the power its JOB declares, from the pack's own
/// Grant, in place of the power of the verb of the same name; and the level its job is declared at:
/// the vault's own for a job about nothing, the act's place for a subject's job.
pub struct FiringPower {
    /// The power the job declares; a job that declares none keeps its verb's. Either way the pack's own Grant gives it.
    pub power: Name,
    pub reach: Reach,
}

/// `None`: not a pack's firing.
pub fn firing_power(
    read: &ReadState,
    origin: &Origin,
    verb: &VerbDecl,
    place: &Place,
) -> Option<FiringPower> {
    let Origin::Job { pack, job, .. } = origin else {
        return None;
    };
    let decl = read
        .tables
        .jobs
        .get(job)
        .filter(|_| *pack != core_pack::CORE)?;
    let reach = if decl.place == core_decls::schedule::JobPlace::Vault {
        Reach::Vault
    } else {
        Reach::At(*place)
    };
    Some(FiringPower {
        power: power_a_firing_is_judged_under(decl, Some(verb))?,
        reach,
    })
}

/// Need G22: the power a firing of `job` is judged under at the door, `verb` being the verb in force it calls
/// ([`core_decls::schedule::JobDecl::verb_called`]): a job that declares its call is judged under that verb's own power, whatever power the
/// job names, so a job can NOT lend a power its pack holds to reach a verb whose power it lacks; a job without a
/// declared call under the power it names, else its verb's. A person's arming is judged for this power as well as for
/// the arming power, at the arming and at every firing: a firing acts with no more than its armer could. `None`: the
/// verb is not in force and the job names no power.
pub fn power_a_firing_is_judged_under(
    job: &core_decls::schedule::JobDecl,
    verb: Option<&VerbDecl>,
) -> Option<Name> {
    match (&job.action, &job.power) {
        (None, Some(power)) => Some(power.clone()),
        _ => verb.map(|v| v.power.clone()),
    }
}

/// [`judge_power`] under a power and a reach handed in (a pack's firing, [`firing_power`]); every
/// other check of the verb's judgement is the same.
pub fn judge_power_under(
    read: &ReadState,
    verb: &VerbDecl,
    power: &Name,
    reach: Reach,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    place: &Place,
) -> Result<Power, Refusal> {
    judge_power_asking(read, verb, power, reach, actor, for_whom, place, None)
}

/// [`judge_power`] for the entry of a port's filler (need G1; the design's A16): the caller's verb declared the
/// operation, the entry says it fills it, and the port's pack and the filler are in force (the Gate's port call
/// checked all three). That port line is the leave to reach THIS entry, so the entry's power is asked of the
/// `filler` pack's own Grant alone. It opens nothing else: every holder on the way stays a holder of the act.
/// `on_the_way`: the holders the act that called the port was judged under, asked again here for that same power.
pub fn judge_fill_power(
    read: &ReadState,
    verb: &VerbDecl,
    filler: Holder,
    on_the_way: &crate::types::OnTheWay,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    place: &Place,
) -> Result<Power, Refusal> {
    let mut power = judge_power_asking(
        read,
        verb,
        &verb.power,
        Reach::At(*place),
        actor,
        for_whom,
        place,
        Some(filler),
    )?;
    let way = judge_on_the_way(read, actor, on_the_way, &power.role_table, &power.chain)?;
    power.allowed = way.merged_with(power.allowed);
    power.proposal_grant = proposal_grant::cites_proposal_grant(&read.folded.grant, &power.allowed);
    power.on_the_way = Some(on_the_way.clone());
    Ok(power)
}

/// The yes of the holders on the way of a fill, for the power and at the level they called the port under: Grant's
/// judgement of each, and card T13's rule for a pack's Grant, as for every act.
fn judge_on_the_way(
    read: &ReadState,
    actor: &ProvedActor,
    way: &crate::types::OnTheWay,
    role_table: &Value,
    chain: &ParentChain,
) -> Result<Allowed, Refusal> {
    let allowed =
        judge_all_with_max_hops(read, &way.asked, &way.power, &way.reach, role_table, chain)
            .into_result()?;
    let allowed = packs_grants_count(
        read, actor, &way.asked, &way.power, &way.reach, role_table, chain, allowed,
    )?;
    // The pause (S19) is asked of the Grants on the way as of the act's own.
    not_paused(read, &allowed, chain)?;
    Ok(allowed)
}

/// The design's A16 at a fill, for the place: the port line stands for the entry's POWER, never for a place. A
/// pack on the way that holds a Grant of its own must hold one that reaches the place of the fill, by Grant's own
/// judgement of a power that Grant gives; a pack limited to one place cannot have a filler act at another. A pack
/// that holds no Grant has no limit of its own to carry. The people on the way were judged at this place for the
/// outer act's power.
fn packs_on_the_way_reach(
    read: &ReadState,
    holders: &[Holder],
    filler: &Holder,
    reach: &Reach,
    role_table: &Value,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    let mut effective_grant: Option<std::borrow::Cow<'_, core_grant::GrantPart>> = None;
    for pack in holders
        .iter()
        .filter(|h| h.kind == HolderKind::Pack && *h != filler)
    {
        let own: BTreeSet<&Name> = read
            .folded
            .grant
            .standing_of(pack)
            .into_iter()
            .flat_map(|g| g.powers.iter())
            .collect();
        if own.is_empty() {
            continue;
        }
        let grants = effective_grant.get_or_insert_with(|| grant_with_max_hops(read, chain));
        let reaches = own.iter().any(|power| {
            judge_all_with_effective_grant(read, &[*pack], power, reach, grants, role_table, chain)
                .is_yes()
        });
        if !reaches {
            return refuse(
                core_grant::words::MISSING_POWER,
                "a pack on the way of this fill holds no Grant that reaches the place: the port line lets it reach the entry, and its own limits travel with the call",
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn judge_power_asking(
    read: &ReadState,
    verb: &VerbDecl,
    power: &Name,
    reach: Reach,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    place: &Place,
    filler: Option<Holder>,
) -> Result<Power, Refusal> {
    let holders = holders_of(actor, for_whom);
    let asked = filler.map_or_else(|| holders.clone(), |f| vec![f]);
    if let Some(h) = holders
        .iter()
        .find(|h| !core_machine::pairing::holder_stands(&read.folded.machine, h))
    {
        return refuse(
            words::MACHINE_NOT_STANDING,
            format!("the machine {} on the way is not in the vault", h.id),
        );
    }
    let chain = parent_chain_of(read, place)?;
    let role_table = role_table_in_force(read, &chain)?;
    if let ProvedActor::Invitee { invitation, .. } = actor {
        let allowed = invitation_power(read, verb, invitation, actor.holder())?;
        return Ok(Power {
            power: verb.power.clone(),
            holders,
            asked,
            on_the_way: None,
            place: *place,
            reach,
            chain,
            role_table,
            allowed,
            agent: AgentReach::Acts,
            proposal_grant: false,
            grant_basis: core_decls::grant::GrantBasis::None,
            act_power_route: None,
            bound_selection: Vec::new(),
            setting_proposal: None,
            read_own: None,
        });
    }
    // TRIAL[gate-g3-9]: Grant offers no `judge_all_with`, so the role table is read once per act inside `judge_all` rather than kept per value in force.
    let allowed =
        judge_all_with_max_hops(read, &asked, power, &reach, &role_table, &chain).into_result()?;
    let allowed = packs_grants_count(
        read,
        actor,
        &asked,
        power,
        &reach,
        &role_table,
        &chain,
        allowed,
    )?;
    not_paused(read, &allowed, &chain)?;
    if let Some(filler) = &filler {
        packs_on_the_way_reach(read, &holders, filler, &reach, &role_table, &chain)?;
    }
    let agent = agent_reach_of(read, &holders);
    let proposal_grant = proposal_grant::cites_proposal_grant(&read.folded.grant, &allowed);
    Ok(Power {
        power: power.clone(),
        holders,
        asked,
        on_the_way: None,
        place: *place,
        reach,
        chain,
        role_table,
        allowed,
        agent,
        proposal_grant,
        grant_basis: core_decls::grant::GrantBasis::None,
        act_power_route: None,
        bound_selection: Vec::new(),
        setting_proposal: None,
        read_own: None,
    })
}

/// [`judge_power`] of many verbs for ONE caller at ONE place, as `pack.list_verbs` asks it of every verb in force: each
/// verb's yes or no is the one [`judge_power`] gives (`for_whom` none), and what does not depend on the verb (the holders
/// standing, the place's chain, the role table in force and its read, the pause's value) is read once for the list, not
/// once a verb (row m3-verb-list-flat-in-old-vault: 186 verbs each read the role table in force again).
pub struct PowersAt<'r> {
    read: &'r ReadState,
    actor: &'r ProvedActor,
    place: Place,
    holders: Vec<Holder>,
    /// `None`: no verb is given here, for a reason that is the same for every verb (a holder not standing, no chain, no
    /// role table, the pause's value unreadable).
    stands: Option<Standing<'r>>,
}

use core_grant::GrantId;
use std::cell::{LazyCell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};

/// Ordinary powers shared by all holders. Only a structural Owner has a wildcard.
enum OrdinaryPowers {
    Judge,
    All,
    Named {
        granted: HashSet<Name>,
        // Even the starter circles have templates. Ask Grant about membership only for
        // powers a live clause could add, once per power, not once per verb.
        conditional: HashMap<Name, OnceCell<bool>>,
    },
}

struct Standing<'r> {
    chain: ParentChain,
    role_table: Value,
    table: Result<core_grant::RoleTable, Refusal>,
    effective_grant: std::borrow::Cow<'r, core_grant::GrantPart>,
    pause_after: Result<Value, Refusal>,
    non_owner_grade: bool,
    ordinary: OrdinaryPowers,
    last_use: RefCell<HashMap<GrantId, Option<Moment>>>,
    not_paused: RefCell<HashMap<GrantId, bool>>,
}

impl Standing<'_> {
    fn last_use_of(&self, read: &ReadState, id: &GrantId) -> Option<Moment> {
        *self
            .last_use
            .borrow_mut()
            .entry(*id)
            .or_insert_with(|| core_grant::access::last_use_of(&read.snapshot, id))
    }

    // As in `grant_chain_not_paused`, only Delegate links carry the ordinary pause.
    // A standing path is acyclic. Cache its suffixes too, including a paused parent.
    fn chain_not_paused(&self, read: &ReadState, mut id: GrantId, after: &Value) -> bool {
        if after.as_int().is_none() {
            return true;
        }
        let mut cache = self.not_paused.borrow_mut();
        let mut path = Vec::new();
        let live = loop {
            if let Some(&live) = cache.get(&id) {
                break live;
            }
            let Some((grant, _)) = read.folded.grant.grant(&id) else {
                break true;
            };
            path.push(id);
            let people = &read.folded.people;
            if core_grant::access::is_app_or_agent(&grant.holder, people)
                && core_grant::access::paused(
                    grant,
                    self.last_use_of(read, &id),
                    after,
                    people,
                    read.times.recording,
                )
                .is_err()
            {
                break false;
            }
            let Some(parent) = grant.parent.filter(|_| grant.kind.is_delegate()) else {
                break true;
            };
            id = parent;
        };
        cache.extend(path.into_iter().map(|id| (id, live)));
        live
    }

    fn index(&self, read: &ReadState, holders: &[Holder], reach: &Reach) -> OrdinaryPowers {
        let (Ok(table), Ok(after)) = (&self.table, &self.pause_after) else {
            return OrdinaryPowers::Judge;
        };
        let part = &self.effective_grant;
        let now = read.times.authority;
        if holders.is_empty()
            || holders.iter().any(|h| {
                h.kind == HolderKind::Pack
                    || h.as_person().is_some_and(|p| !read.folded.people.is_in(&p))
                    || part
                        .limits(*h)
                        .any(|l| l.active(now) && l.limit.reach.reaches(reach, &self.chain))
                    || part.circles().any(|c| {
                        c.reach.reaches(reach, &self.chain)
                            && c.restrictions.iter().any(|power| {
                                core_grant::judge::suppressed_at(
                                    part,
                                    *h,
                                    power,
                                    reach,
                                    &self.chain,
                                    now,
                                    None,
                                )
                            })
                    })
            })
        {
            return OrdinaryPowers::Judge;
        }

        // Grant keeps Bound sponsors private. Zero-hop standing identifies grants
        // that need no sponsor; it is never used to decide a sponsored power.
        let independent = LazyCell::new(|| grant_part_for_hops(part, 0));
        let mut common: Option<HashSet<Name>> = None;
        for holder in holders {
            let standing = part.standing_of(holder);
            if let Some(owner) = standing
                .iter()
                .find(|g| core_grant::judge::is_owner_grant(g))
            {
                if !self.chain_not_paused(read, owner.id, after) {
                    return OrdinaryPowers::Judge;
                }
                continue;
            }
            let granted = self.granted(read, &standing, reach, table, after, || {
                independent
                    .standing_of(holder)
                    .into_iter()
                    .map(|g| g.id)
                    .collect()
            });
            match &mut common {
                Some(names) => names.retain(|p| granted.contains(p)),
                None => common = Some(granted),
            }
        }
        let Some(granted) = common else {
            return OrdinaryPowers::All;
        };
        let conditional = part
            .circles()
            .flat_map(|c| part.template(c.id))
            .filter(|c| c.give.reach.reaches(reach, &self.chain))
            .flat_map(|c| &c.give.powers)
            .map(|p| (p.clone(), OnceCell::new()))
            .collect();
        OrdinaryPowers::Named {
            granted,
            conditional,
        }
    }

    fn granted(
        &self,
        read: &ReadState,
        standing: &[&core_grant::Grant],
        reach: &Reach,
        table: &core_grant::RoleTable,
        after: &Value,
        independent: impl FnOnce() -> HashSet<GrantId>,
    ) -> HashSet<Name> {
        let part = &self.effective_grant;
        let now = read.times.authority;
        let direct = LazyCell::new(independent);
        let mut selected = HashSet::new();
        let mut granted = HashSet::new();
        // Grant chooses the first ordinary path, or the first proposal if none.
        // The pause is checked *after* selection: a second path cannot rescue it.
        for g in standing
            .iter()
            .filter(|g| !g.kind.is_proposal())
            .chain(standing.iter().filter(|g| g.kind.is_proposal()))
        {
            if g.kind.ends().is_some_and(|end| now >= end) || !g.reach.reaches(reach, &self.chain) {
                continue;
            }
            let role = g.role.as_ref().and_then(|r| table.powers_of(r));
            for power in g.powers.iter().chain(role.into_iter().flatten()) {
                if selected.contains(power)
                    || g.narrowings
                        .iter()
                        .any(|n| n.removes.contains(power) && n.at.reaches(reach, &self.chain))
                {
                    continue;
                }
                if (g.kind.is_delegate() || !direct.contains(&g.id))
                    && !judge_under_with_effective_grant(
                        read,
                        g.id,
                        &g.holder,
                        power,
                        reach,
                        part,
                        Ok(table),
                        &self.chain,
                    )
                    .is_yes()
                {
                    continue;
                }
                selected.insert(power);
                if self.chain_not_paused(read, g.id, after) {
                    granted.insert(power.clone());
                }
            }
        }
        granted
    }
}

/// The judge of every verb's power for `actor` at `place` ([`PowersAt::gives`]).
pub fn powers_at<'r>(read: &'r ReadState, actor: &'r ProvedActor, place: &Place) -> PowersAt<'r> {
    let holders = holders_of(actor, None);
    let stands = (|| {
        if holders
            .iter()
            .any(|h| !core_machine::pairing::holder_stands(&read.folded.machine, h))
        {
            return None;
        }
        let chain = parent_chain_of(read, place).ok()?;
        let role_table = role_table_in_force(read, &chain).ok()?;
        let table = core_grant::RoleTable::read(&role_table);
        let effective_grant = grant_with_max_hops(read, &chain);
        let pause_after = pause_after(read, &chain);
        let mut s = Standing {
            chain,
            role_table,
            table,
            effective_grant,
            pause_after,
            non_owner_grade: matches!(actor, ProvedActor::Person(p) if !live_owner_grade(read, p)),
            ordinary: OrdinaryPowers::Judge,
            last_use: RefCell::default(),
            not_paused: RefCell::default(),
        };
        if !matches!(actor, ProvedActor::Invitee { .. }) {
            s.ordinary = s.index(read, &holders, &Reach::At(*place));
        }
        Some(s)
    })();
    PowersAt {
        read,
        actor,
        place: *place,
        holders,
        stands,
    }
}

impl PowersAt<'_> {
    /// The ordinary verdict of `judge_power` plus the listing's live act-power rules.
    pub fn gives(&self, verb: &VerbDecl) -> bool {
        let Some(s) = &self.stands else { return false };
        let (read, actor) = (self.read, self.actor);
        if let ProvedActor::Invitee { invitation, .. } = actor {
            return invitation_power(read, verb, invitation, actor.holder()).is_ok();
        }
        if matches!(s.ordinary, OrdinaryPowers::All) && !s.non_owner_grade {
            return true;
        }
        let Ok(after) = s.pause_after.as_ref() else {
            return false;
        };
        let reach = Reach::At(self.place);
        let desc = read.folded.act_power_descriptor(&read.tables, &verb.name);
        let without_owner = s.non_owner_grade && desc.is_some();
        let check = || self.check_ordinary(s, &verb.power, &reach, after, without_owner);
        let given = match &s.ordinary {
            OrdinaryPowers::All if !without_owner => true,
            // Act-power names in an ordinary role are subject to Grant's per-place cells.
            OrdinaryPowers::Named {
                granted,
                conditional,
            } if !core_decls::grant::is_act_power_name(&verb.power) => {
                if !without_owner && let Some(answer) = conditional.get(&verb.power) {
                    *answer.get_or_init(check)
                } else {
                    granted.contains(&verb.power)
                }
            }
            _ => check(),
        };
        if given {
            return true;
        }
        let Some(desc) = desc else {
            return false;
        };
        let route = match actor {
            ProvedActor::Person(_) if self.holders.len() == 1 => {
                core_grant::ActPowerRoute::Direct {
                    direct_owner_eligible: !s.non_owner_grade,
                    machine_reach: core_grant::AgentReach::Acts,
                    run_grants: None,
                }
            }
            _ => core_grant::ActPowerRoute::CarriedOrForAnother {
                holders: &self.holders,
                machine_reach: core_grant::AgentReach::Acts,
                run_grants: None,
            },
        };
        let query = core_grant::ActPowerQuery {
            descriptor: &desc,
            holder: actor.holder(),
            reach: &reach,
            chain: &s.chain,
            route,
            context: core_grant::ActPowerContext::Live {
                authority_now: read.times.authority,
                recording_now: read.times.recording,
                pause_after: after,
                last_use_of: &|id| s.last_use_of(read, id),
            },
            role_presets: Some(read.verbs.role_presets()),
        };
        judge_act_power_with_effective_grant(read, &s.effective_grant, &query).is_allowed()
    }

    fn check_ordinary(
        &self,
        s: &Standing<'_>,
        power: &Name,
        reach: &Reach,
        after: &Value,
        without_owner: bool,
    ) -> bool {
        let read = self.read;
        let judged = if without_owner {
            non_owner_ordinary_allowed(read, &self.holders[0], power, reach, s)
        } else {
            judge_all_with_table_effective_grant(
                read,
                &self.holders,
                power,
                reach,
                &s.effective_grant,
                s.table.as_ref(),
                &s.chain,
            )
            .into_result()
        };
        judged
            .and_then(|allowed| {
                packs_grants_count(
                    read,
                    self.actor,
                    &self.holders,
                    power,
                    reach,
                    &s.role_table,
                    &s.chain,
                    allowed,
                )
            })
            .is_ok_and(|allowed| {
                allowed
                    .under
                    .iter()
                    .filter_map(|u| u.basis.grant())
                    .all(|id| s.chain_not_paused(read, id, after))
            })
    }
}

/// Ordinary-power judgement for a single standing holder ignoring structural Owner grants: used by
/// [`PowersAt::gives`] on verbs with a declared act power when the caller is an Owner by role
/// acting on a non-owner-grade key, so they still see ordinary granted powers as any other
/// standing person without receiving structural Owner privilege via `Basis::Owner`.
fn non_owner_ordinary_allowed(
    read: &ReadState,
    holder: &Holder,
    power: &Name,
    reach: &Reach,
    s: &Standing<'_>,
) -> Result<Allowed, Refusal> {
    if let Some(p) = holder.as_person()
        && !read.folded.people.is_in(&p)
    {
        return Err(Refusal::new(
            core_grant::words::NOT_STANDING,
            "the actor is not in the vault",
        ));
    }
    let mut proposal: Option<Allowed> = None;
    for g in s.effective_grant.standing_of(holder) {
        if core_grant::judge::is_owner_grant(g) {
            continue;
        }
        if let Verdict::Yes(allowed) = judge_under_with_effective_grant(
            read,
            g.id,
            holder,
            power,
            reach,
            &s.effective_grant,
            s.table.as_ref(),
            &s.chain,
        ) {
            if !g.kind.is_proposal() {
                return Ok(allowed);
            }
            proposal.get_or_insert(allowed);
        }
    }
    proposal.ok_or_else(|| {
        Refusal::new(
            core_grant::words::MISSING_POWER,
            format!("no non-Owner standing Grant gives {power} here"),
        )
    })
}

/// What [`powers_at`] reads once for a list and [`judge_power`] once a verb, counted in this crate's tests only (row
/// m3-verb-list-flat-in-old-vault): the chain of parents, the role table in force, the pause's value. One count a thread.
#[cfg(test)]
pub(crate) mod reads {
    use std::cell::Cell;
    thread_local! {
        static COUNTS: Cell<[u32; 3]> = const { Cell::new([0; 3]) };
    }
    pub(crate) const CHAIN: usize = 0;
    pub(crate) const ROLE_TABLE: usize = 1;
    pub(crate) const PAUSE: usize = 2;
    pub(crate) fn one(which: usize) {
        COUNTS.with(|c| {
            let mut n = c.get();
            n[which] += 1;
            c.set(n);
        });
    }
    /// The reads since the last take, `[chain, role table, pause]`; the count starts again at nothing.
    pub(crate) fn take() -> [u32; 3] {
        COUNTS.with(|c| c.replace([0; 3]))
    }
}

/// The pack a holder on the way is: the acting pack by its name, another by the packs whose verbs are in force.
fn pack_named(read: &ReadState, actor: &ProvedActor, holder: &Holder) -> Option<Name> {
    if let ProvedActor::Pack(name) = actor
        && pack_holder(name) == *holder
    {
        return Some(name.clone());
    }
    read.tables
        .verbs
        .iter()
        .map(|d| &d.owner)
        .find(|owner| pack_holder(owner) == *holder)
        .cloned()
}

/// Card T13: a pack's own Grant is bound to the content hash it came with. For each pack among the holders an act
/// runs under, the Grant its yes stands on must count for the pack's catalogue row as the call's own view holds it
/// (Pack's `grant_counts`: a Grant that came with an install counts only while that hash is in force; one a holder
/// gave later counts). Where it does not, another standing Grant of the pack that counts and gives the power by
/// Grant's judgement of exactly that Grant (`judge_under`) takes its place. No row, or no such Grant: a missing
/// power. So a candidate's Grant is inert, and another hash installed later under the same name inherits nothing.
// TRIAL[join-pack-grant-maxima]: Grant's `judge_all` takes no word on which Grants count, so where another Grant takes the place of one that does not count, the line maxima of the one that does not count stay merged in; they only tighten.
#[allow(clippy::too_many_arguments)]
fn packs_grants_count(
    read: &ReadState,
    actor: &ProvedActor,
    holders: &[Holder],
    power: &Name,
    reach: &Reach,
    role_table: &Value,
    chain: &ParentChain,
    mut allowed: Allowed,
) -> Result<Allowed, Refusal> {
    let mut effective_grant: Option<std::borrow::Cow<'_, core_grant::GrantPart>> = None;
    for holder in holders.iter().filter(|h| h.kind == HolderKind::Pack) {
        let missing = || {
            Refusal::new(
                core_grant::words::MISSING_POWER,
                format!(
                    "no Grant of the pack that counts for its content hash in force gives {power} here: a missing power is a missing verb"
                ),
            )
        };
        let Some(at) = allowed.under.iter().position(|u| u.holder == *holder) else {
            continue;
        };
        let name = pack_named(read, actor, holder).ok_or_else(missing)?;
        let (_, row) = core_pack::read_row(&read.snapshot, &name)?.ok_or_else(missing)?;
        if allowed.under[at]
            .basis
            .grant()
            .is_none_or(|g| core_pack::grant_counts(&row, g.0))
        {
            continue;
        }
        let grants = effective_grant.get_or_insert_with(|| grant_with_max_hops(read, chain));
        let table = core_grant::RoleTable::read(role_table);
        let other = grants
            .standing_of(holder)
            .into_iter()
            .filter(|g| core_pack::grant_counts(&row, g.id.0))
            .find_map(|g| {
                judge_under_with_effective_grant(
                    read,
                    g.id,
                    holder,
                    power,
                    reach,
                    grants,
                    table.as_ref(),
                    chain,
                )
                .into_result()
                .ok()
            })
            .ok_or_else(missing)?;
        for (line, most) in other.line_maxima {
            allowed
                .line_maxima
                .entry(line)
                .and_modify(|m| *m = (*m).min(most))
                .or_insert(most);
        }
        if let Some(under) = other.under.into_iter().next() {
            allowed.under[at] = under;
        }
    }
    Ok(allowed)
}

// ---------------------------------------------------------------------------------------------
// (e) Setting: the values in force
// ---------------------------------------------------------------------------------------------

/// The values of every key the verb's pack declared, at the act's place and its parents, for the
/// person the act is for and this machine, from one snapshot (SG-3).
pub fn settings_in_force(
    read: &ReadState,
    owner: &Name,
    chain: &ParentChain,
    person: Option<Id>,
) -> Result<SettingsInForce, Refusal> {
    let keys = &read.tables.keys;
    let at = ReadAt {
        chain: chain.clone(),
        person,
        machine: Some(read.machine),
        item: None,
        row: None,
    };
    let what = kept_name(format!("gate.settings/{owner}").as_bytes(), &at);
    kept_setting(read, &what, |now| {
        let mut out = SettingsInForce::new();
        for decl in keys
            .iter()
            .filter(|d| keys.owner_of(&d.name) == Some(owner))
        {
            out.insert(
                decl.name.clone(),
                value_in_force(now, keys, &decl.name, &at)?.value,
            );
        }
        Ok(out)
    })
}

/// Need G80, the read of the contract (`core_pack_api::CoreCalls::setting_at_row`): the value in force of `key`, a
/// key the pack `owner` declared, at the row `row` of the kind `kind` (`person: None`) or one person's value there,
/// read through the view the Gate made for the act. `view.get` narrows: a row the act's view does not give reads
/// as a row that is not there. A value at a pack's row has no making and is never signed, so Setting is handed
/// none. It can NOT read a key of another pack, nor a row of a kind the key does not name, nor ANOTHER person's own
/// value: for `person: Some`, `fits` is asked of the row and the slot, and the caller hands Setting's one rule
/// (`core_setting::slot_fits`) with the act's actor and the one it is for, as the core's verb `setting.read_at_row` does.
#[allow(clippy::too_many_arguments)]
pub fn setting_at_row(
    view: &NarrowedView,
    machine: Id,
    owner: &Name,
    key: &Name,
    kind: &Name,
    row: &RowKey,
    person: Option<Id>,
    fits: &dyn Fn(&core_setting::RowPlace, &core_setting::SettingPlace) -> Result<(), Refusal>,
) -> Result<Value, Refusal> {
    let keys = &view.tables().keys;
    if keys.owner_of(key) != Some(owner) {
        return Err(Refusal::new(
            core_setting::words::UNKNOWN_KEY,
            format!("the pack {owner} declares no setting key {key}"),
        ));
    }
    let held = view.get(row);
    let (row_place, slot) =
        core_setting::slot_at_row(keys, key, kind, row, held.as_ref(), None, person)?;
    if person.is_some() {
        fits(&row_place, &slot)?;
    }
    let place = *row_place.place();
    let chain = match place.project {
        Axis::One(project) => core_project::parent_chain(&view.whole(), ProjectId(project))?,
        Axis::Whole => ParentChain::alone(place),
    };
    let at = ReadAt {
        chain,
        person,
        machine: Some(machine),
        item: None,
        row: Some(row_place),
    };
    Ok(value_in_force(&view.whole(), keys, key, &at)?.value)
}

// ---------------------------------------------------------------------------------------------
// (f) Scope: what a reader may see at this moment
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct RoomSights {
    unnarrowed: Vec<Sight>,
    narrowed: Vec<(Sight, Vec<Place>)>,
}

/// The sights the rooms give `holder`: a scan of every room and private-thread row so enclosing
/// rooms exclude strictly narrower child rooms and private threads, kept beside the store by the
/// holder until either rooms or threads change (`View::kept_from`; row
/// m3-hook-reads-flat-with-the-companies: every act read every room of the vault again, so a
/// seat's reads grew with each seat attached anywhere).
fn room_sights_of(read: &ReadState, holder: &Id) -> RoomSights {
    let house_place = crate::folded::house_room_place();
    let is_house_agent =
        crate::folded::is_house_room_agent(&house_place, *holder, &read.folded.people);
    let what = [
        b"gate.scope.room_sights.v2/".as_slice(),
        &holder.to_stored(),
        &[u8::from(is_house_agent)],
    ]
    .concat();
    let tables = [core_scope::TABLE_ROOM, core_scope::TABLE_THREAD];
    if let Some(kept) = read
        .snapshot
        .kept_from(&what, &tables)
        .and_then(|bytes| postcard::from_bytes::<RoomSights>(&bytes).ok())
    {
        return kept;
    }
    let rooms: Vec<RoomRoster> = read
        .snapshot
        .scan(&core_scope::TABLE_ROOM, b"")
        .into_iter()
        .filter_map(|(_, row)| RoomRoster::from_bytes(&row.body).ok())
        .collect();
    let mut shielding_by_world: BTreeMap<Id, BTreeSet<Place>> = BTreeMap::new();
    for room in &rooms {
        let place = *room.place();
        shielding_by_world
            .entry(place.world)
            .or_default()
            .insert(place);
    }
    for (_, row) in read.snapshot.scan(&core_scope::TABLE_THREAD, b"") {
        if let Ok(thread) = PrivateThread::from_bytes(&row.body) {
            let place = *thread.place();
            shielding_by_world
                .entry(place.world)
                .or_default()
                .insert(place);
        }
    }
    let mut out = RoomSights {
        unnarrowed: Vec::new(),
        narrowed: Vec::new(),
    };
    for room in &rooms {
        let room_sights =
            room.sights_of_with_implicit(holder, is_house_agent && *room.place() == house_place);
        if room_sights.is_empty() {
            continue;
        }
        let room_place = *room.place();
        let mut excluded: Vec<Place> = shielding_by_world
            .get(&room_place.world)
            .into_iter()
            .flatten()
            .copied()
            .filter(|p| *p != room_place && p.is_inside(&room_place))
            .collect();
        if excluded.len() > 1 {
            let all = excluded.clone();
            excluded.retain(|p| !all.iter().any(|wider| wider != p && p.is_inside(wider)));
        }
        if excluded.is_empty() {
            out.unnarrowed.extend(room_sights);
        } else {
            for sight in room_sights {
                out.narrowed.push((sight, excluded.clone()));
            }
        }
    }
    if let Ok(bytes) = postcard::to_allocvec(&out) {
        read.snapshot.keep_from(&what, &tables, &bytes);
    }
    out
}

/// The scope value of `holder` at the read state's authority moment (step 2, 4.1): from the
/// reaches of its Grants that give the read power, the rooms and private threads it is in, the
/// projects it sits in. An Owner sees everything (ILDF2 P1), the sealed band included: "a sealed row is sealed from
/// everyone else, and the Owner opens it". A holder who is no Owner with the read power over the whole vault sees every
/// world below the sealed band. Everyone but an Owner gets the value from Scope's one rule (`reader_scope`).
///
/// Its cost: the holder's Grants and the narrowings of their possible sponsors
/// (one judgement per reach and per overlapping narrowing); the room sights;
/// the holder's private threads and all threads sharing their places; the links
/// of projects in force and one roster per project.
// TRIAL[gate-g3-10]: a Grant carries no clearance (band) for its reader, so a sight made from a Grant or a project seat sits at the highest band, as Scope's own room and thread sights do (level::RESTRICTED).
fn limit_removes_read(kind: &core_grant::LimitKind) -> bool {
    match kind {
        core_grant::LimitKind::Deny => true,
        core_grant::LimitKind::Restrict { removes } => removes.contains(&powers::READ),
    }
}

fn reaches_overlap(read: &ReadState, a: &Reach, b: &Reach) -> bool {
    match (a, b) {
        (Reach::At(pa), Reach::At(pb)) => {
            pa.stricter(pb).is_some()
                || parent_chain_of(read, pa)
                    .is_ok_and(|c| core_scope::ancestry::meet_along(pa, pb, &c).is_some())
                || parent_chain_of(read, pb)
                    .is_ok_and(|c| core_scope::ancestry::meet_along(pb, pa, &c).is_some())
        }
        _ => true,
    }
}

fn read_suppressed_below_reach(
    read: &ReadState,
    grant: &core_grant::GrantPart,
    holder: &Holder,
    reach: &Reach,
    holder_is_owner: bool,
    at: Moment,
) -> bool {
    if grant.limits(*holder).any(|l| {
        l.active(at)
            && (l.owner_basis || !holder_is_owner)
            && limit_removes_read(&l.limit.kind)
            && reaches_overlap(read, &l.limit.reach, reach)
    }) {
        return true;
    }
    if !holder_is_owner {
        for circle in grant.circles() {
            if !circle.restrictions.contains(&powers::READ)
                || !reaches_overlap(read, &circle.reach, reach)
            {
                continue;
            }
            let eff = grant.effective(*holder, circle.id, at);
            if eff
                .bindings
                .iter()
                .any(|(_, state)| *state != core_grant::BindingState::Ended)
            {
                return true;
            }
        }
    }
    false
}

fn active_pack_row(read: &ReadState, holder: &Holder) -> Option<(Row, core_pack::CatalogueRow)> {
    if holder.kind != HolderKind::Pack {
        return None;
    }
    let pack_name = read
        .tables
        .pins
        .iter()
        .map(|p| &p.name)
        .chain(read.tables.verbs.iter().map(|d| &d.owner))
        .chain(
            read.tables
                .kinds
                .iter()
                .filter_map(|k| read.tables.kinds.owner_of(&k.name)),
        )
        .find(|owner| pack_holder(owner) == *holder);
    let (store_row, row) = match pack_name {
        Some(name) => core_pack::read_row(&read.snapshot, name).ok().flatten()?,
        None => {
            let (rows, _) = core_pack::catalogue::read_catalogue(&read.snapshot);
            let cat = rows
                .into_iter()
                .find(|cat| pack_holder(cat.name()) == *holder)?;
            if cat.state != core_pack::catalogue::PackState::Active {
                return None;
            }
            core_pack::read_row(&read.snapshot, cat.name())
                .ok()
                .flatten()?
        }
    };
    (row.state == core_pack::catalogue::PackState::Active).then_some((store_row, row))
}

fn destination_holder(read: &ReadState, id: Id) -> Holder {
    let person = PersonId(id);
    if read.folded.people.standing(&person).is_some() {
        return Holder::person(person);
    }
    let pack = Holder {
        kind: HolderKind::Pack,
        id,
    };
    if active_pack_row(read, &pack).is_some() {
        return pack;
    }
    Holder::person(person)
}

fn mix_subject_holder_epoch(
    read: &ReadState,
    subj: Id,
    holder: Holder,
    membership_bytes: &mut Vec<u8>,
    grant_bytes: &mut Vec<u8>,
) {
    let kind_tag = match holder.kind {
        HolderKind::Person => 0u8,
        HolderKind::Pack => 1u8,
        HolderKind::Machine => 2u8,
    };
    let subj_bytes = subj.to_stored();
    membership_bytes.extend_from_slice(&subj_bytes);
    membership_bytes.push(kind_tag);
    grant_bytes.extend_from_slice(&subj_bytes);
    grant_bytes.push(kind_tag);
    if holder.kind == HolderKind::Pack
        && let Some((store_row, cat)) = active_pack_row(read, &holder)
    {
        let state_tag = match cat.state {
            core_pack::catalogue::PackState::Absent => 0u8,
            core_pack::catalogue::PackState::Candidate => 1u8,
            core_pack::catalogue::PackState::RefusedCandidate => 2u8,
            core_pack::catalogue::PackState::Active => 3u8,
            core_pack::catalogue::PackState::Off => 4u8,
            core_pack::catalogue::PackState::Removed => 5u8,
        };
        let row_ver = store_row.version().to_stored();
        let pin = cat.pin_in_force();
        for out in [membership_bytes, grant_bytes] {
            out.push(state_tag);
            out.extend_from_slice(&row_ver);
            match &pin {
                Some(pin) => {
                    out.push(1u8);
                    out.extend_from_slice(&pin.version.major.to_le_bytes());
                    out.extend_from_slice(&pin.version.minor.to_le_bytes());
                    out.extend_from_slice(&pin.version.patch.to_le_bytes());
                    out.extend_from_slice(&pin.hash.0);
                }
                None => out.push(0u8),
            }
        }
    }
}

fn pack_grant_counts_for_scope(read: &ReadState, holder: &Holder, grant_id: Id) -> bool {
    if holder.kind != HolderKind::Pack {
        return true;
    }
    active_pack_row(read, holder).is_some_and(|(_, row)| core_pack::grant_counts(&row, grant_id))
}

/// A sight is positive only. Keep the exceptions of a narrowed Grant on the
/// reader, separate from every other Grant or membership that gives sight.
pub fn scope_of(read: &ReadState, holder: &Holder, role_table: &Value) -> Reader {
    let at = read.times.authority;
    let grant: &core_grant::GrantPart = &read.folded.grant;
    let people: &core_people::PeoplePart = &read.folded.people;
    if let Some(p) = holder.as_person()
        && !people.is_in(&p)
    {
        return Reader::Value(ScopeValue::nothing(holder.id, at));
    }
    if core_grant::judge::suppressed_at(
        grant,
        *holder,
        &powers::READ,
        &Reach::Vault,
        &ParentChain::default(),
        at,
        None,
    ) {
        return Reader::Value(ScopeValue::nothing(holder.id, at));
    }
    let holder_is_owner = holder
        .as_person()
        .is_some_and(|p| is_owner(p, grant, people));
    if holder_is_owner
        && !grant
            .limits(*holder)
            .any(|l| l.owner_basis && l.active(at) && limit_removes_read(&l.limit.kind))
    {
        return Reader::Everything {
            reader: holder.id,
            at,
        };
    }
    let standing = grant.standing_of(holder);
    let candidates = if standing.is_empty() {
        BTreeSet::new()
    } else {
        read_narrowings(grant, &standing)
    };
    let max_hops_projects = if standing.is_empty() {
        Vec::new()
    } else {
        max_hops_override_projects(read)
    };
    let mut table = None;
    let mut grants_by_hops: BTreeMap<usize, core_grant::GrantPart> = BTreeMap::new();
    let mut sights = Vec::new();
    let mut narrowed_grants = Vec::new();
    let mut project_links: Option<core_project::graph::Links> = None;
    for g in standing {
        if !pack_grant_counts_for_scope(read, holder, g.id.0) {
            continue;
        }
        let chain = match g.reach {
            Reach::Vault => ParentChain::default(),
            Reach::At(place) => match parent_chain_of(read, &place) {
                Ok(c) => c,
                Err(_) => continue,
            },
        };
        // Judge this Grant, not just this holder. A second, write-only Grant
        // at the same place must not turn a narrowed read into a whole sight.
        let table = table.get_or_insert_with(|| core_grant::RoleTable::read(role_table));
        let mut judge = |reach: &Reach, parents: &ParentChain| {
            let effective_grant = grant_with_max_hops_cached(read, parents, &mut grants_by_hops);
            judge_under_with_effective_grant(
                read,
                g.id,
                holder,
                &powers::READ,
                reach,
                effective_grant,
                table.as_ref(),
                parents,
            )
            .is_yes()
        };
        if !judge(&g.reach, &chain) {
            continue;
        }
        if (grant_chain_may_pause(read, g)
            && pause_after(read, &chain)
                .ok()
                .is_none_or(|after| grant_chain_not_paused(read, g, &after).is_err()))
            || read_suppressed_below_reach(read, grant, holder, &g.reach, holder_is_owner, at)
        {
            continue;
        }
        let (narrowing_excluded, ancestry_suppressed) = if candidates.is_empty() {
            (Vec::new(), false)
        } else {
            let links =
                project_links.get_or_insert_with(|| core_project::read::links(&read.snapshot));
            excluded_places(read, g.reach, &candidates, links, &mut judge)
        };
        if ancestry_suppressed {
            continue;
        }
        let max_hops_excluded = if max_hops_projects.is_empty() {
            Vec::new()
        } else {
            let links =
                project_links.get_or_insert_with(|| core_project::read::links(&read.snapshot));
            excluded_max_hops_places(g.reach, &max_hops_projects, links, &mut judge)
        };
        let mut excluded = narrowing_excluded.clone();
        excluded.extend(max_hops_excluded.iter().copied());
        if !excluded.is_empty() {
            if let Some(ng) = crate::view::NarrowedGrantSight::new(g.reach, excluded) {
                narrowed_grants.push(ng);
            }
            if max_hops_excluded.iter().any(|p| p.project == Axis::Whole) {
                let links =
                    project_links.get_or_insert_with(|| core_project::read::links(&read.snapshot));
                preserve_siblings_shadowed_by_whole_max_hops(
                    read,
                    grant,
                    g,
                    holder,
                    holder_is_owner,
                    at,
                    links,
                    &narrowing_excluded,
                    &max_hops_excluded,
                    &mut judge,
                    &mut sights,
                    &mut narrowed_grants,
                );
            }
            continue;
        }
        match g.reach {
            // TRIAL[gate-g3-28]: a holder who is no Owner with the read power over the whole vault (an Admin) is given every world below the sealed band, private threads included; what Owners and Admins see of a private thread (N22) is left to build in Scope.
            Reach::Vault => {
                return Reader::EveryWorld {
                    reader: holder.id,
                    at,
                };
            }
            Reach::At(place) => sights.push(Sight {
                place,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }),
        }
    }
    let room_sights = room_sights_of(read, &holder.id);
    sights.extend(room_sights.unnarrowed);
    let threads = private_threads(&read.snapshot, &holder.id);
    sights.extend(core_scope::thread::sights_of_every_thread(
        &threads, &holder.id,
    ));
    if let Some(person) = holder.as_person() {
        let links = project_links.unwrap_or_else(|| core_project::read::links(&read.snapshot));
        for project in links.keys() {
            let (Some(f), Some(roster)) = (
                core_project::read_in_force(&read.snapshot, *project),
                core_project::roster(&read.snapshot, *project),
            ) else {
                continue;
            };
            if let Some(m) = roster.member(&person.0) {
                sights.push(Sight {
                    place: f.place,
                    window: m.window,
                    floor: level::RESTRICTED,
                });
            }
        }
    }
    let sight_not_suppressed = |place: &Place| {
        let reach = Reach::At(*place);
        let Ok(chain) = parent_chain_of(read, place) else {
            return false;
        };
        !core_grant::judge::suppressed_at(grant, *holder, &powers::READ, &reach, &chain, at, None)
            && !read_suppressed_below_reach(read, grant, holder, &reach, holder_is_owner, at)
    };
    sights.retain(|sight| sight_not_suppressed(&sight.place));
    for (sight, excluded) in room_sights.narrowed {
        if sight_not_suppressed(&sight.place)
            && let Some(ng) =
                crate::view::NarrowedGrantSight::new_room_sight(sight.place, sight.window, excluded)
        {
            narrowed_grants.push(ng);
        }
    }
    let base = reader_scope(holder.id, at, ProvedReader::Sights(&sights));
    crate::view::NarrowedReader::into_reader(base, narrowed_grants)
}

/// Find places to ask Grant about, not a deny list. A Delegate follows its
/// parent and a Bound give may name a different Grant of its giver as sponsor.
/// Only `judge_under` knows which (if any) of those narrowings apply here.
fn read_narrowings<'a>(
    grants: &'a core_grant::GrantPart,
    standing: &[&'a core_grant::Grant],
) -> BTreeSet<Place> {
    let mut places = BTreeSet::new();
    let mut visited_givers = BTreeSet::new();
    let mut visited_grants = BTreeSet::new();
    let mut pending = standing.to_vec();
    while let Some(g) = pending.pop() {
        if !visited_grants.insert(g.id) {
            continue;
        }
        for narrowing in &g.narrowings {
            // Vault-wide removal already fails the judgement at the reach.
            if narrowing.removes.contains(&powers::READ)
                && let Reach::At(place) = narrowing.at
            {
                places.insert(place);
            }
        }
        if let Some(parent_id) = g.parent
            && let Some((parent, _)) = grants.grant(&parent_id)
        {
            pending.push(parent);
        }
        if let core_grant::Giver::Person(giver) = g.giver
            && visited_givers.insert(giver)
        {
            pending.extend(grants.standing_of(&Holder::person(giver)));
        }
    }
    places
}

fn excluded_places(
    read: &ReadState,
    reach: Reach,
    candidates: &BTreeSet<Place>,
    links: &core_project::graph::Links,
    mut judge: impl FnMut(&Reach, &ParentChain) -> bool,
) -> (Vec<Place>, bool) {
    let chain_for = |target: Place| match target.project {
        Axis::One(id) if links.contains_key(&ProjectId(id)) => {
            core_project::graph::chain_from_links(ProjectId(id), links).ok()
        }
        _ => Some(ParentChain::alone(target)),
    };
    let mut excluded = Vec::new();
    let mut ancestry_suppressed = false;
    for &place in candidates {
        let overlap = match reach {
            Reach::Vault => Some(place),
            Reach::At(outer) => outer.stricter(&place),
        };
        if let Some(target) = overlap {
            if chain_for(target).is_none_or(|chain| !judge(&Reach::At(target), &chain)) {
                excluded.push(target);
                expand_excluded_descendant_projects(links, &place, &mut excluded);
            }
            continue;
        }
        // Even when `place` sits outside `reach` (e.g. a narrowed parent project in another world),
        // a descendant project whose place overlaps `reach` inherits the narrowing along `links`.
        let mut descendants = Vec::new();
        expand_excluded_descendant_projects(links, &place, &mut descendants);
        let mut handled_via_descendant = false;
        for desc_place in descendants {
            let Some(target) = (match reach {
                Reach::Vault => Some(desc_place),
                Reach::At(outer) => outer.stricter(&desc_place),
            }) else {
                continue;
            };
            if chain_for(target).is_none_or(|chain| !judge(&Reach::At(target), &chain)) {
                excluded.push(target);
                handled_via_descendant = true;
            }
        }
        // Sub-project narrowing below a parent-project Grant (`meet_along` over the project parent
        // chain, where `outer.stricter(&place)` is `None` because both name distinct project IDs):
        // fail closed on `reach` when `judge` denies the overlap along the project parent chain.
        if !handled_via_descendant && let Reach::At(outer) = reach {
            let meet_target = parent_chain_of(read, &place)
                .ok()
                .and_then(|c| core_scope::ancestry::meet_along(&place, &outer, &c).map(|t| (t, c)))
                .or_else(|| {
                    parent_chain_of(read, &outer).ok().and_then(|c| {
                        core_scope::ancestry::meet_along(&outer, &place, &c).map(|t| (t, c))
                    })
                });
            if let Some((target, chain)) = meet_target
                && !judge(&Reach::At(target), &chain)
            {
                ancestry_suppressed = true;
            }
        }
    }
    (excluded, ancestry_suppressed)
}

fn project_candidate_places(pid: ProjectId, link: &core_project::graph::Link) -> [Place; 2] {
    let project_axis = Place {
        project: Axis::One(pid.0),
        ..Place::whole_world(link.place.world)
    };
    [link.place, project_axis]
}

fn dag_descendant_projects(
    root: ProjectId,
    children: &BTreeMap<ProjectId, Vec<ProjectId>>,
) -> Vec<ProjectId> {
    let mut visited = BTreeSet::from([root]);
    let mut stack = vec![root];
    let mut descendants = Vec::new();
    while let Some(cur) = stack.pop() {
        if let Some(kids) = children.get(&cur) {
            for &kid in kids {
                if visited.insert(kid) {
                    descendants.push(kid);
                    stack.push(kid);
                }
            }
        }
    }
    descendants
}

/// When an `Axis::Whole`-place project (such as `root_project` or a world-scoped project) is
/// excluded by `MAX_HOPS`, its `Axis::Whole` exclusion in `NarrowedGrantSight` also shadows
/// unrelated sibling projects in the same world because `Axis::One(sib).inside(&Axis::Whole)`.
/// Preserves every unrelated project in `links` that `g` still admits along that project's own
/// DAG chain and that is not blocked by Grant narrowings or its own/ancestor `MAX_HOPS` denial.
#[allow(clippy::too_many_arguments)]
fn preserve_siblings_shadowed_by_whole_max_hops(
    read: &ReadState,
    grant: &core_grant::GrantPart,
    g: &core_grant::Grant,
    holder: &Holder,
    holder_is_owner: bool,
    at: Moment,
    links: &core_project::graph::Links,
    narrowing_excluded: &[Place],
    max_hops_excluded: &[Place],
    judge: &mut impl FnMut(&Reach, &ParentChain) -> bool,
    sights: &mut Vec<Sight>,
    narrowed_grants: &mut Vec<crate::view::NarrowedGrantSight>,
) {
    let whole_max_hops: Vec<Place> = max_hops_excluded
        .iter()
        .copied()
        .filter(|p| p.project == Axis::Whole)
        .collect();
    let non_whole_max_hops: Vec<Place> = max_hops_excluded
        .iter()
        .copied()
        .filter(|p| p.project != Axis::Whole)
        .collect();
    let may_pause = grant_chain_may_pause(read, g);
    for (&other_pid, other_link) in links {
        let other_axis = Place {
            project: Axis::One(other_pid.0),
            ..Place::whole_world(other_link.place.world)
        };
        let Some(reach_target) = (match g.reach {
            Reach::Vault => Some(other_axis),
            Reach::At(outer) => outer.stricter(&other_axis),
        }) else {
            continue;
        };
        let mut shadowed_targets = Vec::new();
        for &w in &whole_max_hops {
            if let Some(target) = reach_target.stricter(&w)
                && !shadowed_targets.contains(&target)
            {
                shadowed_targets.push(target);
            }
        }
        if shadowed_targets.is_empty() {
            continue;
        }
        let Ok(other_chain) = project_chain_from_links(other_pid, links) else {
            continue;
        };
        for target in shadowed_targets {
            if narrowing_excluded.iter().any(|e| target.is_inside(e))
                || non_whole_max_hops.iter().any(|e| target.is_inside(e))
            {
                continue;
            }
            let target_reach = Reach::At(target);
            if !judge(&target_reach, &other_chain) {
                continue;
            }
            let paused = may_pause
                && pause_after(read, &other_chain)
                    .ok()
                    .is_none_or(|after| grant_chain_not_paused(read, g, &after).is_err());
            if paused
                || read_suppressed_below_reach(
                    read,
                    grant,
                    holder,
                    &target_reach,
                    holder_is_owner,
                    at,
                )
            {
                continue;
            }
            let mut sub_excluded: Vec<Place> = narrowing_excluded
                .iter()
                .chain(non_whole_max_hops.iter())
                .filter_map(|e| target.stricter(e))
                .filter(|sub| *sub != target)
                .collect();
            if !sub_excluded.is_empty() {
                sub_excluded.sort_unstable();
                sub_excluded.dedup();
                if let Some(sub_ng) =
                    crate::view::NarrowedGrantSight::new(target_reach, sub_excluded)
                {
                    narrowed_grants.push(sub_ng);
                }
            } else {
                sights.push(Sight {
                    place: target,
                    window: Window::ALWAYS,
                    floor: level::RESTRICTED,
                });
            }
        }
    }
}

/// Sub-places covered by `reach` where a stricter per-project `MAX_HOPS` override denies `judge`.
fn excluded_max_hops_places(
    reach: Reach,
    projects: &[ProjectId],
    links: &core_project::graph::Links,
    mut judge: impl FnMut(&Reach, &ParentChain) -> bool,
) -> Vec<Place> {
    let overlap_of = |cand: Place| match reach {
        Reach::Vault => Some(cand),
        Reach::At(outer) => outer.stricter(&cand),
    };
    let mut children: BTreeMap<ProjectId, Vec<ProjectId>> = BTreeMap::new();
    for (&pid, link) in links {
        for &parent in &link.parents {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut excluded = Vec::new();
    let mut check_project = |p: ProjectId, excluded: &mut Vec<Place>| {
        let Some(link) = links.get(&p) else {
            return;
        };
        let chain = project_chain_from_links(p, links).ok();
        let [link_place, axis_place] = project_candidate_places(p, link);
        let candidates: &[Place] = if link_place == axis_place {
            std::slice::from_ref(&link_place)
        } else {
            &[link_place, axis_place]
        };
        for &cand in candidates {
            let Some(target) = overlap_of(cand) else {
                continue;
            };
            if chain.as_ref().is_none_or(|c| !judge(&Reach::At(target), c)) {
                excluded.push(target);
            }
        }
    };
    for &pid in projects {
        if !links.contains_key(&pid) {
            continue;
        }
        check_project(pid, &mut excluded);
        for desc_pid in dag_descendant_projects(pid, &children) {
            check_project(desc_pid, &mut excluded);
        }
    }
    excluded.sort_unstable();
    excluded.dedup();
    excluded
}

/// Adds the `Place` of every project whose own place or ancestor project's place sits inside
/// `excl_place` (matching `core_grant::ReachRule::reaches` across the project DAG).
fn expand_excluded_descendant_projects(
    links: &core_project::graph::Links,
    excl_place: &Place,
    out: &mut Vec<Place>,
) {
    if links.is_empty() {
        return;
    }
    let mut children: BTreeMap<ProjectId, Vec<ProjectId>> = BTreeMap::new();
    let mut excluded_pids: BTreeSet<ProjectId> = BTreeSet::new();
    let mut queue: Vec<ProjectId> = Vec::new();
    for (&pid, link) in links {
        for &parent in &link.parents {
            children.entry(parent).or_default().push(pid);
        }
        if link.place.is_inside(excl_place) && excluded_pids.insert(pid) {
            queue.push(pid);
        }
    }
    while let Some(pid) = queue.pop() {
        if let Some(kids) = children.get(&pid) {
            for &kid in kids {
                if excluded_pids.insert(kid) {
                    if let Some(link) = links.get(&kid) {
                        out.push(link.place);
                    }
                    queue.push(kid);
                }
            }
        }
    }
}

/// A place gives a sight only through the meet of ALL its threads, even those `who` never joined.
/// Use the decoded places, not the row stamps, and restore scan order by the store's row keys.
fn indexed_threads(view: &dyn View, who: &Id) -> Option<Vec<(Vec<u8>, Row)>> {
    let mut places = BTreeSet::new();
    for (_, row) in view.indexed(&THREADS_BY_MEMBER, &who.to_stored())? {
        let thread = PrivateThread::from_bytes(&row.body).ok()?;
        places.insert(place_key(thread.place()));
    }
    if places.is_empty() {
        // No place encodes to the empty key. Still check that the second index is present.
        view.indexed(&THREADS_BY_PLACE, b"")?;
    }
    let mut rows = BTreeMap::new();
    for place in places {
        rows.extend(view.indexed(&THREADS_BY_PLACE, &place)?);
    }
    Some(rows.into_iter().collect())
}

fn private_threads(view: &dyn View, who: &Id) -> Vec<PrivateThread> {
    indexed_threads(view, who)
        .unwrap_or_else(|| view.scan(&core_scope::TABLE_THREAD, b""))
        .into_iter()
        .filter_map(|(_, row)| PrivateThread::from_bytes(&row.body).ok())
        .collect()
}

/// [`scope_of`] for a holder at one place, under the role table in force along that place's chain: the reader a
/// caller is when the Gate hands it something about an act at `place` (card T21, a receipt as its caller may see
/// it). `None`: the place's chain or its role table does not read, and the caller is shown nothing.
pub fn reader_at(read: &ReadState, holder: &Holder, place: &Place) -> Option<Reader> {
    let chain = parent_chain_of(read, place).ok()?;
    Some(scope_of(
        read,
        holder,
        &role_table_in_force(read, &chain).ok()?,
    ))
}

/// Need G22: the scope `holder` reads with NOW in an act at `place` with no other holder on the way, the value
/// `Judged::context` hands a body for such a call. What a person who armed a job is shown when it fires. `None`: the
/// place's chain or its role table does not read, and the holder is shown nothing.
pub fn scope_now(read: &ReadState, holder: &Holder, place: &Place) -> Option<ScopeValue> {
    Some(reader_at(read, holder, place)?.value_for_place_fail_closed(Some(&read.snapshot), place))
}

/// Need G22, the subject a person's arming of a job names (`schedule.arm`): true when the Memory entity of that id
/// (`memory.entity`, the id claims are stated under) stands and a reader of `scope` is shown it by Memory's rule for
/// one reader. ONE answer for an entity that does not stand and for one the reader may not see (another project's,
/// sealed, archived, deleted, erased). The Gate asks it with the armer's proved scope at the arming and with
/// [`scope_now`] at every firing. It can NOT tell its caller anything of the row but that yes.
pub fn subject_shown(view: &dyn core_rows::store::View, scope: &ScopeValue, subject: Id) -> bool {
    core_memory::read_row_by_one_reader(
        view,
        scope,
        &core_rows::store::RowKey::by_id(core_rows::memory::TABLE_ENTITY, subject),
    )
    .is_some()
}

/// Need G22: true while the Memory entity `subject` stands in the vault, whoever reads: false when it is absent,
/// deleted, or at any stage of an erase. A person's arming about a subject that no longer stands ends. It tells its
/// caller nothing of the row but that yes, and it judges no reader: what a person is shown is [`subject_shown`].
pub fn subject_stands(view: &dyn core_rows::store::View, subject: Id) -> bool {
    use core_memory::life::PresenceState as P;
    let key = core_rows::store::RowKey::by_id(core_rows::memory::TABLE_ENTITY, subject);
    matches!(
        core_memory::presence(view, &key),
        Some(P::Born | P::Shown | P::Archived | P::Sealed)
    )
}

/// The key of a Scope row the Gate writes (a room, a thread, a contact's scope): by the id.
pub(crate) fn scope_row_key(table: Name, id: Id) -> RowKey {
    RowKey::by_id(table, id)
}

/// What a contact may see: what is public, and the scope the owner gave it (Scope's rule).
pub(crate) fn contact_reader(read: &ReadState, contact: Id, public: &[Place]) -> Reader {
    let given = read
        .snapshot
        .get(&scope_row_key(core_scope::TABLE_CONTACT, contact))
        .and_then(|row| ContactScope::from_bytes(&row.body).ok());
    let at = read.times.authority;
    Reader::Value(reader_scope(
        contact,
        at,
        ProvedReader::Sights(&contact_scope_value(contact, given.as_ref(), at, public).sights),
    ))
}

// ---------------------------------------------------------------------------------------------
// (g) Scope: the audience and the route
// ---------------------------------------------------------------------------------------------

/// The audience of an act, bound before the body runs: the destination's roster, the contacts the
/// input names, each reader's scope, and the route of a call that leaves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Audience {
    pub destination: Roster,
    pub contacts: Vec<Id>,
    pub readers: Vec<Reader>,
    pub route: Option<Route>,
    /// Active members of the Gate-proved destination roster (never untrusted `input.audience`).
    pub proved_members: BTreeSet<Id>,
}

/// The rooms by the place their roster stands at (row m3-go-post-finds-its-room-by-key): a room's row is filed under
/// the place its roster decodes to ([`place_key`]) and a row that does not decode under none, so the rows filed under
/// a place are the rooms [`destination_roster`] takes there, in the key order a scan of the table gives them. The
/// store the Gate opens keeps it in memory beside the rooms (`core_store::WriteHandle::keep_index`); no row, stored
/// form or peer's copy carries it.
pub const ROOMS_BY_PLACE: RowIndex = RowIndex {
    name: Name::new("gate.rooms_by_place"),
    table: core_scope::TABLE_ROOM,
    keys: room_filed_at,
};

/// The private threads by the place their audience stands at, filed as [`ROOMS_BY_PLACE`] files the rooms.
pub const THREADS_BY_PLACE: RowIndex = RowIndex {
    name: Name::new("gate.threads_by_place"),
    table: core_scope::TABLE_THREAD,
    keys: thread_filed_at,
};

/// The threads that can give each person a sight. An ended window still shows past moments.
pub const THREADS_BY_MEMBER: RowIndex = RowIndex {
    name: Name::new("gate.threads_by_member"),
    table: core_scope::TABLE_THREAD,
    keys: thread_members,
};

fn thread_members(row: &Row) -> BTreeSet<Vec<u8>> {
    use core_scope::stricter::Meet;

    let Ok(thread) = PrivateThread::from_bytes(&row.body) else {
        return BTreeSet::new();
    };
    thread
        .log()
        .fold(&core_scope::log::NoRoles)
        .into_values()
        .filter(|member| {
            member
                .windows
                .iter()
                .any(|w| w.meet(&Window::ALWAYS).is_some())
        })
        .map(|member| member.who.to_stored().to_vec())
        .collect()
}

/// The key [`ROOMS_BY_PLACE`] and [`THREADS_BY_PLACE`] file a place under: its encoded form, one key a place.
fn place_key(place: &Place) -> Vec<u8> {
    postcard::to_allocvec(place).expect("a place encodes: every field is plain data")
}

fn room_filed_at(row: &Row) -> BTreeSet<Vec<u8>> {
    RoomRoster::from_bytes(&row.body)
        .map(|room| place_key(room.place()))
        .into_iter()
        .collect()
}

fn thread_filed_at(row: &Row) -> BTreeSet<Vec<u8>> {
    PrivateThread::from_bytes(&row.body)
        .map(|thread| place_key(thread.place()))
        .into_iter()
        .collect()
}

/// The rows of `index`'s table that may stand at `place`: those `index` files there where `view` keeps it, else every
/// row of the table. Its caller keeps of them those at exactly `place`, so either gives it the same rows, in key order.
fn rows_filed_at(view: &dyn View, index: &RowIndex, place: &Place) -> Vec<(Vec<u8>, Row)> {
    view.indexed(index, &place_key(place))
        .unwrap_or_else(|| view.scan(&index.table, b""))
}

/// Every stored private-thread roster row that may stand at `place`, looked up through
/// [`THREADS_BY_PLACE`] where kept. Callers verify the decoded thread sits at exact `place`.
pub fn thread_rows_at_place(view: &dyn View, place: &Place) -> Vec<(Vec<u8>, Row)> {
    rows_filed_at(view, &THREADS_BY_PLACE, place)
}

/// Every ancestor place covering `place` (at most 8: each `Axis::One` either kept or widened to
/// `Axis::Whole`).
fn covering_places(place: &Place) -> Vec<Place> {
    use core_rows::scope::Axis;
    let facets: &[Axis] = match place.facet {
        Axis::Whole => &[Axis::Whole],
        Axis::One(id) => &[Axis::One(id), Axis::Whole],
    };
    let rels: &[Axis] = match place.relationship {
        Axis::Whole => &[Axis::Whole],
        Axis::One(id) => &[Axis::One(id), Axis::Whole],
    };
    let projs: &[Axis] = match place.project {
        Axis::Whole => &[Axis::Whole],
        Axis::One(id) => &[Axis::One(id), Axis::Whole],
    };
    let mut out = Vec::new();
    for &facet in facets {
        for &relationship in rels {
            for &project in projs {
                out.push(Place {
                    world: place.world,
                    facet,
                    relationship,
                    project,
                });
            }
        }
    }
    out
}

/// Every stored private-thread roster row whose place covers `place` (`place.is_inside(&row.place)`),
/// looked up through [`THREADS_BY_PLACE`] at the at-most-8 ancestor places so unrelated threads are
/// never scanned or recorded as served; falls back to scanning `scope.thread` when `view` keeps no
/// index.
pub fn covering_thread_rows(view: &dyn View, place: &Place) -> Vec<(Vec<u8>, Row)> {
    let mut found = BTreeMap::new();
    for ancestor in covering_places(place) {
        let Some(rows) = view.indexed(&THREADS_BY_PLACE, &place_key(&ancestor)) else {
            return view
                .scan(&core_scope::TABLE_THREAD, b"")
                .into_iter()
                .filter(|(_, row)| place.is_inside(&row.place))
                .collect();
        };
        for (key, row) in rows {
            if place.is_inside(&row.place) {
                found.entry(key).or_insert(row);
            }
        }
    }
    found.into_iter().collect()
}

/// Every stored room roster row whose place covers `place` (`place.is_inside(room.place())`),
/// looked up through [`ROOMS_BY_PLACE`] at the at-most-8 ancestor places so unrelated rooms are
/// never scanned or recorded as served; falls back to scanning `scope.room` when `view` keeps no
/// index.
pub fn covering_room_rows(view: &dyn View, place: &Place) -> Vec<(Vec<u8>, Row)> {
    let mut found = BTreeMap::new();
    for ancestor in covering_places(place) {
        let Some(rows) = view.indexed(&ROOMS_BY_PLACE, &place_key(&ancestor)) else {
            return view
                .scan(&core_scope::TABLE_ROOM, b"")
                .into_iter()
                .filter(|(_, row)| {
                    RoomRoster::from_bytes(&row.body)
                        .is_ok_and(|room| place.is_inside(room.place()))
                })
                .collect();
        };
        for (key, row) in rows {
            if RoomRoster::from_bytes(&row.body).is_ok_and(|room| place.is_inside(room.place())) {
                found.entry(key).or_insert(row);
            }
        }
    }
    found.into_iter().collect()
}

/// If `a` and `b` overlap or touch without a gap (or either is empty), returns their exact
/// set-theoretic union.
fn windows_union_if_contiguous(a: Window, b: Window) -> Option<Window> {
    let is_empty = |w: Window| matches!((w.from, w.until), (Some(f), Some(u)) if u <= f);
    if is_empty(a) || a.is_inside(&b) {
        return Some(b);
    }
    if is_empty(b) || b.is_inside(&a) {
        return Some(a);
    }
    let touches_or_overlaps = |first: Window, second: Window| {
        let start_ok = match (first.from, second.from) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(f1), Some(f2)) => f1 <= f2,
        };
        if !start_ok {
            return false;
        }
        match (first.until, second.from) {
            (None, _) | (_, None) => true,
            (Some(u1), Some(f2)) => f2 <= u1,
        }
    };
    if !(touches_or_overlaps(a, b) || touches_or_overlaps(b, a)) {
        return None;
    }
    let from = match (a.from, b.from) {
        (None, _) | (_, None) => None,
        (Some(fa), Some(fb)) => Some(fa.min(fb)),
    };
    let until = match (a.until, b.until) {
        (None, _) | (_, None) => None,
        (Some(ua), Some(ub)) => Some(ua.max(ub)),
    };
    Some(Window { from, until })
}

/// Merges `incoming` into `members` without letting an earlier inactive/ended window drop or
/// shadow an active or wider membership for the same person. Coalesces overlapping/touching
/// intervals so entries for one person stay pairwise disjoint (preventing duplicate active
/// readers) and orders any entry active at `at` first so `Roster::member(&who)` observes it.
fn merge_roster_member(members: &mut Vec<Member>, mut incoming: Member, at: Option<Moment>) {
    let mut first_pos: Option<usize> = None;
    let mut idx = 0;
    while idx < members.len() {
        if members[idx].who != incoming.who {
            idx += 1;
            continue;
        }
        if first_pos.is_none() {
            first_pos = Some(idx);
        }
        if let Some(merged) = windows_union_if_contiguous(members[idx].window, incoming.window) {
            let role = members[idx].role.clone().or(incoming.role);
            incoming = Member {
                who: incoming.who,
                window: merged,
                role,
            };
            members.remove(idx);
        } else {
            idx += 1;
        }
    }
    let prefer_first = match at {
        Some(now) => incoming.window.contains(now),
        None => incoming.window.until.is_none(),
    };
    let insert_at = match first_pos {
        Some(pos) if prefer_first || pos >= members.len() || members[pos].who != incoming.who => {
            pos
        }
        _ => members.len(),
    };
    members.insert(insert_at.min(members.len()), incoming);
}

/// The roster of the destination at `place`: a private thread, room, or project covering `place`,
/// from Scope's and Project's own rows; else an empty roster. They are found by the place's key
/// where `view` keeps [`THREADS_BY_PLACE`] and [`ROOMS_BY_PLACE`], and by a scan of each table
/// where it does not.
// TRIAL[gate-g3-12]: the frame of an input names no destination, only a place and people; the destination is found as the private thread or room whose place is the act's place. Where several private threads sit at that place, Scope's rule gives the roster of them all (`core_scope::thread::destination_at`).
fn destination_roster(view: &dyn View, place: &Place) -> Roster {
    destination_roster_with_people_at(view, place, None, None, None)
}

/// Live destination roster (covering private threads, rooms, and projects, including implicit
/// house agents and excluding removed people) at `place` on `read`.
pub fn destination_roster_for_read(read: &ReadState, place: &Place) -> Roster {
    destination_roster_with_people_at(
        &read.snapshot,
        place,
        Some(&read.folded.people),
        Some(&read.folded.grant),
        Some(read.times.authority),
    )
}

fn destination_roster_with_people(
    view: &dyn View,
    place: &Place,
    people: Option<&core_people::PeoplePart>,
) -> Roster {
    destination_roster_with_people_at(view, place, people, None, None)
}

fn destination_roster_with_people_at(
    view: &dyn View,
    place: &Place,
    people: Option<&core_people::PeoplePart>,
    grants: Option<&core_grant::GrantPart>,
    at: Option<Moment>,
) -> Roster {
    let threads: Vec<PrivateThread> = covering_thread_rows(view, place)
        .into_iter()
        .filter_map(|(_, row)| PrivateThread::from_bytes(&row.body).ok())
        .filter(|thread| place.is_inside(thread.place()))
        .collect();
    let mut combined: Option<Roster> = core_scope::thread::destination_at(&threads, place);
    for thread in &threads {
        let thread_roster = thread.roster();
        match combined.as_mut() {
            None => combined = Some(thread_roster),
            Some(existing) => {
                for member in thread_roster.members {
                    merge_roster_member(&mut existing.members, member, at);
                }
            }
        }
    }
    let rooms: Vec<RoomRoster> = covering_room_rows(view, place)
        .into_iter()
        .filter_map(|(_, row)| RoomRoster::from_bytes(&row.body).ok())
        .filter(|room| place.is_inside(room.place()))
        .collect();
    for room in &rooms {
        let shielded = threads
            .iter()
            .any(|t| t.place() != room.place() && t.place().is_inside(room.place()))
            || rooms.iter().any(|inner| {
                inner.place() != room.place() && inner.place().is_inside(room.place())
            });
        if shielded {
            continue;
        }
        let implicit = people
            .map(|p| crate::folded::house_room_agents(room.place(), p))
            .unwrap_or_default();
        let room_roster = room.roster_with_implicit(&implicit);
        match combined.as_mut() {
            None => combined = Some(room_roster),
            Some(existing) => {
                for member in room_roster.members {
                    merge_roster_member(&mut existing.members, member, at);
                }
            }
        }
    }
    let root_project = core_project::read::root_project(view);
    for (project, link) in core_project::read::links(view) {
        if !place.is_inside(&link.place) {
            continue;
        }
        let is_root = Some(project) == root_project;
        if is_root && (people.is_none() || grants.is_none()) {
            // Fail closed: never leak an Owner seat from `root_project` when Owner standing
            // cannot be verified from both `grants` and `people`.
            continue;
        }
        let Some(proj_roster) = core_project::roster(view, project) else {
            continue;
        };
        for m in proj_roster.members {
            if is_root
                && let (Some(g), Some(p)) = (grants, people)
                && is_owner(PersonId(m.who), g, p)
            {
                // Unconditionally exclude Owner-role seats from `root_project` everywhere
                // (including at `vault_place()` itself) so the root anchor never manufactures
                // proved Owner presence (`OwnerPresentTierB`).
                continue;
            }
            let target = combined.get_or_insert_with(|| nobody_at(place));
            merge_roster_member(&mut target.members, m, at);
        }
    }
    let mut roster = combined.unwrap_or_else(|| nobody_at(place));
    if let Some(people) = people {
        roster
            .members
            .retain(|m| people.standing(&PersonId(m.who)) != Some(core_people::Standing::Out));
    }
    roster
}

/// An empty roster for a destination that is no room and no private thread.
fn nobody_at(place: &Place) -> Roster {
    let encoded = postcard::to_allocvec(place).expect("a place encodes: every field is plain data");
    Roster {
        of: Id::of(PURPOSE_DESTINATION, &[&encoded]),
        members: Vec::new(),
    }
}

/// Binds the audience before the body runs, so that the view can be narrowed to it (DESIGN.md
/// 3.11: "worked out by the core from the destination's own roster, never from a list the caller
/// hands in"). The people the input names are added to the destination's members: a reader more
/// only narrows, so the caller's list can never widen what is shown.
// TRIAL[gate-g3-13]: the audience rule judges rows shown, and the rows are known only after the body ran; step 2's order puts Scope before the body, so the readers are bound here and the rows are judged by `Audience::bind` at the commit.
pub fn audience_and_route(
    read: &ReadState,
    verb: &VerbDecl,
    input: &InputRead,
    role_table: &Value,
    route: Option<&Route>,
    public: &[Place],
) -> Result<Audience, Refusal> {
    let route = if leaves_store(&read.tables, verb) {
        route.cloned()
    } else {
        None
    };
    if verb.shows_to == ShownTo::Caller {
        return Ok(Audience {
            destination: nobody_at(&input.place),
            contacts: Vec::new(),
            readers: Vec::new(),
            route,
            proved_members: BTreeSet::new(),
        });
    }
    let now = read.times.authority;
    let mut destination = destination_roster_with_people_at(
        &read.snapshot,
        &input.place,
        Some(&read.folded.people),
        Some(&read.folded.grant),
        Some(now),
    );
    let proved_members: BTreeSet<Id> = destination
        .members
        .iter()
        .filter(|m| m.window.contains(now))
        .map(|m| m.who)
        .collect();
    let mut contacts = Vec::new();
    for named in &input.audience {
        match named {
            Named::Person(who) => {
                merge_roster_member(
                    &mut destination.members,
                    Member {
                        who: *who,
                        window: Window::ALWAYS,
                        role: None,
                    },
                    Some(now),
                );
            }
            Named::Contact(c) => contacts.push(*c),
        }
    }
    let mut audience = Audience {
        destination,
        contacts,
        readers: Vec::new(),
        route,
        proved_members,
    };
    audience.readers = readers_of(read, &audience.named(now), role_table, public);
    Ok(audience)
}

/// The reader each of `named` is on `read`: a person's scope, a contact's given scope. An audience kept as ids (an
/// inner act's origin keeps its outer act's, `types::Origin::Nested`) is made into readers again here at each judgement.
pub fn readers_of(
    read: &ReadState,
    named: &[Named],
    role_table: &Value,
    public: &[Place],
) -> Vec<Reader> {
    let reader = |named: &Named| match named {
        Named::Person(who) => scope_of(read, &destination_holder(read, *who), role_table),
        Named::Contact(contact) => contact_reader(read, *contact, public),
    };
    named.iter().map(reader).collect()
}

impl Audience {
    /// Who the readers are made for, as ids: the destination's members inside their window at `now`, then the contacts.
    pub fn named(&self, now: Moment) -> Vec<Named> {
        let members = self
            .destination
            .members
            .iter()
            .filter(|m| m.window.contains(now))
            .map(|m| Named::Person(m.who));
        members
            .chain(self.contacts.iter().map(|c| Named::Contact(*c)))
            .collect()
    }

    fn active_reader_ids(&self, at: Moment) -> BTreeSet<Id> {
        self.destination
            .members
            .iter()
            .filter(|m| m.window.contains(at))
            .map(|m| m.who)
            .chain(self.contacts.iter().copied())
            .collect()
    }

    fn clamp_for_shown(
        &self,
        shown: &[Shown],
        at: Moment,
        profile: core_scope::disclosure::DisclosureProfile,
    ) -> core_scope::disclosure::Clamp {
        use core_scope::disclosure::{Clamp, DisclosureProfile, PresentReader, ReaderClass};
        let worlds: BTreeSet<Id> = shown.iter().map(|s| s.place.world).collect();
        let worlds_scope = ScopeValue {
            reader: self.destination.of,
            at,
            sights: worlds
                .iter()
                .map(|w| Sight {
                    place: Place::whole_world(*w),
                    window: Window::ALWAYS,
                    floor: level::SEALED,
                })
                .collect(),
        };
        let row_checks: Vec<(Place, Moment, u8)> = shown
            .iter()
            .map(|s| (s.place, s.written, s.level))
            .collect();
        let active_ids = self.active_reader_ids(at);
        let owner_present = active_ids.iter().any(|reader_id| {
            self.proved_members.contains(reader_id)
                && matches!(
                    self.readers.iter().find(|r| r.id() == *reader_id),
                    Some(Reader::Everything { .. })
                )
        });
        let owner_tier_b = profile == DisclosureProfile::OwnerPresentTierB && owner_present;
        let tier_a_checks: Vec<(Place, Moment, u8)> = if owner_tier_b {
            shown
                .iter()
                .filter(|s| s.level >= level::RESTRICTED)
                .map(|s| (s.place, s.written, s.level))
                .collect()
        } else {
            Vec::new()
        };
        let present: Vec<PresentReader> = active_ids
            .into_iter()
            .map(|reader_id| {
                let found = self.readers.iter().find(|r| r.id() == reader_id);
                let is_owner = self.proved_members.contains(&reader_id)
                    && matches!(found, Some(Reader::Everything { .. }));
                let checks = if owner_tier_b && !is_owner {
                    &tier_a_checks
                } else {
                    &row_checks
                };
                let scope = found
                    .map(|r| r.scope_for_shown_checks(None, &worlds, checks, true))
                    .unwrap_or_else(|| ScopeValue::nothing(reader_id, at));
                PresentReader {
                    scope,
                    class: ReaderClass::Present,
                    is_owner,
                }
            })
            .collect();
        Clamp::for_present_readers(&worlds_scope, &present, profile)
    }

    fn bind_rows_with_profile(
        &self,
        shown: &[Shown],
        at: Moment,
        profile: core_scope::disclosure::DisclosureProfile,
    ) -> Result<AudienceBound, Refusal> {
        use core_scope::disclosure::{DisclosureProfile, DisclosureSurface, Tier};
        let worlds: BTreeSet<Id> = shown.iter().map(|s| s.place.world).collect();
        let clamp = self.clamp_for_shown(shown, at, profile);
        let row_checks: Vec<(Place, Moment, u8)> = shown
            .iter()
            .map(|s| (s.place, s.written, s.level))
            .collect();
        let checks: Vec<(Tier, Place, Moment, u8)> = shown
            .iter()
            .map(|row| {
                let tier = if row.level >= level::RESTRICTED {
                    Tier::A
                } else {
                    Tier::B
                };
                (tier, row.place, row.written, row.level)
            })
            .collect();
        match profile {
            DisclosureProfile::MeetAllReaders => {
                let values: Vec<ScopeValue> = self
                    .readers
                    .iter()
                    .map(|r| r.scope_for_shown_checks(None, &worlds, &row_checks, true))
                    .collect();
                let bound = judge_audience(shown, &self.destination, &self.contacts, &values, at)
                    .map_err(Refusal::from)?;
                if !checks.is_empty()
                    && !clamp
                        .admits_derived(DisclosureSurface::DerivedResult, &checks)
                        .admitted
                {
                    return Err(Refusal::new(
                        core_scope::words::AUDIENCE_WIDER,
                        format!(
                            "audience {} refused by central disclosure clamp under {}",
                            self.destination.of,
                            profile.as_str()
                        ),
                    ));
                }
                Ok(bound)
            }
            DisclosureProfile::OwnerPresentTierB => {
                if !checks.is_empty()
                    && !clamp
                        .admits_derived(DisclosureSurface::DerivedResult, &checks)
                        .admitted
                {
                    return Err(Refusal::new(
                        core_scope::words::AUDIENCE_WIDER,
                        format!(
                            "audience {} refused by central disclosure clamp under {}",
                            self.destination.of,
                            profile.as_str()
                        ),
                    ));
                }
                let readers: Vec<Id> = self.active_reader_ids(at).into_iter().collect();
                let rows: BTreeSet<Id> = shown.iter().map(|r| r.row).collect();
                Ok(AudienceBound {
                    destination: self.destination.of,
                    at,
                    readers,
                    rows: rows.into_iter().collect(),
                })
            }
        }
    }

    /// After the body: the route check (every row and source may travel), then Scope's audience
    /// rule and central disclosure clamp under `profile` over what the view served (R5, A18).
    pub fn bind_with_profile(
        &self,
        shown: &[Shown],
        at: Moment,
        profile: core_scope::disclosure::DisclosureProfile,
    ) -> Result<AudienceBound, Refusal> {
        if let Some(route) = &self.route {
            route.check_all(shown)?;
        }
        self.bind_rows_with_profile(shown, at, profile)
    }

    /// [`Self::bind_with_profile`] reading live `scope.disclosure_profile` from `read`.
    pub fn bind_with_read(
        &self,
        read: &ReadState,
        shown: &[Shown],
        at: Moment,
    ) -> Result<AudienceBound, Refusal> {
        self.bind_with_profile(shown, at, disclosure_profile_in_force(read))
    }

    /// After the body: the route check (every row and source may travel), then Scope's audience
    /// rule and central disclosure clamp under the governed seed default (`MeetAllReaders`) over
    /// what the view served (R5, A18).
    pub fn bind(&self, shown: &[Shown], at: Moment) -> Result<AudienceBound, Refusal> {
        self.bind_with_profile(
            shown,
            at,
            core_scope::disclosure::DisclosureProfile::MeetAllReaders,
        )
    }

    /// [`Self::bind_with_profile`] over what the view proved of its sources (`NarrowedView::sources`).
    pub fn bind_sources_with_profile(
        &self,
        sources: &Sources,
        at: Moment,
        profile: core_scope::disclosure::DisclosureProfile,
    ) -> Result<AudienceBound, Refusal> {
        match sources {
            Sources::Proved(sources) => {
                let shown: Vec<Shown> = sources.iter().map(|source| source.shown).collect();
                self.bind_with_profile(&shown, at, profile)
            }
            Sources::Unproved => Err(Refusal::new(
                words::SOURCE_UNPROVED,
                "a row that was served, or a source of its words, cannot be found; it is shown to nobody",
            )),
        }
    }

    /// [`Self::bind_sources_with_profile`] reading live `scope.disclosure_profile` from `read`.
    pub fn bind_sources_with_read(
        &self,
        read: &ReadState,
        sources: &Sources,
        at: Moment,
    ) -> Result<AudienceBound, Refusal> {
        self.bind_sources_with_profile(sources, at, disclosure_profile_in_force(read))
    }

    /// [`Self::bind`] over what the view proved of its sources (`NarrowedView::sources`). An answer with an unproved
    /// source is bound for nobody, before any band or place is compared: the Owner's scope does not admit it either.
    pub fn bind_sources(&self, sources: &Sources, at: Moment) -> Result<AudienceBound, Refusal> {
        self.bind_sources_with_profile(
            sources,
            at,
            core_scope::disclosure::DisclosureProfile::MeetAllReaders,
        )
    }

    /// After a model call whose route carried a Gate-projected subset of what the view served:
    /// requires both `served` and `carried` to be proved, a route bound on this audience, and
    /// `carried` to be a nonempty exact subset of `served` (same id, place, written moment, band
    /// and address). [`Route::check_all`] admits `carried`, while Scope's audience rule and the
    /// central disclosure clamp under `profile` judge every row in `served` (R5, A18).
    pub fn bind_model_with_profile(
        &self,
        served: &Sources,
        carried: &Sources,
        at: Moment,
        profile: core_scope::disclosure::DisclosureProfile,
    ) -> Result<AudienceBound, Refusal> {
        let (Sources::Proved(served), Sources::Proved(carried)) = (served, carried) else {
            return refuse(
                words::SOURCE_UNPROVED,
                "a served or carried source cannot be found; it is shown to nobody",
            );
        };
        let Some(route) = &self.route else {
            return refuse(
                crate::words::ROUTE_REFUSED,
                "a model call requires a bound route",
            );
        };
        if carried.is_empty() {
            return refuse(
                crate::words::ROUTE_REFUSED,
                "a model call must carry at least one proved served source",
            );
        }
        if !is_exact_source_subset(served, carried) {
            return refuse(
                words::SOURCE_UNPROVED,
                "a carried source does not match any proved served source",
            );
        }
        let carried_shown: Vec<Shown> = carried.iter().map(|source| source.shown).collect();
        route.check_all(&carried_shown)?;
        let served_shown: Vec<Shown> = served.iter().map(|source| source.shown).collect();
        self.bind_rows_with_profile(&served_shown, at, profile)
    }

    /// [`Self::bind_model_with_profile`] reading live `scope.disclosure_profile` from `read`.
    pub fn bind_model_with_read(
        &self,
        read: &ReadState,
        served: &Sources,
        carried: &Sources,
        at: Moment,
    ) -> Result<AudienceBound, Refusal> {
        self.bind_model_with_profile(served, carried, at, disclosure_profile_in_force(read))
    }

    /// [`Self::bind_model_with_profile`] under the governed seed default (`MeetAllReaders`).
    pub fn bind_model(
        &self,
        served: &Sources,
        carried: &Sources,
        at: Moment,
    ) -> Result<AudienceBound, Refusal> {
        self.bind_model_with_profile(
            served,
            carried,
            at,
            core_scope::disclosure::DisclosureProfile::MeetAllReaders,
        )
    }
}

fn is_exact_source_subset(served: &[Source], carried: &[Source]) -> bool {
    let mut by_row: BTreeMap<Id, Vec<&Source>> = BTreeMap::new();
    for source in served {
        by_row.entry(source.shown.row).or_default().push(source);
    }
    carried.iter().all(|source| {
        by_row
            .get(&source.shown.row)
            .is_some_and(|known| known.contains(&source))
    })
}

// ---------------------------------------------------------------------------------------------
// (h) Check-in: does it wait
// ---------------------------------------------------------------------------------------------

/// The act and the actor as Check-in takes them, and the id of the held act the Gate would keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitFacts {
    pub act: Act,
    pub actor: core_checkin::Actor,
    pub held: HeldId,
    /// The guards THIS call is covered for by a Grant of the Owner's that the door proved (card T10: "a Grant of the
    /// Owner's that names it covers another actor"): a change of a risky Setting under the Owner's Grant that names
    /// the key ([`may_change_key`]) reaches that key's own guard, and the Grant is the standing yes. Beside these,
    /// [`guards_in_force`] reads the Grants that name a guard by its switch's key.
    pub granted: BTreeSet<GuardedEffect>,
    /// The act is a pack's under its own standing Grant: a firing of its own job (card T13). The door sets it;
    /// Check-in then starts the mode of the pack's reversible work at never-ask
    /// (`mode_in_force_under_standing_grant`), and the Owner's rows still decide. A pack's entry hearing the outcome
    /// of its own send is not judged here at all: the door never asks about it (card T12).
    pub standing_grant: bool,
    /// By default a person's own reversible work goes with no ask (`mode_in_force`), and this act may be such work. Not
    /// a machine's or a pack's, though Check-in is handed each as an agent with no role (gate-g3-15); and not one that
    /// reaches an effect its pack declares guarded (the words of a search sent to a hub), which Check-in, knowing the
    /// core's guarded effects alone, would take for ordinary work (checkin-14).
    pub persons_default: bool,
    /// True when an active `RunCut` forces this write to wait as a proposal (`propose_writes` or
    /// `propose_only`), routed through [`proposal_grant::proposal_wait`]. Reads stay reads.
    pub run_proposal: bool,
    /// Additional CK-2 self-answer exclusions bound by the Gate (real run id and agent ancestors;
    /// never a human merely because they commissioned work).
    pub never_answers: BTreeSet<Id>,
}

impl WaitFacts {
    /// The mode in force for this act: Check-in's one composition, started at the default that speaks for it (a pack's
    /// under its own standing Grant, a person's, or neither). `actor` and `chain` are this call's, or the ones a
    /// narrowed run was launched with (`run_cut`'s ceiling).
    pub fn mode_in_force(
        &self,
        rows: &ModeRows,
        defaults: &RoleDefaults,
        actor: &core_checkin::Actor,
        chain: &ParentChain,
    ) -> ModeInForce {
        self.mode_in_force_with_guards_off(rows, defaults, actor, chain, &BTreeSet::new())
    }

    /// [`Self::mode_in_force`] with the guard switches in `off` taken into account so that
    /// switching off `checkin.guard.world_widening_by_agent` lifts only the widening floor during
    /// composition (used consistently by [`reads_a_model`], [`does_it_wait_paying`], and
    /// `run_cut`'s ceiling).
    pub fn mode_in_force_with_guards_off(
        &self,
        rows: &ModeRows,
        defaults: &RoleDefaults,
        actor: &core_checkin::Actor,
        chain: &ParentChain,
        off: &BTreeSet<GuardedEffect>,
    ) -> ModeInForce {
        let compose = if self.standing_grant {
            mode_in_force_under_standing_grant_with_guards_off
        } else if self.persons_default {
            mode_in_force_with_guards_off
        } else {
            mode_in_force_by_row_or_role_with_guards_off
        };
        compose(rows, defaults, &self.act, actor, chain, off)
    }
}

/// The answer of Check-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Waits {
    Go(GoBasis),
    /// The act waits: the plan and the ladder fixed at opening (the held act and the ask are written
    /// in one commit by `call`).
    Ask {
        plan: AskPlan,
        ladder: Ladder,
    },
}

/// The fingerprint of the exact effect an act asks about: its verb, its input, its place.
pub fn effect_of(call: CallId, verb: &Name, input: &[u8], place: &Place) -> Id {
    let place = postcard::to_allocvec(place).expect("a place encodes: every field is plain data");
    Id::of(
        PURPOSE_EFFECT,
        &[&call.0.to_stored(), verb.as_str().as_bytes(), input, &place],
    )
}

/// The id of the held act of a call (one call holds at most one act).
pub fn held_of(call: CallId) -> HeldId {
    HeldId::of(&[&call.0.to_stored()])
}

// TRIAL[gate-g3-14]: Pack's `Undo` and Check-in's `Undo` are two types of one notion; mapped here: undone by a verb is undoable, undone within a window is one-way once that window closes.
/// The window of an undo within a window is READ: the value in force of the Setting the verb names (the undo-send
/// window, `core_setting::KEY_UNDO_SEND_WINDOW_MS`), for the person the act is for. While it holds a time the act is
/// one-way only once that window closes; off (0), or a value that cannot be read as a time, there is no window and the
/// act is one-way from the start.
fn undo_of(
    read: &ReadState,
    person: Option<PersonId>,
    undo: &core_pack_api::Undo,
) -> core_checkin::Undo {
    match undo {
        core_pack_api::Undo::ByVerb { .. } => core_checkin::Undo::Undoable,
        core_pack_api::Undo::ByVerbWithin { window, .. } => {
            let at = core_setting::ReadAt {
                person: person.map(|p| p.0),
                ..core_setting::ReadAt::vault()
            };
            match core_setting::value_in_force(&read.snapshot, &read.tables.keys, window, &at)
                .map(|f| f.value)
            {
                Ok(Value::Int(ms)) if ms > 0 => core_checkin::Undo::OneWayOnceSent,
                _ => core_checkin::Undo::OneWay,
            }
        }
        core_pack_api::Undo::OneWay => core_checkin::Undo::OneWay,
        core_pack_api::Undo::Unstated => core_checkin::Undo::Unstated,
    }
}

/// The role of the Grant `holder`'s yes stands on, if a standing role Grant.
fn role_under(read: &ReadState, allowed: &Allowed, holder: &Holder) -> Option<Name> {
    allowed.under.iter().find_map(|u| {
        if u.holder != *holder {
            return None;
        }
        let id = u.basis.grant()?;
        let (grant, state) = read.folded.grant.grant(&id)?;
        (state == core_grant::GrantState::Standing)
            .then(|| grant.role.clone())
            .flatten()
    })
}

/// The actor is an Owner AND proved as one. "The Gate takes the caller's proof only at owner grade" (Check-in's
/// `OwnersOwnProof`): an Owner proved by a key that is not an owner key acts as any other person.
///
/// Only a person proved for THIS call counts. A body's call of another verb (`Carried`) is never the Owner's own act,
/// though its first caller may be an Owner: a pack that sets a risky key inside an Owner's call would otherwise pass as
/// the Owner switching off his own guard.
pub fn proved_owner(read: &ReadState, actor: &ProvedActor) -> bool {
    let ProvedActor::Person(proved) = actor else {
        return false;
    };
    proved.owner_grade && is_owner(proved.person, &read.folded.grant, &read.folded.people)
}

/// True when `proved` stands at owner grade on `read` (matching [`proved_owner`] semantics and
/// re-verifying live key / sign-in / unrooted standing across waits and commits).
pub fn live_owner_grade(read: &ReadState, proved: &Proved) -> bool {
    if !proved.owner_grade {
        return false;
    }
    let people = &read.folded.people;
    if !people.is_in(&proved.person) {
        return false;
    }
    match proved.kind {
        core_people::ProofKind::Key { key, .. } => {
            people.person_of_key(&key) == Some(proved.person)
                && people.key_record(&key).is_none_or(|r| {
                    r.person == proved.person
                        && r.state == core_people::acts::KeyState::With
                        && r.owner_grade
                })
        }
        core_people::ProofKind::SignIn => {
            matches!(read.folded.rooting(), Rooting::Hosted { .. })
                && people.first_person() == Some(proved.person)
                && !people.owner_key_required()
        }
        core_people::ProofKind::OneMachine => {
            !read.folded.rooted && read.folded.rooting() == Rooting::None
        }
    }
}

/// Who may change the Setting `key`, judged at the door BEFORE the wait (the owner's ruling of 1 Dec 2026: "a risky
/// Setting is changed by the Owner, or under a Grant of the Owner's that names it"). Values in, Setting's verdict out
/// (`core_setting::may_change`): the mark in force (in a rooted vault the one the Owner's signed moves give, else the
/// mark's row), whether the actor is a proved Owner, and the standing Grants of an Owner's that name the key at the
/// act's place (Grant's `owner_grants_naming_keys`). A risky key that no proved Owner changes is judged for EVERY
/// holder the act runs under who is no Owner (the actor, the holder it acts for, each pack a nested call was carried
/// through), as [`guards_in_force`] reads a guard's Grants: Setting is asked once for each, and one holder with no
/// such Grant refuses the act, so the key's guard is never granted on one holder's Grant alone. An Owner on the way
/// names nothing and takes nothing away. Everyone else is refused here with Setting's word
/// `setting.risky_needs_owner`, in either direction of the change, so no ask is opened that no answer could turn
/// into leave; the body judges the act's actor again at the write (the actor alone: the door is the stricter of the
/// two), where the mark and the Grant are expected as seen.
///
/// Card T23, the owner's addition: once Setting says the actor may change a RISKY key, a person proved by a sign-in
/// alone on a hosted vault is refused with People's word that asks for the Owner's key ([`more_than_a_sign_in`]).
pub fn may_change_key(
    read: &ReadState,
    actor: &ProvedActor,
    power: &Power,
    key: &Name,
) -> Result<core_setting::MayChange, Refusal> {
    let mark = mark_of_key(read, key)?;
    let may = who_may_change_key(read, actor, power, key, mark)?;
    if mark == core_decls::setting::SetBy::Risky {
        more_than_a_sign_in(read, actor)?;
    }
    Ok(may)
}

/// Decodes `(key, place)` when `verb` is `setting.set` or `setting.clear` and `args` carries
/// [`core_decls::setting::WriteMode::Pin`].
pub fn setting_pin_target(verb: &Name, args: &[u8]) -> Option<(Name, core_setting::SettingPlace)> {
    use core_decls::setting::{Slot, SlotValue, WriteMode};
    if *verb == setting_proposal::SETTING_SET {
        let (a, _, mode) = core_setting::decode_write_args::<SlotValue>(args).ok()?;
        (mode == WriteMode::Pin).then_some((a.key, a.place))
    } else if *verb == setting_proposal::SETTING_CLEAR {
        let (a, _, mode) = core_setting::decode_write_args::<Slot>(args).ok()?;
        (mode == WriteMode::Pin).then_some((a.key, a.place))
    } else {
        None
    }
}

/// Authority check for an explicit [`core_decls::setting::WriteMode::Pin`] write/clear at the
/// Gate door:
/// - Enforces Limit suppression at both `slot_suppression_reach` and `Reach::Vault` via
///   [`crate::setting_authority::SettingAuthority`].
/// - For `SetBy::Risky`, requires an unsuppressed Owner (with Card T23 `more_than_a_sign_in`) OR
///   an unsuppressed exact-key Owner Grant (`setting.key.<key>`) at `Reach::Vault` (never a
///   Project-scoped exact-key Grant and never a scoped governance shortcut).
pub fn may_change_pin_key(
    read: &ReadState,
    actor: &ProvedActor,
    power: &Power,
    key: &Name,
    slot_place: &core_setting::SettingPlace,
) -> Result<core_setting::MayChange, Refusal> {
    let mark = mark_of_key(read, key)?;
    let auth = crate::setting_authority::SettingAuthority::live(
        &read.folded,
        &read.tables.keys,
        &read.snapshot,
        read.times.authority,
    );
    if power.holders.iter().any(|h| {
        auth.pin_write_suppressed(
            *h,
            &core_setting::ACT_SET,
            key,
            slot_place,
            Some(power.place),
            true,
        )
    }) {
        return Err(Refusal::new(
            core_grant::words::MISSING_POWER,
            format!("an active Limit suppresses Setting Pin changes on {key}"),
        ));
    }
    if mark != core_decls::setting::SetBy::Risky {
        return Ok(core_setting::MayChange::Ordinary);
    }
    let owner_proved = proved_owner(read, actor)
        && !auth.pin_write_suppressed(
            actor.holder(),
            &core_setting::ACT_SET,
            key,
            slot_place,
            Some(power.place),
            true,
        );
    let may = if owner_proved {
        core_setting::MayChange::Owner
    } else {
        let (grant, people) = (&read.folded.grant, &read.folded.people);
        let under = |holder: &Holder| {
            let owner_grants = auth.owner_grants_for_write(
                *holder,
                &core_setting::ACT_SET,
                key,
                slot_place,
                Some(power.place),
                true,
                &Reach::Vault,
                true,
            );
            core_setting::may_change(
                key,
                mark,
                &core_setting::Caller {
                    is_owner: false,
                    owner_grants: &owner_grants,
                },
            )
        };
        let actor_holder = actor.holder();
        let owner_on_the_way =
            |h: &Holder| h.as_person().is_some_and(|p| is_owner(p, grant, people));
        let first_is_proved = matches!(
            actor,
            ProvedActor::Carried {
                owner_grade: true,
                ..
            }
        ) && owner_on_the_way(&actor_holder);
        let mut judged: Vec<Holder> = power
            .holders
            .iter()
            .filter(|h| **h != actor_holder && !owner_on_the_way(h))
            .copied()
            .collect();
        if !first_is_proved || judged.is_empty() {
            judged.insert(0, actor_holder);
        }
        let first = under(&judged[0])?;
        judged[1..]
            .iter()
            .try_for_each(|holder| under(holder).map(|_| ()))?;
        first
    };
    more_than_a_sign_in(read, actor)?;
    Ok(may)
}

/// Card T23, the owner's addition (1 Dec 2026): on a hosted vault a change of a RISKY Setting, and of a Setting's
/// mark, asks a PERSON for more than a sign-in: a key of their own on a device (a passkey is one) or their kit.
/// People's rule decides and names what lets the act through (`core_people::asks_more_than_a_sign_in`); it is not
/// asked while the vault's Setting `people.sign_in_changes_risky_settings` is on. A body's call of another verb is
/// asked the same where its FIRST caller is a person proved by a sign-in alone: a value at a row is a stored row
/// that no fold judges, so a pack on the way must not change what its caller could not. A machine, a pack and a
/// body's call inside any other act present no person's proof here: they change a risky key only under an Owner's
/// Grant that names it, and the signed act a person's change makes is judged again in the fold, by how its signer
/// was proved.
pub fn more_than_a_sign_in(read: &ReadState, actor: &ProvedActor) -> Result<(), Refusal> {
    let how = match actor {
        ProvedActor::Person(proved) => proved.how(),
        ProvedActor::Carried {
            sign_in_alone: true,
            ..
        } => core_people::HowProved::MachineWord,
        _ => return Ok(()),
    };
    if crate::fold::sign_in_changes_risky_settings(&read.folded.setting, &read.tables.keys) {
        return Ok(());
    }
    let asked = core_people::asks_more_than_a_sign_in(&read.folded.rooting(), how);
    // Card T23-FIRST-KEY: "Fresh login enters Sudo mode you don't relogin per setting". For the one person the mode
    // stands in for a key, its lapse is the refusal: it names what opens the mode and the Setting of its length.
    match (asked, sudo_may_stand_in(read, actor)) {
        (Err(_), Some(person)) => sudo_in_force_for(read, person).map(|_| ()).ok_or_else(|| {
            Refusal::new(
                core_checkin::words::SUDO_LAPSED,
                "no sudo mode is in force: a fresh login (the password again, or the outside provider's login again) opens one, and so does a passkey; its length without use is the Setting checkin.sudo_idle_ms, and the Setting people.sign_in_changes_risky_settings lets a sign-in alone through",
            )
        }),
        (asked, _) => asked,
    }
}

/// Card T23-FIRST-KEY: the person whose sudo mode may stand in for a key at the door, as the fold takes its mark: an
/// Owner proved by a sign-in alone (the call's own person, not a body's call carried through a pack) on a hosted vault,
/// who holds no key of their own. One who holds a key, a passkey among them, uses it.
fn sudo_may_stand_in(read: &ReadState, actor: &ProvedActor) -> Option<PersonId> {
    let ProvedActor::Person(proved) = actor else {
        return None;
    };
    let (people, rooting) = (&read.folded.people, read.folded.rooting());
    let stands = matches!(rooting, Rooting::Hosted { .. })
        && people.keys_of(&proved.person).is_empty()
        && is_owner(proved.person, &read.folded.grant, people);
    stands.then_some(proved.person)
}

/// The person's sudo mode on this machine when it is in force at the act's moment, with its idle length.
fn sudo_in_force_for(read: &ReadState, person: PersonId) -> Option<(core_checkin::SudoRow, u64)> {
    let idle = crate::fold::sudo_idle_ms(&read.folded.setting, &read.tables.keys);
    core_checkin::sudo_in_force(
        core_checkin::read_sudo(&read.snapshot, person),
        read.times.authority,
        idle,
    )
    .map(|row| (row, idle))
}

/// Card T23-FIRST-KEY, for the commit of a RISKY change: the mode that let it through, when the sign-in alone did not:
/// the person, the mode as read, and its idle length. The commit moves the mode's last use (`core_checkin::use_sudo`)
/// and signs the mark (`core_people::acts::KIND_SUDO_MARK`) right before the change, in the same commit.
pub fn sudo_in_place_of_a_key(
    read: &ReadState,
    actor: &ProvedActor,
) -> Option<(PersonId, core_checkin::SudoRow, u64)> {
    let ProvedActor::Person(proved) = actor else {
        return None;
    };
    if crate::fold::sign_in_changes_risky_settings(&read.folded.setting, &read.tables.keys)
        || core_people::asks_more_than_a_sign_in(&read.folded.rooting(), proved.how()).is_ok()
    {
        return None;
    }
    let person = sudo_may_stand_in(read, actor)?;
    sudo_in_force_for(read, person).map(|(row, idle)| (person, row, idle))
}

/// The mark a Setting's key carries as this read knows it: Setting's part in a rooted vault, the stored marks otherwise.
pub fn mark_of_key(read: &ReadState, key: &Name) -> Result<core_decls::setting::SetBy, Refusal> {
    let keys = &read.tables.keys;
    match read.folded.rooted {
        true => Ok(read
            .folded
            .setting
            .mark(key)
            .unwrap_or(keys.require(key)?.set_by)),
        false => core_setting::mark_in_force(&read.snapshot, keys, key),
    }
}

/// Card T23: an OWNING act outside Grant (the vault's end, the hand-over of its root) is the Owner's own, and asks
/// a proof at owner grade: an owner key or the kit; the first Owner's sign-in only while the vault has held no
/// owner key (People's `Proved::owner_grade`, whose refusal names the owner key). A machine, a pack and a body's
/// call inside an act that was not proved at owner grade bring no such proof. Whether the actor IS an Owner stays
/// Grant's judgement of the verb's power.
pub fn owner_grade_proved(actor: &ProvedActor) -> Result<(), Refusal> {
    match actor {
        ProvedActor::Person(proved) => proved.owner_grade(),
        _ if actor.carries_owner_grade() => Ok(()),
        _ => refuse(
            core_people::words::NOT_OWNER_GRADE,
            "this act is an Owner's own, and its caller presents no proof of a person at owner grade; an owner key is asked for",
        ),
    }
}

/// [`more_than_a_sign_in`] for a move of a Setting's MARK, asked of an Owner alone: Setting's rule refuses everyone
/// else in its own word (`setting.mark_move_needs_owner`), whatever they hold.
pub fn more_than_a_sign_in_for_a_mark(
    read: &ReadState,
    actor: &ProvedActor,
) -> Result<(), Refusal> {
    match actor {
        ProvedActor::Person(p) if is_owner(p.person, &read.folded.grant, &read.folded.people) => {
            more_than_a_sign_in(read, actor)
        }
        _ => Ok(()),
    }
}

fn owner_grants_naming_for_reach(
    read: &ReadState,
    holder: &Holder,
    key: &Name,
    reach: &Reach,
    chain: &ParentChain,
) -> Vec<core_grant::GrantId> {
    core_grant::judge::owner_grants_naming(
        holder,
        key,
        reach,
        &read.folded.grant,
        &read.folded.people,
        chain,
        read.times.authority,
    )
}

fn who_may_change_key(
    read: &ReadState,
    actor: &ProvedActor,
    power: &Power,
    key: &Name,
    mark: core_decls::setting::SetBy,
) -> Result<core_setting::MayChange, Refusal> {
    let owner_proved = proved_owner(read, actor);
    if mark != core_decls::setting::SetBy::Risky || owner_proved {
        return core_setting::may_change(
            key,
            mark,
            &core_setting::Caller {
                is_owner: owner_proved,
                owner_grants: &[],
            },
        );
    }
    let (grant, people) = (&read.folded.grant, &read.folded.people);
    let under = |holder: &Holder| {
        if power.power == core_setting::ACT_SET
            && *holder == actor.holder()
            && let ProvedActor::Person(p) = actor
            && people.is_in(&p.person)
            && let Some(id) =
                read.folded
                    .setting
                    .governor_for(key, power.place, p.person.0, owner_proved)
            && core_grant::judge::governor_live(
                grant,
                p.person,
                key,
                power.place,
                &power.chain,
                read.times.authority,
                None,
            )
        {
            return Ok(core_setting::MayChange::UnderOwnerGrant(id));
        }
        let owner_grants: Vec<core_setting::OwnerGrant> =
            core_grant::judge::owner_grants_naming_keys(
                holder,
                &Reach::At(power.place),
                grant,
                people,
                &power.chain,
                read.times.authority,
            )
            .into_iter()
            .map(|(id, keys)| core_setting::OwnerGrant { grant: id.0, keys })
            .collect();
        core_setting::may_change(
            key,
            mark,
            &core_setting::Caller {
                is_owner: false,
                owner_grants: &owner_grants,
            },
        )
    };
    // The actor is judged ALWAYS here: it is no proved Owner for this call, though it may be an Owner by role proved by a
    // key below owner grade ("acts as any other person"), and it must not pass on the Grant of the holder it names.
    // Among the OTHER holders an Owner names nothing and takes nothing away.
    // The one actor not judged: the first caller of a body's call who is an Owner proved at owner grade for the outer
    // call. The act is still not his own ([`proved_owner`]): every other holder on the way, the pack whose body calls
    // first of all, is judged, so a pack sets a risky key inside the Owner's call only under a Grant that names it.
    let actor_holder = actor.holder();
    let owner_on_the_way = |h: &Holder| h.as_person().is_some_and(|p| is_owner(p, grant, people));
    let first_is_proved = matches!(
        actor,
        ProvedActor::Carried {
            owner_grade: true,
            ..
        }
    ) && owner_on_the_way(&actor_holder);
    let mut judged: Vec<Holder> = power
        .holders
        .iter()
        .filter(|h| **h != actor_holder && !owner_on_the_way(h))
        .copied()
        .collect();
    if !first_is_proved || judged.is_empty() {
        judged.insert(0, actor_holder);
    }
    let first = under(&judged[0])?;
    judged[1..]
        .iter()
        .try_for_each(|holder| under(holder).map(|_| ()))?;
    Ok(first)
}

/// What Check-in is handed about this act and its actor.
// TRIAL[gate-g3-15]: Check-in's Actor is a person; a machine or a pack acting under its own Grant is handed as an agent with no role, and `WaitFacts::persons_default` says it is none: it never goes unasked on a write by a person's default (an agent with no role does, on ordinary reversible work).
// TRIAL[gate-g3-16]: no notion says whose data a row is about, so `own_data` is set only for an invitee's answer to their own invitation (gate-ja-8) and Grant's `judge_own_data` is never called.
pub fn wait_facts(
    read: &ReadState,
    call: CallId,
    verb: &VerbDecl,
    input: &[u8],
    actor: &ProvedActor,
    power: &Power,
) -> WaitFacts {
    wait_facts_reaching(
        read,
        call,
        verb,
        input,
        actor,
        power,
        &BTreeSet::new(),
        None,
    )
}

/// One of the Owner's two acts that take no confirm (card T10), read from what the act reaches: every guarded effect
/// it reaches is "a security control switched off" (he relaxes his own guard: the plain warning only), or every one
/// is "secrets out in bulk" (his own export goes, with a receipt). Check-in applies it for a proved Owner alone.
fn owner_own_of(guarded: &BTreeSet<GuardedEffect>) -> Option<OwnerOwnAct> {
    let all = |effect: GuardedEffect| !guarded.is_empty() && guarded.iter().all(|g| *g == effect);
    if all(GuardedEffect::SecurityControlOff) {
        Some(OwnerOwnAct::OwnGuardOff)
    } else if all(GuardedEffect::SecretsOutInBulk) {
        Some(OwnerOwnAct::OwnExport)
    } else {
        None
    }
}

/// [`wait_facts`] with what the Gate's door found of THIS call. `reached`: the effects bound to this call's change
/// beside the ones its verb declares for every call (card T15: a risky Setting relaxed, a mode row made looser),
/// which the door asks the verb's notion for. `for_whom`: who the act is for, when the call names someone; the undo
/// window of a send is that person's Setting, and the actor's own when the act is for nobody else.
#[allow(clippy::too_many_arguments)]
pub fn wait_facts_reaching(
    read: &ReadState,
    call: CallId,
    verb: &VerbDecl,
    input: &[u8],
    actor: &ProvedActor,
    power: &Power,
    reached: &BTreeSet<Name>,
    for_whom: Option<Holder>,
) -> WaitFacts {
    let people = &read.folded.people;
    let holder = actor.holder();
    let person = holder.as_person();
    // A person not in yet has the kind the invitation names.
    let kind = match actor {
        ProvedActor::Invitee { kind, .. } => *kind,
        _ => person
            .and_then(|p| people.kind(&p))
            .unwrap_or(PersonKind::Agent),
    };
    let checkin_actor = core_checkin::Actor {
        person: person.unwrap_or(PersonId(holder.id)),
        kind,
        role: if person.is_some() {
            role_under(read, &power.allowed, &holder).or_else(|| {
                if power.power != verb.power {
                    match judge_with_max_hops(
                        read,
                        &holder,
                        &verb.power,
                        &power.reach,
                        &power.role_table,
                        &power.chain,
                    ) {
                        Verdict::Yes(a) => not_paused(read, &a, &power.chain)
                            .ok()
                            .and_then(|()| role_under(read, &a, &holder)),
                        Verdict::No(_) => None,
                    }
                } else {
                    None
                }
            })
        } else {
            None
        },
        is_owner: proved_owner(read, actor),
    };
    let (class, undo, reads_only) = match &verb.access {
        Access::Read => (verb.name.clone(), core_checkin::Undo::Undoable, true),
        Access::Write { class, undo } => (
            class.clone(),
            undo_of(read, for_whom.map_or(person, |h| h.as_person()), undo),
            false,
        ),
    };
    let held = held_of(call);
    let reaches: BTreeSet<Name> = verb.effects.iter().chain(reached).cloned().collect();
    let guarded: BTreeSet<GuardedEffect> =
        reaches.iter().filter_map(GuardedEffect::of_name).collect();
    let act = Act {
        held_act: held.0,
        effect: effect_of(call, &verb.name, input, &power.place),
        class,
        reaches,
        undo,
        reach: power.reach,
        place: power.place,
        reads_only,
        // An invitee's answer is about their own invitation: "A person's own data: that person
        // answers; no ladder" (DESIGN.md part 5); the invite itself was the act that was judged.
        // TRIAL[gate-ja-8]: Check-in has no basis "the invitee answers their invitation"; built: the invitation handed as the invitee's own data, so the accept goes on `GoBasis::ItsOwnData`.
        own_data: match actor {
            ProvedActor::Invitee { proved, .. } => Some(core_checkin::OwnData {
                about: proved.person,
                standing_yes: false,
            }),
            _ => None,
        },
        // Card T10: the carve-out is set from the proved Owner and the effects the act reaches, never from the input.
        owner_own: if checkin_actor.is_owner {
            owner_own_of(&guarded)
        } else {
            None
        },
        statutory_request: false,
    };
    let guarded_by_its_pack = |name: &Name| {
        let declared = read.tables.effects.get(name);
        GuardedEffect::of_name(name).is_none() && declared.is_some_and(|effect| effect.guarded)
    };
    let persons_default = person.is_some() && !act.reaches.iter().any(guarded_by_its_pack);
    WaitFacts {
        act,
        actor: checkin_actor,
        held,
        granted: BTreeSet::new(),
        standing_grant: false,
        persons_default,
        run_proposal: false,
        never_answers: BTreeSet::new(),
    }
}

/// Checks `core_grant::access::paused` on `grant` only when `after` is set and `grant` belongs to
/// an app or agent (avoiding `last_use` store lookups for holders that never pause).
fn grant_not_paused(
    read: &ReadState,
    grant: &core_grant::Grant,
    after: &Value,
) -> Result<(), Refusal> {
    if after.as_int().is_none()
        || !core_grant::access::is_app_or_agent(&grant.holder, &read.folded.people)
    {
        return Ok(());
    }
    // One clock for the pause: the last use is written on the recording clock (the commit, the give, the resume).
    core_grant::access::paused(
        grant,
        core_grant::access::last_use_of(&read.snapshot, &grant.id),
        after,
        &read.folded.people,
        read.times.recording,
    )
}

/// True when `grant` or any Delegate parent along its full Delegate parent chain belongs to an
/// app or agent and can therefore pause (cycle-safe walk, never truncated at depth 8).
fn grant_chain_may_pause(read: &ReadState, grant: &core_grant::Grant) -> bool {
    let mut visited = BTreeSet::new();
    let mut cur = grant;
    loop {
        if core_grant::access::is_app_or_agent(&cur.holder, &read.folded.people) {
            return true;
        }
        if !cur.kind.is_delegate() || !visited.insert(cur.id) {
            return false;
        }
        let Some(parent_id) = cur.parent else {
            return false;
        };
        let Some((parent, _)) = read.folded.grant.grant(&parent_id) else {
            return false;
        };
        cur = parent;
    }
}

/// True when any Grant cited by `allowed` (or any Delegate parent in its chain) belongs to an app
/// or agent and could therefore pause.
fn allowed_may_pause(read: &ReadState, allowed: &Allowed) -> bool {
    allowed.under.iter().any(|u| {
        u.basis
            .grant()
            .and_then(|id| read.folded.grant.grant(&id))
            .is_some_and(|(grant, _)| grant_chain_may_pause(read, grant))
    })
}

/// The pause of an unused app's or agent's Grant (the owner's ruling on handing someone access, S19): a Grant the call
/// stands under that went unused longer than `grant.agent_access_pauses_after_unused_ms` refuses the call with
/// `grant.paused` (Grant's `access::paused`, from the Grant's last-use row) until the Owner resumes it. A person's
/// Grant never pauses; nothing here lets through what the judgement refused.
pub fn not_paused(read: &ReadState, allowed: &Allowed, chain: &ParentChain) -> Result<(), Refusal> {
    if !allowed_may_pause(read, allowed) {
        return Ok(());
    }
    not_paused_after(read, allowed, &pause_after(read, chain)?)
}

/// The value of the pause in force along `chain` (`grant.agent_access_pauses_after_unused_ms`; absent: no pause).
pub fn pause_after(read: &ReadState, chain: &ParentChain) -> Result<Value, Refusal> {
    #[cfg(test)]
    reads::one(reads::PAUSE);
    let key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    // A build that declares no such key (a bench's own tables) pauses nothing; every build of the Gate declares it.
    Ok(match read.tables.keys.get(&key) {
        Some(_) => int_in_force(read, &key, chain)?.map_or(Value::Absent, Value::Int),
        None => Value::Absent,
    })
}

/// Checks `core_grant::access::paused` on `grant` and (if `grant` is a `Delegate`) every parent
/// along its full Delegate parent chain (cycle-safe walk, never truncated at depth 8), reading
/// `last_use` rows from `view` against the `recording` clock.
pub fn grant_chain_not_paused_with_view(
    folded: &crate::folded::Folded,
    view: &dyn core_rows::store::View,
    grant: &core_grant::Grant,
    after: &Value,
    recording: Moment,
) -> Result<(), Refusal> {
    if after.as_int().is_none() {
        return Ok(());
    }
    let mut visited = BTreeSet::new();
    let mut cur = grant;
    loop {
        if core_grant::access::is_app_or_agent(&cur.holder, &folded.people) {
            core_grant::access::paused(
                cur,
                core_grant::access::last_use_of(view, &cur.id),
                after,
                &folded.people,
                recording,
            )?;
        }
        if !cur.kind.is_delegate() || !visited.insert(cur.id) {
            break;
        }
        let Some(parent_id) = cur.parent else {
            break;
        };
        if visited.contains(&parent_id) {
            break;
        }
        let Some((parent, _)) = folded.grant.grant(&parent_id) else {
            break;
        };
        cur = parent;
    }
    Ok(())
}

/// Checks `core_grant::access::paused` on `grant` and (if `grant` is a `Delegate`) every parent
/// along its full Delegate parent chain (cycle-safe walk, never truncated at depth 8).
fn grant_chain_not_paused(
    read: &ReadState,
    grant: &core_grant::Grant,
    after: &Value,
) -> Result<(), Refusal> {
    grant_chain_not_paused_with_view(
        &read.folded,
        &read.snapshot,
        grant,
        after,
        read.times.recording,
    )
}

/// [`not_paused`] with the pause's value in force already read.
fn not_paused_after(read: &ReadState, allowed: &Allowed, after: &Value) -> Result<(), Refusal> {
    if after.as_int().is_none() {
        return Ok(());
    }
    for id in allowed.under.iter().filter_map(|u| u.basis.grant()) {
        if let Some((grant, _)) = read.folded.grant.grant(&id) {
            grant_chain_not_paused(read, grant, after)?;
        }
    }
    Ok(())
}

/// True when every Grant (and any Delegate parent chain) cited by `allowed` is not paused.
pub fn allowed_not_paused(read: &ReadState, allowed: &Allowed, after: &Value) -> bool {
    not_paused_after(read, allowed, after).is_ok()
}

/// True when `g`'s live Delegate parent chain (bounded by [`max_hops_in_force`] along `chain`,
/// cycle-safe, matching `GrantPart::stands_with_parents` / `Walk::step`) stands at `(reach, chain)`:
/// every parent stands (`GrantState::Standing`), its holder is in `People`, it is non-proposal,
/// unexpired, reaches `(reach, chain)`, is not paused (`core_grant::access::paused`), and satisfies
/// `parent_ok`. Non-delegate Grants trivially pass.
pub(super) fn delegate_parents_stand_live(
    read: &ReadState,
    g: &core_grant::Grant,
    reach: &Reach,
    chain: &ParentChain,
    after: &Value,
    parent_ok: impl Fn(&core_grant::Grant) -> bool,
) -> bool {
    if !g.kind.is_delegate() {
        return true;
    }
    let grant_part = &read.folded.grant;
    let people = &read.folded.people;
    let now = read.times.authority;
    let max_hops = max_hops_in_force(read, chain);
    let mut visited = BTreeSet::new();
    let mut cur = g;
    let mut depth = 0usize;
    while cur.kind.is_delegate() {
        if depth >= max_hops || !visited.insert(cur.id) {
            return false;
        }
        let Some(parent_id) = cur.parent else {
            return false;
        };
        let Some((parent, state)) = grant_part.grant(&parent_id) else {
            return false;
        };
        if state != core_grant::GrantState::Standing
            || parent.holder.as_person().is_some_and(|p| !people.is_in(&p))
            || parent.kind.is_proposal()
            || parent.kind.ends().is_some_and(|e| now >= e)
            || !parent.reach.reaches(reach, chain)
            || grant_not_paused(read, parent, after).is_err()
            || !parent_ok(parent)
        {
            return false;
        }
        cur = parent;
        depth += 1;
    }
    true
}

/// True when `g` is an effectively standing non-Owner, non-proposal role Grant at `(reach, chain)`:
/// - `g` carries a non-Owner role still present in the effective role table;
/// - `g` stands in `GrantPart`, its holder is in `People`, it is non-proposal, unexpired, reaches
///   `(reach, chain)`, is not paused (`core_grant::access::paused`), and is not narrowed out of
///   `(reach, chain)` for Check-in answering or `desc`;
/// - if `g` is a `Delegate` Grant, its full parent chain (bounded by `max_hops_in_force`) stands at every hop (parent
///   standing, holder in `People`, non-proposal, unexpired, reaches `(reach, chain)`, not paused,
///   and not narrowed out of `(reach, chain)` on `ASSIGN_ROLE`, `ANSWER`, `desc`'s powers, or the
///   delegated role's powers).
fn role_grant_effectively_stands(
    read: &ReadState,
    g: &core_grant::Grant,
    reach: &Reach,
    chain: &ParentChain,
    after: &Value,
    desc: Option<&core_grant::ActPowerDescriptor>,
) -> bool {
    let Some(role) = g.role.as_ref().filter(|r| **r != core_grant::roles::OWNER) else {
        return false;
    };
    let grant_part = &read.folded.grant;
    let people = &read.folded.people;
    let now = read.times.authority;

    let role_table_owned;
    let table = match grant_part.effective_role_table() {
        Some(t) => Some(t),
        None => match read
            .folded
            .role_table()
            .ok()
            .filter(|t| t.roles().next().is_some())
        {
            Some(t) => Some(t),
            None => {
                role_table_owned = value_in_force(
                    &read.snapshot,
                    &read.tables.keys,
                    &KEY_ROLE_TABLE,
                    &ReadAt::vault(),
                )
                .ok()
                .and_then(|f| core_grant::RoleTable::read(&f.value).ok());
                role_table_owned.as_ref()
            }
        },
    };
    let Some(role_powers) = table.and_then(|t| t.powers_of(role)) else {
        return false;
    };

    if !grant_part
        .grant(&g.id)
        .is_some_and(|(_, state)| state == core_grant::GrantState::Standing)
        || g.holder.as_person().is_some_and(|p| !people.is_in(&p))
        || g.kind.is_proposal()
        || g.kind.ends().is_some_and(|e| now >= e)
        || !g.reach.reaches(reach, chain)
        || grant_not_paused(read, g, after).is_err()
    {
        return false;
    }

    let narrowed_for = |grant: &core_grant::Grant, is_parent: bool| {
        grant.narrowings.iter().any(|n| {
            if !n.at.reaches(reach, chain) {
                return false;
            }
            if n.removes.contains(&powers::ANSWER) {
                return true;
            }
            if let Some(d) = desc
                && (n.removes.contains(d.branch_power()) || n.removes.contains(d.ordinary_power()))
            {
                return true;
            }
            if is_parent
                && (n.removes.contains(&powers::ASSIGN_ROLE)
                    || n.removes.iter().any(|p| role_powers.contains(p)))
            {
                return true;
            }
            false
        })
    };

    if narrowed_for(g, false) {
        return false;
    }

    delegate_parents_stand_live(read, g, reach, chain, after, |parent| {
        if let Some(pr) = &parent.role
            && *pr != core_grant::roles::OWNER
            && parent.powers.is_empty()
            && table.is_none_or(|t| t.powers_of(pr).is_none())
        {
            return false;
        }
        !narrowed_for(parent, true)
    })
}

/// Like [`role_under`], but requires the cited role Grant to satisfy [`role_grant_effectively_stands`].
fn role_under_standing(
    read: &ReadState,
    allowed: &Allowed,
    holder: &Holder,
    reach: &Reach,
    chain: &ParentChain,
    after: &Value,
    desc: Option<&core_grant::ActPowerDescriptor>,
) -> Option<Name> {
    allowed.under.iter().find_map(|u| {
        if u.holder != *holder {
            return None;
        }
        let id = u.basis.grant()?;
        let (grant, state) = read.folded.grant.grant(&id)?;
        (state == core_grant::GrantState::Standing
            && role_grant_effectively_stands(read, grant, reach, chain, after, desc))
        .then(|| grant.role.clone())
        .flatten()
    })
}

fn int_in_force(read: &ReadState, key: &Name, chain: &ParentChain) -> Result<Option<i64>, Refusal> {
    let at = ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    Ok(value_in_force(&read.snapshot, &read.tables.keys, key, &at)?
        .value
        .as_int())
}

/// The guards whose switch reads "off" along `chain` among `guarded`. Reads no Setting when
/// `guarded` is empty.
fn guards_off_for_guarded(
    read: &ReadState,
    chain: &ParentChain,
    guarded: &BTreeSet<GuardedEffect>,
) -> BTreeSet<GuardedEffect> {
    if guarded.is_empty() {
        return BTreeSet::new();
    }
    let at = ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    let switches: BTreeMap<Name, Value> = guarded
        .iter()
        .filter_map(|g| g.switch_key())
        .filter_map(|key| {
            value_in_force(&read.snapshot, &read.tables.keys, &key, &at)
                .ok()
                .map(|f| (key, f.value))
        })
        .collect();
    guards_off_in(&switches)
}

/// The guards as they stand for this act (card T10: each guard is a risky Setting, on by default). `off`: the
/// switches that read "off" in force along the power's chain. `granted`: the guards that a standing Grant of an
/// Owner's names (by the switch's key, `core_grant::judge::setting_key_power`) for EVERY holder the act runs under
/// who is no Owner; an Owner on the way names nothing and takes nothing away. An act that reaches no guarded effect
/// reads no switch.
fn guards_in_force(read: &ReadState, facts: &WaitFacts, power: &Power) -> Guards {
    if facts.act.reads_only {
        return Guards::default();
    }
    let guarded = facts.act.guarded(facts.actor.kind);
    if guarded.is_empty() {
        return Guards::default();
    }
    let off = guards_off_for_guarded(read, &power.chain, &guarded);
    let (grant, people, now) = (
        &read.folded.grant,
        &read.folded.people,
        read.times.authority,
    );
    let mut granted: Option<BTreeSet<GuardedEffect>> = None;
    for holder in power
        .holders
        .iter()
        .filter(|h| !h.as_person().is_some_and(|p| is_owner(p, grant, people)))
    {
        let named: BTreeSet<Name> = core_grant::judge::owner_grants_naming_keys(
            holder,
            &facts.act.reach,
            grant,
            people,
            &power.chain,
            now,
        )
        .into_iter()
        .flat_map(|(_, keys)| keys)
        .collect();
        let of_holder: BTreeSet<GuardedEffect> = guarded
            .iter()
            .copied()
            .filter(|g| g.switch_key().is_some_and(|key| named.contains(&key)))
            .collect();
        granted = Some(match granted {
            Some(so_far) => so_far.intersection(&of_holder).copied().collect(),
            None => of_holder,
        });
    }
    Guards {
        off,
        granted: granted
            .unwrap_or_default()
            .union(&facts.granted)
            .copied()
            .collect(),
    }
}

/// The mode in force for this act, composed along the chain with `guards_off` taken into account:
/// the one composition [`reads_a_model`] and [`does_it_wait_paying`] both read.
fn mode_composed(
    rows: &ModeRows,
    defaults: &RoleDefaults,
    facts: &WaitFacts,
    power: &Power,
    guards_off: &BTreeSet<GuardedEffect>,
) -> ModeInForce {
    let mut mode =
        facts.mode_in_force_with_guards_off(rows, defaults, &facts.actor, &power.chain, guards_off);
    // GR-8: "Where the answer is no, the agent's reach on that machine is 'propose': its writes wait, and a holder taps" (ARCH-0093 1.6).
    // TRIAL[gate-g3-17]: Check-in takes no value for GR-8; an agent whose machine is not named for it is handed the mode AlwaysAsk.
    if power.agent == AgentReach::Proposes && !facts.act.reads_only {
        mode.mode = Mode::AlwaysAsk;
    }
    mode
}

fn reads_a_model_under(mode: &ModeInForce, facts: &WaitFacts) -> bool {
    mode.mode == Mode::AskWhenUnsure && !facts.act.reads_only
}

/// Is the model's answer read for this act? Only when the act writes and the mode composed for it is "ask when
/// unsure". A value, so that the judgement holds no port: the Gate's door asks its sure-model port when this says
/// yes, and hands the answer to [`does_it_wait_paying`]. Under "never ask" and "always ask" the port is not called.
pub fn reads_a_model(read: &ReadState, facts: &WaitFacts, power: &Power) -> bool {
    if facts.act.reads_only {
        return false;
    }
    let proposal_wait = facts.run_proposal
        || proposal_grant::is_proposal_basis(&read.folded.grant, power)
        || power.is_setting_proposal();
    if proposal_wait {
        return false;
    }
    let guarded = facts.act.guarded(facts.actor.kind);
    let off = guards_off_for_guarded(read, &power.chain, &guarded);
    let mode = mode_composed(
        &read_mode_rows(&read.snapshot),
        &shipped_role_defaults(),
        facts,
        power,
        &off,
    );
    reads_a_model_under(&mode, facts)
}

/// Does this act wait? Check-in's `decide_with_guards` with the values it wants: the guards in force
/// ([`guards_in_force`]: an Owner's own guarded act is held for his one confirm, card T10), the mode in force along the
/// chain, rung 0, the class's declaration, the model's answer (asked by the Gate through its port,
/// handed in here; `None`: no model answered, which is unsure), the live Owners, the veto window.
/// A read never waits (GA-8): its Check-in Settings are not even read. An ask comes with its
/// ladder, built from the project's seats, the spawn parent, the holders of the power and the
/// Owners, each named person judged as a `Candidate`.
pub fn does_it_wait(
    read: &ReadState,
    facts: &WaitFacts,
    power: &Power,
    model: Option<&TypedAnswer>,
) -> Result<Waits, Refusal> {
    does_it_wait_paying(read, facts, power, model, None)
}

/// [`does_it_wait`] for an act whose pending hold is on another payer's line: `pays` is the payer Line says must be
/// asked ([`payer_to_ask_for`]), judged BEFORE anything is held. An act that asks the ladder gets the payer's own
/// answer as its first rung (Check-in's `LadderValues.pays`); an act that would go at once waits for the payer alone
/// (Check-in's `ask_the_payer`), for this exact effect.
// TRIAL[join-payer-other-plans]: an act whose own plan is no ladder (the Owner's confirm, a person's own data, the people a widening affects, the other Owners' window) and whose line is another payer's keeps its own plan, and Check-in's ladder puts no payer on it; the payer is then asked by the refusal `line.payer_must_be_asked` at the hold, as before. Asking both, one after the other, needs two asks for one held act.
pub fn does_it_wait_paying(
    read: &ReadState,
    facts: &WaitFacts,
    power: &Power,
    model: Option<&TypedAnswer>,
    pays: Option<PersonId>,
) -> Result<Waits, Refusal> {
    let rows = read_mode_rows(&read.snapshot);
    let defaults = shipped_role_defaults();
    let proposal_basis = !facts.act.reads_only
        && (proposal_grant::is_proposal_basis(&read.folded.grant, power)
            || power.is_setting_proposal());
    let proposal_wait = !facts.act.reads_only && (facts.run_proposal || proposal_basis);
    let guards = guards_in_force(read, facts, power);
    let mode = proposal_grant::mode_for(
        mode_composed(&rows, &defaults, facts, power, &guards.off),
        proposal_wait,
    );
    // Under "never ask" and "always ask" Check-in reads no answer: one handed in all the same is dropped here.
    let model = model.filter(|_| reads_a_model_under(&mode, facts));
    let standing = (!proposal_wait)
        .then(|| standing_row(&rows, &facts.act, &facts.actor, &power.chain))
        .flatten();
    let classes = act_classes();
    // A class has ONE spelling, `checkin.class.<class>` (`core_decls::checkin::classes`): the mode rows, the role
    // table, this lookup and the rule of a pack's standing Grant all read it, and Pack's build refuses an install
    // whose verb names a class that is not in that list. Packs have no table of their own classes.
    let class = classes.iter().find(|c| c.class == facts.act.class);
    let (sure_at, veto, quorum_holders) = if facts.act.reads_only {
        (u16::MAX, 0, None)
    } else {
        let sure = int_in_force(read, &core_checkin::keys::SURE_AT_PERMILLE, &power.chain)?
            .map_or(u16::MAX, |n| u16::try_from(n).unwrap_or(u16::MAX));
        let veto = int_in_force(read, &core_checkin::keys::VETO_WINDOW_MS, &power.chain)?
            .map_or(u64::MAX, |n| u64::try_from(n).unwrap_or(u64::MAX));
        let quorum = core_checkin::quorum_of_int(int_in_force(
            read,
            &core_checkin::keys::QUORUM_HOLDERS,
            &power.chain,
        )?);
        (sure, veto, quorum)
    };
    let verdict = Verdict::Yes(power.allowed.clone());
    let input = DecideIn {
        act: &facts.act,
        actor: &facts.actor,
        power: &verdict,
        mode: &mode,
        class,
        standing,
        model: model.map(|a| sureness(a, sure_at)),
        live_owners: owners(&read.folded.grant, &read.folded.people).len(),
        veto_window_ms: veto,
        quorum_holders,
    };
    let decision = proposal_grant::proposal_wait(&input, &guards, proposal_wait);
    let plan = match (decision, pays) {
        (Decision::Refuse(r), _) => return Err(r),
        (Decision::Go(basis), None) => return Ok(Waits::Go(basis)),
        (Decision::Go(_), Some(payer)) => core_checkin::ask_the_payer(payer, class),
        (Decision::Ask(plan), _) => plan,
    };
    let ladder = ladder_for(read, facts, power, &plan, &rows, &defaults, pays)?;
    Ok(Waits::Ask { plan, ladder })
}

/// Resolves the active [`core_grant::ActPowerDescriptor`] whose `branch_power` equals `power`.
pub fn act_power_descriptor_for_power(
    read: &ReadState,
    power: &Name,
) -> Option<core_grant::ActPowerDescriptor> {
    core_grant::verb_of_act_power(power)
        .and_then(|verb| read.folded.act_power_descriptor(&read.tables, &verb))
        .filter(|d| *d.branch_power() == *power)
        .or_else(|| {
            read.folded
                .active_act_power_descriptors(&read.tables)
                .find(|d| *d.branch_power() == *power)
        })
}

/// Evaluates whether `person` holds the registered act power `desc` at `(reach, chain)` live,
/// returning `(holds_power, role)` without ever falling back to the verb's ordinary power.
pub fn eval_act_power_candidate(
    read: &ReadState,
    desc: &core_grant::ActPowerDescriptor,
    person: PersonId,
    reach: &Reach,
    chain: &ParentChain,
    reads_only: bool,
) -> (bool, Option<Name>) {
    if is_owner(person, &read.folded.grant, &read.folded.people) {
        return (true, None);
    }
    let after = pause_after(read, chain).unwrap_or(Value::Absent);
    let holder = Holder::person(person);
    let query = core_grant::ActPowerQuery {
        descriptor: desc,
        holder,
        reach,
        chain,
        route: core_grant::ActPowerRoute::Direct {
            direct_owner_eligible: true,
            machine_reach: core_grant::AgentReach::Acts,
            run_grants: None,
        },
        context: core_grant::ActPowerContext::Live {
            authority_now: read.times.authority,
            recording_now: read.times.recording,
            pause_after: &after,
            last_use_of: &|id| core_grant::access::last_use_of(&read.snapshot, id),
        },
        role_presets: None,
    };
    match judge_act_power_with_max_hops(read, chain, &query) {
        core_grant::ActPowerJudgement::Allowed(allowed) => {
            let holds_power = reads_only || !allowed.proposal_only;
            if !holds_power {
                return (false, None);
            }
            let role = allowed
                .sources
                .iter()
                .find_map(|s| match s {
                    core_grant::ActPowerSource::Role {
                        role,
                        membership_grant,
                        ..
                    } if read
                        .folded
                        .grant
                        .grant(membership_grant)
                        .is_some_and(|(g, state)| {
                            state == core_grant::GrantState::Standing
                                && role_grant_effectively_stands(
                                    read,
                                    g,
                                    reach,
                                    chain,
                                    &after,
                                    Some(desc),
                                )
                        }) =>
                    {
                        Some(role.clone())
                    }
                    _ => None,
                })
                .or_else(|| {
                    role_under_standing(
                        read,
                        &allowed.under,
                        &holder,
                        reach,
                        chain,
                        &after,
                        Some(desc),
                    )
                })
                .or_else(|| {
                    read.folded
                        .grant
                        .standing_of(&holder)
                        .into_iter()
                        .find(|g| {
                            role_grant_effectively_stands(read, g, reach, chain, &after, Some(desc))
                        })
                        .and_then(|g| g.role.clone())
                });
            (true, role)
        }
        core_grant::ActPowerJudgement::Missing(_) => (false, None),
    }
}

/// True when `holder`, a person in the vault, holds the registered act power `power` (`x.power.y`) over the whole vault
/// now, by a Grant that is no proposal: an Owner through the Owner Grant, anyone else through a Grant an Owner gave (a
/// named Grant, a role's power cell, a translated opening). False for a machine or a pack, and for a power no
/// declaration in force registers. The Gate hands it to a door that would otherwise ask "is the actor an Owner".
pub fn holds_act_power_at_vault(read: &ReadState, holder: &Holder, power: &Name) -> bool {
    let Some(person) = holder.as_person() else {
        return false;
    };
    let Some(desc) = act_power_descriptor_for_power(read, power) else {
        return is_owner(person, &read.folded.grant, &read.folded.people);
    };
    let chain = ParentChain::default();
    eval_act_power_candidate(read, &desc, person, &Reach::Vault, &chain, false).0
}

/// Non-Owner standing people who currently hold the registered act power `desc` at `(reach, chain)`
/// (via explicit Grant, active `RolePowerChange`, shipped role default, or translated opening),
/// excluding proposal-only holders on writes.
pub fn holders_of_act_power(
    read: &ReadState,
    desc: &core_grant::ActPowerDescriptor,
    reach: &Reach,
    chain: &ParentChain,
    reads_only: bool,
) -> Vec<PersonId> {
    let grant = &read.folded.grant;
    let people = &read.folded.people;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (g, state) in grant.all() {
        if state != core_grant::GrantState::Standing {
            continue;
        }
        let Some(person) = g.holder.as_person() else {
            continue;
        };
        if !seen.insert(person) || is_owner(person, grant, people) || !people.is_in(&person) {
            continue;
        }
        if eval_act_power_candidate(read, desc, person, reach, chain, reads_only).0 {
            out.push(person);
        }
    }
    out.sort();
    out
}

/// The ONE judgement of whether `approver` holds ordinary `power` at `reach` to answer a Check-in
/// ask or sign a `checkin.once_yes` (G1 & G2).
///
/// Reads ONLY the authority log's Grants (`f.grant`), People (`f.people`), role table Setting, and
/// ordinary role presets folded from admitted `ACT_INSTALL` acts (`f.answer_role_table()`) — never
/// `core_pack::Tables`, `VerbTable`, or this machine's local pack presets, verbs, or pins.
///
/// - `at_act == Some(act)`: judges at the signed act's parents (`core_grant::judge_act`, fold).
/// - `at_act == None`: judges live (`core_grant::judge_with`, ladder and Gate signing/resuming).
/// - `allow_proposal == false`: refuses any basis citing a `GrantKind::Proposal`.
#[allow(clippy::too_many_arguments)]
pub fn ordinary_answer_power(
    f: &crate::folded::Folded,
    approver: PersonId,
    power: &Name,
    reach: &Reach,
    chain: &ParentChain,
    at_moment: Moment,
    at_act: Option<&core_grant::ActAt<'_>>,
    allow_proposal: bool,
) -> Option<Allowed> {
    let holder = Holder::person(approver);
    let reach = crate::opening::normalize_reach(*reach);
    let verdict = match at_act {
        Some(act) => core_grant::judge_act(
            &holder,
            power,
            &reach,
            &f.grant,
            f.answer_role_table(),
            &f.people,
            chain,
            at_moment,
            act,
        ),
        None => core_grant::judge_with(
            &holder,
            power,
            &reach,
            &f.grant,
            f.answer_role_table(),
            &f.people,
            chain,
            at_moment,
        ),
    };
    match verdict {
        Verdict::Yes(allowed)
            if allow_proposal || !proposal_grant::cites_proposal_grant(&f.grant, &allowed) =>
        {
            Some(allowed)
        }
        Verdict::Yes(_) | Verdict::No(_) => None,
    }
}

/// Non-Owner standing people who hold ordinary `power` at `(reach, chain)` under
/// [`ordinary_answer_power`] (log Grants, `grant.role_scope` Setting, and admitted `ACT_INSTALL`
/// role presets alone; no local pack catalogue).
pub fn holders_of_ordinary_answer_power(
    f: &crate::folded::Folded,
    power: &Name,
    reach: &Reach,
    chain: &ParentChain,
    now: Moment,
    allow_proposal: bool,
) -> Vec<PersonId> {
    let mut out = BTreeSet::new();
    for (grant, state) in f.grant.all() {
        if state != core_grant::GrantState::Standing {
            continue;
        }
        let Some(person) = grant.holder.as_person() else {
            continue;
        };
        if out.contains(&person) || is_owner(person, &f.grant, &f.people) {
            continue;
        }
        if ordinary_answer_power(f, person, power, reach, chain, now, None, allow_proposal)
            .is_some()
        {
            out.insert(person);
        }
    }
    out.into_iter().collect()
}

fn ordinary_answer_power_with_effective_grant(
    read: &ReadState,
    effective: &core_grant::GrantPart,
    approver: PersonId,
    power: &Name,
    reach: &Reach,
    chain: &ParentChain,
    allow_proposal: bool,
) -> Option<Allowed> {
    let holder = Holder::person(approver);
    let reach = crate::opening::normalize_reach(*reach);
    let verdict = core_grant::judge_with(
        &holder,
        power,
        &reach,
        effective,
        read.folded.answer_role_table(),
        &read.folded.people,
        chain,
        read.times.authority,
    );
    match verdict {
        Verdict::Yes(allowed)
            if allow_proposal || !proposal_grant::cites_proposal_grant(effective, &allowed) =>
        {
            Some(allowed)
        }
        Verdict::Yes(_) | Verdict::No(_) => None,
    }
}

/// Live counterpart to [`ordinary_answer_power`] enforcing live `grant.delegation.max_hops` along
/// `chain` via [`grant_with_max_hops`] while preserving G2 (`read.folded.answer_role_table()`
/// alone; never local pack catalogues).
pub fn ordinary_answer_power_live(
    read: &ReadState,
    approver: PersonId,
    power: &Name,
    reach: &Reach,
    chain: &ParentChain,
    allow_proposal: bool,
) -> Option<Allowed> {
    let effective = grant_with_max_hops(read, chain);
    ordinary_answer_power_with_effective_grant(
        read,
        &effective,
        approver,
        power,
        reach,
        chain,
        allow_proposal,
    )
}

/// Live counterpart to [`holders_of_ordinary_answer_power`] enforcing live
/// `grant.delegation.max_hops` along `chain` (computes [`grant_with_max_hops`] once across all
/// standing non-Owner holders).
pub fn holders_of_ordinary_answer_power_live(
    read: &ReadState,
    power: &Name,
    reach: &Reach,
    chain: &ParentChain,
    allow_proposal: bool,
) -> Vec<PersonId> {
    let effective = grant_with_max_hops(read, chain);
    let mut out = BTreeSet::new();
    for (grant, state) in effective.all() {
        if state != core_grant::GrantState::Standing {
            continue;
        }
        let Some(person) = grant.holder.as_person() else {
            continue;
        };
        if out.contains(&person) || is_owner(person, &effective, &read.folded.people) {
            continue;
        }
        if ordinary_answer_power_with_effective_grant(
            read,
            &effective,
            person,
            power,
            reach,
            chain,
            allow_proposal,
        )
        .is_some()
        {
            out.insert(person);
        }
    }
    out.into_iter().collect()
}

/// Evaluates whether `person` holds ordinary `power` at `(reach, chain)` live to answer a Check-in
/// ask, returning `(holds_power, role)`.
///
/// Uses [`ordinary_answer_power_live`] (G2 + live `grant.delegation.max_hops`) together with live
/// pause checks (`not_paused_after`), and resolves `role` from the authorizing role Grant or,
/// where the power stands on an explicit Grant, from the holder's live standing role Grant
/// (`role_grant_effectively_stands`).
#[allow(clippy::too_many_arguments)]
pub fn eval_ordinary_answer_candidate(
    read: &ReadState,
    person: PersonId,
    power: &Name,
    reach: &Reach,
    chain: &ParentChain,
    after: &Value,
    reads_only: bool,
) -> (bool, Option<Name>) {
    if is_owner(person, &read.folded.grant, &read.folded.people) {
        return (true, None);
    }
    let Some(allowed) = ordinary_answer_power_live(read, person, power, reach, chain, reads_only)
    else {
        return (false, None);
    };
    if not_paused_after(read, &allowed, after).is_err() {
        return (false, None);
    }
    let holder = Holder::person(person);
    let role =
        role_under_standing(read, &allowed, &holder, reach, chain, after, None).or_else(|| {
            read.folded
                .grant
                .standing_of(&holder)
                .into_iter()
                .find(|g| role_grant_effectively_stands(read, g, reach, chain, after, None))
                .and_then(|g| g.role.clone())
        });
    (true, role)
}

/// The ladder of an ask. `pays`: the payer Line says must be asked for the act's pending hold, judged before any hold
/// is written (the hold itself comes after the payer's yes).
fn ladder_for(
    read: &ReadState,
    facts: &WaitFacts,
    power: &Power,
    plan: &AskPlan,
    rows: &ModeRows,
    defaults: &RoleDefaults,
    pays: Option<PersonId>,
) -> Result<Ladder, Refusal> {
    let (grant, people) = (&read.folded.grant, &read.folded.people);
    let rung_wait = int_in_force(read, &core_checkin::keys::RUNG_WAIT_MS, &power.chain)?
        .map_or(u64::MAX, |n| u64::try_from(n).unwrap_or(u64::MAX));
    if let Some(standing) = power.setting_proposal() {
        return setting_proposal::ladder_for_proposal(
            read, facts, power, standing, plan, rows, defaults, pays, rung_wait,
        );
    }
    let at = ReadAt {
        chain: power.chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    let agent_key = &core_checkin::keys::AGENT_RUNG_WAIT_MS;
    // Not set, a rung of agents only waits as a person rung does (`RungWaits::in_force`).
    let agent_wait = match read.tables.keys.get(agent_key) {
        Some(_) => value_in_force(&read.snapshot, &read.tables.keys, agent_key, &at)?.value,
        None => Value::Absent,
    };
    let spawn_parent = if facts.actor.kind == PersonKind::Agent {
        core_run::read_spawn_parent(&read.snapshot, facts.actor.person.0)
    } else {
        None
    };
    let seats = match power.place.project {
        Axis::One(p) => core_project::read_seats(&read.snapshot, &ProjectId(p)),
        Axis::Whole => None,
    };
    let is_act_power =
        power.act_power_route.is_some() || core_grant::verb_of_act_power(&power.power).is_some();
    let act_desc = is_act_power
        .then(|| act_power_descriptor_for_power(read, &power.power))
        .flatten();
    let holders = if is_act_power {
        match &act_desc {
            Some(desc) => holders_of_act_power(
                read,
                desc,
                &facts.act.reach,
                &power.chain,
                facts.act.reads_only,
            ),
            None => Vec::new(),
        }
    } else {
        holders_of_ordinary_answer_power_live(
            read,
            &power.power,
            &facts.act.reach,
            &power.chain,
            facts.act.reads_only,
        )
    };
    let all_owners = owners(grant, people);
    let mut named: BTreeSet<PersonId> = holders.iter().chain(all_owners.iter()).copied().collect();
    if let Some(s) = &seats {
        named.extend(s.lead);
        named.extend(s.board.iter().copied());
    }
    if let Some(sp) = &spawn_parent {
        named.insert(PersonId(sp.parent));
    }
    let non_act_pause =
        (!is_act_power).then(|| pause_after(read, &power.chain).unwrap_or(Value::Absent));
    let mut candidates = BTreeMap::new();
    for p in named {
        let owner_flag = is_owner(p, grant, people);
        let (holds_power, role) = if is_act_power {
            if owner_flag {
                (true, None)
            } else {
                match &act_desc {
                    Some(desc) => eval_act_power_candidate(
                        read,
                        desc,
                        p,
                        &facts.act.reach,
                        &power.chain,
                        facts.act.reads_only,
                    ),
                    None => (false, None),
                }
            }
        } else {
            let after = non_act_pause.as_ref().unwrap_or(&Value::Absent);
            eval_ordinary_answer_candidate(
                read,
                p,
                &power.power,
                &facts.act.reach,
                &power.chain,
                after,
                facts.act.reads_only,
            )
        };
        let actor = core_checkin::Actor {
            person: p,
            kind: people.kind(&p).unwrap_or(PersonKind::Agent),
            role,
            is_owner: owner_flag,
        };
        candidates.insert(p, Candidate { actor, holds_power });
    }
    let values = LadderValues {
        spawn_parent,
        companion_of: people.companion_of(&facts.actor.person),
        seats: seats.as_ref(),
        pays,
        holders,
        owners: all_owners,
        affected: Vec::new(),
        candidates: &candidates,
    };
    let mut never: BTreeSet<Id> = [facts.actor.person.0].into_iter().collect();
    never.extend(proposal_grant::proposal_holders(grant, &power.allowed));
    never.extend(facts.never_answers.iter().copied());
    Ok(ladder_with_waits(
        plan.to,
        &values,
        &facts.act,
        &never,
        rows,
        defaults,
        &power.chain,
        RungWaits::in_force(rung_wait, &agent_wait),
    ))
}

// ---------------------------------------------------------------------------------------------
// (i) Line: does money need a hold
// ---------------------------------------------------------------------------------------------

/// What Line says of the money of an act, with the values a hold needs.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Money {
    /// The verb makes no money leave and quotes nothing.
    None,
    /// Line says the quoted effect needs no hold.
    NoHold(NoHoldBecause),
    /// A hold before the effect, by the line's issuer, with the cap in force, for the proved caller
    /// `person` (Line judges the payer and the caller's maximum from it, [`payer_caller`]).
    Hold {
        line: LineRow,
        amount: u64,
        unit: Name,
        cap: Cap,
        person: Id,
    },
}

/// Whether a standing Grant naming `line_id` traces to `payer` or a current Owner.
fn line_naming_traces_to_payer_or_owner(
    grants: &core_grant::GrantPart,
    owners: &[PersonId],
    now: Moment,
    line_id: Id,
    grant_id: core_grant::GrantId,
    payer: Id,
    seen: &mut BTreeSet<core_grant::GrantId>,
) -> bool {
    if !seen.insert(grant_id) {
        return false;
    }
    let Some((grant, state)) = grants.grant(&grant_id) else {
        return false;
    };
    if state != core_grant::GrantState::Standing
        || core_grant::lapse_due(grants, &grant_id, now)
        || !grant.line_maxima.contains_key(&line_id)
    {
        return false;
    }
    match grant.giver {
        core_grant::Giver::Person(giver) => {
            if giver.0 == payer || owners.contains(&giver) {
                return true;
            }
            if let Some(parent) = grant.parent
                && line_naming_traces_to_payer_or_owner(
                    grants, owners, now, line_id, parent, payer, seen,
                )
            {
                return true;
            }
            grants
                .standing_of(&Holder::person(giver))
                .into_iter()
                .filter(|g| g.line_maxima.contains_key(&line_id))
                .any(|g| {
                    line_naming_traces_to_payer_or_owner(
                        grants, owners, now, line_id, g.id, payer, seen,
                    )
                })
        }
        core_grant::Giver::Build { .. } | core_grant::Giver::Root => false,
    }
}

/// The payers' permission the Gate proved for one caller (`person`), from that caller's own
/// standing Grants under `power` alone: never from a pack's or another holder's Grant on the way,
/// never from a build default Grant, and only when the line naming traces to the line's payer of
/// today or a current Owner.
pub fn payer_permission(read: &ReadState, person: Id, power: &Power) -> PayerPermission {
    let grants = &read.folded.grant;
    let now = read.times.authority;
    let mut own_under = Vec::new();
    let mut own_maxima = BTreeMap::new();
    for under in &power.allowed.under {
        if under.holder.id != person {
            continue;
        }
        let Some(grant_id) = under.basis.grant() else {
            continue;
        };
        let Some((grant, state)) = grants.grant(&grant_id) else {
            continue;
        };
        if state != core_grant::GrantState::Standing
            || core_grant::lapse_due(grants, &grant_id, now)
        {
            continue;
        }
        own_under.push(under.clone());
        for (&line_id, &most) in &grant.line_maxima {
            own_maxima
                .entry(line_id)
                .and_modify(|m: &mut u64| *m = (*m).min(most))
                .or_insert(most);
        }
    }
    let own = Allowed {
        under: own_under,
        line_maxima: own_maxima,
    };
    let owners = read.folded.owners();
    let mut permission = PayerPermission::new();
    for (line_id, giver) in own.line_givers(grants) {
        let core_grant::Giver::Person(giver_person) = giver else {
            continue;
        };
        let Some(line) = read_line(&read.snapshot, &LineId(line_id)) else {
            continue;
        };
        if giver_person.0 == line.payer || owners.contains(&giver_person) {
            permission.insert(line.line, line.payer);
            continue;
        }
        let traces = own
            .under
            .iter()
            .filter_map(|u| u.basis.grant())
            .any(|grant_id| {
                let mut seen = BTreeSet::new();
                line_naming_traces_to_payer_or_owner(
                    grants, owners, now, line_id, grant_id, line.payer, &mut seen,
                )
            });
        if traces {
            permission.insert(line.line, line.payer);
        }
    }
    permission
}

/// Line's caller for the hold of one act: the proved caller alone (an agent is its own person, a
/// nested call's first caller), with the merged maxima of every holder on the way, which only tighten.
pub fn payer_caller<'a>(
    person: Id,
    permission: &'a PayerPermission,
    power: &'a Power,
) -> Caller<'a> {
    Caller {
        person,
        permission,
        maxima: &power.allowed.line_maxima,
    }
}

/// The refusal of a hold on another payer's line: it names the payer to ask; nothing is held.
// TRIAL[join-payer-rung]: the read side asks the payer ([`payer_to_ask_for`], [`does_it_wait_paying`]) and does not yet read that yes as the permission of the one hold; the Gate's call door hands [`does_it_wait_paying`] no payer and calls [`money`], so there an act on another payer's line ends refused with the payer named, and no ask is opened.
pub fn payer_must_be_asked(payer: &Id, line: &LineId) -> Refusal {
    Refusal::new(
        core_line::words::PAYER_MUST_BE_ASKED,
        format!(
            "the line {} is paid by {payer}: ask that payer; nothing is held",
            line.0
        ),
    )
}

/// Whether the quoted effect needs a hold at all (Line's `needs_hold`), and the values the hold
/// needs: the cap in force (Line's `cap_in_force`) and the proved caller. A line of another payer
/// whose permission does not stand is refused here, before anything is written (Line's `judge_payer`).
// TRIAL[gate-g3-19]: nothing says when an effect runs on one of the owner's own machines, so the line's payer is always the one charged and `Charged::OwnersOwnMachine` is never handed in.
pub fn money(
    read: &ReadState,
    verb: &VerbDecl,
    input: &InputRead,
    actor: &ProvedActor,
    power: &Power,
) -> Result<Money, Refusal> {
    let permission = payer_permission(read, actor.holder().id, power);
    match money_and_payer(read, verb, input, actor, power, &permission)? {
        (Money::Hold { line, .. }, Some(payer)) => Err(payer_must_be_asked(&payer.0, &line.line)),
        (money, _) => Ok(money),
    }
}

/// The payer Line says must be asked before this act's hold (`PayerVerdict::AskPayer`), read with nothing written:
/// `None` when the act needs no hold, the caller pays the line, or the payer's permission stands. The Gate's door
/// hands it to [`does_it_wait_paying`] before it takes any hold.
pub fn payer_to_ask_for(
    read: &ReadState,
    verb: &VerbDecl,
    input: &InputRead,
    actor: &ProvedActor,
    power: &Power,
) -> Result<Option<PersonId>, Refusal> {
    let permission = payer_permission(read, actor.holder().id, power);
    Ok(money_and_payer(read, verb, input, actor, power, &permission)?.1)
}

/// What Line says of the money of an act, and the payer to ask first when the hold is on another payer's line.
fn money_and_payer(
    read: &ReadState,
    verb: &VerbDecl,
    input: &InputRead,
    actor: &ProvedActor,
    power: &Power,
    permission: &PayerPermission,
) -> Result<(Money, Option<PersonId>), Refusal> {
    let judged = money_judged(read, verb, input, actor, power, permission)?;
    Ok((judged.money, judged.ask))
}

struct MoneyJudged {
    money: Money,
    ask: Option<PersonId>,
}

fn money_judged(
    read: &ReadState,
    verb: &VerbDecl,
    input: &InputRead,
    actor: &ProvedActor,
    power: &Power,
    permission: &PayerPermission,
) -> Result<MoneyJudged, Refusal> {
    let none = |money| Ok(MoneyJudged { money, ask: None });
    let Some(m) = &input.money else {
        return none(Money::None);
    };
    let line = match m.line {
        LineRead::Line(id) => match read_line(&read.snapshot, &LineId(id)) {
            Some(line) => line,
            None => {
                return refuse(
                    words::LINE_UNKNOWN,
                    format!("the line {id} is not on this machine"),
                );
            }
        },
        // The line of the act's place in the quote's unit: at the place, or the nearest above it along the chain (Line's lookup).
        LineRead::OfPlace => match line_of_place(
            &read.snapshot,
            &input.place,
            &power.chain.ancestors,
            &m.unit,
        )? {
            Some(line) => line,
            None => {
                return refuse(
                    words::NO_LINE_OF_PLACE,
                    format!(
                        "the verb pays from the line of its place, and no line in {} is at that place or above it",
                        m.unit
                    ),
                );
            }
        },
        LineRead::OfPlaceIfPresent => match line_of_place(
            &read.snapshot,
            &input.place,
            &power.chain.ancestors,
            &m.unit,
        )? {
            Some(line) => line,
            None => return none(Money::None),
        },
    };
    let amount = match &m.amount {
        Amount::Given(a) => *a,
        Amount::Setting(key) => {
            let n = int_in_force(read, key, &power.chain)?;
            match n.and_then(|n| u64::try_from(n).ok()) {
                Some(a) => a,
                None => {
                    return refuse(
                        words::AMOUNT_UNREADABLE,
                        format!("the amount in {key} is not a whole number"),
                    );
                }
            }
        }
    };
    match needs_hold(
        line.unit.class,
        Charged::Payer(line.payer),
        verb.can_make_money_leave(),
    ) {
        HoldNeed::NoHold(why) => none(Money::NoHold(why)),
        HoldNeed::Hold { .. } => {
            let person = actor.holder().id;
            let ask = core_checkin::payer_to_ask(&judge_payer(
                &payer_caller(person, permission, power),
                &line,
            ));
            let cap = cap_in_force(&read.snapshot, &read.tables.keys, &line)?;
            Ok(MoneyJudged {
                money: Money::Hold {
                    line,
                    amount,
                    unit: m.unit.clone(),
                    cap,
                    person,
                },
                ask,
            })
        }
    }
}

// ---------------------------------------------------------------------------------------------
// One call judged, and judged again at the write
// ---------------------------------------------------------------------------------------------

/// The facts fetched and judged for one call: who acted, for whom, where, under which Grants, with
/// which Settings in force, what it may see, whether it waits, and its money.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged {
    pub call: CallId,
    pub verb: VerbDecl,
    /// The pack that declared the verb (`core` for the core's own).
    pub owner: Name,
    pub actor: ProvedActor,
    pub for_whom: Holder,
    pub input: InputRead,
    pub power: Power,
    pub settings: SettingsInForce,
    /// One reader per holder on the way, the actor first: the view is narrowed to all of them.
    pub readers: Vec<Reader>,
    pub audience: Audience,
    pub wait: Waits,
    pub money: Money,
    pub times: Times,
    /// The store commit the judgement read.
    pub seq: u64,
}

impl Judged {
    /// The ids of the Grants the act ran under, for the receipt.
    pub fn under(&self) -> Vec<Id> {
        self.power
            .allowed
            .under
            .iter()
            .filter_map(|u| u.basis.grant())
            .map(|g| g.0)
            .collect()
    }

    pub(crate) fn body_of(&self) -> BodyOf {
        if self.owner == core_pack::CORE {
            BodyOf::Core
        } else {
            BodyOf::Pack(self.owner.clone())
        }
    }

    /// The narrowed view the body reads through, over `read` (the newest snapshot): narrowed to
    /// every holder on the way, and to the audience when the verb shows to others.
    pub fn view(&self, read: &ReadState) -> NarrowedView {
        self.view_of(read, self.body_of(), &self.audience.readers)
    }

    /// The narrowed view over `read` as the pack `pack` would see it for this act's exact readers
    /// (every holder on the way and the audience).
    pub fn pack_view(&self, read: &ReadState, pack: Name) -> NarrowedView {
        self.view_of(read, BodyOf::Pack(pack), &self.audience.readers)
    }

    /// The view of the act's CALLER over `read`: the view the body of `by_pack`, the pack whose body made the call,
    /// read in its own act: narrowed to every holder on the way (`readers`), with no audience: neither this verb's own
    /// nor an outer act's. With no such pack, the act's own view. It can NOT give a row the calling pack's body
    /// is not given, whatever the called verb's own body may read.
    pub fn callers_view(&self, read: &ReadState, by_pack: Option<&Name>) -> NarrowedView {
        match by_pack {
            Some(pack) => self.view_of(read, BodyOf::Pack(pack.clone()), &[]),
            None => self.view(read),
        }
    }

    fn view_of(&self, read: &ReadState, body: BodyOf, audience: &[Reader]) -> NarrowedView {
        let mut readers = self.readers.iter().cloned();
        let caller = readers.next().unwrap_or_else(|| {
            Reader::Value(ScopeValue::nothing(
                self.actor.holder().id,
                self.times.authority,
            ))
        });
        let mut others: Vec<Reader> = readers.collect();
        others.extend(audience.iter().cloned());
        let judges: Vec<bool> = self
            .power
            .holders
            .iter()
            .map(|holder| holder.kind != HolderKind::Pack)
            .collect();
        let packs: Vec<bool> = self
            .power
            .holders
            .iter()
            .map(|holder| holder.kind == HolderKind::Pack)
            .collect();
        let own_pack_alone = match &body {
            BodyOf::Pack(pack) => {
                let own = pack_holder(pack);
                audience.is_empty()
                    && !self.power.holders.is_empty()
                    && self.power.holders.iter().all(|holder| *holder == own)
            }
            BodyOf::Core => false,
        };
        let view = NarrowedView::new(read, body.clone(), caller, others)
            .written_by(self.writer(read))
            .judging_writes_by(&judges)
            .with_packs_on_the_way(&packs)
            .with_own_pack_alone(own_pack_alone);
        if matches!(body, BodyOf::Pack(_)) {
            view.kept_rows_from(self.input.place)
        } else {
            view
        }
    }

    /// Who writes in this act, as Memory's content trust reads it (persona's need W1): the proved actor's id (the id
    /// the Gate stamps), with its class from People's part: a human, an agent. A machine, a pack under its own
    /// Grant (its own job, an outcome told, a hearing) and a person People's part does not hold write as outside
    /// the vault's people. The rule of the core's own bodies (`core_body::part_a::writer_of`), for a pack's door.
    fn writer(&self, read: &ReadState) -> core_rows::memory::Writer {
        use core_rows::memory::WriterClass;
        let actor = self.actor.holder();
        let class = match actor
            .as_person()
            .and_then(|person| read.folded.people.kind(&person))
        {
            Some(PersonKind::Human) => WriterClass::Human,
            Some(PersonKind::Agent) => WriterClass::Agent,
            None => WriterClass::Outside,
        };
        core_rows::memory::Writer {
            id: actor.id,
            class,
        }
    }

    /// The one context the body is called with (DESIGN.md 4.3 item 2).
    pub fn context(&self) -> ActContext {
        ActContext {
            actor: self.actor.holder(),
            for_whom: self.for_whom,
            place: self.input.place,
            settings: self.settings.clone(),
            at: self.times.recording,
            act: self.call.0,
            // TRIAL[seam-T13]: the field is still the plain `ScopeValue`; it becomes the sealed `core_rows::scope::ReaderScope` (`ScopeSeal::sealed` of this same value) once Memory gives its reads by kind, by place, by time and of a document for a sealed scope: the core's Memory bodies read by those four, and a sealed scope has only `narrowed::scoped`'s read of a row, of rows, a count and the search.
            scope: self.reader_value(),
        }
    }

    /// The scope of this act's reader, from proved facts (card T13): the caller's value, met with every other holder
    /// on the way and every reader of the audience, so it admits a row exactly when each of them does (Scope's
    /// `met_into_one`). A reader over every world (an Owner; a holder of the read power over the whole vault) has
    /// its value made over the world of the act's place, as the view makes it for each row.
    fn reader_value(&self) -> ScopeValue {
        let mut readers = self.readers.iter();
        let Some(caller) = readers.next() else {
            return ScopeValue::nothing(self.actor.holder().id, self.times.authority);
        };
        let is_core = self.owner == core_pack::CORE;
        let project = |r: &Reader| {
            if is_core {
                r.value_for_core_context(&self.input.place)
            } else {
                r.value_for_place_fail_closed(None, &self.input.place)
            }
        };
        let others: Vec<ScopeValue> = readers.chain(&self.audience.readers).map(project).collect();
        core_scope::reader::met_into_one(&project(caller), &others)
    }
}

/// True when the meet of every act holder reader, every audience reader, and every launch-time
/// frozen reader of `run_sight` holds at least one sight overlapping `place` (and, when
/// `run_sight` carries an explicit place cut, overlapping at least one cut place as a triple
/// intersection `sight.place ∩ place ∩ outer`), valued over `place.world`.
pub fn effective_readers_cover_place_under_sight(
    readers: &[Reader],
    audience: &[Reader],
    run_sight: Option<&crate::view::run_sight::RunSight>,
    place: &Place,
) -> bool {
    let Some((caller, rest)) = readers.split_first() else {
        return false;
    };
    let frozen_readers: Vec<Reader> = run_sight
        .map(|rs| {
            rs.frozen_readers
                .iter()
                .map(crate::view::run_sight::FrozenReader::as_reader)
                .collect()
        })
        .unwrap_or_default();
    let has_narrowed = readers.iter().any(Reader::has_narrowed_grants)
        || audience.iter().any(Reader::has_narrowed_grants)
        || frozen_readers.iter().any(Reader::has_narrowed_grants);
    let worlds = BTreeSet::from([place.world]);
    let mut others = Vec::with_capacity(rest.len() + audience.len() + frozen_readers.len());
    let project = |r: &Reader| {
        if has_narrowed {
            r.scope_for_overlap_candidates(place)
        } else {
            r.value_over(&worlds)
        }
    };
    for r in rest
        .iter()
        .chain(audience.iter())
        .chain(frozen_readers.iter())
    {
        others.push(project(r));
    }
    let met = core_scope::reader::met_into_one(&project(caller), &others);
    let every_reader_admits = |overlap: &Place| {
        if !has_narrowed {
            return true;
        }
        let caller_exact = caller.scope_admitting_place_overlap(None, overlap);
        let rest_exact: Vec<ScopeValue> = rest
            .iter()
            .chain(audience.iter())
            .chain(frozen_readers.iter())
            .map(|r| r.scope_admitting_place_overlap(None, overlap))
            .collect();
        let exact = core_scope::reader::met_into_one(&caller_exact, &rest_exact);
        !exact.sights.is_empty()
    };
    match run_sight.and_then(|rs| rs.places.as_ref()) {
        None => met.sights.iter().any(|s| {
            s.place
                .stricter(place)
                .is_some_and(|overlap| every_reader_admits(&overlap))
        }),
        Some(allowed) => met.sights.iter().any(|s| {
            s.place.stricter(place).is_some_and(|overlap| {
                allowed.iter().any(|outer| {
                    overlap
                        .stricter(outer)
                        .is_some_and(|triple| every_reader_admits(&triple))
                })
            })
        }),
    }
}

/// True when the meet of every act holder reader and every audience reader holds at least one
/// sight overlapping `place` (`stricter(place).is_some()`), valued over `place.world`.
pub fn effective_readers_cover_place(
    readers: &[Reader],
    audience: &[Reader],
    place: &Place,
) -> bool {
    effective_readers_cover_place_under_sight(readers, audience, None, place)
}

/// Runs (a) to (i) in order for one call and gives the facts as one value. `model` is the port of
/// the model that says sure or unsure (`None`: the port is empty, so it asks); `route` is the route
/// a call that leaves would take; `public` the places whose public rows anyone may be shown.
// TRIAL[gate-g3-22]: the fixed `CallReq` carries no challenge; the Gate must make one per call (People: "the challenge of a proof is the Gate's") and hand it in here.
// TRIAL[gate-g3-23]: no notion says which places are public (scope-7); a contact's value is made from the places handed in.
#[allow(clippy::too_many_arguments)]
pub(crate) fn judge_call(
    read: &ReadState,
    req: &CallReq,
    origin: &Origin,
    challenge: &Challenge,
    model: Option<&dyn DecisionModel>,
    route: Option<&Route>,
    public: &[Place],
) -> Result<Judged, Refusal> {
    judge_call_with_contributors(read, req, origin, challenge, model, route, public, &[])
        .map(|(judged, _)| judged)
}

/// Runs (a) to (i) in order for one call with accumulated contributor subjects from the active
/// call/run-cut context, returning both [`Judged`] and truthful [`core_checkin::ContributorEvaluation`].
#[allow(clippy::too_many_arguments)]
pub fn judge_call_with_contributors(
    read: &ReadState,
    req: &CallReq,
    origin: &Origin,
    challenge: &Challenge,
    model: Option<&dyn DecisionModel>,
    route: Option<&Route>,
    public: &[Place],
    contributors: &[core_checkin::ContributorSubject],
) -> Result<(Judged, core_checkin::ContributorEvaluation), Refusal> {
    let Some(row) = read.verbs.get(&req.verb) else {
        return refuse(
            crate::words::NO_SUCH_VERB,
            format!("no verb {} is in the table of verbs", req.verb),
        );
    };
    let verb = row.entry.decl.clone();
    copy_may_act(read, &verb)?;
    let actor = prove_actor(read, req, origin, challenge)?;
    let input = read_input(&verb, req)?;
    let power = judge_power_of_call_at(read, &verb, &actor, origin, req.for_whom, &input)?;
    let for_whom = req.for_whom.unwrap_or_else(|| actor.holder());
    let person = Some(for_whom)
        .filter(|h| h.kind == HolderKind::Person)
        .map(|h| h.id);
    let settings = settings_in_force(read, &row.owner, &power.chain, person)?;
    let readers: Vec<Reader> = power
        .holders
        .iter()
        .map(|h| scope_of(read, h, &power.role_table))
        .collect();
    let audience = audience_and_route(read, &verb, &input, &power.role_table, route, public)?;
    if row
        .entry
        .marks
        .contains(&core_pack_api::VerbMark::RequiresReadSight)
        && !effective_readers_cover_place(&readers, &audience.readers, &input.place)
    {
        return refuse(
            core_grant::words::MISSING_POWER,
            "the readers of this act lack read sight at its place",
        );
    }
    let facts = wait_facts_reaching(
        read,
        req.call,
        &verb,
        &req.input,
        &actor,
        &power,
        &BTreeSet::new(),
        req.for_whom,
    );
    // The payer of the pending hold is judged before the wait, so that the payer's own answer is asked first; an act
    // that waits holds nothing yet, and its money is judged again when it is resumed.
    let pays = payer_to_ask_for(read, &verb, &input, &actor, &power)?;
    let wants_model = reads_a_model(read, &facts, &power)
        || (!facts.act.reads_only && contributors.iter().any(|c| c.mode == Mode::AskWhenUnsure));
    let answer = model
        .filter(|_| wants_model)
        .map(|m| m.answer(&sureness_question(&facts.act, &facts.actor)));
    let (wait, eval) =
        does_it_wait_with_contributors(read, &facts, &power, answer.as_ref(), pays, contributors)?;
    let money = match (&wait, pays) {
        (Waits::Ask { plan, .. }, Some(payer))
            if plan.to == core_checkin::AskTo::Ladder
                || plan.to == core_checkin::AskTo::Payer(payer) =>
        {
            Money::None
        }
        _ => money(read, &verb, &input, &actor, &power)?,
    };
    let mut judged = Judged {
        call: req.call,
        verb,
        owner: row.owner.clone(),
        actor,
        for_whom,
        input,
        power,
        settings,
        readers,
        audience,
        wait,
        money,
        times: read.times,
        seq: read.snapshot.seq(),
    };
    judged.project_fork_choice(read, |view| view)?;
    Ok((judged, eval))
}

/// The short judgement again, on a newer read state, just before the commit (GA-2: "The power is
/// live at the moment of the write, not only at the call"): the copy, the actor's standing, every
/// machine on the way, GR-8, and Grant's judgement with the newer fold, role table and chain, at
/// the newer authority moment. Its yes is what the commit cites.
pub fn judge_again(read: &ReadState, judged: &Judged) -> Result<Allowed, Refusal> {
    setting_proposal::forbid_direct_commit(judged)?;
    let ended = |why: String| Refusal::new(crate::words::POWER_ENDED, why);
    if read.snapshot.seq() < judged.seq {
        return refuse(
            words::READ_STATE_OLDER,
            "the read state is older than the one the act was judged on",
        );
    }
    copy_may_act(read, &judged.verb)?;
    let people = &read.folded.people;
    match &judged.actor {
        ProvedActor::Person(p) => {
            if !people.is_in(&p.person) {
                return Err(ended("the actor is not in the vault any more".into()));
            }
            if let core_people::ProofKind::Key { key, .. } = p.kind
                && people.person_of_key(&key) != Some(p.person)
            {
                return Err(ended(
                    "the key the actor was proved by no longer speaks for it".into(),
                ));
            }
        }
        ProvedActor::Pack(pack) => {
            if !read.tables.pins.iter().any(|p| &p.name == pack) {
                return Err(ended(format!("the pack {pack} is not installed any more")));
            }
        }
        ProvedActor::Machine(_) | ProvedActor::Carried { .. } => {}
        // The invitation is the power: it must still wait for this person at the write.
        ProvedActor::Invitee { invitation, .. } => {
            return invitation_power(read, &judged.verb, invitation, judged.actor.holder())
                .map_err(|r| ended(r.why));
        }
    }
    if judged
        .power
        .holders
        .iter()
        .any(|h| !core_machine::pairing::holder_stands(&read.folded.machine, h))
    {
        return Err(ended(
            "a machine on the way is not in the vault any more".into(),
        ));
    }
    let chain = parent_chain_of(read, &judged.power.place)?;
    let role_table = role_table_in_force(read, &chain)?;
    // Verify every row version observed during branch selection still stands at commit.
    for (key, version) in &judged.power.bound_selection {
        if read.snapshot.get(key).map(|r| r.version()) != Some(*version) {
            return Err(ended(
                "a row that selected this act's branch changed before commit".into(),
            ));
        }
    }
    // A face or rename write can never fall back to Grants, even if the power is inconsistent.
    let allowed = if rename::is_rename_rule_verb(&judged.verb.name) {
        rename::recheck_at_write(read, judged, &role_table, &chain, &ended)?
    } else if stands_on_its_holder(&judged.power) {
        recheck_holder_itself(read, judged, &ended)?
    } else if let Some(ap_route) = &judged.power.act_power_route {
        let desc = read
            .folded
            .act_power_descriptor(&read.tables, &judged.verb.name)
            .filter(|d| *d.branch_power() == judged.power.power)
            .ok_or_else(|| ended("the act power declaration is no longer active".into()))?;
        let after = pause_after(read, &chain).map_err(|r| ended(r.why))?;
        let machine_reach = match agent_reach_of(read, &judged.power.holders) {
            AgentReach::Acts => core_grant::AgentReach::Acts,
            AgentReach::Proposes => core_grant::AgentReach::Proposes,
        };
        let route = match ap_route {
            ActPowerJudgedRoute::Direct {
                direct_owner_eligible,
            } => core_grant::ActPowerRoute::Direct {
                direct_owner_eligible: *direct_owner_eligible
                    && matches!(&judged.actor, ProvedActor::Person(p) if live_owner_grade(read, p)),
                machine_reach,
                run_grants: None,
            },
            ActPowerJudgedRoute::NestedNonForwarded { for_self } => {
                core_grant::ActPowerRoute::NestedNonForwarded {
                    holders: &judged.power.holders,
                    for_self: *for_self,
                    machine_reach,
                    run_grants: None,
                }
            }
            ActPowerJudgedRoute::Forwarded => core_grant::ActPowerRoute::Forwarded {
                holders: &judged.power.holders,
                machine_reach,
                run_grants: None,
            },
            ActPowerJudgedRoute::CarriedOrForAnother => {
                core_grant::ActPowerRoute::CarriedOrForAnother {
                    holders: &judged.power.holders,
                    machine_reach,
                    run_grants: None,
                }
            }
        };
        let query = core_grant::ActPowerQuery {
            descriptor: &desc,
            holder: judged.actor.holder(),
            reach: &judged.power.reach,
            chain: &chain,
            route,
            context: core_grant::ActPowerContext::Live {
                authority_now: read.times.authority,
                recording_now: read.times.recording,
                pause_after: &after,
                last_use_of: &|id| core_grant::access::last_use_of(&read.snapshot, id),
            },
            role_presets: Some(read.verbs.role_presets()),
        };
        let fresh = judge_act_power_with_max_hops(read, &chain, &query)
            .into_result()
            .map_err(|r| {
                ended(format!(
                    "the act power was not live at the write ({}): {}",
                    r.word, r.why
                ))
            })?;
        if judged.verb.is_write() && !judged.power.is_proposal_grant() && fresh.proposal_only {
            return Err(ended(
                "the write now stands on a proposal Grant and must wait as a proposal".into(),
            ));
        }
        fresh.under
    } else {
        let verdict = judge_all_with_max_hops(
            read,
            &judged.power.asked,
            &judged.power.power,
            &judged.power.reach,
            &role_table,
            &chain,
        );
        let allowed = match verdict {
            Verdict::Yes(a) => a,
            Verdict::No(r) => {
                return Err(ended(format!(
                    "the power was not live at the write ({}): {}",
                    r.word, r.why
                )));
            }
        };
        // Card T13 at the write as at the call: a pack's Grant counts only for the content hash in force NOW, so the commit
        // never cites a Grant the first judgement would have set aside.
        let live_err = |r: Refusal| {
            ended(format!(
                "the power was not live at the write ({}): {}",
                r.word, r.why
            ))
        };
        let allowed = packs_grants_count(
            read,
            &judged.actor,
            &judged.power.asked,
            &judged.power.power,
            &judged.power.reach,
            &role_table,
            &chain,
            allowed,
        )
        .map_err(live_err)?;
        not_paused(read, &allowed, &chain).map_err(live_err)?;
        if let Some(key) = judged
            .verb
            .power
            .as_str()
            .strip_prefix("setting.key.")
            .and_then(|k| Name::parse(k).ok())
        {
            let fresh_power = Power {
                chain: chain.clone(),
                ..judged.power.clone()
            };
            may_change_key(read, &judged.actor, &fresh_power, &key).map_err(live_err)?;
        }
        allowed
    };
    if judged.power.agent == AgentReach::Acts
        && judged.verb.is_write()
        && agent_reach_of(read, &judged.power.holders) == AgentReach::Proposes
    {
        return Err(ended("the agent no longer reaches this machine".into()));
    }
    // A fill (its power says so, as below): the packs on the way still reach its place at the write.
    if let ([filler], true) = (
        judged.power.asked.as_slice(),
        judged.power.on_the_way.is_some(),
    ) {
        packs_on_the_way_reach(
            read,
            &judged.power.holders,
            filler,
            &judged.power.reach,
            &role_table,
            &chain,
        )
        .map_err(|r| ended(r.why))?;
    }
    let allowed = match &judged.power.on_the_way {
        // A fill: the holders on the way hold, at the write too, the power they called the port under.
        Some(way) => judge_on_the_way(read, &judged.actor, way, &role_table, &chain)
            .map(|way| way.merged_with(allowed))
            .map_err(|r| {
                ended(format!(
                    "the power of a holder on the way was not live at the write ({}): {}",
                    r.word, r.why
                ))
            })?,
        None => allowed,
    };
    proposal_grant::recheck_at_write(read, judged, &allowed)?;
    Ok(allowed)
}

// ---------------------------------------------------------------------------------------------
// P10: Disclosure profile, contributor basis, open point registry, revocation epochs, and
// transport/place/consent separation.
// ---------------------------------------------------------------------------------------------

/// Reads `scope.disclosure_profile` live at the vault; defaults and fails closed to
/// [`core_scope::disclosure::DisclosureProfile::MeetAllReaders`].
pub fn disclosure_profile_in_force(read: &ReadState) -> core_scope::disclosure::DisclosureProfile {
    use core_scope::disclosure::DisclosureProfile;
    let Ok(in_force) = value_in_force(
        &read.snapshot,
        &read.tables.keys,
        &core_scope::KEY_DISCLOSURE_PROFILE,
        &ReadAt::vault(),
    ) else {
        return DisclosureProfile::MeetAllReaders;
    };
    if !matches!(
        in_force.standing,
        core_setting::SlotStanding::Empty | core_setting::SlotStanding::Settled
    ) {
        return DisclosureProfile::MeetAllReaders;
    }
    in_force
        .value
        .as_text()
        .and_then(|t| DisclosureProfile::parse(t).ok())
        .unwrap_or(DisclosureProfile::MeetAllReaders)
}

/// Reads `scope.contributor_basis` live at the vault; defaults and fails closed to
/// [`core_checkin::ContributorBasis::Contributors`].
pub fn contributor_basis_in_force(read: &ReadState) -> core_checkin::ContributorBasis {
    use core_checkin::ContributorBasis;
    let Ok(in_force) = value_in_force(
        &read.snapshot,
        &read.tables.keys,
        &core_scope::KEY_CONTRIBUTOR_BASIS,
        &ReadAt::vault(),
    ) else {
        return ContributorBasis::Contributors;
    };
    if !matches!(
        in_force.standing,
        core_setting::SlotStanding::Empty | core_setting::SlotStanding::Settled
    ) {
        return ContributorBasis::Contributors;
    }
    in_force
        .value
        .as_text()
        .and_then(ContributorBasis::parse)
        .unwrap_or(ContributorBasis::Contributors)
}

/// Reads `scope.wake_stranger_mode` live across Vault, Project, and Circle for `area` without
/// consulting any role switch; defaults and fails closed to [`core_scope::WakeStrangerMode::Hold`].
pub fn wake_stranger_mode_in_force(
    read: &ReadState,
    area: &Place,
    circle_override: Option<&core_setting::SettingPlace>,
) -> core_scope::WakeStrangerMode {
    use core_scope::WakeStrangerMode;
    let parse_val = |v: &Value| v.as_text().and_then(WakeStrangerMode::parse);
    if let Some(circle_place) = circle_override
        && let Some(row) = read.snapshot.get(&core_setting::value_row_key(
            &core_scope::KEY_WAKE_STRANGER_MODE,
            circle_place,
        ))
    {
        let Some(vrow) = row.read::<core_setting::ValueRow>() else {
            return WakeStrangerMode::Hold;
        };
        match (vrow.standing, &vrow.value) {
            (core_setting::SlotStanding::Settled, core_setting::RowValue::Set(Value::Absent))
            | (core_setting::SlotStanding::Empty, _) => {
                // Cleanly cleared/empty Circle slot: fall through to Vault/Project lookup.
            }
            (core_setting::SlotStanding::Settled, core_setting::RowValue::Set(val)) => {
                return parse_val(val).unwrap_or(WakeStrangerMode::Hold);
            }
            _ => {
                // Conflicted, pending, held, or unreadable Circle slot fails closed immediately.
                return WakeStrangerMode::Hold;
            }
        }
    }
    let chain = parent_chain_of(read, area).unwrap_or_else(|_| ParentChain::alone(*area));
    let at = ReadAt {
        chain,
        ..ReadAt::vault()
    };
    let Ok(in_force) = value_in_force(
        &read.snapshot,
        &read.tables.keys,
        &core_scope::KEY_WAKE_STRANGER_MODE,
        &at,
    ) else {
        return WakeStrangerMode::Hold;
    };
    if !matches!(
        in_force.standing,
        core_setting::SlotStanding::Empty | core_setting::SlotStanding::Settled
    ) {
        return WakeStrangerMode::Hold;
    }
    parse_val(&in_force.value).unwrap_or(WakeStrangerMode::Hold)
}

/// Verifies from `read` whether `scope.contributor_basis = "acting_only"` is settled AND written
/// under Owner authority or an explicit Owner Grant naming `scope.contributor_basis`.
/// Never trusts a caller-supplied boolean; fails closed to `false`.
pub fn contributor_basis_override_authorized(read: &ReadState) -> bool {
    let Ok(in_force) = value_in_force(
        &read.snapshot,
        &read.tables.keys,
        &core_scope::KEY_CONTRIBUTOR_BASIS,
        &ReadAt::vault(),
    ) else {
        return false;
    };
    if in_force.standing != core_setting::SlotStanding::Settled {
        return false;
    }
    if in_force
        .value
        .as_text()
        .and_then(core_checkin::ContributorBasis::parse)
        != Some(core_checkin::ContributorBasis::ActingOnly)
    {
        return false;
    }
    let key = core_setting::value_row_key(
        &core_scope::KEY_CONTRIBUTOR_BASIS,
        &core_setting::SettingPlace::Vault,
    );
    let Some(row) = read.snapshot.get(&key) else {
        return false;
    };
    let Some(vrow) = row.read::<core_setting::ValueRow>() else {
        return false;
    };
    if vrow.standing != core_setting::SlotStanding::Settled {
        return false;
    }
    let core_setting::RowValue::Set(ref val) = vrow.value else {
        return false;
    };
    if val
        .as_text()
        .and_then(core_checkin::ContributorBasis::parse)
        != Some(core_checkin::ContributorBasis::ActingOnly)
    {
        return false;
    }
    let writer = PersonId(row.stamp.who);
    let (grant, people) = (&read.folded.grant, &read.folded.people);
    if is_owner(writer, grant, people) {
        return true;
    }
    let holder = Holder::person(writer);
    let owner_grants: Vec<core_setting::OwnerGrant> = core_grant::judge::owner_grants_naming_keys(
        &holder,
        &Reach::Vault,
        grant,
        people,
        &ParentChain::default(),
        read.times.authority,
    )
    .into_iter()
    .map(|(id, keys)| core_setting::OwnerGrant { grant: id.0, keys })
    .collect();
    core_setting::may_change(
        &core_scope::KEY_CONTRIBUTOR_BASIS,
        core_decls::setting::SetBy::Risky,
        &core_setting::Caller {
            is_owner: false,
            owner_grants: &owner_grants,
        },
    )
    .is_ok()
}

/// Resolves live [`core_checkin::ContributorSubject`] entries from accumulated `(PersonId, ContributorKind)`
/// pairs against `read`, evaluating each admissible contributor's real Check-in mode at `power.place`.
pub fn contributor_subjects_for(
    read: &ReadState,
    facts: &WaitFacts,
    power: &Power,
    contributors: &[(PersonId, core_checkin::ContributorKind)],
) -> Vec<core_checkin::ContributorSubject> {
    if contributors.is_empty() {
        return Vec::new();
    }
    let rows = read_mode_rows(&read.snapshot);
    let defaults = shipped_role_defaults();
    let guards = guards_in_force(read, facts, power);
    let mut out = Vec::with_capacity(contributors.len());
    for &(person_id, kind) in contributors {
        if !read.folded.people.is_in(&person_id) {
            continue;
        }
        let mode = if person_id == facts.actor.person {
            // The acting caller's own mode, standing rows, and guards are evaluated in `base`.
            Mode::NeverAsk
        } else {
            let contrib_is_owner = is_owner(person_id, &read.folded.grant, &read.folded.people);
            let contrib_kind = read
                .folded
                .people
                .kind(&person_id)
                .unwrap_or(PersonKind::Human);
            let holder = Holder::person(person_id);
            let contrib_role = if contrib_is_owner {
                Some(core_grant::roles::OWNER)
            } else {
                match judge_with_max_hops(
                    read,
                    &holder,
                    &power.power,
                    &power.reach,
                    &power.role_table,
                    &power.chain,
                ) {
                    Verdict::Yes(a) => not_paused(read, &a, &power.chain)
                        .ok()
                        .and_then(|()| role_under(read, &a, &holder)),
                    Verdict::No(_) => None,
                }
            };
            let contrib_actor = core_checkin::Actor {
                person: person_id,
                kind: contrib_kind,
                role: contrib_role,
                is_owner: contrib_is_owner,
            };
            let composed = mode_in_force_with_guards_off(
                &rows,
                &defaults,
                &facts.act,
                &contrib_actor,
                &power.chain,
                &guards.off,
            );
            if contrib_is_owner
                && matches!(composed.start, core_checkin::Start::NoDefault)
                && composed.narrowed_by.is_empty()
                && !composed.unreadable
            {
                Mode::NeverAsk
            } else {
                composed.mode
            }
        };
        out.push(core_checkin::ContributorSubject {
            person: person_id,
            kind,
            mode,
            rate_exceeded: false,
            spend_exceeded: false,
        });
    }
    out
}

/// Contributor-aware Check-in judgement governed by `scope.contributor_basis`.
///
/// Derives `basis_override_authorized` strictly from `read` (verifying `scope.contributor_basis`
/// Setting standing and author authorization on `read.snapshot`), never trusting a caller boolean.
#[allow(clippy::too_many_arguments)]
pub fn does_it_wait_with_contributors(
    read: &ReadState,
    facts: &WaitFacts,
    power: &Power,
    model: Option<&TypedAnswer>,
    pays: Option<PersonId>,
    contributors: &[core_checkin::ContributorSubject],
) -> Result<(Waits, core_checkin::ContributorEvaluation), Refusal> {
    let rows = read_mode_rows(&read.snapshot);
    let defaults = shipped_role_defaults();
    let proposal_basis = !facts.act.reads_only
        && (proposal_grant::is_proposal_basis(&read.folded.grant, power)
            || power.is_setting_proposal());
    let proposal_wait = !facts.act.reads_only && (facts.run_proposal || proposal_basis);
    let guards = guards_in_force(read, facts, power);
    let mode = proposal_grant::mode_for(
        mode_composed(&rows, &defaults, facts, power, &guards.off),
        proposal_wait,
    );
    let wants_model = reads_a_model_under(&mode, facts)
        || (!facts.act.reads_only && contributors.iter().any(|c| c.mode == Mode::AskWhenUnsure));
    let model = model.filter(|_| wants_model);
    let standing = (!proposal_wait)
        .then(|| standing_row(&rows, &facts.act, &facts.actor, &power.chain))
        .flatten();
    let classes = act_classes();
    let class = classes.iter().find(|c| c.class == facts.act.class);
    let (sure_at, veto, quorum_holders) = if facts.act.reads_only {
        (u16::MAX, 0, None)
    } else {
        let sure = int_in_force(read, &core_checkin::keys::SURE_AT_PERMILLE, &power.chain)?
            .map_or(u16::MAX, |n| u16::try_from(n).unwrap_or(u16::MAX));
        let veto = int_in_force(read, &core_checkin::keys::VETO_WINDOW_MS, &power.chain)?
            .map_or(u64::MAX, |n| u64::try_from(n).unwrap_or(u64::MAX));
        let quorum = core_checkin::quorum_of_int(int_in_force(
            read,
            &core_checkin::keys::QUORUM_HOLDERS,
            &power.chain,
        )?);
        (sure, veto, quorum)
    };
    let verdict = Verdict::Yes(power.allowed.clone());
    let input = DecideIn {
        act: &facts.act,
        actor: &facts.actor,
        power: &verdict,
        mode: &mode,
        class,
        standing,
        model: model.map(|a| sureness(a, sure_at)),
        live_owners: owners(&read.folded.grant, &read.folded.people).len(),
        veto_window_ms: veto,
        quorum_holders,
    };
    let requested_basis = contributor_basis_in_force(read);
    let basis_override_authorized = contributor_basis_override_authorized(read);
    let (mut decision, eval) = core_checkin::decide_with_contributors(
        &input,
        &guards,
        requested_basis,
        basis_override_authorized,
        contributors,
    );
    if proposal_wait {
        decision = core_checkin::decide::require_proposal_ask(&input, decision);
    }
    let plan = match (decision, pays) {
        (Decision::Refuse(r), _) => return Err(r),
        (Decision::Go(basis), None) => return Ok((Waits::Go(basis), eval)),
        (Decision::Go(_), Some(payer)) => core_checkin::ask_the_payer(payer, class),
        (Decision::Ask(plan), _) => plan,
    };
    let ladder = ladder_for(read, facts, power, &plan, &rows, &defaults, pays)?;
    Ok((Waits::Ask { plan, ladder }, eval))
}

/// Computes a deterministic revocation epoch for `destination_place` covering live membership
/// rosters (rooms, threads, circle definitions), live Grant fold + pause state, and live
/// `scope.disclosure_profile`.
///
/// Any membership change (room/thread/circle add or remove), Grant revocation / narrowing / lapse /
/// pause, or `scope.disclosure_profile` change alters this epoch so stale projected audiences fail
/// closed with `scope.audience_revoked` before the next delivery or stream read.
pub fn audience_epoch(
    read: &ReadState,
    destination_place: &Place,
) -> core_scope::audience::AudienceEpoch {
    let mut membership_bytes = Vec::new();
    let roster = destination_roster_with_people_at(
        &read.snapshot,
        destination_place,
        Some(&read.folded.people),
        Some(&read.folded.grant),
        Some(read.times.authority),
    );
    membership_bytes.extend_from_slice(&roster.of.to_stored());
    let mut member_ids: Vec<Id> = roster
        .members
        .iter()
        .filter(|m| m.window.contains(read.times.authority))
        .map(|m| m.who)
        .collect();
    member_ids.sort();
    member_ids.dedup();
    let mut subjects: BTreeSet<Id> = member_ids.iter().copied().collect();
    for id in &member_ids {
        membership_bytes.extend_from_slice(&id.to_stored());
    }
    let mut everyone: Vec<PersonId> = read.folded.people.everyone_in();
    everyone.sort();
    for person in &everyone {
        subjects.insert(person.0);
        membership_bytes.extend_from_slice(&person.0.to_stored());
    }
    let mut covering_rooms = covering_room_rows(&read.snapshot, destination_place);
    covering_rooms.sort_by(|(a, _), (b, _)| a.cmp(b));
    for (key, row) in covering_rooms {
        if let Ok(r) = RoomRoster::from_bytes(&row.body)
            && destination_place.is_inside(r.place())
        {
            membership_bytes.extend_from_slice(&key);
            membership_bytes.extend_from_slice(&row.version().to_stored());
            membership_bytes.extend_from_slice(&(r.log().len() as u64).to_le_bytes());
        }
    }
    let mut covering_threads = covering_thread_rows(&read.snapshot, destination_place);
    covering_threads.sort_by(|(a, _), (b, _)| a.cmp(b));
    for (key, row) in covering_threads {
        if let Ok(t) = PrivateThread::from_bytes(&row.body)
            && destination_place.is_inside(t.place())
        {
            membership_bytes.extend_from_slice(&key);
            membership_bytes.extend_from_slice(&row.version().to_stored());
            membership_bytes.extend_from_slice(&(t.log().len() as u64).to_le_bytes());
        }
    }
    let root_project = core_project::read::root_project(&read.snapshot);
    for (project, link) in core_project::read::links(&read.snapshot) {
        if destination_place.is_inside(&link.place)
            && let Some(roster) = core_project::roster(&read.snapshot, project)
        {
            let is_root = Some(project) == root_project;
            let filtered: Vec<&Member> = if is_root {
                roster
                    .members
                    .iter()
                    .filter(|m| {
                        let person = PersonId(m.who);
                        !is_owner(person, &read.folded.grant, &read.folded.people)
                            && read.folded.people.standing(&person)
                                != Some(core_people::Standing::Out)
                    })
                    .collect()
            } else {
                roster.members.iter().collect()
            };
            if is_root && filtered.is_empty() {
                continue;
            }
            membership_bytes.extend_from_slice(&project.0.to_stored());
            for m in filtered {
                membership_bytes.extend_from_slice(&m.who.to_stored());
                membership_bytes.push(u8::from(m.window.from.is_some()));
                if let Some(from) = m.window.from {
                    membership_bytes.extend_from_slice(&from.0.to_le_bytes());
                }
                membership_bytes.push(u8::from(m.window.until.is_some()));
                if let Some(until) = m.window.until {
                    membership_bytes.extend_from_slice(&until.0.to_le_bytes());
                }
            }
        }
    }
    for (k, row) in read.snapshot.scan(&core_scope::TABLE_CONTACT, b"") {
        membership_bytes.extend_from_slice(&k);
        membership_bytes.extend_from_slice(&row.version().to_stored());
    }
    let mut circle_ids: Vec<_> = read.folded.grant.circles().map(|c| c.id).collect();
    circle_ids.sort_by_key(|c| c.0);
    let mut grant_bytes = Vec::new();
    let live_profile = disclosure_profile_in_force(read);
    grant_bytes.extend_from_slice(live_profile.as_str().as_bytes());
    grant_bytes.push(0u8);
    let resolved_subjects: Vec<Holder> = subjects
        .iter()
        .map(|subj| {
            let holder = destination_holder(read, *subj);
            mix_subject_holder_epoch(read, *subj, holder, &mut membership_bytes, &mut grant_bytes);
            holder
        })
        .collect();
    for circle_id in &circle_ids {
        membership_bytes.extend_from_slice(&circle_id.0.to_stored());
        for &holder in &resolved_subjects {
            let eff = read
                .folded
                .grant
                .effective(holder, *circle_id, read.times.authority);
            membership_bytes.extend_from_slice(&eff.pins.membership.to_stored());
            membership_bytes.extend_from_slice(&eff.pins.circle.to_stored());
            grant_bytes.extend_from_slice(&eff.pins.subject.to_stored());
            grant_bytes.extend_from_slice(&eff.pins.limits.to_stored());
        }
    }
    let m_hash = Id::of(
        PURPOSE_EFFECT,
        &[b"p10.audience_epoch.membership", &membership_bytes],
    );
    let membership_rev = u64::from_le_bytes(m_hash.to_stored()[1..9].try_into().unwrap_or([0; 8]));

    let dest_chain = parent_chain_of(read, destination_place)
        .unwrap_or_else(|_| ParentChain::alone(*destination_place));
    if let Ok(rt) = role_table_in_force(read, &dest_chain)
        && let Ok(rt_bytes) = postcard::to_allocvec(&rt)
    {
        grant_bytes.extend_from_slice(&rt_bytes);
    }
    grant_bytes.extend_from_slice(&(max_hops_in_force(read, &dest_chain) as u64).to_le_bytes());
    let mut grant_entries: Vec<(Id, u8, u8, u8, usize, usize)> =
        read.folded
            .grant
            .all()
            .map(|(g, state)| {
                let tag = match state {
                    core_grant::GrantState::None => 0u8,
                    core_grant::GrantState::Standing => 1u8,
                    core_grant::GrantState::Ended => 2u8,
                };
                let lapsed = u8::from(core_grant::lapse_due(
                    &read.folded.grant,
                    &g.id,
                    read.times.authority,
                ));
                let paused = if state == core_grant::GrantState::Standing {
                    let grant_chain = match g.reach {
                        Reach::At(place) => parent_chain_of(read, &place)
                            .unwrap_or_else(|_| ParentChain::alone(place)),
                        Reach::Vault => dest_chain.clone(),
                    };
                    u8::from(match pause_after(read, &grant_chain) {
                        Ok(val) => grant_chain_not_paused(read, g, &val).is_err(),
                        Err(_) => true,
                    })
                } else {
                    0u8
                };
                (
                    g.id.0,
                    tag,
                    lapsed,
                    paused,
                    g.powers.len(),
                    g.narrowings.len(),
                )
            })
            .collect();
    grant_entries.sort();
    grant_bytes.reserve(grant_entries.len() * 52);
    for (gid, tag, lapsed, paused, plen, nlen) in grant_entries {
        grant_bytes.extend_from_slice(&gid.to_stored());
        grant_bytes.push(tag);
        grant_bytes.push(lapsed);
        grant_bytes.push(paused);
        grant_bytes.extend_from_slice(&(plen as u64).to_le_bytes());
        grant_bytes.extend_from_slice(&(nlen as u64).to_le_bytes());
    }
    let g_hash = Id::of(PURPOSE_EFFECT, &[b"p10.audience_epoch.grant", &grant_bytes]);
    let grant_rev = u64::from_le_bytes(g_hash.to_stored()[1..9].try_into().unwrap_or([0; 8]));

    core_scope::audience::AudienceEpoch {
        membership_rev,
        grant_rev,
    }
}

/// Projects an audience / stream subscription for `destination_place` bound to its live [`AudienceEpoch`].
pub fn project_audience(
    read: &ReadState,
    destination_place: &Place,
    contacts: &[Id],
    profile: core_scope::disclosure::DisclosureProfile,
) -> core_scope::audience::ProjectedAudience {
    let destination = destination_roster_with_people_at(
        &read.snapshot,
        destination_place,
        Some(&read.folded.people),
        Some(&read.folded.grant),
        Some(read.times.authority),
    );
    let epoch = audience_epoch(read, destination_place);
    core_scope::audience::ProjectedAudience::project(
        &destination,
        contacts,
        read.times.authority,
        epoch,
        profile,
    )
}

#[allow(clippy::too_many_arguments)]
fn live_clamp_for_destination(
    read: &ReadState,
    live_destination: &Roster,
    contacts: &[Id],
    role_table: &Value,
    public: &[Place],
    worlds: &BTreeSet<Id>,
    shown: &[Shown],
    profile: core_scope::disclosure::DisclosureProfile,
    tier: core_scope::disclosure::Tier,
) -> core_scope::disclosure::Clamp {
    use core_scope::disclosure::{
        Clamp, DisclosureProfile, PresentReader, ReaderClass, Tier, effective_tier,
    };
    let named: Vec<Named> = live_destination
        .members
        .iter()
        .filter(|m| m.window.contains(read.times.authority))
        .map(|m| Named::Person(m.who))
        .chain(contacts.iter().copied().map(Named::Contact))
        .collect();
    let readers = readers_of(read, &named, role_table, public);
    let row_checks: Vec<(Place, Moment, u8)> = shown
        .iter()
        .map(|s| (s.place, s.written, s.level))
        .collect();
    let member_owners: Vec<bool> = named
        .iter()
        .map(|n| match n {
            Named::Person(who) => is_owner(PersonId(*who), &read.folded.grant, &read.folded.people),
            Named::Contact(_) => false,
        })
        .collect();
    let owner_present = member_owners.iter().any(|&is_own| is_own);
    let owner_tier_b = profile == DisclosureProfile::OwnerPresentTierB && owner_present;
    let tier_a_checks: Vec<(Place, Moment, u8)> = if owner_tier_b {
        shown
            .iter()
            .filter(|s| effective_tier(tier, s.level) == Tier::A)
            .map(|s| (s.place, s.written, s.level))
            .collect()
    } else {
        Vec::new()
    };
    let present: Vec<PresentReader> = member_owners
        .into_iter()
        .zip(readers.iter())
        .map(|(member_is_owner, r)| {
            let checks = if owner_tier_b && !member_is_owner {
                &tier_a_checks
            } else {
                &row_checks
            };
            PresentReader {
                scope: r.scope_for_shown_checks(Some(&read.snapshot), worlds, checks, true),
                class: ReaderClass::Present,
                is_owner: member_is_owner,
            }
        })
        .collect();
    let worlds_scope = ScopeValue {
        reader: live_destination.of,
        at: read.times.authority,
        sights: worlds
            .iter()
            .map(|w| Sight {
                place: Place::whole_world(*w),
                window: Window::ALWAYS,
                floor: level::SEALED,
            })
            .collect(),
    };
    Clamp::for_present_readers(&worlds_scope, &present, profile)
}

/// Revalidates `projected` against the current `ReadState` and judges row admission through the
/// unified central [`core_scope::disclosure::Clamp`] on `DisclosureSurface::StreamRevalidation`.
///
/// Checks destination, epoch (covering membership, Grants, Grant pause, and `scope.disclosure_profile`),
/// live profile, and live readers FIRST (`scope.audience_revoked` without leaking private circle
/// labels), then evaluates row admission respecting `live_profile`:
/// - Under `MeetAllReaders`: every row must be admitted by all present readers.
/// - Under `OwnerPresentTierB`: Tier B rows admitted by a present Owner succeed with
///   `presence_notice == true` even when non-Owner readers cannot read them, while Tier A rows and
///   Owner-absent Tier B rows are refused with `scope.audience_wider`.
#[allow(clippy::too_many_arguments)]
pub fn revalidate_projected_audience_with_clamp(
    read: &ReadState,
    projected: &core_scope::audience::ProjectedAudience,
    destination_place: &Place,
    contacts: &[Id],
    role_table: &Value,
    public: &[Place],
    shown: &[Shown],
    caller_clamp: Option<&core_scope::disclosure::Clamp>,
    tier: core_scope::disclosure::Tier,
) -> Result<(AudienceBound, core_scope::disclosure::DisclosureVerdict), Refusal> {
    let live_epoch = audience_epoch(read, destination_place);
    let live_profile = disclosure_profile_in_force(read);
    let live_destination = destination_roster_with_people_at(
        &read.snapshot,
        destination_place,
        Some(&read.folded.people),
        Some(&read.folded.grant),
        Some(read.times.authority),
    );
    let worlds: BTreeSet<Id> = shown.iter().map(|s| s.place.world).collect();
    let live_clamp = live_clamp_for_destination(
        read,
        &live_destination,
        contacts,
        role_table,
        public,
        &worlds,
        shown,
        live_profile,
        tier,
    );
    let tiered_rows: Vec<(core_scope::disclosure::Tier, Shown)> = shown
        .iter()
        .copied()
        .map(|r| (core_scope::disclosure::effective_tier(tier, r.level), r))
        .collect();
    let (bound, mut verdict) = projected.validate_for_delivery_clamped(
        live_epoch,
        live_profile,
        &live_destination,
        contacts,
        &tiered_rows,
        &live_clamp,
        read.times.authority,
    )?;
    if let Some(clamp) = caller_clamp {
        if clamp.profile() != live_profile {
            return Err(Refusal::new(
                core_scope::words::AUDIENCE_REVOKED,
                format!(
                    "caller disclosure clamp for {} does not match live profile: revalidate",
                    projected.destination
                ),
            ));
        }
        if !shown.is_empty() {
            let checks: Vec<(core_scope::disclosure::Tier, Place, Moment, u8)> = shown
                .iter()
                .map(|r| {
                    (
                        core_scope::disclosure::effective_tier(tier, r.level),
                        r.place,
                        r.written,
                        r.level,
                    )
                })
                .collect();
            let caller_verdict = clamp.admits_derived(
                core_scope::disclosure::DisclosureSurface::StreamRevalidation,
                &checks,
            );
            if !caller_verdict.admitted {
                return Err(Refusal::new(
                    core_scope::words::AUDIENCE_WIDER,
                    format!(
                        "stream delivery for {} refused under {} caller disclosure clamp",
                        projected.destination,
                        live_profile.as_str()
                    ),
                ));
            }
            verdict.presence_notice |= caller_verdict.presence_notice;
        }
    }
    Ok((bound, verdict))
}

/// Revalidates `projected` against the current `ReadState` before delivery or stream read.
/// Immediately fails with `scope.audience_revoked` on any destination mismatch, membership change,
/// Grant revocation/pause, or `scope.disclosure_profile` change without leaking private labels.
pub fn revalidate_projected_audience(
    read: &ReadState,
    projected: &core_scope::audience::ProjectedAudience,
    destination_place: &Place,
    contacts: &[Id],
    role_table: &Value,
    public: &[Place],
    shown: &[Shown],
) -> Result<AudienceBound, Refusal> {
    let live_epoch = audience_epoch(read, destination_place);
    let live_profile = disclosure_profile_in_force(read);
    let live_destination = destination_roster_with_people_at(
        &read.snapshot,
        destination_place,
        Some(&read.folded.people),
        Some(&read.folded.grant),
        Some(read.times.authority),
    );
    let worlds: BTreeSet<Id> = shown.iter().map(|s| s.place.world).collect();
    let live_clamp = live_clamp_for_destination(
        read,
        &live_destination,
        contacts,
        role_table,
        public,
        &worlds,
        shown,
        live_profile,
        core_scope::disclosure::Tier::B,
    );
    let tiered_rows: Vec<(core_scope::disclosure::Tier, Shown)> = shown
        .iter()
        .copied()
        .map(|r| {
            let tier = if r.level >= level::RESTRICTED {
                core_scope::disclosure::Tier::A
            } else {
                core_scope::disclosure::Tier::B
            };
            (tier, r)
        })
        .collect();
    projected
        .validate_for_delivery_clamped(
            live_epoch,
            live_profile,
            &live_destination,
            contacts,
            &tiered_rows,
            &live_clamp,
            read.times.authority,
        )
        .map(|(bound, _)| bound)
}

/// Evaluates effective powers and scope strictly from Grants, Settings, and Scopes while keeping
/// transport identity, place, and consent strictly separate:
/// - No implicitly privileged resident (resident transport + consent + place alone grant zero powers).
/// - No hardcoded/fixed visitor ceiling (a labeled visitor keeps every power and scope explicitly granted).
pub fn evaluate_effective_access_without_implicit_privilege(
    read: &ReadState,
    holder: &Holder,
    place: &Place,
    role_table: &Value,
    candidate_powers: &[Name],
    allowed_settings: BTreeSet<Name>,
    signals: &core_scope::audience::AccessContextSignals,
) -> core_scope::audience::EffectiveAccess {
    let chain = parent_chain_of(read, place).unwrap_or_else(|_| ParentChain::alone(*place));
    let reach = Reach::At(*place);
    let mut granted_powers = BTreeSet::new();
    for power in candidate_powers {
        if matches!(
            judge_with_max_hops(read, holder, power, &reach, role_table, &chain),
            Verdict::Yes(_)
        ) {
            granted_powers.insert(power.clone());
        }
    }
    let effective_scope =
        scope_of(read, holder, role_table).value_for_place_fail_closed(Some(&read.snapshot), place);
    core_scope::audience::effective_access_from_authority(
        signals,
        granted_powers,
        effective_scope,
        allowed_settings,
    )
}

/// Dispatches an open point (`checkin`, `mention.intent`, `phone.reach`, `wake.admit`) with
/// area-filtered effective memberships (private circle labels stripped outside authorized
/// contexts) and live effective area Settings (`scope.wake_stranger_mode`, etc.).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_open_point(
    read: &ReadState,
    registry: &core_scope::OpenPointRegistry,
    point: core_scope::OpenPoint,
    area: Place,
    actor: Option<Id>,
    viewer: Option<Holder>,
    is_stranger: bool,
    raw_memberships: &[core_scope::AreaMembershipInput],
    circle_setting_place: Option<&core_setting::SettingPlace>,
    pack_settings_alias: &BTreeMap<Name, String>,
) -> (core_scope::OpenPointContext, core_scope::OpenPointDecision) {
    let viewer_id = viewer.and_then(|h| h.person_id());
    let viewer_is_owner =
        viewer_id.is_some_and(|p| is_owner(PersonId(p), &read.folded.grant, &read.folded.people));
    let chain = parent_chain_of(read, &area).unwrap_or_else(|_| ParentChain::alone(area));
    let may_identify_private = if is_stranger {
        false
    } else if viewer_is_owner {
        true
    } else if let Some(h) = viewer
        && let Ok(rt) = role_table_in_force(read, &chain)
    {
        let access = core_setting::CircleAccess::admitted(|power| {
            match judge_with_max_hops(read, &h, power, &Reach::At(area), &rt, &chain) {
                Verdict::Yes(allowed) => not_paused(read, &allowed, &chain).is_ok(),
                Verdict::No(_) => false,
            }
        });
        access.may_identify()
    } else {
        false
    };
    let auth = core_scope::AreaLabelAuth {
        viewer: viewer_id,
        viewer_is_owner,
        may_identify_private,
    };

    let mut area_settings = pack_settings_alias.clone();
    if read
        .tables
        .keys
        .get(&core_scope::KEY_WAKE_STRANGER_MODE)
        .is_some()
    {
        let mode = wake_stranger_mode_in_force(read, &area, circle_setting_place);
        area_settings.insert(
            core_scope::KEY_WAKE_STRANGER_MODE,
            mode.as_str().to_string(),
        );
    }
    if read
        .tables
        .keys
        .get(&core_scope::KEY_DISCLOSURE_PROFILE)
        .is_some()
    {
        let profile = disclosure_profile_in_force(read);
        area_settings.insert(
            core_scope::KEY_DISCLOSURE_PROFILE,
            profile.as_str().to_string(),
        );
    }
    if read
        .tables
        .keys
        .get(&core_scope::KEY_CONTRIBUTOR_BASIS)
        .is_some()
    {
        let basis = contributor_basis_in_force(read);
        area_settings.insert(
            core_scope::KEY_CONTRIBUTOR_BASIS,
            basis.as_str().to_string(),
        );
    }

    registry.dispatch(
        point,
        area,
        actor,
        is_stranger,
        raw_memberships,
        auth,
        area_settings,
    )
}

#[cfg(test)]
#[allow(clippy::cloned_ref_to_slice_refs)]
mod tests {
    //! A hand-made read state over `Store::open_in_memory()` and a hand-made `Folded`, its parts
    //! made through the lower crates' own functions (Grant's fold of signed acts, Setting's first
    //! commit, Memory's `put_record`, Pack's `put_together`). People's part is filled with its
    //! public mutators, as Grant's own tests do: the fold of People is G4's.
    use super::*;
    use crate::folded::Folded;
    use crate::verbs::{VerbBody, VerbRow, VerbTable};
    use core_checkin::classes;
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind};
    use core_grant::fold::{FirstGrants, Give, TakeBack, act_kinds, payload};
    use core_grant::{GrantId, GrantKind, GrantPart, default_role_table, fold_act};
    use core_machine::{MachineClass, MachinePart, MachineRecord, MachineStanding, Residence};
    use core_pack::{Tables, put_together};
    use core_pack_api::{ActInput, Declaration, Undo, Version};
    use core_people::PeoplePart;
    use core_rows::memory::{NewRecord, Source, WriteContext, Writer, WriterClass};
    use core_rows::replica::CopyState;
    use core_rows::store::{Batch, Change, Draft, KindDecl, Shape, Stamp};
    use core_secret::{KeyHandle, Keystore};
    use core_store::Store;
    use core_vault::{ActBody, ActId, SignedAct};
    use std::sync::Arc;

    const P: Purpose = Purpose::new("test.gate.judge");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    fn n(s: &'static str) -> Name {
        Name::new(s)
    }
    fn world(s: &str) -> Place {
        Place::whole_world(id(s))
    }
    fn at() -> Times {
        Times {
            recording: Moment(100),
            authority: Moment(100),
        }
    }

    /// The test pack: a plain table of its own, a record kind in Memory's table, and its verbs.
    fn notes() -> Declaration {
        let mut d = Declaration::new(n("notes"), Version::new(1, 0, 0));
        d.body = core_pack_api::BodyForm::Compiled;
        d.kinds = vec![
            KindDecl::new(n("notes.note"), n("notes.note"), Shape::Table),
            KindDecl::new(
                n("notes.memo"),
                core_rows::memory::TABLE_RECORD,
                Shape::Record,
            ),
        ];
        let list = VerbDecl::read(n("notes.list"), n("notes.query"), n("notes.items"));
        let mut show = VerbDecl::read(n("notes.show"), n("notes.query"), n("notes.items"));
        show.shows_to = ShownTo::Input {
            people: true,
            contacts: true,
        };
        d.effects = vec![
            core_pack_api::EffectDecl {
                name: n("notes.keep"),
                guarded: false,
            },
            core_pack_api::EffectDecl {
                name: n("notes.deliver"),
                guarded: false,
            },
            core_pack_api::EffectDecl {
                name: n("notes.words_out"),
                guarded: true,
            },
        ];
        let write = VerbDecl::write(
            n("notes.write"),
            n("notes.text"),
            n("notes.done"),
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: n("notes.write"),
            },
            &[n("notes.keep")],
        );
        // Card T12: that a verb leaves the vault is worked out from the port operations it declares.
        let carry = core_pack_api::PortOperation::new(
            n("notes.wire.carry"),
            core_pack_api::Reach::EffectOutside,
            n("notes.text"),
            n("notes.done"),
        );
        d.ports_offered = vec![
            core_pack_api::PortDecl::new(n("notes.wire"), n("notes.text"), n("notes.done"))
                .with(carry),
        ];
        let send = VerbDecl::write(
            n("notes.send"),
            n("notes.text"),
            n("notes.done"),
            classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[n("notes.deliver")],
        )
        .calling(n("notes.wire"), n("notes.wire.carry"));
        let within = Undo::ByVerbWithin {
            verb: n("notes.write"),
            window: core_setting::KEY_UNDO_SEND_WINDOW_MS,
        };
        let post = VerbDecl::write(
            n("notes.post"),
            n("notes.text"),
            n("notes.done"),
            classes::OUTBOUND_SEND,
            within,
            &[n("notes.deliver")],
        );
        // Reversible work by its class, under an effect the pack itself declares guarded.
        let look_up = VerbDecl::write(
            n("notes.look_up"),
            n("notes.text"),
            n("notes.done"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[n("notes.words_out")],
        );
        d.verbs = vec![list, show, write, send, post, look_up];
        d
    }
    /// Another pack, whose plain table the notes pack's body may not read.
    fn mail() -> Declaration {
        let mut d = Declaration::new(n("mail"), Version::new(1, 0, 0));
        d.kinds = vec![KindDecl::new(
            n("mail.message"),
            n("mail.message"),
            Shape::Table,
        )];
        d
    }
    /// The core's declaration as far as these tests need it (G2 builds the real one).
    fn core_declaration() -> Declaration {
        let mut d = core_pack::declaration_part();
        d.kinds.extend(core_memory::kinds());
        d.kinds.extend(core_setting::kinds());
        d.kinds.extend(core_checkin::kinds());
        d.keys.push(
            KeyDecl::new(
                KEY_ROLE_TABLE,
                default_role_table(),
                Value::Map(BTreeMap::new()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Project]),
        );
        d.keys.extend(core_checkin::setting_keys());
        d.keys.push(core_line::cap_key());
        d.keys.push(core_setting::undo_send_window_key());
        d
    }

    /// The people of a test vault and Grant's part, folded from signed acts.
    struct People {
        ks: Keystore,
        keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
        people: PeoplePart,
        grants: GrantPart,
        history: BTreeSet<ActId>,
        seq: u64,
        owner: &'static str,
    }

    impl People {
        /// The first human is the vault's Owner.
        fn new(humans: &[&'static str], agents: &[&'static str]) -> People {
            Self::with_defaults(humans, agents, vec![])
        }

        fn with_defaults(
            humans: &[&'static str],
            agents: &[&'static str],
            defaults: Vec<core_grant::fold::DefaultLine>,
        ) -> People {
            let mut v = People {
                ks: Keystore::in_memory(),
                keys: BTreeMap::new(),
                people: PeoplePart::default(),
                grants: GrantPart::default(),
                history: BTreeSet::new(),
                seq: 0,
                owner: humans[0],
            };
            for (name, kind) in humans
                .iter()
                .map(|h| (*h, PersonKind::Human))
                .chain(agents.iter().map(|a| (*a, PersonKind::Agent)))
            {
                let p = PersonId::of(&[name.as_bytes()]);
                let h = v.ks.generate();
                v.people.admit(p, kind);
                v.people
                    .bind_key(p, v.ks.public(&h).expect("the key was just made"));
                v.keys.insert(name, (p, h));
            }
            let first = v.person(humans[0]);
            v.fold(
                humans[0],
                act_kinds::FIRST_GRANTS,
                payload(&FirstGrants {
                    first_person: first,
                    defaults,
                    build_table: [7; 32],
                }),
            )
            .expect("the first Grants fold");
            v
        }
        fn person(&self, name: &str) -> PersonId {
            self.keys[name].0
        }
        fn holder(&self, name: &str) -> Holder {
            Holder::person(self.person(name))
        }
        fn fold(&mut self, by: &str, kind: Name, payload: Vec<u8>) -> Result<ActId, Refusal> {
            self.seq += 1;
            let h = self.keys[by].1;
            let body = ActBody {
                vault: None,
                kind,
                payload,
                signer: self.ks.public(&h).expect("a test key"),
                seq: self.seq,
                parents: vec![],
                at: Moment(50),
                actor: None,
            };
            let act = SignedAct::sign(body, &self.ks, &h).expect("a test key signs");
            let known = self.history.clone();
            fold_act(
                &mut self.grants,
                &act,
                &self.people,
                &default_role_table(),
                &ParentChain::default(),
                &known,
            )?;
            self.history.insert(act.id());
            Ok(act.id())
        }
        fn give(&mut self, to: Holder, powers: &[Name], reach: Reach) -> GrantId {
            let owner = self.owner;
            let g = Give {
                holder: to,
                role: None,
                powers: powers.iter().cloned().collect(),
                reach,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            let act = self
                .fold(owner, act_kinds::GIVE, payload(&g))
                .expect("the Owner gives");
            GrantId::of(&[&act.0.to_stored()])
        }
        fn take_back(&mut self, by: &str, grant: GrantId) {
            self.fold(by, act_kinds::TAKE_BACK, payload(&TakeBack { grant }))
                .expect("the giver takes back");
        }
        fn presented(&self, name: &str, challenge: &Challenge) -> Presented {
            let h = self.keys[name].1;
            Presented::Key {
                key: self.ks.public(&h).expect("a test key"),
                signature: self
                    .ks
                    .sign(
                        &h,
                        core_people::proof::PURPOSE_CALLER_PROOF,
                        &challenge.message(),
                    )
                    .expect("a test key signs"),
            }
        }
    }

    /// The vault: a store with Setting's first commit, two memos (world a, world b), a note of the
    /// notes pack and a message of the mail pack; the tables; the table of verbs.
    struct Vault {
        store: Store,
        tables: Arc<Tables>,
        verbs: Arc<VerbTable>,
        memo_a: RowKey,
        memo_b: RowKey,
        note: RowKey,
        message: RowKey,
    }

    fn vault() -> Vault {
        vault_made(None, false)
    }

    /// The test vault; `window_ms` is the undo-send window set at the vault, if any; with `source_not_held` the memo of
    /// world b was written from a record this copy does not hold.
    fn vault_made(window_ms: Option<i64>, source_not_held: bool) -> Vault {
        let window = window_ms.map(|ms| (core_setting::KEY_UNDO_SEND_WINDOW_MS, Value::Int(ms)));
        vault_with(window.as_slice(), source_not_held)
    }

    /// The test vault with these Settings set at the vault.
    fn vault_with(settings: &[(Name, Value)], source_not_held: bool) -> Vault {
        let placed: Vec<(Name, core_setting::SettingPlace, Value)> = settings
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    core_setting::SettingPlace::Vault,
                    value.clone(),
                )
            })
            .collect();
        vault_placed(&placed, source_not_held)
    }

    /// The test vault with these Settings set, each at its place.
    fn vault_placed(
        settings: &[(Name, core_setting::SettingPlace, Value)],
        source_not_held: bool,
    ) -> Vault {
        vault_built_with_rows(settings, source_not_held, None, &[])
    }

    fn vault_built(
        settings: &[(Name, core_setting::SettingPlace, Value)],
        source_not_held: bool,
        came_with: Option<(GrantId, bool)>,
    ) -> Vault {
        vault_built_with_rows(settings, source_not_held, came_with, &[])
    }

    /// [`vault_placed`]; `came_with`: a Grant that came with the install of `notes`, and whether that content hash
    /// was then brought into force. The catalogue rows of the two packs are as their installs leave them.
    fn vault_built_with_rows(
        settings: &[(Name, core_setting::SettingPlace, Value)],
        source_not_held: bool,
        came_with: Option<(GrantId, bool)>,
        mode_rows: &[core_checkin::ModeRow],
    ) -> Vault {
        vault_with_declarations(
            settings,
            source_not_held,
            came_with,
            mode_rows,
            &core_declaration(),
            notes(),
            Batch::new(),
        )
    }

    fn vault_with_declarations(
        settings: &[(Name, core_setting::SettingPlace, Value)],
        source_not_held: bool,
        came_with: Option<(GrantId, bool)>,
        mode_rows: &[core_checkin::ModeRow],
        core: &Declaration,
        pack: Declaration,
        extra: Batch,
    ) -> Vault {
        let tables =
            put_together(core, &[pack.clone(), mail()]).expect("the test build puts together");
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("the kinds are set");
        let stamp = Stamp {
            who: id("ann"),
            when: Moment(10),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch| {
            write
                .apply(Change::from_batch(b, &stamp))
                .expect("the test batch applies");
        };
        apply(core_setting::first_commit(&tables.keys).and(extra));
        for (key, place, value) in settings {
            apply(
                core_setting::set(&store.snapshot(), &tables.keys, key, *place, value.clone())
                    .expect("the Setting is set"),
            );
        }
        for row in mode_rows {
            apply(
                core_checkin::write_row(
                    &store.snapshot(),
                    &core_checkin::RowChange::Put(row.clone()),
                    world("a"),
                )
                .expect("the mode row is written"),
            );
        }
        for decl in [pack, mail()] {
            let (_, batch) = core_pack::install(&store.snapshot(), &decl, world("a"))
                .expect("the pack is installed");
            apply(match came_with {
                Some((grant, _)) if decl.name == n("notes") => {
                    core_pack::grant_came_with(batch, &decl.name, decl.content_hash(), grant.0)
                }
                _ => batch,
            });
        }
        if let Some((_, true)) = came_with {
            apply(
                core_pack::lift_hold(&store.snapshot(), &n("notes"), world("a"))
                    .expect("the hold is lifted"),
            );
        }
        let memo = tables
            .kinds
            .get(&n("notes.memo"))
            .expect("the memo kind is declared")
            .clone();
        let cx = WriteContext {
            writer: Writer {
                id: id("ann"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let mut memo_at = |place: Place, origin: &[u8], written_from: Vec<RowKey>| {
            let new = NewRecord {
                place,
                text: "a memo".into(),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from,
                origin: origin.to_vec(),
                occurred: None,
            };
            let (rid, batch) = core_memory::put_record(&store.snapshot(), &memo, &cx, new)
                .expect("the memo is put");
            apply(batch);
            RowKey::by_id(core_rows::memory::TABLE_RECORD, rid.0)
        };
        let memo_a = memo_at(world("a"), b"memo a", Vec::new());
        let not_held = RowKey::by_id(
            core_rows::memory::TABLE_RECORD,
            id("a record this copy does not hold"),
        );
        let memo_b = memo_at(
            world("b"),
            b"memo b",
            if source_not_held {
                vec![not_held]
            } else {
                Vec::new()
            },
        );
        let note = RowKey::new(n("notes.note"), b"n1".to_vec());
        let message = RowKey::new(n("mail.message"), b"m1".to_vec());
        apply(Batch::new().put(Draft::of(
            note.clone(),
            n("notes.note"),
            world("a"),
            &"a note".to_string(),
        )));
        apply(Batch::new().put(Draft::of(
            message.clone(),
            n("mail.message"),
            world("a"),
            &"a message".to_string(),
        )));
        let mut rows = BTreeMap::new();
        for d in tables.verbs.iter() {
            rows.insert(
                d.name.clone(),
                VerbRow {
                    entry: d.what.clone(),
                    owner: d.owner.clone(),
                    body: VerbBody::NotHere,
                },
            );
        }
        Vault {
            store,
            tables: Arc::new(tables),
            verbs: Arc::new(VerbTable::from_rows(rows)),
            memo_a,
            memo_b,
            note,
            message,
        }
    }

    fn read_state(v: &Vault, p: &People, machines: MachinePart, joined: bool) -> ReadState {
        let snapshot = v.store.snapshot();
        let mut folded = Folded::empty();
        folded.people = p.people.clone().into();
        folded.grant = p.grants.clone().into();
        folded.machine = machines.into();
        folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
        folded.refresh_role_table(&snapshot, &v.tables.keys);
        folded.store_seq = snapshot.seq();
        ReadState {
            snapshot,
            folded: std::sync::Arc::new(folded),
            tables: v.tables.clone(),
            verbs: v.verbs.clone(),
            copy: CopyState {
                storage: id("copy"),
                joined,
            },
            machine: id("this machine"),
            times: at(),
        }
    }

    fn challenge() -> Challenge {
        Challenge {
            vault: None,
            machine: id("this machine"),
            nonce: [3; 32],
            at: Moment(100),
        }
    }

    fn request(p: &People, caller: &str, verb: &'static str, frame: ActInput) -> CallReq {
        CallReq {
            call: CallId::of(&[verb.as_bytes(), caller.as_bytes()]),
            verb: n(verb),
            input: frame.encode(),
            presented: p.presented(caller, &challenge()),
            for_whom: None,
            place: world("a"),
        }
    }

    fn judged(read: &ReadState, req: &CallReq) -> Result<Judged, Refusal> {
        judge_call(read, req, &Origin::Host, &challenge(), None, None, &[])
    }

    fn word_of<T: std::fmt::Debug>(r: Result<T, Refusal>) -> Name {
        r.expect_err("the call is refused").word
    }

    /// Row m3-verb-list-flat-in-old-vault, by count: `pack.list_verbs` judges every verb in force through ONE
    /// [`powers_at`], which reads the chain of parents, the role table in force and the pause's value once for the whole
    /// list, however many verbs, where the one-by-one judgement reads them once a verb. And it gives every verb, to every
    /// caller (the Owner, a role at the vault, a role at one place, an agent's named powers, nobody's Grant, a pack's
    /// own Grant, a call carried through a body) at every place (a world, another world, a project not in the vault),
    /// the verdict [`judge_power`] gives.
    #[test]
    fn verb_list_reads_its_powers_once_for_the_list() {
        use core_decls::grant::roles;
        let v = vault();
        let mut p = People::new(&["ann", "bob", "cy", "dee", "eve"], &["scribe"]);
        let (ann, bob, cy, dee, scribe) = (
            p.holder("ann"),
            p.holder("bob"),
            p.holder("cy"),
            p.holder("dee"),
            p.holder("scribe"),
        );
        let mut role = |to: Holder, role: Name, reach: Reach| {
            let g = Give {
                holder: to,
                role: Some(role),
                powers: BTreeSet::new(),
                reach,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            p.fold("ann", act_kinds::GIVE, payload(&g))
                .expect("the Owner gives a role");
        };
        role(bob, roles::ADMIN, Reach::Vault);
        role(cy, roles::MEMBER, Reach::At(world("a")));
        role(dee, roles::DEPUTY, Reach::At(world("b")));
        p.give(
            scribe,
            &[powers::READ, n("notes.list"), n("notes.write")],
            Reach::At(world("a")),
        );
        p.give(
            pack_holder(&n("notes")),
            &[n("notes.write")],
            Reach::At(world("a")),
        );
        let read = read_state(&v, &p, MachinePart::default(), true);
        let j = judged(
            &read,
            &request(&p, "ann", "notes.list", ActInput::default()),
        )
        .expect("the Owner is judged");
        let ProvedActor::Person(proved) = j.actor.clone() else {
            panic!("the Owner is proved as a person")
        };
        let person = |name: &str, owner_grade: bool| {
            ProvedActor::Person(Proved {
                person: p.person(name),
                owner_grade,
                ..proved
            })
        };
        let actors: Vec<(&str, ProvedActor)> = vec![
            ("the Owner", person("ann", true)),
            ("the Owner, not at owner grade", person("ann", false)),
            ("an admin at the vault", person("bob", false)),
            ("a member at world a", person("cy", false)),
            ("a deputy at world b", person("dee", false)),
            ("a person with no Grant", person("eve", false)),
            ("an agent with named powers", person("scribe", false)),
            ("a pack under its own Grant", ProvedActor::Pack(n("notes"))),
            (
                "a call carried from the Owner through the agent",
                ProvedActor::Carried {
                    outer: j.call,
                    first: ann,
                    chain: vec![ann, scribe],
                    owner_grade: true,
                    sign_in_alone: false,
                },
            ),
        ];
        let places = [
            ("world a", world("a"), true),
            ("world b", world("b"), true),
            (
                "a project not in the vault",
                Place {
                    project: Axis::One(id("no such project")),
                    ..world("a")
                },
                false,
            ),
        ];
        let verbs: Vec<&VerbDecl> = read.tables.verbs.iter().map(|e| &e.what.decl).collect();
        assert!(
            verbs.len() > 3,
            "the bench declares many verbs: {}",
            verbs.len()
        );
        let (mut yes, mut no) = (0, 0);
        for (who, actor) in &actors {
            for (where_, place, chained) in &places {
                reads::take();
                let judge = powers_at(&read, actor, place);
                let listed: Vec<bool> = verbs.iter().map(|d| judge.gives(d)).collect();
                let once = reads::take();
                let one_by_one: Vec<bool> = verbs
                    .iter()
                    .map(|d| judge_power(&read, d, actor, None, place).is_ok())
                    .collect();
                let each = reads::take();
                for ((d, l), o) in verbs.iter().zip(&listed).zip(&one_by_one) {
                    assert_eq!(
                        l, o,
                        "{}: {who} at {where_}: the list says {l}, the one-by-one judgement {o}",
                        d.name
                    );
                }
                yes += listed.iter().filter(|g| **g).count();
                no += listed.iter().filter(|g| !**g).count();
                // [chain, role table, pause]: each at most once for the list; the chain always once.
                assert!(
                    once[0] == 1 && once[1] <= 1 && once[2] <= 1,
                    "{who} at {where_}: the list read [chain, role table, pause] {once:?} times for {} verbs",
                    verbs.len()
                );
                if *chained {
                    assert_eq!(
                        once,
                        [1, 1, 1],
                        "{who} at {where_}: the list reads the chain, the role table in force and the pause once each"
                    );
                    assert!(
                        each[0] as usize >= verbs.len() && each[1] as usize >= verbs.len(),
                        "{who} at {where_}: one by one reads them once a verb: {each:?}"
                    );
                }
            }
        }
        assert!(
            yes > 0 && no > 0,
            "the bench gives some verbs and refuses others: {yes} given, {no} refused"
        );
    }

    #[test]
    fn a_caller_with_no_grant_for_the_power_is_refused_with_grants_word() {
        let v = vault();
        let p = People::new(&["ann", "bob"], &[]);
        let read = read_state(&v, &p, MachinePart::default(), true);
        let req = request(&p, "bob", "notes.list", ActInput::default());
        assert_eq!(
            word_of(judged(&read, &req)),
            core_grant::words::MISSING_POWER
        );
        // The Owner holds every power by structure.
        assert!(
            judged(
                &read,
                &request(&p, "ann", "notes.list", ActInput::default())
            )
            .is_ok()
        );
    }

    #[test]
    fn ga_2_a_grant_taken_back_between_the_judgement_and_the_write_is_refused() {
        let v = vault();
        let mut p = People::new(&["ann", "bob"], &[]);
        let bob = p.holder("bob");
        let grant = p.give(bob, &[n("notes.write")], Reach::At(world("a")));
        let first = read_state(&v, &p, MachinePart::default(), true);
        let j = judged(
            &first,
            &request(&p, "bob", "notes.write", ActInput::default()),
        )
        .expect("bob holds the power at the call");
        assert_eq!(j.under(), vec![grant.0]);
        assert!(
            judge_again(&first, &j).is_ok(),
            "nothing changed: the power is still live"
        );
        p.take_back("ann", grant);
        let newer = read_state(&v, &p, MachinePart::default(), true);
        let r = judge_again(&newer, &j);
        assert_eq!(word_of(r.clone()), crate::words::POWER_ENDED);
        assert!(
            r.unwrap_err()
                .why
                .contains(core_grant::words::MISSING_POWER.as_str()),
            "Grant's own word is kept in the reason"
        );
    }

    // Guards a proposal power turned into a standing grant by passing it on.
    #[test]
    fn a_proposal_holder_cannot_pass_on_power_with_give_give_role_or_make_pass() {
        use core_grant::EndChoice;
        let v = vault();
        let mut p = People::new(&["ann", "ben"], &["scout"]);
        let scout = p.holder("scout");
        let ben = p.holder("ben");
        let g = Give {
            holder: scout,
            role: None,
            powers: [powers::GIVE, powers::ASSIGN_ROLE].into(),
            reach: Reach::At(world("a")),
            kind: GrantKind::Proposal {
                end: EndChoice::Never,
            },
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        p.fold("ann", act_kinds::GIVE, payload(&g))
            .expect("the Owner gives a proposal");
        let give = Give {
            holder: ben,
            role: None,
            powers: [n("notes.write")].into(),
            reach: Reach::At(world("a")),
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let args = payload(&give);
        let mut read = read_state(&v, &p, MachinePart::default(), true);
        let base_entry = read
            .verbs
            .get(&n("notes.list"))
            .expect("the notes verbs are in the table")
            .entry
            .clone();
        let pass_on = [
            ("grant.give", powers::GIVE),
            ("grant.give_role", powers::ASSIGN_ROLE),
            ("grant.make_pass", powers::GIVE),
        ];
        for (verb, power) in &pass_on {
            let mut decl = VerbDecl::write(
                n(verb),
                n("grant.give"),
                n("grant.nothing"),
                classes::WIDEN_OTHERS_GRANT,
                Undo::ByVerb {
                    verb: n("grant.take_back"),
                },
                &[n("notes.keep")],
            );
            decl.power = power.clone();
            let mut entry = base_entry.clone();
            entry.decl = decl;
            let mut rows: BTreeMap<Name, VerbRow> = read
                .verbs
                .iter()
                .map(|r| (r.entry.decl.name.clone(), r.clone()))
                .collect();
            rows.insert(
                n(verb),
                VerbRow {
                    entry,
                    owner: core_pack::CORE,
                    body: VerbBody::NotHere,
                },
            );
            read.verbs = Arc::new(VerbTable::from_rows(rows));
        }
        for (verb, _) in &pass_on {
            let frame = ActInput {
                args: args.clone(),
                ..ActInput::default()
            };
            let req = request(&p, "scout", verb, frame);
            assert_eq!(
                word_of(judged(&read, &req)),
                core_grant::words::GIVER_LACKS_POWER,
                "{verb}"
            );
        }
    }

    // Guards a write committing under a proof key removed after judgement.
    #[test]
    fn at_the_write_the_key_a_person_was_proved_by_must_still_speak_for_them() {
        let v = vault();
        let mut p = People::new(&["ann", "bob"], &[]);
        let bob = p.holder("bob");
        p.give(bob, &[n("notes.write")], Reach::At(world("a")));
        let first = read_state(&v, &p, MachinePart::default(), true);
        let j = judged(
            &first,
            &request(&p, "bob", "notes.write", ActInput::default()),
        )
        .expect("bob holds the power at the call");
        assert!(
            judge_again(&first, &j).is_ok(),
            "the key still speaks for bob"
        );
        let bob_handle = p.keys["bob"].1;
        let bob_key = p.ks.public(&bob_handle).expect("bob's key");
        p.people.unbind_key(&bob_key);
        let newer = read_state(&v, &p, MachinePart::default(), true);
        let r = judge_again(&newer, &j).expect_err("the proof key no longer speaks for bob");
        assert_eq!(r.word, crate::words::POWER_ENDED);
        assert!(
            r.why.contains("no longer speaks for"),
            "the reason names the key: {}",
            r.why
        );
    }

    /// Row checkin-reversible-work-never-asks: an agent let in with its powers by name (no role, no mode row) is asked
    /// nothing for reversible work, and is asked as before for work that reaches an effect its pack declares guarded.
    /// A machine and a pack are handed to Check-in as such an agent (gate-g3-15) and are none: the same write of
    /// theirs waits. Their ask is the Owner's at once: the agent holds the power, and the default that lets its own
    /// work go makes it no answerer of another's ask, so no rung stands before his.
    #[test]
    fn an_agent_with_no_role_writes_with_no_ask_and_a_guarded_act_a_machine_or_a_pack_still_asks() {
        let v = vault();
        let mut p = People::new(&["ann"], &["scribe"]);
        let scribe = p.holder("scribe");
        p.give(
            scribe,
            &[n("notes.write"), n("notes.look_up")],
            Reach::At(world("a")),
        );
        let read = read_state(&v, &p, MachinePart::default(), true);
        let look_up = request(&p, "scribe", "notes.look_up", ActInput::default());
        let look_up = judged(&read, &look_up)
            .expect("the agent holds the power")
            .wait;
        assert!(
            matches!(look_up, Waits::Ask { .. }),
            "its pack guards the effect: {look_up:?}"
        );
        let req = request(&p, "scribe", "notes.write", ActInput::default());
        let j = judged(&read, &req).expect("the agent holds the power");
        let go = Waits::Go(GoBasis::NeverAsk {
            bypassed_by: vec![],
        });
        assert_eq!(j.wait, go, "and is asked nothing");
        for actor in [
            ProvedActor::Machine(MachineId(id("a machine"))),
            ProvedActor::Pack(n("mail")),
        ] {
            let facts = wait_facts(&read, j.call, &j.verb, &req.input, &actor, &j.power);
            let waits = does_it_wait(&read, &facts, &j.power, None).expect("Check-in decides");
            let Waits::Ask { plan, ladder } = waits else {
                panic!("the same write waits: {actor:?}")
            };
            let asks = (core_checkin::AskTo::Ladder, Mode::AlwaysAsk);
            assert_eq!((plan.to, plan.mode), asks, "{actor:?}");
            let asked: Vec<_> = ladder.rungs.iter().map(|r| r.people.clone()).collect();
            assert_eq!(
                asked,
                vec![vec![p.person("ann")]],
                "the Owner alone, at once: {actor:?}"
            );
        }
    }

    /// The undo-send window is read (design `PQ6`): a send that is undone within the window is one-way from the start
    /// while the window is off, and one-way only once the window closes while the vault's Setting holds a time.
    /// A promise (design `PQ6`, the undo-send window is a person's Setting): the window read for a send is the
    /// Setting of the person the act is FOR. A send for a person whose window holds a time is one-way only once
    /// that window closes, while the actor's own window is off.
    #[test]
    fn the_undo_send_window_of_a_send_is_read_for_the_person_the_act_is_for() {
        let p = People::new(&["ann", "bob"], &[]);
        let (ann, bob) = (p.holder("ann"), p.holder("bob"));
        let v = vault_placed(
            &[(
                core_setting::KEY_UNDO_SEND_WINDOW_MS,
                core_setting::SettingPlace::Person(bob.id),
                Value::Int(10_000),
            )],
            false,
        );
        let read = read_state(&v, &p, MachinePart::default(), true);
        // The Owner posts: for nobody else her own window, which is off; for bob his, which holds a time.
        let req = request(&p, "ann", "notes.post", ActInput::default());
        let j = judged(&read, &req).expect("the Owner is judged");
        let undo_for = |for_whom| {
            wait_facts_reaching(
                &read,
                j.call,
                &j.verb,
                &req.input,
                &j.actor,
                &j.power,
                &BTreeSet::new(),
                for_whom,
            )
            .act
            .undo
        };
        assert_eq!(
            undo_for(None),
            core_checkin::Undo::OneWay,
            "the actor's own window is off"
        );
        assert_eq!(undo_for(Some(ann)), core_checkin::Undo::OneWay);
        assert_eq!(
            undo_for(Some(bob)),
            core_checkin::Undo::OneWayOnceSent,
            "the window of the person the send is for"
        );
    }

    #[test]
    fn r4_a_row_the_caller_may_not_see_is_neither_scanned_nor_counted_nor_served() {
        let v = vault();
        let mut p = People::new(&["ann", "bob"], &[]);
        let bob = p.holder("bob");
        p.give(bob, &[powers::READ, n("notes.list")], Reach::At(world("a")));
        let read = read_state(&v, &p, MachinePart::default(), true);
        let j = judged(
            &read,
            &request(&p, "bob", "notes.list", ActInput::default()),
        )
        .expect("bob may list");
        let view = j.view(&read);
        let records = view.scan(&core_rows::memory::TABLE_RECORD, b"");
        assert_eq!(records.len(), 1, "only the memo of world a");
        assert_eq!(
            core_memory::count_rows(
                &view,
                &ScopeValue {
                    reader: bob.id,
                    at: Moment(100),
                    sights: vec![Sight {
                        place: world("b"),
                        window: Window::ALWAYS,
                        floor: u8::MAX
                    }]
                },
                &core_rows::memory::TABLE_RECORD,
                &core_rows::memory::Filter::default()
            ),
            0,
            "a count through the view never meets the withheld row"
        );
        let cut = view.scan_range(&core_rows::memory::TABLE_RECORD, b"", None, 1);
        assert_eq!(cut.len(), 1);
        assert_eq!(
            RowKey::new(core_rows::memory::TABLE_RECORD, cut[0].0.clone()),
            v.memo_a,
            "narrowed before the cut"
        );
        assert!(view.get(&v.memo_b).is_none());
        assert!(
            view.get(&v.note).is_some(),
            "the pack's own plain table is given to its body"
        );
        assert!(
            view.get(&v.message).is_none(),
            "another pack's table is not given"
        );
        assert!(
            view.get(&core_setting::default_row_key(&KEY_ROLE_TABLE))
                .is_none(),
            "the core's own tables are not given to a pack's body"
        );
        let served: Vec<RowKey> = view.served().into_iter().map(|s| s.key).collect();
        let expected: BTreeSet<RowKey> = [v.memo_a.clone(), v.note.clone()].into_iter().collect();
        assert_eq!(
            served,
            expected.into_iter().collect::<Vec<_>>(),
            "served: the memo of world a and the note, in key order"
        );
    }

    /// Need VIEWS-N5: a range is read in windows. The promise: the cut at one row passes the withheld memo of world b,
    /// which sorts first, so the window that held only it is followed by the next, which gives the memo of world a; a
    /// larger limit gives that memo alone, and a page from just after it gives nothing.
    #[test]
    fn a_range_read_in_windows_passes_a_withheld_row_and_gives_the_next_one() {
        let v = vault();
        assert!(
            v.memo_b.key < v.memo_a.key,
            "the withheld memo sorts first, so the first window holds only it"
        );
        let mut p = People::new(&["ann", "bob"], &[]);
        let bob = p.holder("bob");
        p.give(bob, &[powers::READ, n("notes.list")], Reach::At(world("a")));
        let read = read_state(&v, &p, MachinePart::default(), true);
        let view = judged(
            &read,
            &request(&p, "bob", "notes.list", ActInput::default()),
        )
        .expect("bob may list")
        .view(&read);
        let table = &core_rows::memory::TABLE_RECORD;
        let keys = |rows: Vec<(Vec<u8>, core_rows::store::Row)>| {
            rows.into_iter()
                .map(|(k, _)| RowKey::new(table.clone(), k))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys(view.scan_range(table, b"", None, 1)),
            vec![v.memo_a.clone()],
            "the cut at one"
        );
        assert_eq!(
            keys(view.scan_range(table, b"", None, 5)),
            vec![v.memo_a.clone()],
            "the range ends"
        );
        assert!(
            view.scan_range(table, &[v.memo_a.key.as_slice(), &[0]].concat(), None, 1)
                .is_empty(),
            "after it"
        );
    }

    /// A promise (card T13): a pack's own Grant is bound to the content hash it came with. While that hash is a
    /// candidate the Grant is inert and the pack's job is refused Grant's word; once the hash is in force the Grant
    /// counts; a Grant the catalogue row does not record, given later by a holder, counts as before.
    /// Old fix GA2 and old fix GA30: the judgement made again just before the write uses the first verdict only while the
    /// Grant it stood on still counts (a pack's Grant, for the content hash in force then).
    #[test]
    fn t13_a_packs_grant_that_came_with_an_install_counts_only_while_its_hash_is_in_force() {
        let mut p = People::new(&["ann"], &[]);
        let grant = p.give(
            pack_holder(&n("notes")),
            &[n("notes.write")],
            Reach::At(world("a")),
        );
        let job = Origin::Job {
            pack: n("notes"),
            job: n("notes.sweep"),
            work: id("work"),
        };
        let req = request(&p, "ann", "notes.write", ActInput::default());
        let judged_in = |v: &Vault| {
            judge_call(
                &read_state(v, &p, MachinePart::default(), true),
                &req,
                &job,
                &challenge(),
                None,
                None,
                &[],
            )
        };
        let candidate = vault_built(&[], false, Some((grant, false)));
        assert_eq!(
            word_of(judged_in(&candidate)),
            core_grant::words::MISSING_POWER,
            "a candidate's Grant is inert"
        );
        let in_force = vault_built(&[], false, Some((grant, true)));
        let j =
            judged_in(&in_force).expect("the Grant counts while the hash it came with is in force");
        assert_eq!(j.under(), vec![grant.0]);
        judged_in(&vault()).expect("a Grant the row does not record counts");
        // At the write as at the call: judged again on a state where that hash is not in force, the act's power is not live.
        // (The two states are two stores: the judgement is handed as one made at their start, so neither reads as older.)
        let j = Judged { seq: 0, ..j };
        let again = |v: &Vault| judge_again(&read_state(v, &p, MachinePart::default(), true), &j);
        assert_eq!(
            again(&in_force)
                .expect("on the state it was judged on the power is live")
                .under
                .len(),
            1
        );
        let ended = again(&candidate).expect_err("the Grant no longer counts");
        assert_eq!(ended.word, crate::words::POWER_ENDED);
        assert!(ended.why.contains("content hash"), "{}", ended.why);
    }

    /// A promise (card T10): each guard is a risky Setting. On, which is the default, the Owner's own guarded act is
    /// held for ONE confirm on the Owner's own proof, and another actor's goes with no ask only under a Grant of the
    /// Owner's that names the guard's key; switched off by the Owner, his own act goes and its basis names the guard.
    #[test]
    fn t10_a_guard_is_a_risky_setting_the_owner_switches_off_and_a_grant_of_the_owners_names() {
        let guard = GuardedEffect::KeysOrRecoveryChange;
        let key = guard.switch_key().expect("the guard has a switch");
        let reached: BTreeSet<Name> = [guard.name()].into_iter().collect();
        let mut p = People::new(&["ann", "bob", "cy"], &[]);
        let (ann, bob, cy) = (p.holder("ann"), p.holder("bob"), p.holder("cy"));
        p.give(
            bob,
            &[
                n("notes.write"),
                core_grant::judge::setting_key_power(&key).expect("the key is named by a power"),
            ],
            Reach::Vault,
        );
        p.give(cy, &[n("notes.write")], Reach::Vault);
        let waits = |v: &Vault, caller: &'static str| {
            let read = read_state(v, &p, MachinePart::default(), true);
            let req = request(&p, caller, "notes.write", ActInput::default());
            let j = judged(&read, &req).expect("the caller holds the power");
            // The Owner's proof is of owner grade here (the bench's keys are not); nobody else's is.
            let ProvedActor::Person(proved) = j.actor.clone() else {
                panic!("a person is proved")
            };
            let actor = ProvedActor::Person(Proved {
                owner_grade: caller == "ann",
                ..proved
            });
            let facts = wait_facts_reaching(
                &read, j.call, &j.verb, &req.input, &actor, &j.power, &reached, None,
            );
            does_it_wait(&read, &facts, &j.power, None).expect("Check-in decides")
        };
        let on = vault();
        let Waits::Ask { plan, ladder } = waits(&on, "ann") else {
            panic!("the Owner's own guarded act is held")
        };
        assert_eq!(
            plan.to,
            core_checkin::AskTo::OwnProof(PersonId(ann.id)),
            "for her one confirm on her own proof"
        );
        assert_eq!(
            ladder
                .rungs
                .iter()
                .map(|r| r.people.clone())
                .collect::<Vec<_>>(),
            vec![vec![PersonId(ann.id)]],
            "one rung, the actor"
        );
        assert_eq!(
            waits(&on, "bob"),
            Waits::Go(GoBasis::GuardGranted(vec![guard])),
            "a Grant of the Owner's names the guard for bob"
        );
        assert!(
            matches!(waits(&on, "cy"), Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Ladder),
            "no Grant names it for cy: an ask to the ladder"
        );
        let off = vault_with(&[(key, Value::Bool(false))], false);
        assert_eq!(
            waits(&off, "ann"),
            Waits::Go(GoBasis::GuardOff(vec![guard])),
            "switched off: the Owner's own act goes"
        );
        assert!(
            matches!(waits(&off, "cy"), Waits::Ask { .. }),
            "the Owner's switch speaks for the Owner's own act only"
        );
    }

    #[test]
    fn t10_widening_off_reads_model_and_honors_vault_row() {
        use core_checkin::{Author, ModeRow, Subject, Whom, mode_row_id};
        use core_decls::grant::roles;

        let key = GuardedEffect::WorldWideningByAgent
            .switch_key()
            .expect("world widening has a switch");
        let reached: BTreeSet<Name> = [core_checkin::effects::WORLD_WIDENING]
            .into_iter()
            .collect();
        let mut p = People::new(&["ann"], &["bot"]);
        let bot = p.holder("bot");
        p.fold(
            "ann",
            act_kinds::GIVE,
            payload(&Give {
                holder: bot,
                role: Some(roles::DEPUTY),
                powers: [n("notes.write")].into_iter().collect(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("Owner gives bot Deputy role with notes.write");

        let sure = TypedAnswer::Label {
            label: core_checkin::port::labels::GO,
            chance_permille: 990,
        };
        let unsure = TypedAnswer::Label {
            label: core_checkin::port::labels::GO,
            chance_permille: 500,
        };
        let facts_for = |read: &ReadState, class: Name, undo: core_checkin::Undo| {
            let req = request(&p, "bot", "notes.write", ActInput::default());
            let j = judged(read, &req).expect("bot holds the power");
            assert_eq!(j.power.agent, AgentReach::Acts);
            let mut facts = wait_facts_reaching(
                read, j.call, &j.verb, &req.input, &j.actor, &j.power, &reached, None,
            );
            assert_eq!(facts.actor.role, Some(roles::DEPUTY));
            assert_eq!(facts.actor.kind, PersonKind::Agent);
            assert!(!facts.actor.is_owner);
            facts.act.class = class;
            facts.act.undo = undo;
            (j.power, facts)
        };

        // Guard ON (default): Deputy MEMBER_ADD + WORLD_WIDENING does NOT query the model and asks Affected.
        let v_on = vault();
        let read_on = read_state(&v_on, &p, MachinePart::default(), true);
        let (power_on, add_on) =
            facts_for(&read_on, classes::MEMBER_ADD, core_checkin::Undo::Undoable);
        assert!(!reads_a_model(&read_on, &add_on, &power_on));
        assert!(matches!(
            does_it_wait(&read_on, &add_on, &power_on, Some(&sure)).expect("decides"),
            Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Affected && plan.mode == Mode::AlwaysAsk
        ));

        // Guard OFF, no mode rows:
        // - Deputy MEMBER_ADD + WORLD_WIDENING reads the model: Sure -> Go(ModelSure), Unsure/None -> Ask(Ladder, AskWhenUnsure).
        // - Deputy WIDEN_OTHERS_GRANT + WORLD_WIDENING keeps role default AskWhenUnsure (ModelUse::Never) -> Ask(Ladder, AskWhenUnsure).
        let v_off = vault_with(&[(key.clone(), Value::Bool(false))], false);
        let read_off = read_state(&v_off, &p, MachinePart::default(), true);
        let (power_off, add_off) =
            facts_for(&read_off, classes::MEMBER_ADD, core_checkin::Undo::Undoable);
        assert!(
            reads_a_model(&read_off, &add_off, &power_off),
            "widening off exposes MEMBER_ADD's AskWhenUnsure so the Gate calls the sure-model port"
        );
        assert_eq!(
            does_it_wait(&read_off, &add_off, &power_off, Some(&sure)).expect("decides"),
            Waits::Go(GoBasis::ModelSure)
        );
        for answer in [None, Some(&unsure)] {
            assert!(matches!(
                does_it_wait(&read_off, &add_off, &power_off, answer).expect("decides"),
                Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Ladder && plan.mode == Mode::AskWhenUnsure
            ));
        }
        let (power_widen, widen_off) = facts_for(
            &read_off,
            classes::WIDEN_OTHERS_GRANT,
            core_checkin::Undo::OneWay,
        );
        assert!(matches!(
            does_it_wait(&read_off, &widen_off, &power_widen, Some(&sure)).expect("decides"),
            Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Ladder && plan.mode == Mode::AskWhenUnsure
        ));

        // Guard OFF + PolicyHolder vault row setting WIDEN_OTHERS_GRANT to NeverAsk: goes on NeverAskByRow.
        let about = Subject::Class(classes::WIDEN_OTHERS_GRANT);
        let author = Author::PolicyHolder(p.person("ann"));
        let vault_row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Role(roles::DEPUTY), &author),
            about,
            at: Reach::Vault,
            whom: Whom::Role(roles::DEPUTY),
            mode: Mode::NeverAsk,
            author,
        };
        let v_row = vault_built_with_rows(
            &[(key, core_setting::SettingPlace::Vault, Value::Bool(false))],
            false,
            None,
            &[vault_row.clone()],
        );
        let read_row = read_state(&v_row, &p, MachinePart::default(), true);
        let (power_row, widen_row) = facts_for(
            &read_row,
            classes::WIDEN_OTHERS_GRANT,
            core_checkin::Undo::OneWay,
        );
        assert!(!reads_a_model(&read_row, &widen_row, &power_row));
        assert_eq!(
            does_it_wait(&read_row, &widen_row, &power_row, None).expect("decides"),
            Waits::Go(GoBasis::NeverAskByRow(vec![vault_row.id]))
        );

        // GR-8 (AgentReach::Proposes) still forces AlwaysAsk and suppresses model reads even with widening off.
        let mut proposes_power = power_row;
        proposes_power.agent = AgentReach::Proposes;
        assert!(!reads_a_model(&read_row, &widen_row, &proposes_power));
        assert!(matches!(
            does_it_wait(&read_row, &widen_row, &proposes_power, Some(&sure)).expect("decides"),
            Waits::Ask { plan, .. } if plan.to == core_checkin::AskTo::Ladder && plan.mode == Mode::AlwaysAsk
        ));
    }

    /// A door (the owner's ruling of 1 Dec 2026, card T10: "a risky Setting is changed by the Owner, or under a Grant
    /// of the Owner's that names it"): the Grant must name the key for EVERY holder the act runs under who is no
    /// Owner. An act for a holder with no such Grant is refused, whichever of the two is the caller; an Owner on the
    /// way names nothing and takes nothing away.
    #[test]
    fn t10_a_risky_key_is_changed_under_the_owners_grant_only_when_it_names_the_key_for_every_holder_on_the_way()
     {
        let key = GuardedEffect::KeysOrRecoveryChange
            .switch_key()
            .expect("the guard has a switch");
        let mut p = People::new(&["ann", "bob", "cy"], &[]);
        let (ann, bob, cy) = (p.holder("ann"), p.holder("bob"), p.holder("cy"));
        let named = p.give(
            bob,
            &[
                n("notes.write"),
                core_grant::judge::setting_key_power(&key).expect("the key is named by a power"),
            ],
            Reach::Vault,
        );
        p.give(cy, &[n("notes.write")], Reach::Vault);
        let v = vault();
        let read = read_state(&v, &p, MachinePart::default(), true);
        let change = |caller: &'static str, for_whom: Option<Holder>| {
            let req = CallReq {
                for_whom,
                ..request(&p, caller, "notes.write", ActInput::default())
            };
            let j = judged(&read, &req).expect("every holder on the way holds the verb's power");
            may_change_key(&read, &j.actor, &j.power, &key)
        };
        let under_the_grant = Ok(core_setting::MayChange::UnderOwnerGrant(named.0));
        assert_eq!(
            change("bob", None),
            under_the_grant,
            "the Owner's Grant names the key for bob"
        );
        assert_eq!(
            word_of(change("bob", Some(cy))),
            core_setting::words::RISKY_NEEDS_OWNER,
            "no Grant names it for cy, whom the act is for"
        );
        assert_eq!(
            word_of(change("cy", Some(bob))),
            core_setting::words::RISKY_NEEDS_OWNER,
            "nor for cy as the caller"
        );
        assert_eq!(
            change("bob", Some(ann)),
            under_the_grant,
            "an Owner on the way takes nothing away"
        );
        // An Owner by role proved by a key BELOW owner grade acts as any other person: named beside a holder whose
        // Grant names the key, the Owner is still judged, and no Grant names the key for the Owner.
        let weak_owner = |for_whom: Option<Holder>| {
            let req = CallReq {
                for_whom,
                ..request(&p, "ann", "notes.write", ActInput::default())
            };
            let j = judged(&read, &req).expect("the Owner holds the verb's power");
            let ProvedActor::Person(proved) = j.actor.clone() else {
                panic!("a person calls")
            };
            may_change_key(
                &read,
                &ProvedActor::Person(Proved {
                    owner_grade: false,
                    ..proved
                }),
                &j.power,
                &key,
            )
        };
        assert_eq!(
            word_of(weak_owner(Some(bob))),
            core_setting::words::RISKY_NEEDS_OWNER,
            "not on the Grant of the holder the act is for"
        );
        assert_eq!(
            word_of(weak_owner(None)),
            core_setting::words::RISKY_NEEDS_OWNER,
            "nor alone"
        );
    }

    /// A promise (Line's payer rule through Check-in's ladder): when the pending hold of an act is on another payer's
    /// line, the payer's own answer is asked before anything is held. An act that would go at once waits for the
    /// payer alone; an act that asks the ladder gets the payer's rung first.
    #[test]
    fn the_payer_of_a_pending_hold_is_asked_first_and_alone_when_the_act_itself_would_go() {
        let v = vault();
        let mut p = People::new(&["ann", "bob"], &[]);
        let bob = p.holder("bob");
        p.give(bob, &[n("notes.send")], Reach::Vault);
        let read = read_state(&v, &p, MachinePart::default(), true);
        let payer = PersonId(id("the payer of the line"));
        // The Owner's write goes at once; with a payer to ask it waits for that payer alone.
        let req = request(&p, "ann", "notes.write", ActInput::default());
        let j = judged(&read, &req).expect("the Owner is judged");
        let facts = wait_facts(&read, j.call, &j.verb, &req.input, &j.actor, &j.power);
        assert!(matches!(
            does_it_wait_paying(&read, &facts, &j.power, None, None),
            Ok(Waits::Go(_))
        ));
        let Ok(Waits::Ask { plan, ladder }) =
            does_it_wait_paying(&read, &facts, &j.power, None, Some(payer))
        else {
            panic!("the act waits for the payer")
        };
        assert_eq!(plan.to, core_checkin::AskTo::Payer(payer));
        assert_eq!(
            ladder
                .rungs
                .iter()
                .map(|r| r.people.clone())
                .collect::<Vec<_>>(),
            vec![vec![payer]],
            "one rung, the payer"
        );
        // Bob's send asks the ladder (his Grant names no role); the payer's rung comes first.
        let req = request(&p, "bob", "notes.send", ActInput::default());
        let j = judged(&read, &req).expect("bob is judged");
        let facts = wait_facts(&read, j.call, &j.verb, &req.input, &j.actor, &j.power);
        let waits = does_it_wait_paying(&read, &facts, &j.power, None, Some(payer));
        let Ok(Waits::Ask { plan, ladder }) = waits else {
            panic!("bob's send asks")
        };
        assert_eq!(plan.to, core_checkin::AskTo::Ladder);
        assert_eq!(
            ladder.rungs.first().map(|r| r.people.clone()),
            Some(vec![payer]),
            "the payer's own answer is the first rung"
        );
        assert!(
            ladder.rungs.len() > 1,
            "the ladder of the act follows: {:?}",
            ladder.rungs
        );
    }

    /// A promise (card T13): the one context a body is called with carries its reader's scope, made from proved
    /// facts and never from the input. Two callers of one verb with the same input are handed their own sight: the
    /// Owner the world of the act up to the sealed band, a holder of a Grant at one place that place below it.
    #[test]
    fn t13_the_context_of_an_act_carries_its_callers_scope_from_proved_facts() {
        let v = vault();
        let mut p = People::new(&["ann", "bob"], &[]);
        let bob = p.holder("bob");
        p.give(bob, &[powers::READ, n("notes.list")], Reach::At(world("a")));
        let read = read_state(&v, &p, MachinePart::default(), true);
        let frame = ActInput::default();
        let of_owner = judged(&read, &request(&p, "ann", "notes.list", frame.clone()))
            .expect("the Owner may list")
            .context();
        let of_bob = judged(&read, &request(&p, "bob", "notes.list", frame))
            .expect("bob may list")
            .context();
        assert_eq!(of_owner.place, of_bob.place, "the same place of the act");
        assert_eq!(
            of_owner
                .scope
                .sights
                .iter()
                .map(|s| (s.place, s.floor))
                .collect::<Vec<_>>(),
            vec![(world("a"), level::SEALED)]
        );
        assert_eq!(of_bob.scope.reader, bob.id);
        assert_eq!(
            of_bob
                .scope
                .sights
                .iter()
                .map(|s| (s.place, s.floor))
                .collect::<Vec<_>>(),
            vec![(world("a"), level::RESTRICTED)]
        );
    }

    #[test]
    fn the_owner_sees_every_world_and_a_core_body_the_whole_shown_view() {
        let v = vault();
        let p = People::new(&["ann"], &[]);
        let read = read_state(&v, &p, MachinePart::default(), true);
        let j = judged(
            &read,
            &request(&p, "ann", "notes.list", ActInput::default()),
        )
        .expect("the Owner may list");
        assert!(matches!(j.readers[0], Reader::Everything { .. }));
        let view = j.view(&read);
        assert_eq!(view.scan(&core_rows::memory::TABLE_RECORD, b"").len(), 2);
        assert!(
            view.get(&v.message).is_none(),
            "the Owner's pack body still reads no other pack's table"
        );
        let core = NarrowedView::new(&read, BodyOf::Core, j.readers[0].clone(), Vec::new());
        assert!(
            core.get(&v.message).is_some(),
            "a core body reads every pack's table"
        );
        assert!(
            core.get(&core_setting::default_row_key(&KEY_ROLE_TABLE))
                .is_some(),
            "and the core's own tables"
        );
    }

    /// F07 of the batch read of M1: the reader made from a Grant that is narrowed for the read power below its reach
    /// shows its holder nothing of the narrowed place; a Grant of the same holder that is not narrowed keeps its sight.
    #[test]
    fn f07_a_grant_narrowed_for_read_below_its_reach_never_shows_the_narrowed_place() {
        use core_scope::ScopeValueRules;
        let v = vault();
        let mut p = People::new(&["ann", "bob"], &[]);
        let bob = p.holder("bob");
        let grant = p.give(bob, &[powers::READ], Reach::At(world("a")));
        p.give(bob, &[powers::READ], Reach::At(world("b")));
        let narrowed = Place {
            project: Axis::One(id("the narrowed project")),
            ..world("a")
        };
        let shows = |p: &People, place: &Place| {
            let read = read_state(&v, p, MachinePart::default(), true);
            scope_of(&read, &bob, read.folded.role_value())
                .value_over(&[place.world].into_iter().collect())
                .admits(place, Moment(10), level::PRIVATE)
        };
        assert!(
            shows(&p, &world("a")) && shows(&p, &narrowed) && shows(&p, &world("b")),
            "before the narrowing the Grant shows its whole reach"
        );
        let narrow = core_grant::fold::Narrow {
            grant,
            at: Reach::At(narrowed),
            removes: [powers::READ].into_iter().collect(),
            lower_maxima: BTreeMap::new(),
        };
        p.fold("ann", act_kinds::NARROW, payload(&narrow))
            .expect("the Owner narrows the Grant she gave");
        assert!(
            !shows(&p, &narrowed),
            "the narrowed place is not shown through the narrowed Grant"
        );
        assert!(
            shows(&p, &world("b")),
            "a Grant that is not narrowed still gives its sight"
        );
    }

    #[test]
    fn ga_10_a_copy_that_has_not_joined_may_read_and_write_inside_and_may_not_send() {
        let v = vault();
        let p = People::new(&["ann"], &[]);
        let read = read_state(&v, &p, MachinePart::default(), false);
        assert!(
            judged(
                &read,
                &request(&p, "ann", "notes.list", ActInput::default())
            )
            .is_ok(),
            "a read goes on"
        );
        assert!(
            judged(
                &read,
                &request(&p, "ann", "notes.write", ActInput::default())
            )
            .is_ok(),
            "a write inside the Store goes on"
        );
        assert_eq!(
            word_of(judged(
                &read,
                &request(&p, "ann", "notes.send", ActInput::default())
            )),
            crate::words::COPY_NOT_JOINED
        );
        // A hand-over of the core's own (`secret.lend`, `secret.reveal`): no port is declared, a kept value leaves.
        let mut hand_over = read
            .tables
            .verbs
            .get(&Name::new("notes.write"))
            .expect("the bench declares the verb")
            .decl
            .clone();
        hand_over.losses = vec![core_decls::setting::Loss::SecretLeaving];
        assert_eq!(
            copy_may_act(&read, &hand_over)
                .expect_err("a kept value does not leave an unjoined copy")
                .word,
            crate::words::COPY_NOT_JOINED
        );
        let joined = read_state(&v, &p, MachinePart::default(), true);
        assert!(
            copy_may_act(&joined, &hand_over).is_ok(),
            "once joined, the hand-over is judged"
        );
        assert!(
            judged(
                &joined,
                &request(&p, "ann", "notes.send", ActInput::default())
            )
            .is_ok(),
            "once joined, the send is judged"
        );
    }

    #[test]
    fn an_audience_narrows_the_view_and_binds_what_was_served() {
        let v = vault();
        let mut p = People::new(&["ann", "carol"], &[]);
        let carol = p.holder("carol");
        p.give(carol, &[powers::READ], Reach::At(world("b")));
        let read = read_state(&v, &p, MachinePart::default(), true);
        let frame = ActInput {
            audience: vec![Named::Person(carol.id)],
            ..ActInput::default()
        };
        let j =
            judged(&read, &request(&p, "ann", "notes.show", frame)).expect("the Owner may show");
        assert_eq!(j.audience.readers.len(), 1);
        let view = j.view(&read);
        let rows = view.scan(&core_rows::memory::TABLE_RECORD, b"");
        assert_eq!(
            rows.len(),
            1,
            "the Owner sees both memos; the view shows only what carol may see"
        );
        let bound = j
            .audience
            .bind(&view.shown(), Moment(100))
            .expect("what was served may be shown to carol");
        assert_eq!(bound.readers, vec![carol.id]);
        let wider = Shown {
            row: id("memo a"),
            place: world("a"),
            written: Moment(10),
            level: level::PRIVATE,
        };
        assert_eq!(
            word_of(j.audience.bind(&[wider], Moment(100))),
            core_scope::words::AUDIENCE_WIDER
        );
    }

    /// A source that cannot be found is no band (SC26): what the view served is unproved, and it is bound for nobody,
    /// the Owner included. A served row whose sources are proved is bound as before.
    #[test]
    fn an_answer_with_a_source_that_cannot_be_found_is_unproved_and_bound_for_nobody() {
        let v = vault_made(None, true);
        let p = People::new(&["ann"], &[]);
        let read = read_state(&v, &p, MachinePart::default(), true);
        let ann = p.holder("ann");
        let frame = ActInput {
            audience: vec![Named::Person(ann.id)],
            ..ActInput::default()
        };
        let j = judged(&read, &request(&p, "ann", "notes.show", frame))
            .expect("the Owner may show to herself");
        let core_view = || {
            NarrowedView::new(
                &read,
                BodyOf::Core,
                scope_of(&read, &ann, read.folded.role_value()),
                Vec::new(),
            )
        };
        let unproved = core_view();
        assert!(
            unproved.get(&v.memo_b).is_some(),
            "a core body is given the row written from a record that is not here"
        );
        assert_eq!(unproved.sources(), Sources::Unproved);
        assert_eq!(
            word_of(j.audience.bind_sources(&unproved.sources(), Moment(100))),
            words::SOURCE_UNPROVED
        );
        let proved = core_view();
        assert!(proved.get(&v.memo_a).is_some());
        assert!(matches!(proved.sources(), Sources::Proved(rows) if rows.len() == 1));
        j.audience
            .bind_sources(&proved.sources(), Moment(100))
            .expect("the Owner is shown the row whose sources are proved");
    }

    #[test]
    fn a_machine_and_a_job_are_proved_and_a_job_runs_under_its_packs_own_grant() {
        let v = vault();
        let mut p = People::new(&["ann"], &[]);
        let mut ks = Keystore::in_memory();
        let h = ks.generate();
        let key = ks.public(&h).expect("the machine's key");
        let mut machines = MachinePart::default();
        let mid = MachineId::of_key(&key);
        machines.admit(MachineRecord {
            id: mid,
            key,
            class: MachineClass::Yours,
            residence: Residence(0),
            standing: MachineStanding::In,
        });
        let read = read_state(&v, &p, machines.clone(), true);
        let mut req = request(&p, "ann", "notes.write", ActInput::default());
        req.presented = Presented::Key {
            key,
            signature: ks
                .sign(
                    &h,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &challenge().message(),
                )
                .expect("signs"),
        };
        assert_eq!(
            prove_actor(&read, &req, &Origin::Host, &challenge()),
            Ok(ProvedActor::Machine(mid))
        );
        machines.remove(&mid);
        let gone = read_state(&v, &p, machines, true);
        assert_eq!(
            word_of(prove_actor(&gone, &req, &Origin::Host, &challenge())),
            words::MACHINE_NOT_STANDING
        );

        let job = Origin::Job {
            pack: n("notes"),
            job: n("notes.sweep"),
            work: id("work"),
        };
        assert_eq!(
            prove_actor(&read, &req, &job, &challenge()),
            Ok(ProvedActor::Pack(n("notes")))
        );
        let stranger = Origin::Job {
            pack: n("calendar"),
            job: n("calendar.sweep"),
            work: id("work"),
        };
        assert_eq!(
            word_of(prove_actor(&read, &req, &stranger, &challenge())),
            words::PACK_NOT_INSTALLED
        );
        assert_eq!(
            word_of(judge_call(&read, &req, &job, &challenge(), None, None, &[])),
            core_grant::words::MISSING_POWER
        );
        p.give(
            pack_holder(&n("notes")),
            &[n("notes.write")],
            Reach::At(world("a")),
        );
        let granted = read_state(&v, &p, MachinePart::default(), true);
        let j = judge_call(&granted, &req, &job, &challenge(), None, None, &[])
            .expect("the pack's own Grant gives it");
        assert_eq!(j.actor.holder(), pack_holder(&n("notes")));
    }

    // Guards against a guarded effect going on one holder's Grant alone.
    #[test]
    fn a_guard_granted_to_one_holder_on_the_way_does_not_cover_another_holder() {
        let guard = GuardedEffect::KeysOrRecoveryChange;
        let key = guard.switch_key().expect("the guard has a switch");
        let reached: BTreeSet<Name> = [guard.name()].into_iter().collect();
        let mut p = People::new(&["ann", "bob", "cy"], &[]);
        let (bob, cy) = (p.holder("bob"), p.holder("cy"));
        p.give(
            bob,
            &[
                n("notes.write"),
                core_grant::judge::setting_key_power(&key).expect("the key is named by a power"),
            ],
            Reach::Vault,
        );
        p.give(cy, &[n("notes.write")], Reach::Vault);
        let v = vault();
        let read = read_state(&v, &p, MachinePart::default(), true);
        let waits = |caller: &str, for_whom: Option<Holder>| {
            let mut req = request(&p, caller, "notes.write", ActInput::default());
            req.for_whom = for_whom;
            let j = judged(&read, &req).expect("every holder on the way holds the power");
            let facts = wait_facts_reaching(
                &read, j.call, &j.verb, &req.input, &j.actor, &j.power, &reached, None,
            );
            does_it_wait(&read, &facts, &j.power, None).expect("Check-in decides")
        };
        assert_eq!(
            waits("bob", None),
            Waits::Go(GoBasis::GuardGranted(vec![guard])),
            "the named holder alone goes"
        );
        assert!(
            matches!(waits("bob", Some(cy)), Waits::Ask { .. }),
            "cy on the way has no naming Grant: an ask"
        );
        assert!(
            matches!(waits("cy", Some(bob)), Waits::Ask { .. }),
            "cy as caller has no naming Grant: an ask"
        );
    }

    // Guards against a forged machine proof riding on a known machine id.
    #[test]
    fn a_machine_whose_signature_over_the_challenge_does_not_verify_is_not_proved() {
        let v = vault();
        let p = People::new(&["ann"], &[]);
        let mut ks = Keystore::in_memory();
        let h = ks.generate();
        let key = ks.public(&h).expect("the machine's key");
        let mut machines = MachinePart::default();
        let mid = MachineId::of_key(&key);
        machines.admit(MachineRecord {
            id: mid,
            key,
            class: MachineClass::Yours,
            residence: Residence(0),
            standing: MachineStanding::In,
        });
        let read = read_state(&v, &p, machines, true);
        let mut req = request(&p, "ann", "notes.write", ActInput::default());
        req.presented = Presented::Key {
            key,
            signature: ks
                .sign(
                    &h,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &challenge().message(),
                )
                .expect("signs"),
        };
        assert_eq!(
            prove_actor(&read, &req, &Origin::Host, &challenge()),
            Ok(ProvedActor::Machine(mid)),
            "a signing machine is proved"
        );
        req.presented = Presented::Key {
            key,
            signature: ks
                .sign(
                    &h,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    b"a different message",
                )
                .expect("signs"),
        };
        assert_eq!(
            word_of(prove_actor(&read, &req, &Origin::Host, &challenge())),
            core_people::words::BAD_PROOF,
            "a signature over another message proves no machine"
        );
    }

    // Guards against a downgraded write committing on a proposal Grant alone.
    #[test]
    fn a_write_judged_under_an_ordinary_grant_does_not_commit_when_only_a_proposal_grant_stays() {
        use core_grant::EndChoice;
        let v = vault();
        let mut p = People::new(&["ann"], &["scout"]);
        let scout = p.holder("scout");
        let proposal = {
            let g = Give {
                holder: scout,
                role: None,
                powers: [n("notes.write")].into(),
                reach: Reach::At(world("a")),
                kind: GrantKind::Proposal {
                    end: EndChoice::Never,
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            let act = p
                .fold("ann", act_kinds::GIVE, payload(&g))
                .expect("the Owner gives a proposal Grant");
            GrantId::of(&[&act.0.to_stored()])
        };
        let _ = proposal;
        let ordinary = p.give(scout, &[n("notes.write")], Reach::At(world("a")));
        let read = read_state(&v, &p, MachinePart::default(), true);
        let req = request(&p, "scout", "notes.write", ActInput::default());
        let j = judged(&read, &req).expect("scout holds the power");
        assert!(
            !j.power.is_proposal_grant(),
            "judged under the ordinary Grant"
        );
        assert!(
            judge_again(&read, &j).is_ok(),
            "it commits while the ordinary Grant stands"
        );
        p.take_back("ann", ordinary);
        let after = read_state(&v, &p, MachinePart::default(), true);
        let live = judged(&after, &req).expect("the proposal Grant still gives the power");
        assert!(
            live.power.is_proposal_grant(),
            "live judgement now stands on the proposal Grant alone"
        );
        let refused = judge_again(&after, &j).expect_err("a downgraded write must not commit");
        assert_eq!(refused.word, crate::words::POWER_ENDED);
    }

    #[test]
    fn the_words_of_this_module_are_declared_names() {
        let w = words::words();
        let set: BTreeSet<&Name> = w.iter().collect();
        assert_eq!(set.len(), w.len(), "no word twice");
        assert!(w.iter().all(|x| x.is_under(&n("gate"))));
    }

    #[test]
    fn run_proposal_forces_proposal_wait_and_excludes_lineage_without_touching_reads() {
        let v = vault();
        let mut p = People::new(&["ann", "parent-agent"], &["scribe"]);
        let scribe = p.holder("scribe");
        p.give(
            scribe,
            &[powers::READ, n("notes.write"), n("notes.list")],
            Reach::At(world("a")),
        );
        let read = read_state(&v, &p, MachinePart::default(), true);

        let w_req = request(&p, "scribe", "notes.write", ActInput::default());
        let w_j = judged(&read, &w_req).expect("scribe holds notes.write");
        let mut w_facts = wait_facts(
            &read,
            w_j.call,
            &w_j.verb,
            &w_req.input,
            &w_j.actor,
            &w_j.power,
        );
        assert!(matches!(
            does_it_wait(&read, &w_facts, &w_j.power, None),
            Ok(Waits::Go(_))
        ));

        w_facts.run_proposal = true;
        w_facts.never_answers.insert(p.person("parent-agent").0);
        assert!(!reads_a_model(&read, &w_facts, &w_j.power));
        let Waits::Ask { plan, ladder } =
            does_it_wait(&read, &w_facts, &w_j.power, None).expect("forced proposal waits")
        else {
            panic!("run_proposal must force Ask");
        };
        assert_eq!(plan.mode, Mode::AlwaysAsk);
        assert_eq!(plan.silence, core_checkin::Silence::Hold);
        let asked: Vec<PersonId> = ladder
            .rungs
            .iter()
            .flat_map(|r| r.people.iter().copied())
            .collect();
        assert!(asked.contains(&p.person("ann")));
        assert!(!asked.contains(&p.person("parent-agent")));
        assert!(!asked.contains(&p.person("scribe")));

        let r_req = request(&p, "scribe", "notes.list", ActInput::default());
        let r_j = judged(&read, &r_req).expect("scribe holds notes.list");
        let mut r_facts = wait_facts(
            &read,
            r_j.call,
            &r_j.verb,
            &r_req.input,
            &r_j.actor,
            &r_j.power,
        );
        r_facts.run_proposal = true;
        assert!(matches!(
            does_it_wait(&read, &r_facts, &r_j.power, None),
            Ok(Waits::Go(GoBasis::Read))
        ));
    }

    // A write-only Grant must never widen a holder's sights, or its view reads rows its Grant never gave it to read.
    #[test]
    fn a_write_only_grant_gives_no_sight_and_no_every_world_read() {
        let v = vault();
        let mut p = People::new(&["ann", "bob", "cy"], &[]);
        let bob = p.holder("bob");
        p.give(bob, &[n("notes.write")], Reach::Vault);
        p.give(bob, &[n("notes.write")], Reach::At(world("a")));
        p.give(p.holder("cy"), &[powers::READ], Reach::Vault);
        let read = read_state(&v, &p, MachinePart::default(), true);
        let scope = scope_of(&read, &bob, read.folded.role_value());
        assert!(
            !matches!(scope, Reader::EveryWorld { .. }),
            "a write-only vault Grant is no every-world read"
        );
        let Reader::Value(value) = &scope else {
            panic!("a holder with no read Grant reads by sights alone")
        };
        assert!(
            value.sights.iter().all(|s| s.place != world("a")),
            "a write-only place Grant gives no sight at its place"
        );
        assert!(
            matches!(
                scope_of(&read, &p.holder("cy"), read.folded.role_value()),
                Reader::EveryWorld { .. }
            ),
            "a read Grant at the vault still reads every world"
        );
    }

    /// The vault's part once the Owner's first act roots it (GR-8 reads the rooting).
    fn rooted_by_the_owner(p: &People) -> core_vault::VaultPart {
        let owner_key = p.ks.public(&p.keys["ann"].1).expect("the Owner's key");
        let first = SignedAct::sign(
            ActBody {
                vault: None,
                kind: core_vault::part::KIND_FIRST_ACT,
                payload: postcard::to_allocvec(&core_vault::part::FirstAct {
                    nonce: [7; 32],
                    rooted_by: core_vault::part::RootedBy::OwnerKey,
                })
                .expect("the first act encodes"),
                signer: owner_key,
                seq: 1,
                parents: Vec::new(),
                at: Moment(1),
                actor: None,
            },
            &p.ks,
            &p.keys["ann"].1,
        )
        .expect("the first act signs");
        let mut vault_part = core_vault::VaultPart::made();
        let ancestry = core_vault::Ancestry::of(std::iter::empty::<&SignedAct>());
        core_vault::part::fold_act(
            &mut vault_part,
            &first,
            &core_vault::part::Handed {
                ancestry: &ancestry,
                kit_anchor: None,
            },
        )
        .expect("the vault is rooted");
        vault_part
    }

    /// Setting's part after the Owner's signed set of `machine.agent_reach_default` to `named_only`.
    fn agent_reach_named_only(p: &People) -> core_setting::SettingPart {
        use core_rows::act::FoldRule;
        use core_setting::{
            ActProofs, Actor, Doubt, SettingActPayload, SettingFold, SettingHanded, SlotWrite,
        };
        let key = core_machine::KEY_AGENT_REACH_DEFAULT;
        let word = Value::Text(core_machine::AgentReachDefault::NamedOnly.setting().into());
        let write = SlotWrite::set(key, core_setting::SettingPlace::Vault, &word, Vec::new());
        let (owner, h) = p.keys["ann"];
        let act = SignedAct::sign(
            ActBody {
                vault: None,
                kind: core_setting::ACT_SET,
                payload: SettingActPayload {
                    writes: vec![write],
                }
                .encode(),
                signer: p.ks.public(&h).expect("the Owner's key"),
                seq: 2,
                parents: Vec::new(),
                at: Moment(2),
                actor: None,
            },
            &p.ks,
            &h,
        )
        .expect("the Owner's set signs");
        let keys = core_machine::settings::key_table();
        let by_owner = ActProofs {
            decider: Some(Actor::Person(owner.0)),
            power_live: true,
            doubt: Doubt::None,
            kin: Default::default(),
        };
        let handed = SettingHanded {
            keys: &keys,
            proofs: &by_owner,
            signer_is_owner: true,
            owner_grants: &[],
            ancestors: &Default::default(),
            rows: &Default::default(),
            rootings_batch: false,
        };
        let mut setting = core_setting::SettingPart::default();
        let parts = act.parts().expect("the act's parts");
        SettingFold
            .fold_act(&mut setting, &parts, &handed)
            .expect("the Owner's set folds");
        assert_eq!(
            core_machine::agent_reach_default(&setting),
            core_machine::AgentReachDefault::NamedOnly
        );
        setting
    }

    /// This machine and one other, both in the vault, neither named for anybody.
    fn two_machines_in() -> MachinePart {
        let mut ks = Keystore::in_memory();
        let mut machines = MachinePart::default();
        for name in ["this machine", "the laptop"] {
            let h = ks.generate();
            machines.admit(MachineRecord {
                id: MachineId(id(name)),
                key: ks.public(&h).expect("a machine's key"),
                class: MachineClass::Yours,
                residence: Residence(0),
                standing: MachineStanding::In,
            });
        }
        machines
    }

    // An agent on a machine not named for it must wait for a holder tap, or its writes execute with no owner ask.
    #[test]
    fn an_agent_on_a_machine_not_named_for_it_waits_for_a_holder_tap() {
        let v = vault();
        let mut p = People::new(&["ann"], &["scribe"]);
        p.give(
            p.holder("scribe"),
            &[n("notes.write")],
            Reach::At(world("a")),
        );
        let mut read = read_state(&v, &p, MachinePart::default(), true);
        std::sync::Arc::make_mut(&mut read.folded).vault = rooted_by_the_owner(&p).into();
        let req = request(&p, "scribe", "notes.write", ActInput::default());
        let j = judged(&read, &req).expect("the agent holds the power");
        assert_eq!(
            j.power.agent,
            AgentReach::Proposes,
            "no machine is named for the agent on this machine"
        );
        assert!(
            matches!(j.wait, Waits::Ask { .. }),
            "its write waits for a holder tap"
        );
        // Under named_only, this machine in the vault beside another, and named for nobody: the same.
        let mut read = read_state(&v, &p, two_machines_in(), true);
        std::sync::Arc::make_mut(&mut read.folded).vault = rooted_by_the_owner(&p).into();
        std::sync::Arc::make_mut(&mut read.folded).setting = agent_reach_named_only(&p).into();
        let j = judged(&read, &req).expect("the agent holds the power");
        assert_eq!(
            j.power.agent,
            AgentReach::Proposes,
            "named_only: no machine is named for the agent here"
        );
        assert!(
            matches!(j.wait, Waits::Ask { .. }),
            "its write waits for a holder tap"
        );
    }

    /// The owner's ask of 29 Dec 2026: by default an agent's Grant counts on every machine that is in the vault, so its
    /// write on this machine, which is named for nobody, is not turned into "always ask".
    #[test]
    fn by_default_an_agent_on_a_machine_that_is_in_writes_with_no_holder_tap() {
        let v = vault();
        let mut p = People::new(&["ann"], &["scribe"]);
        p.give(
            p.holder("scribe"),
            &[n("notes.write")],
            Reach::At(world("a")),
        );
        let mut read = read_state(&v, &p, two_machines_in(), true);
        std::sync::Arc::make_mut(&mut read.folded).vault = rooted_by_the_owner(&p).into();
        let req = request(&p, "scribe", "notes.write", ActInput::default());
        let j = judged(&read, &req).expect("the agent holds the power");
        assert_eq!(
            j.power.agent,
            AgentReach::Acts,
            "this machine is in: the default reaches it"
        );
        assert!(
            matches!(j.wait, Waits::Go(_)),
            "its write goes with no holder tap: {:?}",
            j.wait
        );
        // A machine the vault does not hold is no machine of the default.
        let mut read = read_state(&v, &p, MachinePart::default(), true);
        std::sync::Arc::make_mut(&mut read.folded).vault = rooted_by_the_owner(&p).into();
        let j = judged(&read, &req).expect("the agent holds the power");
        assert_eq!(j.power.agent, AgentReach::Proposes);
    }

    #[test]
    fn powers_at_matches_individual_judgements_at_catalogue_scale() {
        use core_grant::access::{TABLE_LAST_USE, last_use_row};
        use core_grant::fold::DefaultLine;
        use core_grant::{Change as GrantChange, ChangeSet, EndChoice, Limit, LimitKind, roles};

        let a = world("a");
        let b = world("b");
        let mut pack = notes();
        let bot = Holder::person(PersonId::of(&[b"bot"]));
        let verbs: Vec<_> = (0..650)
            .map(|i| {
                let name = Name::parse(&format!("notes.item{i}")).unwrap();
                VerbDecl::read(name, n("notes.query"), n("notes.items"))
            })
            .collect();
        let defaults = verbs
            .iter()
            .take(500)
            .map(|v| DefaultLine {
                holder: bot,
                role: None,
                powers: [v.power.clone()].into(),
                reach: Reach::Vault,
            })
            .collect();
        pack.verbs.extend(verbs);
        let mut p = People::with_defaults(&["ann", "bob"], &["bot"], defaults);
        let ann = p.holder("ann");
        let bob = p.holder("bob");
        let owner = p.grants.standing_of(&ann)[0].id;
        let pack_holder = pack_holder(&pack.name);
        let installed = p.give(pack_holder, &[n("notes.list")], Reach::Vault);
        p.give(bob, &[powers::GIVE, n("notes.show")], Reach::Vault);
        let paused = p.give(bot, &[n("notes.post")], Reach::Vault);
        let upgrade = core_pack::verbs::ACCEPT_UPGRADE;
        let branch = core_grant::act_power_name(upgrade.as_str()).unwrap();
        let explicit = p.give(bot, &[n("notes.list"), branch], Reach::Vault);
        for (by, role, names, kind) in [
            (
                "ann",
                Some(roles::MEMBER),
                BTreeSet::new(),
                GrantKind::Ordinary,
            ),
            (
                "bob",
                None,
                [n("notes.show")].into(),
                GrantKind::Delegate { ends: Moment(200) },
            ),
            (
                "ann",
                None,
                [n("notes.send")].into(),
                GrantKind::Support { ends: Moment(100) },
            ),
            (
                "ann",
                None,
                [n("notes.write"), n("notes.post")].into(),
                GrantKind::Proposal {
                    end: EndChoice::Never,
                },
            ),
        ] {
            let give = Give::new(bot, role, names, Reach::Vault, kind);
            p.fold(by, act_kinds::GIVE, payload(&give)).unwrap();
        }
        let limit = ChangeSet {
            change_set_id: id("restrict one world"),
            authored_under: Some(owner),
            change: GrantChange::Block(Limit {
                subject: bot,
                reach: Reach::At(b),
                kind: LimitKind::Restrict {
                    removes: [n("notes.list")].into(),
                },
                expires: None,
            }),
        };
        p.fold("ann", limit.kind(), payload(&limit)).unwrap();
        let invite = core_people::invitation::invite(
            &p.people,
            p.person("ann"),
            PersonKind::Human,
            "invited",
            id("this machine"),
            Moment(50),
            500,
            [3; 32],
            false,
        )
        .unwrap();
        let invitation = invite.invitation.clone();
        let rows = invite
            .batch(None, a)
            .unwrap()
            .put(last_use_row(owner, Moment(10), &a))
            .put(last_use_row(paused, Moment(10), &a))
            .put(last_use_row(explicit, Moment(90), &a));
        let mut core = core_declaration();
        core.kinds.extend(core_grant::kinds());
        core.kinds.extend(core_people::kinds());
        core.keys.extend(core_grant::access::setting_keys());
        core.act_powers = vec![core_pack_api::ActPowerDecl::shut(
            upgrade.clone(),
            core_decls::setting::Loss::SecretLeaving,
        )];
        let v = vault_with_declarations(
            &[(
                core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
                core_setting::SettingPlace::Vault,
                Value::Int(50),
            )],
            false,
            Some((installed, true)),
            &[],
            &core,
            pack,
            rows,
        );
        let mut read = read_state(&v, &p, MachinePart::default(), true);
        let prove = |who| {
            let req = request(&p, who, "notes.list", ActInput::default());
            let ProvedActor::Person(proved) =
                prove_actor(&read, &req, &Origin::Host, &challenge()).unwrap()
            else {
                panic!("expected a person")
            };
            proved
        };
        let proved = prove("ann");
        let owner = ProvedActor::Person(Proved {
            owner_grade: true,
            ..proved
        });
        let limited_key = ProvedActor::Person(Proved {
            owner_grade: false,
            ..proved
        });
        let agent = ProvedActor::Person(Proved {
            owner_grade: false,
            ..prove("bot")
        });
        let carried = |second| ProvedActor::Carried {
            outer: CallId(id("outer")),
            first: ann,
            chain: vec![ann, second],
            owner_grade: true,
            sign_in_alone: false,
        };
        let invitee = ProvedActor::Invitee {
            proved: Proved {
                person: invitation.person,
                owner_grade: false,
                ..proved
            },
            invitation: invitation.id,
            kind: invitation.kind,
        };
        let accept = VerbDecl::read(INVITEE_VERBS[0].clone(), n("in"), n("out"));
        let role = VerbDecl::read(powers::START_PROJECT, n("in"), n("out"));
        let verbs: Vec<_> = read
            .tables
            .verbs
            .iter()
            .map(|v| &v.what.decl)
            .chain([&accept, &role])
            .collect();
        assert!(verbs.len() >= 650 && read.folded.grant.standing_of(&bot).len() >= 500);
        assert_eq!(
            pause_after(&read, &ParentChain::alone(a)).unwrap(),
            Value::Int(50)
        );
        assert!(
            read.folded
                .act_power_descriptor(&read.tables, &upgrade)
                .is_some()
        );
        for (actor, place) in [
            (&owner, a),
            (&limited_key, a),
            (&agent, a),
            (&agent, b),
            (&carried(bob), a),
            (&carried(pack_holder), a),
            (&invitee, a),
        ] {
            read.snapshot.note_reads();
            let listed = powers_at(&read, actor, &place);
            let answers: Vec<_> = verbs.iter().map(|verb| listed.gives(verb)).collect();
            let answer = |name: &Name| answers[verbs.iter().position(|v| v.name == *name).unwrap()];
            if actor == &agent {
                assert!(
                    answer(&role.name) && answer(&n("notes.show")) && answer(&n("notes.write"))
                );
                assert!(!answer(&n("notes.send")) && !answer(&n("notes.post")));
                assert_eq!(answer(&n("notes.list")), place == a);
                // The explicit grant is used both by an ordinary verb and by the act-power route.
                let before = core_store::thread_rows_read();
                let act = &read.tables.verbs.declared(&upgrade).unwrap().what.decl;
                assert!(listed.gives(act));
                assert_eq!(core_store::thread_rows_read(), before);
            }
            let tables = read.snapshot.reads_noted().unwrap();
            if actor == &owner {
                assert!(
                    !tables.contains(&TABLE_LAST_USE),
                    "a human Owner never pauses"
                );
            }
            for (verb, &given) in verbs.iter().zip(&answers) {
                // The ordinary judge has no proof-grade or explicit act-power route.
                let expected = if verb.power == upgrade && actor == &limited_key {
                    false
                } else if verb.power == upgrade && actor == &agent {
                    true
                } else {
                    judge_power(&read, verb, actor, None, &place).is_ok()
                };
                assert_eq!(given, expected, "{} for {actor:?} at {place:?}", verb.name);
            }
        }
    }

    #[test]
    fn powers_at_enforces_owner_grade_on_act_power_verbs() {
        let mut core = core_declaration();
        core.act_powers = vec![core_pack_api::ActPowerDecl::shut(
            core_pack::verbs::ACCEPT_UPGRADE,
            core_decls::setting::Loss::SecretLeaving,
        )];
        let tables = put_together(&core, &[notes(), mail()]).expect("the test build puts together");
        let v = vault();
        let mut p = People::new(&["ann", "bea"], &[]);
        let bea_holder = p.holder("bea");
        let make_owner = Give {
            holder: bea_holder,
            role: Some(core_decls::grant::roles::OWNER),
            powers: BTreeSet::new(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        p.fold("ann", act_kinds::GIVE, payload(&make_owner))
            .expect("ann gives bea the Owner role");
        let mut read = read_state(&v, &p, MachinePart::default(), true);
        read.tables = tables.into();
        std::sync::Arc::make_mut(&mut read.folded).rooted = true;
        assert!(
            read.folded
                .act_power_descriptor(&read.tables, &core_pack::verbs::ACCEPT_UPGRADE)
                .is_some(),
            "core act power descriptor must be active"
        );
        let accept_decl = read
            .tables
            .verbs
            .declared(&core_pack::verbs::ACCEPT_UPGRADE)
            .expect("pack.accept_upgrade declared")
            .what
            .decl
            .clone();
        let list_decl = read
            .tables
            .verbs
            .declared(&n("notes.list"))
            .expect("notes.list declared")
            .what
            .decl
            .clone();

        let ann_j = judged(
            &read,
            &request(&p, "ann", "notes.list", ActInput::default()),
        )
        .expect("ann judged");
        let ProvedActor::Person(ann_proved) = ann_j.actor else {
            panic!("ann proved as person");
        };
        let bea_j = judged(
            &read,
            &request(&p, "bea", "notes.list", ActInput::default()),
        )
        .expect("bea judged");
        let ProvedActor::Person(bea_proved) = bea_j.actor else {
            panic!("bea proved as person");
        };

        let ann_owner = ProvedActor::Person(Proved {
            owner_grade: true,
            ..ann_proved
        });
        let bea_non_owner_grade = ProvedActor::Person(Proved {
            owner_grade: false,
            ..bea_proved
        });
        let bea_owner_grade = ProvedActor::Person(Proved {
            owner_grade: true,
            ..bea_proved
        });

        let place = world("a");
        assert!(powers_at(&read, &ann_owner, &place).gives(&accept_decl));
        assert!(powers_at(&read, &bea_owner_grade, &place).gives(&accept_decl));
        assert!(
            !powers_at(&read, &bea_non_owner_grade, &place).gives(&accept_decl),
            "Owner-by-role on a non-owner-grade key must not get direct Owner eligibility on act-power verbs"
        );
        assert!(
            powers_at(&read, &bea_non_owner_grade, &place).gives(&list_decl),
            "Owner-by-role on a non-owner-grade key keeps ordinary verbs without an act power"
        );

        // An explicit non-Owner grant of the act power still works for bea as a normal standing person.
        let act_power =
            core_pack_api::act_power_name(core_pack::verbs::ACCEPT_UPGRADE.as_str()).unwrap();
        p.give(bea_holder, &[act_power], Reach::At(place));
        std::sync::Arc::make_mut(&mut read.folded).grant = p.grants.clone().into();
        assert!(powers_at(&read, &bea_non_owner_grade, &place).gives(&accept_decl));
    }

    #[test]
    fn eval_act_power_candidate_fallback_role_enforces_delegate_parent_standing_and_pause() {
        use core_decls::grant::{EndChoice, GrantKind, act_power_name, roles};
        use core_decls::setting::{Loss, SettingPlace};
        use core_grant::fold::Narrow;
        use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
        use core_grant::{ActPowerDescriptor, Giver, Grant, GrantState};

        let mut core = core_declaration();
        core.keys.extend(core_grant::access::setting_keys());
        core.kinds.extend(core_grant::kinds());
        let tables = put_together(&core, &[notes(), mail()]).expect("build tables");
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("set kinds");
        let stamp = Stamp {
            who: id("ann"),
            when: Moment(10),
            basis: id("receipt"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch| {
            write
                .apply(Change::from_batch(b, &stamp))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys));
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
                SettingPlace::Vault,
                Value::Int(50),
            )
            .expect("set pause_after"),
        );

        let mut rows = BTreeMap::new();
        for d in tables.verbs.iter() {
            rows.insert(
                d.name.clone(),
                VerbRow {
                    entry: d.what.clone(),
                    owner: d.owner.clone(),
                    body: VerbBody::NotHere,
                },
            );
        }
        let tables = Arc::new(tables);
        let verbs = Arc::new(VerbTable::from_rows(rows));

        let verb = n("notes.send");
        let branch_power = act_power_name(verb.as_str()).expect("act power name");
        let desc = ActPowerDescriptor::new(
            n("notes"),
            Some([7u8; 32]),
            verb.clone(),
            verb,
            branch_power.clone(),
            None,
            BTreeSet::new(),
            true,
            Some(Loss::SecretLeaving),
        )
        .expect("descriptor");

        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..world("a")
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..world("a")
        };
        let chain_a = ParentChain::alone(proj_a);
        let chain_b = ParentChain::alone(proj_b);
        let vault_place = core_vault::log::log_place();

        let make_read = |people: &PeoplePart,
                         grants: &GrantPart,
                         snapshot: core_store::Snapshot,
                         authority: u64,
                         recording: u64| {
            let mut folded = Folded::empty();
            folded.people = people.clone().into();
            folded.grant = grants.clone().into();
            folded.refresh_role_table(&snapshot, &tables.keys);
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: std::sync::Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: Times {
                    recording: Moment(recording),
                    authority: Moment(authority),
                },
            }
        };

        let part_of_grants = |grants: &[Grant]| -> GrantPart {
            let (gs, mut gw) = Store::open_in_memory();
            gw.set_kinds(&tables.kinds).expect("set kinds");
            let mut batch = Batch::new();
            for g in grants {
                batch = batch.put(Draft::of(
                    RowKey::by_id(TABLE_GRANT, g.id.0),
                    KIND_GRANT,
                    vault_place,
                    &GrantRow::vault(g.clone(), GrantState::Standing),
                ));
            }
            gw.apply(Change::from_batch(batch, &stamp))
                .expect("apply grants");
            part_from_rows(&gs.snapshot()).0
        };

        // 1. Real folded delegate role chain (Owner -> parent -> child) + explicit act-power Grant
        //    (`role: None`) on child: verify baseline, TakeBack, parent person removal, and parent
        //    narrowing at `proj_a` (while sibling `proj_b` still stands).
        let mut p = People::new(
            &["ann", "parent", "child"],
            &["agent_child", "agent_parent"],
        );
        let parent_p = p.person("parent");
        let child_p = p.person("child");
        let agent_child_p = p.person("agent_child");
        let agent_parent_p = p.person("agent_parent");

        p.give(
            Holder::person(child_p),
            &[branch_power.clone()],
            Reach::Vault,
        );
        let g_parent_act = p
            .fold(
                "ann",
                act_kinds::GIVE,
                payload(&Give {
                    holder: Holder::person(parent_p),
                    role: Some(roles::STEWARD),
                    powers: [powers::ASSIGN_ROLE, powers::GIVE].into_iter().collect(),
                    reach: Reach::Vault,
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .expect("owner gives parent steward+assign_role");
        let g_parent = GrantId::of(&[&g_parent_act.0.to_stored()]);
        p.fold(
            "parent",
            act_kinds::GIVE,
            payload(&Give {
                holder: Holder::person(child_p),
                role: Some(roles::STEWARD),
                powers: BTreeSet::new(),
                reach: Reach::Vault,
                kind: GrantKind::Delegate {
                    ends: Moment(1_000),
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("parent delegates steward to child");

        // Baseline: child holds explicit act power and effective delegated `steward` role.
        let read_base = make_read(&p.people, &p.grants, store.snapshot(), 100, 100);
        assert_eq!(
            eval_act_power_candidate(
                &read_base,
                &desc,
                child_p,
                &Reach::At(proj_a),
                &chain_a,
                false
            ),
            (true, Some(roles::STEWARD)),
            "active delegate role grant must resolve role"
        );

        // (a) Parent person removed (`people.put_out`): Grant row stays Standing, yet role drops to None.
        let mut people_removed = p.people.clone();
        people_removed.put_out(&parent_p);
        let read_removed = make_read(&people_removed, &p.grants, store.snapshot(), 100, 100);
        assert_eq!(
            eval_act_power_candidate(
                &read_removed,
                &desc,
                child_p,
                &Reach::At(proj_a),
                &chain_a,
                false,
            ),
            (true, None),
            "removed delegate parent person must not assign revoked role"
        );

        // (b) Parent Grant taken back (`TakeBack`): role drops to None.
        let mut p_taken = People::new(&["ann", "parent", "child"], &[]);
        p_taken.grants = p.grants.clone();
        p_taken.history = p.history.clone();
        p_taken.seq = p.seq;
        p_taken.take_back("ann", g_parent);
        let read_taken = make_read(&p_taken.people, &p_taken.grants, store.snapshot(), 100, 100);
        assert_eq!(
            eval_act_power_candidate(
                &read_taken,
                &desc,
                p_taken.person("child"),
                &Reach::At(proj_a),
                &chain_a,
                false,
            ),
            (true, None),
            "taken-back delegate parent must not assign revoked role"
        );

        // (c) Parent Grant narrowed at `proj_a` (removing `ASSIGN_ROLE`, `ANSWER`, `WORK`, or `branch_power`):
        //     revoked at `proj_a`, still stands at un-narrowed sibling `proj_b`.
        for removed_power in [
            powers::ASSIGN_ROLE,
            powers::ANSWER,
            powers::WORK,
            branch_power.clone(),
        ] {
            let mut p_narrow = People::new(&["ann", "parent", "child"], &[]);
            p_narrow.grants = p.grants.clone();
            p_narrow.history = p.history.clone();
            p_narrow.seq = p.seq;
            let narrow = Narrow {
                grant: g_parent,
                at: Reach::At(proj_a),
                removes: [removed_power.clone()].into_iter().collect(),
                lower_maxima: BTreeMap::new(),
            };
            p_narrow
                .fold("ann", act_kinds::NARROW, payload(&narrow))
                .expect("narrow parent grant");
            let read_narrow = make_read(
                &p_narrow.people,
                &p_narrow.grants,
                store.snapshot(),
                100,
                100,
            );
            assert_eq!(
                eval_act_power_candidate(
                    &read_narrow,
                    &desc,
                    p_narrow.person("child"),
                    &Reach::At(proj_a),
                    &chain_a,
                    false,
                ),
                (true, None),
                "parent narrowed on {removed_power} at proj_a must drop role at proj_a"
            );
            assert_eq!(
                eval_act_power_candidate(
                    &read_narrow,
                    &desc,
                    p_narrow.person("child"),
                    &Reach::At(proj_b),
                    &chain_b,
                    false,
                ),
                (true, Some(roles::STEWARD)),
                "parent narrowed on {removed_power} at proj_a must keep role at sibling proj_b"
            );
        }

        // (d) Parent Grant expired (`500 <= authority_now(600) < child_ends(1000)`) and parent reach
        //     mismatch (`parent.reach == proj_b`, evaluated at `proj_a`): role drops to None.
        let ann = p.person("ann");
        let g_exp_syn = Grant::new(
            GrantId(id("syn-child-exp")),
            Holder::person(child_p),
            None,
            [branch_power.clone()].into_iter().collect(),
            Reach::Vault,
            Giver::Person(ann),
            None,
            GrantKind::Ordinary,
        );
        let g_parent_exp = Grant::new(
            GrantId(id("syn-parent-exp")),
            Holder::person(parent_p),
            Some(roles::STEWARD),
            [powers::ASSIGN_ROLE, powers::GIVE].into_iter().collect(),
            Reach::Vault,
            Giver::Person(ann),
            None,
            GrantKind::OrdinaryEnding {
                end: EndChoice::At(Moment(500)),
            },
        );
        let g_child_del_exp = Grant::new(
            GrantId(id("syn-child-del-exp")),
            Holder::person(child_p),
            Some(roles::STEWARD),
            BTreeSet::new(),
            Reach::Vault,
            Giver::Person(parent_p),
            Some(g_parent_exp.id),
            GrantKind::Delegate {
                ends: Moment(1_000),
            },
        );
        let part_exp = part_of_grants(&[g_exp_syn.clone(), g_parent_exp, g_child_del_exp]);
        let read_before_exp = make_read(&p.people, &part_exp, store.snapshot(), 100, 100);
        assert_eq!(
            eval_act_power_candidate(
                &read_before_exp,
                &desc,
                child_p,
                &Reach::At(proj_a),
                &chain_a,
                false
            ),
            (true, Some(roles::STEWARD)),
            "unexpired delegate parent must assign role"
        );
        let read_after_exp = make_read(&p.people, &part_exp, store.snapshot(), 600, 600);
        assert_eq!(
            eval_act_power_candidate(
                &read_after_exp,
                &desc,
                child_p,
                &Reach::At(proj_a),
                &chain_a,
                false
            ),
            (true, None),
            "expired delegate parent must not assign revoked role even when child has not expired"
        );

        let g_parent_reach = Grant::new(
            GrantId(id("syn-parent-reach")),
            Holder::person(parent_p),
            Some(roles::STEWARD),
            [powers::ASSIGN_ROLE, powers::GIVE].into_iter().collect(),
            Reach::At(proj_b),
            Giver::Person(ann),
            None,
            GrantKind::Ordinary,
        );
        let g_child_del_reach = Grant::new(
            GrantId(id("syn-child-del-reach")),
            Holder::person(child_p),
            Some(roles::STEWARD),
            BTreeSet::new(),
            Reach::Vault,
            Giver::Person(parent_p),
            Some(g_parent_reach.id),
            GrantKind::Delegate {
                ends: Moment(1_000),
            },
        );
        let part_reach = part_of_grants(&[g_exp_syn, g_parent_reach, g_child_del_reach]);
        let read_reach = make_read(&p.people, &part_reach, store.snapshot(), 100, 100);
        assert_eq!(
            eval_act_power_candidate(
                &read_reach,
                &desc,
                child_p,
                &Reach::At(proj_a),
                &chain_a,
                false
            ),
            (true, None),
            "delegate parent limited to proj_b must not assign role at proj_a"
        );

        // (e) Paused agent role Grant (while agent's explicit act-power Grant is fresh/unpaused):
        //     must NOT assign the paused role.
        let g_agent_exp = p.give(
            Holder::person(agent_child_p),
            &[branch_power.clone()],
            Reach::Vault,
        );
        let g_agent_role_act = p
            .fold(
                "ann",
                act_kinds::GIVE,
                payload(&Give {
                    holder: Holder::person(agent_child_p),
                    role: Some(roles::STEWARD),
                    powers: BTreeSet::new(),
                    reach: Reach::Vault,
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .expect("owner gives agent steward");
        let g_agent_role = GrantId::of(&[&g_agent_role_act.0.to_stored()]);
        apply(
            Batch::new()
                .put(core_grant::access::last_use_row(
                    g_agent_role,
                    Moment(10),
                    &vault_place,
                ))
                .put(core_grant::access::last_use_row(
                    g_agent_exp,
                    Moment(90),
                    &vault_place,
                )),
        );
        let read_paused_child = make_read(&p.people, &p.grants, store.snapshot(), 100, 100);
        assert_eq!(
            eval_act_power_candidate(
                &read_paused_child,
                &desc,
                agent_child_p,
                &Reach::At(proj_a),
                &chain_a,
                false,
            ),
            (true, None),
            "paused agent role grant must not assign role even when explicit act-power grant is fresh"
        );
        let read_unpaused_child = make_read(&p.people, &p.grants, store.snapshot(), 55, 55);
        assert_eq!(
            eval_act_power_candidate(
                &read_unpaused_child,
                &desc,
                agent_child_p,
                &Reach::At(proj_a),
                &chain_a,
                false,
            ),
            (true, Some(roles::STEWARD)),
            "unpaused agent role grant must assign role"
        );

        // (f) Paused delegate parent (agent parent's Grant is paused, human child's delegated role
        //     Grant is unpaused): must NOT assign the role from a paused parent.
        let mut p_ap = People::new(&["ann", "child2"], &["agent_parent"]);
        let child2_p = p_ap.person("child2");
        let ap_p = p_ap.person("agent_parent");
        p_ap.give(
            Holder::person(child2_p),
            &[branch_power.clone()],
            Reach::Vault,
        );
        let g_ap_act = p_ap
            .fold(
                "ann",
                act_kinds::GIVE,
                payload(&Give {
                    holder: Holder::person(ap_p),
                    role: Some(roles::STEWARD),
                    powers: [powers::ASSIGN_ROLE, powers::GIVE].into_iter().collect(),
                    reach: Reach::Vault,
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .expect("owner gives agent_parent steward+assign_role");
        let g_ap = GrantId::of(&[&g_ap_act.0.to_stored()]);
        let g_ap_child_act = p_ap
            .fold(
                "agent_parent",
                act_kinds::GIVE,
                payload(&Give {
                    holder: Holder::person(child2_p),
                    role: Some(roles::STEWARD),
                    powers: BTreeSet::new(),
                    reach: Reach::Vault,
                    kind: GrantKind::Delegate {
                        ends: Moment(1_000),
                    },
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .expect("agent_parent delegates steward to child2");
        let g_ap_child = GrantId::of(&[&g_ap_child_act.0.to_stored()]);
        apply(Batch::new().put(core_grant::access::last_use_row(
            g_ap,
            Moment(10),
            &vault_place,
        )));
        let _ = agent_parent_p;
        let read_ap_paused = make_read(&p_ap.people, &p_ap.grants, store.snapshot(), 100, 100);
        assert_eq!(
            eval_act_power_candidate(
                &read_ap_paused,
                &desc,
                child2_p,
                &Reach::At(proj_a),
                &chain_a,
                false,
            ),
            (true, None),
            "paused delegate parent grant must drop child's delegated role"
        );
        let child2_allowed = Allowed {
            under: vec![core_grant::Under {
                holder: Holder::person(child2_p),
                basis: core_grant::Basis::Grant(g_ap_child),
            }],
            line_maxima: BTreeMap::new(),
        };
        assert_eq!(
            not_paused(&read_ap_paused, &child2_allowed, &chain_a)
                .unwrap_err()
                .word,
            core_grant::words::PAUSED,
            "not_paused must still walk delegate chains to catch a paused agent parent"
        );
        let ann_owner_grant = p_ap
            .grants
            .standing_of(&Holder::person(p_ap.person("ann")))
            .into_iter()
            .find(|g| g.role == Some(roles::OWNER))
            .expect("ann owner grant")
            .id;
        let ann_allowed = Allowed {
            under: vec![core_grant::Under {
                holder: Holder::person(p_ap.person("ann")),
                basis: core_grant::Basis::Owner(ann_owner_grant),
            }],
            line_maxima: BTreeMap::new(),
        };
        reads::take();
        not_paused(&read_ap_paused, &ann_allowed, &chain_a).expect("human owner never pauses");
        assert_eq!(
            reads::take()[reads::PAUSE],
            0,
            "not_paused skips reading pause_after when no cited grant or delegate parent can pause"
        );
        let read_ap_fresh = make_read(&p_ap.people, &p_ap.grants, store.snapshot(), 55, 55);
        assert_eq!(
            eval_act_power_candidate(
                &read_ap_fresh,
                &desc,
                child2_p,
                &Reach::At(proj_a),
                &chain_a,
                false,
            ),
            (true, Some(roles::STEWARD)),
            "unpaused delegate parent grant must allow child's delegated role"
        );
        not_paused(&read_ap_fresh, &child2_allowed, &chain_a)
            .expect("unpaused agent parent keeps child delegate active");

        // (g) Delegate chain depth limit (8 hops allowed, 9 hops rejected).
        let mut people_depth = p.people.clone();
        let root_gid = GrantId(id("depth-root-steward"));
        let mut depth_grants = vec![Grant::new(
            root_gid,
            Holder::person(parent_p),
            Some(roles::STEWARD),
            [powers::ASSIGN_ROLE].into_iter().collect(),
            Reach::Vault,
            Giver::Person(ann),
            None,
            GrantKind::Ordinary,
        )];
        let mut prev_gid = root_gid;
        let mut prev_person = parent_p;
        let mut hop_people = Vec::new();
        for hop in 1u8..=9 {
            let hp = PersonId::of(&[b"role-hop-person", &[hop]]);
            people_depth.admit(hp, PersonKind::Human);
            depth_grants.push(Grant::new(
                GrantId(Id::of(P, &[b"role-hop-exp", &[hop]])),
                Holder::person(hp),
                None,
                [branch_power.clone()].into_iter().collect(),
                Reach::Vault,
                Giver::Person(ann),
                None,
                GrantKind::Ordinary,
            ));
            let gid = GrantId(Id::of(P, &[b"role-hop-grant", &[hop]]));
            depth_grants.push(Grant::new(
                gid,
                Holder::person(hp),
                Some(roles::STEWARD),
                BTreeSet::new(),
                Reach::Vault,
                Giver::Person(prev_person),
                Some(prev_gid),
                GrantKind::Delegate {
                    ends: Moment(1_000),
                },
            ));
            hop_people.push(hp);
            prev_gid = gid;
            prev_person = hp;
        }
        let part_depth = part_of_grants(&depth_grants);
        let read_depth = make_read(&people_depth, &part_depth, store.snapshot(), 100, 100);
        assert_eq!(
            eval_act_power_candidate(
                &read_depth,
                &desc,
                hop_people[7],
                &Reach::At(proj_a),
                &chain_a,
                false,
            ),
            (true, Some(roles::STEWARD)),
            "8 delegate hops allowed"
        );
        assert_eq!(
            eval_act_power_candidate(
                &read_depth,
                &desc,
                hop_people[8],
                &Reach::At(proj_a),
                &chain_a,
                false,
            ),
            (true, None),
            "9 delegate hops exceed depth 8 limit"
        );
    }

    #[test]
    fn p10_revocation_invalidates_projected_audience_without_leaking_labels() {
        use core_decls::grant::Reach;
        use core_rows::readers::Readers;
        use core_scope::audience::{AccessContextSignals, Shown};
        use core_scope::disclosure::DisclosureProfile;
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::room::RoomRoster;
        use core_scope::row_readers::{HeldAt, row_readers_admit_live};
        use core_scope::{
            Actor, ActorKind, AreaLabelAuth, AreaMembershipInput, CircleLabelVisibility,
            filter_memberships_for_area,
        };
        use core_store::{Change, Stamp, Store, WriteHandle};

        let mut core = core_declaration();
        core.keys.extend(core_grant::access::setting_keys());
        core.kinds.extend(core_grant::kinds());
        core.keys.push(
            KeyDecl::new(
                core_scope::KEY_DISCLOSURE_PROFILE,
                Value::Text("meet_all_readers".into()),
                Value::Text("meet_all_readers".into()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        let tables = std::sync::Arc::new(put_together(&core, &[]).expect("core tables build"));
        let verbs = std::sync::Arc::new(VerbTable::default());
        let (store, mut writer) = Store::open_in_memory();
        writer.set_kinds(&tables.kinds).expect("set kinds");

        let mut p = People::new(
            &["owner", "alice", "resident_no_grant", "visitor_granted"],
            &["agent_reader"],
        );
        let owner_p = p.person("owner");
        let alice_p = p.person("alice");
        let resident_p = p.person("resident_no_grant");
        let visitor_p = p.person("visitor_granted");

        let w = world("w");
        let room_place = Place {
            relationship: Axis::One(id("p10-rev-room")),
            ..w
        };
        let room_id = id("p10-rev-room");
        let stamp = Stamp {
            who: owner_p.0,
            when: Moment(10),
            basis: id("seed-act"),
            machine: id("machine"),
        };
        let apply = |w: &mut WriteHandle, batch: Batch| {
            w.apply(Change::from_batch(batch, &stamp))
                .expect("apply batch");
        };

        // Give Alice a read Grant over the world, and add Alice to the room.
        let g_alice = p.give(Holder::person(alice_p), &[powers::READ], Reach::Vault);
        // Give the labeled visitor explicit READ + WORK + GIVE Grants over the world.
        p.give(
            Holder::person(visitor_p),
            &[powers::READ, powers::WORK, powers::GIVE],
            Reach::Vault,
        );
        // `resident_no_grant` has NO Grants at all.

        let owner_actor = Actor {
            who: owner_p.0,
            kind: ActorKind::Human,
        };
        let room_v1 = RoomRoster::make(
            room_id,
            room_place,
            RoomRoles::shipped(),
            &owner_actor,
            Moment(10),
        )
        .unwrap()
        .roster;
        let room_v1 = room_v1
            .add(&owner_actor, alice_p.0, History::Full, None, Moment(12))
            .unwrap()
            .roster;
        apply(
            &mut writer,
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_ROOM, room_id),
                core_scope::KIND_ROOM_ROSTER,
                room_place,
                room_v1.to_bytes(),
            )),
        );

        let make_read =
            |people: &PeoplePart, grants: &GrantPart, snapshot: core_store::Snapshot, now: u64| {
                let mut folded = Folded::empty();
                folded.people = people.clone().into();
                folded.grant = grants.clone().into();
                folded.refresh_role_table(&snapshot, &tables.keys);
                folded.store_seq = snapshot.seq();
                ReadState {
                    snapshot,
                    folded: std::sync::Arc::new(folded),
                    tables: tables.clone(),
                    verbs: verbs.clone(),
                    copy: CopyState {
                        storage: id("copy"),
                        joined: true,
                    },
                    machine: id("machine"),
                    times: Times {
                        recording: Moment(now),
                        authority: Moment(now),
                    },
                }
            };

        let private_label = "TOP_SECRET_PRIVATE_MEDICAL_CIRCLE";
        let private_memberships = vec![AreaMembershipInput {
            circle_id: id("private-circle"),
            area: room_place,
            subject: alice_p.0,
            label: private_label.to_string(),
            visibility: CircleLabelVisibility::Private,
            active: true,
        }];
        let unauth_proj = filter_memberships_for_area(
            &room_place,
            &private_memberships,
            AreaLabelAuth::default(),
        );
        assert_eq!(unauth_proj.len(), 1);
        assert_eq!(unauth_proj[0].label, None);

        let rt = default_role_table();
        let row_shown = Shown {
            row: id("room-message"),
            place: room_place,
            written: Moment(20),
            level: level::UNSTAMPED,
        };

        // 1. Baseline projection before revocation validates cleanly.
        let read_before = make_read(&p.people, &p.grants, store.snapshot(), 30);
        let projected = project_audience(
            &read_before,
            &room_place,
            &[],
            DisclosureProfile::MeetAllReaders,
        );
        assert!(projected.readers.contains(&alice_p.0));
        revalidate_projected_audience(
            &read_before,
            &projected,
            &room_place,
            &[],
            &rt,
            &[],
            &[row_shown],
        )
        .expect("baseline projected audience validates before revocation");

        // 2. Grant revocation invalidates stale projected audience before next delivery,
        //    refusing with `scope.audience_revoked` and zero private circle label leaks.
        let mut p_grant_revoked = People::new(
            &["owner", "alice", "resident_no_grant", "visitor_granted"],
            &[],
        );
        p_grant_revoked.grants = p.grants.clone();
        p_grant_revoked.history = p.history.clone();
        p_grant_revoked.seq = p.seq;
        p_grant_revoked.take_back("owner", g_alice);
        let read_after_grant_revoke = make_read(
            &p_grant_revoked.people,
            &p_grant_revoked.grants,
            store.snapshot(),
            35,
        );
        let err_grant = revalidate_projected_audience(
            &read_after_grant_revoke,
            &projected,
            &room_place,
            &[],
            &rt,
            &[],
            &[row_shown],
        )
        .expect_err("stale projected audience must fail immediately after Grant revocation");
        assert_eq!(err_grant.word, core_scope::words::AUDIENCE_REVOKED);
        assert!(
            !err_grant.why.contains(private_label),
            "revocation refusal must never leak private circle label"
        );
        let live_epoch_grant = audience_epoch(&read_after_grant_revoke, &room_place);
        let alice_scope = scope_of(&read_after_grant_revoke, &Holder::person(alice_p), &rt)
            .value_over(&[w.world].into_iter().collect());
        let named_readers = Readers::named([alice_p.0]);
        let rr_err = row_readers_admit_live(
            &alice_scope,
            Some(alice_p.0),
            &named_readers,
            HeldAt {
                place: room_place,
                written: Moment(20),
            },
            projected.epoch,
            live_epoch_grant,
            &|_, _, _| false,
        )
        .expect_err("stale row-reader check must fail with scope.audience_revoked");
        assert_eq!(rr_err.word, core_scope::words::AUDIENCE_REVOKED);
        assert!(!rr_err.why.contains(private_label));

        // 3. Membership revocation (removing Alice from room) invalidates stale projected audience
        //    before next delivery with zero label leaks, and revalidation drops Alice immediately.
        let room_v2 = room_v1
            .remove(&owner_actor, alice_p.0, Moment(40))
            .unwrap()
            .roster;
        apply(
            &mut writer,
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_ROOM, room_id),
                core_scope::KIND_ROOM_ROSTER,
                room_place,
                room_v2.to_bytes(),
            )),
        );
        let read_after_member_revoke = make_read(&p.people, &p.grants, store.snapshot(), 45);
        let err_member = revalidate_projected_audience(
            &read_after_member_revoke,
            &projected,
            &room_place,
            &[],
            &rt,
            &[],
            &[row_shown],
        )
        .expect_err("stale projected audience must fail immediately after membership revocation");
        assert_eq!(err_member.word, core_scope::words::AUDIENCE_REVOKED);
        assert!(!err_member.why.contains(private_label));

        let revalidated = project_audience(
            &read_after_member_revoke,
            &room_place,
            &[],
            DisclosureProfile::MeetAllReaders,
        );
        assert!(!revalidated.readers.contains(&alice_p.0));
        assert!(revalidated.readers.contains(&owner_p.0));
        revalidate_projected_audience(
            &read_after_member_revoke,
            &revalidated,
            &room_place,
            &[],
            &rt,
            &[],
            &[row_shown],
        )
        .expect("revalidated audience succeeds without revoked member");

        // 4. Transport identity, place, and consent stay strictly separate from effective powers:
        //    (a) Resident transport + place + consent with NO Grants -> ZERO powers, empty scope.
        let candidates = [powers::READ, powers::WORK, powers::GIVE];
        let resident_signals = AccessContextSignals {
            transport_identity: "local-unix-socket-resident".to_string(),
            transport_claims_resident: true,
            place: room_place,
            consent_present: true,
            labeled_visitor: false,
        };
        let resident_access = evaluate_effective_access_without_implicit_privilege(
            &read_before,
            &Holder::person(resident_p),
            &room_place,
            &rt,
            &candidates,
            BTreeSet::new(),
            &resident_signals,
        );
        assert!(
            resident_access.granted_powers.is_empty(),
            "resident transport + place + consent must NEVER grant implicit powers"
        );
        assert!(
            resident_access.effective_scope.sights.is_empty(),
            "resident without Grants must receive empty scope"
        );

        //    (b) Labeled visitor with explicit Grants -> retains ALL granted powers and scope
        //        with NO hardcoded/fixed visitor ceiling.
        let visitor_signals = AccessContextSignals {
            transport_identity: "remote-visitor-relay".to_string(),
            transport_claims_resident: false,
            place: room_place,
            consent_present: false,
            labeled_visitor: true,
        };
        let visitor_access = evaluate_effective_access_without_implicit_privilege(
            &read_before,
            &Holder::person(visitor_p),
            &room_place,
            &rt,
            &candidates,
            BTreeSet::new(),
            &visitor_signals,
        );
        assert_eq!(
            visitor_access.granted_powers,
            BTreeSet::from([powers::READ, powers::WORK, powers::GIVE]),
            "no fixed visitor ceiling: explicit Grants decide all powers"
        );
        assert!(
            !visitor_access.effective_scope.sights.is_empty(),
            "labeled visitor with explicit Grant retains full granted scope"
        );

        // 5. Tightening `scope.disclosure_profile` from `owner_present_tier_b` back to
        //    `meet_all_readers`, pausing an agent reader's Grant, OR passing a mismatched
        //    `destination_place` ALL immediately invalidate the projected audience with
        //    `scope.audience_revoked` and zero private label leaks.
        apply(&mut writer, core_setting::first_commit(&tables.keys));
        apply(
            &mut writer,
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_scope::KEY_DISCLOSURE_PROFILE,
                core_setting::SettingPlace::Vault,
                Value::Text("owner_present_tier_b".into()),
            )
            .expect("set owner_present_tier_b"),
        );
        apply(
            &mut writer,
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
                core_setting::SettingPlace::Vault,
                Value::Int(20),
            )
            .expect("set pause_after"),
        );
        let agent_p = p.person("agent_reader");
        let g_agent = p.give(
            Holder::person(agent_p),
            &[powers::READ],
            Reach::At(room_place),
        );
        apply(
            &mut writer,
            Batch::new().put(core_grant::access::last_use_row(g_agent, Moment(50), &w)),
        );
        // Room with owner + agent_reader (room-only Grant) + resident_no_grant (room-only sight):
        // neither non-Owner can read `owner_home`, so owner_present_tier_b vs meet_all_readers is strict.
        let room_v3 = room_v2
            .add(&owner_actor, agent_p.0, History::Full, None, Moment(50))
            .unwrap()
            .roster
            .add(&owner_actor, resident_p.0, History::Full, None, Moment(51))
            .unwrap()
            .roster;
        apply(
            &mut writer,
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_ROOM, room_id),
                core_scope::KIND_ROOM_ROSTER,
                room_place,
                room_v3.to_bytes(),
            )),
        );
        let read_opt_in = make_read(&p.people, &p.grants, store.snapshot(), 55);
        let proj_opt_in = project_audience(
            &read_opt_in,
            &room_place,
            &[],
            DisclosureProfile::OwnerPresentTierB,
        );
        let owner_home = Place {
            facet: Axis::One(id("owner-private-facet")),
            ..w
        };
        let tier_b_row = Shown {
            row: id("owner-tier-b-row"),
            place: owner_home,
            written: Moment(20),
            level: level::PRIVATE,
        };
        let tier_a_row = Shown {
            row: id("owner-tier-a-row"),
            place: owner_home,
            written: Moment(20),
            level: level::RESTRICTED,
        };
        // Under owner_present_tier_b with Owner present: Tier B succeeds with presence_notice == true,
        // while Tier A is refused.
        let (_, tier_b_verdict) = revalidate_projected_audience_with_clamp(
            &read_opt_in,
            &proj_opt_in,
            &room_place,
            &[],
            &rt,
            &[],
            &[tier_b_row],
            None,
            core_scope::disclosure::Tier::B,
        )
        .expect("owner_present_tier_b must admit Tier B row readable by present Owner");
        assert!(tier_b_verdict.admitted && tier_b_verdict.presence_notice);

        let err_tier_a = revalidate_projected_audience_with_clamp(
            &read_opt_in,
            &proj_opt_in,
            &room_place,
            &[],
            &rt,
            &[],
            &[tier_a_row],
            None,
            core_scope::disclosure::Tier::A,
        )
        .expect_err("owner_present_tier_b must STILL refuse Tier A row");
        assert_eq!(err_tier_a.word, core_scope::words::AUDIENCE_WIDER);

        // (a) Mismatched destination_place fails immediately with `scope.audience_revoked`.
        let other_room_place = Place {
            relationship: Axis::One(id("p10-other-room")),
            ..w
        };
        let err_dest = revalidate_projected_audience(
            &read_opt_in,
            &proj_opt_in,
            &other_room_place,
            &[],
            &rt,
            &[],
            &[row_shown],
        )
        .expect_err("mismatched destination_place must fail with scope.audience_revoked");
        assert_eq!(err_dest.word, core_scope::words::AUDIENCE_REVOKED);
        assert!(!err_dest.why.contains(private_label));

        // (b) Pausing agent_reader's Grant (recording clock advances past last_use + 20) immediately
        //     invalidates `proj_opt_in` with `scope.audience_revoked`.
        let read_paused = make_read(&p.people, &p.grants, store.snapshot(), 80);
        let err_paused = revalidate_projected_audience_with_clamp(
            &read_paused,
            &proj_opt_in,
            &room_place,
            &[],
            &rt,
            &[],
            &[tier_b_row],
            None,
            core_scope::disclosure::Tier::B,
        )
        .expect_err("pausing a reader's Grant must immediately invalidate projected audience");
        assert_eq!(err_paused.word, core_scope::words::AUDIENCE_REVOKED);
        assert!(!err_paused.why.contains(private_label));

        // (c) Tightening `scope.disclosure_profile` back to `meet_all_readers` immediately
        //     invalidates `proj_opt_in` with `scope.audience_revoked`, and revalidated `meet_all_readers`
        //     refuses the Owner-only Tier B row.
        apply(
            &mut writer,
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_scope::KEY_DISCLOSURE_PROFILE,
                core_setting::SettingPlace::Vault,
                Value::Text("meet_all_readers".into()),
            )
            .expect("tighten back to meet_all_readers"),
        );
        let read_tightened = make_read(&p.people, &p.grants, store.snapshot(), 56);
        let err_tight = revalidate_projected_audience_with_clamp(
            &read_tightened,
            &proj_opt_in,
            &room_place,
            &[],
            &rt,
            &[],
            &[tier_b_row],
            None,
            core_scope::disclosure::Tier::B,
        )
        .expect_err("tightening disclosure_profile must invalidate stale projected audience");
        assert_eq!(err_tight.word, core_scope::words::AUDIENCE_REVOKED);
        assert!(!err_tight.why.contains(private_label));

        let proj_tight = project_audience(
            &read_tightened,
            &room_place,
            &[],
            DisclosureProfile::MeetAllReaders,
        );
        let err_tight_tier_b = revalidate_projected_audience_with_clamp(
            &read_tightened,
            &proj_tight,
            &room_place,
            &[],
            &rt,
            &[],
            &[tier_b_row],
            None,
            core_scope::disclosure::Tier::B,
        )
        .expect_err("revalidated meet_all_readers must refuse Owner-only Tier B row");
        assert_eq!(err_tight_tier_b.word, core_scope::words::AUDIENCE_WIDER);

        // 6. Audience::bind_with_read honors live `scope.disclosure_profile` through central Clamp.
        let non_owner_guest = p.person("resident_no_grant");
        let aud = Audience {
            destination: Roster {
                of: room_id,
                members: vec![
                    Member {
                        who: owner_p.0,
                        window: Window::ALWAYS,
                        role: None,
                    },
                    Member {
                        who: non_owner_guest.0,
                        window: Window::ALWAYS,
                        role: None,
                    },
                ],
            },
            contacts: Vec::new(),
            readers: vec![
                Reader::Everything {
                    reader: owner_p.0,
                    at: Moment(55),
                },
                Reader::Value(ScopeValue {
                    reader: non_owner_guest.0,
                    at: Moment(55),
                    sights: vec![Sight {
                        place: room_place,
                        window: Window::ALWAYS,
                        floor: level::PRIVATE,
                    }],
                }),
            ],
            route: None,
            proved_members: [owner_p.0, non_owner_guest.0].into_iter().collect(),
        };
        assert!(
            aud.bind_with_read(&read_tightened, &[tier_b_row], Moment(55))
                .is_err(),
            "Audience::bind_with_read under meet_all_readers must refuse non-shared Tier B row"
        );
        assert!(
            aud.bind_with_read(&read_opt_in, &[tier_b_row], Moment(55))
                .is_ok(),
            "Audience::bind_with_read under owner_present_tier_b admits Tier B row with present Owner"
        );
        assert!(
            aud.bind_with_read(&read_opt_in, &[tier_a_row], Moment(55))
                .is_err(),
            "Audience::bind_with_read under owner_present_tier_b STILL refuses Tier A row"
        );
    }

    #[test]
    fn effective_readers_cover_place_and_requires_read_sight_refusal() {
        let w_a = world("a");
        let w_b = world("b");
        let proj_alpha = Place {
            project: core_rows::scope::Axis::One(id("proj-alpha")),
            ..w_a
        };
        let proj_beta = Place {
            project: core_rows::scope::Axis::One(id("proj-beta")),
            ..w_a
        };
        let owner = Reader::Everything {
            reader: id("owner"),
            at: Moment(100),
        };
        let admin = Reader::EveryWorld {
            reader: id("admin"),
            at: Moment(100),
        };
        let alpha_reader = Reader::Value(core_scope::reader::reader_scope(
            id("bob"),
            Moment(100),
            ProvedReader::Sights(&[Sight {
                place: proj_alpha,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }]),
        ));
        let beta_reader = Reader::Value(core_scope::reader::reader_scope(
            id("cy"),
            Moment(100),
            ProvedReader::Sights(&[Sight {
                place: proj_beta,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }]),
        ));
        let blind_reader = Reader::Value(ScopeValue::nothing(id("blind"), Moment(100)));

        // Fail closed on empty readers.
        assert!(!effective_readers_cover_place(&[], &[], &w_a));
        // Overlap semantics: subproject sight covers its enclosing world, not a sibling project.
        assert!(effective_readers_cover_place(
            &[alpha_reader.clone()],
            &[],
            &w_a
        ));
        assert!(effective_readers_cover_place(
            &[alpha_reader.clone()],
            &[],
            &proj_alpha
        ));
        assert!(!effective_readers_cover_place(
            &[alpha_reader.clone()],
            &[],
            &proj_beta
        ));
        assert!(!effective_readers_cover_place(
            &[alpha_reader.clone()],
            &[],
            &w_b
        ));
        // Cross-world readers cover any world when unmet by narrower audience.
        assert!(effective_readers_cover_place(&[owner.clone()], &[], &w_b));
        assert!(effective_readers_cover_place(&[admin], &[], &w_b));
        // Audience meet monotonically narrows: adding a disjoint or blind audience refuses.
        assert!(!effective_readers_cover_place(
            &[owner.clone()],
            &[beta_reader],
            &proj_alpha
        ));
        assert!(!effective_readers_cover_place(
            &[owner],
            &[blind_reader],
            &w_a
        ));

        // Gate judging enforces VerbMark::RequiresReadSight before any Store content reads.
        let mut v = vault();
        let mut rows = BTreeMap::new();
        for d in v.tables.verbs.iter() {
            let mut entry = d.what.clone();
            if d.name == n("notes.list") {
                entry
                    .marks
                    .insert(core_pack_api::VerbMark::RequiresReadSight);
            }
            rows.insert(
                d.name.clone(),
                VerbRow {
                    entry,
                    owner: d.owner.clone(),
                    body: VerbBody::NotHere,
                },
            );
        }
        v.verbs = Arc::new(VerbTable::from_rows(rows));

        let mut p = People::new(&["ann", "bob"], &[]);
        let bob = p.holder("bob");
        p.give(bob, &[n("notes.list")], Reach::At(w_a));
        let read_without_sight = read_state(&v, &p, MachinePart::default(), true);
        let req_world = request(&p, "bob", "notes.list", ActInput::default());
        let refusal = judged(&read_without_sight, &req_world)
            .expect_err("RequiresReadSight must refuse caller without memory.read sight");
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
        assert_eq!(
            refusal.why,
            "the readers of this act lack read sight at its place"
        );

        // Holding memory.read at a narrower subplace allows framing at the enclosing world, not a sibling.
        let sub_alpha = Place {
            facet: core_rows::scope::Axis::One(id("sub-alpha")),
            ..w_a
        };
        let sub_beta = Place {
            facet: core_rows::scope::Axis::One(id("sub-beta")),
            ..w_a
        };
        p.give(bob, &[powers::READ], Reach::At(sub_alpha));
        let read_subplace = read_state(&v, &p, MachinePart::default(), true);
        assert!(
            judged(&read_subplace, &req_world).is_ok(),
            "subplace read sight overlaps enclosing world frame"
        );
        let mut req_beta = request(&p, "bob", "notes.list", ActInput::default());
        req_beta.place = sub_beta;
        let refusal_beta = judged(&read_subplace, &req_beta)
            .expect_err("sibling subplace without read sight must refuse");
        assert_eq!(refusal_beta.word, core_grant::words::MISSING_POWER);
    }

    #[test]
    fn effective_readers_cover_place_under_sight_enforces_cut_places_and_frozen_readers() {
        use crate::view::run_sight::{FrozenReader, RunSight};

        let w_a = world("a");
        let w_b = world("b");
        let proj_alpha = Place {
            project: core_rows::scope::Axis::One(id("sight-proj-alpha")),
            ..w_a
        };
        let proj_beta = Place {
            project: core_rows::scope::Axis::One(id("sight-proj-beta")),
            ..w_a
        };
        let facet_f1 = Place {
            facet: core_rows::scope::Axis::One(id("sight-facet-f1")),
            ..w_a
        };
        let owner = Reader::Everything {
            reader: id("sight-owner"),
            at: Moment(100),
        };
        let make_reader = |name: &str, place: Place| {
            Reader::Value(core_scope::reader::reader_scope(
                id(name),
                Moment(100),
                ProvedReader::Sights(&[Sight {
                    place,
                    window: Window::ALWAYS,
                    floor: level::RESTRICTED,
                }]),
            ))
        };
        let world_a_reader = make_reader("world-a-reader", w_a);
        let alpha_reader = make_reader("alpha-reader", proj_alpha);
        let beta_reader = make_reader("beta-reader", proj_beta);
        let f1_reader = make_reader("f1-reader", facet_f1);
        let blind_reader = Reader::Value(ScopeValue::nothing(id("sight-blind"), Moment(100)));

        let make_sight = |places: Option<BTreeSet<Place>>, frozen: &[&Reader]| RunSight {
            places,
            frozen_readers: frozen
                .iter()
                .map(|r| FrozenReader::from_reader(r, Vec::new()))
                .collect(),
            incarnation: id("sight-incarnation"),
            case_sources: None,
        };

        // 1. `run_sight = None` preserves existing behavior (including empty readers & audience meet).
        assert!(!effective_readers_cover_place_under_sight(
            &[],
            &[],
            None,
            &w_a
        ));
        assert!(effective_readers_cover_place_under_sight(
            &[alpha_reader.clone()],
            &[],
            None,
            &proj_alpha
        ));
        assert!(effective_readers_cover_place_under_sight(
            &[alpha_reader.clone()],
            &[],
            None,
            &w_a
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[alpha_reader.clone()],
            &[],
            None,
            &proj_beta
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[beta_reader.clone()],
            None,
            &proj_alpha
        ));
        assert_eq!(
            effective_readers_cover_place(&[world_a_reader.clone()], &[], &proj_beta),
            effective_readers_cover_place_under_sight(
                &[world_a_reader.clone()],
                &[],
                None,
                &proj_beta
            )
        );

        // 2. `run_sight.places = Some({alpha})` admits `alpha`, rejects disjoint `beta`,
        //    rejects `Some(empty)`, and enforces triple intersection `s.place ∩ place ∩ outer`.
        let cut_alpha = make_sight(Some(BTreeSet::from([proj_alpha])), &[]);
        assert!(effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[],
            Some(&cut_alpha),
            &proj_alpha
        ));
        assert!(effective_readers_cover_place_under_sight(
            &[world_a_reader.clone()],
            &[],
            Some(&cut_alpha),
            &proj_alpha
        ));
        assert!(effective_readers_cover_place_under_sight(
            &[alpha_reader.clone()],
            &[],
            Some(&cut_alpha),
            &w_a
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[],
            Some(&cut_alpha),
            &proj_beta
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[world_a_reader.clone()],
            &[],
            Some(&cut_alpha),
            &proj_beta
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[],
            Some(&cut_alpha),
            &w_b
        ));
        // Empty `Some(BTreeSet::new())` rejects every place, even for Owner.
        let cut_empty = make_sight(Some(BTreeSet::new()), &[]);
        assert!(!effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[],
            Some(&cut_empty),
            &proj_alpha
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[],
            Some(&cut_empty),
            &w_a
        ));
        // Empty triple intersection: live reader covers `beta`, `place = world`, cut is `{alpha}`.
        // Pairwise `beta ∩ world` and `world ∩ alpha` are non-empty, yet `beta ∩ world ∩ alpha = ∅`.
        assert!(!effective_readers_cover_place_under_sight(
            &[beta_reader.clone()],
            &[],
            Some(&cut_alpha),
            &w_a
        ));
        // Non-empty cross-axis triple intersection: `facet_f1 ∩ world ∩ proj_alpha != ∅`.
        assert!(effective_readers_cover_place_under_sight(
            &[f1_reader],
            &[],
            Some(&cut_alpha),
            &w_a
        ));

        // 3. `run_sight.places = None` with launch-time `frozen_readers` covering only `alpha`
        //    rejects `beta` even when live readers cover `world` / `beta` (or Owner).
        let frozen_alpha = make_sight(None, &[&alpha_reader]);
        assert!(effective_readers_cover_place_under_sight(
            &[world_a_reader.clone()],
            &[],
            Some(&frozen_alpha),
            &proj_alpha
        ));
        assert!(effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[],
            Some(&frozen_alpha),
            &w_a
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[world_a_reader.clone()],
            &[],
            Some(&frozen_alpha),
            &proj_beta
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[beta_reader.clone()],
            &[],
            Some(&frozen_alpha),
            &proj_beta
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[],
            Some(&frozen_alpha),
            &proj_beta
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[],
            Some(&frozen_alpha),
            &w_b
        ));
        // Live `beta` met with frozen `alpha` has empty meet even at `w_a`.
        assert!(!effective_readers_cover_place_under_sight(
            &[beta_reader.clone()],
            &[],
            Some(&frozen_alpha),
            &w_a
        ));
        // Multiple frozen readers are all met: adding a blind frozen reader rejects everything.
        let frozen_with_blind = make_sight(None, &[&alpha_reader, &blind_reader]);
        assert!(!effective_readers_cover_place_under_sight(
            &[owner.clone()],
            &[],
            Some(&frozen_with_blind),
            &proj_alpha
        ));
        // Combined frozen reader (`beta`) and cut places (`alpha`) reject `w_a` (empty triple overlap).
        let frozen_beta_cut_alpha = make_sight(Some(BTreeSet::from([proj_alpha])), &[&beta_reader]);
        assert!(!effective_readers_cover_place_under_sight(
            &[owner],
            &[],
            Some(&frozen_beta_cut_alpha),
            &w_a
        ));
    }

    #[test]
    fn per_grant_read_narrowing_isolates_grants_and_preserves_independent_sights() {
        use core_scope::ScopeValueRules;
        let v = vault();
        let mut p = People::new(&["ann", "bob", "cy"], &[]);
        let bob = p.holder("bob");
        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let nested_b = Place {
            facet: Axis::One(id("nested-facet-under-b")),
            ..proj_b
        };
        let proj_c = Place {
            facet: Axis::One(id("proj-c")),
            ..w_a
        };

        // Grant A: `memory.read` at parent `w_a`, narrowed away at `proj_b`.
        let grant_a = p.give(bob, &[powers::READ], Reach::At(w_a));
        // Write-only Grant at the same parent reach (and vault) must NEVER bypass Grant A's narrowing.
        p.give(bob, &[n("notes.write")], Reach::At(w_a));
        p.give(bob, &[n("notes.write")], Reach::Vault);
        let narrow_b = core_grant::fold::Narrow {
            grant: grant_a,
            at: Reach::At(proj_b),
            removes: [powers::READ].into_iter().collect(),
            lower_maxima: BTreeMap::new(),
        };
        p.fold("ann", act_kinds::NARROW, payload(&narrow_b))
            .expect("owner narrows grant A at proj_b");

        let read = read_state(&v, &p, MachinePart::default(), true);
        let reader = scope_of(&read, &bob, read.folded.role_value());
        assert!(
            !matches!(reader, Reader::EveryWorld { .. }),
            "a narrowed world Grant is never EveryWorld"
        );
        assert!(
            reader.admits_at_in(Some(&read.snapshot), &w_a, Moment(10), level::PRIVATE),
            "parent place remains visible"
        );
        assert!(
            reader.admits_at_in(Some(&read.snapshot), &proj_a, Moment(10), level::PRIVATE),
            "unnarrowed sibling proj_a remains visible"
        );
        assert!(
            !reader.admits_at_in(Some(&read.snapshot), &proj_b, Moment(10), level::PRIVATE),
            "narrowed proj_b is strictly hidden"
        );
        assert!(
            !reader.admits_at_in(Some(&read.snapshot), &nested_b, Moment(10), level::PRIVATE),
            "nested sub-place under narrowed proj_b is strictly hidden"
        );
        // Standalone `value_over` stays fail-closed on narrowed sub-places.
        assert!(
            !reader
                .value_over(&[w_a.world].into_iter().collect())
                .admits(&proj_b, Moment(10), level::PRIVATE),
            "value_over never leaks narrowed proj_b"
        );
        // Overlap checks respect exclusions and empty meets.
        assert!(effective_readers_cover_place(&[reader.clone()], &[], &w_a));
        assert!(effective_readers_cover_place(
            &[reader.clone()],
            &[],
            &proj_a
        ));
        assert!(!effective_readers_cover_place(
            &[reader.clone()],
            &[],
            &proj_b
        ));
        let only_b = Reader::Value(core_scope::reader::reader_scope(
            id("only-b"),
            Moment(10),
            ProvedReader::Sights(&[Sight {
                place: proj_b,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }]),
        ));
        assert!(
            !effective_readers_cover_place(&[reader.clone()], &[only_b], &w_a),
            "meet of (w_a \\ proj_b) and (proj_b) is empty"
        );

        // Second narrowed Grant B on `w_a` narrowed at `proj_a` and `proj_c` (while Grant A also
        // narrows `proj_c`): each Grant's exclusions are evaluated per Grant.
        let narrow_a_c = core_grant::fold::Narrow {
            grant: grant_a,
            at: Reach::At(proj_c),
            removes: [powers::READ].into_iter().collect(),
            lower_maxima: BTreeMap::new(),
        };
        p.fold("ann", act_kinds::NARROW, payload(&narrow_a_c))
            .expect("owner also narrows grant A at proj_c");
        let grant_b = p.give(bob, &[powers::READ], Reach::At(w_a));
        for excl in [proj_a, proj_c] {
            let narrow = core_grant::fold::Narrow {
                grant: grant_b,
                at: Reach::At(excl),
                removes: [powers::READ].into_iter().collect(),
                lower_maxima: BTreeMap::new(),
            };
            p.fold("ann", act_kinds::NARROW, payload(&narrow))
                .expect("owner narrows grant B");
        }
        let read2 = read_state(&v, &p, MachinePart::default(), true);
        let reader2 = scope_of(&read2, &bob, read2.folded.role_value());
        assert!(
            reader2.admits_at_in(Some(&read2.snapshot), &proj_a, Moment(10), level::PRIVATE),
            "proj_a is admitted independently through grant A"
        );
        assert!(
            reader2.admits_at_in(Some(&read2.snapshot), &proj_b, Moment(10), level::PRIVATE),
            "proj_b is admitted independently through grant B"
        );
        assert!(
            !reader2.admits_at_in(Some(&read2.snapshot), &proj_c, Moment(10), level::PRIVATE),
            "proj_c is excluded by every Grant and stays hidden"
        );

        // An independent unnarrowed Grant at `proj_c` admits `proj_c` without being suppressed
        // by Grant A's or Grant B's narrowings.
        p.give(bob, &[powers::READ], Reach::At(proj_c));
        let read3 = read_state(&v, &p, MachinePart::default(), true);
        let reader3 = scope_of(&read3, &bob, read3.folded.role_value());
        assert!(
            reader3.admits_at_in(Some(&read3.snapshot), &proj_c, Moment(10), level::PRIVATE),
            "independent unnarrowed Grant admits proj_c"
        );
    }

    #[test]
    fn delegate_read_grant_inherits_parent_sub_place_narrowing() {
        let v = vault();
        let mut p = People::new(&["ann", "bob", "cy"], &[]);
        let bob = p.holder("bob");
        let cy = p.holder("cy");
        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };

        let bob_grant = p.give(bob, &[powers::READ, powers::GIVE], Reach::At(w_a));
        let cy_delegate = Give {
            holder: cy,
            role: None,
            powers: [powers::READ].into_iter().collect(),
            reach: Reach::At(w_a),
            kind: GrantKind::Delegate {
                ends: Moment(10_000),
            },
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        p.fold("bob", act_kinds::GIVE, payload(&cy_delegate))
            .expect("bob delegates read at w_a to cy");

        // Owner narrows Bob's parent Grant at `proj_b`.
        let narrow = core_grant::fold::Narrow {
            grant: bob_grant,
            at: Reach::At(proj_b),
            removes: [powers::READ].into_iter().collect(),
            lower_maxima: BTreeMap::new(),
        };
        p.fold("ann", act_kinds::NARROW, payload(&narrow))
            .expect("owner narrows bob's parent grant at proj_b");

        let read = read_state(&v, &p, MachinePart::default(), true);
        let cy_reader = scope_of(&read, &cy, read.folded.role_value());
        assert!(
            cy_reader.admits_at_in(Some(&read.snapshot), &w_a, Moment(10), level::PRIVATE),
            "delegate keeps parent place visible"
        );
        assert!(
            cy_reader.admits_at_in(Some(&read.snapshot), &proj_a, Moment(10), level::PRIVATE),
            "delegate keeps unnarrowed sibling proj_a visible"
        );
        assert!(
            !cy_reader.admits_at_in(Some(&read.snapshot), &proj_b, Moment(10), level::PRIVATE),
            "delegate inherits parent grant's narrowing at proj_b"
        );
    }

    #[test]
    fn quorum_holders_setting_flows_into_both_wait_judgements() {
        let mut p = People::new(&["ann", "bea"], &["scribe"]);
        let scribe = p.holder("scribe");
        p.give(
            scribe,
            &[powers::READ, n("notes.write"), n("notes.list")],
            Reach::At(world("a")),
        );

        let cases: &[(Option<Value>, Option<u32>)] = &[
            (None, None),
            (Some(Value::Int(1)), None),
            (Some(Value::Int(2)), Some(2)),
            (Some(Value::Int(-1)), Some(u32::MAX)),
        ];
        for (setting, expected_quorum) in cases {
            let v = match setting {
                None => vault(),
                Some(val) => {
                    vault_with(&[(core_checkin::keys::QUORUM_HOLDERS, val.clone())], false)
                }
            };
            let read = read_state(&v, &p, MachinePart::default(), true);

            let w_req = request(&p, "scribe", "notes.write", ActInput::default());
            let w_j = judged(&read, &w_req).expect("scribe holds notes.write");
            let mut w_facts = wait_facts(
                &read,
                w_j.call,
                &w_j.verb,
                &w_req.input,
                &w_j.actor,
                &w_j.power,
            );
            w_facts.run_proposal = true;

            let Waits::Ask {
                plan: plain_plan, ..
            } = does_it_wait(&read, &w_facts, &w_j.power, None).expect("does_it_wait")
            else {
                panic!("write proposal must ask");
            };
            let (
                Waits::Ask {
                    plan: contrib_plan, ..
                },
                _,
            ) = does_it_wait_with_contributors(&read, &w_facts, &w_j.power, None, None, &[])
                .expect("does_it_wait_with_contributors")
            else {
                panic!("write proposal with contributors must ask");
            };
            assert_eq!(plain_plan.to, core_checkin::AskTo::Ladder);
            assert_eq!(plain_plan.proof.quorum, *expected_quorum, "{setting:?}");
            assert_eq!(contrib_plan.to, core_checkin::AskTo::Ladder);
            assert_eq!(contrib_plan.proof.quorum, *expected_quorum, "{setting:?}");

            // Reads never wait regardless of quorum setting.
            let r_req = request(&p, "scribe", "notes.list", ActInput::default());
            let r_j = judged(&read, &r_req).expect("scribe holds notes.list");
            let mut r_facts = wait_facts(
                &read,
                r_j.call,
                &r_j.verb,
                &r_req.input,
                &r_j.actor,
                &r_j.power,
            );
            r_facts.run_proposal = true;
            assert!(matches!(
                does_it_wait(&read, &r_facts, &r_j.power, None),
                Ok(Waits::Go(GoBasis::Read))
            ));
            assert!(matches!(
                does_it_wait_with_contributors(&read, &r_facts, &r_j.power, None, None, &[]),
                Ok((Waits::Go(GoBasis::Read), _))
            ));
        }
    }
    #[test]
    fn sub_place_narrowing_hold_fixes_owner_present_tier_b_mixed_rows_and_owner_absent() {
        use crate::view::{NarrowedGrantSight, NarrowedReader};
        use core_scope::disclosure::{DisclosureProfile, Tier};
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::room::RoomRoster;
        use core_scope::{Actor, ActorKind};

        let w_a = world("a");
        let proj_a = Place {
            project: Axis::One(id("proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let room_id = id("tier-b-mixed-room");

        let owner_id = id("owner");
        let bob_id = id("bob");
        let owner_reader = Reader::Everything {
            reader: owner_id,
            at: Moment(100),
        };
        let bob_narrowed = NarrowedReader::into_reader(
            ScopeValue::nothing(bob_id, Moment(100)),
            vec![
                NarrowedGrantSight::new(Reach::At(w_a), vec![proj_b])
                    .expect("valid narrowed grant"),
            ],
        );

        let tier_a_proj_a = Shown {
            row: id("tier-a-proj-a"),
            place: proj_a,
            written: Moment(10),
            level: level::RESTRICTED,
        };
        let tier_b_proj_b = Shown {
            row: id("tier-b-proj-b"),
            place: proj_b,
            written: Moment(10),
            level: level::PUBLIC,
        };
        let tier_a_proj_b = Shown {
            row: id("tier-a-proj-b"),
            place: proj_b,
            written: Moment(10),
            level: level::RESTRICTED,
        };
        let tier_a_world_a = Shown {
            row: id("tier-a-world-a"),
            place: w_a,
            written: Moment(10),
            level: level::RESTRICTED,
        };

        // 1. Proved Owner + narrowed Bob under OwnerPresentTierB.
        let aud_with_owner = Audience {
            destination: Roster {
                of: room_id,
                members: vec![
                    Member {
                        who: owner_id,
                        window: Window::ALWAYS,
                        role: None,
                    },
                    Member {
                        who: bob_id,
                        window: Window::ALWAYS,
                        role: None,
                    },
                ],
            },
            contacts: Vec::new(),
            readers: vec![owner_reader, bob_narrowed.clone()],
            route: None,
            proved_members: [owner_id, bob_id].into_iter().collect(),
        };
        assert!(
            aud_with_owner
                .bind_rows_with_profile(
                    &[tier_a_proj_a, tier_b_proj_b],
                    Moment(50),
                    DisclosureProfile::OwnerPresentTierB,
                )
                .is_ok(),
            "OwnerPresentTierB with proved Owner admits Tier A at unnarrowed proj_a + Tier B at narrowed proj_b"
        );
        let err_a_excl = aud_with_owner
            .bind_rows_with_profile(
                &[tier_a_proj_b, tier_b_proj_b],
                Moment(50),
                DisclosureProfile::OwnerPresentTierB,
            )
            .expect_err("Tier A at narrowed proj_b must still be refused");
        assert_eq!(err_a_excl.word, core_scope::words::AUDIENCE_WIDER);
        let err_meet = aud_with_owner
            .bind_rows_with_profile(
                &[tier_a_proj_a, tier_b_proj_b],
                Moment(50),
                DisclosureProfile::MeetAllReaders,
            )
            .expect_err("MeetAllReaders refuses narrowed Tier B even with Owner present");
        assert_eq!(err_meet.word, core_scope::words::AUDIENCE_WIDER);

        // 2. Owner ABSENT under OwnerPresentTierB: Tier B at narrowed proj_b MUST be refused
        //    even alongside a Tier A row at parent World A.
        let aud_no_owner = Audience {
            destination: Roster {
                of: room_id,
                members: vec![Member {
                    who: bob_id,
                    window: Window::ALWAYS,
                    role: None,
                }],
            },
            contacts: Vec::new(),
            readers: vec![bob_narrowed],
            route: None,
            proved_members: [bob_id].into_iter().collect(),
        };
        let err_no_owner = aud_no_owner
            .bind_rows_with_profile(
                &[tier_a_world_a, tier_b_proj_b],
                Moment(50),
                DisclosureProfile::OwnerPresentTierB,
            )
            .expect_err("Owner-absent OwnerPresentTierB must refuse narrowed Tier B");
        assert_eq!(err_no_owner.word, core_scope::words::AUDIENCE_WIDER);

        // 3. Revalidation (`live_clamp_for_destination`) under real Grant + RoomRoster.
        let mut p = People::new(&["ann", "bob"], &[]);
        let ann_p = p.person("ann");
        let bob_p = p.person("bob");
        let grant = p.give(Holder::person(bob_p), &[powers::READ], Reach::At(w_a));
        let narrow = core_grant::fold::Narrow {
            grant,
            at: Reach::At(proj_b),
            removes: [powers::READ].into_iter().collect(),
            lower_maxima: BTreeMap::new(),
        };
        p.fold("ann", act_kinds::NARROW, payload(&narrow))
            .expect("narrow bob grant at proj_b");

        let mut core = core_pack::declaration_part();
        core.keys.push(
            KeyDecl::new(
                core_scope::KEY_DISCLOSURE_PROFILE,
                Value::Text("meet_all_readers".into()),
                Value::Text("meet_all_readers".into()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        core.kinds.extend(core_memory::kinds());
        core.kinds.push(KindDecl::new(
            core_scope::KIND_ROOM_ROSTER,
            core_scope::TABLE_ROOM,
            Shape::Table,
        ));
        let tables = Arc::new(put_together(&core, &[]).expect("tables"));
        let (store, mut writer) = Store::open_in_memory();
        writer.set_kinds(&tables.kinds).expect("kinds");
        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(50),
            basis: id("reval-setup"),
            machine: id("this machine"),
        };
        writer
            .apply(Change::from_batch(
                core_setting::first_commit(&tables.keys),
                &stamp,
            ))
            .expect("first commit");
        writer
            .apply(Change::from_batch(
                core_setting::set(
                    &store.snapshot(),
                    &tables.keys,
                    &core_scope::KEY_DISCLOSURE_PROFILE,
                    core_setting::SettingPlace::Vault,
                    Value::Text("owner_present_tier_b".into()),
                )
                .expect("set owner_present_tier_b"),
                &stamp,
            ))
            .expect("profile lands");

        let room1_id = id("reval-room-owner");
        let room1_place = Place {
            relationship: Axis::One(room1_id),
            ..w_a
        };
        let ann_actor = Actor {
            who: ann_p.0,
            kind: ActorKind::Human,
        };
        let room1 = RoomRoster::make(
            room1_id,
            room1_place,
            RoomRoles::shipped(),
            &ann_actor,
            Moment(10),
        )
        .expect("room1")
        .roster
        .add(&ann_actor, bob_p.0, History::Full, None, Moment(12))
        .expect("add bob")
        .roster;

        let room2_id = id("reval-room-no-owner");
        let room2_place = Place {
            relationship: Axis::One(room2_id),
            ..w_a
        };
        let bob_actor = Actor {
            who: bob_p.0,
            kind: ActorKind::Human,
        };
        let room2 = RoomRoster::make(
            room2_id,
            room2_place,
            RoomRoles::shipped(),
            &bob_actor,
            Moment(10),
        )
        .expect("room2")
        .roster;

        writer
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::new(
                        RowKey::by_id(core_scope::TABLE_ROOM, room1_id),
                        core_scope::KIND_ROOM_ROSTER,
                        room1_place,
                        room1.to_bytes(),
                    ))
                    .put(Draft::new(
                        RowKey::by_id(core_scope::TABLE_ROOM, room2_id),
                        core_scope::KIND_ROOM_ROSTER,
                        room2_place,
                        room2.to_bytes(),
                    )),
                &stamp,
            ))
            .expect("rooms land");

        let read = ReadState {
            snapshot: store.snapshot(),
            folded: Arc::new(Folded {
                people: p.people.clone().into(),
                grant: p.grants.clone().into(),
                ..Folded::empty()
            }),
            tables,
            verbs: Arc::new(VerbTable::default()),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("this machine"),
            times: Times {
                authority: Moment(55),
                recording: Moment(55),
            },
        };
        let rt = read.folded.role_value();

        let proj1 = project_audience(
            &read,
            &room1_place,
            &[],
            DisclosureProfile::OwnerPresentTierB,
        );
        let (_, verdict) = revalidate_projected_audience_with_clamp(
            &read,
            &proj1,
            &room1_place,
            &[],
            rt,
            &[],
            &[tier_a_proj_a, tier_b_proj_b],
            None,
            Tier::B,
        )
        .expect("revalidation with Owner present admits mixed Tier A unnarrowed + Tier B narrowed");
        assert!(verdict.presence_notice);

        let err_reval_a = revalidate_projected_audience_with_clamp(
            &read,
            &proj1,
            &room1_place,
            &[],
            rt,
            &[],
            &[tier_b_proj_b],
            None,
            Tier::A,
        )
        .expect_err("revalidation with Tier::A must refuse narrowed proj_b");
        assert_eq!(err_reval_a.word, core_scope::words::AUDIENCE_WIDER);

        let proj2 = project_audience(
            &read,
            &room2_place,
            &[],
            DisclosureProfile::OwnerPresentTierB,
        );
        let err_reval_no_owner = revalidate_projected_audience_with_clamp(
            &read,
            &proj2,
            &room2_place,
            &[],
            rt,
            &[],
            &[tier_a_world_a, tier_b_proj_b],
            None,
            Tier::B,
        )
        .expect_err("revalidation without Owner must refuse narrowed Tier B");
        assert_eq!(err_reval_no_owner.word, core_scope::words::AUDIENCE_WIDER);
    }

    #[test]
    fn sub_place_narrowing_hold_fixes_effective_cover_disjoint_windows() {
        use crate::view::run_sight::RunSight;
        use crate::view::{NarrowedGrantSight, NarrowedReader};

        let w_a = world("a");
        let proj_b = Place {
            project: Axis::One(id("proj-b")),
            ..w_a
        };
        let win = |from: u64, until: u64| Window {
            from: Some(Moment(from)),
            until: Some(Moment(until)),
        };
        let narrowed_with_base = |name: &str, window: Window| {
            let base = core_scope::reader::reader_scope(
                id(name),
                Moment(100),
                ProvedReader::Sights(&[Sight {
                    place: proj_b,
                    window,
                    floor: level::RESTRICTED,
                }]),
            );
            let grant = NarrowedGrantSight::new(Reach::At(w_a), vec![proj_b]).expect("grant");
            NarrowedReader::into_reader(base, vec![grant])
        };

        // 1. Single narrowed reader (`w_a \ proj_b` + base `proj_b [10..20]`) + plain reader (`proj_b [30..40]`).
        let r1 = narrowed_with_base("r1", win(10, 20));
        let r2_plain = Reader::Value(core_scope::reader::reader_scope(
            id("r2"),
            Moment(100),
            ProvedReader::Sights(&[Sight {
                place: proj_b,
                window: win(30, 40),
                floor: level::RESTRICTED,
            }]),
        ));
        assert!(
            !effective_readers_cover_place_under_sight(
                &[r1.clone()],
                &[r2_plain.clone()],
                None,
                &proj_b
            ),
            "disjoint windows at proj_b must not cover proj_b"
        );
        assert!(
            !effective_readers_cover_place_under_sight(&[r1.clone()], &[r2_plain], None, &w_a),
            "disjoint windows at proj_b must not bypass cover check at parent w_a"
        );

        // 2. Two narrowed readers with disjoint windows at proj_b (`[10..20]` vs `[30..40]`).
        let r2_disjoint = narrowed_with_base("r2n", win(30, 40));
        let cut_b = RunSight {
            places: Some(BTreeSet::from([proj_b])),
            frozen_readers: Vec::new(),
            incarnation: id("cut-b"),
            case_sources: None,
        };
        assert!(!effective_readers_cover_place_under_sight(
            &[r1.clone()],
            &[r2_disjoint.clone()],
            None,
            &proj_b,
        ));
        assert!(!effective_readers_cover_place_under_sight(
            &[r1],
            &[r2_disjoint],
            Some(&cut_b),
            &w_a,
        ));

        // 3. Two narrowed readers with overlapping windows at proj_b (`[10..35]` vs `[30..40]`).
        let r1_overlap = narrowed_with_base("r1o", win(10, 35));
        let r2_overlap = narrowed_with_base("r2o", win(30, 40));
        assert!(effective_readers_cover_place_under_sight(
            &[r1_overlap.clone()],
            &[r2_overlap.clone()],
            None,
            &proj_b,
        ));
        assert!(effective_readers_cover_place_under_sight(
            &[r1_overlap],
            &[r2_overlap],
            Some(&cut_b),
            &w_a,
        ));
    }

    #[test]
    fn own_job_rejects_foreign_pack_on_way_for_live_and_archived_private_rows() {
        use core_pack_api::BodyForm;
        use core_rows::memory::MemoryCalls;
        use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY};
        use core_rows::readers::Readers;
        use core_rows::store::{DocumentForm, ReaderRule, Want};

        let notes_held = n("notes.private_note");
        let mut notes_decl = notes();
        notes_decl.kinds.push(
            KindDecl::new(
                notes_held.clone(),
                TABLE_ENTITY,
                Shape::Entity {
                    document: Some(DocumentForm::Text),
                },
            )
            .read_by(ReaderRule::Holders),
        );
        let mut mail_decl = mail();
        mail_decl.body = BodyForm::Compiled;
        mail_decl
            .verbs
            .push(VerbDecl::read(n("mail.run"), n("mail.in"), n("mail.out")));

        let tables = Arc::new(
            put_together(
                &core_declaration(),
                &[notes_decl.clone(), mail_decl.clone()],
            )
            .expect("test build puts together"),
        );
        let verbs = Arc::new(VerbTable::from_rows(
            tables
                .verbs
                .iter()
                .map(|d| {
                    (
                        d.name.clone(),
                        VerbRow {
                            entry: d.what.clone(),
                            owner: d.owner.clone(),
                            body: VerbBody::NotHere,
                        },
                    )
                })
                .collect(),
        ));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds registered");

        let mut p = People::new(&["ann", "bob", "cy"], &[]);
        let bob_id = p.person("bob").0;
        let cy_id = p.person("cy").0;
        let notes_pack = pack_holder(&n("notes"));
        let mail_pack = pack_holder(&n("mail"));
        let w_a = world("a");

        p.give(
            notes_pack,
            &[powers::READ, n("notes.list"), n("notes.show")],
            Reach::At(w_a),
        );
        p.give(
            mail_pack,
            &[powers::READ, n("notes.list"), n("notes.show")],
            Reach::At(w_a),
        );
        p.give(p.holder("cy"), &[powers::READ], Reach::At(w_a));

        let stamp = Stamp {
            who: bob_id,
            when: Moment(10),
            basis: id("own-job-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);
        for decl in [&notes_decl, &mail_decl] {
            let (_, batch) =
                core_pack::install(&store.snapshot(), decl, w_a).expect("install pack");
            apply(batch, &format!("install-{}", decl.name), 6);
            apply(
                core_pack::lift_hold(&store.snapshot(), &decl.name, w_a).expect("lift pack hold"),
                &format!("lift-{}", decl.name),
                7,
            );
        }

        let kind_decl = tables
            .kinds
            .get(&notes_held)
            .expect("notes.private_note")
            .clone();
        let writer_readers = Some(Readers::named([bob_id]));
        let mut seed_private = |tag: &str, text: &str, archive: bool, when: u64| -> EntityId {
            let entity = core_memory::entity_id(&notes_held, format!("origin-{tag}").as_bytes());
            let mut body = EntityBody::new(notes_held.clone(), format!("private-{tag}"));
            body.level = level::PRIVATE;
            let cx = WriteContext {
                writer: Writer {
                    id: bob_id,
                    class: WriterClass::Human,
                },
                at: Moment(when),
            };
            let mut batch = core_memory::put_entity(
                &store.snapshot(),
                &kind_decl,
                &cx,
                entity,
                w_a,
                &body,
                &[],
            )
            .expect("put private note");
            for want in &mut batch.wants {
                if let Want::Put(draft) = want {
                    draft.readers = writer_readers.clone();
                }
            }
            apply(batch, &format!("put-{tag}"), when);
            let edit_batch = core_memory::edit_document(
                &store.snapshot(),
                &kind_decl,
                &WriteContext {
                    at: Moment(when + 1),
                    ..cx
                },
                entity,
                core_memory::DocumentChange {
                    offset: 0,
                    remove: 0,
                    insert: text.into(),
                    source: Source::UserStated,
                    written_from: Vec::new(),
                },
            )
            .expect("edit private note doc");
            apply(edit_batch, &format!("edit-{tag}"), when + 1);
            if archive {
                let arch = core_memory::archive(
                    &store.snapshot(),
                    &WriteContext {
                        at: Moment(when + 2),
                        ..cx
                    },
                    &core_memory::entity_key(entity),
                )
                .expect("archive private note");
                apply(arch, &format!("archive-{tag}"), when + 2);
            }
            entity
        };

        let live_entity = seed_private("live", "live secret body", false, 10);
        let archived_entity = seed_private("archived", "archived secret body", true, 20);
        let live_key = core_memory::entity_key(live_entity);
        let archived_key = core_memory::entity_key(archived_entity);
        drop(write);

        let snapshot = store.snapshot();
        let mut folded = Folded::empty();
        folded.people = p.people.clone().into();
        folded.grant = p.grants.clone().into();
        folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
        folded.refresh_role_table(&snapshot, &tables.keys);
        folded.store_seq = snapshot.seq();
        let read = ReadState {
            snapshot,
            folded: Arc::new(folded),
            tables,
            verbs,
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("this machine"),
            times: at(),
        };

        // 1. Direct NarrowedView + ActMemory: `with_packs_on_the_way(&[true, true])` alone MUST
        //    fail closed (no OwnJob for live or archived rows/documents), while sole `[true]` keeps OwnJob.
        let pack_scope = |who: Id| {
            Reader::Value(ScopeValue {
                reader: who,
                at: Moment(100),
                sights: vec![Sight {
                    place: w_a,
                    window: Window::ALWAYS,
                    floor: level::PRIVATE,
                }],
            })
        };
        let two_packs_no_id = NarrowedView::new(
            &read,
            BodyOf::Pack(n("notes")),
            pack_scope(mail_pack.id),
            vec![pack_scope(notes_pack.id)],
        )
        .with_packs_on_the_way(&[true, true]);
        assert!(
            two_packs_no_id.get(&live_key).is_none(),
            "with_packs_on_the_way(&[true, true]) must fail closed on live held row"
        );
        assert!(
            two_packs_no_id
                .memory()
                .read_document(&two_packs_no_id, live_entity)
                .is_none(),
            "with_packs_on_the_way(&[true, true]) must fail closed on live held document"
        );
        assert!(
            two_packs_no_id
                .memory()
                .read_archived_row(&two_packs_no_id, &archived_key)
                .is_none(),
            "with_packs_on_the_way(&[true, true]) must fail closed on archived held row"
        );
        assert!(
            two_packs_no_id
                .memory()
                .read_archived_document(&two_packs_no_id, archived_entity)
                .is_none(),
            "with_packs_on_the_way(&[true, true]) must fail closed on archived held document"
        );

        let single_pack = NarrowedView::new(
            &read,
            BodyOf::Pack(n("notes")),
            pack_scope(notes_pack.id),
            Vec::new(),
        )
        .with_packs_on_the_way(&[true]);
        assert!(single_pack.get(&live_key).is_some());
        assert_eq!(
            single_pack
                .memory()
                .read_archived_document(&single_pack, archived_entity)
                .as_deref(),
            Some("archived secret body")
        );

        // 2. Real Judged::view: [foreign_pack, own_pack] MUST reject OwnJob on live & archived rows/docs.
        let list_req = request(&p, "bob", "notes.list", ActInput::default());
        let foreign_origin = Origin::Nested {
            outer: CallId(id("outer-mail-job")),
            chain: vec![mail_pack, notes_pack],
            fills: None,
            in_fill: 0,
            audience: Vec::new(),
            bound: Vec::new(),
            read: Vec::new(),
            carried: None,
            ordinal: 0,
        };
        let j_foreign = judge_call(
            &read,
            &list_req,
            &foreign_origin,
            &challenge(),
            None,
            None,
            &[],
        )
        .expect("foreign pack calling notes.list judges");
        assert_eq!(j_foreign.power.holders, vec![mail_pack, notes_pack]);
        let v_foreign = j_foreign.view(&read);
        assert!(
            v_foreign.get(&live_key).is_none(),
            "[mail, notes] Judged::view must never grant OwnJob on live notes.private_note"
        );
        assert!(
            v_foreign
                .memory()
                .read_document(&v_foreign, live_entity)
                .is_none(),
            "[mail, notes] Judged::view must never grant OwnJob on live notes.private_note doc"
        );
        assert!(
            v_foreign
                .memory()
                .read_archived_row(&v_foreign, &archived_key)
                .is_none(),
            "[mail, notes] Judged::view must never grant OwnJob on archived notes.private_note"
        );
        assert!(
            v_foreign
                .memory()
                .read_archived_document(&v_foreign, archived_entity)
                .is_none(),
            "[mail, notes] Judged::view must never grant OwnJob on archived notes.private_note doc"
        );

        // 3. Real Judged::view: [own_pack, own_pack] (notes' own job calling an inner verb of notes)
        //    MUST keep OwnJob for both live and archived own-kind rows/documents.
        let own_nested_origin = Origin::Nested {
            outer: CallId(id("outer-notes-job")),
            chain: vec![notes_pack, notes_pack],
            fills: None,
            in_fill: 0,
            audience: Vec::new(),
            bound: Vec::new(),
            read: Vec::new(),
            carried: None,
            ordinal: 0,
        };
        let j_own = judge_call(
            &read,
            &list_req,
            &own_nested_origin,
            &challenge(),
            None,
            None,
            &[],
        )
        .expect("notes calling its own inner verb judges");
        let v_own = j_own.view(&read);
        assert!(
            v_own.get(&live_key).is_some(),
            "[notes, notes] Judged::view keeps OwnJob on live notes.private_note"
        );
        assert_eq!(
            v_own.memory().read_document(&v_own, live_entity).as_deref(),
            Some("live secret body")
        );
        assert!(
            v_own
                .memory()
                .read_archived_row(&v_own, &archived_key)
                .is_some(),
            "[notes, notes] Judged::view keeps OwnJob on archived notes.private_note"
        );
        assert_eq!(
            v_own
                .memory()
                .read_archived_document(&v_own, archived_entity)
                .as_deref(),
            Some("archived secret body")
        );

        // 4. Real Judged::view: own pack's job WITH a non-empty audience MUST NOT get OwnJob.
        let show_req = request(
            &p,
            "bob",
            "notes.show",
            ActInput {
                audience: vec![Named::Person(cy_id)],
                ..ActInput::default()
            },
        );
        let job_origin = Origin::Job {
            pack: n("notes"),
            job: n("notes.sweep"),
            work: id("sweep-work"),
        };
        let j_aud = judge_call(&read, &show_req, &job_origin, &challenge(), None, None, &[])
            .expect("notes job with audience judges");
        let v_aud = j_aud.view(&read);
        assert!(
            v_aud.get(&live_key).is_none(),
            "notes job with audience must never grant OwnJob on live notes.private_note"
        );
        assert!(
            v_aud
                .memory()
                .read_archived_row(&v_aud, &archived_key)
                .is_none(),
            "notes job with audience must never grant OwnJob on archived notes.private_note"
        );
        assert!(
            v_aud
                .memory()
                .read_archived_document(&v_aud, archived_entity)
                .is_none(),
            "notes job with audience must never grant OwnJob on archived notes.private_note doc"
        );
    }

    #[test]
    fn scope_of_isolates_narrowed_grants_and_enforces_limits_circles_pause_and_pack_hash() {
        use core_grant::{
            Change as GrantChange, ChangeSet, Circle, CircleRef, Limit, LimitKind, Membership,
        };
        use core_pack_api::BodyForm;
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        core.kinds.push(KindDecl::new(
            core_scope::KIND_ROOM_ROSTER,
            core_scope::TABLE_ROOM,
            Shape::Table,
        ));
        core.keys
            .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                if decl.name == core_decls::grant::keys::MAX_HOPS {
                    decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                } else {
                    decl
                }
            }));
        let tables =
            Arc::new(put_together(&core, &[notes(), mail()]).expect("scope_of test tables build"));
        let verbs = Arc::new(VerbTable::from_rows(
            tables
                .verbs
                .iter()
                .map(|d| {
                    (
                        d.name.clone(),
                        VerbRow {
                            entry: d.what.clone(),
                            owner: d.owner.clone(),
                            body: VerbBody::NotHere,
                        },
                    )
                })
                .collect(),
        ));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "bob", "cy", "dave", "d1", "d2"], &["bot"]);
        let ann_p = p.person("ann");
        let bob = p.holder("bob");
        let cy = p.holder("cy");
        let dave = p.holder("dave");
        let bot = p.holder("bot");
        let d1 = p.holder("d1");
        let d2 = p.holder("d2");
        let owner_grant = p
            .grants
            .standing_of(&p.holder("ann"))
            .into_iter()
            .find(|g| g.role == Some(core_grant::roles::OWNER))
            .expect("ann owner grant")
            .id;

        let w_a = world("a");
        let w_b = world("b");
        let parent_pid = ProjectId(id("proj-parent"));
        let child_pid = ProjectId(id("proj-child"));
        let parent_place = Place {
            project: Axis::One(parent_pid.0),
            ..w_a
        };
        let child_place = Place {
            project: Axis::One(child_pid.0),
            ..w_a
        };
        let sub_b = Place {
            project: Axis::One(id("proj-limit")),
            ..w_a
        };

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("scope-test-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit");
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
                core_setting::SettingPlace::Vault,
                Value::Int(50),
            )
            .expect("set pause window"),
            "set-pause",
        );

        // Seed parent -> child project ancestry in store.
        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let parent_rev = SignedRevision::unsigned(
            Revision {
                project: parent_pid,
                kind: RevisionKind::Birth,
                follows: None,
                seats: Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p],
                    parents: Vec::new(),
                },
                goal: None,
                home_room: id("home-parent"),
                place: parent_place,
                slice: Slice::whole(),
                at: Moment(10),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &parent_rev, &handed)
                .expect("parent project"),
            "proj-parent",
        );
        let child_rev = SignedRevision::unsigned(
            Revision {
                project: child_pid,
                kind: RevisionKind::Birth,
                follows: None,
                seats: Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p],
                    parents: vec![parent_pid],
                },
                goal: None,
                home_room: id("home-child"),
                place: child_place,
                slice: Slice::whole(),
                at: Moment(11),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &child_rev, &handed)
                .expect("child project"),
            "proj-child",
        );

        // 1. Grant isolation + `meet_along` over project parent chain:
        //    Bob holds READ at `parent_place` narrowed at `child_place`, plus a write-only Grant at
        //    `parent_place` and an independent unnarrowed READ Grant at `w_b`.
        let g_bob_parent = p.give(bob, &[powers::READ], Reach::At(parent_place));
        p.give(bob, &[n("notes.write")], Reach::At(parent_place));
        p.give(bob, &[powers::READ], Reach::At(w_b));
        p.fold(
            "ann",
            act_kinds::NARROW,
            payload(&core_grant::fold::Narrow {
                grant: g_bob_parent,
                at: Reach::At(child_place),
                removes: [powers::READ].into_iter().collect(),
                lower_maxima: BTreeMap::new(),
            }),
        )
        .expect("narrow bob grant at child project");

        // 2. Standing::Out filter: Cy holds Vault READ grant, then is put out.
        p.give(cy, &[powers::READ], Reach::Vault);
        p.people.put_out(&p.person("cy"));

        // 3. Restrictive Circle at `sub_b` (inside `w_a`) for Dave (Grants at `w_a` & `w_b`).
        p.give(dave, &[powers::READ], Reach::At(w_a));
        p.give(dave, &[powers::READ], Reach::At(w_b));
        let circle_id = CircleRef(id("restrict-read-circle"));
        let cs_circle = ChangeSet {
            change_set_id: id("cs-circle"),
            authored_under: Some(owner_grant),
            change: GrantChange::Circle(Circle {
                id: circle_id,
                label: "restrict-read".into(),
                reach: Reach::At(sub_b),
                membership_envelope: BTreeSet::new(),
                restrictions: [powers::READ].into_iter().collect(),
                obligations: BTreeSet::new(),
            }),
        };
        p.fold("ann", cs_circle.kind(), payload(&cs_circle))
            .expect("define restrictive circle");
        let cs_bind = ChangeSet {
            change_set_id: id("cs-bind"),
            authored_under: Some(owner_grant),
            change: GrantChange::Bind(Membership {
                subject: dave,
                circle: circle_id,
                pin: None,
                expires: None,
                timed_release: false,
            }),
        };
        p.fold("ann", cs_bind.kind(), payload(&cs_bind))
            .expect("bind dave to restrictive circle");

        // 4. Grant pause for agent `bot` at `w_b`.
        let g_bot = p.give(bot, &[powers::READ], Reach::At(w_b));
        apply(
            Batch::new().put(core_grant::access::last_use_row(g_bot, Moment(10), &w_a)),
            "bot-last-use",
        );

        // 5. Pack-hash verification:
        //    - `notes` installed with `g_notes_stale` still Candidate -> inert.
        //    - `cand` (not in `tables`, only in catalogue as Candidate) with `g_cand` -> inert.
        //    - `mail` active with `g_mail_ok` -> active.
        let notes_pack = pack_holder(&n("notes"));
        let mail_pack = pack_holder(&n("mail"));
        let cand_pack = pack_holder(&n("cand"));
        let g_notes_stale = p.give(notes_pack, &[powers::READ], Reach::At(w_a));
        let g_mail_ok = p.give(mail_pack, &[powers::READ], Reach::At(w_a));
        let g_cand = p.give(cand_pack, &[powers::READ], Reach::At(w_a));

        let notes_decl = notes();
        let (_, notes_batch) = core_pack::install(&store.snapshot(), &notes_decl, w_a)
            .expect("install notes candidate");
        apply(
            core_pack::grant_came_with(
                notes_batch,
                &notes_decl.name,
                notes_decl.content_hash(),
                g_notes_stale.0,
            ),
            "install-notes-cand",
        );
        let mail_decl = mail();
        let (_, mail_batch) =
            core_pack::install(&store.snapshot(), &mail_decl, w_a).expect("install mail active");
        apply(
            core_pack::grant_came_with(
                mail_batch,
                &mail_decl.name,
                mail_decl.content_hash(),
                g_mail_ok.0,
            ),
            "install-mail-active",
        );
        let mut cand_decl = Declaration::new(n("cand"), Version::new(1, 0, 0));
        cand_decl.body = BodyForm::Compiled;
        let (_, cand_batch) =
            core_pack::install(&store.snapshot(), &cand_decl, w_a).expect("install cand candidate");
        apply(
            core_pack::grant_came_with(
                cand_batch,
                &cand_decl.name,
                cand_decl.content_hash(),
                g_cand.0,
            ),
            "install-cand-only-catalogue",
        );

        // 6. Delegate chain for `max_hops` enforcement (`ann -> d1 -> d2`).
        p.give(d1, &[powers::READ, powers::GIVE], Reach::At(w_b));
        p.fold(
            "d1",
            act_kinds::GIVE,
            payload(&Give {
                holder: d2,
                role: None,
                powers: [powers::READ].into_iter().collect(),
                reach: Reach::At(w_b),
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("d1 delegates to d2");

        // 7. Sub-place IssuedLimit on Bob at `sub_b` (with unnarrowed Grant at `w_a`) and
        //    Owner-basis Limit on Owner `ann` at `sub_b`.
        p.give(bob, &[powers::READ], Reach::At(w_a));
        let cs_limit_bob = ChangeSet {
            change_set_id: id("cs-limit-bob"),
            authored_under: Some(owner_grant),
            change: GrantChange::Block(Limit {
                subject: bob,
                reach: Reach::At(sub_b),
                kind: LimitKind::Deny,
                expires: None,
            }),
        };
        p.fold("ann", cs_limit_bob.kind(), payload(&cs_limit_bob))
            .expect("issue sub-place limit on bob");
        let cs_limit_ann = ChangeSet {
            change_set_id: id("cs-limit-ann"),
            authored_under: Some(owner_grant),
            change: GrantChange::Block(Limit {
                subject: p.holder("ann"),
                reach: Reach::At(sub_b),
                kind: LimitKind::Restrict {
                    removes: [powers::READ].into_iter().collect(),
                },
                expires: None,
            }),
        };
        p.fold("ann", cs_limit_ann.kind(), payload(&cs_limit_ann))
            .expect("issue owner-basis sub-place limit on ann");

        let make_read = |grants: &GrantPart, rec: u64| {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = p.people.clone().into();
            folded.grant = grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.refresh_role_table(&snapshot, &tables.keys);
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: Times {
                    recording: Moment(rec),
                    authority: Moment(100),
                },
            }
        };

        let read_paused = make_read(&p.grants, 100);
        let rt = read_paused.folded.role_value();

        // Bob: narrowed parent_place (via meet_along with child_place) & sub_b limit suppress
        // w_a/parent_place, while independent Grant at w_b still succeeds.
        let bob_scope = scope_of(&read_paused, &bob, rt);
        assert!(
            !bob_scope.admits_at_in(
                Some(&read_paused.snapshot),
                &parent_place,
                Moment(10),
                level::PRIVATE
            ),
            "meet_along narrowing at child project and sub_b limit must suppress parent_place"
        );
        assert!(
            !bob_scope.admits_at_in(
                Some(&read_paused.snapshot),
                &sub_b,
                Moment(10),
                level::PRIVATE
            ),
            "sub-place IssuedLimit must suppress sub_b"
        );
        assert!(
            bob_scope.admits_at_in(
                Some(&read_paused.snapshot),
                &w_b,
                Moment(10),
                level::PRIVATE
            ),
            "unrelated world b grant remains visible to bob"
        );

        // Cy (Standing::Out): receives empty scope.
        let cy_scope = scope_of(&read_paused, &cy, rt);
        assert!(
            matches!(&cy_scope, Reader::Value(v) if v.sights.is_empty()),
            "Standing::Out holder must receive nothing, got {cy_scope:?}"
        );

        // Owner Ann with owner-basis Limit at sub_b: NOT Reader::Everything and NOT EveryWorld.
        let ann_scope = scope_of(&read_paused, &p.holder("ann"), rt);
        assert!(
            !matches!(
                ann_scope,
                Reader::Everything { .. } | Reader::EveryWorld { .. }
            ),
            "owner-basis Limit must revoke Owner's Reader::Everything fast-path"
        );
        assert!(
            !ann_scope.admits_at_in(
                Some(&read_paused.snapshot),
                &sub_b,
                Moment(10),
                level::PRIVATE
            ),
            "owner-basis Limit must suppress sub_b for Owner"
        );

        // Dave with restrictive Circle at sub_b (inside w_a): w_a suppressed, w_b preserved.
        let dave_scope = scope_of(&read_paused, &dave, rt);
        assert!(
            !dave_scope.admits_at_in(
                Some(&read_paused.snapshot),
                &w_a,
                Moment(10),
                level::PRIVATE
            ),
            "restrictive circle at sub_b must suppress overlapping w_a grant"
        );
        assert!(
            dave_scope.admits_at_in(
                Some(&read_paused.snapshot),
                &w_b,
                Moment(10),
                level::PRIVATE
            ),
            "restrictive circle at sub_b must not suppress disjoint w_b grant"
        );

        // Agent bot: paused at recording=100 (100-10 >= 50), active at recording=50 (50-10 < 50).
        let bot_paused = scope_of(&read_paused, &bot, rt);
        assert!(
            !bot_paused.admits_at_in(
                Some(&read_paused.snapshot),
                &w_b,
                Moment(10),
                level::PRIVATE
            ),
            "paused agent Grant must give no sight in scope_of"
        );
        let read_fresh = make_read(&p.grants, 50);
        let bot_fresh = scope_of(&read_fresh, &bot, read_fresh.folded.role_value());
        assert!(
            bot_fresh.admits_at_in(Some(&read_fresh.snapshot), &w_b, Moment(10), level::PRIVATE),
            "unpaused agent Grant keeps its sight in scope_of"
        );

        // Pack hash verification: candidate notes & candidate-only cand denied; active mail admitted.
        assert!(
            !scope_of(&read_paused, &notes_pack, rt).admits_at_in(
                Some(&read_paused.snapshot),
                &w_a,
                Moment(10),
                level::PRIVATE
            ),
            "candidate pack grant in read.tables must not count in scope_of"
        );
        assert!(
            !scope_of(&read_paused, &cand_pack, rt).admits_at_in(
                Some(&read_paused.snapshot),
                &w_a,
                Moment(10),
                level::PRIVATE
            ),
            "candidate pack grant found only via read_catalogue must not count in scope_of"
        );
        assert!(
            scope_of(&read_paused, &mail_pack, rt).admits_at_in(
                Some(&read_paused.snapshot),
                &w_a,
                Moment(10),
                level::PRIVATE
            ),
            "active pack grant with matching hash counts in scope_of"
        );

        // `max_hops`: 1-hop Delegate fails when max_hops == 0, succeeds when max_hops == 1,
        // and obeys per-place overrides along `chain` on production `reader_at` / `scope_now` /
        // `role_table_in_force` paths without relying on `read.folded.role_value()`.
        use core_scope::ScopeValueRules;
        let make_read_stale_folded = |people: &PeoplePart, grants: &GrantPart, rec: u64| {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = people.clone().into();
            folded.grant = grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: Times {
                    recording: Moment(rec),
                    authority: Moment(100),
                },
            }
        };
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(0),
            )
            .expect("set max_hops = 0"),
            "set-max-hops-0",
        );
        let read_hop0 = make_read_stale_folded(&p.people, &p.grants, 50);
        let rt_hop0 =
            role_table_in_force(&read_hop0, &ParentChain::alone(w_b)).expect("role table at w_b");
        assert!(
            !scope_of(&read_hop0, &d2, &rt_hop0).admits_at_in(
                Some(&read_hop0.snapshot),
                &w_b,
                Moment(10),
                level::PRIVATE
            ),
            "delegate grant exceeding Vault max_hops must give no sight via role_table_in_force"
        );
        assert!(
            !reader_at(&read_hop0, &d2, &w_b)
                .expect("reader_at w_b")
                .admits_at_in(Some(&read_hop0.snapshot), &w_b, Moment(10), level::PRIVATE),
            "delegate grant exceeding Vault max_hops must give no sight via reader_at"
        );
        assert!(
            !scope_now(&read_hop0, &d2, &w_b)
                .expect("scope_now w_b")
                .admits(&w_b, Moment(10), level::PRIVATE),
            "delegate grant exceeding Vault max_hops must give no sight via scope_now"
        );
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(1),
            )
            .expect("set max_hops = 1"),
            "set-max-hops-1",
        );
        let read_hop1 = make_read_stale_folded(&p.people, &p.grants, 50);
        assert!(
            reader_at(&read_hop1, &d2, &w_b)
                .expect("reader_at w_b")
                .admits_at_in(Some(&read_hop1.snapshot), &w_b, Moment(10), level::PRIVATE),
            "delegate grant within Vault max_hops keeps its sight via reader_at"
        );
        assert!(
            scope_now(&read_hop1, &d2, &w_b)
                .expect("scope_now w_b")
                .admits(&w_b, Moment(10), level::PRIVATE),
            "delegate grant within Vault max_hops keeps its sight via scope_now"
        );
        // Per-place override on `parent_pid` (`MAX_HOPS = 0`) denies a 1-hop Delegate at
        // `child_place` along `parent_chain_of(child_place)` even while Vault `MAX_HOPS == 1`.
        p.give(d1, &[powers::READ, powers::GIVE], Reach::At(child_place));
        p.fold(
            "d1",
            act_kinds::GIVE,
            payload(&Give {
                holder: d2,
                role: None,
                powers: [powers::READ].into_iter().collect(),
                reach: Reach::At(child_place),
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("d1 delegates child_place to d2");
        let read_child_ok = make_read_stale_folded(&p.people, &p.grants, 50);
        assert!(
            reader_at(&read_child_ok, &d2, &child_place)
                .expect("reader_at child_place before override")
                .admits_at_in(
                    Some(&read_child_ok.snapshot),
                    &child_place,
                    Moment(10),
                    level::PRIVATE
                ),
            "delegate grant at child_place succeeds before per-place max_hops override"
        );
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Project(parent_pid.0),
                Value::Int(0),
            )
            .expect("set parent_pid max_hops = 0"),
            "set-parent-max-hops-0",
        );
        let read_child_denied = make_read_stale_folded(&p.people, &p.grants, 50);
        assert!(
            !reader_at(&read_child_denied, &d2, &child_place)
                .expect("reader_at child_place after override")
                .admits_at_in(
                    Some(&read_child_denied.snapshot),
                    &child_place,
                    Moment(10),
                    level::PRIVATE
                ),
            "per-place parent max_hops = 0 must deny child_place delegate grant via reader_at"
        );
        assert!(
            !scope_now(&read_child_denied, &d2, &child_place)
                .expect("scope_now child_place after override")
                .admits(&child_place, Moment(10), level::PRIVATE),
            "per-place parent max_hops = 0 must deny child_place delegate grant via scope_now"
        );
    }

    #[test]
    fn destination_roster_and_sink_readers_include_all_rooms_and_project_rosters() {
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::{Actor, ActorKind};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        for sk in core_scope::kinds() {
            core.kinds
                .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
        }
        let tables = Arc::new(put_together(&core, &[]).expect("roster test tables"));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "bob", "cy", "dave", "eve", "departed"], &[]);
        let ann_p = p.person("ann");
        let bob_p = p.person("bob");
        let cy_p = p.person("cy");
        let dave_p = p.person("dave");
        let eve_p = p.person("eve");
        let out_p = p.person("departed");
        p.people.put_out(&out_p);

        let w_a = world("a");
        let proj_id = ProjectId(id("shared-proj"));
        let shared_place = Place {
            project: Axis::One(proj_id.0),
            ..w_a
        };
        let rooms_only_place = Place {
            relationship: Axis::One(id("two-rooms-place")),
            ..w_a
        };
        let proj_only_id = ProjectId(id("proj-only"));
        let proj_only_place = Place {
            project: Axis::One(proj_only_id.0),
            ..w_a
        };

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("roster-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };

        let ann_actor = Actor {
            who: ann_p.0,
            kind: ActorKind::Human,
        };

        // At `shared_place`: PrivateThread (ann + dave), Room 1 (ann + bob), Room 2 (ann + cy + out_p),
        // AND Project (ann + eve + out_p).
        let room1_id = id("shared-room-1");
        let room1 = RoomRoster::make(
            room1_id,
            shared_place,
            RoomRoles::shipped(),
            &ann_actor,
            Moment(10),
        )
        .expect("room1")
        .roster
        .add(&ann_actor, bob_p.0, History::Full, None, Moment(11))
        .expect("add bob")
        .roster;
        let room2_id = id("shared-room-2");
        let room2 = RoomRoster::make(
            room2_id,
            shared_place,
            RoomRoles::shipped(),
            &ann_actor,
            Moment(10),
        )
        .expect("room2")
        .roster
        .add(&ann_actor, cy_p.0, History::Full, None, Moment(11))
        .expect("add cy")
        .roster
        .add(&ann_actor, out_p.0, History::Full, None, Moment(12))
        .expect("add out_p")
        .roster;
        let thread_id = id("shared-thread");
        let thread =
            PrivateThread::start(thread_id, room1_id, shared_place, &ann_actor, Moment(10))
                .expect("thread")
                .roster
                .add(&ann_actor, dave_p.0, History::Full, Moment(11))
                .expect("add dave")
                .roster;

        let room_a_id = id("pair-room-a");
        let room_a = RoomRoster::make(
            room_a_id,
            rooms_only_place,
            RoomRoles::shipped(),
            &ann_actor,
            Moment(10),
        )
        .expect("room_a")
        .roster
        .add(&ann_actor, bob_p.0, History::Full, None, Moment(11))
        .expect("add bob")
        .roster;
        let room_b_id = id("pair-room-b");
        let room_b = RoomRoster::make(
            room_b_id,
            rooms_only_place,
            RoomRoles::shipped(),
            &ann_actor,
            Moment(10),
        )
        .expect("room_b")
        .roster
        .add(&ann_actor, cy_p.0, History::Full, None, Moment(11))
        .expect("add cy")
        .roster
        .add(&ann_actor, out_p.0, History::Full, None, Moment(12))
        .expect("add out_p")
        .roster;

        apply(
            Batch::new()
                .put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_ROOM, room1_id),
                    core_scope::KIND_ROOM_ROSTER,
                    shared_place,
                    room1.to_bytes(),
                ))
                .put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_ROOM, room2_id),
                    core_scope::KIND_ROOM_ROSTER,
                    shared_place,
                    room2.to_bytes(),
                ))
                .put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_THREAD, thread_id),
                    core_scope::KIND_THREAD_AUDIENCE,
                    shared_place,
                    thread.to_bytes(),
                ))
                .put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_ROOM, room_a_id),
                    core_scope::KIND_ROOM_ROSTER,
                    rooms_only_place,
                    room_a.to_bytes(),
                ))
                .put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_ROOM, room_b_id),
                    core_scope::KIND_ROOM_ROSTER,
                    rooms_only_place,
                    room_b.to_bytes(),
                )),
            "put-rooms-and-thread",
        );

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let shared_proj_rev = SignedRevision::unsigned(
            Revision {
                project: proj_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p, eve_p, out_p],
                    parents: Vec::new(),
                }),
                goal: None,
                home_room: id("shared-proj-home"),
                place: shared_place,
                slice: Slice::whole(),
                at: Moment(10),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &shared_proj_rev, &handed)
                .expect("shared project"),
            "put-shared-proj",
        );
        let proj_only_rev = SignedRevision::unsigned(
            Revision {
                project: proj_only_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p, eve_p, out_p],
                    parents: Vec::new(),
                }),
                goal: None,
                home_room: id("proj-only-home"),
                place: proj_only_place,
                slice: Slice::whole(),
                at: Moment(10),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &proj_only_rev, &handed)
                .expect("proj-only"),
            "put-proj-only",
        );

        let snap = store.snapshot();
        let combined = destination_roster_with_people(&snap, &shared_place, Some(&p.people));
        for (label, who) in [
            ("ann", ann_p.0),
            ("bob (room 1)", bob_p.0),
            ("cy (room 2)", cy_p.0),
            ("dave (thread)", dave_p.0),
            ("eve (project)", eve_p.0),
        ] {
            assert!(
                combined.member(&who).is_some(),
                "destination_roster_with_people at shared_place must include {label}"
            );
        }
        assert!(
            combined.member(&out_p.0).is_none(),
            "Standing::Out member must be filtered out of destination_roster_with_people"
        );

        // Two rooms at the same place (no thread): BOTH rooms' members are included, Out filtered.
        let two_rooms = destination_roster_with_people(&snap, &rooms_only_place, Some(&p.people));
        assert!(
            two_rooms.member(&bob_p.0).is_some(),
            "room A member present"
        );
        assert!(two_rooms.member(&cy_p.0).is_some(), "room B member present");
        assert!(two_rooms.member(&out_p.0).is_none(), "Out member filtered");

        // Project-only place (no room, no thread): project roster members are included, Out filtered.
        let proj_only = destination_roster_with_people(&snap, &proj_only_place, Some(&p.people));
        assert!(proj_only.member(&ann_p.0).is_some(), "project lead present");
        assert!(
            proj_only.member(&eve_p.0).is_some(),
            "project member present"
        );
        assert!(
            proj_only.member(&out_p.0).is_none(),
            "Out project member filtered"
        );
    }

    #[test]
    fn audience_epoch_tracks_narrowings_roles_projects_contacts_and_dispatch_open_point_checks_pause()
     {
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_scope::contact::{ContactScope, Giver as ContactGiver};
        use core_scope::{
            AreaMembershipInput, CircleLabelVisibility, OpenPoint, OpenPointRegistry,
        };

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        for sk in core_scope::kinds() {
            core.kinds
                .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
        }
        core.keys.extend(core_grant::access::setting_keys());
        let tables = Arc::new(put_together(&core, &[]).expect("epoch test tables"));
        let verbs = Arc::new(VerbTable::from_rows(
            tables
                .verbs
                .iter()
                .map(|d| {
                    (
                        d.name.clone(),
                        VerbRow {
                            entry: d.what.clone(),
                            owner: d.owner.clone(),
                            body: VerbBody::NotHere,
                        },
                    )
                })
                .collect(),
        ));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "bob", "eve"], &["bot"]);
        let ann_p = p.person("ann");
        let bob_p = p.person("bob");
        let eve_p = p.person("eve");
        let bot_h = p.holder("bot");

        let w_a = world("a");
        let proj_id = ProjectId(id("epoch-proj"));
        let proj_place = Place {
            project: Axis::One(proj_id.0),
            ..w_a
        };
        let narrowed_sub = Place {
            facet: Axis::One(id("epoch-narrow-facet")),
            ..proj_place
        };

        let g_bob = p.give(p.holder("bob"), &[powers::READ], Reach::At(w_a));
        let g_bot = p.give(
            bot_h,
            &[powers::READ, core_setting::CIRCLE_VISIBILITY],
            Reach::At(w_a),
        );

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("epoch-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
                core_setting::SettingPlace::Vault,
                Value::Int(50),
            )
            .expect("set pause window"),
            "set-pause",
            6,
        );
        apply(
            Batch::new().put(core_grant::access::last_use_row(g_bot, Moment(10), &w_a)),
            "bot-last-use",
            7,
        );

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let birth = SignedRevision::unsigned(
            Revision {
                project: proj_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p, bob_p],
                    parents: Vec::new(),
                }),
                goal: None,
                home_room: id("epoch-proj-home"),
                place: proj_place,
                slice: Slice::whole(),
                at: Moment(10),
            },
            ann_p,
        );
        let birth_id = birth.id();
        apply(
            core_project::moves::receive(&store.snapshot(), &birth, &handed)
                .expect("birth project"),
            "proj-birth",
            10,
        );

        let make_read = |grants: &GrantPart, tbl: &Arc<Tables>, rec: u64| {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = p.people.clone().into();
            folded.grant = grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.refresh_role_table(&snapshot, &tbl.keys);
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tbl.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: Times {
                    recording: Moment(rec),
                    authority: Moment(100),
                },
            }
        };

        let read0 = make_read(&p.grants, &tables, 50);
        let ep0 = audience_epoch(&read0, &proj_place);

        // 1a. Grant narrowing changes `grant_rev`.
        let mut p_narrow = People::new(&["ann", "bob", "eve"], &["bot"]);
        p_narrow.grants = p.grants.clone();
        p_narrow.history = p.history.clone();
        p_narrow.seq = p.seq;
        p_narrow
            .fold(
                "ann",
                act_kinds::NARROW,
                payload(&core_grant::fold::Narrow {
                    grant: g_bob,
                    at: Reach::At(narrowed_sub),
                    removes: [powers::READ].into_iter().collect(),
                    lower_maxima: BTreeMap::new(),
                }),
            )
            .expect("narrow bob grant");
        let ep_narrow = audience_epoch(&make_read(&p_narrow.grants, &tables, 50), &proj_place);
        assert_ne!(
            ep_narrow.grant_rev, ep0.grant_rev,
            "grant narrowing must advance audience_epoch.grant_rev"
        );

        // 1b. Project roster edit changes `membership_rev`.
        let rev2 = SignedRevision::unsigned(
            Revision {
                project: proj_id,
                kind: RevisionKind::Change,
                follows: Some(birth_id),
                seats: core_project::normalized(&Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p, bob_p, eve_p],
                    parents: Vec::new(),
                }),
                goal: None,
                home_room: id("epoch-proj-home"),
                place: proj_place,
                slice: Slice::whole(),
                at: Moment(20),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &rev2, &handed)
                .expect("add eve to project"),
            "proj-add-eve",
            20,
        );
        let ep_proj = audience_epoch(&make_read(&p.grants, &tables, 50), &proj_place);
        assert_ne!(
            ep_proj.membership_rev, ep0.membership_rev,
            "project roster change must advance audience_epoch.membership_rev"
        );

        // 1c. TABLE_CONTACT put and update both change `membership_rev`.
        let contact_id = id("contact-hana");
        let giver = ContactGiver {
            who: ann_p.0,
            is_owner: true,
        };
        let cs1 = ContactScope::give(
            contact_id,
            vec![Sight {
                place: w_a,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
            &giver,
            Moment(25),
        )
        .expect("give contact scope");
        apply(
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_CONTACT, contact_id),
                Name::new("scope.contact_scope"),
                w_a,
                cs1.to_bytes(),
            )),
            "contact-put",
            25,
        );
        let ep_contact1 = audience_epoch(&make_read(&p.grants, &tables, 50), &proj_place);
        assert_ne!(
            ep_contact1.membership_rev, ep_proj.membership_rev,
            "TABLE_CONTACT write must advance audience_epoch.membership_rev"
        );
        let cs2 = cs1
            .narrow(
                vec![Sight {
                    place: proj_place,
                    window: Window::ALWAYS,
                    floor: level::PUBLIC,
                }],
                ann_p.0,
                Moment(30),
            )
            .expect("narrow contact scope");
        apply(
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_CONTACT, contact_id),
                Name::new("scope.contact_scope"),
                w_a,
                cs2.to_bytes(),
            )),
            "contact-update",
            30,
        );
        let ep_contact2 = audience_epoch(&make_read(&p.grants, &tables, 50), &proj_place);
        assert_ne!(
            ep_contact2.membership_rev, ep_contact1.membership_rev,
            "TABLE_CONTACT update must advance audience_epoch.membership_rev"
        );

        // 1d. Role-table Setting edit changes `grant_rev`.
        let mut edited_rt = match default_role_table() {
            Value::Map(m) => m,
            other => panic!("expected role table map, got {other:?}"),
        };
        edited_rt.insert(
            "custom_role".to_string(),
            Value::List(vec![Value::Text(powers::READ.as_str().to_string())]),
        );
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &KEY_ROLE_TABLE,
                core_setting::SettingPlace::Vault,
                Value::Map(edited_rt),
            )
            .expect("edit role table"),
            "edit-role-table",
            35,
        );
        let ep_role = audience_epoch(&make_read(&p.grants, &tables, 50), &proj_place);
        assert_ne!(
            ep_role.grant_rev, ep_contact2.grant_rev,
            "role-table Setting edit must advance audience_epoch.grant_rev"
        );

        // 2. `dispatch_open_point`:
        //    (a) Fresh unpaused agent with valid role table sees private circle label;
        //    (b) Paused agent is denied private circle label (`not_paused`);
        //    (c) Missing/unreadable role table fails closed for non-Owner (NO default_role_table
        //        fallback), while Owner still identifies private labels.
        let registry = OpenPointRegistry::new();
        let secret_label = "PRIVATE_CIRCLE_LABEL_SECRET";
        let raw_memberships = vec![AreaMembershipInput {
            circle_id: id("private-circle"),
            area: proj_place,
            subject: bob_p.0,
            label: secret_label.to_string(),
            visibility: CircleLabelVisibility::Private,
            active: true,
        }];

        let read_fresh = make_read(&p.grants, &tables, 50);
        let (ctx_fresh, _) = dispatch_open_point(
            &read_fresh,
            &registry,
            OpenPoint::Checkin,
            proj_place,
            Some(bob_p.0),
            Some(bot_h),
            false,
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        assert!(
            ctx_fresh
                .memberships
                .iter()
                .any(|m| m.label.as_deref() == Some(secret_label)),
            "unpaused agent with CIRCLE_VISIBILITY+READ sees private label with valid role table"
        );

        let read_paused = make_read(&p.grants, &tables, 100);
        let (ctx_paused, _) = dispatch_open_point(
            &read_paused,
            &registry,
            OpenPoint::Checkin,
            proj_place,
            Some(bob_p.0),
            Some(bot_h),
            false,
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        assert!(
            ctx_paused.memberships.iter().all(|m| m.label.is_none()),
            "paused agent Grant must fail closed in dispatch_open_point"
        );

        // Build tables without `KEY_ROLE_TABLE` so `role_table_in_force` returns `Err`.
        let mut core_no_rt = core_pack::declaration_part();
        core_no_rt.kinds.extend(core_memory::kinds());
        core_no_rt.kinds.extend(core_setting::kinds());
        core_no_rt.kinds.extend(core_project::kinds());
        core_no_rt.kinds.extend(core_grant::kinds());
        for sk in core_scope::kinds() {
            core_no_rt
                .kinds
                .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
        }
        let tables_no_rt = Arc::new(put_together(&core_no_rt, &[]).expect("tables without rt"));
        let read_no_rt = make_read(&p.grants, &tables_no_rt, 50);
        assert!(
            role_table_in_force(&read_no_rt, &ParentChain::alone(proj_place)).is_err(),
            "sanity: role_table_in_force must fail when KEY_ROLE_TABLE is absent"
        );
        let (ctx_no_rt_bot, _) = dispatch_open_point(
            &read_no_rt,
            &registry,
            OpenPoint::Checkin,
            proj_place,
            Some(bob_p.0),
            Some(bot_h),
            false,
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        assert!(
            ctx_no_rt_bot.memberships.iter().all(|m| m.label.is_none()),
            "dispatch_open_point must NOT fall back to default_role_table() on error"
        );
        let (ctx_no_rt_owner, _) = dispatch_open_point(
            &read_no_rt,
            &registry,
            OpenPoint::Checkin,
            proj_place,
            Some(bob_p.0),
            Some(p.holder("ann")),
            false,
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        assert!(
            ctx_no_rt_owner
                .memberships
                .iter()
                .any(|m| m.label.as_deref() == Some(secret_label)),
            "Owner viewer still identifies private labels when not a stranger"
        );
    }

    #[test]
    fn judge_hold_pack_grant_counts_fails_closed_for_absent_uninstalled_or_corrupt_pack() {
        use core_scope::ScopeValueRules;

        let mut core = core_declaration();
        core.keys.extend(core_grant::access::setting_keys());
        let tables = Arc::new(
            put_together(&core, &[notes(), mail()]).expect("pack fail-closed test tables"),
        );
        let verbs = Arc::new(VerbTable::from_rows(
            tables
                .verbs
                .iter()
                .map(|d| {
                    (
                        d.name.clone(),
                        VerbRow {
                            entry: d.what.clone(),
                            owner: d.owner.clone(),
                            body: VerbBody::NotHere,
                        },
                    )
                })
                .collect(),
        ));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann"], &[]);
        let ann_id = p.person("ann").0;
        let w_a = world("a");

        // Pack holders:
        // - `ghost`: never installed, absent from both `read.tables` and `TABLE_CATALOGUE`.
        // - `removed`: installed as active, then removed (`PackState::Removed`), absent from `read.tables`.
        // - `corrupt_absent`: absent from `read.tables`, corrupted undecodable bytes in `TABLE_CATALOGUE`.
        // - `misfiled`: absent from `read.tables`, row keyed under `misfiled` but body names `mail`.
        // - `notes`: present in `read.tables`, corrupted undecodable bytes in `TABLE_CATALOGUE`.
        // - `mail`: present in `read.tables` and active in `TABLE_CATALOGUE` (positive control).
        let ghost_pack = pack_holder(&n("ghost"));
        let removed_pack = pack_holder(&n("removed"));
        let corrupt_absent_pack = pack_holder(&n("corrupt_absent"));
        let misfiled_pack = pack_holder(&n("misfiled"));
        let notes_pack = pack_holder(&n("notes"));
        let mail_pack = pack_holder(&n("mail"));

        p.give(ghost_pack, &[powers::READ], Reach::At(w_a));
        let g_removed_install = p.give(removed_pack, &[powers::READ], Reach::At(w_a));
        p.give(removed_pack, &[powers::READ], Reach::At(w_a));
        p.give(corrupt_absent_pack, &[powers::READ], Reach::At(w_a));
        p.give(misfiled_pack, &[powers::READ], Reach::At(w_a));
        p.give(notes_pack, &[powers::READ], Reach::At(w_a));
        let g_mail = p.give(mail_pack, &[powers::READ], Reach::At(w_a));

        let stamp = Stamp {
            who: ann_id,
            when: Moment(10),
            basis: id("pack-hold-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit");

        // Install active `mail`.
        let mail_decl = mail();
        let (_, mail_batch) =
            core_pack::install(&store.snapshot(), &mail_decl, w_a).expect("install mail");
        apply(
            core_pack::grant_came_with(
                mail_batch,
                &mail_decl.name,
                mail_decl.content_hash(),
                g_mail.0,
            ),
            "install-mail",
        );

        // Install and then remove `removed` pack.
        let removed_decl = Declaration::new(n("removed"), Version::new(1, 0, 0));
        let (_, rem_batch) =
            core_pack::install(&store.snapshot(), &removed_decl, w_a).expect("install removed");
        apply(
            core_pack::grant_came_with(
                rem_batch,
                &removed_decl.name,
                removed_decl.content_hash(),
                g_removed_install.0,
            ),
            "install-removed",
        );
        apply(
            core_pack::remove(&store.snapshot(), &removed_decl.name, w_a).expect("remove pack"),
            "remove-removed",
        );

        // Plant corrupted bytes for `corrupt_absent` and `notes`, plus a misfiled row for `misfiled`.
        let mail_raw = store
            .snapshot()
            .get(&core_pack::catalogue::row_key(&n("mail")))
            .expect("mail catalogue row")
            .body;
        apply(
            Batch::new()
                .put(Draft::new(
                    core_pack::catalogue::row_key(&n("corrupt_absent")),
                    core_pack::catalogue::KIND_CATALOGUE,
                    w_a,
                    vec![0xff, 0x00, 0xde, 0xad, 0xbe, 0xef],
                ))
                .put(Draft::new(
                    core_pack::catalogue::row_key(&n("notes")),
                    core_pack::catalogue::KIND_CATALOGUE,
                    w_a,
                    vec![0x01, 0x02, 0x03],
                ))
                .put(Draft::new(
                    core_pack::catalogue::row_key(&n("misfiled")),
                    core_pack::catalogue::KIND_CATALOGUE,
                    w_a,
                    mail_raw,
                )),
            "plant-corrupt-and-misfiled",
        );

        let snapshot = store.snapshot();
        let mut folded = Folded::empty();
        folded.people = p.people.clone().into();
        folded.grant = p.grants.clone().into();
        folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
        folded.store_seq = snapshot.seq();
        let read = ReadState {
            snapshot,
            folded: Arc::new(folded),
            tables: tables.clone(),
            verbs,
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("this machine"),
            times: at(),
        };
        let rt = role_table_in_force(&read, &ParentChain::alone(w_a)).expect("role table");

        for (label, holder) in [
            ("never-installed absent pack", ghost_pack),
            ("uninstalled/removed pack", removed_pack),
            (
                "corrupt catalogue row absent from tables",
                corrupt_absent_pack,
            ),
            ("misfiled catalogue row absent from tables", misfiled_pack),
            ("corrupt catalogue row present in tables", notes_pack),
        ] {
            let scope = scope_of(&read, &holder, &rt);
            assert!(
                !scope.admits_at_in(Some(&read.snapshot), &w_a, Moment(10), level::PRIVATE),
                "{label} must get ZERO read scope via scope_of"
            );
            assert!(
                !scope_now(&read, &holder, &w_a).expect("scope_now").admits(
                    &w_a,
                    Moment(10),
                    level::PRIVATE
                ),
                "{label} must get ZERO read scope via scope_now"
            );
        }

        // Positive control: active installed pack with matching hash keeps its read scope.
        assert!(
            reader_at(&read, &mail_pack, &w_a)
                .expect("reader_at mail")
                .admits_at_in(Some(&read.snapshot), &w_a, Moment(10), level::PRIVATE),
            "active pack with verified catalogue row must keep read scope"
        );
    }

    #[test]
    fn judge_hold_scope_of_enforces_vault_and_per_place_max_hops_via_production_reader_at() {
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_scope::ScopeValueRules;

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        core.keys
            .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                if decl.name == core_decls::grant::keys::MAX_HOPS {
                    decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                } else {
                    decl
                }
            }));
        let tables = Arc::new(put_together(&core, &[]).expect("max_hops test tables"));
        let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "d1", "d2", "d3", "ord"], &[]);
        let ann_p = p.person("ann");
        let d1 = p.holder("d1");
        let d2 = p.holder("d2");
        let d3 = p.holder("d3");
        let ord = p.holder("ord");

        let w_b = world("b");
        let parent_pid = ProjectId(id("mh-parent"));
        let child_pid = ProjectId(id("mh-child"));
        let parent_place = Place {
            project: Axis::One(parent_pid.0),
            ..w_b
        };
        let child_place = Place {
            project: Axis::One(child_pid.0),
            ..w_b
        };

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("mh-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit");

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let parent_rev = SignedRevision::unsigned(
            Revision {
                project: parent_pid,
                kind: RevisionKind::Birth,
                follows: None,
                seats: Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p],
                    parents: Vec::new(),
                },
                goal: None,
                home_room: id("mh-parent-home"),
                place: parent_place,
                slice: Slice::whole(),
                at: Moment(10),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &parent_rev, &handed)
                .expect("parent proj"),
            "mh-parent",
        );
        let child_rev = SignedRevision::unsigned(
            Revision {
                project: child_pid,
                kind: RevisionKind::Birth,
                follows: None,
                seats: Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p],
                    parents: vec![parent_pid],
                },
                goal: None,
                home_room: id("mh-child-home"),
                place: child_place,
                slice: Slice::whole(),
                at: Moment(11),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &child_rev, &handed)
                .expect("child proj"),
            "mh-child",
        );

        // 0-hop ordinary Grant at `child_place`, 1-hop Delegate `ann -> d1 -> d2` at wider `w_b`,
        // and 1-hop Delegate `ann -> d1 -> d3` directly at `child_place` (whose chain includes
        // `parent_pid`).
        p.give(ord, &[powers::READ], Reach::At(child_place));
        p.give(d1, &[powers::READ, powers::GIVE], Reach::At(w_b));
        p.fold(
            "d1",
            act_kinds::GIVE,
            payload(&Give {
                holder: d2,
                role: None,
                powers: [powers::READ].into_iter().collect(),
                reach: Reach::At(w_b),
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("d1 delegates w_b to d2");
        p.fold(
            "d1",
            act_kinds::GIVE,
            payload(&Give {
                holder: d3,
                role: None,
                powers: [powers::READ].into_iter().collect(),
                reach: Reach::At(child_place),
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("d1 delegates child_place to d3");

        // Deliberately DO NOT call `folded.refresh_role_table(...)`: `folded.grant.policy().max_hops`
        // remains at its default (8), proving production paths enforce live `value_in_force`.
        let make_live_read = || {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = p.people.clone().into();
            folded.grant = p.grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.store_seq = snapshot.seq();
            assert_eq!(
                folded.grant.policy().max_hops,
                core_grant::access::DEFAULT_HOPS as usize,
                "sanity: folded policy stays unrefreshed at DEFAULT_HOPS"
            );
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        };

        // 1. Vault MAX_HOPS = 0: blocks both 1-hop (`d2`) and 2-hop (`d3`) on `reader_at`,
        //    `scope_now`, `role_table_in_force`, and `readers_of`.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(0),
            )
            .expect("vault max_hops = 0"),
            "vault-mh-0",
        );
        let r0 = make_live_read();
        let rt0 = role_table_in_force(&r0, &ParentChain::alone(w_b)).expect("rt0");
        assert!(
            !reader_at(&r0, &d2, &w_b)
                .expect("reader_at d2")
                .admits_at_in(Some(&r0.snapshot), &w_b, Moment(10), level::PRIVATE),
            "Vault max_hops = 0 must deny 1-hop delegate via reader_at"
        );
        assert!(
            !scope_now(&r0, &d2, &w_b).expect("scope_now d2").admits(
                &w_b,
                Moment(10),
                level::PRIVATE
            ),
            "Vault max_hops = 0 must deny 1-hop delegate via scope_now"
        );
        let r0_readers = readers_of(&r0, &[Named::Person(p.person("d2").0)], &rt0, &[]);
        assert!(
            !r0_readers[0].admits_at_in(Some(&r0.snapshot), &w_b, Moment(10), level::PRIVATE),
            "Vault max_hops = 0 must deny 1-hop delegate via readers_of(role_table_in_force)"
        );

        // Also confirm `d3` at `child_place` is denied under Vault MAX_HOPS = 0.
        assert!(
            !reader_at(&r0, &d3, &child_place)
                .expect("reader_at d3")
                .admits_at_in(Some(&r0.snapshot), &child_place, Moment(10), level::PRIVATE),
            "Vault max_hops = 0 must deny child_place delegate via reader_at"
        );

        // 2. Vault MAX_HOPS = 1: admits both 1-hop Delegates (`d2` at `w_b`, `d3` at `child_place`).
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(1),
            )
            .expect("vault max_hops = 1"),
            "vault-mh-1",
        );
        let r1 = make_live_read();
        assert!(
            reader_at(&r1, &d2, &w_b)
                .expect("reader_at d2")
                .admits_at_in(Some(&r1.snapshot), &w_b, Moment(10), level::PRIVATE),
            "Vault max_hops = 1 admits 1-hop delegate d2 at w_b"
        );
        assert!(
            reader_at(&r1, &d3, &child_place)
                .expect("reader_at d3")
                .admits_at_in(Some(&r1.snapshot), &child_place, Moment(10), level::PRIVATE),
            "Vault max_hops = 1 admits 1-hop delegate d3 at child_place"
        );

        // 3. Vault MAX_HOPS = 1 with stricter per-place override `parent_pid MAX_HOPS = 0`:
        //    - `d2` (1-hop at wider `w_b`) keeps sight at `w_b` outside `parent_pid`, while
        //      denied at `parent_place` and at `child_place` via `reader_at`, `scope_now`, and
        //      `role_table_in_force`.
        //    - `d3` (1-hop directly at `child_place`, whose `chain` includes `parent_pid`) is
        //      denied at `child_place` via `reader_at`, `scope_now`, and `audience_and_route`.
        //    - 0-hop ordinary Grant (`ord`) at `child_place` stays admitted.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Project(parent_pid.0),
                Value::Int(0),
            )
            .expect("parent max_hops = 0"),
            "parent-mh-0",
        );
        let r2 = make_live_read();
        assert!(
            reader_at(&r2, &d2, &w_b)
                .expect("reader_at w_b")
                .admits_at_in(Some(&r2.snapshot), &w_b, Moment(10), level::PRIVATE),
            "1-hop d2 stays admitted at w_b outside overridden parent_pid"
        );
        for (place_label, target) in [("parent_place", parent_place), ("child_place", child_place)]
        {
            assert!(
                !reader_at(&r2, &d2, &target)
                    .expect("reader_at d2 target")
                    .admits_at_in(Some(&r2.snapshot), &target, Moment(10), level::PRIVATE),
                "1-hop d2 must be denied at {place_label} under parent_pid max_hops = 0 via reader_at"
            );
            assert!(
                !scope_now(&r2, &d2, &target)
                    .expect("scope_now d2 target")
                    .admits(&target, Moment(10), level::PRIVATE),
                "1-hop d2 must be denied at {place_label} under parent_pid max_hops = 0 via scope_now"
            );
        }
        assert!(
            !reader_at(&r2, &d3, &child_place)
                .expect("reader_at d3 child_place")
                .admits_at_in(Some(&r2.snapshot), &child_place, Moment(10), level::PRIVATE),
            "1-hop d3 at child_place must be denied under parent_pid max_hops = 0 via reader_at"
        );
        assert!(
            !scope_now(&r2, &d3, &child_place)
                .expect("scope_now d3 child_place")
                .admits(&child_place, Moment(10), level::PRIVATE),
            "1-hop d3 at child_place must be denied under parent_pid max_hops = 0 via scope_now"
        );
        let child_chain = parent_chain_of(&r2, &child_place).expect("child chain");
        let rt_child = role_table_in_force(&r2, &child_chain).expect("rt child");
        let mut show_verb = VerbDecl::read(n("notes.show"), n("notes.query"), n("notes.items"));
        show_verb.shows_to = ShownTo::Input {
            people: true,
            contacts: true,
        };
        let aud = audience_and_route(
            &r2,
            &show_verb,
            &InputRead {
                place: child_place,
                audience: vec![
                    Named::Person(p.person("d2").0),
                    Named::Person(p.person("d3").0),
                ],
                money: None,
                args: Vec::new(),
                recipients: Vec::new(),
            },
            &rt_child,
            None,
            &[],
        )
        .expect("audience_and_route at child_place");
        for (label, who) in [("d2", p.person("d2").0), ("d3", p.person("d3").0)] {
            let reader = aud
                .readers
                .iter()
                .find(|r| r.id() == who)
                .expect("delegate reader in audience");
            assert!(
                !reader.admits_at_in(Some(&r2.snapshot), &child_place, Moment(10), level::PRIVATE),
                "audience_and_route must enforce per-place max_hops = 0 for {label}"
            );
        }
        assert!(
            scope_now(&r2, &ord, &child_place)
                .expect("scope_now ord")
                .admits(&child_place, Moment(10), level::PRIVATE),
            "0-hop ordinary Grant at child_place remains admitted when max_hops = 0"
        );
    }

    #[test]
    fn judge_hold_destination_roster_and_audience_epoch_include_enclosing_rooms_and_projects() {
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::{Actor, ActorKind};

        for indexed in [false, true] {
            let mut core = core_declaration();
            core.kinds.extend(core_project::kinds());
            core.kinds.extend(core_grant::kinds());
            for sk in core_scope::kinds() {
                core.kinds
                    .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
            }
            core.keys.extend(core_grant::access::setting_keys());
            let tables = Arc::new(put_together(&core, &[]).expect("enclosing test tables"));
            let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
            let (store, mut write) = Store::open_in_memory();
            write.set_kinds(&tables.kinds).expect("kinds set");
            if indexed {
                write.keep_index(ROOMS_BY_PLACE);
                write.keep_index(THREADS_BY_PLACE);
            }

            let p = People::new(
                &[
                    "ann",
                    "room_m",
                    "proj_m",
                    "world_proj_m",
                    "thread_m",
                    "extra",
                ],
                &["bot"],
            );
            let ann_p = p.person("ann");
            let room_m = p.person("room_m");
            let proj_m = p.person("proj_m");
            let world_proj_m = p.person("world_proj_m");
            let thread_m = p.person("thread_m");
            let extra = p.person("extra");
            let bot_p = p.person("bot");

            let w_a = world("a");
            let enc_proj_id = ProjectId(id("enclosing-proj"));
            let enc_proj_place = Place {
                project: Axis::One(enc_proj_id.0),
                ..w_a
            };
            let sub_in_proj = Place {
                facet: Axis::One(id("sub-facet-in-proj")),
                relationship: Axis::One(id("sub-rel-in-proj")),
                ..enc_proj_place
            };
            let enc_room_place = Place {
                relationship: Axis::One(id("enclosing-room-rel")),
                ..w_a
            };
            let sub_in_room = Place {
                facet: Axis::One(id("sub-facet-in-room")),
                ..enc_room_place
            };
            let enc_thread_place = Place {
                relationship: Axis::One(id("enclosing-thread-rel")),
                ..w_a
            };
            let sub_in_thread = Place {
                facet: Axis::One(id("sub-facet-in-thread")),
                ..enc_thread_place
            };
            let house_place = crate::folded::house_room_place();
            let sub_in_house = Place {
                facet: Axis::One(id("sub-facet-in-house")),
                ..house_place
            };

            let stamp = Stamp {
                who: ann_p.0,
                when: Moment(10),
                basis: id("enc-setup"),
                machine: id("this machine"),
            };
            let mut apply = |b: Batch, tag: &str, when: u64| {
                write
                    .apply(Change::from_batch(
                        b,
                        &Stamp {
                            when: Moment(when),
                            basis: id(tag),
                            ..stamp
                        },
                    ))
                    .expect("apply batch");
            };
            apply(core_setting::first_commit(&tables.keys), "first-commit", 5);

            let ann_actor = Actor {
                who: ann_p.0,
                kind: ActorKind::Human,
            };

            // Enclosing room at `enc_room_place` with `room_m`.
            let enc_room_id = id("enc-room");
            let enc_room = RoomRoster::make(
                enc_room_id,
                enc_room_place,
                RoomRoles::shipped(),
                &ann_actor,
                Moment(10),
            )
            .expect("make enc room")
            .roster
            .add(&ann_actor, room_m.0, History::Full, None, Moment(11))
            .expect("add room_m")
            .roster;

            // House room at `house_place` (implicit house agent `bot_p`).
            let house_room_id = id("enc-house-room");
            let house_room = RoomRoster::make(
                house_room_id,
                house_place,
                RoomRoles::shipped(),
                &ann_actor,
                Moment(10),
            )
            .expect("make house room")
            .roster;

            // Enclosing private thread at `enc_thread_place` with `thread_m`.
            let enc_thread_id = id("enc-thread");
            let enc_thread = PrivateThread::start(
                enc_thread_id,
                enc_room_id,
                enc_thread_place,
                &ann_actor,
                Moment(10),
            )
            .expect("start enc thread")
            .roster
            .add(&ann_actor, thread_m.0, History::Full, Moment(11))
            .expect("add thread_m")
            .roster;

            apply(
                Batch::new()
                    .put(Draft::new(
                        RowKey::by_id(core_scope::TABLE_ROOM, enc_room_id),
                        core_scope::KIND_ROOM_ROSTER,
                        enc_room_place,
                        enc_room.to_bytes(),
                    ))
                    .put(Draft::new(
                        RowKey::by_id(core_scope::TABLE_ROOM, house_room_id),
                        core_scope::KIND_ROOM_ROSTER,
                        house_place,
                        house_room.to_bytes(),
                    ))
                    .put(Draft::new(
                        RowKey::by_id(core_scope::TABLE_THREAD, enc_thread_id),
                        core_scope::KIND_THREAD_AUDIENCE,
                        enc_thread_place,
                        enc_thread.to_bytes(),
                    )),
                "put-enclosing-rosters",
                12,
            );

            // Enclosing project at `enc_proj_place` with `proj_m`, plus a world-level enclosing
            // project covering a child project place.
            let handed = Handed::from_grant(&p.people, &p.grants, false);
            let proj_rev1 = SignedRevision::unsigned(
                Revision {
                    project: enc_proj_id,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: core_project::normalized(&Seats {
                        lead: Some(ann_p),
                        board: vec![ann_p],
                        members: vec![ann_p, proj_m],
                        parents: Vec::new(),
                    }),
                    goal: None,
                    home_room: id("enc-proj-home"),
                    place: enc_proj_place,
                    slice: Slice::whole(),
                    at: Moment(10),
                },
                ann_p,
            );
            let proj_birth_id = proj_rev1.id();
            apply(
                core_project::moves::receive(&store.snapshot(), &proj_rev1, &handed)
                    .expect("enclosing project"),
                "put-enc-proj",
                12,
            );
            let w_p = world("p");
            let world_proj_id = ProjectId(id("enclosing-world-proj"));
            let child_proj_id = ProjectId(id("child-proj-inside-world-proj"));
            let child_proj_place = Place {
                project: Axis::One(child_proj_id.0),
                ..w_p
            };
            let world_proj_rev = SignedRevision::unsigned(
                Revision {
                    project: world_proj_id,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: core_project::normalized(&Seats {
                        lead: Some(ann_p),
                        board: vec![ann_p],
                        members: vec![ann_p, world_proj_m],
                        parents: Vec::new(),
                    }),
                    goal: None,
                    home_room: id("enc-world-proj-home"),
                    place: w_p,
                    slice: Slice::whole(),
                    at: Moment(10),
                },
                ann_p,
            );
            apply(
                core_project::moves::receive(&store.snapshot(), &world_proj_rev, &handed)
                    .expect("world enclosing project"),
                "put-world-enc-proj",
                12,
            );
            let child_proj_rev = SignedRevision::unsigned(
                Revision {
                    project: child_proj_id,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: core_project::normalized(&Seats {
                        lead: Some(ann_p),
                        board: vec![ann_p],
                        members: vec![ann_p],
                        parents: vec![world_proj_id],
                    }),
                    goal: None,
                    home_room: id("child-proj-home"),
                    place: child_proj_place,
                    slice: Slice::whole(),
                    at: Moment(11),
                },
                ann_p,
            );
            apply(
                core_project::moves::receive(&store.snapshot(), &child_proj_rev, &handed)
                    .expect("child project"),
                "put-child-proj",
                13,
            );

            let make_read = || {
                let snapshot = store.snapshot();
                let mut folded = Folded::empty();
                folded.people = p.people.clone().into();
                folded.grant = p.grants.clone().into();
                folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
                folded.store_seq = snapshot.seq();
                ReadState {
                    snapshot,
                    folded: Arc::new(folded),
                    tables: tables.clone(),
                    verbs: verbs.clone(),
                    copy: CopyState {
                        storage: id("copy"),
                        joined: true,
                    },
                    machine: id("this machine"),
                    times: at(),
                }
            };

            let read0 = make_read();

            // 1. Sub-place inside enclosing room includes `room_m`.
            let room_sub_roster = destination_roster_for_read(&read0, &sub_in_room);
            assert!(
                room_sub_roster.member(&room_m.0).is_some(),
                "indexed={indexed}: enclosing room member must appear in sub-place destination_roster"
            );

            // 2. Sub-place inside house room includes implicit house agent `bot_p`.
            let house_sub_roster = destination_roster_for_read(&read0, &sub_in_house);
            assert!(
                house_sub_roster.member(&bot_p.0).is_some(),
                "indexed={indexed}: enclosing house room implicit agent must appear in sub-place roster"
            );

            // 3. Sub-place inside enclosing project includes `proj_m`, and child project inside
            //    world-scoped enclosing project includes `world_proj_m`.
            let proj_sub_roster = destination_roster_for_read(&read0, &sub_in_proj);
            assert!(
                proj_sub_roster.member(&proj_m.0).is_some(),
                "indexed={indexed}: enclosing project member must appear in sub-place destination_roster"
            );
            let child_proj_roster = destination_roster_for_read(&read0, &child_proj_place);
            assert!(
                child_proj_roster.member(&world_proj_m.0).is_some(),
                "indexed={indexed}: enclosing project member must appear in child project destination_roster"
            );

            // 4. Sub-place inside enclosing thread includes `thread_m`.
            let thread_sub_roster = destination_roster_for_read(&read0, &sub_in_thread);
            assert!(
                thread_sub_roster.member(&thread_m.0).is_some(),
                "indexed={indexed}: covering thread member must appear in sub-place destination_roster"
            );

            // 5. `audience_epoch` advances when enclosing room, covering thread, or enclosing
            //    project changes.
            let ep_room0 = audience_epoch(&read0, &sub_in_room);
            let ep_thread0 = audience_epoch(&read0, &sub_in_thread);
            let ep_proj0 = audience_epoch(&read0, &sub_in_proj);

            let enc_room2 = enc_room
                .add(&ann_actor, extra.0, History::Full, None, Moment(20))
                .expect("add extra to enc room")
                .roster;
            apply(
                Batch::new().put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_ROOM, enc_room_id),
                    core_scope::KIND_ROOM_ROSTER,
                    enc_room_place,
                    enc_room2.to_bytes(),
                )),
                "update-enc-room",
                20,
            );
            let ep_room1 = audience_epoch(&make_read(), &sub_in_room);
            assert_ne!(
                ep_room1.membership_rev, ep_room0.membership_rev,
                "indexed={indexed}: enclosing room change must advance sub-place audience_epoch"
            );

            let enc_thread2 = enc_thread
                .add(&ann_actor, extra.0, History::Full, Moment(21))
                .expect("add extra to enc thread")
                .roster;
            apply(
                Batch::new().put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_THREAD, enc_thread_id),
                    core_scope::KIND_THREAD_AUDIENCE,
                    enc_thread_place,
                    enc_thread2.to_bytes(),
                )),
                "update-enc-thread",
                21,
            );
            let ep_thread1 = audience_epoch(&make_read(), &sub_in_thread);
            assert_ne!(
                ep_thread1.membership_rev, ep_thread0.membership_rev,
                "indexed={indexed}: covering thread change must advance sub-place audience_epoch"
            );

            let proj_rev2 = SignedRevision::unsigned(
                Revision {
                    project: enc_proj_id,
                    kind: RevisionKind::Change,
                    follows: Some(proj_birth_id),
                    seats: core_project::normalized(&Seats {
                        lead: Some(ann_p),
                        board: vec![ann_p],
                        members: vec![ann_p, proj_m, extra],
                        parents: Vec::new(),
                    }),
                    goal: None,
                    home_room: id("enc-proj-home"),
                    place: enc_proj_place,
                    slice: Slice::whole(),
                    at: Moment(22),
                },
                ann_p,
            );
            apply(
                core_project::moves::receive(&store.snapshot(), &proj_rev2, &handed)
                    .expect("update enc proj"),
                "update-enc-proj",
                22,
            );
            let ep_proj1 = audience_epoch(&make_read(), &sub_in_proj);
            assert_ne!(
                ep_proj1.membership_rev, ep_proj0.membership_rev,
                "indexed={indexed}: enclosing project change must advance sub-place audience_epoch"
            );
        }
    }

    #[test]
    fn judge_hold_destination_roster_merge_preserves_active_membership_over_ended_window() {
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::{Actor, ActorKind};

        // 1. Direct ended-window merge proof: an ended window `[10, 50)` in an earlier roster
        //    must NEVER hide or drop an active window `[80, ∞)` from a later roster at `Moment(100)`.
        let bob_id = id("merge-bob");
        let ended = Window {
            from: Some(Moment(10)),
            until: Some(Moment(50)),
        };
        let active = Window {
            from: Some(Moment(80)),
            until: None,
        };
        let mut merged_members = vec![Member {
            who: bob_id,
            window: ended,
            role: None,
        }];
        merge_roster_member(
            &mut merged_members,
            Member {
                who: bob_id,
                window: active,
                role: None,
            },
            Some(Moment(100)),
        );
        let probe_roster = Roster {
            of: id("probe-dest"),
            members: merged_members,
        };
        let first = probe_roster.member(&bob_id).expect("bob present");
        assert!(
            first.window.contains(Moment(100)),
            "Roster::member must return the active window ahead of an ended window, got {:?}",
            first.window
        );
        let active_matches: Vec<_> = probe_roster
            .members
            .iter()
            .filter(|m| m.window.contains(Moment(100)))
            .collect();
        assert_eq!(
            active_matches.len(),
            1,
            "active filter must observe bob exactly once"
        );

        // 2. End-to-end proof across thread (inactive at authority=100) + later room/project
        //    (active at authority=100): `destination_roster_for_read`, `audience_and_route`,
        //    `Audience::active_reader_ids`, `audience_epoch`, and `project_audience` all preserve
        //    `bob` as active.
        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        for sk in core_scope::kinds() {
            core.kinds
                .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
        }
        core.keys.extend(core_grant::access::setting_keys());
        let tables = Arc::new(put_together(&core, &[]).expect("window merge test tables"));
        let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let p = People::new(&["ann", "bob", "cy"], &[]);
        let ann_p = p.person("ann");
        let bob_p = p.person("bob");
        let cy_p = p.person("cy");

        let w_a = world("a");
        let proj_id = ProjectId(id("win-proj"));
        let dest_place = Place {
            project: Axis::One(proj_id.0),
            ..w_a
        };

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("win-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);

        let ann_actor = Actor {
            who: ann_p.0,
            kind: ActorKind::Human,
        };

        // Earlier thread at `dest_place`: `bob` and `cy` added with `History::FromNow` at
        // `Moment(200)` -> inactive at `authority = Moment(100)`.
        let room1_id = id("win-room-1");
        let room1 = RoomRoster::make(
            room1_id,
            dest_place,
            RoomRoles::shipped(),
            &ann_actor,
            Moment(10),
        )
        .expect("room1")
        .roster
        .add(&ann_actor, bob_p.0, History::FromNow, None, Moment(200))
        .expect("add bob future room1")
        .roster
        .add(&ann_actor, cy_p.0, History::FromNow, None, Moment(200))
        .expect("add cy future room1")
        .roster;

        let thread_id = id("win-thread");
        let thread = PrivateThread::start(thread_id, room1_id, dest_place, &ann_actor, Moment(10))
            .expect("thread")
            .roster
            .add(&ann_actor, bob_p.0, History::FromNow, Moment(200))
            .expect("add bob future thread")
            .roster
            .add(&ann_actor, cy_p.0, History::FromNow, Moment(200))
            .expect("add cy future thread")
            .roster;

        apply(
            Batch::new()
                .put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_THREAD, thread_id),
                    core_scope::KIND_THREAD_AUDIENCE,
                    dest_place,
                    thread.to_bytes(),
                ))
                .put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_ROOM, room1_id),
                    core_scope::KIND_ROOM_ROSTER,
                    dest_place,
                    room1.to_bytes(),
                )),
            "put-inactive-thread-and-room1",
            15,
        );

        let make_read = || {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = p.people.clone().into();
            folded.grant = p.grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: Times {
                    recording: Moment(100),
                    authority: Moment(100),
                },
            }
        };

        let read_before = make_read();
        let ep_before = audience_epoch(&read_before, &dest_place);
        assert!(
            !destination_roster_for_read(&read_before, &dest_place)
                .member(&bob_p.0)
                .expect("bob in inactive thread")
                .window
                .contains(Moment(100)),
            "sanity: bob starts inactive at authority=100"
        );

        // Later Room 2 adds `bob` with active `History::FromNow` at `Moment(50)`, and Project
        // includes `cy` with `Window::ALWAYS`.
        let room2_id = id("win-room-2");
        let room2 = RoomRoster::make(
            room2_id,
            dest_place,
            RoomRoles::shipped(),
            &ann_actor,
            Moment(10),
        )
        .expect("room2")
        .roster
        .add(&ann_actor, bob_p.0, History::FromNow, None, Moment(50))
        .expect("add bob active room2")
        .roster;
        apply(
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_ROOM, room2_id),
                core_scope::KIND_ROOM_ROSTER,
                dest_place,
                room2.to_bytes(),
            )),
            "put-active-room2",
            20,
        );

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let proj_rev = SignedRevision::unsigned(
            Revision {
                project: proj_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p, cy_p],
                    parents: Vec::new(),
                }),
                goal: None,
                home_room: id("win-proj-home"),
                place: dest_place,
                slice: Slice::whole(),
                at: Moment(10),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &proj_rev, &handed)
                .expect("active project"),
            "put-active-proj",
            21,
        );

        let read_after = make_read();
        let now = read_after.times.authority;
        let roster = destination_roster_for_read(&read_after, &dest_place);
        for (label, who) in [
            ("bob (active in room2)", bob_p.0),
            ("cy (active in project)", cy_p.0),
        ] {
            let m = roster.member(&who).expect("member present");
            assert!(
                m.window.contains(now),
                "{label} must have an active window in destination_roster_for_read, got {:?}",
                m.window
            );
            assert_eq!(
                roster
                    .members
                    .iter()
                    .filter(|entry| entry.who == who && entry.window.contains(now))
                    .count(),
                1,
                "{label} must appear exactly once among active roster members"
            );
        }

        let mut show_verb = VerbDecl::read(n("notes.show"), n("notes.query"), n("notes.items"));
        show_verb.shows_to = ShownTo::Input {
            people: true,
            contacts: true,
        };
        let input = InputRead {
            place: dest_place,
            audience: Vec::new(),
            money: None,
            args: Vec::new(),
            recipients: Vec::new(),
        };
        let chain = parent_chain_of(&read_after, &dest_place).expect("chain");
        let rt = role_table_in_force(&read_after, &chain).expect("role table");
        let audience =
            audience_and_route(&read_after, &show_verb, &input, &rt, None, &[]).expect("audience");
        let active_ids = audience.active_reader_ids(now);
        let named = audience.named(now);
        for (label, who) in [("bob", bob_p.0), ("cy", cy_p.0)] {
            assert!(
                audience.proved_members.contains(&who),
                "{label} must be in audience.proved_members"
            );
            assert!(
                active_ids.contains(&who),
                "{label} must be in Audience::active_reader_ids"
            );
            assert_eq!(
                named.iter().filter(|n| **n == Named::Person(who)).count(),
                1,
                "{label} must appear once in Audience::named"
            );
            assert!(
                audience.readers.iter().any(|r| r.id() == who),
                "{label} must have a Reader in audience.readers"
            );
        }

        let ep_after = audience_epoch(&read_after, &dest_place);
        assert_ne!(
            ep_after.membership_rev, ep_before.membership_rev,
            "activating bob and cy via later room/project rosters must advance audience_epoch"
        );
        let projected = project_audience(
            &read_after,
            &dest_place,
            &[],
            core_scope::disclosure::DisclosureProfile::MeetAllReaders,
        );
        assert!(projected.readers.contains(&bob_p.0));
        assert!(projected.readers.contains(&cy_p.0));
    }

    #[test]
    fn root_project_vault_place_never_supplies_destination_roster_or_epoch() {
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_scope::roles::RoomRoles;
        use core_scope::{Actor, ActorKind};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        for sk in core_scope::kinds() {
            core.kinds
                .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
        }
        core.keys.extend(core_grant::access::setting_keys());
        let tables = Arc::new(put_together(&core, &[]).expect("root project test tables"));
        let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let p = People::new(
            &[
                "owner",
                "guest",
                "root_extra",
                "real_member",
                "real_extra",
                "vault_non_root_member",
            ],
            &[],
        );
        let owner_p = p.person("owner");
        let guest_p = p.person("guest");
        let root_extra = p.person("root_extra");
        let real_member = p.person("real_member");
        let real_extra = p.person("real_extra");
        let vault_non_root_member = p.person("vault_non_root_member");

        let vault_place = core_vault::log::log_place();
        let sub_room_in_vault = Place {
            relationship: Axis::One(id("root-proj-sub-room-rel")),
            ..vault_place
        };
        assert!(
            sub_room_in_vault.is_inside(&vault_place),
            "sub-room must sit inside vault_place()"
        );

        let stamp = Stamp {
            who: owner_p.0,
            when: Moment(10),
            basis: id("root-proj-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);

        // Seed the vault's synthetic root project (PJ-6) at `vault_place()` with Owner seated.
        let (root_id, root_batch) = core_project::moves::first_commit(
            &store.snapshot(),
            owner_p,
            PersonKind::Human,
            vault_place,
            Moment(10),
        )
        .expect("seed vault root project");
        apply(root_batch, "put-root-project", 10);
        assert_eq!(
            core_project::read::root_project(&store.snapshot()),
            Some(root_id),
            "root_key marker must point to the seeded root project"
        );
        assert!(
            core_project::roster(&store.snapshot(), root_id)
                .expect("root project roster")
                .member(&owner_p.0)
                .is_some(),
            "root project itself seats the Owner"
        );

        // Sub-room inside `vault_place()` where only `guest` is seated (no Owner).
        let guest_actor = Actor {
            who: guest_p.0,
            kind: ActorKind::Human,
        };
        let sub_room_id = id("vault-sub-room");
        let sub_room = RoomRoster::make(
            sub_room_id,
            sub_room_in_vault,
            RoomRoles::shipped(),
            &guest_actor,
            Moment(11),
        )
        .expect("make vault sub-room")
        .roster;
        apply(
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_ROOM, sub_room_id),
                core_scope::KIND_ROOM_ROSTER,
                sub_room_in_vault,
                sub_room.to_bytes(),
            )),
            "put-vault-sub-room",
            11,
        );

        // Real non-root project linked at its own place plus an enclosed sub-place.
        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let real_world = world("real-proj-world");
        let real_proj_id = ProjectId(id("real-non-root-project"));
        let real_proj_place = Place {
            project: Axis::One(real_proj_id.0),
            ..real_world
        };
        let real_sub_place = Place {
            facet: Axis::One(id("real-proj-sub-facet")),
            relationship: Axis::One(id("real-proj-sub-rel")),
            ..real_proj_place
        };
        let real_birth = SignedRevision::unsigned(
            Revision {
                project: real_proj_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(real_member),
                    board: vec![real_member],
                    members: vec![real_member],
                    parents: vec![root_id],
                }),
                goal: None,
                home_room: id("real-proj-home"),
                place: real_proj_place,
                slice: Slice::whole(),
                at: Moment(12),
            },
            owner_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &real_birth, &handed)
                .expect("seed real non-root project"),
            "put-real-project",
            12,
        );

        let make_read = || {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = p.people.clone().into();
            folded.grant = p.grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        };

        // 1. Neither `vault_place()` nor a sub-room inside it inherits the Owner from `root_project`,
        //    and untrusted caller audience naming Owner at `vault_place()` cannot manufacture proved
        //    Owner presence.
        let read0 = make_read();
        let vault_roster0 =
            destination_roster_with_people(&read0.snapshot, &vault_place, Some(&p.people));
        assert!(
            vault_roster0.member(&owner_p.0).is_none(),
            "root_project must not inject Owner into destination_roster_with_people at vault_place()"
        );
        assert!(
            vault_roster0.members.is_empty(),
            "vault_place() with only root_project must have no proved destination members"
        );
        let sub_room_roster0 =
            destination_roster_with_people(&read0.snapshot, &sub_room_in_vault, Some(&p.people));
        assert!(
            sub_room_roster0.member(&guest_p.0).is_some(),
            "sub-room inside vault_place() must keep its own room member"
        );
        assert!(
            sub_room_roster0.member(&owner_p.0).is_none(),
            "root_project must not inject Owner into a sub-room inside vault_place()"
        );

        let mut show_verb = VerbDecl::read(n("notes.show"), n("notes.query"), n("notes.items"));
        show_verb.shows_to = ShownTo::Input {
            people: true,
            contacts: true,
        };
        let spoof_input = InputRead {
            place: vault_place,
            audience: vec![Named::Person(owner_p.0), Named::Person(guest_p.0)],
            money: None,
            args: Vec::new(),
            recipients: Vec::new(),
        };
        let vault_chain = parent_chain_of(&read0, &vault_place).expect("vault chain");
        let rt = role_table_in_force(&read0, &vault_chain).expect("role table");
        let spoof_aud =
            audience_and_route(&read0, &show_verb, &spoof_input, &rt, None, &[]).expect("audience");
        assert!(
            !spoof_aud.proved_members.contains(&owner_p.0),
            "untrusted audience at vault_place() must not gain proved Owner presence from root_project"
        );

        // 2. Mutating `root_project`'s seats must not change `audience_epoch` at `vault_place()`
        //    or at the sub-room inside it.
        let ep_vault0 = audience_epoch(&read0, &vault_place);
        let ep_sub_room0 = audience_epoch(&read0, &sub_room_in_vault);

        let mut root_change =
            core_project::moves::draft_change(&store.snapshot(), root_id, Moment(20))
                .expect("draft root_project seat change");
        root_change.seats = core_project::normalized(&Seats {
            lead: None,
            board: vec![owner_p],
            members: vec![owner_p, root_extra],
            parents: Vec::new(),
        });
        let root_change_signed = SignedRevision::unsigned(root_change, owner_p);
        apply(
            core_project::moves::receive(&store.snapshot(), &root_change_signed, &handed)
                .expect("apply root_project seat change"),
            "update-root-project-seats",
            20,
        );
        assert!(
            core_project::roster(&store.snapshot(), root_id)
                .expect("root roster after update")
                .member(&root_extra.0)
                .is_some(),
            "root_project seat mutation must take effect in project state"
        );

        let read1 = make_read();
        // Fail-closed helper without `grants` excludes all `root_project` seats.
        let vault_roster1_no_grants =
            destination_roster_with_people(&read1.snapshot, &vault_place, Some(&p.people));
        assert!(
            vault_roster1_no_grants.member(&owner_p.0).is_none()
                && vault_roster1_no_grants.member(&root_extra.0).is_none(),
            "destination_roster_with_people without grants must fail closed on root_project at vault_place()"
        );
        // Live ReadState roster includes non-Owner `root_extra` from `root_project`, never Owner.
        let vault_roster1 = destination_roster_for_read(&read1, &vault_place);
        assert!(
            vault_roster1.member(&owner_p.0).is_none(),
            "Owner seat on root_project must remain excluded at vault_place()"
        );
        assert!(
            vault_roster1.member(&root_extra.0).is_some(),
            "non-Owner seat on root_project must be included at vault_place()"
        );
        let sub_room_roster1 = destination_roster_for_read(&read1, &sub_room_in_vault);
        assert!(
            sub_room_roster1.member(&owner_p.0).is_none(),
            "Owner seat on root_project must remain excluded in sub-room inside vault_place()"
        );
        assert!(
            sub_room_roster1.member(&root_extra.0).is_some(),
            "non-Owner seat on root_project must be included in sub-room inside vault_place()"
        );
        let ep_vault1 = audience_epoch(&read1, &vault_place);
        let ep_sub_room1 = audience_epoch(&read1, &sub_room_in_vault);
        assert_ne!(
            ep_vault1.membership_rev, ep_vault0.membership_rev,
            "adding non-Owner seat on root_project must advance audience_epoch at vault_place()"
        );
        assert_ne!(
            ep_sub_room1.membership_rev, ep_sub_room0.membership_rev,
            "adding non-Owner seat on root_project must advance audience_epoch at a sub-room inside vault_place()"
        );

        // 3. Real non-root projects still supply destination_roster_with_people and advance
        //    audience_epoch at both their exact linked place and enclosed sub-places.
        let real_exact0 =
            destination_roster_with_people(&read1.snapshot, &real_proj_place, Some(&p.people));
        assert!(
            real_exact0.member(&real_member.0).is_some(),
            "real non-root project member must appear at its exact linked place"
        );
        let real_sub0 =
            destination_roster_with_people(&read1.snapshot, &real_sub_place, Some(&p.people));
        assert!(
            real_sub0.member(&real_member.0).is_some(),
            "real non-root project member must appear at enclosed sub-places"
        );
        let ep_real_exact0 = audience_epoch(&read1, &real_proj_place);
        let ep_real_sub0 = audience_epoch(&read1, &real_sub_place);

        let mut real_change =
            core_project::moves::draft_change(&store.snapshot(), real_proj_id, Moment(25))
                .expect("draft real project change");
        real_change.seats = core_project::normalized(&Seats {
            lead: Some(real_member),
            board: vec![real_member],
            members: vec![real_member, real_extra],
            parents: vec![root_id],
        });
        let real_change_signed = SignedRevision::unsigned(real_change, owner_p);
        apply(
            core_project::moves::receive(&store.snapshot(), &real_change_signed, &handed)
                .expect("apply real project change"),
            "update-real-project-seats",
            25,
        );
        let read2 = make_read();
        assert!(
            destination_roster_with_people(&read2.snapshot, &real_proj_place, Some(&p.people))
                .member(&real_extra.0)
                .is_some(),
            "updated real non-root project member must appear at its exact place"
        );
        assert!(
            destination_roster_with_people(&read2.snapshot, &real_sub_place, Some(&p.people))
                .member(&real_extra.0)
                .is_some(),
            "updated real non-root project member must appear at enclosed sub-places"
        );
        assert_ne!(
            audience_epoch(&read2, &real_proj_place).membership_rev,
            ep_real_exact0.membership_rev,
            "mutating a real non-root project must advance audience_epoch at its exact place"
        );
        assert_ne!(
            audience_epoch(&read2, &real_sub_place).membership_rev,
            ep_real_sub0.membership_rev,
            "mutating a real non-root project must advance audience_epoch at enclosed sub-places"
        );

        // 4. A real non-root project linked at `vault_place()` still contributes its own members
        //    and advances `audience_epoch`, while `root_project`'s Owner remains excluded.
        let vault_non_root_id = ProjectId(id("vault-place-non-root-project"));
        let vault_non_root_birth = SignedRevision::unsigned(
            Revision {
                project: vault_non_root_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(vault_non_root_member),
                    board: vec![vault_non_root_member],
                    members: vec![vault_non_root_member],
                    parents: vec![root_id],
                }),
                goal: None,
                home_room: id("vault-non-root-home"),
                place: vault_place,
                slice: Slice::whole(),
                at: Moment(30),
            },
            owner_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &vault_non_root_birth, &handed)
                .expect("seed non-root project at vault_place()"),
            "put-vault-non-root-project",
            30,
        );
        let read3 = make_read();
        let vault_roster3 = destination_roster_for_read(&read3, &vault_place);
        assert!(
            vault_roster3.member(&vault_non_root_member.0).is_some(),
            "non-root project linked at vault_place() must supply its members at vault_place()"
        );
        assert!(
            vault_roster3.member(&owner_p.0).is_none()
                && vault_roster3.member(&root_extra.0).is_some(),
            "root_project Owner must remain excluded while non-Owner stays included at vault_place()"
        );
        let sub_room_roster3 = destination_roster_for_read(&read3, &sub_room_in_vault);
        assert!(
            sub_room_roster3.member(&guest_p.0).is_some()
                && sub_room_roster3.member(&vault_non_root_member.0).is_some(),
            "sub-room inside vault_place() must include its room member and non-root enclosing project member"
        );
        assert!(
            sub_room_roster3.member(&owner_p.0).is_none()
                && sub_room_roster3.member(&root_extra.0).is_some(),
            "root_project Owner must remain excluded while non-Owner stays included in sub-room inside vault_place()"
        );
        assert_ne!(
            audience_epoch(&read3, &vault_place).membership_rev,
            ep_vault1.membership_rev,
            "adding a non-root project at vault_place() must advance audience_epoch at vault_place()"
        );
        assert_ne!(
            audience_epoch(&read3, &sub_room_in_vault).membership_rev,
            ep_sub_room1.membership_rev,
            "adding an enclosing non-root project at vault_place() must advance audience_epoch at sub-room"
        );
    }

    #[test]
    fn judge_ruling_axis_whole_ancestor_max_hops_excludes_descendants_without_sweeping_siblings() {
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_scope::ScopeValueRules;

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        core.keys
            .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                if decl.name == core_decls::grant::keys::MAX_HOPS {
                    decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                } else {
                    decl
                }
            }));
        let tables = Arc::new(put_together(&core, &[notes()]).expect("ruling axis-whole tables"));
        let verbs = Arc::new(VerbTable::from_rows(
            tables
                .verbs
                .iter()
                .map(|d| {
                    (
                        d.name.clone(),
                        VerbRow {
                            entry: d.what.clone(),
                            owner: d.owner.clone(),
                            body: VerbBody::NotHere,
                        },
                    )
                })
                .collect(),
        ));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "d1", "d_vault", "d_world", "d_root_world"], &[]);
        let ann_p = p.person("ann");
        let d1 = p.holder("d1");
        let d_vault = p.holder("d_vault");
        let d_world = p.holder("d_world");
        let d_root_world = p.holder("d_root_world");

        let w = world("ruling-whole-w");
        let other_w = world("ruling-other-w");
        let vault_place = core_vault::log::log_place();

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("ruling-aw-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);

        // Seed `root_project` at `vault_place()` (project == Axis::Whole).
        let (root_id, root_batch) = core_project::moves::first_commit(
            &store.snapshot(),
            ann_p,
            PersonKind::Human,
            vault_place,
            Moment(10),
        )
        .expect("seed root_project");
        apply(root_batch, "put-root-project", 10);

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let seed_project =
            |snap: &dyn View, pid: ProjectId, place: Place, parents: Vec<ProjectId>, at_m: u64| {
                let rev = SignedRevision::unsigned(
                    Revision {
                        project: pid,
                        kind: RevisionKind::Birth,
                        follows: None,
                        seats: Seats {
                            lead: Some(ann_p),
                            board: vec![ann_p],
                            members: vec![ann_p],
                            parents,
                        },
                        goal: None,
                        home_room: id(&format!("home-{}", pid.0)),
                        place,
                        slice: Slice::whole(),
                        at: Moment(at_m),
                    },
                    ann_p,
                );
                core_project::moves::receive(snap, &rev, &handed).expect("seed project")
            };

        // World-scoped Axis::Whole ancestor project + DAG child + unrelated sibling in `w`.
        let world_proj = ProjectId(id("ruling-world-proj"));
        let world_child = ProjectId(id("ruling-world-child"));
        let world_sibling = ProjectId(id("ruling-world-sibling"));
        let world_proj_axis = Place {
            project: Axis::One(world_proj.0),
            ..w
        };
        let world_child_place = Place {
            project: Axis::One(world_child.0),
            ..w
        };
        let world_sibling_place = Place {
            project: Axis::One(world_sibling.0),
            ..w
        };
        apply(
            seed_project(&store.snapshot(), world_proj, w, Vec::new(), 11),
            "put-world-proj",
            11,
        );
        apply(
            seed_project(
                &store.snapshot(),
                world_child,
                world_child_place,
                vec![world_proj],
                12,
            ),
            "put-world-child",
            12,
        );
        apply(
            seed_project(
                &store.snapshot(),
                world_sibling,
                world_sibling_place,
                Vec::new(),
                13,
            ),
            "put-world-sibling",
            13,
        );

        // DAG child under `root_project` + unrelated sibling in `vault_place()`'s world.
        let root_proj_axis = Place {
            project: Axis::One(root_id.0),
            ..vault_place
        };
        let root_child = ProjectId(id("ruling-root-child"));
        let root_sibling = ProjectId(id("ruling-root-sibling"));
        let root_child_place = Place {
            project: Axis::One(root_child.0),
            ..vault_place
        };
        let root_sibling_place = Place {
            project: Axis::One(root_sibling.0),
            ..vault_place
        };
        apply(
            seed_project(
                &store.snapshot(),
                root_child,
                root_child_place,
                vec![root_id],
                14,
            ),
            "put-root-child",
            14,
        );
        apply(
            seed_project(
                &store.snapshot(),
                root_sibling,
                root_sibling_place,
                Vec::new(),
                15,
            ),
            "put-root-sibling",
            15,
        );

        // Vault MAX_HOPS = 1; stricter MAX_HOPS = 0 on both Axis::Whole ancestors (`world_proj` and `root_id`).
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(1),
            )
            .expect("vault max_hops = 1"),
            "vault-mh-1",
            16,
        );
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Project(world_proj.0),
                Value::Int(0),
            )
            .expect("world_proj max_hops = 0"),
            "world-proj-mh-0",
            17,
        );
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Project(root_id.0),
                Value::Int(0),
            )
            .expect("root_project max_hops = 0"),
            "root-proj-mh-0",
            18,
        );

        // 1-hop Delegate Grants (`ann -> d1 -> {d_vault, d_world, d_root_world}`).
        let read_and_list = [powers::READ, n("notes.list")];
        p.give(
            d1,
            &[powers::READ, n("notes.list"), powers::GIVE],
            Reach::Vault,
        );
        for (to, reach, label) in [
            (d_vault, Reach::Vault, "d_vault"),
            (d_world, Reach::At(w), "d_world"),
            (d_root_world, Reach::At(vault_place), "d_root_world"),
        ] {
            p.fold(
                "d1",
                act_kinds::GIVE,
                payload(&Give {
                    holder: to,
                    role: None,
                    powers: read_and_list.iter().cloned().collect(),
                    reach,
                    kind: GrantKind::Delegate {
                        ends: Moment(10_000),
                    },
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .unwrap_or_else(|e| panic!("delegate to {label}: {e:?}"));
        }

        let snapshot = store.snapshot();
        let mut folded = Folded::empty();
        folded.people = p.people.clone().into();
        folded.grant = p.grants.clone().into();
        folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
        folded.store_seq = snapshot.seq();
        let read = ReadState {
            snapshot,
            folded: Arc::new(folded),
            tables: tables.clone(),
            verbs: verbs.clone(),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("this machine"),
            times: at(),
        };

        let list_decl = read
            .tables
            .verbs
            .declared(&n("notes.list"))
            .expect("notes.list")
            .what
            .decl
            .clone();
        let proved_actor = |name: &str| {
            ProvedActor::Person(Proved {
                person: p.person(name),
                kind: core_people::ProofKind::SignIn,
                strength: core_people::Strength::HostWord,
                owner_grade: false,
            })
        };

        // World-scoped Axis::Whole ancestor (`world_proj`) under both Reach::Vault and Reach::At(w).
        for (label, holder, actor_name) in [
            ("Reach::Vault", d_vault, "d_vault"),
            ("Reach::At(w)", d_world, "d_world"),
        ] {
            for (t_label, target) in [
                ("world_proj link.place", w),
                ("world_proj project-axis", world_proj_axis),
                ("world_child", world_child_place),
            ] {
                assert!(
                    !reader_at(&read, &holder, &target)
                        .expect("reader_at")
                        .admits_at_in(Some(&read.snapshot), &target, Moment(10), level::PRIVATE),
                    "{label}: 1-hop Delegate must be excluded at {t_label} via reader_at"
                );
                assert!(
                    !scope_now(&read, &holder, &target)
                        .expect("scope_now")
                        .admits(&target, Moment(10), level::PRIVATE),
                    "{label}: 1-hop Delegate must be excluded at {t_label} via scope_now"
                );
            }
            assert!(
                reader_at(&read, &holder, &world_sibling_place)
                    .expect("reader_at sibling")
                    .admits_at_in(
                        Some(&read.snapshot),
                        &world_sibling_place,
                        Moment(10),
                        level::PRIVATE,
                    ),
                "{label}: unrelated sibling in same world must remain admitted via reader_at"
            );
            assert!(
                scope_now(&read, &holder, &world_sibling_place)
                    .expect("scope_now sibling")
                    .admits(&world_sibling_place, Moment(10), level::PRIVATE),
                "{label}: unrelated sibling in same world must remain admitted via scope_now"
            );
            let actor = proved_actor(actor_name);
            assert!(
                judge_power(&read, &list_decl, &actor, None, &world_proj_axis).is_err(),
                "{label}: judge_power must deny world_proj_axis under MAX_HOPS=0"
            );
            assert!(
                judge_power(&read, &list_decl, &actor, None, &world_child_place).is_err(),
                "{label}: judge_power must deny world_child under Axis::Whole parent MAX_HOPS=0"
            );
            assert!(
                judge_power(&read, &list_decl, &actor, None, &world_sibling_place).is_ok(),
                "{label}: judge_power must admit unrelated sibling in same world"
            );
        }

        // `root_project` (Axis::Whole at `vault_place()`) under both Reach::Vault and Reach::At(vault_place()).
        for (label, holder, actor_name) in [
            ("Reach::Vault", d_vault, "d_vault"),
            ("Reach::At(vault_place)", d_root_world, "d_root_world"),
        ] {
            for (t_label, target) in [
                ("root_project link.place", vault_place),
                ("root_project project-axis", root_proj_axis),
                ("root_child", root_child_place),
            ] {
                assert!(
                    !reader_at(&read, &holder, &target)
                        .expect("reader_at")
                        .admits_at_in(Some(&read.snapshot), &target, Moment(10), level::PRIVATE),
                    "{label}: 1-hop Delegate must be excluded at {t_label} via reader_at"
                );
                assert!(
                    !scope_now(&read, &holder, &target)
                        .expect("scope_now")
                        .admits(&target, Moment(10), level::PRIVATE),
                    "{label}: 1-hop Delegate must be excluded at {t_label} via scope_now"
                );
            }
            assert!(
                reader_at(&read, &holder, &root_sibling_place)
                    .expect("reader_at root_sibling")
                    .admits_at_in(
                        Some(&read.snapshot),
                        &root_sibling_place,
                        Moment(10),
                        level::PRIVATE,
                    ),
                "{label}: unrelated sibling in default world must remain admitted via reader_at"
            );
            assert!(
                scope_now(&read, &holder, &root_sibling_place)
                    .expect("scope_now root_sibling")
                    .admits(&root_sibling_place, Moment(10), level::PRIVATE),
                "{label}: unrelated sibling in default world must remain admitted via scope_now"
            );
            let actor = proved_actor(actor_name);
            assert!(
                judge_power(&read, &list_decl, &actor, None, &root_proj_axis).is_err(),
                "{label}: judge_power must deny root_proj_axis under MAX_HOPS=0"
            );
            assert!(
                judge_power(&read, &list_decl, &actor, None, &root_child_place).is_err(),
                "{label}: judge_power must deny root_child under root_project MAX_HOPS=0"
            );
            assert!(
                judge_power(&read, &list_decl, &actor, None, &root_sibling_place).is_ok(),
                "{label}: judge_power must admit unrelated root_sibling"
            );
        }

        // Unrelated other world remains admitted under Reach::Vault.
        assert!(
            reader_at(&read, &d_vault, &other_w)
                .expect("reader_at other_w")
                .admits_at_in(Some(&read.snapshot), &other_w, Moment(10), level::PRIVATE),
            "Reach::Vault 1-hop Delegate must stay admitted in unrelated worlds"
        );
    }

    #[test]
    fn judge_ruling_facet_narrowed_project_link_max_hops_blocks_other_facets_of_same_project() {
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_scope::ScopeValueRules;

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        core.keys
            .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                if decl.name == core_decls::grant::keys::MAX_HOPS {
                    decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                } else {
                    decl
                }
            }));
        let tables = Arc::new(put_together(&core, &[]).expect("facet-narrowed tables"));
        let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "d1", "d_vault", "d_world"], &[]);
        let ann_p = p.person("ann");
        let d1 = p.holder("d1");
        let d_vault = p.holder("d_vault");
        let d_world = p.holder("d_world");

        let w = world("ruling-facet-w");
        let f1 = id("facet-one");
        let f2 = id("facet-two");
        let r2 = id("rel-two");

        let pid = ProjectId(id("ruling-facet-proj"));
        let child_pid = ProjectId(id("ruling-facet-child"));
        let sib_pid = ProjectId(id("ruling-facet-sib"));

        let pid_f1 = Place {
            facet: Axis::One(f1),
            project: Axis::One(pid.0),
            ..w
        };
        let pid_f2 = Place {
            facet: Axis::One(f2),
            project: Axis::One(pid.0),
            ..w
        };
        let pid_r2 = Place {
            relationship: Axis::One(r2),
            project: Axis::One(pid.0),
            ..w
        };
        let child_f1 = Place {
            facet: Axis::One(f1),
            project: Axis::One(child_pid.0),
            ..w
        };
        let child_f2 = Place {
            facet: Axis::One(f2),
            project: Axis::One(child_pid.0),
            ..w
        };
        let sib_f2 = Place {
            facet: Axis::One(f2),
            project: Axis::One(sib_pid.0),
            ..w
        };

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("ruling-facet-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        for (proj, place, parents, when, tag) in [
            (pid, pid_f1, Vec::new(), 10, "put-pid"),
            (child_pid, child_f1, vec![pid], 11, "put-child"),
            (sib_pid, sib_f2, Vec::new(), 12, "put-sib"),
        ] {
            let rev = SignedRevision::unsigned(
                Revision {
                    project: proj,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: Seats {
                        lead: Some(ann_p),
                        board: vec![ann_p],
                        members: vec![ann_p],
                        parents,
                    },
                    goal: None,
                    home_room: id(&format!("home-{tag}")),
                    place,
                    slice: Slice::whole(),
                    at: Moment(when),
                },
                ann_p,
            );
            apply(
                core_project::moves::receive(&store.snapshot(), &rev, &handed).expect("seed"),
                tag,
                when,
            );
        }

        // Vault MAX_HOPS = 1; stricter MAX_HOPS = 0 on `pid` (whose `link.place` is narrowed to `f1`).
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(1),
            )
            .expect("vault mh=1"),
            "vault-mh-1",
            15,
        );
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Project(pid.0),
                Value::Int(0),
            )
            .expect("pid mh=0"),
            "pid-mh-0",
            16,
        );

        p.give(d1, &[powers::READ, powers::GIVE], Reach::Vault);
        for (to, reach, label) in [
            (d_vault, Reach::Vault, "d_vault"),
            (d_world, Reach::At(w), "d_world"),
        ] {
            p.fold(
                "d1",
                act_kinds::GIVE,
                payload(&Give {
                    holder: to,
                    role: None,
                    powers: [powers::READ].into_iter().collect(),
                    reach,
                    kind: GrantKind::Delegate {
                        ends: Moment(10_000),
                    },
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .unwrap_or_else(|e| panic!("delegate {label}: {e:?}"));
        }

        let snapshot = store.snapshot();
        let mut folded = Folded::empty();
        folded.people = p.people.clone().into();
        folded.grant = p.grants.clone().into();
        folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
        folded.store_seq = snapshot.seq();
        let read = ReadState {
            snapshot,
            folded: Arc::new(folded),
            tables,
            verbs,
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("this machine"),
            times: at(),
        };

        for (label, holder) in [("Reach::Vault", d_vault), ("Reach::At(w)", d_world)] {
            for (t_label, target) in [
                ("pid facet f1 (link.place)", pid_f1),
                ("pid facet f2 (other facet)", pid_f2),
                ("pid rel r2 (other relationship)", pid_r2),
                ("child_pid facet f1", child_f1),
                ("child_pid facet f2 (other facet)", child_f2),
            ] {
                assert!(
                    !reader_at(&read, &holder, &target)
                        .expect("reader_at")
                        .admits_at_in(Some(&read.snapshot), &target, Moment(10), level::PRIVATE),
                    "{label}: 1-hop Delegate must be excluded at {t_label} via reader_at"
                );
                assert!(
                    !scope_now(&read, &holder, &target)
                        .expect("scope_now")
                        .admits(&target, Moment(10), level::PRIVATE),
                    "{label}: 1-hop Delegate must be excluded at {t_label} via scope_now"
                );
            }
            assert!(
                reader_at(&read, &holder, &sib_f2)
                    .expect("reader_at sib")
                    .admits_at_in(Some(&read.snapshot), &sib_f2, Moment(10), level::PRIVATE),
                "{label}: unrelated sibling project at facet f2 must remain admitted"
            );
            assert!(
                reader_at(&read, &holder, &w)
                    .expect("reader_at w")
                    .admits_at_in(Some(&read.snapshot), &w, Moment(10), level::PRIVATE),
                "{label}: non-project place at w outside pid must remain admitted"
            );
        }
    }

    #[test]
    fn judge_ruling_fallback_pack_on_the_way_and_powers_at_enforce_max_hops() {
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};

        let mut core = core_declaration();
        core.act_powers = vec![core_pack_api::ActPowerDecl::shut(
            core_pack::verbs::ACCEPT_UPGRADE,
            core_decls::setting::Loss::SecretLeaving,
        )];
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        core.keys
            .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                if decl.name == core_decls::grant::keys::MAX_HOPS {
                    decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                } else {
                    decl
                }
            }));
        let notes_decl = notes();
        let mut mail_decl = mail();
        mail_decl.body = core_pack_api::BodyForm::Compiled;
        mail_decl
            .verbs
            .push(VerbDecl::read(n("mail.send"), n("mail.req"), n("mail.res")));
        let tables = Arc::new(
            put_together(&core, &[notes_decl.clone(), mail_decl.clone()])
                .expect("ruling paths tables"),
        );
        let verbs = Arc::new(VerbTable::from_rows(
            tables
                .verbs
                .iter()
                .map(|d| {
                    (
                        d.name.clone(),
                        VerbRow {
                            entry: d.what.clone(),
                            owner: d.owner.clone(),
                            body: VerbBody::NotHere,
                        },
                    )
                })
                .collect(),
        ));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "d1", "d2", "bea"], &[]);
        let ann_p = p.person("ann");
        let ann_h = p.holder("ann");
        let d1 = p.holder("d1");
        let d2 = p.holder("d2");
        let bea_h = p.holder("bea");
        let notes_pack = pack_holder(&n("notes"));
        let mail_pack = pack_holder(&n("mail"));
        let helper_pack = pack_holder(&n("helper"));

        let w = world("ruling-paths-w");
        let proj_id = ProjectId(id("ruling-paths-proj"));
        let proj_place = Place {
            project: Axis::One(proj_id.0),
            ..w
        };

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("ruling-paths-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let proj_rev = SignedRevision::unsigned(
            Revision {
                project: proj_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: Seats {
                    lead: Some(ann_p),
                    board: vec![ann_p],
                    members: vec![ann_p],
                    parents: Vec::new(),
                },
                goal: None,
                home_room: id("ruling-paths-home"),
                place: proj_place,
                slice: Slice::whole(),
                at: Moment(10),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &proj_rev, &handed).expect("seed proj"),
            "put-proj",
            10,
        );

        let accept_power = core_pack::verbs::ACCEPT_UPGRADE;
        let notes_read = n("notes.list");
        let mail_send = n("mail.send");

        // Make `bea` an Owner-by-role (so on a non-owner-grade key, `PowersAt::gives` routes
        // through `non_owner_ordinary_allowed` for declared act-power verb `pack.accept_upgrade`).
        p.fold(
            "ann",
            act_kinds::GIVE,
            payload(&Give {
                holder: bea_h,
                role: Some(core_decls::grant::roles::OWNER),
                powers: BTreeSet::new(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("give bea Owner role");

        // Seed `d1` with 0-hop ordinary Grants so `d1` can issue 1-hop Delegate Grants.
        p.give(
            d1,
            &[
                powers::READ,
                notes_read.clone(),
                mail_send.clone(),
                accept_power.clone(),
                powers::GIVE,
            ],
            Reach::Vault,
        );

        // 1) `notes_pack`: 0-hop Grant bound to a stale content hash (will not count!) + 1-hop
        //    Delegate fallback Grant that DOES count for `notes`'s active hash.
        let g_notes_stale = p.give(notes_pack, &[notes_read.clone()], Reach::Vault);
        p.fold(
            "d1",
            act_kinds::GIVE,
            payload(&Give {
                holder: notes_pack,
                role: None,
                powers: [notes_read.clone()].into_iter().collect(),
                reach: Reach::Vault,
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("delegate notes_pack");

        // Install active `notes` with `g_notes_stale` bound to a stale hash so `packs_grants_count`
        // must fall back to the 1-hop Delegate Grant!
        let (_, notes_batch) = core_pack::install_given(&store.snapshot(), &notes_decl, false, w)
            .expect("install notes");
        apply(
            core_pack::grant_came_with(
                notes_batch,
                &notes_decl.name,
                core_pack_api::ContentHash([0xaa; 32]),
                g_notes_stale.0,
            ),
            "install-notes-stale-hash",
            12,
        );

        // Install active `mail` with a valid 0-hop Grant (filler for fill tests).
        let g_mail = p.give(mail_pack, &[mail_send.clone()], Reach::Vault);
        let (_, mail_batch) = core_pack::install_given(&store.snapshot(), &mail_decl, false, w)
            .expect("install mail");
        apply(
            core_pack::grant_came_with(
                mail_batch,
                &mail_decl.name,
                mail_decl.content_hash(),
                g_mail.0,
            ),
            "install-mail",
            13,
        );

        // 2) `d2`: 1-hop Delegate holder for `notes.read` (`judge_on_the_way`, `PowersAt::gives`,
        //    `judge_power`, `evaluate_effective_access_without_implicit_privilege`).
        p.fold(
            "d1",
            act_kinds::GIVE,
            payload(&Give {
                holder: d2,
                role: None,
                powers: [notes_read.clone(), powers::READ].into_iter().collect(),
                reach: Reach::Vault,
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("delegate d2");

        // 3) `helper_pack`: pack on the way whose ONLY standing Grant is a 1-hop Delegate Grant
        //    (`packs_on_the_way_reach`).
        p.fold(
            "d1",
            act_kinds::GIVE,
            payload(&Give {
                holder: helper_pack,
                role: None,
                powers: [notes_read.clone()].into_iter().collect(),
                reach: Reach::Vault,
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("delegate helper_pack");

        // 4) `bea`: 1-hop Delegate Grant for `accept_power` (`non_owner_ordinary_allowed`).
        p.fold(
            "d1",
            act_kinds::GIVE,
            payload(&Give {
                holder: bea_h,
                role: None,
                powers: [accept_power].into_iter().collect(),
                reach: Reach::Vault,
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("delegate accept_power to bea");

        let make_read = || {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = p.people.clone().into();
            folded.grant = p.grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.rooted = true;
            folded.store_seq = snapshot.seq();
            assert_eq!(
                folded.grant.policy().max_hops,
                core_grant::access::DEFAULT_HOPS as usize,
                "sanity: folded policy remains unrefreshed at DEFAULT_HOPS"
            );
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        };

        let list_decl = tables
            .verbs
            .declared(&n("notes.list"))
            .expect("notes.list")
            .what
            .decl
            .clone();
        let mail_send_decl = tables
            .verbs
            .declared(&n("mail.send"))
            .expect("mail.send")
            .what
            .decl
            .clone();
        let accept_decl = tables
            .verbs
            .declared(&core_pack::verbs::ACCEPT_UPGRADE)
            .expect("pack.accept_upgrade")
            .what
            .decl
            .clone();

        let notes_pack_actor = ProvedActor::Pack(n("notes"));
        let d2_actor = ProvedActor::Person(Proved {
            person: p.person("d2"),
            kind: core_people::ProofKind::SignIn,
            strength: core_people::Strength::HostWord,
            owner_grade: false,
        });
        let bea_non_owner_grade = ProvedActor::Person(Proved {
            person: p.person("bea"),
            kind: core_people::ProofKind::SignIn,
            strength: core_people::Strength::HostWord,
            owner_grade: false,
        });
        let way_d2 = crate::types::OnTheWay {
            asked: vec![d2],
            power: notes_read.clone(),
            reach: Reach::At(proj_place),
        };
        let fill_actor_d2 = ProvedActor::Carried {
            outer: CallId(id("outer-d2")),
            first: d2,
            chain: vec![d2, mail_pack],
            owner_grade: false,
            sign_in_alone: false,
        };
        let way_owner = crate::types::OnTheWay {
            asked: vec![ann_h],
            power: notes_read.clone(),
            reach: Reach::At(proj_place),
        };
        let fill_actor_pack_on_way = ProvedActor::Carried {
            outer: CallId(id("outer-pack-on-way")),
            first: ann_h,
            chain: vec![ann_h, helper_pack, mail_pack],
            owner_grade: true,
            sign_in_alone: false,
        };

        let make_judged = |read: &ReadState,
                           verb: &VerbDecl,
                           owner: Name,
                           actor: ProvedActor,
                           power: Power,
                           place: Place| Judged {
            call: CallId(id("ruling-judge-again")),
            verb: verb.clone(),
            owner,
            for_whom: actor.holder(),
            actor,
            input: InputRead {
                place,
                audience: Vec::new(),
                money: None,
                args: Vec::new(),
                recipients: Vec::new(),
            },
            power,
            settings: SettingsInForce::new(),
            readers: Vec::new(),
            audience: Audience {
                destination: nobody_at(&place),
                contacts: Vec::new(),
                readers: Vec::new(),
                route: None,
                proved_members: BTreeSet::new(),
            },
            wait: Waits::Go(GoBasis::Read),
            money: Money::None,
            times: read.times,
            seq: read.snapshot.seq(),
        };

        // Helper checking every path at `place` expects `admit`.
        let assert_all_paths = |read: &ReadState, place: Place, admit: bool, stage: &str| {
            let way_d2_at = crate::types::OnTheWay {
                reach: Reach::At(place),
                ..way_d2.clone()
            };
            let way_owner_at = crate::types::OnTheWay {
                reach: Reach::At(place),
                ..way_owner.clone()
            };
            // A. `packs_grants_count` fallback to 1-hop Delegate Grant.
            assert_eq!(
                judge_power(read, &list_decl, &notes_pack_actor, None, &place).is_ok(),
                admit,
                "{stage}: packs_grants_count fallback must match expected={admit}"
            );
            // B. `judge_on_the_way` (initial judgement via `judge_fill_power`).
            assert_eq!(
                judge_fill_power(
                    read,
                    &mail_send_decl,
                    mail_pack,
                    &way_d2_at,
                    &fill_actor_d2,
                    None,
                    &place,
                )
                .is_ok(),
                admit,
                "{stage}: judge_on_the_way via judge_fill_power must match expected={admit}"
            );
            // C. `packs_on_the_way_reach` (initial judgement via `judge_fill_power`).
            assert_eq!(
                judge_fill_power(
                    read,
                    &mail_send_decl,
                    mail_pack,
                    &way_owner_at,
                    &fill_actor_pack_on_way,
                    None,
                    &place,
                )
                .is_ok(),
                admit,
                "{stage}: packs_on_the_way_reach via judge_fill_power must match expected={admit}"
            );
            // D. `PowersAt::gives` matches `judge_power`.
            let jp = judge_power(read, &list_decl, &d2_actor, None, &place).is_ok();
            let pa = powers_at(read, &d2_actor, &place).gives(&list_decl);
            assert_eq!(
                jp, admit,
                "{stage}: judge_power for d2 must match expected={admit}"
            );
            assert_eq!(
                pa, jp,
                "{stage}: PowersAt::gives must match judge_power for d2"
            );
            // E. `non_owner_ordinary_allowed` (Owner-by-role on non-owner-grade key with 1-hop
            //    Delegate act power Grant on `pack.accept_upgrade`).
            assert_eq!(
                powers_at(read, &bea_non_owner_grade, &place).gives(&accept_decl),
                admit,
                "{stage}: non_owner_ordinary_allowed via PowersAt::gives must match expected={admit}"
            );
            // F. `evaluate_effective_access_without_implicit_privilege` enforces max_hops too.
            let chain = parent_chain_of(read, &place).expect("chain");
            let rt = role_table_in_force(read, &chain).expect("rt");
            let eff = evaluate_effective_access_without_implicit_privilege(
                read,
                &d2,
                &place,
                &rt,
                std::slice::from_ref(&notes_read),
                BTreeSet::new(),
                &core_scope::audience::AccessContextSignals {
                    transport_identity: "ruling-test".to_string(),
                    transport_claims_resident: false,
                    place,
                    consent_present: false,
                    labeled_visitor: false,
                },
            );
            assert_eq!(
                eff.granted_powers.contains(&notes_read),
                admit,
                "{stage}: evaluate_effective_access_without_implicit_privilege must match expected={admit}"
            );
        };

        // Stage 1: Vault MAX_HOPS = 1 -> all 1-hop paths admitted at both `w` and `proj_place`.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(1),
            )
            .expect("vault mh=1"),
            "vault-mh-1",
            20,
        );
        let r_vault1 = make_read();
        assert!(
            r_vault1
                .folded
                .act_power_descriptor(&r_vault1.tables, &core_pack::verbs::ACCEPT_UPGRADE)
                .is_some(),
            "sanity: pack.accept_upgrade act power descriptor must be active so PowersAt::gives routes via non_owner_ordinary_allowed"
        );
        assert_all_paths(&r_vault1, w, true, "Vault MAX_HOPS=1 at w");
        assert_all_paths(
            &r_vault1,
            proj_place,
            true,
            "Vault MAX_HOPS=1 at proj_place",
        );

        // Capture live `Judged` fill calls while Vault MAX_HOPS = 1 so we can also prove commit-time
        // `judge_again` enforces newly tightened Vault and per-project `MAX_HOPS = 0`!
        let p_pack_fallback =
            judge_power(&r_vault1, &list_decl, &notes_pack_actor, None, &proj_place)
                .expect("pack fallback power at mh=1");
        let j_pack_fallback = make_judged(
            &r_vault1,
            &list_decl,
            n("notes"),
            notes_pack_actor.clone(),
            p_pack_fallback,
            proj_place,
        );
        let p_on_the_way = judge_fill_power(
            &r_vault1,
            &mail_send_decl,
            mail_pack,
            &way_d2,
            &fill_actor_d2,
            None,
            &proj_place,
        )
        .expect("on_the_way fill power at mh=1");
        let j_on_the_way = make_judged(
            &r_vault1,
            &mail_send_decl,
            n("mail"),
            fill_actor_d2.clone(),
            p_on_the_way,
            proj_place,
        );
        let p_pack_on_way = judge_fill_power(
            &r_vault1,
            &mail_send_decl,
            mail_pack,
            &way_owner,
            &fill_actor_pack_on_way,
            None,
            &proj_place,
        )
        .expect("packs_on_the_way fill power at mh=1");
        let j_pack_on_way = make_judged(
            &r_vault1,
            &mail_send_decl,
            n("mail"),
            fill_actor_pack_on_way.clone(),
            p_pack_on_way,
            proj_place,
        );
        assert!(judge_again(&r_vault1, &j_pack_fallback).is_ok());
        assert!(judge_again(&r_vault1, &j_on_the_way).is_ok());
        assert!(judge_again(&r_vault1, &j_pack_on_way).is_ok());

        // Stage 2: Per-project override `proj_id MAX_HOPS = 0` while Vault MAX_HOPS = 1:
        //          `w` stays admitted; `proj_place` is denied across every path + commit-time `judge_again`!
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Project(proj_id.0),
                Value::Int(0),
            )
            .expect("proj mh=0"),
            "proj-mh-0",
            25,
        );
        let r_proj0 = make_read();
        assert_all_paths(
            &r_proj0,
            w,
            true,
            "per-project MAX_HOPS=0 outside proj at w",
        );
        assert_all_paths(
            &r_proj0,
            proj_place,
            false,
            "per-project MAX_HOPS=0 at proj_place",
        );
        assert!(
            judge_again(&r_proj0, &j_pack_fallback).is_err(),
            "judge_again must deny packs_grants_count fallback under per-project MAX_HOPS=0"
        );
        assert!(
            judge_again(&r_proj0, &j_on_the_way).is_err(),
            "judge_again must deny judge_on_the_way under per-project MAX_HOPS=0"
        );
        assert!(
            judge_again(&r_proj0, &j_pack_on_way).is_err(),
            "judge_again must deny packs_on_the_way_reach under per-project MAX_HOPS=0"
        );

        // Stage 3: Vault MAX_HOPS = 0 denies every path at `w` as well as `proj_place`.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(0),
            )
            .expect("vault mh=0"),
            "vault-mh-0",
            30,
        );
        let r_vault0 = make_read();
        assert_all_paths(&r_vault0, w, false, "Vault MAX_HOPS=0 at w");
        assert_all_paths(
            &r_vault0,
            proj_place,
            false,
            "Vault MAX_HOPS=0 at proj_place",
        );
        assert!(
            judge_again(&r_vault0, &j_pack_fallback).is_err(),
            "judge_again must deny packs_grants_count fallback under Vault MAX_HOPS=0"
        );
        assert!(
            judge_again(&r_vault0, &j_on_the_way).is_err(),
            "judge_again must deny judge_on_the_way under Vault MAX_HOPS=0"
        );
        assert!(
            judge_again(&r_vault0, &j_pack_on_way).is_err(),
            "judge_again must deny packs_on_the_way_reach under Vault MAX_HOPS=0"
        );
    }

    #[test]
    fn judge_ruling_root_project_non_owner_included_in_subplace_roster_meet_all_and_epoch() {
        use core_project::{Handed, Seats, SignedRevision};
        use core_scope::audience::Shown;
        use core_scope::disclosure::DisclosureProfile;
        use core_scope::roles::RoomRoles;
        use core_scope::{Actor, ActorKind};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        for sk in core_scope::kinds() {
            core.kinds
                .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
        }
        core.keys.extend(core_grant::access::setting_keys());
        core.keys.push(
            KeyDecl::new(
                core_scope::KEY_DISCLOSURE_PROFILE,
                Value::Text("meet_all_readers".into()),
                Value::Text("meet_all_readers".into()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        let tables = Arc::new(put_together(&core, &[]).expect("root non-owner tables"));
        let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["owner", "bob", "bob2", "guest"], &[]);
        let owner_p = p.person("owner");
        let bob_p = p.person("bob");
        let bob2_p = p.person("bob2");
        let guest_p = p.person("guest");

        let vault_place = core_vault::log::log_place();
        let room_place = Place {
            relationship: Axis::One(id("ruling-root-sub-room-rel")),
            ..vault_place
        };
        let other_world = world("ruling-root-other-world");
        assert!(room_place.is_inside(&vault_place));

        // Give `guest` read access to BOTH `vault_place` and `other_world`.
        // `bob` has NO Grant for `other_world` — only his PJ-6 `root_project` sight at `vault_place()`.
        p.give(p.holder("guest"), &[powers::READ], Reach::At(vault_place));
        p.give(p.holder("guest"), &[powers::READ], Reach::At(other_world));

        let stamp = Stamp {
            who: owner_p.0,
            when: Moment(10),
            basis: id("ruling-root-non-owner-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);

        let (root_id, root_batch) = core_project::moves::first_commit(
            &store.snapshot(),
            owner_p,
            PersonKind::Human,
            vault_place,
            Moment(10),
        )
        .expect("seed root_project");
        apply(root_batch, "put-root-project", 10);

        // Nested sub-room inside `vault_place()` seating only `guest`.
        let guest_actor = Actor {
            who: guest_p.0,
            kind: ActorKind::Human,
        };
        let room_id = id("ruling-root-sub-room");
        let room = RoomRoster::make(
            room_id,
            room_place,
            RoomRoles::shipped(),
            &guest_actor,
            Moment(11),
        )
        .expect("make sub-room")
        .roster;
        apply(
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_ROOM, room_id),
                core_scope::KIND_ROOM_ROSTER,
                room_place,
                room.to_bytes(),
            )),
            "put-sub-room",
            11,
        );

        let make_read = |people: &PeoplePart, grants: &GrantPart| {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = people.clone().into();
            folded.grant = grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        };

        let r0 = make_read(&p.people, &p.grants);
        let ep_vault0 = audience_epoch(&r0, &vault_place);
        let ep_room0 = audience_epoch(&r0, &room_place);

        // Seat non-Owner `bob` alongside Owner `owner` on `root_project`.
        {
            let handed = Handed::from_grant(&p.people, &p.grants, false);
            let mut seat_bob =
                core_project::moves::draft_change(&store.snapshot(), root_id, Moment(15))
                    .expect("draft add bob");
            seat_bob.seats = core_project::normalized(&Seats {
                lead: None,
                board: vec![owner_p],
                members: vec![owner_p, bob_p],
                parents: Vec::new(),
            });
            apply(
                core_project::moves::receive(
                    &store.snapshot(),
                    &SignedRevision::unsigned(seat_bob, owner_p),
                    &handed,
                )
                .expect("seat bob on root_project"),
                "seat-bob",
                15,
            );
        }

        let r1 = make_read(&p.people, &p.grants);
        let ep_vault1 = audience_epoch(&r1, &vault_place);
        let ep_room1 = audience_epoch(&r1, &room_place);
        assert_ne!(
            ep_vault1.membership_rev, ep_vault0.membership_rev,
            "adding non-Owner bob to root_project must advance audience_epoch at vault_place()"
        );
        assert_ne!(
            ep_room1.membership_rev, ep_room0.membership_rev,
            "adding non-Owner bob to root_project must advance audience_epoch at sub-room"
        );

        let mut show_verb = VerbDecl::read(n("notes.show"), n("notes.query"), n("notes.items"));
        show_verb.shows_to = ShownTo::Input {
            people: true,
            contacts: true,
        };
        for (label, place) in [("vault_place", vault_place), ("room_place", room_place)] {
            let roster = destination_roster_for_read(&r1, &place);
            assert!(
                roster.member(&bob_p.0).is_some(),
                "{label}: destination_roster_for_read must include non-Owner bob from root_project"
            );
            assert!(
                roster.member(&owner_p.0).is_none(),
                "{label}: destination_roster_for_read must NEVER include Owner from root_project"
            );
            let chain = parent_chain_of(&r1, &place).expect("chain");
            let rt = role_table_in_force(&r1, &chain).expect("rt");
            let aud = audience_and_route(
                &r1,
                &show_verb,
                &InputRead {
                    place,
                    audience: Vec::new(),
                    money: None,
                    args: Vec::new(),
                    recipients: Vec::new(),
                },
                &rt,
                None,
                &[],
            )
            .expect("audience_and_route");
            assert!(
                aud.proved_members.contains(&bob_p.0),
                "{label}: audience_and_route proved_members must include bob"
            );
            assert!(
                !aud.proved_members.contains(&owner_p.0),
                "{label}: audience_and_route proved_members must NEVER include Owner from root_project"
            );
            assert!(
                aud.readers.iter().any(|r| r.id() == bob_p.0)
                    && !aud.readers.iter().any(|r| r.id() == owner_p.0),
                "{label}: audience_and_route readers must include bob and exclude Owner"
            );

            // Fail-closed guardrail: when either `people` or `grants` is `None`, never leak Owner
            // (or any unverified root_project seat).
            for (g_label, ppl_opt, gr_opt) in [
                ("people=None, grants=Some", None, Some(&p.grants)),
                ("people=Some, grants=None", Some(&p.people), None),
                ("people=None, grants=None", None, None),
            ] {
                let fail_closed = destination_roster_with_people_at(
                    &r1.snapshot,
                    &place,
                    ppl_opt,
                    gr_opt,
                    Some(r1.times.authority),
                );
                assert!(
                    fail_closed.member(&owner_p.0).is_none()
                        && fail_closed.member(&bob_p.0).is_none(),
                    "{label} ({g_label}): destination_roster_with_people_at must fail closed on root_project"
                );
            }
        }

        // Under MeetAllReaders at `room_place`: a row in `other_world` (outside bob's scope) is
        // withheld because bob is in the destination roster, while a row inside `vault_place()`
        // (within bob's PJ-6 root_project sight AND guest's sight) is admitted!
        let room_chain = parent_chain_of(&r1, &room_place).expect("room chain");
        let rt_room = role_table_in_force(&r1, &room_chain).expect("room rt");
        let proj_room = project_audience(&r1, &room_place, &[], DisclosureProfile::MeetAllReaders);
        let outside_bob_row = Shown {
            row: id("outside-bob-row"),
            place: other_world,
            written: Moment(20),
            level: level::PRIVATE,
        };
        let inside_bob_row = Shown {
            row: id("inside-bob-row"),
            place: room_place,
            written: Moment(20),
            level: level::PRIVATE,
        };
        let err = revalidate_projected_audience(
            &r1,
            &proj_room,
            &room_place,
            &[],
            &rt_room,
            &[],
            &[outside_bob_row],
        )
        .expect_err("MeetAllReaders at room_place must withhold row outside bob's scope");
        assert_eq!(err.word, core_scope::words::AUDIENCE_WIDER);
        revalidate_projected_audience(
            &r1,
            &proj_room,
            &room_place,
            &[],
            &rt_room,
            &[],
            &[inside_bob_row],
        )
        .expect("MeetAllReaders at room_place admits row inside both guest's and bob's PJ-6 scope");

        // Changing bob's Standing to Out advances audience_epoch and removes bob from rosters.
        p.people.put_out(&bob_p);
        let r_bob_out = make_read(&p.people, &p.grants);
        assert!(
            destination_roster_for_read(&r_bob_out, &room_place)
                .member(&bob_p.0)
                .is_none(),
            "Standing::Out bob must be excluded from room_place roster"
        );
        assert_ne!(
            audience_epoch(&r_bob_out, &vault_place).membership_rev,
            ep_vault1.membership_rev,
            "putting seated root_project non-Owner Out must advance audience_epoch at vault_place()"
        );
        assert_ne!(
            audience_epoch(&r_bob_out, &room_place).membership_rev,
            ep_room1.membership_rev,
            "putting seated root_project non-Owner Out must advance audience_epoch at room_place"
        );

        // Seat non-Owner `bob2`, then promote `bob2` to Owner role -> must advance epoch & drop `bob2`.
        {
            let handed = Handed::from_grant(&p.people, &p.grants, false);
            let mut seat_bob2 =
                core_project::moves::draft_change(&store.snapshot(), root_id, Moment(25))
                    .expect("draft seat bob2");
            seat_bob2.seats = core_project::normalized(&Seats {
                lead: None,
                board: vec![owner_p],
                members: vec![owner_p, bob2_p],
                parents: Vec::new(),
            });
            apply(
                core_project::moves::receive(
                    &store.snapshot(),
                    &SignedRevision::unsigned(seat_bob2, owner_p),
                    &handed,
                )
                .expect("seat bob2"),
                "seat-bob2",
                25,
            );
        }
        let r_bob2 = make_read(&p.people, &p.grants);
        let ep_vault_bob2 = audience_epoch(&r_bob2, &vault_place);
        let ep_room_bob2 = audience_epoch(&r_bob2, &room_place);
        assert!(
            destination_roster_for_read(&r_bob2, &room_place)
                .member(&bob2_p.0)
                .is_some(),
            "non-Owner bob2 seated on root_project must appear in room_place roster"
        );

        // Remove bob2 from root_project -> advances audience_epoch; then re-seat and promote to Owner.
        {
            let handed = Handed::from_grant(&p.people, &p.grants, false);
            let mut remove_bob2 =
                core_project::moves::draft_change(&store.snapshot(), root_id, Moment(30))
                    .expect("draft remove bob2");
            remove_bob2.seats = core_project::normalized(&Seats {
                lead: None,
                board: vec![owner_p],
                members: vec![owner_p],
                parents: Vec::new(),
            });
            apply(
                core_project::moves::receive(
                    &store.snapshot(),
                    &SignedRevision::unsigned(remove_bob2, owner_p),
                    &handed,
                )
                .expect("remove bob2"),
                "remove-bob2",
                30,
            );
        }
        let r_removed = make_read(&p.people, &p.grants);
        assert_ne!(
            audience_epoch(&r_removed, &vault_place).membership_rev,
            ep_vault_bob2.membership_rev,
            "removing bob2 from root_project must advance audience_epoch at vault_place()"
        );
        assert_ne!(
            audience_epoch(&r_removed, &room_place).membership_rev,
            ep_room_bob2.membership_rev,
            "removing bob2 from root_project must advance audience_epoch at room_place"
        );

        // Re-seat bob2, then promote bob2 to Owner role -> must advance epoch & exclude bob2!
        {
            let handed = Handed::from_grant(&p.people, &p.grants, false);
            let mut reseat_bob2 =
                core_project::moves::draft_change(&store.snapshot(), root_id, Moment(35))
                    .expect("draft reseat bob2");
            reseat_bob2.seats = core_project::normalized(&Seats {
                lead: None,
                board: vec![owner_p],
                members: vec![owner_p, bob2_p],
                parents: Vec::new(),
            });
            apply(
                core_project::moves::receive(
                    &store.snapshot(),
                    &SignedRevision::unsigned(reseat_bob2, owner_p),
                    &handed,
                )
                .expect("reseat bob2"),
                "reseat-bob2",
                35,
            );
        }
        let r_reseated = make_read(&p.people, &p.grants);
        let ep_vault_pre_promote = audience_epoch(&r_reseated, &vault_place);
        let ep_room_pre_promote = audience_epoch(&r_reseated, &room_place);

        p.fold(
            "owner",
            act_kinds::GIVE,
            payload(&Give {
                holder: p.holder("bob2"),
                role: Some(core_decls::grant::roles::OWNER),
                powers: BTreeSet::new(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("promote bob2 to Owner");
        let r_promoted = make_read(&p.people, &p.grants);
        assert!(
            destination_roster_for_read(&r_promoted, &vault_place)
                .member(&bob2_p.0)
                .is_none()
                && destination_roster_for_read(&r_promoted, &room_place)
                    .member(&bob2_p.0)
                    .is_none(),
            "promoting seated bob2 to Owner must exclude bob2 from root_project destination rosters"
        );
        assert_ne!(
            audience_epoch(&r_promoted, &vault_place).membership_rev,
            ep_vault_pre_promote.membership_rev,
            "promoting seated root_project member to Owner must advance membership_rev at vault_place()"
        );
        assert_ne!(
            audience_epoch(&r_promoted, &room_place).membership_rev,
            ep_room_pre_promote.membership_rev,
            "promoting seated root_project member to Owner must advance membership_rev at room_place"
        );
    }

    #[test]
    fn judge_ruling_root_project_owner_never_satisfies_owner_present_tier_b_at_vault_or_subroom() {
        use core_project::{Handed, Seats, SignedRevision};
        use core_scope::audience::Shown;
        use core_scope::disclosure::{DisclosureProfile, Tier};
        use core_scope::roles::RoomRoles;
        use core_scope::{Actor, ActorKind};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        for sk in core_scope::kinds() {
            core.kinds
                .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
        }
        core.keys.extend(core_grant::access::setting_keys());
        core.keys.push(
            KeyDecl::new(
                core_scope::KEY_DISCLOSURE_PROFILE,
                Value::Text("meet_all_readers".into()),
                Value::Text("meet_all_readers".into()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        let tables = Arc::new(put_together(&core, &[]).expect("owner tier-b tables"));
        let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["owner", "owner2", "guest", "bob"], &[]);
        let owner_p = p.person("owner");
        let owner2_p = p.person("owner2");
        let guest_p = p.person("guest");
        let bob_p = p.person("bob");

        // Give `owner2` the Owner role up front so later mutations touch ONLY `root_project`'s seats.
        p.fold(
            "owner",
            act_kinds::GIVE,
            payload(&Give {
                holder: p.holder("owner2"),
                role: Some(core_decls::grant::roles::OWNER),
                powers: BTreeSet::new(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("give owner2 Owner role");

        let vault_place = core_vault::log::log_place();
        let room_place = Place {
            relationship: Axis::One(id("ruling-tierb-sub-room-rel")),
            ..vault_place
        };
        let owner_private_world = world("ruling-tierb-owner-private");

        let stamp = Stamp {
            who: owner_p.0,
            when: Moment(10),
            basis: id("ruling-tierb-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_scope::KEY_DISCLOSURE_PROFILE,
                core_setting::SettingPlace::Vault,
                Value::Text("owner_present_tier_b".into()),
            )
            .expect("set owner_present_tier_b"),
            "set-profile-tier-b",
            6,
        );

        let (root_id, root_batch) = core_project::moves::first_commit(
            &store.snapshot(),
            owner_p,
            PersonKind::Human,
            vault_place,
            Moment(10),
        )
        .expect("seed root_project");
        apply(root_batch, "put-root-project", 10);

        // Sub-room inside `vault_place()` seating ONLY `guest` (no Owner).
        let guest_actor = Actor {
            who: guest_p.0,
            kind: ActorKind::Human,
        };
        let room_id = id("ruling-tierb-sub-room");
        let room = RoomRoster::make(
            room_id,
            room_place,
            RoomRoles::shipped(),
            &guest_actor,
            Moment(11),
        )
        .expect("make sub-room")
        .roster;
        apply(
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_ROOM, room_id),
                core_scope::KIND_ROOM_ROSTER,
                room_place,
                room.to_bytes(),
            )),
            "put-sub-room",
            11,
        );

        let make_read = || {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = p.people.clone().into();
            folded.grant = p.grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        };

        let mut show_verb = VerbDecl::read(n("notes.show"), n("notes.query"), n("notes.items"));
        show_verb.shows_to = ShownTo::Input {
            people: true,
            contacts: true,
        };
        let owner_private_row = Shown {
            row: id("owner-private-tierb-row"),
            place: owner_private_world,
            written: Moment(20),
            level: level::PRIVATE,
        };

        let assert_no_owner_presence = |read: &ReadState, stage: &str| {
            for (label, place) in [("vault_place", vault_place), ("room_place", room_place)] {
                let roster = destination_roster_for_read(read, &place);
                assert!(
                    roster.member(&owner_p.0).is_none() && roster.member(&owner2_p.0).is_none(),
                    "{stage} ({label}): root_project must never inject Owners into destination_roster_for_read"
                );
                let chain = parent_chain_of(read, &place).expect("chain");
                let rt = role_table_in_force(read, &chain).expect("rt");
                let aud = audience_and_route(
                    read,
                    &show_verb,
                    &InputRead {
                        place,
                        audience: vec![
                            Named::Person(owner_p.0),
                            Named::Person(owner2_p.0),
                            Named::Person(guest_p.0),
                        ],
                        money: None,
                        args: Vec::new(),
                        recipients: Vec::new(),
                    },
                    &rt,
                    None,
                    &[],
                )
                .expect("audience_and_route");
                assert!(
                    !aud.proved_members.contains(&owner_p.0)
                        && !aud.proved_members.contains(&owner2_p.0),
                    "{stage} ({label}): untrusted audience + root_project must never manufacture proved Owner presence"
                );
                // Under OwnerPresentTierB, delivering a Tier B row outside non-Owner readers'
                // scope must be refused at both `vault_place()` and `room_place` because no proved
                // Owner is present! When `vault_place()` has no proved non-Owner seated yet, pass
                // an external contact reader so the audience is non-empty; once a non-Owner (`bob`)
                // is seated on `root_project` (or at `room_place` where `guest` is seated), empty
                // contacts already carries a proved non-Owner reader.
                let fallback_contact = id("ruling-tierb-external-contact");
                let contacts: &[Id] = if roster.members.is_empty() {
                    std::slice::from_ref(&fallback_contact)
                } else {
                    &[]
                };
                let proj =
                    project_audience(read, &place, contacts, DisclosureProfile::OwnerPresentTierB);
                let res = revalidate_projected_audience_with_clamp(
                    read,
                    &proj,
                    &place,
                    contacts,
                    &rt,
                    &[],
                    &[owner_private_row],
                    None,
                    Tier::B,
                );
                assert!(
                    res.is_err(),
                    "{stage} ({label}): OwnerPresentTierB must refuse Tier B row when Owner is only seated on root_project"
                );
            }
        };

        let r0 = make_read();
        let ep_vault0 = audience_epoch(&r0, &vault_place);
        let ep_room0 = audience_epoch(&r0, &room_place);
        assert_no_owner_presence(&r0, "initial root_project with owner");

        // Mutate Owner-only seats on `root_project` (add `owner2`): must NOT inject Owner presence
        // and must NOT alter `audience_epoch` at either `vault_place()` or `room_place`!
        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let mut add_owner2 =
            core_project::moves::draft_change(&store.snapshot(), root_id, Moment(20))
                .expect("draft add owner2");
        add_owner2.seats = core_project::normalized(&Seats {
            lead: Some(owner2_p),
            board: vec![owner_p, owner2_p],
            members: vec![owner_p, owner2_p],
            parents: Vec::new(),
        });
        apply(
            core_project::moves::receive(
                &store.snapshot(),
                &SignedRevision::unsigned(add_owner2, owner_p),
                &handed,
            )
            .expect("seat owner2 on root_project"),
            "seat-owner2",
            20,
        );
        let r1 = make_read();
        assert_no_owner_presence(&r1, "after seating second Owner on root_project");
        assert_eq!(
            audience_epoch(&r1, &vault_place),
            ep_vault0,
            "mutating Owner-only seats on root_project must not alter audience_epoch at vault_place()"
        );
        assert_eq!(
            audience_epoch(&r1, &room_place),
            ep_room0,
            "mutating Owner-only seats on root_project must not alter audience_epoch at room_place"
        );

        // Even with a non-Owner (`bob`) also seated on `root_project`, removing `owner2` (an
        // Owner-only mutation) must not perturb `audience_epoch` or inject Owner presence!
        let mut add_bob = core_project::moves::draft_change(&store.snapshot(), root_id, Moment(25))
            .expect("draft add bob");
        add_bob.seats = core_project::normalized(&Seats {
            lead: Some(owner2_p),
            board: vec![owner_p, owner2_p],
            members: vec![owner_p, owner2_p, bob_p],
            parents: Vec::new(),
        });
        apply(
            core_project::moves::receive(
                &store.snapshot(),
                &SignedRevision::unsigned(add_bob, owner_p),
                &handed,
            )
            .expect("seat bob alongside owners"),
            "seat-bob-with-owners",
            25,
        );
        let r_with_bob = make_read();
        let ep_vault_bob = audience_epoch(&r_with_bob, &vault_place);
        let ep_room_bob = audience_epoch(&r_with_bob, &room_place);
        assert_no_owner_presence(&r_with_bob, "with non-Owner bob + Owners on root_project");

        let mut drop_owner2 =
            core_project::moves::draft_change(&store.snapshot(), root_id, Moment(30))
                .expect("draft drop owner2");
        drop_owner2.seats = core_project::normalized(&Seats {
            lead: None,
            board: vec![owner_p],
            members: vec![owner_p, bob_p],
            parents: Vec::new(),
        });
        apply(
            core_project::moves::receive(
                &store.snapshot(),
                &SignedRevision::unsigned(drop_owner2, owner_p),
                &handed,
            )
            .expect("drop owner2 from root_project"),
            "drop-owner2",
            30,
        );
        let r_drop_owner2 = make_read();
        assert_no_owner_presence(
            &r_drop_owner2,
            "after removing owner2 while bob stays seated",
        );
        assert_eq!(
            audience_epoch(&r_drop_owner2, &vault_place),
            ep_vault_bob,
            "removing Owner-only seat on root_project must not alter audience_epoch at vault_place()"
        );
        assert_eq!(
            audience_epoch(&r_drop_owner2, &room_place),
            ep_room_bob,
            "removing Owner-only seat on root_project must not alter audience_epoch at room_place"
        );
    }

    #[test]
    fn readers_of_and_audience_epoch_resolve_active_pack_members_and_reject_inactive_or_departed() {
        use core_grant::{Change as GrantChange, ChangeSet, Circle, CircleRef, Membership};
        use core_pack_api::BodyForm;
        use core_scope::disclosure::{DisclosureProfile, Tier};
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::{Actor, ActorKind};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        for sk in core_scope::kinds() {
            core.kinds
                .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
        }
        core.keys.extend(core_grant::access::setting_keys());
        let tables =
            Arc::new(put_together(&core, &[notes(), mail()]).expect("pack member test tables"));
        let verbs = Arc::new(VerbTable::from_rows(
            tables
                .verbs
                .iter()
                .map(|d| {
                    (
                        d.name.clone(),
                        VerbRow {
                            entry: d.what.clone(),
                            owner: d.owner.clone(),
                            body: VerbBody::NotHere,
                        },
                    )
                })
                .collect(),
        ));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "bob", "cy"], &[]);
        let ann_p = p.person("ann");
        let bob_p = p.person("bob");
        let cy_p = p.person("cy");
        let owner_grant = p
            .grants
            .standing_of(&p.holder("ann"))
            .into_iter()
            .find(|g| g.role == Some(core_grant::roles::OWNER))
            .expect("ann owner grant")
            .id;

        let w_a = world("pack-member-world-a");
        let w_b = world("pack-member-world-b");
        let room_place = Place {
            facet: Axis::One(id("pack-member-room-facet")),
            ..w_a
        };
        let thread_place = Place {
            facet: Axis::One(id("pack-member-thread-facet")),
            ..w_a
        };
        let unknown_id = id("unknown-nonexistent-roster-member");

        let mail_pack = pack_holder(&n("mail"));
        let extra_active_pack = pack_holder(&n("extra_active"));
        let notes_pack = pack_holder(&n("notes"));
        let cand_only_pack = pack_holder(&n("cand_only"));
        let removed_pack = pack_holder(&n("removed_pack"));
        let corrupt_absent_pack = pack_holder(&n("corrupt_absent"));
        let misfiled_pack = pack_holder(&n("misfiled_pack"));

        p.give(p.holder("bob"), &[powers::READ], Reach::At(w_a));
        p.give(p.holder("cy"), &[powers::READ], Reach::Vault);
        p.people.put_out(&cy_p);

        let g_mail = p.give(mail_pack, &[powers::READ], Reach::At(w_a));
        let g_extra = p.give(extra_active_pack, &[powers::READ], Reach::At(w_a));
        let g_notes = p.give(notes_pack, &[powers::READ], Reach::At(w_a));
        let g_cand = p.give(cand_only_pack, &[powers::READ], Reach::At(w_a));
        let g_removed = p.give(removed_pack, &[powers::READ], Reach::At(w_a));
        p.give(corrupt_absent_pack, &[powers::READ], Reach::At(w_a));
        p.give(misfiled_pack, &[powers::READ], Reach::At(w_a));

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("pack-member-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str, when: u64| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        when: Moment(when),
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit", 5);

        // Active pack present in `read.tables`.
        let mail_decl = mail();
        let (_, mail_batch) =
            core_pack::install(&store.snapshot(), &mail_decl, w_a).expect("install mail active");
        apply(
            core_pack::grant_came_with(
                mail_batch,
                &mail_decl.name,
                mail_decl.content_hash(),
                g_mail.0,
            ),
            "install-mail-active",
            6,
        );

        // Active pack absent from `read.tables` (catalogue fallback path).
        let extra_decl = Declaration::new(n("extra_active"), Version::new(1, 0, 0));
        let (_, extra_batch) =
            core_pack::install(&store.snapshot(), &extra_decl, w_a).expect("install extra_active");
        apply(
            core_pack::grant_came_with(
                extra_batch,
                &extra_decl.name,
                extra_decl.content_hash(),
                g_extra.0,
            ),
            "install-extra-active",
            7,
        );

        // Candidate pack present in `read.tables`.
        let notes_decl = notes();
        let (_, notes_batch) = core_pack::install(&store.snapshot(), &notes_decl, w_a)
            .expect("install notes candidate");
        apply(
            core_pack::grant_came_with(
                notes_batch,
                &notes_decl.name,
                notes_decl.content_hash(),
                g_notes.0,
            ),
            "install-notes-cand",
            8,
        );

        // Candidate pack only in `TABLE_CATALOGUE`.
        let mut cand_decl = Declaration::new(n("cand_only"), Version::new(1, 0, 0));
        cand_decl.body = BodyForm::Compiled;
        let (_, cand_batch) = core_pack::install(&store.snapshot(), &cand_decl, w_a)
            .expect("install cand_only candidate");
        apply(
            core_pack::grant_came_with(
                cand_batch,
                &cand_decl.name,
                cand_decl.content_hash(),
                g_cand.0,
            ),
            "install-cand-only",
            9,
        );

        // Removed pack (`Active` then `remove` -> `PackState::Removed`).
        let removed_decl = Declaration::new(n("removed_pack"), Version::new(1, 0, 0));
        let (_, rem_batch) = core_pack::install(&store.snapshot(), &removed_decl, w_a)
            .expect("install removed_pack");
        apply(
            core_pack::grant_came_with(
                rem_batch,
                &removed_decl.name,
                removed_decl.content_hash(),
                g_removed.0,
            ),
            "install-removed-pack",
            10,
        );
        apply(
            core_pack::remove(&store.snapshot(), &removed_decl.name, w_a)
                .expect("remove removed_pack"),
            "remove-removed-pack",
            11,
        );

        // Corrupt-absent and misfiled catalogue rows.
        let mail_raw = store
            .snapshot()
            .get(&core_pack::catalogue::row_key(&n("mail")))
            .expect("mail catalogue row")
            .body;
        apply(
            Batch::new()
                .put(Draft::new(
                    core_pack::catalogue::row_key(&n("corrupt_absent")),
                    core_pack::catalogue::KIND_CATALOGUE,
                    w_a,
                    vec![0xff, 0x00, 0xde, 0xad],
                ))
                .put(Draft::new(
                    core_pack::catalogue::row_key(&n("misfiled_pack")),
                    core_pack::catalogue::KIND_CATALOGUE,
                    w_a,
                    mail_raw,
                )),
            "plant-corrupt-and-misfiled",
            12,
        );

        let ann_actor = Actor {
            who: ann_p.0,
            kind: ActorKind::Human,
        };
        let room_id = id("pack-member-room");
        let mut room = RoomRoster::make(
            room_id,
            room_place,
            RoomRoles::shipped(),
            &ann_actor,
            Moment(15),
        )
        .expect("make room")
        .roster;
        for (idx, member_id) in [
            mail_pack.id,
            extra_active_pack.id,
            bob_p.0,
            cy_p.0,
            unknown_id,
            notes_pack.id,
            cand_only_pack.id,
            removed_pack.id,
            corrupt_absent_pack.id,
            misfiled_pack.id,
        ]
        .into_iter()
        .enumerate()
        {
            room = room
                .add(
                    &ann_actor,
                    member_id,
                    History::Full,
                    None,
                    Moment(16 + idx as u64),
                )
                .expect("add room member")
                .roster;
        }
        let thread_id = id("pack-member-thread");
        let thread = PrivateThread::start(thread_id, room_id, thread_place, &ann_actor, Moment(30))
            .expect("start private thread")
            .roster
            .add(&ann_actor, bob_p.0, History::Full, Moment(31))
            .expect("add bob to thread")
            .roster
            .add(&ann_actor, mail_pack.id, History::Full, Moment(32))
            .expect("add mail pack to thread")
            .roster;
        apply(
            Batch::new()
                .put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_ROOM, room_id),
                    core_scope::KIND_ROOM_ROSTER,
                    room_place,
                    room.to_bytes(),
                ))
                .put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_THREAD, thread_id),
                    core_scope::KIND_THREAD_AUDIENCE,
                    thread_place,
                    thread.to_bytes(),
                )),
            "put-room-and-thread",
            35,
        );

        let people_snapshot = p.people.clone();
        let make_read = |grants: &GrantPart| {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = people_snapshot.clone().into();
            folded.grant = grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.refresh_role_table(&snapshot, &tables.keys);
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        };

        let r0 = make_read(&p.grants);
        let rt0 = r0.folded.role_value();

        // `destination_holder` resolves active packs to `HolderKind::Pack` and every person
        // (including departed `Out`), unknown ID, or inactive/corrupt pack to `HolderKind::Person`.
        assert_eq!(destination_holder(&r0, mail_pack.id), mail_pack);
        assert_eq!(
            destination_holder(&r0, extra_active_pack.id),
            extra_active_pack
        );
        assert_eq!(destination_holder(&r0, bob_p.0), Holder::person(bob_p));
        assert_eq!(destination_holder(&r0, cy_p.0), Holder::person(cy_p));
        assert_eq!(
            destination_holder(&r0, unknown_id),
            Holder::person(PersonId(unknown_id))
        );
        for (label, inactive_id) in [
            ("notes candidate", notes_pack.id),
            ("cand_only candidate", cand_only_pack.id),
            ("removed_pack", removed_pack.id),
            ("corrupt_absent", corrupt_absent_pack.id),
            ("misfiled_pack", misfiled_pack.id),
        ] {
            assert_eq!(
                destination_holder(&r0, inactive_id),
                Holder::person(PersonId(inactive_id)),
                "{label} must never resolve as an active Pack holder"
            );
        }

        // (a) Active packs resolve via `readers_of` to their granted non-empty `ScopeValue`
        // (never Owner `Reader::Everything`), while (b) departed `cy`, `unknown_id`, and
        // candidate/removed/corrupt/misfiled packs in the same roster resolve to `ScopeValue::nothing`.
        let roster_named = vec![
            Named::Person(mail_pack.id),
            Named::Person(extra_active_pack.id),
            Named::Person(bob_p.0),
            Named::Person(cy_p.0),
            Named::Person(unknown_id),
            Named::Person(notes_pack.id),
            Named::Person(cand_only_pack.id),
            Named::Person(removed_pack.id),
            Named::Person(corrupt_absent_pack.id),
            Named::Person(misfiled_pack.id),
        ];
        let resolved = readers_of(&r0, &roster_named, rt0, &[]);
        for (idx, label) in [(0, "mail active"), (1, "extra_active catalogue fallback")] {
            assert!(
                !matches!(resolved[idx], Reader::Everything { .. }),
                "{label} must never obtain Owner Reader::Everything"
            );
            assert!(
                resolved[idx].admits_at_in(Some(&r0.snapshot), &w_a, Moment(20), level::PRIVATE),
                "{label} must resolve to its granted w_a sight via readers_of"
            );
            assert!(
                !resolved[idx].admits_at_in(Some(&r0.snapshot), &w_b, Moment(20), level::PRIVATE),
                "{label} must not see ungranted world w_b"
            );
        }
        assert!(resolved[2].admits_at_in(Some(&r0.snapshot), &w_a, Moment(20), level::PRIVATE));
        for (idx, label, who) in [
            (3, "departed Out person cy", cy_p.0),
            (4, "unknown ID", unknown_id),
            (5, "notes Candidate pack", notes_pack.id),
            (6, "cand_only Candidate pack", cand_only_pack.id),
            (7, "removed_pack Removed pack", removed_pack.id),
            (8, "corrupt_absent pack", corrupt_absent_pack.id),
            (9, "misfiled_pack", misfiled_pack.id),
        ] {
            assert_eq!(
                resolved[idx],
                Reader::Value(ScopeValue::nothing(who, r0.times.authority)),
                "{label} in roster must resolve to ScopeValue::nothing"
            );
        }

        // End-to-end private-thread projection & revalidation with active pack `mail` under
        // `MeetAllReaders`: succeeds while `mail` is `Active`, fails closed after `switch_off`.
        let thread_proj =
            project_audience(&r0, &thread_place, &[], DisclosureProfile::MeetAllReaders);
        let thread_shown = Shown {
            row: id("thread-shown-row"),
            place: thread_place,
            written: Moment(40),
            level: level::PRIVATE,
        };
        let (_, verdict_active) = revalidate_projected_audience_with_clamp(
            &r0,
            &thread_proj,
            &thread_place,
            &[],
            rt0,
            &[],
            &[thread_shown],
            None,
            Tier::B,
        )
        .expect("active pack member in private thread must pass MeetAllReaders revalidation");
        assert!(verdict_active.admitted);

        // `audience_epoch` advances on Active -> Off (even with zero circles) and Off -> Active
        // (no ABA reuse of the pre-suspension epoch).
        let ep_room_active_1 = audience_epoch(&r0, &room_place);
        let ep_thread_active_1 = audience_epoch(&r0, &thread_place);

        apply(
            core_pack::switch_off(&store.snapshot(), &n("mail"), w_a).expect("switch off mail"),
            "switch-off-mail",
            45,
        );
        let r_off = make_read(&p.grants);
        let ep_room_off = audience_epoch(&r_off, &room_place);
        let ep_thread_off = audience_epoch(&r_off, &thread_place);
        assert_ne!(
            ep_room_off, ep_room_active_1,
            "suspending active pack member must advance room audience_epoch even with 0 circles"
        );
        assert_ne!(
            ep_thread_off, ep_thread_active_1,
            "suspending active pack member must advance thread audience_epoch"
        );
        assert_eq!(
            readers_of(
                &r_off,
                &[Named::Person(mail_pack.id)],
                r_off.folded.role_value(),
                &[],
            )[0],
            Reader::Value(ScopeValue::nothing(mail_pack.id, r_off.times.authority)),
            "suspended (Off) pack member must collapse to ScopeValue::nothing"
        );
        let err_revoked = revalidate_projected_audience_with_clamp(
            &r_off,
            &thread_proj,
            &thread_place,
            &[],
            r_off.folded.role_value(),
            &[],
            &[thread_shown],
            None,
            Tier::B,
        )
        .expect_err("stale ProjectedAudience must fail closed after pack suspension");
        assert_eq!(err_revoked.word, core_scope::words::AUDIENCE_REVOKED);

        apply(
            core_pack::switch_on(&store.snapshot(), &n("mail"), w_a).expect("switch on mail"),
            "switch-on-mail",
            50,
        );
        let r_on = make_read(&p.grants);
        let ep_room_active_2 = audience_epoch(&r_on, &room_place);
        assert_ne!(
            ep_room_active_2, ep_room_off,
            "re-activating pack member must advance audience_epoch"
        );
        assert_ne!(
            ep_room_active_2, ep_room_active_1,
            "re-activating pack member must not reuse pre-suspension audience_epoch"
        );
        assert!(
            readers_of(
                &r_on,
                &[Named::Person(mail_pack.id)],
                r_on.folded.role_value(),
                &[],
            )[0]
            .admits_at_in(Some(&r_on.snapshot), &w_a, Moment(20), level::PRIVATE),
            "re-activated pack member restores its granted w_a sight"
        );

        // `audience_epoch` tracks circle bindings on the resolved `HolderKind::Pack` subject.
        let circle_id = CircleRef(id("pack-member-restrict-circle"));
        let cs_circle = ChangeSet {
            change_set_id: id("cs-pack-circle"),
            authored_under: Some(owner_grant),
            change: GrantChange::Circle(Circle {
                id: circle_id,
                label: "restrict-pack-read".into(),
                reach: Reach::At(w_a),
                membership_envelope: BTreeSet::new(),
                restrictions: [powers::READ].into_iter().collect(),
                obligations: BTreeSet::new(),
            }),
        };
        p.fold("ann", cs_circle.kind(), payload(&cs_circle))
            .expect("define circle");
        let r_circle = make_read(&p.grants);
        let ep_before_bind = audience_epoch(&r_circle, &room_place);
        let ep_thread_before_bind = audience_epoch(&r_circle, &thread_place);

        let cs_bind = ChangeSet {
            change_set_id: id("cs-pack-bind"),
            authored_under: Some(owner_grant),
            change: GrantChange::Bind(Membership {
                subject: mail_pack,
                circle: circle_id,
                pin: None,
                expires: None,
                timed_release: false,
            }),
        };
        p.fold("ann", cs_bind.kind(), payload(&cs_bind))
            .expect("bind mail pack to restrictive circle");
        let r_bound = make_read(&p.grants);
        let ep_after_bind = audience_epoch(&r_bound, &room_place);
        let ep_thread_after_bind = audience_epoch(&r_bound, &thread_place);
        assert_ne!(
            ep_after_bind, ep_before_bind,
            "binding active pack member to a circle must advance room audience_epoch"
        );
        assert_ne!(
            ep_thread_after_bind, ep_thread_before_bind,
            "binding active pack member to a circle must advance thread audience_epoch"
        );
        assert!(
            !readers_of(
                &r_bound,
                &[Named::Person(mail_pack.id)],
                r_bound.folded.role_value(),
                &[],
            )[0]
            .admits_at_in(Some(&r_bound.snapshot), &w_a, Moment(20), level::PRIVATE),
            "restrictive circle bound to active pack must suppress its w_a sight"
        );

        // Removing `mail` (`Active` -> `Removed`) advances `audience_epoch` and collapses sight.
        apply(
            core_pack::remove(&store.snapshot(), &n("mail"), w_a).expect("remove mail"),
            "remove-mail",
            55,
        );
        let r_removed = make_read(&p.grants);
        assert_ne!(
            audience_epoch(&r_removed, &room_place),
            ep_after_bind,
            "removing active pack member must advance room audience_epoch"
        );
        assert_eq!(
            readers_of(
                &r_removed,
                &[Named::Person(mail_pack.id)],
                r_removed.folded.role_value(),
                &[],
            )[0],
            Reader::Value(ScopeValue::nothing(mail_pack.id, r_removed.times.authority)),
            "removed pack member must collapse to ScopeValue::nothing"
        );

        // Suspending the catalogue-fallback active pack `extra_active` also advances `audience_epoch`
        // and collapses its sight to `ScopeValue::nothing`.
        let ep_before_extra_off = audience_epoch(&r_removed, &room_place);
        apply(
            core_pack::switch_off(&store.snapshot(), &n("extra_active"), w_a)
                .expect("switch off extra_active"),
            "switch-off-extra-active",
            60,
        );
        let r_extra_off = make_read(&p.grants);
        assert_ne!(
            audience_epoch(&r_extra_off, &room_place),
            ep_before_extra_off,
            "suspending catalogue-fallback active pack must advance audience_epoch"
        );
        assert_eq!(
            readers_of(
                &r_extra_off,
                &[Named::Person(extra_active_pack.id)],
                r_extra_off.folded.role_value(),
                &[],
            )[0],
            Reader::Value(ScopeValue::nothing(
                extra_active_pack.id,
                r_extra_off.times.authority
            )),
            "suspended catalogue-fallback pack must collapse to ScopeValue::nothing"
        );
    }

    #[test]
    fn judge_nested_child_room_and_private_thread_shield_enclosing_room_from_roster_and_scope() {
        use core_grant::{Change as GrantChange, ChangeSet, Limit, LimitKind};
        use core_rows::store::ReaderRule;
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::{Actor, ActorKind};

        for indexed in [false, true] {
            let mut core = core_declaration();
            core.kinds.extend(core_project::kinds());
            core.kinds.extend(core_grant::kinds());
            for sk in core_scope::kinds() {
                core.kinds
                    .push(KindDecl::new(sk.kind, sk.table, Shape::Table));
            }
            core.keys.extend(core_grant::access::setting_keys());
            let mut notes_decl = notes();
            notes_decl.kinds.push(
                KindDecl::new(n("notes.plain"), n("notes.plain"), Shape::Table)
                    .read_by(ReaderRule::AnyoneInThePlace),
            );
            let tables =
                Arc::new(put_together(&core, &[notes_decl]).expect("nested isolation test tables"));
            let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
            let (store, mut write) = Store::open_in_memory();
            write.set_kinds(&tables.kinds).expect("kinds set");
            if indexed {
                write.keep_index(ROOMS_BY_PLACE);
                write.keep_index(THREADS_BY_PLACE);
                write.keep_index(THREADS_BY_MEMBER);
            }

            let mut p = People::new(
                &[
                    "ann",
                    "outer_only",
                    "windowed",
                    "inner_m",
                    "thread_m",
                    "dual_m",
                ],
                &[],
            );
            let ann_p = p.person("ann");
            let outer_only_p = p.person("outer_only");
            let windowed_p = p.person("windowed");
            let inner_m_p = p.person("inner_m");
            let thread_m_p = p.person("thread_m");
            let dual_m_p = p.person("dual_m");
            let owner_grant = p
                .grants
                .standing_of(&p.holder("ann"))
                .into_iter()
                .find(|g| g.role == Some(core_grant::roles::OWNER))
                .expect("ann owner grant")
                .id;

            let w_a = world("a");
            let r_inner_place = Place {
                relationship: Axis::One(id("child")),
                ..w_a
            };
            let t_inner_place = Place {
                relationship: Axis::One(id("priv")),
                ..w_a
            };
            let sub_outer = Place {
                facet: Axis::One(id("sub-outer")),
                ..w_a
            };
            let sub_child = Place {
                facet: Axis::One(id("sub-child")),
                ..r_inner_place
            };
            let new_child_place = Place {
                relationship: Axis::One(id("new-child")),
                ..w_a
            };
            let new_thread_place = Place {
                relationship: Axis::One(id("new-priv")),
                ..w_a
            };

            let stamp_base = Stamp {
                who: ann_p.0,
                when: Moment(10),
                basis: id("nested-setup"),
                machine: id("this machine"),
            };
            let mut apply = |b: Batch, tag: &str, when: u64| {
                write
                    .apply(Change::from_batch(
                        b,
                        &Stamp {
                            when: Moment(when),
                            basis: id(tag),
                            ..stamp_base
                        },
                    ))
                    .expect("apply batch");
            };
            apply(core_setting::first_commit(&tables.keys), "first-commit", 5);

            let ann_actor = Actor {
                who: ann_p.0,
                kind: ActorKind::Human,
            };

            let r_outer_id = id("r-outer");
            let r_outer = RoomRoster::make(
                r_outer_id,
                w_a,
                RoomRoles::shipped(),
                &ann_actor,
                Moment(10),
            )
            .expect("make r_outer")
            .roster
            .add(&ann_actor, outer_only_p.0, History::Full, None, Moment(11))
            .expect("add outer_only")
            .roster
            .add(&ann_actor, dual_m_p.0, History::Full, None, Moment(11))
            .expect("add dual_m to r_outer")
            .roster
            .add(&ann_actor, windowed_p.0, History::FromNow, None, Moment(20))
            .expect("add windowed FromNow")
            .roster
            .remove(&ann_actor, windowed_p.0, Moment(40))
            .expect("remove windowed at 40")
            .roster;

            let r_inner_id = id("r-inner");
            let r_inner = RoomRoster::make(
                r_inner_id,
                r_inner_place,
                RoomRoles::shipped(),
                &ann_actor,
                Moment(10),
            )
            .expect("make r_inner")
            .roster
            .add(&ann_actor, inner_m_p.0, History::Full, None, Moment(11))
            .expect("add inner_m")
            .roster
            .add(&ann_actor, dual_m_p.0, History::FromNow, None, Moment(50))
            .expect("add dual_m to r_inner FromNow")
            .roster;

            let t_inner_id = id("t-inner");
            let t_inner = PrivateThread::start(
                t_inner_id,
                r_outer_id,
                t_inner_place,
                &ann_actor,
                Moment(10),
            )
            .expect("start t_inner")
            .roster
            .add(&ann_actor, thread_m_p.0, History::Full, Moment(11))
            .expect("add thread_m")
            .roster;

            apply(
                Batch::new()
                    .put(Draft::new(
                        RowKey::by_id(core_scope::TABLE_ROOM, r_outer_id),
                        core_scope::KIND_ROOM_ROSTER,
                        w_a,
                        r_outer.to_bytes(),
                    ))
                    .put(Draft::new(
                        RowKey::by_id(core_scope::TABLE_ROOM, r_inner_id),
                        core_scope::KIND_ROOM_ROSTER,
                        r_inner_place,
                        r_inner.to_bytes(),
                    ))
                    .put(Draft::new(
                        RowKey::by_id(core_scope::TABLE_THREAD, t_inner_id),
                        core_scope::KIND_THREAD_AUDIENCE,
                        t_inner_place,
                        t_inner.to_bytes(),
                    )),
                "put-nested-rosters",
                12,
            );

            // Non-kept Memory records and plain pack rows across all places and windows.
            let memo_kind = tables
                .kinds
                .get(&n("notes.memo"))
                .expect("notes.memo declared")
                .clone();
            let mut put_non_kept = |place: Place, label: &str, when: u64| -> (RowKey, RowKey) {
                let cx = WriteContext {
                    writer: Writer {
                        id: ann_p.0,
                        class: WriterClass::Human,
                    },
                    at: Moment(when),
                };
                let (rid, batch) = core_memory::put_record(
                    &store.snapshot(),
                    &memo_kind,
                    &cx,
                    NewRecord {
                        place,
                        text: format!("memo-{label}"),
                        fields: BTreeMap::new(),
                        source: Source::UserStated,
                        level: level::PRIVATE,
                        written_from: Vec::new(),
                        origin: label.as_bytes().to_vec(),
                        occurred: None,
                    },
                )
                .expect("put_record");
                let plain_key = RowKey::by_id(n("notes.plain"), id(label));
                apply(
                    batch.put(Draft::new(
                        plain_key.clone(),
                        n("notes.plain"),
                        place,
                        label.as_bytes().to_vec(),
                    )),
                    label,
                    when,
                );
                (
                    RowKey::by_id(core_rows::memory::TABLE_RECORD, rid.0),
                    plain_key,
                )
            };

            let (rec_outer, plain_outer) = put_non_kept(w_a, "at-outer-30", 30);
            let (rec_sub_outer_15, plain_sub_outer_15) =
                put_non_kept(sub_outer, "at-sub-outer-15", 15);
            let (rec_sub_outer_30, plain_sub_outer_30) =
                put_non_kept(sub_outer, "at-sub-outer-30", 30);
            let (rec_sub_outer_45, plain_sub_outer_45) =
                put_non_kept(sub_outer, "at-sub-outer-45", 45);
            let (rec_inner_30, plain_inner_30) = put_non_kept(r_inner_place, "at-inner-30", 30);
            let (rec_inner_60, plain_inner_60) = put_non_kept(r_inner_place, "at-inner-60", 60);
            let (rec_sub_child_30, plain_sub_child_30) =
                put_non_kept(sub_child, "at-sub-child-30", 30);
            let (rec_thread_30, plain_thread_30) = put_non_kept(t_inner_place, "at-thread-30", 30);
            let (rec_new_child, plain_new_child) =
                put_non_kept(new_child_place, "at-new-child-30", 30);
            let (rec_new_thread, plain_new_thread) =
                put_non_kept(new_thread_place, "at-new-thread-30", 30);

            let people_part = p.people.clone();
            let make_read = |grants: &GrantPart| {
                let snapshot = store.snapshot();
                let mut folded = Folded::empty();
                folded.people = people_part.clone().into();
                folded.grant = grants.clone().into();
                folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
                folded.store_seq = snapshot.seq();
                ReadState {
                    snapshot,
                    folded: Arc::new(folded),
                    tables: tables.clone(),
                    verbs: verbs.clone(),
                    copy: CopyState {
                        storage: id("copy"),
                        joined: true,
                    },
                    machine: id("this machine"),
                    times: at(),
                }
            };

            let read0 = make_read(&p.grants);
            let rt0 = read0.folded.role_value();

            // 1. destination_roster shields enclosing R_outer at R_inner, sub_child, and T_inner,
            //    while preserving R_outer at w_a and unrostered sub_outer.
            let roster_inner = destination_roster_for_read(&read0, &r_inner_place);
            assert!(
                roster_inner.member(&outer_only_p.0).is_none(),
                "indexed={indexed}: R_inner destination_roster must exclude outer_only"
            );
            assert!(
                roster_inner.member(&inner_m_p.0).is_some(),
                "indexed={indexed}: R_inner destination_roster must include inner_m"
            );

            let roster_sub_child = destination_roster_for_read(&read0, &sub_child);
            assert!(
                roster_sub_child.member(&outer_only_p.0).is_none(),
                "indexed={indexed}: sub_child destination_roster must exclude outer_only"
            );
            assert!(
                roster_sub_child.member(&inner_m_p.0).is_some(),
                "indexed={indexed}: sub_child destination_roster must include inner_m"
            );

            let roster_thread = destination_roster_for_read(&read0, &t_inner_place);
            assert!(
                roster_thread.member(&outer_only_p.0).is_none(),
                "indexed={indexed}: T_inner destination_roster must exclude outer_only"
            );
            assert!(
                roster_thread.member(&thread_m_p.0).is_some(),
                "indexed={indexed}: T_inner destination_roster must include thread_m"
            );

            let roster_sub_outer = destination_roster_for_read(&read0, &sub_outer);
            assert!(
                roster_sub_outer.member(&outer_only_p.0).is_some(),
                "indexed={indexed}: unrostered sub_outer destination_roster must still include outer_only"
            );
            assert!(
                destination_roster_for_read(&read0, &w_a)
                    .member(&outer_only_p.0)
                    .is_some(),
                "indexed={indexed}: R_outer own place must still include outer_only"
            );

            // 2. scope_of(outer_only) (room membership only, zero Grants): admits w_a and
            //    sub_outer, denies R_inner, sub_child, and T_inner both directly and via NarrowedView.
            let outer_reader = scope_of(&read0, &p.holder("outer_only"), rt0);
            assert!(outer_reader.admits_at_in(
                Some(&read0.snapshot),
                &w_a,
                Moment(30),
                level::PRIVATE
            ));
            assert!(outer_reader.admits_at_in(
                Some(&read0.snapshot),
                &sub_outer,
                Moment(30),
                level::PRIVATE
            ));
            assert!(!outer_reader.admits_at_in(
                Some(&read0.snapshot),
                &r_inner_place,
                Moment(30),
                level::PRIVATE
            ));
            assert!(!outer_reader.admits_at_in(
                Some(&read0.snapshot),
                &sub_child,
                Moment(30),
                level::PRIVATE
            ));
            assert!(!outer_reader.admits_at_in(
                Some(&read0.snapshot),
                &t_inner_place,
                Moment(30),
                level::PRIVATE
            ));

            let outer_view =
                NarrowedView::new(&read0, BodyOf::Pack(n("notes")), outer_reader, Vec::new());
            assert!(outer_view.get(&rec_outer).is_some());
            assert!(outer_view.get(&plain_outer).is_some());
            assert!(outer_view.get(&rec_sub_outer_30).is_some());
            assert!(outer_view.get(&plain_sub_outer_30).is_some());
            assert!(outer_view.get(&rec_inner_30).is_none());
            assert!(outer_view.get(&plain_inner_30).is_none());
            assert!(outer_view.get(&rec_sub_child_30).is_none());
            assert!(outer_view.get(&plain_sub_child_30).is_none());
            assert!(outer_view.get(&rec_thread_30).is_none());
            assert!(outer_view.get(&plain_thread_30).is_none());

            // 3. scope_of(windowed) respects bounded [20, 40) window at sub_outer and denies
            //    R_inner / sub_child / T_inner even inside the window.
            let win_reader = scope_of(&read0, &p.holder("windowed"), rt0);
            assert!(!win_reader.admits_at_in(
                Some(&read0.snapshot),
                &sub_outer,
                Moment(15),
                level::PRIVATE
            ));
            assert!(win_reader.admits_at_in(
                Some(&read0.snapshot),
                &sub_outer,
                Moment(20),
                level::PRIVATE
            ));
            assert!(win_reader.admits_at_in(
                Some(&read0.snapshot),
                &sub_outer,
                Moment(30),
                level::PRIVATE
            ));
            assert!(!win_reader.admits_at_in(
                Some(&read0.snapshot),
                &sub_outer,
                Moment(40),
                level::PRIVATE
            ));
            assert!(!win_reader.admits_at_in(
                Some(&read0.snapshot),
                &sub_outer,
                Moment(45),
                level::PRIVATE
            ));
            assert!(!win_reader.admits_at_in(
                Some(&read0.snapshot),
                &r_inner_place,
                Moment(30),
                level::PRIVATE
            ));
            assert!(!win_reader.admits_at_in(
                Some(&read0.snapshot),
                &t_inner_place,
                Moment(30),
                level::PRIVATE
            ));
            let win_view =
                NarrowedView::new(&read0, BodyOf::Pack(n("notes")), win_reader, Vec::new());
            assert!(win_view.get(&rec_sub_outer_15).is_none());
            assert!(win_view.get(&plain_sub_outer_15).is_none());
            assert!(win_view.get(&rec_sub_outer_30).is_some());
            assert!(win_view.get(&plain_sub_outer_30).is_some());
            assert!(win_view.get(&rec_sub_outer_45).is_none());
            assert!(win_view.get(&plain_sub_outer_45).is_none());
            assert!(win_view.get(&rec_inner_30).is_none());
            assert!(win_view.get(&plain_inner_30).is_none());
            assert!(win_view.get(&rec_thread_30).is_none());
            assert!(win_view.get(&plain_thread_30).is_none());

            // 4. Member of BOTH R_outer (Full) and R_inner (FromNow at 50) gets R_inner's own
            //    window inside R_inner, never widened by R_outer.
            let dual_reader = scope_of(&read0, &p.holder("dual_m"), rt0);
            assert!(dual_reader.admits_at_in(
                Some(&read0.snapshot),
                &sub_outer,
                Moment(30),
                level::PRIVATE
            ));
            assert!(!dual_reader.admits_at_in(
                Some(&read0.snapshot),
                &r_inner_place,
                Moment(30),
                level::PRIVATE
            ));
            assert!(dual_reader.admits_at_in(
                Some(&read0.snapshot),
                &r_inner_place,
                Moment(60),
                level::PRIVATE
            ));
            let dual_view =
                NarrowedView::new(&read0, BodyOf::Pack(n("notes")), dual_reader, Vec::new());
            assert!(dual_view.get(&rec_sub_outer_30).is_some());
            assert!(dual_view.get(&rec_inner_30).is_none());
            assert!(dual_view.get(&plain_inner_30).is_none());
            assert!(dual_view.get(&rec_inner_60).is_some());
            assert!(dual_view.get(&plain_inner_60).is_some());

            // 5. Cache invalidation: `outer_only`'s cached room sights currently admit both
            //    unrostered `new_child_place` and `new_thread_place`.
            let before_new_reader = scope_of(&read0, &p.holder("outer_only"), rt0);
            assert!(before_new_reader.admits_at_in(
                Some(&read0.snapshot),
                &new_child_place,
                Moment(30),
                level::PRIVATE
            ));
            assert!(before_new_reader.admits_at_in(
                Some(&read0.snapshot),
                &new_thread_place,
                Moment(30),
                level::PRIVATE
            ));
            let before_new_view = NarrowedView::new(
                &read0,
                BodyOf::Pack(n("notes")),
                before_new_reader,
                Vec::new(),
            );
            assert!(before_new_view.get(&rec_new_child).is_some());
            assert!(before_new_view.get(&plain_new_child).is_some());
            assert!(before_new_view.get(&rec_new_thread).is_some());
            assert!(before_new_view.get(&plain_new_thread).is_some());

            // Adding a new child room immediately invalidates cached room_sights_of.
            let new_child_id = id("r-new-child");
            let new_child = RoomRoster::make(
                new_child_id,
                new_child_place,
                RoomRoles::shipped(),
                &ann_actor,
                Moment(65),
            )
            .expect("make new child room")
            .roster
            .add(&ann_actor, inner_m_p.0, History::Full, None, Moment(66))
            .expect("add inner_m to new child")
            .roster;
            apply(
                Batch::new().put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_ROOM, new_child_id),
                    core_scope::KIND_ROOM_ROSTER,
                    new_child_place,
                    new_child.to_bytes(),
                )),
                "put-new-child-room",
                67,
            );
            let read1 = make_read(&p.grants);
            let after_child_reader =
                scope_of(&read1, &p.holder("outer_only"), read1.folded.role_value());
            assert!(
                !after_child_reader.admits_at_in(
                    Some(&read1.snapshot),
                    &new_child_place,
                    Moment(30),
                    level::PRIVATE
                ),
                "indexed={indexed}: adding a child room must invalidate cached room_sights_of"
            );
            assert!(after_child_reader.admits_at_in(
                Some(&read1.snapshot),
                &new_thread_place,
                Moment(30),
                level::PRIVATE
            ));
            assert!(
                destination_roster_for_read(&read1, &new_child_place)
                    .member(&outer_only_p.0)
                    .is_none()
            );
            let after_child_view = NarrowedView::new(
                &read1,
                BodyOf::Pack(n("notes")),
                after_child_reader,
                Vec::new(),
            );
            assert!(after_child_view.get(&rec_new_child).is_none());
            assert!(after_child_view.get(&plain_new_child).is_none());
            assert!(after_child_view.get(&rec_new_thread).is_some());

            // Adding a new private thread immediately invalidates cached room_sights_of too.
            let new_thread_id = id("t-new-priv");
            let new_thread = PrivateThread::start(
                new_thread_id,
                r_outer_id,
                new_thread_place,
                &ann_actor,
                Moment(68),
            )
            .expect("start new private thread")
            .roster
            .add(&ann_actor, thread_m_p.0, History::Full, Moment(69))
            .expect("add thread_m to new thread")
            .roster;
            apply(
                Batch::new().put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_THREAD, new_thread_id),
                    core_scope::KIND_THREAD_AUDIENCE,
                    new_thread_place,
                    new_thread.to_bytes(),
                )),
                "put-new-private-thread",
                70,
            );
            let read2 = make_read(&p.grants);
            let after_thread_reader =
                scope_of(&read2, &p.holder("outer_only"), read2.folded.role_value());
            assert!(
                !after_thread_reader.admits_at_in(
                    Some(&read2.snapshot),
                    &new_thread_place,
                    Moment(30),
                    level::PRIVATE
                ),
                "indexed={indexed}: adding a private thread must invalidate cached room_sights_of"
            );
            assert!(
                destination_roster_for_read(&read2, &new_thread_place)
                    .member(&outer_only_p.0)
                    .is_none()
            );
            let after_thread_view = NarrowedView::new(
                &read2,
                BodyOf::Pack(n("notes")),
                after_thread_reader,
                Vec::new(),
            );
            assert!(after_thread_view.get(&rec_new_thread).is_none());
            assert!(after_thread_view.get(&plain_new_thread).is_none());
            assert!(after_thread_view.get(&rec_sub_outer_30).is_some());

            // 6. Grant Limit::Deny at world("a") suppresses outer_only's narrowed room sight
            //    at both w_a and sub_outer.
            let deny_cs = ChangeSet {
                change_set_id: id("cs-deny-outer-only"),
                authored_under: Some(owner_grant),
                change: GrantChange::Block(Limit {
                    subject: p.holder("outer_only"),
                    reach: Reach::At(w_a),
                    kind: LimitKind::Deny,
                    expires: None,
                }),
            };
            p.fold("ann", deny_cs.kind(), payload(&deny_cs))
                .expect("issue Limit::Deny on outer_only at w_a");
            let read_denied = make_read(&p.grants);
            let denied_reader = scope_of(
                &read_denied,
                &p.holder("outer_only"),
                read_denied.folded.role_value(),
            );
            assert!(
                !denied_reader.admits_at_in(
                    Some(&read_denied.snapshot),
                    &w_a,
                    Moment(30),
                    level::PRIVATE
                ),
                "indexed={indexed}: Limit::Deny at w_a must suppress narrowed room sight at w_a"
            );
            assert!(
                !denied_reader.admits_at_in(
                    Some(&read_denied.snapshot),
                    &sub_outer,
                    Moment(30),
                    level::PRIVATE
                ),
                "indexed={indexed}: Limit::Deny at w_a must suppress narrowed room sight at sub_outer"
            );
            let denied_view = NarrowedView::new(
                &read_denied,
                BodyOf::Pack(n("notes")),
                denied_reader,
                Vec::new(),
            );
            assert!(denied_view.get(&rec_outer).is_none());
            assert!(denied_view.get(&plain_outer).is_none());
            assert!(denied_view.get(&rec_sub_outer_30).is_none());
            assert!(denied_view.get(&plain_sub_outer_30).is_none());
        }
    }

    #[test]
    fn judge_ruling_max_hops_chokepoint_ordinary_answer_ladder_and_eval() {
        use core_checkin::{
            Act, Actor, AskPlan, AskTo, Author, Mode, ModeRow, ModeRowId, ModeRows, ProofKind,
            ProofWanted, RoleDefaults, Silence, Subject, Undo as CheckinUndo, Whom,
        };
        use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
        use core_grant::{Giver, Grant, GrantState};
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        core.keys
            .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                if decl.name == core_decls::grant::keys::MAX_HOPS {
                    decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                } else {
                    decl
                }
            }));
        let tables = Arc::new(put_together(&core, &[]).expect("tables"));
        let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "ord", "d1", "d2", "asker"], &[]);
        let ann_p = p.person("ann");
        let ord_p = p.person("ord");
        let d1_p = p.person("d1");
        let d2_p = p.person("d2");
        let asker_p = p.person("asker");

        let w_b = world("b");
        let proj_pid = ProjectId(id("mh-ord-proj"));
        let other_pid = ProjectId(id("mh-ord-other"));
        let proj_place = Place {
            project: Axis::One(proj_pid.0),
            ..w_b
        };
        let other_place = Place {
            project: Axis::One(other_pid.0),
            ..w_b
        };
        let vault_place = core_vault::log::log_place();

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("mh-ord-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit");

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        for (pid, place, tag) in [
            (proj_pid, proj_place, "mh-ord-proj"),
            (other_pid, other_place, "mh-ord-other"),
        ] {
            let rev = SignedRevision::unsigned(
                Revision {
                    project: pid,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: Seats {
                        lead: None,
                        board: Vec::new(),
                        members: vec![ann_p],
                        parents: Vec::new(),
                    },
                    goal: None,
                    home_room: id(tag),
                    place,
                    slice: Slice::whole(),
                    at: Moment(10),
                },
                ann_p,
            );
            apply(
                core_project::moves::receive(&store.snapshot(), &rev, &handed).expect("proj"),
                tag,
            );
        }

        // 0-hop ordinary Grant (`ord`), 1-hop Delegate (`ord -> d1`), and 2-hop Delegate (`ord -> d1 -> d2`).
        p.give(
            Holder::person(ord_p),
            &[powers::WORK, powers::GIVE],
            Reach::At(w_b),
        );
        let g_d1_act = p
            .fold(
                "ord",
                act_kinds::GIVE,
                payload(&Give {
                    holder: Holder::person(d1_p),
                    role: None,
                    powers: [powers::WORK].into_iter().collect(),
                    reach: Reach::At(w_b),
                    kind: GrantKind::Delegate {
                        ends: Moment(10_000),
                    },
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .expect("ord delegates to d1");
        let g_d1_id = GrantId::of(&[&g_d1_act.0.to_stored()]);
        let g_d2_id = GrantId::of(&[b"mh-ord-d2-hop2"]);
        let grants = {
            let (gs, mut gw) = Store::open_in_memory();
            gw.set_kinds(&tables.kinds).expect("kinds");
            let mut batch = Batch::new();
            for (g, state) in p.grants.all() {
                batch = batch.put(Draft::of(
                    RowKey::by_id(TABLE_GRANT, g.id.0),
                    KIND_GRANT,
                    vault_place,
                    &GrantRow::vault(g.clone(), state),
                ));
            }
            let g_d2 = Grant::new(
                g_d2_id,
                Holder::person(d2_p),
                None,
                [powers::WORK].into_iter().collect(),
                Reach::At(w_b),
                Giver::Person(d1_p),
                Some(g_d1_id),
                GrantKind::Delegate {
                    ends: Moment(9_000),
                },
            );
            batch = batch.put(Draft::of(
                RowKey::by_id(TABLE_GRANT, g_d2.id.0),
                KIND_GRANT,
                vault_place,
                &GrantRow::vault(g_d2, GrantState::Standing),
            ));
            gw.apply(Change::from_batch(batch, &stamp))
                .expect("apply grants");
            part_from_rows(&gs.snapshot()).0
        };

        // Capture initial `Folded` at default max_hops (8), then do NOT refresh it after Setting
        // updates below — proving live ReadState chokepoints enforce live `value_in_force`.
        let mut base_folded = Folded::empty();
        base_folded.people = p.people.clone().into();
        base_folded.grant = grants.into();
        base_folded.refresh_role_table(&store.snapshot(), &tables.keys);
        assert_eq!(
            base_folded.grant.policy().max_hops,
            core_grant::access::DEFAULT_HOPS as usize
        );

        let make_live_read = || {
            let snapshot = store.snapshot();
            let mut folded = base_folded.clone();
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        };

        let mode_rows = ModeRows {
            rows: vec![ModeRow {
                id: ModeRowId::of(&[b"mh-ord-never-ask"]),
                about: Subject::Class(classes::REVERSIBLE_WORK),
                at: Reach::Vault,
                whom: Whom::Everyone,
                mode: Mode::NeverAsk,
                author: Author::PolicyHolder(ann_p),
            }],
            unreadable: 0,
        };
        let defaults = RoleDefaults::default();
        let plan = AskPlan {
            to: AskTo::Ladder,
            proof: ProofWanted {
                answer: Some([ProofKind::ConfirmByHand].into_iter().collect()),
                quorum: None,
                window_ms: None,
            },
            silence: Silence::Hold,
            mode: Mode::AlwaysAsk,
            bypassed_by: Vec::new(),
        };

        let ladder_people =
            |read: &ReadState, place: Place, chain: &ParentChain| -> BTreeSet<PersonId> {
                let reach = Reach::At(place);
                let facts = WaitFacts {
                    act: Act {
                        held_act: id("mh-ord-held"),
                        effect: id("mh-ord-effect"),
                        class: classes::REVERSIBLE_WORK,
                        reaches: BTreeSet::new(),
                        undo: CheckinUndo::Undoable,
                        reach,
                        place,
                        reads_only: false,
                        own_data: None,
                        owner_own: None,
                        statutory_request: false,
                    },
                    actor: Actor {
                        person: asker_p,
                        kind: PersonKind::Human,
                        role: None,
                        is_owner: false,
                    },
                    held: HeldId::of(&[b"mh-ord-held"]),
                    granted: BTreeSet::new(),
                    standing_grant: false,
                    persons_default: false,
                    run_proposal: false,
                    never_answers: BTreeSet::new(),
                };
                let power = Power {
                    power: powers::WORK,
                    holders: vec![Holder::person(asker_p)],
                    asked: vec![Holder::person(asker_p)],
                    on_the_way: None,
                    place,
                    reach,
                    chain: chain.clone(),
                    role_table: default_role_table(),
                    allowed: Allowed {
                        under: Vec::new(),
                        line_maxima: BTreeMap::new(),
                    },
                    agent: AgentReach::Acts,
                    proposal_grant: false,
                    grant_basis: core_decls::grant::GrantBasis::None,
                    act_power_route: None,
                    bound_selection: Vec::new(),
                    setting_proposal: None,
                    read_own: None,
                };
                let built = ladder_for(read, &facts, &power, &plan, &mode_rows, &defaults, None)
                    .expect("ladder_for succeeds");
                built.rungs.into_iter().flat_map(|r| r.people).collect()
            };

        let assert_case = |read: &ReadState, place: Place, expect_d1: bool, label: &str| {
            let chain = parent_chain_of(read, &place).expect("chain");
            let reach = Reach::At(place);
            assert!(
                ordinary_answer_power_live(read, ord_p, &powers::WORK, &reach, &chain, false)
                    .is_some(),
                "{label}: 0-hop ord must be admitted by ordinary_answer_power_live"
            );
            assert_eq!(
                ordinary_answer_power_live(read, d1_p, &powers::WORK, &reach, &chain, false)
                    .is_some(),
                expect_d1,
                "{label}: 1-hop d1 ordinary_answer_power_live mismatch"
            );
            assert!(
                ordinary_answer_power_live(read, d2_p, &powers::WORK, &reach, &chain, false)
                    .is_none(),
                "{label}: 2-hop d2 must be denied by ordinary_answer_power_live"
            );

            let holders =
                holders_of_ordinary_answer_power_live(read, &powers::WORK, &reach, &chain, false);
            assert!(
                holders.contains(&ord_p),
                "{label}: holders_of_ordinary_answer_power_live must include 0-hop ord"
            );
            assert_eq!(
                holders.contains(&d1_p),
                expect_d1,
                "{label}: holders_of_ordinary_answer_power_live d1 mismatch"
            );
            assert!(
                !holders.contains(&d2_p),
                "{label}: holders_of_ordinary_answer_power_live must exclude 2-hop d2"
            );

            assert!(
                eval_ordinary_answer_candidate(
                    read,
                    ord_p,
                    &powers::WORK,
                    &reach,
                    &chain,
                    &Value::Absent,
                    false
                )
                .0,
                "{label}: eval_ordinary_answer_candidate must admit 0-hop ord"
            );
            assert_eq!(
                eval_ordinary_answer_candidate(
                    read,
                    d1_p,
                    &powers::WORK,
                    &reach,
                    &chain,
                    &Value::Absent,
                    false
                )
                .0,
                expect_d1,
                "{label}: eval_ordinary_answer_candidate d1 mismatch"
            );
            assert!(
                !eval_ordinary_answer_candidate(
                    read,
                    d2_p,
                    &powers::WORK,
                    &reach,
                    &chain,
                    &Value::Absent,
                    false
                )
                .0,
                "{label}: eval_ordinary_answer_candidate must deny 2-hop d2"
            );

            let on_ladder = ladder_people(read, place, &chain);
            assert!(
                on_ladder.contains(&ord_p),
                "{label}: ladder_for must include 0-hop ord"
            );
            assert_eq!(
                on_ladder.contains(&d1_p),
                expect_d1,
                "{label}: ladder_for d1 mismatch"
            );
            assert!(
                !on_ladder.contains(&d2_p),
                "{label}: ladder_for must exclude 2-hop d2"
            );
        };

        // 1. Vault max_hops = 1: admits 0-hop ord & 1-hop d1, denies 2-hop d2 everywhere.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(1),
            )
            .expect("vault max_hops = 1"),
            "vault-mh-1",
        );
        let r_v1 = make_live_read();
        assert_case(&r_v1, proj_place, true, "vault=1 inside proj");
        assert_case(&r_v1, other_place, true, "vault=1 outside proj");

        // 2. Per-project max_hops = 0 on `proj_pid`: denies 1-hop d1 inside `proj_place` while
        //    admitting d1 outside at `other_place`; 0-hop ord stays admitted everywhere.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Project(proj_pid.0),
                Value::Int(0),
            )
            .expect("proj max_hops = 0"),
            "proj-mh-0",
        );
        let r_p0 = make_live_read();
        assert_case(&r_p0, proj_place, false, "vault=1 + proj=0 inside proj");
        assert_case(&r_p0, other_place, true, "vault=1 + proj=0 outside proj");

        // 3. Vault max_hops = 0: denies 1-hop d1 everywhere while 0-hop ord stays admitted.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                core_setting::SettingPlace::Vault,
                Value::Int(0),
            )
            .expect("vault max_hops = 0"),
            "vault-mh-0",
        );
        let r_v0 = make_live_read();
        assert_case(&r_v0, proj_place, false, "vault=0 inside proj");
        assert_case(&r_v0, other_place, false, "vault=0 outside proj");
    }

    #[test]
    fn judge_ruling_max_hops_chokepoint_setting_proposal_ladder_and_answerer_role() {
        use core_checkin::{
            Act, Actor, AskPlan, AskTo, Author, Mode, ModeRow, ModeRowId, ModeRows, ProofKind,
            ProofWanted, RoleDefaults, Silence, Subject, Undo as CheckinUndo, Whom,
        };
        use core_decls::grant::roles;
        use core_decls::setting::{SettingPlace, SlotValue, Sync};
        use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
        use core_grant::{Giver, Grant, GrantState};
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        core.keys
            .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                if decl.name == core_decls::grant::keys::MAX_HOPS {
                    decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                } else {
                    decl
                }
            }));
        core.keys.push(
            KeyDecl::new(
                setting_proposal::MEMORY_SOURCE_LEVELS,
                Value::Map(BTreeMap::new()),
                Value::Map(BTreeMap::new()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .sync(Sync::Install),
        );
        core.effects.push(core_pack_api::EffectDecl {
            name: n("setting.change"),
            guarded: false,
        });
        let set_verb = VerbDecl::write(
            setting_proposal::SETTING_SET,
            n("setting.slot_value"),
            n("setting.done"),
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[n("setting.change")],
        );
        core.verbs.push(set_verb.clone());

        let tables = Arc::new(put_together(&core, &[]).expect("tables"));
        let mut verb_rows = BTreeMap::new();
        for d in tables.verbs.iter() {
            verb_rows.insert(
                d.name.clone(),
                VerbRow {
                    entry: d.what.clone(),
                    owner: d.owner.clone(),
                    body: VerbBody::NotHere,
                },
            );
        }
        let verbs = Arc::new(VerbTable::from_rows(verb_rows));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "ord", "d1", "d2", "proposer"], &[]);
        let ann_p = p.person("ann");
        let ord_p = p.person("ord");
        let d1_p = p.person("d1");
        let d2_p = p.person("d2");
        let proposer_p = p.person("proposer");

        let w_b = world("b");
        let proj_pid = ProjectId(id("mh-sp-proj"));
        let other_pid = ProjectId(id("mh-sp-other"));
        let proj_place = Place {
            project: Axis::One(proj_pid.0),
            ..w_b
        };
        let other_place = Place {
            project: Axis::One(other_pid.0),
            ..w_b
        };
        let vault_place = core_vault::log::log_place();

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("mh-sp-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit");

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        for (pid, place, tag) in [
            (proj_pid, proj_place, "mh-sp-proj"),
            (other_pid, other_place, "mh-sp-other"),
        ] {
            let rev = SignedRevision::unsigned(
                Revision {
                    project: pid,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: Seats {
                        lead: None,
                        board: Vec::new(),
                        members: vec![ann_p],
                        parents: Vec::new(),
                    },
                    goal: None,
                    home_room: id(tag),
                    place,
                    slice: Slice::whole(),
                    at: Moment(10),
                },
                ann_p,
            );
            apply(
                core_project::moves::receive(&store.snapshot(), &rev, &handed).expect("proj"),
                tag,
            );
        }

        // 0-hop ordinary Grant (`ord`), 1-hop Delegate (`ord -> d1`), 2-hop Delegate (`d1 -> d2`),
        // each carrying `roles::STEWARD` + `setting.set` so `answerer_role` distinguishes admitted vs denied.
        p.fold(
            "ann",
            act_kinds::GIVE,
            payload(&Give {
                holder: Holder::person(ord_p),
                role: Some(roles::STEWARD),
                powers: [
                    setting_proposal::SETTING_SET,
                    powers::GIVE,
                    powers::ASSIGN_ROLE,
                ]
                .into_iter()
                .collect(),
                reach: Reach::At(w_b),
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            }),
        )
        .expect("owner gives ord steward + setting.set");
        let g_d1_act = p
            .fold(
                "ord",
                act_kinds::GIVE,
                payload(&Give {
                    holder: Holder::person(d1_p),
                    role: Some(roles::STEWARD),
                    powers: [setting_proposal::SETTING_SET].into_iter().collect(),
                    reach: Reach::At(w_b),
                    kind: GrantKind::Delegate {
                        ends: Moment(10_000),
                    },
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .expect("ord delegates to d1");
        let g_d1_id = GrantId::of(&[&g_d1_act.0.to_stored()]);
        p.give(Holder::person(proposer_p), &[powers::READ], Reach::At(w_b));

        let g_d2_id = GrantId::of(&[b"mh-sp-d2-hop2"]);
        let grants = {
            let (gs, mut gw) = Store::open_in_memory();
            gw.set_kinds(&tables.kinds).expect("kinds");
            let mut batch = Batch::new();
            for (g, state) in p.grants.all() {
                batch = batch.put(Draft::of(
                    RowKey::by_id(TABLE_GRANT, g.id.0),
                    KIND_GRANT,
                    vault_place,
                    &GrantRow::vault(g.clone(), state),
                ));
            }
            let g_d2 = Grant::new(
                g_d2_id,
                Holder::person(d2_p),
                Some(roles::STEWARD),
                [setting_proposal::SETTING_SET].into_iter().collect(),
                Reach::At(w_b),
                Giver::Person(d1_p),
                Some(g_d1_id),
                GrantKind::Delegate {
                    ends: Moment(9_000),
                },
            );
            batch = batch.put(Draft::of(
                RowKey::by_id(TABLE_GRANT, g_d2.id.0),
                KIND_GRANT,
                vault_place,
                &GrantRow::vault(g_d2, GrantState::Standing),
            ));
            gw.apply(Change::from_batch(batch, &stamp))
                .expect("apply grants");
            part_from_rows(&gs.snapshot()).0
        };

        // Capture initial `Folded` at default max_hops (8); keep it unrefreshed after Setting updates.
        let mut base_folded = Folded::empty();
        base_folded.people = p.people.clone().into();
        base_folded.grant = grants.into();
        base_folded.refresh_role_table(&store.snapshot(), &tables.keys);
        assert_eq!(
            base_folded.grant.policy().max_hops,
            core_grant::access::DEFAULT_HOPS as usize
        );

        let make_live_read = || {
            let snapshot = store.snapshot();
            let mut folded = base_folded.clone();
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        };

        let mode_rows = ModeRows {
            rows: vec![ModeRow {
                id: ModeRowId::of(&[b"mh-sp-never-ask"]),
                about: Subject::Class(classes::REVERSIBLE_WORK),
                at: Reach::Vault,
                whom: Whom::Everyone,
                mode: Mode::NeverAsk,
                author: Author::PolicyHolder(ann_p),
            }],
            unreadable: 0,
        };
        let defaults = RoleDefaults::default();
        let plan = AskPlan {
            to: AskTo::Ladder,
            proof: ProofWanted {
                answer: Some([ProofKind::ConfirmByHand].into_iter().collect()),
                quorum: None,
                window_ms: None,
            },
            silence: Silence::Hold,
            mode: Mode::AlwaysAsk,
            bypassed_by: Vec::new(),
        };
        let args = postcard::to_allocvec(&SlotValue {
            key: setting_proposal::MEMORY_SOURCE_LEVELS,
            place: SettingPlace::Vault,
            value: Value::Map(BTreeMap::new()),
        })
        .expect("encode SlotValue");
        let proposer_actor = ProvedActor::Person(core_people::Proved {
            person: proposer_p,
            kind: core_people::ProofKind::SignIn,
            strength: core_people::Strength::HostWord,
            owner_grade: false,
        });

        let assert_proposal_case =
            |read: &ReadState, place: Place, expect_d1: bool, label: &str| {
                let input = InputRead {
                    place,
                    audience: Vec::new(),
                    money: None,
                    args: args.clone(),
                    recipients: Vec::new(),
                };
                let power = setting_proposal::judge_call(
                    read,
                    &set_verb,
                    &proposer_actor,
                    None,
                    &input,
                    Err(Refusal::new(
                        core_grant::words::MISSING_POWER,
                        "proposer lacks setting.set",
                    )),
                )
                .expect("setting_proposal::judge_call must produce request-only standing");
                let standing = power
                    .setting_proposal()
                    .expect("power must carry SettingProposalStanding");
                let reach = Reach::At(place);
                let facts = WaitFacts {
                    act: Act {
                        held_act: id("mh-sp-held"),
                        effect: id("mh-sp-effect"),
                        class: classes::REVERSIBLE_WORK,
                        reaches: BTreeSet::new(),
                        undo: CheckinUndo::OneWay,
                        reach,
                        place,
                        reads_only: false,
                        own_data: None,
                        owner_own: None,
                        statutory_request: false,
                    },
                    actor: Actor {
                        person: proposer_p,
                        kind: PersonKind::Human,
                        role: None,
                        is_owner: false,
                    },
                    held: HeldId::of(&[b"mh-sp-held"]),
                    granted: BTreeSet::new(),
                    standing_grant: false,
                    persons_default: false,
                    run_proposal: false,
                    never_answers: BTreeSet::new(),
                };
                let built = setting_proposal::ladder_for_proposal(
                    read, &facts, &power, standing, &plan, &mode_rows, &defaults, None, 1_000,
                )
                .expect("ladder_for_proposal succeeds");
                let rung_people: BTreeSet<PersonId> =
                    built.rungs.into_iter().flat_map(|r| r.people).collect();

                assert!(
                    rung_people.contains(&ord_p),
                    "{label}: ladder_for_proposal must include 0-hop ord"
                );
                assert_eq!(
                    rung_people.contains(&d1_p),
                    expect_d1,
                    "{label}: ladder_for_proposal 1-hop d1 mismatch"
                );
                assert!(
                    !rung_people.contains(&d2_p),
                    "{label}: ladder_for_proposal must exclude 2-hop d2"
                );
                assert_eq!(
                    setting_proposal::answerer_role(read, ord_p, &place),
                    Some(roles::STEWARD),
                    "{label}: answerer_role must admit 0-hop ord"
                );
                assert_eq!(
                    setting_proposal::answerer_role(read, d1_p, &place),
                    expect_d1.then_some(roles::STEWARD),
                    "{label}: answerer_role 1-hop d1 mismatch"
                );
                assert_eq!(
                    setting_proposal::answerer_role(read, d2_p, &place),
                    None,
                    "{label}: answerer_role must deny 2-hop d2"
                );
            };

        // 1. Vault max_hops = 1: 1-hop d1 admitted, 2-hop d2 denied everywhere.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Vault,
                Value::Int(1),
            )
            .expect("vault max_hops = 1"),
            "vault-mh-1",
        );
        let r_v1 = make_live_read();
        assert_proposal_case(&r_v1, proj_place, true, "vault=1 inside proj");
        assert_proposal_case(&r_v1, other_place, true, "vault=1 outside proj");

        // 2. Per-project max_hops = 0: 1-hop d1 denied inside `proj_place`, admitted at `other_place`.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Project(proj_pid.0),
                Value::Int(0),
            )
            .expect("proj max_hops = 0"),
            "proj-mh-0",
        );
        let r_p0 = make_live_read();
        assert_proposal_case(&r_p0, proj_place, false, "vault=1 + proj=0 inside proj");
        assert_proposal_case(&r_p0, other_place, true, "vault=1 + proj=0 outside proj");

        // 3. Vault max_hops = 0: 1-hop d1 denied everywhere while 0-hop ord remains admitted.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Vault,
                Value::Int(0),
            )
            .expect("vault max_hops = 0"),
            "vault-mh-0",
        );
        let r_v0 = make_live_read();
        assert_proposal_case(&r_v0, proj_place, false, "vault=0 inside proj");
        assert_proposal_case(&r_v0, other_place, false, "vault=0 outside proj");
    }

    #[test]
    fn judge_ruling_max_hops_chokepoint_delegate_parents_stand_live_and_pause_walk() {
        use core_decls::setting::SettingPlace;
        use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
        use core_grant::{Giver, Grant, GrantState};
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        core.keys
            .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                if decl.name == core_decls::grant::keys::MAX_HOPS {
                    decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                } else {
                    decl
                }
            }));
        let tables = Arc::new(put_together(&core, &[]).expect("tables"));
        let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "ord", "d1", "d2", "h_chain"], &["agent_root"]);
        let ann_p = p.person("ann");
        let ord_p = p.person("ord");
        let d1_p = p.person("d1");
        let d2_p = p.person("d2");
        let h_chain_p = p.person("h_chain");
        let agent_root_p = p.person("agent_root");

        let w_b = world("b");
        let proj_pid = ProjectId(id("mh-dp-proj"));
        let other_pid = ProjectId(id("mh-dp-other"));
        let proj_place = Place {
            project: Axis::One(proj_pid.0),
            ..w_b
        };
        let other_place = Place {
            project: Axis::One(other_pid.0),
            ..w_b
        };
        let vault_place = core_vault::log::log_place();

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("mh-dp-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit");

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        for (pid, place, tag) in [
            (proj_pid, proj_place, "mh-dp-proj"),
            (other_pid, other_place, "mh-dp-other"),
        ] {
            let rev = SignedRevision::unsigned(
                Revision {
                    project: pid,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: Seats {
                        lead: None,
                        board: Vec::new(),
                        members: vec![ann_p],
                        parents: Vec::new(),
                    },
                    goal: None,
                    home_room: id(tag),
                    place,
                    slice: Slice::whole(),
                    at: Moment(10),
                },
                ann_p,
            );
            apply(
                core_project::moves::receive(&store.snapshot(), &rev, &handed).expect("proj"),
                tag,
            );
        }

        // Part A: `delegate_parents_stand_live` enforces live `max_hops_in_force` (Vault and per-project).
        let g_ord_id = p.give(
            Holder::person(ord_p),
            &[powers::READ, powers::GIVE],
            Reach::At(w_b),
        );
        let g_d1_act = p
            .fold(
                "ord",
                act_kinds::GIVE,
                payload(&Give {
                    holder: Holder::person(d1_p),
                    role: None,
                    powers: [powers::READ].into_iter().collect(),
                    reach: Reach::At(w_b),
                    kind: GrantKind::Delegate {
                        ends: Moment(10_000),
                    },
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .expect("d1 delegate");
        let g_d1_id = GrantId::of(&[&g_d1_act.0.to_stored()]);
        let g_d2_id = GrantId::of(&[b"mh-dp-d2-hop2"]);
        let part_a_grants = {
            let (gs, mut gw) = Store::open_in_memory();
            gw.set_kinds(&tables.kinds).expect("kinds");
            let mut batch = Batch::new();
            for (g, state) in p.grants.all() {
                batch = batch.put(Draft::of(
                    RowKey::by_id(TABLE_GRANT, g.id.0),
                    KIND_GRANT,
                    vault_place,
                    &GrantRow::vault(g.clone(), state),
                ));
            }
            let g_d2 = Grant::new(
                g_d2_id,
                Holder::person(d2_p),
                None,
                [powers::READ].into_iter().collect(),
                Reach::At(w_b),
                Giver::Person(d1_p),
                Some(g_d1_id),
                GrantKind::Delegate {
                    ends: Moment(9_000),
                },
            );
            batch = batch.put(Draft::of(
                RowKey::by_id(TABLE_GRANT, g_d2.id.0),
                KIND_GRANT,
                vault_place,
                &GrantRow::vault(g_d2, GrantState::Standing),
            ));
            gw.apply(Change::from_batch(batch, &stamp))
                .expect("apply part A grants");
            part_from_rows(&gs.snapshot()).0
        };

        let make_read = |grants: &GrantPart, recording: u64| {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = p.people.clone().into();
            folded.grant = grants.clone().into();
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: Times {
                    recording: Moment(recording),
                    authority: Moment(50),
                },
            }
        };

        let check_stand = |read: &ReadState, gid: GrantId, place: Place| -> bool {
            let chain = parent_chain_of(read, &place).expect("chain");
            let (g, _) = read.folded.grant.grant(&gid).expect("grant exists");
            delegate_parents_stand_live(read, g, &Reach::At(place), &chain, &Value::Absent, |_| {
                true
            })
        };

        // 1. Vault max_hops = 0: rejects 1-hop & 2-hop delegates; 0-hop passes.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Vault,
                Value::Int(0),
            )
            .expect("vault max_hops = 0"),
            "vault-mh-0",
        );
        let r0 = make_read(&part_a_grants, 50);
        assert!(check_stand(&r0, g_ord_id, proj_place));
        assert!(!check_stand(&r0, g_d1_id, proj_place));
        assert!(!check_stand(&r0, g_d2_id, proj_place));

        // 2. Vault max_hops = 1: accepts 1-hop delegate, rejects 2-hop delegate.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Vault,
                Value::Int(1),
            )
            .expect("vault max_hops = 1"),
            "vault-mh-1",
        );
        let r1 = make_read(&part_a_grants, 50);
        assert!(check_stand(&r1, g_ord_id, proj_place));
        assert!(check_stand(&r1, g_d1_id, proj_place));
        assert!(!check_stand(&r1, g_d2_id, proj_place));

        // 3. Per-project max_hops = 0 on `proj_pid`: rejects 1-hop inside `proj_place`, accepts outside.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Project(proj_pid.0),
                Value::Int(0),
            )
            .expect("proj max_hops = 0"),
            "proj-mh-0",
        );
        let r_proj0 = make_read(&part_a_grants, 50);
        assert!(check_stand(&r_proj0, g_ord_id, proj_place));
        assert!(!check_stand(&r_proj0, g_d1_id, proj_place));
        assert!(check_stand(&r_proj0, g_d1_id, other_place));
        assert!(!check_stand(&r_proj0, g_d2_id, other_place));

        // Part B: 10-hop chain (> 8) rooted at a paused Agent ancestor + synthetic 2-node cycle.
        let mut synthetic_grants = Vec::new();
        let root_id = GrantId::of(&[b"mh-pause-root-0"]);
        let root_grant = Grant::new(
            root_id,
            Holder::person(agent_root_p),
            None,
            [powers::READ, powers::GIVE].into_iter().collect(),
            Reach::Vault,
            Giver::Person(ann_p),
            None,
            GrantKind::Ordinary,
        );
        synthetic_grants.push(root_grant);
        let mut prev_id = root_id;
        for hop in 1u32..=10 {
            let gid = GrantId::of(&[b"mh-pause-hop", &hop.to_le_bytes()]);
            synthetic_grants.push(Grant::new(
                gid,
                Holder::person(h_chain_p),
                None,
                [powers::READ, powers::GIVE].into_iter().collect(),
                Reach::Vault,
                Giver::Person(h_chain_p),
                Some(prev_id),
                GrantKind::Delegate {
                    ends: Moment(10_000),
                },
            ));
            prev_id = gid;
        }
        let deep_id = prev_id;

        let cyc_a_id = GrantId::of(&[b"mh-cycle-a"]);
        let cyc_b_id = GrantId::of(&[b"mh-cycle-b"]);
        synthetic_grants.push(Grant::new(
            cyc_a_id,
            Holder::person(h_chain_p),
            None,
            [powers::READ].into_iter().collect(),
            Reach::Vault,
            Giver::Person(h_chain_p),
            Some(cyc_b_id),
            GrantKind::Delegate {
                ends: Moment(10_000),
            },
        ));
        synthetic_grants.push(Grant::new(
            cyc_b_id,
            Holder::person(h_chain_p),
            None,
            [powers::READ].into_iter().collect(),
            Reach::Vault,
            Giver::Person(h_chain_p),
            Some(cyc_a_id),
            GrantKind::Delegate {
                ends: Moment(10_000),
            },
        ));

        let (gs, mut gw) = Store::open_in_memory();
        gw.set_kinds(&tables.kinds).expect("kinds");
        let mut gbatch = Batch::new();
        for g in &synthetic_grants {
            gbatch = gbatch.put(Draft::of(
                RowKey::by_id(TABLE_GRANT, g.id.0),
                KIND_GRANT,
                vault_place,
                &GrantRow::vault(g.clone(), GrantState::Standing),
            ));
        }
        gw.apply(Change::from_batch(gbatch, &stamp))
            .expect("apply synthetic grants");
        let synthetic_part = part_from_rows(&gs.snapshot()).0;

        // Record last_use on `root_id` (depth 10 ancestor) at t = 10, raise Vault max_hops = 20.
        apply(
            Batch::new().put(core_grant::access::last_use_row(root_id, Moment(10), &w_b)),
            "last-use-root",
        );
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Vault,
                Value::Int(20),
            )
            .expect("vault max_hops = 20"),
            "vault-mh-20",
        );

        let r_paused = make_read(&synthetic_part, 200);
        let (g_deep, _) = r_paused.folded.grant.grant(&deep_id).expect("g_deep");
        assert!(
            grant_chain_may_pause(&r_paused, g_deep),
            "grant_chain_may_pause must walk past depth 8 to detect agent ancestor at depth 10"
        );
        let pause_err = grant_chain_not_paused(&r_paused, g_deep, &Value::Int(50))
            .expect_err("paused agent ancestor at depth 10 must be detected");
        assert_eq!(pause_err.word, core_grant::words::PAUSED);

        // Fresh last_use (recording = 40 -> 40 - 10 = 30 < 50) passes cleanly.
        let r_fresh = make_read(&synthetic_part, 40);
        let (g_deep_fresh, _) = r_fresh.folded.grant.grant(&deep_id).expect("g_deep");
        grant_chain_not_paused(&r_fresh, g_deep_fresh, &Value::Int(50))
            .expect("unpaused 10-hop chain must pass");

        // Cycle safety: all three walkers terminate cleanly on a 2-node cycle even with max_hops = 20.
        let (g_cyc, _) = r_paused.folded.grant.grant(&cyc_a_id).expect("g_cyc");
        assert!(
            !grant_chain_may_pause(&r_paused, g_cyc),
            "grant_chain_may_pause must terminate cleanly on a cycle"
        );
        grant_chain_not_paused(&r_paused, g_cyc, &Value::Int(50))
            .expect("grant_chain_not_paused must terminate cleanly on a cycle");
        assert!(
            !delegate_parents_stand_live(
                &r_paused,
                g_cyc,
                &Reach::Vault,
                &ParentChain::default(),
                &Value::Absent,
                |_| true
            ),
            "delegate_parents_stand_live must reject and terminate cleanly on a cycle"
        );
    }

    #[test]
    fn judge_ruling_max_hops_chokepoint_folded_pin_and_fail_closed_parity() {
        use core_decls::grant::act_power_name;
        use core_decls::setting::{ChangeSigner, Loss, SettingPlace};
        use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
        use core_grant::{ActPowerDescriptor, Giver, Grant, GrantState};
        use core_project::{Handed, Revision, RevisionKind, Seats, SignedRevision, Slice};

        let mut core = core_declaration();
        core.kinds.extend(core_project::kinds());
        core.kinds.extend(core_grant::kinds());
        core.keys
            .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                if decl.name == core_decls::grant::keys::MAX_HOPS {
                    decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                } else {
                    decl
                }
            }));
        let tables = Arc::new(put_together(&core, &[notes()]).expect("tables"));
        let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");

        let mut p = People::new(&["ann", "ord", "d1", "d2"], &[]);
        let ann_p = p.person("ann");
        let ord_h = p.holder("ord");
        let d1_p = p.person("d1");
        let d1_h = p.holder("d1");
        let d2_h = p.holder("d2");

        let w_b = world("b");
        let parent_pid = ProjectId(id("mh-pin-parent"));
        let child_pid = ProjectId(id("mh-pin-child"));
        let parent_place = Place {
            project: Axis::One(parent_pid.0),
            ..w_b
        };
        let child_place = Place {
            project: Axis::One(child_pid.0),
            ..w_b
        };
        let vault_place = core_vault::log::log_place();

        let stamp = Stamp {
            who: ann_p.0,
            when: Moment(10),
            basis: id("mh-pin-setup"),
            machine: id("this machine"),
        };
        let mut apply = |b: Batch, tag: &str| {
            write
                .apply(Change::from_batch(
                    b,
                    &Stamp {
                        basis: id(tag),
                        ..stamp
                    },
                ))
                .expect("apply batch");
        };
        apply(core_setting::first_commit(&tables.keys), "first-commit");

        let handed = Handed::from_grant(&p.people, &p.grants, false);
        let parent_rev = SignedRevision::unsigned(
            Revision {
                project: parent_pid,
                kind: RevisionKind::Birth,
                follows: None,
                seats: Seats {
                    lead: None,
                    board: Vec::new(),
                    members: vec![ann_p],
                    parents: Vec::new(),
                },
                goal: None,
                home_room: id("mh-pin-parent-home"),
                place: parent_place,
                slice: Slice::whole(),
                at: Moment(10),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &parent_rev, &handed)
                .expect("parent proj"),
            "mh-pin-parent",
        );
        let child_rev = SignedRevision::unsigned(
            Revision {
                project: child_pid,
                kind: RevisionKind::Birth,
                follows: None,
                seats: Seats {
                    lead: None,
                    board: Vec::new(),
                    members: vec![ann_p],
                    parents: vec![parent_pid],
                },
                goal: None,
                home_room: id("mh-pin-child-home"),
                place: child_place,
                slice: Slice::whole(),
                at: Moment(11),
            },
            ann_p,
        );
        apply(
            core_project::moves::receive(&store.snapshot(), &child_rev, &handed)
                .expect("child proj"),
            "mh-pin-child",
        );

        let verb = n("notes.send");
        let branch_power = act_power_name(verb.as_str()).expect("act power name");
        let desc = ActPowerDescriptor::new(
            n("notes"),
            Some([9u8; 32]),
            verb.clone(),
            verb,
            branch_power.clone(),
            None,
            BTreeSet::new(),
            true,
            Some(Loss::SecretLeaving),
        )
        .expect("descriptor");

        // 0-hop `ord`, 1-hop `d1`, 2-hop `d2` all carry both ordinary `powers::READ` and act power `branch_power`.
        p.give(
            ord_h,
            &[powers::READ, powers::GIVE, branch_power.clone()],
            Reach::At(w_b),
        );
        let g_d1_act = p
            .fold(
                "ord",
                act_kinds::GIVE,
                payload(&Give {
                    holder: d1_h,
                    role: None,
                    powers: [powers::READ, branch_power.clone()].into_iter().collect(),
                    reach: Reach::At(w_b),
                    kind: GrantKind::Delegate {
                        ends: Moment(10_000),
                    },
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            )
            .expect("ord -> d1");
        let g_d1_id = GrantId::of(&[&g_d1_act.0.to_stored()]);
        let g_d2_id = GrantId::of(&[b"mh-pin-d2-hop2"]);
        let grants = {
            let (gs, mut gw) = Store::open_in_memory();
            gw.set_kinds(&tables.kinds).expect("kinds");
            let mut batch = Batch::new();
            for (g, state) in p.grants.all() {
                batch = batch.put(Draft::of(
                    RowKey::by_id(TABLE_GRANT, g.id.0),
                    KIND_GRANT,
                    vault_place,
                    &GrantRow::vault(g.clone(), state),
                ));
            }
            let g_d2 = Grant::new(
                g_d2_id,
                d2_h,
                None,
                [powers::READ, branch_power.clone()].into_iter().collect(),
                Reach::At(w_b),
                Giver::Person(d1_p),
                Some(g_d1_id),
                GrantKind::Delegate {
                    ends: Moment(9_000),
                },
            );
            batch = batch.put(Draft::of(
                RowKey::by_id(TABLE_GRANT, g_d2.id.0),
                KIND_GRANT,
                vault_place,
                &GrantRow::vault(g_d2, GrantState::Standing),
            ));
            gw.apply(Change::from_batch(batch, &stamp))
                .expect("apply parity grants");
            part_from_rows(&gs.snapshot()).0
        };

        // Synthetic unrefreshed `Folded::empty()` falls back to `folded.grant.policy().max_hops`.
        let mut unrefreshed = Folded::empty();
        unrefreshed.grant = grants.clone().into();
        assert_eq!(
            unrefreshed.max_hops_in_force(&tables.keys, &ParentChain::alone(child_place)),
            unrefreshed.grant.policy().max_hops
        );

        let make_refreshed_read = || {
            let snapshot = store.snapshot();
            let mut folded = Folded::empty();
            folded.people = p.people.clone().into();
            folded.grant = grants.clone().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.store_seq = snapshot.seq();
            folded.refresh_role_table(&snapshot, &tables.keys);
            ReadState {
                snapshot,
                folded: Arc::new(folded),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        };

        let assert_parity = |read: &ReadState,
                             place: Place,
                             expect_hops: usize,
                             expect_d1: bool,
                             expect_d2: bool,
                             label: &str| {
            let chain = parent_chain_of(read, &place).expect("chain");
            let reach = Reach::At(place);
            let rt_val = read.folded.role_value();
            let rt_tbl = read.folded.role_table();
            let auth = read.times.authority;

            assert_eq!(
                max_hops_in_force(read, &chain),
                expect_hops,
                "{label}: ReadState::max_hops_in_force mismatch"
            );
            assert_eq!(
                read.folded.max_hops_in_force(&read.tables.keys, &chain),
                expect_hops,
                "{label}: Folded::max_hops_in_force mismatch"
            );
            assert_eq!(
                grant_with_max_hops(read, &chain).policy().max_hops,
                expect_hops,
                "{label}: grant_with_max_hops policy mismatch"
            );
            assert_eq!(
                grant_with_max_hops_folded(&read.folded, &read.tables.keys, &chain)
                    .policy()
                    .max_hops,
                expect_hops,
                "{label}: grant_with_max_hops_folded policy mismatch"
            );

            for (holder, expect, name) in [
                (ord_h, true, "ord"),
                (d1_h, expect_d1, "d1"),
                (d2_h, expect_d2, "d2"),
            ] {
                assert_eq!(
                    matches!(
                        judge_with_max_hops(read, &holder, &powers::READ, &reach, rt_val, &chain),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_with_max_hops({name}) mismatch"
                );
                assert_eq!(
                    matches!(
                        judge_with_max_hops_folded(
                            &read.folded,
                            &read.tables.keys,
                            &holder,
                            &powers::READ,
                            &reach,
                            rt_val,
                            &chain,
                            auth,
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_with_max_hops_folded({name}) mismatch"
                );
                assert_eq!(
                    matches!(
                        judge_with_table_max_hops(
                            read,
                            &holder,
                            &powers::READ,
                            &reach,
                            rt_tbl,
                            &chain
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_with_table_max_hops({name}) mismatch"
                );
                assert_eq!(
                    matches!(
                        judge_with_table_max_hops_folded(
                            &read.folded,
                            &read.tables.keys,
                            &holder,
                            &powers::READ,
                            &reach,
                            rt_tbl,
                            &chain,
                            auth,
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_with_table_max_hops_folded({name}) mismatch"
                );
                assert_eq!(
                    matches!(
                        judge_all_with_table_max_hops(
                            read,
                            &[ord_h, holder],
                            &powers::READ,
                            &reach,
                            rt_tbl,
                            &chain
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_all_with_table_max_hops([ord, {name}]) mismatch"
                );
                assert_eq!(
                    matches!(
                        judge_all_with_table_max_hops_folded(
                            &read.folded,
                            &read.tables.keys,
                            &[ord_h, holder],
                            &powers::READ,
                            &reach,
                            rt_tbl,
                            &chain,
                            auth,
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_all_with_table_max_hops_folded([ord, {name}]) mismatch"
                );

                let act_query = core_grant::ActPowerQuery {
                    descriptor: &desc,
                    holder,
                    reach: &reach,
                    chain: &chain,
                    route: core_grant::ActPowerRoute::Direct {
                        direct_owner_eligible: false,
                        machine_reach: core_grant::AgentReach::Acts,
                        run_grants: None,
                    },
                    context: core_grant::ActPowerContext::Live {
                        authority_now: auth,
                        recording_now: read.times.recording,
                        pause_after: &Value::Absent,
                        last_use_of: &|_| None,
                    },
                    role_presets: None,
                };
                assert_eq!(
                    judge_act_power_with_max_hops(read, &chain, &act_query).is_allowed(),
                    expect,
                    "{label}: judge_act_power_with_max_hops({name}) mismatch"
                );
                assert_eq!(
                    judge_act_power_with_max_hops_folded(
                        &read.folded,
                        &read.tables.keys,
                        &chain,
                        &act_query
                    )
                    .is_allowed(),
                    expect,
                    "{label}: judge_act_power_with_max_hops_folded({name}) mismatch"
                );
            }

            assert_eq!(
                matches!(
                    judge_under_with_max_hops(
                        read,
                        g_d1_id,
                        &d1_h,
                        &powers::READ,
                        &reach,
                        rt_tbl,
                        &chain
                    ),
                    Verdict::Yes(_)
                ),
                expect_d1,
                "{label}: judge_under_with_max_hops(d1) mismatch"
            );
            assert_eq!(
                matches!(
                    judge_under_with_max_hops(
                        read,
                        g_d2_id,
                        &d2_h,
                        &powers::READ,
                        &reach,
                        rt_tbl,
                        &chain
                    ),
                    Verdict::Yes(_)
                ),
                expect_d2,
                "{label}: judge_under_with_max_hops(d2) mismatch"
            );
        };

        // 1. Vault max_hops = 1.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Vault,
                Value::Int(1),
            )
            .expect("vault = 1"),
            "vault-1",
        );
        let r1 = make_refreshed_read();
        assert_parity(&r1, parent_place, 1, true, false, "vault=1 at parent");
        assert_parity(&r1, child_place, 1, true, false, "vault=1 at child");

        // 2. Stricter parent project max_hops = 0 tightens both parent and child.
        apply(
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Project(parent_pid.0),
                Value::Int(0),
            )
            .expect("parent = 0"),
            "parent-0",
        );
        let r2 = make_refreshed_read();
        assert_parity(&r2, parent_place, 0, false, false, "parent=0 at parent");
        assert_parity(&r2, child_place, 0, false, false, "parent=0 at child");

        // 3. Narrower child project Pin max_hops = 2 releases the wider parent=0 / Vault=1 ceilings.
        apply(
            core_setting::pin_as(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Project(child_pid.0),
                Value::Int(2),
                ChangeSigner::Owner,
                None,
            )
            .expect("child pin = 2"),
            "child-pin-2",
        );
        let r3 = make_refreshed_read();
        assert_parity(&r3, parent_place, 0, false, false, "child pin=2 at parent");
        assert_parity(&r3, child_place, 2, true, true, "child pin=2 at child");

        // 4. Lost default row (after clearing value/pin rows so the default is consulted): SG-2
        //    fails closed to 0 on BOTH `Folded::max_hops_in_force` and `max_hops_in_force(read)`.
        apply(
            core_setting::clear_pin_as(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Project(child_pid.0),
                ChangeSigner::Owner,
                None,
            )
            .expect("clear child pin"),
            "clear-child-pin",
        );
        apply(
            core_setting::clear_as(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Project(parent_pid.0),
                ChangeSigner::Owner,
                None,
            )
            .expect("clear parent val"),
            "clear-parent-val",
        );
        apply(
            core_setting::clear_as(
                &store.snapshot(),
                &tables.keys,
                &core_decls::grant::keys::MAX_HOPS,
                SettingPlace::Vault,
                ChangeSigner::Owner,
                None,
            )
            .expect("clear vault val"),
            "clear-vault-val",
        );
        let default_key = core_setting::default_row_key(&core_decls::grant::keys::MAX_HOPS);
        apply(Batch::new().delete(default_key.clone()), "delete-default");
        let r_lost = make_refreshed_read();
        assert_parity(&r_lost, child_place, 0, false, false, "lost default row");

        // 5. Unreadable (corrupt) default row: SG-2 fails closed to 0 on BOTH paths.
        apply(
            Batch::new().put(Draft {
                key: default_key,
                kind: core_setting::KIND_DEFAULT,
                place: core_vault::log::log_place(),
                body: b"corrupt-default-bytes".to_vec(),
                readers: None,
            }),
            "corrupt-default",
        );
        let r_bad = make_refreshed_read();
        assert_parity(&r_bad, child_place, 0, false, false, "unreadable default");

        // 6. When MAX_HOPS is absent from `keys`, `refresh_role_table` clears captured rows and
        //    falls back to `folded.grant.policy().max_hops`.
        let mut f_absent = (*r_bad.folded).clone();
        let empty_keys = core_setting::KeyTable::empty();
        f_absent.refresh_role_table(&r_bad.snapshot, &empty_keys);
        assert_eq!(
            f_absent.max_hops_in_force(&empty_keys, &ParentChain::alone(child_place)),
            f_absent.grant.policy().max_hops
        );
    }

    struct RootedMaxHopsHarness {
        tables: Arc<Tables>,
        verbs: Arc<VerbTable>,
        store: Store,
        write: core_store::WriteHandle,
        folded: Folded,
        ks: Keystore,
        seq: BTreeMap<core_secret::PublicKey, u64>,
        vault: core_vault::VaultId,
        owner_key: KeyHandle,
        ord_h: Holder,
        d1_h: Holder,
        d2_h: Holder,
        g_d1_id: GrantId,
        g_d2_id: GrantId,
        w_b: Place,
        parent_pid: ProjectId,
        child_pid: ProjectId,
        parent_place: Place,
        child_place: Place,
        desc: core_grant::ActPowerDescriptor,
    }

    impl RootedMaxHopsHarness {
        fn new(tag_prefix: &str) -> Self {
            use core_decls::grant::act_power_name;
            use core_decls::setting::Loss;
            use core_grant::ActPowerDescriptor;
            use core_people::PersonKind;
            use core_people::acts::{
                Admitted, KIND_KEY_ENROLLED, KIND_PERSON_ADMITTED, KeyClass, KeyEnrolment,
                PURPOSE_KEY_POSSESSION, possession_message,
            };
            use core_project::{Revision, RevisionKind, Seats, SignedRevision, Slice};
            use core_vault::{RootedBy, vault_id_of};

            let mut core = core_declaration();
            core.kinds.extend(core_vault::kinds());
            core.kinds.extend(core_people::kinds());
            core.kinds.extend(core_machine::kinds());
            core.kinds.extend(core_grant::kinds());
            core.kinds.extend(core_project::kinds());
            core.keys
                .extend(core_grant::access::setting_keys().into_iter().map(|decl| {
                    if decl.name == core_decls::grant::keys::MAX_HOPS {
                        decl.at(&[PlaceKind::Vault, PlaceKind::Project])
                    } else {
                        decl
                    }
                }));
            let tables = Arc::new(put_together(&core, &[notes()]).expect("tables"));
            let verbs = Arc::new(VerbTable::from_rows(BTreeMap::new()));
            let (store, mut write) = Store::open_in_memory();
            write.set_kinds(&tables.kinds).expect("kinds set");

            let owner_p = PersonId::of(&[tag_prefix.as_bytes(), b":owner"]);
            let ord_p = PersonId::of(&[tag_prefix.as_bytes(), b":ord"]);
            let mid_p = PersonId::of(&[tag_prefix.as_bytes(), b":mid"]);
            let d1_p = PersonId::of(&[tag_prefix.as_bytes(), b":d1"]);
            let d2_p = PersonId::of(&[tag_prefix.as_bytes(), b":d2"]);

            let w_b = world("b");
            let parent_pid = ProjectId(id(&format!("{tag_prefix}-parent")));
            let child_pid = ProjectId(id(&format!("{tag_prefix}-child")));
            let parent_place = Place {
                project: Axis::One(parent_pid.0),
                ..w_b
            };
            let child_place = Place {
                project: Axis::One(child_pid.0),
                ..w_b
            };
            let vault_place = core_vault::log::log_place();

            let base_stamp = Stamp {
                who: owner_p.0,
                when: Moment(1),
                basis: id(&format!("{tag_prefix}-init")),
                machine: id("this machine"),
            };
            let apply_raw = |write: &mut core_store::WriteHandle, batch: Batch, tag: &str| {
                write
                    .apply(Change::from_batch(
                        batch,
                        &Stamp {
                            basis: id(&format!("{tag_prefix}-{tag}")),
                            ..base_stamp
                        },
                    ))
                    .expect("apply raw setup batch")
            };

            apply_raw(
                &mut write,
                core_setting::first_commit(&tables.keys),
                "first-commit",
            );
            apply_raw(
                &mut write,
                core_people::person::first_person(owner_p, PersonKind::Human, "owner", w_b),
                "first-person",
            );
            let pre_people = core_people::person::part_from_rows(&store.snapshot());
            let (_pre_grants, fg_batch) = core_grant::rows::first_commit(
                owner_p,
                vec![],
                [1; 32],
                &vault_place,
                id(&format!("{tag_prefix}-fg")),
                &pre_people,
            )
            .expect("first grants");
            apply_raw(&mut write, fg_batch, "first-grants");

            let mut ks = Keystore::in_memory();
            let mut seq: BTreeMap<core_secret::PublicKey, u64> = BTreeMap::new();
            let gen_key = |ks: &mut Keystore| {
                let h = ks.generate();
                let p = ks.public(&h).expect("public key");
                (h, p)
            };
            let (owner_key, owner_pub) = gen_key(&mut ks);
            let (recovery_key, recovery_pub) = gen_key(&mut ks);
            let (_kit_key, kit_pub) = gen_key(&mut ks);
            let (machine_key, _machine_pub) = gen_key(&mut ks);
            let (ord_key, ord_pub) = gen_key(&mut ks);
            let (mid_key, mid_pub) = gen_key(&mut ks);

            let first_body = core_vault::start::first_act_body(
                owner_pub,
                [3; 32],
                RootedBy::OwnerKey,
                Moment(1),
            );
            let first_act = SignedAct::sign(first_body, &ks, &owner_key).expect("sign first act");
            seq.insert(owner_pub, 1);
            let vault = vault_id_of(&first_act);

            let admit_owner = core_people::person::rooting_admissions(&pre_people).remove(0);
            let enrol_owner = core_people::keys::enrol_key(
                &pre_people,
                owner_p,
                owner_pub,
                KeyClass::Device,
                None,
            )
            .expect("enrol owner");
            let rec_poss = ks
                .sign(
                    &recovery_key,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(Some(vault), owner_p, recovery_pub, KeyClass::RecoveryRoot),
                )
                .expect("recovery possession");
            let root_rec = core_people::keys::set_recovery_root_keys(
                &pre_people,
                owner_p,
                recovery_pub,
                Some(kit_pub),
                Some(rec_poss),
            )
            .expect("recovery root");
            let mach_prof = core_machine::pairing::first_machine_draft(
                &ks,
                &machine_key,
                vault,
                owner_p,
                MachineClass::Yours,
            )
            .expect("machine profile");
            let fg_payload = payload(&FirstGrants {
                first_person: owner_p,
                defaults: vec![],
                build_table: [9; 32],
            });

            let verb = n("notes.send");
            let branch_power = act_power_name(verb.as_str()).expect("act power name");
            let desc = ActPowerDescriptor::new(
                n("notes"),
                Some([9u8; 32]),
                verb.clone(),
                verb,
                branch_power.clone(),
                None,
                BTreeSet::new(),
                true,
                Some(Loss::SecretLeaving),
            )
            .expect("descriptor");

            let initial_cx_read = ReadState {
                snapshot: store.snapshot(),
                folded: Arc::new(Folded::empty()),
                tables: tables.clone(),
                verbs: verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            };
            let folded = Folded::from_rows(
                &initial_cx_read.snapshot,
                &crate::folded::FoldContext::of(&initial_cx_read),
            )
            .expect("initial from_rows");

            let mut h = Self {
                tables,
                verbs,
                store,
                write,
                folded,
                ks,
                seq,
                vault,
                owner_key,
                ord_h: Holder::person(ord_p),
                d1_h: Holder::person(d1_p),
                d2_h: Holder::person(d2_p),
                g_d1_id: GrantId::of(&[b"placeholder"]),
                g_d2_id: GrantId::of(&[b"placeholder"]),
                w_b,
                parent_pid,
                child_pid,
                parent_place,
                child_place,
                desc,
            };

            // Fold and commit Start A rooting acts.
            h.commit_act(&first_act);
            for (kind, body_bytes) in [
                (admit_owner.kind, admit_owner.payload),
                (act_kinds::FIRST_GRANTS, fg_payload),
                (enrol_owner.kind, enrol_owner.payload),
                (root_rec.kind, root_rec.payload),
                (mach_prof.kind, mach_prof.payload),
            ] {
                let act = h.sign_next(&h.owner_key.clone(), kind, body_bytes);
                h.commit_act(&act);
            }
            assert!(h.folded.rooted, "harness vault must be rooted");

            // Create cryptographically signed parent -> child project revisions in the rooted vault.
            let parent_rev = SignedRevision::sign(
                Revision {
                    project: parent_pid,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: Seats {
                        lead: None,
                        board: Vec::new(),
                        members: vec![owner_p],
                        parents: Vec::new(),
                    },
                    goal: None,
                    home_room: id(&format!("{tag_prefix}-parent-home")),
                    place: parent_place,
                    slice: Slice::whole(),
                    at: Moment(20),
                },
                owner_p,
                &h.ks,
                &h.owner_key,
            )
            .expect("sign parent project revision");
            let parent_batch = core_project::moves::receive(
                &h.store.snapshot(),
                &parent_rev,
                &crate::fold::project_handed(&h.folded),
            )
            .expect("receive parent project");
            apply_raw(&mut h.write, parent_batch, "parent-proj");

            let child_rev = SignedRevision::sign(
                Revision {
                    project: child_pid,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: Seats {
                        lead: None,
                        board: Vec::new(),
                        members: vec![owner_p],
                        parents: vec![parent_pid],
                    },
                    goal: None,
                    home_room: id(&format!("{tag_prefix}-child-home")),
                    place: child_place,
                    slice: Slice::whole(),
                    at: Moment(21),
                },
                owner_p,
                &h.ks,
                &h.owner_key,
            )
            .expect("sign child project revision");
            let child_batch = core_project::moves::receive(
                &h.store.snapshot(),
                &child_rev,
                &crate::fold::project_handed(&h.folded),
            )
            .expect("receive child project");
            apply_raw(&mut h.write, child_batch, "child-proj");

            // Admit ord, mid, d1, d2 and enrol device keys for ord and mid.
            for person in [ord_p, mid_p, d1_p, d2_p] {
                let act = h.sign_next(
                    &h.owner_key.clone(),
                    KIND_PERSON_ADMITTED,
                    postcard::to_allocvec(&Admitted {
                        person,
                        kind: PersonKind::Human,
                        invitation: None,
                        rooting: false,
                        first: false,
                    })
                    .expect("encode Admitted"),
                );
                h.commit_act(&act);
            }
            for (person, key, pub_key) in [(ord_p, &ord_key, ord_pub), (mid_p, &mid_key, mid_pub)] {
                let poss =
                    h.ks.sign(
                        key,
                        PURPOSE_KEY_POSSESSION,
                        &possession_message(Some(h.vault), person, pub_key, KeyClass::Device),
                    )
                    .expect("enrol possession");
                let act = h.sign_next(
                    &h.owner_key.clone(),
                    KIND_KEY_ENROLLED,
                    postcard::to_allocvec(&KeyEnrolment {
                        person,
                        key: pub_key,
                        class: KeyClass::Device,
                        possession: Some(poss),
                    })
                    .expect("encode KeyEnrolment"),
                );
                h.commit_act(&act);
            }

            // 0-hop Ordinary Grant: owner -> ord.
            let g_ord = h.sign_next(
                &h.owner_key.clone(),
                act_kinds::GIVE,
                payload(&Give {
                    holder: h.ord_h,
                    role: None,
                    powers: [powers::READ, powers::GIVE, branch_power.clone()]
                        .into_iter()
                        .collect(),
                    reach: Reach::At(h.w_b),
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            );
            let g_ord_id = GrantId::of(&[&g_ord.id().0.to_stored()]);
            h.commit_act(&g_ord);

            // 1-hop Delegate Grant: ord -> d1.
            let g_d1 = h.sign_next(
                &ord_key,
                act_kinds::GIVE,
                payload(&Give {
                    holder: h.d1_h,
                    role: None,
                    powers: [powers::READ, branch_power.clone()].into_iter().collect(),
                    reach: Reach::At(h.w_b),
                    kind: GrantKind::Delegate {
                        ends: Moment(10_000),
                    },
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            );
            h.g_d1_id = GrantId::of(&[&g_d1.id().0.to_stored()]);
            h.commit_act(&g_d1);

            // 1-hop Bound Ordinary Grant (ord -> mid) + 2-hop Delegate Grant (mid -> d2).
            let g_mid = h.sign_next(
                &ord_key,
                act_kinds::GIVE_V2,
                payload(&core_grant::GiveV2 {
                    target: core_grant::GrantTarget::Direct(Holder::person(mid_p)),
                    powers: [powers::READ, powers::GIVE, branch_power.clone()]
                        .into_iter()
                        .collect(),
                    reach: Reach::At(h.w_b),
                    regime: core_grant::Regime::Bound {
                        sponsor_basis: g_ord_id,
                    },
                    authored_under: g_ord_id,
                    parents: BTreeSet::new(),
                    change_set_id: id(&format!("{tag_prefix}-mid-bound")),
                    kind: GrantKind::Ordinary,
                }),
            );
            h.commit_act(&g_mid);

            let g_d2 = h.sign_next(
                &mid_key,
                act_kinds::GIVE,
                payload(&Give {
                    holder: h.d2_h,
                    role: None,
                    powers: [powers::READ, branch_power].into_iter().collect(),
                    reach: Reach::At(h.w_b),
                    kind: GrantKind::Delegate {
                        ends: Moment(9_000),
                    },
                    line_maxima: BTreeMap::new(),
                    widens: None,
                }),
            );
            h.g_d2_id = GrantId::of(&[&g_d2.id().0.to_stored()]);
            h.commit_act(&g_d2);

            h
        }

        fn read(&self) -> ReadState {
            ReadState {
                snapshot: self.store.snapshot(),
                folded: Arc::new(self.folded.clone()),
                tables: self.tables.clone(),
                verbs: self.verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("this machine"),
                times: at(),
            }
        }

        fn sign_next(&mut self, key: &KeyHandle, kind: Name, body_bytes: Vec<u8>) -> SignedAct {
            let signer = self.ks.public(key).expect("signer pub");
            let seq = self.seq.entry(signer).or_insert(0);
            *seq += 1;
            let mut parents = core_vault::log::heads(&self.store.snapshot());
            parents.sort();
            let body = ActBody {
                vault: Some(self.vault),
                kind,
                payload: body_bytes,
                signer,
                seq: *seq,
                parents,
                at: Moment(10 + *seq),
                actor: None,
            };
            SignedAct::sign(body, &self.ks, key).expect("sign act")
        }

        fn fold_only(&self, act: &SignedAct) -> crate::fold::FoldStep {
            let step = crate::fold::fold_one(&self.read(), act).expect("fold_one");
            assert_eq!(
                step.outcome,
                crate::fold::FoldOutcome::Counted,
                "signed act {} must count",
                act.body.kind
            );
            step
        }

        fn commit_step(&mut self, step: crate::fold::FoldStep, tag: &str) {
            let done = self
                .write
                .apply(Change::from_batch(
                    step.batch,
                    &Stamp {
                        who: id("gate"),
                        when: Moment(50),
                        basis: id(tag),
                        machine: id("this machine"),
                    },
                ))
                .expect("commit step batch");
            self.folded = step.next;
            self.folded.store_seq = done.seq;
        }

        fn commit_act(&mut self, act: &SignedAct) {
            let step = self.fold_only(act);
            self.commit_step(step, &format!("commit-{}", act.id().0));
        }

        fn sign_setting_write(&mut self, write: core_setting::SlotWrite) -> SignedAct {
            let owner_key = self.owner_key.clone();
            let payload_bytes = core_setting::SettingActPayload {
                writes: vec![write],
            }
            .encode();
            self.sign_next(&owner_key, core_setting::ACT_SET, payload_bytes)
        }

        fn assert_folded_judges(
            &self,
            folded: &Folded,
            place: Place,
            chain: &ParentChain,
            expect_hops: usize,
            expect_d1: bool,
            expect_d2: bool,
            label: &str,
        ) {
            let reach = Reach::At(place);
            let rt_val = folded.role_value();
            let rt_tbl = folded.role_table();
            let times = at();
            assert_eq!(
                folded.max_hops_in_force(&self.tables.keys, chain),
                expect_hops,
                "{label}: Folded::max_hops_in_force mismatch"
            );
            assert_eq!(
                grant_with_max_hops_folded(folded, &self.tables.keys, chain)
                    .policy()
                    .max_hops,
                expect_hops,
                "{label}: grant_with_max_hops_folded policy mismatch"
            );
            for (holder, expect, name) in [
                (self.ord_h, true, "ord"),
                (self.d1_h, expect_d1, "d1"),
                (self.d2_h, expect_d2, "d2"),
            ] {
                assert_eq!(
                    matches!(
                        judge_with_max_hops_folded(
                            folded,
                            &self.tables.keys,
                            &holder,
                            &powers::READ,
                            &reach,
                            rt_val,
                            chain,
                            times.authority,
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_with_max_hops_folded({name}) mismatch"
                );
                assert_eq!(
                    matches!(
                        judge_with_table_max_hops_folded(
                            folded,
                            &self.tables.keys,
                            &holder,
                            &powers::READ,
                            &reach,
                            rt_tbl,
                            chain,
                            times.authority,
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_with_table_max_hops_folded({name}) mismatch"
                );
                assert_eq!(
                    matches!(
                        judge_all_with_table_max_hops_folded(
                            folded,
                            &self.tables.keys,
                            &[self.ord_h, holder],
                            &powers::READ,
                            &reach,
                            rt_tbl,
                            chain,
                            times.authority,
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_all_with_table_max_hops_folded({name}) mismatch"
                );
                let act_query = core_grant::ActPowerQuery {
                    descriptor: &self.desc,
                    holder,
                    reach: &reach,
                    chain,
                    route: core_grant::ActPowerRoute::Direct {
                        direct_owner_eligible: false,
                        machine_reach: core_grant::AgentReach::Acts,
                        run_grants: None,
                    },
                    context: core_grant::ActPowerContext::Live {
                        authority_now: times.authority,
                        recording_now: times.recording,
                        pause_after: &Value::Absent,
                        last_use_of: &|_| None,
                    },
                    role_presets: None,
                };
                assert_eq!(
                    judge_act_power_with_max_hops_folded(
                        folded,
                        &self.tables.keys,
                        chain,
                        &act_query
                    )
                    .is_allowed(),
                    expect,
                    "{label}: judge_act_power_with_max_hops_folded({name}) mismatch"
                );
            }
        }
    }

    #[test]
    fn max_hops_folded_setting_part_precommit_signed_tighten_override_and_pin() {
        use core_decls::setting::SettingPlace;
        use core_setting::{SlotId, SlotWrite};

        let mut h = RootedMaxHopsHarness::new("mh-precommit");
        let key = core_decls::grant::keys::MAX_HOPS;
        let vault_chain = ParentChain::alone(h.w_b);
        let parent_chain = parent_chain_of(&h.read(), &h.parent_place).expect("parent chain");
        let child_chain = parent_chain_of(&h.read(), &h.child_place).expect("child chain");

        // Initial default (8): both 1-hop d1 and 2-hop d2 are admitted.
        h.assert_folded_judges(
            &h.folded,
            h.child_place,
            &child_chain,
            8,
            true,
            true,
            "initial default=8",
        );

        // 1. Pre-commit signed Vault tightening 8 -> 0:
        //    step0.next was refreshed against the PRE-COMMIT view (before step0.batch is applied).
        let vault_slot = SlotId {
            key: key.clone(),
            place: SettingPlace::Vault,
        };
        let act_vault_0 = h.sign_setting_write(SlotWrite::set(
            key.clone(),
            SettingPlace::Vault,
            &Value::Int(0),
            h.folded.setting.heads(&vault_slot),
        ));
        let step_vault_0 = h.fold_only(&act_vault_0);
        // Sanity: the store still has NO committed TABLE_VALUE row yet (pre-commit snapshot reads 8).
        assert_eq!(
            value_in_force(&h.store.snapshot(), &h.tables.keys, &key, &ReadAt::vault())
                .expect("pre-commit store read")
                .value,
            Value::Int(8),
            "sanity: store is still pre-commit (8)"
        );
        // Immediately on step.next (BEFORE batch commit!), Vault=0 is live across all *_folded helpers!
        h.assert_folded_judges(
            &step_vault_0.next,
            h.w_b,
            &vault_chain,
            0,
            false,
            false,
            "pre-commit vault 8->0 at vault",
        );
        h.assert_folded_judges(
            &step_vault_0.next,
            h.child_place,
            &child_chain,
            0,
            false,
            false,
            "pre-commit vault 8->0 at child",
        );
        h.commit_step(step_vault_0, "commit-vault-0");

        // 2. Lift Vault to 1, then test pre-commit signed per-project override (parent = 0):
        let act_vault_1 = h.sign_setting_write(SlotWrite::set(
            key.clone(),
            SettingPlace::Vault,
            &Value::Int(1),
            h.folded.setting.heads(&vault_slot),
        ));
        let step_vault_1 = h.fold_only(&act_vault_1);
        h.assert_folded_judges(
            &step_vault_1.next,
            h.child_place,
            &child_chain,
            1,
            true,
            false,
            "pre-commit vault 0->1 at child",
        );
        h.commit_step(step_vault_1, "commit-vault-1");

        let parent_slot = SlotId {
            key: key.clone(),
            place: SettingPlace::Project(h.parent_pid.0),
        };
        let act_parent_0 = h.sign_setting_write(SlotWrite::set(
            key.clone(),
            SettingPlace::Project(h.parent_pid.0),
            &Value::Int(0),
            h.folded.setting.heads(&parent_slot),
        ));
        let step_parent_0 = h.fold_only(&act_parent_0);
        // Pre-commit store still has Vault=1 at parent_place.
        assert_eq!(
            value_in_force(
                &h.store.snapshot(),
                &h.tables.keys,
                &key,
                &ReadAt {
                    chain: parent_chain.clone(),
                    ..ReadAt::vault()
                }
            )
            .expect("pre-commit parent store read")
            .value,
            Value::Int(1)
        );
        // Immediately on step.next (BEFORE batch commit!), parent & child drop to 0 while Vault stays 1!
        h.assert_folded_judges(
            &step_parent_0.next,
            h.w_b,
            &vault_chain,
            1,
            true,
            false,
            "pre-commit parent=0 at vault",
        );
        h.assert_folded_judges(
            &step_parent_0.next,
            h.parent_place,
            &parent_chain,
            0,
            false,
            false,
            "pre-commit parent=0 at parent",
        );
        h.assert_folded_judges(
            &step_parent_0.next,
            h.child_place,
            &child_chain,
            0,
            false,
            false,
            "pre-commit parent=0 at child",
        );
        h.commit_step(step_parent_0, "commit-parent-0");

        // 3. Pre-commit signed child-project Pin (child pin = 2):
        let child_slot = SlotId {
            key: key.clone(),
            place: SettingPlace::Project(h.child_pid.0),
        };
        let act_child_pin_2 = h.sign_setting_write(SlotWrite::pin_set(
            key.clone(),
            SettingPlace::Project(h.child_pid.0),
            &Value::Int(2),
            h.folded.setting.pin_heads(&child_slot),
        ));
        let step_child_pin_2 = h.fold_only(&act_child_pin_2);
        // Pre-commit store still reads 0 at child_place.
        assert_eq!(
            value_in_force(
                &h.store.snapshot(),
                &h.tables.keys,
                &key,
                &ReadAt {
                    chain: child_chain.clone(),
                    ..ReadAt::vault()
                }
            )
            .expect("pre-commit child store read")
            .value,
            Value::Int(0)
        );
        // Immediately on step.next (BEFORE batch commit!), child Pin=2 admits both d1 and d2 while parent stays 0!
        h.assert_folded_judges(
            &step_child_pin_2.next,
            h.parent_place,
            &parent_chain,
            0,
            false,
            false,
            "pre-commit child pin=2 at parent",
        );
        h.assert_folded_judges(
            &step_child_pin_2.next,
            h.child_place,
            &child_chain,
            2,
            true,
            true,
            "pre-commit child pin=2 at child",
        );
        h.commit_step(step_child_pin_2, "commit-child-pin-2");

        // 4. Pre-commit signed child-project Pin clear immediately drops child back to 0!
        let act_child_pin_clear = h.sign_setting_write(SlotWrite::pin_clear(
            key.clone(),
            SettingPlace::Project(h.child_pid.0),
            h.folded.setting.pin_heads(&child_slot),
        ));
        let step_child_pin_clear = h.fold_only(&act_child_pin_clear);
        h.assert_folded_judges(
            &step_child_pin_clear.next,
            h.child_place,
            &child_chain,
            0,
            false,
            false,
            "pre-commit child pin clear at child",
        );
    }

    #[test]
    fn max_hops_folded_setting_part_va12_rooted_ignores_raw_store_rows() {
        use core_decls::setting::SettingPlace;
        use core_setting::{
            KIND_VALUE, RowValue, SlotId, SlotStanding, SlotWrite, ValueRow, pin_value_row_key,
            value_row_key,
        };

        let mut h = RootedMaxHopsHarness::new("mh-va12");
        let key = core_decls::grant::keys::MAX_HOPS;
        let vault_slot = SlotId {
            key: key.clone(),
            place: SettingPlace::Vault,
        };

        // Signed log tightens Vault max_hops = 0.
        let act_vault_0 = h.sign_setting_write(SlotWrite::set(
            key.clone(),
            SettingPlace::Vault,
            &Value::Int(0),
            h.folded.setting.heads(&vault_slot),
        ));
        h.commit_act(&act_vault_0);

        // Directly poison the raw Store with un-signed TABLE_VALUE (8) AND un-signed  pin  (8)
        // rows at both Vault and child project, bypassing the signed log.
        let mut poison = Batch::new();
        for (place, store_place) in [
            (SettingPlace::Vault, core_vault::log::log_place()),
            (SettingPlace::Project(h.child_pid.0), h.child_place),
        ] {
            let body = ValueRow {
                key: key.clone(),
                place,
                value: RowValue::Set(Value::Int(8)),
                standing: SlotStanding::Settled,
            };
            poison = poison.put(Draft::of(
                value_row_key(&key, &place),
                KIND_VALUE,
                store_place,
                &body,
            ));
            poison = poison.put(Draft::of(
                pin_value_row_key(&key, &place),
                KIND_VALUE,
                store_place,
                &body,
            ));
        }
        h.write
            .apply(Change::from_batch(
                poison,
                &Stamp {
                    who: id("attacker"),
                    when: Moment(99),
                    basis: id("mh-va12-poison"),
                    machine: id("this machine"),
                },
            ))
            .expect("apply raw poison rows");

        let poisoned_snap = h.store.snapshot();
        let vault_chain = ParentChain::alone(h.w_b);
        let child_chain = parent_chain_of(&h.read(), &h.child_place).expect("child chain");

        // Sanity: raw value_in_force on the poisoned snapshot DOES read 8 (poison rows are valid!).
        assert_eq!(
            value_in_force(
                &poisoned_snap,
                &h.tables.keys,
                &key,
                &ReadAt {
                    chain: child_chain.clone(),
                    ..ReadAt::vault()
                }
            )
            .expect("raw poisoned read")
            .value,
            Value::Int(8),
            "sanity: raw store rows would report 8 if consulted"
        );

        // Reconstruct Folded::from_log on the poisoned snapshot (VA-12).
        let probe_read = h.read();
        let cx = crate::folded::FoldContext::of(&probe_read);
        let rebuilt = Folded::from_log(&poisoned_snap, &cx).expect("Folded::from_log on poisoned");
        assert!(rebuilt.rooted, "rebuilt vault must be rooted");

        let read = ReadState {
            snapshot: poisoned_snap.clone(),
            folded: Arc::new(rebuilt.clone()),
            tables: h.tables.clone(),
            verbs: h.verbs.clone(),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("this machine"),
            times: at(),
        };

        for (place, chain, label) in [
            (h.w_b, &vault_chain, "VA-12 poisoned at vault"),
            (h.child_place, &child_chain, "VA-12 poisoned at child"),
        ] {
            // 1. Both Folded::max_hops_in_force and judge::max_hops_in_force MUST return 0!
            assert_eq!(
                rebuilt.max_hops_in_force(&h.tables.keys, chain),
                0,
                "{label}: Folded::max_hops_in_force must ignore raw store rows"
            );
            assert_eq!(
                max_hops_in_force(&read, chain),
                0,
                "{label}: judge::max_hops_in_force must ignore raw store rows"
            );
            assert_eq!(
                grant_with_max_hops(&read, chain).policy().max_hops,
                0,
                "{label}: grant_with_max_hops must enforce 0"
            );

            // 2. All *_folded helpers deny 1-hop d1 and 2-hop d2 (while admitting 0-hop ord).
            h.assert_folded_judges(&rebuilt, place, chain, 0, false, false, label);

            // 3. All &ReadState helpers deny 1-hop d1 and 2-hop d2 (while admitting 0-hop ord).
            let reach = Reach::At(place);
            let rt_val = read.folded.role_value();
            let rt_tbl = read.folded.role_table();
            for (holder, expect, name) in [
                (h.ord_h, true, "ord"),
                (h.d1_h, false, "d1"),
                (h.d2_h, false, "d2"),
            ] {
                assert_eq!(
                    matches!(
                        judge_with_max_hops(&read, &holder, &powers::READ, &reach, rt_val, chain),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_with_max_hops({name})"
                );
                assert_eq!(
                    matches!(
                        judge_with_table_max_hops(
                            &read,
                            &holder,
                            &powers::READ,
                            &reach,
                            rt_tbl,
                            chain
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_with_table_max_hops({name})"
                );
                assert_eq!(
                    matches!(
                        judge_all_with_max_hops(
                            &read,
                            &[h.ord_h, holder],
                            &powers::READ,
                            &reach,
                            rt_val,
                            chain
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_all_with_max_hops({name})"
                );
                assert_eq!(
                    matches!(
                        judge_all_with_table_max_hops(
                            &read,
                            &[h.ord_h, holder],
                            &powers::READ,
                            &reach,
                            rt_tbl,
                            chain
                        ),
                        Verdict::Yes(_)
                    ),
                    expect,
                    "{label}: judge_all_with_table_max_hops({name})"
                );
                let act_query = core_grant::ActPowerQuery {
                    descriptor: &h.desc,
                    holder,
                    reach: &reach,
                    chain,
                    route: core_grant::ActPowerRoute::Direct {
                        direct_owner_eligible: false,
                        machine_reach: core_grant::AgentReach::Acts,
                        run_grants: None,
                    },
                    context: core_grant::ActPowerContext::Live {
                        authority_now: read.times.authority,
                        recording_now: read.times.recording,
                        pause_after: &Value::Absent,
                        last_use_of: &|_| None,
                    },
                    role_presets: None,
                };
                assert_eq!(
                    judge_act_power_with_max_hops(&read, chain, &act_query).is_allowed(),
                    expect,
                    "{label}: judge_act_power_with_max_hops({name})"
                );
            }
            assert!(
                !matches!(
                    judge_under_with_max_hops(
                        &read,
                        h.g_d1_id,
                        &h.d1_h,
                        &powers::READ,
                        &reach,
                        rt_tbl,
                        chain
                    ),
                    Verdict::Yes(_)
                ),
                "{label}: judge_under_with_max_hops(d1) must deny"
            );
            assert!(
                !matches!(
                    judge_under_with_max_hops(
                        &read,
                        h.g_d2_id,
                        &h.d2_h,
                        &powers::READ,
                        &reach,
                        rt_tbl,
                        chain
                    ),
                    Verdict::Yes(_)
                ),
                "{label}: judge_under_with_max_hops(d2) must deny"
            );
        }

        // Even an unrefreshed synthetic rooted Folded carrying the folded SettingPart ignores the
        // raw poisoned TABLE_VALUE /  pin  rows in `read.snapshot`.
        let mut unrefreshed_rooted = Folded::empty();
        unrefreshed_rooted.people = rebuilt.people.clone();
        unrefreshed_rooted.grant = rebuilt.grant.clone();
        unrefreshed_rooted.setting = rebuilt.setting.clone();
        unrefreshed_rooted.rooted = true;
        let read_unrefreshed = ReadState {
            folded: Arc::new(unrefreshed_rooted),
            ..read
        };
        assert_eq!(
            max_hops_in_force(&read_unrefreshed, &child_chain),
            0,
            "unrefreshed rooted ReadState must still ignore raw poisoned TABLE_VALUE/pin rows"
        );
    }
}
