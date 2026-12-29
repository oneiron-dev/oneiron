//! The receipt (DESIGN.md 3.10: "who, when, on what basis, what changed"; GA-1), stored as a head and lines
//! (card T21): its id, the head's row at the act's place, and one line for each row the commit changed, each
//! a row of its own at the place of the row it names.
//!
//! Receipts through the switch (the owner's ruling ENC-SWITCH-SIGNATURES, 3 Dec 2026; the switch's design, part 12):
//! a machine signs a receipt's head as stored, Ed25519 + ML-DSA-87 by default ([`sign_receipt`]); the signature
//! names the parts that signed it, and [`verify_receipt`] judges it against the machine's pinned keys, a format-1
//! (Ed25519-only) signature as a legacy, classical-only mark. The head's stored bytes are what is signed, so no byte
//! of a receipt, old or new, changes.

use crate::kinds::{
    KIND_RECEIPT, KIND_RECEIPT_LINE, KIND_RECEIPT_LINE_HERE, KIND_RECEIPT_OF_ARRIVAL,
    TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_RECEIPT_OF_ARRIVAL,
    is_receipt_kind, model_numbers,
};
use crate::types::{CallId, Receipt, ReceiptEnd, ReceiptId};
use crate::view::Reader;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Register};
use core_rows::scope::Place;
use core_rows::store::{KindDecl, Op, Row, RowKey, Stamp, View};
use core_scope::ScopeValueRules;
use core_secret::{
    KeyHandle, Keystore, PublicKey, Signature, SignaturePart, SignatureUse, SignatureVerdict,
    SignerKeys,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The purpose a line's key is made under.
pub(super) const PURPOSE_LINE: Purpose = Purpose::new("gate.receipt_line");
/// The purpose a receipt's head is signed under.
pub(super) const PURPOSE_RECEIPT_SIGNATURE: Purpose = Purpose::new("gate.receipt_signature");
/// The kind and table of a receipt's signature: a row of its own beside the head, keyed by the receipt's id, at the
/// head's place. Only a receipt that travels is signed, so the row travels too.
pub const KIND_RECEIPT_SIGNATURE: Name = Name::new("gate.receipt_signature");
pub const TABLE_RECEIPT_SIGNATURE: Name = Name::new("gate.receipt_signature");
/// The kind and table of a place's opening ([`PlaceOpening`]): a row at each place where a signed receipt has a line
/// that travels, keyed by the receipt's id and that place's commitment.
pub const KIND_RECEIPT_PLACE_OPENING: Name = Name::new("gate.receipt_place_opening");
pub const TABLE_RECEIPT_PLACE_OPENING: Name = Name::new("gate.receipt_place_opening");

/// A machine's signature over one receipt's head as stored and the lines that travel with it. It names the receipt
/// and the signer; the parts that signed it are named by the signature itself ([`ReceiptSignature::parts_named`])
/// and proved by [`verify_receipt`]. The commit that stores the head stores it as a row of its own kind
/// ([`KIND_RECEIPT_SIGNATURE`]); it holds ids and a signature, and can NOT reach the rows the lines name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptSignature {
    pub receipt: ReceiptId,
    pub signer: PublicKey,
    pub signature: Signature,
    /// The digest of [`ReceiptSignature::place_commitments`], signed with the head: a line dropped, added or changed
    /// on the way at a place a reader holds leaves its lines unproved ([`receipt_verdict`]). `None` in a signature made
    /// before the lines were signed. Left out of the bytes when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Id>,
    /// One commitment for each place where the receipt has a line that TRAVELS, in the order of their values
    /// ([`place_commitment`]: a salt drawn for that place, the receipt, the place, and each line's key, kind and read
    /// class). The salt is stored at that place alone ([`PlaceOpening`]): a copy opens the commitments of the places
    /// it holds, and learns of the others their number and NOT where they are or what keys they name. Left out of the
    /// bytes when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub place_commitments: Vec<Id>,
}

/// What a copy that holds a place opens that place's commitment with ([`ReceiptSignature::place_commitments`]): the
/// salt drawn for it when the receipt was signed. A row AT that place ([`KIND_RECEIPT_PLACE_OPENING`]), so only the
/// readers of that place hold it, beside that place's lines (which name the same keys in clear there); it names no row
/// and no other place, and gives a copy that does not hold that place nothing to confirm a guess with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceOpening {
    pub receipt: ReceiptId,
    #[serde(with = "core_rows::form::bytes32")]
    pub salt: [u8; 32],
}

impl ReceiptSignature {
    /// The parts the signature names, unchecked: what a reader shows beside the verdict of [`verify_receipt`].
    pub fn parts_named(&self) -> &'static [SignaturePart] {
        core_secret::parts_named(&self.signature)
    }
}

/// The bytes of a receipt's head as its row stores them: the stored form with names, with no list of what changed.
/// What [`rows`] writes and what a receipt's signature is over.
fn head_bytes(receipt: &Receipt) -> Vec<u8> {
    // Project the head explicitly: struct update from a clone would also copy all discarded keys.
    core_rows::form::encode(&Receipt {
        id: receipt.id, call: receipt.call, verb: receipt.verb.clone(), actor: receipt.actor,
        for_whom: receipt.for_whom, place: receipt.place, at: receipt.at, machine: receipt.machine,
        under: receipt.under.clone(), end: receipt.end, word: receipt.word.clone(),
        changed: Vec::new(), acts: receipt.acts.clone(), outer: receipt.outer,
        proved: receipt.proved.clone(), made_with: receipt.made_with.clone(), carried: receipt.carried.clone(),
        cost: receipt.cost.clone(), partial: receipt.partial, versions_beside: Vec::new(),
    })
    .expect("a receipt encodes: every field is plain data")
}

/// The digest of a receipt's lines that travel at one place, each as its key, kind and read class, sorted and each
/// once (`admitted` narrows a reader's lines by the read class, so it is signed too).
fn lines_digest<'a>(lines: impl IntoIterator<Item = &'a ReceiptLine>) -> Id {
    let lines: BTreeSet<(&RowKey, &Name, Option<u8>)> = lines
        .into_iter()
        .map(|line| (&line.key, &line.kind, line.read_class))
        .collect();
    Id::of(
        PURPOSE_RECEIPT_SIGNATURE,
        &[
            b"the lines that travel, with their kind and read class",
            &postcard::to_allocvec(&lines).expect("lines encode"),
        ],
    )
}

/// The lines that travel, place by place.
fn lines_by_place<'a>(
    lines: impl IntoIterator<Item = &'a (Place, ReceiptLine)>,
) -> BTreeMap<Place, Vec<&'a ReceiptLine>> {
    let mut by_place: BTreeMap<Place, Vec<&ReceiptLine>> = BTreeMap::new();
    for (place, line) in lines {
        by_place.entry(*place).or_default().push(line);
    }
    by_place
}

/// The commitment to a receipt's lines that travel at one place: over that place's salt, the receipt, the place and
/// the lines ([`lines_digest`]). Without the salt, which only that place's readers hold, it confirms no guess.
fn place_commitment<'a>(
    salt: &[u8; 32],
    receipt: &ReceiptId,
    place: &Place,
    lines: impl IntoIterator<Item = &'a ReceiptLine>,
) -> Id {
    let place = postcard::to_allocvec(place).expect("a place encodes");
    Id::of(
        PURPOSE_RECEIPT_SIGNATURE,
        &[
            b"one place's lines that travel, salted",
            salt,
            &receipt.0.to_stored(),
            &place,
            &lines_digest(lines).to_stored(),
        ],
    )
}

/// What a signature binds to its head: the digest of the places' commitments, in the order of their values.
fn commitments_digest(commitments: &[Id]) -> Id {
    Id::of(
        PURPOSE_RECEIPT_SIGNATURE,
        &[
            b"the commitments of the places where lines travel",
            &postcard::to_allocvec(commitments).expect("ids encode"),
        ],
    )
}

/// The key of a place's opening: the receipt's id, then the commitment it opens.
fn opening_key(receipt: &ReceiptId, commitment: &Id) -> RowKey {
    RowKey::new(
        TABLE_RECEIPT_PLACE_OPENING,
        [receipt.0.to_stored(), commitment.to_stored()].concat(),
    )
}

/// What a receipt's signature is over: its head, then the digest of its lines that travel when the signature names one.
fn signed_bytes(receipt: &Receipt, lines: Option<Id>) -> Vec<u8> {
    signed_bytes_with_head(head_bytes(receipt), lines)
}

fn signed_bytes_with_head(mut bytes: Vec<u8>, lines: Option<Id>) -> Vec<u8> {
    if let Some(digest) = lines {
        bytes.extend(digest.to_stored());
    }
    bytes
}

/// Whether a row's line stays on this machine (card T21): every line of an arrival's receipt, and the line of a row
/// whose kind stays or that no declaration in force names. Every other line travels as its row does.
fn line_stays_here(receipt: &Receipt, kind: &Name, kinds: &Register<KindDecl>) -> bool {
    receipt.end == ReceiptEnd::Received || !kinds.get(kind).is_some_and(KindDecl::travels)
}

/// The lines of one receipt that travel, each with its place, as the view gives them.
fn travelling_lines(view: &dyn View, id: &ReceiptId) -> Vec<(Place, ReceiptLine)> {
    view.scan(&TABLE_RECEIPT_LINE, &id.0.to_stored())
        .into_iter()
        .filter_map(|(_, row)| row.read::<ReceiptLine>().map(|line| (row.place, line)))
        .collect()
}

/// How the lines of a receipt that this view holds stand against its signature. The places this copy holds of the
/// receipt are those where it holds a line or an opening; each must hold exactly one opening, and that opening must
/// open a commitment the signature states over the lines held there. `Some(true)` when every stated commitment is
/// opened here, `Some(false)` when the places here are proved and the others are places this copy is not sent,
/// `None` when a place here holds other lines (one dropped, added or changed on the way, every line of it dropped,
/// or its opening dropped or changed).
fn lines_held(view: &dyn View, id: &ReceiptId, signed: &ReceiptSignature) -> Option<bool> {
    if signed.lines != Some(commitments_digest(&signed.place_commitments)) {
        return None;
    }
    let travelling = travelling_lines(view, id);
    let lines = lines_by_place(&travelling);
    let mut openings: BTreeMap<Place, Vec<PlaceOpening>> = BTreeMap::new();
    for (_, row) in view.scan(&TABLE_RECEIPT_PLACE_OPENING, &id.0.to_stored()) {
        openings.entry(row.place).or_default().push(
            row.read_in_form::<PlaceOpening>()
                .ok()
                .filter(|opening| opening.receipt == *id)?,
        );
    }
    if lines.keys().any(|place| !openings.contains_key(place)) {
        return None;
    }
    let mut opened = BTreeSet::new();
    for (place, at) in &openings {
        let [opening] = at.as_slice() else {
            return None;
        };
        let commitment = place_commitment(
            &opening.salt,
            id,
            place,
            lines.get(place).into_iter().flatten().copied(),
        );
        if !signed.place_commitments.contains(&commitment) || !opened.insert(commitment) {
            return None;
        }
    }
    Some(opened.len() == signed.place_commitments.len())
}

/// Signs a receipt's head and its lines that travel with a kept key, as the rule of receipts writes
/// (`core_secret::SignatureUse::Receipt`): Ed25519 + ML-DSA-87; with it, the opening of each place's commitment, drawn
/// here, to be stored at that place, in the order of the commitments. `None` when the key is not kept here, or is not
/// the key of the machine the head names (`core_machine::MachineId::of_key`): a machine signs its own receipts only.
pub fn sign_receipt(
    receipt: &Receipt,
    travelling: &[(Place, ReceiptLine)],
    keystore: &Keystore,
    key: &KeyHandle,
) -> Option<(ReceiptSignature, Vec<(Place, PlaceOpening)>)> {
    sign_receipt_with_head(head_bytes(receipt), receipt, travelling, keystore, key)
}

fn sign_receipt_with_head(
    head: Vec<u8>, receipt: &Receipt, travelling: &[(Place, ReceiptLine)],
    keystore: &Keystore, key: &KeyHandle,
) -> Option<(ReceiptSignature, Vec<(Place, PlaceOpening)>)> {
    let signer = keystore
        .public(key)
        .filter(|signer| core_machine::MachineId::of_key(signer).0 == receipt.machine)?;
    let opened = |(place, lines): (Place, Vec<&ReceiptLine>)| {
        let opening = PlaceOpening {
            receipt: receipt.id,
            salt: crate::open::fresh_bytes(b"gate.receipt_place_opening"),
        };
        (
            place_commitment(&opening.salt, &receipt.id, &place, lines),
            (place, opening),
        )
    };
    let openings: BTreeMap<Id, (Place, PlaceOpening)> =
        lines_by_place(travelling).into_iter().map(opened).collect();
    let place_commitments: Vec<Id> = openings.keys().copied().collect();
    let lines = Some(commitments_digest(&place_commitments));
    let signature = keystore.sign_for_use(
        key,
        SignatureUse::Receipt,
        PURPOSE_RECEIPT_SIGNATURE,
        &signed_bytes_with_head(head, lines),
    )?;
    Some((
        ReceiptSignature {
            receipt: receipt.id,
            signer,
            signature,
            lines,
            place_commitments,
        },
        openings.into_values().collect(),
    ))
}

/// The rows of a receipt's signature, made with the machine's kept key in the commit that stores the head: the
/// signature at the head's place, then each place's opening at that place. None for the receipt of an arrival, which
/// stays on this machine and is not signed, and when the key is not kept here.
pub(crate) fn signature_rows(
    receipt: &Receipt,
    travelling: &[(Place, ReceiptLine)],
    keystore: &Keystore,
    key: &KeyHandle,
    stamp: &Stamp,
    head: &[u8],
) -> Vec<(RowKey, Row)> {
    // An arrival's receipt is not signed at all: asked before the signature, so no ML-DSA-87 signature is made and dropped.
    let Some((signed, openings)) = (receipt.end != ReceiptEnd::Received)
        .then(|| sign_receipt_with_head(head.to_vec(), receipt, travelling, keystore, key))
        .flatten()
    else {
        return Vec::new();
    };
    let row = |kind, place, body| Row::new(kind, place, *stamp, body);
    let body = core_rows::form::encode(&signed)
        .expect("a receipt's signature encodes: every field is plain data");
    let mut rows = vec![(
        RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0),
        row(KIND_RECEIPT_SIGNATURE, receipt.place, body),
    )];
    for (commitment, (place, opening)) in signed.place_commitments.iter().zip(openings) {
        let body = core_rows::form::encode(&opening)
            .expect("an opening encodes: every field is plain data");
        rows.push((
            opening_key(&receipt.id, commitment),
            row(KIND_RECEIPT_PLACE_OPENING, place, body),
        ));
    }
    rows
}

