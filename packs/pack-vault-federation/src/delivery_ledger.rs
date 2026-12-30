// PORTED FROM crates/oneiron/src/federation/delivery_record.rs @ fc850abbb26
// with crates/oneiron/src/federation/courtesy_scope.rs @ fc850abbb26.
//! What was delivered (`fed.delivered`): a ledger by pact, epoch and record that states facts of a
//! delivery and gives no standing (not today's Grant, not today's bytes). An ask to delete covers
//! what a pact delivered at an epoch at or before its cutoff, in the places it names as they land
//! here, or in any place the pact delivered when it names none; a place's registration alone proves
//! no record. The rows and the digest are the core's.

use crate::forms::{GuestActorSeen, GuestOrigin};
use crate::{kinds, purposes};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityBody, EntityId};
use core_pack_api::rows::scope::Place;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

/// One delivery, as its row in `fed.delivered` keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Delivery<P, R, G> {
    pub record: R,
    pub pact: [u8; 32],
    /// The pact's epoch the delivery was made under.
    pub epoch: u64,
    /// The Grant it was delivered under.
    pub grant: G,
    pub source_vault: [u8; 32],
    /// The digest of the row as it landed.
    pub digest: [u8; 32],
    /// The place here it landed in.
    pub place: P,
}

/// Immutable delivery provenance carried by a vault-resident guest actor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct DeliveryOrigin<G> {
    pub origin_vault: [u8; 32],
    /// The federation connection / pact identifier.
    pub pact: [u8; 32],
    pub grant: G,
    pub grant_epoch: u64,
}

/// One admitted record as received here. The name alone never identifies its actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestActorProjection<P, R, G> {
    pub actor_id: EntityId,
    pub external_name: String,
    pub record: R,
    pub place: P,
    pub origin: DeliveryOrigin<G>,
}

/// A new epoch (even for the same record) gets a new key, not a new value at the old key.
#[must_use]
pub fn guest_actor_id(
    origin_vault: &[u8; 32],
    pact: &[u8; 32],
    grant: Id,
    grant_epoch: u64,
    external_name: &str,
    record: Id,
) -> EntityId {
    EntityId(Id::of(
        purposes::GUEST_ACTOR,
        &[
            origin_vault,
            pact,
            &grant.to_stored(),
            &grant_epoch.to_le_bytes(),
            external_name.as_bytes(),
            &record.to_stored(),
        ],
    ))
}

/// Project delivery facts, never the current pact or a local person link.
#[must_use]
pub fn project_delivery_origin(
    delivery: &Delivery<Place, Id, Id>,
    external_name: &str,
) -> GuestActorProjection<Place, Id, Id> {
    let origin = DeliveryOrigin {
        origin_vault: delivery.source_vault,
        pact: delivery.pact,
        grant: delivery.grant,
        grant_epoch: delivery.epoch,
    };
    GuestActorProjection {
        actor_id: guest_actor_id(
            &origin.origin_vault,
            &origin.pact,
            origin.grant,
            origin.grant_epoch,
            external_name,
            delivery.record,
        ),
        external_name: external_name.to_owned(),
        record: delivery.record,
        place: delivery.place,
        origin,
    }
}

/// The guest's own facts in Memory. Ids include their rule byte, not just their digest.
#[must_use]
pub fn guest_entity_body(proj: &GuestActorProjection<Place, Id, Id>) -> EntityBody {
    EntityBody::new(kinds::GUEST_ACTOR, proj.external_name.clone())
        .with("origin_vault", hex::encode(&proj.origin.origin_vault))
        .with("pact", hex::encode(&proj.origin.pact))
        .with("grant", proj.origin.grant.to_hex())
        .with("grant_epoch", proj.origin.grant_epoch.to_string())
        .with("record", proj.record.to_hex())
}

/// Only a guest whose recorded facts still name this exact key can speak for a delivery.
#[must_use]
pub fn parse_guest_entity(id: EntityId, place: Place, body: &EntityBody) -> Option<GuestActorSeen> {
    if body.kind != kinds::GUEST_ACTOR {
        return None;
    }
    let fields = &body.fields;
    let stored_id = |key: &str| Id::from_stored(&hex::decode::<33>(fields.get(key)?)?);
    let origin = GuestOrigin {
        origin_vault: hex::decode(fields.get("origin_vault")?)?,
        pact: hex::decode(fields.get("pact")?)?,
        grant: stored_id("grant")?,
        grant_epoch: fields.get("grant_epoch")?.parse().ok()?,
    };
    let record = stored_id("record")?;
    let expected = guest_actor_id(
        &origin.origin_vault,
        &origin.pact,
        origin.grant,
        origin.grant_epoch,
        &body.label,
        record,
    );
    (id == expected).then(|| GuestActorSeen {
        actor_id: id,
        external_name: body.label.clone(),
        place,
        record,
        origin,
        attributed_to: id,
    })
}

