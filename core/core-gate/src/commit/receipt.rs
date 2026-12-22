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
    KIND_RECEIPT, KIND_RECEIPT_LINE, KIND_RECEIPT_LINE_HERE, KIND_RECEIPT_OF_ARRIVAL, TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE,
    TABLE_RECEIPT_OF_ARRIVAL,
};
use crate::types::{CallId, Receipt, ReceiptEnd, ReceiptId};
use crate::view::Reader;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Register};
use core_rows::scope::Place;
use core_rows::store::{KindDecl, Op, Row, RowKey, Stamp, View};
use serde::{Deserialize, Serialize};
use core_scope::ScopeValueRules;
use core_secret::{KeyHandle, Keystore, PublicKey, Signature, SignaturePart, SignatureUse, SignatureVerdict, SignerKeys};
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
    core_rows::form::encode(&Receipt { changed: Vec::new(), ..receipt.clone() }).expect("a receipt encodes: every field is plain data")
}

/// The digest of a receipt's lines that travel at one place, each as its key, kind and read class, sorted and each
/// once (`admitted` narrows a reader's lines by the read class, so it is signed too).
fn lines_digest<'a>(lines: impl IntoIterator<Item = &'a ReceiptLine>) -> Id {
    let lines: BTreeSet<(&RowKey, &Name, Option<u8>)> = lines.into_iter().map(|line| (&line.key, &line.kind, line.read_class)).collect();
    Id::of(PURPOSE_RECEIPT_SIGNATURE, &[b"the lines that travel, with their kind and read class", &postcard::to_allocvec(&lines).expect("lines encode")])
}

/// The lines that travel, place by place.
fn lines_by_place<'a>(lines: impl IntoIterator<Item = &'a (Place, ReceiptLine)>) -> BTreeMap<Place, Vec<&'a ReceiptLine>> {
    let mut by_place: BTreeMap<Place, Vec<&ReceiptLine>> = BTreeMap::new();
    for (place, line) in lines {
        by_place.entry(*place).or_default().push(line);
    }
    by_place
}

/// The commitment to a receipt's lines that travel at one place: over that place's salt, the receipt, the place and
/// the lines ([`lines_digest`]). Without the salt, which only that place's readers hold, it confirms no guess.
fn place_commitment<'a>(salt: &[u8; 32], receipt: &ReceiptId, place: &Place, lines: impl IntoIterator<Item = &'a ReceiptLine>) -> Id {
    let place = postcard::to_allocvec(place).expect("a place encodes");
    Id::of(PURPOSE_RECEIPT_SIGNATURE, &[b"one place's lines that travel, salted", salt, &receipt.0.to_stored(), &place, &lines_digest(lines).to_stored()])
}

/// What a signature binds to its head: the digest of the places' commitments, in the order of their values.
fn commitments_digest(commitments: &[Id]) -> Id {
    Id::of(PURPOSE_RECEIPT_SIGNATURE, &[b"the commitments of the places where lines travel", &postcard::to_allocvec(commitments).expect("ids encode")])
}

/// The key of a place's opening: the receipt's id, then the commitment it opens.
fn opening_key(receipt: &ReceiptId, commitment: &Id) -> RowKey {
    RowKey::new(TABLE_RECEIPT_PLACE_OPENING, [receipt.0.to_stored(), commitment.to_stored()].concat())
}