/// The stored signature of a receipt, when the view holds it: judge it with [`verify_receipt`] against the pins of
/// the machine that signed it.
pub fn read_receipt_signature(view: &dyn View, id: &ReceiptId) -> Option<ReceiptSignature> {
    view.get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, id.0))?
        .read_in_form()
        .ok()
}

/// What a reader learns of a stored receipt's signature ([`receipt_verdict`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptJudged {
    /// The view holds no signature for this receipt: a receipt of an arrival, or one made before receipts were signed.
    NotSigned,
    /// The receipt is signed, and this machine's fold holds no trusted pin of the machine its head names (the
    /// machine has not pinned its key, or pinned two apart): nothing is proved, and nothing is shown as verified.
    NoTrustedPin,
    /// The head's signature verifies against the trusted pins with this verdict, but at a place this view holds the
    /// lines that travel are not the lines it signed: one was dropped, added or changed on the way. What changed is
    /// NOT proved, and nothing is shown as verified.
    LinesNotProved(SignatureVerdict),
    /// The head's signature verifies with this verdict and every place this view holds has the lines it signed, but
    /// it signed lines at places this view does not hold (a copy that is not sent them, or a place whose every line
    /// was dropped: the two look alike). What changed at the places here is proved; at the others nothing is.
    PlacesNotHere(SignatureVerdict),
    /// Judged against the trusted pins: `Dual` for a new receipt, `Refused` for a head, a signer or a signature
    /// that is not that machine's.
    By(SignatureVerdict),
}

/// THE READER'S JUDGEMENT of a stored receipt (the owner's ruling ENC-SWITCH-SIGNATURES): the verdict of its
/// signature row against the TRUSTED pins of the machine its head names, as this machine's fold holds them: the
/// pins of the first act when that machine signs with the vault's root key, else the key the machine pinned itself
/// (`machine.signing_key_pinned`). It never trusts a key the signature row itself names, and with no trusted pin
/// it says so instead of a verdict. It reads and can NOT change a receipt.
pub fn receipt_verdict(
    view: &dyn View,
    folded: &core_gate_read::folded::Folded,
    receipt: &Receipt,
) -> ReceiptJudged {
    let Some(signed) = read_receipt_signature(view, &receipt.id) else {
        return ReceiptJudged::NotSigned;
    };
    let machine = core_machine::MachineId(receipt.machine);
    let of_the_root = folded
        .machine
        .record(&machine)
        .and_then(|record| folded.vault.pins_of(&record.key));
    match of_the_root.or_else(|| folded.machine.signing_keys_of(&machine)) {
        Some(trusted) => match verify_receipt(receipt, &signed, &trusted) {
            SignatureVerdict::Refused => ReceiptJudged::By(SignatureVerdict::Refused),
            verdict => match lines_held(view, &receipt.id, &signed) {
                Some(true) => ReceiptJudged::By(verdict),
                Some(false) => ReceiptJudged::PlacesNotHere(verdict),
                None => ReceiptJudged::LinesNotProved(verdict),
            },
        },
        None => ReceiptJudged::NoTrustedPin,
    }
}

/// Judges a receipt's signature against the signer's PINNED keys: `Dual` for a new receipt, `LegacyClassicalOnly`
/// for an Ed25519-only one, `Refused` for another receipt, another signer, a changed head or a bad signature.
/// Refused too when the pins are not of the machine the head names, and for a dual record that does not meet the
/// rule of receipts (Ed25519 + SLH-DSA is no dual receipt); the legacy mark stays as it is.
pub fn verify_receipt(
    receipt: &Receipt,
    signed: &ReceiptSignature,
    pinned: &SignerKeys,
) -> SignatureVerdict {
    let of_the_machine = core_machine::MachineId::of_key(&pinned.classical).0 == receipt.machine;
    if signed.receipt != receipt.id || signed.signer != pinned.classical || !of_the_machine {
        return SignatureVerdict::Refused;
    }
    match core_secret::verify_verdict(
        pinned,
        PURPOSE_RECEIPT_SIGNATURE,
        &signed_bytes(receipt, signed.lines),
        &signed.signature,
    ) {
        dual @ SignatureVerdict::Dual(_)
            if !dual.meets(core_secret::rule_of(SignatureUse::Receipt)) =>
        {
            SignatureVerdict::Refused
        }
        verdict => verdict,
    }
}

/// Like [`receipt_verdict`], deterministically scoping ML-DSA-87 verification through `provider`
/// without reading or mutating process-global provider state.
pub fn receipt_verdict_with_provider(
    provider: core_secret::signing::MlDsa87ProviderId,
    view: &dyn View,
    folded: &core_gate_read::folded::Folded,
    receipt: &Receipt,
) -> ReceiptJudged {
    core_secret::signing::with_mldsa87_provider(provider, || receipt_verdict(view, folded, receipt))
}

/// Like [`verify_receipt`], deterministically scoping ML-DSA-87 verification through `provider`
/// without reading or mutating process-global provider state.
pub fn verify_receipt_with_provider(
    provider: core_secret::signing::MlDsa87ProviderId,
    receipt: &Receipt,
    signed: &ReceiptSignature,
    pinned: &SignerKeys,
) -> SignatureVerdict {
    core_secret::signing::with_mldsa87_provider(provider, || {
        verify_receipt(receipt, signed, pinned)
    })
}

/// One line of a receipt (card T21): one row the act's commit put or deleted, named by its key and its kind,
/// with its read class. Never the row's content, and no hash of it. The line is a row at the place of the row
/// it names, so whoever is given rows by place is given the lines of the rows they may read and no other.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptLine {
    pub receipt: ReceiptId,
    pub key: RowKey,
    pub kind: Name,
    /// The row's level, when it is a row of Memory's that says one.
    // TRIAL[gate-t21-read-class]: a row outside Memory carries no read class, and a side row put in the same commit as the row it is about reads none; such a line is narrowed by its place alone.
    pub read_class: Option<u8>,
}

/// The line of `receipt` for one changed row.
fn line_of(receipt: &Receipt, c: &Changed) -> ReceiptLine {
    ReceiptLine {
        receipt: receipt.id,
        key: c.key.clone(),
        kind: c.kind.clone(),
        read_class: c.read_class,
    }
}

/// One row a change puts or deletes: what the receipt's line says of it and the place the line sits at.
pub(super) struct Changed {
    pub key: RowKey,
    place: Place,
    kind: Name,
    read_class: Option<u8>,
}

fn end_tag(end: ReceiptEnd) -> u8 {
    match end {
        ReceiptEnd::Applied => 1,
        ReceiptEnd::Refused => 2,
        ReceiptEnd::Held => 3,
        ReceiptEnd::Dropped => 4,
        ReceiptEnd::IntentWritten => 5,
        ReceiptEnd::OutcomeRecorded => 6,
        ReceiptEnd::FirstCommit => 7,
        ReceiptEnd::Received => 8,
        ReceiptEnd::ReadLeft => 9,
    }
}

/// The id of a receipt (card T21, its last pass): minted from the machine that writes it, the call, how
/// it ended, and which receipt of that call with that end it is on this machine. Nothing a reader may
/// not see is in it: not the Store's commit number, so two vaults that differ by a hidden write give
/// the same ids. Receipts travel: two machines that make the same core commit write two receipts, and
/// neither meets the other's as a row that is "no longer as expected".
// TRIAL[gate-g5-3]: a retried refusal and a second intent of one call end alike; they are told apart by their number among the receipts of that call and end that `before` holds, where the trial used the commit's number.
pub(crate) fn receipt_id(
    before: &dyn View,
    machine: &core_base::fingerprint::Id,
    call: &CallId,
    end: ReceiptEnd,
) -> ReceiptId {
    let nth = |n: u32| {
        ReceiptId::of(&[
            &machine.to_stored(),
            &call.0.to_stored(),
            &[end_tag(end)],
            &n.to_le_bytes(),
        ])
    };
    let mut n = 0;
    while before.get(&key_for(&nth(n), end)).is_some() {
        n += 1;
    }
    nth(n)
}

impl crate::Gate {
    pub(crate) fn receipt_time_keys(row: &Row) -> BTreeSet<Vec<u8>> {
        use crate::core_body::part_b::vault::ReceiptsCursor;
        let Ok(head) = row.read_in_form::<Receipt>() else {
            return BTreeSet::new();
        };
        let cursor = ReceiptsCursor {
            at: head.at,
            receipt: head.id,
        };
        BTreeSet::from([cursor.index_key()])
    }

    /// The key [`crate::kinds::RECEIPT_BY_ACTOR`] files a head under: its actor, then its moment and id.
    pub(crate) fn receipt_actor_keys(row: &Row) -> BTreeSet<Vec<u8>> {
        use crate::core_body::part_b::vault::{ReceiptsCursor, actor_index_key};
        let Ok(head) = row.read_in_form::<Receipt>() else {
            return BTreeSet::new();
        };
        BTreeSet::from([actor_index_key(&head.actor, ReceiptsCursor { at: head.at, receipt: head.id })])
    }
}

/// The key of a receipt that travels (every end but `Received`).
pub fn receipt_key(id: &ReceiptId) -> RowKey {
    RowKey::by_id(TABLE_RECEIPT, id.0)
}

/// Where a receipt with this end is kept: the receipt of an arrival has a kind and a table of its own, which
/// stay on this machine (card T21); every other receipt travels.
fn key_for(id: &ReceiptId, end: ReceiptEnd) -> RowKey {
    match end {
        ReceiptEnd::Received => RowKey::by_id(TABLE_RECEIPT_OF_ARRIVAL, id.0),
        _ => receipt_key(id),
    }
}

/// The key of one line: the receipt's id, then a fingerprint of the key of the row it names. A scan under the
/// receipt's id gives its lines; a line's key tells neither how many lines there are nor which one it is.
fn line_key(receipt: &ReceiptId, of: &RowKey, here: bool) -> RowKey {
    let row = Id::of(PURPOSE_LINE, &[of.table.as_str().as_bytes(), &of.key]);
    RowKey::new(
        if here {
            TABLE_RECEIPT_LINE_HERE
        } else {
            TABLE_RECEIPT_LINE
        },
        [receipt.0.to_stored(), row.to_stored()].concat(),
    )
}

/// The lines of one receipt that the view gives, each with the row it is stored as (its place, its stamp).
fn lines(view: &dyn View, id: &ReceiptId) -> (usize, impl Iterator<Item = (Row, ReceiptLine)>) {
    let under = id.0.to_stored();
    let travelling = view.scan(&TABLE_RECEIPT_LINE, &under);
    let local = view.scan(&TABLE_RECEIPT_LINE_HERE, &under);
    let capacity = travelling.len() + local.len();
    let lines = travelling.into_iter().chain(local)
        .filter_map(|(_, row)| row.read::<ReceiptLine>().map(|line| (row, line)));
    (capacity, lines)
}

/// The head with the lines the view gives, as the keys they name, in key order. The Store's own view gives
/// every line; a narrowed view gives the lines of the rows its reader may read, and nothing counts the others.
fn with_lines(view: &dyn View, mut head: Receipt) -> Receipt {
    let (capacity, lines) = lines(view, &head.id);
    head.changed = Vec::with_capacity(capacity);
    head.changed.extend(lines.map(|(_, line)| line.key));
    head.changed.sort();
    head
}

/// The head of a receipt as stored, when the view holds it: one that travels, or this machine's receipt of an arrival.
fn head(view: &dyn View, id: &ReceiptId) -> Option<Receipt> {
    view.get(&receipt_key(id))
        .or_else(|| view.get(&key_for(id, ReceiptEnd::Received)))?
        .read_in_form()
        .ok()
}

/// A receipt as stored, when the view holds its head: one that travels, or this machine's receipt of an
/// arrival; with the lines the view gives.
pub fn read_receipt(view: &dyn View, id: &ReceiptId) -> Option<Receipt> {
    Some(with_lines(view, head(view, id)?))
}

/// A receipt as one reader may see it (card T21): what the caller of an act is handed, at the first answer and at
/// a repeat. The head is the act's own and is given as stored. Of the lines, only those the reader's scope admits
/// by Scope's own rule: the place the line sits at (the place of the row it names), the moment it was written and
/// the read class it names (a line that names none is judged by place and moment). A line that speaks of a HELD row
/// (`core_memory::row_named_by`: the row, a side row, a document row or an access record of it) is judged as that
/// row: held where a list stands for it or its kind says so here (`core_memory::is_held`), or where a line of THIS
/// receipt says so (a line of a kind that declares `Holders`, or the row's holders line), so a line reaches no one
/// before or after its row stands here. Such a line is given where the row stands and the one judge shows it to the
/// reader (`core_memory::shown_ignoring_archive`: a holder, or the Owner); where the row does not stand here (taken
/// out by this commit, or not yet arrived), to the act's own actor, the one it acted for and the vault's Owner, and
/// to no one else. `view` is the Gate's own view of the store; the reader is handed in as a value. A line the reader
/// is not shown is neither named nor counted.
///
/// A commit names the short numbers it gave as it names its other rows (`tick::model_ids`). The two rows of a pair
/// name the thing, so their lines go to those alone whom the rows' own readers admit. The high water names a prefix
/// alone and stands at the vault's own place, where few read: its line goes with the line of a token given from it.
pub fn receipt_as_seen(view: &dyn View, id: &ReceiptId, reader: &Reader) -> Option<Receipt> {
    let mut seen = head(view, id)?;
    let (capacity, lines) = lines(view, id);
    let mut all = Vec::with_capacity(capacity);
    all.extend(lines);
    let held_by_its_lines: BTreeSet<RowKey> = all
        .iter()
        .filter(|(_, line)| {
            view.kind_of(&line.kind) == Some(core_rows::store::ReaderRule::Holders)
                || core_memory::row_of_holders_key(&line.key).is_some()
        })
        .map(|(_, line)| core_memory::row_named_by(&line.key))
        .collect();
    let its_own = [seen.actor.id, seen.for_whom.id].contains(&reader.id());
    let admitted = |row: &Row, line: &ReceiptLine| {
        let value = reader.value_over(&BTreeSet::from([row.place.world]));
        let about = core_memory::row_named_by(&line.key);
        let held_shown = match held_by_its_lines.contains(&about)
            || core_memory::is_held(view, &about)
        {
            false => true,
            true if view.get(&about).is_some() => {
                core_memory::shown_ignoring_archive(view, &value, &about)
            }
            true => its_own || core_scope::reader::owner_access(&value, &row.place, row.stamp.when),
        };
        let is_number = model_numbers::tables().contains(&line.key.table);
        let number_shown = || {
            let number = view.get(&line.key);
            number.is_some_and(|row| core_memory::readers_field_admits(view, &value, &row))
        };
        value.admits(&row.place, row.stamp.when, line.read_class.unwrap_or(0))
            && held_shown
            && (!is_number || number_shown())
    };
    let (shown, hidden): (Vec<_>, Vec<_>) =
        all.into_iter().partition(|(row, line)| admitted(row, line));
    // Only the private buffer can be sized from all rows, including those the reader cannot see.
    seen.changed = Vec::with_capacity(shown.len());
    seen.changed.extend(shown.into_iter().map(|(_, line)| line.key));
    let told = seen.changed.iter().filter_map(model_numbers::high_water_of);
    let told: BTreeSet<RowKey> = told.collect();
    let hidden = hidden.into_iter().map(|(_, line)| line.key);
    seen.changed.extend(hidden.filter(|key| told.contains(key)));
    seen.changed.sort();
    Some(seen)
}