/// A replicated claim carries its guest and the delivery it came from, not its transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignClaimAttribution {
    pub attributed_to: EntityId,
    pub origin: DeliveryOrigin<Id>,
    pub record: Id,
    pub predicate: Name,
    pub value: String,
}

pub use ForeignClaimAttribution as AttributedClaim;

#[must_use]
pub fn attribute_foreign_claim(
    proj: &GuestActorProjection<Place, Id, Id>,
    predicate: Name,
    value: String,
) -> ForeignClaimAttribution {
    ForeignClaimAttribution {
        attributed_to: proj.actor_id,
        origin: proj.origin,
        record: proj.record,
        predicate,
        value,
    }
}

impl<P: Ord, R, G> Delivery<P, R, G> {
    /// Whether an ask to delete under `pact`, up to `epoch_cutoff`, naming `places` here (`None`:
    /// every place the pact delivered) covers this delivery.
    #[must_use]
    pub fn covered_by_ask(&self, pact: &[u8; 32], epoch_cutoff: u64, places: Option<&BTreeSet<P>>) -> bool {
        self.pact == *pact && self.epoch <= epoch_cutoff && places.is_none_or(|named| named.contains(&self.place))
    }
}

/// Every record an ask covers, each once, in record order. A covered record this vault no longer
/// holds is still named; the caller reads that.
#[must_use]
pub fn covered_records<P: Ord, R: Ord + Clone, G>(
    ledger: &[Delivery<P, R, G>],
    pact: &[u8; 32],
    epoch_cutoff: u64,
    places: Option<&BTreeSet<P>>,
) -> BTreeSet<R> {
    ledger.iter().filter(|d| d.covered_by_ask(pact, epoch_cutoff, places)).map(|d| d.record.clone()).collect()
}

/// `records` split into the ones in `covered` and the rest, each in `records`' order (FIX 2927: a
/// hold under an answer is placed on the covered copies only, the rest are named as left out).
#[must_use]
pub fn split_covered<R: Ord + Clone>(records: &[R], covered: &BTreeSet<R>) -> (Vec<R>, Vec<R>) {
    records.iter().cloned().partition(|r| covered.contains(r))
}

/// Whether a delete that arrives from the vault `sender` under the Grant `grant` is admitted for `record` (old
/// rule FED-I9, `crates/oneiron/src/federation/delete_authority.rs`): with `only_own_delivery` on (the RISKY
/// Setting `fed.peer_delete.only_own_delivery`), only for a record that same vault delivered under that same
/// Grant. With it off the ledger refuses nothing; the core's delete or erase still judges the act.
///
/// # Errors
/// The refusal, naming the Setting that would let the delete through.
pub fn peer_delete_admitted<P, R: PartialEq, G: PartialEq>(ledger: &[Delivery<P, R, G>], sender: &[u8; 32], grant: &G, record: &R, only_own_delivery: bool) -> Result<(), &'static str> {
    if !only_own_delivery || ledger.iter().any(|d| d.record == *record && d.source_vault == *sender && d.grant == *grant) {
        return Ok(());
    }
    Err("that vault did not deliver this row under this Grant; the Setting fed.peer_delete.only_own_delivery, off, admits it")
}

/// Purpose for the committed-row digest pinned inside a [`Delivery`] row.
pub const PURPOSE_DELIVERED_ROW_DIGEST: Purpose = Purpose::new("fed.delivered.row_digest");

/// Builds the exact 73-byte pact-prefixed delivery ledger key
/// `[pact_32 || epoch.to_be_bytes()_8 || record.to_stored()_33]`.
#[must_use]
pub fn delivery_row_key_bytes(pact: &[u8; 32], epoch: u64, record: Id) -> Vec<u8> {
    let mut key = Vec::with_capacity(73);
    key.extend_from_slice(pact);
    key.extend_from_slice(&epoch.to_be_bytes());
    key.extend_from_slice(&record.to_stored());
    key
}

