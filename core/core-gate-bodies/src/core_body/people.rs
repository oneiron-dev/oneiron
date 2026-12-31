//! People's verbs (DESIGN.md 3.2; step 3, 1.6 and the way back in of 1.4; "What a bare node can
//! do" items 1 and 2): invite a person, human or agent, with ONE verb; accept; decline; withdraw;
//! put a person out (never the last Owner); enrol and remove a key; set the recovery root; start
//! the way back in by sign-in and cancel it; bind an agent as the companion of one person, and
//! unbind it; read who is in.
//!
//! For the Gate: `invite_draft` is the invite's first step in a rooted vault (the inviter's
//! admission is signed, NOT appended, and carried in the invitation's row: `InviteDraft::batch`).
//! [`arm_deadline`] arms the due row of a deadline People names (an invitation's end, a way back's
//! landing) in the commit of the act that starts it: People sits below Schedule and declares no
//! job, the core's declaration holds both (`tables::jobs`).

use super::{act, args, draft, effects, needs_root, output, person_of, read, write, words};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::{classes, effects as guarded};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers};
use core_decls::setting::Loss;
use core_gate_read::view::NarrowedView;
use core_pack_api::{ActContext, FileKindDecl, Undo, file_version_key};
use core_people::acts::{KeyClass, PutOutHow};
use core_people::invitation::{InvitationId, InviteDraft};
use core_people::{PersonId, PersonKind};
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, BlobHash, Expected, Row, RowKey, View};
use core_secret::{PublicKey, Signature};
use core_vault::ActId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const INVITE: Name = Name::new("people.invite");
pub const ACCEPT: Name = Name::new("people.accept");
/// The invitee's own accept, on their own proof (People's second pass: `prove_invitee`). People
/// holds the name and the input form: the judgement below the bodies proves the invitee by them.
pub use core_people::invitee::{ACCEPT_INVITE, AcceptArgs, AcceptWith};
pub const DECLINE: Name = Name::new("people.decline");
pub const WITHDRAW: Name = Name::new("people.withdraw_invitation");
pub const PUT_OUT: Name = Name::new("people.put_out");
/// An Owner lets a person who left or was put out back in, as the same identity (the undo of a put-out).
pub const LET_BACK_IN: Name = Name::new("people.let_back_in");
pub const ENROL_KEY: Name = Name::new("people.enrol_key");
/// A person binds a key our host enrolled for them (PE-6), signed by that key, which offers its pins before it.
pub const BIND_OWN_KEY: Name = Name::new("people.bind_own_key");
pub const REMOVE_KEY: Name = Name::new("people.remove_key");
pub const SET_RECOVERY_ROOT: Name = Name::new("people.set_recovery_root");
pub const START_WAY_BACK: Name = Name::new("people.start_way_back");
pub const CANCEL_WAY_BACK: Name = Name::new("people.cancel_way_back");
pub const READ: Name = Name::new("people.read");
/// The caller's own person, as the Gate proved it for this call (`read_own_person`).
pub const READ_OWN: Name = Name::new("people.read_own");
/// The invitations that wait now, with their public facts alone and never any proof.
pub const READ_INVITATIONS: Name = Name::new("people.read_invitations");
pub use core_people::person::{
    EDIT_ALIASES, EditAliasesArgs, Face, RENAME, RenameArgs, SET_OWN_FACE, SetFaceArgs,
};
/// An agent bound as the companion of one person, and unbound. People holds the names and the forms, which its fold and
/// the judgement below the bodies read too.
pub use core_people::acts::{
    BIND_COMPANION, BindCompanionArgs, UNBIND_COMPANION, UnbindCompanionArgs,
};

/// The recovery wait when no Setting is handed in: 24 hours, the identity hub's default.
// TRIAL[verbs-b-4]: no notion declares the owner Setting of the recovery wait (0, 1 h, 24 h, 72 h) that `start_way_back_by_sign_in` is handed; read from `people.recovery_wait_ms` when the Gate hands it, else 24 h.
const RECOVERY_WAIT_KEY: Name = Name::new("people.recovery_wait_ms");
const RECOVERY_WAIT_DEFAULT_MS: u64 = 24 * 3_600_000;

// --- Input and output forms -------------------------------------------------------------------

/// The forms of `people.invite` and of the accept are the seam's, where a pack's body names them for a nested call
/// (the packs' need ADEF-NEW-2): defined once there.
pub use core_decls::people::{InvitationArgs, InviteArgs, Invited};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutOutArgs {
    pub person: PersonId,
    pub how: PutOutHow,
}

/// `people.let_back_in`: the person, and the role of the role table they come back with, at the
/// whole vault. The Owner role is not given here: it is a hand-over of ownership, `grant.make_owner`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetBackInArgs {
    pub person: PersonId,
    pub role: Name,
}

pub use core_people::acts::EnrolKeyArgs;

/// `people.enrol_key` for a key this machine does NOT keep (a key vouched by a key of the person's own, on another
/// device): [`EnrolKeyArgs`]'s fields, then the new key's own proof of its post-quantum keys, made where it is kept
/// (`core_vault::signer_pinned(&keystore, &key, vault)`). The enrolment is signed on top of an act that offers them, so
/// the enroller vouches for exactly these pins. What it can NOT do: pin a key with pins its own key did not prove.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrolPinnedKeyArgs {
    pub person: PersonId,
    pub key: PublicKey,
    pub class: KeyClass,
    pub possession: Option<Signature>,
    pub pinned: core_vault::part::SignerPinned,
}

/// `people.bind_own_key`: the person and the key our host enrolled for them, with the key's own proof of its
/// post-quantum keys when the key is on the caller's own device (the Gate makes it where it keeps the key).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindOwnKeyArgs {
    pub person: PersonId,
    pub key: PublicKey,
    pub pinned: Option<core_vault::part::SignerPinned>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveKeyArgs {
    pub person: PersonId,
    pub key: PublicKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryRootArgs {
    pub person: PersonId,
    /// The root's authority key, which the recovery box also holds: it can only open a hold.
    pub root: PublicKey,
    /// The root's second key, made from the kit's seed alone (card T24): the kit acts at once.
    pub anchor: PublicKey,
    pub possession: Option<Signature>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WayBackArgs {
    pub person: PersonId,
    pub new_key: PublicKey,
    pub class: KeyClass,
    pub possession: Signature,
    pub remove: Vec<PublicKey>,
}

/// `people.start_way_back` with the new key's own proof of its post-quantum keys, made on the new device
/// (`core_vault::signer_pinned`): the hold is signed on top of their offer, so the landing that enrols the key pins it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WayBackPinnedArgs {
    pub person: PersonId,
    pub new_key: PublicKey,
    pub class: KeyClass,
    pub possession: Signature,
    pub remove: Vec<PublicKey>,
    pub pinned: core_vault::part::SignerPinned,
}

/// What the start of a way back in answers: the end of the wait (the Gate writes Schedule's due row
/// there) and the keys that may cancel (the Gate opens a Check-in ask to them).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WayBackStarted {
    pub due: Moment,
    pub may_cancel: Vec<PublicKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldArgs {
    pub hold: ActId,
}

/// Landed Rust form of `people.set_own_face` for setting or clearing one's own numeric face.
/// Its postcard bytes are identical to [`SetFaceArgs`] with `person: None` and a number/clear face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetOwnFaceArgs {
    pub face: Option<u32>,
}

pub use core_decls::people::FaceSeen;

/// `people.read`: who is in, with kind, label, known inviter, optional numeric face, former names,
/// and the person behind each agent bound as a companion. For both number and picture faces, use
/// [`WhoIsInForm`] (the wire and door form `people.who_is_in`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhoIsIn {
    pub people: Vec<(PersonId, PersonKind)>,
    #[serde(default)]
    pub labels: Vec<(PersonId, String)>,
    #[serde(default)]
    pub brought_by: Vec<(PersonId, PersonId)>,
    #[serde(default)]
    pub faces: Vec<(PersonId, u32)>,
    #[serde(default)]
    pub aliases: Vec<(PersonId, String)>,
    /// Each agent bound to somebody, and the person behind it.
    #[serde(default)]
    pub companion_of: Vec<(PersonId, PersonId)>,
}

/// The full wire and door form of `people.read` (`people.who_is_in`): identical to [`WhoIsIn`]
/// with `faces` carrying [`FaceSeen`] (bare number or picture file with its place).
///
/// In postcard bytes, the first six fields match [`WhoIsIn`] (with numeric faces in `faces`).
/// When no person holds a picture face no further bytes follow; otherwise tag `1u8` and
/// `Vec<(PersonId, FaceFileSeenBytes)>` follow so existing [`WhoIsIn`] readers still decode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhoIsInForm {
    pub people: Vec<(PersonId, PersonKind)>,
    pub labels: Vec<(PersonId, String)>,
    pub brought_by: Vec<(PersonId, PersonId)>,
    pub faces: Vec<(PersonId, FaceSeen)>,
    pub aliases: Vec<(PersonId, String)>,
    pub companion_of: Vec<(PersonId, PersonId)>,
}

const WHO_IS_IN_FACE_FILES_TAG: u8 = 1;

#[derive(Serialize, Deserialize)]
struct FaceFileSeenBytes {
    file: Id,
    version: u64,
    place: Place,
}