/// Every receipt whose head the view gives: those that travel, then this machine's receipts of arrivals.
pub fn every_receipt(view: &dyn View) -> Vec<Receipt> {
    let heads = [TABLE_RECEIPT, TABLE_RECEIPT_OF_ARRIVAL]
        .into_iter()
        .flat_map(|table| view.scan(&table, b""));
    heads
        .filter_map(|(_, row)| row.read_in_form().ok())
        .map(|head| with_lines(view, head))
        .collect()
}

/// The rows of a receipt (card T21): the head first, at the act's place and under the act's own stamp, with no
/// list of what changed; then one line for each changed row, at that row's place. A line stays on this machine
/// where its row does (a kind declared to stay, or one no declaration in force names) and with the receipt of
/// an arrival; every other line travels as its row does.
/// Return the travelling lines alongside the rows, for signing without reconstructing them.
pub(super) fn rows(
    receipt: &Receipt,
    changed: &[Changed],
    stamp: &Stamp,
    kinds: &Register<KindDecl>,
) -> (Vec<(RowKey, Row)>, Vec<(Place, ReceiptLine)>) {
    let arrival = receipt.end == ReceiptEnd::Received;
    // The head is a stored form with names (`core_rows::form`): it may grow by a field, as it did for card T23.
    let head = head_bytes(receipt);
    let kind = if arrival { KIND_RECEIPT_OF_ARRIVAL } else { KIND_RECEIPT };
    let mut rows = Vec::with_capacity(changed.len() + 1);
    rows.push((key_for(&receipt.id, receipt.end), Row::new(kind, receipt.place, *stamp, head)));
    let mut travelling = Vec::new();
    for c in changed {
        let here = line_stays_here(receipt, &c.kind, kinds);
        let line = line_of(receipt, c);
        // Capacity hint only: the receipt id, the named key's table and key, the kind, and short lengths and read class.
        let body = postcard::to_extend(&line, Vec::with_capacity(
            receipt.id.0.to_stored().len() + c.key.table.as_str().len() + c.key.key.len() + c.kind.as_str().len() + 8,
        )).expect("a line encodes: every field is plain data");
        let kind = if here { KIND_RECEIPT_LINE_HERE } else { KIND_RECEIPT_LINE };
        if !here { travelling.push((c.place, line)); }
        rows.push((line_key(&receipt.id, &c.key, here), Row::new(kind, c.place, *stamp, body)));
    }
    (rows, travelling)
}

/// The rows a change puts or deletes, in key order, once each: a put as the row put says of itself, a delete
/// as the row that was there did. A delete of a row that is not there changes nothing and is not named.
/// Entries of Memory's indexes are left out: they are made again on each machine from the row they index, and
/// a posting's key is the hash of a word of the text. No row of the Gate's own receipts is named, whichever commit
/// puts or deletes it (`kinds::is_receipt_kind`, the one list of them): a receipt's own rows are part of it, and a line
/// for each row of each receipt that comes in from another machine would say nothing that row does not. The lines that
/// named one, from the builds that wrote them, leave the store (`tick::peer_receipt_lines`), and none comes in behind.
/// An access record of the Owner's reads that leaves is not named either: such records leave the store together
/// with every line that names one (`tick::standing_access`), so no commit writes a new line about one that leaves.
// TRIAL[gate-t8-move]: a row put again at another place is named by one line at its new place; card T8 asks a removal under the old place too. One row does move: a hold's row, when a given-back hold is taken again on a line of another place (core-line `hold`; its test `a_given_back_hold_taken_again_on_a_line_of_another_place_moves_its_one_row_to_that_place`).
pub(super) fn changed(before: &dyn View, ops: &[Op]) -> Vec<Changed> {
    let unnamed = |key: &RowKey, row: &Row| {
        let index_entry = key.table.is_under(&core_memory::index::INDEX_PREFIX);
        index_entry
            || is_receipt_kind(&key.table)
            || is_receipt_kind(&row.kind)
            || crate::kinds::is_run_measure_kind(&key.table)
            || crate::kinds::is_run_measure_kind(&row.kind)
            || crate::kinds::is_session_private_kind(&key.table)
            || crate::kinds::is_session_private_kind(&row.kind)
    };
    // Borrow `ops` instead of cloning each put row: both maps live only as long as `ops`, including the last row of a repeated key.
    let mut staged: BTreeMap<&RowKey, Option<&Row>> = BTreeMap::new();
    let mut changed = BTreeMap::new();
    for op in ops {
        let (key, new) = match op {
            Op::Put { key, row } => (key, Some(row)),
            Op::Delete { key } => (key, None),
            _ => continue,
        };
        // A put never reads the row it replaces (`new.or(old)` is the put), so the view is read only for a first delete.
        let base;
        let old = match staged.insert(key, new) {
            Some(previous) => previous,
            None if new.is_some() => None,
            None => { base = before.get(key); base.as_ref() }
        };
        if new.is_none() && key.table == core_rows::memory::TABLE_OWNER_ACCESS {
            changed.remove(key);
            continue;
        }
        if let Some(row) = new.or(old).filter(|row| !unnamed(key, row)) {
            let read_class = core_memory::level_of(before, key, row);
            changed.insert(key, Changed { key: key.clone(), place: row.place, kind: row.kind.clone(), read_class });
        }
    }
    changed.into_values().collect()
}

// ============================================================================
// Versioned v2 group-commit batch receipts, domain-separated Merkle inclusion
// proofs, authorized place openings, strict wire dispatch, and P19 writer API
// (Move-In Stack D · P18 / N4=B).
// ============================================================================

pub use core_gate_read::crypto_policy::{
    BatchPolicyEpoch, BatchPolicyHistory, BatchSuiteOrigin, BatchSuiteOverrideVerdict,
    BatchSuiteSelection, MixedReceiptVerdict, PendingProofReason, RECEIPT_WIRE_V1,
    RECEIPT_WIRE_V2_BATCH, ReceiptWireVersion, UnreceiptedReason,
};

/// Wire version byte for v2 group-commit batch heads, leaves, signed batches, and inclusion proofs.
pub const RECEIPT_BATCH_FORMAT_V2: u8 = RECEIPT_WIRE_V2_BATCH;

/// Distinct signing purpose for v2 group-commit batch roots (separate from direct v1
/// [`PURPOSE_RECEIPT_SIGNATURE`]).
pub const PURPOSE_RECEIPT_BATCH_SIGNATURE: Purpose = Purpose::new("gate.receipt_batch_signature");

/// Domain-separated fingerprint purpose for v2 batch Merkle leaves (and leaf sub-commitments).
pub const PURPOSE_BATCH_MERKLE_LEAF: Purpose = Purpose::new("gate.receipt_batch_leaf");
/// Domain-separated fingerprint purpose for v2 batch Merkle internal nodes.
pub const PURPOSE_BATCH_MERKLE_NODE: Purpose = Purpose::new("gate.receipt_batch_node");
/// Domain-separated fingerprint purpose for v2 batch signed roots.
pub const PURPOSE_BATCH_MERKLE_ROOT: Purpose = Purpose::new("gate.receipt_batch_root");

/// All purposes introduced for v2 group-commit batch receipts (for registration in `commit::purposes`).
pub fn batch_purposes() -> [Purpose; 4] {
    [
        PURPOSE_RECEIPT_BATCH_SIGNATURE,
        PURPOSE_BATCH_MERKLE_LEAF,
        PURPOSE_BATCH_MERKLE_NODE,
        PURPOSE_BATCH_MERKLE_ROOT,
    ]
}

/// Versioned v2 group-commit batch head carrying vault, machine, term/cut, batch sequence, count,
/// ordered logical write IDs, dual suite, policy revision, and domain-separated Merkle root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptBatchHead {
    /// Stored wire version; MUST equal [`RECEIPT_BATCH_FORMAT_V2`] (`2`).
    pub version: u8,
    /// Vault bound by this batch.
    pub vault: core_vault::VaultId,
    /// Machine that committed and signed this batch (`MachineId::of_key(&signer).0` for single-key).
    pub machine: Id,
    /// Writer term or cut boundary binding this batch to its tenure.
    pub term_or_cut: u64,
    /// Monotonic batch sequence number within `term_or_cut`.
    pub batch_seq: u64,
    /// Number of leaves in this batch (`>= 1`, MUST equal `logical_write_ids.len()`).
    pub count: u32,
    /// Logical write IDs in canonical leaf-index order (`0..count`).
    pub logical_write_ids: Vec<Id>,
    /// Dual signature suite declared for this batch root (`Ed25519SlhDsa` or `Ed25519MlDsa87`).
    pub suite: core_secret::DualSuite,
    /// Crypto policy revision (epoch, `>= 1`) under which `suite` was authorized.
    pub policy_revision: u64,
    /// Domain-separated Merkle root over the `count` canonical leaves in `0..count` order.
    pub merkle_root: Id,
}

/// Versioned v2 leaf binding one indexed write in a batch to its canonical receipt head, immutable
/// payload commitment, and salted per-place travelling-line commitments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptBatchLeaf {
    /// Stored wire version; MUST equal [`RECEIPT_BATCH_FORMAT_V2`] (`2`).
    pub version: u8,
    /// Zero-based leaf index in the batch (`0..head.count`).
    pub leaf_index: u32,
    /// Logical write ID at `head.logical_write_ids[leaf_index]`.
    pub logical_write_id: Id,
    /// Receipt id of the bound canonical receipt head.
    pub receipt_id: ReceiptId,
    /// Domain-separated digest of the canonical receipt head bytes ([`receipt_head_digest`]).
    pub head_digest: Id,
    /// Immutable commitment to the write's payload.
    pub payload_commitment: Id,
    /// Digest of `place_commitments` via existing [`commitments_digest`].
    pub place_commitments_digest: Id,
    /// Sorted unique salted commitments, one per place with travelling lines (identical scheme to
    /// v1 `ReceiptSignature::place_commitments`; leaks no place ids or other places' keys).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub place_commitments: Vec<Id>,
}

/// One authorized place's opening carried inside a reader-projected inclusion proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizedPlaceOpening {
    pub place: Place,
    pub opening: PlaceOpening,
}

/// Versioned v2 signed group-commit batch head.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedReceiptBatch {
    /// Stored wire version; MUST equal [`RECEIPT_BATCH_FORMAT_V2`] (`2`).
    pub version: u8,
    pub head: ReceiptBatchHead,
    pub signer: PublicKey,
    pub signature: Signature,
}

/// Versioned v2 inclusion proof for a single leaf, carrying leaf index, tree size, canonical
/// sibling path, bound leaf record, and ONLY authorized place openings for its recipient.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptInclusionProof {
    /// Stored wire version; MUST equal [`RECEIPT_BATCH_FORMAT_V2`] (`2`).
    pub version: u8,
    pub leaf_index: u32,
    pub tree_size: u32,
    /// Canonical bottom-up sibling hashes (exact length determined by `(leaf_index, tree_size)`).
    pub sibling_path: Vec<Id>,
    pub leaf: ReceiptBatchLeaf,
    /// Strictly sorted by `Place`, containing ONLY openings authorized for this reader/replica.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authorized_openings: Vec<AuthorizedPlaceOpening>,
}

/// Self-contained v2 stored batch proof pairing a [`SignedReceiptBatch`] with one
/// [`ReceiptInclusionProof`] (for fixture encoding and mixed-version wire dispatch).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptBatchProofRecord {
    /// Stored wire version; MUST equal [`RECEIPT_BATCH_FORMAT_V2`] (`2`).
    pub version: u8,
    pub batch: SignedReceiptBatch,
    pub proof: ReceiptInclusionProof,
}

/// Version-dispatched stored receipt proof across mixed v1 and v2 receipt histories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoredReceiptProof {
    /// Wire version 1 (`0x01`): legacy classical-only or direct v1 Ed25519 + ML-DSA-87 signature.
    /// Encodes byte-for-byte identically to `core_rows::form::encode(&ReceiptSignature)`.
    DirectV1(ReceiptSignature),
    /// Wire version 2 (`0x02`): versioned group-commit batch signature + Merkle inclusion proof.
    GroupBatchV2(ReceiptBatchProofRecord),
}

/// Failure encoding or decoding a versioned receipt proof codec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchCodecError {
    Empty,
    UnknownWireVersion(u8),
    Unreadable(String),
    NotCanonical,
    NoCanonicalBytes(String),
    InvalidStructure(&'static str),
}