/// Every record an ask covers, looked up strictly within the pact/epoch range
/// `[pact || 0u64.to_be_bytes()]..=[pact || epoch_cutoff.to_be_bytes() || [0xffu8; 33]]`
/// so unrelated pacts and epochs `> epoch_cutoff` are never scanned.
#[must_use]
pub fn covered_records_indexed<P: Ord, R: Ord + Clone, G>(
    by_key: &BTreeMap<Vec<u8>, Delivery<P, R, G>>,
    pact: &[u8; 32],
    epoch_cutoff: u64,
    places: Option<&BTreeSet<P>>,
) -> BTreeSet<R> {
    let mut start = [0u8; 40];
    start[..32].copy_from_slice(pact);

    let mut end = [0xffu8; 73];
    end[..32].copy_from_slice(pact);
    end[32..40].copy_from_slice(&epoch_cutoff.to_be_bytes());

    by_key
        .range::<[u8], _>((
            Bound::Included(start.as_slice()),
            Bound::Included(end.as_slice()),
        ))
        .filter(|(_, delivery)| delivery.covered_by_ask(pact, epoch_cutoff, places))
        .map(|(_, delivery)| delivery.record.clone())
        .collect()
}

/// Computes the domain-separated 32-byte digest of a committed row's canonical bytes.
#[must_use]
pub fn committed_row_digest(canonical_bytes: &[u8]) -> [u8; 32] {
    *Id::of(PURPOSE_DELIVERED_ROW_DIGEST, &[canonical_bytes]).as_bytes()
}

