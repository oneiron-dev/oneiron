//! Large bytes that travel with their row between two machines of a vault (need G3 on a second
//! machine). The Store keeps large bytes beside the rows, bound to the rows that use them; this is
//! what Replica owes so that a row that uses bytes on one machine uses them on the next.
//!
//! The exchange, in order. Every step is a value in and a value out: the Gate reads and stages the
//! bytes in its Store and carries the asks and the pieces through the port.
//!
//! 1. THE SENDER names the uses with the row: [`name_uses`] over the units it sends, from its
//!    Store's list of what each row uses. A use is never sent apart from a row unit, so a machine
//!    that is not sent the row is never told its bytes exist.
//! 2. THE RECEIVER asks what it lacks: [`crate::receive_with_bytes`] answers, for a row that would
//!    stand here as it arrived, the uses whose bytes this machine has not bound to that row
//!    ([`Received::lacking`]); nothing of the unit is written while one is lacking, and a unit that
//!    lacks more than the bound for one unit in all is refused before a byte is asked.
//! 3. THE RECEIVER gathers each lacking use piece by piece ([`Gathering`]): every ask names the row
//!    and the hash; every piece must answer the very ask made; the gathered bytes are never longer
//!    than the bound; and when the last piece is in, the whole must be the bytes the hash names.
//!    A piece that fails ends the gathering and drops what was gathered.
//! 4. THE SENDER judges every ask again ([`piece_to_serve`]): the row must be one the asking machine
//!    is sent NOW (its one unit, [`crate::row_unit_for_peer`], after the sender's own filters) and
//!    must name those bytes there. A hash alone opens nothing.
//! 5. THE RECEIVER lands the row with its bytes: [`crate::receive_with_bytes`] again, with what was
//!    gathered; the steps that bind the bytes to the row stand in the same change as the row.
//!
//! A delete or an erase that arrives takes the row out (`crate::receive`), and the Store drops the
//! row's uses in that commit: bytes no other row uses leave this machine with it.
// CHOICE[cw2-b1-bytes-with-the-row]: through `receive_with_bytes` a row that uses large bytes waits until its bytes are here and lands with them in one commit. The Store binds a use only to bytes at hand and to a row that stands, and the design's rule for what a row needs is "a row leaves a machine with its lineage, or does not leave" (ARCH-0099 C4).
// CHOICE[cw2-b2-plain-receive-lands-the-row]: an entry that is handed nothing of bytes (`receive`, `receive_with_cuts`, `take_replacement`) lands a row that names uses as it landed before uses were named, with none bound: a caller that counts an empty answer as known would else drop the row unseen. The row then takes its bytes at the first exchange through `receive_with_bytes`.

use crate::unit::{CarriedRow, CarriedUse, Unit};
use crate::words;
use core_base::register::{Name, Refusal};
use core_rows::store::{BlobHash, ByteRange, Op, Row, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The bound on large bytes in the exchange, handed by the Gate: the Setting it already has for the
/// bytes of one staging. No piece and no gathered whole is larger; a refusal names the Setting.
/// Each side cuts by its own: a sender gives at most its bound of an ask, and the receiver goes on
/// asking from where the piece ended. The same type carries the bound for ONE UNIT over all its uses
/// (`crate::receive_with_bytes`): there the Gate hands its Setting for the bytes of one act.
#[derive(Clone, Copy, Debug)]
pub struct BytesBound<'a> {
    pub max_bytes: u64,
    /// The Setting's name, for the refusal that says what would let larger bytes through.
    pub setting: &'a Name,
}

/// The units a sender made, each row naming the large bytes it uses there: `uses` holds, for each
/// row of `units` that uses any, its Store's list with each length, read by the Gate from the
/// snapshot the units were made from. It names nothing for a row that is not among `units`, which
/// were chosen for this peer (`crate::units_for_peer`): no use is named for a row the peer is not sent.
pub fn name_uses(units: Vec<Unit>, uses: &BTreeMap<RowKey, Vec<CarriedUse>>) -> Vec<Unit> {
    name_all_uses(units, uses, &BTreeMap::new())
}

