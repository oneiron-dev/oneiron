//! The invitation and its life (step 3, 1.6): invited, then accepted on the one machine it
//! names, or declined, withdrawn or run out.
//!
//! In data (PE-5): the invitation's row names the one machine that admits it, by default the one
//! it was made on; the accept is refused on any other machine. The row travels, so a withdraw
//! made elsewhere is seen; only the named machine writes the accept, so two machines never both
//! admit it, and on that machine the accept is one commit that expects the row's exact version
//! (PE-4).
//!
//! The admission is a signed act of the inviter, made when the invitation is made and carried in
//! the row; the named machine appends it in the commit of the accept (TRIAL[people-7]). That holds
//! a place in the inviter's sequence (gate-j1-4) and lets no invitee accept (gate-j1-15); both are
//! mended beside it, in [`crate::invitee`], and the moves here keep their first-pass behaviour.
//! The Gate's invite writes the row with no signed admission ([`InviteDraft::batch_unsigned`]) and
//! the accept drafts it ([`admission_draft`]), so no number is held between the two; a row that
//! carries one signed at the invite is still appended as it is.
// CHOICE[C53]: an invitation names the one machine that admits it, by default the one it was made on.

use crate::acts::{ActDraft, Admitted, KIND_PERSON_ADMITTED};
use crate::invitee::InvitationProof;
use crate::person::{PERSON_LIFE, PersonMove, PersonRow, PersonState, person_draft};
use crate::{PeoplePart, PersonId, PersonKind, Standing, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, KindDecl, OverLive, RowKey, Shape, View};
use core_vault::SignedAct;
use serde::{Deserialize, Serialize};

/// The id of an invitation is a form of the seam (a pack reads it from the answer of `people.invite`).
pub use core_decls::people::InvitationId;

/// The table invitations live in.
pub const TABLE_INVITATION: Name = Name::new("people.invitation");
/// The declared kind of an invitation's row.
pub const KIND_INVITATION: Name = Name::new("people.invitation");

/// The declaration of the invitation's kind. It travels, so a withdraw made on another machine
/// reaches the one that admits; an old image never brings a closed invitation back (VA-8, PE-4).
pub(crate) fn kind_decl() -> KindDecl {
    let mut k = KindDecl::new(KIND_INVITATION, TABLE_INVITATION, Shape::Table);
    k.over_live = OverLive::Live;
    k
}

/// Where an invitation stands (today's code has the same four and adds the end by time:
/// `crates/oneiron-records/src/federation/shared_act/membership/invitation.rs:4-20`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvitationState {
    Waiting,
    Accepted,
    Declined,
    Withdrawn,
    RanOut,
}

impl InvitationState {
    /// The person's state in table 1.6 that this invitation state stands for.
    pub fn person_state(self) -> PersonState {
        match self {
            InvitationState::Waiting => PersonState::Invited,
            InvitationState::Accepted => PersonState::In,
            _ => PersonState::Outside,
        }
    }
}

/// An invitation's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    pub id: InvitationId,
    /// The id the person will have once in.
    pub person: PersonId,
    pub kind: PersonKind,
    /// The name shown, until the person changes it.
    pub label: String,
    pub inviter: PersonId,
    /// The one machine that admits it (PE-5). A machine's id is plain: Machine sits above People.
    pub machine: Id,
    /// Its end, on the recording clock. The Gate writes a due row of Schedule for it, so that
    /// `tick` runs it out.
    pub ends_at: Moment,
    pub state: InvitationState,
    /// The inviter's signed admission, in a rooted vault. `None` with no root. Made only by the
    /// first pass's [`invite`]; an invitation made by [`crate::invitee::invite_by_link`] carries
    /// the inviter's yes in `proof` instead. Kept in the act's stored form, which leaves the frame's
    /// actor out when the act names none: a row written before the frame could name one reads back.
    #[serde(with = "core_vault::stored::opt")]
    pub admission: Option<SignedAct>,
    /// What the invitee's own proof needs (second pass): the commitment to the link's secret, the
    /// key the invitee will hold if known, the inviter's co-signed terms. `None` for an
    /// invitation of the first pass, which no invitee can prove.
    pub proof: Option<InvitationProof>,
}

pub(crate) fn row_key(id: &InvitationId) -> RowKey {
    RowKey::by_id(TABLE_INVITATION, id.0)
}

pub(crate) fn draft(inv: &Invitation, place: Place) -> Draft {
    Draft::in_form(row_key(&inv.id), KIND_INVITATION, place, inv).expect("an invitation has a stored form")
}

/// Reads an invitation's row, with its version for the expectation of a move.
pub fn read_invitation(view: &dyn View, id: &InvitationId) -> Option<(Invitation, Id)> {
    let row = view.get(&row_key(id))?;
    let inv = row.read_in_form::<Invitation>().ok()?;
    Some((inv, row.version()))
}