/// Verifies `delivery.digest` against [`committed_row_digest`] using constant-time 32-byte
/// comparison so peer-supplied digests are never trusted blindly.
#[must_use]
pub fn verify_delivery_digest<P, R, G>(
    delivery: &Delivery<P, R, G>,
    committed_canonical_bytes: &[u8],
) -> bool {
    let expected = committed_row_digest(committed_canonical_bytes);
    delivery
        .digest
        .into_iter()
        .zip(expected)
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delivery(record: u32, pact: u8, epoch: u64, place: u8) -> Delivery<u8, u32, u8> {
        Delivery { record, pact: [pact; 32], epoch, grant: 1, source_vault: [9; 32], digest: [0; 32], place }
    }

    #[test]
    fn an_ask_covers_its_pact_up_to_its_epoch_in_the_places_it_names() {
        let ledger = [delivery(1, 1, 1, 10), delivery(2, 1, 3, 10), delivery(3, 1, 2, 11), delivery(4, 2, 1, 10)];
        assert_eq!(covered_records(&ledger, &[1; 32], 2, None), [1, 3].into());
        assert_eq!(covered_records(&ledger, &[1; 32], 3, Some(&[10].into())), [1, 2].into());
        assert!(covered_records(&ledger, &[1; 32], 3, Some(&BTreeSet::new())).is_empty(), "a place that maps to nothing matches nothing");
    }

    fn rec_id(tag: u8) -> Id {
        const TEST_REC: Purpose = Purpose::new("fed.test.delivery_record");
        Id::of(TEST_REC, &[&[tag]])
    }

    fn id_delivery(record: Id, pact: [u8; 32], epoch: u64, place: u8) -> Delivery<u8, Id, u8> {
        Delivery {
            record,
            pact,
            epoch,
            grant: 1,
            source_vault: [9; 32],
            digest: [0; 32],
            place,
        }
    }

    #[test]
    fn delivery_ledger_indexed_range_and_committed_row_digest_pin() {
        let pact0 = [0x00; 32];
        let pact1 = [0x01; 32];
        let pact2 = [0x02; 32];
        let pact_max = [0xff; 32];

        let ledger = vec![
            id_delivery(rec_id(1), pact0, 0, 10),
            id_delivery(rec_id(2), pact1, 0, 10),
            id_delivery(rec_id(3), pact1, 1, 10),
            id_delivery(rec_id(4), pact1, 2, 11),
            id_delivery(rec_id(5), pact1, 3, 10),
            id_delivery(rec_id(6), pact1, u64::MAX, 10),
            id_delivery(rec_id(7), pact2, 1, 10),
            id_delivery(rec_id(8), pact_max, 0, 12),
        ];

        let mut by_key = BTreeMap::new();
        for d in &ledger {
            let key = delivery_row_key_bytes(&d.pact, d.epoch, d.record);
            assert_eq!(key.len(), 73);
            assert_eq!(&key[..32], &d.pact);
            assert_eq!(&key[32..40], &d.epoch.to_be_bytes());
            assert_eq!(&key[40..73], &d.record.to_stored());
            by_key.insert(key, d.clone());
        }

        // Exact parity with covered_records across pacts, cutoffs, and place filters.
        let place_filters: [Option<BTreeSet<u8>>; 4] = [
            None,
            Some(BTreeSet::from([10])),
            Some(BTreeSet::from([10, 11])),
            Some(BTreeSet::new()),
        ];
        for pact in [pact0, pact1, pact2, pact_max] {
            for cutoff in [0u64, 1, 2, 3, u64::MAX] {
                for places in &place_filters {
                    let expected = covered_records(&ledger, &pact, cutoff, places.as_ref());
                    let actual = covered_records_indexed(&by_key, &pact, cutoff, places.as_ref());
                    assert_eq!(actual, expected);
                }
            }
        }

        // Prove range bounds strictly exclude other pacts and epochs > epoch_cutoff:
        // insert out-of-range keys whose payload claims pact1/epoch 1; indexed lookup must
        // never scan them.
        let mut with_sentinels = by_key.clone();
        let out_pact_key = delivery_row_key_bytes(&pact2, 1, rec_id(90));
        with_sentinels.insert(out_pact_key, id_delivery(rec_id(90), pact1, 1, 10));
        let out_epoch_key = delivery_row_key_bytes(&pact1, 3, rec_id(91));
        with_sentinels.insert(out_epoch_key, id_delivery(rec_id(91), pact1, 1, 10));

        let indexed = covered_records_indexed(&with_sentinels, &pact1, 2, None);
        assert_eq!(indexed, BTreeSet::from([rec_id(2), rec_id(3), rec_id(4)]));
        assert!(!indexed.contains(&rec_id(90)));
        assert!(!indexed.contains(&rec_id(91)));

        // Committed-row digest pinning & constant-time verification.
        let canonical = b"canonical-fed-delivered-row-v1";
        let digest = committed_row_digest(canonical);
        assert_eq!(
            digest,
            *Id::of(PURPOSE_DELIVERED_ROW_DIGEST, &[canonical]).as_bytes()
        );
        let mut pinned = id_delivery(rec_id(10), pact1, 1, 10);
        pinned.digest = digest;
        assert!(verify_delivery_digest(&pinned, canonical));

        // Tampered committed bytes must be rejected.
        let mut tampered_bytes = canonical.to_vec();
        tampered_bytes[0] ^= 0x01;
        assert!(!verify_delivery_digest(&pinned, &tampered_bytes));
        assert!(!verify_delivery_digest(&pinned, b""));

        // Spoofed / tampered peer digests must be rejected at any byte position.
        for idx in [0usize, 15, 31] {
            let mut spoofed = pinned.clone();
            spoofed.digest[idx] ^= 0x80;
            assert!(!verify_delivery_digest(&spoofed, canonical));
        }
        let mut zero_digest = pinned.clone();
        zero_digest.digest = [0u8; 32];
        assert!(!verify_delivery_digest(&zero_digest, canonical));
    }

    proptest::proptest! {
        #[test]
        fn covered_records_indexed_matches_covered_records(
            rows in proptest::collection::vec(
                (
                    0u8..3,
                    proptest::prop_oneof![0u64..6, proptest::strategy::Just(u64::MAX)],
                    0u8..4,
                    0u8..10,
                ),
                0..24,
            ),
            query_pact in 0u8..3,
            cutoff in proptest::prop_oneof![0u64..6, proptest::strategy::Just(u64::MAX)],
            places in proptest::option::of(proptest::collection::btree_set(0u8..4, 0..4)),
        ) {
            let mut by_key = BTreeMap::new();
            for (pact_b, epoch, place, rec_b) in rows {
                let d = id_delivery(rec_id(rec_b), [pact_b; 32], epoch, place);
                by_key.insert(delivery_row_key_bytes(&d.pact, d.epoch, d.record), d);
            }
            let ledger: Vec<_> = by_key.values().cloned().collect();
            let pact = [query_pact; 32];
            let expected = covered_records(&ledger, &pact, cutoff, places.as_ref());
            let actual = covered_records_indexed(&by_key, &pact, cutoff, places.as_ref());
            proptest::prop_assert_eq!(actual, expected);
        }
    }
}