/// [`name_uses`], also attaching large-byte uses of any `replica.version_beside` rows riding in
/// `Row` and `DeleteMark` units (`beside_uses` maps each unit's key to `(vb_key, uses)` pairs).
pub fn name_all_uses(
    units: Vec<Unit>,
    uses: &BTreeMap<RowKey, Vec<CarriedUse>>,
    beside_uses: &BTreeMap<RowKey, Vec<(RowKey, Vec<CarriedUse>)>>,
) -> Vec<Unit> {
    let named = |unit| match unit {
        Unit::Row(mut c) => {
            if let Some(u) = uses.get(&c.key)
                && !u.is_empty()
            {
                c = c.using(u.clone());
            }
            if let Some(bu) = beside_uses.get(&c.key)
                && !bu.is_empty()
            {
                c = c.using_beside(bu.clone());
            }
            Unit::Row(c)
        }
        Unit::DeleteMark(mut m) => {
            if let Some(bu) = beside_uses.get(&m.key)
                && !bu.is_empty()
            {
                m = m.using_beside(bu.clone());
            }
            Unit::DeleteMark(m)
        }
        other => other,
    };
    units.into_iter().map(named).collect()
}

/// One ask for a piece of the large bytes a row uses: the row, the hash, and a stretch. Never a hash alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceAsk {
    pub row: RowKey,
    pub hash: BlobHash,
    pub from: u64,
    pub len: u64,
}

/// The answer to one ask: the ask itself and bytes from its start, as many as the sender gives (at most `ask.len`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub ask: PieceAsk,
    #[serde(with = "core_rows::form::bytes")]
    pub bytes: Vec<u8>,
}

/// The version of the encoding of an ask and of a piece: the stored form's own (`core_rows::form`, one
/// version byte and the one strict reader). A new form is added beside the old one, never in its place.
pub const PIECE_FORMAT_VERSION: u8 = core_rows::form::FORM_V1;

fn encoded<T: Serialize>(value: &T) -> Vec<u8> {
    core_rows::form::encode(value).expect("an ask and a piece encode")
}

fn decoded<T: Serialize + serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    core_rows::form::decode(bytes).map_err(|e| match e {
        core_rows::form::FormError::OtherVersion(_) => Refusal::new(words::UNIT_FORMAT, "an ask or a piece of a format this build does not read"),
        _ => Refusal::new(words::UNIT_UNREADABLE, "the bytes of an ask or of a piece do not decode"),
    })
}

/// An ask as it travels to the sender: the format version, then the ask.
pub fn encode_ask(ask: &PieceAsk) -> Vec<u8> {
    encoded(ask)
}
/// Reads an ask. Refused when its format is not this build's or its bytes do not decode.
pub fn decode_ask(bytes: &[u8]) -> Result<PieceAsk, Refusal> {
    decoded(bytes)
}
/// A piece as it travels back: the format version, then the piece.
pub fn encode_piece(piece: &Piece) -> Vec<u8> {
    encoded(piece)
}
/// Reads a piece. Refused when its format is not this build's or its bytes do not decode.
pub fn decode_piece(bytes: &[u8]) -> Result<Piece, Refusal> {
    decoded(bytes)
}

fn no_such_bytes() -> Refusal {
    Refusal::new(words::NO_SUCH_LARGE_BYTES, "no such large bytes for this machine: the row is not there, is not sent to it, or does not use them")
}