/// Failure constructing or signing a v2 group-commit batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchBuildError {
    EmptyBatch,
    TooManyLeaves,
    ReceiptMachineMismatch { leaf_index: u32 },
    InvalidPolicyRevision,
    SignUnavailable(core_secret::signing::DualSignUnavailable),
}

/// Specific reason a v2 batch inclusion proof failed verification (or could not yet be proved).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchVerifyError {
    BadVersion,
    BadHeadShape,
    VaultMismatch,
    TermMismatch,
    TreeSizeMismatch,
    IndexOutOfRange,
    LeafIndexMismatch,
    SiblingShapeMismatch,
    LogicalWriteIdMismatch,
    ReceiptIdMismatch,
    ReceiptMachineMismatch,
    HeadDigestMismatch,
    PayloadCommitmentMismatch,
    PlaceCommitmentsMalformed,
    MerkleRootMismatch,
    PolicyEpochNotAllowed,
    MissingTrustedPin,
    TermOutOfKeyWindow,
    SignerMismatch,
    MissingRequiredSuitePin(core_secret::DualSuite),
    InvalidSignature,
    DuplicateOrUnsortedOpenings,
    UnauthorizedOpening(Place),
    OpeningReceiptMismatch,
    OpeningCommitmentMismatch(Place),
    MissingOpeningForPlace(Place),
}

/// Input for one logical write when assembling a v2 group-commit batch (`P19`).
#[derive(Clone, Debug)]
pub struct BatchLeafInput<'a> {
    pub logical_write_id: Id,
    pub receipt: &'a Receipt,
    pub payload_commitment: Id,
    pub travelling_lines: &'a [(Place, ReceiptLine)],
}

/// Batch-level metadata stamped into [`ReceiptBatchHead`] when signing a group-commit batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchMetadata {
    pub vault: core_vault::VaultId,
    pub machine: Id,
    pub term_or_cut: u64,
    pub batch_seq: u64,
    pub suite: core_secret::DualSuite,
    pub policy_revision: u64,
}

/// Complete producer-side output of signing one v2 group-commit batch, from which reader-specific
/// [`ReceiptInclusionProof`]s are projected with ONLY authorized place openings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptBatchBundle {
    pub signed_batch: SignedReceiptBatch,
    pub leaves: Vec<ReceiptBatchLeaf>,
    leaf_digests: Vec<Id>,
    place_openings: Vec<Vec<AuthorizedPlaceOpening>>,
    opening_commitments: Vec<Vec<(Id, AuthorizedPlaceOpening)>>,
}

/// One trusted historical signer pin record with its valid term window (for replay across key
/// rotation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedKeyRecord {
    pub machine: Id,
    pub keys: SignerKeys,
    pub from_term: u64,
    pub until_term: Option<u64>,
}

/// Lookup result in a [`TrustedPinDirectory`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinLookup<'a> {
    /// Trusted pin found and active for the batch's machine and term.
    Matched(&'a SignerKeys),
    /// Signer is known for this machine, but not active at the batch's `term_or_cut`.
    OutOfTermWindow,
    /// Signer key does not match the machine or a trusted pin recorded for this machine.
    SignerMismatch,
    /// No trusted pin stands for this machine/signer.
    NotPinned,
}

/// Directory of trusted historical signer pins supporting replay across key rotation and mixed
/// v1/v2 receipt histories without ever trusting unpinned wire keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrustedPinDirectory {
    records: Vec<PinnedKeyRecord>,
}

impl TrustedPinDirectory {
    /// Registers a trusted pin record for `machine` valid over `from_term..=until_term` (inclusive
    /// when `Some`, unbounded above when `None`).
    pub fn insert(&mut self, record: PinnedKeyRecord) {
        self.records.push(record);
    }

    /// Convenience registration deriving `machine` from `MachineId::of_key(&keys.classical).0`.
    pub fn insert_machine_key(
        &mut self,
        keys: SignerKeys,
        from_term: u64,
        until_term: Option<u64>,
    ) {
        let machine = core_machine::MachineId::of_key(&keys.classical).0;
        self.insert(PinnedKeyRecord {
            machine,
            keys,
            from_term,
            until_term,
        });
    }

    /// Resolves a trusted pin for `(machine, signer, term_or_cut)` during v2 batch verification.
    pub fn lookup(&self, machine: &Id, signer: &PublicKey, term_or_cut: u64) -> PinLookup<'_> {
        if core_machine::MachineId::of_key(signer).0 != *machine {
            return PinLookup::SignerMismatch;
        }
        let mut saw_machine = false;
        let mut saw_signer_for_machine = false;
        for record in &self.records {
            if record.machine == *machine {
                saw_machine = true;
                if record.keys.classical == *signer {
                    saw_signer_for_machine = true;
                    let after_start = term_or_cut >= record.from_term;
                    let before_end = record.until_term.is_none_or(|until| term_or_cut <= until);
                    if after_start && before_end {
                        return PinLookup::Matched(&record.keys);
                    }
                }
            }
        }
        if saw_signer_for_machine {
            PinLookup::OutOfTermWindow
        } else if saw_machine {
            PinLookup::SignerMismatch
        } else {
            PinLookup::NotPinned
        }
    }

    /// Resolves a trusted pin status for a direct v1 receipt (which carries no `term_or_cut`),
    /// distinguishing a signer/machine mismatch from a genuinely missing pin.
    fn lookup_v1_status(&self, machine: &Id, signer: &PublicKey) -> PinLookup<'_> {
        if core_machine::MachineId::of_key(signer).0 != *machine {
            return PinLookup::SignerMismatch;
        }
        let mut saw_machine = false;
        for record in &self.records {
            if record.machine == *machine {
                saw_machine = true;
                if record.keys.classical == *signer {
                    return PinLookup::Matched(&record.keys);
                }
            }
        }
        if saw_machine {
            PinLookup::SignerMismatch
        } else {
            PinLookup::NotPinned
        }
    }

    /// Resolves a trusted pin for a direct v1 receipt (which carries no `term_or_cut`).
    pub fn lookup_v1(&self, machine: &Id, signer: &PublicKey) -> Option<&SignerKeys> {
        match self.lookup_v1_status(machine, signer) {
            PinLookup::Matched(keys) => Some(keys),
            _ => None,
        }
    }
}

/// Verification context handed to [`verify_batch_inclusion`] and mixed-history dispatchers.
pub struct BatchVerifyContext<'a> {
    /// When `Some`, requires `batch.head.vault == expected_vault`.
    pub expected_vault: Option<core_vault::VaultId>,
    /// When `Some`, requires `proof.leaf.payload_commitment == expected_payload_commitment`.
    pub expected_payload_commitment: Option<Id>,
    /// When `Some`, requires `batch.head.term_or_cut == expected_term_or_cut`.
    pub expected_term_or_cut: Option<u64>,
    /// Historical policy epochs authorizing `(policy_revision, suite)` pairs independently of
    /// whatever suite is currently configured for new commits.
    pub policy_history: &'a BatchPolicyHistory,
    /// Travelling lines of this receipt held locally by the verifying reader/replica.
    pub held_travelling_lines: &'a [(Place, ReceiptLine)],
    /// Predicate deciding whether an opening for `place` is authorized for this reader/replica.
    pub opening_authorized: &'a dyn Fn(&Place) -> bool,
    /// Places that MUST be opened in the proof (e.g. to detect erased openings at expected places).
    pub required_places: &'a [Place],
    /// Separate place openings held for direct v1 receipts when dispatching stored proof bytes.
    pub v1_place_openings: &'a [AuthorizedPlaceOpening],
}

fn allow_all_places(_: &Place) -> bool {
    true
}

impl<'a> BatchVerifyContext<'a> {
    /// Full-sight verification context (accepts any place opening) with no optional vault/payload/term filters.
    pub fn full_sight(
        policy_history: &'a BatchPolicyHistory,
        held_travelling_lines: &'a [(Place, ReceiptLine)],
    ) -> Self {
        Self {
            expected_vault: None,
            expected_payload_commitment: None,
            expected_term_or_cut: None,
            policy_history,
            held_travelling_lines,
            opening_authorized: &allow_all_places,
            required_places: &[],
            v1_place_openings: &[],
        }
    }
}

/// Verified attribution emitted ONLY after every shape, index, Merkle digest, signer, trusted pin,
/// dual signature, policy epoch, and authorized place opening check passes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedBatchAttribution {
    pub suite: core_secret::DualSuite,
    pub policy_revision: u64,
    pub term_or_cut: u64,
    pub batch_seq: u64,
    pub leaf_index: u32,
    pub tree_size: u32,
    pub logical_write_id: Id,
    pub opened_places: Vec<Place>,
    pub total_place_commitments: usize,
    pub all_places_here: bool,
}

/// Stored or pending proof state for a receipt in a mixed-history stream.
#[derive(Clone, Copy, Debug)]
pub enum ReceiptProofState<'a> {
    /// Intentionally unreceipted (arrival receipt, plain read, or explicit policy skip).
    IntentionallyUnreceipted(UnreceiptedReason),
    /// Pending / not yet proved (awaiting batch seal, missing head/proof/pin, etc.).
    Pending(PendingProofReason),
    /// Stored versioned proof bytes (wire v1 or self-contained wire v2).
    StoredBytes(&'a [u8]),
    /// Detached v2 batch head + inclusion proof (stored separately, as in `P19`).
    DetachedV2 {
        batch: Option<&'a SignedReceiptBatch>,
        proof: Option<&'a ReceiptInclusionProof>,
    },
}

/// Domain-separated digest of the canonical receipt head bytes ([`head_bytes`]).
pub fn receipt_head_digest(receipt: &Receipt) -> Id {
    Id::of(
        PURPOSE_BATCH_MERKLE_LEAF,
        &[
            &[RECEIPT_BATCH_FORMAT_V2],
            b"receipt-head",
            &head_bytes(receipt),
        ],
    )
}

/// Domain-separated immutable commitment over a write's payload bytes.
pub fn payload_commitment(payload: &[u8]) -> Id {
    Id::of(
        PURPOSE_BATCH_MERKLE_LEAF,
        &[&[RECEIPT_BATCH_FORMAT_V2], b"immutable-payload", payload],
    )
}

/// Whether `reader` is admitted to observe openings at `place` at moment `at`.
pub fn reader_admits_place(reader: &Reader, place: &Place, at: core_rows::scope::Moment) -> bool {
    reader
        .value_over(&BTreeSet::from([place.world]))
        .admits(place, at, 0)
}

fn encode_v2_raw<T: Serialize>(value: &T) -> Result<Vec<u8>, BatchCodecError> {
    let record = core_base::fingerprint::canonical_bytes(value)
        .map_err(|e| BatchCodecError::NoCanonicalBytes(e.to_string()))?;
    let mut out = Vec::with_capacity(record.len() + 1);
    out.push(RECEIPT_BATCH_FORMAT_V2);
    out.extend_from_slice(&record);
    Ok(out)
}

fn decode_v2_raw<T: Serialize + serde::de::DeserializeOwned>(
    bytes: &[u8],
) -> Result<T, BatchCodecError> {
    let (&version, rest) = bytes.split_first().ok_or(BatchCodecError::Empty)?;
    if version != RECEIPT_BATCH_FORMAT_V2 {
        return Err(BatchCodecError::UnknownWireVersion(version));
    }
    core_base::fingerprint::read_canonical(rest).map_err(|err| match err {
        core_base::fingerprint::CanonicalReadError::Unreadable(why) => {
            BatchCodecError::Unreadable(why)
        }
        core_base::fingerprint::CanonicalReadError::NotCanonical => BatchCodecError::NotCanonical,
    })
}

fn validate_batch_head(head: &ReceiptBatchHead) -> Result<(), BatchCodecError> {
    if head.version != RECEIPT_BATCH_FORMAT_V2 {
        return Err(BatchCodecError::InvalidStructure(
            "batch head version must be 2",
        ));
    }
    if head.count == 0 {
        return Err(BatchCodecError::InvalidStructure(
            "batch head count must be >= 1",
        ));
    }
    if head.logical_write_ids.len() != head.count as usize {
        return Err(BatchCodecError::InvalidStructure(
            "batch head logical_write_ids length must equal count",
        ));
    }
    if head.policy_revision == 0 {
        return Err(BatchCodecError::InvalidStructure(
            "batch head policy_revision must be >= 1",
        ));
    }
    Ok(())
}

fn validate_batch_leaf(leaf: &ReceiptBatchLeaf) -> Result<(), BatchCodecError> {
    if leaf.version != RECEIPT_BATCH_FORMAT_V2 {
        return Err(BatchCodecError::InvalidStructure(
            "batch leaf version must be 2",
        ));
    }
    if !leaf
        .place_commitments
        .windows(2)
        .all(|pair| pair[0] < pair[1])
    {
        return Err(BatchCodecError::InvalidStructure(
            "batch leaf place_commitments must be strictly sorted and unique",
        ));
    }
    if leaf.place_commitments_digest != commitments_digest(&leaf.place_commitments) {
        return Err(BatchCodecError::InvalidStructure(
            "batch leaf place_commitments_digest must match commitments_digest",
        ));
    }
    Ok(())
}

fn validate_inclusion_proof_shape(proof: &ReceiptInclusionProof) -> Result<(), BatchCodecError> {
    if proof.version != RECEIPT_BATCH_FORMAT_V2 {
        return Err(BatchCodecError::InvalidStructure(
            "inclusion proof version must be 2",
        ));
    }
    validate_batch_leaf(&proof.leaf)?;
    if proof.tree_size == 0 || proof.leaf_index >= proof.tree_size {
        return Err(BatchCodecError::InvalidStructure(
            "inclusion proof index must lie within non-empty tree_size",
        ));
    }
    if proof.leaf.leaf_index != proof.leaf_index {
        return Err(BatchCodecError::InvalidStructure(
            "inclusion proof leaf_index must match leaf.leaf_index",
        ));
    }
    if expected_sibling_count(proof.leaf_index, proof.tree_size) != Some(proof.sibling_path.len()) {
        return Err(BatchCodecError::InvalidStructure(
            "inclusion proof sibling_path length does not match exact tree shape",
        ));
    }
    if !proof
        .authorized_openings
        .windows(2)
        .all(|pair| pair[0].place < pair[1].place)
    {
        return Err(BatchCodecError::InvalidStructure(
            "inclusion proof authorized_openings must be strictly sorted by place",
        ));
    }
    if proof
        .authorized_openings
        .iter()
        .any(|o| o.opening.receipt != proof.leaf.receipt_id)
    {
        return Err(BatchCodecError::InvalidStructure(
            "inclusion proof opening receipt must match leaf.receipt_id",
        ));
    }
    Ok(())
}

