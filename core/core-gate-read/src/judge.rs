//! The Gate proves the caller and judges power, settings, scope, audience, Check-in and money
//! against one read state. The body sees a narrowed view. Before commit, [`judge_again`] must
//! recheck authority on a fresh read (GA-2). The broker lends keys at the effect, against the
//! commit's proof (SE-7).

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
use core_scope::contact::{ContactScope, contact_scope_value};
use core_scope::reader::{Proved as ProvedReader, reader_scope};
use core_scope::room::RoomRoster;
use core_scope::route::Route;
use core_scope::thread::PrivateThread;
use core_scope::{Member, ParentChain, Roster, ScopeValue, Sight};
use core_setting::{ReadAt, value_in_force};
use core_vault::{RootedBy, VaultPart};
use std::collections::{BTreeMap, BTreeSet};

pub mod definition_proposal;
mod disclosure;
pub use disclosure::{
    audience_epoch, project_audience, revalidate_projected_audience,
    revalidate_projected_audience_with_clamp,
};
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

/// Proposal and identity standing bind the exact bytes of the arguments, including the
/// encoding of each integer. A successful postcard decode alone permits other spellings.
fn decode_canonical<T: serde::Serialize + serde::de::DeserializeOwned>(args: &[u8]) -> Option<T> {
    let (decoded, rest) = postcard::take_from_bytes::<T>(args).ok()?;
    if !rest.is_empty() {
        return None;
    }
    (postcard::to_allocvec(&decoded).ok()? == args).then_some(decoded)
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

/// The place, the audience and the money of this call, as the verb's declaration reads them.
// TRIAL[gate-g3-7]: step 2's order has no step for this; the place comes from the input's frame, so it is read before Grant judges the power at it.
pub fn read_input(verb: &VerbDecl, req: &CallReq) -> Result<InputRead, Refusal> {
    core_pack_api::read_input(verb, &req.place, &req.input)
}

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
        ..ReadAt::vault()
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
    if read.folded.rooted && read.folded.values.max_hops_default.is_some() {
        return read.folded.max_hops_in_force(&read.tables.keys, chain);
    }
    let at = ReadAt {
        chain: chain.clone(),
        ..ReadAt::vault()
    };
    if read.folded.rooted {
        let default = core_setting::read_default(&read.snapshot, decl);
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
    grant_at_hops(&read.folded.grant, max_hops_in_force(read, chain))
}

fn grant_at_hops(
    base: &core_grant::GrantPart,
    hops: usize,
) -> std::borrow::Cow<'_, core_grant::GrantPart> {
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
    grant_at_hops(&folded.grant, folded.max_hops_in_force(keys, chain))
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
        Some(holder) => holder_itself_power(read, verb, holder, &input.place)?,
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

/// Special standing is reserved to a core declaration in both the executable verb table
/// and the joined pack tables. A verb's power need not be its name (e.g. people.read_own).
fn registered_core_verb(read: &ReadState, verb: &VerbDecl, power: &Name) -> bool {
    &verb.power == power
        && read
            .verbs
            .get(&verb.name)
            .is_some_and(|row| row.owner == core_pack::CORE && row.entry.decl == *verb)
        && read
            .tables
            .verbs
            .declared(&verb.name)
            .is_some_and(|d| d.owner == core_pack::CORE && d.what.decl == *verb)
}

/// A carried call identifies its first person, but does not by itself establish standing
/// for any other holder on the way.
fn live_caller(read: &ReadState, actor: &ProvedActor) -> Option<PersonId> {
    let people = &read.folded.people;
    let person = match actor {
        ProvedActor::Person(proved) => {
            if let core_people::ProofKind::Key { key, .. } = proved.kind
                && people.person_of_key(&key) != Some(proved.person)
            {
                return None;
            }
            proved.person
        }
        ProvedActor::Carried { first, .. } => first.as_person()?,
        ProvedActor::Invitee { .. } | ProvedActor::Machine(_) | ProvedActor::Pack(_) => {
            return None;
        }
    };
    (people.is_in(&person)
        && matches!(
            people.kind(&person),
            Some(PersonKind::Human | PersonKind::Agent)
        ))
    .then_some(person)
}

fn sole_caller(
    read: &ReadState,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
) -> Option<PersonId> {
    let person = live_caller(read, actor)?;
    let holder = Holder::person(person);
    if for_whom.is_some_and(|target| target != holder) {
        return None;
    }
    (holders_of(actor, for_whom) == [holder]).then_some(person)
}

fn direct_self_person(
    read: &ReadState,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
) -> Option<PersonId> {
    let ProvedActor::Person(_) = actor else {
        return None;
    };
    sole_caller(read, actor, for_whom)
}

fn holder_itself_standing(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    args: &[u8],
) -> Option<Holder> {
    renounced_by_its_holder(read, verb, actor, for_whom, args)
        .or_else(|| proposal::opening_holder(read, verb, actor, for_whom, args))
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
    let binds = verb.name == BIND_COMPANION;
    if (!binds && verb.name != UNBIND_COMPANION) || !registered_core_verb(read, verb, &verb.name) {
        return None;
    }
    let me = direct_self_person(read, actor, for_whom)?;
    let people = &read.folded.people;
    let own = if binds {
        postcard::from_bytes::<BindCompanionArgs>(args).is_ok_and(|a| a.is_their_own(people, me))
    } else {
        postcard::from_bytes::<UnbindCompanionArgs>(args).is_ok_and(|a| a.is_their_own(people, me))
    };
    own.then_some(Holder::person(me))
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
fn holder_itself_power(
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
        && power.power == judged.verb.power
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
    power.proposal_grant = proposal_grant::has_proposal_grant(&read.folded.grant, &power.allowed);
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
    let proposal_grant = proposal_grant::has_proposal_grant(&read.folded.grant, &allowed);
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
    let candidates = read_narrowings(grant, &standing);
    let max_hops_projects = if standing.is_empty() {
        Vec::new()
    } else {
        max_hops_override_projects(read)
    };
    let mut table = None;
    let mut grants_by_hops: BTreeMap<usize, core_grant::GrantPart> = BTreeMap::new();
    let mut sights = Vec::new();
    let mut narrowed_grants = Vec::new();
    let mut projects = None;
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
        if !candidates.is_empty() || !max_hops_projects.is_empty() {
            let graph = projects.get_or_insert_with(|| ProjectGraph::read(read));
            let Some(narrowings) = graph.narrowings(read, g.reach, &candidates, &mut judge) else {
                continue;
            };
            let hops = graph.hop_exclusions(g.reach, &max_hops_projects, &mut judge);
            if !narrowings.is_empty() || !hops.is_empty() {
                let exclusions = narrowings.iter().chain(&hops).copied().collect();
                if let Some(sight) = crate::view::NarrowedGrantSight::new(g.reach, exclusions) {
                    narrowed_grants.push(sight);
                }
                if hops.iter().any(|p| p.project == Axis::Whole) {
                    preserve_siblings_shadowed_by_whole_max_hops(
                        read,
                        g,
                        holder,
                        holder_is_owner,
                        &graph.links,
                        &narrowings,
                        &hops,
                        &mut judge,
                        &mut sights,
                        &mut narrowed_grants,
                    );
                }
                continue;
            }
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
        let links = projects
            .map(|graph| graph.links)
            .unwrap_or_else(|| core_project::read::links(&read.snapshot));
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

/// Built lazily, once per reader. Narrowings and delegation limits both walk down the
/// same DAG, while each uses its own rule for judging the chain back up.
struct ProjectGraph {
    links: core_project::graph::Links,
    children: BTreeMap<ProjectId, Vec<ProjectId>>,
}

fn overlap(reach: Reach, place: Place) -> Option<Place> {
    match reach {
        Reach::Vault => Some(place),
        Reach::At(outer) => outer.stricter(&place),
    }
}

fn project_axis(pid: ProjectId, link: &core_project::graph::Link) -> Place {
    Place {
        project: Axis::One(pid.0),
        ..Place::whole_world(link.place.world)
    }
}

impl ProjectGraph {
    fn read(read: &ReadState) -> Self {
        let links = core_project::read::links(&read.snapshot);
        let mut children = BTreeMap::<_, Vec<_>>::new();
        for (&pid, link) in &links {
            for &parent in &link.parents {
                children.entry(parent).or_default().push(pid);
            }
        }
        Self { links, children }
    }

    fn descendants(&self, mut roots: Vec<ProjectId>) -> Vec<ProjectId> {
        let mut visited: BTreeSet<_> = roots.iter().copied().collect();
        let mut descendants = Vec::new();
        while let Some(parent) = roots.pop() {
            for &kid in self.children.get(&parent).into_iter().flatten() {
                if visited.insert(kid) {
                    descendants.push(kid);
                    roots.push(kid);
                }
            }
        }
        descendants
    }

    fn places_below(&self, place: &Place) -> impl Iterator<Item = Place> + '_ {
        let roots = self
            .links
            .iter()
            .filter_map(|(&pid, link)| link.place.is_inside(place).then_some(pid))
            .collect();
        self.descendants(roots)
            .into_iter()
            .map(|pid| self.links[&pid].place)
    }

    /// None denies the entire sight: an ancestral overlap cannot be represented
    /// by cutting a sub-place out of it.
    fn narrowings(
        &self,
        read: &ReadState,
        reach: Reach,
        candidates: &BTreeSet<Place>,
        judge: &mut impl FnMut(&Reach, &ParentChain) -> bool,
    ) -> Option<Vec<Place>> {
        let chain_for = |target: Place| match target.project {
            Axis::One(id) if self.links.contains_key(&ProjectId(id)) => {
                core_project::graph::chain_from_links(ProjectId(id), &self.links).ok()
            }
            _ => Some(ParentChain::alone(target)),
        };
        let meet = |place: &Place, outer: &Place| {
            let chain = parent_chain_of(read, place).ok()?;
            let target = core_scope::ancestry::meet_along(place, outer, &chain)?;
            Some((target, chain))
        };
        let mut excluded = Vec::new();
        let mut ancestry_suppressed = false;
        for &place in candidates {
            let mut denied =
                |target| chain_for(target).is_none_or(|chain| !judge(&Reach::At(target), &chain));
            if let Some(target) = overlap(reach, place) {
                if denied(target) {
                    excluded.push(target);
                    excluded.extend(self.places_below(&place));
                }
                continue;
            }
            let before = excluded.len();
            for target in self.places_below(&place).filter_map(|p| overlap(reach, p)) {
                if denied(target) {
                    excluded.push(target);
                }
            }
            if excluded.len() == before
                && let Reach::At(outer) = reach
                && let Some((target, chain)) = meet(&place, &outer).or_else(|| meet(&outer, &place))
                && !judge(&Reach::At(target), &chain)
            {
                ancestry_suppressed = true;
            }
        }
        (!ancestry_suppressed).then_some(excluded)
    }

    fn hop_exclusions(
        &self,
        reach: Reach,
        projects: &[ProjectId],
        judge: &mut impl FnMut(&Reach, &ParentChain) -> bool,
    ) -> Vec<Place> {
        let mut excluded = Vec::new();
        for &project in projects {
            if !self.links.contains_key(&project) {
                continue;
            }
            for pid in std::iter::once(project).chain(self.descendants(vec![project])) {
                let link = &self.links[&pid];
                let chain = project_chain_from_links(pid, &self.links).ok();
                // A world-scoped project and its project axis are distinct candidates.
                let axis = project_axis(pid, link);
                let places =
                    std::iter::once(link.place).chain((axis != link.place).then_some(axis));
                for target in places.filter_map(|place| overlap(reach, place)) {
                    if chain.as_ref().is_none_or(|c| !judge(&Reach::At(target), c)) {
                        excluded.push(target);
                    }
                }
            }
        }
        excluded.sort_unstable();
        excluded.dedup();
        excluded
    }
}

/// When an `Axis::Whole`-place project (such as `root_project` or a world-scoped project) is
/// excluded by `MAX_HOPS`, its `Axis::Whole` exclusion in `NarrowedGrantSight` also shadows
/// unrelated sibling projects in the same world because `Axis::One(sib).inside(&Axis::Whole)`.
/// Preserves every unrelated project in `links` that `g` still admits along that project's own
/// DAG chain and that is not blocked by Grant narrowings or its own/ancestor `MAX_HOPS` denial.
#[allow(clippy::too_many_arguments)]
fn preserve_siblings_shadowed_by_whole_max_hops(
    read: &ReadState,
    g: &core_grant::Grant,
    holder: &Holder,
    holder_is_owner: bool,
    links: &core_project::graph::Links,
    narrowing_excluded: &[Place],
    max_hops_excluded: &[Place],
    judge: &mut impl FnMut(&Reach, &ParentChain) -> bool,
    sights: &mut Vec<Sight>,
    narrowed_grants: &mut Vec<crate::view::NarrowedGrantSight>,
) {
    let (whole_max_hops, non_whole_max_hops): (Vec<_>, Vec<_>) = max_hops_excluded
        .iter()
        .copied()
        .partition(|p| p.project == Axis::Whole);
    let may_pause = grant_chain_may_pause(read, g);
    for (&other_pid, other_link) in links {
        let Some(reach_target) = overlap(g.reach, project_axis(other_pid, other_link)) else {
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
                    &read.folded.grant,
                    holder,
                    &target_reach,
                    holder_is_owner,
                    read.times.authority,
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
/// a place are the rooms [`destination_roster_for_read`] takes there, in the key order a scan of the table gives them. The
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

/// Every stored private-thread roster row that may stand at `place`, looked up through
/// [`THREADS_BY_PLACE`] where kept. Callers verify the decoded thread sits at exact `place`.
pub fn thread_rows_at_place(view: &dyn View, place: &Place) -> Vec<(Vec<u8>, Row)> {
    view.indexed(&THREADS_BY_PLACE, &place_key(place))
        .unwrap_or_else(|| view.scan(&core_scope::TABLE_THREAD, b""))
}

/// Every ancestor place covering `place` (at most 8: each `Axis::One` either kept or widened to
/// `Axis::Whole`).
fn covering_places(place: &Place) -> Vec<Place> {
    fn ancestors(axis: Axis) -> impl Iterator<Item = Axis> {
        std::iter::once(axis).chain((axis != Axis::Whole).then_some(Axis::Whole))
    }
    let mut out = Vec::with_capacity(8);
    for facet in ancestors(place.facet) {
        for relationship in ancestors(place.relationship) {
            for project in ancestors(place.project) {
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

/// An indexed view must never mark unrelated tables' rows served. A view without the
/// index uses the same predicate on a scan, in key order.
fn covering_rows(
    view: &dyn View,
    index: &RowIndex,
    place: &Place,
    covers: impl Fn(&Row) -> bool,
) -> Vec<(Vec<u8>, Row)> {
    let mut found = BTreeMap::new();
    for ancestor in covering_places(place) {
        let Some(rows) = view.indexed(index, &place_key(&ancestor)) else {
            return view
                .scan(&index.table, b"")
                .into_iter()
                .filter(|(_, row)| covers(row))
                .collect();
        };
        for (key, row) in rows {
            if covers(&row) {
                found.entry(key).or_insert(row);
            }
        }
    }
    found.into_iter().collect()
}

pub fn covering_thread_rows(view: &dyn View, place: &Place) -> Vec<(Vec<u8>, Row)> {
    covering_rows(view, &THREADS_BY_PLACE, place, |row| {
        place.is_inside(&row.place)
    })
}

pub fn covering_room_rows(view: &dyn View, place: &Place) -> Vec<(Vec<u8>, Row)> {
    covering_rows(view, &ROOMS_BY_PLACE, place, |row| {
        RoomRoster::from_bytes(&row.body).is_ok_and(|room| place.is_inside(room.place()))
    })
}

/// If `a` and `b` overlap or touch without a gap (or either is empty), returns their exact
/// set-theoretic union.
fn windows_union_if_contiguous(a: Window, b: Window) -> Option<Window> {
    let is_empty = |w: Window| matches!((w.from, w.until), (Some(f), Some(u)) if u <= f);
    if is_empty(a) {
        return Some(b);
    }
    if is_empty(b) {
        return Some(a);
    }
    let gap = |left: Window, right: Window| matches!((left.until, right.from), (Some(end), Some(start)) if end < start);
    if gap(a, b) || gap(b, a) {
        return None;
    }
    // None is unbounded in opposite directions at the two ends.
    Some(Window {
        from: a.from.min(b.from),
        until: a.until.zip(b.until).map(|(a, b)| a.max(b)),
    })
}

fn merge_roster_member(members: &mut Vec<Member>, mut incoming: Member, at: Moment) {
    let Some(first) = members.iter().position(|m| m.who == incoming.who) else {
        members.push(incoming);
        return;
    };
    members.retain(|member| {
        if member.who != incoming.who {
            return true;
        }
        let Some(window) = windows_union_if_contiguous(member.window, incoming.window) else {
            return true;
        };
        incoming.window = window;
        if member.role.is_some() {
            incoming.role.clone_from(&member.role);
        }
        false
    });
    // Roster::member takes the first match. A disjoint historical window must not
    // displace a current one or grant membership in the gap.
    let current = incoming.window.contains(at);
    if current || members.get(first).is_none_or(|m| m.who != incoming.who) {
        members.insert(first, incoming);
    } else {
        members.push(incoming);
    }
}

// TRIAL[gate-g3-12]: the frame of an input names no destination, only a place and people; the destination is found as the private thread or room whose place is the act's place. Where several private threads sit at that place, Scope's rule gives the roster of them all (`core_scope::thread::destination_at`).
/// Live destination roster (covering private threads, rooms, and projects, including implicit
/// house agents and excluding removed people) at `place` on `read`.
pub fn destination_roster_for_read(read: &ReadState, place: &Place) -> Roster {
    let view = &read.snapshot;
    let people = &read.folded.people;
    let at = read.times.authority;
    let threads: Vec<PrivateThread> = covering_thread_rows(view, place)
        .into_iter()
        .filter_map(|(_, row)| PrivateThread::from_bytes(&row.body).ok())
        .filter(|thread| place.is_inside(thread.place()))
        .collect();
    // Scope assigns the identity of co-located threads. Covering threads may add
    // members or disjoint windows for the same person.
    let mut combined = core_scope::thread::destination_at(&threads, place);
    let mut include = |roster: Roster| match combined.as_mut() {
        None => combined = Some(roster),
        Some(existing) => {
            for member in roster.members {
                merge_roster_member(&mut existing.members, member, at);
            }
        }
    };
    for thread in &threads {
        include(thread.roster());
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
        let implicit = crate::folded::house_room_agents(room.place(), people);
        include(room.roster_with_implicit(&implicit));
    }
    let root_project = core_project::read::root_project(view);
    for (project, link) in core_project::read::links(view) {
        if !place.is_inside(&link.place) {
            continue;
        }
        let is_root = Some(project) == root_project;
        let Some(proj_roster) = core_project::roster(view, project) else {
            continue;
        };
        for m in proj_roster.members {
            // A root seat cannot prove Owner presence for Tier B disclosure.
            if is_root && is_owner(PersonId(m.who), &read.folded.grant, people) {
                continue;
            }
            let target = combined.get_or_insert_with(|| nobody_at(place));
            merge_roster_member(&mut target.members, m, at);
        }
    }
    let mut roster = combined.unwrap_or_else(|| nobody_at(place));
    roster
        .members
        .retain(|m| people.standing(&PersonId(m.who)) != Some(core_people::Standing::Out));
    roster
}

/// An empty roster for a destination that is no room and no private thread.
fn nobody_at(place: &Place) -> Roster {
    let encoded = place_key(place);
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
    let mut destination = destination_roster_for_read(read, &input.place);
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
                    now,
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
    /// A run in `propose_writes` or `propose_only` mode asks for approval on writes.
    /// Reads still go through without waiting.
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
        ..ReadAt::vault()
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
        ..ReadAt::vault()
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

fn proposal_needs_ask(read: &ReadState, facts: &WaitFacts, power: &Power) -> bool {
    !facts.act.reads_only
        && (facts.run_proposal
            || proposal_grant::is_proposal_basis(&read.folded.grant, power)
            || power.is_setting_proposal())
}

fn reads_a_model_under(mode: &ModeInForce, facts: &WaitFacts) -> bool {
    mode.mode == Mode::AskWhenUnsure && !facts.act.reads_only
}

/// Is the model's answer read for this act? Only when the act writes and the mode composed for it is "ask when
/// unsure". A value, so that the judgement holds no port: the Gate's door asks its sure-model port when this says
/// yes, and hands the answer to [`does_it_wait_paying`]. Under "never ask" and "always ask" the port is not called.
pub fn reads_a_model(read: &ReadState, facts: &WaitFacts, power: &Power) -> bool {
    if facts.act.reads_only || proposal_needs_ask(read, facts, power) {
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
    check_in(read, facts, power, model, pays, &[], |input, guards| {
        (core_checkin::decide_with_guards(input, guards), ())
    })
    .map(|(waits, ())| waits)
}

/// Both decisions use the same guard switches, proposal restrictions and payer ladder.
/// Only contributor-aware calls need the contributor Setting and its authorization.
fn check_in<T>(
    read: &ReadState,
    facts: &WaitFacts,
    power: &Power,
    model: Option<&TypedAnswer>,
    pays: Option<PersonId>,
    contributors: &[core_checkin::ContributorSubject],
    decide: impl FnOnce(&DecideIn<'_>, &Guards) -> (Decision, T),
) -> Result<(Waits, T), Refusal> {
    let rows = read_mode_rows(&read.snapshot);
    let defaults = shipped_role_defaults();
    let proposal_wait = proposal_needs_ask(read, facts, power);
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
    let (mut decision, evaluation) = decide(&input, &guards);
    if proposal_wait {
        decision = core_checkin::decide::require_proposal_ask(&input, decision);
    }
    let plan = match (decision, pays) {
        (Decision::Refuse(r), _) => return Err(r),
        (Decision::Go(basis), None) => return Ok((Waits::Go(basis), evaluation)),
        (Decision::Go(_), Some(payer)) => core_checkin::ask_the_payer(payer, class),
        (Decision::Ask(plan), _) => plan,
    };
    let ladder = ladder_for(read, facts, power, &plan, &rows, &defaults, pays)?;
    Ok((Waits::Ask { plan, ladder }, evaluation))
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
            if allow_proposal || !proposal_grant::has_proposal_grant(&f.grant, &allowed) =>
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
            if allow_proposal || !proposal_grant::has_proposal_grant(effective, &allowed) =>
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
        ..ReadAt::vault()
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

// One call judged, and judged again at the write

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
            .with_own_pack_alone(own_pack_alone)
            .with_own_definition(self.own_definition(read, &body));
        if matches!(body, BodyOf::Pack(_)) {
            view.kept_rows_from(self.input.place)
        } else {
            view
        }
    }

    /// The rows of its own definition a bound resident is given through the pack `agentdef`
    /// (`crate::view::own_definition`): for that pack's body alone, and where the first of the readers is the proved
    /// actor itself, an agent in the vault whose reading is removed by no limit: of the whole vault, of the place of
    /// its binding, or at or below the place of the call.
    fn own_definition(
        &self,
        read: &ReadState,
        body: &BodyOf,
    ) -> Option<crate::view::own_definition::OwnDefinition> {
        use crate::view::own_definition::{AGENTDEF, OwnDefinition};
        if !matches!(body, BodyOf::Pack(pack) if *pack == AGENTDEF) {
            return None;
        }
        let holder = self.actor.holder();
        let (grant, people) = (&read.folded.grant, &read.folded.people);
        let agent = holder.as_person()?;
        if self.power.holders.first() != Some(&holder)
            || self.readers.first().map(Reader::id) != Some(agent.0)
            || !people.is_in(&agent)
            || people.kind(&agent) != Some(PersonKind::Agent)
        {
            return None;
        }
        let at = read.times.authority;
        let suppressed = |reach: &Reach, chain: &ParentChain| {
            core_grant::judge::suppressed_at(grant, holder, &powers::READ, reach, chain, at, None)
        };
        let readable = |place: &Place| {
            parent_chain_of(read, place).is_ok_and(|chain| !suppressed(&Reach::At(*place), &chain))
        };
        let call = self.input.place;
        if suppressed(&Reach::Vault, &ParentChain::default())
            || !readable(&call)
            || read_suppressed_below_reach(read, grant, &holder, &Reach::At(call), false, at)
        {
            return None;
        }
        OwnDefinition::of(&read.snapshot, agent.0, at, call, readable)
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
        let caller_exact = caller.scope_admitting_place_overlap(overlap);
        let rest_exact: Vec<ScopeValue> = rest
            .iter()
            .chain(audience.iter())
            .chain(frozen_readers.iter())
            .map(|r| r.scope_admitting_place_overlap(overlap))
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

/// Judges a call with the contributors accumulated in the active run cut.
/// The result includes the contributor evaluation used in the decision.
/// Without a decision model, an uncertain call asks for confirmation.
/// `route` describes any external delivery. `public` lists places anyone can see.
// TRIAL[gate-g3-22]: the fixed `CallReq` carries no challenge; the Gate must make one per call (People: "the challenge of a proof is the Gate's") and hand it in here.
// TRIAL[gate-g3-23]: no notion says which places are public (scope-7); a contact's value is made from the places handed in.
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

// P10: Disclosure profile, contributor basis, open point registry, revocation epochs, and
// transport/place/consent separation.

/// A declared default or settled choice is usable. Pending or conflicting choices
/// leave each policy at its strictest value.
fn policy_value(read: &ReadState, key: &Name, at: &ReadAt) -> Option<Value> {
    let policy = value_in_force(&read.snapshot, &read.tables.keys, key, at).ok()?;
    matches!(
        policy.standing,
        core_setting::SlotStanding::Empty | core_setting::SlotStanding::Settled
    )
    .then_some(policy.value)
}

pub fn disclosure_profile_in_force(read: &ReadState) -> core_scope::disclosure::DisclosureProfile {
    use core_scope::disclosure::DisclosureProfile;
    policy_value(read, &core_scope::KEY_DISCLOSURE_PROFILE, &ReadAt::vault())
        .and_then(|v| DisclosureProfile::parse(v.as_text()?).ok())
        .unwrap_or(DisclosureProfile::MeetAllReaders)
}

pub fn contributor_basis_in_force(read: &ReadState) -> core_checkin::ContributorBasis {
    use core_checkin::ContributorBasis;
    policy_value(read, &core_scope::KEY_CONTRIBUTOR_BASIS, &ReadAt::vault())
        .and_then(|v| ContributorBasis::parse(v.as_text()?))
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
    policy_value(read, &core_scope::KEY_WAKE_STRANGER_MODE, &at)
        .as_ref()
        .and_then(parse_val)
        .unwrap_or(WakeStrangerMode::Hold)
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
pub fn does_it_wait_with_contributors(
    read: &ReadState,
    facts: &WaitFacts,
    power: &Power,
    model: Option<&TypedAnswer>,
    pays: Option<PersonId>,
    contributors: &[core_checkin::ContributorSubject],
) -> Result<(Waits, core_checkin::ContributorEvaluation), Refusal> {
    check_in(
        read,
        facts,
        power,
        model,
        pays,
        contributors,
        |input, guards| {
            core_checkin::decide_with_contributors(
                input,
                guards,
                contributor_basis_in_force(read),
                contributor_basis_override_authorized(read),
                contributors,
            )
        },
    )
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
mod tests;
