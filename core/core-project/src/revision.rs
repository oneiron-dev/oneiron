//! A project's signed revisions (step 2, 4.2: "a project's seats are signed revisions of the
//! project's own row, not acts of the vault's log"; ARCH-0067 `#roster-built`,
//! `#project-history-built`).
//!
//! A revision is the whole state of the project's seats as one signer wrote it: the lead, the
//! board, the roster, the links to parents, the goal record, the home room, the project's place
//! and its slice of authority. It names the revision it follows, so a project's history is a
//! chain signed link by link, and a tree where two machines revised at once.

use crate::{ProjectId, Seats, normalized, words};
use core_base::fingerprint::{Id, Purpose};
use core_people::PersonId;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

core_base::typed_id!(
    /// The id of one signed revision: the fingerprint of its body, its signer and its proof.
    pub RevisionId, "project.revision"
);

core_base::typed_id!(
    /// The id of a project card: a proposal that gives nothing until it is confirmed.
    pub CardId, "project.card"
);

/// The purpose a revision is signed under (Secret's one signature format, Project's own purpose).
pub const PURPOSE_REVISION_SIGNATURE: Purpose = Purpose::new("project.revision_signature");
/// The purpose of the digest of the revisions a fold has seen.
pub const PURPOSE_FOLDED: Purpose = Purpose::new("project.folded_history");
/// The purpose of a project's home room id.
pub const PURPOSE_HOME_ROOM: Purpose = Purpose::new("project.home_room");

/// The goal record: "the goal field is optional. It can be vague" [his, 28 Nov 2026]. Data the lead
/// reads; never its prompt (ARCH-0067 `#agents`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// PORTED FROM crates/oneiron/src/workspace_roster/project/goal.rs and goal/ (proposals.rs, interview.rs, admission.rs, limits.rs) @ fc850abbb26: the goal as a claim of the lead's, optional and free text (W3); the interview and a pack's own fields are a pack's rows, not built here. Held by the walk's item 3 (an empty goal and a vague one).
pub struct GoalRecord {
    pub goal: String,
    pub why: Option<String>,
}

/// A project's slice of authority: where its seats may act, and with which powers. "Each parent
/// leader sits on its board with a slice of authority no wider than its own" (ARCH-0079
/// `#stacking`); PJ-3. `None` on either field is "no narrowing": the root project's slice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Slice {
    /// The places the slice reaches; `None`: the whole vault.
    pub places: Option<BTreeSet<Place>>,
    /// The powers a seat may use there; `None`: every power.
    pub powers: Option<BTreeSet<Name>>,
}

impl Slice {
    /// The slice of the root project: the whole vault, every power.
    pub fn whole() -> Slice {
        Slice { places: None, powers: None }
    }
}

/// What a revision is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RevisionKind {
    /// The first revision of a project: written by the confirm of its card, or for the root
    /// project by the first commit. Follows nothing.
    Birth,
    /// A change of the seats by the board or the lead. Follows the revision in force.
    Change,
    /// The board's settling of two revisions that did not see each other: it follows the fork's
    /// anchor and names every branch it saw (ARCH-0067 `#project-history-built`, "Board resolution").
    Resolution { seen: BTreeSet<RevisionId> },
    /// An Owner's seal: the fold restarts at it. It names the seals it supersedes ("The owner's seal").
    Seal { seen: BTreeSet<RevisionId> },
}

/// The body of one revision, as signed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    pub project: ProjectId,
    pub kind: RevisionKind,
    /// The revision this one follows; `None` for a birth (and a seal may name none).
    pub follows: Option<RevisionId>,
    /// Lead, board, members, parents; kept in id order (see [`normalized`]).
    pub seats: Seats,
    pub goal: Option<GoalRecord>,
    /// The home room's id: set at birth and fixed after it.
    pub home_room: Id,
    /// Where the project's own rows sit: set at birth and fixed after it.
    pub place: Place,
    pub slice: Slice,
    /// The signer's moment. It is never read to decide between two revisions: "The row written last
    /// does not settle a fork" (ARCH-0067 `#project-history-built`).
    pub at: Moment,
}

/// How a revision is proved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proof {
    /// Signed by a key, in Secret's one signature format, under [`PURPOSE_REVISION_SIGNATURE`].
    Signed { key: PublicKey, signature: Signature },
    /// Not signed: counts only in a vault with no root, where the one machine's rows stand in for
    /// the fold (step 2, 4.5 start C). The first commit's root birth is one.
    // TRIAL[project-2]: on a bare node nobody holds a key, so a signed history cannot start there; unsigned revisions count only while the vault has no root, and the rooting seals each project: by the Owner's key in start A, by the key that signed People's first admission, for the person it admitted, in start B (`fold::root_seals_for_owner`, `CHOICE[rooting-proof]`).
    Unsigned,
}