/// Canonical versioned wire encoding of [`ReceiptBatchHead`] (leading wire byte `2`).
pub fn encode_batch_head(head: &ReceiptBatchHead) -> Result<Vec<u8>, BatchCodecError> {
    validate_batch_head(head)?;
    encode_v2_raw(head)
}

/// Strict canonical wire decoder of [`ReceiptBatchHead`].
pub fn decode_batch_head(bytes: &[u8]) -> Result<ReceiptBatchHead, BatchCodecError> {
    let head: ReceiptBatchHead = decode_v2_raw(bytes)?;
    validate_batch_head(&head)?;
    Ok(head)
}

/// Canonical versioned wire encoding of [`ReceiptBatchLeaf`] (leading wire byte `2`).
pub fn encode_batch_leaf(leaf: &ReceiptBatchLeaf) -> Result<Vec<u8>, BatchCodecError> {
    validate_batch_leaf(leaf)?;
    encode_v2_raw(leaf)
}

/// Strict canonical wire decoder of [`ReceiptBatchLeaf`].
pub fn decode_batch_leaf(bytes: &[u8]) -> Result<ReceiptBatchLeaf, BatchCodecError> {
    let leaf: ReceiptBatchLeaf = decode_v2_raw(bytes)?;
    validate_batch_leaf(&leaf)?;
    Ok(leaf)
}

/// Canonical versioned wire encoding of [`SignedReceiptBatch`] (leading wire byte `2`).
pub fn encode_signed_batch(batch: &SignedReceiptBatch) -> Result<Vec<u8>, BatchCodecError> {
    if batch.version != RECEIPT_BATCH_FORMAT_V2 {
        return Err(BatchCodecError::InvalidStructure(
            "signed batch version must be 2",
        ));
    }
    validate_batch_head(&batch.head)?;
    encode_v2_raw(batch)
}

/// Strict canonical wire decoder of [`SignedReceiptBatch`].
pub fn decode_signed_batch(bytes: &[u8]) -> Result<SignedReceiptBatch, BatchCodecError> {
    let batch: SignedReceiptBatch = decode_v2_raw(bytes)?;
    if batch.version != RECEIPT_BATCH_FORMAT_V2 {
        return Err(BatchCodecError::InvalidStructure(
            "signed batch version must be 2",
        ));
    }
    validate_batch_head(&batch.head)?;
    Ok(batch)
}

/// Canonical versioned wire encoding of [`ReceiptInclusionProof`] (leading wire byte `2`).
pub fn encode_inclusion_proof(proof: &ReceiptInclusionProof) -> Result<Vec<u8>, BatchCodecError> {
    validate_inclusion_proof_shape(proof)?;
    encode_v2_raw(proof)
}

/// Strict canonical wire decoder of [`ReceiptInclusionProof`].
pub fn decode_inclusion_proof(bytes: &[u8]) -> Result<ReceiptInclusionProof, BatchCodecError> {
    let proof: ReceiptInclusionProof = decode_v2_raw(bytes)?;
    validate_inclusion_proof_shape(&proof)?;
    Ok(proof)
}

/// Canonical versioned wire encoding of [`ReceiptBatchProofRecord`] (leading wire byte `2`).
pub fn encode_batch_proof_record(
    record: &ReceiptBatchProofRecord,
) -> Result<Vec<u8>, BatchCodecError> {
    if record.version != RECEIPT_BATCH_FORMAT_V2 || record.batch.version != RECEIPT_BATCH_FORMAT_V2
    {
        return Err(BatchCodecError::InvalidStructure(
            "batch proof record version must be 2",
        ));
    }
    validate_batch_head(&record.batch.head)?;
    validate_inclusion_proof_shape(&record.proof)?;
    encode_v2_raw(record)
}

/// Strict canonical wire decoder of [`ReceiptBatchProofRecord`].
pub fn decode_batch_proof_record(bytes: &[u8]) -> Result<ReceiptBatchProofRecord, BatchCodecError> {
    let record: ReceiptBatchProofRecord = decode_v2_raw(bytes)?;
    if record.version != RECEIPT_BATCH_FORMAT_V2 || record.batch.version != RECEIPT_BATCH_FORMAT_V2
    {
        return Err(BatchCodecError::InvalidStructure(
            "batch proof record version must be 2",
        ));
    }
    validate_batch_head(&record.batch.head)?;
    validate_inclusion_proof_shape(&record.proof)?;
    Ok(record)
}

/// Reads the stored wire version byte from encoded receipt proof bytes without decoding the body.
pub fn wire_version_of_stored_proof(bytes: &[u8]) -> Option<ReceiptWireVersion> {
    bytes
        .first()
        .copied()
        .and_then(ReceiptWireVersion::from_wire_byte)
}

/// Encodes a [`StoredReceiptProof`]: v1 is byte-for-byte identical to `core_rows::form::encode`
/// (`0x01 || canonical_bytes`), while v2 begins with `0x02`.
pub fn encode_stored_receipt_proof(proof: &StoredReceiptProof) -> Result<Vec<u8>, BatchCodecError> {
    match proof {
        StoredReceiptProof::DirectV1(signed) => {
            core_rows::form::encode(signed).map_err(|err| match err {
                core_rows::form::FormError::NoCanonicalBytes(why) => {
                    BatchCodecError::NoCanonicalBytes(why)
                }
                other => BatchCodecError::Unreadable(other.to_string()),
            })
        }
        StoredReceiptProof::GroupBatchV2(record) => encode_batch_proof_record(record),
    }
}

/// Decodes a [`StoredReceiptProof`] dispatching strictly on byte 0 (`1 => DirectV1`, `2 => GroupBatchV2`).
pub fn decode_stored_receipt_proof(bytes: &[u8]) -> Result<StoredReceiptProof, BatchCodecError> {
    let &first = bytes.first().ok_or(BatchCodecError::Empty)?;
    match ReceiptWireVersion::from_wire_byte(first) {
        Some(ReceiptWireVersion::DirectV1) => core_rows::form::decode::<ReceiptSignature>(bytes)
            .map(StoredReceiptProof::DirectV1)
            .map_err(|err| match err {
                core_rows::form::FormError::Empty => BatchCodecError::Empty,
                core_rows::form::FormError::OtherVersion(v) => {
                    BatchCodecError::UnknownWireVersion(v)
                }
                core_rows::form::FormError::NotCanonical => BatchCodecError::NotCanonical,
                core_rows::form::FormError::Unreadable(why) => BatchCodecError::Unreadable(why),
                core_rows::form::FormError::NoCanonicalBytes(why) => {
                    BatchCodecError::NoCanonicalBytes(why)
                }
            }),
        Some(ReceiptWireVersion::GroupBatchV2) => {
            decode_batch_proof_record(bytes).map(StoredReceiptProof::GroupBatchV2)
        }
        None => Err(BatchCodecError::UnknownWireVersion(first)),
    }
}

/// Domain-separated Merkle leaf digest over a canonical [`ReceiptBatchLeaf`].
/// Commits to `leaf.leaf_index` and all canonical leaf fields under [`PURPOSE_BATCH_MERKLE_LEAF`],
/// guaranteeing distinct leaf digests even for duplicate-content leaves at different indices.
pub fn merkle_leaf_digest(leaf: &ReceiptBatchLeaf) -> Id {
    let encoded = encode_v2_raw(leaf).expect("a batch leaf encodes: every field is plain data");
    Id::of(
        PURPOSE_BATCH_MERKLE_LEAF,
        &[
            &[RECEIPT_BATCH_FORMAT_V2],
            b"merkle-leaf",
            &leaf.leaf_index.to_le_bytes(),
            &encoded,
        ],
    )
}

/// Domain-separated Merkle internal node digest combining ordered `(left, right)` children under
/// [`PURPOSE_BATCH_MERKLE_NODE`]. Distinct from leaf and signed-root domains.
pub fn merkle_node_digest(left: &Id, right: &Id) -> Id {
    Id::of(
        PURPOSE_BATCH_MERKLE_NODE,
        &[
            &[RECEIPT_BATCH_FORMAT_V2],
            b"merkle-node",
            &left.to_stored(),
            &right.to_stored(),
        ],
    )
}

/// Domain-separated signed root digest over the canonical [`ReceiptBatchHead`] under
/// [`PURPOSE_BATCH_MERKLE_ROOT`]. This digest is what [`PURPOSE_RECEIPT_BATCH_SIGNATURE`] signs.
pub fn batch_root_digest(head: &ReceiptBatchHead) -> Id {
    let encoded = encode_v2_raw(head).expect("a batch head encodes: every field is plain data");
    Id::of(
        PURPOSE_BATCH_MERKLE_ROOT,
        &[&[RECEIPT_BATCH_FORMAT_V2], b"signed-root", &encoded],
    )
}

/// Exact number of sibling hashes required for `(leaf_index, tree_size)` under deterministic
/// odd-rightmost-node promotion (equivalent to RFC 6962 binary split without node duplication).
/// Returns `None` if `tree_size == 0` or `leaf_index >= tree_size`.
pub fn expected_sibling_count(leaf_index: u32, tree_size: u32) -> Option<usize> {
    if tree_size == 0 || leaf_index >= tree_size {
        return None;
    }
    let mut idx = u64::from(leaf_index);
    let mut width = u64::from(tree_size);
    let mut count = 0usize;
    while width > 1 {
        if (idx ^ 1) < width {
            count += 1;
        }
        idx >>= 1;
        width = width.div_ceil(2);
    }
    Some(count)
}

/// Computes the canonical Merkle root over `leaf_digests` (`len >= 1`) with deterministic
/// odd-rightmost-node promotion (zero duplicated nodes).
pub fn compute_merkle_root(leaf_digests: &[Id]) -> Option<Id> {
    if leaf_digests.is_empty() {
        return None;
    }
    let mut level = leaf_digests.to_vec();
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        for pair in level.chunks(2) {
            match pair {
                [left, right] => next.push(merkle_node_digest(left, right)),
                [odd_last] => next.push(*odd_last),
                _ => unreachable!("chunks(2) yields 1 or 2 elements"),
            }
        }
        level = next;
    }
    Some(level[0])
}

/// Builds the exact canonical sibling path for `leaf_index` over `leaf_digests` with deterministic
/// odd-rightmost-node promotion (zero duplicated nodes).
pub fn build_merkle_sibling_path(leaf_digests: &[Id], leaf_index: u32) -> Option<Vec<Id>> {
    let idx_usize = leaf_index as usize;
    if leaf_digests.is_empty() || idx_usize >= leaf_digests.len() {
        return None;
    }
    let mut level = leaf_digests.to_vec();
    let mut idx = idx_usize;
    let mut siblings = Vec::new();
    while level.len() > 1 {
        let sibling_idx = idx ^ 1;
        if sibling_idx < level.len() {
            siblings.push(level[sibling_idx]);
        }
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        for pair in level.chunks(2) {
            match pair {
                [left, right] => next.push(merkle_node_digest(left, right)),
                [odd_last] => next.push(*odd_last),
                _ => unreachable!("chunks(2) yields 1 or 2 elements"),
            }
        }
        level = next;
        idx >>= 1;
    }
    Some(siblings)
}

/// Verifies a Merkle inclusion proof against `expected_root`, enforcing exact tree shape, index
/// bounds, exact sibling count, canonical left/right ordering, and deterministic odd-node promotion.
pub fn verify_merkle_sibling_path(
    leaf_digest: &Id,
    leaf_index: u32,
    tree_size: u32,
    sibling_path: &[Id],
    expected_root: &Id,
) -> bool {
    if expected_sibling_count(leaf_index, tree_size) != Some(sibling_path.len()) {
        return false;
    }
    let mut idx = u64::from(leaf_index);
    let mut width = u64::from(tree_size);
    let mut current = *leaf_digest;
    let mut siblings = sibling_path.iter();
    while width > 1 {
        if (idx ^ 1) < width {
            let Some(sibling) = siblings.next() else {
                return false;
            };
            current = if idx & 1 == 0 {
                merkle_node_digest(&current, sibling)
            } else {
                merkle_node_digest(sibling, &current)
            };
        }
        idx >>= 1;
        width = width.div_ceil(2);
    }
    siblings.next().is_none() && current == *expected_root
}

impl ReceiptBatchBundle {
    /// Number of leaves in this signed batch.
    pub fn leaf_count(&self) -> u32 {
        self.signed_batch.head.count
    }

    /// All openings for `leaf_index`, in canonical `Place` order (for full-sight producers/tests).
    pub fn all_openings_for_leaf(&self, leaf_index: u32) -> Option<&[AuthorizedPlaceOpening]> {
        self.place_openings
            .get(leaf_index as usize)
            .map(Vec::as_slice)
    }

    /// Emits an inclusion proof for `leaf_index` containing ONLY place openings where
    /// `opening_allowed(&place)` returns `true`.
    pub fn project_inclusion_proof(
        &self,
        leaf_index: u32,
        opening_allowed: impl Fn(&Place) -> bool,
    ) -> Option<ReceiptInclusionProof> {
        self.project_inclusion_proof_excluding_erased(leaf_index, opening_allowed, |_| false)
    }

    /// Emits an inclusion proof for `leaf_index` containing ONLY place openings where
    /// `opening_allowed(&place)` is `true` AND `opening_erased(&place)` is `false`.
    pub fn project_inclusion_proof_excluding_erased(
        &self,
        leaf_index: u32,
        opening_allowed: impl Fn(&Place) -> bool,
        opening_erased: impl Fn(&Place) -> bool,
    ) -> Option<ReceiptInclusionProof> {
        let idx = leaf_index as usize;
        let leaf = self.leaves.get(idx)?.clone();
        let openings = self.place_openings.get(idx)?;
        let sibling_path = build_merkle_sibling_path(&self.leaf_digests, leaf_index)?;
        let authorized_openings: Vec<AuthorizedPlaceOpening> = openings
            .iter()
            .filter(|entry| opening_allowed(&entry.place) && !opening_erased(&entry.place))
            .cloned()
            .collect();
        Some(ReceiptInclusionProof {
            version: RECEIPT_BATCH_FORMAT_V2,
            leaf_index,
            tree_size: self.signed_batch.head.count,
            sibling_path,
            leaf,
            authorized_openings,
        })
    }

