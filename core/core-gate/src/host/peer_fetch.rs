//! On-demand read and search forwarding port for shallow machines
//! (`oneiron-arch-0023b:518,538`).
//!
//! Pure value types crossing the host/core seam: the shallow machine passes the caller's exact
//! cryptographic proof (`Challenge` + `PresentedWire`), which the serving peer independently
//! verifies through People + Grant + `NarrowedView` before returning any answer or Replica units.

use crate::types::ServedRow;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_machine::MachineId;
use core_people::{Challenge, PersonId, Presented};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place};
use core_rows::store::RowKey;
use core_scope::addressed::Addressed;
use core_scope::audience::Shown;
use core_scope::reader::{Source, Sources};
use core_secret::{PublicKey, Signature};
use serde::{Deserialize, Serialize, Serializer};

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
    SealedKey {
        key: PublicKey,
        signature: Signature,
        channel_binding: [u8; 32],
    },
}

impl From<&Presented> for PresentedWire {
    fn from(p: &Presented) -> Self {
        match p {
            Presented::Key { key, signature } => Self::Key {
                key: *key,
                signature: signature.clone(),
            },
            Presented::SealedKey {
                key,
                signature,
                channel_binding,
            } => Self::SealedKey {
                key: *key,
                signature: signature.clone(),
                channel_binding: *channel_binding,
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
            PresentedWire::SealedKey {
                key,
                signature,
                channel_binding,
            } => Self::SealedKey {
                key,
                signature,
                channel_binding,
            },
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

/// Serializable wire mirror of [`core_scope::audience::Shown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownWire {
    pub row: Id,
    pub place: Place,
    pub written: Moment,
    pub level: u8,
}

impl From<&Shown> for ShownWire {
    fn from(s: &Shown) -> Self {
        Self {
            row: s.row,
            place: s.place,
            written: s.written,
            level: s.level,
        }
    }
}

impl From<ShownWire> for Shown {
    fn from(w: ShownWire) -> Self {
        Self {
            row: w.row,
            place: w.place,
            written: w.written,
            level: w.level,
        }
    }
}

/// Serializable wire mirror of [`core_scope::addressed::Addressed`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressedWire {
    pub recipients: Vec<Id>,
    pub roles: Vec<Name>,
    pub excluded: Vec<Id>,
}

impl From<&Addressed> for AddressedWire {
    fn from(a: &Addressed) -> Self {
        Self {
            recipients: a.recipients.clone(),
            roles: a.roles.clone(),
            excluded: a.excluded.clone(),
        }
    }
}

impl From<AddressedWire> for Addressed {
    fn from(w: AddressedWire) -> Self {
        Self {
            recipients: w.recipients,
            roles: w.roles,
            excluded: w.excluded,
        }
    }
}

/// Serializable wire mirror of [`core_scope::reader::Source`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceWire {
    pub shown: ShownWire,
    pub to: Option<AddressedWire>,
}

impl From<&Source> for SourceWire {
    fn from(s: &Source) -> Self {
        Self {
            shown: ShownWire::from(&s.shown),
            to: s.to.as_ref().map(AddressedWire::from),
        }
    }
}

impl From<SourceWire> for Source {
    fn from(w: SourceWire) -> Self {
        Self {
            shown: w.shown.into(),
            to: w.to.map(Into::into),
        }
    }
}

/// Serializable wire mirror of [`core_scope::reader::Sources`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourcesWire {
    Proved(Vec<SourceWire>),
    Unproved,
}

impl From<&Sources> for SourcesWire {
    fn from(s: &Sources) -> Self {
        match s {
            Sources::Proved(items) => Self::Proved(items.iter().map(SourceWire::from).collect()),
            Sources::Unproved => Self::Unproved,
        }
    }
}

impl From<SourcesWire> for Sources {
    fn from(w: SourcesWire) -> Self {
        match w {
            SourcesWire::Proved(items) => Self::Proved(items.into_iter().map(Into::into).collect()),
            SourcesWire::Unproved => Self::Unproved,
        }
    }
}