/// A revision with its signer and proof: the row body of `project.revision`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// PORTED FROM crates/oneiron/src/workspace_roster/project/revision.rs and crates/oneiron-records/src/workspace_roster/project/revision.rs @ fc850abbb26: the content-addressed signed revision (the id covers body, signer and proof). PJ3 (FIX 3296, ids as 32 numbers in JSON) falls away: the id is core-base's one stored id of 33 bytes. PJ8 (FIX 11119, a flat root-first anchor chain) falls away: a revision names the one revision it follows, so no chain is carried.
pub struct SignedRevision {
    pub body: Revision,
    /// The person who signed. The fold checks that the key speaks for this person.
    pub signer: PersonId,
    pub proof: Proof,
}

/// The bytes a signer signs: the body and the signer, so a signature cannot be moved to another
/// person's name.
pub fn signing_bytes(body: &Revision, signer: PersonId) -> Vec<u8> {
    postcard::to_allocvec(&(body, signer)).expect("a revision holds ids, names, numbers, text and lists, which always encode")
}

impl SignedRevision {
    /// Signs a body with a key of the signer's, kept in a keystore. `None` when the keystore does
    /// not hold the handle.
    pub fn sign(body: Revision, signer: PersonId, keystore: &Keystore, handle: &KeyHandle) -> Option<SignedRevision> {
        let key = keystore.public(handle)?;
        let signature = keystore.sign(handle, PURPOSE_REVISION_SIGNATURE, &signing_bytes(&body, signer))?;
        Some(SignedRevision { body, signer, proof: Proof::Signed { key, signature } })
    }

    /// A revision written with no signature, for a vault with no root.
    pub fn unsigned(body: Revision, signer: PersonId) -> SignedRevision {
        SignedRevision { body, signer, proof: Proof::Unsigned }
    }

    pub fn id(&self) -> RevisionId {
        let body = postcard::to_allocvec(&self.body).expect("a revision encodes");
        let proof = postcard::to_allocvec(&self.proof).expect("a proof encodes");
        RevisionId::of(&[&body, &self.signer.0.to_stored(), &proof])
    }

    /// The checks of form and signature that any machine runs on a revision, also one that arrives
    /// ("A row that arrives is checked for its form and its signature", DESIGN.md 3.13). Whether
    /// the key speaks for the signer, and whether the signer held a seat, is the fold's.
    pub fn check_form(&self) -> Result<(), Refusal> {
        let b = &self.body;
        let shape_fits = match b.kind {
            RevisionKind::Birth => b.follows.is_none(),
            RevisionKind::Change | RevisionKind::Resolution { .. } => b.follows.is_some(),
            RevisionKind::Seal { .. } => true,
        };
        if !shape_fits {
            return Err(Refusal::new(words::MALFORMED, "a birth follows nothing; a change and a resolution follow one revision"));
        }
        if b.seats != normalized(&b.seats) {
            return Err(Refusal::new(words::SEATS_NOT_IN_ORDER, "the seats of a revision are kept in id order, each once"));
        }
        if let Proof::Signed { key, signature } = &self.proof
            && !core_secret::verify(key, PURPOSE_REVISION_SIGNATURE, &signing_bytes(b, self.signer), signature)
        {
            return Err(Refusal::new(words::BAD_SIGNATURE, "the signature does not verify for this revision and signer"));
        }
        Ok(())
    }
}

/// The id of a project's home room. "The PROJECT row carries the room's id as `home_room` and the
/// room carries the project's id. No new entity" (ARCH-0067 `#agents`). The room's roster is
/// Scope's; for a home room it is the project's roster ([`crate::read::roster`]).
pub fn home_room_of(project: ProjectId) -> Id {
    Id::of(PURPOSE_HOME_ROOM, &[&project.0.to_stored()])
}

/// The place of a project's own rows: one world, the project's own id on the project axis.
pub fn place_of(project: ProjectId, world: Id) -> Place {
    use core_rows::scope::Axis;
    Place { world, facet: Axis::Whole, relationship: Axis::Whole, project: Axis::One(project.0) }
}

/// The digest of a set of revision ids: what a fold saw.
pub fn folded_digest(ids: &BTreeSet<RevisionId>) -> Id {
    let parts: Vec<[u8; 33]> = ids.iter().map(|r| r.0.to_stored()).collect();
    let refs: Vec<&[u8]> = parts.iter().map(|p| p.as_slice()).collect();
    Id::of(PURPOSE_FOLDED, &refs)
}