/// The invitations that wait at `now`, in id order: exactly what a list of pending invitations
/// shows, for the vault or, filtered by `person`, for one invited person. One that was closed,
/// or whose end has passed, is not shown, whether or not `tick` has run it out yet (PE-4).
pub fn waiting(view: &dyn View, now: Moment) -> Vec<Invitation> {
    let read = |(_, row): (Vec<u8>, core_rows::store::Row)| row.read_in_form::<Invitation>().ok();
    view.scan(&TABLE_INVITATION, b"").into_iter().filter_map(read).filter(|i| i.state == InvitationState::Waiting && now < i.ends_at).collect()
}

/// What [`invite`] gives: the invitation, and in a rooted vault the admission for the inviter to
/// sign. [`InviteDraft::batch`] then writes the row with the signed admission inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteDraft {
    pub invitation: Invitation,
    pub admission: Option<ActDraft>,
}

/// Invite (step 3, 1.6, first row). Whether the inviter holds the power to add people, and
/// whether their role applies it or only proposes, is Grant's: the Gate judges it before.
/// `nonce` is handed in (no randomness here); `lasts` is how long it waits, a Setting.
#[allow(clippy::too_many_arguments)]
pub fn invite(
    part: &PeoplePart,
    inviter: PersonId,
    kind: PersonKind,
    label: &str,
    machine: Id,
    now: Moment,
    lasts: u64,
    nonce: [u8; 32],
    rooted: bool,
) -> Result<InviteDraft, Refusal> {
    if !part.is_in(&inviter) {
        return Err(Refusal::new(words::PERSON_NOT_IN, "the inviter is not in"));
    }
    PERSON_LIFE.go(PersonState::Outside, PersonMove::Invite, PersonState::Invited)?;
    let id = InvitationId::of(&[&inviter.0.to_stored(), &machine.to_stored(), &now.0.to_le_bytes(), &nonce]);
    let person = PersonId::of(&[&id.0.to_stored()]);
    let invitation = Invitation {
        id,
        person,
        kind,
        label: label.to_string(),
        inviter,
        machine,
        ends_at: Moment(now.0.saturating_add(lasts)),
        state: InvitationState::Waiting,
        admission: None,
        proof: None,
    };
    let admission = rooted.then(|| {
        ActDraft::of(KIND_PERSON_ADMITTED, &Admitted { person, kind, invitation: Some(id), rooting: false, first: false })
    });
    Ok(InviteDraft { invitation, admission })
}

impl InviteDraft {
    /// The row of the invitation, carrying the signed admission. Refused when the signed act is
    /// not the admission this draft asked for, or when one is missing or extra.
    pub fn batch(self, admission: Option<SignedAct>, place: Place) -> Result<Batch, Refusal> {
        match (&self.admission, &admission) {
            (None, None) => {}
            (Some(want), Some(got)) if got.body.kind == want.kind && got.body.payload == want.payload => {}
            _ => return Err(Refusal::new(words::ADMISSION_MISMATCH, "the signed admission is not this invitation's")),
        }
        let inv = Invitation { admission, ..self.invitation };
        Ok(Batch::new().expect(row_key(&inv.id), Expected::Absent).put(draft(&inv, place)))
    }

    /// The row of the invitation with NO signed admission inside: nothing is signed at the invite,
    /// so no number of the inviter's sequence is taken, and the inviter may sign anything before
    /// the accept. The accept drafts the admission ([`admission_draft`]) and it is signed and
    /// appended then, taking its signer's next number (mends gate-j1-4 for the first pass's form,
    /// as [`crate::invitee::invite_by_link`] mends it for the link's).
    pub fn batch_unsigned(self, place: Place) -> Result<Batch, Refusal> {
        let inv = Invitation { admission: None, ..self.invitation };
        Ok(Batch::new().expect(row_key(&inv.id), Expected::Absent).put(draft(&inv, place)))
    }
}

/// The admission an accept appends in a rooted vault when the invitation's row carries none
/// ([`InviteDraft::batch_unsigned`]): the same act the first pass's invite drafted, made at the
/// accept, so the key that signs it takes its number then.
pub fn admission_draft(inv: &Invitation) -> ActDraft {
    ActDraft::of(KIND_PERSON_ADMITTED, &Admitted { person: inv.person, kind: inv.kind, invitation: Some(inv.id), rooting: false, first: false })
}

/// What an accept gives: the batch (the closed invitation and the person's row) and, in a rooted
/// vault, the signed admission for the Gate to append and fold in the same commit. The person's
/// Grants are Grant's rows of that commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accepted {
    pub person: PersonId,
    pub batch: Batch,
    pub admission: Option<SignedAct>,
}

pub(crate) fn open(view: &dyn View, id: &InvitationId) -> Result<(Invitation, Id), Refusal> {
    let (inv, version) =
        read_invitation(view, id).ok_or_else(|| Refusal::new(words::INVITATION_UNKNOWN, "no such invitation on this machine"))?;
    if inv.state != InvitationState::Waiting {
        return Err(Refusal::new(words::INVITATION_CLOSED, "the invitation is closed"));
    }
    Ok((inv, version))
}