impl Serialize for WhoIsInForm {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            #[derive(Serialize)]
            #[serde(rename = "WhoIsIn")]
            struct TextOut<'a> {
                people: &'a [(PersonId, PersonKind)],
                labels: &'a [(PersonId, String)],
                brought_by: &'a [(PersonId, PersonId)],
                faces: &'a [(PersonId, FaceSeen)],
                aliases: &'a [(PersonId, String)],
                companion_of: &'a [(PersonId, PersonId)],
            }
            return TextOut {
                people: &self.people,
                labels: &self.labels,
                brought_by: &self.brought_by,
                faces: &self.faces,
                aliases: &self.aliases,
                companion_of: &self.companion_of,
            }
            .serialize(serializer);
        }
        let mut number_faces = Vec::new();
        let mut file_faces = Vec::new();
        for &(person, face) in &self.faces {
            match face {
                FaceSeen::Number(n) => number_faces.push((person, n)),
                FaceSeen::File { file, version, place } => {
                    file_faces.push((person, FaceFileSeenBytes { file, version, place }));
                }
            }
        }
        if file_faces.is_empty() {
            (
                &self.people,
                &self.labels,
                &self.brought_by,
                &number_faces,
                &self.aliases,
                &self.companion_of,
            )
                .serialize(serializer)
        } else {
            (
                &self.people,
                &self.labels,
                &self.brought_by,
                &number_faces,
                &self.aliases,
                &self.companion_of,
                WHO_IS_IN_FACE_FILES_TAG,
                &file_faces,
            )
                .serialize(serializer)
        }
    }
}

impl<'de> Deserialize<'de> for WhoIsInForm {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if deserializer.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(rename = "WhoIsIn")]
            struct TextIn {
                people: Vec<(PersonId, PersonKind)>,
                #[serde(default)]
                labels: Vec<(PersonId, String)>,
                #[serde(default)]
                brought_by: Vec<(PersonId, PersonId)>,
                #[serde(default)]
                faces: Vec<(PersonId, FaceSeen)>,
                #[serde(default)]
                aliases: Vec<(PersonId, String)>,
                #[serde(default)]
                companion_of: Vec<(PersonId, PersonId)>,
            }
            let text = TextIn::deserialize(deserializer)?;
            return Ok(WhoIsInForm {
                people: text.people,
                labels: text.labels,
                brought_by: text.brought_by,
                faces: text.faces,
                aliases: text.aliases,
                companion_of: text.companion_of,
            });
        }
        struct Bytes;
        impl<'de> serde::de::Visitor<'de> for Bytes {
            type Value = WhoIsInForm;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("the fields of people.who_is_in")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<WhoIsInForm, A::Error> {
                use serde::de::Error;
                let lacks = |n| A::Error::invalid_length(n, &"the fields of people.who_is_in");
                let people = seq.next_element()?.ok_or_else(|| lacks(0))?;
                let labels = seq.next_element()?.ok_or_else(|| lacks(1))?;
                let brought_by = seq.next_element()?.ok_or_else(|| lacks(2))?;
                let number_faces: Vec<(PersonId, u32)> =
                    seq.next_element()?.ok_or_else(|| lacks(3))?;
                let aliases = seq.next_element()?.ok_or_else(|| lacks(4))?;
                let companion_of = seq.next_element()?.ok_or_else(|| lacks(5))?;
                let file_faces: Vec<(PersonId, FaceFileSeenBytes)> =
                    match seq.next_element::<u8>() {
                        Ok(Some(WHO_IS_IN_FACE_FILES_TAG)) => {
                            let files: Vec<(PersonId, FaceFileSeenBytes)> =
                                seq.next_element()?.ok_or_else(|| lacks(7))?;
                            if files.is_empty() {
                                return Err(A::Error::custom("empty picture faces suffix"));
                            }
                            files
                        }
                        Ok(Some(other)) => {
                            return Err(A::Error::custom(format!(
                                "unknown people.who_is_in suffix tag {other}"
                            )));
                        }
                        Ok(None) | Err(_) => Vec::new(),
                    };
                let mut faces: Vec<(PersonId, FaceSeen)> = number_faces
                    .into_iter()
                    .map(|(p, n)| (p, FaceSeen::Number(n)))
                    .collect();
                if !file_faces.is_empty() {
                    faces.extend(file_faces.into_iter().map(|(p, f)| {
                        (
                            p,
                            FaceSeen::File {
                                file: f.file,
                                version: f.version,
                                place: f.place,
                            },
                        )
                    }));
                    faces.sort_by_key(|(p, _)| *p);
                }
                Ok(WhoIsInForm {
                    people,
                    labels,
                    brought_by,
                    faces,
                    aliases,
                    companion_of,
                })
            }
        }
        deserializer.deserialize_tuple(8, Bytes)
    }
}

impl WhoIsIn {
    /// Finds a name across current labels and former aliases by distinct person id.
    pub fn find_name(&self, name: &str) -> core_people::person::NameMatch {
        core_people::person::find_in_pairs(name, &self.labels, &self.aliases)
    }

    /// The person behind an agent; `None` for one bound to nobody.
    pub fn companion_of(&self, agent: &PersonId) -> Option<PersonId> {
        let mut pairs = self.companion_of.iter();
        pairs.find(|(a, _)| a == agent).map(|(_, behind)| *behind)
    }

    /// The agents bound to a person, in id order.
    pub fn companions_of(&self, person: &PersonId) -> Vec<PersonId> {
        let theirs = self.companion_of.iter().filter(|(_, b)| b == person);
        theirs.map(|(agent, _)| *agent).collect()
    }
}

/// One waiting invitation, as `people.read_invitations` hands it: its public facts alone,
/// never the commitment to the link's secret, the admission, the inviter's co-signed terms,
/// or the invitee's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingInvitation {
    pub id: InvitationId,
    pub label: String,
    pub kind: PersonKind,
    pub ends_at: Moment,
    pub inviter: PersonId,
    pub machine: Id,
    pub by_link: bool,
}

impl From<core_people::Invitation> for WaitingInvitation {
    fn from(inv: core_people::Invitation) -> Self {
        let core_people::Invitation {
            id,
            person: _,
            kind,
            label,
            inviter,
            machine,
            ends_at,
            state: _,
            admission: _,
            proof,
        } = inv;
        Self {
            id,
            label,
            kind,
            ends_at,
            inviter,
            machine,
            by_link: proof.is_some(),
        }
    }
}

/// `people.read_invitations`: the invitations that wait now, in id order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingInvitations {
    pub invitations: Vec<WaitingInvitation>,
}