/// The sender's judgement of one ask: the stretch the Gate may read from its Store and send. `sent`
/// is what this machine's sender gives the asking machine NOW for the asked row, with the uses
/// named ([`name_uses`]): the one unit of [`crate::row_unit_for_peer`] for `ask.row`, after every
/// filter the Gate's sender applies to a unit and only where that sender sends this machine units
/// at all (an ask then costs one row); or the whole list that sender makes. The ask is good only
/// for a row unit among them that names the hash; the stretch is cut to the bytes' stated length
/// and to the bound. So a machine that is sent no unit is served no piece, whatever keeps the
/// units from it. It reaches no Store and no row: values only.
/// One word for every miss, so an ask learns nothing of a row or of bytes it is not given.
pub fn piece_to_serve(sent: &[Unit], ask: &PieceAsk, bound: BytesBound<'_>) -> Result<ByteRange, Refusal> {
    let used = sent
        .iter()
        .find_map(|u| match u {
            Unit::Row(c) if c.key == ask.row => c
                .uses
                .iter()
                .chain(c.beside_uses.iter().flat_map(|(_, bu)| bu.iter()))
                .find(|u| u.hash == ask.hash)
                .copied(),
            Unit::DeleteMark(m) if m.key == ask.row => m
                .beside_uses
                .iter()
                .flat_map(|(_, bu)| bu.iter())
                .find(|u| u.hash == ask.hash)
                .copied(),
            _ => None,
        })
        .filter(|u| ask.from < u.len)
        .ok_or_else(no_such_bytes)?;
    Ok(ByteRange { from: ask.from, len: ask.len.min(bound.max_bytes).min(used.len - ask.from) })
}

/// The refusal of large bytes of `len` bytes that are over `bound`; it names the Setting that would let them through.
pub(crate) fn over_the_bound(len: u64, bound: BytesBound<'_>) -> Refusal {
    let why = format!("the row uses large bytes of {len} bytes and this machine takes {} at most; raise the Setting `{}` here to take them", bound.max_bytes, bound.setting.as_str());
    Refusal::new(words::LARGE_BYTES_OVER_THE_BOUND, why)
}

/// One use whose bytes were gathered whole and checked against their hash: the hash and the length
/// only. Made only by a [`Gathering`], which hands the bytes out with it ([`Step::Whole`]) for the Gate
/// to stage in its Store at once, so a row's parts are never held together in working memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gathered {
    hash: BlobHash,
    len: u64,
}

impl Gathered {
    pub fn hash(&self) -> BlobHash {
        self.hash
    }
    pub fn len(&self) -> u64 {
        self.len
    }
}

/// Where a gathering stands after a step.
#[derive(Debug)]
pub enum Step {
    /// More is lacking: ask [`Gathering::next_ask`].
    More(Gathering),
    /// The use is whole: its record, and its bytes for the Gate to stage now and then drop.
    Whole(Gathered, Vec<u8>),
}

/// The bytes of one use of one arriving row, gathered piece by piece in working memory (at most the
/// bound of one staging). Nothing of them reaches the Store before the whole is here and is the bytes
/// its hash names; the other uses of the row are staged already or not yet asked.
#[derive(Debug)]
pub struct Gathering {
    row: RowKey,
    of: CarriedUse,
    got: Vec<u8>,
}

impl Gathering {
    /// Begins to gather the bytes of `of` for the row at `row`. A use whose stated length is over
    /// the bound is refused before a byte is asked; nothing is sized by the stated length.
    pub fn begin(row: &RowKey, of: CarriedUse, bound: BytesBound<'_>) -> Result<Step, Refusal> {
        if of.len > bound.max_bytes {
            return Err(over_the_bound(of.len, bound));
        }
        Gathering { row: row.clone(), of, got: Vec::new() }.stands()
    }

    /// The next piece to ask the sender for: from the end of what is gathered, at most the bound.
    pub fn next_ask(&self, bound: BytesBound<'_>) -> PieceAsk {
        let from = self.got.len() as u64;
        PieceAsk { row: self.row.clone(), hash: self.of.hash, from, len: (self.of.len - from).min(bound.max_bytes) }
    }

    /// Takes the answer to [`Gathering::next_ask`]. Refused, and everything gathered dropped: a piece
    /// that answers another ask, an empty piece, a piece longer than asked, and a whole that is not
    /// the bytes the hash names.
    pub fn take(mut self, piece: Piece, bound: BytesBound<'_>) -> Result<Step, Refusal> {
        if piece.ask != self.next_ask(bound) || piece.bytes.is_empty() || piece.bytes.len() as u64 > piece.ask.len {
            return Err(Refusal::new(words::PIECE_REFUSED, "a piece of large bytes that is not the piece asked for; nothing of the bytes is kept"));
        }
        self.got.extend_from_slice(&piece.bytes);
        self.stands()
    }