/// What a receipt's signature is over: its head, then the digest of its lines that travel when the signature names one.
fn signed_bytes(receipt: &Receipt, lines: Option<Id>) -> Vec<u8> {
    let mut bytes = head_bytes(receipt);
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

/// The lines of `receipt` that travel, each with the place [`rows`] writes it at: what [`sign_receipt`] binds to its head.
pub(crate) fn travelling_lines_of(receipt: &Receipt, changed: &[Changed], kinds: &Register<KindDecl>) -> Vec<(Place, ReceiptLine)> {
    changed.iter().filter(|c| !line_stays_here(receipt, &c.kind, kinds)).map(|c| (c.place, line_of(receipt, c))).collect()
}

/// The lines of one receipt that travel, each with its place, as the view gives them.
fn travelling_lines(view: &dyn View, id: &ReceiptId) -> Vec<(Place, ReceiptLine)> {
    view.scan(&TABLE_RECEIPT_LINE, &id.0.to_stored()).into_iter().filter_map(|(_, row)| row.read::<ReceiptLine>().map(|line| (row.place, line))).collect()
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
        openings.entry(row.place).or_default().push(row.read_in_form::<PlaceOpening>().ok().filter(|opening| opening.receipt == *id)?);
    }
    if lines.keys().any(|place| !openings.contains_key(place)) {
        return None;
    }
    let mut opened = BTreeSet::new();
    for (place, at) in &openings {
        let [opening] = at.as_slice() else { return None };
        let commitment = place_commitment(&opening.salt, id, place, lines.get(place).into_iter().flatten().copied());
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
pub fn sign_receipt(receipt: &Receipt, travelling: &[(Place, ReceiptLine)], keystore: &Keystore, key: &KeyHandle) -> Option<(ReceiptSignature, Vec<(Place, PlaceOpening)>)> {
    let signer = keystore.public(key).filter(|signer| core_machine::MachineId::of_key(signer).0 == receipt.machine)?;
    let opened = |(place, lines): (Place, Vec<&ReceiptLine>)| {
        let opening = PlaceOpening { receipt: receipt.id, salt: crate::open::fresh_bytes(b"gate.receipt_place_opening") };
        (place_commitment(&opening.salt, &receipt.id, &place, lines), (place, opening))
    };
    let openings: BTreeMap<Id, (Place, PlaceOpening)> = lines_by_place(travelling).into_iter().map(opened).collect();
    let place_commitments: Vec<Id> = openings.keys().copied().collect();
    let lines = Some(commitments_digest(&place_commitments));
    let signature = keystore.sign_for_use(key, SignatureUse::Receipt, PURPOSE_RECEIPT_SIGNATURE, &signed_bytes(receipt, lines))?;
    Some((ReceiptSignature { receipt: receipt.id, signer, signature, lines, place_commitments }, openings.into_values().collect()))
}

/// The rows of a receipt's signature, made with the machine's kept key in the commit that stores the head: the
/// signature at the head's place, then each place's opening at that place. None for the receipt of an arrival, which
/// stays on this machine and is not signed, and when the key is not kept here.
pub(crate) fn signature_rows(receipt: &Receipt, travelling: &[(Place, ReceiptLine)], keystore: &Keystore, key: &KeyHandle, stamp: &Stamp) -> Vec<(RowKey, Row)> {
    // An arrival's receipt is not signed at all: asked before the signature, so no ML-DSA-87 signature is made and dropped.
    let Some((signed, openings)) = (receipt.end != ReceiptEnd::Received).then(|| sign_receipt(receipt, travelling, keystore, key)).flatten() else { return Vec::new() };
    let row = |kind, place, body| Row::new(kind, place, *stamp, body);
    let body = core_rows::form::encode(&signed).expect("a receipt's signature encodes: every field is plain data");
    let mut rows = vec![(RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0), row(KIND_RECEIPT_SIGNATURE, receipt.place, body))];
    for (commitment, (place, opening)) in signed.place_commitments.iter().zip(openings) {
        let body = core_rows::form::encode(&opening).expect("an opening encodes: every field is plain data");
        rows.push((opening_key(&receipt.id, commitment), row(KIND_RECEIPT_PLACE_OPENING, place, body)));
    }
    rows
}

/// The stored signature of a receipt, when the view holds it: judge it with [`verify_receipt`] against the pins of
/// the machine that signed it.
pub fn read_receipt_signature(view: &dyn View, id: &ReceiptId) -> Option<ReceiptSignature> {
    view.get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, id.0))?.read_in_form().ok()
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
pub fn receipt_verdict(view: &dyn View, folded: &core_gate_read::folded::Folded, receipt: &Receipt) -> ReceiptJudged {
    let Some(signed) = read_receipt_signature(view, &receipt.id) else { return ReceiptJudged::NotSigned };
    let machine = core_machine::MachineId(receipt.machine);
    let of_the_root = folded.machine.record(&machine).and_then(|record| folded.vault.pins_of(&record.key));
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
pub fn verify_receipt(receipt: &Receipt, signed: &ReceiptSignature, pinned: &SignerKeys) -> SignatureVerdict {
    let of_the_machine = core_machine::MachineId::of_key(&pinned.classical).0 == receipt.machine;
    if signed.receipt != receipt.id || signed.signer != pinned.classical || !of_the_machine {
        return SignatureVerdict::Refused;
    }
    match core_secret::verify_verdict(pinned, PURPOSE_RECEIPT_SIGNATURE, &signed_bytes(receipt, signed.lines), &signed.signature) {
        dual @ SignatureVerdict::Dual(_) if !dual.meets(core_secret::rule_of(SignatureUse::Receipt)) => SignatureVerdict::Refused,
        verdict => verdict,
    }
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
    ReceiptLine { receipt: receipt.id, key: c.key.clone(), kind: c.kind.clone(), read_class: c.read_class }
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
pub(super) fn receipt_id(before: &dyn View, machine: &core_base::fingerprint::Id, call: &CallId, end: ReceiptEnd) -> ReceiptId {
    let nth = |n: u32| ReceiptId::of(&[&machine.to_stored(), &call.0.to_stored(), &[end_tag(end)], &n.to_le_bytes()]);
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
    RowKey::new(if here { TABLE_RECEIPT_LINE_HERE } else { TABLE_RECEIPT_LINE }, [receipt.0.to_stored(), row.to_stored()].concat())
}

/// The lines of one receipt that the view gives, each with the row it is stored as (its place, its stamp).
fn lines(view: &dyn View, id: &ReceiptId) -> impl Iterator<Item = (Row, ReceiptLine)> {
    let under = id.0.to_stored();
    let rows: Vec<Row> = [TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE].into_iter().flat_map(|table| view.scan(&table, &under)).map(|(_, row)| row).collect();
    rows.into_iter().filter_map(|row| row.read::<ReceiptLine>().map(|line| (row, line)))
}

/// The head with the lines the view gives, as the keys they name, in key order. The Store's own view gives
/// every line; a narrowed view gives the lines of the rows its reader may read, and nothing counts the others.
fn with_lines(view: &dyn View, mut head: Receipt) -> Receipt {
    head.changed = lines(view, &head.id).map(|(_, line)| line.key).collect();
    head.changed.sort();
    head
}

/// The head of a receipt as stored, when the view holds it: one that travels, or this machine's receipt of an arrival.
fn head(view: &dyn View, id: &ReceiptId) -> Option<Receipt> {
    view.get(&receipt_key(id)).or_else(|| view.get(&key_for(id, ReceiptEnd::Received)))?.read_in_form().ok()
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
pub fn receipt_as_seen(view: &dyn View, id: &ReceiptId, reader: &Reader) -> Option<Receipt> {
    let mut seen = head(view, id)?;
    let all: Vec<(Row, ReceiptLine)> = lines(view, id).collect();
    let held_by_its_lines: BTreeSet<RowKey> = all
        .iter()
        .filter(|(_, line)| view.kind_of(&line.kind) == Some(core_rows::store::ReaderRule::Holders) || core_memory::row_of_holders_key(&line.key).is_some())
        .map(|(_, line)| core_memory::row_named_by(&line.key))
        .collect();
    let its_own = [seen.actor.id, seen.for_whom.id].contains(&reader.id());
    let admitted = |row: &Row, line: &ReceiptLine| {
        let value = reader.value_over(&BTreeSet::from([row.place.world]));
        let about = core_memory::row_named_by(&line.key);
        let held_shown = match held_by_its_lines.contains(&about) || core_memory::is_held(view, &about) {
            false => true,
            true if view.get(&about).is_some() => core_memory::shown_ignoring_archive(view, &value, &about),
            true => its_own || core_scope::reader::owner_access(&value, &row.place, row.stamp.when),
        };
        value.admits(&row.place, row.stamp.when, line.read_class.unwrap_or(0)) && held_shown
    };
    seen.changed = all.into_iter().filter(|(row, line)| admitted(row, line)).map(|(_, line)| line.key).collect();
    seen.changed.sort();
    Some(seen)
}

/// Every receipt whose head the view gives: those that travel, then this machine's receipts of arrivals.
pub fn every_receipt(view: &dyn View) -> Vec<Receipt> {
    let heads = [TABLE_RECEIPT, TABLE_RECEIPT_OF_ARRIVAL].into_iter().flat_map(|table| view.scan(&table, b""));
    heads.filter_map(|(_, row)| row.read_in_form().ok()).map(|head| with_lines(view, head)).collect()
}

/// The rows of a receipt (card T21): the head first, at the act's place and under the act's own stamp, with no
/// list of what changed; then one line for each changed row, at that row's place. A line stays on this machine
/// where its row does (a kind declared to stay, or one no declaration in force names) and with the receipt of
/// an arrival; every other line travels as its row does.
pub(super) fn rows(receipt: &Receipt, changed: &[Changed], stamp: &Stamp, kinds: &Register<KindDecl>) -> Vec<(RowKey, Row)> {
    let arrival = receipt.end == ReceiptEnd::Received;
    // The head is a stored form with names (`core_rows::form`): it may grow by a field, as it did for card T23.
    let head = head_bytes(receipt);
    let kind = if arrival { KIND_RECEIPT_OF_ARRIVAL } else { KIND_RECEIPT };
    let mut rows = vec![(key_for(&receipt.id, receipt.end), Row::new(kind, receipt.place, *stamp, head))];
    for c in changed {
        let here = line_stays_here(receipt, &c.kind, kinds);
        let body = postcard::to_allocvec(&line_of(receipt, c)).expect("a line encodes: every field is plain data");
        let kind = if here { KIND_RECEIPT_LINE_HERE } else { KIND_RECEIPT_LINE };
        rows.push((line_key(&receipt.id, &c.key, here), Row::new(kind, c.place, *stamp, body)));
    }
    rows
}

/// The rows a change puts or deletes, in key order, once each: a put as the row put says of itself, a delete
/// as the row that was there did. A delete of a row that is not there changes nothing and is not named.
/// Entries of Memory's indexes are left out: they are made again on each machine from the row they index, and
/// a posting's key is the hash of a word of the text. A receipt's own lines are part of it and are not named.
/// An access record of the Owner's reads that leaves is not named either: such records leave the store together
/// with every line that names one (`tick::standing_access`), so no commit writes a new line about one that leaves.
// TRIAL[gate-t8-move]: a row put again at another place is named by one line at its new place; card T8 asks a removal under the old place too. One row does move: a hold's row, when a given-back hold is taken again on a line of another place (core-line `hold`; its test `a_given_back_hold_taken_again_on_a_line_of_another_place_moves_its_one_row_to_that_place`).
pub(super) fn changed(before: &dyn View, ops: &[Op]) -> Vec<Changed> {
    let unnamed = |key: &RowKey| key.table.is_under(&core_memory::index::INDEX_PREFIX) || [TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE].contains(&key.table);
    let mut staged: BTreeMap<RowKey, Option<Row>> = BTreeMap::new();
    let mut changed = BTreeMap::new();
    for op in ops {
        let (key, new) = match op {
            Op::Put { key, row } => (key, Some(row.clone())),
            Op::Delete { key } => (key, None),
            _ => continue,
        };
        let old = staged.insert(key.clone(), new.clone()).unwrap_or_else(|| before.get(key));
        if new.is_none() && key.table == core_rows::memory::TABLE_OWNER_ACCESS {
            changed.remove(key);
            continue;
        }
        if let Some(row) = new.or(old).filter(|_| !unnamed(key)) {
            let read_class = core_memory::level_of(before, key, &row);
            changed.insert(key.clone(), Changed { key: key.clone(), place: row.place, kind: row.kind, read_class });
        }
    }
    changed.into_values().collect()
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
            let stamp = Stamp { who: id, when: Moment(1), basis: id, machine: id };
            self.0.iter().any(|r| &receipt_key(r) == key).then(|| Row::new(KIND_RECEIPT, Place::whole_world(id), stamp, Vec::new()))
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
        let first = receipt_id(&Holding(Vec::new(), 3), &machine, &call, ReceiptEnd::Refused);
        assert_eq!(first, receipt_id(&Holding(Vec::new(), 900), &machine, &call, ReceiptEnd::Refused), "a hidden commit changes no id");
        let second = receipt_id(&Holding(vec![first], 3), &machine, &call, ReceiptEnd::Refused);
        assert_ne!(first, second, "a retried refusal leaves a receipt of its own");
        assert_ne!(first, receipt_id(&Holding(Vec::new(), 3), &other, &call, ReceiptEnd::Refused), "two machines' receipts of one core commit do not meet");
        assert_ne!(first, receipt_id(&Holding(Vec::new(), 3), &machine, &call, ReceiptEnd::Applied));
    }

    /// Card T21: the receipt of an arrival is a row of the local kind `gate.receipt_of_arrival`, declared to stay
    /// on one machine; every other receipt is a row of the kind `gate.receipt`, which travels.
    #[test]
    fn t21_the_receipt_of_an_arrival_is_a_row_of_a_kind_that_stays_on_one_machine() {
        let id = Id::of(Purpose::new("test.gate.receipt"), &[b"x"]);
        let stamp = Stamp { who: id, when: Moment(1), basis: id, machine: id };
        let holder = core_decls::grant::Holder::person(core_people::PersonId(id));
        let receipt = |end| Receipt {
            id: ReceiptId(id),
            call: CallId::of(&[b"a call"]),
            verb: Name::new("gate.receive"),
            actor: holder,
            for_whom: holder,
            place: Place::whole_world(id),
            at: Moment(1),
            machine: id,
            under: Vec::new(),
            end,
            word: None,
            made_with: None,
            carried: None,
            cost: None,
            changed: Vec::new(),
            acts: Vec::new(),
            outer: None,
            proved: None,
        };
        let travels = |kind: &Name| crate::kinds::kinds().into_iter().find(|k| &k.name == kind).expect("the Gate declares the kind").travels();
        let kinds = Register::<KindDecl>::empty("kinds");
        let (key, arrival) = rows(&receipt(ReceiptEnd::Received), &[], &stamp, &kinds).remove(0);
        assert_eq!((key.table.clone(), arrival.kind.clone()), (TABLE_RECEIPT_OF_ARRIVAL, KIND_RECEIPT_OF_ARRIVAL));
        assert!(!travels(&arrival.kind), "the receipt of an arrival stays on its machine");
        let (key, applied) = rows(&receipt(ReceiptEnd::Applied), &[], &stamp, &kinds).remove(0);
        assert_eq!((key.table.clone(), applied.kind.clone()), (TABLE_RECEIPT, KIND_RECEIPT));
        assert!(travels(&applied.kind), "a receipt travels");
    }
}

#[cfg(test)]
mod receipt_pages {
    use super::*;
    use crate::core_body::part_b::{machine, vault};
    use crate::open::{OpenArgs, Start, StoreAt, plan_of};
    use crate::{CallAnswer, CallReq, Gate, Origin, Times};
    use core_decls::grant::Holder;
    use core_pack_api::ActInput;
    use core_people::Presented;
    use core_rows::scope::Moment;
    use core_rows::store::Batch;
    use vault::{ReceiptsCursor, ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk};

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

    fn commit_head(gate: &mut Gate, n: u64) -> ReceiptsCursor {
        let plan = plan_of(
            CallId::of(&[b"read", &n.to_be_bytes()]),
            vault::READ,
            Holder::person(gate.first_person().unwrap()),
            Origin::Host,
            ReceiptEnd::Applied,
            Batch::new(),
        );
        let head = crate::commit::commit_at(gate, plan, times(n))
            .unwrap()
            .receipt;
        ReceiptsCursor {
            at: head.at,
            receipt: head.id,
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

    #[test]
    fn owner_pages_on_a_reopened_gate_include_a_late_peer_head() {
        let data = tempfile::tempdir().unwrap();
        let keys = tempfile::tempdir().unwrap();
        let open = |n| {
            let store = StoreAt::Folder(data.path().join("vault"));
            OpenArgs::new(store, Keystore::open(keys.path()).unwrap(), times(n))
                .start(Start::OwnersKey)
                .open()
                .unwrap()
        };
        let mut gate = open(1);
        let mut peer = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), times(2))
            .start(Start::Joining)
            .open()
            .unwrap();
        let link = machine::ShowLinkArgs {
            reach: core_grant::Reach::Vault,
            answer: None,
            temporary: None,
        };
        let bytes = owner(&mut gate, 10, machine::SHOW_LINK, &link);
        let offer = postcard::from_bytes(&bytes).unwrap();
        let answer = peer.answer_pairing(&offer, times(11)).unwrap();
        owner(&mut gate, 12, machine::REDEEM, &answer);
        crate::receive::exchange_until_quiet(&mut gate, &mut peer, times(20), 8);
        let first = commit_head(&mut gate, 100);
        let last = commit_head(&mut gate, 300);
        let mut ask = ReceiptsRecordAsk {
            from: Moment(100),
            to: Moment(300),
            after: None,
            under: None,
            order: ReceiptsOrder::Oldest,
            size: Some(1),
        };
        let initial = page(&mut gate, 400, &ask);
        assert_eq!(initial.next, Some(first));
        drop(gate);
        let mut gate = open(500);
        let before = gate.store.snapshot();
        let name = &crate::kinds::RECEIPT_BY_TIME.name;
        let held = before
            .indexed_range(name, &first.index_key(), None, 2, false)
            .unwrap();
        assert_eq!(held[1].0, last.index_key());
        let middle = commit_head(&mut peer, 200);
        crate::receive::exchange_until_quiet(&mut gate, &mut peer, times(600), 8);
        assert!(before.get(&receipt_key(&middle.receipt)).is_none());
        ask.after = initial.next;
        ask.size = Some(10);
        let mut expected: Vec<_> = gate
            .store
            .snapshot()
            .scan(&TABLE_RECEIPT, b"")
            .into_iter()
            .map(|(_, row)| row.read_in_form::<Receipt>().unwrap())
            .map(|r| ReceiptsCursor {
                at: r.at,
                receipt: r.id,
            })
            .filter(|c| *c > first && c.at <= ask.to)
            .collect();
        expected.sort();
        assert_eq!(expected, [middle, last]);
        let rest = page(&mut gate, 700, &ask);
        assert_eq!(cursors(&rest), expected);
        assert_eq!(rest.next, None);
    }

    // Run this test alone with --test-threads=1 to measure the complete Owner call. The
    // process counter cannot be asserted here when other Gate tests run concurrently.
    #[test]
    fn owner_seeks_in_fifty_thousand_committed_heads() {
        let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), times(1))
            .start(Start::OwnersKey)
            .open()
            .unwrap();
        let mut heads: Vec<_> = (100..50_100).map(|n| commit_head(&mut gate, n)).collect();
        for (i, order) in [ReceiptsOrder::Oldest, ReceiptsOrder::Newest]
            .into_iter()
            .enumerate()
        {
            for offset in [0_usize, 49_000] {
                let ask = ReceiptsRecordAsk {
                    from: Moment(100),
                    to: Moment(50_099),
                    after: offset.checked_sub(1).map(|n| heads[n]),
                    under: None,
                    order,
                    size: Some(10),
                };
                let at = 60_000 + (i * 50_000 + offset) as u64;
                let before = core_store::rows_read();
                let got = page(&mut gate, at, &ask);
                let reads = core_store::rows_read() - before;
                eprintln!("Owner {order:?} offset {offset}: {reads} rows");
                assert_eq!(cursors(&got), heads[offset..offset + 10]);
                assert_eq!(got.next, Some(heads[offset + 9]));
            }
            heads.reverse();
        }
    }
}