// --- Declarations -----------------------------------------------------------------------------

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let roster = [effects::ROSTER];
    let keys = [effects::KEYS, guarded::KEYS_OR_RECOVERY_CHANGE];
    let locked = [Loss::OwnerLockedOut];
    vec![
        // A stranger let in, and with that data and secrets leaving (PE-4's loss).
        CoreVerb {
            decl: write(INVITE, "people.invite_args", "people.invited", classes::MEMBER_ADD, Undo::ByVerb { verb: WITHDRAW }, &roster, &[Loss::SecretLeaving], powers::INVITE),
            run: invite,
        },
        // TRIAL[verbs-b-6]: the first pass's accept, by a holder of `people.accept` for the person the invitation names; the invitee's own accept is `people.accept_invite` (People's `prove_invitee`, `judge::prove_invitee`).
        CoreVerb {
            decl: write(ACCEPT, "people.invitation_args", "people.person", classes::MEMBER_ADD, Undo::ByVerb { verb: PUT_OUT }, &roster, &[Loss::SecretLeaving], ACCEPT),
            run: accept,
        },
        // The invitee's own accept: proved by `core_people::invitee::prove_invitee`, signed by their new key (the Gate's prepare and land steps, `call::invitee`).
        CoreVerb {
            decl: write(ACCEPT_INVITE, "people.accept_invite_args", "people.person", classes::MEMBER_ADD, Undo::ByVerb { verb: PUT_OUT }, &roster, &[Loss::SecretLeaving], ACCEPT_INVITE),
            run: accept_invite,
        },
        CoreVerb { decl: write(DECLINE, "people.invitation_args", "people.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &roster, &[], DECLINE), run: decline },
        CoreVerb { decl: write(WITHDRAW, "people.invitation_args", "people.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &roster, &[], powers::INVITE), run: withdraw },
        // One-way: an Owner may let the person back in (`people.let_back_in`, the Owner's verb alone),
        // which gives back their standing, their keys not removed and their account binding, but not
        // the Grants the put-out ended, a removed key, or their rooms.
        CoreVerb {
            decl: write(PUT_OUT, "people.put_out_args", "people.nothing", classes::MEMBER_REMOVE, Undo::OneWay, &[effects::ROSTER, effects::GRANTS], &locked, powers::REMOVE),
            run: put_out,
        },
        // The owner's ruling on removal: an owning act, judged as the Owner's (the power only the Owner
        // role holds, `grant.make_owner`), and People's fold counts it only from an Owner's owner key or kit.
        CoreVerb {
            decl: write(LET_BACK_IN, "people.let_back_in_args", "people.nothing", classes::MEMBER_ADD, Undo::ByVerb { verb: PUT_OUT }, &[effects::ROSTER, effects::GRANTS], &[Loss::SecretLeaving], super::grant::MAKE_OWNER),
            run: let_back_in,
        },
        CoreVerb { decl: write(ENROL_KEY, "people.enrol_key_args", "people.nothing", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: REMOVE_KEY }, &keys, &locked, ENROL_KEY), run: enrol_key },
        // The hosted binding (PE-6): the key itself signs, after its offer of its pins; its standing changes, as an enrolment's.
        CoreVerb { decl: write(BIND_OWN_KEY, "people.bind_own_key_args", "people.nothing", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: REMOVE_KEY }, &keys, &locked, ENROL_KEY), run: bind_own_key },
        CoreVerb { decl: write(REMOVE_KEY, "people.remove_key_args", "people.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &keys, &locked, REMOVE_KEY), run: remove_key },
        CoreVerb {
            decl: write(SET_RECOVERY_ROOT, "people.recovery_root_args", "people.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &keys, &locked, SET_RECOVERY_ROOT),
            run: set_recovery_root,
        },
        // Cards T24 (part 4) and T15: the opening of a hold declares no guarded effect, because it changes no key. The
        // caller is proved by the recovery root's key, which has one power, to open a hold, and counts as no Owner. The
        // guard of a way back in is the wait in force, during which any owner key cancels the hold; the keys change at
        // the landing, the core's own commit on the machine that settles the hold.
        CoreVerb {
            decl: write(START_WAY_BACK, "people.way_back_args", "people.way_back_started", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: CANCEL_WAY_BACK }, &[effects::KEYS], &locked, START_WAY_BACK),
            run: start_way_back,
        },
        CoreVerb { decl: write(CANCEL_WAY_BACK, "people.hold_args", "people.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &keys, &locked, CANCEL_WAY_BACK), run: cancel_way_back },
        CoreVerb { decl: read(READ, "people.nothing", "people.who_is_in", powers::READ), run: read_who_is_in },
        CoreVerb {
            decl: read(READ_OWN, "people.nothing", "people.person", powers::READ),
            run: read_own_person,
        },
        CoreVerb {
            decl: read(
                READ_INVITATIONS,
                "people.nothing",
                "people.waiting_invitations",
                powers::READ,
            ),
            run: read_invitations,
        },
        CoreVerb {
            decl: write(SET_OWN_FACE, "people.set_own_face_args", "people.nothing", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SET_OWN_FACE }, &roster, &[], SET_OWN_FACE),
            run: set_own_face,
        },
        CoreVerb {
            decl: write(
                RENAME,
                "people.rename_args",
                "people.nothing",
                classes::REVERSIBLE_WORK,
                Undo::ByVerb { verb: RENAME },
                &roster,
                &[],
                RENAME,
            ),
            run: rename,
        },
        CoreVerb {
            decl: write(
                EDIT_ALIASES,
                "people.edit_aliases_args",
                "people.nothing",
                classes::REVERSIBLE_WORK,
                Undo::ByVerb { verb: EDIT_ALIASES },
                &roster,
                &[],
                EDIT_ALIASES,
            ),
            run: edit_aliases,
        },
        CoreVerb {
            decl: write(
                BIND_COMPANION,
                "people.bind_companion_args",
                "people.nothing",
                classes::REVERSIBLE_WORK,
                Undo::ByVerb { verb: UNBIND_COMPANION },
                &roster,
                &[],
                BIND_COMPANION,
            ),
            run: bind_companion,
        },
        CoreVerb {
            decl: write(
                UNBIND_COMPANION,
                "people.unbind_companion_args",
                "people.nothing",
                classes::REVERSIBLE_WORK,
                Undo::ByVerb { verb: BIND_COMPANION },
                &roster,
                &[],
                UNBIND_COMPANION,
            ),
            run: unbind_companion,
        },
    ]
}

// --- Bodies -----------------------------------------------------------------------------------

/// The invite's draft, for both starts: the invitation and, in a rooted vault, the admission the
/// inviter signs. Admitted on this machine (PE-5, CHOICE C53 in People).
pub fn invite_draft(cx: &ActContext, input: &[u8], facts: &CoreFacts<'_>) -> Result<InviteDraft, Refusal> {
    let a: InviteArgs = args(&INVITE, input)?;
    let inviter = person_of(cx)?;
    core_people::invitation::invite(
        &facts.folded.people,
        inviter,
        a.kind,
        &a.label,
        facts.machine,
        cx.at,
        a.lasts,
        super::bytes_of_act(cx),
        facts.folded.rooted,
    )
}

/// A one-time due row of the core's `job` about `subject` at `at`, for the act's own commit (step
/// 3, 1.6: "The Gate writes a due row of Schedule for it, so that `tick` runs it out"; 1.4: the wait
/// of a way back in ends at `tick`). Nothing to write when the row is armed already.
pub fn arm_deadline(view: &dyn View, facts: &CoreFacts<'_>, job: &Name, subject: core_base::fingerprint::Id, at: Moment) -> Result<Batch, Refusal> {
    let Some(decl) = facts.tables.jobs.get(job) else {
        return Err(Refusal::new(core_schedule::words::NOT_ARMED, format!("the core's declaration holds no job {job}, so its deadline cannot be armed")));
    };
    if view.get(&core_schedule::DueKey::new(job.clone(), Some(subject)).row_key()).is_some() {
        return Ok(Batch::new());
    }
    let arming = core_schedule::Arming { now: facts.times.recording, place: super::vault_place(), this_copy: facts.copy.storage, armed_by: None };
    core_schedule::arm(view, decl, Some(subject), Some(core_decls::schedule::Trigger::At(at)), &core_schedule::InForce::new(), &arming)
}

/// The due row of an invitation's end, disarmed in the commit of its answer (an accept, a
/// decline, a withdrawal): the deadline lives while the invitation waits.
pub fn disarm_invitation_end(view: &dyn View, facts: &CoreFacts<'_>, invitation: &InvitationId) -> Result<Batch, Refusal> {
    let key = core_schedule::DueKey::new(core_gate_read::jobs::INVITATION_END, Some(invitation.0));
    if view.get(&key.row_key()).is_none() {
        return Ok(Batch::new());
    }
    core_schedule::disarm(view, &key, facts.times.recording)
}

/// The due row of an invitation's end, armed in the invite's commit.
pub fn arm_invitation_end(view: &dyn View, facts: &CoreFacts<'_>, invitation: &core_people::Invitation) -> Result<Batch, Refusal> {
    arm_deadline(view, facts, &core_gate_read::jobs::INVITATION_END, invitation.id.0, invitation.ends_at)
}

fn invite(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a = args::<InviteArgs>(&INVITE, input)?;
    if a.by_link || a.asks_account {
        // A body draws no random bytes (rule 3): the link's secret is the Gate's (`call::hands`).
        return Err(Refusal::new(words::BODY_NEEDS_SIGNED_ACT, "an invitation by a link needs a secret only the Gate makes; the Gate's step runs it"));
    }
    let d = invite_draft(cx, input, facts)?;
    if d.admission.is_some() {
        // TRIAL[verbs-b-7]: in a rooted vault the invitation's row carries the inviter's SIGNED admission (people-7), appended only at the accept; `CoreAnswer.acts` are appended in this act's commit, so the body cannot give it. The Gate calls `invite_draft`, signs the admission without appending it, then `InviteDraft::batch`.
        return Err(Refusal::new(
            words::BODY_NEEDS_SIGNED_ACT,
            "in a rooted vault the invitation carries the inviter's signed admission; the Gate signs it without appending and writes the row with InviteDraft::batch",
        ));
    }
    let invited = Invited { invitation: d.invitation.id, person: d.invitation.person };
    let ends = arm_invitation_end(view, facts, &d.invitation)?;
    let batch = d.batch(None, cx.place)?.and(ends);
    Ok(CoreAnswer { output: output(&invited), batch, acts: Vec::new() })
}

fn unrooted_house_agents(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    add_agent: Option<PersonId>,
    remove_person: Option<PersonId>,
) -> Batch {
    let place = core_gate_read::folded::house_room_place();
    let house_room = facts
        .folded
        .scope
        .rooms
        .values()
        .find(|r| *r.place() == place)
        .map(|r| (r.room(), *r.place()));
    let mut agents = core_gate_read::folded::house_room_agents(&place, &facts.folded.people);
    if let Some(p) = add_agent {
        agents.push(p.0);
    }
    if let Some(p) = remove_person {
        agents.retain(|id| *id != p.0);
    }
    core_scope::house_agents::rewrite_rows(view, house_room, &agents)
}

fn accept(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: InvitationArgs = args(&ACCEPT, input)?;
    let kind =
        core_people::invitation::read_invitation(view, &a.invitation).map(|(inv, _)| inv.kind);
    let accepted = core_people::invitation::accept(view, &a.invitation, facts.machine, cx.at, cx.place)?;
    if accepted.admission.is_some() {
        // TRIAL[verbs-b-8]: the accept's commit appends the admission the INVITER signed (people-7); `ActDraft` is re-signed by the acting key, so an act signed by someone else cannot travel in a `CoreAnswer`. The Gate calls `core_people::invitation::accept` itself and appends `Accepted::admission` as it is.
        return Err(Refusal::new(
            words::ANSWER_CANNOT_CARRY_SIGNED_ACT,
            "the accept appends the inviter's signed admission as it is; a core answer carries only drafts the Gate signs",
        ));
    }
    let ends = disarm_invitation_end(view, facts, &a.invitation)?;
    let house = unrooted_house_agents(
        view,
        facts,
        (kind == Some(PersonKind::Agent)).then_some(accepted.person),
        None,
    );
    Ok(CoreAnswer { output: output(&accepted.person), batch: accepted.batch.and(ends).and(house), acts: Vec::new() })
}

/// Never run: the accept needs the proved invitee's key and appends an act their device signed, so
/// the Gate's step runs in its place (`call::hands`, `Step::AcceptInvite`).
fn accept_invite(_cx: &ActContext, _view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    Err(Refusal::new(words::ANSWER_CANNOT_CARRY_SIGNED_ACT, "the invitee's accept appends the act their own device signed; the Gate's step runs it"))
}

fn decline(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: InvitationArgs = args(&DECLINE, input)?;
    let batch = core_people::invitation::decline(view, &a.invitation, cx.place)?;
    let ends = disarm_invitation_end(view, facts, &a.invitation)?;
    Ok(CoreAnswer { output: Vec::new(), batch: batch.and(ends), acts: Vec::new() })
}

fn withdraw(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: InvitationArgs = args(&WITHDRAW, input)?;
    let batch = core_people::invitation::withdraw(view, &a.invitation, cx.place)?;
    let ends = disarm_invitation_end(view, facts, &a.invitation)?;
    Ok(CoreAnswer { output: Vec::new(), batch: batch.and(ends), acts: Vec::new() })
}

/// Leave, or remove (step 3, 1.6). The body asks Grant before drafting a last-Owner
/// removal and holds it for review by default. Their Grants end in the same
/// act; an Owner's owner keys are removed with them (TRANSFER-REVOKE = A, People's notes).
fn put_out(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: PutOutArgs = args(&PUT_OUT, input)?;
    let f = facts.folded;
    let kind = core_people::acts::KIND_PERSON_PUT_OUT;
    let review = super::grant::reviewed::<PutOutArgs>(&PUT_OUT, &kind, input, cx, facts)?;
    let guarded = review.is_none() && f.lockout_guard(&facts.tables.keys, false);
    if core_grant::would_leave_no_owner(a.person, &f.grant, &f.people) {
        if guarded {
            return Err(Refusal::new(
                core_grant::words::LAST_OWNER,
                core_checkin::act::LockoutReview::for_action(kind).loss_of_access,
            ));
        }
    }
    let by = person_of(cx)?;
    if a.how == PutOutHow::Leave && by != a.person {
        return Err(Refusal::new(words::LEAVE_IS_OWN, "only the person themself leaves; another puts them out by a removal"));
    }
    let moved = core_people::person::put_out(view, &f.people, a.person, a.how, cx.place, f.rooted)?;
    let holder = core_decls::grant::Holder::person(a.person);
    let standing: Vec<core_grant::GrantId> = f
        .grant
        .standing_of(&holder)
        .iter()
        .filter(|g| !f.grant.is_house_room_grant(&g.id))
        .map(|g| g.id)
        .collect();
    if f.rooted {
        // TRIAL[verbs-b-9]: one act carries several signed acts that depend on each other (the owner keys' removals, the put-out, then Grant's take-backs); the Gate must sign them in this order, each with the one before as a parent, and fold each before the next in the one commit.
        let mut acts = Vec::new();
        // A departing last Owner must still be able to sign the put-out itself. The fold
        // ends their standing and Grants atomically; no subsequent act can use that key.
        if !guarded && core_grant::would_leave_no_owner(a.person, &f.grant, &f.people) {
            if let Some(out) = moved.act {
                let mut draft = act(out);
                if let Some(review) = review {
                    draft.payload = super::output(&(a, review));
                }
                acts.push(draft);
            }
            return Ok(CoreAnswer {
                output: Vec::new(),
                batch: moved.batch,
                acts,
            });
        }
        for key in f.people.owner_keys_of(&a.person) {
            acts.push(act(core_people::keys::remove_key(&f.people, a.person, key)?));
        }
        acts.extend(moved.act.map(act));
        for grant in standing {
            acts.push(super::draft(core_grant::act_kinds::TAKE_BACK, &core_grant::fold::TakeBack { grant }));
        }
        return Ok(CoreAnswer { output: Vec::new(), batch: moved.batch, acts });
    }
    // One machine with no root: Grant's rule on rows, one take-back after the other.
    let mut part = core_grant::GrantPart::clone(&f.grant);
    let mut policy = part.policy().clone();
    policy.last_owner_lockout = guarded;
    part.resolve_policy(policy);
    for grant in standing {
        let payload = core_grant::fold::payload(&core_grant::fold::TakeBack { grant });
        let (next, _) = core_grant::rows::apply_on_one_machine(
            view,
            &part,
            Some(by),
            &core_grant::act_kinds::TAKE_BACK,
            &payload,
            super::act_id(cx),
            cx.at,
            &f.people,
            &super::grant::role_table(cx),
            &super::chain_of(&core_grant::Reach::Vault),
            &super::vault_place(),
        )?;
        part = next;
    }
    // The rooted fold's rule on a put-out, on the rows: the yeses over someone's own data the person held end too.
    // Each take-back's batch rewrote the whole part against this view; one rewrite of the last part holds them all.
    core_grant::fold::holder_went_out(&mut part, a.person, None);
    let grants_batch = core_grant::rows::rewrite_rows(view, &part, &super::vault_place());
    let house = unrooted_house_agents(view, facts, None, Some(a.person));
    Ok(CoreAnswer { output: Vec::new(), batch: moved.batch.and(grants_batch).and(house), acts: Vec::new() })
}

/// An Owner (or a caller with an active `people.owner_open.let_back_in` opening) lets a person who
/// left or was put out back in (the owner's ruling on removal): the same record, and the
/// non-Owner role the caller names, given by Grant's act in the same commit under the caller's
/// own assign-role and covering powers. The Grants that ended when the person went out stay ended.
/// It reaches no Grant but the one it gives.
fn let_back_in(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: LetBackInArgs = args(&LET_BACK_IN, input)?;
    let f = facts.folded;
    let by = person_of(cx)?;
    if !facts.grant_basis().is_granted() {
        return Err(Refusal::new(
            core_people::words::NOT_AN_OWNER_KEY,
            "a person is let back in only by an Owner",
        ));
    }
    super::grant::not_the_owner_role(&Some(a.role.clone()))?;
    let moved = core_people::person::let_back_in(view, &f.people, a.person, cx.place, f.rooted)?;
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(a.person),
        role: Some(a.role),
        powers: Default::default(),
        reach: core_grant::Reach::Vault,
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    // The vault's end for a person, as any give to a person gets it.
    let give = core_grant::fold::Give { kind: super::grant::kind_at_give(cx, view, facts, &give)?, ..give };
    if f.rooted {
        let acts = moved.act.map(act).into_iter().chain([super::draft(core_grant::act_kinds::GIVE, &give)]).collect();
        return Ok(CoreAnswer { output: Vec::new(), batch: moved.batch, acts });
    }
    // One machine with no root: Grant's rule on rows, over the roster with the person in again.
    let mut people = f.people.clone();
    people.admit(a.person, f.people.kind(&a.person).unwrap_or(PersonKind::Human));
    let (_, grants_batch) = core_grant::rows::apply_on_one_machine(
        view,
        &f.grant,
        Some(by),
        &core_grant::act_kinds::GIVE,
        &core_grant::fold::payload(&give),
        super::act_id(cx),
        cx.at,
        &people,
        &super::grant::role_table(cx),
        &super::chain_of(&core_grant::Reach::Vault),
        &super::vault_place(),
    )?;
    let house = core_gate_read::fold::house_agents_rows_for(view, &f.scope, &people);
    Ok(CoreAnswer { output: Vec::new(), batch: moved.batch.and(grants_batch).and(house), acts: Vec::new() })
}

/// Enrol a key. With the key's own pins ([`EnrolPinnedKeyArgs`]) the enroller first signs the offer of them, and the
/// enrolment builds on it (the pin bound to the enrolment, Vault's `take_pins_at_binding`); where this machine keeps
/// the key the Gate signs that offer itself (`call::sign`).
fn enrol_key(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&ENROL_KEY, facts)?;
    let (a, pinned) = match args::<EnrolPinnedKeyArgs>(&ENROL_KEY, input) {
        Ok(p) => (EnrolKeyArgs { person: p.person, key: p.key, class: p.class, possession: p.possession }, Some(p.pinned)),
        Err(_) => (args::<EnrolKeyArgs>(&ENROL_KEY, input)?, None),
    };
    let d = core_people::keys::enrol_key(&facts.folded.people, a.person, a.key, a.class, a.possession)?;
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: pins_offered(a.key, pinned).into_iter().chain([act(d)]).collect() })
}

/// The offer of `key`'s own pins, signed before the act that binds the key (Vault's `PinOffered`).
fn pins_offered(key: PublicKey, pinned: Option<core_vault::part::SignerPinned>) -> Option<crate::types::ActDraft> {
    pinned.map(|pinned| draft(core_vault::part::KIND_SIGNER_PINNED, &core_vault::part::PinOffered { pinned, key }))
}

/// The person's own binding of a key our host enrolled (PE-6), signed by that key, on top of its offer of its pins
/// (handed in from the caller's device, or made by the Gate where it keeps the key).
fn bind_own_key(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&BIND_OWN_KEY, facts)?;
    let a: BindOwnKeyArgs = args(&BIND_OWN_KEY, input)?;
    let d = core_people::keys::bind_own_key(&facts.folded.people, a.person, a.key)?;
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: pins_offered(a.key, a.pinned).into_iter().chain([act(d)]).collect() })
}