    /// Emits an inclusion proof for `leaf_index` projected to `reader`'s sight at moment `at`.
    pub fn project_inclusion_proof_for_reader(
        &self,
        leaf_index: u32,
        reader: &Reader,
        at: core_rows::scope::Moment,
    ) -> Option<ReceiptInclusionProof> {
        self.project_inclusion_proof(leaf_index, |place| reader_admits_place(reader, place, at))
    }

    /// Emits an inclusion proof for `leaf_index` carrying every place opening (for full-sight
    /// producers or negative tests verifying unauthorized-opening rejection).
    pub fn full_inclusion_proof(&self, leaf_index: u32) -> Option<ReceiptInclusionProof> {
        self.project_inclusion_proof(leaf_index, |_| true)
    }

    /// Projects a self-contained [`ReceiptBatchProofRecord`] for `leaf_index` with ONLY authorized
    /// place openings.
    pub fn project_proof_record(
        &self,
        leaf_index: u32,
        opening_allowed: impl Fn(&Place) -> bool,
    ) -> Option<ReceiptBatchProofRecord> {
        let proof = self.project_inclusion_proof(leaf_index, opening_allowed)?;
        Some(ReceiptBatchProofRecord {
            version: RECEIPT_BATCH_FORMAT_V2,
            batch: self.signed_batch.clone(),
            proof,
        })
    }
}

/// Builds and signs a v2 group-commit batch over `inputs`, computing canonical leaves, salted
/// per-place travelling-line commitments, domain-separated Merkle root, and ONE cached dual
/// signature over the signed root under [`PURPOSE_RECEIPT_BATCH_SIGNATURE`].
///
/// Requires `pinned` to hold a valid trusted pin matching `key` for `meta.suite` and refuses
/// silently substituting any other suite or format.
pub fn build_and_sign_receipt_batch(
    meta: BatchMetadata,
    inputs: &[BatchLeafInput<'_>],
    keystore: &Keystore,
    key: &KeyHandle,
    pinned: Option<&SignerKeys>,
) -> Result<ReceiptBatchBundle, BatchBuildError> {
    build_and_sign_receipt_batch_inner(
        meta,
        inputs,
        keystore,
        key,
        pinned,
        |_, _| crate::open::fresh_bytes(b"gate.receipt_place_opening"),
        None,
    )
}

/// Deterministic / custom-RNG variant of [`build_and_sign_receipt_batch`] for `P19` and golden
/// fixtures: place salts come from `salt_for_place(leaf_index, place)` and dual-signature hedge
/// randomness comes from `draw`.
pub fn build_and_sign_receipt_batch_from(
    meta: BatchMetadata,
    inputs: &[BatchLeafInput<'_>],
    keystore: &Keystore,
    key: &KeyHandle,
    pinned: Option<&SignerKeys>,
    salt_for_place: impl FnMut(u32, &Place) -> [u8; 32],
    draw: &mut core_secret::Draw<'_>,
) -> Result<ReceiptBatchBundle, BatchBuildError> {
    build_and_sign_receipt_batch_inner(
        meta,
        inputs,
        keystore,
        key,
        pinned,
        salt_for_place,
        Some(draw),
    )
}

fn build_and_sign_receipt_batch_inner(
    meta: BatchMetadata,
    inputs: &[BatchLeafInput<'_>],
    keystore: &Keystore,
    key: &KeyHandle,
    pinned: Option<&SignerKeys>,
    mut salt_for_place: impl FnMut(u32, &Place) -> [u8; 32],
    draw: Option<&mut core_secret::Draw<'_>>,
) -> Result<ReceiptBatchBundle, BatchBuildError> {
    if inputs.is_empty() {
        return Err(BatchBuildError::EmptyBatch);
    }
    if meta.policy_revision == 0 {
        return Err(BatchBuildError::InvalidPolicyRevision);
    }
    let count = u32::try_from(inputs.len()).map_err(|_| BatchBuildError::TooManyLeaves)?;
    let signer = keystore
        .public(key)
        .ok_or(BatchBuildError::SignUnavailable(
            core_secret::signing::DualSignUnavailable::KeyNotKept,
        ))?;
    if core_machine::MachineId::of_key(&signer).0 != meta.machine {
        return Err(BatchBuildError::SignUnavailable(
            core_secret::signing::DualSignUnavailable::SignerMismatch,
        ));
    }

    let mut logical_write_ids = Vec::with_capacity(inputs.len());
    let mut leaves = Vec::with_capacity(inputs.len());
    let mut leaf_digests = Vec::with_capacity(inputs.len());
    let mut place_openings = Vec::with_capacity(inputs.len());
    let mut opening_commitments = Vec::with_capacity(inputs.len());

    for (index, input) in inputs.iter().enumerate() {
        let leaf_index = index as u32;
        if input.receipt.machine != meta.machine {
            return Err(BatchBuildError::ReceiptMachineMismatch { leaf_index });
        }
        // Build salted commitments per place using the exact v1 `place_commitment` rule.
        let mut by_commitment: BTreeMap<Id, AuthorizedPlaceOpening> = BTreeMap::new();
        for (place, lines) in lines_by_place(input.travelling_lines) {
            let opening = PlaceOpening {
                receipt: input.receipt.id,
                salt: salt_for_place(leaf_index, &place),
            };
            let commitment = place_commitment(&opening.salt, &input.receipt.id, &place, lines);
            by_commitment.insert(commitment, AuthorizedPlaceOpening { place, opening });
        }
        let place_commitments: Vec<Id> = by_commitment.keys().copied().collect();
        let place_commitments_digest = commitments_digest(&place_commitments);
        let committed_entries: Vec<(Id, AuthorizedPlaceOpening)> = by_commitment
            .iter()
            .map(|(commitment, entry)| (*commitment, entry.clone()))
            .collect();
        let mut openings_sorted: Vec<AuthorizedPlaceOpening> =
            by_commitment.into_values().collect();
        openings_sorted.sort_by_key(|entry| entry.place);

        let leaf = ReceiptBatchLeaf {
            version: RECEIPT_BATCH_FORMAT_V2,
            leaf_index,
            logical_write_id: input.logical_write_id,
            receipt_id: input.receipt.id,
            head_digest: receipt_head_digest(input.receipt),
            payload_commitment: input.payload_commitment,
            place_commitments_digest,
            place_commitments,
        };
        let digest = merkle_leaf_digest(&leaf);
        logical_write_ids.push(input.logical_write_id);
        leaves.push(leaf);
        leaf_digests.push(digest);
        place_openings.push(openings_sorted);
        opening_commitments.push(committed_entries);
    }

    let merkle_root =
        compute_merkle_root(&leaf_digests).expect("inputs was verified non-empty above");
    let head = ReceiptBatchHead {
        version: RECEIPT_BATCH_FORMAT_V2,
        vault: meta.vault,
        machine: meta.machine,
        term_or_cut: meta.term_or_cut,
        batch_seq: meta.batch_seq,
        count,
        logical_write_ids,
        suite: meta.suite,
        policy_revision: meta.policy_revision,
        merkle_root,
    };
    let root_bytes = batch_root_digest(&head).to_stored();
    let signature = match draw {
        Some(draw) => keystore.sign_batch_root_from(
            key,
            meta.suite,
            pinned,
            PURPOSE_RECEIPT_BATCH_SIGNATURE,
            &root_bytes,
            draw,
        ),
        None => keystore.sign_batch_root(
            key,
            meta.suite,
            pinned,
            PURPOSE_RECEIPT_BATCH_SIGNATURE,
            &root_bytes,
        ),
    }
    .map_err(BatchBuildError::SignUnavailable)?;

    let signed_batch = SignedReceiptBatch {
        version: RECEIPT_BATCH_FORMAT_V2,
        head,
        signer,
        signature,
    };
    Ok(ReceiptBatchBundle {
        signed_batch,
        leaves,
        leaf_digests,
        place_openings,
        opening_commitments,
    })
}

/// Verifies a v2 group-commit batch inclusion proof for `receipt` against a single trusted
/// `SignerKeys` pin record. Enforces exact shape, index, leaf binding, Merkle digest, signer,
/// trusted pin, dual signature (BOTH parts), policy epoch, and authorized place openings before
/// attributing the write.
pub fn verify_batch_inclusion(
    receipt: &Receipt,
    batch: &SignedReceiptBatch,
    proof: &ReceiptInclusionProof,
    pinned: Option<&SignerKeys>,
    ctx: &BatchVerifyContext<'_>,
) -> Result<VerifiedBatchAttribution, BatchVerifyError> {
    verify_batch_inclusion_core(
        receipt,
        batch,
        proof,
        |machine, signer, _term| match pinned {
            None => PinLookup::NotPinned,
            Some(keys) => {
                if core_machine::MachineId::of_key(&keys.classical).0 == *machine
                    && keys.classical == *signer
                {
                    PinLookup::Matched(keys)
                } else {
                    // Explicit non-matching pin presented for this signer/machine.
                    PinLookup::SignerMismatch
                }
            }
        },
        ctx,
    )
}

/// Like [`verify_batch_inclusion`], deterministically scoping any ML-DSA-87 verification through
/// `provider` without reading or mutating process-global provider state.
pub fn verify_batch_inclusion_with_provider(
    provider: core_secret::signing::MlDsa87ProviderId,
    receipt: &Receipt,
    batch: &SignedReceiptBatch,
    proof: &ReceiptInclusionProof,
    pinned: Option<&SignerKeys>,
    ctx: &BatchVerifyContext<'_>,
) -> Result<VerifiedBatchAttribution, BatchVerifyError> {
    core_secret::signing::with_mldsa87_provider(provider, || {
        verify_batch_inclusion(receipt, batch, proof, pinned, ctx)
    })
}

/// Verifies a v2 group-commit batch inclusion proof against a [`TrustedPinDirectory`] supporting
/// historical replay across key rotation and strict term-window enforcement.
pub fn verify_batch_inclusion_with_directory(
    receipt: &Receipt,
    batch: &SignedReceiptBatch,
    proof: &ReceiptInclusionProof,
    pins: &TrustedPinDirectory,
    ctx: &BatchVerifyContext<'_>,
) -> Result<VerifiedBatchAttribution, BatchVerifyError> {
    verify_batch_inclusion_core(
        receipt,
        batch,
        proof,
        |machine, signer, term| pins.lookup(machine, signer, term),
        ctx,
    )
}

/// Convenience wrapper verifying a reader-projected v2 inclusion proof directly against a Gate
/// [`Reader`] at moment `at`.
pub fn verify_batch_inclusion_for_reader(
    receipt: &Receipt,
    batch: &SignedReceiptBatch,
    proof: &ReceiptInclusionProof,
    pinned: Option<&SignerKeys>,
    policy_history: &BatchPolicyHistory,
    reader: &Reader,
    at: core_rows::scope::Moment,
    held_travelling_lines: &[(Place, ReceiptLine)],
) -> Result<VerifiedBatchAttribution, BatchVerifyError> {
    let authorized = |place: &Place| reader_admits_place(reader, place, at);
    let ctx = BatchVerifyContext {
        expected_vault: None,
        expected_payload_commitment: None,
        expected_term_or_cut: None,
        policy_history,
        held_travelling_lines,
        opening_authorized: &authorized,
        required_places: &[],
        v1_place_openings: &[],
    };
    verify_batch_inclusion(receipt, batch, proof, pinned, &ctx)
}

fn verify_batch_inclusion_core<'a>(
    receipt: &Receipt,
    batch: &SignedReceiptBatch,
    proof: &ReceiptInclusionProof,
    lookup_pin: impl FnOnce(&Id, &PublicKey, u64) -> PinLookup<'a>,
    ctx: &BatchVerifyContext<'_>,
) -> Result<VerifiedBatchAttribution, BatchVerifyError> {
    // 1. Strict version checks.
    if batch.version != RECEIPT_BATCH_FORMAT_V2
        || batch.head.version != RECEIPT_BATCH_FORMAT_V2
        || proof.version != RECEIPT_BATCH_FORMAT_V2
        || proof.leaf.version != RECEIPT_BATCH_FORMAT_V2
    {
        return Err(BatchVerifyError::BadVersion);
    }

    // 2. Head structural shape checks.
    let head = &batch.head;
    if head.count == 0
        || head.logical_write_ids.len() != head.count as usize
        || head.policy_revision == 0
    {
        return Err(BatchVerifyError::BadHeadShape);
    }

    // 3. Vault and term/cut expectation checks.
    if ctx.expected_vault.is_some_and(|v| v != head.vault) {
        return Err(BatchVerifyError::VaultMismatch);
    }
    if ctx
        .expected_term_or_cut
        .is_some_and(|t| t != head.term_or_cut)
    {
        return Err(BatchVerifyError::TermMismatch);
    }

    // 4. Tree size, index, and exact sibling-path shape checks.
    if proof.tree_size != head.count {
        return Err(BatchVerifyError::TreeSizeMismatch);
    }
    if proof.leaf_index >= proof.tree_size {
        return Err(BatchVerifyError::IndexOutOfRange);
    }
    if proof.leaf.leaf_index != proof.leaf_index {
        return Err(BatchVerifyError::LeafIndexMismatch);
    }
    if expected_sibling_count(proof.leaf_index, proof.tree_size) != Some(proof.sibling_path.len()) {
        return Err(BatchVerifyError::SiblingShapeMismatch);
    }

    // 5. Leaf binding checks: logical write ID order, receipt id, machine, head digest, payload
    //    commitment, and canonical salted place commitments.
    let expected_write_id = head.logical_write_ids[proof.leaf_index as usize];
    if proof.leaf.logical_write_id != expected_write_id {
        return Err(BatchVerifyError::LogicalWriteIdMismatch);
    }
    if proof.leaf.receipt_id != receipt.id {
        return Err(BatchVerifyError::ReceiptIdMismatch);
    }
    if receipt.machine != head.machine {
        return Err(BatchVerifyError::ReceiptMachineMismatch);
    }
    if proof.leaf.head_digest != receipt_head_digest(receipt) {
        return Err(BatchVerifyError::HeadDigestMismatch);
    }
    if ctx
        .expected_payload_commitment
        .is_some_and(|expected| expected != proof.leaf.payload_commitment)
    {
        return Err(BatchVerifyError::PayloadCommitmentMismatch);
    }
    if !proof
        .leaf
        .place_commitments
        .windows(2)
        .all(|pair| pair[0] < pair[1])
        || proof.leaf.place_commitments_digest != commitments_digest(&proof.leaf.place_commitments)
    {
        return Err(BatchVerifyError::PlaceCommitmentsMalformed);
    }

    // 6. Domain-separated Merkle inclusion proof check.
    let leaf_digest = merkle_leaf_digest(&proof.leaf);
    if !verify_merkle_sibling_path(
        &leaf_digest,
        proof.leaf_index,
        proof.tree_size,
        &proof.sibling_path,
        &head.merkle_root,
    ) {
        return Err(BatchVerifyError::MerkleRootMismatch);
    }

    // 7. Policy epoch check (against historical policy epoch, NOT currently configured suite).
    if !ctx.policy_history.allows(head.policy_revision, head.suite) {
        return Err(BatchVerifyError::PolicyEpochNotAllowed);
    }

    // 8. Trusted signer pin resolution (never trusts an unpinned key from the wire).
    if core_machine::MachineId::of_key(&batch.signer).0 != head.machine {
        return Err(BatchVerifyError::SignerMismatch);
    }
    let pinned = match lookup_pin(&head.machine, &batch.signer, head.term_or_cut) {
        PinLookup::Matched(keys) => keys,
        PinLookup::OutOfTermWindow => return Err(BatchVerifyError::TermOutOfKeyWindow),
        PinLookup::SignerMismatch => return Err(BatchVerifyError::SignerMismatch),
        PinLookup::NotPinned => return Err(BatchVerifyError::MissingTrustedPin),
    };
    if pinned.classical != batch.signer
        || core_machine::MachineId::of_key(&pinned.classical).0 != head.machine
    {
        return Err(BatchVerifyError::SignerMismatch);
    }

    // 9. Dual signature verification requiring valid evidence for BOTH parts under the distinct
    //    batch signing purpose over the domain-separated signed root digest.
    let root_bytes = batch_root_digest(head).to_stored();
    match core_secret::signing::verify_dual_evidence(
        pinned,
        head.suite,
        PURPOSE_RECEIPT_BATCH_SIGNATURE,
        &root_bytes,
        &batch.signature,
    ) {
        core_secret::signing::DualEvidenceVerdict::Verified(verified_suite)
            if verified_suite == head.suite => {}
        core_secret::signing::DualEvidenceVerdict::MissingPin(suite) => {
            return Err(BatchVerifyError::MissingRequiredSuitePin(suite));
        }
        _ => return Err(BatchVerifyError::InvalidSignature),
    }

    // 10. Authorized place openings and locally-held travelling lines verification.
    if !proof
        .authorized_openings
        .windows(2)
        .all(|pair| pair[0].place < pair[1].place)
    {
        return Err(BatchVerifyError::DuplicateOrUnsortedOpenings);
    }
    let held_by_place = lines_by_place(ctx.held_travelling_lines);
    let mut opened_commitments = BTreeSet::new();
    let mut opened_places = Vec::with_capacity(proof.authorized_openings.len());
    let mut opened_places_set = BTreeSet::new();
    for entry in &proof.authorized_openings {
        if !(ctx.opening_authorized)(&entry.place) {
            return Err(BatchVerifyError::UnauthorizedOpening(entry.place));
        }
        if entry.opening.receipt != receipt.id {
            return Err(BatchVerifyError::OpeningReceiptMismatch);
        }
        let commitment = place_commitment(
            &entry.opening.salt,
            &receipt.id,
            &entry.place,
            held_by_place
                .get(&entry.place)
                .into_iter()
                .flatten()
                .copied(),
        );
        if proof
            .leaf
            .place_commitments
            .binary_search(&commitment)
            .is_err()
            || !opened_commitments.insert(commitment)
        {
            return Err(BatchVerifyError::OpeningCommitmentMismatch(entry.place));
        }
        opened_places.push(entry.place);
        opened_places_set.insert(entry.place);
    }
    for place in held_by_place.keys() {
        if !opened_places_set.contains(place) {
            return Err(BatchVerifyError::MissingOpeningForPlace(*place));
        }
    }
    for place in ctx.required_places {
        if !opened_places_set.contains(place) {
            return Err(BatchVerifyError::MissingOpeningForPlace(*place));
        }
    }

    let total_place_commitments = proof.leaf.place_commitments.len();
    let all_places_here = opened_commitments.len() == total_place_commitments;
    Ok(VerifiedBatchAttribution {
        suite: head.suite,
        policy_revision: head.policy_revision,
        term_or_cut: head.term_or_cut,
        batch_seq: head.batch_seq,
        leaf_index: proof.leaf_index,
        tree_size: proof.tree_size,
        logical_write_id: proof.leaf.logical_write_id,
        opened_places,
        total_place_commitments,
        all_places_here,
    })
}

/// Converts a detailed v2 verification result into a truthful [`MixedReceiptVerdict`].
pub fn batch_result_to_mixed_verdict(
    result: &Result<VerifiedBatchAttribution, BatchVerifyError>,
) -> MixedReceiptVerdict {
    match result {
        Ok(attr) => MixedReceiptVerdict::BatchV2Dual {
            suite: attr.suite,
            policy_revision: attr.policy_revision,
            all_places_here: attr.all_places_here,
        },
        Err(BatchVerifyError::MissingTrustedPin) => {
            MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingTrustedPin)
        }
        Err(BatchVerifyError::MissingRequiredSuitePin(suite)) => {
            MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingRequiredSuitePin(
                *suite,
            ))
        }
        Err(_) => MixedReceiptVerdict::Refused,
    }
}