/// Serializable wire mirror of [`ServedRow`]. A stored one leaves out what it has not; the link's form names no
/// field, so there each is said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedWire {
    pub key: RowKey,
    pub version: Id,
    pub place: Place,
    pub written: Moment,
    pub part: Option<(u64, u64)>,
    pub readers: Option<Readers>,
    /// Objective 52: the peer says its body was handed this row whole, so the asking machine used it. False where a
    /// search, a walk or a sum there only weighed the row, and where a peer from before this mark cannot say: no use.
    /// It crosses at the end of the answer, not with its row ([`PeerReadResponse`]).
    #[serde(skip)]
    pub handed: bool,
}

impl From<ServedRow> for ServedWire {
    fn from(s: ServedRow) -> Self {
        Self {
            key: s.key,
            version: s.version,
            place: s.place,
            written: s.written,
            part: s.part,
            readers: s.readers,
            handed: false,
        }
    }
}

impl From<ServedWire> for ServedRow {
    fn from(w: ServedWire) -> Self {
        Self {
            key: w.key,
            version: w.version,
            place: w.place,
            written: w.written,
            part: w.part,
            readers: w.readers,
        }
    }
}

/// The outcome of the authorized read on the serving peer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeerReadOutcome {
    Done {
        output: Vec<u8>,
        sources: SourcesWire,
        served: Vec<ServedWire>,
        read_inside: Vec<RowKey>,
        shown: Vec<ShownWire>,
        floor: Option<Readers>,
    },
    Refused {
        refusal: Refusal,
    },
}

/// What the serving peer answers after independently verifying both the requesting machine and
/// the caller's identity, authorization, place scope, and held-row visibility.
///
/// On the link its three fields are followed by [`ServedWire::handed`] of each row served, in their order. The form
/// names no field, so the marks come last: a machine from before them reads the three fields and no further, and its
/// own answer ends where they would begin, which marks no row.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "OnTheLink")]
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

/// [`PeerReadResponse`] as it is read from the link.
#[derive(Deserialize)]
struct OnTheLink {
    outcome: PeerReadOutcome,
    units: Vec<Vec<u8>>,
    opened: Vec<RowKey>,
    #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
    handed: Vec<bool>,
}

impl Serialize for PeerReadResponse {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let served = match &self.outcome {
            PeerReadOutcome::Done { served, .. } => served.as_slice(),
            PeerReadOutcome::Refused { .. } => &[],
        };
        let handed: Vec<bool> = served.iter().map(|row| row.handed).collect();
        (&self.outcome, &self.units, &self.opened, handed).serialize(to)
    }
}

impl From<OnTheLink> for PeerReadResponse {
    fn from(said: OnTheLink) -> Self {
        let mut outcome = said.outcome;
        if let PeerReadOutcome::Done { served, .. } = &mut outcome {
            for (row, handed) in served.iter_mut().zip(said.handed) {
                row.handed = handed;
            }
        }
        Self {
            outcome,
            units: said.units,
            opened: said.opened,
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    /// An answer is read back as it was sent, its served rows with a part and readers of their own or without.
    #[test]
    fn an_answer_crosses_the_link_whole() {
        let id = |label: &[u8]| Id::of(Purpose::new("test.gate.peer_fetch"), &[label]);
        let row = |part, readers| ServedRow {
            key: RowKey::new(Name::new("test.row"), b"key".to_vec()),
            version: id(b"version"),
            place: Place::whole_world(id(b"world")),
            written: Moment(7),
            part,
            readers,
        };
        let served = [row(None, None), row(Some((0, 4)), Some(Readers::level(2)))];
        let sent = PeerReadResponse {
            outcome: PeerReadOutcome::Done {
                output: b"an answer".to_vec(),
                sources: SourcesWire::Unproved,
                served: served.map(Into::into).to_vec(),
                read_inside: Vec::new(),
                shown: Vec::new(),
                floor: None,
            },
            units: vec![b"a unit".to_vec()],
            opened: Vec::new(),
        };
        let bytes = postcard::to_allocvec(&sent).expect("an answer encodes");
        assert_eq!(postcard::from_bytes(&bytes), Ok(sent));
    }
}