fn remove_key(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&REMOVE_KEY, facts)?;
    let a: RemoveKeyArgs = args(&REMOVE_KEY, input)?;
    let d = core_people::keys::remove_key(&facts.folded.people, a.person, a.key)?;
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![act(d)] })
}

fn set_recovery_root(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&SET_RECOVERY_ROOT, facts)?;
    let a: RecoveryRootArgs = args(&SET_RECOVERY_ROOT, input)?;
    let d = core_people::keys::set_recovery_root_keys(&facts.folded.people, a.person, a.root, Some(a.anchor), a.possession)?;
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![act(d)] })
}

/// The way back in by sign-in and recovery PIN (step 3, 1.4; VA-4). The draft must be signed by
/// the person's recovery root key as the recovery box releases it, not by the acting key: the
/// signer People names for this kind (`core_people::signer_for`, read in `call/sign.rs`), and the Gate's
/// step arms the landing's due row once the act has its id (`call/hands.rs`, `Step::WayBack`).
pub(crate) fn start_way_back(cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&START_WAY_BACK, facts)?;
    let (a, pinned) = match args::<WayBackPinnedArgs>(&START_WAY_BACK, input) {
        Ok(p) => (WayBackArgs { person: p.person, new_key: p.new_key, class: p.class, possession: p.possession, remove: p.remove }, Some(p.pinned)),
        Err(_) => (args::<WayBackArgs>(&START_WAY_BACK, input)?, None),
    };
    let new_key = a.new_key;
    let wait = match cx.settings.get(&RECOVERY_WAIT_KEY) {
        Some(core_decls::setting::Value::Int(ms)) if *ms >= 0 => *ms as u64,
        _ => RECOVERY_WAIT_DEFAULT_MS,
    };
    // Card T24: the hold names its settler, the machine at the vault's root, on whichever machine the start is made:
    // People's fold counts a hold that names no other, and only that machine's landing counts.
    // With no machine at the root the start is refused, after People's own refusals (no recovery root, a key in use).
    let settler = facts.folded.machine.first_machine().map(|m| m.0);
    let ask = core_people::keys::WayBackAsk { person: a.person, new_key: a.new_key, class: a.class, possession: a.possession, remove: a.remove };
    // The hold ends at its stamp plus the wait, and the Gate stamps a signed act on the authority clock: the end is
    // counted from that moment, or People's fold refuses the hold on a machine whose two clocks differ.
    let start = core_people::keys::open_hold(&facts.folded.people, ask, facts.times.authority, wait, settler.unwrap_or(facts.machine))?;
    if settler.is_none() {
        return Err(Refusal::new(core_people::words::HOLD_NAMES_NO_SETTLER, "the vault names no machine at its root to settle the hold"));
    }
    let started = WayBackStarted { due: start.due, may_cancel: start.ask };
    Ok(CoreAnswer { output: output(&started), batch: Batch::new(), acts: pins_offered(new_key, pinned).into_iter().chain([act(start.act)]).collect() })
}