/// Verifies v1 travelling lines against explicitly supplied place openings (detached from a `View`),
/// mirroring [`lines_held`] and enforcing `opening_authorized`.
fn verify_v1_openings(
    receipt_id: &ReceiptId,
    signed: &ReceiptSignature,
    ctx: &BatchVerifyContext<'_>,
) -> Option<bool> {
    if signed.lines != Some(commitments_digest(&signed.place_commitments)) {
        return None;
    }
    let held_by_place = lines_by_place(ctx.held_travelling_lines);
    let mut openings_by_place: BTreeMap<Place, Vec<&PlaceOpening>> = BTreeMap::new();
    for entry in ctx.v1_place_openings {
        if !(ctx.opening_authorized)(&entry.place) || entry.opening.receipt != *receipt_id {
            return None;
        }
        openings_by_place
            .entry(entry.place)
            .or_default()
            .push(&entry.opening);
    }
    if held_by_place
        .keys()
        .any(|p| !openings_by_place.contains_key(p))
    {
        return None;
    }
    let mut opened = BTreeSet::new();
    for (place, at) in &openings_by_place {
        let [opening] = at.as_slice() else {
            return None;
        };
        let commitment = place_commitment(
            &opening.salt,
            receipt_id,
            place,
            held_by_place.get(place).into_iter().flatten().copied(),
        );
        if !signed.place_commitments.contains(&commitment) || !opened.insert(commitment) {
            return None;
        }
    }
    if ctx
        .required_places
        .iter()
        .any(|p| !openings_by_place.contains_key(p))
    {
        return None;
    }
    Some(opened.len() == signed.place_commitments.len())
}

/// Verifies stored receipt proof bytes dispatching STRICTLY by stored wire version byte (`1` =>
/// direct v1 / legacy classical, `2` => v2 group-commit batch; all other bytes refused). Never
/// reads whatever batch suite is currently configured for new commits.
pub fn verify_stored_receipt_proof_bytes(
    receipt: &Receipt,
    stored_proof_bytes: &[u8],
    pins: &TrustedPinDirectory,
    ctx: &BatchVerifyContext<'_>,
) -> MixedReceiptVerdict {
    let Ok(decoded) = decode_stored_receipt_proof(stored_proof_bytes) else {
        return MixedReceiptVerdict::Refused;
    };
    match decoded {
        StoredReceiptProof::DirectV1(signed) => {
            if signed.receipt != receipt.id
                || core_machine::MachineId::of_key(&signed.signer).0 != receipt.machine
            {
                return MixedReceiptVerdict::Refused;
            }
            let pinned = match pins.lookup_v1_status(&receipt.machine, &signed.signer) {
                PinLookup::Matched(keys) => keys,
                PinLookup::SignerMismatch | PinLookup::OutOfTermWindow => {
                    return MixedReceiptVerdict::Refused;
                }
                PinLookup::NotPinned => {
                    return MixedReceiptVerdict::PendingUnproved(
                        PendingProofReason::MissingTrustedPin,
                    );
                }
            };
            match verify_receipt(receipt, &signed, pinned) {
                SignatureVerdict::LegacyClassicalOnly => {
                    if verify_v1_openings(&receipt.id, &signed, ctx).is_some() {
                        MixedReceiptVerdict::LegacyClassicalOnly
                    } else {
                        MixedReceiptVerdict::Refused
                    }
                }
                SignatureVerdict::Dual(suite) => {
                    match verify_v1_openings(&receipt.id, &signed, ctx) {
                        Some(all_places_here) => MixedReceiptVerdict::DirectV1Dual {
                            suite,
                            all_places_here,
                        },
                        None => MixedReceiptVerdict::Refused,
                    }
                }
                SignatureVerdict::Refused => {
                    // Preserve explicit MissingRequiredSuitePin ONLY if the v1 signature actually
                    // names Ed25519 + ML-DSA-87 (never for SLH-as-direct-v1, which is always Refused).
                    let names_lattice =
                        signed.parts_named() == [SignaturePart::Classical, SignaturePart::Lattice];
                    if names_lattice
                        && signed.lines == Some(commitments_digest(&signed.place_commitments))
                        && !pinned.has_pin_for(core_secret::DualSuite::Ed25519MlDsa87)
                        && core_secret::classical_part_verifies(
                            &pinned.classical,
                            PURPOSE_RECEIPT_SIGNATURE,
                            &signed_bytes(receipt, signed.lines),
                            &signed.signature,
                        )
                    {
                        MixedReceiptVerdict::PendingUnproved(
                            PendingProofReason::MissingRequiredSuitePin(
                                core_secret::DualSuite::Ed25519MlDsa87,
                            ),
                        )
                    } else {
                        MixedReceiptVerdict::Refused
                    }
                }
            }
        }
        StoredReceiptProof::GroupBatchV2(record) => {
            let res = verify_batch_inclusion_with_directory(
                receipt,
                &record.batch,
                &record.proof,
                pins,
                ctx,
            );
            batch_result_to_mixed_verdict(&res)
        }
    }
}

/// Truthfully judges one entry in a mixed receipt history (stored v1/v2 proof bytes, detached v2
/// batch head + inclusion proof, pending/unproved state, or intentionally unreceipted write).
/// Never fabricates a verified flag.
pub fn judge_receipt_history_entry(
    receipt: &Receipt,
    state: ReceiptProofState<'_>,
    pins: &TrustedPinDirectory,
    ctx: &BatchVerifyContext<'_>,
) -> MixedReceiptVerdict {
    match state {
        ReceiptProofState::IntentionallyUnreceipted(reason) => {
            MixedReceiptVerdict::IntentionallyUnreceipted(reason)
        }
        ReceiptProofState::Pending(reason) => {
            if receipt.end == ReceiptEnd::Received {
                MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ArrivalStaysLocal)
            } else {
                MixedReceiptVerdict::PendingUnproved(reason)
            }
        }
        ReceiptProofState::StoredBytes(bytes) => {
            verify_stored_receipt_proof_bytes(receipt, bytes, pins, ctx)
        }
        ReceiptProofState::DetachedV2 { batch, proof } => match (batch, proof) {
            (None, _) => MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingBatchHead),
            (Some(_), None) => {
                MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingInclusionProof)
            }
            (Some(batch), Some(proof)) => {
                let res = verify_batch_inclusion_with_directory(receipt, batch, proof, pins, ctx);
                batch_result_to_mixed_verdict(&res)
            }
        },
    }
}

/// Off-path archival `SLH-DSA-SHA2-256s` (`Ed25519SlhDsa`) signing for a `FastPq` group-commit
/// batch head (`CL-4=A`). Produces a [`SignedReceiptBatch`] over the exact same batch metadata
/// and Merkle root with `suite = DualSuite::Ed25519SlhDsa`. Refuses with `SignUnavailable`
/// instead of falling back if the signing key or SLH-DSA pin is unavailable.
pub fn sign_archival_slh_dsa_batch(
    hot_head: &ReceiptBatchHead,
    keystore: &Keystore,
    key: &KeyHandle,
    pinned: Option<&SignerKeys>,
    draw: Option<&mut core_secret::Draw<'_>>,
) -> Result<SignedReceiptBatch, BatchBuildError> {
    if hot_head.count == 0 || hot_head.logical_write_ids.len() != hot_head.count as usize {
        return Err(BatchBuildError::EmptyBatch);
    }
    if hot_head.policy_revision == 0 {
        return Err(BatchBuildError::InvalidPolicyRevision);
    }
    let signer = keystore
        .public(key)
        .ok_or(BatchBuildError::SignUnavailable(
            core_secret::signing::DualSignUnavailable::KeyNotKept,
        ))?;
    if core_machine::MachineId::of_key(&signer).0 != hot_head.machine {
        return Err(BatchBuildError::SignUnavailable(
            core_secret::signing::DualSignUnavailable::SignerMismatch,
        ));
    }
    let archival_head = ReceiptBatchHead {
        suite: core_secret::DualSuite::Ed25519SlhDsa,
        ..hot_head.clone()
    };
    let root_bytes = batch_root_digest(&archival_head).to_stored();
    let signature = match draw {
        Some(draw) => keystore.sign_batch_root_from(
            key,
            core_secret::DualSuite::Ed25519SlhDsa,
            pinned,
            PURPOSE_RECEIPT_BATCH_SIGNATURE,
            &root_bytes,
            draw,
        ),
        None => keystore.sign_batch_root(
            key,
            core_secret::DualSuite::Ed25519SlhDsa,
            pinned,
            PURPOSE_RECEIPT_BATCH_SIGNATURE,
            &root_bytes,
        ),
    }
    .map_err(BatchBuildError::SignUnavailable)?;
    Ok(SignedReceiptBatch {
        version: RECEIPT_BATCH_FORMAT_V2,
        head: archival_head,
        signer,
        signature,
    })
}