    fn stands(self) -> Result<Step, Refusal> {
        if (self.got.len() as u64) < self.of.len {
            return Ok(Step::More(self));
        }
        if BlobHash::of(&self.got) != self.of.hash {
            return Err(Refusal::new(words::PIECE_REFUSED, "the bytes gathered are not the bytes their hash names; nothing of them is kept"));
        }
        Ok(Step::Whole(Gathered { hash: self.of.hash, len: self.of.len }, self.got))
    }
}

/// What this machine has for the large bytes of an arriving row, handed by the Gate.
#[derive(Clone, Copy)]
pub struct BytesHere<'a> {
    /// The large bytes the row at the arriving row's key uses on THIS machine now: the Store's list
    /// for that key, read by the Gate from the snapshot it hands as the view.
    pub used: &'a [BlobHash],
    /// What was gathered from the sender for this unit, whole and checked, and staged by the Gate.
    pub gathered: &'a [Gathered],
}

/// The answer of [`crate::receive_with_bytes`].
#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    /// What `crate::receive` answers. While something is lacking it writes nothing and waits. Else
    /// its carried steps bind the bytes: the Gate staged every [`Gathered`] a step names
    /// (`Op::UseBlobFor`) as it was whole, and takes them back when the row is not laid or its commit does not land.
    pub taken: crate::receive::Taken,
    /// The uses of the arriving row whose bytes this machine must gather first ([`Gathering`]).
    pub lacking: Vec<CarriedUse>,
}

/// The steps that make the row at `c.key`, standing here as it arrived, use the bytes the sender
/// named: a use for each named hash the row does not use here yet, from what was gathered; and,
/// where the arriving row replaced another (`replaced`), the end of every use it does not name.
/// `held` is the row at the key here: what it uses counts as here only when it sits in the arriving
/// row's place, which the sender may carry; over a row of another place every named use is
/// gathered, so naming a hash never opens bytes a row the sender is not given holds.
/// `Err`: the uses whose bytes are not at hand. Without the Gate's facts (`here` none, an entry
/// that is handed nothing of bytes) there is no step and nothing is lacking: the row lands as a row
/// landed before uses were named, with no use bound, and an exchange through
/// [`crate::receive_with_bytes`] binds them to the row that stands.
pub(crate) fn bind(c: &CarriedRow, held: Option<&Row>, replaced: bool, here: Option<&BytesHere<'_>>) -> Result<Vec<Op>, Vec<CarriedUse>> {
    let Some(here) = here else { return Ok(Vec::new()) };
    let same_place = held.is_none_or(|held| held.place == c.row.place);
    bind_key(&c.key, &c.uses, same_place, here.used, replaced, here.gathered)
}

/// General form of [`bind`] for any target row key (used for both a main row and each surviving
/// `replica.version_beside` row).
pub(crate) fn bind_key(
    key: &RowKey,
    uses: &[CarriedUse],
    same_place: bool,
    used: &[BlobHash],
    replaced: bool,
    gathered: &[Gathered],
) -> Result<Vec<Op>, Vec<CarriedUse>> {
    let at_hand = |u: &CarriedUse| gathered.iter().any(|g| g.hash == u.hash && g.len == u.len);
    let new: Vec<&CarriedUse> = uses
        .iter()
        .filter(|u| !(same_place && used.contains(&u.hash)))
        .collect();
    let lacking: Vec<CarriedUse> = new.iter().filter(|u| !at_hand(u)).map(|u| **u).collect();
    if !lacking.is_empty() {
        return Err(lacking);
    }
    let ended = used.iter().filter(|h| replaced && !uses.iter().any(|u| u.hash == **h));
    let ends = ended.map(|h| Op::DropBlobFor { key: key.clone(), hash: *h });
    Ok(ends.chain(new.into_iter().map(|u| Op::UseBlobFor { key: key.clone(), hash: u.hash })).collect())
}