fn cancel_way_back(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&CANCEL_WAY_BACK, facts)?;
    let a: HoldArgs = args(&CANCEL_WAY_BACK, input)?;
    let d = core_people::keys::cancel_way_back(&facts.folded.people, a.hold)?;
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![act(d)] })
}

/// Each pack that keeps files (`Declaration::file_kinds`), with its rows as the Gate shows them to
/// that pack's own body for this act's exact readers.
pub type FilePacks = BTreeMap<Name, NarrowedView>;

/// True when `row` says that it is `version`, that it is not archived, and which bytes are its own,
/// each in the field `kept` declares for it, and the row holds those bytes.
pub fn file_version_stands(
    kept: &FileKindDecl,
    key: &RowKey,
    row: &Row,
    version: u64,
    large_bytes_of: &dyn Fn(&RowKey) -> Vec<BlobHash>,
) -> bool {
    row.field_in_form(&kept.number_field) == Ok(version)
        && row.field_in_form(&kept.archived_field) == Ok(false)
        && row
            .field_in_form::<BlobHash>(&kept.bytes_field)
            .is_ok_and(|hash| large_bytes_of(key).contains(&hash))
}

/// The rows of a file of the kind `kept` and of one version of it, each with its key, as this
/// caller is shown them.
fn face_file_rows(
    rows: Option<&NarrowedView>,
    probe_view: &dyn View,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    kept: &FileKindDecl,
    file: Id,
    version: u64,
) -> Option<[(RowKey, Row); 2]> {
    let version_kind = facts.tables.kinds.get(&kept.version_kind)?;
    let file_key = RowKey::by_id(TABLE_ENTITY, file);
    let version_key = file_version_key(version_kind.table.clone(), file, version);
    let (file_row, version_row) = match rows {
        Some(rows) => (
            rows.get(&file_key).filter(|row| row.kind == kept.kind)?,
            rows.get(&version_key)
                .filter(|row| row.kind == kept.version_kind)?,
        ),
        None => {
            let scope = probe_view
                .callers_value(&file_key)
                .unwrap_or_else(|| cx.scope.clone());
            let file_row = core_memory::read_row_by_one_reader(probe_view, &scope, &file_key)
                .filter(|row| row.kind == kept.kind)?;
            let version_row = probe_view
                .get(&version_key)
                .filter(|row| row.kind == kept.version_kind)?;
            if !core_memory::plain_row_shown_to(
                probe_view,
                version_kind,
                &version_key,
                &version_row,
                [&scope],
            ) {
                return None;
            }
            (file_row, version_row)
        }
    };
    file_version_stands(kept, &version_key, &version_row, version, facts.large_bytes_of)
        .then_some([(file_key, file_row), (version_key, version_row)])
}

fn may_read_file_at(
    probe_view: &dyn View,
    facts: &CoreFacts<'_>,
    holders: &[Holder],
    read_verb: &Name,
    place: Place,
) -> bool {
    let Some(read) = facts.tables.verbs.get(read_verb) else {
        return false;
    };
    let chain = super::super::chain_at(probe_view, &place)
        .unwrap_or_else(|_| core_scope::ParentChain::alone(place));
    core_gate_read::judge::judge_all_with_table_max_hops_folded(
        facts.folded,
        &facts.tables.keys,
        holders,
        &read.decl.power,
        &core_grant::Reach::At(place),
        facts.folded.role_table(),
        &chain,
        facts.times.authority,
    )
    .is_yes()
}

fn default_holders(cx: &ActContext) -> Vec<Holder> {
    if cx.actor == cx.for_whom {
        vec![cx.actor]
    } else {
        vec![cx.actor, cx.for_whom]
    }
}

/// The file a picture face names and that version of it, each with its key, by what the pack that
/// keeps it declares: both rows are shown to this caller, the version stands, and the caller holds
/// the power of the pack's read at the file's place. `None` for every other case, and where no
/// pack keeps files: nobody is told which one it was.
fn readable_face_file(
    file_packs: Option<&FilePacks>,
    probe_view: &dyn View,
    may_read_file: &dyn Fn(&Name, Place) -> bool,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    file: Id,
    version: u64,
) -> Option<[(RowKey, Row); 2]> {
    if version == 0 {
        return None;
    }
    facts.tables.file_kinds.values().find_map(|(pack, kept)| {
        let rows = match file_packs {
            Some(packs) => Some(packs.get(pack)?),
            None => None,
        };
        let found = face_file_rows(rows, probe_view, cx, facts, kept, file, version)?;
        may_read_file(&kept.read_verb, found[0].1.place).then_some(found)
    })
}