/// Builds the travelling Store rows for a signed v2 group-commit batch:
/// - one `gate.receipt_signature` row per leaf at `receipt.place` carrying wire-v2
///   `StoredReceiptProof::GroupBatchV2` with ZERO embedded `AuthorizedPlaceOpening` entries
///   (place openings and their 32-byte salts live exclusively in per-place
///   `TABLE_RECEIPT_PLACE_OPENING` rows so erasure scrubbing never leaves salts behind);
/// - one `gate.receipt_place_opening` row per `(place, opening)` at that `place`, keyed by
///   `opening_key(&receipt.id, &commitment)` (identical isolation to v1).
pub(crate) fn batch_signature_rows(
    bundle: &ReceiptBatchBundle,
    receipts: &[&Receipt],
    stamp: &Stamp,
) -> Vec<(RowKey, Row)> {
    let mut rows = Vec::new();
    for (index, receipt) in receipts.iter().enumerate() {
        let leaf_index = index as u32;
        if receipt.end == ReceiptEnd::Received {
            continue;
        }
        let Some(record) = bundle.project_proof_record(leaf_index, |_| false) else {
            continue;
        };
        let body = encode_stored_receipt_proof(&StoredReceiptProof::GroupBatchV2(record))
            .expect("v2 batch proof record encodes canonically");
        rows.push((
            RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0),
            Row::new(KIND_RECEIPT_SIGNATURE, receipt.place, *stamp, body),
        ));
        if let Some(entries) = bundle.opening_commitments.get(index) {
            for (commitment, entry) in entries {
                let opening_body = core_rows::form::encode(&entry.opening)
                    .expect("a place opening encodes: every field is plain data");
                rows.push((
                    opening_key(&receipt.id, commitment),
                    Row::new(
                        KIND_RECEIPT_PLACE_OPENING,
                        entry.place,
                        *stamp,
                        opening_body,
                    ),
                ));
            }
        }
    }
    rows
}

/// Reads stored receipt proof bytes (v1 or v2) for `id` from `view`, hydrating any v2 proof's
/// `authorized_openings` strictly from `TABLE_RECEIPT_PLACE_OPENING` rows held in `view` whose
/// place satisfies `opening_allowed(&place) && !opening_erased(&place)`.
pub fn read_stored_receipt_proof_for_places(
    view: &dyn View,
    id: &ReceiptId,
    opening_allowed: impl Fn(&Place) -> bool,
    opening_erased: impl Fn(&Place) -> bool,
) -> Option<StoredReceiptProof> {
    let row = view.get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, id.0))?;
    let mut proof = decode_stored_receipt_proof(&row.body).ok()?;
    if let StoredReceiptProof::GroupBatchV2(ref mut record) = proof {
        record.proof.authorized_openings.clear();
        let mut by_place: BTreeMap<Place, PlaceOpening> = BTreeMap::new();
        for (_, opening_row) in view.scan(&TABLE_RECEIPT_PLACE_OPENING, &id.0.to_stored()) {
            if let Ok(opening) = opening_row.read_in_form::<PlaceOpening>()
                && opening.receipt == *id
                && opening_allowed(&opening_row.place)
                && !opening_erased(&opening_row.place)
            {
                by_place.insert(opening_row.place, opening);
            }
        }
        record.proof.authorized_openings = by_place
            .into_iter()
            .map(|(place, opening)| AuthorizedPlaceOpening { place, opening })
            .collect();
    }
    Some(proof)
}

/// Reads stored receipt proof (v1 or v2) for `id` from `view`, hydrating every opening held in
/// `view`.
pub fn read_stored_receipt_proof(view: &dyn View, id: &ReceiptId) -> Option<StoredReceiptProof> {
    read_stored_receipt_proof_for_places(view, id, |_| true, |_| false)
}

/// Truthfully verifies a receipt stored in `view` across v1 direct, v2 group-commit batch,
/// opted-out, explicitly compacted-unavailable, and local-arrival states.
#[allow(clippy::too_many_arguments)]
pub fn verify_view_receipt_proof(
    view: &dyn View,
    receipt: &Receipt,
    pins: &TrustedPinDirectory,
    policy_history: &BatchPolicyHistory,
    expected_vault: Option<core_vault::VaultId>,
    opted_out: bool,
    explicitly_unavailable: bool,
    opening_allowed: &dyn Fn(&Place) -> bool,
    opening_erased: &dyn Fn(&Place) -> bool,
) -> MixedReceiptVerdict {
    if receipt.end == ReceiptEnd::Received {
        return MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ArrivalStaysLocal);
    }
    let Some(stored) =
        read_stored_receipt_proof_for_places(view, &receipt.id, opening_allowed, opening_erased)
    else {
        if opted_out {
            return MixedReceiptVerdict::IntentionallyUnreceipted(
                UnreceiptedReason::ExplicitPolicySkip,
            );
        }
        if explicitly_unavailable {
            return MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingBatchHead);
        }
        return MixedReceiptVerdict::PendingUnproved(PendingProofReason::AwaitingBatchSeal);
    };
    let held_lines: Vec<(Place, ReceiptLine)> = travelling_lines(view, &receipt.id)
        .into_iter()
        .filter(|(place, _)| opening_allowed(place) && !opening_erased(place))
        .collect();
    let v1_openings: Vec<AuthorizedPlaceOpening> = view
        .scan(&TABLE_RECEIPT_PLACE_OPENING, &receipt.id.0.to_stored())
        .into_iter()
        .filter_map(|(_, row)| {
            if !opening_allowed(&row.place) || opening_erased(&row.place) {
                return None;
            }
            let opening = row.read_in_form::<PlaceOpening>().ok()?;
            (opening.receipt == receipt.id).then_some(AuthorizedPlaceOpening {
                place: row.place,
                opening,
            })
        })
        .collect();
    let ctx = BatchVerifyContext {
        expected_vault,
        expected_payload_commitment: None,
        expected_term_or_cut: None,
        policy_history,
        held_travelling_lines: &held_lines,
        opening_authorized: opening_allowed,
        required_places: &[],
        v1_place_openings: &v1_openings,
    };
    let Ok(bytes) = encode_stored_receipt_proof(&stored) else {
        return MixedReceiptVerdict::Refused;
    };
    verify_stored_receipt_proof_bytes(receipt, &bytes, pins, &ctx)
}

/// Scrubs travelling `TABLE_RECEIPT_LINE` (demoting erased lines into local-only
/// `TABLE_RECEIPT_LINE_HERE` with their original stamp, place, body, and readers so GA26 local
/// audit queries and time-windowed `receipt_as_seen` stay intact while erased keys never
/// replicate), deletes derived `TABLE_RECEIPT_PLACE_OPENING`, scrubs any legacy
/// `TABLE_RECEIPT_SIGNATURE` embedded place openings, and returns
/// `(batch, preserved_local_lines, affected_places)`.
pub(crate) fn scrub_erased_receipt_openings(
    view: &dyn View,
    erased: &[RowKey],
) -> (core_rows::store::Batch, Vec<Op>, Vec<(ReceiptId, Place)>) {
    if erased.is_empty() {
        return (core_rows::store::Batch::new(), Vec::new(), Vec::new());
    }
    let erased_set: BTreeSet<&RowKey> = erased.iter().collect();
    let mut affected: BTreeSet<(ReceiptId, Place)> = BTreeSet::new();
    let mut batch = core_rows::store::Batch::new();
    let mut preserved_local_lines: Vec<Op> = Vec::new();
    for (raw_key, row) in view.scan(&TABLE_RECEIPT_LINE, b"") {
        if let Some(line) = row.read::<ReceiptLine>()
            && erased_set.contains(&line.key)
        {
            affected.insert((line.receipt, row.place));
            batch = batch.delete(RowKey::new(TABLE_RECEIPT_LINE, raw_key.clone()));
            let local_key = RowKey::new(TABLE_RECEIPT_LINE_HERE, raw_key);
            if view.get(&local_key).is_none() {
                preserved_local_lines.push(Op::Put {
                    key: local_key,
                    row: Row::new(KIND_RECEIPT_LINE_HERE, row.place, row.stamp, row.body)
                        .with_readers(row.readers),
                });
            }
        }
    }
    for (_, row) in view.scan(&TABLE_RECEIPT_LINE_HERE, b"") {
        if let Some(line) = row.read::<ReceiptLine>()
            && erased_set.contains(&line.key)
        {
            affected.insert((line.receipt, row.place));
        }
    }
    let mut erased_by_receipt: BTreeMap<ReceiptId, BTreeSet<Place>> = BTreeMap::new();
    for (receipt_id, place) in &affected {
        erased_by_receipt
            .entry(*receipt_id)
            .or_default()
            .insert(*place);
        for (raw_key, opening_row) in
            view.scan(&TABLE_RECEIPT_PLACE_OPENING, &receipt_id.0.to_stored())
        {
            if opening_row.place == *place {
                batch = batch.delete(RowKey::new(TABLE_RECEIPT_PLACE_OPENING, raw_key));
            }
        }
    }
    for (receipt_id, erased_places) in &erased_by_receipt {
        let sig_key = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt_id.0);
        if let Some(sig_row) = view.get(&sig_key)
            && let Ok(StoredReceiptProof::GroupBatchV2(mut record)) =
                decode_stored_receipt_proof(&sig_row.body)
        {
            let before_len = record.proof.authorized_openings.len();
            record
                .proof
                .authorized_openings
                .retain(|entry| !erased_places.contains(&entry.place));
            if record.proof.authorized_openings.len() != before_len
                && let Ok(reencoded) =
                    encode_stored_receipt_proof(&StoredReceiptProof::GroupBatchV2(record))
            {
                let draft =
                    core_rows::store::Draft::new(sig_key, sig_row.kind, sig_row.place, reencoded)
                        .with_readers(sig_row.readers);
                batch = batch.put(draft);
            }
        }
    }
    (batch, preserved_local_lines, affected.into_iter().collect())
}

#[cfg(test)]
#[path = "receipt_signature_tests.rs"]
mod signature_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::scope::Moment;

    /// A view that holds the receipts named and nothing else, at any commit number.
    struct Holding(Vec<ReceiptId>, u64);

    impl View for Holding {
        fn get(&self, key: &RowKey) -> Option<Row> {
            let id = Id::of(Purpose::new("test.gate.receipt"), &[b"x"]);
            let stamp = Stamp {
                who: id,
                when: Moment(1),
                basis: id,
                machine: id,
            };
            self.0
                .iter()
                .any(|r| &receipt_key(r) == key)
                .then(|| Row::new(KIND_RECEIPT, Place::whole_world(id), stamp, Vec::new()))
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            self.1
        }
    }

    /// Card T21: a receipt's id names nothing a reader may not see. The same call ending the same way on
    /// the same machine has the same id whatever the Store's commit number is; a second receipt of that
    /// call and end is told apart from the first; another machine's receipt of the same call is another id.
    /// GA15: each end of a call leaves a receipt of its own, so no stage's receipt stands in for another's.
    #[test]
    fn t21_a_receipts_id_does_not_count_the_stores_commits() {
        let machine = Id::of(Purpose::new("test.gate.receipt"), &[b"a machine"]);
        let other = Id::of(Purpose::new("test.gate.receipt"), &[b"another machine"]);
        let call = CallId::of(&[b"a call"]);
        let first = receipt_id(
            &Holding(Vec::new(), 3),
            &machine,
            &call,
            ReceiptEnd::Refused,
        );
        assert_eq!(
            first,
            receipt_id(
                &Holding(Vec::new(), 900),
                &machine,
                &call,
                ReceiptEnd::Refused
            ),
            "a hidden commit changes no id"
        );
        let second = receipt_id(
            &Holding(vec![first], 3),
            &machine,
            &call,
            ReceiptEnd::Refused,
        );
        assert_ne!(
            first, second,
            "a retried refusal leaves a receipt of its own"
        );
        assert_ne!(
            first,
            receipt_id(&Holding(Vec::new(), 3), &other, &call, ReceiptEnd::Refused),
            "two machines' receipts of one core commit do not meet"
        );
        assert_ne!(
            first,
            receipt_id(
                &Holding(Vec::new(), 3),
                &machine,
                &call,
                ReceiptEnd::Applied
            )
        );
    }
}

#[cfg(test)]
mod receipt_pages {
    use super::*;
    use crate::core_body::part_b::vault;

    use crate::{CallAnswer, CallReq, Gate, Times};

    use core_pack_api::ActInput;
    use core_people::Presented;
    use core_rows::scope::Moment;

    use vault::{ReceiptsCursor, ReceiptsPage, ReceiptsRecordAsk};

    fn times(n: u64) -> Times {
        Times {
            recording: Moment(n),
            authority: Moment(n),
        }
    }

    fn owner(gate: &mut Gate, n: u64, verb: Name, args: &impl Serialize) -> Vec<u8> {
        let call = CallId::of(&[verb.as_str().as_bytes(), &n.to_be_bytes()]);
        let key = gate.signing_key.unwrap();
        let challenge = gate.challenge_for(call, times(n)).message();
        let presented = Presented::Key {
            key: gate.keystore.public(&key).unwrap(),
            signature: gate
                .keystore
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &challenge)
                .unwrap(),
        };
        let input = ActInput {
            args: postcard::to_allocvec(args).unwrap(),
            ..Default::default()
        };
        let request = CallReq {
            call,
            verb,
            input: input.encode(),
            presented,
            for_whom: None,
            place: core_vault::log::log_place(),
        };
        match gate.call(request, times(n)) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("Owner call: {other:?}"),
        }
    }

    fn page(gate: &mut Gate, n: u64, ask: &ReceiptsRecordAsk) -> ReceiptsPage {
        let bytes = owner(gate, n, vault::RECEIPTS, ask);
        postcard::from_bytes(&bytes).unwrap()
    }

    fn cursors(page: &ReceiptsPage) -> Vec<ReceiptsCursor> {
        page.receipts
            .iter()
            .map(|r| ReceiptsCursor {
                at: r.at,
                receipt: r.receipt,
            })
            .collect()
    }
}