/// Accept by a holder for the invitee, with the admission the inviter signed at the invite (the
/// first pass's reading). Card T23 ends it: the accept is the invited person's own act, by a key
/// ([`crate::invitee::accept_by_invitee`]).
// TRIAL[join-T23-holder-accept]: the Gate's verb `people.accept` still routes here; this goes with that route.
pub fn accept(view: &dyn View, id: &InvitationId, this_machine: Id, now: Moment, place: Place) -> Result<Accepted, Refusal> {
    let (inv, version) = open(view, id)?;
    if inv.machine != this_machine {
        return Err(Refusal::new(words::WRONG_MACHINE, "this invitation is admitted on another machine"));
    }
    if now >= inv.ends_at {
        return Err(Refusal::new(words::INVITATION_RAN_OUT, "the invitation has run out"));
    }
    // An invitation made by a link asks for its invitee's own proof: no holder accepts it for them.
    if inv.proof.is_some() {
        return Err(Refusal::new(words::NOT_THE_INVITEE, "this invitation is accepted by its invitee, on the proof it asks for"));
    }
    PERSON_LIFE.go(inv.state.person_state(), PersonMove::Accept, PersonState::In)?;
    let row = PersonRow { person: inv.person, kind: inv.kind, standing: Standing::In, label: inv.label.clone(), first: false, face: None };
    let closed = Invitation { state: InvitationState::Accepted, ..inv.clone() };
    let batch = Batch::new()
        .expect(row_key(id), Expected::Version(version))
        .expect(RowKey::by_id(core_rows::memory::TABLE_ENTITY, inv.person.0), Expected::Absent)
        .put(draft(&closed, place))
        .put(person_draft(&row, place));
    Ok(Accepted { person: inv.person, batch, admission: inv.admission })
}

/// What [`admit_brought`] gives: the agent's id, its row, and in a rooted vault the admission for the Gate to sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdmittedBrought {
    pub person: PersonId,
    pub batch: Batch,
    pub admission: Option<ActDraft>,
}

/// The pack tap (one act per pack names its agents): an agent a pack brings, admitted with no invitation, as
/// the act of `by`, the person whose install act named it. Its row lands at once; the admission names no
/// invitation and is `by`'s act, judged by People's rule as any admission by them: they must hold the power to add
/// people. `seed` makes the id (the pack, the agent's name and its digest: a second admission meets the first).
pub fn admit_brought(part: &PeoplePart, by: PersonId, label: &str, seed: &[&[u8]], place: Place, rooted: bool) -> Result<AdmittedBrought, Refusal> {
    if !part.is_in(&by) {
        return Err(Refusal::new(words::PERSON_NOT_IN, "the person whose act named the agent is not in"));
    }
    PERSON_LIFE.go(PersonState::Invited, PersonMove::Accept, PersonState::In)?;
    let person = PersonId::of(seed);
    let row = PersonRow { person, kind: PersonKind::Agent, standing: Standing::In, label: label.to_string(), first: false, face: None };
    let batch = Batch::new().expect(RowKey::by_id(core_rows::memory::TABLE_ENTITY, person.0), Expected::Absent).put(person_draft(&row, place));
    let admission = rooted.then(|| ActDraft::of(KIND_PERSON_ADMITTED, &Admitted { person, kind: PersonKind::Agent, invitation: None, rooting: false, first: false }));
    Ok(AdmittedBrought { person, batch, admission })
}

fn close(view: &dyn View, id: &InvitationId, by: PersonMove, to: InvitationState, place: Place) -> Result<Batch, Refusal> {
    let (inv, version) = open(view, id)?;
    PERSON_LIFE.go(inv.state.person_state(), by, PersonState::Outside)?;
    let closed = Invitation { state: to, ..inv };
    Ok(Batch::new().expect(row_key(id), Expected::Version(version)).put(draft(&closed, place)))
}

/// Decline, by the invited person.
pub fn decline(view: &dyn View, id: &InvitationId, place: Place) -> Result<Batch, Refusal> {
    close(view, id, PersonMove::Decline, InvitationState::Declined, place)
}

/// Withdraw, by the inviter (or a holder of the power, as Grant judges). A row change only
/// (TRIAL[people-8]).
pub fn withdraw(view: &dyn View, id: &InvitationId, place: Place) -> Result<Batch, Refusal> {
    close(view, id, PersonMove::Withdraw, InvitationState::Withdrawn, place)
}

/// Run out, by the core at `tick` once the due row of its end fires.
pub fn run_out(view: &dyn View, id: &InvitationId, now: Moment, place: Place) -> Result<Batch, Refusal> {
    let (inv, _) = open(view, id)?;
    if now < inv.ends_at {
        return Err(Refusal::new(words::INVITATION_NOT_OVER, "the invitation's end has not come"));
    }
    close(view, id, PersonMove::RunOut, InvitationState::RanOut, place)
}