/// The Gate supplies the same narrowed file view and live power check to every face verb.
pub type FaceBody = fn(
    cx: &ActContext,
    view: &dyn View,
    probe_view: &dyn View,
    file_packs: Option<&FilePacks>,
    may_read_file: &dyn Fn(&Name, Place) -> bool,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal>;

/// At the test bench, use the same local judgement for every face verb.
pub(crate) fn with_default_files(
    body: FaceBody,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let holders = default_holders(cx);
    let may_read = |verb: &Name, place| may_read_file_at(view, facts, &holders, verb, place);
    body(cx, view, view, None, &may_read, input, facts)
}

/// Check a file once for either kind of setter. Pin both rows for the commit, without
/// serving their contents into the entity that holds the face.
pub(crate) fn face_file_pins(
    file_packs: Option<&FilePacks>,
    probe_view: &dyn View,
    may_read_file: &dyn Fn(&Name, Place) -> bool,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    file: Id,
    version: u64,
) -> Result<Batch, Refusal> {
    let Some(found) = readable_face_file(
        file_packs,
        probe_view,
        may_read_file,
        cx,
        facts,
        file,
        version,
    ) else {
        return Err(Refusal::new(
            core_memory::words::NO_SUCH_ROW,
            "no such readable file version is shown to this caller",
        ));
    };
    let mut pins = Batch::new();
    for (key, row) in found {
        pins = pins.expect(key, Expected::Version(row.version()));
    }
    Ok(pins)
}

/// `people.set_own_face` run with the Gate's narrowed rows of the packs that keep files
/// (`file_packs`) and the Gate's judgement of a pack's read at a place (`may_read_file`), so a
/// picture face is accepted only when its file and a standing non-archived version row with bound
/// bytes are shown to the caller AND the caller holds the live power of that pack's read at the
/// file's place. The version pins come from `file_packs`/`probe_view` without serving the pack's
/// rows into the act's core `view`, so a held file never taints the `people.person` row's served
/// floor.
pub fn set_own_face_with_files(
    cx: &ActContext,
    view: &dyn View,
    probe_view: &dyn View,
    file_packs: Option<&FilePacks>,
    may_read_file: &dyn Fn(&Name, Place) -> bool,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: SetFaceArgs = args(&SET_OWN_FACE, input)?;
    let me = person_of(cx)?;
    let target = a.person.unwrap_or(me);
    check_rename_caller(cx, view, facts, target, &SET_OWN_FACE)?;
    let pins = match a.face {
        Some(Face::File { file, version }) => face_file_pins(
            file_packs,
            probe_view,
            may_read_file,
            cx,
            facts,
            file,
            version,
        )?,
        _ => Batch::new(),
    };
    let batch =
        core_people::person::set_person_face(view, &facts.folded.people, target, a.face, cx.place)?
            .and(pins);
    Ok(CoreAnswer {
        output: Vec::new(),
        batch,
        acts: Vec::new(),
    })
}

fn set_own_face(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    with_default_files(set_own_face_with_files, cx, view, input, facts)
}

/// Who changes a person's names, aliases or face: the person themself, the person behind an agent, an Owner acting
/// directly, or a person who is no Owner and holds `people.rename_others` (`core_people::person::RENAME_OTHERS`) by a
/// Grant an Owner gave. The Gate's rename rule (`core_gate_read::judge::rename`) judges the same before the body runs.
fn check_rename_caller(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    target: PersonId,
    verb: &Name,
) -> Result<(), Refusal> {
    let me = person_of(cx)?;
    if cx.actor != cx.for_whom || facts.called_by.is_some() {
        return Err(Refusal::new(
            words::ACTOR_NOT_A_PERSON,
            format!("{verb} is only for a person acting directly"),
        ));
    }
    let is_owner = core_grant::is_owner(me, &facts.folded.grant, &facts.folded.people);
    let direct_owner = facts.grant_basis().is_direct_owner() && is_owner;
    let granted = !is_owner
        && crate::core_body::caller_holds_power(
            cx,
            view,
            facts,
            &core_people::person::RENAME_OTHERS,
            &core_grant::Reach::Vault,
        );
    if target != me
        && facts.folded.people.companion_of(&target) != Some(me)
        && !direct_owner
        && !granted
    {
        return Err(Refusal::new(
            core_grant::words::MISSING_POWER,
            "another person is renamed by an Owner acting directly or by a holder of people.rename_others (an Owner may give it to anyone), an agent also by the person behind it",
        ));
    }
    Ok(())
}

fn rename(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: RenameArgs = args(&RENAME, input)?;
    check_rename_caller(cx, view, facts, a.person, &RENAME)?;
    let batch =
        core_people::person::rename(view, &facts.folded.people, a.person, &a.label, cx.place)?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch,
        acts: Vec::new(),
    })
}

fn edit_aliases(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: EditAliasesArgs = args(&EDIT_ALIASES, input)?;
    check_rename_caller(cx, view, facts, a.person, &EDIT_ALIASES)?;
    let batch = core_people::person::edit_aliases(
        view,
        &facts.folded.people,
        a.person,
        &a.add,
        &a.remove,
        cx.place,
    )?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch,
        acts: Vec::new(),
    })
}

/// The caller of a bind or an unbind as People's rule takes them: the person who acts for themself by no other call,
/// and whether the caller holds the verb's power over the whole vault, as the fold of the act asks it.
fn companion_caller(
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    power: &Name,
) -> (Option<PersonId>, bool) {
    let f = facts.folded;
    let holds = core_gate_read::judge::judge_with_table_max_hops_folded(
        f,
        &facts.tables.keys,
        &cx.actor,
        power,
        &core_grant::Reach::Vault,
        f.role_table(),
        &super::chain_of(&core_grant::Reach::Vault),
        facts.times.authority,
    );
    let direct = cx.actor == cx.for_whom && facts.called_by.is_none();
    (person_of(cx).ok().filter(|_| direct), holds.is_yes())
}

/// Binds an agent as the companion of one person, or changes who is behind it: one signed act, which People's fold
/// judges by the same rule.
fn bind_companion(
    cx: &ActContext,
    _view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    needs_root(&BIND_COMPANION, facts)?;
    let a: BindCompanionArgs = args(&BIND_COMPANION, input)?;
    let (direct, holds) = companion_caller(cx, facts, &BIND_COMPANION);
    core_people::acts::may_bind_companion(&facts.folded.people, &a, direct, holds)?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch: Batch::new(),
        acts: vec![draft(core_people::acts::KIND_COMPANION_BOUND, &a)],
    })
}

fn unbind_companion(
    cx: &ActContext,
    _view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    needs_root(&UNBIND_COMPANION, facts)?;
    let a: UnbindCompanionArgs = args(&UNBIND_COMPANION, input)?;
    let (direct, holds) = companion_caller(cx, facts, &UNBIND_COMPANION);
    core_people::acts::may_unbind_companion(&facts.folded.people, &a, direct, holds)?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch: Batch::new(),
        acts: vec![draft(core_people::acts::KIND_COMPANION_UNBOUND, &a)],
    })
}

pub(crate) fn face_seen(
    cx: &ActContext,
    view: &dyn View,
    probe_view: &dyn View,
    file_packs: Option<&FilePacks>,
    may_read_file: &dyn Fn(&Name, Place) -> bool,
    facts: &CoreFacts<'_>,
    face: Face,
) -> Option<FaceSeen> {
    match face {
        Face::Number(n) => Some(FaceSeen::Number(n)),
        Face::File { file, version } => {
            let found = readable_face_file(
                file_packs,
                probe_view,
                may_read_file,
                cx,
                facts,
                file,
                version,
            )?;
            for (key, _) in &found {
                let _ = view.get(key);
            }
            Some(FaceSeen::File {
                file,
                version,
                place: found[0].1.place,
            })
        }
    }
}

