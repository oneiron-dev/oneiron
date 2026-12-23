//! On-demand read and search forwarding port for shallow machines
//! (`oneiron-arch-0023b:518,538`).
//!
//! Pure value types crossing the host/core seam: the shallow machine passes the caller's exact
//! cryptographic proof (`Challenge` + `PresentedWire`), which the serving peer independently
//! verifies through People + Grant + `NarrowedView` before returning any answer or Replica units.

use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_machine::MachineId;
use core_people::{Challenge, PersonId, Presented};
use core_rows::scope::Place;
use core_rows::store::RowKey;
use core_secret::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// Serializable wire mirror of [`core_people::Presented`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresentedWire {
    Key {
        key: PublicKey,
        signature: Signature,
    },
    Kit {
        key: PublicKey,
        signature: Signature,
        second: Signature,
    },
    SignIn {
        person: PersonId,
        vouch: Signature,
    },
    Account {
        person: PersonId,
        subject: Id,
        vouch: Signature,
    },
    OneMachine,
}

impl From<&Presented> for PresentedWire {
    fn from(p: &Presented) -> Self {
        match p {
            Presented::Key { key, signature } => Self::Key {
                key: *key,
                signature: signature.clone(),
            },
            Presented::Kit {
                key,
                signature,
                second,
            } => Self::Kit {
                key: *key,
                signature: signature.clone(),
                second: second.clone(),
            },
            Presented::SignIn { person, vouch } => Self::SignIn {
                person: *person,
                vouch: vouch.clone(),
            },
            Presented::Account {
                person,
                subject,
                vouch,
            } => Self::Account {
                person: *person,
                subject: *subject,
                vouch: vouch.clone(),
            },
            Presented::OneMachine => Self::OneMachine,
        }
    }
}

impl From<PresentedWire> for Presented {
    fn from(w: PresentedWire) -> Self {
        match w {
            PresentedWire::Key { key, signature } => Self::Key { key, signature },
            PresentedWire::Kit {
                key,
                signature,
                second,
            } => Self::Kit {
                key,
                signature,
                second,
            },
            PresentedWire::SignIn { person, vouch } => Self::SignIn { person, vouch },
            PresentedWire::Account {
                person,
                subject,
                vouch,
            } => Self::Account {
                person,
                subject,
                vouch,
            },
            PresentedWire::OneMachine => Self::OneMachine,
        }
    }
}

/// A shallow machine's request to a peer machine (home / full copy) to execute an authorized
/// read verb for a caller whose proof was presented to the shallow machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerReadRequest {
    /// The requesting (shallow) machine.
    pub from_machine: MachineId,
    /// The exact challenge the shallow machine issued for this call (bound to vault and `from_machine`).
    pub challenge: Challenge,
    /// The caller's cryptographic proof over `challenge`, verified independently by the serving peer.
    pub presented: PresentedWire,
    /// Optional `for_whom` holder from the call.
    pub for_whom: Option<Holder>,
    /// The read verb to run.
    pub verb: Name,
    /// Encoded `ActInput` bytes.
    pub input: Vec<u8>,
    /// The place the call is judged at.
    pub place: Place,
    /// True when the shallow machine wants authentic Replica units for the authorized rows served
    /// to this caller so it can store them locally and follow future updates; false for pure search
    /// forwarding.
    pub want_units: bool,
}

/// The outcome of the authorized read on the serving peer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeerReadOutcome {
    Done { output: Vec<u8> },
    Refused { refusal: Refusal },
}

/// What the serving peer answers after independently verifying both the requesting machine and
/// the caller's identity, authorization, place scope, and held-row visibility.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerReadResponse {
    pub outcome: PeerReadOutcome,
    /// Encoded Replica `Unit`s (`core_replica::encode`) for ONLY the rows that the caller was
    /// authorized to see AND the requesting machine's `Carriage` admits (carrying full `with`
    /// holders/lineage and `row.readers`).
    pub units: Vec<Vec<u8>>,
    /// Root keys (`TABLE_CONVERSATION`, `TABLE_ENTITY`, etc.) the shallow machine should persist
    /// in `replica.follows` via `say_opened` so future sync automatically pushes updates to them.
    pub opened: Vec<RowKey>,
}

/// Host-filled transport port for on-demand peer reads and search forwarding.
/// Empty by default (offline / standalone).
pub trait PeerFetchPort: Send + Sync {
    /// Forward `request` to peer machine `to`. Must return `Err` with `replica.peer_unreachable`
    /// when `to` cannot be reached.
    fn fetch_read(
        &self,
        to: MachineId,
        request: &PeerReadRequest,
    ) -> Result<PeerReadResponse, Refusal>;
}