/// `people.read` run with the Gate's narrowed rows of the packs that keep files (`file_packs`) and
/// the Gate's judgement of a pack's read at a place (`may_read_file`): a picture face is handed
/// only when this caller can read that file version and holds the power of that pack's read at its
/// place; an erased, archived, withheld or missing file hands no face and never fails the read.
pub fn read_who_is_in_with_files(
    cx: &ActContext,
    view: &dyn View,
    probe_view: &dyn View,
    file_packs: Option<&FilePacks>,
    may_read_file: &dyn Fn(&Name, Place) -> bool,
    _input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let part = &facts.folded.people;
    let people: Vec<(PersonId, PersonKind)> =
        part.everyone_in().into_iter().filter_map(|p| part.kind(&p).map(|k| (p, k))).collect();
    let mut labels = Vec::with_capacity(people.len());
    let mut faces = Vec::new();
    let mut aliases = Vec::new();
    for (p, _) in &people {
        if let Some((row, face, former)) =
            core_people::person::read_person_with_face_and_aliases(view, p)
        {
            if let Some(face) = face
                && let Some(seen) = face_seen(
                    cx,
                    view,
                    probe_view,
                    file_packs,
                    may_read_file,
                    facts,
                    face,
                )
            {
                faces.push((*p, seen));
            }
            labels.push((*p, row.label));
            for alias in former {
                aliases.push((*p, alias));
            }
        } else {
            labels.push((*p, String::new()));
        }
    }
    aliases.sort();
    let brought_by = people
        .iter()
        .filter_map(|(p, _)| part.brought_by(p).map(|by| (*p, by)))
        .collect();
    let companion_of = people
        .iter()
        .filter_map(|(p, _)| part.companion_of(p).map(|behind| (*p, behind)))
        .collect();
    let answer = WhoIsInForm {
        people,
        labels,
        brought_by,
        faces,
        aliases,
        companion_of,
    };
    Ok(CoreAnswer {
        output: output(&answer),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

fn read_who_is_in(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    with_default_files(read_who_is_in_with_files, cx, view, input, facts)
}

/// `people.read_own`: the `PersonId` the Gate proved for this call, the person the key that
/// signed its challenge speaks for (`person_of`). Never the first person, an id the input or
/// `for_whom` names, nor the people list: a machine or a pack is refused as no person. It
/// reads no row, writes none and appends no act.
fn read_own_person(
    cx: &ActContext,
    _view: &dyn View,
    input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (): () = args(&READ_OWN, input)?;
    let me = person_of(cx)?;
    Ok(CoreAnswer {
        output: output(&me),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

/// `people.read_invitations`: the invitations that wait now, by
/// `core_people::invitation::waiting`'s one rule. Reads the invitation table alone, writes
/// nothing, and runs nothing out.
fn read_invitations(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (): () = args(&READ_INVITATIONS, input)?;
    let invitations = core_people::invitation::waiting(view, cx.at)
        .into_iter()
        .map(WaitingInvitation::from)
        .collect();
    let answer = WaitingInvitations { invitations };
    Ok(CoreAnswer {
        output: output(&answer),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use core_people::invitation::read_invitation;
    use core_people::{InvitationState, PersonKind};

    fn decode<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> T {
        postcard::from_bytes(bytes).expect("the output decodes")
    }

    // The names, the keys and the row's form of the stand-in pack of the picture face's test below.
    // The core holds none of them: it goes by what a pack declares (`Declaration::file_kinds`).
    const ARTIFACTS_FILE: Name = Name::new("artifacts.file");
    const ARTIFACTS_VERSION: Name = Name::new("artifacts.version");
    const ARTIFACTS_READ: Name = Name::new("artifacts.read");

    fn artifact_file_key(file: Id) -> RowKey {
        RowKey::by_id(TABLE_ENTITY, file)
    }

    fn artifact_version_key(file: Id, version: u64) -> RowKey {
        file_version_key(ARTIFACTS_VERSION, file, version)
    }

    #[derive(Serialize, Deserialize)]
    struct ArtifactVersionAsked {
        artifact: RowKey,
        version: u64,
    }

    #[derive(Serialize, Deserialize)]
    struct ArtifactVersionRow {
        number: u64,
        hash: BlobHash,
        bytes: u64,
        before: Option<u64>,
        made_from: Option<ArtifactVersionAsked>,
        name: String,
        media_type: String,
        archived: bool,
    }

    #[test]
    fn a_withdrawn_invitation_is_not_accepted() {
        let mut bed = Bed::with_owner("ann");
        let ann = person("ann");
        let a = bed.run(&verb("people.invite"), ann, "inv", &InviteArgs { kind: PersonKind::Human, label: "bob".into(), lasts: 1_000, by_link: false, asks_account: false }).unwrap();
        let invited: Invited = decode(&a.output);
        bed.apply(a.batch);
        let w = bed.run(&verb("people.withdraw_invitation"), ann, "w", &InvitationArgs { invitation: invited.invitation }).unwrap();
        bed.apply(w.batch);
        let again = bed.run(&verb("people.accept"), invited.person, "acc", &InvitationArgs { invitation: invited.invitation });
        assert_eq!(word(again), core_people::words::INVITATION_CLOSED);
    }

    // The sole Owner being put out would leave no one who can ever sign for the vault.
    #[test]
    fn the_last_owner_cannot_be_put_out() {
        for rooted in [false, true] {
            let mut bed = Bed::with_owner("ann");
            bed.folded.rooted = rooted;
            let ann = person("ann");
            for how in [PutOutHow::Leave, PutOutHow::Remove] {
                let r = bed.run(&verb("people.put_out"), ann, "out", &PutOutArgs { person: ann, how });
                assert_eq!(word(r), core_grant::words::LAST_OWNER, "rooted: {rooted}");
            }
        }
    }

    #[test]
    fn a_key_move_is_a_signed_act_and_needs_a_root() {
        let bed = Bed::with_owner("ann");
        let mut ks = core_secret::Keystore::in_memory();
        let h = ks.generate();
        let key = ks.public(&h).unwrap();
        let r = bed.run(&verb("people.enrol_key"), person("ann"), "k", &EnrolKeyArgs { person: person("ann"), key, class: KeyClass::Device, possession: None });
        assert_eq!(word(r), words::NEEDS_ROOT);
        let mut rooted = Bed::with_owner("ann");
        rooted.folded.rooted = true;
        let a = rooted
            .run(&verb("people.enrol_key"), person("ann"), "k", &EnrolKeyArgs { person: person("ann"), key, class: KeyClass::Device, possession: None })
            .expect("the draft");
        assert_eq!(a.acts.len(), 1);
        assert_eq!(a.acts[0].kind, core_people::acts::KIND_KEY_ENROLLED);
        assert!(a.batch.is_empty());
    }

    /// Card T24: the recovery root is set with BOTH of its public keys (the authority key, which the
    /// box also holds, and the kit's second key), and the way back in goes through People's
    /// `open_hold`, which exists only for a person with a recovery root.
    #[test]
    fn the_recovery_root_is_set_with_both_keys_and_no_way_back_opens_without_one() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.rooted = true;
        let mut ks = core_secret::Keystore::in_memory();
        let mut public = || {
            let h = ks.generate();
            ks.public(&h).unwrap()
        };
        let (root, anchor, new_key) = (public(), public(), public());
        let args = RecoveryRootArgs { person: person("ann"), root, anchor, possession: None };
        let set = bed.run(&verb("people.set_recovery_root"), person("ann"), "root", &args).expect("the draft");
        let named: core_people::acts::RecoveryRootSet = postcard::from_bytes(&set.acts[0].payload).expect("the payload reads");
        assert_eq!((named.root, named.anchor), (root, anchor), "the act names the box's key and the kit's");
        let signer = ks.generate();
        let possession = ks.sign(&signer, core_people::acts::PURPOSE_KEY_POSSESSION, b"a possession").unwrap();
        let way = WayBackArgs { person: person("ann"), new_key, class: KeyClass::Device, possession, remove: Vec::new() };
        assert_eq!(word(bed.run(&verb("people.start_way_back"), person("ann"), "way", &way)), core_people::words::NO_RECOVERY_ROOT);
    }

    /// On one machine with no root, the put-out ends the yeses over someone's
    /// own data that the person held, as the rooted fold's `holder_went_out` does; let back in, they stay ended.
    #[test]
    fn with_no_root_a_put_out_ends_the_own_data_yeses_the_person_held() {
        let mut bed = Bed::with_owner("ann");
        let ann = person("ann");
        let a = bed.run(&verb("people.invite"), ann, "inv", &InviteArgs { kind: PersonKind::Human, label: "bob".into(), lasts: 1_000, by_link: false, asks_account: false }).unwrap();
        let invited: Invited = decode(&a.output);
        bed.apply(a.batch);
        let acc = bed.run(&verb("people.accept"), invited.person, "acc", &InvitationArgs { invitation: invited.invitation }).unwrap();
        bed.apply(acc.batch);
        bed.folded.people = core_people::person::part_from_rows(&bed.store.snapshot()).into();
        let bob = invited.person;
        let yes = core_grant::fold::OwnDataGive { holder: core_decls::grant::Holder::person(bob), powers: [core_decls::grant::powers::READ].into(), reach: core_grant::Reach::Vault };
        let given = bed.run(&verb("grant.give_own_data"), ann, "yes", &yes).expect("ann's yes over her own data");
        bed.apply(given.batch);
        let id = core_grant::GrantId::of(&[&super::super::act_id(&bed.cx(ann, "yes")).to_stored()]);
        let state = |bed: &Bed| core_grant::rows::part_from_rows(&bed.store.snapshot()).0.own_data_grant(&id).map(|(_, s)| s);
        assert_eq!(state(&bed), Some(core_grant::GrantState::Standing));
        bed.folded.grant = core_grant::rows::part_from_rows(&bed.store.snapshot()).0.into();
        let out = bed.run(&verb("people.put_out"), ann, "out", &PutOutArgs { person: bob, how: PutOutHow::Remove }).expect("bob is removed");
        bed.apply(out.batch);
        assert_eq!(state(&bed), Some(core_grant::GrantState::Ended), "the put-out ended the yes he held");
    }

    #[test]
    fn an_unreadable_invitation_row_is_not_handed() {
        let mut bed = Bed::with_owner("ann");
        let ann = person("ann");
        let a = bed
            .run(
                &verb("people.invite"),
                ann,
                "inv",
                &InviteArgs {
                    kind: PersonKind::Human,
                    label: "bob".into(),
                    lasts: 1_000,
                    by_link: false,
                    asks_account: false,
                },
            )
            .unwrap();
        let invited: Invited = decode(&a.output);
        bed.apply(a.batch);
        let corrupt = core_rows::store::Draft::new(
            core_rows::store::RowKey::by_id(
                core_people::invitation::TABLE_INVITATION,
                id("corrupt invitation"),
            ),
            core_people::invitation::KIND_INVITATION,
            place(),
            b"not a postcard invitation".to_vec(),
        );
        bed.apply(Batch::new().put(corrupt));
        let listed = bed
            .run(&verb("people.read_invitations"), ann, "read", &())
            .unwrap();
        assert!(listed.batch.is_empty() && listed.acts.is_empty());
        let seen: WaitingInvitations = decode(&listed.output);
        assert_eq!(seen.invitations.len(), 1);
        assert_eq!(seen.invitations[0].id, invited.invitation);
        assert_eq!(seen.invitations[0].label, "bob");
    }

    #[test]
    fn picture_face_requires_standing_readable_version_and_omits_unreadable_in_people_read() {
        use core_rows::memory::{EntityBody, EntityId, WriteContext, Writer, WriterClass};
        use core_rows::scope::{Window, level};
        use core_rows::store::{Draft, KindDecl, ReaderRule, Shape};
        use core_scope::Sight;
        use core_scope::reader::{Proved, reader_scope};

        let mut bed = Bed::with_owner("ann");
        let ann = person("ann");
        let bob = {
            let a = bed
                .run(
                    &verb("people.invite"),
                    ann,
                    "inv-bob",
                    &InviteArgs {
                        kind: PersonKind::Human,
                        label: "bob".into(),
                        lasts: 1_000,
                        by_link: false,
                        asks_account: false,
                    },
                )
                .unwrap();
            let invited: Invited = decode(&a.output);
            bed.apply(a.batch);
            let acc = bed
                .run(
                    &verb("people.accept"),
                    invited.person,
                    "acc-bob",
                    &InvitationArgs {
                        invitation: invited.invitation,
                    },
                )
                .unwrap();
            bed.apply(acc.batch);
            bed.folded.people = core_people::person::part_from_rows(&bed.store.snapshot()).into();
            invited.person
        };

        // Declare artifacts.file, artifacts.version and artifacts.read in the bench tables.
        let file_kind = KindDecl::new(
            ARTIFACTS_FILE,
            TABLE_ENTITY,
            Shape::Entity { document: None },
        );
        let version_kind = KindDecl::new(ARTIFACTS_VERSION, ARTIFACTS_VERSION, Shape::Table)
            .read_by(ReaderRule::ReadersOfSources);
        let mut artifacts_decl = core_pack_api::Declaration::new(
            Name::new("artifacts"),
            core_pack_api::Version::new(0, 1, 0),
        );
        artifacts_decl.body = core_pack_api::BodyForm::Compiled;
        artifacts_decl.kinds = vec![file_kind.clone(), version_kind.clone()];
        artifacts_decl.verbs = vec![core_pack_api::VerbDecl::read(
            ARTIFACTS_READ,
            Name::new("artifacts.in"),
            Name::new("artifacts.out"),
        )];
        artifacts_decl.file_kinds = vec![FileKindDecl {
            kind: ARTIFACTS_FILE,
            version_kind: ARTIFACTS_VERSION,
            number_field: "number".into(),
            bytes_field: "hash".into(),
            archived_field: "archived".into(),
            read_verb: ARTIFACTS_READ,
        }];
        let mut core_decl = declaration();
        core_decl.keys = core_machine::settings::setting_keys();
        bed.tables = crate::core_body::part_a::testing::put_together(&core_decl, &[artifacts_decl])
            .expect("core + artifacts declarations put together");

        // Write an uploaded file and standing version 1 with bound bytes at `place()`.
        let snap = bed.store.snapshot();
        let wcx = WriteContext {
            writer: Writer {
                id: ann.0,
                class: WriterClass::Human,
            },
            at: Moment(bed.at),
        };
        let file_id = id("avatar-upload");
        let file_body = EntityBody::new(ARTIFACTS_FILE, "ann.png");
        let file_batch = core_memory::put_entity(
            &snap,
            &file_kind,
            &wcx,
            EntityId(file_id),
            place(),
            &file_body,
            &[],
        )
        .unwrap();
        bed.apply(file_batch);
        let snap = bed.store.snapshot();
        let blob_hash = BlobHash::of(b"png-bytes");
        let vkey = artifact_version_key(file_id, 1);
        let vrow = ArtifactVersionRow {
            number: 1,
            hash: blob_hash,
            bytes: 9,
            before: None,
            made_from: None,
            name: "ann.png".into(),
            media_type: "image/png".into(),
            archived: false,
        };
        let vdraft = Draft::in_form(vkey.clone(), ARTIFACTS_VERSION, place(), &vrow).unwrap();
        let vbatch = core_memory::put_table_row(
            &snap,
            core_memory::SideRows(&snap),
            &|_| true,
            &version_kind,
            &wcx,
            vdraft,
            &[artifact_file_key(file_id)],
        )
        .unwrap();
        bed.apply(vbatch);

        let owner_scope = reader_scope(
            ann.0,
            Moment(bed.at),
            Proved::Owner {
                worlds: &[place().world],
            },
        );
        let no_scope = core_rows::scope::ScopeValue::nothing(bob.0, Moment(bed.at));
        let other_world = Place::whole_world(id("other-world"));
        let bob_other_scope = reader_scope(
            bob.0,
            Moment(bed.at),
            Proved::Sights(&[Sight {
                place: other_world,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }]),
        );

        let run_set = |bed: &Bed,
                       actor: PersonId,
                       scope: core_rows::scope::ScopeValue,
                       args: SetFaceArgs| {
            let mut cx = bed.cx(actor, "set-face");
            cx.scope = scope;
            let snap = bed.store.snapshot();
            let mut facts = bed.facts();
            facts.grant_basis = bed.grant_basis(actor);
            let blobs = |k: &RowKey| {
                if *k == vkey {
                    vec![blob_hash]
                } else {
                    Vec::new()
                }
            };
            facts.large_bytes_of = &blobs;
            let bytes = frame(&args);
            set_own_face(&cx, &snap, &bytes, &facts)
        };

        // Unreadable / missing file is refused with memory.no_such_row (no probing oracle).
        let bogus = run_set(
            &bed,
            ann,
            owner_scope.clone(),
            SetFaceArgs {
                person: None,
                face: Some(Face::File {
                    file: id("missing-file"),
                    version: 1,
                }),
            },
        );
        assert_eq!(word(bogus), core_memory::words::NO_SUCH_ROW);

        let withheld_set = run_set(
            &bed,
            bob,
            bob_other_scope.clone(),
            SetFaceArgs {
                person: None,
                face: Some(Face::File {
                    file: file_id,
                    version: 1,
                }),
            },
        );
        assert_eq!(word(withheld_set), core_memory::words::NO_SUCH_ROW);

        // Owner sets her own picture face, and Bob keeps a numeric face beside it.
        let set_ok = run_set(
            &bed,
            ann,
            owner_scope.clone(),
            SetFaceArgs {
                person: None,
                face: Some(Face::File {
                    file: file_id,
                    version: 1,
                }),
            },
        )
        .unwrap();
        bed.apply(set_ok.batch);
        let set_bob = run_set(
            &bed,
            bob,
            owner_scope.clone(),
            SetFaceArgs {
                person: None,
                face: Some(Face::Number(7)),
            },
        )
        .unwrap();
        bed.apply(set_bob.batch);

        // Owner reads both faces (picture + number); legacy `WhoIsIn` still decodes Bob's face.
        let read_output = |bed: &Bed,
                           actor: PersonId,
                           scope: core_rows::scope::ScopeValue,
                           has_blob: bool| {
            let mut cx = bed.cx(actor, "read-people");
            cx.scope = scope;
            let snap = bed.store.snapshot();
            let mut facts = bed.facts();
            facts.grant_basis = bed.grant_basis(actor);
            let blobs = |k: &RowKey| {
                if has_blob && *k == vkey {
                    vec![blob_hash]
                } else {
                    Vec::new()
                }
            };
            facts.large_bytes_of = &blobs;
            read_who_is_in(&cx, &snap, &[], &facts).unwrap().output
        };
        let read_faces = |bed: &Bed,
                          actor: PersonId,
                          scope: core_rows::scope::ScopeValue,
                          has_blob: bool| {
            decode::<WhoIsInForm>(&read_output(bed, actor, scope, has_blob)).faces
        };
        let raw_ann = read_output(&bed, ann, owner_scope.clone(), true);
        let legacy_ann: WhoIsIn = decode(&raw_ann);
        assert_eq!(legacy_ann.faces, vec![(bob, 7)]);
        let mut expected_both = vec![
            (
                ann,
                FaceSeen::File {
                    file: file_id,
                    version: 1,
                    place: place(),
                },
            ),
            (bob, FaceSeen::Number(7)),
        ];
        expected_both.sort_by_key(|(p, _)| *p);
        assert_eq!(decode::<WhoIsInForm>(&raw_ann).faces, expected_both);
        assert_eq!(read_faces(&bed, bob, no_scope, true), vec![(bob, FaceSeen::Number(7))]);
        assert_eq!(read_faces(&bed, bob, bob_other_scope, true), vec![(bob, FaceSeen::Number(7))]);
        // Missing blob omits Ann's picture face while leaving Bob's numeric face intact.
        assert_eq!(
            read_faces(&bed, ann, owner_scope.clone(), false),
            vec![(bob, FaceSeen::Number(7))]
        );

        // Archiving the version omits Ann's picture face without refusing people.read.
        let snap = bed.store.snapshot();
        let archived_row = ArtifactVersionRow {
            archived: true,
            ..vrow
        };
        let adraft =
            Draft::in_form(vkey.clone(), ARTIFACTS_VERSION, place(), &archived_row).unwrap();
        let abatch = core_memory::put_table_row(
            &snap,
            core_memory::SideRows(&snap),
            &|_| true,
            &version_kind,
            &wcx,
            adraft,
            &[artifact_file_key(file_id)],
        )
        .unwrap();
        bed.apply(abatch);
        assert_eq!(read_faces(&bed, ann, owner_scope, true), vec![(bob, FaceSeen::Number(7))]);
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<()>(Name::new("people.nothing"));
    w.form::<InviteArgs>(Name::new("people.invite_args"));
    w.form::<Invited>(Name::new("people.invited"));
    w.form::<InvitationArgs>(Name::new("people.invitation_args"));
    // Also the output of Pack's `pack.admit_agent` and `pack.admit_agent_of_act`: the form carries People's prefix.
    w.form::<PersonId>(Name::new("people.person"));
    w.form::<AcceptArgs>(Name::new("people.accept_invite_args"));
    w.form::<PutOutArgs>(Name::new("people.put_out_args"));
    w.form::<LetBackInArgs>(Name::new("people.let_back_in_args"));
    // The bare form; `EnrolPinnedKeyArgs` (its fields and the key's own pins) is read first where it is given.
    w.form::<EnrolKeyArgs>(Name::new("people.enrol_key_args"));
    w.form::<BindOwnKeyArgs>(Name::new("people.bind_own_key_args"));
    w.form::<RemoveKeyArgs>(Name::new("people.remove_key_args"));
    w.form::<RecoveryRootArgs>(Name::new("people.recovery_root_args"));
    // The bare form; `WayBackPinnedArgs` is read first where it is given.
    w.form::<WayBackArgs>(Name::new("people.way_back_args"));
    w.form::<WayBackStarted>(Name::new("people.way_back_started"));
    w.form::<HoldArgs>(Name::new("people.hold_args"));
    w.form::<WhoIsInForm>(Name::new("people.who_is_in"));
    w.form::<WaitingInvitations>(Name::new("people.waiting_invitations"));
    w.form::<SetFaceArgs>(Name::new("people.set_own_face_args"));
    w.form::<RenameArgs>(Name::new("people.rename_args"));
    w.form::<EditAliasesArgs>(Name::new("people.edit_aliases_args"));
    w.form::<BindCompanionArgs>(Name::new("people.bind_companion_args"));
    w.form::<UnbindCompanionArgs>(Name::new("people.unbind_companion_args"));
}
